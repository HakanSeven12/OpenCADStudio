use super::chain_path_edges_with_directions;

#[test]
fn hatch_edge_joins_keep_tie_order_reversals_and_gaps() {
    let (a, b, c, d) = ([0., 0.], [1., 0.], [2., 0.], [2., 1.]);
    let (ring, directions) = chain_path_edges_with_directions(vec![
        vec![a, b],
        vec![],
        vec![b, c],
        vec![c, d],
        vec![a, d],
    ]);
    assert_eq!(ring, [c, d, a, b, c]);
    assert_eq!(directions, [1., 0., 1., 1., -1.]);

    let (open, directions) =
        chain_path_edges_with_directions(vec![vec![a, b], vec![[4., 0.], c]]);
    assert_eq!(open, [a, b, c, [4., 0.]]);
    assert_eq!(directions, [1., -1.]);
}
