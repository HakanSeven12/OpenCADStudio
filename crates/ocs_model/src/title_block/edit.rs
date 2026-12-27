//! Changes to the cells of a design. After each one the cells fill the area.

use super::layout::{bare_cells, tags, Rect};
use super::{Axis, Cell, Content, Design, Node, Sheet, Style};

/// The most cells, so that the stored design keeps to its limit.
pub const MOST_CELLS: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// The length of the edge that `b` shares with `a` on the side `to`.
fn shared_edge(a: Rect, b: Rect, to: Direction) -> f64 {
    let near = |x: f64, y: f64| (x - y).abs() < 1e-6 * (a.w + a.h);
    let across = |b: Rect| (a.top().min(b.top()) - a.y.max(b.y)).max(0.0);
    let along = |b: Rect| (a.right().min(b.right()) - a.x.max(b.x)).max(0.0);
    match to {
        Direction::Left if near(b.right(), a.x) => across(b),
        Direction::Right if near(b.x, a.right()) => across(b),
        Direction::Up if near(b.y, a.top()) => along(b),
        Direction::Down if near(b.top(), a.y) => along(b),
        _ => 0.0,
    }
}

impl Node {
    fn leaf_mut(&mut self, id: u32) -> Option<&mut Cell> {
        match self {
            Node::Leaf(cell) => (cell.id == id).then_some(cell),
            Node::Split(_, parts) => parts.iter_mut().find_map(|(_, part)| part.leaf_mut(id)),
        }
    }

    /// The parts that cell `id` is one of, with its place in them.
    fn parts_of(&mut self, id: u32) -> Option<(&mut Vec<(f64, Node)>, usize)> {
        let Node::Split(_, parts) = self else {
            return None;
        };
        let own = parts
            .iter()
            .position(|(_, part)| matches!(part, Node::Leaf(cell) if cell.id == id));
        if let Some(n) = own {
            return Some((parts, n));
        }
        parts.iter_mut().find_map(|(_, part)| part.parts_of(id))
    }

    /// A split of one part is that part.
    fn tidy(&mut self) {
        if let Node::Split(_, parts) = self {
            for (_, part) in parts.iter_mut() {
                part.tidy();
            }
            if parts.len() == 1 {
                *self = parts.remove(0).1;
            }
        }
    }
}

impl Design {
    pub fn cell_mut(&mut self, id: u32) -> Option<&mut Cell> {
        self.root.leaf_mut(id)
    }

    /// The cell beside `id`: the one with the longest common edge.
    pub fn neighbour(&self, id: u32, to: Direction) -> Option<u32> {
        // Only the rectangles matter, so a text that does not fit is no bar.
        let (_, cells) = bare_cells(self)?;
        let own = cells.iter().find(|(cell, _)| *cell == id)?.1;
        cells
            .iter()
            .map(|(cell, rect)| (*cell, shared_edge(own, *rect, to)))
            .filter(|(_, edge)| *edge > 1e-9)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(cell, _)| cell)
    }

    /// Changes the places of two cells. The sizes stay.
    pub fn swap(&mut self, a: u32, b: u32) -> bool {
        let (Some(first), Some(second)) = (self.cell(a).cloned(), self.cell(b).cloned()) else {
            return false;
        };
        if a == b {
            return false;
        }
        // The second takes a free id meanwhile, so that it is still found.
        let free = self.next;
        for (id, cell) in [
            (
                b,
                Cell {
                    id: free,
                    ..first.clone()
                },
            ),
            (a, second),
            (free, first),
        ] {
            if let Some(place) = self.cell_mut(id) {
                *place = cell;
            }
        }
        true
    }

    pub fn move_cell(&mut self, id: u32, to: Direction) -> bool {
        self.neighbour(id, to)
            .is_some_and(|other| self.swap(id, other))
    }

    fn new_cell(&mut self) -> Option<(u32, Node)> {
        (self.cells().len() < MOST_CELLS).then(|| {
            let id = self.next;
            self.next += 1;
            let content = Content::Empty;
            (id, Node::Leaf(Cell { id, content }))
        })
    }

    /// Divides cell `id` in two halves and returns the new, empty one.
    pub fn split_cell(&mut self, id: u32, axis: Axis) -> Option<u32> {
        self.cell(id)?;
        let (new, node) = self.new_cell()?;
        fn divide(at: &mut Node, id: u32, axis: Axis, node: Node) {
            match at {
                Node::Leaf(cell) if cell.id == id => {
                    let own = Node::Leaf(cell.clone());
                    *at = Node::Split(axis, vec![(1.0, own), (1.0, node)]);
                }
                Node::Leaf(_) => {}
                Node::Split(_, parts) => {
                    for (_, part) in parts {
                        divide(part, id, axis, node.clone());
                    }
                }
            }
        }
        divide(&mut self.root, id, axis, node);
        Some(new)
    }

    /// Adds an empty cell after cell `id`, in the same row or column.
    pub fn add_cell(&mut self, id: u32) -> Option<u32> {
        if matches!(&self.root, Node::Leaf(cell) if cell.id == id) {
            return self.split_cell(id, Axis::Row);
        }
        self.cell(id)?;
        let (new, node) = self.new_cell()?;
        let (parts, n) = self.root.parts_of(id)?;
        let weight = parts[n].0;
        parts.insert(n + 1, (weight, node));
        Some(new)
    }

    /// Removes cell `id`; its neighbours take the room. The last cell stays.
    pub fn remove_cell(&mut self, id: u32) -> bool {
        let Some((parts, n)) = self.root.parts_of(id) else {
            return false;
        };
        parts.remove(n);
        self.root.tidy();
        true
    }

    /// Fills cell `id` with something else. It becomes another cell, so that
    /// no value on a sheet follows it there.
    pub fn replace(&mut self, id: u32, content: Content) -> Option<u32> {
        let new = self.next;
        *self.cell_mut(id)? = Cell { id: new, content };
        self.next += 1;
        Some(new)
    }

    /// Starts again with the cells of `style`. They are other cells than
    /// before; the values on the sheets follow by their names.
    pub fn restart(&mut self, style: Style) {
        fn shift(node: &mut Node, by: u32) {
            match node {
                Node::Leaf(cell) => cell.id += by,
                Node::Split(_, parts) => parts.iter_mut().for_each(|(_, part)| shift(part, by)),
            }
        }
        let mut new = Design::start(self.id.clone(), self.sheet.clone(), style);
        shift(&mut new.root, self.next);
        new.next += self.next;
        new.edition.clone_from(&self.edition);
        new.text_style.clone_from(&self.text_style);
        *self = new;
    }

    /// Goes to `sheet`. In other units, the cells and the texts keep their
    /// size on the paper.
    pub fn set_sheet(&mut self, sheet: Sheet) {
        let factor = sheet.units.from_mm(self.sheet.units.to_mm(1.0));
        self.sheet = sheet;
        if factor == 1.0 {
            return;
        }
        self.area = (self.area.0 * factor, self.area.1 * factor);
        let ids: Vec<u32> = self.cells().iter().map(|cell| cell.id).collect();
        for id in ids {
            match self.cell_mut(id).map(|cell| &mut cell.content) {
                Some(Content::Text { height, .. }) => *height *= factor,
                Some(Content::Field(field)) => field.height *= factor,
                _ => {}
            }
        }
    }

    /// The share of cell `id` beside the others of its row or column.
    pub fn weight(&mut self, id: u32) -> Option<f64> {
        self.root.parts_of(id).map(|(parts, n)| parts[n].0)
    }

    pub fn set_weight(&mut self, id: u32, weight: f64) -> bool {
        if !(0.1..=20.0).contains(&weight) {
            return false;
        }
        let Some((parts, n)) = self.root.parts_of(id) else {
            return false;
        };
        parts[n].0 = weight;
        true
    }

    /// `base`, or `base_2` and so on while another cell than `id` has it.
    pub fn free_tag(&self, base: &str, id: u32) -> String {
        let taken: Vec<String> = self
            .cells()
            .into_iter()
            .filter(|cell| cell.id != id)
            .filter_map(|cell| match &cell.content {
                Content::Field(field) => {
                    let mut all = tags(&field.tag, field.lines);
                    all.push(field.tag.clone());
                    Some(all)
                }
                _ => None,
            })
            .flatten()
            .map(|tag| tag.to_uppercase())
            .collect();
        std::iter::once(base.to_string())
            .chain((2..).map(|n| format!("{base}_{n}")))
            .find(|tag| !taken.contains(&tag.to_uppercase()))
            .unwrap_or_default()
    }
}
