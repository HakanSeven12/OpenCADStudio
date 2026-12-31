// CPU-side hatch fill data. The kernel triangulates the boundary and the GPU
// evaluates the pattern inside that mesh.

use std::sync::Arc;

use ocs_geom::geom2d::{
    contains, distance_to, inside_spans, intersect, Curve as KernelCurve, Line as KernelLine,
    Ray as KernelRay, Tolerance, Vec2 as KernelVec2, XLine as KernelXLine,
};

pub const MAX_HATCH_BOUNDARY_VERTS: usize = 1024;

/// How near two crossings along a pattern line must be to count as one.
///
/// The boundary reaching here is already a chord approximation of the drawn
/// curves, so this only has to be finer than that sampling and coarser than
/// the rounding in it.
const CLIP_TOLERANCE_LINEAR: f64 = 1.0e-6;

/// One line family from a PAT-format hatch pattern.
///
/// Format mirrors the standard PAT line format:
///   `angle_deg, x0, y0, dx, dy [, dash1, dash2, ...]`
///
/// The perpendicular spacing between adjacent parallel lines is:
///   `| -dx * sin(angle) + dy * cos(angle) |`
#[derive(Clone, Debug)]
pub struct PatFamily {
    /// Line direction in degrees.
    pub angle_deg: f32,
    /// Origin of the first line in this family.
    pub x0: f32,
    pub y0: f32,
    /// Step vector to the next parallel line.
    pub dx: f32,
    pub dy: f32,
    /// Dash/gap sequence: positive = dash length, negative = gap length.
    /// Empty = solid (no dash pattern).
    pub dashes: Vec<f32>,
}

/// The standard gradient fill shapes. Spherical / Hemispherical run from the
/// boundary centre outward; the others run along `angle_deg`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradientKind {
    Linear,
    Cylinder,
    Spherical,
    Hemispherical,
    Curved,
}

impl GradientKind {
    /// User-facing gradient definitions in their standard persisted order.
    /// Inverted definitions are real named patterns rather than a separate
    /// property, so Properties and the draw command share this single list.
    pub const CHOICES: [(GradientKind, bool); 9] = [
        (GradientKind::Linear, false),
        (GradientKind::Cylinder, false),
        (GradientKind::Cylinder, true),
        (GradientKind::Spherical, false),
        (GradientKind::Hemispherical, false),
        (GradientKind::Curved, false),
        (GradientKind::Spherical, true),
        (GradientKind::Hemispherical, true),
        (GradientKind::Curved, true),
    ];

    /// Radial fills shade from the boundary centre outward.
    pub fn radial(self) -> bool {
        matches!(self, GradientKind::Spherical | GradientKind::Hemispherical)
    }

    pub fn choice_label(self, inverted: bool) -> &'static str {
        match (self, inverted) {
            (GradientKind::Linear, _) => "Linear",
            (GradientKind::Cylinder, false) => "Cylindrical",
            (GradientKind::Cylinder, true) => "Inverted cylindrical",
            (GradientKind::Spherical, false) => "Spherical",
            (GradientKind::Spherical, true) => "Inverted spherical",
            (GradientKind::Hemispherical, false) => "Hemispherical",
            (GradientKind::Hemispherical, true) => "Inverted hemispherical",
            (GradientKind::Curved, false) => "Curved",
            (GradientKind::Curved, true) => "Inverted curved",
        }
    }

    pub fn from_choice_label(label: &str) -> Option<(Self, bool)> {
        Self::CHOICES
            .iter()
            .copied()
            .find(|(kind, inverted)| kind.choice_label(*inverted).eq_ignore_ascii_case(label))
    }

    /// Parse the DXF gradient name (`LINEAR`, `INVCYLINDER`, …) into the kind
    /// plus its inverted flag. Unknown names read as Linear.
    pub fn from_name(name: &str) -> (Self, bool) {
        let n = name.trim().to_ascii_uppercase();
        let invert = n.starts_with("INV");
        let base = n.trim_start_matches("INV");
        let kind = if base.contains("CYL") {
            GradientKind::Cylinder
        } else if base.contains("HEMI") {
            GradientKind::Hemispherical
        } else if base.contains("SPHER") {
            GradientKind::Spherical
        } else if base.contains("CURV") {
            GradientKind::Curved
        } else {
            GradientKind::Linear
        };
        (kind, invert)
    }

    /// The DXF gradient name. Linear has no INV variant in the standard set —
    /// an inverted linear is persisted by swapping the colour stops instead.
    pub fn dxf_name(self, invert: bool) -> &'static str {
        match (self, invert) {
            (GradientKind::Linear, _) => "LINEAR",
            (GradientKind::Cylinder, false) => "CYLINDER",
            (GradientKind::Cylinder, true) => "INVCYLINDER",
            (GradientKind::Spherical, false) => "SPHERICAL",
            (GradientKind::Spherical, true) => "INVSPHERICAL",
            (GradientKind::Hemispherical, false) => "HEMISPHERICAL",
            (GradientKind::Hemispherical, true) => "INVHEMISPHERICAL",
            (GradientKind::Curved, false) => "CURVED",
            (GradientKind::Curved, true) => "INVCURVED",
        }
    }

    /// How much of the second colour a gradient shows at `share` of the way
    /// over its [`GradientContours`]. A linear one runs evenly, and starts up
    /// to a quarter of the way in when it is shifted; the others rise as a
    /// sine. Inverted shapes swap the colours.
    pub fn blend(self, invert: bool, shift: f32, share: f64) -> f64 {
        let share = share.clamp(0.0, 1.0);
        let second = if self == GradientKind::Linear {
            let start = (shift as f64).clamp(0.0, 1.0) / 4.0;
            start + (1.0 - start) * share
        } else {
            (std::f64::consts::FRAC_PI_2 * share).sin()
        };
        if invert {
            1.0 - second
        } else {
            second
        }
    }

    /// Shape selector for the GPU shader (`grad_kind` low bits).
    pub fn shader_kind(self) -> u32 {
        match self {
            GradientKind::Linear => 0,
            GradientKind::Cylinder => 1,
            GradientKind::Spherical => 2,
            GradientKind::Hemispherical => 3,
            GradientKind::Curved => 4,
        }
    }
}

/// Preserve the selected hue while moving its HSL lightness towards the
/// persisted one-colour tint/shade target (0 = black, 1 = white).
pub fn gradient_tint_color(base: [f32; 4], target: f32) -> [f32; 4] {
    let max = base[0].max(base[1]).max(base[2]);
    let min = base[0].min(base[1]).min(base[2]);
    let lightness = (max + min) * 0.5;
    let target = target.clamp(0.0, 1.0);
    let mut result = base;
    if target <= lightness {
        let factor = if lightness > 1.0e-6 {
            target / lightness
        } else {
            0.0
        };
        for channel in &mut result[..3] {
            *channel *= factor;
        }
    } else {
        let factor = if lightness < 1.0 - 1.0e-6 {
            (target - lightness) / (1.0 - lightness)
        } else {
            1.0
        };
        for channel in &mut result[..3] {
            *channel += (1.0 - *channel) * factor;
        }
    }
    result
}

pub fn plot_style_fill_pattern(style: u8) -> Option<HatchPattern> {
    // The step is in the family's own frame: `dx` along the line, `dy` across.
    let family = |angle_deg, dx, dy, dashes: &[f32]| PatFamily {
        angle_deg,
        x0: 0.0,
        y0: 0.0,
        dx,
        dy,
        dashes: dashes.to_vec(),
    };
    let pattern = match style {
        64 => HatchPattern::Solid,
        65 => HatchPattern::Pattern(vec![
            family(0.0, 0.0, 2.0, &[2.0, -2.0]),
            family(90.0, 0.0, 2.0, &[2.0, -2.0]),
        ]),
        66 => HatchPattern::Pattern(vec![
            family(0.0, 0.0, 2.0, &[]),
            family(90.0, 0.0, 2.0, &[]),
        ]),
        67 => HatchPattern::Pattern(vec![
            family(45.0, 0.0, 2.0, &[]),
            family(135.0, 0.0, 2.0, &[]),
        ]),
        68 => HatchPattern::Pattern(vec![family(0.0, 0.0, 2.0, &[])]),
        69 => HatchPattern::Pattern(vec![family(135.0, 0.0, 2.0, &[])]),
        70 => HatchPattern::Pattern(vec![family(45.0, 0.0, 2.0, &[])]),
        71 => HatchPattern::Pattern(vec![family(0.0, 0.0, 2.0, &[0.0, -2.0])]),
        72 => HatchPattern::Pattern(vec![family(90.0, 0.0, 2.0, &[])]),
        _ => return None,
    };
    Some(pattern)
}

/// Hatch fill pattern.
#[derive(Clone, Debug)]
pub enum HatchPattern {
    /// Opaque solid fill.
    Solid,
    /// One or more line families (PAT format).
    Pattern(Vec<PatFamily>),
    /// Two-stop gradient from `color` to `color2`, shaped by `kind`; `invert`
    /// swaps the two stops.
    Gradient {
        angle_deg: f32,
        color2: [f32; 4],
        kind: GradientKind,
        invert: bool,
        /// 0 = centred, 1 = shifted towards the upper-left light source.
        shift: f32,
        /// What to shade across when the boundary is only the part of the fill
        /// that a viewport or a clipped block shows; `None` is the boundary.
        frame: Option<GradientArea>,
    },
}

/// What a gradient is shaded across, whatever part of its fill shows.
#[derive(Clone, Debug)]
pub enum GradientArea {
    /// The frame itself, where the boundary lies.
    Frame(GradientBox),
    /// The outline of the whole fill, from `world_origin` and with its heights, before
    /// a clipped block cut it; non-finite points separate its paths.
    Outline(Arc<Vec<[f64; 3]>>),
}

/// GPU-side separator between disconnected boundary sub-loops. A finite
/// magnitude sentinel instead of NaN: shaders detect it with a plain
/// `abs(x) < 1e29` compare, which every driver evaluates identically,
/// unlike NaN self-comparison (#386, #416). Boundary verts are local
/// (anchor-relative), so real coordinates never approach it.
pub const GPU_BOUNDARY_SEP: f32 = 1.0e30;

#[derive(Clone, Copy, Debug)]
pub struct FillPlane {
    pub origin: [f64; 3],
    pub x_axis: [f64; 3],
    pub y_axis: [f64; 3],
}

/// A hatched region defined by a closed polygon boundary.
#[derive(Clone, Debug)]
pub struct HatchModel {
    /// The hatch entity this model plots for. Hatch models carry the pattern
    /// catalog name (not an entity handle) in `name`, so plot exports resolve
    /// the fill's drawing layer through this handle.
    pub entity: Option<document::Handle>,
    /// Fully resolved display/export layer for this occurrence. This is
    /// placement-specific because one block definition can be inserted on many
    /// layers; `None` retains the entity-handle fallback for direct hatches.
    pub effective_layer: Option<std::sync::Arc<str>>,
    /// Recorded hatch origin in its fill plane, independent of intrinsic PAT line bases.
    pub pattern_origin: Option<[f64; 2]>,
    pub render_instance: Option<super::instance_model::RenderInstance>,
    /// World XY anchor (in the same offset-relative coordinate space as
    /// the rest of the scene — `world_offset` already subtracted, but
    /// kept at f64 precision). Boundary vertices are stored as f32
    /// offsets from this anchor so that:
    ///   1) hit-test / paper_canvas can still read small-magnitude f32
    ///      coords without precision loss from the f64 → f32 cast that
    ///      would otherwise happen at large drawing extents (UTM, etc.).
    ///   2) the GPU pipeline can pre-shift the quad in hatch-local
    ///      space (so the fragment shader's `xz` varying stays small)
    ///      and add `world_origin` back inside the view_proj multiply.
    ///
    /// Reconstruct WCS-relative coords as `(world_origin.x + v.x as f64,
    /// world_origin.y + v.y as f64)`.
    pub world_origin: [f64; 2],
    /// World-XY coordinates of the boundary polygon vertices, stored as
    /// f32 offsets from `world_origin`. NaN-NaN sentinels separate
    /// disconnected paths and must be preserved un-shifted by consumers.
    /// GPU uploads rewrite them to [`GPU_BOUNDARY_SEP`] — some drivers
    /// (Intel Mesa) fold the shader-side `x == x` NaN test to `true`
    /// under fast math, which turned separators into real vertices and
    /// bled fills outside their boundary (#386, #416).
    pub boundary: Arc<Vec<[f32; 2]>>,
    /// Exact absolute-WCS boundary in f64, set only by the draw commands so a
    /// typed boundary vertex is persisted without the f32 quantization the
    /// render-side `boundary` would incur (issue #311). `None` for hatches
    /// rebuilt from a DXF entity — `add_hatch` then reconstructs the persisted
    /// vertices from `boundary` + `world_origin` instead.
    pub boundary_wcs: Option<Arc<Vec<[f64; 2]>>>,
    /// Optional 3-D placement for planar fills.
    pub fill_plane: Option<FillPlane>,
    pub fill_plane_boundary: Option<Arc<Vec<[f32; 2]>>>,
    /// Per-ring DXF role, aligned with the NaN-separated boundary paths.
    pub boundary_exterior: Option<Arc<Vec<bool>>>,
    /// Source entity handles for each boundary ring.
    pub boundary_sources: Option<Arc<Vec<Vec<document::Handle>>>>,
    /// Exact boundary paths retained for persistence and editing.
    pub boundary_paths: Option<Arc<Vec<document::entities::BoundaryPath>>>,
    /// Island handling used by the persisted hatch entity.
    pub style: document::entities::HatchStyleType,
    /// Fill pattern.
    pub pattern: HatchPattern,
    /// Catalog name for this pattern (e.g. "ANSI31", "SOLID", "LINEAR").
    /// Stored so `add_hatch()` can write the correct name to the DXF entity.
    pub name: String,
    /// RGBA color in [0,1].
    pub color: [f32; 4],
    /// Effective indexed color used by plot style tables; 0 means RGB/default.
    pub aci: u8,
    /// Effective display lineweight used by pattern strokes. PDF export converts
    /// this back to a physical thickness unless a plot style overrides it.
    pub line_weight_px: f32,
    /// Pattern rotation offset in radians (from DXF `pattern_angle`).
    /// Applied on top of each family's base angle at render time.
    pub angle_offset: f32,
    /// Pattern scale multiplier (from DXF `pattern_scale`).
    pub scale: f32,
    /// Normalized draw-order depth in (0,1); higher draws on top. Fed to the
    /// hatch pipeline as a small clip-z bias so this fill orders correctly
    /// against other entity types. 0.0 for transient/preview hatches.
    pub draw_depth: f32,
}

/// A fill's own plane, the outline in it and the point of the plane the drawn
/// frame runs from (the outline's box centre, so the frame's numbers stay
/// small).
type PlaneFrame<'a> = (FillPlane, &'a [[f32; 2]], [f64; 2]);

impl HatchModel {
    /// Height of the fill over a boundary vertex (`world_origin`-relative
    /// XY). The boundary is the fill plane seen from above, so each vertex
    /// lies at the plane's height over its point. A plane standing on edge
    /// has no single height there and keeps its origin's; a hatch without a
    /// plane lies on Z = 0.
    pub fn plane_height(&self) -> impl Fn([f32; 2]) -> f32 + Copy {
        let [base, per_x, per_y] = self.plane_height_terms();
        move |[x, y]: [f32; 2]| (base + per_x * x as f64 + per_y * y as f64) as f32
    }

    /// Whether the fill lies on Z = 0 everywhere, where the screen cull
    /// measures its XY box.
    pub fn lies_on_ground(&self) -> bool {
        self.lies_level() && self.plane_height_terms() == [0.0; 3]
    }

    /// A fill that does not lie level is drawn in its own plane, where its
    /// pattern is laid out too: seen from above, a FRONT or RIGHT hatch is a
    /// line with no area (#4896).
    fn plane_frame(&self) -> Option<PlaneFrame<'_>> {
        if self.lies_level() {
            return None;
        }
        let plane = self.fill_plane?;
        let outline = self.fill_plane_boundary.as_deref()?;
        Some((plane, outline, plane_anchor(outline)?))
    }

    /// The boundary in the frame the fill is drawn and patterned in: world XY
    /// from `world_origin` for a level fill, its own plane from the anchor
    /// for any other.
    fn drawn_outline(&self) -> std::borrow::Cow<'_, [[f32; 2]]> {
        match self.plane_frame() {
            None => std::borrow::Cow::Borrowed(self.boundary.as_slice()),
            Some((_, outline, anchor)) => outline
                .iter()
                .map(|&[x, y]| {
                    if x.is_finite() && y.is_finite() {
                        [(x as f64 - anchor[0]) as f32, (y as f64 - anchor[1]) as f32]
                    } else {
                        [f32::NAN, f32::NAN]
                    }
                })
                .collect(),
        }
    }

    /// The point the pattern's families are laid out from: `world_origin`
    /// for a level fill, the plane anchor for any other.
    pub fn pattern_anchor(&self) -> [f64; 2] {
        self.plane_frame().map_or(self.world_origin, |(_, _, anchor)| anchor)
    }

    /// Gives the fill the outline a cut leaves of it: `above`, from `world_origin`, and
    /// `in_plane`, in its own plane. Its pattern stays where it was, though the one of a
    /// fill that does not lie level is laid out from the middle of the outline.
    pub fn set_cut_outline(&mut self, above: Vec<[f32; 2]>, in_plane: Vec<[f32; 2]>) {
        let from = self.pattern_anchor();
        self.boundary = Arc::new(above);
        self.fill_plane_boundary = Some(Arc::new(in_plane));
        let to = self.pattern_anchor();
        let moved = glam::DVec2::from(from) - glam::DVec2::from(to);
        let HatchPattern::Pattern(families) = &mut self.pattern else {
            return;
        };
        if moved == glam::DVec2::ZERO || self.scale == 0.0 {
            return;
        }
        // The families are turned and scaled around that point.
        let back = glam::DVec2::from_angle(-f64::from(self.angle_offset));
        let shift = back.rotate(moved) / f64::from(self.scale);
        for family in families {
            family.x0 = (f64::from(family.x0) + shift.x) as f32;
            family.y0 = (f64::from(family.y0) + shift.y) as f32;
        }
        // A plan lays the same pattern out from `world_origin`: that goes along.
        self.world_origin = (glam::DVec2::from(self.world_origin) - moved).to_array();
        let along = |[x, y]: &[f32; 2]| {
            [(f64::from(*x) + moved.x) as f32, (f64::from(*y) + moved.y) as f32]
        };
        self.boundary = Arc::new(self.boundary.iter().map(along).collect());
    }

    /// Where a point of the drawn frame ([`Self::drawn_mesh`]) lies: its
    /// world XY from `world_origin` and its height.
    pub fn drawn_placement(&self) -> impl Fn([f32; 2]) -> ([f32; 2], f32) + Copy {
        let frame = self.plane_frame().map(|(plane, _, anchor)| (plane, anchor));
        let height = self.plane_height();
        let origin = self.world_origin;
        move |point: [f32; 2]| {
            let Some((plane, anchor)) = frame else {
                return (point, height(point));
            };
            let (u, v) = (anchor[0] + point[0] as f64, anchor[1] + point[1] as f64);
            let at = |i: usize| plane.origin[i] + u * plane.x_axis[i] + v * plane.y_axis[i];
            ([(at(0) - origin[0]) as f32, (at(1) - origin[1]) as f32], at(2) as f32)
        }
    }

    /// The boundary in world coordinates, `world_origin`-relative, with each
    /// point's height; non-finite points separate the paths.
    pub fn world_outline(&self) -> Vec<[f64; 3]> {
        let place = self.drawn_placement();
        self.drawn_outline()
            .iter()
            .map(|&point| {
                if !(point[0].is_finite() && point[1].is_finite()) {
                    return [f64::NAN; 3];
                }
                let ([x, y], z) = place(point);
                [x as f64, y as f64, z as f64]
            })
            .collect()
    }

    /// The strokes of [`Self::pattern_segments_for_plot`] where the screen shows
    /// them in the drawing: a level fill at its height, any other in its plane.
    pub fn pattern_strokes_in_space(&self) -> Vec<[[f64; 3]; 2]> {
        let Some((plane, _, anchor)) = self.plane_frame() else {
            let [base, per_x, per_y] = self.plane_height_terms();
            let [ox, oy] = self.world_origin;
            let place = |[x, y]: [f64; 2]| [x, y, base + per_x * (x - ox) + per_y * (y - oy)];
            let strokes = self.pattern_segments_for_plot().into_iter();
            return strokes.map(|ends| ends.map(place)).collect();
        };
        let flat = HatchModel {
            boundary: Arc::new(self.drawn_outline().into_owned()),
            world_origin: anchor,
            fill_plane: None,
            fill_plane_boundary: None,
            ..self.clone()
        };
        let plane = ocs_geom::space::Plane::from_axes(plane.origin, plane.x_axis, plane.y_axis);
        let strokes = flat.pattern_segments_for_plot().into_iter();
        strokes.map(|ends| ends.map(|at| plane.point_at(at))).collect()
    }

    /// `[height at the anchor, slope along X, slope along Y]` of the plane.
    fn plane_height_terms(&self) -> [f64; 3] {
        let Some(plane) = self.fill_plane else {
            return [0.0; 3];
        };
        let normal = glam::DVec3::from_array(plane.x_axis)
            .cross(glam::DVec3::from_array(plane.y_axis))
            .normalize_or_zero();
        if normal.z.abs() < 1e-9 {
            return [plane.origin[2], 0.0, 0.0];
        }
        let (per_x, per_y) = (-normal.x / normal.z, -normal.y / normal.z);
        let base = plane.origin[2]
            + per_x * (self.world_origin[0] - plane.origin[0])
            + per_y * (self.world_origin[1] - plane.origin[1]);
        [base, per_x, per_y]
    }

    /// Apply an entity's resolved opacity to every colour stop. Gradient stop
    /// colours come from the HATCH payload, but transparency remains a common
    /// entity property and must affect both ends equally.
    pub fn set_alpha(&mut self, alpha: f32) {
        self.color[3] = alpha;
        if let HatchPattern::Gradient { color2, .. } = &mut self.pattern {
            color2[3] = alpha;
        }
    }
}

/// The frame a gradient fill is shaded in: the boundary's extent along the
/// gradient's angle (`u`) and across it (`w`, to the left of `u`), about the
/// middle of that extent, in the boundary's local coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientBox {
    pub center: [f64; 2],
    pub cos: f64,
    pub sin: f64,
    /// Half the extent along `u` and along `w`.
    pub half_u: f64,
    pub half_w: f64,
    /// Half the diagonal of the boundary's axis-aligned extent.
    pub half_diagonal: f64,
}

impl GradientBox {
    /// The local point at (`u`, `w`).
    pub fn local(&self, u: f64, w: f64) -> [f64; 2] {
        [
            self.center[0] + u * self.cos - w * self.sin,
            self.center[1] + u * self.sin + w * self.cos,
        ]
    }

    /// The frame's `u` and `w` of a local point: [`Self::local`] the other way.
    pub fn along(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let (dx, dy) = (x - self.center[0], y - self.center[1]);
        [dx * self.cos + dy * self.sin, dy * self.cos - dx * self.sin]
    }

    /// Where between its two colours a gradient of `kind` is at (`u`, `w`):
    /// 0 is the first colour, 1 the second.
    pub fn mix(&self, kind: GradientKind, invert: bool, shift: f32, u: f64, w: f64) -> f64 {
        kind.blend(invert, shift, self.contours(kind, shift).share(u, w))
    }

    /// The lines a gradient of `kind` keeps one colour along.
    ///
    /// The shapes are those BricsCAD V26 plots, measured on its PDF output
    /// over boxes of 50×30, 30×50, 40×40 and 80×20 at 0°, 30°, 90° and 180°
    /// (the colour mixes match within 1–2 %, a shifted curved one within
    /// about 5 %). With `A`/`B` the half extents along/across the angle and
    /// `M` the larger: linear runs from −A to A; cylinder rises as a sine to
    /// the middle and falls back; spherical falls off as a cosine from the
    /// middle to a circle of radius M; hemispherical is the top of a sphere
    /// of twice the half diagonal whose centre lies a half diagonal below
    /// the middle; curved runs across the angle with parabolic contours.
    /// `shift` (0 centred … 1 shifted) moves the light towards the upper
    /// left of the angle's frame.
    pub fn contours(&self, kind: GradientKind, shift: f32) -> GradientContours {
        let (a, b, d) = (self.half_u, self.half_w, self.half_diagonal);
        let m = a.max(b);
        let shift = (shift as f64).clamp(0.0, 1.0);
        match kind {
            GradientKind::Linear => GradientContours::Lines { start: -a, peak: a, end: a },
            GradientKind::Cylinder => {
                GradientContours::Lines { start: -a, peak: -shift * a / 2.0, end: a }
            }
            GradientKind::Spherical => {
                let offset = shift * m / 2.0;
                GradientContours::Circles { center: [-offset, offset], radius: m }
            }
            GradientKind::Hemispherical => GradientContours::Circles {
                center: [-0.745 * shift * d, -1.034 * d + 0.307 * shift * d],
                radius: 2.018 * d,
            },
            GradientKind::Curved => {
                let q = (a / m) * (a / m);
                let reach = b * (2.0 + 0.198 * q);
                GradientContours::Parabolas {
                    axis: -0.631 * shift * a,
                    start: b * (1.0 + 0.133 * q) + 0.124 * shift * b,
                    reach,
                    bend: 0.0708 * reach / (m * m),
                }
            }
        }
    }
}

/// The lines a gradient keeps one colour along, in the `u` and `w` of its
/// frame. Each stands for the share of the way to its last line, from 0 to 1;
/// [`GradientKind::blend`] says what colour that is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GradientContours {
    /// Straight lines across the angle: from `start` along `u` to `peak`, and
    /// from `end` back to it.
    Lines { start: f64, peak: f64, end: f64 },
    /// Circles about `center`, from `radius` down to the centre.
    Circles { center: [f64; 2], radius: f64 },
    /// Parabolas open downwards, `w = start - share * reach - bend * (u - axis)²`.
    Parabolas { axis: f64, start: f64, reach: f64, bend: f64 },
}

impl GradientContours {
    /// The share of the way at (`u`, `w`), kept between 0 and 1.
    pub fn share(&self, u: f64, w: f64) -> f64 {
        let share = match *self {
            Self::Lines { start, peak, .. } if u < peak => (u - start) / (peak - start),
            Self::Lines { peak, end, .. } if end > peak => (end - u) / (end - peak),
            Self::Lines { .. } => 1.0,
            Self::Circles { center, radius } => 1.0 - (u - center[0]).hypot(w - center[1]) / radius,
            Self::Parabolas { axis, start, reach, bend } => {
                (start - w - bend * (u - axis) * (u - axis)) / reach
            }
        };
        share.clamp(0.0, 1.0)
    }

    /// How far the colour runs at most.
    pub fn length(&self) -> f64 {
        match *self {
            Self::Lines { start, peak, end } => (peak - start).max(end - peak),
            Self::Circles { radius, .. } => radius,
            Self::Parabolas { reach, .. } => reach,
        }
    }

    /// The part of the frame past the contour at `share`, where the colour is
    /// further on: a convex polygon, counter-clockwise, cut off `extent` from
    /// the middle of the frame. Each lies within those of the smaller shares.
    pub fn past(&self, share: f64, extent: f64) -> Vec<[f64; 2]> {
        const ROUND: usize = 64;
        const BENT: usize = 12;
        match *self {
            Self::Lines { start, peak, end } => {
                let from = start + (peak - start) * share;
                let to = if end > peak { end + (peak - end) * share } else { extent };
                vec![[from, -extent], [to, -extent], [to, extent], [from, extent]]
            }
            Self::Circles { center, radius } => (0..ROUND)
                .map(|step| {
                    let (sin, cos) = (std::f64::consts::TAU * step as f64 / ROUND as f64).sin_cos();
                    let r = radius * (1.0 - share);
                    [center[0] + r * cos, center[1] + r * sin]
                })
                .collect(),
            Self::Parabolas { axis, start, reach, bend } => {
                let top = (0..=BENT).map(|step| {
                    let u = extent - 2.0 * extent * step as f64 / BENT as f64;
                    [u, start - share * reach - bend * (u - axis) * (u - axis)]
                });
                let low = top.clone().fold(-extent, |low, [_, w]| low.min(w));
                [[-extent, low], [extent, low]].into_iter().chain(top).collect()
            }
        }
    }
}

impl HatchModel {
    pub fn gradient_frame(
        &self,
        angle_deg: f32,
        shift: f32,
    ) -> Option<ocs_geom::geom2d::GradientFrame> {
        let boundary: Vec<[f64; 2]> = match self.gradient_outline() {
            Some(whole) => self.in_drawn_frame(whole),
            None => {
                let outline = self.drawn_outline();
                outline.iter().map(|point| point.map(f64::from)).collect()
            }
        };
        ocs_geom::geom2d::gradient_frame(
            &boundary,
            (angle_deg as f64).to_radians(),
            shift as f64,
            Tolerance::default(),
        )
    }

    /// The frame a gradient at `angle_deg` is shaded in; `None` for a
    /// boundary without area along or across the angle.
    pub fn gradient_box(&self, angle_deg: f32) -> Option<GradientBox> {
        if let HatchPattern::Gradient { frame: Some(GradientArea::Frame(frame)), .. } = &self.pattern {
            return Some(*frame);
        }
        let (sin, cos) = (angle_deg as f64).to_radians().sin_cos();
        let mut u = [f64::INFINITY, f64::NEG_INFINITY];
        let mut w = u;
        let mut x = u;
        let mut y = u;
        let whole = self.gradient_outline().map(|whole| whole.as_slice()).unwrap_or_default();
        let whole = whole.iter().map(|at| [at[0], at[1]]);
        let own = (whole.len() == 0).then(|| self.boundary.iter().map(|point| point.map(f64::from)));
        for [px, py] in whole.chain(own.into_iter().flatten()) {
            if !(px.is_finite() && py.is_finite()) {
                continue;
            }
            let (pu, pw) = (px * cos + py * sin, -px * sin + py * cos);
            for (range, value) in [(&mut u, pu), (&mut w, pw), (&mut x, px), (&mut y, py)] {
                range[0] = range[0].min(value);
                range[1] = range[1].max(value);
            }
        }
        let (half_u, half_w) = ((u[1] - u[0]) / 2.0, (w[1] - w[0]) / 2.0);
        if !(half_u > 1.0e-9 && half_w > 1.0e-9 && half_u.is_finite() && half_w.is_finite()) {
            return None;
        }
        let (mid_u, mid_w) = ((u[0] + u[1]) / 2.0, (w[0] + w[1]) / 2.0);
        Some(GradientBox {
            center: [mid_u * cos - mid_w * sin, mid_u * sin + mid_w * cos],
            cos,
            sin,
            half_u,
            half_w,
            half_diagonal: ((x[1] - x[0]) / 2.0).hypot((y[1] - y[0]) / 2.0),
        })
    }

    /// Turns a gradient to `angle_deg` (`None` keeps its angle) and keeps the
    /// frame it then has over the present boundary, so the boundary can be
    /// cut without moving the colours.
    pub fn keep_gradient_box(&mut self, angle_deg: Option<f32>) {
        let HatchPattern::Gradient { angle_deg: own, .. } = self.pattern else {
            return;
        };
        let turned = angle_deg.unwrap_or(own);
        let kept = self.gradient_box(turned);
        if let HatchPattern::Gradient { angle_deg, frame, .. } = &mut self.pattern {
            *angle_deg = turned;
            *frame = kept.map(GradientArea::Frame);
        }
    }

    /// Keeps the whole outline a gradient runs across, for a clipped block to cut the
    /// boundary without moving the colours.
    pub fn keep_gradient_outline(&mut self) {
        if !matches!(self.pattern, HatchPattern::Gradient { frame: None, .. }) {
            return;
        }
        let outline = Arc::new(self.world_outline());
        if let HatchPattern::Gradient { frame, .. } = &mut self.pattern {
            *frame = Some(GradientArea::Outline(outline));
        }
    }

    fn gradient_outline(&self) -> Option<&Arc<Vec<[f64; 3]>>> {
        match &self.pattern {
            HatchPattern::Gradient { frame: Some(GradientArea::Outline(whole)), .. } => Some(whole),
            _ => None,
        }
    }

    /// Takes out the outline [`Self::keep_gradient_outline`] kept, as points of the
    /// drawing.
    pub fn take_gradient_outline(&mut self) -> Option<Vec<[f64; 3]>> {
        let [x, y] = self.world_origin;
        let whole = self.gradient_outline()?.iter().map(|at| [at[0] + x, at[1] + y, at[2]]);
        let whole = whole.collect();
        if let HatchPattern::Gradient { frame, .. } = &mut self.pattern {
            *frame = None;
        }
        Some(whole)
    }

    /// Points given from `world_origin` in the frame the fill is drawn in
    /// ([`Self::drawn_outline`]).
    fn in_drawn_frame(&self, points: &[[f64; 3]]) -> Vec<[f64; 2]> {
        let Some((plane, _, anchor)) = self.plane_frame() else {
            return points.iter().map(|at| [at[0], at[1]]).collect();
        };
        let plane = ocs_geom::space::Plane::from_axes(plane.origin, plane.x_axis, plane.y_axis);
        let [x, y] = self.world_origin;
        let in_plane = |at: &[f64; 3]| {
            let [u, v] = plane.project([at[0] + x, at[1] + y, at[2]])?;
            Some([u - anchor[0], v - anchor[1]])
        };
        points.iter().filter_map(in_plane).collect()
    }

    /// Indexed local-space fill mesh with even-odd loop containment.
    pub fn fill_mesh(&self) -> (Vec<[f32; 2]>, Vec<u32>) {
        outline_mesh(&self.boundary)
    }

    /// [`Self::fill_mesh`] in the frame the fill is drawn in; place its
    /// points with [`Self::drawn_placement`].
    pub fn drawn_mesh(&self) -> (Vec<[f32; 2]>, Vec<u32>) {
        outline_mesh(&self.drawn_outline())
    }
}

/// The centre of an outline's box: the point of a fill plane a fill that
/// does not lie level is drawn and patterned from.
pub fn plane_anchor(outline: &[[f32; 2]]) -> Option<[f64; 2]> {
    let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for &[x, y] in outline.iter().filter(|p| p[0].is_finite() && p[1].is_finite()) {
        for (axis, value) in [(0, x as f64), (1, y as f64)] {
            min[axis] = min[axis].min(value);
            max[axis] = max[axis].max(value);
        }
    }
    min[0].is_finite().then(|| [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5])
}

fn outline_mesh(outline: &[[f32; 2]]) -> (Vec<[f32; 2]>, Vec<u32>) {
        // Some DWGs contain closed paths that run from A to B and back to A.
        // They have no area, but passing them to the polygon triangulator can
        // make it reject the other, valid rings as well. Discard only paths
        // with fewer than three distinct points; keep the source boundary
        // intact for picking, editing, and serialization.
        let has_three_points = |ring: &[[f64; 2]]| {
            let Some(first) = ring.first() else {
                return false;
            };
            let Some(second) = ring.iter().find(|point| *point != first) else {
                return false;
            };
            ring.iter().any(|point| point != first && point != second)
        };
        let mut rings = Vec::new();
        let mut ring = Vec::new();
        for &[x, y] in outline.iter() {
            if x.is_finite() && y.is_finite() {
                ring.push([x as f64, y as f64]);
            } else if has_three_points(&ring) {
                rings.push(std::mem::take(&mut ring));
            } else {
                ring.clear();
            }
        }
        if has_three_points(&ring) {
            rings.push(ring);
        }

        let (points, triangles) = ocs_geom::geom2d::triangulate_rings(&rings);
        let vertices = points
            .into_iter()
            .map(|[x, y]| [x as f32, y as f32])
            .collect();
        let mut indices = Vec::with_capacity(triangles.len() * 3);
        for triangle in triangles {
            for index in triangle {
                let Ok(index) = u32::try_from(index) else {
                    return (Vec::new(), Vec::new());
                };
                indices.push(index);
            }
        }
        (vertices, indices)
}

impl HatchModel {
    /// CPU-side rasteriser for `HatchPattern::Pattern` — produces the line
    /// segments inside the boundary so non-GPU consumers (PDF export,
    /// `paper_canvas`, print preview) can draw the actual pattern instead
    /// of just the outline.
    ///
    /// Coordinate frame: each emitted segment is absolute WCS in f64, i.e.
    /// `world_origin + boundary[i]` resolved. Solid / gradient hatches return an
    /// empty vec — callers fall back to their solid-fill path.
    ///
    /// The whole rasterisation is f64 because boundaries and family origins are
    /// resolved in absolute WCS. Narrowing them first at UTM magnitudes would
    /// quantise both the generated lines and the `edge − line` intersections.
    pub fn pattern_segments(&self) -> Vec<[[f64; 2]; 2]> {
        self.pattern_segments_with_dot_length(None)
    }

    /// Plot variant of [`Self::pattern_segments`] that preserves PAT
    /// zero-length dash entries as coincident endpoints. The PDF exporter can
    /// then paint a round point; turning them into short segments here makes
    /// point-only patterns such as AR-CONC visibly look like tiny lines.
    pub fn pattern_segments_for_plot(&self) -> Vec<[[f64; 2]; 2]> {
        self.pattern_segments_with_dot_length(Some(0.0))
    }

    /// Whether a stroke of the pattern runs inside `region`, a closed polygon
    /// in the frame of [`Self::pattern_segments`] (absolute WCS XY) that lies
    /// inside the boundary. The pattern is clipped to `region` alone, so the
    /// cost follows the region's size, not the whole fill's.
    pub fn pattern_strokes_within(&self, region: &[[f64; 2]]) -> bool {
        let [ox, oy] = self.world_origin;
        let probe = HatchModel {
            boundary: Arc::new(
                region
                    .iter()
                    .map(|&[x, y]| [(x - ox) as f32, (y - oy) as f32])
                    .collect(),
            ),
            ..self.clone()
        };
        !probe.pattern_segments().is_empty()
    }

    /// The boundary as edges, split on NaN sentinels. Each sub-path is closed
    /// (last → first edge) so even-odd inside-tests work for islands / holes.
    fn boundary_edges(&self) -> Vec<([f64; 2], [f64; 2])> {
        let ox = self.world_origin[0];
        let oy = self.world_origin[1];
        let mut edges: Vec<([f64; 2], [f64; 2])> = Vec::new();
        let mut sub_start: Option<[f64; 2]> = None;
        let mut prev: Option<[f64; 2]> = None;
        for &[bx, by] in self.boundary.iter() {
            if bx.is_nan() || by.is_nan() {
                if let (Some(s), Some(p)) = (sub_start, prev) {
                    if (s[0] - p[0]).abs() > 1e-6 || (s[1] - p[1]).abs() > 1e-6 {
                        edges.push((p, s));
                    }
                }
                sub_start = None;
                prev = None;
                continue;
            }
            let pt = [bx as f64 + ox, by as f64 + oy];
            match (sub_start, prev) {
                (None, _) => {
                    sub_start = Some(pt);
                    prev = Some(pt);
                }
                (Some(_), Some(p)) => {
                    edges.push((p, pt));
                    prev = Some(pt);
                }
                _ => {}
            }
        }
        if let (Some(s), Some(p)) = (sub_start, prev) {
            if (s[0] - p[0]).abs() > 1e-6 || (s[1] - p[1]).abs() > 1e-6 {
                edges.push((p, s));
            }
        }
        edges
    }

    fn pattern_segments_with_dot_length(&self, plot_dot_length: Option<f64>) -> Vec<[[f64; 2]; 2]> {
        let HatchPattern::Pattern(families) = &self.pattern else {
            return Vec::new();
        };
        if self.boundary.is_empty() || families.is_empty() {
            return Vec::new();
        }
        let ox = self.world_origin[0];
        let oy = self.world_origin[1];
        let edges = self.boundary_edges();
        if edges.is_empty() {
            return Vec::new();
        }
        // The boundary as kernel curves, built once for every pattern line to
        // be clipped against.
        let clip_tolerance = Tolerance::new(CLIP_TOLERANCE_LINEAR);
        let boundary: Vec<KernelCurve> = edges
            .iter()
            .map(|(a, b)| KernelCurve::Line(KernelLine { start: *a, end: *b }))
            .collect();

        // A grid over the edges, so each pattern line touches only the edges
        // near it instead of all of them — for both the crossing search and
        // the span containment tests. Small boundaries keep the kernel's
        // direct path; the grid costs more than it saves there.
        let edge_index = EdgeIndex::build(&edges);
        let mut query = edge_index
            .as_ref()
            .map(|index| EdgeQuery::new(index, edges.len()));

        // ── AABB of the boundary in world coords.
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for &(a, b) in &edges {
            for [x, y] in [a, b] {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }

        let scale = self.scale.max(1e-6) as f64;
        let angle_offset = self.angle_offset as f64;
        let mut segments: Vec<[[f64; 2]; 2]> = Vec::new();

        let cos_off = angle_offset.cos();
        let sin_off = angle_offset.sin();
        for family in families {
            let angle = (family.angle_deg as f64).to_radians() + angle_offset;
            let cos_a = angle.cos();
            let sin_a = angle.sin();
            // PAT local frame: dx = along-line phase, dy = perpendicular
            // spacing. Lines step in world by k · (dx, dy)_local rotated
            // into the family's frame.
            let (fdx, fdy) = (family.dx as f64, family.dy as f64);
            let step_x = (fdx * cos_a - fdy * sin_a) * scale;
            let step_y = (fdx * sin_a + fdy * cos_a) * scale;
            let perp_x = -sin_a;
            let perp_y = cos_a;
            let step_perp = step_x * perp_x + step_y * perp_y;
            if step_perp.abs() < 1e-6 {
                continue; // degenerate spacing
            }

            // k range: project AABB corners onto perp direction relative
            // to the family's origin and divide by signed perp step. The
            // pattern origin is rotated by `angle_offset` and scaled —
            // same convention as the GPU shader, so PAT patterns whose
            // `x0/y0` are non-zero (e.g. brick offsets) line up with the
            // on-screen render.
            let (fx0, fy0) = (family.x0 as f64, family.y0 as f64);
            let origin = [
                ox + (fx0 * cos_off - fy0 * sin_off) * scale,
                oy + (fx0 * sin_off + fy0 * cos_off) * scale,
            ];
            let bounds = [[min_x, min_y], [max_x, max_y]];
            let lines = lines_over(bounds, origin, [perp_x, perp_y], step_perp);

            let period: f64 = family.dashes.iter().map(|d| d.abs() as f64).sum::<f64>() * scale;
            let has_dashes = !family.dashes.is_empty() && period > 1e-6;

            for k in lines {
                if segments.len() >= MAX_SEGMENTS_TOTAL {
                    return segments;
                }
                let kf = k as f64;
                let lx = origin[0] + kf * step_x;
                let ly = origin[1] + kf * step_y;

                // The stretches of this pattern line that fall inside the
                // boundary. The direction is a unit vector, so the kernel's
                // parameter is distance along the line — the same `t` the
                // dash walk below steps in.
                //
                // Each span is tested for containment rather than taken from
                // alternating crossings. A line that grazes a corner crosses
                // twice in one place, and an alternating walk inverts from
                // there on: the fill lands in the holes and the solid comes
                // out empty.
                let spans = match &mut query {
                    Some(query) => query.spans(&boundary, [lx, ly], [cos_a, sin_a], clip_tolerance),
                    None => inside_spans(
                        &boundary,
                        &KernelCurve::XLine(KernelXLine {
                            base: [lx, ly],
                            direction: [cos_a, sin_a],
                        }),
                        clip_tolerance,
                    ),
                };

                for span in spans {
                    let t0 = span[0];
                    let t1 = span[1];
                    if t1 - t0 < 1e-6 {
                        continue;
                    }
                    if !has_dashes {
                        let p0 = [lx + t0 * cos_a, ly + t0 * sin_a];
                        let p1 = [lx + t1 * cos_a, ly + t1 * sin_a];
                        segments.push([p0, p1]);
                    } else {
                        let walk = DashWalk { dashes: &family.dashes, scale, period, plot_dot_length };
                        walk.push([lx, ly], [cos_a, sin_a], span, &mut segments);
                        if segments.len() >= MAX_SEGMENTS_TOTAL {
                            return segments;
                        }
                    }
                }
            }
        }
        segments
    }
}

// Hard cap to keep pathological patterns / huge boundaries bounded.
const MAX_LINES_PER_FAMILY: i64 = 4096;
const MAX_SEGMENTS_TOTAL: usize = 200_000;

/// The numbers of the lines of one family that cross the box `[min, max]`.
/// They are i64: at UTM with a fine spacing the index legitimately reaches
/// ~1e7 and an out-of-range `as i32` saturates silently, collapsing the
/// range to a bogus run of lines from i32::MIN.
fn lines_over(
    [[min_x, min_y], [max_x, max_y]]: [[f64; 2]; 2],
    origin: [f64; 2],
    [perp_x, perp_y]: [f64; 2],
    step_perp: f64,
) -> std::ops::RangeInclusive<i64> {
    let mut p_min = f64::INFINITY;
    let mut p_max = f64::NEG_INFINITY;
    for &[cx, cy] in &[
        [min_x, min_y],
        [max_x, min_y],
        [min_x, max_y],
        [max_x, max_y],
    ] {
        let p = (cx - origin[0]) * perp_x + (cy - origin[1]) * perp_y;
        p_min = p_min.min(p);
        p_max = p_max.max(p);
    }
    // A step against the perpendicular turns the two ends round; they
    // are ordered before the range is widened, or it loses the
    // outermost lines instead.
    let (first, last) = (p_min / step_perp, p_max / step_perp);
    let k_lo = first.min(last).floor() as i64 - 1;
    let mut k_hi = first.max(last).ceil() as i64 + 1;
    // Cap the line COUNT (span), not the absolute index. A hatch far
    // from the pattern origin (0,0) — e.g. a fine-spaced fill at large
    // drawing coordinates — has large-magnitude k at both ends but a
    // small span. Clamping the absolute index to ±MAX_LINES_PER_FAMILY
    // would invert the range (k_lo > k_hi) and emit nothing, silently
    // dropping the whole fill.
    if k_hi.saturating_sub(k_lo) > MAX_LINES_PER_FAMILY {
        k_hi = k_lo.saturating_add(MAX_LINES_PER_FAMILY);
    }
    k_lo..=k_hi
}

/// The dashes of one pattern family, `period` long in all.
struct DashWalk<'a> {
    dashes: &'a [f32],
    scale: f64,
    period: f64,
    plot_dot_length: Option<f64>,
}

impl DashWalk<'_> {
    /// Add the dashes and points on the stretch `span` of the line through
    /// `[lx, ly]`, up to the segment cap.
    fn push(
        &self,
        [lx, ly]: [f64; 2],
        [cos_a, sin_a]: [f64; 2],
        [t0, t1]: [f64; 2],
        segments: &mut Vec<[[f64; 2]; 2]>,
    ) {
        // Walk the dash sequence along this clipped span with
        // absolute phase (so the pattern aligns across spans,
        // matching the GPU shader). Positive entries are
        // dashes, negative are gaps, and a zero-length entry is
        // a round-capped point.
        let n = self.dashes.len();
        let dot_len = self.plot_dot_length.unwrap_or_else(|| (self.period * 0.06).max(1e-3));
        let phase = t0.rem_euclid(self.period);
        // Start at the period boundary at or before t0; the
        // span clip below drops anything before t0.
        let mut seg_t = t0 - phase;
        let mut idx = 0usize;
        let max_iters = (((t1 - t0) / self.period).ceil() as usize + 2) * n + 8;
        let mut iters = 0usize;
        while seg_t < t1 && iters < max_iters {
            let d = self.dashes[idx] as f64;
            let dl = d.abs() * self.scale;
            if d > 0.0 {
                let a = seg_t.max(t0);
                let b = (seg_t + dl).min(t1);
                if b > a {
                    segments.push([
                        [lx + a * cos_a, ly + a * sin_a],
                        [lx + b * cos_a, ly + b * sin_a],
                    ]);
                }
            } else if d == 0.0 && seg_t >= t0 - 1e-6 && seg_t <= t1 + 1e-6 {
                if self.plot_dot_length == Some(0.0) {
                    let point = [lx + seg_t * cos_a, ly + seg_t * sin_a];
                    segments.push([point, point]);
                } else {
                    let a = (seg_t - dot_len * 0.5).max(t0);
                    let b = (seg_t + dot_len * 0.5).min(t1);
                    if b > a {
                        segments.push([
                            [lx + a * cos_a, ly + a * sin_a],
                            [lx + b * cos_a, ly + b * sin_a],
                        ]);
                    }
                }
            }
            seg_t += dl;
            idx = (idx + 1) % n;
            iters += 1;
            if segments.len() >= MAX_SEGMENTS_TOTAL {
                return;
            }
        }
    }
}

impl HatchModel {
    /// Whether the fill lies level, at one height: its pattern then reads on
    /// the screen as [`Self::pattern_segments`] lays it out in world XY.
    pub fn lies_level(&self) -> bool {
        self.fill_plane.is_none_or(|plane| {
            let normal = glam::DVec3::from_array(plane.x_axis)
                .cross(glam::DVec3::from_array(plane.y_axis))
                .normalize_or_zero();
            normal.z.abs() > 1.0 - 1e-9
        })
    }

    /// Distance from `point` to the nearest stroke of the pattern, in the
    /// frame of [`Self::pattern_segments`] (absolute WCS XY) and with its
    /// line families, taken as if the pattern ran on past the boundary.
    /// `None` for a fill with no lines to measure: a solid, a gradient, or a
    /// pattern none of whose families has a spacing.
    pub fn pattern_distance(&self, point: [f64; 2]) -> Option<f64> {
        let HatchPattern::Pattern(families) = &self.pattern else {
            return None;
        };
        let scale = self.scale.max(1e-6) as f64;
        let angle_offset = self.angle_offset as f64;
        let (cos_off, sin_off) = (angle_offset.cos(), angle_offset.sin());
        let mut nearest: Option<f64> = None;
        for family in families {
            let angle = (family.angle_deg as f64).to_radians() + angle_offset;
            let (cos_a, sin_a) = (angle.cos(), angle.sin());
            let (fdx, fdy) = (family.dx as f64, family.dy as f64);
            let step = [
                (fdx * cos_a - fdy * sin_a) * scale,
                (fdx * sin_a + fdy * cos_a) * scale,
            ];
            let step_perp = -step[0] * sin_a + step[1] * cos_a;
            if step_perp.abs() < 1e-6 {
                continue; // degenerate spacing
            }
            let (fx0, fy0) = (family.x0 as f64, family.y0 as f64);
            let origin = [
                self.world_origin[0] + (fx0 * cos_off - fy0 * sin_off) * scale,
                self.world_origin[1] + (fx0 * sin_off + fy0 * cos_off) * scale,
            ];
            let rel = [point[0] - origin[0], point[1] - origin[1]];
            let across = -rel[0] * sin_a + rel[1] * cos_a;
            let line = (across / step_perp).round();
            let period: f64 = family.dashes.iter().map(|d| d.abs() as f64).sum::<f64>() * scale;
            let distance = if family.dashes.is_empty() || period <= 1e-6 {
                (across - line * step_perp).abs()
            } else {
                // The nearest dash can be on the line to either side when
                // the cursor sits beside a gap of the nearest line.
                [line - 1.0, line, line + 1.0]
                    .into_iter()
                    .map(|line| {
                        let along =
                            (rel[0] - line * step[0]) * cos_a + (rel[1] - line * step[1]) * sin_a;
                        (across - line * step_perp).hypot(dash_gap(
                            &family.dashes,
                            scale,
                            period,
                            along,
                        ))
                    })
                    .fold(f64::INFINITY, f64::min)
            };
            nearest = Some(nearest.map_or(distance, |nearest| nearest.min(distance)));
        }
        nearest
    }
}

/// How far the point `along` a dashed pattern line is from the line's nearest
/// dash or dot; zero on a dash. The dashes repeat every `period` from the
/// line's base point, as [`HatchModel::pattern_segments`] walks them.
fn dash_gap(dashes: &[f32], scale: f64, period: f64, along: f64) -> f64 {
    let phase = along.rem_euclid(period);
    let mut start = 0.0;
    let mut gap = f64::INFINITY;
    for &dash in dashes {
        let length = dash.abs() as f64 * scale;
        // A positive entry is a dash, a zero one a dot, a negative one a gap.
        if dash >= 0.0 {
            for shift in [-period, 0.0, period] {
                let (from, to) = (start + shift, start + length + shift);
                gap = gap.min((from - phase).max(phase - to).max(0.0));
            }
        }
        start += length;
    }
    gap
}

/// Uniform grid over a hatch's boundary edges.
///
/// `pattern_segments` asks two questions of every pattern line — which edges
/// does the line cross, and is this span midpoint inside the region — and the
/// kernel's `inside_spans` answers both by walking every edge in the boundary.
/// With boundaries at the 1024-vertex cap and families hundreds of lines long,
/// that is lines × edges twice over. The grid registers each edge in the cells
/// its own bounds overlap, so both questions enumerate only the edges near the
/// line or near the containment ray. The predicates themselves stay the
/// kernel's: the same `intersect`, the same distance test, and the same
/// four-direction ray cast with its degeneracy retries.
struct EdgeIndex {
    /// Lower corner of the covered region.
    min: [f64; 2],
    /// Cell size per axis. The grid covers `min ..= min + dims * cell`.
    cell: [f64; 2],
    dims: [usize; 2],
    /// Edge indices registered per cell.
    cells: Vec<Vec<u32>>,
}

/// Ray-cast directions mirroring the kernel's containment cast: mutually
/// unrelated angles, so a boundary degenerate for one is almost certainly not
/// for the next. The values must stay identical to the kernel's, or a cast
/// that the kernel retries would be answered from a different direction here.
const CAST_DIRECTIONS: [[f64; 2]; 4] = [
    [1.0, 0.0],
    [0.523_47, 0.852_04],
    [-0.707_106_781_186_547_5, 0.707_106_781_186_547_5],
    [0.317_37, -0.948_31],
];

impl EdgeIndex {
    /// `None` below ~64 edges, where walking the boundary directly is cheaper
    /// than building and querying a grid.
    fn build(edges: &[([f64; 2], [f64; 2])]) -> Option<Self> {
        if edges.len() < 64 {
            return None;
        }
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        for &(a, b) in edges {
            for [x, y] in [a, b] {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
        // About one edge per cell on the longer axis, capped so a boundary of
        // wild proportions cannot blow the cell count up.
        let extent = [(max_x - min_x).max(1.0e-9), (max_y - min_y).max(1.0e-9)];
        let target = (edges.len() as f64).sqrt().ceil().clamp(1.0, 256.0);
        let cell_longer = extent[0].max(extent[1]) / target;
        let dims = [
            ((extent[0] / cell_longer).ceil() as usize).clamp(1, 256),
            ((extent[1] / cell_longer).ceil() as usize).clamp(1, 256),
        ];
        let cell = [extent[0] / dims[0] as f64, extent[1] / dims[1] as f64];

        let mut index = Self {
            min: [min_x, min_y],
            cell,
            dims,
            cells: vec![Vec::new(); dims[0] * dims[1]],
        };
        for (edge, &(a, b)) in edges.iter().enumerate() {
            let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
            let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
            let cx0 = index.axis_cell(0, x0);
            let cx1 = index.axis_cell(0, x1);
            let cy0 = index.axis_cell(1, y0);
            let cy1 = index.axis_cell(1, y1);
            for cy in cy0..=cy1 {
                for cx in cx0..=cx1 {
                    index.cells[cy * dims[0] + cx].push(edge as u32);
                }
            }
        }
        Some(index)
    }

    /// The cell an axis coordinate falls in, clamped into the grid.
    fn axis_cell(&self, axis: usize, value: f64) -> usize {
        (((value - self.min[axis]) / self.cell[axis]).floor() as usize).min(self.dims[axis] - 1)
    }

    /// The cell `point` falls in, or `None` when it lies outside the covered
    /// region — there are no edges out there to ask about.
    fn cell_at(&self, point: [f64; 2]) -> Option<[usize; 2]> {
        let mut cell = [0usize; 2];
        for axis in 0..2 {
            let along = point[axis] - self.min[axis];
            if !(0.0..=self.dims[axis] as f64 * self.cell[axis]).contains(&along) {
                return None;
            }
            cell[axis] = self.axis_cell(axis, point[axis]);
        }
        Some(cell)
    }

    /// Where the infinite line `base + t * direction` first enters the grid,
    /// so a cell walk can start there instead of at the line's far-away base.
    fn entry_point(&self, base: [f64; 2], direction: [f64; 2]) -> Option<[f64; 2]> {
        let mut t_lo = f64::NEG_INFINITY;
        let mut t_hi = f64::INFINITY;
        for axis in 0..2 {
            let offset = base[axis] - self.min[axis];
            let span = self.dims[axis] as f64 * self.cell[axis];
            if direction[axis].abs() < 1.0e-12 {
                if !(0.0..=span).contains(&offset) {
                    return None;
                }
                continue;
            }
            let mut t0 = -offset / direction[axis];
            let mut t1 = (span - offset) / direction[axis];
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            t_lo = t_lo.max(t0);
            t_hi = t_hi.min(t1);
        }
        if t_lo > t_hi {
            return None;
        }
        // The entry sits on a covered boundary by construction, but rounding
        // can put it a hair outside — a walk that refuses to start there
        // would silently drop every crossing on the line.
        Some([
            (base[0] + t_lo * direction[0]).clamp(
                self.min[0],
                self.min[0] + self.dims[0] as f64 * self.cell[0],
            ),
            (base[1] + t_lo * direction[1]).clamp(
                self.min[1],
                self.min[1] + self.dims[1] as f64 * self.cell[1],
            ),
        ])
    }
}

/// The cells a straight walk from `start` along `direction` passes through, in
/// order, until it leaves the grid (Amanatides & Woo). `visit` returning
/// `false` stops the walk early.
fn walk_cells(
    index: &EdgeIndex,
    start: [f64; 2],
    direction: [f64; 2],
    visit: &mut dyn FnMut(usize, usize) -> bool,
) {
    let Some(mut cell) = index.cell_at(start) else {
        return;
    };
    let step = [
        if direction[0] > 0.0 {
            1i64
        } else if direction[0] < 0.0 {
            -1
        } else {
            0
        },
        if direction[1] > 0.0 {
            1i64
        } else if direction[1] < 0.0 {
            -1
        } else {
            0
        },
    ];
    let mut t_max = [0.0f64; 2];
    let mut t_delta = [0.0f64; 2];
    for axis in 0..2 {
        if step[axis] == 0 {
            t_max[axis] = f64::INFINITY;
            continue;
        }
        let local = start[axis] - index.min[axis] - cell[axis] as f64 * index.cell[axis];
        let to_edge = if step[axis] > 0 {
            index.cell[axis] - local
        } else {
            local
        };
        t_max[axis] = to_edge / direction[axis].abs();
        t_delta[axis] = index.cell[axis] / direction[axis].abs();
    }
    loop {
        if !visit(cell[0], cell[1]) {
            return;
        }
        let axis = if t_max[0] <= t_max[1] { 0 } else { 1 };
        if t_max[axis].is_infinite() {
            return;
        }
        let moved = cell[axis] as i64 + step[axis];
        if moved < 0 || moved as usize >= index.dims[axis] {
            return;
        }
        cell[axis] = moved as usize;
        t_max[axis] += t_delta[axis];
    }
}

/// Reusable per-hatch scratch for the grid queries: the seen-stamps that dedup
/// candidates across one line's cells, the candidate list, and the cut and hit
/// buffers the span and containment walks fill.
struct EdgeQuery<'a> {
    index: &'a EdgeIndex,
    stamp: Vec<u32>,
    generation: u32,
    candidates: Vec<u32>,
    cuts: Vec<f64>,
    hits: Vec<(u32, [f64; 2])>,
    unique: Vec<(u32, [f64; 2])>,
}

impl<'a> EdgeQuery<'a> {
    fn new(index: &'a EdgeIndex, edge_count: usize) -> Self {
        Self {
            index,
            stamp: vec![0; edge_count],
            generation: 0,
            candidates: Vec::new(),
            cuts: Vec::new(),
            hits: Vec::new(),
            unique: Vec::new(),
        }
    }

    /// The spans of the infinite line `base + t * direction` (unit direction)
    /// that lie inside the boundary — the kernel's `inside_spans`, with the
    /// crossing search and the containment tests enumerated through the grid.
    fn spans(
        &mut self,
        boundary: &[KernelCurve],
        base: [f64; 2],
        direction: [f64; 2],
        tolerance: Tolerance,
    ) -> Vec<[f64; 2]> {
        let Some(entry) = self.index.entry_point(base, direction) else {
            return Vec::new();
        };
        self.generation += 1;
        self.candidates.clear();
        let index = self.index;
        let mut collect = |cx: usize, cy: usize| -> bool {
            for &edge in &index.cells[cy * index.dims[0] + cx] {
                let slot = edge as usize;
                if self.stamp[slot] != self.generation {
                    self.stamp[slot] = self.generation;
                    self.candidates.push(edge);
                }
            }
            true
        };
        walk_cells(index, entry, direction, &mut collect);

        let line = KernelCurve::XLine(KernelXLine { base, direction });
        self.cuts.clear();
        for &edge in &self.candidates {
            for crossing in intersect(&line, &boundary[edge as usize], tolerance) {
                self.cuts.push(crossing.t_a);
            }
        }
        if self.cuts.is_empty() {
            return Vec::new();
        }
        // total_cmp is a total order (equal keys are bit-identical), so the
        // sorted sequence is unique and stability is unobservable.
        self.cuts.sort_unstable_by(f64::total_cmp);
        // The direction is unit, so a parameter is a distance and the merge
        // window is the tolerance itself — the same conversion the kernel
        // makes by dividing by the curve's speed.
        let merge = tolerance.linear();
        self.cuts.dedup_by(|a, b| (*a - *b).abs() <= merge);

        let mut spans: Vec<[f64; 2]> = Vec::with_capacity(self.cuts.len().saturating_sub(1));
        // By index rather than windows(2): the containment test below needs
        // &mut self, and a windows borrow would hold the cuts slice across it.
        for window in 0..self.cuts.len().saturating_sub(1) {
            let pair = [self.cuts[window], self.cuts[window + 1]];
            let middle = 0.5 * (pair[0] + pair[1]);
            let point = [
                base[0] + middle * direction[0],
                base[1] + middle * direction[1],
            ];
            if !self.contains(point, boundary, tolerance) {
                continue;
            }
            match spans.last_mut() {
                Some(previous) if (previous[1] - pair[0]).abs() <= merge => previous[1] = pair[1],
                _ => spans.push([pair[0], pair[1]]),
            }
        }
        spans
    }

    /// Whether `point` lies inside the boundary — the kernel's `contains`,
    /// with the edge sweep and the ray casts enumerated through the grid.
    fn contains(
        &mut self,
        point: [f64; 2],
        boundary: &[KernelCurve],
        tolerance: Tolerance,
    ) -> bool {
        let linear = tolerance.linear();
        // A midpoint between two boundary crossings sits between points on
        // edges, so it is inside the grid; the kernel fallback below only
        // guards numerical corners.
        if self.index.cell_at(point).is_none() {
            return contains(boundary, point, tolerance);
        }
        // On the edge is in. Only edges whose bounds overlap the point's
        // tolerance-wide neighbourhood can be that close, and those are
        // registered in the cells that box overlaps.
        let cx0 = self.index.axis_cell(0, point[0] - linear);
        let cy0 = self.index.axis_cell(1, point[1] - linear);
        let cx1 = self.index.axis_cell(0, point[0] + linear);
        let cy1 = self.index.axis_cell(1, point[1] + linear);
        for row in cy0..=cy1 {
            for column in cx0..=cx1 {
                for &edge in &self.index.cells[row * self.index.dims[0] + column] {
                    if distance_to(&boundary[edge as usize], point) <= linear {
                        return true;
                    }
                }
            }
        }

        // Edges two touching areas share count once every direction has met
        // one, as in the kernel.
        for shared_edges in [false, true] {
            for direction in CAST_DIRECTIONS {
                if let Some(inside) =
                    self.cast_ray(point, direction, boundary, tolerance, shared_edges)
                {
                    return inside;
                }
            }
        }
        // Every direction was degenerate: the kernel declines to the safer
        // "outside" too.
        false
    }

    /// One ray cast, as the kernel runs it but over the cells the ray's walk
    /// crosses instead of every edge. `None` when the result cannot be
    /// trusted — a graze or a tangent, which the caller retries elsewhere.
    ///
    /// Edges behind the origin are never visited, so unlike the kernel this
    /// cast cannot spot a collinear segment there — but such a segment also
    /// contributes no crossing ahead, so the parity it returns is still the
    /// true one.
    fn cast_ray(
        &mut self,
        point: [f64; 2],
        direction: [f64; 2],
        boundary: &[KernelCurve],
        tolerance: Tolerance,
        shared_edges: bool,
    ) -> Option<bool> {
        let ray = KernelCurve::Ray(KernelRay {
            origin: point,
            direction,
        });
        let linear = tolerance.linear();
        self.hits.clear();
        // Edges register in every cell their bounds overlap, and a ray walks
        // several of those — without the stamp an edge spanning two cells is
        // intersected twice, and its twin crossing reads as an untrusted
        // graze.
        self.generation += 1;
        let generation = self.generation;
        let index = self.index;
        let mut degenerate = false;
        let mut walk = |cx: usize, cy: usize| -> bool {
            for &edge in &index.cells[cy * index.dims[0] + cx] {
                let slot = edge as usize;
                if self.stamp[slot] == generation {
                    continue;
                }
                self.stamp[slot] = generation;
                let curve = &boundary[slot];
                // A straight piece the ray runs along reports no crossing,
                // and its neighbours' ends a hair either side of the ray then
                // decide the count by which side of the hair they were put.
                if let KernelCurve::Line(line) = curve {
                    let along = KernelVec2::from(line.end) - KernelVec2::from(line.start);
                    let offset = KernelVec2::from(line.start) - KernelVec2::from(point);
                    if along.cross(KernelVec2::from(direction)).abs() <= 1.0e-12 * along.length()
                        && offset.cross(KernelVec2::from(direction)).abs() <= linear
                    {
                        degenerate = true;
                        return false;
                    }
                }
                for crossing in intersect(&ray, curve, tolerance) {
                    let at_end = crossing.t_b <= 1.0e-6 || crossing.t_b >= 1.0 - 1.0e-6;
                    let tangent = KernelVec2::from(curve.tangent_at(crossing.t_b));
                    // A corner or tangent touch needs a different casting
                    // direction.
                    if (at_end && !curve.is_closed())
                        || tangent.cross(KernelVec2::from(direction)).abs()
                            <= 1.0e-10 * tangent.length()
                    {
                        degenerate = true;
                        return false;
                    }
                    self.hits.push((edge, crossing.point));
                }
            }
            true
        };
        walk_cells(index, point, direction, &mut walk);
        if degenerate {
            return None;
        }

        // Two pieces meeting at a corner both report the same point; counting
        // it once is right, but it also means the ray grazed rather than
        // passed through, so the parity is not to be trusted either.
        self.unique.clear();
        for (edge, hit) in &self.hits {
            if self.unique.iter().any(|(kept_edge, kept)| {
                (!shared_edges || kept_edge == edge)
                    && KernelVec2::from(*kept).distance(KernelVec2::from(*hit)) <= linear
            }) {
                return None;
            }
            self.unique.push((*edge, *hit));
        }
        Some(self.unique.len() % 2 == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 24-lobe gear outline with 8 circular islands knocked out, as
    /// NaN-separated boundary vertices around the origin.
    fn gear_boundary() -> Vec<[f64; 2]> {
        let mut points: Vec<[f64; 2]> = (0..720)
            .map(|i| {
                let t = (i as f64) / 720.0 * std::f64::consts::TAU;
                let r = 400.0 + 50.0 * (24.0 * t).cos();
                [r * t.cos(), r * t.sin()]
            })
            .collect();
        for island in 0..8u32 {
            let a = island as f64 / 8.0 * std::f64::consts::TAU;
            let centre = [250.0 * a.cos(), 250.0 * a.sin()];
            points.push([f64::NAN, f64::NAN]);
            for k in 0..36 {
                let t = (k as f64) / 36.0 * std::f64::consts::TAU;
                points.push([centre[0] + 40.0 * t.cos(), centre[1] + 40.0 * t.sin()]);
            }
        }
        points
    }

    fn edges_of(points: &[[f64; 2]]) -> Vec<([f64; 2], [f64; 2])> {
        let mut edges: Vec<([f64; 2], [f64; 2])> = Vec::new();
        let mut sub_start: Option<[f64; 2]> = None;
        let mut prev: Option<[f64; 2]> = None;
        for &[x, y] in points {
            if x.is_nan() || y.is_nan() {
                if let (Some(s), Some(p)) = (sub_start, prev) {
                    if (s[0] - p[0]).abs() > 1e-6 || (s[1] - p[1]).abs() > 1e-6 {
                        edges.push((p, s));
                    }
                }
                sub_start = None;
                prev = None;
                continue;
            }
            let pt = [x, y];
            match (sub_start, prev) {
                (None, _) => {
                    sub_start = Some(pt);
                    prev = Some(pt);
                }
                (Some(_), Some(p)) => {
                    edges.push((p, pt));
                    prev = Some(pt);
                }
                _ => {}
            }
        }
        if let (Some(s), Some(p)) = (sub_start, prev) {
            if (s[0] - p[0]).abs() > 1e-6 || (s[1] - p[1]).abs() > 1e-6 {
                edges.push((p, s));
            }
        }
        edges
    }

    /// The grid path must return exactly what the kernel's whole-boundary
    /// `inside_spans` returns — same spans, same values — for every pattern
    /// line swept across a boundary with concavities and island holes.
    #[test]
    fn grid_spans_match_kernel_inside_spans() {
        let points = gear_boundary();
        let edges = edges_of(&points);
        let boundary: Vec<KernelCurve> = edges
            .iter()
            .map(|(a, b)| KernelCurve::Line(KernelLine { start: *a, end: *b }))
            .collect();
        let index = EdgeIndex::build(&edges).expect("grid built");
        let mut query = EdgeQuery::new(&index, edges.len());
        let tolerance = Tolerance::new(CLIP_TOLERANCE_LINEAR);

        let dirs: [[f64; 2]; 3] = [
            [
                std::f64::consts::FRAC_1_SQRT_2,
                std::f64::consts::FRAC_1_SQRT_2,
            ],
            [0.0, 1.0],
            [1.0, 0.0],
        ];
        for direction in dirs {
            for k in -300..=300 {
                let base = [
                    k as f64 * 3.0 * direction[0] - 40.0,
                    k as f64 * 3.0 * direction[1] + 25.0,
                ];
                let expected = inside_spans(
                    &boundary,
                    &KernelCurve::XLine(KernelXLine { base, direction }),
                    tolerance,
                );
                let got = query.spans(&boundary, base, direction, tolerance);
                assert_eq!(
                    got, expected,
                    "line base {base:?} direction {direction:?}: \
                     grid spans diverge from the kernel"
                );
            }
        }
    }

    /// The grid path keeps the lines of an area whose neighbours share its
    /// edges on every side a ray leaves it, as the kernel does.
    #[test]
    fn grid_spans_cover_an_area_between_two_others() {
        let rings: [&[[f64; 2]]; 3] = [
            &[[0.0, 0.0], [60.0, 0.0], [60.0, 20.0], [0.0, 20.0]],
            &[
                [60.0, 20.0], [60.0, 33.0], [40.0, 33.0], [40.0, 28.0],
                [30.0, 28.0], [30.0, 33.0], [0.0, 33.0], [0.0, 20.0],
            ],
            &[
                [0.0, 33.0], [30.0, 33.0], [30.0, 38.0], [40.0, 38.0],
                [40.0, 33.0], [60.0, 33.0], [60.0, 60.0], [0.0, 60.0],
            ],
        ];
        let (sin, cos) = 32.0f64.to_radians().sin_cos();
        // Each side in five, for enough edges to build the grid.
        let mut points: Vec<[f64; 2]> = Vec::new();
        for ring in rings {
            points.push([f64::NAN, f64::NAN]);
            for i in 0..ring.len() {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                for k in 0..5 {
                    let t = k as f64 / 5.0;
                    let (x, y) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
                    points.push([x * cos - y * sin, x * sin + y * cos]);
                }
            }
        }
        let edges = edges_of(&points);
        let boundary: Vec<KernelCurve> = edges
            .iter()
            .map(|(a, b)| KernelCurve::Line(KernelLine { start: *a, end: *b }))
            .collect();
        let index = EdgeIndex::build(&edges).expect("grid built");
        let mut query = EdgeQuery::new(&index, edges.len());
        let tolerance = Tolerance::new(CLIP_TOLERANCE_LINEAR);
        // Lines along the areas' long sides, each 60 long inside them.
        let direction = [cos, sin];
        for step in 0..12 {
            let y = 20.37 + step as f64 * 0.6;
            let base = [-y * sin, y * cos];
            let covered: f64 = query
                .spans(&boundary, base, direction, tolerance)
                .iter()
                .map(|[start, end]| (end - start).abs())
                .sum();
            assert!((covered - 60.0).abs() < 1.0e-6, "line at {y}: {covered} of 60 covered");
        }
    }

    /// What lies past a contour is bounded by points at that share of the way,
    /// and by the frame's cut-off, where the colour is further on.
    #[test]
    fn what_lies_past_a_contour_is_bounded_by_it() {
        let frame = GradientBox {
            center: [100.0, -40.0],
            cos: 0.8,
            sin: 0.6,
            half_u: 25.0,
            half_w: 15.0,
            half_diagonal: 27.0,
        };
        let [u, w] = frame.along(frame.local(7.0, -3.0));
        assert!((u - 7.0).abs() < 1e-9 && (w + 3.0).abs() < 1e-9);
        for (kind, _) in GradientKind::CHOICES {
            for (shift, share) in [(0.0, 0.25), (0.0, 0.7), (0.6, 0.25), (0.6, 0.7)] {
                let contours = frame.contours(kind, shift);
                let outline = contours.past(share, 30.0);
                let shares: Vec<f64> =
                    outline.iter().map(|&[u, w]| contours.share(u, w)).collect();
                assert!(shares.iter().all(|s| *s > share - 1e-9), "{kind:?}: {shares:?}");
                let on_it = shares.iter().filter(|s| (**s - share).abs() < 1e-9).count();
                assert!(on_it >= 2, "{kind:?}: {shares:?}");
                // Counter-clockwise.
                let area: f64 = (0..outline.len())
                    .map(|k| (outline[k], outline[(k + 1) % outline.len()]))
                    .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
                    .sum();
                assert!(area > 0.0, "{kind:?}");
            }
        }
    }

    /// Colour mixes BricsCAD V26 plots for a 50×30 box at 0°, centred, read
    /// from its PDF (0 = first colour, 1 = second), at fractions of the box
    /// from its left and its bottom.
    #[test]
    fn gradient_shapes_mix_as_bricscad_plots_them() {
        let frame = GradientBox {
            center: [0.0, 0.0],
            cos: 1.0,
            sin: 0.0,
            half_u: 25.0,
            half_w: 15.0,
            half_diagonal: 25.0f64.hypot(15.0),
        };
        let at = |fx: f64, fy: f64| ((fx - 0.5) * 50.0, (fy - 0.5) * 30.0);
        let cases: [(GradientKind, bool, f64, f64, f64); 20] = [
            (GradientKind::Linear, false, 0.045, 0.5, 0.05),
            (GradientKind::Linear, false, 0.5, 0.5, 0.50),
            (GradientKind::Cylinder, false, 0.045, 0.5, 0.14),
            (GradientKind::Cylinder, false, 0.227, 0.5, 0.65),
            (GradientKind::Cylinder, false, 0.5, 0.5, 1.00),
            (GradientKind::Cylinder, true, 0.5, 0.5, 0.00),
            (GradientKind::Spherical, false, 0.5, 0.5, 1.00),
            (GradientKind::Spherical, false, 0.5, 0.929, 0.68),
            (GradientKind::Spherical, false, 0.045, 0.5, 0.14),
            (GradientKind::Spherical, false, 0.045, 0.929, 0.00),
            (GradientKind::Hemispherical, false, 0.045, 0.929, 0.27),
            (GradientKind::Hemispherical, false, 0.5, 0.929, 0.42),
            (GradientKind::Hemispherical, false, 0.5, 0.071, 0.90),
            (GradientKind::Hemispherical, true, 0.045, 0.071, 0.28),
            (GradientKind::Curved, false, 0.045, 0.929, 0.10),
            (GradientKind::Curved, false, 0.5, 0.929, 0.20),
            (GradientKind::Curved, false, 0.5, 0.5, 0.74),
            (GradientKind::Curved, false, 0.5, 0.071, 0.98),
            (GradientKind::Curved, true, 0.5, 0.929, 0.80),
            (GradientKind::Curved, false, 0.045, 0.5, 0.66),
        ];
        for (kind, invert, fx, fy, expected) in cases {
            let (u, w) = at(fx, fy);
            let mix = frame.mix(kind, invert, 0.0, u, w);
            assert!(
                (mix - expected).abs() < 0.04,
                "{kind:?} invert {invert} at ({fx}, {fy}): {mix:.3}, BricsCAD {expected}"
            );
        }
        // Shifted: the light moves to the upper left (spherical centre at
        // (-12.5, 12.5), a shifted linear one starts a quarter of the way).
        assert!(frame.mix(GradientKind::Spherical, false, 1.0, -12.5, 12.5) > 0.99);
        assert!((frame.mix(GradientKind::Linear, false, 1.0, -25.0, 0.0) - 0.25).abs() < 1e-9);
    }

    #[test]
    fn a_gradient_box_spans_the_boundary_along_and_across_its_angle() {
        let mut hatch = HatchModel {
            entity: None,
            effective_layer: None,
            pattern_origin: None,
            render_instance: None,
            world_origin: [0.0, 0.0],
            boundary: Arc::new(vec![[0.0, 0.0], [50.0, 0.0], [50.0, 30.0], [0.0, 30.0]]),
            boundary_wcs: None,
            fill_plane: None,
            fill_plane_boundary: None,
            boundary_exterior: None,
            boundary_sources: None,
            boundary_paths: None,
            style: document::entities::HatchStyleType::Normal,
            pattern: HatchPattern::Solid,
            name: "SOLID".into(),
            color: [0.0, 0.0, 0.0, 1.0],
            aci: 0,
            line_weight_px: 1.0,
            angle_offset: 0.0,
            scale: 1.0,
            draw_depth: 0.0,
        };
        let frame = hatch.gradient_box(90.0).unwrap();
        assert!((frame.half_u - 15.0).abs() < 1e-6 && (frame.half_w - 25.0).abs() < 1e-6);
        let [x, y] = frame.local(0.0, 0.0);
        assert!((x - 25.0).abs() < 1e-6 && (y - 15.0).abs() < 1e-6);
        // Along the angle (up) and to its left (towards -x).
        let [x, y] = frame.local(15.0, 25.0);
        assert!(x.abs() < 1e-6 && (y - 30.0).abs() < 1e-6);
        hatch.boundary = Arc::new(vec![[0.0, 0.0], [50.0, 0.0]]);
        assert!(
            hatch.gradient_box(0.0).is_none(),
            "no area across the angle"
        );
    }

    #[test]
    fn the_line_fills_of_a_plot_style_run_every_way_they_name() {
        // Style code → the directions of its lines, in degrees.
        for (style, expected) in [
            (65, &[0, 90][..]),
            (66, &[0, 90]),
            (67, &[45, 135]),
            (68, &[0]),
            (69, &[135]),
            (70, &[45]),
            (72, &[90]),
        ] {
            let model = HatchModel {
                entity: None,
                effective_layer: None,
                pattern_origin: None,
                render_instance: None,
                world_origin: [0.0, 0.0],
                boundary: std::sync::Arc::new(vec![
                    [0.5, 0.5],
                    [20.5, 0.5],
                    [20.5, 20.5],
                    [0.5, 20.5],
                ]),
                boundary_wcs: None,
                fill_plane: None,
                fill_plane_boundary: None,
                boundary_exterior: None,
                boundary_sources: None,
                boundary_paths: None,
                style: document::entities::HatchStyleType::Normal,
                pattern: plot_style_fill_pattern(style).unwrap(),
                name: "SOLID".into(),
                color: [0.0, 0.0, 0.0, 1.0],
                aci: 0,
                line_weight_px: 1.0,
                angle_offset: 0.0,
                scale: 1.0,
                draw_depth: 0.0,
            };
            let mut directions: Vec<i64> = model
                .pattern_segments_for_plot()
                .iter()
                .map(|[a, b]| {
                    let angle = (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees();
                    (angle.rem_euclid(180.0).round() as i64) % 180
                })
                .collect();
            directions.sort_unstable();
            directions.dedup();
            assert_eq!(directions, expected, "fill style {style}");
        }
    }
}
