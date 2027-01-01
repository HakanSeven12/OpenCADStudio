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

            Message::AttachFile(AttachFileMsg::XAttachPickType(extension)) => Task::perform(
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
            ),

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
            Message::RibbonQat(msg) => {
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
                // A ribbon list on a toolbar or in a menu: what its face runs.
                let line = match self.ribbon.list_command(&line) {
                    Some(command) => command.to_string(),
                    None => line,
                };
                if crate::ui::cui::mouse::opens_snap_menu(&line) {
                    return self.run_action("SNAPMENU");
                }
                // A macro of a customization file types its entries one by
                // one (`^C^C_LINE;\;\;;`); one that types a single
                // command runs as that command line. A `$M=` macro is what
                // its expression works out to now.
                let line = if line.trim_start().starts_with("$M=") {
                    self.worked_out_macro(&line)
                } else {
                    line
                };
                let line = if crate::ui::cui::xml::is_macro(&line) {
                    let Some(run) = crate::ui::cui::xml::macro_rows(&line) else {
                        return Task::none();
                    };
                    // Pauses, Enters and LISP go through the runner, entry
                    // by entry; answers alone follow their command on its
                    // line.
                    let one_line = run
                        .rows
                        .iter()
                        .all(|row| !row.is_empty() && row != "\\" && !row.starts_with('('));
                    if !one_line {
                        return self.run_macro(&line, run);
                    }
                    if run.cancel && self.tabs[self.active_tab].active_cmd.is_some() {
                        let _ = self.update(Message::CommandLine(
                            crate::ui::command_line::CommandLineMsg::Escape,
                        ));
                    }
                    run.rows.join(" ")
                } else {
                    line
                };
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
            Message::DocWindowBarPress(tab_id) => {
                if self.windows.wayland_toplevel_drag {
                    return self.start_wayland_doc_window_drag(tab_id);
                }
                self.doc_window_id(tab_id)
                    .map(iced::window::drag)
                    .unwrap_or_else(Task::none)
            }
            #[cfg(not(target_arch = "wasm32"))]
            Message::DocWindowTitleBar(tab_id, msg) => self.on_doc_window_title_bar(tab_id, msg),
            #[cfg(not(target_arch = "wasm32"))]
            Message::DocWindow(tab_id, inner) => {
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
            Message::CommandInput(s) => {
                self.command_line.typed_at = Some(iced::time::Instant::now());
                // Keys typed faster than a redraw (a keyboard macro) reach the
                // field computed on the text it last drew: keep the text the
                // other keys already added and append only the new part.
                let (s, merged) = self.command_line.merge_stale_input(s);
                let cursor_to_end = if merged {
                    iced::widget::operation::move_cursor_to_end(iced::widget::Id::new(
                        crate::ui::command_line::CMD_INPUT_ID,
                    ))
                } else {
                    Task::none()
                };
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
                let starts_with_lisp = s.trim_start().starts_with('(');
                // Pasted rows (a column of points copied from a spreadsheet)
                // are entries one after another, and a tab separates X from
                // Y: the same as spaces and commas typed here. LISP code keeps
                // indentation tabs as spaces instead of commas.
                let s = if text_with_spaces || !s.contains(['\r', '\n', '\t']) {
                    s
                } else if starts_with_lisp {
                    s.replace("\r\n", " ").replace(['\r', '\n', '\t'], " ")
                } else {
                    s.replace("\r\n", " ")
                        .replace(['\r', '\n'], " ")
                        .replace('\t', ",")
                };
                let active_prompt = self.tabs[self.active_tab].active_cmd.is_some();
                let literal = self.command_line.literal_spaces
                    || s.starts_with('>')
                    || starts_with_lisp;
                let s = if active_prompt && !text_with_spaces && !literal {
                    s.to_uppercase()
                } else {
                    s
                };
                // A space submits (acts like Enter). The whole value is handed to
                // the submit path, which tokenises multi-token lines — so a typed
                // token, a pasted `LINE 0,0 10,10`, or API-fed text all run their
                // spaces as step separators. A leading `>` or `(` keeps spaces
                // literal, as does an active free-form text prompt.
                // The "Typed numbers" choice: at a point, distance or angle
                // step a typed space is part of the entry (`2 m`, `9 1/2"`).
                // A paste (more than one character at once) and a space on an
                // empty entry still submit as above.
                let typed_by_key = s.chars().count() <= self.command_line.input.chars().count() + 1;
                let keep_spaces =
                    typed_by_key && !s.trim().is_empty() && self.space_types_into_entry();
                if keep_spaces && s.contains(' ') {
                    self.command_line.typed_spaces = true;
                }
                let sweep = self.sync_active_field_if_any();
                // With SPACE bound to something other than COMMANDSPACE (e.g.
                // FINALIZE), a typed space also reaches the command line as a
                // SpaceProbe that pops it and runs the binding: submitting here
                // too would run it twice (`L` + space started LINE and then
                // took a second Enter at its first point). (#4762)
                let space_runs_binding = typed_by_key
                    && s.ends_with(' ')
                    && crate::app::shortcuts::SPACE_REBOUND_OFF_COMMANDSPACE
                        .load(std::sync::atomic::Ordering::Relaxed);
                if !text_with_spaces
                    && !literal
                    && !keep_spaces
                    && !space_runs_binding
                    && s.contains(' ')
                {
                    // A space alone steps a hot grip to its next mode here
                    // too, as it does while the field has no focus (#5060).
                    if s == " " && self.command_line.input.is_empty() {
                        if let Some(task) = self.grip_mode_space() {
                            return Task::batch(vec![sweep, task]);
                        }
                    }
                    self.command_line.input = s;
                    return Task::batch(vec![sweep, self.on_command_submit()]);
                }
                let sweep = Task::batch(vec![sweep, cursor_to_end]);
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
                self.command_line.reset_autocomplete();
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


            Message::Perf(msg) => self.update_perf(msg),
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
                // These show the settings of the hatch or the text instead.
                if !crate::app::commands::is_context_tool(cmd) {
                    self.ribbon.activate_tool(cmd);
                }
                if crate::ui::cui::xml::runs_as_macro(cmd) {
                    return self.update(Message::MenuCommand(cmd.to_string()));
                }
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
                // EXTENDGRADE's plan preview goes with its panel.
                if self.active_modal == Some(super::super::ModalKind::ExtendGrade) {
                    self.extend_grade_closed();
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
                // Closing the question without an answer does not allow the server.
                if self.active_modal == Some(super::super::ModalKind::ServerPrompt) {
                    return self.update(Message::Server(
                        crate::ui::window::server_prompt::ServerMsg::Refuse,
                    ));
                }
                // Closed without an answer, the LISP files do not load.
                if self.active_modal == Some(super::super::ModalKind::CuiLisp) {
                    return self.update(Message::Cui(crate::ui::cui::Msg::LispAnswer(false)));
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
            Message::Terminate => {
                self.lifecycle.terminating = true;
                let task = self.on_autosave();
                if self.file_jobs.active_save_jobs.is_empty() {
                    return self.leave_keeping_recovery();
                }
                task
            }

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
