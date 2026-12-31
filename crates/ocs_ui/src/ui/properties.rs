//! Properties panel — OpenCADStudio-style editable object properties.
//!
//! Shows two sections (General + Geometry) for the selected entity.
//! • Layer      → combo_box  (options from document layer table)
//! • Color      → inline color picker  (ByLayer / ByBlock / ACI palette)
//! • Lineweight → combo_box  (standard CAD lineweight list)
//! • Linetype   → read-only for now
//! • Geometry   → text_input per coordinate / dimension field

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::{borrow::Cow, fmt, sync::Arc};

use crate::t;
use crate::ui::kit::{with_name_column, NameColumn};
use crate::ui::style::text as ui_text;
use document::types::{Color as AcadColor, LineWeight};
use document::Handle;
use iced::widget::{
    button, canvas, column, container, mouse_area, row, scrollable, text, text_input,
    tooltip,
};
use iced::{
    mouse, Background, Border, Color, Element, Length, Padding, Point, Rectangle, Size, Theme,
};

// ── Row-height-derived constants ─────────────────────────────────────────
/// Height of a property row: the palette grid's.
const ROW_H: f32 = crate::ui::style::kit_metrics::ROW_H;
const PATTERN_CARD_W: f32 = 158.0;
const PATTERN_PREVIEW_H: f32 = 58.0;
pub const PATTERN_PICKER_W: f32 = 348.0;
pub const PATTERN_PICKER_H: f32 = 720.0;
const LINETYPE_MENU_W: f32 = 220.0;
use crate::ui::dropdown_list::combo_box;
use crate::ui::message::Message;
use crate::scene::model::object::{PropSection, PropValue};
use crate::ui::style::anno_object_scale::AnnoObjectMsg;
use crate::ui::window::options::OptionsMsg;
use crate::ui::messages::ColorWindowMsg;
use crate::ui::messages::ChromeMsg;

pub(crate) const VARIES_LABEL: &str = "*VARIES*";

/// The row with the exceptions of viewports to their view template.
pub const VIEW_TEMPLATE_EXCEPTIONS: &str = "vp_template_exceptions";

/// The field of every row a plugin gives for the selection to edit
/// (API v88); `FieldKey::PluginEdit` and `open_plugin_choice` tell them apart.
pub const PLUGIN_EDIT_FIELD: &str = "plugin_selection_edit";

// ── Linetype item (name + ASCII art for combo_box) ───────────────────────

#[derive(Clone, PartialEq, Debug)]
pub struct LinetypeItem {
    pub name: String,
    pub art: String,
}

pub fn linetype_display_name(name: &str) -> String {
    if name.is_empty() || name.eq_ignore_ascii_case("ByLayer") {
        crate::t!("ByLayer").into_owned()
    } else if name.eq_ignore_ascii_case("ByBlock") {
        crate::t!("ByBlock").into_owned()
    } else {
        name.to_string()
    }
}

impl fmt::Display for LinetypeItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.name.is_empty() && !self.art.is_empty() {
            return f.write_str(&self.art);
        }
        let name = linetype_display_name(&self.name);
        if self.art.is_empty() {
            write!(f, "{name}")
        } else {
            write!(f, "{name}  {}", self.art)
        }
    }
}

// ── Lineweight wrapper (needs ToString for combo_box) ─────────────────────

#[derive(Clone, PartialEq, Debug)]
pub struct LwItem(pub LineWeight);

impl fmt::Display for LwItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            LineWeight::ByLayer => write!(f, "{}", crate::t!("ByLayer")),
            LineWeight::ByBlock => write!(f, "{}", crate::t!("ByBlock")),
            LineWeight::Default => write!(f, "{}", crate::t!("Default")),
            LineWeight::Value(v) => write!(f, "{:.2} mm", v as f64 / 100.0),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct SelectionGroup {
    pub label: String,
    pub handles: Vec<Handle>,
}

impl fmt::Display for SelectionGroup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.label)
    }
}

#[derive(Clone)]
struct HatchPatternPreview {
    pattern: crate::scene::model::hatch_model::HatchPattern,
    padding: f32,
    /// Turns the sample, in radians.
    angle: f32,
}

impl canvas::Program<Message> for HatchPatternPreview {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        use crate::scene::model::hatch_model::{HatchModel, HatchPattern};

        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let pad = self.padding;
        let sample = canvas::Path::rectangle(
            Point::new(pad, pad),
            Size::new(
                (bounds.width - pad * 2.0).max(0.0),
                (bounds.height - pad * 2.0).max(0.0),
            ),
        );
        frame.fill(&sample, crate::ui::style::chrome::surface(theme));

        match &self.pattern {
            HatchPattern::Solid => {
                frame.fill(
                    &sample,
                    crate::ui::style::chrome::text(theme).scale_alpha(0.72),
                );
            }
            HatchPattern::Gradient { .. } => {
                frame.fill(&sample, crate::ui::style::chrome::lit(theme));
            }
            HatchPattern::Pattern(_) => {
                let model = HatchModel {
                    entity: None,
                    effective_layer: None,
                    pattern_origin: None,
                    render_instance: None,
                    world_origin: [0.0, 0.0],
                    boundary: Arc::new(vec![
                        [pad, pad],
                        [bounds.width - pad, pad],
                        [bounds.width - pad, bounds.height - pad],
                        [pad, bounds.height - pad],
                    ]),
                    boundary_wcs: None,
                    fill_plane: None,
                    fill_plane_boundary: None,
                    boundary_exterior: None,
                    boundary_sources: None,
                    boundary_paths: None,
                    style: document::entities::HatchStyleType::Normal,
                    pattern: self.pattern.clone(),
                    name: String::new(),
                    color: [1.0; 4],
                    aci: 0,
                    line_weight_px: 1.0,
                    angle_offset: self.angle,
                    scale: hatch_preview_scale(&self.pattern),
                    draw_depth: 0.0,
                };
                let stroke = canvas::Stroke::default()
                    .with_color(crate::ui::style::chrome::text(theme))
                    .with_width(1.0);
                for segment in model.pattern_segments() {
                    frame.stroke(
                        &canvas::Path::line(
                            Point::new(segment[0][0] as f32, bounds.height - segment[0][1] as f32),
                            Point::new(segment[1][0] as f32, bounds.height - segment[1][1] as f32),
                        ),
                        stroke,
                    );
                }
            }
        }

        frame.stroke(
            &sample,
            canvas::Stroke::default()
                .with_color(crate::ui::style::chrome::border(theme))
                .with_width(1.0),
        );
        vec![frame.into_geometry()]
    }
}

fn hatch_preview_scale(pattern: &crate::scene::model::hatch_model::HatchPattern) -> f32 {
    use crate::scene::model::hatch_model::HatchPattern;

    let HatchPattern::Pattern(families) = pattern else {
        return 1.0;
    };
    let spacing = families
        .iter()
        .filter_map(|family| {
            let spacing = family.dy.abs();
            (spacing > 1.0e-4).then_some(spacing)
        })
        .fold(f32::INFINITY, f32::min);
    if spacing.is_finite() {
        (8.0 / spacing).clamp(0.01, 100.0)
    } else {
        1.0
    }
}

pub fn hatch_pattern_preview(
    pattern: crate::scene::model::hatch_model::HatchPattern,
    height: f32,
) -> Element<'static, Message> {
    canvas(HatchPatternPreview {
        pattern,
        padding: 4.0,
        angle: 0.0,
    })
    .width(Length::Fill)
    .height(height)
    .into()
}

/// A sample that fills its place to the edge, turned by `angle_deg`.
pub fn hatch_pattern_swatch(
    pattern: crate::scene::model::hatch_model::HatchPattern,
    angle_deg: f32,
    height: f32,
) -> Element<'static, Message> {
    canvas(HatchPatternPreview {
        pattern,
        padding: 0.5,
        angle: angle_deg.to_radians(),
    })
    .width(Length::Fill)
    .height(height)
    .into()
}

pub fn compact_hatch_pattern_preview(
    pattern: crate::scene::model::hatch_model::HatchPattern,
) -> Element<'static, Message> {
    canvas(HatchPatternPreview {
        pattern,
        padding: 0.5,
        angle: 0.0,
    })
    .width(Length::Fill)
    .height(ROW_H)
    .into()
}

fn hatch_pattern_matches(
    entry: &crate::scene::model::hatch_patterns::PatternEntry,
    search: &str,
) -> bool {
    let query = search.trim();
    query.is_empty()
        || entry.name.to_lowercase().contains(&query.to_lowercase())
        || entry
            .description
            .to_lowercase()
            .contains(&query.to_lowercase())
}

pub fn filtered_hatch_patterns(
    search: &str,
) -> Vec<&'static crate::scene::model::hatch_patterns::PatternEntry> {
    crate::scene::model::hatch_patterns::catalog()
        .iter()
        .filter(|entry| hatch_pattern_matches(entry, search))
        .collect()
}

/// Messages of a hatch pattern picker; the Properties panel and the Graphic
/// Attributes palette each route them to their own state.
pub struct PatternPickerMessages {
    pub search_id: &'static str,
    pub on_search: fn(String) -> Message,
    pub on_confirm: Message,
    pub on_focus: fn(usize) -> Message,
    pub on_changed: fn(String) -> Message,
}

pub fn hatch_pattern_picker_content<'a>(
    search_value: &str,
    focus: usize,
    current: &str,
    messages: PatternPickerMessages,
) -> Element<'a, Message> {
    let PatternPickerMessages {
        search_id,
        on_search,
        on_confirm,
        on_focus,
        on_changed,
    } = messages;
    let search = text_input(t!("Search patterns…").as_ref(), search_value)
        .id(iced::widget::Id::new(search_id))
        .on_input(on_search)
        .on_submit(on_confirm)
        .size(ui_text::UI)
        .line_height(crate::ui::style::text::line())
        .padding([5, 7])
        .width(Length::Fill);

    let mut grid = column![].spacing(6);
    let visible = filtered_hatch_patterns(search_value);
    for (row_index, pair) in visible.chunks(2).enumerate() {
        let mut cards = row![].spacing(6);
        for (column_index, entry) in pair.iter().enumerate() {
            let index = row_index * 2 + column_index;
            let selected = current.eq_ignore_ascii_case(&entry.name);
            let focused = focus == index;
            let name = entry.name.clone();
            let preview = hatch_pattern_preview(entry.gpu.clone(), PATTERN_PREVIEW_H);
            let card = button(
                column![
                    preview,
                    container(
                        text(crate::ui::text_util::elide(&entry.name, 20))
                            .size(ui_text::UI)
                            .line_height(crate::ui::style::text::line())
                    )
                    .width(Length::Fill)
                    .align_x(iced::Center),
                ]
                .spacing(3),
            )
            .on_press(on_changed(name))
            .style(move |theme: &Theme, status| {
                let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
                let pair = if selected {
                    iced::theme::palette::Pair::new(
                        crate::ui::style::chrome::lit(theme),
                        crate::ui::style::chrome::strong(theme),
                    )
                } else if hovered || focused {
                    iced::theme::palette::Pair::new(
                        crate::ui::style::chrome::hover(theme),
                        crate::ui::style::chrome::strong(theme),
                    )
                } else {
                    iced::theme::palette::Pair::new(
                        crate::ui::style::chrome::surface_raised(theme),
                        crate::ui::style::chrome::text(theme),
                    )
                };
                button::Style {
                    background: Some(Background::Color(pair.color)),
                    text_color: pair.text,
                    border: Border {
                        color: if selected || focused {
                            crate::ui::style::chrome::accent(theme)
                        } else {
                            crate::ui::style::chrome::border(theme)
                        },
                        width: if selected || focused { 2.0 } else { 1.0 },
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .padding(5)
            .width(PATTERN_CARD_W);
            cards = cards.push(mouse_area(card).on_enter(on_focus(index)));
        }
        grid = grid.push(cards);
    }

    let results: Element<'_, Message> = if visible.is_empty() {
        container(
            text(t!("No matching patterns"))
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line())
                .style(hint_text_style),
        )
        .padding(12)
        .width(Length::Fill)
        .center_x(Length::Fill)
        .into()
    } else {
        scrollable(grid)
            .height(Length::Fill)
            .width(Length::Fill)
            .into()
    };
    // Opaque: over the scroll bar and the gaps between cards the picker has
    // no cursor of its own, and the drawing under it would take the pointer.
    iced::widget::opaque(
        container(column![search, results].spacing(7))
            .style(container::bordered_box)
            .padding(8)
            .width(PATTERN_PICKER_W)
            .height(Length::Fixed(PATTERN_PICKER_H)),
    )
}

/// All standard CAD lineweight options for the combobox.
pub fn lw_options() -> Vec<LwItem> {
    [
        LineWeight::ByLayer,
        LineWeight::ByBlock,
        LineWeight::Default,
        LineWeight::Value(0),
        LineWeight::Value(5),
        LineWeight::Value(9),
        LineWeight::Value(13),
        LineWeight::Value(15),
        LineWeight::Value(18),
        LineWeight::Value(20),
        LineWeight::Value(25),
        LineWeight::Value(30),
        LineWeight::Value(35),
        LineWeight::Value(40),
        LineWeight::Value(50),
        LineWeight::Value(53),
        LineWeight::Value(60),
        LineWeight::Value(70),
        LineWeight::Value(80),
        LineWeight::Value(90),
        LineWeight::Value(100),
        LineWeight::Value(106),
        LineWeight::Value(120),
        LineWeight::Value(140),
        LineWeight::Value(158),
        LineWeight::Value(200),
        LineWeight::Value(211),
    ]
    .iter()
    .copied()
    .map(LwItem)
    .collect()
}

/// Edit-buffer / active-field key identifying which value a row edits. Geometry
/// and common fields key on their `&'static str` field name; block attribute
/// rows key on the attribute's tag. One typed enum replaces the old
/// `\x01attr\x01…` sentinel prefix, so the two key namespaces can't collide by
/// construction.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FieldKey {
    /// A geometry / common editable value field, keyed by its field name.
    Geom(&'static str),
    BlockParameter(crate::scene::model::object::BlockParameterKey),
    /// A block attribute value field, keyed by its tag.
    Attr(String, usize),
    /// A plugin class parameter value field (API v14), keyed by the
    /// declared parameter name.
    PluginParam(String),
    /// A plugin's editable selection row (API v88), keyed by its
    /// `PropValue::PluginEdit` key.
    PluginEdit(String),
    /// One column of one named-parameter row, keyed by its stable
    /// `ParameterTable::iter()` position (see `PropValue::ParamRow`'s doc
    /// comment for why index rather than name).
    Param(usize, crate::ui::window::named_parameters::ParamField),
}

impl FieldKey {
    /// The text-input widget id backing this key in the palette and in Quick
    /// Properties (the shape used by the row renderer and the `PropSyncActive`
    /// handler).
    pub fn widget_id(&self) -> iced::widget::Id {
        iced::widget::Id::from(self.widget_name())
    }

    /// The id of the same field in the tooltip of an object. It is on screen
    /// with the palette, of another object: the keyboard goes to one of them.
    pub fn tooltip_id(&self) -> iced::widget::Id {
        iced::widget::Id::from(format!("tooltip-{}", self.widget_name()))
    }

    fn widget_name(&self) -> String {
        use crate::ui::window::named_parameters::ParamField;
        match self {
            FieldKey::Geom(field) => format!("props-geom-field-{field}"),
            FieldKey::BlockParameter(key) => format!(
                "props-block-{}-{}-{}-{}-{:?}-{:?}-{:?}",
                key.document,
                key.definition,
                key.insert,
                key.parameter,
                key.component,
                key.batch_generation,
                key.editor_session
            ),
            FieldKey::Attr(tag, nth) => format!("props-attr-field-{tag}#{nth}"),
            FieldKey::PluginParam(name) => format!("props-plugin-param-field-{name}"),
            FieldKey::PluginEdit(key) => format!("props-plugin-edit-{key}"),
            FieldKey::Param(index, ParamField::Name) => format!("props-param-field-{index}-name"),
            FieldKey::Param(index, ParamField::Formula) => {
                format!("props-param-field-{index}-formula")
            }
        }
    }
}

/// Edit-buffer / active-field key for a block attribute value, keyed by its
/// tag and its index among the attributes with that tag. Kept in one place so
/// the live-input handler and the row renderer agree.
pub fn attr_edit_key(tag: &str, nth: usize) -> FieldKey {
    FieldKey::Attr(tag.to_string(), nth)
}

/// Edit-buffer / active-field key for a plugin class parameter value field,
/// keyed by the declared parameter name (the AttrText precedent).
pub fn plugin_param_edit_key(name: &str) -> FieldKey {
    FieldKey::PluginParam(name.to_string())
}

/// Text-input widget id for a geometry/common editable value field. The same
/// id (built from the `&'static str` key) is used by the row renderer to tag
/// the input and by the update handler to focus / select it on click.
pub fn prop_geom_field_id(field: &'static str) -> iced::widget::Id {
    FieldKey::Geom(field).widget_id()
}

/// Text-input widget id for a block attribute value field, keyed by the tag
/// and its index among the attributes with that tag.
pub fn prop_attr_field_id(tag: &str, nth: usize) -> iced::widget::Id {
    attr_edit_key(tag, nth).widget_id()
}

/// Keeps the active-row highlight keyed to real keyboard focus: returns true
/// only while the currently-focused widget IS the text input of the active
/// field. Focus on any other widget (another property field, a non-property
/// widget, or nothing at all) clears the marker. Setting the key for a newly
/// focused property field is handled by the `PropSyncActive` handler before
/// this runs.
pub fn active_key_focused(
    active_key: Option<&FieldKey>,
    focused: Option<&iced::widget::Id>,
) -> bool {
    match (active_key, focused) {
        (Some(key), Some(focused_id)) => {
            focused_id == &key.widget_id() || focused_id == &key.tooltip_id()
        }
        _ => false,
    }
}

/// Precomputes the focused-id → [`FieldKey`] map for every editable value row
/// in the given sections. Building it once when the panel's sections are
/// assembled lets a `PropSyncActive` event map a focused text-input id back to
/// its field key in O(1) instead of re-scanning the sections, enabling
/// select-all-on-focus for both text inputs and edit-choices (e.g. transparency).
pub fn build_field_key_map(sections: &[PropSection]) -> HashMap<iced::widget::Id, FieldKey> {
    field_keys_by(sections, FieldKey::widget_id)
}

/// [`build_field_key_map`] for the tooltip of an object.
pub fn tooltip_field_key_map(sections: &[PropSection]) -> HashMap<iced::widget::Id, FieldKey> {
    field_keys_by(sections, FieldKey::tooltip_id)
}

fn field_keys_by(
    sections: &[PropSection],
    id: fn(&FieldKey) -> iced::widget::Id,
) -> HashMap<iced::widget::Id, FieldKey> {
    let mut map = HashMap::default();
    for section in sections {
        for prop in &section.props {
            for key in prop_field_keys(prop) {
                map.insert(id(&key), key);
            }
        }
    }
    map
}

/// The typed-value fields one row holds, in their order on screen.
fn prop_field_keys(prop: &crate::scene::model::object::Property) -> Vec<FieldKey> {
    match &prop.value {
        PropValue::EditText(_)
        | PropValue::EditNumber(..)
        | PropValue::PlainText(_)
        | PropValue::EditChoice { .. } => {
            vec![FieldKey::Geom(prop.field)]
        }
        PropValue::AttrText { tag, nth, .. } => vec![FieldKey::Attr(tag.clone(), *nth)],
        PropValue::PluginParam {
            name,
            editable: true,
            ..
        } => vec![FieldKey::PluginParam(name.clone())],
        PropValue::PluginEdit { key, options, .. } if options.is_empty() => {
            vec![FieldKey::PluginEdit(key.clone())]
        }
        PropValue::BlockNumber { key, .. } => vec![FieldKey::BlockParameter(*key)],
        PropValue::ParamRow { index, .. } => {
            use crate::ui::window::named_parameters::ParamField;
            vec![
                FieldKey::Param(*index, ParamField::Name),
                FieldKey::Param(*index, ParamField::Formula),
            ]
        }
        _ => Vec::new(),
    }
}

/// Returns a task that sweeps the widget tree for the currently-focused widget
/// and reports its `Id` via [`|v0| Message::Prop(PropMsg::SyncActive(v0))`], which the update
/// handler uses to reconcile the active-row marker against real focus. Mirrors
/// the `WebFieldCopy` operation idiom: `focusable` fires for every focusable
/// widget, and we record the one that `is_focused()`.
pub fn sync_active_field_task() -> iced::Task<Message> {
    focused_widget_task(|v0| Message::Prop(PropMsg::SyncActive(v0)))
}

/// Ask the widget tree which field holds keyboard focus.
pub fn focused_widget_task(
    on_result: fn(Option<iced::advanced::widget::Id>) -> Message,
) -> iced::Task<Message> {
    use iced::advanced::widget::operation::{Focusable, Outcome};
    use iced::advanced::widget::{Id, Operation};
    #[derive(Default)]
    struct FocusedId {
        focused: Option<Id>,
    }
    impl Operation<Option<Id>> for FocusedId {
        fn focusable(
            &mut self,
            id: Option<&Id>,
            _bounds: iced::Rectangle,
            state: &mut dyn Focusable,
        ) {
            if state.is_focused() && self.focused.is_none() {
                self.focused = id.cloned();
            }
        }
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Option<Id>>)) {
            operate(self);
        }
        fn finish(&self) -> Outcome<Option<Id>> {
            Outcome::Some(self.focused.clone())
        }
    }
    iced::advanced::widget::operate(FocusedId::default()).map(on_result)
}

/// A translated choice label paired with the unchanged value it stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalizedChoice {
    pub raw: String,
    label: String,
}

impl LocalizedChoice {
    pub fn new(raw: String) -> Self {
        // "Color 8" names an index colour: the number stays as written.
        let label = raw
            .strip_prefix("Color ")
            .filter(|number| number.parse::<u8>().is_ok())
            .map(|number| crate::tf!("Color {n}", n = number).into_owned())
            .unwrap_or_else(|| crate::i18n::translate(&raw).into_owned());
        Self { raw, label }
    }
}

impl fmt::Display for LocalizedChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

/// Translate built-in choices, leaving the drawing's own names alone.
pub(crate) fn choice_label(field: &str, raw: &str) -> String {
    if (field.starts_with("ext_civil_") && field.ends_with("_style"))
        || (field == "material" && !matches!(raw, "ByLayer" | "ByBlock" | "Global"))
        || (field == "plot_style" && !matches!(raw, "ByLayer" | "ByBlock" | "ByColor" | "Normal"))
        || (field == "view_plot_style_table" && raw != "None")
        || field == "view_annotation_scale"
    {
        raw.to_string()
    } else {
        LocalizedChoice::new(raw.to_string()).to_string()
    }
}

/// Editable choices can also be block names. Only transparency has
/// translatable presets. The message sent on selection keeps the raw value.
fn edit_choice_label<'a>(field: &str, raw: &'a str) -> Cow<'a, str> {
    match (field, raw) {
        ("transparency", "ByLayer" | "ByBlock") => t!(raw),
        _ => Cow::Borrowed(raw),
    }
}

/// Keep the model's mixed-value marker out of both the display and the edit buffer.
fn property_input<'a>(
    placeholder: &str,
    current: &str,
    typed: Option<&str>,
) -> text_input::TextInput<'a, Message> {
    if current == VARIES_LABEL {
        text_input(t!("Varies").as_ref(), typed.unwrap_or_default())
    } else {
        text_input(placeholder, typed.unwrap_or(current))
    }
}

fn display_value(raw: &str) -> Cow<'_, str> {
    match raw {
        VARIES_LABEL => t!("Varies"),
        _ => Cow::Borrowed(raw),
    }
}

mod quick;
pub use quick::{BoxState, PropBox, RolloverMsg};

// ── PropertiesPanel ───────────────────────────────────────────────────────

#[derive(Clone)]
pub struct PropertiesPanel {
    pub sections: Vec<PropSection>,
    pub title: String,
    pub selection_groups: Vec<SelectionGroup>,
    pub selected_group: Option<SelectionGroup>,
    /// Linetype items (name + ASCII art) from the document — used for combo_box options.
    pub linetype_items: Vec<LinetypeItem>,
    pub selection_group_combo: combo_box::State<SelectionGroup>,
    pub layer_combo: combo_box::State<String>,
    pub lineweight_combo: combo_box::State<LwItem>,
    pub linetype_combo: combo_box::State<LinetypeItem>,
    /// Whether the visual hatch-pattern picker is open.
    pub hatch_pattern_picker_open: bool,
    /// Case-insensitive filter for the visual hatch-pattern picker.
    pub hatch_pattern_search: String,
    /// Keyboard/hover focus inside the filtered visual pattern grid.
    pub hatch_pattern_focus: usize,
    /// In-progress text edits keyed by [`FieldKey`].
    pub edit_buf: HashMap<FieldKey, String>,
    /// Named sources for the selected object's editable numeric rows.
    pub property_links: HashMap<&'static str, Option<String>>,
    /// Entity handles this panel was built for. `refresh_properties` compares
    /// it against the new selection to decide whether an uncommitted `edit_buf`
    /// may carry over: same selection → keep (survive a commit-triggered
    /// rebuild); different selection → drop, so a stale value can't display or
    /// commit onto a different entity (e.g. two title blocks sharing a `REV1`
    /// tag).
    pub source_handles: Vec<Handle>,
    /// Identifies the reference selection used to build batch property rows.
    pub block_batch_generation: u64,
    /// Definition shown by the no-selection Block section, separate from entity targets.
    pub block_definition: Option<Handle>,
    /// Whether the quick color picker dropdown is open.
    pub color_picker_open: bool,
    /// Whether the MTEXT background-colour picker dropdown is open. Separate
    /// from `color_picker_open` so the entity colour and the background colour
    /// pickers are independent.
    pub bg_color_picker_open: bool,
    /// Field name of the generic per-field colour picker currently open (e.g. a
    /// hatch gradient colour), or `None`. Keeps each field's picker independent.
    pub open_color_field: Option<String>,
    /// Which vertex a multi-vertex entity (polyline) is focused on — driven by
    /// the Current Vertex ◀ / ▶ stepper. Reset to 0 when the selection changes.
    pub prop_vertex: usize,
    /// Draw the Current Vertex indicator only after the user changes the
    /// stepper for the current selection.
    pub prop_vertex_indicator_active: bool,
    /// Coordinate groups ("Position", "Scale", …) the user expanded into their
    /// component X/Y/Z rows. Collapsed by default; keyed `section:base` and
    /// carried across panel rebuilds so the state survives edits and selection
    /// changes.
    pub expanded_groups: HashSet<String>,
    /// Property sections the user collapsed. This is a rendered copy of the
    /// app-wide preference, allowing every open document panel to share it.
    /// Empty by default, meaning every section is initially shown.
    pub collapsed_sections: HashSet<String>,
    /// The editable-dropdown row (block Name, Transparency) whose option list
    /// is open, by field.
    pub edit_choice_open: Option<&'static str>,
    /// The open dynamic-value list (block table / flip / lookup), as its row
    /// and whether it belongs to the Quick Properties surface — the same row
    /// is instantiated on both surfaces, so the pair tells them apart.
    pub open_block_picker: Option<(crate::scene::model::object::BlockParameterKey, bool)>,
    /// The open generic-choice row, as its field and whether it belongs to the
    /// Quick Properties surface. The open state lives in the panel, not in
    /// widget state, so the list opens under its own cell and its height
    /// follows the options it holds.
    pub open_choice: Option<(&'static str, bool)>,
    /// Which plugin choice row (API v88) is open while `open_choice` holds
    /// [`PLUGIN_EDIT_FIELD`]: those rows share that one field.
    pub open_plugin_choice: Option<String>,
    /// The open dropdown belongs to Quick Properties, not the docked panel:
    /// both render these rows, and two open copies swallow each other's
    /// clicks (#1766).
    pub picker_in_quick: bool,
    /// Set while `quick_view` builds its rows.
    pub rendering_quick: std::cell::Cell<bool>,
    /// Width of the panel whose rows are being built (the docked palette
    /// or Quick Properties), for sizing a row's dropdown list.
    pub rendering_width: std::cell::Cell<f32>,
    /// The layers of the objects shown (the current layer without any).
    pub shown_layers: Vec<String>,
    /// The colour ByLayer stands for: the one colour of `shown_layers`, set
    /// by the app before it draws the panel. `None` where they differ.
    pub by_layer_color: std::cell::Cell<Option<Color>>,
    /// The row selected by pressing its name, keyed `section/name`. Its
    /// name cell is lit and its combo / pick buttons show.
    pub selected_row: Option<String>,
    /// Field key of the value row currently being edited, or `None`. Marked when
    /// the user focuses an editable value field and cleared on commit / when the
    /// selection changes, so the active row can be highlighted. Geometry fields
    /// use [`FieldKey::Geom`]; attribute rows use [`FieldKey::Attr`].
    pub active_field: Option<FieldKey>,
    /// Focused-text-input id → [`FieldKey`] for the editable value rows in
    /// [`PropertiesPanel::sections`], precomputed by [`build_field_key_map`]
    /// when the panel is rebuilt. Gives the `PropSyncActive` handler an O(1)
    /// id→key lookup. Derived from `sections`: rebuild it alongside them.
    pub field_key_by_id: HashMap<iced::widget::Id, FieldKey>,
    /// This is the panel of the tooltip of an object.
    pub in_tooltip: bool,
    /// The list of a layer, linetype or lineweight row is open.
    pub combo_open: bool,
    /// How Quick Properties stands for this selection.
    pub quick: BoxState,
}

impl Default for PropertiesPanel {
    fn default() -> Self {
        Self {
            sections: vec![],
            title: String::new(),
            selection_groups: vec![],
            selected_group: None,
            linetype_items: vec![],
            selection_group_combo: combo_box::State::new(vec![]),
            layer_combo: combo_box::State::new(vec![]),
            lineweight_combo: combo_box::State::new(lw_options()),
            linetype_combo: combo_box::State::new(vec![]),
            hatch_pattern_picker_open: false,
            hatch_pattern_search: String::new(),
            hatch_pattern_focus: 0,
            edit_buf: HashMap::default(),
            property_links: HashMap::default(),
            source_handles: vec![],
            block_batch_generation: 0,
            block_definition: None,
            color_picker_open: false,
            bg_color_picker_open: false,
            open_color_field: None,
            prop_vertex: 0,
            prop_vertex_indicator_active: false,
            expanded_groups: HashSet::default(),
            collapsed_sections: HashSet::default(),
            edit_choice_open: None,
            open_block_picker: None,
            open_choice: None,
            open_plugin_choice: None,
            picker_in_quick: false,
            rendering_quick: std::cell::Cell::new(false),
            rendering_width: std::cell::Cell::new(0.0),
            shown_layers: vec![],
            by_layer_color: std::cell::Cell::new(None),
            selected_row: None,
            active_field: None,
            field_key_by_id: HashMap::default(),
            in_tooltip: false,
            combo_open: false,
            quick: BoxState::default(),
        }
    }
}

impl PropertiesPanel {
    pub fn empty() -> Self {
        Self {
            title: t!("No selection").into_owned(),
            ..Default::default()
        }
    }

    /// The id of the text input of `key` in this panel.
    pub fn field_id(&self, key: &FieldKey) -> iced::widget::Id {
        if self.in_tooltip {
            key.tooltip_id()
        } else {
            key.widget_id()
        }
    }

    /// Maps a focused text-input widget id back to the [`FieldKey`] of that
    /// property row, if the id belongs to an editable value field currently
    /// shown. O(1) via the [`PropertiesPanel::field_key_by_id`] map.
    pub fn prop_field_key_for_id(&self, id: &iced::widget::Id) -> Option<FieldKey> {
        self.field_key_by_id.get(id).cloned()
    }

    /// The typed-value fields Tab steps through, top to bottom: only the ones
    /// on screen, so a collapsed section or coordinate group is skipped as
    /// `render_section` skips it.
    pub fn tab_order(&self) -> Vec<FieldKey> {
        self.tab_order_of(|section| !self.collapsed_sections.contains(&section.title), |_| true)
    }

    /// [`Self::tab_order`] of the sections and rows that are shown.
    fn tab_order_of(
        &self,
        open: impl Fn(&PropSection) -> bool,
        shown: impl Fn(&crate::scene::model::object::Property) -> bool,
    ) -> Vec<FieldKey> {
        let mut keys = Vec::new();
        for section in &self.sections {
            if !open(section) {
                continue;
            }
            for group in property_groups(section) {
                let prop = &group[0];
                if !shown(prop) {
                    continue;
                }
                if group.len() > 1 {
                    let base = coord_base(&prop.label);
                    let key = format!("{}:{}", section.title, base);
                    if self.expanded_groups.contains(&key) {
                        for prop in group {
                            keys.extend(prop_field_keys(prop));
                        }
                    }
                } else {
                    keys.extend(prop_field_keys(prop));
                }
            }
        }
        keys
    }

    /// Whether the open dropdown belongs to the surface being built.
    fn picker_here(&self) -> bool {
        self.picker_in_quick == self.rendering_quick.get()
    }

    /// Close every list or picker the panel can leave open. A caller that is
    /// about to open one of them clears the rest, so two overlays never stack.
    pub fn close_popups(&mut self) {
        self.color_picker_open = false;
        self.bg_color_picker_open = false;
        self.open_color_field = None;
        self.hatch_pattern_picker_open = false;
        self.hatch_pattern_search.clear();
        self.edit_choice_open = None;
        self.open_block_picker = None;
        self.open_choice = None;
    }

    pub fn selected_handles(&self) -> Vec<Handle> {
        self.selected_group
            .as_ref()
            .map(|group| group.handles.clone())
            .unwrap_or_default()
    }

    pub fn view(&self, width: f32, chrome: crate::ui::dock::Chrome) -> Element<'_, Message> {
        use crate::ui::dock::PanelId;
        self.rendering_width.set(width);
        // ── Header ──────────────────────────────────────────────────────────
        let header =
            crate::ui::dock::title_bar(PanelId::Properties, t!("Properties").into_owned(), chrome);

        // ── Title bar (entity type / "No Selection") ─────────────────────
        let title_content: Element<'_, Message> = if self.selection_groups.is_empty() {
            text(crate::ui::text_util::elide(&self.title, 34))
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line())
                .style(muted_text_style)
                .into()
        } else {
            combo_box(
                &self.selection_group_combo,
                "",
                self.selected_group.as_ref(),
                |v0| Message::Prop(PropMsg::SelectionGroupChanged(v0)),
            )
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .padding([2, 6])
            .input_style(combo_input_style)
            .menu_style(crate::ui::kit::pick_menu_style)
            .menu_style(crate::ui::kit::pick_menu_style)
            .on_open(Message::Prop(PropMsg::ColorPickerClose))
            .width(Length::Fill)
            .into()
        };

        // The object list box, inset as far as the grid below it.
        let title_bar = container(
            container(title_content)
                .style(crate::ui::kit::combo_container_style)
                .width(Length::Fill)
                .height(Length::Fixed(crate::ui::style::kit_metrics::TOOL_H))
                .padding([0.0, crate::ui::style::kit_metrics::CELL_PAD_X])
                .align_y(iced::Center),
        )
        .width(Length::Fill)
        .padding(Padding {
            top: crate::ui::style::kit_metrics::TOP_INSET,
            bottom: crate::ui::style::kit_metrics::TOOL_GAP,
            left: crate::ui::style::kit_metrics::GRID_INSET_L,
            right: crate::ui::style::kit_metrics::GRID_INSET_R,
        });

        // ── Content ─────────────────────────────────────────────────────────
        let content: Element<'_, Message> = if self.sections.is_empty() {
            crate::ui::kit::empty_state(t!("Select an object to view properties"))
        } else {
            let names = NameColumn::Palette(self.palette_name_width(width));
            let col = with_name_column(names, || {
                column(
                    self.sections
                        .iter()
                        .map(|section| self.render_section(section)),
                )
            });
            crate::ui::kit::scroll_area(col.width(Length::Fill))
                .map(|message| tag_picker(false, message))
        };

        container(column![header, title_bar, content])
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(crate::ui::style::chrome::surface(theme))),
                text_color: Some(crate::ui::style::chrome::text(theme)),
                ..Default::default()
            })
            .width(Length::Fixed(width))
            .height(Length::Fill)
            .into()
    }

    // ── Section renderer ──────────────────────────────────────────────────

    /// Keep a common divider for all visible rows. Leave at least half the
    /// space for editing values and let longer names wrap in a narrow dock.
    fn palette_name_width(&self, width: f32) -> f32 {
        use crate::ui::style::{kit_metrics as km, text_metrics};
        let frame = km::GRID_INSET_L + km::GRID_INSET_R + km::INDENT + 3.0 * km::LINE;
        let cells = (width - frame).max(0.0);
        // The colour field needs a swatch and an arrow around its translated
        // value. Keep the divider stable when a different colour is picked.
        let by_layer = text_metrics::width(&t!("ByLayer"), ui_text::UI, false);
        let values = (by_layer + quick::SWATCH_ROOM).clamp(cells * 0.5, cells * 0.6);
        let limit = (cells - values).floor().min(km::NAME_COL_MOST_W);
        let mut widest = km::NAME_COL_W;
        for section in &self.sections {
            if self.collapsed_sections.contains(&section.title) {
                continue;
            }
            for group in property_groups(section) {
                if widest >= limit {
                    return limit;
                }
                let prop = &group[0];
                let (name, extra) = match &prop.value {
                    PropValue::ParamRow { .. }
                    | PropValue::ParamAddRow
                    | PropValue::ParamsVisibilityToggle(_)
                    | PropValue::EntityLink { .. } => continue,
                    PropValue::AttrText { tag, .. } => (tag.as_str(), 0.0),
                    PropValue::PluginParam {
                        name,
                        editable: true,
                        ..
                    } => (name.as_str(), 0.0),
                    _ if group.len() > 1 => (coord_base(&prop.label), km::CARET + km::TOOL_GAP),
                    _ => (prop.label.as_str(), 0.0),
                };
                let text = text_metrics::width(name, ui_text::UI, false);
                widest = widest.max(text + extra + 2.0 * km::CELL_PAD_X + 1.0);
            }
        }
        widest.min(limit)
    }

    fn render_section<'a>(&'a self, section: &'a PropSection) -> Element<'a, Message> {
        let collapsed = self.collapsed_sections.contains(&section.title);
        let hdr = crate::ui::kit::category_bar(
            section.title.clone(),
            collapsed,
            Message::Prop(PropMsg::SectionToggle(section.title.clone())),
        );
        let mut col = column![hdr].spacing(0);
        if collapsed {
            return col.into();
        }

        for row in self.section_rows(section, &|_| true) {
            col = col.push(row);
        }
        col.into()
    }

    /// The rows of `section` that `shown` lets through.
    fn section_rows<'a>(
        &'a self,
        section: &'a PropSection,
        shown: &dyn Fn(&crate::scene::model::object::Property) -> bool,
    ) -> Vec<Element<'a, Message>> {
        let mut rows = Vec::new();
        // Consecutive "<Base> X / <Base> Y [/ <Base> Z]" text rows collapse
        // into one clickable summary row; clicking expands the components.
        for group in property_groups(section) {
            let prop = &group[0];
            if !shown(prop) {
                continue;
            }
            if group.len() > 1 {
                let base = coord_base(&prop.label);
                let key = format!("{}:{}", section.title, base);
                let expanded = self.expanded_groups.contains(&key);
                self.building_row(&section.title, base);
                let joined = group
                    .iter()
                    .map(prop_text_value)
                    .collect::<Vec<_>>()
                    .join(", ");
                rows.push(render_group_row(base, key, expanded, joined));
                if expanded {
                    for prop in group {
                        self.building_row(&section.title, &prop.label);
                        rows.push(self.render_prop_row(prop, coord_component(&prop.label)));
                    }
                }
            } else {
                self.building_row(&section.title, &prop.label);
                rows.push(self.render_prop_row(prop, &prop.label));
            }
        }

        crate::ui::kit::building_row(None, false);
        rows
    }

    /// Note the row `section/name` about to be built (see
    /// [`crate::ui::kit::building_row`]).
    fn building_row(&self, section: &str, name: &str) {
        let key = format!("{section}/{name}");
        let selected = self.selected_row.as_deref() == Some(key.as_str());
        crate::ui::kit::building_row(Some(Message::Prop(PropMsg::RowSelect(key))), selected);
    }

    /// Render one property row with an explicit display label (the grouped
    /// coordinate rows shorten "Position X" to "X").
    fn render_prop_row<'a>(
        &'a self,
        prop: &'a crate::scene::model::object::Property,
        label: &'a str,
    ) -> Element<'a, Message> {
        match &prop.value {
            PropValue::BlockNumber {
                key,
                value,
                description,
            } => {
                let field = FieldKey::BlockParameter(*key);
                let varies = crate::tr!("common", "varies");
                let mixed = key.batch_generation.is_some() && value == &varies;
                let display = self
                    .edit_buf
                    .get(&field)
                    .map(String::as_str)
                    .unwrap_or(if mixed { "" } else { value });
                let key = *key;
                let input = text_input(if mixed { &varies } else { "" }, display)
                    .id(self.field_id(&field))
                    .on_input(move |value| Message::Prop(PropMsg::BlockInput { key, value }))
                    .on_submit(Message::Prop(PropMsg::BlockCommit(key)))
                    .size(ui_text::UI)
                    .line_height(crate::ui::style::text::line())
                    .style(text_input_style)
                    .padding(crate::ui::kit::FIELD_PAD)
                    .width(Length::Fill);
                let row = prop_row_with_active(
                    label,
                    input.into(),
                    self.active_field.as_ref() == Some(&field),
                );
                if description.is_empty() {
                    row
                } else {
                    crate::ui::kit::tooltip(
                        row,
                        description.as_str(),
                        crate::ui::kit::TipPosition::Top,
                    )
                }
            }
            PropValue::BlockChoice {
                key,
                selected,
                options,
                description,
            } => {
                let key = *key;
                let quick = self.rendering_quick.get();
                let open = self.open_block_picker == Some((key, quick));
                let shown = choice_cell_text(options, *selected);
                let head = crate::ui::kit::dropdown_head(
                    shown,
                    false,
                    open,
                    Message::Prop(PropMsg::BlockPickerToggle { key, quick }),
                );
                // A drawing can hold thousands of blocks: the rows and their
                // width are built only while the list is open, not per frame.
                let (rows, width) = if open {
                    let rows = options
                        .iter()
                        .enumerate()
                        .map(|(index, option)| {
                            crate::ui::kit::dropdown_option(
                                option.as_str(),
                                option.as_str(),
                                Message::Prop(PropMsg::BlockChoice { key, index }),
                                index == *selected,
                            )
                        })
                        .collect();
                    (rows, self.list_width(options.iter().map(String::as_str)))
                } else {
                    (Vec::new(), 0.0)
                };
                let list = crate::ui::dropdown_list::DropdownList::new(rows)
                    .selected((open && *selected < options.len()).then_some(*selected))
                    .on_escape(Message::Prop(PropMsg::BlockPickerDismiss { key, quick }));
                // The overlay reports its own Escape before the global shortcut
                // repeats it; a distinct dismiss message lets the later repeat
                // be swallowed with the list already closed.
                let value = crate::ui::kit::dropdown(
                    head,
                    list,
                    width,
                    Message::Prop(PropMsg::BlockPickerDismiss { key, quick }),
                    open,
                );
                let row = prop_row_widget(label, value);
                if description.is_empty() {
                    row
                } else {
                    crate::ui::kit::tooltip(
                        row,
                        description.as_str(),
                        crate::ui::kit::TipPosition::Top,
                    )
                }
            }
            PropValue::ColorChoice(color) => self.render_color_row(label, prop.field, *color, None),
            PropValue::NamedColorChoice { color, name } => {
                self.render_color_row(label, prop.field, *color, Some(name))
            }
            PropValue::ColorVaries => self.render_color_varies_row(label),
            PropValue::LayerChoice(layer) => self.render_layer_row(label, layer),
            PropValue::LwChoice(lw) => self.render_lw_row(label, *lw),
            PropValue::FieldLwChoice { field, value } => {
                self.render_field_lw_row(label, field, *value)
            }
            PropValue::FieldLwVaries { field } => self.render_field_lw_varies_row(label, field),
            PropValue::LwVaries => self.render_lw_varies_row(label),
            PropValue::LinetypeChoice(lt) => self.render_linetype_row(label, lt),
            PropValue::Choice { selected, options } => {
                self.render_choice_row(label, prop.field, selected, options)
            }
            PropValue::ChoiceWithTooltip {
                selected,
                options,
                tooltip: description,
            } => {
                let row = self.render_choice_row(label, prop.field, selected, options);
                if description.is_empty() {
                    row
                } else {
                    crate::ui::kit::tooltip(
                        row,
                        description.as_str(),
                        crate::ui::kit::TipPosition::Top,
                    )
                }
            }
            PropValue::EditChoice { value, options } => {
                self.render_edit_choice_row(label, prop.field, value, options)
            }
            PropValue::BoolToggle { field, value } => render_bool_row(label, field, *value),
            PropValue::Stepper { display, .. } => render_stepper_row(label, display),
            PropValue::EditText(val) | PropValue::PlainText(val) => {
                self.render_edit_row(label, prop.field, val, None)
            }
            PropValue::EditNumber(val, kind) => {
                self.render_edit_row(label, prop.field, val, Some(*kind))
            }
            PropValue::Hyperlink(val) => render_hyperlink_row(label, val),
            PropValue::ReadOnly(val) if prop.field == "annotative_scale" => {
                render_annotative_scale_row(label, val)
            }
            PropValue::ReadOnly(val) if prop.field == VIEW_TEMPLATE_EXCEPTIONS => {
                render_template_exceptions_row(label, val)
            }
            PropValue::ReadOnly(val) if prop.field == "plot_style" && val != VARIES_LABEL => {
                render_ro_row(label, &choice_label(prop.field, val))
            }
            PropValue::ReadOnly(val) => render_ro_row(label, val),
            PropValue::ReadOnlyWithTooltip { value, tooltip } => {
                render_ro_with_tooltip_row(label, value, tooltip)
            }
            PropValue::HatchPatternChoice(current) => self.render_hatch_pattern_row(label, current),
            PropValue::AttrText { tag, nth, value } => self.render_attr_row(tag, *nth, value),
            PropValue::PluginParam {
                name,
                value,
                editable,
            } => {
                if *editable {
                    self.render_plugin_param_row(name, value)
                } else {
                    render_ro_row(label, value)
                }
            }
            PropValue::PluginEdit {
                key,
                value,
                mixed,
                options,
            } => {
                if options.is_empty() {
                    self.render_plugin_edit_row(label, key, value, *mixed)
                } else {
                    self.render_plugin_choice_row(label, key, value, *mixed, options)
                }
            }
            PropValue::EntityLink {
                id,
                handles,
                conflicting,
            } => render_entity_link_row(label, *id, handles.clone(), *conflicting),
            PropValue::ParamRow {
                index,
                name,
                formula,
                resolved,
            } => self.render_param_row(*index, name, formula, resolved),
            PropValue::ParamAddRow => render_param_add_row(),
            PropValue::ParamsVisibilityToggle(value) => render_params_visibility_toggle_row(*value),
        }
    }

    // ── Layer row (combo_box) ─────────────────────────────────────────────

    fn render_layer_row<'a>(&'a self, label: &'a str, current: &'a str) -> Element<'a, Message> {
        let selected = if current == VARIES_LABEL {
            None
        } else {
            Some(current.to_string())
        };
        let combo = combo_box(
            &self.layer_combo,
            t!("Varies").as_ref(),
            selected.as_ref(),
            |v0| Message::Prop(PropMsg::LayerChanged(v0)),
        )
        .size(ui_text::UI)
        .line_height(crate::ui::style::text::line())
        .padding(Padding {
            top: crate::ui::kit::FIELD_PAD_Y,
            bottom: crate::ui::kit::FIELD_PAD_Y,
            left: 6.0,
            right: caret_room(),
        })
        .input_style(combo_input_style)
        .menu_style(crate::ui::kit::pick_menu_style)
        .on_open(Message::Prop(PropMsg::ComboOpen(true)))
        .on_close(Message::Prop(PropMsg::ComboOpen(false)))
        .width(Length::Fill);

        prop_row_widget(label, with_caret(combo))
    }

    // ── Color row (custom picker) ─────────────────────────────────────────

    fn render_color_row<'a>(
        &'a self,
        label: &'a str,
        field: &'static str,
        color: AcadColor,
        display_name: Option<&'a str>,
    ) -> Element<'a, Message> {
        // MTEXT background colour uses its own picker state + messages so it
        // routes to `background_color`, not the entity's main colour.
        if field == "background_color" {
            let selector = crate::ui::color_select::color_selector(
                color,
                self.bg_color_picker_open && self.picker_here(),
                crate::ui::color_select::ColorExtras {
                    none: true,
                    by_layer: true,
                    by_layer_color: self.by_layer_color.get(),
                    by_block: true,
                    flat: self.rendering_quick.get(),
                    ..Default::default()
                },
                |v0| Message::Prop(PropMsg::BgColorChanged(v0)),
                Message::Prop(PropMsg::BgColorPickerToggle),
                // "More Colors…" opens the full palette window targeting the
                // background colour — this used to just close the picker
                // (#415).
                Message::ColorWindow(ColorWindowMsg::OpenColorWindow(crate::ui::messages::ColorPickTarget::PropertiesBg, color)),
            );
            return prop_row_widget(label, selector);
        }
        // Generic per-field colour picker — routes to the named field, not the
        // entity's main colour. Used by hatch gradient colours and the dim-line
        // colour override (Leader / Dimension). Dim colours legitimately take
        // ByLayer / ByBlock; gradient colours do not.
        if is_field_color(field) {
            let open = self.open_color_field.as_deref() == Some(field) && self.picker_here();
            let fsel = field.to_string();
            let full_palette_field = field.to_string();
            let extras = if field == "dim_text_fill_color" {
                crate::ui::color_select::ColorExtras {
                    none: true,
                    background: true,
                    flat: self.rendering_quick.get(),
                    ..Default::default()
                }
            } else if field.starts_with("dim_")
                || matches!(
                    field,
                    "line_color" | "text_color" | "block_content_color" | "tbl_cell_content_color"
                )
            {
                crate::ui::color_select::ColorExtras {
                    by_layer: true,
                    by_layer_color: self.by_layer_color.get(),
                    by_block: true,
                    flat: self.rendering_quick.get(),
                    ..Default::default()
                }
            } else {
                crate::ui::color_select::ColorExtras {
                    by_layer: false,
                    by_block: false,
                    flat: self.rendering_quick.get(),
                    ..Default::default()
                }
            };
            let selector = crate::ui::color_select::color_selector(
                color,
                open,
                extras,
                move |c| Message::Prop(PropMsg::ColorFieldChanged {
                    field: fsel.clone(),
                    color: c,
                }),
                Message::Prop(PropMsg::ColorFieldToggle(field.to_string())),
                Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
                    crate::ui::messages::ColorPickTarget::PropertiesField(full_palette_field),
                    color,
                )),
            );
            return prop_row_widget(label, selector);
        }
        let selector = crate::ui::color_select::color_selector_with_name(
            color,
            display_name,
            self.color_picker_open && self.picker_here(),
            crate::ui::color_select::ColorExtras {
                by_layer: true,
                by_layer_color: self.by_layer_color.get(),
                by_block: true,
                flat: self.rendering_quick.get(),
                ..Default::default()
            },
            |v0| Message::Prop(PropMsg::ColorChanged(v0)),
            Message::Prop(PropMsg::ColorPickerToggle),
            Message::ColorWindow(ColorWindowMsg::OpenColorWindow(crate::ui::messages::ColorPickTarget::Properties, color)),
        );
        prop_row_widget(label, selector)
    }

    fn render_color_varies_row<'a>(&'a self, label: &'a str) -> Element<'a, Message> {
        let selector = crate::ui::color_select::color_selector_varies(
            self.color_picker_open && self.picker_here(),
            crate::ui::color_select::ColorExtras {
                by_layer: true,
                by_layer_color: self.by_layer_color.get(),
                by_block: true,
                flat: self.rendering_quick.get(),
                ..Default::default()
            },
            |v0| Message::Prop(PropMsg::ColorChanged(v0)),
            Message::Prop(PropMsg::ColorPickerToggle),
            Message::ColorWindow(ColorWindowMsg::OpenColorWindow(crate::ui::messages::ColorPickTarget::Properties, AcadColor::ByLayer)),
        );
        prop_row_widget(label, selector)
    }

    // ── Lineweight row (combo_box) ────────────────────────────────────────

    /// A lineweight combo with its list as wide as its longest value (at
    /// least the field), as the linetype list is.
    fn lw_menu<'a>(&self, combo: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        let labels: Vec<String> = lw_options().iter().map(ToString::to_string).collect();
        crate::ui::wide_menu::wide_menu(combo, self.list_width(labels.iter().map(String::as_str)))
    }

    fn render_lw_row<'a>(&'a self, label: &'a str, lw: LineWeight) -> Element<'a, Message> {
        let selected = LwItem(lw);
        let combo = combo_box(
            &self.lineweight_combo,
            "",
            Some(&selected),
            |item: LwItem| Message::Prop(PropMsg::LwChanged(item.0)),
        )
        .size(ui_text::UI)
        .line_height(crate::ui::style::text::line())
        .padding(Padding {
            top: crate::ui::kit::FIELD_PAD_Y,
            bottom: crate::ui::kit::FIELD_PAD_Y,
            left: 6.0,
            right: caret_room(),
        })
        .input_style(combo_input_style)
        .menu_style(crate::ui::kit::pick_menu_style)
        .on_open(Message::Prop(PropMsg::ComboOpen(true)))
        .on_close(Message::Prop(PropMsg::ComboOpen(false)))
        .width(Length::Fill);

        prop_row_widget(label, with_caret(self.lw_menu(combo)))
    }

    fn render_field_lw_row<'a>(
        &'a self,
        label: &'a str,
        field: &'static str,
        lw: LineWeight,
    ) -> Element<'a, Message> {
        let selected = LwItem(lw);
        let combo = combo_box(
            &self.lineweight_combo,
            "",
            Some(&selected),
            move |item: LwItem| Message::Prop(PropMsg::FieldLwChanged {
                field,
                value: item.0,
            }),
        )
        .size(ui_text::UI)
        .line_height(crate::ui::style::text::line())
        .padding(Padding {
            top: crate::ui::kit::FIELD_PAD_Y,
            bottom: crate::ui::kit::FIELD_PAD_Y,
            left: 6.0,
            right: caret_room(),
        })
        .input_style(combo_input_style)
        .menu_style(crate::ui::kit::pick_menu_style)
        .on_open(Message::Prop(PropMsg::ComboOpen(true)))
        .on_close(Message::Prop(PropMsg::ComboOpen(false)))
        .width(Length::Fill);

        prop_row_widget(label, with_caret(self.lw_menu(combo)))
    }

    fn render_lw_varies_row<'a>(&'a self, label: &'a str) -> Element<'a, Message> {
        let combo = combo_box(
            &self.lineweight_combo,
            t!("Varies").as_ref(),
            None,
            |item: LwItem| Message::Prop(PropMsg::LwChanged(item.0)),
        )
        .size(ui_text::UI)
        .line_height(crate::ui::style::text::line())
        .padding(Padding {
            top: crate::ui::kit::FIELD_PAD_Y,
            bottom: crate::ui::kit::FIELD_PAD_Y,
            left: 6.0,
            right: caret_room(),
        })
        .input_style(combo_input_style)
        .menu_style(crate::ui::kit::pick_menu_style)
        .on_open(Message::Prop(PropMsg::ComboOpen(true)))
        .on_close(Message::Prop(PropMsg::ComboOpen(false)))
        .width(Length::Fill);

        prop_row_widget(label, with_caret(self.lw_menu(combo)))
    }

    fn render_field_lw_varies_row<'a>(
        &'a self,
        label: &'a str,
        field: &'static str,
    ) -> Element<'a, Message> {
        let combo = combo_box(
            &self.lineweight_combo,
            t!("Varies").as_ref(),
            None,
            move |item: LwItem| Message::Prop(PropMsg::FieldLwChanged {
                field,
                value: item.0,
            }),
        )
        .size(ui_text::UI)
        .line_height(crate::ui::style::text::line())
        .padding(Padding {
            top: crate::ui::kit::FIELD_PAD_Y,
            bottom: crate::ui::kit::FIELD_PAD_Y,
            left: 6.0,
            right: caret_room(),
        })
        .input_style(combo_input_style)
        .menu_style(crate::ui::kit::pick_menu_style)
        .on_open(Message::Prop(PropMsg::ComboOpen(true)))
        .on_close(Message::Prop(PropMsg::ComboOpen(false)))
        .width(Length::Fill);

        prop_row_widget(label, with_caret(self.lw_menu(combo)))
    }

    // ── Linetype row (combo_box) ──────────────────────────────────────────

    fn render_linetype_row<'a>(&'a self, label: &'a str, current: &'a str) -> Element<'a, Message> {
        // Normalise: empty string = "ByLayer"
        let display = if current.is_empty() {
            "ByLayer"
        } else {
            current
        };
        // A linetype the list does not hold is still the object's own.
        let selected = (display != VARIES_LABEL).then(|| {
            self.linetype_items
                .iter()
                .find(|item| item.name.eq_ignore_ascii_case(display))
                .cloned()
                .unwrap_or_else(|| LinetypeItem {
                    name: display.to_string(),
                    art: String::new(),
                })
        });
        let combo = combo_box(
            &self.linetype_combo,
            t!("Varies").as_ref(),
            selected.as_ref(),
            |item: LinetypeItem| Message::Prop(PropMsg::LinetypeChanged(item.name)),
        )
        .size(ui_text::UI)
        .line_height(crate::ui::style::text::line())
        .padding(Padding {
            top: crate::ui::kit::FIELD_PAD_Y,
            bottom: crate::ui::kit::FIELD_PAD_Y,
            left: 6.0,
            right: caret_room(),
        })
        .input_style(combo_input_style)
        .menu_style(crate::ui::kit::pick_menu_style)
        .on_open(Message::Prop(PropMsg::ComboOpen(true)))
        .on_close(Message::Prop(PropMsg::ComboOpen(false)))
        .width(Length::Fill);

        prop_row_widget(
            label,
            with_caret(crate::ui::wide_menu::wide_menu(combo, LINETYPE_MENU_W)),
        )
    }

    /// Width of a row's dropdown list: its longest option (`labels`), and
    /// never narrower than the row's value field. Wider than the palette it
    /// runs out over the drawing, starting at the field's left edge.
    fn list_width<'s>(&self, labels: impl Iterator<Item = &'s str>) -> f32 {
        use crate::ui::style::kit_metrics as km;
        let field = self.rendering_width.get()
            - km::GRID_INSET_L
            - km::GRID_INSET_R
            - crate::ui::kit::row_indent()
            - crate::ui::kit::name_column()
            - 3.0 * km::LINE;
        crate::ui::kit::dropdown_width(labels, field)
    }

    fn render_choice_row<'a>(
        &'a self,
        label: &'a str,
        field: &'static str,
        current: &'a str,
        options: &'a [String],
    ) -> Element<'a, Message> {
        let quick = self.rendering_quick.get();
        let open = self.open_choice == Some((field, quick));
        let varies = current == VARIES_LABEL;
        let shown = if varies {
            t!("Varies").into_owned()
        } else {
            choice_label(field, current)
        };
        let head = crate::ui::kit::dropdown_head(
            shown,
            varies,
            open,
            Message::Prop(PropMsg::ChoiceToggle { field, quick }),
        );
        // The shared list owns the highlight, the arrows, Enter and type-ahead;
        // a picked row still publishes the message a click sends.
        let mut rows = Vec::with_capacity(options.len());
        let mut selected = None;
        let mut labels = Vec::with_capacity(options.len());
        // Rows are built only while the list is open (see `BlockChoice`).
        for (index, option) in options.iter().enumerate().filter(|_| open) {
            let is_current = !varies && option.as_str() == current;
            if is_current {
                selected = Some(index);
            }
            let label = choice_label(field, option);
            let msg = Message::Prop(PropMsg::GeomChoiceChanged {
                field,
                value: option.clone(),
            });
            rows.push(crate::ui::kit::dropdown_option(
                label.clone(),
                label.clone(),
                msg,
                is_current,
            ));
            labels.push(label);
        }
        let list_w = if open {
            self.list_width(labels.iter().map(String::as_str))
        } else {
            0.0
        };
        let list = crate::ui::dropdown_list::DropdownList::new(rows)
            .selected(selected)
            .select_first_by_default(selected.is_some())
            .on_escape(Message::Prop(PropMsg::ChoiceDismiss { field, quick }));
        let value = crate::ui::kit::dropdown(
            head,
            list,
            list_w,
            Message::Prop(PropMsg::ChoiceDismiss { field, quick }),
            open,
        );
        prop_row_widget(label, value)
    }

    // ── Editable geometry row (text_input) ────────────────────────────────

    fn render_edit_row<'a>(
        &'a self,
        label: &'a str,
        field: &'static str,
        entity_val: &'a str,
        kind: Option<crate::entities::common::PropKind>,
    ) -> Element<'a, Message> {
        let key = FieldKey::Geom(field);
        let active = self.active_field.as_ref() == Some(&key);
        let link = self.property_links.get(field);
        let source = link.and_then(Option::as_ref);
        let typed = self.edit_buf.get(&key).map(String::as_str);
        let display = typed.or_else(|| source.filter(|_| active).map(String::as_str));
        let placeholder = match field {
            "authoring_base_state_label" => crate::tr!("block-grip", "not-flipped"),
            "authoring_flipped_state_label" => crate::tr!("block-grip", "flipped"),
            "authoring_action_chain" => r#"["…", "…"]"#.to_owned(),
            _ => String::new(),
        };
        let ti = property_input(&placeholder, entity_val, display)
            .id(self.field_id(&FieldKey::Geom(field)))
            .on_input(move |v| Message::Prop(PropMsg::GeomInput { field, value: v }))
            .on_submit(Message::Prop(PropMsg::GeomCommit(field)))
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .padding(crate::ui::kit::FIELD_PAD)
            .width(Length::Fill);
        // Only typed text is checked: the shown value (or *VARIES*) is not
        // typed. A row that links takes a drawing parameter's name, which is
        // no number, so a name there is left to the commit.
        let checked = typed.filter(|text| link.is_none() || !looks_like_name(text));
        let ti: Element<'a, Message> = match kind {
            Some(kind) => crate::ui::style::panel_look::number_checked(
                ti,
                checked.unwrap_or_default(),
                kind.entry_kind(),
                text_input_style,
            ),
            None => ti.style(text_input_style).into(),
        };

        if let Some(source) = source {
            let cell = row![text("fx").size(ui_text::UI), ti].align_y(iced::Alignment::Center);
            let row = prop_row_with_active(label, cell.into(), active);
            return crate::ui::kit::tooltip(
                row,
                crate::tf!(
                    "Linked to {source}. Enter a number to replace the link.",
                    source = source
                )
                .into_owned(),
                crate::ui::kit::TipPosition::Top,
            );
        }
        let row = prop_row_with_active(label, ti, active);
        if link.is_some() {
            crate::ui::kit::tooltip(
                row,
                t!("Enter a number or a drawing parameter name.").into_owned(),
                crate::ui::kit::TipPosition::Top,
            )
        } else {
            row
        }
    }

    /// Editable dropdown row (block reference Name): a text field with a caret
    /// button in one bordered control. Typing + Enter commits through the
    /// normal PropGeomCommit path (existing name → re-point, new name →
    /// rename); the caret opens a dropdown list of the definitions and picking one
    /// applies through PropGeomChoiceChanged. Typed text filters the list.
    fn render_edit_choice_row<'a>(
        &'a self,
        label: &'a str,
        field: &'static str,
        entity_val: &'a str,
        options: &'a [String],
    ) -> Element<'a, Message> {
        let key = FieldKey::Geom(field);
        let active = self.active_field.as_ref() == Some(&key);
        let typed = self.edit_buf.get(&key);
        let current = edit_choice_label(field, entity_val);

        let input = property_input("", &current, typed.map(String::as_str))
            .id(self.field_id(&FieldKey::Geom(field)))
            .on_input(move |v| Message::Prop(PropMsg::GeomInput { field, value: v }))
            .on_submit(Message::Prop(PropMsg::GeomCommit(field)))
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .style(|theme: &Theme, status| text_input::Style {
                // The wrapping container draws the border and background; keep
                // the input transparent and borderless so field + caret read as
                // one continuous bordered box.
                background: Background::Color(Color::TRANSPARENT),
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: 0.0.into(),
                },
                ..text_input_style(theme, status)
            })
            .padding(Padding {
                top: crate::ui::kit::FIELD_PAD_Y,
                bottom: crate::ui::kit::FIELD_PAD_Y,
                left: 6.0,
                right: 2.0,
            })
            .width(Length::Fill);
        let open = self.edit_choice_open == Some(field) && self.picker_here();
        let caret = button(
            container(if open {
                crate::ui::icons::themed_arrow_up(9.0)
            } else {
                crate::ui::icons::themed_arrow_down(9.0)
            })
            .align_y(iced::Center),
        )
        .on_press(Message::Prop(PropMsg::EditChoiceToggle(field)))
        .style(|theme: &Theme, status| {
            let bg = match status {
                button::Status::Hovered | button::Status::Pressed => Some(Background::Color(
                    crate::ui::style::chrome::surface_raised(theme),
                )),
                _ => None,
            };
            let text_color = match status {
                button::Status::Hovered | button::Status::Pressed => {
                    crate::ui::style::chrome::strong(theme)
                }
                _ => crate::ui::style::chrome::text(theme),
            };
            button::Style {
                background: bg,
                text_color,
                border: Border::default(),
                ..Default::default()
            }
        })
        .padding(Padding {
            top: crate::ui::kit::FIELD_PAD_Y,
            bottom: crate::ui::kit::FIELD_PAD_Y,
            left: 3.0,
            right: 4.0,
        });
        // While its field is being edited the row reads as selected, so
        // its caret shows too.
        let caret: Element<'_, Message> = if active {
            caret.into()
        } else {
            crate::ui::kit::on_selected_row(caret)
        };
        let head = container(row![input, caret].align_y(iced::Center))
            .style(move |theme: &Theme| {
                let border_color = if active {
                    crate::ui::style::chrome::accent(theme)
                } else {
                    crate::ui::style::chrome::border(theme)
                };
                container::Style {
                    background: Some(Background::Color(crate::ui::style::chrome::surface(theme))),
                    border: Border {
                        color: border_color,
                        width: crate::ui::style::kit_metrics::line(),
                        radius: 2.0.into(),
                    },
                    ..Default::default()
                }
            })
            .width(Length::Fill);

        // Transparency presets remain available while entering a custom value.
        // Definition/name fields still filter their potentially long lists.
        use crate::ui::dropdown_list::DropdownList;
        let filter = typed
            .filter(|_| field != "transparency")
            .map(|s| s.to_lowercase());
        let mut rows = Vec::new();
        let mut initial_selected: Option<usize> = None;
        let mut labels = Vec::new();
        // Rows are built only while the list is open (see `BlockChoice`).
        for opt in options.iter().filter(|_| open) {
            let shown = edit_choice_label(field, opt);
            labels.push(shown.clone());
            if let Some(f) = &filter {
                if !shown.to_lowercase().contains(f.as_str()) {
                    continue;
                }
            }
            let msg = Message::Prop(PropMsg::GeomChoiceChanged {
                field,
                value: opt.clone(),
            });
            if typed.is_some_and(|t| t.eq_ignore_ascii_case(&shown) || t.eq_ignore_ascii_case(opt)) {
                initial_selected = Some(rows.len());
            }
            rows.push(crate::ui::kit::dropdown_option(
                shown.as_ref(),
                shown.as_ref(),
                msg,
                false,
            ));
        }
        let select_first = field != "transparency" || filter.is_none();
        let list = DropdownList::new(rows)
            .selected(initial_selected)
            .select_first_by_default(select_first)
            .query(filter.unwrap_or_default())
            .on_escape(Message::Prop(PropMsg::EditChoiceToggle(field)));
        prop_row_with_active(
            label,
            crate::ui::kit::dropdown(
                head.into(),
                list,
                if open {
                    self.list_width(labels.iter().map(|label| label.as_ref()))
                } else {
                    0.0
                },
                Message::Prop(PropMsg::EditChoiceToggle(field)),
                open,
            ),
            active,
        )
    }

    /// One editable row for a block attribute: the tag is the row label and the
    /// text box edits the value. Routing rides the tag (a runtime string), so
    /// this uses the dedicated `PropAttr*` messages instead of the geometry
    /// path whose field key is `&'static str`. The row label is the tag itself.
    fn render_plugin_param_row<'a>(
        &'a self,
        name: &'a str,
        value: &'a str,
    ) -> Element<'a, Message> {
        let key = plugin_param_edit_key(name);
        let display = self.edit_buf.get(&key).map(|s| s.as_str()).unwrap_or(value);

        let active = self.active_field.as_ref() == Some(&key);
        let name_for_input = name.to_string();
        let ti = text_input("", display)
            .id(self.field_id(&key))
            .on_input(move |v| Message::Prop(PropMsg::PluginParamInput {
                name: name_for_input.clone(),
                value: v,
            }))
            .on_submit(Message::Prop(PropMsg::PluginParamCommit(name.to_string())))
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .style(text_input_style)
            .padding(crate::ui::kit::FIELD_PAD)
            .width(Length::Fill);

        prop_row_with_active(name, ti.into(), active)
    }

    /// A plugin's editable text or number row (API v88). A mixed row shows
    /// *VARIES* as its placeholder and holds nothing to commit until typed.
    fn render_plugin_edit_row<'a>(
        &'a self,
        label: &'a str,
        key: &'a str,
        value: &'a str,
        mixed: bool,
    ) -> Element<'a, Message> {
        let field = FieldKey::PluginEdit(key.to_string());
        let display = self.edit_buf.get(&field).map(String::as_str).unwrap_or(value);
        let varies = crate::tr!("common", "varies");
        let typed = key.to_string();
        let input = text_input(if mixed { &varies } else { "" }, display)
            .id(self.field_id(&field))
            .on_input(move |value| {
                Message::Prop(PropMsg::PluginEditInput {
                    key: typed.clone(),
                    value,
                })
            })
            .on_submit(Message::Prop(PropMsg::PluginEditCommit(key.to_string())))
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .style(text_input_style)
            .padding(crate::ui::kit::FIELD_PAD)
            .width(Length::Fill);
        prop_row_with_active(label, input.into(), self.active_field.as_ref() == Some(&field))
    }

    /// A plugin's choice row (API v88): the generic choice list, opened by
    /// its key under the shared [`PLUGIN_EDIT_FIELD`].
    fn render_plugin_choice_row<'a>(
        &'a self,
        label: &'a str,
        key: &'a str,
        current: &'a str,
        mixed: bool,
        options: &'a [String],
    ) -> Element<'a, Message> {
        let quick = self.rendering_quick.get();
        let field = PLUGIN_EDIT_FIELD;
        let open = self.open_choice == Some((field, quick))
            && self.open_plugin_choice.as_deref() == Some(key);
        let shown = if mixed { t!("Varies").into_owned() } else { current.to_string() };
        let head = crate::ui::kit::dropdown_head(
            shown,
            mixed,
            open,
            Message::Prop(PropMsg::PluginEditToggle {
                key: key.to_string(),
                quick,
            }),
        );
        let mut rows = Vec::new();
        let mut selected = None;
        for (index, option) in options.iter().enumerate().filter(|_| open) {
            let is_current = !mixed && option == current;
            if is_current {
                selected = Some(index);
            }
            rows.push(crate::ui::kit::dropdown_option(
                option.clone(),
                option.clone(),
                Message::Prop(PropMsg::PluginEditPick {
                    key: key.to_string(),
                    value: option.clone(),
                }),
                is_current,
            ));
        }
        let list_w = if open {
            self.list_width(options.iter().map(String::as_str))
        } else {
            0.0
        };
        let list = crate::ui::dropdown_list::DropdownList::new(rows)
            .selected(selected)
            .select_first_by_default(selected.is_some())
            .on_escape(Message::Prop(PropMsg::ChoiceDismiss { field, quick }));
        let value = crate::ui::kit::dropdown(
            head,
            list,
            list_w,
            Message::Prop(PropMsg::ChoiceDismiss { field, quick }),
            open,
        );
        prop_row_widget(label, value)
    }

    fn render_attr_row<'a>(
        &'a self,
        tag: &'a str,
        nth: usize,
        entity_val: &'a str,
    ) -> Element<'a, Message> {
        let key = attr_edit_key(tag, nth);
        let typed = self.edit_buf.get(&key).map(String::as_str);

        let active = self.active_field.as_ref() == Some(&key);
        let tag_for_input = tag.to_string();
        let ti = property_input("", entity_val, typed)
            .id(self.field_id(&key))
            .on_input(move |v| Message::Prop(PropMsg::AttrInput {
                tag: tag_for_input.clone(),
                nth,
                value: v,
            }))
            .on_submit(Message::Prop(PropMsg::AttrCommit(tag.to_string(), nth)))
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .style(text_input_style)
            .padding(crate::ui::kit::FIELD_PAD)
            .width(Length::Fill);

        prop_row_with_active(tag, ti.into(), active)
    }

    /// One named-parameter row: editable name + formula, with the live-
    /// resolved value (or error) shown alongside, embedded in the panel instead of
    /// the old separate modal. Each field commits on submit (Enter / losing
    /// focus), not per keystroke — `ParameterTable::set` validates
    /// immediately and would otherwise reject a formula mid-type (the same
    /// reasoning the old modal's buffered-Apply design used, just applied
    /// per-field instead of per-whole-table).
    fn render_param_row<'a>(
        &'a self,
        index: usize,
        name: &'a str,
        formula: &'a str,
        resolved: &'a Result<String, String>,
    ) -> Element<'a, Message> {
        use crate::ui::window::named_parameters::ParamField;

        let name_key = FieldKey::Param(index, ParamField::Name);
        let name_display = self
            .edit_buf
            .get(&name_key)
            .map(|s| s.as_str())
            .unwrap_or(name);
        let name_active = self.active_field.as_ref() == Some(&name_key);
        let name_input = text_input(t!("name").as_ref(), name_display)
            .id(self.field_id(&name_key))
            .on_input(move |v| Message::Prop(PropMsg::ParamInput {
                index,
                field: ParamField::Name,
                value: v,
            }))
            .on_submit(Message::Prop(PropMsg::ParamCommit {
                index,
                field: ParamField::Name,
            }))
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .style(text_input_style)
            .padding(crate::ui::kit::FIELD_PAD)
            .width(Length::FillPortion(3));

        let formula_key = FieldKey::Param(index, ParamField::Formula);
        let formula_display = self
            .edit_buf
            .get(&formula_key)
            .map(|s| s.as_str())
            .unwrap_or(formula);
        let formula_active = self.active_field.as_ref() == Some(&formula_key);
        let formula_input = text_input(t!("formula").as_ref(), formula_display)
            .id(self.field_id(&formula_key))
            .on_input(move |v| Message::Prop(PropMsg::ParamInput {
                index,
                field: ParamField::Formula,
                value: v,
            }))
            .on_submit(Message::Prop(PropMsg::ParamCommit {
                index,
                field: ParamField::Formula,
            }))
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .style(text_input_style)
            .padding(crate::ui::kit::FIELD_PAD)
            .width(Length::FillPortion(3));

        let (value_text, is_error) = match resolved {
            Ok(value) => (value.clone(), false),
            Err(_) => ("—".to_string(), true),
        };
        let value_label = container(
            crate::ui::kit::one_line(text(value_text))
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line())
                .style(move |theme: &Theme| iced::widget::text::Style {
                    color: is_error.then_some(theme.palette().danger.base.color),
                }),
        )
        .width(Length::FillPortion(2))
        .align_x(iced::Right);

        let delete_btn = button(
            text("\u{2715}")
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line()),
        )
        .on_press(Message::Prop(PropMsg::ParamDelete(index)))
        .style(button::text)
        .padding([2, 6]);

        let active = name_active || formula_active;
        let bg = move |theme: &Theme| {
            if active {
                Background::Color(crate::ui::style::chrome::lit(theme))
            } else {
                Background::Color(crate::ui::style::chrome::surface(theme))
            }
        };
        let content = container(
            row![name_input, formula_input, value_label, delete_btn]
                .spacing(4)
                .align_y(iced::Center),
        )
        .style(move |theme: &Theme| container::Style {
            background: Some(bg(theme)),
            ..Default::default()
        })
        .padding([2, 6])
        .width(Length::Fill);

        if let Err(err) = resolved {
            tooltip(
                content,
                text(err.as_str())
                    .size(ui_text::UI)
                    .line_height(crate::ui::style::text::line()),
                tooltip::Position::Top,
            )
            .gap(4.0)
            .padding(6.0)
            .style(|theme: &Theme| {
                let palette = theme.palette();
                container::Style {
                    background: Some(Background::Color(palette.danger.weak.color)),
                    text_color: Some(palette.danger.weak.text),
                    border: Border {
                        color: palette.danger.base.color,
                        width: crate::ui::style::kit_metrics::line(),
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .into()
        } else {
            content.into()
        }
    }

    fn render_hatch_pattern_row<'a>(
        &'a self,
        label: &'a str,
        current: &'a str,
    ) -> Element<'a, Message> {
        let head = button(
            row![
                text(crate::ui::text_util::elide(&display_value(current), 16))
                    .size(ui_text::UI)
                    .line_height(crate::ui::style::text::line())
                    .width(Length::Fill),
                if self.hatch_pattern_picker_open && self.picker_here() {
                    crate::ui::icons::themed_arrow_up(ui_text::UI)
                } else {
                    crate::ui::icons::themed_arrow_down(ui_text::UI)
                },
            ]
            .align_y(iced::Center),
        )
        .on_press(Message::Prop(PropMsg::HatchPatternPickerToggle(current.to_string())))
        .style(move |theme: &Theme, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(if hovered {
                    crate::ui::style::chrome::surface_raised(theme)
                } else {
                    crate::ui::style::chrome::surface(theme)
                })),
                text_color: crate::ui::style::chrome::text(theme),
                border: Border {
                    color: if self.hatch_pattern_picker_open && self.picker_here() {
                        crate::ui::style::chrome::accent(theme)
                    } else {
                        crate::ui::style::chrome::border(theme)
                    },
                    width: crate::ui::style::kit_metrics::line(),
                    radius: 2.0.into(),
                },
                ..Default::default()
            }
        })
        .padding([crate::ui::kit::FIELD_PAD_Y, 6.0])
        .width(Length::Fill);

        if !(self.hatch_pattern_picker_open && self.picker_here()) {
            return prop_row_widget(label, head.into());
        }

        let popup = hatch_pattern_picker_content(
            &self.hatch_pattern_search,
            self.hatch_pattern_focus,
            current,
            PatternPickerMessages {
                search_id: "hatch-pattern-search",
                on_search: |v0| Message::Prop(PropMsg::HatchPatternSearchChanged(v0)),
                on_confirm: Message::Prop(PropMsg::HatchPatternConfirm),
                on_focus: |v0| Message::Prop(PropMsg::HatchPatternFocus(v0)),
                on_changed: |v0| Message::Prop(PropMsg::HatchPatternChanged(v0)),
            },
        );

        prop_row_widget(
            label,
            crate::ui::color_select::drop_down_below(
                head.into(),
                popup,
                Some(Length::Fixed(PATTERN_PICKER_W)),
                Length::Fixed(PATTERN_PICKER_H),
                Message::Prop(PropMsg::HatchPatternPickerToggle(current.to_string())),
            ),
        )
    }
}

// ── Standalone helpers ────────────────────────────────────────────────────

/// A boolean toggle button row (for "Invisible" etc.).
fn render_stepper_row<'a>(label: &'a str, display: &'a str) -> Element<'a, Message> {
    let arrow = |glyph: &'static str, delta: i8| {
        button(
            text(glyph)
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line()),
        )
        .on_press(Message::Prop(PropMsg::VertexStep(delta)))
        .padding([0, 6])
        .style(|theme: &Theme, status| {
            let pair = crate::ui::kit::cell_field_pair(theme, status);
            button::Style {
                background: Some(Background::Color(pair.color)),
                border: Border {
                    color: crate::ui::style::chrome::border(theme),
                    width: crate::ui::style::kit_metrics::line(),
                    radius: 2.0.into(),
                },
                text_color: pair.text,
                ..Default::default()
            }
        })
    };
    let widget = iced::widget::row![
        arrow("◀", -1),
        text(display)
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .width(Length::Fill)
            .align_x(iced::Center),
        arrow("▶", 1),
    ]
    .spacing(4)
    .align_y(iced::Center);
    prop_row_widget(label, widget.into())
}

fn render_bool_row<'a>(label: &'a str, field: &'static str, value: bool) -> Element<'a, Message> {
    let btn_label = if value {
        t!("Yes").into_owned()
    } else {
        t!("No").into_owned()
    };
    let btn = button(
        text(btn_label)
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .style(move |theme: &Theme| iced::widget::text::Style {
                color: value.then_some(theme.palette().warning.base.color),
            }),
    )
    .on_press(Message::Prop(PropMsg::BoolToggle(field)))
    .style(move |theme: &Theme, status| {
        let palette = theme.palette();
        let pair = crate::ui::kit::cell_field_pair(theme, status);
        button::Style {
            background: Some(Background::Color(pair.color)),
            border: Border {
                color: crate::ui::style::chrome::border(theme),
                width: crate::ui::style::kit_metrics::line(),
                radius: 2.0.into(),
            },
            text_color: if value {
                palette.warning.base.color
            } else {
                pair.text
            },
            ..Default::default()
        }
    })
    .padding([2, 6])
    .width(Length::Fill);

    prop_row_widget(label, btn.into())
}

// ── Collapsible coordinate groups (Position / Start / Scale …) ────────────

/// Measure and render the same labels, including coordinate summaries.
/// The View section always lists its coordinates separately.
fn property_groups(
    section: &PropSection,
) -> impl Iterator<Item = &[crate::scene::model::object::Property]> {
    let separate = section.title == t!("View").as_ref();
    let mut props = section.props.as_slice();
    std::iter::from_fn(move || {
        props.first()?;
        let count = if separate {
            1
        } else {
            coord_group_len(props, 0).max(1)
        };
        let (group, rest) = props.split_at(count);
        props = rest;
        Some(group)
    })
}

/// The X/Y/Z suffix rank of a coordinate row label, with its base ("Position
/// X" → ("Position", 0)). `None` for non-coordinate labels.
fn coord_suffix(label: &str) -> Option<(&str, usize)> {
    for (rank, suf) in [" X", " Y", " Z"].iter().enumerate() {
        if let Some(base) = label.strip_suffix(suf) {
            if !base.is_empty() {
                return Some((base, rank));
            }
        }
    }
    None
}

/// Length of the coordinate group starting at `idx`: consecutive text rows
/// labelled "<Base> X", "<Base> Y" and optionally "<Base> Z". 0/1 = no group.
pub fn coord_group_len(
    props: &[crate::scene::model::object::Property],
    idx: usize,
) -> usize {
    if matches!(props[idx].field, "pl3_vertex_x" | "pm_vx") {
        return 0;
    }
    let groupable = |p: &crate::scene::model::object::Property| {
        matches!(
            p.value,
            PropValue::EditText(_)
                | PropValue::EditNumber(..)
                | PropValue::ReadOnly(_)
                | PropValue::ReadOnlyWithTooltip { .. }
                | PropValue::BlockNumber { .. }
        )
    };
    let Some((base, 0)) = coord_suffix(&props[idx].label) else {
        return 0;
    };
    if !groupable(&props[idx]) {
        return 0;
    }
    let mut len = 1;
    while idx + len < props.len() && len < 3 {
        match coord_suffix(&props[idx + len].label) {
            Some((b, r)) if b == base && r == len && groupable(&props[idx + len]) => len += 1,
            _ => break,
        }
    }
    if len >= 2 {
        len
    } else {
        0
    }
}

pub fn coord_base(label: &str) -> &str {
    coord_suffix(label).map(|(b, _)| b).unwrap_or(label)
}

/// Short component label for an expanded row ("Position X" → indented "X").
pub fn coord_component(label: &str) -> &'static str {
    match coord_suffix(label) {
        Some((_, 0)) => "    X",
        Some((_, 1)) => "    Y",
        _ => "    Z",
    }
}

/// Display string of a text-valued property (grouped rows are always
/// EditText / ReadOnly — see `coord_group_len`).
/// Whether typed text could be a drawing parameter's name: a letter or `_`
/// first, then letters, digits and `_`.
fn looks_like_name(text: &str) -> bool {
    let mut chars = text.trim().chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
}

fn prop_text_value(prop: &crate::scene::model::object::Property) -> String {
    match &prop.value {
        PropValue::BlockNumber { value: s, .. }
        | PropValue::EditText(s)
        | PropValue::EditNumber(s, _)
        | PropValue::ReadOnly(s)
        | PropValue::ReadOnlyWithTooltip { value: s, .. } => display_value(s).into_owned(),
        _ => String::new(),
    }
}

/// The collapsed summary row of a coordinate group. The expand arrow leads
/// the label cell (clicking the cell toggles); the value cell is the same
/// read-only selectable field every other read-only row uses.
fn render_group_row(
    base: &str,
    key: String,
    expanded: bool,
    joined: String,
) -> Element<'_, Message> {
    let toggle = Message::Prop(PropMsg::GroupToggle(key));
    let name = button(
        row![
            if expanded {
                crate::ui::icons::themed_arrow_down(crate::ui::style::kit_metrics::CARET)
            } else {
                crate::ui::icons::themed_arrow_right(crate::ui::style::kit_metrics::CARET)
            },
            crate::ui::kit::name_text(base),
        ]
        .spacing(crate::ui::style::kit_metrics::TOOL_GAP)
        .align_y(iced::Center),
    )
    .on_press(toggle)
    .style(crate::ui::kit::cell_button_style)
    .padding(0)
    .width(Length::Fill);
    // The field copies the value, so the locally-built `joined` is fine here.
    let value = crate::ui::kit::read_only_field(&joined);
    crate::ui::kit::row_view(
        name.into(),
        value,
        crate::ui::kit::row_selected(),
        crate::ui::kit::row_select(),
    )
}
fn render_annotative_scale_row<'a>(label: &'a str, value: &'a str) -> Element<'a, Message> {
    let field = crate::ui::kit::read_only_field(&display_value(value));

    let manage = button(
        text("...")
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line()),
    )
    .on_press(Message::AnnoObject(AnnoObjectMsg::ScaleOpen))
    .style(crate::ui::kit::cell_button_style)
    .padding([0.0, crate::ui::style::kit_metrics::CELL_PAD_X]);
    let manage = crate::ui::kit::on_selected_row(manage);

    let controls = row![field, manage]
        .align_y(iced::Center)
        .width(Length::Fill);

    prop_row_widget(label, controls.into())
}
/// How many settings of the viewports differ from their view template, with a
/// button that takes them back to it.
fn render_template_exceptions_row<'a>(label: &'a str, value: &'a str) -> Element<'a, Message> {
    let field = crate::ui::kit::read_only_field(&display_value(value));
    if value == "0" {
        return prop_row_widget(label, field);
    }
    let back = button(crate::ui::icons::themed_undo(
        crate::ui::style::kit_metrics::BAR_ICON,
        true,
    ))
    .on_press(Message::Prop(PropMsg::BackToViewTemplate))
    .style(crate::ui::kit::cell_button_style)
    .padding([0.0, crate::ui::style::kit_metrics::CELL_PAD_X]);
    let back = crate::ui::kit::tooltip(
        back,
        t!("Back to template"),
        crate::ui::kit::TipPosition::Top,
    );
    let controls = row![field, back].align_y(iced::Center).width(Length::Fill);
    prop_row_widget(label, controls.into())
}
fn render_hyperlink_row<'a>(label: &'a str, value: &'a str) -> Element<'a, Message> {
    let field = crate::ui::kit::read_only_field(&display_value(value));
    let manage = button(
        text("...")
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line()),
    )
    .on_press(Message::Prop(PropMsg::HyperlinkOpen))
    .style(crate::ui::kit::cell_button_style)
    .padding([0.0, crate::ui::style::kit_metrics::CELL_PAD_X]);
    let manage = crate::ui::kit::on_selected_row(manage);
    let controls = row![field, manage]
        .align_y(iced::Center)
        .width(Length::Fill);
    prop_row_widget(label, controls.into())
}
fn render_ro_row<'a>(label: &'a str, value: &str) -> Element<'a, Message> {
    // A read-only value is shown as a non-editable but selectable field: no
    // on_input means the caret never appears, but the text can be selected
    // (carrying the full, un-truncated value) and copied with Ctrl+C.
    let field = crate::ui::kit::read_only_field(&display_value(value));
    prop_row_widget(label, field)
}

fn render_ro_with_tooltip_row<'a>(
    label: &'a str,
    value: &'a str,
    tooltip_text: &'a str,
) -> Element<'a, Message> {
    let field = crate::ui::kit::read_only_field(&display_value(value));
    let wrapped = crate::ui::kit::tooltip(field, tooltip_text, crate::ui::kit::TipPosition::Top);
    prop_row_widget(label, wrapped)
}

// ── Constraints section row (clickable entity link) ───────────────────────

/// One persistent-constraint row in the Constraints properties section:
/// `label` is the glyph + kind name + resolved value (e.g. "↔ Distance:
/// hole_dia = 12.00"), rendered as the row's own clickable surface — there's
/// no natural separate "value" for a constraint row, unlike a Layer/Color
/// field, so this doesn't use the usual `prop_row_widget` label|value split.
/// Clicking it selects every entity in `handles`; a conflicting/redundant
/// constraint (mirrors the viewport glyph pill's own color cue) tints red.
fn render_entity_link_row<'a>(
    label: &'a str,
    id: crate::scene::parametric_constraints::ConstraintId,
    handles: Vec<Handle>,
    conflicting: bool,
) -> Element<'a, Message> {
    let link = button(
        text(label)
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .width(Length::Fill),
    )
    .on_press(Message::Prop(PropMsg::ConstraintLinkClick(handles)))
    .style(move |theme: &Theme, status| {
        let palette = theme.palette();
        let pair = if conflicting {
            palette.danger.weak
        } else {
            crate::ui::kit::cell_field_pair(theme, status)
        };
        button::Style {
            background: Some(Background::Color(pair.color)),
            border: Border {
                color: crate::ui::style::chrome::border(theme),
                width: crate::ui::style::kit_metrics::line(),
                radius: 2.0.into(),
            },
            text_color: pair.text,
            ..Default::default()
        }
    })
    .padding([3, 8])
    .width(Length::Fill);
    let delete = button(
        text("\u{2715}")
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line()),
    )
    .on_press(Message::Prop(PropMsg::ConstraintDelete(id)))
    .style(button::text)
    .padding([2, 6]);
    container(row![link, delete].spacing(2).align_y(iced::Center))
        .width(Length::Fill)
        .into()
}

// ── Parameters section: "+ Add parameter" row ──────────────────────────────

/// The trailing "+ Add parameter" row: appends a fresh, uniquely-named
/// parameter (`param1`, `param2`, …) the user then renames/redefines inline
/// — avoids a separate "pending new row" concept, since every row always
/// reflects a real committed table entry.
fn render_param_add_row<'a>() -> Element<'a, Message> {
    let btn = button(
        row![
            text("+")
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line()),
            text(t!("Add parameter").into_owned())
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line())
        ]
        .spacing(6)
        .align_y(iced::Center),
    )
    .on_press(Message::Prop(PropMsg::ParamAddNew))
    .style(button::text)
    .padding([4, 8])
    .width(Length::Fill);
    container(btn).width(Length::Fill).into()
}

// ── Parameters section: leading global visibility toggle ───────────────────

/// The Parameters section's leading header row (no-selection page): a
/// global on/off toggle for whether any constraint pill in the viewport
/// shows its driven value/parameter-name text — lives next to the
/// named-parameter table it governs.
fn render_params_visibility_toggle_row<'a>(value: bool) -> Element<'a, Message> {
    let btn_label = if value { t!("On") } else { t!("Off") }.into_owned();
    let btn = button(
        row![
            crate::ui::icons::semantic(crate::ui::icons::layer_visible(value), 13.0),
            text(btn_label)
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line()),
        ]
        .spacing(6)
        .align_y(iced::Center),
    )
    .on_press(Message::Options(OptionsMsg::ShowConstraintValuesChanged(!value)))
    .style(move |theme: &Theme, status| {
        let pair = crate::ui::kit::cell_field_pair(theme, status);
        button::Style {
            background: Some(Background::Color(pair.color)),
            border: Border {
                color: crate::ui::style::chrome::border(theme),
                width: crate::ui::style::kit_metrics::line(),
                radius: 2.0.into(),
            },
            text_color: pair.text,
            ..Default::default()
        }
    })
    .padding([4, 8])
    .width(Length::Fill);
    // Same side padding as a property row's label column (`prop_row_with_active`),
    // so "Values" does not touch the panel's left edge.
    container(
        row![
            text(t!("Values").into_owned())
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line())
                .width(Length::Fill),
            btn
        ]
        .align_y(iced::Center),
    )
    .padding(Padding {
        top: 0.0,
        bottom: 0.0,
        left: 6.0,
        right: 6.0,
    })
    .width(Length::Fill)
    .into()
}

/// Build a label | widget property row.
/// Padding of a combo's right end: room for its arrow where that shows.
fn caret_room() -> f32 {
    if crate::ui::kit::row_selected() { 18.0 } else { 6.0 }
}

/// `combo` with the arrow of a list at its right end, on the selected row
/// only, as the other lists of the palette have it. The arrow takes no clicks,
/// and the layers are there on every row, so selecting one keeps its list open.
fn with_caret<'a>(combo: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let caret = crate::ui::kit::on_selected_row(crate::ui::icons::themed_arrow_down(9.0));
    crate::ui::kit::marked(
        combo,
        container(caret)
            .align_right(Length::Fill)
            .center_y(Length::Fill)
            .padding([0.0, crate::ui::style::kit_metrics::CELL_PAD_X]),
    )
}

fn prop_row_widget<'a>(label: &'a str, widget: Element<'a, Message>) -> Element<'a, Message> {
    prop_row_with_active(label, widget, false)
}

/// Like [`prop_row_widget`], with `active` set while the row's value is
/// being edited: the row then reads as selected, as it does once its name
/// is pressed (see [`crate::ui::kit::building_row`]).
fn prop_row_with_active<'a>(
    label: &'a str,
    widget: Element<'a, Message>,
    active: bool,
) -> Element<'a, Message> {
    crate::ui::kit::row_view(
        crate::ui::kit::name_text(label),
        widget,
        active || crate::ui::kit::row_selected(),
        crate::ui::kit::row_select(),
    )
}

// ── Color display helper ──────────────────────────────────────────────────

/// Whether the drawing canvas is light, so colour 7 (white on a dark
/// canvas) shows black in swatches as it does in the drawing.
static LIGHT_CANVAS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_light_canvas(light: bool) {
    LIGHT_CANVAS.store(light, std::sync::atomic::Ordering::Relaxed);
}

/// Returns an (iced::Color swatch_bg, display_label) pair for an AcadColor.
pub fn acad_color_display(c: AcadColor) -> (Color, &'static str) {
    match c {
        AcadColor::None => (Color::TRANSPARENT, "None"),
        AcadColor::ByLayer => (
            Color {
                r: 0.35,
                g: 0.35,
                b: 0.35,
                a: 1.0,
            },
            "ByLayer",
        ),
        AcadColor::ByBlock => (
            Color {
                r: 0.25,
                g: 0.25,
                b: 0.45,
                a: 1.0,
            },
            "ByBlock",
        ),
        AcadColor::Index(7) if LIGHT_CANVAS.load(std::sync::atomic::Ordering::Relaxed) => {
            (Color::BLACK, aci_label(7))
        }
        AcadColor::Index(i) => {
            let (r, g, b) = document::types::aci_table::aci_to_rgb(i).unwrap_or((200, 200, 200));
            (
                Color::from_rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0),
                aci_label(i),
            )
        }
        AcadColor::Rgb { r, g, b } => (
            Color::from_rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0),
            "Custom",
        ),
    }
}

/// What a choice cell shows. A choice with nothing selected shows nothing:
/// the cell must not fall back to a value the table keeps for itself.
pub const MIXED_BLOCK_CHOICE: usize = usize::MAX - 1;

pub fn choice_cell_text(options: &[String], selected: usize) -> String {
    if selected == MIXED_BLOCK_CHOICE {
        crate::tr!("common", "varies")
    } else {
        options.get(selected).cloned().unwrap_or_default()
    }
}

fn aci_label(idx: u8) -> &'static str {
    match idx {
        1 => "Red",
        2 => "Yellow",
        3 => "Green",
        4 => "Cyan",
        5 => "Blue",
        6 => "Magenta",
        7 => "White",
        8 => "Dark Gray",
        9 => "Light Gray",
        _ => "Index",
    }
}

// ── Widget style helpers ──────────────────────────────────────────────────

fn text_input_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    crate::ui::kit::field_style(theme, status)
}

pub fn combo_input_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    crate::ui::kit::combo_style(theme, status)
}

fn muted_text_style(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(crate::ui::style::chrome::muted(theme)),
    }
}

fn hint_text_style(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(crate::ui::style::readable::hint_text(theme)),
    }
}

/// A colour row that sets its own field, not the entity's colour: gradient,
/// dimension and multileader colour overrides, and a table cell's text and
/// background colour (a cell's colour must not recolour the whole table).
pub fn is_field_color(field: &str) -> bool {
    matches!(
        field,
        "gradient_color_1"
            | "gradient_color_2"
            | "dim_line_color"
            | "dim_ext_line_color"
            | "dim_text_color"
            | "dim_text_fill_color"
            | "line_color"
            | "text_color"
            | "block_content_color"
            | "background_fill_color"
            | "indicator_fill_color"
            | "tbl_cell_content_color"
            | "tbl_cell_background_color"
    )
}

/// The Properties palette: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum PropMsg {
    /// Open and edit the selected objects' PE_URL hyperlink collection.
    HyperlinkOpen,
    /// Take the selected viewports back to their view templates.
    BackToViewTemplate,
    // ── Properties panel ──────────────────────────────────────────────────
    /// User selected a layer from the layer pick_list in the Properties panel.
    LayerChanged(String),
    SelectionGroupChanged(SelectionGroup),
    /// User picked a color from the Properties color picker.
    ColorChanged(AcadColor),
    /// User selected a lineweight from the Properties pick_list.
    LwChanged(LineWeight),
    /// User selected an object-specific lineweight override.
    FieldLwChanged {
        field: &'static str,
        value: LineWeight,
    },
    /// User selected a linetype from the linetype pick_list.
    LinetypeChanged(String),
    /// User toggled a boolean property (e.g. Invisible).
    BoolToggle(&'static str),
    /// User stepped the Current Vertex selector by ±1 (polyline vertex nav).
    VertexStep(i8),
    /// User selected a hatch pattern from the pattern pick_list in Properties.
    HatchPatternChanged(String),
    /// Open or close the visual hatch-pattern picker.
    HatchPatternPickerToggle(String),
    /// Filter the visual hatch-pattern picker.
    HatchPatternSearchChanged(String),
    /// Move the visual pattern grid focus to a hovered card.
    HatchPatternFocus(usize),
    /// Move keyboard focus by one card or one two-column row.
    HatchPatternNavigate(i8),
    /// Select the keyboard-focused visual pattern card.
    HatchPatternConfirm,
    /// User selected a generic choice field in the Properties panel.
    GeomChoiceChanged {
        field: &'static str,
        value: String,
    },
    /// Open or close one generic choice row's list. It carries the surface it
    /// was clicked on, so the docked panel and Quick Properties each keep
    /// their own open state.
    ChoiceToggle {
        field: &'static str,
        quick: bool,
    },
    /// The list dismissed itself: the overlay's Escape or a click outside; the
    /// global shortcut repeats the same Escape a moment later.
    ChoiceDismiss {
        field: &'static str,
        quick: bool,
    },
    /// User is typing in an editable geometry field (live buffer update).
    GeomInput {
        field: &'static str,
        value: String,
    },
    /// User committed a geometry/common field edit (Enter pressed).
    GeomCommit(&'static str),
    BlockInput {
        key: crate::scene::model::object::BlockParameterKey,
        value: String,
    },
    BlockCommit(crate::scene::model::object::BlockParameterKey),
    BlockChoice {
        key: crate::scene::model::object::BlockParameterKey,
        index: usize,
    },
    /// Open or close the dynamic-value list of one row. It carries the surface
    /// it was clicked on, so the same row's two copies toggle independently.
    BlockPickerToggle {
        key: crate::scene::model::object::BlockParameterKey,
        quick: bool,
    },
    /// The list's overlay dismissed itself: a click outside it, or the same
    /// Escape whose global shortcut arrives a moment later.
    BlockPickerDismiss {
        key: crate::scene::model::object::BlockParameterKey,
        quick: bool,
    },
    /// Toggle a collapsed coordinate group ("Position", "Scale", …) open or
    /// closed in the Properties panel, keyed `section:base`.
    GroupToggle(String),
    /// Toggle an entire Properties-panel section, keyed by its title.
    SectionToggle(String),
    /// Select a Properties row by pressing its name, keyed `section/name`.
    RowSelect(String),
    /// Toggle an editable-dropdown row's option list open/closed, by field.
    EditChoiceToggle(&'static str),
    /// User is typing in a block-attribute value field (live buffer update),
    /// keyed by the attribute tag and its index among same-tag attributes.
    AttrInput {
        tag: String,
        nth: usize,
        value: String,
    },
    /// User committed a block-attribute value edit (Enter pressed).
    AttrCommit(String, usize),
    /// User is typing in a plugin class parameter value field (API v14,
    /// live buffer update), keyed by the declared parameter name.
    PluginParamInput {
        name: String,
        value: String,
    },
    /// User committed a plugin class parameter value edit (Enter pressed).
    PluginParamCommit(String),
    /// Typing in a plugin's editable selection row (API v88), by its key.
    PluginEditInput {
        key: String,
        value: String,
    },
    /// Enter in a plugin's editable selection row (API v88).
    PluginEditCommit(String),
    /// Open or close a plugin's choice row (API v88).
    PluginEditToggle {
        key: String,
        quick: bool,
    },
    /// A pick in a plugin's choice row (API v88).
    PluginEditPick {
        key: String,
        value: String,
    },
    /// Reports the currently keyboard-focused widget (if any) after a
    /// [`sync_active_field_task`](sync_active_field_task)
    /// sweep, so the update handler can keep the active-row marker reconciled
    /// against real focus instead of pointer hover.
    SyncActive(Option<iced::widget::Id>),
    /// A left mouse button was pressed anywhere. The clicked widget has already
    /// been given focus by the time this arrives (the widget tree processes the
    /// event before the runtime broadcasts it to subscriptions), so a focus
    /// sweep — which resolves as `PropSyncActive` — reveals whether a property
    /// value field was clicked and can select its whole value.
    PointerPressed,
    /// The keyboard focus may have left a field (a press, or Tab in a
    /// panel): the field it left applies what was typed.
    FocusMoved,
    /// Toggle the inline color picker dropdown open/closed.
    ColorPickerToggle,
    /// A Properties dropdown toggle and whether Quick Properties sent it.
    PickerSurface(bool, Box<Message>),
    /// Toggle the MTEXT background-colour picker dropdown open/closed.
    BgColorPickerToggle,
    /// User picked an MTEXT background fill colour — sets `background_color`
    /// and switches the background mode to Fill so it shows immediately.
    BgColorChanged(AcadColor),
    /// Toggle the generic per-field colour picker (e.g. a hatch gradient colour)
    /// identified by its property field name.
    ColorFieldToggle(String),
    /// User picked a colour for a generic per-field colour row (hatch gradient
    /// `Color 1` / `Color 2`), routed by the field name.
    ColorFieldChanged {
        field: String,
        color: AcadColor,
    },
    /// Collapse the inline color picker dropdown. Fired when another
    /// properties-panel dropdown (a combo_box) opens, so at most one panel
    /// dropdown is open at a time and they can't overlap. (#235)
    ColorPickerClose,
    /// The list of a layer, linetype or lineweight row opened or closed.
    ComboOpen(bool),
    // ── Parameters / Constraints sections embedded in Properties ──────────
    /// Live text of one column of parameter row `index`, keyed by its
    /// `ParameterTable::iter()` position — see `PropValue::ParamRow`.
    ParamInput {
        index: usize,
        field: crate::ui::window::named_parameters::ParamField,
        value: String,
    },
    /// Commit row `index`'s buffered edit for `field` to `Scene::
    /// named_parameters` (Enter / losing focus) and re-solve whatever it
    /// drives.
    ParamCommit {
        index: usize,
        field: crate::ui::window::named_parameters::ParamField,
    },
    /// Remove parameter row `index` immediately.
    ParamDelete(usize),
    /// Append a fresh, uniquely-named parameter to `Scene::named_parameters`.
    ParamAddNew,
    /// A Constraints-section row was clicked: select every entity in the
    /// list (replacing the current selection) in the viewport.
    ConstraintLinkClick(Vec<document::Handle>),
    /// Remove one parametric constraint selected from Properties or the viewport.
    ConstraintDelete(crate::scene::parametric_constraints::ConstraintId),
}

#[cfg(test)]
mod tests {
    use crate::ui::properties::PropMsg;
    use super::{
        active_key_focused, attr_edit_key, build_field_key_map, choice_cell_text,
        hatch_pattern_matches, hatch_preview_scale, prop_attr_field_id, prop_geom_field_id,
        FieldKey,
    };

    /// A lookup that matches no row has no value, and the cell stays empty
    /// rather than printing one of the table's own names.
    #[test]
    fn a_choice_cell_with_nothing_applied_shows_nothing() {
        let options = vec!["Small".to_string(), "Large".to_string()];
        assert_eq!(choice_cell_text(&options, usize::MAX), "");
        assert_eq!(choice_cell_text(&options, 1), "Large");
    }

    /// The list holds values that drive the block's geometry; the rows it
    /// covers must not show through it or the selection band, in any theme.
    #[test]
    fn dynamic_value_list_paints_opaque_in_every_theme() {
        fn is_opaque(background: iced::Background) -> bool {
            matches!(background, iced::Background::Color(color) if color.a == 1.0)
        }

        for theme in crate::ui::prefs::all_themes() {
            let popup = crate::ui::kit::menu::frame_style(&theme);
            assert!(
                popup.background.is_some_and(is_opaque),
                "{theme}: list surface must be opaque"
            );
            let head = iced::widget::container::bordered_box(&theme);
            assert!(
                head.background.is_some_and(is_opaque),
                "{theme}: list head must be opaque"
            );
        }
    }

    #[test]
    fn custom_scale_keeps_the_digits_and_enter_after_a_leading_point() {
        use crate::entities::common::{parse_prop, PropKind};
        use crate::ui::message::Message;
        use iced::keyboard::{self, key, Key};
        use iced_test::core::{renderer::Headless, shell, widget::operation::focusable, window};
        use iced_test::runtime::user_interface::{Cache, UserInterface};

        let _guard = crate::ui::headless_ui_lock();
        let mut renderer = iced::futures::executor::block_on(iced::Renderer::new(
            Default::default(),
            Some("tiny-skia"),
        ))
        .expect("headless renderer");
        let mut panel = super::PropertiesPanel::default();
        let mut cache = Cache::default();
        // Rebuild the actual row after each keystroke. The second point
        // brings up the error tooltip, then Backspace clears it again.
        let keys: [(key::Code, Key, &str); 5] = [
            (key::Code::Period, Key::Character(".".into()), "."),
            (key::Code::Digit5, Key::Character("5".into()), ".5"),
            (key::Code::Period, Key::Character(".".into()), ".5."),
            (key::Code::Backspace, Key::Named(key::Named::Backspace), ".5"),
            (key::Code::Enter, Key::Named(key::Named::Enter), ".5"),
        ];
        for (code, key, expected) in keys {
            let row = panel.render_edit_row("Custom scale", "vscale", "", Some(PropKind::Factor));
            let mut ui = UserInterface::build(row, iced::Size::new(360.0, 40.0), cache, &mut renderer);
            if panel.edit_buf.is_empty() {
                ui.operate(&renderer, &mut focusable::focus(prop_geom_field_id("vscale")));
            }
            let event = iced::Event::Keyboard(keyboard::Event::KeyPressed {
                text: match &key {
                    Key::Character(c) => Some(c.clone()),
                    _ => None,
                },
                key: key.clone(),
                modified_key: key,
                physical_key: keyboard::key::Physical::Code(code),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::empty(),
                repeat: false,
            });
            let mut messages = Vec::new();
            let (_, statuses) = ui.update(
                &window::Headless,
                &shell::Waker::noop(),
                &[event],
                iced::mouse::Cursor::Unavailable,
                &mut renderer,
                &mut messages,
            );
            assert_eq!(statuses, [iced::event::Status::Captured], "{code:?}");
            cache = ui.into_cache();
            if code == key::Code::Enter {
                assert!(matches!(messages.as_slice(), [Message::Prop(PropMsg::GeomCommit("vscale"))]));
            } else {
                let [Message::Prop(PropMsg::GeomInput { field: "vscale", value })] = messages.as_slice()
                else {
                    panic!("Custom scale lost {code:?}");
                };
                assert_eq!(value, expected);
                panel.edit_buf.insert(FieldKey::Geom("vscale"), value.clone());
            }
        }
        assert_eq!(parse_prop(".5", PropKind::Factor), Some(0.5));
        assert_eq!(parse_prop("-.5", PropKind::Factor), Some(-0.5));
        assert_eq!(parse_prop(".", PropKind::Factor), None);
    }

    #[test]
    fn transparency_input_keeps_focus_when_dropdown_opens_and_closes() {
        use iced::advanced::widget::{tree, Tree};
        type InputState = iced::widget::text_input::State<
            <iced::Renderer as iced::advanced::text::Renderer>::Paragraph,
        >;

        fn input_state(tree: &mut Tree) -> &mut InputState {
            if tree.tag == tree::Tag::of::<InputState>() {
                return tree.state.downcast_mut::<InputState>();
            }
            let child = tree
                .children
                .iter_mut()
                .find(|child| contains_input(child))
                .expect("editable transparency input");
            input_state(child)
        }
        fn contains_input(tree: &Tree) -> bool {
            tree.tag == tree::Tag::of::<InputState>() || tree.children.iter().any(contains_input)
        }

        let mut panel = super::PropertiesPanel::default();
        let options = vec!["ByLayer".into(), "ByBlock".into(), "50".into()];
        let mut row =
            panel.render_edit_choice_row("Transparency", "transparency", "ByLayer", &options);
        let mut tree = Tree::new(row.as_widget());
        tree.diff(row.as_widget_mut());
        input_state(&mut tree).focus();
        drop(row);
        for open in [true, false, true] {
            panel.edit_choice_open = open.then_some("transparency");
            let mut row =
                panel.render_edit_choice_row("Transparency", "transparency", "ByLayer", &options);
            tree.diff(row.as_widget_mut());
            assert!(
                input_state(&mut tree).is_focused(),
                "focus lost with dropdown open={open}"
            );
        }
    }

    /// Drive a generic choice row's open list with real key events and return
    /// the messages it publishes.
    fn choice_row_messages(
        current: &str,
        keys: &[(iced::keyboard::Key, iced::keyboard::key::Code)],
    ) -> Vec<crate::ui::message::Message> {
        use iced::futures::executor::block_on;
        use iced::keyboard;
        use iced_test::core::{renderer::Headless, shell, window};
        use iced_test::runtime::user_interface::{Cache, UserInterface};

        let _guard = crate::ui::headless_ui_lock();
        let mut renderer = block_on(iced::Renderer::new(
            iced_test::core::renderer::Settings::default(),
            Some("tiny-skia"),
        ))
        .expect("headless renderer");

        let options = vec!["Meters".to_string(), "Centimeters".to_string()];
        let mut panel = super::PropertiesPanel::default();
        panel.open_choice = Some(("bedit_units", false));
        let row = panel.render_choice_row("Units", "bedit_units", current, &options);
        let mut ui = UserInterface::build(
            row,
            iced::Size::new(360.0, 320.0),
            Cache::default(),
            &mut renderer,
        );
        let events: Vec<iced::Event> = keys
            .iter()
            .map(|(key, code)| {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: key.clone(),
                    modified_key: key.clone(),
                    physical_key: keyboard::key::Physical::Code(*code),
                    location: keyboard::Location::Standard,
                    modifiers: keyboard::Modifiers::empty(),
                    text: None,
                    repeat: false,
                })
            })
            .collect();
        let mut messages = Vec::new();
        let _ = ui.update(
            &window::Headless,
            &shell::Waker::noop(),
            &events,
            iced::mouse::Cursor::Unavailable,
            &mut renderer,
            &mut messages,
        );
        messages
    }

    /// The hatch pattern picker keeps the pointer where it has no cursor of
    /// its own (its frame, the scroll bar, the gaps between cards): the
    /// drawing under the popup must not take it.
    #[test]
    fn the_hatch_pattern_picker_keeps_the_pointer_off_the_drawing() {
        use iced::futures::executor::block_on;
        use iced_test::core::{renderer::Headless, shell, window};
        use iced_test::runtime::user_interface::{Cache, State, UserInterface};

        let _guard = crate::ui::headless_ui_lock();
        let mut renderer = block_on(iced::Renderer::new(
            iced_test::core::renderer::Settings::default(),
            Some("tiny-skia"),
        ))
        .expect("headless renderer");
        let picker = super::hatch_pattern_picker_content(
            "",
            0,
            "ANSI31",
            super::PatternPickerMessages {
                search_id: "test-hatch-pattern-search",
                on_search: |v0| crate::ui::message::Message::Prop(PropMsg::HatchPatternSearchChanged(v0)),
                on_confirm: crate::ui::message::Message::Prop(PropMsg::HatchPatternConfirm),
                on_focus: |v0| crate::ui::message::Message::Prop(PropMsg::HatchPatternFocus(v0)),
                on_changed: |v0| crate::ui::message::Message::Prop(PropMsg::HatchPatternChanged(v0)),
            },
        );
        let mut ui = UserInterface::build(
            picker,
            iced::Size::new(super::PATTERN_PICKER_W, super::PATTERN_PICKER_H),
            Cache::default(),
            &mut renderer,
        );
        // On the frame's padding, beside the cards.
        let at = iced::Point::new(2.0, super::PATTERN_PICKER_H / 2.0);
        let mut messages = Vec::new();
        let (state, _) = ui.update(
            &window::Headless,
            &shell::Waker::noop(),
            &[iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                position: at,
            })],
            iced::mouse::Cursor::Available(at),
            &mut renderer,
            &mut messages,
        );
        let State::Updated {
            mouse_interaction, ..
        } = state
        else {
            panic!("the picker should update in place");
        };
        assert_ne!(mouse_interaction, iced::mouse::Interaction::None);
    }

    fn commits(messages: &[crate::ui::message::Message]) -> Vec<(&'static str, &str)> {
        messages
            .iter()
            .filter_map(|msg| match msg {
                crate::ui::message::Message::Prop(PropMsg::GeomChoiceChanged { field, value }) => {
                    Some((*field, value.as_str()))
                }
                _ => None,
            })
            .collect()
    }

    /// The list under a generic choice row is keyboard-navigable: the arrows
    /// move the highlight and Enter commits the highlighted row through the
    /// same message a click sends.
    #[test]
    fn a_choice_list_moves_its_highlight_and_commits_on_enter() {
        use iced::keyboard;

        let messages = choice_row_messages(
            "Meters",
            &[
                (
                    keyboard::Key::Named(keyboard::key::Named::ArrowDown),
                    keyboard::key::Code::ArrowDown,
                ),
                (
                    keyboard::Key::Named(keyboard::key::Named::Enter),
                    keyboard::key::Code::Enter,
                ),
            ],
        );
        assert_eq!(
            commits(&messages),
            vec![("bedit_units", "Centimeters")],
            "the arrows move the highlight and Enter commits it"
        );
    }

    /// A row shared by several entities has no single value. Its list opens
    /// with no row highlighted, so a bare Enter writes nothing to them all.
    #[test]
    fn a_varies_choice_list_opens_with_no_highlight() {
        use iced::keyboard;

        let messages = choice_row_messages(
            super::VARIES_LABEL,
            &[(
                keyboard::Key::Named(keyboard::key::Named::Enter),
                keyboard::key::Code::Enter,
            )],
        );
        assert!(
            commits(&messages).is_empty(),
            "Enter must not pick a value the row does not hold"
        );
    }

    /// The lookup row's list opens on its cell, and an arrow key only moves
    /// the highlight. Nothing is applied until Enter, so a Down press cannot
    /// leave the value cell and the parameters the row drives out of step.
    #[test]
    fn a_block_choice_list_applies_nothing_until_enter() {
        use iced::keyboard;

        let down = (
            keyboard::Key::Named(keyboard::key::Named::ArrowDown),
            keyboard::key::Code::ArrowDown,
        );
        let enter = (
            keyboard::Key::Named(keyboard::key::Named::Enter),
            keyboard::key::Code::Enter,
        );
        assert!(
            block_choice_picks(&block_choice_row_messages(&[down.clone()])).is_empty(),
            "the arrow moves the highlight without applying a row"
        );
        // The list opens with its first row highlighted, so one Down lands on
        // the second row and Enter applies exactly that row.
        assert_eq!(
            block_choice_picks(&block_choice_row_messages(&[down, enter.clone()])),
            vec![1],
            "Enter applies the highlighted row"
        );
        assert_eq!(
            block_choice_picks(&block_choice_row_messages(&[enter])),
            vec![0],
            "a bare Enter applies the row the open list highlights"
        );
    }

    /// Drive a lookup row's open list with real key events and return the
    /// messages it publishes. The row holds no value yet, which is the state a
    /// reference is in before any row has been applied.
    fn block_choice_row_messages(
        keys: &[(iced::keyboard::Key, iced::keyboard::key::Code)],
    ) -> Vec<crate::ui::message::Message> {
        use crate::scene::model::object::{
            BlockParameterComponent, BlockParameterKey, PropValue, Property,
        };
        use iced::futures::executor::block_on;
        use iced::keyboard;
        use iced_test::core::{renderer::Headless, shell, window};
        use iced_test::runtime::user_interface::{Cache, UserInterface};

        let _guard = crate::ui::headless_ui_lock();
        let mut renderer = block_on(iced::Renderer::new(
            iced_test::core::renderer::Settings::default(),
            Some("tiny-skia"),
        ))
        .expect("headless renderer");

        let key = BlockParameterKey {
            document: 1,
            definition: document::Handle::from(1u64),
            insert: document::Handle::from(2u64),
            batch_generation: None,
            editor_session: None,
            parameter: document::Handle::from(3u64),
            component: BlockParameterComponent::Distance,
        };
        let prop = Property {
            label: "Lookup1".into(),
            field: "dyn_lookup",
            value: PropValue::BlockChoice {
                key,
                selected: usize::MAX,
                options: vec!["90".into(), "180".into()],
                description: String::new(),
            },
        };
        let mut panel = super::PropertiesPanel::default();
        panel.open_block_picker = Some((key, false));
        let row = panel.render_prop_row(&prop, "Lookup1");
        let mut ui = UserInterface::build(
            row,
            iced::Size::new(360.0, 320.0),
            Cache::default(),
            &mut renderer,
        );
        let events: Vec<iced::Event> = keys
            .iter()
            .map(|(key, code)| {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: key.clone(),
                    modified_key: key.clone(),
                    physical_key: keyboard::key::Physical::Code(*code),
                    location: keyboard::Location::Standard,
                    modifiers: keyboard::Modifiers::empty(),
                    text: None,
                    repeat: false,
                })
            })
            .collect();
        let mut messages = Vec::new();
        let _ = ui.update(
            &window::Headless,
            &shell::Waker::noop(),
            &events,
            iced::mouse::Cursor::Unavailable,
            &mut renderer,
            &mut messages,
        );
        messages
    }

    fn block_choice_picks(messages: &[crate::ui::message::Message]) -> Vec<usize> {
        messages
            .iter()
            .filter_map(|msg| match msg {
                crate::ui::message::Message::Prop(PropMsg::BlockChoice { index, .. }) => Some(*index),
                _ => None,
            })
            .collect()
    }

    fn sample_sections() -> Vec<crate::scene::model::object::PropSection> {
        use crate::scene::model::object::{PropValue, Property};
        vec![
            crate::scene::model::object::PropSection {
                title: "Geometry".into(),
                props: vec![Property {
                    label: "X".into(),
                    field: "pos_x",
                    value: PropValue::EditText("1.0".into()),
                }],
            },
            crate::scene::model::object::PropSection {
                title: "Attributes".into(),
                props: vec![
                    Property {
                        label: "TITLE".into(),
                        field: "0",
                        value: PropValue::AttrText {
                            tag: "TITLE".into(),
                            nth: 0,
                            value: "hello".into(),
                        },
                    },
                    Property {
                        label: "TITLE".into(),
                        field: "0",
                        value: PropValue::AttrText {
                            tag: "TITLE".into(),
                            nth: 1,
                            value: "again".into(),
                        },
                    },
                ],
            },
            crate::scene::model::object::PropSection {
                title: "Reference".into(),
                props: vec![Property {
                    label: "Name".into(),
                    field: "name",
                    value: PropValue::EditChoice {
                        value: "Door".into(),
                        options: vec!["Door".into(), "Window".into()],
                    },
                }],
            },
        ]
    }

    #[test]
    fn translated_names_fit_the_palette_and_wrap_above_the_next_property() {
        use crate::scene::model::object::{PropSection, PropValue, Property};
        use crate::ui::style::{kit_metrics as km, text};

        let _guard = crate::ui::headless_ui_lock();
        let labels = [
            "Tabela stylów wydruku",
            "Ikona UCS w początku układu",
            "Dopasuj orientację do układu",
            "Opis",
        ];
        let mut panel = super::PropertiesPanel::default();
        panel.sections = vec![PropSection {
            title: "Blok".into(),
            props: labels
                .iter()
                .map(|name| Property {
                    label: (*name).into(),
                    field: "name",
                    value: PropValue::ReadOnly("Model".into()),
                })
                .collect(),
        }];

        for width in [420.0, 250.0, crate::ui::dock::DOCK_MIN_W] {
            let mut ui = iced_test::simulator(panel.view(width, Default::default()));
            let mut bottom = 0.0;
            for name in labels {
                let bounds = ui.find(name).expect("full name").visible_bounds().unwrap();
                assert!(bounds.y >= bottom, "{name} overlaps the previous row");
                assert!(bounds.x + bounds.width < width, "{name} outside the panel");
                if width == 420.0 || name == "Opis" {
                    assert_eq!(bounds.height, text::UI_LINE, "{name}");
                } else {
                    assert!(bounds.height >= 2.0 * text::UI_LINE, "{name}");
                }
                bottom = bounds.y + bounds.height;
            }
            assert_eq!(crate::ui::kit::name_column(), km::NAME_COL_W);
            assert_eq!(crate::ui::kit::row_indent(), km::INDENT);
        }
    }

    #[test]
    fn focus_transition_updates_the_active_field_highlight() {
        // The highlight is keyed to real keyboard focus: it persists only while
        // the focused widget is THAT field's text input, and clears when focus
        // moves to any other widget (or nowhere).
        //
        // Focus on the active field's own input → row stays marked active.
        let focused = prop_geom_field_id("pos_x");
        assert!(active_key_focused(
            Some(&FieldKey::Geom("pos_x")),
            Some(&focused)
        ));

        // Focus moves to another property field → superseded (cleared here; the
        // manual focus-setter then marks the new field active).
        assert!(!active_key_focused(
            Some(&FieldKey::Geom("pos_x")),
            Some(&prop_geom_field_id("pos_y"))
        ));

        // Focus moves to a non-property widget / nothing → cleared.
        assert!(!active_key_focused(
            Some(&FieldKey::Geom("pos_x")),
            Some(&prop_attr_field_id("TITLE", 0))
        ));
        assert!(!active_key_focused(Some(&FieldKey::Geom("pos_x")), None));

        // No active field (or one whose input isn't focused) never reads active.
        assert!(!active_key_focused(
            None,
            Some(&prop_geom_field_id("pos_x"))
        ));
    }

    #[test]
    fn prop_field_key_for_id_maps_focus_ids_to_active_keys() {
        let sections = sample_sections();
        let map = build_field_key_map(&sections);

        // A focused geometry edit field maps back to its `&'static str` key,
        // and round-trips through `active_key_focused`.
        let geom_id = prop_geom_field_id("pos_x");
        assert_eq!(map.get(&geom_id), Some(&FieldKey::Geom("pos_x")));
        assert!(active_key_focused(map.get(&geom_id), Some(&geom_id)));

        // A focused attribute edit field maps back to its tag key.
        // Two attributes sharing a tag get distinct ids and keys.
        for nth in [0, 1] {
            let attr_id = prop_attr_field_id("TITLE", nth);
            assert_eq!(map.get(&attr_id), Some(&attr_edit_key("TITLE", nth)));
            assert!(active_key_focused(map.get(&attr_id), Some(&attr_id)));
        }
        assert_ne!(prop_attr_field_id("TITLE", 0), prop_attr_field_id("TITLE", 1));

        // The caret-dropdown (EditChoice) is editable and maps to its field key.
        let name_id = prop_geom_field_id("name");
        assert_eq!(map.get(&name_id), Some(&FieldKey::Geom("name")));
        assert!(active_key_focused(map.get(&name_id), Some(&name_id)));

        // Unknown or non-property ids map to nothing.
        assert_eq!(map.get(&prop_geom_field_id("nope")), None);
        assert_eq!(map.get(&iced::widget::Id::new("elsewhere")), None);
    }

    /// The linetype field takes the press before the lineweight field below
    /// it hears of it; the lineweight list closes all the same (#6233).
    #[test]
    fn opening_a_list_closes_the_one_open_below_it() {
        use super::{Message, PropertiesPanel};
        use crate::scene::model::object::{PropSection, PropValue, Property};
        use iced_test::simulator::{click, Simulator};
        let row = |label: &str, value| Property {
            label: label.into(),
            field: "",
            value,
        };
        let mut panel = PropertiesPanel::empty();
        let types = vec![super::LinetypeItem {
            name: "ByLayer".into(),
            art: String::new(),
        }];
        panel.linetype_items = types.clone();
        panel.linetype_combo = super::combo_box::State::new(types);
        panel.sections = vec![PropSection {
            title: "General".into(),
            props: vec![
                row("Linetype", PropValue::LinetypeChoice("ByLayer".into())),
                row("Lineweight", PropValue::LwChoice(super::LineWeight::ByLayer)),
            ],
        }];
        let picked = |fields: &[&str]| {
            let mut ui = Simulator::with_size(
                iced::Settings::default(),
                (400.0, 900.0),
                panel.view(400.0, crate::ui::dock::Chrome::default()),
            );
            let mut low = 0.0_f32;
            for name in fields {
                let at = ui.find(*name).unwrap().visible_bounds().unwrap().center_y();
                low = low.max(at);
                ui.point_at(iced::Point::new(300.0, at));
                let _ = ui.simulate(click());
            }
            // Far down the long lineweight list, past the linetype's.
            ui.point_at(iced::Point::new(300.0, low + 200.0));
            let _ = ui.simulate(click());
            ui.into_messages()
                .any(|m| matches!(m, Message::Prop(PropMsg::LwChanged(_))))
        };
        assert!(picked(&["Lineweight"]), "the list is where the test looks");
        assert!(!picked(&["Lineweight", "Linetype"]), "the first list closed");
    }

    #[test]
    fn hatch_picker_filters_names_and_descriptions() {
        let ansi31 = crate::scene::model::hatch_patterns::find("ANSI31").unwrap();

        assert!(hatch_pattern_matches(ansi31, "ansi"));
        assert!(hatch_pattern_matches(ansi31, &ansi31.description));
        assert!(!hatch_pattern_matches(ansi31, "definitely-not-a-pattern"));
    }

    #[test]
    fn hatch_preview_scale_is_finite_and_visible() {
        let ansi31 = crate::scene::model::hatch_patterns::find("ANSI31").unwrap();
        let scale = hatch_preview_scale(&ansi31.gpu);

        assert!(scale.is_finite());
        assert!((0.01..=100.0).contains(&scale));
    }
}

/// Marks a dropdown toggle with the surface it came from (see
/// `PropertiesPanel::picker_in_quick`).
fn tag_picker(quick: bool, message: Message) -> Message {
    match message {
        Message::Prop(PropMsg::ColorPickerToggle)
        | Message::Prop(PropMsg::BgColorPickerToggle)
        | Message::Prop(PropMsg::ColorFieldToggle(_))
        | Message::Prop(PropMsg::EditChoiceToggle(_))
        | Message::Prop(PropMsg::HatchPatternPickerToggle(_)) => {
            Message::Prop(PropMsg::PickerSurface(quick, Box::new(message)))
        }
        other => other,
    }
}

#[cfg(test)]
mod template_exceptions_tests {
    use super::*;

    /// The number of clicks near the right end of the row that ask for the way
    /// back to the template.
    fn asks(value: &str) -> usize {
        let mut ui = iced_test::simulator::Simulator::with_size(
            iced::Settings::default(),
            (300.0, 40.0),
            render_template_exceptions_row("Template exceptions", value),
        );
        ui.point_at(iced::Point::new(288.0, 12.0));
        let _ = ui.simulate(iced_test::simulator::click());
        ui.into_messages()
            .filter(|message| matches!(message, Message::Prop(PropMsg::BackToViewTemplate)))
            .count()
    }

    #[test]
    fn the_way_back_is_there_only_with_exceptions() {
        assert_eq!(asks("3"), 1);
        assert_eq!(asks("0"), 0);
    }
}
