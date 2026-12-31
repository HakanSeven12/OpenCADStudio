//! Dockable Tool Palettes panel (`TOOLPALETTES` / `TP`, `TOOLPALETTESCLOSE`).
//!
//! Provides reusable block tools organized into palette tabs, integrated with
//! the shared docking system (`PanelId::ToolPalettes`) and backed by the
//! existing block capture/import, insertion, selection, persistence, and
//! undo/redo services.

use crate::modules::insert::insert_block::BlockInsertOptions;
use crate::ui::message::Message;
use crate::scene::clipboard::ClipboardDeps;
use crate::ui::dock::{self, Chrome, PanelId};
use crate::ui::kit;
use crate::ui::style::{chrome, kit_metrics as km};
use crate::ui::window::block_palette::{BlockPreview, preview_canvas};
use iced::widget::{Row, Space, button, checkbox, column, container, pick_list, row, text};
use iced::{Background, Element, Fill, Length, Theme};
use serde::{Deserialize, Serialize};
use std::rc::Rc;

/// A reusable block tool entry on a tool palette tab.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BlockTool {
    /// Canonical block definition name (`BlockRecord::name`).
    pub name: String,
    /// Display label shown on the tool row.
    pub label: String,
    /// Optional description shown in tooltip.
    pub description: String,
    /// Source drawing path if known (empty when created from an unsaved drawing).
    pub source: String,
    /// Whether the captured block definition is a dynamic block (`BlockGraph`).
    pub dynamic: bool,
    /// Whether the block definition is annotative.
    pub annotative: bool,
    /// Uniform scale factor applied when inserting this tool.
    pub scale: f64,
    /// Captured signed axis scales; absent for older saved tools.
    pub scale_xyz: Option<[f64; 3]>,
    /// Rotation angle in degrees applied when inserting this tool.
    pub rotation_deg: f64,
    /// Whether to explode the block reference upon insertion.
    pub explode: bool,
    /// The layer the tool draws on; empty for the current layer. The current
    /// layer is set back once the tool's command ends.
    pub layer: String,
    /// The command a tool made from a drawn object runs (`LINE`,
    /// `DIMLINEAR`, `HATCH`…); empty for a block tool.
    pub command: String,
    /// Self-contained snapshot of the block definition, nested blocks,
    /// dynamic `BlockGraph` (parameters/actions), and table dependencies so the
    /// tool can be inserted into any drawing tab and across sessions.
    pub captured: Option<ClipboardDeps>,
    /// Cached wireframe preview for the palette thumbnail.
    #[serde(skip)]
    pub preview: Rc<BlockPreview>,
}

impl Default for BlockTool {
    fn default() -> Self {
        Self {
            name: String::new(),
            label: String::new(),
            description: String::new(),
            source: String::new(),
            dynamic: false,
            annotative: false,
            scale: 1.0,
            scale_xyz: None,
            rotation_deg: 0.0,
            explode: false,
            layer: String::new(),
            command: String::new(),
            captured: None,
            preview: Rc::new(BlockPreview::default()),
        }
    }
}

impl PartialEq for BlockTool {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.label == other.label
            && self.description == other.description
            && self.source == other.source
            && self.dynamic == other.dynamic
            && self.annotative == other.annotative
            && self.scale == other.scale
            && self.scale_xyz == other.scale_xyz
            && self.rotation_deg == other.rotation_deg
            && self.explode == other.explode
            && self.layer == other.layer
            && self.command == other.command
            && self.captured == other.captured
    }
}

/// One named tab in the Tool Palettes panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolPaletteTab {
    pub name: String,
    pub tools: Vec<BlockTool>,
}

impl Default for ToolPaletteTab {
    fn default() -> Self {
        Self {
            name: crate::tr!("tool-palettes", "default-tab"),
            tools: Vec::new(),
        }
    }
}

/// Persisted Tool Palettes state stored in `UserSettings` / `AppConfig`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolPalettesData {
    pub palettes: Vec<ToolPaletteTab>,
    pub active_palette: usize,
    pub options: BlockInsertOptions,
}

impl Default for ToolPalettesData {
    fn default() -> Self {
        Self {
            palettes: vec![ToolPaletteTab::default()],
            active_palette: 0,
            options: BlockInsertOptions::default(),
        }
    }
}

/// Runtime state of the Tool Palettes dockable panel.
#[derive(Debug, Clone)]
pub struct ToolPalettesState {
    pub palettes: Vec<ToolPaletteTab>,
    pub active_palette: usize,
    pub search: String,
    pub selected_drawing_block: Option<String>,
    pub new_palette_name: String,
    pub options: BlockInsertOptions,
    /// Name of the block tool currently being placed interactively, if any.
    pub placing: Option<String>,
    /// The tool of the active palette whose properties show below the list.
    pub selected_tool: Option<usize>,
    /// The current layer a running tool replaced, set back when its
    /// command ends.
    pub layer_restore: Option<ToolLayerRestore>,
}

/// The current layer a tool with a layer of its own replaced while its
/// command runs.
#[derive(Debug, Clone)]
pub struct ToolLayerRestore {
    /// The drawing's tab id.
    pub tab: u64,
    /// The layer that was current before the tool.
    pub layer: String,
    /// The tool's layer: set back only while it is still the current one.
    pub tool_layer: String,
    /// Whether the tool's command has been seen running.
    pub started: bool,
    /// Messages handled since the tool started without its command running.
    pub idle: u8,
}

impl Default for ToolPalettesState {
    fn default() -> Self {
        let data = ToolPalettesData::default();
        Self {
            palettes: data.palettes,
            active_palette: data.active_palette,
            search: String::new(),
            selected_drawing_block: None,
            new_palette_name: String::new(),
            options: data.options,
            placing: None,
            selected_tool: None,
            layer_restore: None,
        }
    }
}

impl ToolPalettesState {
    pub fn ensure_non_empty(&mut self) {
        if self.palettes.is_empty() {
            self.palettes.push(ToolPaletteTab::default());
        }
        if self.active_palette >= self.palettes.len() {
            self.active_palette = self.palettes.len() - 1;
        }
    }

    pub fn active_tab(&self) -> &ToolPaletteTab {
        let idx = self
            .active_palette
            .min(self.palettes.len().saturating_sub(1));
        &self.palettes[idx]
    }

    pub fn active_tab_mut(&mut self) -> &mut ToolPaletteTab {
        self.ensure_non_empty();
        let idx = self.active_palette;
        &mut self.palettes[idx]
    }

    pub fn to_persisted(&self) -> ToolPalettesData {
        ToolPalettesData {
            palettes: self.palettes.clone(),
            active_palette: self.active_palette,
            options: self.options.clone(),
        }
    }

    pub fn apply_persisted(&mut self, data: ToolPalettesData) {
        self.palettes = data.palettes;
        self.active_palette = data.active_palette;
        self.options = data.options;
        self.ensure_non_empty();
    }
}

#[derive(Debug, Clone)]
pub enum ToolPalettesMsg {
    SelectPalette(usize),
    NewPalette,
    NewPaletteNameChanged(String),
    DeletePalette(usize),
    SearchChanged(String),
    SelectDrawingBlock(String),
    AddDrawingBlock(String),
    AddFromSelection,
    InsertTool(usize),
    DropTool(usize, glam::DVec3),
    RemoveTool(usize),
    MoveToolUp(usize),
    MoveToolDown(usize),
    TogglePromptInsertionPoint(bool),
    ToggleExplode(bool),
    /// Set the layer of tool `idx`; empty for the current layer.
    SetToolLayer(usize, String),
}

fn tm(msg: ToolPalettesMsg) -> Message {
    Message::ToolPalettes(msg)
}

/// User-defined block names in `document` eligible for adding to a tool palette.
pub fn user_block_names(doc: &document::Document) -> Vec<String> {
    let mut names: Vec<String> = doc
        .block_records
        .iter()
        .filter(|br| {
            !br.name.starts_with('*')
                && !br.is_anonymous()
                && !br.flags.is_xref
                && !br.name.contains('|')
                && !br.name.eq_ignore_ascii_case("*Model_Space")
                && !br.name.eq_ignore_ascii_case("*Paper_Space")
        })
        .map(|br| br.name.clone())
        .collect();
    names.sort_by_key(|a| a.to_ascii_lowercase());
    names
}

/// Size of a tool's preview thumbnail.
const THUMB_W: f32 = 44.0;
const THUMB_H: f32 = 36.0;

/// Render the dockable Tool Palettes panel.
pub fn view<'a>(
    state: &'a ToolPalettesState,
    doc: &'a document::Document,
    selected: &'a rustc_hash::FxHashSet<document::Handle>,
    width: f32,
    chrome: Chrome,
) -> Element<'a, Message> {
    let has_selection = !selected.is_empty();

    let available_blocks = user_block_names(doc);

    // Top controls: filter + add from selection + add from current drawing
    let search_bar = kit::search_field(
        &crate::tr!("tool-palettes", "search-placeholder"),
        &state.search,
        |s| tm(ToolPalettesMsg::SearchChanged(s)),
    );

    let add_selected_btn = kit::tooltip(
        container(kit::text_button(
            crate::tr!("tool-palettes", "add-selected"),
            has_selection.then_some(tm(ToolPalettesMsg::AddFromSelection)),
            false,
        ))
        .id("tool-palettes-add-selected"),
        crate::tr!("tool-palettes", "add-selected-objects-hint"),
        kit::TipPosition::Bottom,
    );

    let add_drawing_row = add_drawing_row(state, available_blocks);

    // Palette tab management bar (new palette input + button)
    let new_tab_row = new_tab_row(state);

    // Tool list for the active palette
    let pattern = state.search.trim();
    let filter = format!("*{pattern}*");
    let active_tab = state.active_tab();
    let mut tool_rows: Vec<Element<'a, Message>> = Vec::new();
    let total_tools = active_tab.tools.len();

    for (idx, tool) in active_tab.tools.iter().enumerate() {
        if !pattern.is_empty()
            && !crate::io::xref_model::wildcard_match(&tool.label, &filter)
            && !crate::io::xref_model::wildcard_match(&tool.name, &filter)
        {
            continue;
        }
        let row_el = tool_row(state, idx, tool, total_tools);

        tool_rows.push(row_el);
    }

    let tools_list: Element<'a, Message> = if tool_rows.is_empty() {
        kit::empty_state(crate::tr!("tool-palettes", "no-tools"))
    } else {
        kit::scroll_area(column(tool_rows).spacing(km::line()))
    };

    // Vertical palette tabs along the right side, like the palette strip.
    let side_tabs = column(state.palettes.iter().enumerate().map(|(idx, tab)| {
        container(kit::side_tab(
            &tab.name,
            idx == state.active_palette,
            tm(ToolPalettesMsg::SelectPalette(idx)),
        ))
        .id(format!("tool-palette-tab-{idx}"))
        .into()
    }))
    .spacing(km::line())
    .push(Space::new().height(Fill));

    // Placement options footer
    let option = |label: String, on: bool, message: fn(bool) -> ToolPalettesMsg| {
        kit::row_view(
            kit::name_text(label),
            container(
                checkbox(on)
                    .on_toggle(move |v| tm(message(v)))
                    .size(km::CHECK),
            )
            .padding(iced::Padding::ZERO.left(km::CELL_PAD_X))
            .into(),
            false,
            None,
        )
    };
    let tool_section = layer_section(state, doc);
    let options_footer = container(column![
        tool_section,
        kit::section_bar(crate::t!("Options").into_owned(), Vec::new()),
        option(
            crate::t!("Insertion point").into_owned(),
            state.options.insertion_point,
            ToolPalettesMsg::TogglePromptInsertionPoint,
        ),
        option(
            crate::t!("Explode").into_owned(),
            state.options.explode,
            ToolPalettesMsg::ToggleExplode,
        ),
    ])
    .padding(iced::Padding {
        bottom: km::TOOL_GAP,
        left: km::GRID_INSET_L,
        right: km::GRID_INSET_R,
        ..iced::Padding::ZERO
    });

    let body = column![
        kit::band(search_bar),
        kit::band(add_selected_btn),
        kit::band(add_drawing_row),
        kit::band(new_tab_row),
        Space::new().height(km::TOOL_GAP),
        row![container(tools_list).width(Fill), side_tabs].height(Fill),
        options_footer,
    ]
    .height(Fill);

    kit::palette(
        dock::title_bar(
            PanelId::ToolPalettes,
            crate::tr!("tool-palettes", "title"),
            chrome,
        ),
        body,
        width,
    )
}

/// The drawing's blocks and the button that adds the chosen one; an empty line
/// in a drawing without blocks.
fn add_drawing_row<'a>(
    state: &'a ToolPalettesState,
    available_blocks: Vec<String>,
) -> Element<'a, Message> {
    let chosen_block = state
        .selected_drawing_block
        .as_ref()
        .filter(|name| available_blocks.iter().any(|b| b == *name))
        .cloned()
        .or_else(|| available_blocks.first().cloned());
    if available_blocks.is_empty() {
        Space::new().height(0).into()
    } else {
        let picker = pick_list(chosen_block.clone(), available_blocks, |name: &String| {
            name.clone()
        })
        .on_select(|name| tm(ToolPalettesMsg::SelectDrawingBlock(name)))
        .text_size(crate::ui::style::text::UI)
        .padding(kit::BOX_PAD)
        .style(kit::pick_list_style)
        .menu_style(kit::pick_menu_style)
        .width(Fill);

        let add_btn = kit::tool_button(
            kit::tool_icon(crate::ui::icons::PLUS),
            crate::t!("Add").into_owned(),
            chosen_block.map(|n| tm(ToolPalettesMsg::AddDrawingBlock(n))),
            false,
        );

        row![
            picker,
            container(add_btn).id("tool-palettes-add-drawing-block")
        ]
        .spacing(km::TOOL_GAP)
        .align_y(iced::Center)
        .into()
    }
}

/// The palettes themselves: a new one by name, and the current one deleted.
fn new_tab_row<'a>(state: &'a ToolPalettesState) -> Row<'a, Message> {
    row![
        kit::search_field(
            &crate::tr!("tool-palettes", "new-palette"),
            &state.new_palette_name,
            |s| tm(ToolPalettesMsg::NewPaletteNameChanged(s)),
        )
        .on_submit(tm(ToolPalettesMsg::NewPalette)),
        kit::tool_button(
            kit::tool_icon(crate::ui::icons::PLUS),
            crate::tr!("tool-palettes", "new-palette"),
            Some(tm(ToolPalettesMsg::NewPalette)),
            false,
        ),
        kit::tool_button(
            kit::tool_icon(crate::ui::icons::MINUS),
            crate::t!("Delete").into_owned(),
            (state.palettes.len() > 1)
                .then_some(tm(ToolPalettesMsg::DeletePalette(state.active_palette))),
            false,
        ),
    ]
    .spacing(km::TOOL_GAP)
    .align_y(iced::Center)
}

/// A tool of the palette: its picture and name insert it, the buttons beside
/// them move it up or down or take it away.
fn tool_row<'a>(
    state: &'a ToolPalettesState,
    idx: usize,
    tool: &'a BlockTool,
    total_tools: usize,
) -> Element<'a, Message> {
    let is_placing = state.placing.as_deref() == Some(tool.name.as_str());
    let wires = tool.preview.wires().unwrap_or_default();
    let thumb: Element<'a, Message> = container(preview_canvas(wires, THUMB_H))
        .width(Length::Fixed(THUMB_W))
        .height(Length::Fixed(THUMB_H))
        .into();

    let mut badges = Vec::new();
    if tool.dynamic {
        badges.push(crate::tr!("tool-palettes", "dynamic-badge"));
    }
    if tool.annotative {
        badges.push(crate::tr!("tool-palettes", "annotative-badge"));
    }
    if !tool.layer.is_empty() {
        badges.push(tool.layer.clone());
    }
    let kind = if tool.command.is_empty() { &tool.name } else { &tool.command };
    let subtitle = if badges.is_empty() {
        kind.clone()
    } else {
        format!("{kind} ({})", badges.join(", "))
    };

    let main_btn = button(
        row![
            thumb,
            column![
                kit::value_text(tool.label.clone(), false),
                text(subtitle)
                    .size(crate::ui::style::text::UI_SMALL)
                    .line_height(crate::ui::style::text::line())
                    .style(|theme: &Theme| text::Style {
                        color: Some(chrome::muted(theme)),
                    }),
            ]
            .width(Fill),
        ]
        .spacing(km::TOOL_GAP)
        .align_y(iced::Center),
    )
    .on_press(tm(ToolPalettesMsg::InsertTool(idx)))
    .padding(km::TOOL_GAP)
    .width(Fill)
    .style(move |theme: &Theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: if is_placing {
                Some(Background::Color(chrome::row_selected(theme)))
            } else if hovered {
                Some(Background::Color(chrome::hover(theme)))
            } else {
                None
            },
            text_color: chrome::text(theme),
            ..Default::default()
        }
    });

    let small = |label: &'static str, message: Option<Message>| {
        button(container(text(label).size(crate::ui::style::text::UI)).center(Fill))
            .on_press_maybe(message)
            // Tab stops on the tool itself, not on the buttons beside it.
            .focusable(false)
            .width(km::BAR_BUTTON)
            .height(km::BAR_BUTTON)
            .padding(0)
            .style(kit::flat_button_style(false))
    };
    let up_btn = small(
        "↑",
        (idx > 0).then_some(tm(ToolPalettesMsg::MoveToolUp(idx))),
    );
    let down_btn = small(
        "↓",
        (idx + 1 < total_tools).then_some(tm(ToolPalettesMsg::MoveToolDown(idx))),
    );
    let del_btn = small("×", Some(tm(ToolPalettesMsg::RemoveTool(idx))));

    container(
        row![main_btn, up_btn, down_btn, del_btn]
            .spacing(km::line())
            .align_y(iced::Center),
    )
    .id(format!("tool-palette-item-{idx}"))
    .into()
}

/// The selected tool's layer: the current one, or one of the drawing's.
fn layer_section<'a>(
    state: &'a ToolPalettesState,
    doc: &document::Document,
) -> Element<'a, Message> {
    let active_tab = state.active_tab();
    match state
        .selected_tool
        .and_then(|idx| active_tab.tools.get(idx).map(|tool| (idx, tool)))
    {
        Some((idx, tool)) => {
            let current = crate::tr!("tool-palettes", "use-current");
            let mut layers: Vec<String> = doc.layers.iter().map(|layer| layer.name.clone()).collect();
            layers.sort_by_key(|name| name.to_ascii_lowercase());
            if !tool.layer.is_empty() && !layers.iter().any(|name| name.eq_ignore_ascii_case(&tool.layer)) {
                layers.push(tool.layer.clone());
            }
            let chosen = if tool.layer.is_empty() { current.clone() } else { tool.layer.clone() };
            let options: Vec<String> = std::iter::once(current.clone()).chain(layers).collect();
            let picker = pick_list(Some(chosen), options, |name: &String| name.clone())
                .on_select(move |name| {
                    tm(ToolPalettesMsg::SetToolLayer(idx, if name == current { String::new() } else { name }))
                })
                .text_size(crate::ui::style::text::UI)
                .padding(kit::BOX_PAD)
                .style(kit::pick_list_style)
                .menu_style(kit::pick_menu_style)
                .width(Fill);
            column![
                kit::section_bar(tool.label.clone(), Vec::new()),
                kit::row_view(kit::name_text(crate::t!("Layer").into_owned()), picker.into(), false, None),
            ]
            .into()
        }
        None => Space::new().height(0).into(),
    }
}

/// What a tool palettes message asks of the application around the pallet.
#[derive(Debug, Clone)]
pub enum ToolPalettesEffect {
    None,
    /// The profile keeps the palettes.
    Save,
    /// Put the drawing's block of this name on the active palette.
    AddDrawingBlock(String),
    /// Put the selected block references' blocks on the active palette.
    AddFromSelection,
    /// Insert tool `idx` of the active palette, dropped at the point when
    /// there is one.
    Insert(usize, Option<glam::DVec3>),
}

impl ToolPalettesState {
    /// Apply `msg` to the palettes; returns what the application has to do
    /// around them.
    pub fn update(&mut self, msg: ToolPalettesMsg) -> ToolPalettesEffect {
        use ToolPalettesEffect as Effect;
        match msg {
            ToolPalettesMsg::SelectPalette(idx) => {
                if idx < self.palettes.len() {
                    self.active_palette = idx;
                    self.selected_tool = None;
                    return Effect::Save;
                }
                Effect::None
            }
            ToolPalettesMsg::NewPaletteNameChanged(name) => {
                self.new_palette_name = name;
                Effect::None
            }
            ToolPalettesMsg::NewPalette => {
                let raw = self.new_palette_name.trim().to_string();
                let name = if raw.is_empty() {
                    let mut n = self.palettes.len() + 1;
                    loop {
                        let candidate = crate::tr!("tool-palettes", "new-tab-name", number = n);
                        if !self.palettes.iter().any(|p| p.name.eq_ignore_ascii_case(&candidate)) {
                            break candidate;
                        }
                        n += 1;
                    }
                } else {
                    raw
                };
                self.new_palette_name.clear();
                self.palettes.push(ToolPaletteTab { name, tools: Vec::new() });
                self.active_palette = self.palettes.len() - 1;
                Effect::Save
            }
            ToolPalettesMsg::DeletePalette(idx) => {
                if self.palettes.len() > 1 && idx < self.palettes.len() {
                    self.palettes.remove(idx);
                    self.selected_tool = None;
                    if idx < self.active_palette {
                        self.active_palette -= 1;
                    }
                    self.ensure_non_empty();
                    return Effect::Save;
                }
                Effect::None
            }
            ToolPalettesMsg::SearchChanged(search) => {
                self.search = search;
                Effect::None
            }
            ToolPalettesMsg::SelectDrawingBlock(name) => {
                self.selected_drawing_block = Some(name);
                Effect::None
            }
            ToolPalettesMsg::AddDrawingBlock(name) => Effect::AddDrawingBlock(name),
            ToolPalettesMsg::AddFromSelection => Effect::AddFromSelection,
            ToolPalettesMsg::InsertTool(idx) => {
                self.selected_tool = Some(idx);
                Effect::Insert(idx, None)
            }
            ToolPalettesMsg::DropTool(idx, pt) => Effect::Insert(idx, Some(pt)),
            ToolPalettesMsg::RemoveTool(idx) => {
                let active = self.active_tab_mut();
                if idx < active.tools.len() {
                    active.tools.remove(idx);
                    self.selected_tool = None;
                    return Effect::Save;
                }
                Effect::None
            }
            ToolPalettesMsg::MoveToolUp(idx) => {
                let active = self.active_tab_mut();
                if idx > 0 && idx < active.tools.len() {
                    active.tools.swap(idx - 1, idx);
                    self.selected_tool = self.selected_tool.map(|s| swapped(s, idx - 1, idx));
                    return Effect::Save;
                }
                Effect::None
            }
            ToolPalettesMsg::MoveToolDown(idx) => {
                let active = self.active_tab_mut();
                if idx + 1 < active.tools.len() {
                    active.tools.swap(idx, idx + 1);
                    self.selected_tool = self.selected_tool.map(|s| swapped(s, idx, idx + 1));
                    return Effect::Save;
                }
                Effect::None
            }
            ToolPalettesMsg::SetToolLayer(idx, layer) => {
                match self.active_tab_mut().tools.get_mut(idx) {
                    Some(tool) => {
                        tool.layer = layer;
                        Effect::Save
                    }
                    None => Effect::None,
                }
            }
            ToolPalettesMsg::TogglePromptInsertionPoint(on) => {
                self.options.insertion_point = on;
                Effect::Save
            }
            ToolPalettesMsg::ToggleExplode(on) => {
                self.options.explode = on;
                Effect::Save
            }
        }
    }
}

/// Index `at` after the tools at `a` and `b` swapped places.
fn swapped(at: usize, a: usize, b: usize) -> usize {
    if at == a {
        b
    } else if at == b {
        a
    } else {
        at
    }
}
