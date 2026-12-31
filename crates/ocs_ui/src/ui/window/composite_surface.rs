//! The CREATECOMPOSITESURFACE palette (#4772): the composite's name,
//! description, layer and colour, its method, and its source surfaces in
//! paste order (a later one wins where it has triangles). Apply runs the
//! command line it makes (`crate::modules::civil::composite`) and stays
//! open on the composite, so a later Apply makes it again; Close leaves.

use crate::modules::civil::composite::{command_line, Request, METHODS};
use crate::t;
use crate::ui::message::Message;
use crate::ui::messages::ArrowKey;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button, dialog_button_styled_opt};
use iced::widget::{button, column, pick_list, row, scrollable, text, text_input, Space};
use iced::{Element, Fill};

/// A composite already in the drawing, as the palette shows it to edit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Existing {
    pub name: String,
    pub description: String,
    pub layer: String,
    /// ACI colour; none for ByLayer.
    pub color: Option<u8>,
    /// One of [`METHODS`].
    pub method: String,
    pub sources: Vec<String>,
    /// The sources switched off (in the Surface Explorer).
    pub off: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    /// Every surface in the drawing, by name.
    pub surfaces: Vec<String>,
    pub layers: Vec<String>,
    /// The composites already in the drawing.
    pub composites: Vec<Existing>,
    /// The composite being edited; none for a new one.
    pub editing: Option<String>,
    pub name: String,
    pub description: String,
    pub layer: String,
    /// "ByLayer" or an ACI number.
    pub color: String,
    /// One of [`METHODS`].
    pub method: String,
    /// The surface the drop-down shows, for Add and Replace.
    pub pick: Option<String>,
    /// The sources in paste order.
    pub sources: Vec<String>,
    /// The sources switched off, which the palette keeps off.
    pub off: Vec<String>,
    /// The selected row of the source list.
    pub selected: Option<usize>,
    /// The name a new composite starts with.
    pub new_name: String,
}

/// What the palette's fields send.
#[derive(Debug, Clone)]
pub enum CompositeSurfaceMsg {
    /// Edit an existing composite, or start a new one.
    Composite(String),
    Name(String),
    Description(String),
    Layer(String),
    Color(String),
    Method(String),
    Pick(String),
    Add,
    Remove,
    Replace,
    Up,
    Down,
    Select(usize),
    Apply,
}

fn new_composite() -> String {
    t!("(new composite)").into_owned()
}

fn bylayer() -> String {
    "ByLayer".to_string()
}

/// The method as the palette names it.
pub fn method_label(method: &str) -> String {
    match method {
        "LOWEST" => t!("Lowest").into_owned(),
        "HIGHEST" => t!("Highest").into_owned(),
        _ => t!("Paste in order").into_owned(),
    }
}

fn method_of(label: &str) -> String {
    METHODS
        .iter()
        .find(|m| method_label(m) == label)
        .copied()
        .unwrap_or("PASTE")
        .to_string()
}

fn color_text(color: Option<u8>) -> String {
    color.map_or_else(bylayer, |c| c.to_string())
}

impl State {
    /// A palette for a new composite named `name` on `layer`.
    pub fn new(
        surfaces: Vec<String>,
        layers: Vec<String>,
        composites: Vec<Existing>,
        name: String,
        layer: String,
    ) -> State {
        State {
            pick: surfaces.first().cloned(),
            surfaces,
            layers,
            composites,
            name: name.clone(),
            new_name: name,
            layer,
            color: bylayer(),
            method: "PASTE".into(),
            ..State::default()
        }
    }

    /// Shows the composite `existing` to edit.
    pub fn edit(&mut self, existing: &Existing) {
        self.editing = Some(existing.name.clone());
        self.name = existing.name.clone();
        self.description = existing.description.clone();
        self.layer = existing.layer.clone();
        self.color = color_text(existing.color);
        self.method = existing.method.clone();
        self.sources = existing.sources.clone();
        self.off = existing.off.clone();
        self.selected = None;
    }

    /// Applies a field's change.
    pub fn update(&mut self, msg: CompositeSurfaceMsg) {
        use CompositeSurfaceMsg as M;
        match msg {
            M::Composite(name) => match self.composites.iter().find(|c| c.name == name).cloned() {
                Some(existing) => self.edit(&existing),
                None => {
                    self.editing = None;
                    self.name = self.new_name.clone();
                    self.description.clear();
                    self.sources.clear();
                    self.off.clear();
                    self.selected = None;
                }
            },
            M::Name(v) => self.name = v,
            M::Description(v) => self.description = v,
            M::Layer(v) => self.layer = v,
            M::Color(v) => self.color = v,
            M::Method(label) => self.method = method_of(&label),
            M::Pick(s) => self.pick = Some(s),
            M::Add => {
                if let Some(pick) = self.pick.clone().filter(|p| !self.sources.contains(p)) {
                    self.sources.push(pick);
                    self.selected = Some(self.sources.len() - 1);
                }
            }
            M::Remove => {
                if let Some(k) = self.selected.filter(|k| *k < self.sources.len()) {
                    let gone = self.sources.remove(k);
                    self.off.retain(|o| *o != gone);
                    self.selected =
                        (!self.sources.is_empty()).then(|| k.min(self.sources.len() - 1));
                }
            }
            M::Replace => {
                if let (Some(k), Some(pick)) = (
                    self.selected.filter(|k| *k < self.sources.len()),
                    self.pick.clone(),
                ) {
                    if !self
                        .sources
                        .iter()
                        .enumerate()
                        .any(|(j, s)| j != k && *s == pick)
                    {
                        let old = std::mem::replace(&mut self.sources[k], pick);
                        self.off.retain(|o| *o != old);
                    }
                }
            }
            M::Up => self.move_selected(ArrowKey::Up),
            M::Down => self.move_selected(ArrowKey::Down),
            M::Select(k) => self.selected = (k < self.sources.len()).then_some(k),
            M::Apply => {}
        }
    }

    /// Moves the selected source one place up or down the list.
    pub fn move_selected(&mut self, direction: ArrowKey) {
        let Some(k) = self.selected else { return };
        let to = match direction {
            ArrowKey::Up if k > 0 => k - 1,
            ArrowKey::Down if k + 1 < self.sources.len() => k + 1,
            _ => return,
        };
        self.sources.swap(k, to);
        self.selected = Some(to);
    }

    /// Up or Down in the source list (Ctrl moves the selected source).
    pub fn arrow(&mut self, direction: ArrowKey, ctrl: bool) {
        if ctrl {
            self.move_selected(direction);
        } else if let Some(to) =
            crate::ui::list_keys::step(self.selected, self.sources.len(), 1, direction)
        {
            self.selected = Some(to);
        }
    }

    /// The colour as the command line takes it; `Err` when it is no colour.
    fn color_value(&self) -> Result<Option<u8>, ()> {
        let c = self.color.trim();
        if c.is_empty() || c.eq_ignore_ascii_case("bylayer") {
            return Ok(None);
        }
        c.parse::<u8>().ok().filter(|c| *c >= 1).map(Some).ok_or(())
    }

    /// The command line Apply runs; none while a field is not valid.
    pub fn command(&self) -> Option<String> {
        if self.sources.is_empty() || self.name.trim().is_empty() || self.layer.trim().is_empty() {
            return None;
        }
        let color = self.color_value().ok()?;
        Some(command_line(&Request {
            edit: self.editing.clone(),
            name: self.editing.is_none().then(|| self.name.trim().to_string()),
            description: self.editing.is_none().then(|| self.description.clone()),
            layer: Some(self.layer.clone()),
            color,
            method: Some(self.method.clone()),
            sources: self.sources.clone(),
            off: self.off.clone(),
        }))
    }
}

fn msg(m: CompositeSurfaceMsg) -> Message {
    Message::CompositeSurface(m)
}

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    use CompositeSurfaceMsg as M;
    // While the window is measured a field has a width of its own: one that
    // fills would take the whole screen.
    let measured = |width: f32| match sizing.width {
        Fill => Fill,
        _ => iced::Length::Fixed(width),
    };
    let wide = measured(320.0);
    let label = |s: &'static str| text(t!(s)).size(12).width(110);
    let editing = state.editing.is_some();
    let field = |placeholder: &'static str,
                 value: &str,
                 on: fn(String) -> CompositeSurfaceMsg,
                 enabled: bool| {
        let input = text_input(placeholder, value)
            .padding([5, 8])
            .size(13)
            .width(wide);
        if enabled {
            input.on_input(move |v| msg(on(v)))
        } else {
            input
        }
    };
    let mut composites = vec![new_composite()];
    composites.extend(state.composites.iter().map(|c| c.name.clone()));
    let methods: Vec<String> = METHODS.iter().map(|m| method_label(m)).collect();
    let small = small_button;
    let chosen = state.selected.filter(|k| *k < state.sources.len());
    let list = source_list(state, chosen, measured(438.0));
    let order_note = if state.method == "PASTE" {
        t!("A surface lower in the list is pasted later and wins where it has triangles.")
    } else {
        t!("At every point the lowest (highest) surface wins, whatever the order.")
    };
    column![
        row![
            label("Composite"),
            pick_list(
                Some(state.editing.clone().unwrap_or_else(new_composite)),
                composites,
                |s: &String| s.clone()
            )
            .on_select(|s| msg(M::Composite(s)))
            .text_size(12)
            .width(wide),
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![
            label("Name"),
            field("New Composite Surface", &state.name, M::Name, !editing)
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![
            label("Description"),
            field("", &state.description, M::Description, !editing)
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![
            label("Layer"),
            pick_list(
                Some(state.layer.clone()),
                state.layers.clone(),
                |s: &String| s.clone()
            )
            .on_select(|s| msg(M::Layer(s)))
            .text_size(12)
            .width(wide),
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![
            label("Colour"),
            field("ByLayer", &state.color, M::Color, true)
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![
            label("Method"),
            pick_list(Some(method_label(&state.method)), methods, |s: &String| s
                .clone())
            .on_select(|s| msg(M::Method(s)))
            .text_size(12)
            .width(wide),
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![
            label("Surface"),
            pick_list(state.pick.clone(), state.surfaces.clone(), |s: &String| s
                .clone())
            .on_select(|s| msg(M::Pick(s)))
            .placeholder(t!("Select a surface").into_owned())
            .text_size(12)
            .width(wide),
            small(
                t!("Add"),
                state
                    .pick
                    .as_ref()
                    .filter(|p| !state.sources.contains(p))
                    .map(|_| M::Add)
            ),
        ]
        .spacing(8)
        .align_y(iced::Center),
        text(t!("Source surfaces")).size(12),
        scrollable(list).height(160),
        row![
            small(t!("Remove"), chosen.map(|_| M::Remove)),
            small(
                t!("Replace"),
                chosen.and(state.pick.as_ref()).map(|_| M::Replace)
            ),
            small(t!("Move Up"), chosen.filter(|k| *k > 0).map(|_| M::Up)),
            small(
                t!("Move Down"),
                chosen
                    .filter(|k| k + 1 < state.sources.len())
                    .map(|_| M::Down)
            ),
        ]
        .spacing(6),
        text(order_note).size(11).style(muted_style),
        row![
            Space::new().width(measured(0.0)),
            dialog_button(t!("Close"), Message::CloseModal, false),
            dialog_button_styled_opt(
                t!("Apply"),
                crate::ui::style::form::on_enter_maybe(
                    state.command().is_some().then_some(msg(M::Apply))
                ),
                button::primary
            ),
        ]
        .spacing(8)
        .align_y(iced::Center),
    ]
    .spacing(8)
    .padding(12)
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

/// A small button; off while it has no message.
fn small_button<'a>(
    caption: std::borrow::Cow<'static, str>,
    on: Option<CompositeSurfaceMsg>,
) -> Element<'a, Message> {
    button(text(caption).size(11))
        .on_press_maybe(on.map(msg))
        .style(button_style(false))
        .padding([4, 10])
        .into()
}

/// The surfaces the composite is built from, in order; a click picks one.
fn source_list(
    state: &State,
    chosen: Option<usize>,
    row_width: iced::Length,
) -> Element<'_, Message> {
    let mut list = column![].spacing(1);
    for (k, name) in state.sources.iter().enumerate() {
        list = list.push(
            button(row![
                text(format!("{}.", k + 1)).size(12).width(26),
                text(if state.off.contains(name) {
                    crate::tf!("{} (off)", name).into_owned()
                } else {
                    name.clone()
                })
                .size(12)
            ])
            .on_press(msg(CompositeSurfaceMsg::Select(k)))
            .style(button_style(chosen == Some(k)))
            .padding([4, 8])
            .width(row_width),
        );
    }
    list.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> State {
        State::new(
            vec!["Ground".into(), "Design".into(), "Pickup".into()],
            vec!["0".into(), "C-SURF".into()],
            Vec::new(),
            "New Composite Surface".into(),
            "0".into(),
        )
    }

    /// On a wide screen the window asks for the width of its fields, not for
    /// the whole screen.
    #[test]
    fn the_window_is_not_as_wide_as_the_screen() {
        use crate::ui::modal::ModalSizing;
        use iced_test::simulator::Simulator;
        let mut s = palette();
        s.sources = vec!["Ground".into(), "Design".into()];
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            (1900.0, 900.0),
            view_window(&s, ModalSizing::INTRINSIC),
        );
        for caption in ["Apply", "Add"] {
            let found = ui.find(t!(caption).as_ref()).unwrap().bounds();
            assert!(found.x + found.width < 640.0, "{caption}: {found:?}");
        }
    }

    /// A source switched off in the Explorer stays off when the palette
    /// applies; removed, it is gone from both lists.
    #[test]
    fn a_source_switched_off_stays_off() {
        let mut s = palette();
        s.edit(&Existing {
            name: "Top".into(),
            layer: "0".into(),
            method: "PASTE".into(),
            sources: vec!["Ground".into(), "Design".into()],
            off: vec!["Design".into()],
            ..Existing::default()
        });
        assert_eq!(
            s.command().unwrap(),
            r#"CREATECOMPOSITESURFACE EDIT "Top" LAYER "0" METHOD PASTE SOURCE "Ground" OFF "Design""#
        );
        s.update(CompositeSurfaceMsg::Select(1));
        s.update(CompositeSurfaceMsg::Remove);
        assert!(s.off.is_empty());
    }

    #[test]
    fn add_reorder_replace_and_remove() {
        let mut s = palette();
        assert_eq!(s.command(), None, "no sources yet");
        for pick in ["Ground", "Design", "Pickup"] {
            s.update(CompositeSurfaceMsg::Pick(pick.into()));
            s.update(CompositeSurfaceMsg::Add);
        }
        s.update(CompositeSurfaceMsg::Add);
        assert_eq!(
            s.sources,
            ["Ground", "Design", "Pickup"],
            "a surface is listed once"
        );
        assert_eq!(s.selected, Some(2));
        s.update(CompositeSurfaceMsg::Up);
        assert_eq!(s.sources, ["Ground", "Pickup", "Design"]);
        s.arrow(ArrowKey::Up, true);
        assert_eq!(s.sources, ["Pickup", "Ground", "Design"]);
        s.arrow(ArrowKey::Up, true);
        assert_eq!(s.selected, Some(0), "it stops at the top");
        s.arrow(ArrowKey::Down, false);
        assert_eq!(
            (s.selected, s.sources.len()),
            (Some(1), 3),
            "a plain arrow only moves the selection"
        );
        s.update(CompositeSurfaceMsg::Pick("Design".into()));
        s.update(CompositeSurfaceMsg::Replace);
        assert_eq!(s.sources, ["Pickup", "Ground", "Design"], "no source twice");
        s.update(CompositeSurfaceMsg::Remove);
        assert_eq!(
            (s.sources.clone(), s.selected),
            (vec!["Pickup".to_string(), "Design".to_string()], Some(1))
        );
        s.update(CompositeSurfaceMsg::Method(method_label("LOWEST")));
        s.update(CompositeSurfaceMsg::Description("Bottom of dig".into()));
        s.update(CompositeSurfaceMsg::Color("3".into()));
        assert_eq!(
            s.command().as_deref(),
            Some(
                r#"CREATECOMPOSITESURFACE NAME "New Composite Surface" DESCRIPTION "Bottom of dig" LAYER "0" COLOR 3 METHOD LOWEST SOURCE "Pickup" SOURCE "Design""#
            )
        );
        s.update(CompositeSurfaceMsg::Color("red".into()));
        assert_eq!(s.command(), None, "not a colour");
    }

    #[test]
    fn an_existing_composite_is_edited_by_name() {
        let existing = Existing {
            name: "SURVEY".into(),
            description: "d".into(),
            layer: "C-SURF".into(),
            color: None,
            method: "PASTE".into(),
            sources: vec!["Ground".into(), "Pickup".into()],
            off: Vec::new(),
        };
        let mut s = palette();
        s.composites.push(existing);
        s.update(CompositeSurfaceMsg::Composite("SURVEY".into()));
        assert_eq!(
            s.command().as_deref(),
            Some(
                r#"CREATECOMPOSITESURFACE EDIT "SURVEY" LAYER "C-SURF" METHOD PASTE SOURCE "Ground" SOURCE "Pickup""#
            )
        );
        s.update(CompositeSurfaceMsg::Composite(new_composite()));
        assert_eq!(
            (s.editing.clone(), s.name.clone(), s.sources.len()),
            (None, "New Composite Surface".to_string(), 0)
        );
    }
}
