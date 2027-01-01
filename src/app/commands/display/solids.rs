//! EXTRUDE, REVOLVE, SWEEP, LOFT, THICKEN and PRESSPULL.

use super::*;

/// ── EXTRUDE ────────────────────────────────────────────────────
pub(super) fn start_extrude(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::insert::solid3d_cmds::ExtrudeCommand;
    // A preselection becomes the complete source set; otherwise
    // the interactive command gathers any number of profiles.
    let selected: Vec<_> = app.tabs[i].scene.selected_entities().into_iter().collect();
    let color = app.tabs[i].scene.layer_color(&app.tabs[i].active_layer);
    let ucs = app.tabs[i].ucs_xform().working_plane();
    if !selected.is_empty() {
        let mut cmd = ExtrudeCommand::new_named(cmd, color);
        cmd.set_working_plane(ucs);
        let anchor = selected
            .iter()
            .find_map(|(_, entity)| crate::entities::curve::entity_curve(entity))
            .map(|curve| glam::DVec3::from_array(curve.plane.origin))
            .unwrap_or(glam::DVec3::ZERO);
        let direction = selected
            .iter()
            .find_map(|(_, entity)| {
                crate::scene::model::sweep_model::extrusion_axis(entity, ucs.z.to_array())
            })
            .map(glam::DVec3::from_array);
        cmd.set_preselection(
            selected
                .iter()
                .map(|(handle, entity)| (*handle, (*entity).clone()))
                .collect(),
            anchor,
            direction,
        );
        app.command_line.push_info(&cmd.wire_density_line(
            crate::entities::solid3d::clamp_header_isolines(
                app.tabs[i].scene.session.document.header.isolines,
            ),
        ));
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        let mut cmd = ExtrudeCommand::new_named(cmd, color);
        cmd.set_working_plane(ucs);
        app.command_line.push_info(&cmd.wire_density_line(
            crate::entities::solid3d::clamp_header_isolines(
                app.tabs[i].scene.session.document.header.isolines,
            ),
        ));
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    }
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_thicken(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::insert::solid3d_cmds::ThickenCommand;
    let selected = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(handle, entity)| (handle, entity.clone()))
        .collect();
    let command = ThickenCommand::new(selected);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_presspull(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::insert::solid3d_cmds::PresspullCommand;
    let color = app.tabs[i].scene.layer_color(&app.tabs[i].active_layer);
    let mut command = PresspullCommand::new(color);
    command.set_isolines(crate::entities::solid3d::clamp_header_isolines(
        app.tabs[i].scene.session.document.header.isolines,
    ));
    command.set_preselection(app.presspull_preselection());
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

/// ── REVOLVE ────────────────────────────────────────────────────
pub(super) fn start_revolve(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::insert::solid3d_cmds::RevolveCommand;
    let selected: Vec<_> = app.tabs[i].scene.selected_entities().into_iter().collect();
    let color = app.tabs[i].scene.layer_color(&app.tabs[i].active_layer);
    let isolines = crate::entities::solid3d::clamp_header_isolines(
        app.tabs[i].scene.session.document.header.isolines,
    );
    let mut cmd = RevolveCommand::new(color, isolines);
    if !selected.is_empty() {
        cmd.set_preselection(
            selected
                .iter()
                .map(|(handle, entity)| (*handle, (*entity).clone()))
                .collect(),
        );
    }
    app.command_line.push_info(&cmd.wire_density_line(
        crate::entities::solid3d::clamp_header_isolines(
            app.tabs[i].scene.session.document.header.isolines,
        ),
    ));
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

/// ── SWEEP ──────────────────────────────────────────────────────
pub(super) fn start_sweep(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::insert::solid3d_cmds::SweepCommand;
    let color = app.tabs[i].scene.layer_color(&app.tabs[i].active_layer);
    let isolines = crate::entities::solid3d::clamp_header_isolines(
        app.tabs[i].scene.session.document.header.isolines,
    );
    let mut cmd = SweepCommand::new(color, isolines);
    cmd.set_parameters(app.tabs[i].scene.named_parameters().clone());
    let selected = app.tabs[i]
        .scene
        .selected_handles_in_order()
        .into_iter()
        .filter_map(|handle| {
            app.tabs[i]
                .scene
                .session
                .document
                .get_entity(handle)
                .cloned()
                .map(|entity| (handle, entity))
        })
        .collect::<Vec<_>>();
    if !selected.is_empty() {
        cmd.set_preselection(selected);
    }
    app.command_line.push_info(&cmd.wire_density_line(
        crate::entities::solid3d::clamp_header_isolines(
            app.tabs[i].scene.session.document.header.isolines,
        ),
    ));
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

/// ── LOFT ───────────────────────────────────────────────────────
pub(super) fn start_loft(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::insert::solid3d_cmds::LoftCommand;
    let color = app.tabs[i].scene.layer_color(&app.tabs[i].active_layer);
    let isolines = crate::entities::solid3d::clamp_header_isolines(
        app.tabs[i].scene.session.document.header.isolines,
    );
    let selected = app.tabs[i]
        .scene
        .selected_handles_in_order()
        .into_iter()
        .filter_map(|handle| {
            app.tabs[i]
                .scene
                .session
                .document
                .get_entity(handle)
                .cloned()
                .map(|entity| (handle, entity))
        })
        .collect();
    let available = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .map(|entity| (entity.common().handle, entity.clone()))
        .collect();
    let cmd = LoftCommand::new(
        color,
        isolines,
        crate::command::ExtrudeMode::Solid,
        selected,
        available,
    );
    app.command_line.push_info(&cmd.wire_density_line(isolines));
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}
