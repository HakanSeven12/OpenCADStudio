//! A road sign on an arm: its fills follow a Polar Stretch whole, and a Flip
//! puts its texts where the mirror puts what they show (#4965).
use super::*;
use crate::scene::{
    block_distance_parameter as distance, block_orientation_parameter as orientation, Scene,
};
use document::entities::{
    AttributeDefinition, AttributeEntity, BoundaryEdge, BoundaryPath, CircularArcEdge, Hatch,
    Insert,
};
use document::types::Vector2;

fn define(name: &str, member: EntityType) -> (Document, Handle, Vec<Handle>) {
    let mut scene = Scene::new();
    scene.define_block_raw(name, Vector3::ZERO, vec![member]);
    let record = scene.session.document.block_records.get(name).unwrap();
    let (definition, members) = (record.handle, record.entity_handles.clone());
    (scene.session.document, definition, members)
}

/// The first object of the block `insert` shows that `pick` takes.
fn shown<T>(doc: &Document, insert: Handle, pick: impl Fn(&EntityType) -> Option<T>) -> T {
    let Some(EntityType::Insert(reference)) = doc.get_entity(insert) else { panic!() };
    let members = &doc.block_records.get(&reference.block_name).unwrap().entity_handles;
    members.iter().find_map(|h| doc.get_entity(*h).and_then(&pick)).unwrap()
}

#[test]
fn a_ring_follows_a_polar_stretch_with_both_its_circles() {
    let mut ring = Hatch::solid();
    for radius in [0.5, 0.4] {
        let mut path = BoundaryPath::external();
        path.add_edge(BoundaryEdge::CircularArc(CircularArcEdge {
            center: Vector2::new(12., 3.),
            radius,
            start_angle: 0.,
            end_angle: std::f64::consts::TAU,
            counter_clockwise: true,
        }));
        ring.paths.push(path);
    }
    let (mut doc, definition, members) = define("ARM", EntityType::Hatch(Box::new(ring)));
    let (base, end) = (Vector3::new(2., 3., 0.), Vector3::new(12., 3., 0.));
    let arm = distance::create(&mut doc, definition, distance::Kind::Polar, base, end, end).unwrap();
    let frame = [DVec3::new(10., 2., 0.), DVec3::new(13., 5., 0.)];
    let place = ActionPlace { location: DVec3::new(20., 0., 0.), frame: Some(&frame), array_offsets: None };
    let action = create_with_frame_points(
        &mut doc, definition, Kind::PolarStretch, arm, Some(XyKeyPoint::End), &members, place,
    )
    .unwrap();
    // Other programs bind a hatch the frame holds by its first corner alone.
    let Some(ObjectType::DynamicBlock(object)) = doc.objects.get_mut(&action) else { panic!() };
    let DynamicBlockData::PolarStretchAction(polar) = &mut object.data else { panic!() };
    polar.bindings = vec![document::objects::BlockStretchHandle { handle: members[0], indexes: vec![0] }];
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(Insert::new("ARM", Vector3::ZERO))))
        .unwrap();

    // A quarter turn, and twice as long.
    let to = Value::Frame { base: v(base), end: DVec3::new(2., 23., 0.) };
    let doc = instance::evaluate_value(&doc, insert, arm, to).unwrap().unwrap();
    let centers = shown(&doc, insert, |e| match e {
        EntityType::Hatch(_) => stretch::control_points(e).ok(),
        _ => None,
    });
    assert_eq!(centers.len(), 2);
    for center in centers {
        assert!(center.distance(DVec3::new(2., 23., 0.)) < 1e-9, "{center}");
    }
}

#[test]
fn a_flipped_attribute_is_placed_by_the_text_it_shows() {
    let start = |tag: &str| {
        let mut code = AttributeDefinition::new(tag.into(), "Code".into(), "Default".into());
        code.insertion_point = Vector3::new(5., 1., 0.);
        code.alignment_point = Vector3::new(8., 1., 0.);
        code.height = 1.;
        code.horizontal_alignment = document::entities::HorizontalAlignment::Right;
        let mut value = AttributeEntity::new(tag.into(), "R-20".into());
        (value.insertion_point, value.alignment_point) = (code.insertion_point, code.alignment_point);
        (value.height, value.horizontal_alignment) = (code.height, code.horizontal_alignment);
        let (mut doc, definition, members) =
            define("SIGN", EntityType::AttributeDefinition(Box::new(code)));
        let (base, end) = (Vector3::ZERO, Vector3::new(0., 4., 0.));
        let flip =
            orientation::create(&mut doc, definition, orientation::Kind::Flip, base, end, end).unwrap();
        create(&mut doc, definition, Kind::Flip, flip, &members, DVec3::ZERO).unwrap();
        let mut reference = Insert::new("SIGN", Vector3::ZERO);
        reference.attributes.push(value);
        let insert = doc.add_entity(EntityType::Insert(Box::new(reference))).unwrap();
        let doc = instance::evaluate_value(&doc, insert, flip, Value::Flip(true)).unwrap().unwrap();
        shown(&doc, insert, |e| match e {
            EntityType::AttributeDefinition(a) => Some(a.alignment_point.x),
            _ => None,
        })
    };
    // The same text stands at the same place, whatever its tag is called.
    let of_its_own_length = start("R-20");
    for tag in ["I", "A-VERY-LONG-TAG"] {
        let x = start(tag);
        assert!((x - of_its_own_length).abs() < 1e-6, "{tag}: {x}, not {of_its_own_length}");
    }
    assert!((-8.0..-3.0).contains(&of_its_own_length), "{of_its_own_length}");
}
