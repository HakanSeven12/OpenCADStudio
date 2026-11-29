use crate::io::pre_r2000_layer_plot_tests::*;
use crate::io::*;
use document::tables::layer::Layer as DocLayer;
use document::types::DxfVersion;

/// The plot pass keeps a wire only when it is marked plottable, so an R14
/// drawing whose layers came back unplottable plotted a blank sheet while
/// every entity still drew on screen. Lock the whole chain here: load an
/// R14 drawing and check the wires the plot paths consume.
#[test]
fn every_wire_of_an_r14_drawing_stays_plottable() {
    use document::entities::Line;
    use document::types::Vector3;
    use document::EntityType;

    let mut doc = drawing_with_layers();
    for (index, layer) in ["COARSE", "FINE"].into_iter().enumerate() {
        let x = index as f64 * 10.0;
        let mut line =
            Line::from_points(Vector3::new(x, 0.0, 0.0), Vector3::new(x + 5.0, 5.0, 0.0));
        line.common.layer = layer.to_string();
        doc.add_entity(EntityType::Line(line)).expect("add line");
    }
    let path = saved_path("r14_wires", DxfVersion::AC1014);
    save_as_version(&doc, &path, DxfVersion::AC1014).expect("save R14 DWG");
    let bytes = std::fs::read(&path).expect("read R14 DWG");
    let _ = std::fs::remove_file(&path);

    let mut scene = crate::scene::Scene::new();
    scene.document = load_bytes("r14.dwg", bytes).expect("load R14 DWG");
    let (wires, _) = scene.plot_wire_groups(None);
    assert!(!wires.is_empty(), "the R14 drawing tessellated to no wires");
    let dropped = wires.iter().filter(|wire| !wire.plot_visible).count();
    assert_eq!(
        dropped,
        0,
        "{dropped} of {} wires would be dropped from the plot",
        wires.len()
    );
}
