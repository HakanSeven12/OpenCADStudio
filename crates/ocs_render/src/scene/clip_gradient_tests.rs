//! The colours of a gradient in a clipped block stay where they were. They were laid out
//! over what was left of the fill, on the screen, in a plot of the plan and in a viewport.

use document::entities::hatch::GradientColorEntry;
use document::entities::{BoundaryEdge, BoundaryPath, Hatch, Insert, PolylineEdge, Viewport};
use document::types::{Color, Vector2, Vector3};
use document::EntityType;
use glam::DVec2;

use crate::scene::model::hatch_model::{HatchModel, HatchPattern};
use crate::scene::pick::xclip::{set_insert_clip, set_insert_clip_depth};
use crate::scene::Scene;

/// A gradient over (0, 0)-(40, 20) in a block that lies flat, on a slope or on a front,
/// which a boundary cuts to x from 5 to 20.
fn drawing(kind: &str, normal: [f64; 3], cut: bool, deep: bool) -> Scene {
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let corners = [[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]];
    let corners = corners.map(|[x, y]| Vector2::new(x, y)).to_vec();
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(corners, true)));
    hatch.paths.push(path);
    hatch.gradient_color.enabled = true;
    hatch.gradient_color.name = kind.into();
    hatch.gradient_color.angle = 0.3;
    hatch.gradient_color.colors = [(0.0, 1), (1.0, 5)]
        .map(|(value, index)| GradientColorEntry {
            value,
            color: Color::from_index(index),
            ..Default::default()
        })
        .to_vec();
    let mut scene = Scene::new();
    let hatch = EntityType::Hatch(Box::new(hatch));
    scene.define_block_raw("FILL", Vector3::ZERO, vec![hatch]);
    let block = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
        "FILL",
        Vector3::ZERO,
    ))));
    let document = &mut scene.session.document;
    if cut {
        let boundary = [[5.0, -1.0], [20.0, 21.0]];
        assert!(set_insert_clip(
            document,
            block,
            &boundary,
            false,
            ([0.0; 2], [40.0, 20.0])
        ));
        // A depth sends the clip another way.
        let front = deep.then_some(Some(5.0));
        assert!(set_insert_clip_depth(document, block, front, None));
    }
    // Drawn on the plan, and then turned with its boundary.
    if let Some(EntityType::Insert(block)) = document.get_entity_mut(block) {
        block.normal = Vector3::new(normal[0], normal[1], normal[2]);
    }
    scene.rebuild_derived_caches();
    scene
}

const FLAT: [f64; 3] = [0.0, 0.0, 1.0];
const SLOPE: [f64; 3] = [0.0, -0.6, 0.8];
const FRONT: [f64; 3] = [0.0, -1.0, 0.0];

/// How far along its colours a gradient of the screen is at three places of the block, for
/// a linear one; the middle and the reach of a round one.
fn on_the_screen(fill: &HatchModel, normal: [f64; 3]) -> [f64; 3] {
    let HatchPattern::Gradient {
        angle_deg,
        shift,
        kind,
        ..
    } = fill.pattern
    else {
        panic!("a gradient");
    };
    let frame = fill.gradient_frame(angle_deg, shift).expect("an area");
    let anchor = DVec2::from(fill.pattern_anchor());
    if kind.radial() {
        let middle = DVec2::from(frame.center) + anchor;
        return [middle.x, middle.y, frame.radius];
    }
    let along = DVec2::from_angle(f64::from(angle_deg).to_radians());
    [[5.0, 0.0], [20.0, 0.0], [12.0, 20.0]].map(|at| {
        // The plane of the fill has the axes of the block.
        let at = if normal == FLAT {
            DVec2::from(at)
        } else {
            DVec2::from(at) + in_plane(fill)
        };
        ((at - anchor).dot(along) - frame.projection_min) / frame.projection_span
    })
}

/// Where the origin of the block lies in the plane of its fill.
fn in_plane(fill: &HatchModel) -> DVec2 {
    let plane = fill.fill_plane.expect("a plane");
    let to_origin = -glam::DVec3::from(plane.origin);
    DVec2::new(
        to_origin.dot(plane.x_axis.into()),
        to_origin.dot(plane.y_axis.into()),
    )
}

fn near(got: &[f64], want: &[f64]) -> bool {
    got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-4)
}

#[test]
fn a_cut_gradient_keeps_its_colours_on_the_screen() {
    for kind in ["LINEAR", "SPHERICAL"] {
        for normal in [FLAT, SLOPE, FRONT] {
            let fill = |cut: bool, deep: bool| {
                let scene = drawing(kind, normal, cut, deep);
                let fills = scene.hatch_models_arc();
                assert_eq!(fills.len(), 1);
                fills[0].clone()
            };
            let whole = on_the_screen(&fill(false, false), normal);
            for deep in [false, true] {
                let left = fill(true, deep);
                assert!(!left.boundary.is_empty());
                let got = on_the_screen(&left, normal);
                assert!(
                    near(&got, &whole),
                    "{kind} {normal:?} {deep}: {got:?}, not {whole:?}"
                );
            }
        }
    }
}

/// The frame a plot shades a gradient in: its middle, its turn and its reach.
fn frame(fill: &HatchModel) -> [f64; 7] {
    let HatchPattern::Gradient { angle_deg, .. } = fill.pattern else {
        panic!("a gradient");
    };
    let frame = fill.gradient_box(angle_deg).expect("an area");
    let [x, y] = frame.center;
    let [from_x, from_y] = fill.world_origin;
    let (x, y) = (x + from_x, y + from_y);
    [
        x,
        y,
        frame.cos,
        frame.sin,
        frame.half_u,
        frame.half_w,
        frame.half_diagonal,
    ]
}

#[test]
fn a_cut_gradient_keeps_its_colours_in_a_plot() {
    // A plan of the Model tab, and a sheet that looks at it aslant.
    for sheet in [false, true] {
        for deep in [false, true] {
            let plotted = |cut: bool| {
                let mut scene = drawing("LINEAR", FLAT, cut, deep);
                if !sheet {
                    let fills = scene.paper_plot_hatches();
                    return frame(&fills[0]);
                }
                scene
                    .session
                    .document
                    .add_layout("Sheet")
                    .expect("unique layout");
                scene.set_current_layout("Sheet".to_string());
                let mut viewport = Viewport::new();
                (viewport.width, viewport.height, viewport.view_height) = (100.0, 100.0, 100.0);
                viewport.view_target = Vector3::new(10.0, 10.0, 0.0);
                viewport.view_direction = Vector3::new(0.3, -1.0, 1.0);
                scene.add_entity(EntityType::Viewport(Box::new(viewport)));
                let (_, fills, ..) = scene.viewport_plot_fills();
                frame(&fills[0])
            };
            let (whole, left) = (plotted(false), plotted(true));
            assert!(
                near(&left, &whole),
                "{sheet} {deep}: {left:?}, not {whole:?}"
            );
        }
    }
}
