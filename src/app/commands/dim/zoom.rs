//! ZOOM and its options.

use super::*;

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
