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

/// XPLODE's property overrides: the properties stamped on every object the
/// exploded references become.
#[derive(Default, Clone, Debug)]
struct XplodeOverrides {
    color: Option<document::types::Color>,
    layer: Option<String>,
    linetype: Option<String>,
    line_weight: Option<document::types::LineWeight>,
}

impl XplodeOverrides {
    /// Parse `COLOR <value> LAYER <name> LINETYPE <name> LINEWEIGHT <mm>` in
    /// any order. Keywords are case-insensitive; a keyword without a value, or
    /// a value the drawing cannot represent, is an error.
    fn parse(rest: &str) -> Result<Self, String> {
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        let mut overrides = Self::default();
        let mut index = 0;
        while index < tokens.len() {
            let key = tokens[index].to_ascii_uppercase();
            let Some(value) = tokens.get(index + 1) else {
                return Err(crate::tf!("XPLODE: {key} needs a value.").to_string());
            };
            match key.as_str() {
                "COLOR" | "COLOUR" | "C" => {
                    overrides.color = Some(
                        crate::ui::window::attman_dialog::parse_color(value).ok_or_else(|| {
                            crate::tf!("XPLODE: \"{value}\" is not a colour.").to_string()
                        })?,
                    );
                }
                "LAYER" | "LA" => overrides.layer = Some(value.to_string()),
                "LINETYPE" | "LT" => overrides.linetype = Some(value.to_string()),
                "LINEWEIGHT" | "LW" => {
                    overrides.line_weight = Some(
                        crate::ui::window::attman_dialog::parse_lineweight(value).ok_or_else(
                            || crate::tf!("XPLODE: \"{value}\" is not a lineweight.").to_string(),
                        )?,
                    );
                }
                other => {
                    return Err(crate::tf!(
                        "XPLODE: unknown property \"{other}\" (COLOR, LAYER, LINETYPE, LINEWEIGHT)."
                    )
                    .to_string());
                }
            }
            index += 2;
        }
        Ok(overrides)
    }
}

/// Stamp the requested overrides onto one exploded object.
fn apply_xplode_overrides(piece: &mut document::EntityType, overrides: &XplodeOverrides) {
    let common = piece.common_mut();
    if let Some(color) = overrides.color {
        common.color = color;
        common.color_name = None;
    }
    if let Some(layer) = &overrides.layer {
        common.layer = layer.clone();
    }
    if let Some(linetype) = &overrides.linetype {
        common.linetype = linetype.clone();
    }
    if let Some(line_weight) = overrides.line_weight {
        common.line_weight = line_weight;
    }
}

fn selected_edge_body(app: &OpenCADStudio, tab: usize) -> Option<document::Handle> {
    let scene = &app.tabs.get(tab)?.scene;
    let selected = scene.selected_handles_in_order();
    let [handle] = selected.as_slice() else {
        return None;
    };

    if matches!(
        scene.session.document.get_entity(*handle),
        Some(document::EntityType::Solid3D(_) | document::EntityType::Surface(_))
    ) {
        Some(*handle)
    } else {
        None
    }
}

/// The edges of `target` picked with Ctrl+click go into an edge command that
/// starts, as if picked at its prompt.
fn preselect_edges(
    app: &OpenCADStudio,
    tab: usize,
    target: Option<document::Handle>,
    command: &mut crate::modules::model::edge_cmd::SolidEdgeCommand,
) {
    let Some((handle, parts)) =
        target.and_then(|handle| Some((handle, app.tabs[tab].scene.session.picked_parts(handle)?)))
    else {
        return;
    };
    for (_, at) in parts.iter().filter(|(part, _)| **part & crate::scene::SUB_PART_EDGE != 0) {
        crate::command::CadCommand::on_entity_pick(command, handle, glam::DVec3::from_array(*at));
    }
}

fn solid_edge_sources(
    app: &mut OpenCADStudio,
    tab: usize,
) -> Vec<(document::Handle, ocs_solid::model::Brep)> {
    let handles = app.tabs[tab]
        .scene
        .session.document
        .entities()
        .filter_map(|entity| {
            matches!(
                entity,
                document::EntityType::Solid3D(_) | document::EntityType::Surface(_)
            )
            .then_some(entity.common().handle)
        })
        .collect::<Vec<_>>();
    app.tabs[tab].scene.restore_solid_models(&handles);
    handles
        .into_iter()
        .filter_map(|handle| {
            app.tabs[tab]
                .scene
                .models.solid_models
                .get(&handle)
                .cloned()
                .map(|body| (handle, body))
        })
        .collect()
}

impl OpenCADStudio {

    /// EXPLODE and BURST: break the selection into simple entities. BURST
    /// keeps a block reference's attribute values as text.
    fn explode_selection(&mut self, i: usize, keep_attributes: bool) {
        use crate::modules::draw::modify::explode::{
            apply_explode_replacements, plan_burst, plan_explode_in_context,
        };
        let selected: Vec<_> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .filter(|(handle, _)| {
                !self.tabs[i].scene.is_layer_locked(*handle)
                    && !self.tabs[i].scene.native_edit_disabled(*handle)
            })
            .collect();
        if selected.is_empty() {
            use crate::modules::draw::select::SelectObjectsCommand;
            let cmd = SelectObjectsCommand::new(if keep_attributes { "BURST" } else { "EXPLODE" });
            self.command_line.push_info(&cmd.prompt());
            self.tabs[i].active_cmd = Some(Box::new(cmd));
            return;
        }
        // EXPLMODE 0 keeps references that are not uniformly and positively
        // scaled whole.
        let selected: Vec<_> = if super::blockvars::explmode(&self.tabs[i].scene.session.document) == 0 {
            selected
                .into_iter()
                .filter(|(_, entity)| match entity {
                    document::EntityType::Insert(ins) => {
                        let (x, y, z) = (ins.x_scale(), ins.y_scale(), ins.z_scale());
                        let uniform = x > 0.0 && (x - y).abs() <= 1e-10 && (x - z).abs() <= 1e-10;
                        if !uniform {
                            self.command_line
                                .push_output("The object is not uniformly and positively scaled.");
                        }
                        uniform
                    }
                    _ => true,
                })
                .collect()
        } else {
            selected
        };
        let replacements = if keep_attributes {
            plan_burst(&selected, &self.tabs[i].scene.session.document)
        } else {
            // Each object explodes as it is drawn: one on the sheet as the
            // scale the sheet stores shows it, whatever viewport is picked
            // with it.
            let scene = &self.tabs[i].scene;
            let drawn_scale = scene.drawn_annotation_scales();
            selected
                .iter()
                .flat_map(|entry| {
                    plan_explode_in_context(
                        std::slice::from_ref(entry),
                        &scene.session.document,
                        drawn_scale(entry.0),
                    )
                })
                .collect::<Vec<_>>()
        };
        let exploded = replacements.len();
        if exploded > 0 {
            self.push_undo_snapshot(i, if keep_attributes { "BURST" } else { "EXPLODE" });
        }
        apply_explode_replacements(&mut self.tabs[i].scene, replacements);
        if exploded > 0 {
            self.tabs[i].dirty = true;
            self.refresh_properties();
            self.command_line.push_output(
                crate::tf!(
                    "{exploded} object(s) {}.",
                    if keep_attributes { "burst" } else { "exploded" }
                )
                .as_ref(),
            );
        } else if keep_attributes {
            self.command_line
                .push_info(crate::t!("BURST: no explodable objects selected.").as_ref());
        } else {
            self.command_line
                .push_info(crate::t!("EXPLODE: no explodable objects selected.").as_ref());
        }
    }

    /// XPLODE: explode the selection, then stamp the named properties on
    /// every object that came out of it.
    fn xplode_selection(&mut self, i: usize, overrides: &XplodeOverrides) {
        let selected: Vec<_> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .filter(|(handle, _)| !self.tabs[i].scene.is_layer_locked(*handle))
            .collect();
        if selected.is_empty() {
            use crate::modules::draw::select::SelectObjectsCommand;
            let cmd = SelectObjectsCommand::new("XPLODE");
            self.command_line.push_info(&cmd.prompt());
            self.tabs[i].active_cmd = Some(Box::new(cmd));
            return;
        }

        // A layer name is resolved to the layer's own spelling; a name no
        // layer has is refused rather than written to the pieces.
        let mut overrides = overrides.clone();
        if let Some(name) = &overrides.layer {
            let Some(layer) = self.tabs[i]
                .scene
                .session.document
                .layers
                .iter()
                .find(|layer| layer.name.eq_ignore_ascii_case(name))
            else {
                self.command_line
                    .push_error(crate::tf!("XPLODE: no layer named \"{name}\".").as_ref());
                return;
            };
            overrides.layer = Some(layer.name.clone());
        }

        use crate::modules::draw::modify::explode::plan_explode_in_context;
        // Each object explodes as it is drawn, as in `explode_selection`.
        let mut replacements: Vec<_> = {
            let scene = &self.tabs[i].scene;
            let drawn_scale = scene.drawn_annotation_scales();
            selected
                .iter()
                .flat_map(|entry| {
                    plan_explode_in_context(
                        std::slice::from_ref(entry),
                        &scene.session.document,
                        drawn_scale(entry.0),
                    )
                })
                .collect()
        };
        for (_, pieces) in &mut replacements {
            for piece in pieces {
                apply_xplode_overrides(piece, &overrides);
            }
        }
        let exploded = replacements.len();
        if exploded > 0 {
            self.push_undo_snapshot(i, "XPLODE");
        }
        crate::modules::draw::modify::explode::apply_explode_replacements(
            &mut self.tabs[i].scene,
            replacements,
        );
        if exploded > 0 {
            self.tabs[i].dirty = true;
            self.refresh_properties();
            self.command_line.push_output(
                crate::tf!("{exploded} object(s) exploded with new properties.").as_ref(),
            );
        } else {
            self.command_line
                .push_info(crate::t!("XPLODE: no explodable objects selected.").as_ref());
        }
    }

    /// The selected dimensions that are not on a locked layer.
    fn selected_editable_dimensions(&self, i: usize) -> Vec<document::Handle> {
        let scene = &self.tabs[i].scene;
        scene
            .selected_entities()
            .into_iter()
            .filter(|(handle, entity)| {
                matches!(entity, document::EntityType::Dimension(_))
                    && !scene.is_layer_locked(*handle)
            })
            .map(|(handle, _)| handle)
            .collect()
    }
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

fn start_dimjogged(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::jogged_radius_dim::JoggedRadiusDimensionCommand;
    let defaults = crate::scene::creation_style::current_dimension_defaults(
        &app.tabs[i].scene.session.document,
    );
    let new_cmd = JoggedRadiusDimensionCommand::new(defaults);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMJOGGED", "DIMJOG"],
    start_dimjogged
));

/// LEADER draws a leader line with an annotation; QLEADER is the same
/// quick leader-plus-annotation operation.
fn start_leader(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::leader_cmd::LeaderCommand;
    let defaults = crate::scene::creation_style::current_dimension_defaults(
        &app.tabs[i].scene.session.document,
    );
    let multiplier = app.tabs[i].scene.creation_annotation_multiplier();
    let new_cmd = LeaderCommand::with_defaults(defaults, multiplier);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LEADER", "QLEADER"],
    start_leader
));

/// MLEADER with the current style, scale and layer of tab `i`.
pub(super) fn mleader_command(
    app: &OpenCADStudio,
    i: usize,
) -> crate::modules::annotate::mleader_cmd::MLeaderCommand {
    use crate::modules::annotate::mleader_cmd::MLeaderCommand;
    let name = app.tabs[i]
        .scene
        .session.document
        .header
        .current_mleader_style_name
        .clone();
    let style =
        app.tabs[i]
            .scene
            .session.document
            .objects
            .iter()
            .find_map(|(handle, object)| match object {
                document::objects::ObjectType::MultiLeaderStyle(style)
                    if style.name.eq_ignore_ascii_case(&name) =>
                {
                    let mut style = style.clone();
                    style.handle = *handle;
                    Some(style)
                }
                _ => None,
            });
    let multiplier = app.tabs[i].scene.creation_annotation_multiplier();
    let block_sources = app.tabs[i]
        .scene
        .session.document
        .block_records
        .iter()
        .filter(|block| !block.name.is_empty() && !block.name.starts_with('*'))
        .map(|block| (block.name.clone(), block.handle))
        .collect();
    let layers = app.tabs[i]
        .scene
        .session.document
        .layers
        .iter()
        .map(|layer| layer.name.clone())
        .collect();
    let text_styles = app.tabs[i]
        .scene
        .session.document
        .text_styles
        .iter()
        .map(|style| (style.name.clone(), style.handle))
        .collect();
    style
        .map_or_else(MLeaderCommand::new, |style| {
            MLeaderCommand::with_style(*(style), multiplier)
        })
        .with_drawing_resources(block_sources, layers, text_styles)
        .with_layer(app.layer_variable(i, "MLEADERLAYER"))
}

fn start_mleader(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let new_cmd = mleader_command(app, i);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MLEADER"],
    start_mleader
));

fn start_tolerance(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_tolerance_dialog(None);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TOLERANCE"],
    start_tolerance
));

/// The text height and style the mechanical symbols are drawn with: the
/// current dimension style's, scaled as its dimensions are.
pub(super) fn symbol_text(app: &OpenCADStudio, i: usize) -> (f64, String) {
    let scene = &app.tabs[i].scene;
    let defaults = crate::scene::creation_style::current_dimension_defaults(&scene.session.document);
    let scale = if defaults.annotative {
        scene.creation_annotation_multiplier()
    } else {
        defaults.scale
    };
    (defaults.text_height * scale, defaults.text_style_name)
}

fn start_symbol(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    use crate::modules::annotate::{surface_symbol::SurfaceSymbolCommand, weld_symbol::WeldSymbolCommand};
    let (h, style) = symbol_text(app, i);
    let mut command: Box<dyn CadCommand> = if command_text.eq_ignore_ascii_case("WELDSYM") {
        Box::new(WeldSymbolCommand::new(h, style))
    } else {
        Box::new(SurfaceSymbolCommand::new(h, style))
    };
    let plane = if app.tabs[i].editing_model_space() {
        app.tabs[i].ucs_xform().working_plane()
    } else {
        crate::command::WorkingPlane::default()
    };
    command.set_working_plane(plane);
    app.command_line.push_info(&command.prompt());
    app.command_line.set_step_options(command.options());
    app.tabs[i].active_cmd = Some(command);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SURFSYM", "WELDSYM"],
    start_symbol
));

fn start_table(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.start_command_line_table();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["-TABLE"],
    start_table
));

fn start_tabledit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.table_edit_ui.table_edit_command_line = cmd == "-TABLEDIT" || app.script_answers();
    use crate::modules::annotate::table_cmd::TableditCommand;
    let cmd = TableditCommand::new();
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TABLEDIT", "-TABLEDIT"],
    start_tabledit
));

fn start_dimcontinue(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = app.dim_continue_command(i, false);
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMCONTINUE"],
    start_dimcontinue
));

fn start_dimbaseline(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = app.dim_baseline_command(i, false);
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMBASELINE"],
    start_dimbaseline
));

fn start_qdim(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::qdim::QdimCommand;
    // Spaced like DIMBASELINE: by the drawing's DIMDLI.
    let dim_spacing = app.current_dimdli(i);
    let selection = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(handle, entity)| crate::command::SelectionEntity {
            handle,
            entity: entity.clone(),
            surface_area: None,
        })
        .collect();
    let cmd =
        QdimCommand::new(selection, dim_spacing, app.prefs.quick_dimension_snap_priority);
    let priority = if app.prefs.quick_dimension_snap_priority == 1 {
        crate::t!("Associative dimension priority = Intersection")
    } else {
        crate::t!("Associative dimension priority = Endpoint")
    };
    app.command_line.push_output(&priority);
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["QDIM"],
    start_qdim
));

fn start_plotwindow(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::view::plot_window::PlotWindowCommand;
    let mut cmd = PlotWindowCommand::new();
    cmd.right = app.model_plot_view().right();
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PLOTWINDOW"],
    start_plotwindow
));

fn start_dview(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::view::dview::DviewCommand;
    let twist = {
        let scene = &app.tabs[i].scene;
        let roll = match scene.session.active_viewport {
            Some(_) => scene.navigation_camera().roll(),
            None => scene.view_state.camera.borrow().roll(),
        };
        -(roll as f64)
    };
    let cmd = DviewCommand::new(twist.rem_euclid(std::f64::consts::TAU));
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DVIEW"],
    start_dview
));

fn start_stretch(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    // With a prior selection the command goes directly to the base point
    // prompt, as it should behave. If selected by a crossing window, only
    // vertices within that window stretch (wholly enclosed objects move).
    // If selected without a crossing window (e.g. clicked or normal window),
    // the preselected objects move rigidly.
    // With no selection, the crossing window itself selects the objects (#338).
    use crate::modules::draw::modify::stretch::StretchCommand;
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .filter(|h| !app.tabs[i].scene.is_layer_locked(*h))
        .collect();
    let wires = if handles.is_empty() {
        Vec::new()
    } else {
        app.tabs[i].scene.wire_models_for(&handles)
    };

    let new_cmd = if handles.is_empty() {
        StretchCommand::new(handles, wires)
    } else {
        // Index the one tessellation by handle instead of asking the scene
        // for each handle again (and again for outsiders). An entity can
        // tessellate into several wires, so keep them all: the old per-handle
        // loop tested and boxed every one.
        let mut aabb_by_handle: std::collections::HashMap<document::Handle, Vec<[f64; 4]>> =
            std::collections::HashMap::new();
        for wire in &wires {
            let Some(handle) = crate::scene::Scene::handle_from_wire_name(&wire.name) else {
                continue;
            };
            aabb_by_handle
                .entry(handle)
                .or_default()
                .push(wire.aabb.map(f64::from));
        }

        let mut windows = Vec::new();
        if let Some((lo, hi)) = app.tabs[i].last_crossing_window {
            let min_x = lo[0].min(hi[0]);
            let min_y = lo[1].min(hi[1]);
            let max_x = lo[0].max(hi[0]);
            let max_y = lo[1].max(hi[1]);
            // StretchArea stores plane-local XY only; use a finite Z
            // so the box is accepted (non-finite corners are rejected).
            let win_min = glam::DVec3::new(min_x, min_y, 0.0);
            let win_max = glam::DVec3::new(max_x, max_y, 0.0);

            let overlaps = |[x0, y0, x1, y1]: [f64; 4]| {
                x0 <= max_x && x1 >= min_x && y0 <= max_y && y1 >= min_y
            };
            let touches = |h: document::Handle| {
                // A rounded display box can miss a small crossing window by
                // centimetres. Check the model before inferring a whole pick.
                aabb_by_handle
                    .get(&h)
                    .is_some_and(|boxes| boxes.iter().copied().any(overlaps))
                    || app.tabs[i]
                        .scene
                        .session
                        .document
                        .get_entity(h)
                        .and_then(crate::scene::entity_world_aabb_f64)
                        .is_some_and(overlaps)
            };

            if handles.iter().any(|h| touches(*h)) {
                windows.push((win_min, win_max));
                // Any handle that does not touch the crossing window was selected
                // outside it (e.g. individually picked), so it moves as a whole.
                for h in &handles {
                    if touches(*h) {
                        continue;
                    }
                    let Some(boxes) = aabb_by_handle.get(h) else {
                        continue;
                    };
                    for [x0, y0, x1, y1] in boxes {
                        if [x0, y0, x1, y1].iter().all(|v| v.is_finite()) {
                            windows.push((
                                glam::DVec3::new(x0 - 1e-4, y0 - 1e-4, 0.0),
                                glam::DVec3::new(x1 + 1e-4, y1 + 1e-4, 0.0),
                            ));
                        }
                    }
                }
            }
        }
        StretchCommand::preselected_with_windows(handles, wires, windows)
    };
    app.command_line.push_info(&new_cmd.prompt());
    app.command_line.set_step_options(new_cmd.options());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    app.push_ucs_to_cmd(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["STRETCH"],
    start_stretch
));

fn start_filletedge(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::edge_cmd::{EdgeOperation, SolidEdgeCommand};
    let target = selected_edge_body(app, i);
    let bodies = solid_edge_sources(app, i);
    let mut command = SolidEdgeCommand::new(
        EdgeOperation::Fillet,
        target,
        bodies,
        crate::scene::WireModel::SELECTED,
    );
    preselect_edges(app, i, target, &mut command);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FILLETEDGE", "SOLIDFILLET"],
    start_filletedge
));

fn start_blend(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::blend::BlendCommand;
    let all_entities: Vec<_> = app.tabs[i]
        .scene
        .visible_entities_for_edit(|_| true)
        .into_iter()
        .map(|(_, e)| e)
        .collect();
    let new_cmd = BlendCommand::new(all_entities);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BLEND", "BLE"],
    start_blend
));

fn start_array(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("ARRAYRECT");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::array::ArrayRectCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let new_cmd = ArrayRectCommand::new(handles, wires);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ARRAYRECT"],
    start_array
));

/// ARRAY: the objects, then the type, then the command for that type.
fn start_array_type(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let command: Box<dyn crate::command::CadCommand> = if app.tabs[i].scene.selected_entities().is_empty() {
        Box::new(crate::modules::draw::select::SelectObjectsCommand::new("ARRAY"))
    } else {
        Box::new(
            crate::command::KeywordCommand::new(
                "ARRAY",
                "ARRAY  Enter array type [Rectangular/PAth/POlar] <Rectangular>:",
                vec![
                    ("Rectangular", "RECTANGULAR", None),
                    ("PAth", "PATH", None),
                    ("POlar", "POLAR", None),
                ],
            )
            .with_default("RECTANGULAR"),
        )
    };
    app.command_line.push_info(&command.prompt());
    app.command_line.set_step_options(command.options());
    app.tabs[i].active_cmd = Some(command);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["ARRAY"], start_array_type));

/// `ARRAY <type>`: straight to the command for that type.
fn start_array_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let word = command_text.split_whitespace().nth(1)?;
    let command = [("PATH", "ARRAYPATH"), ("POLAR", "ARRAYPOLAR"), ("RECTANGULAR", "ARRAYRECT")]
        .into_iter()
        .find(|(kind, _)| kind.starts_with(word))
        .map(|(_, command)| command)?;
    Some(app.dispatch_command(command))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "ARRAY ", start: start_array_args });

/// ARRAYCLASSIC: the Array window for the selected objects (#4937).
fn start_arrayclassic(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("ARRAYCLASSIC");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
        return Some(app.finish_dispatch(command_text));
    }
    let (mut min, mut max) = (glam::DVec2::splat(f64::INFINITY), glam::DVec2::splat(f64::NEG_INFINITY));
    for wire in app.tabs[i].scene.wire_models_for(&handles) {
        let [x0, y0, x1, y1] = wire.aabb.map(f64::from);
        if [x0, y0, x1, y1].iter().all(|v| v.is_finite() && v.abs() < 1e15) {
            min = min.min(glam::DVec2::new(x0, y0));
            max = max.max(glam::DVec2::new(x1, y1));
        }
    }
    let (size, middle) = if min.x <= max.x {
        (max - min, (min + max) * 0.5)
    } else {
        (glam::DVec2::ZERO, glam::DVec2::ZERO)
    };
    let (row, column) = crate::modules::draw::modify::array::default_rect_spacing(size.x, size.y);
    app.dialogs.array_classic = Some(crate::ui::window::array_classic::State::new(
        handles,
        [middle.x, middle.y],
        row,
        column,
    ));
    app.active_modal = Some(crate::app::ModalKind::ArrayClassic);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ARRAYCLASSIC"],
    start_arrayclassic
));

fn start_arraypolar(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("ARRAYPOLAR");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::array::ArrayPolarCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let new_cmd = ArrayPolarCommand::new(handles, wires);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ARRAYPOLAR"],
    start_arraypolar
));

fn start_arraypath(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("ARRAYPATH");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::array::ArrayPathCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let all_entities: Vec<_> = app.tabs[i]
            .scene
            .visible_entities_for_edit(|_| true)
            .into_iter()
            .map(|(_, e)| e)
            .collect();
        let new_cmd = ArrayPathCommand::new(handles, wires, all_entities);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ARRAYPATH"],
    start_arraypath
));

fn start_array3d(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("ARRAY3D");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::array::Array3DCommand;
        let new_cmd = Array3DCommand::new(handles);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ARRAY3D", "3DARRAY"],
    start_array3d
));

fn start_chamferedge(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::edge_cmd::SolidEdgeCommand;
    let target = selected_edge_body(app, i);
    let header = &app.tabs[i].scene.session.document.header;
    let distances = (header.chamfer_distance_a, header.chamfer_distance_b);
    let bodies = solid_edge_sources(app, i);
    let mut command = SolidEdgeCommand::new_chamfer(
        target,
        bodies,
        crate::scene::WireModel::SELECTED,
        distances,
    );
    preselect_edges(app, i, target, &mut command);
    let distances = command.chamfer_distances();
    app.command_line.push_output(
        crate::tf!(
            "Distance1 = {:.4}, Distance2 = {:.4}",
            distances.0,
            distances.1
        )
        .as_ref(),
    );
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CHAMFEREDGE", "SOLIDCHAMFER"],
    start_chamferedge
));

fn start_explode(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.explode_selection(i, cmd == "BURST");
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EXPLODE", "BURST"],
    start_explode
));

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

fn start_offset(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::offset::{is_offsettable, OffsetCommand};
    let all_entities: Vec<_> = app.tabs[i]
        .scene
        .visible_entities_for_edit(|_| true)
        .into_iter()
        .map(|(_, e)| e)
        .collect();
    // Pick-first (#422): with offsettable objects already selected,
    // skip the distance and pick steps and open on the live side
    // preview.
    let preselected: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(_, e)| e.clone())
        .filter(is_offsettable)
        .collect();
    let new_cmd = if preselected.is_empty() {
        OffsetCommand::new(all_entities)
    } else {
        OffsetCommand::with_selection(all_entities, preselected)
    };
    app.command_line
        .push_info(&crate::modules::draw::modify::offset::current_settings_line());
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["OFFSET"],
    start_offset
));

fn start_extrim(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::trim::{is_trim_boundary_entity, ExtrimCommand};
    let all = app.tabs[i]
        .scene
        .visible_entities_for_edit(is_trim_boundary_entity);
    let new_cmd = ExtrimCommand::new(all);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EXTRIM"],
    start_extrim
));

fn start_extend(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::trim::{is_trim_boundary_entity, ExtendCommand};
    // A linear or aligned dimension is extended but never bounds (#3434).
    let entities = app.tabs[i].scene.visible_entities_for_edit(|entity| {
        is_trim_boundary_entity(entity) || matches!(entity, document::EntityType::Dimension(_))
    });
    let initial_edges: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .filter(|(_, entity)| {
            is_trim_boundary_entity(entity)
                || matches!(entity, document::EntityType::Insert(_))
        })
        .map(|(handle, _)| handle)
        .collect();
    let frame = trim_projection_frame(app, i);
    let all_entities = frame.entities_in(entities.into_iter().map(|(_, e)| e).collect());
    let block_boundaries = trim_block_boundaries(app, i)
        .into_iter()
        .map(|(handle, entities)| (handle, frame.entities_in(entities)))
        .collect();
    let mut new_cmd =
        ExtendCommand::with_block_boundaries(all_entities, block_boundaries, initial_edges);
    new_cmd.frame = frame;
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EXTEND"],
    start_extend
));

fn start_dimoverride(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::dimoverride::DimOverrideCommand;
    let document = &app.tabs[i].scene.session.document;
    let style = document
        .dim_styles
        .iter()
        .find(|style| {
            style
                .name
                .eq_ignore_ascii_case(&document.header.current_dimstyle_name)
        })
        .cloned();
    let named = crate::modules::annotate::dimoverride::NamedValues {
        defaults: style
            .as_ref()
            .map(|style| {
                let block = |handle: document::Handle| {
                    document
                        .block_records
                        .iter()
                        .find(|record| !handle.is_null() && record.handle == handle)
                        .map_or_else(
                            || "ClosedFilled".to_string(),
                            |record| record.name.clone(),
                        )
                };
                vec![
                    ("DIMBLK".to_string(), block(style.dimblk)),
                    ("DIMBLK1".to_string(), block(style.dimblk1)),
                    ("DIMBLK2".to_string(), block(style.dimblk2)),
                    ("DIMLDRBLK".to_string(), block(style.dimldrblk)),
                    ("DIMTXSTY".to_string(), style.dimtxsty.clone()),
                ]
            })
            .unwrap_or_default(),
        blocks: document
            .block_records
            .iter()
            .map(|record| record.name.clone())
            .collect(),
        text_styles: document
            .text_styles
            .iter()
            .filter(|style| !style.is_shape_file && !style.name.is_empty())
            .map(|style| style.name.clone())
            .collect(),
    };
    let cmd = DimOverrideCommand::new(style, named);
    app.command_line.push_info(&cmd.prompt());
    app.command_line.set_step_options(cmd.options());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMOVERRIDE"],
    start_dimoverride
));

/// DIMREASSOCIATE's Disassociated: every dimension of the space
/// without associations.
fn start_dimreassociate_disassociated(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let scene = &app.tabs[i].scene;
    let handles: Vec<document::Handle> = scene
        .session.document
        .entities()
        .filter_map(|entity| match entity {
            document::EntityType::Dimension(dimension) => {
                Some(dimension.base().common.handle)
            }
            _ => None,
        })
        .filter(|&handle| {
            scene.session.document.get_entity(handle).is_some_and(|entity| {
                entity.common().owner_handle == scene.current_layout_block_handle_pub()
            }) && scene.session.dimension_association(handle).is_none()
                && !scene.is_layer_locked(handle)
        })
        .collect();
    app.tabs[i].scene.session.deselect_all();
    if handles.is_empty() {
        return Some(app.finish_dispatch(cmd));
    }
    let found = handles.len();
    app.command_line.push_output(&crate::tf!("{found} found"));
    app.tabs[i].scene.select_entities(&handles);
    Some(app.dispatch_command("DIMREASSOCIATE"))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_DIMREASSOCIATE_DISASSOCIATED"],
    start_dimreassociate_disassociated
));

/// DIMREGEN: solve every association against the current geometry,
/// drop each generated picture, and report what could not be solved.
fn start_dimregen(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::scene::ChangeKind;
    let (refreshed, broken, pictures, total, associated) = {
        let scene = &mut app.tabs[i].scene;
        let dimensions: Vec<document::Handle> = scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Dimension(dimension) => {
                    Some(dimension.base().common.handle)
                }
                _ => None,
            })
            .collect();
        let associated: Vec<document::Handle> = dimensions
            .iter()
            .copied()
            .filter(|handle| scene.session.dimension_association(*handle).is_some())
            .collect();
        // Every entity counts as changed: DIMREGEN is the explicit
        // "solve the associations again" pass. Entities live in
        // their own table, not in `objects` (which holds the
        // association records themselves), so walking objects
        // would never match a source handle.
        let changes: Vec<(document::Handle, ChangeKind)> = scene
            .session.document
            .entities()
            .map(|entity| (entity.common().handle, ChangeKind::Modified))
            .collect();
        let refreshed = scene.refresh_associative_dimensions(&changes);
        let mut broken = Vec::new();
        for handle in &associated {
            let status = scene.dimension_association_status(*handle);
            if status.iter().any(|(_, state)| {
                !matches!(state, crate::scene::ReferenceStatus::Resolved)
            }) {
                broken.push(*handle);
            }
        }
        // Pictures saved with a dimension bypass generated
        // rendering, so they are dropped after a resolved solve.
        let pictures: Vec<document::Handle> = scene
            .session.document
            .entities()
            .filter(|entity| {
                matches!(entity, document::EntityType::Dimension(d)
                    if !d.base().block_name.is_empty())
            })
            .map(|entity| entity.common().handle)
            .collect();
        (
            refreshed,
            broken,
            pictures,
            dimensions.len(),
            associated.len(),
        )
    };
    if !refreshed.is_empty() || !pictures.is_empty() {
        app.push_undo_snapshot(i, "DIMREGEN");
        for &handle in &pictures {
            app.tabs[i].scene.invalidate_dim_block_recorded(handle);
        }
        app.tabs[i].scene.bump_entities(&refreshed);
        app.tabs[i].dirty = true;
    }
    app.command_line.push_output(
        crate::tf!(
            "DIMREGEN: {} updated, {} broken, {} without association.",
            refreshed.len(),
            broken.len(),
            total.saturating_sub(associated)
        )
        .as_ref(),
    );
    for handle in broken {
        app.command_line.push_output(
            crate::tf!(
                "  Dimension {:X} has a reference that no longer resolves.",
                handle.value()
            )
            .as_ref(),
        );
    }
    app.refresh_properties();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMREGEN"],
    start_dimregen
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

fn start_table_link_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.place_command_line_link_table(&cmd["-TABLE _LINK ".len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-TABLE _LINK ",
    start: start_table_link_args,
});

/// ZOOM CENTER x y z <nX | height>: the view centred on the point,
/// magnified by n or showing `height` drawing units top to bottom.
fn start_zoom_center_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let words: Vec<&str> = cmd["ZOOM CENTER ".len()..].split_whitespace().collect();
    let coord = |k: usize| {
        words
            .get(k)
            .and_then(|w| crate::entities::common::parse_length(w))
    };
    let (Some(x), Some(y), Some(z), Some(value)) =
        (coord(0), coord(1), coord(2), words.get(3))
    else {
        app.command_line
            .push_error("Usage: ZOOM CENTER <x> <y> <z> <height|nX>");
        return Some(Task::none());
    };
    let current = 2.0 * f64::from(app.tabs[i].scene.navigation_camera().ortho_size());
    let value = value.to_ascii_uppercase();
    let height = match value.strip_suffix('X') {
        // `nX` magnifies by a factor; a bare value is a height in drawing units.
        Some(n) => {
            crate::entities::entry::parse_entry(n, crate::entities::entry::EntryKind::Scalar)
                .ok()
                .map(|n| current / n)
        }
        None => crate::entities::common::parse_length(&value),
    }
    .filter(|h| h.is_finite() && *h > 0.0);
    if let Some(h) = height {
        let half = glam::DVec3::new(h, h, 0.0) * 0.5;
        let c = glam::DVec3::new(x, y, z);
        app.tabs[i].scene.remember_current_view();
        app.tabs[i].scene.zoom_to_window(c - half, c + half);
    } else {
        app.command_line
            .push_error(crate::t!("Value must be positive and nonzero.").as_ref());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ZOOM CENTER ",
    start: start_zoom_center_args,
});

fn start_xplode_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    match XplodeOverrides::parse(&cmd["XPLODE ".len()..]) {
        Ok(overrides) => app.xplode_selection(i, &overrides),
        Err(message) => app.command_line.push_error(&message),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "XPLODE ",
    start: start_xplode_args,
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

fn start_dimoverride_apply_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let spec = cmd.trim_start_matches("DIMOVERRIDE_APPLY ").trim();
    // Arrowhead blocks and the text style are written as handles,
    // resolved (a standard arrowhead's block made) once here.
    use crate::modules::annotate::dimoverride::NAMED_VALUE_VARS;
    let mut handle_values = Vec::new();
    let spec: String = spec
        .split(';')
        .filter(|entry| {
            let (name, value) = entry.split_once('=').unwrap_or((entry, ""));
            let name = name.trim().to_ascii_uppercase();
            if !NAMED_VALUE_VARS.contains(&name.as_str()) {
                return true;
            }
            handle_values.push((name, value.trim().to_string()));
            false
        })
        .collect::<Vec<_>>()
        .join(";");
    let spec = spec.as_str();
    let mut resolved_handles = Vec::new();
    for (name, value) in handle_values {
        use crate::entities::dim_override as dov;
        let doc = &mut app.tabs[i].scene.session.document;
        let (code, handle) = if name == "DIMTXSTY" {
            let found = doc
                .text_styles
                .iter()
                .find(|style| style.name.eq_ignore_ascii_case(&value))
                .map(|style| style.handle);
            (dov::DIMTXSTY, found)
        } else {
            let code = match name.as_str() {
                "DIMBLK" => dov::DIMBLK,
                "DIMBLK1" => dov::DIMBLK1,
                "DIMBLK2" => dov::DIMBLK2,
                _ => dov::DIMLDRBLK,
            };
            let block = crate::entities::arrowheads::typed_standard_block(&value)
                .map(str::to_string)
                .unwrap_or(value.clone());
            (code, crate::entities::arrowheads::resolve(doc, &block))
        };
        if let Some(handle) = handle {
            resolved_handles.push((code, document::xdata::XDataValue::Handle(handle)));
        }
    }
    let values = if spec.eq_ignore_ascii_case("CLEAR") {
        Vec::new()
    } else if spec.trim().is_empty() {
        resolved_handles.clone()
    } else {
        match crate::modules::annotate::dimoverride::parse_spec(spec) {
            Ok(mut values) if !values.is_empty() || !resolved_handles.is_empty() => {
                values.extend(resolved_handles.iter().cloned());
                values
            }
            Ok(_) => return Some(app.finish_dispatch(cmd)),
            Err(entry) => {
                app.command_line.push_error(
                    crate::tf!("DIMOVERRIDE: invalid override \"{entry}\".").as_ref(),
                );
                return Some(app.finish_dispatch(cmd));
            }
        }
    };
    let handles = app.selected_editable_dimensions(i);
    if app.tabs[i].scene.selected_handles_in_order().is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let sel = SelectObjectsCommand::routed("DIMOVERRIDE", cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else if handles.is_empty() {
        app.command_line.push_error(
            crate::t!("DIMOVERRIDE: no editable dimensions were selected.").as_ref(),
        );
    } else {
        use crate::entities::dim_override as dov;
        app.push_undo_snapshot(i, "DIMOVERRIDE");
        for &handle in &handles {
            let doc = &mut app.tabs[i].scene.session.document;
            if values.is_empty() {
                dov::replace(doc, handle, Vec::new());
            }
            for (code, value) in &values {
                dov::set(doc, handle, *code, Some(value.clone()));
            }
        }
        app.invalidate_property_targets(i, &handles);
        app.tabs[i].dirty = true;
        app.refresh_properties();
        app.command_line.push_output(
            crate::tf!("DIMOVERRIDE: updated {} dimension(s).", handles.len()).as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DIMOVERRIDE_APPLY ",
    start: start_dimoverride_apply_args,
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

/// Apply the current dimension style to the selected dimensions.
/// Overrides are cleared by default, as the reference asks; KEEP
/// leaves them in place.
fn start_dimupdate_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let argument = cmd
        .strip_prefix("DIMUPDATE")
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let keep = matches!(argument.as_str(), "KEEP" | "YES" | "Y");
    let handles = app.selected_editable_dimensions(i);
    if app.tabs[i].scene.selected_handles_in_order().is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let sel = SelectObjectsCommand::routed("DIMUPDATE", cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else if handles.is_empty() {
        app.command_line.push_error(
            crate::t!("DIMUPDATE: no editable dimensions were selected.").as_ref(),
        );
    } else {
        use crate::entities::dim_override as dov;
        let style = app.tabs[i]
            .scene
            .session.document
            .header
            .current_dimstyle_name
            .clone();
        app.push_undo_snapshot(i, "DIMUPDATE");
        let mut updated = 0usize;
        let mut current = 0usize;
        for handle in &handles {
            if !keep {
                dov::replace(&mut app.tabs[i].scene.session.document, *handle, Vec::new());
                crate::entities::property_link::prune(
                    &mut app.tabs[i].scene.session.document,
                    *handle,
                );
            }
            let already = matches!(
                app.tabs[i].scene.session.document.get_entity(*handle),
                Some(document::EntityType::Dimension(dimension))
                    if dimension.base().style_name.eq_ignore_ascii_case(&style)
            );
            if let Some(document::EntityType::Dimension(dimension)) =
                app.tabs[i].scene.session.document.get_entity_mut(*handle)
            {
                dimension.base_mut().style_name = style.clone();
                crate::entities::dimension::reset_automatic_text_position(
                    dimension.base_mut(),
                );
            }
            app.tabs[i].scene.invalidate_dim_block_recorded(*handle);
            if already {
                current += 1;
            } else {
                updated += 1;
            }
        }
        app.tabs[i].dirty = true;
        app.refresh_properties();
        app.command_line.push_output(
            crate::tf!(
                "DIMUPDATE: applied '{}' to {} dimension(s), {} already current; overrides {}.",
                style,
                updated,
                current,
                if keep { "kept" } else { "cleared" }
            )
            .as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMUPDATE"],
    start_dimupdate_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DIMUPDATE ",
    start: start_dimupdate_args,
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

fn start_table_2(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_table_insert();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TABLE"],
    start_table_2
));

fn start_zoom_extents_all(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].scene.remember_current_view();
    app.tabs[i].scene.fit_all_model_viewports();
    app.command_line
        .push_output(crate::t!("Zoom Extents — All Viewports").as_ref());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &[
        "ZOOM EXTENTS ALL",
        "ZOOM EXTENTS ALL VIEWPORTS",
        "ZOOM EA",
        "ZEA"
    ],
    start_zoom_extents_all
));

fn start_zoom_extents(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].scene.remember_current_view();
    app.tabs[i].scene.fit_all();
    // It regenerates (measured: temporary graphics go, an open Traverse
    // Editor draws its labels again).
    app.tabs[i].scene.clear_temp_graphics();
    app.traverse_after_regen();
    app.command_line
        .push_output(crate::t!("Zoom Extents").as_ref());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ZOOM EXTENTS", "ZOOM E", "ZOOMEXTENTS", "ZE"],
    start_zoom_extents
));

fn start_zoom_in(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].scene.remember_current_view();
    app.tabs[i].scene.zoom_camera(1.0 / 1.5);
    app.command_line.push_output(crate::t!("Zoom In").as_ref());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ZOOM IN", "ZOOM I", "ZI"],
    start_zoom_in
));

fn start_zoom_out(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].scene.remember_current_view();
    app.tabs[i].scene.zoom_camera(1.5);
    app.command_line
        .push_output(crate::t!("Zoom Out").as_ref());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ZOOM OUT", "ZO"],
    start_zoom_out
));

/// ZOOM ALL — fit the configured drawing limits.
fn start_zoom_all(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].scene.remember_current_view();
    app.tabs[i].scene.fit_all_with_limits();
    app.tabs[i].scene.clear_temp_graphics();
    app.traverse_after_regen();
    app.command_line
        .push_output(crate::t!("Zoom All").as_ref());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ZOOM ALL", "ZOOM A", "ZA"],
    start_zoom_all
));

fn start_zoom_previous(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].scene.restore_previous_view() {
        app.command_line
            .push_output(crate::t!("Zoom Previous").as_ref());
    } else {
        app.command_line
            .push_error(crate::t!("ZOOM: no previous view.").as_ref());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ZOOM PREVIOUS", "ZOOM P", "ZP"],
    start_zoom_previous
));

fn start_zoom_next(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].scene.restore_next_view() {
        app.command_line
            .push_output(crate::t!("Zoom Next").as_ref());
    } else {
        app.command_line
            .push_error(crate::t!("ZOOM: no next view.").as_ref());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ZOOM NEXT", "ZOOM N", "ZN"],
    start_zoom_next
));

fn start_zoom_object(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(handle, _)| handle)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let command = SelectObjectsCommand::new("ZOOM OBJECT");
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else {
        app.tabs[i].scene.remember_current_view();
        if app.tabs[i].scene.zoom_to_entities(&handles) {
            app.command_line
                .push_output(crate::t!("Zoom Object").as_ref());
        } else {
            app.command_line.push_error(
                crate::t!("ZOOM: selected objects have no visible bounds.").as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ZOOM OBJECT", "ZOOM O", "ZOBJ"],
    start_zoom_object
));

fn start_zoom_dynamic(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].zoom_dynamic_mode = true;
    app.clear_navigation_hover(i);
    app.command_line.push_output(
        crate::t!(
            "ZOOM Dynamic: drag horizontally to pan and vertically to zoom. Press Esc to exit."
        )
        .as_ref(),
    );
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ZOOM DYNAMIC", "ZOOM D", "ZD"],
    start_zoom_dynamic
));

fn start_fillet(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if selected_edge_body(app, i).is_some() {
        use crate::modules::model::edge_cmd::{EdgeOperation, SolidEdgeCommand};
        let target = selected_edge_body(app, i);
        let bodies = solid_edge_sources(app, i);
        let mut command = SolidEdgeCommand::new(
            EdgeOperation::Fillet,
            target,
            bodies,
            crate::scene::WireModel::SELECTED,
        );
        preselect_edges(app, i, target, &mut command);
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else {
        use crate::modules::draw::modify::fillet::FilletCommand;
        let entities: Vec<_> = app.tabs[i].scene.visible_entities_for_edit(|_| true);
        let all_entities: Vec<_> = entities.into_iter().map(|(_, e)| e).collect();
        let new_cmd = FilletCommand::new(
            crate::modules::draw::defaults::get_fillet_radius(),
            all_entities,
        );
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FILLET"],
    start_fillet
));

fn start_chamfer(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if selected_edge_body(app, i).is_some() {
        use crate::modules::model::edge_cmd::SolidEdgeCommand;
        let target = selected_edge_body(app, i);
        let header = &app.tabs[i].scene.session.document.header;
        let distances = (header.chamfer_distance_a, header.chamfer_distance_b);
        let bodies = solid_edge_sources(app, i);
        let mut command = SolidEdgeCommand::new_chamfer(
            target,
            bodies,
            crate::scene::WireModel::SELECTED,
            distances,
        );
        preselect_edges(app, i, target, &mut command);
        let distances = command.chamfer_distances();
        app.command_line.push_output(
            crate::tf!(
                "Distance1 = {:.4}, Distance2 = {:.4}",
                distances.0,
                distances.1
            )
            .as_ref(),
        );
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else {
        use crate::modules::draw::modify::fillet::ChamferCommand;
        let entities: Vec<_> = app.tabs[i].scene.visible_entities_for_edit(|_| true);
        let all_entities: Vec<_> = entities.into_iter().map(|(_, e)| e).collect();
        let new_cmd = ChamferCommand::new(
            crate::modules::draw::defaults::get_chamfer_dist1(),
            all_entities,
        );
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CHAMFER"],
    start_chamfer
));

/// XPLODE — explode, then give every resulting object the
/// properties named on the command line.
fn start_xplode(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.xplode_selection(i, &XplodeOverrides::default());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["XPLODE"],
    start_xplode
));

/// The contents of every visible block reference, in world space, as
/// TRIM/EXTEND boundaries tagged with the reference's handle. An external
/// reference counts too (#5127): its objects only bound, never change, so
/// the EXPLODE refusal of xrefs does not apply here.
fn trim_block_boundaries(
    app: &OpenCADStudio,
    i: usize,
) -> Vec<(document::Handle, Vec<document::EntityType>)> {
    use crate::modules::draw::modify::trim::is_trim_boundary_entity;
    let visible_inserts = app.tabs[i].scene.visible_entities_for_edit(|entity| {
        matches!(entity, document::EntityType::Insert(_))
    });
    let document = &app.tabs[i].scene.session.document;
    visible_inserts
        .into_iter()
        .filter_map(|entity| {
            let (handle, entity) = entity;
            let document::EntityType::Insert(insert) = entity else {
                return None;
            };
            let mut pieces = Vec::new();
            let mut open = vec![(insert, 0)];
            while let Some((insert, depth)) = open.pop() {
                let Some(children) = insert
                    .block_entities_from_document(document)
                    .or_else(|| xref_block_entities(document, &insert.block_name))
                else {
                    continue;
                };
                for child in insert.explode(&children) {
                    if crate::scene::block_construction::is_construction(child.common()) {
                        continue;
                    }
                    match child {
                        // A block inside the block cuts through its own
                        // contents; the limit stops one that holds itself.
                        document::EntityType::Insert(nested) => {
                            if depth < 16 {
                                open.push((nested, depth + 1));
                            }
                        }
                        // Only what can cut: text, fills and dimensions
                        // would only cost memory.
                        child if is_trim_boundary_entity(&child) => pieces.push(child),
                        _ => {}
                    }
                }
            }
            Some((handle, pieces))
        })
        .collect()
}

/// A resolved external reference's objects, moved so its base point is at
/// the origin, as `block_entities_from_document` gives an ordinary block's.
fn xref_block_entities(
    document: &document::Document,
    block_name: &str,
) -> Option<Vec<document::EntityType>> {
    let record = document.block_records.get(block_name)?;
    if !(record.flags.is_xref || record.flags.is_xref_overlay) {
        return None;
    }
    let base = match document.get_entity(record.block_entity_handle) {
        Some(document::EntityType::Block(block)) => block.base_point,
        _ => record.base_point,
    };
    let to_base = document::types::Transform::from_translation(base * -1.0);
    Some(
        record
            .entity_handles
            .iter()
            .filter_map(|handle| document.get_entity(*handle))
            .map(|entity| {
                let mut entity = entity.clone();
                crate::entities::transform::place_entity(&mut entity, &to_base);
                entity
            })
            .collect(),
    )
}

/// The plane TRIM and EXTEND work in (PROJMODE): the current UCS, or with 2
/// the view, so that curves at different depths meet where they cross on
/// screen (#5407). A UCS seen edge-on flattens everything to a line there, so
/// the view is used then too.
fn trim_projection_frame(
    app: &OpenCADStudio,
    i: usize,
) -> crate::modules::draw::modify::trim::ProjectionFrame {
    use crate::entities::ucs_xform::UcsXform;
    let rotation = app.tabs[i].scene.active_camera_rotation();
    let ucs = app.tabs[i].ucs_xform();
    let view_z = (rotation * glam::Vec3::Z).as_dvec3();
    let edge_on = ucs.axes().3.dot(view_z).abs() < 1e-6;
    let frame = if app.prefs.proj_mode == 2 || edge_on {
        // The camera turns in f32: clear its rounding noise, so a front view's
        // axes are exactly world X and Z and curves keep exact normals.
        let axis = |v: glam::Vec3| {
            let [x, y, z] = v
                .as_dvec3()
                .to_array()
                .map(|c| if c.abs() < 1e-6 { 0.0 } else { c });
            document::types::Vector3::new(x, y, z)
        };
        let mut view = document::tables::Ucs::new("*VIEW*");
        view.x_axis = axis(rotation * glam::Vec3::X);
        view.y_axis = axis(rotation * glam::Vec3::Y);
        view.origin = app.tabs[i]
            .active_ucs
            .as_ref()
            .map_or(document::types::Vector3::ZERO, |ucs| ucs.origin);
        UcsXform::from_ucs(&view)
    } else {
        ucs
    };
    crate::modules::draw::modify::trim::ProjectionFrame::new(frame)
}

fn start_trim(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::trim::{is_trim_boundary_entity, TrimCommand};
    // Only curves cut or get cut: text and the like stay out of
    // the working copy (#1978), and a block reference cuts only
    // through its contents, added below (#2192). HATCH fills have
    // their own renderer, so visible top-level hatches are added
    // for the hatch trim solver. A multiline is trimmed but never
    // cuts (#2068), and so is a linear or aligned dimension (#3434).
    let mut entities = app.tabs[i].scene.visible_entities_for_edit(|entity| {
        is_trim_boundary_entity(entity)
            || matches!(
                entity,
                document::EntityType::MLine(_) | document::EntityType::Dimension(_)
            )
    });
    let mut seen: std::collections::HashSet<document::Handle> =
        entities.iter().map(|(handle, _)| *handle).collect();
    for handle in app.tabs[i].scene.visible_hatch_handles_for_edit() {
        if seen.insert(handle) {
            if let Some(entity) =
                app.tabs[i].scene.session.document.get_entity(handle).cloned()
            {
                entities.push((handle, entity));
            }
        }
    }
    let initial_edges: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .filter(|(_, entity)| {
            is_trim_boundary_entity(entity)
                || matches!(entity, document::EntityType::Insert(_))
        })
        .map(|(handle, _)| handle)
        .collect();
    let frame = trim_projection_frame(app, i);
    let all_entities = frame.entities_in(entities.into_iter().map(|(_, e)| e).collect());
    let block_boundaries = trim_block_boundaries(app, i)
        .into_iter()
        .map(|(handle, entities)| (handle, frame.entities_in(entities)))
        .collect();
    let mut new_cmd = TrimCommand::with_block_boundaries(
        all_entities,
        block_boundaries,
        initial_edges,
    );
    new_cmd.frame = frame;
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TRIM"],
    start_trim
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

/// DIMOVERRIDELIST: print every dimension variable that the
/// selected dimensions override, one `DIMTXT = 4.0000` line per
/// variable, or "No overrides." when none is overridden.
fn start_dimoverridelist(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handles = app.selected_editable_dimensions(i);
    if handles.is_empty() {
        app.command_line
            .push_output(crate::t!("No dimensions selected.").as_ref());
        return Some(app.finish_dispatch(cmd));
    }
    use crate::entities::dim_override as dov;
    let doc = &app.tabs[i].scene.session.document;
    let block_name = |handle: document::Handle| {
        doc.block_records
            .iter()
            .find(|record| record.handle == handle)
            .map(|record| record.name.clone())
            .unwrap_or_else(|| "?".to_string())
    };
    let style_name = |handle: document::Handle| {
        doc.text_styles
            .iter()
            .find(|style| style.handle == handle)
            .map(|style| style.name.clone())
            .unwrap_or_else(|| "?".to_string())
    };
    let format_value = |code: i16, value: &document::xdata::XDataValue| {
        use document::xdata::XDataValue as V;
        match value {
            V::Real(v) => dov::real_text(code, *v),
            V::Integer16(v) => v.to_string(),
            V::Integer32(v) => v.to_string(),
            V::String(s) => s.clone(),
            V::Handle(handle) => {
                if code == dov::DIMTXSTY {
                    style_name(*handle)
                } else if matches!(code, dov::DIMBLK | dov::DIMBLK1 | dov::DIMBLK2 | dov::DIMLDRBLK) {
                    block_name(*handle)
                } else {
                    handle.to_string()
                }
            }
            other => format!("{other:?}"),
        }
    };
    let mut any = false;
    for handle in &handles {
        let Some(entity) = doc.get_entity(*handle) else {
            continue;
        };
        let common = match &entity {
            document::EntityType::Dimension(dimension) => &dimension.base().common,
            _ => continue,
        };
        let pairs = dov::pairs(&common.extended_data);
        if pairs.is_empty() {
            continue;
        }
        any = true;
        app.command_line
            .push_output(crate::tf!("Dimension {handle}:").as_ref());
        for (code, value) in pairs {
            let Some((name, _kind)) = dov::variable_for_code(code) else {
                continue;
            };
            app.command_line.push_output(
                crate::tf!("{} = {}", name, format_value(code, &value)).as_ref(),
            );
        }
    }
    if !any {
        app.command_line
            .push_output(crate::t!("No overrides.").as_ref());
    }
    Some(app.finish_dispatch(cmd))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMOVERRIDELIST"],
    start_dimoverridelist
));

fn start_dimdisassociate(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handles = app.selected_editable_dimensions(i);
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        app.tabs[i].scene.session.deselect_all();
        let sel = if cmd == "DIMDISASSOCIATE" {
            app.command_line
                .push_info(&crate::t!("Select dimensions to disassociate ..."));
            SelectObjectsCommand::associative_dimensions(cmd, cmd, "Select objects:")
        } else {
            app.command_line
                .push_info(&crate::t!("Select dimensions to reassociate ..."));
            SelectObjectsCommand::with_keyword(
                cmd,
                cmd,
                "Select objects or [Disassociated]:",
                "Disassociated",
                "D",
                || {
                    crate::command::CmdResult::Dispatch(
                        "_DIMREASSOCIATE_DISASSOCIATED".into(),
                    )
                },
            )
        };
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else if cmd == "DIMDISASSOCIATE" {
        app.push_undo_snapshot(i, "DIMDISASSOCIATE");
        let count = handles
            .iter()
            .filter(|&&handle| app.tabs[i].scene.detach_dimension_association(handle))
            .count();
        app.invalidate_property_targets(i, &handles);
        app.tabs[i].dirty |= count > 0;
        app.command_line
            .push_output(crate::tf!("{count} disassociated.").as_ref());
    } else {
        // Each dimension's definition points are asked in turn.
        use crate::modules::annotate::dimreassociate::{
            DimReassociateCommand, ReassociateKind,
        };
        let scene = &app.tabs[i].scene;
        let v = |p: document::types::Vector3| glam::DVec3::new(p.x, p.y, p.z);
        let (items, points): (Vec<_>, Vec<_>) = handles
            .iter()
            .filter_map(|&handle| {
                let dimension = scene
                    .session.document
                    .get_entity(handle)
                    .and_then(crate::entities::dimension::as_dimension)?;
                let points = match dimension {
                    document::entities::Dimension::Linear(d) => {
                        vec![v(d.first_point), v(d.second_point)]
                    }
                    document::entities::Dimension::Aligned(d) => {
                        vec![v(d.first_point), v(d.second_point)]
                    }
                    document::entities::Dimension::Angular3Pt(d) => {
                        vec![v(d.angle_vertex), v(d.first_point), v(d.second_point)]
                    }
                    document::entities::Dimension::Ordinate(d) => {
                        vec![v(d.feature_location)]
                    }
                    _ => Vec::new(),
                };
                let kind = match dimension {
                    document::entities::Dimension::Linear(_)
                    | document::entities::Dimension::Aligned(_) => {
                        ReassociateKind::Linear
                    }
                    document::entities::Dimension::Angular3Pt(_) => {
                        ReassociateKind::Angular3
                    }
                    document::entities::Dimension::Angular2Ln(_) => {
                        ReassociateKind::Angular2
                    }
                    document::entities::Dimension::Radius(_)
                    | document::entities::Dimension::Diameter(_) => {
                        ReassociateKind::Radial
                    }
                    document::entities::Dimension::Ordinate(_) => {
                        ReassociateKind::Ordinate
                    }
                    _ => return None,
                };
                Some(((handle, kind), points))
            })
            .unzip();
        app.tabs[i].scene.session.deselect_all();
        if !items.is_empty() {
            let command = DimReassociateCommand::new(items, points);
            app.command_line.push_info(&command.prompt());
            app.command_line.set_step_options(command.options());
            app.tabs[i].active_cmd = Some(Box::new(command));
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMDISASSOCIATE", "DIMREASSOCIATE"],
    start_dimdisassociate
));

/// The Dimensions panel's text buttons: pick, then the option.
fn start_dimtedit_angle(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::annotate::dimtedit::DimTeditCommand;
    let option = match cmd {
        "DIMTEDIT_ANGLE" => "A",
        "DIMTEDIT_LEFT" => "L",
        "DIMTEDIT_CENTER" => "C",
        _ => "R",
    };
    let cmd = DimTeditCommand::with_option(option);
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &[
        "DIMTEDIT_ANGLE",
        "DIMTEDIT_LEFT",
        "DIMTEDIT_CENTER",
        "DIMTEDIT_RIGHT"
    ],
    start_dimtedit_angle
));

fn start_mleaderedit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::annotate::mleader_edit::MLeaderEditCommand;
    let name = match cmd {
        "AIMLEADEREDITADD" => "AIMLEADEREDITADD",
        "AIMLEADEREDITREMOVE" => "AIMLEADEREDITREMOVE",
        _ => "MLEADEREDIT",
    };
    let mut cmd = MLeaderEditCommand::new(name);
    // A single preselected multileader is the one edited.
    let selected = app.tabs[i].scene.selected_entities();
    if let [(handle, document::EntityType::MultiLeader(ml))] = selected.as_slice() {
        cmd = cmd.with_target(*handle, (**ml).clone());
        app.tabs[i].scene.replace_selection(Default::default());
    }
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MLEADEREDIT", "AIMLEADEREDITADD", "AIMLEADEREDITREMOVE"],
    start_mleaderedit
));

fn start_zoom(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::view::zoom_window::ZoomWindowCommand;
    let new_cmd = ZoomWindowCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ZOOM", "ZOOM WINDOW", "ZOOM W", "ZW"],
    start_zoom
));

/// ZOOM SCALE — set zoom factor (e.g. "ZOOM SCALE 2" or "ZS 0.5")
fn start_zoom_scale_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd
        .strip_prefix("ZOOM SCALE ")
        .or_else(|| cmd.strip_prefix("ZOOM S "))
        .or_else(|| cmd.strip_prefix("ZS "))
        .unwrap_or("1");
    // nXP scales the active viewport against paper space, nX (or
    // a bare n) the current view (#1465). n may be an expression
    // such as 1/50.
    let rest = rest.trim().to_ascii_uppercase();
    let (number, xp) = match rest.strip_suffix("XP") {
        Some(n) => (n, true),
        None => (rest.strip_suffix('X').unwrap_or(&rest), false),
    };
    let factor =
        crate::entities::entry::parse_entry(number, crate::entities::entry::EntryKind::Scalar)
            .ok()
            .filter(|f| *f > 0.0);
    match factor {
        Some(factor) if xp && app.tabs[i].scene.set_viewport_scale_factor(factor) => {
            app.tabs[i].dirty = true;
            app.command_line
                .push_output(crate::tf!("Zoom Scale ×{factor:.3}").as_ref());
        }
        Some(factor) => {
            app.tabs[i].scene.remember_current_view();
            app.tabs[i].scene.zoom_camera(1.0 / factor as f32);
            app.command_line
                .push_output(crate::tf!("Zoom Scale ×{factor:.3}").as_ref());
        }
        None => app
            .command_line
            .push_error(crate::t!("Value must be positive and nonzero.").as_ref()),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ZOOM SCALE ",
    start: start_zoom_scale_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ZOOM S ",
    start: start_zoom_scale_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ZS ",
    start: start_zoom_scale_args,
});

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

    /// Survey coordinates: an f32 there steps by 3 cm in X, a third of this
    /// window, so the view and the drawing's extents moved off the geometry.
    #[test]
    fn zooms_and_extents_are_exact_at_survey_coordinates() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let _ = app.run_command_line("LINE 500000.01,300000.01 500000.11,300000.06 ");

        let (min, max) = app.tabs[i].scene.model_space_extents_exact().unwrap();
        for (got, want) in [
            (min.x, 500_000.01),
            (min.y, 300_000.01),
            (max.x, 500_000.11),
            (max.y, 300_000.06),
        ] {
            assert!((got - want).abs() < 1e-6, "extents: got {got}, want {want}");
        }

        let view = |app: &OpenCADStudio| {
            let camera = app.tabs[i].scene.navigation_camera();
            (camera.target.x, camera.target.y, 2.0 * f64::from(camera.ortho_size()))
        };
        let _ = app.run_command_line("ZOOM C 500000.01,300000.01 0.1");
        let (x, y, height) = view(&app);
        assert!((x - 500_000.01).abs() < 1e-6 && (y - 300_000.01).abs() < 1e-6, "{x}, {y}");
        assert!(height.is_finite() && height >= 0.1 - 1e-6, "{height}");

        app.handle_zoom_to_window(
            glam::DVec3::new(500_000.01, 300_000.01, 0.0),
            glam::DVec3::new(500_000.11, 300_000.06, 0.0),
        );
        let (x, y, _) = view(&app);
        assert!((x - 500_000.06).abs() < 1e-6 && (y - 300_000.035).abs() < 1e-6, "{x}, {y}");
    }
}
