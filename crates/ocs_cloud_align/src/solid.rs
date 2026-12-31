//! Where the material of closed bodies is: whether a place lies in one of them.

use crate::math::Vec3;

/// The most triangles of a leaf of the search tree.
const LEAF: usize = 4;

/// Nearer than this share of a triangle to its rim a line does not say whether
/// it hits it: another line is taken.
const RIM: f64 = 1e-9;

/// Directions with nothing in common with those buildings are drawn in.
const LINES: [Vec3; 6] = [
    Vec3 { x: 0.0871, y: 0.1319, z: 0.9874 },
    Vec3 { x: -0.1733, y: 0.0917, z: -0.9806 },
    Vec3 { x: 0.9812, y: 0.1171, z: 0.1533 },
    Vec3 { x: 0.1097, y: -0.9763, z: 0.1867 },
    Vec3 { x: -0.5381, y: 0.6173, z: 0.5741 },
    Vec3 { x: 0.6719, y: -0.4217, z: -0.6089 },
];

struct Node {
    low: Vec3,
    high: Vec3,
    /// The first triangle of a leaf; the right child else. The left child of a
    /// node follows it.
    at: u32,
    /// The triangles of a leaf; 0 for a node with children.
    count: u32,
}

/// The triangles of closed bodies, looking out of them.
pub(crate) struct Solid {
    triangles: Vec<[Vec3; 3]>,
    nodes: Vec<Node>,
}

fn bounds(triangles: &[[Vec3; 3]]) -> (Vec3, Vec3) {
    let start = (Vec3::splat(f64::INFINITY), Vec3::splat(f64::NEG_INFINITY));
    triangles.iter().flatten().copied().fold(start, |(l, h), p| (Vec3::new(l.x.min(p.x), l.y.min(p.y), l.z.min(p.z)), Vec3::new(h.x.max(p.x), h.y.max(p.y), h.z.max(p.z))))
}

fn apart(low: Vec3, high: Vec3, l: Vec3, h: Vec3, by: f64) -> bool {
    low.x > h.x + by || low.y > h.y + by || low.z > h.z + by || l.x > high.x + by || l.y > high.y + by || l.z > high.z + by
}

impl Solid {
    pub fn new(mut triangles: Vec<[Vec3; 3]>) -> Solid {
        let mut nodes = Vec::new();
        if !triangles.is_empty() {
            split(&mut triangles, 0, &mut nodes);
        }
        Solid { triangles, nodes }
    }

    pub fn triangle(&self, k: u32) -> &[Vec3; 3] {
        &self.triangles[k as usize]
    }

    /// The triangle comes as near as `by` to a box.
    pub fn reaches(&self, k: u32, low: Vec3, high: Vec3, by: f64) -> bool {
        let (l, h) = bounds(&self.triangles[k as usize..=k as usize]);
        !apart(low, high, l, h, by)
    }

    fn walk(&self, enter: impl Fn(&Node) -> bool, mut look: impl FnMut(u32, &[Vec3; 3])) {
        if self.nodes.is_empty() {
            return;
        }
        // Halving 2^32 triangles takes 32 steps, and each leaves one box waiting.
        let mut waiting = [0u32; 64];
        let mut count = 1;
        while count > 0 {
            count -= 1;
            let at = waiting[count];
            let node = &self.nodes[at as usize];
            if !enter(node) {
                continue;
            }
            if node.count > 0 {
                (node.at..node.at + node.count).for_each(|k| look(k, &self.triangles[k as usize]));
            } else {
                waiting[count] = node.at;
                waiting[count + 1] = at + 1;
                count += 2;
            }
        }
    }

    /// The triangles that come as near as `by` to the box round a triangle.
    pub fn near(&self, t: &[Vec3; 3], by: f64) -> Vec<u32> {
        let (low, high) = bounds(std::slice::from_ref(t));
        let mut found = Vec::new();
        self.walk(
            |n| !apart(low, high, n.low, n.high, by),
            |k, _| {
                if self.reaches(k, low, high, by) {
                    found.push(k);
                }
            },
        );
        found
    }

    /// How many bodies lie round a place: 0 outside them all. On a face it is
    /// outside.
    pub fn around(&self, p: Vec3) -> i32 {
        let mut last = 0;
        for line in LINES {
            let (count, sure) = self.along(p, line);
            if sure {
                return count;
            }
            last = count;
        }
        last
    }

    /// The faces a line from `p` goes out of, less those it goes in by, and
    /// whether it hits none at its rim.
    fn along(&self, p: Vec3, line: Vec3) -> (i32, bool) {
        let inverse = Vec3::new(1.0 / line.x, 1.0 / line.y, 1.0 / line.z);
        let enter = |n: &Node| {
            let one = |p: f64, i: f64, low: f64, high: f64| {
                let (a, b) = ((low - p) * i, (high - p) * i);
                (a.min(b), a.max(b))
            };
            let (x, y, z) = (one(p.x, inverse.x, n.low.x, n.high.x), one(p.y, inverse.y, n.low.y, n.high.y), one(p.z, inverse.z, n.low.z, n.high.z));
            let (from, to) = (x.0.max(y.0).max(z.0), x.1.min(y.1).min(z.1));
            // a box as thin as a level face must not be lost to rounding
            to >= 0.0 && from <= to + 1e-7
        };
        let (mut count, mut sure) = (0, true);
        self.walk(enter, |_, t| {
            let (ab, ac) = (t[1] - t[0], t[2] - t[0]);
            let across = line.cross(ac);
            let det = ab.dot(across);
            if det == 0.0 {
                return;
            }
            let from = p - t[0];
            let u = from.dot(across) / det;
            let over = from.cross(ab);
            let v = line.dot(over) / det;
            let least = u.min(v).min(1.0 - u - v);
            if least < -RIM || ac.dot(over) / det <= 0.0 {
                return;
            }
            sure &= least > RIM;
            // it looks along the line: the line goes out here
            count += if det < 0.0 { 1 } else { -1 };
        });
        (count, sure)
    }
}

fn split(triangles: &mut [[Vec3; 3]], first: usize, nodes: &mut Vec<Node>) {
    let (low, high) = bounds(triangles);
    let own = nodes.len();
    nodes.push(Node { low, high, at: first as u32, count: triangles.len() as u32 });
    if triangles.len() <= LEAF {
        return;
    }
    let size = high - low;
    let axis = if size.x >= size.y && size.x >= size.z { 0 } else if size.y >= size.z { 1 } else { 2 };
    let middle = |t: &[Vec3; 3]| t.iter().map(|c| c.component(axis)).sum::<f64>();
    let half = triangles.len() / 2;
    triangles.select_nth_unstable_by(half, |a, b| middle(a).total_cmp(&middle(b)));
    let (left, right) = triangles.split_at_mut(half);
    split(left, first, nodes);
    nodes[own].at = nodes.len() as u32;
    nodes[own].count = 0;
    split(right, first + half, nodes);
}
