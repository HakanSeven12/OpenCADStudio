//! Properties rows that read their own text read it with the row's kind:
//! dimension sizes and the OLE sides are lengths, dimension scales and the
//! OLE scales are factors, the leader's vertices are lengths and its
//! direction vectors are factors.

use crate::app::{Message, OpenCADStudio};
use crate::entities::dim_override;
use crate::ui::properties::PropMsg;
use document::entities::{Dimension, DimensionLinear, Leader, Ole2Frame};
use document::types::Vector3;
use document::EntityType;

/// A new drawing in millimetres, with this thread's unit context read from it.
fn millimetre_drawing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 4;
    // An update seeds this thread's unit context from the drawing.
    let _ = app.update(Message::CommandInput(String::new()));
    app
}

fn select(app: &mut OpenCADStudio, handle: document::Handle) {
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(handle, true);
    app.tabs[i].selected_handle = Some(handle);
    app.refresh_properties();
}

fn commit(app: &mut OpenCADStudio, field: &'static str, value: &str) {
    let _ = app.update(Message::Prop(PropMsg::GeomInput {
        field,
        value: value.into(),
    }));
    let _ = app.update(Message::Prop(PropMsg::GeomCommit(field)));
}

#[test]
fn a_dimension_row_reads_a_size_as_a_length_and_a_scale_as_a_factor() {
    let mut app = millimetre_drawing();
    let i = app.active_tab;
    let dim = DimensionLinear::horizontal(Vector3::ZERO, Vector3::new(20.0, 0.0, 0.0));
    let dimension = app.tabs[i]
        .scene
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(dim))));
    select(&mut app, dimension);
    let real = |app: &OpenCADStudio, field: &str| {
        let entity = app.tabs[i]
            .scene
            .session
            .document
            .get_entity(dimension)
            .unwrap();
        dim_override::real(
            &entity.common().extended_data,
            dim_override::property_real_code(field).unwrap(),
        )
    };
    commit(&mut app, "dim_arrow_size", "2cm");
    assert_eq!(real(&app, "dim_arrow_size"), Some(20.0));
    commit(&mut app, "dim_text_height", "=5/2");
    assert_eq!(real(&app, "dim_text_height"), Some(2.5));
    commit(&mut app, "dim_scale_linear", "=3/2");
    assert_eq!(real(&app, "dim_scale_linear"), Some(1.5));
    commit(&mut app, "dim_scale_linear", "2m");
    assert_eq!(
        real(&app, "dim_scale_linear"),
        Some(1.5),
        "a length is no scale"
    );
    // The center mark size keeps the sign that says mark or line.
    let document = &mut app.tabs[i].scene.session.document;
    assert!(dim_override::set_property(
        document,
        dimension,
        "dim_center_size",
        "1cm"
    ));
    let entity = document.get_entity(dimension).unwrap();
    let center = dim_override::real(&entity.common().extended_data, dim_override::DIMCEN);
    assert_eq!(center.map(f64::abs), Some(10.0));
}

#[test]
fn an_ole_side_is_a_length_and_its_scale_a_factor() {
    let mut app = millimetre_drawing();
    let i = app.active_tab;
    let mut ole = Ole2Frame::new();
    crate::entities::ole2frame::set_size(&mut ole, 10.0, 10.0);
    let handle = app.tabs[i]
        .scene
        .add_entity(EntityType::Ole2Frame(Box::new(ole)));
    let size = |app: &OpenCADStudio| match app.tabs[i].scene.session.document.get_entity(handle) {
        Some(EntityType::Ole2Frame(ole)) => {
            let (_, w, h) = crate::entities::ole2frame::frame_box(ole);
            (w, h)
        }
        _ => panic!("the OLE object is gone"),
    };
    app.resize_ole_frames(i, &[handle], "ole_width", "2cm");
    assert!((size(&app).0 - 20.0).abs() < 1e-9, "{:?}", size(&app));
    // A scale is a percent factor: a unit name does not change the size.
    let before = size(&app);
    app.resize_ole_frames(i, &[handle], "ole_scale_height", "2m");
    assert_eq!(size(&app), before);
}

#[test]
fn a_leader_vertex_is_a_length_and_its_normal_a_factor() {
    let _app = millimetre_drawing();
    let mut leader = Leader::new();
    leader.vertices = vec![Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0)];
    let mut entity = EntityType::Leader(Box::new(leader));
    let apply = |entity: &mut EntityType, field: &str, value: &str| {
        crate::entities::dispatch::apply_geom_prop(entity, field, value);
    };
    apply(&mut entity, "vertex_x", "2cm");
    apply(&mut entity, "normal_z", "=1/2");
    apply(&mut entity, "normal_x", "2m");
    let EntityType::Leader(leader) = &entity else {
        unreachable!()
    };
    assert_eq!(leader.vertices[0].x, 20.0);
    assert_eq!(leader.normal.z, 0.5);
    assert_eq!(leader.normal.x, 0.0, "a length is no vector part");
}
