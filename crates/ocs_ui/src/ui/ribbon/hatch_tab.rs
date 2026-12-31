//! The "Hatch" tab's live parts: the settings of the hatch being made or
//! edited, set by the app after every update, and the lists and boxes the
//! Pattern, Colors, Properties, Origin and Options panels draw from them. The panels' plain
//! buttons come from `modules::hatch_editor`; the edits are those of the
//! floating Hatch panel (`ui::window::hatch_panel`).

use std::cell::RefCell;

use iced::widget::{column, container, row, text, text_input, tooltip::Position};
use iced::{Element, Fill, Length, Theme};

use crate::entities::entry::{EntryKind, LENGTH};
use crate::modules::draw::draw::hatch::{HatchFill, HatchSettings};
use crate::modules::hatch_editor::VERB;
use crate::scene::model::hatch_model::GradientKind;
use crate::ui::message::Message;
use crate::ui::style::text as ui_text;
use crate::ui::window::attman_dialog::{color_label, COLORS};
use crate::ui::window::hatch_panel::{
    color_square, current_label, hatch_color_label, island_code, kind_code, none_label, number,
    transparency_slider, Defaults, Drafts, HatchPanelMsg,
};

/// What the tab shows of the running command.
#[derive(Clone, Debug)]
pub struct HatchTab {
    pub settings: HatchSettings,
    /// Numbers as typed, shared with the floating panel.
    pub drafts: Drafts,
    /// What the hatch gets where it has nothing of its own.
    pub defaults: Defaults,
    pub layers: Vec<String>,
    /// Whether the floating Hatch panel shows.
    pub panel: bool,
    /// An existing hatch is edited: its boundary buttons start a new pick
    /// and none shows as on until then.
    pub editing: bool,
    /// Boundaries are picked for the hatch being edited.
    pub picking: bool,
}

thread_local! {
    static STATE: RefCell<Option<HatchTab>> = const { RefCell::new(None) };
}

/// Hand the tab the running command's settings (None once it ends).
pub fn set(state: Option<HatchTab>) {
    STATE.with(|cell| *cell.borrow_mut() = state);
}

fn with<R>(f: impl FnOnce(&HatchTab) -> R) -> Option<R> {
    STATE.with(|cell| cell.borrow().as_ref().map(f))
}

/// The tool's action and its code (`METHOD 1`), for a tool of this tab.
fn action(id: &str) -> Option<(&str, Option<u8>)> {
    let rest = id.strip_prefix(VERB)?.strip_prefix(' ')?;
    Some(match rest.split_once(' ') {
        Some((name, code)) => (name, code.parse().ok()),
        None => (rest, None),
    })
}

/// Whether the tool `id` shows as on.
pub fn lit(id: &str) -> bool {
    let Some((name, code)) = action(id) else {
        return false;
    };
    with(|state| {
        let settings = &state.settings;
        match name {
            "METHOD" => (!state.editing || state.picking) && code == Some(settings.method),
            "KIND" => code == Some(kind_code(&settings.fill)),
            "DOUBLE" => matches!(settings.fill, HatchFill::User { double: true, .. }),
            "ANNOTATIVE" => settings.annotative,
            "ASSOCIATIVE" => settings.associative,
            "SEPARATE" => settings.separate,
            "KEEP" => settings.keep_boundaries,
            "PANEL" => state.panel,
            _ => false,
        }
    })
    .unwrap_or(false)
}

/// Whether the tool `id` cannot be used now: the settings of another hatch
/// are for a new one.
pub(super) fn unavailable(id: &str) -> bool {
    action(id).is_some_and(|(name, _)| name == "INHERIT")
        && with(|state| state.editing).unwrap_or(false)
}

/// Whether the panel `key` shows controls of this tab, also without a
/// button of its own.
pub(super) fn has_trail(key: &str) -> bool {
    matches!(
        key,
        "hatch_editor/Pattern"
            | "hatch_editor/Colors"
            | "hatch_editor/Properties"
            | "hatch_editor/Origin"
            | "hatch_editor/Options"
    )
}

/// What the panel `key` shows after its own buttons.
pub(super) fn trail<'a>(key: &str) -> Option<Element<'a, Message>> {
    match key {
        "hatch_editor/Pattern" => with(pattern_controls),
        "hatch_editor/Colors" => with(color_controls),
        "hatch_editor/Properties" => with(property_controls),
        "hatch_editor/Origin" => with(origin_controls),
        "hatch_editor/Options" => with(option_controls),
        _ => None,
    }
}

const LIST_W: f32 = 150.0;
const BOX_W: f32 = 64.0;
const CAPTION_W: f32 = 78.0;
const PERCENT_W: f32 = 40.0;
/// Three rows and the gaps between them fill the panel.
const ROW_H: f32 = (BODY_H - 4.0) / 3.0;

fn tr(key: &str) -> String {
    crate::i18n::loader().get_attr("hatch-panel", key)
}

/// A list named by its tooltip.
fn list<'a>(
    key: &str,
    options: Vec<String>,
    selected: String,
    on: impl Fn(String) -> HatchPanelMsg + 'a,
) -> Element<'a, Message> {
    let list = super::widgets::text_list(
        options,
        Some(selected),
        String::new(),
        LIST_W,
        Some(Box::new(move |value| Message::HatchPanel(on(value)))),
    );
    crate::ui::kit::tooltip(list, tr(key), Position::Bottom)
}

/// A list of fixed choices, picked by their place in it.
fn choice<'a>(
    key: &str,
    keys: &[&str],
    selected: u8,
    on: fn(u8) -> HatchPanelMsg,
) -> Element<'a, Message> {
    let names: Vec<String> = keys.iter().map(|key| tr(key)).collect();
    let current = names.get(selected as usize).cloned().unwrap_or_default();
    let options = names.clone();
    list(key, options, current, move |value| {
        on(names.iter().position(|name| *name == value).unwrap_or(0) as u8)
    })
}

/// A number box; text that does not read as `kind` shows the red edge and
/// the reason.
fn checked_box<'a>(
    draft: &Option<String>,
    value: String,
    kind: EntryKind,
    width: f32,
    on: fn(String) -> HatchPanelMsg,
) -> Element<'a, Message> {
    let value = draft.clone().unwrap_or(value);
    let input = text_input("", &value)
        .on_input(move |typed| Message::HatchPanel(on(typed)))
        .size(ui_text::UI)
        .padding([2, 6])
        .width(width);
    crate::ui::style::panel_look::number_checked(input, &value, kind, text_input::default)
}

/// A number box with its caption.
fn number_box<'a>(
    key: &str,
    draft: &Option<String>,
    value: String,
    kind: EntryKind,
    on: fn(String) -> HatchPanelMsg,
) -> Element<'a, Message> {
    captioned_box(key, checked_box(draft, value, kind, BOX_W, on))
}

fn captioned_box<'a>(key: &str, input: Element<'a, Message>) -> Element<'a, Message> {
    let caption = text(tr(key))
        .size(ui_text::UI)
        .wrapping(iced::advanced::text::Wrapping::None)
        .width(CAPTION_W)
        .style(|theme: &Theme| text::Style {
            color: Some(crate::ui::style::chrome::muted(theme)),
        });
    row![caption, input]
        .spacing(4)
        .align_y(iced::Center)
        .into()
}

fn frame<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).padding([0, 4]).height(Fill).into()
}

fn colors(first: String) -> Vec<String> {
    std::iter::once(first)
        .chain(COLORS.iter().map(|color| color.to_string()))
        .collect()
}

/// The height the panel leaves between the frame's edges.
const BODY_H: f32 = crate::ui::style::ribbon_metrics::LARGE_H;
const TILE_W: f32 = 62.0;
const TILE_GAP: f32 = 4.0;
const TILES: usize = 4;
const NAME_H: f32 = 14.0;
const SCROLL_W: f32 = 8.0;
const GALLERY_W: f32 = TILES as f32 * (TILE_W + TILE_GAP) + SCROLL_W;
const MORE_W: f32 = 16.0;

/// A picture over its name, lit while it is the current choice.
fn tile<'a>(
    picture: Element<'a, Message>,
    name: &str,
    on: bool,
    message: HatchPanelMsg,
) -> Element<'a, Message> {
    let label = text(crate::ui::text_util::elide(name, 9))
        .size(ui_text::UI_SMALL)
        .wrapping(iced::advanced::text::Wrapping::None);
    let face = iced::widget::button(column![
        container(picture).height(Length::Fixed(BODY_H - NAME_H - 4.0)),
        container(label)
            .center_x(Fill)
            .height(Length::Fixed(NAME_H)),
    ])
    .on_press(Message::HatchPanel(message))
    .style(move |theme: &Theme, status| {
        let mut style = crate::ui::kit::dropdown_row_style(theme, status);
        if on {
            style.background = Some(crate::ui::style::chrome::lit(theme).into());
            style.border = iced::Border {
                color: crate::ui::style::chrome::accent(theme),
                width: 1.0,
                radius: 4.0.into(),
            };
        }
        style
    })
    .padding(2)
    .width(TILE_W)
    .height(BODY_H);
    crate::ui::kit::tooltip(face, name.to_string(), Position::Bottom)
}

/// Tiles in rows; the wheel goes through them.
fn gallery<'a>(tiles: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let mut rows = column![].spacing(TILE_GAP);
    let mut tiles = tiles.into_iter().peekable();
    while tiles.peek().is_some() {
        rows = rows.push(
            iced::widget::Row::with_children(tiles.by_ref().take(TILES)).spacing(TILE_GAP),
        );
    }
    iced::widget::scrollable(rows)
        .direction(iced::widget::scrollable::Direction::Vertical(
            iced::widget::scrollable::Scrollbar::new()
                .width(4)
                .scroller_width(4),
        ))
        .width(Length::Fixed(GALLERY_W))
        .height(Length::Fixed(BODY_H))
        .into()
}

/// The patterns, the current one first so it is always in sight.
fn pattern_tiles<'a>(current: &str) -> Vec<Element<'a, Message>> {
    let is_current = |name: &str| name.eq_ignore_ascii_case(current);
    let mut entries = crate::ui::properties::filtered_hatch_patterns("");
    entries.sort_by_key(|entry| !is_current(&entry.name));
    entries
        .into_iter()
        .map(|entry| {
            tile(
                crate::ui::properties::hatch_pattern_swatch(
                    entry.gpu.clone(),
                    0.0,
                    BODY_H - NAME_H - 4.0,
                ),
                &entry.name,
                is_current(&entry.name),
                HatchPanelMsg::Pattern(entry.name.clone()),
            )
        })
        .collect()
}

fn gradient_tiles<'a>(
    settings: &HatchSettings,
    current: (GradientKind, bool),
) -> Vec<Element<'a, Message>> {
    GradientKind::CHOICES
        .iter()
        .map(|&(kind, inverted)| {
            let name = kind.choice_label(inverted).to_string();
            let picture = crate::ui::window::gradient_editor::preview_image(
                crate::ui::window::gradient_editor::fill_preview(
                    kind,
                    inverted,
                    settings.gradient_colors[0],
                    settings.gradient_colors[1],
                    settings.angle_deg,
                ),
            );
            tile(
                picture,
                &name,
                (kind, inverted) == current,
                HatchPanelMsg::Gradient(name.clone()),
            )
        })
        .collect()
}

/// The gallery of patterns or gradients; the arrow beside the patterns opens
/// the picker with its search. User-defined lines show as they are set.
fn pattern_controls<'a>(state: &HatchTab) -> Element<'a, Message> {
    let settings = &state.settings;
    let patterns = |name: &str| -> Element<'a, Message> {
        let more = iced::widget::button(
            container(crate::ui::icons::dropdown_arrow())
                .center_x(Fill)
                .center_y(Fill),
        )
        .on_press(Message::HatchPanel(HatchPanelMsg::TabPatternPicker))
        .style(|theme: &Theme, status| crate::ui::kit::dropdown_row_style(theme, status))
        .padding(0)
        .width(MORE_W)
        .height(BODY_H);
        let more = crate::ui::kit::tooltip(more, tr("pattern"), Position::Bottom);
        row![
            gallery(pattern_tiles(name)),
            crate::ui::window::hatch_panel::with_picker(
                more,
                &state.drafts,
                true,
                HatchPanelMsg::TabPatternPicker,
            ),
        ]
        .spacing(2)
        .into()
    };
    frame(match &settings.fill {
        HatchFill::Pattern(name) => patterns(name),
        HatchFill::Solid => patterns("SOLID"),
        HatchFill::Gradient(kind, inverted) => {
            gallery(gradient_tiles(settings, (*kind, *inverted)))
        }
        fill @ HatchFill::User { .. } => {
            let (_, pattern) = crate::modules::draw::draw::hatch::fill_pattern(
                fill,
                0.0,
                &settings.gradient_colors,
            );
            container(crate::ui::properties::hatch_pattern_swatch(
                pattern,
                settings.angle_deg as f32,
                BODY_H,
            ))
            .width(Length::Fixed(GALLERY_W))
            .into()
        }
    })
}

/// Rows of a caption and what it names, the captions as wide as the longest.
fn captioned<'a>(rows: Vec<(&str, Element<'a, Message>)>) -> Element<'a, Message> {
    let (mut captions, mut controls) = (column![].spacing(2), column![].spacing(2));
    for (key, control) in rows {
        let caption = text(tr(key))
            .size(ui_text::UI)
            .wrapping(iced::advanced::text::Wrapping::None)
            .style(|theme: &Theme| text::Style {
                color: Some(crate::ui::style::chrome::muted(theme)),
            });
        captions = captions.push(container(caption).center_y(ROW_H));
        controls = controls.push(container(control).center_y(ROW_H));
    }
    row![captions, controls].spacing(6).into()
}

/// The colours, apart from the other settings: each is named and leads its
/// list with a square of it. A gradient has its two stops instead.
fn color_controls<'a>(state: &HatchTab) -> Element<'a, Message> {
    let settings = &state.settings;
    let lead = |color: Option<(u8, u8, u8)>, list: Element<'a, Message>| -> Element<'a, Message> {
        row![color_square(color), list]
            .spacing(4)
            .align_y(iced::Center)
            .into()
    };
    let rows = if matches!(settings.fill, HatchFill::Gradient(..)) {
        let stops: Vec<String> = COLORS[2..].iter().map(|color| color.to_string()).collect();
        let [first, second] = settings.gradient_colors;
        vec![
            (
                "color-1",
                lead(
                    first.rgb(),
                    list(
                        "color-1",
                        stops.clone(),
                        color_label(first),
                        HatchPanelMsg::GradientColor1,
                    ),
                ),
            ),
            (
                "color-2",
                lead(
                    second.rgb(),
                    list("color-2", stops, color_label(second), HatchPanelMsg::GradientColor2),
                ),
            ),
        ]
    } else {
        vec![
            (
                "color",
                lead(
                    state.defaults.shown,
                    list(
                        "color",
                        colors(current_label()),
                        hatch_color_label(settings, &state.defaults),
                        HatchPanelMsg::Color,
                    ),
                ),
            ),
            (
                "background",
                lead(
                    settings.background.and_then(|color| color.rgb()),
                    list(
                        "background",
                        colors(none_label()),
                        settings.background.map_or_else(none_label, color_label),
                        HatchPanelMsg::Background,
                    ),
                ),
            ),
        ]
    };
    frame(captioned(rows))
}

fn property_controls<'a>(state: &HatchTab) -> Element<'a, Message> {
    let settings = &state.settings;
    let drafts = &state.drafts;
    let layers = std::iter::once(current_label())
        .chain(state.layers.iter().cloned())
        .collect();
    let transparency = row![
        transparency_slider(settings, &state.defaults, LIST_W - PERCENT_W - 6.0),
        checked_box(
            &drafts.transparency,
            settings
                .transparency
                .map(|value| value.to_string())
                .unwrap_or_default(),
            EntryKind::Count,
            PERCENT_W,
            HatchPanelMsg::Transparency,
        ),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let lists = captioned(vec![
        (
            "type",
            choice(
                "type",
                &["solid", "gradient", "pattern", "user-defined"],
                kind_code(&settings.fill),
                HatchPanelMsg::Kind,
            ),
        ),
        (
            "layer",
            list(
                "layer",
                layers,
                settings.layer.clone().unwrap_or_else(current_label),
                HatchPanelMsg::Layer,
            ),
        ),
        ("transparency", transparency.into()),
    ]);
    let row_of = |control: Element<'a, Message>| -> Element<'a, Message> {
        container(control).center_y(ROW_H).into()
    };
    let mut numbers = column![row_of(number_box(
        "angle",
        &drafts.angle,
        number(settings.angle_deg),
        EntryKind::Angle,
        HatchPanelMsg::Angle,
    ))]
    .spacing(2);
    match &settings.fill {
        HatchFill::Pattern(_) => {
            numbers = numbers.push(row_of(number_box(
                "scale",
                &drafts.scale,
                number(settings.scale),
                EntryKind::Scalar,
                HatchPanelMsg::Scale,
            )));
        }
        HatchFill::User { spacing, .. } => {
            numbers = numbers.push(row_of(number_box(
                "spacing",
                &drafts.spacing,
                number(*spacing),
                LENGTH,
                HatchPanelMsg::Spacing,
            )));
        }
        _ => {}
    }
    frame(row![lists, numbers].spacing(10))
}

/// Where the pattern starts. A solid fill or a gradient has no origin: its
/// boxes take no typing.
fn origin_controls<'a>(state: &HatchTab) -> Element<'a, Message> {
    let (settings, drafts) = (&state.settings, &state.drafts);
    let lined = matches!(
        settings.fill,
        HatchFill::Pattern(_) | HatchFill::User { .. }
    );
    let origin = |key: &str,
                  draft: &Option<String>,
                  value: f64,
                  on: fn(String) -> HatchPanelMsg|
     -> Element<'a, Message> {
        let control = if lined {
            number_box(key, draft, number(value), LENGTH, on)
        } else {
            let input = text_input("", &number(value))
                .size(ui_text::UI)
                .padding([2, 6])
                .width(BOX_W);
            captioned_box(key, input.into())
        };
        container(control).center_y(ROW_H).into()
    };
    frame(
        column![
            origin(
                "origin-x",
                &drafts.origin_x,
                settings.origin[0],
                HatchPanelMsg::OriginX,
            ),
            origin(
                "origin-y",
                &drafts.origin_y,
                settings.origin[1],
                HatchPanelMsg::OriginY,
            ),
        ]
        .spacing(2),
    )
}

fn option_controls<'a>(state: &HatchTab) -> Element<'a, Message> {
    let settings = &state.settings;
    frame(
        column![
            choice(
                "islands",
                &["normal", "outer", "ignore"],
                island_code(settings.islands),
                HatchPanelMsg::Islands,
            ),
            choice(
                "draw-order",
                &[
                    "order-none",
                    "order-back",
                    "order-front",
                    "order-behind",
                    "order-in-front",
                ],
                settings.draw_order.min(4),
                HatchPanelMsg::DrawOrder,
            ),
            number_box(
                "gap-tolerance",
                &state.drafts.gap,
                number(settings.gap_tolerance),
                LENGTH,
                HatchPanelMsg::Gap,
            ),
        ]
        .spacing(2),
    )
}
