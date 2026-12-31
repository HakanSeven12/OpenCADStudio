//! The text tools: TXT2MTXT, TCASE, TCIRCLE, TCOUNT, TEXTMASK, TEXTFIT and
//! ARCTEXT.

use super::*;
use crate::command::result::HostRequest;

/// XDATA application name marking a wipeout as a text mask and naming the text
/// object it belongs to.
const TEXTMASK_APP: &str = "TEXTMASK";
/// Drawing variable holding the requested mask offset in drawing units. Unset
/// means the offset follows the text height (15% of it).
const TEXTMASK_OFFSET_VAR: &str = "TEXTMASKOFFSET";

/// The enclosure TCIRCLE draws around each text.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TCircleShape {
    Circle,
    Slot,
    Rectangle,
}

// ── TCASE helpers ──────────────────────────────────────────────────────────
fn sentence_case(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(first) => first.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
        None => String::new(),
    }
}

fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl OpenCADStudio {
    /// TXT2MTXT on the selection (in selection order), as one undo step.
    fn apply_txt2mtxt(&mut self, i: usize) {
        let scene = &self.tabs[i].scene;
        let handles: Vec<document::Handle> = scene
            .selected_handles_in_order()
            .into_iter()
            .filter(|handle| !scene.is_layer_locked(*handle))
            .collect();
        let plan = {
            let selected: Vec<(document::Handle, &document::EntityType)> = handles
                .iter()
                .filter_map(|h| scene.session.document.get_entity(*h).map(|e| (*h, e)))
                .collect();
            crate::modules::annotate::txt2mtxt::plan(
                &selected,
                &scene.session.document,
                self.prefs.txt2mtxt,
            )
        };
        self.tabs[i].scene.session.deselect_all();
        // Enter on an empty selection ends quietly.
        if handles.is_empty() {
            return;
        }
        let Some(plan) = plan else {
            self.command_line
                .push_output("  0 Text objects removed, 0 MText objects added.");
            return;
        };
        self.push_undo_snapshot(i, "TXT2MTXT");
        self.tabs[i].scene.erase_entities(&plan.erase);
        let added = plan.add.len();
        for entity in plan.add {
            self.tabs[i].scene.add_entity(entity);
        }
        self.tabs[i].dirty = true;
        self.refresh_properties();
        // Every selected object counts as removed text, the way the
        // reference reports it.
        let removed = handles.len();
        self.command_line.push_output(&if added == 1 {
            format!("  {removed} Text objects removed, 1 MText object added.")
        } else {
            format!("  {removed} Text objects removed, {added} MText objects added.")
        });
    }

    /// The requested mask offset in drawing units, or `None` when the offset
    /// follows the text height.
    fn textmask_offset(&self, i: usize) -> Option<f64> {
        crate::io::drawing_variable(&self.tabs[i].scene.session.document, TEXTMASK_OFFSET_VAR)
            .and_then(|value| value.trim().parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value >= 0.0)
    }

    /// A wipeout that hugs the text at `handle`, in the same coordinate space
    /// the WIPEOUT command uses. The glyph wires give the text's own box; when
    /// the font atlas has not been built the text's placement stands in. The
    /// box is measured in the text's own frame and turned back, so a rotated
    /// text gets a polygon that follows its rotation instead of an
    /// axis-aligned rectangle that also masks its neighbours.
    fn textmask_mask(
        &self,
        i: usize,
        handle: document::Handle,
    ) -> Option<(document::entities::Wipeout, f64)> {
        use document::types::{Vector2, Vector3};
        let (origin, rotation, [min_x, min_y, max_x, max_y], z) =
            self.text_local_box(i, handle)?;
        let (sin, cos) = rotation.sin_cos();
        let height = (max_y - min_y).max(0.0);
        let pad = self
            .textmask_offset(i)
            .unwrap_or((height * 0.15).max(0.0));
        let corners: Vec<Vector2> = [
            (min_x - pad, min_y - pad),
            (max_x + pad, min_y - pad),
            (max_x + pad, max_y + pad),
            (min_x - pad, max_y + pad),
        ]
        .into_iter()
        .map(|(x, y)| {
            Vector2::new(
                origin.x + x * cos - y * sin,
                origin.y + x * sin + y * cos,
            )
        })
        .collect();
        if cos > 0.0 && sin.abs() < 1e-9 {
            // Unrotated text keeps the plain rectangular wipeout it always had.
            Some((
                document::entities::Wipeout::from_corners(
                    Vector3::new(corners[0].x, corners[0].y, z),
                    Vector3::new(corners[2].x, corners[2].y, z),
                ),
                pad,
            ))
        } else {
            Some((document::entities::Wipeout::polygonal(&corners, z), pad))
        }
    }

    /// The box of the text at `handle` in its own frame: its insertion point,
    /// its rotation, `[min_x, min_y, max_x, max_y]` measured from the insertion
    /// point along the rotated axes, and the lowest z. The glyph wires give the
    /// box; when the font atlas has not been built the text's placement stands
    /// in. Shared by TEXTMASK and TCIRCLE.
    fn text_local_box(
        &self,
        i: usize,
        handle: document::Handle,
    ) -> Option<(document::types::Vector3, f64, [f64; 4], f64)> {
        let entity = self.tabs[i].scene.session.document.get_entity(handle)?;
        let (origin, rotation) = match entity {
            document::EntityType::Text(text) => (text.insertion_point, text.rotation),
            document::EntityType::MText(text) => (text.insertion_point, text.rotation),
            _ => return None,
        };
        let (sin, cos) = rotation.sin_cos();
        let to_local = |x: f64, y: f64| {
            let (dx, dy) = (x - origin.x, y - origin.y);
            (dx * cos + dy * sin, -dx * sin + dy * cos)
        };
        let wires = self.tabs[i].scene.wire_models_for(&[handle]);
        let (mut min_x, mut min_y) = (f64::MAX, f64::MAX);
        let (mut max_x, mut max_y) = (f64::MIN, f64::MIN);
        let mut z = origin.z;
        for wire in &wires {
            for point in &wire.points {
                let (x, y) = to_local(point[0] as f64, point[1] as f64);
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                z = z.min(point[2] as f64);
            }
        }
        if min_x > max_x {
            // Glyph wires need the font atlas, which a headless document may
            // not have built yet. Fall back to the text's own placement so a
            // mask can still be created and reported.
            let (width, height) = match entity {
                document::EntityType::Text(text) => (
                    text.value.chars().count() as f64
                        * text.height
                        * 0.6
                        * text.width_factor.abs().max(1e-6),
                    text.height,
                ),
                document::EntityType::MText(text) => {
                    let defined = crate::entities::mtext::defined_width(text);
                    let width = if defined > 0.0 {
                        defined
                    } else if text.extents_width > 0.0 {
                        text.extents_width
                    } else {
                        text.value.chars().count() as f64 * text.height * 0.6
                    };
                    let rows = text.value.split('\n').count().max(1) as f64;
                    let height = text
                        .rectangle_height
                        .filter(|height| *height > 0.0)
                        .or((text.extents_height > 0.0).then_some(text.extents_height))
                        .unwrap_or(rows * text.height * 1.6);
                    (width, height)
                }
                _ => return None,
            };
            min_x = 0.0;
            min_y = 0.0;
            max_x = width;
            max_y = height;
        }
        Some((origin, rotation, [min_x, min_y, max_x, max_y], z))
    }

    /// TCIRCLE: enclose each text object with a circle, a slot or a rectangle
    /// around its box, `factor` × its text height away from it. `constant`
    /// gives every enclosure the size of the largest one. Returns how many
    /// texts were enclosed.
    fn tcircle_enclose(
        &mut self,
        handles: &[document::Handle],
        shape: TCircleShape,
        factor: f64,
        constant: bool,
    ) -> usize {
        use document::entities::{Circle, LwPolyline, LwVertex};
        use document::types::{Vector2, Vector3};
        let i = self.active_tab;
        // Per text: insertion point, rotation, box centre in the text frame,
        // and the enclosure's size (circle radius, or half width / half height
        // for a rectangle, or straight half length / end radius for a slot).
        let mut items = Vec::new();
        for handle in handles {
            let text_height = match self.tabs[i].scene.session.document.get_entity(*handle) {
                Some(document::EntityType::Text(text)) => text.height,
                Some(document::EntityType::MText(text)) => text.height,
                _ => continue,
            };
            let Some((origin, rotation, [min_x, min_y, max_x, max_y], z)) =
                self.text_local_box(i, *handle)
            else {
                continue;
            };
            let offset = factor * text_height;
            let (half_w, half_h) = ((max_x - min_x) / 2.0, (max_y - min_y) / 2.0);
            let size = match shape {
                TCircleShape::Circle => [half_w.hypot(half_h) + offset, 0.0],
                TCircleShape::Rectangle => [half_w + offset, half_h + offset],
                TCircleShape::Slot => {
                    // End radius half the height plus the offset; the straight
                    // part long enough that the box corners stay inside.
                    let radius = half_h + offset;
                    let reach = (radius * radius - half_h * half_h).max(0.0).sqrt();
                    [(half_w - reach).max(0.0), radius]
                }
            };
            let centre = ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);
            items.push((origin, rotation, centre, z, size));
        }
        if constant {
            let largest = items.iter().fold([0.0f64; 2], |acc, item| {
                [acc[0].max(item.4[0]), acc[1].max(item.4[1])]
            });
            for item in &mut items {
                item.4 = largest;
            }
        }
        let mut enclosed = 0usize;
        for (origin, rotation, (cx, cy), z, [a, b]) in items {
            let (sin, cos) = rotation.sin_cos();
            let world = |x: f64, y: f64| {
                let (x, y) = (cx + x, cy + y);
                Vector2::new(origin.x + x * cos - y * sin, origin.y + x * sin + y * cos)
            };
            let entity = match shape {
                TCircleShape::Circle => {
                    let centre = world(0.0, 0.0);
                    document::EntityType::Circle(Circle::from_center_radius(
                        Vector3::new(centre.x, centre.y, z),
                        a,
                    ))
                }
                TCircleShape::Rectangle | TCircleShape::Slot => {
                    let corners: [(f64, f64, f64); 4] = match shape {
                        TCircleShape::Rectangle => {
                            [(-a, -b, 0.0), (a, -b, 0.0), (a, b, 0.0), (-a, b, 0.0)]
                        }
                        // Bulge 1 turns each end into a half circle.
                        _ => [(-a, -b, 0.0), (a, -b, 1.0), (a, b, 0.0), (-a, b, 1.0)],
                    };
                    let mut polyline = LwPolyline::new();
                    polyline.is_closed = true;
                    polyline.elevation = z;
                    polyline.vertices = corners
                        .iter()
                        .map(|(x, y, bulge)| {
                            let mut vertex = LwVertex::new(world(*x, *y));
                            vertex.bulge = *bulge;
                            vertex
                        })
                        .collect();
                    document::EntityType::LwPolyline(polyline)
                }
            };
            if self.commit_entity_handle(entity).is_some() {
                enclosed += 1;
            }
        }
        enclosed
    }

    /// The masks that belong to `text`, tracked through the TEXTMASK xdata
    /// record so they can be replaced or removed later.
    fn textmask_masks_for(&self, i: usize, text: document::Handle) -> Vec<document::Handle> {
        use document::xdata::XDataValue;
        self.tabs[i]
            .scene
            .session.document
            .entities()
            .filter(|entity| matches!(entity, document::EntityType::Wipeout(_)))
            .filter(|entity| {
                entity
                    .common()
                    .extended_data
                    .get_record(TEXTMASK_APP)
                    .is_some_and(|record| {
                        matches!(
                            record.values.first(),
                            Some(XDataValue::Handle(owner)) if *owner == text
                        )
                    })
            })
            .map(|entity| entity.common().handle)
            .collect()
    }

    /// (Re)create a mask for each text object with the current offset. Any
    /// previous mask for the same text is replaced so the offset can change
    /// without stacking wipeouts. Returns how many texts were masked.
    fn apply_textmasks(&mut self, i: usize, handles: &[document::Handle]) -> usize {
        use document::xdata::{ExtendedDataRecord, XDataValue};
        let mut masked = 0usize;
        for handle in handles {
            let previous = self.textmask_masks_for(i, *handle);
            if !previous.is_empty() {
                self.tabs[i].scene.erase_entities(&previous);
            }
            let Some((mut mask, pad)) = self.textmask_mask(i, *handle) else {
                continue;
            };
            if let Some(entity) = self.tabs[i].scene.session.document.get_entity_mut(*handle) {
                let mut record = ExtendedDataRecord::new(TEXTMASK_APP);
                record.add_value(XDataValue::Real(pad));
                entity.common_mut().extended_data.upsert_record(record);
            }
            mask.common.handle = document::Handle::NULL;
            let mask = self.tabs[i]
                .scene
                .add_entity_clone(document::EntityType::Wipeout(Box::new(mask)));
            if let Some(entity) = self.tabs[i].scene.session.document.get_entity_mut(mask) {
                let mut record = ExtendedDataRecord::new(TEXTMASK_APP);
                record.add_value(XDataValue::Handle(*handle));
                entity.common_mut().extended_data.upsert_record(record);
            }
            masked += 1;
        }
        masked
    }

    /// Remove the masks for the given texts (or for every masked text when no
    /// scope is given) and drop the association record. Returns the number of
    /// masks removed.
    fn remove_textmasks(&mut self, i: usize, scope: Option<Vec<document::Handle>>) -> usize {
        let texts: Vec<document::Handle> = scope.unwrap_or_else(|| {
            self.tabs[i]
                .scene
                .session.document
                .entities()
                .filter(|entity| {
                    !matches!(entity, document::EntityType::Wipeout(_))
                        && entity
                            .common()
                            .extended_data
                            .get_record(TEXTMASK_APP)
                            .is_some()
                })
                .map(|entity| entity.common().handle)
                .collect()
        });
        let masks: Vec<document::Handle> = texts
            .iter()
            .flat_map(|text| self.textmask_masks_for(i, *text))
            .collect();
        if !masks.is_empty() {
            self.push_undo_snapshot(i, "TEXTMASK OFF");
            self.tabs[i].scene.erase_entities(&masks);
        }
        for text in &texts {
            if let Some(entity) = self.tabs[i].scene.session.document.get_entity_mut(*text) {
                entity
                    .common_mut()
                    .extended_data
                    .remove_record(TEXTMASK_APP);
            }
        }
        if !masks.is_empty() {
            self.tabs[i].dirty = true;
        }
        masks.len()
    }
}

/// TXTEXP — text becomes the polylines of its character outlines.
fn start_txtexp(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let selected: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .filter(|(handle, _)| {
            !app.tabs[i].scene.is_layer_locked(*handle)
                && !app.tabs[i].scene.native_edit_disabled(*handle)
        })
        .collect();
    if selected.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("TXTEXP");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::explode::apply_explode_replacements;
        use crate::modules::draw::modify::txtexp::plan_text_explode;
        let replacements = plan_text_explode(&selected, &app.tabs[i].scene.session.document);
        let exploded = replacements.len();
        if exploded > 0 {
            app.push_undo_snapshot(i, "TXTEXP");
            apply_explode_replacements(&mut app.tabs[i].scene, replacements);
            app.tabs[i].dirty = true;
            app.refresh_properties();
            app.command_line
                .push_output(crate::tf!("{exploded} object(s) exploded.").as_ref());
        } else {
            app.command_line
                .push_info(crate::t!("TXTEXP: no text selected.").as_ref());
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TXTEXP"],
    start_txtexp
));

/// TXT2MTXT — TEXT / MTEXT combined into MTEXT. A preselection is
/// used at once; otherwise the selection prompt with SEttings.
fn start_txt2mtxt(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if !app.tabs[i].scene.session.selection_set.selected.is_empty() {
        return Some(app.dispatch_command("_TXT2MTXTSEL"));
    }
    use crate::modules::draw::select::SelectObjectsCommand;
    app.command_line
        .push_output(crate::t!("Select text objects to combine ...").as_ref());
    let command = SelectObjectsCommand::with_settings(
        "TXT2MTXT",
        "_TXT2MTXTSEL",
        "Select objects or [SEttings]:",
        || crate::command::CmdResult::Request(HostRequest::OpenTxt2MtxtSettings),
    );
    app.command_line.push_info(&command.prompt());
    app.command_line.set_step_options(command.options());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TXT2MTXT"],
    start_txt2mtxt
));

fn start_txt2mtxtsel(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.apply_txt2mtxt(i);
    Some(app.finish_dispatch("TXT2MTXT"))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_TXT2MTXTSEL"],
    start_txt2mtxtsel
));

fn start_tcase_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let opt = cmd.split_whitespace().nth(1).unwrap_or("").to_uppercase();
    let handles: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .map(|(h, _)| *h)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    if handles.is_empty() {
        app.command_line
            .push_error(crate::t!("TCASE: select text objects first.").as_ref());
        return Some(Task::none());
    }
    if !matches!(
        opt.as_str(),
        "U" | "UPPER"
            | "UPPERCASE"
            | "L"
            | "LOWER"
            | "LOWERCASE"
            | "S"
            | "SENTENCE"
            | "T"
            | "TITLE"
    ) {
        app.command_line
            .push_error(crate::t!("Usage: TCASE <Upper|Lower|Sentence|Title>").as_ref());
        return Some(Task::none());
    }
    let conv = move |s: &str| -> String {
        match opt.as_str() {
            "U" | "UPPER" | "UPPERCASE" => s.to_uppercase(),
            "L" | "LOWER" | "LOWERCASE" => s.to_lowercase(),
            "S" | "SENTENCE" => sentence_case(s),
            _ => title_case(s),
        }
    };
    app.push_undo_snapshot(i, "TCASE");
    let mut n = 0usize;
    for h in &handles {
        if let Some(e) = app.tabs[i]
            .scene
            .session.document
            .entities_mut()
            .find(|e| e.common().handle == *h)
        {
            match e {
                document::EntityType::Text(t) => {
                    t.value = conv(&t.value);
                    n += 1;
                }
                document::EntityType::MText(m) => {
                    m.value = conv(&m.value);
                    n += 1;
                }
                _ => {}
            }
        }
    }
    app.tabs[i].dirty = true;
    let changes: Vec<_> = handles
        .into_iter()
        .map(|handle| (handle, crate::scene::ChangeKind::Modified))
        .collect();
    app.tabs[i].scene.bump_entities(&changes);
    app.command_line
        .push_output(crate::tf!("TCASE: updated {n} text object(s).").as_ref());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "TCASE ",
    start: start_tcase_args,
});

fn start_tcircle_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let mut shape = TCircleShape::Circle;
    let mut factor = 0.35;
    let mut constant = false;
    for token in cmd["TCIRCLE ".len()..].split_whitespace() {
        match token.to_ascii_uppercase().as_str() {
            "C" | "CIRCLE" | "CIRCLES" => shape = TCircleShape::Circle,
            "S" | "SLOT" | "SLOTS" => shape = TCircleShape::Slot,
            "R" | "RECTANGLE" | "RECTANGLES" => shape = TCircleShape::Rectangle,
            "CO" | "CONSTANT" => constant = true,
            "V" | "VARIABLE" => constant = false,
            other => match crate::entities::entry::parse_entry(
                other,
                crate::entities::entry::EntryKind::Scalar,
            ) {
                Ok(value) if value >= 0.0 => factor = value,
                _ => {
                    app.command_line.push_error(
                        crate::t!("Usage: TCIRCLE [Circles|Slots|Rectangles] [offset factor] [Constant|Variable]").as_ref(),
                    );
                    return Some(Task::none());
                }
            },
        }
    }
    let handles: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .filter(|(_, e)| {
            matches!(
                e,
                document::EntityType::Text(_) | document::EntityType::MText(_)
            )
        })
        .map(|(h, _)| *h)
        .collect();
    if handles.is_empty() {
        app.command_line
            .push_error(crate::t!("TCIRCLE: select text objects first.").as_ref());
        return Some(Task::none());
    }
    app.push_undo_snapshot(i, "TCIRCLE");
    let n = app.tcircle_enclose(&handles, shape, factor, constant);
    app.tabs[i].dirty = true;
    app.command_line
        .push_output(crate::tf!("TCIRCLE: enclosed {n} text object(s).").as_ref());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "TCIRCLE ",
    start: start_tcircle_args,
});

fn start_tcount_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let mut args = cmd.split_whitespace().skip(1);

    // Whole numbers; the increment may be negative.
    let count = |s: &str| {
        crate::entities::entry::parse_entry(s, crate::entities::entry::EntryKind::Count)
            .ok()
            .map(|n| n as i64)
    };
    let start: i64 = args.next().and_then(count).unwrap_or(1);

    let increment: i64 = args.next().and_then(count).unwrap_or(1);

    let placement = args.next().unwrap_or("O").to_uppercase();

    let placement = match placement.as_str() {
        "O" | "OVERWRITE" => "O",
        "P" | "PREFIX" => "P",
        "S" | "SUFFIX" => "S",
        _ => {
            app.command_line.push_error(
                crate::t!("TCOUNT: placement must be Overwrite, Prefix, or Suffix.")
                    .as_ref(),
            );
            return Some(Task::none());
        }
    };

    let mut texts: Vec<(document::Handle, f64, f64)> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .filter_map(|(h, e)| match e {
            document::EntityType::Text(t)
                if !app.tabs[i].scene.is_layer_locked(*h) =>
            {
                Some((*h, t.insertion_point.x, t.insertion_point.y))
            }
            _ => None,
        })
        .collect();

    if texts.is_empty() {
        app.command_line
            .push_error(crate::t!("TCOUNT: select single-line text first.").as_ref());
        return Some(Task::none());
    }

    // Keep the existing reading order:
    // higher Y first, then smaller X.
    texts.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.1.total_cmp(&b.1)));

    app.push_undo_snapshot(i, "TCOUNT");

    let mut num = start;

    for (h, _, _) in &texts {
        if let Some(document::EntityType::Text(t)) = app.tabs[i]
            .scene
            .session.document
            .entities_mut()
            .find(|e| e.common().handle == *h)
        {
            t.value = match placement {
                "P" => format!("{num} {}", t.value),
                "S" => format!("{} {num}", t.value),
                _ => num.to_string(),
            };

            num += increment;
        }
    }

    app.tabs[i].dirty = true;

    let changes: Vec<_> = texts
        .iter()
        .map(|(handle, _, _)| (*handle, crate::scene::ChangeKind::Modified))
        .collect();

    app.tabs[i].scene.bump_entities(&changes);

    let placement_name = crate::t!(match placement {
        "P" => "Prefix",
        "S" => "Suffix",
        _ => "Overwrite",
    });
    let n = texts.len();
    app.command_line.push_output(
        crate::tf!(
            "TCOUNT: numbered {n} text object(s) from {start} by {increment} ({placement_name})."
        )
        .as_ref(),
    );
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "TCOUNT ",
    start: start_tcount_args,
});

fn start_arctext_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let text = cmd.strip_prefix("ARCTEXT").unwrap_or("").trim().to_string();
    if text.is_empty() {
        app.command_line.push_error(
            crate::t!(
                "Usage: ARCTEXT <text>   (select an arc first; the text follows it)"
            )
            .as_ref(),
        );
        return None;
    }
    let arc =
        app.tabs[i]
            .scene
            .selected_entities()
            .iter()
            .find_map(|(_, e)| match e {
                document::EntityType::Arc(a) => Some(a.clone()),
                _ => None,
            });
    let Some(arc) = arc else {
        app.command_line
            .push_error(crate::t!("ARCTEXT: select an arc first.").as_ref());
        return None;
    };
    let chars: Vec<char> = text.chars().filter(|c| !c.is_control()).collect();
    if chars.is_empty() {
        app.command_line
            .push_error(crate::t!("ARCTEXT: no printable text.").as_ref());
        return None;
    }
    let n = chars.len();
    // One arc-aligned text object tied to the arc: its text, size, offsets
    // and side of the arc stay editable in Properties (#4294).
    let doc = &app.tabs[i].scene.session.document;
    let style_name = match doc.header.current_text_style_name.trim() {
        "" => "Standard".to_string(),
        name => name.to_string(),
    };
    let style = doc.text_styles.get(&style_name);
    let true_type = style.map(|s| s.true_type_font.trim().to_string()).unwrap_or_default();
    let font_file = style.map(|s| s.font_file.trim().to_string()).unwrap_or_default();
    let is_shx = true_type.is_empty() && !font_file.to_ascii_lowercase().ends_with(".ttf");
    let font_name = if !true_type.is_empty() {
        true_type
    } else {
        std::path::Path::new(&font_file)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let height = match doc.header.text_height {
        h if h > 0.0 => h,
        _ => (arc.radius * 0.12).max(0.1),
    };
    let data = document::entities::ArcAlignedTextData {
        text: chars.iter().collect(),
        font_name,
        big_font_name: style.map(|s| s.big_font_file.clone()).unwrap_or_default(),
        style_name,
        center: arc.center,
        radius: arc.radius,
        x_scale: 1.0,
        text_size: height,
        character_spacing: 0.0,
        offset_from_arc: 0.0,
        right_offset: 0.0,
        left_offset: 0.0,
        start_angle: arc.start_angle,
        end_angle: arc.end_angle,
        reverse: false,
        text_direction: 1,
        alignment: 1,
        text_position: 1,
        bold: false,
        italic: false,
        underlined: false,
        character_set: 0,
        pitch_and_family: 34,
        is_shx,
        text_color: 256,
        normal: arc.normal,
        wizard_flag: true,
        arc_handle: arc.common.handle,
    };
    app.push_undo_snapshot(i, "ARCTEXT");
    app.commit_entity_handle(document::EntityType::Extended(Box::new(
        document::entities::ExtendedEntity {
            common: document::entities::EntityCommon::new(),
            data: document::entities::ExtendedEntityData::ArcAlignedText(data),
        },
    )));
    app.tabs[i].dirty = true;
    app.command_line.push_output(
        crate::tf!("ARCTEXT: placed {n} character(s) along the arc.").as_ref(),
    );
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ARCTEXT ",
    start: start_arctext_args,
});

fn start_textmask_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd
        .trim_start_matches('-')
        .trim_start_matches("TEXTMASK")
        .trim();
    let mut tokens = rest.split_whitespace();
    let first = tokens.next().unwrap_or("");
    if first.eq_ignore_ascii_case("OFF") || first.eq_ignore_ascii_case("REMOVE") {
        let handles: Vec<document::Handle> = app.tabs[i]
            .scene
            .selected_entities()
            .iter()
            .filter(|(_, e)| {
                matches!(
                    e,
                    document::EntityType::Text(_) | document::EntityType::MText(_)
                )
            })
            .map(|(h, _)| *h)
            .collect();
        let scope = (!handles.is_empty()).then_some(handles);
        let removed = app.remove_textmasks(i, scope);
        app.command_line
            .push_output(crate::tf!("TEXTMASK: removed {removed} mask(s).").as_ref());
        return Some(Task::none());
    }
    if first.eq_ignore_ascii_case("OFFSET") {
        match tokens
            .next()
            .and_then(crate::entities::common::parse_length)
        {
            Some(value) if value >= 0.0 => {
                crate::io::set_drawing_variable(
                    &mut app.tabs[i].scene.session.document,
                    TEXTMASK_OFFSET_VAR,
                    &value.to_string(),
                );
                app.tabs[i].dirty = true;
                app.command_line
                    .push_output(crate::tf!("TEXTMASK offset = {value}").as_ref());
            }
            Some(_) => app.command_line.push_error(
                crate::t!("TEXTMASK OFFSET: use a positive distance.").as_ref(),
            ),
            None => {
                let current = app
                    .textmask_offset(i)
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "auto".to_string());
                app.command_line
                    .push_output(crate::tf!("TEXTMASK offset = {current}").as_ref());
            }
        }
        return Some(Task::none());
    }

    let handles: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .filter(|(_, e)| {
            matches!(
                e,
                document::EntityType::Text(_) | document::EntityType::MText(_)
            )
        })
        .map(|(h, _)| *h)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    if handles.is_empty() {
        app.command_line
            .push_error(crate::t!("TEXTMASK: select text objects first.").as_ref());
        return Some(Task::none());
    }
    app.finish_pending_history(i);
    let undo_before = app.tabs[i].history.undo_stack.len();
    app.push_undo_snapshot(i, "TEXTMASK");
    let n = app.apply_textmasks(i, &handles);
    app.tabs[i]
        .scene
        .replace_selection(handles.iter().cloned().collect());
    app.tabs[i].dirty = true;
    app.command_line
        .push_output(crate::tf!("TEXTMASK: masked {n} text object(s).").as_ref());
    let task = app.dispatch_families("DRAWORDER FRONT", i);
    // The masks and the text put in front of them are one undo step.
    app.finish_pending_history(i);
    app.tabs[i].history.join_entries_from(undo_before);
    task
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "TEXTMASK ",
    start: start_textmask_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-TEXTMASK ",
    start: start_textmask_args,
});

fn start_textfit_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let target: f64 = match cmd
        .split_whitespace()
        .nth(1)
        .and_then(crate::entities::common::parse_length)
    {
        Some(v) if v > 0.0 => v,
        _ => {
            app.command_line.push_error(
                crate::t!("Usage: TEXTFIT <target width>   (fits selected text to that width)").as_ref(),
            );
            return Some(Task::none());
        }
    };
    let handles: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .filter(|(_, e)| matches!(e, document::EntityType::Text(_)))
        .map(|(h, _)| *h)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    if handles.is_empty() {
        app.command_line
            .push_error(crate::t!("TEXTFIT: select single-line text first.").as_ref());
        return Some(Task::none());
    }
    app.push_undo_snapshot(i, "TEXTFIT");
    let mut n = 0usize;
    for h in &handles {
        let wires = app.tabs[i].scene.wire_models_for(&[*h]);
        let (mut minx, mut maxx) = (f32::MAX, f32::MIN);
        for w in &wires {
            for p in &w.points {
                minx = minx.min(p[0]);
                maxx = maxx.max(p[0]);
            }
        }
        let cur_w = (maxx - minx) as f64;
        if cur_w <= 1e-9 {
            continue;
        }
        if let Some(document::EntityType::Text(t)) = app.tabs[i]
            .scene
            .session.document
            .entities_mut()
            .find(|e| e.common().handle == *h)
        {
            let old = if t.width_factor.abs() > 1e-9 {
                t.width_factor
            } else {
                1.0
            };
            t.width_factor = old * target / cur_w;
            n += 1;
        }
    }
    app.tabs[i].dirty = true;
    let changes: Vec<_> = handles
        .into_iter()
        .map(|handle| (handle, crate::scene::ChangeKind::Modified))
        .collect();
    app.tabs[i].scene.bump_entities(&changes);
    app.command_line.push_output(
        crate::tf!("TEXTFIT: fitted {n} text object(s) to width {target}.").as_ref(),
    );
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "TEXTFIT ",
    start: start_textfit_args,
});

/// TCASE <Upper|Lower|Sentence|Title> — change the case of the text in
/// selected text and multiline-text objects.
fn start_tcase(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::SelectThenKeywordCommand;
    let has_sel = !app.tabs[i].scene.selected_entities().is_empty();
    let c = SelectThenKeywordCommand::new(
        "TCASE",
        "TCASE  [Upper / Lower / Sentence / Title]:",
        vec![
            ("Upper", "UPPER", None),
            ("Lower", "LOWER", None),
            ("Sentence", "SENTENCE", None),
            ("Title", "TITLE", None),
        ],
        has_sel,
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TCASE"],
    start_tcase
));

/// TEXTMASK — place a wipeout mask sized to each selected text object's
/// extent and bring the text in front, so the mask hides whatever is
/// underneath while the text stays readable. (Same world-XY coordinate
/// space the WIPEOUT command uses.)
/// TEXTMASK                 mask the selection with the current offset
/// TEXTMASK OFFSET <n>      set the mask offset (drawing units)
/// TEXTMASK OFF             remove the masks from the selection (or all)
fn start_textmask(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::SelectThenValueCommand;
    let has_sel = !app.tabs[i].scene.selected_entities().is_empty();
    let c = SelectThenValueCommand::new(
        "TEXTMASK",
        "TEXTMASK  press Enter to mask, or OFFSET <n> / OFF:",
        has_sel,
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TEXTMASK", "-TEXTMASK"],
    start_textmask
));

/// TCIRCLE — enclose the selected text with circles, slots or
/// rectangles. Options in any order on one line:
/// TCIRCLE [Circles|Slots|Rectangles] [offset factor] [Constant|Variable]
/// Enter alone takes Circles, 0.35 × the text height, Variable.
fn start_tcircle(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::SelectThenValueCommand;
    let has_sel = !app.tabs[i].scene.selected_entities().is_empty();
    let c = SelectThenValueCommand::new(
        "TCIRCLE",
        "TCIRCLE  [Circles / Slots / Rectangles] [offset factor] [Constant / Variable] <Circles 0.35 Variable>:",
        has_sel,
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TCIRCLE"],
    start_tcircle
));

/// (text width fit)
/// TEXTFIT <width> — adjust the width factor of selected single-line
/// text so its rendered width matches the target.
fn start_textfit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::SelectThenValueCommand;
    let has_sel = !app.tabs[i].scene.selected_entities().is_empty();
    let c = SelectThenValueCommand::new("TEXTFIT", "TEXTFIT  target width:", has_sel);
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TEXTFIT"],
    start_textfit
));

/// (text sequential numbering)
/// TCOUNT [start] — prefix selected single-line text with sequential
/// numbers in reading order (top-to-bottom, then left-to-right).
fn start_tcount(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::TCountCommand;

    let has_sel = !app.tabs[i].scene.selected_entities().is_empty();
    let c = TCountCommand::new(has_sel);

    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TCOUNT"],
    start_tcount
));

/// ARCTEXT <text> — lay the text out as one Text entity per character
/// along the selected arc, each rotated to follow the tangent.
fn start_arctext(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::SelectThenValueCommand;
    let has_sel = !app.tabs[i].scene.selected_entities().is_empty();
    let c = SelectThenValueCommand::new(
        "ARCTEXT",
        "ARCTEXT  text to place along the arc:",
        has_sel,
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ARCTEXT"],
    start_arctext
));

#[cfg(test)]
mod typed_unit_tests {
    use crate::app::{Message, OpenCADStudio};

    #[test]
    fn textmask_offset_reads_a_length() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.session.document.header.insertion_units = 4;
        // An update seeds this thread's unit context from the drawing.
        let _ = app.update(Message::CommandInput(String::new()));
        let _ = app.run_command_line("TEXTMASK OFFSET 1cm");
        assert_eq!(app.textmask_offset(i), Some(10.0));
    }
}
