//! The baseline's elevation by station.

use crate::{invalid, Error};

/// A profile's vertex; `curve` is the length of the symmetric parabola
/// there, 0 without one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pvi {
    pub station: f64,
    pub elevation: f64,
    pub curve: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Profile {
    pvis: Vec<Pvi>,
}

const END_SLACK: f64 = 1e-6;

impl Profile {
    pub fn new(pvis: Vec<Pvi>) -> Result<Self, Error> {
        if pvis
            .windows(2)
            .any(|w| w[1].station.partial_cmp(&w[0].station) != Some(std::cmp::Ordering::Greater))
        {
            return Err(invalid("the profile's vertices are not in station order"));
        }
        Ok(Profile { pvis })
    }

    fn grade(&self, i: usize) -> f64 {
        let (a, b) = (self.pvis[i], self.pvis[i + 1]);
        (b.elevation - a.elevation) / (b.station - a.station)
    }

    /// The vertical curves: the vertex's index, start and end stations.
    fn curves(&self) -> impl Iterator<Item = (usize, f64, f64)> + '_ {
        (1..self.pvis.len().saturating_sub(1))
            .filter(|i| self.pvis[*i].curve > 0.0)
            .map(|i| {
                let p = self.pvis[i];
                (i, p.station - p.curve / 2.0, p.station + p.curve / 2.0)
            })
    }

    /// The elevation at `station`; `None` where the profile does not reach.
    pub fn elevation(&self, station: f64) -> Option<f64> {
        let (first, last) = (self.pvis.first()?, self.pvis.last()?);
        if !(first.station - END_SLACK..=last.station + END_SLACK).contains(&station)
            || self.pvis.len() < 2
        {
            return None;
        }
        let i = self
            .pvis
            .partition_point(|p| p.station <= station)
            .clamp(1, self.pvis.len() - 1)
            - 1;
        let tangent = self.pvis[i].elevation + self.grade(i) * (station - self.pvis[i].station);
        let curve = [i, i + 1].into_iter().find_map(|v| {
            let p = *self
                .pvis
                .get(v)
                .filter(|p| p.curve > 0.0 && v > 0 && v + 1 < self.pvis.len())?;
            let into = p.curve / 2.0 - (station - p.station).abs();
            (into > 0.0)
                .then(|| (self.grade(v) - self.grade(v - 1)) * into * into / (2.0 * p.curve))
        });
        Some(tangent + curve.unwrap_or(0.0))
    }

    /// The station ranges of the vertical curves.
    pub fn curve_ranges(&self) -> Vec<(f64, f64)> {
        self.curves().map(|(_, a, b)| (a, b)).collect()
    }

    /// Where a tangent ends: the ends of each vertical curve, and each
    /// vertex without one (measured: a curve's own vertex is not one).
    pub fn geometry_stations(&self) -> Vec<f64> {
        let last = self.pvis.len().saturating_sub(1);
        self.pvis
            .iter()
            .enumerate()
            .flat_map(|(i, p)| {
                if p.curve > 0.0 && i > 0 && i < last {
                    vec![p.station - p.curve / 2.0, p.station + p.curve / 2.0]
                } else {
                    vec![p.station]
                }
            })
            .collect()
    }

    /// The highest or lowest place of each vertical curve that has one.
    pub fn high_low_stations(&self) -> Vec<f64> {
        self.curves()
            .filter_map(|(i, a, b)| {
                let (g0, g1) = (self.grade(i - 1), self.grade(i));
                (g0 * g1 < 0.0).then(|| a + (b - a) * g0 / (g0 - g1))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crest() -> Profile {
        Profile::new(vec![
            Pvi {
                station: 0.0,
                elevation: 100.0,
                curve: 0.0,
            },
            Pvi {
                station: 100.0,
                elevation: 102.0,
                curve: 60.0,
            },
            Pvi {
                station: 200.0,
                elevation: 101.0,
                curve: 0.0,
            },
        ])
        .unwrap()
    }

    #[test]
    fn a_vertical_curve_rounds_its_vertex() {
        let p = crest();
        // The middle ordinate of a parabola: (g1 - g0) L / 8.
        assert!((p.elevation(100.0).unwrap() - (102.0 - 0.03 * 60.0 / 8.0)).abs() < 1e-12);
        assert!((p.elevation(70.0).unwrap() - 101.4).abs() < 1e-12);
        assert!((p.elevation(130.0).unwrap() - 101.7).abs() < 1e-12);
        assert!((p.elevation(20.0).unwrap() - 100.4).abs() < 1e-12);
        assert_eq!(p.elevation(200.0), Some(101.0));
        assert_eq!(p.elevation(201.0), None);
        // Even on both sides of the vertex.
        let (a, b) = (p.elevation(99.999).unwrap(), p.elevation(100.001).unwrap());
        assert!((a - b).abs() < 1e-4);
    }

    #[test]
    fn its_stations() {
        let p = crest();
        assert_eq!(p.geometry_stations(), [0.0, 70.0, 130.0, 200.0]);
        let top = p.high_low_stations();
        assert!((top[0] - 110.0).abs() < 1e-9);
        assert!(p.elevation(top[0]).unwrap() > p.elevation(top[0] - 1.0).unwrap());
        assert!(p.elevation(top[0]).unwrap() > p.elevation(top[0] + 1.0).unwrap());
    }

    #[test]
    fn refuses_vertices_out_of_order() {
        let at = |station| Pvi {
            station,
            elevation: 0.0,
            curve: 0.0,
        };
        assert!(Profile::new(vec![at(10.0), at(10.0)]).is_err());
    }
}
