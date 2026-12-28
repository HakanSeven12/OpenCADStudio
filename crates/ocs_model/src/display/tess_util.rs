// Shared helpers used by per-entity tessellation impls in `crate::entities`
// and the dispatcher in `crate::scene::convert::tessellate`.
//
// Cross-entity rendering helpers live here.

use document::types::Color as AcadColor;
use glam::Vec3;

use crate::display::wire_model::{SnapHint, TangentGeom, WireModel};

/// Output of the fallback per-entity geometry path used by entities not
/// covered by the render conversion pipeline (Viewport, Insert, Hatch
/// outline, Ole2Frame). Tuple form preserved to avoid touching every
/// callsite when the dispatcher wraps these into a WireModel.
///
/// Layout: `(points, snap_pts, tangent_geoms, key_vertices)`.
///
/// `points` are ABSOLUTE world coordinates in f64 — the dispatcher splits them
/// into the double-single high/low pair the relative-to-eye renderer needs, so
/// fallback outlines (hatch boundary, viewport/insert/ole2frame frames) stay
/// glued to their fills at UTM scale instead of quantizing ~0.5 m in f32.
pub type FallbackGeometry = (
    Vec<[f64; 3]>,
    Vec<(Vec3, SnapHint)>,
    Vec<TangentGeom>,
    Vec<[f64; 3]>,
);

// ── Colour helper ──────────────────────────────────────────────────────────

/// Convert a document Color (ACI index or true-color) to a GPU RGBA value.
/// An index draws in its screen colour (`screen_palette`), not in the RGB its
/// properties show.
pub fn aci_to_rgba(color: &AcadColor) -> [f32; 4] {
    if let AcadColor::Index(index @ 1..=255) = color {
        let [r, g, b] = crate::display::screen_palette::screen_rgb(*index);
        return [r, g, b, 1.0];
    }
    if let Some((r, g, b)) = color.rgb() {
        let rgb = [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0];
        // Only colour 7 swaps white/black with the background; any other
        // colour — a true colour, or ACI 255 — is drawn as authored.
        let [r, g, b] = if matches!(color, AcadColor::Index(7)) {
            rgb
        } else {
            authored_rgb(rgb)
        };
        [r, g, b, 1.0]
    } else {
        WireModel::WHITE
    }
}

pub use ocs_text::screen_palette::{authored_rgb, is_authored_white};
