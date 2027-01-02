//! The indent guides of a tree: a thin vertical line per level, under
//! each parent's caret and down past its children. The line the picked
//! row and its siblings share, its parent's, is drawn brighter.
//!
//! A row can't tell on its own how far its siblings run, so the rows of
//! one tree share a [`Guides`]: each row adds its depth as it is built,
//! and reads the others' when it is drawn.

use std::cell::RefCell;
use std::rc::Rc;

use iced::advanced::renderer;
use iced::{Background, Border, Point, Rectangle, Renderer, Shadow, Size, Theme};

use crate::ui::message::Message;
use crate::ui::style::{chrome, kit_metrics as km};

/// The rows of one tree, for their guide lines. Make one per tree.
#[derive(Clone, Default)]
pub struct Guides(Rc<RefCell<Lines>>);

impl std::fmt::Debug for Guides {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Guides")
    }
}

/// What a press on a row of a keyed tree sends, given what the row sends.
type Wrap = Rc<dyn Fn(Message) -> Message>;

#[derive(Default)]
struct Lines {
    depths: Vec<u16>,
    /// The picked row, if it was built.
    picked: Option<usize>,
    /// The rows whose line at the picked row's level is the picked row's
    /// branch, and that level (worked out once, when first drawn).
    bright: Option<Option<(usize, usize, u16)>>,
    /// In a keyed tree ([`Guides::keyed`]), how a press is sent ...
    wrap: Option<Wrap>,
    /// ... and what a press on each row sends, for Up and Down.
    presses: Vec<Option<Message>>,
    /// The rows in view, when only those are built ([`Guides::show_only`]).
    shown: Option<std::ops::Range<usize>>,
}

/// What a press sends on the picked row of a keyed tree and on the rows it
/// belongs with (see [`Guides::around`]).
pub struct Around {
    pub picked: Message,
    /// Its siblings above and below, and the rows it sits in, each the
    /// nearest first.
    pub above: Vec<Message>,
    pub below: Vec<Message>,
    pub parents: Vec<Message>,
}

impl Guides {
    /// The lines of a tree whose rows Up and Down step through: a press on
    /// a row sends `wrap` of what the row sends (so the window can tell
    /// the click was in this tree), and [`Guides::step`] gives what the
    /// row above or below the picked one sends.
    pub fn keyed(wrap: impl Fn(Message) -> Message + 'static) -> Guides {
        Guides(Rc::new(RefCell::new(Lines {
            wrap: Some(Rc::new(wrap)),
            ..Lines::default()
        })))
    }

    /// Add a row at `depth`, `picked` or not, that sends `press`; its place
    /// in the tree.
    pub(super) fn add(&self, depth: u16, picked: bool, press: Option<&Message>) -> usize {
        let mut lines = self.0.borrow_mut();
        lines.bright = None;
        lines.depths.push(depth);
        if lines.wrap.is_some() {
            lines.presses.push(press.cloned());
        }
        let index = lines.depths.len() - 1;
        if picked {
            lines.picked = Some(index);
        }
        index
    }

    /// What a press on a row sends: `press` itself, or in a keyed tree
    /// `press` wrapped.
    pub(super) fn wrap(&self, press: Message) -> Message {
        let wrap = self.0.borrow().wrap.clone();
        match wrap {
            Some(wrap) => wrap(press),
            None => press,
        }
    }

    /// Build only `rows` of the tree (and the picked row, so it can be
    /// found): the others are blank, as high as a row.
    pub fn show_only(&self, rows: std::ops::Range<usize>) {
        self.0.borrow_mut().shown = Some(rows);
    }

    /// Whether row `index` is built, not blank.
    pub(super) fn shows(&self, index: usize) -> bool {
        let lines = self.0.borrow();
        lines
            .shown
            .as_ref()
            .is_none_or(|rows| rows.contains(&index))
    }

    /// Count a row at `depth` that is not built (off screen in a list that
    /// builds only the rows in view), `picked` or not, so the lines run
    /// past it. In a keyed tree `press` gives what a press on it sends.
    pub fn skip(&self, depth: u16, picked: bool, press: impl FnOnce() -> Option<Message>) {
        let keyed = self.0.borrow().wrap.is_some();
        let press = if keyed { press() } else { None };
        self.add(depth, picked, press.as_ref());
    }

    /// Up or Down in a keyed tree: the row after the picked one (`forward`)
    /// or before it that a press `picks`, with its place and the number of
    /// rows; with none picked, the first. `None` past either end.
    pub fn step(
        &self,
        forward: bool,
        picks: impl Fn(&Message) -> bool,
    ) -> Option<(Message, usize, usize)> {
        let lines = self.0.borrow();
        let count = lines.presses.len();
        let pressable = |i: &usize| lines.presses[*i].as_ref().is_some_and(&picks);
        let to = match lines.picked {
            None => (0..count).find(pressable),
            Some(at) if forward => (at + 1..count).find(pressable),
            Some(at) => (0..at.min(count)).rev().find(pressable),
        }?;
        let press = lines.presses[to].clone()?;
        Some((press, to, count))
    }

    /// The picked row of a keyed tree, its siblings and the rows it sits in,
    /// those that can be pressed.
    pub fn around(&self) -> Option<Around> {
        let lines = self.0.borrow();
        let at = lines.picked?;
        let depth = *lines.depths.get(at)?;
        let press = |i: usize| lines.presses.get(i).cloned().flatten();
        let siblings = |rows: &mut dyn Iterator<Item = usize>| -> Vec<Message> {
            rows.take_while(|i| lines.depths[*i] >= depth)
                .filter(|i| lines.depths[*i] == depth)
                .filter_map(press)
                .collect()
        };
        let mut parents = Vec::new();
        let mut level = depth;
        for i in (0..at).rev() {
            if lines.depths[i] < level {
                level = lines.depths[i];
                parents.extend(press(i));
            }
        }
        Some(Around {
            picked: press(at)?,
            above: siblings(&mut (0..at).rev()),
            below: siblings(&mut (at + 1..lines.depths.len())),
            parents,
        })
    }

    /// The level of row `index`'s line drawn bright, if any: the picked
    /// row's parent's, on the rows from its first child to its last.
    fn bright(&self, index: usize) -> Option<u16> {
        let mut lines = self.0.borrow_mut();
        if lines.bright.is_none() {
            let run = lines.picked.and_then(|picked| {
                let depth = *lines.depths.get(picked)?;
                if depth == 0 {
                    return None;
                }
                let inside = |i: &usize| lines.depths[*i] >= depth;
                let first = (0..picked)
                    .rev()
                    .take_while(inside)
                    .last()
                    .unwrap_or(picked);
                let last = (picked + 1..lines.depths.len())
                    .take_while(inside)
                    .last()
                    .unwrap_or(picked);
                Some((first, last, depth - 1))
            });
            lines.bright = Some(run);
        }
        match lines.bright {
            Some(Some((first, last, level))) if (first..=last).contains(&index) => Some(level),
            _ => None,
        }
    }
    /// Draw the lines of row `index`, `depth` deep, over its whole height
    /// in `bounds`, so the rows' lines meet: one per level the row sits in.
    pub(super) fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        bounds: Rectangle,
        index: usize,
        depth: u16,
    ) {
        use iced::advanced::Renderer as _;
        let bright = self.bright(index);
        for level in 0..depth {
            let caret = f32::from(level) * km::TREE_INDENT + km::TREE_CARET_W / 2.0;
            let x = (bounds.x + km::CELL_PAD_X + caret).floor();
            let color = if bright == Some(level) {
                chrome::guide_lit(theme)
            } else {
                chrome::border(theme)
            };
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(
                        Point::new(x, bounds.y),
                        Size::new(km::line(), bounds.height),
                    ),
                    border: Border::default(),
                    shadow: Shadow::default(),
                    snap: true,
                },
                Background::Color(color),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(_: usize) -> Message {
        Message::Noop
    }

    /// Up and Down pass over the rows that can't be pressed and stop at
    /// either end; with none picked, they pick the first row.
    #[test]
    fn step_passes_rows_without_a_press() {
        let guides = Guides::keyed(|m| m);
        guides.add(0, false, Some(&press(0)));
        guides.add(1, true, None.as_ref());
        guides.skip(1, false, || None);
        guides.skip(2, false, || Some(press(3)));
        let name = |step: Option<(Message, usize, usize)>| step.map(|(_, at, count)| (at, count));
        let any = |_: &Message| true;
        assert_eq!(name(guides.step(true, any)), Some((3, 4)));
        assert_eq!(name(guides.step(false, any)), Some((0, 4)));
        assert_eq!(name(guides.step(true, |_| false)), None, "one that picks nothing");
        let fresh = Guides::keyed(|m| m);
        fresh.add(0, false, None.as_ref());
        fresh.add(0, false, Some(&press(1)));
        assert_eq!(name(fresh.step(true, any)), Some((1, 2)));
        let last = Guides::keyed(|m| m);
        last.add(0, true, Some(&press(0)));
        assert!(last.step(true, any).is_none() && last.step(false, any).is_none());
    }
}
