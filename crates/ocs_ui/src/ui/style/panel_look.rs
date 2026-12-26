//! Look of Customize User Interface and Options: one place for the colours
//! and the small widgets of both windows, so a change is one edit. Values are
//! those of the approved design, kept as they are; only the calls the
//! application needs (owned texts, optional messages) differ.

use iced::widget::text::IntoFragment;
use iced::widget::{
    button, column, container, row, svg, text, text_editor, text_input, tooltip, Space,
};
use iced::{Alignment, Background, Border, Color, Element, Length, Shadow, Theme};

pub use super::panel_icons as art;

pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
}

// ---- Colours follow the active theme -------------------------------------
// Every colour of these windows is read from a palette derived from the seed
// of the theme the user picked (background, text, accent, success, warning,
// danger), with mix ratios measured on the approved dark design. Text and
// accent are pushed to a minimum contrast, so low-contrast themes
// stay readable; themes that already read well keep their
// own colours. `follow_theme` is called from the application's theme hook.

use iced::theme::palette::Seed;
use std::sync::RwLock;

#[derive(Clone, Copy)]
pub struct Pal {
    window: Color,
    sidebar: Color,
    surface: Color,
    field: Color,
    raised: Color,
    border: Color,
    hover: Color,
    selected: Color,
    text: Color,
    muted: Color,
    faint: Color,
    accent: Color,
    accent_hover: Color,
    on_accent: Color,
    ok: Color,
    warn: Color,
    disabled: Color,
    button: Color,
    danger: Color,
    divider: Color,
    dark: bool,
}

/// The approved dark design: used until the first theme is known.
const START_PAL: Pal = Pal {
    window: rgb(0x24, 0x25, 0x28),
    sidebar: rgb(0x1c, 0x1d, 0x20),
    surface: rgb(0x1a, 0x1b, 0x1e),
    field: rgb(0x1e, 0x1f, 0x22),
    raised: rgb(0x2a, 0x2b, 0x2f),
    border: rgb(0x3a, 0x3c, 0x41),
    hover: rgb(0x2e, 0x30, 0x34),
    selected: rgb(0x33, 0x3a, 0x46),
    text: rgb(0xe6, 0xe7, 0xea),
    muted: rgb(0x9a, 0x9d, 0xa5),
    faint: rgb(0x6c, 0x6f, 0x76),
    accent: rgb(0x3d, 0xa5, 0xf4),
    accent_hover: rgb(0x5a, 0xb6, 0xf7),
    on_accent: rgb(0x0b, 0x1a, 0x26),
    ok: rgb(0x4c, 0xc3, 0x8a),
    warn: rgb(0xe8, 0xb0, 0x4a),
    disabled: rgb(0x52, 0x54, 0x5a),
    button: rgb(0x34, 0x36, 0x3b),
    danger: rgb(0xf0, 0x6a, 0x6a),
    divider: rgb(0x2c, 0x2e, 0x32),
    dark: true,
};

/// The palette and the seed it was derived from (so a frame with the same
/// theme does not derive again).
static PAL: RwLock<(Pal, Option<[f32; 18]>)> = RwLock::new((START_PAL, None));

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::from_rgb(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t)
}

fn luminance(c: Color) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

fn rel_lum(c: Color) -> f32 {
    let f = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
}

pub(crate) fn contrast(a: Color, b: Color) -> f32 {
    let (x, y) = (rel_lum(a), rel_lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Moves `c` away from `bg` (to black on light, white on dark) until it reads
/// at `min` contrast.
pub(crate) fn readable(c: Color, bg: Color, min: f32) -> Color {
    let far = if iced::theme::palette::is_dark(bg) { Color::WHITE } else { Color::BLACK };
    let mut t = 0.0;
    let mut out = c;
    while contrast(out, bg) < min && t < 1.0 {
        t += 0.02;
        out = mix(c, far, t);
    }
    out
}

fn derive(s: Seed) -> Pal {
    let p = derive_raw(s);
    // the darkest/lightest surface text sits on decides the contrast
    let base = if p.dark { p.window } else { p.sidebar };
    Pal {
        text: readable(p.text, base, 7.0),
        muted: readable(p.muted, base, 4.5),
        faint: readable(p.faint, base, 3.0),
        accent: readable(p.accent, p.window, 3.0),
        ..p
    }
}

fn derive_raw(s: Seed) -> Pal {
    let (bg, fg, acc) = (s.background, s.text, s.primary);
    let dark = iced::theme::palette::is_dark(bg);
    let on = |t: f32| mix(bg, fg, t);
    if dark {
        Pal {
            window: bg,
            sidebar: mix(bg, Color::BLACK, 0.22),
            surface: mix(bg, Color::BLACK, 0.28),
            field: mix(bg, Color::BLACK, 0.17),
            raised: on(0.031),
            border: on(0.113),
            hover: on(0.052),
            selected: mix(bg, acc, 0.18),
            text: fg,
            muted: on(0.61),
            faint: on(0.37),
            accent: acc,
            accent_hover: mix(acc, Color::WHITE, 0.15),
            on_accent: if luminance(acc) > 0.35 { mix(acc, Color::BLACK, 0.85) } else { Color::WHITE },
            ok: s.success,
            warn: s.warning,
            disabled: on(0.237),
            button: on(0.082),
            danger: s.danger,
            divider: on(0.041),
            dark,
        }
    } else {
        // Light: wells and fields lighter than the window, the page column a
        // shade darker, borders stronger so white-on-white still separates.
        Pal {
            window: bg,
            sidebar: on(0.04),
            surface: mix(bg, Color::WHITE, 0.6),
            field: mix(bg, Color::WHITE, 0.8),
            raised: mix(bg, Color::WHITE, 0.7),
            border: on(0.18),
            hover: on(0.07),
            selected: mix(bg, acc, 0.16),
            text: fg,
            muted: on(0.62),
            faint: on(0.45),
            accent: acc,
            accent_hover: mix(acc, Color::BLACK, 0.12),
            on_accent: if luminance(acc) > 0.5 { mix(acc, Color::BLACK, 0.85) } else { Color::WHITE },
            ok: s.success,
            warn: s.warning,
            disabled: on(0.30),
            button: on(0.06),
            danger: s.danger,
            divider: on(0.08),
            dark,
        }
    }
}

fn seed_key(s: &Seed) -> [f32; 18] {
    let c = [s.background, s.text, s.primary, s.success, s.warning, s.danger];
    let mut k = [0.0; 18];
    for (i, x) in c.iter().enumerate() {
        k[i * 3] = x.r;
        k[i * 3 + 1] = x.g;
        k[i * 3 + 2] = x.b;
    }
    k
}

/// Makes every colour of these windows follow `theme`. Cheap when the theme
/// did not change.
pub fn follow_theme(theme: &Theme) {
    let seed = theme.seed();
    let key = seed_key(&seed);
    if PAL.read().map(|p| p.1 == Some(key)).unwrap_or(false) {
        return;
    }
    if let Ok(mut p) = PAL.write() {
        *p = (derive(seed), Some(key));
    }
}

fn pal() -> Pal {
    PAL.read().map(|p| p.0).unwrap_or(START_PAL)
}

/// True when the current palette is a dark one.
pub fn is_dark() -> bool {
    pal().dark
}

macro_rules! colour_fns {
    ($($name:ident => $field:ident),* $(,)?) => {
        $( #[allow(non_snake_case)] pub fn $name() -> Color { pal().$field } )*
    };
}

colour_fns! {
    WINDOW => window, SIDEBAR => sidebar, SURFACE => surface, FIELD => field, RAISED => raised,
    BORDER => border, HOVER => hover, SELECTED => selected, TEXT => text, MUTED => muted, FAINT => faint,
    ACCENT => accent, ACCENT_HOVER => accent_hover, ON_ACCENT => on_accent, OK => ok, WARN => warn,
    DISABLED => disabled, BUTTON => button, DANGER => danger, DIVIDER => divider,
}


/// Width of the page column on the left.
pub const RAIL_W: f32 = 220.0;
/// Width of a list column.
pub const LIST_W: f32 = 240.0;

pub fn border(color: Color, radius: f32) -> Border {
    Border {
        color,
        width: 1.0,
        radius: radius.into(),
    }
}

pub fn fill(color: Color) -> container::Style {
    container::Style {
        background: Some(Background::Color(color)),
        ..Default::default()
    }
}

pub fn window(_: &Theme) -> container::Style {
    container::Style {
        text_color: Some(TEXT()),
        ..fill(WINDOW())
    }
}

pub fn sidebar(_: &Theme) -> container::Style {
    fill(SIDEBAR())
}

pub fn well_style(_: &Theme) -> container::Style {
    container::Style {
        border: border(BORDER(), 6.0),
        ..fill(SURFACE())
    }
}

pub fn well<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    container(content)
        .padding(4)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(well_style)
        .into()
}

/// Width of one command in the ribbon preview.
pub const PREVIEW_ITEM_W: f32 = 68.0;

/// The thin scroll bar every list in these windows uses.
pub fn thin_bar() -> iced::widget::scrollable::Scrollbar {
    iced::widget::scrollable::Scrollbar::new()
        .width(6)
        .scroller_width(6)
        .margin(0)
}

/// The scroll bar: iced's own dark or light one, after the palette.
pub fn scroll_style(
    _: &Theme,
    status: iced::widget::scrollable::Status,
) -> iced::widget::scrollable::Style {
    let base = if is_dark() { Theme::Dark } else { Theme::Light };
    iced::widget::scrollable::default(&base, status)
}

/// Scrolling list inside a well; the bar gets its own lane so it never covers text.
pub fn list_well<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    well(
        iced::widget::scrollable(container(content).padding(iced::Padding {
            right: 12.0,
            ..Default::default()
        }))
        .direction(iced::widget::scrollable::Direction::Vertical(thin_bar()))
        .style(scroll_style)
        .height(Length::Fill),
    )
}

/// [`list_well`] whose scrolling can be driven from outside; it tells
/// `on_scroll` where it is scrolled.
pub fn list_well_id<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    id: &'static str,
    on_scroll: impl Fn(iced::widget::scrollable::Viewport) -> M + 'a,
) -> Element<'a, M> {
    well(
        iced::widget::scrollable(container(content).padding(iced::Padding {
            right: 12.0,
            ..Default::default()
        }))
        .id(iced::widget::Id::new(id))
        .on_scroll(on_scroll)
        .direction(iced::widget::scrollable::Direction::Vertical(thin_bar()))
        .style(scroll_style)
        .height(Length::Fill),
    )
}

pub fn label<'a, M: 'a>(s: impl IntoFragment<'a>) -> Element<'a, M> {
    text(s).size(13).color(MUTED()).into()
}

/// Window icon in one colour.
pub fn ui_icon<'a, M: 'a>(bytes: &'static [u8], size: f32, color: Color) -> Element<'a, M> {
    svg(svg::Handle::from_memory(bytes))
        .width(size)
        .height(size)
        .style(move |_, _| svg::Style { color: Some(color) })
        .into()
}

pub fn tip_style(_: &Theme) -> container::Style {
    container::Style {
        border: border(BORDER(), 6.0),
        shadow: Shadow {
            color: Color {
                a: 0.5,
                ..Color::BLACK
            },
            offset: iced::Vector::new(0.0, 4.0),
            blur_radius: 12.0,
        },
        ..fill(RAISED())
    }
}

pub fn tip_box<'a, M: 'a>(s: impl Into<String>) -> Element<'a, M> {
    let s: String = s.into();
    let wide = s.len() > 48;
    container(text(s).size(12).color(TEXT()))
        .padding([8, 10])
        .width(if wide {
            Length::Fixed(320.0)
        } else {
            Length::Shrink
        })
        .style(tip_style)
        .into()
}

/// A small "?" that shows `tip` on hover.
pub fn help<'a, M: 'a>(tip: impl Into<String>) -> Element<'a, M> {
    tooltip(
        ui_icon(art::HELP, 14.0, FAINT()),
        tip_box(tip),
        tooltip::Position::Right,
    )
    .gap(6)
    .into()
}

/// Field label, with an optional "?" behind it.
pub fn label_help<'a, M: 'a>(name: impl IntoFragment<'a>, tip: Option<String>) -> Element<'a, M> {
    let mut r = row![label(name)].spacing(6).align_y(Alignment::Center);
    if let Some(t) = tip {
        r = r.push(help(t));
    }
    r.into()
}

pub fn empty<'a, M: 'a>(s: impl IntoFragment<'a>) -> Element<'a, M> {
    container(text(s).size(13).color(MUTED()))
        .center(Length::Fill)
        .style(well_style)
        .into()
}

/// A label (with optional help) above its field, filling the width it is given.
pub fn field<'a, M: 'a>(
    name: impl IntoFragment<'a>,
    tip: Option<String>,
    f: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    column![label_help(name, tip), f.into()]
        .spacing(4)
        .width(Length::Fill)
        .into()
}

pub fn input_style(_: &Theme, status: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: Background::Color(FIELD()),
        border: border(
            if matches!(status, text_input::Status::Focused { .. }) {
                ACCENT()
            } else {
                BORDER()
            },
            6.0,
        ),
        icon: MUTED(),
        placeholder: FAINT(),
        value: TEXT(),
        selection: Color { a: 0.45, ..ACCENT() },
    }
}

/// [`input_style`] with a red edge, for a value that cannot be used.
pub fn input_danger_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    text_input::Style {
        border: border(DANGER(), 6.0),
        ..input_style(theme, status)
    }
}

/// Why `text` does not read as a value of `kind`, as the typed-entry reader
/// says it; `None` when it reads, and for empty text (the field shows its
/// placeholder).
pub fn number_error(text: &str, kind: crate::entities::entry::EntryKind) -> Option<String> {
    if text.trim().is_empty() {
        return None;
    }
    crate::entities::entry::parse_entry(text, kind)
        .err()
        .map(|error| error.to_string())
}

/// A number box: an input whose text the typed-entry reader reads with
/// `kind` (arithmetic, and unit names where the kind has a unit). While the
/// text does not read, the box has a red edge and the reader's reason shows
/// when the pointer rests on it. The dialog reads the text on OK; until then
/// the value it holds does not change.
pub fn number_field<'a, M: Clone + 'a>(
    placeholder: &str,
    value: &'a str,
    kind: crate::entities::entry::EntryKind,
    width: impl Into<Length>,
    on: impl Fn(String) -> M + 'a,
) -> Element<'a, M> {
    let field = text_input(placeholder, value)
        .on_input(on)
        .size(11)
        .padding([4, 7])
        .width(width);
    number_checked(field, value, kind, input_style)
}

/// [`number_field`]'s check for an input a dialog builds in its own look:
/// `style` is that look. While `value` does not read as `kind`, the input's
/// edge turns red and the reader's reason shows when the pointer rests on it.
pub fn number_checked<'a, M: Clone + 'a>(
    input: text_input::TextInput<'a, M>,
    value: &str,
    kind: crate::entities::entry::EntryKind,
    style: fn(&Theme, text_input::Status) -> text_input::Style,
) -> Element<'a, M> {
    // A sign or decimal point alone is a normal start to a number.
    // Commit still runs the full reader, including for incomplete text.
    let error = match value.trim() {
        "+" | "-" | "." | "+." | "-." => None,
        _ => number_error(value, kind),
    };
    match error {
        Some(reason) => {
            let red = move |theme: &Theme, status: text_input::Status| {
                let look = style(theme, status);
                text_input::Style {
                    border: Border {
                        color: DANGER(),
                        width: look.border.width.max(1.0),
                        ..look.border
                    },
                    ..look
                }
            };
            tooltip(input.style(red), tip_box(reason), tooltip::Position::Bottom).into()
        }
        // Keep the input at the same place in iced's widget tree. Adding
        // or removing the tooltip around a focused input resets its state
        // and sends the rest of the keystrokes to the command line.
        None => tooltip(input.style(style), Space::new(), tooltip::Position::Bottom)
            .padding(0)
            .into(),
    }
}

pub fn input<'a, M: Clone + 'a>(
    placeholder: &str,
    value: &str,
    on: impl Fn(String) -> M + 'a,
) -> text_input::TextInput<'a, M> {
    text_input(placeholder, value)
        .on_input(on)
        .size(13)
        .padding([7, 10])
        .style(input_style)
}

/// The padding of a search field: room for the magnifier on the left.
pub const SEARCH_PADDING: iced::Padding = iced::Padding {
    top: 7.0,
    bottom: 7.0,
    left: 32.0,
    right: 10.0,
};

/// Search field with a magnifier on the left.
pub fn search<'a, M: Clone + 'a>(
    placeholder: &str,
    value: &str,
    on: impl Fn(String) -> M + 'a,
) -> Element<'a, M> {
    search_around(
        text_input(placeholder, value)
            .on_input(on)
            .size(13)
            .padding(SEARCH_PADDING)
            .style(input_style)
            .into(),
    )
}

/// The magnifier of [`search`] over a field the caller made.
pub fn search_around<'a, M: 'a>(field: Element<'a, M>) -> Element<'a, M> {
    iced::widget::stack![
        field,
        container(ui_icon(art::SEARCH, 14.0, FAINT()))
            .padding(iced::Padding {
                left: 11.0,
                ..Default::default()
            })
            .center_y(Length::Fill),
    ]
    .into()
}

pub fn editor(_: &Theme, status: text_editor::Status) -> text_editor::Style {
    text_editor::Style {
        background: Background::Color(FIELD()),
        border: border(
            if matches!(status, text_editor::Status::Focused { .. }) {
                ACCENT()
            } else {
                BORDER()
            },
            6.0,
        ),
        placeholder: FAINT(),
        value: TEXT(),
        selection: Color { a: 0.45, ..ACCENT() },
    }
}

pub fn button_style(
    bg: Color,
    hover: Color,
    fg: Color,
    status: button::Status,
    edge: Color,
) -> button::Style {
    let background = match status {
        button::Status::Hovered | button::Status::Pressed => hover,
        _ => bg,
    };
    button::Style {
        background: Some(Background::Color(background)),
        text_color: if status == button::Status::Disabled {
            Color { a: 0.35, ..fg }
        } else {
            fg
        },
        border: border(edge, 6.0),
        shadow: Shadow::default(),
        snap: true,
        focus_ring: None,
    }
}

pub fn primary_style(_: &Theme, st: button::Status) -> button::Style {
    button_style(
        ACCENT(),
        ACCENT_HOVER(),
        ON_ACCENT(),
        st,
        ACCENT(),
    )
}

pub fn secondary_style(_: &Theme, st: button::Status) -> button::Style {
    button_style(BUTTON(), HOVER(), TEXT(), st, BORDER())
}

pub fn primary_button<'a, M: Clone + 'a>(s: impl IntoFragment<'a>, m: Option<M>) -> Element<'a, M> {
    button(text(s).size(13))
        .padding([7, 18])
        .on_press_maybe(m)
        .style(primary_style)
        .into()
}

pub fn secondary_button<'a, M: Clone + 'a>(
    s: impl IntoFragment<'a>,
    m: Option<M>,
) -> Element<'a, M> {
    button(text(s).size(13))
        .padding([7, 16])
        .on_press_maybe(m)
        .style(secondary_style)
        .into()
}

/// Square toolbar button with an icon and a hover tip; greyed out without a message.
pub fn icon_button<'a, M: Clone + 'a>(
    icon: &'static [u8],
    tip: impl Into<String>,
    m: Option<M>,
) -> Element<'a, M> {
    let on = m.is_some();
    let b = button(
        container(ui_icon(icon, 16.0, if on { TEXT() } else { DISABLED() }))
            .center_x(26)
            .center_y(26),
    )
    .height(28)
    .padding(1)
    .on_press_maybe(m)
    .style(|_, st| button::Style {
        background: Some(Background::Color(
            if matches!(st, button::Status::Hovered | button::Status::Pressed) {
                HOVER()
            } else {
                Color::TRANSPARENT
            },
        )),
        text_color: TEXT(),
        border: Border {
            radius: 5.0.into(),
            ..Default::default()
        },
        shadow: Shadow::default(),
        snap: true,
        focus_ring: None,
    });
    tooltip(b, tip_box(tip), tooltip::Position::Top)
        .gap(4)
        .into()
}

pub fn row_style(selected: bool, st: button::Status) -> button::Style {
    let bg = if selected {
        SELECTED()
    } else if matches!(st, button::Status::Hovered | button::Status::Pressed) {
        HOVER()
    } else {
        Color::TRANSPARENT
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: TEXT(),
        border: Border {
            radius: 6.0.into(),
            ..Default::default()
        },
        shadow: Shadow::default(),
        snap: true,
        focus_ring: None,
    }
}

/// One page in the left column: icon + name; the selected page gets a quiet
/// fill and an accent bar.
pub fn nav_item<'a, M: Clone + 'a>(
    icon: &'static [u8],
    s: impl IntoFragment<'a>,
    selected: bool,
    m: M,
) -> Element<'a, M> {
    let bar =
        container(Space::new().width(3).height(18)).style(move |_: &Theme| container::Style {
            border: Border {
                radius: 2.0.into(),
                ..Default::default()
            },
            ..fill(if selected { ACCENT() } else { Color::TRANSPARENT })
        });
    button(
        row![
            bar,
            ui_icon(icon, 17.0, if selected { ACCENT() } else { MUTED() }),
            text(s).size(14).color(if selected { TEXT() } else { MUTED() }),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([8, 8])
    .on_press(m)
    .style(move |_, st| row_style(selected, st))
    .into()
}

/// The column of pages on the left: the window's name in small capitals over
/// the pages. `top` comes above the name (the Options search).
pub fn rail<'a, M: 'a>(
    name: &str,
    top: Option<Element<'a, M>>,
    pages: Vec<Element<'a, M>>,
) -> Element<'a, M> {
    let nav = pages
        .into_iter()
        .fold(column![].spacing(2), |col, p| col.push(p));
    let mut body = column![].spacing(10);
    if let Some(top) = top {
        body = body.push(top);
    }
    body = body.push(container(text(name.to_uppercase()).size(11).color(FAINT())).padding([0, 10]));
    container(body.push(nav))
        .width(Length::Fixed(RAIL_W))
        .height(Length::Fill)
        .padding([18, 12])
        .style(sidebar)
        .into()
}

/// The page's title over its one-line hint.
pub fn page_header<'a, M: 'a>(
    title: impl IntoFragment<'a>,
    hint: impl IntoFragment<'a>,
) -> Element<'a, M> {
    column![
        text(title).size(20).color(TEXT()),
        text(hint).size(13).color(MUTED()),
    ]
    .spacing(2)
    .into()
}

/// A list row: optional picture, a name, an optional grey second line, and
/// optional grey text on the right.
pub fn list_item<'a, M: Clone + 'a>(
    picture: Option<Element<'a, M>>,
    name: String,
    sub: Option<String>,
    trailing: Option<String>,
    selected: bool,
    m: M,
) -> Element<'a, M> {
    let mut words = column![text(name).size(13)].spacing(1);
    if let Some(s) = sub.filter(|s| !s.is_empty()) {
        words = words.push(text(s).size(11).color(MUTED()));
    }
    let mut r = row![].spacing(10).align_y(Alignment::Center);
    if let Some(p) = picture {
        r = r.push(container(p).center_x(20));
    }
    r = r.push(words).push(Space::new().width(Length::Fill));
    if let Some(t) = trailing {
        r = r.push(text(t).size(11).color(MUTED()));
    }
    button(r)
        .width(Length::Fill)
        .padding([6, 10])
        .on_press(m)
        .style(move |_, st| row_style(selected, st))
        .into()
}

/// A command's picture, or a faint image mark at the same size when it has none.
pub fn picture<'a, M: 'a>(picture: Option<Element<'a, M>>, size: f32) -> Element<'a, M> {
    match picture {
        Some(p) => p,
        None => container(ui_icon(art::IMAGE, size * 0.8, FAINT()))
            .center_x(size)
            .center_y(size)
            .into(),
    }
}

/// The look of one key cap.
pub fn keycap_style(_: &Theme) -> container::Style {
    container::Style {
        border: Border {
            color: BORDER(),
            width: 1.0,
            radius: 4.0.into(),
        },
        ..fill(RAISED())
    }
}

/// A key cap such as "Ctrl" or "F3".
pub fn keycaps<'a, M: 'a>(combo: &str) -> Element<'a, M> {
    combo
        .split('+')
        .fold(row![].spacing(4), |r, k| {
            r.push(
                container(text(key_name(k)).size(12))
                    .padding([2, 7])
                    .style(keycap_style),
            )
        })
        .into()
}

/// A key as its cap reads: "Ctrl", "Shift", "PgDn"; letters, digits and
/// F-keys stay as they are.
pub fn key_name(key: &str) -> String {
    let key = key.trim();
    match key.to_ascii_uppercase().as_str() {
        "CTRL" | "CONTROL" => "Ctrl".into(),
        "SHIFT" => "Shift".into(),
        "ALT" => "Alt".into(),
        "PAGEDOWN" => "PgDn".into(),
        "PAGEUP" => "PgUp".into(),
        _ if key.chars().count() <= 3 => key.to_string(),
        upper => {
            let mut chars = upper.chars();
            let first = chars.next().map(String::from).unwrap_or_default();
            first + &chars.as_str().to_ascii_lowercase()
        }
    }
}

/// Which slots of a preview `width` wide show `n` buttons from `offset`:
/// (first, count, arrows). All fit: no arrows. Too many: a window of them
/// between an arrow on each side.
pub fn preview_window(n: usize, width: f32, offset: usize) -> (usize, usize, bool) {
    let fits = |w: f32| (((w + PREVIEW_GAP) / (PREVIEW_ITEM_W + PREVIEW_GAP)).floor() as usize).max(1);
    if n <= fits(width) {
        return (0, n, false);
    }
    let count = fits(width - 2.0 * (PREVIEW_ARROW_W + PREVIEW_GAP)).min(n);
    (offset.min(n - count), count, true)
}

/// Space between two preview slots.
pub const PREVIEW_GAP: f32 = 4.0;
/// Width of a preview arrow.
pub const PREVIEW_ARROW_W: f32 = 26.0;

/// The panel as the ribbon will show it: big buttons, title underneath.
/// `labels` are the buttons' names; `picture(i)` builds button `i`'s
/// picture (None = the image mark). One slot per button, labels wrap inside
/// it and are clipped to two lines, never into the next slot. When the
/// slots do not fit, the row shows a window of them from `offset` with an
/// arrow on each side; `shift(-1 / 1)` moves it, the wheel too.
pub fn ribbon_preview<'a, M: Clone + 'a>(
    title: &str,
    labels: Vec<String>,
    picture_of: impl Fn(usize) -> Option<Element<'a, M>> + 'a,
    empty_text: String,
    offset: usize,
    shift: impl Fn(i32) -> M + 'a,
) -> Element<'a, M> {
    let empty = labels.is_empty();
    let shift = std::rc::Rc::new(shift);
    let body: Element<'a, M> = if empty {
        container(text(empty_text).size(12).color(FAINT()))
            .height(Length::Fill)
            .align_y(Alignment::Center)
            .into()
    } else {
        iced::widget::responsive(move |size| -> Element<'a, M> {
            let n = labels.len();
            let (first, count, arrows) = preview_window(n, size.width, offset);
            let slots = (first..first + count).fold(row![].spacing(PREVIEW_GAP), |r, i| {
                r.push(
                    column![
                        picture(picture_of(i), 28.0),
                        container(
                            text(labels[i].clone())
                                .size(11)
                                .line_height(iced::widget::text::LineHeight::Absolute(14.0.into()))
                                .center()
                                .width(Length::Fill)
                                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                        )
                        .height(Length::Fixed(28.0))
                        .clip(true),
                    ]
                    .spacing(4)
                    .align_x(Alignment::Center)
                    .width(Length::Fixed(PREVIEW_ITEM_W)),
                )
            });
            if !arrows {
                return container(slots).center_x(Length::Fill).into();
            }
            let (s1, s2, s3) = (shift.clone(), shift.clone(), shift.clone());
            let left = preview_arrow(art::CHEVRON_LEFT, (first > 0).then(|| s1(-1)));
            let right = preview_arrow(art::CHEVRON_RIGHT, (first + count < n).then(|| s2(1)));
            iced::widget::mouse_area(
                row![left, container(slots).center_x(Length::Fill), right]
                    .spacing(PREVIEW_GAP)
                    .align_y(Alignment::Center),
            )
            .on_scroll(move |delta| {
                let (x, y) = match delta {
                    iced::mouse::ScrollDelta::Lines { x, y } => (x, y),
                    iced::mouse::ScrollDelta::Pixels { x, y } => (x, y),
                };
                let towards = if x.abs() > y.abs() { -x } else { y };
                s3(if towards > 0.0 { -1 } else { 1 })
            })
            .into()
        })
        .into()
    };
    container(
        column![
            container(body).height(Length::Fixed(64.0)).width(Length::Fill),
            container(text(title.to_string()).size(11).color(MUTED())).center_x(Length::Fill),
        ]
        .spacing(4),
    )
    .padding([8, 10])
    .width(Length::Fill)
    .style(|_: &Theme| container::Style {
        border: border(BORDER(), 6.0),
        ..fill(RAISED())
    })
    .into()
}

/// Narrow full-height arrow at the side of the preview; greyed out at the end.
fn preview_arrow<'a, M: Clone + 'a>(icon: &'static [u8], m: Option<M>) -> Element<'a, M> {
    let on = m.is_some();
    button(
        container(ui_icon(icon, 16.0, if on { TEXT() } else { DISABLED() }))
            .center_x(Length::Fill)
            .center_y(Length::Fill),
    )
    .width(Length::Fixed(PREVIEW_ARROW_W))
    .height(Length::Fixed(58.0))
    .padding(0)
    .on_press_maybe(m)
    .style(move |_, st| button::Style {
        background: Some(Background::Color(match st {
            button::Status::Hovered | button::Status::Pressed if on => HOVER(),
            _ => BUTTON(),
        })),
        text_color: TEXT(),
        border: border(BORDER(), 5.0),
        shadow: Shadow::default(),
        snap: true,
        focus_ring: None,
    })
    .into()
}

/// "Saved" note for the footer.
pub fn saved<'a, M: 'a>(s: impl IntoFragment<'a>) -> Element<'a, M> {
    row![ui_icon(art::CHECK, 14.0, OK()), text(s).size(12).color(MUTED())]
        .spacing(6)
        .align_y(Alignment::Center)
        .into()
}

/// Toolbar button with an icon and a word, the same height as `icon_button`.
/// `danger` turns it red on hover (delete / remove).
pub fn tool_button<'a, M: Clone + 'a>(
    icon: &'static [u8],
    s: impl IntoFragment<'a>,
    m: Option<M>,
    danger: bool,
) -> Element<'a, M> {
    let on = m.is_some();
    let fg = if on { TEXT() } else { Color { a: 0.3, ..TEXT() } };
    button(
        row![
            ui_icon(icon, 15.0, if on { TEXT() } else { DISABLED() }),
            text(s).size(13).color(fg)
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .height(28)
    .padding([0, 10])
    .on_press_maybe(m)
    .style(move |_, st| {
        let hot = matches!(st, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if hot && danger {
                Color { a: 0.15, ..DANGER() }
            } else if hot {
                HOVER()
            } else {
                BUTTON()
            })),
            text_color: TEXT(),
            border: border(if hot && danger { DANGER() } else { BORDER() }, 6.0),
            shadow: Shadow::default(),
            snap: true,
            focus_ring: None,
        }
    })
    .into()
}

// ── Settings widgets (Options) ─────────────────────────────────────────────

use iced::widget::{pick_list, slider, toggler};

pub fn toggle_style(_: &Theme, st: toggler::Status) -> toggler::Style {
    let (is_on, hover) = match st {
        toggler::Status::Active { is_toggled } => (is_toggled, false),
        toggler::Status::Hovered { is_toggled } => (is_toggled, true),
        toggler::Status::Disabled { is_toggled } => (is_toggled, false),
    };
    toggler::Style {
        background: Background::Color(if is_on {
            ACCENT()
        } else if hover {
            HOVER()
        } else {
            FIELD()
        }),
        background_border_width: 1.0,
        background_border_color: if is_on { ACCENT() } else { BORDER() },
        foreground: Background::Color(if is_on { Color::WHITE } else { MUTED() }),
        foreground_border_width: 0.0,
        foreground_border_color: Color::TRANSPARENT,
        text_color: None,
        border_radius: None,
        padding_ratio: 0.18,
        focus_ring: None,
    }
}

/// On/off switch.
pub fn toggle<'a, M: Clone + 'a>(on: bool, f: impl Fn(bool) -> M + 'a) -> Element<'a, M> {
    toggler(on).on_toggle(f).size(20).style(toggle_style).into()
}

/// The look of a drop-down list of fixed choices.
pub fn choice_style(_: &Theme, st: pick_list::Status) -> pick_list::Style {
    pick_list::Style {
        text_color: TEXT(),
        placeholder_color: FAINT(),
        handle_color: MUTED(),
        background: Background::Color(if matches!(st, pick_list::Status::Hovered) {
            HOVER()
        } else {
            FIELD()
        }),
        border: border(
            if matches!(st, pick_list::Status::Opened { .. }) {
                ACCENT()
            } else {
                BORDER()
            },
            6.0,
        ),
    }
}

/// The open list of a drop-down.
pub fn choice_menu(_: &Theme) -> iced::overlay::menu::Style {
    iced::overlay::menu::Style {
        background: Background::Color(RAISED()),
        border: border(BORDER(), 6.0),
        text_color: TEXT(),
        selected_text_color: TEXT(),
        selected_background: Background::Color(SELECTED()),
        shadow: Shadow {
            color: Color {
                a: 0.5,
                ..Color::BLACK
            },
            offset: iced::Vector::new(0.0, 4.0),
            blur_radius: 12.0,
        },
    }
}

/// A drop-down of fixed choices: `options` shown, `picked` the chosen one.
pub fn choice<'a, M: Clone + 'a>(
    options: Vec<String>,
    picked: usize,
    f: impl Fn(usize) -> M + 'a,
) -> Element<'a, M> {
    let shown = options.get(picked).cloned();
    let names = options.clone();
    crate::ui::dropdown_list::pick_list(shown, options, |s: &String| s.clone())
        .on_select(move |s| f(names.iter().position(|o| *o == s).unwrap_or(0)))
        .text_size(CHOICE_TEXT)
        .padding(CHOICE_PADDING)
        .width(Length::Fixed(CHOICE_W))
        .style(choice_style)
        .menu_style(choice_menu)
        .into()
}

/// Text size, padding and width of a drop-down of fixed choices.
pub const CHOICE_TEXT: f32 = 13.0;
pub const CHOICE_PADDING: [u16; 2] = [6, 10];
pub const CHOICE_W: f32 = 220.0;

pub fn slider_style(_: &Theme, st: slider::Status) -> slider::Style {
    slider::Style {
        rail: slider::Rail {
            backgrounds: (Background::Color(ACCENT()), Background::Color(BORDER())),
            width: 4.0,
            border: Border {
                radius: 2.0.into(),
                ..Default::default()
            },
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: 7.0 },
            background: Background::Color(if matches!(st, slider::Status::Active) {
                TEXT()
            } else {
                Color::WHITE
            }),
            border_width: 2.0,
            border_color: ACCENT(),
        },
    }
}

/// A slider with its value written next to it: the slider 170 wide, the
/// value right-aligned on one line in 80 ("6 columns", "300 ms", "100 %").
pub fn slide_row<'a, M: 'a>(slider: Element<'a, M>, shown: String) -> Element<'a, M> {
    row![
        container(slider).width(Length::Fixed(170.0)),
        container(
            text(shown)
                .size(12)
                .color(MUTED())
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .width(Length::Fixed(SLIDE_VALUE_W))
        .align_right(Length::Fixed(SLIDE_VALUE_W)),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .into()
}

/// Width of a slider's value: the longest unit text fits on one line.
pub const SLIDE_VALUE_W: f32 = 80.0;

/// The square of colour in a swatch.
pub fn swatch_chip<'a, M: 'a>(c: Color) -> Element<'a, M> {
    container(Space::new().width(18).height(18))
        .style(move |_: &Theme| container::Style {
            border: Border {
                color: BORDER(),
                width: 1.0,
                radius: 4.0.into(),
            },
            ..fill(c)
        })
        .into()
}

/// Colour swatch with its hex code; the button opens a picker.
pub fn swatch<'a, M: Clone + 'a>(c: Color, hex: String, m: Option<M>) -> Element<'a, M> {
    button(
        row![
            swatch_chip(c),
            text(hex).size(12).font(iced::Font::MONOSPACE),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([4, 8])
    .on_press_maybe(m)
    .style(field_button)
    .into()
}

/// The look of a plain field-like button (the swatch's look).
pub fn field_button(_: &Theme, st: button::Status) -> button::Style {
    button_style(FIELD(), HOVER(), TEXT(), st, BORDER())
}

/// Small grey tag with the system variable behind a setting.
pub fn sysvar_tag<'a, M: 'a>(name: impl IntoFragment<'a>) -> Element<'a, M> {
    container(
        text(name)
            .size(10)
            .line_height(1.2)
            .font(iced::Font::MONOSPACE)
            .color(MUTED()),
    )
    .padding(iced::Padding {
        top: 3.0,
        right: 6.0,
        bottom: 1.0,
        left: 6.0,
    })
    .style(|_: &Theme| container::Style {
        border: Border {
            color: BORDER(),
            width: 1.0,
            radius: 4.0.into(),
        },
        ..fill(SURFACE())
    })
    .into()
}

/// One setting: name (+ sysvar tag, + grey description) on the left, control on the right.
pub fn setting<'a, M: 'a>(
    name: impl IntoFragment<'a>,
    sysvar: Option<String>,
    desc: Option<String>,
    control: Element<'a, M>,
) -> Element<'a, M> {
    let mut title = row![text(name).size(13)]
        .spacing(8)
        .align_y(Alignment::Center);
    if let Some(v) = sysvar {
        title = title.push(sysvar_tag(v));
    }
    let mut left = column![title].spacing(3).width(Length::Fill);
    if let Some(d) = desc.filter(|d| !d.is_empty()) {
        left = left.push(text(d).size(12).color(MUTED()));
    }
    row![left, control]
        .spacing(24)
        .align_y(Alignment::Center)
        .padding([10, 16])
        .into()
}

/// The thin line between two rows of a card.
pub fn card_divider<'a, M: 'a>() -> Element<'a, M> {
    container(
        container(Space::new().height(1))
            .width(Length::Fill)
            .style(|_: &Theme| fill(DIVIDER())),
    )
    .padding([0, 16])
    .into()
}

/// The framed body of a card, without its heading.
pub fn card_style(_: &Theme) -> container::Style {
    container::Style {
        border: border(BORDER(), 8.0),
        ..fill(SURFACE())
    }
}

/// A group of settings: heading above a rounded card, thin lines between rows.
pub fn card<'a, M: 'a>(
    heading: impl IntoFragment<'a>,
    rows: Vec<Element<'a, M>>,
) -> Element<'a, M> {
    let n = rows.len();
    let body = rows.into_iter().enumerate().fold(column![], |col, (i, r)| {
        let col = col.push(r);
        if i + 1 < n {
            col.push(card_divider())
        } else {
            col
        }
    });
    column![
        container(text(heading).size(13).color(MUTED())).padding([0, 4]),
        container(body).width(Length::Fill).style(card_style),
    ]
    .spacing(8)
    .into()
}

// ── Popups (the export / import chooser and confirmations) ────────────────


/// The card of a popup: window colour, rounded, with a deep shadow.
pub fn popup_style(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(WINDOW())),
        border: Border {
            color: BORDER(),
            width: 1.0,
            radius: 12.0.into(),
        },
        shadow: Shadow {
            color: Color {
                a: 0.6,
                ..Color::BLACK
            },
            offset: iced::Vector::new(0.0, 8.0),
            blur_radius: 30.0,
        },
        text_color: Some(TEXT()),
        ..Default::default()
    }
}

/// `card` centred over the whole window on a dimmed backdrop that takes
/// every click.
pub fn popup<'a, M: 'a>(card: impl Into<Element<'a, M>>) -> Element<'a, M> {
    iced::widget::opaque(
        container(card)
            .center(Length::Fill)
            .style(|_: &Theme| container::Style {
                background: Some(Background::Color(Color {
                    a: 0.55,
                    ..Color::BLACK
                })),
                ..Default::default()
            }),
    )
}

/// The title row of a popup: an accent icon, the title, a close button.
pub fn popup_title<'a, M: Clone + 'a>(
    icon: &'static [u8],
    title: impl IntoFragment<'a>,
    close_tip: String,
    close: M,
) -> Element<'a, M> {
    row![
        ui_icon(icon, 20.0, ACCENT()),
        text(title).size(18).width(Length::Fill),
        icon_button(art::CLOSE, close_tip, Some(close)),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .into()
}

/// A question in a popup: title, text, a secondary and a primary button at
/// the bottom right. Enter does nothing in it: the primary button resets or
/// deletes something, and the dialog below must not take the key. Escape
/// presses the secondary button: it closes the question, not the dialog.
#[allow(clippy::too_many_arguments)]
pub fn confirm<'a>(
    icon: &'static [u8],
    title: String,
    body: String,
    close_tip: String,
    cancel: (String, crate::ui::message::Message),
    go: (String, crate::ui::message::Message),
) -> Element<'a, crate::ui::message::Message> {
    crate::ui::style::form::on_enter_maybe(None);
    let cancel = (cancel.0, crate::ui::style::form::on_escape_first(cancel.1));
    let card = container(
        column![
            popup_title(icon, title, close_tip, cancel.1.clone()),
            text(body).size(13).color(MUTED()),
            row![
                Space::new().width(Length::Fill),
                secondary_button(cancel.0, Some(cancel.1)),
                primary_button(go.0, Some(go.1)),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(14),
    )
    .width(Length::Fixed(440.0))
    .padding(22)
    .style(popup_style);
    popup(card)
}

/// The state of a check box in a chooser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Off,
    On,
    Some,
    /// On because something else needs it; can't be unticked here.
    Locked,
}

/// An 18 px check box.
pub fn check<'a, M: Clone + 'a>(mark: Mark, msg: Option<M>) -> Element<'a, M> {
    let (fill, edge, glyph) = match mark {
        Mark::Off => (FIELD(), BORDER(), None),
        Mark::On => (ACCENT(), ACCENT(), Some(art::CHECK)),
        Mark::Some => (ACCENT(), ACCENT(), Some(art::MINUS)),
        Mark::Locked => (
            Color { a: 0.35, ..ACCENT() },
            Color { a: 0.35, ..ACCENT() },
            Some(art::CHECK),
        ),
    };
    let inner: Element<'a, M> = match glyph {
        Some(g) => ui_icon(g, 12.0, Color::WHITE),
        None => Space::new().into(),
    };
    button(container(inner).center(Length::Fixed(18.0)))
        .padding(0)
        .width(18)
        .height(18)
        .on_press_maybe(msg)
        .style(move |_, _| button::Style {
            background: Some(Background::Color(fill)),
            border: Border {
                color: edge,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .into()
}

/// A themed checkbox: accent fill when on, a field-coloured box when off.
pub fn checkbox_style(_: &Theme, st: iced::widget::checkbox::Status) -> iced::widget::checkbox::Style {
    use iced::widget::checkbox::Status;
    let (on, hovered, disabled) = match st {
        Status::Active { is_checked } => (is_checked, false, false),
        Status::Hovered { is_checked } => (is_checked, true, false),
        Status::Disabled { is_checked } => (is_checked, false, true),
    };
    let base = if on { ACCENT() } else { FIELD() };
    let edge = if on { ACCENT() } else if hovered { MUTED() } else { BORDER() };
    iced::widget::checkbox::Style {
        background: Background::Color(if disabled { Color { a: 0.4, ..base } } else { base }),
        icon_color: ON_ACCENT(),
        border: Border { color: edge, width: 1.0, radius: 4.0.into() },
        text_color: Some(if disabled { DISABLED() } else { TEXT() }),
        focus_ring: None,
    }
}

/// A themed radio dot.
pub fn radio_style(_: &Theme, st: iced::widget::radio::Status) -> iced::widget::radio::Style {
    use iced::widget::radio::Status;
    let (selected, hovered) = match st {
        Status::Active { is_selected } => (is_selected, false),
        Status::Hovered { is_selected } => (is_selected, true),
    };
    iced::widget::radio::Style {
        background: Background::Color(FIELD()),
        dot_color: ACCENT(),
        border_width: 1.0,
        border_color: if selected { ACCENT() } else if hovered { MUTED() } else { BORDER() },
        text_color: Some(TEXT()),
        focus_ring: None,
    }
}

/// A group of controls in a dialog: muted heading over a framed card with
/// the controls inside (the Options card, for free-form content).
pub fn group<'a, M: 'a>(heading: impl IntoFragment<'a>, body: impl Into<Element<'a, M>>) -> Element<'a, M> {
    column![
        container(text(heading).size(13).color(MUTED())).padding([0, 4]),
        container(body.into()).width(Length::Fill).padding([12, 16]).style(card_style),
    ]
    .spacing(8)
    .into()
}

/// A dialog laid out like Options: the page rail on the left, the page's
/// header and body on the right, the buttons at the bottom right.
pub fn paged_window<'a, M: 'a>(
    rail_el: Element<'a, M>,
    title: impl IntoFragment<'a>,
    hint: impl IntoFragment<'a>,
    body: Element<'a, M>,
    buttons: Element<'a, M>,
) -> Element<'a, M> {
    let right = column![
        page_header(title, hint),
        iced::widget::scrollable(container(body).padding(iced::Padding { right: 12.0, ..Default::default() }))
            .direction(iced::widget::scrollable::Direction::Vertical(thin_bar()))
            .style(scroll_style)
            .height(Length::Fill),
        buttons,
    ]
    .spacing(16)
    .padding([22, 24])
    .width(Length::Fill)
    .height(Length::Fill);
    container(row![rail_el, right])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(window)
        .into()
}

/// A small rounded tag in a colour.
pub fn pill<'a, M: 'a>(s: String, c: Color) -> Element<'a, M> {
    container(text(s).size(11).color(c))
        .padding([2, 8])
        .style(move |_: &Theme| container::Style {
            background: Some(Background::Color(Color { a: 0.12, ..c })),
            border: Border {
                color: Color { a: 0.4, ..c },
                width: 1.0,
                radius: 10.0.into(),
            },
            ..Default::default()
        })
        .into()
}

/// A row button that only shows on hover.
pub fn plain(_: &Theme, st: button::Status) -> button::Style {
    button::Style {
        background: matches!(st, button::Status::Hovered).then_some(Background::Color(HOVER())),
        text_color: TEXT(),
        border: Border {
            radius: 6.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Twelve commands in a 600 px preview: arrows on both sides and only
    /// whole slots between them; the window starts at the offset and stops
    /// at the last command. Three commands fit: no arrows.
    #[test]
    fn too_many_commands_show_a_window_with_arrows() {
        let (first, count, arrows) = preview_window(12, 580.0, 0);
        assert!(arrows);
        assert_eq!(first, 0);
        let used = count as f32 * (PREVIEW_ITEM_W + PREVIEW_GAP)
            + 2.0 * (PREVIEW_ARROW_W + PREVIEW_GAP);
        assert!(used <= 580.0 + PREVIEW_GAP, "{count} slots take {used} px");
        assert!(count >= 6, "{count} slots");
        let (first, shown, _) = preview_window(12, 580.0, 99);
        assert_eq!(first + shown, 12, "the window stops at the last command");
        assert_eq!(preview_window(3, 580.0, 5), (0, 3, false));
        // A very narrow preview still shows one command.
        assert_eq!(preview_window(12, 40.0, 0).1, 1);
    }
}
