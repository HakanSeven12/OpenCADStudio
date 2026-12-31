use super::*;
use glam::DVec3;

/// Eye at the origin looking down -Z: `z < 0` is in front, `z > 0` is
/// behind. Both sets mirror onto the same pixels, so a hit test that
/// divides by a negative clip W cannot tell them apart.
fn perspective_view() -> (Mat4, DVec3, Rectangle) {
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };
    let view = glam::camera::rh::proj::directx::perspective(
        45.0_f32.to_radians(),
        bounds.width / bounds.height,
        0.1,
        2000.0,
    );
    (view, DVec3::ZERO, bounds)
}

#[test]
fn behind_eye_triangle_does_not_hit_test() {
    let (view, eye, bounds) = perspective_view();
    let cursor = Point::new(400.0, 300.0);
    let front = [
        [-100.0, -100.0, -100.0],
        [100.0, -100.0, -100.0],
        [0.0, 100.0, -100.0],
    ];
    assert!(
        tris_hit_depth(cursor, &front, &[], view, eye, bounds).is_some(),
        "a front triangle containing the cursor must hit"
    );
    let behind = [
        [-100.0, -100.0, 100.0],
        [100.0, -100.0, 100.0],
        [0.0, 100.0, 100.0],
    ];
    assert!(
        tris_hit_depth(cursor, &behind, &[], view, eye, bounds).is_none(),
        "a behind-eye triangle wraps onto the cursor and must not hit"
    );
}

#[test]
fn behind_eye_wire_does_not_hit_test() {
    let (view, eye, bounds) = perspective_view();
    let cursor = Point::new(400.0, 300.0);
    let wire = |name: &str, z: f32| {
        WireModel::solid(
            name.to_string(),
            vec![[-100.0, 0.0, z], [100.0, 0.0, z]],
            [1.0; 4],
            false,
        )
    };
    let front = wire("10", -100.0);
    assert_eq!(
        click_hit(
            cursor,
            std::slice::from_ref(&front),
            PaneView { bounds, view_rot: view, eye },
            false,
            8.0,
            &crate::scene::slot_table::DrawDepthMap::default(),
        ),
        Some("10")
    );
    let behind = wire("20", 100.0);
    assert_eq!(
        click_hit(
            cursor,
            std::slice::from_ref(&behind),
            PaneView { bounds, view_rot: view, eye },
            false,
            8.0,
            &crate::scene::slot_table::DrawDepthMap::default(),
        ),
        None,
        "a behind-eye wire wraps its segment onto the cursor"
    );
}

#[test]
fn behind_eye_mesh_edge_does_not_hit_test() {
    let (view, eye, bounds) = perspective_view();
    let cursor = Point::new(400.0, 300.0);
    let empty: &[[f32; 3]] = &[];
    let front: Vec<[f32; 3]> = vec![[-100.0, 0.0, -100.0], [100.0, 0.0, -100.0]];
    let behind: Vec<[f32; 3]> = vec![[-100.0, 0.0, 100.0], [100.0, 0.0, 100.0]];
    assert!(
        mesh_edge_click_hit(
            cursor,
            std::iter::once((Handle::new(1), front.as_slice(), empty, None)),
            view,
            eye,
            bounds,
            8.0,
        )
        .is_some(),
        "a front mesh edge through the cursor must hit"
    );
    assert!(
        mesh_edge_click_hit(
            cursor,
            std::iter::once((Handle::new(2), behind.as_slice(), empty, None)),
            view,
            eye,
            bounds,
            8.0,
        )
        .is_none(),
        "a behind-eye mesh edge must not hit"
    );
}

/// A box is passed over only when no point of it can be under the cursor:
/// never one the cursor is on, near, or that reaches behind the eye.
#[test]
fn a_box_away_from_the_cursor_is_passed_over() {
    let (view, eye, bounds) = perspective_view();
    let misses = |low, high, x, y| {
        box_misses_cursor(low, high, Point::new(x, y), view, eye, bounds, 8.0)
    };
    let (low, high) = ([-10.0, -10.0, -110.0], [10.0, 10.0, -90.0]);
    assert!(!misses(low, high, 400.0, 300.0), "the cursor is on it");
    assert!(misses(low, high, 5.0, 300.0) && misses(low, high, 400.0, 595.0));
    // The side of the box nearest the eye, and the aperture beside it.
    let side = projection::project_screen(view, eye, bounds, glam::DVec3::new(10.0, 0.0, -90.0))
        .expect("in front of the eye");
    assert!(!misses(low, high, side.x + 7.0, side.y));
    assert!(misses(low, high, side.x + 40.0, side.y));
    assert!(!misses([-10.0, -10.0, -110.0], [10.0, 10.0, 50.0], 5.0, 5.0), "behind the eye");
    assert!(!misses([0.0; 3], [0.0; 3], 5.0, 5.0), "a box never worked out");
    assert!(!misses([f64::INFINITY; 3], [f64::NEG_INFINITY; 3], 5.0, 5.0));
}

fn quad_mesh(name: &str, z: f32) -> MeshModel {
    MeshModel {
        name: name.to_string(),
        verts: vec![
            [-5.0, -5.0, z],
            [5.0, -5.0, z],
            [5.0, 5.0, z],
            [-5.0, 5.0, z],
        ],
        verts_low: Vec::new(),
        normals: Vec::new(),
        indices: vec![0, 1, 2, 0, 2, 3],
        triangle_material_handles: Vec::new(),
        triangle_colors: Vec::new(),
        color: [1.0; 4],
        selected: false,
    }
}

#[test]
fn only_a_mesh_whose_box_the_ray_meets_gets_a_triangle_tree() {
    let (view, eye, bounds) = perspective_view();
    let under = MeshLodSet::from_lods(vec![quad_mesh("10", -100.0)]);
    let mut aside = quad_mesh("20", -100.0);
    for vert in &mut aside.verts {
        vert[0] += 1000.0;
    }
    let aside = MeshLodSet::from_lods(vec![aside]);
    let hit = mesh_click_hit(
        Point::new(bounds.width * 0.5 + 3.0, bounds.height * 0.5 + 1.0),
        [(Handle::new(2), &aside, 0), (Handle::new(1), &under, 0)].into_iter(),
        view,
        eye,
        bounds,
    );
    assert_eq!(hit, Some(Handle::new(1)));
    assert!(under.triangle_bvhs[0].get().is_some());
    assert!(aside.triangle_bvhs[0].get().is_none());
}

#[test]
fn behind_eye_mesh_is_not_box_or_lasso_selected() {
    let (view, eye, bounds) = perspective_view();
    // The mirrored quad lands on the same pixels as its front twin, so a
    // box around the raw projection of the behind-eye quad also contains
    // the visible front quad.
    let raw_pixels = |mesh: &MeshModel| -> Vec<Point> {
        mesh.verts
            .iter()
            .map(|v| {
                let ndc = view.project_point3(
                    (glam::DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64) - eye).as_vec3(),
                );
                Point::new(
                    (ndc.x + 1.0) * 0.5 * bounds.width,
                    (1.0 - ndc.y) * 0.5 * bounds.height,
                )
            })
            .collect()
    };
    let behind = quad_mesh("30", 100.0);
    let pixels = raw_pixels(&behind);
    let min = pixels
        .iter()
        .fold(Point::new(f32::MAX, f32::MAX), |acc, p| {
            Point::new(acc.x.min(p.x), acc.y.min(p.y))
        });
    let max = pixels
        .iter()
        .fold(Point::new(f32::MIN, f32::MIN), |acc, p| {
            Point::new(acc.x.max(p.x), acc.y.max(p.y))
        });
    let a = Point::new(min.x - 1.0, min.y - 1.0);
    let b = Point::new(max.x + 1.0, max.y + 1.0);
    let lasso = [a, Point::new(b.x, a.y), b, Point::new(a.x, b.y)];
    assert!(
        pixels.iter().all(|p| point_in_polygon(*p, &lasso)),
        "fixture: the mirrored pixels must lie inside the lasso"
    );

    let front = quad_mesh("10", -100.0);
    assert_eq!(
        mesh_box_hit(
            a,
            b,
            false,
            std::iter::once((Handle::new(1), &front, None)),
            view,
            eye,
            bounds,
        ),
        vec![Handle::new(1)],
        "the front quad control must be box-selected"
    );
    assert_eq!(
        mesh_poly_hit(
            &lasso,
            false,
            std::iter::once((Handle::new(1), &front, None)),
            view,
            eye,
            bounds,
        ),
        vec![Handle::new(1)],
        "the front quad control must be lasso-selected"
    );
    assert!(
        mesh_box_hit(
            a,
            b,
            false,
            std::iter::once((Handle::new(2), &behind, None)),
            view,
            eye,
            bounds,
        )
        .is_empty(),
        "a behind-eye mesh must not be window-selected through mirrored pixels"
    );
    assert!(
        mesh_box_hit(
            a,
            b,
            true,
            std::iter::once((Handle::new(2), &behind, None)),
            view,
            eye,
            bounds,
        )
        .is_empty(),
        "a behind-eye mesh must not be crossing-selected through mirrored pixels"
    );
    assert!(
        mesh_poly_hit(
            &lasso,
            false,
            std::iter::once((Handle::new(2), &behind, None)),
            view,
            eye,
            bounds,
        )
        .is_empty(),
        "a behind-eye mesh must not be window-selected by a lasso"
    );
    assert!(
        mesh_poly_hit(
            &lasso,
            true,
            std::iter::once((Handle::new(2), &behind, None)),
            view,
            eye,
            bounds,
        )
        .is_empty(),
        "a behind-eye mesh must not be crossing-selected by a lasso"
    );
}

#[test]
fn behind_eye_text_is_not_box_or_lasso_selected() {
    use crate::scene::pipeline::text_gpu::TextVertex;

    let (view, eye, bounds) = perspective_view();
    let tv = |p: [f32; 3]| TextVertex {
        pos: p,
        pos_low: [0.0; 3],
        uv: [0.0; 2],
        color: [1.0; 4],
        draw_depth: 0.0,
        pen: 0.0,
        bg_rule: 0.0,
    };
    let quad = |z: f32| -> [TextVertex; 4] {
        [
            tv([-5.0, -5.0, z]),
            tv([5.0, -5.0, z]),
            tv([5.0, 5.0, z]),
            tv([-5.0, 5.0, z]),
        ]
    };
    let make_text_wire = |name: &str, quads: Vec<[TextVertex; 4]>| WireModel {
        name: name.to_string().into(),
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: crate::display::wire_model::WireExtras {
                text_verts: quads.into_iter().flatten().collect(),
                ..Default::default()
            }
            .into_optional(),
            ..Default::default()
        }),
        ..Default::default()
    };

    let front_only = vec![make_text_wire("10", vec![quad(-100.0)])];
    let mixed_behind = vec![make_text_wire("20", vec![quad(-100.0), quad(100.0)])];
    let a = Point::new(0.0, 0.0);
    let b = Point::new(bounds.width, bounds.height);
    let lasso = [a, Point::new(b.x, a.y), b, Point::new(a.x, b.y)];

    assert_eq!(
        box_hit(a, b, false, front_only.as_slice(), view, eye, bounds),
        vec!["10"],
        "front-only text must be window box-selected"
    );
    assert_eq!(
        poly_hit(&lasso, false, front_only.as_slice(), view, eye, bounds),
        vec!["10"],
        "front-only text must be window lasso-selected"
    );
    assert!(
        box_hit(a, b, false, mixed_behind.as_slice(), view, eye, bounds).is_empty(),
        "text with any glyph behind the eye must not be window box-selected"
    );
    assert!(
        poly_hit(&lasso, false, mixed_behind.as_slice(), view, eye, bounds).is_empty(),
        "text with any glyph behind the eye must not be window lasso-selected"
    );
}
