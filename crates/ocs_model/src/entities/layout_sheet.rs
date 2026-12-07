//! A layout's sheet: its paper viewport and the paper limits it shows,
//! read from and written to the drawing.

use document::entities::EntityType;
use document::objects::ObjectType;
use document::Handle;

pub fn layout_sheet_viewport_handle(
    document: &document::Document,
    layout: &document::objects::Layout,
) -> Handle {
    let owned_viewport = |handle| match document.get_entity(handle) {
        Some(EntityType::Viewport(vp)) if vp.common.owner_handle == layout.block_record => {
            Some(vp)
        }
        _ => None,
    };

    let block_handles = document
        .block_records
        .iter()
        .find(|block| block.handle == layout.block_record)
        .map(|block| block.entity_handles.as_slice())
        .unwrap_or_default();

    // A layout whose viewports are all numbered 2 and up has no sheet yet:
    // they are content viewports added (e.g. by a script) before the layout
    // was first opened, and opening it must still create its sheet. Only
    // the layout's own lists are scanned: this runs every frame.
    let mut owned_ids = layout
        .viewports
        .iter()
        .chain(block_handles)
        .filter_map(|&handle| owned_viewport(handle).map(|vp| vp.id))
        .peekable();
    if owned_ids.peek().is_some() && owned_ids.all(|id| id > 1) {
        return Handle::NULL;
    }

    // The ordered handles put the overall sheet viewport first. Some DWGs
    // number that viewport 2 and a model-content viewport 1, so an ID must
    // never override the drawing's stored order. `layout.viewport` is not
    // used here: it records the last active viewport, which can be content.
    let listed = layout
        .viewports
        .iter()
        .copied()
        .filter_map(|handle| owned_viewport(handle).map(|vp| (handle, vp)));
    if let Some((handle, _)) = listed.into_iter().next() {
        return handle;
    }

    let block_viewports = block_handles
        .iter()
        .copied()
        .filter_map(|handle| owned_viewport(handle).map(|vp| (handle, vp)));
    if let Some((handle, _)) = block_viewports.into_iter().next() {
        return handle;
    }

    document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Viewport(vp) if vp.common.owner_handle == layout.block_record => {
                Some((
                    vp.common.handle,
                    vp.id == 1,
                    vp.width.abs() * vp.height.abs(),
                ))
            }
            _ => None,
        })
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| a.2.total_cmp(&b.2)))
        .map(|(handle, _, _)| handle)
        .unwrap_or(Handle::NULL)
}

/// [`Self::ensure_sheet_viewport`] on a document, for the copy a save
/// writes.
pub fn ensure_layout_sheet_viewport(
    document: &mut document::Document,
    layout_name: &str,
) -> bool {
    if layout_name == "Model" {
        return false;
    }
    // Locate the layout and its paper limits.
    let info = document.objects.iter().find_map(|(h, obj)| {
        if let ObjectType::Layout(l) = obj {
            if l.name == layout_name {
                return Some((
                    *h,
                    l.block_record,
                    layout_sheet_viewport_handle(document, l),
                    l.min_limits,
                    l.max_limits,
                ));
            }
        }
        None
    });
    let Some((layout_handle, block_record, sheet, min_lim, max_lim)) = info else {
        return false;
    };
    if block_record.is_null() {
        return false;
    }

    if sheet.is_valid()
        && matches!(
            document.get_entity(sheet),
            Some(EntityType::Viewport(vp)) if vp.common.owner_handle == block_record
        )
    {
        return false;
    }

    // Create the full-screen overall viewport covering the paper limits.
    let mut vp = document::entities::Viewport::new();
    vp.id = 1;
    vp.status = document::entities::ViewportStatusFlags::default_on();
    show_ucs_icon_at_origin(&mut vp);
    fit_sheet_viewport(&mut vp, min_lim, max_lim);
    if let Ok(handle) =
        document.add_entity_to_layout(EntityType::Viewport(Box::new(vp)), layout_name)
    {
        if let Some(ObjectType::Layout(l)) = document.objects.get_mut(&layout_handle) {
            l.viewports.retain(|candidate| *candidate != handle);
            l.viewports.insert(0, handle);
        }
        // First in the block too: where a file keeps no viewport list
        // (DXF), the block's first viewport is read as the sheet, and a
        // layout can already hold viewports onto the model.
        if let Some(block) = document
            .block_records
            .iter_mut()
            .find(|block| block.handle == block_record)
        {
            if block.entity_handles.contains(&handle) {
                block
                    .entity_handles
                    .retain(|candidate| *candidate != handle);
                block.entity_handles.insert(0, handle);
            }
        }
    }
    true
}

/// A centred window plot places the sheet around its window. The paper
/// image origin and the limits other programs open the sheet with follow
/// that window, or they keep the place of the window the layout had
/// before (#3209). Other layouts are left as they are. True when a value
/// changed.
pub fn place_centred_window_sheet(layout: &mut document::objects::Layout) -> bool {
    let window_plot = layout.plot_type == 4
        && layout.plot_window_max_x > layout.plot_window_min_x
        && layout.plot_window_max_y > layout.plot_window_min_y;
    if !window_plot || !layout.plot_flags.plot_centered {
        return false;
    }
    let before = (
        layout.paper_image_origin_x,
        layout.paper_image_origin_y,
        layout.min_limits,
        layout.max_limits,
    );
    // ponytail: 1:1 layouts; a scaled window plot would need the window
    // corner in paper units.
    layout.paper_image_origin_x = -layout.plot_window_min_x;
    layout.paper_image_origin_y = -layout.plot_window_min_y;
    if let Some((min, max)) = layout_sheet(layout) {
        layout.min_limits = min;
        layout.max_limits = max;
    }
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-9;
    let (x, y, min, max) = before;
    !(close(x, layout.paper_image_origin_x)
        && close(y, layout.paper_image_origin_y)
        && close(min.0, layout.min_limits.0)
        && close(min.1, layout.min_limits.1)
        && close(max.0, layout.max_limits.0)
        && close(max.1, layout.max_limits.1))
}

/// The sheet of a paper layout in paper-space units, from its plot
/// settings; none when the layout has no paper size.
pub fn layout_sheet(l: &document::objects::Layout) -> Option<((f64, f64), (f64, f64))> {
    // Use the physical paper dimensions from PlotSettings if available
    // (populated from DWG embedded plot settings or DXF codes 44/45/73).
    // Rotation 1=90° or 3=270° → swap width and height.
    if l.paper_width <= 1e-6 || l.paper_height <= 1e-6 {
        return None;
    }
    let (pw, ph) = if l.plot_rotation == 1 || l.plot_rotation == 3 {
        (l.paper_height, l.paper_width)
    } else {
        (l.paper_width, l.paper_height)
    };
    // paper_width/height are millimetres; scale them into
    // the layout's paper-space units so the sheet lands in
    // the same coordinate system as the viewports drawn on
    // it. An inch-based paper space would otherwise get a
    // 25.4× oversized sheet, shrinking the content into the
    // corner.
    let (wx0, wy0, wx1, wy1) = (
        l.plot_window_min_x,
        l.plot_window_min_y,
        l.plot_window_max_x,
        l.plot_window_max_y,
    );
    let window_plot = l.plot_type == 4 && wx1 > wx0 && wy1 > wy0;
    let f = layout_unit_factor(l);
    let (pw, ph) = (pw * f, ph * f);
    // A window plot maps that window onto the sheet, so the
    // sheet sits around it rather than at the origin.
    let (ox, oy) = if window_plot {
        if l.plot_flags.plot_centered {
            ((wx0 + wx1 - pw) / 2.0, (wy0 + wy1 - ph) / 2.0)
        } else {
            (wx0 - l.plot_origin_x * f, wy0 - l.plot_origin_y * f)
        }
    } else {
        // The printable area's corner sits at minus the
        // paper image origin (paper-space units, usually
        // 0); the sheet starts the stored margins (turned
        // with the plot) before it. LIMMIN is not used; it
        // goes stale when the device or medium changes.
        let (left, bottom, ..) = rotated_margins(
            (
                l.plot_margin_left,
                l.plot_margin_bottom,
                l.plot_margin_right,
                l.plot_margin_top,
            ),
            l.plot_rotation,
        );
        (
            -l.paper_image_origin_x - left * f,
            -l.paper_image_origin_y - bottom * f,
        )
    };
    Some(((ox, oy), (ox + pw, oy + ph)))
}

// ── Plot geometry helpers ─────────────────────────────────────────────────

#[derive(Copy, Clone, PartialEq, Debug)]
pub enum PlotScale {
    /// Scale so the window fills the sheet minus a 5% margin.
    Fit,
    /// Exact scale factor (mm per drawing unit).
    Ratio(f64),
}

/// Map a world-space window onto a sheet. Returns (scale, offset_x, offset_y),
/// where the scaled window is centered on the sheet and (offset_x, offset_y) is
/// the sheet-mm position of the window's min corner. The caller turns that into
/// its own coordinate offset.
pub fn window_to_sheet(
    window_wh: (f64, f64),
    sheet_mm: (f64, f64),
    scale: PlotScale,
) -> (f64, f64, f64) {
    let (ww, wh) = (window_wh.0.max(1e-9), window_wh.1.max(1e-9));
    let scale = match scale {
        PlotScale::Ratio(r) => r.max(1e-9),
        PlotScale::Fit => {
            const MARGIN: f64 = 1.05;
            let sx = (sheet_mm.0 / MARGIN) / ww;
            let sy = (sheet_mm.1 / MARGIN) / wh;
            sx.min(sy)
        }
    };
    let scaled_w = ww * scale;
    let scaled_h = wh * scale;
    let offset_x = (sheet_mm.0 - scaled_w) / 2.0;
    let offset_y = (sheet_mm.1 - scaled_h) / 2.0;
    (scale, offset_x, offset_y)
}

/// Millimetre → paper-space-unit factor for a specific layout (see
/// [`Scene::paper_space_unit_factor`]).
pub fn layout_unit_factor(l: &document::objects::Layout) -> f64 {
    // Millimetres represented by one plotted page unit: an inch page
    // (plot_paper_units == 0) is 25.4 mm, a millimetre page is 1 mm.
    let page_unit_mm = if l.plot_paper_units == 0 { 25.4 } else { 1.0 };
    let (num, den) = (l.plot_scale_numerator, l.plot_scale_denominator);
    // Scale type 0 is "scaled to fit" only with the standard-scale flag; a
    // custom scale leaves it 0 too. A fitted plot's stored ratio is not the
    // unit paper space is laid out in: trusting it scaled the layout's
    // lineweights by that ratio after a fitted window plot (#3103).
    let fitted = l.plot_flags.use_standard_scale && l.plot_scale_type == 0;
    let (wx0, wy0, wx1, wy1) = (
        l.plot_window_min_x,
        l.plot_window_min_y,
        l.plot_window_max_x,
        l.plot_window_max_y,
    );
    if fitted && l.plot_type == 4 && wx1 > wx0 && wy1 > wy0 {
        // The plot scales the window onto the sheet, so the sheet spans
        // the window at that scale.
        let (pw, ph) = if l.plot_rotation == 1 || l.plot_rotation == 3 {
            (l.paper_height, l.paper_width)
        } else {
            (l.paper_width, l.paper_height)
        };
        if pw > 1e-6 && ph > 1e-6 {
            let (mm_per_unit, ..) = window_to_sheet(
                (wx1 - wx0, wy1 - wy0),
                (pw, ph),
                PlotScale::Fit,
            );
            return 1.0 / mm_per_unit.max(1e-9);
        }
    }
    if !fitted && num > 1e-12 && den > 1e-12 {
        // One paper-space unit spans this many millimetres on the page.
        let mm_per_unit = (num / den) * page_unit_mm;
        if mm_per_unit > 1e-9 {
            return 1.0 / mm_per_unit;
        }
    }
    // No usable plot scale — assume one unit per page unit (mm or inch).
    if fitted {
        1.0 / page_unit_mm
    } else {
        1.0
    }
}

/// A viewport OCS creates shows its UCS icon at the UCS origin
/// (viewport status bits 5 and 6, as other CAD programs write them).
pub fn show_ucs_icon_at_origin(vp: &mut document::entities::Viewport) {
    vp.status.ucs_icon_visible = true;
    vp.status.ucs_icon_at_origin = true;
}

/// Size a sheet (overall paper) viewport to the paper limits `min`..`max`,
/// framing the whole sheet with a small margin.
pub fn fit_sheet_viewport(vp: &mut document::entities::Viewport, min: (f64, f64), max: (f64, f64)) {
    let height = (max.1 - min.1).abs().max(1.0);
    // Paper-space center is an (x, y) point with z = 0.
    let center = document::types::Vector3::new((min.0 + max.0) / 2.0, (min.1 + max.1) / 2.0, 0.0);
    vp.center = center;
    vp.width = (max.0 - min.0).abs().max(1.0);
    vp.height = height;
    vp.view_target = center;
    vp.view_center = document::types::Vector3::ZERO;
    vp.view_height = height * 1.1;
}

/// The unprintable margins of a sheet as they appear on the rotated layout,
/// `(left, bottom, right, top)`. Stored margins belong to the medium's own
/// edges; a plot rotated by a quarter turn (`rotation` is the file's 0–3
/// code) shows the medium turned on the layout, so each margin moves to the
/// edge its side lands on — verified against limits written by the
/// commercial application: at 90° the medium's top margin is the layout's
/// left one and its left margin the layout's bottom one.
pub fn rotated_margins(
    (left, bottom, right, top): (f64, f64, f64, f64),
    rotation: i16,
) -> (f64, f64, f64, f64) {
    match rotation {
        1 => (top, left, bottom, right),
        2 => (right, top, left, bottom),
        3 => (bottom, right, top, left),
        _ => (left, bottom, right, top),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_centers_and_scales_within_margin() {
        // 100x100 window onto a 210x297 sheet, Fit. Limiting axis is width:
        // usable = 210/1.05 = 200; scale = 200/100 = 2.0.
        let (s, ox, oy) = window_to_sheet((100.0, 100.0), (210.0, 297.0), PlotScale::Fit);
        assert!((s - 2.0).abs() < 1e-9, "scale {s}");
        // Window is 100*2 = 200 wide/tall; centered on 210x297.
        assert!((ox - (210.0 - 200.0) / 2.0).abs() < 1e-9, "ox {ox}");
        assert!((oy - (297.0 - 200.0) / 2.0).abs() < 1e-9, "oy {oy}");
    }

    #[test]
    fn ratio_applies_exact_scale_and_centers() {
        // Ratio(0.5): scale is exactly 0.5; the scaled window is centered and
        // (ox, oy) is the sheet-mm position of its min corner.
        let (s, ox, oy) = window_to_sheet((100.0, 80.0), (210.0, 297.0), PlotScale::Ratio(0.5));
        assert!((s - 0.5).abs() < 1e-9);
        // scaled window = 50x40; centered box origin = ((210-50)/2,(297-40)/2).
        assert!((ox - (210.0 - 50.0) / 2.0).abs() < 1e-9, "ox {ox}");
        assert!((oy - (297.0 - 40.0) / 2.0).abs() < 1e-9, "oy {oy}");
    }
}
