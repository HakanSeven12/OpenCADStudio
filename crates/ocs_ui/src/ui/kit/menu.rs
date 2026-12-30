//! The one menu of the palette area: the palette strip's right-click and +
//! menus, the drawing-tab bar's ☰ menu and a tab's hover list of layouts.
//! Same item height, check marks, separators and colours everywhere.
//! The Customize window shows the same menu in its own look ([`Look`]).

use crate::ui::message::Message;
use crate::ui::style::{chrome, kit_metrics as km, panel_look as pl, text as ui_text};
use iced::widget::{column, container, mouse_area, row, text, Space};
use iced::{Background, Border, Element, Length, Theme};

/// How a menu looks: the palette area's square frame and full-width rows,
/// or a window's (the Customize window's) rounded frame, inset rounded
/// rows lit in the window's picked colour, an icon column and no
/// shortcuts. The window look takes the window's colours
/// ([`crate::ui::style::panel_look`]), as everything else in it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Look {
    #[default]
    Palette,
    Window,
}

impl Look {
    fn item_h(self) -> f32 {
        match self {
            Look::Palette => km::MENU_ITEM_H,
            Look::Window => km::MENU_ITEM_H_WINDOW,
        }
    }

    fn heading_h(self) -> f32 {
        match self {
            Look::Palette => km::MENU_ITEM_H,
            Look::Window => km::MENU_HEADING_H_WINDOW,
        }
    }

    fn separator_h(self) -> f32 {
        match self {
            Look::Palette => km::MENU_SEPARATOR_H,
            Look::Window => km::MENU_SEPARATOR_H_WINDOW,
        }
    }

    /// The frame's padding above and below its rows.
    fn pad_y(self) -> f32 {
        match self {
            Look::Palette => km::MENU_PAD_Y,
            Look::Window => km::MENU_PAD_WINDOW,
        }
    }

    /// The padding inside the frame (see [`inset`]).
    fn inset(self) -> iced::Padding {
        match self {
            Look::Palette => inset(km::MENU_PAD_Y),
            Look::Window => iced::Padding::new(km::MENU_PAD_WINDOW + km::line()),
        }
    }

    fn frame(self) -> fn(&Theme) -> container::Style {
        match self {
            Look::Palette => frame_style,
            Look::Window => frame_style_window,
        }
    }
}

/// The mark before an item's label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// No mark column content.
    None,
    /// A check mark when on (a toggle).
    Check(bool),
    /// A dot when on (one of a set of choices).
    Radio(bool),
}

/// One entry of a [`menu`].
pub enum Item {
    Action {
        mark: Mark,
        icon: Option<&'static [u8]>,
        label: String,
        /// Dirty dot after the label (an open drawing with unsaved changes).
        dirty: bool,
        /// `None` shows the item disabled.
        on_press: Option<Box<Message>>,
        /// A tooltip beside the item (why a disabled item is disabled).
        tip: Option<String>,
        /// A key that runs it too ("F2"), muted at the row's end.
        shortcut: Option<String>,
        /// It destroys something (Delete, Remove): drawn in the danger
        /// colour.
        danger: bool,
    },
    Separator,
    /// A muted caption over the items after it ("EXPAND BY").
    Heading(String),
    /// A row with a ▸ that opens `items` beside the menu: hovering or
    /// pressing it sends `on_open` (`None` shows it disabled); the owner
    /// keeps which one is `open`. See [`menu_with_submenus`].
    Submenu {
        label: String,
        icon: Option<&'static [u8]>,
        open: bool,
        on_open: Option<Box<Message>>,
        items: Vec<Item>,
    },
}

impl Item {
    /// A plain item.
    pub fn new(label: impl Into<String>, on_press: Message) -> Self {
        Item::Action {
            mark: Mark::None,
            icon: None,
            label: label.into(),
            dirty: false,
            on_press: Some(Box::new(on_press)),
            tip: None,
            shortcut: None,
            danger: false,
        }
    }

    /// A row opening `items` beside the menu; hovering or pressing it sends
    /// `on_open`.
    pub fn submenu(label: impl Into<String>, on_open: Message, items: Vec<Item>) -> Self {
        Item::Submenu {
            label: label.into(),
            icon: None,
            open: false,
            on_open: Some(Box::new(on_open)),
            items,
        }
    }

    /// The submenu shown open (its items beside the menu).
    pub fn open(mut self, on: bool) -> Self {
        if let Item::Submenu { open, .. } = &mut self {
            *open = on;
        }
        self
    }

    /// The item with `key` muted at its end.
    pub fn shortcut(mut self, key: impl Into<String>) -> Self {
        if let Item::Action { shortcut, .. } = &mut self {
            *shortcut = Some(key.into());
        }
        self
    }

    /// A greyed item that does nothing, with `reason` as its tooltip.
    pub fn disabled(label: impl Into<String>, reason: impl Into<String>) -> Self {
        Item::Action {
            mark: Mark::None,
            icon: None,
            label: label.into(),
            dirty: false,
            on_press: None,
            tip: Some(reason.into()),
            shortcut: None,
            danger: false,
        }
    }

    /// The item with `mark` before its label.
    pub fn mark(mut self, m: Mark) -> Self {
        if let Item::Action { mark, .. } = &mut self {
            *mark = m;
        }
        self
    }

    /// The item with an icon before its label.
    pub fn icon(mut self, art: &'static [u8]) -> Self {
        match &mut self {
            Item::Action { icon, .. } | Item::Submenu { icon, .. } => *icon = Some(art),
            _ => {}
        }
        self
    }

    /// The item greyed out and inert unless `on`.
    pub fn enabled(mut self, on: bool) -> Self {
        if !on {
            match &mut self {
                Item::Action { on_press, .. } => *on_press = None,
                Item::Submenu { on_open, open, .. } => {
                    *on_open = None;
                    *open = false;
                }
                _ => {}
            }
        }
        self
    }

    /// The item with `tip` beside it while the pointer rests on it.
    pub fn tip(mut self, text: impl Into<String>) -> Self {
        if let Item::Action { tip, .. } = &mut self {
            *tip = Some(text.into());
        }
        self
    }

    /// The item drawn as one that destroys something (Delete, Remove).
    pub fn danger(mut self, on: bool) -> Self {
        if let Item::Action { danger, .. } = &mut self {
            *danger = on;
        }
        self
    }

    /// The item with a dirty dot after its label.
    pub fn dirty(mut self, on: bool) -> Self {
        if let Item::Action { dirty, .. } = &mut self {
            *dirty = on;
        }
        self
    }
}

/// A small filled dot, `size` across, in `color`.
pub fn dot<'a>(size: f32, color: fn(&Theme) -> iced::Color) -> Element<'a, Message> {
    container(Space::new().width(size).height(size))
        .style(move |theme: &Theme| container::Style {
            background: Some(Background::Color(color(theme))),
            border: Border {
                radius: (size / 2.0).into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

fn mark_cell<'a>(mark: Mark) -> Element<'a, Message> {
    let inner: Element<'a, Message> = match mark {
        Mark::Check(true) => {
            crate::ui::icons::tinted(crate::ui::icons::CHECK, MARK_ICON, chrome::text)
        }
        Mark::Radio(true) => dot(RADIO_DOT, chrome::text),
        _ => Space::new().into(),
    };
    container(inner)
        .center_x(Length::Fixed(km::MENU_CHECK_W))
        .center_y(Length::Fixed(km::MENU_ITEM_H))
        .into()
}

/// Size of a check mark.
const MARK_ICON: f32 = 12.0;
/// Size of a radio dot.
const RADIO_DOT: f32 = 6.0;
/// Size of an item's icon.
const ITEM_ICON: f32 = 16.0;

/// One item as a row: mark, optional icon, label, optional dirty dot.
/// For a menu built by hand (one with rows of its own between the items);
/// [`menu`] builds the usual one.
pub fn entry<'a>(it: Item) -> Element<'a, Message> {
    entry_with(it, None, Look::Palette, true)
}

/// How much of the danger colour a lit danger row takes, in a window.
const DANGER_HOVER: f32 = 0.14;

/// The row of an item, pressable or not: lit while hovered (when it does
/// something), muted when not. Pressed through a `mouse_area`, not a
/// button: an `iced_aw::ContextMenu` rebuilds its overlay on every view
/// pass, and a button there loses its press before the release lands.
/// `on_enter` is sent when the pointer comes onto it (a menu with submenus
/// closes the open one so).
fn row_area<'a>(
    content: iced::widget::Row<'a, Message>,
    on_press: Option<Message>,
    on_enter: Option<Message>,
    lit: bool,
    tip: Option<String>,
    look: Look,
    danger: bool,
) -> Element<'a, Message> {
    let enabled = on_press.is_some();
    let style = move |hovered: bool| {
        move |theme: &Theme| match look {
            Look::Palette => container::Style {
                background: (lit || (hovered && enabled))
                    .then(|| Background::Color(chrome::hover(theme))),
                // A lit row takes the strong text: the plain text colour is
                // too faint on the hover surface in some themes (WCAG AA).
                text_color: Some(if enabled && danger {
                    chrome::danger(theme)
                } else if enabled && (lit || hovered) {
                    chrome::strong(theme)
                } else if enabled {
                    chrome::text(theme)
                } else {
                    chrome::muted(theme)
                }),
                ..Default::default()
            },
            Look::Window => container::Style {
                background: (lit || (hovered && enabled)).then(|| {
                    Background::Color(if danger {
                        pl::mix(pl::RAISED(), pl::DANGER(), DANGER_HOVER)
                    } else {
                        pl::SELECTED()
                    })
                }),
                text_color: Some(if !enabled {
                    pl::FAINT()
                } else if danger {
                    pl::DANGER()
                } else {
                    pl::TEXT()
                }),
                border: Border {
                    radius: km::MENU_ROW_RADIUS.into(),
                    ..Default::default()
                },
                ..Default::default()
            },
        }
    };
    let height = Length::Fixed(look.item_h());
    let body = |hovered: bool| {
        container(Space::new())
            .width(Length::Fill)
            .height(height)
            .style(style(hovered))
    };
    let pad = match look {
        Look::Palette => iced::Padding::ZERO.right(km::MENU_PAD_X),
        Look::Window => iced::Padding::ZERO
            .left(km::MENU_ROW_PAD_L)
            .right(km::MENU_ROW_PAD_R),
    };
    let face = container(content.height(height).padding(pad))
        .width(Length::Fill)
        .style(style(false));
    let mut area = mouse_area(iced::widget::stack![
        iced::widget::hover(body(false), body(true)),
        face
    ]);
    if let Some(m) = on_press {
        area = area
            .on_press(m)
            .interaction(iced::mouse::Interaction::Pointer);
    }
    if let Some(m) = on_enter {
        area = area.on_enter(m);
    }
    match tip {
        Some(tip) => crate::ui::kit::tooltip(area, tip, crate::ui::kit::TipPosition::Right),
        None => area.into(),
    }
}

/// What comes before a label: the palette look's mark column and icon; the
/// window look's one icon column (empty when only this item has no icon, so
/// the labels line up), which a tick or a dot takes over.
fn lead<'a>(
    look: Look,
    mark: Mark,
    icon: Option<&'static [u8]>,
    enabled: bool,
    danger: bool,
    icons: bool,
) -> iced::widget::Row<'a, Message> {
    match look {
        Look::Window if !icons => row![].align_y(iced::Center),
        Look::Palette => {
            let mut lead = row![mark_cell(mark)].align_y(iced::Center);
            if let Some(art) = icon {
                let tint = if danger { chrome::danger } else { chrome::text };
                lead = lead.push(
                    container(crate::ui::icons::tinted(art, ITEM_ICON, tint))
                        .padding(iced::Padding::ZERO.right(km::TOOL_GAP)),
                );
            }
            lead
        }
        Look::Window => {
            let inner: Element<'a, Message> = match (mark, icon) {
                (Mark::Check(true), _) => pl::ui_icon(
                    pl::art::CHECK,
                    ITEM_ICON,
                    if enabled { pl::ACCENT() } else { pl::FAINT() },
                ),
                (Mark::Radio(true), _) => dot(RADIO_DOT, |_: &Theme| pl::ACCENT()),
                (_, Some(art)) => pl::ui_icon(
                    art,
                    ITEM_ICON,
                    if !enabled {
                        pl::FAINT()
                    } else if danger {
                        pl::DANGER()
                    } else {
                        pl::MUTED()
                    },
                ),
                _ => Space::new().into(),
            };
            row![
                container(inner).center_x(Length::Fixed(km::MENU_ICON_COL)),
                Space::new().width(Length::Fixed(km::MENU_ICON_GAP)),
            ]
            .align_y(iced::Center)
        }
    }
}

/// [`entry`] in `look`, with `on_enter` sent when the pointer comes onto a
/// row.
/// `icons` is whether the menu keeps its icon column (see [`has_icons`]).
fn entry_with<'a>(
    it: Item,
    on_enter: Option<Message>,
    look: Look,
    icons: bool,
) -> Element<'a, Message> {
    match it {
        Item::Separator => {
            let line = container(Space::new().width(Length::Fill).height(km::line())).style(
                move |theme: &Theme| container::Style {
                    background: Some(Background::Color(match look {
                        Look::Palette => chrome::border(theme),
                        Look::Window => pl::BORDER(),
                    })),
                    ..Default::default()
                },
            );
            let inset = match look {
                Look::Palette => 0.0,
                Look::Window => km::MENU_SEP_INSET,
            };
            container(line)
                .padding(iced::Padding::ZERO.left(inset).right(inset))
                .center_y(Length::Fixed(look.separator_h()))
                .width(Length::Fill)
                .into()
        }
        Item::Heading(caption) => {
            let (caption, left) = match look {
                Look::Palette => (caption, km::MENU_CHECK_W),
                Look::Window => (caption.to_uppercase(), km::MENU_ROW_PAD_L),
            };
            container(
                text(caption)
                    .size(ui_text::UI_SMALL)
                    .line_height(ui_text::line())
                    .style(move |theme: &Theme| iced::widget::text::Style {
                        color: Some(match look {
                            Look::Palette => chrome::muted(theme),
                            Look::Window => pl::FAINT(),
                        }),
                    }),
            )
            .padding(iced::Padding::ZERO.left(left))
            .center_y(Length::Fixed(look.heading_h()))
            .width(Length::Fill)
            .into()
        }
        Item::Action {
            mark,
            icon,
            label,
            dirty,
            on_press,
            tip,
            shortcut,
            danger,
        } => {
            let mut content = lead(look, mark, icon, on_press.is_some(), danger, icons).push(
                text(label)
                    .size(ui_text::UI)
                    .line_height(ui_text::line())
                    .wrapping(iced::widget::text::Wrapping::None)
                    .width(Length::Fill),
            );
            if dirty {
                content = content.push(match look {
                    Look::Palette => dot(km::DIRTY_DOT, chrome::text),
                    Look::Window => dot(km::DIRTY_DOT, |_: &Theme| pl::TEXT()),
                });
            }
            // A window's menus show no keys.
            if let (Some(key), Look::Palette) = (shortcut, look) {
                content = content.push(
                    container(
                        text(key)
                            .size(ui_text::UI)
                            .line_height(ui_text::line())
                            .wrapping(iced::widget::text::Wrapping::None)
                            .style(|theme: &Theme| iced::widget::text::Style {
                                color: Some(chrome::muted(theme)),
                            }),
                    )
                    .padding(iced::Padding::ZERO.left(km::MENU_PAD_X)),
                );
            }
            row_area(content, on_press.map(|m| *m), on_enter, false, tip, look, danger)
        }
        Item::Submenu {
            label,
            icon,
            open,
            on_open,
            ..
        } => {
            let content = lead(look, Mark::None, icon, on_open.is_some(), false, icons)
                .push(
                    text(label)
                        .size(ui_text::UI)
                        .line_height(ui_text::line())
                        .wrapping(iced::widget::text::Wrapping::None)
                        .width(Length::Fill),
                )
                .push(crate::ui::icons::themed_arrow_right(km::CARET));
            let open_msg = on_open.map(|m| *m);
            row_area(content, open_msg.clone(), open_msg, open, None, look, false)
        }
    }
}

/// The menu: its items in a raised frame as wide as its longest item
/// (see [`width`]).
/// The padding inside a menu frame: `pad_y` above and below, and the
/// border's width all round, so a lit row stops inside the border and the
/// border stays on top of it.
pub fn inset(pad_y: f32) -> iced::Padding {
    let line = km::line();
    iced::Padding {
        top: pad_y + line,
        bottom: pad_y + line,
        left: line,
        right: line,
    }
}

/// `frame` with the plain arrow wherever it names no cursor of its own: a
/// greyed row, a separator, the edge. Without one the pointer counts as not
/// over the menu there, and what is under it (the drawing's crosshair)
/// answers instead.
pub fn keep_pointer<'a>(frame: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    mouse_area(frame)
        .interaction(iced::mouse::Interaction::Idle)
        .into()
}

pub fn view<'a>(items: Vec<Item>) -> Element<'a, Message> {
    view_at_least(items, 0.0)
}

/// [`view`] in `look`, at least `min_width` wide.
pub fn view_look<'a>(items: Vec<Item>, min_width: f32, look: Look) -> Element<'a, Message> {
    let width = width_look(&items, look).max(min_width);
    let icons = has_icons(&items);
    keep_pointer(
        container(
            column(
                items
                    .into_iter()
                    .map(|it| entry_with(it, None, look, icons)),
            )
            .width(Length::Fill),
        )
        .width(Length::Fixed(width))
        .padding(look.inset())
        .style(look.frame()),
    )
}

/// A context menu of `items` with its top-left corner at `at`, in an area
/// `area` big (the window or workspace it opens over), over a catcher that
/// sends `close` on a press anywhere else and takes that press. It opens to
/// the left of `at` when it would cross the area's right edge, and stays
/// inside the area.
pub fn popup_at<'a>(
    items: Vec<Item>,
    at: iced::Point,
    area: iced::Size,
    close: Message,
) -> Element<'a, Message> {
    popup_at_look(items, at, area, close, Look::Palette)
}

/// [`popup_at`] in `look`.
pub fn popup_at_look<'a>(
    mut items: Vec<Item>,
    at: iced::Point,
    area: iced::Size,
    close: Message,
    look: Look,
) -> Element<'a, Message> {
    let (w, h) = (
        popup_width_look(&items, area.height, look),
        height_look(&items, look),
    );
    let x = if at.x + w <= area.width {
        at.x
    } else {
        at.x - w
    };
    let x = x.clamp(0.0, (area.width - w).max(0.0));
    let y = at.y.min(area.height - h).max(0.0);
    let beside = open_submenu(&mut items, iced::Point::new(x, y), w, area, look);
    let catcher = mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
        .on_press(close.clone())
        .on_right_press(close);
    // Taller than the area (a high UI scale, a short window): it scrolls
    // instead of running off the bottom (#4893). The bar has a gutter of
    // its own inside the frame, beside the items rather than over them, so
    // a lit row stops at the bar (#5394), and its thumb fills the gutter
    // as the Layer Manager's does (#5393).
    let body: Element<'a, Message> = if scrolls(&items, area.height, look) {
        let icons = has_icons(&items);
        let rows = items.into_iter().map(|it| entry_with(it, None, look, icons));
        let list = iced::widget::scrollable(column(rows).width(Length::Fill))
        .direction(iced::widget::scrollable::Direction::Vertical(
            iced::widget::scrollable::Scrollbar::new()
                .width(km::SCROLLBAR_W)
                .scroller_width(km::SCROLLBAR_W)
                .margin(0)
                .spacing(0),
        ))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(super::scroll_style);
        container(list)
            .width(Length::Fixed(w))
            .height(Length::Fixed(area.height))
            .padding(look.inset())
            .style(look.frame())
            .into()
    } else {
        view_look(items, 0.0, look)
    };
    // The scrolling frame has a gutter beside its rows (#5393).
    let menu = container(keep_pointer(body))
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(iced::Padding::ZERO.top(y).left(x));
    iced::widget::stack![catcher, menu].push(beside).into()
}

/// The items of the open submenu of a menu `w` wide at `at`, taken out and
/// shown beside its row: to the right, or to the left when it would cross the area's edge.
fn open_submenu<'a>(
    items: &mut [Item],
    at: iced::Point,
    w: f32,
    area: iced::Size,
    look: Look,
) -> Option<Element<'a, Message>> {
    let mut top = at.y;
    let items = items.iter_mut().find_map(|it| match it {
        Item::Submenu {
            open: true, items, ..
        } => Some(std::mem::take(items)),
        it => {
            top += item_height(it, look);
            None
        }
    })?;
    let own = width_look(&items, look);
    let x = if at.x + w + own <= area.width {
        at.x + w
    } else {
        at.x - own
    };
    let y = top.min(area.height - height_look(&items, look)).max(0.0);
    let list = mouse_area(view_look(items, 0.0, look)).interaction(iced::mouse::Interaction::Idle);
    let placed = container(list)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(iced::Padding::ZERO.top(y).left(x.max(0.0)));
    Some(placed.into())
}

/// Whether a [`popup_at`] menu of `items` scrolls in an area `area_h` tall.
fn scrolls(items: &[Item], area_h: f32, look: Look) -> bool {
    height_look(items, look) > area_h && area_h > 0.0
}

/// Width of a [`popup_at`] menu of `items` in an area `area_h` tall: its
/// [`width`], plus the scrollbar's gutter when it scrolls.
pub fn popup_width(items: &[Item], area_h: f32) -> f32 {
    popup_width_look(items, area_h, Look::Palette)
}

/// [`popup_width`] in `look`.
pub fn popup_width_look(items: &[Item], area_h: f32, look: Look) -> f32 {
    width_look(items, look)
        + if scrolls(items, area_h, look) {
            km::SCROLLBAR_W
        } else {
            0.0
        }
}

/// [`view`], at least `min_width` wide.
pub fn view_at_least<'a>(items: Vec<Item>, min_width: f32) -> Element<'a, Message> {
    view_look(items, min_width, Look::Palette)
}

/// A menu whose submenu rows open their items beside it: the open one's
/// items hang from its row, and the menu keeps the width of its widest
/// submenu either way (near the window edge the overlay is moved in to fit,
/// and a width that changed with the submenu moved it out from under the
/// pointer, #2258). Coming onto any other row sends `close`.
pub fn with_submenus<'a>(items: Vec<Item>, close: Message) -> Element<'a, Message> {
    with_submenus_within(items, close, f32::INFINITY)
}

/// [`with_submenus`] with `room` px from the menu's top to the bottom of
/// the area it opens in: a submenu too long to hang from its row moves up,
/// and one taller than the room scrolls.
pub fn with_submenus_within<'a>(
    items: Vec<Item>,
    close: Message,
    room: f32,
) -> Element<'a, Message> {
    with_submenus_nested(items, vec![close], room)
}

/// [`with_submenus_within`] whose submenus may hold submenus of their own:
/// `closes[n]` is what coming onto a plain row of level `n` sends (it shuts
/// the submenu open below that level); deeper levels send the last one.
pub fn with_submenus_nested<'a>(
    items: Vec<Item>,
    mut closes: Vec<Message>,
    room: f32,
) -> Element<'a, Message> {
    let close = if closes.len() > 1 {
        closes.remove(0)
    } else {
        closes.first().cloned().unwrap_or(Message::Noop)
    };
    let main_w = width(&items);
    let main_h = height(&items);
    let flyout_w = items
        .iter()
        .filter_map(|it| match it {
            Item::Submenu { items, .. } => Some(width(items)),
            _ => None,
        })
        .fold(0.0_f32, f32::max);
    // Where the open submenu's row starts, and its items.
    let mut top = km::MENU_PAD_Y + km::LINE;
    let mut flyout: Option<(f32, Vec<Item>)> = None;
    let mut rows: Vec<Element<'a, Message>> = Vec::new();
    for it in items {
        let h = item_height(&it, Look::Palette);
        match it {
            Item::Submenu {
                label,
                icon,
                open,
                on_open,
                items,
            } => {
                if open && on_open.is_some() {
                    flyout = Some((top, items));
                }
                rows.push(entry_with(
                    Item::Submenu {
                        label,
                        icon,
                        open,
                        on_open,
                        items: Vec::new(),
                    },
                    None,
                    Look::Palette,
                    true,
                ));
            }
            it @ Item::Action { .. } => {
                rows.push(entry_with(it, Some(close.clone()), Look::Palette, true))
            }
            it => rows.push(entry_with(it, None, Look::Palette, true)),
        }
        top += h;
    }
    let main = container(column(rows).width(Length::Fill))
        .width(Length::Fixed(main_w))
        .padding(inset(km::MENU_PAD_Y))
        .style(frame_style);
    let side: Element<'a, Message> = match flyout {
        Some((at, items)) => {
            let tall = height(&items);
            let top = flyout_top(at, main_h, tall, room);
            let nested = items.iter().any(|it| matches!(it, Item::Submenu { .. }));
            let list: Element<'a, Message> = if nested {
                with_submenus_nested(items, closes, room - top)
            } else if tall > room {
                iced::widget::scrollable(view(items))
                    .height(Length::Fixed(room))
                    .into()
            } else {
                view(items)
            };
            column![Space::new().height(Length::Fixed(top)), list].into()
        }
        None => Space::new().width(Length::Fixed(flyout_w)).into(),
    };
    row![keep_pointer(main), side]
        .align_y(iced::alignment::Vertical::Top)
        .into()
}

/// How wide the submenus beside a menu of `items` reach: the widest
/// submenu, and beside it the open one's own, level after level.
pub fn flyout_width(items: &[Item]) -> f32 {
    let widest = items
        .iter()
        .filter_map(|it| match it {
            Item::Submenu { items, .. } => Some(width(items)),
            _ => None,
        })
        .fold(0.0_f32, f32::max);
    let deeper = items
        .iter()
        .find_map(|it| match it {
            Item::Submenu {
                items, open: true, ..
            } => Some(flyout_width(items)),
            _ => None,
        })
        .unwrap_or(0.0);
    widest + deeper
}

/// The rows a menu shows at most in `room` px of height.
pub fn rows_within(room: f32) -> usize {
    ((room - 2.0 * km::MENU_PAD_Y - 2.0 * km::LINE) / km::MENU_ITEM_H)
        .floor()
        .max(3.0) as usize
}

/// A list longer than `max` rows shows its first ones, a separator and a
/// `more` submenu with the rest.
pub fn with_more(mut items: Vec<Item>, max: usize, more: &str) -> Vec<Item> {
    let max = max.max(3);
    if items.len() <= max {
        return items;
    }
    let rest = items.split_off(max - 2);
    items.push(Item::Separator);
    items.push(Item::submenu(more.to_string(), Message::Noop, rest));
    items
}

/// The submenus of `items`, at every depth, cut by [`with_more`] to the
/// rows that fit where [`with_submenus_nested`] puts them; `room` is from
/// the top of `items` to the bottom of the area.
pub fn fit_submenus(items: &mut [Item], room: f32, more: &str) {
    let main_h = height(items);
    let mut at = km::MENU_PAD_Y + km::LINE;
    for it in items {
        let h = item_height(it, Look::Palette);
        if let Item::Submenu { items, .. } = it {
            *items = with_more(std::mem::take(items), rows_within(room), more);
            let top = flyout_top(at, main_h, height(items), room);
            fit_submenus(items, room - top, more);
        }
        at += h;
    }
}

/// How far below its menu's top a submenu `tall` px high starts, whose row
/// is `at` px down a menu `main_h` px high: its first item level with the
/// row, raised as far as it must to end within the menu (a taller pair
/// would move the whole menu when the popup keeps it on screen) and within
/// `room`.
fn flyout_top(at: f32, main_h: f32, tall: f32, room: f32) -> f32 {
    (at - km::MENU_PAD_Y - km::LINE)
        .min((main_h - tall).max(0.0))
        .min(room - tall)
        .max(0.0)
}

/// Each submenu of `items`, at every depth, opens with `on_open(level,
/// index)` and is open when `open` names it: `open[level]` is the index of
/// the open submenu's row at that level.
pub fn wire(items: &mut [Item], open: &[usize], on_open: &dyn Fn(usize, usize) -> Message) {
    fn walk(
        items: &mut [Item],
        level: usize,
        open: &[usize],
        on_open: &dyn Fn(usize, usize) -> Message,
    ) {
        for (index, it) in items.iter_mut().enumerate() {
            if let Item::Submenu {
                open: shown,
                on_open: message,
                items,
                ..
            } = it
            {
                if message.is_none() {
                    continue;
                }
                *message = Some(Box::new(on_open(level, index)));
                *shown = open.get(level) == Some(&index);
                if *shown {
                    walk(items, level + 1, open, on_open);
                }
            }
        }
    }
    walk(items, 0, open, on_open);
}

/// How many levels of submenus `items` hold below them.
pub fn depth(items: &[Item]) -> usize {
    items
        .iter()
        .filter_map(|it| match it {
            Item::Submenu { items, .. } => Some(1 + depth(items)),
            _ => None,
        })
        .max()
        .unwrap_or(0)
}

/// Height of one item's row in `look`.
fn item_height(it: &Item, look: Look) -> f32 {
    match it {
        Item::Separator => look.separator_h(),
        Item::Heading(_) => look.heading_h(),
        _ => look.item_h(),
    }
}

/// Width of a menu holding `items`: its longest item — the mark column,
/// the icon, the label as the UI font measures it, a dirty dot — plus the
/// right padding and the frame's border.
pub fn width(items: &[Item]) -> f32 {
    width_look(items, Look::Palette)
}

/// Whether a row of `items` has an icon or can be ticked: a window's menu
/// has its icon column then, for all its rows.
fn has_icons(items: &[Item]) -> bool {
    items.iter().any(|it| match it {
        Item::Action { mark, icon, .. } => icon.is_some() || *mark != Mark::None,
        Item::Submenu { icon, .. } => icon.is_some(),
        _ => false,
    })
}

/// [`width`] in `look`. A window's menu has one icon column when any item
/// has an icon, no shortcuts, its frame's padding, and a least width.
pub fn width_look(items: &[Item], look: Look) -> f32 {
    let measure = |label: &str| crate::ui::style::text_metrics::width(label, ui_text::UI, false).ceil();
    let dot = |dirty: bool| {
        if dirty {
            km::TAB_INNER_GAP + km::DIRTY_DOT
        } else {
            0.0
        }
    };
    if look == Look::Window {
        let column = if has_icons(items) {
            km::MENU_ICON_COL + km::MENU_ICON_GAP
        } else {
            0.0
        };
        let lead = km::MENU_ROW_PAD_L + column;
        let widest = items
            .iter()
            .filter_map(|it| match it {
                Item::Separator => None,
                Item::Heading(caption) => Some(
                    km::MENU_ROW_PAD_L
                        + crate::ui::style::text_metrics::width(
                            &caption.to_uppercase(),
                            ui_text::UI_SMALL,
                            false,
                        )
                        .ceil(),
                ),
                Item::Action { label, dirty, .. } => Some(lead + measure(label) + dot(*dirty)),
                Item::Submenu { label, .. } => {
                    Some(lead + measure(label) + km::TOOL_GAP + km::CARET)
                }
            })
            .fold(0.0_f32, f32::max);
        let frame = 2.0 * (km::MENU_PAD_WINDOW + km::LINE);
        return (widest + km::MENU_ROW_PAD_R + frame)
            .ceil()
            .max(km::MENU_MIN_W_WINDOW);
    }
    let icon_w = |icon: &Option<&'static [u8]>| {
        if icon.is_some() {
            ITEM_ICON + km::TOOL_GAP
        } else {
            0.0
        }
    };
    let widest = items
        .iter()
        .filter_map(|it| match it {
            Item::Separator => None,
            Item::Heading(caption) => Some(
                km::MENU_CHECK_W
                    + crate::ui::style::text_metrics::width(caption, ui_text::UI_SMALL, false)
                        .ceil(),
            ),
            Item::Action {
                icon,
                label,
                dirty,
                shortcut,
                ..
            } => {
                let key = shortcut
                    .as_deref()
                    .map_or(0.0, |key| km::MENU_PAD_X + measure(key));
                Some(km::MENU_CHECK_W + icon_w(icon) + measure(label) + dot(*dirty) + key)
            }
            Item::Submenu { icon, label, .. } => Some(
                km::MENU_CHECK_W + icon_w(icon) + measure(label) + km::TOOL_GAP + km::CARET,
            ),
        })
        .fold(0.0_f32, f32::max);
    (widest + km::MENU_PAD_X + 2.0 * km::LINE).ceil()
}

/// Height of a menu holding `items`, for keeping it on screen.
pub fn height(items: &[Item]) -> f32 {
    height_look(items, Look::Palette)
}

/// [`height`] in `look`.
pub fn height_look(items: &[Item], look: Look) -> f32 {
    2.0 * look.pad_y()
        + 2.0 * km::LINE
        + items.iter().map(|it| item_height(it, look)).sum::<f32>()
}

/// A window's menu frame: the raised surface, a 1 px border, rounded, with
/// a soft shadow.
pub fn frame_style_window(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(pl::RAISED())),
        text_color: Some(pl::TEXT()),
        border: Border {
            color: pl::BORDER(),
            width: km::line(),
            radius: km::MENU_RADIUS_WINDOW.into(),
        },
        shadow: iced::Shadow {
            color: iced::Color::BLACK.scale_alpha(if pl::is_dark() {
                WINDOW_SHADOW_ALPHA_DARK
            } else {
                WINDOW_SHADOW_ALPHA_LIGHT
            }),
            offset: iced::Vector::new(0.0, WINDOW_SHADOW_Y),
            blur_radius: WINDOW_SHADOW_BLUR,
        },
        ..Default::default()
    }
}

/// A window's menu shadow: stronger in a dark theme.
const WINDOW_SHADOW_ALPHA_DARK: f32 = 0.45;
const WINDOW_SHADOW_ALPHA_LIGHT: f32 = 0.16;
const WINDOW_SHADOW_Y: f32 = 8.0;
const WINDOW_SHADOW_BLUR: f32 = 24.0;

/// The menu frame: the surface with a 1 px edge, no rounding.
pub fn frame_style(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(chrome::surface(theme))),
        text_color: Some(chrome::text(theme)),
        border: Border {
            color: chrome::edge(theme),
            width: km::line(),
            radius: 0.0.into(),
        },
        shadow: iced::Shadow {
            color: iced::Color::BLACK.scale_alpha(MENU_SHADOW_ALPHA),
            offset: iced::Vector::new(0.0, MENU_SHADOW_Y),
            blur_radius: MENU_SHADOW_BLUR,
        },
        ..Default::default()
    }
}

/// The menu's drop shadow.
const MENU_SHADOW_ALPHA: f32 = 0.35;
const MENU_SHADOW_Y: f32 = 2.0;
const MENU_SHADOW_BLUR: f32 = 8.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn height_counts_items_and_separators() {
        let items = vec![
            Item::new("A", Message::Noop),
            Item::Separator,
            Item::new("B", Message::Noop).mark(Mark::Check(true)),
        ];
        assert_eq!(
            height(&items),
            2.0 * km::MENU_PAD_Y + 2.0 * km::LINE + 2.0 * km::MENU_ITEM_H + km::MENU_SEPARATOR_H
        );
    }

    #[test]
    fn a_menu_is_as_wide_as_its_longest_item() {
        let short = vec![Item::new("Start", Message::Noop)];
        let long = vec![
            Item::new("Start", Message::Noop),
            Item::Separator,
            Item::new("Tabs above the palettes", Message::Noop),
        ];
        let label =
            crate::ui::style::text_metrics::width("Tabs above the palettes", ui_text::UI, false)
                .ceil();
        assert!(width(&long) > width(&short));
        assert_eq!(
            width(&long),
            (km::MENU_CHECK_W + label + km::MENU_PAD_X + 2.0 * km::LINE).ceil()
        );
        // An icon and a dirty dot add their room.
        let more = vec![Item::new("Tabs above the palettes", Message::Noop)
            .icon(crate::ui::icons::PLUS)
            .dirty(true)];
        assert!(width(&more) > width(&long));
    }

    #[test]
    fn a_shortcut_and_a_submenu_caret_add_their_room() {
        let plain = vec![Item::new("Rename", Message::Noop)];
        let keyed = vec![Item::new("Rename", Message::Noop).shortcut("F2")];
        assert!(width(&keyed) > width(&plain));
        let sub = vec![Item::submenu(
            "Rename",
            Message::Noop,
            vec![Item::new("A", Message::Noop)],
        )];
        assert!(width(&sub) > width(&plain));
        assert_eq!(height(&sub), height(&plain));
    }

    /// The pointer `menu` shows with the mouse at `y`, over its rows.
    fn pointer_at(mut menu: Element<'_, Message>, y: f32) -> iced::mouse::Interaction {
        use iced::advanced::{layout, renderer::Headless, widget::Tree, Layout};
        let renderer = iced::futures::executor::block_on(iced::Renderer::new(
            Default::default(),
            Some("tiny-skia"),
        ))
        .expect("the software renderer");
        let area = iced::Size::new(600.0, 600.0);
        let mut tree = Tree::new(&menu);
        // The children's trees come from `diff`, not from `Tree::new`.
        menu.as_widget_mut().diff(&mut tree);
        let node = menu.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(iced::Size::ZERO, area),
        );
        menu.as_widget().mouse_interaction(
            &tree,
            Layout::new(&node),
            iced::mouse::Cursor::Available(iced::Point::new(20.0, y)),
            &iced::Rectangle::with_size(area),
            &renderer,
        )
    }

    /// Without a pointer of its own there, the menu counts as not under the
    /// mouse and the drawing's crosshair shows through it.
    #[test]
    fn a_menu_keeps_the_pointer_over_greyed_rows_and_separators() {
        use iced::mouse::Interaction::{Idle, None as Through, Pointer};
        let items = || {
            vec![
                Item::new("Save All", Message::Noop),
                Item::Separator,
                Item::new("Copy Full File Path", Message::Noop).enabled(false),
            ]
        };
        let top = km::MENU_PAD_Y + km::line();
        let action = top + km::MENU_ITEM_H * 0.5;
        let separator = top + km::MENU_ITEM_H + km::MENU_SEPARATOR_H * 0.5;
        let greyed = top + km::MENU_ITEM_H * 1.5 + km::MENU_SEPARATOR_H;
        let menus: [fn(Vec<Item>) -> Element<'static, Message>; 2] =
            [view, |items| with_submenus(items, Message::Noop)];
        for menu in menus {
            assert_eq!(pointer_at(menu(items()), action), Pointer);
            assert_eq!(pointer_at(menu(items()), separator), Idle);
            assert_eq!(pointer_at(menu(items()), greyed), Idle);
            assert_eq!(pointer_at(menu(items()), height(&items()) + 5.0), Through);
        }
    }

    #[test]
    fn a_disabled_submenu_is_closed_and_inert() {
        let item = Item::submenu("Change", Message::Noop, Vec::new())
            .open(true)
            .enabled(false);
        assert!(matches!(
            item,
            Item::Submenu {
                open: false,
                on_open: None,
                ..
            }
        ));
    }
}
