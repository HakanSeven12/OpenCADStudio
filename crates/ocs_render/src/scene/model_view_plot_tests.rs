//! What stands on the faces of a room plots where an isometric view shows it, from a
//! sheet and from the Model tab.

use document::entities::{
    AcisData, BoundaryEdge, BoundaryPath, Circle, Hatch, HatchPatternLine, Line, MText,
    PolylineEdge, Solid, Solid3D, Text, Viewport, ViewportRenderMode,
};
use document::types::{Color, Vector2, Vector3};
use document::{EntityType, Handle};
use glam::{DVec2, DVec3};

use crate::entities::transform::WorkingPlane;
use crate::scene::model::hatch_model::HatchModel;
use crate::scene::model::wire_model::WireModel;
use crate::scene::Scene;

/// The front and the left wall of a room, and its roof 40 above the ground.
fn faces() -> [WorkingPlane; 3] {
    [
        WorkingPlane::new(DVec3::ZERO, DVec3::X, DVec3::Z),
        WorkingPlane::new(DVec3::new(0.0, 40.0, 0.0), DVec3::NEG_Y, DVec3::Z),
        WorkingPlane::new(DVec3::new(0.0, 0.0, 40.0), DVec3::X, DVec3::Y),
    ]
}

/// Right and up on a page seen from the south-west, above.
fn page_axes() -> [DVec3; 2] {
    [DVec3::new(1.0, -1.0, 0.0), DVec3::new(1.0, 1.0, 2.0)].map(DVec3::normalize)
}

const TARGET: DVec3 = DVec3::new(30.0, 20.0, 10.0);

/// A sheet that shows `entities` isometrically, one to one, about its origin.
fn sheet(entities: Vec<EntityType>) -> (Scene, Handle) {
    let mut scene = Scene::new();
    for entity in entities {
        scene.add_entity(entity);
    }
    scene.session.document.add_layout("Sheet").expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    let mut viewport = Viewport::new();
    (viewport.width, viewport.height) = (600.0, 600.0);
    viewport.view_height = 600.0;
    viewport.view_target = Vector3::new(TARGET.x, TARGET.y, TARGET.z);
    viewport.view_direction = Vector3::new(-1.0, -1.0, 1.0);
    let viewport = scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    (scene, viewport)
}

/// A square of 20 on `face`, in level lines 5 apart or filled.
fn square(face: WorkingPlane, solid: bool) -> EntityType {
    let corners = [[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]].map(|[x, y]| Vector2::new(x, y));
    let mut hatch = Hatch::new();
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(corners.to_vec(), true)));
    hatch.paths.push(path);
    hatch.is_solid = solid;
    if !solid {
        hatch.pattern.name = "LINES".into();
        hatch.pattern.lines = vec![HatchPatternLine {
            angle: 0.0,
            base_point: Vector2::new(0.0, 2.5),
            offset: Vector2::new(0.0, 5.0),
            dash_lengths: Vec::new(),
        }];
    }
    face.place_entity(EntityType::Hatch(Box::new(hatch)))
}

/// The lines of a pattern run on the face it fills. On a wall they were lost and on
/// the roof they fell to the ground.
#[test]
fn a_pattern_on_a_face_plots_on_that_face() {
    let [right, up] = page_axes();
    let on_page = |at: DVec3| DVec2::new(at.dot(right), at.dot(up));
    for face in faces() {
        let (scene, _) = sheet(vec![square(face, false)]);
        let (lines, ..) = scene.viewport_plot_fills();
        assert_eq!(lines.len(), 1, "{}", face.z);
        let ends = lines[0].0.points.iter().filter(|p| p[0].is_finite());
        let (x, y) = (on_page(face.x), on_page(face.y));
        // Back to the face, along its own axes.
        let mut on_face: Vec<[i32; 2]> = ends
            .map(|p| {
                let from = DVec2::new(p[0].into(), p[1].into()) - on_page(face.origin - TARGET);
                let along = from.perp_dot(y) / x.perp_dot(y);
                let across = x.perp_dot(from) / x.perp_dot(y);
                [along, across].map(|v| (v * 100.0).round() as i32)
            })
            .collect();
        on_face.sort_unstable();
        let want: Vec<[i32; 2]> = [0, 2000]
            .into_iter()
            .flat_map(|x| [250, 750, 1250, 1750].map(|y| [x, y]))
            .collect();
        assert_eq!(on_face, want, "{}", face.z);
    }
}

/// One of each kind of what a face of the room can hold.
fn on_the_faces() -> Vec<EntityType> {
    let mut entities = vec![EntityType::Line(Line::from_points(
        Vector3::ZERO,
        Vector3::new(0.0, 0.0, 40.0),
    ))];
    for face in faces() {
        let circle = Circle::from_center_radius(Vector3::new(30.0, 30.0, 0.0), 5.0);
        let mut line = Text::with_value("ONE LINE", Vector3::new(3.0, 30.0, 0.0));
        line.height = 3.0;
        let mut lines = MText::with_value("A paragraph\\P{\\LUNDER} it", Vector3::new(3.0, 28.0, 0.0));
        lines.height = 3.0;
        let corner = |x, y| Vector3::new(x, y, 0.0);
        let solid = Solid::new(corner(25.0, 0.0), corner(35.0, 0.0), corner(25.0, 9.0), corner(35.0, 9.0));
        entities.extend(
            [
                EntityType::Circle(circle),
                EntityType::Text(Box::new(line)),
                EntityType::MText(Box::new(lines)),
                EntityType::Solid(Box::new(solid)),
            ]
            .map(|entity| face.place_entity(entity)),
        );
        entities.extend([square(face, false), square(face, true)]);
    }
    entities
}

type Places = Vec<Vec<[f32; 2]>>;

/// Where the lines, the fills and the letters of a wire are on the page. A circle
/// takes as many points as its page can show, so it goes by its box.
fn places(wire: &WireModel) -> Vec<[f32; 2]> {
    let letters = wire.text_verts.iter().map(|v| {
        let [x, y] = [0, 1].map(|i| v.pos[i] + v.pos_low[i]);
        [x, y]
    });
    let lines = wire.points.iter().chain(&wire.fill_tris).filter(|p| p[0].is_finite());
    let all: Vec<[f32; 2]> = lines.map(|p| [p[0], p[1]]).chain(letters).collect();
    if !wire.text_verts.is_empty() || wire.points.len() < 40 {
        return all;
    }
    let corner = |pick: fn(f32, f32) -> f32| {
        let corner = all.iter().copied().reduce(|a, b| [pick(a[0], b[0]), pick(a[1], b[1])]);
        corner.expect("points")
    };
    vec![corner(f32::min), corner(f32::max)]
}

/// The fills of a drawing come in no order.
fn sorted(mut fills: Places) -> Places {
    fills.sort_by_key(|points| points[0].map(|v| (v * 10.0).round() as i32));
    fills
}

#[track_caller]
fn assert_alike(got: &Places, want: &Places, what: &str) {
    assert!(want.iter().flatten().count() > 10, "{what}: nothing drawn");
    assert_eq!(got.len(), want.len(), "{what}");
    for (got, want) in got.iter().zip(want) {
        assert_eq!(got.len(), want.len(), "{what}");
        for (got, want) in got.iter().zip(want) {
            let off = (got[0] - want[0]).hypot(got[1] - want[1]);
            assert!(off < 0.01, "{what}: {got:?} is not {want:?}");
        }
    }
}

/// The Model tab plots what its camera shows as a viewport of that view does.
#[test]
fn the_model_tab_plots_as_a_viewport_with_its_view() {
    let (sheet, viewport) = sheet(on_the_faces());
    let camera = sheet.camera_for_viewport(viewport).expect("a camera");
    let mut model = Scene::new();
    for entity in on_the_faces() {
        model.add_entity(entity);
    }

    let wires = |wires: &[WireModel]| wires.iter().map(places).collect::<Places>();
    let (seen, none) = model.plot_wire_groups_seen(None, &[], Some(&camera));
    assert!(none.is_empty());
    let (_, want) = sheet.plot_wire_groups(None);
    assert_alike(&wires(&seen), &wires(&want), "lines, letters and solids");

    let patterns = |lines: &[(WireModel, f32)]| {
        sorted(lines.iter().map(|(wire, _)| places(wire)).collect())
    };
    let ring = |fill: &HatchModel| {
        fill.boundary.iter().copied().filter(|p| p[0].is_finite()).collect::<Vec<_>>()
    };
    let rings = |fills: &[HatchModel]| sorted(fills.iter().map(ring).collect());
    let (got_lines, got_fills, ..) = model.tab_view_fills(&camera, None);
    let (want_lines, want_fills, ..) = sheet.viewport_plot_fills();
    assert_alike(&patterns(&got_lines), &patterns(&want_lines), "patterns");
    assert_alike(&rings(&got_fills), &rings(&want_fills), "fills");
}

/// A 2-D solid plots filled where it faces the viewer. On the faces of the room it is
/// an outline, as on the screen (measured).
#[test]
fn a_solid_plots_filled_only_where_it_faces_the_viewer() {
    let [right, up] = page_axes();
    let facing = WorkingPlane::new(DVec3::new(-20.0, -20.0, 10.0), right, up);
    let corner = |x, y| Vector3::new(x, y, 0.0);
    let solid = Solid::new(corner(0.0, 0.0), corner(10.0, 0.0), corner(0.0, 9.0), corner(10.0, 9.0));
    let solids = || {
        let planes = faces().into_iter().chain([facing]);
        planes.map(|plane| plane.place_entity(EntityType::Solid(Box::new(solid.clone())))).collect::<Vec<_>>()
    };
    let (sheet, viewport) = sheet(solids());
    let camera = sheet.camera_for_viewport(viewport).expect("a camera");
    let mut model = Scene::new();
    for solid in solids() {
        model.add_entity(solid);
    }
    let (_, from_sheet) = sheet.plot_wire_groups(None);
    let (from_tab, _) = model.plot_wire_groups_seen(None, &[], Some(&camera));
    let (from_above, _) = model.plot_wire_groups(None);
    // From above only the one on the roof is seen straight on.
    for (what, wires) in [("sheet", from_sheet), ("tab", from_tab), ("plan", from_above)] {
        let names = |shown: fn(&WireModel) -> bool| {
            let names = wires.iter().filter(|wire| shown(wire)).map(|wire| wire.name.to_string());
            names.collect::<std::collections::BTreeSet<_>>()
        };
        assert_eq!(names(|wire| !wire.points.is_empty()).len(), 4, "{what}");
        assert_eq!(names(|wire| !wire.points.is_empty() && wire.line_weight_px > 0.0).len(), 3, "{what}");
        assert_eq!(names(|wire| !wire.fill_tris.is_empty()).len(), 1, "{what}");
    }
}

/// The faces of a shaded body plot in the light of the screen: the three of a box
/// seen isometrically differ. The headlight they had left them alike, and the white
/// of colour 7 came out black where it was full. A material may take light from behind.
#[test]
fn the_faces_of_a_shaded_box_are_told_apart() {
    for (color, two_sided, tones) in [
        (7, false, [18, 28, 71]),
        (1, false, [48, 58, 100]),
        (7, true, [36, 44, 71]),
        (1, true, [66, 74, 100]),
    ] {
        let body = crate::scene::model::solid_model::box_solid([0.0; 3], 10.0, 10.0, 10.0);
        let sat = crate::scene::convert::acis_export::solid_to_sat(&body.expect("a box"));
        let mut solid = Solid3D::new();
        solid.common.color = Color::from_index(color);
        solid.acis_data = AcisData::from_sat(&sat.expect("sat").to_sat_string());
        let mut scene = Scene::new();
        scene.add_entity(EntityType::Solid3D(Box::new(solid)));
        scene.populate_meshes_from_document();
        let mode = Some(ViewportRenderMode::GouraudShaded);
        let mut meshes = scene.meshes_arc().as_ref().clone();
        let material = std::sync::Arc::make_mut(&mut meshes[0]).material.as_mut();
        material.expect("a material").two_sided = two_sided;
        let faces = scene.mesh_plot_wires(&meshes, [-1.0, -1.0, 1.0], None, mode);
        let mut drawn: Vec<i32> =
            faces.iter().map(|face| (face.color[0] * 100.0).round() as i32).collect();
        drawn.sort_unstable();
        drawn.dedup();
        assert_eq!(drawn, tones, "colour {color}");
    }
}

/// What goes past the eye of a perspective plots as far as it is seen. It was lost
/// whole: the line, the lines of a pattern, a fill and a flat solid.
#[test]
fn what_passes_the_eye_plots_as_far_as_it_is_seen() {
    let mut scene = Scene::new();
    // A floor under an eye 10 before the origin, that goes on behind it.
    let corner = |x, y| Vector3::new(x, y, 0.0);
    let ends = [Vector3::new(0.0, 60.0, 0.0), Vector3::new(0.0, -60.0, 0.0)];
    let line = scene.add_entity(EntityType::Line(Line::from_points(ends[0], ends[1])));
    let solid = Solid::new(corner(2.0, -60.0), corner(4.0, -60.0), corner(2.0, 60.0), corner(4.0, 60.0));
    let solid = scene.add_entity(EntityType::Solid(Box::new(solid)));
    let floor = |filled| {
        let from = DVec3::new(-20.0, -10.0, 0.0);
        square(WorkingPlane::new(from, DVec3::Y, DVec3::NEG_X), filled)
    };
    for filled in [false, true] {
        scene.add_entity(floor(filled));
    }
    let mut camera = Scene::new().view_state.camera.borrow().clone();
    camera.projection = crate::scene::view::camera::Projection::Perspective;
    camera.rotation = crate::scene::view::camera::yaw_pitch_to_quat(0.0, 0.3, 0.0);
    (camera.target, camera.distance) = (DVec3::new(0.0, 0.0, 0.0), 5.0);

    let (wires, _) = scene.plot_wire_groups_seen(None, &[], Some(&camera));
    let of = |handle: Handle| {
        let name = handle.value().to_string();
        let wires = wires.iter().filter(move |wire| wire.name == name);
        wires.flat_map(places).collect::<Vec<_>>()
    };
    // The far end is above the middle of the page and the near one far under it.
    for at in [of(line), of(solid)] {
        assert!(at.iter().any(|at| at[1] > 0.0), "{at:?}");
        assert!(at.iter().any(|at| at[1] < -20.0), "{at:?}");
    }
    let (lines, fills, ..) = scene.tab_view_fills(&camera, None);
    assert_eq!((lines.len(), fills.len()), (1, 1));
    let low = |points: Vec<[f32; 2]>| points.iter().fold(0.0f32, |low, at| low.min(at[1]));
    assert!(low(places(&lines[0].0)) < -20.0);
    assert!(low(fills[0].boundary.iter().copied().filter(|at| at[0].is_finite()).collect()) < -20.0);
}
