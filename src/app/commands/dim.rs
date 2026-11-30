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
    pub(super) fn dispatch_dim(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        match cmd {
            "DIMALIGNED" => {
                use crate::modules::annotate::aligned_dim::AlignedDimensionCommand;
                let cmd = AlignedDimensionCommand::new();
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
            }

            "DIMDIAMETER" => {
                use crate::modules::annotate::diameter_dim::DiameterDimensionCommand;
                let cmd = DiameterDimensionCommand::new();
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
            }

            "DIMLINEAR" => {
                use crate::modules::annotate::linear_dim::LinearDimensionCommand;
                let new_cmd = LinearDimensionCommand::new();
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            "DIMRADIUS" => {
                use crate::modules::annotate::radius_dim::RadiusDimensionCommand;
                let new_cmd = RadiusDimensionCommand::new();
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            "DIMJOGGED" | "DIMJOG" => {
                use crate::modules::annotate::jogged_radius_dim::JoggedRadiusDimensionCommand;
                let defaults = crate::scene::creation_style::current_dimension_defaults(
                    &self.tabs[i].scene.session.document,
                );
                let multiplier = self.tabs[i].scene.creation_annotation_multiplier();
                let new_cmd = JoggedRadiusDimensionCommand::new(defaults, multiplier);
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            "DIMANGULAR" => {
                use crate::modules::annotate::angular_dim::AngularDimensionCommand;
                let new_cmd = AngularDimensionCommand::new();
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            "DIMARC" => {
                use crate::modules::annotate::arc_length_dim::ArcLengthDimensionCommand;
                let new_cmd = ArcLengthDimensionCommand::new();
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            "DIMORDINATE" => {
                use crate::modules::annotate::ordinate_dim::OrdinateDimCommand;
                let new_cmd = OrdinateDimCommand::new();
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            // LEADER draws a leader line with an annotation; QLEADER is the same
            // quick leader-plus-annotation operation.
            "LEADER" | "QLEADER" => {
                use crate::modules::annotate::leader_cmd::LeaderCommand;
                let defaults = crate::scene::creation_style::current_dimension_defaults(
                    &self.tabs[i].scene.session.document,
                );
                let multiplier = self.tabs[i].scene.creation_annotation_multiplier();
                let new_cmd = LeaderCommand::with_defaults(defaults, multiplier);
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            // TCASE <Upper|Lower|Sentence|Title> — change the case of the text in
            // selected text and multiline-text objects.
            "TCASE" => {
                use crate::command::SelectThenKeywordCommand;
                let has_sel = !self.tabs[i].scene.selected_entities().is_empty();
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
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            cmd if cmd.starts_with("TCASE ") => {
                let opt = cmd.split_whitespace().nth(1).unwrap_or("").to_uppercase();
                let handles: Vec<document::Handle> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .iter()
                    .map(|(h, _)| *h)
                    .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
                    .collect();
                if handles.is_empty() {
                    self.command_line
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
                    self.command_line
                        .push_info(crate::t!("Usage: TCASE <Upper|Lower|Sentence|Title>").as_ref());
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
                self.push_undo_snapshot(i, "TCASE");
                let mut n = 0usize;
                for h in &handles {
                    if let Some(e) = self.tabs[i]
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
                self.tabs[i].dirty = true;
                let changes: Vec<_> = handles
                    .into_iter()
                    .map(|handle| (handle, crate::scene::ChangeKind::Modified))
                    .collect();
                self.tabs[i].scene.bump_entities(&changes);
                self.command_line
                    .push_output(crate::tf!("TCASE: updated {n} text object(s).").as_ref());
            }

            // TEXTMASK — place a wipeout mask sized to each selected text object's
            // extent and bring the text in front, so the mask hides whatever is
            // underneath while the text stays readable. (Same world-XY coordinate
            // space the WIPEOUT command uses.)
            //   TEXTMASK                 mask the selection with the current offset
            //   TEXTMASK OFFSET <n>      set the mask offset (drawing units)
            //   TEXTMASK OFF             remove the masks from the selection (or all)
            "TEXTMASK" | "-TEXTMASK" => {
                use crate::command::SelectThenValueCommand;
                let has_sel = !self.tabs[i].scene.selected_entities().is_empty();
                let c = SelectThenValueCommand::new(
                    "TEXTMASK",
                    "TEXTMASK  press Enter to mask, or OFFSET <n> / OFF:",
                    has_sel,
                );
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            cmd if cmd.starts_with("TEXTMASK ") || cmd.starts_with("-TEXTMASK ") => {
                let rest = cmd
                    .trim_start_matches('-')
                    .trim_start_matches("TEXTMASK")
                    .trim();
                let mut tokens = rest.split_whitespace();
                let first = tokens.next().unwrap_or("");
                if first.eq_ignore_ascii_case("OFF") || first.eq_ignore_ascii_case("REMOVE") {
                    let handles: Vec<document::Handle> = self.tabs[i]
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
                    let removed = self.remove_textmasks(i, scope);
                    self.command_line
                        .push_output(crate::tf!("TEXTMASK: removed {removed} mask(s).").as_ref());
                    return Some(Task::none());
                }
                if first.eq_ignore_ascii_case("OFFSET") {
                    match tokens.next().and_then(|v| v.parse::<f64>().ok()) {
                        Some(value) if value >= 0.0 && value.is_finite() => {
                            crate::io::set_drawing_variable(
                                &mut self.tabs[i].scene.session.document,
                                TEXTMASK_OFFSET_VAR,
                                &value.to_string(),
                            );
                            self.tabs[i].dirty = true;
                            self.command_line
                                .push_output(crate::tf!("TEXTMASK offset = {value}").as_ref());
                        }
                        Some(_) => self.command_line.push_error(
                            crate::t!("TEXTMASK OFFSET: use a positive distance.").as_ref(),
                        ),
                        None => {
                            let current = self
                                .textmask_offset(i)
                                .map(|v| v.to_string())
                                .unwrap_or_else(|| "auto".to_string());
                            self.command_line
                                .push_output(crate::tf!("TEXTMASK offset = {current}").as_ref());
                        }
                    }
                    return Some(Task::none());
                }

                let handles: Vec<document::Handle> = self.tabs[i]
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
                    .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
                    .collect();
                if handles.is_empty() {
                    self.command_line
                        .push_error(crate::t!("TEXTMASK: select text objects first.").as_ref());
                    return Some(Task::none());
                }
                self.push_undo_snapshot(i, "TEXTMASK");
                let n = self.apply_textmasks(i, &handles);
                self.tabs[i]
                    .scene
                    .replace_selection(handles.iter().cloned().collect());
                self.tabs[i].dirty = true;
                self.command_line
                    .push_output(crate::tf!("TEXTMASK: masked {n} text object(s).").as_ref());
                return self.dispatch_view("DRAWORDER FRONT", i);
            }

            // TCIRCLE — enclose the selected text with circles, slots or
            // rectangles. Options in any order on one line:
            //   TCIRCLE [Circles|Slots|Rectangles] [offset factor] [Constant|Variable]
            // Enter alone takes Circles, 0.35 × the text height, Variable.
            "TCIRCLE" => {
                use crate::command::SelectThenValueCommand;
                let has_sel = !self.tabs[i].scene.selected_entities().is_empty();
                let c = SelectThenValueCommand::new(
                    "TCIRCLE",
                    "TCIRCLE  [Circles / Slots / Rectangles] [offset factor] [Constant / Variable] <Circles 0.35 Variable>:",
                    has_sel,
                );
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            cmd if cmd.starts_with("TCIRCLE ") => {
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
                        other => match other.parse::<f64>() {
                            Ok(value) if value.is_finite() && value >= 0.0 => factor = value,
                            _ => {
                                self.command_line.push_info(
                                    crate::t!("Usage: TCIRCLE [Circles|Slots|Rectangles] [offset factor] [Constant|Variable]").as_ref(),
                                );
                                return Some(Task::none());
                            }
                        },
                    }
                }
                let handles: Vec<document::Handle> = self.tabs[i]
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
                    self.command_line
                        .push_error(crate::t!("TCIRCLE: select text objects first.").as_ref());
                    return Some(Task::none());
                }
                self.push_undo_snapshot(i, "TCIRCLE");
                let n = self.tcircle_enclose(&handles, shape, factor, constant);
                self.tabs[i].dirty = true;
                self.command_line
                    .push_output(crate::tf!("TCIRCLE: enclosed {n} text object(s).").as_ref());
            }

            // (text width fit)
            // TEXTFIT <width> — adjust the width factor of selected single-line
            // text so its rendered width matches the target.
            "TEXTFIT" => {
                use crate::command::SelectThenValueCommand;
                let has_sel = !self.tabs[i].scene.selected_entities().is_empty();
                let c = SelectThenValueCommand::new("TEXTFIT", "TEXTFIT  target width:", has_sel);
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            cmd if cmd.starts_with("TEXTFIT ") => {
                let target: f64 = match cmd.split_whitespace().nth(1).and_then(|s| s.parse().ok()) {
                    Some(v) if v > 0.0 => v,
                    _ => {
                        self.command_line.push_info(
                            crate::t!("Usage: TEXTFIT <target width>   (fits selected text to that width)").as_ref(),
                        );
                        return Some(Task::none());
                    }
                };
                let handles: Vec<document::Handle> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .iter()
                    .filter(|(_, e)| matches!(e, document::EntityType::Text(_)))
                    .map(|(h, _)| *h)
                    .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
                    .collect();
                if handles.is_empty() {
                    self.command_line
                        .push_error(crate::t!("TEXTFIT: select single-line text first.").as_ref());
                    return Some(Task::none());
                }
                self.push_undo_snapshot(i, "TEXTFIT");
                let mut n = 0usize;
                for h in &handles {
                    let wires = self.tabs[i].scene.wire_models_for(&[*h]);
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
                    if let Some(document::EntityType::Text(t)) = self.tabs[i]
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
                self.tabs[i].dirty = true;
                let changes: Vec<_> = handles
                    .into_iter()
                    .map(|handle| (handle, crate::scene::ChangeKind::Modified))
                    .collect();
                self.tabs[i].scene.bump_entities(&changes);
                self.command_line.push_output(
                    crate::tf!("TEXTFIT: fitted {n} text object(s) to width {target}.").as_ref(),
                );
            }

            // (text sequential numbering)
            // TCOUNT [start] — prefix selected single-line text with sequential
            // numbers in reading order (top-to-bottom, then left-to-right).
            "TCOUNT" => {
                use crate::command::TCountCommand;

                let has_sel = !self.tabs[i].scene.selected_entities().is_empty();
                let c = TCountCommand::new(has_sel);

                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            cmd if cmd.starts_with("TCOUNT ") => {
                let mut args = cmd.split_whitespace().skip(1);

                let start: i64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1);

                let increment: i64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1);

                let placement = args.next().unwrap_or("O").to_uppercase();

                let placement = match placement.as_str() {
                    "O" | "OVERWRITE" => "O",
                    "P" | "PREFIX" => "P",
                    "S" | "SUFFIX" => "S",
                    _ => {
                        self.command_line.push_error(
                            crate::t!("TCOUNT: placement must be Overwrite, Prefix, or Suffix.")
                                .as_ref(),
                        );
                        return Some(Task::none());
                    }
                };

                let mut texts: Vec<(document::Handle, f64, f64)> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .iter()
                    .filter_map(|(h, e)| match e {
                        document::EntityType::Text(t)
                            if !self.tabs[i].scene.is_layer_locked(*h) =>
                        {
                            Some((*h, t.insertion_point.x, t.insertion_point.y))
                        }
                        _ => None,
                    })
                    .collect();

                if texts.is_empty() {
                    self.command_line
                        .push_error(crate::t!("TCOUNT: select single-line text first.").as_ref());
                    return Some(Task::none());
                }

                // Keep the existing reading order:
                // higher Y first, then smaller X.
                texts.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.1.total_cmp(&b.1)));

                self.push_undo_snapshot(i, "TCOUNT");

                let mut num = start;

                for (h, _, _) in &texts {
                    if let Some(document::EntityType::Text(t)) = self.tabs[i]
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

                self.tabs[i].dirty = true;

                let changes: Vec<_> = texts
                    .iter()
                    .map(|(handle, _, _)| (*handle, crate::scene::ChangeKind::Modified))
                    .collect();

                self.tabs[i].scene.bump_entities(&changes);

                let placement_name = crate::t!(match placement {
                    "P" => "Prefix",
                    "S" => "Suffix",
                    _ => "Overwrite",
                });
                let n = texts.len();
                self.command_line.push_output(
                    crate::tf!(
                        "TCOUNT: numbered {n} text object(s) from {start} by {increment} ({placement_name})."
                    )
                    .as_ref(),
                );
            }

            "MLEADER" => {
                use crate::modules::annotate::mleader_cmd::MLeaderCommand;
                let name = self.tabs[i]
                    .scene
                    .session.document
                    .header
                    .current_mleader_style_name
                    .clone();
                let style =
                    self.tabs[i]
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
                let multiplier = self.tabs[i].scene.creation_annotation_multiplier();
                let block_sources = self.tabs[i]
                    .scene
                    .session.document
                    .block_records
                    .iter()
                    .filter(|block| !block.name.is_empty() && !block.name.starts_with('*'))
                    .map(|block| (block.name.clone(), block.handle))
                    .collect();
                let layers = self.tabs[i]
                    .scene
                    .session.document
                    .layers
                    .iter()
                    .map(|layer| layer.name.clone())
                    .collect();
                let text_styles = self.tabs[i]
                    .scene
                    .session.document
                    .text_styles
                    .iter()
                    .map(|style| (style.name.clone(), style.handle))
                    .collect();
                let new_cmd = style
                    .map_or_else(MLeaderCommand::new, |style| {
                        MLeaderCommand::with_style(style, multiplier)
                    })
                    .with_drawing_resources(block_sources, layers, text_styles)
                    .with_layer(self.mleader_layer(i));
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            "TOLERANCE" => {
                self.open_tolerance_dialog(None);
            }

            "TABLE" => {
                self.open_table_insert();
            }

            "-TABLE" => {
                self.start_command_line_table();
            }

            cmd if cmd.starts_with("-TABLE _LINK ") => {
                self.place_command_line_link_table(&cmd["-TABLE _LINK ".len()..]);
            }

            "TABLEDIT" | "-TABLEDIT" => {
                self.table_edit_command_line = cmd == "-TABLEDIT" || self.script_running;
                use crate::modules::annotate::table_cmd::TableditCommand;
                let cmd = TableditCommand::new();
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
            }

            "DIMCONTINUE" => {
                let cmd = self.dim_continue_command(i, false);
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
            }

            "DIMBASELINE" => {
                let cmd = self.dim_baseline_command(i, false);
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
            }

            "QDIM" => {
                use crate::modules::annotate::qdim::QdimCommand;
                let document = &self.tabs[i].scene.session.document;
                let dim_spacing = document
                    .dim_styles
                    .iter()
                    .find(|style| {
                        style
                            .name
                            .eq_ignore_ascii_case(&document.header.current_dimstyle_name)
                    })
                    .map(|style| style.dimdli)
                    .unwrap_or_else(|| {
                        if document.header.measurement == 1 {
                            3.75
                        } else {
                            0.38
                        }
                    });
                let selection = self.tabs[i]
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
                    QdimCommand::new(selection, dim_spacing, self.quick_dimension_snap_priority);
                let priority = if self.quick_dimension_snap_priority == 1 {
                    crate::t!("Associative dimension priority = Intersection")
                } else {
                    crate::t!("Associative dimension priority = Endpoint")
                };
                self.command_line.push_output(&priority);
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
            }

            // The Dimensions panel's text buttons: pick, then the option.
            "DIMTEDIT_ANGLE" | "DIMTEDIT_LEFT" | "DIMTEDIT_CENTER" | "DIMTEDIT_RIGHT" => {
                use crate::modules::annotate::dimtedit::DimTeditCommand;
                let option = match cmd {
                    "DIMTEDIT_ANGLE" => "A",
                    "DIMTEDIT_LEFT" => "L",
                    "DIMTEDIT_CENTER" => "C",
                    _ => "R",
                };
                let cmd = DimTeditCommand::with_option(option);
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
            }

            "MLEADEREDIT" | "AIMLEADEREDITADD" | "AIMLEADEREDITREMOVE" => {
                use crate::modules::annotate::mleader_edit::MLeaderEditCommand;
                let name = match cmd {
                    "AIMLEADEREDITADD" => "AIMLEADEREDITADD",
                    "AIMLEADEREDITREMOVE" => "AIMLEADEREDITREMOVE",
                    _ => "MLEADEREDIT",
                };
                let mut cmd = MLeaderEditCommand::new(name);
                // A single preselected multileader is the one edited.
                let selected = self.tabs[i].scene.selected_entities();
                if let [(handle, document::EntityType::MultiLeader(ml))] = selected.as_slice() {
                    cmd = cmd.with_target(*handle, (**ml).clone());
                    self.tabs[i].scene.replace_selection(Default::default());
                }
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
            }

            "ZOOM EXTENTS ALL" | "ZOOM EXTENTS ALL VIEWPORTS" | "ZOOM EA" | "ZEA" => {
                self.tabs[i].scene.remember_current_view();
                self.tabs[i].scene.fit_all_model_viewports();
                self.command_line
                    .push_output(crate::t!("Zoom Extents — All Viewports").as_ref());
            }

            "ZOOM EXTENTS" | "ZOOM E" | "ZOOMEXTENTS" | "ZE" => {
                self.tabs[i].scene.remember_current_view();
                self.tabs[i].scene.fit_all();
                self.command_line
                    .push_output(crate::t!("Zoom Extents").as_ref());
            }

            "ZOOM IN" | "ZOOM I" | "ZI" => {
                self.tabs[i].scene.remember_current_view();
                self.tabs[i].scene.zoom_camera(1.0 / 1.5);
                self.command_line.push_output(crate::t!("Zoom In").as_ref());
            }

            "ZOOM OUT" | "ZO" => {
                self.tabs[i].scene.remember_current_view();
                self.tabs[i].scene.zoom_camera(1.5);
                self.command_line
                    .push_output(crate::t!("Zoom Out").as_ref());
            }

            // ZOOM ALL — fit the configured drawing limits.
            "ZOOM ALL" | "ZOOM A" | "ZA" => {
                self.tabs[i].scene.remember_current_view();
                self.tabs[i].scene.fit_all_with_limits();
                self.command_line
                    .push_output(crate::t!("Zoom All").as_ref());
            }

            "ZOOM PREVIOUS" | "ZOOM P" | "ZP" => {
                if self.tabs[i].scene.restore_previous_view() {
                    self.command_line
                        .push_output(crate::t!("Zoom Previous").as_ref());
                } else {
                    self.command_line
                        .push_error(crate::t!("ZOOM: no previous view.").as_ref());
                }
            }

            "ZOOM OBJECT" | "ZOOM O" | "ZOBJ" => {
                let handles: Vec<_> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .into_iter()
                    .map(|(handle, _)| handle)
                    .collect();
                if handles.is_empty() {
                    use crate::modules::draw::select::SelectObjectsCommand;
                    let command = SelectObjectsCommand::new("ZOOM OBJECT");
                    self.command_line.push_info(&command.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(command));
                } else {
                    self.tabs[i].scene.remember_current_view();
                    if self.tabs[i].scene.zoom_to_entities(&handles) {
                        self.command_line
                            .push_output(crate::t!("Zoom Object").as_ref());
                    } else {
                        self.command_line.push_error(
                            crate::t!("ZOOM: selected objects have no visible bounds.").as_ref(),
                        );
                    }
                }
            }

            "ZOOM DYNAMIC" | "ZOOM D" | "ZD" => {
                self.tabs[i].zoom_dynamic_mode = true;
                self.clear_navigation_hover(i);
                self.command_line.push_output(
                    crate::t!(
                        "ZOOM Dynamic: drag horizontally to pan and vertically to zoom. Press Esc to exit."
                    )
                    .as_ref(),
                );
            }

            // ZOOM SCALE — set zoom factor (e.g. "ZOOM SCALE 2" or "ZS 0.5")
            cmd if cmd.starts_with("ZOOM SCALE ")
                || cmd.starts_with("ZOOM S ")
                || cmd.starts_with("ZS ") =>
            {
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
                let factor = crate::app::expr_eval::eval_number(number.trim())
                    .filter(|f| f.is_finite() && *f > 0.0);
                match factor {
                    Some(factor) if xp && self.tabs[i].scene.set_viewport_scale_factor(factor) => {
                        self.tabs[i].dirty = true;
                        self.command_line
                            .push_output(crate::tf!("Zoom Scale ×{factor:.3}").as_ref());
                    }
                    Some(factor) => {
                        self.tabs[i].scene.remember_current_view();
                        self.tabs[i].scene.zoom_camera(1.0 / factor as f32);
                        self.command_line
                            .push_output(crate::tf!("Zoom Scale ×{factor:.3}").as_ref());
                    }
                    None => {}
                }
            }

            // ZOOM CENTER x y z <nX | height>: the view centred on the point,
            // magnified by n or showing `height` drawing units top to bottom.
            cmd if cmd.starts_with("ZOOM CENTER ") => {
                let words: Vec<&str> = cmd["ZOOM CENTER ".len()..].split_whitespace().collect();
                let coord = |k: usize| words.get(k).and_then(|w| w.parse::<f32>().ok());
                let (Some(x), Some(y), Some(z), Some(value)) =
                    (coord(0), coord(1), coord(2), words.get(3))
                else {
                    return Some(Task::none());
                };
                let current = 2.0 * self.tabs[i].scene.navigation_camera().ortho_size();
                let value = value.to_ascii_uppercase();
                let height = match value.strip_suffix('X') {
                    Some(n) => crate::app::expr_eval::eval_number(n.trim())
                        .map(|n| current / n as f32),
                    None => crate::app::expr_eval::eval_number(&value).map(|h| h as f32),
                }
                .filter(|h| h.is_finite() && *h > 0.0);
                if let Some(h) = height {
                    let half = glam::Vec3::new(h, h, 0.0) * 0.5;
                    let c = glam::Vec3::new(x, y, z);
                    self.tabs[i].scene.remember_current_view();
                    self.tabs[i].scene.zoom_to_window(c - half, c + half);
                }
            }

            "PLOTWINDOW" => {
                use crate::modules::view::plot_window::PlotWindowCommand;
                let mut cmd = PlotWindowCommand::new();
                cmd.twist = self.model_plot_twist();
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
            }

            "DVIEW" => {
                use crate::modules::view::dview::DviewCommand;
                let twist = {
                    let scene = &self.tabs[i].scene;
                    let roll = match scene.session.active_viewport {
                        Some(_) => scene.navigation_camera().roll(),
                        None => scene.view_state.camera.borrow().roll(),
                    };
                    -(roll as f64)
                };
                let cmd = DviewCommand::new(twist.rem_euclid(std::f64::consts::TAU));
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
            }

            "ZOOM" | "ZOOM WINDOW" | "ZOOM W" | "ZW" => {
                use crate::modules::view::zoom_window::ZoomWindowCommand;
                let new_cmd = ZoomWindowCommand::new();
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            "STRETCH" => {
                // With a prior selection the command goes directly to the base point
                // prompt, as it should behave. If selected by a crossing window, only
                // vertices within that window stretch (wholly enclosed objects move).
                // If selected without a crossing window (e.g. clicked or normal window),
                // the preselected objects move rigidly.
                // With no selection, the crossing window itself selects the objects (#338).
                use crate::modules::draw::modify::stretch::StretchCommand;
                let handles: Vec<_> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .into_iter()
                    .map(|(h, _)| h)
                    .filter(|h| !self.tabs[i].scene.is_layer_locked(*h))
                    .collect();
                let wires = if handles.is_empty() {
                    Vec::new()
                } else {
                    self.tabs[i].scene.wire_models_for(&handles)
                };

                let new_cmd = if handles.is_empty() {
                    StretchCommand::new(handles, wires)
                } else {
                    let mut windows = Vec::new();
                    if let Some((lo, hi)) = self.tabs[i].last_crossing_window {
                        let min_x = lo[0].min(hi[0]);
                        let min_y = lo[1].min(hi[1]);
                        let max_x = lo[0].max(hi[0]);
                        let max_y = lo[1].max(hi[1]);
                        let win_min = glam::DVec3::new(min_x, min_y, f64::NEG_INFINITY);
                        let win_max = glam::DVec3::new(max_x, max_y, f64::INFINITY);

                        let touches = |h: document::Handle| -> bool {
                            let entity_wires = self.tabs[i].scene.wire_models_for(&[h]);
                            entity_wires.iter().any(|wire| {
                                let [x0, y0, x1, y1] = wire.aabb.map(f64::from);
                                x0 <= max_x && x1 >= min_x && y0 <= max_y && y1 >= min_y
                            })
                        };

                        if handles.iter().any(|h| touches(*h)) {
                            windows.push((win_min, win_max));
                            // Any handle that does not touch the crossing window was selected
                            // outside it (e.g. individually picked), so it moves as a whole.
                            for h in &handles {
                                if !touches(*h) {
                                    let entity_wires = self.tabs[i].scene.wire_models_for(&[*h]);
                                    for w in &entity_wires {
                                        let [x0, y0, x1, y1] = w.aabb.map(f64::from);
                                        if x0.is_finite()
                                            && y0.is_finite()
                                            && x1.is_finite()
                                            && y1.is_finite()
                                        {
                                            windows.push((
                                                glam::DVec3::new(
                                                    x0 - 1e-4,
                                                    y0 - 1e-4,
                                                    f64::NEG_INFINITY,
                                                ),
                                                glam::DVec3::new(
                                                    x1 + 1e-4,
                                                    y1 + 1e-4,
                                                    f64::INFINITY,
                                                ),
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    StretchCommand::preselected_with_windows(handles, wires, windows)
                };
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            "FILLETEDGE" | "SOLIDFILLET" => {
                use crate::modules::model::edge_cmd::{EdgeOperation, SolidEdgeCommand};
                let target = selected_edge_body(self, i);
                let bodies = solid_edge_sources(self, i);
                let command = SolidEdgeCommand::new(
                    EdgeOperation::Fillet,
                    target,
                    bodies,
                    crate::scene::WireModel::SELECTED,
                );
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
            }

            "FILLET" if selected_edge_body(self, i).is_some() => {
                use crate::modules::model::edge_cmd::{EdgeOperation, SolidEdgeCommand};
                let target = selected_edge_body(self, i);
                let bodies = solid_edge_sources(self, i);
                let command = SolidEdgeCommand::new(
                    EdgeOperation::Fillet,
                    target,
                    bodies,
                    crate::scene::WireModel::SELECTED,
                );
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
            }

            "FILLET" => {
                use crate::modules::draw::modify::fillet::FilletCommand;
                let entities: Vec<_> = self.tabs[i].scene.visible_entities_for_edit(|_| true);
                let all_entities: Vec<_> = entities.into_iter().map(|(_, e)| e).collect();
                let new_cmd = FilletCommand::new(
                    crate::modules::draw::defaults::get_fillet_radius(),
                    all_entities,
                );
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            "BLEND" | "BLE" => {
                use crate::modules::draw::modify::blend::BlendCommand;
                let all_entities: Vec<_> = self.tabs[i]
                    .scene
                    .visible_entities_for_edit(|_| true)
                    .into_iter()
                    .map(|(_, e)| e)
                    .collect();
                let new_cmd = BlendCommand::new(all_entities);
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            "ARRAY" | "ARRAYRECT" => {
                let handles: Vec<_> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .into_iter()
                    .map(|(h, _)| h)
                    .collect();
                if handles.is_empty() {
                    use crate::modules::draw::select::SelectObjectsCommand;
                    let cmd = SelectObjectsCommand::new("ARRAYRECT");
                    self.command_line.push_info(&cmd.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(cmd));
                } else {
                    use crate::modules::draw::modify::array::ArrayRectCommand;
                    let wires = self.tabs[i].scene.wire_models_for(&handles);
                    let new_cmd = ArrayRectCommand::new(handles, wires);
                    self.command_line.push_info(&new_cmd.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(new_cmd));
                }
            }

            "ARRAYPOLAR" => {
                let handles: Vec<_> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .into_iter()
                    .map(|(h, _)| h)
                    .collect();
                if handles.is_empty() {
                    use crate::modules::draw::select::SelectObjectsCommand;
                    let cmd = SelectObjectsCommand::new("ARRAYPOLAR");
                    self.command_line.push_info(&cmd.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(cmd));
                } else {
                    use crate::modules::draw::modify::array::ArrayPolarCommand;
                    let wires = self.tabs[i].scene.wire_models_for(&handles);
                    let new_cmd = ArrayPolarCommand::new(handles, wires);
                    self.command_line.push_info(&new_cmd.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(new_cmd));
                }
            }

            "ARRAYPATH" => {
                let handles: Vec<_> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .into_iter()
                    .map(|(h, _)| h)
                    .collect();
                if handles.is_empty() {
                    use crate::modules::draw::select::SelectObjectsCommand;
                    let cmd = SelectObjectsCommand::new("ARRAYPATH");
                    self.command_line.push_info(&cmd.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(cmd));
                } else {
                    use crate::modules::draw::modify::array::ArrayPathCommand;
                    let wires = self.tabs[i].scene.wire_models_for(&handles);
                    let all_entities: Vec<_> = self.tabs[i]
                        .scene
                        .visible_entities_for_edit(|_| true)
                        .into_iter()
                        .map(|(_, e)| e)
                        .collect();
                    let new_cmd = ArrayPathCommand::new(handles, wires, all_entities);
                    self.command_line.push_info(&new_cmd.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(new_cmd));
                }
            }

            "ARRAY3D" | "3DARRAY" => {
                let handles: Vec<_> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .into_iter()
                    .map(|(h, _)| h)
                    .collect();
                if handles.is_empty() {
                    use crate::modules::draw::select::SelectObjectsCommand;
                    let cmd = SelectObjectsCommand::new("ARRAY3D");
                    self.command_line.push_info(&cmd.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(cmd));
                } else {
                    use crate::modules::draw::modify::array::Array3DCommand;
                    let new_cmd = Array3DCommand::new(handles);
                    self.command_line.push_info(&new_cmd.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(new_cmd));
                }
            }

            "CHAMFEREDGE" | "SOLIDCHAMFER" => {
                use crate::modules::model::edge_cmd::SolidEdgeCommand;
                let target = selected_edge_body(self, i);
                let header = &self.tabs[i].scene.session.document.header;
                let distances = (header.chamfer_distance_a, header.chamfer_distance_b);
                let bodies = solid_edge_sources(self, i);
                let command = SolidEdgeCommand::new_chamfer(
                    target,
                    bodies,
                    crate::scene::WireModel::SELECTED,
                    distances,
                );
                let distances = command.chamfer_distances();
                self.command_line.push_output(
                    crate::tf!(
                        "Distance1 = {:.4}, Distance2 = {:.4}",
                        distances.0,
                        distances.1
                    )
                    .as_ref(),
                );
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
            }

            "CHAMFER" if selected_edge_body(self, i).is_some() => {
                use crate::modules::model::edge_cmd::SolidEdgeCommand;
                let target = selected_edge_body(self, i);
                let header = &self.tabs[i].scene.session.document.header;
                let distances = (header.chamfer_distance_a, header.chamfer_distance_b);
                let bodies = solid_edge_sources(self, i);
                let command = SolidEdgeCommand::new_chamfer(
                    target,
                    bodies,
                    crate::scene::WireModel::SELECTED,
                    distances,
                );
                let distances = command.chamfer_distances();
                self.command_line.push_output(
                    crate::tf!(
                        "Distance1 = {:.4}, Distance2 = {:.4}",
                        distances.0,
                        distances.1
                    )
                    .as_ref(),
                );
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
            }

            "CHAMFER" => {
                use crate::modules::draw::modify::fillet::ChamferCommand;
                let entities: Vec<_> = self.tabs[i].scene.visible_entities_for_edit(|_| true);
                let all_entities: Vec<_> = entities.into_iter().map(|(_, e)| e).collect();
                let new_cmd = ChamferCommand::new(
                    crate::modules::draw::defaults::get_chamfer_dist1(),
                    all_entities,
                );
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            "EXPLODE" | "BURST" => {
                self.explode_selection(i, cmd == "BURST");
            }

            // XPLODE — explode, then give every resulting object the
            // properties named on the command line.
            "XPLODE" => {
                self.xplode_selection(i, &XplodeOverrides::default());
            }
            cmd if cmd.starts_with("XPLODE ") => {
                match XplodeOverrides::parse(&cmd["XPLODE ".len()..]) {
                    Ok(overrides) => self.xplode_selection(i, &overrides),
                    Err(message) => self.command_line.push_error(&message),
                }
            }

            // TXTEXP — text becomes the polylines of its character outlines.
            "TXTEXP" => {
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
                    let cmd = SelectObjectsCommand::new("TXTEXP");
                    self.command_line.push_info(&cmd.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(cmd));
                } else {
                    use crate::modules::draw::modify::explode::apply_explode_replacements;
                    use crate::modules::draw::modify::txtexp::plan_text_explode;
                    let replacements = plan_text_explode(&selected, &self.tabs[i].scene.session.document);
                    let exploded = replacements.len();
                    if exploded > 0 {
                        self.push_undo_snapshot(i, "TXTEXP");
                        apply_explode_replacements(&mut self.tabs[i].scene, replacements);
                        self.tabs[i].dirty = true;
                        self.refresh_properties();
                        self.command_line
                            .push_output(crate::tf!("{exploded} object(s) exploded.").as_ref());
                    } else {
                        self.command_line
                            .push_info(crate::t!("TXTEXP: no text selected.").as_ref());
                    }
                }
            }

            // TXT2MTXT — TEXT / MTEXT combined into MTEXT. A preselection is
            // used at once; otherwise the selection prompt with SEttings.
            "TXT2MTXT" => {
                if !self.tabs[i].scene.session.selection_set.selected.is_empty() {
                    return Some(self.dispatch_command("_TXT2MTXTSEL"));
                }
                use crate::modules::draw::select::SelectObjectsCommand;
                self.command_line
                    .push_output(crate::t!("Select text objects to combine ...").as_ref());
                let command = SelectObjectsCommand::with_settings(
                    "TXT2MTXT",
                    "_TXT2MTXTSEL",
                    "Select objects or [SEttings]:",
                    || crate::command::CmdResult::Request(HostRequest::OpenTxt2MtxtSettings),
                );
                self.command_line.push_info(&command.prompt());
                self.command_line.set_step_options(command.options());
                self.tabs[i].active_cmd = Some(Box::new(command));
            }
            "_TXT2MTXTSEL" => {
                self.apply_txt2mtxt(i);
                return Some(self.finish_dispatch("TXT2MTXT"));
            }

            "OFFSET" => {
                use crate::modules::draw::modify::offset::{is_offsettable, OffsetCommand};
                let all_entities: Vec<_> = self.tabs[i]
                    .scene
                    .visible_entities_for_edit(|_| true)
                    .into_iter()
                    .map(|(_, e)| e)
                    .collect();
                // Pick-first (#422): with offsettable objects already selected,
                // skip the distance and pick steps and open on the live side
                // preview.
                let preselected: Vec<_> = self.tabs[i]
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
                self.command_line
                    .push_info(&crate::modules::draw::modify::offset::current_settings_line());
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            "TRIM" => {
                use crate::modules::draw::modify::trim::{is_trim_boundary_entity, TrimCommand};
                // Only curves cut or get cut: text and the like stay out of
                // the working copy (#1978), and a block reference cuts only
                // through its contents, added below (#2192). HATCH fills have
                // their own renderer, so visible top-level hatches are added
                // for the hatch trim solver. A multiline is trimmed but never
                // cuts (#2068).
                let mut entities = self.tabs[i].scene.visible_entities_for_edit(|entity| {
                    is_trim_boundary_entity(entity)
                        || matches!(entity, document::EntityType::MLine(_))
                });
                let mut seen: std::collections::HashSet<document::Handle> =
                    entities.iter().map(|(handle, _)| *handle).collect();
                for handle in self.tabs[i].scene.visible_hatch_handles_for_edit() {
                    if seen.insert(handle) {
                        if let Some(entity) =
                            self.tabs[i].scene.session.document.get_entity(handle).cloned()
                        {
                            entities.push((handle, entity));
                        }
                    }
                }
                let initial_edges: Vec<document::Handle> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .into_iter()
                    .filter(|(_, entity)| {
                        is_trim_boundary_entity(entity)
                            || matches!(entity, document::EntityType::Insert(_))
                    })
                    .map(|(handle, _)| handle)
                    .collect();
                let all_entities: Vec<_> = entities.into_iter().map(|(_, e)| e).collect();
                let visible_inserts = self.tabs[i].scene.visible_entities_for_edit(|entity| {
                    matches!(entity, document::EntityType::Insert(_))
                });
                let document = &self.tabs[i].scene.session.document;
                let block_boundaries = visible_inserts
                    .into_iter()
                    .filter_map(|entity| {
                        let (handle, entity) = entity;
                        let document::EntityType::Insert(insert) = entity else {
                            return None;
                        };
                        let children = insert.block_entities_from_document(document)?;
                        let pieces = insert
                            .explode(&children)
                            .into_iter()
                            // Only what can cut (and nested blocks): text,
                            // fills and dimensions would only cost memory.
                            .filter(|child| {
                                (is_trim_boundary_entity(child)
                                    || matches!(child, document::EntityType::Insert(_)))
                                    && !crate::scene::block_construction::is_construction(
                                        child.common(),
                                    )
                            })
                            .collect();
                        Some((handle, pieces))
                    })
                    .collect();
                let new_cmd = TrimCommand::with_block_boundaries(
                    all_entities,
                    block_boundaries,
                    initial_edges,
                );
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            "EXTRIM" => {
                use crate::modules::draw::modify::trim::{is_trim_boundary_entity, ExtrimCommand};
                let all = self.tabs[i]
                    .scene
                    .visible_entities_for_edit(is_trim_boundary_entity);
                let new_cmd = ExtrimCommand::new(all);
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            "EXTEND" => {
                use crate::modules::draw::modify::trim::{is_trim_boundary_entity, ExtendCommand};
                let entities = self.tabs[i]
                    .scene
                    .visible_entities_for_edit(is_trim_boundary_entity);
                let initial_edges: Vec<document::Handle> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .into_iter()
                    .filter(|(_, entity)| is_trim_boundary_entity(entity))
                    .map(|(handle, _)| handle)
                    .collect();
                let all_entities: Vec<_> = entities.into_iter().map(|(_, e)| e).collect();
                let new_cmd = ExtendCommand::with_boundary_edges(all_entities, initial_edges);
                self.command_line.push_info(&new_cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }

            // ARCTEXT <text> — lay the text out as one Text entity per character
            // along the selected arc, each rotated to follow the tangent.
            "ARCTEXT" => {
                use crate::command::SelectThenValueCommand;
                let has_sel = !self.tabs[i].scene.selected_entities().is_empty();
                let c = SelectThenValueCommand::new(
                    "ARCTEXT",
                    "ARCTEXT  text to place along the arc:",
                    has_sel,
                );
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            cmd if cmd.starts_with("ARCTEXT ") => {
                use document::entities::Text;
                use document::types::Vector3;
                let text = cmd.strip_prefix("ARCTEXT").unwrap_or("").trim().to_string();
                if text.is_empty() {
                    self.command_line.push_info(
                        crate::t!(
                            "Usage: ARCTEXT <text>   (select an arc first; the text follows it)"
                        )
                        .as_ref(),
                    );
                    return None;
                }
                let arc =
                    self.tabs[i]
                        .scene
                        .selected_entities()
                        .iter()
                        .find_map(|(_, e)| match e {
                            document::EntityType::Arc(a) => Some(a.clone()),
                            _ => None,
                        });
                let Some(arc) = arc else {
                    self.command_line
                        .push_error(crate::t!("ARCTEXT: select an arc first.").as_ref());
                    return None;
                };
                let chars: Vec<char> = text.chars().filter(|c| !c.is_control()).collect();
                if chars.is_empty() {
                    self.command_line
                        .push_error(crate::t!("ARCTEXT: no printable text.").as_ref());
                    return None;
                }
                let n = chars.len();
                let mut span = arc.end_angle - arc.start_angle;
                if span <= 0.0 {
                    span += std::f64::consts::TAU;
                }
                let height = (arc.radius * 0.12).max(0.1);
                self.push_undo_snapshot(i, "ARCTEXT");
                for (k, ch) in chars.iter().enumerate() {
                    let ang = arc.start_angle + span * (k as f64 + 0.5) / n as f64;
                    let pos = Vector3::new(
                        arc.center.x + arc.radius * ang.cos(),
                        arc.center.y + arc.radius * ang.sin(),
                        arc.center.z,
                    );
                    let t = Text::with_value(ch.to_string(), pos)
                        .with_height(height)
                        .with_rotation(ang + std::f64::consts::FRAC_PI_2);
                    self.tabs[i].scene.add_entity(document::EntityType::Text(t));
                }
                self.tabs[i].dirty = true;
                self.command_line.push_output(
                    crate::tf!("ARCTEXT: placed {n} character(s) along the arc.").as_ref(),
                );
            }

            // Apply the current dimension style to the selected dimensions.
            // Overrides are cleared by default, as the reference asks; KEEP
            // leaves them in place.
            cmd if cmd == "DIMUPDATE" || cmd.starts_with("DIMUPDATE ") => {
                let argument = cmd
                    .strip_prefix("DIMUPDATE")
                    .unwrap_or("")
                    .trim()
                    .to_ascii_uppercase();
                let keep = matches!(argument.as_str(), "KEEP" | "YES" | "Y");
                let handles = self.selected_editable_dimensions(i);
                if self.tabs[i].scene.selected_handles_in_order().is_empty() {
                    use crate::modules::draw::select::SelectObjectsCommand;
                    let sel = SelectObjectsCommand::routed("DIMUPDATE", cmd);
                    self.command_line.push_info(&sel.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(sel));
                } else if handles.is_empty() {
                    self.command_line.push_error(
                        crate::t!("DIMUPDATE: no editable dimensions were selected.").as_ref(),
                    );
                } else {
                    use crate::entities::dim_override as dov;
                    let style = self.tabs[i]
                        .scene
                        .session.document
                        .header
                        .current_dimstyle_name
                        .clone();
                    self.push_undo_snapshot(i, "DIMUPDATE");
                    let mut updated = 0usize;
                    let mut current = 0usize;
                    for handle in &handles {
                        if !keep {
                            dov::replace(&mut self.tabs[i].scene.session.document, *handle, Vec::new());
                        }
                        let already = matches!(
                            self.tabs[i].scene.session.document.get_entity(*handle),
                            Some(document::EntityType::Dimension(dimension))
                                if dimension.base().style_name.eq_ignore_ascii_case(&style)
                        );
                        if let Some(document::EntityType::Dimension(dimension)) =
                            self.tabs[i].scene.session.document.get_entity_mut(*handle)
                        {
                            dimension.base_mut().style_name = style.clone();
                            crate::entities::dimension::reset_automatic_text_position(
                                dimension.base_mut(),
                            );
                        }
                        self.tabs[i].scene.invalidate_dim_block_recorded(*handle);
                        if already {
                            current += 1;
                        } else {
                            updated += 1;
                        }
                    }
                    self.tabs[i].dirty = true;
                    self.refresh_properties();
                    self.command_line.push_output(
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
            }

            "DIMOVERRIDE" => {
                use crate::modules::annotate::dimoverride::DimOverrideCommand;
                let document = &self.tabs[i].scene.session.document;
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
                        .map(|style| style.name.clone())
                        .collect(),
                };
                let cmd = DimOverrideCommand::new(style, named);
                self.command_line.push_info(&cmd.prompt());
                self.command_line.set_step_options(cmd.options());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
            }

            // DIMOVERRIDELIST: print every dimension variable that the
            // selected dimensions override, one `DIMTXT = 4.0000` line per
            // variable, or "No overrides." when none is overridden.
            "DIMOVERRIDELIST" => {
                let handles = self.selected_editable_dimensions(i);
                if handles.is_empty() {
                    self.command_line
                        .push_output(crate::t!("No dimensions selected.").as_ref());
                    return Some(self.finish_dispatch(cmd));
                }
                use crate::entities::dim_override as dov;
                let doc = &self.tabs[i].scene.session.document;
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
                        V::Real(v) => format!("{v:.4}"),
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
                    self.command_line
                        .push_output(&crate::tf!("Dimension {handle}:").as_ref());
                    for (code, value) in pairs {
                        let Some((name, _kind)) = dov::variable_for_code(code) else {
                            continue;
                        };
                        self.command_line.push_output(
                            crate::tf!("{} = {}", name, format_value(code, &value)).as_ref(),
                        );
                    }
                }
                if !any {
                    self.command_line
                        .push_output(crate::t!("No overrides.").as_ref());
                }
                return Some(self.finish_dispatch(cmd));
            }

            cmd if cmd.starts_with("DIMOVERRIDE_APPLY ") => {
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
                    let doc = &mut self.tabs[i].scene.session.document;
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
                        Ok(_) => return Some(self.finish_dispatch(cmd)),
                        Err(entry) => {
                            self.command_line.push_error(
                                crate::tf!("DIMOVERRIDE: invalid override \"{entry}\".").as_ref(),
                            );
                            return Some(self.finish_dispatch(cmd));
                        }
                    }
                };
                let handles = self.selected_editable_dimensions(i);
                if self.tabs[i].scene.selected_handles_in_order().is_empty() {
                    use crate::modules::draw::select::SelectObjectsCommand;
                    let sel = SelectObjectsCommand::routed("DIMOVERRIDE", cmd);
                    self.command_line.push_info(&sel.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(sel));
                } else if handles.is_empty() {
                    self.command_line.push_error(
                        crate::t!("DIMOVERRIDE: no editable dimensions were selected.").as_ref(),
                    );
                } else {
                    use crate::entities::dim_override as dov;
                    self.push_undo_snapshot(i, "DIMOVERRIDE");
                    for &handle in &handles {
                        let doc = &mut self.tabs[i].scene.session.document;
                        if values.is_empty() {
                            dov::replace(doc, handle, Vec::new());
                        }
                        for (code, value) in &values {
                            dov::set(doc, handle, *code, Some(value.clone()));
                        }
                    }
                    self.invalidate_property_targets(i, &handles);
                    self.tabs[i].dirty = true;
                    self.refresh_properties();
                    self.command_line.push_output(
                        crate::tf!("DIMOVERRIDE: updated {} dimension(s).", handles.len()).as_ref(),
                    );
                }
            }

            // DIMREASSOCIATE's Disassociated: every dimension of the space
            // without associations.
            "_DIMREASSOCIATE_DISASSOCIATED" => {
                let scene = &self.tabs[i].scene;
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
                        }) && scene.dimension_association(handle).is_none()
                            && !scene.is_layer_locked(handle)
                    })
                    .collect();
                self.tabs[i].scene.deselect_all();
                if handles.is_empty() {
                    return Some(self.finish_dispatch(cmd));
                }
                let found = handles.len();
                self.command_line.push_output(&crate::tf!("{found} found"));
                self.tabs[i].scene.select_entities(&handles);
                return Some(self.dispatch_command("DIMREASSOCIATE"));
            }

            // DIMREGEN: solve every association against the current geometry,
            // drop each generated picture, and report what could not be solved.
            "DIMREGEN" => {
                use crate::scene::ChangeKind;
                let (refreshed, broken, pictures, total, associated) = {
                    let scene = &mut self.tabs[i].scene;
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
                        .filter(|handle| scene.dimension_association(*handle).is_some())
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
                    self.push_undo_snapshot(i, "DIMREGEN");
                    for &handle in &pictures {
                        self.tabs[i].scene.invalidate_dim_block_recorded(handle);
                    }
                    self.tabs[i].scene.bump_entities(&refreshed);
                    self.tabs[i].dirty = true;
                }
                self.command_line.push_output(
                    crate::tf!(
                        "DIMREGEN: {} updated, {} broken, {} without association.",
                        refreshed.len(),
                        broken.len(),
                        total.saturating_sub(associated)
                    )
                    .as_ref(),
                );
                for handle in broken {
                    self.command_line.push_output(
                        crate::tf!(
                            "  Dimension {:X} has a reference that no longer resolves.",
                            handle.value()
                        )
                        .as_ref(),
                    );
                }
                self.refresh_properties();
            }

            "DIMDISASSOCIATE" | "DIMREASSOCIATE" => {
                let handles = self.selected_editable_dimensions(i);
                if handles.is_empty() {
                    use crate::modules::draw::select::SelectObjectsCommand;
                    self.tabs[i].scene.deselect_all();
                    let sel = if cmd == "DIMDISASSOCIATE" {
                        self.command_line
                            .push_info(&crate::t!("Select dimensions to disassociate ..."));
                        SelectObjectsCommand::associative_dimensions(cmd, cmd, "Select objects:")
                    } else {
                        self.command_line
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
                    self.command_line.push_info(&sel.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(sel));
                } else if cmd == "DIMDISASSOCIATE" {
                    self.push_undo_snapshot(i, "DIMDISASSOCIATE");
                    let count = handles
                        .iter()
                        .filter(|&&handle| self.tabs[i].scene.detach_dimension_association(handle))
                        .count();
                    self.invalidate_property_targets(i, &handles);
                    self.tabs[i].dirty |= count > 0;
                    self.command_line
                        .push_output(crate::tf!("{count} disassociated.").as_ref());
                } else {
                    // Each dimension's definition points are asked in turn.
                    use crate::modules::annotate::dimreassociate::{
                        DimReassociateCommand, ReassociateKind,
                    };
                    let scene = &self.tabs[i].scene;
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
                    self.tabs[i].scene.deselect_all();
                    if !items.is_empty() {
                        let command = DimReassociateCommand::new(items, points);
                        self.command_line.push_info(&command.prompt());
                        self.command_line.set_step_options(command.options());
                        self.tabs[i].active_cmd = Some(Box::new(command));
                    }
                }
            }

            _ => return None,
        }
        Some(self.finish_dispatch(cmd))
    }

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
            plan_explode_in_context(
                &selected,
                &self.tabs[i].scene.session.document,
                self.tabs[i].scene.displayed_annotation_scale_handle(),
            )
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
        let mut replacements = plan_explode_in_context(
            &selected,
            &self.tabs[i].scene.session.document,
            self.tabs[i].scene.displayed_annotation_scale_handle(),
        );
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
                self.txt2mtxt_settings,
            )
        };
        self.tabs[i].scene.deselect_all();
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
                    let width = if text.rectangle_width > 0.0 {
                        text.rectangle_width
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
                .add_entity_clone(document::EntityType::Wipeout(mask));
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
