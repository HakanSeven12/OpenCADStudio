//! Annotation Object Scale window — the annotation scales the selected
//! annotative objects carry a representation for.
//!
//! The list shows every scale of the selected objects, or only the scales
//! they all share. Add opens the drawing's other scales to pick from; Delete
//! takes the selected scale off the objects. Nothing changes the drawing until
//! OK, which applies the edits as one undo step; Cancel drops them.

use crate::ui::message::Message;
use crate::t;
use crate::ui::style::style_manager::{hdivider, muted_text_style, tb_button, tb_button_maybe};
use document::types::Handle;
use iced::widget::{column, container, mouse_area, radio, row, scrollable, text, Space};
use iced::{Background, Border, Element, Length, Theme};

/// The dialog's staged state: nothing reaches the drawing before OK.
#[derive(Debug, Clone, Default)]
pub struct State {
    /// List only the scales every edited object has.
    pub common_only: bool,
    /// The scales picked in the list (Ctrl adds, Shift extends).
    pub selected: Vec<String>,
    /// The scale a Shift click extends the selection from.
    pub anchor: Option<String>,
    /// The drawing's scale list order: the list shows the scales in it.
    pub order: Vec<String>,
    /// Each edited object's scale names, as edited so far.
    pub staged: Vec<(Handle, Vec<String>)>,
    /// The Add list while it is open: the scales ticked in it.
    pub adding: Option<Vec<String>>,
    /// The scale the arrow keys move from: the last one clicked or reached
    /// by a key. Shift+click and Shift+arrow move it, not the anchor.
    pub cursor: Option<String>,
    /// Where the list is scrolled, as it last reported it.
    pub list_view: Option<crate::ui::list_keys::ListView>,
}

impl State {
    /// The scales the list shows, in the drawing's scale list order.
    pub fn listed(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for (_, scales) in &self.staged {
            for name in scales {
                if !names.iter().any(|known| known.eq_ignore_ascii_case(name)) {
                    names.push(name.clone());
                }
            }
        }
        if self.common_only {
            names.retain(|name| {
                self.staged
                    .iter()
                    .all(|(_, scales)| scales.iter().any(|scale| scale.eq_ignore_ascii_case(name)))
            });
        }
        // A scale missing from the list order keeps its place after the rest.
        let rank = |name: &String| {
            self.order
                .iter()
                .position(|known| known.eq_ignore_ascii_case(name))
                .unwrap_or(usize::MAX)
        };
        names.sort_by_key(rank);
        names
    }

    /// The selected scales the list shows.
    pub fn selected_listed(&self) -> Vec<String> {
        self.listed()
            .into_iter()
            .filter(|name| self.selected.iter().any(|s| s.eq_ignore_ascii_case(name)))
            .collect()
    }

    /// Delete is offered while some, but not every, listed scale is selected
    /// (measured: picking the whole list greys it, even when a pick leaves
    /// one object without a scale).
    pub fn can_delete(&self) -> bool {
        let picked = self.selected_listed().len();
        picked > 0 && picked < self.listed().len()
    }

    /// Takes the picked scales off every object; an object they would leave
    /// without a scale keeps its last one in the list order (measured: the
    /// later list entry stays whichever was added first).
    pub fn delete_picked(&mut self) {
        let picked = self.selected_listed();
        let order = self.order.clone();
        for (_, scales) in &mut self.staged {
            let mut kept: Vec<String> = scales
                .iter()
                .filter(|s| !picked.iter().any(|p| p.eq_ignore_ascii_case(s)))
                .cloned()
                .collect();
            if kept.is_empty() {
                let last = scales.iter().max_by_key(|s| {
                    order
                        .iter()
                        .position(|o| o.eq_ignore_ascii_case(s))
                        .unwrap_or(usize::MAX)
                });
                kept.extend(last.cloned());
            }
            *scales = kept;
        }
        self.selected.clear();
    }

    /// A click on `name`: Ctrl toggles it, Shift selects the run from the
    /// last clicked scale, a plain click selects it alone.
    pub fn click(&mut self, name: String, ctrl: bool, shift: bool) {
        self.cursor = Some(name.clone());
        let listed = self.listed();
        let at = |n: &str| listed.iter().position(|l| l.eq_ignore_ascii_case(n));
        if shift {
            if let (Some(from), Some(to)) = (self.anchor.as_deref().and_then(at), at(&name)) {
                let (a, b) = if from <= to { (from, to) } else { (to, from) };
                self.selected = listed[a..=b].to_vec();
                return;
            }
        }
        if ctrl {
            if let Some(pos) = self.selected.iter().position(|s| s.eq_ignore_ascii_case(&name)) {
                self.selected.remove(pos);
            } else {
                self.selected.push(name.clone());
            }
        } else {
            self.selected = vec![name.clone()];
        }
        self.anchor = Some(name);
    }

    /// Up or Down in the list: the scale above or below the cursor, alone,
    /// as a plain click; with Shift, the run from the anchor to it, as a
    /// Shift click. It stops at the ends, and does nothing while the Add
    /// list is open. Gives the reached row and the row count, for the
    /// scroll.
    pub fn arrow(
        &mut self,
        direction: crate::ui::messages::ArrowKey,
        shift: bool,
    ) -> Option<(usize, usize)> {
        if self.adding.is_some() {
            return None;
        }
        let listed = self.listed();
        let at = |n: &str| listed.iter().position(|l| l.eq_ignore_ascii_case(n));
        let from = self
            .cursor
            .as_deref()
            .or(self.anchor.as_deref())
            .and_then(at);
        let to = crate::ui::list_keys::step(from, listed.len(), 1, direction)?;
        let name = listed[to].clone();
        self.cursor = Some(name.clone());
        if let Some(anchor) = self.anchor.as_deref().and_then(at).filter(|_| shift) {
            let (a, b) = if anchor <= to {
                (anchor, to)
            } else {
                (to, anchor)
            };
            self.selected = listed[a..=b].to_vec();
        } else {
            self.selected = vec![name.clone()];
            self.anchor = Some(name);
        }
        Some((to, listed.len()))
    }
}

/// The scale list, scrolled to follow its arrow keys.
pub fn scale_list_id() -> iced::widget::Id {
    iced::widget::Id::new("anno-object-scale-list")
}

/// `scales` is every drawing scale with its paper and drawing units; `label`
/// names the edited objects.
pub fn view_window(
    state: &State,
    label: &str,
    scales: &[(String, f64, f64)],
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'static, Message> {
    if let Some(ticked) = &state.adding {
        return add_view(state, ticked, scales, sizing);
    }
    let listed = state.listed();
    let picked = state.selected_listed();
    let rows: Vec<Element<'static, Message>> = listed
        .iter()
        .map(|name| {
            let is_sel = picked.iter().any(|s| s.eq_ignore_ascii_case(name));
            list_row(name.clone(), is_sel, Message::AnnoObject(AnnoObjectMsg::ScaleSelect(name.clone())))
        })
        .collect();
    // The units line describes the selected scale, else the first listed;
    // several selected scales vary.
    let units = if picked.len() > 1 {
        t!("Varies: multiple scales selected.").into_owned()
    } else {
        picked
            .first()
            .or_else(|| listed.first())
            .and_then(|name| {
                scales
                    .iter()
                    .find(|(scale, _, _)| scale.eq_ignore_ascii_case(name))
                    .map(|(_, paper, drawing)| units_line(*paper, *drawing))
            })
            .unwrap_or_default()
    };

    let buttons = column![
        tb_button(t!("Add..."), Message::AnnoObject(AnnoObjectMsg::ScaleAdd), false),
        tb_button_maybe(
            t!("Delete"),
            state.can_delete().then_some(Message::AnnoObject(AnnoObjectMsg::ScaleDelete)),
            false
        ),
    ]
    .spacing(6)
    .width(Length::Fixed(96.0));

    let common = state.common_only;
    let mode = column![
        radio(
            t!("List all scales of the selected objects").into_owned(),
            false,
            Some(common),
            |v0| Message::AnnoObject(AnnoObjectMsg::ScaleCommon(v0)),
        )
        .size(14)
        .text_size(11),
        radio(
            t!("List only the scales all selected objects share").into_owned(),
            true,
            Some(common),
            |v0| Message::AnnoObject(AnnoObjectMsg::ScaleCommon(v0)),
        )
        .size(14)
        .text_size(11),
    ]
    .spacing(6);

    let body = column![
        row![
            text(t!("Object: %{object_label}", object_label = label)).size(11),
            Space::new().width(Length::Fill),
        ],
        row![list_box(rows, sizing, true), buttons].spacing(10),
        text(units).size(11).style(muted_text_style),
        mode,
    ]
    .spacing(10)
    .padding(14);

    frame(
        body.into(),
        row![
            Space::new().width(Length::Fill),
            tb_button(t!("Cancel"), Message::CloseModal, false),
            tb_button(t!("OK"), Message::AnnoObject(AnnoObjectMsg::ScaleOk), true),
        ]
        .spacing(6)
        .into(),
        sizing,
    )
}

/// The Add list: the drawing's scales the objects do not all have yet.
fn add_view(
    state: &State,
    ticked: &[String],
    scales: &[(String, f64, f64)],
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'static, Message> {
    // The drawing's scales not in the list as it shows now.
    let listed = state.listed();
    let rows: Vec<Element<'static, Message>> = scales
        .iter()
        .filter(|(name, _, _)| !listed.iter().any(|have| have.eq_ignore_ascii_case(name)))
        .map(|(name, paper, drawing)| {
            let on = ticked.iter().any(|t| t.eq_ignore_ascii_case(name));
            let line = row![
                crate::ui::icons::themed_check_cell(on),
                text(name.clone()).size(11).width(Length::Fill),
                text(ratio_label(*paper, *drawing))
                    .size(10)
                    .style(muted_text_style)
                    .width(Length::Shrink),
            ]
            .spacing(6)
            .align_y(iced::Center);
            mouse_area(container(line).padding([4, 8]).width(Length::Fill))
                .on_press(Message::AnnoObject(AnnoObjectMsg::ScaleAddToggle(name.clone())))
                .into()
        })
        .collect();
    let body = column![
        text(t!("Scales to add to the objects"))
            .size(11)
            .style(muted_text_style),
        list_box(rows, sizing, false),
    ]
    .spacing(8)
    .padding(14);
    frame(
        body.into(),
        row![
            Space::new().width(Length::Fill),
            tb_button(t!("Back"), Message::AnnoObject(AnnoObjectMsg::ScaleAddCancel), false),
            tb_button_maybe(
                t!("Add"),
                (!ticked.is_empty()).then_some(Message::AnnoObject(AnnoObjectMsg::ScaleAddOk)),
                true
            ),
        ]
        .spacing(6)
        .into(),
        sizing,
    )
}

fn list_row(name: String, selected: bool, on_press: Message) -> Element<'static, Message> {
    let cell = container(text(name).size(11))
        .padding([4, 8])
        .width(Length::Fill)
        .style(move |theme: &Theme| {
            let pair = theme.palette().primary.strong;
            container::Style {
                background: selected.then_some(Background::Color(pair.color)),
                text_color: selected.then_some(pair.text),
                ..Default::default()
            }
        });
    mouse_area(cell).on_press(on_press).into()
}

/// `follows_keys`: the scale list, which reports its scroll for the arrow
/// keys; the Add list does not take them.
fn list_box(
    rows: Vec<Element<'static, Message>>,
    _sizing: crate::ui::modal::ModalSizing,
    follows_keys: bool,
) -> Element<'static, Message> {
    let mut list = scrollable(column(rows).spacing(1))
        .spacing(4)
        .height(Length::Fill);
    if follows_keys {
        list = list.id(scale_list_id()).on_scroll(|viewport| {
            Message::AnnoObject(AnnoObjectMsg::ListScrolled(
                crate::ui::list_keys::ListView::from_viewport(viewport),
            ))
        });
    }
    container(list)
        .style(|theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.background.weak.color)),
                border: Border {
                    color: palette.background.neutral.color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            }
        })
        .width(Length::Fill)
        .height(Length::Fixed(190.0))
        .padding(2)
        .into()
}

fn frame(
    body: Element<'static, Message>,
    footer: Element<'static, Message>,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'static, Message> {
    container(column![
        container(body).height(Length::Fill),
        hdivider(sizing.width),
        container(footer).padding([8, 14]),
    ])
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(theme.palette().background.base.color)),
        ..Default::default()
    })
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

/// `1 paper unit = 2 drawing units`, singular for one.
pub fn units_line(paper: f64, drawing: f64) -> String {
    let side =
        |value: f64, one: std::borrow::Cow<'static, str>, many: std::borrow::Cow<'static, str>| {
            let number = number(value);
            let word = if (value - 1.0).abs() < 1e-12 {
                one
            } else {
                many
            };
            format!("{number} {word}")
        };
    format!(
        "{} = {}",
        side(paper, t!("paper unit"), t!("paper units")),
        side(drawing, t!("drawing unit"), t!("drawing units"))
    )
}

fn ratio_label(paper: f64, drawing: f64) -> String {
    format!("{}:{}", number(paper), number(drawing))
}

fn number(value: f64) -> String {
    let text = format!("{value:.6}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-0" {
        "0".to_string()
    } else {
        text.to_string()
    }
}

/// The object's annotation scales list: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum AnnoObjectMsg {
    /// Open the Annotation Object Scale dialog for the current single selection.
    ScaleOpen,
    /// Toggle whether the dialog's object has a representation for this scale.
    ScaleToggle(String),
    /// Annotation Object Scale window: list only the shared scales.
    ScaleCommon(bool),
    /// Annotation Object Scale window: pick a scale in the list.
    ScaleSelect(String),
    /// Annotation Object Scale window: the scale list was scrolled.
    ListScrolled(crate::ui::list_keys::ListView),
    /// Annotation Object Scale window: open the list of scales to add.
    ScaleAdd,
    /// Annotation Object Scale window: tick a scale to add.
    ScaleAddToggle(String),
    /// Annotation Object Scale window: add the ticked scales to the list.
    ScaleAddOk,
    /// Annotation Object Scale window: leave the Add list unchanged.
    ScaleAddCancel,
    /// Annotation Object Scale window: take the selected scale off the list.
    ScaleDelete,
    /// Annotation Object Scale window: apply the staged edits.
    ScaleOk,
}

impl State {
    /// Applies a message that only edits the window's list. Hands back the
    /// messages that need the drawing or the keyboard, for the application.
    pub fn edit(&mut self, msg: AnnoObjectMsg) -> Option<AnnoObjectMsg> {
        match msg {
            AnnoObjectMsg::ScaleCommon(common) => {
                self.common_only = common;
                // The shared list opens on its first scale when none of the
                // selected ones is in it.
                if common && self.selected_listed().is_empty() {
                    self.selected = self.listed().into_iter().take(1).collect();
                }
            }
            AnnoObjectMsg::ListScrolled(view) => self.list_view = Some(view),
            AnnoObjectMsg::ScaleAdd => self.adding = Some(Vec::new()),
            AnnoObjectMsg::ScaleAddToggle(name) => {
                if let Some(ticked) = self.adding.as_mut() {
                    if let Some(at) = ticked.iter().position(|t| t.eq_ignore_ascii_case(&name)) {
                        ticked.remove(at);
                    } else {
                        ticked.push(name);
                    }
                }
            }
            AnnoObjectMsg::ScaleAddCancel => self.adding = None,
            AnnoObjectMsg::ScaleDelete => {
                if self.can_delete() {
                    self.delete_picked();
                }
            }
            other => return Some(other),
        }
        None
    }
}
