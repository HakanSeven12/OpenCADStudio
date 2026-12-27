//! Where the parts of a design are. Distances are in the units of the sheet
//! from the lower left corner of the paper, with y up.

use super::{Align, Axis, Cell, Content, Design, Node, Source, Style, REVISION_COLUMNS};
use crate::{t, tf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    fn inset(self, by: f64) -> Self {
        Self {
            x: self.x + by,
            y: self.y + by,
            w: self.w - 2.0 * by,
            h: self.h - 2.0 * by,
        }
    }

    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn top(&self) -> f64 {
        self.y + self.h
    }

    pub fn contains(&self, (x, y): (f64, f64)) -> bool {
        (self.x..=self.right()).contains(&x) && (self.y..=self.top()).contains(&y)
    }

    /// The parts of this one, by their weights.
    fn split<T>(self, axis: Axis, parts: &[(f64, T)]) -> Vec<(Rect, &T)> {
        let total: f64 = parts.iter().map(|(weight, _)| weight).sum();
        let mut before = 0.0;
        parts
            .iter()
            .map(|(weight, part)| {
                let (from, share) = (before / total, weight / total);
                before += weight;
                let rect = match axis {
                    Axis::Row => Rect {
                        x: self.x + self.w * from,
                        w: self.w * share,
                        ..self
                    },
                    Axis::Column => Rect {
                        y: self.top() - self.h * (from + share),
                        h: self.h * share,
                        ..self
                    },
                };
                (rect, part)
            })
            .collect()
    }
}

/// A text on the baseline at `at`, which is its start, middle or end by
/// `align`.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub at: (f64, f64),
    pub text: String,
    pub height: f64,
    pub align: Align,
    /// The room it has.
    pub width: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    pub cell: u32,
    pub tag: String,
    /// What to ask for.
    pub prompt: String,
    pub source: Source,
    /// Its place, with the default value as the text.
    pub label: Label,
    /// It is part of the table of revisions.
    pub revision: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub border: Rect,
    pub area: Rect,
    /// The largest part of the border without cells.
    pub free: Rect,
    pub cells: Vec<(u32, Rect)>,
    pub lines: Vec<[(f64, f64); 2]>,
    pub texts: Vec<Label>,
    pub values: Vec<Value>,
    /// The room for the logo.
    pub logo: Option<Rect>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutError {
    /// The margins and the cells leave no room.
    NoRoom,
    /// The cell is too small for its text.
    CellTooSmall(u32),
    SameTag(String),
    EmptyTag(u32),
}

impl LayoutError {
    pub fn message(&self) -> String {
        match self {
            LayoutError::NoRoom => {
                t!("The margins leave no room. Make them smaller or choose a larger paper.")
                    .into_owned()
            }
            LayoutError::CellTooSmall(_) => {
                t!("A cell is too small for its text. Make the cell larger or the text smaller.")
                    .into_owned()
            }
            LayoutError::SameTag(tag) => {
                tf!("Two cells use the name \"{}\". Give one another name.", tag).into_owned()
            }
            LayoutError::EmptyTag(_) => t!("Give each value a name without spaces.").into_owned(),
        }
    }

    /// The cell to change.
    pub fn cell(&self, design: &Design) -> Option<u32> {
        match self {
            LayoutError::CellTooSmall(id) | LayoutError::EmptyTag(id) => Some(*id),
            LayoutError::SameTag(tag) => design
                .cells()
                .iter()
                .rev()
                .find(|cell| match &cell.content {
                    Content::Field(field) => tags(&field.tag, field.lines).contains(tag),
                    _ => false,
                })
                .map(|cell| cell.id),
            LayoutError::NoRoom => None,
        }
    }
}

/// The names of the values of a field with `lines` lines.
pub fn tags(tag: &str, lines: u8) -> Vec<String> {
    if lines <= 1 {
        vec![tag.to_string()]
    } else {
        (1..=lines).map(|line| format!("{tag}_{line}")).collect()
    }
}

/// The name of a value of revision `row`, the oldest first.
pub fn revision_tag(row: u8, column: usize) -> String {
    format!("REV{row}_{}", REVISION_COLUMNS[column].0)
}

fn start(rect: Rect, align: Align) -> f64 {
    match align {
        Align::Left => rect.x,
        Align::Center => rect.x + rect.w / 2.0,
        Align::Right => rect.right(),
    }
}

struct Builder {
    step: f64,
    layout: Layout,
}

impl Builder {
    fn place(&mut self, node: &Node, rect: Rect) -> Result<(), LayoutError> {
        match node {
            Node::Leaf(cell) => {
                self.layout.cells.push((cell.id, rect));
                self.fill(cell, rect)
            }
            Node::Split(axis, parts) => {
                let parts = rect.split(*axis, parts);
                self.divide(
                    *axis,
                    &parts.iter().map(|(rect, _)| *rect).collect::<Vec<_>>(),
                );
                parts
                    .into_iter()
                    .try_for_each(|(rect, part)| self.place(part, rect))
            }
        }
    }

    /// The lines between `parts`.
    fn divide(&mut self, axis: Axis, parts: &[Rect]) {
        for part in parts.iter().skip(1) {
            self.layout.lines.push(match axis {
                Axis::Row => [(part.x, part.y), (part.x, part.top())],
                Axis::Column => [(part.x, part.top()), (part.right(), part.top())],
            });
        }
    }

    fn fill(&mut self, cell: &Cell, rect: Rect) -> Result<(), LayoutError> {
        let small = Err(LayoutError::CellTooSmall(cell.id));
        let pad = self.step;
        let inside = rect.inset(pad);
        if cell.content != Content::Empty && (inside.w <= 0.0 || inside.h <= 0.0) {
            return small;
        }
        match &cell.content {
            Content::Empty => {}
            Content::Logo => {
                self.layout.logo.get_or_insert(inside);
            }
            Content::Text {
                text,
                height,
                align,
            } => {
                let lines: Vec<&str> = text.lines().collect();
                let used = lines.len() as f64 * height * 1.4 - height * 0.4;
                if !lines.is_empty() && used > inside.h {
                    return small;
                }
                // In the middle of the cell.
                let top = inside.y + (inside.h + used) / 2.0;
                for (n, line) in lines.into_iter().enumerate() {
                    self.layout.texts.push(Label {
                        at: (
                            start(inside, *align),
                            top - height - n as f64 * height * 1.4,
                        ),
                        text: line.to_string(),
                        height: *height,
                        align: *align,
                        width: inside.w,
                    });
                }
            }
            Content::Field(field) => {
                if field.tag.trim().is_empty() || field.tag.contains(char::is_whitespace) {
                    return Err(LayoutError::EmptyTag(cell.id));
                }
                let mut top = inside.top();
                if !field.label.trim().is_empty() {
                    let height = 1.8 * self.step;
                    top -= height;
                    self.layout.texts.push(Label {
                        at: (inside.x, top),
                        text: field.label.clone(),
                        height,
                        align: Align::Left,
                        width: inside.w,
                    });
                    top -= 0.7 * self.step;
                }
                let lines = f64::from(field.lines.max(1));
                let used = lines * field.height * 1.4 - field.height * 0.4;
                let room = top - inside.y;
                if used > room + 1e-9 {
                    return small;
                }
                let first = top - (room - used) / 2.0 - field.height;
                let tags = tags(&field.tag, field.lines);
                let many = tags.len() > 1;
                for (n, tag) in tags.into_iter().enumerate() {
                    let name = if field.label.trim().is_empty() {
                        &field.tag
                    } else {
                        &field.label
                    };
                    self.layout.values.push(Value {
                        cell: cell.id,
                        tag,
                        prompt: if many {
                            format!("{name} {}", n + 1)
                        } else {
                            name.clone()
                        },
                        source: field.source.clone(),
                        label: Label {
                            at: (
                                start(inside, field.align),
                                first - n as f64 * field.height * 1.4,
                            ),
                            // A sheet with no viewport has no scale.
                            text: if field.source == Source::Scale {
                                "NTS".to_string()
                            } else {
                                String::new()
                            },
                            height: field.height,
                            align: field.align,
                            width: inside.w,
                        },
                        revision: false,
                    });
                }
            }
            Content::Revisions { rows, headings } => {
                return self.revisions(cell.id, *rows, headings, rect);
            }
        }
        Ok(())
    }

    /// A table with its headings at the top and the oldest revision at the
    /// bottom.
    fn revisions(
        &mut self,
        cell: u32,
        rows: u8,
        headings: &[String; 4],
        rect: Rect,
    ) -> Result<(), LayoutError> {
        let height = 2.0 * self.step;
        let pad = 0.6 * self.step;
        let lines = vec![(1.0, ()); usize::from(rows) + 1];
        let rows = rect.split(Axis::Column, &lines);
        let row_height = rows[0].0.h;
        if row_height < height * 1.4 {
            return Err(LayoutError::CellTooSmall(cell));
        }
        self.divide(
            Axis::Column,
            &rows.iter().map(|(rect, _)| *rect).collect::<Vec<_>>(),
        );
        let columns: Vec<(f64, usize)> = REVISION_COLUMNS
            .iter()
            .enumerate()
            .map(|(n, (_, weight))| (*weight, n))
            .collect();
        self.divide(
            Axis::Row,
            &rect
                .split(Axis::Row, &columns)
                .iter()
                .map(|(rect, _)| *rect)
                .collect::<Vec<_>>(),
        );
        let last = rows.len();
        for (n, (row, ())) in rows.into_iter().enumerate() {
            for (at, column) in row.split(Axis::Row, &columns) {
                let label = |text: String, height: f64| Label {
                    at: (at.x + pad, at.y + (at.h - height) / 2.0),
                    text,
                    height,
                    align: Align::Left,
                    width: at.w - 2.0 * pad,
                };
                if at.w <= 2.0 * pad {
                    return Err(LayoutError::CellTooSmall(cell));
                }
                if n == 0 {
                    let heading = headings[*column].to_uppercase();
                    self.layout.texts.push(label(heading, 1.8 * self.step));
                    continue;
                }
                let number = (last - n) as u8;
                self.layout.values.push(Value {
                    cell,
                    tag: revision_tag(number, *column),
                    prompt: format!("{} {number}", headings[*column]),
                    source: Source::Sheet,
                    label: label(String::new(), height),
                    revision: true,
                });
            }
        }
        Ok(())
    }
}

/// The area and the cells of `design`, also when a text does not fit; none
/// when there is no room for them.
pub fn bare_cells(design: &Design) -> Option<(Rect, Vec<(u32, Rect)>)> {
    let mut bare = design.clone();
    for cell in design.cells() {
        if let Some(cell) = bare.cell_mut(cell.id) {
            cell.content = Content::Empty;
        }
    }
    let layout = layout(&bare).ok()?;
    Some((layout.area, layout.cells))
}

/// The parts of `design`, or why it cannot be drawn.
pub fn layout(design: &Design) -> Result<Layout, LayoutError> {
    let sheet = &design.sheet;
    let step = sheet.step();
    let numbers = [
        sheet.width,
        sheet.height,
        sheet.left,
        sheet.right,
        sheet.top,
        sheet.bottom,
        design.area.0,
        design.area.1,
    ];
    let border = Rect {
        x: sheet.left,
        y: sheet.bottom,
        w: sheet.width - sheet.left - sheet.right,
        h: sheet.height - sheet.bottom - sheet.top,
    };
    let fits = |width: f64, height: f64| width > 0.0 && height > 0.0;
    if numbers.iter().any(|n| !n.is_finite() || *n < 0.0) || !fits(border.w, border.h) {
        return Err(LayoutError::NoRoom);
    }
    let area = match design.style {
        Style::BottomStrip => Rect {
            h: design.area.1,
            ..border
        },
        Style::RightStrip => Rect {
            x: border.right() - design.area.0,
            w: design.area.0,
            ..border
        },
        Style::CornerBlock => {
            let w = design.area.0.min(border.w);
            Rect {
                x: border.right() - w,
                y: border.y,
                w,
                h: design.area.1,
            }
        }
    };
    let above = Rect {
        y: area.top(),
        h: border.top() - area.top(),
        ..border
    };
    let beside = Rect {
        w: area.x - border.x,
        ..border
    };
    let free = match design.style {
        Style::BottomStrip => above,
        Style::RightStrip => beside,
        Style::CornerBlock if beside.w * beside.h > above.w * above.h => beside,
        Style::CornerBlock => above,
    };
    if !fits(area.w, area.h) || !fits(free.w, free.h) || area.top() > border.top() {
        return Err(LayoutError::NoRoom);
    }
    let mut build = Builder {
        step,
        layout: Layout {
            border,
            area,
            free,
            cells: Vec::new(),
            lines: Vec::new(),
            texts: Vec::new(),
            values: Vec::new(),
            logo: None,
        },
    };
    // The edges of the area that are not on the border.
    let whole = |a: f64, b: f64| (a - b).abs() < 1e-9;
    if !whole(area.top(), border.top()) {
        build
            .layout
            .lines
            .push([(area.x, area.top()), (area.right(), area.top())]);
    }
    if !whole(area.x, border.x) {
        build
            .layout
            .lines
            .push([(area.x, area.y), (area.x, area.top())]);
    }
    build.place(&design.root, area)?;
    let layout = build.layout;
    let mut seen = std::collections::HashSet::new();
    for value in &layout.values {
        if !seen.insert(value.tag.to_uppercase()) {
            return Err(LayoutError::SameTag(value.tag.clone()));
        }
    }
    Ok(layout)
}
