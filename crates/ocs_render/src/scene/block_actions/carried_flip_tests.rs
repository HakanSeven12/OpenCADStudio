//! A Flip whose axis a Stretch carries reflects across the axis where the edit
//! puts it, not where the edit before left it (#5309).
use super::*;
use crate::scene::{block_orientation_parameter as orientation, Scene};
use document::objects::BlockStretchCode;

/// A line above a Flip axis; the Point at the origin moves both.
#[test]
fn a_flip_reflects_across_the_axis_the_same_edit_moved() {
    let mut scene = Scene::new();
    let line = document::entities::Line::from_points(Vector3::new(0., 1., 0.), Vector3::new(2., 1., 0.));
    scene.define_block_raw("LABEL", Vector3::ZERO, vec![EntityType::Line(line)]);
    let record = scene.session.document.block_records.get("LABEL").unwrap();
    let (def, members) = (record.handle, record.entity_handles.clone());
    let mut doc = scene.session.document;
    let point = crate::scene::block_point_parameter::create(&mut doc, def, Vector3::ZERO, Vector3::ZERO).unwrap();
    let frame = Some([DVec3::new(-1., -1., 0.), DVec3::new(5., 2., 0.)]);
    let stretch =
        create_with_frame(&mut doc, def, Kind::Stretch, point, &members, DVec3::new(6., 3., 0.), frame).unwrap();
    let flip = orientation::create(
        &mut doc,
        def,
        orientation::Kind::Flip,
        Vector3::ZERO,
        Vector3::new(4., 0., 0.),
        Vector3::new(4., 0., 0.),
    )
    .unwrap();
    create(&mut doc, def, Kind::Flip, flip, &members, DVec3::ZERO).unwrap();
    let id = all_parameters(&doc, def).iter().find(|p| p.handle == flip).unwrap().id;
    let Some(ObjectType::DynamicBlock(object)) = doc.objects.get_mut(&stretch) else {
        panic!()
    };
    let DynamicBlockData::StretchAction(action) = &mut object.data else {
        panic!()
    };
    action.action.dependencies.push(flip);
    action.codes.push(BlockStretchCode { code: id, indexes: vec![0, 1] });
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new("LABEL", Vector3::ZERO))))
        .unwrap();
    let height = |doc: &Document| {
        let Some(EntityType::Insert(reference)) = doc.get_entity(insert) else { panic!() };
        let members = &doc.block_records.get(&reference.block_name).unwrap().entity_handles;
        members
            .iter()
            .find_map(|h| match doc.get_entity(*h) {
                Some(EntityType::Line(line)) => Some(line.start.y),
                _ => None,
            })
            .unwrap()
    };

    let mut doc = instance::evaluate_value(&doc, insert, flip, Value::Flip(true)).unwrap().unwrap();
    assert!((height(&doc) + 1.).abs() < 1e-9, "{}", height(&doc));
    for y in [5., 2.] {
        let to = Value::Point(DVec3::new(0., y, 0.));
        doc = instance::evaluate_value(&doc, insert, point, to).unwrap().unwrap();
        assert!((height(&doc) - (y - 1.)).abs() < 1e-9, "{y}: {}", height(&doc));
    }
}
