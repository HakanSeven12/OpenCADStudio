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
    scene.add_entity(EntityType::Solid3D(Box::new(solid)))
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

/// The weight, in millimetres, the edges of the only solid plot with.
fn plotted_weight(scene: &Scene) -> f32 {
    let wires = scene.mesh_plot_wires(
        &scene.meshes_arc(),
        [1.0, -1.0, 0.8],
        None,
        Some(ViewportRenderMode::HiddenLine),
    );
    assert_eq!(wires.len(), 1);
    wires[0].line_weight_px * 25.4 / 96.0
}

/// A solid in a block plots with its own lineweight, not with that of the
/// reference: ByBlock takes the reference's, and ByLayer on layer 0 that of
/// the reference's layer, through a block in a block too.
#[test]
fn a_solid_in_a_block_plots_with_the_weight_it_has() {
    use document::entities::Insert;
    use document::tables::Layer;
    use document::types::{LineWeight, Vector3};

    let body = crate::scene::model::solid_model::sphere_solid([0.0; 3], RADIUS).expect("sphere");
    let sat = crate::scene::convert::acis_export::solid_to_sat(&body).expect("sat");
    let plot = |solid_weight, solid_layer: &str, reference_weight, nested| {
        let mut scene = Scene::new();
        for (name, weight) in [("THICK", 70), ("OWN", 35)] {
            let mut layer = Layer::new(name);
            layer.line_weight = LineWeight::Value(weight);
            scene.session.document.layers.add(layer).expect("layer");
        }
        let mut solid = Solid3D::new();
        solid.acis_data = AcisData::from_sat(&sat.to_sat_string());
        solid.common.layer = solid_layer.into();
        solid.common.line_weight = solid_weight;
        scene.define_block_raw("PART", Vector3::ZERO, vec![EntityType::Solid3D(Box::new(solid))]);
        let mut block = "PART";
        if nested {
            let mut inner = Insert::new("PART", Vector3::ZERO);
            inner.common.line_weight = LineWeight::ByBlock;
            scene.define_block_raw("GROUP", Vector3::ZERO, vec![EntityType::Insert(Box::new(inner))]);
            block = "GROUP";
        }
        let mut reference = Insert::new(block, Vector3::ZERO);
        reference.common.layer = "THICK".into();
        reference.common.line_weight = reference_weight;
        scene.add_entity(EntityType::Insert(Box::new(reference)));
        scene.populate_meshes_from_document();
        plotted_weight(&scene)
    };
    let fine = LineWeight::Value(5);
    let wide = LineWeight::Value(100);
    for nested in [false, true] {
        for (solid, layer, reference, expected) in [
            (fine, "0", LineWeight::ByLayer, 0.05),
            (fine, "0", wide, 0.05),
            (LineWeight::ByBlock, "0", wide, 1.0),
            (LineWeight::ByLayer, "0", wide, 0.7),
            (LineWeight::ByLayer, "OWN", wide, 0.35),
        ] {
            let got = plot(solid, layer, reference, nested);
            assert!(
                (got - expected).abs() < 1e-3,
                "{solid:?} on {layer}, reference {reference:?}, nested {nested}: {got} mm"
            );
        }
    }
}
