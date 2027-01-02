//! Closing the open dialog: what each window does on its close button or Esc.

use super::*;

/// What opens once a dialog has closed.
#[derive(Default)]
struct AfterClose {
    surface: bool,
    traverse: bool,
    grading: bool,
    /// A grading group goes on after its surface window.
    resume_grading: bool,
}

impl OpenCADStudio {
    /// Close whatever in-canvas modal dialog is open (Plan B).
    pub(super) fn close_open_modal(&mut self) -> Task<Message> {
        // Cancel or ✕ in the multiple-material window of a 3D Studio
        // import stops the import at the asked mesh; the meshes
        // before it are converted off the UI thread.
        if self.active_modal == Some(crate::app::ModalKind::TdsMaterial) {
            if let Some(state) = self.dialogs.import_dialogs.tds_material.take() {
                self.close_active_modal();
                return self.stop_tds_import(state);
            }
        }
        if let Some(task) = self.close_style_face() {
            return task;
        }
        // EXTENDGRADE's plan preview goes with its panel.
        if self.active_modal == Some(crate::app::ModalKind::ExtendGrade) {
            self.extend_grade_closed();
        }
        if self.active_modal == Some(crate::app::ModalKind::BlockLookup) {
            self.block_dialogs.block_lookup = None;
        }
        if self.active_modal == Some(crate::app::ModalKind::BlockPropertiesTable) {
            self.block_dialogs.block_properties_table = None;
        }
        if self.active_modal == Some(crate::app::ModalKind::BlockVisibility) {
            self.block_dialogs.block_visibility = None;
        }
        // The Invalid Area dialog's ✕ undoes the boundary change, as its Cancel does.
        if self.active_modal == Some(crate::app::ModalKind::CountInvalidArea) {
            return self.update(Message::Count(
                crate::ui::window::count_palette::CountMsg::InvalidUndo,
            ));
        }
        if self.active_modal == Some(crate::app::ModalKind::SheetSet) {
            self.close_sheet_set_dialog();
            return Task::none();
        }
        // The Background dialog returns to -VIEW's settings prompt.
        if self.active_modal == Some(crate::app::ModalKind::ViewBackground) {
            self.dialogs.view_background = None;
            self.close_active_modal();
            let i = self.active_tab;
            return self.run_dash_view("SETTINGS", i);
        }
        if self.active_modal == Some(crate::app::ModalKind::ImageAdjust) {
            self.dialogs.image_adjust = None;
        }
        if self.active_modal == Some(crate::app::ModalKind::PluginDialog) {
            return self.update(Message::PluginDialog(PluginDialogMsg::Cancel));
        }
        if self.active_modal == Some(crate::app::ModalKind::Field) {
            self.close_field_dialog();
            return Task::none();
        }
        // Closing the attribute manager is its Cancel: live changes
        // are taken back.
        if self.active_modal == Some(crate::app::ModalKind::AttMan) {
            return self.on_attman(crate::ui::window::attman_dialog::AttManMsg::Cancel);
        }
        if matches!(
            self.active_modal,
            Some(crate::app::ModalKind::AttDef | crate::app::ModalKind::AttDefEdit)
        ) {
            return self.close_attdef();
        }
        if self.active_modal == Some(crate::app::ModalKind::InsertAttributes) {
            return self.close_insert_attributes();
        }
        if self.active_modal == Some(crate::app::ModalKind::RefEdit) {
            self.dialogs.refedit_dialog = None;
        }
        if self.active_modal == Some(crate::app::ModalKind::PdfPassword) {
            return self.cancel_pdf_password();
        }
        // Cancel returns to PDFSHXTEXT's selection prompt.
        if self.active_modal == Some(crate::app::ModalKind::PdfShxSettings) {
            self.pdf_dialogs.pdf_shx_dialog = None;
            self.close_active_modal();
            let i = self.active_tab;
            self.start_pdf_shx_gather(i);
            return self.focus_cmd_input();
        }
        // Cancelling the section settings drops the waiting extraction.
        if self.active_modal == Some(crate::app::ModalKind::PcSection) {
            crate::modules::insert::pc_extract::drop_job();
            self.dialogs.pc_section = None;
        }
        if self.active_modal == Some(crate::app::ModalKind::RecoveryPrompt) {
            return self.update(Message::Recovery(RecoveryMsg::Decline));
        }
        // The title-bar X, Escape, and MCP `close_modal` action mean
        // the same thing as Skip for this prompt. Record that choice
        // so reopening the drawing does not immediately nag again.
        if self.active_modal == Some(crate::app::ModalKind::MissingFonts) {
            return self.update(Message::MissingFonts(MissingFontsMsg::Dismiss));
        }
        // Closing the question without an answer does not allow the server.
        if self.active_modal == Some(crate::app::ModalKind::ServerPrompt) {
            return self.update(Message::Server(
                crate::ui::window::server_prompt::ServerMsg::Refuse,
            ));
        }
        // Closed without an answer, the LISP files do not load.
        if self.active_modal == Some(crate::app::ModalKind::CuiLisp) {
            return self.update(Message::Cui(crate::ui::cui::Msg::LispAnswer(false)));
        }
        // The Options window's × and Esc behave like its Close button.
        if self.active_modal == Some(crate::app::ModalKind::Options) {
            return self.update(Message::Options(OptionsMsg::Close));
        }
        // Closing the crash-recovery prompt (✕ or Escape) DEFERS:
        // one stray keystroke must not delete the only recovery
        // copy, so the snapshot survives and is re-offered on the
        // next boot. Only the Discard button deletes.
        #[cfg(target_arch = "wasm32")]
        if self.active_modal == Some(crate::app::ModalKind::AutosaveRestore) {
            return self.update(Message::Web(WebMsg::AutosaveDefer));
        }
        if self.active_modal == Some(crate::app::ModalKind::DraftingSettings)
            && !self.drafting_settings.drafting_settings_close_confirm
            && self.drafting_settings_dirty()
        {
            self.drafting_settings.drafting_settings_close_confirm = true;
            return Task::none();
        }
        self.drafting_settings.drafting_settings_close_confirm = false;
        if self.active_modal == Some(crate::app::ModalKind::AutoConstrainSettings) {
            if let Some(saved) = self.auto_constrain.auto_constrain_saved.take() {
                self.prefs.auto_constrain = saved;
            }
        }
        let resume_open_queue = self.active_modal == Some(crate::app::ModalKind::Recovery);
        self.close_active_modal();
        if resume_open_queue {
            self.drain_pending_open()
        } else {
            Task::none()
        }
    }

    /// The ✕ of a style window with a face of its own on top: that closes,
    /// and the window stays. `None` when there is none.
    fn close_style_face(&mut self) -> Option<Task<Message>> {
        // The multileader style window's ✕ closes its topmost face.
        if self.active_modal == Some(crate::app::ModalKind::MLeaderStyle)
            && self.mleader_style_close_face()
        {
            return Some(Task::none());
        }
        if self.active_modal == Some(crate::app::ModalKind::DimStyle)
            && self.dim_style_close_face()
        {
            return Some(Task::none());
        }
        if self.active_modal == Some(crate::app::ModalKind::TextStyle)
            && self.style_manager.style_parent_stage.is_none()
        {
            return self.close_text_style_card();
        }
        None
    }

    /// The text style window's ✕ closes a card first, and asks
    /// before dropping changes Apply has not written.
    fn close_text_style_card(&mut self) -> Option<Task<Message>> {
        if self.text_style_manager.textstyle_card.is_some() {
            return Some(self.on_text_style_card(
                crate::ui::style::textstyle::CardMsg::NoticeClose,
            ));
        }
        if self.textstyle_modified() {
            self.text_style_manager.textstyle_card = Some(crate::ui::style::textstyle::Card::Modified(
                crate::ui::style::textstyle::Pending::Close,
            ));
            return Some(Task::none());
        }
        None
    }

    /// Closes the attribute values window as its Cancel does.
    fn close_insert_attributes(&mut self) -> Task<Message> {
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
        Task::none()
    }

    /// Close the active in-canvas modal (Plan B), mirroring what closing the
    /// old OS window did: a style editor discards its staged (un-applied)
    /// changes, and the ribbon tool that launched the dialog is de-highlighted.
    pub(in crate::app) fn close_active_modal(&mut self) {
        self.mark_startup_modal_shown();
        if let Some(kind) = self.active_modal {
            self.style_manager.list_keys.remove(&kind);
        }
        use crate::app::ModalKind::*;
        self.stop_dialog_work();
        if self.return_to_parent_dialog() {
            return;
        }
        if self.settle_dialog_drafts() {
            return;
        }
        let Some(next) = self.forget_dialog_state() else {
            return;
        };
        // The tool that opened this dialog is done with it now. Keep the
        // highlight only while an interactive command still runs (it owns
        // it). Replaces the old per-modal deactivate_tool_if list, which
        // missed every newly added dialog (CUI, Plugin Manager, Point
        // Style, Attribute Editor…). (#355)
        if self.tabs[self.active_tab].active_cmd.is_none() {
            self.ribbon.deactivate_tool();
        }
        // A child of Options closes back to Options.
        let child = self.options_dialog.options_child.take();
        self.active_modal = match child.is_some() && child == self.active_modal {
            true => Some(Options),
            false => None,
        };
        // Recentre / reset the size of the next dialog and drop any drag.
        self.reset_modal_geometry();
        if next.surface {
            self.active_modal = Some(CreateSurface);
        }
        if next.traverse {
            self.active_modal = Some(TraverseAdjust);
        }
        if next.grading {
            self.active_modal = Some(Grading);
        }
        if next.resume_grading {
            self.grading_resume();
        }
        // A 3D Studio import that just ran (or is stopped from its
        // material window) reports each texture map it did not find.
        if !self.dialogs.import_dialogs.tds_maps.is_empty() {
            self.active_modal = Some(TdsMissingMap);
        }
    }

    /// Stops the work a closed dialog left running and drops the previews and
    /// data that only it used.
    fn stop_dialog_work(&mut self) {
        use crate::app::ModalKind::*;
        #[cfg(not(target_arch = "wasm32"))]
        if self.active_modal == Some(DocxDrop) {
            self.dialogs.import_dialogs.docx_drop = None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.active_modal == Some(SpreadsheetDrop) {
            self.dialogs.import_dialogs.spreadsheet_drop = None;
        }
        // Closing the window of a running change cancels it.
        if self.active_modal == Some(ChangeElevation) {
            self.change_elevation_cancel();
        }
        if self.active_modal == Some(SectionVolumes) {
            self.section_volumes_cancel();
        }
        if self.active_modal == Some(ShrinkWrap) {
            self.shrink_wrap_closed();
        }
        if self.active_modal == Some(IfccadAlphaWarning) {
            self.pending.pending_ifccad_alpha_save = None;
            self.pending.pending_conversion_save = None;
            self.save_warnings.conversion_losses.clear();
            self.save_warnings.conversion_loss_allowed = false;
            self.pending.pending_close = None;
            self.save_dialog.save_dialog_for_unsaved = false;
        }
        // Closing the Array window any way but OK takes its preview back.
        if self.active_modal == Some(ArrayClassic)
            && self.dialogs.array_classic.take().is_some_and(|state| state.previewed.is_some())
        {
            self.undo_steps_reported(1, false);
        }
        if self.active_modal == Some(IfcPlan) {
            self.dialogs.import_dialogs.ifc_plan = None;
        }
        // The window keeps the cloud it read for the attach.
        if self.active_modal == Some(PointCloudAttach) {
            self.point_ui.point_cloud_attach = None;
        }
        // The floating FILTER, Quick Select and Import layers windows close
        // with their drawing (their ✕ and Esc go through their own Cancel).
        if self.active_modal == Some(MultiPlot) {
            self.clear_multiplot_preview();
        }
        if self.active_modal == Some(Filter) && self.dialogs.filter_dialog.take().is_some() {
            self.filter_refresh_live();
        }
        if self.active_modal == Some(QuickSelect) {
            self.qselect_clear_preview();
            if let Some(state) = self.dialogs.qselect.take() {
                self.dialogs.qselect_settings = Some((&state).into());
            }
        }
        if self.active_modal == Some(LayerImport) {
            self.layer_manager.layer_import = None;
        }
        if self.active_modal == Some(ViewTemplates) {
            self.dialogs.view_templates = None;
        }
        if self.active_modal == Some(BlockEditorSettings) {
            self.block_dialogs.block_editor_settings = None;
        }
        if self.active_modal == Some(VisualStyles) {
            self.dialogs.visual_styles_crease = None;
        }
        if self.active_modal == Some(BlockCycleOrder) {
            self.block_dialogs.block_cycle_order = None;
        }
        if self.active_modal == Some(GeometryCleanupSettings) {
            self.palettes.geometry_cleanup.dialog = None;
        }
    }

    /// Closes a dialog that another one opened: the parent comes back. Returns
    /// whether one did.
    fn return_to_parent_dialog(&mut self) -> bool {
        use crate::app::ModalKind::*;
        // Plot Style opened from PLOT behaves as a child modal.
        // Closing it restores the parent Plot dialog instead of returning
        // to the drawing.
        // Options opened from a PDF dialog returns to it.
        if self.active_modal == Some(Options) {
            if let Some(parent) = self.options_dialog.options_parent.take() {
                self.options_dialog.options_saved = None;
                self.options_dialog.options_restore_confirm = false;
                self.active_modal = Some(parent);
                return true;
            }
        }
        // The Cell Data Format window and the Text Style manager opened from
        // the table style window return to it.
        if self.active_modal == Some(TableCellFormat) && self.table_style_dialog.ts_format_return {
            self.table_style_format_back(None);
            return true;
        }
        if self.active_modal == Some(TextStyle) && self.table_style_dialog.ts_text_return {
            self.table_style_back_from_text_styles();
            return true;
        }
        // The Text Style manager opened from the multileader style window
        // returns to it.
        if self.active_modal == Some(TextStyle) && self.style_manager.style_parent_stage.is_some() {
            if self.style_dialogs.dsd.edit.is_some() {
                self.dim_style_back_from_text_styles();
            } else {
                self.mleader_style_back_from_text_styles();
            }
            return true;
        }
        // The multileader and dimension style windows keep what they changed
        // as one step.
        if self.active_modal == Some(MLeaderStyle) {
            self.mleader_style_close();
        }
        if self.active_modal == Some(DimStyle) {
            self.dim_style_close();
        }
        if self.active_modal == Some(TableStyle)
            && std::mem::take(&mut self.table_style_manager.tablestyle_parent_table)
        {
            self.return_to_table_insert();
            return true;
        }
        if self.active_modal == Some(Plotstyle) {
            if let Some(baseline) = self.plot_style_panel.plotstyle_panel_baseline.take() {
                self.plot_style_panel.active_plot_style = baseline;
            }
            if let Some((plot_offset, plot_resize)) =
                self.plot_style_panel.plotstyle_parent_plot_geometry.take()
            {
                self.active_modal = Some(Plot);

                self.reset_modal_geometry();
                self.modal_frame.modal_offset = plot_offset;
                self.modal_frame.modal_resize = plot_resize;

                return true;
            }
        }
        if self.active_modal == Some(Plot) && self.print_all.print_all_options {
            if let Some(previous) = self.print_all.print_all_options_prev.take() {
                self.plot_ui.plot_dialog = previous;
            }
            if let Some(previous) = self.print_all.print_all_plot_style_prev.take() {
                self.plot_style_panel.active_plot_style = previous;
            }
            if let Some(previous) = self.print_all.print_all_plot_window_prev.take() {
                self.plot_ui.plot_window = previous;
            }
            if let Some(previous) = self.print_all.print_all_plot_setup_prev.take() {
                self.plot_ui.plot_setup_template = previous;
            }
            self.print_all.print_all_options = false;
            self.refresh_print_all_setups();
            self.active_modal = Some(PrintAll);
            self.reset_modal_geometry();
            return true;
        }
        false
    }

    /// Keeps or drops what the closed dialog had staged. Returns whether the
    /// dialog finished its closing by itself.
    fn settle_dialog_drafts(&mut self) -> bool {
        use crate::app::ModalKind::*;
        // The text style window keeps what it did (New, Delete, Rename, Set
        // Current, Apply) as one undo step; what Apply did not write was
        // answered for before closing.
        if self.active_modal == Some(TextStyle) {
            self.text_style_manager.textstyle_card = None;
            self.style_stage_commit();
            self.style_manager.style_stage = None;
        }
        if matches!(
            self.active_modal,
            Some(TextStyle | DimStyle | TableStyle | MLeaderStyle | MlStyle | LinetypeManager)
        ) {
            self.style_stage_discard();
        }
        if self.active_modal == Some(StyleImport) {
            self.style_import_cancel();
            return true;
        }
        if self.active_modal == Some(PointStyle) {
            self.point_ui.point_style_tab_id = None;
            self.point_ui.point_mode_buf = None;
        }
        if self.active_modal == Some(ScaleManager) {
            self.scale_stage_discard();
        }
        if self.active_modal == Some(DraftingSettings) {
            self.snap_ui.snap_popup_open = false;
            self.drafting_settings.drafting_settings_close_confirm = false;
            self.drafting_settings.drafting_settings_state = None;
            self.drafting_settings.drafting_settings_saved = None;
        }
        if self.active_modal == Some(Options) {
            self.options_dialog.options_saved = None;
            self.options_dialog.options_restore_confirm = false;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.active_modal == Some(FileInUse) {
            self.pending.pending_save_failure = None;
            self.pending.pending_close = None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.active_modal == Some(ExternalChange) {
            self.pending.pending_external_change = None;
            self.pending.pending_close = None;
        }
        false
    }

    /// Drops the state of the closed dialog. Returns what opens after it, or
    /// `None` when only a window on top of the dialog closed.
    fn forget_dialog_state(&mut self) -> Option<AfterClose> {
        use crate::app::ModalKind::*;
        let mut next = AfterClose::default();
        match self.active_modal {
            // Dismissing these via ✕ is the cancel/decline path.
            Some(Unsaved) => self.pending.pending_close = None,
            Some(BlockEditChanges) => self.cancel_block_edit_close(),
            Some(AssocPrompt) => self.mark_assoc_prompted(),
            // Cancel: leave the layer (and its objects) untouched.
            Some(LayerDeleteWarning) => self.layer_manager.layer_delete_pending = None,
            // ✕ is Cancel: what was not applied is taken back.
            Some(AttributeEditor) => self.attr_editor_end(false),
            Some(GeometricTolerance) => self.dialogs.geometric_tolerance = None,
            Some(BlockDefinition) => self.block_dialogs.block_definition = None,
            Some(AttMan) => self.attribute_dialogs.attman = None,
            Some(BlockEditPicker) => self.block_dialogs.block_edit_picker = None,
            Some(Rename) => self.dialogs.rename_dialog = None,
            Some(Purge) => self.dialogs.purge_dialog = None,
            Some(DrawingProperties) => self.dialogs.drawing_properties = None,
            Some(GeographicLocation) => self.dialogs.geographic_location = None,
            Some(PartsList) => self.dialogs.parts_list = None,
            Some(PlanSheets) => self.dialogs.plan_sheets = None,
            Some(ReviewNote) => self.dialogs.review_note = None,
            Some(SelectSimilarSettings) => self.dialogs.select_similar_settings = None,
            Some(BlockSaveAs) => self.block_dialogs.block_save_as = None,
            Some(BlockVisibility) => self.block_dialogs.block_visibility = None,
            Some(BlockLookup) => self.block_dialogs.block_lookup = None,
            Some(BlockPropertiesTable) => self.block_dialogs.block_properties_table = None,
            Some(PdfAttach) => self.pdf_dialogs.pdf_attach = None,
            Some(UnderlayLayers) => self.dialogs.underlay_layers = None,
            Some(PdfImportSettings) => self.pdf_dialogs.pdf_import_settings = None,
            // OK or Cancel: TXT2MTXT asks for its selection again.
            Some(Txt2MtxtSettings) => {
                self.dialogs.txt2mtxt_dialog = None;
                self.repeat_command_prompt();
            }
            // OK or Cancel: MATCHPROP asks for its destinations again.
            Some(MatchPropSettings) => {
                self.dialogs.matchprop_dialog = None;
                self.repeat_command_prompt();
            }
            Some(PdfImportFile) => self.pdf_dialogs.pdf_import_file = None,
            Some(ImportFile) => self.dialogs.import_dialogs.file = None,
            Some(DgnImport) => self.dialogs.import_dialogs.dgn = None,
            Some(TdsImport) => self.dialogs.import_dialogs.tds = None,
            // Cancel and ✕ stop the import at this mesh in
            // `Message::CloseModal`; closed for another window, the import
            // is dropped.
            Some(TdsMaterial) => self.dialogs.import_dialogs.tds_material = None,
            // OK or ✕ dismisses this map; the next one follows.
            // Cancel or ✕ leaves the cells as they were.
            Some(TableCellWarning) => self.table_edit_ui.table_cell_warning = None,
            Some(AnnotationScalePrompt) => self.anno_scale.anno_scale_prompt = None,
            // Cancel or ✕ ends the command that asked (measured).
            // Cancel or ✕ drops the window; what Apply wrote stays.
            Some(PointGroup) => self.point_ui.point_tools.point_group = None,
            Some(TraverseSettings) => self.palettes.traverse_settings = None,
            // ✕ is Cancel: nothing is done and the rows stay.
            Some(TraverseUnsaved) => self.palettes.traverse.pending = None,
            // A message from the adjustment window closes back onto it.
            Some(TraverseNotice) => {
                self.palettes.traverse_notice = None;
                next.traverse = self.palettes.traverse_adjust.is_some();
                // A grading message closes onto the window it leads to.
                next.grading = !self.dialogs.grading_dialogs.windows.is_empty();
            }
            Some(TraverseAdjust) => {
                self.palettes.traverse_adjust = None;
                // The adjustment's preview leaves with the window; the
                // editor's labels stay.
                self.traverse_adjust_preview();
            }
            // Settings close back onto the adjustment window.
            Some(TraverseAdjustSettings) => {
                self.palettes.traverse_adjust_settings = None;
                next.traverse = self.palettes.traverse_adjust.is_some();
            }
            Some(PointSettings) => self.point_ui.point_tools.settings = None,
            Some(CorridorPoints) => self.point_ui.point_tools.corridor = None,
            Some(CreateSurface) => {
                // A grading group's surface, made or not: the group goes on.
                next.resume_grading = self.dialogs.surface_dialogs.create.take().is_some_and(|w| matches!(w.purpose, crate::ui::window::surface_dialogs::Purpose::Grading(..)));
            }
            // The window on top closes back to the one under it.
            Some(Grading) => next.grading = self.grading_window_closed(),
            Some(GradingGroupSelect) => self.dialogs.surface_dialogs.grading = None,
            Some(CorridorSurfaces) => self.dialogs.surface_dialogs.corridor = None,
            Some(CropSurface) => self.dialogs.surface_dialogs.crop = None,
            Some(ParcelCreate) => {
                self.dialogs.parcel_dialogs.create = None;
                // Cancel from the layout tools' form: back to the tools' prompt.
                if self.palettes.parcel_layout.open {
                    let _ = self.parcel_layout_tool("IDLE");
                }
            }
            Some(ParcelRow) => self.dialogs.parcel_dialogs.row = None,
            Some(FeatureLineCreate) => {
                if self.close_feature_line_window() {
                    return None;
                }
            }
            Some(FeatureLineList) => self.dialogs.feature_line_dialogs.list = None,
            Some(FeatureLineCorridor) => self.dialogs.feature_line_dialogs.corridor = None,
            Some(ParcelMisc) => self.close_parcel_window(),
            Some(PointBlocks) => self.point_ui.point_tools.blocks = None,
            // Cancel stops the conversion; the blocks made stay.
            Some(BlockDuplicate) => self.finish_block_job(),
            // Cancel stops the replacement; the points made stay.
            Some(DuplicatePoint) => {
                self.point_ui.point_tools.duplicate = None;
                self.point_ui.point_tools.legacy_job = None;
            }
            Some(SurfaceDetail) => self.surface_detail = None,
            Some(SurfaceList) => {
                match self.surface_list.take() {
                    // The point cloud list goes back to its window.
                    Some(s) if s.clouds.is_some() => next.surface = true,
                    Some(_) => {
                        let _ = self.apply_cmd_result(crate::command::CmdResult::Cancel);
                    }
                    None => {}
                }
            }
            // Esc or ✕ on the text style question changes the style, as Yes.
            Some(MTextDialog) => {
                if let Some(dialog) = self.mtext_ui.mtext_dialog.take() {
                    self.mtext_style_question_closed(dialog);
                }
            }
            // Cancel drops the typed value; the cell keeps its value and type.
            Some(TableCellEntry) => self.table_edit_ui.table_cell_entry = None,
            Some(HatchBoundaryWarning) => self.close_hatch_boundary_warning(),
            Some(TdsMissingMap) => {
                if !self.dialogs.import_dialogs.tds_maps.is_empty() {
                    self.dialogs.import_dialogs.tds_maps.remove(0);
                }
            }
            Some(XrefAttach) => self.xref_ui.xref_attach = None,
            Some(WriteBlock) => self.dialogs.wblock = None,
            Some(Hyperlink) => self.clear_hyperlink_editor(),
            Some(LayerStateEditor) => self.layer_manager.layer_state.close_editor(),
            Some(PluginDialog) => self.plugins.plugin_dialog_state = None,
            Some(Recovery) => self.file_jobs.recovery_report = None,
            _ => {}
        }
        Some(next)
    }

    /// Shows the prompt of the running command again.
    fn repeat_command_prompt(&mut self) {
        if let Some(prompt) = self.tabs[self.active_tab]
            .active_cmd
            .as_ref()
            .map(|command| command.prompt())
        {
            self.command_line.push_info(&prompt);
        }
    }

    /// Closes the window over Create Feature Lines, back to it, or else that
    /// dialog itself. Returns whether the dialog stays open.
    fn close_feature_line_window(&mut self) -> bool {
        let d = &mut self.dialogs.feature_line_dialogs;
        // A window over Create Feature Lines closes back to it.
        match d.create.as_mut() {
            Some(w) if w.site_props.is_some() || w.template_edit.is_some() || w.layer_pick => {
                w.site_props = None;
                w.template_edit = None;
                w.layer_pick = false;
                true
            }
            _ => {
                d.create = None;
                false
            }
        }
    }

    fn clear_hyperlink_editor(&mut self) {
        self.hyperlink_dialog.hyperlink_editor_handles.clear();
        self.hyperlink_dialog.hyperlink_editor_block = None;
        self.hyperlink_dialog.hyperlink_editor_url.clear();
        self.hyperlink_dialog.hyperlink_editor_description.clear();
        self.hyperlink_dialog.hyperlink_editor_mixed = false;
        self.hyperlink_dialog.hyperlink_editor_dirty = false;
        self.hyperlink_dialog.hyperlink_options = Default::default();
    }

    /// Closes the Site, table or Renumber window of the parcels.
    fn close_parcel_window(&mut self) {
        self.dialogs.parcel_dialogs.site_edit = None;
        self.dialogs.parcel_dialogs.table = None;
        // Cancel in the Renumber tool's Site window: back to its path.
        if self.dialogs.parcel_dialogs.renumber.take().is_some_and(|w| w.site_only) {
            self.parcel_renumber_resume(false);
        }
    }

    /// Closes the attribute definition window as its Cancel does.
    fn close_attdef(&mut self) -> Task<Message> {
        self.attribute_dialogs.attdef_dialog = None;
        let editing = self.attribute_dialogs.attdef_edit.take().is_some();
        self.close_active_modal();
        if editing {
            self.post_editor_closed(false)
        } else {
            Task::none()
        }
    }
}
