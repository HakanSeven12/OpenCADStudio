//! An independent check of the exact areas and volumes.
//!
//! The same surfaces are sampled densely and the areas and volumes are worked
//! out from the samples, in a different way from the exact working out in the
//! crate. The largest difference between the two is printed, so it can be
//! written down.

use crate::modules::civil::cutfill::bands::{Bands, Side};
use crate::modules::civil::cutfill::quantities::quantities;
use crate::modules::civil::cutfill::surface::Difference;
use ocs_tin::{Tin, Vector3};

const EAST: f64 = 500_000.0;
const NORTH: f64 = 6_900_000.0;

/// A made-up random number generator, so the check is the same every time.
struct Random(u64);

impl Random {
    fn new(seed: u64) -> Random {
        Random(seed)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// A number between zero and one.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A grid of triangles with made-up heights.
fn random_surface(random: &mut Random, columns: usize, rows: usize, size: f64, spread: f64) -> Tin {
    let mut vertices = Vec::with_capacity((columns + 1) * (rows + 1));
    for j in 0..=rows {
        for i in 0..=columns {
            let east = EAST + i as f64 * size;
            let north = NORTH + j as f64 * size;
            vertices.push(Vector3::new(east, north, 100.0 + spread * random.unit()));
        }
    }
    let at = |i: usize, j: usize| j * (columns + 1) + i;
    let mut triangles = Vec::with_capacity(columns * rows * 2);
    for j in 0..rows {
        for i in 0..columns {
            triangles.push([at(i, j), at(i + 1, j), at(i + 1, j + 1)]);
            triangles.push([at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
        }
    }
    let count = triangles.len();
    Tin { vertices, triangles, drawn: vec![true; count] }
}

/// The plan area and the volume of each class, from a dense sampling.
fn sample(difference: &Difference, bands: &Bands, samples: usize) -> Vec<(f64, f64)> {
    let bounds = difference.bounds().expect("the difference has triangles");
    let cell = (bounds[2] - bounds[0]) / samples as f64;
    let area = cell * cell;
    let elevations = difference.elevations();
    let mut out = vec![(0.0, 0.0); bands.classes().len()];
    for i in 0..samples {
        for j in 0..samples {
            let east = bounds[0] + (i as f64 + 0.5) * cell;
            let north = bounds[1] + (j as f64 + 0.5) * cell;
            let Some(difference_here) = elevations.at(east, north) else { continue };
            let class = bands.class_of(difference_here);
            out[class].0 += area;
            out[class].1 += difference_here.abs() * area;
        }
    }
    out
}

#[test]
fn the_exact_areas_and_volumes_agree_with_a_dense_sampling() {
    let limits = [0.02, 0.05, 0.10];
    let bands = Bands::new(&limits, &limits, 0.01).expect("the limits are good");
    let mut worst_area: f64 = 0.0;
    let mut worst_volume: f64 = 0.0;
    let mut total_area: f64 = 0.0;
    let mut total_volume: f64 = 0.0;

    for seed in [1u64, 7, 13, 29, 101] {
        let mut random = Random::new(seed);
        let initial = random_surface(&mut random, 12, 12, 2.0, 0.4);
        let final_surface = random_surface(&mut random, 12, 12, 2.0, 0.4);
        let difference = Difference::new(&initial, &final_surface, 1.0).expect("the surfaces overlap");
        let exact = quantities(&difference, &bands);
        let sampled = sample(&difference, &bands, 600);

        for (k, class) in bands.classes().iter().enumerate() {
            let (area, volume) = sampled[k];
            let exact_area = exact.classes[k].area;
            let difference_in_area = (area - exact_area).abs();
            worst_area = worst_area.max(difference_in_area / exact.totals.area);
            total_area += exact_area;

            // The volume of the class within the tolerance is a mix of cut and
            // fill, so only the classes on one side of the zero are compared.
            if class.side == Side::Within {
                continue;
            }
            let exact_volume = exact.classes[k].volume.abs();
            let difference_in_volume = (volume - exact_volume).abs();
            worst_volume = worst_volume.max(difference_in_volume / exact_volume.max(1e-9));
            total_volume += exact_volume;
        }
    }

    println!("the largest difference in area: {worst_area:.6} of the area");
    println!("the largest difference in volume: {worst_volume:.6} of the volume");
    println!("checked {total_area:.1} square units and {total_volume:.3} cubic units");

    assert!(worst_area < 0.01, "the areas differ by {worst_area} of the area");
    assert!(worst_volume < 0.02, "the volumes differ by {worst_volume} of the volume");
}
