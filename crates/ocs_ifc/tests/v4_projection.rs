use document::EntityType;
#[test]
fn v4_horizontal_ifc_cylinder_has_both_side_silhouettes_in_cad() {
    let source = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/ifc-xref/horizontal-cylinder.ifc"
    ));
    let model = ocs_ifc::load_model_for_source(source, "horizontal-cylinder.ifc").unwrap();
    let cad = ocs_ifc::cad_plan(&model, "horizontal-cylinder.ifc", 2.6, 3.).unwrap();
    let sides: Vec<_> = cad
        .entities
        .iter()
        .filter_map(|e| {
            if let EntityType::Line(l) = e {
                Some(l)
            } else {
                None
            }
        })
        .filter(|l| (l.start.x - l.end.x).abs() > 3999.)
        .collect();
    assert_eq!(
        sides.len(),
        2,
        "the below-crease cylindrical sides are missing"
    );
    for side in sides {
        assert!((side.start.y.abs() - 1000.).abs() < 0.1);
        assert!((side.start.y - side.end.y).abs() < 0.1);
        assert_eq!(side.start.z, 0.);
        assert_eq!(side.end.z, 0.);
    }
}
