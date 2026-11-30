//! The application's message: what every view, subscription and task asks
//! the application to do. Its payloads are ui-level types or below.

use document::types::Color as AcadColor;
use iced::time::Instant;
use crate::ui::messages::ContextMenuEditMsg;
use crate::ui::messages::ContextMenuNav;
use crate::ui::messages::ModalKind;
use crate::ui::messages::PasteFocus;
use crate::ui::messages::RecentView;
use crate::ui::messages::SystemClipboardText;
use crate::ui::messages::ArrowKey;
use crate::ui::messages::ColorPickTarget;
use iced::Point;
use iced::Theme;
use iced::window;
use std::path::PathBuf;


#[derive(Debug, Clone)]
pub enum Message {
    /// The civil Create Points menu at the canvas's right edge.
    PointsMenu(crate::ui::points_menu::PointsMenuMsg),
    GraphicAttributes(crate::ui::window::graphic_attributes::GraphicAttributesMsg),
    /// The 3D mouse: its events and its settings.
    SpaceMouse(crate::ui::messages::SpaceMouseMsg),
    /// A touch screen finger event, for multi-finger gestures.
    Touch(iced::touch::Event),
    /// One magnification delta from a trackpad pinch, positive zooming in.
    TrackpadPinch(f32),
    /// The automation bridge: requests, steps, captures and its setup.
    Control(crate::ui::messages::ControlMsg),
    /// Polls and reports from the platform: the web host, fonts, plugin requests.
    Platform(crate::ui::messages::PlatformMsg),
    /// Node graph overlay interaction.
    Graph(crate::ui::node_graph::GraphMsg),
    /// The end of work done off the UI thread.
    Background(crate::ui::messages::BackgroundMsg),
    Tick(Instant),
    /// Plugins: their dialogs, panels, frames and runs, and the plugin manager.
    Plugin(crate::ui::messages::PluginMsg),
    /// The web build's browser events: fonts, files, clipboard, recent files, links and autosaves.
    Web(crate::ui::messages::WebMsg),
    /// Pasting: the Ctrl+V routing and the system clipboard reads PASTECLIP, PASTESPEC and PASTEASHYPERLINK start.
    Clipboard(crate::ui::messages::ClipboardMsg),
    /// Ctrl/Cmd+A — select all layer rows when the Layer Manager is open, or all
    /// drawing objects otherwise (#236).
    SelectAllShortcut,
    /// Open the shared Find and Replace dialog (Ctrl/Cmd+F).
    FindReplaceOpen,
    Find(crate::ui::window::find_replace::FindMsg),
    /// The OVERKILL dialog.
    Overkill(crate::ui::window::overkill::OverkillMsg),
    /// The in-place MText editor.
    MText(crate::ui::messages::MTextMsg),
    /// The single-line TEXT editor.
    TextInline(crate::ui::messages::TextInlineMsg),
    /// Opening drawings: the file dialog, recent files, links and folders.
    FileOpen(crate::ui::messages::FileOpenMsg),
    /// A file was dragged from the desktop and dropped on the window (#344).
    FileDropped(PathBuf),
    /// Object snaps: the override menu, the marker and angle options and the snap list.
    Snap(crate::ui::messages::SnapMsg),
    /// The Start page: its sections, templates and what it fetched at boot.
    StartPage(crate::ui::messages::StartPageMsg),
    /// Scroll the status-bar layout-tab strip horizontally by `delta` px
    /// (negative = left). Driven by the ‹ › arrows next to the tabs.
    ScrollLayoutTabs(f32),
    /// The recent drawings list on the Start page.
    Recent(crate::ui::messages::RecentMsg),
    /// Set how many recent documents to keep (persisted).
    SetRecentLimit(usize),
    SetRecentView(RecentView),
    FileOpened(
        u64,
        Result<crate::loader::OpenedDrawing, crate::io::OpenLoadError>,
    ),
    /// The recovery prompt for a damaged drawing.
    Recovery(crate::ui::messages::RecoveryMsg),
    /// Saving: the save dialog, the outcome and a file in use.
    Save(crate::ui::messages::SaveMsg),
    /// The Options dialog.
    Options(crate::ui::window::options::OptionsMsg),
    /// NEW: the picked template a new drawing starts from (`None` = cancelled).
    NewFromTemplate(Option<std::path::PathBuf>),
    /// The selection options: highlight, preview, cycling and the filter list.
    Selection(crate::ui::messages::SelectionMsg),
    /// The grip options and the grip menu.
    Grip(crate::ui::messages::GripMsg),
    /// The end of an import or export file pick or read.
    FileImport(crate::ui::messages::FileImportMsg),
    /// The command line's display options.
    CommandLine(crate::ui::command_line::CommandLineMsg),
    /// The status bar: its drafting aids, popups and the units, scales and angles it sets.
    StatusBar(crate::ui::messages::StatusBarMsg),
    /// The Interface Settings popover (INTERFACESETTINGS).
    Interface(crate::ui::interface_settings::InterfaceMsg),
    /// The ribbon: its tabs, panels, quick access toolbar and controls.
    Ribbon(crate::ui::ribbon::RibbonMsg),
    /// Which panels, tabs and bars the window shows.
    Panels(crate::ui::messages::PanelsMsg),
    /// Drop every entity from the active drawing.
    ClearScene,
    /// The Layer Translator.
    LayerTranslator(crate::ui::window::layer_translator::LayerTranslatorMsg),
    /// The Layer Properties Manager and the layer controls.
    Layer(crate::ui::window::layers::LayerMsg),
    /// The keyboard shortcuts panel and its list exports.
    ShortcutsPanel(crate::ui::messages::ShortcutsPanelMsg),
    /// Set the active tab's render mode — one of the seven visual styles, and
    /// the only way a style is ever set.
    SetRenderMode(document::entities::ViewportRenderMode),
    /// Close the visual-style flyout after Escape or an outside click.
    DismissRenderModeMenu,
    /// Change only the sample shown beside the visual-style list.
    PreviewRenderMode(document::entities::ViewportRenderMode),
    /// Switch camera projection: true = Orthographic, false = Perspective.
    SetProjection(bool),
    /// The ribbon's right-click menu.
    RibbonMenu(crate::ui::ribbon::RibbonMenuMsg),
    /// A menu-bar entry: its command line, run like a ribbon button's. A
    /// space separates the answers to the command's prompts, as in a menu
    /// macro, and no Enter follows the last one.
    MenuCommand(String),
    /// The Quick Access Toolbar's lists and menus.
    RibbonQat(crate::ui::ribbon::QatMsg),
    /// The minimize button and the minimized ribbon's popups.
    RibbonMinimize(crate::ui::ribbon::MinimizeMsg),
    /// The pointer and pins of the ribbon's slide-outs.
    RibbonSlideOut(crate::ui::ribbon::SlideOutMsg),
    /// The command search box and its results.
    RibbonSearch(crate::ui::ribbon::SearchMsg),
    /// A floating ribbon panel: pressed, moved, released.
    RibbonFloat(crate::ui::ribbon::FloatMsg),
    /// Ribbon key tips: Alt, typed codes and Esc.
    KeyTip(crate::ui::ribbon::KeyTipInput),
    /// Plugin dialogs.
    PluginDialog(crate::ui::window::plugin_dialog::PluginDialogMsg),
    /// Raw pointer transition on a plugin scene surface (api v29): the
    /// canvas resolved the scene-space position and the topmost element;
    /// the app's `PanelEventRouter` owns the semantics (click vs drag,
    /// coalescing, settle/cancel) and delivery to the owning plugin.
    PanelSurfacePointer {
        owner: String,
        panel: String,
        pointer: crate::ui::panel_events::Pointer,
        element: Option<ocs_plugin_api::scene::StableId>,
        pos: ocs_plugin_api::scene::Vec2,
    },
    /// A widget row was ACTIVATED on a plugin widget surface (api v29).
    PanelWidgetNodeActivated {
        owner: String,
        panel: String,
        node: ocs_plugin_api::scene::StableId,
    },
    /// An expand affordance was toggled on a plugin widget surface; the
    /// dispatch decides host-local toggle vs `NodeExpanded` notification
    /// (only expanding an `Unloaded` row needs the plugin).
    PanelWidgetExpandToggled {
        owner: String,
        panel: String,
        node: ocs_plugin_api::scene::StableId,
    },
    /// A keystroke in a table cell editor: host-local draft state only.
    PanelTableCellDraft {
        owner: String,
        panel: String,
        row: ocs_plugin_api::scene::StableId,
        column: ocs_plugin_api::scene::StableId,
        text: String,
    },
    /// A table cell editor was submitted: the typed-commit rule runs and
    /// a successful commit notifies `SurfaceEvent::CellEdited`.
    PanelTableCellCommitted {
        owner: String,
        panel: String,
        row: ocs_plugin_api::scene::StableId,
        column: ocs_plugin_api::scene::StableId,
    },
    /// A table cell editor gained focus: host-local selection.
    PanelTableCellSelected {
        owner: String,
        panel: String,
        row: ocs_plugin_api::scene::StableId,
        column: ocs_plugin_api::scene::StableId,
    },
    /// Plugin panels.
    PluginPanel(crate::ui::window::plugin_panel::PluginPanelMsg),
    /// The drawing tabs: new, switch, reorder and close.
    Tab(crate::ui::messages::TabMsg),
    /// The drawing tabs and their context menu.
    DocTab(crate::ui::messages::DocTabMsg),
    /// Run the drawing tabs across the window above the palettes (`true`)
    /// or between the palettes, over the drawing.
    DocTabsAboveDocks(bool),
    /// Draw again a window whose view panicked.
    RetryWindowView(window::Id),
    /// The unsaved-changes dialog.
    UnsavedDialog(crate::ui::messages::UnsavedDialogMsg),
    /// The block editor: switching blocks, its picker, its settings and leaving it.
    BlockEdit(crate::ui::messages::BlockEditMsg),
    /// Saving the Block Editor's block under another name.
    BlockSaveAs(crate::ui::messages::BlockSaveAsMsg),
    BlockVisibility(crate::ui::window::block_visibility::Action),
    BlockLookup(crate::ui::window::block_lookup::Action),
    BlockPropertiesTable(crate::ui::window::block_properties_table::Action),
    /// The Parameters Manager.
    Parameters(crate::ui::window::parameters_manager::ParametersMsg),
    Rename(crate::ui::window::rename::RenameMsg),
    DesignCenter(crate::ui::window::design_center::DesignCenterMsg),
    Purge(crate::ui::window::purge::PurgeMsg),
    DwgProps(crate::ui::window::drawing_properties::DwgPropsMsg),
    GeographicLocation(crate::ui::window::geographic_location::GeographicLocationMsg),
    /// The Select Similar settings (SELECTSIMILARMODE).
    SelectSimilarSettings(crate::ui::messages::SelectSimilarSettingsMsg),
    /// The warnings a save can stop at: objects the target format drops, conversion losses.
    SaveWarning(crate::ui::messages::SaveWarningMsg),
    /// Periodic autosave tick — write `.sv$` recovery files for dirty tabs.
    AutoSave,
    /// Capturing the drawing's thumbnail from a clean frame.
    ThumbnailCapture(crate::ui::messages::ThumbnailCaptureMsg),
    /// The prompt for a drawing changed outside the application.
    ExternalChange(crate::ui::messages::ExternalChangeMsg),
    // ─────────────────────────────────────────────────────────────────────
    CommandInput(String),
    Command(String),
    /// Execute one complete line read from a command script. Unlike UI/ribbon
    /// dispatch, this accepts an interactive verb and all of its arguments on
    /// the same line (`BOX 0,0,0 10,10,0 10`).
    ScriptLine(String),
    /// Run the next queued script row (see `script_queue`).
    ScriptPump,
    /// Web SCRIPT: the picked .scr file's name and text. `None` = the
    /// browser dialog was cancelled.
    #[cfg(target_arch = "wasm32")]
    ScriptFilePicked(Option<(String, String)>),
    /// The Data Link Manager.
    DataLink(crate::ui::window::annotation_data::DataLinkMsg),
    /// Split the active Model viewport in two. `true` → horizontal divider
    /// (top / bottom); `false` → vertical divider (left / right).
    SplitModelViewport(bool),
    /// Close the active Model viewport, merging it into a neighbour.
    /// Only meaningful when more than one model tile exists.
    CloseModelViewport,
    /// The command line's history.
    CommandHistory(crate::ui::command_line::CommandHistoryMsg),
    /// An unconsumed arrow key; the active editor gets first choice, otherwise
    /// the configurable shortcut table handles it.
    ArrowKeyPressed {
        direction: ArrowKey,
        shortcut: String,
        extend_selection: bool,
    },
    /// The PERF panel.
    Perf(crate::ui::messages::PerfMsg),
    /// The External References palette and the attach dialog.
    Xref(crate::ui::window::xref_manager::XrefMsg),
    /// Import layers from another drawing.
    LayerImport(crate::ui::messages::LayerImportMsg),
    /// Renaming a style in a style manager.
    StyleRename(crate::ui::messages::StyleRenameMsg),
    /// The Layer States Manager.
    LayerState(crate::ui::window::layer_state_manager::LayerStateMsg),
    /// ViewCube-local cursor movement, tagged with the floating viewport that
    /// owned the overlay when the event was produced (`None` = Model layout).
    CursorMoved(Point, Option<document::Handle>),
    /// The drawing viewport's pointer events and highlight options.
    Viewport(crate::ui::messages::ViewportMsg),
    /// The split panes' pointer events, resizing and moves.
    Pane(crate::ui::messages::PaneMsg),
    /// The ViewCube's snaps and nudges.
    ViewCube(crate::ui::messages::ViewCubeMsg),
    /// WCS/UCS selector under the cube — empty string = World.
    SetViewcubeUcs(String),
    /// User picked a dynamic-block visibility state — index into the
    /// visibility dropdown's items.
    VisibilityPick(usize),
    /// Tables: row picks, the cell editor, table styles and the insert dialog.
    Table(crate::ui::messages::TableMsg),
    /// The Test Block window's visibility widget picked a state.
    TestVisibilityPick(usize),
    /// The Test Block window's lookup widget picked a table entry.
    TestLookupPick(usize),
    /// The layout tabs: switching, ordering, creating, renaming and plotting layouts.
    Layout(crate::ui::messages::LayoutMsg),
    /// Frame and timer pulses while deferred pointer, hover and Properties work is owed.
    FramePulse(crate::ui::messages::FramePulseMsg),
    WindowResized(f32, f32),
    /// A window opened at this size; the main window's sets the layout as
    /// a resize does.
    WindowOpened(window::Id, f32, f32),
    /// Reset SNAPANG and return the active drafting coordinate system to World.
    ResetDraftingRotation,
    /// The polar picker's custom angle.
    PolarCustom(crate::ui::messages::PolarCustomMsg),
    SyncViewportAnnotationScale,
    /// The Edit Drawing Scales manager.
    ScaleManager(crate::ui::style::scale_manager::ScaleManagerMsg),
    /// The object's annotation scales list.
    AnnoObject(crate::ui::style::anno_object_scale::AnnoObjectMsg),
    /// The Properties palette.
    Prop(crate::ui::properties::PropMsg),
    /// Renaming a row of the scale list in place.
    ScaleRename(crate::ui::style::scale_manager::ScaleRenameMsg),
    /// Removes one flagged redundant or conflicting constraint from the
    /// current parametric scope.
    /// No-op if the scope currently has no flagged conflict.
    ResolveOneParametricConflict,
    /// The selection-cycling list.
    SelectionCycle(crate::ui::popup::cycle_popup::SelectionCycleMsg),
    /// The Drawing Units dialog.
    DrawingUnits(crate::ui::window::drawing_units::DrawingUnitsMsg),
    /// The Block Definition dialog.
    BlockDef(crate::ui::window::block_definition::BlockDefMsg),
    /// The WBLOCK dialog and its write.
    Wblock(crate::ui::window::wblock::WblockMsg),
    /// The geometric tolerance dialog.
    ToleranceDialog(crate::ui::messages::ToleranceDialogMsg),
    /// The Drafting Settings dialog.
    Drafting(crate::ui::window::drafting_settings::DraftingMsg),
    /// Open Drafting Settings (or bring it up) on `tab`: a status pill's
    /// "… Settings..." entry.
    OpenDraftingSettings(crate::ui::window::drafting_settings::DraftingSettingsTab),
    /// The Quick Properties title bar was pressed: start moving the panel.
    QuickPropertiesGrab,
    /// The AutoConstrain settings.
    AutoConstrain(crate::ui::window::auto_constrain_settings::AutoConstrainMsg),
    /// User selected a specific item from a ribbon dropdown.
    DropdownSelectItem {
        dropdown_id: &'static str,
        cmd: &'static str,
    },
    /// Delete key — erase all currently selected entities.
    DeleteSelected,
    /// Undo and redo.
    History(crate::ui::messages::HistoryMsg),


    /// Enter the model-space editing mode inside the given viewport (MSPACE).
    EnterViewport(document::Handle),
    /// Exit MSPACE and return to paper-space editing (PSPACE).
    ExitViewport,
    /// MS command: enter MSPACE for the first available viewport.
    MspaceCommand,
    /// PS command: exit MSPACE (PSPACE).
    PspaceCommand,
    /// The Layout Manager.
    LayoutManager(crate::ui::window::layout_manager::LayoutManagerMsg),
    /// Switch the UI color scheme.
    SetTheme(Theme),
    /// The keyboard shortcut editor.
    Shortcut(crate::ui::window::shortcuts::ShortcutMsg),
    /// The command alias editor.
    Alias(crate::ui::window::alias_editor::AliasMsg),
    /// An edit of the right-click menu in its in-place editor.
    ContextMenuEdit(ContextMenuEditMsg),
    /// An edit in Customize User Interface.
    RibbonCustomize(crate::ui::window::ribbon_customize::Msg),
    /// An edit in the Hatch panel shown while HATCH runs.
    HatchPanel(crate::ui::window::hatch_panel::HatchPanelMsg),
    /// The named parameters palette.
    NamedParameters(crate::ui::window::named_parameters::NamedParametersMsg),
    /// The Block Editor Settings dialog.
    BlockEditorSettings(crate::ui::window::block_editor_settings::BlockEditorSettingsMsg),
    /// The Visual Styles Manager.
    VisualStyles(crate::ui::window::visual_styles::VisualStylesMsg),
    /// The block editor's cycling order list.
    BlockCycle(crate::ui::messages::BlockCycleMsg),
    /// The block editor's action bars.
    BlockActionBar(crate::ui::messages::BlockActionBarMsg),
    /// The About window, the graphics warning and the donation prompt.
    About(crate::ui::window::about::AboutMsg),
    /// Close whatever in-canvas modal dialog is open (Plan B).
    CloseModal,
    /// The enhanced attribute editor.
    Attr(crate::ui::window::attribute_editor::AttrMsg),
    /// Dragging, resizing and measuring the modal windows.
    Modal(crate::ui::messages::ModalMsg),
    /// Enable (`true`) or disable (`false`) the plugin with this id.
    SetPluginEnabled(String, bool),
    /// The point style dialog.
    PointStyle(crate::ui::messages::PointStyleMsg),
    // ── Quick Select / Select Similar ───────────────────────────────────
    /// Extend the current selection with every entity in the active
    /// layout that matches a selected entity by (type, layer).
    SelectSimilar,
    /// Replace the current selection with every other selectable object in
    /// the active layout (the complement of what's selected now).
    InvertSelection,
    /// Keyboard modifier state changed — tracks whether Shift is held so the
    /// pick path can do subtractive (Shift+click) selection.
    SetModifiers {
        shift: bool,
        ctrl: bool,
        alt: bool,
    },
    // ── Viewport right-click context menu ───────────────────────────────
    /// A context-menu row was picked (mouse or keyboard). Closes the menu and
    /// runs the row's action through the same message the equivalent typed
    /// input / shortcut would have produced.
    ContextMenuPick(crate::ui::popup::context_menu::MenuAction),
    /// Expand / collapse an accordion submenu of the open context menu.
    ContextMenuSubmenuToggle(crate::ui::popup::context_menu::SubmenuId),
    /// Keyboard navigation inside the open context menu.
    ContextMenuNavigate(ContextMenuNav),
    // ── Quad cursor menu ──────────────────────────────────────────────────
    /// A quad cursor menu interaction (toggle / expand / tab / pick / close)
    /// from the overlay or the keyboard while the quad is open.
    Quad(crate::ui::popup::quad_menu::QuadMsg),
    /// A Quad display-option change (Options window, the status-bar popup,
    /// or `SETVAR`'s mapping). Carries the new value.
    QuadOption(crate::ui::messages::QuadOptionMsg),
    /// Begin an interactive reference-object pick to move the current
    /// selection above (`true`) or below (`false`) the picked object.
    DrawOrderPickRef(bool),
    /// The Quick Select dialog.
    QSelect(crate::ui::messages::QSelectMsg),
    /// The FILTER dialog.
    FilterDialog(crate::ui::messages::FilterMsg),
    /// The user clicked the title-bar ✕ (fires before the window closes).
    WindowCloseRequested(window::Id),
    /// The app's own title bar over the ribbon (see `ui::title_bar`).
    TitleBar(crate::ui::title_bar::TitleBarMsg),
    /// The operating-system windows tool dialogs open in.
    OsWindow(crate::ui::messages::OsWindowMsg),
    /// No-op — used as a fallback when a TabEvent has no host mapping.
    Noop,
    /// A message from an open tool dialog's frame or window: it runs with
    /// that tool as the active modal (see `tool_windows`).
    ToolWindow(ModalKind, Box<Message>),
    /// What a task a tool dialog's message started answers with: it runs
    /// with that tool swapped in again while the tool is open.
    ToolWindowTask(ModalKind, Box<Message>),
    /// Moving, resizing and raising a tool dialog's frame.
    ToolWindowFrame(crate::ui::messages::ToolWindowFrameMsg),
    /// Suppress menu-root tooltips between clicking the root and leaving it.
    StatusMenuTooltipHidden(bool),
    /// The update check and its notice.
    Update(crate::ui::messages::UpdateMsg),
    /// The process was asked to stop (SIGTERM).
    #[cfg(not(target_arch = "wasm32"))]
    Terminate,
    /// The first-launch prompt to open .dwg and .dxf files, and its result.
    FileAssociation(crate::ui::messages::FileAssociationMsg),
    /// Plotting, the plot style panel and the drawing exports.
    Plot(crate::ui::window::plot::PlotMsg),
    /// Printing to a printer and the Print All dialog.
    Print(crate::ui::window::print_all::PrintMsg),
    /// The answer to the outdated extraction table window.
    ExtractionOutdated(crate::ui::window::extraction_outdated::OutdatedChoice),
    /// An edit inside the docked Insert Block panel.
    BlockPalette(crate::ui::window::block_palette::BlockPaletteMsg),
    /// A dock chrome interaction (grab/resize/pin/hover/dock move) on a side
    /// panel.
    Dock(crate::ui::dock::DockMsg),
    AuthoringPaletteTabSelected(crate::ui::window::authoring_palettes::Tab),
    /// LINETYPE Load: the picked `.lin` file's text, `None` when cancelled.
    /// A picked `.lin`: its folder (native only) and text.
    LinetypeLoaded(Option<(Option<std::path::PathBuf>, String)>),
    /// The Text Style dialog.
    TextStyle(crate::ui::style::textstyle::TextStyleMsg),
    /// Importing styles from another drawing.
    StyleImport(crate::ui::style::style_manager::StyleImportMsg),
    /// The text style window's cards: New, a refused name, Delete, a style
    /// in use, unsaved changes.
    TextStyleCard(crate::ui::style::textstyle::CardMsg),
    /// The Table Style dialog.
    TableStyle(crate::ui::style::tablestyle::TableStyleMsg),
    /// The cell style cards (New / Manage), the Borders page's line
    /// properties and buttons, and the Format / Text style "…" windows.
    TableStyleCells(crate::ui::style::tablestyle::TsCellMsg),
    // ── MLineStyle Dialog ─────────────────────────────────────────────────
    Linetype(crate::ui::style::linetype::LinetypeMsg),
    /// The Multiline Style dialog.
    Ml(crate::ui::style::mlstyle::MlMsg),
    /// The Multileader Style dialog.
    MLeader(crate::ui::style::mleaderstyle::MLeaderMsg),
    /// The manager's list, faces and choosers.
    MLeaderStyleDlg(crate::ui::style::mleaderstyle::MlsMsg),
    // ── DimStyle Dialog ───────────────────────────────────────────────────
    DimStyleDialogOpen,
    /// Interaction in the dimension style window.
    DimStyleDlg(crate::ui::style::dimstyle::DsMsg),
    /// The shared colour picker window and its colour books.
    ColorWindow(crate::ui::messages::ColorWindowMsg),
    /// Interaction inside the Select Color panel.
    ColorPicker(crate::ui::color_select::ColorPickerMsg),
    /// Picking a raster image to attach or embed.
    Image(crate::ui::messages::ImageMsg),
    /// The missing fonts dialog.
    MissingFonts(crate::ui::window::missing_fonts::MissingFontsMsg),
    /// Picking a PDF to attach or import.
    Pdf(crate::ui::messages::PdfMsg),
    /// An edit in one of the PDF dialogs.
    PdfDialog(crate::ui::window::pdf_dialogs::PdfDialogMsg),
    HatchDialog(crate::ui::window::hatch_dialogs::HatchDialogMsg),
    AttdefDialog(crate::ui::window::attdef_dialog::AttdefDialogMsg),
    InsertAttrDialog(crate::ui::window::insert_attr_dialog::InsertAttrMsg),
    /// Block Attribute Manager edits.
    AttMan(crate::ui::window::attman_dialog::AttManMsg),
    FieldDialog(crate::ui::window::field_dialog::FieldDialogMsg),
    /// An edit in the Edit Reference dialog.
    RefEditDialog(crate::ui::window::refedit_dialog::RefEditDialogMsg),
    /// An edit in the Password Protected PDF window.
    PdfPassword(crate::ui::window::pdf_password_dialog::PdfPasswordMsg),
    /// An edit in the Inspection Dimension window.
    DimInspect(crate::ui::window::dim_inspect_dialog::DimInspectMsg),
    /// An edit in a picked table cell window (Cell Borders, Cell Contents).
    TableCellDialog(crate::ui::window::table_cell_dialog::TableCellDialogMsg),
    AnnoScalePrompt(crate::ui::window::anno_scale_prompt::AnnoScaleMsg),
    SurfaceList(crate::ui::window::surface_list::SurfaceListMsg),
    PointGroup(crate::ui::window::point_group::PointGroupMsg),
    PointTool(crate::ui::window::point_tools::PointToolMsg),
    /// An edit in a window of the Surfaces menu.
    SurfaceDialog(crate::ui::window::surface_dialogs::SurfaceDialogMsg),
    MTextDialog(crate::ui::window::mtext_dialogs::MTextDialogMsg),
    HyperlinkDialog(crate::ui::window::hyperlink_dialog::HyperlinkMsg),
    /// Check Spelling window.
    Spell(crate::ui::window::spell_dialog::SpellMsg),
    PdfShxDialog(crate::ui::window::pdf_shx_dialog::ShxDialogMsg),
    /// A click or search in the Point Cloud Manager.
    PcManager(crate::ui::window::pc_manager::PcManagerMsg),
    Count(crate::ui::window::count_palette::CountMsg),
    /// The Geometry Cleanup palette.
    GeometryCleanup(crate::ui::window::geometry_cleanup::GeometryCleanupMsg),
    /// The Selection Sets palette (NAMEDSELOPEN).
    NamedSelections(crate::ui::window::named_selections::NamedSelectionsMsg),
    /// The Visibility States palette of a BricsCAD parametric block.
    BricscadVisibility(crate::ui::window::bricscad_visibility::VisMsg),
    /// The Files palette.
    FilesPalette(crate::ui::window::files_palette::FilesMsg),
    /// The LayerWalk pallet (LAYWALK).
    Laywalk(crate::ui::window::layer_walk::LayerWalkMsg),
    /// The QuickCalc pallet.
    QuickCalc(crate::ui::window::quick_calc::QuickCalcMsg),
    /// The Assistant pallet.
    Assistant(crate::ui::window::assistant::AssistantMsg),
    SheetSet(crate::ui::window::sheet_set::SheetSetMsg),
    ToolPalettes(crate::ui::window::tool_palettes::ToolPalettesMsg),

    /// Picking the file ATTACH, XATTACH and the underlay and point cloud attach commands reference.
    AttachFile(crate::ui::messages::AttachFileMsg),
    /// The Data Extraction wizard.
    DataExtraction(crate::ui::window::annotation_data::DataExtractionMsg),
    /// STL, STEP and FBX export and OBJ import: the file picked and the job's end.
    ModelExchange(crate::ui::messages::ModelExchangeMsg),
    /// An edit in the Import File or DGN Import window.
    ImportDialog(crate::ui::window::import_dialogs::ImportDialogMsg),
}
