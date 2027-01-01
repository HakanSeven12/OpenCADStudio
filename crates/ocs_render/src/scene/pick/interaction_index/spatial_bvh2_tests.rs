use super::*;

fn entry(x: f64, value: u32) -> Entry3<u32> {
    Entry3::new([x, 0.0, 0.0, x + 1.0, 1.0, 0.0], value)
}

fn hits(bvh: &SpatialBvh2, entries: &[Entry3<u32>], query: [f64; 4]) -> Vec<u32> {
    let mut out = Vec::new();
    bvh.query(entries, query, &mut out);
    out.sort_unstable();
    out
}

/// One or two oversized entries that are not the first entries used to
/// panic inside parry ("key not present"), e.g. a single large table in a
/// drawing that otherwise holds only an xref.
#[test]
fn one_or_two_leaves_with_any_entry_index() {
    let entries: Vec<_> = (0..5).map(|i| entry(f64::from(i) * 10.0, i)).collect();
    let one = SpatialBvh2::build(&entries, vec![3]);
    assert_eq!(hits(&one, &entries, [-100.0, -1.0, 100.0, 2.0]), vec![3]);
    let two = SpatialBvh2::build(&entries, vec![2, 4]);
    assert_eq!(hits(&two, &entries, [-100.0, -1.0, 100.0, 2.0]), vec![2, 4]);
    assert_eq!(hits(&two, &entries, [39.5, 0.2, 40.5, 0.8]), vec![4]);
    let three = SpatialBvh2::build(&entries, vec![1, 2, 4]);
    assert_eq!(hits(&three, &entries, [9.5, 0.2, 10.5, 0.8]), vec![1]);
}
