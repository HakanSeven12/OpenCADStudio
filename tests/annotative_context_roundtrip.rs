// Faz 4c-0 preserve-verify (risk #10): an *untouched* annotative file must
// round-trip every per-object annotation-context leaf without dropping or
// mutating it. document does not model `AcDb*ObjectContextData` — it keeps each
// leaf verbatim as `Unknown{raw_dwg_data}` and re-emits it on same-version save,
// while side-mapping the leaf's `340` annotation-scale handle into
// `context_scales`. This certifies that passthrough is intact at the current
// document HEAD before any encoder work touches the save path.
//
// Uses the optional golden reference `0718-mbmdmc.dwg` (AC1032/R2018), selected
// with `OCS_GOLDEN_DWG=/path/to/0718-mbmdmc.dwg`. The tests skip with a reason
// when that file is absent so they never break CI.

#[path = "common/mod.rs"]
mod common;

use common::read_optional_env_fixture;
use document::objects::ObjectType;
use OpenCADStudio::io;

const GOLDEN_ENV: &str = "OCS_GOLDEN_DWG";
const GOLDEN_WHAT: &str = "the annotative DWG golden (0718-mbmdmc.dwg)";

fn golden_bytes() -> Option<Vec<u8>> {
    read_optional_env_fixture(GOLDEN_ENV, GOLDEN_WHAT)
}

/// Raw bytes of every annotation-context leaf, sorted so the comparison is
/// independent of handle ordering/renumbering across the round-trip.
fn leaf_blobs(doc: &document::Document) -> Vec<Vec<u8>> {
    let mut blobs: Vec<Vec<u8>> = doc
        .context_scales
        .keys()
        .filter_map(|h| match doc.objects.get(h) {
            Some(ObjectType::Unknown {
                raw_dwg_data: Some(raw),
                ..
            }) => Some(raw.clone()),
            _ => None,
        })
        .collect();
    blobs.sort();
    blobs
}

#[test]
fn annotative_leaf_contexts_survive_dwg_roundtrip() {
    let Some(bytes) = golden_bytes() else {
        return;
    };

    let doc = io::load_bytes("0718-mbmdmc.dwg", bytes).expect("load golden");
    let n0 = doc.context_scales.len();
    let leaves0 = leaf_blobs(&doc);
    eprintln!(
        "loaded: version={:?} context_scales={} preserved_leaf_blobs={}",
        doc.version,
        n0,
        leaves0.len()
    );
    assert!(
        n0 > 0,
        "golden file must carry per-object annotation contexts"
    );

    // Same-version DWG round-trip (AC1032 -> AC1032).
    let out = io::save_to_bytes(&doc, "dwg", doc.version).expect("save dwg bytes");
    let doc2 = io::load_bytes("roundtrip.dwg", out).expect("reload dwg bytes");
    let n1 = doc2.context_scales.len();
    let leaves1 = leaf_blobs(&doc2);
    eprintln!(
        "reloaded: context_scales={} preserved_leaf_blobs={}",
        n1,
        leaves1.len()
    );

    assert_eq!(
        n0, n1,
        "annotation-context leaf COUNT changed across round-trip"
    );
    assert_eq!(
        leaves0.len(),
        leaves1.len(),
        "preserved leaf raw-byte-blob count changed across round-trip"
    );
    assert_eq!(
        leaves0, leaves1,
        "annotation-context leaf raw bytes are NOT byte-identical after round-trip"
    );
}

