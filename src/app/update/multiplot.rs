//! MultiPlot controller — Model Space frame scanning, canvas preview, and
//! single-pass batch PDF publishing (#2326).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use iced::Task;
#[cfg(not(target_arch = "wasm32"))]
use ocs_commands::output::multiplot::unique_pdf_file_names;
use ocs_commands::output::multiplot::{
    collect_attribute_tags, detect_model_space_frames, inspect_sample_entity,
    list_model_space_block_choices, list_model_space_layer_choices, preview_wires_for_frames,
    refresh_frame_labels, sort_frames, DetectedFrame, FrameDetectMode, FrameSortOrder,
    MultiPlotFramePickCommand, MultiPlotOrientation, MultiPlotOutputMode,
    MultiPlotWindowPickCommand, SamplePickResult, ScanOptions, PREVIEW_WIRE_NAME,
};

use super::file::plot::{plot_render_mode_override, plot_scene_content, PlotView};
use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::entities::layout_sheet::{window_to_sheet, PlotScale};
use crate::io::paper_catalog::{self, Orientation, PaperSize, PaperUnits};
use crate::io::plot_style::{PlotStyleTable, PlotStyleTableExt};
#[cfg(not(target_arch = "wasm32"))]
use crate::output::pdf_export::{render_pdf_document, FontEmbedding};
use crate::output::pdf_export::{
    export_plot_pdf_pages, PdfPageInput, PlotContent, PlotGroupSplits,
};
use crate::ui::window::multiplot::{MultiPlotMsg, STYLE_NONE};

type PreparedMultiPlotPages = (Vec<PdfPageInput>, Vec<String>, Option<PlotStyleTable>);

impl OpenCADStudio {
    pub(super) fn update_multiplot(&mut self, msg: MultiPlotMsg) -> Task<Message> {
        match msg {
            MultiPlotMsg::Open => self.on_multiplot_open(),
            MultiPlotMsg::Close => {
                self.clear_multiplot_preview();
                self.close_active_modal();
                Task::none()
            }
            MultiPlotMsg::PickFromDrawing => self.start_multiplot_frame_pick(),
            MultiPlotMsg::AddWindow => self.start_multiplot_window_pick(),
            MultiPlotMsg::SetDetectMode(mode) => {
                self.multiplot.detect_mode = mode;
                self.multiplot.sample_size = None;
                self.multiplot.match_sample_size = false;
                self.multiplot.target_name = match mode {
                    FrameDetectMode::Block => self
                        .multiplot
                        .available_blocks
                        .first()
                        .cloned()
                        .unwrap_or_default(),
                    FrameDetectMode::Layer => self
                        .multiplot
                        .available_layers
                        .first()
                        .cloned()
                        .unwrap_or_default(),
                };
                self.rescan_multiplot_frames();
                Task::none()
            }
            MultiPlotMsg::SetTargetName(name) => {
                self.multiplot.target_name = name;
                self.multiplot.sample_size = None;
                self.multiplot.match_sample_size = false;
                self.rescan_multiplot_frames();
                Task::none()
            }
            MultiPlotMsg::ToggleIncludeNested(on) => {
                self.multiplot.include_nested = on;
                self.refresh_multiplot_catalogs();
                self.rescan_multiplot_frames();
                Task::none()
            }
            MultiPlotMsg::ToggleMatchSampleSize(on) => {
                self.multiplot.match_sample_size = on;
                self.rescan_multiplot_frames();
                Task::none()
            }
            MultiPlotMsg::Scan => {
                self.refresh_multiplot_catalogs();
                self.rescan_multiplot_frames();
                Task::none()
            }
            MultiPlotMsg::SetSortOrder(order) => {
                self.multiplot.sort_order = order;
                sort_frames(
                    &mut self.multiplot.frames,
                    order,
                    &self.multiplot.sort_attribute,
                );
                refresh_frame_labels(&mut self.multiplot.frames, &self.multiplot.sort_attribute);
                self.multiplot.focused_frame = None;
                self.sync_multiplot_preview();
                Task::none()
            }
            MultiPlotMsg::SetSortAttribute(tag) => {
                self.multiplot.sort_attribute = tag;
                if self.multiplot.sort_order == FrameSortOrder::ByAttribute {
                    sort_frames(
                        &mut self.multiplot.frames,
                        FrameSortOrder::ByAttribute,
                        &self.multiplot.sort_attribute,
                    );
                }
                refresh_frame_labels(&mut self.multiplot.frames, &self.multiplot.sort_attribute);
                self.sync_multiplot_preview();
                Task::none()
            }
            MultiPlotMsg::ToggleFrame(idx) => {
                if let Some(frame) = self.multiplot.frames.get_mut(idx) {
                    frame.enabled = !frame.enabled;
                }
                self.sync_multiplot_preview();
                Task::none()
            }
            MultiPlotMsg::SelectAll => {
                for frame in &mut self.multiplot.frames {
                    frame.enabled = true;
                }
                self.sync_multiplot_preview();
                Task::none()
            }
            MultiPlotMsg::SelectNone => {
                for frame in &mut self.multiplot.frames {
                    frame.enabled = false;
                }
                self.sync_multiplot_preview();
                Task::none()
            }
            MultiPlotMsg::MoveUp(idx) => {
                if idx > 0 && idx < self.multiplot.frames.len() {
                    self.multiplot.frames.swap(idx, idx - 1);
                    self.multiplot.sort_order = FrameSortOrder::Manual;
                    if self.multiplot.focused_frame == Some(idx) {
                        self.multiplot.focused_frame = Some(idx - 1);
                    } else if self.multiplot.focused_frame == Some(idx - 1) {
                        self.multiplot.focused_frame = Some(idx);
                    }
                    self.sync_multiplot_preview();
                }
                Task::none()
            }
            MultiPlotMsg::MoveDown(idx) => {
                if idx + 1 < self.multiplot.frames.len() {
                    self.multiplot.frames.swap(idx, idx + 1);
                    self.multiplot.sort_order = FrameSortOrder::Manual;
                    if self.multiplot.focused_frame == Some(idx) {
                        self.multiplot.focused_frame = Some(idx + 1);
                    } else if self.multiplot.focused_frame == Some(idx + 1) {
                        self.multiplot.focused_frame = Some(idx);
                    }
                    self.sync_multiplot_preview();
                }
                Task::none()
            }
            MultiPlotMsg::RemoveFrame(idx) => {
                if idx < self.multiplot.frames.len() {
                    self.multiplot.frames.remove(idx);
                    self.multiplot.focused_frame = match self.multiplot.focused_frame {
                        Some(f) if f == idx => None,
                        Some(f) if f > idx => Some(f - 1),
                        other => other,
                    };
                    refresh_frame_labels(
                        &mut self.multiplot.frames,
                        &self.multiplot.sort_attribute,
                    );
                    self.multiplot.status_message = Some(
                        crate::tf!(
                            "Found {} frame(s) in Model Space.",
                            self.multiplot.frames.len()
                        )
                        .into_owned(),
                    );
                    self.sync_multiplot_preview();
                }
                Task::none()
            }
            MultiPlotMsg::FocusFrame(idx) => {
                if idx < self.multiplot.frames.len() {
                    self.multiplot.focused_frame = Some(idx);
                    let aabb = self.multiplot.frames[idx].wcs_aabb();
                    self.sync_multiplot_preview();
                    let scene = &mut self.tabs[self.active_tab].scene;
                    if scene.session.current_layout == "Model" {
                        let pad_x = (aabb[2] - aabb[0]) * 0.1;
                        let pad_y = (aabb[3] - aabb[1]) * 0.1;
                        scene.zoom_to_window(
                            glam::DVec3::new(aabb[0] - pad_x, aabb[1] - pad_y, 0.0),
                            glam::DVec3::new(aabb[2] + pad_x, aabb[3] + pad_y, 0.0),
                        );
                    }
                }
                Task::none()
            }
            MultiPlotMsg::TogglePreview(on) => {
                self.multiplot.show_preview = on;
                self.sync_multiplot_preview();
                Task::none()
            }
            MultiPlotMsg::SetPaper(paper) => {
                self.multiplot.paper = paper;
                Task::none()
            }
            MultiPlotMsg::SetOrientation(orient) => {
                self.multiplot.orientation = orient;
                Task::none()
            }
            MultiPlotMsg::SetFitToPaper(fit) => {
                self.multiplot.fit_to_paper = fit;
                Task::none()
            }
            MultiPlotMsg::SetScaleInput(text) => {
                self.multiplot.scale_input = text;
                Task::none()
            }
            MultiPlotMsg::SetCenter(center) => {
                self.multiplot.center = center;
                Task::none()
            }
            MultiPlotMsg::SetPlotStyle(style) => {
                self.multiplot.plot_style = if style == STYLE_NONE {
                    String::new()
                } else {
                    style
                };
                Task::none()
            }
            MultiPlotMsg::SetOutputMode(mode) => {
                self.multiplot.output_mode = mode;
                Task::none()
            }
            MultiPlotMsg::Publish => self.on_multiplot_publish(),
            MultiPlotMsg::ExportPdfPath(None) | MultiPlotMsg::ExportFolderPath(None) => Task::none(),
            MultiPlotMsg::ExportPdfPath(Some(path)) | MultiPlotMsg::ExportPdfTo(path) => {
                self.run_multiplot_single_pdf(path)
            }
            MultiPlotMsg::ExportFolderPath(Some(dir)) | MultiPlotMsg::ExportFolderTo(dir) => {
                self.run_multiplot_individual_pdfs(dir)
            }
            MultiPlotMsg::Finished(result) => {
                self.multiplot.publishing = false;
                match result {
                    Ok(summary) => {
                        self.multiplot.status_message = None;
                        self.command_line.push_info(&summary);
                        self.clear_multiplot_preview();
                        self.close_active_modal();
                    }
                    Err(error) => {
                        self.multiplot.status_message = Some(error.clone());
                        self.command_line.push_error(&error);
                    }
                }
                Task::none()
            }
        }
    }

    fn refresh_multiplot_catalogs(&mut self) {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        self.multiplot.block_choices = list_model_space_block_choices(doc);
        self.multiplot.layer_choices =
            list_model_space_layer_choices(doc, self.multiplot.include_nested);
        self.multiplot.available_blocks = self
            .multiplot
            .block_choices
            .iter()
            .map(|c| c.name.clone())
            .collect();
        self.multiplot.available_layers = self
            .multiplot
            .layer_choices
            .iter()
            .map(|c| c.name.clone())
            .collect();
        self.multiplot.available_plot_styles = crate::io::plot_style::available_table_names();
        self.multiplot.custom_papers = self.plot_ui.plot_dialog.custom_papers.clone();
        self.multiplot.only_custom_papers = self.plot_ui.plot_dialog.only_custom_papers;
    }

    fn on_multiplot_open(&mut self) -> Task<Message> {
        self.refresh_multiplot_catalogs();
        if self.multiplot.paper.is_empty() && !self.plot_ui.plot_dialog.paper.is_empty() {
            self.multiplot.paper = self.plot_ui.plot_dialog.paper.clone();
        }
        if self.multiplot.plot_style.is_empty()
            && self.plot_ui.plot_dialog.apply_plot_styles
            && !self.plot_ui.plot_dialog.style_name.is_empty()
        {
            self.multiplot.plot_style = self.plot_ui.plot_dialog.style_name.clone();
        }
        let target_valid = match self.multiplot.detect_mode {
            FrameDetectMode::Block => self
                .multiplot
                .available_blocks
                .iter()
                .any(|b| b.eq_ignore_ascii_case(&self.multiplot.target_name)),
            FrameDetectMode::Layer => self
                .multiplot
                .available_layers
                .iter()
                .any(|l| l.eq_ignore_ascii_case(&self.multiplot.target_name)),
        };
        if !target_valid {
            let best_block = self
                .multiplot
                .block_choices
                .first()
                .map(|c| (c.name.clone(), c.count));
            let best_layer = self
                .multiplot
                .layer_choices
                .first()
                .map(|c| (c.name.clone(), c.count));
            match (best_block, best_layer) {
                (Some((_b, bc)), Some((l, lc))) if lc >= 2 && bc < 2 => {
                    self.multiplot.detect_mode = FrameDetectMode::Layer;
                    self.multiplot.target_name = l;
                }
                (Some((b, _)), _) => {
                    self.multiplot.detect_mode = FrameDetectMode::Block;
                    self.multiplot.target_name = b;
                }
                (None, Some((l, _))) => {
                    self.multiplot.detect_mode = FrameDetectMode::Layer;
                    self.multiplot.target_name = l;
                }
                (None, None) => {
                    self.multiplot.target_name.clear();
                }
            }
            self.multiplot.sample_size = None;
            self.multiplot.match_sample_size = false;
        }
        self.rescan_multiplot_frames();
        self.active_modal = Some(ModalKind::MultiPlot);
        Task::none()
    }

    fn start_multiplot_frame_pick(&mut self) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].scene.session.current_layout != "Model" {
            self.multiplot.status_message = Some(
                crate::t!("Switch to Model Space to pick a drawing frame.").into_owned(),
            );
            return Task::none();
        }
        self.active_modal = None;
        self.command_line.input.clear();
        self.command_line.set_step_options(Vec::new());
        let command = MultiPlotFramePickCommand;
        self.command_line
            .push_info(&crate::command::CadCommand::prompt(&command));
        self.tabs[i].scene.selection.borrow_mut().menu.close();
        self.tabs[i].active_cmd = Some(Box::new(command));
        Task::none()
    }

    fn start_multiplot_window_pick(&mut self) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].scene.session.current_layout != "Model" {
            self.multiplot.status_message = Some(
                crate::t!("Switch to Model Space to add a frame window.").into_owned(),
            );
            return Task::none();
        }
        let twist = -(self.tabs[i].scene.view_state.camera.borrow().roll() as f64);
        self.active_modal = None;
        self.command_line.input.clear();
        self.command_line.set_step_options(Vec::new());
        let command = MultiPlotWindowPickCommand::new(twist);
        self.command_line
            .push_info(&crate::command::CadCommand::prompt(&command));
        self.tabs[i].scene.selection.borrow_mut().menu.close();
        self.tabs[i].active_cmd = Some(Box::new(command));
        Task::none()
    }

    pub(in crate::app) fn finish_multiplot_frame_pick(
        &mut self,
        handle: Option<document::Handle>,
    ) {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        self.refresh_multiplot_catalogs();

        if let Some(h) = handle {
            let doc = &self.tabs[i].scene.session.document;
            if let Some(sample) = inspect_sample_entity(doc, h, self.multiplot.include_nested) {
                match sample {
                    SamplePickResult::Block { block_name } => {
                        self.multiplot.detect_mode = FrameDetectMode::Block;
                        self.multiplot.target_name = block_name;
                        self.multiplot.sample_size = None;
                        self.multiplot.match_sample_size = false;
                        self.rescan_multiplot_frames();
                    }
                    SamplePickResult::Layer {
                        layer_name,
                        sample_size,
                        matched_rect,
                    } => {
                        self.multiplot.detect_mode = FrameDetectMode::Layer;
                        self.multiplot.target_name = layer_name;
                        self.multiplot.sample_size = sample_size;
                        self.multiplot.match_sample_size = sample_size.is_some();
                        self.rescan_multiplot_frames();
                        if !matched_rect && self.multiplot.frames.is_empty() {
                            self.multiplot.status_message = Some(
                                crate::t!(
                                    "No closed rectangle found on that layer; try '+ Add Window…'."
                                )
                                .into_owned(),
                            );
                        }
                    }
                }
            }
        }
        self.sync_multiplot_preview();
        self.active_modal = Some(ModalKind::MultiPlot);
    }

    pub(in crate::app) fn finish_multiplot_window_pick(
        &mut self,
        corners: Option<(glam::DVec3, glam::DVec3)>,
    ) {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();

        if let Some((p1, p2)) = corners {
            // The corners were picked along the view's twist, as the rubber
            // band showed them: the frame turns with it.
            let twist = -(self.tabs[i].scene.view_state.camera.borrow().roll() as f64);
            let (sin, cos) = twist.sin_cos();
            let local = |p: glam::DVec3| (p.x * cos + p.y * sin, -p.x * sin + p.y * cos);
            let ((u1, v1), (u2, v2)) = (local(p1), local(p2));
            let (u0, v0) = (u1.min(u2), v1.min(v2));
            let width = (u2 - u1).abs();
            let height = (v2 - v1).abs();
            if width > 1e-3 && height > 1e-3 {
                self.multiplot.frames.push(DetectedFrame {
                    handle: document::Handle::NULL,
                    origin: [u0 * cos - v0 * sin, u0 * sin + v0 * cos],
                    width,
                    height,
                    rotation: twist,
                    label: String::new(),
                    source_name: "Window".to_string(),
                    attributes: Default::default(),
                    enabled: true,
                });
                self.multiplot.sort_order = FrameSortOrder::Manual;
                refresh_frame_labels(&mut self.multiplot.frames, &self.multiplot.sort_attribute);
                self.multiplot.focused_frame = Some(self.multiplot.frames.len() - 1);
                self.multiplot.status_message = Some(
                    crate::tf!(
                        "Found {} frame(s) in Model Space.",
                        self.multiplot.frames.len()
                    )
                    .into_owned(),
                );
            }
        }
        self.sync_multiplot_preview();
        self.active_modal = Some(ModalKind::MultiPlot);
    }

    fn rescan_multiplot_frames(&mut self) {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let sample_size = if self.multiplot.detect_mode == FrameDetectMode::Layer
            && self.multiplot.match_sample_size
        {
            self.multiplot.sample_size
        } else {
            None
        };
        let opts = ScanOptions {
            mode: self.multiplot.detect_mode,
            target_name: self.multiplot.target_name.clone(),
            include_nested: self.multiplot.include_nested,
            sort_order: self.multiplot.sort_order,
            sort_attribute: self.multiplot.sort_attribute.clone(),
            sample_size,
        };
        let frames = detect_model_space_frames(doc, &opts);
        self.multiplot.available_attributes = collect_attribute_tags(&frames);
        self.multiplot.status_message = Some(
            crate::tf!("Found {} frame(s) in Model Space.", frames.len()).into_owned(),
        );
        self.multiplot.frames = frames;
        self.multiplot.focused_frame = None;
        self.sync_multiplot_preview();
    }

    fn sync_multiplot_preview(&mut self) {
        let scene = &mut self.tabs[self.active_tab].scene;
        scene
            .previews
            .preview_wires
            .retain(|w| w.name != PREVIEW_WIRE_NAME);
        if self.multiplot.show_preview
            && scene.session.current_layout == "Model"
            && !self.multiplot.frames.is_empty()
        {
            let wires =
                preview_wires_for_frames(&self.multiplot.frames, self.multiplot.focused_frame);
            scene.previews.preview_wires.extend(wires);
        }
    }

    pub(in crate::app) fn clear_multiplot_preview(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.scene
                .previews
                .preview_wires
                .retain(|w| w.name != PREVIEW_WIRE_NAME);
        }
        self.multiplot.focused_frame = None;
    }

    fn on_multiplot_publish(&mut self) -> Task<Message> {
        if !self.multiplot.frames.iter().any(|f| f.enabled) {
            self.multiplot.status_message =
                Some(crate::t!("Select at least one frame to publish.").into_owned());
            return Task::none();
        }
        let stem = self.active_stem("-multiplot");
        match self.multiplot.output_mode {
            MultiPlotOutputMode::SinglePdf => {
                #[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
                {
                    let Some(window_id) = self.windows.main_window else {
                        return Task::done(Message::MultiPlot(MultiPlotMsg::ExportPdfPath(None)));
                    };
                    iced::window::run(window_id, move |parent| {
                        crate::output::pdf_export::pick_plot_path_owned(
                            stem,
                            parent,
                            crate::output::pdf_export::PlotFileKind::Pdf,
                        )
                    })
                    .map(|p| Message::MultiPlot(MultiPlotMsg::ExportPdfPath(p)))
                }
                #[cfg(target_os = "windows")]
                {
                    Task::perform(
                        crate::output::pdf_export::pick_plot_path_async(
                            stem,
                            crate::output::pdf_export::PlotFileKind::Pdf,
                        ),
                        |p| Message::MultiPlot(MultiPlotMsg::ExportPdfPath(p)),
                    )
                }
                #[cfg(target_arch = "wasm32")]
                {
                    Task::perform(
                        crate::output::pdf_export::pick_plot_path_owned(stem),
                        |p| Message::MultiPlot(MultiPlotMsg::ExportPdfPath(p)),
                    )
                }
            }
            MultiPlotOutputMode::IndividualPdfs => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    Task::perform(
                        async move {
                            crate::sys::file_dialog()
                                .set_title(crate::t!("Select Output Folder").as_ref())
                                .pick_folder()
                                .await
                                .map(|h| crate::sys::handle_path(&h))
                        },
                        |p| Message::MultiPlot(MultiPlotMsg::ExportFolderPath(p)),
                    )
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let _ = stem;
                    self.multiplot.status_message = Some(
                        crate::t!("Individual PDF folder export is only available on desktop.")
                            .into_owned(),
                    );
                    Task::none()
                }
            }
        }
    }

    fn resolve_multiplot_style(&self) -> Result<Option<PlotStyleTable>, String> {
        let name = self.multiplot.plot_style.trim();
        if name.is_empty() || name == STYLE_NONE {
            return Ok(None);
        }
        if let Some(table) = self
            .plot_style_panel
            .active_plot_style
            .as_ref()
            .filter(|table| table.name.eq_ignore_ascii_case(name))
        {
            return Ok(Some(table.clone()));
        }
        let base = crate::io::drawing_dir(&self.tabs[self.active_tab].scene.session.document);
        PlotStyleTable::load_named_at(name, base).map(Some)
    }

    fn resolve_multiplot_paper(&self) -> PaperSize {
        if let Some(custom) = self
            .multiplot
            .custom_papers
            .iter()
            .find(|c| c.canonical().eq_ignore_ascii_case(&self.multiplot.paper))
        {
            return custom.paper();
        }
        paper_catalog::resolve(&self.multiplot.paper)
            .unwrap_or_else(|| PaperSize::custom(297.0, 420.0, PaperUnits::Millimeters))
    }

    pub(in crate::app) fn build_multiplot_pages(&mut self) -> Result<PreparedMultiPlotPages, String> {
        let selected: Vec<DetectedFrame> = self
            .multiplot
            .frames
            .iter()
            .filter(|f| f.enabled)
            .cloned()
            .collect();
        if selected.is_empty() {
            return Err(crate::t!("Select at least one frame to publish.").into_owned());
        }
        let style = self.resolve_multiplot_style()?;
        let scale_sel = if self.multiplot.fit_to_paper {
            PlotScale::Fit
        } else {
            let factor = parse_scale_ratio(&self.multiplot.scale_input).ok_or_else(|| {
                crate::t!("Enter a valid plot scale such as 1:100 or 0.01.").into_owned()
            })?;
            PlotScale::Ratio(factor)
        };
        let paper = self.resolve_multiplot_paper();
        let options = Self::pdf_plot_options(&self.plot_ui.plot_dialog);

        self.before_plot();
        let i = self.active_tab;
        let original_layout = self.tabs[i].scene.session.current_layout.clone();
        let original_viewport = self.tabs[i].scene.session.active_viewport;
        let original_psltscale = self.tabs[i]
            .scene
            .session
            .document
            .header
            .paper_space_linetype_scaling;
        let original_plimcheck = self.tabs[i].scene.session.document.header.paper_space_limit_check;
        let original_camera = self.tabs[i].scene.view_state.camera.borrow().clone();
        let original_camera_generation = self.tabs[i].scene.epochs.camera_generation;

        if original_layout != "Model" {
            let scene = &mut self.tabs[i].scene;
            scene.session.current_layout = "Model".to_string();
            scene.session.active_viewport = None;
            scene.load_current_layout_state();
        }

        let base_content = plot_scene_content(
            &self.tabs[i].scene,
            self.plot_ui.plot_dialog.paperspace_last,
            plot_render_mode_override(&self.plot_ui.plot_dialog),
        );

        let mut pages = Vec::with_capacity(selected.len());
        let mut titles = Vec::with_capacity(selected.len());
        for frame in &selected {
            let orientation = match self.multiplot.orientation {
                MultiPlotOrientation::Auto => {
                    if frame.width >= frame.height {
                        Orientation::Landscape
                    } else {
                        Orientation::Portrait
                    }
                }
                MultiPlotOrientation::Landscape => Orientation::Landscape,
                MultiPlotOrientation::Portrait => Orientation::Portrait,
            };
            let (sheet_w, sheet_h) = paper.sheet_mm(orientation);
            let (scale, centered_x, centered_y) =
                window_to_sheet((frame.width, frame.height), (sheet_w, sheet_h), scale_sel);
            let (target_x, target_y) = if self.multiplot.center {
                (centered_x, centered_y)
            } else {
                (0.0, 0.0)
            };
            let (x0, y0, _, _) = frame.turned_window();
            let twist = frame.rotation;
            let (sin, cos) = twist.sin_cos();
            let (frame_x, frame_y) = ((target_x / scale) - x0, (target_y / scale) - y0);
            let offset_x = cos * frame_x - sin * frame_y;
            let offset_y = sin * frame_x + cos * frame_y;
            let clip = Some((
                (target_x / scale) as f32,
                (target_y / scale) as f32,
                frame.width as f32,
                frame.height as f32,
            ));
            let mut content = slice_plot_content(&base_content, frame.wcs_aabb());
            let (_, _, x1, y1) = frame.turned_window();
            self.lay_points_in_window(&mut content, &PlotView::plan(twist), [x0, y0, x1, y1], scale);
            let page = PdfPageInput {
                content,
                paper_w: sheet_w,
                paper_h: sheet_h,
                offset_x,
                offset_y,
                rotation_deg: 0,
                content_rotation: -twist,
                scale: scale as f32,
                clip,
                options,
                plot_style: style.clone(),
                geopdf: None,
                stamp: None,
            };
            pages.push(self.with_stamp(page, Some(&frame.label)));
            titles.push(frame.label.clone());
        }

        if original_layout != "Model" {
            let scene = &mut self.tabs[i].scene;
            scene.session.current_layout = original_layout;
            scene.session.active_viewport = original_viewport;
            scene.session.document.header.paper_space_linetype_scaling = original_psltscale;
            scene.session.document.header.paper_space_limit_check = original_plimcheck;
            *scene.view_state.camera.borrow_mut() = original_camera;
            scene.epochs.camera_generation = original_camera_generation;
        }
        Ok((pages, titles, style))
    }

    fn run_multiplot_single_pdf(&mut self, path: PathBuf) -> Task<Message> {
        let (pages, titles, style) = match self.build_multiplot_pages() {
            Ok(data) => data,
            Err(error) => {
                self.multiplot.status_message = Some(error.clone());
                self.command_line.push_error(&error);
                return Task::none();
            }
        };
        let background = self.plot_ui.plot_dialog.background_publish;
        self.multiplot.publishing = true;
        let work = move || -> Result<String, String> {
            let count = pages.len();
            #[cfg(not(target_arch = "wasm32"))]
            {
                let mut pdf = crate::io::pdf_publish::PublishPdf::create(&path)?;
                const CHUNK: usize = 16;
                for (chunk_pages, chunk_titles) in
                    pages.chunks(CHUNK).zip(titles.chunks(CHUNK))
                {
                    let doc = render_pdf_document(
                        chunk_pages,
                        style.as_ref(),
                        FontEmbedding::Whole,
                    )?;
                    let dests = vec![None; chunk_titles.len()];
                    pdf.append(doc, chunk_titles, &dests)?;
                }
                let doc_title = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "MultiPlot".to_string());
                pdf.finish(&doc_title, true)?;
            }
            #[cfg(target_arch = "wasm32")]
            {
                let _ = &titles;
                export_plot_pdf_pages(&pages, &path, style.as_ref())?;
            }
            Ok(crate::tf!("MultiPlot exported {} page(s) to {}", count, path.display()).into_owned())
        };
        if background {
            super::file::background_task(crate::t!("MultiPlot"), work, |res| {
                Message::MultiPlot(MultiPlotMsg::Finished(res))
            })
        } else {
            let res = work();
            self.update_multiplot(MultiPlotMsg::Finished(res))
        }
    }

    fn run_multiplot_individual_pdfs(&mut self, dir: PathBuf) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = dir;
            return Task::none();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (pages, titles, style) = match self.build_multiplot_pages() {
                Ok(data) => data,
                Err(error) => {
                    self.multiplot.status_message = Some(error.clone());
                    self.command_line.push_error(&error);
                    return Task::none();
                }
            };
            let background = self.plot_ui.plot_dialog.background_publish;
            self.multiplot.publishing = true;
            let work = move || -> Result<String, String> {
                if !dir.exists() {
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                }
                let file_names = unique_pdf_file_names(&titles);
                for (page, file_name) in pages.iter().zip(&file_names) {
                    let out = dir.join(file_name);
                    export_plot_pdf_pages(std::slice::from_ref(page), &out, style.as_ref())?;
                }
                Ok(crate::tf!(
                    "MultiPlot exported {} PDF file(s) to {}",
                    pages.len(),
                    dir.display()
                )
                .into_owned())
            };
            if background {
                super::file::background_task(crate::t!("MultiPlot"), work, |res| {
                    Message::MultiPlot(MultiPlotMsg::Finished(res))
                })
            } else {
                let res = work();
                self.update_multiplot(MultiPlotMsg::Finished(res))
            }
        }
    }
}

/// A scale typed as `paper:drawing` (`1:100`) or as one factor (`0.01`).
/// Each number is a factor: arithmetic works (`1:=12*4`), a unit name does
/// not.
fn parse_scale_ratio(text: &str) -> Option<f64> {
    let factor = |text: &str| {
        crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Scalar)
            .ok()
            .filter(|value| value.is_finite() && *value > 0.0)
    };
    match text.split_once(':') {
        Some((left, right)) => Some(factor(left)? / factor(right)?),
        None => factor(text),
    }
}

fn aabb_overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

fn hatch_overlaps(hatch: &crate::scene::model::hatch_model::HatchModel, wx: [f32; 4]) -> bool {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &[bx, by] in hatch.boundary.iter() {
        if bx.is_finite() && by.is_finite() {
            let x = hatch.world_origin[0] + f64::from(bx);
            let y = hatch.world_origin[1] + f64::from(by);
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    if !min_x.is_finite() {
        return true;
    }
    aabb_overlaps(
        [min_x as f32, min_y as f32, max_x as f32, max_y as f32],
        wx,
    )
}

fn image_overlaps(image: &crate::output::plot::PlotImage, wx: [f32; 4]) -> bool {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for c in image.image.corners {
        min_x = min_x.min(c[0]);
        min_y = min_y.min(c[1]);
        max_x = max_x.max(c[0]);
        max_y = max_y.max(c[1]);
    }
    aabb_overlaps([min_x, min_y, max_x, max_y], wx)
}

fn slice_plot_content(base: &PlotContent, wcs_aabb: [f64; 4]) -> PlotContent {
    let pad = 1e-3_f32;
    let wx = [
        wcs_aabb[0] as f32 - pad,
        wcs_aabb[1] as f32 - pad,
        wcs_aabb[2] as f32 + pad,
        wcs_aabb[3] as f32 + pad,
    ];
    let mut used_handles: HashSet<document::Handle> = HashSet::new();

    let mut wires = Vec::new();
    let mut first_wires = 0usize;
    let split_w = base.group_splits.wires.min(base.wires.len());
    for (idx, wire) in base.wires.iter().enumerate() {
        if wire.name != "paper_printable_area" && aabb_overlaps(wire.aabb, wx) {
            if let Some(h) = crate::scene::Scene::handle_from_wire_name(&wire.name) {
                used_handles.insert(h);
            }
            wires.push(wire.clone());
            if idx < split_w {
                first_wires += 1;
            }
        }
    }

    let mut hatches = Vec::new();
    let mut first_hatches = 0usize;
    let split_h = base.group_splits.hatches.min(base.hatches.len());
    for (idx, hatch) in base.hatches.iter().enumerate() {
        if hatch_overlaps(hatch, wx) {
            if let Some(h) = hatch.entity {
                used_handles.insert(h);
            }
            hatches.push(hatch.clone());
            if idx < split_h {
                first_hatches += 1;
            }
        }
    }

    let mut wipeouts = Vec::new();
    let mut first_wipeouts = 0usize;
    let split_wo = base.group_splits.wipeouts.min(base.wipeouts.len());
    for (idx, wo) in base.wipeouts.iter().enumerate() {
        if hatch_overlaps(wo, wx) {
            if let Some(h) = wo.entity {
                used_handles.insert(h);
            }
            wipeouts.push(wo.clone());
            if idx < split_wo {
                first_wipeouts += 1;
            }
        }
    }

    let mut images = Vec::new();
    let mut first_images = 0usize;
    let split_i = base.group_splits.images.min(base.images.len());
    for (idx, img) in base.images.iter().enumerate() {
        if image_overlaps(img, wx) {
            images.push(img.clone());
            if idx < split_i {
                first_images += 1;
            }
        }
    }

    let links = base
        .links
        .iter()
        .filter(|link| {
            link.bounds.is_some_and(|b| {
                aabb_overlaps([b[0] as f32, b[1] as f32, b[2] as f32, b[3] as f32], wx)
            }) || link
                .entity
                .is_some_and(|h| used_handles.contains(&h))
        })
        .cloned()
        .collect();

    let entity_layers: HashMap<_, _> = base
        .entity_layers
        .iter()
        .filter(|(h, _)| used_handles.contains(h))
        .map(|(h, l)| (*h, l.clone()))
        .collect();
    let entity_plot_styles: HashMap<_, _> = base
        .entity_plot_styles
        .iter()
        .filter(|((h, _), _)| used_handles.contains(h))
        .map(|(k, v)| (*k, v.clone()))
        .collect();

    PlotContent {
        wires: Arc::new(wires),
        hatches,
        wipeouts,
        images,
        group_splits: PlotGroupSplits {
            wires: first_wires,
            hatches: first_hatches,
            wipeouts: first_wipeouts,
            images: first_images,
        },
        entity_layers,
        entity_plot_styles,
        links,
        destination: None,
        sheet_name: None,
        scales: base.scales.clone(),
        object_data: base.object_data.clone(),
        object_of: base
            .object_of
            .iter()
            .filter(|(h, _)| used_handles.contains(h))
            .map(|(h, i)| (*h, *i))
            .collect(),
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use document::entities::{AttributeEntity, Block, BlockEnd, EntityType, Insert, Line, LwPolyline};
    use document::tables::{BlockRecord, Layer};
    use document::types::{Vector2, Vector3};

    fn add_frame_block(doc: &mut document::Document, name: &str, w: f64, h: f64) {
        let mut record = BlockRecord::new(name);
        let bh = doc
            .add_entity(EntityType::Block(Box::new(Block::new(name, Vector3::ZERO))))
            .unwrap();
        record.block_entity_handle = bh;
        let mut rect = LwPolyline::from_points(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(w, 0.0),
            Vector2::new(w, h),
            Vector2::new(0.0, h),
        ]);
        rect.is_closed = true;
        let rh = doc.add_entity(EntityType::LwPolyline(rect)).unwrap();
        record.entity_handles.push(rh);
        let eh = doc
            .add_entity(EntityType::BlockEnd(BlockEnd::default()))
            .unwrap();
        record.block_end_handle = eh;
        doc.block_records.add(record).unwrap();
    }

    #[test]
    fn multiplot_command_exports_single_multipage_pdf_and_individual_pdfs() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let tab = app.active_tab;

        {
            let doc = &mut app.tabs[tab].scene.session.document;
            add_frame_block(doc, "TITLE_BLOCK", 420.0, 297.0);
            doc.layers.add(Layer::new("FRAMES")).unwrap();

            for (idx, (x, y, rot_deg, sheet)) in [
                (0.0_f64, 500.0_f64, 0.0_f64, "P-01"),
                (600.0_f64, 500.0_f64, 0.0_f64, "P-02"),
                (0.0_f64, 0.0_f64, 90.0_f64, "P-03"),
            ]
            .into_iter()
            .enumerate()
            {
                let mut ins = Insert::new("TITLE_BLOCK", Vector3::new(x, y, 0.0));
                ins.rotation = rot_deg.to_radians();
                let mut attr = AttributeEntity::default();
                attr.tag = "SHEET".to_string();
                attr.value = sheet.to_string();
                ins.attributes.push(attr);
                doc.add_entity(EntityType::Insert(Box::new(ins))).unwrap();

                // Duplicate overlapping insert on first frame to verify dedup.
                if idx == 0 {
                    let dup = Insert::new("TITLE_BLOCK", Vector3::new(x + 0.1, y + 0.1, 0.0));
                    doc.add_entity(EntityType::Insert(Box::new(dup))).unwrap();
                }

                // Geometry inside each frame.
                let mut line = Line::new();
                line.start = Vector3::new(x + 10.0, y + 10.0, 0.0);
                line.end = Vector3::new(x + 50.0, y + 50.0, 0.0);
                doc.add_entity(EntityType::Line(line)).unwrap();

                // Also place a closed rectangle on layer FRAMES for layer-mode test.
                let mut pl = LwPolyline::from_points(vec![
                    Vector2::new(x, y),
                    Vector2::new(x + 297.0, y),
                    Vector2::new(x + 297.0, y + 210.0),
                    Vector2::new(x, y + 210.0),
                ]);
                pl.is_closed = true;
                pl.common.layer = "FRAMES".to_string();
                doc.add_entity(EntityType::LwPolyline(pl)).unwrap();
            }
        }
        app.tabs[tab].scene.bump_geometry();
        app.plot_ui.plot_dialog.background_publish = false;

        // Opening via command populates frames and preview wires.
        let _ = app.update_multiplot(MultiPlotMsg::Open);
        assert_eq!(app.active_modal, Some(ModalKind::MultiPlot));
        assert_eq!(app.multiplot.frames.len(), 3);
        assert!(
            app.tabs[tab]
                .scene
                .previews
                .preview_wires
                .iter()
                .any(|w| w.name == PREVIEW_WIRE_NAME),
            "preview wires shown while dialog is open"
        );

        let dir = std::env::temp_dir().join(format!("ocs-multiplot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let multi_pdf = dir.join("combined.pdf");

        let _ = app.update_multiplot(MultiPlotMsg::ExportPdfTo(multi_pdf.clone()));
        assert!(multi_pdf.is_file(), "single multi-page PDF created");
        let loaded = lopdf::Document::load(&multi_pdf).expect("valid PDF");
        assert_eq!(loaded.get_pages().len(), 3, "3 pages in combined PDF");
        assert!(
            loaded.catalog().unwrap().get(b"Outlines").is_ok(),
            "bookmarks written"
        );
        assert!(
            app.active_modal.is_none()
                && !app.tabs[tab]
                    .scene
                    .previews
                    .preview_wires
                    .iter()
                    .any(|w| w.name == PREVIEW_WIRE_NAME),
            "preview wires cleared and dialog closed after export"
        );

        // Layer mode + individual PDFs export.
        let _ = app.update_multiplot(MultiPlotMsg::Open);
        let _ = app.update_multiplot(MultiPlotMsg::SetDetectMode(FrameDetectMode::Layer));
        let _ = app.update_multiplot(MultiPlotMsg::SetTargetName("FRAMES".to_string()));
        assert_eq!(app.multiplot.frames.len(), 3);

        let out_dir = dir.join("per_sheet");
        let _ = app.update_multiplot(MultiPlotMsg::ExportFolderTo(out_dir.clone()));
        let files: Vec<_> = std::fs::read_dir(&out_dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|x| x == "pdf"))
            .collect();
        assert_eq!(files.len(), 3, "3 individual PDF files created");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn pick_from_drawing_and_add_window_update_multiplot_frames() {
        let mut app = OpenCADStudio::new_for_test();
        let tab = app.active_tab;
        let (insert_h, line_h) = {
            let doc = &mut app.tabs[tab].scene.session.document;
            add_frame_block(doc, "TB_A3", 420.0, 297.0);
            doc.layers.add(Layer::new("BORDERS")).unwrap();

            let h1 = doc
                .add_entity(EntityType::Insert(Box::new(Insert::new(
                    "TB_A3",
                    Vector3::new(0.0, 0.0, 0.0),
                ))))
                .unwrap();
            doc.add_entity(EntityType::Insert(Box::new(Insert::new(
                "TB_A3",
                Vector3::new(500.0, 0.0, 0.0),
            ))))
            .unwrap();

            // 4-LINE A4 border + small 4-LINE sub-box on BORDERS layer.
            let mut line_handles = Vec::new();
            for ((x1, y1), (x2, y2)) in [
                ((0.0, 400.0), (210.0, 400.0)),
                ((210.0, 400.0), (210.0, 697.0)),
                ((210.0, 697.0), (0.0, 697.0)),
                ((0.0, 697.0), (0.0, 400.0)),
                ((50.0, 420.0), (90.0, 420.0)),
                ((90.0, 420.0), (90.0, 440.0)),
                ((90.0, 440.0), (50.0, 440.0)),
                ((50.0, 440.0), (50.0, 420.0)),
            ] {
                let mut l = Line::new();
                l.start = Vector3::new(x1, y1, 0.0);
                l.end = Vector3::new(x2, y2, 0.0);
                l.common.layer = "BORDERS".to_string();
                line_handles.push(doc.add_entity(EntityType::Line(l)).unwrap());
            }
            (h1, line_handles[0])
        };

        // PickFromDrawing closes modal and activates MultiPlotFramePickCommand.
        let _ = app.update_multiplot(MultiPlotMsg::Open);
        let _ = app.update_multiplot(MultiPlotMsg::PickFromDrawing);
        assert!(app.active_modal.is_none());
        assert!(app.tabs[tab].active_cmd.is_some());

        // Picking the Insert selects Block mode TB_A3 (2 frames).
        app.finish_multiplot_frame_pick(Some(insert_h));
        assert_eq!(app.active_modal, Some(ModalKind::MultiPlot));
        assert_eq!(app.multiplot.detect_mode, FrameDetectMode::Block);
        assert_eq!(app.multiplot.target_name, "TB_A3");
        assert_eq!(app.multiplot.frames.len(), 2);

        // Picking one LINE of the A4 4-LINE border selects Layer BORDERS with size filter (1 A4 frame, small box excluded).
        app.finish_multiplot_frame_pick(Some(line_h));
        assert_eq!(app.multiplot.detect_mode, FrameDetectMode::Layer);
        assert_eq!(app.multiplot.target_name, "BORDERS");
        assert!(app.multiplot.match_sample_size);
        assert_eq!(app.multiplot.frames.len(), 1);

        // AddWindow appends a manual frame.
        let _ = app.update_multiplot(MultiPlotMsg::AddWindow);
        assert!(app.active_modal.is_none());
        app.finish_multiplot_window_pick(Some((
            glam::DVec3::new(1000.0, 0.0, 0.0),
            glam::DVec3::new(1297.0, 210.0, 0.0),
        )));
        assert_eq!(app.active_modal, Some(ModalKind::MultiPlot));
        assert_eq!(app.multiplot.frames.len(), 2);
        assert_eq!(app.multiplot.sort_order, FrameSortOrder::Manual);
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::parse_scale_ratio;

    #[test]
    fn a_batch_plot_scale_reads_each_side_as_a_factor() {
        assert_eq!(parse_scale_ratio("1:100"), Some(0.01));
        assert_eq!(parse_scale_ratio("1:=2*50"), Some(0.01));
        assert_eq!(parse_scale_ratio("=1/4"), Some(0.25));
        assert_eq!(parse_scale_ratio("1:2m"), None);
        assert_eq!(parse_scale_ratio("0:100"), None);
        assert_eq!(parse_scale_ratio(""), None);
    }
}
