//! The UCS icon: its place, its geometry, and its drawing.
//!
//! Draws a small X/Y/Z axis tripod in the bottom-left corner of the viewport.
//! The axis directions are projected from world space so the icon rotates with
//! the camera. Axis lengths are proportional (foreshortening preserved), depth
//! ordering is computed from NDC Z, and axes going away from the viewer are
//! drawn as outlined circles with reduced opacity.

use super::*;

/// Parameters for the screen-space UCS icon drawn in the viewport corner.
pub struct UcsIconParams {
    /// View-projection matrix used to project world axis directions to screen.
    pub view_proj: Mat4,
    /// Viewport bounds (used for NDC → pixel conversion).
    pub bounds: iced::Rectangle,
    /// The viewport size `bounds` and `origin_screen` were computed from when
    /// the view was built. The canvas can be laid out at another size on the
    /// frame the overlay is drawn (the size is measured during layout, after
    /// the view is built), so the icon is refitted to the real canvas.
    pub canvas: (f32, f32),
    /// The active UCS axis directions in world space (X, Y, Z). Plain WCS is
    /// `(Vec3::X, Vec3::Y, Vec3::Z)`; a UCS rotates the tripod to match.
    pub axes: (Vec3, Vec3, Vec3),
    /// Absolute screen position of the UCS origin, when the icon should track
    /// it (UCSICON ORigin). `None` → pin to the corner. The tripod still snaps
    /// back to the corner if this point falls outside the viewport bounds.
    pub origin_screen: Option<Point>,
    /// Cursor is over the icon — brighten the tripod (hover affordance).
    pub hover: bool,
    /// Icon is selected — draw draggable grip squares at the origin and tips.
    pub selected: bool,
}

const UCS_ICON_MARGIN: f32 = 50.0;

/// Refit an icon's rectangle and tracked origin from the viewport size the
/// view was built with (`canvas`) to the size the overlay canvas really has
/// (`actual`). The corner anchor is `(x + 50, y + max(h - 50, 50))`: built from
/// a transient size (a layout probe, a dialog closing) it lands at the top.
pub fn fit_ucs_icon_to_canvas(
    canvas: (f32, f32),
    actual: iced::Size,
    bounds: iced::Rectangle,
    origin: Option<Point>,
) -> (iced::Rectangle, Option<Point>) {
    let ok = |v: f32| v.is_finite() && v >= 1.0;
    if !(ok(canvas.0) && ok(canvas.1) && ok(actual.width) && ok(actual.height)) {
        return (bounds, origin);
    }
    let (sx, sy) = (actual.width / canvas.0, actual.height / canvas.1);
    if (sx - 1.0).abs() < 1e-3 && (sy - 1.0).abs() < 1e-3 {
        return (bounds, origin);
    }
    let fitted = iced::Rectangle {
        x: bounds.x * sx,
        y: bounds.y * sy,
        width: bounds.width * sx,
        height: bounds.height * sy,
    };
    // The camera's scale follows the viewport height (an orthographic view
    // keeps its half-height, a perspective one its vertical field of view), so
    // a projected point keeps its offset from the viewport centre times the
    // height ratio, on both axes. Scaling the point itself by the width ratio
    // from the top-left edge moves it sideways whenever only the width differs.
    let origin = origin.map(|p| {
        let (old_cx, old_cy) = (
            bounds.x + bounds.width * 0.5,
            bounds.y + bounds.height * 0.5,
        );
        let (new_cx, new_cy) = (
            fitted.x + fitted.width * 0.5,
            fitted.y + fitted.height * 0.5,
        );
        Point::new(new_cx + (p.x - old_cx) * sy, new_cy + (p.y - old_cy) * sy)
    });
    (fitted, origin)
}

static LAST_WINDOW_CLOSE: std::sync::Mutex<Option<iced::time::Instant>> =
    std::sync::Mutex::new(None);

/// A window or dialog closed: for two seconds the UCS icon logs each frame
/// when `OCS_DEBUG_UCSICON=1`.
pub fn note_window_close() {
    if let Ok(mut at) = LAST_WINDOW_CLOSE.lock() {
        *at = Some(iced::time::Instant::now());
    }
}

pub(super) fn ucs_icon_debug(
    built_for: (f32, f32),
    actual: iced::Size,
    bounds: iced::Rectangle,
    vp: Mat4,
    axes: (Vec3, Vec3, Vec3),
    origin: Option<Point>,
) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| std::env::var("OCS_DEBUG_UCSICON").is_ok_and(|v| v == "1")) {
        return;
    }
    let recent = LAST_WINDOW_CLOSE
        .lock()
        .ok()
        .and_then(|at| *at)
        .is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(2));
    if !recent {
        return;
    }
    let anchor =
        ucs_icon_geometry(vp, bounds, axes, origin).map(|(o, at_origin, _)| (o, at_origin));
    eprintln!(
        "[ucsicon] built_for={built_for:?} canvas={:?} rect={bounds:?} origin={origin:?} anchor={anchor:?}",
        (actual.width, actual.height)
    );
}
const UCS_ICON_LEN: f32 = 38.0; // longest axis arm in screen pixels
const UCS_ICON_TIP: f32 = 7.0; // arrowhead size in pixels
const UCS_GRIP_BOX: f32 = 7.0; // selected-grip square size in pixels

/// One projected UCS axis arm: scaled screen delta from the anchor plus its
/// depth (for back-to-front draw order).
struct IconAxis {
    pub(super) dx: f32,
    pub(super) dy: f32,
    sc_len: f32,
    depth: f32,
}

/// Screen positions of the UCS icon grips, present only when the tripod is
/// anchored at the on-screen UCS origin (i.e. draggable). `tips` is X, Y, Z.
pub struct UcsIconHit {
    pub origin: Point,
    pub tips: [Point; 3],
}

/// Shared icon geometry used by both the renderer and the grip hit-test, so the
/// two never drift. Projects the UCS axis directions to screen, picks the
/// anchor (on-screen origin when available, else the corner) and returns each
/// axis's scaled screen delta. The bool is `at_origin` — true when anchored at
/// the projected origin, which is the only state where grips are live.
fn ucs_icon_geometry(
    vp: Mat4,
    bounds: iced::Rectangle,
    axes: (Vec3, Vec3, Vec3),
    origin_screen: Option<Point>,
) -> Option<(Point, bool, [IconAxis; 3])> {
    if bounds.width < 10.0 || bounds.height < 10.0 {
        return None;
    }

    // Transform directions directly. Projecting a point at the eye origin is
    // undefined in perspective views.
    let axis_screen = |axis: Vec3| -> Option<(f32, f32, f32, f32)> {
        let clip = vp * axis.extend(0.0);
        if !clip.x.is_finite() || !clip.y.is_finite() || !clip.z.is_finite() {
            return None;
        }
        let dx = clip.x * 0.5 * bounds.width;
        let dy = -clip.y * 0.5 * bounds.height;
        Some((dx, dy, (dx * dx + dy * dy).sqrt(), clip.z))
    };

    let (ax, ay, az) = axes;
    let (xdx, xdy, xlen, xdepth) = axis_screen(ax)?;
    let (ydx, ydy, ylen, ydepth) = axis_screen(ay)?;
    let (zdx, zdy, zlen, zdepth) = axis_screen(az)?;
    let corner = Point::new(
        bounds.x + UCS_ICON_MARGIN,
        bounds.y + (bounds.height - UCS_ICON_MARGIN).max(UCS_ICON_MARGIN),
    );
    // Scale so the longest projected axis fills UCS_ICON_LEN; shorter axes
    // stay proportionally shorter (this IS the foreshortening effect).
    let max_len = xlen.max(ylen).max(zlen).max(1e-4);
    let sc = UCS_ICON_LEN / max_len;

    // Snap the tripod to the projected UCS origin when the whole icon, its
    // labels included, fits there (UCSICON ORigin); otherwise keep it in the
    // corner rather than clip it at the edge (#4873).
    let pad = UCS_ICON_TIP * 2.0;
    let inside = |x: f32, y: f32| {
        x >= bounds.x + pad
            && x <= bounds.x + bounds.width - pad
            && y >= bounds.y + pad
            && y <= bounds.y + bounds.height - pad
    };
    let (icon_origin, at_origin) = match origin_screen {
        Some(p)
            if inside(p.x, p.y)
                && [(xdx, xdy), (ydx, ydy), (zdx, zdy)]
                    .iter()
                    .all(|&(dx, dy)| inside(p.x + dx * sc, p.y + dy * sc)) =>
        {
            (p, true)
        }
        _ => (corner, false),
    };

    let mk = |dx: f32, dy: f32, len: f32, depth: f32| IconAxis {
        dx: dx * sc,
        dy: dy * sc,
        sc_len: len * sc,
        depth,
    };
    Some((
        icon_origin,
        at_origin,
        [
            mk(xdx, xdy, xlen, xdepth),
            mk(ydx, ydy, ylen, ydepth),
            mk(zdx, zdy, zlen, zdepth),
        ],
    ))
}

/// Where the icon is anchored for the given rectangle (test seam).
#[cfg(test)]
pub(super) fn ucs_icon_anchor(bounds: iced::Rectangle, origin: Option<Point>) -> Option<Point> {
    ucs_icon_geometry(Mat4::IDENTITY, bounds, (Vec3::X, Vec3::Y, Vec3::Z), origin)
        .map(|(o, _, _)| o)
}

/// Screen grip targets for the UCS icon, or `None` when it is pinned to the
/// corner (origin off-screen) and therefore not draggable.
pub fn ucs_icon_hit(
    vp: Mat4,
    bounds: iced::Rectangle,
    axes: (Vec3, Vec3, Vec3),
    origin_screen: Option<Point>,
) -> Option<UcsIconHit> {
    // Grips are available wherever the icon is drawn — including parked in the
    // corner (origin off-screen), where dragging the origin grip relocates it.
    let (o, _at_origin, g) = ucs_icon_geometry(vp, bounds, axes, origin_screen)?;
    Some(UcsIconHit {
        origin: o,
        tips: [
            Point::new(o.x + g[0].dx, o.y + g[0].dy),
            Point::new(o.x + g[1].dx, o.y + g[1].dy),
            Point::new(o.x + g[2].dx, o.y + g[2].dy),
        ],
    })
}

/// One axis of the icon as it is drawn: its arm, its colour and its letter.
struct AxisInfo {
    dx: f32,
    dy: f32,
    sc_len: f32,
    depth: f32,
    r: f32,
    g: f32,
    b: f32,
    label: &'static str,
}

/// The shaft, the arrowhead and the letter of `ax`.
fn draw_icon_axis(frame: &mut canvas::Frame, icon_origin: Point, ax: &AxisInfo, highlight: bool) {
    // On highlight, lerp the axis colour toward white and thicken the shaft
    // so the whole tripod reads as "live".
    let mix = if highlight { 0.45 } else { 0.0 };
    let col = Color {
        r: ax.r + (1.0 - ax.r) * mix,
        g: ax.g + (1.0 - ax.g) * mix,
        b: ax.b + (1.0 - ax.b) * mix,
        a: 1.0,
    };
    let tip = Point::new(icon_origin.x + ax.dx, icon_origin.y + ax.dy);

    // Shaft
    if ax.sc_len > 1.0 {
        let path = canvas::Path::new(|p| {
            p.move_to(icon_origin);
            p.line_to(tip);
        });
        frame.stroke(
            &path,
            canvas::Stroke {
                width: if highlight { 3.0 } else { 2.0 },
                style: canvas::Style::Solid(col),
                line_cap: canvas::LineCap::Butt,
                ..Default::default()
            },
        );
    }

    // Filled arrowhead at tip.
    if ax.sc_len > 3.0 {
        let (nx, ny) = if ax.sc_len > 1e-3 {
            (ax.dx / ax.sc_len, ax.dy / ax.sc_len)
        } else {
            (1.0, 0.0)
        };
        let px = -ny;
        let py = nx;
        let tl = Point::new(
            tip.x - nx * UCS_ICON_TIP + px * (UCS_ICON_TIP * 0.45),
            tip.y - ny * UCS_ICON_TIP + py * (UCS_ICON_TIP * 0.45),
        );
        let tr = Point::new(
            tip.x - nx * UCS_ICON_TIP - px * (UCS_ICON_TIP * 0.45),
            tip.y - ny * UCS_ICON_TIP - py * (UCS_ICON_TIP * 0.45),
        );
        let arrow = canvas::Path::new(|p| {
            p.move_to(tip);
            p.line_to(tl);
            p.line_to(tr);
            p.close();
        });
        frame.fill(&arrow, col);
    }

    // Axis label (X / Y / Z) beyond the tip.
    if ax.sc_len > 4.0 {
        let (nx, ny) = if ax.sc_len > 1e-3 {
            (ax.dx / ax.sc_len, ax.dy / ax.sc_len)
        } else {
            (1.0, 0.0)
        };
        frame.fill_text(canvas::Text {
            content: ax.label.to_string(),
            // Offset beyond tip along the axis direction; subtract ~half glyph
            // size to visually center the single character on the axis line.
            position: snap_point(Point::new(
                tip.x + nx * 8.0 - 3.5,
                tip.y + ny * 8.0 - 5.0,
            )),
            color: col,
            size: iced::Pixels(10.0),
            shaping: DYN_SHAPING,
            ..Default::default()
        });
    }
        
}

/// The squares at the origin and the tips of a selected icon.
fn draw_icon_grips(frame: &mut canvas::Frame, icon_origin: Point, geom: &[IconAxis; 3]) {
    let x_tip = Point::new(icon_origin.x + geom[0].dx, icon_origin.y + geom[0].dy);
    let y_tip = Point::new(icon_origin.x + geom[1].dx, icon_origin.y + geom[1].dy);
    let z_tip = Point::new(icon_origin.x + geom[2].dx, icon_origin.y + geom[2].dy);
    let z_clear = geom[2].dx.hypot(geom[2].dy) > UCS_GRIP_BOX * 2.0;
    let fill = Color {
        r: 0.20,
        g: 0.85,
        b: 0.95,
        a: 1.0,
    };
    let border = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 0.9,
    };
    let grips = [Some(icon_origin), Some(x_tip), Some(y_tip), z_clear.then_some(z_tip)];
    for c in grips.into_iter().flatten() {
        let h = UCS_GRIP_BOX / 2.0;
        let sq = canvas::Path::rectangle(
            Point::new(c.x - h, c.y - h),
            iced::Size::new(UCS_GRIP_BOX, UCS_GRIP_BOX),
        );
        frame.fill(&sq, fill);
        frame.stroke(
            &sq,
            canvas::Stroke {
                width: 1.0,
                style: canvas::Style::Solid(border),
                ..Default::default()
            },
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_ucs_icon(
    frame: &mut canvas::Frame,
    vp: Mat4,
    bounds: iced::Rectangle,
    axes: (Vec3, Vec3, Vec3),
    origin_screen: Option<Point>,
    hover: bool,
    selected: bool,
    crosshair_bg: [f32; 4],
) {
    let Some((icon_origin, at_origin, geom)) = ucs_icon_geometry(vp, bounds, axes, origin_screen)
    else {
        return;
    };

    // The icon is interactive wherever it is drawn (including parked in the
    // corner), so hover/selection highlight applies there too.
    let highlight = hover || selected;
    let is_light_bg =
        0.299 * crosshair_bg[0] + 0.587 * crosshair_bg[1] + 0.114 * crosshair_bg[2] > 0.5;
    let y_green = if is_light_bg { 0.60 } else { 0.85 };

    let mut axes = [
        AxisInfo {
            dx: geom[0].dx,
            dy: geom[0].dy,
            sc_len: geom[0].sc_len,
            depth: geom[0].depth,
            r: 0.90,
            g: 0.22,
            b: 0.22,
            label: "X",
        },
        AxisInfo {
            dx: geom[1].dx,
            dy: geom[1].dy,
            sc_len: geom[1].sc_len,
            depth: geom[1].depth,
            r: 0.22,
            g: y_green,
            b: 0.22,
            label: "Y",
        },
        AxisInfo {
            dx: geom[2].dx,
            dy: geom[2].dy,
            sc_len: geom[2].sc_len,
            depth: geom[2].depth,
            r: 0.22,
            g: 0.45,
            b: 0.90,
            label: "Z",
        },
    ];
    // Back-to-front: draw axis farthest from viewer first.
    axes.sort_by(|a, b| b.depth.total_cmp(&a.depth));

    for ax in &axes {
        draw_icon_axis(frame, icon_origin, ax, highlight);
    }

    // Origin dot: filled at the real UCS origin, a ring when the icon is
    // parked in the corner so it does not read as (0,0).
    let circle = canvas::Path::circle(icon_origin, 3.5);
    let dot_lum = 0.299 * crosshair_bg[0] + 0.587 * crosshair_bg[1] + 0.114 * crosshair_bg[2];
    let dot_color = if dot_lum > 0.5 {
        Color {
            r: 0.15,
            g: 0.15,
            b: 0.15,
            a: 0.95,
        }
    } else {
        Color {
            r: 0.9,
            g: 0.9,
            b: 0.9,
            a: 0.95,
        }
    };
    if at_origin {
        frame.fill(&circle, dot_color);
    } else {
        frame.stroke(
            &circle,
            canvas::Stroke {
                width: 1.5,
                style: canvas::Style::Solid(dot_color),
                ..Default::default()
            },
        );
    }

    // Draggable grips when selected: a square at the origin and at the X / Y
    // tips, and at the Z tip once it stands clear of the origin (a plan view
    // shows Z end-on). Warm grip colour with a light border, like an entity grip.
    if selected {
        draw_icon_grips(frame, icon_origin, &geom);
    }
}
