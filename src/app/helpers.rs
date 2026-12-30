pub(super) use crate::entities::coord_parse::{parse_coord, CoordKind};
pub(super) use crate::entities::ucs_xform::UcsXform;
use document::tables::Ucs;

// ── UCS ↔ WCS transforms (thin wrappers over `UcsXform`) ────────────────────

/// Rotate a UCS-local offset into WCS without applying the origin
/// translation — used for relative coordinate entry, where only the
/// axis orientation matters, not the UCS origin.
pub(super) fn ucs_rotate_vec(offset: glam::DVec3, ucs: &Ucs) -> glam::DVec3 {
    UcsXform::from_ucs(ucs).vec_to_wcs(offset)
}

/// Convert a point from UCS local coordinates to WCS.
pub(super) fn ucs_to_wcs(pt: glam::DVec3, ucs: &Ucs) -> glam::DVec3 {
    UcsXform::from_ucs(ucs).to_wcs(pt)
}

/// Return the normalised Z axis of a UCS (cross product of X and Y axes).
pub(super) fn ucs_z_axis(ucs: &Ucs) -> glam::DVec3 {
    UcsXform::from_ucs(ucs).axes().3
}

/// Build a UCS whose Z axis is `normal`, anchored at `origin`.
///
/// X and Y come from the arbitrary-axis algorithm in
/// [`crate::scene::view::transform::ocs_axes`], the same frame entities get
/// from their extrusion direction, so the same face always yields the same X
/// axis. Returns `None` when `normal` is degenerate and defines no plane.
pub(super) fn ucs_from_normal(origin: glam::DVec3, normal: glam::DVec3) -> Option<Ucs> {
    let z = normal.normalize_or_zero();
    if z.length_squared() < 1e-12 {
        return None;
    }
    let ((xx, xy, xz), (yx, yy, yz)) = crate::scene::view::transform::ocs_axes((z.x, z.y, z.z));
    let mut ucs = Ucs::new("*ACTIVE*");
    ucs.origin = document::types::Vector3::new(origin.x, origin.y, origin.z);
    ucs.x_axis = document::types::Vector3::new(xx, xy, xz);
    ucs.y_axis = document::types::Vector3::new(yx, yy, yz);
    Some(ucs)
}

/// Turn a UCS by `angle` radians around its own X, Y or Z axis.
pub(super) fn turn_ucs(ucs: &mut Ucs, around: &str, angle: f64) {
    let vector = |v: document::types::Vector3| glam::DVec3::new(v.x, v.y, v.z);
    let (x, y) = (vector(ucs.x_axis), vector(ucs.y_axis));
    let around = match around {
        "X" => x,
        "Y" => y,
        _ => ucs_z_axis(ucs),
    };
    let turn = glam::DQuat::from_axis_angle(around.normalize_or(glam::DVec3::Z), angle);
    // A quarter turn leaves no 1e-17 beside the axis it lands on.
    let axis = |v: glam::DVec3| {
        let [x, y, z] = (turn * v).to_array().map(|c| if c.abs() < 1.0e-15 { 0.0 } else { c });
        document::types::Vector3::new(x, y, z)
    };
    ucs.x_axis = axis(x);
    ucs.y_axis = axis(y);
}

// ── Drawing constraint helpers ─────────────────────────────────────────────

/// The two live drafting directions in degrees inside the active UCS plane.
pub(super) fn drafting_angles(
    isometric: bool,
    iso_plane: super::settings::IsoPlane,
    snap_angle_deg: f32,
) -> [f64; 2] {
    let base = if isometric {
        iso_plane.angles()
    } else {
        [0.0, 90.0]
    };
    base.map(|angle| angle + snap_angle_deg as f64)
}

/// Convert the live drafting directions into world-space axes.
pub(super) fn drafting_axes(
    x: glam::DVec3,
    y: glam::DVec3,
    z: glam::DVec3,
    isometric: bool,
    iso_plane: super::settings::IsoPlane,
    snap_angle_deg: f32,
) -> (glam::DVec3, glam::DVec3, glam::DVec3) {
    let [a, b] = drafting_angles(isometric, iso_plane, snap_angle_deg);
    let direction = |degrees: f64| {
        let radians = degrees.to_radians();
        (x * radians.cos() + y * radians.sin()).normalize_or(x)
    };
    (direction(a), direction(b), z.normalize_or(x.cross(y)))
}

/// Constrain `pt` to the nearest live drafting direction from `base`.
pub(super) fn drafting_constrain(
    pt: glam::DVec3,
    base: glam::DVec3,
    xf: &UcsXform,
    isometric: bool,
    iso_plane: super::settings::IsoPlane,
    snap_angle_deg: f32,
) -> glam::DVec3 {
    let p = xf.to_ucs(pt);
    let b = xf.to_ucs(base);
    let delta = glam::DVec2::new(p.x - b.x, p.y - b.y);
    let [a, c] = drafting_angles(isometric, iso_plane, snap_angle_deg).map(|degrees| {
        let radians = degrees.to_radians();
        glam::DVec2::new(radians.cos(), radians.sin())
    });
    let direction = if delta.dot(a).abs() >= delta.dot(c).abs() {
        a
    } else {
        c
    };
    let projected = direction * delta.dot(direction);
    let c = glam::DVec3::new(b.x + projected.x, b.y + projected.y, p.z);
    xf.to_wcs(c)
}

/// Constrain `pt` to the nearest polar angle multiple from `base`, measured in
/// the active UCS plane (identity `xf` = world XY, Z-up). The point goes
/// straight onto the ray, as ortho takes it onto its axis: a grid point one
/// row off a horizontal ray keeps its X, where turning it about `base` would
/// carry its distance from `base` onto the ray (#4938). `start` is the
/// angle in radians the steps are counted from.
pub(super) fn polar_constrain(
    pt: glam::DVec3,
    base: glam::DVec3,
    step_deg: f32,
    start: f64,
    xf: &UcsXform,
) -> glam::DVec3 {
    let p = xf.to_ucs(pt);
    let b = xf.to_ucs(base);
    let dx = p.x - b.x;
    let dy = p.y - b.y;
    if dx.hypot(dy) < 1e-6 {
        return pt;
    }
    let step = (step_deg as f64).to_radians();
    let angle = dy.atan2(dx);
    let snapped = ((angle - start) / step).round() * step + start;
    let (sin, cos) = snapped.sin_cos();
    let along = dx * cos + dy * sin;
    xf.to_wcs(glam::DVec3::new(b.x + along * cos, b.y + along * sin, p.z))
}

/// The dotted polar tracking guide through `base`, shown while `point` sits
/// on one of its rays: worked in f64 in the active UCS plane, so the guide
/// runs through the base point at the snapped angle on large-coordinate
/// drawings too (f32 rounded both, #3963).
pub(super) fn polar_guide(
    base: glam::DVec3,
    point: glam::DVec3,
    step_deg: f32,
    start: f64,
    xf: &UcsXform,
) -> Option<crate::scene::WireModel> {
    let delta = xf.to_ucs(point) - xf.to_ucs(base);
    let step = (step_deg as f64).to_radians();
    if step <= 1e-6 || delta.truncate().length() <= 1e-9 {
        return None;
    }
    let angle = delta.y.atan2(delta.x);
    let snapped = ((angle - start) / step).round() * step + start;
    if (snapped - angle).abs() >= 1e-6 {
        return None;
    }
    let dir = xf.vec_to_wcs(glam::DVec3::new(snapped.cos(), snapped.sin(), 0.0)) * 1e5;
    let (from, to) = (base - dir, base + dir);
    let mut guide = crate::scene::WireModel::solid_f64(
        "__polar_guide__".into(),
        vec![from.to_array(), to.to_array()],
        [0.2, 0.7, 0.9, 0.6],
        false,
    );
    guide.set_dash_pattern(0.8, [0.5, -0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    guide.aabb = crate::scene::WireModel::UNBOUNDED_AABB;
    guide.plinegen = true;
    Some(guide)
}

/// Return the polar-constrained point while its ray is engaged.
pub(super) fn polar_constrain_if_near(
    pt: glam::DVec3,
    base: glam::DVec3,
    step_deg: f32,
    start: f64,
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    bounds: iced::Rectangle,
    tol_px: f32,
    xf: &UcsXform,
) -> Option<glam::DVec3> {
    let snapped = polar_constrain(pt, base, step_deg, start, xf);
    let to_screen =
        |w: glam::DVec3| crate::scene::view::projection::project_screen(view_rot, eye, bounds, w);
    // Behind the eye, screen distance says nothing about how close the
    // constrained point is to the cursor: leave the constraint disengaged.
    let (Some(cursor), Some(candidate)) = (to_screen(pt), to_screen(snapped)) else {
        return None;
    };
    (((cursor.x - candidate.x).powi(2) + (cursor.y - candidate.y).powi(2)).sqrt() <= tol_px)
        .then_some(snapped)
}

/// Hard axis lock (#312): the locked ray's direction — the nearest polar
/// increment (or ortho axis) from `base` toward `cursor`, in the active UCS
/// plane. `None` when the cursor sits on the base point.
pub(super) fn axis_lock_capture(
    cursor: glam::DVec3,
    base: glam::DVec3,
    polar: bool,
    step_deg: f32,
    start: Option<f64>,
    xf: &UcsXform,
    isometric: bool,
    iso_plane: super::settings::IsoPlane,
    snap_angle_deg: f32,
) -> Option<glam::DVec3> {
    let p = xf.to_ucs(cursor);
    let b = xf.to_ucs(base);
    let dx = p.x - b.x;
    let dy = p.y - b.y;
    if dx.hypot(dy) < 1e-9 {
        return None;
    }
    let ang = if polar {
        let base = start.unwrap_or_else(|| (snap_angle_deg as f64).to_radians());
        let step = (step_deg as f64).to_radians();
        ((dy.atan2(dx) - base) / step).round() * step + base
    } else {
        let delta = glam::DVec2::new(dx, dy);
        let [a, b] = drafting_angles(isometric, iso_plane, snap_angle_deg).map(|degrees| {
            let radians = degrees.to_radians();
            glam::DVec2::new(radians.cos(), radians.sin())
        });
        let direction = if delta.dot(a).abs() >= delta.dot(b).abs() {
            a
        } else {
            b
        };
        let direction = if delta.dot(direction) < 0.0 {
            -direction
        } else {
            direction
        };
        direction.y.atan2(direction.x)
    };
    let dir_ucs = glam::DVec3::new(ang.cos(), ang.sin(), 0.0);
    let dir = xf.to_wcs(b + dir_ucs) - xf.to_wcs(b);
    (dir.length_squared() > 1e-12).then(|| dir.normalize())
}

/// Project `pt` onto the locked ray through `base` — the hard lock applies to
/// EVERYTHING, including an osnap hit, so a snap far off-axis contributes only
/// its along-axis component (#312).
pub(super) fn axis_lock_apply(pt: glam::DVec3, base: glam::DVec3, dir: glam::DVec3) -> glam::DVec3 {
    base + dir * (pt - base).dot(dir)
}

// ── Clipboard / selection helpers ──────────────────────────────────────────

pub(crate) use crate::scene::bounds::{
    block_definition_bounds, entities_lower_left_by_bbox, entities_lower_left_in_ucs, insert_world_bounds,
};

/// Generate the next available auto group name ("*A1", "*A2", …).
pub(super) fn next_group_auto_name(scene: &crate::scene::Scene) -> String {
    let existing: rustc_hash::FxHashSet<String> = scene.session.groups().map(|g| g.name.clone()).collect();
    for n in 1..=9999 {
        let name = format!("*A{n}");
        if !existing.contains(&name) {
            return name;
        }
    }
    "*A".to_string()
}

// ── Entity type labels ─────────────────────────────────────────────────────

pub(super) fn entity_type_label(entity: &document::EntityType) -> String {
    crate::t!(crate::entities::names::ui_name_or_class(entity)).into_owned()
}

pub(super) fn entity_type_key(entity: &document::EntityType) -> String {
    use document::EntityType::*;
    match entity {
        Point(_) => "point",
        Line(_) => "line",
        Circle(_) => "circle",
        Arc(_) => "arc",
        Ellipse(_) => "ellipse",
        Spline(_) => "spline",
        Helix(_) => "helix",
        LwPolyline(_) | Polyline(_) => "pline",
        Polyline2D(_) => "pline2d",
        Polyline3D(_) => "pline3d",
        PolyfaceMesh(_) => "polyface",
        PolygonMesh(_) => "polymesh",
        Text(_) => "text",
        MText(_) => "mtext",
        Dimension(_) => "dimension",
        Leader(_) => "leader",
        MultiLeader(_) => "multileader",
        Tolerance(_) => "tolerance",
        Insert(_) => "insert",
        Block(_) => "block",
        BlockEnd(_) => "blockend",
        Hatch(_) => "hatch",
        Solid(_) => "solid",
        Face3D(_) => "face3d",
        Solid3D(_) => "solid3d",
        Region(_) => "region",
        Body(_) => "body",
        Surface(_) => "surface",
        Mesh(_) => "mesh",
        Ray(_) => "ray",
        XLine(_) => "xline",
        MLine(_) => "mline",
        Viewport(_) => "viewport",
        RasterImage(_) => "rasterimage",
        Wipeout(_) => "wipeout",
        Underlay(_) => "underlay",
        Shape(_) => "shape",
        Table(_) => "table",
        AttributeDefinition(_) => "attdef",
        AttributeEntity(_) => "attrib",
        Ole2Frame(_) => "ole2frame",
        Light(_) => "light",
        SectionSymbol(_) => "sectionsymbol",
        ViewBorder(_) => "viewborder",
        Extended(entity) => return entity.class_name().to_ascii_lowercase(),
        Seqend(_) => "seqend",
        Unknown(_) => "unknown",
    }
    .to_string()
}

pub(super) fn title_case_word(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => {
            let mut out = first.to_uppercase().collect::<String>();
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

// ── Window icon ────────────────────────────────────────────────────────────

/// The window icon, scaled from the same picture every build target draws
/// its app icon from (`assets/app-icon.png`). Returns 32×32 RGBA; a picture
/// that cannot be read leaves the window with the platform default.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn build_window_icon() -> Option<Vec<u8>> {
    const W: u32 = 32;
    static ICON: &[u8] = include_bytes!("../../assets/app-icon.png");
    let icon = image::load_from_memory(ICON).ok()?;
    Some(icon.resize_exact(W, W, image::imageops::FilterType::Lanczos3).to_rgba8().into_raw())
}

#[cfg(test)]
mod ucs_from_normal_tests {
    use super::ucs_from_normal;
    use glam::DVec3;

    fn axes(ucs: &document::tables::Ucs) -> (DVec3, DVec3, DVec3) {
        let x = DVec3::new(ucs.x_axis.x, ucs.x_axis.y, ucs.x_axis.z);
        let y = DVec3::new(ucs.y_axis.x, ucs.y_axis.y, ucs.y_axis.z);
        (x, y, x.cross(y))
    }

    /// The contract `UCS FACE` depends on: the plane's Z is the face normal it
    /// was handed. If this drifts, sketches tilt off the face they were
    /// started on.
    #[test]
    fn z_axis_is_the_supplied_normal() {
        for normal in [
            DVec3::Z,
            DVec3::NEG_Z,
            DVec3::X,
            DVec3::Y,
            DVec3::new(1.0, 2.0, 3.0).normalize(),
        ] {
            let ucs = ucs_from_normal(DVec3::ZERO, normal).expect("a normal defines a plane");
            let (_, _, z) = axes(&ucs);
            assert!(
                (z - normal).length() < 1e-9,
                "expected Z {normal:?}, got {z:?}"
            );
        }
    }

    /// Right-handed and unit length, or every coordinate read off the plane is
    /// skewed.
    #[test]
    fn axes_are_orthonormal() {
        for normal in [DVec3::Z, DVec3::new(-2.0, 0.5, 1.0).normalize()] {
            let ucs = ucs_from_normal(DVec3::ZERO, normal).unwrap();
            let (x, y, z) = axes(&ucs);
            for (name, axis) in [("X", x), ("Y", y), ("Z", z)] {
                assert!((axis.length() - 1.0).abs() < 1e-9, "{name} is not unit");
            }
            assert!(x.dot(y).abs() < 1e-9, "X and Y are not perpendicular");
            assert!(x.dot(z).abs() < 1e-9, "X and Z are not perpendicular");
        }
    }

    /// The 1/64 branch exists so a normal along world Z does not cross-product
    /// with itself. Both sides of that branch must still produce a usable
    /// plane.
    #[test]
    fn a_normal_along_world_z_still_yields_a_plane() {
        let ucs = ucs_from_normal(DVec3::ZERO, DVec3::Z).expect("world Z is a valid normal");
        let (x, _, _) = axes(&ucs);
        assert!(x.length() > 0.5, "X degenerated next to the world Z axis");
    }

    /// The same face must always give the same X axis, or a sketch would spin
    /// each time the UCS was rebuilt from it.
    #[test]
    fn the_same_normal_is_reproducible() {
        let normal = DVec3::new(0.3, -0.7, 0.2).normalize();
        let first = axes(&ucs_from_normal(DVec3::ZERO, normal).unwrap());
        let second = axes(&ucs_from_normal(DVec3::ZERO, normal).unwrap());
        assert!((first.0 - second.0).length() < 1e-12);
    }

    /// A zero vector defines no plane; it must be refused rather than
    /// producing a degenerate UCS that silently misplaces geometry.
    #[test]
    fn a_degenerate_normal_is_rejected() {
        assert!(ucs_from_normal(DVec3::ZERO, DVec3::ZERO).is_none());
    }
}

#[cfg(test)]
mod clipboard_base_tests {
    use super::entities_lower_left_by_bbox;

    /// DXF of the given BLOCKS and ENTITIES section bodies.
    fn doc(blocks: &str, entities: &str) -> document::Document {
        let text = format!(
            "0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
        );
        document::DxfReader::from_reader(std::io::Cursor::new(text.into_bytes()))
            .unwrap()
            .read()
            .unwrap()
    }

    fn block(name: &str, body: &str) -> String {
        format!("0\nBLOCK\n8\n0\n2\n{name}\n70\n0\n10\n0.0\n20\n0.0\n30\n0.0\n3\n{name}\n{body}0\nENDBLK\n8\n0\n")
    }

    fn line(a: (f64, f64), b: (f64, f64)) -> String {
        format!(
            "0\nLINE\n8\n0\n10\n{}\n20\n{}\n30\n0.0\n11\n{}\n21\n{}\n31\n0.0\n",
            a.0, a.1, b.0, b.1
        )
    }

    fn insert(name: &str, at: (f64, f64), rotation: f64, scale: f64) -> String {
        format!(
            "0\nINSERT\n8\n0\n2\n{name}\n10\n{}\n20\n{}\n30\n0.0\n41\n{scale}\n42\n{scale}\n43\n{scale}\n50\n{rotation}\n",
            at.0, at.1
        )
    }

    fn base_of_all(doc: &document::Document) -> glam::DVec3 {
        let handles = doc
            .block_records
            .get("*Model_Space")
            .unwrap()
            .entity_handles
            .clone();
        assert!(!handles.is_empty());
        entities_lower_left_by_bbox(doc, &handles)
    }

    /// A block drawn in survey coordinates and inserted at their negative
    /// draws near the origin; its insertion point is far away and must not
    /// become the clipboard base.
    #[test]
    fn far_insertion_point_is_not_the_base() {
        let doc = doc(
            &block("GEO", &line((100000.0, 200000.0), (100010.0, 200000.0))),
            &(line((0.0, 0.0), (10.0, 0.0)) + &insert("GEO", (-100000.0, -200000.0), 0.0, 1.0)),
        );
        let base = base_of_all(&doc);
        assert!(base.distance(glam::DVec3::ZERO) < 1e-6, "base {base:?}");
    }

    /// Rotation, scale and a nested reference are carried through.
    #[test]
    fn nested_rotated_scaled_reference_is_measured_by_its_geometry() {
        let blocks = block("INNER", &line((10.0, 0.0), (20.0, 0.0)))
            + &block("OUTER", &insert("INNER", (0.0, 0.0), 0.0, 1.0));
        let doc = doc(&blocks, &insert("OUTER", (100.0, 100.0), 90.0, 2.0));
        // INNER's line runs 10..20 along X; turned 90 degrees and doubled it
        // runs from (100,120) to (100,140).
        let base = base_of_all(&doc);
        assert!(
            base.distance(glam::DVec3::new(100.0, 120.0, 0.0)) < 1e-6,
            "base {base:?}"
        );
    }
    /// A region with an empty body measures as the all-zero default box,
    /// which says nothing about where it is: the base stays on the line
    /// instead of jumping to the origin.
    #[test]
    fn empty_region_does_not_pull_the_base_to_the_origin() {
        let mut doc = doc("", &line((1000.0, 500.0), (1010.0, 500.0)));
        doc.add_entity(document::EntityType::Region(Box::new(document::entities::Region::new())))
            .unwrap();
        let base = base_of_all(&doc);
        assert!(
            base.distance(glam::DVec3::new(1000.0, 500.0, 0.0)) < 1e-6,
            "base {base:?}"
        );
    }
}
