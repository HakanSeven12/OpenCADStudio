use crate::io::test_support::*;
use super::*;
use document::types::DxfVersion;

/// The LAYER record only grew a plot flag in R2000. Reading an R14 drawing
/// must therefore leave every layer plottable — reading the missing bit as
/// "don't plot" blanked the whole sheet in PLOT, the preview and QUICKPRINT
/// while the drawing still looked right on screen (display and plot
/// visibility are separate flags).
#[test]
fn an_r14_drawing_reads_back_with_every_layer_plottable() {
    let doc = drawing_with_layers();
    let path = saved_path("r14_bytes", DxfVersion::AC1014);
    save_as_version(&doc, &path, DxfVersion::AC1014).expect("save R14 DWG");
    let bytes = std::fs::read(&path).expect("read R14 DWG");
    let _ = std::fs::remove_file(&path);
    assert_eq!(&bytes[..6], b"AC1014", "writer did not emit an R14 header");

    let loaded = load_bytes("r14.dwg", bytes).expect("load R14 DWG");
    assert_eq!(loaded.version, DxfVersion::AC1014);
    assert!(
        loaded.layers.iter().all(|layer| layer.is_plottable),
        "an R14 layer came back unplottable: {:?}",
        loaded
            .layers
            .iter()
            .filter(|layer| !layer.is_plottable)
            .map(|layer| layer.name.clone())
            .collect::<Vec<_>>()
    );
}

/// R13 carries the same four-bit LAYER record as R14, and a path-based open
/// runs its fixes through `finalize_loaded_outcome` rather than
/// `load_bytes`, so this covers that second entry point too.
#[test]
fn an_r13_drawing_reads_back_with_every_layer_plottable() {
    let doc = drawing_with_layers();
    let path = saved_path("r13_path", DxfVersion::AC1012);
    save_as_version(&doc, &path, DxfVersion::AC1012).expect("save R13 DWG");
    let loaded = load_file(&path).expect("load R13 DWG");
    let _ = std::fs::remove_file(&path);
    assert!(
        loaded.layers.iter().all(|layer| layer.is_plottable),
        "an R13 layer came back unplottable"
    );
}

/// From R2000 on the flag is in the file, so what the file says wins — a
/// layer stored unplottable (DEFPOINTS, say) must stay unplottable.
#[test]
fn a_modern_drawing_keeps_the_plot_flag_it_stored() {
    let mut doc = drawing_with_layers();
    doc.layers.get_mut("FINE").unwrap().is_plottable = false;
    let path = saved_path("modern", DxfVersion::AC1032);
    save_as_version(&doc, &path, DxfVersion::AC1032).expect("save R2018 DWG");
    let loaded = load_file(&path).expect("load R2018 DWG");
    let _ = std::fs::remove_file(&path);
    assert!(!loaded.layers.get("FINE").unwrap().is_plottable);
    assert!(loaded.layers.get("COARSE").unwrap().is_plottable);
}
