//! One section drawn on paper: a cell. Its centre line is at x = 0 and its
//! foot at y = 0; from the foot up: the chainage, the table (the offsets,
//! the cut or fill, a row per surface), the leaders, the datum line and the
//! surfaces above it.

use std::f64::consts::FRAC_PI_2;

use super::fan::fan;
use super::table::{columns, level_at, slopes};
use super::{fixed, length, Align, Kind, Label, Path, Spec};
use crate::modules::civil::sections::section::Section;

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// Raw chainage of the section, and as read on the alignment.
    pub chainage: f64,
    pub shown: f64,
    /// The cell reaches from `left` (negative) to `right` across, and from 0
    /// to `height` up.
    pub left: f64,
    pub right: f64,
    pub height: f64,
    pub paths: Vec<Path>,
    pub labels: Vec<Label>,
    /// What could not be drawn as wanted, said in words.
    pub notes: Vec<String>,
    /// The datum level.
    pub datum: f64,
}

impl Cell {
    /// The paths and labels moved by `dx`, `dy`.
    pub fn moved(&self, dx: f64, dy: f64) -> (Vec<Path>, Vec<Label>) {
        let paths = self.paths.iter().map(|p| Path { points: p.points.iter().map(|q| [q[0] + dx, q[1] + dy]).collect(), ..p.clone() }).collect();
        let labels = self.labels.iter().map(|l| Label { at: [l.at[0] + dx, l.at[1] + dy], ..l.clone() }).collect();
        (paths, labels)
    }
}

fn hline(x0: f64, x1: f64, y: f64, kind: Kind) -> Path {
    Path { points: vec![[x0, y], [x1, y]], colour: None, kind }
}

/// The cell of `section`, its chainage read on the alignment `shown`.
pub fn build(section: &Section, shown: f64, spec: &Spec) -> Cell {
    let t = spec.text;
    let (across, up) = (spec.across(), spec.up());
    let mut paths = Vec::new();
    let mut labels = Vec::new();
    let mut notes = Vec::new();
    let ch = fixed(shown, spec.decimals);

    // The chainage, large, under the table.
    labels.push(Label { at: [0.0, 0.0], height: 2.0 * t, rotation: 0.0, text: crate::tf!("CH {}", ch).into_owned(), colour: None, align: Align::Centre });
    let mut y = 3.0 * t;

    // The datum: the lowest level of the surfaces shown, rounded down.
    let shown_lines: Vec<_> = section.lines.iter().filter(|l| spec.styles.iter().any(|s| (s.drawn || s.row) && s.name.eq_ignore_ascii_case(&l.name))).collect();
    let levels = shown_lines.iter().flat_map(|l| l.pieces.iter().flatten().map(|p| p.level));
    let (low, high) = levels.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
    let (datum, top) = if low.is_finite() {
        ((low / spec.datum_step).floor() * spec.datum_step, high)
    } else {
        notes.push(crate::tf!("At chainage {} no surface is under the section.", ch).into_owned());
        (0.0, 0.0)
    };
    let datum_text = crate::tf!("DATUM {}", fixed(datum, spec.decimals)).into_owned();

    // The table's rows, top to bottom: the surfaces, the cut or fill, the offsets.
    let cols = columns(section, spec);
    let colour_of = |name: &str| spec.styles.iter().find(|s| s.name.eq_ignore_ascii_case(name)).map(|s| s.colour);
    let mut rows: Vec<(String, Option<i16>, Vec<Option<String>>)> = Vec::new();
    for (k, style) in spec.styles.iter().filter(|s| s.row).enumerate() {
        rows.push((style.name.clone(), Some(style.colour), cols.iter().map(|c| c.levels[k].map(|v| fixed(v, spec.decimals))).collect()));
    }
    if spec.pair.is_some() {
        rows.push((crate::t!("Cut/fill").into_owned(), None, cols.iter().map(|c| c.difference.map(|v| fixed(v, spec.decimals))).collect()));
    }
    rows.push((crate::t!("Offset").into_owned(), None, cols.iter().map(|c| Some(fixed(c.offset, spec.decimals))).collect()));

    // Wide enough for the row names and the datum level written above them.
    let names = rows.iter().map(|r| length(&r.0, t)).fold(length(&datum_text, t), f64::max) + t;
    let (section_left, section_right) = (-section.left * across, section.right * across);
    let wanted: Vec<f64> = cols.iter().map(|c| c.offset * across).collect();
    let fanned = fan(&wanted, 1.4 * t, section_left, section_right);
    if !fanned.fits {
        notes.push(crate::tf!("At chainage {} the table's {} columns need more room than the section is wide: some of their texts touch.", ch, cols.len()).into_owned());
    }
    let table_left = section_left - names;
    let table_right = section_right.max(fanned.at.last().map_or(section_right, |x| x + t));
    paths.push(hline(table_left, table_right, y, Kind::Table));
    for (name, colour, texts) in rows.iter().rev() {
        let height = texts.iter().flatten().map(|s| length(s, t)).fold(0.0, f64::max).max(t) + t;
        for (text, x) in texts.iter().zip(&fanned.at) {
            if let Some(text) = text {
                labels.push(Label { at: [x + t / 2.0, y + t / 2.0], height: t, rotation: FRAC_PI_2, text: text.clone(), colour: *colour, align: Align::Left });
            }
        }
        labels.push(Label { at: [table_left + t / 2.0, y + height / 2.0 - t / 2.0], height: t, rotation: 0.0, text: name.clone(), colour: *colour, align: Align::Left });
        y += height;
        paths.push(hline(table_left, table_right, y, Kind::Table));
    }
    paths.push(Path { points: vec![[table_left, 3.0 * t], [table_left, y]], colour: None, kind: Kind::Table });
    let table_top = y;
    let strip_top = table_top + 2.0 * t;
    let datum_y = strip_top + t;

    let to_paper = |offset: f64, level: f64| [offset * across, datum_y + (level - datum) * up];
    paths.push(hline(section_left, section_right, datum_y, Kind::Datum));
    labels.push(Label { at: [table_left + t / 2.0, datum_y + 0.3 * t], height: t, rotation: 0.0, text: datum_text, colour: None, align: Align::Left });

    // The surfaces, a gap staying a gap.
    for style in spec.styles.iter().filter(|s| s.drawn) {
        let Some(l) = section.lines.iter().find(|l| l.name.eq_ignore_ascii_case(&style.name)) else { continue };
        for piece in &l.pieces {
            paths.push(Path { points: piece.iter().map(|p| to_paper(p.offset, p.level)).collect(), colour: Some(style.colour), kind: Kind::Surface });
        }
    }

    // The drop lines and the leaders to the texts moved aside.
    for (c, x) in cols.iter().zip(&fanned.at) {
        let at = c.offset * across;
        let highest = section.lines.iter().filter(|l| spec.styles.iter().any(|s| s.drawn && s.name.eq_ignore_ascii_case(&l.name))).filter_map(|l| level_at(l, c.offset)).fold(f64::NEG_INFINITY, f64::max);
        let mut points = Vec::new();
        if highest.is_finite() {
            points.push(to_paper(c.offset, highest));
        }
        points.push([at, strip_top]);
        points.push([*x, table_top]);
        paths.push(Path { points, colour: None, kind: Kind::Drop });
    }

    // The crossfalls, along their segments.
    let mut short = 0;
    let colour = spec.crossfall.as_deref().and_then(colour_of);
    for s in slopes(section, spec) {
        let (a, b) = (to_paper(s.from.offset, s.from.level), to_paper(s.to.offset, s.to.level));
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = dx.hypot(dy);
        if length(&s.text, t) + t > long {
            short += 1;
            continue;
        }
        let angle = dy.atan2(dx);
        let (nx, ny) = (-angle.sin(), angle.cos());
        let mid = [(a[0] + b[0]) / 2.0 + nx * 0.4 * t, (a[1] + b[1]) / 2.0 + ny * 0.4 * t];
        labels.push(Label { at: mid, height: t, rotation: angle, text: s.text, colour, align: Align::Centre });
    }
    if short > 0 {
        notes.push(crate::tf!("At chainage {}, {} crossfalls are on segments too short to write them on.", ch, short).into_owned());
    }

    let height = datum_y + (top - datum).max(0.0) * up + 3.0 * t;
    Cell { chainage: section.chainage, shown, left: table_left, right: table_right, height, paths, labels, notes, datum }
}
