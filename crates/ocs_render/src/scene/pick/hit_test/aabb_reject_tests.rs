use super::*;

fn wire(name: &str, pts: Vec<[f32; 3]>, aabb: [f32; 4]) -> WireModel {
    let mut w = WireModel::solid(name.to_string(), pts, [1.0; 4], false);
    w.aabb = aabb;
    w
}

// Identity ortho view: world (x,y) → screen ((x+1)*100, (1-y)*100) for a
// 200×200 viewport. The view is flat (z_axis.xy == 0) so the AABB pre-reject
// is active — these tests guard it against false negatives.
#[test]
fn aabb_reject_keeps_near_wire_drops_far() {
    let vp = Mat4::IDENTITY;
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 200.0,
    };
    let cursor = Point::new(100.0, 100.0); // world origin

    let near = wire(
        "5",
        vec![[-0.02, 0.0, 0.0], [0.02, 0.0, 0.0]],
        [-0.02, 0.0, 0.02, 0.0],
    );
    let far = wire(
        "9",
        vec![[0.9, 0.9, 0.0], [0.95, 0.9, 0.0]],
        [0.9, 0.9, 0.95, 0.9],
    );

    let eye = glam::DVec3::ZERO;
    assert_eq!(
        click_hit(
            cursor,
            std::slice::from_ref(&near),
            PaneView { bounds, view_rot: vp, eye },
            true,
            8.0,
            &crate::scene::slot_table::DrawDepthMap::default(),
        ),
        Some("5")
    );
    assert_eq!(
        click_hit(
            cursor,
            std::slice::from_ref(&far),
            PaneView { bounds, view_rot: vp, eye },
            true,
            8.0,
            &crate::scene::slot_table::DrawDepthMap::default(),
        ),
        None
    );
    // The far wire must be rejected without hiding the near one.
    assert_eq!(
        click_hit(
            cursor,
            &[far, near],
            PaneView { bounds, view_rot: vp, eye },
            true,
            8.0,
            &crate::scene::slot_table::DrawDepthMap::default(),
        ),
        Some("5")
    );
}

// Face-only drawings (3DFACE) have no mesh; the orbit pivot must still
// land on the nearest shaded triangle under the pointer.
#[test]
fn surface_click_point_hits_nearest_wire_fill() {
    let face = |name: &str, z: f32| {
        let mut w = wire(name, vec![], WireModel::UNBOUNDED_AABB);
        w.fill_tris = vec![[-1.0, -1.0, z], [1.0, -1.0, z], [0.0, 1.0, z]];
        w
    };
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 200.0,
    };
    let point = surface_click_point(
        Point::new(100.0, 100.0),
        std::iter::empty(),
        &[face("far", 0.75), face("near", 0.25)][..],
        Mat4::IDENTITY,
        glam::DVec3::ZERO,
        bounds,
    )
    .expect("the faces under the pointer are hit");
    assert!(point.distance(glam::DVec3::new(0.0, 0.0, 0.25)) < 1e-5);
}

#[test]
fn crossing_hits_glyphs_batched_with_distant_block_geometry() {
    use crate::scene::pipeline::text_gpu::TextVertex;

    let vertex = |x, y| TextVertex {
        pos: [x, y, 0.0],
        pos_low: [0.0; 3],
        uv: [0.0; 2],
        color: [1.0; 4],
        draw_depth: 0.0,
        pen: 0.0,
        bg_rule: 0.0,
    };
    let mut block = wire(
        "479",
        vec![[0.75, 0.75, 0.0], [0.9, 0.75, 0.0]],
        [-0.1, -0.1, 0.9, 0.75],
    );
    block.text_verts = vec![
        vertex(-0.1, -0.1),
        vertex(0.1, -0.1),
        vertex(0.1, 0.1),
        vertex(-0.1, 0.1),
    ];

    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 200.0,
    };
    let wires = std::slice::from_ref(&block);
    assert_eq!(
        box_hit(
            Point::new(85.0, 85.0),
            Point::new(115.0, 115.0),
            true,
            wires,
            Mat4::IDENTITY,
            glam::DVec3::ZERO,
            bounds,
        ),
        vec!["479"],
    );
    assert_eq!(
        poly_hit(
            &[
                Point::new(85.0, 85.0),
                Point::new(115.0, 85.0),
                Point::new(115.0, 115.0),
                Point::new(85.0, 115.0),
            ],
            true,
            wires,
            Mat4::IDENTITY,
            glam::DVec3::ZERO,
            bounds,
        ),
        vec!["479"],
    );
}

#[test]
fn window_selection_multi_wire_entity_behavior() {
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 200.0,
    };
    // In identity ortho view:
    // world (0.0, 0.0) -> screen (100.0, 100.0)
    // world (0.1, 0.1) -> screen (110.0, 90.0)
    // world (0.8, 0.8) -> screen (180.0, 20.0)
    let wire_arc = wire(
        "4F",
        vec![[0.0, 0.0, 0.0], [0.1, 0.1, 0.0]],
        [0.0, 0.0, 0.1, 0.1],
    );
    let wire_lines = wire(
        "4F",
        vec![[0.1, 0.1, 0.0], [0.8, 0.8, 0.0]],
        [0.1, 0.1, 0.8, 0.8],
    );
    let wires = [wire_arc, wire_lines];

    // Box enclosing ONLY wire_arc (screen 95..115, 85..105):
    let box_a = Point::new(95.0, 85.0);
    let box_b = Point::new(115.0, 105.0);
    let poly_small = [
        Point::new(95.0, 85.0),
        Point::new(115.0, 85.0),
        Point::new(115.0, 105.0),
        Point::new(95.0, 105.0),
    ];

    // Crossing mode selects "4F" because wire_arc is inside:
    assert_eq!(
        box_hit(
            box_a,
            box_b,
            true,
            &wires,
            Mat4::IDENTITY,
            glam::DVec3::ZERO,
            bounds
        ),
        vec!["4F"]
    );
    assert_eq!(
        poly_hit(
            &poly_small,
            true,
            &wires,
            Mat4::IDENTITY,
            glam::DVec3::ZERO,
            bounds
        ),
        vec!["4F"]
    );

    // Window mode MUST NOT select "4F" because wire_lines has a vertex at (0.8, 0.8) -> (180.0, 20.0) outside:
    assert_eq!(
        box_hit(
            box_a,
            box_b,
            false,
            &wires,
            Mat4::IDENTITY,
            glam::DVec3::ZERO,
            bounds
        ),
        Vec::<&str>::new()
    );
    assert_eq!(
        poly_hit(
            &poly_small,
            false,
            &wires,
            Mat4::IDENTITY,
            glam::DVec3::ZERO,
            bounds
        ),
        Vec::<&str>::new()
    );

    // Big box enclosing BOTH wire_arc and wire_lines (screen 50..190, 10..110):
    let big_a = Point::new(50.0, 10.0);
    let big_b = Point::new(190.0, 110.0);
    let poly_big = [
        Point::new(50.0, 10.0),
        Point::new(190.0, 10.0),
        Point::new(190.0, 110.0),
        Point::new(50.0, 110.0),
    ];

    // Window mode now selects "4F" once (deduplicated):
    assert_eq!(
        box_hit(
            big_a,
            big_b,
            false,
            &wires,
            Mat4::IDENTITY,
            glam::DVec3::ZERO,
            bounds
        ),
        vec!["4F"]
    );
    assert_eq!(
        poly_hit(
            &poly_big,
            false,
            &wires,
            Mat4::IDENTITY,
            glam::DVec3::ZERO,
            bounds
        ),
        vec!["4F"]
    );
}
