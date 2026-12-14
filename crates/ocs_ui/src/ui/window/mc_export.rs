//! The MCEXPORT dialog: the surface, the layers whose lines are written,
//! the DXF "with string names" and its name tag, the triangles in the DXF, and the LandXML file (the DXF goes
//! beside it). OK runs the command line it makes
//! (`crate::modules::civil::mc_export`).

use crate::modules::civil::mc_export::{command_line, Archives, Layers, Request};
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt};
use iced::widget::{button, checkbox, column, pick_list, row, scrollable, text, text_input, Space};
use iced::{Element, Fill};

#[derive(Clone, Debug, Default)]
pub struct State {
    pub surfaces: Vec<String>,
    /// None: no surface (lines only).
    pub surface: Option<String>,
    /// The layers holding lines, each with whether its lines are written.
    pub layers: Vec<(String, bool)>,
    pub names: bool,
    pub tag: String,
    pub faces: bool,
    /// The 12da archives beside the LandXML file.
    pub archives: Archives,
    pub file: String,
}

/// What the dialog's fields send.
#[derive(Debug, Clone)]
pub enum McExportMsg {
    Surface(String),
    Layer(usize, bool),
    AllLayers(bool),
    Names(bool),
    Tag(String),
    Faces(bool),
    Archives(String),
    File(String),
    Ok,
}

/// The 12da choices as the dialog lists them.
fn archive_choices() -> Vec<(Archives, String)> {
    vec![
        (Archives::Off, t!("No 12da").into_owned()),
        (Archives::Separate, t!("Lines and surface in separate files").into_owned()),
        (Archives::One, t!("Lines and surface in one file").into_owned()),
    ]
}

fn no_surface() -> String {
    t!("(none)").into_owned()
}

impl State {
    /// Applies a field's change.
    pub fn update(&mut self, msg: McExportMsg) {
        match msg {
            McExportMsg::Surface(s) => self.surface = (s != no_surface()).then_some(s),
            McExportMsg::Layer(k, on) => {
                if let Some(l) = self.layers.get_mut(k) {
                    l.1 = on;
                }
            }
            McExportMsg::AllLayers(on) => self.layers.iter_mut().for_each(|l| l.1 = on),
            McExportMsg::Names(on) => self.names = on,
            McExportMsg::Tag(v) => self.tag = v,
            McExportMsg::Faces(on) => self.faces = on,
            McExportMsg::Archives(choice) => {
                if let Some(a) = archive_choices().into_iter().find(|c| c.1 == choice).map(|c| c.0) {
                    self.archives = a;
                }
            }
            McExportMsg::File(v) => self.file = v,
            McExportMsg::Ok => {}
        }
    }

    /// The command line OK runs; none while a field is not valid or there
    /// is nothing to write.
    pub fn command(&self) -> Option<String> {
        let file = self.file.trim();
        if file.is_empty() || (self.names && self.tag.trim().is_empty()) {
            return None;
        }
        let chosen: Vec<String> = self.layers.iter().filter(|l| l.1).map(|l| l.0.clone()).collect();
        if self.surface.is_none() && chosen.is_empty() {
            return None;
        }
        let layers = match chosen.len() {
            0 => Layers::None,
            n if n == self.layers.len() => Layers::All,
            _ => Layers::Only(chosen),
        };
        Some(command_line(&Request {
            surfaces: Some(self.surface.iter().cloned().collect()),
            layers: Some(layers),
            names: Some(self.names),
            tag: Some(self.tag.trim().to_string()).filter(|t| !t.is_empty()),
            faces: Some(self.faces),
            archives: Some(self.archives),
            file: Some(file.to_string()),
        }))
    }
}

fn msg(m: McExportMsg) -> Message {
    Message::McExport(m)
}

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    let label = |s: &'static str| text(t!(s)).size(12).width(150);
    let tick = |on: bool, s: &'static str, to: fn(bool) -> McExportMsg| {
        checkbox(on).label(t!(s).into_owned()).on_toggle(move |v| msg(to(v))).size(14).text_size(12)
    };
    let mut surfaces = vec![no_surface()];
    surfaces.extend(state.surfaces.iter().cloned());
    let all_on = state.layers.iter().all(|l| l.1);
    let mut layers = column![tick(all_on, "All layers", McExportMsg::AllLayers)].spacing(4);
    for (k, (name, on)) in state.layers.iter().enumerate() {
        layers = layers.push(checkbox(*on).label(name.clone()).on_toggle(move |v| msg(McExportMsg::Layer(k, v))).size(14).text_size(12));
    }

    column![
        row![
            label("Surface"),
            pick_list(Some(state.surface.clone().unwrap_or_else(no_surface)), surfaces, |s: &String| s.clone())
                .on_select(|s| msg(McExportMsg::Surface(s)))
                .text_size(12)
                .width(Fill),
        ]
        .spacing(8)
        .align_y(iced::Center),
        text(t!("Lines (feature lines and 3D polylines) on these layers:")).size(12),
        scrollable(layers).height(Fill),
        tick(state.names, "DXF with string names", McExportMsg::Names),
        row![
            label("Name tag"),
            text_input("", &state.tag).on_input(|v| msg(McExportMsg::Tag(v))).padding([5, 8]).size(13).width(Fill),
        ]
        .spacing(8)
        .align_y(iced::Center),
        text(t!("The name your field controllers read line names under.")).size(11),
        tick(state.faces, "Surface triangles in the DXF", McExportMsg::Faces),
        row![
            label("12da files"),
            pick_list(
                archive_choices().into_iter().find(|c| c.0 == state.archives).map(|c| c.1),
                archive_choices().into_iter().map(|c| c.1).collect::<Vec<_>>(),
                |s: &String| s.clone()
            )
            .on_select(|s| msg(McExportMsg::Archives(s)))
            .text_size(12)
            .width(Fill),
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![
            label("LandXML file (.xml)"),
            text_input("", &state.file).on_input(|v| msg(McExportMsg::File(v))).padding([5, 8]).size(13).width(Fill),
        ]
        .spacing(8)
        .align_y(iced::Center),
        text(t!("The DXF and 12da files are saved beside the LandXML file.")).size(11),
        row![
            Space::new().width(Fill),
            dialog_button(t!("Cancel"), Message::CloseModal, false),
            dialog_button_styled_opt(t!("OK"), state.command().is_some().then_some(msg(McExportMsg::Ok)), button::primary),
        ]
        .spacing(8)
        .align_y(iced::Center),
    ]
    .spacing(10)
    .padding(12)
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        State {
            surfaces: vec!["FSL".into()],
            surface: Some("FSL".into()),
            layers: vec![("DRAINAGE".into(), true), ("KERB".into(), true)],
            faces: true,
            file: r"C:\a\b.xml".into(),
            ..State::default()
        }
    }

    #[test]
    fn ok_makes_the_command_line() {
        let mut s = state();
        assert_eq!(
            s.command().as_deref(),
            Some(r#"MCEXPORT SURFACE "FSL" LAYERS ALL NAMES OFF FACES ON 12DA OFF FILE "C:\a\b.xml""#)
        );
        s.update(McExportMsg::Archives(archive_choices()[2].1.clone()));
        assert!(s.command().unwrap().contains("12DA ONE"));
        s.update(McExportMsg::Archives(archive_choices()[0].1.clone()));
        s.update(McExportMsg::Layer(0, false));
        s.update(McExportMsg::Surface(no_surface()));
        s.update(McExportMsg::Names(true));
        assert_eq!(s.command(), None, "string names need the name tag");
        s.update(McExportMsg::Tag("LineName".into()));
        assert_eq!(
            s.command().as_deref(),
            Some(r#"MCEXPORT SURFACE NONE LAYERS "KERB" NAMES ON TAG "LineName" FACES ON 12DA OFF FILE "C:\a\b.xml""#)
        );
        s.update(McExportMsg::AllLayers(false));
        assert_eq!(s.command(), None, "nothing to write");
    }
}
