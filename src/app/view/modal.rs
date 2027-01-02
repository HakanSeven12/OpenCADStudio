//! The dialogs: which one shows, its title bar and how its content is sized.

use crate::app::{Message, OpenCADStudio};
use iced::widget::button;
use iced::{Element, Theme};
use std::borrow::Cow;

mod annotation;
mod blocks;
mod civil;
mod customize;
mod drawing;
mod imports;
mod parcels;
mod program;
mod prompts;
mod sheets;
mod styles;

/// The dialogs by feature: each family has its titles and contents in one file.
enum DialogFamily {
    Civil,
    Parcel,
    Style,
    Block,
    Import,
    Annotation,
    Prompt,
    LayerSheet,
    Drawing,
    Program,
}

impl DialogFamily {
    fn of(kind: crate::app::ModalKind) -> Self {
        use crate::app::ModalKind as K;
        match kind {
            K::ConformSurface | K::SurfaceElevations | K::ShrinkWrap | K::CompositeSurface
            | K::CutFillMap | K::SurfaceOffset | K::ExtendGrade | K::AlignmentReport
            | K::ChangeElevation | K::CorridorProperties | K::CorridorSection | K::SectionSheets
            | K::SectionVolumes | K::ConformString | K::McExport | K::ConformPoint
            | K::ConformDrainage | K::PartsList | K::PlanSheets | K::SurfaceDetail
            | K::SurfaceList | K::CreateSurface | K::CorridorSurfaces | K::CropSurface => Self::Civil,
            K::GradingGroupSelect | K::Grading | K::ParcelCreate | K::ParcelRow | K::ParcelMisc
            | K::FeatureLineCreate | K::FeatureLineList | K::FeatureLineCorridor
            | K::CorridorPoints | K::PointBlocks | K::BlockDuplicate | K::DuplicatePoint
            | K::PointSettings | K::PointGroup | K::TraverseSettings | K::TraverseUnsaved
            | K::TraverseNotice | K::TraverseAdjust | K::TraverseAdjustSettings => Self::Parcel,
            K::StyleImport | K::ArchStyles | K::ScaleManager | K::AnnoObjectScale | K::Plotstyle | K::TextStyle
            | K::LinetypeManager | K::MlStyle | K::TableStyle | K::MLeaderStyle | K::DimStyle
            | K::PointStyle | K::VisualStyles => Self::Style,
            K::BlockEditorSettings | K::BlockCycleOrder | K::BlockDefinition | K::BlockEditPicker
            | K::BlockLookup | K::BlockPropertiesTable | K::BlockVisibility | K::BlockSaveAs
            | K::WriteBlock | K::AttDef | K::InsertAttributes | K::AttMan | K::AttDefEdit
            | K::AttributeEditor | K::RefEdit | K::XrefAttach => Self::Block,
            K::PdfAttach | K::PointCloudAttach | K::PointCloudColorMap | K::PcSection
            | K::ImageAdjust | K::PdfShxSettings | K::PdfPassword | K::UnderlayLayers
            | K::PdfImportSettings | K::PdfImportFile | K::ImportFile | K::TdsImport
            | K::TdsMaterial | K::TdsMissingMap | K::IfcPlan | K::DgnImport => Self::Import,
            #[cfg(not(target_arch = "wasm32"))]
            K::DocxDrop | K::SpreadsheetDrop => Self::Import,
            K::DimInspect | K::TableCellBorders | K::TableCellContents | K::TableCellBlock
            | K::TableCellWarning | K::TableCellEntry | K::TableCellFormat | K::MTextDialog
            | K::AnnotationScalePrompt | K::Spell | K::Txt2MtxtSettings | K::MatchPropSettings
            | K::Field | K::GeometricTolerance | K::InsertTable | K::DataLinkManager
            | K::DataExtraction | K::DataExtractionUnsaved | K::ExtractionOutdated
            | K::HatchBoundaryWarning | K::Hyperlink => Self::Annotation,
            K::PluginConsent | K::UpdateNotice | K::AssocPrompt | K::DonationPrompt
            | K::GpuWarning | K::AecDropWarning | K::ConversionLoss | K::IfccadAlphaWarning
            | K::LayerDeleteWarning | K::Unsaved | K::BlockEditChanges | K::SaveDialog
            | K::ServerPrompt | K::CuiLisp | K::MissingFonts | K::Recovery | K::DrawingRecovery
            | K::RecoveryPrompt => Self::Prompt,
            #[cfg(not(target_arch = "wasm32"))]
            K::FileInUse | K::ExternalChange => Self::Prompt,
            #[cfg(target_arch = "wasm32")]
            K::AutosaveRestore => Self::Prompt,
            K::LayerImport | K::LayerTranslator | K::LayerStateManager | K::LayerStateEditor
            | K::Plot | K::PlotPreview | K::PrintAll | K::MultiPlot | K::LayoutManager
            | K::SheetSet => Self::LayerSheet,
            K::Filter | K::QuickSelect | K::SelectSimilarSettings | K::CountInvalidArea
            | K::NamedParameters | K::ArrayClassic | K::Overkill | K::GeometryCleanupSettings
            | K::FindReplace | K::DrawingUnits | K::DrawingProperties | K::GeographicLocation
            | K::ViewTemplates | K::ViewBackground | K::ReviewNote | K::Purge | K::Rename => Self::Drawing,
            K::About | K::XrefHelp | K::Options | K::DraftingSettings | K::AutoConstrainSettings
            | K::PluginManager | K::PluginDialog | K::Cui => Self::Program,
        }
    }
}

impl OpenCADStudio {
    /// Title shown in the active modal's title bar. Keep in sync with the
    /// [`Self::modal_content`] dispatch.
    pub(super) fn modal_title(&self) -> String {
        self.active_modal
            .map(|kind| self.modal_title_for(kind))
            .unwrap_or_default()
    }

    /// Title of dialog `kind`'s title bar (or of its own window).
    pub(crate) fn modal_title_for(&self, kind: crate::app::ModalKind) -> String {
        match DialogFamily::of(kind) {
            DialogFamily::Civil => self.civil_dialog_title(kind),
            DialogFamily::Parcel => self.parcel_dialog_title(kind),
            DialogFamily::Style => self.style_dialog_title(kind),
            DialogFamily::Block => self.block_dialog_title(kind),
            DialogFamily::Import => self.import_dialog_title(kind),
            DialogFamily::Annotation => self.annotation_dialog_title(kind),
            DialogFamily::Prompt => self.prompt_dialog_title(kind),
            DialogFamily::LayerSheet => self.layer_sheet_dialog_title(kind),
            DialogFamily::Drawing => self.drawing_dialog_title(kind),
            DialogFamily::Program => self.program_dialog_title(kind),
        }
    }

    pub(super) fn plot_modal_content<'s>(&'s self, extra: iced::Vector) -> Element<'s, Message> {
        let layouts = self.page_setup_layouts();
        sized_flow(extra, 940, 690, |flow| {
            crate::ui::window::plot::view_window(
                &self.plot_ui.plot_dialog,
                self.print_all.print_all_options,
                &layouts,
                flow,
            )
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
        kind: crate::app::ModalKind,
    ) -> Option<Message> {
        crate::ui::style::form::enter_answer(|| self.modal_content_for(kind, iced::Vector::ZERO))
    }

    /// What Escape sends in dialog `kind`: the cancel of the question or
    /// short form open in it (`form::on_escape_first`), as the dialog shows
    /// it now. `None`: Escape closes the dialog.
    pub(in crate::app) fn dialog_escape_answer(
        &self,
        kind: crate::app::ModalKind,
    ) -> Option<Message> {
        crate::ui::style::form::escape_answer(|| self.modal_content_for(kind, iced::Vector::ZERO))
    }

    /// Dialog `kind`'s content, `ex` past its natural size: the active modal,
    /// an open tool's frame, or a window of its own.
    pub(crate) fn modal_content_for<'s>(
        &'s self,
        kind: crate::app::ModalKind,
        ex: iced::Vector,
    ) -> Option<Element<'s, Message>> {
        match DialogFamily::of(kind) {
            DialogFamily::Civil => self.civil_dialog_content(kind, ex),
            DialogFamily::Parcel => self.parcel_dialog_content(kind, ex),
            DialogFamily::Style => self.style_dialog_content(kind, ex),
            DialogFamily::Block => self.block_dialog_content(kind, ex),
            DialogFamily::Import => self.import_dialog_content(kind, ex),
            DialogFamily::Annotation => self.annotation_dialog_content(kind, ex),
            DialogFamily::Prompt => self.prompt_dialog_content(kind, ex),
            DialogFamily::LayerSheet => self.layer_sheet_dialog_content(kind, ex),
            DialogFamily::Drawing => self.drawing_dialog_content(kind, ex),
            DialogFamily::Program => self.program_dialog_content(kind, ex),
        }
    }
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
