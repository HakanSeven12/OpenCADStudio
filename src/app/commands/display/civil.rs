//! The civil commands for survey points and surfaces, and the picks they wait for.

use super::*;

/// Import from File reads the station/offset file first.
pub(super) fn start_createpointimportfromfile(
    _app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(Task::perform(
        async {
            let handle = crate::sys::file_dialog()
                .set_title(crate::t!("Import Alignment Station and Offset File").as_ref())
                .add_filter(
                    crate::t!("Text/Template/Extract File (*.txt)").as_ref(),
                    &["txt"],
                )
                .pick_file()
                .await?;
            Some(String::from_utf8_lossy(&handle.read().await).into_owned())
        },
        |v0| Message::FileImport(FileImportMsg::AlignmentPointFilePicked(v0)),
    ))
}

/// The CREATEPOINT… commands that ask for the points one by one.
pub(super) fn create_points_by(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
    mode: PointManualMode,
) -> Option<Task<Message>> {
    let c = crate::modules::civil::point_manual::CreatePointManualCommand::with_mode(mode);
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_open_command(
    app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(app.toggle_points_pallet())
}

pub(super) fn start_crop_area_picked(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    app.crop_area_picked(&cmd[crate::modules::civil::surface_pick::CROP_AREA_PICKED.len()..]);
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_corridor_picked(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    if let Ok(h) = u64::from_str_radix(
        cmd[crate::modules::civil::point_pick::CORRIDOR_PICKED.len()..].trim(),
        16,
    ) {
        app.open_corridor_points(document::Handle::new(h));
    }
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_corridor_range_picked(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    app.corridor_range_picked(
        &cmd[crate::modules::civil::point_pick::CORRIDOR_RANGE_PICKED.len()..],
    );
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_window_picked(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    app.point_blocks_window(&cmd[crate::modules::civil::point_pick::WINDOW_PICKED.len()..]);
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_legacy_gathered(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.legacy_points_gathered();
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_gathered(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let points: Vec<(document::Handle, glam::DVec3)> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .filter_map(|(h, e)| match e {
            document::EntityType::Point(p) => Some((
                h,
                glam::DVec3::new(p.location.x, p.location.y, p.location.z),
            )),
            _ => None,
        })
        .collect();
    app.tabs[i].scene.session.deselect_all();
    app.refresh_properties();
    app.refresh_selected_grips();
    // Enter on nothing ends the command.
    if !points.is_empty() {
        let c = crate::modules::civil::point_convert::DescribePointsCommand::new(points);
        app.command_line.push_info(&c.prompt());
        app.tabs[i].active_cmd = Some(Box::new(c));
    }
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_pick_include(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.point_group_picked(false);
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_pick_exclude(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.point_group_picked(true);
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_point_object(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let kind = crate::modules::civil::point_object::Kind::of(cmd)?;
    let c = crate::modules::civil::point_object::ObjectPointCommand::new(kind).with_precisions(&app.tabs[i].scene.session.document);
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_point_slope(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let kind = crate::modules::civil::point_slope::Kind::of(cmd)?;
    let c = crate::modules::civil::point_slope::SlopePointCommand::new(
        kind,
        &app.tabs[i].scene.session.document,
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_point_surface(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let kind = crate::modules::civil::point_surface::Kind::of(cmd)?;
    let c = crate::modules::civil::point_surface::SurfacePointCommand::new(
        kind,
        &app.tabs[i].scene.session.document,
    );
    if let Some(line) = c.intro() {
        app.command_line.push_output(&line);
    }
    if c.ends_at_once() {
        return Some(Task::none());
    }
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_water_drop(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let c = crate::modules::civil::water_drop::WaterDropCommand::new(&app.tabs[i].scene.session.document);
    if !c.has_surfaces() {
        app.command_line.push_error(&crate::tr!("water-drop", "no-surfaces"));
        return Some(Task::none());
    }
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_point_alignment(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let kind = crate::modules::civil::point_alignment::Kind::of(cmd)?;
    let c = crate::modules::civil::point_alignment::AlignmentPointCommand::new(kind);
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_point_interp(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let kind = crate::modules::civil::point_interp::Kind::of(cmd)?;
    let c = crate::modules::civil::point_interp::InterpolatePointCommand::new(
        kind,
        &app.tabs[i].scene.session.document,
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_point_intersect(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let kind = crate::modules::civil::point_intersect::Kind::of(cmd)?;
    let c = crate::modules::civil::point_intersect::IntersectionPointCommand::new(kind).with_precisions(&app.tabs[i].scene.session.document);
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_pending_points(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    app.command_line
        .push_info(crate::tf!("{cmd}: not yet implemented.").as_ref());
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_recap(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.command_line
        .push_info(crate::tf!("{cmd}: not yet implemented.").as_ref());
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_ulayers(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.open_underlay_layers_dialog(i);
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_createpointgroup(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.open_point_group_window(None);
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_createpointsfromcorridor(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.start_corridor_points();
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_createsurface(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.open_create_surface(crate::ui::window::surface_dialogs::Purpose::Create);
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_createdetachedgradingsurf(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.start_detached_grading_surface();
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_corridorextractsurfaces(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.start_corridor_extract();
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_createcropsurface(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.start_crop_surface();
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_createsurfacefrompointcloud(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.start_cloud_surface();
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_cloud_area_picked(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.cloud_area_picked(
        &command_text[crate::modules::civil::cloud_pick::CLOUD_AREA_PICKED.len()..],
    );
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_createsurfacegridfromdem(
    app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(app.start_dem_surface())
}

pub(super) fn start_createblocksfrompoints(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.open_point_blocks();
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_replacelegacypointblocks(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.start_legacy_points();
    Some(app.finish_dispatch(command_text))
}

/// Needs the drawing's coordinate system (refused without one).
pub(super) fn start_createptgeodeticdir(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    match crate::io::crs::document_crs(&app.tabs[i].scene.session.document) {
    Ok(Some(crs)) if !crs.is_geographic() => {
        use crate::modules::civil::point_geodetic::{Formats, GeodeticDirectCommand, LocalGrid};
        // A transformation the drawing settings switch off leaves
        // the drawing coordinates as grid coordinates.
        let document = &app.tabs[i].scene.session.document;
        let applied = document::classes::aec::civil::transformation_applied(document) != Some(false);
        let transform = crate::io::crs::model_space_geo_data(document).filter(|_| applied).and_then(LocalGrid::of);
        let c = GeodeticDirectCommand::new(crs, transform, Formats::of(document));
        app.command_line.push_info(&c.prompt());
        app.tabs[i].active_cmd = Some(Box::new(c));
    }
    _ => app.command_line.push_error(&crate::t!("Coordinate transformations must be enabled for this command.")),
};
    Some(app.finish_dispatch(command_text))
}
