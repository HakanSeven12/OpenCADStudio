//! A Rotate action whose selection holds a Linear parameter carries that
//! parameter, and with it the Stretch the parameter drives: the arrow follows
//! the rotated bar, a stretch pulls along the rotated bar, and the bar keeps
//! its shape whichever grip moves first.
use super::*;
use crate::scene::{block_distance_parameter as distance, Scene};

type Segment = (DVec3, DVec3);

/// A bar along X from 0 to 10, one unit thick, with an end cap at x = 10.
/// Linear 0..10 stretches the end; Rotation about the origin rotates all of
/// it, the Linear parameter and its grips included.
fn bar() -> (Document, Handle, Handle, Handle) {
    let mut scene = Scene::new();
    let line = |a: (f64, f64), b: (f64, f64)| {
        EntityType::Line(document::entities::Line::from_points(
            Vector3::new(a.0, a.1, 0.),
            Vector3::new(b.0, b.1, 0.),
        ))
    };
    scene.define_block_raw(
        "BAR",
        Vector3::ZERO,
        vec![
            line((0., 0.), (10., 0.)),
            line((0., 1.), (10., 1.)),
            line((10., 0.), (10., 1.)),
        ],
    );
    let br = scene.session.document.block_records.get("BAR").unwrap();
    let (def, members) = (br.handle, br.entity_handles.clone());
    let mut doc = scene.session.document;
    let linear = distance::create(
        &mut doc,
        def,
        distance::Kind::Linear,
        Vector3::ZERO,
        Vector3::new(10., 0., 0.),
        Vector3::new(5., -2., 0.),
    )
    .unwrap();
    create_with_frame(
        &mut doc,
        def,
        Kind::Stretch,
        linear,
        &members,
        DVec3::new(11., 3., 0.),
        Some([DVec3::new(9., -1., 0.), DVec3::new(11., 2., 0.)]),
    )
    .unwrap();
    let rotation = super::super::block_orientation_parameter::create(
        &mut doc,
        def,
        super::super::block_orientation_parameter::Kind::Rotation,
        Vector3::ZERO,
        Vector3::new(8., 0., 0.),
        Vector3::new(8., 0., 0.),
    )
    .unwrap();
    let rotate = create(&mut doc, def, Kind::Rotate, rotation, &members, DVec3::ZERO).unwrap();
    // Other CAD programs save the Linear parameter and its grips in the
    // Rotate selection; the authoring tools here do not offer that yet.
    let grips = super::super::block_grips::config::locations(&doc, def, linear)
        .unwrap()
        .into_iter()
        .map(|grip| grip.handle)
        .collect::<Vec<_>>();
    let Some(ObjectType::DynamicBlock(object)) = doc.objects.get_mut(&rotate) else {
        panic!()
    };
    let DynamicBlockData::RotateAction(action) = &mut object.data else {
        panic!()
    };
    action.action.action.dependencies.push(linear);
    action.action.action.dependencies.extend(grips);
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "BAR",
            Vector3::ZERO,
        ))))
        .unwrap();
    (doc, insert, linear, rotation)
}

fn segments(doc: &Document, insert: Handle) -> Vec<Segment> {
    let EntityType::Insert(reference) = doc.get_entity(insert).unwrap() else {
        panic!()
    };
    doc.block_records
        .get(&reference.block_name)
        .unwrap()
        .entity_handles
        .iter()
        .filter_map(|h| match doc.get_entity(*h) {
            Some(EntityType::Line(line)) => Some((v(line.start), v(line.end))),
            _ => None,
        })
        .collect()
}

fn assert_shape(doc: &Document, insert: Handle, expected: &[Segment]) {
    let actual = segments(doc, insert);
    let same = |a: &Segment, b: &Segment| {
        (a.0.distance(b.0) < 1e-6 && a.1.distance(b.1) < 1e-6)
            || (a.0.distance(b.1) < 1e-6 && a.1.distance(b.0) < 1e-6)
    };
    assert!(
        actual.len() == expected.len()
            && expected.iter().all(|e| actual.iter().any(|a| same(a, e))),
        "block geometry {actual:?}, expected {expected:?}"
    );
}

/// The bar rotated by 90 degrees about the origin with the given length.
fn upright(length: f64) -> Vec<Segment> {
    vec![
        (DVec3::ZERO, DVec3::new(0., length, 0.)),
        (DVec3::new(-1., 0., 0.), DVec3::new(-1., length, 0.)),
        (DVec3::new(0., length, 0.), DVec3::new(-1., length, 0.)),
    ]
}

fn parameter(doc: &Document, insert: Handle, handle: Handle) -> Parameter {
    let def = instance::definition(doc, insert).unwrap();
    all_parameters(doc, def)
        .into_iter()
        .find(|p| p.handle == handle)
        .unwrap()
}

fn arrow(doc: &Document, insert: Handle, linear: Handle) -> DVec3 {
    let p = parameter(doc, insert, linear);
    let def = instance::definition(doc, insert).unwrap();
    let value = instance::value(doc, insert, &p).unwrap();
    let grips = crate::scene::block_grips::runtime::grips(doc, def, &p, value);
    grips.iter().find(|g| g.role == 1).unwrap().point
}

#[test]
fn rotating_a_bar_carries_its_stretch_arrow_and_keeps_the_bar_straight() {
    let (doc, insert, linear, rotation) = bar();
    let doc = instance::evaluate(&doc, insert, rotation, DVec3::new(0., 8., 0.))
        .unwrap()
        .unwrap();
    assert_shape(&doc, insert, &upright(10.));
    let end = instance::frame(&doc, insert, &parameter(&doc, insert, linear))
        .unwrap()
        .end;
    assert!(
        end.distance(DVec3::new(0., 10., 0.)) < 1e-6,
        "the Linear end stays at {end:?} after the rotation"
    );
    assert!(
        arrow(&doc, insert, linear).distance(DVec3::new(0., 10., 0.)) < 1e-6,
        "the stretch arrow sits at {:?}",
        arrow(&doc, insert, linear)
    );
}

#[test]
fn a_stretch_after_a_rotation_pulls_along_the_rotated_bar() {
    let (doc, insert, linear, rotation) = bar();
    let doc = instance::evaluate(&doc, insert, rotation, DVec3::new(0., 8., 0.))
        .unwrap()
        .unwrap();
    let doc = instance::evaluate(&doc, insert, linear, DVec3::new(0., 15., 0.))
        .unwrap()
        .unwrap();
    assert_shape(&doc, insert, &upright(15.));
    let circle = instance::frame(&doc, insert, &parameter(&doc, insert, rotation))
        .unwrap()
        .end;
    assert!(
        circle.distance(DVec3::new(0., 8., 0.)) < 1e-6,
        "the rotation grip moved to {circle:?}"
    );
    // Rotating back keeps the stretched length.
    let doc = instance::evaluate(&doc, insert, rotation, DVec3::new(8., 0., 0.))
        .unwrap()
        .unwrap();
    assert_shape(
        &doc,
        insert,
        &[
            (DVec3::ZERO, DVec3::new(15., 0., 0.)),
            (DVec3::new(0., 1., 0.), DVec3::new(15., 1., 0.)),
            (DVec3::new(15., 0., 0.), DVec3::new(15., 1., 0.)),
        ],
    );
    assert!(arrow(&doc, insert, linear).distance(DVec3::new(15., 0., 0.)) < 1e-6);
}

#[test]
fn an_unturned_frame_from_an_earlier_save_follows_the_rotation() {
    let (doc, insert, linear, rotation) = bar();
    let mut doc = instance::evaluate(&doc, insert, rotation, DVec3::new(0., 8., 0.))
        .unwrap()
        .unwrap();
    // Earlier builds stored the carried frame along its definition.
    let p = parameter(&doc, insert, linear);
    let unturned = instance::ParameterFrame {
        base: DVec3::ZERO,
        end: DVec3::new(10., 0., 0.),
    };
    instance::save_frame(&mut doc, insert, &p, unturned).unwrap();
    assert!(
        arrow(&doc, insert, linear).distance(DVec3::new(0., 10., 0.)) < 1e-6,
        "the stretch arrow sits at {:?}",
        arrow(&doc, insert, linear)
    );
    let doc = instance::evaluate(&doc, insert, linear, DVec3::new(0., 15., 0.))
        .unwrap()
        .unwrap();
    assert_shape(&doc, insert, &upright(15.));
}
