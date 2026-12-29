//! The black edges of a shaded mesh leave its faces in sight.

use super::backdrop_tests::Studio;
use document::entities::{Mesh, ViewportRenderMode};
use document::types::{Color, Vector3};
use document::EntityType;

/// A white square of 20 x 20 in `count` x `count` faces, with a fold at every
/// edge: a flat net draws none but its border.
fn net(count: usize) -> EntityType {
    let step = 20.0 / count as f64;
    let row = count + 1;
    let at = |index: usize| {
        let (column, line) = (index % row, index / row);
        let height = (column % 2 + line % 2) as f64 * step / 4.0;
        Vector3::new(column as f64 * step, line as f64 * step, height)
    };
    let faces: Vec<_> = (0..count * count)
        .map(|face| face / count * row + face % count)
        .map(|corner| (corner, corner + 1, corner + 1 + row, corner + row))
        .collect();
    let mut net = EntityType::Mesh(Box::new(Mesh::from_quads((0..row * row).map(at).collect(), &faces)));
    net.common_mut().color = Color::Rgb { r: 255, g: 255, b: 255 };
    net
}

#[test]
#[ignore = "requires a GPU adapter"]
fn edges_closer_than_a_few_pixels_leave_the_faces_in_sight() {
    let mut studio = Studio::new();
    let mut light = |count, mode| {
        let pixels = studio.picture(vec![net(count)], None, mode, 0.0);
        pixels.chunks(4).map(|pixel| f64::from(pixel[1])).sum::<f64>()
    };
    let mut with_edges = |count| {
        light(count, ViewportRenderMode::GouraudShadedWithEdges) / light(count, ViewportRenderMode::GouraudShaded)
    };

    let fine = with_edges(150);
    assert!(fine > 0.95, "a fine net is as light as its faces: {fine}");
    // Where the faces are large, an edge is black as ever.
    let coarse = with_edges(8);
    assert!((0.6..0.97).contains(&coarse), "a coarse net shows its edges: {coarse}");
}
