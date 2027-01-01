//! The crosshairs: their options, marks and the glyphs beside them.

use super::*;

/// Which MATCHPROP glyph rides beside the pickbox. The two prompts must read
/// apart at a glance: an eyedropper while the source is being picked, a filled
/// paintbrush once it is taken and destinations are painted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchCursorGlyph {
    /// MATCHPROP is not running.
    None,
    /// "Select source object": eyedropper, hollow pickbox.
    SourcePick,
    /// "Select destination object(s)": filled brush, filled pickbox.
    Destination,
}

impl MatchCursorGlyph {
    /// The glyph for the command state: running at all, and still asking for
    /// the source.
    pub fn for_state(matchprop_running: bool, asking_source: bool) -> Self {
        match (matchprop_running, asking_source) {
            (false, _) => Self::None,
            (true, true) => Self::SourcePick,
            (true, false) => Self::Destination,
        }
    }
}

impl CrosshairOptions {
    /// The MATCHPROP glyph these options ask for.
    pub fn match_glyph(&self) -> MatchCursorGlyph {
        MatchCursorGlyph::for_state(self.matchprop_pickbox, self.matchprop_source_pick)
    }
}

/// Accent ink of the MATCHPROP glyphs (the pickbox blue).
const MATCH_ACCENT: Color = Color {
    r: 0.24,
    g: 0.52,
    b: 0.98,
    a: 1.0,
};

/// MATCHPROP destination cursor: a filled paintbrush in the accent colour.
///
/// While the user paints properties onto objects the brush tip sits at the pick
/// point; the body leans up-and-right so it never covers the object picked.
/// Bristles, ferrule and handle are all solid so it reads at cursor size.
pub(super) fn draw_match_brush(frame: &mut canvas::Frame, tip: Point) {
    let inv = std::f32::consts::FRAC_1_SQRT_2;
    // `along` runs up-and-right (handle direction); `across` is perpendicular.
    let along = (inv, -inv);
    let across = (inv, inv);
    let at = |a: f32, w: f32| {
        Point::new(
            tip.x + along.0 * a + across.0 * w,
            tip.y + along.1 * a + across.1 * w,
        )
    };
    let fill_quad = |frame: &mut canvas::Frame, q: [Point; 4], color: Color| {
        let path = canvas::Path::new(|p| {
            p.move_to(q[0]);
            p.line_to(q[1]);
            p.line_to(q[2]);
            p.line_to(q[3]);
            p.close();
        });
        frame.fill(&path, color);
    };
    let bristles = canvas::Path::new(|p| {
        p.move_to(at(0.0, 0.0));
        p.line_to(at(10.0, -4.0));
        p.line_to(at(14.0, -4.0));
        p.line_to(at(14.0, 4.0));
        p.line_to(at(10.0, 4.0));
        p.close();
    });
    frame.fill(&bristles, MATCH_ACCENT);
    // Ferrule: light band so bristles and handle separate.
    fill_quad(
        frame,
        [at(14.0, -4.0), at(18.5, -4.0), at(18.5, 4.0), at(14.0, 4.0)],
        Color::from_rgb(0.85, 0.90, 1.0),
    );
    fill_quad(
        frame,
        [at(18.5, -2.8), at(36.0, -2.3), at(36.0, 2.3), at(18.5, 2.8)],
        MATCH_ACCENT,
    );
}

/// MATCHPROP source cursor: a small eyedropper, tip on the pick point. Outline
/// tube plus a filled bulb in the cursor ink, distinct from the brush.
pub(super) fn draw_match_dropper(frame: &mut canvas::Frame, tip: Point, ink: Color) {
    let inv = std::f32::consts::FRAC_1_SQRT_2;
    let along = (inv, -inv);
    let at = |a: f32| Point::new(tip.x + along.0 * a, tip.y + along.1 * a);
    let stroke = canvas::Stroke {
        width: 1.5,
        style: canvas::Style::Solid(ink),
        line_cap: canvas::LineCap::Round,
        ..Default::default()
    };
    let tube = canvas::Path::line(at(0.0), at(14.0));
    frame.stroke(&tube, stroke);
    let bulb = canvas::Path::circle(at(18.0), 4.0);
    frame.fill(&bulb, ink);
}

/// Convert CURSORSIZE to a screen-space arm length while keeping the original
/// 60 px cursor at the default value and the full-viewport result at 100.
pub fn crosshair_arm_px(bounds: iced::Rectangle, value: i32) -> f32 {
    let value = value.clamp(1, 100);
    if value <= DEFAULT_CURSOR_SIZE {
        return CROSSHAIR_ARM * value as f32 / DEFAULT_CURSOR_SIZE as f32;
    }

    let full = bounds.width.hypot(bounds.height).max(CROSSHAIR_ARM);
    let scale = (value - DEFAULT_CURSOR_SIZE) as f32 / (100 - DEFAULT_CURSOR_SIZE) as f32;
    CROSSHAIR_ARM + (full - CROSSHAIR_ARM) * scale
}

/// PICKBOX is the pick box's half-size in screen pixels: an object is picked
/// within that distance of the pointer, and the square shows that reach
/// (measured: 2, 5 and 10 pick up to 2.5, 6.25 and 12.5 device pixels at a
/// 125 % display scale, i.e. PICKBOX interface pixels).
pub fn pick_box_half_px(value: i32) -> f32 {
    value.clamp(0, 50) as f32
}

/// The click/hover aperture of PICKBOX. A zero setting hides the box but
/// retains the one-pixel minimum needed for direct hits.
pub fn pick_box_aperture_px(value: i32) -> f32 {
    pick_box_half_px(value).max(1.0)
}

/// The screen angles (degrees, counter-clockwise from the right) of the UCS
/// X and Y axes, so the crosshair arms follow the UCS, and whether the view
/// looks down the UCS Z axis (a plan view, where SNAPANG still turns them).
/// `None` when the UCS is square to the screen in plan, or when X or Y is
/// seen end-on: the crosshair then keeps its plan angles.
pub fn ucs_crosshair_angles(
    vp: Mat4,
    bounds: iced::Rectangle,
    axes: (Vec3, Vec3, Vec3),
) -> Option<([f64; 2], bool)> {
    let screen = |axis: Vec3| {
        let clip = vp * axis.extend(0.0);
        let d = (clip.x * 0.5 * bounds.width, clip.y * 0.5 * bounds.height);
        (d.0.is_finite() && d.1.is_finite()).then_some(d)
    };
    let (x, y, z) = (screen(axes.0)?, screen(axes.1)?, screen(axes.2)?);
    let len = |d: (f32, f32)| d.0.hypot(d.1);
    let longest = len(x).max(len(y)).max(len(z));
    if longest <= 0.0 || len(x).min(len(y)) < 0.05 * longest {
        return None;
    }
    let angle = |d: (f32, f32)| (d.1 as f64).atan2(d.0 as f64).to_degrees();
    let angles = [angle(x), angle(y)];
    let plan = len(z) < 1e-3 * longest;
    // A UCS turned in the plan view (UCS Object on a sloping line) turns
    // the crosshair with it; one square to the screen keeps the plan arms.
    let square = |a: f64, b: f64| (a - b + 180.0).rem_euclid(360.0) - 180.0;
    if plan && square(angles[0], 0.0).abs() < 1e-3 && square(angles[1], 90.0).abs() < 1e-3 {
        return None;
    }
    Some((angles, plan))
}

/// What a crosshair paints around the pointer, in canvas pixels.
pub(in crate::ui) struct CrosshairMarks {
    /// One entry per axis: the outward and the inward segment.
    pub arms: Vec<[(Point, Point); 2]>,
    pub pickbox: Option<iced::Rectangle>,
    pub dot: Option<Point>,
}

/// Where the crosshairs are drawn: on a hovered grip; else on a grid snap
/// point; else, with the AutoSnap Magnet on, on an object snap point within
/// the aperture; else at the pointer. A grid snap is SNAP mode, not AutoSnap,
/// so it moves the crosshairs with the magnet on or off. A marker farther than
/// the aperture (the hovered object's nearest snap) is only shown, like the
/// rubber band that stays on the pointer for it (#2882).
pub(in crate::ui) fn crosshair_centre(
    hovered_grip: Option<Point>,
    snap: Option<(Point, SnapType)>,
    magnet: bool,
    aperture: f32,
    pointer: Option<Point>,
) -> Option<Point> {
    let near = |point: Point| pointer.is_none_or(|p| p.distance(point) <= aperture);
    let snap_point = snap
        .filter(|&(point, snap_type)| snap_type == SnapType::Grid || (magnet && near(point)))
        .map(|(point, _)| point);
    hovered_grip.or(snap_point).or(pointer)
}

/// The crosshair's size and turn.
#[derive(Clone, Copy)]
pub(in crate::ui) struct CrosshairShape {
    /// Half the side of the pickbox, in pixels.
    pub(in crate::ui) sq: f32,
    /// How far an arm reaches from the pointer, in pixels.
    pub(in crate::ui) arm: f32,
    /// The directions of the arms, in degrees.
    pub(in crate::ui) base_angles: [f64; 2],
    /// The turn added to them (SNAPANG).
    pub(in crate::ui) snap_deg: f32,
}

/// The crosshair's marks, all anchored on the pointer it belongs to.
///
/// The pickbox is centred on the pointer because that centre is the click
/// point; the arms begin on the box edge (or its corner when the cursor is
/// turned) so they never enter the box the hit test uses.
pub(in crate::ui) fn crosshair_marks(
    cp: Point,
    shape: CrosshairShape,
    point_mode: bool,
    pick_pending: bool,
    hide_arms: bool,
) -> CrosshairMarks {
    let CrosshairShape {
        sq,
        arm,
        base_angles,
        snap_deg,
    } = shape;
    let mut arms = Vec::new();
    if !pick_pending && !hide_arms {
        for angle in base_angles {
            let rad = (angle + snap_deg as f64).to_radians();
            let dir = Point::new(rad.cos() as f32, -rad.sin() as f32);
            let gap = if point_mode {
                9.0
            } else if sq > 0.0 {
                sq / dir.x.abs().max(dir.y.abs()).max(1e-6)
            } else {
                0.0
            };
            arms.push([
                (
                    Point::new(cp.x + dir.x * gap, cp.y + dir.y * gap),
                    Point::new(cp.x + dir.x * arm, cp.y + dir.y * arm),
                ),
                (
                    Point::new(cp.x - dir.x * gap, cp.y - dir.y * gap),
                    Point::new(cp.x - dir.x * arm, cp.y - dir.y * arm),
                ),
            ]);
        }
    }
    let (pickbox, dot) = if point_mode {
        (None, Some(cp))
    } else {
        // A pending pick keeps the square visible even when the operator's
        // PICKBOX setting would hide it.
        let half = if pick_pending { sq.max(8.0) } else { sq };
        let rect = (half > 0.0).then_some(iced::Rectangle {
            x: cp.x - half,
            y: cp.y - half,
            width: half * 2.0,
            height: half * 2.0,
        });
        (rect, None)
    };
    CrosshairMarks { arms, pickbox, dot }
}

/// Which interactive navigation tool is armed. Each one owns the whole
/// viewport and hides the CAD crosshair, but they do not share a cursor: the
/// hand reads as "drag the sheet", which is wrong for a zoom or an orbit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NavCursor {
    #[default]
    None,
    Pan,
    Orbit,
    Zoom,
}

#[derive(Clone)]
pub struct CrosshairOptions {
    /// Canvas-local mask while editing through a floating layout viewport.
    pub viewport: Option<crate::scene::ViewportScreenRegion>,
    pub size_percent: i32,
    pub pick_box: i32,
    pub cursor_type: CursorType,
    pub color: Option<[u8; 3]>,
    pub isometric: bool,
    pub iso_plane: IsoPlane,
    pub snap_angle_deg: f32,
    /// The UCS X and Y axes' screen angles and whether the view is a plan of
    /// the UCS (`ucs_crosshair_angles`); `None` for the plain plan arms.
    pub ucs_angles: Option<([f64; 2], bool)>,
    pub point_mode: bool,
    /// A client pick (`user_select` / `getpoint`) is waiting for the person:
    /// the crosshair arms disappear and a blue pickbox remains — the
    /// screen-level "the client wants YOU to pick" signal.
    pub pick_pending: bool,
    /// MATCHPROP is asking for its source object (hollow pickbox).
    pub matchprop_source_pick: bool,
    /// Keep the MATCHPROP pickbox visible while selecting destination objects.
    pub matchprop_pickbox: bool,
    /// Draw only the pickbox: the active command previews a line that the
    /// full-length arms would cover.
    pub hide_arms: bool,
    /// Keep the arms at the default short length even when CURSORSIZE asks
    /// for full-screen ones: an infinite-line preview through the cursor
    /// must stay visible past them, but the cursor itself must not vanish.
    pub short_arms: bool,
    /// Explicit object-snap marker colour; `None` picks one that reads on
    /// the canvas.
    pub snap_color: Option<[u8; 3]>,
    /// Object-snap marker half-size in pixels (SNAPMARKERSIZE, 1–20).
    pub snap_size: f32,
    /// The AutoSnap Magnet: draw the crosshairs on the object snap point.
    pub magnet: bool,
    /// The object snap aperture in pixels (APERTURE): the magnet locks onto
    /// a snap point only this near the pointer.
    pub aperture: f32,
}

/// The crosshair's ink: white by default, or the custom colour. Black and
/// white swap to stay visible on the canvas, as colour 7 does, so a black
/// crosshair chosen on a light canvas turns white on a dark one (#5315).
pub(super) fn crosshair_rgba(custom: Option<[u8; 3]>, bg: [f32; 4]) -> [f32; 4] {
    let [r, g, b] = custom.unwrap_or([255, 255, 255]);
    let rgba = [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 0.90];
    if matches!([r, g, b], [255, 255, 255] | [0, 0, 0]) {
        crate::scene::view::render::adapt_to_bg(rgba, bg)
    } else {
        rgba
    }
}
