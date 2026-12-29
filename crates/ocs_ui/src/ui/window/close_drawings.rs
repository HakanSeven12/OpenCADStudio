//! The list shown when the application quits with drawings open. Every
//! open drawing is one line with its state in colour (saved, pending save,
//! discard, saving, failed); a tick saves it, no tick drops its changes.
//! With two or more drawings to decide on, Select All / Deselect All set every
//! tick; Apply does it and quits; Discard & Quit drops every change whatever is
//! ticked. Built on
//! the look of the Customize User Interface export and import chooser.

use iced::widget::{button, column, container, row, scrollable, text, Space};
use iced::{Alignment, Color, Element, Length};

use crate::ui::message::Message;
use crate::ui::messages::UnsavedDialogMsg;

use super::cui_look::{self as t, Mark};

/// The state colours stay a hint: mostly the muted grey, with a touch of the colour.
fn quiet(c: Color) -> Color {
    let m = t::MUTED();
    let k = 0.3;
    Color {
        r: m.r + (c.r - m.r) * k,
        g: m.g + (c.g - m.g) * k,
        b: m.b + (c.b - m.b) * k,
        a: 1.0,
    }
}

/// A quiet status label: small text, mostly grey with a hint of the state colour.
fn pill<'a>(s: String, c: Color) -> Element<'a, Message> {
    text(s).size(11).color(quiet(c)).into()
}

/// A quiet check box: an outline with a grey tick, not a solid accent square.
fn check<'a>(mark: Mark, press: Option<Message>) -> Element<'a, Message> {
    let (glyph, ink) = match mark {
        Mark::Off => (None, t::MUTED()),
        Mark::On => (Some(t::art::CHECK), t::TEXT()),
        Mark::Some => (Some(t::art::MINUS), t::TEXT()),
        Mark::Locked => (Some(t::art::CHECK), Color { a: 0.4, ..t::MUTED() }),
    };
    let edge = match mark {
        Mark::Off => t::BORDER(),
        Mark::Locked => Color { a: 0.4, ..t::BORDER() },
        _ => t::MUTED(),
    };
    let inner: Element<'a, Message> = match glyph {
        Some(g) => t::ui_icon(g, 12.0, ink),
        None => Space::new().into(),
    };
    button(container(inner).center(Length::Fixed(18.0)))
        .padding(0)
        .width(18)
        .height(18)
        .on_press_maybe(press)
        .style(move |_, _| button::Style {
            background: Some(iced::Background::Color(t::FIELD())),
            border: iced::Border {
                color: edge,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .into()
}

/// Where one drawing stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// No unsaved changes.
    Saved,
    /// Unsaved changes; `save` says what Apply does with them.
    Unsaved { save: bool },
    /// Its save is running now.
    Saving,
    /// The last save did not go through; it still has its changes.
    Failed { save: bool },
}

impl State {
    /// The tick: whether Apply writes this drawing.
    pub fn saves(self) -> bool {
        matches!(self, State::Unsaved { save: true } | State::Failed { save: true })
    }
    /// The drawing still has changes that are not on disk.
    pub fn open(self) -> bool {
        matches!(self, State::Unsaved { .. } | State::Failed { .. })
    }
    fn badge(self) -> (String, Color) {
        match self {
            State::Saved => (crate::t!("Saved").into_owned(), t::OK()),
            State::Unsaved { save: true } => (crate::t!("Save").into_owned(), t::WARN()),
            State::Unsaved { save: false } => (crate::t!("Discard").into_owned(), t::DANGER()),
            State::Saving => (crate::t!("Saving…").into_owned(), t::ACCENT()),
            State::Failed { save: true } => (crate::t!("Save failed").into_owned(), t::DANGER()),
            State::Failed { save: false } => (crate::t!("Discard").into_owned(), t::DANGER()),
        }
    }
}

/// One open drawing.
#[derive(Debug, Clone)]
pub struct Line {
    /// The document id the answers name.
    pub id: u64,
    pub name: String,
    /// The folder, or empty for a drawing never saved (Save asks for a name).
    pub folder: String,
    pub state: State,
}

/// What the line under the list says.
pub fn summary(lines: &[Line]) -> String {
    let save = lines.iter().filter(|l| l.state.saves()).count();
    let drop = lines
        .iter()
        .filter(|l| l.state.open() && !l.state.saves())
        .count();
    let saving = lines.iter().filter(|l| l.state == State::Saving).count();
    let saved = lines.iter().filter(|l| l.state == State::Saved).count();
    let mut parts = Vec::new();
    if saving > 0 {
        parts.push(crate::tf!("{saving} saving"));
    }
    if save > 0 {
        parts.push(crate::tf!("{save} to save"));
    }
    if drop > 0 {
        parts.push(crate::tf!("{drop} to discard"));
    }
    if saved > 0 {
        parts.push(crate::tf!("{saved} saved"));
    }
    parts.join(" · ")
}

/// Primary footer button label based on the current selection and save state,
/// with the key that does the same: S saves every drawing, N drops them all.
pub fn primary_action_label(busy: bool, ticked: usize, open_count: usize) -> String {
    if busy {
        crate::t!("Saving…").into_owned()
    } else if ticked == 0 {
        format!("{} (N)", crate::t!("Discard & Quit"))
    } else if ticked == open_count {
        format!("{} (S)", crate::t!("Save & Quit"))
    } else {
        crate::t!("Save Selected & Quit").into_owned()
    }
}

fn msg(m: UnsavedDialogMsg) -> Message {
    Message::UnsavedDialog(m)
}

fn line_view<'a>(line: &Line, busy: bool) -> Element<'a, Message> {
    let (label, color) = line.state.badge();
    let (mark, press) = match line.state {
        State::Saved | State::Saving => (Mark::Locked, None),
        state => (
            if state.saves() { Mark::On } else { Mark::Off },
            (!busy).then(|| msg(UnsavedDialogMsg::Pick(line.id, !state.saves()))),
        ),
    };
    let folder = if line.folder.is_empty() {
        if line.state == State::Saved {
            String::new()
        } else {
            crate::t!("New drawing — Save will ask for a filename").into_owned()
        }
    } else {
        line.folder.clone()
    };
    // A colour bar at the left edge, so the state reads at a glance.
    let hint = Color { a: 0.4, ..quiet(color) };
    let bar = container(Space::new().width(3).height(28)).style(move |_: &iced::Theme| {
        container::Style {
            background: Some(iced::Background::Color(hint)),
            border: t::border(hint, 1.5),
            ..Default::default()
        }
    });
    let body = row![
        bar,
        check(mark, press.clone()),
        column![
            text(line.name.clone())
                .size(13)
                .wrapping(iced::widget::text::Wrapping::None)
                .ellipsis(iced::widget::text::Ellipsis::End),
            text(folder)
                .size(11)
                .color(t::MUTED())
                .wrapping(iced::widget::text::Wrapping::None)
                .ellipsis(iced::widget::text::Ellipsis::Start),
        ]
        .spacing(2)
        .width(Length::Fill),
        pill(label, color),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    button(body)
        .width(Length::Fill)
        .padding([5, 8])
        .on_press_maybe(press)
        .style(t::plain)
        .into()
}

/// A small button of the list's head; greyed out when it would change nothing.
fn all_button<'a>(label: String, press: Option<Message>) -> Element<'a, Message> {
    button(text(label).size(11))
        .padding([3, 10])
        .on_press_maybe(press)
        .style(t::secondary_style)
        .into()
}

/// The window. `busy`: Apply is running, so the choices are locked.
pub fn view<'a>(
    lines: &[Line],
    busy: bool,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    // Measuring pass: the preferred size (600 px wide, up to eight lines). Fill pass: the card
    // takes the window it got (a tiled or resized window), the list takes the height left over
    // and scrolls, so the buttons always stay inside.
    let fill = sizing.width == Length::Fill;
    let open: Vec<&Line> = lines.iter().filter(|l| l.state.open()).collect();
    let ticked = open.iter().filter(|l| l.state.saves()).count();
    let lead = if busy {
        crate::t!("Saving the selected drawings…").to_string()
    } else if open.len() == 1 {
        crate::t!("1 drawing has unsaved changes.").to_string()
    } else {
        crate::tf!("{} drawings have unsaved changes.", open.len()).to_string()
    };
    let mut header = row![text(crate::t!("Drawings")).size(14)]
        .spacing(6)
        .align_y(Alignment::Center);
    // One drawing has its own tick; only a longer list needs a way to set them all.
    if open.len() > 1 {
        header = header
            .push(Space::new().width(6))
            .push(all_button(
                crate::t!("Select All").into_owned(),
                (!busy && ticked < open.len()).then(|| msg(UnsavedDialogMsg::SaveAll)),
            ))
            .push(all_button(
                crate::t!("Deselect All").into_owned(),
                (!busy && ticked > 0).then(|| msg(UnsavedDialogMsg::DiscardAll)),
            ));
    }
    let header = container(
        header.push(Space::new().width(Length::Fill)).push(
            text(crate::t!("Action to take"))
                .size(12)
                .color(t::MUTED()),
        ),
    )
    .padding([0, 8])
    .center_y(Length::Fixed(32.0));
    let mut list = column![header].spacing(2);
    for line in lines {
        list = list.push(line_view(line, busy));
    }
    let body = column![
        row![
            t::ui_icon(t::art::FILE, 20.0, t::MUTED()),
            text(crate::t!("Close OpenCADStudio")).size(18).width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        text(lead).size(13).color(t::MUTED()),
        container(
            scrollable(container(list).padding(iced::Padding {
                right: 12.0,
                ..Default::default()
            }))
            .direction(iced::widget::scrollable::Direction::Vertical(t::thin_bar()))
            .style(t::scroll_style)
        )
        .padding(8)
        // Header plus one 44 px line per drawing, up to eight lines; more scroll.
        .height(if fill {
            Length::Fill
        } else {
            Length::Fixed(52.0 + 44.0 * lines.len().clamp(1, 8) as f32)
        })
        .style(t::well_style),
        // On a line of its own: beside the buttons of a longer language, or in
        // a narrow window, it was squeezed into a column of single words.
        text(summary(lines)).size(12).color(t::MUTED()),
        container(
            row![
                t::secondary_button(
                    format!("{} (C)", crate::t!("Cancel")),
                    (!busy).then(|| msg(UnsavedDialogMsg::Cancel))
                ),
                // With nothing ticked the button beside it does the same.
                (ticked > 0 && !busy).then(|| t::secondary_button(
                    format!("{} (N)", crate::t!("Discard & Quit")),
                    Some(msg(UnsavedDialogMsg::Discard))
                )),
                t::primary_button(
                    primary_action_label(busy, ticked, open.len()),
                    crate::ui::style::form::on_enter_maybe(
                        (!busy).then(|| msg(UnsavedDialogMsg::Apply))
                    )
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .wrap()
            .align_x(Alignment::End)
        )
        .align_right(Length::Fill),
    ]
    .spacing(14)
    .height(if fill { Length::Fill } else { Length::Shrink });
    let card: Element<'a, Message> = container(body)
        .padding(22)
        .width(if fill { Length::Fill } else { Length::Fixed(600.0) })
        .height(if fill { Length::Fill } else { Length::Shrink })
        .into();
    container(card)
        .style(t::window)
        .width(sizing.width)
        .height(sizing.height)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: u64, state: State) -> Line {
        Line {
            id,
            name: format!("D{id}.dwg"),
            folder: String::new(),
            state,
        }
    }

    #[test]
    fn the_summary_counts_each_state() {
        let lines = [
            line(1, State::Saved),
            line(2, State::Unsaved { save: true }),
            line(3, State::Unsaved { save: false }),
            line(4, State::Failed { save: true }),
            line(5, State::Saving),
        ];
        assert_eq!(summary(&lines), "1 saving · 2 to save · 1 to discard · 1 saved");

        let only_unsaved = [
            line(1, State::Unsaved { save: true }),
            line(2, State::Unsaved { save: false }),
        ];
        assert_eq!(summary(&only_unsaved), "1 to save · 1 to discard");
    }

    #[test]
    fn badges_and_primary_action_labels_match_selection() {
        assert_eq!(State::Unsaved { save: true }.badge().0, "Save");
        assert_eq!(State::Unsaved { save: false }.badge().0, "Discard");
        assert_eq!(State::Saving.badge().0, "Saving…");
        assert_eq!(State::Saved.badge().0, "Saved");
        assert_eq!(State::Failed { save: true }.badge().0, "Save failed");
        assert_eq!(State::Failed { save: false }.badge().0, "Discard");

        assert_eq!(primary_action_label(false, 2, 2), "Save & Quit (S)");
        assert_eq!(primary_action_label(false, 1, 2), "Save Selected & Quit");
        assert_eq!(primary_action_label(false, 0, 2), "Discard & Quit (N)");
        assert_eq!(primary_action_label(true, 1, 2), "Saving…");
    }

    /// The window as the app hosts it (measure, then fill) at a tiled, a normal and a large size:
    /// the card follows the window. OCS_QUIT_LIST_SHOTS=<folder> writes the pictures.
    #[test]
    fn the_window_follows_its_size() {
        let mut lines: Vec<Line> = (1..=12)
            .map(|i| Line {
                id: i,
                name: format!("Drawing with a fairly long name {i}.dwg"),
                folder: format!("/home/user/projects/site {i}/drawings"),
                state: match i % 4 {
                    0 => State::Saved,
                    1 => State::Unsaved { save: true },
                    2 => State::Unsaved { save: false },
                    _ => State::Failed { save: true },
                },
            })
            .collect();
        let folder = std::env::var_os("OCS_QUIT_LIST_SHOTS").map(std::path::PathBuf::from);
        for (count, (w, h)) in [(12, (420.0, 380.0)), (12, (1400.0, 1000.0)), (12, (900.0, 1300.0)), (3, (640.0, 420.0)), (1, (640.0, 330.0))] {
            lines.truncate(count);
            let shown = lines.clone();
            let window = iced::widget::container(crate::ui::modal::intrinsic(
                view(&shown, false, crate::ui::modal::ModalSizing::INTRINSIC),
                view(&shown, false, crate::ui::modal::ModalSizing::FILL),
                iced::Size::new(640.0, 720.0),
                iced::Vector::ZERO,
            ))
            .center(Length::Fill);
            let mut ui = iced_test::simulator::Simulator::with_size(iced::Settings::default(), (w, h), window);
            let shot = ui.snapshot(&iced::Theme::Dark).expect("drawn");
            if let Some(folder) = &folder {
                let path = folder.join(format!("quit-list-{w}x{h}.png"));
                let _ = std::fs::remove_file(&path);
                shot.matches_image(&path).expect("write snapshot");
            }
        }
    }

    /// What a click on `label` sends, or `None` when it is absent or greyed out.
    fn click(lines: &[Line], label: &str) -> Option<Message> {
        let window = view(lines, false, crate::ui::modal::ModalSizing::FILL);
        let mut ui = iced_test::simulator::Simulator::with_size(iced::Settings::default(), (640.0, 420.0), window);
        ui.click(label).ok()?;
        ui.into_messages().next()
    }

    #[test]
    fn select_all_and_deselect_all_come_with_a_second_drawing() {
        let one = [line(1, State::Unsaved { save: true }), line(2, State::Saved)];
        assert!(click(&one, "Select All").is_none());
        assert!(click(&one, "Deselect All").is_none());

        let mixed = [line(1, State::Unsaved { save: true }), line(2, State::Unsaved { save: false })];
        assert!(matches!(click(&mixed, "Select All"), Some(Message::UnsavedDialog(UnsavedDialogMsg::SaveAll))));
        assert!(matches!(click(&mixed, "Deselect All"), Some(Message::UnsavedDialog(UnsavedDialogMsg::DiscardAll))));

        // Nothing left to tick: greyed out.
        let ticked = [line(1, State::Unsaved { save: true }), line(2, State::Unsaved { save: true })];
        assert!(click(&ticked, "Select All").is_none());
        assert!(click(&ticked, "Deselect All").is_some());
    }

    #[test]
    fn one_click_discards_every_drawing() {
        for save in [true, false] {
            let lines = [line(1, State::Unsaved { save }), line(2, State::Unsaved { save })];
            let shown = view(&lines, false, crate::ui::modal::ModalSizing::INTRINSIC);
            let mut ui = iced_test::simulator(shown);
            ui.click("Discard & Quit (N)").expect("the button shows");
            let sent: Vec<_> = ui.into_messages().collect();
            let discards = matches!(sent[..], [Message::UnsavedDialog(UnsavedDialogMsg::Discard)]);
            assert_eq!(discards, save, "{sent:?}");
        }
    }

    #[test]
    fn only_drawings_with_changes_take_a_tick() {
        assert!(!State::Saved.open());
        assert!(!State::Saving.open());
        assert!(State::Unsaved { save: false }.open());
        assert!(State::Failed { save: true }.saves());
        assert!(!State::Unsaved { save: false }.saves());
    }
}
