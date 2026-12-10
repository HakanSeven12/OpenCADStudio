//! Initial tracked staging is also used by explicit frozen-V1 upgrades.
#[allow(dead_code)]
#[path = "../../ocs_io/src/io/xref/ifc_slice/continuity/reconcile.rs"]
mod reconcile;
#[allow(dead_code)]
#[path = "../../ocs_io/src/io/xref/ifc_slice/continuity/wire.rs"]
mod wire;
#[test]
fn first_tracked_attach_keeps_partial_projection_qualification() {
    let source = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/ifc-xref/ambiguous-edge.ifc"
    ));
    let model = ocs_ifc::load_model(source).unwrap();
    let slice = ocs_ifc::comparison::project_cad_slice(
        &model,
        "building.ifc",
        1.2,
        1.5,
        bim_drawing::input::ProjectionProfile::Current,
        "scope-A",
    )
    .unwrap();
    let snapshot = ocs_ifc::comparison::capture_view(&slice).unwrap();
    assert_eq!(
        snapshot.completion,
        bim_drawing::output::Completion::Partial,
        "fixture must exercise projection topology, not a loader failure"
    );
    let staged = reconcile::stage_initial(
        &slice,
        &"ab".repeat(32),
        "scope-A",
        &std::collections::BTreeSet::new(),
    )
    .unwrap();
    assert_eq!(
        staged.packet.view.completion,
        bim_drawing::output::Completion::Partial
    );
    assert_eq!(staged.packet.schema, 4);
}
