//! A plot with hidden lines removed keeps the whole outline of a curved
//! solid: the flat faces its surface is drawn with do not cut it to dashes.

use super::Scene;
use document::entities::{AcisData, Solid3D, ViewportRenderMode};
use document::{EntityType, Handle};

const RADIUS: f64 = 10.0;

fn add_sphere(scene: &mut Scene, center: [f64; 3], radius: f64) -> Handle {
    let body = crate::scene::model::solid_model::sphere_solid(center, radius).expect("sphere");
    let sat = crate::scene::convert::acis_export::solid_to_sat(&body).expect("sat");
    let mut solid = Solid3D::new();
    solid.acis_data = AcisData::from_sat(&sat.to_sat_string());
    scene.add_entity(EntityType::Solid3D(solid))
}

/// The hidden-line plot wire of `solid` seen along `view`, as segments
/// across the view.
fn plotted(scene: &Scene, solid: Handle, view: glam::DVec3) -> Vec<[glam::DVec2; 2]> {
    let w = view.normalize();
    let u = w.any_orthonormal_vector();
    let v = w.cross(u);
    let name = solid.value().to_string();
    let mode = Some(ViewportRenderMode::HiddenLine);
    scene
        .mesh_plot_wires(&scene.meshes_arc(), view.to_array(), None, mode)
        .iter()
        .filter(|wire| wire.name == name)
        .flat_map(|wire| {
            let points: Vec<_> = (0..wire.points.len())
                .map(|i| {
                    let low = wire.points_low.get(i).unwrap_or([0.0; 3]);
                    let p = glam::Vec3::from(wire.points[i]).as_dvec3()
                        + glam::Vec3::from(low).as_dvec3();
                    glam::DVec2::new(p.dot(u), p.dot(v))
                })
                .collect();
            points
                .windows(2)
                .filter(|pair| pair.iter().all(|p| p.is_finite()))
                .map(|pair| [pair[0], pair[1]])
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Degrees of the circle of `radius` around the view's middle that the
/// segments near it draw.
fn degrees_drawn(segments: &[[glam::DVec2; 2]], radius: f64) -> usize {
    let mut drawn = [false; 360];
    for [a, b] in segments {
        if [a, b].iter().any(|p| (p.length() - radius).abs() > 0.03 * radius) {
            continue;
        }
        for step in 0..=20 {
            let p = a.lerp(*b, f64::from(step) / 20.0);
            drawn[(p.to_angle().to_degrees().rem_euclid(360.0) as usize).min(359)] = true;
        }
    }
    drawn.iter().filter(|drawn| **drawn).count()
}

#[test]
fn a_hidden_line_plot_draws_the_whole_outline_of_a_sphere() {
    let mut scene = Scene::new();
    let sphere = add_sphere(&mut scene, [0.0; 3], RADIUS);
    scene.populate_meshes_from_document();
    for view in [[1.0, -1.0, 0.8], [0.3, 0.2, 1.0], [1.0, 0.1, 0.05]] {
        let segments = plotted(&scene, sphere, view.into());
        let drawn = degrees_drawn(&segments, RADIUS);
        assert!(drawn >= 358, "{view:?}: {drawn} of 360 degrees");
    }
}

#[test]
fn a_sphere_just_inside_another_stays_hidden() {
    let mut scene = Scene::new();
    add_sphere(&mut scene, [0.0; 3], RADIUS);
    let inner = add_sphere(&mut scene, [0.0; 3], RADIUS * 0.96);
    scene.populate_meshes_from_document();
    let segments = plotted(&scene, inner, glam::DVec3::new(1.0, -1.0, 0.8));
    assert!(segments.is_empty(), "{segments:?}");
}
