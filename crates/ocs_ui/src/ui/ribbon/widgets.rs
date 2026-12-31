// Shared rendering helpers, button styles, colours, layout constants, and
// free functions used by the Ribbon view/overlay methods.

use rustc_hash::FxHashMap as HashMap;
use std::cell::RefCell;

use document::types::{Color as AcadColor, LineWeight};
use iced::advanced::{
    layout, mouse, overlay, renderer, text as advanced_text, widget, Layout, Shell, Widget,
};
// Ribbon tooltips anchor to the right of their button so the cursor — which
// rests on the button itself — never covers the tip text. (#143)
use iced::widget::tooltip::Position as TipPos;
use iced::widget::{button, column, container, row, text};
use iced::{
    Background, Border, Color, Element, Event, Fill, Length, Padding, Pixels, Rectangle, Size,
    Theme, Vector,
};

use crate::modules::{IconKind, ModuleEvent, RibbonItem, StyleKey, ToolDef};
use crate::t;
use crate::ui::icons;
use crate::ui::message::Message;
use crate::ui::properties::linetype_display_name;
use crate::ui::style::{chrome, ribbon_metrics as metrics, text as ui_text};
use crate::ui::wrap_bar::PosReport;

use super::LayerInfo;
use crate::ui::messages::DocumentFileMsg;
use crate::ui::messages::FileOpenMsg;
use crate::ui::messages::HistoryMsg;
use crate::ui::messages::PanelsMsg;
use crate::ui::messages::RenderMenuMsg;
use crate::ui::ribbon::RibbonMsg;

/// The commands of the palettes whose buttons light while they show, beside
/// the ones with a field of their own in [`ToggleState`].
pub const PALETTE_COMMANDS: [(&str, crate::ui::dock::PanelId); 8] = {
    use crate::ui::dock::PanelId;
    [
        ("FILESPALETTE", PanelId::Files),
        ("ASSISTANT", PanelId::Assistant),
        ("QUICKCALC", PanelId::QuickCalc),
        ("EXTERNALREFERENCES", PanelId::ExternalReferences),
        ("GEOMETRYCLEANUPOPEN", PanelId::GeometryCleanup),
        ("ADCENTER", PanelId::DesignCenter),
        ("TEXTSCR", PanelId::CommandHistory),
        ("LAYERS", PanelId::Layers),
    ]
};

/// Live on/off state of every ribbon toggle button. Passed as a single value
/// through the render path so adding a new toggle only touches `is_active_tool`
/// plus the `Ribbon::toggle_state` builder — not every render-function signature
/// and call site.
#[derive(Clone, Copy)]
pub(super) struct ToggleState<'t> {
    pub ortho_mode: bool,
    pub show_viewcube: bool,
    pub show_ucs_icon: bool,
    pub show_viewport_highlight: bool,
    pub show_properties: bool,
    pub show_count_palette: bool,
    pub show_graphic_attributes: bool,
    pub show_tool_palettes: bool,
    pub show_authoring_palettes: bool,
    pub show_parameters_manager: bool,
    pub show_block_palette: bool,
    pub show_sheet_set: bool,
    pub show_file_tabs: bool,
    pub show_layout_tabs: bool,
    pub show_table_cell_panel: bool,
    pub group_selection: bool,
    pub group_box: bool,
    pub constraint_annotational: bool,
    pub surface_associativity: bool,
    /// Which of [`PALETTE_COMMANDS`]' palettes show.
    pub palettes_on: [bool; PALETTE_COMMANDS.len()],
    /// The user's toggle buttons that are on, by their state's place.
    pub toggles_on: &'t [bool],
}

/// How a user's toggle button's id starts: then its state's place, `:`
/// and its command line.
pub(super) const TOGGLE_ID: &str = "utoggle:";

/// Whether toggle id `id` (see [`TOGGLE_ID`]) is on in `on`.
fn toggle_on(id: &str, on: &[bool]) -> Option<bool> {
    let place = id
        .strip_prefix(TOGGLE_ID)?
        .split(':')
        .next()?
        .parse::<usize>()
        .ok()?;
    Some(on.get(place).copied().unwrap_or(false))
}

#[cfg(test)]
mod toggle_tests {
    /// A toggle is on by its state's place, also past the 128th.
    #[test]
    fn a_toggle_past_the_128th_lights() {
        let mut on = vec![false; 200];
        on[150] = true;
        assert_eq!(super::toggle_on("utoggle:150:_GRID", &on), Some(true));
        assert_eq!(super::toggle_on("utoggle:149:_GRID", &on), Some(false));
        assert_eq!(super::toggle_on("utoggle:900:_GRID", &on), Some(false));
        assert_eq!(super::toggle_on("_GRID", &on), None);
    }
}

// ── Layout constants ──────────────────────────────────────────────────────

// The sizes come from `ribbon_metrics`; these names are the ribbon's.

/// Height of a small (one-row) button; three rows and their gaps make the
/// height of a large button.
pub(super) const ROW_H: f32 = metrics::ROW_H;
/// Gap between the rows of small buttons.
pub(super) const ROW_GAP: f32 = metrics::GAP;
/// Height of a large button: three small rows.
pub(super) const LARGE_H: f32 = metrics::LARGE_H;
/// Icon size inside a large button.
pub(super) const LARGE_ICON: f32 = metrics::LARGE_ICON;
/// Icon size inside a small button.
pub(super) const SMALL_ICON: f32 = metrics::SMALL_ICON;
/// Narrowest large button.
pub(super) const LARGE_W: f32 = 52.0;
/// Horizontal button padding surrounding a large tool's label.
const LARGE_LABEL_HPAD: f32 = 8.0;
/// Large ribbon labels use at most two lines before their button grows.
const LARGE_LABEL_LINES: f32 = 2.0;
const LARGE_LABEL_SIZE: f32 = 12.0;
/// Line height of a large button's label, in whole pixels (was 1.15 x 12 =
/// 13.8 px, which put the second line on a fractional pixel).
const LARGE_LABEL_LINE: f32 = 14.0;
/// Padding around a small button's icon.
const SMALL_PAD: f32 = metrics::SMALL_PAD;
/// The sizes a one-row and a medium button differ in.
#[derive(Clone, Copy)]
struct ButtonSize {
    height: f32,
    icon: f32,
    /// Around an icon alone, and left of an icon with a name.
    pad: f32,
}
const SMALL: ButtonSize = ButtonSize {
    height: ROW_H,
    icon: SMALL_ICON,
    pad: SMALL_PAD,
};
/// Two medium buttons and their gap are as high as a large button.
const MEDIUM: ButtonSize = ButtonSize {
    height: metrics::MEDIUM_H,
    icon: metrics::MEDIUM_ICON,
    pad: (metrics::MEDIUM_H - metrics::MEDIUM_ICON) / 2.0,
};
/// Width of an icon-only small button.
pub(super) const SMALL_W: f32 = metrics::SMALL_W;
/// Width of the arrow part of a split button.
pub(super) const ARROW_W: f32 = metrics::SPLIT_ARROW_W;
/// Size of button labels.
pub(super) const LABEL_SIZE: f32 = 12.0;
/// Ribbon tool-area height with panel titles.
pub(super) const TOOL_BAR_H: f32 = metrics::TOOL_AREA_H;
/// Ribbon tool-area height without panel titles.
pub(super) const TOOL_BAR_H_UNTITLED: f32 = metrics::TOOL_AREA_UNTITLED_H;
/// Height of the title strip at the bottom of a panel.
pub(super) const PANEL_TITLE_H: f32 = metrics::TITLE_STRIP_H;
/// Size of a panel title.
pub(super) const PANEL_TITLE_SIZE: f32 = crate::ui::style::text::UI;

/// Gap between the combo dropdown and the tool rows beneath it.
const COMBO_ROW_SPACING: f32 = ROW_GAP;
/// Shared padding of combo-style panels (Layers, Properties, style
/// selectors): none, so their lists stand as far from the panel's edge and
/// from a neighbouring button as buttons do from each other and the edge.
const COMBO_PANEL_PAD: Padding = Padding::ZERO;

// ── Automatic large-button sizing ────────────────────────────────────────

thread_local! {
    /// Ribbon layout runs on every pointer-driven view update. Cache the font-
    /// measured width per translated label so the automatic sizing stays cheap.
    /// Tagged with the UI-font generation it was measured with.
    static LARGE_WIDTH_CACHE: RefCell<(u32, HashMap<String, f32>)> =
        RefCell::new((0, HashMap::default()));
}

thread_local! {
    /// Tool ids a plugin greyed out in the active drawing
    /// (`HostApi::set_ribbon_enabled`), set before each ribbon draw.
    static DISABLED_TOOLS: RefCell<std::collections::HashSet<String>> = RefCell::default();
    /// Tool ids on the user's panels that OCS has no command for: clickable
    /// only while something runs them (a plugin or LISP file that is loaded).
    static WATCHED_TOOLS: RefCell<std::collections::HashSet<&'static str>> = RefCell::default();
}

/// Have tool `id` grey while nothing runs it, or (off) no longer.
pub(super) fn watch_tool(id: &'static str, on: bool) {
    WATCHED_TOOLS.with_borrow_mut(|tools| {
        if on {
            tools.insert(id);
        } else {
            tools.remove(id);
        }
    });
}

/// The tools greyed out in the drawing the ribbon is drawn for.
pub fn set_disabled_tools(tools: &std::collections::HashSet<String>) {
    DISABLED_TOOLS.with(|cur| {
        let mut cur = cur.borrow_mut();
        if *cur != *tools {
            cur.clone_from(tools);
        }
    });
}

/// Whether ribbon tool `id` can be clicked.
pub fn tool_enabled(id: &str) -> bool {
    !super::hatch_tab::unavailable(id)
        && !super::text_editor::unavailable(id)
        && DISABLED_TOOLS.with(|tools| !tools.borrow().contains(id))
        && (!WATCHED_TOOLS.with_borrow(|tools| tools.contains(id)) || crate::ui::runnable::runs(id))
}

/// Dropdown items that report a state and cannot be picked.
pub(super) fn is_disabled_item(cmd: &str) -> bool {
    matches!(cmd, "FRAMES3" | "UOSNAP2")
}

fn ribbon_label_bounds(
    renderer: &iced::Renderer,
    label: &str,
    width: f32,
    wrapping: advanced_text::Wrapping,
) -> Size {
    use advanced_text::{Paragraph as _, Renderer as _};

    let paragraph =
        <iced::Renderer as advanced_text::Renderer>::Paragraph::with_text(advanced_text::Text {
            content: label,
            bounds: Size::new(width, f32::INFINITY),
            size: Pixels(LARGE_LABEL_SIZE),
            line_height: advanced_text::LineHeight::Absolute(Pixels(LARGE_LABEL_LINE)),
            font: renderer.default_font(),
            align_x: advanced_text::Alignment::Center,
            align_y: iced::alignment::Vertical::Center,
            shaping: advanced_text::Shaping::default(),
            wrapping,
            ellipsis: advanced_text::Ellipsis::None,
            // Hinting is off in the pinned iced: `iced_graphics::text::hint_factor`
            // returns `None`; follow `renderer.hint_factor()` once it is enabled.
            hint_factor: None,
        });
    paragraph.min_bounds()
}

/// Measure the translated label at the normal button width. It wraps first;
/// only labels that would need more than two lines widen their button. The
/// binary search uses the renderer's real font metrics, so locale and UI scale
/// changes do not rely on character-count estimates.
fn measure_large_width(renderer: &iced::Renderer, label: &str) -> f32 {
    let base_inner = (LARGE_W - LARGE_LABEL_HPAD).max(1.0);
    let line_height = advanced_text::LineHeight::Absolute(Pixels(LARGE_LABEL_LINE))
        .to_absolute(Pixels(LARGE_LABEL_SIZE))
        .0;
    let max_label_height = line_height * LARGE_LABEL_LINES + 0.5;
    let fits = |width: f32| {
        let bounds = ribbon_label_bounds(renderer, label, width, advanced_text::Wrapping::Word);
        bounds.width <= width + 0.5 && bounds.height <= max_label_height
    };

    if fits(base_inner) {
        return LARGE_W;
    }

    let natural = ribbon_label_bounds(
        renderer,
        label,
        f32::INFINITY,
        advanced_text::Wrapping::None,
    )
    .width
    .max(base_inner);
    if !fits(natural) {
        return (natural + LARGE_LABEL_HPAD).ceil();
    }

    let mut low = base_inner;
    let mut high = natural;
    for _ in 0..10 {
        let mid = (low + high) * 0.5;
        if fits(mid) {
            high = mid;
        } else {
            low = mid;
        }
    }
    (high + LARGE_LABEL_HPAD).ceil().max(LARGE_W)
}

/// The width of a large split button: its label's lines unwrapped, the last
/// one followed by the arrow when there are two.
fn measure_split_width(renderer: &iced::Renderer, label: &str) -> f32 {
    let (first, second) = split_label(label);
    let natural = |line: &str| {
        ribbon_label_bounds(renderer, line, f32::INFINITY, advanced_text::Wrapping::None).width
    };
    let widest = match second {
        Some(second) => natural(first).max(natural(second) + 2.0 + metrics::DROPDOWN_ARROW_W),
        None => natural(first),
    };
    (widest + LARGE_LABEL_HPAD).ceil().max(LARGE_W)
}

/// A large split button's label as its first line and its second: at its
/// break, else at the space nearest its middle (`Zoom Extents`).
fn split_label(label: &str) -> (&str, Option<&str>) {
    if let Some((first, second)) = label.split_once('\n') {
        return (first, Some(second));
    }
    let middle = label.len() / 2;
    match label
        .match_indices(' ')
        .map(|(at, _)| at)
        .min_by_key(|at| at.abs_diff(middle))
    {
        Some(at) => (&label[..at], Some(&label[at + 1..])),
        None => (label, None),
    }
}

fn automatic_large_width(renderer: &iced::Renderer, label: &str, split: bool) -> f32 {
    let generation = crate::sys::ui_font::generation();
    // A split button's label is measured differently: key it apart.
    let key = if split {
        format!("\u{1}{label}")
    } else {
        label.to_string()
    };
    if let Some(width) = LARGE_WIDTH_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.0 != generation {
            *cache = (generation, HashMap::default());
        }
        cache.1.get(&key).copied()
    }) {
        return width;
    }

    let width = if split {
        measure_split_width(renderer, label)
    } else {
        measure_large_width(renderer, label)
    };
    LARGE_WIDTH_CACHE.with(|cache| {
        cache.borrow_mut().1.insert(key, width);
    });
    width
}

struct AutomaticLargeWidth<'a> {
    label: String,
    split: bool,
    content: Element<'a, Message>,
}

impl Widget<Message, Theme, iced::Renderer> for AutomaticLargeWidth<'_> {
    fn tag(&self) -> widget::tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> widget::tree::State {
        self.content.as_widget().state()
    }

    fn diff(&mut self, tree: &mut widget::Tree) {
        self.content.as_widget_mut().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, self.content.as_widget().size().height)
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = automatic_large_width(renderer, &self.label, self.split);
        self.content
            .as_widget_mut()
            .layout(tree, renderer, &limits.width(Length::Fixed(width)))
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content
            .as_widget_mut()
            .update(tree, event, layout, cursor, renderer, shell, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut widget::Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

pub(super) fn automatic_large_button<'a>(
    label: String,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    Element::new(AutomaticLargeWidth {
        label,
        split: false,
        content,
    })
}

/// A large button whose label stays on one line, as wide as that line (a
/// collapsed panel's title). A label without a line break is measured by
/// `measure_split_width` as one unwrapped line.
pub(super) fn automatic_one_line_button<'a>(
    label: String,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    automatic_split_button(label.replace('\n', " "), content)
}

/// A large split button sized to its label (see `measure_split_width`).
fn automatic_split_button<'a>(
    label: String,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    Element::new(AutomaticLargeWidth {
        label,
        split: true,
        content,
    })
}

/// A large button's label: 12 px, centred, at most two lines.
fn large_label<'a>(label: String) -> iced::widget::Text<'a, Theme, iced::Renderer> {
    text(label)
        .size(LARGE_LABEL_SIZE)
        .line_height(Pixels(LARGE_LABEL_LINE))
        .width(Fill)
        .align_x(iced::Center)
}

// ── Tab-bar constants ──────────────────────────────────────────────────────

pub(super) const TOP_ARR_W: f32 = metrics::QAT_SPLIT_ARROW_W;
pub(super) const TOP_HIST_W: f32 = metrics::QAT_BUTTON;
pub(super) const TOP_HIST_GAP: f32 = metrics::QAT_GAP;
/// Height of the quick-access buttons.
pub(super) const TOP_BUTTON_H: f32 = metrics::QAT_BUTTON;

// ── Dropdown / combo ID constants ─────────────────────────────────────────

pub const UNDO_HISTORY_ID: &str = "UNDO_HISTORY";
pub const REDO_HISTORY_ID: &str = "REDO_HISTORY";
pub const LAYER_COMBO_ID: &str = "LAYER_COMBO";
/// The layer list's search box, focused when the list opens.
pub const LAYER_SEARCH_ID: &str = "LAYER_SEARCH";
pub(super) const PROP_COLOR_ID: &str = "PROP_COLOR";
pub(super) const PROP_LINETYPE_ID: &str = "PROP_LINETYPE";
pub(super) const PROP_LW_ID: &str = "PROP_LW";
/// Icons in front of the Properties panel's Color / Linetype / Lineweight
/// combos.
/// The name of a property command the Properties panel's buttons run, for
/// their tips.
fn command_title(command: &str) -> &'static str {
    match command {
        "COLOR" => "Color",
        "LINETYPE" => "Linetype",
        _ => "Lineweight",
    }
}

pub(super) const PROP_COLOR_ICON: &[u8] =
    include_bytes!("../../../../../assets/icons/color_palette.svg");
pub(super) const PROP_LINETYPE_ICON: &[u8] =
    include_bytes!("../../../../../assets/icons/attributes/linetype.svg");
pub(super) const PROP_LW_ICON: &[u8] =
    include_bytes!("../../../../../assets/icons/attributes/lineweight.svg");

// ── Style context (passed from Ribbon to render_large) ────────────────────

#[derive(Clone, Copy)]
pub(super) struct StyleContext<'a> {
    pub property_style_selection: Option<&'a (StyleKey, String)>,
    pub text_style_names: &'a [String],
    pub active_text_style: &'a str,
    pub dim_style_names: &'a [String],
    pub active_dim_style: &'a str,
    pub mleader_style_names: &'a [String],
    pub active_mleader_style: &'a str,
    pub table_style_names: &'a [String],
    pub active_table_style: &'a str,
    /// Annotate > Text: what the find box holds and the text height shown.
    pub text_find: &'a str,
    pub text_height: &'a str,
    /// Annotate > Dimensions: DIMLAYER (empty: the current layer) and the
    /// colour of the layer it names.
    pub dim_layer: &'a str,
    pub dim_layer_color: Option<iced::Color>,
    /// Annotate > Leaders: MLEADERLAYER, likewise.
    pub mleader_layer: &'a str,
    pub mleader_layer_color: Option<iced::Color>,
}

impl<'a> StyleContext<'a> {
    /// The style the list of `key` shows: that of the selected objects it
    /// is for, else the current one.
    pub(super) fn shown_for(&self, key: StyleKey) -> &str {
        self.property_style_selection
            .filter(|(selected, _)| *selected == key)
            .map_or_else(|| self.active_for(key), |(_, name)| name.as_str())
    }

    pub(super) fn names_for(&self, key: StyleKey) -> &[String] {
        match key {
            StyleKey::TextStyle => self.text_style_names,
            StyleKey::DimStyle => self.dim_style_names,
            StyleKey::MLeaderStyle => self.mleader_style_names,
            StyleKey::TableStyle => self.table_style_names,
        }
    }
    pub(super) fn active_for(&self, key: StyleKey) -> &str {
        match key {
            StyleKey::TextStyle => self.active_text_style,
            StyleKey::DimStyle => self.active_dim_style,
            StyleKey::MLeaderStyle => self.active_mleader_style,
            StyleKey::TableStyle => self.active_table_style,
        }
    }
}

// ── Layout helpers ─────────────────────────────────────────────────────────

/// Flush up-to-3 small items as a vertical column into the group row.
pub(super) fn flush_small_col<'a>(
    buf: &mut Vec<Element<'a, Message>>,
    out: &mut Vec<Element<'a, Message>>,
) {
    if buf.is_empty() {
        return;
    }
    // The buttons of a column take its width, so their outlines line up.
    let col = super::stretch_column::StretchColumn::new(std::mem::take(buf), ROW_GAP);
    out.push(col.into());
}

pub(super) fn make_icon(icon: IconKind, size: f32) -> Element<'static, Message> {
    match icon {
        IconKind::Glyph(s) => text(s).size(size * 0.7).into(),
        IconKind::Svg(bytes) => icons::tool(bytes, size),
    }
}

pub(super) fn is_active_tool(
    id: &str,
    active_tool: &Option<String>,
    state: &ToggleState<'_>,
) -> bool {
    match id {
        "ORTHO" => state.ortho_mode,
        "PERSP" => !state.ortho_mode,
        "NAVVCUBE" => state.show_viewcube,
        "UCSICON" => state.show_ucs_icon,
        "VPHIGHLIGHT" => state.show_viewport_highlight,
        "PROPERTIES" => state.show_properties,
        "COUNTLIST" => state.show_count_palette,
        "GRAPHICATTRIBUTES" => state.show_graphic_attributes,
        "TOOLPALETTES" => state.show_tool_palettes,
        "BAUTHORPALETTE" => state.show_authoring_palettes,
        // The id is the command name, and the Parametric tab carries a tool with
        // it too; the light follows the pane, which only exists in a session.
        "PARAMETERS" => state.show_parameters_manager,
        "BLOCKPALETTE" => state.show_block_palette,
        "SHEETSET" => state.show_sheet_set,
        "FILETAB" => state.show_file_tabs,
        "LAYOUTTAB" => state.show_layout_tabs,
        "_TCELLPANEL" => state.show_table_cell_panel,
        "TOGGLEGROUPS" => state.group_selection,
        "GROUPDISPLAYMODE TOGGLE" => state.group_box,
        "CCONSTRAINTFORM 0" => !state.constraint_annotational,
        "CCONSTRAINTFORM 1" => state.constraint_annotational,
        "SURFACEASSOCIATIVITY" => state.surface_associativity,
        "SURFACEMODELINGMODE" => crate::modules::surface::modeling_mode() == 1,
        "SURFACEAUTOTRIM" => crate::modules::mesh::var("SURFACEAUTOTRIM") != 0.0,
        id => toggle_on(id, state.toggles_on).unwrap_or_else(|| {
            PALETTE_COMMANDS
                .iter()
                .zip(state.palettes_on)
                .any(|((command, _), on)| on && *command == id)
                || active_tool.as_deref() == Some(id)
                || super::text_editor::lit(id)
                || super::hatch_tab::lit(id)
                || super::image_tab::lit(id)
                || super::layout_tab::lit(id)
        }),
    }
}

// ── Button style ───────────────────────────────────────────────────────────

/// A ribbon button: lit while its command runs or its switch is on, and on
/// hover filled with `hover` inside a `hover_border` outline.
pub(super) fn tool_btn_style(
    theme: &Theme,
    is_active: bool,
    status: button::Status,
) -> button::Style {
    crate::ui::kit::flat_button_style(is_active)(theme, status)
}

/// One part of a split button. The parts fill on hover; the outline is the
/// split button's own, around both parts (see `split_outline`).
pub(super) fn split_part_style(
    theme: &Theme,
    is_active: bool,
    status: button::Status,
) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let background = if is_active {
        Some(chrome::lit(theme))
    } else if hovered {
        Some(chrome::hover(theme))
    } else {
        None
    };
    button::Style {
        background: background.map(Background::Color),
        text_color: if is_active || hovered {
            chrome::strong(theme)
        } else {
            chrome::text(theme)
        },
        border: Border {
            radius: BUTTON_RADIUS.into(),
            color: if is_active {
                chrome::lit_border(theme)
            } else {
                Color::TRANSPARENT
            },
            width: if is_active { 1.0 } else { 0.0 },
        },
        shadow: iced::Shadow::default(),
        snap: false,
        focus_ring: None,
    }
}

/// Corner radius of ribbon buttons.
pub(super) const BUTTON_RADIUS: f32 = 2.0;

/// The outline a split button shows while the pointer is on either part.
pub(super) fn split_outline<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    let outline = container(iced::widget::Space::new().width(Fill).height(Fill))
        .width(Fill)
        .height(Fill)
        .style(|theme: &Theme| container::Style {
            border: Border {
                color: chrome::hover_border(theme),
                width: crate::ui::icons::hairline(),
                radius: BUTTON_RADIUS.into(),
            },
            ..Default::default()
        });
    iced::widget::hover(content, outline)
}

/// The closed current-layer combo `width` wide: the current layer's on,
/// freeze and lock states, its colour and name, and the arrow that opens
/// the layer list `id`. It reports its bounds under `id`, which the list
/// opens under.
/// Clicking the colour swatch opens the current layer's colour palette.
pub(super) fn layer_combo_face<'a>(
    id: &str,
    layer_infos: &[LayerInfo],
    active_layer: &str,
    is_open: bool,
    width: f32,
    keytip_label: bool,
) -> Element<'a, Message> {
    let info = layer_infos.iter().find(|l| l.name == active_layer);
    let lc = info.map(|l| l.color).unwrap_or(Color::WHITE);
    let lv = info.map(|l| l.visible).unwrap_or(true);
    let lf = info.map(|l| l.frozen).unwrap_or(false);
    let ll = info.map(|l| l.locked).unwrap_or(false);

    // Each state icon and the swatch sit in a cell as wide as the layer
    // list's buttons, side by side as there, so the closed combo's columns
    // line up with the list's (#5080): the box's padding stands for the
    // list's room before its first button.
    let cell = |icon: Element<'a, Message>| container(icon).padding(Padding::ZERO.right(8.0));
    let vis_icon = cell(icons::tool(icons::layer_visible(lv), SMALL_ICON));
    let freeze_icon = cell(icons::tool(icons::layer_freeze(lf), SMALL_ICON));
    let lock_icon = cell(icons::tool(icons::layer_lock(ll), SMALL_ICON));
    let swatch = button(
        container(container(text(""))
            .style(move |theme: &Theme| container::Style {
                background: Some(Background::Color(lc)),
                border: Border {
                    color: chrome::border(theme),
                    width: crate::ui::icons::hairline(),
                    radius: 1.0.into(),
                },
                ..Default::default()
            })
            .width(12)
            .height(12))
        .center(Length::Fixed(SMALL_ICON)),
    )
    .padding(Padding::ZERO.right(8.0))
    .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(format!(
        "LAYER_COLOR:{id}"
    ))))
    .style(button::text);

    // The closed label is cut where the name box ends, in the middle so
    // names that differ only at the end still read apart; the dropdown
    // itself keeps the complete layer name available.
    let name_label =
        || crate::ui::kit::one_line_middle(text(active_layer.to_string())).size(ui_text::UI);
    let label: Element<'a, Message> = if keytip_label {
        super::keytips::label_anchor(|| super::keytips::label_id(id), name_label())
    } else {
        name_label().into()
    };

    let combo_btn = list_box(
        vec![row![vis_icon, freeze_icon, lock_icon, swatch]
            .align_y(iced::Center)
            .into()],
        label,
        is_open,
        width,
    )
    .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
        id.to_string(),
    )));
    PosReport::owned(id.to_string(), combo_btn).into()
}

/// A list's closed face, as every list on the ribbon, the Quick Access
/// Toolbar and the toolbars draws it: `lead` (a swatch, the layer's
/// switches), `label` cut at the box's end and the arrow, in a box
/// `width` wide. Without a press it is greyed.
pub fn list_box<'a>(
    lead: Vec<Element<'a, Message>>,
    label: impl Into<Element<'a, Message>>,
    is_open: bool,
    width: impl Into<Length>,
) -> button::Button<'a, Message> {
    let mut parts = lead;
    parts.push(container(label).width(Length::Fill).clip(true).into());
    parts.push(icons::dropdown_arrow());
    button(row(parts).spacing(4).align_y(iced::Center))
        .style(move |theme: &Theme, status| combo_btn_style(theme, is_open, status, 3.0))
        .padding([0, 8])
        .height(metrics::COMBO_H)
        .width(width)
}

/// A list of texts in the look of [`list_box`], which opens and picks by
/// itself: the lists of the contextual tabs (text, hatch, block). Without
/// `on_select` it is greyed.
pub(super) fn text_list<'a>(
    options: Vec<String>,
    selected: Option<String>,
    placeholder: String,
    width: impl Into<Length>,
    on_select: Option<Box<dyn Fn(String) -> Message + 'a>>,
) -> Element<'a, Message> {
    use iced::widget::pick_list::{Handle, Status, Style};
    const PAD_X: f32 = 8.0;
    const PAD_Y: f32 = (metrics::COMBO_H - ui_text::UI_LINE) / 2.0;
    let mut list =
        crate::ui::dropdown_list::pick_list(selected, options, |value: &String| value.clone())
            .placeholder(placeholder)
            .handle(Handle::None)
            .text_size(ui_text::UI)
            .line_height(ui_text::line())
            .padding(Padding {
                top: PAD_Y,
                right: PAD_X + metrics::DROPDOWN_ARROW_W + 4.0,
                bottom: PAD_Y,
                left: PAD_X,
            })
            .width(width)
            .style(|theme: &Theme, status| {
                let (open, button) = match status {
                    Status::Opened { .. } => (true, button::Status::Active),
                    Status::Hovered => (false, button::Status::Hovered),
                    Status::Active => (false, button::Status::Active),
                    Status::Disabled => (false, button::Status::Disabled),
                };
                let look = combo_btn_style(theme, open, button, BUTTON_RADIUS);
                Style {
                    text_color: if matches!(status, Status::Disabled) {
                        chrome::muted(theme)
                    } else {
                        look.text_color
                    },
                    placeholder_color: chrome::muted(theme),
                    handle_color: look.text_color,
                    background: look
                        .background
                        .unwrap_or(Background::Color(chrome::bar(theme))),
                    border: look.border,
                }
            })
            .menu_style(crate::ui::kit::pick_menu_style);
    if let Some(on_select) = on_select {
        list = list.on_select(on_select);
    }
    let arrow = container(icons::dropdown_arrow())
        .padding(Padding::ZERO.right(PAD_X))
        .align_right(Fill)
        .center_y(Fill)
        .style(|theme: &Theme| container::Style {
            text_color: Some(chrome::text(theme)),
            ..Default::default()
        });
    crate::ui::kit::marked(list, arrow)
}

/// A list's value on one line, cut in the middle, at the UI size; `greyed` when it cannot be
/// changed.
pub fn list_label<'a>(value: impl Into<String>, greyed: bool) -> iced::widget::Text<'a> {
    let label = crate::ui::kit::one_line_middle(text(value.into())).size(ui_text::UI);
    if greyed {
        label.style(|theme: &Theme| text::Style {
            color: Some(chrome::muted(theme)),
        })
    } else {
        label
    }
}

#[cfg(test)]
mod layer_color_tests {
    use super::*;

    /// A CUI macro's tip names the command line it types, and finds that
    /// command's description, as the shipped panels' buttons do.
    #[test]
    fn a_macros_tip_shows_the_plain_command() {
        let tip = tool_tip_text("Move", "^C^C_MOVE");
        assert_eq!(tip, tool_tip_text("Move", "MOVE"));
        assert!(tip.ends_with("MOVE") && !tip.contains("^C"));
        assert!(tool_tip_text("Zoom", "^C^C_ZOOM;_P").ends_with("ZOOM P"));
    }

    /// A command's own help text comes before its summary, on the ribbon and
    /// on a toolbar; without one the summary is back.
    #[test]
    fn a_help_text_of_its_own_comes_before_the_summary() {
        use crate::ui::cui::command::own_help;
        let mut file = crate::ui::cui::main_cui().clone();
        assert_eq!(own_help(&file), []);
        let summary = command_help("LINE").expect("LINE has a summary");
        let plain = tool_tip_text("Line", "^C^C_LINE");
        assert!(plain.replace('\n', " ").contains(&summary), "{plain}");
        assert_eq!(tool_tip("Line", "^C^C_LINE", " "), plain);

        let line = file
            .commands
            .iter_mut()
            .find(|c| crate::ui::cui::xml::shown_line(&c.macro_) == "LINE")
            .expect("LINE is in the list");
        line.help = "My own help".into();
        crate::ui::user_commands::publish_help(own_help(&file));
        let own = tool_tip_text("Line", "^C^C_LINE");
        assert_eq!(own.lines().nth(1), Some("My own help"));
        assert_eq!(tool_tip("Line", "^C^C_LINE", "My own help"), own);
        assert_eq!(command_help("LINE"), Some(summary));

        crate::ui::user_commands::publish_help(Vec::new());
        assert_eq!(tool_tip_text("Line", "^C^C_LINE"), plain);
    }

    #[test]
    fn ribbon_layer_color_swatch_click_does_not_open_layer_list() {
        for id in [LAYER_COMBO_ID, "QAT_LAYER_COMBO"] {
            let face = layer_combo_face(id, &[], "0", false, 250., false);
            let mut ui = iced_test::simulator::Simulator::with_size(
                iced::Settings::default(),
                (260., 40.),
                face,
            );
            ui.point_at(iced::Point::new(88., metrics::COMBO_H / 2.));
            ui.simulate([
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
            ]);
            let ids: Vec<_> = ui
                .into_messages()
                .filter_map(|m| match m {
                    Message::Panels(PanelsMsg::ToggleRibbonDropdown(id)) => Some(id),
                    _ => None,
                })
                .collect();
            assert_eq!(ids, vec![format!("LAYER_COLOR:{id}")]);
        }
    }
}

/// A combo box in a panel (layer, colour, linetype, lineweight, styles).
pub(super) fn combo_btn_style(
    theme: &Theme,
    is_open: bool,
    status: button::Status,
    _radius: f32,
) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(Background::Color(if hovered || is_open {
            chrome::hover(theme)
        } else {
            chrome::bar(theme)
        })),
        text_color: chrome::text(theme),
        border: Border {
            radius: BUTTON_RADIUS.into(),
            width: crate::ui::icons::hairline(),
            color: if is_open {
                chrome::accent(theme)
            } else if hovered {
                chrome::hover_border(theme)
            } else {
                chrome::border(theme)
            },
        },
        ..Default::default()
    }
}

pub(super) fn muted_text_style(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(chrome::muted(theme)),
    }
}

// ── Tooltip helpers ────────────────────────────────────────────────────────

/// A tool's tooltip: its name, its description when one is known, and the
/// command it runs.
pub(super) fn tool_tip_text(label: &str, id: &str) -> String {
    let own = crate::ui::user_commands::help(&crate::ui::cui::xml::shown_line(id));
    tip_text(label, id, own)
}

/// The tooltip of a tool titled `label` that runs `macro_`: its own `help`
/// where it has one, as [`tool_tip_text`] else.
pub fn tool_tip(label: &str, macro_: &str, help: &str) -> String {
    let help = help.trim();
    tip_text(label, macro_, (!help.is_empty()).then(|| help.to_string()))
}

fn tip_text(label: &str, id: &str, own: Option<String>) -> String {
    let (id, summary) = command_line_summary(id);
    match own.or(summary) {
        Some(description) => {
            // Broken at word ends so a long summary stays a narrow tip.
            let mut wrapped = String::new();
            let mut line = 0;
            for word in description.split(' ') {
                if line > 0 && line + word.len() > 56 {
                    wrapped.push('\n');
                    line = 0;
                } else if line > 0 {
                    wrapped.push(' ');
                    line += 1;
                }
                wrapped.push_str(word);
                line += word.len();
            }
            format!("{label}\n{wrapped}\n{} {id}", t!("Command:"))
        }
        None => format!("{label}\n{} {id}", t!("Command:")),
    }
}

/// The command line macro `id` types, and the description its tooltip
/// shows: the command's summary, or the user command's tip.
fn command_line_summary(id: &str) -> (String, Option<String>) {
    let line = crate::ui::cui::xml::shown_line(id);
    // A macro (`PDFIMPORT;FILE`) shows the command it starts.
    let id = line.split(';').next().unwrap_or(&line).to_string();
    // A command with an option (`ZOOM WINDOW`) or a ribbon token (`ARC_3P`)
    // falls back to its command's summary.
    let summary = if crate::ui::user_commands::exists(&id) {
        crate::ui::user_commands::tooltip(&id)
    } else {
        crate::command::command_summary(&id)
            .or_else(|| crate::command::command_summary(id.split_whitespace().next()?))
            .or_else(|| crate::command::command_summary(id.split('_').next()?))
            .map(|summary| summary.to_string())
    };
    (id, summary)
}

/// What a tool running `macro_` does, as its tooltip says it: for a help
/// text where the tool has none of its own.
pub fn command_help(macro_: &str) -> Option<String> {
    command_line_summary(macro_).1
}

/// The command a tool's tooltip names: what its button runs, so the tip
/// matches the Quick Access Toolbar's and what a user would type. A tool
/// without a command event, or one running an internal `_` command, keeps
/// its id.
fn tip_command(t: &ToolDef) -> &str {
    match &t.event {
        ModuleEvent::Command(cmd) if !cmd.starts_with('_') && !cmd.trim().is_empty() => cmd.trim(),
        _ => t.id,
    }
}

// ── Small item renderer ────────────────────────────────────────────────────

/// A small tool with its name beside the icon, `width` wide.
fn labeled_tool<'a>(
    t: &ToolDef,
    active_tool: &Option<String>,
    state: ToggleState<'_>,
    width: Length,
    size: ButtonSize,
) -> Element<'a, Message> {
    let active = is_active_tool(t.id, active_tool, &state);
    let event = t.event.clone();
    let tool_id = t.id.to_string();
    let label = crate::ui::popup::view_direction_popup::tool_label(t.id, t.label).into_owned();
    let tip_text = tool_tip_text(&label, tip_command(t));
    // One row: a label's line break becomes a space.
    let label = label.replace('\n', " ");
    let content = row![
        make_icon(t.icon, size.icon),
        super::keytips::label_anchor(
            || super::keytips::label_id(t.id),
            text(label)
                .size(LABEL_SIZE)
                .wrapping(advanced_text::Wrapping::None),
        ),
    ]
    .spacing(metrics::LABEL_GAP)
    .align_y(iced::Center);
    let btn = button(content)
        .on_press_maybe(
            tool_enabled(&tool_id)
                .then(|| Message::Ribbon(RibbonMsg::ToolClick { tool_id, event })),
        )
        .style(move |theme: &Theme, status| tool_btn_style(theme, active, status))
        .width(width)
        .height(size.height)
        .padding(Padding {
            top: 0.0,
            right: metrics::LABEL_PAD_RIGHT,
            bottom: 0.0,
            left: size.pad,
        });
    super::keytips::anchor(
        t.id,
        super::preview::tooltip(
            btn,
            tip_text,
            tip_command(t),
            TipPos::Right,
            crate::ui::style::ribbon_metrics::TIP_GAP,
        ),
    )
}

/// A small item of the Dimensions panel's bottom row: labeled tools take
/// only the width of their name there.
pub(super) fn render_row_item<'a>(
    item: &RibbonItem,
    active_tool: &Option<String>,
    open_dd: &Option<String>,
    last_cmd: &HashMap<&'static str, &'static str>,
    state: ToggleState<'_>,
) -> Element<'a, Message> {
    match item {
        RibbonItem::LabeledTool(t) => super::ribbon_menu::tool_target(
            super::ribbon_menu::tool_qat(t),
            labeled_tool(t, active_tool, state, Length::Shrink, SMALL),
        ),
        _ => render_small(item, active_tool, open_dd, last_cmd, state),
    }
}

/// Render a 1-row small button (Tool or Dropdown). Right-clicked, it offers
/// to go on the Quick Access Toolbar.
pub(super) fn render_small<'a>(
    item: &RibbonItem,
    active_tool: &Option<String>,
    open_dd: &Option<String>,
    last_cmd: &HashMap<&'static str, &'static str>,
    state: ToggleState<'_>,
) -> Element<'a, Message> {
    super::ribbon_menu::tool_target(
        super::ribbon_menu::item_qat(item),
        small_button(item, active_tool, open_dd, last_cmd, state),
    )
}

/// Render a medium button: its icon, with `show_label` its name beside it.
/// Anything but a medium item is drawn small.
pub(super) fn render_medium<'a>(
    item: &RibbonItem,
    active_tool: &Option<String>,
    open_dd: &Option<String>,
    last_cmd: &HashMap<&'static str, &'static str>,
    state: ToggleState<'_>,
) -> Element<'a, Message> {
    let button = match item {
        RibbonItem::MediumTool { tool, show_label } => {
            if *show_label {
                labeled_tool(tool, active_tool, state, Fill, MEDIUM)
            } else {
                small_tool(tool, active_tool, state, MEDIUM)
            }
        }
        RibbonItem::MediumDropdown {
            id,
            label,
            icon,
            items,
            default,
            show_label,
        } => {
            if *show_label {
                small_labeled_dropdown(
                    id,
                    label,
                    icon,
                    items,
                    default,
                    active_tool,
                    open_dd,
                    last_cmd,
                    Fill,
                    MEDIUM,
                )
            } else {
                small_dropdown(
                    id,
                    icon,
                    items,
                    default,
                    active_tool,
                    open_dd,
                    last_cmd,
                    MEDIUM,
                )
            }
        }
        _ => return render_small(item, active_tool, open_dd, last_cmd, state),
    };
    super::ribbon_menu::tool_target(super::ribbon_menu::item_qat(item), button)
}

/// `item` as a narrow panel draws it: a small button with a name as its icon
/// only; the tip still names it.
pub(super) fn without_name(item: &RibbonItem) -> RibbonItem {
    match item {
        RibbonItem::LabeledTool(tool) => RibbonItem::Tool(tool.clone()),
        RibbonItem::LabeledDropdown {
            id,
            icon,
            items,
            default,
            ..
        } => RibbonItem::Dropdown {
            id,
            icon: *icon,
            items: items.clone(),
            default,
        },
        item => item.clone(),
    }
}

/// A small item at its natural width: a button with a name as wide as its
/// name, an icon button one cell wide. The user's own panels lay their rows
/// out with it.
pub(super) fn render_natural_item<'a>(
    item: &RibbonItem,
    active_tool: &Option<String>,
    open_dd: &Option<String>,
    last_cmd: &HashMap<&'static str, &'static str>,
    state: ToggleState<'_>,
) -> Element<'a, Message> {
    let element = super::ribbon_menu::tool_target(
        super::ribbon_menu::item_qat(item),
        small_button_sized(item, active_tool, open_dd, last_cmd, state, Length::Shrink),
    );
    match item {
        RibbonItem::Tool(_) | RibbonItem::LargeTool(_) | RibbonItem::MediumTool { .. } => {
            container(element).width(Length::Fixed(SMALL_W)).into()
        }
        RibbonItem::Dropdown { .. }
        | RibbonItem::LargeDropdown { .. }
        | RibbonItem::MediumDropdown { .. } => container(element)
            .width(Length::Fixed(SMALL_W + ARROW_W))
            .into(),
        _ => element,
    }
}

fn small_button<'a>(
    item: &RibbonItem,
    active_tool: &Option<String>,
    open_dd: &Option<String>,
    last_cmd: &HashMap<&'static str, &'static str>,
    state: ToggleState<'_>,
) -> Element<'a, Message> {
    small_button_sized(item, active_tool, open_dd, last_cmd, state, Fill)
}

/// [`small_button`], a button with a name `labeled` wide.
fn small_button_sized<'a>(
    item: &RibbonItem,
    active_tool: &Option<String>,
    open_dd: &Option<String>,
    last_cmd: &HashMap<&'static str, &'static str>,
    state: ToggleState<'_>,
    labeled: Length,
) -> Element<'a, Message> {
    match item {
        // Large variants render small too, so the ribbon can shrink a panel of
        // large buttons to icon-only columns when the width is tight.
        RibbonItem::Tool(t)
        | RibbonItem::LargeTool(t)
        | RibbonItem::MediumTool { tool: t, .. } => small_tool(t, active_tool, state, SMALL),

        RibbonItem::LabeledTool(t) => labeled_tool(t, active_tool, state, labeled, SMALL),

        RibbonItem::Dropdown {
            id,
            icon,
            items,
            default,
            ..
        }
        | RibbonItem::LargeDropdown {
            id,
            icon,
            items,
            default,
            ..
        }
        | RibbonItem::MediumDropdown {
            id,
            icon,
            items,
            default,
            ..
        } => small_dropdown(
            id,
            icon,
            items,
            default,
            active_tool,
            open_dd,
            last_cmd,
            SMALL,
        ),

        RibbonItem::LabeledDropdown {
            id,
            label,
            icon,
            items,
            default,
        } => small_labeled_dropdown(
            id,
            label,
            icon,
            items,
            default,
            active_tool,
            open_dd,
            last_cmd,
            labeled,
            SMALL,
        ),

        _ => text("").into(),
    }
}

/// A small tool button: its icon, its command's tip.
fn small_tool<'a>(
    t: &ToolDef,
    active_tool: &Option<String>,
    state: ToggleState<'_>,
    size: ButtonSize,
) -> Element<'a, Message> {
    let active = is_active_tool(t.id, active_tool, &state);
    let event = t.event.clone();
    let tool_id = t.id.to_string();
    let tip_text = tool_tip_text(&crate::ui::popup::view_direction_popup::tool_label(t.id, t.label), tip_command(t));
    let enabled = tool_enabled(&tool_id);
    let btn = button(make_icon(t.icon, size.icon))
        .on_press_maybe(enabled.then(|| Message::Ribbon(RibbonMsg::ToolClick { tool_id, event })))
        .style(move |theme: &Theme, status| tool_btn_style(theme, active, status))
        .width(Fill)
        .height(size.height)
        .padding(size.pad);
    super::keytips::anchor(
        t.id,
        super::preview::tooltip(
            btn,
            tip_text,
            tip_command(t),
            TipPos::Right,
            crate::ui::style::ribbon_metrics::TIP_GAP,
        ),
    )
}

type ListItems = Vec<(&'static str, &'static str, IconKind)>;

/// A small split button: the last tool picked from its list (else the
/// first), and the arrow that opens the list.
#[allow(clippy::too_many_arguments)]
fn small_dropdown<'a>(
    id: &&'static str,
    icon: &IconKind,
    items: &ListItems,
    default: &&'static str,
    active_tool: &Option<String>,
    open_dd: &Option<String>,
    last_cmd: &HashMap<&'static str, &'static str>,
    size: ButtonSize,
) -> Element<'a, Message> {
    let active = active_tool.as_deref() == Some(*id)
        || items
            .iter()
            .any(|(cmd, _, _)| active_tool.as_deref() == Some(*cmd));
    let dd_open = open_dd.as_deref() == Some(*id);
    let last = last_cmd.get(id).copied().unwrap_or(*default);
    // No default: the face opens the list and keeps its own icon.
    let follows = !default.is_empty();
    let cur_icon = items
        .iter()
        .find(|(c, _, _)| follows && *c == last)
        .map(|(_, _, ik)| *ik)
        .or_else(|| {
            items
                .first()
                .filter(|_| follows)
                .map(|(_, _, ik)| *ik)
        })
        .map_or(*icon, |item| drawn_or(item, *icon));

    let cur_label = items
        .iter()
        .find(|(c, _, _)| *c == last)
        .map(|(_, lbl, _)| *lbl)
        .or_else(|| items.first().map(|(_, lbl, _)| *lbl))
        .unwrap_or(*id);
    let tip_text = tool_tip_text(&t!(cur_label), last);

    let icon_btn = button(make_icon(cur_icon, size.icon))
        .on_press(if follows {
            Message::Ribbon(RibbonMsg::ToolClick {
                tool_id: last.to_string(),
                event: ModuleEvent::Command(last.to_string()),
            })
        } else {
            Message::Panels(PanelsMsg::ToggleRibbonDropdown(id.to_string()))
        })
        .style(move |theme: &Theme, status| split_part_style(theme, active, status))
        .width(Fill)
        .height(size.height)
        .padding(size.pad);

    let arr_tip = format!("{} {}", t!(cur_label), t!("options"));
    let arr_btn = button(
        container(icons::dropdown_arrow())
            .width(Fill)
            .height(Fill)
            .align_x(iced::Center)
            .align_y(iced::Center),
    )
    .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
        id.to_string(),
    )))
    .style(move |theme: &Theme, status| split_part_style(theme, dd_open, status))
    .width(Length::Fixed(ARROW_W))
    .height(size.height)
    .padding(0);

    let icon_with_tip = super::preview::tooltip(
        icon_btn,
        tip_text,
        last,
        TipPos::Right,
        crate::ui::style::ribbon_metrics::TIP_GAP,
    );
    let arr_with_tip = crate::ui::kit::tooltip_gap(
        arr_btn,
        arr_tip,
        TipPos::Right,
        crate::ui::style::ribbon_metrics::TIP_GAP,
    );

    PosReport::new(
        id,
        split_outline(
            row![icon_with_tip, arr_with_tip]
                .spacing(0)
                .width(Fill)
                .height(size.height)
                .into(),
        ),
    )
    .into()
}

/// A small split button with its label, `labeled` wide.
#[allow(clippy::too_many_arguments)]
fn small_labeled_dropdown<'a>(
    id: &&'static str,
    label: &&'static str,
    icon: &IconKind,
    items: &ListItems,
    default: &&'static str,
    active_tool: &Option<String>,
    open_dd: &Option<String>,
    last_cmd: &HashMap<&'static str, &'static str>,
    labeled: Length,
    size: ButtonSize,
) -> Element<'a, Message> {
    let active = active_tool.as_deref() == Some(*id)
        || items
            .iter()
            .any(|(cmd, _, _)| active_tool.as_deref() == Some(*cmd));
    let dd_open = open_dd.as_deref() == Some(*id);
    let last = last_cmd.get(id).copied().unwrap_or(*default);
    // No default: the face opens the list and keeps its own icon.
    let follows = !default.is_empty();
    let cur_icon = items
        .iter()
        .find(|(c, _, _)| follows && *c == last)
        .map(|(_, _, item_icon)| *item_icon)
        .or_else(|| {
            items
                .first()
                .filter(|_| follows)
                .map(|(_, _, item_icon)| *item_icon)
        })
        .map_or(*icon, |item| drawn_or(item, *icon));
    let localized_label = if label.is_empty() {
        items
            .iter()
            .find(|(cmd, _, _)| *cmd == last)
            .map(|(_, item_label, _)| t!(*item_label).into_owned())
            .unwrap_or_default()
    } else {
        t!(*label).into_owned()
    };
    let face = row![
        make_icon(cur_icon, size.icon),
        super::keytips::label_anchor(
            || super::keytips::label_id(id),
            text(localized_label.replace('\n', " "))
                .size(LABEL_SIZE)
                .wrapping(advanced_text::Wrapping::None),
        ),
    ]
    .spacing(metrics::LABEL_GAP)
    .align_y(iced::Center);
    // A state that is only shown (not chosen) opens the list instead.
    let face_btn = button(face)
        .on_press(if !follows || is_disabled_item(last) {
            Message::Panels(PanelsMsg::ToggleRibbonDropdown(id.to_string()))
        } else {
            Message::Ribbon(RibbonMsg::ToolClick {
                tool_id: last.to_string(),
                event: ModuleEvent::Command(last.to_string()),
            })
        })
        .style(move |theme: &Theme, status| split_part_style(theme, active, status))
        .width(labeled)
        .height(size.height)
        .padding(Padding {
            top: 0.0,
            right: if labeled == Fill {
                0.0
            } else {
                metrics::LABEL_PAD_RIGHT
            },
            bottom: 0.0,
            left: size.pad,
        });
    let arrow = button(
        container(icons::dropdown_arrow())
            .width(Fill)
            .height(Fill)
            .align_x(iced::Center)
            .align_y(iced::Center),
    )
    .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
        id.to_string(),
    )))
    .style(move |theme: &Theme, status| split_part_style(theme, dd_open, status))
    .width(Length::Fixed(ARROW_W))
    .height(size.height)
    .padding(0);
    let face_tip = if follows {
        tool_tip_text(&localized_label, last)
    } else {
        localized_label.clone()
    };
    let arrow_tip = format!("{} {}", localized_label, t!("options"));
    let parts = row![
        super::preview::tooltip(
            face_btn,
            face_tip,
            if follows { last } else { "" },
            TipPos::Right,
            crate::ui::style::ribbon_metrics::TIP_GAP
        ),
        crate::ui::kit::tooltip_gap(
            arrow,
            arrow_tip,
            TipPos::Right,
            crate::ui::style::ribbon_metrics::TIP_GAP
        ),
    ]
    .spacing(0)
    .width(labeled)
    .height(size.height);
    PosReport::new(id, split_outline(parts.into())).into()
}

// ── Large item renderer ────────────────────────────────────────────────────

/// Shared render context threaded through the large-item render path. Bundling
/// the per-view state keeps new fields from rippling through every render
/// signature and call site (same idea as `ToggleState`).
#[derive(Clone, Copy)]
pub(super) struct RenderCtx<'a> {
    pub active_tool: &'a Option<String>,
    pub open_dd: &'a Option<String>,
    pub last_cmd: &'a HashMap<&'static str, &'static str>,
    pub state: ToggleState<'a>,
    pub layer_infos: &'a [LayerInfo],
    pub active_layer: &'a str,
    pub active_color: Option<AcadColor>,
    pub active_linetype: &'a str,
    pub active_lineweight: Option<LineWeight>,
    pub style_ctx: &'a StyleContext<'a>,
    /// When compact, the Properties panel's Match button shrinks to a small icon
    /// and small tools show without their names.
    pub compact: bool,
}

/// A large dropdown button: the current icon on top, its ▾ directly beneath the
/// icon, then the label at the bottom. Shared by `LargeDropdown` / `Dropdown` in
/// the full ribbon and by a collapsed panel whose representative is a dropdown.
/// `explicit_label` overrides the derived (current-item) label when given.
pub(super) fn render_large_dropdown<'a>(
    id: &'static str,
    icon: IconKind,
    explicit_label: Option<&'a str>,
    items: &[(&'static str, &'static str, IconKind)],
    default: &'static str,
    ctx: &RenderCtx<'_>,
) -> Element<'a, Message> {
    let active_tool = ctx.active_tool;
    let open_dd = ctx.open_dd;
    let last_cmd = ctx.last_cmd;
    let active = active_tool.as_deref() == Some(id)
        || items
            .iter()
            .any(|(cmd, _, _)| active_tool.as_deref() == Some(*cmd));
    let dd_open = open_dd.as_deref() == Some(id);
    let last = last_cmd.get(id).copied().unwrap_or(default);
    let cur_icon = items
        .iter()
        .find(|(c, _, _)| *c == last)
        .map(|(_, _, ik)| *ik)
        .or_else(|| items.first().map(|(_, _, ik)| *ik))
        .map_or(icon, |item| drawn_or(item, icon));
    let cur_label = items
        .iter()
        .find(|(c, _, _)| *c == last)
        .map(|(_, lbl, _)| *lbl)
        .or_else(|| items.first().map(|(_, lbl, _)| *lbl))
        .unwrap_or(id);
    // FOLLOW_CHOSEN: the chosen item's icon and name.
    let explicit_label =
        explicit_label.filter(|label| *label != ocs_plugin_api::ribbon::FOLLOW_CHOSEN);
    // An empty label: the face keeps its own icon and names the chosen item.
    let names_item = explicit_label == Some("");
    // No default: the face opens the list and keeps its own icon.
    let follows = !default.is_empty();
    let cur_icon = if names_item || !follows {
        icon
    } else {
        cur_icon
    };
    let explicit_label = explicit_label.filter(|label| !label.is_empty());
    let label = t!(explicit_label.unwrap_or(cur_label)).into_owned();
    let tip_text = tool_tip_text(&t!(cur_label), last);
    let arr_tip = format!("{} {}", label, t!("options"));

    // The icon runs the current item; the label with its arrow opens the
    // list. A one-line label has the arrow under it, a two-line one at the
    // end of its second line.
    let top_btn = button(
        container(make_icon(cur_icon, LARGE_ICON))
            .width(Fill)
            .height(Fill)
            .align_x(iced::Center)
            .align_y(iced::Bottom),
    )
    .on_press(if follows {
        Message::Ribbon(RibbonMsg::ToolClick {
            tool_id: last.to_string(),
            event: ModuleEvent::Command(last.to_string()),
        })
    } else {
        Message::Panels(PanelsMsg::ToggleRibbonDropdown(id.to_string()))
    })
    .style(move |theme: &Theme, status| split_part_style(theme, active, status))
    .width(Fill)
    // The face lights to a pixel above the arrow part.
    .height(Length::Fixed(metrics::LARGE_FACE_H - 1.0))
    .padding(Padding {
        top: metrics::LARGE_PAD_TOP,
        right: 4.0,
        bottom: 0.0,
        left: 4.0,
    });

    let lines = arrow_label(&label);
    let arr_btn = button(super::keytips::label_anchor(
        || super::keytips::label_id(id),
        lines,
    ))
    .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
        id.to_string(),
    )))
    .style(move |theme: &Theme, status| split_part_style(theme, dd_open, status))
    .width(Fill)
    .height(Fill)
    // The label lines up with a large button's: 2 px under the icon.
    .padding(Padding {
        top: 1.0,
        right: 2.0,
        bottom: 0.0,
        left: 2.0,
    });

    let top_with_tip = super::preview::tooltip(
        top_btn,
        tip_text,
        last,
        TipPos::Right,
        crate::ui::style::ribbon_metrics::TIP_GAP,
    );
    let arr_with_tip = crate::ui::kit::tooltip_gap(
        arr_btn,
        arr_tip,
        TipPos::Right,
        crate::ui::style::ribbon_metrics::TIP_GAP,
    );

    // The arrow part starts at `LARGE_FACE_H` and runs to the bottom.
    let content = column![top_with_tip, arr_with_tip]
        .spacing(1)
        .width(Fill)
        .height(Length::Fixed(LARGE_H));

    PosReport::new(
        id,
        automatic_split_button(label, split_outline(content.into())),
    )
    .into()
}

/// A large button's label with the arrow of its list: under a one-line
/// label, at the end of a two-line one's second line.
fn arrow_label<'a>(label: &str) -> Element<'a, Message> {
    let arrow = icons::dropdown_arrow();
    let (first, second) = split_label(label);
    match second {
        Some(second) => column![
            large_label(first.to_string()),
            row![
                text(second.to_string())
                    .size(LARGE_LABEL_SIZE)
                    .line_height(Pixels(LARGE_LABEL_LINE)),
                arrow,
            ]
            .spacing(2)
            .align_y(iced::Center),
        ]
        .align_x(iced::Center)
        .width(Fill)
        .into(),
        // The arrow sits a fixed distance above the bottom, just under the
        // label.
        None => column![
            large_label(first.to_string()).wrapping(advanced_text::Wrapping::None),
            iced::widget::Space::new().height(Fill),
            arrow,
            iced::widget::Space::new().height(metrics::LARGE_ARROW_BOTTOM),
        ]
        .align_x(iced::Center)
        .width(Fill)
        .height(Fill)
        .into(),
    }
}

/// A large button that opens a list and runs nothing itself: its picture,
/// and its name with an arrow. Lit while its list is `open`.
pub(super) fn render_large_menu<'a>(
    label: &str,
    icon: IconKind,
    open: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let face = button(
        column![
            container(make_icon(icon, LARGE_ICON))
                .width(Fill)
                .height(LARGE_ICON)
                .align_x(iced::Center),
            arrow_label(label),
        ]
        .spacing(2)
        .width(Fill),
    )
    .on_press(on_press)
    .style(move |theme: &Theme, status| tool_btn_style(theme, open, status))
    .width(Fill)
    .height(Length::Fixed(LARGE_H))
    .padding(Padding {
        top: metrics::LARGE_PAD_TOP,
        right: 2.0,
        bottom: 0.0,
        left: 2.0,
    });
    crate::ui::kit::tooltip_gap(
        automatic_split_button(label.to_string(), face.into()),
        label.to_string(),
        TipPos::Right,
        crate::ui::style::ribbon_metrics::TIP_GAP,
    )
}

/// A row of small tool buttons beneath a combo dropdown. Shared by the
/// Layers, Properties and style-combo panels so their icon rows render
/// identically.
/// A 1 px line between two groups of tool columns, as tall as two rows.
fn group_line<'a>() -> Element<'a, Message> {
    container(
        container(
            iced::widget::Space::new()
                .width(icons::hairline())
                .height(Fill),
        )
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::border(theme))),
            ..Default::default()
        }),
    )
    .height(ROW_H * 2.0 + ROW_GAP)
    .padding([2.0, 1.0])
    .into()
}

fn tool_row<'a>(tools: &[ToolDef], active_tool: &Option<String>) -> Element<'a, Message> {
    let btns: Vec<Element<Message>> = tools
        .iter()
        .map(|t| {
            let is_active = active_tool.as_deref() == Some(t.id)
                || super::text_editor::lit(t.id)
                || super::hatch_tab::lit(t.id)
                || super::image_tab::lit(t.id)
                || super::layout_tab::lit(t.id);
            let tip = crate::ui::popup::view_direction_popup::tool_label(t.id, t.label);
            let event = t.event.clone();
            let icon_el: Element<Message> = make_icon(t.icon, SMALL_ICON);
            let msg = module_event_to_message(event);
            let usable = !super::text_editor::unavailable(t.id);
            let btn = crate::ui::kit::tooltip_gap(
                button(icon_el)
                    .on_press_maybe(usable.then_some(msg))
                    .style(move |theme: &Theme, status| tool_btn_style(theme, is_active, status))
                    .width(SMALL_W)
                    .height(ROW_H)
                    .padding(SMALL_PAD),
                tip.to_string(),
                TipPos::Right,
                crate::ui::style::kit_metrics::TOOL_GAP,
            );
            super::ribbon_menu::tool_target(
                super::ribbon_menu::tool_qat(t),
                super::keytips::anchor(t.id, btn),
            )
        })
        .collect();
    row(btns).spacing(2).align_y(iced::Center).into()
}

/// Fixed-height wrapper for a combo-style panel: dropdown on top, icon rows
/// below, all pinned to the panel's top edge so every panel's primary
/// dropdown shares one baseline.
fn combo_panel_col(width: f32, items: Vec<Element<'_, Message>>) -> Element<'_, Message> {
    container(column(items).spacing(COMBO_ROW_SPACING).align_x(iced::Left))
        .width(Length::Fixed(width))
        .height(Fill)
        .align_y(iced::Top)
        .padding(COMBO_PANEL_PAD)
        .into()
}

/// Render a full-height large button (LargeTool, LargeDropdown, LayerCombo, StyleCombo).
/// A button with a large picture and its name beside it, two rows high, at
/// the top of its panel: the large style with the text horizontal.
pub(super) fn render_large_horizontal<'a>(
    t: &ToolDef,
    ctx: &RenderCtx<'_>,
) -> Element<'a, Message> {
    let active = is_active_tool(t.id, ctx.active_tool, &ctx.state);
    let event = t.event.clone();
    let tool_id = t.id.to_string();
    let label = crate::ui::popup::view_direction_popup::tool_label(t.id, t.label).into_owned();
    let tip_text = tool_tip_text(&label, tip_command(t));
    let content = row![
        make_icon(t.icon, LARGE_ICON),
        super::keytips::label_anchor(
            || super::keytips::label_id(t.id),
            text(label.replace('\n', " "))
                .size(LABEL_SIZE)
                .wrapping(advanced_text::Wrapping::None),
        ),
    ]
    .spacing(metrics::LABEL_GAP)
    .align_y(iced::Center);
    let btn = button(content)
        .on_press_maybe(
            tool_enabled(&tool_id)
                .then(|| Message::Ribbon(RibbonMsg::ToolClick { tool_id, event })),
        )
        .style(move |theme: &Theme, status| tool_btn_style(theme, active, status))
        .height(metrics::WIDE_H)
        .padding(Padding {
            top: 0.0,
            right: metrics::LABEL_PAD_RIGHT,
            bottom: 0.0,
            left: SMALL_PAD,
        });
    super::ribbon_menu::tool_target(
        super::ribbon_menu::tool_qat(t),
        super::keytips::anchor(
            t.id,
            crate::ui::kit::tooltip_gap(
                btn,
                tip_text,
                TipPos::Right,
                crate::ui::style::ribbon_metrics::TIP_GAP,
            ),
        ),
    )
}

pub(super) fn render_large<'a>(item: &RibbonItem, ctx: &RenderCtx<'_>) -> Element<'a, Message> {
    render_large_with(item, ctx, Vec::new())
}

/// [`render_large`], with `below` (small labeled tools) as the bottom row of
/// the Dimensions style/layer lists.
pub(super) fn render_large_with<'a>(
    item: &RibbonItem,
    ctx: &RenderCtx<'_>,
    below: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    // A single button offers to go on the Quick Access Toolbar; a group's
    // own buttons do so each.
    super::ribbon_menu::tool_target(
        super::ribbon_menu::item_qat(item),
        large_item(item, ctx, below),
    )
}

fn large_item<'a>(
    item: &RibbonItem,
    ctx: &RenderCtx<'_>,
    below: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let active_tool = ctx.active_tool;
    let open_dd = ctx.open_dd;
    let last_cmd = ctx.last_cmd;
    let state = ctx.state;
    let layer_infos = ctx.layer_infos;
    let active_layer = ctx.active_layer;
    let active_color = ctx.active_color;
    let active_linetype = ctx.active_linetype;
    let active_lineweight = ctx.active_lineweight;
    let style_ctx = ctx.style_ctx;
    let compact = ctx.compact;
    match item {
        // A plain Tool renders large too, so a collapsed panel can show its
        // representative tool as a big icon.
        RibbonItem::LargeTool(t)
        | RibbonItem::Tool(t)
        | RibbonItem::LabeledTool(t)
        | RibbonItem::MediumTool { tool: t, .. } => {
            let active = is_active_tool(t.id, active_tool, &state);
            let event = t.event.clone();
            let tool_id = t.id.to_string();
            let label = crate::ui::popup::view_direction_popup::tool_label(t.id, t.label).into_owned();
            let tip_text = tool_tip_text(&label, tip_command(t));
            let btn = button(
                column![
                    container(make_icon(t.icon, LARGE_ICON))
                        .width(Fill)
                        .height(LARGE_ICON)
                        .align_x(iced::Center),
                    super::keytips::label_anchor(
                        || super::keytips::label_id(t.id),
                        large_label(label.clone()).wrapping(advanced_text::Wrapping::Word),
                    ),
                ]
                .align_x(iced::Center)
                .spacing(2)
                .width(Fill),
            )
            .on_press_maybe(
                tool_enabled(&tool_id)
                    .then(|| Message::Ribbon(RibbonMsg::ToolClick { tool_id, event })),
            )
            .style(move |theme: &Theme, status| tool_btn_style(theme, active, status))
            .width(Fill)
            .height(Length::Fixed(LARGE_H))
            .padding(Padding {
                top: metrics::LARGE_PAD_TOP,
                right: 4.0,
                bottom: 0.0,
                left: 4.0,
            });
            super::keytips::anchor(
                t.id,
                super::preview::tooltip(
                    automatic_large_button(label, btn.into()),
                    tip_text,
                    tip_command(t),
                    TipPos::Right,
                    crate::ui::style::ribbon_metrics::TIP_GAP,
                ),
            )
        }

        RibbonItem::LargeDropdown {
            id,
            label,
            icon,
            items,
            default,
        } => render_large_dropdown(id, *icon, Some(*label), items, default, ctx),

        RibbonItem::LabeledDropdown {
            id,
            label,
            icon,
            items,
            default,
        }
        | RibbonItem::MediumDropdown {
            id,
            label,
            icon,
            items,
            default,
            ..
        } => render_large_dropdown(id, *icon, Some(*label), items, default, ctx),

        RibbonItem::ToolGrid { columns } => columns
            .iter()
            .fold(
                row![].spacing(2).height(Fill).align_y(iced::Top),
                |row, tools| {
                    let column = tools.iter().fold(
                        column![].spacing(ROW_GAP).width(Length::Fixed(SMALL_W)),
                        |column, tool| {
                            column.push(render_small(
                                &RibbonItem::Tool(tool.clone()),
                                active_tool,
                                open_dd,
                                last_cmd,
                                state,
                            ))
                        },
                    );
                    row.push(column)
                },
            )
            .into(),

        // A plain Dropdown renders large too (used by a collapsed panel whose
        // representative tool is a dropdown).
        RibbonItem::Dropdown {
            id,
            icon,
            items,
            default,
        } => render_large_dropdown(id, *icon, None, items, default, ctx),

        RibbonItem::LayerComboGroup { row2, row3 } => {
            const TOOL_BUTTON_W: f32 = 26.0;
            const TOOL_SPACING: f32 = 2.0;
            const GROUP_PADDING: f32 = 8.0;
            let tool_count = row2.len().max(row3.len()) as f32;
            let tools_w = tool_count * TOOL_BUTTON_W
                + (tool_count - 1.0).max(0.0) * TOOL_SPACING
                + GROUP_PADDING;
            // Wide enough to read a typical layer name (about 25 characters)
            // in the closed combo.
            let combo_w = (LARGE_W * 2.5).max(tools_w).max(metrics::LAYER_LIST_W);

            let is_open = open_dd.as_deref() == Some(LAYER_COMBO_ID);
            let combo_btn = layer_combo_face(
                LAYER_COMBO_ID,
                layer_infos,
                active_layer,
                is_open,
                combo_w,
                true,
            );
            // Right-clicked, it offers to go on the Quick Access Toolbar.
            let combo_btn = super::qat::list_target(LAYER_COMBO_ID, combo_btn);

            // The tool columns in groups with a line between them:
            // visibility, isolate, current, and the rest.
            let mut groups: Vec<Element<'a, Message>> = Vec::new();
            let mut start = 0;
            for end in super::user_panel::LAYER_GROUP_ENDS {
                let cut = |tools: &[ToolDef]| {
                    tools[start.min(tools.len())..end.min(tools.len())].to_vec()
                };
                let (top, bottom) = (cut(row2), cut(row3));
                if top.is_empty() && bottom.is_empty() {
                    break;
                }
                if !groups.is_empty() {
                    groups.push(group_line());
                }
                groups.push(
                    column![tool_row(&top, active_tool), tool_row(&bottom, active_tool)]
                        .spacing(ROW_GAP)
                        .into(),
                );
                start = end;
            }

            combo_panel_col(
                combo_w,
                vec![
                    container(combo_btn).width(Fill).into(),
                    row(groups).spacing(2).into(),
                ],
            )
        }

        RibbonItem::PropertiesGroup { match_prop } => {
            // The Match Properties button is a large icon normally, but shrinks
            // to a small icon when the panel is compacted.
            let mp_el: Element<'a, Message> = if compact {
                render_small(
                    &RibbonItem::Tool(match_prop.clone()),
                    active_tool,
                    open_dd,
                    last_cmd,
                    state,
                )
            } else {
                render_large(
                    &RibbonItem::LargeTool(match_prop.clone()),
                    &RenderCtx {
                        compact: false,
                        ..*ctx
                    },
                )
            };

            const PROP_W: f32 = 130.0;
            /// Characters of a name that fit it.
            const PROP_CHARS: usize = 14;

            let prop_row = |label: String,
                            dd_id: &'static str,
                            swatch: Option<Color>|
             -> Element<'a, Message> {
                let is_open = open_dd.as_deref() == Some(dd_id);
                let swatch_el: Element<'a, Message> = if let Some(c) = swatch {
                    container(text(""))
                        .style(move |theme: &Theme| container::Style {
                            background: Some(Background::Color(c)),
                            border: Border {
                                color: chrome::border(theme),
                                width: crate::ui::icons::hairline(),
                                radius: 1.0.into(),
                            },
                            ..Default::default()
                        })
                        .width(12)
                        .height(12)
                        .into()
                } else {
                    iced::widget::Space::new().width(0).into()
                };
                // A name too long for the list is cut in the middle, and its
                // tooltip has all of it.
                let tip = (label.chars().count() > PROP_CHARS).then(|| label.clone());
                let combo = list_box(
                    vec![swatch_el],
                    super::keytips::label_anchor(
                        || super::keytips::label_id(dd_id),
                        list_label(label, false),
                    ),
                    is_open,
                    PROP_W,
                )
                .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
                    dd_id.to_string(),
                )));
                match tip {
                    Some(tip) => crate::ui::kit::tooltip(combo, tip, TipPos::Bottom),
                    None => combo.into(),
                }
            };

            // ByLayer shows the current layer's colour.
            let (color_name, color_swatch) =
                super::Ribbon::color_label(active_color, layer_infos, active_layer);
            let color_row = prop_row(color_name, PROP_COLOR_ID, color_swatch);
            let lt_row = prop_row(
                linetype_display_name(active_linetype),
                PROP_LINETYPE_ID,
                None,
            );
            let lw_row = prop_row(
                super::Ribbon::lineweight_label(active_lineweight),
                PROP_LW_ID,
                None,
            );

            // Each combo is led by a button with the icon of the property it
            // sets, which opens that property's command (COLOR, LINETYPE,
            // LWEIGHT): a small button and its list on one row.
            let labelled = |icon: &'static [u8],
                            command: &'static str,
                            dd_id: &'static str,
                            combo|
             -> Element<'a, Message> {
                let lead = button(icons::tool(icon, SMALL_ICON))
                    .on_press(Message::Ribbon(RibbonMsg::ToolClick {
                        tool_id: command.to_string(),
                        event: ModuleEvent::Command(command.to_string()),
                    }))
                    .style(move |theme: &Theme, status| tool_btn_style(theme, false, status))
                    .padding(SMALL_PAD);
                row![
                    crate::ui::kit::tooltip_gap(
                        lead,
                        tool_tip_text(&t!(command_title(command)), command),
                        TipPos::Right,
                        crate::ui::style::ribbon_metrics::TIP_GAP,
                    ),
                    super::qat::list_target(dd_id, PosReport::new(dd_id, combo)),
                ]
                .spacing(2)
                .align_y(iced::Center)
                .into()
            };

            // Top-pinned like every combo panel, so the Color dropdown shares
            // the same baseline as the Layers / style selectors.
            let combos = container(
                column![
                    labelled(PROP_COLOR_ICON, "COLOR", PROP_COLOR_ID, color_row),
                    labelled(PROP_LINETYPE_ICON, "LINETYPE", PROP_LINETYPE_ID, lt_row),
                    labelled(PROP_LW_ICON, "LWEIGHT", PROP_LW_ID, lw_row),
                ]
                .spacing(2)
                .align_x(iced::Left),
            )
            .height(Fill)
            .align_y(iced::Top)
            .padding(Padding {
                top: COMBO_PANEL_PAD.top,
                bottom: COMBO_PANEL_PAD.bottom,
                left: 0.0,
                right: COMBO_PANEL_PAD.right,
            });

            row![mp_el, combos]
                .spacing(metrics::GAP)
                .align_y(iced::Top)
                .height(Fill)
                .into()
        }

        RibbonItem::StyleComboGroup {
            style_key,
            combo_id,
            rows,
            ..
        } => {
            const STYLE_COMBO_W: f32 = LARGE_W * 2.3;
            let active: String = style_ctx.shown_for(*style_key).to_string();
            let is_open = open_dd.as_deref() == Some(*combo_id);

            // ── combo button ──
            let combo_btn = list_box(
                Vec::new(),
                super::keytips::label_anchor(
                    || super::keytips::label_id(combo_id),
                    list_label(active, false),
                ),
                is_open,
                Fill,
            )
            .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
                combo_id.to_string(),
            )));

            // The open style list renders as a floating overlay
            // (`Ribbon::style_combo_overlay`) so it isn't clipped by the fixed
            // ribbon-row height — matching the Draw-tab dropdowns. (#153)
            let items_panel: Element<Message> =
                iced::widget::Space::new().width(0).height(0).into();

            let mut col_items: Vec<Element<Message>> = vec![container(
                row![
                    super::qat::list_target(combo_id, PosReport::new(combo_id, combo_btn)),
                    items_panel
                ]
                .spacing(0),
            )
            .width(Fill)
            .into()];
            // Dimensions: the style list and the dimension layer list each
            // lead a row of small tools.
            if *style_key == StyleKey::DimStyle && rows.len() == 2 {
                let combo = col_items.pop().expect("the style combo");
                let side = |tools: &[ToolDef]| {
                    container(tool_row(tools, active_tool)).width(Length::Shrink)
                };
                col_items.push(
                    row![container(combo).width(Fill), side(&rows[0])]
                        .spacing(3)
                        .align_y(iced::Center)
                        .into(),
                );
                col_items.push(
                    row![
                        container(layer_combo(
                            DIM_LAYER_COMBO,
                            style_ctx.dim_layer,
                            style_ctx.dim_layer_color,
                            open_dd.as_deref() == Some(DIM_LAYER_COMBO),
                            format!("{}\n{} DIMLAYER", t!("Dimension Layer"), t!("Command:")),
                        ))
                        .width(Fill),
                        side(&rows[1])
                    ]
                    .spacing(3)
                    .align_y(iced::Center)
                    .into(),
                );
                // The bottom row is wider than the lists with their tools.
                let width = if below.is_empty() { 1.7 } else { 2.0 };
                if !below.is_empty() {
                    col_items.push(row(below).spacing(2).align_y(iced::Center).into());
                }
                return combo_panel_col(STYLE_COMBO_W * width, col_items);
            }
            // Leaders: the style list, the multileader layer list, then the
            // small tools.
            if *style_key == StyleKey::MLeaderStyle {
                col_items.push(
                    container(layer_combo(
                        MLEADER_LAYER_COMBO,
                        style_ctx.mleader_layer,
                        style_ctx.mleader_layer_color,
                        open_dd.as_deref() == Some(MLEADER_LAYER_COMBO),
                        format!(
                            "{}\n{} MLEADERLAYER",
                            t!("Multileader Layer"),
                            t!("Command:")
                        ),
                    ))
                    .width(Fill)
                    .into(),
                );
            }
            // Tables: each row leads with an icon-only update button, then
            // the tool named beside its icon.
            if *style_key == StyleKey::TableStyle {
                for row_tools in rows {
                    let items: Vec<Element<Message>> = row_tools
                        .iter()
                        .enumerate()
                        .map(|(k, t)| {
                            if k == 0 {
                                tool_row(std::slice::from_ref(t), active_tool)
                            } else {
                                labeled_tool(t, active_tool, state, Length::Shrink, SMALL)
                            }
                        })
                        .collect();
                    col_items.push(row(items).spacing(2).align_y(iced::Center).into());
                }
                return combo_panel_col(STYLE_COMBO_W, col_items);
            }
            for row_tools in rows {
                col_items.push(tool_row(row_tools, active_tool));
            }
            if *style_key == StyleKey::TextStyle {
                col_items.push(text_find_box(style_ctx.text_find));
                col_items.push(text_height_box(style_ctx.text_height));
            }

            // The Leaders lists are wider, so the layer list shows its name.
            let width = if *style_key == StyleKey::MLeaderStyle {
                STYLE_COMBO_W * 1.4
            } else {
                STYLE_COMBO_W
            };
            combo_panel_col(width, col_items)
        }
    }
}

/// Annotate > Dimensions: the dimension layer list's id.
pub const DIM_LAYER_COMBO: &str = "DIM_LAYER_COMBO";
/// Annotate > Leaders: the multileader layer list's id.
pub const MLEADER_LAYER_COMBO: &str = "MLEADER_LAYER_COMBO";
/// Annotate > Centerlines slide-out: the center layer list's id.
pub const CENTER_LAYER_COMBO: &str = "CENTER_LAYER_COMBO";
/// The layer new text goes on (TEXTLAYER).
pub const TEXT_LAYER_COMBO: &str = "TEXT_LAYER_COMBO";

/// A layer list of the Annotate panels (`id`): the layer new annotations of
/// its kind go on (DIMLAYER, MLEADERLAYER), with its colour; "Use Current"
/// when it is the current layer.
pub(super) fn layer_combo<'a>(
    id: &'static str,
    layer: &str,
    color: Option<iced::Color>,
    open: bool,
    tip: String,
) -> Element<'a, Message> {
    let swatch: Element<'a, Message> = match color {
        Some(color) => container(text(""))
            .width(10)
            .height(10)
            .style(move |_: &Theme| container::Style {
                background: Some(color.into()),
                border: Border {
                    color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.5),
                    width: crate::ui::icons::hairline(),
                    radius: 2.0.into(),
                },
                ..Default::default()
            })
            .into(),
        None => iced::widget::Space::new().width(10).height(10).into(),
    };
    let label = if layer.is_empty() {
        t!("Use Current").into_owned()
    } else {
        layer.to_string()
    };
    let combo = list_box(
        vec![
            make_icon(
                IconKind::Svg(include_bytes!(
                    "../../../../../assets/icons/underlay_layers.svg"
                )),
                12.0,
            ),
            swatch,
        ],
        crate::ui::kit::one_line_middle(text(label)).size(ui_text::UI),
        open,
        Fill,
    )
    .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
        id.to_string(),
    )));
    let combo = crate::ui::kit::tooltip(PosReport::new(id, combo), tip, TipPos::Bottom);
    super::keytips::anchor(id, super::qat::list_target(id, combo))
}

/// Annotate > Text find box id, and its text height box.
pub const TEXT_FIND_ID: &str = "ribbon_text_find";
pub const TEXT_HEIGHT_ID: &str = "ribbon_text_height";

/// Annotate > Text: text to find; Enter or the magnifier opens Find and
/// Replace with it.
pub(super) fn text_find_box<'a>(value: &str) -> Element<'a, Message> {
    let input = iced::widget::text_input(&t!("Find text"), value)
        .id(iced::widget::Id::new(TEXT_FIND_ID))
        .on_input(|v0| Message::Ribbon(RibbonMsg::TextFind(v0)))
        .on_submit(Message::Ribbon(RibbonMsg::TextFindSubmit))
        .size(ui_text::UI)
        .padding([3, 6])
        .width(Fill);
    let search = button(make_icon(
        IconKind::Svg(include_bytes!("../../../../../assets/icons/find.svg")),
        14.0,
    ))
    .on_press(Message::Ribbon(RibbonMsg::TextFindSubmit))
    .style(move |theme: &Theme, status| tool_btn_style(theme, false, status))
    .padding(3);
    let search = crate::ui::kit::tooltip(search, t!("Find text").into_owned(), TipPos::Bottom);
    row![input, search]
        .spacing(2)
        .align_y(iced::Center)
        .width(Fill)
        .into()
}

/// Annotate > Text: the text height new text takes (TEXTSIZE).
pub(super) fn text_height_box<'a>(value: &str) -> Element<'a, Message> {
    let input = iced::widget::text_input("", value)
        .id(iced::widget::Id::new(TEXT_HEIGHT_ID))
        .on_input(|v0| Message::Ribbon(RibbonMsg::TextHeight(v0)))
        .on_submit(Message::Ribbon(RibbonMsg::TextHeightSubmit))
        .size(ui_text::UI)
        .padding([3, 6])
        .width(Fill);
    // TEXTSIZE is a length: the box shows the check of the shared number field.
    let input = crate::ui::style::panel_look::number_checked(
        input,
        value,
        crate::entities::entry::LENGTH,
        iced::widget::text_input::default,
    );
    let input = crate::ui::kit::tooltip(
        input,
        format!("{}\n{} TEXTSIZE", t!("Text Height"), t!("Command:")),
        TipPos::Bottom,
    );
    super::keytips::anchor(super::keytips::TEXT_HEIGHT, input)
}

// ── Message helpers ────────────────────────────────────────────────────────

#[allow(dead_code)]
pub fn module_event_to_message(event: ModuleEvent) -> Message {
    match event {
        ModuleEvent::Command(cmd) => Message::Command(cmd),
        ModuleEvent::OpenFileDialog => Message::FileOpen(FileOpenMsg::OpenFile),
        ModuleEvent::ClearModels => Message::DocumentFile(DocumentFileMsg::ClearScene),
        ModuleEvent::SetVisualStyle(name) => {
            match crate::modules::view::visual_style::mode_for_keyword(&name) {
                Some(mode) => Message::RenderMenu(RenderMenuMsg::SetRenderMode(mode)),
                // Report through the command line rather than silently doing
                // nothing, so a plugin author sees the typo.
                None => Message::Command(format!("VISUALSTYLES {name}")),
            }
        }
        ModuleEvent::ToggleLayers => Message::Panels(PanelsMsg::ToggleLayers),
        // Needs the tool context + async picker — route through the normal
        // ribbon-click handler rather than a direct 1:1 message.
        e @ (ModuleEvent::PluginFileDialog { .. } | ModuleEvent::PluginFolderDialog { .. }) => {
            Message::Ribbon(RibbonMsg::ToolClick {
                tool_id: String::new(),
                event: e,
            })
        }
    }
}

// ── History control ────────────────────────────────────────────────────────

/// A Quick Access command button: the command's icon (its name when it has
/// none), running it as a ribbon button does. A command OCS does not have
/// yet (`runs` false) is greyed out and inert, as the menu bar shows it.
pub(super) fn quick_access_btn<'a>(
    face: super::qat::Face,
    cmd: String,
    runs: bool,
) -> Element<'a, Message> {
    let icon = super::qat::face_icon(&face, SMALL_ICON, runs);
    let text_face = matches!(face.icon, super::qat::FaceIcon::Text);
    let btn = button(
        container(icon)
            .width(if text_face { Length::Shrink } else { Fill })
            .height(Fill)
            .align_x(iced::Center)
            .align_y(iced::Center),
    )
    .on_press_maybe(runs.then(|| Message::MenuCommand(cmd.clone())))
    .style(move |theme: &Theme, status| top_hist_btn_style(theme, runs, false, status))
    .width(if text_face {
        Length::Shrink
    } else {
        Length::Fixed(TOP_HIST_W)
    })
    .height(TOP_BUTTON_H)
    .padding(if text_face {
        Padding::from([0.0, metrics::QAT_TEXT_PAD])
    } else {
        Padding::from([2.0, 0.0])
    });
    let anchor = super::keytips::quick_access_anchor(&cmd);
    super::keytips::anchor_with(
        move || anchor,
        crate::ui::kit::tooltip_gap(
            btn,
            super::qat::command_tip(&face.label, &cmd),
            TipPos::Bottom,
            crate::ui::style::ribbon_metrics::TIP_GAP,
        ),
    )
}

pub(super) fn render_history_control<'a>(
    label: &'static str,
    dropdown_id: &str,
    count: usize,
    open_dropdown: &Option<String>,
) -> Element<'a, Message> {
    let dd_open = open_dropdown.as_deref() == Some(dropdown_id);
    let is_undo = history_base(dropdown_id) == UNDO_HISTORY_ID;
    let active = count > 0;

    let main_btn = {
        let glyph = if is_undo {
            icons::chrome_undo(SMALL_ICON, active)
        } else {
            icons::chrome_redo(SMALL_ICON, active)
        };
        let btn = button(
            container(glyph)
                .width(Fill)
                .height(Fill)
                .align_x(iced::Center)
                .align_y(iced::Center),
        )
        .style(move |theme: &Theme, status| qat_split_part_style(theme, active, dd_open, status))
        .width(Length::Fixed(TOP_HIST_W))
        .height(TOP_BUTTON_H)
        .padding(0);
        let btn = if active {
            if is_undo {
                btn.on_press(Message::History(HistoryMsg::Undo))
            } else {
                btn.on_press(Message::History(HistoryMsg::Redo))
            }
        } else {
            btn
        };
        crate::ui::kit::tooltip_gap(
            btn,
            format!(
                "{}\n{}",
                t!(label),
                t!("%{count} steps available", count = count)
            ),
            TipPos::Right,
            crate::ui::style::ribbon_metrics::TIP_GAP,
        )
    };

    let arrow_btn = {
        let btn = button(
            // An inactive button's muted text colour fades the arrow.
            container(icons::dropdown_arrow())
                .width(Fill)
                .height(Fill)
                .align_x(iced::Center)
                .align_y(iced::Center),
        )
        .style(move |theme: &Theme, status| qat_split_part_style(theme, active, dd_open, status))
        .width(Length::Fixed(TOP_ARR_W))
        .height(TOP_BUTTON_H)
        .padding(0);
        let btn = if active {
            btn.on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
                dropdown_id.to_string(),
            )))
        } else {
            btn
        };
        crate::ui::kit::tooltip_gap(
            btn,
            format!("{}", t!("%{label} history", label = t!(label))),
            TipPos::Right,
            crate::ui::style::ribbon_metrics::TIP_GAP,
        )
    };

    // A split button: its hover outline goes round both parts, inside them,
    // so it takes no room.
    let parts: Element<'a, Message> = row![main_btn, arrow_btn].spacing(0).into();
    let parts = if active { split_outline(parts) } else { parts };
    PosReport::owned(dropdown_id.to_string(), parts).into()
}

/// The history list an id opens: `UNDO_HISTORY`, `REDO_HISTORY`, or a
/// toolbar's copy of one (`UNDO_HISTORY#<toolbar>`).
pub fn history_base(id: &str) -> &str {
    id.split_once('#').map_or(id, |(base, _)| base)
}

/// A part of a Quick Access split button: filled on hover, without the
/// outline, which is the split button's.
pub(super) fn qat_split_part_style(
    theme: &Theme,
    active: bool,
    open: bool,
    status: button::Status,
) -> button::Style {
    let mut style = top_hist_btn_style(theme, active, open, status);
    style.border.width = 0.0;
    style
}

/// A quick-access button on the tab row; `active` is false while it has
/// nothing to do (no undo step), `open` while its history list is.
pub(super) fn top_hist_btn_style(
    theme: &Theme,
    active: bool,
    open: bool,
    status: button::Status,
) -> button::Style {
    let hovered = active && matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: (open || hovered).then(|| Background::Color(chrome::hover(theme))),
        text_color: if active {
            chrome::text(theme)
        } else {
            chrome::muted(theme)
        },
        border: Border {
            radius: BUTTON_RADIUS.into(),
            color: if open || hovered {
                chrome::hover_border(theme)
            } else {
                Color::TRANSPARENT
            },
            width: crate::ui::icons::hairline(),
        },
        shadow: iced::Shadow::default(),
        snap: false,
        focus_ring: None,
    }
}

// Two label lines fit under the icon of a large button, checked when the
// crate compiles.
const _: () = assert!(3.0 + LARGE_ICON + 2.0 + LARGE_LABEL_LINES * LARGE_LABEL_LINE <= LARGE_H);

/// An item's icon on a dropdown's face, or the dropdown's own when the item
/// has no artwork (an empty glyph): the face never shows a blank (#5070).
fn drawn_or(item: IconKind, own: IconKind) -> IconKind {
    match item {
        IconKind::Glyph(glyph) if glyph.trim().is_empty() => own,
        item => item,
    }
}
