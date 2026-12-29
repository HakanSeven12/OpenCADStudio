//! The menu bar's pull-downs driven from the keyboard.
//!
//! The menu bar widget opens and follows its menus by the pointer alone.
//! This wrapper gives it a pointer of the keyboard's own: Alt+letter or a
//! key tip clicks the title, the arrows and the rows' letters move it from
//! row to row, Enter clicks a row and Esc moves it away. So the menus are
//! the bar's own, under their title, and act as under the mouse. The real
//! pointer takes over once it clicks or moves onto the menus.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Renderer as _, Shell};
use iced::keyboard::{self, key::Named, Key as KeyCode};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector};

use crate::ui::message::Message;
use crate::ui::redraw_through::pass;

/// The letter that picks a row, upper case, and the line under it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Letter {
    pub key: char,
    /// Where the line starts from the row's left edge, its width, and how
    /// far it is below the row's middle.
    pub x: f32,
    pub width: f32,
    pub below: f32,
}

/// One row of a menu, for the keyboard.
#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    Sep,
    /// A command, with the letter that picks it.
    Cmd(Option<Letter>),
    /// A submenu, with its letter and its rows.
    Sub(Option<Letter>, Vec<Key>),
}

impl Key {
    pub fn letter(&self) -> Option<Letter> {
        match self {
            Key::Cmd(letter) | Key::Sub(letter, _) => *letter,
            Key::Sep => None,
        }
    }
}

/// `bar`, the menu bar, with its menus driven by the keyboard: `menus`
/// holds each menu's rows as the bar shows them, and `open` asks for the
/// `n`th menu shown, once for each new number beside it.
pub fn keyboard<'a>(
    bar: Element<'a, Message>,
    menus: Vec<Vec<Key>>,
    open: Option<(usize, u64)>,
) -> Element<'a, Message> {
    Element::new(KeyboardMenus { bar, menus, open })
}

struct KeyboardMenus<'a> {
    bar: Element<'a, Message>,
    menus: Vec<Vec<Key>>,
    open: Option<(usize, u64)>,
}

#[derive(Debug, Default)]
struct State {
    /// The last request to open a menu that was answered.
    seen: u64,
    /// The keyboard drives the open menu.
    active: bool,
    /// The open menu (as shown on the bar).
    root: usize,
    /// The row picked in each open menu, the title's own first.
    path: Vec<usize>,
    /// Where the keyboard's pointer is.
    cursor: Point,
    /// The menu this deep whose first row is picked once it shows.
    pending: Option<usize>,
    /// Frames waited for it.
    tries: u8,
    /// What the bar does at its next event.
    task: Option<Task>,
    /// A submenu opened or closed since the menus were last laid out: no
    /// event may reach them before, the menu widget would look for the
    /// submenu where the old layout has none.
    stale: bool,
}

#[derive(Debug, Clone, Copy)]
enum Task {
    /// Click the title of this menu.
    Open(usize),
    /// Move from the open menu to this one.
    Switch(usize),
    /// Close the open menu.
    Close,
}

impl State {
    fn cursor(&self, real: mouse::Cursor) -> mouse::Cursor {
        if self.active {
            mouse::Cursor::Available(self.cursor)
        } else {
            real
        }
    }
}

/// The rows of the menu reached through `path` from menu `root`.
fn keys_at<'k>(menus: &'k [Vec<Key>], root: usize, path: &[usize]) -> Option<&'k [Key]> {
    let mut keys = menus.get(root)?.as_slice();
    for &index in path {
        match keys.get(index)? {
            Key::Sub(_, rows) => keys = rows,
            _ => return None,
        }
    }
    Some(keys)
}

/// The next row down (or up) from `from` that is not a separator, round
/// the end; the first (or last) one without `from`.
fn step(keys: &[Key], from: Option<usize>, down: bool) -> Option<usize> {
    let n = keys.len();
    (1..=n)
        .map(|k| match (from, down) {
            (Some(at), true) => (at + k) % n,
            (Some(at), false) => (at + n - k % n) % n,
            (None, true) => k - 1,
            (None, false) => n - k,
        })
        .find(|&index| !matches!(keys[index], Key::Sep))
}

/// The rows of the menu `depth` deep on screen (the overlay's layout: the
/// bar, its titles, then one node per open menu, its rows first).
fn rows(layout: Layout<'_>, depth: usize) -> Vec<Rectangle> {
    layout
        .children()
        .nth(2)
        .and_then(|menus| menus.children().nth(depth))
        .and_then(|menu| menu.children().next())
        .map(|rows| rows.children().map(|row| row.bounds()).collect())
        .unwrap_or_default()
}

/// `p` is on one of the open menus.
fn over_menus(layout: Layout<'_>, p: Point) -> bool {
    layout.children().nth(2).is_some_and(|menus| {
        menus.children().any(|menu| {
            menu.children()
                .nth(1)
                .is_some_and(|rows| rows.bounds().contains(p))
        })
    })
}

fn moved(position: Point) -> Event {
    Event::Mouse(mouse::Event::CursorMoved { position })
}

const PRESS: Event = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
const RELEASE: Event = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));

impl<'a> Widget<Message, Theme, Renderer> for KeyboardMenus<'a> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        // A request made before this bar was built is not for it.
        tree::State::new(State {
            seen: self.open.map_or(0, |(_, seq)| seq),
            ..State::default()
        })
    }

    // The bar's tree is the one child: made at the first diff.
    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.bar));
    }

    fn size(&self) -> Size<Length> {
        self.bar.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.bar
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let cursor = tree.state.downcast_ref::<State>().cursor(cursor);
        self.bar.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.bar
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let Tree {
            state, children, ..
        } = tree;
        let state = state.downcast_mut::<State>();
        let child = &mut children[0];
        if let Some((root, seq)) = self.open {
            if seq != state.seen {
                state.seen = seq;
                if root < self.menus.len() {
                    state.task = Some(if state.active {
                        Task::Switch(root)
                    } else {
                        Task::Open(root)
                    });
                }
            }
        }
        if let Some(task) = state.task.take() {
            // The titles, as the bar lays them out.
            let title = |n: usize| {
                layout
                    .children()
                    .next()
                    .and_then(|titles| titles.children().nth(n))
                    .map(|title| title.bounds().center())
            };
            let (events, at, root) = match task {
                Task::Open(n) => (vec![PRESS, RELEASE], title(n), Some(n)),
                Task::Switch(n) => {
                    let at = title(n);
                    (at.map(moved).into_iter().collect(), at, Some(n))
                }
                // Off every menu and the bar: the bar closes its menu.
                Task::Close => {
                    let away = Point::new(-1.0e5, -1.0e5);
                    (vec![moved(away)], Some(away), None)
                }
            };
            if let Some(at) = at {
                for made in &events {
                    state.stale |= pass(shell, |shell| {
                        self.bar.as_widget_mut().update(
                            child,
                            made,
                            layout,
                            mouse::Cursor::Available(at),
                            renderer,
                            shell,
                            viewport,
                        );
                    });
                }
                state.path.clear();
                state.tries = 0;
                match root {
                    Some(root) => {
                        state.active = true;
                        state.root = root;
                        state.cursor = at;
                        // The menu shows at the next frame, its first
                        // row picked.
                        state.pending = Some(0);
                    }
                    None => {
                        state.active = false;
                        state.pending = None;
                    }
                }
                shell.request_redraw();
            }
        }
        if state.active && matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_))) {
            state.active = false;
        }
        let cursor = state.cursor(cursor);
        self.bar
            .as_widget_mut()
            .update(child, event, layout, cursor, renderer, shell, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.bar.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let Tree {
            state, children, ..
        } = tree;
        let state = state.downcast_mut::<State>();
        let inner = self.bar.as_widget_mut().overlay(
            &mut children[0],
            layout,
            renderer,
            viewport,
            translation,
        );
        let Some(inner) = inner else {
            // The menu closed some other way: the keyboard lets go.
            if state.task.is_none() {
                state.active = false;
            }
            state.stale = false;
            return None;
        };
        Some(overlay::Element::new(Box::new(KeyOverlay {
            inner,
            state,
            menus: &self.menus,
        })))
    }
}

impl<'a> From<KeyboardMenus<'a>> for Element<'a, Message> {
    fn from(menus: KeyboardMenus<'a>) -> Self {
        Element::new(menus)
    }
}

/// The bar's open menus, with the keys moving the keyboard's pointer.
struct KeyOverlay<'b> {
    inner: overlay::Element<'b, Message, Theme, Renderer>,
    state: &'b mut State,
    menus: &'b [Vec<Key>],
}

impl KeyOverlay<'_> {
    /// `event` to the menus at the keyboard's pointer.
    fn send(
        &mut self,
        event: Event,
        layout: Layout<'_>,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
    ) {
        if self.state.stale {
            return;
        }
        let cursor = mouse::Cursor::Available(self.state.cursor);
        let inner = &mut self.inner;
        if pass(shell, |shell| {
            inner
                .as_overlay_mut()
                .update(&event, layout, cursor, renderer, shell);
        }) {
            self.state.stale = true;
            shell.request_redraw();
        }
    }

    /// Row `index` of the menu `depth` deep: the pointer goes onto it, so a
    /// submenu of its own opens and deeper ones close.
    fn pick(
        &mut self,
        depth: usize,
        index: usize,
        layout: Layout<'_>,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
    ) {
        let Some(row) = rows(layout, depth).get(index).copied() else {
            return;
        };
        self.state.path.truncate(depth);
        self.state.path.push(index);
        self.state.cursor = row.center();
        self.send(moved(row.center()), layout, renderer, shell);
    }

    /// Pick the first row of the menu waited for, once it shows.
    fn pick_pending(
        &mut self,
        layout: Layout<'_>,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
    ) {
        let Some(depth) = self.state.pending else {
            return;
        };
        let first = (self.state.path.len() >= depth)
            .then(|| keys_at(self.menus, self.state.root, &self.state.path[..depth]))
            .flatten()
            .and_then(|keys| step(keys, None, true));
        match first {
            Some(first) if !rows(layout, depth).is_empty() => {
                self.state.pending = None;
                self.pick(depth, first, layout, renderer, shell);
            }
            Some(_) if self.state.tries < 10 => {
                self.state.tries += 1;
                shell.request_redraw();
            }
            _ => self.state.pending = None,
        }
    }

    /// Into the submenu of the picked row, at its first row.
    fn enter(&mut self, layout: Layout<'_>, renderer: &Renderer, shell: &mut Shell<'_, Message>) {
        self.state.pending = Some(self.state.path.len());
        self.state.tries = 0;
        self.pick_pending(layout, renderer, shell);
    }

    /// The letters of the open menus' rows, underlined while the keyboard
    /// drives them.
    fn underline(&self, renderer: &mut Renderer, theme: &Theme, layout: Layout<'_>) {
        let path = &self.state.path;
        let color = crate::ui::style::chrome::text(theme);
        let line = crate::ui::icons::hairline();
        for depth in 0..=path.len() {
            let rows = rows(layout, depth);
            let keys = keys_at(self.menus, self.state.root, &path[..depth]);
            let Some(keys) = keys.filter(|keys| keys.len() == rows.len()) else {
                return;
            };
            for (row, letter) in rows
                .iter()
                .zip(keys)
                .filter_map(|(row, key)| Some((row, key.letter()?)))
            {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: row.x + letter.x,
                            y: (row.center_y() + letter.below).round(),
                            width: letter.width,
                            height: line,
                        },
                        ..renderer::Quad::default()
                    },
                    color,
                );
            }
        }
    }

    /// Click the picked row: its command runs and the menus close.
    fn click(&mut self, layout: Layout<'_>, renderer: &Renderer, shell: &mut Shell<'_, Message>) {
        self.send(PRESS, layout, renderer, shell);
        self.send(RELEASE, layout, renderer, shell);
        self.state.active = false;
    }

    /// The next menu on the bar (or the one before), at its first row.
    fn switch(&mut self, forward: bool, shell: &mut Shell<'_, Message>) {
        let n = self.menus.len().max(1);
        let root = if forward {
            (self.state.root + 1) % n
        } else {
            (self.state.root + n - 1) % n
        };
        self.state.task = Some(Task::Switch(root));
        shell.request_redraw();
    }

    fn close(&mut self, shell: &mut Shell<'_, Message>) {
        self.state.task = Some(Task::Close);
        shell.request_redraw();
    }

    fn key(
        &mut self,
        key: &KeyCode,
        layout: Layout<'_>,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
    ) {
        let depth = self.state.path.len().saturating_sub(1);
        let Some(keys) = keys_at(self.menus, self.state.root, &self.state.path[..depth]) else {
            return;
        };
        let current = self.state.path.get(depth).copied();
        let picked = current.and_then(|index| keys.get(index));
        match key.as_ref() {
            KeyCode::Named(named @ (Named::ArrowDown | Named::ArrowUp)) => {
                if let Some(next) = step(keys, current, named == Named::ArrowDown) {
                    self.pick(depth, next, layout, renderer, shell);
                }
            }
            KeyCode::Named(Named::ArrowRight) => match picked {
                Some(Key::Sub(..)) => self.enter(layout, renderer, shell),
                _ => self.switch(true, shell),
            },
            KeyCode::Named(Named::ArrowLeft) | KeyCode::Named(Named::Escape)
                if self.state.path.len() > 1 =>
            {
                // Back to the submenu's own row.
                let parent = self.state.path[depth - 1];
                self.pick(depth - 1, parent, layout, renderer, shell);
            }
            KeyCode::Named(Named::ArrowLeft) => self.switch(false, shell),
            KeyCode::Named(Named::Escape | Named::Alt) => self.close(shell),
            KeyCode::Named(Named::Enter | Named::Space) => match picked {
                Some(Key::Sub(..)) => self.enter(layout, renderer, shell),
                Some(Key::Cmd(_)) => self.click(layout, renderer, shell),
                _ => {
                    self.state.pending = Some(0);
                    self.pick_pending(layout, renderer, shell);
                }
            },
            KeyCode::Character(text) => {
                let Some(letter) = text.chars().next().and_then(|c| c.to_uppercase().next()) else {
                    return;
                };
                let matches: Vec<usize> = keys
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| row.letter().is_some_and(|own| own.key == letter))
                    .map(|(index, _)| index)
                    .collect();
                let Some(&first) = matches.first() else {
                    return;
                };
                // Rows that share a letter take turns; one alone is chosen.
                let next = matches
                    .iter()
                    .copied()
                    .find(|&index| current.is_some_and(|at| index > at))
                    .unwrap_or(first);
                self.pick(depth, next, layout, renderer, shell);
                if matches.len() == 1 {
                    match keys[next] {
                        Key::Sub(..) => self.enter(layout, renderer, shell),
                        Key::Cmd(_) => self.click(layout, renderer, shell),
                        Key::Sep => {}
                    }
                }
            }
            _ => {}
        }
    }
}

impl overlay::Overlay<Message, Theme, Renderer> for KeyOverlay<'_> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        self.state.stale = false;
        self.inner.as_overlay_mut().layout(renderer, bounds)
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let cursor = self.state.cursor(cursor);
        self.inner
            .as_overlay()
            .draw(renderer, theme, style, layout, cursor);
        if self.state.active && !self.state.stale {
            renderer.with_layer(layout.bounds(), |renderer| {
                self.underline(renderer, theme, layout);
            });
        }
    }

    fn operate(&mut self, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.inner
            .as_overlay_mut()
            .operate(layout, renderer, operation);
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
    ) {
        if self.state.active {
            self.pick_pending(layout, renderer, shell);
            match event {
                Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) => {
                    if !self.state.stale {
                        self.key(key, layout, renderer, shell);
                    }
                    shell.capture_event();
                    return;
                }
                // The keys belong to the menus while they drive them.
                Event::Keyboard(_) => {
                    shell.capture_event();
                    return;
                }
                Event::Mouse(mouse::Event::ButtonPressed(_)) => self.state.active = false,
                Event::Mouse(mouse::Event::CursorMoved { position })
                    if over_menus(layout, *position) =>
                {
                    self.state.active = false;
                }
                _ => {}
            }
        }
        // Until the menus are laid out again they take no event.
        if self.state.stale {
            return;
        }
        let cursor = self.state.cursor(cursor);
        self.inner
            .as_overlay_mut()
            .update(event, layout, cursor, renderer, shell);
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.inner
            .as_overlay()
            .mouse_interaction(layout, cursor, renderer)
    }

    fn overlay<'c>(
        &'c mut self,
        layout: Layout<'c>,
        renderer: &Renderer,
    ) -> Option<overlay::Element<'c, Message, Theme, Renderer>> {
        self.inner.as_overlay_mut().overlay(layout, renderer)
    }

    fn index(&self) -> f32 {
        self.inner.as_overlay().index()
    }
}

#[cfg(test)]
mod tests {
    use super::{keys_at, step, Key, Letter};

    /// Up and Down skip the separators and go round the ends; the rows of a
    /// submenu are found through its row.
    #[test]
    fn the_arrows_skip_separators_and_reach_submenus() {
        let letter = |key| {
            Some(Letter {
                key,
                x: 0.0,
                width: 0.0,
                below: 0.0,
            })
        };
        let menu = vec![
            Key::Cmd(letter('N')),
            Key::Sep,
            Key::Sub(letter('E'), vec![Key::Sep, Key::Cmd(letter('A'))]),
            Key::Sep,
        ];
        assert_eq!(step(&menu, None, true), Some(0));
        assert_eq!(step(&menu, None, false), Some(2));
        assert_eq!(step(&menu, Some(0), true), Some(2));
        assert_eq!(step(&menu, Some(2), true), Some(0));
        assert_eq!(step(&menu, Some(0), false), Some(2));
        let menus = vec![menu];
        let sub = keys_at(&menus, 0, &[2]).expect("the submenu");
        assert_eq!(step(sub, None, true), Some(1));
        assert!(keys_at(&menus, 0, &[0]).is_none());
        assert_eq!(step(&[Key::Sep], None, true), None);
    }
}
