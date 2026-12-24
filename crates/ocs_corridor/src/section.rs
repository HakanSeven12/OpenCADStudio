//! An assembly and the section it makes at a station.

use crate::fit::{Fit, Scene, Site};
use crate::path::Placed;
use crate::{invalid, Error};

/// A point of a shape: where it is from the point the subassembly hangs on.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Point {
    pub offset: f64,
    pub elevation: f64,
    pub codes: Vec<String>,
}

/// Something with codes made of members named by index: a link of points, or
/// an area of links.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Link {
    pub members: Vec<usize>,
    pub codes: Vec<String>,
}

/// A subassembly's points, links and areas.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shape {
    pub points: Vec<Point>,
    pub links: Vec<Link>,
    pub areas: Vec<Link>,
}

/// A subassembly in its assembly: its key (the drawing's handle), what it
/// hangs on (a node and one of its points; the baseline when `None`), its
/// shape and what changes that from station to station.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub key: u64,
    pub parent: Option<(usize, usize)>,
    pub shape: Shape,
    pub fit: Option<Fit>,
}

impl Shape {
    /// The shape measured from the baseline, hung at `from`.
    pub(crate) fn moved(&self, from: (f64, f64)) -> Shape {
        let mut out = self.clone();
        for p in &mut out.points {
            p.offset += from.0;
            p.elevation += from.1;
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Assembly {
    /// Parents come before what hangs on them.
    pub nodes: Vec<Node>,
}

/// A subassembly applied at a station; its points are measured from the
/// baseline.
#[derive(Debug, Clone, PartialEq)]
pub struct Subassembly {
    pub key: u64,
    pub shape: Shape,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub station: f64,
    pub subassemblies: Vec<Subassembly>,
}

impl Assembly {
    /// Refuses an assembly that names a member it does not hold.
    pub fn check(&self) -> Result<(), Error> {
        for (i, n) in self.nodes.iter().enumerate() {
            if n.parent
                .is_some_and(|(p, at)| p >= i || at >= self.nodes[p].shape.points.len())
            {
                return Err(invalid(
                    "a subassembly hangs on a point its assembly does not hold",
                ));
            }
            let within = |list: &[Link], count: usize| {
                list.iter().all(|l| l.members.iter().all(|m| *m < count))
            };
            if !within(&n.shape.links, n.shape.points.len())
                || !within(&n.shape.areas, n.shape.links.len())
            {
                return Err(invalid(
                    "a subassembly's link or area names a member it does not hold",
                ));
            }
            if n.shape
                .points
                .iter()
                .any(|p| !p.offset.is_finite() || !p.elevation.is_finite())
            {
                return Err(invalid("a subassembly has a point without a place"));
            }
        }
        Ok(())
    }

    /// The section at `station`, for an assembly [`Assembly::check`] takes:
    /// `at` is where the baseline is and `base` its elevation there.
    pub fn apply(
        &self,
        station: f64,
        at: Option<&Placed>,
        base: f64,
        site: &dyn Site,
    ) -> Section {
        let scene = at.map(|at| Scene {
            site,
            station,
            at,
            base,
        });
        let mut subassemblies: Vec<Subassembly> = Vec::with_capacity(self.nodes.len());
        for n in &self.nodes {
            // What hangs on a point this station lacks is left out too.
            let from = n.parent.map_or(Some((0.0, 0.0)), |(p, at)| {
                let hung = subassemblies[p].shape.points.get(at)?;
                Some((hung.offset, hung.elevation))
            });
            let shape = match (from, &n.fit, &scene) {
                (None, ..) => Shape::default(),
                (Some(from), Some(fit), Some(scene)) => fit.apply(&n.shape, from, scene),
                (Some(from), ..) => n.shape.moved(from),
            };
            subassemblies.push(Subassembly { key: n.key, shape });
        }
        Section {
            station,
            subassemblies,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip(width: f64, drop: f64) -> Shape {
        let at = |offset, elevation| Point {
            offset,
            elevation,
            codes: Vec::new(),
        };
        Shape {
            points: vec![at(0.0, 0.0), at(width, drop)],
            links: vec![Link {
                members: vec![0, 1],
                codes: vec!["Top".into()],
            }],
            areas: Vec::new(),
        }
    }

    #[test]
    fn subassemblies_hang_on_their_parents_points() {
        let a = Assembly {
            nodes: vec![
                Node {
                    key: 1,
                    parent: None,
                    shape: strip(3.5, -0.07),
                    fit: None,
                },
                Node {
                    key: 2,
                    parent: Some((0, 1)),
                    shape: strip(1.0, -0.04),
                    fit: None,
                },
                Node {
                    key: 3,
                    parent: Some((1, 1)),
                    shape: strip(3.0, -1.5),
                    fit: None,
                },
            ],
        };
        a.check().unwrap();
        let end = &a.apply(12.0, None, 0.0, &crate::Bare).subassemblies[2].shape.points[1];
        assert!((end.offset - 7.5).abs() < 1e-12 && (end.elevation + 1.61).abs() < 1e-12);
    }

    #[test]
    fn refuses_members_that_are_not_there() {
        let node = |parent, shape| Node {
            key: 0,
            parent,
            shape,
            fit: None,
        };
        assert!(Assembly {
            nodes: vec![node(Some((0, 0)), strip(1.0, 0.0))]
        }
        .check()
        .is_err());
        assert!(Assembly {
            nodes: vec![
                node(None, strip(1.0, 0.0)),
                node(Some((0, 2)), strip(1.0, 0.0))
            ]
        }
        .check()
        .is_err());
        let mut torn = strip(1.0, 0.0);
        torn.links[0].members.push(9);
        assert!(Assembly {
            nodes: vec![node(None, torn)]
        }
        .check()
        .is_err());
    }
}
