use super::*;
use crate::ui::window::xref_manager::XrefMsg;
use crate::ui::window::options::OptionsMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::window::plugin_dialog::PluginDialogMsg;
use crate::ui::window::missing_fonts::MissingFontsMsg;
use crate::ui::command_line::CommandHistoryMsg;
use crate::app::update::qselect::QSelectMsg;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::RecoveryMsg;
#[cfg(target_arch = "wasm32")]
use crate::ui::messages::WebMsg;
use crate::ui::messages::ModalMsg;
use crate::ui::messages::ColorWindowMsg;
use crate::ui::messages::AttachFileMsg;

mod close_modal;
mod input;

impl OpenCADStudio {
    pub(in crate::app) fn update_inner(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::SpaceMouse(msg) => self.update_space_mouse(msg),
            Message::Gesture(msg) => self.update_gesture(msg),
            Message::Control(msg) => self.update_control(msg),
            Message::Platform(msg) => self.update_platform(msg),
            Message::Graph(message) => self.on_graph(message),
            Message::Background(msg) => self.update_background(msg),
            Message::Web(msg) => self.update_web(msg),
            Message::Tick(t) => self.on_tick(t),

            Message::FileOpen(msg) => self.update_file_open(msg),
            Message::StartPage(msg) => self.update_start_page(msg),
            Message::Chrome(msg) => self.update_chrome(msg),
            Message::Snap(msg) => self.update_snap(msg),
            Message::DocumentFile(msg) => self.update_document_file(msg),
            Message::Recent(msg) => self.update_recent(msg),
            Message::Image(msg) => self.update_image(msg),
            Message::FileImport(msg) => self.update_file_import(msg),
            Message::MissingFonts(msg) => self.update_missing_fonts(msg),
            Message::Server(answer) => self.update_server_prompt(answer),
            Message::Pdf(msg) => self.update_pdf(msg),
            Message::AttachFile(AttachFileMsg::XAttachPick) => Self::pick_xref_file(),

            Message::AttachFile(AttachFileMsg::XAttachPickType(extension)) => Self::pick_xref_file_of_type(extension),

            Message::AttachFile(AttachFileMsg::XAttachPickResult(Ok(path))) => self.open_xref_attach_dialog(path),
            message @ (Message::AttachFile(AttachFileMsg::AttachPick)
            | Message::AttachFile(AttachFileMsg::UnderlayAttachPick(_))
            | Message::AttachFile(AttachFileMsg::PointCloudAttachPick)
            | Message::AttachFile(AttachFileMsg::AttachPickResult(_))
            | Message::AttachFile(AttachFileMsg::AttachPicked(..))
            | Message::Xref(XrefMsg::Attach(_))
            | Message::Xref(XrefMsg::AttachBrowseResult(_))) => self.update_xref_attach(message),
            Message::Xref(msg) => self.update_xref(msg),

            Message::AttachFile(AttachFileMsg::XAttachPickResult(Err(e))) => {
                if e != "Cancelled" {
                    self.command_line
                        .push_error(crate::tf!("XATTACH: {e}").as_ref());
                }
                Task::none()
            }
            Message::Wblock(msg) => self.update_wblock(msg),
            Message::BlockDef(msg) => self.update_block_def(msg),

            // -WBLOCK with FILEDIA 1: the file came from the dialog, the
            // command line asks for the rest.

            Message::Table(msg) => self.update_table(msg),
            Message::DataLink(msg) => self.update_data_link(msg),
            Message::DataExtraction(msg) => self.update_data_extraction(msg),

            Message::ModelExchange(msg) => self.update_model_exchange(msg),
            Message::Save(msg) => self.update_save(msg),
            Message::RenderMenu(msg) => self.update_render_menu(msg),
            Message::Panels(msg) => self.update_panels(msg),
            Message::PdfDialog(message) => self.update_pdf_dialog(message),
            Message::HatchDialog(message) => self.update_hatch_dialog(message),
            Message::ImportDialog(message) => self.update_import_dialog(message),
            Message::AttdefDialog(message) => self.on_attdef_dialog(message),
            Message::InsertAttrDialog(message) => self.on_insert_attr_dialog(message),
            Message::AttMan(message) => self.on_attman(message),
            Message::FieldDialog(message) => self.on_field_dialog(message),
            Message::RefEditDialog(message) => self.update_refedit_dialog(message),
            Message::PdfPassword(message) => self.update_pdf_password(message),
            Message::DimInspect(message) => self.update_dim_inspect(message),
            Message::TableCellDialog(message) => self.update_table_cell_dialog(message),
            Message::AnnoScalePrompt(message) => self.on_anno_scale_prompt(message),
            Message::SurfaceList(message) => self.on_surface_list(message),
            Message::SurfaceDetail(message) => self.on_surface_detail(message),
            Message::PointGroup(message) => self.on_point_group(message),
            Message::Traverse(message) => self.on_traverse(message),
            Message::TraverseSettings(message) => self.on_traverse_settings(message),
            Message::TraverseUnsaved(message) => self.on_traverse_unsaved(message),
            Message::TraverseAdjust(message) => self.on_traverse_adjust(message),
            Message::TraverseAdjustSettings(message) => self.on_traverse_adjust_settings(message),
            Message::PointTool(message) => self.on_point_tool(message),
            Message::SurfaceDialog(message) => self.on_surface_dialog(message),
            Message::FeatureLineDialog(message) => self.on_feature_line_dialog(message),
            Message::GradingDialog(message) => self.on_grading_dialog(message),
            Message::ParcelDialog(message) => {
                let task = self.on_parcel_dialog(message);
                Task::batch([task, self.fit_parcel_window()])
            }
            Message::MTextDialog(message) => self.on_mtext_dialog(message),
            Message::HyperlinkDialog(message) => self.update_hyperlink_dialog(message),
            Message::Spell(message) => self.update_spell(message),
            Message::PdfShxDialog(message) => self.update_pdf_shx_dialog(message),
            Message::PcManager(message) => self.update_pc_manager(message),
            Message::Count(message) => self.on_count(message),
            Message::GeometryCleanup(message) => self.on_geometry_cleanup(message),
            Message::QuickProfile(message) => self.on_quick_profile(message),
            Message::CloudAlign(message) => self.on_cloud_align(message),
            Message::CloudAdjust(message) => self.on_cloud_adjust(message),
            Message::CloudCompare(message) => self.on_cloud_compare(message),
            Message::CloudWeed(message) => self.on_cloud_weed(message),
            Message::SurfaceExplorer(message) => self.on_surface_explorer(message),
            Message::NamedSelections(message) => self.on_named_selections(message),
            Message::Keynotes(message) => self.on_keynotes(message),
            Message::ViewTemplates(message) => self.on_view_templates(message),
            Message::BricscadVisibility(message) => self.on_bricscad_visibility(message),
            Message::FilesPalette(message) => self.on_files_palette(message),
            Message::Laywalk(message) => self.on_layer_walk(message),
            Message::QuickCalc(message) => self.on_quick_calc(message),
            Message::Assistant(message) => self.on_assistant(message),
            Message::SheetSet(message) => self.on_sheet_set(message),
            Message::Ribbon(msg) => self.update_ribbon(msg),
            Message::RibbonMinimize(msg) => {
                if self.ribbon.on_minimize(msg, iced::time::Instant::now()) {
                    self.save_config();
                }
                Task::none()
            }
            Message::RibbonQat(msg) => self.update_ribbon_qat(msg),
            Message::RibbonSlideOut(msg) => {
                if self.ribbon.on_slide_out(msg, iced::time::Instant::now()) {
                    self.save_config();
                }
                Task::none()
            }
            Message::RibbonSearch(msg) => self.update_ribbon_search(msg),
            Message::MenuCommand(line) => self.run_menu_command(line),
            Message::RibbonFloat(msg) => {
                self.ribbon.closed = self.prefs.ribbon_closed;
                if self.ribbon.on_float(msg, iced::time::Instant::now()) {
                    self.save_config();
                }
                Task::none()
            }
            Message::RibbonMenu(msg) => self.update_ribbon_menu(msg),

            Message::PointsMenu(crate::ui::points_menu::PointsMenuMsg::Settings) => {
                self.open_point_settings();
                Task::none()
            }
            Message::PointSettings(message) => self.on_point_settings(message),
            Message::PointsMenu(crate::ui::points_menu::PointsMenuMsg::GroupProperties) => {
                if let Some(name) = self.palettes.points_menu.selected.clone() {
                    self.open_point_group_window(Some(&name));
                }
                Task::none()
            }
            Message::PointsMenu(msg) => {
                self.palettes.points_menu.update(msg);
                Task::none()
            }
            Message::Plugin(msg) => self.update_plugin(msg),
            Message::PluginDialog(msg) => self.update_plugin_dialog(msg),
            Message::PluginPanel(msg) => self.update_plugin_panel(msg),

            Message::Tab(msg) => self.update_tab(msg),
            Message::DocTab(msg) => self.update_doc_tab(msg),
            Message::Window(msg) => self.update_window(msg),
            #[cfg(not(target_arch = "wasm32"))]
            Message::DocWindowBarPress(tab_id) => self.press_doc_window_bar(tab_id),
            #[cfg(not(target_arch = "wasm32"))]
            Message::DocWindowTitleBar(tab_id, msg) => self.on_doc_window_title_bar(tab_id, msg),
            #[cfg(not(target_arch = "wasm32"))]
            Message::DocWindow(tab_id, inner) => self.update_doc_window(tab_id, inner),
            Message::CommandInput(s) => self.command_input_changed(s),






            Message::Space(msg) => self.update_space(msg),
            Message::CommandHistory(msg) => self.update_command_history(msg),
            Message::CommandLine(msg) => self.update_command_line(msg),

            Message::ArrowKeyPressed {
                direction,
                shortcut,
                extend_selection,
            } => self.arrow_key_pressed(direction, shortcut, extend_selection),


            Message::Perf(msg) => self.update_perf(msg),
            Message::Command(cmd) => self.run_picked_command(cmd),

            Message::Script(msg) => self.update_script(msg),
            Message::LayerState(msg) => self.update_layer_state(msg),
            Message::LayerTranslator(msg) => self.update_layer_translator(msg),
            Message::ShortcutsPanel(msg) => self.update_shortcuts_panel(msg),
            Message::Layer(msg) => self.update_layer(msg),
            Message::OsWindow(msg) => self.update_os_window(msg),
            Message::LayerImport(msg) => self.on_layer_import(msg),

            // A click moved focus off the name field: keep what was typed, as
            // Enter would. An untouched name stays open (the field may not have
            // taken focus yet on the click that opened it).

            // A click moved focus off the transparency field: apply what was
            // typed, as Enter would.

            Message::ViewCube(msg) => self.update_view_cube(msg),
            msg @ (Message::Pane(_) | Message::Viewport(_)) => self.update_pointer(msg),
            Message::Layout(msg) => self.update_layout(msg),
            Message::Grip(msg) => self.update_grip(msg),
            Message::FramePulse(msg) => self.update_frame_pulse(msg),
            Message::BlockStatePick(msg) => self.update_block_state_pick(msg),
            Message::StatusBar(msg) => self.update_status_bar(msg),
            Message::ResolveOneParametricConflict => {
                self.resolve_one_parametric_conflict();
                Task::none()
            }
            Message::PolarCustom(msg) => self.update_polar_custom(msg),
            Message::ScaleManager(msg) => self.update_scale_manager(msg),
            Message::AnnoObject(msg) => self.update_anno_object(msg),
            Message::Prop(msg) => self.update_prop(msg),
            Message::ScaleRename(msg) => self.update_scale_rename(msg),
            Message::SelectionCycle(msg) => self.update_selection_cycle(msg),
            Message::Selection(msg) => self.update_selection(msg),
            Message::DrawingUnits(msg) => self.update_drawing_units(msg),
            Message::PartsList(msg) => self.on_parts_list(msg),
            Message::PlanSheets(msg) => self.on_plan_sheets(msg),
            Message::ToleranceDialog(msg) => self.update_tolerance_dialog(msg),
            // ── Drafting Settings Dialog ──────────────────────────────────
            Message::Drafting(msg) => self.update_drafting(msg),
            Message::AutoConstrain(msg) => self.update_auto_constrain(msg),
            Message::DropdownSelectItem { dropdown_id, cmd } => self.pick_dropdown_item(dropdown_id, cmd),

            Message::SelectionEdit(msg) => self.update_selection_edit(msg),
            Message::SetModifiers { shift, ctrl, alt } => self.set_modifier_keys(shift, ctrl, alt),

            Message::MText(msg) => self.update_mtext(msg),
            Message::TextInline(msg) => self.update_text_inline(msg),
            Message::Clipboard(msg) => self.update_clipboard(msg),
            Message::Find(message) => self.on_find_message(message),
            Message::Overkill(msg) => self.update_overkill(msg),
            Message::ArrayClassic(msg) => self.update_array_classic(msg),
            Message::ConformSurface(msg) => self.update_conform_surface(msg),
            Message::CompositeSurface(msg) => self.update_composite_surface(msg),
            Message::SurfaceElevations(msg) => self.update_surface_elevations(msg),
            Message::ShrinkWrap(msg) => self.update_shrink_wrap(msg),
            Message::SurfaceOffset(msg) => self.update_surface_offset(msg),
            Message::ArchStyles(msg) => self.update_arch_styles(msg),
            Message::CutFillMap(msg) => self.update_cutfill_map(msg),
            Message::ChangeElevation(msg) => self.update_change_elevation(msg),
            Message::CorridorProperties(msg) => self.update_corridor_properties(msg),
            Message::CorridorSection(msg) => self.update_corridor_section(msg),
            Message::SectionVolumes(msg) => self.update_section_volumes(msg),
            Message::SectionSheets(msg) => self.update_section_sheets(msg),
            Message::ConformString(msg) => self.update_conform_string(msg),
            Message::ExtendGrade(msg) => self.update_extend_grade(msg),
            Message::AlignmentReport(msg) => self.update_alignment_report(msg),
            Message::ConformDrainage(msg) => self.update_conform_drainage(msg),
            Message::McExport(msg) => self.update_mc_export(msg),
            Message::ConformPoint(msg) => self.update_conform_point(msg),
            Message::ContextMenu(msg) => self.update_context_menu_msg(msg),
            // Quad cursor menu interactions and display options
            // (docs/quad-menu.md); the glue lives next to the context-menu
            // router it mirrors.
            Message::Quad(quad) => self.on_quad_msg(quad),
            Message::Rollover(msg) => self.on_rollover(msg),
            Message::QuadOption(option) => self.on_quad_option(option),

            Message::QSelect(msg) => self.update_quick_select(msg),

            Message::FilterDialog(msg) => self.on_filter_message(msg),

            // ── Properties panel messages ─────────────────────────────────

            Message::BlockEdit(msg) => self.update_block_edit(msg),
            // ── Layout Manager Panel ──────────────────────────────────────────
            Message::LayoutManager(msg) => self.update_layout_manager(msg),

            Message::Shortcut(msg) => self.update_shortcut(msg),
            // ── Command Alias Editor (ALIASEDIT) ──────────────────────────────
            Message::Alias(msg) => self.update_alias(msg),
            Message::HatchPanel(msg) => self.on_hatch_panel(msg),
            Message::Cui(msg) => self.update_cui(msg),
            Message::Toolbars(msg) => self.update_toolbars(msg),
            // ── Named Parameters (PARAMETERS) ─────────────────────────────────
            Message::NamedParameters(msg) => self.update_named_parameters(msg),
            Message::BlockCycle(msg) => self.update_block_cycle(msg),
            Message::BlockActionBar(msg) => self.update_block_action_bar(msg),
            Message::VisualStyles(msg) => self.update_visual_styles(msg),
            Message::BlockEditorSettings(msg) => self.update_block_editor_settings(msg),
            // ── Parameters / Constraints sections embedded in the
            // Properties panel ──────────────────────────────────────────────
            // ── Options / About windows ───────────────────────────────────
            Message::Options(msg) => self.update_options(msg),












            Message::TitleBar(msg) => self.on_title_bar(msg),

            Message::Interface(msg) => self.on_interface(msg),









            // Typed into freely; only committed when it parses, so clearing
            // the field to retype does not drop the wheel to its minimum.
            // This is the surface that reaches past the range the system
            // variable has.






            // The sign carries on/off and the magnitude the mode, so switching
            // off and back on has to return to the mode that was chosen — the
            // same convention the status-bar pill uses when it negates.

            Message::About(msg) => self.update_about(msg),
            // ✕ on the outdated extraction table window leaves every table
            // as it is; the event goes on.
            Message::CloseModal
                if self.active_modal == Some(super::super::ModalKind::ExtractionOutdated) =>
            {
                self.on_extraction_outdated(
                    crate::ui::window::extraction_outdated::OutdatedChoice::SkipAll,
                )
            }
            // ✕ or Esc on the floating FILTER, Quick Select and Import
            // layers windows close them as their Cancel does.
            Message::CloseModal
                if self.active_modal == Some(super::super::ModalKind::Filter) =>
            {
                self.on_filter_message(crate::app::filter_dialog::FilterMsg::Close)
            }
            Message::CloseModal
                if self.active_modal == Some(super::super::ModalKind::QuickSelect) =>
            {
                self.update(Message::QSelect(QSelectMsg::Close))
            }
            Message::CloseModal
                if self.active_modal == Some(super::super::ModalKind::LayerImport) =>
            {
                self.update(Message::LayerImport(
                    crate::app::layer_import::LayerImportMsg::Close,
                ))
            }
            // Customize closed by Esc or ✕: asks first when it has edits
            // not applied.
            Message::CloseModal
                if self.active_modal == Some(super::super::ModalKind::Cui)
                    && self.cui_editor.is_some() =>
            {
                self.update_cui_editor(crate::ui::window::cui_editor::Msg::Close)
            }
            Message::CloseModal => self.close_open_modal(),
            Message::Recovery(msg) => self.update_recovery(msg),
            Message::Attr(msg) => self.update_attr(msg),
            Message::ToolWindow(kind, inner) => self.update_tool_window(kind, inner),
            Message::ToolWindowTask(kind, inner) => self.on_tool_window_task(kind, *inner),
            Message::ToolWindowFrame(msg) => self.update_tool_window_frame(msg),
            Message::Modal(msg) => self.update_modal(msg),
            Message::PointStyle(msg) => self.update_point_style(msg),
            Message::History(msg) => self.update_history(msg),
            Message::Noop => Task::none(),
            Message::UnsavedDialog(msg) => self.update_unsaved_dialog(msg),
            Message::BlockSaveAs(msg) => self.update_block_save_as(msg),
            Message::BlockWindows(msg) => self.update_block_windows(msg),
            Message::Parameters(msg) => self.update_parameters(msg),
            Message::Rename(msg) => self.on_rename_dialog(msg),
            Message::DesignCenter(msg) => self.on_design_center(msg),
            Message::Purge(msg) => self.on_purge_dialog(msg),
            Message::DwgProps(msg) => self.on_drawing_properties(msg),
            Message::GeographicLocation(msg) => self.on_geographic_location(msg),
            Message::ReviewNote(msg) => self.on_review_note(msg),
            Message::SelectSimilarSettings(msg) => self.update_select_similar_settings(msg),
            Message::SaveWarning(msg) => self.update_save_warning(msg),
            Message::AutoSave => self.on_autosave(),

            Message::ThumbnailCapture(msg) => self.update_thumbnail_capture(msg),
            // A service manager stopping the program (a container closing at
            // logout): unsaved work goes to the recovery copies, which are
            // kept, and the program leaves once they are written.
            #[cfg(not(target_arch = "wasm32"))]
            Message::Terminate => self.terminate(),

            Message::ExternalChange(msg) => self.update_external_change(msg),
            Message::Update(msg) => self.update_app_update(msg),
            Message::FileAssociation(msg) => self.update_file_association(msg),
            Message::Plot(msg) => self.update_plot(msg),
            Message::BlockPalette(m) => self.on_block_palette(m),
            Message::ToolPalettes(m) => self.on_tool_palettes(m),
            Message::GraphicAttributes(m) => self.on_graphic_attributes(m),
            Message::Dock(m) => self.on_dock(m),
            Message::Print(msg) => self.update_print(msg),
            Message::MultiPlot(msg) => self.update_multiplot(msg),

            Message::TextStyle(msg) => self.update_text_style(msg),
            Message::StyleImport(msg) => self.update_style_imports(msg),
            Message::TextStyleCard(message) => self.on_text_style_card(message),
            Message::StyleRename(msg) => self.update_style_rename(msg),
            Message::StyleListScrolled(kind, view) => {
                self.style_manager.list_keys.entry(kind).or_default().view = Some(view);
                Task::none()
            }
            // ── TableStyle Dialog ─────────────────────────────────────────────
            Message::TableStyle(msg) => self.update_table_style(msg),

            Message::TableStyleCells(message) => self.on_table_style_cells(message),

            // ── MLineStyle Dialog ─────────────────────────────────────────────
            Message::Linetype(message) => self.on_linetype_message(message),
            Message::Ml(msg) => self.update_ml(msg),

            // ── MLeaderStyle Dialog ───────────────────────────────────────────
            Message::MLeader(msg) => self.update_m_leader(msg),
            Message::MLeaderStyleDlg(message) => self.on_mleader_style_dlg(message),

            // ── DimStyle Dialog ───────────────────────────────────────────────
            Message::DimStyleDlg(message) => self.on_dim_style_dlg(message),
            Message::ColorWindow(msg) => self.update_color_window(msg),
            Message::ColorPicker(msg) => self.update_color_picker(msg),
        }
    }

    /// Open file-picker dialog for XATTACH command (async).
    fn pick_xref_file() -> Task<Message> {
        // Web: the browser hands back bytes, not a path — read them,
        // register them name-keyed (so reloads and re-opens of the
        // host drawing re-resolve the xref in-session) and pre-parse
        // on the worker in one step. The returned name-only PathBuf
        // is what the native branch's `handle_path` yields there.
        #[cfg(target_arch = "wasm32")]
        {
            Task::perform(
                crate::io::pick_and_register_xref_web(),
                |v0| Message::AttachFile(AttachFileMsg::XAttachPickResult(v0)),
            )
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            Task::perform(
                async {
                    let handle = crate::sys::file_dialog()
                        .set_title(crate::t!("Select External Reference File").as_ref())
                        .add_filter(
                            crate::tr!("ifc2plan", "reference-files"),
                            &["dwg", "dxf", "bak", "ifc", "DWG", "DXF", "BAK", "IFC"],
                        )
                        .add_filter(crate::t!("DWG Files").as_ref(), &["dwg", "DWG"])
                        .add_filter(crate::t!("DXF Files").as_ref(), &["dxf", "DXF"])
                        .add_filter("IFC (*.ifc)", &["ifc", "IFC"])
                        .add_filter(crate::t!("Backup Files").as_ref(), &["bak", "BAK"])
                        .pick_file()
                        .await;
                    match handle {
                        Some(h) => Ok(crate::sys::handle_path(&h)),
                        None => Err("Cancelled".to_string()),
                    }
                },
                |v0| Message::AttachFile(AttachFileMsg::XAttachPickResult(v0)),
            )
        }
    }

    /// The same picker for one kind of drawing, by extension ("dwg" or "dxf").
    fn pick_xref_file_of_type(extension: &'static str) -> Task<Message> {
        Task::perform(
            async move {
                let (filter, extensions): (_, &[&str]) = match extension {
                    "dxf" => (crate::t!("DXF Files"), &["dxf", "DXF"]),
                    _ => (crate::t!("DWG Files"), &["dwg", "DWG"]),
                };
                let handle = crate::sys::file_dialog()
                    .set_title(crate::t!("Select External Reference File").as_ref())
                    .add_filter(filter.as_ref(), extensions)
                    .pick_file()
                    .await;
                match handle {
                    Some(h) => Ok(crate::sys::handle_path(&h)),
                    None => Err("Cancelled".to_string()),
                }
            },
            |v0| Message::AttachFile(AttachFileMsg::XAttachPickResult(v0)),
        )
    }

    /// The Quick Access Toolbar's lists and menus.
    fn update_ribbon_qat(&mut self, msg: crate::ui::ribbon::QatMsg) -> Task<Message> {
        let out = self.ribbon.on_qat(msg);
        if out.save {
            self.save_config();
            self.keep_qat_place();
        }
        if out.customize {
            return self
                .open_customize_at(crate::ui::window::cui_editor::Node::Qat);
        }
        out.run.map_or_else(Task::none, |run| self.update(run))
    }

    /// The command search box and its results.
    fn update_ribbon_search(&mut self, msg: crate::ui::ribbon::SearchMsg) -> Task<Message> {
        let out = self.ribbon.on_search(msg, iced::time::Instant::now());
        if out.save {
            self.save_config();
        }
        let mut tasks = Vec::new();
        if out.focus {
            tasks.push(iced::widget::operation::focus(iced::widget::Id::new(
                crate::ui::ribbon::SEARCH_INPUT_ID,
            )));
        }
        if let Some(y) = out.scroll_to {
            tasks.push(iced::widget::operation::scroll_to(
                crate::ui::ribbon::results_scroll_id(),
                iced::widget::scrollable::AbsoluteOffset { x: 0.0, y },
            ));
        }
        if let Some(run) = out.run {
            tasks.push(self.update(run));
        }
        Task::batch(tasks)
    }

    /// The ribbon's right-click menu.
    fn update_ribbon_menu(&mut self, msg: crate::ui::ribbon::RibbonMenuMsg) -> Task<Message> {
        use crate::ui::ribbon::RibbonMenuMsg;
        let follow = match &msg {
            RibbonMenuMsg::ShowMenuBar(shown) => Some(Message::Options(OptionsMsg::MenuBarChanged(*shown))),
            RibbonMenuMsg::ShowRibbon(shown) => Some(Message::Ribbon(RibbonMsg::VisibleChanged(*shown))),
            RibbonMenuMsg::MyToolsToggle(command) => {
                Some(Message::Ribbon(RibbonMsg::MyToolsToggle(command.clone())))
            }
            RibbonMenuMsg::MyToolsControl(kind) => {
                Some(Message::Ribbon(RibbonMsg::MyToolsControl(*kind)))
            }
            RibbonMenuMsg::Customize(None) => Some(Message::Ribbon(RibbonMsg::CustomizeOpen)),
            _ => None,
        };
        if let RibbonMenuMsg::Customize(Some(tab)) = msg {
            self.ribbon.close_menu();
            return self.customize_ribbon_tab(tab);
        }
        let reset = matches!(msg, RibbonMenuMsg::Reset);
        if self.ribbon.on_menu(msg) {
            self.save_config();
            self.keep_qat_place();
            if reset {
                self.reset_panel_orders();
            }
        }
        follow.map_or_else(Task::none, Task::done)
    }

    /// User pressed on a detached document window's minimal header to drag it.
    #[cfg(not(target_arch = "wasm32"))]
    fn press_doc_window_bar(&mut self, tab_id: u64) -> Task<Message> {
        if self.windows.wayland_toplevel_drag {
            return self.start_wayland_doc_window_drag(tab_id);
        }
        self.doc_window_id(tab_id)
            .map(iced::window::drag)
            .unwrap_or_else(Task::none)
    }

    /// A message originating from a detached document window (identified by stable `DocumentTab.id`).
    #[cfg(not(target_arch = "wasm32"))]
    fn update_doc_window(&mut self, tab_id: u64, inner: Box<Message>) -> Task<Message> {
        let Some(tab_idx) = self.tabs.iter().position(|t| t.id == tab_id) else {
            return Task::none();
        };
        let passive = matches!(
            inner.as_ref(),
            Message::Viewport(
                ViewportMsg::Move(_) | ViewportMsg::Scroll(_) | ViewportMsg::Exit
            ) | Message::Pane(
                crate::ui::messages::PaneMsg::Move(..)
                    | crate::ui::messages::PaneMsg::Scroll(..)
            ) | Message::ViewCube(crate::ui::messages::ViewCubeMsg::CursorMoved(..))
        );
        if passive && tab_idx != self.active_tab {
            // Pointer motion over an inactive visible window only needs
            // to track cursor position for wheel-zoom anchoring — never
            // run full snap/hit-test passes or clobber the active
            // window's coalesced pointer state.
            if let Message::Viewport(ViewportMsg::Move(p)) = *inner {
                let mut sel = self.tabs[tab_idx].scene.selection.borrow_mut();
                sel.input.last_move_pos = Some(p);
                sel.input.pointer_away = false;
                return Task::none();
            }
            let prev_active = self.active_tab;
            self.active_tab = tab_idx;
            let task = self.update_inner(*inner);
            if prev_active < self.tabs.len() {
                self.active_tab = prev_active;
            }
            task
        } else {
            let activate = if tab_idx != self.active_tab {
                self.activate_tab_focus(tab_idx)
            } else {
                Task::none()
            };
            let inner_task = self.update_inner(*inner);
            Task::batch([activate, inner_task])
        }
    }

    /// A message from an open tool dialog's frame or window: it runs with
    /// that tool as the active modal (see `tool_windows`).
    fn update_tool_window(
        &mut self,
        kind: crate::ui::messages::ModalKind,
        inner: Box<Message>,
    ) -> Task<Message> {
        // Working in a dialog gives it the keyboard; its own layout
        // pass measuring it does not.
        if !matches!(*inner, Message::Modal(ModalMsg::ContentResized(_))) {
            self.windows.keyboard_tool = Some(kind);
        }
        self.on_tool_window_msg(kind, *inner)
    }

    /// The process was asked to stop (SIGTERM).
    #[cfg(not(target_arch = "wasm32"))]
    fn terminate(&mut self) -> Task<Message> {
        self.lifecycle.terminating = true;
        let task = self.on_autosave();
        if self.file_jobs.active_save_jobs.is_empty() {
            return self.leave_keeping_recovery();
        }
        task
    }

    /// Interaction inside the Select Color panel.
    fn update_color_picker(
        &mut self,
        msg: crate::ui::color_select::ColorPickerMsg,
    ) -> Task<Message> {
        let Some(picker) = self.colors.color_picker.as_mut() else {
            return Task::none();
        };
        match picker.update(msg) {
            Some(crate::ui::color_select::Outcome::Commit(color, name)) => {
                self.update(Message::ColorWindow(ColorWindowMsg::ColorWindowPick(color, name)))
            }
            Some(crate::ui::color_select::Outcome::LoadBook) => Task::perform(
                crate::ui::color_select::book::load_from_dialog(),
                |v0| Message::ColorWindow(ColorWindowMsg::ColorBookLoaded(v0)),
            ),
            Some(crate::ui::color_select::Outcome::Cancel) => {
                self.colors.color_picker = None;
                Task::none()
            }
            Some(crate::ui::color_select::Outcome::Screenshot) => {
                use crate::ui::color_select::{eyedropper::EyedropperMsg, ColorPickerMsg};
                match self.windows.main_window {
                    Some(id) => iced::window::screenshot(id).map(|shot| {
                        Message::ColorPicker(ColorPickerMsg::Eyedropper(
                            EyedropperMsg::Shot(shot),
                        ))
                    }),
                    // Nothing to capture: leave the eyedropper instead
                    // of waiting for a screenshot that never comes.
                    None => self.update(Message::ColorPicker(ColorPickerMsg::Cancel)),
                }
            }
            None => Task::none(),
        }
    }
}
