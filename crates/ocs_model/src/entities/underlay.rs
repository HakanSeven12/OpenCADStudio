// Underlay entity — PDF/DWF/DGN reference.
//
// Render: the visible outline (clip polygon, or the page frame) with a pick
//         surface over it; a cross at the insertion when the page is unknown.
// Grips:  insertion point + clip boundary vertices; an unclipped underlay's
//         page corners scale it (`corner_grips`, which needs the page).
// Props:  General → Underlay Adjust → Geometry → Misc, as the reference lists
//         a PDF underlay. Rows that need the definition (name, page, path,
//         width, height) are filled in by the Properties panel.

use crate::t;
use document::entities::{Underlay, UnderlayDisplayFlags};
use glam::DVec3;

use crate::entities::common::{center_grip, ro_prop as ro, square_grip};
use crate::entities::traits::{Grippable, PropertyEditable, Transformable};
use crate::entities::transform::EntityTransform;
use crate::entities::object::{GripApply, GripDef, PropSection, PropValue, Property};

// ── Helpers ───────────────────────────────────────────────────────────────────

pub fn v3(v: &document::types::Vector3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

/// Small cross marker at the insertion point (used when the page is unknown).
pub fn cross_wire(origin: [f64; 3], size: f64) -> Vec<[f64; 3]> {
    let [ox, oy, oz] = origin;
    vec![
        [ox - size, oy, oz],
        [ox + size, oy, oz],
        [f64::NAN; 3],
        [ox, oy - size, oz],
        [ox, oy + size, oz],
    ]
}

/// The underlay's definition, when the handle resolves to one.
pub fn definition<'a>(
    u: &Underlay,
    document: &'a document::Document,
) -> Option<&'a document::entities::UnderlayDefinition> {
    match document.objects.get(&u.definition_handle) {
        Some(document::objects::ObjectType::UnderlayDefinition(d)) => Some(d),
        _ => None,
    }
}

/// Page number of a PDF definition ("1" when unset), or the sheet (DWF) or
/// model (DGN) name (empty: the file's first).
pub fn page_of(def: &document::entities::UnderlayDefinition) -> &str {
    if def.page_name.trim().is_empty()
        && matches!(def.underlay_type, document::entities::UnderlayType::Pdf)
    {
        "1"
    } else {
        def.page_name.trim()
    }
}

/// The referenced page (PDF, page inches from its lower-left corner) or
/// sheet / model (DWF, DGN, in its own units about its origin) as min x,
/// min y, max x, max y in underlay units, when it can be read.
pub fn definition_rect(def: &document::entities::UnderlayDefinition) -> Option<[f64; 4]> {
    match def.underlay_type {
        document::entities::UnderlayType::Pdf => {
            crate::media::pdf_source::page_size_inches(&def.file_path, page_of(def))
                .map(|(w, h)| [0.0, 0.0, w, h])
        }
        kind => crate::media::vector::sheet(kind, &def.file_path, page_of(def))
            .map(|sheet| sheet.rect),
    }
}

/// The underlay's page rectangle (see [`definition_rect`]).
pub fn page_rect(u: &Underlay, document: &document::Document) -> Option<[f64; 4]> {
    definition_rect(definition(u, document)?)
}

/// The name a definition shows: its own name, or "<file> - <page>" as the
/// reference names a PDF definition.
pub fn definition_display_name(def: &document::entities::UnderlayDefinition) -> String {
    if !def.name.trim().is_empty() {
        return def.name.clone();
    }
    let stem = std::path::Path::new(&def.file_path.replace('\\', "/"))
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{stem} - {}", page_of(def))
}

/// A stored path as the platform writes it (backslashes on Windows).
pub fn display_path(path: &str) -> String {
    if cfg!(windows) {
        path.replace('/', "\\")
    } else {
        path.to_string()
    }
}

/// Clip polygon in underlay units (page inches). Two stored vertices are the
/// opposite corners of a rectangle.
pub fn clip_polygon_local(u: &Underlay) -> Vec<[f64; 2]> {
    let v = &u.clip_boundary_vertices;
    if v.len() == 2 {
        let (a, b) = (&v[0], &v[1]);
        return vec![[a.x, a.y], [b.x, a.y], [b.x, b.y], [a.x, b.y]];
    }
    v.iter().map(|p| [p.x, p.y]).collect()
}

/// Underlay units → world, through scale, rotation and insertion.
pub fn local_to_world(u: &Underlay, p: [f64; 2]) -> [f64; 3] {
    let (c, s) = (u.rotation.cos(), u.rotation.sin());
    let x = p[0] * u.x_scale;
    let y = p[1] * u.y_scale;
    let o = &u.insertion_point;
    [o.x + x * c - y * s, o.y + x * s + y * c, o.z]
}

/// Whether a clip boundary limits what is shown.
pub fn is_clipped(u: &Underlay) -> bool {
    u.flags.contains(UnderlayDisplayFlags::CLIPPING) && clip_polygon_local(u).len() >= 3
}

/// Page frame in world space (CCW from the insertion).
pub fn page_quad(u: &Underlay, document: &document::Document) -> Option<[[f64; 3]; 4]> {
    let [x0, y0, x1, y1] = page_rect(u, document)?;
    Some([
        local_to_world(u, [x0, y0]),
        local_to_world(u, [x1, y0]),
        local_to_world(u, [x1, y1]),
        local_to_world(u, [x0, y1]),
    ])
}

/// First id of the page-corner grips: corner `k` of [`page_quad`] is
/// `CORNER_GRIP_BASE + k`, clear of the clip-vertex ids after the insertion.
pub const CORNER_GRIP_BASE: usize = 1 << 22;

/// The page corners of an unclipped underlay as grips, each scaling it about
/// the opposite corner with its aspect kept, as an image's corners do. A
/// corner on the insertion point is left to the insertion grip. Empty when
/// the page is unknown or a clip boundary shows (its vertices are the grips).
pub fn corner_grips(u: &Underlay, document: &document::Document) -> Vec<GripDef> {
    if is_clipped(u) {
        return Vec::new();
    }
    let Some(quad) = page_quad(u, document) else {
        return Vec::new();
    };
    let origin = DVec3::from(v3(&u.insertion_point));
    quad.iter()
        .enumerate()
        .map(|(k, p)| (k, DVec3::from(*p)))
        .filter(|(_, p)| p.distance(origin) > 1e-9 * (1.0 + origin.length()))
        .map(|(k, p)| center_grip(CORNER_GRIP_BASE + k, p))
        .collect()
}

/// Apply corner grip `grip_id` of [`corner_grips`] to `u`, whose page frame
/// is `quad`: the scale is the dragged point's projection on the diagonal
/// from the opposite corner. `false` when `grip_id` is not a corner grip.
pub fn apply_corner_grip(
    u: &mut Underlay,
    quad: [[f64; 3]; 4],
    grip_id: usize,
    apply: GripApply,
) -> bool {
    let Some(k) = grip_id.checked_sub(CORNER_GRIP_BASE).filter(|k| *k < 4) else {
        return false;
    };
    let current = DVec3::from(quad[k]);
    let anchor = DVec3::from(quad[(k + 2) % 4]);
    let target = match apply {
        GripApply::Translate(delta) => current + delta,
        GripApply::Absolute(point) => point,
    };
    let diagonal = current - anchor;
    let length2 = diagonal.length_squared();
    if length2 <= f64::EPSILON {
        return true;
    }
    let scale = (target - anchor).dot(diagonal) / length2;
    if !scale.is_finite() || scale <= 1e-9 {
        return true;
    }
    let moved = anchor + (DVec3::from(v3(&u.insertion_point)) - anchor) * scale;
    u.insertion_point.x = moved.x;
    u.insertion_point.y = moved.y;
    u.insertion_point.z = moved.z;
    u.x_scale *= scale;
    u.y_scale *= scale;
    u.z_scale *= scale;
    true
}

/// Local-space extent of what is shown: the clip polygon's box when clipped
/// to its inside, else the page.
pub fn shown_local_extent(u: &Underlay, document: &document::Document) -> Option<(f64, f64)> {
    if is_clipped(u) && !u.clip_inverted {
        let clip = clip_polygon_local(u);
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in &clip {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        }
        return Some((hi[0] - lo[0], hi[1] - lo[1]));
    }
    page_rect(u, document).map(|r| (r[2] - r[0], r[3] - r[1]))
}

/// Width and height the Properties panel shows: the shown extent times the
/// scale (the clip's size once clipped, as the reference reports it).
pub fn shown_size(u: &Underlay, document: &document::Document) -> Option<(f64, f64)> {
    shown_local_extent(u, document).map(|(w, h)| (w * u.x_scale.abs(), h * u.y_scale.abs()))
}

/// World bounds of the underlay: the clip polygon when clipped to its
/// inside, else the page frame. `None` when the page is unknown.
pub fn world_bounds(
    u: &Underlay,
    document: &document::Document,
) -> Option<([f64; 3], [f64; 3])> {
    let outline: Vec<[f64; 3]> = if is_clipped(u) && !u.clip_inverted {
        clip_polygon_local(u)
            .into_iter()
            .map(|p| local_to_world(u, p))
            .collect()
    } else {
        page_quad(u, document)?.to_vec()
    };
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in outline {
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    Some((min, max))
}

/// A number as the reference Properties palette shows underlay values: up to
/// four decimals, trailing zeros dropped.
pub fn plain_number(value: f64) -> String {
    let text = format!("{value:.4}");
    let text = text.trim_end_matches('0').trim_end_matches('.').to_string();
    if text == "-0" {
        "0".to_string()
    } else {
        text
    }
}

pub fn number_row(label: &str, field: &'static str, value: f64) -> Property {
    Property {
        label: label.into(),
        field,
        value: PropValue::EditText(plain_number(value)),
    }
}

pub fn yes_no(label: &str, field: &'static str, flag: bool) -> Property {
    Property {
        label: label.into(),
        field,
        value: PropValue::Choice {
            selected: if flag { t!("Yes") } else { t!("No") }.into_owned(),
            options: vec![t!("Yes").into_owned(), t!("No").into_owned()],
        },
    }
}

/// A Yes/No list value (localized label, the English word, or a toggle).
pub fn parse_flag(value: &str, current: bool) -> bool {
    let v = value.trim();
    if v == "toggle" {
        return !current;
    }
    v == t!("Yes").as_ref() || v.eq_ignore_ascii_case("yes") || v.eq_ignore_ascii_case("true")
}

/// Checks a value typed into an underlay row before it is written. The
/// messages are the reference's.
pub fn validate_property(field: &str, value: &str) -> Result<(), &'static str> {
    // A size is a length; contrast, fade, brightness and a scale have no unit.
    let number = || {
        let kind = if matches!(field, "ul_width" | "ul_height") {
            crate::entities::common::PropKind::Length
        } else {
            crate::entities::common::PropKind::Factor
        };
        crate::entities::common::parse_prop(value, kind)
    };
    match field {
        // A raster image's Image Adjust rows take the same range.
        "ul_contrast" | "ul_fade" | "ri_bright" | "ri_contrast" | "ri_fade" => match number() {
            Some(v) if (0.0..=100.0).contains(&v) && v.fract() == 0.0 => Ok(()),
            _ => Err("Value must be an integer between 0 and 100"),
        },
        "ul_scale" | "ul_width" | "ul_height" => match number() {
            Some(v) if v > 0.0 => Ok(()),
            _ => Err("Value must be positive and nonzero."),
        },
        _ => Ok(()),
    }
}

/// Turns a Width / Height write into the scale that produces it, since the
/// size itself is the page (or clip) size times the scale.
pub fn size_to_scale(
    u: &Underlay,
    document: &document::Document,
    field: &str,
    value: &str,
) -> Option<String> {
    let v = crate::entities::common::parse_prop(value, crate::entities::common::PropKind::Length)?;
    let (w, h) = shown_local_extent(u, document)?;
    let base = match field {
        "ul_width" => w,
        "ul_height" => h,
        _ => return None,
    };
    (base > 0.0).then(|| (v / base).to_string())
}

// ── RenderConvertible ──────────────────────────────────────────────────────────

// ── Grippable ─────────────────────────────────────────────────────────────────

impl Grippable for Underlay {
    fn grips(&self) -> Vec<GripDef> {
        let origin = glam::DVec3::new(
            self.insertion_point.x,
            self.insertion_point.y,
            self.insertion_point.z,
        );
        let mut grips = vec![square_grip(0, origin)];

        if !self.clip_boundary_vertices.is_empty() {
            let world_verts = self.world_clip_boundary();
            for (i, v) in world_verts.iter().enumerate() {
                grips.push(center_grip(i + 1, glam::DVec3::new(v.x, v.y, v.z)));
            }
        }

        grips
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        if grip_id == 0 {
            // Insertion point grip.
            crate::entities::dimension::apply_to_v3(&mut self.insertion_point, &apply);
        } else {
            // Clip boundary vertex grip (grip_id = vertex_index + 1).
            let idx = grip_id - 1;
            if idx >= self.clip_boundary_vertices.len() {
                return;
            }
            // Clip boundary vertices are in local (underlay) space: undo the
            // turn, then the scale, which is negative on a mirrored page.
            let (sin_r, cos_r) = self.rotation.sin_cos();
            let scale = |s: f64| if s.abs() > 1e-10 { s } else { 1e-10 };
            let (sx, sy) = (scale(self.x_scale), scale(self.y_scale));
            let to_local = |x: f64, y: f64| {
                (
                    (x * cos_r + y * sin_r) / sx,
                    (-x * sin_r + y * cos_r) / sy,
                )
            };
            let vertex = &self.clip_boundary_vertices[idx];
            let (x, y) = match apply {
                GripApply::Absolute(p) => {
                    to_local(p.x - self.insertion_point.x, p.y - self.insertion_point.y)
                }
                GripApply::Translate(d) => {
                    let (x, y) = to_local(d.x, d.y);
                    (vertex.x + x, vertex.y + y)
                }
            };
            self.clip_boundary_vertices[idx].x = x;
            self.clip_boundary_vertices[idx].y = y;
        }
    }
}

// ── PropertyEditable ──────────────────────────────────────────────────────────

impl PropertyEditable for Underlay {
    fn geometry_properties(&self, _text_style_names: &[String]) -> Vec<PropSection> {
        let show = self.flags.contains(UnderlayDisplayFlags::ON);
        let clipping = self.flags.contains(UnderlayDisplayFlags::CLIPPING);
        let monochrome = self.flags.contains(UnderlayDisplayFlags::MONOCHROME);
        let adjust_bg = self
            .flags
            .contains(UnderlayDisplayFlags::ADJUST_FOR_BACKGROUND);

        vec![
            PropSection {
                title: t!("Underlay Adjust").into_owned(),
                props: vec![
                    number_row(t!("Contrast").as_ref(), "ul_contrast", self.contrast as f64),
                    number_row(t!("Fade").as_ref(), "ul_fade", self.fade as f64),
                    yes_no(t!("Monochrome").as_ref(), "ul_mono", monochrome),
                    yes_no(
                        t!("Adjust colors for background").as_ref(),
                        "ul_adjust_bg",
                        adjust_bg,
                    ),
                ],
            },
            PropSection {
                title: t!("Geometry").into_owned(),
                props: vec![
                    number_row(t!("Position X").as_ref(), "ul_ix", self.insertion_point.x),
                    number_row(t!("Position Y").as_ref(), "ul_iy", self.insertion_point.y),
                    number_row(t!("Position Z").as_ref(), "ul_iz", self.insertion_point.z),
                    number_row(
                        t!("Rotation").as_ref(),
                        "ul_rot",
                        self.rotation.to_degrees(),
                    ),
                    // Filled from the page size by the Properties panel.
                    number_row(t!("Width").as_ref(), "ul_width", 0.0),
                    number_row(t!("Height").as_ref(), "ul_height", 0.0),
                    number_row(t!("Scale").as_ref(), "ul_scale", self.x_scale),
                ],
            },
            PropSection {
                title: t!("Misc").into_owned(),
                props: vec![
                    // Name, page and path live on the UnderlayDefinition and
                    // are filled in by the Properties panel.
                    ro(t!("Name").as_ref(), "ul_name", String::new()),
                    ro(t!("Page number").as_ref(), "ul_page", String::new()),
                    ro(t!("Saved Path").as_ref(), "ul_path", String::new()),
                    yes_no(t!("Show underlay").as_ref(), "ul_on", show),
                    yes_no(t!("Show clipped").as_ref(), "ul_clip", clipping),
                    ro(
                        t!("Layer display overrides").as_ref(),
                        "ul_layers",
                        if crate::entities::underlay::hidden_layers(self).is_empty() {
                            t!("None").into_owned()
                        } else {
                            t!("Applied").into_owned()
                        },
                    ),
                ],
            },
        ]
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        match field {
            "ul_mono" => {
                let on = parse_flag(value, self.flags.contains(UnderlayDisplayFlags::MONOCHROME));
                self.set_monochrome(on);
                return;
            }
            "ul_adjust_bg" => {
                let on = parse_flag(
                    value,
                    self.flags
                        .contains(UnderlayDisplayFlags::ADJUST_FOR_BACKGROUND),
                );
                self.flags
                    .set(UnderlayDisplayFlags::ADJUST_FOR_BACKGROUND, on);
                return;
            }
            "ul_on" => {
                let on = parse_flag(value, self.flags.contains(UnderlayDisplayFlags::ON));
                self.set_on(on);
                return;
            }
            "ul_clip" => {
                let on = parse_flag(value, self.flags.contains(UnderlayDisplayFlags::CLIPPING));
                self.flags.set(UnderlayDisplayFlags::CLIPPING, on);
                return;
            }
            _ => {}
        }
        if validate_property(field, value).is_err() {
            return;
        }
        let kind = match field {
            "ul_scale" | "ul_contrast" | "ul_fade" => crate::entities::common::PropKind::Factor,
            "ul_rot" => crate::entities::common::PropKind::Angle,
            _ => crate::entities::common::PropKind::Length,
        };
        let Some(v) = crate::entities::common::parse_prop(value, kind) else {
            return;
        };
        match field {
            "ul_ix" => self.insertion_point.x = v,
            "ul_iy" => self.insertion_point.y = v,
            "ul_iz" => self.insertion_point.z = v,
            "ul_scale" => self.set_scale(v),
            "ul_rot" => self.rotation = v.to_radians(),
            "ul_contrast" => self.set_contrast(v as u8),
            "ul_fade" => self.set_fade(v as u8),
            _ => {}
        }
    }
}

/// Move `u` by `transform`. The library's transform keeps one scale for both
/// directions and never flips the page; its mirror takes any transform and
/// gives each direction its own scale, with its sign. A page turned over is
/// written as a flipped one that faces up, which looks the same: the page is
/// drawn by its turn and scales, not by its normal.
pub fn place(u: &mut Underlay, transform: &document::types::Transform) {
    document::Entity::apply_mirror(u, transform);
    if u.normal.z < -1.0 + 1e-9 {
        u.normal = document::types::Vector3::UNIT_Z;
        u.rotation = std::f64::consts::PI - u.rotation;
        u.y_scale = -u.y_scale;
    }
}

// ── Transformable ─────────────────────────────────────────────────────────────

impl Transformable for Underlay {
    fn apply_transform(&mut self, t: &EntityTransform) {
        use crate::entities::transform::reflect_xy_point;
        match t {
            EntityTransform::Translate(d) => {
                self.insertion_point.x += d.x;
                self.insertion_point.y += d.y;
                self.insertion_point.z += d.z;
            }
            EntityTransform::Mirror {
                p1,
                p2,
                working_normal,
            } => {
                if !working_normal
                    .normalize_or(DVec3::Z)
                    .abs_diff_eq(DVec3::Z, 1e-10)
                {
                    document::Entity::apply_mirror(
                        self,
                        &crate::entities::transform::reflection_about_working_line(
                            *p1,
                            *p2,
                            *working_normal,
                        ),
                    );
                    return;
                }
                reflect_xy_point(
                    &mut self.insertion_point.x,
                    &mut self.insertion_point.y,
                    *p1,
                    *p2,
                );
                // Reflect rotation angle.
                let dx = p2.x - p1.x;
                let dy = p2.y - p1.y;
                let axis_angle = dy.atan2(dx);
                self.rotation = 2.0 * axis_angle - self.rotation;
                // The turn alone is no reflection: the page is flipped too.
                self.y_scale = -self.y_scale;
            }
            EntityTransform::Scale { center, factor } => {
                let bx = center.x;
                let by = center.y;
                let bz = center.z;
                let f = *factor;
                self.insertion_point.x = bx + (self.insertion_point.x - bx) * f;
                self.insertion_point.y = by + (self.insertion_point.y - by) * f;
                self.insertion_point.z = bz + (self.insertion_point.z - bz) * f;
                self.x_scale *= f;
                self.y_scale *= f;
                self.z_scale *= f;
            }
            EntityTransform::Rotate {
                center,
                axis,
                angle_rad,
            } => {
                if !axis.normalize_or(DVec3::Z).abs_diff_eq(DVec3::Z, 1e-10) {
                    crate::entities::transform::apply_standard_transform(
                        self, *center, *axis, *angle_rad,
                    );
                    return;
                }
                let bx = center.x;
                let by = center.y;
                let a = *angle_rad;
                let cos_a = a.cos();
                let sin_a = a.sin();
                let dx = self.insertion_point.x - bx;
                let dy = self.insertion_point.y - by;
                self.insertion_point.x = bx + dx * cos_a - dy * sin_a;
                self.insertion_point.y = by + dx * sin_a + dy * cos_a;
                self.rotation += a;
            }
            EntityTransform::Affine(transform) => place(self, transform),
        }
    }
}

/// Layer names an underlay has switched off: the strings of its
/// `AdeskUnderlayLayerOverrideData` extended data, as the reference stores
/// them.
pub const LAYER_OVERRIDE_APP: &str = "AdeskUnderlayLayerOverrideData";

/// The first string of a DGN underlay's layer overrides, before the names.
pub const DGN_OVERRIDE_PLACEHOLDER: &str = "???DGN_Placeholder???";

pub fn hidden_layers(u: &document::entities::Underlay) -> Vec<String> {
    u.common
        .extended_data
        .records()
        .iter()
        .filter(|r| r.application_name.eq_ignore_ascii_case(LAYER_OVERRIDE_APP))
        .flat_map(|r| r.values.iter())
        .filter_map(|v| match v {
            document::xdata::XDataValue::String(s) if s != DGN_OVERRIDE_PLACEHOLDER => {
                Some(s.clone())
            }
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::types::{Vector2, Vector3};

    fn clipped() -> Underlay {
        let mut underlay = Underlay::pdf();
        underlay.insertion_point = Vector3::new(2.0, 3.0, 0.0);
        underlay.rotation = 0.4;
        (underlay.x_scale, underlay.y_scale) = (2.0, 3.0);
        underlay.clip_boundary_vertices = vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(8.0, 0.0),
            Vector2::new(5.0, 6.0),
        ];
        underlay
    }

    fn near(a: [f64; 3], b: [f64; 3]) {
        assert!(DVec3::from(a).distance(DVec3::from(b)) < 1e-9, "{a:?} {b:?}");
    }

    #[test]
    fn a_mirrored_underlay_shows_its_page_reflected() {
        let source = clipped();
        let (p1, p2) = (DVec3::new(1.0, 0.0, 0.0), DVec3::new(1.0, 5.0, 0.0));
        let mut by_line = source.clone();
        by_line.apply_transform(&EntityTransform::Mirror {
            p1,
            p2,
            working_normal: DVec3::Z,
        });
        let mut by_matrix = source.clone();
        by_matrix.apply_transform(&EntityTransform::Affine(
            crate::entities::transform::reflection_about_working_line(p1, p2, DVec3::Z),
        ));
        for corner in [[0.0, 0.0], [8.0, 0.0], [5.0, 6.0]] {
            let [x, y, z] = local_to_world(&source, corner);
            near(local_to_world(&by_line, corner), [2.0 - x, y, z]);
            near(local_to_world(&by_matrix, corner), [2.0 - x, y, z]);
        }
    }

    #[test]
    fn a_clip_grip_follows_the_cursor_on_a_mirrored_underlay() {
        let mut underlay = clipped();
        underlay.y_scale = -3.0;
        let target = DVec3::new(-4.0, 7.0, 0.0);
        underlay.apply_grip(3, GripApply::Absolute(target));
        let at = |u: &Underlay| {
            let v = &u.clip_boundary_vertices[2];
            local_to_world(u, [v.x, v.y])
        };
        near(at(&underlay), target.into());
        let step = DVec3::new(1.5, -2.5, 0.0);
        underlay.apply_grip(3, GripApply::Translate(step));
        near(at(&underlay), (target + step).into());
    }
}
