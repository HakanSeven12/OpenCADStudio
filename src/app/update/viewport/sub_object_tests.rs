//! Parts of objects picked with Ctrl: which kinds (SELECTIONMODES), the parts
//! Tab steps through, and what the commands make of them.

use super::selection_cycle_hover_tests::*;
use super::*;
use document::entities::{Circle, LwPolyline, Polyline3D, Solid3D};
use document::types::{Vector2, Vector3};
use document::EntityType;

const VERTEX: usize = crate::scene::SUB_PART_VERTEX as usize;

fn add(app: &mut OpenCADStudio, entity: EntityType) -> Handle {
    let i = app.active_tab;
    app.tabs[i].scene.add_entity(entity)
}

fn route(app: &mut OpenCADStudio) -> Handle {
    let points = [[0.0, 5.0, 0.0], [5.0, 5.0, 30.0], [10.0, 5.0, 0.0]];
    let points = points.map(|p| Vector3::new(p[0], p[1], p[2])).to_vec();
    add(app, EntityType::Polyline3D(Box::new(Polyline3D::from_points(points))))
}

fn cube(app: &mut OpenCADStudio) -> Handle {
    let body = crate::scene::model::solid_model::box_solid([5.0, 5.0, 0.0], 6.0, 6.0, 6.0).expect("box");
    let sat = crate::scene::convert::acis_export::solid_to_sat(&body).expect("sat");
    let mut solid = Solid3D::new();
    solid.acis_data = document::entities::AcisData::from_sat(&sat.to_sat_string());
    let handle = add(app, EntityType::Solid3D(Box::new(solid)));
    let i = app.active_tab;
    app.tabs[i].scene.populate_meshes_from_document();
    handle
}

fn ctrl_click(app: &mut OpenCADStudio, x: f64, y: f64) {
    let at = screen(app, x, y);
    app.keys.ctrl_down = true;
    rest(app, at);
    click(app, at);
    app.keys.ctrl_down = false;
}

fn segments(app: &OpenCADStudio, handle: Handle) -> Vec<usize> {
    let session = &app.tabs[app.active_tab].scene.session;
    session.picked_segments(handle).map_or(Vec::new(), |keys| keys.iter().copied().collect())
}

fn parts(app: &OpenCADStudio, handle: Handle) -> usize {
    app.tabs[app.active_tab].scene.session.picked_parts(handle).map_or(0, |parts| parts.len())
}

#[test]
fn ctrl_click_takes_a_segment_or_a_vertex_of_a_3d_polyline() {
    let mut app = drawing();
    let route = route(&mut app);
    ctrl_click(&mut app, 2.5, 5.0);
    assert_eq!(segments(&app, route), [0]);
    ctrl_click(&mut app, 2.5, 5.0);
    assert!(selected(&app).is_empty(), "picked again it is dropped");
    ctrl_click(&mut app, 5.0, 5.0);
    assert_eq!(segments(&app, route), [1 | VERTEX]);

    // With vertices off the same place is a segment.
    let _ = app.run_command_line("DESELECT");
    let _ = app.run_command_line("SELECTIONMODES 1");
    ctrl_click(&mut app, 5.0, 5.0);
    assert_eq!(segments(&app, route).len(), 1);
    assert_eq!(segments(&app, route)[0] & VERTEX, 0);
    // And with 0 Ctrl+click has no parts to take.
    let _ = app.run_command_line("DESELECT");
    let _ = app.run_command_line("SELECTIONMODES 0");
    ctrl_click(&mut app, 2.5, 5.0);
    assert!(segments(&app, route).is_empty());
}

#[test]
fn tab_steps_through_the_parts_ctrl_showed() {
    let mut app = drawing();
    let cube = cube(&mut app);
    let _ = app.run_command_line("SELECTIONMODES 2");
    let at = screen(&app, 5.0, 5.0);
    app.keys.ctrl_down = true;
    rest(&mut app, at);
    let top = app.tabs[app.active_tab].scene.part_hover().expect("the top face glows");
    assert_eq!(top.0, cube);
    assert_eq!(app.status_ui.cycle_parts.len(), 2, "the top and the bottom");
    app.keys.ctrl_down = false;
    rest(&mut app, at);
    tab(&mut app);
    let bottom = app.tabs[app.active_tab].scene.part_hover().expect("the bottom face glows");
    assert_ne!(bottom, top);
    click(&mut app, at);
    let picked = app.tabs[app.active_tab].scene.session.picked_parts(cube).expect("a face");
    assert_eq!(picked.keys().copied().collect::<Vec<_>>(), [bottom.1]);
}

#[test]
fn qselect_takes_the_parts_of_what_it_finds() {
    let mut app = drawing();
    let route = route(&mut app);
    let cube = cube(&mut app);
    let _ = app.run_command_line("QSELECT EDGES LAYER 0");
    assert_eq!(segments(&app, route), [0, 1]);
    assert_eq!(parts(&app, cube), 12);
    let _ = app.run_command_line("QSELECT FACES LAYER 0");
    assert_eq!(selected(&app), [cube], "a polyline has no faces");
    assert_eq!(parts(&app, cube), 6);
}

#[test]
fn a_picked_edge_starts_filletedge_and_a_picked_corner_moves() {
    let mut app = drawing();
    let cube = cube(&mut app);
    let volume = |app: &mut OpenCADStudio| {
        let scene = &mut app.tabs[app.active_tab].scene;
        scene.restore_solid_models(&[cube]);
        ocs_solid::model::volume(&scene.models.solid_models[&cube]).unwrap()
    };
    // The middle of the top's right edge.
    ctrl_click(&mut app, 7.99, 5.0);
    assert_eq!(parts(&app, cube), 1);
    let _ = app.run_command_line("FILLETEDGE");
    let command = app.tabs[app.active_tab].active_cmd.as_mut().expect("FILLETEDGE runs");
    assert!(!command.on_preview_wires(glam::DVec3::ZERO).is_empty(), "the edge is in");
    let _ = app.feed_command(crate::command::StepInput::Escape);

    let _ = app.run_command_line("DESELECT");
    let before = volume(&mut app);
    ctrl_click(&mut app, 7.99, 7.99);
    assert_eq!(parts(&app, cube), 1);
    let _ = app.run_command_line("MOVE 0,0,0 1,1,1");
    assert!(volume(&mut app) > before + 1.0);
}

/// A square in a circle, SELECTIONMODES `modes`, and Ctrl+click in the square.
fn click_in_square(modes: u8) -> OpenCADStudio {
    let mut app = drawing();
    let mut circle = Circle::new();
    circle.center = Vector3::new(5.0, 5.0, 0.0);
    circle.radius = 4.0;
    add(&mut app, EntityType::Circle(circle));
    let mut square = LwPolyline::from_points(
        [[4.0, 4.0], [6.0, 4.0], [6.0, 6.0], [4.0, 6.0]].map(|p| Vector2::new(p[0], p[1])).to_vec(),
    );
    square.is_closed = true;
    add(&mut app, EntityType::LwPolyline(square));
    let _ = app.run_command_line(&format!("SELECTIONMODES {modes}"));
    ctrl_click(&mut app, 5.0, 5.0);
    app
}

#[test]
fn a_closed_area_is_picked_only_when_its_mode_is_on() {
    let areas = |app: &OpenCADStudio| app.tabs[app.active_tab].scene.session.selection_set.boundaries.len();
    assert_eq!(areas(&click_in_square(11)), 0);
    let mut app = click_in_square(15);
    assert_eq!(areas(&app), 1);
    // PRESSPULL starts with it: the height makes the solid.
    let _ = app.run_command_line("PRESSPULL 3");
    let document = &app.tabs[app.active_tab].scene.session.document;
    assert_eq!(document.entities().filter(|e| matches!(e, EntityType::Solid3D(_))).count(), 1);
}

#[test]
fn a_material_goes_to_the_picked_face_alone_and_stays_there() {
    let mut app = drawing();
    let cube = cube(&mut app);
    let i = app.active_tab;
    let document = &mut app.tabs[i].scene.session.document;
    let oak = document.allocate_handle();
    let mut material = document::objects::Material::new();
    (material.handle, material.name) = (oak, "Oak".into());
    document.objects.insert(oak, document::objects::ObjectType::Material(Box::new(material)));
    let choose = |app: &mut OpenCADStudio, value: &str| {
        let message = crate::ui::properties::PropMsg::GeomChoiceChanged { field: "material", value: value.into() };
        let _ = app.update(Message::Prop(message));
    };
    let named = |app: &OpenCADStudio| {
        let entity = app.tabs[i].scene.session.document.get_entity(cube).unwrap();
        assert_eq!(entity.common().material_handle, None, "the object keeps its own");
        crate::entities::acis_import::materials_named(entity)
    };
    ctrl_click(&mut app, 5.0, 5.0);
    assert_eq!(parts(&app, cube), 1);
    let picked = app.tabs[i].scene.session.picked_parts(cube).expect("the face");
    let at = glam::DVec3::from_array(*picked.values().next().expect("where"));
    choose(&mut app, "Oak");
    assert_eq!(named(&app), [oak]);
    // Another edit of the solid and PURGE leave it.
    let request = crate::command::SolidEditRequest {
        handle: cube,
        picks: vec![crate::command::FacePick::Add(at)],
        action: crate::command::SolidEditAction::ColorFaces(document::types::Color::from_index(1)),
    };
    let _ = app.solid_edit(request);
    assert_eq!(named(&app), [oak]);
    let _ = app.run_command_line("-PURGE MATERIALS * N");
    assert!(app.tabs[i].scene.session.document.objects.contains_key(&oak));
    let _ = app.run_command_line("DESELECT");
    ctrl_click(&mut app, 5.0, 5.0);
    choose(&mut app, "ByLayer");
    assert_eq!(named(&app), []);
}
