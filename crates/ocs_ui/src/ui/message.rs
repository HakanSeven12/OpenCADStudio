//! The application's message: what every view, subscription and task asks
//! the application to do. Its payloads are ui-level types or below.

use iced::time::Instant;
use crate::ui::messages::ModalKind;
use crate::ui::messages::ArrowKey;


#[derive(Debug, Clone)]
pub enum Message {
    /// The civil Create Points menu at the canvas's right edge.
    PointsMenu(crate::ui::points_menu::PointsMenuMsg),
    GraphicAttributes(crate::ui::window::graphic_attributes::GraphicAttributesMsg),
    /// The 3D mouse: its events and its settings.
    SpaceMouse(crate::ui::messages::SpaceMouseMsg),
    /// Touch and trackpad gestures.
    Gesture(crate::ui::messages::GestureMsg),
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
    /// Changing the selection from the keyboard and menus: select all, similar, invert, delete, draw order.
    SelectionEdit(crate::ui::messages::SelectionEditMsg),
    Find(crate::ui::window::find_replace::FindMsg),
    /// The OVERKILL dialog.
    Overkill(crate::ui::window::overkill::OverkillMsg),
    /// The ARRAYCLASSIC dialog.
    ArrayClassic(crate::ui::window::array_classic::ArrayClassicMsg),
    /// The CONFORMSURFACE dialog.
    ConformSurface(crate::ui::window::conform_surface::ConformSurfaceMsg),
    /// The SHRINKWRAP panel.
    ShrinkWrap(crate::ui::window::shrink_wrap::ShrinkWrapMsg),
    /// The CREATECOMPOSITESURFACE palette.
    CompositeSurface(crate::ui::window::composite_surface::CompositeSurfaceMsg),
    /// The SURFACEELEVATIONS panel.
    SurfaceElevations(crate::ui::window::surface_elevations::SurfaceElevationsMsg),
    /// The SURFACEOFFSET panel.
    SurfaceOffset(crate::ui::window::surface_offset::SurfaceOffsetMsg),
    /// The Style Manager of architectural objects.
    ArchStyles(crate::ui::window::arch_styles::ArchStylesMsg),
    /// The CUTFILLMAP panel.
    CutFillMap(crate::ui::window::cutfill_map::CutFillMsg),
    /// The CHANGEELEVATION window.
    ChangeElevation(crate::ui::window::change_elevation::ChangeElevationMsg),
    /// The EDITCORRIDORPROPERTIES panel.
    CorridorProperties(crate::ui::window::corridor_properties::CorridorPropertiesMsg),
    /// The VIEWEDITCORRIDORSECTION panel.
    CorridorSection(crate::ui::window::corridor_section::CorridorSectionMsg),
    /// The SECTIONVOLUMES panel.
    SectionVolumes(crate::ui::window::section_volumes::SectionVolumesMsg),
    SectionSheets(crate::ui::window::section_sheets::SectionSheetsMsg),
    /// The CONFORMSTRING dialog.
    ConformString(crate::ui::window::conform_string::ConformStringMsg),
    /// The EXTENDGRADE panel.
    ExtendGrade(crate::ui::window::extend_grade::ExtendGradeMsg),
    /// The ALIGNMENTREPORT panel.
    AlignmentReport(crate::ui::window::alignment_report::AlignmentReportMsg),
    /// The CONFORMDRAINAGE dialog.
    ConformDrainage(crate::ui::window::conform_drainage::ConformDrainageMsg),
    /// The MCEXPORT dialog.
    McExport(crate::ui::window::mc_export::McExportMsg),
    /// The CONFORMPOINT dialog.
    ConformPoint(crate::ui::window::conform_point::ConformPointMsg),
    /// The in-place MText editor.
    MText(crate::ui::messages::MTextMsg),
    /// The single-line TEXT editor.
    TextInline(crate::ui::messages::TextInlineMsg),
    /// Opening drawings: the file dialog, recent files, links and folders.
    FileOpen(crate::ui::messages::FileOpenMsg),
    /// A drawing opened, dropped, made from a template or cleared.
    DocumentFile(crate::ui::messages::DocumentFileMsg),
    /// Object snaps: the override menu, the marker and angle options and the snap list.
    Snap(crate::ui::messages::SnapMsg),
    /// The Start page: its sections, templates and what it fetched at boot.
    StartPage(crate::ui::messages::StartPageMsg),
    /// The application's chrome: theme, drawing tabs, status menus, layout tabs and Quick Properties.
    Chrome(crate::ui::messages::ChromeMsg),
    /// The recent drawings list on the Start page.
    Recent(crate::ui::messages::RecentMsg),
    /// The recovery prompt for a damaged drawing.
    Recovery(crate::ui::messages::RecoveryMsg),
    /// Saving: the save dialog, the outcome and a file in use.
    Save(crate::ui::messages::SaveMsg),
    /// The Options dialog.
    Options(crate::ui::window::options::OptionsMsg),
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
    /// The Layer Translator.
    LayerTranslator(crate::ui::window::layer_translator::LayerTranslatorMsg),
    /// The Layer Properties Manager and the layer controls.
    Layer(crate::ui::window::layers::LayerMsg),
    /// The keyboard shortcuts panel and its list exports.
    ShortcutsPanel(crate::ui::messages::ShortcutsPanelMsg),
    /// The visual style flyout's preview and dismissal, and the projection switch.
    RenderMenu(crate::ui::messages::RenderMenuMsg),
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
    /// Plugin dialogs.
    PluginDialog(crate::ui::window::plugin_dialog::PluginDialogMsg),
    /// Plugin panels.
    PluginPanel(crate::ui::window::plugin_panel::PluginPanelMsg),
    /// The drawing tabs: new, switch, reorder and close.
    Tab(crate::ui::messages::TabMsg),
    /// The drawing tabs and their context menu.
    DocTab(crate::ui::messages::DocTabMsg),
    /// The application's windows: opened, resized, asked to close, drawn again.
    Window(crate::ui::messages::WindowMsg),
    /// The unsaved-changes dialog.
    UnsavedDialog(crate::ui::messages::UnsavedDialogMsg),
    /// The block editor: switching blocks, its picker, its settings and leaving it.
    BlockEdit(crate::ui::messages::BlockEditMsg),
    /// Saving the Block Editor's block under another name.
    BlockSaveAs(crate::ui::messages::BlockSaveAsMsg),
    /// The dynamic block windows: visibility states, lookup and the properties table.
    BlockWindows(crate::ui::messages::BlockWindowsMsg),
    /// The Parameters Manager.
    Parameters(crate::ui::window::parameters_manager::ParametersMsg),
    Rename(crate::ui::window::rename::RenameMsg),
    DesignCenter(crate::ui::window::design_center::DesignCenterMsg),
    Purge(crate::ui::window::purge::PurgeMsg),
    DwgProps(crate::ui::window::drawing_properties::DwgPropsMsg),
    GeographicLocation(crate::ui::window::geographic_location::GeographicLocationMsg),
    ReviewNote(crate::ui::window::review_note::ReviewNoteMsg),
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
    /// Command scripts: a line to run, the next queued line and the picked file.
    Script(crate::ui::messages::ScriptMsg),
    /// The Data Link Manager.
    DataLink(crate::ui::window::annotation_data::DataLinkMsg),
    /// Paper and model space in viewports, and splitting or closing a Model viewport.
    Space(crate::ui::messages::SpaceMsg),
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
    /// The list of a style manager or of the Scale List scrolled.
    StyleListScrolled(
        crate::ui::messages::ModalKind,
        crate::ui::list_keys::ListView,
    ),
    /// The Layer States Manager.
    LayerState(crate::ui::window::layer_state_manager::LayerStateMsg),
    /// The View Templates window (VIEWTEMPLATE).
    ViewTemplates(crate::ui::window::view_templates::ViewTemplatesMsg),
    /// The drawing viewport's pointer events and highlight options.
    Viewport(crate::ui::messages::ViewportMsg),
    /// The split panes' pointer events, resizing and moves.
    Pane(crate::ui::messages::PaneMsg),
    /// The ViewCube's snaps and nudges.
    ViewCube(crate::ui::messages::ViewCubeMsg),
    /// Picking a dynamic block's visibility state or lookup entry.
    BlockStatePick(crate::ui::messages::BlockStatePickMsg),
    /// Tables: row picks, the cell editor, table styles and the insert dialog.
    Table(crate::ui::messages::TableMsg),
    /// The layout tabs: switching, ordering, creating, renaming and plotting layouts.
    Layout(crate::ui::messages::LayoutMsg),
    /// Frame and timer pulses while deferred pointer, hover and Properties work is owed.
    FramePulse(crate::ui::messages::FramePulseMsg),
    /// The polar picker's custom angle.
    PolarCustom(crate::ui::messages::PolarCustomMsg),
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
    /// The Edit Parts List window (PARTSLISTEDIT).
    PartsList(crate::ui::window::parts_list::PartsListMsg),
    /// The Plan Sheets window (PLANSHEETS).
    PlanSheets(crate::ui::window::plan_sheets::PlanSheetsMsg),
    /// The Block Definition dialog.
    BlockDef(crate::ui::window::block_definition::BlockDefMsg),
    /// The WBLOCK dialog and its write.
    Wblock(crate::ui::window::wblock::WblockMsg),
    /// The geometric tolerance dialog.
    ToleranceDialog(crate::ui::messages::ToleranceDialogMsg),
    /// The Drafting Settings dialog.
    Drafting(crate::ui::window::drafting_settings::DraftingMsg),
    /// The AutoConstrain settings.
    AutoConstrain(crate::ui::window::auto_constrain_settings::AutoConstrainMsg),
    /// User selected a specific item from a ribbon dropdown.
    DropdownSelectItem {
        dropdown_id: &'static str,
        cmd: &'static str,
    },
    /// Undo and redo.
    History(crate::ui::messages::HistoryMsg),


    /// The Layout Manager.
    LayoutManager(crate::ui::window::layout_manager::LayoutManagerMsg),
    /// The keyboard shortcut editor.
    Shortcut(crate::ui::window::shortcuts::ShortcutMsg),
    /// The command alias editor.
    Alias(crate::ui::window::alias_editor::AliasMsg),
    /// A toolbar moved, reshaped, raised or closed.
    Toolbars(crate::ui::toolbars::Msg),
    /// A customization file loaded or changed (CUILOAD).
    Cui(crate::ui::cui::Msg),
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
    /// The point style dialog.
    PointStyle(crate::ui::messages::PointStyleMsg),
    /// Keyboard modifier state changed — tracks whether Shift is held so the
    /// pick path can do subtractive (Shift+click) selection.
    SetModifiers {
        shift: bool,
        ctrl: bool,
        alt: bool,
    },
    /// The canvas context menu: a picked action, an opened submenu and keyboard navigation.
    ContextMenu(crate::ui::messages::ContextMenuMsg),
    // ── Quad cursor menu ──────────────────────────────────────────────────
    /// A quad cursor menu interaction (toggle / expand / tab / pick / close)
    /// from the overlay or the keyboard while the quad is open.
    Quad(crate::ui::popup::quad_menu::QuadMsg),
    /// The tooltip with the properties of the object under the pointer.
    Rollover(crate::ui::properties::RolloverMsg),
    /// A Quad display-option change (Options window, the status-bar popup,
    /// or `SETVAR`'s mapping). Carries the new value.
    QuadOption(crate::ui::messages::QuadOptionMsg),
    /// The Quick Select dialog.
    QSelect(crate::ui::messages::QSelectMsg),
    /// The FILTER dialog.
    FilterDialog(crate::ui::messages::FilterMsg),
    /// The app's own title bar over the ribbon (see `ui::title_bar`).
    TitleBar(crate::ui::title_bar::TitleBarMsg),
    /// User pressed on a detached document window's minimal header to drag it.
    #[cfg(not(target_arch = "wasm32"))]
    DocWindowBarPress(u64),
    /// Title-bar actions (move, maximize, minimize, close, resize) for a detached document window.
    #[cfg(not(target_arch = "wasm32"))]
    DocWindowTitleBar(u64, crate::ui::title_bar::TitleBarMsg),
    /// A message originating from a detached document window (identified by stable `DocumentTab.id`).
    #[cfg(not(target_arch = "wasm32"))]
    DocWindow(u64, Box<Message>),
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
    /// Automatic Model Space frame detection and batch PDF MultiPlot dialog.
    MultiPlot(crate::ui::window::multiplot::MultiPlotMsg),
    /// An edit inside the docked Insert Block panel.
    BlockPalette(crate::ui::window::block_palette::BlockPaletteMsg),
    /// A dock chrome interaction (grab/resize/pin/hover/dock move) on a side
    /// panel.
    Dock(crate::ui::dock::DockMsg),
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
    /// Interaction in the dimension style window.
    DimStyleDlg(crate::ui::style::dimstyle::DsMsg),
    /// The shared colour picker window and its colour books.
    ColorWindow(crate::ui::messages::ColorWindowMsg),
    /// Interaction inside the Select Color panel.
    ColorPicker(crate::ui::color_select::ColorPickerMsg),
    /// Picking a raster image to attach or embed.
    Image(crate::ui::messages::ImageMsg),
    /// The question about the servers of a drawing's references.
    Server(crate::ui::window::server_prompt::ServerMsg),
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
    SurfaceDetail(crate::ui::window::surface_detail::SurfaceDetailMsg),
    PointGroup(crate::ui::window::point_group::PointGroupMsg),
    PointTool(crate::ui::window::point_tools::PointToolMsg),
    PointSettings(crate::ui::window::point_settings::PointSettingsMsg),
    /// The civil Traverse Editor pallet.
    Traverse(crate::ui::traverse_editor::TraverseMsg),
    /// Traverse Editor Settings.
    TraverseSettings(crate::ui::traverse_editor::SettingsMsg),
    /// The Traverse Editor's unsaved changes question.
    TraverseUnsaved(crate::ui::traverse_editor::UnsavedAnswer),
    /// The Traverse Adjustment window.
    TraverseAdjust(crate::ui::window::traverse_adjust::AdjustMsg),
    /// COGO Adjustment Settings.
    TraverseAdjustSettings(crate::ui::window::traverse_adjust::AdjustSettingsMsg),
    /// An edit in a window of the Surfaces menu.
    SurfaceDialog(crate::ui::window::surface_dialogs::SurfaceDialogMsg),
    /// An edit in a window of the Parcel menu or the Create Parcels pallet.
    ParcelDialog(crate::ui::window::parcel_dialogs::ParcelDialogMsg),
    /// An edit in a window of the Feature Line menu.
    FeatureLineDialog(crate::ui::window::feature_line_dialogs::FeatureLineDialogMsg),
    /// An edit in a window of the Grading menu or a press in its pallets.
    GradingDialog(crate::ui::window::grading_dialogs::GradingDialogMsg),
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
    QuickProfile(crate::ui::window::quick_profile::QuickProfileMsg),
    /// The Align Point Cloud pallet.
    CloudAlign(crate::ui::window::cloud_align::CloudAlignMsg),
    CloudAdjust(crate::ui::window::cloud_adjust::CloudAdjustMsg),
    /// The Compare Cloud with Surface pallet.
    CloudCompare(crate::ui::window::cloud_compare::CloudCompareMsg),
    /// The Weed Point Cloud pallet.
    CloudWeed(crate::ui::window::cloud_weed::CloudWeedMsg),
    SurfaceExplorer(crate::ui::window::surface_explorer::SurfaceExplorerMsg),
    /// The Selection Sets palette (NAMEDSELOPEN).
    NamedSelections(crate::ui::window::named_selections::NamedSelectionsMsg),
    /// The Keynotes palette (KEYNOTE).
    Keynotes(crate::ui::window::keynotes::KeynotesMsg),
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
