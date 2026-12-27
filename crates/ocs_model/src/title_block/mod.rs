//! The design of a title block: a sheet with a border, and an area of cells
//! that hold a logo, fixed text, values and a table of revisions.
//!
//! [`layout`] turns a design into rectangles, lines and texts, [`edit`]
//! changes its cells, [`store`] keeps it with the block and [`block`] makes
//! the objects of the block. Nothing here knows of the program's windows.

use serde::{Deserialize, Serialize};

use crate::catalog::paper_catalog::{Orientation, PaperSize, PaperUnits};
use crate::t;

pub mod block;
pub mod change;
pub mod edit;
pub mod layout;
pub mod store;
#[cfg(test)]
mod tests;

/// The form of the stored design. A higher one is from a newer program.
pub const VERSION: u32 = 1;
/// The columns of a revision, as its tags end and as wide as they are.
pub const REVISION_COLUMNS: [(&str, f64); 4] =
    [("NO", 1.0), ("DATE", 2.5), ("TEXT", 4.5), ("BY", 1.5)];
/// The most rows a table of revisions has.
pub const MOST_REVISIONS: u8 = 12;

/// The page as it is seen, with its margins, in `units`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    pub width: f64,
    pub height: f64,
    pub units: PaperUnits,
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    /// The lineweight of the border, in hundredths of a millimetre.
    pub weight: i16,
}

impl Sheet {
    pub fn new(paper: &PaperSize, orientation: Orientation) -> Self {
        let (width, height) = match orientation {
            Orientation::Portrait => (paper.width, paper.height),
            Orientation::Landscape => (paper.height, paper.width),
        };
        // The left edge has room for a binding.
        let (edge, left) = match paper.units {
            PaperUnits::Millimeters => (10.0, 20.0),
            PaperUnits::Inches => (0.5, 0.75),
        };
        Self {
            width,
            height,
            units: paper.units,
            left,
            right: edge,
            top: edge,
            bottom: edge,
            weight: 70,
        }
    }

    /// The page in millimetres.
    pub fn size_mm(&self) -> (f64, f64) {
        (self.units.to_mm(self.width), self.units.to_mm(self.height))
    }

    /// A millimetre on this page in the units of the page, larger on a large
    /// page: text for A0 is not read from as near as text for A4.
    fn step(&self) -> f64 {
        let (w, h) = self.size_mm();
        self.units.from_mm((w.min(h) / 297.0).clamp(0.7, 1.5))
    }
}

/// Where the cells are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Style {
    BottomStrip,
    RightStrip,
    CornerBlock,
}

impl Style {
    pub const ALL: [Style; 3] = [Style::BottomStrip, Style::RightStrip, Style::CornerBlock];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Axis {
    /// Side by side, from the left.
    Row,
    /// One above the other, from the top.
    Column,
}

/// A part of the area: one cell, or parts that share it by their weights.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Node {
    Split(Axis, Vec<(f64, Node)>),
    Leaf(Cell),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    /// Stays with the content when the cell moves, so that the values on the
    /// sheets can follow a cell whose name changed.
    pub id: u32,
    pub content: Content,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Content {
    Empty,
    Text {
        text: String,
        height: f64,
        align: Align,
    },
    Logo,
    Revisions {
        rows: u8,
        /// Kept, so that the table reads the same in every language.
        headings: [String; 4],
    },
    Field(Field),
}

impl Content {
    /// An empty table of revisions.
    pub fn revisions() -> Self {
        Self::Revisions {
            rows: 3,
            headings: [t!("Rev"), t!("Date"), t!("Description"), t!("By")]
                .map(|own| own.into_owned()),
        }
    }
}

/// A value with its label. `lines` above 1 gives as many values.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub label: String,
    pub tag: String,
    pub lines: u8,
    pub height: f64,
    pub align: Align,
    pub source: Source,
}

/// Where a value comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// Different on each sheet.
    Sheet,
    /// The same on every sheet: this custom property of the drawing.
    Shared(String),
    LayoutName,
    FileName,
    PlotDate,
    SaveDate,
    /// The scale of the sheet's viewport.
    Scale,
}

impl Source {
    /// The code of the field a value is read with. The scale has none here:
    /// it reads a viewport, which only a sheet has.
    pub fn code(&self) -> Option<String> {
        Some(match self {
            Source::Shared(property) => crate::entities::field::custom_property_code(property),
            Source::LayoutName => r"\AcVar ctab".to_string(),
            // The name and the extension, without the folder.
            Source::FileName => r#"\AcVar Filename \f "%fn6""#.to_string(),
            Source::PlotDate => r#"\AcVar PlotDate \f "yyyy-MM-dd""#.to_string(),
            Source::SaveDate => r#"\AcVar SaveDate \f "yyyy-MM-dd""#.to_string(),
            Source::Sheet | Source::Scale => return None,
        })
    }

    /// Whether a person types the value on each sheet.
    pub fn is_typed(&self) -> bool {
        matches!(self, Source::Sheet)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Design {
    pub version: u32,
    /// The same for every version of one design.
    pub id: String,
    /// Another one for each time the title block is made: the same one means
    /// the same block, also in another drawing.
    pub edition: String,
    pub sheet: Sheet,
    pub style: Style,
    /// The width and the height of the area of cells. A strip fills its side
    /// of the border and uses only the other one.
    pub area: (f64, f64),
    pub text_style: String,
    pub root: Node,
    /// The id of the next new cell.
    pub next: u32,
}

/// Gives the cells their ids while a start design is built.
struct Maker {
    next: u32,
    step: f64,
}

impl Maker {
    fn leaf(&mut self, content: Content) -> Node {
        let id = self.next;
        self.next += 1;
        Node::Leaf(Cell { id, content })
    }

    fn field(&mut self, label: &str, tag: &str, height: f64, source: Source) -> Node {
        let height = height * self.step;
        self.leaf(Content::Field(Field {
            label: label.to_uppercase(),
            tag: tag.to_string(),
            lines: 1,
            height,
            align: Align::Left,
            source,
        }))
    }
}

impl Design {
    /// A complete title block of `style` that needs no change to be useful.
    pub fn start(id: String, sheet: Sheet, style: Style) -> Self {
        let step = sheet.step();
        let mut make = Maker { next: 1, step };
        let shared = |name: &str| Source::Shared(name.to_string());
        let logo = make.leaf(Content::Logo);
        let project = make.field(&t!("Project"), "PROJECT", 3.5, shared("Project"));
        let client = make.field(&t!("Client"), "CLIENT", 3.5, shared("Client"));
        let mut title = make.field(&t!("Title"), "TITLE", 5.0, Source::Sheet);
        if let Node::Leaf(Cell {
            content: Content::Field(field),
            ..
        }) = &mut title
        {
            field.lines = 2;
        }
        let drawn = make.field(&t!("Drawn by"), "DRAWN", 2.5, Source::Sheet);
        let checked = make.field(&t!("Checked by"), "CHECKED", 2.5, Source::Sheet);
        let date = make.field(&t!("Date"), "DATE", 2.5, Source::Sheet);
        let scale = make.field(&t!("Scale"), "SCALE", 2.5, Source::Scale);
        let number = make.field(&t!("Sheet"), "SHEET", 5.0, Source::LayoutName);
        let revisions = make.leaf(Content::revisions());
        let row = |parts| Node::Split(Axis::Row, parts);
        let column = |parts| Node::Split(Axis::Column, parts);
        let (root, area) = match style {
            Style::BottomStrip => (
                row(vec![
                    (1.2, logo),
                    (2.5, column(vec![(1.0, project), (1.0, client)])),
                    (3.0, title),
                    (
                        2.0,
                        column(vec![
                            (1.0, row(vec![(1.0, drawn), (1.0, checked)])),
                            (1.0, row(vec![(1.0, date), (1.0, scale)])),
                        ]),
                    ),
                    (2.5, revisions),
                    (1.2, number),
                ]),
                (0.0, 36.0 * step),
            ),
            Style::RightStrip => (
                column(vec![
                    (2.0, revisions),
                    (2.0, logo),
                    (1.0, client),
                    (1.0, project),
                    (2.0, title),
                    (1.0, row(vec![(1.0, drawn), (1.0, checked)])),
                    (1.0, row(vec![(1.0, date), (1.0, scale)])),
                    (1.2, number),
                ]),
                (60.0 * step, 0.0),
            ),
            Style::CornerBlock => (
                column(vec![
                    (1.3, revisions),
                    (
                        2.0,
                        row(vec![
                            (1.0, logo),
                            (2.0, column(vec![(1.0, project), (1.0, client)])),
                        ]),
                    ),
                    (1.8, title),
                    (
                        1.0,
                        row(vec![
                            (1.0, drawn),
                            (1.0, checked),
                            (1.0, date),
                            (1.0, scale),
                            (1.0, number),
                        ]),
                    ),
                ]),
                (180.0 * step, 62.0 * step),
            ),
        };
        Self {
            version: VERSION,
            id,
            edition: String::new(),
            sheet,
            style,
            area,
            text_style: "Standard".to_string(),
            root,
            next: make.next,
        }
    }

    /// The cells in reading order.
    pub fn cells(&self) -> Vec<&Cell> {
        fn walk<'a>(node: &'a Node, cells: &mut Vec<&'a Cell>) {
            match node {
                Node::Leaf(cell) => cells.push(cell),
                Node::Split(_, parts) => parts.iter().for_each(|(_, part)| walk(part, cells)),
            }
        }
        let mut cells = Vec::new();
        walk(&self.root, &mut cells);
        cells
    }

    /// The name of each shared value without the spaces around it, which a
    /// field does not find.
    pub fn trim_names(&mut self) {
        fn walk(node: &mut Node) {
            match node {
                Node::Split(_, parts) => parts.iter_mut().for_each(|(_, part)| walk(part)),
                Node::Leaf(Cell {
                    content:
                        Content::Field(Field {
                            source: Source::Shared(name),
                            ..
                        }),
                    ..
                }) => *name = name.trim().to_string(),
                Node::Leaf(_) => {}
            }
        }
        walk(&mut self.root);
    }

    /// Whether the numbers and the cells of a stored design can be used.
    fn is_sound(&self) -> bool {
        fn size(value: f64) -> bool {
            value.is_finite() && value > 0.0 && value < 1e6
        }
        fn parts(node: &Node) -> bool {
            match node {
                Node::Leaf(_) => true,
                Node::Split(_, own) => {
                    !own.is_empty()
                        && own
                            .iter()
                            .all(|(weight, part)| size(*weight) && parts(part))
                }
            }
        }
        let sheet = &self.sheet;
        let edges = [sheet.left, sheet.right, sheet.top, sheet.bottom];
        let cells = self.cells();
        let mut ids: Vec<u32> = cells.iter().map(|cell| cell.id).collect();
        ids.sort_unstable();
        ids.dedup();
        size(sheet.width)
            && size(sheet.height)
            && edges.iter().all(|edge| *edge == 0.0 || size(*edge))
            && [self.area.0, self.area.1]
                .iter()
                .all(|own| *own == 0.0 || size(*own))
            && parts(&self.root)
            && cells.len() <= edit::MOST_CELLS
            && ids.len() == cells.len()
            && ids.last().is_some_and(|last| *last < self.next)
            && cells.iter().all(|cell| match &cell.content {
                Content::Empty | Content::Logo => true,
                Content::Text { height, .. } => size(*height),
                Content::Revisions { rows, .. } => (1..=MOST_REVISIONS).contains(rows),
                Content::Field(field) => size(field.height) && field.lines >= 1,
            })
    }

    pub fn cell(&self, id: u32) -> Option<&Cell> {
        self.cells().into_iter().find(|cell| cell.id == id)
    }

    /// The rows of the table of revisions, 0 without one.
    pub fn revision_rows(&self) -> u8 {
        self.cells()
            .iter()
            .find_map(|cell| match cell.content {
                Content::Revisions { rows, .. } => Some(rows),
                _ => None,
            })
            .unwrap_or(0)
    }

    /// The custom properties the values read.
    pub fn properties(&self) -> Vec<&str> {
        self.cells()
            .iter()
            .filter_map(|cell| match &cell.content {
                Content::Field(Field {
                    source: Source::Shared(property),
                    ..
                }) => Some(property.as_str()),
                _ => None,
            })
            .collect()
    }
}
