//! What a viewport shows of a fill on a plot: the part inside its outline,
//! with a gradient that still runs across the whole fill.

use document::entities::hatch::GradientColorEntry;
use document::entities::{
    BoundaryEdge, BoundaryPath, Circle, Hatch, HatchPatternLine, PolylineEdge, Viewport, Wipeout,
};
use document::types::{Color, Vector2, Vector3};
use document::EntityType;

use crate::scene::model::hatch_model::{HatchModel, HatchPattern};
use crate::scene::Scene;

fn corners() -> Vec<Vector2> {
    [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]]
        .into_iter()
        .map(|p| Vector2::new(p[0], p[1]))
        .collect()
}

/// A hatch over (0, 0)–(100, 100).
fn square(edit: impl FnOnce(&mut Hatch)) -> EntityType {
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(corners(), true)));
    hatch.paths.push(path);
    edit(&mut hatch);
    EntityType::Hatch(Box::new(hatch))
}

fn gradient(hatch: &mut Hatch) {
    hatch.gradient_color.enabled = true;
    hatch.gradient_color.name = "LINEAR".into();
    hatch.gradient_color.colors = [(0.0, 1), (1.0, 5)]
        .map(|(value, index)| GradientColorEntry {
            value,
            color: Color::from_index(index),
            ..Default::default()
        })
        .to_vec();
}

/// A sheet showing `entity` through a 60×60 viewport about the origin, one
/// to one, looking at (`x`, 50).
fn sheet(entity: EntityType, x: f64, edit: impl FnOnce(&mut Scene, &mut Viewport)) -> Scene {
    let mut scene = Scene::new();
    scene.add_entity(entity);
    scene.session.document.add_layout("Sheet").expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    let mut viewport = Viewport::new();
    viewport.width = 60.0;
    viewport.height = 60.0;
    viewport.view_target = Vector3::new(x, 50.0, 0.0);
    viewport.view_height = 60.0;
    edit(&mut scene, &mut viewport);
    scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    scene
}

/// Clips the viewport to a circle of radius 30 about its middle.
fn round(scene: &mut Scene, viewport: &mut Viewport) {
    let mut circle = Circle::new();
    circle.radius = 30.0;
    viewport.clip_boundary_handle = scene.add_entity(EntityType::Circle(circle));
    viewport.status.non_rectangular_clipping = true;
}

fn assert_round(fill: &HatchModel) {
    let radii: Vec<f32> = fill
        .boundary
        .iter()
        .filter(|p| p[0].is_finite())
        .map(|p| p[0].hypot(p[1]))
        .collect();
    assert!(radii.len() > 20, "the outline of the circle: {} points", radii.len());
    assert!(
        radii.iter().all(|r| (29.9..30.01).contains(r)),
        "the fill ends at the outline: {radii:?}"
    );
}

#[test]
fn a_round_viewport_cuts_its_fills_and_masks() {
    let (_, fills, ..) = sheet(square(|_| {}), 50.0, round).viewport_plot_fills();
    assert_eq!(fills.len(), 1);
    assert_round(&fills[0]);

    let mask = EntityType::Wipeout(Box::new(Wipeout::polygonal(&corners(), 0.0)));
    let (_, _, masks, _) = sheet(mask, 50.0, round).viewport_plot_fills();
    assert_eq!(masks.len(), 1);
    assert_round(&masks[0]);
}

#[test]
fn a_round_viewport_clips_its_pattern_lines() {
    let pattern = |hatch: &mut Hatch| {
        hatch.is_solid = false;
        hatch.pattern.name = "LINES".into();
        hatch.pattern.lines = vec![HatchPatternLine {
            angle: 0.0,
            base_point: Vector2::ZERO,
            offset: Vector2::new(0.0, 5.0),
            dash_lengths: Vec::new(),
        }];
    };
    let (lines, ..) = sheet(square(pattern), 50.0, round).viewport_plot_fills();
    assert_eq!(lines.len(), 1);
    let ring = lines[0].0.plot_clip.as_deref().expect("the outline clips the lines");
    assert!(ring.iter().all(|p| (p[0].hypot(p[1]) - 30.0).abs() < 0.01));

    let (lines, ..) = sheet(square(pattern), 50.0, |_, _| {}).viewport_plot_fills();
    assert!(lines[0].0.plot_clip.is_none(), "a rectangular viewport needs none");
}

/// The angle the plotted gradient runs at, and where on the sheet it starts
/// and ends.
fn run(scene: &Scene) -> (f32, [[f64; 2]; 2]) {
    let (_, fills, ..) = scene.viewport_plot_fills();
    let HatchPattern::Gradient { angle_deg, .. } = fills[0].pattern else {
        panic!("a gradient");
    };
    let frame = fills[0].gradient_box(angle_deg).unwrap();
    (angle_deg, [frame.local(-frame.half_u, 0.0), frame.local(frame.half_u, 0.0)])
}

#[test]
fn a_gradient_keeps_its_run_when_the_viewport_cuts_the_fill() {
    // The viewport shows x from 0 to 60 of the fill's 0 to 100.
    let (angle, [start, end]) = run(&sheet(square(gradient), 30.0, |_, _| {}));
    assert!(angle.abs() < 1.0e-3);
    assert!((start[0] + 30.0).abs() < 1.0e-3 && (end[0] - 70.0).abs() < 1.0e-3, "{start:?} {end:?}");
}

#[test]
fn a_gradient_turns_with_the_view() {
    let straight = sheet(square(gradient), 50.0, |_, _| {});
    let turned = sheet(square(gradient), 50.0, |_, viewport| {
        viewport.twist_angle = std::f64::consts::FRAC_PI_2;
    });
    assert!(run(&straight).0.abs() < 1.0e-3);
    let (angle, [start, end]) = run(&turned);
    assert!((angle.abs() - 90.0).abs() < 1.0e-3, "{angle}");
    let length = (end[0] - start[0]).hypot(end[1] - start[1]);
    assert!((length - 100.0).abs() < 1.0e-3, "{length}");
}
