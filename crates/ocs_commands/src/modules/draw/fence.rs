// A path picked point by point, and the way it is drawn while it is being
// picked.
//
// Two features ask the user for the same gesture. TRIM and EXTEND take a fence
// through the drawing, flat in their own plane, and cut whatever it crosses;
// the Fence / WPolygon / CPolygon selection modes take one in space and select
// whatever it crosses or encloses. Both are drawn alike.

use crate::scene::model::wire_model::WireModel;

/// Dash rhythm shared by every in-progress selection gesture, so a fence being
/// picked reads the same wherever it is offered.
const DASH_LENGTH: f32 = 0.8;
const DASH_PATTERN: [f32; 8] = [0.5, -0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];

/// The crossing-box green, matching the selection marquee the option imitates.
const CROSSING_GREEN: [f32; 4] = [0.35, 0.85, 0.35, 0.9];

/// A path being picked one point at a time.
#[derive(Clone, Debug, Default)]
pub struct FencePick {
    /// Points committed so far, in drawing coordinates.
    pub points: Vec<[f64; 2]>,
}

impl FencePick {
    /// An open fence: it selects what it crosses, and encloses nothing.
    pub fn fence() -> Self {
        Self::default()
    }

    pub fn push(&mut self, point: [f64; 2]) {
        self.points.push(point);
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Enough points for a fence to cut with.
    pub fn is_usable(&self) -> bool {
        self.points.len() >= 2
    }

    /// The picked path.
    pub fn path(&self) -> Vec<[f64; 2]> {
        self.points.clone()
    }

    /// The path so far, trailing the cursor, dashed.
    pub fn preview(&self, cursor: [f64; 2], name: &str) -> WireModel {
        let mut path = self.points.clone();
        path.push(cursor);
        dashed(path, name, WireModel::CYAN)
    }
}

/// Rubber-banded crossing rectangle, drawn like the selection marquee it stands
/// in for so the option reads as the selection it performs. (#336)
pub fn crossing_box_preview(corner: [f64; 2], cursor: [f64; 2], name: &str) -> WireModel {
    dashed(
        vec![
            corner,
            [corner[0], cursor[1]],
            cursor,
            [cursor[0], corner[1]],
            corner,
        ],
        name,
        CROSSING_GREEN,
    )
}

fn dashed(path: Vec<[f64; 2]>, name: &str, color: [f32; 4]) -> WireModel {
    let points = path.into_iter().map(|[x, y]| [x, y, 0.0]).collect();
    let mut wire = WireModel::solid_f64(name.into(), points, color, false);
    wire.set_dash_pattern(DASH_LENGTH, DASH_PATTERN);
    wire
}

/// Preview wire for a fence or polygon path trailing `cursor`: dashed, or
/// solid for a window polygon, which takes only what lies wholly inside, as
/// the reference draws it.
pub fn preview_path_3d_styled(
    points: &[glam::DVec3],
    cursor: glam::DVec3,
    closed: bool,
    name: &str,
    dashed_line: bool,
) -> WireModel {
    let first = points.first().filter(|_| closed);
    let path = points.iter().chain([&cursor]).chain(first).map(|p| p.to_array()).collect();
    let mut wire = WireModel::solid_f64(name.into(), path, WireModel::CYAN, false);
    if dashed_line {
        wire.set_dash_pattern(DASH_LENGTH, DASH_PATTERN);
    }
    wire
}
