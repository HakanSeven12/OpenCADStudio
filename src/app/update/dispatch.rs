use super::*;
use crate::ui::window::xref_manager::XrefMsg;
use crate::ui::window::options::OptionsMsg;
use crate::ui::window::plot::PlotMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::window::plugin_dialog::PluginDialogMsg;
use crate::ui::window::auto_constrain_settings::AutoConstrainMsg;
use crate::ui::window::missing_fonts::MissingFontsMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::command_line::CommandHistoryMsg;
use crate::app::update::qselect::QSelectMsg;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::PaneMsg;
use crate::ui::messages::RecoveryMsg;
#[cfg(target_arch = "wasm32")]
use crate::ui::messages::WebMsg;
use crate::ui::messages::ModalMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::ExternalChangeMsg;
use crate::ui::messages::ToleranceDialogMsg;
use crate::ui::messages::BlockCycleMsg;
use crate::ui::messages::BlockActionBarMsg;
use crate::ui::messages::UpdateMsg;
use crate::ui::window::overkill::OverkillMsg;
use crate::ui::window::visual_styles::VisualStylesMsg;
use crate::ui::window::drawing_units::DrawingUnitsMsg;
use crate::ui::popup::cycle_popup::SelectionCycleMsg;
use crate::ui::style::scale_manager::ScaleRenameMsg;
use crate::ui::messages::UnsavedDialogMsg;
use crate::ui::messages::ThumbnailCaptureMsg;
use crate::ui::messages::FileAssociationMsg;
use crate::ui::messages::TextInlineMsg;
use crate::ui::messages::BlockSaveAsMsg;
use crate::ui::messages::SelectSimilarSettingsMsg;
use crate::ui::messages::PerfMsg;
use crate::ui::messages::PolarCustomMsg;
use crate::ui::messages::HistoryMsg;
use crate::ui::messages::ColorWindowMsg;
use crate::ui::messages::AttachFileMsg;
use crate::ui::messages::BlockStatePickMsg;
use crate::ui::messages::GestureMsg;
use crate::ui::messages::BlockWindowsMsg;
use crate::ui::messages::ContextMenuMsg;

impl OpenCADStudio {
    pub(in crate::app) fn update_inner(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::SpaceMouse(msg) => self.update_space_mouse(msg),
            Message::Gesture(GestureMsg::TrackpadPinch(magnification)) => self.on_pinch_zoom(magnification),
            Message::Gesture(GestureMsg::Touch(event)) => self.on_touch(event),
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
            Message::Pdf(msg) => self.update_pdf(msg),
            Message::AttachFile(AttachFileMsg::XAttachPick) => {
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
            Message::PointGroup(message) => self.on_point_group(message),
            Message::PointTool(message) => self.on_point_tool(message),
            Message::SurfaceDialog(message) => self.on_surface_dialog(message),
            Message::MTextDialog(message) => self.on_mtext_dialog(message),
            Message::HyperlinkDialog(message) => self.update_hyperlink_dialog(message),
            Message::Spell(message) => self.update_spell(message),
            Message::PdfShxDialog(message) => self.update_pdf_shx_dialog(message),
            Message::PcManager(message) => self.update_pc_manager(message),
            Message::Count(message) => self.on_count(message),
            Message::GeometryCleanup(message) => self.on_geometry_cleanup(message),
            Message::NamedSelections(message) => self.on_named_selections(message),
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
            Message::RibbonQat(msg) => {
                let out = self.ribbon.on_qat(msg);
                if out.save {
                    self.save_config();
                }
                let focus = if out.focus {
                    iced::widget::operation::focus(iced::widget::Id::new(
                        crate::ui::ribbon::QAT_PICKER_INPUT,
                    ))
                } else {
                    Task::none()
                };
                let run = out.run.map_or_else(Task::none, |run| self.update(run));
                Task::batch([focus, run])
            }
            Message::RibbonSlideOut(msg) => {
                if self.ribbon.on_slide_out(msg, iced::time::Instant::now()) {
                    self.save_config();
                }
                Task::none()
            }
            Message::RibbonSearch(msg) => {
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
            Message::MenuCommand(line) => {
                let sweep = self.sync_active_field_if_any();
                self.ribbon.close_dropdown();
                // As a typed command does: the application menu, the
                // drawing's context menu and the Isolate menu close.
                self.ribbon.close_app_menu();
                let i = self.active_tab;
                self.tabs[i].scene.selection.borrow_mut().menu.close();
                self.status_ui.isolate_popup_open = false;
                // A single word dispatches as a ribbon button does; a line
                // with answers runs its command and feeds them to its
                // prompts, leaving the command at its next one.
                let run = if line.split_whitespace().nth(1).is_some() {
                    self.run_command_line_streaming(&line, false)
                } else {
                    self.dispatch_ribbon_command(&line)
                };
                Task::batch([sweep, run])
            }
            Message::RibbonFloat(msg) => {
                self.ribbon.closed = self.prefs.ribbon_closed;
                if self.ribbon.on_float(msg, iced::time::Instant::now()) {
                    self.save_config();
                }
                Task::none()
            }
            Message::RibbonMenu(msg) => {
                use crate::ui::ribbon::RibbonMenuMsg;
                let follow = match &msg {
                    RibbonMenuMsg::ShowMenuBar(shown) => Some(Message::Options(OptionsMsg::MenuBarChanged(*shown))),
                    RibbonMenuMsg::ShowRibbon(shown) => Some(Message::Ribbon(RibbonMsg::VisibleChanged(*shown))),
                    _ => None,
                };
                if self.ribbon.on_menu(msg) {
                    self.save_config();
                }
                follow.map_or_else(Task::none, Task::done)
            }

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
            Message::CommandInput(s) => {
                // Space submits (acts like Enter) so a command advances
                // token-by-token, matching CAD convention. A leading `>` switches
                // to literal-space mode so an argument containing spaces (a text
                // string, a path, `UCS Z 90` as one line) can be typed; the `>`
                // is stripped on submit. (Unfocused Space repeats the last
                // command via CommandSpace.)
                // Preserve command-entry input exactly. Active single-token
                // prompt keywords keep their established uppercase behavior;
                // `CommandLine::submit` uppercases only the command verb.
                let text_with_spaces = self.is_free_text_active();
                // Pasted rows (a column of points copied from a spreadsheet)
                // are entries one after another, and a tab separates X from
                // Y: the same as spaces and commas typed here.
                let s = if text_with_spaces || !s.contains(['\r', '\n', '\t']) {
                    s
                } else {
                    s.replace("\r\n", " ")
                        .replace(['\r', '\n'], " ")
                        .replace('\t', ",")
                };
                let active_prompt = self.tabs[self.active_tab].active_cmd.is_some();
                let literal = self.command_line.literal_spaces || s.starts_with('>');
                let s = if active_prompt && !text_with_spaces && !literal {
                    s.to_uppercase()
                } else {
                    s
                };
                // A space submits (acts like Enter). The whole value is handed to
                // the submit path, which tokenises multi-token lines — so a typed
                // token, a pasted `LINE 0,0 10,10`, or API-fed text all run their
                // spaces as step separators. A leading `>` keeps spaces literal,
                // as does an active free-form text prompt.
                let sweep = self.sync_active_field_if_any();
                if !text_with_spaces
                    && !self.command_line.literal_spaces
                    && !s.starts_with('>')
                    && s.contains(' ')
                {
                    self.command_line.input = s;
                    return Task::batch(vec![sweep, self.on_command_submit()]);
                }
                let live_input = s.clone();
                self.command_line.input = live_input.clone();
                let i = self.active_tab;
                if self.prefs.dyn_input
                    && self.tabs[i]
                        .active_grip
                        .as_ref()
                        .is_some_and(|grip| grip.mode.uses_scalar_dynamic_input())
                    && !self.tabs[i].dyn_fields.is_empty()
                {
                    let a = self.tabs[i]
                        .dyn_active
                        .min(self.tabs[i].dyn_fields.len() - 1);
                    self.tabs[i].dyn_fields[a].buffer =
                        (!live_input.is_empty()).then_some(live_input.clone());
                }
                self.command_line.autocomplete_cursor = None;
                self.command_line.cancel_history_navigation();
                // Live incremental search for INSERT/MINSERT: update picker on each keystroke
                // without requiring Enter. Performance-first: uses upper/lower caches
                // and partial sort (O(k)) so per-keystroke is <0.2ms even for 10k blocks.
                // Suggestion count is in direct relation to CLIPROMPTLINES (picker limit).
                {
                    let i = self.active_tab;
                    // Capture prompt/options while holding cmd borrow, then release before
                    // borrowing command_line to satisfy borrow checker.
                    let (should_update, opts, prompt, suggestions) =
                        if let Some(cmd) = self.tabs[i].active_cmd.as_mut() {
                            let changed = cmd.command_line_assist_mut().is_some_and(|c| c.on_live_input(&live_input));
                            let suggestions = cmd.command_line_assist().map_or(Vec::new(), |c| c.text_suggestions(&live_input));
                            if changed {
                                (true, cmd.options(), cmd.prompt(), suggestions)
                            } else {
                                (false, Vec::new(), String::new(), suggestions)
                            }
                        } else {
                            (false, Vec::new(), String::new(), Vec::new())
                        };

                    self.command_line.set_contextual_suggestions(suggestions);
                    self.refresh_content_suggestions();

                    if should_update {
                        self.command_line.set_step_options(opts);
                        // Update pinned prompt text live without pushing new history entry
                        // (avoids flooding history with one entry per keystroke).
                        if let Some(last) = self.command_line.history.last_mut() {
                            if last.pinned {
                                last.text = prompt;
                            }
                        }
                    }
                }
                Task::batch(vec![sweep, Task::none()])
            }






            Message::Space(msg) => self.update_space(msg),
            Message::CommandHistory(msg) => self.update_command_history(msg),
            Message::CommandLine(msg) => self.update_command_line(msg),

            Message::ArrowKeyPressed {
                direction,
                shortcut,
                extend_selection,
            } => {
                // ↑/↓ step through the command search's results.
                if self.ribbon.search_results_open()
                    && matches!(direction, ArrowKey::Up | ArrowKey::Down)
                {
                    let down = matches!(direction, ArrowKey::Down);
                    let step = crate::ui::ribbon::SearchMsg::Move(down);
                    return self.update(Message::RibbonSearch(step));
                }
                if self.table_edit_ui.table_cell_editor.is_some() && !extend_selection {
                    let ed = self.mtext_editor.as_ref().unwrap();
                    match direction {
                        ArrowKey::Up => return self.table_editor_step(-1, 0, false),
                        ArrowKey::Down => return self.table_editor_step(1, 0, false),
                        ArrowKey::Left if ed.caret == 0 => {
                            return self.table_editor_step(0, -1, false)
                        }
                        ArrowKey::Right if ed.caret == self.mtext_vis_count() => {
                            return self.table_editor_step(0, 1, false)
                        }
                        _ => {}
                    }
                }
                if self.mtext_editor.is_some() {
                    match direction {
                        ArrowKey::Left => self.mtext_caret_move(-1, extend_selection),
                        ArrowKey::Right => self.mtext_caret_move(1, extend_selection),
                        ArrowKey::Up => self.mtext_caret_move_vertical(1, extend_selection),
                        ArrowKey::Down => self.mtext_caret_move_vertical(-1, extend_selection),
                    }
                    Task::none()
                } else {
                    match direction {
                        ArrowKey::Up => self.update(Message::CommandHistory(CommandHistoryMsg::Prev)),
                        ArrowKey::Down => self.update(Message::CommandHistory(CommandHistoryMsg::Next)),
                        ArrowKey::Left | ArrowKey::Right => self.run_shortcut(&shortcut),
                    }
                }
            }


            Message::Perf(PerfMsg::Copy) => {
                let text = crate::perf::snapshot_text();
                if text.is_empty() {
                    Task::none()
                } else {
                    crate::sys::clipboard_write(text)
                }
            }

            Message::Perf(PerfMsg::Clear) => {
                crate::perf::clear();
                Task::none()
            }

            Message::Command(cmd) => {
                // A command picked from the application menu closes it.
                self.ribbon.close_app_menu();
                // Close viewport context menu if open.
                let i = self.active_tab;
                self.tabs[i].scene.selection.borrow_mut().menu.close();
                // Any command also dismisses the Isolate action menu.
                self.status_ui.isolate_popup_open = false;
                // "Pick window" (PLOTWINDOW) from Page Setup needs the backdrop
                // gone so the viewport pick lands; every other command leaves an
                // open modal (and its staged edits) untouched.
                if cmd.trim().eq_ignore_ascii_case("PLOTWINDOW")
                    || cmd.trim().eq_ignore_ascii_case("PW")
                {
                    self.close_active_modal();
                }
                self.dispatch_command(&cmd)
            }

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
            // A multi-finger gesture owns the pointer while it runs.
            Message::Viewport(ViewportMsg::Move(_))
            | Message::Viewport(ViewportMsg::LeftPressAt(_))
            | Message::Viewport(ViewportMsg::LeftPress)
            | Message::Viewport(ViewportMsg::LeftRelease)
            | Message::Pane(PaneMsg::Move(..))
            | Message::Pane(PaneMsg::Press(_))
            | Message::Pane(PaneMsg::PressAt(..))
            | Message::Pane(PaneMsg::Release(_))
                if self.nav_input.touch.active() =>
            {
                Task::none()
            }

            // The navigation style may take a left or right press (and its
            // release) for a view drag; otherwise it runs its normal path.
            message @ (Message::Viewport(ViewportMsg::LeftPressAt(_))
            | Message::Viewport(ViewportMsg::LeftPress)
            | Message::Pane(PaneMsg::Press(_))
            | Message::Pane(PaneMsg::PressAt(..)))
                if !self.nav_input.nav_replay =>
            {
                match self.nav_press(true, &message) {
                    Some(task) => task,
                    None => self.update_navigation_passthrough(message),
                }
            }
            message @ (Message::Viewport(ViewportMsg::LeftRelease) | Message::Pane(PaneMsg::Release(_)))
                if !self.nav_input.nav_replay =>
            {
                match self.nav_release(true) {
                    Some(task) => task,
                    None => self.update_navigation_passthrough(message),
                }
            }
            Message::Viewport(ViewportMsg::RightPress) if !self.nav_input.nav_replay => {
                match self.nav_press(false, &Message::Viewport(ViewportMsg::RightPress)) {
                    Some(task) => task,
                    None => self.update_navigation_passthrough(Message::Viewport(ViewportMsg::RightPress)),
                }
            }
            Message::Viewport(ViewportMsg::RightRelease) if !self.nav_input.nav_replay => match self.nav_release(false) {
                Some(task) => task,
                None => self.update_navigation_passthrough(Message::Viewport(ViewportMsg::RightRelease)),
            },

            Message::Viewport(ViewportMsg::Move(p)) => self.on_pointer_move_coalesced(p),

            Message::Viewport(ViewportMsg::Exit) => self.on_viewport_exit(),

            // ── Per-pane Model viewport ───────────────────────────────────
            Message::Pane(PaneMsg::Resized(ev)) => self.on_pane_resized(ev),
            Message::Pane(PaneMsg::Clicked(pane)) => self.on_pane_clicked(pane),
            Message::Pane(PaneMsg::Dragged(ev)) => self.on_pane_dragged(ev),
            Message::Pane(PaneMsg::Move(idx, local)) => {
                if self.colors.color_picker.is_some() {
                    return Task::none();
                }
                let p = self.pane_canvas_point(idx, local);
                // While dragging a pane, just track the cursor (no focus swap or
                // snap) so the drop target reads cleanly.
                if self.layout_ui.pane_move_from.is_some() {
                    let mut sel = self.tabs[self.active_tab].scene.selection.borrow_mut();
                    sel.input.last_move_pos = Some(p);
                    sel.input.pointer_away = false;
                    return Task::none();
                }
                self.focus_model_pane(idx);
                self.on_pointer_move_coalesced(p)
            }
            Message::Viewport(ViewportMsg::HighlightToggle) => {
                let on = !self.theme.model_space.viewport_hover_highlight;
                self.theme.model_space.viewport_hover_highlight = on;
                self.command_line
                    .push_info(&format!("VPHIGHLIGHT = {}", on as u8));
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::Viewport(ViewportMsg::HighlightOpacity(op)) => {
                let op = op.min(100);
                if op != self.theme.model_space.viewport_hover_opacity {
                    self.theme.model_space.viewport_hover_opacity = op;
                    // No echo: a wheel spin is many steps, and the chip's
                    // tooltip and the outline itself show the value.
                    self.persist_settings_if_changed();
                }
                Task::none()
            }
            Message::Viewport(ViewportMsg::OutlineSwitchHover(on)) => {
                self.outline_switch_hover = on;
                Task::none()
            }
            Message::Pane(PaneMsg::MoveStart) => {
                let i = self.active_tab;
                self.layout_ui.pane_move_from = Some(self.tabs[i].scene.view_state.active_model_tile.get());
                Task::none()
            }
            Message::Pane(PaneMsg::PressAt(idx, local)) => {
                self.layout_ui.pane_move_from = None;
                self.focus_model_pane(idx);
                let position = self.pane_canvas_point(idx, local);
                self.update(Message::Viewport(ViewportMsg::LeftPressAt(position)))
            }
            Message::Pane(PaneMsg::Press(idx)) => {
                // A click-away into the drawing area re-syncs the active-row
                // highlight against real focus before the pick runs.
                // The press takes the focus from a Properties field: what was typed
                // there is applied before the pick can change the selection.
                let applied = self.commit_active_prop_field();
                let sweep = Task::batch([applied, self.sync_active_field_if_any()]);
                // A fresh press ends any stale (un-dropped) pane move.
                self.layout_ui.pane_move_from = None;
                self.focus_model_pane(idx);
                Task::batch(vec![sweep, self.on_viewport_left_press()])
            }
            Message::Pane(PaneMsg::Release(idx)) => {
                // Finishing a pane-move drag: swap the source pane with the one
                // released over, instead of the normal release handling.
                if let Some(from) = self.layout_ui.pane_move_from.take() {
                    let i = self.active_tab;
                    self.tabs[i].scene.swap_model_panes(from, idx);
                    self.tabs[i].scene.epochs.camera_generation += 1;
                    return Task::none();
                }
                self.focus_model_pane(idx);
                self.on_viewport_left_release()
            }
            Message::Pane(PaneMsg::RightPress(idx)) => {
                self.focus_model_pane(idx);
                self.update(Message::Viewport(ViewportMsg::RightPress))
            }
            Message::Pane(PaneMsg::RightRelease(idx)) => {
                self.focus_model_pane(idx);
                self.update(Message::Viewport(ViewportMsg::RightRelease))
            }
            Message::Pane(PaneMsg::MiddlePress(idx)) => {
                self.focus_model_pane(idx);
                self.update(Message::Viewport(ViewportMsg::MiddlePress))
            }
            Message::Pane(PaneMsg::MiddleRelease(idx)) => {
                self.focus_model_pane(idx);
                self.update(Message::Viewport(ViewportMsg::MiddleRelease))
            }
            Message::Pane(PaneMsg::Scroll(idx, d)) => {
                self.focus_model_pane(idx);
                self.update(Message::Viewport(ViewportMsg::Scroll(d)))
            }

            Message::Viewport(ViewportMsg::LeftPressAt(position)) => {
                // Use the pointer location captured by the actual button
                // event. The last hover can lag behind fast cursor motion,
                // particularly while expensive OSNAP/OTRACK previews run.
                self.snap_ui.snap_dwell = None;
                // Clicking the drawing ends the walk list's claim on the arrow
                // keys; the pallet stays open and keeps its selection.
                self.layer_walk_lost_focus();
                let tab = &self.tabs[self.active_tab];
                // Ordinary selection does not consume a snapped point. Running
                // ViewportMove here repeated the full snap/hover query at click
                // time, even though the selection handlers pick from the exact
                // screen position themselves. Keep command picks on the full
                // path unless they use the existing lightweight point-pick path.
                let plain_selection_press = tab.active_cmd.is_none()
                    && tab.active_grip.is_none()
                    && !tab.orbit_mode
                    && !tab.pan_mode
                    && !tab.zoom_dynamic_mode;
                // A point command resolves snapping and Dynamic UCS from this
                // exact press in on_viewport_left_release. Running a full move
                // pass first would repeat the dense-scene snap before the click.
                let press_move_started = crate::perf::enabled().then(Instant::now);
                let (moved, cursor_path) = if plain_selection_press {
                    self.set_cursor_for_press(position);
                    (Task::none(), "selection-projection")
                } else if self.command_picks_on_press()
                    && tab.active_cmd.as_ref().is_some_and(|command| {
                        !command.needs_entity_pick() && !command.object_point_pick().is_some_and(|c| c.needs_structure_point_pick())
                    })
                    && tab.active_grip.is_none()
                    && !tab.orbit_mode
                    && !tab.pan_mode
                    && !tab.zoom_dynamic_mode
                {
                    self.set_cursor_for_press(position);
                    (Task::none(), "point-projection")
                } else {
                    (self.on_viewport_move(position), "full-move")
                };
                let press_move_ms = crate::perf::elapsed_ms(press_move_started);
                if press_move_ms >= 1.0 {
                    crate::perf_record!(
                        "[perf] pointer-press-cursor path={cursor_path} total={press_move_ms:.1}ms"
                    );
                }
                self.palettes.graphic_attributes.open_menu = None;
                // The press takes the focus from a Properties field: what was typed
                // there is applied before the pick can change the selection.
                let applied = self.commit_active_prop_field();
                let sweep = Task::batch([applied, self.sync_active_field_if_any()]);
                Task::batch(vec![moved, sweep, self.on_viewport_left_press()])
            }

            Message::Viewport(ViewportMsg::LeftPress) => {
                self.palettes.graphic_attributes.open_menu = None;
                // The press takes the focus from a Properties field: what was typed
                // there is applied before the pick can change the selection.
                let applied = self.commit_active_prop_field();
                let sweep = Task::batch([applied, self.sync_active_field_if_any()]);
                Task::batch(vec![sweep, self.on_viewport_left_press()])
            }

            Message::Viewport(ViewportMsg::LeftRelease) => self.on_viewport_left_release(),
            Message::Viewport(ViewportMsg::LeftReleaseCaptured) => {
                // The press that closed a popup reached the viewport, its
                // release did not: without this the held press turns every
                // later move into a lasso that no click can end.
                let i = self.active_tab;
                let mut sel = self.tabs[i].scene.selection.borrow_mut();
                if sel.input.left_down {
                    sel.clear_left_selection_gesture();
                    drop(sel);
                    self.point_input.drag_move = None;
                }
                Task::none()
            }

            Message::Viewport(ViewportMsg::RightPress) => {
                self.palettes.graphic_attributes.open_menu = None;
                let i = self.active_tab;
                self.tabs[i].measurement.dismiss_result();
                self.ribbon.close_dropdown();
                // Shift/Ctrl+RMB run what the CUI binds to them (#3955); an
                // unbound Shift+RMB is still the one-shot snap override menu
                // at the cursor — a snap for just the next point (#337).
                if self.keys.shift_down || self.keys.ctrl_down {
                    let key = crate::app::shortcuts::normalize_key(&format!(
                        "{}{}RIGHTCLICK",
                        if self.keys.ctrl_down { "CTRL+" } else { "" },
                        if self.keys.shift_down { "SHIFT+" } else { "" },
                    ));
                    let action = self.shortcut_editor.shortcut_bindings.get(&key).cloned();
                    match action {
                        Some(action) => return self.run_action(&action),
                        None if self.keys.shift_down => return self.run_action("SNAPMENU"),
                        None => {}
                    }
                }
                let mut sel = self.tabs[i].scene.selection.borrow_mut();
                let Some(p) = sel.input.last_move_pos else {
                    return Task::none();
                };
                sel.menu.close();
                sel.input.right_down = true;
                sel.input.right_press_pos = Some(p);
                sel.input.right_press_time = Some(iced::time::Instant::now());
                sel.input.right_last_pos = Some(p);
                sel.input.right_dragging = false;
                Task::none()
            }

            Message::Viewport(ViewportMsg::RightRelease) => {
                let i = self.active_tab;
                let mut sel = self.tabs[i].scene.selection.borrow_mut();
                let Some(click_pos) = sel.input.last_move_pos else {
                    return Task::none();
                };
                if !sel.input.right_down {
                    return Task::none();
                }
                let was_click = !sel.input.right_dragging;
                // How long the button was held, for the time-sensitive mode.
                let held_ms = sel
                    .input
                    .right_press_time
                    .map_or(0, |t| t.elapsed().as_millis() as i32);
                sel.input.right_down = false;
                sel.input.right_press_pos = None;
                sel.input.right_press_time = None;
                sel.input.right_last_pos = None;
                sel.input.right_dragging = false;
                sel.orbit.pivot = None;
                if !was_click {
                    return Task::none();
                }
                // A command name (or option keyword / value) typed into the
                // command line but not yet entered runs on right-click, exactly
                // as pressing Enter would. Route through CommandFinalize — the
                // canonical Enter action — so the same MText / grip-popup guards
                // apply and a non-empty line is forwarded to the submit path.
                // Without this the typed text would be swallowed by the context
                // menu (when idle) or the Enter cycle. Every other right-click
                // behaviour below is unchanged and only applies when the command
                // line is empty. Pending text always runs and resets the Enter
                // cycle so the next right-click acts as Enter again.
                if !self.command_line.input.trim().is_empty() {
                    sel.input.right_click_entered = false;
                    drop(sel);
                    return self.update(Message::CommandLine(CommandLineMsg::Finalize));
                }
                // The Quad cursor menu, when it exists, owns the right-click
                // like commercial solutions do (docs/quad-menu.md §3.4): the
                // hovered default command launches, the Selection quad
                // replaces the legacy menu on a selection, the No Selection
                // quad appears in the void — and the legacy path below
                // answers everything else (a command running keeps it
                // entirely).
                drop(sel);
                if self.prefs.quad && self.tabs[i].active_cmd.is_none() {
                    // The takeover needs the press duration the time-sensitive
                    // modes use below: a quick click launches, a hold opens
                    // the No Selection quad (docs/quad-menu.md §3.4).
                    if let Some(task) = self.quad_right_click_takeover(click_pos, held_ms) {
                        return task;
                    }
                }
                let mut sel = self.tabs[i].scene.selection.borrow_mut();
                // A right-click. What it does is the user's choice (Options →
                // User Preferences, SHORTCUTMENU in commercial solutions):
                //  • Shortcut menu — always open the context menu, whose
                //    default row (Enter / Repeat) sits under the pointer.
                //  • Time-sensitive — a quick click is Enter while a command
                //    runs (repeat the last command when idle); a held click
                //    opens the menu.
                //  • Enter first — while a command is active the first
                //    right-click acts as Enter and a second consecutive one
                //    opens the menu; idle always opens the menu. Any other
                //    interaction — a left-click pick or a new command — resets
                //    that cycle so the next right-click is Enter again.
                let has_cmd = self.tabs[i].active_cmd.is_some();
                let open_menu = match self.prefs.right_click_mode {
                    super::super::settings::RightClickMode::ShortcutMenu => true,
                    super::super::settings::RightClickMode::TimeSensitive => {
                        held_ms >= self.prefs.right_click_hold_ms
                    }
                    super::super::settings::RightClickMode::EnterFirst => {
                        !(has_cmd && !sel.input.right_click_entered)
                    }
                };
                if !open_menu {
                    sel.input.right_click_entered = true;
                    drop(sel);
                    // CommandFinalize is Enter during a command and "repeat
                    // the last command" when idle — exactly the quick
                    // right-click.
                    return self.update(Message::CommandLine(CommandLineMsg::Finalize));
                }
                sel.input.right_click_entered = false;
                self.menus.menu_bar_popup = None;
                // A menu closed by a click elsewhere left its editor behind:
                // a new right-click opens the menu itself (#2619).
                self.menus.context_menu_editing = None;
                sel.menu.open(click_pos);
                drop(sel);
                // Take the keyboard away from the command-line field so keys
                // reach the menu through the global subscription; the field
                // is re-focused when the menu closes.
                self.unfocus_widgets()
            }

            Message::Viewport(ViewportMsg::MiddlePress) => {
                self.palettes.graphic_attributes.open_menu = None;
                let i = self.active_tab;
                self.nav_resync_held();
                self.nav_input.nav_held.middle = true;
                self.nav_input.nav_drag_by_button = false;
                self.nav_input.nav_middle_press = self.tabs[i].scene.selection.borrow().input.last_move_pos;
                self.on_viewport_middle_press()
            }

            Message::Viewport(ViewportMsg::MiddleRelease) => {
                self.nav_input.nav_held.middle = false;
                self.nav_input.nav_zoom_latched = false;
                let i = self.active_tab;
                // FreeCAD CAD: once the right button is down the orbit goes
                // on without the middle one.
                if self.nav_input.nav_claimed.right
                    && self
                        .prefs.navigation_style
                        .action(
                            self.nav_input.nav_held,
                            self.keys.shift_down,
                            self.keys.ctrl_down,
                            self.keys.alt_down,
                            true,
                        )
                        .is_some()
                {
                    self.nav_input.nav_drag_by_button = true;
                    return Task::none();
                }
                let at = self.tabs[i].scene.selection.borrow().input.last_move_pos;
                let click = matches!(
                    (self.nav_input.nav_middle_press.take(), at),
                    (Some(from), Some(at)) if (at.x - from.x).hypot(at.y - from.y) < 3.0
                );
                if click && self.prefs.navigation_style.middle_click_recenters() {
                    if let Some(at) = at {
                        self.nav_recenter_at(i, at);
                    }
                }
                let mut sel = self.tabs[i].scene.selection.borrow_mut();
                sel.input.middle_down = false;
                sel.input.middle_last_pos = None;
                // End of a Shift+MMB orbit — drop the captured pivot so the next
                // gesture recomputes it against the current selection. (#229)
                sel.orbit.pivot = None;
                drop(sel);
                self.arm_hover_after_navigation(i);
                self.refresh_pointer_after_navigation(i)
            }

            Message::Viewport(ViewportMsg::Scroll(delta)) => self.on_viewport_scroll(delta),

            Message::Viewport(ViewportMsg::Click(viewport)) => self.on_viewport_click(viewport),

            Message::Layout(msg) => self.update_layout(msg),
            Message::Grip(msg) => self.update_grip(msg),
            Message::FramePulse(msg) => self.update_frame_pulse(msg),
            Message::BlockStatePick(BlockStatePickMsg::VisibilityPick(idx)) => {
                if let Some(popup) = self.block_dialogs.visibility_popup.take() {
                    self.apply_visibility_state(popup.insert_handle, idx);
                }
                Task::none()
            }
            Message::BlockStatePick(BlockStatePickMsg::TestVisibilityPick(idx)) => {
                let i = self.active_tab;
                if let Some(insert) = self.tabs[i].block_test.as_ref().map(|test| test.insert) {
                    self.apply_visibility_state(insert, idx);
                    self.finish_pending_history(i);
                    self.refresh_properties();
                }
                Task::none()
            }
            Message::BlockStatePick(BlockStatePickMsg::TestLookupPick(idx)) => {
                let i = self.active_tab;
                let Some((insert, baseline)) = self.tabs[i]
                    .block_test
                    .as_ref()
                    .map(|test| (test.insert, test.baseline.clone()))
                else {
                    return Task::none();
                };
                if self.reject_locked_edit(i, insert) {
                    return Task::none();
                }
                let Some(value) = self
                    .test_block_widgets(i)
                    .and_then(|widgets| widgets.lookup)
                    .and_then(|widget| widget.items.get(idx).cloned())
                else {
                    return Task::none();
                };
                let result = crate::scene::block_lookup::evaluate_test_choice(
                    &self.tabs[i].scene.session.document,
                    baseline.as_ref(),
                    insert,
                    &value,
                );
                match result {
                    Ok(Some(staged)) => {
                        self.push_undo_snapshot(i, "Lookup value");
                        self.apply_action_document_and_bump(i, staged);
                        self.tabs[i].dirty = true;
                        self.finish_pending_history(i);
                        self.refresh_properties();
                    }
                    Ok(None) => {}
                    Err(error) => self.command_line.push_error(crate::t!(error).as_ref()),
                }
                Task::none()
            }
            Message::StatusBar(msg) => self.update_status_bar(msg),
            Message::ResolveOneParametricConflict => {
                self.resolve_one_parametric_conflict();
                Task::none()
            }
            Message::PolarCustom(PolarCustomMsg::Input(s)) => {
                self.status_ui.polar_custom_input = s;
                Task::none()
            }
            Message::PolarCustom(PolarCustomMsg::SubmitPolarCustom) => {
                // Accept any positive angle up to a full turn; ignore garbage.
                if let Ok(v) = self.status_ui.polar_custom_input.trim().parse::<f32>() {
                    if v > 0.0 && v <= 360.0 {
                        self.prefs.polar_increment_deg = v;
                        self.prefs.polar = true;
                        self.drafting_settings.ortho_mode = false;
                    }
                }
                self.status_ui.polar_custom_input.clear();
                self.status_ui.polar_popup_open = false;
                Task::none()
            }
            Message::Viewport(ViewportMsg::SyncViewportAnnotationScale) => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    if tab.scene.sync_viewport_annotation_scale() {
                        tab.dirty = true;
                    }
                }
                Task::none()
            }
            Message::ScaleManager(msg) => self.update_scale_manager(msg),
            Message::AnnoObject(msg) => self.update_anno_object(msg),
            Message::Prop(msg) => self.update_prop(msg),
            Message::ScaleRename(ScaleRenameMsg::Start(name)) => {
                // Double-click or Edit...: the card edits this scale.
                self.scale_list.scale_edit_adding = false;
                self.scale_list.scale_edit_error = None;
                self.scale_list.scale_manager_multi = vec![name.clone()];
                self.load_scale_editor(&name);
                self.scale_list.scale_rename_buf = name.clone();
                self.scale_list.scale_rename = Some(name);
                iced::widget::operation::focus(crate::ui::style::scale_manager::rename_input_id())
            }
            Message::ScaleRename(ScaleRenameMsg::Edit(s)) => {
                self.scale_list.scale_rename_buf = s;
                self.scale_list.scale_edit_error = None;
                Task::none()
            }
            Message::ScaleRename(ScaleRenameMsg::Commit) => {
                let i = self.active_tab;
                // Refusals as the reference words them: a missing name, a
                // name another scale has, then a ratio that is not positive.
                {
                    let name = self.scale_list.scale_rename_buf.trim().to_string();
                    let old = self.scale_list.scale_rename.clone().unwrap_or_default();
                    let units_open = self.scale_list.scale_edit_adding || !self.scale_units_locked(i, &old);
                    let number = |text: &str| text.trim().parse::<f64>().ok().filter(|v| *v > 0.0);
                    let refusal = if name.is_empty() {
                        Some(
                            crate::t!("No name specified for this scale.  Please enter a name.")
                                .into_owned(),
                        )
                    } else if !name.eq_ignore_ascii_case(&old)
                        && self.tabs[i].scene.session.scale_paper_drawing(&name).is_some()
                    {
                        Some(crate::tf!("{} already exists.", name).into_owned())
                    } else if units_open
                        && (number(&self.scale_list.scale_manager_paper_buf).is_none()
                            || number(&self.scale_list.scale_manager_drawing_buf).is_none())
                    {
                        Some(crate::t!("Invalid scale number.").into_owned())
                    } else {
                        None
                    };
                    if refusal.is_some() {
                        self.scale_list.scale_edit_error = refusal;
                        return Task::none();
                    }
                    self.scale_list.scale_edit_error = None;
                    if !units_open {
                        // Locked units: the stored ratio stays.
                        let selected = self.scale_list.scale_manager_selected.clone();
                        self.load_scale_editor(&selected);
                        self.scale_list.scale_rename_buf = name;
                    }
                }
                if self.scale_list.scale_edit_adding {
                    // Add: a unique name and a positive ratio make the scale.
                    let name = self.scale_list.scale_rename_buf.trim().to_string();
                    let paper = self.scale_list.scale_manager_paper_buf.trim().parse::<f64>().ok();
                    let drawing = self.scale_list.scale_manager_drawing_buf.trim().parse::<f64>().ok();
                    let (Some(paper), Some(drawing)) = (paper, drawing) else {
                        return Task::none();
                    };
                    if name.is_empty()
                        || paper <= 0.0
                        || drawing <= 0.0
                        || self.tabs[i].scene.session.scale_paper_drawing(&name).is_some()
                    {
                        return Task::none();
                    }
                    if self.tabs[i].scene.add_scale(&name, paper, drawing) {
                        self.scale_stage_mark();
                        self.scale_list.scale_edit_adding = false;
                        self.scale_list.scale_rename = None;
                        self.scale_list.scale_manager_multi = vec![name.clone()];
                        self.load_scale_editor(&name);
                    }
                    return Task::none();
                }
                // Edit: the ratio first, then the name.
                self.scale_apply_current();
                if let Some(old) = self.scale_list.scale_rename.take() {
                    let new = self.scale_list.scale_rename_buf.trim().to_string();
                    if !new.is_empty() && !new.eq_ignore_ascii_case(&old) {
                        let (paper, drawing) = self.tabs[i]
                            .scene
                            .session.scale_paper_drawing(&old)
                            .unwrap_or((1.0, 1.0));
                        // Only fall back to add_scale for a built-in fallback (no
                        // real object); never for a real scale whose rename was
                        // rejected (name collision) — that would duplicate it.
                        let ok = self.tabs[i].scene.edit_scale(&old, &new, paper, drawing)
                            || (self.tabs[i].scene.session.scale_paper_drawing(&old).is_none()
                                && self.tabs[i].scene.add_scale(&new, paper, drawing));
                        if ok {
                            if self.tabs[i]
                                .scene
                                .session.document
                                .header
                                .current_annotation_scale
                                .eq_ignore_ascii_case(&old)
                            {
                                self.tabs[i].scene.session.document.header.current_annotation_scale =
                                    new.clone();
                            }
                            if self.scale_list.scale_manager_selected.eq_ignore_ascii_case(&old) {
                                self.load_scale_editor(&new);
                            }
                            self.scale_stage_mark();
                        }
                    }
                }
                Task::none()
            }
            Message::SelectionCycle(SelectionCycleMsg::Select(handle)) => {
                let Some(cycle) = self.selection_ui.cycle_candidates.take() else {
                    return Task::none();
                };
                let i = self.active_tab;
                if cycle.tab_id != self.tabs[i].id || !cycle.handles.contains(&handle) {
                    return Task::none();
                }
                self.tabs[i].scene.set_hover_highlight(None);
                if let Some((shift, remove)) = cycle.modifiers {
                    if !self.commit_point_selection(i, handle, shift, remove) {
                        return Task::none();
                    }
                    self.quick_properties_anchor = cycle.point;
                    if self.tabs[i]
                        .active_cmd
                        .as_ref()
                        .is_some_and(|cmd| cmd.selection_gathering().map_or(false, |cap| cap.is_selection_gathering()))
                    {
                        let handles = self.tabs[i]
                            .scene
                            .selected_entities()
                            .into_iter()
                            .map(|(handle, _)| handle)
                            .collect();
                        return self
                            .feed_command(crate::command::StepInput::SelectionComplete(handles));
                    }
                } else {
                    self.tabs[i].scene.select_entity(handle, false);
                    self.tabs[i].scene.expand_selection_for_groups(&[handle]);
                    self.queue_properties_refresh(i);
                    self.quick_properties_anchor = cycle.point;
                }
                Task::none()
            }
            Message::SelectionCycle(SelectionCycleMsg::Hover(handle)) => {
                let i = self.active_tab;
                self.tabs[i].scene.set_hover_highlight(handle);
                Task::none()
            }
            Message::SelectionCycle(SelectionCycleMsg::HoverExit(handle)) => {
                // Only clear if another row hasn't already taken the highlight;
                // enter/exit can fire out of order when moving between rows.
                let i = self.active_tab;
                if self.tabs[i].scene.highlights.hover_highlight == Some(handle) {
                    self.tabs[i].scene.set_hover_highlight(None);
                }
                Task::none()
            }
            Message::SelectionCycle(SelectionCycleMsg::Cancel) => {
                self.selection_ui.cycle_candidates = None;
                self.tabs[self.active_tab].scene.set_hover_highlight(None);
                Task::none()
            }
            Message::Selection(msg) => self.update_selection(msg),
            Message::DrawingUnits(DrawingUnitsMsg::OpenDrawingUnits) => {
                self.status_ui.units_popup_open = false;
                let header = &self.tabs[self.active_tab].scene.session.document.header;
                self.dialogs.drawing_units = Some(crate::ui::window::drawing_units::State {
                    linear_format: header.linear_unit_format,
                    linear_precision: header.linear_unit_precision,
                    angular_format: header.angular_unit_format,
                    angular_precision: header.angular_unit_precision,
                    clockwise: header.angle_direction != 0,
                    base_angle: format!("{:.6}", header.angle_base.to_degrees())
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_string(),
                    insertion_units: header.insertion_units,
                });
                self.active_modal = Some(crate::app::ModalKind::DrawingUnits);
                Task::none()
            }
            Message::DrawingUnits(DrawingUnitsMsg::Field(field)) => {
                use crate::ui::window::drawing_units::Field;
                let Some(state) = self.dialogs.drawing_units.as_mut() else {
                    return Task::none();
                };
                match field {
                    Field::LinearFormat(v) => state.linear_format = v,
                    Field::LinearPrecision(v) => state.linear_precision = v,
                    Field::AngularFormat(v) => state.angular_format = v,
                    Field::AngularPrecision(v) => state.angular_precision = v,
                    Field::Clockwise(v) => state.clockwise = v,
                    // Kept as typed so a lone "-" or a trailing "." survives
                    // until the number it is becoming is finished.
                    Field::BaseAngle(v) => state.base_angle = v,
                    Field::InsertionUnits(v) => state.insertion_units = v,
                }
                Task::none()
            }
            Message::DrawingUnits(DrawingUnitsMsg::Apply) => {
                let Some(state) = self.dialogs.drawing_units.take() else {
                    self.active_modal = None;
                    return Task::none();
                };
                self.active_modal = None;
                let i = self.active_tab;
                self.push_undo_snapshot(i, "UNITS");
                let header = &mut self.tabs[i].scene.session.document.header;
                header.linear_unit_format = state.linear_format;
                header.linear_unit_precision = state.linear_precision;
                header.angular_unit_format = state.angular_format;
                header.angular_unit_precision = state.angular_precision;
                header.angle_direction = i16::from(state.clockwise);
                // A base angle that will not parse is a half-finished edit, not
                // an instruction to move zero — leave the drawing's own value.
                if let Ok(degrees) = state.base_angle.trim().parse::<f64>() {
                    header.angle_base = degrees.to_radians();
                }
                let units_before = header.insertion_units;
                header.insertion_units = state.insertion_units;
                self.tabs[i].scene.insertion_units_changed(units_before);
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                self.refresh_properties();
                crate::entities::common::set_unit_context(
                    crate::entities::common::UnitContext::from_header(
                        &self.tabs[i].scene.session.document.header,
                    ),
                );
                // Same relabel-only note as the status-bar unit menu: a new
                // unit with the geometry sitting still reads as a no-op. (#3683)
                if state.insertion_units != units_before {
                    let label = crate::modules::draw::units::label(state.insertion_units);
                    self.command_line.push_output(
                        crate::tf!(
                            "Drawing unit is now {label}. Geometry unchanged — use DWGUNITS to convert it."
                        )
                        .as_ref(),
                    );
                }
                Task::none()
            }
            Message::ToleranceDialog(ToleranceDialogMsg::Field(field)) => {
                if let Some(state) = self.dialogs.geometric_tolerance.as_mut() {
                    state.apply_field(field);
                }
                Task::none()
            }
            Message::ToleranceDialog(ToleranceDialogMsg::Toggle(toggle)) => {
                if let Some(state) = self.dialogs.geometric_tolerance.as_mut() {
                    state.apply_toggle(toggle);
                }
                Task::none()
            }
            Message::ToleranceDialog(ToleranceDialogMsg::Apply) => {
                self.apply_tolerance_dialog_edit();
                Task::none()
            }
            Message::ToleranceDialog(ToleranceDialogMsg::Ok) => {
                let editing = self
                    .dialogs.geometric_tolerance
                    .as_ref()
                    .and_then(|state| state.editing)
                    .is_some();
                if editing {
                    if self.apply_tolerance_dialog_edit() {
                        self.dialogs.geometric_tolerance = None;
                        self.active_modal = None;
                        self.reset_modal_geometry();
                    }
                } else {
                    self.begin_tolerance_placement();
                    self.reset_modal_geometry();
                }
                Task::none()
            }
            // ── Drafting Settings Dialog ──────────────────────────────────
            Message::Drafting(msg) => self.update_drafting(msg),
            Message::AutoConstrain(AutoConstrainMsg::SelectRow(index)) => {
                if index < self.prefs.auto_constrain.priority.len() {
                    self.auto_constrain.auto_constrain_selected_row = index;
                }
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::ToggleKind(kind)) => {
                if let Some(index) = self
                    .prefs.auto_constrain
                    .enabled
                    .iter()
                    .position(|candidate| *candidate == kind)
                {
                    self.prefs.auto_constrain.enabled.remove(index);
                } else {
                    self.prefs.auto_constrain.enabled.push(kind);
                }
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::MoveUp) => {
                let index = self.auto_constrain.auto_constrain_selected_row;
                if index > 0 && index < self.prefs.auto_constrain.priority.len() {
                    self.prefs.auto_constrain.priority.swap(index, index - 1);
                    self.auto_constrain.auto_constrain_selected_row -= 1;
                }
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::MoveDown) => {
                let index = self.auto_constrain.auto_constrain_selected_row;
                if index + 1 < self.prefs.auto_constrain.priority.len() {
                    self.prefs.auto_constrain.priority.swap(index, index + 1);
                    self.auto_constrain.auto_constrain_selected_row += 1;
                }
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::SelectAll) => {
                self.prefs.auto_constrain.enabled =
                    super::super::settings::AutoConstraintKind::ALL.to_vec();
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::ClearAll) => {
                self.prefs.auto_constrain.enabled.clear();
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::Reset) => {
                self.prefs.auto_constrain = super::super::settings::AutoConstrainSettings::default();
                self.auto_constrain.auto_constrain_selected_row = 0;
                self.auto_constrain.auto_constrain_distance_input =
                    format!("{}", self.prefs.auto_constrain.distance_tolerance);
                self.auto_constrain.auto_constrain_angle_input =
                    format!("{}", self.prefs.auto_constrain.angle_tolerance_deg);
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::ToggleTangentPoint) => {
                self.prefs.auto_constrain.tangent_must_share_point =
                    !self.prefs.auto_constrain.tangent_must_share_point;
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::TogglePerpendicularIntersection) => {
                self.prefs.auto_constrain.perpendicular_must_intersect =
                    !self.prefs.auto_constrain.perpendicular_must_intersect;
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::DistanceChanged(value)) => {
                self.auto_constrain.auto_constrain_distance_input = value;
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::AngleChanged(value)) => {
                self.auto_constrain.auto_constrain_angle_input = value;
                Task::none()
            }
            action @ (Message::AutoConstrain(AutoConstrainMsg::Apply) | Message::AutoConstrain(AutoConstrainMsg::Ok)) => {
                let distance = self.auto_constrain.auto_constrain_distance_input.trim().parse::<f64>();
                let angle = self.auto_constrain.auto_constrain_angle_input.trim().parse::<f64>();
                match (distance, angle) {
                    (Ok(distance), Ok(angle))
                        if distance.is_finite()
                            && distance >= 0.0
                            && angle.is_finite()
                            && angle >= 0.0 =>
                    {
                        self.prefs.auto_constrain.distance_tolerance = distance;
                        self.prefs.auto_constrain.angle_tolerance_deg = angle;
                        self.prefs.auto_constrain.sanitize();
                        self.auto_constrain.auto_constrain_saved = Some(self.prefs.auto_constrain.clone());
                        self.persist_settings_if_changed();
                        if matches!(action, Message::AutoConstrain(AutoConstrainMsg::Ok)) {
                            self.close_active_modal();
                        }
                    }
                    _ => self.command_line.push_error(
                        crate::t!("Distance and angle tolerances must be non-negative numbers.")
                            .as_ref(),
                    ),
                }
                Task::none()
            }
            Message::AutoConstrain(AutoConstrainMsg::Cancel) => {
                if let Some(saved) = self.auto_constrain.auto_constrain_saved.take() {
                    self.prefs.auto_constrain = saved;
                }
                self.close_active_modal();
                Task::none()
            }

            Message::DropdownSelectItem { dropdown_id, cmd } => {
                // A tool picked from a minimized ribbon's popup closes it.
                self.ribbon.close_popup();
                if self.tabs[self.active_tab].is_start {
                    self.ribbon.close_dropdown();
                    return Task::none();
                }
                // Save As is a secondary operation; the save face keeps BSAVE.
                let face = if dropdown_id == "BLOCK_SAVE" {
                    "BSAVE"
                } else {
                    cmd
                };
                self.ribbon.select_dropdown_item(dropdown_id, face);
                self.ribbon.activate_tool(cmd);
                self.dispatch_ribbon_command(cmd)
            }

            Message::SelectionEdit(msg) => self.update_selection_edit(msg),
            Message::SetModifiers { shift, ctrl, alt } => {
                self.keys.alt_down = alt;
                let ctrl_changed = self.keys.ctrl_down != ctrl;
                self.keys.shift_down = shift;
                self.keys.ctrl_down = ctrl;
                // Releasing Shift drops the hard axis lock immediately (#312)
                // — without this a lock could linger until the next move.
                if !shift {
                    self.keys.axis_lock_dir = None;
                    self.release_held_override();
                }
                // A live command may key its preview off Ctrl (arc-direction
                // flip). Rebuild it at the current cursor so the flip shows
                // without waiting for the next mouse move.
                let i = self.active_tab;
                if ctrl_changed
                    && ctrl
                    && self.tabs[i].active_cmd.is_none()
                    && self.tabs[i].active_grip.is_some()
                {
                    return self.cycle_grip_ctrl_mode();
                }
                if ctrl_changed && self.tabs[i].active_cmd.is_some() {
                    if ctrl
                        && self.tabs[i]
                            .active_cmd
                            .as_mut()
                            .is_some_and(|command| command.insert_placement_mut().is_some_and(|c| c.cycle_insertion_point()))
                    {
                        if let Some(command) = self.tabs[i].active_cmd.as_ref() {
                            self.command_line.push_info(&command.prompt());
                        }
                        self.refresh_active_cmd_preview(i);
                    }
                    let p = self.tabs[i].last_cursor_screen;
                    return Task::done(Message::Viewport(ViewportMsg::Move(p)));
                }
                Task::none()
            }

            Message::MText(msg) => self.update_mtext(msg),
            Message::TextInline(TextInlineMsg::Input(s)) => {
                if let Some(ed) = self.text_inline.as_mut() {
                    ed.value = s;
                }
                Task::none()
            }

            Message::Clipboard(msg) => self.update_clipboard(msg),
            Message::Find(message) => self.on_find_message(message),
            Message::Overkill(OverkillMsg::SettingsChanged(settings)) => {
                if let Some(state) = &mut self.dialogs.overkill_dialog {
                    state.settings = settings;
                }
                Task::none()
            }
            Message::Overkill(OverkillMsg::ToleranceChanged(value)) => {
                if let Some(state) = &mut self.dialogs.overkill_dialog {
                    state.tolerance = value;
                }
                Task::none()
            }
            Message::Overkill(OverkillMsg::Ok) => {
                let Some(settings) = self.dialogs.overkill_dialog.take().and_then(|s| s.parsed()) else {
                    return Task::none();
                };
                self.close_active_modal();
                self.dispatch_command(&settings.apply_command())
            }
            Message::TextInline(TextInlineMsg::PasteClip(text)) => {
                if let Some(text) = text.filter(|t| !t.is_empty()) {
                    // Single-line field: collapse newlines, append at the end.
                    let flat = text.replace(['\r', '\n'], " ");
                    if let Some(ed) = self.text_inline.as_mut() {
                        ed.value.push_str(&flat);
                    }
                }
                Task::none()
            }
            Message::TextInline(TextInlineMsg::Ok) => {
                let committed = self.text_inline_commit();
                self.post_editor_closed(committed)
            }

            Message::ContextMenu(ContextMenuMsg::Pick(action)) => self.on_context_menu_pick(action),
            Message::ContextMenu(ContextMenuMsg::SubmenuToggle(id)) => self.on_context_menu_submenu_toggle(id),
            Message::ContextMenu(ContextMenuMsg::Navigate(nav)) => self.on_context_menu_navigate(nav),

            // Quad cursor menu interactions and display options
            // (docs/quad-menu.md); the glue lives next to the context-menu
            // router it mirrors.
            Message::Quad(quad) => self.on_quad_msg(quad),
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
            Message::RibbonCustomize(msg) => self.on_ribbon_customize(msg),
            Message::ContextMenuEdit(msg) => self.on_context_menu_edit(msg),
            // ── Named Parameters (PARAMETERS) ─────────────────────────────────
            Message::NamedParameters(msg) => self.update_named_parameters(msg),
            Message::BlockCycle(BlockCycleMsg::Select(index)) => {
                if let Some(state) = self.block_dialogs.block_cycle_order.as_mut() {
                    if index < state.rows.len() {
                        state.selected = Some(index);
                    }
                }
                Task::none()
            }
            Message::BlockCycle(BlockCycleMsg::Enable(index, enabled)) => {
                if let Some(state) = self.block_dialogs.block_cycle_order.as_mut() {
                    if let Some(row) = state.rows.get_mut(index) {
                        row.enabled = enabled;
                        state.selected = Some(index);
                    }
                    state.error = None;
                }
                Task::none()
            }
            Message::BlockCycle(BlockCycleMsg::Move(index, up)) => {
                if let Some(state) = self.block_dialogs.block_cycle_order.as_mut() {
                    let target = if up {
                        index.checked_sub(1)
                    } else {
                        index.checked_add(1)
                    };
                    if let Some(target) = target
                        .filter(|target| *target < state.rows.len() && index < state.rows.len())
                    {
                        state.rows.swap(index, target);
                        state.selected = state.selected.map(|selected| {
                            if selected == index {
                                target
                            } else if selected == target {
                                index
                            } else {
                                selected
                            }
                        });
                        state.error = None;
                    }
                }
                Task::none()
            }
            Message::BlockCycle(BlockCycleMsg::Apply) => self.apply_block_cycle_order(),
            Message::BlockActionBar(BlockActionBarMsg::Select(handle)) => self.handle_action_bar(handle, false),
            Message::BlockActionBar(BlockActionBarMsg::Edit(handle)) => self.handle_action_bar(handle, true),
            Message::BlockActionBar(BlockActionBarMsg::Move(handle, offset)) => {
                self.move_action_bar(handle, offset);
                Task::none()
            }
            Message::BlockActionBar(BlockActionBarMsg::Hide(handle)) => {
                let i = self.active_tab;
                if self.action_bar_error().is_none()
                    && self.tabs[i].active_cmd.is_none()
                    && self.tabs[i]
                        .active_block_edit_session()
                        .is_some_and(|session| {
                            crate::scene::block_action_bars::groups(
                                &self.tabs[i].scene.session.document,
                                session.br_handle,
                            )
                            .iter()
                            .any(|group| group.parameter == handle)
                        })
                {
                    self.tabs[i].action_bars.hidden.insert(handle);
                }
                Task::none()
            }
            Message::VisualStyles(VisualStylesMsg::CreaseInput(value)) => {
                if let Some(crease) = &mut self.dialogs.visual_styles_crease {
                    *crease = value;
                }
                Task::none()
            }
            Message::VisualStyles(VisualStylesMsg::CreaseApply) => {
                let Some(value) = self.dialogs.visual_styles_crease.clone() else {
                    return Task::none();
                };
                let task =
                    self.run_one_command_line(&format!("SETVAR VSEDGESMOOTH {}", value.trim()));
                // A refused value goes back to the one in force.
                self.dialogs.visual_styles_crease = Some(self.theme.model_space.edge_smooth.to_string());
                task
            }
            Message::VisualStyles(VisualStylesMsg::OccludedEdges(on)) => {
                self.run_one_command_line(&format!("SETVAR VSOCCLUDEDEDGES {}", u8::from(on)))
            }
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
            Message::CloseModal => {
                // Cancel or ✕ in the multiple-material window of a 3D Studio
                // import stops the import at the asked mesh; the meshes
                // before it are converted off the UI thread.
                if self.active_modal == Some(super::super::ModalKind::TdsMaterial) {
                    if let Some(state) = self.dialogs.import_dialogs.tds_material.take() {
                        self.close_active_modal();
                        return self.stop_tds_import(state);
                    }
                }
                // The multileader style window's ✕ closes its topmost face.
                if self.active_modal == Some(super::super::ModalKind::MLeaderStyle)
                    && self.mleader_style_close_face()
                {
                    return Task::none();
                }
                if self.active_modal == Some(super::super::ModalKind::DimStyle)
                    && self.dim_style_close_face()
                {
                    return Task::none();
                }
                // The text style window's ✕ closes a card first, and asks
                // before dropping changes Apply has not written.
                if self.active_modal == Some(super::super::ModalKind::TextStyle)
                    && self.style_manager.style_parent_stage.is_none()
                {
                    if self.text_style_manager.textstyle_card.is_some() {
                        return self.on_text_style_card(
                            crate::ui::style::textstyle::CardMsg::NoticeClose,
                        );
                    }
                    if self.textstyle_modified() {
                        self.text_style_manager.textstyle_card = Some(crate::ui::style::textstyle::Card::Modified(
                            crate::ui::style::textstyle::Pending::Close,
                        ));
                        return Task::none();
                    }
                }
                if self.active_modal == Some(super::super::ModalKind::BlockLookup) {
                    self.block_dialogs.block_lookup = None;
                }
                if self.active_modal == Some(super::super::ModalKind::BlockPropertiesTable) {
                    self.block_dialogs.block_properties_table = None;
                }
                if self.active_modal == Some(super::super::ModalKind::BlockVisibility) {
                    self.block_dialogs.block_visibility = None;
                }
                // The Invalid Area dialog's ✕ undoes the boundary change, as its Cancel does.
                if self.active_modal == Some(super::super::ModalKind::CountInvalidArea) {
                    return self.update(Message::Count(
                        crate::ui::window::count_palette::CountMsg::InvalidUndo,
                    ));
                }
                if self.active_modal == Some(super::super::ModalKind::SheetSet) {
                    self.close_sheet_set_dialog();
                    return Task::none();
                }
                // The Background dialog returns to -VIEW's settings prompt.
                if self.active_modal == Some(super::super::ModalKind::ViewBackground) {
                    self.dialogs.view_background = None;
                    self.close_active_modal();
                    let i = self.active_tab;
                    return self.run_dash_view("SETTINGS", i);
                }
                if self.active_modal == Some(super::super::ModalKind::ImageAdjust) {
                    self.dialogs.image_adjust = None;
                }
                if self.active_modal == Some(super::super::ModalKind::PluginDialog) {
                    return self.update(Message::PluginDialog(PluginDialogMsg::Cancel));
                }
                if self.active_modal == Some(super::super::ModalKind::Field) {
                    self.close_field_dialog();
                    return Task::none();
                }
                // Closing the attribute manager is its Cancel: live changes
                // are taken back.
                if self.active_modal == Some(super::super::ModalKind::AttMan) {
                    return self.on_attman(crate::ui::window::attman_dialog::AttManMsg::Cancel);
                }
                if matches!(
                    self.active_modal,
                    Some(super::super::ModalKind::AttDef | super::super::ModalKind::AttDefEdit)
                ) {
                    self.attribute_dialogs.attdef_dialog = None;
                    let editing = self.attribute_dialogs.attdef_edit.take().is_some();
                    self.close_active_modal();
                    return if editing {
                        self.post_editor_closed(false)
                    } else {
                        Task::none()
                    };
                }
                if self.active_modal == Some(super::super::ModalKind::InsertAttributes) {
                    let i = self.active_tab;
                    // ATTEDIT's Cancel leaves the values as they were.
                    if self
                        .attribute_dialogs.insert_attr_dialog
                        .as_ref()
                        .is_some_and(|d| d.edit.is_some())
                    {
                        self.attribute_dialogs.insert_attr_dialog = None;
                        self.close_active_modal();
                        return Task::none();
                    }
                    if self.tabs[i]
                        .active_cmd
                        .as_ref()
                        .is_some_and(|c| c.attribute_request().is_some_and(|c| c.attreq_cancel_keeps_defaults()))
                    {
                        return self.keep_insert_attr_defaults();
                    }
                    self.cancel_insert_attr_dialog();
                    self.close_active_modal();
                    return Task::none();
                }
                if self.active_modal == Some(super::super::ModalKind::RefEdit) {
                    self.dialogs.refedit_dialog = None;
                }
                if self.active_modal == Some(super::super::ModalKind::PdfPassword) {
                    return self.cancel_pdf_password();
                }
                // Cancel returns to PDFSHXTEXT's selection prompt.
                if self.active_modal == Some(super::super::ModalKind::PdfShxSettings) {
                    self.pdf_dialogs.pdf_shx_dialog = None;
                    self.close_active_modal();
                    let i = self.active_tab;
                    self.start_pdf_shx_gather(i);
                    return self.focus_cmd_input();
                }
                // Cancelling the section settings drops the waiting extraction.
                if self.active_modal == Some(super::super::ModalKind::PcSection) {
                    crate::modules::insert::pc_extract::drop_job();
                    self.dialogs.pc_section = None;
                }
                if self.active_modal == Some(super::super::ModalKind::RecoveryPrompt) {
                    return self.update(Message::Recovery(RecoveryMsg::Decline));
                }
                // The title-bar X, Escape, and MCP `close_modal` action mean
                // the same thing as Skip for this prompt. Record that choice
                // so reopening the drawing does not immediately nag again.
                if self.active_modal == Some(super::super::ModalKind::MissingFonts) {
                    return self.update(Message::MissingFonts(MissingFontsMsg::Dismiss));
                }
                // The Options window's × and Esc behave like its Close button.
                if self.active_modal == Some(super::super::ModalKind::Options) {
                    return self.update(Message::Options(OptionsMsg::Close));
                }
                // Closing the crash-recovery prompt (✕ or Escape) DEFERS:
                // one stray keystroke must not delete the only recovery
                // copy, so the snapshot survives and is re-offered on the
                // next boot. Only the Discard button deletes.
                #[cfg(target_arch = "wasm32")]
                if self.active_modal == Some(super::super::ModalKind::AutosaveRestore) {
                    return self.update(Message::Web(WebMsg::AutosaveDefer));
                }
                // Closing the shortcut editor with un-applied rows needs an
                // explicit discard; a second close attempt (or the overlay's
                // Discard button) goes through.
                if self.active_modal == Some(super::super::ModalKind::Shortcuts)
                    && !self.shortcut_editor.shortcut_close_confirm
                    && self.shortcut_editor_dirty()
                {
                    self.shortcut_editor.shortcut_close_confirm = true;
                    return Task::none();
                }
                self.shortcut_editor.shortcut_close_confirm = false;
                if self.active_modal == Some(super::super::ModalKind::Aliases)
                    && !self.alias_editor.alias_close_confirm
                    && self.alias_editor_dirty()
                {
                    self.alias_editor.alias_close_confirm = true;
                    return Task::none();
                }
                self.alias_editor.alias_close_confirm = false;
                if self.active_modal == Some(super::super::ModalKind::DraftingSettings)
                    && !self.drafting_settings.drafting_settings_close_confirm
                    && self.drafting_settings_dirty()
                {
                    self.drafting_settings.drafting_settings_close_confirm = true;
                    return Task::none();
                }
                self.drafting_settings.drafting_settings_close_confirm = false;
                if self.active_modal == Some(super::super::ModalKind::AutoConstrainSettings) {
                    if let Some(saved) = self.auto_constrain.auto_constrain_saved.take() {
                        self.prefs.auto_constrain = saved;
                    }
                }
                let resume_open_queue = self.active_modal == Some(super::super::ModalKind::Recovery);
                self.close_active_modal();
                if resume_open_queue {
                    self.drain_pending_open()
                } else {
                    Task::none()
                }
            }
            Message::Recovery(msg) => self.update_recovery(msg),
            Message::Attr(msg) => self.update_attr(msg),
            Message::ToolWindow(kind, inner) => {
                // Working in a dialog gives it the keyboard; its own layout
                // pass measuring it does not.
                if !matches!(*inner, Message::Modal(ModalMsg::ContentResized(_))) {
                    self.windows.keyboard_tool = Some(kind);
                }
                self.on_tool_window_msg(kind, *inner)
            }
            Message::ToolWindowTask(kind, inner) => self.on_tool_window_task(kind, *inner),
            Message::ToolWindowFrame(msg) => self.update_tool_window_frame(msg),
            Message::Modal(msg) => self.update_modal(msg),
            Message::PointStyle(msg) => self.update_point_style(msg),
            Message::History(HistoryMsg::Undo) => {
                if self.table_edit_ui.table_cell_editor.is_some() {
                    self.mtext_undo();
                    return Task::none();
                }
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                // Mid-command Ctrl+Z: a drawing command steps itself back
                // (PLINE pops the last vertex) instead of the document undo
                // swallowing the whole in-progress object.
                let i = self.active_tab;
                let step = self.tabs[i]
                    .active_cmd
                    .as_mut()
                    .and_then(|c| c.on_undo_step());
                if let Some(r) = step {
                    return self.apply_cmd_result(r);
                }
                self.undo_active_tab();
                Task::none()
            }
            Message::History(HistoryMsg::Redo) => {
                if self.table_edit_ui.table_cell_editor.is_some() {
                    self.mtext_redo();
                    return Task::none();
                }
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                self.redo_active_tab();
                Task::none()
            }

            Message::History(HistoryMsg::UndoMany(steps)) => {
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                self.ribbon.close_dropdown();
                self.undo_steps(steps);
                Task::none()
            }

            Message::History(HistoryMsg::RedoMany(steps)) => {
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                self.ribbon.close_dropdown();
                self.redo_steps(steps);
                Task::none()
            }

            Message::Noop => Task::none(),
            // ── Unsaved-changes dialog ────────────────────────────────────
            Message::UnsavedDialog(UnsavedDialogMsg::Cancel) => {
                self.pending.pending_close = None;
                self.pending.pending_tab_closes.clear();
                self.close_unsaved_dialog_window()
            }

            Message::UnsavedDialog(UnsavedDialogMsg::Discard) => self.on_unsaved_dialog_discard(),

            Message::UnsavedDialog(UnsavedDialogMsg::Save) => self.on_unsaved_dialog_save(),
            Message::BlockSaveAs(BlockSaveAsMsg::Name(name)) => {
                let i = self.active_tab;
                let error = self.validate_block_save_as_name(i, &name).err();
                if let Some(state) = self.block_dialogs.block_save_as.as_mut() {
                    state.name = name;
                    state.error = error;
                }
                Task::none()
            }
            Message::BlockSaveAs(BlockSaveAsMsg::Apply) => self.apply_block_save_as_dialog(),
            Message::BlockWindows(BlockWindowsMsg::Visibility(action)) => self.handle_block_visibility(action),
            Message::BlockWindows(BlockWindowsMsg::Lookup(action)) => self.handle_block_lookup(action),
            Message::BlockWindows(BlockWindowsMsg::PropertiesTable(action)) => self.handle_block_properties_table(action),
            Message::Parameters(msg) => self.update_parameters(msg),
            Message::Rename(msg) => self.on_rename_dialog(msg),
            Message::DesignCenter(msg) => self.on_design_center(msg),
            Message::Purge(msg) => self.on_purge_dialog(msg),
            Message::DwgProps(msg) => self.on_drawing_properties(msg),
            Message::GeographicLocation(msg) => self.on_geographic_location(msg),
            Message::SelectSimilarSettings(SelectSimilarSettingsMsg::Toggle(bit)) => {
                if let Some(mode) = self.dialogs.select_similar_settings.as_mut() {
                    *mode ^= bit;
                }
                Task::none()
            }
            Message::SelectSimilarSettings(SelectSimilarSettingsMsg::Ok) => {
                if let Some(mode) = self.dialogs.select_similar_settings {
                    self.prefs.select_similar_mode = mode;
                    self.persist_settings_if_changed();
                }
                self.close_active_modal();
                Task::none()
            }
            Message::SaveWarning(msg) => self.update_save_warning(msg),
            Message::AutoSave => self.on_autosave(),

            Message::ThumbnailCapture(ThumbnailCaptureMsg::Frame) => self.on_thumbnail_capture_frame(),

            Message::ThumbnailCapture(ThumbnailCaptureMsg::Finished) => {
                self.thumbnail_capture_clean = false;
                Task::none()
            }

            // A service manager stopping the program (a container closing at
            // logout): unsaved work goes to the recovery copies, which are
            // kept, and the program leaves once they are written.
            #[cfg(not(target_arch = "wasm32"))]
            Message::Terminate => {
                self.lifecycle.terminating = true;
                let task = self.on_autosave();
                if self.file_jobs.active_save_jobs.is_empty() {
                    return self.leave_keeping_recovery();
                }
                task
            }

            #[cfg(not(target_arch = "wasm32"))]
            Message::ExternalChange(ExternalChangeMsg::Reload) => self.on_external_change_reload(),

            #[cfg(not(target_arch = "wasm32"))]
            Message::ExternalChange(ExternalChangeMsg::SaveAs) => self.on_external_change_save_as(),

            #[cfg(not(target_arch = "wasm32"))]
            Message::ExternalChange(ExternalChangeMsg::Overwrite) => self.on_external_change_overwrite(),

            #[cfg(not(target_arch = "wasm32"))]
            Message::ExternalChange(ExternalChangeMsg::Cancel) => {
                self.close_active_modal();
                Task::none()
            }

            // ── Page Setup ────────────────────────────────────────────────
            Message::Update(UpdateMsg::CheckResult(latest)) => {
                let Some(info) = latest else {
                    return Task::none();
                };
                self.lifecycle.update_notice_version = Some(info.version);
                self.lifecycle.update_notice_body = Some(info.body);
                self.pending.pending_startup_modals
                    .push_back(super::super::ModalKind::UpdateNotice);
                Task::none()
            }
            Message::Update(UpdateMsg::CheckManual(latest)) => {
                let Some(info) = latest else {
                    self.command_line.push_output(&crate::tr!(
                        "view",
                        "no-newer-release",
                        version = env!("OCS_APP_VERSION")
                    ));
                    return Task::none();
                };
                self.lifecycle.update_notice_version = Some(info.version);
                self.lifecycle.update_notice_body = Some(info.body);
                self.active_modal = Some(super::super::ModalKind::UpdateNotice);
                self.reset_modal_geometry();
                Task::none()
            }
            Message::Update(UpdateMsg::NoticeClose) => {
                self.close_active_modal();
                Task::none()
            }
            Message::Update(UpdateMsg::NoticeOpenRelease) => {
                let open =
                    crate::sys::open_url(crate::io::update_check::DOWNLOAD_PAGE, self.windows.main_window);
                self.close_active_modal();
                open
            }
            Message::FileAssociation(FileAssociationMsg::Yes) => {
                self.prefs.file_assoc_enabled = true;
                self.mark_assoc_prompted();
                self.close_active_modal();
                // set_default_app registers the handler first, then makes us the
                // default — boot no longer does this automatically.
                Task::perform(
                    crate::io::file_association::set_default_app(),
                    |v0| Message::FileAssociation(FileAssociationMsg::AssocResult(v0)),
                )
            }
            Message::FileAssociation(FileAssociationMsg::No) => {
                self.prefs.file_assoc_enabled = false;
                self.mark_assoc_prompted();
                self.close_active_modal();
                Task::none()
            }
            Message::FileAssociation(FileAssociationMsg::AssocResult(result)) => {
                match result {
                    Ok(msg) => self.command_line.push_info(&msg),
                    Err(err) => self
                        .command_line
                        .push_error(crate::tf!("Could not set default app: {err}").as_ref()),
                }
                Task::none()
            }
            Message::Plot(PlotMsg::DialogOpen) => self.on_plot_dialog_open(),
            Message::Plot(PlotMsg::Dlg(m)) => self.on_plot_dlg(m),
            Message::BlockPalette(m) => self.on_block_palette(m),
            Message::ToolPalettes(m) => self.on_tool_palettes(m),
            Message::GraphicAttributes(m) => self.on_graphic_attributes(m),
            Message::Dock(m) => self.on_dock(m),
            Message::BlockWindows(BlockWindowsMsg::AuthoringPaletteTabSelected(tab)) => {
                if self.dock_panel_visible(crate::ui::dock::PanelId::AuthoringPalettes) {
                    self.palettes.authoring_palette_tab = tab;
                }
                Task::none()
            }
            Message::Print(msg) => self.update_print(msg),

            // ── Plot / Export ─────────────────────────────────────────────
            export @ (Message::Plot(PlotMsg::Export) | Message::Plot(PlotMsg::ExportDwf)) => {
                let dwf = matches!(export, Message::Plot(PlotMsg::ExportDwf));
                #[cfg(target_arch = "wasm32")]
                if dwf {
                    self.command_line.push_error(
                        crate::t!("DWF export is not available in the web version.").as_ref(),
                    );
                    return Task::none();
                }
                let (stem, preset) = self.plot_output_target();
                if let Some(path) = preset {
                    let path = if dwf {
                        path.with_extension("dwf")
                    } else {
                        path
                    };
                    return Task::done(Message::Plot(PlotMsg::ExportPath(Some(path))));
                }
                // The save dialog follows the dialog's file device, so the
                // SVG choice proposes `stem.svg` up front; EXPORTDWF
                // proposes `stem.dwf`.
                #[cfg(not(target_arch = "wasm32"))]
                let svg = if self.plot_ui.plot_dialog.file_image && !dwf {
                    crate::output::pdf_export::PlotFileKind::Image
                } else if dwf || self.plot_ui.plot_dialog.file_dwf {
                    crate::output::pdf_export::PlotFileKind::Dwf
                } else if self.plot_ui.plot_dialog.file_svg {
                    crate::output::pdf_export::PlotFileKind::Svg
                } else {
                    crate::output::pdf_export::PlotFileKind::Pdf
                };
                #[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
                {
                    let Some(window_id) = self.windows.main_window else {
                        return Task::done(Message::Plot(PlotMsg::ExportPath(None)));
                    };
                    iced::window::run(window_id, move |parent| {
                        crate::output::pdf_export::pick_plot_path_owned(stem, parent, svg)
                    })
                    .map(|v0| Message::Plot(PlotMsg::ExportPath(v0)))
                }
                #[cfg(target_os = "windows")]
                {
                    Task::perform(
                        crate::output::pdf_export::pick_plot_path_async(stem, svg),
                        |v0| Message::Plot(PlotMsg::ExportPath(v0)),
                    )
                }
                #[cfg(target_arch = "wasm32")]
                {
                    Task::perform(
                        crate::output::pdf_export::pick_plot_path_owned(stem),
                        |v0| Message::Plot(PlotMsg::ExportPath(v0)),
                    )
                }
            }
            Message::Plot(PlotMsg::ExportPath(None)) => Task::none(),
            Message::Plot(PlotMsg::ExportPath(Some(path))) => self.on_plot_export_path_some(path),

            Message::Plot(PlotMsg::WindowExport) => {
                let (stem, preset) = self.plot_output_target();
                if let Some(path) = preset {
                    return Task::done(Message::Plot(PlotMsg::WindowExportPath(Some(path))));
                }
                #[cfg(not(target_arch = "wasm32"))]
                let svg = if self.plot_ui.plot_dialog.file_image {
                    crate::output::pdf_export::PlotFileKind::Image
                } else if self.plot_ui.plot_dialog.file_dwf {
                    crate::output::pdf_export::PlotFileKind::Dwf
                } else if self.plot_ui.plot_dialog.file_svg {
                    crate::output::pdf_export::PlotFileKind::Svg
                } else {
                    crate::output::pdf_export::PlotFileKind::Pdf
                };
                #[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
                {
                    let Some(window_id) = self.windows.main_window else {
                        return Task::done(Message::Plot(PlotMsg::WindowExportPath(None)));
                    };
                    iced::window::run(window_id, move |parent| {
                        crate::output::pdf_export::pick_plot_path_owned(stem, parent, svg)
                    })
                    .map(|v0| Message::Plot(PlotMsg::WindowExportPath(v0)))
                }
                #[cfg(target_os = "windows")]
                {
                    Task::perform(
                        crate::output::pdf_export::pick_plot_path_async(stem, svg),
                        |v0| Message::Plot(PlotMsg::WindowExportPath(v0)),
                    )
                }
                #[cfg(target_arch = "wasm32")]
                {
                    Task::perform(
                        crate::output::pdf_export::pick_plot_path_owned(stem),
                        |v0| Message::Plot(PlotMsg::WindowExportPath(v0)),
                    )
                }
            }
            Message::Plot(PlotMsg::WindowExportPath(None)) => Task::none(),
            Message::Plot(PlotMsg::WindowExportPath(Some(path))) => {
                self.on_plot_window_export_path_some(path)
            }

            // ── Plot Style Table ──────────────────────────────────────────────
            Message::Plot(PlotMsg::StyleLoad) => {
                let tab = &self.tabs[self.active_tab];
                let id = tab.id;
                let layout = tab.scene.session.current_layout.clone();
                Task::perform(crate::io::pick_plot_style(), move |result| {
                    Message::Plot(PlotMsg::StyleLoaded(id, layout.clone(), result))
                })
            }
            Message::Plot(PlotMsg::StyleLoaded(id, layout, Ok(Some(picked)))) => {
                let Some(i) = self.tabs.iter().position(|tab| tab.id == id) else {
                    return Task::none();
                };
                if let Err(error) = self.bind_picked_plot_style(i, &layout, &picked) {
                    self.command_line.push_error(&error);
                    return Task::none();
                }
                if i != self.active_tab || self.tabs[i].scene.session.current_layout != layout {
                    return Task::none();
                }
                let table = picked.table;
                self.plot_ui.plot_dialog.style_name = table.name.clone();
                self.plot_ui.plot_dialog.apply_plot_styles = true;
                self.plot_ui.plot_dialog.style_missing = false;
                self.plot_ui.plot_dialog.style_error = None;
                self.report_plot_style_warnings(&table);
                self.command_line.push_output(
                    crate::tf!(
                        "Plot style '{}' loaded ({} color entries).",
                        table.name,
                        table
                            .aci_entries
                            .iter()
                            .filter(|e| e.color.is_some())
                            .count()
                    )
                    .as_ref(),
                );
                self.plot_style_panel.active_plot_style = Some(table);
                if self.dialog_open(super::super::ModalKind::Plotstyle) {
                    self.plot_style_panel.plotstyle_panel_baseline = Some(self.plot_style_panel.active_plot_style.clone());
                }
                self.plot_ui.plot_dialog.plot_styles = crate::io::plot_style::available_table_names();
                Task::none()
            }
            Message::Plot(PlotMsg::StyleLoaded(_, _, Ok(None))) => Task::none(),
            Message::Plot(PlotMsg::StyleLoaded(id, layout, Err(error))) => {
                // The file the user pointed at could not be read: say why,
                // in the dialog as well as on the command line.
                self.command_line.push_error(&error);
                let tab = &self.tabs[self.active_tab];
                if tab.id == id && tab.scene.session.current_layout == layout {
                    self.plot_ui.plot_dialog.style_error = Some(error);
                }
                Task::none()
            }
            Message::Plot(PlotMsg::StyleClear) => {
                self.plot_style_panel.active_plot_style = None;
                self.plot_ui.plot_dialog.style_name.clear();
                self.plot_ui.plot_dialog.style_missing = false;
                self.commit_plotstyle_panel_baseline();
                self.command_line
                    .push_output(crate::t!("Plot style table cleared.").as_ref());
                Task::none()
            }

            // ── Plot Style Panel ──────────────────────────────────────────────
            Message::Plot(PlotMsg::StylePanelOpen) => {
                // The Plot dialog's selected table is authoritative. Make sure
                // the editor opens that table rather than a stale active table.
                let selected_style = self.plot_ui.plot_dialog.style_name.clone();

                if selected_style.is_empty() {
                    self.plot_style_panel.active_plot_style = None;
                } else {
                    let needs_load = self
                        .plot_style_panel.active_plot_style
                        .as_ref()
                        .is_none_or(|table| !table.name.eq_ignore_ascii_case(&selected_style));

                    if needs_load {
                        let base =
                            crate::io::drawing_dir(&self.tabs[self.active_tab].scene.session.document);
                        match crate::io::plot_style::PlotStyleTable::load_named_at(
                            &selected_style,
                            base,
                        ) {
                            Ok(table) => {
                                self.report_plot_style_warnings(&table);
                                self.plot_style_panel.active_plot_style = Some(table);
                                self.plot_ui.plot_dialog.style_missing = false;
                                self.plot_ui.plot_dialog.style_error = None;
                            }
                            Err(error) => {
                                self.plot_ui.plot_dialog.style_missing = true;
                                self.command_line.push_error(&error);
                                self.plot_ui.plot_dialog.style_error = Some(error);
                                return Task::none();
                            }
                        }
                    }
                }
                // Initialise edit buffers for ACI 1.
                self.plot_style_panel.plotstyle_panel_aci = 1;
                self.plot_style_panel.plotstyle_keys_active = true;
                self.plot_style_panel.plotstyle_list_view = None;
                let entry = self
                    .plot_style_panel.active_plot_style
                    .as_ref()
                    .and_then(|t| t.aci_entries.get(1));
                self.plot_style_panel.ps_color_buf = entry
                    .and_then(|e| {
                        e.color
                            .map(|[r, g, b]| format!("#{:02X}{:02X}{:02X}", r, g, b))
                    })
                    .unwrap_or_default();
                self.plot_style_panel.ps_lineweight_buf = entry
                    .map(|e| e.lineweight.to_string())
                    .unwrap_or("255".into());
                self.plot_style_panel.ps_screening_buf = entry
                    .map(|e| e.screening.to_string())
                    .unwrap_or("100".into());
                // When launched from PLOT, preserve the parent dialog so the Plot Style
                // editor can appear above it instead of replacing it.
                if self.active_modal == Some(super::super::ModalKind::Plot) {
                    self.plot_style_panel.plotstyle_parent_plot_geometry =
                        Some((self.modal_frame.modal_offset, self.modal_frame.modal_resize));

                    // The child editor starts with its own centred geometry.
                    self.reset_modal_geometry();
                } else {
                    // Direct command launch: Plotstyle is a normal standalone modal.
                    self.plot_style_panel.plotstyle_parent_plot_geometry = None;
                }

                self.active_modal = Some(super::super::ModalKind::Plotstyle);
                self.plot_style_panel.plotstyle_panel_baseline = Some(self.plot_style_panel.active_plot_style.clone());
                Task::none()
            }
            Message::Plot(PlotMsg::StylePanelClose) => {
                self.close_active_modal();
                Task::none()
            }
            Message::Plot(PlotMsg::StylePanelSelectAci(aci)) => {
                self.plot_style_panel.plotstyle_panel_aci = aci;
                self.plot_style_panel.plotstyle_keys_active = true;
                let entry = self
                    .plot_style_panel.active_plot_style
                    .as_ref()
                    .and_then(|t| t.aci_entries.get(aci as usize));
                self.plot_style_panel.ps_color_buf = entry
                    .and_then(|e| {
                        e.color
                            .map(|[r, g, b]| format!("#{:02X}{:02X}{:02X}", r, g, b))
                    })
                    .unwrap_or_default();
                self.plot_style_panel.ps_lineweight_buf = entry
                    .map(|e| e.lineweight.to_string())
                    .unwrap_or("255".into());
                self.plot_style_panel.ps_screening_buf = entry
                    .map(|e| e.screening.to_string())
                    .unwrap_or("100".into());
                Task::none()
            }
            Message::Plot(PlotMsg::StyleListScrolled(view)) => {
                self.plot_style_panel.plotstyle_list_view = Some(view);
                Task::none()
            }
            // An edit field keeps the arrows until a color is picked again.
            Message::Plot(PlotMsg::StylePanelColorBuf(s)) => {
                self.plot_style_panel.plotstyle_keys_active = false;
                self.plot_style_panel.ps_color_buf = s;
                self.on_plot_style_panel_apply()
            }

            Message::Plot(PlotMsg::StylePanelLwBuf(s)) => {
                self.plot_style_panel.plotstyle_keys_active = false;
                self.plot_style_panel.ps_lineweight_buf = s;
                self.on_plot_style_panel_apply()
            }
            Message::Plot(PlotMsg::StylePanelLwSet(index)) => {
                self.plot_style_panel.ps_lineweight_buf = index.to_string();
                self.on_plot_style_panel_apply()
            }

            Message::Plot(PlotMsg::StylePanelScreenBuf(s)) => {
                self.plot_style_panel.plotstyle_keys_active = false;
                self.plot_style_panel.ps_screening_buf = s;
                self.on_plot_style_panel_apply()
            }

            Message::Plot(PlotMsg::StylePanelApply) => self.on_plot_style_panel_apply(),

            Message::Plot(PlotMsg::StylePanelSaveDirect) => {
                if self.plot_style_panel.active_plot_style.is_none() {
                    self.command_line.push_error(
                        crate::t!("No plot style table loaded. Load or create one first.").as_ref(),
                    );
                    return Task::none();
                }

                #[cfg(not(target_arch = "wasm32"))]
                {
                    let table = self.plot_style_panel.active_plot_style.as_ref().expect("checked above");
                    let table_name = table.name.clone();

                    let result = crate::io::plot_style::ensure_plot_styles_dir().and_then(|dir| {
                        let path = dir.join(&table_name);
                        table.save(&path)?;
                        Ok(path)
                    });

                    match result {
                        Ok(path) => {
                            self.plot_ui.plot_dialog.style_name = table_name;
                            self.plot_ui.plot_dialog.style_missing = false;
                            self.plot_ui.plot_dialog.plot_styles =
                                crate::io::plot_style::available_table_names();
                            self.tabs[self.active_tab]
                                .scene
                                .invalidate_display_plot_style();
                            self.commit_plotstyle_panel_baseline();

                            self.command_line.push_output(
                                crate::tf!("Plot style table saved to \"{}\".", path.display())
                                    .as_ref(),
                            );
                        }
                        Err(error) => {
                            self.command_line
                                .push_error(crate::tf!("Save error: {error}").as_ref());
                        }
                    }

                    Task::none()
                }

                #[cfg(target_arch = "wasm32")]
                {
                    // Browsers cannot overwrite a local file directly, so fall back
                    // to the existing Save As flow.
                    self.on_plot_style_panel_save()
                }
            }

            Message::Plot(PlotMsg::StylePanelSave) => self.on_plot_style_panel_save(),
            Message::Plot(PlotMsg::StylePanelSavePath(Some(path))) => {
                let path = if path
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("ctb"))
                {
                    path
                } else {
                    path.with_extension("ctb")
                };
                if let Some(table) = &self.plot_style_panel.active_plot_style {
                    match table.save(&path) {
                        Ok(()) => {
                            let name = path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
                            if let Some(table) = self.plot_style_panel.active_plot_style.as_mut() {
                                table.name = name.clone();
                            }
                            self.plot_ui.plot_dialog.style_name = name;
                            self.plot_ui.plot_dialog.style_missing = false;
                            self.plot_ui.plot_dialog.plot_styles =
                                crate::io::plot_style::available_table_names();
                            self.tabs[self.active_tab]
                                .scene
                                .invalidate_display_plot_style();
                            self.commit_plotstyle_panel_baseline();
                            self.command_line.push_output(
                                crate::tf!("Plot style table saved to \"{}\".", path.display())
                                    .as_ref(),
                            );
                        }
                        Err(e) => self
                            .command_line
                            .push_error(crate::tf!("Save error: {e}").as_ref()),
                    }
                }
                Task::none()
            }
            Message::Plot(PlotMsg::StylePanelSavePath(None)) => Task::none(),

            Message::TextStyle(msg) => self.update_text_style(msg),
            Message::StyleImport(msg) => self.update_style_imports(msg),
            Message::TextStyleCard(message) => self.on_text_style_card(message),
            Message::StyleRename(msg) => self.update_style_rename(msg),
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
            Message::ColorPicker(msg) => {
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
    }
}
