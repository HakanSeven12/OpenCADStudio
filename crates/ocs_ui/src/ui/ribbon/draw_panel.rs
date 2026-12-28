//! The slide-outs under panel titles and the panels' dialog launchers, drawn
//! from the registry in `extras`.

use std::time::Duration;

use iced::time::Instant;
use iced::widget::{
    button, column, container, mouse_area, opaque, row, stack, text, tooltip, Space,
};
use iced::{Background, Element, Fill, Length, Padding, Theme};

use super::extras::{self, Layout, MoreGroup, MoreTool, PanelExtras};
use super::widgets::{make_icon, tool_btn_style, PANEL_TITLE_H, PANEL_TITLE_SIZE};
use super::{dropdown_backdrop, keytips, position_ribbon_dropdown, Ribbon, RibbonMinimize};
use crate::ui::message::Message;
use crate::modules::IconKind;
use crate::t;
use crate::ui::icons;
use crate::ui::style::{chrome, ribbon_metrics as metrics, text as ui_text};
use crate::ui::wrap_bar::{dropdown_bounds, recent_bounds, PosReport};
use crate::ui::window::xref_manager::XrefMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::messages::PanelsMsg;

/// The title strip at the bottom of a panel and the line over it, which an
/// open slide-out covers.
const TITLE_STRIP: f32 = metrics::SLIDE_OUT_TOP;
/// A panel's dialog launcher, at the right end of its title strip.
const LAUNCHER_W: f32 = metrics::LAUNCHER_W;
const LAUNCHER_H: f32 = metrics::LAUNCHER_H;
/// Height of a slide-out's footer.
pub(super) const FOOTER_H: f32 = 19.0;
/// A slide-out tool button, and the arrow of one with a submenu.
const CELL: f32 = metrics::SMALL_W;
const CELL_ICON: f32 = metrics::SMALL_ICON;
const SPLIT_W: f32 = metrics::SPLIT_ARROW_W;
const GAP: f32 = 2.0;
const PAD: f32 = 4.0;
const OPTION_HEIGHT: f32 = 22.0;
const OPTIONS_W: f32 = 190.0;
/// The least width of a slide-out with a layer list.
const LIST_MIN_W: f32 = 180.0;
/// Width of the extra tools of a docked toolbar.
const DOCKED_W: f32 = 220.0;
/// How long an unpinned slide-out stays after the pointer leaves it and its
/// panel, so the pointer can cross the gap between them.
const CLOSE_DELAY: Duration = Duration::from_millis(300);

pub(super) fn panel_for_dropdown(id: &str) -> Option<&'static PanelExtras> {
    extras::all().find(|panel| {
        panel.id == id
            || panel
                .tools()
                .any(|tool| tool.command() == id && !tool.options.is_empty())
    })
}

pub(super) fn owns_dropdown(id: &str) -> bool {
    panel_for_dropdown(id).is_some()
}

pub(super) fn parent_panel(id: &str) -> Option<&'static str> {
    panel_for_dropdown(id).map(|panel| panel.id)
}

/// The slide-out under the title of the panel `key`.
pub(super) fn panel_for_group(key: &str) -> Option<&'static PanelExtras> {
    extras::for_panel(key).filter(|panel| panel.has_slide_out())
}

/// The slide-out under the panel `key`, if it has one.
pub(super) fn slide_out_id(key: &str) -> Option<&'static str> {
    panel_for_group(key).map(|panel| panel.id)
}

/// The message the dialog launcher of a panel sends: its command, run like a
/// ribbon button's.
pub(super) fn launcher_message(command: &'static str) -> Message {
    Message::Ribbon(RibbonMsg::ToolClick {
        tool_id: command.to_string(),
        event: crate::modules::ModuleEvent::Command(command.to_string()),
    })
}

/// What the open slide-out or tool submenu `id` offers, as (dropdown id,
/// command, opens a submenu) in display order.
pub(super) fn keytip_items(id: &str) -> Vec<(&'static str, &'static str, bool)> {
    let Some(panel) = panel_for_dropdown(id) else {
        return Vec::new();
    };
    if panel.id == id {
        return panel
            .tools()
            .map(|tool| (panel.id, tool.command(), !tool.options.is_empty()))
            .collect();
    }
    panel
        .tools()
        .filter(|tool| tool.command() == id)
        .flat_map(|tool| {
            tool.options
                .iter()
                .map(|(cmd, _)| (tool.command(), *cmd, false))
        })
        .collect()
}

/// Every command the slide-out of the panel `key` offers: each tool and each
/// of its submenu options.
pub(super) fn slide_out_commands(key: &str) -> impl Iterator<Item = &'static str> {
    panel_for_group(key)
        .into_iter()
        .flat_map(PanelExtras::tools)
        .flat_map(|tool| {
            std::iter::once(tool.command()).chain(tool.options.iter().map(|(cmd, _)| *cmd))
        })
}

/// A panel's slide-out: closed, open, or pinned open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum SlideLook {
    Closed,
    Open,
    Pinned,
}

/// Anchor of the body of panel `key`, which its slide-out opens under.
pub(super) fn panel_box_id(key: &str) -> String {
    format!("panelbox:{key}")
}

#[derive(Clone, Debug)]
pub enum SlideOutMsg {
    /// The pointer entered or left the panel with this key.
    EnterPanel(&'static str),
    LeavePanel(&'static str),
    /// The pointer entered or left the open slide-out.
    OverSlideOut(bool),
    /// The pointer entered or left the submenu of a slide-out tool.
    OverSubmenu(bool),
    /// The pointer is over the footer of this panel's slide-out.
    OverFooter(Option<&'static str>),
    /// Pin or unpin the slide-out of this panel.
    TogglePin(&'static str),
    /// Close the slide-out of this panel, unpinning it.
    Collapse(&'static str),
}

/// Where the pointer is, for closing an unpinned slide-out.
#[derive(Default)]
pub(super) struct SlideState {
    /// The panel with a slide-out the pointer is over.
    over_panel: Option<&'static str>,
    over_slide: bool,
    over_submenu: bool,
    /// The slide-out whose footer the pointer is over: its pin shows.
    footer: Option<&'static str>,
    /// When the open slide-out closes.
    pub(super) closing: Option<Instant>,
}

impl SlideState {
    /// Forget the pointer over a slide-out or submenu that closed: a widget
    /// that goes sends no exit.
    pub(super) fn closed(&mut self, slide_out: bool) {
        self.over_submenu = false;
        if slide_out {
            self.over_slide = false;
            self.closing = None;
        }
    }

    /// Forget the pointer over the panels of a minimized ribbon's popup
    /// that closed: they go without sending an exit either.
    pub(super) fn panels_gone(&mut self) {
        self.over_panel = None;
        self.footer = None;
        self.closed(true);
    }
}

impl Ribbon {
    /// How the slide-out of panel `key` shows.
    pub(super) fn slide_look(&self, key: &str) -> SlideLook {
        let Some(panel) = panel_for_group(key) else {
            return SlideLook::Closed;
        };
        if self.layout.pinned_slideouts.contains(key) {
            SlideLook::Pinned
        } else if self.open_dropdown.as_deref().and_then(parent_panel) == Some(panel.id) {
            SlideLook::Open
        } else {
            SlideLook::Closed
        }
    }

    /// Whether the slide-out of panel `key` shows pinned. A docked toolbar
    /// has no panel to pin its extra tools under.
    pub(super) fn slide_out_pinned(&self, key: &str) -> bool {
        self.layout.pinned_slideouts.contains(key) && !self.is_docked(key)
    }

    /// The open slide-out that is not pinned, if any.
    pub(super) fn open_slide_out(&self) -> Option<&'static PanelExtras> {
        let panel = self.open_dropdown.as_deref().and_then(panel_for_dropdown)?;
        (!self.slide_out_pinned(panel.key)).then_some(panel)
    }

    /// Apply a slide-out message. Returns whether the pins changed and
    /// should be saved.
    pub fn on_slide_out(&mut self, msg: SlideOutMsg, now: Instant) -> bool {
        let mut changed = false;
        match msg {
            SlideOutMsg::EnterPanel(key) => self.slide.over_panel = Some(key),
            SlideOutMsg::LeavePanel(key) => {
                if self.slide.over_panel == Some(key) {
                    self.slide.over_panel = None;
                }
            }
            SlideOutMsg::OverSlideOut(over) => self.slide.over_slide = over,
            SlideOutMsg::OverSubmenu(over) => self.slide.over_submenu = over,
            SlideOutMsg::OverFooter(key) => self.slide.footer = key,
            SlideOutMsg::TogglePin(key) => {
                if !self.layout.pinned_slideouts.remove(key) {
                    // A pinned slide-out shows on its own, not as a dropdown.
                    self.layout.pinned_slideouts.insert(key.to_string());
                    if self.open_slide_out().is_none() {
                        self.close_dropdown();
                    }
                }
                self.slide.over_slide = false;
                changed = true;
            }
            SlideOutMsg::Collapse(key) => {
                changed = self.layout.pinned_slideouts.remove(key);
                if self
                    .open_dropdown
                    .as_deref()
                    .and_then(panel_for_dropdown)
                    .is_some_and(|panel| panel.key == key)
                {
                    self.close_dropdown();
                }
                self.slide.over_slide = false;
                self.slide.footer = None;
            }
        }
        // An unpinned slide-out closes once the pointer is off it and its
        // panel.
        self.slide.closing = match self.open_slide_out() {
            Some(panel)
                if self.slide.over_panel != Some(panel.key)
                    && !self.slide.over_slide
                    && !self.slide.over_submenu =>
            {
                Some(now + CLOSE_DELAY)
            }
            _ => None,
        };
        changed
    }

    pub(super) fn slide_out_tick(&mut self, now: Instant) {
        if self.slide.closing.is_some_and(|at| now >= at) {
            self.slide.closing = None;
            if self.open_slide_out().is_some() {
                self.close_dropdown();
            }
        }
    }

    /// The pinned slide-outs of the tab on show, under their panels.
    pub fn pinned_slide_outs(
        &self,
        is_start: bool,
        win: (f32, f32),
    ) -> Option<Element<'_, Message>> {
        if is_start
            || self.layout.minimize != RibbonMinimize::Off
            || self.layout.pinned_slideouts.is_empty()
        {
            return None;
        }
        let module = self.modules.get(self.active)?;
        let layers: Vec<Element<'_, Message>> = self
            .groups_for(self.active)
            .filter_map(|group| {
                let key = extras::panel_key(module.id(), group.title);
                if !self.layout.pinned_slideouts.contains(&key) {
                    return None;
                }
                let panel = panel_for_group(&key)?;
                // Only under a panel the row shows at full or compact size.
                recent_bounds(&panel_box_id(&key))?;
                let (left, top, width) = slide_out_place(self, panel)?;
                Some(placed(
                    slide_out(self, panel, width, true),
                    left,
                    top,
                    width,
                    win,
                ))
            })
            .collect();
        (!layers.is_empty()).then(|| stack(layers).width(Fill).height(Fill).into())
    }
}

/// The title row of panel `key`, laid out in its title strip.
pub(super) struct TitleRow<'a> {
    /// The title, with a chevron for a panel with extra tools.
    pub row: Element<'a, Message>,
    /// The dialog launcher, at the right end of the strip.
    pub launcher: Option<Element<'a, Message>>,
    /// What a click on the strip sends: opens or closes the extra tools.
    pub press: Option<Message>,
}

/// The title row of the panel `key`: its title, and for a panel with extra
/// tools a chevron, ▾ while they are closed and ▴ while open; the title is
/// strong while they are open and not pinned. A click anywhere on the strip
/// opens them; a pinned panel closes from its footer only. A `thin` strip,
/// without panel titles, shows the chevron alone.
pub(super) fn group_title<'a>(
    title: &'static str,
    key: &str,
    look: SlideLook,
    thin: bool,
) -> TitleRow<'a> {
    let height = if thin {
        metrics::THIN_STRIP_H
    } else {
        PANEL_TITLE_H
    };
    let panel = panel_for_group(key);
    // A panel may have a launcher without a slide-out.
    let launcher = extras::for_panel(key).and_then(|panel| {
        launcher_of_height(
            panel,
            if thin {
                metrics::THIN_LAUNCHER_H
            } else {
                LAUNCHER_H
            },
        )
    });
    // Room for the launcher on both sides keeps the title centred.
    let side = if launcher.is_some() {
        LAUNCHER_W + 2.0
    } else {
        4.0
    };
    let label = text(t!(title))
        .size(PANEL_TITLE_SIZE)
        .wrapping(iced::widget::text::Wrapping::None);
    let Some(panel) = panel else {
        let label: Element<'a, Message> = if thin {
            Space::new().into()
        } else {
            keytips::label_anchor(|| format!("title:{title}"), label)
        };
        return TitleRow {
            row: strip_row(label, side, height),
            launcher,
            press: None,
        };
    };
    let chevron = if look == SlideLook::Closed {
        icons::dropdown_arrow()
    } else {
        icons::dropup_arrow()
    };
    let content: Element<'a, Message> = if thin {
        chevron
    } else {
        row![
            keytips::label_anchor(|| keytips::label_id(panel.id), label),
            chevron
        ]
        .spacing(4)
        .align_y(iced::Center)
        .into()
    };
    TitleRow {
        // The key tips and the minimized ribbon find the opener here.
        row: strip_row(PosReport::new(panel.id, content), side, height),
        launcher,
        press: match look {
            SlideLook::Pinned => None,
            _ => Some(Message::Panels(PanelsMsg::ToggleRibbonDropdown(panel.id.to_string()))),
        },
    }
}

/// `content` centred in a title strip `height` high. The panel frame draws
/// it in the strip's text colour.
fn strip_row<'a>(
    content: impl Into<Element<'a, Message>>,
    side: f32,
    height: f32,
) -> Element<'a, Message> {
    container(content)
        .height(height)
        .center_y(height)
        .padding([0.0, side])
        .into()
}

/// The corner arrow that runs the dialog command of `panel`, if it has one.
pub(super) fn launcher<'a>(panel: &PanelExtras) -> Option<Element<'a, Message>> {
    launcher_of_height(panel, LAUNCHER_H)
}

/// [`launcher`] `height` high, as a thin strip has it.
fn launcher_of_height<'a>(panel: &PanelExtras, height: f32) -> Option<Element<'a, Message>> {
    let dialog = panel.dialog?;
    // The corner arrow runs the panel's dialog command.
    let launcher = crate::ui::kit::tooltip(
        // A right arrow turned to point into the corner.
        button(
            container(
                iced::widget::svg(icons::themed_handle(icons::ARROW_LONG_RIGHT))
                    .width(9)
                    .height(9)
                    .rotation(iced::Radians(std::f32::consts::FRAC_PI_4))
                    .style(|theme: &Theme, _| iced::widget::svg::Style {
                        color: Some(chrome::title_text(theme)),
                    }),
            )
            .center_x(Fill)
            .center_y(Fill),
        )
        .on_press(launcher_message(dialog))
        .style(move |theme: &Theme, status| tool_btn_style(theme, false, status))
        .width(LAUNCHER_W)
        .height(height)
        .padding(0),
        super::widgets::tool_tip_text(&t!(panel.dialog_label), dialog),
        tooltip::Position::Bottom,
    );
    Some(keytips::anchor(panel.launcher, launcher))
}

/// Where the slide-out of `panel` shows, as (left, top, width): under the
/// panel's body, over its title strip (or the thin strip without panel
/// titles), as wide as the panel, and wide enough for a layer list.
///
/// Not for a docked toolbar's extra tools: those open at its last arrow.
fn slide_out_place(ribbon: &Ribbon, panel: &PanelExtras) -> Option<(f32, f32, f32)> {
    let id = panel_box_id(panel.key);
    let body = recent_bounds(&id).or_else(|| dropdown_bounds(&id))?;
    let strip = if ribbon.layout.show_panel_titles {
        TITLE_STRIP
    } else {
        metrics::SLIDE_OUT_TOP_THIN
    };
    let top = body.y + body.height - strip;
    // One physical pixel wider than the panel: its right border lies on
    // the line between this panel and the next.
    let width = match panel.layout {
        Layout::Properties | Layout::TextLayer | Layout::CenterLayer | Layout::TextEditorFormat => {
            (body.width + icons::hairline()).max(LIST_MIN_W)
        }
        Layout::Grid | Layout::Reference => body.width + icons::hairline(),
    };
    Some((body.x, top, width))
}

/// `content` (`width` wide) at (`left`, `top`), kept inside the window.
fn placed<'a>(
    content: Element<'a, Message>,
    left: f32,
    top: f32,
    width: f32,
    win: (f32, f32),
) -> Element<'a, Message> {
    container(content)
        .padding(Padding {
            left: left.min(win.0 - width).max(0.0),
            top: top.max(0.0),
            ..Padding::ZERO
        })
        .width(Fill)
        .height(Fill)
        .into()
}

/// A slide-out: its tool groups, the xref fading row on Reference, and the
/// footer. Unpinned it is lighter than the panels; pinned it matches them.
fn slide_out<'a>(
    ribbon: &Ribbon,
    panel: &'static PanelExtras,
    width: f32,
    pinned: bool,
) -> Element<'a, Message> {
    let body = column![
        extra_tools(ribbon, panel, width),
        if ribbon.is_docked(panel.key) {
            peek_footer(panel)
        } else {
            footer(ribbon.slide.footer == Some(panel.key), panel, pinned)
        },
    ];
    // Outlined in the colour of the lines between panels, on the sides and
    // the bottom: at the top it continues the panel.
    let body =
        container(
            container(body)
                .width(Fill)
                .style(move |theme: &Theme| container::Style {
                    background: Some(Background::Color(if pinned {
                        chrome::panel(theme)
                    } else {
                        chrome::open_panel(theme)
                    })),
                    ..Default::default()
                }),
        )
        .width(Length::Fixed(width))
        .padding(Padding {
            top: 0.0,
            right: crate::ui::icons::hairline(),
            bottom: crate::ui::icons::hairline(),
            left: crate::ui::icons::hairline(),
        })
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::page(theme))),
            ..Default::default()
        });
    // Opaque: the drawing's controls under it show no hover or tooltips.
    opaque(
        mouse_area(body)
            .on_enter(Message::RibbonSlideOut(SlideOutMsg::OverSlideOut(true)))
            .on_exit(Message::RibbonSlideOut(SlideOutMsg::OverSlideOut(false))),
    )
}

/// The extra tools of `panel` in a box `width` wide: its tool groups, and
/// the xref fading row on Reference, the text layer list on Text or the
/// center layer list on Centerlines.
pub(super) fn extra_tools<'a>(
    ribbon: &Ribbon,
    panel: &'static PanelExtras,
    width: f32,
) -> Element<'a, Message> {
    let active = ribbon.lit_tool().as_deref();
    let inner = (width - 2.0 * PAD).max(CELL + SPLIT_W);
    let labelled = panel.more.len() > 1;
    let mut groups = column![].spacing(4);
    for group in &panel.more {
        if labelled {
            groups = groups.push(group_label(group));
        }
        groups = groups.push(tool_rows(&group.tools, panel.id, active, inner));
    }
    if let Some(special) = extra_special(ribbon, panel) {
        groups = groups.push(special);
    }
    container(groups).padding(PAD).width(Fill).into()
}

/// What `panel`'s extra tools show after their buttons: the xref fading
/// row on Reference, the transparency and plot style on Properties, the text
/// layer list on Text or the center layer list on Centerlines.
pub(super) fn extra_special<'a>(
    ribbon: &Ribbon,
    panel: &'static PanelExtras,
) -> Option<Element<'a, Message>> {
    match panel.layout {
        Layout::Grid => None,
        Layout::Reference => Some(fade_row(ribbon.xref_fade, panel.id)),
        Layout::Properties => Some(property_lists(ribbon)),
        Layout::TextLayer => Some(text_layers(ribbon)),
        Layout::TextEditorFormat => super::text_editor::format_more(),
        Layout::CenterLayer => Some(super::widgets::layer_combo(
            super::widgets::CENTER_LAYER_COMBO,
            &ribbon.center_layer,
            ribbon.center_layer_color(),
            false,
            super::widgets::tool_tip_text(
                &crate::tr!("ribbon-menu", "center-layer"),
                "CENTERLAYER",
            ),
        )),
    }
}

/// Transparency and plot style of the selected objects, or of new ones: the
/// same rows, and the same change, as in the Properties palette.
fn property_lists<'a>(ribbon: &Ribbon) -> Element<'a, Message> {
    let (plot_style, plot_styles) = &ribbon.plot_style;
    column![
        property_list(
            t!("Transparency").into_owned(),
            "transparency",
            &ribbon.transparency,
            crate::entities::properties::transparency_options(),
        ),
        property_list(
            t!("Plot style").into_owned(),
            "plot_style",
            plot_style,
            plot_styles.clone(),
        ),
    ]
    .spacing(4)
    .into()
}

/// One of them: its name and its list, grey when there is nothing to choose.
fn property_list<'a>(
    name: String,
    field: &'static str,
    current: &str,
    options: Vec<String>,
) -> Element<'a, Message> {
    use crate::ui::properties::{choice_label, PropMsg, VARIES_LABEL};
    let fixed = options.is_empty();
    let list = crate::ui::dropdown_list::pick_list(
        (current != VARIES_LABEL).then(|| current.to_string()),
        options,
        move |value: &String| choice_label(field, value),
    )
    .placeholder(VARIES_LABEL)
    .text_size(ui_text::UI)
    .width(Fill);
    let list: Element<'a, Message> = if fixed {
        crate::ui::kit::tooltip(
            list,
            t!("Plot style is locked to color in Color-Dependent (CTB) mode").into_owned(),
            tooltip::Position::Bottom,
        )
    } else {
        list.on_select(move |value| Message::Prop(PropMsg::GeomChoiceChanged { field, value }))
            .into()
    };
    column![
        text(name)
            .size(ui_text::UI)
            .style(|theme: &Theme| text::Style {
                color: Some(chrome::muted(theme)),
            }),
        list,
    ]
    .spacing(2)
    .into()
}

/// The layer new text goes on (TEXTLAYER): Use Current, or a layer of the
/// drawing, each with its colour.
fn text_layers<'a>(ribbon: &Ribbon) -> Element<'a, Message> {
    use crate::ui::dropdown_list::{DropdownList, DropdownRow};
    const SWATCH: f32 = 10.0;
    const ROW: f32 = 24.0;
    const MAX_H: f32 = 220.0;
    let current = ribbon.text_layer.clone();
    let entry = |value: String, label: String, color: Option<iced::Color>| {
        let on = value.eq_ignore_ascii_case(&current);
        let swatch: Element<'a, Message> = match color {
            Some(color) => container(Space::new())
                .width(SWATCH)
                .height(SWATCH)
                .style(move |theme: &Theme| container::Style {
                    background: Some(color.into()),
                    border: iced::Border {
                        color: chrome::border(theme),
                        width: crate::ui::icons::hairline(),
                        radius: 0.0.into(),
                    },
                    ..Default::default()
                })
                .into(),
            None => Space::new().width(SWATCH).height(SWATCH).into(),
        };
        let msg = Message::Ribbon(RibbonMsg::TextLayer(value));
        let item: Element<'a, Message> = button(
            row![swatch, text(label.clone()).size(ui_text::UI)]
                .spacing(6)
                .align_y(iced::Center),
        )
        .on_press(msg.clone())
        .style(move |theme: &Theme, status| {
            if on && !matches!(status, button::Status::Hovered) {
                tool_btn_style(theme, true, status)
            } else {
                crate::ui::kit::dropdown_row_style(theme, status)
            }
        })
        .width(Fill)
        .padding([3, 6])
        .into();
        (on, DropdownRow::item(item, label, msg))
    };
    let mut initial_selected: Option<usize> = None;
    let mut layers: Vec<DropdownRow<'a, Message>> =
        Vec::with_capacity(ribbon.layer_infos.len() + 1);
    let (on_cur, first) = entry(String::new(), t!("Use Current").into_owned(), None);
    if on_cur {
        initial_selected = Some(0);
    }
    layers.push(first);
    for info in &ribbon.layer_infos {
        let (on, row) = entry(info.name.clone(), info.name.clone(), Some(info.color));
        if on && initial_selected.is_none() {
            initial_selected = Some(layers.len());
        }
        layers.push(row);
    }
    let list_height = ((ribbon.layer_infos.len() + 1) as f32 * ROW).min(MAX_H);
    let title = row![
        make_icon(
            IconKind::Svg(include_bytes!("../../../../../assets/icons/underlay_layers.svg")),
            metrics::SMALL_ICON
        ),
        text(t!("Text Layer"))
            .size(ui_text::UI)
            .style(|theme: &Theme| text::Style {
                color: Some(chrome::muted(theme)),
            }),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let list =
        DropdownList::with_options(layers, Length::Fixed(list_height), Length::Fill, 1.0, 0.0)
            .selected(initial_selected)
            .on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
    column![title, list].spacing(4).into()
}

/// The name of a tool group, upper case, with a hairline after it.
fn group_label<'a>(group: &MoreGroup) -> Element<'a, Message> {
    let line = container(
        Space::new()
            .width(Fill)
            .height(crate::ui::icons::hairline()),
    )
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(chrome::border(theme))),
        ..Default::default()
    });
    row![
        text(t!(group.title).to_uppercase())
            .size(crate::ui::style::text::UI_SMALL)
            .style(|theme: &Theme| text::Style {
                color: Some(chrome::muted(theme)),
            }),
        line,
    ]
    .spacing(4)
    .align_y(iced::Center)
    .into()
}

/// `tools` as icon buttons in rows that wrap at `inner` px.
fn tool_rows<'a>(
    tools: &[MoreTool],
    panel_id: &'static str,
    active: Option<&str>,
    inner: f32,
) -> Element<'a, Message> {
    let mut rows: Vec<Element<'a, Message>> = Vec::new();
    let mut current: Vec<Element<'a, Message>> = Vec::new();
    let mut used = 0.0;
    for tool in tools {
        let width = if tool.options.is_empty() {
            CELL
        } else {
            CELL + SPLIT_W
        };
        let mut needed = if current.is_empty() {
            width
        } else {
            used + GAP + width
        };
        if needed > inner && !current.is_empty() {
            rows.push(row(std::mem::take(&mut current)).spacing(GAP).into());
            needed = width;
        }
        current.push(tool_button(tool, tool.is_active(active), panel_id));
        used = needed;
    }
    if !current.is_empty() {
        rows.push(row(current).spacing(GAP).into());
    }
    column(rows).spacing(GAP).into()
}

/// A slide-out tool; right-clicked, it offers to go on the Quick Access
/// Toolbar.
fn tool_button(tool: &MoreTool, active: bool, panel_id: &'static str) -> Element<'static, Message> {
    sized_tool_button(tool, active, panel_id, CELL)
}

/// [`tool_button`] `cell` px square, as a floating panel's band of extra
/// tools has them.
pub(super) fn sized_tool_button(
    tool: &MoreTool,
    active: bool,
    panel_id: &'static str,
    cell: f32,
) -> Element<'static, Message> {
    super::ribbon_menu::tool_target(
        Some(super::layout::QatItem::Command(tool.command().to_string())),
        slide_out_button(tool, active, panel_id, cell),
    )
}

fn slide_out_button(
    tool: &MoreTool,
    active: bool,
    panel_id: &'static str,
    cell: f32,
) -> Element<'static, Message> {
    let command = tool.command();
    let face = button(make_icon(tool.tool.icon, CELL_ICON))
        .on_press(Message::DropdownSelectItem {
            dropdown_id: panel_id,
            cmd: command,
        })
        .style(move |theme: &Theme, status| tool_btn_style(theme, active, status))
        .width(cell)
        .height(cell)
        .padding((cell - CELL_ICON) / 2.0);
    let tip = super::widgets::tool_tip_text(&crate::ui::popup::view_direction_popup::tool_label(tool.tool.id, tool.tool.label), command);
    let face: Element<'static, Message> =
        super::preview::tooltip(face, tip, command, tooltip::Position::Bottom, crate::ui::style::kit_metrics::TOOL_GAP);
    let face = keytips::anchor_with(|| keytips::item_anchor(panel_id, command), face);
    if tool.options.is_empty() {
        return face;
    }
    // The arrow opens the tool's submenu under itself.
    let arrow = button(container(icons::dropdown_arrow()).center(Fill))
        .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(command.to_string())))
        .style(move |theme: &Theme, status| tool_btn_style(theme, false, status))
        .width(SPLIT_W)
        .height(cell)
        .padding(2);
    row![face, PosReport::new(command, arrow)].into()
}

/// Xref fading on/off with its amount (XDWGFADECTL; the switch keeps the
/// amount as a negative value).
fn fade_row<'a>(fade: i32, panel_id: &'static str) -> Element<'a, Message> {
    let on = fade > 0;
    let switch = button(make_icon(
        IconKind::Svg(include_bytes!("../../../../../assets/icons/underlay_frames.svg")),
        16.0,
    ))
    .on_press(Message::Xref(XrefMsg::FadeToggle))
    .style(move |theme: &Theme, status| tool_btn_style(theme, on, status))
    .padding(3);
    let amount = fade.unsigned_abs().min(90) as u8;
    let switch = crate::ui::kit::tooltip(
        switch,
        super::widgets::tool_tip_text(&t!("Xref fading"), "XDWGFADECTL"),
        tooltip::Position::Bottom,
    );
    let switch = keytips::anchor_with(
        || keytips::item_anchor(panel_id, keytips::XREF_FADE),
        switch,
    );
    row![
        switch,
        keytips::label_anchor(
            || keytips::label_id(&keytips::item_anchor(panel_id, keytips::XREF_FADE)),
            text(t!("Xref fading")).size(ui_text::UI),
        ),
        iced::widget::slider(0..=90u8, amount, |v0| Message::Xref(XrefMsg::FadeSlide(v0)))
            .on_release(Message::Xref(XrefMsg::FadeCommit))
            .width(Fill),
        text(amount.to_string()).size(ui_text::UI).width(22),
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}

/// The footer: the pin (while the pointer is on the footer), the panel's
/// title with an up arrow that folds the slide-out away, and its dialog
/// launcher.
fn footer<'a>(hovered: bool, panel: &'static PanelExtras, pinned: bool) -> Element<'a, Message> {
    footer_bar(hovered, panel, pinned, false)
}

/// [`footer`] of the extra tools in a peek: no pin, and its title folds
/// them back into the peek's strip.
pub(super) fn peek_footer<'a>(panel: &'static PanelExtras) -> Element<'a, Message> {
    footer_bar(false, panel, false, true)
}

fn footer_bar<'a>(
    hovered: bool,
    panel: &'static PanelExtras,
    pinned: bool,
    peek: bool,
) -> Element<'a, Message> {
    const SIDE: f32 = 20.0;
    let key = panel.key;
    let pin: Element<'a, Message> = if hovered && !peek {
        button(icons::chrome(
            if pinned {
                icons::PIN
            } else {
                icons::PIN_ACTIVE
            },
            metrics::PIN_ICON,
        ))
        .on_press(Message::RibbonSlideOut(SlideOutMsg::TogglePin(key)))
        .style(|theme: &Theme, status| tool_btn_style(theme, false, status))
        .width(SIDE)
        .padding([1, 4])
        .into()
    } else {
        Space::new().width(SIDE).into()
    };
    // The title and its chevron in the footer's text colour.
    let title = button(
        row![
            text(t!(panel.title())).size(crate::ui::style::text::UI),
            icons::dropup_arrow()
        ]
        .spacing(4)
        .align_y(iced::Center),
    )
    .on_press(if peek {
        Message::Panels(PanelsMsg::ToggleRibbonDropdown(panel.id.to_string()))
    } else {
        Message::RibbonSlideOut(SlideOutMsg::Collapse(key))
    })
    .style(move |theme: &Theme, status| button::Style {
        text_color: if pinned {
            chrome::title_text(theme)
        } else {
            chrome::strong(theme)
        },
        ..tool_btn_style(theme, false, status)
    })
    .padding([0, 4]);
    let launcher = launcher(panel).unwrap_or_else(|| Space::new().width(SIDE).into());
    let bar = container(
        row![
            pin,
            Space::new().width(Fill),
            title,
            Space::new().width(Fill),
            launcher
        ]
        .align_y(iced::Center)
        .padding([0, 3]),
    )
    .center_y(FOOTER_H)
    .width(Fill)
    .style(move |theme: &Theme| container::Style {
        background: Some(Background::Color(if pinned {
            chrome::title_bar(theme)
        } else {
            chrome::hover(theme)
        })),
        ..Default::default()
    });
    mouse_area(bar)
        .on_enter(Message::RibbonSlideOut(SlideOutMsg::OverFooter(Some(key))))
        .on_exit(Message::RibbonSlideOut(SlideOutMsg::OverFooter(None)))
        .into()
}

/// The submenu of the split tool `tool`, under its arrow.
fn options_list<'a>(
    ribbon: &Ribbon,
    tool: &'static MoreTool,
    win: (f32, f32),
) -> Element<'a, Message> {
    use crate::ui::dropdown_list::{DropdownList, DropdownRow};
    let command = tool.command();
    let rows: Vec<DropdownRow<'a, Message>> = tool
        .options
        .iter()
        .map(|&(cmd, label)| {
            let translated = t!(label).into_owned();
            let msg = Message::DropdownSelectItem {
                dropdown_id: command,
                cmd,
            };
            let item = button(text(translated.clone()).size(ui_text::UI))
                .on_press(msg.clone())
                .style(crate::ui::kit::dropdown_row_style)
                .width(Fill)
                .height(OPTION_HEIGHT)
                .padding([3, 7]);
            let anchored = keytips::anchor_with(|| keytips::item_anchor(command, cmd), item);
            DropdownRow::item(anchored, translated, msg)
        })
        .collect();
    let dd_list = DropdownList::new(rows).on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
    let list = container(dd_list)
        .style(crate::ui::kit::menu::frame_style)
        .width(OPTIONS_W);
    let list = opaque(
        mouse_area(list)
            .on_enter(Message::RibbonSlideOut(SlideOutMsg::OverSubmenu(true)))
            .on_exit(Message::RibbonSlideOut(SlideOutMsg::OverSubmenu(false))),
    );
    let docked = panel_for_dropdown(command).is_some_and(|panel| ribbon.is_docked(panel.key));
    if let Some(anchor) = dropdown_bounds(command).filter(|_| docked) {
        return super::docked::place_at_arrow(list, anchor, OPTIONS_W, win);
    }
    let (align_right, h_pad, top) = ribbon.dd_anchor(command, OPTIONS_W, win.0);
    position_ribbon_dropdown(list, align_right, h_pad, top)
}

/// The open slide-out `id`, or a submenu of one of its tools over it. A
/// click elsewhere closes it.
pub(super) fn overlay<'a>(ribbon: &Ribbon, id: &str, win: (f32, f32)) -> Element<'a, Message> {
    let panel = panel_for_dropdown(id).expect("registered ribbon extension");
    let mut layers: Vec<Element<'a, Message>> = Vec::new();
    // A pinned slide-out shows on its own layer, and a peek shows the
    // extra tools inside itself.
    if ribbon.is_docked(panel.key) {
        if let Some(anchor) = dropdown_bounds(&super::docked::more_id(panel.key)) {
            layers.push(super::docked::place_at_arrow(
                slide_out(ribbon, panel, DOCKED_W, false),
                anchor,
                DOCKED_W,
                win,
            ));
        }
    } else if !ribbon.slide_out_pinned(panel.key) && ribbon.collapsed_open.is_none() {
        if let Some((left, top, width)) = slide_out_place(ribbon, panel) {
            layers.push(placed(
                slide_out(ribbon, panel, width, false),
                left,
                top,
                width,
                win,
            ));
        }
    }
    if let Some(tool) = panel
        .tools()
        .find(|tool| tool.command() == id && !tool.options.is_empty())
    {
        layers.push(options_list(ribbon, tool, win));
    }
    dropdown_backdrop(stack(layers).width(Fill).height(Fill).into())
}

#[cfg(test)]
mod tests {
    use super::extras::{DRAW_ID, MODIFY_ID};
    use super::parent_panel;

    #[test]
    fn a_pinned_slide_out_stays_and_collapsing_unpins_it() {
        use super::{Ribbon, SlideLook, SlideOutMsg};
        use iced::time::Instant;
        let mut ribbon = Ribbon::default();
        let now = Instant::now();
        ribbon.toggle_dropdown(DRAW_ID);
        assert_eq!(ribbon.slide_look("draw/Draw"), SlideLook::Open);

        // Pinning saves the pin and leaves the dropdown slot free.
        assert!(ribbon.on_slide_out(SlideOutMsg::TogglePin("draw/Draw"), now));
        assert_eq!(ribbon.slide_look("draw/Draw"), SlideLook::Pinned);
        assert!(ribbon.open_dropdown.is_none());
        // Another panel's slide-out opens beside it.
        ribbon.toggle_dropdown(MODIFY_ID);
        assert_eq!(ribbon.slide_look("draw/Modify"), SlideLook::Open);
        assert_eq!(ribbon.slide_look("draw/Draw"), SlideLook::Pinned);

        assert!(ribbon.on_slide_out(SlideOutMsg::Collapse("draw/Draw"), now));
        assert_eq!(ribbon.slide_look("draw/Draw"), SlideLook::Closed);
        // Collapsing an unpinned slide-out closes it, with nothing to save.
        assert!(!ribbon.on_slide_out(SlideOutMsg::Collapse("draw/Modify"), now));
        assert_eq!(ribbon.slide_look("draw/Modify"), SlideLook::Closed);
    }

    #[test]
    fn an_unpinned_slide_out_closes_after_the_pointer_leaves_it_and_its_panel() {
        use super::{Ribbon, SlideOutMsg};
        use iced::time::Instant;
        use std::time::Duration;
        let mut ribbon = Ribbon::default();
        let t0 = Instant::now();
        ribbon.toggle_dropdown(DRAW_ID);
        ribbon.on_slide_out(SlideOutMsg::EnterPanel("draw/Draw"), t0);
        // Crossing from the panel to the slide-out keeps it open.
        ribbon.on_slide_out(SlideOutMsg::LeavePanel("draw/Draw"), t0);
        ribbon.on_slide_out(SlideOutMsg::OverSlideOut(true), t0);
        ribbon.tick(t0 + Duration::from_secs(1));
        assert!(ribbon.open_dropdown.is_some());
        // Leaving both closes it after the delay.
        let t1 = t0 + Duration::from_secs(2);
        ribbon.on_slide_out(SlideOutMsg::OverSlideOut(false), t1);
        ribbon.tick(t1 + Duration::from_millis(100));
        assert!(ribbon.open_dropdown.is_some());
        ribbon.tick(t1 + Duration::from_millis(400));
        assert!(ribbon.open_dropdown.is_none());
        assert!(!ribbon.wants_tick());
    }

    #[test]
    fn extension_submenus_resolve_to_their_parent_panel() {
        assert_eq!(parent_panel("MULTIPOINT"), Some(DRAW_ID));
        assert_eq!(parent_panel("DRAWORDER_FRONT"), Some(MODIFY_ID));
        assert_eq!(parent_panel("unknown"), None);
    }
}
