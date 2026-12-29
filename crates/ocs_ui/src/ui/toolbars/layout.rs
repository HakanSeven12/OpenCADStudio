//! Where the toolbars are: docked in rows on a side of the window, or
//! floating. Pure geometry, so it is tested without a window.
//!
//! A side holds rows; row 0 is at the window edge and the rows count
//! inwards. Within a row each toolbar has an offset along the row; the
//! toolbars are packed in offset order and never overlap. A row that is too
//! long for the window wraps its last toolbars into a row of their own, so
//! nothing is cut off.

use iced::{Point, Rectangle, Size};
use serde::{Deserialize, Serialize};

use crate::ui::cui::{ToolbarPos, Workspace};
use crate::ui::style::toolbar_metrics as tm;

/// Where a floating toolbar without a place of its own goes: over the
/// drawing area, below the title bar, menu bar and the top toolbar rows.
pub const UNPLACED: (f32, f32) = (80.0, 160.0);
/// How far each further one steps down and right.
pub const UNPLACED_STEP: f32 = 24.0;

/// A side of the window a toolbar docks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Top, Side::Bottom, Side::Left, Side::Right];

    /// Its place in `ALL`, to index per-side values.
    pub fn index(self) -> usize {
        match self {
            Side::Top => 0,
            Side::Bottom => 1,
            Side::Left => 2,
            Side::Right => 3,
        }
    }

    /// The customization file's side for it.
    pub fn to_pos(self) -> crate::ui::cui::ToolbarPos {
        use crate::ui::cui::ToolbarPos;
        match self {
            Side::Top => ToolbarPos::Top,
            Side::Bottom => ToolbarPos::Bottom,
            Side::Left => ToolbarPos::Left,
            Side::Right => ToolbarPos::Right,
        }
    }

    /// Whether its rows run left to right.
    pub fn horizontal(self) -> bool {
        matches!(self, Side::Top | Side::Bottom)
    }

    pub fn from_pos(pos: ToolbarPos) -> Option<Side> {
        match pos {
            ToolbarPos::Top => Some(Side::Top),
            ToolbarPos::Bottom => Some(Side::Bottom),
            ToolbarPos::Left => Some(Side::Left),
            ToolbarPos::Right => Some(Side::Right),
            ToolbarPos::Floating => None,
        }
    }
}

/// Where one shown toolbar is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Placement {
    Docked {
        side: Side,
        row: u16,
        /// Distance along the row from its start, px.
        offset: f32,
    },
    Floating {
        x: f32,
        y: f32,
        /// Buttons per line (a reshaped toolbar); 0 lays all in one line.
        cols: u16,
    },
}

/// The toolbars a workspace shows and where.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolbarLayout {
    /// Shown toolbars by alias, each once.
    pub shown: Vec<(String, Placement)>,
    /// Floating toolbars, bottom first; the last is drawn on top.
    pub z: Vec<String>,
}

/// One docked toolbar laid out: its alias and its span along the row.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub alias: String,
    pub start: f32,
    pub len: f32,
}

/// Where a dragged toolbar would land.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DropTarget {
    /// In row `row` of `side` (an existing row), at `offset`.
    Row { side: Side, row: u16, offset: f32 },
    /// In a new row inserted at `row` of `side`, at `offset`.
    NewRow { side: Side, row: u16, offset: f32 },
    /// Floating, its top-left corner here.
    Float(Point),
}

impl ToolbarLayout {
    /// Seed a workspace's layout from the customization file's defaults:
    /// docked toolbars in their rows in offset order, floating ones where
    /// the file puts them.
    pub fn seed(workspace: &Workspace) -> ToolbarLayout {
        let mut layout = ToolbarLayout::default();
        for shown in workspace.toolbars.iter().filter(|t| t.display) {
            let placement = match Side::from_pos(shown.pos) {
                Some(side) => Placement::Docked {
                    side,
                    row: shown.row,
                    offset: shown.offset,
                },
                None => match layout.floating_at(shown.x, shown.y) {
                    Placement::Floating { x, y, .. } => Placement::Floating {
                        x,
                        y,
                        cols: shown.cols,
                    },
                    docked => docked,
                },
            };
            layout.show(&shown.alias, placement);
        }
        layout
    }

    /// The shown toolbars as a workspace keeps them: the inverse of
    /// [`ToolbarLayout::seed`].
    pub fn to_workspace(&self) -> Vec<crate::ui::cui::WorkspaceToolbar> {
        use crate::ui::cui::{ToolbarPos, WorkspaceToolbar};
        self.shown
            .iter()
            .map(|(alias, at)| match *at {
                Placement::Docked { side, row, offset } => WorkspaceToolbar {
                    alias: alias.clone(),
                    pos: side.to_pos(),
                    row,
                    offset,
                    ..WorkspaceToolbar::default()
                },
                Placement::Floating { x, y, cols } => WorkspaceToolbar {
                    alias: alias.clone(),
                    pos: ToolbarPos::Floating,
                    x,
                    y,
                    cols,
                    ..WorkspaceToolbar::default()
                },
            })
            .collect()
    }

    /// Floating at `x`, `y` (window coordinates). A toolbar the
    /// customization file gives no place (0, 0) floats over the drawing
    /// area instead of the title bar, a step down and right from the last
    /// one put there.
    pub fn floating_at(&self, x: f32, y: f32) -> Placement {
        if x != 0.0 || y != 0.0 {
            return Placement::Floating { x, y, cols: 0 };
        }
        let (x0, y0) = UNPLACED;
        let mut step = 0.0;
        while self.shown.iter().any(|(_, at)| {
            matches!(at, Placement::Floating { x, y, .. }
                if (x - (x0 + step)).abs() < 1.0 && (y - (y0 + step)).abs() < 1.0)
        }) {
            step += UNPLACED_STEP;
        }
        Placement::Floating {
            x: x0 + step,
            y: y0 + step,
            cols: 0,
        }
    }

    pub fn placement(&self, alias: &str) -> Option<Placement> {
        self.shown
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(alias))
            .map(|(_, placement)| *placement)
    }

    pub fn is_shown(&self, alias: &str) -> bool {
        self.placement(alias).is_some()
    }

    /// Show `alias` at `placement`, or move it there.
    pub fn show(&mut self, alias: &str, placement: Placement) {
        self.place(alias, placement);
        self.tidy();
    }

    /// [`show`](Self::show), leaving the rows as they are numbered: while a
    /// toolbar is dragged, a row it left stays in its band, empty.
    pub fn place(&mut self, alias: &str, placement: Placement) {
        match self
            .shown
            .iter_mut()
            .find(|(known, _)| known.eq_ignore_ascii_case(alias))
        {
            Some((_, at)) => *at = placement,
            None => self.shown.push((alias.to_string(), placement)),
        }
        self.z.retain(|known| !known.eq_ignore_ascii_case(alias));
        if matches!(placement, Placement::Floating { .. }) {
            self.z.push(alias.to_string());
        }
    }

    /// Hide `alias`. Answers whether it was shown.
    pub fn hide(&mut self, alias: &str) -> bool {
        let before = self.shown.len();
        self.lift(alias);
        self.tidy();
        before != self.shown.len()
    }

    /// Take `alias` out to drag it: the others keep their rows, the one it
    /// was alone in staying, empty, until [`tidy`](Self::tidy).
    pub fn lift(&mut self, alias: &str) {
        self.shown
            .retain(|(known, _)| !known.eq_ignore_ascii_case(alias));
        self.z.retain(|known| !known.eq_ignore_ascii_case(alias));
    }

    /// Bring a floating toolbar to the top.
    pub fn raise(&mut self, alias: &str) {
        if let Some(index) = self.z.iter().position(|k| k.eq_ignore_ascii_case(alias)) {
            let alias = self.z.remove(index);
            self.z.push(alias);
        }
    }

    /// Put a toolbar where a drop lands while the drag goes on: the rows
    /// keep their numbers, an empty one included.
    pub fn apply_drop_held(&mut self, alias: &str, target: DropTarget) {
        let placement = match target {
            DropTarget::Row { side, row, offset } => Placement::Docked { side, row, offset },
            DropTarget::NewRow { side, row, offset } => {
                // Rows at and past `row` move one inwards; the toolbar
                // being moved is placed after.
                for (known, placement) in &mut self.shown {
                    if known.eq_ignore_ascii_case(alias) {
                        continue;
                    }
                    if let Placement::Docked {
                        side: s, row: r, ..
                    } = placement
                    {
                        if *s == side && *r >= row {
                            *r += 1;
                        }
                    }
                }
                Placement::Docked { side, row, offset }
            }
            DropTarget::Float(at) => {
                let cols = match self.placement(alias) {
                    Some(Placement::Floating { cols, .. }) => cols,
                    _ => 0,
                };
                Placement::Floating {
                    x: at.x,
                    y: at.y,
                    cols,
                }
            }
        };
        self.place(alias, placement);
    }

    /// While `alias` is dragged along a row, the toolbars it runs into make
    /// way, whichever way it goes: those whose middle is before its middle
    /// are pushed towards the row's start, the others towards its end. Once
    /// they are tight against the start or the end it stops; once its
    /// middle passes a neighbour's, that neighbour goes to its other side.
    pub fn make_way(&mut self, alias: &str, band_len: f32, len: &dyn Fn(&str, Side) -> f32) {
        let Some(Placement::Docked { side, row, offset }) = self.placement(alias) else {
            return;
        };
        let mut others = self.clone();
        others.lift(alias);
        let laid = others.rows(side, band_len, len);
        let Some(slots) = laid.get(usize::from(row)) else {
            return;
        };
        let length = len(alias, side);
        let middle = offset + length / 2.0;
        let (before, after): (Vec<&Slot>, Vec<&Slot>) = slots
            .iter()
            .partition(|slot| slot.start + slot.len / 2.0 < middle);
        let room_before: f32 = before.iter().map(|slot| slot.len + tm::DOCK_GAP).sum();
        let room_after: f32 = after.iter().map(|slot| tm::DOCK_GAP + slot.len).sum();
        let start = offset
            .min(band_len - length - room_after)
            .max(room_before)
            .max(0.0);
        let mut moved = vec![(alias.to_string(), start)];
        let mut edge = start - tm::DOCK_GAP;
        for slot in before.iter().rev() {
            let at = slot.start.min(edge - slot.len);
            moved.push((slot.alias.clone(), at));
            edge = at - tm::DOCK_GAP;
        }
        let mut edge = start + length + tm::DOCK_GAP;
        for slot in &after {
            let at = slot.start.max(edge);
            moved.push((slot.alias.clone(), at));
            edge = at + slot.len + tm::DOCK_GAP;
        }
        for (name, at) in moved {
            if let Some((_, placement)) = self
                .shown
                .iter_mut()
                .find(|(known, _)| known.eq_ignore_ascii_case(&name))
            {
                *placement = Placement::Docked {
                    side,
                    row,
                    offset: at,
                };
            }
        }
    }

    /// Number the rows of every side 0, 1, 2… with no empty ones between,
    /// such as a drag left.
    pub fn tidy(&mut self) {
        for side in Side::ALL {
            let mut used: Vec<u16> = self
                .shown
                .iter()
                .filter_map(|(_, placement)| match placement {
                    Placement::Docked { side: s, row, .. } if *s == side => Some(*row),
                    _ => None,
                })
                .collect();
            used.sort_unstable();
            used.dedup();
            for (_, placement) in &mut self.shown {
                if let Placement::Docked { side: s, row, .. } = placement {
                    if *s == side {
                        let index = used.iter().position(|r| r == row).unwrap_or(0);
                        *row = u16::try_from(index).unwrap_or(u16::MAX);
                    }
                }
            }
        }
    }

    /// The rows of `side` laid out along a band `band_len` px long, each
    /// toolbar `len(alias, side)` px long. Overlaps are pushed along; a row too
    /// long wraps its last toolbars into new rows after it.
    pub fn rows(
        &self,
        side: Side,
        band_len: f32,
        len: &dyn Fn(&str, Side) -> f32,
    ) -> Vec<Vec<Slot>> {
        let mut by_row: Vec<(u16, f32, &str)> = self
            .shown
            .iter()
            .filter_map(|(alias, placement)| match placement {
                Placement::Docked {
                    side: s,
                    row,
                    offset,
                } if *s == side => Some((*row, *offset, alias.as_str())),
                _ => None,
            })
            .collect();
        by_row.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut rows: Vec<Vec<Slot>> = Vec::new();
        let mut current_row = None;
        for (row, offset, alias) in by_row {
            if current_row != Some(row) {
                // A row left empty by a drag keeps its place.
                while rows.len() < usize::from(row) {
                    rows.push(Vec::new());
                }
                rows.push(Vec::new());
                current_row = Some(row);
            }
            let length = len(alias, side);
            let last = rows.len() - 1;
            let end = rows[last]
                .last()
                .map_or(0.0, |slot| slot.start + slot.len + tm::DOCK_GAP);
            let mut start = offset.max(end).max(0.0);
            // Slide back to fit the band, as far as the toolbar before allows.
            if start + length > band_len {
                start = (band_len - length).max(end);
            }
            if start + length > band_len && !rows[last].is_empty() {
                // It does not fit: it starts a row of its own after this one.
                rows.push(Vec::new());
                start = 0.0;
            }
            let last = rows.len() - 1;
            rows[last].push(Slot {
                alias: alias.to_string(),
                start,
                len: length,
            });
        }
        rows
    }

    /// Store the docked toolbars as they are drawn in `area`: a row too
    /// long for its band wraps into rows of its own, so each stored row is
    /// a drawn row, and each toolbar's offset is where it is drawn. A drop
    /// is judged on drawn rows, so it lands in the row it is shown on.
    pub fn settle(
        &mut self,
        area: Rectangle,
        thickness: f32,
        held: [usize; 4],
        len: &dyn Fn(&str, Side) -> f32,
    ) {
        let spans = self.band_spans(area, thickness, held, len);
        for side in Side::ALL {
            let (_, band_len) = spans[side.index()];
            let laid = self.rows(side, band_len, len);
            for (index, row) in laid.iter().enumerate() {
                for slot in row {
                    if let Some((_, placement)) = self
                        .shown
                        .iter_mut()
                        .find(|(alias, _)| alias.eq_ignore_ascii_case(&slot.alias))
                    {
                        *placement = Placement::Docked {
                            side,
                            row: u16::try_from(index).unwrap_or(u16::MAX),
                            offset: slot.start,
                        };
                    }
                }
            }
        }
    }

    /// Where each side's band runs in `area` (by `Side::index`): its start
    /// along the band (x for the top and bottom, y for the sides) and its
    /// length. The top and bottom bands run the area's full width; the side
    /// bands run between them. A band keeps at least its `held` rows.
    pub fn band_spans(
        &self,
        area: Rectangle,
        thickness: f32,
        held: [usize; 4],
        len: &dyn Fn(&str, Side) -> f32,
    ) -> [(f32, f32); 4] {
        let depth = |side: Side| {
            self.rows(side, area.width, len)
                .len()
                .max(held[side.index()]) as f32
                * thickness
        };
        let (top, bottom) = (depth(Side::Top), depth(Side::Bottom));
        let mut out = [(0.0, 0.0); 4];
        for side in Side::ALL {
            out[side.index()] = if side.horizontal() {
                (area.x, area.width)
            } else {
                (area.y + top, (area.height - top - bottom).max(0.0))
            };
        }
        out
    }
}

/// The geometry a drop is judged against.
pub struct DropContext<'a> {
    /// The window's area the bands sit in (inside the title bar, ribbon
    /// and command line).
    pub area: Rectangle,
    /// A docked row's thickness.
    pub thickness: f32,
    /// Where on the dragged toolbar the pointer holds it, from its start.
    pub grab: f32,
    /// Each toolbar's length along a row at a side (down a left or right
    /// band a control is one button long), the dragged one's too.
    pub lengths: &'a dyn Fn(&str, Side) -> f32,
    /// The rows each side had when the drag started (by `Side::index`):
    /// the bands keep that depth while the toolbar is away, so the place
    /// it came from still takes it back.
    pub held: [usize; 4],
}

/// The number of rows on each side (by `Side::index`) in `area`.
pub fn rows_per_side(
    layout: &ToolbarLayout,
    area: Rectangle,
    thickness: f32,
    lengths: &dyn Fn(&str, Side) -> f32,
) -> [usize; 4] {
    let spans = layout.band_spans(area, thickness, [0; 4], lengths);
    let mut out = [0; 4];
    for side in Side::ALL {
        let (_, band_len) = spans[side.index()];
        out[side.index()] = layout.rows(side, band_len, lengths).len();
    }
    out
}

/// Where a toolbar dragged to `point` lands. `float_only`: Ctrl is held, or
/// docked toolbars are locked.
pub fn drop_target(
    layout: &ToolbarLayout,
    alias: &str,
    ctx: &DropContext<'_>,
    point: Point,
    float_only: bool,
) -> DropTarget {
    let float = DropTarget::Float(Point::new(point.x - ctx.grab, point.y - tm::FLOAT_BORDER));
    if float_only {
        return float;
    }
    // The other toolbars as they are, without the dragged one.
    let mut others = layout.clone();
    others.hide(alias);
    let area = ctx.area;
    let spans = others.band_spans(area, ctx.thickness, ctx.held, ctx.lengths);
    // A band's own rows first, then its drop margin: the top band's margin
    // reaches over the top of the side bands, and a toolbar let go there
    // goes into the side band it is over.
    for margin in [0.0, tm::DROP_MARGIN] {
        if let Some(target) = band_drop(&others, alias, ctx, &spans, point, margin) {
            return target;
        }
    }
    float
}

/// The docked drop at `point` in the band within `margin` px of its rows.
fn band_drop(
    others: &ToolbarLayout,
    alias: &str,
    ctx: &DropContext<'_>,
    spans: &[(f32, f32); 4],
    point: Point,
    margin: f32,
) -> Option<DropTarget> {
    let area = ctx.area;
    for side in Side::ALL {
        let (start, band_len) = spans[side.index()];
        let laid = others.rows(side, band_len, ctx.lengths);
        let rows = laid.len();
        let depth = rows.max(ctx.held[side.index()]) as f32 * ctx.thickness;
        // Distance from the area's edge inwards, and along the band from
        // where it starts (the side bands start under the top band).
        let (inward, along) = match side {
            Side::Top => (point.y - area.y, point.x - start),
            Side::Bottom => (area.y + area.height - point.y, point.x - start),
            Side::Left => (point.x - area.x, point.y - start),
            Side::Right => (area.x + area.width - point.x, point.y - start),
        };
        let across_ok = (0.0..=band_len).contains(&along);
        if !across_ok || inward < 0.0 || inward > depth + margin {
            continue;
        }
        let row = (inward / ctx.thickness).floor().max(0.0) as usize;
        let slots = laid.get(row).map(Vec::as_slice).unwrap_or_default();
        let len = (ctx.lengths)(alias, side);
        let offset = snap_offset((along - ctx.grab).max(0.0), len, slots);
        return Some(if row < rows {
            DropTarget::Row {
                side,
                row: u16::try_from(row).unwrap_or(u16::MAX),
                offset,
            }
        } else {
            DropTarget::NewRow {
                side,
                row: u16::try_from(rows).unwrap_or(u16::MAX),
                offset,
            }
        });
    }
    None
}

/// A docked drop's offset moved tight against the row's start or a
/// neighbour's edge when it is within `tm::FLOAT_SNAP` px of it: after
/// the end of a toolbar, or before the start of one (the dragged toolbar
/// `len` px long).
pub fn snap_offset(offset: f32, len: f32, slots: &[Slot]) -> f32 {
    let mut best: Option<(f32, f32)> = None;
    let mut consider = |to: f32| {
        let distance = (offset - to).abs();
        if to >= 0.0 && distance <= tm::FLOAT_SNAP && best.is_none_or(|(_, known)| distance < known)
        {
            best = Some((to, distance));
        }
    };
    consider(0.0);
    for slot in slots {
        consider(slot.start + slot.len + tm::DOCK_GAP);
        consider(slot.start - tm::DOCK_GAP - len);
    }
    best.map_or(offset, |(to, _)| to)
}

/// One item of a toolbar as laid out: how long it is along a line, and
/// whether it is a separator (dropped at the start or end of a line).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub len: f32,
    pub separator: bool,
}

/// A floating toolbar's items in lines of at most `cols` buttons
/// (separators do not count, and are dropped where a line breaks); 0 keeps
/// one line. Answers the item indices per line.
pub fn reflow(cells: &[Cell], cols: u16) -> Vec<Vec<usize>> {
    let cols = if cols == 0 {
        usize::MAX
    } else {
        usize::from(cols)
    };
    let mut lines: Vec<Vec<usize>> = vec![Vec::new()];
    let mut count = 0usize;
    for (index, cell) in cells.iter().enumerate() {
        if cell.separator {
            if count > 0 && count < cols {
                if let Some(line) = lines.last_mut() {
                    line.push(index);
                }
            }
            continue;
        }
        if count == cols {
            lines.push(Vec::new());
            count = 0;
        }
        if let Some(line) = lines.last_mut() {
            line.push(index);
        }
        count += 1;
    }
    for line in &mut lines {
        while line.last().is_some_and(|&i| cells[i].separator) {
            line.pop();
        }
    }
    lines.retain(|line| !line.is_empty());
    lines
}

/// The size of reflowed lines, each `thickness` px high.
pub fn lines_size(cells: &[Cell], lines: &[Vec<usize>], thickness: f32) -> Size {
    let width = lines
        .iter()
        .map(|line| line.iter().map(|&i| cells[i].len).sum::<f32>())
        .fold(0.0, f32::max);
    Size::new(width, lines.len().max(1) as f32 * thickness)
}

/// The number of buttons per line that fits `width`, at least one.
pub fn cols_for_width(cells: &[Cell], width: f32) -> u16 {
    let buttons = cells.iter().filter(|c| !c.separator).count();
    let mut best = 1u16;
    for cols in 1..=buttons {
        let cols = u16::try_from(cols).unwrap_or(u16::MAX);
        let lines = reflow(cells, cols);
        if lines_size(cells, &lines, 1.0).width <= width + 0.5 {
            best = cols;
        } else {
            break;
        }
    }
    best
}

/// The number of buttons per line that gives about `rows` lines.
pub fn cols_for_rows(cells: &[Cell], rows: u16) -> u16 {
    let buttons = cells.iter().filter(|c| !c.separator).count().max(1);
    let rows = usize::from(rows.max(1));
    u16::try_from(buttons.div_ceil(rows)).unwrap_or(u16::MAX)
}

/// A floating toolbar's corner, moved so at least `tm::FLOAT_KEEP` px of it
/// (all of it when it fits) stays inside `window`.
pub fn clamp_floating(at: Point, size: Size, window: Rectangle) -> Point {
    let keep_x = size
        .width
        .min(window.width)
        .max(tm::FLOAT_KEEP.min(size.width));
    let keep_y = size.height.min(window.height);
    let fits_x = size.width <= window.width;
    let fits_y = size.height <= window.height;
    let x = if fits_x {
        at.x.clamp(window.x, window.x + window.width - size.width)
    } else {
        at.x.clamp(
            window.x + keep_x - size.width,
            window.x + window.width - keep_x,
        )
    };
    let y = if fits_y {
        at.y.clamp(window.y, window.y + window.height - size.height)
    } else {
        at.y.clamp(window.y, window.y + window.height - keep_y)
    };
    Point::new(x, y)
}

/// A floating toolbar's corner moved onto a nearby edge of another
/// floating toolbar (within `tm::FLOAT_SNAP` px), so toolbars sit edge to
/// edge: side by side, or one under the other, lined up.
pub fn snap_floating(at: Point, size: Size, others: &[Rectangle]) -> Point {
    let near = |a: f32, b: f32| (a - b).abs() <= tm::FLOAT_SNAP;
    let mut x = at.x;
    let mut y = at.y;
    let mut snapped_x = false;
    let mut snapped_y = false;
    for other in others {
        let overlaps_y = at.y < other.y + other.height && at.y + size.height > other.y;
        let overlaps_x = at.x < other.x + other.width && at.x + size.width > other.x;
        let right = other.x + other.width;
        let bottom = other.y + other.height;
        if !snapped_x && overlaps_y {
            if near(at.x, right) {
                x = right;
                snapped_x = true;
            } else if near(at.x + size.width, other.x) {
                x = other.x - size.width;
                snapped_x = true;
            }
        }
        if !snapped_y && overlaps_x {
            if near(at.y, bottom) {
                y = bottom;
                snapped_y = true;
            } else if near(at.y + size.height, other.y) {
                y = other.y - size.height;
                snapped_y = true;
            }
        }
    }
    // Lined up with the one it sits against.
    for other in others {
        if snapped_x && !snapped_y && near(y, other.y) {
            y = other.y;
            snapped_y = true;
        }
        if snapped_y && !snapped_x && near(x, other.x) {
            x = other.x;
            snapped_x = true;
        }
    }
    Point::new(x, y)
}
