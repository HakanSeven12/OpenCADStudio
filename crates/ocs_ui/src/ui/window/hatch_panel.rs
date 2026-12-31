//! The Hatch panel: HATCH's settings in one place while the command runs —
//! fill, angle and scale, origin, the boundary method, islands, the options
//! and the properties the hatch takes — floating over the drawing so
//! boundaries can still be picked.

use crate::entities::entry::{EntryKind, LENGTH};
use crate::ui::message::Message;
use crate::modules::draw::draw::hatch::{HatchFill, HatchSettings};
use crate::scene::model::hatch_model::GradientKind;
use crate::ui::style::form::{self, LABEL_WIDTH, dialog_button, form_radio};
use crate::ui::window::attman_dialog::{COLORS, color_label};
use document::entities::HatchStyleType;
use iced::widget::{checkbox, column, container, row, text, text_input};
use iced::{Background, Border, Element, Length, Theme};

#[derive(Debug, Clone)]
pub enum HatchPanelMsg {
    /// 0 solid, 1 gradient, 2 pattern, 3 user defined.
    Kind(u8),
    Pattern(String),
    /// Opens or closes the pattern picker (previews with a search box).
    PatternPicker,
    /// The same picker, opened from the ribbon's Hatch tab.
    TabPatternPicker,
    PatternSearch(String),
    PatternFocus(usize),
    /// Enter in the picker's search box: the focused pattern.
    PatternConfirm,
    /// A gradient's choice label (see `GradientKind::choice_label`).
    Gradient(String),
    Angle(String),
    Scale(String),
    Spacing(String),
    Double(bool),
    OriginX(String),
    OriginY(String),
    /// Pick the origin in the drawing.
    PickOrigin,
    Gap(String),
    Method(u8),
    Islands(u8),
    Associative(bool),
    Separate(bool),
    KeepBoundaries(bool),
    /// A colour label, or "Use current".
    Color(String),
    /// A colour label, or "None".
    Background(String),
    GradientColor1(String),
    GradientColor2(String),
    /// A layer name, or "Use current".
    Layer(String),
    /// 0–90, or empty for the current transparency.
    Transparency(String),
    /// HPDRAWORDER, 0–4.
    DrawOrder(u8),
    Annotative(bool),
    /// Inherit Properties: pick a hatch and take its settings.
    Inherit,
    /// remove Boundaries: picks take boundaries away from the hatch (#5071).
    RemoveBoundaries,
    Accept,
    Cancel,
}

/// Numbers as typed, shown until HATCH starts again: a half-typed value
/// ("1.") is kept while only valid ones reach the command.
#[derive(Debug, Clone, Default)]
pub struct Drafts {
    pub angle: Option<String>,
    pub scale: Option<String>,
    pub spacing: Option<String>,
    pub origin_x: Option<String>,
    pub origin_y: Option<String>,
    pub gap: Option<String>,
    pub transparency: Option<String>,
    /// The open pattern picker: its search text, focused card and the
    /// pattern current when it opened.
    pub pattern_picker: Option<(String, usize, String)>,
    /// The open picker hangs from the ribbon's Hatch tab, not the panel.
    pub picker_on_tab: bool,
}

pub const WIDTH: f32 = 290.0;

/// The highest transparency an object takes, in percent.
const MAX_TRANSPARENCY: u8 = 90;

/// What the hatch gets where its settings name nothing of their own.
#[derive(Debug, Clone, Copy, Default)]
pub struct Defaults {
    /// The drawing's current colour.
    pub color: document::types::Color,
    /// The colour the hatch shows in, with ByLayer taken from its layer.
    pub shown: Option<(u8, u8, u8)>,
    /// The transparency it shows with, in percent.
    pub transparency: u8,
}

/// The colour the hatch has or will get, by name.
pub fn hatch_color_label(settings: &HatchSettings, defaults: &Defaults) -> String {
    color_label(settings.color.unwrap_or(defaults.color))
}

/// A square of a colour; an outline alone stands for none.
pub fn color_square<'a>(rgb: Option<(u8, u8, u8)>) -> Element<'a, Message> {
    let fill = rgb.map(|(r, g, b)| iced::Color::from_rgb8(r, g, b));
    container(iced::widget::Space::new())
        .width(14)
        .height(14)
        .style(move |theme: &Theme| container::Style {
            background: fill.map(Background::Color),
            border: Border {
                color: crate::ui::style::chrome::muted(theme),
                width: 1.0,
                radius: 2.0.into(),
            },
            ..Default::default()
        })
        .into()
}

/// Drags the transparency; the box beside it takes it as a number.
pub fn transparency_slider<'a>(
    settings: &HatchSettings,
    defaults: &Defaults,
    width: impl Into<Length>,
) -> Element<'a, Message> {
    let value = settings.transparency.unwrap_or(defaults.transparency);
    iced::widget::slider(0..=MAX_TRANSPARENCY, value.min(MAX_TRANSPARENCY), |percent| {
        Message::HatchPanel(HatchPanelMsg::Transparency(percent.to_string()))
    })
    .width(width)
    .into()
}

pub fn island_code(style: HatchStyleType) -> u8 {
    match style {
        HatchStyleType::Normal => 0,
        HatchStyleType::Outer => 1,
        HatchStyleType::Ignore => 2,
    }
}

pub fn island_style(code: u8) -> HatchStyleType {
    match code {
        1 => HatchStyleType::Outer,
        2 => HatchStyleType::Ignore,
        _ => HatchStyleType::Normal,
    }
}

pub fn kind_code(fill: &HatchFill) -> u8 {
    match fill {
        HatchFill::Solid => 0,
        HatchFill::Gradient(..) => 1,
        HatchFill::Pattern(_) => 2,
        HatchFill::User { .. } => 3,
    }
}

/// "Use current" at the top of the colour and layer lists.
pub fn current_label() -> String {
    crate::tr!("hatch-panel", "use-current")
}

/// "None" at the top of the background list.
pub fn none_label() -> String {
    crate::tr!("hatch-panel", "none")
}

/// A labelled choice in a list, kept by its code.
#[derive(Debug, Clone, PartialEq)]
struct Choice(u8, String);

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

fn choices(keys: &[&str]) -> Vec<Choice> {
    keys.iter()
        .enumerate()
        .map(|(code, key)| {
            Choice(
                code as u8,
                crate::i18n::loader().get_attr("hatch-panel", key),
            )
        })
        .collect()
}

pub(crate) fn number(value: f64) -> String {
    let text = format!("{value:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn field<'a>(
    label: String,
    kind: EntryKind,
    value: String,
    on_input: fn(String) -> HatchPanelMsg,
) -> Element<'a, Message> {
    let input = text_input("", &value)
        .on_input(move |typed| Message::HatchPanel(on_input(typed)))
        .size(12)
        .width(Length::Fill);
    row![
        text(label)
            .size(11)
            .style(crate::ui::style::common::muted_style)
            .width(LABEL_WIDTH),
        crate::ui::style::panel_look::number_checked(input, &value, kind, form::field_style),
    ]
    .spacing(8)
    .align_y(iced::Center)
    .into()
}

fn list<'a>(
    label: String,
    options: Vec<String>,
    selected: String,
    on: fn(String) -> HatchPanelMsg,
) -> Element<'a, Message> {
    form::labeled_pick_list(
        label.into(),
        options,
        Some(selected),
        move |value| Message::HatchPanel(on(value)),
        Length::Fill,
    )
}

/// The pattern's name as a field that opens the preview picker the
/// Properties panel uses.
fn pattern_field<'a>(label: String, name: &str, drafts: &Drafts) -> Element<'a, Message> {
    let head = iced::widget::button(text(name.to_string()).size(12))
        .on_press(Message::HatchPanel(HatchPanelMsg::PatternPicker))
        .style(form::button_style(false))
        .padding([3, 6])
        .width(Length::Fill);
    let head: Element<'a, Message> = head.into();
    let field = with_picker(head, drafts, false, HatchPanelMsg::PatternPicker);
    row![
        text(label)
            .size(11)
            .style(crate::ui::style::common::muted_style)
            .width(LABEL_WIDTH),
        field,
    ]
    .spacing(8)
    .align_y(iced::Center)
    .into()
}

/// `head` with the pattern picker under it while that is open there: on the
/// ribbon's Hatch tab or in the panel.
pub(crate) fn with_picker<'a>(
    head: Element<'a, Message>,
    drafts: &Drafts,
    on_tab: bool,
    toggle: HatchPanelMsg,
) -> Element<'a, Message> {
    match &drafts.pattern_picker {
        Some((search, focus, current)) if drafts.picker_on_tab == on_tab => {
            crate::ui::color_select::drop_down_below(
            head,
            container(crate::ui::properties::hatch_pattern_picker_content(
                search,
                *focus,
                current,
                crate::ui::properties::PatternPickerMessages {
                    search_id: "hatch-panel-pattern-search",
                    on_search: |search| Message::HatchPanel(HatchPanelMsg::PatternSearch(search)),
                    on_confirm: Message::HatchPanel(HatchPanelMsg::PatternConfirm),
                    on_focus: |index| Message::HatchPanel(HatchPanelMsg::PatternFocus(index)),
                    on_changed: |name| Message::HatchPanel(HatchPanelMsg::Pattern(name)),
                },
            ))
            .padding(crate::ui::style::kit_metrics::line())
            .style(crate::ui::kit::menu::frame_style)
            .into(),
            Some(Length::Fixed(crate::ui::properties::PATTERN_PICKER_W)),
            Length::Fixed(crate::ui::properties::PATTERN_PICKER_H),
            Message::HatchPanel(toggle),
            )
        }
        _ => head,
    }
}

/// A swatch of the fill as it is set.
pub(crate) fn preview<'a>(settings: &HatchSettings) -> Element<'a, Message> {
    let swatch = match &settings.fill {
        HatchFill::Gradient(kind, invert) => crate::ui::window::gradient_editor::preview_image(
            crate::ui::window::gradient_editor::fill_preview(
                *kind,
                *invert,
                settings.gradient_colors[0],
                settings.gradient_colors[1],
                settings.angle_deg,
            ),
        ),
        fill => {
            let (_, pattern) = crate::modules::draw::draw::hatch::fill_pattern(
                fill,
                0.0,
                &settings.gradient_colors,
            );
            crate::ui::properties::hatch_pattern_preview(pattern, 32.0)
        }
    };
    container(swatch)
        .height(Length::Fixed(32.0))
        .width(Length::Fill)
        .into()
}

pub fn view<'a>(
    settings: HatchSettings,
    drafts: &'a Drafts,
    defaults: Defaults,
    layers: Vec<String>,
    max_height: f32,
    inherit: bool,
) -> Element<'a, Message> {
    let mut fill = type_rows(&settings, drafts);
    fill = fill.push(preview(&settings));
    // The colours are a section of their own, each beside a square of it.
    fill = fill
        .push(form::hdivider(Length::Fill))
        .push(form::section_label(crate::t!("Colors").into_owned().into()));
    fill = with_colors(fill, &settings, &defaults);
    let mut layer_names = vec![current_label()];
    layer_names.extend(layers);
    let layer = list(
        tr("layer"),
        layer_names,
        settings.layer.clone().unwrap_or_else(current_label),
        HatchPanelMsg::Layer,
    );
    let transparency = field(
        tr("transparency"),
        EntryKind::Count,
        drafts.transparency.clone().unwrap_or_else(|| {
            settings
                .transparency
                .map(|t| t.to_string())
                .unwrap_or_default()
        }),
        HatchPanelMsg::Transparency,
    );
    let transparency = row![
        container(transparency).width(Length::Fixed(LABEL_WIDTH + 8.0 + 44.0)),
        transparency_slider(&settings, &defaults, Length::Fill),
    ]
    .spacing(8)
    .align_y(iced::Center);
    // Near the top, where a short window shows them without scrolling.
    fill = fill
        .push(transparency)
        .push(form::hdivider(Length::Fill))
        .push(layer);
    fill = fill.push(field(
        tr("angle"),
        // The box shows degrees: `common::parse_typed_degrees` reads it.
        EntryKind::Angle,
        drafts
            .angle
            .clone()
            .unwrap_or_else(|| number(settings.angle_deg)),
        HatchPanelMsg::Angle,
    ));
    fill = with_pattern_size(fill, &settings, drafts, inherit);
    let methods = method_rows(settings.method);
    let island_row = island_row(island_code(settings.islands));
    let check = |label: String, on: bool, msg: fn(bool) -> HatchPanelMsg| {
        checkbox(on)
            .label(label)
            .text_size(11)
            .size(14)
            .on_toggle(move |value| Message::HatchPanel(msg(value)))
    };
    let gap = field(
        tr("gap-tolerance"),
        LENGTH,
        drafts
            .gap
            .clone()
            .unwrap_or_else(|| number(settings.gap_tolerance)),
        HatchPanelMsg::Gap,
    );
    let draw_order = draw_order_list(settings.draw_order);
    // Inherit Properties has a row of its own: with longer labels (es-ES
    // "Heredar propiedades") the three buttons do not fit the panel's width
    // and OK was squeezed to a sliver (#5639).
    let buttons = footer_buttons(inherit);
    let fields = column![
        text(crate::tr!("hatch-panel", "title")).size(13),
        fill,
        form::hdivider(Length::Fill),
        form::section_label(tr("boundaries").into()),
        methods,
        form::section_label(tr("islands").into()),
        island_row,
        form::hdivider(Length::Fill),
        check(
            tr("associative"),
            settings.associative,
            HatchPanelMsg::Associative
        ),
        check(tr("separate"), settings.separate, HatchPanelMsg::Separate),
        check(
            tr("keep-boundaries"),
            settings.keep_boundaries,
            HatchPanelMsg::KeepBoundaries
        ),
        check(
            tr("annotative"),
            settings.annotative,
            HatchPanelMsg::Annotative
        ),
        gap,
        draw_order,
    ]
    .spacing(7)
    .padding(iced::Padding { right: 8.0, ..Default::default() });
    // The settings scroll when the drawing area is too short for them (a
    // raised UI scale); OK and Cancel stay below them, always on screen.
    let fields = iced::widget::scrollable(fields)
        .direction(iced::widget::scrollable::Direction::Vertical(
            iced::widget::scrollable::Scrollbar::new().width(4).scroller_width(4),
        ))
        .height(Length::Fluid(iced_core::length::Constraint::Max));
    let body = column![fields, buttons]
        .spacing(7)
        .padding(10)
        .width(Length::Fixed(WIDTH));
    container(body)
        .height(Length::Shrink.max(max_height.max(120.0)))
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.base.color)),
            border: Border {
                color: theme.palette().background.strong.color,
                width: 1.0,
                radius: 6.0.into(),
            },
            text_color: Some(theme.palette().background.base.text),
            ..Default::default()
        })
        .into()
}

fn island_row(islands: u8) -> iced::widget::Row<'static, Message> {
    row![
        form_radio(tr("normal"), 0u8, Some(islands), |code| {
            Message::HatchPanel(HatchPanelMsg::Islands(code))
        }),
        form_radio(tr("outer"), 1u8, Some(islands), |code| {
            Message::HatchPanel(HatchPanelMsg::Islands(code))
        }),
        form_radio(tr("ignore"), 2u8, Some(islands), |code| {
            Message::HatchPanel(HatchPanelMsg::Islands(code))
        }),
    ]
    .spacing(10)
}

fn draw_order_list<'a>(draw_order: u8) -> Element<'a, Message> {
    let orders = choices(&[
        "order-none",
        "order-back",
        "order-front",
        "order-behind",
        "order-in-front",
    ]);
    form::labeled_pick_list(
        tr("draw-order").into(),
        orders.clone(),
        orders.get(draw_order.min(4) as usize).cloned(),
        |choice: Choice| Message::HatchPanel(HatchPanelMsg::DrawOrder(choice.0)),
        Length::Fill,
    )
}

fn tr(key: &str) -> String {
    crate::i18n::loader().get_attr("hatch-panel", key)
}

/// The kind of fill, and the pattern or gradient it takes.
fn type_rows<'a>(settings: &HatchSettings, drafts: &Drafts) -> iced::widget::Column<'a, Message> {
    let kinds = choices(&["solid", "gradient", "pattern", "user-defined"]);
    let kind = form::labeled_pick_list(
        tr("type").into(),
        kinds.clone(),
        kinds.get(kind_code(&settings.fill) as usize).cloned(),
        |choice: Choice| Message::HatchPanel(HatchPanelMsg::Kind(choice.0)),
        Length::Fill,
    );
    let mut fill = column![kind].spacing(7);
    match &settings.fill {
        HatchFill::Pattern(name) => {
            fill = fill.push(pattern_field(tr("pattern"), name, drafts));
        }
        HatchFill::Gradient(gradient, invert) => {
            let names: Vec<String> = GradientKind::CHOICES
                .iter()
                .map(|(kind, inverted)| kind.choice_label(*inverted).to_string())
                .collect();
            fill = fill.push(list(
                tr("gradient"),
                names,
                gradient.choice_label(*invert).to_string(),
                HatchPanelMsg::Gradient,
            ));
        }
        _ => {}
    }
    fill
}

fn color_list<'a>(
    key: &str,
    options: Vec<String>,
    selected: String,
    rgb: Option<(u8, u8, u8)>,
    on: fn(String) -> HatchPanelMsg,
) -> iced::widget::Row<'a, Message> {
    row![list(tr(key), options, selected, on), color_square(rgb)]
        .spacing(6)
        .align_y(iced::Center)
}

/// `fill` with a gradient's stops, or the colour and the background.
fn with_colors<'a>(
    mut fill: iced::widget::Column<'a, Message>,
    settings: &HatchSettings,
    defaults: &Defaults,
) -> iced::widget::Column<'a, Message> {
    if matches!(settings.fill, HatchFill::Gradient(..)) {
        let stops: Vec<String> = COLORS[2..].iter().map(|c| c.to_string()).collect();
        let [first, second] = settings.gradient_colors;
        fill = fill
            .push(color_list(
                "color-1",
                stops.clone(),
                color_label(first),
                first.rgb(),
                HatchPanelMsg::GradientColor1,
            ))
            .push(color_list(
                "color-2",
                stops,
                color_label(second),
                second.rgb(),
                HatchPanelMsg::GradientColor2,
            ));
    } else {
        let mut colors = vec![current_label()];
        colors.extend(COLORS.iter().map(|c| c.to_string()));
        let mut backgrounds = vec![none_label()];
        backgrounds.extend(COLORS.iter().map(|c| c.to_string()));
        fill = fill
            .push(color_list(
                "color",
                colors,
                hatch_color_label(settings, defaults),
                defaults.shown,
                HatchPanelMsg::Color,
            ))
            .push(color_list(
                "background",
                backgrounds,
                settings.background.map_or_else(none_label, color_label),
                settings.background.and_then(|color| color.rgb()),
                HatchPanelMsg::Background,
            ));
    }
    fill
}

/// `fill` with the scale or the line spacing, and the origin.
fn with_pattern_size<'a>(
    mut fill: iced::widget::Column<'a, Message>,
    settings: &HatchSettings,
    drafts: &Drafts,
    inherit: bool,
) -> iced::widget::Column<'a, Message> {
    match settings.fill {
        HatchFill::Pattern(_) => {
            fill = fill.push(field(
                tr("scale"),
                EntryKind::Scalar,
                drafts
                    .scale
                    .clone()
                    .unwrap_or_else(|| number(settings.scale)),
                HatchPanelMsg::Scale,
            ));
        }
        HatchFill::User { spacing, double } => {
            fill = fill
                .push(field(
                    tr("spacing"),
                    LENGTH,
                    drafts.spacing.clone().unwrap_or_else(|| number(spacing)),
                    HatchPanelMsg::Spacing,
                ))
                .push(
                    checkbox(double)
                        .label(tr("double"))
                        .text_size(11)
                        .size(14)
                        .on_toggle(|on| Message::HatchPanel(HatchPanelMsg::Double(on))),
                );
        }
        _ => {}
    }
    if matches!(
        settings.fill,
        HatchFill::Pattern(_) | HatchFill::User { .. }
    ) {
        fill = fill
            .push(field(
                tr("origin-x"),
                LENGTH,
                drafts
                    .origin_x
                    .clone()
                    .unwrap_or_else(|| number(settings.origin[0])),
                HatchPanelMsg::OriginX,
            ))
            .push(field(
                tr("origin-y"),
                LENGTH,
                drafts
                    .origin_y
                    .clone()
                    .unwrap_or_else(|| number(settings.origin[1])),
                HatchPanelMsg::OriginY,
            ));
        // Only while the command picks areas: HATCHEDIT has its own Origin.
        if inherit {
            fill = fill.push(dialog_button(
                tr("pick-origin"),
                Message::HatchPanel(HatchPanelMsg::PickOrigin),
                false,
            ));
        }
    }
    fill
}

/// The ways to say what is hatched.
fn method_rows<'a>(method: u8) -> iced::widget::Column<'a, Message> {
    column![
        form_radio(tr("pick-points"), 0u8, Some(method), |m| {
            Message::HatchPanel(HatchPanelMsg::Method(m))
        }),
        form_radio(tr("select-objects"), 1u8, Some(method), |m| {
            Message::HatchPanel(HatchPanelMsg::Method(m))
        }),
        form_radio(tr("draw-boundary"), 2u8, Some(method), |m| {
            Message::HatchPanel(HatchPanelMsg::Method(m))
        }),
        dialog_button(
            tr("remove-boundaries"),
            Message::HatchPanel(HatchPanelMsg::RemoveBoundaries),
            false
        ),
    ]
    .spacing(4)
}

fn footer_buttons<'a>(inherit: bool) -> iced::widget::Column<'a, Message> {
    column![
        inherit.then(|| dialog_button(
            crate::tr!("hatch-panel", "inherit"),
            Message::HatchPanel(HatchPanelMsg::Inherit),
            false
        )),
        row![
            iced::widget::Space::new().width(Length::Fill),
            dialog_button(
                crate::tr!("hatch-panel", "cancel"),
                Message::HatchPanel(HatchPanelMsg::Cancel),
                false
            ),
            dialog_button(
                crate::tr!("hatch-panel", "ok"),
                Message::HatchPanel(HatchPanelMsg::Accept),
                true
            ),
        ]
        .spacing(6),
    ]
    .spacing(6)
}
