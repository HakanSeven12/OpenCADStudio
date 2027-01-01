//! Plot / Print dialog — a full plot setup surface rendered as an in-canvas
//! modal (Plan B). Bundles printer choice, paper, scale, offset, plot style,
//! quality and output options into one dialog; on commit it either sends the
//! current layout to a system printer (with the chosen options) or writes a
//! PDF. Styled to match the other OCS dialogs (dark pills + fields).
//! The web build has no system printers, so PDF is the only output it
//! offers — and its default.

use crate::ui::message::Message;
use crate::io::paper_catalog::{self, CustomPaper, Margins, PaperSize, PaperUnits};
use crate::output::plot_device::PrinterCapabilities;
use crate::ui::style::common::muted_style;
use crate::ui::style::form;
use crate::ui::style::form::{hdivider, vseparator as vsep};
use crate::{t, tf};
use iced::widget::{
    Row, Space, button, checkbox, column, container, mouse_area, row, scrollable, text, text_input,
};
use iced::{Background, Border, Element, Fit, Length, Theme};
use std::borrow::Cow;
use std::fmt;

/// Sentinel entries in the printer dropdown (not real printer names).
pub const OUT_DEFAULT: &str = "System default printer";
pub const OUT_PDF: &str = "Save to PDF file…";
pub const OUT_SVG: &str = "Save to SVG file…";
pub const OUT_DWF: &str = "Save to DWF file…";
/// Raster file output (PNG, JPEG, BMP, TIFF by the chosen extension).
pub const OUT_IMAGE: &str = "Save to image file…";

/// Top-of-list entries: no page setup (defaults + PDF), and the last-used
/// settings captured when the dialog opened.
pub const SETUP_NONE: &str = "<none>";
pub const SETUP_PREV: &str = "<previous>";
pub const STYLE_NONE: &str = "<none>";

/// A plot dropdown value keeps its persisted/raw value separate from the
/// localized label shown by Iced. Printer names, scale names, paper sizes, and
/// style-table file names remain verbatim; built-in choices use the catalog.
/// A paper choice keeps the canonical media name as its value and shows the
/// sheet's human name with its dimensions.
#[derive(Clone, Debug, Eq, PartialEq)]
struct PlotChoice {
    raw: String,
    localized: bool,
    /// Display text when it differs from `raw` (paper sizes).
    display: Option<String>,
}

impl PlotChoice {
    fn raw(value: impl Into<String>) -> Self {
        Self {
            raw: value.into(),
            localized: false,
            display: None,
        }
    }

    fn localized(value: impl Into<String>) -> Self {
        Self {
            raw: value.into(),
            localized: true,
            display: None,
        }
    }

    fn paper(paper: &PaperSize) -> Self {
        Self {
            raw: paper.canonical.to_string(),
            localized: false,
            display: Some(paper.display()),
        }
    }
}

impl fmt::Display for PlotChoice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(display) = &self.display {
            formatter.write_str(display)
        } else if self.localized {
            if let Some(name) = self.raw.strip_prefix("View: ") {
                formatter.write_str(crate::tf!("View: {name}").as_ref())
            } else {
                formatter.write_str(crate::i18n::translate(&self.raw).as_ref())
            }
        } else {
            formatter.write_str(&self.raw)
        }
    }
}


/// Plotting, the plot style panel and the drawing exports: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum PlotMsg {
    // ── Plot / Export ─────────────────────────────────────────────────────
    /// Show the SVG save-file dialog and trigger export.
    Export,
    /// The same export with the save dialog proposing a DWF file.
    ExportDwf,
    /// Callback after the user picks (or cancels) the export path.
    ExportPath(Option<std::path::PathBuf>),
    /// Export the pending model-space plot window (from PLOTWINDOW) to PDF.
    WindowExport,
    /// Callback after the user picks (or cancels) the window-export path.
    WindowExportPath(Option<std::path::PathBuf>),
    /// Open the full Plot / Print dialog (seeds state from the layout).
    DialogOpen,
    /// An edit inside the Plot / Print dialog.
    Dlg(PlotDlgMsg),
    // ── Plot Style Table ─────────────────────────────────────────────────
    /// Open file dialog to load a CTB/STB plot style table.
    StyleLoad,
    /// Callback when the user picks (or cancels) a CTB/STB file.
    /// The Load… picker finished: a table, nothing (cancelled), or why the
    /// file could not be read.
    StyleLoaded(
        u64,
        String,
        Result<Option<Box<crate::io::plot_style::PickedPlotStyle>>, String>,
    ),
    /// Clear the active plot style table.
    StyleClear,
    /// Open/close the Plot Style panel.
    StylePanelOpen,
    #[allow(dead_code)]
    StylePanelClose,
    /// Select an ACI entry in the panel.
    StylePanelSelectAci(u8),
    /// The panel's ACI list was scrolled.
    StyleListScrolled(crate::ui::list_keys::ListView),
    /// Select a style of a named (STB) table in the panel.
    StylePanelSelectNamed(String),
    /// The name typed for a new named style.
    StylePanelNewNameBuf(String),
    /// Add a named style with the typed name, a copy of Normal.
    StylePanelAddNamed,
    /// Delete the selected named style.
    StylePanelDeleteNamed,
    /// Edit one property of the selected style.
    StylePanelEntryEdit(crate::ui::style::plotstyle::PlotStyleEdit),
    /// Edit buffers changed.
    StylePanelColorBuf(String),
    StylePanelLwBuf(String),
    StylePanelLwSet(u8),
    StylePanelScreenBuf(String),
    /// Apply current edit buffers to the selected ACI entry.
    StylePanelApply,
    /// Save the modified table directly over the currently edited CTB.
    StylePanelSaveDirect,
    /// Save the modified table under a chosen name/path.
    StylePanelSave,
    /// Save callback.
    StylePanelSavePath(Option<std::path::PathBuf>),
}

#[cfg(test)]
mod tests {
    use super::{CustomPaperDraft, CustomPaperError, PlotChoice, PlotDialogState};
    use crate::io::paper_catalog::{Margins, PaperUnits, resolve};

    #[test]
    fn non_scaling_stroke_defaults_off_and_copies_with_plot_preferences() {
        let mut source = PlotDialogState::default();
        assert!(!source.non_scaling_stroke);
        source.non_scaling_stroke = true;
        let mut restored = PlotDialogState::default();
        restored.copy_settings_from(&source);
        assert!(restored.non_scaling_stroke);
    }

    #[test]
    fn custom_sheet_draft_validates_and_builds() {
        let mut draft = CustomPaperDraft {
            name: "  Roll 24  ".into(),
            width: "1500".into(),
            height: "609,6".into(),
            inches: false,
            margins: ["5".into(), "17".into(), "".into(), "abc".into()],
            error: None,
        };
        let custom = draft.build().expect("valid sheet");
        assert_eq!(custom.name, "Roll 24");
        assert_eq!((custom.width, custom.height), (1500.0, 609.6));
        assert_eq!(custom.units, PaperUnits::Millimeters);
        // Blank or unparsable margins mean no margin, never a refusal.
        assert_eq!(
            custom.margins,
            Margins {
                left: 5.0,
                bottom: 17.0,
                right: 0.0,
                top: 0.0
            }
        );
        assert_eq!(custom.canonical(), "Roll_24_(609.60_x_1500.00_MM)");
        draft.width = "0".into();
        assert_eq!(draft.build().unwrap_err(), CustomPaperError::Size);
        draft.width = "x".into();
        assert_eq!(draft.build().unwrap_err(), CustomPaperError::Size);
    }

    #[test]
    fn custom_sheet_draft_seeds_from_a_sheet_in_its_own_unit() {
        let arch_d = resolve("ARCH_D_(24.00_x_36.00_Inches)").unwrap();
        let draft = CustomPaperDraft::from_paper(&arch_d, Margins::uniform(6.35));
        assert_eq!(draft.name, "ARCH D");
        assert_eq!((draft.width.as_str(), draft.height.as_str()), ("24", "36"));
        assert!(draft.inches);
        assert_eq!(draft.margins, ["0.25", "0.25", "0.25", "0.25"]);
        let a4 = resolve("ISO_A4_(210.00_x_297.00_MM)").unwrap();
        let draft = CustomPaperDraft::from_paper(
            &a4,
            Margins {
                left: 5.0,
                bottom: 17.0,
                right: 6.0,
                top: 18.0,
            },
        );
        assert!(!draft.inches);
        assert_eq!(draft.margins, ["5", "17", "6", "18"]);
    }

    #[test]
    fn text_as_outlines_defaults_off_and_copies_with_plot_preferences() {
        let mut source = PlotDialogState::default();
        assert!(!source.text_as_outlines);
        source.text_as_outlines = true;
        let mut restored = PlotDialogState::default();
        restored.copy_settings_from(&source);
        assert!(restored.text_as_outlines);
    }

    #[test]
    fn geopdf_defaults_off_and_copies_with_plot_preferences() {
        let mut source = PlotDialogState::default();
        assert!(!source.geopdf);
        source.geopdf = true;
        let mut restored = PlotDialogState::default();
        restored.copy_settings_from(&source);
        assert!(restored.geopdf);
    }

    #[test]
    fn named_view_display_preserves_the_saved_plot_area() {
        let name = "Plan: north";
        let choice = PlotChoice::localized(format!("View: {name}"));
        assert_eq!(choice.to_string(), crate::tf!("View: {name}").as_ref());
        assert_eq!(choice.raw.strip_prefix("View: "), Some(name));
        assert_eq!(
            PlotChoice::raw("View: PDF printer").to_string(),
            "View: PDF printer"
        );
    }
}

/// One of the many boolean plot options (folded into a single message so the
/// dialog needn't carry a variant per checkbox).
#[derive(Debug, Clone, Copy)]
pub enum PlotFlag {
    Background,
    MergeLines,
    FitToPaper,
    Center,
    ScaleLw,
    PlotStyles,
    DisplayStyles,
    UpsideDown,
    Lineweights,
    Transparency,
    PaperspaceLast,
    /// Shaded viewports plot their solids' visible edges as vectors over
    /// their raster.
    VectorEdges,
    Stamp,
    /// SVG only: emit glyph paths instead of visible font-dependent text.
    TextAsOutlines,
    /// SVG only: preserve stroke widths under subsequent SVG transforms.
    NonScalingStroke,
    /// SVG only: tag each drawn item with its drawing layer (`data-layer`),
    /// letting SVG consumers toggle layers dynamically.
    LayerAttributes,
    PdfLayers,
    /// PDF file only: register an orthographic model-space plot frame in ISO
    /// GeoPDF metadata. Never affects preview or ordinary printing.
    GeoPdf,
    /// Hidden-line removal for paper-space objects (the page setup's
    /// "plot hidden" flag).
    HidePaperspace,
    /// Write the dialog into the layout when a plot is sent.
    SaveToLayout,
    /// Open the written file in the system viewer.
    OpenWhenDone,
    /// List only the user's own sheets in the paper size picker.
    OnlyCustomPapers,
}

/// The page setups of another drawing, offered for import (`PSETUPIN`).
#[derive(Debug, Clone, PartialEq)]
pub struct PageSetupImportDraft {
    /// The drawing they come from, as shown to the user.
    pub file: String,
    /// Each setup with whether it is ticked for import. The settings are
    /// carried along so the source file is read once.
    pub setups: Vec<(String, ocs_session::StoredPageSetup, bool)>,
    /// Why the file gave nothing, when it did not.
    pub error: Option<String>,
}

impl PageSetupImportDraft {
    pub fn selected(&self) -> impl Iterator<Item = (&str, &ocs_session::StoredPageSetup)> {
        self.setups
            .iter()
            .filter(|(_, _, on)| *on)
            .map(|(name, ps, _)| (name.as_str(), ps))
    }
}

/// Edits of the page-setup import chooser.
#[derive(Debug, Clone)]
pub enum PageSetupImportMsg {
    /// Ask for the drawing to import from.
    Pick,
    /// The drawing was read (or could not be): its name and page setups.
    Loaded(Result<(String, Vec<(String, ocs_session::StoredPageSetup)>), String>),
    /// Tick or untick one setup.
    Toggle(String),
    /// Tick or untick every setup.
    All(bool),
    /// Import the ticked setups and close the chooser.
    Apply,
    Cancel,
}

/// Every edit the Plot dialog can emit. Wrapped in `|v0| Message::Plot(PlotMsg::Dlg(v0))` so the
/// top-level match stays a single arm.
#[derive(Debug, Clone)]
pub enum PlotDlgMsg {
    Close,
    Commit,
    Preview,
    /// Plot Preview: back to the Plot dialog.
    PreviewClose,
    /// Plot Preview: plot the sheet shown.
    PreviewPlot,
    /// Plot Preview: fit the sheet back to the window after zooming.
    PreviewFit,
    PrinterProperties,
    /// The driver options of a printer arrived (or failed to), for the
    /// in-line properties editor; carries the printer's name so a late
    /// answer for a printer the user has since left is ignored.
    PrinterOptionsLoaded(
        String,
        Result<Vec<crate::output::print_to_printer::PrinterOption>, String>,
    ),
    /// One option of the properties editor was set to a choice keyword.
    PrinterOptionSet(String, String),
    /// Keep the editor's choices for the printer and close it.
    PrinterOptionsApply,
    /// Put every option back to the driver's default.
    PrinterOptionsReset,
    /// Close the editor without keeping its changes.
    PrinterOptionsCancel,
    Printer(String),
    /// A printer answered (or failed) the media query started when it was
    /// selected; carries the printer's name so a stale answer for a printer
    /// the user has since left is ignored.
    PrinterMedia(String, Option<std::sync::Arc<PrinterCapabilities>>),
    Paper(String),
    /// Edits of the inline "custom paper size" editor under the Size row.
    CustomPaper(CustomPaperMsg),
    Orientation(String),
    Area(String),
    Scale(String),
    /// The unit the page setup counts in (offsets, custom scale).
    PaperUnits(String),
    /// The paper side of the custom scale, in the page-setup unit.
    CustomScalePaper(String),
    /// The drawing side of the custom scale.
    CustomScaleDrawing(String),
    Quality(String),
    /// File plot output folder choice ("0" ask, "1" drawing, "2" PDF subfolder).
    OutputFolder(String),
    /// File plot naming choice ("0" drawing, "1" layout, "2" both).
    OutputName(String),
    RasterDpi(String),
    VectorDpi(String),
    Shade(String),
    Copies(String),
    OffsetX(String),
    OffsetY(String),
    Flag(PlotFlag),
    LoadStyle,
    SaveStyle,
    Style(String),
    PickWindow,
    // ── Named page-setup manager ─────────────────────────────────────────
    /// Pick a named page setup (loads its values into the editor).
    SelectSetup(String),
    /// Write the current editor values into the active layout.
    SetCurrent,
    /// Create a new named page setup from the current editor values.
    NewSetup,
    /// Duplicate the selected page setup.
    CopySetup,
    /// Begin an inline rename of the given page setup row.
    RenameStart(String),
    /// Import named page setups from another drawing (`PSETUPIN`).
    Import(PageSetupImportMsg),
    /// Delete the selected named page setup.
    DeleteSetup,
    /// Live edit of the new/rename name field.
    NameInput(String),
    /// Confirm the new/rename name.
    NameCommit,
    /// Cancel the new/rename name row.
    NameCancel,
}

/// Which side of the printable-margin row a value belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarginSide {
    Left,
    Bottom,
    Right,
    Top,
}

#[derive(Debug, Clone)]
pub enum CustomPaperMsg {
    /// Open the editor, seeded from the selected sheet.
    Open,
    Cancel,
    Name(String),
    Width(String),
    Height(String),
    /// Units picked from the dropdown, by their catalogue label.
    Units(String),
    Margin(MarginSide, String),
    /// Add (or replace) the sheet and select it.
    Add,
    /// Remove the selected user-defined sheet.
    Remove,
}

/// The inline custom-sheet editor's fields, kept as typed text so a half-typed
/// number does not snap to a value while editing. Everything is in the
/// draft's own units.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CustomPaperDraft {
    pub name: String,
    pub width: String,
    pub height: String,
    pub inches: bool,
    /// Left, bottom, right, top.
    pub margins: [String; 4],
    /// Why the last Add was refused, shown under the fields.
    pub error: Option<CustomPaperError>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomPaperError {
    /// Width or height is not a positive number.
    Size,
}

impl CustomPaperDraft {
    fn units(&self) -> PaperUnits {
        if self.inches {
            PaperUnits::Inches
        } else {
            PaperUnits::Millimeters
        }
    }

    /// Seed the editor from a sheet: its dimensions and unit, and the margins
    /// given (in millimetres) converted into that unit.
    pub fn from_paper(paper: &PaperSize, margins_mm: Margins) -> Self {
        let units = paper.units;
        let fmt = |v: f64| {
            let v = units.from_mm(v);
            if (v - v.round()).abs() < 1e-6 {
                format!("{}", v.round() as i64)
            } else {
                format!("{v:.2}")
            }
        };
        let dim = |v: f64| {
            if (v - v.round()).abs() < 1e-6 {
                format!("{}", v.round() as i64)
            } else {
                format!("{v:.2}")
            }
        };
        Self {
            name: paper.label.to_string(),
            width: dim(paper.width),
            height: dim(paper.height),
            inches: units == PaperUnits::Inches,
            margins: [
                fmt(margins_mm.left),
                fmt(margins_mm.bottom),
                fmt(margins_mm.right),
                fmt(margins_mm.top),
            ],
            error: None,
        }
    }

    /// The sheet the fields describe, or the reason they do not describe one.
    pub fn build(&self) -> Result<CustomPaper, CustomPaperError> {
        // A plain number is in the sheet's unit; a unit name converts.
        let number = |text: &str| self.units().read(text);
        let (Some(width), Some(height)) = (number(&self.width), number(&self.height)) else {
            return Err(CustomPaperError::Size);
        };
        if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
            return Err(CustomPaperError::Size);
        }
        let margin = |text: &str| {
            number(text)
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(0.0)
        };
        Ok(CustomPaper {
            name: self.name.trim().to_string(),
            width,
            height,
            units: self.units(),
            margins: Margins {
                left: margin(&self.margins[0]),
                bottom: margin(&self.margins[1]),
                right: margin(&self.margins[2]),
                top: margin(&self.margins[3]),
            },
        })
    }
}

/// The in-line printer-properties editor: the printer it belongs to, the
/// driver's options, and the choice currently shown for each.
#[derive(Debug, Clone, PartialEq)]
pub struct PrinterOptionsDraft {
    pub printer: String,
    /// `None` while the options are still being fetched.
    pub options: Option<Vec<crate::output::print_to_printer::PrinterOption>>,
    /// Current choice keyword per option key.
    pub choices: std::collections::BTreeMap<String, String>,
    /// Why the options could not be listed, when they could not.
    pub error: Option<String>,
}

impl PrinterOptionsDraft {
    /// The choices that differ from the driver's defaults — all a job needs
    /// to pass along.
    pub fn overrides(&self) -> std::collections::BTreeMap<String, String> {
        let Some(options) = &self.options else {
            return std::collections::BTreeMap::new();
        };
        options
            .iter()
            .filter_map(|option| {
                let choice = self.choices.get(&option.key)?;
                (choice != &option.default).then(|| (option.key.clone(), choice.clone()))
            })
            .collect()
    }
}

/// Transient state backing the Plot dialog. Seeded from the layout's plot
/// settings when the dialog opens; consumed on commit.
// The persisted fields form the "plot" section of the app config
// (`app::config`); `#[serde(skip)]` marks the runtime-only fields
// (discovered printers, live page/offset choices, name-entry state) so only the
// user's print preferences are written, matching the former plot.txt subset.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PlotDialogState {
    /// Printer names discovered on the system (via `lpstat`), never the
    /// sentinels.
    #[serde(skip)]
    pub printers: Vec<String>,
    /// Why the system gave no printer list (a stopped spooler, a failing
    /// print service), shown under the printer row so an empty list is
    /// never mistaken for "no printers".
    #[serde(skip)]
    pub printers_error: Option<String>,
    /// Name of the system default printer, shown next to the default entry.
    #[serde(skip)]
    pub default_printer: Option<String>,
    /// Sheets and printable areas the selected printer reported; `None`
    /// while unknown, when the platform cannot ask, or for PDF output.
    #[serde(skip)]
    pub printer_media: Option<std::sync::Arc<PrinterCapabilities>>,
    /// Sheets the user defined, offered for every device and remembered
    /// across sessions.
    pub custom_papers: Vec<CustomPaper>,
    /// The paper size picker lists only `custom_papers` (and the sheet
    /// already chosen), not the catalogue or the printer's sheets. Without
    /// any custom sheet the whole list shows.
    pub only_custom_papers: bool,
    /// The inline custom-sheet editor while it is open.
    #[serde(skip)]
    pub custom_editor: Option<CustomPaperDraft>,
    /// Driver options chosen per printer (`printer → key → choice`), the way
    /// a plotter configuration remembers its device settings; applied to
    /// every job sent to that printer and kept across sessions.
    pub driver_options:
        std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
    /// The in-line printer-properties editor while it is open.
    #[serde(skip)]
    pub printer_editor: Option<PrinterOptionsDraft>,
    /// The page-setup import chooser while it is open.
    #[serde(skip)]
    pub import_draft: Option<PageSetupImportDraft>,
    /// Open the Plot / Page Setup dialog whenever a new layout is created,
    /// the way a page-setup manager is expected to greet a new layout.
    pub page_setup_on_new_layout: bool,
    /// Chosen printer name, or `None` for the system default.
    pub printer: Option<String>,
    /// Output goes to a file instead of a printer.
    pub to_file: bool,
    /// A file plot opens in the system viewer once written.
    #[serde(default)]
    pub open_when_done: bool,
    /// Where a file plot goes: 0 ask, 1 the drawing's folder, 2 its `PDF`
    /// subfolder. The last two skip the save dialog.
    #[serde(default)]
    pub output_folder: u8,
    /// File name of a file plot: 0 drawing, 1 layout, 2 drawing-layout.
    #[serde(default)]
    pub output_name: u8,
    /// Raster image resolution in DPI; blank follows the quality setting.
    #[serde(default)]
    pub raster_dpi: String,
    /// Vector resolution in DPI; blank keeps full precision.
    #[serde(default)]
    pub vector_dpi: String,
    /// File output is SVG instead of PDF (only meaningful when `to_file`).
    /// Session state, like the printer choice: never written into the
    /// drawing's page setup, which only knows printers and PDF drivers.
    #[serde(default)]
    pub file_svg: bool,
    /// File output is DWF (the DWF6 ePlot device); wins over `file_svg`.
    #[serde(default)]
    pub file_dwf: bool,
    /// File output is a raster image (the PublishToWeb devices); wins over
    /// `file_svg` and `file_dwf`.
    #[serde(default)]
    pub file_image: bool,
    /// SVG-only text representation; an app preference, not a page-setup field.
    #[serde(default)]
    pub text_as_outlines: bool,
    pub layer_attributes: bool,
    /// PDF-only: each drawing layer becomes a PDF layer; off plots a flat PDF.
    pub pdf_layers: bool,
    /// PDF-only ISO geospatial metadata for an eligible model plot frame.
    #[serde(default)]
    pub geopdf: bool,
    pub paper: String,
    #[serde(skip)]
    pub paper_width_mm: f64,
    #[serde(skip)]
    pub paper_height_mm: f64,
    pub orientation: String,
    pub upside_down: bool,
    pub copies: String,
    pub area: String,
    /// The picked world-space plot window (x0, y0, x1, y1) backing
    /// `area == "Window"`. Persisted so reopening the dialog — or the app —
    /// keeps the same window instead of reporting an empty plot area.
    pub window: Option<(f64, f64, f64, f64)>,
    pub center: bool,
    /// Plot offsets in the page-setup unit (`paper_units`); the file keeps
    /// them in millimetres.
    pub offset_x: String,
    pub offset_y: String,
    /// The unit the page setup counts in. Only the offsets and the custom
    /// scale fields are shown in it; the paper space keeps its own unit
    /// because the stored scale is converted along with it.
    pub paper_units: PaperUnits,
    pub scale: String,
    /// The custom scale as `paper = drawing` in the page-setup unit — the
    /// same ratio the picker names, or the one typed here.
    #[serde(skip)]
    pub custom_scale_paper: String,
    #[serde(skip)]
    pub custom_scale_drawing: String,
    #[serde(default = "legacy_fit_to_paper_default")]
    pub fit_to_paper: bool,
    #[serde(skip)]
    pub scales: Vec<(String, f64)>,
    #[serde(skip)]
    pub plot_views: Vec<String>,
    pub scale_lw: bool,
    pub quality: String,
    pub shade: String,
    pub background: bool,
    pub merge_lines: bool,
    pub lineweights: bool,
    pub transparency: bool,
    pub paperspace_last: bool,
    /// A shaded viewport, which plots as a raster, also plots the visible
    /// edges of its solids as vectors over it, hidden by the depth of the
    /// same render. Off by default. An app preference, not a page-setup
    /// field.
    #[serde(default = "vector_edges_default")]
    pub vector_edges: bool,
    pub stamp: bool,
    /// What the plot stamp says and where it stands (PLOTSTAMP).
    #[serde(default)]
    pub stamp_setup: crate::output::plot_stamp::StampSetup,
    /// Hidden-line removal for paper-space objects.
    pub hide_paperspace: bool,
    /// SVG plots: keep stroke widths constant under downstream transforms
    /// (e.g. web-map layers); off by default, PDF and printing ignore it.
    #[serde(default)]
    pub non_scaling_stroke: bool,
    /// Sending a plot also writes the dialog into the layout, the way a
    /// page setup is expected to remember the last plot.
    pub save_to_layout: bool,
    /// `BACKGROUNDPLOT` bit 2: batch plots (PRINTALL / PUBLISH) run in the
    /// background; `background` is bit 1 for single plots.
    pub background_publish: bool,
    /// `PLOTOFFSET`: offsets count from the paper edge instead of the
    /// printable area's corner.
    pub plot_offset_from_edge: bool,
    /// `PAPERUPDATE`: 1 switches to the printer's default sheet when it does
    /// not support the page setup's, 0 keeps the sheet and warns.
    pub paper_update: u8,
    /// `PLOTROTMODE` (0–2): kept for page setups that read it; every
    /// rotation here turns the sheet about the page.
    pub plot_rot_mode: u8,
    /// `PLOTTRANSPARENCYOVERRIDE`: 0 never plots transparency, 1 follows
    /// the dialog, 2 always plots it.
    pub transparency_override: u8,
    /// Display name of the active plot style table ("" = none).
    pub style_name: String,
    pub apply_plot_styles: bool,
    pub show_plot_styles: bool,
    /// CTB file names discovered in the per-user plot styles folder.
    #[serde(skip)]
    pub plot_styles: Vec<String>,
    /// The selected setup references a style table that is not loaded.
    #[serde(skip)]
    pub style_missing: bool,
    /// Why the selected table could not be loaded, shown under the Table row.
    #[serde(skip)]
    pub style_error: Option<String>,
    /// Named page setups in the document (refreshed when the dialog opens).
    #[serde(skip)]
    pub page_setups: Vec<String>,
    /// Currently selected named page setup ("" = none / current layout).
    #[serde(skip)]
    pub selected_setup: String,
    /// When `Some`, a name-entry row is showing (for New / Rename).
    #[serde(skip)]
    pub name_input: Option<String>,
    /// `true` when `name_input` is renaming the selected setup, else creating.
    #[serde(skip)]
    pub name_rename: bool,
    /// Whether the dialog was opened from a paper-space layout.
    #[serde(skip)]
    pub paper_space: bool,
}

impl Default for PlotDialogState {
    fn default() -> Self {
        Self {
            printers: Vec::new(),
            printers_error: None,
            default_printer: None,
            printer_media: None,
            custom_papers: Vec::new(),
            only_custom_papers: false,
            custom_editor: None,
            driver_options: std::collections::BTreeMap::new(),
            printer_editor: None,
            import_draft: None,
            page_setup_on_new_layout: false,
            printer: None,
            // Web defaults to PDF output: it has no system printers.
            to_file: cfg!(target_arch = "wasm32"),
            open_when_done: false,
            output_folder: 0,
            output_name: 0,
            raster_dpi: String::new(),
            vector_dpi: String::new(),
            file_svg: false,
            file_dwf: false,
            file_image: false,
            text_as_outlines: false,
            non_scaling_stroke: false,
            layer_attributes: false,
            pdf_layers: true,
            geopdf: false,
            paper: paper_catalog::default_paper().canonical.to_string(),
            paper_width_mm: 297.0,
            paper_height_mm: 210.0,
            orientation: "Landscape".into(),
            upside_down: false,
            copies: "1".into(),
            area: "Window".into(),
            window: None,
            center: true,
            offset_x: "0.0".into(),
            offset_y: "0.0".into(),
            paper_units: PaperUnits::Millimeters,
            scale: "1:1".into(),
            custom_scale_paper: "1".into(),
            custom_scale_drawing: "1".into(),
            fit_to_paper: true,
            scales: Vec::new(),
            plot_views: Vec::new(),
            scale_lw: false,
            quality: "Normal".into(),
            shade: "As displayed".into(),
            background: true,
            merge_lines: false,
            lineweights: true,
            transparency: false,
            paperspace_last: false,
            vector_edges: false,
            stamp: false,
            stamp_setup: Default::default(),
            hide_paperspace: false,
            save_to_layout: true,
            background_publish: false,
            plot_offset_from_edge: false,
            paper_update: 0,
            plot_rot_mode: 2,
            transparency_override: 1,
            style_name: String::new(),
            apply_plot_styles: true,
            show_plot_styles: false,
            plot_styles: Vec::new(),
            style_missing: false,
            style_error: None,
            page_setups: Vec::new(),
            selected_setup: String::new(),
            name_input: None,
            name_rename: false,
            paper_space: false,
        }
    }
}

impl PlotDialogState {
    /// Copy the plot-setting fields (paper, scale, output options, …) from
    /// `o`, leaving list / rename / runtime UI state untouched. Used to restore
    /// the `<previous>` snapshot.
    pub fn copy_settings_from(&mut self, o: &PlotDialogState) {
        self.printer = o.printer.clone();
        self.to_file = o.to_file;
        self.file_svg = o.file_svg;
        self.file_dwf = o.file_dwf;
        self.file_image = o.file_image;
        self.text_as_outlines = o.text_as_outlines;
        self.non_scaling_stroke = o.non_scaling_stroke;
        self.layer_attributes = o.layer_attributes;
        self.pdf_layers = o.pdf_layers;
        self.geopdf = o.geopdf;
        self.paper = o.paper.clone();
        self.paper_width_mm = o.paper_width_mm;
        self.paper_height_mm = o.paper_height_mm;
        self.orientation = o.orientation.clone();
        self.upside_down = o.upside_down;
        self.copies = o.copies.clone();
        self.area = o.area.clone();
        self.window = o.window;
        self.center = o.center;
        self.offset_x = o.offset_x.clone();
        self.offset_y = o.offset_y.clone();
        self.paper_units = o.paper_units;
        self.scale = o.scale.clone();
        self.custom_scale_paper = o.custom_scale_paper.clone();
        self.custom_scale_drawing = o.custom_scale_drawing.clone();
        self.fit_to_paper = o.fit_to_paper;
        self.scale_lw = o.scale_lw;
        self.quality = o.quality.clone();
        self.shade = o.shade.clone();
        self.background = o.background;
        self.merge_lines = o.merge_lines;
        self.lineweights = o.lineweights;
        self.transparency = o.transparency;
        self.paperspace_last = o.paperspace_last;
        self.vector_edges = o.vector_edges;
        self.stamp = o.stamp;
        self.hide_paperspace = o.hide_paperspace;
        self.style_name = o.style_name.clone();
        self.apply_plot_styles = o.apply_plot_styles;
        self.show_plot_styles = o.show_plot_styles;
        self.style_missing = o.style_missing;
    }
}

fn legacy_fit_to_paper_default() -> bool {
    false
}

fn vector_edges_default() -> bool {
    false
}

fn btn(accent: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    form::button_style(accent)
}

fn section_label<'a>(s: Cow<'static, str>) -> Element<'a, Message> {
    form::section_label(s)
}

/// The inline page-setup rename field, focused when a rename starts.
pub fn setup_rename_id() -> iced::widget::Id {
    iced::widget::Id::new("page-setup-rename-input")
}

fn setup_row<'a>(
    name: &'a str,
    selected: &str,
    renaming: Option<&str>,
    rename_buf: &'a str,
) -> Element<'a, Message> {
    if renaming == Some(name) {
        // A text field has no content width: Fit collapsed it to a sliver.
        return text_input("", rename_buf)
            .id(setup_rename_id())
            .on_input(|value| Message::Plot(PlotMsg::Dlg(PlotDlgMsg::NameInput(value))))
            .on_submit(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::NameCommit)))
            .style(form::field_style)
            .size(11)
            .padding([4, 8])
            .width(Length::Fill)
            .into();
    }
    let is_selected = name == selected;
    let display_name = if name == SETUP_NONE || name == SETUP_PREV {
        crate::i18n::translate(name)
    } else {
        Cow::Owned(name.to_string())
    };
    let cell = container(text(display_name).size(11))
        .padding([4, 8])
        .width(Fit)
        .style(move |theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: is_selected.then_some(Background::Color(palette.primary.strong.color)),
                text_color: is_selected.then_some(palette.primary.strong.text),
                ..Default::default()
            }
        });
    mouse_area(cell)
        .on_press(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::SelectSetup(name.to_string()))))
        .on_double_click(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::RenameStart(name.to_string()))))
        .into()
}

/// A `label : dropdown` row. `ctor` turns the picked string into a dialog
/// message.
fn drop_row<'a>(
    label: Cow<'static, str>,
    options: Vec<PlotChoice>,
    selected: Option<PlotChoice>,
    ctor: fn(String) -> PlotDlgMsg,
    width: Length,
) -> Element<'a, Message> {
    form::labeled_pick_list(
        label,
        options,
        selected,
        move |choice| Message::Plot(PlotMsg::Dlg(ctor(choice.raw))),
        width,
    )
}

fn drop_row_enabled<'a>(
    label: Cow<'static, str>,
    options: Vec<PlotChoice>,
    selected: Option<PlotChoice>,
    ctor: fn(String) -> PlotDlgMsg,
    width: Length,
    enabled: bool,
) -> Element<'a, Message> {
    form::labeled_pick_list_enabled(
        label,
        options,
        selected,
        move |choice| Message::Plot(PlotMsg::Dlg(ctor(choice.raw))),
        width,
        enabled,
    )
}

/// A `label : number field` row whose text reads as `kind`.
fn number_row<'a>(
    label: Cow<'static, str>,
    value: &'a str,
    kind: crate::entities::entry::EntryKind,
    ctor: fn(String) -> PlotDlgMsg,
    width: u16,
    enabled: bool,
) -> Element<'a, Message> {
    form::labeled_number_field_enabled(
        label,
        value,
        kind,
        move |s| Message::Plot(PlotMsg::Dlg(ctor(s))),
        width as f32,
        enabled,
    )
}

fn check<'a>(label: Cow<'static, str>, on: bool, flag: PlotFlag) -> Element<'a, Message> {
    checkbox(on)
        .label(label)
        .on_toggle(move |_| Message::Plot(PlotMsg::Dlg(PlotDlgMsg::Flag(flag))))
        .size(14)
        .text_size(11)
        .into()
}

fn check_enabled<'a>(
    label: Cow<'static, str>,
    on: bool,
    flag: PlotFlag,
    enabled: bool,
) -> Element<'a, Message> {
    if enabled {
        return check(label, on, flag);
    }
    checkbox(on)
        .label(label)
        .size(14)
        .text_size(11)
        .style(checkbox::primary)
        .into()
}

/// The import chooser: the source drawing's name, one tick per page setup,
/// All / None, and Import / Cancel.
fn page_setup_import_chooser<'a>(
    draft: &'a PageSetupImportDraft,
    height: Length,
) -> Element<'a, Message> {
    let msg = |m: PageSetupImportMsg| Message::Plot(PlotMsg::Dlg(PlotDlgMsg::Import(m)));
    let mut rows = column![].spacing(3);
    if let Some(error) = &draft.error {
        rows = rows.push(text(error.clone()).size(10).style(muted_style));
    } else if draft.setups.is_empty() {
        let none = text(t!("No named page setups in this drawing.")).size(10);
        rows = rows.push(none.style(muted_style));
    }
    for (name, _, on) in &draft.setups {
        let name = name.clone();
        rows = rows.push(
            checkbox(*on)
                .label(name.clone())
                .on_toggle(move |_| msg(PageSetupImportMsg::Toggle(name.clone())))
                .size(13)
                .text_size(11),
        );
    }
    let all = !draft.setups.is_empty() && draft.setups.iter().all(|(_, _, on)| *on);
    let any = draft.setups.iter().any(|(_, _, on)| *on);
    let mut import = button(text(t!("Import")).size(11))
        .style(btn(true))
        .padding([4, 8]);
    if any {
        import = import.on_press(form::on_enter_first(msg(PageSetupImportMsg::Apply)));
    }
    column![
        text(draft.file.clone()).size(10).style(muted_style),
        scrollable(rows).height(height),
        checkbox(all)
            .label(t!("All"))
            .on_toggle(move |on| msg(PageSetupImportMsg::All(on)))
            .size(13)
            .text_size(11),
        row![
            import,
            button(text(t!("Cancel")).size(11))
                .on_press(form::on_escape_first(msg(PageSetupImportMsg::Cancel)))
                .style(btn(false))
                .padding([4, 8]),
        ]
        .spacing(4),
    ]
    .spacing(6)
    .padding(4)
    .into()
}

/// The custom-scale row: `Custom: [paper] mm = [drawing] units`. Editing
/// either side replaces the picked scale with the typed ratio.
fn custom_scale_row<'a>(s: &'a PlotDialogState, enabled: bool) -> Element<'a, Message> {
    // Each side of the ratio is a factor: arithmetic (`=1/4`), no unit name.
    let field = |value: &'a str, ctor: fn(String) -> PlotDlgMsg| -> Element<'a, Message> {
        let input = text_input("", value).size(11).padding([3, 6]).width(58);
        if !enabled {
            return input.into();
        }
        crate::ui::style::panel_look::number_checked(
            input.on_input(move |v| Message::Plot(PlotMsg::Dlg(ctor(v)))),
            value,
            crate::entities::entry::EntryKind::Scalar,
            text_input::default,
        )
    };
    let unit = match s.paper_units {
        PaperUnits::Inches => t!("Inches"),
        PaperUnits::Millimeters => t!("Millimeters"),
    };
    row![
        text(t!("Custom")).size(11).width(form::LABEL_WIDTH),
        field(&s.custom_scale_paper, PlotDlgMsg::CustomScalePaper),
        text(unit).size(11),
        text("=").size(11),
        field(&s.custom_scale_drawing, PlotDlgMsg::CustomScaleDrawing),
        text(t!("units")).size(11),
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}

/// Why the selected plot style table is not loaded, under the Table row —
/// the file's own problem, or where a copy would be found. Shown as a warning:
/// the output will not use that table.
fn style_note<'a>(s: &'a PlotDialogState) -> Element<'a, Message> {
    match &s.style_error {
        Some(error) if s.style_missing => text(error.clone())
            .size(10)
            .style(crate::ui::style::editor_table::danger_text_style)
            .into(),
        _ => Space::new().height(0).into(),
    }
}

/// The Table list: none, the installed tables, and the drawing's own table
/// when it loaded from elsewhere. A table that is not available stays out of
/// the list: the box still shows the drawing's name and the note under it
/// says it is missing.
fn style_choices(s: &PlotDialogState) -> Vec<PlotChoice> {
    let mut options = vec![PlotChoice::localized(STYLE_NONE)];
    options.extend(s.plot_styles.iter().cloned().map(PlotChoice::raw));
    if !s.style_name.is_empty()
        && !s.style_missing
        && !options
            .iter()
            .any(|choice| choice.raw.eq_ignore_ascii_case(&s.style_name))
    {
        options.push(PlotChoice::raw(s.style_name.clone()));
    }
    options
}

fn panel<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).width(Length::Fill).into()
}

fn choices(items: &[&str]) -> Vec<PlotChoice> {
    items
        .iter()
        .map(|&value| PlotChoice::localized(value))
        .collect()
}

/// The in-line printer-properties editor: one `label : choice` row per
/// driver option (media type, colour mode, quality, duplex, trays…), with
/// Reset / Cancel / Apply. Mirrors what LibreOffice's Properties… shows for a
/// CUPS printer, without leaving the plot dialog.
fn printer_options_editor<'a>(
    draft: &'a PrinterOptionsDraft,
    width: Length,
) -> Element<'a, Message> {
    let mut rows = column![section_label(Cow::Owned(
        crate::tf!("Printer properties — {printer}", printer = draft.printer).into_owned()
    ))]
    .spacing(6);
    match (&draft.options, &draft.error) {
        (Some(options), _) if options.is_empty() => {
            rows = rows.push(
                text(t!("This printer reports no driver options."))
                    .size(10)
                    .style(muted_style),
            );
        }
        (Some(options), _) => {
            for option in options {
                let current = draft
                    .choices
                    .get(&option.key)
                    .cloned()
                    .unwrap_or_else(|| option.default.clone());
                let choices: Vec<PlotChoice> = option
                    .choices
                    .iter()
                    .map(|choice| PlotChoice {
                        raw: choice.keyword.clone(),
                        localized: false,
                        display: Some(choice.label.clone()),
                    })
                    .collect();
                let selected = choices.iter().find(|c| c.raw == current).cloned();
                let key = option.key.clone();
                rows = rows.push(form::labeled_pick_list(
                    Cow::Owned(option.label.clone()),
                    choices,
                    selected,
                    move |choice| {
                        Message::Plot(PlotMsg::Dlg(PlotDlgMsg::PrinterOptionSet(key.clone(), choice.raw)))
                    },
                    Length::Fill,
                ));
            }
        }
        (None, Some(error)) => {
            rows = rows.push(
                text(crate::tf!("Could not read the printer's options: {error}"))
                    .size(10)
                    .style(|theme: &Theme| iced::widget::text::Style {
                        color: Some(theme.palette().danger.base.color),
                    }),
            );
        }
        (None, None) => {
            rows = rows.push(
                text(t!("Reading the printer's options…"))
                    .size(10)
                    .style(muted_style),
            );
        }
    }
    let mut buttons = row![
        button(text(t!("Reset")).size(11))
            .on_press(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::PrinterOptionsReset)))
            .style(btn(false))
            .padding([4, 10]),
        Space::new().width(Length::Fill),
        button(text(t!("Cancel")).size(11))
            .on_press(form::on_escape_first(Message::Plot(PlotMsg::Dlg(
                PlotDlgMsg::PrinterOptionsCancel
            ))))
            .style(btn(false))
            .padding([4, 10]),
    ]
    .spacing(6);
    if draft.options.is_some() {
        buttons = buttons.push(
            button(text(t!("Apply")).size(11))
                .on_press(form::on_enter_first(Message::Plot(PlotMsg::Dlg(
                    PlotDlgMsg::PrinterOptionsApply,
                ))))
                .style(btn(true))
                .padding([4, 12]),
        );
    }
    rows = rows.push(buttons);
    container(rows)
        .padding(8)
        .width(width)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.weak.color)),
            border: Border {
                color: theme.palette().background.neutral.color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .into()
}

/// The inline editor for a user-defined sheet: name, dimensions and unit,
/// printable margins, Add / Cancel. Numbers stay text until Add validates
/// them. Every margin field carries its own side label so the four values
/// cannot be confused, and the unit is repeated where the numbers are typed.
fn custom_paper_editor<'a>(draft: &'a CustomPaperDraft, width: Length) -> Element<'a, Message> {
    let msg = |m: CustomPaperMsg| Message::Plot(PlotMsg::Dlg(PlotDlgMsg::CustomPaper(m)));
    let unit = if draft.inches { "in" } else { "mm" };
    let unit_options: Vec<PlotChoice> = vec![
        PlotChoice::localized("Millimeters"),
        PlotChoice::localized("Inches"),
    ];
    let unit_selected = Some(PlotChoice::localized(if draft.inches {
        "Inches"
    } else {
        "Millimeters"
    }));
    const SIDE_LABEL: f32 = 52.0;
    const NUMBER: f32 = 64.0;
    let kind = draft.units().entry_kind();
    let dimension =
        |label: Cow<'static, str>, value: &'a str, ctor: fn(String) -> CustomPaperMsg| {
            form::labeled_number_compact(
                label,
                value,
                kind,
                move |v| msg(ctor(v)),
                SIDE_LABEL,
                NUMBER,
            )
        };
    let margin = |label: Cow<'static, str>, side: MarginSide, index: usize| {
        form::labeled_number_compact(
            label,
            &draft.margins[index],
            kind,
            move |v| msg(CustomPaperMsg::Margin(side, v)),
            SIDE_LABEL,
            NUMBER,
        )
    };
    let error: Element<'_, Message> = match draft.error {
        Some(CustomPaperError::Size) => text(t!("Enter a positive width and height."))
            .size(10)
            .style(|theme: &Theme| iced::widget::text::Style {
                color: Some(theme.palette().danger.base.color),
            })
            .into(),
        None => Space::new().height(0).into(),
    };
    container(
        column![
            section_label(t!("Custom paper size")),
            form::labeled_field(
                t!("Name"),
                &draft.name,
                move |v| msg(CustomPaperMsg::Name(v)),
                200.0
            ),
            form::labeled_pick_list(
                t!("Units"),
                unit_options,
                unit_selected,
                move |choice| msg(CustomPaperMsg::Units(choice.raw)),
                Length::Fixed(150.0),
            ),
            row![
                dimension(t!("Width"), &draft.width, CustomPaperMsg::Width),
                dimension(t!("Height"), &draft.height, CustomPaperMsg::Height),
                text(unit).size(11).style(muted_style),
            ]
            .spacing(14)
            .align_y(iced::Center),
            text(format!("{} ({unit})", t!("Printable margins")))
                .size(11)
                .style(muted_style),
            row![
                margin(t!("Left"), MarginSide::Left, 0),
                margin(t!("Right"), MarginSide::Right, 2),
            ]
            .spacing(14),
            row![
                margin(t!("Top"), MarginSide::Top, 3),
                margin(t!("Bottom"), MarginSide::Bottom, 1),
            ]
            .spacing(14),
            error,
            row![
                Space::new().width(Length::Fill),
                button(text(t!("Cancel")).size(11))
                    .on_press(form::on_escape_first(msg(CustomPaperMsg::Cancel)))
                    .style(btn(false))
                    .padding([4, 10]),
                button(text(t!("Add")).size(11))
                    .on_press(form::on_enter_first(msg(CustomPaperMsg::Add)))
                    .style(btn(true))
                    .padding([4, 12]),
            ]
            .spacing(6),
        ]
        .spacing(6),
    )
    .padding(8)
    .width(width)
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(theme.palette().background.weak.color)),
        border: Border {
            color: theme.palette().background.neutral.color,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    })
    .into()
}

/// Entries for the output dropdown. The web build has no system printers, so
/// PDF is the only output it offers; native lists the system default, every
/// discovered printer, then PDF.
fn output_choices(printers: &[String]) -> Vec<PlotChoice> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = printers;
        vec![PlotChoice::localized(OUT_PDF)]
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut out = vec![PlotChoice::localized(OUT_DEFAULT)];
        out.extend(printers.iter().cloned().map(PlotChoice::raw));
        out.push(PlotChoice::localized(OUT_PDF));
        out.push(PlotChoice::localized(OUT_SVG));
        out.push(PlotChoice::localized(OUT_DWF));
        out.push(PlotChoice::localized(OUT_IMAGE));
        out
    }
}

/// `layouts`: the layouts the page setup goes to, when they are several.
pub fn view_window<'a>(
    s: &'a PlotDialogState,
    print_all_options: bool,
    layouts: &[String],
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let width = sizing.width;
    let height = sizing.height;
    // The web build always outputs PDF, whatever a stored dialog state says;
    // native follows the stored choice.
    #[cfg(target_arch = "wasm32")]
    let to_file = true;
    #[cfg(not(target_arch = "wasm32"))]
    let to_file = s.to_file;
    let action = action_label(s, print_all_options, to_file);

    let list_panel = setup_sidebar(s, height);

    let left_bar = setup_buttons(s, print_all_options);

    let printer_panel = printer_panel(s, to_file, width);

    let paper_panel = paper_panel(s, width);

    let area_panel = area_panel(s, print_all_options);
    let scale_panel = scale_panel(s, width);

    let style_panel = style_panel(s, width);

    let shaded_panel = panel(
        column![
            section_label(t!("Shaded viewport options")),
            drop_row(
                t!("Shade plot"),
                choices(crate::output::plot::SHADE_PLOT_MODES),
                Some(PlotChoice::localized(s.shade.clone())),
                PlotDlgMsg::Shade,
                width,
            ),
            drop_row(
                t!("Quality"),
                choices(&["Low", "Normal", "High"]),
                Some(PlotChoice::localized(s.quality.clone())),
                PlotDlgMsg::Quality,
                width,
            ),
        ]
        .spacing(7),
    );

    let options_panel = options_panel(s, to_file, width);

    let orientation_panel = panel(
        column![
            drop_row(
                t!("Orientation"),
                choices(&["Portrait", "Landscape"]),
                Some(PlotChoice::localized(s.orientation.clone())),
                PlotDlgMsg::Orientation,
                width,
            ),
            check(t!("Plot upside-down"), s.upside_down, PlotFlag::UpsideDown),
        ]
        .spacing(7),
    );

    let left = column![
        printer_panel,
        hdivider(width),
        paper_panel,
        orientation_panel,
        hdivider(width),
        area_panel,
    ]
    .spacing(9)
    .width(width);
    let right = column![
        scale_panel,
        hdivider(width),
        style_panel,
        hdivider(width),
        shaded_panel,
        hdivider(width),
        options_panel,
    ]
    .spacing(9)
    .width(width);
    let detail = scrollable(container(row![left, right].spacing(18).width(width)).padding(14))
        .width(width)
        .height(height);
    let body = row![list_panel, vsep(height), detail]
        .width(width)
        .height(height);
    let toolbar = toolbar(left_bar, action, width);

    let applies_to = (!layouts.is_empty()).then(|| {
        container(text(tf!("Applies to: {}", layouts.join(", "))).size(11))
            .padding([5, 14])
            .width(width)
    });

    container(column![toolbar, applies_to, hdivider(width), body].spacing(0))
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.base.color)),
            ..Default::default()
        })
        .width(width)
        .height(height)
        .into()
}

/// What the button that plots says.
fn action_label(s: &PlotDialogState, print_all_options: bool, to_file: bool) -> Cow<'static, str> {
    if print_all_options {
        t!("Apply")
    } else if to_file {
        // The web build writes PDF whatever a stored dialog state says.
        if s.file_image && cfg!(not(target_arch = "wasm32")) {
            t!("Export")
        } else if s.file_dwf && cfg!(not(target_arch = "wasm32")) {
            t!("Export DWF")
        } else if s.file_svg && cfg!(not(target_arch = "wasm32")) {
            t!("Export SVG")
        } else {
            t!("Export PDF")
        }
    } else {
        t!("Print")
    }
}

/// The page setups of the drawing, or those of another one while an import is
/// being chosen.
fn setup_sidebar(s: &PlotDialogState, height: Length) -> Element<'_, Message> {
    let renaming = if s.name_rename && !s.selected_setup.is_empty() {
        Some(s.selected_setup.as_str())
    } else {
        None
    };
    let rename_buf = s.name_input.as_deref().unwrap_or("");
    let rows: Vec<Element<'_, Message>> = s
        .page_setups
        .iter()
        .map(|name| setup_row(name, &s.selected_setup, renaming, rename_buf))
        .collect();
    let list_body: Element<'_, Message> = if rows.is_empty() {
        container(text(t!("(no page setups)")).size(11).style(muted_style))
            .padding([6, 8])
            .into()
    } else {
        scrollable(column(rows).spacing(1))
            .width(Length::Fill)
            .height(height)
            .into()
    };
    // The name gets the sidebar's full width; beside the buttons it was
    // squeezed to nothing. (#1817)
    let new_name = setup_name_field(s, rename_buf);
    // While an import is being chosen, the list shows the other drawing's
    // setups with a tick each instead of this drawing's.
    let list_body: Element<'_, Message> = match &s.import_draft {
        Some(draft) => page_setup_import_chooser(draft, height),
        None => list_body,
    };
    container(
        column![
            text(t!("Page setups")).size(10).style(muted_style),
            new_name,
            container(list_body)
                .style(|theme: &Theme| {
                    let palette = theme.palette();
                    container::Style {
                        background: Some(Background::Color(palette.background.weak.color)),
                        border: Border {
                            color: palette.background.neutral.color,
                            width: 1.0,
                            radius: 3.0.into(),
                        },
                        ..Default::default()
                    }
                })
                .width(Length::Fill)
                .height(height)
                .padding(2),
        ]
        .spacing(4)
        .height(height),
    )
    .width(160)
    .height(height)
    .padding(iced::Padding {
        top: 12.0,
        right: 8.0,
        bottom: 12.0,
        left: 12.0,
    })
    .into()
}

/// The field that takes the name of a new setup, while one is being made.
fn setup_name_field<'a>(s: &'a PlotDialogState, rename_buf: &'a str) -> Element<'a, Message> {
    if !s.name_rename && s.name_input.is_some() {
        column![
            text_input("", rename_buf)
                .on_input(|value| Message::Plot(PlotMsg::Dlg(PlotDlgMsg::NameInput(value))))
                .on_submit(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::NameCommit)))
                .style(form::field_style)
                .size(11)
                .padding([4, 8])
                .width(Length::Fill),
            row![
                Space::new().width(Length::Fill),
                button(text(t!("Save")).size(11))
                    .on_press(form::on_enter_first(Message::Plot(PlotMsg::Dlg(
                        PlotDlgMsg::NameCommit
                    ))))
                    .style(btn(true))
                    .padding([4, 8]),
                button(crate::ui::icons::semantic(crate::ui::icons::CLOSE, 11.0))
                    .on_press(form::on_escape_first(Message::Plot(PlotMsg::Dlg(
                        PlotDlgMsg::NameCancel
                    ))))
                    .style(btn(false))
                    .padding([4, 8]),
            ]
            .spacing(4)
            .align_y(iced::Center),
        ]
        .spacing(4)
        .into()
    } else {
        Space::new().height(0).into()
    }
}

/// The buttons that add, copy, remove and import page setups.
fn setup_buttons(s: &PlotDialogState, print_all_options: bool) -> Row<'static, Message> {
    let is_special = s.selected_setup == SETUP_NONE || s.selected_setup == SETUP_PREV;
    let sel_is_layout = s.selected_setup.len() >= 2
        && s.selected_setup.starts_with('*')
        && s.selected_setup.ends_with('*');
    let can_copy = !s.selected_setup.is_empty() && !is_special;
    let is_named = can_copy && !sel_is_layout;

    let mut new_button = button(text(t!("New")).size(11))
        .style(btn(false))
        .padding([4, 12]);
    if !print_all_options {
        new_button = new_button.on_press(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::NewSetup)));
    }
    let mut copy_button = button(text(t!("Copy")).size(11))
        .style(btn(false))
        .padding([4, 12]);
    if can_copy && !print_all_options {
        copy_button = copy_button.on_press(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::CopySetup)));
    }
    let mut delete_button = button(text(t!("Delete")).size(11))
        .style(btn(false))
        .padding([4, 12]);
    if is_named && !print_all_options {
        delete_button = delete_button.on_press(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::DeleteSetup)));
    }
    let mut import_button = button(text(t!("Import…")).size(11))
        .style(btn(false))
        .padding([4, 12]);
    if !print_all_options && s.import_draft.is_none() {
        import_button = import_button.on_press(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::Import(
            PageSetupImportMsg::Pick,
        ))));
    }
    row![new_button, copy_button, delete_button, import_button,].spacing(4)
}

/// The printer or file type, and what goes with it.
fn printer_panel(s: &PlotDialogState, to_file: bool, width: Length) -> Element<'_, Message> {
    let (printer_sel, printer_opts) = printer_choices(s, to_file);
    // Heading and picker share one line — the section has nothing else to
    // announce — and the picker takes the whole row so a long queue name
    // stays readable; the driver's Properties… button sits beneath it.
    let output_field = row![
        text(t!("Printer / plotter"))
            .size(11)
            .style(muted_style)
            .width(form::LABEL_WIDTH),
        crate::ui::dropdown_list::pick_list(printer_sel, printer_opts, |value| value.to_string())
            .on_select(|choice| Message::Plot(PlotMsg::Dlg(PlotDlgMsg::Printer(choice.raw))))
            .text_size(12)
            .padding([3, 6])
            .width(Length::Fill),
    ]
    .spacing(8)
    .align_y(iced::Center)
    .width(Length::Fill);
    let printer_controls: Element<'_, Message> = if to_file {
        file_controls(s)
    } else {
        row![
            number_row(
                t!("Copies"),
                &s.copies,
                crate::entities::entry::EntryKind::Count,
                PlotDlgMsg::Copies,
                60,
                true
            ),
            Space::new().width(Length::Fill),
            button(text(t!("Properties…")).size(11))
                .on_press(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::PrinterProperties)))
                .style(btn(false))
                .padding([4, 10]),
        ]
        .align_y(iced::Center)
        .into()
    };
    let printer_note = printer_note(s, width);
    panel(column![output_field, printer_controls, printer_note].spacing(7))
}

/// The chosen output and the list to choose from.
fn printer_choices(s: &PlotDialogState, to_file: bool) -> (Option<PlotChoice>, Vec<PlotChoice>) {
    // The default entry names the printer it resolves to, when known, so the
    // user sees where a plot will go without leaving the dialog.
    let default_entry = match &s.default_printer {
        Some(name) => PlotChoice {
            raw: OUT_DEFAULT.to_string(),
            localized: true,
            display: Some(format!("{} ({name})", crate::i18n::translate(OUT_DEFAULT))),
        },
        None => PlotChoice::localized(OUT_DEFAULT),
    };
    let mut printer_opts = output_choices(&s.printers);
    if let Some(first) = printer_opts
        .first_mut()
        .filter(|first| first.raw == OUT_DEFAULT)
    {
        *first = default_entry.clone();
    }
    let printer_sel = if to_file {
        Some(PlotChoice::localized(
            if s.file_image && cfg!(not(target_arch = "wasm32")) {
                OUT_IMAGE
            } else if s.file_dwf && cfg!(not(target_arch = "wasm32")) {
                OUT_DWF
            } else if s.file_svg && cfg!(not(target_arch = "wasm32")) {
                OUT_SVG
            } else {
                OUT_PDF
            },
        ))
    } else {
        Some(match &s.printer {
            Some(printer) => PlotChoice::raw(printer.clone()),
            None => default_entry,
        })
    };
    (printer_sel, printer_opts)
}

/// Where the file goes, what it is called and how fine it is drawn.
fn file_controls(s: &PlotDialogState) -> Element<'_, Message> {
    let pick = |value: u8, label: String| PlotChoice {
        raw: value.to_string(),
        localized: false,
        display: Some(label),
    };
    let folders = vec![
        pick(0, crate::tr!("plot", "folder-ask")),
        pick(1, crate::tr!("plot", "folder-drawing")),
        pick(2, crate::tr!("plot", "folder-pdf")),
    ];
    let names = vec![
        pick(0, crate::tr!("plot", "name-drawing")),
        pick(1, crate::tr!("plot", "name-layout")),
        pick(2, crate::tr!("plot", "name-drawing-layout")),
    ];
    let folder_choice = folders.get(s.output_folder as usize).cloned();
    let name_choice = names.get(s.output_name as usize).cloned();
    let raster_hint = crate::tr!("plot", "dpi-hint-native");
    let vector_hint = crate::tr!("plot", "dpi-hint-full");
    let dpi = row![
        form::labeled_field_hint(
            crate::tr!("plot", "raster-dpi").into(),
            &s.raster_dpi,
            &raster_hint,
            |v| Message::Plot(PlotMsg::Dlg(PlotDlgMsg::RasterDpi(v))),
            60.0,
        ),
        form::labeled_field_hint(
            crate::tr!("plot", "vector-dpi").into(),
            &s.vector_dpi,
            &vector_hint,
            |v| Message::Plot(PlotMsg::Dlg(PlotDlgMsg::VectorDpi(v))),
            60.0,
        ),
    ]
    .spacing(8);
    let name_row = drop_row(
        crate::tr!("plot", "output-name").into(),
        names,
        name_choice,
        PlotDlgMsg::OutputName,
        Length::Fill,
    );
    if cfg!(target_arch = "wasm32") {
        column![name_row, dpi].spacing(7).into()
    } else {
        column![
            checkbox(s.open_when_done)
                .label(crate::tr!("plot", "open-when-done"))
                .text_size(12)
                .on_toggle(|_| Message::Plot(PlotMsg::Dlg(PlotDlgMsg::Flag(PlotFlag::OpenWhenDone)))),
            drop_row(
                crate::tr!("plot", "output-folder").into(),
                folders,
                folder_choice,
                PlotDlgMsg::OutputFolder,
                Length::Fill,
            ),
            name_row,
            dpi,
        ]
        .spacing(7)
        .into()
    }
}

/// What the printer's drivers say, or the editor of its options while it is open.
fn printer_note(s: &PlotDialogState, width: Length) -> Element<'_, Message> {
    // A printer with remembered driver choices says so under its row; the
    // editor itself unfolds there when Properties… is pressed.
    match (&s.printer_editor, &s.printer) {
        (Some(draft), _) => printer_options_editor(draft, width),
        (None, _) if s.printers_error.is_some() => {
            let error = s.printers_error.clone().unwrap_or_default();
            text(crate::tf!("Could not list printers: {error}"))
                .size(10)
                .style(muted_style)
                .into()
        }
        (None, Some(printer)) if s.driver_options.get(printer).is_some_and(|o| !o.is_empty()) => {
            let count = s.driver_options[printer].len();
            text(crate::tf!("{count} driver option(s) set for this printer."))
                .size(10)
                .style(muted_style)
                .into()
        }
        _ => Space::new().height(0).into(),
    }
}

/// The paper size and the custom sheets.
fn paper_panel(s: &PlotDialogState, width: Length) -> Element<'_, Message> {
    // A printer that reported its media lists those sheets (with the
    // printable areas it will actually honour); PDF output and printers that
    // could not be asked list the catalogue by series. `picker_list` sorts
    // the list into plain, expand and full bleed groups per family. A sheet
    // that only exists in the drawing (a driver's custom size, an old
    // config's bare name) is added once and sorted into its own place, so
    // the current selection stays selectable and never repeats at the top.
    let selected_paper = paper_catalog::from_drawing(&s.paper, s.paper_width_mm, s.paper_height_mm);
    let printer_sheets = (!s.to_file).then_some(()).and(s.printer_media.as_deref());
    let base: Vec<PaperSize> = match printer_sheets {
        _ if s.only_custom_papers && !s.custom_papers.is_empty() => Vec::new(),
        Some(caps) => caps.media.iter().map(|media| media.paper.clone()).collect(),
        None => paper_catalog::catalog().to_vec(),
    };
    // User-defined sheets come last in their group, after whatever the
    // device offers; plain, expand and full bleed sheets sit in groups.
    let customs: Vec<PaperSize> = s.custom_papers.iter().map(|custom| custom.paper()).collect();
    let (sorted, chosen) = paper_catalog::picker_list(base, &customs, &selected_paper);
    let paper_opts: Vec<PlotChoice> = sorted.iter().map(PlotChoice::paper).collect();
    let paper_sel = PlotChoice::paper(&chosen);
    let selected_is_custom = s
        .custom_papers
        .iter()
        .any(|custom| custom.canonical() == selected_paper.canonical);
    let paper_source_note: Element<'_, Message> = if printer_sheets.is_some() {
        text(t!(
            "Sheet sizes and printable areas reported by the printer."
        ))
        .size(10)
        .style(muted_style)
        .width(width)
        .into()
    } else {
        Space::new().height(0).into()
    };
    let paper_note: Element<'_, Message> = if s.area == "Layout" {
        text(t!(
            "Layout plots the current sheet using the selected paper size."
        ))
        .size(10)
        .style(muted_style)
        .width(width)
        .into()
    } else {
        Space::new().height(0).into()
    };
    // The picker takes the whole row so long media names stay readable; the
    // custom-sheet buttons sit right-aligned beneath it, and the editor
    // unfolds in their place.
    let size_row = drop_row(
        t!("Paper size"),
        paper_opts,
        Some(paper_sel),
        PlotDlgMsg::Paper,
        Length::Fill,
    );
    let custom_controls = custom_paper_controls(s, selected_is_custom, width);
    // Like the printer row: the section is its one picker, so heading and
    // control share a line.
    panel(column![size_row, custom_controls, paper_source_note, paper_note,].spacing(7))
}

/// The buttons of the custom sheets, or the editor of one while it is open.
fn custom_paper_controls(
    s: &PlotDialogState,
    selected_is_custom: bool,
    width: Length,
) -> Element<'_, Message> {
    match &s.custom_editor {
        Some(draft) => custom_paper_editor(draft, width),
        None => {
            let mut buttons = row![].spacing(6).align_y(iced::Center);
            if !s.custom_papers.is_empty() {
                buttons = buttons.push(check(
                    t!("Only custom sizes"),
                    s.only_custom_papers,
                    PlotFlag::OnlyCustomPapers,
                ));
            }
            buttons = buttons.push(Space::new().width(Length::Fill));
            if selected_is_custom {
                buttons = buttons.push(
                    button(text(t!("Remove")).size(11))
                        .on_press(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::CustomPaper(
                            CustomPaperMsg::Remove,
                        ))))
                        .style(btn(false))
                        .padding([4, 10]),
                );
            }
            buttons
                .push(
                    button(text(t!("Custom…")).size(11))
                        .on_press(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::CustomPaper(
                            CustomPaperMsg::Open,
                        ))))
                        .style(btn(false))
                        .padding([4, 10]),
                )
                .into()
        }
    }
}

/// What to plot and where it lands on the sheet.
fn area_panel(s: &PlotDialogState, print_all_options: bool) -> Element<'_, Message> {
    let mut area_options = if print_all_options {
        choices(&["Layout"])
    } else {
        choices(&["Extents", "Limits", "Display", "Window"])
    };
    if s.paper_space && !print_all_options {
        area_options.insert(0, PlotChoice::localized("Layout"));
    }
    if !print_all_options {
        area_options.extend(
            s.plot_views
                .iter()
                .map(|name| PlotChoice::localized(format!("View: {name}"))),
        );
    }
    let mut area_row = row![
        text(t!("What to plot"))
            .size(11)
            .style(muted_style)
            .width(92),
        crate::ui::dropdown_list::pick_list(
            Some(PlotChoice::localized(s.area.clone())),
            area_options,
            |value| value.to_string(),
        )
        .on_select(|choice| Message::Plot(PlotMsg::Dlg(PlotDlgMsg::Area(choice.raw))))
        .text_size(12)
        .padding([3, 6])
        .width(Length::Fill),
    ]
    .spacing(8)
    .align_y(iced::Center);
    if s.area == "Window" && !print_all_options {
        area_row = area_row.push(
            button(text(t!("Pick…")).size(11))
                .on_press(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::PickWindow)))
                .style(btn(false))
                .padding([4, 10]),
        );
    }
    let common_area = s.area != "Layout";
    let inches = s.paper_units == PaperUnits::Inches;
    let (offset_x_label, offset_y_label) = if inches {
        (t!("X (in)"), t!("Y (in)"))
    } else {
        (t!("X (mm)"), t!("Y (mm)"))
    };
    panel(
        column![
            section_label(t!("Plot area")),
            area_row,
            section_label(t!("Plot offset")),
            column![
                number_row(
                    offset_x_label,
                    &s.offset_x,
                    s.paper_units.entry_kind(),
                    PlotDlgMsg::OffsetX,
                    70,
                    common_area && !s.center
                ),
                number_row(
                    offset_y_label,
                    &s.offset_y,
                    s.paper_units.entry_kind(),
                    PlotDlgMsg::OffsetY,
                    70,
                    common_area && !s.center
                ),
            ]
            .spacing(7),
            check_enabled(
                t!("Center the plot"),
                s.center,
                PlotFlag::Center,
                common_area
            ),
        ]
        .spacing(7),
    )
}

/// The plot scale.
fn scale_panel(s: &PlotDialogState, width: Length) -> Element<'_, Message> {
    let common_area = s.area != "Layout";
    let inches = s.paper_units == PaperUnits::Inches;
    let scale_options = s
        .scales
        .iter()
        .map(|(name, _)| PlotChoice::raw(name.clone()))
        .collect();
    panel(
        column![
            section_label(t!("Plot scale")),
            check_enabled(
                t!("Fit to paper"),
                s.fit_to_paper,
                PlotFlag::FitToPaper,
                common_area,
            ),
            // "Scale" intentionally stays untranslated: it would clash with the
            // ribbon's zoom tool label under the same lookup key.
            drop_row_enabled(
                Cow::Borrowed("Scale"),
                scale_options,
                Some(PlotChoice::raw(s.scale.clone())),
                PlotDlgMsg::Scale,
                width,
                common_area && !s.fit_to_paper,
            ),
            // The custom scale spells the picked ratio in the page-setup unit
            // and accepts one of its own; the unit picker decides that unit.
            drop_row(
                t!("Units"),
                vec![
                    PlotChoice::localized("Millimeters"),
                    PlotChoice::localized("Inches")
                ],
                Some(PlotChoice::localized(if inches {
                    "Inches"
                } else {
                    "Millimeters"
                })),
                PlotDlgMsg::PaperUnits,
                width,
            ),
            custom_scale_row(s, common_area && !s.fit_to_paper),
            check_enabled(
                t!("Scale lineweights"),
                s.scale_lw && !s.fit_to_paper,
                PlotFlag::ScaleLw,
                !s.fit_to_paper,
            ),
        ]
        .spacing(7),
    )
}

/// The plot style table.
fn style_panel(s: &PlotDialogState, width: Length) -> Element<'_, Message> {
    let style_options = style_choices(s);
    let style_selected = if s.style_name.is_empty() {
        PlotChoice::localized(STYLE_NONE)
    } else {
        PlotChoice::raw(s.style_name.clone())
    };
    panel(
        column![
            section_label(t!("Plot style table (pen assignments)")),
            drop_row(
                t!("Table"),
                style_options,
                Some(style_selected),
                PlotDlgMsg::Style,
                width,
            ),
            style_note(s),
            check_enabled(
                t!("Plot with plot styles"),
                s.apply_plot_styles,
                PlotFlag::PlotStyles,
                !s.style_name.is_empty(),
            ),
            check_enabled(
                t!("Display plot styles"),
                s.show_plot_styles,
                PlotFlag::DisplayStyles,
                !s.style_name.is_empty(),
            ),
            row![
                button(text(t!("Load…")).size(11))
                    .on_press(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::LoadStyle)))
                    .style(btn(false))
                    .padding([4, 10]),
                button(text(t!("Edit…")).size(11))
                    .on_press(Message::Plot(PlotMsg::StylePanelOpen))
                    .style(btn(false))
                    .padding([4, 10]),
            ]
            .spacing(6)
            .align_y(iced::Center),
        ]
        .spacing(7),
    )
}

/// The output options; some are for one kind of file only.
fn options_panel(s: &PlotDialogState, to_file: bool, width: Length) -> Element<'_, Message> {
    let paper_space_option =
        |on: bool, label: Cow<'static, str>, flag: PlotFlag| -> Element<'_, Message> {
            if s.paper_space {
                check(label, on, flag)
            } else {
                Space::new().height(0).into()
            }
        };
    let [pdf_layers_option, pdf_geopdf_option, svg_layer_option, svg_text_option, svg_stroke_option] =
        file_options(s, to_file);
    panel(
        column![
            section_label(t!("Plot options")),
            row![
                column![
                    check(t!("Plot in background"), s.background, PlotFlag::Background),
                    check(
                        t!("Object lineweights"),
                        s.lineweights,
                        PlotFlag::Lineweights
                    ),
                    check(
                        t!("Plot transparency"),
                        s.transparency,
                        PlotFlag::Transparency
                    ),
                    paper_space_option(
                        s.hide_paperspace,
                        t!("Hide paperspace objects"),
                        PlotFlag::HidePaperspace
                    ),
                ]
                .spacing(6)
                .width(width),
                column![
                    paper_space_option(
                        s.paperspace_last,
                        t!("Paper space last"),
                        PlotFlag::PaperspaceLast
                    ),
                    paper_space_option(
                        s.vector_edges,
                        t!("Vector edges on shaded viewports"),
                        PlotFlag::VectorEdges
                    ),
                    check(
                        t!("Merge overlapping lines"),
                        s.merge_lines,
                        PlotFlag::MergeLines
                    ),
                    pdf_layers_option,
                    pdf_geopdf_option,
                    svg_layer_option,
                    svg_text_option,
                    svg_stroke_option,
                    row![
                        check(t!("Plot stamp"), s.stamp, PlotFlag::Stamp),
                        button(text(t!("Settings...")).size(11))
                            .on_press(Message::Command("PLOTSTAMP".into()))
                            .style(button::text)
                            .padding([0, 6]),
                    ]
                    .align_y(iced::Center),
                    check(
                        t!("Save changes to layout"),
                        s.save_to_layout,
                        PlotFlag::SaveToLayout
                    ),
                ]
                .spacing(6)
                .width(width),
            ]
            .spacing(10),
        ]
        .spacing(7),
    )
}

/// The options of PDF and SVG files, each empty for another kind of output.
fn file_options(s: &PlotDialogState, to_file: bool) -> [Element<'_, Message>; 5] {
    let svg_layer_option: Element<'_, Message> =
        if to_file && s.file_svg && cfg!(not(target_arch = "wasm32")) {
            check(
                crate::tr!("plot", "layer-attributes").into(),
                s.layer_attributes,
                PlotFlag::LayerAttributes,
            )
        } else {
            Space::new().height(0).into()
        };
    let svg_text_option: Element<'_, Message> =
        if to_file && s.file_svg && cfg!(not(target_arch = "wasm32")) {
            check(
                crate::tr!("plot", "text-as-outlines").into(),
                s.text_as_outlines,
                PlotFlag::TextAsOutlines,
            )
        } else {
            Space::new().height(0).into()
        };
    let svg_stroke_option: Element<'_, Message> =
        if to_file && s.file_svg && cfg!(not(target_arch = "wasm32")) {
            check(
                crate::tr!("plot", "non-scaling-strokes").into(),
                s.non_scaling_stroke,
                PlotFlag::NonScalingStroke,
            )
        } else {
            Space::new().height(0).into()
        };
    let pdf_layers_option: Element<'_, Message> = if to_file
        && (!(s.file_svg || s.file_dwf || s.file_image) || cfg!(target_arch = "wasm32"))
    {
        check(
            crate::tr!("plot", "pdf-layers").into(),
            s.pdf_layers,
            PlotFlag::PdfLayers,
        )
    } else {
        Space::new().height(0).into()
    };
    let pdf_geopdf_option: Element<'_, Message> = if to_file
        && (!(s.file_svg || s.file_dwf || s.file_image) || cfg!(target_arch = "wasm32"))
        && !s.paper_space
        && s.area != "Layout"
    {
        check(
            crate::tr!("plot", "geopdf").into(),
            s.geopdf,
            PlotFlag::GeoPdf,
        )
    } else {
        Space::new().height(0).into()
    };
    [pdf_layers_option, pdf_geopdf_option, svg_layer_option, svg_text_option, svg_stroke_option]
}

/// The bar on top: the page setup buttons, and Set current, Preview and the
/// button that plots.
fn toolbar(
    left_bar: Row<'static, Message>,
    action: Cow<'static, str>,
    width: Length,
) -> Element<'static, Message> {
    let mut toolbar_row = row![left_bar, Space::new().width(width)]
        .align_y(iced::Center)
        .push(
            button(text(t!("Set current")).size(11))
                .on_press(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::SetCurrent)))
                .style(btn(false))
                .padding([4, 12]),
        )
        .push(Space::new().width(6))
        .push(
            button(text(t!("Preview")).size(11))
                .on_press(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::Preview)))
                .style(btn(false))
                .padding([4, 12]),
        )
        .push(Space::new().width(6));
    toolbar_row = toolbar_row.push(
        button(text(action).size(11))
            .on_press(form::on_enter(Message::Plot(PlotMsg::Dlg(
                PlotDlgMsg::Commit,
            ))))
            .style(btn(true))
            .padding([4, 18]),
    );
    container(toolbar_row)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.weak.color)),
            ..Default::default()
        })
        .padding([5, 10])
        .width(width)
        .into()
}

#[cfg(test)]
mod sidebar_layout_tests {
    use super::*;
    use iced::advanced::widget::{self, Operation};

    #[test]
    fn svg_only_checkboxes_are_visible_only_for_svg_file_output() {
        let _lock = crate::ui::headless_ui_lock();
        let mut renderer = iced::futures::executor::block_on(
            <iced::Renderer as iced_test::core::renderer::Headless>::new(
                iced_test::core::renderer::Settings::default(),
                std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
            ),
        )
        .expect("headless renderer");
        let mut visible = |state: &PlotDialogState, label: &str| {
            let mut ui = iced_test::runtime::user_interface::UserInterface::build(
                view_window(state, false, &[], crate::ui::modal::ModalSizing::FILL),
                iced::Size::new(1100.0, 800.0),
                iced_test::runtime::user_interface::Cache::default(),
                &mut renderer,
            );
            let mut find = iced_test::Selector::find(label);
            ui.operate(&renderer, &mut widget::operation::black_box(&mut find));
            matches!(
                widget::Operation::finish(&find),
                widget::operation::Outcome::Some(Some(target))
                    if target.visible_bounds().is_some()
            )
        };

        for label in ["Text as outlines", "Non-scaling strokes"] {
            let mut state = PlotDialogState::default();
            assert!(!visible(&state, label), "printer output hides {label}");
            state.to_file = true;
            assert!(!visible(&state, label), "PDF output hides {label}");
            state.file_svg = true;
            assert!(visible(&state, label), "SVG output shows {label}");
        }
    }

    #[test]
    fn geopdf_checkbox_is_visible_only_for_model_pdf_file_output() {
        let _lock = crate::ui::headless_ui_lock();
        let mut renderer = iced::futures::executor::block_on(
            <iced::Renderer as iced_test::core::renderer::Headless>::new(
                iced_test::core::renderer::Settings::default(),
                std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
            ),
        )
        .expect("headless renderer");
        let mut visible = |state: &PlotDialogState| {
            let mut ui = iced_test::runtime::user_interface::UserInterface::build(
                view_window(state, false, &[], crate::ui::modal::ModalSizing::FILL),
                iced::Size::new(1100.0, 800.0),
                iced_test::runtime::user_interface::Cache::default(),
                &mut renderer,
            );
            let mut find = iced_test::Selector::find("Geospatial PDF (GeoPDF)");
            ui.operate(&renderer, &mut widget::operation::black_box(&mut find));
            matches!(
                widget::Operation::finish(&find),
                widget::operation::Outcome::Some(Some(target))
                    if target.visible_bounds().is_some()
            )
        };

        let mut state = PlotDialogState::default();
        assert!(!visible(&state), "printer output hides GeoPDF");
        state.to_file = true;
        assert!(visible(&state), "model PDF output shows GeoPDF");
        state.file_svg = true;
        assert!(!visible(&state), "SVG output hides GeoPDF");
        state.file_svg = false;
        state.paper_space = true;
        assert!(!visible(&state), "paper space hides GeoPDF");
        state.paper_space = false;
        state.area = "Layout".into();
        assert!(!visible(&state), "Layout area hides GeoPDF");
    }

    #[test]
    fn layer_attributes_checkbox_is_visible_only_for_svg_file_output() {
        let _lock = crate::ui::headless_ui_lock();
        let mut renderer = iced::futures::executor::block_on(
            <iced::Renderer as iced_test::core::renderer::Headless>::new(
                iced_test::core::renderer::Settings::default(),
                std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
            ),
        )
        .expect("headless renderer");
        let mut visible = |state: &PlotDialogState| {
            let mut ui = iced_test::runtime::user_interface::UserInterface::build(
                view_window(state, false, &[], crate::ui::modal::ModalSizing::FILL),
                iced::Size::new(1100.0, 800.0),
                iced_test::runtime::user_interface::Cache::default(),
                &mut renderer,
            );
            let mut find = iced_test::Selector::find("Layer data attributes");
            ui.operate(&renderer, &mut widget::operation::black_box(&mut find));
            matches!(
                widget::Operation::finish(&find),
                widget::operation::Outcome::Some(Some(target))
                    if target.visible_bounds().is_some()
            )
        };

        let mut state = PlotDialogState::default();
        assert!(!visible(&state), "printer output hides the SVG option");
        state.to_file = true;
        assert!(!visible(&state), "PDF output hides the SVG option");
        state.file_svg = true;
        assert!(visible(&state), "SVG output shows the option");
    }

    #[test]
    fn page_setup_scrollbar_viewport_fills_sidebar_width() {
        struct ScrollBounds(Vec<iced::Rectangle>);
        impl Operation for ScrollBounds {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }
            fn scrollable(
                &mut self,
                _: Option<&widget::Id>,
                bounds: iced::Rectangle,
                _: iced::Rectangle,
                _: iced::Vector,
                _: &mut dyn widget::operation::Scrollable,
            ) {
                self.0.push(bounds);
            }
        }
        let _lock = crate::ui::headless_ui_lock();
        let mut renderer = iced::futures::executor::block_on(
            <iced::Renderer as iced_test::core::renderer::Headless>::new(
                iced_test::core::renderer::Settings::default(),
                std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
            ),
        )
        .expect("headless renderer");
        let state = PlotDialogState {
            page_setups: (0..25).map(|i| format!("Setup {i:02}")).collect(),
            ..Default::default()
        };
        let mut ui = iced_test::runtime::user_interface::UserInterface::build(
            view_window(&state, false, &[], crate::ui::modal::ModalSizing::FILL),
            iced::Size::new(1100.0, 360.0),
            iced_test::runtime::user_interface::Cache::default(),
            &mut renderer,
        );
        let mut bounds = ScrollBounds(Vec::new());
        ui.operate(&renderer, &mut widget::operation::black_box(&mut bounds));
        let sidebar = bounds
            .0
            .iter()
            .find(|bounds| bounds.x < 160.0)
            .expect("page setup list scrollable");
        assert!(
            (sidebar.width - 136.0).abs() < 1.0,
            "scrollbar must sit at the sidebar edge: {sidebar:?}"
        );
    }
}

/// The Plot Preview window: the sheet as it will plot, fitted to the window,
/// with Plot and Close (back to the Plot dialog). The wheel zooms about the
/// cursor, dragging pans, and a double click or Fit (which raises
/// `fit_epoch`) fits the sheet back.
pub fn view_preview<'a>(
    page: &'a iced::widget::image::Handle,
    fit_epoch: u64,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let picture = container(crate::ui::zoom_image::zoom_image(page.clone(), fit_epoch))
        .padding(8)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.weak.color)),
            ..Default::default()
        });
    let footer = row![
        form::dialog_button_styled_opt(
            t!("Fit"),
            Some(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::PreviewFit))),
            button::secondary
        ),
        Space::new().width(Length::Fill),
        form::dialog_button_styled_opt(
            t!("Close"),
            Some(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::PreviewClose))),
            button::secondary
        ),
        form::dialog_button_styled_opt(
            t!("Plot"),
            Some(form::on_enter(Message::Plot(PlotMsg::Dlg(
                PlotDlgMsg::PreviewPlot
            )))),
            button::primary
        ),
    ]
    .spacing(6)
    .align_y(iced::Center);
    column![picture, footer]
        .spacing(8)
        .padding([10, 12])
        .width(sizing.width)
        .height(sizing.height)
        .into()
}

impl PageSetupImportDraft {
    /// Ticks or unticks the page setup named `name`.
    pub fn toggle(&mut self, name: &str) {
        if let Some(entry) = self.setups.iter_mut().find(|(n, _, _)| n == name) {
            entry.2 = !entry.2;
        }
    }

    /// Ticks or unticks every page setup.
    pub fn tick_all(&mut self, on: bool) {
        for entry in &mut self.setups {
            entry.2 = on;
        }
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;

    fn draft(inches: bool, width: &str, margin: &str) -> CustomPaperDraft {
        CustomPaperDraft {
            name: "Sheet".into(),
            width: width.into(),
            height: "=2*100".into(),
            inches,
            margins: [margin.into(), "0".into(), "0".into(), "0".into()],
            error: None,
        }
    }

    #[test]
    fn a_custom_sheet_reads_its_sizes_in_its_own_unit() {
        let paper = draft(false, "1in", "=3/2").build().expect("a sheet");
        assert!((paper.width - 25.4).abs() < 1e-9, "{}", paper.width);
        assert!((paper.height - 200.0).abs() < 1e-9);
        assert!((paper.margins.left - 1.5).abs() < 1e-9);
        // In an inch sheet a plain number is inches and a unit name converts.
        let paper = draft(true, "11", "12.7mm").build().expect("a sheet");
        assert!((paper.width - 11.0).abs() < 1e-9);
        assert!((paper.margins.left - 0.5).abs() < 1e-9);
        // An angle is not a size.
        assert_eq!(
            draft(false, "45d", "0").build().err(),
            Some(CustomPaperError::Size)
        );
    }
}

#[cfg(test)]
mod style_choice_tests {
    use super::*;

    fn dialog(name: &str, missing: bool) -> PlotDialogState {
        PlotDialogState {
            style_name: name.into(),
            style_missing: missing,
            plot_styles: vec!["monochrome.ctb".into()],
            ..PlotDialogState::default()
        }
    }

    fn listed(s: &PlotDialogState) -> Vec<String> {
        style_choices(s)
            .into_iter()
            .map(|choice| choice.raw)
            .collect()
    }

    #[test]
    fn a_table_the_drawing_names_but_that_is_not_available_stays_off_the_list() {
        let s = dialog("other-program.ctb", true);
        assert!(!listed(&s).iter().any(|name| name == "other-program.ctb"));
    }

    #[test]
    fn a_table_loaded_from_beside_the_drawing_is_listed() {
        let s = dialog("beside-drawing.ctb", false);
        assert!(listed(&s).iter().any(|name| name == "beside-drawing.ctb"));
    }
}
