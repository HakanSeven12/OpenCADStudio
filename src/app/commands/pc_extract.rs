//! PCEXTRACTEDGE, PCEXTRACTCORNER, PCEXTRACTCENTERLINE and
//! (-)PCEXTRACTSECTION: the commands get the drawing's shown cloud points
//! and its section objects when they start.

use super::*;
use crate::ui::window::pdf_dialogs::PdfDialogMsg;
use document::entities::ExtendedEntityData;
use glam::DVec3;

use crate::modules::insert::pc_extract::{
    CenterlineCommand, Clouds, PlanesCommand, Section, SectionCommand,
};

fn dvec(v: document::types::Vector3) -> DVec3 {
    DVec3::new(v.x, v.y, v.z)
}

impl OpenCADStudio {
    /// The points each point cloud shows in the current view (the renderer's
    /// placed set).
    fn extraction_clouds(&self, i: usize) -> Clouds {
        let concealed = self.tabs[i].scene.hidden_clouds();
        self.shown_points(i, |handle| !concealed.contains(&handle))
    }

    /// The points the drawing shows of the clouds `wanted`.
    pub(super) fn shown_points(&self, i: usize, wanted: impl Fn(document::Handle) -> bool) -> Clouds {
        let document = &self.tabs[i].scene.session.document;
        let mut clouds = Vec::new();
        for entity in document.entities() {
            let document::EntityType::Extended(extended) = entity else {
                continue;
            };
            let ExtendedEntityData::PointCloudEx(data) = &extended.data else {
                continue;
            };
            let common = entity.common();
            if !wanted(common.handle) {
                continue;
            }
            // The colour the renderer places with, so its cached points are reused.
            let color = if matches!(common.color, document::types::Color::ByLayer) {
                document
                    .layers
                    .get(&common.layer)
                    .map(|layer| layer.color)
                    .unwrap_or(common.color)
            } else {
                common.color
            };
            let color = color.rgb().map_or([255; 3], |(r, g, b)| [r, g, b]);
            if let Some(placed) = crate::scene::model::point_cloud::placed(
                document,
                data,
                color,
                None,
                &crate::scene::model::point_cloud::hidden(data),
                None,
            ) {
                clouds.push((common.handle, placed));
            }
        }
        Clouds(clouds)
    }

    fn extraction_sections(&self, i: usize) -> Vec<Section> {
        self.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| {
                let document::EntityType::Extended(extended) = entity else {
                    return None;
                };
                let ExtendedEntityData::SectionObject(data) = &extended.data else {
                    return None;
                };
                let (first, last) = (dvec(*data.vertices.first()?), dvec(*data.vertices.last()?));
                let tangent = (last - first).normalize_or(DVec3::X);
                let vertical = dvec(data.vertical_direction).normalize_or(DVec3::Z);
                let viewing = vertical.cross(tangent).normalize_or(-DVec3::Z)
                    * if data.flags & 4 != 0 { 1.0 } else { -1.0 };
                Some(Section {
                    origin: first,
                    viewing,
                    tangent,
                    live: data.flags & 1 != 0,
                })
            })
            .collect()
    }

    /// Starts the extraction `command` makes for the drawing's clouds.
    fn start_pc_extract(
        &mut self,
        cmd: &str,
        i: usize,
        command: impl FnOnce(&Self, Clouds) -> Box<dyn CadCommand>,
    ) -> Option<Task<Message>> {
        let clouds = self.extraction_clouds(i);
        if clouds.0.is_empty() {
            self.command_line.push_error(
                crate::t!("There is no point cloud with points in this drawing.").as_ref(),
            );
            return Some(self.finish_dispatch(cmd));
        }
        let command = command(self, clouds);
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(command);
        Some(self.finish_dispatch(cmd))
    }
}

impl OpenCADStudio {
    /// PCEXTRACTSECTION's settings dialog, filled from the session settings.
    fn open_pc_section_dialog(&mut self, i: usize) {
        use crate::modules::insert::pc_extract::{has_job, settings};
        use crate::ui::window::pdf_dialogs::{LineColor, PcSectionState};
        if !has_job() {
            return;
        }
        let s = settings();
        let current = crate::t!("Use Current").into_owned();
        let mut layers = vec![current.clone()];
        let mut names: Vec<String> = self.tabs[i]
            .scene
            .session.document
            .layers
            .iter()
            .map(|l| l.name.clone())
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        layers.extend(names);
        let short = |v: f64| {
            let t = format!("{v:.4}");
            t.trim_end_matches('0').trim_end_matches('.').to_string()
        };
        self.dialogs.pc_section = Some(PcSectionState {
            perimeter: s.perimeter,
            max_points: s.max_points.to_string(),
            layers,
            layer: s.layer.clone().unwrap_or(current),
            color: LineColor(s.color),
            polylines: s.polylines,
            width: short(s.width),
            min_length: short(s.min_length),
            connect: short(s.connect),
            angle: short(s.angle),
            preview: s.preview,
        });
        self.active_modal = Some(crate::app::ModalKind::PcSection);
    }

    pub(in crate::app) fn update_pc_section(&mut self, message: PdfDialogMsg) -> Task<Message> {
        use crate::command::CadCommand;
        use crate::modules::insert::pc_extract::{
            set_settings, settings, SectionCommand, SectionDistanceCommand,
        };
        let i = self.active_tab;
        let Some(state) = self.dialogs.pc_section.as_mut() else {
            return Task::none();
        };
        match message {
            PdfDialogMsg::SecPerimeter(on) => state.perimeter = on,
            PdfDialogMsg::SecMaxPoints(v) => state.max_points = v,
            PdfDialogMsg::SecLayer(v) => state.layer = v,
            PdfDialogMsg::SecColor(c) => state.color = c,
            PdfDialogMsg::SecPolylines(on) => state.polylines = on,
            PdfDialogMsg::SecWidth(v) => state.width = v,
            PdfDialogMsg::SecMinLength(v) => state.min_length = v,
            PdfDialogMsg::SecConnect(v) => state.connect = v,
            PdfDialogMsg::SecAngle(v) => state.angle = v,
            PdfDialogMsg::SecPreview(on) => state.preview = on,
            // Measure on screen, then back to the dialog (the extraction waits).
            PdfDialogMsg::SecPick(connect) => {
                self.dialogs.pc_section = None;
                self.active_modal = None;
                let command = SectionDistanceCommand::new(connect);
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
            }
            PdfDialogMsg::SecCreate => {
                // Lengths, in the drawing's unit.
                let number = |t: &str| crate::entities::common::parse_typed_length(t);
                let (min_length, connect, width) = (
                    number(&state.min_length),
                    number(&state.connect),
                    number(&state.width),
                );
                let (Some(min_length), Some(connect)) = (
                    min_length.filter(|v| *v > 0.0),
                    connect.filter(|v| *v > 0.0),
                ) else {
                    self.command_line
                        .push_rejection(crate::t!("Requires a positive number.").as_ref());
                    return Task::none();
                };
                let Some(angle) = crate::entities::entry::parse_entry(
                    &state.angle,
                    crate::entities::entry::EntryKind::Count,
                )
                .ok()
                .map(|v| v as i64)
                .filter(|v| (0..=10).contains(v)) else {
                    self.command_line
                        .push_error("Colinear angle tolerance only accepts integer from 0 to 10.");
                    return Task::none();
                };
                let Some(max_points) = state
                    .max_points
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .filter(|v| *v > 0)
                else {
                    self.command_line
                        .push_rejection(crate::t!("Requires a positive integer.").as_ref());
                    return Task::none();
                };
                let current = crate::t!("Use Current").into_owned();
                let mut s = settings();
                s.perimeter = state.perimeter;
                s.max_points = max_points;
                s.layer = (state.layer != current).then(|| state.layer.clone());
                s.color = state.color.0;
                s.polylines = state.polylines;
                s.width = width.filter(|v| *v >= 0.0).unwrap_or(0.0);
                s.min_length = min_length;
                s.connect = connect;
                s.angle = angle as f64;
                s.preview = state.preview;
                set_settings(s);
                self.dialogs.pc_section = None;
                self.active_modal = None;
                let Some(mut command) = SectionCommand::resume() else {
                    return Task::none();
                };
                let result = command.run();
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
                return self.apply_cmd_result(result);
            }
            _ => {}
        }
        Task::none()
    }
}

inventory::submit!(AppCommandStart::new(&["PCEXTRACTEDGE"], |app, cmd, i| {
    app.start_pc_extract(cmd, i, |_, clouds| Box::new(PlanesCommand::new(false, clouds)))
}));
inventory::submit!(AppCommandStart::new(&["PCEXTRACTCORNER"], |app, cmd, i| {
    app.start_pc_extract(cmd, i, |_, clouds| Box::new(PlanesCommand::new(true, clouds)))
}));
inventory::submit!(AppCommandStart::new(&["PCEXTRACTCENTERLINE"], |app, cmd, i| {
    app.start_pc_extract(cmd, i, |_, clouds| Box::new(CenterlineCommand::new(clouds)))
}));

/// PCEXTRACTSECTION with its dialog, -PCEXTRACTSECTION at the prompt.
fn start_pc_section(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let dialog = command_text == "PCEXTRACTSECTION";
    app.start_pc_extract(command_text, i, |app, clouds| {
        Box::new(SectionCommand::new(dialog, clouds, app.extraction_sections(i)))
    })
}

inventory::submit!(AppCommandStart::new(
    &["PCEXTRACTSECTION", "-PCEXTRACTSECTION"],
    start_pc_section
));
inventory::submit!(super::AppCommandMatch {
    matches: |cmd| cmd == "_PCSECTIONDLG",
    start: |app, cmd, i| {
        app.open_pc_section_dialog(i);
        Some(app.finish_dispatch(cmd))
    },
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracting_without_a_point_cloud_says_so() {
        for cmd in [
            "PCEXTRACTEDGE",
            "PCEXTRACTCORNER",
            "PCEXTRACTCENTERLINE",
            "PCEXTRACTSECTION",
            "-PCEXTRACTSECTION",
        ] {
            let mut app = OpenCADStudio::new_for_test();
            let _ = app.automation_op(r#"{"op":"new"}"#);
            let _ = app.update(Message::Command(cmd.to_string()));
            let i = app.active_tab;
            assert!(app.tabs[i].active_cmd.is_none(), "{cmd} waits for a pick");
            let said = app.command_line.history_plain_text().contains("no point cloud");
            assert!(said, "{cmd} says nothing");
        }
    }
}
