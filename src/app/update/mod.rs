use ocs_ui::ui::window::open_progress::format_size;
use super::{ArrowKey, Message, OpenCADStudio, TextEntryMode};
use crate::command::CadCommand;
use crate::io::plot_style::PlotStyleTableExt as _;
use crate::ui::command_line::CommandHistoryMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::font_picker::FontChoice;
use crate::ui::messages::BackgroundMsg;
use crate::ui::messages::FileOpenMsg;
use crate::ui::messages::FramePulseMsg;
use crate::ui::messages::HistoryMsg;
use crate::ui::messages::MTextMsg;
use crate::ui::messages::OsWindowMsg;
use crate::ui::messages::PaneMsg;
use crate::ui::messages::SaveMsg;
use crate::ui::messages::ScriptMsg;
use crate::ui::messages::SelectionEditMsg;
use crate::ui::messages::SnapMsg;
use crate::ui::messages::StatusBarMsg;
use crate::ui::messages::TabMsg;
use crate::ui::messages::UnsavedDialogMsg;
use crate::ui::messages::ViewCubeMsg;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::WindowMsg;
use crate::ui::window::alias_editor::AliasMsg;
use crate::ui::window::plugin_dialog::PluginDialogMsg;
use crate::ui::window::find_replace::FindMsg;
use crate::ui::window::shortcuts::ShortcutMsg;
use crate::ui::PropertiesPanel;
use iced::time::Instant;
use iced::Task;

/// Keystroke-derived messages that an open modal dialog must swallow so the
/// keyboard can't reach the main window (command line, F-key toggles, edit
/// shortcuts) while a dialog is up. `CommandEscape` is handled separately (it
/// closes the modal); a modal's own text fields emit their own messages, which
/// are not in this set. See [`OpenCADStudio::update`] and #126. The drafting
/// toggles (grid, snap, ortho, polar, object snaps, tracking, dynamic input)
/// are not in it: their keys reach them only through `ShortcutMsg::Pressed`,
/// so what is left is a click on their controls.
pub(crate) fn is_modal_blocked_key_msg(msg: &Message) -> bool {
    matches!(
        msg,
        Message::CommandInput(_)
            | Message::CommandLine(CommandLineMsg::PasteMarkup)
            | Message::CommandLine(CommandLineMsg::AppendChar(_))
            | Message::CommandLine(CommandLineMsg::Space)
            | Message::CommandLine(CommandLineMsg::Finalize)
            | Message::CommandLine(CommandLineMsg::Backspace)
            | Message::CommandHistory(CommandHistoryMsg::Prev)
            | Message::CommandHistory(CommandHistoryMsg::Next)
            | Message::ArrowKeyPressed { .. }
            | Message::CommandLine(CommandLineMsg::ArrowProbe { .. })
            | Message::CommandLine(CommandLineMsg::ArrowResolved { .. })
            | Message::CommandLine(CommandLineMsg::SpaceProbe | CommandLineMsg::ChordProbe(_))
            | Message::CommandLine(CommandLineMsg::SpaceResolved)
            | Message::CommandLine(CommandLineMsg::DynTabNext)
            | Message::CommandLine(CommandLineMsg::DynTabPrev)
            | Message::MText(MTextMsg::CaretMove(_))
            | Message::SelectionEdit(SelectionEditMsg::DeleteSelected)
            | Message::Shortcut(ShortcutMsg::Pressed(_))
            | Message::Tab(TabMsg::New)
            | Message::FileOpen(FileOpenMsg::OpenFile)
            | Message::Save(SaveMsg::File)
            | Message::Save(SaveMsg::As)
            | Message::History(HistoryMsg::Undo)
            | Message::History(HistoryMsg::Redo)
            | Message::Find(FindMsg::Open)
    )
}

#[inline]
pub(in crate::app) fn unwrap_doc_window(msg: &Message) -> &Message {
    #[cfg(not(target_arch = "wasm32"))]
    if let Message::DocWindow(_, inner) = msg {
        return inner.as_ref();
    }
    msg
}

/// An arrow key for a dialog list: its direction, and whether Shift is held.
/// A key comes as a frame's `ArrowKeyPressed` or as a shortcut name.
fn list_arrow(msg: &Message) -> Option<(ArrowKey, bool)> {
    match msg {
        Message::ArrowKeyPressed {
            direction,
            extend_selection,
            ..
        } => Some((*direction, *extend_selection)),
        Message::Shortcut(ShortcutMsg::Pressed(key)) => {
            let (shift, name) = match key.strip_prefix("SHIFT+") {
                Some(name) => (true, name),
                None => (false, key.as_str()),
            };
            let direction = match name {
                "ARROWUP" => ArrowKey::Up,
                "ARROWDOWN" => ArrowKey::Down,
                "ARROWLEFT" => ArrowKey::Left,
                "ARROWRIGHT" => ArrowKey::Right,
                _ => return None,
            };
            Some((direction, shift))
        }
        _ => None,
    }
}

fn perf_message_label(msg: &Message) -> &'static str {
    match unwrap_doc_window(msg) {
        Message::Viewport(ViewportMsg::LeftPressAt(_))
        | Message::Viewport(ViewportMsg::LayoutPressAt { .. })
        | Message::Viewport(ViewportMsg::LeftPress)
        | Message::Pane(PaneMsg::Press(_))
        | Message::Pane(PaneMsg::PressAt(..)) => "pointer-down",
        Message::Viewport(ViewportMsg::LeftRelease) | Message::Pane(PaneMsg::Release(_)) => {
            "pointer-up"
        }
        Message::Viewport(ViewportMsg::Move(_)) | Message::Pane(PaneMsg::Move(_, _)) => {
            "pointer-move"
        }
        Message::CommandLine(CommandLineMsg::Finalize) => "command-finalize",
        Message::CommandLine(CommandLineMsg::Escape) => "command-escape",
        Message::History(HistoryMsg::Undo) | Message::History(HistoryMsg::UndoMany(_)) => "undo",
        Message::History(HistoryMsg::Redo) | Message::History(HistoryMsg::RedoMany(_)) => "redo",
        Message::SelectionEdit(SelectionEditMsg::DeleteSelected) => "delete",
        Message::FramePulse(FramePulseMsg::HoverDwellTick) => "hover-dwell",
        Message::Snap(SnapMsg::DwellTick) => "snap-dwell",
        Message::FramePulse(FramePulseMsg::MoveCoalesceTick) => "move-coalesce",
        Message::Background(BackgroundMsg::InteractionIndexReady { .. }) => {
            "interaction-index-ready"
        }
        _ => "other",
    }
}

/// Capture only the enum variant for slow PERF "other" messages. A bounded
/// fmt sink aborts before formatting potentially huge payloads (documents,
/// clipboard data, etc.), so diagnostics never clone an entire message.
fn perf_variant_name(msg: &Message) -> String {
    struct VariantPrefix(String);
    impl std::fmt::Write for VariantPrefix {
        fn write_str(&mut self, part: &str) -> std::fmt::Result {
            for character in part.chars() {
                if matches!(character, '(' | '{') || character.is_whitespace() || self.0.len() >= 72
                {
                    return Err(std::fmt::Error);
                }
                self.0.push(character);
            }
            Ok(())
        }
    }
    let mut prefix = VariantPrefix(String::with_capacity(32));
    let _ = std::fmt::write(&mut prefix, format_args!("{msg:?}"));
    prefix.0
}

/// Resolves once `delay` has passed, for hover delays (the dock's, a drawing
/// tab's layouts list): a sleeping helper thread, or a browser timer on the
/// web build.
pub(in crate::app) fn rest(delay: std::time::Duration) -> impl std::future::Future<Output = ()> {
    let (tx, rx) = iced::futures::channel::oneshot::channel::<()>();
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        let _ = tx.send(());
    });
    #[cfg(target_arch = "wasm32")]
    if let Some(window) = web_sys::window() {
        let fire = wasm_bindgen::closure::Closure::once_into_js(move || {
            let _ = tx.send(());
        });
        let fire = js_sys::Function::from(fire);
        let ms = i32::try_from(delay.as_millis()).unwrap_or(i32::MAX);
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments(
            fire.as_ref(),
            ms,
            &js_sys::Array::new(),
        );
    }
    // A dropped sender (no window, failed timer) resolves at once.
    async move {
        let _ = rx.await;
    }
}

fn reorder_insertion_index(from: usize, to: usize, after: bool, len: usize) -> Option<usize> {
    if from >= len || to >= len || from == to {
        return None;
    }
    let mut insertion = to + usize::from(after);
    if from < insertion {
        insertion -= 1;
    }
    (insertion != from).then_some(insertion)
}

mod block_list_keys;
#[cfg(test)]
mod block_ops_tests;
#[cfg(test)]
mod block_palette_library_tests;
pub(super) mod blocks_palette;
pub(in crate::app) mod command;
pub(crate) mod context_menu;
mod mouse_buttons;
mod dialog;
mod dimstyle_dialog;
mod dynamic;
pub(in crate::app) mod file;
pub(super) mod files_palette;
mod graphic_attributes;
mod grip_arc_dims;
mod grip_dims;
mod interface_settings;
mod layout_list_keys;
pub(in crate::app) mod linetype_manager;
pub(in crate::app) mod mleader_style;
mod panel_list_keys;
mod panel_tab;
pub(super) mod tool_palettes;
pub(in crate::app) use file::background_task;
pub(in crate::app) use file::background_task_with_progress;
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) use file::native_paths_match;
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) use file::panic_detail;
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) mod panic_guard;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod panic_guard_tests;
#[cfg(not(target_arch = "wasm32"))]
mod plugin_grips;
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) use plugin_grips::SETTLE_WATCHDOG;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod document_delta_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod selection_cycle_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod grip_arc_dims_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod grip_dims_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod image_attach_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod plugin_grips_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod plugin_grips_base_tests;
pub(crate) mod qselect;
mod style;
pub(crate) mod style_import;
mod style_list_keys;
pub(in crate::app) mod table_style_cells;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(in crate::app) mod undo_record_guard;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod undo_record_guard_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod worker_file_reads_tests;
pub(in crate::app) mod util;
mod viewport;
pub(in crate::app) mod viewport_snap;
#[cfg(test)]
mod xref_manager_preview_tests;

impl OpenCADStudio {
    pub(in crate::app) fn reset_modal_geometry(&mut self) {
        self.modal_frame.modal_offset = iced::Vector::ZERO;
        self.modal_frame.modal_resize = iced::Vector::ZERO;
        self.modal_frame.modal_content_size = None;
        self.modal_frame.modal_drag_last = None;
        self.modal_frame.modal_dragging = false;
        self.modal_frame.modal_resizing = false;
    }

    /// Refill the Command History pallet's log (it shows the same text the
    /// expanded command line does).
    pub(in crate::app) fn sync_command_history_panel(&mut self) {
        let latest = self.command_line.history_plain_text();
        if self.command_line_ui.history_content.text() != latest {
            self.command_line_ui.history_content =
                iced::widget::text_editor::Content::with_text(&latest);
        }
    }

    /// How many lines the command line shows above its input over the band
    /// `band` of a pallet docked below; `None` for as many as it is set to.
    pub(in crate::app) fn recent_line_limit(&self, band: f32) -> Option<usize> {
        // Lines the user keeps for good all stay over a docked pallet too.
        (band > 0.0 && !self.command_line.keeps_lines()).then_some(1)
    }

    /// Gives the texts above the input to the buffers they are selected in. One
    /// that did not change keeps its selection.
    fn sync_recent_lines(&mut self) {
        let docked = self.tabs[self.active_tab].dock_inset.is_some_and(|d| d.2 > 0.0);
        let band = if docked { self.command_line_band() } else { 0.0 };
        let texts = self.command_line.recent_texts(self.recent_line_limit(band));
        let contents = &mut self.command_line_ui.recent_contents;
        contents.truncate(texts.len());
        for (k, text) in texts.iter().enumerate() {
            let fresh = || iced::widget::text_editor::Content::with_text(text);
            match contents.get_mut(k) {
                Some(content) if content.text() == *text => {}
                Some(content) => *content = fresh(),
                None => contents.push(fresh()),
            }
        }
    }

    fn sync_open_command_history(&mut self) {
        self.sync_recent_lines();
        if !self.command_line.history_open && !self.panels_shown.show_command_history {
            return;
        }
        let latest = self.command_line.history_plain_text();
        if self.command_line_ui.history_content.text() == latest {
            return;
        }
        self.command_line_ui.history_content =
            iced::widget::text_editor::Content::with_text(&latest);
        // The outer scrollable is anchored to the newest lines. Leaving the
        // editor cursor at its initial position also keeps horizontal scroll at
        // zero, so the first glyph of each line cannot be clipped.
    }

    /// Close the active in-canvas modal (Plan B), mirroring what closing the
    /// old OS window did: a style editor discards its staged (un-applied)
    /// changes, and the ribbon tool that launched the dialog is de-highlighted.
    pub(in crate::app) fn close_active_modal(&mut self) {
        self.mark_startup_modal_shown();
        if let Some(kind) = self.active_modal {
            self.style_manager.list_keys.remove(&kind);
        }
        use super::ModalKind::*;
        let mut back_to_surface = false;
        let mut back_to_traverse = false;
        let mut back_to_grading = false;
        let mut grading_surface_closed = false;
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
        // Plot Style opened from PLOT behaves as a child modal.
        // Closing it restores the parent Plot dialog instead of returning
        // to the drawing.
        // Options opened from a PDF dialog returns to it.
        if self.active_modal == Some(Options) {
            if let Some(parent) = self.options_dialog.options_parent.take() {
                self.options_dialog.options_saved = None;
                self.options_dialog.options_restore_confirm = false;
                self.active_modal = Some(parent);
                return;
            }
        }
        // The Cell Data Format window and the Text Style manager opened from
        // the table style window return to it.
        if self.active_modal == Some(TableCellFormat) && self.table_style_dialog.ts_format_return {
            self.table_style_format_back(None);
            return;
        }
        if self.active_modal == Some(TextStyle) && self.table_style_dialog.ts_text_return {
            self.table_style_back_from_text_styles();
            return;
        }
        // The Text Style manager opened from the multileader style window
        // returns to it.
        if self.active_modal == Some(TextStyle) && self.style_manager.style_parent_stage.is_some() {
            if self.style_dialogs.dsd.edit.is_some() {
                self.dim_style_back_from_text_styles();
            } else {
                self.mleader_style_back_from_text_styles();
            }
            return;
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
            return;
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

                return;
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
            return;
        }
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
            return;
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
                if let Some(prompt) = self.tabs[self.active_tab]
                    .active_cmd
                    .as_ref()
                    .map(|command| command.prompt())
                {
                    self.command_line.push_info(&prompt);
                }
            }
            // OK or Cancel: MATCHPROP asks for its destinations again.
            Some(MatchPropSettings) => {
                self.dialogs.matchprop_dialog = None;
                if let Some(prompt) = self.tabs[self.active_tab]
                    .active_cmd
                    .as_ref()
                    .map(|command| command.prompt())
                {
                    self.command_line.push_info(&prompt);
                }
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
                back_to_traverse = self.palettes.traverse_adjust.is_some();
                // A grading message closes onto the window it leads to.
                back_to_grading = !self.dialogs.grading_dialogs.windows.is_empty();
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
                back_to_traverse = self.palettes.traverse_adjust.is_some();
            }
            Some(PointSettings) => self.point_ui.point_tools.settings = None,
            Some(CorridorPoints) => self.point_ui.point_tools.corridor = None,
            Some(CreateSurface) => {
                // A grading group's surface, made or not: the group goes on.
                grading_surface_closed = self.dialogs.surface_dialogs.create.take().is_some_and(|w| matches!(w.purpose, crate::ui::window::surface_dialogs::Purpose::Grading(..)));
            }
            // The window on top closes back to the one under it.
            Some(Grading) => back_to_grading = self.grading_window_closed(),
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
                let d = &mut self.dialogs.feature_line_dialogs;
                // A window over Create Feature Lines closes back to it.
                match d.create.as_mut() {
                    Some(w) if w.site_props.is_some() || w.template_edit.is_some() || w.layer_pick => {
                        w.site_props = None;
                        w.template_edit = None;
                        w.layer_pick = false;
                        return;
                    }
                    _ => d.create = None,
                }
            }
            Some(FeatureLineList) => self.dialogs.feature_line_dialogs.list = None,
            Some(FeatureLineCorridor) => self.dialogs.feature_line_dialogs.corridor = None,
            Some(ParcelMisc) => {
                self.dialogs.parcel_dialogs.site_edit = None;
                self.dialogs.parcel_dialogs.table = None;
                // Cancel in the Renumber tool's Site window: back to its path.
                if self.dialogs.parcel_dialogs.renumber.take().is_some_and(|w| w.site_only) {
                    self.parcel_renumber_resume(false);
                }
            }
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
                    Some(s) if s.clouds.is_some() => back_to_surface = true,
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
            Some(Hyperlink) => {
                self.hyperlink_dialog.hyperlink_editor_handles.clear();
                self.hyperlink_dialog.hyperlink_editor_block = None;
                self.hyperlink_dialog.hyperlink_editor_url.clear();
                self.hyperlink_dialog.hyperlink_editor_description.clear();
                self.hyperlink_dialog.hyperlink_editor_mixed = false;
                self.hyperlink_dialog.hyperlink_editor_dirty = false;
                self.hyperlink_dialog.hyperlink_options = Default::default();
            }
            Some(LayerStateEditor) => self.layer_manager.layer_state.close_editor(),
            Some(PluginDialog) => self.plugins.plugin_dialog_state = None,
            Some(Recovery) => self.file_jobs.recovery_report = None,
            _ => {}
        }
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
        if back_to_surface {
            self.active_modal = Some(CreateSurface);
        }
        if back_to_traverse {
            self.active_modal = Some(TraverseAdjust);
        }
        if back_to_grading {
            self.active_modal = Some(Grading);
        }
        if grading_surface_closed {
            self.grading_resume();
        }
        // A 3D Studio import that just ran (or is stopped from its
        // material window) reports each texture map it did not find.
        if !self.dialogs.import_dialogs.tds_maps.is_empty() {
            self.active_modal = Some(TdsMissingMap);
        }
    }

    /// Fire the focus-sweep once when a property field is active, so a
    /// click-away that moved focus off the field (viewport, toolbar, command
    /// line) clears the active-row highlight. Idle (`Task::none()`) unless a
    /// field is active, and the sweep itself keeps the marker whenever the
    /// active field still holds focus — re-firing it on unrelated messages is
    /// cheap and safe.
    fn sync_active_field_if_any(&self) -> Task<Message> {
        if self.tabs[self.active_tab].properties.active_field.is_some() {
            crate::ui::properties::sync_active_field_task()
        } else {
            Task::none()
        }
    }

    /// The drawing in front changed since the plugins were last told (API
    /// v65): tell them which tab is in front now. Checked at the message
    /// boundary, so a tab switch is announced once, whichever way it was made.
    #[cfg(not(target_arch = "wasm32"))]
    fn notify_plugins_tab_activated(&mut self) {
        let tab_id = self.tabs[self.active_tab].id;
        if self.plugin_ui.last_plugin_tab_in_front == Some(tab_id) {
            return;
        }
        self.plugin_ui.last_plugin_tab_in_front = Some(tab_id);
        self.end_typing_in_plugin_panels();
        crate::plugin::v4_support::publish_tab_activated(tab_id);
    }

    /// A layer of the drawing in front changed, or another layout came in
    /// front, whose viewports may show other layers. Another drawing in front
    /// is no change of a layer: `TabActivated` tells of that.
    #[cfg(not(target_arch = "wasm32"))]
    fn notify_plugins_layers_changed(&mut self) {
        use std::hash::{Hash, Hasher};
        let tab = &self.tabs[self.active_tab];
        let mut state = rustc_hash::FxHasher::default();
        tab.scene.session.current_layout.hash(&mut state);
        for layer in tab.scene.session.document.layers.iter() {
            let flags = &layer.flags;
            (&layer.name, flags.off, flags.frozen, flags.locked).hash(&mut state);
        }
        let now = (tab.id, state.finish());
        let before = self.plugin_ui.last_plugin_layers.replace(now);
        if before.is_some_and(|(id, state)| id == now.0 && state != now.1) {
            crate::plugin::v4_support::publish_layers_changed(now.0);
        }
    }

    /// A plugin panel came on screen or left it (closed, behind another pallet,
    /// on a folded edge, no drawing in front): tell the plugin that owns it, so
    /// it does no work for a panel nobody sees. Checked at the message
    /// boundary, so each change is told once, whichever way it was made.
    #[cfg(not(target_arch = "wasm32"))]
    fn notify_plugins_panels_on_screen(&mut self) {
        let on_screen: std::collections::BTreeSet<String> = self
            .plugins
            .plugin_panel_ids
            .iter()
            .map(|(panel_id, number)| (panel_id, crate::ui::dock::PanelId::Plugin(*number)))
            .filter(|(_, id)| self.dock_panel_visible(*id) && self.dock_panel_on_screen(*id))
            .map(|(panel_id, _)| panel_id.clone())
            .collect();
        if on_screen == self.plugin_ui.plugin_panels_on_screen {
            return;
        }
        let before = std::mem::replace(&mut self.plugin_ui.plugin_panels_on_screen, on_screen);
        for panel_id in before.symmetric_difference(&self.plugin_ui.plugin_panels_on_screen) {
            let owner = self.plugin_panels.get(panel_id).and_then(|panel| panel.owner_plugin_id.as_deref());
            if let Some(owner) = owner {
                crate::plugin::v4_support::publish_panel_on_screen(
                    owner,
                    panel_id.clone(),
                    !before.contains(panel_id),
                );
            }
        }
    }

    /// The user picked other objects or another drawing: a plugin panel that
    /// shows them now shows their values, not what was typed for the last ones.
    #[cfg(not(target_arch = "wasm32"))]
    fn end_typing_in_plugin_panels(&mut self) {
        for panel in self.plugin_panels.values_mut() {
            panel.end_typing();
        }
    }

    /// Emit `SelectionChangedV4` to V4 plugins when the active tab's selection
    /// set actually changed since the last broadcast.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn notify_plugins_selection_changed(&mut self) {
        if self.active_tab >= self.tabs.len() {
            return;
        }
        let i = self.active_tab;
        let tab_id = self.tabs[i].id;
        let fingerprint = self.tabs[i].scene.selection_fingerprint();
        let key = (tab_id, fingerprint);
        if self.plugin_ui.last_plugin_selection == Some(key) {
            return;
        }
        self.plugin_ui.last_plugin_selection = Some(key);
        self.end_typing_in_plugin_panels();
        let revision = self.bump_selection_revision(tab_id);
        let handles = self.tabs[i].scene.selected_handles_in_order();
        let document = &self.tabs[i].scene.session.document;
        let (contextual, on) = crate::plugin::registry::plugin_context_tabs(
            &self.plugin_ui.disabled_plugins,
            handles
                .iter()
                .filter_map(|handle| document.get_entity(*handle)),
        );
        self.ribbon.set_plugin_contextual(contextual);
        self.ribbon.set_plugin_context(on);
        // Stage S07: the declared commands' buttons follow the same
        // selection — a command with `applies_to` kinds is enabled exactly
        // while the selection carries one of them.
        crate::plugin::bindings::refresh_declared_command_tools(self);
        // Per-endpoint API routing (v22): digest to v22+ runners, the exact
        // legacy streams (v4..v21 handle list; plain below v4) to older ones.
        crate::plugin::v4_support::publish_selection_changed_versioned(
            tab_id,
            handles.clone(),
            revision,
            true,
        );
        self.control_record_selection_event(&handles);
    }

    /// The revision the selection of `tab_id` was last announced with.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn selection_revision(&self, tab_id: u64) -> u64 {
        let revisions = &self.selection_ui.selection_revision_by_tab;
        revisions.get(&tab_id).copied().unwrap_or(0)
    }

    /// Next monotonic selection revision for `tab_id`, used by the v22
    /// `SelectionChangedDigest` so workers can order/dedup results.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn bump_selection_revision(&mut self, tab_id: u64) -> u64 {
        let entry = self
            .selection_ui
            .selection_revision_by_tab
            .entry(tab_id)
            .or_insert(0);
        *entry += 1;
        *entry
    }

    /// Refresh the shared V4 document after built-in geometry edits. Plugin
    /// writes publish through HostSession immediately; the fingerprint avoids
    /// sending a duplicate notification at this message boundary.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn notify_plugins_document_changed(&mut self) {
        if self.active_tab >= self.tabs.len() {
            return;
        }
        self.notify_plugins_tab_activated();
        self.notify_plugins_panels_on_screen();
        self.notify_plugins_layers_changed();
        let tab = &self.tabs[self.active_tab];
        let epoch = tab.scene.epochs.document_epoch();
        let key = (tab.id, epoch);
        if self.plugin_ui.last_plugin_document == Some(key) {
            return;
        }
        self.plugin_ui.last_plugin_document = Some(key);
        crate::plugin::v4_support::publish_drawing_changed(tab.id, epoch);
        // Publish/correlate the shared snapshot FIRST: the delta below cites
        // exactly the (version, generation) this call published, so a plugin
        // can never be told a snapshot state that was not (or is no longer)
        // the live one. A failed publication is logged, not ignored (P1-18) —
        // the delta then claims NO snapshot and sets `full_refresh_required`.
        let snapshot_result = crate::plugin::v4_support::publish_document_view_v4(
            tab.id,
            &tab.scene.session.document,
        );
        let (snapshot, snapshot_failed) = match &snapshot_result {
            Ok(snapshot) => (snapshot.clone(), false),
            Err(e) => {
                eprintln!("[host] V4 document view failed to publish: {e}");
                (None, true)
            }
        };
        // Same guarded boundary, second surface (API v9): the plain
        // `DocumentChanged` carries the settled geometry epoch to every
        // loaded native plugin through `BuiltinPlugin::on_notification`.
        crate::plugin::v4_support::publish_document_changed(epoch);
        // API v27 exact delta + legacy v13 dirty regions, one publication
        // per endpoint: pre-27 plugins keep the byte-identical Regions
        // stream (the sets deliberately degrade to empty at this built-in
        // boundary — "walk everything"), v27+ plugins receive the exact
        // categorized delta instead.
        let tab = &mut self.tabs[self.active_tab];
        tab.plugin_dirty_overflow = true;
        let fresh = tab.take_document_boundary(snapshot, snapshot_failed);
        crate::plugin::v4_support::publish_document_delta(
            tab.id,
            epoch,
            fresh,
        );
    }

    /// Announce that a whole document became resident in the active tab —
    /// opened from file, created from a template, or loaded by a system open
    /// (API v9). Each tab carries its own pending flag, set only when its
    /// content is wholesale replaced, so neither an edit nor a tab switch can
    /// fire it twice and a reload fires it exactly once. Part of the same
    /// post-message boundary as the selection and document dispatches: runs
    /// after the mutation settles and pending history scopes closed, never
    /// inside history replay or interactive picking.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn notify_plugins_document_opened(&mut self) {
        if self.active_tab >= self.tabs.len() {
            return;
        }
        let i = self.active_tab;
        if self.tabs[i].is_start {
            return;
        }
        if !std::mem::take(&mut self.tabs[i].document_opened_pending) {
            return;
        }
        crate::plugin::v4_support::publish_document_opened(self.tabs[i].id);
    }

    fn trim_inactive_drawing_views(&mut self, previous: Option<u64>) {
        let active_bytes = self.tabs.get(self.active_tab)
            .map_or(0, |tab| tab.scene.retained_view_bytes());
        let mut remaining = crate::scene::IDLE_CPU_VIEW_BUDGET.saturating_sub(active_bytes);
        // Keep the view just left first. Other inactive tabs share what's
        // left of the allowance rather than each having a full allowance.
        let active = self.active_tab;
        let mut inactive: Vec<_> = self.tabs.iter_mut().enumerate()
            .filter(|(index, tab)| *index != active && !tab.is_start)
            .collect();
        inactive.sort_by_key(|(_, tab)| Some(tab.id) != previous);
        for (_, tab) in inactive {
            let bytes = tab.scene.retained_view_bytes();
            if bytes > remaining {
                tab.scene.discard_idle_view_caches();
            } else {
                remaining -= bytes;
            }
        }
    }

    pub fn update(&mut self, msg: Message) -> Task<Message> {
        crate::sys::startup_times::update_tick();
        // Whatever makes another document active (switching, opening,
        // creating or closing a tab), the contextual ribbon tab follows that
        // document's selection.
        let before = self.tabs.get(self.active_tab).map(|tab| tab.id);
        // A cursor position does not change drawing-wide ribbon variables.
        // Keep FRAME/UOSNAP/ATTMODE sync for edits, input and tab changes,
        // not for every mouse packet in a dense scene.
        let inner_msg = unwrap_doc_window(&msg);
        let pointer_motion = matches!(
            inner_msg,
            Message::Viewport(ViewportMsg::Move(_))
                | Message::Pane(PaneMsg::Move(_, _))
                | Message::ViewCube(ViewCubeMsg::CursorMoved(..))
        );
        // A click in the drawing or typing a command hands the keys back
        // from the Layer manager's table and the panel lists.
        if matches!(
            inner_msg,
            Message::Viewport(ViewportMsg::LeftPressAt(_))
                | Message::Viewport(ViewportMsg::LayoutPressAt { .. })
                | Message::Viewport(ViewportMsg::LeftPress)
                | Message::Pane(PaneMsg::Press(_))
                | Message::Pane(PaneMsg::PressAt(..))
                | Message::CommandInput(_)
                | Message::CommandLine(CommandLineMsg::AppendChar(_))
        ) {
            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                tab.layers.keys_active = false;
            }
            self.xref_ui.xref_manager.keys_active = false;
            self.palettes.files_palette.keys_active = false;
            self.panel_lists_release_keys();
            // A click in the drawing between commands takes the next
            // command's keys back from a clicked command line (#5757).
            if !matches!(inner_msg, Message::CommandInput(_) | Message::CommandLine(_))
                && self.tabs[self.active_tab].active_cmd.is_none()
            {
                self.command_line.claimed = false;
            }
        }
        // The attribute editor checks a field as the cursor leaves it.
        if let Some(task) = self.attr_editor_leave_check(&msg) {
            return task;
        }
        let from_options = self.active_modal == Some(super::ModalKind::Options);
        // The viewport chip's outline switch can vanish under a resting
        // pointer (another document or layout, a viewport count change, a
        // narrower window); a removed mouse_area sends no exit, so its hover
        // ends here.
        let outline_switch_before = self.outline_switch_hover.then(|| {
            (
                matches!(
                    &msg,
                    Message::Window(WindowMsg::Resized(..))
                        | Message::OsWindow(OsWindowMsg::Resized(..))
                ),
                self.outline_switch_key(),
            )
        });
        let list_before = self.panel_list_with_keys();
        let mut task = self.update_message(msg);
        self.settle_tool_palette_layer();
        self.settle_panel_list_keys(list_before);
        // The 2D lock (PLANLOCK) checks the view once the message is handled.
        self.enforce_plan_lock();
        task = Task::batch([task, self.ask_about_servers(), self.scroll_plugin_lists()]);
        // A selection or a refresh in the Xref Manager asked for a preview:
        // it decodes on a worker.
        if let Some(request) = self.xref_ui.xref_manager.take_preview_request() {
            let read = self.read_xref_manager_preview_with(
                request,
                crate::ui::window::xref_manager::read_preview,
            );
            task = Task::batch([task, read]);
        }
        if let Some((resized, key)) = outline_switch_before {
            if resized || self.outline_switch_key() != key {
                self.outline_switch_hover = false;
            }
        }
        self.refresh_layer_counts();
        self.ribbon.constraint_annotational = self.constraint_ui.constraint_form_annotational;
        if !pointer_motion {
            self.ribbon.palettes_on = crate::ui::ribbon::widgets::PALETTE_COMMANDS
                .map(|(_, panel)| self.dock_panel_wanted(panel));
            self.refresh_ribbon_toggles();
        }
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            let notices = std::mem::take(&mut tab.scene.annotation_edits.center_notices);
            for notice in notices {
                self.command_line.push_output(&notice);
            }
            for notice in std::mem::take(&mut tab.scene.view_marks.notices) {
                self.command_line.push_info(&notice);
            }
            tab.scene.watch_civil_followers();
            for left in std::mem::take(&mut tab.scene.civil_follow.notices) {
                self.command_line.push_error(&match left.reason {
                    None => crate::tf!("Corridor {} is out of date: it keeps the sections the drawing holds, because rebuilding it here would lose some of them.", left.name),
                    Some(reason) => crate::tf!("Corridor {} was not rebuilt: {}.", left.name, reason),
                });
            }
            for failed in std::mem::take(&mut tab.scene.composite_rebuilds.notices) {
                self.command_line.push_error(&crate::tf!(
                    "Composite surface \"{}\" was not updated and keeps its old shape: {}.",
                    failed.name,
                    failed.reason
                ));
            }
        }
        self.refresh_surface_explorer();
        // A window opened from Options (shortcuts, aliases, a colour, units,
        // plot, plugins) is its child: closing it comes back to Options.
        if from_options
            && self.active_modal.is_some()
            && self.active_modal != Some(super::ModalKind::Options)
        {
            self.options_dialog.options_child = self.active_modal;
        } else if self.options_dialog.options_child.is_some_and(|child| {
            // Parked between two messages it is still open.
            let parked = self.tool_open(child) && self.tool_ui.tool_focus != Some(child);
            self.active_modal != Some(child) && !parked
        }) {
            // It closed some other way (OK, Apply): Options comes back too.
            self.options_dialog.options_child = None;
            if self.active_modal.is_none() {
                self.active_modal = Some(super::ModalKind::Options);
                self.reset_modal_geometry();
            }
        }
        // What a message changed is only known while it is handled, also when
        // it returned early.
        self.block_dialogs.block_palette.change_hint = Default::default();
        // A dock change leaves the drawing where it was on screen, and the
        // viewport's size follows dock and window changes at once.
        self.dock_keep_view();
        self.sync_view_frame_rows();
        // Thumbnails the block palette asked for are read in the background.
        task = Task::batch([task, self.palette_thumbnail_task()]);
        // A script waiting on an open or a save goes on once it is done,
        // however that open or save ended.
        if self.scripts.script_paused && !self.script_busy() {
            self.scripts.script_paused = false;
            task = Task::batch([task, Task::done(Message::Script(ScriptMsg::Pump))]);
        }
        self.restore_dynamic_ucs_after_command();
        self.sync_block_visibility_display();
        for tab in &mut self.tabs {
            let handles = tab
                .active_cmd
                .as_ref()
                .and_then(|command| command.preview_extras())
                .map(|extras| extras.highlighted_entities())
                .unwrap_or_default();
            tab.scene.set_command_highlights(&handles);
            tab.scene.refresh_followed_sources();
        }
        if self.tabs.get(self.active_tab).map(|tab| tab.id) != before {
            self.sync_underlay_tab();
            self.trim_inactive_drawing_views(before);
        }
        if !pointer_motion {
            self.sync_frame_dropdown();
        }
        let block_editing = self
            .tabs
            .get(self.active_tab)
            .is_some_and(|tab| tab.active_block_edit.is_some());
        let testing = self
            .tabs
            .get(self.active_tab)
            .is_some_and(|tab| tab.block_test.is_some());
        if testing {
            self.ribbon.set_block_editing(false);
            self.ribbon.set_block_testing(true);
        } else {
            self.ribbon.set_block_testing(false);
            self.ribbon.set_block_editing(block_editing);
        }
        let cells_picked = !testing
            && !block_editing
            && self
                .tabs
                .get(self.active_tab)
                .is_some_and(|tab| tab.scene.session.selection_set.table_cells.is_some());
        self.ribbon.set_table_cell_context(cells_picked);
        // The Text Editor tab follows the in-place text editor, the Hatch
        // tab the running hatch command or the one selected hatch.
        if !pointer_motion {
            // The Layout tab comes first: the tabs a selection or an editor
            // opens go over it.
            self.sync_layout_tab(testing || block_editing);
            self.sync_text_editor_ribbon();
            let blocked = testing
                || block_editing
                || cells_picked
                || crate::ui::ribbon::text_editor::open();
            self.sync_hatch_ribbon(blocked);
            self.sync_power_dim_ribbon();
            // The Image tab follows a selection of raster images only.
            self.sync_image_tab(blocked);
        }
        // The ribbon light follows the pane that is actually rendered, so a
        // session ending, a clean screen or another tab closes the light with it.
        self.ribbon.show_parameters_manager =
            self.dock_panel_visible(crate::ui::dock::PanelId::ParametersManager);
        self.ribbon.show_authoring_palettes =
            self.dock_panel_visible(crate::ui::dock::PanelId::AuthoringPalettes);
        self.ribbon.show_tool_palettes =
            self.dock_panel_visible(crate::ui::dock::PanelId::ToolPalettes);
        self.ribbon.show_viewport_highlight = self.theme.model_space.viewport_hover_highlight;
        task
    }

    /// What decides whether the viewport chip with its outline switch is on
    /// screen: the document, its layout and the number of model viewports.
    fn outline_switch_key(&self) -> Option<(u64, String, usize)> {
        self.tabs.get(self.active_tab).map(|tab| {
            (
                tab.id,
                tab.scene.session.current_layout.clone(),
                tab.scene.view_state.model_tiles.borrow().len(),
            )
        })
    }

    /// A dynamic UCS lasts for the command that set it: once that tab's
    /// command has ended, the UCS it replaced comes back.
    fn restore_dynamic_ucs_after_command(&mut self) {
        let Some((tab_id, _)) = self.drafting_settings.dynamic_ucs_restore else {
            return;
        };
        let Some(i) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
            self.drafting_settings.dynamic_ucs_restore = None;
            return;
        };
        if self.tabs[i].active_cmd.is_some() {
            return;
        }
        if let Some((_, saved)) = self.drafting_settings.dynamic_ucs_restore.take() {
            self.tabs[i].active_ucs = saved;
            self.tabs[i].sync_ucs_to_scene();
        }
    }

    /// The Frames list on the ribbon shows the active drawing's frame state
    /// (FRAME), however it was changed: the list, a command, undo or another
    /// drawing.
    fn sync_frame_dropdown(&mut self) {
        let Some(tab) = self.tabs.get(self.active_tab).filter(|tab| !tab.is_start) else {
            return;
        };
        let current = match crate::scene::frame::master_mode(
            &tab.scene.session.document,
            self.prefs.image_frame,
        ) {
            0 => "FRAMES0",
            1 => "FRAMES1",
            2 => "FRAMES2",
            _ => "FRAMES3",
        };
        self.ribbon.set_dropdown_current("FRAMES_DROPDOWN", current);
        let uosnap = match crate::scene::model::pdf_vector::uosnap() {
            0 => "UOSNAP0",
            1 => "UOSNAP1",
            _ => "UOSNAP2",
        };
        self.ribbon.set_dropdown_current("UOSNAP_DROPDOWN", uosnap);
        let attmode = match tab.scene.session.document.header.attribute_visibility {
            0 => "ATTMODE0",
            2 => "ATTMODE2",
            _ => "ATTMODE1",
        };
        self.ribbon
            .set_dropdown_current("ATTMODE_DROPDOWN", attmode);
        // Annotate > Text: TEXTSIZE (unless it is being typed in) and
        // TEXTLAYER.
        if !self.ribbon.text_height_editing {
            self.ribbon.text_height =
                crate::modules::annotate::text_height_label(&tab.scene.session.document.header);
        }
        self.ribbon.text_layer =
            crate::io::drawing_variable(&tab.scene.session.document, "TEXTLAYER")
                .unwrap_or_default();
        self.ribbon.dim_layer =
            crate::io::drawing_variable(&tab.scene.session.document, "DIMLAYER")
                .filter(|layer| layer.trim() != ".")
                .unwrap_or_default();
        self.ribbon.mleader_layer =
            crate::io::drawing_variable(&tab.scene.session.document, "MLEADERLAYER")
                .filter(|layer| layer.trim() != ".")
                .unwrap_or_default();
        self.ribbon.center_layer = tab.scene.centerline_settings().layer;
        if self.ribbon.center_layer.trim() == "." {
            self.ribbon.center_layer.clear();
        }
    }

    /// An arrow key in the list of the open dialog. `None` when the dialog
    /// has no list keys, or the key is not one of its keys: the key then goes
    /// on to the modal key filter.
    fn modal_list_arrow(&mut self, msg: &Message) -> Option<Task<Message>> {
        if self.active_modal == Some(super::ModalKind::CompositeSurface) {
            return self.composite_surface_arrow(msg);
        }
        let (direction, shift) = list_arrow(msg)?;
        match (self.active_modal?, direction, shift) {
            (kind, ArrowKey::Up | ArrowKey::Down, false) if self.has_style_list_keys(kind) => {
                Some(self.style_list_arrow(kind, direction))
            }
            (super::ModalKind::LinetypeManager, ArrowKey::Up, false) => {
                Some(self.linetype_list_step(false))
            }
            (super::ModalKind::LinetypeManager, ArrowKey::Down, false) => {
                Some(self.linetype_list_step(true))
            }
            (
                super::ModalKind::AttMan
                | super::ModalKind::AttributeEditor
                | super::ModalKind::BlockCycleOrder
                | super::ModalKind::BlockVisibility
                | super::ModalKind::BlockEditPicker,
                ArrowKey::Up | ArrowKey::Down,
                false,
            ) => Some(self.block_list_step(direction)),
            (super::ModalKind::PointStyle, direction, false) => {
                Some(self.point_style_arrow(direction))
            }
            (super::ModalKind::LayerStateManager, ArrowKey::Up | ArrowKey::Down, false) => {
                Some(self.layer_state_list_step(direction))
            }
            (super::ModalKind::LayoutManager, ArrowKey::Up | ArrowKey::Down, false) => {
                Some(self.layout_manager_list_step(direction))
            }
            (super::ModalKind::Rename, ArrowKey::Up | ArrowKey::Down, false) => {
                Some(self.rename_list_step(direction))
            }
            (super::ModalKind::Plotstyle, ArrowKey::Up | ArrowKey::Down, false) => {
                Some(self.plotstyle_list_step(direction))
            }
            (
                kind @ (super::ModalKind::FindReplace
                | super::ModalKind::Cui
                | super::ModalKind::PluginManager
                | super::ModalKind::PointGroup
                | super::ModalKind::Spell
                | super::ModalKind::SurfaceList
                | super::ModalKind::ViewTemplates),
                ArrowKey::Up | ArrowKey::Down,
                false,
            ) => Some(self.tool_list_step(kind, direction)),
            (super::ModalKind::AnnoObjectScale, ArrowKey::Up | ArrowKey::Down, shift) => {
                Some(self.anno_object_arrow(direction, shift))
            }
            _ => None,
        }
    }

    fn update_message(&mut self, msg: Message) -> Task<Message> {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            crate::entities::common::set_unit_context(
                crate::entities::common::UnitContext::from_header(
                    &tab.scene.session.document.header,
                ),
            );
        }
        self.follow_view_spacing();
        // `$name`, `ans` and `getvar(...)` in typed values read QuickCalc and the
        // drawing through these lookups.
        self.refresh_entry_lookups();
        self.control_observe_user_message(&msg);
        let perf_started = crate::perf::enabled().then(Instant::now);
        let perf_label = perf_message_label(&msg);
        let perf_other_variant =
            (perf_started.is_some() && perf_label == "other").then(|| perf_variant_name(&msg));
        // Keep the stable tab id because dispatch may switch or close tabs.
        let perf_edit_before = perf_started.map(|started| {
            let tab = &self.tabs[self.active_tab];
            (started, tab.id, tab.scene.epochs.geometry_epoch)
        });
        // The Select Color panel can open on top of another dialog, so it
        // takes the keyboard first: Esc cancels, Enter confirms, the arrows
        // walk the index palette, and every other keystroke is swallowed.
        if self.colors.color_picker.is_some() {
            use crate::ui::color_select::ColorPickerMsg;
            match &msg {
                Message::CommandLine(CommandLineMsg::Escape) => {
                    return self.update(Message::ColorPicker(ColorPickerMsg::Cancel));
                }
                Message::CommandLine(CommandLineMsg::Finalize) => {
                    return self.update(Message::ColorPicker(ColorPickerMsg::Ok));
                }
                Message::Shortcut(ShortcutMsg::Pressed(key)) => match key.rsplit('+').next() {
                    Some("ESCAPE") => {
                        return self.update(Message::ColorPicker(ColorPickerMsg::Cancel));
                    }
                    Some("ENTER" | "RETURN") => {
                        return self.update(Message::ColorPicker(ColorPickerMsg::Ok));
                    }
                    Some("TAB") => {
                        return crate::ui::color_select::picker::focus_step(
                            !key.contains("SHIFT+"),
                        );
                    }
                    _ => {}
                },
                Message::ArrowKeyPressed { direction, .. } => {
                    return self.update(Message::ColorPicker(ColorPickerMsg::Arrow(*direction)));
                }
                _ => {}
            }
            if is_modal_blocked_key_msg(&msg) {
                return Task::none();
            }
        }
        // A modal dialog must capture the keyboard the same way it already
        // captures the mouse. Otherwise keystrokes from the global key
        // subscription leak past the modal into the command line and fire as
        // commands once the dialog closes. While a modal is open, Escape
        // closes it and every other keystroke-derived message is swallowed;
        // the modal's own text fields keep working because they emit their own
        // (non-blocked) messages. (#126)
        self.note_style_list_keys(&msg);
        if let Some(task) = self.modal_list_arrow(&msg) {
            return task;
        }
        // F3 and Shift+F3 do nothing while the Customize window is open.
        if self.active_modal == Some(super::ModalKind::Cui)
            && matches!(&msg, Message::Shortcut(ShortcutMsg::Pressed(key))
                if matches!(key.as_str(), "F3" | "SHIFT+F3"))
        {
            return Task::none();
        }
        // Esc while a toolbar is dragged puts it back where it was, and
        // closes an open flyout.
        if self.toolbars_ui.open_flyout.is_some()
            && (matches!(msg, Message::CommandLine(CommandLineMsg::Escape))
                || matches!(&msg, Message::Shortcut(ShortcutMsg::Pressed(key)) if key.rsplit('+').next() == Some("ESCAPE")))
        {
            return self.update_toolbars(crate::ui::toolbars::Msg::FlyoutClose);
        }
        if self.toolbars_ui.gesture.is_some()
            && (matches!(msg, Message::CommandLine(CommandLineMsg::Escape))
                || matches!(&msg, Message::Shortcut(ShortcutMsg::Pressed(key)) if key.rsplit('+').next() == Some("ESCAPE")))
        {
            return self.update_toolbars(crate::ui::toolbars::Msg::Cancel);
        }
        if let Some(kind) = self.active_modal {
            // Tab and Shift+Tab move between the dialog's text fields; the
            // key is not swallowed with the other shortcuts below.
            if let Message::Shortcut(ShortcutMsg::Pressed(key)) = &msg {
                if matches!(key.as_str(), "TAB" | "SHIFT+TAB") {
                    return crate::ui::modal::dialog_focus_step(kind, key == "TAB");
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            if self.active_modal == Some(super::ModalKind::DocxDrop)
                && (matches!(
                    &msg,
                    Message::CommandLine(CommandLineMsg::Submit | CommandLineMsg::Finalize)
                ) || matches!(&msg, Message::Shortcut(ShortcutMsg::Pressed(key))
                    if matches!(key.as_str(), "ENTER" | "RETURN")))
            {
                return self.choose_docx_drop(true);
            }
            #[cfg(not(target_arch = "wasm32"))]
            if self.active_modal == Some(super::ModalKind::SpreadsheetDrop)
                && (matches!(
                    &msg,
                    Message::CommandLine(CommandLineMsg::Submit | CommandLineMsg::Finalize)
                ) || matches!(&msg, Message::Shortcut(ShortcutMsg::Pressed(key))
                    if matches!(key.as_str(), "ENTER" | "RETURN")))
            {
                return self.choose_spreadsheet_drop(false);
            }
            // Customize: Enter imports what is ticked. Its other dialogs have
            // a field that takes Enter itself.
            if kind == super::ModalKind::Cui
                && (matches!(msg, Message::CommandLine(CommandLineMsg::Submit))
                    || matches!(&msg, Message::Shortcut(ShortcutMsg::Pressed(key)) if key == "ENTER"))
                && self.cui_editor.as_ref().is_some_and(|state| {
                    use crate::ui::window::cui_editor::Dialog;
                    matches!(state.dialog, Some(Dialog::Import(_)))
                })
            {
                return self.update_cui_editor(crate::ui::window::cui_editor::Msg::DialogOk);
            }
            if self.active_modal == Some(super::ModalKind::Unsaved) {
                let letter = match &msg {
                    Message::CommandLine(CommandLineMsg::AppendChar(s))
                        if s.chars().count() == 1 =>
                    {
                        s.chars().next().map(|c| c.to_ascii_uppercase())
                    }
                    Message::Shortcut(ShortcutMsg::Pressed(key)) if key.len() == 1 => {
                        key.chars().next()
                    }
                    // Enter takes the default answer, Save.
                    Message::CommandLine(CommandLineMsg::Submit) => Some('S'),
                    Message::Shortcut(ShortcutMsg::Pressed(key)) if key == "ENTER" => Some('S'),
                    _ => None,
                };
                // In the quit list Enter applies the ticks as they are.
                let enter = matches!(&msg, Message::CommandLine(CommandLineMsg::Submit))
                    || matches!(&msg, Message::Shortcut(ShortcutMsg::Pressed(key)) if key == "ENTER");
                let answer = match letter {
                    Some('S') if enter && self.quit_list_shown() => {
                        Some(Message::UnsavedDialog(UnsavedDialogMsg::Apply))
                    }
                    Some('S') => Some(Message::UnsavedDialog(UnsavedDialogMsg::Save)),
                    Some('N') => Some(Message::UnsavedDialog(UnsavedDialogMsg::Discard)),
                    Some('C') => Some(Message::UnsavedDialog(UnsavedDialogMsg::Cancel)),
                    _ => None,
                };
                if let Some(answer) = answer {
                    return self.update(answer);
                }
            }
            if matches!(msg, Message::CommandLine(CommandLineMsg::Escape))
                || matches!(&msg, Message::Shortcut(ShortcutMsg::Pressed(key)) if key.rsplit('+').next() == Some("ESCAPE"))
            {
                // A question or short form open in the dialog takes Escape
                // first: it closes, and the next Escape closes the dialog.
                if let Some(cancel) = self.dialog_escape_answer(kind) {
                    return self.update(cancel);
                }
                // Customize: Esc closes its open dialog or menu first; the
                // next Esc closes the window.
                if self.active_modal == Some(super::ModalKind::Cui) {
                    if let Some(state) = self.cui_editor.as_ref() {
                        let close = if state.dialog.is_some() {
                            Some(crate::ui::window::cui_editor::Msg::Dialog(None))
                        } else if state.tree_menu.is_some() || state.add_menu {
                            Some(crate::ui::window::cui_editor::Msg::MenuClose)
                        } else if state.list.is_some() {
                            Some(crate::ui::window::cui_editor::Msg::List(None))
                        } else {
                            None
                        };
                        if let Some(close) = close {
                            return self.update_cui_editor(close);
                        }
                        // On the keys and aliases pages it first takes out a
                        // new row that is not finished.
                        use crate::ui::window::cui_editor::Node;
                        match state.node {
                            Node::Aliases if self.alias_editor.alias_pending_add => {
                                return self.update(Message::Alias(AliasMsg::EditorDraftCancel));
                            }
                            Node::Keyboard if self.shortcut_editor.shortcut_pending_add => {
                                return self
                                    .update(Message::Shortcut(ShortcutMsg::CaptureCancel));
                            }
                            _ => {}
                        }
                    }
                }
                if self.active_modal == Some(super::ModalKind::BlockDefinition) {
                    if let Some(ref mut state) = self.block_dialogs.block_definition {
                        if state.confirm_redefine.is_some() {
                            state.confirm_redefine = None;
                            return Task::none();
                        }
                        if state.error_message.is_some() {
                            state.error_message = None;
                            return Task::none();
                        }
                    }
                }
                if self.active_modal == Some(super::ModalKind::WriteBlock) {
                    if let Some(ref mut state) = self.dialogs.wblock {
                        if state.error_message.is_some() {
                            state.error_message = None;
                            return Task::none();
                        }
                    }
                }
                // Esc closes an open date field's calendar first; the next
                // Esc closes the dialog (and drops what was typed).
                if self.active_modal == Some(super::ModalKind::PluginDialog)
                    && (self
                        .plugins
                        .plugin_dialog_state
                        .as_mut()
                        .is_some_and(|state| state.open_calendar.take().is_some())
                        || self.escape_closed_a_calendar())
                {
                    return Task::none();
                }
                // Likewise a field that reports Enter, such as a search field:
                // Esc empties it first, and the plugin hears of it.
                if self.active_modal == Some(super::ModalKind::PluginDialog) {
                    let state = self.plugins.plugin_dialog_state.as_ref();
                    if let Some(id) = state.and_then(|state| state.field_to_empty()) {
                        return self.update(Message::PluginDialog(PluginDialogMsg::TextChange(id, String::new())));
                    }
                }
                return self.update(Message::CloseModal);
            }
            // Enter presses the dialog's default button.
            if matches!(msg, Message::CommandLine(CommandLineMsg::Finalize))
                || matches!(&msg, Message::Shortcut(ShortcutMsg::Pressed(key)) if matches!(key.rsplit('+').next(), Some("ENTER" | "RETURN")))
            {
                return match self.dialog_enter_answer(kind) {
                    Some(answer) => self.update(answer),
                    None => Task::none(),
                };
            }
            // The help key opens the page of the dialog that is up.
            if let Message::Shortcut(ShortcutMsg::Pressed(key)) = &msg {
                if self
                    .shortcut_editor
                    .shortcut_bindings
                    .get(key)
                    .is_some_and(|action| action.eq_ignore_ascii_case("HELP"))
                {
                    let topic = self.help_context();
                    return self.open_help(topic.as_deref());
                }
            }
            if is_modal_blocked_key_msg(&msg) {
                return Task::none();
            }
        }
        // Tab in a Properties field applies it and moves to the next field
        // (Shift+Tab: the previous one) instead of cycling Dynamic Input.
        if let Message::Shortcut(ShortcutMsg::Pressed(key)) = &msg {
            if matches!(key.as_str(), "TAB" | "SHIFT+TAB") {
                if let Some(task) = self.prop_tab(key == "TAB") {
                    return task;
                }
            }
        }
        // After a click in the Surface Explorer's list, ↑/↓ move through
        // its rows and Ctrl+↑/↓ move a composite's source (#4772).
        if let Message::ArrowKeyPressed {
            direction: direction @ (crate::app::ArrowKey::Up | crate::app::ArrowKey::Down),
            shortcut,
            ..
        } = &msg
        {
            let ctrl = shortcut.to_ascii_uppercase().contains("CTRL+");
            if let Some(task) = self.surface_explorer_arrow(*direction, ctrl) {
                return task;
            }
        }
        // After a click in the Layer manager's table, ↑/↓ move through its
        // rows (#2610).
        if let Message::ArrowKeyPressed {
            direction: direction @ (crate::app::ArrowKey::Up | crate::app::ArrowKey::Down),
            extend_selection,
            ..
        } = &msg
        {
            let down = matches!(direction, crate::app::ArrowKey::Down);
            if let Some(task) = self.layer_manager_arrow(down, *extend_selection) {
                return task;
            }
            // After a click in the Files palette's or the External
            // References list.
            if let Some(task) = self.files_palette_arrow(*direction) {
                return task;
            }
            if let Some(task) = self.xref_manager_arrow(*direction) {
                return task;
            }
            if let Some(task) = self.panel_lists_arrow(*direction) {
                return task;
            }
        }
        // After a click in the Quick Profile pallet across an alignment, the
        // arrows step along it.
        if let Message::ArrowKeyPressed { direction, .. } = &msg {
            if let Some(task) = self.quick_profile_arrow(*direction) {
                return task;
            }
        }
        // With Dynamic Input on, Down opens the running command's options at
        // the cursor, the first one highlighted; arrows and Enter then drive
        // that menu.
        if let Message::ArrowKeyPressed {
            direction: crate::app::ArrowKey::Down,
            ..
        }
        | Message::CommandLine(CommandLineMsg::ArrowProbe {
            direction: crate::app::ArrowKey::Down,
            ..
        }) = &msg
        {
            if !self.context_menu_open() {
                if let Some(task) = self.open_dynamic_options() {
                    return task;
                }
            }
        }
        // Enter (or Space) closes the overlapping-objects list keeping its
        // pick instead of reaching the command line.
        if self.selection_ui.cycle_candidates.is_some() && matches!(msg, Message::CommandLine(CommandLineMsg::Finalize)) {
            return self.update_selection_cycle(crate::ui::popup::cycle_popup::SelectionCycleMsg::Accept);
        }
        // The open right-click context menu owns the keyboard the same way:
        // arrows / Enter / mnemonic letters drive it, any other key closes it
        // and falls through to the command line (the behaviour of commercial solutions).
        if self.context_menu_open() {
            if let Some(task) = self.intercept_context_menu_key(&msg) {
                return task;
            }
        }
        // The open quad cursor menu owns the keyboard the same way: Escape
        // closes it, Enter picks the primary item, Tab cycles its panels and
        // the digits 1–9 pick them; any other key closes it and falls
        // through to the command line.
        if self.quad_open() {
            if let Some(task) = self.intercept_quad_key(&msg) {
                return task;
            }
        }
        if let Some(task) = self.rollover_key(&msg) {
            return task;
        }
        // After a press in a panel, Tab steps through its fields.
        if let Some(task) = self.panel_tab(&msg) {
            return task;
        }
        // An open property list owns Escape, Enter and the arrows: without
        // this they reach the command line or the viewport and dismiss the
        // selection the list was opened for. A list whose panel is hidden or
        // tucked away — collapsed on an auto-hiding edge, behind another
        // group's tab, collapsed while floating — is not on screen, so it
        // must not keep the guard on.
        let panel = &self.tabs[self.active_tab].properties;
        let shown = |quick: bool| {
            if quick {
                self.quick_properties_shown(self.active_tab)
            } else {
                let id = crate::ui::dock::PanelId::Properties;
                self.dock_panel_visible(id) && self.dock_panel_on_screen(id)
            }
        };
        let picker_shown = panel
            .open_block_picker
            .is_some_and(|(_, quick)| shown(quick))
            || panel.open_choice.is_some_and(|(_, quick)| shown(quick));
        if picker_shown || self.block_dialogs.block_picker_dismissed {
            if let Some(task) = self.intercept_property_list_key(&msg) {
                return task;
            }
        }
        // A coalesced pointer move may still be owed an answer, and
        // `last_move_pos` carries the cursor for whoever asks next: a bare
        // `ViewportLeftPress` (the overlay click-catchers, and the presses the
        // control API scripts) resolves its point from there, and only an
        // answered move writes it. Answer the withheld position first, so the
        // order stays the order the pointer reported — the hazard
        // `on_snap_dwell_tick` documents is a replay that lands *after*.
        #[cfg(all(test, not(target_arch = "wasm32")))]
        let undo_guard = undo_record_guard::begin_message(self, &msg);
        let owed = self.flush_owed_pointer_move(&msg);
        let only_a_look_at_the_map = super::live_map::is_a_look(&msg);
        let task = Task::batch([owed, self.update_inner(msg)]);
        let task = Task::batch([task, self.run_waiting_graph()]);
        let perf_dispatch_ms = crate::perf::elapsed_ms(perf_started);
        #[cfg(not(target_arch = "wasm32"))]
        self.publish_command_state();
        self.refresh_gpu_status();
        let task = Task::batch([task, self.rollover_check()]);
        if self.palettes.graphic_attributes.tracks_selection() {
            let selected = self.tabs[self.active_tab].scene.selected_handles_in_order();
            self.palettes.graphic_attributes.retain_selection(&selected);
        }
        self.show_next_startup_modal();
        // A Restore-all batch finished settling on this message: now that
        // the last restored open has inserted its tab, focus the tab the
        // remembered session had active (web session memory).
        #[cfg(target_arch = "wasm32")]
        if self.web.web_session_focus_pending {
            self.web.web_session_focus_pending = false;
            return self.select_remembered_session_tab();
        }
        self.sync_open_command_history();
        // Close the document-level first-touch transaction started by
        // push_undo_snapshot at this message boundary.
        self.finish_all_pending_history();
        #[cfg(all(test, not(target_arch = "wasm32")))]
        undo_record_guard::end(self, undo_guard);
        if self.tabs[self.active_tab].active_cmd.is_none() {
            self.tool_ui.tool_palettes.placing = None;
        }
        // After every message, mirror the active command step's prompt so
        // its history line stays pinned (non-fading) until the step changes.
        // A pending client pick (`user_select` / `getpoint`) pins its labeled
        // request line the same way while no command owns the prompt.
        // A plugin command waiting for its frame names itself (#3650).
        let prompt = self
            .plugin_frame_prompt()
            .or_else(|| {
                self.tabs[self.active_tab].active_cmd.as_ref().map(|c| {
                    match (&self.point_ui.point_name, c.point_field()) {
                        // The point name the point creation settings ask is
                        // the step's line, not the command's own field.
                        (crate::app::civil::PointName::Asking, Some(_)) => {
                            crate::t!("Enter a point name:").into_owned()
                        }
                        _ => c.prompt(),
                    }
                })
            })
            // A step with nothing to ask yet keeps no line.
            .filter(|prompt| !prompt.is_empty())
            .or_else(|| self.palettes.graphic_attributes.fill_close_prompt())
            .or_else(|| self.pending_pick_label());
        // In Remove mode a selection step asks "Remove objects:" in place of
        // its own wording, whatever the command, until Add turns it back.
        let gathering = self.tabs[self.active_tab]
            .active_cmd
            .as_ref()
            .is_some_and(|c| {
                c.selection_gathering()
                    .is_some_and(|cap| cap.is_selection_gathering())
            });
        let prompt = match prompt {
            Some(p) if gathering && self.selection_ui.select_remove_mode => {
                Some(match p.split_once("  ") {
                    Some((cmd, _)) => crate::t!("%{cmd}  Remove objects:", cmd = cmd).into_owned(),
                    None => crate::t!("Remove objects:").into_owned(),
                })
            }
            other => other,
        };
        // A clicked box waiting for its opposite corner asks for it, with the
        // paths that may take its place as its options.
        let box_step = self.box_corner_step();
        let prompt = match &box_step {
            Some((text, _)) => Some(text.clone()),
            None => prompt,
        };
        // After each "N found" line the selection step asks again, under it.
        if std::mem::take(&mut self.selection_ui.selection_reprompt) && gathering {
            self.command_line.set_step_prompt(None);
        }
        if self.tabs[self.active_tab].active_cmd.is_some() {
            self.command_line.claim_used = self.command_line.claimed;
        } else if std::mem::take(&mut self.command_line.claim_used) {
            self.command_line.claimed = false;
        }
        self.command_line.set_step_prompt(prompt);
        // Mirror the step's clickable options so they render as buttons (#304).
        let opts = box_step
            .map(|(_, options)| options)
            .or_else(|| {
                self.tabs[self.active_tab]
                    .active_cmd
                    .as_ref()
                    .map(|c| c.options())
            })
            .or_else(|| {
                self.palettes
                    .graphic_attributes
                    .pending_fill_close
                    .as_ref()
                    .map(|_| {
                        vec![
                            crate::command::CmdOption::new("Yes", "Y"),
                            crate::command::CmdOption::new("No", "N"),
                        ]
                    })
            })
            .unwrap_or_default();
        self.command_line.set_step_options(opts);
        // The status bar's QUAD field mirrors the live quad display flags —
        // the bar has no other path to the app's settings, and one message
        // arriving is one chance too many to render a stale pill.
        self.status_bar.quad = crate::ui::popup::quad_status::QuadStatusFlags {
            on: self.prefs.quad,
            on_hover: self.prefs.quad_on_hover,
            on_select: self.prefs.quad_on_select,
            on_right_click: self.prefs.quad_on_right_click,
            suppress_hover_when_selection: self.prefs.quad_suppress_hover_when_selection,
        };
        // Persist UI preferences whenever a toggle changes them (issue #68).
        self.persist_settings_if_changed();
        // The block panel watches the drawing's block list and rebuilds its
        // thumbnails whenever the names change (BLOCK define, file open, …).
        self.refresh_block_palette_if_stale();
        if self.panels_shown.show_block_palette {
            self.ensure_block_previews();
        }
        if self.block_gallery_open() {
            self.ensure_gallery_previews();
        }
        // What this message changed is only known while it is handled.
        self.block_dialogs.block_palette.change_hint = Default::default();
        // The Reference Manager watches the active drawing and re-scans when
        // the palette is open on another tab's entries.
        self.refresh_xref_manager_if_stale();
        // The palette can retain its selected row across opening or a refresh.
        // Inspect that row on this boundary, just as an explicit first click does.
        let task = if self.panels_shown.show_external_references
            && self.xref_ui.xref_manager.ifc_details.is_none()
        {
            Task::batch([task, self.select_ifc_reference_details()])
        } else {
            task
        };
        // Count mode recolours its references after the drawing changes.
        self.refresh_count_if_stale();
        // The Geometry Cleanup palette scans its objects again; a large scan
        // starts off the UI thread.
        self.refresh_geometry_cleanup_if_stale();
        // The Selection Sets palette builds its rows again when a set, a
        // layer or an object changed.
        self.refresh_named_selections_palette();
        // What the Visibility States palette fades follows every change.
        if self.palettes.bricscad_visibility.show_hidden {
            self.apply_named_selection_reveal();
        }
        self.refresh_keynotes_palette();
        self.refresh_view_templates_window();
        let task = Task::batch([task, self.geometry_cleanup_start_job()]);
        #[cfg(not(target_arch = "wasm32"))]
        let task = Task::batch([task, self.take_plugin_embed_picture_tasks()]);
        // Let V4 plugins observe selection changes that happened while handling
        // this message (picking, window select, QSELECT, SELECTALL, grip edits,
        // and plugin request draining).
        #[cfg(not(target_arch = "wasm32"))]
        self.notify_plugins_selection_changed();
        #[cfg(not(target_arch = "wasm32"))]
        self.notify_plugins_document_changed();
        // A message may also have installed a whole document into a tab (file
        // open, template new); announce it on the same boundary (API v9).
        #[cfg(not(target_arch = "wasm32"))]
        self.notify_plugins_document_opened();
        self.follow_live_map(only_a_look_at_the_map);
        // The `N found, M total` count belongs to the command that gathered
        // it; the next command, even one boxed at the same address, starts
        // from nothing.
        if self.tabs[self.active_tab].active_cmd.is_none() {
            self.selection_ui.selection_report = None;
        }
        // OTRACK acquires tracking points only while a command or grip drag is
        // running; drop them once neither is active so the temporary tracking
        // points / vectors disappear when the command ends (issue #64). A grip
        // drag's polar/ortho guide sets the vector with no tracking point, so
        // it is dropped too (#1456), and so is an acquired Parallel
        // reference, whose ∥ marker otherwise stays on the drawing (#4741).
        let i = self.active_tab;
        if self.tabs[i].active_cmd.is_none()
            && self.tabs[i].active_grip.is_none()
            && (!self.snapper.tracking_points.is_empty()
                || self.otrack.otrack_active.is_some()
                || self.snapper.parallel_ref.is_some())
        {
            self.snapper.clear_tracking();
            self.otrack.otrack_active = None;
            self.otrack.otrack_cross = None;
            self.otrack.otrack_kind = None;
        }
        // The guides drawn as preview wires belong to the point prompt too. Most
        // commands drop their whole preview as they end; one that does not left
        // its tracking line in the drawing for good (#6374).
        if self.tabs[i].active_cmd.is_none() && self.tabs[i].active_grip.is_none() {
            let is_guide = |wire: &crate::scene::WireModel| {
                matches!(&*wire.name, "__otrack_guide__" | "__polar_guide__")
            };
            if self.tabs[i].scene.previews.preview_wires.iter().any(is_guide) {
                let mut wires = std::mem::take(&mut self.tabs[i].scene.previews.preview_wires);
                wires.retain(|wire| !is_guide(wire));
                self.tabs[i].scene.set_preview_wires(wires);
            }
        }
        // The hovered-centre cue belongs to the point prompt that found it:
        // kept past it, it came back at the next command's first prompt, in
        // whichever drawing, until the cursor passed near it (#5641).
        if self.tabs[i].active_cmd.is_none() && self.tabs[i].active_grip.is_none() {
            self.snapper.centre_cue = None;
        }
        if let Some((started, tab_id, before)) = perf_edit_before {
            if let Some(tab) = self.tabs.iter().find(|tab| tab.id == tab_id) {
                if tab.scene.epochs.geometry_epoch != before {
                    tab.scene.record_nav_perf_caused(
                        crate::scene::NavPerfOp::Edit,
                        perf_label,
                        started,
                    );
                }
            }
        }
        if let Some(started) = perf_started {
            let elapsed_us = started.elapsed().as_micros() as u64;
            crate::perf::note_update_time(elapsed_us);
            let elapsed_ms = elapsed_us as f64 / 1000.0;
            if elapsed_ms >= 5.0 {
                let variant = perf_other_variant
                    .as_deref()
                    .map(|variant| format!(" variant={variant}"))
                    .unwrap_or_default();
                let line = format!(
                    "[perf] update {:>7.1}ms message={perf_label}{variant} dispatch={:.2}ms settle={:.2}ms",
                    elapsed_ms,
                    perf_dispatch_ms,
                    (elapsed_ms - perf_dispatch_ms).max(0.0),
                );
                // A new or opened drawing is one long step, and idle frames
                // push it out of the ring before the text is copied (#6365).
                if elapsed_ms >= 250.0 {
                    crate::perf_record_diagnostic!("{line}");
                } else {
                    crate::perf_record!("{line}");
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        crate::io::host_bridge::report_unsaved_changes(
            self.tabs
                .iter()
                .any(|tab| tab.dirty && tab.block_test.is_none()),
        );
        if self.tabs[i].active_cmd.is_none() {
            self.block_dialogs.block_palette.placing = None;
        }
        self.control_settle();
        self.sync_spacemouse();
        task
    }

    /// Drop the OTRACK acquired points and the live alignment vector once a
    /// point has been committed to the active command. Temporary tracking
    /// points are reset on every input so they don't pile up across a
    /// multi-point command and overwhelm the next pick (issue #85).
    pub(in crate::app) fn reset_tracking_after_point(&mut self) {
        // A typed `<angle` and a Shift axis lock hold for the next point only.
        self.keys.angle_override = None;
        self.keys.axis_lock_dir = None;
        // TT points are explicit and survive point commits; only the
        // dwell-acquired corners are dropped here. Command end clears all.
        self.snapper.clear_acquired_tracking_points();
        self.snapper.end_cycle();
        self.otrack.otrack_active = None;
        self.otrack.otrack_cross = None;
        self.otrack.otrack_kind = None;
    }
}

mod blocks;
mod command_line;
mod cui;
#[cfg(test)]
pub(in crate::app) use cui::customization_file_lock;
mod cui_commands;
mod cui_tools;
mod cui_duplicate;
mod cui_editor;
mod cui_keys;
mod cui_mouse;
mod cui_object_props;
mod cui_pick;
mod cui_ribbon;
mod cui_workspaces;
mod dispatch;
mod documents;
mod layers;
mod mtext;
mod multiplot;
mod options;
mod panels;
mod plot;
mod plugins;
mod pointer;
mod prop;
mod shell;
pub(in crate::app) use shell::check_for_update;
mod small_dialogs;
mod styles;
mod tool_list_keys;
mod toolbars;
pub(in crate::app) use toolbars::float_at;
pub(crate) mod workspace_ribbon;
mod workspace_switch;

impl OpenCADStudio {
    /// Tell plugins the active tab's command when it changed since they
    /// were last told: after every message, and after a control request,
    /// which a headless instance serves outside `update` (#4659). A
    /// name is copied only when it changed, so this runs on every message — a
    /// mouse move included — without allocating.
    ///
    /// A command parked under a point modifier or a transparent command
    /// (FROM, M2P, tracking, 'ZOOM) is still the one running, so DIM with a
    /// FROM in it ends once (#4659). A command that started and ended
    /// between two looks — a control request that runs a whole `LINE 0,0
    /// 10,10` — is told as starting and then ending.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn publish_command_state(&mut self) {
        let ran = self.plugins.dispatched_command.take();
        let publish = crate::plugin::v4_support::publish_command_state_changed;
        let Some((tab_id, now)) = self.command_for_plugins() else {
            self.plugins.published_command = None;
            return;
        };
        let before = self.plugins.published_command.as_ref();
        if let (Some((ran_tab, verb)), None) = (ran, now) {
            let idle_before = before.is_none_or(|(tab, command)| *tab != tab_id || command.is_none());
            if ran_tab == tab_id && idle_before {
                publish(tab_id, Some(crate::command::known_name(&verb).to_owned()));
                publish(tab_id, None);
                self.plugins.published_command = Some((tab_id, None));
                return;
            }
        }
        if before.is_some_and(|(tab, command)| *tab == tab_id && command.as_deref() == now) {
            return;
        }
        let now = now.map(str::to_owned);
        self.plugins.published_command = Some((tab_id, now.clone()));
        publish(tab_id, now);
    }

    /// The active tab and the command plugins are told runs in it. A command
    /// that asks for its text in an editor (TEXT, MTEXT, a leader) runs until
    /// the text is there, so a layer set for it is still set then (#6470).
    #[cfg(not(target_arch = "wasm32"))]
    fn command_for_plugins(&self) -> Option<(u64, Option<&str>)> {
        let tab = self.tabs.get(self.active_tab)?;
        if let Some(command) = tab.suspended_cmd.as_ref().or(tab.active_cmd.as_ref()) {
            return Some((tab.id, Some(crate::command::known_name(command.reported_name()))));
        }
        let (asked, new, edit) = if let Some(editor) = &self.mtext_editor {
            (editor.editing.is_none() || editor.joins_run.is_some(), "MTEXT", "MTEDIT")
        } else if let Some(editor) = &self.text_inline {
            (editor.editing.is_none(), "TEXT", "TEXTEDIT")
        } else {
            return Some((tab.id, None));
        };
        let running = match &self.plugins.published_command {
            _ if !asked => edit,
            Some((told, Some(command))) if *told == tab.id => command.as_str(),
            _ => new,
        };
        Some((tab.id, Some(running)))
    }

    /// The colour the Select Color panel shows as "Current", and whether the
    /// selection it edits has mixed colours. A mixed selection starts from the
    /// colour of its most recently drawn object (the highest handle).
    /// Also returns the colour-book identity (`BOOK$NAME`) of that colour.
    fn color_picker_current(
        &self,
        target: &crate::app::ColorPickTarget,
        color: document::types::Color,
    ) -> (document::types::Color, bool, Option<String>) {
        let i = self.active_tab;
        let document = &self.tabs[i].scene.session.document;
        let name_of = |handle| {
            document
                .get_entity(handle)
                .and_then(|entity| entity.common().color_name.clone())
        };
        match target {
            crate::app::ColorPickTarget::Properties => {}
            crate::app::ColorPickTarget::Ribbon => {
                return (color, false, self.ribbon.active_color_name());
            }
            crate::app::ColorPickTarget::Layer(layer)
            | crate::app::ColorPickTarget::RibbonLayer(layer) => {
                let name = document
                    .layers
                    .get(layer)
                    .and_then(crate::ui::color_select::drawing_colors::layer_identity);
                return (color, false, name);
            }
            _ => return (color, false, None),
        }
        let mut colors = self
            .property_target_handles(i)
            .into_iter()
            .filter_map(|handle| {
                document
                    .get_entity(handle)
                    .map(|entity| (handle, entity.common().color))
            })
            .collect::<Vec<_>>();
        let Some(&(first_handle, first)) = colors.first() else {
            return (color, false, None);
        };
        if colors.iter().all(|&(_, c)| c == first) {
            return (first, false, name_of(first_handle));
        }
        colors.sort_by_key(|&(handle, _)| handle);
        let (newest_handle, newest) = colors.last().copied().unwrap_or((first_handle, color));
        (newest, true, name_of(newest_handle))
    }

    /// The colour ByLayer stands for in the Select Color panel: the layer of
    /// the newest selected object, or the current layer for new objects.
    fn color_picker_layer_color(
        &self,
        target: &crate::app::ColorPickTarget,
    ) -> Option<document::types::Color> {
        let i = self.active_tab;
        let document = &self.tabs[i].scene.session.document;
        let layer = match target {
            crate::app::ColorPickTarget::Properties => self
                .property_target_handles(i)
                .into_iter()
                .max()
                .and_then(|handle| document.get_entity(handle))
                .map_or(self.tabs[i].active_layer.as_str(), |entity| {
                    entity.as_entity().layer()
                }),
            crate::app::ColorPickTarget::Ribbon => self.tabs[i].active_layer.as_str(),
            crate::app::ColorPickTarget::RibbonLayer(layer) => layer.as_str(),
            _ => return None,
        };
        document.layers.get(layer).map(|layer| layer.color)
    }

    /// Read the built-in colour book and every `.acb` in the colour book
    /// folder, once per session. A book in the folder replaces a built-in
    /// one of the same name.
    fn read_color_books(&mut self) {
        if std::mem::replace(&mut self.colors.color_books_read, true) {
            return;
        }
        self.colors.color_books = std::sync::Arc::new(crate::ui::color_select::book::read_all());
    }

    /// Colour the selected objects (or set the current colour when nothing
    /// is selected). `name` is a colour-book identity, `BOOK$NAME`.
    pub(super) fn set_property_color(
        &mut self,
        color: document::types::Color,
        name: Option<String>,
    ) -> Task<Message> {
        let i = self.active_tab;
        let mut handles = self.property_target_handles(i);
        if handles.is_empty() {
            let task = self.on_ribbon_color_changed(color);
            self.ribbon.active_color_book = name.map(|name| (color, name));
            self.refresh_properties();
            return task;
        }
        self.color_picked_parts(i, &mut handles, color);
        if handles.is_empty() {
            self.tabs[i].properties.color_picker_open = false;
            return Task::none();
        }
        self.apply_appearance_property_op(i, &handles, |app, handle| {
            if let Some(entity) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
                crate::scene::view::dispatch::apply_named_color(entity, color, name.clone());
            }
        });
        self.tabs[i].properties.color_picker_open = false;
        Task::none()
    }

    /// Colour every selected layer (multi-select), not just one. `name` is a
    /// colour-book identity, `BOOK$NAME`.
    pub(super) fn set_layer_color(
        &mut self,
        color: document::types::Color,
        name: Option<&str>,
    ) -> Task<Message> {
        let i = self.active_tab;
        let names = self.selected_layer_names(i);
        self.set_layer_colors(&names, color, name)
    }

    pub(super) fn set_ribbon_layer_color(
        &mut self,
        layer: &str,
        color: document::types::Color,
        name: Option<&str>,
    ) -> Task<Message> {
        if !matches!(
            color,
            document::types::Color::Index(1..=255) | document::types::Color::Rgb { .. }
        ) || !self.tabs[self.active_tab]
            .scene
            .session
            .document
            .layers
            .contains(layer)
        {
            return Task::none();
        }
        self.ribbon.close_dropdown();
        self.note_recent_color(color);
        self.set_layer_colors(&[layer.to_owned()], color, name)
    }

    fn set_layer_colors(
        &mut self,
        names: &[String],
        color: document::types::Color,
        name: Option<&str>,
    ) -> Task<Message> {
        let i = self.active_tab;
        // Layers keep the book and the colour name apart.
        let (book_name, color_name) = match name.map(|name| name.split_once('$')) {
            Some(Some((book, name))) => (Some(book), Some(name)),
            Some(None) => (None, name),
            None => (None, None),
        };
        if !names.is_empty() {
            let undo = self.begin_layer_undo(i, "LAYER COLOR", names);
            for name in names {
                if let Some(dl) = self.tabs[i].scene.session.document.layers.get_mut(name) {
                    dl.color = color;
                    dl.color_name = color_name.map(str::to_string);
                    dl.book_name = book_name.map(str::to_string);
                }
            }
            for row in self.tabs[i].layers.rows_named_mut(names) {
                row.color = color;
                row.color_name = color_name.map(str::to_string);
                row.book_name = book_name.map(str::to_string);
            }
            self.tabs[i].dirty = true;
            self.commit_layer_undo(i, undo);
            // ByLayer color is baked into the cached wires at
            // tessellation time, so bump the geometry epoch to
            // invalidate the wire cache and repaint with the new color.
            self.tabs[i].scene.invalidate_layer_dependencies(names);
            self.tabs[i].layers.color_picker_row = None;
            self.tabs[i].layers.color_full_palette = false;
            self.sync_ribbon_layers();
        }
        Task::none()
    }

    pub(crate) fn note_recent_color(&mut self, color: document::types::Color) {
        // Keep only real colours in the recent list. ByLayer / ByBlock / None
        // are logical CAD states rather than reusable colours.
        if matches!(
            &color,
            document::types::Color::Index(_) | document::types::Color::Rgb { .. }
        ) {
            // No duplicates: selecting an existing colour moves it to the front.
            let recent = &mut self.tabs[self.active_tab].recent_colors;
            if let Some(pos) = recent.iter().position(|c| c == &color) {
                recent.remove(pos);
            }

            recent.insert(0, color);
            recent.truncate(12);
        }
    }

    /// Load a named scale into the scale-manager editor buffers (name + the
    /// paper / drawing units); blank ratios when the scale isn't found.
    fn load_scale_editor(&mut self, name: &str) {
        let i = self.active_tab;
        self.scale_list.scale_manager_selected = name.to_string();
        match self.tabs[i].scene.session.scale_paper_drawing(name) {
            Some((p, d)) => {
                self.scale_list.scale_manager_paper_buf = format!("{p}");
                self.scale_list.scale_manager_drawing_buf = format!("{d}");
            }
            None => {
                self.scale_list.scale_manager_paper_buf.clear();
                self.scale_list.scale_manager_drawing_buf.clear();
            }
        }
    }

    /// Fold the editor's paper:drawing ratio into the selected scale, keeping
    /// its name (renaming is done inline in the list). Staged, no commit — so
    /// the ratio edit survives Apply *and* switching to another row. Editing a
    /// built-in fallback scale materialises it as a real one.
    /// The open edit card shows a scale whose units are locked.
    fn scale_card_units_locked(&self) -> bool {
        !self.scale_list.scale_edit_adding
            && self
                .scale_list
                .scale_rename
                .as_deref()
                .is_some_and(|old| self.scale_units_locked(self.active_tab, old))
    }

    /// A scale in use (by objects or as a viewport's annotation scale), the
    /// current one and the drawing's unit scale keep their ratio: the card
    /// shows their units greyed (measured).
    pub(in crate::app) fn scale_units_locked(&self, i: usize, name: &str) -> bool {
        !name.is_empty()
            && (self.anno_scale_referenced(i, name)
                || self.tabs[i]
                    .scene
                    .unit_scale_names()
                    .iter()
                    .any(|unit| unit.eq_ignore_ascii_case(name)))
    }

    fn scale_apply_current(&mut self) {
        let i = self.active_tab;
        let sel = self.scale_list.scale_manager_selected.clone();
        if sel.is_empty() {
            return;
        }
        let paper = styles::scale_number(&self.scale_list.scale_manager_paper_buf);
        let drawing = styles::scale_number(&self.scale_list.scale_manager_drawing_buf);
        if let (Some(paper), Some(drawing)) = (paper, drawing) {
            if paper > 0.0 && drawing > 0.0 {
                // Skip when the editor still holds the stored ratio, so merely
                // navigating between scales doesn't dirty the drawing.
                if let Some((cp, cd)) = self.tabs[i].scene.session.scale_paper_drawing(&sel) {
                    if (cp - paper).abs() < 1e-9 && (cd - drawing).abs() < 1e-9 {
                        return;
                    }
                }
                let changed = self.tabs[i].scene.edit_scale(&sel, &sel, paper, drawing)
                    || (self.tabs[i]
                        .scene
                        .session
                        .scale_paper_drawing(&sel)
                        .is_none()
                        && self.tabs[i].scene.add_scale(&sel, paper, drawing));
                if changed {
                    self.scale_stage_mark();
                }
            }
        }
    }

    /// Write the table-style editor buffer (description) into the
    /// selected style (staged, no commit), so edits survive switching as well
    /// as Apply.
    fn stage_tablestyle_bufs(&mut self) {
        use document::objects::ObjectType;
        let i = self.active_tab;
        let name = self.table_style_manager.tablestyle_selected.clone();
        let desc = self.table_style_dialog.ts_description.clone();
        for obj in self.tabs[i].scene.session.document.objects.values_mut() {
            if let ObjectType::TableStyle(s) = obj {
                if s.name == name && s.description != desc {
                    s.description = desc.clone();
                    s.raw_dxf_codes = None;
                }
            }
        }
    }

    /// A scale name based on `base`, suffixed " (n)" until it's unique in the
    /// drawing's scale list (used by New / Copy).
    fn unique_scale_name(&self, base: &str) -> String {
        let existing: std::collections::HashSet<String> = self.tabs[self.active_tab]
            .scene
            .scale_list()
            .into_iter()
            .map(|(n, _, _)| n.to_ascii_lowercase())
            .collect();
        if !existing.contains(&base.to_ascii_lowercase()) {
            return base.to_string();
        }
        let mut n = 2;
        loop {
            let candidate = format!("{base} ({n})");
            if !existing.contains(&candidate.to_ascii_lowercase()) {
                return candidate;
            }
            n += 1;
        }
    }
}

#[cfg(test)]
mod prop_pointer_tests;
#[cfg(test)]
mod row_error_tests;

#[cfg(test)]
mod anno_object_scale_keys_tests;
#[cfg(test)]
mod anno_scale_toggle_tests;
#[cfg(test)]
mod autosnap_magnet_tests;

#[cfg(test)]
mod dock_visibility_tests;
#[cfg(test)]
mod panel_list_keys_tests;

#[cfg(test)]
mod free_text_entry_tests;

#[cfg(test)]
mod block_list_keys_tests;

/// Focus the layer-name field with its whole text selected, so typing
/// replaces the name instead of reaching the command line (#2610).
fn focus_layer_name_field() -> Task<Message> {
    let id = crate::ui::window::layers::rename_input_id();
    Task::batch([
        iced::widget::operation::focus(id.clone()),
        iced::widget::operation::select_all(id),
    ])
}

/// Set or clear one bit of `SELECTIONPREVIEW`.
fn set_preview_bit(current: u8, bit: u8, enabled: bool) -> u8 {
    if enabled {
        current | bit
    } else {
        current & !bit
    }
}

/// Web autosave deadline (SAVETIME minutes), polled from a short tick: the
/// first call arms it, a later one past it re-arms it and answers true.
#[cfg(target_arch = "wasm32")]
fn web_autosave_due(savetime_min: i32) -> bool {
    use std::cell::Cell;
    thread_local!(static DUE_MS: Cell<f64> = const { Cell::new(0.0) });
    let now = js_sys::Date::now();
    let period = savetime_min.max(0) as f64 * 60_000.0;
    DUE_MS.with(|due| {
        if period == 0.0 || due.get() == 0.0 {
            due.set(if period == 0.0 { 0.0 } else { now + period });
            return false;
        }
        let fire = now >= due.get();
        if fire {
            due.set(now + period);
        }
        fire
    })
}

#[cfg(test)]
mod layout_list_keys_tests;
#[cfg(test)]
mod point_style_dialog_tests;

/// The MCP client config (`mcpServers` JSON) and the matching
/// `claude mcp add` line for this install. AppImage and Flatpak builds are
/// started through their launcher, not the binary inside the bundle.
fn mcp_client_setup() -> (String, String) {
    let (command, mut args): (String, Vec<String>) = if let Ok(id) = std::env::var("FLATPAK_ID") {
        ("flatpak".into(), vec!["run".into(), id])
    } else if let Ok(appimage) = std::env::var("APPIMAGE") {
        (appimage, Vec::new())
    } else {
        let exe = std::env::current_exe()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "OpenCADStudio".into());
        (exe, Vec::new())
    };
    args.push("--mcp".into());
    let config = serde_json::json!({
        "mcpServers": { "opencadstudio": { "command": command, "args": args } }
    });
    let config = serde_json::to_string_pretty(&config).unwrap_or_default();
    let quoted: Vec<String> = std::iter::once(&command)
        .chain(&args)
        .map(|a| {
            if a.contains(' ') {
                format!("\"{a}\"")
            } else {
                a.clone()
            }
        })
        .collect();
    let add_line = format!("claude mcp add opencadstudio -- {}", quoted.join(" "));
    (config, add_line)
}

#[cfg(test)]
mod doc_tab_layouts_tests;
#[cfg(test)]
mod style_list_keys_tests;

#[cfg(test)]
mod shortcut_suggestion_tests;

#[cfg(test)]
mod tool_list_keys_tests;

#[cfg(test)]
mod typed_numbers_tests;
#[cfg(test)]
mod typed_row_reads_tests;

#[cfg(test)]
mod dialog_enter_tests;
#[cfg(test)]
mod dialog_escape_tests;
#[cfg(test)]
mod dialog_tab_tests;
#[cfg(test)]
mod files_palette_keys_tests;
#[cfg(test)]
mod panel_tab_tests;
#[cfg(test)]
mod xref_manager_keys_tests;
#[cfg(test)]
mod xref_manager_open_tests;
