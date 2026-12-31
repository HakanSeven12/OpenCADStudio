//! Viewport overlay widgets.

pub mod authoring;
mod crosshair;
#[cfg(test)]
mod cursor_list_tests;
mod dynamic_input;
mod grid;
mod layers;
mod selection_color;
mod selection_draw;
#[cfg(test)]
mod tests;
mod ucs_icon;

pub use crosshair::*;
pub use dynamic_input::*;
pub use grid::*;
pub use layers::*;
pub use selection_color::*;
pub use ucs_icon::*;

use std::cell::RefCell;

use glam::{Mat4, Vec3};
use iced::mouse;
use iced::widget::canvas;
use iced::{Color, Element, Length, Point, Size, Theme};

use crate::ui::grid_lines::{LineLayer, PixelGrid};
use crate::ui::prefs::CursorType;

use crate::ui::prefs::IsoPlane;
use crate::ui::message::Message;
use crate::scene::model::object::GripShape;
use crate::scene::SelectionState;
use crate::ui::style::text::{crisp_point, crisp_px, snap_point};

use crate::snap::SnapType;
use std::sync::Arc;

/// Original crosshair geometry retained at the default setting values.
pub const CROSSHAIR_SQ: f32 = 7.5;
pub const CROSSHAIR_ARM: f32 = 60.0;
pub use crate::command::TRACKING_DASH_PX;
const DEFAULT_CURSOR_SIZE: i32 = 5;
const CONSTRAINT_HOVER_MARKER_RADIUS: f32 = 7.0;

use crate::scene::parametric_constraints::{
    glyph_hit_test_entries, glyph_is_compact, glyph_is_fixed, glyph_is_vertical, GlyphEntry,
    GLYPH_SIZE,
};

/// The lock mark a dynamic dimension carries (`DYNAMIC_DIMENSION_GLYPH`).
fn is_dynamic_dimension_glyph(label: &str) -> bool {
    label == crate::scene::parametric_constraints::DYNAMIC_DIMENSION_GLYPH
}

fn draw_smooth_constraint_glyph(frame: &mut canvas::Frame, center: Point, color: Color) {
    let curve = canvas::Path::new(|builder| {
        for step in 0..=16 {
            let x = -7.0 + step as f32 * 0.875;
            let y = 0.012 * x * x * x;
            let point = Point::new(center.x + x, center.y - y);
            if step == 0 {
                builder.move_to(point);
            } else {
                builder.line_to(point);
            }
        }
    });
    frame.stroke(
        &curve,
        canvas::Stroke::default().with_color(color).with_width(1.45),
    );
    frame.fill(&canvas::Path::circle(center, 1.35), color);
}

fn draw_tangent_constraint_glyph(frame: &mut canvas::Frame, center: Point, color: Color) {
    let radius = 4.5;
    let circle_center = Point::new(center.x - 0.3, center.y + 2.75);
    let diagonal = radius * std::f32::consts::FRAC_1_SQRT_2;
    let contact = Point::new(circle_center.x - diagonal, circle_center.y - diagonal);
    let tangent_end = Point::new(contact.x + 8.0, contact.y - 8.0);
    let stroke = canvas::Stroke::default().with_color(color).with_width(1.35);

    frame.stroke(&canvas::Path::circle(circle_center, radius), stroke);
    frame.stroke(&canvas::Path::line(contact, tangent_end), stroke);
}

fn draw_concentric_constraint_glyph(frame: &mut canvas::Frame, center: Point, color: Color) {
    let stroke = canvas::Stroke::default().with_color(color).with_width(1.25);
    frame.stroke(&canvas::Path::circle(center, 4.7), stroke);
    frame.stroke(&canvas::Path::circle(center, 2.15), stroke);
}

/// The reference bar's padlock: white with a small orange point marker
/// when one point is held, red when a whole curve or segment is.
fn draw_fixed_constraint_glyph(
    frame: &mut canvas::Frame,
    center: Point,
    lock: Color,
    badge: Color,
    point_marker: bool,
) {
    let shackle = canvas::Path::new(|builder| {
        let shackle_center = Point::new(center.x, center.y - 1.6);
        for step in 0..=12 {
            let angle = std::f32::consts::PI * (1.0 - step as f32 / 12.0);
            let point = Point::new(
                shackle_center.x + angle.cos() * 3.1,
                shackle_center.y - angle.sin() * 3.1,
            );
            if step == 0 {
                builder.move_to(Point::new(point.x, center.y - 0.6));
                builder.line_to(point);
            } else {
                builder.line_to(point);
            }
        }
        builder.line_to(Point::new(center.x + 3.1, center.y - 0.6));
    });
    frame.stroke(
        &shackle,
        canvas::Stroke::default().with_color(lock).with_width(1.5),
    );
    let body = canvas::Path::rounded_rectangle(
        Point::new(center.x - 5.0, center.y - 0.8),
        Size::new(10.0, 7.6),
        1.4.into(),
    );
    frame.fill(&body, lock);
    frame.stroke(
        &canvas::Path::line(
            Point::new(center.x, center.y + 1.4),
            Point::new(center.x, center.y + 4.6),
        ),
        canvas::Stroke::default().with_color(badge).with_width(1.3),
    );
    if point_marker {
        frame.stroke(
            &canvas::Path::rectangle(
                Point::new(center.x + 4.0, center.y + 3.6),
                Size::new(4.6, 4.6),
            ),
            canvas::Stroke::default()
                .with_color(Color::from_rgb8(224, 130, 62))
                .with_width(1.2),
        );
    }
}

/// The reference bar's Vertical mark: a red datum line hatched on its left,
/// the constrained direction beside it, plus the orange point marker for a
/// two-point relation.
fn draw_vertical_constraint_glyph(
    frame: &mut canvas::Frame,
    center: Point,
    text: Color,
    point_marker: bool,
) {
    let datum = Color::from_rgb8(214, 76, 76);
    let datum_x = center.x - 2.5;
    let stroke = canvas::Stroke::default().with_color(datum).with_width(1.5);
    frame.stroke(
        &canvas::Path::line(
            Point::new(datum_x, center.y - 6.5),
            Point::new(datum_x, center.y + 6.5),
        ),
        stroke,
    );
    for step in 0..3 {
        let y = center.y - 4.5 + step as f32 * 4.0;
        frame.stroke(
            &canvas::Path::line(Point::new(datum_x, y), Point::new(datum_x - 4.0, y + 3.5)),
            stroke,
        );
    }
    frame.stroke(
        &canvas::Path::line(
            Point::new(center.x + 2.5, center.y - 6.0),
            Point::new(center.x + 2.5, center.y + 6.0),
        ),
        canvas::Stroke::default().with_color(text).with_width(1.4),
    );
    if point_marker {
        frame.stroke(
            &canvas::Path::rectangle(
                Point::new(center.x + 4.5, center.y - 2.3),
                Size::new(4.6, 4.6),
            ),
            canvas::Stroke::default()
                .with_color(Color::from_rgb8(224, 130, 62))
                .with_width(1.2),
        );
    }
}

/// A Geometry Cleanup error, or a gap that kept HATCH from a closed boundary,
/// marked with an X.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CleanupMarker {
    /// Screen-space position (viewport-relative pixels).
    pub pos: Point,
    /// Its menu is open, its error is picked, or its gap was zoomed to: drawn
    /// larger.
    pub active: bool,
}

/// Half the size of a Geometry Cleanup marker, in pixels.
pub const CLEANUP_MARKER_HALF: f32 = 5.0;

fn draw_cleanup_marker(frame: &mut canvas::Frame, marker: CleanupMarker) {
    let r = if marker.active {
        CLEANUP_MARKER_HALF + 2.0
    } else {
        CLEANUP_MARKER_HALF
    };
    let Point { x, y } = marker.pos;
    let cross = canvas::Path::new(|b| {
        b.move_to(Point::new(x - r, y - r));
        b.line_to(Point::new(x + r, y + r));
        b.move_to(Point::new(x - r, y + r));
        b.line_to(Point::new(x + r, y - r));
    });
    // A dark edge under the red cross keeps it seen on any background.
    let edge = canvas::Stroke::default()
        .with_color(Color::from_rgba(0.0, 0.0, 0.0, 0.6))
        .with_width(4.0);
    let red = canvas::Stroke::default()
        .with_color(Color::from_rgb(0.95, 0.25, 0.2))
        .with_width(2.0);
    frame.stroke(&cross, edge);
    frame.stroke(&cross, red);
}

// ── Grip marker data ──────────────────────────────────────────────────────

/// Describes one grip to be drawn in the viewport overlay.
///
/// `PartialEq` feeds the cached grips layer key: the static grip geometry is
/// only rebuilt when a marker's position, shape, or interaction flag changes.
#[derive(Clone, Debug, PartialEq)]
pub struct GripMarker {
    /// Screen-space position (viewport-relative pixels).
    pub pos: Point,
    /// Explicit marker shape.
    pub shape: GripShape,
    /// True → grip is currently being dragged (drawn filled red).
    pub is_hot: bool,
    /// True → pointer is over this grip (drawn with the hover fill).
    pub is_hovered: bool,
    /// Screen-plane direction with positive Y pointing up.
    pub dir: Option<[f32; 2]>,
    /// True → a plugin-declared custom grip (API v11). Its idle, hover and
    /// active paint matches the built-in selection grips.
    pub is_plugin: bool,
    pub is_authoring: bool,
    pub is_dynamic: bool,
    /// Drawn filled in the grip colour (a group's centre grip).
    pub is_filled: bool,
}

/// World → viewport-local screen via relative-to-eye: subtract the f64 eye
/// first so points near the camera stay precise at UTM-scale coords.
/// Rejects points on/behind the perspective eye plane before dividing by W —
/// without this a behind-camera point wraps to a finite mirrored coordinate
/// (screen centre for on-axis points) and strokes garbage (#46). The guard is
/// shared with picking and snapping through `scene::view::projection`.
fn project_point(
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: iced::Rectangle,
    world: glam::DVec3,
) -> Option<Point> {
    crate::scene::view::projection::project_screen(view_rot, eye, bounds, world)
}

/// Clip the screen segment `p0`→`p1` to `bounds` (Liang–Barsky), returning the
/// visible part, or `None` when it misses entirely.
///
/// Use this before stroking anything **dashed**. A dash pattern is measured in
/// pixels, so the tessellator emits a quad every few pixels and a path's cost
/// scales with its screen length. Guides are built from projected world points,
/// which land millions of pixels away for a far or huge entity — millions of
/// quads, gigabytes, and the process dies (#406). It is tempting to assume the
/// canvas clips this for us; it does not — clipping happens after tessellation,
/// so the quads are all built first. Clip up front instead.
///
/// The box is padded by one dash period's worth so a guide still visibly runs
/// off the edge rather than stopping flush against it.
fn clip_seg(p0: Point, p1: Point, bounds: iced::Rectangle) -> Option<(Point, Point)> {
    const PAD: f32 = 16.0;
    let (xmin, ymin) = (-PAD, -PAD);
    let (xmax, ymax) = (bounds.width + PAD, bounds.height + PAD);
    let (dx, dy) = (p1.x - p0.x, p1.y - p0.y);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [
        (-dx, p0.x - xmin),
        (dx, xmax - p0.x),
        (-dy, p0.y - ymin),
        (dy, ymax - p0.y),
    ] {
        if p == 0.0 {
            // Parallel to this edge: outside it means the whole segment is out.
            if q < 0.0 {
                return None;
            }
            continue;
        }
        let r = q / p;
        if p < 0.0 {
            if r > t1 {
                return None;
            }
            t0 = t0.max(r);
        } else {
            if r < t0 {
                return None;
            }
            t1 = t1.min(r);
        }
    }
    Some((
        Point::new(p0.x + t0 * dx, p0.y + t0 * dy),
        Point::new(p0.x + t1 * dx, p0.y + t1 * dy),
    ))
}

/// Build a snap-guide end on the acquired screen ray, not on the noisy
/// cursor-to-base line. Returns the normalized ray and its forward tip.
fn extension_guide_tip(
    base: Point,
    snapped: Point,
    acquired_direction: Option<Point>,
) -> Option<(Point, Point)> {
    let delta = acquired_direction.unwrap_or(Point::new(snapped.x - base.x, snapped.y - base.y));
    let len = delta.x.hypot(delta.y);
    if !len.is_finite() || len <= 1e-3 {
        return None;
    }
    let u = Point::new(delta.x / len, delta.y / len);
    let along = (snapped.x - base.x) * u.x + (snapped.y - base.y) * u.y;
    let tip = Point::new(base.x + u.x * (along + 18.0), base.y + u.y * (along + 18.0));
    Some((u, tip))
}

#[cfg(test)]
mod extension_guide_tests {
    use super::*;

    #[test]
    fn acquired_extension_guide_stays_on_its_origin_when_cursor_wanders() {
        let base = Point::new(100.0, 200.0);
        for snap in [
            Point::new(140.0, 202.0),
            Point::new(175.0, 193.0),
            Point::new(240.0, 215.0),
        ] {
            let (unit, tip) =
                extension_guide_tip(base, snap, Some(Point::new(300.0, 0.0))).unwrap();
            assert!((unit.y).abs() < 1e-5);
            assert!((tip.y - base.y).abs() < 1e-5);
            assert!((tip.x - (snap.x + 18.0)).abs() < 1e-5);
        }
    }

    #[test]
    fn extension_guide_fallback_keeps_original_behavior_without_acquired_ray() {
        let base = Point::new(100.0, 200.0);
        let snap = Point::new(130.0, 240.0);
        let (u, tip) = extension_guide_tip(base, snap, None).unwrap();
        assert!((u.x - 0.6).abs() < 1e-5);
        assert!((u.y - 0.8).abs() < 1e-5);
        assert!((tip.x - 140.8).abs() < 1e-4);
        assert!((tip.y - 254.4).abs() < 1e-4);
    }
}

/// An acquired OST tracking point with its screen position.
///
/// `PartialEq` feeds the cached tracking-marks layer key: two frames show the
/// same crosses only when every acquired point sits on the same pixel.
#[derive(Clone, Debug, PartialEq)]
pub struct OstTrackPoint {
    pub screen: Point,
    /// Acquired by the typed TT modifier rather than by cursor dwell.
    pub temporary: bool,
    /// The oldest point dropped by the acquisition cap.
    pub evicted: bool,
}

/// Where the two alignment lines of a tracking lock cross, on screen; none
/// for a single line. Each is given by two points on it.
fn lines_crossing(lines: &[(Point, Point)]) -> Option<Point> {
    let &[(a, a1), (b, b1)] = lines else {
        return None;
    };
    let (u, v) = (a1 - a, b1 - b);
    let cross = u.x * v.y - u.y * v.x;
    if cross.abs() <= 1e-4 * u.x.hypot(u.y) * v.x.hypot(v.y) {
        return None;
    }
    let t = ((b.x - a.x) * v.y - (b.y - a.y) * v.x) / cross;
    Some(Point::new(a.x + u.x * t, a.y + u.y * t))
}

#[test]
fn a_tracking_lock_is_marked_where_its_two_lines_cross() {
    let level = (Point::new(10.0, 50.0), Point::new(20.0, 50.0));
    let upright = (Point::new(70.0, 0.0), Point::new(70.0, -5.0));
    assert_eq!(lines_crossing(&[level, upright]), Some(Point::new(70.0, 50.0)));
    assert_eq!(lines_crossing(&[level]), None);
    assert_eq!(lines_crossing(&[level, level]), None);
}

pub fn selection_overlay<'a>(overlay: SelectionCanvas) -> Element<'a, Message> {
    canvas(overlay)
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// One authoring dimension's static drawing batch (witness lines, round/base
/// grips, segments, labels, clip). `PartialEq` feeds the cached authoring
/// layer key so this geometry is only rebuilt when the batch actually changes.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoringDimension {
    pub selected: bool,
    pub is_action: bool,
    pub lines: Vec<[Point; 2]>,
    pub round_grips: Vec<Point>,
    pub base_grips: Vec<Point>,
    pub lookup_grips: Vec<Point>,
    pub dimensions: Vec<[Point; 2]>,
    pub labels: Vec<(Point, String)>,
    pub grips: Vec<(Point, Option<Point>)>,
    pub clip: iced::Rectangle,
}

/// What the overlay over the drawing draws in one frame.
pub struct SelectionCanvas {
    pub selection: std::rc::Rc<RefCell<SelectionState>>,
    pub snap: Option<(Point, SnapType)>,
    /// Screen position of the endpoint an active Extension snap extends from,
    /// so the dashed extension guide line can be drawn back to it. (#238)
    pub snap_ext_base: Option<Point>,
    /// Second extension-guide base, present only for an extended intersection so
    /// both crossing extensions stay drawn when the crossing is caught. (#247, #259)
    pub snap_ext_base2: Option<Point>,
    pub snap_ext_dir: Option<Point>,
    pub grips: Vec<GripMarker>,
    /// Each selected spline control polygon, its closed state, and whether it is
    /// a spline-fit polyline's frame (grey dots) rather than a CV frame.
    pub control_polygons: Vec<(Vec<Point>, bool, bool)>,
    /// A grip drag's rubber band: from the grip's starting point (a circle's
    /// centre for its quadrant) to the cursor.
    pub grip_rubber: Option<(Point, Point)>,
    /// GROUPDISPLAYMODE 2: the box round each group picked whole.
    pub group_boxes: Vec<Vec<Point>>,
    /// Active 3D pane / floating viewport rectangle. Grip markers are clipped
    /// here so orbiting cannot leak them into paper space or adjacent panes.
    pub grip_clip: Option<iced::Rectangle>,
    /// One UCS icon per Model pane (each viewport shows its own at its origin);
    /// a single entry for paper / floating-viewport. Only the active pane's
    /// entry carries hover/selected (grips).
    pub ucs_icons: Vec<UcsIconParams>,
    pub ost_points: Vec<OstTrackPoint>,
    /// Active OTRACK alignments, each (acquired tracking point, locked cursor)
    /// in screen space. Drawn as dashed guides extended a little past the
    /// cursor so the extension / tracking line the user snapped to is visible
    /// (#219). An intersection lock contributes both of its crossing vectors,
    /// so the point reads as their meeting rather than a lone guide (#1313).
    pub otrack_lines: Vec<(Point, Point)>,
    /// The acquired Parallel-snap reference point (screen), marked with a small
    /// ∥ glyph so the user sees which line is the parallel reference. (#277)
    pub parallel_ref_marker: Option<Point>,
    /// The centre of the circle or arc last hovered with the Center snap on,
    /// marked so it can be seen before the cursor reaches it (#311).
    pub centre_cue: Option<Point>,
    /// The Geometry Cleanup errors in view, each marked with an X.
    pub cleanup_markers: Vec<CleanupMarker>,
    pub show_viewcube: bool,
    /// Divider bars (pixel rects, canvas-relative) between Model panes — drawn
    /// as filled lines and used to suppress the crosshair over a divider.
    pub dividers: Vec<iced::Rectangle>,
    /// When a pane move is armed (drag handle pressed), the source pane's rect
    /// (px) — dimmed, with a ghost card dragged along under the cursor.
    pub pane_move_rect: Option<iced::Rectangle>,
    /// The pane under the cursor during a pane move (drop target), highlighted.
    pub pane_drop_rect: Option<iced::Rectangle>,
    /// The Model viewport under the cursor (px) and the alpha of its faint
    /// outline (VPHIGHLIGHT / VPHIGHLIGHTOPACITY). `None` with one viewport.
    pub pane_hover: Option<(iced::Rectangle, f32)>,
    /// Which interactive navigation tool is armed. Any of them hides the
    /// crosshair — the viewport is being driven, not drawn on — and each
    /// picks its own cursor in `mouse_interaction`.
    pub nav: NavCursor,
    /// A ribbon dropdown (or similar overlay) is open over the viewport. The
    /// crosshair is not drawn and the OS cursor is shown normally so the panel
    /// is usable instead of the cursor vanishing over it. (#227)
    pub suppressed: bool,
    /// The entity under the crosshair is on a locked layer — draw a small lock
    /// badge by the cursor so the user knows it can't be edited.
    pub hover_locked: bool,
    /// Background of the active drawing space. Crosshair contrast follows this
    /// rather than the UI theme, which may be light over a dark model viewport.
    pub crosshair_bg: [f32; 4],
    pub crosshair: CrosshairOptions,
    /// MATCHPROP is armed: the crosshair gives way to a paintbrush cursor
    /// whose tip marks the pick point.
    pub show_match_brush: bool,
    pub selection_visual: SelectionVisualOptions,
    /// Memoised constraint-glyph entries (precomputed anchor/outward/label +
    /// layout) shared with the hit-test and tooltip paths — draw reads
    /// `top_left`/`size` directly and never recomputes offsets or clones
    /// labels.
    pub constraint_glyphs: Arc<[GlyphEntry]>,
    /// Per-glyph selection flags, parallel to `constraint_glyphs`, applied
    /// post-hoc by the view layer — deliberately outside the memoised entries
    /// so selection changes never invalidate the placement cache.
    pub constraint_glyph_selected: Arc<[bool]>,
    /// Localized kind name made visible after the app-level hover dwell.
    pub constraint_glyph_tooltip: Option<String>,
    /// Symbol shown beside the cursor while it targets an entity that already
    /// participates in an enabled geometric constraint.
    pub constraint_cursor_badge: Option<String>,
    pub authoring_visibility: Option<(Point, String, iced::Rectangle, bool)>,
    pub authoring_points: Vec<(Point, Point, String, iced::Rectangle, bool)>,
    pub authoring_dimensions: Vec<AuthoringDimension>,
    pub authoring_visual: authoring::AuthoringVisualOptions,
    pub authoring_feedback: authoring::AuthoringFeedback,
}

/// The move gizmo: an arrow per axis (X red, Y green, Z blue) from the
/// centre grip and a square per axis pair; the hovered or dragged part is
/// yellow.
fn draw_move_gizmo(frame: &mut canvas::Frame, grips: &[GripMarker]) {
    use crate::scene::pick::grip::{gizmo_plane_axes, GIZMO_AXIS_PX};
    const COLORS: [Color; 3] = [
        Color::from_rgb(0.90, 0.22, 0.20),
        Color::from_rgb(0.27, 0.70, 0.29),
        Color::from_rgb(0.18, 0.52, 0.93),
    ];
    let active = Color::from_rgb(1.0, 0.84, 0.0);
    // Unit screen direction (y down) and tip of each shown arrow.
    let mut axes: [Option<(Point, iced::Vector)>; 3] = [None; 3];
    for grip in grips {
        if let (GripShape::GizmoAxis(k), Some([dx, dy])) = (grip.shape, grip.dir) {
            axes[k as usize % 3] = Some((grip.pos, iced::Vector::new(dx, -dy)));
        }
    }
    let Some(center) = axes
        .iter()
        .flatten()
        .next()
        .map(|(tip, d)| Point::new(tip.x - d.x * GIZMO_AXIS_PX, tip.y - d.y * GIZMO_AXIS_PX))
    else {
        return;
    };
    for grip in grips {
        let GripShape::GizmoPlane(k) = grip.shape else {
            continue;
        };
        let (a, b) = gizmo_plane_axes(k);
        let (Some((_, a)), Some((_, b))) = (axes[a as usize], axes[b as usize]) else {
            continue;
        };
        let corner = |u: f32, v: f32| {
            Point::new(
                center.x + (a.x * u + b.x * v) * GIZMO_AXIS_PX,
                center.y + (a.y * u + b.y * v) * GIZMO_AXIS_PX,
            )
        };
        let quad = canvas::Path::new(|p| {
            p.move_to(corner(0.18, 0.18));
            p.line_to(corner(0.42, 0.18));
            p.line_to(corner(0.42, 0.42));
            p.line_to(corner(0.18, 0.42));
            p.close();
        });
        let lit = grip.is_hovered || grip.is_hot;
        let color = if lit {
            active
        } else {
            Color::from_rgb(0.85, 0.85, 0.85)
        };
        frame.fill(&quad, color.scale_alpha(if lit { 0.55 } else { 0.25 }));
        frame.stroke(
            &quad,
            canvas::Stroke::default().with_width(1.0).with_color(color),
        );
    }
    for grip in grips {
        let (GripShape::GizmoAxis(k), Some((tip, d))) = (
            grip.shape,
            grip.dir
                .map(|[dx, dy]| (grip.pos, iced::Vector::new(dx, -dy))),
        ) else {
            continue;
        };
        let color = if grip.is_hovered || grip.is_hot {
            active
        } else {
            COLORS[k as usize % 3]
        };
        let base = Point::new(tip.x - d.x * 13.0, tip.y - d.y * 13.0);
        frame.stroke(
            &canvas::Path::line(center, base),
            canvas::Stroke::default().with_width(2.5).with_color(color),
        );
        let head = canvas::Path::new(|p| {
            p.move_to(tip);
            p.line_to(Point::new(base.x - d.y * 6.0, base.y + d.x * 6.0));
            p.line_to(Point::new(base.x + d.y * 6.0, base.y - d.x * 6.0));
            p.close();
        });
        frame.fill(&head, color);
    }
}

/// A grip colour set as a true colour or an ACI index; `None` for the
/// theme's own colour.
fn grip_display_color(rgb: Option<[u8; 3]>, aci: u8) -> Option<Color> {
    crate::ui::prefs::display_rgb(rgb, aci).map(|[r, g, b]| Color::from_rgb8(r, g, b))
}

fn idle_grip_color(
    grip: &GripMarker,
    palette: &iced::theme::Palette,
    visual: &SelectionVisualOptions,
) -> Color {
    if grip.is_dynamic {
        document::types::aci_table::aci_to_rgb(visual.grip_dynamic)
            .map(|(r, g, b)| Color::from_rgb8(r, g, b))
            .unwrap_or(palette.primary.base.color)
    } else if matches!(grip.shape, GripShape::Diamond | GripShape::Alignment) {
        // The table-cell fill grip and the alignment tag are light cyan, apart
        // from the cell range's square grips.
        Color::from_rgb8(0, 191, 255)
    } else {
        grip_display_color(visual.grip_rgb, visual.grip_color)
            .unwrap_or(palette.primary.base.color)
    }
}

/// The five corners of the alignment tag, clockwise from its top left: 0.69
/// units wide per unit of height, the straight sides ending 62% of the way
/// down and the point at the bottom.
fn alignment_tag_points(centre: Point, h: f32) -> [Point; 5] {
    let half_width = h * 0.69;
    [
        Point::new(centre.x - half_width, centre.y - h),
        Point::new(centre.x + half_width, centre.y - h),
        Point::new(centre.x + half_width, centre.y + h * 0.24),
        Point::new(centre.x, centre.y + h),
        Point::new(centre.x - half_width, centre.y + h * 0.24),
    ]
}

/// True when an idle marker paints in its grip colour rather than the
/// background: an explicitly filled grip, a dynamic-block grip, and the
/// selectors that are filled by design.
fn paints_filled(grip: &GripMarker) -> bool {
    grip.is_filled
        || grip.is_dynamic
        || matches!(
            grip.shape,
            GripShape::Dropdown
                | GripShape::DropdownAdjacent
                | GripShape::Diamond
                | GripShape::Alignment
        )
}

fn draw_grip_marker(
    frame: &mut canvas::Frame,
    grip: &GripMarker,
    palette: &iced::theme::Palette,
    visual: &SelectionVisualOptions,
    authoring: &authoring::AuthoringVisualOptions,
) {
    let sp = grip.pos;
    let h = if grip.is_authoring {
        authoring.grip_size / 2.0
    } else {
        visual.grip_size.clamp(1.0, 25.0)
    };
    let is_arrow = grip.shape == GripShape::Arrow;
    let path = match grip.shape {
        GripShape::Square => {
            canvas::Path::rectangle(Point::new(sp.x - h, sp.y - h), Size::new(h * 2.0, h * 2.0))
        }
        GripShape::Rectangle => {
            // Mid-segment stretch handle: small box, longer along the segment
            // direction so the affordance reads as "stretch perpendicular".
            let half_long = h * 1.4;
            let half_short = h * 0.7;
            let (cos_t, sin_t) = match grip.dir {
                Some([dx, dy]) if (dx * dx + dy * dy) > 1e-12 => {
                    let n = (dx * dx + dy * dy).sqrt();
                    (dx / n, -dy / n)
                }
                _ => (1.0, 0.0),
            };
            let ax = (cos_t * half_long, sin_t * half_long);
            let ay = (-sin_t * half_short, cos_t * half_short);
            canvas::Path::new(|b| {
                b.move_to(Point::new(sp.x + ax.0 + ay.0, sp.y + ax.1 + ay.1));
                b.line_to(Point::new(sp.x + ax.0 - ay.0, sp.y + ax.1 - ay.1));
                b.line_to(Point::new(sp.x - ax.0 - ay.0, sp.y - ax.1 - ay.1));
                b.line_to(Point::new(sp.x - ax.0 + ay.0, sp.y - ax.1 + ay.1));
                b.close();
            })
        }
        GripShape::Triangle | GripShape::Arrow => canvas::Path::new(|b| {
            let (forward_x, forward_y) = match grip.dir {
                Some([dx, dy]) if (dx * dx + dy * dy) > 1e-12 => {
                    let length = (dx * dx + dy * dy).sqrt();
                    (dx / length, -dy / length)
                }
                _ => (0.0, -1.0),
            };
            let side_x = -forward_y;
            let side_y = forward_x;
            let h = if is_arrow { (h * 1.3).min(h + 1.5) } else { h };
            let point = |forward: f32, side: f32| {
                Point::new(
                    sp.x + (forward_x * forward + side_x * side) * h,
                    sp.y + (forward_y * forward + side_y * side) * h,
                )
            };
            b.move_to(point(1.0, 0.0));
            if is_arrow {
                b.line_to(point(0.05, 0.95));
                b.line_to(point(0.05, 0.34));
                b.line_to(point(-1.0, 0.34));
                b.line_to(point(-1.0, -0.34));
                b.line_to(point(0.05, -0.34));
                b.line_to(point(0.05, -0.95));
            } else {
                b.line_to(point(-1.0, 1.0));
                b.line_to(point(-1.0, -1.0));
            }
            b.close();
        }),
        GripShape::Circle => canvas::Path::circle(Point::new(sp.x, sp.y), h),
        GripShape::Alignment => canvas::Path::new(|b| {
            let corners = alignment_tag_points(sp, h);
            b.move_to(corners[0]);
            for corner in &corners[1..] {
                b.line_to(*corner);
            }
            b.close();
        }),
        GripShape::Diamond => canvas::Path::new(|b| {
            let r = h * 1.25;
            b.move_to(Point::new(sp.x, sp.y - r));
            b.line_to(Point::new(sp.x + r, sp.y));
            b.line_to(Point::new(sp.x, sp.y + r));
            b.line_to(Point::new(sp.x - r, sp.y));
            b.close();
        }),
        GripShape::GizmoAxis(_) | GripShape::GizmoPlane(_) => return,
        GripShape::Dropdown | GripShape::DropdownAdjacent => canvas::Path::new(|b| {
            b.move_to(Point::new(sp.x - h, sp.y - h * 0.5));
            b.line_to(Point::new(sp.x + h, sp.y - h * 0.5));
            b.line_to(Point::new(sp.x, sp.y + h));
            b.close();
        }),
    };

    if grip.is_hot {
        let hot_color = grip_display_color(visual.grip_hot_rgb, visual.grip_hot)
            .unwrap_or(palette.danger.base.color);
        frame.fill(&path, hot_color);
    } else if grip.is_hovered {
        let pair = palette.primary.strong;
        let hover_color =
            grip_display_color(visual.grip_hover_rgb, visual.grip_hover).unwrap_or(pair.color);
        frame.fill(&path, hover_color);
        frame.stroke(
            &path,
            canvas::Stroke {
                width: 1.5,
                style: canvas::Style::Solid(pair.text),
                ..Default::default()
            },
        );
    } else {
        let color = if grip.is_authoring {
            authoring.grip
        } else {
            idle_grip_color(grip, palette, visual)
        };
        let fill = if paints_filled(grip) {
            color
        } else {
            palette.background.base.color.scale_alpha(0.7)
        };
        frame.fill(&path, fill);
        frame.stroke(
            &path,
            canvas::Stroke {
                width: if is_arrow { 1.0 } else { 1.5 },
                style: canvas::Style::Solid(if is_arrow {
                    palette.background.base.text.scale_alpha(0.55)
                } else {
                    color
                }),
                ..Default::default()
            },
        );
    }
}

impl SelectionCanvas {
    /// True when the cursor sits on a Model-pane divider, so `draw` can
    /// suppress the CAD crosshair there. The resize cursor itself is supplied
    /// by the input pane_grid layered above.
    fn divider_under(&self, cursor: mouse::Cursor, bounds: iced::Rectangle) -> bool {
        let last = self.selection.borrow().input.last_move_pos;
        cursor_on_divider(&self.dividers, cursor, bounds, last)
    }
}

/// True when the pointer lies in a divider's grab zone — the band where the
/// pane_grid above shows its resize arrows. That pane_grid owns the cursor
/// there: the stack hands this overlay a levitated cursor in `update` and
/// none at all (`Unavailable`) in `draw`. So the iced cursor is landed, and
/// when it is missing the viewport's own last pointer position decides;
/// otherwise the crosshair stays drawn on top of the arrows.
pub fn cursor_on_divider(
    dividers: &[iced::Rectangle],
    cursor: mouse::Cursor,
    bounds: iced::Rectangle,
    last_move_pos: Option<Point>,
) -> bool {
    let tol = crate::scene::TILE_RESIZE_LEEWAY_PX * 0.5;
    let Some(pos) = cursor.land().position_in(bounds).or(last_move_pos) else {
        return false;
    };
    dividers.iter().any(|d| {
        pos.x >= d.x - tol
            && pos.x <= d.x + d.width + tol
            && pos.y >= d.y - tol
            && pos.y <= d.y + d.height + tol
    })
}

impl canvas::Program<Message> for SelectionCanvas {
    type State = SelectionCanvasState;

    fn update(
        &self,
        _state: &mut Self::State,
        event: &iced::Event,
        bounds: iced::Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        // Pointer motion can be coalesced for CAD hit-testing. The crosshair
        // follows the window cursor, so it can repaint before that work runs.
        (matches!(event, iced::Event::Mouse(mouse::Event::CursorMoved { .. }))
            && self.crosshair.cursor_type == CursorType::Crosshair
            && !self.suppressed
            && self.nav == NavCursor::None
            && cursor.land().is_over(bounds))
        .then(canvas::Action::request_redraw)
    }

    fn mouse_interaction(
        &self,
        _state: &SelectionCanvasState,
        bounds: iced::Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        // A dropdown/overlay is open over the viewport — show the normal OS
        // cursor over the whole canvas instead of hiding it for the crosshair,
        // so the cursor doesn't vanish while using the panel. (#227)
        if self.suppressed {
            return mouse::Interaction::default();
        }
        // An armed navigation tool owns the whole viewport, and the cursor
        // says which one: a hand to drag the sheet, four-way arrows to swing
        // the model, a magnifier that carries the sign of the zoom actually
        // under way. Hovering before the drag starts shows the neutral "+"
        // magnifier rather than guessing a direction.
        if self.nav != NavCursor::None && cursor.is_over(bounds) {
            let dragging = self.selection.borrow().input.middle_down;
            return match self.nav {
                NavCursor::Pan => {
                    if dragging {
                        mouse::Interaction::Grabbing
                    } else {
                        mouse::Interaction::Grab
                    }
                }
                NavCursor::Orbit => mouse::Interaction::AllScroll,
                NavCursor::Zoom => {
                    if dragging && self.selection.borrow().input.zoom_dir_out {
                        mouse::Interaction::ZoomOut
                    } else {
                        mouse::Interaction::ZoomIn
                    }
                }
                NavCursor::None => unreachable!("guarded above"),
            };
        }
        if self.show_viewcube {
            if let Some(pos) = cursor.position_in(bounds) {
                use crate::scene::{VIEWCUBE_PAD, VIEWCUBE_REGION_PX};
                let vc_x = bounds.width - VIEWCUBE_REGION_PX - VIEWCUBE_PAD;
                let vc_y = VIEWCUBE_PAD;
                if pos.x >= vc_x
                    && pos.x <= vc_x + VIEWCUBE_REGION_PX
                    && pos.y >= vc_y
                    && pos.y <= vc_y + VIEWCUBE_REGION_PX
                {
                    return mouse::Interaction::None;
                }
            }
        }
        if let Some(pos) = cursor.position_in(bounds) {
            if self.crosshair.viewport.as_ref().is_some_and(|clip| !clip.contains(pos)) {
                return mouse::Interaction::Idle;
            }
            if glyph_hit_test_entries(&self.constraint_glyphs, pos).is_some() {
                return mouse::Interaction::Pointer;
            }
        }
        // The resize cursor over a divider is supplied by the input pane_grid
        // layered above this overlay; `draw` only suppresses the CAD crosshair
        // there (see `divider_under`).
        // Over the viewport (no divider, no viewcube): hide the system
        // cursor entirely. `Interaction::None` would let the stack fall
        // through to a sibling — `Hidden` is the explicit "no cursor"
        // signal that actually suppresses the OS arrow.
        if cursor.is_over(bounds) && self.crosshair.cursor_type == CursorType::Crosshair {
            mouse::Interaction::Hidden
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        state: &SelectionCanvasState,
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: iced::Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let frame_bounds = iced::Rectangle::with_size(bounds.size());
        let mut layers: Vec<canvas::Geometry> = Vec::new();

        // ── Pane dividers (Model-space tiled layout) ──────────────────────
        // Filled bars in the pane_grid spacing gaps, so adjacent panes read as
        // distinct viewports. Drawn first so all other overlays sit on top.
        if !self.dividers.is_empty() {
            let key = DividerLayerKey {
                bounds,
                palette: *theme.palette(),
                dividers: self.dividers.clone(),
            };
            layers.push(state.dividers.draw(renderer, frame_bounds, &key, |frame| {
                let divider = theme.palette().background.neutral.color;
                for d in &self.dividers {
                    let bar = canvas::Path::rectangle(
                        Point::new(d.x, d.y),
                        iced::Size::new(d.width.max(1.0), d.height.max(1.0)),
                    );
                    frame.fill(&bar, divider);
                }
            }));
        }

        // ── Pane move (drag-to-swap) ──────────────────────────────────────
        // While armed: dim the lifted source pane, highlight the drop target
        // under the cursor, and drag a translucent ghost card along the cursor
        // so the pane is visibly "moving".
        layers.push(transient_layer(renderer, bounds, |frame| {
            self.draw_pane_move(frame, theme);
            self.draw_selection_gesture(frame, theme);
        }));

        // ── Grip markers ──────────────────────────────────────────────────
        let grip_key = GripLayerKey {
            bounds,
            palette: *theme.palette(),
            grips: self.grips.clone(),
            control_polygons: self.control_polygons.clone(),
            grip_rubber: self.grip_rubber,
            // The group box is mid grey on a dark canvas, lighter grey on a
            // light one, as measured in the reference.
            group_boxes: {
                let colour = if crate::ui::style::common::canvas_is_light(self.crosshair_bg) {
                    Color::from_rgb8(151, 151, 151)
                } else {
                    Color::from_rgb8(124, 125, 126)
                };
                self.group_boxes
                    .iter()
                    .map(|corners| (corners.clone(), colour))
                    .collect()
            },
            grip_clip: self.grip_clip,
            selection_visual: self.selection_visual,
            authoring_style: AuthoringStyleKey::from(&self.authoring_visual),
            feedback_clip: self.authoring_feedback.clip,
            feedback_dependencies: self.authoring_feedback.dependencies.clone(),
            feedback_markers: self.authoring_feedback.markers.clone(),
        };
        layers.push(
            state
                .grips
                .draw(renderer, frame_bounds, &grip_key, |frame| {
                    self.draw_grips(frame, &grip_key.group_boxes, theme, bounds);
                }),
        );

        // Keep the viewport mask on its own geometry. The software renderer
        // drops a nested clip when it pastes primitives into a larger frame.
        let mut viewport_cursor = None;
        // ── Snap marker ───────────────────────────────────────────────────
        layers.push(transient_layer(renderer, bounds, |frame| {
            if let Some((sp, snap_type)) = self.snap {
                self.draw_snap_marker(frame, bounds, sp, snap_type);
            }
            viewport_cursor = self.draw_viewport_cursor(frame, renderer, theme, bounds, cursor);
            self.draw_ucs_icons(frame, bounds);
            self.draw_tracking(frame, theme, bounds);
        }));

        layers.extend(viewport_cursor);

        let authoring_active = self.authoring_visibility.is_some()
            || !self.authoring_points.is_empty()
            || !self.authoring_dimensions.is_empty();
        if authoring_active {
            let authoring_key = AuthoringLayerKey {
                bounds,
                crosshair_bg: self.crosshair_bg,
                visibility: self.authoring_visibility.clone(),
                points: self.authoring_points.clone(),
                dimensions: self.authoring_dimensions.clone(),
                authoring_style: AuthoringStyleKey::from(&self.authoring_visual),
            };
            layers.push(
                state
                    .authoring
                    .draw(renderer, frame_bounds, &authoring_key, |frame| {
                        self.draw_authoring(frame);
                    }),
            );
        }

        self.constraint_glyph_layers(state, renderer, theme, bounds, cursor, &mut layers);
        // Small cross at each acquired tracking point.
        if !self.ost_points.is_empty() {
            let tracking_key = TrackingMarksLayerKey {
                bounds,
                palette: *theme.palette(),
                ost_points: self.ost_points.clone(),
            };
            layers.push(state.tracking_marks.draw(
                renderer,
                frame_bounds,
                &tracking_key,
                |frame| {
                    self.draw_tracking_marks(frame, theme);
                },
            ));
        }

        ocs_base::perf::note_overlay_drawn();
        layers
    }
}

impl SelectionCanvas {
    /// The constraint glyphs, and the points of the hovered one over them.
    fn constraint_glyph_layers(
        &self,
        state: &SelectionCanvasState,
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: iced::Rectangle,
        cursor: mouse::Cursor,
        layers: &mut Vec<canvas::Geometry>,
    ) {
        let frame_bounds = iced::Rectangle::with_size(bounds.size());
        // Draw + hover + tooltip all read the memoised entries' precomputed
        // `top_left`/`size` — one shared `hovered` lookup feeds both the
        // draw and the hover, with no offset recompute or label clones.
        let hovered = cursor
            .position_in(bounds)
            .and_then(|point| glyph_hit_test_entries(&self.constraint_glyphs, point));
        if !self.constraint_glyphs.is_empty() {
            let glyph_key = GlyphLayerKey::new(
                bounds,
                &self.constraint_glyphs,
                &self.constraint_glyph_selected,
                *theme.palette(),
            );
            layers.push(
                state
                    .glyphs
                    .draw(renderer, frame_bounds, &glyph_key, |frame| {
                        draw_constraint_glyph_layer(
                            frame,
                            &self.constraint_glyphs,
                            &self.constraint_glyph_selected,
                            theme.palette(),
                        );
                    }),
            );
        }
        if let Some(index) = hovered {
            layers.push(transient_layer(renderer, bounds, |frame| {
                self.draw_glyph_hover(frame, &self.constraint_glyphs[index], theme, bounds);
            }));
        }
    }
}
