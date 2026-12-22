
#[test]
fn donut_polyline_tessellates_to_analytical_arcs() {
    use document::Document;
    let mut doc = Document::new();
    let donut = crate::modules::draw::draw::donut::make_donut(10.0, 20.0, 0.0, 10.0, 30.0);
    let h = doc.add_entity(donut).unwrap();
    let entity = doc.get_entity(h).unwrap();
    let selected = rustc_hash::FxHashSet::default();
    let reference_only = rustc_hash::FxHashSet::default();
    let wires = crate::scene::convert::tess::tessellate_entity(
        &doc,
        &selected,
        None,
        [0.0, 0.0, 0.0, 1.0],
        1.0,
        None,
        entity,
        None,
        None,
        None,
        None,
        &reference_only,
        Default::default(),
    );
    // A polyline's constant-width arcs are batched into one wire, one
    // analytical arc per segment (efb1c8871).
    assert_eq!(wires.len(), 1, "donut's two arcs batch into one wire");
    let w = &wires[0];
    assert_eq!(w.world_width, 20.0);
    assert_eq!(w.tangent_geoms.len(), 2);
    assert!(w
        .tangent_geoms
        .iter()
        .all(|g| matches!(g, crate::scene::model::wire_model::TangentGeom::Arc { .. })));

    let depth_map = crate::scene::slot_table::DrawDepthMap::default();
    let partitioned = crate::scene::pipeline::wire_arena::partition_wires(&wires, &depth_map);
    assert_eq!(partitioned.circle_instances.len(), 2);
    assert_eq!(partitioned.regular.len(), 0);
    assert_eq!(partitioned.circle_instances[0].start_width, 20.0);
    assert_eq!(partitioned.circle_instances[0].params[3], 20.0);
    assert_eq!(partitioned.circle_instances[1].start_width, 20.0);
    assert_eq!(partitioned.circle_instances[1].params[3], 20.0);
}
