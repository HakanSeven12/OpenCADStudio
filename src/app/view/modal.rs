use super::super::{Message, OpenCADStudio};
use crate::t;
use iced::widget::{button, column, container, row, text, Space};
use iced::{Background, Element, Fill, Fit, Theme};
use std::borrow::Cow;
use crate::ui::window::layers::LayerMsg;
use crate::ui::messages::SaveMsg;
use crate::ui::messages::BlockEditMsg;
#[cfg(target_arch = "wasm32")]
use crate::ui::messages::WebMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::ExternalChangeMsg;
use crate::ui::messages::SaveWarningMsg;
use crate::ui::messages::UnsavedDialogMsg;
use crate::ui::messages::FileAssociationMsg;
use crate::ui::window::about::AboutMsg;

#[cfg(test)]
#[path = "conversion_loss_tests.rs"]
mod conversion_loss_tests;
#[cfg(test)]
#[path = "ifccad_tests.rs"]
mod ifccad_tests;
#[cfg(test)]
#[path = "unsaved_changes_tests.rs"]
mod unsaved_changes_tests;

impl OpenCADStudio {
    /// Title shown in the active modal's title bar. Keep in sync with the
    /// [`Self::modal_content`] dispatch.
    pub(super) fn modal_title(&self) -> String {
        self.active_modal
            .map(|kind| self.modal_title_for(kind))
            .unwrap_or_default()
    }

    /// Title of dialog `kind`'s title bar (or of its own window).
    pub(crate) fn modal_title_for(&self, kind: super::super::ModalKind) -> String {
        use super::super::ModalKind as K;
        match Some(kind) {
            Some(K::Filter) => self.filter_tool_title(),
            Some(K::QuickSelect) => super::qselect_tool_title(self.selection_ui.transparent_select.as_deref()),
            Some(K::LayerImport) => crate::t!("Import layers").into_owned(),
            Some(K::About) => crate::tr!("modal", "about"),
            Some(K::Shortcuts) => crate::tr!("modal", "keyboard-shortcuts"),
            Some(K::Aliases) => crate::tr!("modal", "command-aliases"),
            Some(K::NamedParameters) => crate::t!("Named Parameters").into_owned(),
            Some(K::BlockEditorSettings) => crate::t!("Block Editor Settings").into_owned(),
            Some(K::VisualStyles) => crate::t!("Visual Styles Manager").into_owned(),
            Some(K::BlockCycleOrder) => crate::t!("Grip Cycle Order").into_owned(),
            Some(K::Options) => crate::tr!("action", "options"),
            Some(K::FindReplace) => crate::tr!("modal", "find-replace"),
            Some(K::Overkill) => crate::t!("Delete Duplicate Objects").into_owned(),
            Some(K::ArrayClassic) => crate::t!("Array").into_owned(),
            Some(K::ConformSurface) => crate::t!("Surface Conformance").into_owned(),
            Some(K::CompositeSurface) => crate::t!("Create Composite Surface").into_owned(),
            Some(K::SurfaceElevations) => crate::t!("Elevation Colors").into_owned(),
            Some(K::ShrinkWrap) => crate::t!("Shrink Wrap").into_owned(),
            Some(K::SurfaceOffset) => crate::t!("Offset Surface").into_owned(),
            Some(K::CutFillMap) => crate::t!("Cut/Fill Map").into_owned(),
            Some(K::ChangeElevation) => crate::t!("Change Elevation").into_owned(),
            Some(K::CorridorProperties) => crate::t!("Corridor Properties").into_owned(),
            Some(K::CorridorSection) => crate::t!("Corridor Section").into_owned(),
            Some(K::SectionVolumes) => crate::t!("Section Volumes").into_owned(),
            Some(K::SectionSheets) => crate::t!("Section Sheets").into_owned(),
            Some(K::ConformString) => crate::t!("String Conformance").into_owned(),
            Some(K::ExtendGrade) => crate::t!("Extend Grade").into_owned(),
            Some(K::AlignmentReport) => crate::t!("Alignment Report").into_owned(),
            Some(K::ConformDrainage) => crate::t!("Drainage Conformance").into_owned(),
            Some(K::McExport) => crate::t!("Machine Control Export").into_owned(),
            Some(K::ConformPoint) => crate::t!("Point Conformance").into_owned(),
            Some(K::GeometryCleanupSettings) => crate::t!("Geometry Cleanup Settings").into_owned(),
            Some(K::PluginManager) => crate::tr!("modal", "plugin-manager"),
            Some(K::PluginConsent) => crate::t!("Approve Native Plugins").into_owned(),
            // Asked for with nothing newer out, it is the check's own window (#5391).
            Some(K::UpdateNotice) if self.lifecycle.update_notice_version.is_none() => {
                crate::tr!("modal", "check-for-updates")
            }
            Some(K::UpdateNotice) => crate::tr!("modal", "update-available"),
            Some(K::DonationPrompt) => crate::tr!("donation", "title"),
            Some(K::LayerStateManager) => crate::tr!("modal", "layer-state-manager"),
            Some(K::LayerTranslator) => crate::t!("Layer Translator").into_owned(),
            Some(K::DrawingUnits) => crate::t!("Drawing Units").into_owned(),
            Some(K::PlanSheets) => crate::t!("Plan Sheets").into_owned(),
            Some(K::TitleBlock) => crate::t!("Title Block Wizard").into_owned(),
            Some(K::TitlePlace) => crate::t!("Place Title Block").into_owned(),
            Some(K::TitleSheets) => crate::t!("Manage Title Blocks").into_owned(),
            Some(K::RibbonCustomize) => crate::tr!("ribbon-customize", "window-title"),
            Some(K::BlockDefinition) => crate::t!("Block Definition").into_owned(),
            Some(K::PdfAttach) => match self.pdf_dialogs.pdf_attach.as_ref().map(|s| s.kind) {
                Some(document::entities::UnderlayType::Dwf) => {
                    crate::t!("Attach DWF Underlay").into_owned()
                }
                Some(document::entities::UnderlayType::Dgn) => {
                    crate::t!("Attach DGN Underlay").into_owned()
                }
                _ => crate::t!("Attach PDF Underlay").into_owned(),
            },
            Some(K::PointCloudAttach) => crate::t!("Attach Point Cloud").into_owned(),
            Some(K::PointCloudColorMap) => crate::t!("Point Cloud Color Map").into_owned(),
            Some(K::PcSection) => crate::t!("Extract Section Lines from Point Cloud").into_owned(),
            Some(K::ViewBackground) => format!(
                "{} — {}",
                crate::tr!("view-background", "title"),
                self.dialogs.view_background
                    .as_ref()
                    .map_or("", |s| s.view.as_str())
            ),
            Some(K::ImageAdjust) => crate::tr!("image-adjust", "title"),
            Some(K::RefEdit) => crate::tr!("ref-edit", "dialog-title"),
            Some(K::PdfPassword) => crate::tr!("pdf-password", "title"),
            Some(K::DimInspect) => crate::tr!("dim-inspect", "title"),
            Some(K::TableCellBorders) => crate::tr!("table-cells", "borders-title"),
            Some(K::TableCellContents) => crate::tr!("table-cells", "contents-title"),
            Some(K::TableCellBlock) => crate::tr!("table-cells", "block-title"),
            Some(K::TableCellFormat) => crate::tr!("table-cells", "format-title"),
            Some(K::TableCellWarning) => crate::tr!("table-cells", "warning-title"),
            Some(K::AnnotationScalePrompt) => crate::tr!("anno-scale-prompt", "title"),
            Some(K::SurfaceList) if self.surface_list.as_ref().is_some_and(|s| s.clouds.is_some()) => crate::t!("Select Point Cloud").into_owned(),
            Some(K::SurfaceDetail) => crate::t!("Surface Detail").into_owned(),
            Some(K::SurfaceList) => crate::t!("Select a Surface").into_owned(),
            Some(K::CorridorPoints) => crate::t!("Create COGO Points").into_owned(),
            Some(K::CreateSurface) => crate::t!("Create Surface").into_owned(),
            Some(K::GradingGroupSelect) => crate::t!("Select Grading Group").into_owned(),
            Some(K::CorridorSurfaces) => crate::t!("Create Corridor Surfaces").into_owned(),
            Some(K::CropSurface) => crate::t!("Create Cropped Surface").into_owned(),
            Some(K::Grading) => self.dialogs.grading_dialogs.windows.last().map_or_else(String::new, |w| w.title()),
            // The window's title follows the page it shows over Create
            // Parcels (measured: each is its own window there).
            Some(K::ParcelCreate) if self.dialogs.parcel_dialogs.create.as_ref().is_some_and(|w| w.site_props.is_some()) => {
                format!("{} - {}", crate::t!("Site Properties"), self.dialogs.parcel_dialogs.create.as_ref().and_then(|w| w.site_props.as_ref()).map_or("", |p| p.name.as_str()))
            }
            Some(K::ParcelCreate) if self.dialogs.parcel_dialogs.create.as_ref().is_some_and(|w| w.style_detail.is_some()) => crate::t!("Style Detail").into_owned(),
            Some(K::ParcelCreate) if self.dialogs.parcel_dialogs.create.as_ref().is_some_and(|w| w.marker_edit.is_some()) => {
                format!("{} - {}", crate::t!("Marker Style"), self.dialogs.parcel_dialogs.create.as_ref().and_then(|w| w.marker_edit.as_ref()).map_or("", |e| e.title.as_str()))
            }
            Some(K::ParcelCreate) if self.dialogs.parcel_dialogs.create.as_ref().and_then(|w| w.style_edit.as_ref()).and_then(|e| e.design.as_ref()).is_some_and(|d| d.template_edit.is_some()) => {
                crate::t!("Name Template").into_owned()
            }
            Some(K::ParcelCreate) if self.dialogs.parcel_dialogs.create.as_ref().is_some_and(|w| w.style_edit.is_some()) => {
                format!("{} - {}", crate::t!("Parcel Style"), self.dialogs.parcel_dialogs.create.as_ref().and_then(|w| w.style_edit.as_ref()).map_or("", |e| e.title.as_str()))
            }
            Some(K::ParcelCreate) if self.dialogs.parcel_dialogs.create.as_ref().is_some_and(|w| w.form == crate::ui::window::parcel_dialogs::ParcelForm::Layout) => crate::t!("Create Parcels - Layout").into_owned(),
            Some(K::ParcelCreate) => crate::t!("Create Parcels - From objects").into_owned(),
            Some(K::ParcelRow) => crate::t!("Create Right Of Way").into_owned(),
            Some(K::FeatureLineCreate) => {
                let w = self.dialogs.feature_line_dialogs.create.as_ref();
                match w {
                    Some(w) if w.site_props.is_some() => format!("{} - {}", crate::t!("Site Properties"), w.site_props.as_ref().map_or("", |p| p.name.as_str())),
                    Some(w) if w.template_edit.is_some() => crate::t!("Name Template").into_owned(),
                    Some(w) if w.layer_pick => crate::t!("Layer").into_owned(),
                    Some(w) if w.assign_window.is_some() => crate::t!("Assign Elevations").into_owned(),
                    Some(w) if w.weed_window.is_some() => crate::t!("Weed Vertices").into_owned(),
                    Some(w) => crate::t!(crate::ui::window::feature_line_dialogs::title_of(w.form)).into_owned(),
                    None => String::new(),
                }
            }
            Some(K::FeatureLineList) => match self.dialogs.feature_line_dialogs.list.as_ref().map(|l| l.kind) {
                Some(crate::ui::window::feature_line_dialogs::PickKind::Alignment) => crate::t!("Select Alignment").into_owned(),
                Some(crate::ui::window::feature_line_dialogs::PickKind::Surface) => crate::t!("Select Surface").into_owned(),
                _ => crate::t!("Select Feature Line").into_owned(),
            },
            Some(K::FeatureLineCorridor) => crate::t!("Extract Corridor Feature Lines").into_owned(),
            Some(K::ParcelMisc) if self.dialogs.parcel_dialogs.site_edit.is_some() => {
                format!("{} - {}", crate::t!("Site Properties"), self.dialogs.parcel_dialogs.site_edit.as_ref().map_or("", |(_, p, _)| p.name.as_str()))
            }
            Some(K::ParcelMisc) if self.dialogs.parcel_dialogs.table.is_some() => crate::t!("Table Creation").into_owned(),
            Some(K::ParcelMisc) if self.dialogs.parcel_dialogs.renumber.as_ref().is_some_and(|w| w.site_only) => crate::t!("Site").into_owned(),
            Some(K::ParcelMisc) => crate::t!("Renumber/Rename Parcels").into_owned(),
            Some(K::PointBlocks) => crate::t!("Create Blocks from COGO Points").into_owned(),
            Some(K::BlockDuplicate) => crate::t!("Point Blocks with Duplicate Point Numbers Found").into_owned(),
            Some(K::DuplicatePoint) => crate::t!("Duplicate Point Number").into_owned(),
            Some(K::PointSettings) => crate::t!("Point Creation Settings").into_owned(),
            Some(K::TraverseSettings) => crate::t!("Traverse Editor Settings").into_owned(),
            Some(K::TraverseUnsaved) => crate::t!("Traverse Editor").into_owned(),
            Some(K::TraverseNotice) => self.palettes.traverse_notice.as_ref().map_or_else(String::new, |n| crate::t!(n.0).into_owned()),
            Some(K::TraverseAdjust) => crate::t!("Traverse Adjustment").into_owned(),
            Some(K::TraverseAdjustSettings) => crate::t!("COGO Adjustment Settings").into_owned(),
            Some(K::PointGroup) => format!(
                "{} - {}",
                crate::t!("Point Group Properties"),
                self.point_ui.point_tools.point_group.as_ref().map_or("", |s| s.name.as_str())
            ),
            Some(K::MTextDialog) => {
                use crate::ui::window::mtext_dialogs::MTextDialog as D;
                crate::t!(match self.mtext_ui.mtext_dialog {
                    Some(D::Paragraph(_)) => "Paragraph",
                    Some(D::Columns(_)) => "Column Settings",
                    Some(D::Mask(_)) => "Background Mask",
                    Some(D::Charset(_)) => "Character Set",
                    Some(D::StyleChange(_)) => "Text Style Change",
                    Some(D::Dictionaries(_)) => "Dictionaries",
                    Some(D::SpellSettings(_)) => "Check Spelling Settings",
                    Some(D::Highlight(_)) => "Text Highlight Color",
                    Some(D::Stack(_)) => "Stack Properties",
                    Some(D::AutoStack(_)) => "AutoStack Properties",
                    Some(D::ListsToggle(_)) => "Bullets and Lists",
                    _ => "Find and Replace",
                })
                .into_owned()
            }
            Some(K::TableCellEntry) => crate::tr!("table-cells", "entry-title"),
            Some(K::PdfShxSettings) => crate::tr!("pdf-shx", "title"),
            Some(K::UnderlayLayers) => crate::t!("Underlay Layers").into_owned(),
            Some(K::PdfImportSettings) => crate::t!("PDF Import Settings").into_owned(),
            Some(K::Txt2MtxtSettings) => crate::tr!("txt2mtxt", "title"),
            Some(K::MatchPropSettings) => crate::tr!("matchprop-settings", "title"),
            Some(K::Spell) => crate::ui::window::spell_dialog::title(),
            Some(K::PdfImportFile) => crate::t!("Import PDF").into_owned(),
            #[cfg(not(target_arch = "wasm32"))]
            Some(K::DocxDrop) => crate::tr!("docx-drop", "title"),
            #[cfg(not(target_arch = "wasm32"))]
            Some(K::SpreadsheetDrop) => crate::tr!("spreadsheet-drop", "title"),
            Some(K::ImportFile) => crate::t!("Import File").into_owned(),
            Some(K::IfcPlan) => crate::tr!("ifc2plan", "title"),
            Some(K::DgnImport) => crate::t!("DGN Import").into_owned(),
            Some(K::TdsImport) => crate::tr!("import-3ds", "title"),
            Some(K::TdsMaterial) => crate::tr!("import-3ds-alert", "title"),
            Some(K::TdsMissingMap) => crate::tr!("import-3ds", "title"),
            Some(K::HatchBoundaryWarning) => crate::tr!("hatch-warning", "title"),
            Some(K::ExtractionOutdated) => crate::tr!("extraction-outdated", "title"),
            Some(K::XrefAttach) => crate::t!("Attach External Reference").into_owned(),
            Some(K::WriteBlock) => crate::t!("Write Block").into_owned(),
            Some(K::GeometricTolerance) => crate::t!("Geometric Tolerance").into_owned(),
            Some(K::AttDef) => crate::t!("Attribute Definition").into_owned(),
            Some(K::AttDefEdit) => crate::t!("Edit Attribute Definition").into_owned(),
            Some(K::InsertAttributes) => crate::t!("Edit Attributes").into_owned(),
            Some(K::AttMan) => crate::t!("Block Attribute Manager").into_owned(),
            Some(K::CountInvalidArea) => crate::t!("Count - Invalid Area").into_owned(),
            Some(K::Field) => crate::t!("Field").into_owned(),
            Some(K::DraftingSettings) => crate::t!("Drafting Settings").into_owned(),
            Some(K::AutoConstrainSettings) => crate::t!("Constraint Settings").into_owned(),
            Some(K::LayerStateEditor) => crate::tr!("modal", "edit-layer-state"),
            Some(K::Plot) => crate::tr!("modal", "plot"),
            Some(K::PlotPreview) => crate::t!("Plot Preview").into_owned(),
            Some(K::PrintAll) => t!("Print All").into_owned(),
            Some(K::MultiPlot) => t!("MultiPlot — Model Space").into_owned(),
            Some(K::LayoutManager) => crate::tr!("modal", "layout-manager"),
            Some(K::ScaleManager) => crate::tr!("modal", "scale-manager"),
            Some(K::StyleImport) => t!("Import Styles").into_owned(),
            Some(K::AnnoObjectScale) => crate::tr!("modal", "annotation-object-scale"),
            Some(K::Hyperlink) if self.hyperlink_dialog.hyperlink_options.edit => {
                crate::tr!("hyperlink-dialog", "title-edit")
            }
            Some(K::Hyperlink) => crate::tr!("hyperlink-dialog", "title-insert"),
            Some(K::InsertTable) => crate::t!("Insert Table").into_owned(),
            Some(K::DataLinkManager) => crate::t!("Data Link Manager").into_owned(),
            Some(K::DataExtraction) => crate::t!("Data Extraction Wizard").into_owned(),
            Some(K::DataExtractionUnsaved) => {
                crate::t!("Data Extraction - Unsaved Drawing").into_owned()
            }
            Some(K::Plotstyle) => crate::tr!("modal", "plot-style-editor"),
            Some(K::TextStyle) => crate::tr!("modal", "text-style-manager"),
            Some(K::MlStyle) => crate::tr!("modal", "multiline-style-manager"),
            Some(K::LinetypeManager) => crate::tr!("modal", "linetype-manager"),
            Some(K::TableStyle) => crate::tr!("modal", "table-style-manager"),
            Some(K::MLeaderStyle) => {
                crate::ui::style::mleaderstyle::title(&self.style_dialogs.mls, &self.style_dialogs.mleaderstyle_selected)
            }
            Some(K::DimStyle) => crate::ui::style::dimstyle::title(&self.style_dialogs.dsd),
            Some(K::AssocPrompt) => crate::tr!("modal", "default-application"),
            Some(K::AecDropWarning) => crate::tr!("modal", "save-warning"),
            Some(K::ConversionLoss) => crate::tr!("modal", "save-warning"),
            Some(K::IfccadAlphaWarning) => crate::tr!("ifccad-ui", "alpha-title"),
            #[cfg(not(target_arch = "wasm32"))]
            Some(K::FileInUse) => crate::tr!("modal", "unable-save"),
            #[cfg(not(target_arch = "wasm32"))]
            Some(K::ExternalChange) => crate::tr!("modal", "drawing-changed"),
            Some(K::LayerDeleteWarning) => crate::tr!("modal", "delete-layer"),
            Some(K::Unsaved) => crate::tr!("modal", "unsaved-changes"),
            Some(K::BlockEditChanges) => crate::t!("Block - Save Parameter Changes?").into_owned(),
            Some(K::BlockEditPicker) => crate::t!("Edit Block Definition").into_owned(),
            Some(K::Rename) => crate::tr!("rename-dialog", "title"),
            Some(K::Purge) => crate::tr!("purge-dialog", "title"),
            Some(K::DrawingProperties) => crate::tr!("dwgprops-dialog", "title"),
            Some(K::GeographicLocation) => {
                crate::tr!("geographic-location-dialog", "title")
            }
            Some(K::ViewTemplates) => crate::t!("View Templates").into_owned(),
            Some(K::ReviewNote) => crate::tr!("review-note-dialog", "title"),
            Some(K::SelectSimilarSettings) => crate::tr!("select-similar", "title"),
            Some(K::BlockVisibility) => crate::t!("Visibility States").into_owned(),
            Some(K::BlockLookup) => crate::t!("Property Lookup Table").into_owned(),
            Some(K::BlockPropertiesTable) => crate::t!("Block Properties Table").into_owned(),
            Some(K::BlockSaveAs) => crate::t!("Save Block As").into_owned(),
            Some(K::PointStyle) => crate::tr!("modal", "point-style"),
            Some(K::AttributeEditor) => crate::tr!("modal", "attribute-editor"),
            Some(K::SaveDialog) => crate::tr!("modal", "save-drawing-as"),
            Some(K::Recovery) => crate::tr!("modal", "recovery-report"),
            Some(K::MissingFonts) => crate::t!("Missing fonts").into_owned(),
            Some(K::ServerPrompt) => crate::t!("Files on a Server").into_owned(),
            Some(K::RecoveryPrompt) => crate::tr!("modal", "recovery-prompt"),
            Some(K::DrawingRecovery) => crate::tr!("modal", "recovery-prompt"),
            #[cfg(target_arch = "wasm32")]
            Some(K::AutosaveRestore) => crate::t!("Recover Drawing").into_owned(),
            Some(K::GpuWarning) => crate::tr!("gpu", "title"),
            Some(K::XrefHelp) => crate::t!("Reference Manager Help").into_owned(),
            Some(K::SheetSet) => self
                .sheet_sets.sheet_set
                .dialog
                .as_ref()
                .map(|d| d.title())
                .unwrap_or_default(),
            Some(K::PluginDialog) => self
                .plugins.plugin_dialog_state
                .as_ref()
                .map(|s| s.title())
                .unwrap_or_else(|| "Plugin Dialog".to_string()),
            None => String::new(),
        }
    }
    pub(super) fn plot_modal_content<'s>(&'s self, extra: iced::Vector) -> Element<'s, Message> {
        sized_flow(extra, 940, 690, |flow| {
            crate::ui::window::plot::view_window(&self.plot_ui.plot_dialog, self.print_all.print_all_options, flow)
        })
    }
    /// Build the currently-open modal dialog's content (Plan B), or `None`.
    /// Iced 0.15 measures the content first, so dialogs start at their natural
    /// size and overflowing regions become scrollable where a cap is supplied.
    pub(super) fn modal_content<'s>(&'s self) -> Option<Element<'s, Message>> {
        self.modal_content_for(self.active_modal?, self.modal_frame.modal_resize)
    }

    /// What Enter does in dialog `kind`: the message of its default button, as
    /// the dialog shows it now.
    pub(in crate::app) fn dialog_enter_answer(
        &self,
        kind: super::super::ModalKind,
    ) -> Option<Message> {
        crate::ui::style::form::enter_answer(|| self.modal_content_for(kind, iced::Vector::ZERO))
    }

    /// What Escape sends in dialog `kind`: the cancel of the question or
    /// short form open in it (`form::on_escape_first`), as the dialog shows
    /// it now. `None`: Escape closes the dialog.
    pub(in crate::app) fn dialog_escape_answer(
        &self,
        kind: super::super::ModalKind,
    ) -> Option<Message> {
        crate::ui::style::form::escape_answer(|| self.modal_content_for(kind, iced::Vector::ZERO))
    }

    /// Dialog `kind`'s content, `ex` past its natural size: the active modal,
    /// an open tool's frame, or a window of its own.
    pub(crate) fn modal_content_for<'s>(
        &'s self,
        kind: super::super::ModalKind,
        ex: iced::Vector,
    ) -> Option<Element<'s, Message>> {
        Some(match kind {
            super::super::ModalKind::Filter => {
                self.filter_tool_content(self.dialogs.filter_dialog.as_ref()?, ex)
            }
            super::super::ModalKind::QuickSelect => {
                let state = self.dialogs.qselect.as_ref()?;
                super::qselect_tool_content(
                    state,
                    self.selection_ui.transparent_select.as_deref(),
                    self.set_target_row(state.target, state.result, &state.set_name),
                    ex,
                )
            }
            super::super::ModalKind::LayerImport => {
                self.layer_import_tool_content(self.layer_manager.layer_import.as_ref()?, ex)
            }
            super::super::ModalKind::StyleImport => sized_flow(ex, 540, 480, |flow| {
                crate::ui::style::style_manager::import_view(
                    self.style_manager.style_import
                        .as_ref()
                        .expect("style import dialog without draft"),
                    &self.tabs[self.active_tab].scene.session.document,
                    flow,
                )
            }),
            super::super::ModalKind::About => {
                automatic_flow(ex, |sizing| {
                    crate::ui::window::about::view_window(sizing, &crate::BUILD_INFO)
                })
            }
            super::super::ModalKind::XrefHelp => {
                automatic_flow(ex, crate::ui::window::xref_help::view_window)
            }
            super::super::ModalKind::Shortcuts => self.shortcuts_modal_content(ex),
            super::super::ModalKind::Aliases => self.aliases_modal_content(ex),
            super::super::ModalKind::NamedParameters => {
                let scene = &self.tabs[self.active_tab].scene;
                sized_flow(ex, 820, 520, |flow| {
                    crate::ui::window::named_parameters::view_window(
                        &self.named_parameter_editor_rows,
                        self.named_parameter_editor_error.as_deref(),
                        scene,
                        flow,
                    )
                })
            }
            super::super::ModalKind::BlockEditorSettings => {
                crate::ui::window::block_editor_settings::view_window(
                    self.block_dialogs.block_editor_settings.as_ref()?,
                )
            }
            super::super::ModalKind::BlockCycleOrder => {
                crate::ui::window::block_cycle_order::view_window(self.block_dialogs.block_cycle_order.as_ref()?)
            }
            super::super::ModalKind::VisualStyles => {
                let tab = &self.tabs[self.active_tab];
                crate::ui::window::visual_styles::view_window(
                    crate::ui::window::visual_styles::View {
                        current: tab.render_mode,
                        crease: self.dialogs.visual_styles_crease.as_deref()?,
                        occluded: self.theme.model_space.occluded_edges,
                        silhouette: tab.scene.session.document.header.display_silhouette,
                    },
                )
            }
            super::super::ModalKind::Options => {
                let dirty = self.options_dirty();
                let close_confirm = self.options_dialog.options_restore_confirm;
                sized_flow(ex, 1100, 760, |flow| {
                    crate::ui::window::options::view_window(
                        self.new_drawing_format(),
                        self.prefs.file_assoc_enabled,
                        self.prefs.show_constraint_values,
                        &self.theme.ui_theme,
                        &self.theme.theme_color_inputs,
                        self.prefs.language,
                        self.prefs.options_tab,
                        &self.options_dialog.search,
                        self.prefs.cursor_size,
                        crate::ui::window::options::SelectionPrefs {
                            pick_box: self.prefs.pick_box,
                            aperture: self.snapper.osnap_radius_px.round() as i32,
                            pick_add: self.prefs.pick_add,
                            pick_drag_mode: self.pick_drag_mode,
                            scale_pick_mode: crate::modules::draw::defaults::get_scale_pick_mode(),
                            pick_auto: self.prefs.pick_auto,
                            pick_first: self.prefs.pick_first,
                            grip_object_limit: self.prefs.grip_object_limit,
                            selection_cycling: self.selection_ui.selection_cycling > 0,
                        },
                        crate::ui::window::options::AppPrefs {
                            savetime_min: self.prefs.savetime_min,
                            backup_on_save: self.prefs.backup_on_save,
                            check_missing_fonts: self.prefs.check_missing_fonts,
                            check_updates_at_startup: self.prefs.check_updates_at_startup,
                            install_updates_automatically: self
                                .prefs
                                .install_updates_automatically,
                            app_menu_recent: self.prefs.app_menu_recent,
                            start_recent: self.prefs.start_recent,
                            start_recent_centre: self.prefs.start_recent_centre,
                            start_tutorials: self.prefs.start_tutorials,
                            start_discussions: self.prefs.start_discussions,
                            transmittal_layout: self.prefs.transmittal_layout,
                            page_setup_on_new_layout: self.plot_ui.plot_dialog.page_setup_on_new_layout,
                            textfill: self.prefs.textfill,
                            cliprompt_lines: self.prefs.cliprompt_lines,
                            commandline_fade_ms: self.prefs.commandline_fade_ms,
                            xref_fade: self.ribbon.xref_fade,
                            autocomplete: self.prefs.autocomplete,
                            command_descriptions: self.prefs.command_descriptions,
                            command_line_follow_active_tab: self.prefs.command_line_follow_active_tab,
                            command_line_opacity: self.command_line.opacity_percent(),
                            command_line_font: self.command_line.font_family().to_owned(),
                            command_line_font_size: self.command_line.font_size(),
                            show_menu_bar: self.prefs.show_menu_bar,
                            menu_bar_position: self.prefs.menu_bar_position,
                            show_ribbon: !self.prefs.ribbon_closed,
                            qat_position: self.ribbon.layout().qat_position,
                            show_status_bar: !self.prefs.status_bar_hidden,
                            ribbon_centered: self.ribbon.layout().centered,
                            ribbon_wheel_tabs: self.ribbon.layout().wheel_switches_tabs,
                            animated_tips: self.ribbon.layout().animated_tips,
                            hatch_associative: self.prefs.hatch_associative,
                            insunits_def_source: self.prefs.insunits_def_source,
                            insunits_def_target: self.prefs.insunits_def_target,
                            zoom_wheel_reversed: self.prefs.zoom_wheel_reversed,
                            plan_lock: self.prefs.plan_lock,
                            allow_all_servers: self.prefs.allow_all_servers,
                            trusted_servers: self.prefs.trusted_servers.clone(),
                            server_input: self.options_dialog.server_input.clone(),
                            navigation_style: self.prefs.navigation_style,
                            touchpad_pan: self.prefs.touchpad_pan,
                            keypad_decimal_point: self.prefs.keypad_decimal_point,
                            typed_numbers: self.prefs.typed_numbers,
                            ui_scale_percent: self.prefs.ui_scale_percent,
                            zoom_factor: self.prefs.zoom_factor,
                            texteditmode: self.prefs.texteditmode,
                            dimension_continue_mode: self.prefs.dimension_continue_mode,
                            qdim_snap_priority: self.prefs.quick_dimension_snap_priority,
                            annotation_auto_scale: self.anno_scale.annotation_auto_scale,
                            polar_increment_deg: self.prefs.polar_increment_deg,
                            autosnap_magnet: self.prefs.autosnap_magnet,
                            show_viewcube: self.prefs.show_viewcube,
                            show_ucs_icon: self.prefs.show_ucs_icon,
                            ucs_icon_at_origin: self.prefs.ucs_icon_at_origin,
                            right_click_mode: self.prefs.right_click_mode,
                            right_click_hold_ms: self.prefs.right_click_hold_ms,
                            context_submenus_beside: self.prefs.context_submenus_beside,
                            // Quad display options (docs/quad-menu.md §3.7);
                            // wired in update/context_menu.rs.
                            quad_on: self.prefs.quad,
                            quad_on_hover: self.prefs.quad_on_hover,
                            quad_on_select: self.prefs.quad_on_select,
                            quad_on_right_click: self.prefs.quad_on_right_click,
                            quad_suppress_hover_when_selection: self
                                .prefs.quad_suppress_hover_when_selection,
                            quad_width: self.prefs.quad_width,
                            quad_command_launch: self.prefs.quad_command_launch,
                            quad_hover_delay_ms: self.prefs.quad_hover_delay_ms,
                        },
                        crate::ui::window::options::spacemouse::view(
                            self.prefs.spacemouse,
                            self.space_mouse.spacemouse.status(),
                            self.space_mouse.spacemouse_paused,
                            self.space_mouse.spacemouse_details,
                            self.plan_locked(self.active_tab),
                        ),
                        {
                            #[cfg(not(target_arch = "wasm32"))]
                            let page = crate::ui::window::options::graphics::view(
                                self.gpu.graphics_prefs,
                                crate::gpu_backend::active_gpu(),
                            );
                            #[cfg(target_arch = "wasm32")]
                            let page = Vec::new();
                            page
                        },
                        &self.snap_ui.snap_angle_input,
                        &self.options_dialog.zoom_factor_input,
                        {
                            let header = self
                                .tabs
                                .get(self.active_tab)
                                .map(|tab| &tab.scene.session.document.header);
                            crate::ui::window::options::DrawingPrefs {
                                available: header.is_some(),
                                isolines: header.map_or(4, |h| h.isolines),
                                display_silhouette: header.is_some_and(|h| h.display_silhouette),
                                surface_u: header.map_or(6, |h| h.surface_u_density),
                                surface_v: header.map_or(6, |h| h.surface_v_density),
                                surface_type: header.map_or(6, |h| h.surface_type),
                                record_solid_history: header
                                    .is_some_and(|h| h.record_solid_history),
                                show_solid_history: header.map_or(1, |h| h.show_solid_history),
                            }
                        },
                        {
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                crate::ui::window::options::Folders {
                                    config: crate::config::config_dir()
                                        .map(|p| p.display().to_string()),
                                    plot_styles: crate::io::plot_style::plot_styles_dir()
                                        .ok()
                                        .map(|p| p.display().to_string()),
                                    plugins: crate::plugin::external::plugins_dir()
                                        .map(|p| p.display().to_string()),
                                    autosave: Some(self.save_file_folder().display().to_string()),
                                    fonts: crate::io::font_repo::fonts_dir()
                                        .map(|p| p.display().to_string()),
                                    color_books: crate::ui::color_select::book::folder()
                                        .map(|p| p.display().to_string()),
                                    fonts_moved: crate::io::font_repo::fonts_folder().is_some(),
                                    plot_styles_moved: crate::io::plot_style::plot_styles_folder()
                                        .is_some(),
                                    support: crate::io::font_repo::support_folders()
                                        .iter()
                                        .map(|p| p.display().to_string())
                                        .collect(),
                                    templates: crate::config::templates_dir()
                                        .map(|p| p.display().to_string()),
                                }
                            }
                            #[cfg(target_arch = "wasm32")]
                            {
                                crate::ui::window::options::Folders::default()
                            }
                        },
                        &self.prefs.qnew_template,
                        self.prefs.double_click_block_refedit,
                        self.prefs.double_click_block_attedit,
                        &self.prefs.review_note_name,
                        self.prefs.cursor_type,
                        self.prefs.crosshair_color,
                        &self.options_dialog.crosshair_color_input,
                        self.prefs.snap_marker_color,
                        &self.snap_ui.snap_marker_color_input,
                        self.prefs.command_text_color,
                        &self.command_line_ui.command_text_color_input,
                        self.prefs.lineweight_display_scale,
                        self.tabs
                            .get(self.active_tab)
                            .is_some_and(|t| t.scene.session.document.header.lineweight_display),
                        self.prefs.line_smoothing,
                        self.prefs.lineweights_always,
                        &self.theme.model_space,
                        &self.theme.model_bg_input,
                        &self.theme.paper_bg_input,
                        &self.theme.desk_bg_input,
                        dirty,
                        close_confirm,
                        flow,
                    )
                })
            }
            super::super::ModalKind::DraftingSettings => {
                let state = self.drafting_settings.drafting_settings_state.as_ref();
                let dirty = self.drafting_settings_dirty();
                let confirm = self.drafting_settings.drafting_settings_close_confirm;
                sized_flow(ex, 1000, 600, |flow| {
                    if let Some(state) = state {
                        crate::ui::window::drafting_settings::view_window(
                            state, dirty, confirm, flow,
                        )
                    } else {
                        iced::widget::Space::new().into()
                    }
                })
            }
            super::super::ModalKind::AutoConstrainSettings => sized_flow(ex, 620, 610, |flow| {
                crate::ui::window::auto_constrain_settings::view_window(
                    &self.prefs.auto_constrain,
                    self.auto_constrain.auto_constrain_selected_row,
                    &self.auto_constrain.auto_constrain_distance_input,
                    &self.auto_constrain.auto_constrain_angle_input,
                    flow,
                )
            }),
            super::super::ModalKind::ArrayClassic => {
                let state = self.dialogs.array_classic.as_ref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::array_classic::view_window(
                        state,
                        crate::modules::draw::modify::array::MAX_ARRAY_ITEMS as u64,
                        flow,
                    )
                })
            }
            super::super::ModalKind::Overkill => {
                let state = self.dialogs.overkill_dialog.as_ref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::overkill::view_window(state, flow)
                })
            }
            super::super::ModalKind::ConformSurface => {
                let state = self.dialogs.conform_surface_dialog.as_ref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::conform_surface::view_window(state, flow)
                })
            }
            super::super::ModalKind::SurfaceElevations => {
                let state = self.dialogs.surface_elevations_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::surface_elevations::view_window(state, flow))
            }
            super::super::ModalKind::ShrinkWrap => {
                let state = self.dialogs.shrink_wrap_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::shrink_wrap::view_window(state, flow))
            }
            super::super::ModalKind::CompositeSurface => {
                let state = self.dialogs.composite_surface_dialog.as_ref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::composite_surface::view_window(state, flow)
                })
            }
            super::super::ModalKind::CutFillMap => {
                let state = self.dialogs.cutfill_map_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::cutfill_map::view_window(state, flow))
            }
            super::super::ModalKind::SurfaceOffset => {
                let state = self.dialogs.surface_offset_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::surface_offset::view_window(state, flow))
            }
            super::super::ModalKind::ExtendGrade => {
                let state = self.dialogs.extend_grade_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::extend_grade::view_window(state, flow))
            }
            super::super::ModalKind::AlignmentReport => {
                let state = self.dialogs.alignment_report_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::alignment_report::view_window(state, flow))
            }
            super::super::ModalKind::ChangeElevation => {
                let state = self.dialogs.change_elevation_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::change_elevation::view_window(state, flow))
            }
            super::super::ModalKind::CorridorProperties => {
                let state = self.dialogs.corridor_properties_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::corridor_properties::view_window(state, flow))
            }
            super::super::ModalKind::CorridorSection => {
                let state = self.dialogs.corridor_section_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::corridor_section::view_window(state, flow))
            }
            super::super::ModalKind::SectionSheets => {
                let state = self.dialogs.section_sheets_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::section_sheets::view_window(state, flow))
            }
            super::super::ModalKind::SectionVolumes => {
                let state = self.dialogs.section_volumes_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::section_volumes::view_window(state, flow))
            }
            super::super::ModalKind::ConformString => {
                let state = self.dialogs.conform_string_dialog.as_ref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::conform_string::view_window(state, flow)
                })
            }
            super::super::ModalKind::McExport => {
                let state = self.dialogs.mc_export_dialog.as_ref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::mc_export::view_window(state, flow)
                })
            }
            super::super::ModalKind::ConformPoint => {
                let state = self.dialogs.conform_point_dialog.as_ref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::conform_point::view_window(state, flow)
                })
            }
            super::super::ModalKind::ConformDrainage => {
                let state = self.dialogs.conform_drainage_dialog.as_ref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::conform_drainage::view_window(state, flow)
                })
            }
            super::super::ModalKind::GeometryCleanupSettings => {
                let dialog = self.palettes.geometry_cleanup.dialog.as_ref()?;
                let rescan = self.geometry_cleanup_scan_here(self.active_tab).is_some();
                automatic_flow(ex, |flow| {
                    crate::ui::window::geometry_cleanup_settings::view_window(dialog, rescan, flow)
                })
            }
            super::super::ModalKind::FindReplace => automatic_flow(ex, |flow| {
                crate::ui::window::find_replace::view_window(&self.dialogs.find_replace, flow)
            }),
            super::super::ModalKind::PluginManager => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    sized_flow(ex, 940, 600, |flow| {
                        crate::ui::window::plugin_manager::view_window(
                            &self.plugin_ui.disabled_plugins,
                            &self.plugin_ui.external_plugins,
                            &self.plugin_ui.loaded_plugin_ids,
                            &self.plugins.plugin_load_errors,
                            self.plugin_market(),
                            &self.theme.active_theme,
                            flow,
                        )
                    })
                }
                #[cfg(target_arch = "wasm32")]
                {
                    automatic_flow(ex, |flow| {
                        container(crate::ui::window::plugin_manager::view_web_notice())
                            .width(flow.width)
                            .height(flow.height)
                            .into()
                    })
                }
            }
            super::super::ModalKind::PluginConsent => sized_flow(ex, 640, 480, |flow| {
                crate::ui::window::plugin_manager::view_consent_modal(
                    &self.pending.pending_plugin_approvals,
                    flow,
                )
            }),
            super::super::ModalKind::UpdateNotice => {
                let latest = self.lifecycle.update_notice_version.as_deref();
                let body = self.lifecycle.update_notice_body.as_deref().unwrap_or("");
                let (w, h) = if latest.is_some() { (560, 460) } else { (420, 220) };
                sized_flow(ex, w, h, |flow| {
                    crate::ui::window::update_notice::view_window(
                        latest,
                        body,
                        self.lifecycle.update_notice_asset.is_some()
                            && self.lifecycle.update_progress.is_none(),
                        self.lifecycle.update_notice_wait,
                        self.lifecycle.update_status.as_deref().map(|line| {
                            let percent = self.lifecycle.update_progress.as_ref();
                            (line, percent.map(|p| p.load(std::sync::atomic::Ordering::Relaxed) as u8))
                        }),
                        flow,
                    )
                })
            }
            super::super::ModalKind::LayerTranslator => {
                use crate::modules::draw::layers::laytrans;
                let i = self.active_tab;
                let current = self.tabs[i].active_layer.clone();
                let sources = laytrans::source_layers(&self.tabs[i].scene, &current);
                let state = self.layer_manager.layer_translator.as_ref()?;
                sized_flow(ex, 760, 460, |flow| {
                    crate::ui::window::layer_translator::view_window(state, sources.clone(), flow)
                })
            }
            super::super::ModalKind::RibbonCustomize => {
                let state = self.menus.ribbon_customize.as_ref()?;
                let panels = self.ribbon.custom_panels();
                let suggestions = crate::ui::window::ribbon_customize::suggestions(
                    &state.draft,
                    self.command_line.command_names,
                    &self.command_line.dynamic_commands,
                    &self.command_aliases,
                );
                let commands = self.ribbon.user_commands();
                let taken: Vec<_> = commands
                    .iter()
                    .map(|command| self.taken_name_note(&command.name))
                    .collect();
                let width = crate::ui::window::ribbon_customize::DIALOG_WIDTH;
                let height = crate::ui::window::ribbon_customize::DIALOG_HEIGHT;
                let keys = state.keys.then(|| self.keys_view(state.keys_selected));
                let aliases = state.aliases.then(|| self.aliases_view());
                let does = |command: &str| self.command_does(command);
                sized_flow_min(ex, width, height as u16, |flow| {
                    crate::ui::window::ribbon_customize::view_window(
                        state,
                        &suggestions,
                        panels,
                        commands,
                        &taken,
                        keys.as_ref(),
                        aliases.as_ref(),
                        &does,
                        flow,
                    )
                })
            }
            super::super::ModalKind::PlanSheets => {
                let dialog = self.dialogs.plan_sheets.as_ref()?;
                sized_flow(ex, 460, 610, |flow| {
                    crate::ui::window::plan_sheets::view(&dialog.state, flow)
                })
            }
            super::super::ModalKind::TitleBlock => {
                let dialog = self.dialogs.title_block.as_ref()?;
                sized_flow(ex, 940, 740, |flow| {
                    crate::ui::window::title_block::wizard_view::view(&dialog.state, flow)
                })
            }
            super::super::ModalKind::TitlePlace => {
                let dialog = self.dialogs.title_place.as_ref()?;
                sized_flow(ex, 880, 600, |flow| {
                    crate::ui::window::title_block::place::view(&dialog.state, flow)
                })
            }
            super::super::ModalKind::TitleSheets => {
                let dialog = self.dialogs.title_sheets.as_ref()?;
                sized_flow(ex, 900, 560, |flow| {
                    crate::ui::window::title_block::sheets::view(&dialog.state, flow)
                })
            }
            super::super::ModalKind::DrawingUnits => {
                let state = self.dialogs.drawing_units.as_ref()?;
                // The two format groups sit side by side: narrower than that
                // they squeeze their lists, so the width does not go below
                // it; lower than the header, a few rows and the buttons, the
                // settings would have no room to scroll in. (#5083)
                let build = |flow| crate::ui::window::drawing_units::view_window(state, flow);
                crate::ui::modal::intrinsic_with_min(
                    build(crate::ui::modal::ModalSizing::INTRINSIC),
                    build(crate::ui::modal::ModalSizing::FILL),
                    iced::Size::new(640.0, 540.0),
                    ex,
                    iced::Size::new(640.0, 280.0),
                )
            }
            super::super::ModalKind::BlockDefinition => {
                let state = self.block_dialogs.block_definition.as_ref()?;
                sized_flow(ex, 600, 560, |flow| {
                    crate::ui::window::block_definition::view_window(state, flow)
                })
            }
            super::super::ModalKind::BlockEditPicker => {
                let state = self.block_dialogs.block_edit_picker.as_ref()?;
                sized_flow(ex, 540, 380, |flow| {
                    crate::ui::window::block_edit_picker::view(state, flow)
                })
            }
            super::super::ModalKind::SelectSimilarSettings => {
                crate::ui::window::select_similar::view_window(self.dialogs.select_similar_settings?)
            }
            super::super::ModalKind::DrawingProperties => {
                let state = self.dialogs.drawing_properties.as_ref()?;
                sized_flow(ex, 560, 440, |flow| {
                    crate::ui::window::drawing_properties::view(state, flow)
                })
            }
            super::super::ModalKind::GeographicLocation => {
                let state = self.dialogs.geographic_location.as_ref()?;
                sized_flow(ex, 600, 250, |flow| {
                    crate::ui::window::geographic_location::view(state, flow)
                })
            }
            super::super::ModalKind::ViewTemplates => {
                let dialog = self.dialogs.view_templates.as_ref()?;
                sized_flow(ex, 860, 600, |flow| {
                    crate::ui::window::view_templates::view(&dialog.state, flow)
                })
            }
            super::super::ModalKind::ReviewNote => {
                let state = self.dialogs.review_note.as_ref()?;
                sized_flow(ex, 520, 460, |flow| {
                    crate::ui::window::review_note::view(state, flow)
                })
            }
            super::super::ModalKind::Purge => {
                let state = self.dialogs.purge_dialog.as_ref()?;
                sized_flow(ex, 460, 520, |flow| {
                    crate::ui::window::purge::view(state, flow)
                })
            }
            super::super::ModalKind::Rename => {
                let state = self.dialogs.rename_dialog.as_ref()?;
                sized_flow(ex, 520, 420, |flow| {
                    crate::ui::window::rename::view(state, flow)
                })
            }
            super::super::ModalKind::BlockLookup => {
                let state = self.block_dialogs.block_lookup.as_ref()?;
                sized_flow(ex, 940, 600, |flow| {
                    crate::ui::window::block_lookup::view(state, flow)
                })
            }
            super::super::ModalKind::BlockPropertiesTable => {
                let state = self.block_dialogs.block_properties_table.as_ref()?;
                sized_flow(ex, 940, 600, |flow| {
                    crate::ui::window::block_properties_table::view(state, flow)
                })
            }
            super::super::ModalKind::BlockVisibility => {
                let state = self.block_dialogs.block_visibility.as_ref()?;
                sized_flow(ex, 580, 470, |flow| {
                    crate::ui::window::block_visibility::view(state, flow)
                })
            }
            super::super::ModalKind::BlockSaveAs => {
                let state = self.block_dialogs.block_save_as.as_ref()?;
                sized_flow(ex, 430, 370, |flow| {
                    crate::ui::window::block_save_as::view(state, flow)
                })
            }
            super::super::ModalKind::PdfAttach => {
                let state = self.pdf_dialogs.pdf_attach.as_ref()?;
                sized_flow(ex, 880, 540, |flow| {
                    crate::ui::window::pdf_dialogs::view_attach(state, flow)
                })
            }
            super::super::ModalKind::PointCloudAttach => {
                let state = self.point_ui.point_cloud_attach.as_ref()?;
                sized_flow(ex, 880, 700, |flow| {
                    crate::ui::window::pdf_dialogs::view_point_cloud_attach(state, flow)
                })
            }
            super::super::ModalKind::PointCloudColorMap => {
                let state = self.point_ui.point_cloud_color_map.as_ref()?;
                sized_flow(ex, 760, 560, |flow| {
                    crate::ui::window::pdf_dialogs::view_point_cloud_color_map(state, flow)
                })
            }
            super::super::ModalKind::PcSection => {
                let state = self.dialogs.pc_section.as_ref()?;
                sized_flow(ex, 760, 470, |flow| {
                    crate::ui::window::pdf_dialogs::view_pc_section(state, flow)
                })
            }
            super::super::ModalKind::ViewBackground => {
                let state = self.dialogs.view_background.as_ref()?;
                sized_flow(ex, 420, 560, |flow| {
                    crate::ui::window::pdf_dialogs::view_background(state, flow)
                })
            }
            super::super::ModalKind::ImageAdjust => {
                let state = self.dialogs.image_adjust.as_ref()?;
                sized_flow(ex, 520, 560, |flow| {
                    crate::ui::window::pdf_dialogs::image_adjust(state, flow)
                })
            }
            super::super::ModalKind::PdfShxSettings => {
                let state = self.pdf_dialogs.pdf_shx_dialog.as_ref()?;
                sized_flow(ex, 780, 600, |flow| {
                    crate::ui::window::pdf_shx_dialog::view(state, flow)
                })
            }
            super::super::ModalKind::PdfPassword => {
                let state = self.pdf_dialogs.pdf_password.as_ref()?;
                sized_flow(ex, 440, 430, |flow| {
                    crate::ui::window::pdf_password_dialog::view(state, flow)
                })
            }
            super::super::ModalKind::DimInspect => {
                let state = self.dialogs.dim_inspect_dialog.as_ref()?;
                sized_flow(ex, 480, 470, |flow| {
                    crate::ui::window::dim_inspect_dialog::view(state, flow)
                })
            }
            super::super::ModalKind::TableCellBorders => {
                let state = self.table_edit_ui.table_cell_borders.as_ref()?;
                sized_flow(ex, 470, 420, |flow| {
                    crate::ui::window::table_cell_dialog::view_borders(state, flow)
                })
            }
            super::super::ModalKind::TableCellContents => {
                let state = self.table_edit_ui.table_cell_contents.as_ref()?;
                sized_flow(ex, 440, 400, |flow| {
                    crate::ui::window::table_cell_dialog::view_contents(state, flow)
                })
            }
            super::super::ModalKind::TableCellBlock => {
                let state = self.table_edit_ui.table_cell_block.as_ref()?;
                sized_flow(ex, 470, 330, |flow| {
                    crate::ui::window::table_cell_dialog::view_block(state, flow)
                })
            }
            super::super::ModalKind::MTextDialog => {
                use crate::ui::window::mtext_dialogs::{self as w, MTextDialog as D};
                use crate::ui::window::mtext_tool_dialogs as t;
                match self.mtext_ui.mtext_dialog.as_ref()? {
                    D::Paragraph(d) => sized_flow(ex, 640, 560, |flow| w::view_paragraph(d, flow)),
                    D::Columns(d) => sized_flow(ex, 520, 330, |flow| w::view_columns(d, flow)),
                    D::Mask(d) => sized_flow(ex, 440, 300, |flow| w::view_mask(d, flow)),
                    D::Find(d) => sized_flow(ex, 560, 440, |flow| w::view_find(d, flow)),
                    D::Charset(d) => sized_flow(ex, 340, 420, |_| t::view_charset(d)),
                    D::StyleChange(d) => sized_flow(ex, 470, 220, |_| t::view_style_change(d)),
                    D::Dictionaries(d) => sized_flow(ex, 450, if d.manage { 660 } else { 480 }, |_| {
                        t::view_dictionaries(d)
                    }),
                    D::SpellSettings(d) => sized_flow(ex, 410, 320, |_| t::view_spell_settings(d)),
                    D::Highlight(d) => sized_flow(ex, 370, 260, |_| t::view_highlight(d)),
                    D::Stack(d) => sized_flow(ex, 530, 400, |_| t::view_stack(d)),
                    D::AutoStack(d) => sized_flow(ex, 450, 330, |_| t::view_autostack(d)),
                    D::ListsToggle(d) => sized_flow(ex, 470, 220, |_| t::view_lists_toggle(d)),
                }
            }
            super::super::ModalKind::CreateSurface => {
                let state = self.dialogs.surface_dialogs.create.as_ref()?;
                sized_flow(ex, 560, 640, |flow| crate::ui::window::surface_dialogs::view_create(state, flow))
            }
            super::super::ModalKind::GradingGroupSelect => {
                let state = self.dialogs.surface_dialogs.grading.as_ref()?;
                sized_flow(ex, 420, 360, |flow| crate::ui::window::surface_dialogs::view_grading(state, flow))
            }
            super::super::ModalKind::CorridorSurfaces => {
                let state = self.dialogs.surface_dialogs.corridor.as_ref()?;
                sized_flow(ex, 520, 380, |flow| crate::ui::window::surface_dialogs::view_corridor(state, flow))
            }
            super::super::ModalKind::ParcelCreate => {
                let state = self.dialogs.parcel_dialogs.create.as_ref()?;
                // The style windows over Create Parcels list their pages on
                // the left: they open wider.
                let (w, h) = if state.site_props.is_some() || state.layer_pick.is_some() {
                    (460, 560)
                } else if state.style_detail.is_some() {
                    (820, 560)
                } else if state.marker_edit.is_some() || state.style_edit.is_some() {
                    // Name Template shows in the parcel style's window.
                    (900, 640)
                } else {
                    (460, 560)
                };
                sized_flow(ex, w, h, |flow| crate::ui::window::parcel_dialogs::view_create(state, flow))
            }
            super::super::ModalKind::FeatureLineCreate => {
                let state = self.dialogs.feature_line_dialogs.create.as_ref()?;
                use crate::ui::window::feature_line_dialogs::FeatureLineForm as F;
                let main = state.site_props.is_none() && state.template_edit.is_none() && !state.layer_pick && state.assign_window.is_none() && state.weed_window.is_none();
                let (w, h) = match state.form {
                    _ if state.site_props.is_some() => (460, 560),
                    // Two columns of cards; the open profile list adds its rows.
                    F::Alignment if main => (760, if state.profile_open { 470 + 34 * state.profiles.len().min(8) as u16 } else { 470 }),
                    F::Draw if main => (480, 360),
                    F::Alignment => (460, 680),
                    _ => (460, 600),
                };
                sized_flow(ex, w, h, |flow| crate::ui::window::feature_line_dialogs::view_create(state, flow))
            }
            super::super::ModalKind::FeatureLineList => {
                let state = self.dialogs.feature_line_dialogs.list.as_ref()?;
                sized_flow(ex, 440, 420, |flow| crate::ui::window::feature_line_dialogs::view_pick_list(state, flow))
            }
            super::super::ModalKind::FeatureLineCorridor => {
                let state = self.dialogs.feature_line_dialogs.corridor.as_ref()?;
                sized_flow(ex, 760, 480, |flow| crate::ui::window::feature_line_dialogs::view_corridor(state, flow))
            }
            super::super::ModalKind::ParcelRow => {
                let state = self.dialogs.parcel_dialogs.row.as_ref()?;
                sized_flow(ex, 480, 400, |flow| crate::ui::window::parcel_dialogs::view_row(state, flow))
            }
            super::super::ModalKind::ParcelMisc => {
                let d = &self.dialogs.parcel_dialogs;
                if let Some((_, state, layers)) = d.site_edit.as_ref() {
                    sized_flow(ex, 460, 520, |flow| crate::ui::window::parcel_dialogs::view_site_edit(state, layers, flow))
                } else if let Some(state) = d.table.as_ref() {
                    sized_flow(ex, 440, 700, |flow| crate::ui::window::parcel_dialogs::view_parcel_table(state, flow))
                } else {
                    let state = d.renumber.as_ref()?;
                    sized_flow(ex, 420, if state.site_only { 260 } else { 380 }, |flow| crate::ui::window::parcel_dialogs::view_renumber(state, flow))
                }
            }
            super::super::ModalKind::Grading => {
                let state = self.dialogs.grading_dialogs.windows.last()?;
                let (w, h) = state.size();
                sized_flow(ex, w, h, |flow| crate::ui::window::grading_dialogs::view_window(state, flow))
            }
            super::super::ModalKind::CropSurface => {
                let state = self.dialogs.surface_dialogs.crop.as_ref()?;
                sized_flow(ex, 560, 560, |flow| crate::ui::window::surface_dialogs::view_crop(state, flow))
            }
            super::super::ModalKind::CorridorPoints => {
                let state = self.point_ui.point_tools.corridor.as_ref()?;
                sized_flow(ex, 660, 620, |flow| crate::ui::window::point_tools::view_corridor(state, flow))
            }
            super::super::ModalKind::PointBlocks => {
                let state = self.point_ui.point_tools.blocks.as_ref()?;
                sized_flow(ex, 520, 560, |flow| crate::ui::window::point_tools::view_blocks(state, flow))
            }
            super::super::ModalKind::BlockDuplicate => {
                let number = self.point_ui.point_tools.block_job.as_ref()?.pending.as_ref()?.0.number;
                sized_flow(ex, 420, 260, |flow| crate::ui::window::point_tools::view_block_duplicate(number, flow))
            }
            super::super::ModalKind::DuplicatePoint => {
                let state = self.point_ui.point_tools.duplicate.as_ref()?;
                sized_flow(ex, 400, 380, |flow| crate::ui::window::point_tools::view_duplicate(state, flow))
            }
            super::super::ModalKind::PointSettings => {
                let state = self.point_ui.point_tools.settings.as_ref()?;
                sized_flow(ex, 600, 660, |flow| crate::ui::window::point_settings::view(state, flow))
            }
            super::super::ModalKind::PointGroup => {
                let state = self.point_ui.point_tools.point_group.as_ref()?;
                sized_flow(ex, 780, 560, |flow| crate::ui::window::point_group::view(state, flow))
            }
            super::super::ModalKind::TraverseSettings => {
                let state = self.palettes.traverse_settings.as_ref()?;
                sized_flow(ex, 620, 420, |flow| crate::ui::traverse_editor::view_settings(state, flow))
            }
            super::super::ModalKind::TraverseUnsaved => {
                let pending = self.palettes.traverse.pending?;
                sized_flow(ex, 780, 240, |flow| crate::ui::traverse_editor::view_unsaved(pending, flow))
            }
            super::super::ModalKind::TraverseNotice => {
                let (_, message, icon) = self.palettes.traverse_notice.as_ref()?;
                sized_flow(ex, 460, 170, |flow| crate::ui::traverse_editor::view_notice(message, *icon, flow))
            }
            super::super::ModalKind::TraverseAdjust => {
                let state = self.palettes.traverse_adjust.as_ref()?;
                sized_flow(ex, 1080, 720, |flow| crate::ui::window::traverse_adjust::view(state, flow))
            }
            super::super::ModalKind::TraverseAdjustSettings => {
                let state = self.palettes.traverse_adjust_settings.as_ref()?;
                sized_flow(ex, 560, 520, |flow| crate::ui::window::traverse_adjust::view_settings(state, flow))
            }
            super::super::ModalKind::SurfaceDetail => {
                let state = self.surface_detail.as_ref()?;
                sized_flow(ex, 460, 300, |flow| crate::ui::window::surface_detail::view(state, flow))
            }
            super::super::ModalKind::SurfaceList => {
                let state = self.surface_list.as_ref()?;
                let height = 224 + 32 * state.names.len().min(8) as u16;
                sized_flow(ex, 380, height, |flow| crate::ui::window::surface_list::view(state, flow))
            }
            super::super::ModalKind::AnnotationScalePrompt => {
                let state = self.anno_scale.anno_scale_prompt.as_ref()?;
                sized_flow(ex, 440, 250, |flow| {
                    crate::ui::window::anno_scale_prompt::view(state, flow)
                })
            }
            super::super::ModalKind::TableCellWarning => {
                let (_, cells) = self.table_edit_ui.table_cell_warning.as_ref()?;
                sized_flow(ex, 460, 230, |flow| {
                    crate::ui::window::table_cell_dialog::view_warning(cells, flow)
                })
            }
            super::super::ModalKind::TableCellEntry => {
                let entry = self.table_edit_ui.table_cell_entry.as_ref()?;
                sized_flow(ex, 460, 300, |flow| {
                    crate::ui::window::table_cell_dialog::view_entry(
                        entry.cell_name(),
                        &entry.text,
                        flow,
                    )
                })
            }
            super::super::ModalKind::TableCellFormat => {
                let state = self.table_edit_ui.table_cell_format.as_ref()?;
                let badges = crate::app::commands::table_cells::format_badges(
                    &self.tabs[self.active_tab].scene.session.document,
                    state,
                );
                sized_flow(ex, 720, 470, |flow| {
                    crate::ui::window::table_cell_dialog::view_format(state, badges.clone(), flow)
                })
            }
            super::super::ModalKind::RefEdit => {
                let state = self.dialogs.refedit_dialog.as_ref()?;
                sized_flow(ex, 560, 470, |flow| {
                    crate::ui::window::refedit_dialog::view(state, flow)
                })
            }
            super::super::ModalKind::UnderlayLayers => {
                let state = self.dialogs.underlay_layers.as_ref()?;
                sized_flow(ex, 460, 520, |flow| {
                    crate::ui::window::pdf_dialogs::view_layers(state, flow)
                })
            }
            super::super::ModalKind::PdfImportSettings => {
                let settings = self.pdf_dialogs.pdf_import_settings.as_ref()?;
                sized_flow(ex, 640, 380, |flow| {
                    crate::ui::window::pdf_dialogs::view_import_settings(settings, flow)
                })
            }
            super::super::ModalKind::Spell => {
                let state = self.spell.as_ref()?;
                sized_flow(ex, 600, 620, |flow| {
                    crate::ui::window::spell_dialog::view(state, flow)
                })
            }
            super::super::ModalKind::Txt2MtxtSettings => {
                let settings = self.dialogs.txt2mtxt_dialog.as_ref()?;
                sized_flow(ex, 600, 470, |flow| {
                    crate::ui::window::pdf_dialogs::view_txt2mtxt_settings(settings, flow)
                })
            }
            super::super::ModalKind::MatchPropSettings => {
                let state = self.dialogs.matchprop_dialog.as_ref()?;
                sized_flow(ex, 560, 520, |flow| {
                    crate::ui::window::pdf_dialogs::view_matchprop_settings(state, flow)
                })
            }
            super::super::ModalKind::PdfImportFile => {
                let state = self.pdf_dialogs.pdf_import_file.as_ref()?;
                sized_flow(ex, 960, 560, |flow| {
                    crate::ui::window::pdf_dialogs::view_import_file(state, flow)
                })
            }
            #[cfg(not(target_arch = "wasm32"))]
            super::super::ModalKind::DocxDrop => {
                use crate::ui::messages::FileImportMsg;
                let state = self.dialogs.import_dialogs.docx_drop.as_ref()?;
                let name = state.path.file_name()?.to_string_lossy().into_owned();
                let can_import = crate::io::office::soffice().is_some();
                sized_flow(ex, 540, 250, |flow| {
                    let mut content = column![
                        text(name.clone()).size(17),
                        text(crate::tr!("docx-drop", "embed-detail")).size(14),
                        text(crate::tr!("docx-drop", "import-detail")).size(14),
                    ]
                    .spacing(12);
                    if !can_import {
                        content = content.push(text(crate::tr!("docx-drop", "needs-office")).size(14));
                    }
                    let actions = row![
                        dialog_button(t!("Cancel"), Message::CloseModal, button::secondary),
                        button(text(crate::tr!("docx-drop", "import")).size(14))
                            .style(button::secondary)
                            .padding([7, 12])
                            .on_press_maybe(can_import.then_some(Message::FileImport(FileImportMsg::DocxDropImport))),
                        dialog_button(
                            crate::tr!("docx-drop", "embed"),
                            Message::FileImport(FileImportMsg::DocxDropEmbed),
                            button::primary,
                        ),
                    ]
                    .spacing(8);
                    container(content.push(actions))
                        .padding(20)
                        .width(flow.width)
                        .height(flow.height)
                        .into()
                })
            }
            #[cfg(not(target_arch = "wasm32"))]
            super::super::ModalKind::SpreadsheetDrop => {
                use crate::ui::messages::FileImportMsg;
                let state = self.dialogs.import_dialogs.spreadsheet_drop.as_ref()?;
                let name = state.path.file_name()?.to_string_lossy().into_owned();
                sized_flow(ex, 540, 230, |flow| {
                    let content = column![
                        text(name.clone()).size(17),
                        text(crate::tr!("spreadsheet-drop", "table-detail")).size(14),
                        text(crate::tr!("spreadsheet-drop", "embed-detail")).size(14),
                    ]
                    .spacing(12);
                    let actions = row![
                        dialog_button(t!("Cancel"), Message::CloseModal, button::secondary),
                        dialog_button(
                            crate::tr!("spreadsheet-drop", "embed"),
                            Message::FileImport(FileImportMsg::SpreadsheetDropEmbed),
                            button::secondary,
                        ),
                        dialog_button(
                            crate::tr!("spreadsheet-drop", "table"),
                            Message::FileImport(FileImportMsg::SpreadsheetDropTable),
                            button::primary,
                        ),
                    ]
                    .spacing(8);
                    container(content.push(actions))
                        .padding(20)
                        .width(flow.width)
                        .height(flow.height)
                        .into()
                })
            }
            super::super::ModalKind::ImportFile => {
                let state = self.dialogs.import_dialogs.file.as_ref()?;
                let recent = &self.dialogs.import_dialogs.recent;
                sized_flow(ex, 960, 620, |flow| {
                    crate::ui::window::import_dialogs::view_import_file(state, recent, flow)
                })
            }
            super::super::ModalKind::TdsImport => {
                let state = self.dialogs.import_dialogs.tds.as_ref()?;
                sized_flow(ex, 860, 560, |flow| {
                    crate::ui::window::import_dialogs::view_tds_import(state, flow)
                })
            }
            super::super::ModalKind::TdsMaterial => {
                let state = self.dialogs.import_dialogs.tds_material.as_ref()?;
                sized_flow(ex, 460, 420, |flow| {
                    crate::ui::window::import_dialogs::view_tds_material(state, flow)
                })
            }
            super::super::ModalKind::ExtractionOutdated => {
                let prompt = self.extraction.extraction_outdated.as_ref()?;
                let first = prompt.tables.first()?;
                let position = prompt.count - prompt.tables.len() + 1;
                sized_flow(ex, 480, 250, |flow| {
                    crate::ui::window::extraction_outdated::view(
                        &first.settings,
                        position,
                        prompt.count,
                        flow,
                    )
                })
            }
            super::super::ModalKind::HatchBoundaryWarning => {
                let state = self.hatch_ui.hatch_boundary_warning.as_ref()?;
                let height = if state.details { 300 } else { 230 };
                sized_flow(ex, 480, height, |flow| {
                    crate::ui::window::hatch_dialogs::view_warning(state, flow)
                })
            }
            super::super::ModalKind::TdsMissingMap => {
                let map = self.dialogs.import_dialogs.tds_maps.first()?;
                sized_flow(ex, 460, 240, |flow| {
                    crate::ui::window::import_dialogs::view_tds_map(map, flow)
                })
            }
            super::super::ModalKind::IfcPlan => {
                let state = self.dialogs.import_dialogs.ifc_plan.as_ref()?;
                sized_flow(
                    ex,
                    1140,
                    674,
                    |flow| crate::ui::window::ifc_plan::view(state, flow),
                )
            }
            super::super::ModalKind::DgnImport => {
                let state = self.dialogs.import_dialogs.dgn.as_ref()?;
                sized_flow(ex, 900, 680, |flow| {
                    crate::ui::window::import_dialogs::view_dgn_import(state, flow)
                })
            }
            super::super::ModalKind::XrefAttach => {
                let state = self.xref_ui.xref_attach.as_ref()?;
                let height = if state.details { 520 } else { 450 };
                sized_flow(ex, 740, height, |flow| {
                    crate::ui::window::xref_attach::view_window(state, flow)
                })
            }
            super::super::ModalKind::WriteBlock => {
                let state = self.dialogs.wblock.as_ref()?;
                sized_flow(ex, 440, 395, |flow| {
                    crate::ui::window::wblock::view_window(state, flow)
                })
            }
            super::super::ModalKind::AttDef => {
                let state = self.attribute_dialogs.attdef_dialog.as_ref()?;
                sized_flow(ex, 720, 520, |flow| {
                    crate::ui::window::attdef_dialog::view(state, flow)
                })
            }
            super::super::ModalKind::InsertAttributes => {
                let state = self.attribute_dialogs.insert_attr_dialog.as_ref()?;
                sized_flow(ex, 500, 740, |flow| {
                    crate::ui::window::insert_attr_dialog::view(state, flow)
                })
            }
            super::super::ModalKind::SheetSet => {
                let (w, h) = match self.sheet_sets.sheet_set.dialog.as_ref()? {
                    crate::ui::window::sheet_set::SsDialog::Wizard(_) => (720, 560),
                    crate::ui::window::sheet_set::SsDialog::Properties(_) => (640, 700),
                    crate::ui::window::sheet_set::SsDialog::Form(f) => match f.kind {
                        crate::ui::window::sheet_set::FormKind::Rename => (560, 470),
                        crate::ui::window::sheet_set::FormKind::RenameView => (520, 200),
                        crate::ui::window::sheet_set::FormKind::ImportLayout => (620, 470),
                        _ => (560, 420),
                    },
                    crate::ui::window::sheet_set::SsDialog::Confirm(..) => (460, 190),
                    crate::ui::window::sheet_set::SsDialog::Template(_) => (480, 400),
                    crate::ui::window::sheet_set::SsDialog::Category(_) => (480, 440),
                    crate::ui::window::sheet_set::SsDialog::BlockList(_) => (540, 330),
                    crate::ui::window::sheet_set::SsDialog::SelectBlock(_) => (580, 390),
                };
                sized_flow(ex, w, h, |flow| {
                    crate::ui::window::sheet_set::dialog_view(&self.sheet_sets.sheet_set, flow)
                })
            }
            super::super::ModalKind::Field => {
                let state = self.field_dialogs.field_dialog.as_ref()?;
                // An operand picker also shows the formula it goes into.
                let h = if state.parent_formula.is_some() { 730 } else { 660 };
                sized_flow(ex, 760, h, |flow| {
                    crate::ui::window::field_dialog::view(state, flow)
                })
            }
            super::super::ModalKind::CountInvalidArea => sized_flow(ex, 520, 260, |flow| {
                crate::ui::window::count_palette::invalid_area_view(&self.palettes.count_palette, flow)
            }),
            super::super::ModalKind::AttMan => {
                let state = self.attribute_dialogs.attman.as_ref()?;
                sized_flow(ex, 880, 660, |flow| {
                    crate::ui::window::attman_dialog::view(state, flow)
                })
            }
            super::super::ModalKind::AttDefEdit => {
                let state = self.attribute_dialogs.attdef_edit.as_ref()?;
                sized_flow(ex, 460, 220, |flow| {
                    crate::ui::window::attdef_dialog::view_edit(state, flow)
                })
            }
            super::super::ModalKind::GeometricTolerance => {
                let state = self.dialogs.geometric_tolerance.as_ref()?;
                sized_flow(ex, 670, 530, |flow| {
                    crate::ui::window::geometric_tolerance::view_window(state, flow)
                })
            }
            super::super::ModalKind::LayerStateManager => {
                let states = self.tabs[self.active_tab].scene.session.document.layer_states();
                sized_flow(ex, 720, 420, |flow| {
                    crate::ui::window::layer_state_manager::view_window(
                        states.clone(),
                        self.layer_manager.layer_state.selected.as_deref(),
                        &self.layer_manager.layer_state.name_buf,
                        &self.layer_manager.layer_state.description_buf,
                        &self.layer_manager.layer_state.filter,
                        flow,
                    )
                })
            }
            super::super::ModalKind::LayerStateEditor => {
                let tab = &self.tabs[self.active_tab];
                if let Some(state) = self.layer_manager.layer_state.edit_draft.as_ref() {
                    let mut linetypes: Vec<String> = tab
                        .scene
                        .session.document
                        .line_types
                        .iter()
                        .map(|line_type| line_type.name.clone())
                        .collect();
                    for layer in &state.layers {
                        if !layer.line_type.is_empty()
                            && !linetypes
                                .iter()
                                .any(|name| name.eq_ignore_ascii_case(&layer.line_type))
                        {
                            linetypes.push(layer.line_type.clone());
                        }
                    }
                    linetypes.sort_by_key(|name| name.to_lowercase());
                    // Shared ownership: the build closure runs twice per frame
                    // (INTRINSIC + FILL) and each row keeps its own copy, so a
                    // borrow cannot work here — an Arc clone per row is a
                    // refcount bump instead of N string clones (#21, cf. #34).
                    let linetypes = std::sync::Arc::<[String]>::from(linetypes);
                    sized_flow(ex, 1180, 560, {
                        let linetypes = std::sync::Arc::clone(&linetypes);
                        move |flow| {
                            crate::ui::window::layer_state_manager::view_editor(
                                state,
                                &self.layer_manager.layer_state.edit_filter,
                                self.layer_manager.layer_state.edit_color_open,
                                std::sync::Arc::clone(&linetypes),
                                flow,
                            )
                        }
                    })
                } else {
                    automatic_flow(ex, |flow| {
                        container(text(t!("The selected layer state is no longer available.")))
                            .padding(16)
                            .width(flow.width)
                            .height(flow.height)
                            .into()
                    })
                }
            }
            super::super::ModalKind::Plot => self.plot_modal_content(ex),
            super::super::ModalKind::PlotPreview => {
                let page = self.plot_ui.plot_preview.as_ref()?;
                sized_flow(ex, 900, 680, |flow| {
                    crate::ui::window::plot::view_preview(page, self.plot_ui.plot_preview_fit, flow)
                })
            }
            super::super::ModalKind::PrintAll => sized_flow(ex, 840, 480, |flow| {
                crate::ui::window::print_all::view_window(
                    &self.print_all,
                    self.plot_ui.plot_dialog.printer.as_deref(),
                    flow,
                )
            }),
            super::super::ModalKind::MultiPlot => sized_flow(ex, 680, 560, |flow| {
                crate::ui::window::multiplot::view_window(&self.multiplot, flow)
            }),
            super::super::ModalKind::LayoutManager => {
                let i = self.active_tab;
                let layouts = self.tabs[i].scene.layout_names();
                let current = self.tabs[i].scene.session.current_layout.clone();
                sized_flow(ex, 640, 320, |flow| {
                    crate::ui::window::layout_manager::view_window(
                        layouts.clone(),
                        &self.layout_ui.layout_manager_selected,
                        &self.layout_ui.layout_manager_rename_buf,
                        current.clone(),
                        flow,
                    )
                })
            }
            super::super::ModalKind::ScaleManager => {
                let i = self.active_tab;
                let tab = &self.tabs[i];
                let scales: Vec<(String, String)> = tab
                    .scene
                    .scale_names_in_list_order()
                    .into_iter()
                    .map(|name| {
                        let ratio = tab
                            .scene
                            .session.scale_paper_drawing(&name)
                            .map(|(p, d)| {
                                // Six decimals at most, trailing zeros dropped.
                                let short = |v: f64| {
                                    let text = format!("{v:.6}");
                                    text.trim_end_matches('0').trim_end_matches('.').to_string()
                                };
                                format!("{}:{}", short(p), short(d))
                            })
                            .unwrap_or_default();
                        (name, ratio)
                    })
                    .collect();
                let current = tab.scene.session.document.header.current_annotation_scale.clone();
                let selected = &self.scale_list.scale_manager_selected;
                let at = scales
                    .iter()
                    .position(|(name, _)| name.eq_ignore_ascii_case(selected));
                let header = &tab.scene.session.document.header;
                let paper_unit: i16 = if matches!(header.insertion_units, 1..=3 | 8..=10 | 21..=24)
                {
                    1
                } else {
                    4
                };
                let units_of = |paper: f64, drawing: f64| {
                    crate::ui::style::scale_manager::units_line(
                        paper,
                        drawing,
                        paper_unit,
                        header.insertion_units,
                    )
                };
                // The picked rows still in the list.
                let picked: Vec<String> = self
                    .scale_list.scale_manager_multi
                    .iter()
                    .filter(|name| scales.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)))
                    .cloned()
                    .collect();
                let single = picked.len() == 1 && at.is_some();
                let units = if picked.len() > 1 {
                    crate::t!("Varies: multiple scales selected.").into_owned()
                } else {
                    tab.scene
                        .session.scale_paper_drawing(selected)
                        .map(|(paper, drawing)| units_of(paper, drawing))
                        .unwrap_or_default()
                };
                let list = crate::ui::style::scale_manager::ListState {
                    can_up: single && at.is_some_and(|at| at > 0),
                    can_down: single && at.is_some_and(|at| at + 1 < scales.len()),
                    can_edit: single,
                    can_delete: picked.iter().any(|name| !self.anno_scale_referenced(i, name)),
                    units,
                    reset_asking: self.scale_list.scale_reset_asking,
                    delete_asking: self.scale_list.scale_delete_asking,
                };
                let preview = {
                    let paper = self.scale_list.scale_manager_paper_buf.trim().parse::<f64>().ok();
                    let drawing = self.scale_list.scale_manager_drawing_buf.trim().parse::<f64>().ok();
                    match (paper, drawing) {
                        (Some(p), Some(d)) if p > 0.0 && d > 0.0 => units_of(p, d),
                        _ => crate::t!("Paper and drawing units must be positive numbers.")
                            .into_owned(),
                    }
                };
                let edit = self.scale_list.scale_rename.as_ref().map(|old| {
                    crate::ui::style::scale_manager::EditCard {
                        adding: self.scale_list.scale_edit_adding,
                        name: &self.scale_list.scale_rename_buf,
                        paper: &self.scale_list.scale_manager_paper_buf,
                        drawing: &self.scale_list.scale_manager_drawing_buf,
                        preview: preview.clone(),
                        units_locked: !self.scale_list.scale_edit_adding && self.scale_units_locked(i, old),
                        paper_unit,
                        drawing_unit: header.insertion_units,
                        error: self.scale_list.scale_edit_error.as_deref(),
                    }
                });
                sized_flow(ex, 660, 400, |flow| {
                    crate::ui::style::scale_manager::view_window(
                        list.clone(),
                        &scales,
                        &picked,
                        &current,
                        edit.clone(),
                        flow,
                    )
                })
            }
            super::super::ModalKind::AnnoObjectScale => {
                let tab = &self.tabs[self.active_tab];
                let objects = self.anno_scale.anno_object_scale.staged.len();
                let label = self
                    .anno_scale.anno_object_scale_target
                    .and_then(|h| tab.scene.session.document.get_entity(h))
                    .map(|e| match e {
                        document::EntityType::Text(_) => "TEXT",
                        document::EntityType::MText(_) => "MTEXT",
                        document::EntityType::Insert(_) => "BLOCK",
                        document::EntityType::MultiLeader(_) => "MULTILEADER",
                        _ => "OBJECT",
                    })
                    .map(|label| if objects > 1 { "MULTIPLE" } else { label })
                    .unwrap_or("—");
                let scales: Vec<(String, f64, f64)> = tab
                    .scene
                    .scale_names_in_list_order()
                    .into_iter()
                    .filter_map(|name| {
                        let (paper, drawing) = tab.scene.session.scale_paper_drawing(&name)?;
                        Some((name, paper, drawing))
                    })
                    .collect();
                sized_flow(ex, 420, 420, |flow| {
                    crate::ui::style::anno_object_scale::view_window(
                        &self.anno_scale.anno_object_scale,
                        label,
                        &scales,
                        flow,
                    )
                })
            }
            super::super::ModalKind::InsertTable => sized_flow(ex, 860, 560, |flow| {
                crate::ui::window::annotation_data::table_insert_view(&self.table_edit_ui.table_insert, flow)
            }),
            super::super::ModalKind::DataLinkManager => sized_flow(ex, 760, 560, |flow| {
                crate::ui::window::annotation_data::data_link_view(&self.data_links.data_link_manager, flow)
            }),
            super::super::ModalKind::DataExtractionUnsaved => sized_flow(ex, 440, 200, |flow| {
                crate::ui::window::annotation_data::data_extraction_unsaved_view(flow)
            }),
            super::super::ModalKind::DataExtraction => sized_flow(ex, 780, 570, |flow| {
                crate::ui::window::annotation_data::data_extraction_view(
                    &self.data_links.data_extraction,
                    flow,
                )
            }),
            super::super::ModalKind::Plotstyle => sized_flow(ex, 780, 540, |flow| {
                crate::ui::style::plotstyle::view_window(
                    &self.tabs[self.active_tab].scene.session.document,
                    self.plot_style_panel.active_plot_style.as_ref(),
                    self.plot_style_panel.plotstyle_panel_aci,
                    self.plot_style_panel.plotstyle_panel_named.as_deref(),
                    &self.plot_style_panel.ps_new_style_buf,
                    &self.plot_style_panel.ps_color_buf,
                    &self.plot_style_panel.ps_lineweight_buf,
                    &self.plot_style_panel.ps_screening_buf,
                    flow,
                )
            }),
            super::super::ModalKind::TextStyle => {
                let tab = &self.tabs[self.active_tab];
                let doc = &tab.scene.session.document;
                let styles: Vec<String> = self.style_names(super::super::StyleKind::Text);
                let draft = &self.text_style_manager.textstyle_draft;
                let edited = draft.resolved();
                let textstyle_modified = self.textstyle_modified();
                let read_only = self.selected_textstyle_is_read_only();
                let pending = self.textstyle_pending_changes();
                let apply_summary = crate::ui::style::textstyle::ApplySummary {
                    properties: pending.iter().map(|c| c.properties.len()).sum(),
                    styles: pending
                        .iter()
                        .map(|change| {
                            (
                                change.name.clone(),
                                crate::app::text_style_users::summary_lines(change),
                            )
                        })
                        .collect(),
                };
                let ttf_flags = draft.style.true_type_font_flags;
                let (listed, rows) = self.textstyle_list();
                let preview = self.textstyle_preview(&edited);
                let usage =
                    crate::app::text_style_users::usage_of(self.selected_textstyle_users());
                let compare_opts: Vec<String> = styles
                    .iter()
                    .filter(|name| !name.eq_ignore_ascii_case(&self.text_style_manager.textstyle_selected))
                    .cloned()
                    .collect();
                let compare_name = compare_opts
                    .iter()
                    .find(|name| name.eq_ignore_ascii_case(&self.text_style_manager.textstyle_compare))
                    .cloned()
                    .or_else(|| compare_opts.first().cloned())
                    .unwrap_or_default();
                let mut comparison_sections = Vec::new();
                if let Some(b) = doc.text_styles.get(&compare_name) {
                    let a = &edited;
                    if (
                        &a.font_file,
                        &a.big_font_file,
                        &a.true_type_font,
                        a.is_shape_file,
                    ) != (
                        &b.font_file,
                        &b.big_font_file,
                        &b.true_type_font,
                        b.is_shape_file,
                    ) {
                        comparison_sections.push(crate::i18n::translate("Fonts").into_owned());
                    }
                    if (a.height, a.width_factor, a.oblique_angle, a.last_height)
                        != (b.height, b.width_factor, b.oblique_angle, b.last_height)
                    {
                        comparison_sections.push(crate::i18n::translate("Size").into_owned());
                    }
                    if (a.flags, a.is_vertical, a.annotative)
                        != (b.flags, b.is_vertical, b.annotative)
                    {
                        comparison_sections.push(crate::i18n::translate("Effects").into_owned());
                    }
                }
                sized_flow(ex, 960, 680, |flow| {
                    crate::ui::style::textstyle::view_window(
                        crate::ui::style::textstyle::TextStyleView {
                            styles: listed.clone(),
                            rows: rows.clone(),
                            in_use_only: self.text_style_manager.textstyle_in_use_only,
                            selected: &self.text_style_manager.textstyle_selected,
                            current: &tab.scene.session.document.header.current_text_style_name,
                            compare_name: compare_name.clone(),
                            compare_opts: compare_opts.clone(),
                            comparison_sections: comparison_sections.clone(),
                            read_only,
                            usage: usage.clone(),
                            usage_open: self.text_style_manager.textstyle_usage_open,
                            font_buf: &draft.style.font_file,
                            width_buf: &draft.width.text,
                            oblique_buf: &draft.oblique.text,
                            height_buf: &draft.height.text,
                            bigfont_buf: &draft.style.big_font_file,
                            ttf_buf: &draft.style.true_type_font,
                            width_error: draft.width.error(),
                            oblique_error: draft.oblique.error(),
                            height_error: draft.height.error(),
                            width_was: draft.width.was(),
                            oblique_was: draft.oblique.was(),
                            height_was: draft.height.was(),
                            invalid_fields: draft.invalid_fields(),
                            use_big_font: draft.big_font_on,
                            font_picker: &self.text_style_manager.textstyle_font_picker,
                            bigfont_picker: &self.text_style_manager.textstyle_bigfont_picker,
                            turned_off: draft.turned_off.clone(),
                            apply_summary: apply_summary.clone(),
                            preview: preview.clone(),
                            sample: &self.text_style_manager.textstyle_sample,
                            bold: ttf_flags & crate::entities::text_support::TTF_FLAG_BOLD != 0,
                            italic: ttf_flags & crate::entities::text_support::TTF_FLAG_ITALIC != 0,
                            backward: draft.style.flags.backward,
                            upside_down: draft.style.flags.upside_down,
                            vertical: draft.style.is_vertical,
                            annotative: draft.style.annotative,
                            orientation: draft.orientation,
                            modified: textstyle_modified,
                            rename_active: self.style_manager.style_rename.as_deref(),
                            rename_buf: &self.style_manager.style_rename_buf,
                            card: self.text_style_manager.textstyle_card.as_ref(),
                            context: self.text_style_manager.textstyle_context.as_deref(),
                        },
                        flow,
                    )
                })
            }
            super::super::ModalKind::LinetypeManager => {
                let (styles, rows) = self.linetype_list();
                let current = {
                    let name = &self.tabs[self.active_tab]
                        .scene
                        .session.document
                        .header
                        .current_linetype_name;
                    if name.is_empty() {
                        "ByLayer".to_string()
                    } else {
                        name.clone()
                    }
                };
                let locked = self.linetype_is_locked(&self.linetype_manager.linetype_selected);
                let complex = self.linetype_is_complex();
                let preview = self.linetype_preview();
                let in_use =
                    self.style_in_use(crate::app::StyleKind::Linetype, &self.linetype_manager.linetype_selected);
                let apply_blocked = self.linetype_draft_error();
                sized_flow(ex, 960, 680, |flow| {
                    crate::ui::style::linetype::view_window(
                        crate::ui::style::linetype::LinetypeView {
                            styles: styles.clone(),
                            rows: rows.clone(),
                            selected: &self.linetype_manager.linetype_selected,
                            current: current.clone(),
                            tab: self.linetype_manager.linetype_tab,
                            in_use_only: self.linetype_manager.linetype_in_use_only,
                            draft: &self.linetype_manager.linetype_draft,
                            editable: !locked && !complex,
                            complex,
                            locked,
                            in_use,
                            preview: preview.clone(),
                            apply_blocked: apply_blocked.clone(),
                            rename_active: self.style_manager.style_rename.as_deref(),
                            rename_buf: &self.style_manager.style_rename_buf,
                            library_status: &self.linetype_manager.linetype_library_status,
                        },
                        flow,
                    )
                })
            }
            super::super::ModalKind::MlStyle => {
                use document::objects::ObjectType;
                let tab = &self.tabs[self.active_tab];
                let styles = self.mline_style_list();
                let selected_style = tab.scene.session.document.objects.values().find_map(|o| match o {
                    ObjectType::MLineStyle(s) if s.name == self.style_dialogs.mlstyle_selected => Some(s),
                    _ => None,
                });
                let compare_opts: Vec<String> = styles
                    .iter()
                    .filter(|name| !name.eq_ignore_ascii_case(&self.style_dialogs.mlstyle_selected))
                    .cloned()
                    .collect();
                let compare_name = compare_opts
                    .iter()
                    .find(|name| name.eq_ignore_ascii_case(&self.style_dialogs.mlstyle_compare))
                    .cloned()
                    .or_else(|| compare_opts.first().cloned())
                    .unwrap_or_default();
                let compare_style =
                    tab.scene
                        .session.document
                        .objects
                        .values()
                        .find_map(|object| match object {
                            ObjectType::MLineStyle(style) if style.name == compare_name => {
                                Some(style)
                            }
                            _ => None,
                        });
                let mut comparison_sections = Vec::new();
                if let (Some(a), Some(b)) = (selected_style, compare_style) {
                    if (
                        &a.description,
                        a.flags,
                        a.fill_color,
                        a.start_angle,
                        a.end_angle,
                    ) != (
                        &b.description,
                        b.flags,
                        b.fill_color,
                        b.start_angle,
                        b.end_angle,
                    ) {
                        comparison_sections
                            .push(crate::i18n::translate("Caps and Fill").into_owned());
                    }
                    if a.elements != b.elements {
                        comparison_sections.push(crate::i18n::translate("Elements").into_owned());
                    }
                }
                let in_use =
                    self.style_in_use(crate::app::StyleKind::MLine, &self.style_dialogs.mlstyle_selected);
                sized_flow(ex, 960, 680, |flow| {
                    crate::ui::style::mlstyle::view_window(
                        crate::ui::style::mlstyle::MlStyleView {
                            styles: styles.clone(),
                            selected: &self.style_dialogs.mlstyle_selected,
                            style: selected_style,
                            current: tab.scene.session.document.header.multiline_style.clone(),
                            tab: self.style_dialogs.mlstyle_tab,
                            compare_name: compare_name.clone(),
                            compare_opts: compare_opts.clone(),
                            comparison_sections: comparison_sections.clone(),
                            in_use,
                            description: &self.mline_style_dialog.mln_description,
                            start_angle: &self.mline_style_dialog.mln_start_angle,
                            end_angle: &self.mline_style_dialog.mln_end_angle,
                            fill_color: &self.mline_style_dialog.mln_fill_color,
                            elements: &self.mline_style_dialog.mln_elements,
                            rename_active: self.style_manager.style_rename.as_deref(),
                            rename_buf: &self.style_manager.style_rename_buf,
                        },
                        flow,
                    )
                })
            }
            super::super::ModalKind::TableStyle => {
                use document::objects::ObjectType;
                let tab = &self.tabs[self.active_tab];
                let styles = self.table_style_list();
                let selected_style = tab.scene.session.document.objects.values().find_map(|o| match o {
                    ObjectType::TableStyle(s) if s.name == self.table_style_manager.tablestyle_selected => Some(s),
                    _ => None,
                });
                let compare_opts: Vec<String> = styles
                    .iter()
                    .filter(|name| !name.eq_ignore_ascii_case(&self.table_style_manager.tablestyle_selected))
                    .cloned()
                    .collect();
                let compare_name = compare_opts
                    .iter()
                    .find(|name| name.eq_ignore_ascii_case(&self.table_style_manager.tablestyle_compare))
                    .cloned()
                    .or_else(|| compare_opts.first().cloned())
                    .unwrap_or_default();
                let compare_style =
                    tab.scene
                        .session.document
                        .objects
                        .values()
                        .find_map(|object| match object {
                            ObjectType::TableStyle(style) if style.name == compare_name => {
                                Some(style)
                            }
                            _ => None,
                        });
                let mut comparison_sections = Vec::new();
                if let (Some(a), Some(b)) = (selected_style, compare_style) {
                    if (
                        &a.description,
                        a.flow_direction,
                        a.horizontal_margin,
                        a.vertical_margin,
                        a.title_suppressed,
                        a.header_suppressed,
                        a.annotative,
                    ) != (
                        &b.description,
                        b.flow_direction,
                        b.horizontal_margin,
                        b.vertical_margin,
                        b.title_suppressed,
                        b.header_suppressed,
                        b.annotative,
                    ) {
                        comparison_sections.push(crate::i18n::translate("General").into_owned());
                    }
                    if a.modern_overrides != b.modern_overrides
                        || a.data_row_style != b.data_row_style
                        || a.header_row_style != b.header_row_style
                        || a.title_row_style != b.title_row_style
                    {
                        comparison_sections
                            .push(crate::i18n::translate("Cell styles").into_owned());
                    }
                    if a.template().is_some() != b.template().is_some() {
                        comparison_sections
                            .push(crate::i18n::translate("Starting table").into_owned());
                    }
                }
                let in_use =
                    self.style_in_use(crate::app::StyleKind::Table, &self.table_style_manager.tablestyle_selected);
                // The edited cell style's data format with a sample.
                let format_sample = selected_style
                    .and_then(|style| style.cell_style(&self.table_style_dialog.ts_cell))
                    .map(|cell| {
                        let format = &cell.cell_style.content_format;
                        let state =
                            crate::app::update::table_style_cells::cell_format_state(format);
                        format!(
                            "{} · {}",
                            crate::i18n::translate(crate::ui::window::table_cell_dialog::FORMAT_KINDS
                                [state.kind.min(8)]),
                            // General and Text have no format of their own:
                            // their sample as the type list shows it.
                            if matches!(state.kind, 4 | 7) {
                                crate::app::commands::table_cells::format_badges(
                                    &tab.scene.session.document,
                                    &state,
                                )[state.kind]
                                    .clone()
                            } else {
                                crate::app::commands::table_cells::format_preview(
                                    &tab.scene.session.document,
                                    &state,
                                )
                            }
                        )
                    })
                    .unwrap_or_default();
                let manage_in_use = self.table_style_dialog.ts_cards.manage.as_ref().is_some_and(|manage| {
                    self.table_cell_style_in_use(self.active_tab, &manage.selected)
                });
                let cell_in_use = self.table_cell_style_in_use(self.active_tab, &self.table_style_dialog.ts_cell);
                // Each listed style's table count.
                let table_rows: Vec<crate::ui::style::style_manager::StyleRow> = {
                    let doc = &tab.scene.session.document;
                    let handles: Vec<Option<document::Handle>> = styles
                        .iter()
                        .map(|name| {
                            doc.objects.iter().find_map(|(handle, object)| match object {
                                ObjectType::TableStyle(s) if s.name == *name => Some(*handle),
                                _ => None,
                            })
                        })
                        .collect();
                    let mut counts = vec![0usize; styles.len()];
                    for entity in doc.entities() {
                        if let document::entities::EntityType::Table(table) = entity {
                            if let Some(at) = handles
                                .iter()
                                .position(|handle| handle.is_some() && *handle == table.table_style_handle)
                            {
                                counts[at] += 1;
                            }
                        }
                    }
                    counts
                        .into_iter()
                        .map(|count| crate::ui::style::style_manager::StyleRow {
                            count,
                            ..Default::default()
                        })
                        .collect()
                };
                sized_flow(ex, 1240, 760, |flow| {
                    crate::ui::style::tablestyle::view_window(
                        crate::ui::style::tablestyle::TableStyleView {
                            styles: styles.clone(),
                            selected: &self.table_style_manager.tablestyle_selected,
                            current: &tab.scene.session.document.header.current_table_style_name,
                            style: (selected_style).map(|b| &**b),
                            tab: self.table_style_manager.tablestyle_tab,
                            compare_name: compare_name.clone(),
                            compare_opts: compare_opts.clone(),
                            comparison_sections: comparison_sections.clone(),
                            in_use,
                            in_use_only: self.table_style_manager.tablestyle_in_use_only,
                            description: &self.table_style_dialog.ts_description,
                            cell: &self.table_style_dialog.ts_cell,
                            cell_height: &self.table_style_dialog.ts_cell_height,
                            cell_angle: &self.table_style_dialog.ts_cell_angle,
                            cell_hmargin: &self.table_style_dialog.ts_cell_hmargin,
                            cell_vmargin: &self.table_style_dialog.ts_cell_vmargin,
                            border: &self.table_style_dialog.ts_border,
                            cards: &self.table_style_dialog.ts_cards,
                            linetype_rows: table_style_linetype_rows(&tab.scene.session.document),
                            linetype_names: tab
                                .scene
                                .session.document
                                .line_types
                                .iter()
                                .map(|linetype| linetype.name.clone())
                                .collect(),
                            text_styles: tab
                                .scene
                                .session.document
                                .text_styles
                                .iter()
                                .filter(|style| !style.is_shape_file && !style.name.is_empty())
                                .map(|style| (style.name.clone(), style.handle))
                                .collect(),
                            linetypes: tab
                                .scene
                                .session.document
                                .line_types
                                .iter()
                                .map(|linetype| (linetype.name.clone(), linetype.handle))
                                .collect(),
                            template: selected_style
                                .and_then(|style| style.template())
                                .and_then(|handle| tab.scene.session.document.objects.get(&handle))
                                .and_then(|object| match object {
                                    ObjectType::TableTemplate(table) => Some(&**table),
                                    _ => None,
                                }),
                            rename_active: self.style_manager.style_rename.as_deref(),
                            rename_buf: &self.style_manager.style_rename_buf,
                            color_open: self.table_style_dialog.ts_color_open,
                            format_sample: format_sample.clone(),
                            manage_in_use,
                            cell_in_use,
                            rows: table_rows.clone(),
                        },
                        flow,
                    )
                })
            }
            super::super::ModalKind::MLeaderStyle => {
                use document::objects::ObjectType;
                let tab = &self.tabs[self.active_tab];
                let doc = &tab.scene.session.document;
                let (styles, in_use) = self.mleader_style_list();
                let style = doc.objects.values().find_map(|o| match o {
                    ObjectType::MultiLeaderStyle(s) if s.name == self.style_dialogs.mleaderstyle_selected => {
                        Some(s)
                    }
                    _ => None,
                });
                // ByLayer and ByBlock first, then the drawing's linetypes.
                let mut linetype_opts = vec!["ByLayer".to_string(), "ByBlock".to_string()];
                linetype_opts.extend(
                    doc.line_types
                        .iter()
                        .map(|lt| lt.name.clone())
                        .filter(|name| {
                            !name.eq_ignore_ascii_case("ByLayer")
                                && !name.eq_ignore_ascii_case("ByBlock")
                        }),
                );
                let linetype_rows = || -> Vec<crate::ui::style::mleaderstyle::LinetypeRow> {
                    linetype_opts
                        .iter()
                        .map(|name| {
                            let record = doc.line_types.get(name);
                            crate::ui::style::mleaderstyle::LinetypeRow {
                                name: name.clone(),
                                description: record
                                    .map(|lt| lt.description.clone())
                                    .unwrap_or_default(),
                                pattern: record
                                    .map(|lt| lt.elements.iter().map(|e| e.length).collect())
                                    .unwrap_or_default(),
                            }
                        })
                        .collect()
                };
                // A style without a linetype draws ByBlock.
                let line_type_name = style
                    .and_then(|s| s.line_type_handle)
                    .and_then(|h| doc.line_types.iter().find(|lt| lt.handle == h))
                    .map(|lt| lt.name.clone())
                    .unwrap_or_else(|| "ByBlock".to_string());
                let arrowhead_name = crate::entities::arrowheads::label(
                    doc,
                    style
                        .and_then(|s| s.arrowhead_handle)
                        .unwrap_or(document::types::Handle::NULL),
                );
                let arrow_opts =
                    crate::entities::arrowheads::options(std::iter::once(arrowhead_name.as_str()));
                let mut textstyle_opts: Vec<String> = doc
                    .text_styles
                    .iter()
                    .filter(|t| !t.is_shape_file && !t.name.is_empty())
                    .map(|t| t.name.clone())
                    .collect();
                textstyle_opts.sort_by_key(|name| name.to_lowercase());
                let text_style_name = style
                    .and_then(|s| s.text_style_handle)
                    .and_then(|h| doc.text_styles.iter().find(|t| t.handle == h))
                    .map(|t| t.name.clone())
                    .unwrap_or_else(|| "Standard".to_string());
                let block_name = crate::entities::leader_blocks::label(
                    doc,
                    style.and_then(|s| s.block_content_handle),
                );
                let mut block_opts: Vec<String> = crate::entities::leader_blocks::STANDARD
                    .iter()
                    .map(|(name, _)| name.to_string())
                    .collect();
                if !block_opts.contains(&block_name) {
                    block_opts.push(block_name.clone());
                }
                let user_blocks = super::super::update::mleader_style::user_blocks(doc);
                sized_flow(ex, 880, 600, |flow| {
                    crate::ui::style::mleaderstyle::view_window(
                        crate::ui::style::mleaderstyle::View {
                            dialog: &self.style_dialogs.mls,
                            styles: styles.clone(),
                            in_use: in_use.clone(),
                            selected: &self.style_dialogs.mleaderstyle_selected,
                            current: &tab.active_mleader_style,
                            style: style.map(|b| &**b),
                            landing_distance: &self.mleader_style_dialog.mls_landing_distance,
                            landing_gap: &self.mleader_style_dialog.mls_landing_gap,
                            arrowhead_size: &self.mleader_style_dialog.mls_arrowhead_size,
                            text_height: &self.mleader_style_dialog.mls_text_height,
                            scale_factor: &self.mleader_style_dialog.mls_scale_factor,
                            break_gap: &self.mleader_style_dialog.mls_break_gap,
                            max_points: &self.mleader_style_dialog.mls_max_points,
                            default_text: &self.mleader_style_dialog.mls_default_text,
                            line_color: &self.mleader_style_dialog.mls_line_color,
                            text_color: &self.mleader_style_dialog.mls_text_color,
                            block_color: &self.mleader_style_dialog.mls_block_color,
                            block_scale: &self.mleader_style_dialog.mls_block_scale,
                            color_open: self.mleader_style_dialog.mls_color_open,
                            line_type_name: line_type_name.clone(),
                            linetype_opts: linetype_opts.clone(),
                            linetypes: linetype_rows(),
                            arrowhead_name: arrowhead_name.clone(),
                            arrow_opts: arrow_opts.clone(),
                            text_style_name: text_style_name.clone(),
                            textstyle_opts: textstyle_opts.clone(),
                            block_name: block_name.clone(),
                            block_opts: block_opts.clone(),
                            user_blocks: user_blocks.clone(),
                            unit: if doc.header.measurement == 1 { 4.0 } else { 0.18 },
                        },
                        flow,
                    )
                })
            }
            super::super::ModalKind::DimStyle => sized_flow(ex, 980, 660, |flow| {
                crate::ui::style::dimstyle::view_window(self.dim_style_view(), flow)
            }),
            super::super::ModalKind::AssocPrompt => automatic_flow(ex, default_assoc_dialog_window),
            super::super::ModalKind::DonationPrompt => {
                sized_flow(ex, 540, 360, donation_dialog_window)
            }
            super::super::ModalKind::GpuWarning => sized_flow(ex, 520, 400, |flow| {
                gpu_warning_window(&self.gpu.gpu_status, flow)
            }),
            super::super::ModalKind::AecDropWarning => {
                let src_label = self
                    .tabs
                    .get(self.active_tab)
                    .map(|t| {
                        let is_dxf = t
                            .current_path
                            .as_ref()
                            .and_then(|path| path.extension())
                            .and_then(|extension| extension.to_str())
                            .map(|extension| extension.eq_ignore_ascii_case("dxf"))
                            .unwrap_or(false);
                        let version = if is_dxf {
                            t.scene.session.document.version
                        } else {
                            t.scene
                                .session.document
                                .dwg_source_version
                                .unwrap_or(t.scene.session.document.version)
                        };
                        crate::io::format_for_version(version, is_dxf)
                    })
                    .unwrap_or_else(|| "DWG".to_string());
                // A set width: the message wraps at the same width when it
                // is measured and when it is drawn, so the buttons below it
                // are inside the window it opens (#4309).
                sized_flow_min(ex, 560.0, 400, |flow| {
                    aec_drop_dialog_window(
                        self.save_warnings.aec_drop_count,
                        &self.save_dialog.save_dialog_format,
                        &src_label,
                        flow,
                    )
                })
            }
            super::super::ModalKind::ConversionLoss => {
                let target = self
                    .pending.pending_conversion_save
                    .as_ref()
                    .map(super::super::PendingConversionSave::format_name)
                    .unwrap_or_default();
                sized_flow(ex, 640, 480, |flow| {
                    conversion_loss_dialog_window(&self.save_warnings.conversion_losses, &target, flow)
                })
            }
            super::super::ModalKind::IfccadAlphaWarning => sized_flow(ex, 600, 480, |flow| {
                ifccad_alpha_dialog(&self.save_warnings.conversion_losses, flow)
            }),
            #[cfg(not(target_arch = "wasm32"))]
            super::super::ModalKind::FileInUse => {
                let (path, error) = self
                    .pending.pending_save_failure
                    .as_ref()
                    .map(|failure| (failure.path.display().to_string(), failure.error.clone()))
                    .unwrap_or_default();
                automatic_flow(ex, |flow| file_in_use_dialog_window(&path, &error, flow))
            }
            #[cfg(not(target_arch = "wasm32"))]
            super::super::ModalKind::ExternalChange => {
                let path = self
                    .pending.pending_external_change
                    .as_ref()
                    .map(|conflict| conflict.path.display().to_string())
                    .unwrap_or_default();
                automatic_flow(ex, |flow| external_change_dialog_window(&path, flow))
            }
            super::super::ModalKind::LayerDeleteWarning => {
                let (names, count) = self
                    .layer_manager.layer_delete_pending
                    .clone()
                    .unwrap_or_else(|| (Vec::new(), 0));
                automatic_flow(ex, |flow| layer_delete_warning_window(&names, count, flow))
            }
            super::super::ModalKind::Unsaved if self.quit_list_shown() => {
                let lines = self.quit_list_lines();
                let busy = self.pending.quit_list.applying;
                sized_flow(ex, 640, 720, |flow| {
                    crate::ui::window::close_drawings::view(&lines, busy, flow)
                })
            }
            super::super::ModalKind::Unsaved => {
                let tab_name = match &self.pending.pending_close {
                    Some(super::super::PendingClose::Tab(tab_id)) => self
                        .tabs
                        .iter()
                        .find(|t| t.id == *tab_id)
                        .map(|t| t.tab_display_name())
                        .unwrap_or_default(),
                    Some(super::super::PendingClose::Quit) => self
                        .next_unsaved_at_quit()
                        .map(|i| self.tabs[i].tab_display_name())
                        .unwrap_or_default(),
                    None => String::new(),
                };
                automatic_flow(ex, |flow| {
                    unsaved_changes_dialog_window(&tab_name, flow, None)
                })
            }
            super::super::ModalKind::BlockEditChanges => {
                let pending = self.pending.pending_block_close.as_ref();
                let name = pending
                    .and_then(|(id, _, _)| self.tabs.iter().find(|tab| tab.id == *id))
                    .and_then(|tab| tab.active_block_edit_session())
                    .map(|session| session.block_name.clone())
                    .unwrap_or_default();
                let references = pending.map(|(_, _, references)| *references);
                automatic_flow(ex, |flow| {
                    unsaved_changes_dialog_window(&name, flow, references)
                })
            }
            super::super::ModalKind::PointStyle => sized_flow(ex, 360, 470, |flow| {
                crate::ui::style::point_style::view_window(
                    self.point_ui.point_mode_buf.unwrap_or_else(|| {
                        self.tabs[self.active_tab]
                            .scene
                            .session.document
                            .header
                            .point_display_mode
                    }),
                    self.point_ui.point_size_relative,
                    &self.point_ui.point_size_buf,
                    flow,
                )
            }),
            super::super::ModalKind::Hyperlink => sized_flow(ex, 520, 380, |flow| {
                crate::ui::window::hyperlink_dialog::view(
                    &self.hyperlink_dialog.hyperlink_editor_url,
                    &self.hyperlink_dialog.hyperlink_editor_description,
                    self.hyperlink_dialog.hyperlink_editor_mixed,
                    &self.hyperlink_dialog.hyperlink_options,
                    flow,
                )
            }),
            super::super::ModalKind::AttributeEditor => {
                let doc = &self.tabs[self.active_tab].scene.session.document;
                let layers: Vec<String> = doc.layers.iter().map(|l| l.name.clone()).collect();
                // ByBlock and ByLayer, then the loaded linetypes.
                let mut linetypes: Vec<String> = vec!["ByBlock".to_string(), "ByLayer".to_string()];
                linetypes.extend(
                    doc.line_types
                        .iter()
                        .map(|lt| lt.name.clone())
                        .filter(|n| {
                            !n.is_empty()
                                && !n.eq_ignore_ascii_case("ByLayer")
                                && !n.eq_ignore_ascii_case("ByBlock")
                        }),
                );
                let styles: Vec<String> = doc
                    .text_styles
                    .iter()
                    .map(|s| s.name.trim().to_string())
                    .filter(|n| !n.is_empty())
                    .collect();
                // Shown, not edited: an attribute plots by its layer.
                let plot_style = "ByLayer".to_string();
                let pending = self.attr_editor_pending();
                sized_flow(ex, 640, 560, |flow| {
                    crate::ui::window::attribute_editor::view_window(
                        crate::ui::window::attribute_editor::AttrEditorView {
                            block: &self.attribute_editor.attr_editor_block,
                            rows: &self.attribute_editor.attr_editor_rows,
                            selected: self.attribute_editor.attr_editor_selected,
                            tab: self.attribute_editor.attr_editor_tab,
                            layers: layers.clone(),
                            linetypes: linetypes.clone(),
                            styles: styles.clone(),
                            plot_style: plot_style.clone(),
                            pending,
                            error: self.attribute_editor.attr_editor_error.as_deref(),
                            asking: self.attribute_editor.attr_editor_asking,
                        },
                        flow,
                    )
                })
            }
            super::super::ModalKind::SaveDialog => {
                crate::ui::modal::intrinsic_with_min(
                    save_as_dialog_window(&self.save_dialog, true),
                    save_as_dialog_window(&self.save_dialog, false),
                    iced::Size::new(414.0, 480.0),
                    ex,
                    // Allow the format and version menus to open inside the dialog.
                    iced::Size::new(414.0, 142.0),
                )
            }
            super::super::ModalKind::ServerPrompt => {
                let (subject, servers) = self.server_prompt.asked()?;
                let name = self.server_subject_name(subject)?;
                automatic_flow(ex, |_| {
                    crate::ui::window::server_prompt::view_window(&name, servers)
                })
            }
            super::super::ModalKind::MissingFonts => {
                let fonts = self.missing_fonts_ui.missing_fonts.as_ref()?;
                let font_source = &self.missing_fonts_ui.font_source_input;
                automatic_flow(ex, |flow| {
                    crate::ui::window::missing_fonts::view_window(
                        fonts,
                        font_source,
                        self.missing_fonts_ui.missing_fonts_downloading,
                        self.missing_fonts_ui.missing_fonts_silence,
                        flow,
                    )
                })
            }
            super::super::ModalKind::Recovery => {
                let report = self.file_jobs.recovery_report.as_ref()?;
                sized_flow(ex, 680, 460, |flow| {
                    crate::ui::window::recovery::view_window(
                        report,
                        self.pending.pending_opens.is_empty(),
                        flow,
                    )
                })
            }
            super::super::ModalKind::DrawingRecovery => {
                let copies = &self.file_jobs.recovery_copies;
                let drawings = &self.file_jobs.recovery_drawings;
                sized_flow(ex, 640, 420, |flow| {
                    crate::ui::window::recovery::view_copies(copies, drawings, flow)
                })
            }
            super::super::ModalKind::RecoveryPrompt => {
                let opening = self.file_jobs.opening.as_ref()?;
                let error = opening.recovery_error.as_deref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::recovery::view_prompt(&opening.name, error, flow)
                })
            }
            #[cfg(target_arch = "wasm32")]
            super::super::ModalKind::AutosaveRestore => {
                let name = self
                    .web.web_autosave_pending
                    .first()
                    .map(|entry| entry.name.clone())
                    .unwrap_or_default();
                let pending = self.web.web_autosave_pending.len();
                // What the crashed session had open, when it remembered.
                let session_drawings = self
                    .web.web_session
                    .as_ref()
                    .map(|session| session.tabs.len())
                    .filter(|count| *count > 0);
                automatic_flow(ex, |flow| {
                    autosave_restore_dialog_window(&name, pending, session_drawings, flow)
                })
            }
            super::super::ModalKind::PluginDialog => {
                let state = self.plugins.plugin_dialog_state.as_ref()?;
                automatic_flow(ex, |flow| state.view_sized(flow))
            }
        })
    }

    /// What the application finds out about the shortcut editor's rows:
    /// keys taken twice, commands it cannot run, the row offering
    /// suggestions and those suggestions.
    #[allow(clippy::type_complexity)]
    fn shortcut_findings(
        &self,
    ) -> (
        rustc_hash::FxHashSet<String>,
        Vec<(String, String)>,
        rustc_hash::FxHashSet<String>,
        Option<usize>,
        Vec<String>,
    ) {
        // Keys claimed by two rows — the cells turn red and a persistent
        // warning names the command already using each key.
        let (duplicate_set, duplicate_conflicts) = duplicate_rows(
            &self.shortcut_editor.shortcut_editor_rows,
            crate::app::shortcuts::normalize_key,
        );
        // Commands the dispatcher can't run: not a registered command,
        // plugin command, alias, user command, or input action.
        let valid: rustc_hash::FxHashSet<String> = crate::app::commands::command_names()
            .iter()
            .map(|name| name.to_uppercase())
            .chain(
                self.command_line
                    .dynamic_commands
                    .iter()
                    .map(|cmd| cmd.to_uppercase()),
            )
            .chain(self.command_aliases.keys().cloned())
            .chain(
                self.ribbon
                    .user_commands()
                    .iter()
                    .map(|command| command.name.to_uppercase()),
            )
            .chain(
                crate::app::shortcuts::INPUT_ACTIONS
                    .iter()
                    .map(|action| action.to_string()),
            )
            .collect();
        let unknown_set: rustc_hash::FxHashSet<String> = self
            .shortcut_editor.shortcut_editor_rows
            .iter()
            .filter_map(|(_, command)| {
                let command = command.trim();
                (!command.is_empty() && !valid.contains(command)).then(|| command.to_string())
            })
            .collect();
        // The row being typed in offers the commands the command line would
        // complete its text to.
        let suggest_row = self.shortcut_editor.shortcut_suggest.as_ref().and_then(|(idx, typed)| {
            let (_, command) = self.shortcut_editor.shortcut_editor_rows.get(*idx)?;
            (command == typed).then_some(*idx)
        });
        let suggestions = suggest_row.map_or_else(Vec::new, |idx| {
            crate::ui::window::shortcuts::suggestions(
                &self.shortcut_editor.shortcut_editor_rows[idx].1,
                self.command_line.command_names,
                &self.command_line.dynamic_commands,
                &self.command_aliases,
            )
        });
        (
            duplicate_set,
            duplicate_conflicts,
            unknown_set,
            suggest_row,
            suggestions,
        )
    }

    /// The Keyboard shortcuts page of Customize User Interface.
    fn keys_view(&self, selected: Option<usize>) -> crate::ui::window::shortcuts::KeysView<'_> {
        let (duplicate_keys, duplicate_conflicts, unknown_commands, suggest_row, suggestions) =
            self.shortcut_findings();
        crate::ui::window::shortcuts::KeysView {
            rows: &self.shortcut_editor.shortcut_editor_rows,
            filter: &self.shortcut_editor.shortcut_filter,
            capture_row: self.shortcut_editor.shortcut_capture_row,
            suggest_row,
            suggestions,
            pending_add: self.shortcut_editor.shortcut_pending_add,
            reset_confirm: self.shortcut_editor.shortcut_reset_confirm,
            duplicate_keys,
            duplicate_conflicts,
            unknown_commands,
            selected,
            dirty: self.shortcut_editor_dirty(),
        }
    }

    /// The Command aliases page of Customize User Interface: the alias
    /// editor's rows with the aliases used twice and the unknown commands.
    fn aliases_view(&self) -> crate::ui::window::alias_editor::AliasView<'_> {
        let rows = &self.alias_editor.alias_editor_rows;
        let (duplicate_aliases, _) = duplicate_rows(rows, |alias| alias.trim().to_uppercase());
        let unknown_commands = self.unknown_alias_commands();
        crate::ui::window::alias_editor::AliasView {
            rows,
            filter: &self.alias_editor.alias_filter,
            pending_add: self.alias_editor.alias_pending_add,
            reset_confirm: self.alias_editor.alias_reset_confirm,
            duplicate_aliases,
            unknown_commands,
            import_report: &self.alias_editor.alias_import_report,
            dirty: self.alias_editor_dirty(),
            sort: self.alias_editor.alias_sort,
        }
    }

    /// Commands of the alias editor's rows the dispatcher can't run: not a
    /// registered command, plugin command, or input action.
    fn unknown_alias_commands(&self) -> rustc_hash::FxHashSet<String> {
        let valid: rustc_hash::FxHashSet<String> = crate::app::commands::command_names()
            .iter()
            .map(|name| name.to_uppercase())
            .chain(
                self.command_line
                    .dynamic_commands
                    .iter()
                    .map(|cmd| cmd.to_uppercase()),
            )
            .chain(
                crate::app::shortcuts::INPUT_ACTIONS
                    .iter()
                    .map(|action| action.to_string()),
            )
            .collect();
        self.alias_editor
            .alias_editor_rows
            .iter()
            .filter_map(|(_, command)| {
                let command = command.trim();
                (!command.is_empty() && !valid.contains(command)).then(|| command.to_string())
            })
            .collect()
    }

    /// What `command` does, in a few words: a user's command's tooltip or
    /// label, a built-in one's ribbon name, or what an alias stands for.
    fn command_does(&self, command: &str) -> String {
        let command = command.trim();
        if command.is_empty() {
            return String::new();
        }
        if let Some(own) = crate::ui::user_commands::find(self.ribbon.user_commands(), command) {
            return [&own.tooltip, &own.label]
                .into_iter()
                .find(|s| !s.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| crate::tr!("ribbon-customize", "my-command"));
        }
        let upper = command.to_ascii_uppercase();
        if let Some((label, _)) = crate::modules::registry::ribbon_commands().get(&upper) {
            return crate::t!(label).into_owned();
        }
        if let Some(target) = self.command_aliases.get(&upper) {
            return format!("= {target}");
        }
        String::new()
    }

    fn shortcuts_modal_content<'s>(&'s self, ex: iced::Vector) -> Element<'s, Message> {
        let (duplicate_set, duplicate_conflicts, unknown_set, suggest_row, suggestions) =
            self.shortcut_findings();
        let width = crate::ui::window::shortcuts::SHORTCUTS_WIDTH;
        sized_flow_min(ex, width, 520, |flow| {
            crate::ui::window::shortcuts::view_window(
                &self.shortcut_editor.shortcut_editor_rows,
                &self.shortcut_editor.shortcut_filter,
                self.shortcut_editor.shortcut_capture_row,
                suggest_row,
                &suggestions,
                self.shortcut_editor.shortcut_pending_add,
                self.shortcut_editor.shortcut_reset_confirm,
                &duplicate_set,
                &duplicate_conflicts,
                &unknown_set,
                self.shortcut_editor.shortcut_close_confirm,
                flow,
            )
        })
    }

    fn aliases_modal_content<'s>(&'s self, ex: iced::Vector) -> Element<'s, Message> {
        // Aliases claimed by two rows — the cells turn red and a persistent
        // warning names the command already using each alias.
        let (duplicate_set, duplicate_conflicts) =
            duplicate_rows(&self.alias_editor.alias_editor_rows, |alias| alias.trim().to_uppercase());
        // Commands the dispatcher can't run: not a registered command,
        // plugin command, or input action.
        let valid: rustc_hash::FxHashSet<String> = crate::app::commands::command_names()
            .iter()
            .map(|name| name.to_uppercase())
            .chain(
                self.command_line
                    .dynamic_commands
                    .iter()
                    .map(|cmd| cmd.to_uppercase()),
            )
            .chain(
                crate::app::shortcuts::INPUT_ACTIONS
                    .iter()
                    .map(|action| action.to_string()),
            )
            .collect();
        let unknown_set: rustc_hash::FxHashSet<String> = self
            .alias_editor.alias_editor_rows
            .iter()
            .filter_map(|(_, command)| {
                let command = command.trim();
                (!command.is_empty() && !valid.contains(command)).then(|| command.to_string())
            })
            .collect();
        sized_flow(ex, 480, 520, |flow| {
            crate::ui::window::alias_editor::view_window(
                &self.alias_editor.alias_editor_rows,
                &self.alias_editor.alias_filter,
                &self.alias_editor.alias_import_report,
                self.alias_editor.alias_pending_add,
                self.alias_editor.alias_reset_confirm,
                &duplicate_set,
                &duplicate_conflicts,
                &unknown_set,
                self.alias_editor.alias_close_confirm,
                flow,
            )
        })
    }
}

fn duplicate_rows(
    rows: &[(String, String)],
    normalize: impl Fn(&str) -> String,
) -> (rustc_hash::FxHashSet<String>, Vec<(String, String)>) {
    let mut grouped: std::collections::BTreeMap<String, Vec<&(String, String)>> =
        std::collections::BTreeMap::new();
    for row in rows {
        let key = normalize(&row.0);
        if !key.is_empty() {
            grouped.entry(key).or_default().push(row);
        }
    }

    let duplicates: Vec<_> = grouped
        .into_iter()
        .filter(|(_, rows)| rows.len() > 1)
        .map(|(key, rows)| {
            // Report the established binding: the first duplicate row with a
            // non-empty command, matching both editors' previous behavior.
            let command = rows
                .iter()
                .find(|(_, command)| !command.is_empty())
                .map(|(_, command)| command.clone())
                .unwrap_or_default();
            (key, command)
        })
        .collect();
    let duplicate_set = duplicates.iter().map(|(key, _)| key.clone()).collect();
    (duplicate_set, duplicates)
}

/// [`sized_flow`] at a fixed `width` that is also its minimum: the dialog
/// never lays out narrower (capped by the window), so a footer row keeps
/// its width.
fn sized_flow_min<'a>(
    extra: iced::Vector,
    width: f32,
    max_height: u16,
    mut build: impl FnMut(crate::ui::modal::ModalSizing) -> Element<'a, Message>,
) -> Element<'a, Message> {
    crate::ui::modal::intrinsic_with_min(
        build(crate::ui::modal::ModalSizing::INTRINSIC),
        build(crate::ui::modal::ModalSizing::FILL),
        iced::Size::new(width, max_height as f32),
        extra,
        iced::Size::new(width, 0.0),
    )
}

/// Build a dialog with an explicit initial size cap. Use this for dense forms
/// and tables that contain their own scrollable regions; the cap keeps their
/// intrinsic first layout bounded, while `extra` records user resizing.
fn sized_flow<'a>(
    extra: iced::Vector,
    max_width: u16,
    max_height: u16,
    mut build: impl FnMut(crate::ui::modal::ModalSizing) -> Element<'a, Message>,
) -> Element<'a, Message> {
    crate::ui::modal::intrinsic(
        build(crate::ui::modal::ModalSizing::INTRINSIC),
        build(crate::ui::modal::ModalSizing::FILL),
        iced::Size::new(max_width as f32, max_height as f32),
        extra,
    )
}

/// Build a dialog at its content's natural size. Use this for compact prompts
/// and small forms whose contents should determine the initial frame.
fn automatic_flow<'a>(
    extra: iced::Vector,
    mut build: impl FnMut(crate::ui::modal::ModalSizing) -> Element<'a, Message>,
) -> Element<'a, Message> {
    crate::ui::modal::intrinsic(
        build(crate::ui::modal::ModalSizing::INTRINSIC),
        build(crate::ui::modal::ModalSizing::FILL),
        iced::Size::new(f32::INFINITY, f32::INFINITY),
        extra,
    )
}

fn dialog_button<'a>(
    label: impl Into<Cow<'a, str>>,
    message: Message,
    style: fn(&Theme, button::Status) -> button::Style,
) -> Element<'a, Message> {
    crate::ui::style::form::dialog_button_styled(label.into(), message, style).into()
}

fn dialog_body_style(theme: &Theme) -> container::Style {
    let palette = theme.palette();
    container::Style {
        background: Some(Background::Color(palette.background.base.color)),
        text_color: Some(palette.background.base.text),
        ..Default::default()
    }
}

fn dialog_muted_text_style(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(crate::ui::style::readable::muted_text(theme)),
    }
}

fn save_disclosure(expanded: bool) -> Element<'static, Message> {
    use iced::widget::svg;
    // The chevron is centred geometrically, independent of the UI font baseline.
    let icon: &'static [u8] = if expanded {
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M3 10.5 8 5.5 13 10.5" fill="none" stroke="white" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    } else {
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M3 5.5 8 10.5 13 5.5" fill="none" stroke="white" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    };
    svg(svg::Handle::from_memory(icon)).width(16).height(16)
        .style(|theme: &Theme, _| svg::Style { color: Some(theme.palette().background.base.text) })
        .into()
}

/// The native picker owns the file name. Keep the footer out of both
/// scroll regions, including on screens smaller than the preferred size.
fn save_as_dialog_window(
    state: &crate::app::SaveDialogState,
    measuring: bool,
) -> Element<'_, Message> {
    use crate::ui::style::form::{dialog_button_styled_opt, labeled_pick_list};
    const IFCCAD_LABEL: &str = "IFCCAD (.ifccad)";
    let storage = state.ifccad_storage;
    let preview = &state.preview;
    let kind = match crate::io::parse_save_format(&state.save_dialog_format).0 {
        "ifccad" => IFCCAD_LABEL,
        "dxf" => "DXF",
        "dwt" => "DWT",
        _ => "DWG",
    };
    let year = &state.cad_version;
    let mut items: Vec<Element<'_, Message>> = Vec::new();
    #[cfg(target_arch = "wasm32")]
    {
        items.push(crate::ui::style::form::labeled_field(
            t!("File name:"), &state.save_dialog_filename,
            |name| Message::Save(SaveMsg::DialogFilenameChanged(name)), Fill,
        ));
        items.push(Space::new().height(8).into());
    }
    items.push(labeled_pick_list(
        t!("Format:"), vec!["DWG", "DXF", "DWT", IFCCAD_LABEL], Some(kind),
        move |name| Message::Save(SaveMsg::DialogFormatChanged(match name {
            IFCCAD_LABEL => "IFCCAD".to_owned(),
            "DWT" => "DWT 2018".to_owned(),
            _ => format!("{name} {year}"),
        })),
        Fill,
    ));
    if matches!(kind, "DWG" | "DXF") {
        items.push(Space::new().height(10).into());
        let versions: Vec<String> = crate::app::SaveDialogState::versions(kind)
            .map(str::to_owned).collect();
        // Keep four full rows in the client area on desktop. Use the same
        // pick list, line height and padding as the format selector.
        let line = iced::advanced::text::LineHeight::default().to_absolute(iced::Pixels(12.0));
        let list = crate::ui::dropdown_list::pick_list(Some(year.clone()), versions, |v: &String| v.clone())
            .on_select(move |v| Message::Save(SaveMsg::DialogFormatChanged(format!("{kind} {v}"))))
            .text_size(12)
            .padding([3, 6])
            .menu_height(4.0 * (line.0 + 6.0))
            .width(Fill);
        items.push(row![
            text(t!("Version")).size(11).width(crate::ui::style::form::LABEL_WIDTH)
                .style(dialog_muted_text_style),
            list,
        ].spacing(8).align_y(iced::Center).into());
    }
    if kind == IFCCAD_LABEL {
        use crate::ui::style::form::{form_radio, LABEL_WIDTH};
        let binary = storage.encoding == document::ifccad::IfccadEncoding::Cbor;
        let change = |value| Message::Save(SaveMsg::DialogIfccadCbor(value));
        items.push(Space::new().height(12).into());
        items.push(
            row![
                text(crate::tr!("ifccad-ui", "encoding"))
                    .size(11)
                    .width(LABEL_WIDTH)
                    .style(dialog_muted_text_style),
                Space::new().width(8),
                form_radio("CBOR", true, Some(binary), change),
                Space::new().width(19),
                form_radio("JSON", false, Some(binary), change),
            ]
            .align_y(iced::Center)
            .into(),
        );
        items.push(Space::new().height(11).into());
        items.push(
            row![
                Space::new().width(LABEL_WIDTH + 8.0),
                iced::widget::checkbox(storage.compressed)
                    .label(crate::tr!("ifccad-ui", "compress"))
                    .size(16)
                    .spacing(6)
                    .text_size(11)
                    .on_toggle(|v| Message::Save(SaveMsg::DialogIfccadCompression(v))),
            ]
            .into(),
        );

        items.push(Space::new().height(12).into());
        items.push(row![
            crate::ui::icons::themed_primary(crate::ui::icons::INFO, 14.0),
            text(crate::tr!("ifccad-ui", "alpha-note"))
                .size(12).width(Fill).wrapping(iced::widget::text::Wrapping::WordOrGlyph)
        ].spacing(8).into());
    }
    if preview.pending || preview.error.is_some() || !preview.losses.is_empty() {
        items.push(Space::new().height(14).into());
    }
    if let Some(error) = &preview.error {
        items.push(text(error.as_str()).size(12).style(|theme: &Theme| iced::widget::text::Style {
            color: Some(theme.palette().danger.base.color),
        }).wrapping(iced::widget::text::Wrapping::WordOrGlyph).into());
    } else if preview.pending {
        items.push(text(crate::tr!("ifccad-ui", "checking")).size(12)
            .style(dialog_muted_text_style).into());
    } else if !preview.losses.is_empty() {
        let count = preview.losses.len();
        let summary = column![
            text(crate::tr!("ifccad-ui", "warnings", count = count.to_string())).size(13)
                .style(|theme: &Theme| iced::widget::text::Style {
                    color: Some(theme.palette().warning.base.color),
                }),
            text(crate::tr!("ifccad-ui", "impact")).size(12),
        ].spacing(3).width(Fill);
        let toggle = button(row![
            crate::ui::icons::themed_warning(crate::ui::icons::WARNING, 16.0),
            summary,
            save_disclosure(preview.expanded),
        ].spacing(9).align_y(iced::Center))
            .padding([9, 12])
            .width(Fill)
            .style(|theme: &Theme, status| {
                let mut style = button::text(theme, status);
                let warn = theme.palette().warning.base.color;
                style.background = Some(Background::Color(warn.scale_alpha(
                    if matches!(status, button::Status::Hovered) { 0.16 } else { 0.07 },
                )));
                style.border = iced::Border {
                    color: warn.scale_alpha(0.65),
                    width: 1.0,
                    radius: 4.0.into(),
                };
                style.text_color = theme.palette().background.base.text;
                style
            })
            .on_press(Message::Save(SaveMsg::DialogToggleWarnings));
        items.push(toggle.into());
        if let Some(source) = &preview.source_format {
            items.push(button(text(format!("{} ({source})", t!("Save in source version"))).size(12))
                .style(button::text)
                .on_press(Message::Save(SaveMsg::DialogFormatChanged(source.clone()))).into());
        }
        if preview.expanded {
            let lines = column(preview.losses.iter().map(|message| {
                text(format!("• {message}")).size(12)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph).into()
            })).spacing(7).padding(iced::Padding { right: 14.0, bottom: 3.0, ..iced::Padding::ZERO });
            items.push(Space::new().height(8).into());
            items.push(iced::widget::scrollable(lines).width(Fill).height(Fit.max(138)).into());
        }
    }
    let actions = row![
        Space::new().width(Fill),
        dialog_button_styled_opt(
            t!("Save"),
            crate::ui::style::form::on_enter_maybe(
                (!preview.pending && preview.error.is_none())
                    .then_some(Message::Save(SaveMsg::DialogConfirm)),
            ),
            button::primary,
        ),
        dialog_button(t!("Cancel"), Message::Save(SaveMsg::DialogCancel), button::secondary),
    ].spacing(8);
    // Fractional line heights can round the viewport down by a physical pixel.
    // Leave slack in the measurement only, so a fitting form has no scrollbar.
    let body = column(items).width(Fill).padding(iced::Padding {
        right: 12.0, bottom: if measuring { 2.0 } else { 0.0 }, ..iced::Padding::ZERO
    });
    let height = if measuring { Fit } else { Fill };
    container(column![
        iced::widget::scrollable(body).width(Fill).height(height),
        actions,
    ].spacing(16).width(Fill).height(height))
        .style(dialog_body_style)
        .padding([18, 22]).width(Fill).height(height).into()
}

fn unsaved_changes_dialog_window(
    name: &str,
    sizing: crate::ui::modal::ModalSizing,
    block_references: Option<usize>,
) -> Element<'static, Message> {
    let block_edit = block_references.is_some();
    let prompt = if block_edit {
        column![
            text(t!(
                "Changes to parameters may update existing block references in ways that are not always obvious. What do you want to do?"
            ))
            .size(12)
            .style(dialog_muted_text_style),
            iced::widget::Space::new().height(4),
            text(crate::tf!(
                "Number of block references in the drawing: {}",
                block_references.unwrap_or(0)
            ))
            .size(12)
            .style(dialog_muted_text_style),
        ]
    } else {
        column![
            text(name.to_owned()).size(14),
            iced::widget::Space::new().height(4),
            text(crate::tr!("modal", "unsaved-save-prompt"))
                .size(12)
                .style(dialog_muted_text_style),
        ]
    };
    container(
        column![
            prompt,
            iced::widget::Space::new().height(20),
            row![
                dialog_button(
                    if block_edit {
                        t!("Save the changes")
                    } else {
                        format!("{} (S)", t!("Save")).into()
                    },
                    crate::ui::style::form::on_enter(if block_edit {
                        Message::BlockEdit(BlockEditMsg::ChangesSave)
                    } else {
                        Message::UnsavedDialog(UnsavedDialogMsg::Save)
                    }),
                    crate::ui::style::form::accent_button
                ),
                iced::widget::Space::new().width(8),
                dialog_button(
                    if block_edit {
                        t!("Discard the changes")
                    } else {
                        format!("{} (N)", t!("Don't Save")).into()
                    },
                    if block_edit {
                        Message::BlockEdit(BlockEditMsg::ChangesDiscard)
                    } else {
                        Message::UnsavedDialog(UnsavedDialogMsg::Discard)
                    },
                    crate::ui::style::form::neutral_button
                ),
                iced::widget::Space::new().width(8),
                dialog_button(
                    if block_edit {
                        t!("Cancel")
                    } else {
                        format!("{} (C)", t!("Cancel")).into()
                    },
                    if block_edit {
                        Message::BlockEdit(BlockEditMsg::ChangesCancel)
                    } else {
                        Message::UnsavedDialog(UnsavedDialogMsg::Cancel)
                    },
                    crate::ui::style::form::neutral_button
                ),
            ],
        ]
        .spacing(0),
    )
    .style(dialog_body_style)
    .center_x(sizing.width)
    .center_y(sizing.height)
    .padding([24, 28])
    .into()
}

/// Web crash-recovery prompt: an autosave snapshot of `name` is newer than
/// the drawing's last save. Restore opens it as a recovered tab; Discard
/// deletes the snapshot. With more than one snapshot still pending, "Restore
/// all" puts the whole remaining list through the same guarded open queue.
/// When the crashed session left a tab list behind, a muted line says how
/// much it had open. Mirrors the unsaved-changes dialog's layout.
#[cfg(target_arch = "wasm32")]
fn autosave_restore_dialog_window(
    name: &str,
    pending: usize,
    session_drawings: Option<usize>,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'static, Message> {
    let mut body = column![text(crate::tf!(
        "\"{name}\" has an autosave copy newer than the last save."
    ))
    .size(14)]
    .spacing(0);
    if let Some(count) = session_drawings {
        body = body.push(iced::widget::Space::new().height(4)).push(
            text(crate::tf!(
                "Session had {count} open drawing(s).",
                count = count
            ))
            .size(12)
            .style(dialog_muted_text_style),
        );
    }
    body = body
        .push(iced::widget::Space::new().height(4))
        .push(
            text(t!("Restore it as a recovered tab, or discard the copy."))
                .size(12)
                .style(dialog_muted_text_style),
        )
        .push(iced::widget::Space::new().height(20));
    let mut buttons = row![dialog_button(
        t!("Restore"),
        crate::ui::style::form::on_enter(Message::Web(WebMsg::AutosaveRestore)),
        button::primary
    )];
    // Only worth its width once there is a batch to take in one click.
    if pending > 1 {
        buttons = buttons
            .push(iced::widget::Space::new().width(8))
            .push(dialog_button(
                t!("Restore all"),
                Message::Web(WebMsg::AutosaveRestoreAll),
                button::secondary,
            ));
    }
    buttons = buttons
        .push(iced::widget::Space::new().width(8))
        .push(dialog_button(
            t!("Discard"),
            Message::Web(WebMsg::AutosaveDiscard),
            button::danger,
        ));
    body = body.push(buttons);
    container(body)
        .style(dialog_body_style)
        .center_x(sizing.width)
        .center_y(sizing.height)
        .padding([24, 28])
        .into()
}

#[cfg(not(target_arch = "wasm32"))]
fn file_in_use_dialog_window(
    path: &str,
    error: &str,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'static, Message> {
    let file_name = std::path::Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| t!("Drawing").into_owned());
    let heading = t!(
        "\"%{file_name}\" could not be saved.",
        file_name = file_name
    );
    let path_line = t!("Path: %{path}", path = path);
    let details = t!("Details: %{error}", error = error);

    container(
        column![
            text(heading).size(14),
            Space::new().height(8),
            text(t!(
                "The file is open or being used by another application. Close it there and retry, or save this drawing under a different name."
            ))
            .size(13)
            .width(Fit),
            Space::new().height(12),
            text(path_line).size(11).style(dialog_muted_text_style).width(Fit),
            Space::new().height(4),
            text(details).size(11).style(dialog_muted_text_style).width(Fit),
            Space::new().height(18),
            row![
                dialog_button(
                    t!("Retry"),
                    crate::ui::style::form::on_enter(Message::Save(SaveMsg::FileInUseRetry)),
                    button::primary
                ),
                Space::new().width(8),
                dialog_button(
                    t!("Save As"),
                    Message::Save(SaveMsg::FileInUseSaveAs),
                    button::secondary
                ),
                Space::new().width(8),
                dialog_button(
                    t!("Cancel"),
                    Message::Save(SaveMsg::FileInUseCancel),
                    button::secondary
                ),
            ],
        ]
        .spacing(0),
    )
    .style(dialog_body_style)
    .padding([18, 20])
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

#[cfg(not(target_arch = "wasm32"))]
fn external_change_dialog_window(
    path: &str,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'static, Message> {
    let file_name = std::path::Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| t!("Drawing").into_owned());
    let heading = t!(
        "\"%{file_name}\" was changed by another application.",
        file_name = file_name
    );
    let path_line = t!("Path: %{path}", path = path);

    container(
        column![
            text(heading).size(14),
            Space::new().height(8),
            text(t!(
                "Saving now could destroy those external changes. Reload the disk copy, save your local work elsewhere, or explicitly overwrite it."
            ))
            .size(13)
            .width(Fit),
            Space::new().height(12),
            text(path_line).size(11).style(dialog_muted_text_style).width(Fit),
            Space::new().height(18),
            row![
                dialog_button(
                    t!("Reload from Disk"),
                    Message::ExternalChange(ExternalChangeMsg::Reload),
                    button::primary
                ),
                Space::new().width(8),
                dialog_button(
                    t!("Save As"),
                    Message::ExternalChange(ExternalChangeMsg::SaveAs),
                    button::secondary
                ),
                Space::new().width(8),
                dialog_button(
                    t!("Overwrite"),
                    Message::ExternalChange(ExternalChangeMsg::Overwrite),
                    button::danger
                ),
                Space::new().width(8),
                dialog_button(
                    t!("Cancel"),
                    Message::ExternalChange(ExternalChangeMsg::Cancel),
                    button::secondary
                ),
            ],
        ]
        .spacing(0),
    )
    .style(dialog_body_style)
    .padding([18, 20])
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

/// Warning shown before a lossy Save-As: the drawing carries unsupported
/// (AEC / application) objects that survive only as verbatim source-version
/// bytes, so saving to a different version or to DXF would drop them. Offers to
/// save in the source version (keep them) or proceed (drop them).
fn ifccad_alpha_dialog<'a>(
    losses: &'a [String],
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let mut body = column![text(crate::tr!("ifccad-ui", "alpha-body"))
        .size(13)
        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)]
    .spacing(8)
    .padding(iced::Padding {
        right: 14.0,
        bottom: 1.0,
        ..iced::Padding::ZERO
    });
    if !losses.is_empty() {
        body = body.push(text(crate::tr!("ifccad-ui", "conversion-title")).size(13));
        for line in
            ocs_save::grouped_save_warnings(losses.iter().map(|message| (None, message.as_str())))
        {
            body = body.push(
                text(format!("• {line}"))
                    .size(12)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
            );
        }
    }
    container(
        column![
            iced::widget::scrollable(body)
                .width(sizing.width)
                .height(sizing.height),
            Space::new().height(16),
            row![
                dialog_button(
                    t!("Save"),
                    Message::SaveWarning(SaveWarningMsg::IfccadAlphaProceed),
                    button::warning
                ),
                Space::new().width(8),
                dialog_button(t!("Cancel"), Message::CloseModal, button::secondary),
            ],
        ]
        .width(sizing.width)
        .height(sizing.height),
    )
    .style(dialog_body_style)
    .padding([20, 24])
    .into()
}

fn conversion_loss_dialog_window<'a>(
    losses: &'a [String],
    target: &str,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let body_text = t!(
        "Saving as \"%{target}\" cannot keep the following, so it will be lost:",
        target = target,
    );
    // Leave room for the scrollbar and its rounded scroll offset at the end.
    let mut lines = column![].spacing(4).padding(iced::Padding {
        right: 14.0,
        bottom: 1.0,
        ..iced::Padding::ZERO
    });
    for line in
        ocs_save::grouped_save_warnings(losses.iter().map(|message| (None, message.as_str())))
    {
        lines = lines.push(
            text(format!("• {line}"))
                .size(12)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
        );
    }

    container(
        column![
            text(body_text).size(13),
            Space::new().height(8),
            iced::widget::scrollable(lines)
                .width(sizing.width)
                .height(sizing.height),
            iced::widget::Space::new().height(20),
            row![
                dialog_button(
                    t!("Save"),
                    Message::SaveWarning(SaveWarningMsg::ConversionLossProceed),
                    button::warning
                ),
                iced::widget::Space::new().width(8),
                dialog_button(t!("Back"), Message::SaveWarning(SaveWarningMsg::ConversionLossBack), button::secondary),
            ],
        ]
        .spacing(0)
        .width(sizing.width)
        .height(sizing.height),
    )
    .style(dialog_body_style)
    .center_x(sizing.width)
    .center_y(sizing.height)
    .padding([24, 28])
    .into()
}

fn aec_drop_dialog_window(
    count: usize,
    target: &str,
    src_version: &str,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'static, Message> {
    let body_text = t!(
        "This drawing contains %{count} AEC/Civil objects that \"%{target}\" cannot store, so they will not be saved.\n\nTo keep them, save in the source version (%{src_version}).",
        count = count,
        target = target,
        src_version = src_version,
    );

    container(
        column![
            text(body_text).size(13),
            iced::widget::Space::new().height(20),
            row![
                dialog_button(
                    t!("Save in source version"),
                    crate::ui::style::form::on_enter(Message::SaveWarning(
                        SaveWarningMsg::AecDropSameVersion
                    )),
                    button::primary
                ),
                iced::widget::Space::new().width(8),
                dialog_button(t!("Save"), Message::SaveWarning(SaveWarningMsg::AecDropProceed), button::warning),
                iced::widget::Space::new().width(8),
                dialog_button(t!("Back"), Message::SaveWarning(SaveWarningMsg::AecDropBack), button::secondary),
            ],
        ]
        .spacing(0),
    )
    .style(dialog_body_style)
    .center_x(sizing.width)
    .center_y(sizing.height)
    .padding([24, 28])
    .into()
}

/// Confirmation shown when the chosen Save-As filename already exists in the
/// target folder. "Replace" overwrites; "Cancel" returns to the Save dialog.
/// Confirm deleting layer(s) that still have objects on them. "Delete Objects"
/// erases them and removes the layers; "Cancel" leaves everything.
fn layer_delete_warning_window(
    names: &[String],
    count: usize,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'static, Message> {
    let obj = if count == 1 {
        t!("object")
    } else {
        t!("objects")
    };
    let has = if names.len() == 1 {
        t!("has")
    } else {
        t!("hold")
    };
    let those = if count == 1 {
        t!("that object")
    } else {
        t!("those objects")
    };
    let subject = if names.len() == 1 {
        t!("Layer \"%{name}\"", name = names[0]).into_owned()
    } else {
        t!("%{count} selected layers", count = names.len()).into_owned()
    };
    let body_text = t!(
        "%{subject} still %{has} %{count} %{obj}.\n\nDeleting will also remove %{those} from the drawing. Continue?",
        subject = subject,
        has = has,
        count = count,
        obj = obj,
        those = those,
    );

    container(
        column![
            text(body_text).size(13),
            iced::widget::Space::new().height(20),
            row![
                dialog_button(
                    t!("Delete Objects"),
                    Message::Layer(LayerMsg::DeleteConfirm),
                    button::danger
                ),
                iced::widget::Space::new().width(8),
                dialog_button(t!("Cancel"), Message::CloseModal, button::secondary),
            ],
        ]
        .spacing(0),
    )
    .style(dialog_body_style)
    .center_x(sizing.width)
    .center_y(sizing.height)
    .padding([24, 28])
    .into()
}

/// What the graphics verdict means and what usually fixes it. Two
/// situations share the dialog — a software rasterizer (slow, but drawing)
/// and no renderer at all (a blank viewport) — and the remedy hint is per
/// platform. "OK" closes it for this session; the status-bar pill brings it
/// back. "Don't show again" silences this verdict only, so a different
/// failure on the same machine still prompts.
fn gpu_warning_window(
    status: &crate::scene::pipeline::GpuStatus,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'static, Message> {
    use crate::scene::pipeline::GpuStatus;
    let (headline, consequences) = match status {
        GpuStatus::Software(adapter) => (
            crate::tr!("gpu", "software-headline", adapter = adapter.name.clone()),
            Some(crate::tr!("gpu", "software-consequences")),
        ),
        _ => (crate::tr!("gpu", "no-renderer-headline"), None),
    };
    let mut body = column![text(headline).size(13)].spacing(8);
    if let Some(consequences) = consequences {
        body = body.push(text(consequences).size(13));
    }
    body = body.push(
        text(crate::app::startup::gpu_platform_hint())
            .size(13)
            .style(dialog_muted_text_style),
    );

    container(
        column![
            body,
            Space::new().height(20),
            row![
                dialog_button(
                    t!("OK"),
                    crate::ui::style::form::on_enter(Message::CloseModal),
                    button::primary
                ),
                Space::new().width(8),
                dialog_button(
                    crate::tr!("gpu", "silence"),
                    Message::About(AboutMsg::GpuWarningSilence),
                    button::secondary
                ),
            ],
        ]
        .spacing(0),
    )
    .style(dialog_body_style)
    .center_x(sizing.width)
    .center_y(sizing.height)
    .padding([24, 28])
    .into()
}

fn donation_dialog_window(sizing: crate::ui::modal::ModalSizing) -> Element<'static, Message> {
    container(
        column![
            text(crate::tr!("donation", "heading")).size(18),
            row![
                text(crate::tr!("donation", "body")).size(14).width(Fill),
                crate::ui::icons::themed(crate::ui::icons::HEART, 52.0),
            ]
            .spacing(20)
            .align_y(iced::Center),
            row![
                Space::new().width(Fill),
                dialog_button(
                    crate::tr!("start", "donate"),
                    Message::About(AboutMsg::DonationPromptDonate),
                    button::primary,
                ),
                dialog_button(
                    crate::tr!("donation", "decline"),
                    Message::CloseModal,
                    button::secondary,
                ),
            ]
            .spacing(8)
            .align_y(iced::Center),
        ]
        .spacing(18)
        .width(sizing.width),
    )
    .style(dialog_body_style)
    .padding([24, 28])
    .into()
}

/// One-time default application prompt.
fn default_assoc_dialog_window(sizing: crate::ui::modal::ModalSizing) -> Element<'static, Message> {
    container(
        column![
            text(t!("Make Open CAD Studio your default CAD app?"))
                .size(15),
            iced::widget::Space::new().height(10),
            text(t!("Open .dwg and .dxf drawings in Open CAD Studio by default. You can change this later in your system settings."))
                .size(12)
                .style(dialog_muted_text_style),
            iced::widget::Space::new().height(22),
            row![
                iced::widget::Space::new().width(Fit),
                dialog_button(t!("Not now"), Message::FileAssociation(FileAssociationMsg::No), button::secondary),
                iced::widget::Space::new().width(8),
                dialog_button(
                    t!("Yes, set as default"),
                    Message::FileAssociation(FileAssociationMsg::Yes),
                    button::primary
                ),
            ]
            .align_y(iced::Center),
        ]
        .spacing(0),
    )
    .style(dialog_body_style)
    .center_x(sizing.width)
    .center_y(sizing.height)
    .padding([24, 28])
    .into()
}

/// Select Linetype rows of the table style window: ByLayer, ByBlock and
/// the drawing's linetypes.
fn table_style_linetype_rows(
    doc: &document::Document,
) -> Vec<crate::ui::style::mleaderstyle::LinetypeRow> {
    use crate::ui::style::mleaderstyle::LinetypeRow;
    let mut rows: Vec<LinetypeRow> = ["ByLayer", "ByBlock"]
        .into_iter()
        .map(|name| LinetypeRow {
            name: name.into(),
            description: String::new(),
            pattern: Vec::new(),
        })
        .collect();
    rows.extend(
        doc.line_types
            .iter()
            .filter(|lt| {
                !lt.name.eq_ignore_ascii_case("ByLayer") && !lt.name.eq_ignore_ascii_case("ByBlock")
            })
            .map(|lt| LinetypeRow {
                name: lt.name.clone(),
                description: lt.description.clone(),
                pattern: lt.elements.iter().map(|e| e.length).collect(),
            }),
    );
    rows
}
