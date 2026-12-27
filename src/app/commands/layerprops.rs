use super::*;
use crate::app::symbol_names::{validated_layer_name, validated_symbol_name};
use crate::ui::style::mlstyle::MlMsg;
use crate::ui::style::tablestyle::TableStyleMsg;
use crate::ui::style::textstyle::TextStyleMsg;
use crate::ui::style::mleaderstyle::MLeaderMsg;
use crate::ui::style::dimstyle::DsMsg;

/// Report why `name` cannot name a drawing record. A name with one of the
/// characters a drawing file does not allow is refused before it is stored.
fn name_refused(app: &mut OpenCADStudio, command: &str, name: &str) -> bool {
    match validated_symbol_name(name, "a name") {
        Ok(_) => false,
        Err(reason) => {
            app.command_line.push_error(&format!("{command}: {reason}."));
            true
        }
    }
}

impl OpenCADStudio {

    /// Snap to the plan view of the UCS whose rotation is `r_ucs`, straight —
    /// no "already there → flip to the opposite face" cube behaviour (#326).
    /// Enter sketch mode on the current UCS.
    ///
    /// Squaring the view up is not cosmetic: drawing on a plane seen nearly
    /// edge-on is the main way geometry ends up somewhere the user did not
    /// mean, because a few pixels of cursor travel cover a long way in
    /// world space.
    fn open_sketch(&mut self, i: usize) {
        let opened_with: std::collections::HashSet<document::Handle> = self.tabs[i]
            .scene
            .session.document
            .entities()
            .map(|entity| entity.common().handle)
            .collect();
        self.tabs[i].sketch_count += 1;
        let name = format!("Sketch{}", self.tabs[i].sketch_count);
        self.tabs[i].sketch_session = Some(crate::app::tab_document::SketchSession {
            name: name.clone(),
            previous_ucs: self.tabs[i].active_ucs.clone(),
            previous_snap_enabled: self.snapper.snap_enabled,
            opened_with,
        });
        let rotation = self.tabs[i].scene.viewcube_ucs_mat();
        self.plan_snap(i, rotation);
        self.snapper.snap_enabled = true;
        self.command_line.push_output(
            crate::tf!("{} open. Draw on the plane, then FINISHSKETCH.", name).as_ref(),
        );
    }

    /// Leave sketch mode, restoring what the sketch borrowed.
    ///
    /// Whatever was drawn becomes the "Previous" selection set, so the next
    /// EXTRUDE can take it with the Previous keyword instead of making the
    /// user reselect a profile they just finished drawing.
    fn finish_sketch(&mut self, i: usize) {
        let Some(session) = self.tabs[i].sketch_session.take() else {
            self.command_line
                .push_error(crate::t!("No sketch is open.").as_ref());
            return;
        };
        let created: Vec<document::Handle> = self.tabs[i]
            .scene
            .session.document
            .entities()
            .map(|entity| entity.common().handle)
            .filter(|handle| !session.opened_with.contains(handle))
            .collect();
        self.tabs[i].active_ucs = session.previous_ucs;
        self.snapper.snap_enabled = session.previous_snap_enabled;
        self.commit_active_ucs_change(i, "FINISHSKETCH");
        if created.is_empty() {
            self.command_line
                .push_output(crate::tf!("{} closed; nothing was drawn.", session.name).as_ref());
        } else {
            let count = created.len();
            self.tabs[i].prev_selection = created;
            self.command_line.push_output(
                crate::tf!(
                    "{} closed with {} object(s). EXTRUDE then Previous uses them.",
                    session.name,
                    count
                )
                .as_ref(),
            );
        }
    }

    /// Set one multileader-style property and restyle every multileader that
    /// uses the style, so a changed arrow, text height or landing shows up in
    /// existing annotations rather than only in the next one drawn.
    fn set_mleader_style_property(
        &mut self,
        i: usize,
        style_name: &str,
        prop: &str,
        value: &str,
    ) -> Result<usize, String> {
        use document::objects::ObjectType;
        let handle = self.tabs[i]
            .scene
            .session.document
            .objects
            .values()
            .find_map(|object| match object {
                ObjectType::MultiLeaderStyle(style)
                    if style.name.eq_ignore_ascii_case(style_name) =>
                {
                    Some(style.handle)
                }
                _ => None,
            })
            .ok_or_else(|| crate::tf!("'{style_name}' not found.").to_string())?;
        let prop = prop.to_ascii_lowercase();
        match prop.as_str() {
            "arrowhead" | "arrow" | "arrowhead_block" => {
                let canonical = match value.to_ascii_uppercase().as_str() {
                    "FILLED" | "CLOSEDFILLED" | "CLOSED-FILLED" | "." => "",
                    _ => crate::entities::arrowheads::typed_standard_block(value)
                        .unwrap_or(value),
                };
                let block = crate::entities::arrowheads::resolve(
                    &mut self.tabs[i].scene.session.document,
                    canonical,
                )
                .ok_or_else(|| {
                    crate::tf!("unknown arrowhead '{value}'.").to_string()
                })?;
                if let Some(ObjectType::MultiLeaderStyle(style)) =
                    self.tabs[i].scene.session.document.objects.get_mut(&handle)
                {
                    style.arrowhead_handle = if block.is_null() { None } else { Some(block) };
                }
            }
            "text_height" | "textheight" | "txth" | "text" | "txt" | "arrowhead_size"
            | "arrowsize" | "asz" | "landing_distance" | "landing" | "dogleg" | "landing_gap"
            | "gap" | "scale" | "scale_factor" => {
                // The scale is a factor; the other values lengths.
                let parsed = if matches!(prop.as_str(), "scale" | "scale_factor") {
                    use crate::entities::entry::{parse_entry, EntryKind};
                    parse_entry(value, EntryKind::Scalar).ok()
                } else {
                    crate::entities::common::parse_typed_length(value)
                };
                let parsed = parsed.ok_or_else(|| {
                    crate::tf!("'{prop}' takes a number, not '{value}'.").to_string()
                })?;
                // Text and the scale need a size; a landing, gap or arrow may
                // be 0.
                let smallest_excluded = matches!(
                    prop.as_str(),
                    "text_height" | "textheight" | "txth" | "text" | "txt" | "scale" | "scale_factor"
                );
                if parsed < 0.0 || (smallest_excluded && parsed == 0.0) {
                    return Err(crate::t!(if smallest_excluded {
                        "Value must be positive and nonzero."
                    } else {
                        "Value must be positive."
                    })
                    .into_owned());
                }
                if let Some(ObjectType::MultiLeaderStyle(style)) =
                    self.tabs[i].scene.session.document.objects.get_mut(&handle)
                {
                    match prop.as_str() {
                        "text_height" | "textheight" | "txth" | "text" | "txt" => {
                            style.text_height = parsed
                        }
                        "arrowhead_size" | "arrowsize" | "asz" => style.arrowhead_size = parsed,
                        "landing_distance" | "landing" | "dogleg" => {
                            style.landing_distance = parsed
                        }
                        "landing_gap" | "gap" => style.landing_gap = parsed,
                        _ => style.scale_factor = parsed,
                    }
                }
            }
            _ => {
                return Err(crate::tf!(
                    "unknown property '{prop}'. Try: text_height arrowhead_size landing_distance landing_gap scale arrowhead"
                )
                .to_string())
            }
        }
        Ok(reapply_mleader_style(
            &mut self.tabs[i].scene.session.document,
            handle,
        ))
    }

    pub(in crate::app) fn plan_snap(&mut self, i: usize, r_ucs: glam::Mat4) {
        let eye_dir = r_ucs.transform_vector3(
            crate::scene::CubeRegion::Face(crate::scene::pipeline::viewcube::FACE_TOP)
                .snap_direction(),
        );
        if self.tabs[i].scene.session.active_viewport.is_some() {
            self.tabs[i]
                .scene
                .mutate_active_viewport_camera(|c| c.snap_to_face(eye_dir, r_ucs));
        } else {
            self.tabs[i].scene.refresh_projection_bounds();
            self.tabs[i]
                .scene
                .view_state.camera
                .borrow_mut()
                .snap_to_face(eye_dir, r_ucs);
        }
        self.tabs[i].scene.epochs.camera_generation += 1;
    }
}

/// One multileader style by name, case-insensitively, as a clone so the
/// caller can mutate the document without holding a borrow into it.
fn mleader_style_by_name(
    doc: &document::Document,
    name: &str,
) -> Option<document::objects::MultiLeaderStyle> {
    (doc.objects.values().find_map(|object| match object {
        document::objects::ObjectType::MultiLeaderStyle(style)
            if style.name.eq_ignore_ascii_case(name) =>
        {
            Some(style.clone())
        }
        _ => None,
    })).map(|b| *b)
}

/// The name a multileader's style handle stands for; a null or dangling
/// handle is the built-in standard.
fn mleader_style_name(doc: &document::Document, handle: Option<document::Handle>) -> String {
    let Some(handle) = handle else {
        return "Standard".to_string();
    };
    match doc.objects.get(&handle) {
        Some(document::objects::ObjectType::MultiLeaderStyle(style)) => style.name.clone(),
        _ => "Standard".to_string(),
    }
}

/// Every multileader in the drawing.
fn mleader_handles(doc: &document::Document) -> Vec<document::Handle> {
    doc.entities()
        .filter(|entity| matches!(entity, document::EntityType::MultiLeader(_)))
        .map(|entity| entity.common().handle)
        .collect()
}

/// Push the current style settings onto every multileader that uses it.
fn reapply_mleader_style(doc: &mut document::Document, style_handle: document::Handle) -> usize {
    let Some(style) = doc
        .objects
        .get(&style_handle)
        .and_then(|object| match object {
            document::objects::ObjectType::MultiLeaderStyle(style) => Some(style.clone()),
            _ => None,
        })
    else {
        return 0;
    };
    let handles: Vec<document::Handle> = doc
        .entities()
        .filter(|entity| {
            matches!(
                entity,
                document::EntityType::MultiLeader(leader)
                    if leader.style_handle == Some(style_handle)
            )
        })
        .map(|entity| entity.common().handle)
        .collect();
    handles
        .into_iter()
        .filter(|handle| {
            crate::scene::annotative::apply_mleader_style_to_object(doc, *handle, &style)
        })
        .count()
}

/// UCS OBJECT for the objects with a defined origin and X axis: a line from
/// its endpoint nearest the pick along the line, a circle from its centre
/// towards the pick, an arc from its centre towards the nearer end, a
/// polyline from its first vertex towards the second, text, blocks and
/// points from their insertion point along their rotation. Returns the
/// origin and the X and Y axes in WCS; `None` leaves other objects to their
/// profile plane.
fn object_ucs_axes(
    entity: &document::EntityType,
    pick: Option<glam::DVec3>,
) -> Option<(glam::DVec3, glam::DVec3, glam::DVec3)> {
    use document::EntityType as E;
    use glam::DVec3;
    let v = |p: &document::types::Vector3| DVec3::new(p.x, p.y, p.z);
    // OCS axes of a normal, and an OCS point taken to WCS.
    let axes = |n: DVec3| {
        let (ax, ay) = crate::scene::view::transform::ocs_axes((n.x, n.y, n.z));
        (DVec3::new(ax.0, ax.1, ax.2), DVec3::new(ay.0, ay.1, ay.2))
    };
    let ocs = |p: DVec3, n: DVec3| {
        let (ax, ay) = axes(n);
        ax * p.x + ay * p.y + n * p.z
    };
    // An axis in the plane of normal `n` at `angle` from its OCS X.
    let rotated = |angle: f64, n: DVec3| {
        let (ax, ay) = axes(n);
        (ax * angle.cos() + ay * angle.sin(), n)
    };
    let (origin, x, z) = match entity {
        E::Line(l) => {
            let (a, b) = (v(&l.start), v(&l.end));
            let (from, to) = match pick {
                Some(p) if p.distance_squared(b) < p.distance_squared(a) => (b, a),
                _ => (a, b),
            };
            let x = to - from;
            // The line lies in the new XZ plane; Z leans to the line's
            // extrusion direction.
            let n = v(&l.normal).normalize_or_zero();
            let mut z = n - x * (n.dot(x) / x.length_squared().max(1e-300));
            if z.length_squared() < 1e-18 {
                z = axes(n).1;
            }
            (from, x, z)
        }
        E::Circle(c) => {
            let n = v(&c.normal).normalize_or_zero();
            let centre = ocs(v(&c.center), n);
            let x = pick
                .map(|p| {
                    let d = p - centre;
                    d - n * d.dot(n)
                })
                .filter(|d| d.length_squared() > 1e-18)
                .unwrap_or(axes(n).0);
            (centre, x, n)
        }
        E::Arc(a) => {
            let n = v(&a.normal).normalize_or_zero();
            let centre = ocs(v(&a.center), n);
            let (s, _) = rotated(a.start_angle, n);
            let (e, _) = rotated(a.end_angle, n);
            let x = match pick {
                Some(p) if p.distance_squared(centre + e * a.radius)
                    < p.distance_squared(centre + s * a.radius) => e,
                _ => s,
            };
            (centre, x, n)
        }
        E::LwPolyline(pl) => {
            let n = v(&pl.normal).normalize_or_zero();
            let at = |i: usize| {
                pl.vertices.get(i).map(|vx| {
                    ocs(DVec3::new(vx.location.x, vx.location.y, pl.elevation), n)
                })
            };
            let first = at(0)?;
            let x = (1..pl.vertices.len())
                .filter_map(at)
                .map(|p| p - first)
                .find(|d| d.length_squared() > 1e-18)
                .unwrap_or(axes(n).0);
            (first, x, n)
        }
        E::Text(t) => {
            let n = v(&t.normal).normalize_or_zero();
            let (x, z) = rotated(t.rotation, n);
            (ocs(v(&t.insertion_point), n), x, z)
        }
        E::AttributeDefinition(t) => {
            let n = v(&t.normal).normalize_or_zero();
            let (x, z) = rotated(t.rotation, n);
            (ocs(v(&t.insertion_point), n), x, z)
        }
        E::MText(t) => {
            let n = v(&t.normal).normalize_or_zero();
            let (x, z) = rotated(t.rotation, n);
            (v(&t.insertion_point), x, z)
        }
        E::Insert(b) => {
            let n = v(&b.normal).normalize_or_zero();
            let (x, z) = rotated(b.rotation, n);
            (ocs(v(&b.insert_point), n), x, z)
        }
        E::Point(p) => {
            let n = v(&p.normal).normalize_or_zero();
            (v(&p.location), axes(n).0, n)
        }
        _ => return None,
    };
    let x = x.normalize_or_zero();
    let y = z.cross(x).normalize_or_zero();
    (x.length_squared() > 0.5 && y.length_squared() > 0.5).then_some((origin, x, y))
}

/// BROWSER — toggle the docked outline of planes, sketch and bodies.
fn start_browser(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.panels_shown.show_browser ^= true;
    if app.panels_shown.show_browser {
        // Dock it on first use rather than shipping it in the
        // default layout: an existing user's edges should not
        // rearrange themselves on upgrade for a panel they have
        // not asked for.
        let id = crate::ui::dock::PanelId::Browser;
        app.dock_open_at_default(id);
        app.command_line
            .push_output(crate::t!("Browser opened.").as_ref());
    } else {
        app.command_line
            .push_output(crate::t!("Browser closed.").as_ref());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BROWSER"],
    start_browser
));

fn start_finishsketch(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.finish_sketch(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FINISHSKETCH"],
    start_finishsketch
));

/// -VIEW: the command-line form of VIEW (modules/view/view_cmd.rs).
/// The command gathers the input; `-VIEW >…` carries out what it
/// gathered. A whole line (`-VIEW _O _FRONT`) feeds its words to
/// the command one by one, as typed.
fn start_view(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    let c =
        crate::modules::view::view_cmd::DashViewCommand::new(app.dash_view_names(i));
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["-VIEW"],
    start_view
));

/// ── MLeader Style management ──────────────────────────────────
/// The multi-line editor opened by the style window's Default text.
fn start_mleaderstyle_text(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.mleader_style_text_back())
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_MLEADERSTYLE_TEXT"],
    start_mleaderstyle_text
));

fn start_plan_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let parts: Vec<&str> = cmd.splitn(3, ' ').collect();
    let sub = parts.get(1).map(|s| s.to_uppercase()).unwrap_or_default();
    match sub.as_str() {
        "" | "CURRENT" | "C" => {
            let r = app.tabs[i].scene.viewcube_ucs_mat();
            app.plan_snap(i, r);
            app.command_line
                .push_output(crate::t!("PLAN: current UCS plan view.").as_ref());
        }
        "WORLD" | "W" => {
            app.plan_snap(i, glam::Mat4::IDENTITY);
            app.command_line
                .push_output(crate::t!("PLAN: world plan view.").as_ref());
        }
        "UCS" | "U" => {
            let name = parts.get(2).map(|s| s.trim()).unwrap_or("");
            if name.is_empty() {
                app.command_line
                    .push_error(crate::t!("Usage: PLAN UCS <name>").as_ref());
            } else {
                let ucs = app.tabs[i]
                    .scene
                    .session.document
                    .ucss
                    .iter()
                    .find(|u| u.name.eq_ignore_ascii_case(name))
                    .cloned();
                match ucs {
                    Some(u) => {
                        let r =
                            crate::app::helpers::UcsXform::from_ucs(&u).rotation_mat();
                        app.plan_snap(i, r);
                        app.command_line.push_output(
                            crate::tf!("PLAN: plan view of UCS '{}'.", u.name).as_ref(),
                        );
                    }
                    None => app
                        .command_line
                        .push_error(crate::tf!("UCS '{name}' not found.").as_ref()),
                }
            }
        }
        _ => app.command_line.push_error(
            crate::t!("Usage: PLAN [CURRENT / UCS <name> / WORLD]").as_ref(),
        ),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "PLAN ",
    start: start_plan_args,
});

fn start_view_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let parts: Vec<&str> = cmd.splitn(3, ' ').collect();
    let sub = parts.get(1).map(|s| s.to_uppercase()).unwrap_or_default();
    match sub.as_str() {
        "" | "LIST" | "?" => {
            let views: Vec<String> = app.tabs[i]
                .scene
                .session.document
                .views
                .iter()
                .map(|v| v.name.clone())
                .collect();
            if views.is_empty() {
                app.command_line
                    .push_output(crate::t!("No named views saved.").as_ref());
            } else {
                app.command_line.push_output(
                    crate::tf!("Named views: {}", views.join(", ")).as_ref(),
                );
            }
        }
        "SAVE" | "S" => {
            let name = parts.get(2).map(|s| s.trim()).unwrap_or("").to_string();
            if name.is_empty() {
                app.command_line
                    .push_error(crate::t!("Usage: VIEW SAVE <name>").as_ref());
            } else if name_refused(app, "VIEW", &name) {
            } else {
                app.push_undo_snapshot(i, "VIEW");
                let mut new_view = app.tabs[i].scene.current_as_named_view(&name);
                if crate::modules::view::view_cmd::ucs_view() {
                    app.store_ucs_in_view(i, &mut new_view);
                }
                app.tabs[i].scene.session.document.views.add_or_replace(new_view);
                app.tabs[i].dirty = true;
                app.command_line
                    .push_output(crate::tf!("View '{}' saved.", name).as_ref());
            }
        }
        "WINDOW" | "W" => {
            // A plan view of the window between two corners.
            let args: Vec<&str> = parts
                .get(2)
                .map(|s| s.split_whitespace().collect())
                .unwrap_or_default();
            let corner = |s: &str| {
                let mut c = s.split(',');
                Some((
                    crate::entities::common::parse_length(c.next()?)?,
                    crate::entities::common::parse_length(c.next()?)?,
                ))
            };
            match (
                args.first(),
                args.get(1).and_then(|s| corner(s)),
                args.get(2).and_then(|s| corner(s)),
            ) {
                (Some(name), Some(a), Some(b)) if a.0 != b.0 && a.1 != b.1 => {
                    if name_refused(app, "VIEW", name) {
                        return Some(app.finish_dispatch(command_text));
                    }
                    use document::types::Vector3;
                    let mut view = app.tabs[i].scene.current_as_named_view(name);
                    view.target = Vector3 {
                        x: (a.0 + b.0) / 2.0,
                        y: (a.1 + b.1) / 2.0,
                        z: 0.0,
                    };
                    view.direction = Vector3 {
                        x: 0.0,
                        y: 0.0,
                        z: 1.0,
                    };
                    view.width = (b.0 - a.0).abs();
                    view.height = (b.1 - a.1).abs();
                    app.push_undo_snapshot(i, "VIEW");
                    app.tabs[i].scene.session.document.views.add_or_replace(view);
                    app.tabs[i].dirty = true;
                    app.command_line
                        .push_output(crate::tf!("View '{}' saved.", name).as_ref());
                }
                _ => app.command_line.push_error(
                    crate::t!("Usage: VIEW WINDOW <name> <x1,y1> <x2,y2>").as_ref(),
                ),
            }
        }
        "DELETE" | "DEL" | "D" => {
            let name = parts.get(2).map(|s| s.trim()).unwrap_or("").to_string();
            if name.is_empty() {
                app.command_line
                    .push_error(crate::t!("Usage: VIEW DELETE <name>").as_ref());
            } else {
                if app.tabs[i].scene.session.document.views.get(&name).is_some() {
                    app.push_undo_snapshot(i, "VIEW");
                }
                if let Some(view) = app.tabs[i].scene.session.document.views.remove(&name) {
                    app.tabs[i].dirty = true;
                    crate::scene::erase_background(
                        &mut app.tabs[i].scene.session.document,
                        view.background_handle,
                    );
                    app.command_line
                        .push_output(crate::tf!("View '{}' deleted.", name).as_ref());
                } else {
                    app.command_line
                        .push_error(crate::tf!("View '{}' not found.", name).as_ref());
                }
            }
        }
        "RESTORE" | "R" => {
            let name = parts.get(2).map(|s| s.trim()).unwrap_or("").to_string();
            if name.is_empty() {
                app.command_line
                    .push_error(crate::t!("Usage: VIEW RESTORE <name>").as_ref());
            } else {
                let found = app.tabs[i].scene.session.document.views.get(&name).cloned();
                if let Some(v) = found {
                    app.tabs[i].scene.restore_named_view(&v);
                    app.apply_view_render_mode(i, &v);
                    app.restore_view_ucs(i, &v);
                    app.command_line.push_output(
                        crate::tf!("View '{}' restored.", v.name).as_ref(),
                    );
                } else {
                    app.command_line
                        .push_error(crate::tf!("View '{}' not found.", name).as_ref());
                }
            }
        }
        // Standard orientation presets: the world views -VIEW sets,
        // with the orthographic UCS while UCSORTHO is on. These
        // names take precedence over a same-named saved view.
        "TOP" | "FRONT" | "BACK" | "LEFT" | "RIGHT" | "BOTTOM" | "SWISO" | "SEISO"
        | "NEISO" | "NWISO" => {
            return Some(app.apply_view_preset(&sub));
        }
        // ISO alone is the south-west one.
        "ISO" | "ISOMETRIC" => return Some(app.apply_view_preset("SWISO")),
        // VIEW <name> shortcut for restore
        _ => {
            let name = sub.clone();
            let found = app.tabs[i].scene.session.document.views.get(&name).cloned();
            if let Some(v) = found {
                app.tabs[i].scene.restore_named_view(&v);
                app.apply_view_render_mode(i, &v);
                app.restore_view_ucs(i, &v);
                app.command_line
                    .push_output(crate::tf!("View '{}' restored.", v.name).as_ref());
            } else {
                app.command_line.push_error(
                    crate::t!("Usage: VIEW LIST | VIEW SAVE <name> | VIEW RESTORE <name> | VIEW DELETE <name>").as_ref()
                );
            }
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "VIEW ",
    start: start_view_args,
});

/// What follows the option word of a one-line command: `My walls` in
/// `SET My walls`.
fn after_option(rest: &str) -> &str {
    rest.split_once(char::is_whitespace).map_or("", |(_, names)| names.trim())
}

/// `name` without the quotes a name with spaces may be typed in.
fn unquoted(name: &str) -> &str {
    name.strip_prefix('"').and_then(|name| name.strip_suffix('"')).unwrap_or(name)
}

/// The layers a one-line `LAYER` option names: one name, which may hold
/// spaces, or several names or patterns with spaces or commas between them.
/// Each one that matches no layer is reported.
fn typed_layers(app: &mut OpenCADStudio, i: usize, list: &str) -> Vec<String> {
    let whole = unquoted(list);
    if let Some(layer) = app.tabs[i].scene.session.document.layers.get(whole) {
        return vec![layer.name.clone()];
    }
    let mut names = Vec::new();
    for word in list.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()) {
        for name in app.listed_layers(i, unquoted(word)) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    if list.is_empty() {
        app.command_line.push_error(
            crate::t!("Usage: LAYER LIST | NEW <name> | ON/OFF/FREEZE/THAW/LOCK/UNLOCK <name> | COLOR <name> <color> | SET <name>").as_ref(),
        );
    }
    names
}

/// ── LAYER management ─────────────────────────────────────────
fn start_layer_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use document::tables::Layer;
    let raw_rest = if cmd.starts_with("LAYER ") {
        cmd.trim_start_matches("LAYER ").trim()
    } else if cmd.starts_with("LA ") {
        cmd.trim_start_matches("LA ").trim()
    } else {
        ""
    };
    let parts: Vec<&str> = raw_rest.split_whitespace().collect();
    let sub = parts.first().map(|s| s.to_uppercase()).unwrap_or_default();
    match sub.as_str() {
        "" | "LIST" | "?" => {
            let info: Vec<String> = app.tabs[i]
                .scene
                .session.document
                .layers
                .iter()
                .map(|l| {
                    let state = if l.flags.frozen {
                        "frozen"
                    } else if l.flags.off {
                        "off"
                    } else if l.flags.locked {
                        "locked"
                    } else {
                        "on"
                    };
                    format!("{}({})", l.name, state)
                })
                .collect();
            app.command_line
                .push_output(crate::tf!("Layers: {}", info.join(", ")).as_ref());
        }
        "NEW" | "N" => {
            let name = unquoted(after_option(raw_rest)).to_string();
            if name.is_empty() {
                app.command_line
                    .push_error(crate::t!("Usage: LAYER NEW <name>").as_ref());
            } else if app.tabs[i].scene.session.document.layers.contains(&name) {
                app.command_line.push_error(
                    crate::tf!("LAYER: '{}' already exists.", name).as_ref(),
                );
            } else if let Err(reason) = validated_layer_name(&name) {
                app.command_line.push_error(&format!("LAYER: {reason}."));
            } else {
                // The snapshot records the state before the
                // change, so every option takes it first.
                app.push_undo_snapshot(i, "LAYER NEW");
                let mut layer = Layer::new(&name);
                // Allocate a unique handle so the layer survives a
                // DWG save (handle-based format; issue #67).
                layer.handle = app.tabs[i].scene.session.document.allocate_handle();
                let _ = app.tabs[i].scene.session.document.layers.add(layer);
                app.tabs[i].dirty = true;
                app.command_line
                    .push_output(crate::tf!("LAYER: '{}' created.", name).as_ref());
            }
        }
        "ON" | "OFF" | "FREEZE" | "FR" | "THAW" | "TH" | "LOCK" | "LO" | "UNLOCK" | "UL" => {
            let mut names = typed_layers(app, i, after_option(raw_rest));
            // New objects go on the current layer, so it stays thawed.
            if matches!(sub.as_str(), "FREEZE" | "FR") {
                let current = app.tabs[i].scene.session.document.header.current_layer_name.clone();
                let asked = names.len();
                names.retain(|name| !name.eq_ignore_ascii_case(&current));
                if names.len() != asked {
                    app.command_line.push_error(
                        crate::tf!(
                            "Cannot freeze layer \"{}\". It is the CURRENT layer.",
                            current
                        )
                        .as_ref(),
                    );
                }
            }
            if !names.is_empty() {
                let (label, edit, done): (&str, fn(&mut Layer), _) = match sub.as_str() {
                    "ON" => (
                        "LAYER ON",
                        |layer| {
                            layer.turn_on();
                            layer.thaw();
                        },
                        crate::t!("LAYER: layers turned on."),
                    ),
                    "OFF" => ("LAYER OFF", Layer::turn_off, crate::t!("LAYER: layers turned off.")),
                    "FREEZE" | "FR" => {
                        ("LAYER FREEZE", Layer::freeze, crate::t!("LAYER: layers frozen."))
                    }
                    "THAW" | "TH" => ("LAYER THAW", Layer::thaw, crate::t!("LAYER: layers thawed.")),
                    "LOCK" | "LO" => ("LAYER LOCK", Layer::lock, crate::t!("LAYER: layers locked.")),
                    _ => ("LAYER UNLOCK", Layer::unlock, crate::t!("LAYER: layers unlocked.")),
                };
                app.edit_layers(i, label, &names, edit);
                app.refresh_properties();
                app.command_line.push_output(done.as_ref());
            }
        }
        "COLOR" | "C" => {
            use document::types::Color;
            // LAYER COLOR <name> <colour>  |  LAYER COLOR <colour> <name>
            // The colour is an ACI index or one of the names the
            // layer manager offers (RED, BYLAYER, ...), the same
            // values `-LAYER COLOR` takes.
            let first = parts.get(1).map(|s| s.trim()).unwrap_or("");
            let second = parts.get(2).map(|s| s.trim()).unwrap_or("");
            let exists = |name: &str| {
                app.tabs[i].scene.session.document.layers.contains(name)
            };
            let parsed = if !first.is_empty() && exists(first) {
                crate::ui::window::attman_dialog::parse_color(second)
                    .map(|color| (first.to_string(), color))
            } else {
                crate::ui::window::attman_dialog::parse_color(first)
                    .filter(|_| !second.is_empty() && exists(second))
                    .map(|color| (second.to_string(), color))
            };
            let Some((layer_name, color)) = parsed else {
                app.command_line.push_error(
                    crate::t!("Usage: LAYER COLOR <name> <color>").as_ref(),
                );
                return Some(Task::none());
            };
            app.push_undo_snapshot(i, "LAYER COLOR");
            let Some(layer) =
                app.tabs[i].scene.session.document.layers.get_mut(&layer_name)
            else {
                app.command_line.push_error(
                    crate::tf!("LAYER: '{}' not found.", layer_name).as_ref(),
                );
                return Some(Task::none());
            };
            layer.color = color;
            layer.color_name = None;
            layer.book_name = None;
            app.tabs[i].dirty = true;
            // By-layer colour is baked into every wire on this
            // layer. The dependency index maps block children back
            // to their top-level INSERTs, so unrelated entities
            // stay warm.
            app.tabs[i]
                .scene
                .invalidate_layer_dependencies(std::slice::from_ref(&layer_name));
            let shown = match color {
                Color::Index(idx) => crate::tf!("ACI {idx}"),
                Color::ByLayer => crate::tf!("ByLayer"),
                Color::ByBlock => crate::tf!("ByBlock"),
                Color::None => crate::tf!("None"),
                Color::Rgb { r, g, b } => crate::tf!("RGB {r},{g},{b}"),
            };
            app.command_line.push_output(
                crate::tf!("LAYER: '{}' color set to {}.", layer_name, shown).as_ref(),
            );
        }
        "SET" | "S" | "CURRENT" => {
            let typed = unquoted(after_option(raw_rest));
            let name = app.tabs[i]
                .scene
                .session.document
                .layers
                .get(typed)
                .map(|layer| layer.name.clone());
            match name {
                Some(name) => {
                    app.push_undo_snapshot(i, "LAYER SET");
                    let _ = app.set_current_layer_name(i, &name);
                    app.command_line.push_output(
                        crate::tf!("LAYER: current layer set to '{}'.", name).as_ref(),
                    );
                }
                None => app
                    .command_line
                    .push_error(crate::tf!("LAYER: '{}' not found.", typed).as_ref()),
            }
        }
        _ => {
            app.command_line.push_error(
                crate::t!("Usage: LAYER LIST | NEW <name> | ON/OFF/FREEZE/THAW/LOCK/UNLOCK <name> | COLOR <name> <color> | SET <name>").as_ref()
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYER"],
    start_layer_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "LAYER ",
    start: start_layer_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "LA ",
    start: start_layer_args,
});

/// ── Named Views (VIEW command) ────────────────────────────────
/// PLAN — plan view of a UCS (#326). Shows its options right on
/// activation instead of flipping the view like a cube click; the
/// view only changes once an option (or the Current default) runs.
/// ── Sketch mode ──────────────────────────────────────────────
/// Fusion's sketch loop, assembled from pieces that already exist:
/// a UCS for the plane, PLAN for the square-on view, the snapper
/// for the drafting aids. A sketch is a mode, not a document
/// object, so what it produces is ordinary model-space geometry
/// and the file stays a DWG every other program can still open.
fn start_createsketch_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    if app.tabs[i].sketch_session.is_some() {
        app.command_line.push_error(
            crate::t!("A sketch is already open — FINISHSKETCH closes it.").as_ref(),
        );
        return Some(Task::none());
    }
    let arg = cmd["CREATESKETCH".len()..].trim().to_uppercase();
    // The three origin planes. Without them the first sketch in
    // an empty drawing would have no face to land on.
    let origin_plane = match arg.as_str() {
        "XY" => Some(glam::DVec3::Z),
        "XZ" => Some(glam::DVec3::NEG_Y),
        "YZ" => Some(glam::DVec3::X),
        _ => None,
    };
    if let Some(normal) = origin_plane {
        app.tabs[i].active_ucs =
            super::super::helpers::ucs_from_normal(glam::DVec3::ZERO, normal);
        app.commit_active_ucs_change(i, "CREATESKETCH");
    } else if !arg.is_empty() {
        app.command_line.push_error(
            crate::t!("Usage: CREATESKETCH [XY|XZ|YZ]; bare uses the current UCS.")
                .as_ref(),
        );
        return Some(Task::none());
    }
    app.open_sketch(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CREATESKETCH"],
    start_createsketch_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CREATESKETCH ",
    start: start_createsketch_args,
});

/// ── DimStyle management ───────────────────────────────────────
/// TABLESTYLE — Table Style Manager.
fn start_tablestyle_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use document::objects::ObjectType;
    let raw_rest = cmd.split_once(' ').map(|(_, r)| r.trim()).unwrap_or("");
    let parts: Vec<&str> = raw_rest.split_whitespace().collect();
    let sub = parts.first().map(|s| s.to_uppercase()).unwrap_or_default();
    match sub.as_str() {
        "" | "DIALOG" | "UI" => {
            return Some(Task::done(Message::TableStyle(TableStyleMsg::DialogOpen)));
        }
        "LIST" | "?" => {
            let doc = &app.tabs[i].scene.session.document;
            let styles: Vec<String> = doc
                .objects
                .values()
                .filter_map(|o| {
                    if let ObjectType::TableStyle(s) = o {
                        Some(s)
                    } else {
                        None
                    }
                })
                .map(|s| {
                    crate::tf!(
                        "{}  (h_margin:{:.2} v_margin:{:.2})",
                        s.name,
                        s.horizontal_margin,
                        s.vertical_margin
                    )
                    .into_owned()
                })
                .collect();
            if styles.is_empty() {
                app.command_line
                    .push_output(crate::t!("No table styles.").as_ref());
            } else {
                app.command_line.push_output(
                    crate::tf!("TableStyles:\n  {}", styles.join("\n  ")).as_ref(),
                );
            }
        }
        "NEW" | "N" => {
            let name = parts.get(1).copied().unwrap_or("").to_string();
            if name.is_empty() {
                app.command_line
                    .push_error(crate::t!("Usage: TABLESTYLE NEW <name>").as_ref());
            } else if name_refused(app, "TABLESTYLE", &name) {
            } else {
                let doc = &app.tabs[i].scene.session.document;
                let exists = doc.objects.values().any(|o| {
                    matches!(o, ObjectType::TableStyle(s) if s.name.eq_ignore_ascii_case(&name))
                });
                if exists {
                    app.command_line.push_error(
                        crate::tf!("TABLESTYLE: '{}' already exists.", name).as_ref(),
                    );
                } else {
                    app.push_undo_snapshot(i, "TABLESTYLE NEW");
                    let handle = app.tabs[i].scene.session.document.allocate_handle();
                    app.insert_default_style(crate::app::StyleKind::Table, &name, handle);
                    app.tabs[i].dirty = true;
                    app.command_line.push_output(
                        crate::tf!("TABLESTYLE: '{}' created.", name).as_ref(),
                    );
                }
            }
        }
        "SET" | "S" => {
            let name = parts.get(1).copied().unwrap_or("").to_string();
            if name.is_empty() {
                app.command_line.push_error(
                    crate::t!(
                        "Usage: TABLESTYLE SET <name> [<property> <value>]"
                    )
                    .as_ref(),
                );
            } else {
                let doc = &app.tabs[i].scene.session.document;
                let handle = doc.objects.iter().find_map(|(handle, object)| {
                    match object {
                        ObjectType::TableStyle(s)
                            if s.name.eq_ignore_ascii_case(&name) =>
                        {
                            Some(*handle)
                        }
                        _ => None,
                    }
                });
                let Some(handle) = handle else {
                    app.command_line.push_error(
                        crate::tf!("TABLESTYLE: no table style named '{name}'.")
                            .as_ref(),
                    );
                    return Some(Task::none());
                };
                if parts.len() < 4 {
                    app.push_undo_snapshot(i, "TABLESTYLE SET");
                    let doc = &mut app.tabs[i].scene.session.document;
                    let style_name = match doc.objects.get(&handle) {
                        Some(ObjectType::TableStyle(s)) => s.name.clone(),
                        _ => name.clone(),
                    };
                    doc.header.current_table_style_name = style_name.clone();
                    app.tabs[i].dirty = true;
                    app.command_line.push_output(
                        crate::tf!("Table style set to '{style_name}'.").as_ref(),
                    );
                    return Some(Task::none());
                }
                // `SET <name> <property> <value>` authors the
                // style itself: margins, text, row visibility and
                // the annotative flag, the properties the style
                // manager edits.
                enum Change {
                    HorizontalMargin(f64),
                    VerticalMargin(f64),
                    BothMargins(f64),
                    TextHeight(f64),
                    TextStyle(String, Option<document::Handle>),
                    Title(bool),
                    Header(bool),
                    Annotative(bool),
                }
                let property = parts[2].to_ascii_lowercase().replace(['_', '-'], "");
                let value = parts[3];
                // Margins and the text height: lengths.
                let number = |minimum: f64| {
                    crate::entities::common::parse_typed_length(value).filter(|v| *v >= minimum)
                };
                let flag = |value: &str| {
                    match value.to_ascii_uppercase().as_str() {
                        "1" | "YES" | "TRUE" | "ON" => Some(true),
                        "0" | "NO" | "FALSE" | "OFF" => Some(false),
                        _ => None,
                    }
                };
                let change = match property.as_str() {
                    "hmargin" | "horizontalmargin" => {
                        number(0.0).map(Change::HorizontalMargin)
                    }
                    "vmargin" | "verticalmargin" => {
                        number(0.0).map(Change::VerticalMargin)
                    }
                    "margin" | "cellmargin" => number(0.0).map(Change::BothMargins),
                    "textheight" | "height" => number(0.0).map(Change::TextHeight),
                    "textstyle" | "style" => {
                        app.tabs[i].scene.session.document.text_styles.get(value).map(
                            |text_style| {
                                Change::TextStyle(
                                    text_style.name.clone(),
                                    Some(text_style.handle),
                                )
                            },
                        )
                    }
                    "title" | "titlerow" => flag(value).map(Change::Title),
                    "header" | "headerrow" => flag(value).map(Change::Header),
                    "annotative" => flag(value).map(Change::Annotative),
                    _ => {
                        app.command_line.push_error(
                            crate::tf!(
                                "TABLESTYLE: unknown property '{property}'. Try: hmargin vmargin margin textheight textstyle title header annotative"
                            )
                            .as_ref(),
                        );
                        return Some(Task::none());
                    }
                };
                let Some(change) = change else {
                    app.command_line.push_error(
                        crate::tf!(
                            "TABLESTYLE: '{value}' is not a valid value for {property}."
                        )
                        .as_ref(),
                    );
                    return Some(Task::none());
                };
                app.push_undo_snapshot(i, "TABLESTYLE SET");
                let doc = &mut app.tabs[i].scene.session.document;
                let Some(ObjectType::TableStyle(style)) = doc.objects.get_mut(&handle)
                else {
                    return Some(Task::none());
                };
                // The DXF writer repeats the groups a style was read with.
                style.raw_dxf_codes = None;
                let summary = match change {
                    Change::HorizontalMargin(margin) => {
                        style.horizontal_margin = margin;
                        crate::tf!("horizontal margin = {margin:.3}")
                    }
                    Change::VerticalMargin(margin) => {
                        style.vertical_margin = margin;
                        crate::tf!("vertical margin = {margin:.3}")
                    }
                    Change::BothMargins(margin) => {
                        style.set_margins(margin);
                        crate::tf!("cell margin = {margin:.3}")
                    }
                    Change::TextHeight(height) => {
                        style.set_all_text_heights(height);
                        crate::tf!("text height = {height:.3}")
                    }
                    Change::TextStyle(text_style, text_handle) => {
                        style.set_all_text_styles(&text_style, text_handle);
                        crate::tf!("text style = {text_style}")
                    }
                    Change::Title(visible) => {
                        style.set_title_visible(visible);
                        crate::tf!("title row = {}", if visible { "shown" } else { "hidden" })
                    }
                    Change::Header(visible) => {
                        style.set_header_visible(visible);
                        crate::tf!("header row = {}", if visible { "shown" } else { "hidden" })
                    }
                    Change::Annotative(annotative) => {
                        style.annotative = annotative;
                        crate::tf!("annotative = {}", u8::from(annotative))
                    }
                };
                app.tabs[i]
                    .scene
                    .invalidate_object_style_dependencies(&[handle]);
                app.tabs[i].dirty = true;
                app.command_line.push_output(
                    crate::tf!("TABLESTYLE: '{name}': {summary}.").as_ref(),
                );
            }
        }
        _ => {
            app.command_line.push_error(
                crate::t!("Usage: TABLESTYLE [LIST|NEW <name>|SET <name>]").as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TABLESTYLE", "TS"],
    start_tablestyle_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "TABLESTYLE ",
    start: start_tablestyle_args,
});

/// MLSTYLE — Multiline Style Manager.
/// Usage:
/// MLSTYLE                — open dialog
/// MLSTYLE LIST / ?       — list all multiline styles
/// MLSTYLE NEW <name>     — create a new style
/// MLSTYLE SET <name>     — set current multiline style
/// MLSTYLE DEL <name>     — delete a style (not Standard)
fn start_mlstyle_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use document::objects::ObjectType;
    let raw_rest = cmd.split_once(' ').map(|(_, r)| r.trim()).unwrap_or("");
    let parts: Vec<&str> = raw_rest.split_whitespace().collect();
    let sub = parts.first().map(|s| s.to_uppercase()).unwrap_or_default();
    match sub.as_str() {
        "" | "DIALOG" | "UI" => {
            return Some(Task::done(Message::Ml(MlMsg::StyleDialogOpen)));
        }
        "LIST" | "?" => {
            let doc = &app.tabs[i].scene.session.document;
            let current = &doc.header.multiline_style;
            let styles: Vec<String> = doc
                .objects
                .values()
                .filter_map(|o| {
                    if let ObjectType::MLineStyle(s) = o {
                        Some(s)
                    } else {
                        None
                    }
                })
                .map(|s| {
                    let cur = if &s.name == current { " (current)" } else { "" };
                    format!("{}  [{}]{}", s.name, s.elements.len(), cur)
                })
                .collect();
            if styles.is_empty() {
                app.command_line
                    .push_output(crate::t!("No multiline styles.").as_ref());
            } else {
                app.command_line.push_output(
                    crate::tf!("MLineStyles:\n  {}", styles.join("\n  ")).as_ref(),
                );
            }
        }
        "NEW" | "N" => {
            let name = parts.get(1).copied().unwrap_or("").to_string();
            if name.is_empty() {
                app.command_line
                    .push_error(crate::t!("Usage: MLSTYLE NEW <name>").as_ref());
            } else if name_refused(app, "MLSTYLE", &name) {
            } else {
                let doc = &app.tabs[i].scene.session.document;
                let exists = doc.objects.values().any(|o| {
                    matches!(o, ObjectType::MLineStyle(s) if s.name.eq_ignore_ascii_case(&name))
                });
                if exists {
                    app.command_line.push_error(
                        crate::tf!("MLSTYLE: '{}' already exists.", name).as_ref(),
                    );
                } else {
                    app.push_undo_snapshot(i, "MLSTYLE NEW");
                    let handle = app.tabs[i].scene.session.document.allocate_handle();
                    app.insert_default_style(crate::app::StyleKind::MLine, &name, handle);
                    app.tabs[i].dirty = true;
                    app.command_line.push_output(
                        crate::tf!("MLSTYLE: '{}' created.", name).as_ref(),
                    );
                }
            }
        }
        "SET" | "S" => {
            let name = parts.get(1).copied().unwrap_or("").to_string();
            if name.is_empty() {
                app.command_line
                    .push_error(crate::t!("Usage: MLSTYLE SET <name>").as_ref());
            } else {
                let doc = &app.tabs[i].scene.session.document;
                let exists = doc.objects.values().any(|o| {
                    matches!(o, ObjectType::MLineStyle(s) if s.name.eq_ignore_ascii_case(&name))
                });
                if exists {
                    app.push_undo_snapshot(i, "MLSTYLE SET");
                    app.tabs[i].scene.session.document.header.multiline_style = name.clone();
                    app.tabs[i].dirty = true;
                    app.command_line.push_output(
                        crate::tf!("MLSTYLE: current style set to '{}'.", name)
                            .as_ref(),
                    );
                } else {
                    app.command_line.push_error(
                        crate::tf!("MLSTYLE: '{}' not found.", name).as_ref(),
                    );
                }
            }
        }
        "DEL" | "DELETE" => {
            let name = parts.get(1).copied().unwrap_or("").to_string();
            if name.is_empty() || name.eq_ignore_ascii_case("Standard") {
                app.command_line.push_error(
                    crate::t!("Cannot delete the Standard style.").as_ref(),
                );
            } else {
                let doc = &app.tabs[i].scene.session.document;
                let handle = doc.objects.iter().find_map(|(&h, o)| {
                    if let ObjectType::MLineStyle(s) = o {
                        if s.name.eq_ignore_ascii_case(&name) {
                            Some(h)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                });
                if let Some(h) = handle {
                    app.push_undo_snapshot(i, "MLSTYLE DEL");
                    app.tabs[i].scene.session.document.objects.remove(&h);
                    app.tabs[i].dirty = true;
                    app.command_line.push_output(
                        crate::tf!("MLSTYLE: '{}' deleted.", name).as_ref(),
                    );
                } else {
                    app.command_line.push_error(
                        crate::tf!("MLSTYLE: '{}' not found.", name).as_ref(),
                    );
                }
            }
        }
        _ => {
            app.command_line.push_error(
                crate::t!("Usage: MLSTYLE [LIST|NEW <name>|SET <name>|DEL <name>]")
                    .as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MLSTYLE"],
    start_mlstyle_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "MLSTYLE ",
    start: start_mlstyle_args,
});

/// ── UCS management (inline `UCS <option> …`) ─────────────────────
/// Store the current UCS inside the undo step that is open, so the change of
/// the UCS table and of the current UCS are one step. A block editor has its
/// own way: true asks the caller for [`OpenCADStudio::commit_active_ucs_change`].
fn keep_ucs_in_open_step(app: &mut OpenCADStudio, i: usize) -> bool {
    if app.tabs[i].active_block_edit.is_some() {
        return true;
    }
    app.tabs[i].persist_active_ucs();
    app.tabs[i].sync_ucs_to_scene();
    false
}

fn start_ucs_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use super::super::helpers::{ucs_rotated_z, ucs_to_wcs, ucs_z_axis};
    use document::tables::Ucs;
    use document::types::Vector3;
    let parts: Vec<&str> = cmd.splitn(4, ' ').collect();
    let sub = parts.get(1).map(|s| s.to_uppercase()).unwrap_or_default();
    let mut active_changed = false;
    match sub.as_str() {
        "" | "LIST" | "?" => {
            let active_name = app.tabs[i]
                .active_ucs
                .as_ref()
                .map(|u| u.name.clone())
                .unwrap_or_else(|| "WCS".into());
            let names: Vec<String> = app.tabs[i]
                .scene
                .session.document
                .ucss
                .iter()
                .map(|u| u.name.clone())
                .collect();
            if names.is_empty() {
                app.command_line.push_output(
                    crate::tf!(
                        "Active UCS: {}  |  No named UCSs defined.",
                        active_name
                    )
                    .as_ref(),
                );
            } else {
                app.command_line.push_output(
                    crate::tf!(
                        "Active UCS: {}  |  Named: {}",
                        active_name,
                        names.join(", ")
                    )
                    .as_ref(),
                );
            }
        }
        "SAVE" | "S" => {
            let name = parts.get(2).map(|s| s.trim()).unwrap_or("").to_string();
            if name.is_empty() {
                app.command_line
                    .push_error(crate::t!("Usage: UCS SAVE <name>").as_ref());
            } else if name_refused(app, "UCS", &name) {
            } else {
                // Save the current active UCS under this name.
                app.push_undo_snapshot(i, "UCS");
                let mut ucs = match &app.tabs[i].active_ucs {
                    Some(u) => {
                        let mut saved = u.clone();
                        saved.name = name.clone();
                        saved
                    }
                    None => Ucs::new(&name), // save WCS (identity)
                };
                ucs.handle = app.tabs[i]
                    .scene
                    .session.document
                    .ucss
                    .get(&name)
                    .map(|existing| existing.handle)
                    .filter(|handle| !handle.is_null())
                    .unwrap_or_else(|| app.tabs[i].scene.session.document.allocate_handle());
                app.tabs[i].scene.session.document.ucss.add_or_replace(ucs.clone());
                app.tabs[i].scene.bump_ucs_epoch();
                app.tabs[i].active_ucs = Some(ucs);
                active_changed = keep_ucs_in_open_step(app, i);
                app.tabs[i].dirty = true;
                app.command_line
                    .push_output(crate::tf!("UCS '{}' saved.", name).as_ref());
            }
        }
        "DELETE" | "DEL" | "D" => {
            let name = parts.get(2).map(|s| s.trim()).unwrap_or("").to_string();
            if name.is_empty() {
                app.command_line
                    .push_error(crate::t!("Usage: UCS DELETE <name>").as_ref());
            } else if app.tabs[i].scene.session.document.ucss.get(&name).is_none() {
                app.command_line
                    .push_error(crate::tf!("UCS '{}' not found.", name).as_ref());
            } else {
                app.push_undo_snapshot(i, "UCS");
                let Some(removed) = app.tabs[i].scene.session.document.ucss.remove(&name) else {
                    return Some(app.finish_dispatch(command_text));
                };
                app.tabs[i].scene.bump_ucs_epoch();
                let removed_handle = removed.handle;
                for entity in app.tabs[i].scene.session.document.entities_mut() {
                    if let document::EntityType::Viewport(viewport) = entity {
                        if viewport.ucs_handle == removed_handle {
                            viewport.ucs_handle = document::Handle::NULL;
                        }
                    }
                }
                // A view keeps the plane it was saved with, without the name.
                for view in app.tabs[i].scene.session.document.views.iter_mut() {
                    for handle in [&mut view.named_ucs_handle, &mut view.base_ucs_handle] {
                        if *handle == removed_handle {
                            *handle = document::Handle::NULL;
                        }
                    }
                }
                let active_matches =
                    app.tabs[i].active_ucs.as_ref().is_some_and(|ucs| {
                        (!removed_handle.is_null() && ucs.handle == removed_handle)
                            || ucs.name.eq_ignore_ascii_case(&name)
                    });
                if active_matches {
                    if let Some(active) = app.tabs[i].active_ucs.as_mut() {
                        active.name = "*ACTIVE*".to_string();
                        active.handle = document::Handle::NULL;
                        active.named_ucs_handle = document::Handle::NULL;
                        active.base_ucs_handle = document::Handle::NULL;
                    }
                    active_changed = keep_ucs_in_open_step(app, i);
                }
                app.tabs[i].dirty = true;
                app.command_line
                    .push_output(crate::tf!("UCS '{}' deleted.", name).as_ref());
            }
        }
        "W" | "WORLD" => {
            app.tabs[i].active_ucs = None;
            active_changed = true;
            app.command_line.push_output(
                crate::t!("UCS reset to World Coordinate System.").as_ref(),
            );
        }
        "VIEW" | "V" => {
            let rotation = app.tabs[i].scene.active_camera_rotation();
            let origin = app.tabs[i]
                .active_ucs
                .as_ref()
                .map(|ucs| ucs.origin)
                .unwrap_or(Vector3::ZERO);
            let x = rotation * glam::Vec3::X;
            let y = rotation * glam::Vec3::Y;
            let mut ucs = Ucs::new("*VIEW*");
            ucs.origin = origin;
            ucs.x_axis = Vector3::new(x.x as f64, x.y as f64, x.z as f64);
            ucs.y_axis = Vector3::new(y.x as f64, y.y as f64, y.z as f64);
            app.tabs[i].active_ucs = Some(ucs);
            active_changed = true;
            app.command_line
                .push_output(crate::t!("UCS aligned to the current view.").as_ref());
        }
        // UCS FACE <handle> <x,y,z> — adopt a solid's planar face
        // as the drawing plane. This is the move Fusion calls
        // "create sketch on a face": pick the face, draw flat on
        // it, extrude. The pick comes from a surface pick, so it
        // already lies on the face and serves as the origin.
        "FACE" | "F" => {
            let target = parts
                .get(2)
                .and_then(|token| {
                    u64::from_str_radix(token.trim().trim_start_matches("0x"), 16).ok()
                })
                .map(document::Handle::new)
                .zip(
                    parts
                        .get(3)
                        .and_then(|value| super::super::helpers::parse_coord(value))
                        .map(|(point, _)| point),
                );
            match target {
                // Bare `UCS FACE` starts the pick. The click comes
                // back through this same arm with a handle and a
                // surface point, so both entry points share the
                // plane construction below.
                None => {
                    let picker = crate::command::UcsPickCommand { face: true };
                    app.command_line.push_info(&picker.prompt());
                    app.tabs[i].active_cmd = Some(Box::new(picker));
                }
                Some((handle, pick)) => {
                    app.tabs[i].scene.set_ducs_face_at(None);
                    app.tabs[i].scene.restore_solid_models(&[handle]);
                    let built =
                        app.tabs[i]
                            .scene
                            .models.solid_models
                            .get(&handle)
                            .and_then(|body| {
                                use crate::scene::model::solid_model;
                                let face = solid_model::nearest_planar_face(
                                    body,
                                    pick.to_array(),
                                )?;
                                solid_model::planar_face_ucs(
                                    body,
                                    face,
                                    pick.to_array(),
                                )
                            });
                    match built {
                        Some(ucs) => {
                            app.tabs[i].active_ucs = Some(ucs);
                            active_changed = true;
                            app.command_line.push_output(
                                crate::t!("UCS aligned to the selected face.").as_ref(),
                            );
                        }
                        None => app.command_line.push_error(
                            crate::t!("UCS FACE: no planar face at that point.")
                                .as_ref(),
                        ),
                    }
                }
            }
        }
        // UCS OBJECT <handle> — adopt the plane of a planar
        // entity. Reuses the profile extraction EXTRUDE already
        // runs, so anything extrudable can also be sketched on.
        "OBJECT" | "OB" => {
            let target = parts
                .get(2)
                .and_then(|token| {
                    u64::from_str_radix(token.trim().trim_start_matches("0x"), 16).ok()
                })
                .map(document::Handle::new);
            match target {
                // Bare `UCS OBJECT` starts the pick; the click
                // comes back through this arm with the handle.
                None => {
                    let picker = crate::command::UcsPickCommand { face: false };
                    app.command_line.push_info(&picker.prompt());
                    app.tabs[i].active_cmd = Some(Box::new(picker));
                }
                Some(handle) => {
                    let pick = parts
                        .get(3)
                        .and_then(|value| super::super::helpers::parse_coord(value))
                        .map(|(point, _)| point);
                    let entity = app.tabs[i].scene.session.document.get_entity(handle);
                    let by_rule = entity
                        .and_then(|e| object_ucs_axes(e, pick))
                        .map(|(origin, x, y)| {
                            let mut ucs = Ucs::new("*ACTIVE*");
                            ucs.origin = Vector3::new(origin.x, origin.y, origin.z);
                            ucs.x_axis = Vector3::new(x.x, x.y, x.z);
                            ucs.y_axis = Vector3::new(y.x, y.y, y.z);
                            ucs
                        });
                    let built = by_rule.or_else(|| {
                        entity.and_then(
                            crate::scene::model::sweep_model::extrusion_profile_of,
                        )
                        .and_then(|(profile, _)| {
                            // The profile plane already carries the
                            // entity's own in-plane axes, so adopt
                            // them rather than re-deriving X from
                            // the normal: a sketch started on a
                            // circle then lines up with how that
                            // circle is stored, not with an
                            // arbitrary reference direction.
                            let plane = profile.plane;
                            let x = glam::DVec3::from_array(plane.x_axis);
                            let y = glam::DVec3::from_array(plane.y_axis);
                            if x.length_squared() < 1e-12 || y.length_squared() < 1e-12
                            {
                                return None;
                            }
                            let mut ucs = Ucs::new("*ACTIVE*");
                            ucs.origin = Vector3::new(
                                plane.origin[0],
                                plane.origin[1],
                                plane.origin[2],
                            );
                            ucs.x_axis = Vector3::new(x.x, x.y, x.z);
                            ucs.y_axis = Vector3::new(y.x, y.y, y.z);
                            Some(ucs)
                        })
                    });
                    match built {
                        Some(ucs) => {
                            app.tabs[i].active_ucs = Some(ucs);
                            active_changed = true;
                            app.command_line.push_output(
                                crate::t!("UCS aligned to the selected object.")
                                    .as_ref(),
                            );
                        }
                        None => app.command_line.push_error(
                            crate::t!("UCS OBJECT: entity defines no plane.").as_ref(),
                        ),
                    }
                }
            }
        }
        "3POINTW" => {
            let raw = parts.get(2).copied().unwrap_or("");
            let points: Vec<glam::DVec3> = raw
                .split('|')
                .filter_map(|value| {
                    super::super::helpers::parse_coord(value).map(|(point, _)| point)
                })
                .collect();
            if points.len() == 3 {
                let x = (points[1] - points[0]).normalize_or_zero();
                let toward_y = points[2] - points[0];
                let z = x.cross(toward_y).normalize_or_zero();
                let y = z.cross(x).normalize_or_zero();
                if x.length_squared() > 1e-12
                    && y.length_squared() > 1e-12
                    && z.length_squared() > 1e-12
                {
                    let mut ucs = Ucs::new("*ACTIVE*");
                    ucs.origin = Vector3::new(points[0].x, points[0].y, points[0].z);
                    ucs.x_axis = Vector3::new(x.x, x.y, x.z);
                    ucs.y_axis = Vector3::new(y.x, y.y, y.z);
                    app.tabs[i].active_ucs = Some(ucs);
                    active_changed = true;
                    app.command_line.push_output(
                        crate::t!("UCS defined from three points.").as_ref(),
                    );
                } else {
                    app.command_line.push_error(
                        crate::t!("UCS points must define two non-collinear axes.")
                            .as_ref(),
                    );
                }
            } else {
                app.command_line.push_error(
                    crate::t!("UCS requires origin, X-axis point and XY-plane point.")
                        .as_ref(),
                );
            }
        }
        // UCS ORIGIN x,y,z  — shift the active UCS origin, keep axes
        "ORIGIN" | "O" | "ORIGINW" => {
            let coord_str = parts.get(2).copied().unwrap_or("");
            if let Some((pt, _)) = super::super::helpers::parse_coord(coord_str) {
                // `pt` is in current UCS space; convert to WCS.
                // The @/# relative-coordinate prefix is ignored
                // here — a UCS origin is always absolute.
                let wcs_origin = if sub == "ORIGINW" {
                    pt
                } else if let Some(ref ucs) = app.tabs[i].active_ucs {
                    ucs_to_wcs(pt, ucs)
                } else {
                    pt
                };
                let ucs = app.tabs[i]
                    .active_ucs
                    .get_or_insert_with(|| Ucs::new("*ACTIVE*"));
                ucs.origin = Vector3::new(
                    wcs_origin.x as f64,
                    wcs_origin.y as f64,
                    wcs_origin.z as f64,
                );
                active_changed = true;
                app.command_line.push_output(
                    crate::tf!(
                        "UCS origin set to ({:.4}, {:.4}, {:.4}).",
                        wcs_origin.x,
                        wcs_origin.y,
                        wcs_origin.z
                    )
                    .as_ref(),
                );
            } else {
                app.command_line
                    .push_error(crate::t!("Usage: UCS ORIGIN x,y,z").as_ref());
            }
        }
        // UCS Z angle  — rotate active UCS around its Z axis by degrees
        "Z" => {
            let deg: Option<f32> = parts.get(2).and_then(|s| s.trim().parse().ok());
            if let Some(angle_deg) = deg {
                let rad = angle_deg.to_radians();
                let current = app.tabs[i].active_ucs.as_ref();
                let origin = current
                    .map(|u| glam::DVec3::new(u.origin.x, u.origin.y, u.origin.z))
                    .unwrap_or(glam::DVec3::ZERO);
                let mut new_ucs = ucs_rotated_z(origin, rad);
                // If already had axes, compose rotation on top
                if let Some(ref ucs) = app.tabs[i].active_ucs {
                    let old_x = glam::Vec3::new(
                        ucs.x_axis.x as f32,
                        ucs.x_axis.y as f32,
                        ucs.x_axis.z as f32,
                    );
                    let old_y = glam::Vec3::new(
                        ucs.y_axis.x as f32,
                        ucs.y_axis.y as f32,
                        ucs.y_axis.z as f32,
                    );
                    let z_ax = ucs_z_axis(ucs).as_vec3();
                    let rot = glam::Quat::from_axis_angle(z_ax, rad);
                    let nx = rot * old_x;
                    let ny = rot * old_y;
                    new_ucs.x_axis =
                        Vector3::new(nx.x as f64, nx.y as f64, nx.z as f64);
                    new_ucs.y_axis =
                        Vector3::new(ny.x as f64, ny.y as f64, ny.z as f64);
                }
                app.tabs[i].active_ucs = Some(new_ucs);
                active_changed = true;
                app.command_line.push_output(
                    crate::tf!("UCS rotated {:.2}° around Z.", angle_deg).as_ref(),
                );
            } else {
                app.command_line
                    .push_error(crate::t!("Usage: UCS Z <angle_degrees>").as_ref());
            }
        }
        // UCS X angle  — rotate around current UCS X axis
        "X" => {
            let deg: Option<f32> = parts.get(2).and_then(|s| s.trim().parse().ok());
            if let Some(angle_deg) = deg {
                let rad = angle_deg.to_radians();
                let ucs = app.tabs[i]
                    .active_ucs
                    .get_or_insert_with(|| Ucs::new("*ACTIVE*"));
                let x_ax = glam::Vec3::new(
                    ucs.x_axis.x as f32,
                    ucs.x_axis.y as f32,
                    ucs.x_axis.z as f32,
                );
                let old_y = glam::Vec3::new(
                    ucs.y_axis.x as f32,
                    ucs.y_axis.y as f32,
                    ucs.y_axis.z as f32,
                );
                let rot = glam::Quat::from_axis_angle(x_ax, rad);
                let ny = rot * old_y;
                ucs.y_axis = Vector3::new(ny.x as f64, ny.y as f64, ny.z as f64);
                active_changed = true;
                app.command_line.push_output(
                    crate::tf!("UCS rotated {:.2}° around X.", angle_deg).as_ref(),
                );
            } else {
                app.command_line
                    .push_error(crate::t!("Usage: UCS X <angle_degrees>").as_ref());
            }
        }
        // UCS Y angle  — rotate around current UCS Y axis
        "Y" => {
            let deg: Option<f32> = parts.get(2).and_then(|s| s.trim().parse().ok());
            if let Some(angle_deg) = deg {
                let rad = angle_deg.to_radians();
                let ucs = app.tabs[i]
                    .active_ucs
                    .get_or_insert_with(|| Ucs::new("*ACTIVE*"));
                let y_ax = glam::Vec3::new(
                    ucs.y_axis.x as f32,
                    ucs.y_axis.y as f32,
                    ucs.y_axis.z as f32,
                );
                let old_x = glam::Vec3::new(
                    ucs.x_axis.x as f32,
                    ucs.x_axis.y as f32,
                    ucs.x_axis.z as f32,
                );
                let rot = glam::Quat::from_axis_angle(y_ax, rad);
                let nx = rot * old_x;
                ucs.x_axis = Vector3::new(nx.x as f64, nx.y as f64, nx.z as f64);
                active_changed = true;
                app.command_line.push_output(
                    crate::tf!("UCS rotated {:.2}° around Y.", angle_deg).as_ref(),
                );
            } else {
                app.command_line
                    .push_error(crate::t!("Usage: UCS Y <angle_degrees>").as_ref());
            }
        }
        _ => {
            // UCS <name> — activate a named UCS
            let name = sub.clone();
            if let Some(named) = app.tabs[i].scene.session.document.ucss.get(&name).cloned() {
                app.tabs[i].active_ucs = Some(named);
                active_changed = true;
                app.command_line
                    .push_output(crate::tf!("UCS '{}' activated.", name).as_ref());
            } else {
                app.command_line.push_error(crate::tf!(
                    "UCS '{}' not found.  Usage: UCS LIST | SAVE <name> | DELETE <name> | W | ORIGIN x,y,z | X/Y/Z <angle>",
                    name
                ).as_ref());
            }
        }
    }
    if active_changed {
        app.commit_active_ucs_change(i, "UCS");
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "UCS ",
    start: start_ucs_args,
});

fn start_mleaderstyle_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use document::objects::{MultiLeaderStyle, ObjectType};
    let raw_rest = cmd.trim_start_matches("MLEADERSTYLE").trim();
    let parts: Vec<&str> = raw_rest.split_whitespace().collect();
    let sub = parts.first().map(|s| s.to_uppercase()).unwrap_or_default();
    match sub.as_str() {
        "" | "DIALOG" | "UI" => {
            return Some(Task::done(Message::MLeader(MLeaderMsg::StyleDialogOpen)));
        }
        "LIST" | "?" => {
            let used: std::collections::HashMap<document::Handle, usize> = app.tabs[i]
                .scene
                .session.document
                .entities()
                .filter_map(|entity| match entity {
                    document::EntityType::MultiLeader(leader) => leader.style_handle,
                    _ => None,
                })
                .fold(std::collections::HashMap::new(), |mut counts, handle| {
                    *counts.entry(handle).or_insert(0) += 1;
                    counts
                });
            let styles: Vec<String> = app.tabs[i]
                .scene
                .session.document
                .objects
                .values()
                .filter_map(|o| {
                    if let ObjectType::MultiLeaderStyle(s) = o {
                        Some(
                            crate::tf!(
                                "{}(txt:{:.2} asz:{:.2} landing:{:.2} used:{})",
                                s.name,
                                s.text_height,
                                s.arrowhead_size,
                                s.landing_distance,
                                used.get(&s.handle).copied().unwrap_or(0)
                            )
                            .into_owned(),
                        )
                    } else {
                        None
                    }
                })
                .collect();
            let current = &app.tabs[i].active_mleader_style;
            if styles.is_empty() {
                app.command_line.push_output(
                    crate::tf!("MLeader styles: (none)  active: {current}").as_ref(),
                );
            } else {
                app.command_line.push_output(
                    crate::tf!(
                        "MLeader styles: {}  active: {current}",
                        styles.join(", ")
                    )
                    .as_ref(),
                );
            }
        }
        "NEW" | "N" => {
            let name = parts.get(1).map(|s| s.trim()).unwrap_or("").to_string();
            let options: Vec<(String, String)> = parts[2..]
                .chunks(2)
                .map(|pair| {
                    (
                        pair.first().unwrap_or(&"").to_lowercase(),
                        pair.get(1).unwrap_or(&"").to_string(),
                    )
                })
                .collect();
            if name.is_empty() {
                app.command_line.push_error(
                    crate::t!("Usage: MLEADERSTYLE NEW <name> [property value …]")
                        .as_ref(),
                );
            } else if name_refused(app, "MLEADERSTYLE", &name) {
            } else if !parts[2..].len().is_multiple_of(2) {
                app.command_line.push_error(
                    crate::t!("MLEADERSTYLE: name each option and its value in pairs, e.g. NEW NOTE-2.5 TEXT 2.5 ARROW CLOSED.").as_ref(),
                );
            } else if parts[2..]
                .chunks(2)
                .any(|pair| pair.get(1).is_none_or(|value| value.trim().is_empty()))
            {
                app.command_line.push_error(
                    crate::t!("MLEADERSTYLE: an option is missing its value.").as_ref(),
                );
            } else {
                let already_exists = app.tabs[i].scene.session.document.objects.values().any(
                    |o| matches!(o, ObjectType::MultiLeaderStyle(s) if s.name.eq_ignore_ascii_case(&name)),
                );
                if already_exists {
                    app.command_line.push_error(
                        crate::tf!("MLEADERSTYLE: '{}' already exists.", name).as_ref(),
                    );
                } else {
                    // Before the style is there, so undo removes it.
                    app.push_undo_snapshot(i, "MLEADERSTYLE NEW");
                    let handle = app.tabs[i].scene.session.document.allocate_handle();
                    let mut style = MultiLeaderStyle::new(&name);
                    style.description = name.clone();
                    style.handle = handle;
                    app.tabs[i]
                        .scene
                        .session.document
                        .objects
                        .insert(handle, ObjectType::MultiLeaderStyle(Box::new(style)));
                    crate::app::style_ops::sync_mleaderstyle_dictionary(
                        &mut app.tabs[i].scene.session.document,
                    );
                    let mut applied_options = Vec::new();
                    for (prop, value) in &options {
                        match app.set_mleader_style_property(i, &name, prop, value) {
                            Ok(_) => applied_options.push(prop.clone()),
                            Err(why) => {
                                // No half-made style stays behind.
                                app.undo_entries_reported(1, false);
                                drop(app.tabs[i].history.take_redo());
                                app.command_line.push_error(
                                    crate::tf!("MLEADERSTYLE: {why}").as_ref(),
                                );
                                return Some(Task::none());
                            }
                        }
                    }
                    app.tabs[i].dirty = true;
                    app.command_line.push_output(
                        crate::tf!(
                            "MLEADERSTYLE: '{}' created{}{}.",
                            name,
                            if applied_options.is_empty() {
                                ""
                            } else {
                                " with "
                            },
                            applied_options.join(", ")
                        )
                        .as_ref(),
                    );
                }
            }
        }
        "SET" | "S" => {
            // MLEADERSTYLE SET <name> <property> <value>
            // Properties: text_height arrowhead_size landing_distance
            // landing_gap scale arrowhead
            let style_name = parts.get(1).map(|s| s.trim()).unwrap_or("").to_string();
            let prop = parts.get(2).map(|s| s.trim()).unwrap_or("").to_string();
            let val_str = parts.get(3).map(|s| s.trim()).unwrap_or("");
            if style_name.is_empty() || prop.is_empty() || val_str.is_empty() {
                app.command_line.push_error(
                    crate::t!("Usage: MLEADERSTYLE SET <name> <property> <value>")
                        .as_ref(),
                );
            } else if mleader_style_by_name(&app.tabs[i].scene.session.document, &style_name)
                .is_none()
            {
                app.command_line.push_error(
                    crate::tf!("MLEADERSTYLE: '{}' not found.", style_name).as_ref(),
                );
            } else {
                app.push_undo_snapshot(i, "MLEADERSTYLE SET");
                match app.set_mleader_style_property(i, &style_name, &prop, val_str) {
                    Ok(updated) => {
                        app.tabs[i].dirty = true;
                        app.command_line.push_output(
                            crate::tf!(
                                "MLEADERSTYLE: '{style_name}'.{prop} = {val_str} ({updated} multileader(s) updated)."
                            )
                            .as_ref(),
                        );
                    }
                    Err(why) => {
                        app.discard_last_undo_entry(i);
                        app.command_line
                            .push_error(crate::tf!("MLEADERSTYLE: {why}").as_ref());
                    }
                }
            }
        }
        "APPLY" | "A" => {
            // MLEADERSTYLE APPLY <name> [ALL]
            // Without ALL the current selection is restyled.
            let style_name = parts.get(1).map(|s| s.trim()).unwrap_or("").to_string();
            let all = parts
                .get(2)
                .is_some_and(|word| word.eq_ignore_ascii_case("ALL"));
            let Some(style) =
                mleader_style_by_name(&app.tabs[i].scene.session.document, &style_name)
            else {
                app.command_line.push_error(
                    crate::tf!("MLEADERSTYLE: '{}' not found.", style_name).as_ref(),
                );
                return Some(Task::none());
            };
            let handles: Vec<document::Handle> = if all {
                mleader_handles(&app.tabs[i].scene.session.document)
            } else {
                app.tabs[i]
                    .scene
                    .selected_entities()
                    .into_iter()
                    .map(|(handle, _)| handle)
                    .filter(|handle| {
                        matches!(
                            app.tabs[i].scene.session.document.get_entity(*handle),
                            Some(document::EntityType::MultiLeader(_))
                        )
                    })
                    .collect()
            };
            if handles.is_empty() {
                app.command_line.push_info(
                    crate::t!(
                        "MLEADERSTYLE: select multileaders first, or add ALL to restyle every one."
                    )
                    .as_ref(),
                );
                return Some(Task::none());
            }
            app.push_undo_snapshot(i, "MLEADERSTYLE APPLY");
            let mut changed_handles = Vec::new();
            for &handle in &handles {
                if crate::scene::annotative::apply_mleader_style_to_object(
                    &mut app.tabs[i].scene.session.document,
                    handle,
                    &style,
                ) {
                    changed_handles.push(handle);
                }
            }
            let applied = changed_handles.len();
            app.invalidate_property_targets_or_blocks(i, &changed_handles);
            app.tabs[i].dirty = true;
            app.command_line.push_output(
                crate::tf!(
                    "MLEADERSTYLE: applied '{}' to {applied} multileader(s).",
                    style.name
                )
                .as_ref(),
            );
        }
        "INFO" | "STATUS" | "READ" => {
            // MLEADERSTYLE INFO [ALL]
            let all = parts
                .get(1)
                .is_some_and(|word| word.eq_ignore_ascii_case("ALL"));
            let handles: Vec<document::Handle> = if all {
                mleader_handles(&app.tabs[i].scene.session.document)
            } else {
                app.tabs[i]
                    .scene
                    .selected_entities()
                    .into_iter()
                    .map(|(handle, _)| handle)
                    .filter(|handle| {
                        matches!(
                            app.tabs[i].scene.session.document.get_entity(*handle),
                            Some(document::EntityType::MultiLeader(_))
                        )
                    })
                    .collect()
            };
            if handles.is_empty() {
                app.command_line.push_info(
                    crate::t!(
                        "MLEADERSTYLE: select multileaders first, or add ALL to read every one."
                    )
                    .as_ref(),
                );
                return Some(Task::none());
            }
            for handle in handles {
                let style = match app.tabs[i].scene.session.document.get_entity(handle) {
                    Some(document::EntityType::MultiLeader(leader)) => {
                        mleader_style_name(
                            &app.tabs[i].scene.session.document,
                            leader.style_handle,
                        )
                    }
                    _ => continue,
                };
                app.command_line.push_output(
                    crate::tf!("MLEADER {:x}: {style}", handle.value()).as_ref(),
                );
            }
        }
        "CURRENT" | "C" | "ACTIVE" => {
            let name = parts.get(1).map(|s| s.trim()).unwrap_or("").to_string();
            if name.is_empty() {
                app.command_line.push_output(
                    crate::tf!(
                        "Current MLeader style: {}",
                        app.tabs[i].active_mleader_style
                    )
                    .as_ref(),
                );
            } else {
                let exists = name.eq_ignore_ascii_case("Standard")
                    || mleader_style_by_name(&app.tabs[i].scene.session.document, &name)
                        .is_some();
                if exists {
                    app.tabs[i].active_mleader_style = name.clone();
                    app.command_line.push_output(
                        crate::tf!("MLEADERSTYLE: current style set to '{name}'.")
                            .as_ref(),
                    );
                } else {
                    app.command_line.push_error(
                        crate::tf!("MLEADERSTYLE: '{}' not found.", name).as_ref(),
                    );
                }
            }
        }
        _ => {
            app.command_line.push_error(
                crate::t!("Usage: MLEADERSTYLE LIST | NEW <name> [prop value …] | SET <name> <prop> <val> | APPLY <name> [ALL] | INFO [ALL] | CURRENT [<name>]").as_ref()
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MLEADERSTYLE"],
    start_mleaderstyle_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "MLEADERSTYLE ",
    start: start_mleaderstyle_args,
});

/// Bare UCS → interactive front-end (option then value as steps), so
/// `UCS Z 90` is typable in the command line and works headlessly.
/// The front-end delegates back to the inline handler below. (#169)
fn start_ucs(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::view::ucs_cmd::UcsCommand;
    let cmd_obj = UcsCommand::new();
    app.command_line.push_info(&cmd_obj.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd_obj));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["UCS"],
    start_ucs
));

fn start_plan(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::KeywordCommand;
    let c = KeywordCommand::new(
        "PLAN",
        "PLAN  [Current ucs / Ucs / World] <Current>:",
        vec![
            ("Current ucs", "CURRENT", None),
            ("Ucs", "UCS", Some("PLAN UCS  ucs name:")),
            ("World", "WORLD", None),
        ],
    )
    .with_default("CURRENT");
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PLAN"],
    start_plan
));

fn start_view_args_3(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    Some(app.run_dash_view(&cmd["-VIEW >".len()..], i))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-VIEW >",
    start: start_view_args_3,
});

fn start_view_args_2(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    Some(app.run_command_line(cmd))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-VIEW ",
    start: start_view_args_2,
});

fn start_view_2(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::KeywordCommand;
    let c = KeywordCommand::new(
        "VIEW",
        "VIEW  [List / Save / Restore / Delete]:",
        vec![
            ("List", "LIST", None),
            ("Save", "SAVE", Some("VIEW SAVE  new view name:")),
            ("Restore", "RESTORE", Some("VIEW RESTORE  view name:")),
            ("Delete", "DELETE", Some("VIEW DELETE  view name:")),
        ],
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VIEW"],
    start_view_2
));

fn start_dimstyle_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use document::tables::DimStyle;
    let raw_rest = cmd.split_once(' ').map(|(_, r)| r.trim()).unwrap_or("");
    let parts: Vec<&str> = raw_rest.split_whitespace().collect();
    let sub = parts.first().map(|s| s.to_uppercase()).unwrap_or_default();
    match sub.as_str() {
        // No sub-command or "DIALOG" → open the DimStyle Manager dialog
        "" | "DIALOG" | "UI" => {
            return Some(Task::done(Message::DimStyleDlg(DsMsg::Open)));
        }
        "LIST" | "?" => {
            let styles: Vec<String> = app.tabs[i]
                .scene
                .session.document
                .dim_styles
                .iter()
                .map(|s| {
                    crate::tf!("{}(txt:{:.2} asz:{:.2})", s.name, s.dimtxt, s.dimasz)
                        .into_owned()
                })
                .collect();
            if styles.is_empty() {
                app.command_line
                    .push_output(crate::t!("No dim styles defined.").as_ref());
            } else {
                app.command_line.push_output(
                    crate::tf!("DimStyles: {}", styles.join(", ")).as_ref(),
                );
            }
        }
        "NEW" | "N" => {
            let name = parts.get(1).map(|s| s.trim()).unwrap_or("").to_string();
            if name.is_empty() {
                app.command_line
                    .push_error(crate::t!("Usage: DIMSTYLE NEW <name>").as_ref());
            } else if app.tabs[i].scene.session.document.dim_styles.contains(&name) {
                app.command_line.push_error(
                    crate::tf!("DIMSTYLE: '{}' already exists.", name).as_ref(),
                );
            } else if let Err(reason) = validated_symbol_name(&name, "a style name") {
                app.command_line
                    .push_error(crate::tf!("DIMSTYLE: {}.", reason).as_ref());
            } else {
                let undo = app.begin_dim_style_undo(
                    i,
                    "DIMSTYLE NEW",
                    std::slice::from_ref(&name),
                );
                let mut style = DimStyle::new(&name);
                style.handle = app.tabs[i].scene.session.document.allocate_handle();
                let _ = app.tabs[i].scene.session.document.dim_styles.add(style);
                app.tabs[i].dirty = true;
                app.commit_dim_style_undo(i, undo);
                app.command_line
                    .push_output(crate::tf!("DIMSTYLE: '{}' created.", name).as_ref());
            }
        }
        "SET" | "S" => {
            // DIMSTYLE SET <name> <variable> <value>
            // e.g. DIMSTYLE SET Standard dimtxt 2.5
            let style_name = parts.get(1).map(|s| s.trim()).unwrap_or("").to_string();
            let prop = parts.get(2).map(|s| s.to_lowercase()).unwrap_or_default();
            let value = parts.get(3).map(|s| s.trim()).unwrap_or("");
            if value.is_empty() {
                app.command_line.push_error(
                    crate::t!("Usage: DIMSTYLE SET <name> <property> <value>").as_ref(),
                );
            } else {
                let undo = app.begin_dim_style_undo(
                    i,
                    "DIMSTYLE SET",
                    std::slice::from_ref(&style_name),
                );
                let doc = &mut app.tabs[i].scene.session.document;
                let block = doc
                    .block_records
                    .get(value)
                    .map(|record| (record.handle, record.name.clone()));
                let text_style = doc
                    .text_styles
                    .get(value)
                    .map(|style| (style.handle, style.name.clone()));
                let spacing = doc.dim_styles.get(&style_name).map(|style| style.dimdli);
                let set = doc.dim_styles.get_mut(&style_name).map(|style| {
                    crate::app::dim_variables::set(
                        style,
                        &prop.to_uppercase(),
                        value,
                        &|_| block.clone(),
                        &|_| text_style.clone(),
                    )
                });
                match set {
                    Some(Ok((_, new_value))) => {
                        if let Some(was) = spacing {
                            crate::scene::creation_style::follow_style_dimdli(
                                doc,
                                &style_name,
                                was,
                            );
                        }
                        app.tabs[i].dirty = true;
                        app.tabs[i]
                            .scene
                            .invalidate_dim_style_dependencies(&style_name);
                        app.commit_dim_style_undo(i, undo);
                        app.command_line.push_output(
                            crate::tf!(
                                "DIMSTYLE: {} = {} in '{}'.",
                                prop.to_uppercase(),
                                new_value,
                                style_name
                            )
                            .as_ref(),
                        );
                    }
                    Some(Err(reason)) => {
                        app.command_line
                            .push_error(crate::tf!("DIMSTYLE: {}.", reason).as_ref());
                    }
                    None => app.command_line.push_error(
                        crate::tf!("DIMSTYLE: '{}' not found.", style_name).as_ref(),
                    ),
                }
            }
        }
        _ => {
            app.command_line.push_error(
                crate::t!(
                    "Usage: DIMSTYLE LIST | NEW <name> | SET <name> <prop> <val>"
                )
                .as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMSTYLE", "DDIM"],
    start_dimstyle_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DIMSTYLE ",
    start: start_dimstyle_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DDIM ",
    start: start_dimstyle_args,
});

/// ── TextStyle / Style management ──────────────────────────────
fn start_style_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let (prefix, rest) = if cmd.starts_with("TEXTSTYLE") {
        ("TEXTSTYLE", cmd.trim_start_matches("TEXTSTYLE").trim())
    } else {
        ("STYLE", cmd.trim_start_matches("STYLE").trim())
    };
    let parts: Vec<&str> = rest.splitn(3, ' ').collect();
    let sub = parts.first().map(|s| s.to_uppercase()).unwrap_or_default();
    match sub.as_str() {
        "" | "DIALOG" | "UI" => {
            return Some(Task::done(Message::TextStyle(TextStyleMsg::DialogOpen)));
        }
        "LIST" | "?" => {
            let styles: Vec<String> = app.tabs[i]
                .scene
                .session.document
                .text_styles
                .iter()
                .map(|s| {
                    crate::tf!(
                        "{} (font: {}, w: {:.2}, oblique: {:.1}°)",
                        s.name,
                        s.font_file,
                        s.width_factor,
                        s.oblique_angle.to_degrees()
                    )
                    .into_owned()
                })
                .collect();
            if styles.is_empty() {
                app.command_line
                    .push_output(crate::t!("No text styles defined.").as_ref());
            } else {
                app.command_line.push_output(
                    crate::tf!("Text styles: {}", styles.join(" | ")).as_ref(),
                );
            }
        }
        "SET" | "S" => {
            // STYLE SET <name> — the style new text takes.
            let typed = unquoted(after_option(rest));
            let name = app.tabs[i]
                .scene
                .session.document
                .text_styles
                .get(typed)
                .map(|style| style.name.clone());
            match name {
                Some(name) => {
                    let _ = app.on_ribbon_style_changed(
                        crate::modules::StyleKey::TextStyle,
                        name.clone(),
                    );
                    app.command_line.push_output(
                        crate::tf!("{prefix}: active style set to '{name}'.").as_ref(),
                    );
                }
                None => {
                    let name = typed;
                    app.command_line.push_error(
                        crate::tf!("{prefix}: style '{name}' not found.").as_ref(),
                    );
                }
            }
        }
        "NEW" | "N" => {
            let name = unquoted(after_option(rest)).to_string();
            if name.is_empty() {
                app.command_line
                    .push_error(crate::tf!("Usage: {prefix} NEW <name>").as_ref());
            } else if app.tabs[i].scene.session.document.text_styles.contains(&name) {
                app.command_line.push_error(
                    crate::tf!("{prefix}: style '{name}' already exists.").as_ref(),
                );
            } else if let Err(reason) = validated_symbol_name(&name, "a style name") {
                app.command_line.push_error(&format!("{prefix}: {reason}."));
            } else {
                let undo = app.begin_text_style_undo(
                    i,
                    "STYLE NEW",
                    std::slice::from_ref(&name),
                );
                let mut style = document::tables::TextStyle::new(&name);
                style.handle = app.tabs[i].scene.session.document.allocate_handle();
                let _ = app.tabs[i].scene.session.document.text_styles.add(style);
                app.tabs[i].dirty = true;
                app.commit_text_style_undo(i, undo);
                app.command_line.push_output(
                    crate::tf!("{prefix}: style '{name}' created.").as_ref(),
                );
            }
        }
        "FONT" | "F" => {
            // STYLE FONT <name> <font_file>
            let style_name = parts.get(1).map(|s| s.trim()).unwrap_or("").to_string();
            let font = parts.get(2).map(|s| s.trim()).unwrap_or("").to_string();
            if style_name.is_empty() || font.is_empty() {
                app.command_line.push_error(
                    crate::tf!("Usage: {prefix} FONT <style> <font_file>").as_ref(),
                );
            } else {
                let undo = app.begin_text_style_undo(
                    i,
                    "STYLE FONT",
                    std::slice::from_ref(&style_name),
                );
                if let Some(style) =
                    app.tabs[i].scene.session.document.text_styles.get_mut(&style_name)
                {
                    style.font_file = font.clone();
                    app.tabs[i].dirty = true;
                    app.tabs[i]
                        .scene
                        .invalidate_text_style_dependencies(&style_name);
                    app.commit_text_style_undo(i, undo);
                    app.command_line.push_output(
                        crate::tf!("{prefix}: '{style_name}' font set to '{font}'.")
                            .as_ref(),
                    );
                } else {
                    app.command_line.push_error(
                        crate::tf!("{prefix}: style '{style_name}' not found.")
                            .as_ref(),
                    );
                }
            }
        }
        "WIDTH" | "W" => {
            // STYLE WIDTH <name> <factor>
            let style_name = parts.get(1).map(|s| s.trim()).unwrap_or("").to_string();
            let factor_str = parts.get(2).map(|s| s.trim()).unwrap_or("");
            let factor = crate::entities::entry::parse_entry(
                factor_str,
                crate::entities::entry::EntryKind::Scalar,
            );
            if factor.as_ref().is_ok_and(|factor| !(0.01..=100.0).contains(factor)) {
                app.command_line.push_error(
                    crate::t!("Width factor out of range (0.01 to 100.0).").as_ref(),
                );
            } else if let Ok(factor) = factor {
                let undo = app.begin_text_style_undo(
                    i,
                    "STYLE WIDTH",
                    std::slice::from_ref(&style_name),
                );
                if let Some(style) =
                    app.tabs[i].scene.session.document.text_styles.get_mut(&style_name)
                {
                    style.width_factor = factor;
                    app.tabs[i].dirty = true;
                    app.tabs[i]
                        .scene
                        .invalidate_text_style_dependencies(&style_name);
                    app.commit_text_style_undo(i, undo);
                    app.command_line.push_output(
                        crate::tf!(
                            "{prefix}: '{style_name}' width factor set to {factor:.3}."
                        )
                        .as_ref(),
                    );
                } else {
                    app.command_line.push_error(
                        crate::tf!("{prefix}: style '{style_name}' not found.")
                            .as_ref(),
                    );
                }
            } else {
                app.command_line.push_error(
                    crate::tf!("Usage: {prefix} WIDTH <style> <factor>").as_ref(),
                );
            }
        }
        "OBLIQUE" => {
            // STYLE OBLIQUE <name> <angle_degrees>
            let style_name = parts.get(1).map(|s| s.trim()).unwrap_or("").to_string();
            let angle_str = parts.get(2).map(|s| s.trim()).unwrap_or("");
            // In degrees, as the style keeps it; any angle unit typed.
            let deg = crate::entities::common::parse_typed_angle(angle_str).map(f64::to_degrees);
            if deg.is_some_and(|deg| deg.abs() > 85.0) {
                app.command_line
                    .push_error(crate::t!("Obliquing angle too large.").as_ref());
            } else if let Some(deg) = deg {
                let undo = app.begin_text_style_undo(
                    i,
                    "STYLE OBLIQUE",
                    std::slice::from_ref(&style_name),
                );
                if let Some(style) =
                    app.tabs[i].scene.session.document.text_styles.get_mut(&style_name)
                {
                    style.oblique_angle = deg.to_radians();
                    app.tabs[i].dirty = true;
                    app.tabs[i]
                        .scene
                        .invalidate_text_style_dependencies(&style_name);
                    app.commit_text_style_undo(i, undo);
                    app.command_line.push_output(
                        crate::tf!(
                            "{prefix}: '{style_name}' oblique angle set to {deg:.1}°."
                        )
                        .as_ref(),
                    );
                } else {
                    app.command_line.push_error(
                        crate::tf!("{prefix}: style '{style_name}' not found.")
                            .as_ref(),
                    );
                }
            } else {
                app.command_line.push_error(
                    crate::tf!("Usage: {prefix} OBLIQUE <style> <angle_degrees>")
                        .as_ref(),
                );
            }
        }
        _ => {
            app.command_line.push_error(crate::tf!(
                "Usage: {prefix} LIST | NEW <name> | FONT <style> <file> | WIDTH <style> <factor> | OBLIQUE <style> <angle>"
            ).as_ref());
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["STYLE", "TEXTSTYLE"],
    start_style_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "STYLE ",
    start: start_style_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "TEXTSTYLE ",
    start: start_style_args,
});

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;

    fn run(app: &mut OpenCADStudio, line: &str) {
        let result = app.automation_op(&serde_json::json!({"op": "run", "cmd": line}).to_string());
        assert_eq!(result["status"], "completed", "{line}: {result}");
    }

    fn refused(app: &mut OpenCADStudio, line: &str) {
        let result = app.automation_op(&serde_json::json!({"op": "run", "cmd": line}).to_string());
        assert_eq!(result["ok"], false, "{line}: {result}");
    }

    fn layers(app: &OpenCADStudio) -> Vec<document::tables::Layer> {
        let doc = &app.tabs[app.active_tab].scene.session.document;
        doc.layers.iter().cloned().collect()
    }

    fn entities(app: &OpenCADStudio) -> usize {
        app.tabs[app.active_tab].scene.session.document.entities().count()
    }

    /// Each option of `LAYER` is one undo step: UNDO puts the layer table
    /// back and leaves the step before it (a line) alone, and REDO puts the
    /// change back.
    #[test]
    fn each_layer_option_is_one_undo_step() {
        for (setup, option) in [
            ("", "LAYER NEW Doors"),
            ("-LAYER OFF Walls ", "LAYER ON Walls"),
            ("", "LAYER OFF Walls"),
            ("", "LAYER FREEZE Walls"),
            ("-LAYER FREEZE Walls ", "LAYER THAW Walls"),
            ("", "LAYER LOCK Walls"),
            ("-LAYER LOCK Walls ", "LAYER UNLOCK Walls"),
            ("", "LAYER COLOR 1 Walls"),
        ] {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            run(&mut app, "-LAYER NEW Walls");
            if !setup.is_empty() {
                run(&mut app, setup);
            }
            run(&mut app, "LINE 0,0 10,0 ");
            let before = layers(&app);
            run(&mut app, option);
            let after = layers(&app);
            assert_ne!(after, before, "{option} changed no layer");

            app.undo_active_tab();
            assert_eq!(layers(&app), before, "{option}: UNDO");
            assert_eq!(entities(&app), 1, "{option}: UNDO took back the line");
            app.redo_active_tab();
            assert_eq!(layers(&app), after, "{option}: REDO");
        }
    }

    /// `LAYER SET` moves the layer new objects take, not only the panel's.
    #[test]
    fn layer_set_is_the_layer_new_objects_take() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        run(&mut app, "LAYER NEW My walls");
        run(&mut app, "LAYER SET my walls");
        run(&mut app, "LINE 0,0 10,0 ");
        let doc = &app.tabs[app.active_tab].scene.session.document;
        assert_eq!(doc.header.current_layer_name, "My walls");
        let line = doc.entities().next().expect("the line");
        assert_eq!(line.common().layer, "My walls");
        // The line, then the current layer: one undo step each.
        app.undo_active_tab();
        app.undo_active_tab();
        let tab = &app.tabs[app.active_tab];
        assert_eq!(tab.scene.session.document.header.current_layer_name, "0");
        assert_eq!(tab.active_layer, "0");
    }

    /// An option that names no layer, or that would freeze the current one,
    /// says so and changes nothing.
    #[test]
    fn a_layer_option_that_cannot_be_done_is_an_error() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        run(&mut app, "LAYER NEW Walls");
        let before = layers(&app);
        for line in [
            "LAYER OFF NOPE",
            "LAYER LOCK NOPE",
            "LAYER FREEZE 0",
            "LAYER SET NOPE",
            "LAYER NEW a<b",
            "-LAYER NEW a<b ",
            "LAYER NOPE",
        ] {
            refused(&mut app, line);
            assert_eq!(layers(&app), before, "{line} changed a layer");
        }
        run(&mut app, "LAYER OFF 0 Walls");
        assert!(layers(&app).iter().all(|layer| layer.flags.off));
    }

    /// `STYLE SET` makes the style current for new text, in one undo step.
    #[test]
    fn style_set_is_the_style_new_text_takes() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        run(&mut app, "STYLE NEW Notes");
        run(&mut app, "STYLE SET notes");
        let current = |app: &OpenCADStudio| {
            let header = &app.tabs[app.active_tab].scene.session.document.header;
            (header.current_text_style_name.clone(), header.current_text_style_handle)
        };
        let (name, handle) = current(&app);
        assert_eq!(name, "Notes");
        assert!(!handle.is_null());
        app.undo_active_tab();
        assert_eq!(current(&app).0, "Standard");
    }

    /// Style values a style cannot hold are refused.
    #[test]
    fn a_style_value_out_of_range_is_an_error() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        for line in [
            "STYLE WIDTH Standard -3",
            "STYLE WIDTH Standard 0",
            "STYLE OBLIQUE Standard 89",
            "STYLE NEW a<b",
            "STYLE NOPE",
            "DIMSTYLE SET Standard dimtxt -5",
            "DIMSTYLE SET Standard dimscale -1",
            "DIMSTYLE SET Standard nope 1",
            "DIMSTYLE NEW a<b",
            "DIMSTYLE NOPE",
        ] {
            refused(&mut app, line);
        }
        run(&mut app, "DIMSTYLE SET Standard dimtxt 5");
        let doc = &app.tabs[app.active_tab].scene.session.document;
        assert_eq!(doc.dim_styles.get("Standard").unwrap().dimtxt, 5.0);
        assert_eq!(doc.text_styles.get("Standard").unwrap().width_factor, 1.0);
    }

    /// VIEW and UCS DELETE change the drawing: one undo step each, and the
    /// drawing has something to save.
    #[test]
    fn a_saved_view_and_a_deleted_ucs_are_undo_steps() {
        let saved = |app: &OpenCADStudio| {
            let doc = &app.tabs[app.active_tab].scene.session.document;
            let mut names: Vec<String> = doc.views.iter().map(|view| view.name.clone()).collect();
            names.extend(doc.ucss.iter().map(|ucs| format!("ucs {}", ucs.name)));
            names
        };
        for (setup, line) in [
            ("", "VIEW SAVE Plan"),
            ("", "VIEW WINDOW Detail 0,0 20,10"),
            ("VIEW SAVE Plan", "VIEW DELETE Plan"),
            ("", "UCS SAVE Site"),
            ("UCS SAVE Site", "UCS DELETE Site"),
        ] {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            if !setup.is_empty() {
                run(&mut app, setup);
            }
            run(&mut app, "LINE 0,0 10,0 ");
            let before = saved(&app);
            app.tabs[app.active_tab].dirty = false;
            run(&mut app, line);
            let after = saved(&app);
            assert_ne!(after, before, "{line} changed nothing");
            assert!(app.tabs[app.active_tab].dirty, "{line}: nothing to save");

            app.undo_active_tab();
            assert_eq!(saved(&app), before, "{line}: UNDO");
            assert_eq!(entities(&app), 1, "{line}: UNDO took back the line");
            app.redo_active_tab();
            assert_eq!(saved(&app), after, "{line}: REDO");
        }
    }
}
