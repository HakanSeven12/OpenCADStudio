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
/// The field of the read-only rows plugins give for the selection (API v86).
pub const PLUGIN_SELECTION_FIELD: &str = "plugin_selection_value";
/// What the attribute sections of all blocks are folded by.
const BLOCK_ATTRIBUTES_FOLD_KEY: &str = "Block:";
/// In `expanded_groups` while the attributes a plugin shows itself are listed.
const COVERED_GROUP_KEY: &str = "plugin/covered-attributes";

/// Whether a plugin gave `section` for the selection.
pub fn is_plugin_section(section: &PropSection) -> bool {
    section
        .props
        .first()
        .is_some_and(|row| row.field == PLUGIN_SELECTION_FIELD || row.field == PLUGIN_EDIT_FIELD)
}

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

mod patterns;
mod quick;
mod rows;
pub use patterns::*;
pub use rows::*;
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
    /// What the folded editable sections of plugins are remembered by, by
    /// the title they show: the title says how many objects it stands for.
    pub plugin_fold_keys: HashMap<String, String>,
    /// Tags, in capitals, of the block attributes a plugin shows in a
    /// section of its own (API v122): their rows wait under one line.
    pub covered_attributes: HashSet<String>,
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
            plugin_fold_keys: HashMap::default(),
            covered_attributes: HashSet::default(),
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
        self.tab_order_of(|section| !self.is_folded(section), |prop| self.is_listed(prop))
    }

    /// What a folded `section` is remembered by: the title, but one key for
    /// the attributes of every block, and the plugin's own id for its section.
    pub fn fold_key(&self, section: &PropSection) -> String {
        if matches!(section.props.first().map(|row| &row.value), Some(PropValue::AttrText { .. })) {
            return BLOCK_ATTRIBUTES_FOLD_KEY.to_owned();
        }
        self.plugin_fold_keys
            .get(&section.title)
            .filter(|_| is_plugin_section(section))
            .unwrap_or(&section.title)
            .clone()
    }

    /// Whether the user folded `section`.
    pub fn is_folded(&self, section: &PropSection) -> bool {
        !self.collapsed_sections.is_empty() && self.collapsed_sections.contains(&self.fold_key(section))
    }

    /// Whether a plugin shows this attribute in a section of its own.
    fn is_covered(&self, prop: &crate::scene::model::object::Property) -> bool {
        match &prop.value {
            PropValue::AttrText { tag, .. } if !self.covered_attributes.is_empty() => {
                self.covered_attributes.contains(&tag.to_uppercase())
            }
            _ => false,
        }
    }

    /// Whether the palette lists the row now.
    fn is_listed(&self, prop: &crate::scene::model::object::Property) -> bool {
        !self.is_covered(prop) || self.expanded_groups.contains(COVERED_GROUP_KEY)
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
            let combo = combo_box(
                &self.selection_group_combo,
                "",
                self.selected_group.as_ref(),
                |v0| Message::Prop(PropMsg::SelectionGroupChanged(v0)),
            )
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .padding(Padding { top: 2.0, bottom: 2.0, left: 6.0, right: 18.0 })
            .input_style(combo_input_style)
            .menu_style(crate::ui::kit::pick_menu_style)
            .on_open(Message::Prop(PropMsg::ColorPickerClose))
            .width(Length::Fill);
            crate::ui::kit::marked(combo, list_arrow(crate::ui::icons::themed_arrow_down(9.0)))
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
            if self.is_folded(section) {
                continue;
            }
            for group in property_groups(section) {
                if widest >= limit {
                    return limit;
                }
                let prop = &group[0];
                if !self.is_listed(prop) {
                    continue;
                }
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
        let collapsed = self.is_folded(section);
        let hdr = crate::ui::kit::category_bar(
            section.title.clone(),
            collapsed,
            Message::Prop(PropMsg::SectionToggle(self.fold_key(section))),
        );
        let mut col = column![hdr].spacing(0);
        if collapsed {
            return col.into();
        }

        // The rows a plugin shows itself: one line that opens them in place.
        let covered: Vec<&str> =
            section.props.iter().filter(|row| self.is_covered(row)).map(|row| row.label.as_str()).collect();
        if !covered.is_empty() {
            let label = t!("Show All");
            self.building_row(&section.title, &label);
            col = col.push(render_group_row(
                &label,
                COVERED_GROUP_KEY.to_owned(),
                self.expanded_groups.contains(COVERED_GROUP_KEY),
                covered.join(", "),
            ));
        }
        for row in self.section_rows(section, &|row| self.is_listed(row)) {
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

    /// A number of a dynamic block, typed in a field.
    fn render_block_number_row<'a>(
        &'a self,
        label: &'a str,
        key: crate::scene::model::object::BlockParameterKey,
        value: &'a str,
        description: &'a str,
    ) -> Element<'a, Message> {
        let field = FieldKey::BlockParameter(key);
        let varies = crate::tr!("common", "varies");
        let mixed = key.batch_generation.is_some() && value == varies;
        let display = self
            .edit_buf
            .get(&field)
            .map(String::as_str)
            .unwrap_or(if mixed { "" } else { value });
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
        with_description(row, description)
    }

    /// A choice of a dynamic block, picked from a list.
    fn render_block_choice_row<'a>(
        &'a self,
        label: &'a str,
        key: crate::scene::model::object::BlockParameterKey,
        selected: usize,
        options: &'a [String],
        description: &'a str,
    ) -> Element<'a, Message> {
        let quick = self.rendering_quick.get();
        let open = self.open_block_picker == Some((key, quick));
        let shown = choice_cell_text(options, selected);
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
                        index == selected,
                    )
                })
                .collect();
            (rows, self.list_width(options.iter().map(String::as_str)))
        } else {
            (Vec::new(), 0.0)
        };
        let list = crate::ui::dropdown_list::DropdownList::new(rows)
            .selected((open && selected < options.len()).then_some(selected))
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
        with_description(row, description)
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
                self.render_block_number_row(label, *key, value, description)
            }
            PropValue::BlockChoice {
                key,
                selected,
                options,
                description,
            } => {
                self.render_block_choice_row(label, *key, *selected, options, description)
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
                with_description(row, description)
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
        let caret = edit_choice_caret(field, open);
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
    /// Toggle an entire Properties-panel section, keyed by
    /// [`PropertiesPanel::fold_key`].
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
mod tests;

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
