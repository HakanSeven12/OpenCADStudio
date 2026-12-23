//! What `Session` answers and changes that moved from the scene's
//! `layout_paper.rs`: it reads and writes only the session.

use crate::*;
use document::{Document, Handle};

/// The application whose extended data on a layout or a named page setup says
/// that it plots transparency. The page setup itself has no field for it.
const PLOT_TRANSPARENCY_APP: &str = "PLOTTRANSPARENCY";

/// Whether the layout or named page setup `owner` of `document` plots
/// transparency. One that says nothing does not.
pub fn plot_transparency(document: &Document, owner: Handle) -> bool {
    use document::xdata::XDataValue;
    document
        .object_xdata(owner)
        .and_then(|xdata| xdata.get_record(PLOT_TRANSPARENCY_APP))
        .is_some_and(|record| {
            record.values.iter().any(|value| match value {
                XDataValue::Integer32(value) => *value != 0,
                XDataValue::Integer16(value) => *value != 0,
                _ => false,
            })
        })
}

/// A page setup read from a drawing with what its settings have no field for.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredPageSetup {
    pub settings: document::objects::PlotSettings,
    pub transparency: bool,
}

impl Session {
    /// Make the layout or named page setup `owner` plot transparency or not.
    pub fn set_plot_transparency(&mut self, owner: Handle, on: bool) {
        use document::xdata::{ExtendedDataRecord, XDataValue};
        if owner.is_null() || plot_transparency(&self.document, owner) == on {
            return;
        }
        if on {
            self.ensure_app_id(PLOT_TRANSPARENCY_APP);
            let mut record = ExtendedDataRecord::new(PLOT_TRANSPARENCY_APP);
            record.add_value(XDataValue::Integer32(1));
            self.document.set_object_xdata_record(owner, record);
        } else {
            self.document
                .remove_object_xdata_record(owner, PLOT_TRANSPARENCY_APP);
        }
    }
}

impl Session {
    /// Plot settings embedded in a specific layout.
    pub fn plot_settings_for(&self, name: &str) -> Option<document::objects::PlotSettings> {
        use document::objects::{
            ObjectType, PaperMargin, PlotPaperUnits, PlotRotation, PlotSettings, PlotType,
            PlotWindow, ScaledType, ShadePlotMode, ShadePlotResolutionLevel,
        };
        self.document.objects.values().find_map(|o| {
            let ObjectType::Layout(l) = o else {
                return None;
            };
            if l.name.as_str() != name {
                return None;
            }
            let mut ps = PlotSettings::new(l.plot_page_name.clone());
            ps.printer_name = l.plot_printer_name.clone();
            ps.paper_width = l.paper_width;
            ps.paper_height = l.paper_height;
            ps.paper_size = l.paper_size.clone();
            ps.plot_view_name = l.plot_view_name.clone();
            ps.current_style_sheet = l.plot_style_sheet.clone();
            ps.margins = PaperMargin::new(
                l.plot_margin_left,
                l.plot_margin_bottom,
                l.plot_margin_right,
                l.plot_margin_top,
            );
            ps.origin_x = l.plot_origin_x;
            ps.origin_y = l.plot_origin_y;
            ps.plot_window = PlotWindow::new(
                l.plot_window_min_x,
                l.plot_window_min_y,
                l.plot_window_max_x,
                l.plot_window_max_y,
            );
            ps.paper_units = PlotPaperUnits::from_code(l.plot_paper_units);
            ps.rotation = PlotRotation::from_code(l.plot_rotation);
            ps.plot_type = PlotType::from_code(l.plot_type);
            ps.scale_type = ScaledType::from_code(l.plot_scale_type);
            ps.scale_numerator = l.plot_scale_numerator;
            ps.scale_denominator = l.plot_scale_denominator;
            ps.flags = l.plot_flags;
            ps.standard_scale_factor = l.plot_scale_factor;
            ps.paper_image_origin_x = l.paper_image_origin_x;
            ps.paper_image_origin_y = l.paper_image_origin_y;
            ps.shade_plot_mode = ShadePlotMode::from_code(l.shade_plot_mode);
            ps.shade_plot_resolution = ShadePlotResolutionLevel::from_code(l.shade_plot_resolution);
            ps.shade_plot_dpi = l.shade_plot_dpi;
            ps.plot_view_handle = l.plot_view_handle;
            ps.visual_style_handle = l.visual_style_handle;
            // Where the settings came from: what they keep in extended data
            // (see `plot_transparency`) is read from there.
            ps.handle = l.handle;
            Some(ps)
        })
    }
}

impl Session {
    /// The effective plot settings embedded in the current layout.
    pub fn effective_plot_settings(&self) -> Option<document::objects::PlotSettings> {
        self.plot_settings_for(&self.current_layout)
    }
}
