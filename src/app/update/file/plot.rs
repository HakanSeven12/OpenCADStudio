use super::*;
use super::super::util::*;
use crate::ui::window::plot::{
    PlotDlgMsg as M, PlotFlag, OUT_DEFAULT, OUT_DWF, OUT_IMAGE, OUT_PDF, OUT_SVG, STYLE_NONE,
};

pub(crate) fn plot_dialog_scale_factor(d: &crate::ui::window::plot::PlotDialogState) -> f64 {
    d.scales
        .iter()
        .find(|(name, _)| name == &d.scale)
        .map(|(_, factor)| *factor)
        .or_else(|| {
            let (paper, drawing) = parse_plot_scale(&d.scale);
            (paper > 0.0 && drawing > 0.0).then_some(paper / drawing)
        })
        .unwrap_or(1.0)
        .max(1e-9)
}

pub(crate) fn scale_name_for_factor(scales: &[(String, f64)], factor: f64) -> Option<String> {
    // Several names can share a ratio ("1:1" and 1'-0" = 1'-0"); the plain
    // ratio name reads best.
    let matching = || {
        scales
            .iter()
            .filter(|(_, candidate)| (*candidate - factor).abs() <= 1e-6 * factor.abs().max(1.0))
    };
    matching()
        .find(|(name, _)| !name.contains('='))
        .or_else(|| matching().next())
        .map(|(name, _)| name.clone())
}

pub(crate) fn plot_render_mode_override(
    d: &crate::ui::window::plot::PlotDialogState,
) -> Option<document::entities::ViewportRenderMode> {
    use document::entities::ViewportRenderMode as Mode;
    match d.shade.as_str() {
        "2D Wireframe" => Some(Mode::Wireframe2D),
        "3D Wireframe" => Some(Mode::Wireframe3D),
        "Hidden Line" => Some(Mode::HiddenLine),
        "Flat Shaded" => Some(Mode::FlatShaded),
        "Gouraud Shaded" => Some(Mode::GouraudShaded),
        "Flat Shaded + Edges" => Some(Mode::FlatShadedWithEdges),
        "Gouraud Shaded + Edges" => Some(Mode::GouraudShadedWithEdges),
        _ => None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) fn native_paths_match(left: &std::path::Path, right: &std::path::Path) -> bool {
    let resolve = |path: &std::path::Path| {
        std::fs::canonicalize(path).ok().or_else(|| {
            // Preserve directory-alias identity after the current drawing
            // disappears. Its opening fingerprint must still guard a save.
            let parent = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| std::path::Path::new("."));
            Some(std::fs::canonicalize(parent).ok()?.join(path.file_name()?))
        })
    };
    match (resolve(left), resolve(right)) {
        (Some(left), Some(right)) => left == right,
        _ => left == right,
    }
}

use crate::output::pdf_export::{PdfPageInput, PlotContent};
use crate::ui::window::print_all::PrintMsg;
use crate::ui::window::plot::PlotMsg;
use crate::ui::messages::BackgroundMsg;

mod content;
mod style_table;
mod areas;
mod print_all;
mod dialog;
pub(crate) use content::*;

/// The dialog's sheet orientation as a catalogue value.
pub(crate) fn plot_dialog_orientation(
    d: &crate::ui::window::plot::PlotDialogState,
) -> crate::io::paper_catalog::Orientation {
    use crate::io::paper_catalog::Orientation;
    if d.orientation == "Portrait" {
        Orientation::Portrait
    } else {
        Orientation::Landscape
    }
}

/// The sheet the dialog names, or — when the name carries no size (an old
/// config, a bare driver name) — a custom sheet built from the dialog's stored
/// dimensions, so a drawing whose paper we cannot identify still plots at its
/// own size.
pub(crate) fn plot_dialog_paper(
    d: &crate::ui::window::plot::PlotDialogState,
) -> crate::io::paper_catalog::PaperSize {
    use crate::io::paper_catalog::{from_drawing, resolve, PaperSize, PaperUnits};
    if d.paper_width_mm > 0.0 && d.paper_height_mm > 0.0 {
        from_drawing(&d.paper, d.paper_width_mm, d.paper_height_mm)
    } else {
        resolve(&d.paper)
            .unwrap_or_else(|| PaperSize::custom(210.0, 297.0, PaperUnits::Millimeters))
    }
}

pub(crate) fn plot_dialog_sheet_mm(d: &crate::ui::window::plot::PlotDialogState) -> (f64, f64) {
    plot_dialog_paper(d).sheet_mm(plot_dialog_orientation(d))
}

/// Whether the dialog still names the sheet the stored settings carry.
pub(crate) fn paper_unchanged(
    d: &crate::ui::window::plot::PlotDialogState,
    stored: &document::objects::PlotSettings,
) -> bool {
    !stored.paper_size.is_empty()
        && crate::io::paper_catalog::from_drawing(
            &stored.paper_size,
            stored.paper_width,
            stored.paper_height,
        )
        .canonical
            == d.paper
}

/// The media name to store for the dialog's sheet. A drawing keeps its own
/// spelling of a sheet the user did not change — a system printer's `A4` or a
/// plotter's custom name must not turn into the catalogue's canonical name
/// just by passing through the dialog, or the source application would look the sheet up
/// under a name that driver never reported. Only a genuinely different
/// selection writes the canonical name.
pub(crate) fn paper_name_for_settings(
    d: &crate::ui::window::plot::PlotDialogState,
    stored: &document::objects::PlotSettings,
) -> String {
    if paper_unchanged(d, stored) {
        stored.paper_size.clone()
    } else {
        d.paper.clone()
    }
}

/// The stored rotation for the dialog's sheet on a medium that is itself
/// `natural`-oriented: a quarter turn when the requested orientation differs
/// from the medium's own, and "upside-down" adds a half turn on top. This is
/// how the commercial application writes it — a system printer's portrait
/// `A3` plotted landscape carries 90°, while its PDF driver's landscape
/// `ISO_A4_(297.00_x_210.00_MM)` medium plotted landscape carries 0°.
pub(crate) fn plot_dialog_rotation(
    d: &crate::ui::window::plot::PlotDialogState,
    natural: crate::io::paper_catalog::Orientation,
) -> document::objects::PlotRotation {
    use document::objects::PlotRotation;
    match (plot_dialog_orientation(d) != natural, d.upside_down) {
        (false, false) => PlotRotation::None,
        (true, false) => PlotRotation::Degrees90,
        (false, true) => PlotRotation::Degrees180,
        (true, true) => PlotRotation::Degrees270,
    }
}

/// Millimetres in the paper unit a page setup counts in.
pub(crate) fn plot_paper_unit_mm(units: document::objects::PlotPaperUnits) -> f64 {
    match units {
        document::objects::PlotPaperUnits::Inches => 25.4,
        _ => 1.0,
    }
}

/// The factor the commercial application stores next to the scale (DXF 147)
/// is the `paper : drawing` ratio times 25.4 on millimetre page setups and
/// the plain ratio on inch ones — observed in its files, whatever the
/// published description says. Both directions of that convention live here.
pub(crate) fn stored_scale_factor(ratio: f64, units: document::objects::PlotPaperUnits) -> f64 {
    match units {
        document::objects::PlotPaperUnits::Millimeters => ratio * 25.4,
        _ => ratio,
    }
}

pub(crate) fn ratio_from_stored_scale_factor(factor: f64, units: document::objects::PlotPaperUnits) -> f64 {
    match units {
        document::objects::PlotPaperUnits::Millimeters => factor / 25.4,
        _ => factor,
    }
}

/// The file format's standard scale for a `paper : drawing` ratio, when it
/// has one. Only the metric ratios exist as standard codes here; an
/// architectural scale is stored as a custom ratio with the same value.
pub(crate) fn standard_scale_for_ratio(paper: f64, drawing: f64) -> Option<document::objects::ScaledType> {
    use document::objects::ScaledType as S;
    const STANDARD: &[(f64, f64, S)] = &[
        (1.0, 1.0, S::OneToOne),
        (1.0, 2.0, S::OneToTwo),
        (1.0, 4.0, S::OneToFour),
        (1.0, 8.0, S::OneToEight),
        (1.0, 10.0, S::OneToTen),
        (1.0, 16.0, S::OneToSixteen),
        (1.0, 20.0, S::OneToTwenty),
        (1.0, 30.0, S::OneToThirty),
        (1.0, 40.0, S::OneToForty),
        (1.0, 50.0, S::OneToFifty),
        (1.0, 100.0, S::OneToHundred),
        (2.0, 1.0, S::TwoToOne),
        (4.0, 1.0, S::FourToOne),
        (8.0, 1.0, S::EightToOne),
        (10.0, 1.0, S::TenToOne),
        (100.0, 1.0, S::HundredToOne),
    ];
    let ratio = paper / drawing;
    STANDARD
        .iter()
        .find(|(p, d, _)| (p / d - ratio).abs() <= 1e-9 * ratio.abs().max(1.0))
        .map(|(_, _, scale)| *scale)
}

/// `12.5000` → `12.5`, `3.0000` → `3`: a fixed-precision number without its
/// trailing zeros, for fields the user reads back.
pub(crate) fn trim_decimals(text: &str) -> String {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text.to_string()
    }
}

/// A scale-list name for a plot scale the drawing has no name for, spelled as
/// the ratio it is (`1:250`, `25.4:1`) so the value survives in the picker
/// instead of collapsing to 1:1.
/// The picker entry for a factor the scale list has no name for: its ratio,
/// or that ratio marked custom when the list already gives the name to
/// another factor. In a metre drawing the list's "1:200" is 5 mm a metre,
/// and a typed 1 mm = 200 units took that name over and plotted at the
/// list's factor, a thousand times off (#5590).
pub(crate) fn custom_scale_entry(scales: &mut Vec<(String, f64)>, factor: f64) -> String {
    let ratio = ratio_scale_name(factor);
    let same = |other: f64| (other - factor).abs() <= 1e-6 * factor.abs().max(1.0);
    let taken = scales.iter().any(|(name, other)| name == &ratio && !same(*other));
    let name = if taken {
        format!("{ratio} ({})", crate::t!("Custom"))
    } else {
        ratio
    };
    scales.retain(|(other_name, other)| other_name != &name || same(*other));
    if !scales.iter().any(|(other_name, _)| other_name == &name) {
        scales.push((name.clone(), factor));
        scales.sort_by(|a, b| a.1.total_cmp(&b.1));
    }
    name
}

pub(crate) fn ratio_scale_name(factor: f64) -> String {
    if factor >= 1.0 {
        format!("{}:1", trim_decimals(&format!("{factor:.4}")))
    } else {
        format!("1:{}", trim_decimals(&format!("{:.4}", 1.0 / factor)))
    }
}

/// The raster format a plot file's extension asks for, `None` for a vector one.
pub(crate) fn raster_file_format(path: &std::path::Path) -> Option<image::ImageFormat> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some(image::ImageFormat::Png),
        "jpg" | "jpeg" => Some(image::ImageFormat::Jpeg),
        "bmp" => Some(image::ImageFormat::Bmp),
        "tif" | "tiff" => Some(image::ImageFormat::Tiff),
        _ => None,
    }
}

/// Write `page` as a raster image at the page's raster DPI (300 when the
/// dialog leaves it blank), so the sheet comes out at print resolution
/// rather than at screen size as JPGOUT/PNGOUT do.
fn plot_page_raster(
    page: &PdfPageInput,
    format: image::ImageFormat,
    path: &std::path::Path,
) -> Result<(), String> {
    let dpi = f64::from(page.options.raster_dpi.unwrap_or(300).clamp(10, 2400));
    let pixels = |mm: f64| ((mm / 25.4 * dpi).round() as u32).max(1);
    let (w, h) = (page.paper_w.max(1.0), page.paper_h.max(1.0));
    let bytes = raster_page(page, pixels(w), pixels(h), format)?;
    write_export(path, &bytes)
}

/// The plot device the dialog currently targets.
pub(crate) fn plot_dialog_device(
    d: &crate::ui::window::plot::PlotDialogState,
) -> crate::output::plot_device::PlotDevice {
    use crate::output::plot_device::PlotDevice;
    if d.to_file {
        PlotDevice::Pdf
    } else {
        match &d.printer {
            Some(name) => PlotDevice::Printer(name.clone()),
            None => PlotDevice::None,
        }
    }
}

/// The dialog's quality for a stored shade-plot resolution level.
fn shade_quality_name(level: document::objects::ShadePlotResolutionLevel) -> &'static str {
    use document::objects::ShadePlotResolutionLevel as Level;
    match level {
        Level::Draft => "Low",
        Level::Presentation | Level::Maximum | Level::Custom => "High",
        Level::Preview | Level::Normal => "Normal",
    }
}

/// The plotter name to store. Same rule as the sheet: a device name the source application
/// wrote (its PDF driver, a plotter `.pc3` we plot to PDF for it) stays as it
/// is while the dialog still points at the same kind of device; a changed
/// device, or one of our own legacy labels, is written in the source application's spelling.
pub(crate) fn device_name_for_settings(
    d: &crate::ui::window::plot::PlotDialogState,
    stored: &document::objects::PlotSettings,
) -> String {
    use crate::output::plot_device::PlotDevice;
    let device = plot_dialog_device(d);
    let image = d.to_file && d.file_image;
    if image != crate::output::plot_device::is_image_device(&stored.printer_name) {
        return if image {
            crate::output::plot_device::IMAGE_DEVICE_NAME.to_string()
        } else {
            device.canonical_name()
        };
    }
    let dwf = d.to_file && d.file_dwf && !image;
    if dwf != crate::output::plot_device::is_dwf_device(&stored.printer_name) {
        return if dwf {
            crate::output::plot_device::DWF_DEVICE_NAME.to_string()
        } else {
            device.canonical_name()
        };
    }
    let (stored_device, keep_stored) = PlotDevice::from_stored_name(&stored.printer_name);
    if keep_stored && stored_device == device {
        stored.printer_name.clone()
    } else {
        device.canonical_name()
    }
}

/// The unprintable margins to store: the drawing's own while neither the
/// sheet nor the device changed (they came from the source application's driver and we have
/// no better source), otherwise what our device reports for the new sheet —
/// the equivalent of the source application's `PAPERUPDATE`.
pub(crate) fn margins_for_settings(
    d: &crate::ui::window::plot::PlotDialogState,
    stored: &document::objects::PlotSettings,
) -> document::objects::PaperMargin {
    use crate::output::plot_device::PlotDevice;
    let device = plot_dialog_device(d);
    let (stored_device, _) = PlotDevice::from_stored_name(&stored.printer_name);
    if paper_unchanged(d, stored) && stored_device == device {
        return stored.margins;
    }
    // A sheet set by size alone, as a plug-in makes one, names no medium and
    // is printable to its edges. Plotting it must not give it margins, also
    // when an earlier plot already named a device: the printable corner is the
    // paper space origin, so everything on the layout would move against the
    // sheet.
    let (width, height) = (stored.paper_width, stored.paper_height);
    if stored.paper_size.is_empty()
        && stored.margins == document::objects::PaperMargin::new(0.0, 0.0, 0.0, 0.0)
        && crate::io::paper_catalog::from_drawing("", width, height).canonical == d.paper
    {
        return stored.margins;
    }
    let margins = device.margins_mm(&plot_dialog_paper(d), &d.custom_papers);
    document::objects::PaperMargin::new(margins.left, margins.bottom, margins.right, margins.top)
}


/// A layout's sheet: its corners in paper units and its size in millimetres.
#[derive(Clone, Copy)]
struct SheetBounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    paper_w: f64,
    paper_h: f64,
    mm_per_unit: f64,
}

/// A published PDF: its page count, its size in bytes, and each sheet's name,
/// width and height in millimetres.
type PublishedPdf = (usize, u64, Vec<(String, f64, f64)>);

/// A written preview: its page count, its size in bytes, the sheet's
/// millimetres, the plot scale and the plot style name.
type PreviewSheet = (usize, u64, (f64, f64), f64, String);

impl OpenCADStudio {
    /// Paper-space units per selected page unit. Layouts use physical units,
    /// so a model's scale list (e.g. 1000 for metres) must stay out of this.
    fn layout_scale_denominator(&self, ps: &document::objects::PlotSettings) -> f64 {
        use crate::io::paper_catalog::PaperUnits;
        use document::objects::{PlotType, ScaledType};

        let units = self.plot_ui.plot_dialog.paper_units;
        let mut mm_per_unit = 1.0;
        if ps.plot_type == PlotType::Layout {
            // Keep an existing sheet's scale across changes of medium (#3131).
            // A fitted plot's computed ratio says nothing about paper space.
            let ratio = ps.scale_numerator / ps.scale_denominator;
            if ps.flags.use_standard_scale {
                if ps.scale_type == ScaledType::OneToOne {
                    mm_per_unit = plot_paper_unit_mm(ps.paper_units);
                }
            } else if ratio.is_finite() && ratio > 1e-12 {
                mm_per_unit = ratio * plot_paper_unit_mm(ps.paper_units);
            }
        }

        // New layouts start at 1 mm per unit. Older versions also wrote that
        // value for 1:1 inch sheets (1 in = 25.4 units). On applying Inches,
        // use the drawing's paper unit for those cases, preserving custom ratios.
        if units == PaperUnits::Inches
            && (ps.plot_type != PlotType::Layout || ps.scale_type == ScaledType::OneToOne)
            && (mm_per_unit - 1.0).abs() < 1e-9
        {
            mm_per_unit = self.tabs[self.active_tab].scene.scale_family_unit_mm();
        }
        units.to_mm(1.0) / mm_per_unit
    }

    /// The plot scale as `paper : drawing` in the dialog's page-setup unit,
    /// with the standard code it names when it names one. The dialog's
    /// factor is per the drawing's scale-family unit (inches for an imperial
    /// drawing, else millimetres) and already includes the drawing-unit
    /// factor; the page setup counts per its own unit. A named ratio is kept
    /// as written when no drawing-unit factor hides inside it — a metre
    /// drawing plotting "1:100" really plots 10 mm per unit, which is what
    /// the file must say — and its standard code is kept even across a
    /// paper-unit conversion, the way the commercial application writes
    /// "1:1" on an inch page setup over a millimetre paper space as
    /// `1 in = 25.4 units`.
    pub(in crate::app) fn dialog_plot_scale_ratio(&self) -> ((f64, f64), Option<document::objects::ScaledType>) {
        let d = &self.plot_ui.plot_dialog;
        let scene = &self.tabs[self.active_tab].scene;
        let factor = plot_dialog_scale_factor(d);
        let conversion = scene.scale_family_unit_mm() / d.paper_units.to_mm(1.0);
        let named = scene.scale_ratio(&d.scale).filter(|(paper, drawing)| {
            (paper / drawing - factor).abs() <= 1e-9 * factor.abs().max(1.0)
        });
        let standard = named.and_then(|(paper, drawing)| standard_scale_for_ratio(paper, drawing));
        let ratio = match named {
            Some((paper, drawing)) if (conversion - 1.0).abs() <= 1e-12 => (paper, drawing),
            _ => {
                let per_unit = (factor * conversion).max(1e-9);
                if per_unit >= 1.0 {
                    (per_unit, 1.0)
                } else {
                    (1.0, 1.0 / per_unit)
                }
            }
        };
        (ratio, standard)
    }

    /// `PAPERUPDATE`: when the printer that just answered does not list the
    /// dialog's sheet, either switch to the printer's default sheet (1) or
    /// keep the sheet and say so (0).
    pub(in crate::app) fn reconcile_sheet_with_printer(&mut self, printer: &str) {
        let d = &self.plot_ui.plot_dialog;
        let Some(caps) = d.printer_media.as_ref() else {
            return;
        };
        if caps.media.is_empty() {
            return;
        }
        let paper = plot_dialog_paper(d);
        if caps.margins_for(&paper).is_some() {
            return;
        }
        let sheet = paper.display();
        if d.paper_update == 1 {
            let Some(default) = caps
                .default_paper
                .clone()
                .or_else(|| caps.media.first().map(|media| media.paper.clone()))
            else {
                return;
            };
            let d = &mut self.plot_ui.plot_dialog;
            d.paper = default.canonical.to_string();
            (d.paper_width_mm, d.paper_height_mm) = default.sheet_mm(plot_dialog_orientation(d));
            let default = default.display();
            self.command_line.push_info(
                crate::tf!(
                    "{printer} does not support {sheet}; switched to its default sheet \
                     {default} (PAPERUPDATE = 1)."
                )
                .as_ref(),
            );
        } else {
            self.command_line.push_info(
                crate::tf!(
                    "{printer} does not support {sheet}; the sheet is kept (PAPERUPDATE = 0)."
                )
                .as_ref(),
            );
        }
    }

    /// Spell the picked scale in the custom fields.
    pub(in crate::app) fn refresh_custom_scale_fields(&mut self) {
        let (paper, drawing) = if self.plot_ui.plot_dialog.area == "Layout" {
            (1.0, self.layout_scale_denominator(&self.dialog_base_settings()))
        } else {
            self.dialog_plot_scale_ratio().0
        };
        let d = &mut self.plot_ui.plot_dialog;
        d.custom_scale_paper = trim_decimals(&format!("{paper:.6}"));
        d.custom_scale_drawing = trim_decimals(&format!("{drawing:.6}"));
    }

    /// Make the typed custom ratio the plot scale: the scale list's name for
    /// it when it has one, else the ratio itself.
    pub(in crate::app) fn adopt_custom_scale(&mut self) {
        let d = &self.plot_ui.plot_dialog;
        if d.area == "Layout" {
            return;
        }
        // Each side of the ratio is a factor: arithmetic, no unit name.
        let factor = |text: &str| {
            crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Scalar)
        };
        let (Ok(paper), Ok(drawing)) = (
            factor(&d.custom_scale_paper),
            factor(&d.custom_scale_drawing),
        ) else {
            return;
        };
        if !(paper > 0.0 && drawing > 0.0 && paper.is_finite() && drawing.is_finite()) {
            return;
        }
        let conversion =
            self.tabs[self.active_tab].scene.scale_family_unit_mm() / d.paper_units.to_mm(1.0);
        let factor = paper / drawing / conversion;
        let d = &mut self.plot_ui.plot_dialog;
        d.scale = scale_name_for_factor(&d.scales, factor)
            .unwrap_or_else(|| custom_scale_entry(&mut d.scales, factor));
    }

    /// Millimetres on the page per drawing unit at the dialog's scale. Its
    /// factor counts paper in the drawing's scale-family unit, which is an
    /// inch for an imperial drawing.
    fn dialog_plot_mm_per_unit(&self) -> f64 {
        plot_dialog_scale_factor(&self.plot_ui.plot_dialog)
            * self.tabs[self.active_tab].scene.scale_family_unit_mm()
    }

    pub(in crate::app) fn dialog_plot_offsets_mm(&self) -> (f64, f64) {
        let d = &self.plot_ui.plot_dialog;
        let millimetres = |offset: &str| {
            d.paper_units
                .to_mm(d.paper_units.read(offset).unwrap_or(0.0))
        };
        (millimetres(&d.offset_x), millimetres(&d.offset_y))
    }

    /// The plot origin in millimetres from the sheet's corner: the dialog's
    /// offsets in the page-setup unit, counted from the printable area's
    /// corner unless `PLOTOFFSET` says from the paper edge.
    pub(in crate::app) fn dialog_plot_origin_mm(&self) -> (f64, f64) {
        let (x, y) = self.dialog_plot_offsets_mm();
        if self.plot_ui.plot_dialog.plot_offset_from_edge {
            return (x, y);
        }
        let (left, bottom, ..) = self.dialog_margins_mm();
        (x + left, y + bottom)
    }

    /// The unprintable margins of the dialog's sheet as they lie on the
    /// page, `(left, bottom, right, top)` in millimetres.
    pub(in crate::app) fn dialog_margins_mm(&self) -> (f64, f64, f64, f64) {
        let ps = self.plot_settings_from_dialog(self.dialog_base_settings());
        let m = ps.margins;
        crate::scene::rotated_margins((m.left, m.bottom, m.right, m.top), ps.rotation.to_code())
    }

    /// The settings the dialog edits on top of: the named page setup it was
    /// loaded from, else the active layout's own, else a fresh metric sheet.
    /// Everything the dialog has no control for (viewport-border and
    /// paper-update flags, the plot view handle, the paper unit that fixes
    /// the layout's coordinate system) is carried over from here untouched.
    pub(in crate::app) fn dialog_base_settings(&self) -> document::objects::PlotSettings {
        use document::objects::{PlotPaperUnits, PlotSettings};
        let scene = &self.tabs[self.active_tab].scene;
        self.plot_ui.plot_setup_template
            .clone()
            .or_else(|| scene.session.plot_settings_for(&scene.session.current_layout))
            .unwrap_or_else(|| {
                let mut settings = PlotSettings::new("");
                settings.paper_units = PlotPaperUnits::Millimeters;
                settings
            })
    }

    /// The page setup the dialog describes, written the way the file format
    /// expects it: the portrait medium with the orientation in `rotation`,
    /// standard scales by their code, custom ones as a readable ratio in the
    /// layout's own paper unit. Named page setups and the layout's embedded
    /// settings both come from here so the two can never drift apart.
    pub(in crate::app) fn plot_settings_from_dialog(
        &self,
        mut ps: document::objects::PlotSettings,
    ) -> document::objects::PlotSettings {
        use crate::io::paper_catalog::Orientation;
        use document::objects::{
            PlotPaperUnits, PlotType, ScaledType, ShadePlotMode, ShadePlotResolutionLevel,
        };
        let d = &self.plot_ui.plot_dialog;
        // Names and margins are decided against the stored settings before
        // any field is overwritten.
        let paper_size = paper_name_for_settings(d, &ps);
        let printer_name = device_name_for_settings(d, &ps);
        let margins = margins_for_settings(d, &ps);
        let same_medium = paper_unchanged(d, &ps) && ps.paper_width > 0.0 && ps.paper_height > 0.0;
        ps.paper_size = paper_size;
        ps.printer_name = printer_name;
        ps.margins = margins;
        // An unchanged sheet keeps the medium exactly as the drawing stores
        // it — its driver's precise dimensions in the orientation the driver
        // defines it (a PDF driver lists landscape media of its own) — and
        // only the rotation says how the sheet is plotted on it. A new
        // selection is written as the catalogue's portrait medium.
        let natural = if same_medium {
            if ps.paper_width > ps.paper_height {
                Orientation::Landscape
            } else {
                Orientation::Portrait
            }
        } else {
            let (width, height) = plot_dialog_paper(d).portrait_mm();
            ps.paper_width = width.max(1.0);
            ps.paper_height = height.max(1.0);
            Orientation::Portrait
        };
        ps.rotation = plot_dialog_rotation(d, natural);
        let layout_area = d.area == "Layout";
        let layout_scale = layout_area.then(|| self.layout_scale_denominator(&ps));
        ps.plot_type = match d.area.as_str() {
            "Window" => PlotType::Window,
            "Layout" => PlotType::Layout,
            "Display" => PlotType::LastScreenDisplay,
            "Limits" => PlotType::Limits,
            area if area.starts_with("View: ") => PlotType::View,
            _ => PlotType::Extents,
        };
        ps.plot_view_name = d.area.strip_prefix("View: ").unwrap_or("").to_string();
        if d.area == "Window" {
            if let Some((x0, y0, x1, y1)) = self.plot_ui.plot_window {
                ps.set_plot_window(x0, y0, x1, y1);
            }
        }
        ps.flags.plot_centered = d.center && !layout_area;
        // The file keeps millimetres. A Layout offset is relative to the
        // printable corner, like the saved CAD page setup it came from.
        let (origin_x, origin_y) = self.dialog_plot_offsets_mm();
        ps.origin_x = origin_x;
        ps.origin_y = origin_y;
        ps.paper_units = match d.paper_units {
            crate::io::paper_catalog::PaperUnits::Inches => PlotPaperUnits::Inches,
            crate::io::paper_catalog::PaperUnits::Millimeters => PlotPaperUnits::Millimeters,
        };
        if let Some(denominator) = layout_scale {
            ps.scale_type = ScaledType::OneToOne;
            ps.flags.use_standard_scale = false;
            ps.scale_numerator = 1.0;
            ps.scale_denominator = denominator;
            ps.standard_scale_factor = stored_scale_factor(1.0 / denominator, ps.paper_units);
        } else if d.fit_to_paper {
            ps.set_scale_to_fit();
            // The commercial application marks fitted plots with the
            // "standard scale" bit and leaves the ratio it computed.
            ps.flags.use_standard_scale = true;
        } else {
            let ((numerator, denominator), standard) = self.dialog_plot_scale_ratio();
            // The commercial application leaves the "standard scale" bit
            // clear even for a standard code and keeps the ratio in the
            // numerator/denominator pair; readers that trust the bit would
            // otherwise take the stored factor as the ratio itself.
            ps.scale_type = standard.unwrap_or(ScaledType::CustomScale);
            ps.flags.use_standard_scale = false;
            ps.scale_numerator = numerator;
            ps.scale_denominator = denominator;
            ps.standard_scale_factor = stored_scale_factor(numerator / denominator, ps.paper_units);
        }
        ps.current_style_sheet = d.style_name.clone();
        ps.flags.scale_lineweights = d.scale_lw;
        ps.flags.print_lineweights = d.lineweights;
        ps.flags.plot_plot_styles = d.apply_plot_styles;
        ps.flags.show_plot_styles = d.show_plot_styles;
        ps.flags.draw_viewports_first = d.paperspace_last;
        ps.flags.plot_hidden = d.hide_paperspace;
        ps.shade_plot_mode = match d.shade.as_str() {
            "2D Wireframe" | "3D Wireframe" => ShadePlotMode::Wireframe,
            "Hidden Line" => ShadePlotMode::Hidden,
            "As displayed" => ShadePlotMode::AsDisplayed,
            _ => ShadePlotMode::Rendered,
        };
        // The picker names three of the six stored levels, so a level it
        // still describes stays, a custom resolution with it.
        if shade_quality_name(ps.shade_plot_resolution) != d.quality {
            ps.shade_plot_resolution = match d.quality.as_str() {
                "Low" => ShadePlotResolutionLevel::Draft,
                "High" => ShadePlotResolutionLevel::Presentation,
                _ => ShadePlotResolutionLevel::Normal,
            };
            ps.shade_plot_dpi = 300;
        }
        ps
    }

    /// Write the dialog's page setup into the active layout. No-op on the
    /// Model tab (which has no paper layout). Marks the tab dirty and
    /// re-tessellates the sheet. Called by the Plot dialog's Set current action.
    pub(in crate::app) fn apply_plot_page_settings(&mut self) {
        let i = self.active_tab;
        let layout_name = self.tabs[i].scene.session.current_layout.clone();
        let ps = self.plot_settings_from_dialog(self.dialog_base_settings());
        let transparency = self.plot_ui.plot_dialog.transparency;
        if layout_name == "Model" {
            // Model keeps its page setup too (#1620); it has no sheet limits.
            self.tabs[i]
                .scene
                .set_layout_plot_settings(&layout_name, &ps);
            self.tabs[i]
                .scene
                .set_layout_plot_transparency(&layout_name, transparency);
            self.tabs[i].dirty = true;
            return;
        }
        let (w, h) = plot_dialog_sheet_mm(&self.plot_ui.plot_dialog);
        let plot_area = self.plot_ui.plot_dialog.area.clone();
        let center = ps.flags.plot_centered;
        let rotation = ps.rotation.to_degrees() as i32;
        self.tabs[i]
            .scene
            .set_layout_plot_settings(&layout_name, &ps);
        self.tabs[i]
            .scene
            .set_layout_plot_transparency(&layout_name, transparency);
        self.fit_layout_limits(&layout_name);

        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry_no_blocks();
        // Reopening Plot on the same layout reuses the dialog. Base further
        // edits on the scale just applied, including a change of plot area.
        self.plot_ui.plot_setup_template = Some(ps);
        let summary = crate::tf!(
            "Page setup: {w:.1}×{h:.1} mm  area={plot_area}  \
             center={center}  rot={rotation}°"
        );
        let units = self.plot_ui.plot_dialog.paper_units;
        if units == crate::io::paper_catalog::PaperUnits::Inches {
            let inches = |mm| trim_decimals(&format!("{:.4}", units.from_mm(mm)));
            self.command_line
                .push_info(&format!("{} × {} in  —  {summary}", inches(w), inches(h)));
        } else {
            self.command_line.push_info(summary.as_ref());
        }
    }

    /// Set the limits of the layout `name` to the sheet that the plot dialog
    /// has just written into it.
    ///
    /// Layout limits are the sheet in paper-space units, which its settings
    /// define, placed the way the commercial application places it: the
    /// printable area's corner is the paper space origin, so the sheet starts
    /// at minus its displayed margins.
    pub(in crate::app) fn fit_layout_limits(&mut self, name: &str) {
        let scene = &mut self.tabs[self.active_tab].scene;
        let Some(ps) = scene.session.plot_settings_for(name) else {
            return;
        };
        let (w, h) = plot_dialog_sheet_mm(&self.plot_ui.plot_dialog);
        let m = ps.margins;
        let (left, bottom, ..) = crate::scene::rotated_margins(
            (m.left, m.bottom, m.right, m.top),
            ps.rotation.to_code(),
        );
        for obj in scene.session.document.objects.values_mut() {
            if let document::objects::ObjectType::Layout(layout) = obj {
                if layout.name == name {
                    let units_per_mm = crate::scene::Scene::layout_unit_factor(layout).max(1e-9);
                    let (x0, y0) = (-left * units_per_mm, -bottom * units_per_mm);
                    let (lw, lh) = (w * units_per_mm, h * units_per_mm);
                    // A centred window plot puts the sheet around the window.
                    let ((x0, y0), (x1, y1)) = if layout.plot_type == 4 && ps.flags.plot_centered {
                        crate::scene::Scene::layout_sheet(layout)
                            .unwrap_or(((x0, y0), (x0 + lw, y0 + lh)))
                    } else {
                        ((x0, y0), (x0 + lw, y0 + lh))
                    };
                    layout.min_limits = (x0, y0);
                    layout.max_limits = (x1, y1);
                    layout.min_extents = (x0, y0, 0.0);
                    layout.max_extents = (x1, y1, 0.0);
                    break;
                }
            }
        }
    }

    /// Refresh the paper/scale context from the active layout without
    /// disturbing the device the user plotted with. Shared by the dialog's
    /// export continuation and the direct `EXPORTPDF <path>` form.
    pub(in crate::app) fn refresh_current_plot_context(&mut self) {
        let i = self.active_tab;
        if self.tabs[i].scene.session.current_layout == "Model" {
            self.plot_ui.plot_dialog.paper_space = false;
            // Layout is a paper-only plot area. Its saved fixed scale can put
            // every model object outside the sheet, making direct PREVIEW and
            // SVG/PDF export look blank. Match the Plot dialog's existing
            // normalization instead of carrying that state into Model.
            if self.plot_ui.plot_dialog.area == "Layout" {
                self.plot_ui.plot_dialog.area = "Extents".into();
                self.normalize_common_plot_dialog();
            }
            return;
        }
        self.plot_ui.plot_dialog.paper_space = true;
        self.plot_ui.plot_dialog.scales = self.tabs[i]
            .scene
            .scale_list()
            .into_iter()
            .map(|(name, _, factor)| (name, factor))
            .collect();
        let kept_printer = self.plot_ui.plot_dialog.printer.clone();
        let kept_to_file = self.plot_ui.plot_dialog.to_file;
        if let Some(settings) = self.tabs[i].scene.session.effective_plot_settings() {
            self.load_plotsettings_into_dialog(&settings);
        }
        self.plot_ui.plot_dialog.printer = kept_printer;
        self.plot_ui.plot_dialog.to_file = kept_to_file;
    }

    /// Write `path` through the same page pipeline the plot dialog uses, with
    /// no dialog and no background task, so a script gets the file before the
    /// command returns. `all_layouts` exports every paper layout instead of
    /// only the current one.
    ///
    /// Returns the page count, byte size and the first page's sheet size in
    /// millimetres.
    pub(in crate::app) fn export_pdf_direct(
        &mut self,
        path: &std::path::Path,
        all_layouts: bool,
    ) -> Result<(usize, u64, (f64, f64)), String> {
        let pages = self.direct_export_pages(all_layouts)?;
        let style = self.dialog_plot_style(&self.plot_ui.plot_dialog);
        if !all_layouts {
            self.validate_geopdf_page(&pages[0])?;
        }
        crate::output::pdf_export::export_plot_pdf_pages(&pages, path, style.as_ref())?;
        let bytes = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
        let sheet = pages
            .first()
            .map(|page| (page.paper_w, page.paper_h))
            .unwrap_or((0.0, 0.0));
        Ok((pages.len(), bytes, sheet))
    }

    /// [`Self::export_pdf_direct`] writing a DWF file: one sheet for each
    /// page, under its layout's name.
    ///
    /// Returns the sheet count, byte size and the first sheet's size in
    /// millimetres.
    pub(in crate::app) fn export_dwf_direct(
        &mut self,
        path: &std::path::Path,
        all_layouts: bool,
    ) -> Result<(usize, u64, (f64, f64)), String> {
        let scene = &self.tabs[self.active_tab].scene;
        let names: Vec<String> = if all_layouts {
            scene
                .layout_names()
                .into_iter()
                .filter(|name| name != "Model")
                .collect()
        } else {
            vec![scene.session.current_layout.clone()]
        };
        let pages = self.direct_export_pages(all_layouts)?;
        let style = self.dialog_plot_style(&self.plot_ui.plot_dialog);
        let sheets: Vec<crate::output::dwf_export::DwfSheet> = pages
            .iter()
            .zip(names.iter())
            .map(|(page, name)| crate::output::dwf_export::DwfSheet {
                name: name.as_str(),
                page,
            })
            .collect();
        crate::output::dwf_export::export_dwf_pages(&sheets, path, style.as_ref())?;
        let bytes = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
        let sheet = pages
            .first()
            .map(|page| (page.paper_w, page.paper_h))
            .unwrap_or((0.0, 0.0));
        Ok((sheets.len(), bytes, sheet))
    }

    /// The pages a direct export writes: the current layout's, or one for
    /// every paper layout.
    fn direct_export_pages(&mut self, all_layouts: bool) -> Result<Vec<PdfPageInput>, String> {
        let pages = if all_layouts {
            let i = self.active_tab;
            let saved = self.take_print_all_choices();
            self.print_all.print_all_layouts = self.tabs[i]
                .scene
                .layout_names()
                .into_iter()
                .filter(|name| name != "Model")
                .map(|name| (name, true))
                .collect();
            let result = self.print_all_pages();
            self.restore_print_all_choices(saved);
            let pages = result?;
            if pages.is_empty() {
                return Err(
                    crate::t!("Nothing to plot: the drawing has no paper layouts.").into_owned(),
                );
            }
            pages
        } else {
            self.before_plot();
            self.refresh_current_plot_context();
            vec![self.direct_plot_page().ok_or_else(|| {
                crate::t!("Nothing to plot: model space contains no printable geometry.")
                    .into_owned()
            })?]
        };
        Ok(pages)
    }

    /// Publish named layouts into one PDF, each with its own page setup, and
    /// return each sheet's size so the caller can report per-sheet status.
    pub(in crate::app) fn export_pdf_layout_names(
        &mut self,
        path: &std::path::Path,
        names: &[String],
    ) -> Result<PublishedPdf, String> {
        if names.is_empty() {
            return Err(
                crate::t!("Nothing to publish: no paper layouts were selected.").into_owned(),
            );
        }
        let saved = self.take_print_all_choices();
        self.print_all.print_all_layouts = names.iter().cloned().map(|name| (name, true)).collect();
        let result = self.print_all_pages();
        self.restore_print_all_choices(saved);
        let pages = result?;
        if pages.is_empty() {
            return Err(crate::t!("Nothing to publish: no page could be built.").into_owned());
        }
        let style = self.dialog_plot_style(&self.plot_ui.plot_dialog);
        crate::output::pdf_export::export_plot_pdf_pages(&pages, path, style.as_ref())?;
        let bytes = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
        let sheets = names
            .iter()
            .zip(pages.iter())
            .map(|(name, page)| (name.clone(), page.paper_w, page.paper_h))
            .collect();
        Ok((pages.len(), bytes, sheets))
    }

    /// Write a vector preview of the current layout through the same page and
    /// plot-style pipeline PLOT uses. Returns page count, byte size, the first
    /// sheet's millimetres, the plot scale and the style name (if any).
    pub(in crate::app) fn export_preview_svg(
        &mut self,
        path: &std::path::Path,
    ) -> Result<PreviewSheet, String> {
        self.before_plot();
        self.refresh_current_plot_context();
        let page = self.direct_plot_page().ok_or_else(|| {
            crate::t!("Nothing to preview: the layout contains no printable geometry.").into_owned()
        })?;
        let style = self.dialog_plot_style(&self.plot_ui.plot_dialog);
        let style_name = if self.plot_ui.plot_dialog.style_name.is_empty() {
            "None".to_string()
        } else {
            self.plot_ui.plot_dialog.style_name.clone()
        };
        let (paper_w, paper_h, scale) = (page.paper_w, page.paper_h, page.scale as f64);
        crate::output::svg_export::export_svg_pages(&[page], path, style.as_ref())?;
        let bytes = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
        Ok((1, bytes, (paper_w, paper_h), scale, style_name))
    }

    pub(in crate::app) fn on_plot_export_path_some(
        &mut self,
        path: std::path::PathBuf,
    ) -> Task<Message> {
        let is_svg = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"));
        let is_dwf = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dwf"));
        let raster = raster_file_format(&path);
        self.settle_for_plot();
        self.refresh_current_plot_context();
        let Some(page) = self.direct_plot_page() else {
            self.command_line.push_error(
                crate::t!("Nothing to plot: model space contains no printable geometry.").as_ref(),
            );
            return Task::none();
        };
        if !is_svg && !is_dwf && raster.is_none() {
            if let Err(error) = self.validate_geopdf_page(&page) {
                self.command_line.push_error(&error);
                return Task::none();
            }
        }
        let worker_path = path.clone();
        let open_when_done = self.plot_ui.plot_dialog.open_when_done;
        let sheet = self.tabs[self.active_tab].scene.session.current_layout.clone();
        let work = move || {
            // SVG and DWF share the plot page with PDF: pick the writer from
            // the chosen extension.
            let result = if let Some(format) = raster {
                plot_page_raster(&page, format, &worker_path)
            } else if is_svg {
                crate::output::svg_export::export_svg(&page, &worker_path)
            } else if is_dwf {
                crate::output::dwf_export::export_dwf(&page, &sheet, &worker_path)
            } else {
                crate::output::pdf_export::export_plot_pdf(&page, &worker_path)
            };
            if result.is_ok() && open_when_done {
                // A viewer that cannot start leaves the file written all the same.
                let _ = crate::output::print_to_printer::open_in_viewer(&worker_path);
            }
            result
                .map(|_| crate::tf!("Exported: {}", worker_path.display()).into_owned())
                .map_err(|e| crate::tf!("Export failed: {e}").into_owned())
        };
        self.run_plot_work(self.plot_ui.plot_dialog.background, false, work)
    }

    /// Export the pending Extents/Window/Display area using the same clipped
    /// render path in model space and paper space.
    pub(in crate::app) fn on_plot_window_export_path_some(
        &mut self,
        path: std::path::PathBuf,
    ) -> Task<Message> {
        let is_svg = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"));
        let is_dwf = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dwf"));
        let raster = raster_file_format(&path);
        self.settle_for_plot();
        let job = match self.plot_ui.plot_dialog.area.as_str() {
            "Display" => self.display_plot_job(),
            "Extents" => self.extents_plot_job(),
            _ => self.window_plot_job(),
        };
        let Some(page) = job else {
            self.command_line
                .push_error(crate::t!("Plot area is empty. Pick a larger window.").as_ref());
            return Task::none();
        };
        if !is_svg && !is_dwf && raster.is_none() {
            if let Err(error) = self.validate_geopdf_page(&page) {
                self.command_line.push_error(&error);
                return Task::none();
            }
        }
        let worker_path = path.clone();
        self.close_active_modal();
        let open_when_done = self.plot_ui.plot_dialog.open_when_done;
        let sheet = self.tabs[self.active_tab].scene.session.current_layout.clone();
        let work = move || {
            let result = if let Some(format) = raster {
                plot_page_raster(&page, format, &worker_path)
            } else if is_svg {
                crate::output::svg_export::export_svg(&page, &worker_path)
            } else if is_dwf {
                crate::output::dwf_export::export_dwf(&page, &sheet, &worker_path)
            } else {
                crate::output::pdf_export::export_plot_pdf(&page, &worker_path)
            };
            if result.is_ok() && open_when_done {
                // A viewer that cannot start leaves the file written all the same.
                let _ = crate::output::print_to_printer::open_in_viewer(&worker_path);
            }
            result
                .map(|_| {
                    crate::tf!(
                        "Plotted window to {}",
                        worker_path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                    )
                    .into_owned()
                })
                .map_err(|e| crate::tf!("Plot failed: {e}").into_owned())
        };
        self.run_plot_work(self.plot_ui.plot_dialog.background, false, work)
    }

    pub(in crate::app) fn report_plot_result(&mut self, result: Result<String, String>, reopen_plot: bool) {
        match result {
            Ok(message) => self.command_line.push_info(&message),
            Err(error) => self.command_line.push_error(&error),
        }
        if reopen_plot {
            self.active_modal = self.modal_behind_preview();
            // A desktop preview drew its sheet: show it in the Plot Preview window.
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(page) = crate::output::print_to_printer::take_preview_page() {
                self.plot_ui.plot_preview = Some(iced::widget::image::Handle::from_rgba(
                    page.width,
                    page.height,
                    page.pixels.to_vec(),
                ));
                self.active_modal = Some(crate::app::ModalKind::PlotPreview);
                self.reset_modal_geometry();
            }
        }
    }

    /// What every plot does before it reads the drawing: the plugins that
    /// asked for it finish the last change, and the fields get the plot time.
    ///
    /// False when references of the drawing are missing or out of date, which
    /// the command line then names.
    pub(in crate::app) fn before_plot(&mut self) -> bool {
        self.settle_for_plot();
        self.stamp_plot_fields();
        self.warn_of_references_before_plot()
    }

    /// Name the references that the plot does not show as their files are now.
    /// True when there are none.
    fn warn_of_references_before_plot(&mut self) -> bool {
        use crate::io::xref_model::RefStatus;
        let tab = &self.tabs[self.active_tab];
        let base_dir = tab
            .current_path
            .as_ref()
            .and_then(|path| path.parent())
            .map_or_else(|| std::path::PathBuf::from("."), std::path::Path::to_path_buf);
        let mut entries = crate::io::xref::collect_own_entries(
            &tab.scene.session.document,
            &base_dir,
            tab.xref_unloaded.as_set(),
            &tab.xref_stat_cache.0,
        );
        crate::io::xref::apply_native_source_status(&mut entries, tab.ifccad_session.as_ref());
        // What the last load said of a file that is there.
        let report = &tab.xref_report;
        let mut missing: Vec<&str> = Vec::new();
        let mut outdated: Vec<&str> = Vec::new();
        for entry in &entries {
            let unread = || report.iter().any(|(name, _, status)| *name == entry.name && *status == "failed");
            if matches!(entry.status, RefStatus::Loaded | RefStatus::Stale) {
                let below = tab.xref_missing_below.get(&entry.key);
                missing.extend(below.into_iter().flatten().map(String::as_str));
            }
            match entry.status {
                RefStatus::NotFound | RefStatus::Failed => missing.push(&entry.name),
                RefStatus::Stale if unread() => missing.push(&entry.name),
                RefStatus::Stale => outdated.push(&entry.name),
                _ => {}
            }
        }
        let mut named = rustc_hash::FxHashSet::default();
        missing.retain(|name| named.insert(*name));
        let list = |names: &[&str]| {
            const SHOWN: usize = 10;
            let mut text = names[..names.len().min(SHOWN)].join(", ");
            if names.len() > SHOWN {
                text += &format!(" … (+{})", names.len() - SHOWN);
            }
            text
        };
        let complete = missing.is_empty() && outdated.is_empty();
        let mut warnings = Vec::new();
        if !missing.is_empty() {
            let names = list(&missing);
            warnings.push(crate::tf!(
                "References missing in the plot, their files were not found or could not be read: {names}"
            ));
        }
        if !outdated.is_empty() {
            let names = list(&outdated);
            warnings.push(crate::tf!(
                "References plotted as they were last loaded, not as their files are now: {names}. Reload them and plot again."
            ));
        }
        for text in warnings {
            self.command_line.push_warning(text.as_ref());
        }
        complete
    }

    /// A plot shows the drawing once: it waits for what is still on its way, from
    /// the plugins and of the point clouds.
    fn settle_for_plot(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        self.settle_plugins(self.active_tab, super::plugins_settle::Waits::Plot);
        self.finish_cloud_reads();
    }

    /// A plot gives its fields (PlotDate) the plot time, as the reference
    /// stores it; the hosts are redrawn before the plot reads the scene.
    fn stamp_plot_fields(&mut self) {
        let i = self.active_tab;
        let hosts = crate::entities::field::stamp_plot_fields(&mut self.tabs[i].scene.session.document);
        if !hosts.is_empty() {
            self.tabs[i].scene.bump_text_hosts(&hosts);
            self.tabs[i].dirty = true;
        }
    }

    /// Make `name` the current layout of tab `i` for plotting it. While a
    /// sheet plots it is the current layout, so its CTAB fields (sheet
    /// numbers in a title block) read its name.
    pub(in crate::app) fn enter_plot_layout(&mut self, i: usize, name: &str) {
        let scene = &mut self.tabs[i].scene;
        scene.session.current_layout = name.to_string();
        scene.session.active_viewport = None;
        scene.load_current_layout_state();
        let block = scene.current_layout_block_handle();
        let hosts = crate::entities::field::stamp_layout_plot_fields(
            &mut scene.session.document,
            name,
            block,
        );
        if !hosts.is_empty() {
            scene.bump_text_hosts(&hosts);
            self.tabs[i].dirty = true;
        }
    }

    /// Points the camera the way the page of `layout` plots. The Model tab plots as it
    /// was left, or as it shows where `shown`, the layout on the screen and its
    /// camera, is that one. A sheet has a view only where it plots by its display.
    pub(in crate::app) fn aim_at_plotted_layout(
        &mut self,
        layout: &str,
        shown: (&str, &crate::scene::view::camera::Camera),
    ) {
        let scene = &mut self.tabs[self.active_tab].scene;
        let is_model = layout.eq_ignore_ascii_case("Model");
        if is_model && shown.0 == "Model" {
            *scene.view_state.camera.borrow_mut() = shown.1.clone();
        } else if is_model || self.plot_ui.plot_dialog.area == "Display" {
            scene.restore_saved_camera();
        }
    }

    /// The pages of `sheets` in the active drawing, each layout plotted with
    /// its own page setup or with the page setup given beside it.
    pub(in crate::app) fn plot_layout_pages(
        &mut self,
        sheets: &[(String, Option<SheetSetup>)],
    ) -> Result<Vec<crate::output::pdf_export::PdfPageInput>, String> {
        let i = self.active_tab;
        let original_layout = self.tabs[i].scene.session.current_layout.clone();
        let original_viewport = self.tabs[i].scene.session.active_viewport;
        let original_psltscale = self.tabs[i]
            .scene
            .session.document
            .header
            .paper_space_linetype_scaling;
        let original_plimcheck = self.tabs[i].scene.session.document.header.paper_space_limit_check;
        let original_dialog = self.plot_ui.plot_dialog.clone();
        let original_style = self.plot_style_panel.active_plot_style.clone();
        let original_window = self.plot_ui.plot_window;
        let original_setup = self.plot_ui.plot_setup_template.clone();
        let original_camera = self.tabs[i].scene.view_state.camera.borrow().clone();
        let original_camera_generation = self.tabs[i].scene.epochs.camera_generation;
        let override_dialog = self
            .print_all.print_all_settings_override
            .then(|| original_dialog.clone());
        let override_style = self
            .print_all.print_all_settings_override
            .then(|| original_style.clone());
        // Plot style tables the sheets name that could not be found.
        let mut missing_styles: Vec<String> = Vec::new();
        let result = (|| {
            let mut pages = Vec::with_capacity(sheets.len());
            for (name, setup) in sheets {
                let page_setup = match setup {
                    Some(setup) => setup.settings.clone(),
                    None => self.tabs[i].scene.session.plot_settings_for(name).ok_or_else(|| {
                        crate::tf!("Layout '{name}' has no page setup.").into_owned()
                    })?,
                };
                self.enter_plot_layout(i, name);
                // A page setup given for the sheet wins over the shared
                // Print All options, which stand in for the layout's own.
                let override_dialog = override_dialog.as_ref().filter(|_| setup.is_none());
                if let Some(dialog) = override_dialog {
                    self.plot_ui.plot_dialog = dialog.clone();
                    self.plot_style_panel.active_plot_style = override_style.clone().flatten();
                    self.plot_ui.plot_window = original_window;
                } else {
                    // A sheet list can name model space.
                    self.plot_ui.plot_dialog.paper_space = name != "Model";
                    self.plot_ui.plot_window = None;
                    self.plot_ui.plot_dialog.window = None;
                    self.load_plotsettings_into_dialog(&page_setup);
                }
                let ratio = setup.as_ref().and_then(|setup| setup.sheet_ratio);
                if ratio.is_some() && self.plot_ui.plot_dialog.area == "Layout" {
                    // The whole sheet goes to the middle of the other paper;
                    // the layout's own offset is part of the sheet already.
                    let own = self.tabs[i].scene.session.plot_settings_for(name);
                    let (x, y) = own.map_or((0.0, 0.0), |own| (own.origin_x, own.origin_y));
                    let d = &mut self.plot_ui.plot_dialog;
                    d.offset_x = d.paper_units.from_mm(x).to_string();
                    d.offset_y = d.paper_units.from_mm(y).to_string();
                }
                let dialog = self.plot_ui.plot_dialog.clone();
                self.aim_at_plotted_layout(name, (&original_layout, &original_camera));
                // A table that is not found plots as no table at all (object
                // colours and lineweights, `dialog_plot_style` is then None);
                // the user is told once, after the last sheet.
                if dialog.style_missing
                    && dialog.apply_plot_styles
                    && !missing_styles
                        .iter()
                        .any(|seen| seen.eq_ignore_ascii_case(&dialog.style_name))
                {
                    missing_styles.push(dialog.style_name.clone());
                }
                let area_page = match dialog.area.as_str() {
                    "Display" => self.display_plot_job(),
                    "Extents" => self.extents_plot_job(),
                    "Limits" => self.limits_plot_job(),
                    "Window" => self.window_plot_job(),
                    area if area.starts_with("View: ") => {
                        self.named_view_plot_job(area.trim_start_matches("View: "))
                    }
                    _ => None,
                };
                let page = if dialog.area == "Layout" {
                    self.layout_plot_page_at("Layout", ratio)
                } else {
                    area_page.ok_or_else(|| {
                        crate::tf!("Layout '{name}' plot area is empty.").into_owned()
                    })?
                };
                pages.push(page);
            }
            Ok(pages)
        })();
        self.tabs[i].scene.session.current_layout = original_layout;
        self.tabs[i].scene.session.active_viewport = original_viewport;
        self.tabs[i]
            .scene
            .session.document
            .header
            .paper_space_linetype_scaling = original_psltscale;
        self.tabs[i].scene.session.document.header.paper_space_limit_check = original_plimcheck;
        self.plot_ui.plot_dialog = original_dialog;
        self.plot_style_panel.active_plot_style = original_style;
        self.plot_ui.plot_window = original_window;
        self.plot_ui.plot_setup_template = original_setup;
        *self.tabs[i].scene.view_state.camera.borrow_mut() = original_camera;
        self.tabs[i].scene.epochs.camera_generation = original_camera_generation;
        self.warn_plot_style_missing(&missing_styles);
        result
    }

    /// Say once which plot style tables were not found. The plot goes on
    /// without a table, so object colours and lineweights are used.
    pub(in crate::app) fn warn_plot_style_missing(&mut self, names: &[String]) {
        if names.is_empty() {
            return;
        }
        let names = names
            .iter()
            .map(|name| format!("'{name}'"))
            .collect::<Vec<_>>()
            .join(", ");
        self.command_line.push_warning(
            crate::tf!(
                "Plot style table {names} is not loaded; plotting with object colors and lineweights."
            )
            .as_ref(),
        );
    }

    pub(in crate::app) fn run_print_all_work<F>(&mut self, background: bool, work: F) -> Task<Message>
    where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        if background {
            background_task(crate::t!("Print all"), work, |v0| Message::Print(PrintMsg::AllFinished(v0)))
        } else {
            Task::done(Message::Print(PrintMsg::AllFinished(work())))
        }
    }

    pub(in crate::app) fn run_plot_work<F>(&mut self, background: bool, reopen_plot: bool, work: F) -> Task<Message>
    where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        if background {
            background_task(crate::t!("Plot"), work, move |result| {
                Message::Background(BackgroundMsg::BackgroundIoFinished(result, reopen_plot))
            })
        } else {
            let result = work();
            self.report_plot_result(result, reopen_plot);
            Task::none()
        }
    }

    /// PNGOUT / JPGOUT / BMPOUT / TIFOUT: `handles` drawn as they plot,
    /// fitted into an image the size of the drawing area, on white.
    /// SVGOUT: `handles` as the clipboard's SVG, in drawing coordinates
    /// (one drawing unit to one millimetre, the drawing's origin kept).
    /// WMFOUT: the same outlines as a placeable Windows metafile, fitted
    /// tight round them, white drawn black.
    pub(in crate::app) fn raster_out(
        &mut self,
        cmd: &str,
        handles: &[document::Handle],
    ) -> Task<Message> {
        type Render = Box<dyn FnOnce() -> Result<Vec<u8>, String> + Send>;
        let none = |app: &mut Self| {
            app.command_line
                .push_error(crate::t!("None of the selected entities could be exported.").as_ref());
            Task::none()
        };
        let (ext, name, render): (&str, &str, Render) = if cmd == "SVGOUT" {
            let i = self.active_tab;
            let Some(svg) =
                crate::output::svg_clipboard::selection_svg(&self.tabs[i].scene, handles)
            else {
                return none(self);
            };
            ("svg", "SVG", Box::new(move || Ok(svg.into_bytes())))
        } else if cmd == "WMFOUT" {
            let i = self.active_tab;
            let strokes =
                crate::output::svg_clipboard::selection_strokes(&self.tabs[i].scene, handles);
            let Some(wmf) = crate::output::wmf_export::strokes_wmf(&strokes) else {
                return none(self);
            };
            ("wmf", "WMF", Box::new(move || Ok(wmf)))
        } else {
            let (ext, name, format) = match cmd {
                "JPGOUT" => ("jpg", "JPEG", image::ImageFormat::Jpeg),
                "BMPOUT" => ("bmp", "BMP", image::ImageFormat::Bmp),
                "TIFOUT" => ("tif", "TIFF", image::ImageFormat::Tiff),
                _ => ("png", "PNG", image::ImageFormat::Png),
            };
            let Some((page, width, height)) = self.raster_out_page(handles) else {
                return none(self);
            };
            (
                ext,
                name,
                Box::new(move || raster_page(&page, width, height, format)),
            )
        };
        let start = move |path: std::path::PathBuf| {
            background_task(
                crate::t!("Export"),
                move || {
                    let bytes = render()?;
                    write_export(&path, &bytes)?;
                    Ok(crate::tf!("Exported: {}", path.display()).into_owned())
                },
                |result| Message::Background(BackgroundMsg::BackgroundIoFinished(result, false)),
            )
        };
        let file_name = format!("{}.{ext}", self.active_stem(""));
        #[cfg(target_arch = "wasm32")]
        {
            let _ = name;
            start(std::path::PathBuf::from(file_name))
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut start = Some(start);
            Task::perform(
                async move {
                    crate::sys::file_dialog()
                        .set_title(crate::t!("Export").as_ref())
                        .set_file_name(&file_name)
                        .add_filter(name, &[ext])
                        .add_filter(crate::t!("All Files").as_ref(), &["*"])
                        .save_file()
                        .await
                        .map(|h| crate::sys::handle_path(&h))
                },
                |path| path,
            )
            .then(move |path| match (path, start.take()) {
                (Some(path), Some(start)) => start(path),
                _ => Task::none(),
            })
        }
    }

    /// The plot page of `handles` alone, fitted with a margin into a sheet
    /// the size of the drawing area at 96 dpi, and that size in pixels.
    /// `None` when they draw nothing.
    pub(in crate::app) fn raster_out_page(
        &self,
        handles: &[document::Handle],
    ) -> Option<(PdfPageInput, u32, u32)> {
        let scene = &self.tabs[self.active_tab].scene;
        let wanted: rustc_hash::FxHashSet<document::Handle> = handles.iter().copied().collect();
        // Keep the selected items; `split` counts the kept ones of the
        // first group.
        fn keep<T>(items: &mut Vec<T>, split: &mut usize, mut keep: impl FnMut(&T) -> bool) {
            let (mut index, mut first) = (0, 0);
            items.retain(|item| {
                let kept = keep(item);
                if kept && index < *split {
                    first += 1;
                }
                index += 1;
                kept
            });
            *split = first;
        }
        let view = self.model_plot_view();
        let mut content =
            plot_scene_content_seen(scene, false, None, Vec::new(), view.camera.as_ref());
        let splits = &mut content.group_splits;
        keep(
            std::sync::Arc::make_mut(&mut content.wires),
            &mut splits.wires,
            |wire| {
                crate::scene::Scene::handle_from_wire_name(&wire.name)
                    .is_some_and(|h| wanted.contains(&h))
            },
        );
        keep(&mut content.hatches, &mut splits.hatches, |hatch| {
            hatch.entity.is_some_and(|h| wanted.contains(&h))
        });
        keep(&mut content.wipeouts, &mut splits.wipeouts, |hatch| {
            hatch.entity.is_some_and(|h| wanted.contains(&h))
        });
        // ponytail: image models carry no entity handle, so raster images
        // are left out; add one to ImageModel to export them too.
        content.images.clear();
        splits.images = 0;
        let (min_x, min_y, max_x, max_y) = plot_content_extents(&content)?;
        let (vp_w, vp_h) = scene.selection.borrow().view.vp_size;
        let (width, height) = if vp_w >= 1.0 && vp_h >= 1.0 {
            (vp_w.round() as u32, vp_h.round() as u32)
        } else {
            (1600, 1200)
        };
        // Paper at 96 dpi, so lineweights come out as on screen.
        const MM_PER_PX: f64 = 25.4 / 96.0;
        let (paper_w, paper_h) = (width as f64 * MM_PER_PX, height as f64 * MM_PER_PX);
        let (content_w, content_h) = ((max_x - min_x).max(1e-9), (max_y - min_y).max(1e-9));
        const MARGIN: f64 = 1.05;
        let scale = ((paper_w / MARGIN) / content_w)
            .min((paper_h / MARGIN) / content_h)
            .max(1e-9);
        let mut options = Self::pdf_plot_options(&self.plot_ui.plot_dialog);
        options.text_as_outlines = true;
        options.stamp = false;
        options.scale_lineweights = false;
        let page = PdfPageInput {
            content,
            paper_w,
            paper_h,
            offset_x: (paper_w - content_w * scale) * 0.5 / scale - min_x,
            offset_y: (paper_h - content_h * scale) * 0.5 / scale - min_y,
            rotation_deg: 0,
            content_rotation: 0.0,
            scale: scale as f32,
            clip: None,
            options,
            plot_style: None,
            geopdf: None,
            stamp: None,
        };
        Some((page, width, height))
    }

    /// The resolution of what the GPU draws for a plot.
    fn shade_plot_dpi(&self) -> f64 {
        let session = &self.tabs[self.active_tab].scene.session;
        let layout = session.plot_settings_for(&session.current_layout);
        crate::app::control::shade_plot_dpi(&self.plot_ui.plot_dialog.quality, layout.as_ref())
    }

    /// Lays in the `content` of a plot the points that `window` of it shows, of the
    /// Model tab as `view` has it or of the viewports of the sheet. `scale` is in
    /// millimetres a unit.
    pub(in crate::app) fn lay_points_in_window(
        &self,
        content: &mut PlotContent,
        view: &PlotView,
        window: [f64; 4],
        scale: f64,
    ) {
        let scene = &self.tabs[self.active_tab].scene;
        if !scene.has_point_cloud_definition() {
            return;
        }
        let mode = plot_render_mode_override(&self.plot_ui.plot_dialog);
        let model = scene.session.current_layout == "Model";
        let views = match model {
            true => {
                let mode = mode.unwrap_or_else(|| scene.active_model_tile_render_mode());
                vec![view.of_the_model(scene, mode, window)]
            }
            false => crate::app::control::viewports_in_plot(scene, mode, &[], Some(window)),
        };
        let first = model || self.plot_ui.plot_dialog.paperspace_last;
        let per_unit = self.shade_plot_dpi() / 25.4 * scale;
        crate::app::control::lay_points(scene, content, &views, per_unit, first);
    }

    /// Assemble a layout page for PDF export, preview, or printing.
    pub(in crate::app) fn layout_plot_page(&self) -> PdfPageInput {
        self.layout_plot_page_for(&self.plot_ui.plot_dialog.area)
    }

    pub(in crate::app) fn layout_plot_page_for(&self, plot_area: &str) -> PdfPageInput {
        self.layout_plot_page_at(plot_area, None)
    }

    /// As `layout_plot_page_for`, a Layout area brought to the dialog's paper
    /// at `sheet_ratio`. The ratio is a number, not a scale of the list: a
    /// drawing can store its "1:2" in the units of the model.
    fn layout_plot_page_at(&self, plot_area: &str, sheet_ratio: Option<f64>) -> PdfPageInput {
        self.with_stamp(self.unstamped_plot_page(plot_area, sheet_ratio), None)
    }

    /// `page` with the plot stamp set up for it: `sheet` names it, else the
    /// layout in front does.
    pub(in crate::app) fn with_stamp(&self, mut page: PdfPageInput, sheet: Option<&str>) -> PdfPageInput {
        let d = &self.plot_ui.plot_dialog;
        if !page.options.stamp {
            return page;
        }
        let file = match (d.file_svg, d.file_dwf, d.file_image) {
            (true, ..) => "SVG",
            (_, true, _) => "DWF",
            (.., true) => "Image",
            _ => "PDF",
        };
        let ratio = 1.0 / f64::from(page.scale).max(1e-12);
        let facts = crate::output::plot_stamp::StampFacts {
            drawing: self.drawing_file_name(self.active_tab),
            sheet: sheet.unwrap_or(&self.tabs[self.active_tab].scene.session.current_layout).to_string(),
            device: d.printer.clone().filter(|_| !d.to_file).unwrap_or_else(|| file.into()),
            paper: d.paper.clone(),
            scale: if d.fit_to_paper || !d.scale.contains([':', '=']) {
                // The scale a fitted plot came out at.
                format!("1:{}", crate::entities::prompt_values::decimal((ratio * 100.0).round() / 100.0))
            } else {
                d.scale.clone()
            },
        };
        page.stamp = d.stamp_setup.place(&facts, [page.paper_w, page.paper_h]);
        // Set up to say nothing: no stamp, not the plain one.
        page.options.stamp = page.stamp.is_some();
        page
    }

    fn unstamped_plot_page(&self, plot_area: &str, sheet_ratio: Option<f64>) -> PdfPageInput {
        let i = self.active_tab;
        let scene = &self.tabs[i].scene;
        let paper_space = scene.session.current_layout != "Model";
        let selected_sheet = plot_dialog_sheet_mm(&self.plot_ui.plot_dialog);
        let render_mode_override = plot_render_mode_override(&self.plot_ui.plot_dialog);
        let content = self.layout_plot_content(paper_space, render_mode_override);
        if let Some(((x0, y0), (x1, y1))) = scene.paper_limits() {
            // Paper geometry is stored in layout units; PDF pages use mm.
            // Scale both geometry and offsets by the same unit conversion.
            // The old path converted only page width/height, so inch/scaled
            // layouts placed tiny or 25.4×-shifted content on the page.
            let units_per_mm = scene.paper_space_unit_factor().max(1e-9);
            let mm_per_unit = 1.0 / units_per_mm;
            let paper_w = ((x1 - x0) * mm_per_unit).max(1.0);
            let paper_h = ((y1 - y0) * mm_per_unit).max(1.0);
            let sheet = SheetBounds { x0, y0, x1, y1, paper_w, paper_h, mm_per_unit };
            // Positioning choices are transient until explicitly saved. Layout
            // area keeps the sheet's current physical bounds; the other area
            // modes use the dialog paper size through `area_plot_job`.
            let dialog_rotation = if self.plot_ui.plot_dialog.upside_down { 180 } else { 0 };
            let plot_extents = plot_area == "Extents";
            let plot_layout = plot_area == "Layout";
            // Page orientation is already represented by the sheet bounds.
            // Only the explicit upside-down choice rotates layout content here.
            let rotation = dialog_rotation;
            let centered = self.plot_ui.plot_dialog.center;
            let (origin_x, origin_y) = if plot_layout {
                self.dialog_plot_offsets_mm()
            } else {
                self.dialog_plot_origin_mm()
            };

            let (scale, offset_x, offset_y) = if plot_extents {
                self.place_extents_on_sheet(&content, sheet, centered, (origin_x, origin_y))
            } else if plot_layout {
                self.place_sheet_on_paper(sheet, selected_sheet, sheet_ratio)
            } else {
                // Legacy direct callers still get dialog positioning. Normal
                // Display/Window paths use `area_plot_job` instead.
                let scale = mm_per_unit;
                let target_x = if centered {
                    (paper_w - (x1 - x0) * scale) * 0.5
                } else {
                    origin_x
                };
                let target_y = if centered {
                    (paper_h - (y1 - y0) * scale) * 0.5
                } else {
                    origin_y
                };
                (scale, target_x / scale - x0, target_y / scale - y0)
            };
            let (base_page_w, base_page_h) = if plot_layout {
                selected_sheet
            } else {
                (paper_w, paper_h)
            };
            let (page_w, page_h) = match rotation {
                90 | 270 => (base_page_h, base_page_w),
                _ => (base_page_w, base_page_h),
            };
            // Layout plots keep the full physical sheet as the PDF page, but
            // ink is restricted to the device's printable rectangle. Extents
            // has its own fitted area and must not inherit this paper clip.
            let clip = if plot_layout {
                scene
                    .printable_area_limits()
                    .map(|((px0, py0), (px1, py1))| {
                        (
                            (px0 + offset_x) as f32,
                            (py0 + offset_y) as f32,
                            (px1 - px0) as f32,
                            (py1 - py0) as f32,
                        )
                    })
            } else {
                None
            };
            // Move the ink relative to the printable corner. Keep the clip
            // anchored to the physical page. The sheet already starts the
            // layout's saved plot offset before its origin (#4895), so only
            // what the dialog changes from it moves the ink further.
            let (offset_x, offset_y) = if plot_layout {
                let (saved_x, saved_y) = scene
                    .session
                    .plot_settings_for(&scene.session.current_layout)
                    .map_or((0.0, 0.0), |ps| (ps.origin_x, ps.origin_y));
                (
                    offset_x + (origin_x - saved_x) / scale,
                    offset_y + (origin_y - saved_y) / scale,
                )
            } else {
                (offset_x, offset_y)
            };
            return PdfPageInput {
                content,
                paper_w: page_w,
                paper_h: page_h,
                offset_x,
                offset_y,
                rotation_deg: rotation,
                content_rotation: 0.0,
                scale: scale as f32,
                clip,
                options: Self::pdf_plot_options(&self.plot_ui.plot_dialog),
                plot_style: self.dialog_plot_style(&self.plot_ui.plot_dialog),
                geopdf: None,
                stamp: None,
            };
        }

        let (page_w, page_h, offset_x, offset_y) = Self::model_plot_page(scene, selected_sheet);
        PdfPageInput {
            content,
            paper_w: page_w,
            paper_h: page_h,
            offset_x,
            offset_y,
            rotation_deg: 0,
            content_rotation: 0.0,
            scale: 1.0,
            clip: None,
            options: Self::pdf_plot_options(&self.plot_ui.plot_dialog),
            plot_style: self.dialog_plot_style(&self.plot_ui.plot_dialog),
            geopdf: None,
            stamp: None,
        }
    }

    /// Page size and offset of a model-space plot around its extents.
    fn model_plot_page(
        scene: &crate::scene::Scene,
        selected_sheet: (f64, f64),
    ) -> (f64, f64, f64, f64) {
        // Model space keeps its established extents + 5% margin behaviour.
        // A sheet edge below this floor (drawing with tiny extents, or the
        // 0×0 paper a fresh unsaved drawing carries) cannot be previewed,
        // printed, or measured meaningfully; the standard-sheet fallback
        // keeps the output a real page instead of a speck.
        const MIN_MODEL_SHEET_MM: f64 = 10.0;
        let standard_sheet = {
            let (w, h) = selected_sheet;
            (w.min(h) >= MIN_MODEL_SHEET_MM).then_some((w, h))
        };
        let (page_w, page_h, offset_x, offset_y) =
            if let Some((min, max)) = scene.model_space_extents() {
                let margin = 1.05_f64;
                let width = ((max.x - min.x) * margin).max(1.0);
                let height = ((max.y - min.y) * margin).max(1.0);
                if width < MIN_MODEL_SHEET_MM || height < MIN_MODEL_SHEET_MM {
                    // Per-axis: a thin-but-long profile keeps its long
                    // dimension instead of being clipped to the sheet, and
                    // the content is centered on the enlarged page.
                    let (w, h) = standard_sheet.unwrap_or((297.0, 210.0));
                    let page_w = width.max(w);
                    let page_h = height.max(h);
                    (
                        page_w,
                        page_h,
                        (page_w - width) * 0.5 - min.x,
                        (page_h - height) * 0.5 - min.y,
                    )
                } else {
                    let pad_x = (width - (max.x - min.x)) * 0.5;
                    let pad_y = (height - (max.y - min.y)) * 0.5;
                    (
                        width,
                        height,
                        pad_x - min.x,
                        pad_y - min.y,
                    )
                }
            } else {
                (297.0, 210.0, 0.0, 0.0)
            };
        (page_w, page_h, offset_x, offset_y)
    }

    /// Scale and offset that bring the whole sheet to the paper chosen in the
    /// dialog.
    fn place_sheet_on_paper(
        &self,
        sheet: SheetBounds,
        selected_sheet: (f64, f64),
        sheet_ratio: Option<f64>,
    ) -> (f64, f64, f64) {
        let scene = &self.tabs[self.active_tab].scene;
        let SheetBounds { x0, y0, x1, y1, paper_w, paper_h, mm_per_unit } = sheet;
        // Map the complete paper-space sheet to the physical paper
        // selected in the dialog. Layout bounds can be stored in mm,
        // inches, or carry incomplete legacy metadata; deriving the
        // scale from the visible sheet avoids applying a stale unit
        // factor twice while preserving loaded layouts exactly when
        // their metadata is valid.
        let bounds_w = (x1 - x0).max(1e-9);
        let bounds_h = (y1 - y0).max(1e-9);
        let fitted = (selected_sheet.0 / bounds_w)
            .min(selected_sheet.1 / bounds_h)
            .max(1e-9);
        // On a paper other than the sheet's own, a set scale holds
        // instead of stretching the sheet to the new paper (#5197).
        let other_paper = (selected_sheet.0 - paper_w).abs() > 0.5
            || (selected_sheet.1 - paper_h).abs() > 0.5;
        let scale = if let Some(ratio) = sheet_ratio {
            ratio * mm_per_unit
        } else if other_paper && !self.plot_ui.plot_dialog.fit_to_paper {
            // The sheet is in paper units, so the ratio counts as
            // it is written: the scale's factor also converts the
            // model's units, a thousandfold for a metre drawing.
            let name = &self.plot_ui.plot_dialog.scale;
            let ratio = scene.scale_ratio(name).map_or_else(
                || plot_dialog_scale_factor(&self.plot_ui.plot_dialog),
                |(paper, drawing)| paper / drawing,
            );
            ratio * mm_per_unit
        } else {
            fitted
        };
        let target_x = (selected_sheet.0 - bounds_w * scale) * 0.5;
        let target_y = (selected_sheet.1 - bounds_h * scale) * 0.5;
        (scale, target_x / scale - x0, target_y / scale - y0)
    }

    /// Scale and offset that bring the extents of the content to the sheet.
    fn place_extents_on_sheet(
        &self,
        content: &PlotContent,
        sheet: SheetBounds,
        centered: bool,
        (origin_x, origin_y): (f64, f64),
    ) -> (f64, f64, f64) {
        let SheetBounds { x0, y0, x1, y1, paper_w, paper_h, .. } = sheet;
        let (min_x, min_y, max_x, max_y) =
            plot_content_extents(content).unwrap_or((x0, y0, x1, y1));
        let content_w = (max_x - min_x).max(1e-9);
        let content_h = (max_y - min_y).max(1e-9);
        use crate::entities::layout_sheet::{window_to_printable, PlotScale};
        let scale_sel = if self.plot_ui.plot_dialog.fit_to_paper {
            PlotScale::Fit
        } else {
            // As in `area_plot_job` (#3437, #3769).
            PlotScale::Ratio(self.dialog_plot_mm_per_unit())
        };
        // Fitted and centred on the printable area, as in
        // `area_plot_job`.
        let (scale, centered_x, centered_y) = window_to_printable(
            (content_w, content_h),
            (paper_w, paper_h),
            self.dialog_margins_mm(),
            scale_sel,
        );
        let target_x = if centered { centered_x } else { origin_x };
        let target_y = if centered { centered_y } else { origin_y };
        (scale, target_x / scale - min_x, target_y / scale - min_y)
    }

    /// What the current layout plots, its shaded viewports drawn by the GPU and
    /// without the printable-area guide.
    fn layout_plot_content(
        &self,
        paper_space: bool,
        render_mode_override: Option<document::entities::ViewportRenderMode>,
    ) -> PlotContent {
        let scene = &self.tabs[self.active_tab].scene;
        let paper_space_last = self.plot_ui.plot_dialog.paperspace_last;
        // Shaded viewports plot as the GPU draws them, at the layout's
        // shade-plot resolution, as the reference application does.
        let rasters = if paper_space {
            crate::app::control::shaded_viewport_rasters(
                scene,
                render_mode_override,
                paper_space_last,
                self.shade_plot_dpi(),
                self.plot_ui.plot_dialog.vector_edges,
            )
        } else {
            Vec::new()
        };
        let shaded: Vec<document::Handle> = rasters.iter().map(|raster| raster.handle).collect();
        let mut content = plot_scene_content_with_rasters(
            scene,
            paper_space_last,
            render_mode_override,
            rasters,
        );
        if paper_space {
            use crate::app::control::{lay_points, viewports_in_plot};
            let views = viewports_in_plot(scene, render_mode_override, &shaded, None);
            let per_unit = self.shade_plot_dpi() / 25.4 / scene.paper_space_unit_factor().max(1e-9);
            lay_points(scene, &mut content, &views, per_unit, paper_space_last);
        }
        // The printable-area rectangle is an on-screen guide, not drawing
        // content. It used to leak into every paper-space PDF/preview/print.
        if paper_space {
            content.group_splits.wires = content.wires
                [..content.group_splits.wires.min(content.wires.len())]
                .iter()
                .filter(|wire| wire.name != "paper_printable_area")
                .count();
            std::sync::Arc::make_mut(&mut content.wires)
                .retain(|wire| wire.name != "paper_printable_area");
        }
        content
    }

    /// Build direct PDF/printer output using the physical layout sheet in
    /// paper space and the selected ISO sheet/scale around Model extents.
    pub(in crate::app) fn direct_plot_page(&self) -> Option<PdfPageInput> {
        if self.tabs[self.active_tab].scene.session.current_layout != "Model" {
            return Some(self.layout_plot_page_for("Layout"));
        }
        let page = self.extents_plot_job()?;
        let content = &page.content;
        if content.wires.is_empty()
            && content.hatches.is_empty()
            && content.wipeouts.is_empty()
            && content.images.is_empty()
        {
            return None;
        }
        Some(page)
    }

    pub(in crate::app) fn on_print_to_printer(&mut self) -> Task<Message> {
        self.settle_for_plot();
        let Some(page) = self.direct_plot_page() else {
            self.command_line.push_error(
                crate::t!("Nothing to plot: model space contains no printable geometry.").as_ref(),
            );
            return Task::none();
        };
        // The web build has no system printers: PRINT opens the rendered PDF
        // in a browser tab, where the browser's own print dialog takes over.
        #[cfg(target_arch = "wasm32")]
        {
            let stem = self.active_stem("");
            background_task(
                crate::t!("Plot preview"),
                move || {
                    crate::output::print_to_printer::preview_page_pdf(&stem, &page)
                        .map(|_| crate::t!("Opened plot preview.").into_owned())
                        .map_err(|e| crate::tf!("Preview failed: {e}").into_owned())
                },
                |result| Message::Background(BackgroundMsg::BackgroundIoFinished(result, false)),
            )
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let options = self.plot_print_options(&self.plot_ui.plot_dialog);
            self.command_line
                .push_info(crate::t!("Sending to system printer…").as_ref());
            background_task(
                crate::t!("Print to printer"),
                move || {
                    iced::futures::executor::block_on(
                        crate::output::print_to_printer::print_wires_with(page, options),
                    )
                },
                |v0| Message::Print(PrintMsg::Result(v0)),
            )
        }
    }

    /// QUICKPRINT / QP — use the current selection's bounding box as the plot
    /// window and export a PDF (drawing folder + name + timestamp) with the
    /// active page setup, no dialog. Model space only. (#325)
    pub(crate) fn on_quick_print_handles(
        &mut self,
        handles: Vec<document::Handle>,
    ) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].scene.session.current_layout != "Model" {
            self.command_line
                .push_error(crate::t!("Quick print works in model space.").as_ref());
            return Task::none();
        }
        let set: std::collections::HashSet<document::Handle> = handles.into_iter().collect();
        // Union the AABBs of the picked entities' wires (world XY, or as the
        // view lays them flat), matched by each wire's handle.
        let view = self.model_plot_view();
        let (x0, y0, x1, y1, any) = {
            let scene = &self.tabs[i].scene;
            let picked = |w: &crate::scene::WireModel| {
                crate::scene::Scene::handle_from_wire_name(&w.name).is_some_and(|h| set.contains(&h))
            };
            let boxes: Vec<[f32; 4]> = match &view.camera {
                Some(camera) => {
                    let (wires, _) = scene.plot_wire_groups_seen(None, &[], Some(camera));
                    wires.iter().filter(|w| picked(w)).map(|w| w.aabb).collect()
                }
                None => scene.entity_wires().iter().filter(|w| picked(w)).map(|w| w.aabb).collect(),
            };
            let mut x0 = f32::INFINITY;
            let mut y0 = f32::INFINITY;
            let mut x1 = f32::NEG_INFINITY;
            let mut y1 = f32::NEG_INFINITY;
            let mut any = false;
            for [ax0, ay0, ax1, ay1] in boxes {
                if ax0.is_finite() && ay0.is_finite() && ax1.is_finite() && ay1.is_finite() {
                    x0 = x0.min(ax0);
                    y0 = y0.min(ay0);
                    x1 = x1.max(ax1);
                    y1 = y1.max(ay1);
                    any = true;
                }
            }
            (x0, y0, x1, y1, any)
        };
        if !any {
            self.command_line
                .push_error(crate::t!("Selection has no printable geometry.").as_ref());
            return Task::none();
        }
        if !(x1 > x0 && y1 > y0) {
            self.command_line
                .push_error(crate::t!("Selection has no printable area.").as_ref());
            return Task::none();
        }
        // Small margin so the outermost strokes aren't clipped flush to the edge.
        let mx = ((x1 - x0) * 0.02).max(0.0);
        let my = ((y1 - y0) * 0.02).max(0.0);
        // Window selection is needed to run this one job, but QuickPrint must
        // not change the user's saved Plot-area choice. The export helper has
        // built its page before returning, so restoring here is final.
        let previous_area = self.plot_ui.plot_dialog.area.clone();
        self.plot_ui.plot_dialog.area = "Window".into();
        let window = ((x0 - mx) as f64, (y0 - my) as f64, (x1 + mx) as f64, (y1 + my) as f64);
        let from = view.content_origin();
        self.plot_ui.plot_window = Some(match view.camera {
            Some(_) => (
                window.0 + from.x,
                window.1 + from.y,
                window.2 + from.x,
                window.3 + from.y,
            ),
            None => self.view_frame_box(window),
        });
        let path = self.quick_print_path();
        let task = self.on_plot_window_export_path_some(path);
        self.plot_ui.plot_dialog.area = previous_area;
        task
    }

    /// Auto output path for quick print: the drawing's folder + name + a
    /// timestamp, falling back to the temp dir / "drawing" when unsaved.
    pub(in crate::app) fn quick_print_path(&self) -> std::path::PathBuf {
        let i = self.active_tab;
        let cur = self.tabs[i].current_path.as_deref();
        let dir = cur
            .and_then(|p| p.parent())
            .map(|d| d.to_path_buf())
            .unwrap_or_else(std::env::temp_dir);
        let stem = cur
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "drawing".into());
        let ts = crate::sys::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        dir.join(format!("{stem}_{ts}.pdf"))
    }

    /// File stem the plot dialog names its output by and, when it picks a
    /// folder (and the drawing has been saved), the finished path that
    /// skips the save dialog. The `PDF` subfolder is created on demand.
    pub(in crate::app) fn plot_output_target(&self) -> (String, Option<std::path::PathBuf>) {
        let tab = &self.tabs[self.active_tab];
        let drawing = self.active_stem("");
        let layout = &tab.scene.session.current_layout;
        let stem = match self.plot_ui.plot_dialog.output_name {
            1 => layout.clone(),
            2 => format!("{drawing}-{layout}"),
            _ => drawing,
        };
        let stem: String = stem
            .chars()
            .map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c })
            .collect();
        let dir = tab.current_path.as_deref().and_then(|path| path.parent());
        let folder = match (self.plot_ui.plot_dialog.output_folder, dir) {
            _ if cfg!(target_arch = "wasm32") => None,
            (1, Some(dir)) => Some(dir.to_path_buf()),
            (2, Some(dir)) => Some(dir.join("PDF")),
            _ => None,
        };
        let path = folder
            .filter(|folder| std::fs::create_dir_all(folder).is_ok())
            .and_then(|folder| {
                let ext = if self.plot_ui.plot_dialog.file_image {
                    "png"
                } else if self.plot_ui.plot_dialog.file_dwf {
                    "dwf"
                } else if self.plot_ui.plot_dialog.file_svg {
                    "svg"
                } else {
                    "pdf"
                };
                // A plot never replaces an earlier one: several sheets of
                // one drawing share its name, so the next free number is
                // added (#3575).
                std::iter::once(folder.join(format!("{stem}.{ext}")))
                    .chain((2..).map(|n| folder.join(format!("{stem}-{n}.{ext}"))))
                    .find(|path| !path.exists())
            });
        (stem, path)
    }

    /// File stem of the active drawing for default output names, with an
    /// optional suffix (e.g. "_layouts" for print-all). Falls back to
    /// "drawing" when the tab has never been saved.
    pub(in crate::app) fn active_stem(&self, suffix: &str) -> String {
        self.tabs[self.active_tab]
            .current_path
            .as_deref()
            .and_then(|path| path.file_stem())
            .map(|stem| format!("{}{}", stem.to_string_lossy(), suffix))
            .unwrap_or_else(|| format!("drawing{suffix}"))
    }

    /// Open the full Plot / Print dialog, seeding its state from the active
    /// layout's plot settings and the printers found on the system.
    /// PREVIEW: the Plot Preview at once, with the settings the Plot dialog
    /// would open with.
    pub(in crate::app) fn open_plot_preview(&mut self) -> Task<Message> {
        let opened = self.on_plot_dialog_open();
        self.plot_ui.plot_preview_alone = true;
        Task::batch([opened, self.on_plot_dlg_commit(true)])
    }

    /// What the Plot Preview goes back to: the Plot dialog it was opened
    /// from, or the drawing.
    fn modal_behind_preview(&self) -> Option<crate::app::ModalKind> {
        (!self.plot_ui.plot_preview_alone).then_some(crate::app::ModalKind::Plot)
    }

    /// Keep the dialog's view of the selected printer's media current: use the
    /// session cache when the printer was asked before, otherwise ask it in
    /// the background and clear the stale answer meanwhile. PDF output and
    /// the default printer list the catalogue instead.
    pub(in crate::app) fn request_printer_media(&mut self, reconcile: bool) -> Task<Message> {
        let Some(printer) = (!self.plot_ui.plot_dialog.to_file)
            .then(|| self.plot_ui.plot_dialog.printer.clone())
            .flatten()
        else {
            self.plot_ui.plot_dialog.printer_media = None;
            self.plot_ui.plot_reconcile_printer_media = None;
            return Task::none();
        };

        // PAPERUPDATE is relevant after the user explicitly changes the
        // device/page setup. Merely reopening Plot must leave the drawing's
        // stored paper untouched.
        self.plot_ui.plot_reconcile_printer_media = reconcile.then(|| printer.clone());

        if let Some(caps) = crate::output::plot_device::cached_printer_capabilities(&printer) {
            self.plot_ui.plot_dialog.printer_media = Some(caps);

            if reconcile {
                self.reconcile_sheet_with_printer(&printer);
            }

            return Task::none();
        }

        self.plot_ui.plot_dialog.printer_media = None;
        let name = printer.clone();

        background_task(
            crate::t!("Printer capabilities"),
            move || crate::output::plot_device::printer_capabilities(&printer),
            move |caps| {
                Message::Plot(PlotMsg::Dlg(crate::ui::window::plot::PlotDlgMsg::PrinterMedia(
                    name, caps,
                )))
            },
        )
    }

    /// Build a [`PrintOptions`](crate::output::print_to_printer::PrintOptions) from
    /// the dialog state.
    pub(in crate::app) fn plot_print_options(
        &self,
        d: &crate::ui::window::plot::PlotDialogState,
    ) -> crate::output::print_to_printer::PrintOptions {
        crate::output::print_to_printer::PrintOptions {
            printer: d.printer.clone(),
            copies: crate::entities::common::parse_typed_count(&d.copies)
                .map_or(1, |n| n.min(u64::from(u32::MAX)) as u32)
                .max(1),
            quality: Some(d.quality.clone()),
            driver_options: d
                .printer
                .as_ref()
                .and_then(|printer| d.driver_options.get(printer))
                .map(|options| {
                    options
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect()
                })
                .unwrap_or_default(),
            job_name: Some(self.active_stem("")),
            sheet_mm: Some(plot_dialog_paper(d).portrait_mm()),
        }
    }

    pub(in crate::app) fn pdf_plot_options(
        d: &crate::ui::window::plot::PlotDialogState,
    ) -> crate::output::pdf_export::PdfPlotOptions {
        crate::output::pdf_export::PdfPlotOptions {
            object_lineweights: d.lineweights,
            scale_lineweights: d.scale_lw && !d.fit_to_paper,
            // PLOTTRANSPARENCYOVERRIDE: 0 never, 2 always, 1 as the dialog says.
            transparency: match d.transparency_override {
                0 => false,
                2 => true,
                _ => d.transparency,
            },
            stamp: d.stamp,
            merge_lines: d.merge_lines,
            quality: crate::output::pdf_export::PlotQuality::from_dialog(&d.quality),
            raster_dpi: crate::output::plot::parse_dpi(&d.raster_dpi),
            vector_dpi: crate::output::plot::parse_dpi(&d.vector_dpi),
            text_as_outlines: d.text_as_outlines,
            non_scaling_stroke: d.non_scaling_stroke,
            layer_attributes: d.layer_attributes,
            pdf_layers: d.pdf_layers,
        }
    }

    pub(in crate::app) fn dialog_plot_style(
        &self,
        d: &crate::ui::window::plot::PlotDialogState,
    ) -> Option<crate::io::plot_style::PlotStyleTable> {
        if d.style_name.is_empty() || d.style_missing || !d.apply_plot_styles {
            return None;
        }

        // Fast path: the selected table is already active.
        if let Some(table) = self
            .plot_style_panel.active_plot_style
            .as_ref()
            .filter(|table| table.name.eq_ignore_ascii_case(&d.style_name))
        {
            return Some(table.clone());
        }

        // The dialog selection is persisted separately from the parsed CTB
        // object. After reopening a drawing the name may be correct while the
        // in-memory table is still the previous/default one. Plotting must not
        // silently ignore the selected CTB in that state.
        let base = crate::io::drawing_dir(&self.tabs[self.active_tab].scene.session.document);
        crate::io::plot_style::PlotStyleTable::load_named_at(&d.style_name, base).ok()
    }

    pub(in crate::app) fn load_layout_plot_style(
        &self,
        name: &str,
    ) -> Result<crate::io::plot_style::PlotStyleTable, String> {
        use crate::io::plot_style::{PlotStyleTable, PlotStyleTableExt};

        let tab = &self.tabs[self.active_tab];
        let doc = &tab.scene.session.document;
        let base = crate::io::drawing_dir(doc);
        let source = tab
            .ifccad_session
            .as_ref()
            .and_then(|session| session.plot_style_source(doc, &tab.scene.session.current_layout, name));
        let hash = source.and_then(|source| source.source.sha256());
        #[cfg(target_arch = "wasm32")]
        if let Some(hash) = hash {
            use crate::io::plot_style::{parse_external_table, session_table};
            use sha2::{Digest, Sha256};
            let bytes = session_table(&format!("{hash}/{name}"))
                .or_else(|| {
                    session_table(name)
                        .filter(|bytes| crate::io::recovery::hex_digest(Sha256::digest(bytes.as_slice())) == hash)
                })
                .ok_or_else(|| {
                    format!(
                        "No supplied plot style table {name:?} matches the SHA-256 in the drawing."
                    )
                })?;
            return parse_external_table(name, !doc.header.plotstyle_mode, &bytes);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            use crate::io::plot_style;

            let picked = source
                .and_then(|source| {
                    // Qualify the authoritative locator before deriving a cache
                    // filename; the cache API itself accepts only safe basenames.
                    let reference = document::external_source_cad_path(source).ok()?;
                    let file_name = reference.rsplit(['/', '\\']).next()?;
                    plot_style::picked_table_path(file_name, hash?).ok()
                })
                .filter(|path| path.is_file());
            let local = plot_style::drawing_table_path(name, base);
            if source.is_some() || local.is_some() {
                let candidates: Vec<_> = picked
                    .into_iter()
                    .chain(local)
                    .chain(
                        plot_style::plot_styles_folder()
                            .into_iter()
                            .filter_map(|folder| std::fs::read_dir(folder).ok())
                            .flatten()
                            .filter_map(Result::ok)
                            .map(|entry| entry.path()),
                    )
                    .collect();
                return plot_style::resolve_external_table(
                    name,
                    !doc.header.plotstyle_mode,
                    hash,
                    &candidates,
                );
            }
        }
        PlotStyleTable::load_named_at(name, base)
    }

    pub(in crate::app) fn bind_picked_plot_style(
        &mut self,
        index: usize,
        name: &str,
        picked: &crate::io::plot_style::PickedPlotStyle,
    ) -> Result<(), String> {
        use document::objects::ObjectType;

        let tab = &mut self.tabs[index];
        let doc = &mut tab.scene.session.document;
        if picked.table.is_stb == doc.header.plotstyle_mode {
            return Err(format!(
                "Plot style table {:?} is incompatible with the drawing mode.",
                picked.source.name
            ));
        }
        let (handle, layout) = doc
            .objects
            .iter_mut()
            .find_map(|(handle, object)| {
                let ObjectType::Layout(layout) = object else {
                    return None;
                };
                (layout.name == name).then_some((*handle, layout))
            })
            .ok_or_else(|| format!("Layout {name:?} no longer exists."))?;
        picked.remember()?;
        layout.plot_style_sheet =
            document::external_source_cad_path(&picked.source).map_err(|e| e.to_string())?;
        layout.plot_flags.plot_plot_styles = true;
        tab.ifccad_session
            .get_or_insert_with(Default::default)
            .bind_plot_style(handle, picked.source.clone());
        tab.dirty = true;
        tab.edit_revision = tab.edit_revision.wrapping_add(1);
        tab.scene.bump_geometry_no_blocks();
        Ok(())
    }

}

/// A copy of `table` that is written out whole when saved. A table read
/// from a file is saved by replaying that file with only the edited values
/// replaced, which cannot add or drop a style; after either, the table is
/// written from its values (Normal first, then the styles by name).
fn rewritten_plot_style_table(
    table: &crate::io::plot_style::PlotStyleTable,
) -> crate::io::plot_style::PlotStyleTable {
    let mut fresh = crate::io::plot_style::PlotStyleTable::identity(table.name.clone());
    fresh.is_stb = table.is_stb;
    fresh.description.clone_from(&table.description);
    fresh.scale_factor = table.scale_factor;
    fresh.apply_factor = table.apply_factor;
    fresh.custom_lineweight_display_units = table.custom_lineweight_display_units;
    fresh.lineweights.clone_from(&table.lineweights);
    fresh.aci_entries.clone_from(&table.aci_entries);
    fresh.named_entries.clone_from(&table.named_entries);
    fresh.load_warnings.clone_from(&table.load_warnings);
    fresh
}

/// The Print All dialog's choices, set aside while an output that names its
/// own layouts runs.
struct SavedPrintAllChoices {
    layouts: Vec<(String, bool)>,
    setups: std::collections::HashMap<String, crate::ui::window::print_all::SetupChoice>,
    landscape: std::collections::HashMap<String, bool>,
    save_to_layouts: bool,
}

/// The page setup a sheet plots with in place of its layout's own.
#[derive(Debug, Clone)]
pub(in crate::app) struct SheetSetup {
    pub settings: document::objects::PlotSettings,
    /// The layout's own sheet brought to another paper at this scale. A page
    /// setup without it plots a Layout area at 1:1.
    pub sheet_ratio: Option<f64>,
}

impl From<document::objects::PlotSettings> for SheetSetup {
    fn from(settings: document::objects::PlotSettings) -> Self {
        Self { settings, sheet_ratio: None }
    }
}

/// Whether a page setup scales its plot area to the paper. A Layout area is
/// the sheet itself and has a scale even when stored as fitted.
fn fits_its_area(setup: &document::objects::PlotSettings) -> bool {
    setup.is_scale_to_fit() && setup.plot_type != document::objects::PlotType::Layout
}

/// Width and height of the sheet a page setup prints on, as plotted, in
/// millimetres.
fn page_setup_sheet_mm(setup: &document::objects::PlotSettings) -> (f64, f64) {
    use document::objects::PlotRotation;
    if matches!(setup.rotation, PlotRotation::Degrees90 | PlotRotation::Degrees270) {
        (setup.paper_height, setup.paper_width)
    } else {
        (setup.paper_width, setup.paper_height)
    }
}

/// What a page setup prints on, for the Print All list:
/// `ISO A1 (594 × 841 mm) · Landscape`.
pub(in crate::app) fn page_setup_sheet_label(setup: &document::objects::PlotSettings) -> String {
    let paper = crate::io::paper_catalog::from_drawing(
        &setup.paper_size,
        setup.paper_width,
        setup.paper_height,
    );
    let (width, height) = page_setup_sheet_mm(setup);
    crate::ui::window::print_all::sheet_text(&paper, width > height)
}
