//! The numbers a section's sheet shows: the table's columns, with the level
//! of each surface and the difference of the pair, and the crossfall of
//! each segment of a surface.

use super::{fixed, Spec};
use crate::modules::civil::sections::section::{Line, Point, Section};

/// Columns closer than this are one.
const SAME: f64 = 1e-3;

/// A point where a surface bends less than this off the straight line
/// through its neighbours is not a corner (a cut through a triangle edge
/// on a flat face).
const STRAIGHT: f64 = 1e-4;

/// The corners of a run of points: its ends and where it bends.
pub fn corners(piece: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(piece.len());
    for (i, p) in piece.iter().enumerate() {
        if i == 0 || i + 1 == piece.len() {
            out.push(*p);
            continue;
        }
        let (a, b) = (*out.last().expect("the first point"), piece[i + 1]);
        let across = b.offset - a.offset;
        let on_line = if across.abs() < 1e-12 { a.level } else { a.level + (b.level - a.level) * (p.offset - a.offset) / across };
        if (p.level - on_line).abs() > STRAIGHT {
            out.push(*p);
        }
    }
    out
}

/// One column of the table.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub offset: f64,
    /// The level of each surface with a row, in row order; none in a gap.
    pub levels: Vec<Option<f64>>,
    /// Design less base, where both are there.
    pub difference: Option<f64>,
}

/// The level of `line` at `offset`, along its pieces; none in a gap or past
/// its ends.
pub fn level_at(line: &Line, offset: f64) -> Option<f64> {
    for piece in &line.pieces {
        for w in piece.windows(2) {
            let (a, b) = (w[0], w[1]);
            let (lo, hi) = if a.offset <= b.offset { (a.offset, b.offset) } else { (b.offset, a.offset) };
            if offset < lo - 1e-9 || offset > hi + 1e-9 {
                continue;
            }
            if (b.offset - a.offset).abs() < 1e-12 {
                return Some(a.level.max(b.level));
            }
            return Some(a.level + (b.level - a.level) * (offset - a.offset) / (b.offset - a.offset));
        }
    }
    None
}

fn line<'a>(section: &'a Section, name: &str) -> Option<&'a Line> {
    section.lines.iter().find(|l| l.name.eq_ignore_ascii_case(name))
}

/// The table's columns for `section`: at every multiple of the interval
/// across it, and at the corners of each surface that asks for them.
/// Columns closer than `spec.merge` are one, the interval's kept.
pub fn columns(section: &Section, spec: &Spec) -> Vec<Column> {
    columns_with(section, spec, &[])
}

/// [`columns`] with one at each of `strings` (offsets where strings cross),
/// or only those when the strings ask for it. Merged, a string's column
/// stays before the interval's, and the interval's before a corner's.
pub fn columns_with(section: &Section, spec: &Spec, strings: &[f64]) -> Vec<Column> {
    use super::StringColumns;
    let rows: Vec<&str> = spec.styles.iter().filter(|s| s.row).map(|s| s.name.as_str()).collect();
    let at_strings = spec.strings.as_ref().map_or(StringColumns::No, |s| s.columns);
    // Offset, and how much it is wanted: 2 a string's, 1 the interval's, 0 a corner's.
    let mut offsets: Vec<(f64, u8)> = Vec::new();
    if at_strings != StringColumns::Only {
        if let Some(step) = spec.interval {
            let (a, b) = ((-section.left / step - 1e-9).ceil() as i64, (section.right / step + 1e-9).floor() as i64);
            offsets.extend((a..=b).map(|k| (k as f64 * step, 1)));
        }
        for style in spec.styles.iter().filter(|s| s.corners) {
            if let Some(l) = line(section, &style.name) {
                offsets.extend(l.pieces.iter().flat_map(|piece| corners(piece)).map(|p| (p.offset, 0)));
            }
        }
    }
    if at_strings != StringColumns::No {
        offsets.extend(strings.iter().filter(|o| **o >= -section.left - 1e-9 && **o <= section.right + 1e-9).map(|o| (*o, 2)));
    }
    offsets.sort_by(|a, b| a.0.total_cmp(&b.0));
    let near = spec.merge.max(SAME);
    let mut kept: Vec<(f64, u8)> = Vec::with_capacity(offsets.len());
    for (offset, wanted) in offsets {
        match kept.last_mut() {
            Some(last) if offset - last.0 < near => {
                if wanted > last.1 {
                    *last = (offset, wanted);
                }
            }
            _ => kept.push((offset, wanted)),
        }
    }
    kept.into_iter()
        .map(|(offset, _)| offset)
        .map(|offset| {
            let levels = rows.iter().map(|name| line(section, name).and_then(|l| level_at(l, offset))).collect();
            let difference = spec.pair.as_ref().and_then(|(base, design)| {
                let base = line(section, base).and_then(|l| level_at(l, offset))?;
                Some(line(section, design).and_then(|l| level_at(l, offset))? - base)
            });
            Column { offset, levels, difference }
        })
        .collect()
}

/// A segment of a surface and its crossfall as written.
#[derive(Clone, Debug, PartialEq)]
pub struct Slope {
    pub from: Point,
    pub to: Point,
    pub text: String,
}

/// The crossfall of a segment, read away from the centre line: falling
/// away is negative. Flatter than `spec.steep` percent it is a percentage,
/// steeper it is 1:x (x across for each one up or down).
pub fn crossfall(from: Point, to: Point, spec: &Spec) -> Option<String> {
    let across = to.offset - from.offset;
    if across.abs() < 1e-9 {
        return None;
    }
    let mut grade = (to.level - from.level) / across;
    if (from.offset + to.offset) / 2.0 < 0.0 {
        grade = -grade;
    }
    let percent = grade * 100.0;
    if percent.abs() > spec.steep {
        Some(format!("1:{}", fixed(1.0 / grade.abs(), spec.slope_decimals)))
    } else {
        Some(format!("{}%", fixed(percent, spec.slope_decimals)))
    }
}

/// Every segment of the crossfall surface in `section`.
pub fn slopes(section: &Section, spec: &Spec) -> Vec<Slope> {
    let Some(l) = spec.crossfall.as_deref().and_then(|name| line(section, name)) else { return Vec::new() };
    let mut out = Vec::new();
    for piece in &l.pieces {
        let bends = corners(piece);
        out.extend(bends.windows(2).filter_map(|w| Some(Slope { from: w[0], to: w[1], text: crossfall(w[0], w[1], spec)? })));
    }
    out
}
