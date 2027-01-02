//! The Style Manager (STYLEMANAGER): the styles of architectural objects by
//! kind on the left, what the picked one holds on the right. Apply writes it;
//! `app::arch_styles` carries the rest out.

use crate::entities::arch::styles::{Form, Kind, Part, KINDS};
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt, on_enter_maybe};
use document::Handle;
use iced::widget::{button, checkbox, column, container, pick_list, row, scrollable, text, text_input, Space};
use iced::{Element, Fill, Theme};

/// A style as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleRow {
    pub style: Handle,
    pub name: String,
    /// How many objects and other styles name it.
    pub uses: usize,
    /// Nothing can name it, so it can go.
    pub free: bool,
}

/// A material a wall layer can have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Material {
    pub handle: Handle,
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub struct State {
    /// The drawing the rows are of.
    pub tab: u64,
    /// The place of the kind among [`KINDS`].
    pub kind: usize,
    pub rows: Vec<StyleRow>,
    pub picked: Option<Handle>,
    /// The name and the values as typed.
    pub name: String,
    pub form: Form,
    pub materials: Vec<Material>,
    /// Why the last press did nothing.
    pub said: Option<String>,
}

#[derive(Debug, Clone)]
pub enum ArchStylesMsg {
    Kind(usize),
    Pick(Handle),
    Name(String),
    Description(String),
    /// The length at this place of the form.
    Length(usize, String),
    FollowsWall(bool),
    PartName(usize, String),
    Priority(usize, String),
    Width(usize, String),
    Offset(usize, String),
    Material(usize, Handle),
    AddPart,
    RemovePart(usize),
    New,
    Delete,
    Purge,
    Apply,
}

impl State {
    /// Takes a change of a field. Returns the messages that are not one.
    pub fn typed(&mut self, msg: ArchStylesMsg) -> Option<ArchStylesMsg> {
        use ArchStylesMsg as M;
        let parts = self.form.parts.as_mut();
        let part = |at: usize| parts.and_then(|parts| parts.get_mut(at));
        match msg {
            M::Name(v) => self.name = v,
            M::Description(v) => self.form.description = v,
            M::Length(at, v) => {
                if let Some(length) = self.form.lengths.get_mut(at) {
                    length.2 = v;
                }
            }
            M::FollowsWall(v) => self.form.follows_wall = Some(v),
            M::PartName(at, v) => part(at)?.name = v,
            M::Priority(at, v) => part(at)?.priority = v,
            M::Width(at, v) => part(at)?.width = v,
            M::Offset(at, v) => part(at)?.offset = v,
            M::Material(at, v) => part(at)?.material = Some(v),
            M::AddPart => {
                let parts = self.form.parts.as_mut()?;
                // Beside the last one, as wide as it.
                let last = parts.last().cloned().unwrap_or_default();
                parts.push(Part { stored: None, ..last });
            }
            M::RemovePart(at) => {
                let parts = self.form.parts.as_mut().filter(|parts| parts.len() > 1 && at < parts.len())?;
                parts.remove(at);
            }
            other => return Some(other),
        }
        self.said = None;
        None
    }
}

fn msg(m: ArchStylesMsg) -> Message {
    Message::ArchStyles(m)
}

fn title(kind: &Kind) -> String {
    t!(kind.title).into_owned()
}

/// Every wall layer field is this wide, as is its heading.
const PART_FIELDS: [(&str, f32); 5] =
    [("Name", 115.0), ("Priority", 48.0), ("Width", 100.0), ("Offset", 105.0), ("Material", 110.0)];

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    use ArchStylesMsg as M;
    let button_of = |label: std::borrow::Cow<'static, str>, on: Option<M>| {
        dialog_button_styled_opt(label, on.map(msg), button::secondary)
    };
    let picked = state.picked.and_then(|style| state.rows.iter().find(|row| row.style == style));
    let places: Vec<usize> = (0..KINDS.len()).collect();
    let kinds = pick_list(Some(state.kind), places, |at: &usize| KINDS.get(*at).map(title).unwrap_or_default())
        .on_select(|at| msg(M::Kind(at)))
        .text_size(12)
        .width(Fill);
    let rows = state.rows.iter().map(|style| {
        let lit = state.picked == Some(style.style);
        let line = row![
            text(style.name.clone()).size(12).width(Fill),
            text(style.uses.to_string()).size(11),
        ]
        .spacing(6)
        .align_y(iced::Center);
        button(line)
            .on_press(msg(M::Pick(style.style)))
            .style(move |theme: &Theme, status| if lit { button::primary(theme, status) } else { button::subtle(theme, status) })
            .padding([4, 8])
            .width(Fill)
            .into()
    });
    let list = container(scrollable(column(rows).spacing(1)).height(Fill)).style(container::bordered_box).padding(2).width(Fill).height(340);
    let left = column![
        kinds,
        list,
        row![
            button_of(t!("New"), Some(M::New)),
            button_of(t!("Delete"), picked.filter(|row| row.free).map(|_| M::Delete)),
            button_of(t!("Purge"), state.rows.iter().any(|row| row.free).then_some(M::Purge)),
        ]
        .spacing(6),
    ]
    .spacing(8)
    .width(225);

    let right = match picked {
        Some(_) => style_fields(state),
        None => column![text(t!("Pick a style on the left, or make a new one.")).size(12).style(muted_style)],
    };
    let mut page = column![row![left, right.width(530)].spacing(20)].spacing(10);
    if let Some(said) = &state.said {
        page = page.push(text(said.clone()).size(11).style(text::danger).width(Fill));
    }
    let apply = on_enter_maybe(picked.map(|_| msg(M::Apply)));
    page.push(
        row![
            Space::new().width(Fill),
            dialog_button(t!("Close"), Message::CloseModal, false),
            dialog_button_styled_opt(t!("Apply"), apply, button::primary),
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .padding(12)
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

/// A field and what it is for.
fn line<'a>(label: String, field: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    row![text(label).size(12).width(115), field.into()].spacing(8).align_y(iced::Center).into()
}

fn input<'a>(value: &str, on: impl Fn(String) -> ArchStylesMsg + 'a) -> text_input::TextInput<'a, Message> {
    text_input("", value).on_input(move |typed| msg(on(typed))).padding([4, 8]).size(12)
}

fn style_fields(state: &State) -> iced::widget::Column<'_, Message> {
    use ArchStylesMsg as M;
    let form = &state.form;
    let mut fields = column![
        line(t!("Name").into_owned(), input(&state.name, M::Name).width(Fill)),
        line(t!("Description").into_owned(), input(&form.description, M::Description).width(Fill)),
    ]
    .spacing(6);
    for (at, (_, label, value)) in form.lengths.iter().enumerate() {
        fields = fields.push(line(t!(*label).into_owned(), input(value, move |typed| M::Length(at, typed)).width(160)));
    }
    if let Some(on) = form.follows_wall {
        let tick = checkbox(on).label(t!("The frame is as deep as the wall").into_owned()).on_toggle(|on| msg(M::FollowsWall(on)));
        fields = fields.push(tick.size(14).text_size(12));
    }
    let Some(parts) = &form.parts else { return fields };
    let heads = PART_FIELDS.iter().map(|(head, width)| text(t!(*head)).size(11).style(muted_style).width(*width).into());
    fields = fields.push(row(heads).spacing(4));
    let mut table = column![].spacing(3);
    for (at, part) in parts.iter().enumerate() {
        table = table.push(part_row(state, at, part, parts.len() > 1));
    }
    fields
        .push(container(scrollable(table)).height((parts.len() as f32 * 30.0).min(210.0)))
        .push(row![dialog_button(t!("Add"), msg(M::AddPart), false)])
        .push(
            text(t!("BW is the width of the wall: BW, BW*0.5 or 0.02+BW*0.5. Offsets count from the middle of the wall to the left of its direction."))
                .size(11)
                .style(muted_style),
        )
}

fn part_row<'a>(state: &'a State, at: usize, part: &'a Part, spare: bool) -> Element<'a, Message> {
    use ArchStylesMsg as M;
    let [name, priority, width, offset, material] = PART_FIELDS.map(|(_, width)| width);
    let chosen = part.material.and_then(|handle| state.materials.iter().find(|material| material.handle == handle)).cloned();
    row![
        input(&part.name, move |v| M::PartName(at, v)).width(name),
        input(&part.priority, move |v| M::Priority(at, v)).width(priority),
        input(&part.width, move |v| M::Width(at, v)).width(width),
        input(&part.offset, move |v| M::Offset(at, v)).width(offset),
        pick_list(chosen, state.materials.clone(), |material: &Material| material.name.clone())
            .on_select(move |material| msg(M::Material(at, material.handle)))
            .text_size(12)
            .width(material),
        button(crate::ui::icons::themed(crate::ui::icons::CLOSE, 9.0)).on_press_maybe(spare.then(|| msg(M::RemovePart(at)))).style(button::subtle).padding([4, 6]),
    ]
    .spacing(4)
    .align_y(iced::Center)
    .into()
}
