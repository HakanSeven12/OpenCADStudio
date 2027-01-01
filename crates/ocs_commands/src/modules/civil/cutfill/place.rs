//! Keeping the texts of a map off each other: the room a text takes, the
//! rooms already taken, and a free place for a label along its contour.

use std::collections::HashMap;

/// The width of a letter and the height of a text, in text heights: a little
/// over what the drawing fonts take.
const LETTER: f64 = 0.75;
const TALL: f64 = 1.1;

/// A rectangle turned about its anchor: what a text covers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    corners: [[f64; 2]; 4],
}

impl Room {
    /// The rectangle from `u.0` to `u.1` along the direction `rotation`
    /// (radians) and from `v.0` to `v.1` across it, about `at`.
    pub fn new(at: [f64; 2], rotation: f64, u: (f64, f64), v: (f64, f64)) -> Room {
        let (sin, cos) = rotation.sin_cos();
        let corner = |u: f64, v: f64| [at[0] + u * cos - v * sin, at[1] + u * sin + v * cos];
        Room { corners: [corner(u.0, v.0), corner(u.1, v.0), corner(u.1, v.1), corner(u.0, v.1)] }
    }

    /// The room a text of `letters` letters takes along its line.
    pub fn width(letters: usize, height: f64) -> f64 {
        letters as f64 * height * LETTER
    }

    /// A text of `letters` letters written from `at`, or about it when
    /// `centred`.
    pub fn text(letters: usize, height: f64, at: [f64; 2], rotation: f64, centred: bool) -> Room {
        let width = Room::width(letters, height);
        let tall = height * TALL;
        if centred {
            Room::new(at, rotation, (-width / 2.0, width / 2.0), (-tall / 2.0, tall / 2.0))
        } else {
            Room::new(at, rotation, (0.0, width), (0.0, tall))
        }
    }

    /// The middle of the rectangle.
    pub fn centre(&self) -> [f64; 2] {
        let sum = self.corners.iter().fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
        [sum[0] / 4.0, sum[1] / 4.0]
    }

    fn bounds(&self) -> [f64; 4] {
        self.corners.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
    }

    /// Whether the two cover common ground; touching is not covering.
    pub fn overlaps(&self, other: &Room) -> bool {
        // Two convex shapes are apart when some side of one parts them.
        [self, other].iter().all(|shape| {
            (0..2).all(|k| {
                let (a, b) = (shape.corners[k], shape.corners[k + 1]);
                let axis = [b[0] - a[0], b[1] - a[1]];
                let span = |room: &Room| {
                    room.corners.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| {
                        let v = (p[0] - a[0]) * axis[0] + (p[1] - a[1]) * axis[1];
                        (l.min(v), h.max(v))
                    })
                };
                let (mine, theirs) = (span(self), span(other));
                let touch = 1e-9 * (axis[0] * axis[0] + axis[1] * axis[1]);
                mine.0 < theirs.1 - touch && theirs.0 < mine.1 - touch
            })
        })
    }
}

/// The rooms taken, filed by squares of ground so a new one is compared with
/// its neighbours only.
pub struct Taken {
    cell: f64,
    rooms: Vec<Room>,
    squares: HashMap<(i64, i64), Vec<usize>>,
}

impl Taken {
    /// `height` is the text height the rooms are of.
    pub fn new(height: f64) -> Taken {
        Taken { cell: height * 10.0, rooms: Vec::new(), squares: HashMap::new() }
    }

    fn squares_of(&self, room: &Room) -> impl Iterator<Item = (i64, i64)> {
        let b = room.bounds();
        let of = |v: f64| (v / self.cell).floor() as i64;
        let (x0, y0, x1, y1) = (of(b[0]), of(b[1]), of(b[2]), of(b[3]));
        (x0..=x1).flat_map(move |x| (y0..=y1).map(move |y| (x, y)))
    }

    pub fn is_free(&self, room: &Room) -> bool {
        !self.squares_of(room).any(|s| self.squares.get(&s).is_some_and(|in_square| in_square.iter().any(|k| self.rooms[*k].overlaps(room))))
    }

    pub fn add(&mut self, room: Room) {
        let k = self.rooms.len();
        for square in self.squares_of(&room).collect::<Vec<_>>() {
            self.squares.entry(square).or_default().push(k);
        }
        self.rooms.push(room);
    }
}

/// The most places tried along one contour.
const TRIES: usize = 400;

/// A free place for a text of `letters` letters on the line `points`: the
/// middle first, then further and further either side of it, a text height at
/// a time. Gives the text's centre and rotation (radians, reading upright).
pub fn along(points: &[[f64; 3]], letters: usize, height: f64, taken: &Taken) -> Option<([f64; 2], f64, Room)> {
    let mut run = vec![0.0];
    for w in points.windows(2) {
        run.push(run[run.len() - 1] + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
    }
    let length = *run.last()?;
    if length <= 0.0 || height <= 0.0 || length.is_nan() || height.is_nan() {
        return None;
    }
    let at = |s: f64| -> [f64; 2] {
        let s = s.clamp(0.0, length);
        let k = run.partition_point(|r| *r < s).clamp(1, points.len() - 1);
        let (a, b) = (points[k - 1], points[k]);
        let t = if run[k] > run[k - 1] { (s - run[k - 1]) / (run[k] - run[k - 1]) } else { 0.0 };
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    };
    let half = letters as f64 * height * LETTER / 2.0;
    let middle = length / 2.0;
    // Where the whole text stays on the line; a short line has its middle.
    let (low, high) = (half.min(middle), (length - half).max(middle));
    let places = std::iter::once(middle).chain((1..).flat_map(move |k| [middle + k as f64 * height, middle - k as f64 * height]));
    let reach = (((high - low) / height) as usize + 2).min(TRIES);
    for s in places.take(2 * reach + 1).filter(|s| *s >= low && *s <= high) {
        let (before, after) = (at(s - half), at(s + half));
        let direction = [after[0] - before[0], after[1] - before[1]];
        let rotation = super::labels::text_rotation(direction).to_radians();
        let centre = at(s);
        let room = Room::text(letters, height, centre, rotation, true);
        if taken.is_free(&room) {
            return Some((centre, rotation, room));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turned_texts_overlap_only_where_they_cover_common_ground() {
        let level = Room::text(6, 1.0, [0.0, 0.0], 0.0, false);
        assert!(level.overlaps(&Room::text(6, 1.0, [4.0, 0.5], 0.0, false)));
        assert!(!level.overlaps(&Room::text(6, 1.0, [4.6, 0.0], 0.0, false)));
        assert!(!level.overlaps(&Room::text(6, 1.0, [0.0, 1.2], 0.0, false)));
        // Standing up beside it, then across it.
        let up = std::f64::consts::FRAC_PI_2;
        assert!(!level.overlaps(&Room::text(6, 1.0, [6.0, -2.0], up, false)));
        assert!(level.overlaps(&Room::text(6, 1.0, [3.0, -2.0], up, false)));
    }

    #[test]
    fn a_label_moves_along_its_line_and_is_left_out_when_the_line_is_full() {
        let line = [[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]];
        let mut taken = Taken::new(1.0);
        let (first, _, room) = along(&line, 6, 1.0, &taken).unwrap();
        assert_eq!(first, [20.0, 0.0]);
        taken.add(room);
        let (second, _, room) = along(&line, 6, 1.0, &taken).unwrap();
        assert!((second[0] - 20.0).abs() >= 4.5 && (second[0] - 20.0).abs() < 6.0, "{second:?}");
        taken.add(room);
        taken.add(Room::new([0.0, 0.0], 0.0, (-10.0, 50.0), (-1.0, 1.0)));
        assert!(along(&line, 6, 1.0, &taken).is_none());
    }
}
