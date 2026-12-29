//! The minimized ribbon: the minimize button after the tabs, the row of
//! panel titles or panel buttons that replaces the tool area, and the popups
//! that open from a tab or a panel title.

use std::time::Duration;

use iced::time::Instant;
use iced::widget::{button, column, container, mouse_area, opaque, row, text, tooltip, Space};
use iced::{Background, Element, Fill, Length, Padding, Theme};

use super::widgets::{
    make_icon, qat_split_part_style, split_outline, tool_btn_style, PANEL_TITLE_SIZE,
};
use super::{
    draw_panel, extras, first_tool_icon, keytips, position_ribbon_dropdown, render_group,
    ribbon_menu, visibility_panel, MinimizePref, Ribbon, RibbonMinimize, Strip,
};
use crate::ui::icons;
use crate::ui::message::Message;
use crate::ui::messages::PanelsMsg;
use crate::ui::style::{chrome, ribbon_metrics as metrics};
use crate::ui::wrap_bar::{dropdown_bounds, recent_bounds, PosReport};

/// The dropdown that picks what the minimize button does.
pub const MINIMIZE_MENU_ID: &str = "RIBBON_MINIMIZE";
/// The tab row, which the tab popup opens under.
pub(super) const TAB_BAR_ID: &str = "ribbon_tab_bar";
/// The open popup, which the key tips' hint bar moves under.
pub(super) const POPUP_ID: &str = "ribbon_minimized_popup";
/// Prefix of the anchors of the panel titles and buttons.
const OPENER_PREFIX: &str = "minimized:";
/// How long the pointer rests on a tab or title before its popup opens: long
/// enough that passing over the ribbon on the way to the file tabs opens nothing
/// (a click opens it at once).
const OPEN_DELAY: Duration = Duration::from_millis(400);
/// The same while another popup is already open: moving along the tabs or titles
/// switches quickly.
const SWITCH_DELAY: Duration = Duration::from_millis(150);
/// How long a popup stays after the pointer leaves it and its opener: only
/// long enough to cross the gap between them, as the slide-out panels do.
const CLOSE_DELAY: Duration = Duration::from_millis(300);
/// Two clicks on a tab within this time are a double click.
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// The body of the open peek, whose width the extra tools in it take.
const PEEK_BODY_ID: &str = "ribbon_peek_body";

/// The anchor of the opener of panel `title`'s peek: an auto-collapsed
/// panel's button, or a minimized ribbon's panel title or button.
pub(super) fn opener_id(title: &str) -> String {
    format!("{OPENER_PREFIX}{title}")
}

/// What a popup opens from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opener {
    Tab(usize),
    Panel(&'static str),
}

#[derive(Clone, Debug)]
pub enum MinimizeMsg {
    /// The minimize button's face: the next minimize state.
    Toggle,
    /// What the face does; choosing one minimize state also switches to it.
    SetPref(MinimizePref),
    /// The pointer rests on a tab or panel title.
    EnterOpener(Opener),
    /// The pointer left that tab or panel title.
    LeaveOpener(Opener),
    EnterPopup,
    LeavePopup,
    /// A panel title or button was clicked.
    Click(Opener),
    /// The pointer moved over the backdrop of the open peek, to `.0` in
    /// it.
    BackdropAt(iced::Point),
    /// A click off the open peek.
    Dismiss,
}

/// Popup state of the minimized ribbon.
#[derive(Default)]
pub(super) struct MinState {
    /// Minimized to tabs: the tool area of the tab on show is open.
    tool_area: bool,
    /// The tab or panel title the pointer is on.
    over_opener: Option<Opener>,
    over_popup: bool,
    /// The popup the pointer rests on, and when it opens.
    opening: Option<(Opener, Instant)>,
    /// When the open popup closes.
    closing: Option<Instant>,
    /// The last tab clicked, for double clicks.
    last_tab_click: Option<(usize, Instant)>,
    /// The peek shows its panel's extra tools.
    more: bool,
    /// Where the pointer last was over the open peek's backdrop, in the
    /// window.
    backdrop_at: Option<iced::Point>,
    /// Where the last press on the backdrop was.
    dismissed_at: Option<iced::Point>,
}

/// The anchor of the backdrop behind an open peek.
const BACKDROP_ID: &str = "ribbon-peek-backdrop";

/// The minimize state the button's face moves to from `current`.
pub(super) fn next(current: RibbonMinimize, pref: MinimizePref) -> RibbonMinimize {
    use RibbonMinimize::*;
    let target = match pref {
        MinimizePref::Cycle => {
            return match current {
                Off => Tabs,
                Tabs => PanelTitles,
                PanelTitles => PanelButtons,
                PanelButtons => Off,
            };
        }
        MinimizePref::Tabs => Tabs,
        MinimizePref::PanelTitles => PanelTitles,
        MinimizePref::PanelButtons => PanelButtons,
    };
    if current == Off {
        target
    } else {
        Off
    }
}

impl Ribbon {
    pub fn minimize(&self) -> RibbonMinimize {
        self.layout.minimize
    }

    /// Interface Settings' Minimize to: what the minimize button does from
    /// now on, and the ribbon goes to that state at once (Cycle through
    /// all leaves it as it is). Unlike the button it keeps an open dropdown
    /// open: the popover it is picked from is one.
    pub fn set_minimize_to(&mut self, pref: MinimizePref) {
        self.layout.minimize_pref = pref;
        let state = match pref {
            MinimizePref::Cycle => return,
            MinimizePref::Tabs => RibbonMinimize::Tabs,
            MinimizePref::PanelTitles => RibbonMinimize::PanelTitles,
            MinimizePref::PanelButtons => RibbonMinimize::PanelButtons,
        };
        if self.layout.minimize != state {
            self.close_popup();
            self.layout.minimize = state;
        }
    }

    fn set_minimize(&mut self, minimize: RibbonMinimize) {
        self.close_popup();
        self.close_dropdown();
        self.layout.minimize = minimize;
    }

    /// Whether a popup of the minimized ribbon shows.
    pub(super) fn popup_open(&self) -> bool {
        match self.layout.minimize {
            RibbonMinimize::Tabs => self.min.tool_area,
            RibbonMinimize::Off | RibbonMinimize::PanelTitles | RibbonMinimize::PanelButtons => {
                self.collapsed_open.is_some()
            }
        }
    }

    /// Close the minimized ribbon's popup; whether one was open.
    pub fn close_popup(&mut self) -> bool {
        let open = self.popup_open();
        self.min.tool_area = false;
        self.min.opening = None;
        self.min.closing = None;
        self.min.over_popup = false;
        self.min.more = false;
        self.min.backdrop_at = None;
        self.min.dismissed_at = None;
        self.collapsed_open = None;
        // A slide-out hangs from a panel of the popup: it goes with it, not
        // left floating over the drawing (#5324).
        if open {
            if self.open_slide_out().is_some() {
                self.close_dropdown();
            }
            self.slide.panels_gone();
        }
        open
    }

    /// The slide-out of the panel whose peek is open: of a panel drawn from
    /// the CUI, else of one of the ribbon's own.
    pub(super) fn peek_slide(&self) -> Option<&'static str> {
        let title = self.collapsed_open.as_deref()?;
        let module = self.modules.get(self.active)?;
        match self.user_layout(module.id(), title) {
            Some(built) => built.slide_id,
            None => draw_panel::slide_out_id(&extras::panel_key(module.id(), title)),
        }
    }

    /// Show or hide the extra tools in the open peek.
    pub(super) fn toggle_peek_extras(&mut self) {
        self.open_dropdown = None;
        self.min.more = !self.min.more;
    }

    /// Whether a popup or slide-out is due to open or close, so the app
    /// keeps time.
    pub fn wants_tick(&self) -> bool {
        self.min.opening.is_some()
            || self.min.closing.is_some()
            || self.slide.closing.is_some()
            || self.float_closing()
            || self.search_flashing()
    }

    pub(super) fn open_popup(&mut self, opener: Opener) {
        self.min.opening = None;
        self.min.closing = None;
        match opener {
            Opener::Tab(index) => {
                if self.layout.minimize != RibbonMinimize::Tabs {
                    return;
                }
                if index != self.active {
                    self.close_dropdown();
                    self.select(index);
                }
                self.min.tool_area = true;
            }
            Opener::Panel(title) => {
                if self.collapsed_open.as_deref() != Some(title) {
                    self.close_dropdown();
                    self.min.more = false;
                    self.collapsed_open = Some(title.to_string());
                }
            }
        }
    }

    /// Start the close delay once the pointer is off the popup and its opener.
    fn arm_close(&mut self, now: Instant) {
        if self.popup_open() && self.min.over_opener.is_none() && !self.min.over_popup {
            self.min.closing = Some(now + CLOSE_DELAY);
        }
    }

    /// Apply a minimize message. Returns whether the layout changed and
    /// should be saved.
    pub fn on_minimize(&mut self, msg: MinimizeMsg, now: Instant) -> bool {
        match msg {
            MinimizeMsg::Toggle => {
                self.set_minimize(next(self.layout.minimize, self.layout.minimize_pref));
                return true;
            }
            MinimizeMsg::SetPref(pref) => {
                self.layout.minimize_pref = pref;
                self.close_dropdown();
                let mode = match pref {
                    MinimizePref::Cycle => None,
                    MinimizePref::Tabs => Some(RibbonMinimize::Tabs),
                    MinimizePref::PanelTitles => Some(RibbonMinimize::PanelTitles),
                    MinimizePref::PanelButtons => Some(RibbonMinimize::PanelButtons),
                };
                if let Some(mode) = mode {
                    self.set_minimize(mode);
                }
                return true;
            }
            MinimizeMsg::EnterOpener(opener) => {
                self.min.over_opener = Some(opener);
                self.min.closing = None;
                let showing = match opener {
                    Opener::Tab(index) => self.min.tool_area && index == self.active,
                    Opener::Panel(title) => self.collapsed_open.as_deref() == Some(title),
                };
                // On a touch screen the pointer stays where a finger lifted:
                // resting there is no hover, so only a tap opens.
                let rests = !showing && !cfg!(target_os = "android");
                let delay = if self.popup_open() { SWITCH_DELAY } else { OPEN_DELAY };
                self.min.opening = rests.then_some((opener, now + delay));
            }
            // Moving onto a neighbour can report entering it before leaving
            // this one: only what this opener started is undone.
            MinimizeMsg::LeaveOpener(opener) => {
                if self.min.over_opener == Some(opener) {
                    self.min.over_opener = None;
                }
                if self
                    .min
                    .opening
                    .is_some_and(|(pending, _)| pending == opener)
                {
                    self.min.opening = None;
                }
                self.arm_close(now);
            }
            MinimizeMsg::EnterPopup => {
                self.min.over_popup = true;
                self.min.closing = None;
            }
            MinimizeMsg::LeavePopup => {
                self.min.over_popup = false;
                self.arm_close(now);
            }
            MinimizeMsg::Click(opener) => {
                if matches!(opener, Opener::Panel(title) if self.collapsed_open.as_deref() == Some(title))
                {
                    self.close_popup();
                } else {
                    self.open_popup(opener);
                }
            }
            MinimizeMsg::BackdropAt(at) => {
                let origin = recent_bounds(BACKDROP_ID)
                    .map_or(iced::Point::ORIGIN, |bounds| bounds.position());
                self.min.backdrop_at = Some(at + (origin - iced::Point::ORIGIN));
            }
            // Android and Windows send a tap as a finger and as a mouse
            // press: a second press with no move between is the same tap.
            MinimizeMsg::Dismiss
                if self.min.backdrop_at.is_some()
                    && self.min.dismissed_at == self.min.backdrop_at => {}
            MinimizeMsg::Dismiss => {
                self.min.dismissed_at = self.min.backdrop_at;
                // A press on another panel's button under the backdrop opens
                // that panel: a tap has no hover before it to open it.
                let other = self.min.backdrop_at.and_then(|at| {
                    self.groups_for(self.active)
                        .map(|group| group.title)
                        .filter(|title| self.collapsed_open.as_deref() != Some(*title))
                        .find(|title| {
                            recent_bounds(&opener_id(title)).is_some_and(|b| b.contains(at))
                        })
                });
                match other {
                    Some(title) => self.open_popup(Opener::Panel(title)),
                    None => {
                        self.close_popup();
                        self.close_dropdown();
                    }
                }
            }
        }
        false
    }

    /// Open or close what is due: a popup of the minimized ribbon, or an
    /// unpinned slide-out the pointer left.
    pub fn tick(&mut self, now: Instant) {
        if let Some((opener, at)) = self.min.opening {
            if now >= at {
                self.open_popup(opener);
            }
        }
        if let Some(at) = self.min.closing {
            if now >= at {
                // An open dropdown, menu or key tips keep the popup.
                if self.open_dropdown.is_some() || self.menu_open() || self.keytips.is_some() {
                    self.min.closing = Some(now + CLOSE_DELAY);
                } else {
                    self.close_popup();
                }
            }
        }
        self.slide_out_tick(now);
        self.float_tick(now);
        self.search_tick(now);
    }

    /// A click on tab `index`: shows the tab, opens its tool area when the
    /// ribbon is minimized to tabs, and on a double click does what the
    /// minimize button does. Returns whether the layout changed.
    pub fn click_tab(&mut self, index: usize, now: Instant) -> bool {
        let double = self.min.last_tab_click.is_some_and(|(tab, at)| {
            tab == index && now.saturating_duration_since(at) <= DOUBLE_CLICK
        });
        if double {
            self.min.last_tab_click = None;
            self.select(index);
            self.set_minimize(next(self.layout.minimize, self.layout.minimize_pref));
            return true;
        }
        self.min.last_tab_click = Some((index, now));
        if self.layout.minimize == RibbonMinimize::Tabs {
            if self.min.tool_area && index == self.active {
                self.close_popup();
            } else {
                self.open_popup(Opener::Tab(index));
            }
        } else {
            self.select(index);
        }
        false
    }

    /// A tab chosen by its key tip: its tool area opens when the ribbon is
    /// minimized to tabs, so the codes of its buttons can show.
    pub(super) fn keytip_tab(&mut self, index: usize) {
        self.select(index);
        if self.layout.minimize == RibbonMinimize::Tabs {
            self.open_popup(Opener::Tab(index));
        }
    }

    /// The minimize split button after the last tab: a face with the ribbon
    /// icon, whose triangle points up to minimize and down to show the full
    /// ribbon, and an arrow part that opens the list of minimize states. Its
    /// icons are in the title colour, strong while hovered or while the list
    /// is open; one outline goes round both parts on hover.
    pub(super) fn minimize_button(&self) -> Element<'_, Message> {
        let minimized = self.layout.minimize != RibbonMinimize::Off;
        let to_full = next(self.layout.minimize, self.layout.minimize_pref) == RibbonMinimize::Off;
        let tip = if to_full {
            crate::tr!("ribbon-menu", "show-full")
        } else if self.layout.minimize_pref == MinimizePref::Cycle {
            crate::tr!("ribbon-menu", "minimize-cycle")
        } else {
            crate::tr!("ribbon-menu", "minimize")
        };
        let menu_open = self.open_dropdown.as_deref() == Some(MINIMIZE_MENU_ID);
        let part_style = move |theme: &Theme, status: button::Status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                text_color: if hovered || menu_open {
                    chrome::strong(theme)
                } else {
                    chrome::title_text(theme)
                },
                ..qat_split_part_style(theme, true, false, status)
            }
        };
        let face = crate::ui::kit::tooltip(
            button(container(icons::ribbon_toggle(minimized)).center(Fill))
                .on_press(Message::RibbonMinimize(MinimizeMsg::Toggle))
                .style(part_style)
                .width(metrics::MINIMIZE_FACE_W)
                .height(metrics::QAT_BUTTON)
                .padding(0),
            tip,
            tooltip::Position::Bottom,
        );
        let arrow = button(container(icons::dropdown_arrow()).center(Fill))
            .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
                MINIMIZE_MENU_ID.to_string(),
            )))
            .style(part_style)
            .width(metrics::SPLIT_ARROW_W)
            .height(metrics::QAT_BUTTON)
            .padding(0);
        // A split button like Undo's: one hover outline round both parts.
        let parts = split_outline(row![face, arrow].into());
        // At the bottom of the tab row, beside the last tab.
        container(PosReport::new(MINIMIZE_MENU_ID, parts))
            .padding(Padding {
                left: metrics::MINIMIZE_MARGIN - metrics::TAB_GAP,
                bottom: metrics::MINIMIZE_BOTTOM,
                ..Padding::ZERO
            })
            .height(self.tab_row_h())
            .align_bottom(self.tab_row_h())
            .into()
    }

    /// The list of what the minimize button does, under its arrow.
    pub(super) fn minimize_menu(&self, win: (f32, f32)) -> Element<'_, Message> {
        let choices = [
            (
                MinimizePref::Tabs,
                crate::tr!("ribbon-menu", "minimize-to-tabs"),
            ),
            (
                MinimizePref::PanelTitles,
                crate::tr!("ribbon-menu", "minimize-to-panel-titles"),
            ),
            (
                MinimizePref::PanelButtons,
                crate::tr!("ribbon-menu", "minimize-to-panel-buttons"),
            ),
            (
                MinimizePref::Cycle,
                crate::tr!("ribbon-menu", "cycle-through-all"),
            ),
        ];
        let current = self.layout.minimize_pref;
        let width = ribbon_menu::fit_width(choices.iter().map(|(_, label)| label.as_str()));
        let rows: Vec<Element<'_, Message>> = choices
            .into_iter()
            .map(|(pref, label)| {
                let choose = Message::RibbonMinimize(MinimizeMsg::SetPref(pref));
                ribbon_menu::check_row(label, pref == current, Some(choose)).into()
            })
            .collect();
        // The same menu as the ribbon's right-click menu.
        let panel = ribbon_menu::panel_of_width(rows, width);
        self.place_dropdown(MINIMIZE_MENU_ID, panel, width, win.0)
    }

    /// The row that stands for the tool area when the ribbon is minimized
    /// to panel titles or panel buttons: one opener per panel.
    pub(super) fn minimized_row(&self, is_start: bool) -> Element<'_, Message> {
        let buttons = self.layout.minimize == RibbonMinimize::PanelButtons;
        let height = if buttons {
            metrics::MINIMIZED_BUTTONS_H
        } else {
            metrics::MINIMIZED_TITLES_H
        };
        let openers = self.groups_for(self.active).map(|group| {
            let title = group.title;
            let open = self.collapsed_open.as_deref() == Some(title);
            let label = text(crate::t!(title)).size(PANEL_TITLE_SIZE);
            let content: Element<'_, Message> = match first_tool_icon(group).filter(|_| buttons) {
                Some(icon) => row![make_icon(icon, metrics::MINIMIZED_BUTTON_ICON), label]
                    .spacing(metrics::LABEL_GAP)
                    .align_y(iced::Center)
                    .into(),
                None => label.into(),
            };
            // Hovered or open: the hover background and strong text.
            let mut opener = button(container(content).center_y(Fill))
                .style(move |theme: &Theme, status| {
                    let hot =
                        open || matches!(status, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        text_color: if hot {
                            chrome::strong(theme)
                        } else {
                            chrome::title_text(theme)
                        },
                        ..tool_btn_style(
                            theme,
                            false,
                            if hot { button::Status::Hovered } else { status },
                        )
                    }
                })
                .height(height)
                .padding([0.0, metrics::LABEL_PAD_RIGHT]);
            // The Start tab has no drawing for the tools to work on.
            if !is_start {
                opener = opener.on_press(Message::RibbonMinimize(MinimizeMsg::Click(
                    Opener::Panel(title),
                )));
            }
            let opener: Element<'_, Message> = if is_start {
                opener.into()
            } else {
                mouse_area(opener)
                    .on_enter(Message::RibbonMinimize(MinimizeMsg::EnterOpener(
                        Opener::Panel(title),
                    )))
                    .on_exit(Message::RibbonMinimize(MinimizeMsg::LeaveOpener(
                        Opener::Panel(title),
                    )))
                    .into()
            };
            keytips::anchor_with(
                || keytips::collapsed_anchor(title),
                PosReport::owned(opener_id(title), opener),
            )
        });
        // The row continues the active tab, with no line between them; a
        // line closes it at the bottom, as under the tool area. The row takes
        // the pixel a top line would have, so the minimized ribbon keeps its
        // height.
        let line = container(
            Space::new()
                .width(Fill)
                .height(crate::ui::icons::hairline()),
        )
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::page(theme))),
            ..Default::default()
        });
        column![
            container(row(openers).spacing(1).align_y(iced::Center))
                .style(|theme: &Theme| container::Style {
                    background: Some(Background::Color(chrome::panel(theme))),
                    ..Default::default()
                })
                .padding([0, 2])
                .height(height + 1.0)
                .width(Fill)
                .align_x(if self.layout.centered {
                    iced::Alignment::Center
                } else {
                    iced::Alignment::Start
                }),
            line,
        ]
        .into()
    }

    /// The open popup over the drawing: with the ribbon minimized to tabs,
    /// the tool area of the tab on show; otherwise the peek of one panel
    /// under its opener (an auto-collapsed panel's button, or a minimized
    /// panel title or button), which a click elsewhere closes.
    pub fn minimized_popup<'a>(
        &'a self,
        is_paper: bool,
        is_start: bool,
        show_block_palette: bool,
        visibility: Option<crate::ui::window::block_visibility::RibbonContext>,
        win: (f32, f32),
    ) -> Option<Element<'a, Message>> {
        if !self.popup_open() {
            return None;
        }
        let watched = |content: Element<'a, Message>| -> Element<'a, Message> {
            PosReport::new(
                POPUP_ID,
                opaque(
                    mouse_area(content)
                        .on_enter(Message::RibbonMinimize(MinimizeMsg::EnterPopup))
                        .on_exit(Message::RibbonMinimize(MinimizeMsg::LeavePopup)),
                ),
            )
            .into()
        };
        if self.layout.minimize == RibbonMinimize::Tabs {
            let top = dropdown_bounds(TAB_BAR_ID).map_or(self.tab_bar_height(), |b| b.y + b.height);
            // The popup sizes its panels as the docked ribbon does: forced
            // to full size, a tab wider than the window overflowed here while
            // the same tab docked shrank to fit.
            let area = self.tool_area(
                is_paper,
                is_start,
                show_block_palette,
                visibility,
                self.collapse_mode,
            );
            let placed = container(container(watched(area)).width(Fill))
                .padding(Padding {
                    top,
                    ..Padding::ZERO
                })
                .width(Fill)
                .height(Fill);
            return Some(placed.into());
        }
        let title = self.collapsed_open.as_deref()?;
        let panel = self.panel_popup(title, show_block_palette, visibility)?;
        // Under its opener, left-aligned; the last two panels of the row
        // align right, so the peek stays on screen. Before the opener is
        // drawn (the first frame) it opens at the left under the tool area.
        let anchor = recent_bounds(&opener_id(title));
        let titles: Vec<&str> = self
            .groups_for(self.active)
            .map(|group| group.title)
            .collect();
        let right = anchor.is_some()
            && titles
                .iter()
                .position(|shown| *shown == title)
                .is_some_and(|index| index + 2 >= titles.len());
        let anchor = anchor.unwrap_or(iced::Rectangle {
            x: 0.0,
            y: self.tab_bar_height(),
            width: 0.0,
            height: self.tool_bar_height(),
        });
        let h_pad = if right {
            (win.0 - anchor.x - anchor.width).max(0.0)
        } else {
            anchor.x.max(0.0)
        };
        let placed =
            position_ribbon_dropdown(watched(panel), right, h_pad, anchor.y + anchor.height);
        let backdrop = mouse_area(placed)
            .on_move(|at| Message::RibbonMinimize(MinimizeMsg::BackdropAt(at)))
            .on_press(Message::RibbonMinimize(MinimizeMsg::Dismiss));
        Some(PosReport::new(BACKDROP_ID, backdrop).into())
    }

    /// The peek of panel `title` of the tab on show: the panel with the thin
    /// strip it has without panel titles, whose click shows its extra tools
    /// under it with their footer, as a slide-out does on the ribbon.
    fn panel_popup(
        &self,
        title: &str,
        show_block_palette: bool,
        visibility: Option<crate::ui::window::block_visibility::RibbonContext>,
    ) -> Option<Element<'_, Message>> {
        let module = self.modules.get(self.active)?;
        let group = self
            .groups_for(self.active)
            .find(|group| group.title == title)?;
        let key = extras::panel_key(module.id(), group.title);
        let built = self.user_layout(module.id(), group.title);
        let extras = draw_panel::panel_for_group(&key).filter(|_| built.is_none());
        // Its extra tools show under the panel in place of its strip, as a
        // slide-out does on the ribbon.
        let more = self.min.more && self.peek_slide().is_some();
        let body = if module.id() == "block_editor" && group.title == "Visibility" {
            visibility_panel::panel(visibility, false, true).full()
        } else if let Some(built) = built {
            self.user_peek(
                module.id(),
                built,
                self.toggle_state(show_block_palette),
                more,
            )
        } else {
            let style_ctx = self.style_context();
            render_group(
                false,
                group,
                &key,
                if more { Strip::Bare } else { Strip::Peek },
                draw_panel::SlideLook::Closed,
                false,
                Vec::new(),
                self.lit_tool(),
                &self.open_dropdown,
                &self.last_cmd,
                self.toggle_state(show_block_palette),
                &self.layer_infos,
                &self.active_layer,
                self.active_color,
                &self.active_linetype,
                self.active_lineweight,
                &style_ctx,
            )
        };
        let mut popup = column![PosReport::new(PEEK_BODY_ID, body)];
        let width = recent_bounds(PEEK_BODY_ID).map_or(0.0, |body| body.width);
        if let Some(built) = built.filter(|_| more) {
            popup = popup.push(self.user_peek_slide(built, width));
        } else if let Some(extras) = extras.filter(|_| more) {
            let width = draw_panel::extras_width(extras, width);
            popup = popup
                .push(draw_panel::extra_tools(self, extras, width))
                .push(draw_panel::peek_footer(extras));
        }
        // As wide as the panel: the footer and extra tools fill that width,
        // not the window's.
        // While the extra tools show, the peek is lit like an open slide-out.
        Some(
            container(popup.width(Length::Shrink))
                .width(Length::Shrink)
                .style(move |theme: &Theme| {
                    let mut style = crate::ui::kit::menu::frame_style(theme);
                    if more {
                        style.background = Some(Background::Color(chrome::open_panel(theme)));
                    }
                    style
                })
                .into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_face_cycles_or_switches_with_the_preference() {
        use RibbonMinimize::*;
        let cycle = MinimizePref::Cycle;
        assert_eq!(next(Off, cycle), Tabs);
        assert_eq!(next(Tabs, cycle), PanelTitles);
        assert_eq!(next(PanelTitles, cycle), PanelButtons);
        assert_eq!(next(PanelButtons, cycle), Off);
        assert_eq!(next(Off, MinimizePref::PanelButtons), PanelButtons);
        assert_eq!(next(PanelButtons, MinimizePref::PanelButtons), Off);
        // From another state the preference still leads back to full.
        assert_eq!(next(Tabs, MinimizePref::PanelTitles), Off);
    }

    fn tab(ribbon: &Ribbon, id: &str) -> usize {
        ribbon
            .modules
            .iter()
            .position(|module| module.id() == id)
            .unwrap()
    }

    #[test]
    fn a_hovered_tab_opens_after_the_delay_and_closes_after_leaving() {
        let mut ribbon = Ribbon::default();
        ribbon.on_minimize(MinimizeMsg::Toggle, Instant::now());
        assert_eq!(ribbon.minimize(), RibbonMinimize::Tabs);
        let insert = tab(&ribbon, "insert");
        let t0 = Instant::now();
        ribbon.on_minimize(MinimizeMsg::EnterOpener(Opener::Tab(insert)), t0);
        // Passing over it on the way elsewhere opens nothing.
        ribbon.tick(t0 + Duration::from_millis(300));
        assert!(!ribbon.popup_open());
        ribbon.tick(t0 + Duration::from_millis(410));
        assert!(ribbon.popup_open());
        assert_eq!(ribbon.active, insert);

        // Leaving the tab for the popup keeps it.
        let t1 = t0 + Duration::from_millis(500);
        ribbon.on_minimize(MinimizeMsg::LeaveOpener(Opener::Tab(insert)), t1);
        ribbon.on_minimize(MinimizeMsg::EnterPopup, t1);
        ribbon.tick(t1 + Duration::from_secs(2));
        assert!(ribbon.popup_open());

        // Leaving both closes it shortly after, unless a dropdown is open.
        let t2 = t1 + Duration::from_secs(3);
        ribbon.on_minimize(MinimizeMsg::LeavePopup, t2);
        ribbon.open_dropdown = Some("CIRCLE".into());
        ribbon.tick(t2 + Duration::from_millis(1100));
        assert!(ribbon.popup_open());
        ribbon.open_dropdown = None;
        ribbon.tick(t2 + Duration::from_millis(2200));
        assert!(!ribbon.popup_open());
        assert!(!ribbon.wants_tick());
    }

    #[test]
    fn moving_left_onto_a_neighbour_opens_it() {
        let mut ribbon = Ribbon::default();
        ribbon.on_minimize(MinimizeMsg::Toggle, Instant::now());
        let draw = tab(&ribbon, "draw");
        let insert = tab(&ribbon, "insert");
        let t0 = Instant::now();
        ribbon.on_minimize(MinimizeMsg::EnterOpener(Opener::Tab(insert)), t0);
        ribbon.tick(t0 + Duration::from_millis(410));
        assert_eq!(ribbon.active, insert);
        // The tab on the left reports the pointer before the right one lets
        // go of it. With a popup open, the switch takes the short delay.
        let t1 = t0 + Duration::from_millis(500);
        ribbon.on_minimize(MinimizeMsg::EnterOpener(Opener::Tab(draw)), t1);
        ribbon.on_minimize(MinimizeMsg::LeaveOpener(Opener::Tab(insert)), t1);
        ribbon.tick(t1 + Duration::from_millis(200));
        assert!(ribbon.popup_open());
        assert_eq!(ribbon.active, draw);
    }

    #[test]
    fn choosing_a_minimize_state_switches_to_it() {
        let mut ribbon = Ribbon::default();
        let now = Instant::now();
        for (pref, mode) in [
            (MinimizePref::PanelButtons, RibbonMinimize::PanelButtons),
            (MinimizePref::Tabs, RibbonMinimize::Tabs),
            (MinimizePref::PanelTitles, RibbonMinimize::PanelTitles),
        ] {
            assert!(ribbon.on_minimize(MinimizeMsg::SetPref(pref), now));
            assert_eq!(ribbon.minimize(), mode);
            assert_eq!(ribbon.layout.minimize_pref, pref);
        }
        // Cycling only changes what the button does next.
        ribbon.on_minimize(MinimizeMsg::SetPref(MinimizePref::Cycle), now);
        assert_eq!(ribbon.minimize(), RibbonMinimize::PanelTitles);
    }

    #[test]
    fn a_double_click_on_a_tab_does_what_the_button_does() {
        let mut ribbon = Ribbon::default();
        let draw = tab(&ribbon, "draw");
        let t0 = Instant::now();
        assert!(!ribbon.click_tab(draw, t0));
        assert!(ribbon.click_tab(draw, t0 + Duration::from_millis(200)));
        assert_eq!(ribbon.minimize(), RibbonMinimize::Tabs);
        // Slow clicks are two clicks.
        let t1 = t0 + Duration::from_secs(5);
        ribbon.click_tab(draw, t1);
        assert!(!ribbon.click_tab(draw, t1 + Duration::from_secs(1)));
        assert_eq!(ribbon.minimize(), RibbonMinimize::Tabs);
    }

    #[test]
    fn a_panel_title_click_toggles_its_popup() {
        let mut ribbon = Ribbon::default();
        ribbon.layout.minimize_pref = MinimizePref::PanelTitles;
        ribbon.on_minimize(MinimizeMsg::Toggle, Instant::now());
        assert_eq!(ribbon.minimize(), RibbonMinimize::PanelTitles);
        let now = Instant::now();
        ribbon.on_minimize(MinimizeMsg::Click(Opener::Panel("Draw")), now);
        assert_eq!(ribbon.collapsed_open.as_deref(), Some("Draw"));
        ribbon.on_minimize(MinimizeMsg::Click(Opener::Panel("Draw")), now);
        assert!(!ribbon.popup_open());
        // Back to full, no popup is left open.
        ribbon.on_minimize(MinimizeMsg::Click(Opener::Panel("Modify")), now);
        ribbon.on_minimize(MinimizeMsg::Toggle, now);
        assert_eq!(ribbon.minimize(), RibbonMinimize::Off);
        assert!(ribbon.collapsed_open.is_none());
    }

    /// A tap on another panel's button while a peek is open lands on the
    /// peek's backdrop: it opens that panel, and a tap off any button
    /// closes the peek.
    #[test]
    fn a_tap_on_another_opener_switches_the_peek() {
        let mut ribbon = Ribbon::default();
        let now = Instant::now();
        crate::ui::wrap_bar::set_drawn_bounds(
            &opener_id("Modify"),
            iced::Rectangle::new(iced::Point::new(100.0, 0.0), iced::Size::new(50.0, 90.0)),
        );
        ribbon.on_minimize(MinimizeMsg::Click(Opener::Panel("Draw")), now);
        ribbon.on_minimize(MinimizeMsg::BackdropAt(iced::Point::new(120.0, 40.0)), now);
        // The tap comes as a finger and as a mouse press.
        ribbon.on_minimize(MinimizeMsg::Dismiss, now);
        ribbon.on_minimize(MinimizeMsg::Dismiss, now);
        assert_eq!(ribbon.collapsed_open.as_deref(), Some("Modify"));
        ribbon.on_minimize(MinimizeMsg::BackdropAt(iced::Point::new(400.0, 400.0)), now);
        ribbon.on_minimize(MinimizeMsg::Dismiss, now);
        assert!(!ribbon.popup_open());
    }
}
