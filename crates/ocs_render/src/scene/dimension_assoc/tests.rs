use super::*;
use document::entities::{Circle, DimensionDiameter};

#[test]
fn indexed_origins_keep_document_order_z_and_degenerate_sources_after_edits() {
    use document::entities::{DimensionAligned, Line};

    let mut scene = Scene::new();
    let a = Vector3::ZERO;
    let b = Vector3::new(10.0, 0.0, 0.0);
    let line = |p, q| EntityType::Line(Line::from_points(p, q));
    scene.add_entity(line(
        Vector3::new(0.0, 0.0, 1.0),
        Vector3::new(10.0, 0.0, 1.0),
    ));
    let first = scene.add_entity(line(a, Vector3::new(2.0, 0.0, 0.0)));
    let second = scene.add_entity(line(a, Vector3::new(-2.0, 0.0, 0.0)));
    let point = scene.add_entity(line(b, b));
    let dim = scene.add_entity(EntityType::Dimension(Box::new(Dimension::Aligned(
        DimensionAligned::new(a, b),
    ))));
    let expected = vec![Some(first), Some(point)];
    assert_eq!(scene.infer_dimension_sources(dim), expected);
    assert!(scene.caches.entity_index_cache.borrow().is_none());
    drop(scene.entity_index());
    assert_eq!(scene.infer_dimension_sources(dim), expected);

    let mut moved = scene.session.document.get_entity(first).unwrap().clone();
    let EntityType::Line(ref mut l) = moved else {
        unreachable!()
    };
    l.start.x = 1.0;
    assert!(scene.update_entity(moved));
    assert_eq!(
        scene.infer_dimension_sources(dim),
        vec![Some(second), Some(point)]
    );
}

#[test]
fn indexed_linear_keeps_a_solid_feature_outside_its_bounds() {
    use document::entities::{DimensionLinear, Line};
    let mut scene = Scene::new();
    let body = ocs_solid::model::make_box([100., 0., 0.], [1., 1., 1.]).unwrap();
    let solid = scene.add_entity(
        crate::entities::acis_import::painted_body_entity(&body, None, &[], false).unwrap(),
    );
    // Just beyond the box but within the feature's relative tolerance.
    let a = Vector3::new(100. - 1e-5, 0., 0.);
    let b = Vector3::new(104., 0., 0.);
    let line = scene.add_entity(EntityType::Line(Line::from_points(a, b)));
    let dim = scene.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(
        DimensionLinear::new(a, b),
    ))));
    let expected = vec![Some(solid), Some(line)];
    assert_eq!(scene.infer_dimension_sources(dim), expected);
    drop(scene.entity_index());
    assert_eq!(scene.infer_dimension_sources(dim), expected);
}

#[test]
fn indexed_origins_keep_trimmed_axes_and_skip_block_members() {
    use document::entities::{DimensionLinear, Ellipse, Line};

    let mut scene = Scene::new();
    let a = Vector3::new(-4., 0., 0.);
    let b = Vector3::new(8., 0., 0.);
    let line = || EntityType::Line(Line::from_points(a, b));
    scene.define_block_raw("Other", Vector3::ZERO, vec![line()]);
    drop(scene.entity_index());

    // The negative major axis is an association point beyond this arc.
    let mut arc = Ellipse::new();
    arc.major_axis = Vector3::new(4., 0., 0.);
    arc.minor_axis_ratio = 0.5;
    arc.start_parameter = 0.;
    arc.end_parameter = std::f64::consts::FRAC_PI_2;
    let axis = scene.add_entity(EntityType::Ellipse(Box::new(arc)));
    let segment = scene.add_entity(line());
    let dim = scene.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(
        DimensionLinear::new(a, b),
    ))));
    assert_eq!(
        scene.infer_dimension_sources(dim),
        vec![Some(axis), Some(segment)]
    );
    scene.erase_entities(&[axis]);
    assert_eq!(scene.infer_dimension_sources(dim), vec![Some(segment); 2]);
    scene.bump_geometry();
    assert_eq!(scene.infer_dimension_sources(dim), vec![Some(segment); 2]);
    assert!(scene.cached_entity_index().is_none());
}

#[test]
fn diameter_angle_sync_records_the_association_for_undo() {
    let mut scene = Scene::new();
    let circle = scene.add_entity(EntityType::Circle(Circle::from_center_radius(
        Vector3::ZERO,
        5.0,
    )));
    let dimension = scene.add_entity(EntityType::Dimension(Box::new(Dimension::Diameter(
        DimensionDiameter::new(Vector3::new(5.0, 0.0, 0.0), Vector3::new(-5.0, 0.0, 0.0)),
    ))));
    scene.attach_dimension_association(dimension, vec![Some(circle)]);
    let association = scene
        .session
        .document
        .objects
        .iter()
        .find_map(|(handle, object)| match object {
            ObjectType::Associative(object)
                if matches!(
                    object.data,
                    AssociativeData::DimensionAssociation(ref association)
                        if association.dimension == dimension
                ) =>
            {
                Some(*handle)
            }
            _ => None,
        })
        .expect("diameter association");

    scene.begin_undo_recording();
    let Some(Dimension::Diameter(diameter)) = scene
        .session
        .document
        .get_entity_mut(dimension)
        .and_then(crate::entities::dimension::as_dimension_mut)
    else {
        panic!("diameter dimension");
    };
    diameter.angle_vertex = Vector3::new(0.0, 5.0, 0.0);
    scene.sync_diameter_association_angle(dimension);

    let recording = scene.session.take_undo_recording().expect("undo recording");
    let (_, objects, _, _, _) = recording.into_recorded_images();
    assert!(objects
        .iter()
        .any(|(handle, before)| *handle == association && before.is_some()));
}

/// A reference a file kept by the handle of an xref's object ends on the
/// INSERT that places the xref. While the xref is not loaded it has
/// nothing to measure from: the insertion point is not it.
#[test]
fn a_reference_to_an_object_of_an_xref_that_is_not_loaded_is_unresolved() {
    let mut scene = Scene::new();
    let mut walls = document::tables::BlockRecord::new("WALLS");
    walls.flags.is_xref = true;
    walls.handle = scene.session.document.allocate_handle();
    scene.session.document.block_records.add(walls).unwrap();
    let insert = scene.add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
        "WALLS",
        Vector3::new(40.0, 10.0, 0.0),
    ))));
    let on_the_insert = AssocDimensionReference {
        osnap_type: chain::osnap::INS,
        xrefs: vec![insert],
        ..Default::default()
    };
    let resolved = resolve_reference_chain(&scene, &on_the_insert, None)
        .expect("the insertion point of a block reference");
    assert!((resolved.model.x - 40.0).abs() < 1e-9 && (resolved.model.y - 10.0).abs() < 1e-9);
    let in_the_xref = AssocDimensionReference {
        xref_paths: vec!["2F".to_owned()],
        ..on_the_insert
    };
    assert_eq!(
        resolve_reference_chain(&scene, &in_the_xref, None).err(),
        Some(ReferenceStatus::Unresolved)
    );
}

#[test]
fn dimension_association_gate_tracks_creation_and_reset() {
    let mut scene = Scene::new();
    assert!(
        !scene.dimension_associations_possible(),
        "a fresh drawing holds no DIMASSOC association"
    );

    let circle = scene.add_entity(EntityType::Circle(Circle::from_center_radius(
        Vector3::ZERO,
        5.0,
    )));
    let dimension = scene.add_entity(EntityType::Dimension(Box::new(Dimension::Diameter(
        DimensionDiameter::new(Vector3::new(5.0, 0.0, 0.0), Vector3::new(-5.0, 0.0, 0.0)),
    ))));
    scene.attach_dimension_association(dimension, vec![Some(circle)]);
    assert!(
        scene.dimension_associations_possible(),
        "creating an association must open the refresh path in this session"
    );

    // A coarse structural bump re-opens the question; the association is
    // still there, so the answer stays true.
    scene.bump_geometry();
    assert!(scene.dimension_associations_possible());

    // Detaching the association settles the answer back to false.
    assert!(scene.detach_dimension_association(dimension));
    assert!(!scene.dimension_associations_possible());
}

/// The DIMASSOC sits in its dimension's extension dictionary, owned by
/// it, and goes when the dimension is erased (#3124: one left behind,
/// unowned, crashed an older reader).
#[test]
fn a_dimension_association_lives_in_the_dimensions_dictionary_and_goes_with_it() {
    let mut scene = Scene::new();
    let circle = scene.add_entity(EntityType::Circle(Circle::from_center_radius(
        Vector3::ZERO,
        5.0,
    )));
    let dimension = scene.add_entity(EntityType::Dimension(Box::new(Dimension::Diameter(
        DimensionDiameter::new(Vector3::new(5.0, 0.0, 0.0), Vector3::new(-5.0, 0.0, 0.0)),
    ))));
    scene.attach_dimension_association(dimension, vec![Some(circle)]);
    let dictionary = scene
        .session
        .document
        .extension_dictionary_handle(dimension)
        .expect("the dimension gets an extension dictionary");
    let Some(ObjectType::Dictionary(entries)) = scene.session.document.objects.get(&dictionary)
    else {
        panic!("expected the extension dictionary");
    };
    let association = entries.get("ACAD_DIMASSOC").expect("ACAD_DIMASSOC entry");
    let Some(ObjectType::Associative(object)) =
        scene.session.document.objects.get(&association)
    else {
        panic!("expected the DIMASSOC object");
    };
    assert_eq!(object.owner, dictionary);

    scene.erase_entities(&[dimension]);
    assert!(!scene.session.document.objects.contains_key(&association));
    assert!(scene
        .session
        .document
        .get_entity(circle)
        .is_some_and(|c| !c.common().reactors.contains(&association)));
}
