//! The cells laid out on sheets: in columns, from the top of a column down,
//! then the next column, then the next sheet. Each sheet gets its border,
//! the legend of the surfaces at its top left, a title block along its foot
//! (ours, or the fields of the user's own) and its number, counted again on
//! every run.

use super::cell::Cell;
use super::{fixed, length, Align, Kind, Label, Path, Spec};

/// One sheet of paper, in millimetres from its bottom left corner.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub number: usize,
    pub total: usize,
    /// The chainages of its sections, as read on the alignment.
    pub from: f64,
    pub to: f64,
    /// Raw chainages of its sections, in order.
    pub chainages: Vec<f64>,
    pub paths: Vec<Path>,
    pub labels: Vec<Label>,
    /// What a title block's attributes take, by tag.
    pub fields: Vec<(&'static str, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sheets {
    pub sheets: Vec<Sheet>,
    /// What could not be drawn as wanted, from every cell.
    pub notes: Vec<String>,
}

/// The tags a title block's attributes are filled by.
pub const TAGS: [&str; 7] = ["TITLE", "SCALE", "SHEET", "SHEETS", "CHAINAGE", "DATE", "NOTE"];

fn rectangle(x0: f64, y0: f64, x1: f64, y1: f64, kind: Kind) -> Path {
    Path { points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]], colour: None, kind }
}

/// Lays `cells` (in chainage order) out on sheets. `own_block`: draw our
/// own title block; without it only the fields are given, for the user's.
pub fn layout(cells: &[Cell], spec: &Spec, title: &str, date: &str, own_block: bool) -> Result<Sheets, String> {
    spec.check()?;
    if cells.is_empty() {
        return Err(crate::t!("There are no sections to put on sheets.").into_owned());
    }
    let t = spec.text;
    let [w, h] = spec.paper;
    let (x0, x1, y0, y1) = (spec.margin, w - spec.margin, spec.margin + spec.title_height, h - spec.margin);
    let drawn: Vec<_> = spec.styles.iter().filter(|s| s.drawn).collect();
    let legend = drawn.len() as f64 * 1.6 * t + t;
    let top = y1 - legend;
    let column = (x1 - x0) / spec.columns as f64;
    if column <= 0.0 || top <= y0 {
        return Err(crate::t!("The border, the title block and the legend leave no room for sections on the paper.").into_owned());
    }
    for c in cells {
        if -c.left > spec.centre + 1e-9 || c.right > column - spec.centre + 1e-9 {
            return Err(crate::tf!(
                "The section at chainage {} needs {} mm left of its centre line and {} mm right; a column gives {} and {}.",
                fixed(c.shown, spec.decimals),
                fixed(-c.left, 1),
                fixed(c.right, 1),
                fixed(spec.centre, 1),
                fixed(column - spec.centre, 1)
            )
            .into_owned());
        }
        if c.height > top - y0 + 1e-9 {
            return Err(crate::tf!("The section at chainage {} is {} mm high; a column is {} mm.", fixed(c.shown, spec.decimals), fixed(c.height, 1), fixed(top - y0, 1)).into_owned());
        }
    }

    // Which cells go on which sheet, and where.
    let mut placed: Vec<Vec<(usize, f64, f64)>> = Vec::new();
    let mut on: Vec<(usize, f64, f64)> = Vec::new();
    let (mut col, mut cursor) = (0usize, top);
    for (k, c) in cells.iter().enumerate() {
        if cursor - c.height < y0 - 1e-9 {
            col += 1;
            cursor = top;
            if col == spec.columns {
                col = 0;
                placed.push(std::mem::take(&mut on));
            }
        }
        let x = x0 + col as f64 * column + spec.centre;
        on.push((k, x, cursor - c.height));
        cursor -= c.height + t;
    }
    placed.push(on);

    let count = placed.len();
    let total = spec.total.unwrap_or(spec.first + count - 1);
    let scale = crate::tf!("H 1:{} V 1:{}", fixed(spec.scale, 0), fixed(spec.scale / spec.exaggeration, 0)).into_owned();
    let mut sheets = Vec::with_capacity(count);
    let mut notes = Vec::new();
    for (index, on) in placed.into_iter().enumerate() {
        let number = spec.first + index;
        let mut paths = vec![rectangle(x0, spec.margin, x1, y1, Kind::Border)];
        let mut labels = Vec::new();
        // The legend.
        for (k, s) in drawn.iter().enumerate() {
            let y = y1 - t - (k as f64 + 1.0) * 1.6 * t + 0.6 * t;
            paths.push(Path { points: vec![[x0 + t, y + 0.4 * t], [x0 + 4.0 * t, y + 0.4 * t]], colour: Some(s.colour), kind: Kind::Surface });
            labels.push(Label { at: [x0 + 5.0 * t, y], height: t, rotation: 0.0, text: s.shown().to_string(), colour: Some(s.colour), align: Align::Left });
        }
        let mut chainages = Vec::with_capacity(on.len());
        for (k, x, y) in &on {
            let c = &cells[*k];
            let (p, l) = c.moved(*x, *y);
            paths.extend(p);
            labels.extend(l);
            notes.extend(c.notes.iter().cloned());
            chainages.push(c.chainage);
        }
        let (from, to) = (cells[on[0].0].shown, cells[on[on.len() - 1].0].shown);
        let range = crate::tf!("CH {} TO {}", fixed(from, spec.decimals), fixed(to, spec.decimals)).into_owned();
        let sheet_text = crate::tf!("SHEET {} OF {}", number, total).into_owned();
        let fields = vec![
            ("TITLE", title.to_string()),
            ("SCALE", scale.clone()),
            ("SHEET", number.to_string()),
            ("SHEETS", total.to_string()),
            ("CHAINAGE", range.clone()),
            ("DATE", date.to_string()),
            ("NOTE", spec.note.clone()),
        ];
        if own_block && spec.title_height > 0.0 {
            let (b0, b1) = (spec.margin, spec.margin + spec.title_height);
            paths.push(rectangle(x0, b0, x1, b1, Kind::Title));
            let middle = (b0 + b1) / 2.0;
            let big = (1.5 * t).min(spec.title_height / 3.0);
            let small = t.min(spec.title_height / 4.0);
            if spec.note.trim().is_empty() {
                labels.push(Label { at: [x0 + t, middle - big / 2.0], height: big, rotation: 0.0, text: title.to_string(), colour: None, align: Align::Left });
            } else {
                // The note under the title.
                labels.push(Label { at: [x0 + t, middle - big / 2.0 + 0.75 * small], height: big, rotation: 0.0, text: title.to_string(), colour: None, align: Align::Left });
                labels.push(Label { at: [x0 + t, middle - big / 2.0 - 1.25 * small], height: small, rotation: 0.0, text: spec.note.clone(), colour: None, align: Align::Left });
                if length(&spec.note, small) + length(&range, small) / 2.0 + 2.0 * t > (x1 - x0) / 2.0 {
                    notes.push(crate::t!("The note is longer than the left half of the title block: it may run into the chainages.").into_owned());
                }
            }
            let centre = (x0 + x1) / 2.0;
            labels.push(Label { at: [centre, middle + 0.25 * small], height: small, rotation: 0.0, text: range.clone(), colour: None, align: Align::Centre });
            labels.push(Label { at: [centre, middle - 1.25 * small], height: small, rotation: 0.0, text: scale.clone(), colour: None, align: Align::Centre });
            labels.push(Label { at: [x1 - t, middle + 0.25 * small], height: small, rotation: 0.0, text: date.to_string(), colour: None, align: Align::Right });
            labels.push(Label { at: [x1 - t, middle - 1.25 * big], height: big, rotation: 0.0, text: sheet_text.clone(), colour: None, align: Align::Right });
            if length(title, big) + length(&range, small) / 2.0 + 2.0 * t > (x1 - x0) / 2.0 {
                notes.push(crate::t!("The title is longer than the left half of the title block: it may run into the chainages.").into_owned());
            }
        }
        sheets.push(Sheet { number, total, from, to, chainages, paths, labels, fields });
    }
    // Each said once.
    let mut seen = std::collections::HashSet::new();
    notes.retain(|n| seen.insert(n.clone()));
    Ok(Sheets { sheets, notes })
}
