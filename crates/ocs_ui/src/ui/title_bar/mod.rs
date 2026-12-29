//! The main window's title bar, drawn by the app over the ribbon: the logo
//! and the Quick Access Toolbar, the drawing's name, the search box and the
//! window buttons in one row. Its empty space moves the window, and a double
//! click maximizes or restores it.
//!
//! Windows and Linux open the window without a system frame and the app
//! draws the window buttons in the desktop's style and order (see
//! [`platform`]); macOS keeps its traffic lights over the bar. A tiling
//! window manager keeps the system's way.

pub mod geometry;
mod platform;
#[cfg(target_os = "windows")]
pub mod windows;

use platform::button_metrics;
pub use platform::{
    double_click, layout, tiling_desktop, Button, ButtonLayout, ButtonStyle, DoubleClick,
};

use iced::widget::{button, column, container, mouse_area, row, stack, text, Space};
use iced::window::Direction;
use iced::{mouse, Background, Color, Element, Fill, Length, Padding, Theme};

use crate::ui::message::Message;
use crate::ui::kit::{tooltip, TipPosition};
use crate::ui::style::{chrome, ribbon_metrics as metrics, text as ui_text};

/// Whether the app draws the main window's title bar: on Windows, Linux and
/// macOS, unless a tiling window manager arranges the windows, or Windows
/// runs the OpenGL backend.
pub fn drawn() -> bool {
    cfg!(any(
        target_os = "windows",
        target_os = "linux",
        target_os = "macos"
    )) && !tiling_desktop() && !windows_gl()
}

/// Windows on the OpenGL backend keeps the system frame: there a frameless
/// main window's picture is drawn lower than where the pointer is read, and
/// runs under the taskbar (#3880, #4645, #5050). Up to v2026.47, which
/// opened the window framed, these GPUs drew in place.
fn windows_gl() -> bool {
    #[cfg(target_os = "windows")]
    {
        crate::gpu_backend::active_gpu().backend.as_deref() == Some("gl")
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// The bar's height: on macOS that of a window's title, so the traffic
/// lights sit in its middle; on Windows that of the system's title bar, so
/// the window buttons match the system's.
pub fn bar_height() -> f32 {
    if cfg!(target_os = "macos") {
        metrics::TITLE_BAR_H_MAC
    } else if cfg!(target_os = "windows") {
        metrics::TITLE_BAR_H_WINDOWS
    } else {
        metrics::TITLE_BAR_H
    }
}

/// Whether the app draws resize edges of its own: without a system frame,
/// unless the system finds the edges itself (Windows, see [`windows`]).
pub fn app_draws_edges() -> bool {
    #[cfg(target_os = "windows")]
    let system_edges = windows::installed();
    #[cfg(not(target_os = "windows"))]
    let system_edges = false;
    frameless() && !system_edges
}

/// Whether the main window opens without a system frame: where the app draws
/// the title bar, except on macOS, which keeps the frame for its traffic
/// lights and its resizing.
pub fn frameless() -> bool {
    drawn() && !cfg!(target_os = "macos")
}

/// What the title bar and the window's resize edges ask for.
#[derive(Debug, Clone, Copy)]
pub enum TitleBarMsg {
    /// The empty space was pressed: moving the pointer now moves the window.
    Press,
    /// The pointer moved over the empty space.
    Move,
    /// The press ended without moving the window.
    Release,
    /// The maximize button.
    ToggleMaximize,
    /// Double click on the empty space: as the desktop does it.
    DoubleClick,
    Minimize,
    Close,
    /// An edge of a window without a frame was pressed: resize that way.
    Resize(Direction),
    /// The window is now maximized (or not).
    Maximized(bool),
}

/// The title bar: `start` (logo and toolbar), the drawing `name` with a dot
/// while it has unsaved changes, `search`, the Interface Settings button
/// (`settings`) and the window buttons.
/// `pressed`: its empty space is held down (see [`grab`]).
/// `room`: the widths around the name, which keep it in place.
#[allow(clippy::too_many_arguments)]
pub fn view<'a>(
    start: Element<'a, Message>,
    name: &str,
    dirty: bool,
    search: Element<'a, Message>,
    settings: Element<'a, Message>,
    room: Room,
    maximized: bool,
    pressed: bool,
) -> Element<'a, Message> {
    let mut title = row![].spacing(6).align_y(iced::Center);
    if dirty {
        title = title.push(
            text("●")
                .size(ui_text::UI_SMALL)
                .style(|theme: &Theme| text::Style {
                    color: Some(chrome::strong(theme)),
                }),
        );
    }
    title = title
        .push(
            text(name.to_owned())
                .size(ui_text::UI_LARGE)
                .wrapping(text::Wrapping::None)
                .ellipsis(text::Ellipsis::End)
                .style(|theme: &Theme| text::Style {
                    color: Some(chrome::strong(theme)),
                }),
        );

    // The name sits in the middle of the window, as far from both ends as
    // the wider of them reaches at rest. When it does not fit there it moves
    // to the middle of the room between the two ends. A collapsed search box
    // that opens for a moment then draws over the name instead of moving it.
    let buttons = layout();
    let title_w = {
        let font = iced::Font::default();
        let width = |s: &str| crate::ui::ribbon::text_width(s, ui_text::UI_LARGE, font);
        let dot = if dirty {
            crate::ui::ribbon::text_width("●", ui_text::UI_SMALL, font) + 6.0
        } else {
            0.0
        };
        dot + width(name) + 6.0 + width("— Open CAD Studio")
    };
    let (left, right) = room.sides(title_w);
    // Short of room, the product's name gives way whole, never as "— Op…".
    if !room.window.is_finite() || room.window - left - right >= title_w {
        title = title.push(
            text("— Open CAD Studio")
                .size(ui_text::UI_LARGE)
                .wrapping(text::Wrapping::None)
                .style(|theme: &Theme| text::Style {
                    color: Some(chrome::muted(theme)),
                }),
        );
    }
    // The clip holds the name between the ends: a container clips to its own
    // bounds, so it sits inside the padding, not around it.
    let name_layer =
        container(container(title).center_x(Fill).center_y(Fill).clip(true)).padding(Padding {
            left,
            right,
            ..Padding::ZERO
        });
    let grab = grab(Space::new().width(Fill).height(Fill), pressed);

    let bar = row![
        captions(buttons, &buttons.left, maximized, Side::Left),
        container(start).padding(Padding {
            left: leading_inset(),
            ..Padding::ZERO
        }),
        container(grab).width(Fill).height(Fill),
        container(search).padding(Padding {
            left: metrics::TITLE_BAR_PAD,
            right: metrics::TITLE_SETTINGS_GAP,
            ..Padding::ZERO
        }),
        container(settings).padding(Padding {
            right: metrics::TITLE_BAR_PAD,
            ..Padding::ZERO
        }),
        captions(buttons, &buttons.right, maximized, Side::Right),
    ]
    .align_y(iced::Center)
    .height(Length::Fixed(bar_height()));

    container(stack![name_layer, bar].height(Length::Fixed(bar_height())))
        .width(Fill)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::bar(theme))),
            ..Default::default()
        })
        .into()
}

/// Compact stroked icon ("dock back into main tab bar") on the 24-unit grid.
#[cfg(not(target_arch = "wasm32"))]
const DOCK_BACK_ICON: &str = "M4 5h16v14H4z M4 9h16 M12 16v-5 M9.5 13.5L12 11l2.5 2.5";

/// Single-row custom title bar for a detached drawing window: app logo on the
/// left, `[●] filename` centred, and a **Dock to Main Window** button beside
/// the platform-native window buttons on the right. Dragging the bar moves the
/// window (and drives `xdg-toplevel-drag-v1` on native Wayland so dropping onto
/// the main tab bar re-docks it seamlessly).
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
pub fn view_document<'a>(
    name: &str,
    dirty: bool,
    active: bool,
    maximized: bool,
    pressed: bool,
    tab_id: u64,
) -> Element<'a, Message> {
    let buttons = layout();
    let mut title = row![].spacing(6).align_y(iced::Center);
    if dirty {
        title = title.push(
            text("●")
                .size(ui_text::UI_SMALL)
                .style(|theme: &Theme| text::Style {
                    color: Some(chrome::strong(theme)),
                }),
        );
    }
    title = title.push(
        text(name.to_owned())
            .size(ui_text::UI_LARGE)
            .wrapping(text::Wrapping::None)
            .ellipsis(text::Ellipsis::End)
            .style(move |theme: &Theme| text::Style {
                color: Some(if active {
                    chrome::strong(theme)
                } else {
                    chrome::tab_text(theme)
                }),
            }),
    );

    let logo = container(crate::ui::icons::logo(true, 22.0, 16.0))
        .padding(Padding {
            left: leading_inset(),
            right: metrics::TITLE_BAR_PAD,
            ..Padding::ZERO
        })
        .center_y(Fill);

    let dock_back = {
        let (w, h, icon_size, radius) = match buttons.style {
            ButtonStyle::Windows => (metrics::CAPTION_W, bar_height(), metrics::CAPTION_ICON, 0.0),
            ButtonStyle::Adwaita => (
                metrics::ADWAITA_BUTTON,
                metrics::ADWAITA_BUTTON,
                metrics::ADWAITA_ICON,
                metrics::ADWAITA_BUTTON / 2.0,
            ),
            ButtonStyle::Breeze | ButtonStyle::System => (
                metrics::BREEZE_BUTTON,
                metrics::BREEZE_BUTTON,
                metrics::BREEZE_ICON,
                metrics::BREEZE_BUTTON / 2.0,
            ),
        };
        let btn = button(
            container(crate::ui::icons::line_icon(DOCK_BACK_ICON, icon_size)).center(Fill),
        )
        .on_press(Message::Tab(crate::ui::messages::TabMsg::Reattach {
            tab_id,
            insert_before: None,
        }))
        .width(Length::Fixed(w))
        .height(Length::Fixed(h))
        .padding(0)
        .style(move |theme: &Theme, status| {
            let lit = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let background = match buttons.style {
                ButtonStyle::Adwaita if lit => Some(chrome::border(theme)),
                ButtonStyle::Adwaita => Some(chrome::hover(theme)),
                _ if lit => Some(chrome::hover(theme)),
                _ => None,
            };
            button::Style {
                background: background.map(Background::Color),
                text_color: chrome::text(theme),
                border: iced::Border {
                    radius: radius.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        });
        tooltip(
            btn,
            crate::t!("Dock to Main Window").into_owned(),
            TipPosition::Bottom,
        )
    };

    let side_pad = (platform::group_width(buttons.style, buttons.right.len()) + 56.0)
        .max(platform::group_width(buttons.style, buttons.left.len()) + leading_inset() + 36.0);
    let name_layer =
        container(container(title).center_x(Fill).center_y(Fill).clip(true)).padding(Padding {
            left: side_pad,
            right: side_pad,
            ..Padding::ZERO
        });

    let grab_area = grab_by(Space::new().width(Fill).height(Fill), pressed, move |m| {
        Message::DocWindowTitleBar(tab_id, m)
    });

    let left_caps = captions_by(buttons, &buttons.left, maximized, Side::Left, move |m| {
        Message::DocWindowTitleBar(tab_id, m)
    });
    let right_caps = captions_by(buttons, &buttons.right, maximized, Side::Right, move |m| {
        Message::DocWindowTitleBar(tab_id, m)
    });

    let bar = row![
        left_caps,
        logo,
        container(grab_area).width(Fill).height(Fill),
        container(dock_back).padding(Padding {
            right: 4.0,
            ..Padding::ZERO
        }),
        right_caps,
    ]
    .align_y(iced::Center)
    .height(Length::Fixed(bar_height()));

    let accent_line = container(Space::new().width(Fill).height(if active { 2.0 } else { 1.0 }))
        .style(move |theme: &Theme| container::Style {
            background: Some(Background::Color(if active {
                theme.palette().primary.strong.color
            } else {
                chrome::border(theme)
            })),
            ..Default::default()
        });

    column![
        container(stack![name_layer, bar].height(Length::Fixed(bar_height())))
            .width(Fill)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(chrome::bar(theme))),
                ..Default::default()
            }),
        accent_line,
    ]
    .width(Fill)
    .into()
}

/// The empty space, title included, that moves the window. The move starts
/// once the pointer moves while `pressed`, so a double click stays one; only
/// then does it listen to moves, so hovering costs nothing.
fn grab<'a>(content: impl Into<Element<'a, Message>>, pressed: bool) -> Element<'a, Message> {
    grab_by(content, pressed, Message::TitleBar)
}

fn grab_by<'a>(
    content: impl Into<Element<'a, Message>>,
    pressed: bool,
    map: impl Fn(TitleBarMsg) -> Message + Copy + 'a,
) -> Element<'a, Message> {
    let mut grab = mouse_area(content)
        .on_press(map(TitleBarMsg::Press))
        .on_release(map(TitleBarMsg::Release))
        .on_double_click(map(TitleBarMsg::DoubleClick));
    if pressed {
        grab = grab
            .on_move(move |_| map(TitleBarMsg::Move))
            // A release outside the bar never reaches it: leaving ends the press.
            .on_exit(map(TitleBarMsg::Release));
    }
    grab.into()
}

/// The Windows and Adwaita icons, on the 24-unit grid of
/// [`crate::ui::icons::line_icon`].
const MINIMIZE: &str = "M5 12h14";
const MAXIMIZE: &str = "M5 5h14v14H5z";
const RESTORE: &str = "M5 8h11v11H5z M8 5h11v11h-3";
const CLOSE: &str = "M5 5l14 14M19 5L5 19";
/// GNOME's and KDE's, a little smaller in their round buttons.
const ROUND_MINIMIZE: &str = "M6 12h12";
const ROUND_MAXIMIZE: &str = "M6 6h12v12H6z";
const ROUND_RESTORE: &str = "M8 9h9v9H8z M10 6h8v8";
const ROUND_CLOSE: &str = "M6.5 6.5l11 11M17.5 6.5l-11 11";

/// The widths that decide where the drawing's name sits.
#[derive(Debug, Clone, Copy, Default)]
pub struct Room {
    /// The logo and the Quick Access Toolbar, as last laid out.
    pub start: f32,
    /// The search box at rest: the box, or its magnifier while collapsed,
    /// not the box a collapsed search opens for a moment.
    pub search: f32,
    /// The window's width.
    pub window: f32,
}

impl Room {
    /// How far a name `title_w` wide keeps from the left and the right end
    /// of the bar: the same on both sides, so it sits in the window's
    /// middle, while it fits there; else each end's own width, so it sits in
    /// the middle of the room between them.
    fn sides(self, title_w: f32) -> (f32, f32) {
        let (left, right) = sides(self.start, self.search);
        let ends = left.max(right);
        if self.window - 2.0 * ends >= title_w || !self.window.is_finite() {
            (ends, ends)
        } else {
            (left, right)
        }
    }
}

/// How far the name keeps from the left and the right end of the bar, with
/// a `start` (logo and toolbar or menus) and a `search` box this wide: each
/// end with its window buttons.
fn sides(start: f32, search: f32) -> (f32, f32) {
    let buttons = layout();
    let group = |n| platform::group_width(buttons.style, n);
    let left = group(buttons.left.len()) + leading_inset() + start;
    let right = search
        + 2.0 * metrics::TITLE_BAR_PAD
        + metrics::TITLE_SETTINGS_GAP
        + metrics::QAT_BUTTON
        + group(buttons.right.len());
    (
        left + metrics::TITLE_BAR_PAD,
        right + metrics::TITLE_BAR_PAD,
    )
}

/// The width left to the drawing's name in a window `window_w` wide, with a
/// `start` and a `search` box this wide: the room between the two ends, where
/// the name goes when the window's middle is short of it (see [`Room`]). The
/// search box and the menus give way when it runs short.
pub fn name_room(window_w: f32, start: f32, search: f32) -> f32 {
    let (left, right) = sides(start, search);
    window_w - left - right
}

/// The widest start (logo and toolbar or menus) beside which a bar
/// `window_w` wide still holds a `search` box this wide and the least of
/// the drawing's name, which then sits between the two.
pub fn start_room(window_w: f32, search: f32) -> f32 {
    let (left, right) = sides(0.0, search);
    window_w - left - right - metrics::TITLE_NAME_MIN
}

/// Which end of the bar a group of window buttons sits at.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

/// Room before the logo: the traffic lights on macOS, else a small margin.
fn leading_inset() -> f32 {
    if layout().style == ButtonStyle::System {
        metrics::TRAFFIC_LIGHTS_W
    } else {
        metrics::TITLE_BAR_PAD
    }
}

/// The width the window buttons and the inset before the logo take, for
/// the room left to the search box.
pub fn buttons_width() -> f32 {
    platform::buttons_width_of(layout())
}

/// A group of window buttons, `side` telling at which end its margin goes.
fn captions<'a>(
    layout: &ButtonLayout,
    buttons: &[Button],
    maximized: bool,
    side: Side,
) -> Element<'a, Message> {
    captions_by(layout, buttons, maximized, side, Message::TitleBar)
}

fn captions_by<'a>(
    layout: &ButtonLayout,
    buttons: &[Button],
    maximized: bool,
    side: Side,
    map: impl Fn(TitleBarMsg) -> Message + Copy + 'a,
) -> Element<'a, Message> {
    if buttons.is_empty() {
        return Space::new().width(0).height(0).into();
    }
    let (_, gap, margin) = button_metrics(layout.style);
    let group = buttons.iter().fold(
        row![].spacing(gap).align_y(iced::Center),
        |group, &which| group.push(caption_by(layout.style, which, maximized, map)),
    );
    let padding = match side {
        Side::Left => Padding {
            left: margin,
            ..Padding::ZERO
        },
        Side::Right => Padding {
            right: margin,
            ..Padding::ZERO
        },
    };
    container(group).padding(padding).into()
}

/// Stroked icons on the 24-unit grid of [`crate::ui::icons::line_icon`].
fn icon(style: ButtonStyle, button: Button, maximized: bool) -> &'static str {
    match (style, button, maximized) {
        // Breeze's chevrons and diamond.
        (ButtonStyle::Breeze, Button::Minimize, _) => "M7 10l5 5 5-5",
        (ButtonStyle::Breeze, Button::Maximize, false) => "M7 14l5-5 5 5",
        (ButtonStyle::Breeze, Button::Maximize, true) => "M12 6.5l5.5 5.5-5.5 5.5-5.5-5.5z",
        (ButtonStyle::Breeze, Button::Close, _) => ROUND_CLOSE,
        (ButtonStyle::Adwaita, Button::Minimize, _) => ROUND_MINIMIZE,
        (ButtonStyle::Adwaita, Button::Maximize, false) => ROUND_MAXIMIZE,
        (ButtonStyle::Adwaita, Button::Maximize, true) => ROUND_RESTORE,
        (ButtonStyle::Adwaita, Button::Close, _) => ROUND_CLOSE,
        (_, Button::Minimize, _) => MINIMIZE,
        (_, Button::Maximize, false) => MAXIMIZE,
        (_, Button::Maximize, true) => RESTORE,
        (_, Button::Close, _) => CLOSE,
    }
}

/// Whether the system reports the pointer over the maximize button (Windows
/// sends it there as a non-client button, see [`windows`]).
fn system_hover(button: Button) -> bool {
    #[cfg(target_os = "windows")]
    if button == Button::Maximize {
        return windows::maximize_hovered();
    }
    let _ = button;
    false
}

/// The hovered close button's background (Windows 11 and Breeze).
const CLOSE_RED: Color = Color::from_rgb(0.769, 0.169, 0.110);

/// One window button in the desktop's `style`.
fn caption_by<'a>(
    style: ButtonStyle,
    which: Button,
    maximized: bool,
    map: impl Fn(TitleBarMsg) -> Message + Copy + 'a,
) -> Element<'a, Message> {
    let (msg, tip) = match which {
        Button::Minimize => (TitleBarMsg::Minimize, crate::t!("Minimize")),
        Button::Maximize if maximized => (TitleBarMsg::ToggleMaximize, crate::t!("Restore Down")),
        Button::Maximize => (TitleBarMsg::ToggleMaximize, crate::t!("Maximize")),
        Button::Close => (TitleBarMsg::Close, crate::t!("Close")),
    };
    let close = which == Button::Close;
    let (w, h, icon_size, radius) = match style {
        ButtonStyle::Windows => (metrics::CAPTION_W, bar_height(), metrics::CAPTION_ICON, 0.0),
        ButtonStyle::Adwaita => (
            metrics::ADWAITA_BUTTON,
            metrics::ADWAITA_BUTTON,
            metrics::ADWAITA_ICON,
            metrics::ADWAITA_BUTTON / 2.0,
        ),
        ButtonStyle::Breeze | ButtonStyle::System => (
            metrics::BREEZE_BUTTON,
            metrics::BREEZE_BUTTON,
            metrics::BREEZE_ICON,
            metrics::BREEZE_BUTTON / 2.0,
        ),
    };
    let press = button(
        container(crate::ui::icons::line_icon(
            icon(style, which, maximized),
            icon_size,
        ))
        .center(Fill),
    )
    .on_press(map(msg))
    .width(Length::Fixed(w))
    .height(Length::Fixed(h))
    .padding(0)
    .style(move |theme: &Theme, status| {
        let lit = matches!(status, button::Status::Hovered | button::Status::Pressed)
            || system_hover(which);
        // Windows and Breeze light the close button red; Adwaita keeps its
        // round tint, a step darker under the pointer.
        let red = lit && close && style != ButtonStyle::Adwaita;
        let background = match style {
            ButtonStyle::Adwaita if lit => Some(chrome::border(theme)),
            ButtonStyle::Adwaita => Some(chrome::hover(theme)),
            // The system's close red, not the theme's danger colour: a
            // theme can make that white, which hides the light icon. (#4291)
            _ if red => Some(CLOSE_RED),
            _ if lit => Some(chrome::hover(theme)),
            _ => None,
        };
        button::Style {
            background: background.map(Background::Color),
            text_color: if red {
                Color::WHITE
            } else {
                chrome::text(theme)
            },
            border: iced::Border {
                radius: radius.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    });
    tooltip(press, tip.into_owned(), TipPosition::Bottom)
}

/// Only the parts of the title bar that move the window and the window
/// buttons, without a background: laid over a dialog's backdrop, which
/// covers the title bar, so the window can still be moved, minimized,
/// maximized and closed while the dialog is open.
pub fn controls<'a>(maximized: bool, pressed: bool) -> Element<'a, Message> {
    let buttons = layout();
    let bar = row![
        captions(buttons, &buttons.left, maximized, Side::Left),
        grab(Space::new().width(Fill).height(Fill), pressed),
        captions(buttons, &buttons.right, maximized, Side::Right),
    ]
    .align_y(iced::Center)
    .height(Length::Fixed(bar_height()));
    column![bar, Space::new().height(Fill)].into()
}

/// `content` inside the 1 px outline in the ribbon's dark hairline colour
/// that a window without a system frame has, so it stands apart from what
/// lies behind it (the main window when not maximized, a pallet's window of
/// its own), `line` wide: one physical pixel of that window
/// ([`crate::ui::style::kit_metrics::line`] for the main window). With
/// `line` 0 the outline is left out, but the widget tree keeps its shape, so
/// no widget below loses its state. While the window is `active` (it has
/// the focus) the outline is the accent colour.
pub fn window_outline<'a>(
    content: impl Into<Element<'a, Message>>,
    line: f32,
    active: bool,
) -> Element<'a, Message> {
    container(content)
        .padding(line)
        .style(move |theme: &Theme| container::Style {
            border: iced::Border {
                color: if active {
                    chrome::accent(theme)
                } else {
                    chrome::edge(theme)
                },
                width: line,
                radius: 0.0.into(),
            },
            ..Default::default()
        })
        .into()
}

/// `content` inside invisible edges and corners that resize the window,
/// for a window without a system frame (which has no edges of its own).
/// Without `enabled` (a maximized window) the edges are left out, but the
/// widget tree keeps its shape, so no widget below loses its state.
pub fn with_resize_edges<'a>(content: Element<'a, Message>, enabled: bool) -> Element<'a, Message> {
    with_resize_edges_by(content, enabled, |dir| {
        Message::TitleBar(TitleBarMsg::Resize(dir))
    })
}

/// [`with_resize_edges`] for any frameless window: a press on an edge sends
/// `resize(direction)` (a pallet's window of its own sends its own message).
pub fn with_resize_edges_by<'a>(
    content: Element<'a, Message>,
    enabled: bool,
    resize: impl Fn(Direction) -> Message,
) -> Element<'a, Message> {
    if !enabled {
        return stack![content, Space::new().width(0).height(0)].into();
    }
    let e = metrics::RESIZE_EDGE;
    let edge = |w: Length, h: Length, dir: Direction, cursor: mouse::Interaction| {
        mouse_area(Space::new().width(w).height(h))
            .on_press(resize(dir))
            .interaction(cursor)
    };
    let fixed = Length::Fixed(e);
    let ns = mouse::Interaction::ResizingVertically;
    let ew = mouse::Interaction::ResizingHorizontally;
    let nwse = mouse::Interaction::ResizingDiagonallyDown;
    let nesw = mouse::Interaction::ResizingDiagonallyUp;
    let top = row![
        edge(fixed, fixed, Direction::NorthWest, nwse),
        edge(Fill, fixed, Direction::North, ns),
        edge(fixed, fixed, Direction::NorthEast, nesw),
    ];
    let middle = row![
        edge(fixed, Fill, Direction::West, ew),
        Space::new().width(Fill).height(Fill),
        edge(fixed, Fill, Direction::East, ew),
    ]
    .height(Fill);
    let bottom = row![
        edge(fixed, fixed, Direction::SouthWest, nesw),
        edge(Fill, fixed, Direction::South, ns),
        edge(fixed, fixed, Direction::SouthEast, nwse),
    ];
    stack![content, column![top, middle, bottom]].into()
}
