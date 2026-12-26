//! A corridor baseline on an alignment with a part the library does not
//! draw: a made-up curb return near E 500,000, N 6,900,000 whose two
//! transitions are given a shape the library does not decode.

use super::*;
use document::classes::aec::civil::{add_alignment, add_curb_return_with, CurbReturnCurve, SpiralShape};
use document::types::Vector2;

fn curb_return(undrawn: bool) -> (Document, Handle) {
    let v = |x: f64, y: f64| Vector2::new(500_000.0 + x, 6_900_000.0 + y);
    let mut doc = Document::new();
    doc.header.insertion_units = 6;
    let a = add_alignment(&mut doc, "AL1", &[v(0.0, 0.0), v(400.0, 0.0)], None).unwrap();
    let b = add_alignment(&mut doc, "AL2", &[v(200.0, -200.0), v(200.0, 200.0)], None).unwrap();
    let curve = CurbReturnCurve::SpiralCurveSpiral { spiral_in: 20.0, radius: 60.0, spiral_out: 30.0, shape: SpiralShape::Clothoid };
    let h = add_curb_return_with(&mut doc, "CR", a, -10.0, b, -10.0, true, curve, (5.0, 5.0), None).unwrap();
    if undrawn {
        super::super::alignment_gaps::undraw(&mut doc, h);
    }
    (doc, h)
}

fn data(doc: &Document, h: Handle) -> &ToolsetEntity {
    let Some(EntityType::Extended(x)) = doc.get_entity(h) else { panic!() };
    let ExtendedEntityData::Civil(data) = &x.data else { panic!() };
    data
}

/// Drawn whole, the baseline runs the whole curb return with nothing
/// after it; with its first transition undrawn it stops where that starts
/// (5 m of straight), and says a part not drawn follows, so no region may
/// be built past it.
#[test]
fn the_baseline_stops_where_a_part_is_not_drawn() {
    let (doc, h) = curb_return(false);
    let (path, gap_after) = path_and_gap(data(&doc, h)).unwrap();
    assert!(!gap_after);
    assert!((path.end() - path.start() - 129.248).abs() < 1e-3, "{}", path.end());
    let (doc, h) = curb_return(true);
    let (path, gap_after) = path_and_gap(data(&doc, h)).unwrap();
    assert!(gap_after);
    assert!((path.end() - path.start() - 5.0).abs() < 1e-9, "{}", path.end());
    assert!(path.at(path.start() + 2.0).is_some());
    assert!(path.at(path.start() + 6.0).is_none(), "nothing on the undrawn transition");
}
