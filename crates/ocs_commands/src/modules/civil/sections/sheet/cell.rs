//! One section drawn on paper: a cell. Its centre line is at x = 0 and its
//! foot at y = 0; from the foot up: the chainage, the table (the offsets,
//! the cut or fill, a row per surface), the leaders, the datum line and the
//! surfaces above it.

use std::f64::consts::FRAC_PI_2;

use super::fan::fan;
use super::marks::{off_surface, PipeCut, Said, StringCrossing};
use super::table::{columns_with, level_at, slopes, Column};
use super::{fixed, length, Align, Kind, Label, Path, Spec, StringPlace, StringText};
use crate::modules::civil::sections::section::Section;

/// Points of (offset, level), and whether they close.
pub type Outline = (Vec<[f64; 2]>, bool);

/// What a section shows besides its surfaces.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extras {
    /// Written under its chainage.
    pub note: Option<String>,
    /// Where strings cross it.
    pub strings: Vec<StringCrossing>,
    /// Pipes and services cut by it.
    pub pipes: Vec<PipeCut>,
    /// Bodies cut by it: a name and outlines of (offset, level), each
    /// closed or not, already kept to the section's width.
    pub bodies: Vec<(String, Vec<Outline>)>,
}

/// A text over the section, joined to its place by a leader.
struct Over {
    at: [f64; 2],
    text: String,
    colour: Option<i16>,
}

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

/// Where the section lies on the cell.
struct Frame {
    across: f64,
    up: f64,
    datum: f64,
    datum_y: f64,
}

impl Frame {
    fn to_paper(&self, offset: f64, level: f64) -> [f64; 2] {
        [offset * self.across, self.datum_y + (level - self.datum) * self.up]
    }
}

/// What is drawn of a cell so far.
struct Drawn {
    paths: Vec<Path>,
    labels: Vec<Label>,
    notes: Vec<String>,
}

/// The colour of the surface called `name`.
fn colour_of(spec: &Spec, name: &str) -> Option<i16> {
    spec.styles.iter().find(|s| s.name.eq_ignore_ascii_case(name)).map(|s| s.colour)
}

/// How a string is written.
fn text_of(spec: &Spec, c: &StringCrossing) -> String {
    match spec.strings.as_ref().map(|s| s.text) {
        Some(StringText::Description) => c.description.clone().filter(|d| !d.trim().is_empty()).unwrap_or_else(|| c.name.clone()),
        _ => c.name.clone(),
    }
}

/// Whether the strings are written in the table.
fn in_table(spec: &Spec, extras: &Extras) -> bool {
    spec.strings.as_ref().is_some_and(|s| s.place == StringPlace::Table) && !extras.strings.is_empty()
}

/// A row of the table: its name, its colour and its text in each column.
type Row = (String, Option<i16>, Vec<Option<String>>);

/// The table's rows, top to bottom.
fn table_rows(spec: &Spec, extras: &Extras, cols: &[Column]) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    if in_table(spec, extras) {
        // Each string over the column nearest it (its own, or the one it
        // was merged into).
        let mut texts: Vec<Vec<StringCrossing>> = vec![Vec::new(); cols.len()];
        for c in &extras.strings {
            if let Some(k) = (0..cols.len()).min_by(|a, b| (cols[*a].offset - c.offset).abs().total_cmp(&(cols[*b].offset - c.offset).abs())) {
                texts[k].push(c.clone());
            }
        }
        let colour = |group: &[StringCrossing]| {
            let first = group.first().and_then(|c| colour_of(spec, &c.surface));
            group.iter().all(|c| colour_of(spec, &c.surface) == first).then_some(first).flatten()
        };
        let cells = texts.iter().map(|group| (!group.is_empty()).then(|| group.iter().map(|c| text_of(spec, c)).collect::<Vec<_>>().join(" / "))).collect();
        let shared = texts.iter().filter(|g| !g.is_empty()).map(|g| colour(g)).collect::<Vec<_>>();
        let row_colour = shared.first().copied().flatten().filter(|c| shared.iter().all(|s| *s == Some(*c)));
        rows.push((crate::t!("Strings").into_owned(), row_colour, cells));
    }
    for (k, style) in spec.styles.iter().filter(|s| s.row).enumerate() {
        rows.push((style.shown().to_string(), Some(style.colour), cols.iter().map(|c| c.levels[k].map(|v| fixed(v, spec.decimals))).collect()));
    }
    if spec.pair.is_some() {
        rows.push((crate::t!("Cut/fill").into_owned(), None, cols.iter().map(|c| c.difference.map(|v| fixed(v, spec.decimals))).collect()));
    }
    rows.push((crate::t!("Offset").into_owned(), None, cols.iter().map(|c| Some(fixed(c.offset, spec.decimals))).collect()));
    rows
}

/// Writes the crossfalls along their segments.
fn write_crossfalls(out: &mut Drawn, section: &Section, spec: &Spec, frame: &Frame, ch: &str) {
    let t = spec.text;
    let mut short = 0;
    let colour = spec.crossfall.as_deref().and_then(|name| colour_of(spec, name));
    for s in slopes(section, spec) {
        let (a, b) = (frame.to_paper(s.from.offset, s.from.level), frame.to_paper(s.to.offset, s.to.level));
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = dx.hypot(dy);
        if length(&s.text, t) + t > long {
            short += 1;
            continue;
        }
        let angle = dy.atan2(dx);
        let (nx, ny) = (-angle.sin(), angle.cos());
        let mid = [(a[0] + b[0]) / 2.0 + nx * 0.4 * t, (a[1] + b[1]) / 2.0 + ny * 0.4 * t];
        out.labels.push(Label { at: mid, height: t, rotation: angle, text: s.text, colour, align: Align::Centre });
    }
    if short > 0 {
        out.notes.push(crate::tf!("At chainage {}, {} crossfalls are on segments too short to write them on.", ch, short).into_owned());
    }
}

/// Draws what crosses the section; returned is what is written over it.
fn mark_crossings(out: &mut Drawn, section: &Section, spec: &Spec, extras: &Extras, frame: &Frame, ch: &str) -> Vec<Over> {
    let t = spec.text;
    let mut over: Vec<Over> = Vec::new();
    let mark = |paths: &mut Vec<Path>, at: [f64; 2], colour: Option<i16>, cross: bool| {
        let r = 0.3 * t;
        if cross {
            paths.push(Path { points: vec![[at[0] - r, at[1] - r], [at[0] + r, at[1] + r]], colour, kind: Kind::Crossing });
            paths.push(Path { points: vec![[at[0] - r, at[1] + r], [at[0] + r, at[1] - r]], colour, kind: Kind::Crossing });
        } else {
            let ring = (0..=8).map(|k| {
                let a = std::f64::consts::TAU * k as f64 / 8.0;
                [at[0] + r * a.cos(), at[1] + r * a.sin()]
            });
            paths.push(Path { points: ring.collect(), colour, kind: Kind::Crossing });
        }
    };
    let mut flat = Vec::new();
    for c in &extras.strings {
        let surface = section.lines.iter().find(|l| l.name.eq_ignore_ascii_case(&c.surface)).and_then(|l| level_at(l, c.offset));
        let level = match (c.level, surface) {
            (Some(v), _) => v,
            (None, Some(v)) => {
                flat.push(c.name.clone());
                v
            }
            (None, None) => {
                flat.push(c.name.clone());
                frame.datum
            }
        };
        let at = frame.to_paper(c.offset, level);
        let colour = colour_of(spec, &c.surface);
        mark(&mut out.paths, at, colour, false);
        if !in_table(spec, extras) {
            over.push(Over { at, text: text_of(spec, c), colour });
        }
        if let (Some(limit), Some(off)) = (spec.strings.as_ref().and_then(|s| s.check), off_surface(section, c)) {
            if off.abs() > limit {
                out.notes.push(crate::tf!("At chainage {} string {} is {} from its surface {} (more than {}).", ch, c.name, fixed(off, spec.decimals), c.surface, fixed(limit, spec.decimals)).into_owned());
            }
        }
    }
    flat.dedup();
    for name in flat {
        out.notes.push(crate::tf!("At chainage {} string {} has no level: it is marked on its surface.", ch, name).into_owned());
    }
    for p in &extras.pipes {
        let at = frame.to_paper(p.offset, p.level);
        for ring in &p.rings {
            let mut points: Vec<[f64; 2]> = ring.iter().map(|q| frame.to_paper(q[0], q[1])).collect();
            points.extend(points.first().copied());
            out.paths.push(Path { points, colour: None, kind: Kind::Crossing });
        }
        if p.size_unknown() {
            mark(&mut out.paths, at, None, true);
            out.notes.push(crate::tf!("At chainage {} pipe {} has no size: it is marked as a point.", ch, p.name).into_owned());
        }
        let which = match p.said.0 {
            Said::Invert => "IL",
            Said::Centre => "CL",
            Said::Top => "TOP",
        };
        over.push(Over { at, text: crate::tf!("{} OS {} {} {}", p.name, fixed(p.offset, spec.decimals), which, fixed(p.said.1, spec.decimals)).into_owned(), colour: None });
    }
    for (name, outlines) in &extras.bodies {
        // Written by its middle across and its top.
        let (mut low, mut high, mut top) = (f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for (points, closed) in outlines {
            let mut drawn: Vec<[f64; 2]> = points.iter().map(|q| frame.to_paper(q[0], q[1])).collect();
            if *closed {
                drawn.extend(drawn.first().copied());
            }
            out.paths.push(Path { points: drawn, colour: None, kind: Kind::Crossing });
            for q in points {
                (low, high, top) = (low.min(q[0]), high.max(q[0]), top.max(q[1]));
            }
        }
        if top.is_finite() {
            let middle = (low + high) / 2.0;
            over.push(Over { at: frame.to_paper(middle, top), text: crate::tf!("{} OS {} TOP {}", name, fixed(middle, spec.decimals), fixed(top, spec.decimals)).into_owned(), colour: None });
        }
    }
    over
}

/// The cell of `section`, its chainage read on the alignment `shown`.
pub fn build(section: &Section, shown: f64, spec: &Spec) -> Cell {
    build_with(section, shown, spec, &Extras::default())
}

/// [`build`] with the note, strings and crossings of `extras`.
pub fn build_with(section: &Section, shown: f64, spec: &Spec, extras: &Extras) -> Cell {
    let t = spec.text;
    let (across, up) = (spec.across(), spec.up());
    let mut paths = Vec::new();
    let mut labels = Vec::new();
    let mut notes = Vec::new();
    let ch = fixed(shown, spec.decimals);

    // The chainage, large, under the table, and its note under it.
    let mut y = 0.0;
    if let Some(note) = extras.note.as_ref().filter(|n| !n.trim().is_empty()) {
        labels.push(Label { at: [0.0, 0.0], height: t, rotation: 0.0, text: note.clone(), colour: None, align: Align::Centre });
        if length(note, t) > (section.left + section.right) * across + 8.0 * t {
            notes.push(crate::tf!("At chainage {} the note is wider than the section.", ch).into_owned());
        }
        y = 1.6 * t;
    }
    labels.push(Label { at: [0.0, y], height: 2.0 * t, rotation: 0.0, text: crate::tf!("CH {}", ch).into_owned(), colour: None, align: Align::Centre });
    let foot = y + 3.0 * t;
    let mut y = foot;

    // The datum: the lowest level of the surfaces shown, rounded down.
    let shown_lines: Vec<_> = section.lines.iter().filter(|l| spec.styles.iter().any(|s| (s.drawn || s.row) && s.name.eq_ignore_ascii_case(&l.name))).collect();
    let crossing_levels = extras.strings.iter().filter_map(|c| c.level).chain(extras.pipes.iter().flat_map(|p| p.rings.iter().flatten().map(|q| q[1]).chain(std::iter::once(p.level)))).chain(extras.bodies.iter().flat_map(|b| b.1.iter().flat_map(|(r, _)| r.iter().map(|q| q[1]))));
    let levels = shown_lines.iter().flat_map(|l| l.pieces.iter().flatten().map(|p| p.level)).chain(crossing_levels);
    let (low, high) = levels.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
    let (datum, top) = if low.is_finite() {
        ((low / spec.datum_step).floor() * spec.datum_step, high)
    } else {
        notes.push(crate::tf!("At chainage {} no surface is under the section.", ch).into_owned());
        (0.0, 0.0)
    };
    let datum_text = crate::tf!("DATUM {}", fixed(datum, spec.decimals)).into_owned();

    // The table's rows, top to bottom: the surfaces, the cut or fill, the offsets.
    let string_offsets: Vec<f64> = extras.strings.iter().map(|c| c.offset).collect();
    let cols = columns_with(section, spec, &string_offsets);
    let rows = table_rows(spec, extras, &cols);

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
    paths.push(Path { points: vec![[table_left, foot], [table_left, y]], colour: None, kind: Kind::Table });
    let table_top = y;
    let strip_top = table_top + 2.0 * t;
    let datum_y = strip_top + t;

    let frame = Frame { across, up, datum, datum_y };
    paths.push(hline(section_left, section_right, datum_y, Kind::Datum));
    labels.push(Label { at: [table_left + t / 2.0, datum_y + 0.3 * t], height: t, rotation: 0.0, text: datum_text, colour: None, align: Align::Left });

    // The surfaces, a gap staying a gap.
    for style in spec.styles.iter().filter(|s| s.drawn) {
        let Some(l) = section.lines.iter().find(|l| l.name.eq_ignore_ascii_case(&style.name)) else { continue };
        for piece in &l.pieces {
            paths.push(Path { points: piece.iter().map(|p| frame.to_paper(p.offset, p.level)).collect(), colour: Some(style.colour), kind: Kind::Surface });
        }
    }

    // The drop lines and the leaders to the texts moved aside.
    for (c, x) in cols.iter().zip(&fanned.at) {
        let at = c.offset * across;
        let highest = section.lines.iter().filter(|l| spec.styles.iter().any(|s| s.drawn && s.name.eq_ignore_ascii_case(&l.name))).filter_map(|l| level_at(l, c.offset)).fold(f64::NEG_INFINITY, f64::max);
        let mut points = Vec::new();
        if highest.is_finite() {
            points.push(frame.to_paper(c.offset, highest));
        }
        points.push([at, strip_top]);
        points.push([*x, table_top]);
        paths.push(Path { points, colour: None, kind: Kind::Drop });
    }

    let mut drawn = Drawn { paths, labels, notes };
    write_crossfalls(&mut drawn, section, spec, &frame, &ch);
    // What crosses the section: drawn, then written over it.
    let mut over = mark_crossings(&mut drawn, section, spec, extras, &frame, &ch);
    let Drawn { mut paths, mut labels, mut notes } = drawn;

    let mut height = datum_y + (top - datum).max(0.0) * up + 3.0 * t;
    if !over.is_empty() {
        // Upright over the section, fanned, each joined to its place.
        over.sort_by(|a, b| a.at[0].total_cmp(&b.at[0]));
        let band = datum_y + (top - datum).max(0.0) * up + 2.0 * t;
        let wanted: Vec<f64> = over.iter().map(|o| o.at[0]).collect();
        let fanned = fan(&wanted, 1.4 * t, section_left, section_right);
        if !fanned.fits {
            notes.push(crate::tf!("At chainage {} the {} texts over the section need more room than it is wide: some of them touch.", ch, over.len()).into_owned());
        }
        let mut longest: f64 = 0.0;
        for (o, x) in over.iter().zip(&fanned.at) {
            paths.push(Path { points: vec![o.at, [o.at[0], band - t], [*x, band - 0.2 * t]], colour: None, kind: Kind::Drop });
            labels.push(Label { at: [x + t / 2.0, band], height: t, rotation: FRAC_PI_2, text: o.text.clone(), colour: o.colour, align: Align::Left });
            longest = longest.max(length(&o.text, t));
        }
        height = band + longest + t;
    }
    Cell { chainage: section.chainage, shown, left: table_left, right: table_right, height, paths, labels, notes, datum }
}
