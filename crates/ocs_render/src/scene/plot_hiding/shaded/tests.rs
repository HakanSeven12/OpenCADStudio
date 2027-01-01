//! A shaded view plots its faces where they lie and in the tones of the screen.

use crate::scene::model::solid_model::box_solid;
use crate::scene::model::wire_model::WireModel;
use crate::scene::Scene;
use document::entities::{AcisData, Face3D, Line, Solid3D, ViewportRenderMode};
use document::types::{Color, Transparency, Vector3};
use document::{EntityType, Handle};
use glam::{DVec2, DVec3};
use std::sync::Arc;

const SHADED: Option<ViewportRenderMode> = Some(ViewportRenderMode::GouraudShaded);

fn add_box(scene: &mut Scene, middle: [f64; 3], size: [f64; 3], color: i16) -> Handle {
    let [x, y, z] = size;
    let body = box_solid(middle, x, y, z).expect("a box");
    let sat = crate::scene::convert::acis_export::solid_to_sat(&body).expect("sat");
    let mut solid = Solid3D::new();
    solid.common.color = Color::from_index(color);
    solid.acis_data = AcisData::from_sat(&sat.to_sat_string());
    scene.add_entity(EntityType::Solid3D(Box::new(solid)))
}

/// A 3D face 8 by 8 that stands across y at `y`, from the ground up.
fn add_face(scene: &mut Scene, y: f64, color: i16) -> Handle {
    let [a, b, c, d] = [[-4.0, 0.0], [4.0, 0.0], [4.0, 8.0], [-4.0, 8.0]].map(|[x, z]| Vector3::new(x, y, z));
    let mut face = Face3D::new(a, b, c, d);
    face.common.color = Color::from_index(color);
    scene.add_entity(EntityType::Face3D(Box::new(face)))
}

/// The Model tab from the south-east and above, and where it puts a point.
fn view(scene: &mut Scene) -> (Vec<WireModel>, impl Fn(DVec3) -> DVec2) {
    scene.populate_meshes_from_document();
    let mut camera = scene.view_state.camera.borrow().clone();
    camera.projection = crate::scene::view::camera::Projection::Orthographic;
    camera.rotation = crate::scene::view::camera::yaw_pitch_to_quat(
        std::f32::consts::FRAC_PI_4,
        (1.0_f32 / 3.0).sqrt().asin(),
        0.0,
    );
    camera.target = DVec3::ZERO;
    let (wires, _) = scene.plot_wire_groups_seen(SHADED, &[], Some(&camera));
    let turn = camera.rotation.as_dquat().normalize();
    let place = move |at: DVec3| DVec2::new(at.dot(turn * DVec3::X), at.dot(turn * DVec3::Y));
    (wires, place)
}

/// What the plot shows at a point: the last of the fills there.
fn shown(scene: &Scene, wires: &[WireModel], at: DVec2) -> Option<WireModel> {
    let depths = scene.plot_wire_depths(wires);
    let mut order: Vec<usize> = (0..wires.len()).collect();
    order.sort_by(|a, b| depths[*a].total_cmp(&depths[*b]));
    let holds = |wire: &WireModel| {
        let corner = |[x, y, _]: [f32; 3]| DVec2::new(x.into(), y.into());
        wire.fill_tris.as_chunks::<3>().0.iter().any(|triangle| {
            let [a, b, c] = triangle.map(corner);
            let sides = [(a, b), (b, c), (c, a)].map(|(from, to)| (to - from).perp_dot(at - from));
            sides.iter().all(|side| *side > 0.0) || sides.iter().all(|side| *side < 0.0)
        })
    };
    let last = order.into_iter().rev().find(|wire| holds(&wires[*wire]))?;
    Some(wires[last].clone())
}

/// Each side of a box shows whole, in one tone of its own. A triangle of a side at the back
/// was painted over some of them.
#[test]
fn the_sides_of_a_shaded_box_show_whole() {
    let mut scene = Scene::new();
    add_box(&mut scene, [0.0; 3], [24.0, 10.0, 10.0], 5);
    let (wires, place) = view(&mut scene);
    let mut tones = Vec::new();
    for (from, across, up) in [
        (DVec3::new(-12.0, -5.0, 5.0), DVec3::X * 24.0, DVec3::Y * 10.0),
        (DVec3::new(-12.0, -5.0, -5.0), DVec3::X * 24.0, DVec3::Z * 10.0),
        (DVec3::new(12.0, -5.0, -5.0), DVec3::Y * 10.0, DVec3::Z * 10.0),
    ] {
        let share = |i: i32| (f64::from(i) + 0.37) / 9.0;
        let at = |i: i32| place(from + across * share(i / 9) + up * share(i % 9));
        let mut seen: Vec<[f32; 4]> = (0..81)
            .map(|i| shown(&scene, &wires, at(i)).expect("a side of the box").color)
            .collect();
        seen.dedup();
        assert_eq!(seen.len(), 1, "the side at {from}: {seen:?}");
        tones.extend(seen);
    }
    assert!(tones[0] != tones[1] && tones[1] != tones[2] && tones[0] != tones[2], "{tones:?}");
}

/// A 3D face behind a solid is hidden by it, and one before it is not, whichever was drawn
/// first.
#[test]
fn a_3d_face_is_painted_where_it_lies() {
    for face_first in [true, false] {
        let mut scene = Scene::new();
        let mut faces = Vec::new();
        for step in [face_first, !face_first] {
            match step {
                true => faces.extend([-8.0, 8.0].map(|y| add_face(&mut scene, y, 2))),
                false => {
                    add_box(&mut scene, [0.0, 0.0, 4.0], [8.0, 8.0, 8.0], 5);
                }
            }
        }
        let (wires, place) = view(&mut scene);
        // Where a face goes behind the box, or before it, and where it stands alone.
        for (at, face) in [
            (DVec3::new(-2.0, 8.0, 2.0), None),
            (DVec3::new(3.0, 8.0, 7.5), Some(faces[1])),
            (DVec3::new(-1.0, -8.0, 7.0), Some(faces[0])),
            (DVec3::new(-3.5, -8.0, 1.0), Some(faces[0])),
        ] {
            let shown = shown(&scene, &wires, place(at)).expect("a fill");
            let is_face = |face: &Handle| shown.name.as_str() == face.value().to_string();
            assert_eq!(faces.iter().copied().find(is_face), face, "face first: {face_first}, at {at}");
            if face.is_some() {
                assert_eq!(shown.color, [0.45, 0.45, 0.0, 1.0], "as on the screen");
            }
        }
    }
}

/// Lines over a face show, though they were drawn before it: what is behind the face is
/// out of the plot already. The face covered them.
#[test]
fn a_line_over_a_face_is_drawn_after_it() {
    let mut scene = Scene::new();
    let line = scene.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(-9.0, 0.0, 5.0),
        Vector3::new(9.0, 0.0, 5.0),
    )));
    let [a, b, c, d] =
        [[-4.0, -4.0], [4.0, -4.0], [4.0, 4.0], [-4.0, 4.0]].map(|[x, y]| Vector3::new(x, y, 0.0));
    scene.add_entity(EntityType::Face3D(Box::new(Face3D::new(a, b, c, d))));
    let (wires, _) = scene.plot_wire_groups(SHADED);
    let depths = scene.plot_wire_depths(&wires);
    let name = &line.value().to_string();
    let of = |line: bool| {
        let wires = wires.iter().zip(&depths);
        let wires = wires.filter(move |(wire, _)| match line {
            true => wire.name.as_str() == name.as_str(),
            false => !wire.fill_tris.is_empty(),
        });
        wires.map(|(_, depth)| *depth).collect::<Vec<_>>()
    };
    let (lines, faces) = (of(true), of(false));
    assert_eq!((lines.len(), faces.len()), (1, 1));
    assert!(lines[0] > faces[0], "the line at {lines:?}, the face at {faces:?}");
}

/// What is behind a face that is seen through is still in the plot. So that keeps its place
/// in the draw order: over what was drawn before it.
#[test]
fn a_face_that_is_seen_through_keeps_its_place_in_the_order() {
    let mut scene = Scene::new();
    let line = |scene: &mut Scene, y: f64| {
        let ends = [-9.0, 9.0].map(|x| Vector3::new(x, y, 0.0));
        scene.add_entity(EntityType::Line(Line::from_points(ends[0], ends[1])))
    };
    let before = line(&mut scene, 1.0);
    let [a, b, c, d] =
        [[-4.0, -4.0], [4.0, -4.0], [4.0, 4.0], [-4.0, 4.0]].map(|[x, y]| Vector3::new(x, y, 5.0));
    let mut glass = Face3D::new(a, b, c, d);
    glass.common.transparency = Transparency::new(128);
    let glass = scene.add_entity(EntityType::Face3D(Box::new(glass)));
    let after = line(&mut scene, -1.0);
    let (wires, _) = scene.plot_wire_groups(SHADED);
    let depths = scene.plot_wire_depths(&wires);
    let [before, glass, after] = [before, glass, after].map(|object| {
        let name = object.value().to_string();
        let own = wires.iter().zip(&depths).filter(|(wire, _)| {
            wire.name.as_str() == name.as_str() && (object != glass || !wire.fill_tris.is_empty())
        });
        let own: Vec<f32> = own.map(|(_, depth)| *depth).collect();
        assert_eq!(own.len(), 1, "{own:?}");
        own[0]
    });
    assert!(before < glass && glass < after, "{before} {glass} {after}");
}

/// The sides of a solid may be seen through though its own colour is not: lines behind
/// them stay.
#[test]
fn a_side_that_is_seen_through_hides_nothing() {
    let mut scene = Scene::new();
    add_box(&mut scene, [0.0; 3], [10.0, 10.0, 10.0], 5);
    scene.populate_meshes_from_document();
    let sight = super::Sight::along([0.0, 0.0, 1.0]);
    let mut meshes = scene.meshes_arc().as_ref().clone();
    assert!(scene.hiding_in(sight, &meshes, &[], SHADED).is_some());
    let mesh = &mut Arc::make_mut(&mut meshes[0]).lods[0];
    mesh.triangle_colors = vec![Some([1.0, 0.0, 0.0, 0.5]); mesh.indices.len() / 3];
    assert!(scene.hiding_in(sight, &meshes, &[], SHADED).is_none());
}

/// A face of a solid with a colour of its own plots in it, and a material gives the light
/// all around another colour than its own.
#[test]
fn a_face_has_the_colours_of_the_screen() {
    let mut scene = Scene::new();
    add_box(&mut scene, [0.0; 3], [10.0, 10.0, 10.0], 5);
    scene.populate_meshes_from_document();
    let mut meshes = scene.meshes_arc().as_ref().clone();
    let set = Arc::make_mut(&mut meshes[0]);
    let mesh = &mut set.lods[0];
    let up = |triangle: &[u32]| triangle.iter().all(|i| mesh.verts[*i as usize][2] > 4.9);
    let own = [1.0, 0.0, 0.0, 1.0];
    let colors = mesh.indices.as_chunks::<3>().0.iter().map(|triangle| up(triangle).then_some(own)).collect();
    mesh.triangle_colors = colors;
    let tones = |set: &crate::scene::model::mesh_model::MeshLodSet| {
        let faces = scene.mesh_plot_wires(&[Arc::new(set.clone())], [0.0, 0.0, 1.0], None, SHADED);
        let [r, g, b, _] = faces.last().expect("the top of the box").color;
        [r, g, b].map(|channel| (channel * 100.0).round() as i32)
    };
    // From above the light is what the head of the viewer gives: 0.55 and 0.4, aslant.
    let direct = 0.55 * 0.6 / 1.25_f32.sqrt() + 0.4 * 0.4 / 0.74_f32.sqrt();
    let hundredths = |tone: f32| (tone.clamp(0.001, 0.999) * 100.0).round() as i32;
    let set = Arc::make_mut(&mut meshes[0]);
    set.material = None;
    assert_eq!(tones(set), [hundredths(0.3 + direct), 0, 0]);
    let mut material = crate::scene::model::material_model::MeshMaterial::entity_color(own);
    material.ambient = [0.0, 0.0, 1.0];
    set.material = Some(material);
    assert_eq!(tones(set), [hundredths(direct), 0, hundredths(0.3)]);
}
