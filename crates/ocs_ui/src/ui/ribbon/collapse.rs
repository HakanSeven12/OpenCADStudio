//! Adaptive ribbon panels.
//!
//! Lays the active module's panels on one row. When they don't all fit, the row
//! degrades **from the right**, one panel at a time: first a panel shrinks to
//! compact icon columns without names, then it collapses to a title button. If even the
//! all-collapsed row overflows, every button drops to its small icon together,
//! then the buttons are squeezed. The row's height tracks the tallest shown
//! panel, so it shrinks as the panels do.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, Widget};
use iced::advanced::{mouse, overlay, renderer, Renderer as _, Shell};
use iced::{
    keyboard, Background, Border, Color, Element, Event, Length, Point, Rectangle, Renderer,
    Shadow, Size, Theme, Vector,
};

use crate::ui::cui::ribbon::Collapse;
use crate::ui::message::Message;
use crate::ui::style::chrome;

/// One panel in its four density renderings. `tight` is the collapsed button
/// at its narrowest — the last step before the buttons are squeezed
/// together. A collapsed panel's peek is drawn by the ribbon, not here.
/// Elements are built lazily and indexed by `Level`.
pub struct Panel<'a> {
    pub id: String,
    elements: [Option<Element<'a, Message>>; SLOTS],
    build: Box<dyn Fn(Level) -> Element<'a, Message> + 'a>,
    /// Dragged far enough off the ribbon, the panel floats.
    floatable: bool,
    /// How it gives way when the row is too narrow.
    collapse: Collapse,
}

impl<'a> Panel<'a> {
    /// The panel at full size.
    pub fn full(&self) -> Element<'a, Message> {
        (self.build)(Level::Full)
    }

    pub fn deferred(
        id: impl Into<String>,
        build: impl Fn(Level) -> Element<'a, Message> + 'a,
    ) -> Self {
        Self {
            id: id.into(),
            elements: std::array::from_fn(|_| None),
            build: Box::new(build),
            floatable: false,
            collapse: Collapse::Auto,
        }
    }

    /// How the panel gives way when the row is too narrow.
    pub fn collapse(mut self, collapse: Collapse) -> Self {
        self.collapse = collapse;
        self
    }

    /// Let the panel float when it is dragged off the ribbon.
    pub fn floatable(mut self, floatable: bool) -> Self {
        self.floatable = floatable;
        self
    }
}

// Number of tree slots per panel: [full, compact, button, tight].
const SLOTS: usize = 4;

/// A panel's degradation level; also the offset of its shown element within the
/// panel's tree slots. Degrade order (from the right): `Full` → `Compact` →
/// `Collapsed` (big-icon button) → `Tight` (small-icon button).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Full = 0,
    Compact = 1,
    Collapsed = 2,
    Tight = 3,
}

/// Tree-slot index of panel `i`'s rendering at `level`
/// (`SLOTS` slots per panel: `[full, compact, button, tight]`).
fn slot(i: usize, level: Level) -> usize {
    i * SLOTS + level as usize
}

/// When even the all-tight row still overflows, the collapsed buttons are pulled
/// together by up to this many px per gap — reclaiming their edge padding —
/// before anything is clipped. Mirrors the tab bar squeezing its gaps shut
/// before wrapping.
const MAX_PANEL_SQUEEZE: f32 = 8.0;

/// How the ribbon tool panels are sized. `Auto` adapts to the window width (the
/// step-by-step degradation); the others pin every panel to one density, as the
/// minimized ribbon's popup and the tests do.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum CollapseMode {
    /// Size panels to the window: degrade from the right as space runs out.
    #[default]
    Auto,
    /// Always full-size panels (large buttons), even if they overflow.
    Full,
    /// Always compact panels (small icon columns).
    Compact,
    /// Always collapsed to title buttons.
    Collapsed,
}

impl CollapseMode {
    /// The degradation level every panel is pinned to, or `None` for `Auto`.
    fn forced_level(self) -> Option<Level> {
        match self {
            CollapseMode::Auto => None,
            CollapseMode::Full => Some(Level::Full),
            CollapseMode::Compact => Some(Level::Compact),
            CollapseMode::Collapsed => Some(Level::Collapsed),
        }
    }
}

/// Natural widths of one panel at each degradation level. Only the widths drive
/// the degradation decision; the decision itself is pure and tested.
#[derive(Clone, Copy, Debug, Default)]
pub struct Widths {
    /// Width of the full-size panel (`Level::Full`).
    pub full: f32,
    /// Width of the compact icon-column panel (`Level::Compact`).
    pub compact: f32,
    /// Width of the collapsed title button (`Level::Collapsed`).
    pub button: f32,
    /// Width of the tightest small-icon button (`Level::Tight`).
    pub tight: f32,
}

/// Choose the degradation level per panel. `Auto` degrades from the right, one
/// panel at a time and one step at a time: the rightmost panel goes Full ->
/// Compact -> Collapsed before the next panel shrinks, stopping as soon as the
/// row fits, so no more width is given up than one step and the row's other
/// panels keep their large buttons. If even the all-collapsed row overflows,
/// every collapsed panel drops to Tight at once. Forced modes pin everything.
///
/// `collapse` says how each panel gives way (by panel; missing ones are
/// `Auto`): a `Never` panel stays full size, and `Last` panels give way only
/// after every `Auto` one has.
pub fn decide_levels_with(
    mode: CollapseMode,
    widths: &[Widths],
    collapse: &[Collapse],
    max_w: f32,
) -> Vec<Level> {
    if let Some(level) = mode.forced_level() {
        return vec![level; widths.len()];
    }
    let width_of = |lv: Level, i: usize| match lv {
        Level::Full => widths[i].full,
        Level::Compact => widths[i].compact,
        Level::Collapsed => widths[i].button,
        Level::Tight => widths[i].tight,
    };
    let total =
        |levels: &[Level]| -> f32 { (0..levels.len()).map(|i| width_of(levels[i], i)).sum() };
    let how = |i: usize| collapse.get(i).copied().unwrap_or_default();
    let mut levels = vec![Level::Full; widths.len()];
    // From the right: the automatic panels, then the ones that go last.
    let order: Vec<usize> = (0..widths.len())
        .rev()
        .filter(|&i| how(i) == Collapse::Auto)
        .chain(
            (0..widths.len())
                .rev()
                .filter(|&i| how(i) == Collapse::Last),
        )
        .collect();
    'panels: for i in order {
        for degraded in [Level::Compact, Level::Collapsed] {
            if total(&levels) <= max_w {
                break 'panels;
            }
            levels[i] = degraded;
        }
    }
    if total(&levels) > max_w {
        levels
            .iter_mut()
            .enumerate()
            .filter(|(i, l)| **l == Level::Collapsed && how(*i) != Collapse::Never)
            .for_each(|(_, l)| *l = Level::Tight);
    }
    // The last step of the cascade may free more than it needed: give the
    // room back, leftmost panel first, one level up where it still fits.
    for i in 0..levels.len() {
        for better in [Level::Full, Level::Compact, Level::Collapsed] {
            if better as usize >= levels[i] as usize {
                break;
            }
            let was = std::mem::replace(&mut levels[i], better);
            if total(&levels) <= max_w {
                break;
            }
            levels[i] = was;
        }
    }
    levels
}

pub struct CollapsePanels<'a> {
    panels: Vec<Panel<'a>>,
    /// Fallback row height, used only when there are no panels to measure.
    row_h: f32,
    /// Chosen degradation level per panel; set during layout.
    levels: RefCell<Vec<Level>>,
    /// If set, the measured row height is written here each layout (read when
    /// anchoring dropdowns below the ribbon).
    height_out: Option<Arc<AtomicU32>>,
    /// If set, `true` is written here whenever the row is in the tight state
    /// (some panel at its narrowest button), so the tab row can react.
    tight_out: Option<Arc<AtomicBool>>,
    /// `Auto` runs the width-based degradation; the others pin every panel
    /// to one level regardless of the window width.
    mode: CollapseMode,
    /// Fingerprint of content that can affect natural panel dimensions.
    measure_key: u64,
    /// Height of the title strip at the bottom of a full or compact panel,
    /// where a press starts a drag; 0 turns dragging off.
    drag_strip: f32,
    /// The message a drop sends: the panel ids in their new order.
    on_reorder: Option<Box<dyn Fn(Vec<String>) -> Message + 'a>>,
    /// The message a drop off the ribbon sends: the panel id and where its
    /// top-left corner landed.
    on_float: Option<Box<dyn Fn(String, Point) -> Message + 'a>>,
    /// Center the panels in the row while they have room to spare.
    centered: bool,
}

/// A press on a row that overflows, which may become a drag of the row.
#[derive(Clone, Copy, Debug)]
struct Pan {
    from: f32,
    scroll: f32,
    moving: bool,
}

/// What a press, move or release on the row does to its scroll.
#[derive(Clone, Copy)]
enum PanPhase {
    Press(Point),
    Move(Point),
    Release,
}

/// How far the pointer moves from the press before the press becomes a drag.
const DRAG_THRESHOLD: f32 = 5.0;
/// Inset of the placeholder's dashed outline.
const PLACEHOLDER_INSET: f32 = 3.0;
/// Width of the arrows at the ends of a row that overflows.
const SCROLL_ARROW_W: f32 = 20.0;
/// Opacity of the panel copy that follows the pointer.
const GHOST_ALPHA: f32 = 0.9;
/// How far above or below the tool area the pointer goes before a dragged
/// panel leaves the ribbon.
const FLOAT_MARGIN: f32 = crate::ui::style::ribbon_metrics::FLOAT_DRAG_MARGIN;

/// Tree state: the measurements and the drag in progress.
#[derive(Default)]
struct State {
    /// How far a row too wide for the ribbon is scrolled, and how far it
    /// can be.
    scroll: f32,
    overflow: f32,
    /// A press on a row that overflows: where it landed and the scroll then;
    /// once it moves far enough along the row, the row follows it.
    pan: Option<Pan>,
    measure: MeasureCache,
    drag: Option<Drag>,
}

/// A panel pressed on its title strip, and dragged once the pointer moved.
#[derive(Clone, Debug)]
struct Drag {
    /// Index of the panel.
    panel: usize,
    /// Where the press landed.
    press: Point,
    /// The press point within the panel.
    grab: Vector,
    /// The pointer moved far enough: the panel is being dragged.
    moving: bool,
    /// Escape ended the drag; the release still belongs to it.
    cancelled: bool,
    /// Panel indices in the order the row shows while dragging.
    order: Vec<usize>,
    /// The pointer's last position.
    cursor: Point,
    /// The panel may float.
    floatable: bool,
    /// The pointer is off the ribbon: the panel left its row.
    outside: bool,
}

impl Drag {
    fn reordered(&self) -> bool {
        self.order
            .iter()
            .enumerate()
            .any(|(slot, &panel)| slot != panel)
    }
}

/// Move `panel` in `order` once the pointer at `x` passes the middle of a
/// neighbour; `bounds` are the panels' rectangles as laid out for `order`,
/// by panel index. Returns whether the order changed.
fn drag_to(order: &mut [usize], panel: usize, x: f32, bounds: &[Rectangle]) -> bool {
    let Some(mut slot) = order.iter().position(|&p| p == panel) else {
        return false;
    };
    let start = slot;
    while slot > 0 && x < bounds[order[slot - 1]].center_x() {
        order.swap(slot - 1, slot);
        slot -= 1;
    }
    if slot == start {
        while slot + 1 < order.len() && x > bounds[order[slot + 1]].center_x() {
            order.swap(slot, slot + 1);
            slot += 1;
        }
    }
    slot != start
}

/// How far each gap closes so a row wider than `max_w` shows more of itself.
fn squeeze_of(widths: &[Widths], levels: &[Level], max_w: f32) -> f32 {
    let width_of = |lv: Level, i: usize| match lv {
        Level::Full => widths[i].full,
        Level::Compact => widths[i].compact,
        Level::Collapsed => widths[i].button,
        Level::Tight => widths[i].tight,
    };
    let n = levels.len();
    let total: f32 = (0..n).map(|i| width_of(levels[i], i)).sum();
    if n > 1 && total > max_w {
        ((total - max_w) / (n - 1) as f32).min(MAX_PANEL_SQUEEZE)
    } else {
        0.0
    }
}

/// How far a row `used` wide moves right to sit in the middle of `max_w`:
/// nothing unless `centered` and the row leaves room to spare.
fn centered_shift(centered: bool, used: f32, max_w: f32) -> f32 {
    if centered && max_w.is_finite() && used < max_w {
        ((max_w - used) / 2.0).floor()
    } else {
        0.0
    }
}

/// Whether `at` is more than `FLOAT_MARGIN` above or below the row `row`:
/// a panel dragged there leaves the ribbon.
fn off_row(row: Rectangle, at: Point) -> bool {
    at.y < row.y - FLOAT_MARGIN || at.y > row.y + row.height + FLOAT_MARGIN
}

#[derive(Default)]
struct MeasureCache {
    key: Option<u64>,
    widths: Vec<Widths>,
    heights: Vec<[f32; 4]>,
}

impl MeasureCache {
    fn matches(&self, key: u64, panel_count: usize) -> bool {
        self.key == Some(key)
            && self.widths.len() == panel_count
            && self.heights.len() == panel_count
    }
}

impl<'a> CollapsePanels<'a> {
    pub fn new(panels: Vec<Panel<'a>>, row_h: f32) -> Self {
        let n = panels.len();
        Self {
            panels,
            row_h,
            levels: RefCell::new(vec![Level::Full; n]),
            height_out: None,
            tight_out: None,
            mode: CollapseMode::Auto,
            measure_key: 0,
            drag_strip: 0.0,
            on_reorder: None,
            on_float: None,
            centered: false,
        }
    }

    /// Center the panels in the row instead of starting them at its left
    /// edge. Only spare room moves them: a row that needs its whole width
    /// lays out as before.
    pub fn centered(mut self, centered: bool) -> Self {
        self.centered = centered;
        self
    }

    /// Let a floatable panel dragged more than `FLOAT_MARGIN` above or below
    /// the row leave it; a drop there sends `on_float` with the panel id
    /// and the window point its top-left corner landed on.
    pub fn on_float(mut self, on_float: impl Fn(String, Point) -> Message + 'a) -> Self {
        self.on_float = Some(Box::new(on_float));
        self
    }

    /// Let a press on the bottom `strip` px of a full or compact panel drag
    /// it to another place; a drop sends `on_reorder` with the panel ids in
    /// their new order. The title strip continues after the last panel to
    /// the right edge and, while the panels are centered, from the left
    /// edge to the first panel.
    pub fn draggable(
        mut self,
        strip: f32,
        on_reorder: impl Fn(Vec<String>) -> Message + 'a,
    ) -> Self {
        self.drag_strip = strip;
        self.on_reorder = Some(Box::new(on_reorder));
        self
    }

    /// Reuse natural measurements while the panel content and font metrics stay
    /// unchanged. The available window width is intentionally not part of the
    /// key: these measurements use unbounded natural limits.
    pub fn measure_key(mut self, key: u64) -> Self {
        self.measure_key = key;
        self
    }

    /// Report the measured row height into `out` on every layout.
    pub fn report_height(mut self, out: Arc<AtomicU32>) -> Self {
        self.height_out = Some(out);
        self
    }

    /// Report whether the row is in the tight state into `out` on every layout.
    pub fn report_tight(mut self, out: Arc<AtomicBool>) -> Self {
        self.tight_out = Some(out);
        self
    }

    /// Pin the panels to a density (or `Auto` to size by window width).
    pub fn mode(mut self, mode: CollapseMode) -> Self {
        self.mode = mode;
        self
    }

    /// The shown element of panel `i` at `level` — an index into its `elements`
    /// array, which the tree slots mirror (`slot(i, level)`).
    /// `None` before the layout that builds the shown density.
    fn shown(&self, i: usize, level: Level) -> Option<&Element<'a, Message>> {
        self.panels[i].elements[level as usize].as_ref()
    }

    fn shown_mut(&mut self, i: usize, level: Level) -> Option<&mut Element<'a, Message>> {
        self.panels[i].elements[level as usize].as_mut()
    }

    /// The element of panel `i` at `level`, built now if it was not yet.
    fn ensure_element(
        &mut self,
        tree: &mut widget::Tree,
        i: usize,
        level: Level,
    ) -> &mut Element<'a, Message> {
        let Panel {
            build, elements, ..
        } = &mut self.panels[i];
        elements[level as usize].get_or_insert_with(|| {
            let mut element = build(level);
            tree.children[slot(i, level)].diff(element.as_widget_mut());
            element
        })
    }

    /// The natural width and height of every panel at all four densities:
    /// from the cache while nothing changed, else measured.
    fn natural_sizes(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        natural: &layout::Limits,
    ) -> (Vec<Widths>, Vec<[f32; 4]>) {
        let n = self.panels.len();
        let cache = &tree.state.downcast_ref::<State>().measure;
        if cache.matches(self.measure_key, n) {
            return (cache.widths.clone(), cache.heights.clone());
        }
        let mut widths = Vec::with_capacity(n);
        let mut heights = Vec::with_capacity(n);
        for i in 0..n {
            let [f, c, b, t] = [Level::Full, Level::Compact, Level::Collapsed, Level::Tight]
                .map(|level| {
                    self.ensure_element(tree, i, level)
                        .as_widget_mut()
                        .layout(&mut tree.children[slot(i, level)], renderer, natural)
                        .size()
                });
            widths.push(Widths {
                full: f.width,
                compact: c.width,
                button: b.width,
                tight: t.width,
            });
            heights.push([f.height, c.height, b.height, t.height]);
        }
        let cache = &mut tree.state.downcast_mut::<State>().measure;
        cache.key = Some(self.measure_key);
        cache.widths.clone_from(&widths);
        cache.heights.clone_from(&heights);
        (widths, heights)
    }

    fn levels_snapshot(&self, n: usize) -> Vec<Level> {
        let mut v = self.levels.borrow().clone();
        v.resize(n, Level::Full);
        v
    }

    /// Drag a panel by its title strip: to another place in the row or off
    /// it. True while the panels take no input of their own.
    fn drag_panel(
        &self,
        state: &mut State,
        event: &Event,
        layout: Layout<'_>,
        levels: &[Level],
        cursor: &mut mouse::Cursor,
        shell: &mut Shell<'_, Message>,
    ) -> bool {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if self.drag_strip > 0.0 && !shell.is_event_captured() =>
            {
                // A press on a full or compact panel's title strip may become
                // a drag; until the pointer moves it stays an ordinary click.
                state.drag = cursor.position().and_then(|at| {
                    layout.children().enumerate().find_map(|(i, child)| {
                        let b = child.bounds();
                        let strip = b.y + b.height - self.drag_strip;
                        (matches!(levels.get(i), Some(Level::Full | Level::Compact))
                            && b.contains(at)
                            && at.y >= strip)
                            .then(|| Drag {
                                panel: i,
                                press: at,
                                grab: at - b.position(),
                                moving: false,
                                cancelled: false,
                                order: (0..self.panels.len()).collect(),
                                cursor: at,
                                floatable: self.on_float.is_some() && self.panels[i].floatable,
                                outside: false,
                            })
                    })
                });
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some(drag) = state.drag.as_mut() {
                    if !drag.moving && position.distance(drag.press) >= DRAG_THRESHOLD {
                        drag.moving = true;
                        shell.invalidate_layout();
                    }
                    if drag.moving {
                        drag.cursor = *position;
                        if !drag.cancelled {
                            let outside = drag.floatable && off_row(layout.bounds(), *position);
                            if outside != drag.outside {
                                drag.outside = outside;
                                shell.invalidate_layout();
                            }
                            let bounds: Vec<Rectangle> =
                                layout.children().map(|child| child.bounds()).collect();
                            if !outside && drag_to(&mut drag.order, drag.panel, position.x, &bounds)
                            {
                                shell.invalidate_layout();
                            }
                        }
                        shell.request_redraw();
                        shell.capture_event();
                        return true;
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some(drag) = state.drag.take() {
                    if drag.moving {
                        // The pressed button lets go without a click.
                        *cursor = mouse::Cursor::Unavailable;
                        if !drag.cancelled && drag.outside {
                            if let Some(on_float) = &self.on_float {
                                shell.publish(on_float(
                                    self.panels[drag.panel].id.clone(),
                                    drag.cursor - drag.grab,
                                ));
                            }
                        } else if !drag.cancelled && drag.reordered() {
                            if let Some(on_reorder) = &self.on_reorder {
                                shell.publish(on_reorder(
                                    drag.order
                                        .iter()
                                        .map(|&i| self.panels[i].id.clone())
                                        .collect(),
                                ));
                            }
                        }
                        shell.invalidate_layout();
                        shell.capture_event();
                    }
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            }) => {
                // Escape puts the panel back; the release still ends the drag.
                if let Some(drag) = state.drag.as_mut().filter(|drag| drag.moving) {
                    drag.cancelled = true;
                    drag.outside = false;
                    drag.order = (0..self.panels.len()).collect();
                    shell.invalidate_layout();
                    shell.request_redraw();
                }
            }
            Event::Mouse(_) if state.drag.as_ref().is_some_and(|drag| drag.moving) => {
                // The panels take no pointer input while one is dragged.
                return true;
            }
            _ => {}
        }
        false
    }
}

/// What `event` does to a pan along a row at `bounds`.
fn pan_phase(event: &Event, cursor: mouse::Cursor, bounds: Rectangle) -> Option<PanPhase> {
    match event {
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
            cursor.position_over(bounds).map(PanPhase::Press)
        }
        Event::Mouse(mouse::Event::CursorMoved { position }) => Some(PanPhase::Move(*position)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
            Some(PanPhase::Release)
        }
        #[cfg(target_arch = "wasm32")]
        Event::Touch(iced::touch::Event::FingerPressed { position, .. }) => bounds
            .contains(*position)
            .then_some(PanPhase::Press(*position)),
        #[cfg(target_arch = "wasm32")]
        Event::Touch(iced::touch::Event::FingerMoved { position, .. }) => {
            Some(PanPhase::Move(*position))
        }
        #[cfg(target_arch = "wasm32")]
        Event::Touch(
            iced::touch::Event::FingerLifted { .. } | iced::touch::Event::FingerLost { .. },
        ) => Some(PanPhase::Release),
        _ => None,
    }
}

impl State {
    /// Pan a row that overflows: the pointer leaves its panels while it moves.
    fn pan_row(
        &mut self,
        phase: Option<PanPhase>,
        cursor: &mut mouse::Cursor,
        shell: &mut Shell<'_, Message>,
    ) {
        match phase {
            Some(PanPhase::Press(at)) if self.overflow > 0.0 => {
                self.pan = Some(Pan {
                    from: at.x,
                    scroll: self.scroll,
                    moving: false,
                });
            }
            // A press on a panel's title strip drags the panel instead.
            Some(PanPhase::Move(at)) if self.drag.is_none() => {
                if let Some(pan) = self.pan {
                    let dx = at.x - pan.from;
                    let moving = pan.moving || dx.abs() > DRAG_THRESHOLD;
                    self.pan = Some(Pan { moving, ..pan });
                    if moving {
                        self.scroll = (pan.scroll - dx).clamp(0.0, self.overflow);
                        *cursor = mouse::Cursor::Unavailable;
                        shell.invalidate_layout();
                        shell.request_redraw();
                        shell.capture_event();
                    }
                }
            }
            // The buttons see the release away from them: no click.
            Some(PanPhase::Release) if self.pan.take().is_some_and(|pan| pan.moving) => {
                *cursor = mouse::Cursor::Unavailable;
                shell.capture_event();
            }
            _ => {}
        }
    }
}

impl<'a> Widget<Message, Theme, Renderer> for CollapsePanels<'a> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<State>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(State::default())
    }

    fn diff(&mut self, tree: &mut widget::Tree) {
        let child_count = self.panels.len() * SLOTS;
        tree.children.truncate(child_count);
        tree.children.resize_with(child_count, widget::Tree::empty);
        for (panel_index, panel) in self.panels.iter_mut().enumerate() {
            for level in [Level::Full, Level::Compact, Level::Collapsed, Level::Tight] {
                if let Some(element) = panel.elements[level as usize].as_mut() {
                    tree.children[slot(panel_index, level)].diff(element.as_widget_mut());
                }
            }
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let max_w = limits.max().width;
        let natural = layout::Limits::new(Size::ZERO, Size::new(f32::INFINITY, f32::INFINITY));
        let n = self.panels.len();

        // Auto needs each panel's natural width at all four densities to pick the
        // degradation; heights drive the row height. A forced mode pins every
        // panel to one level, so it measures nothing at all.
        let auto = self.mode == CollapseMode::Auto;
        let (widths, heights) = if auto {
            self.natural_sizes(tree, renderer, &natural)
        } else {
            (Vec::new(), Vec::new())
        };
        let levels = if let Some(level) = self.mode.forced_level() {
            vec![level; n]
        } else {
            let collapse: Vec<Collapse> = self.panels.iter().map(|p| p.collapse).collect();
            decide_levels_with(self.mode, &widths, &collapse, max_w)
        };

        // Measurements let Auto choose a density without building all variants
        // again. On a cache hit only the selected element is built.
        for (i, &level) in levels.iter().enumerate() {
            self.ensure_element(tree, i, level);
        }

        // The row is tight once any panel is at its narrowest button, the
        // most cramped state; the tab row hides the minimize button then.
        if let Some(out) = &self.tight_out {
            out.store(levels.contains(&Level::Tight), Ordering::Relaxed);
        }
        *self.levels.borrow_mut() = levels.clone();

        // Same idea as the tab bar squeezing its gaps before wrapping: once every
        // panel is at its tightest and the row STILL overflows, pull the buttons
        // together (up to MAX_PANEL_SQUEEZE per gap, reclaiming their edge
        // padding) so more of them stay on-screen before anything is clipped. In
        // Auto this only fires when everything is already tight, so it never
        // overlaps a full/compact panel; a forced density is left to overflow.
        let squeeze = if auto {
            squeeze_of(&widths, &levels, max_w)
        } else {
            0.0
        };

        // A drag shows the panels in its order; it ends if the panels change.
        let state = tree.state.downcast_mut::<State>();
        if state
            .drag
            .as_ref()
            .is_some_and(|drag| drag.order.len() != n)
        {
            state.drag = None;
        }
        let order: Vec<usize> = match &state.drag {
            Some(drag) if drag.moving => drag.order.clone(),
            _ => (0..n).collect(),
        };
        // A panel dragged off the ribbon leaves its row: the others close up.
        let left = state
            .drag
            .as_ref()
            .filter(|drag| drag.moving && drag.outside)
            .map(|drag| drag.panel);

        // Place the chosen element for each panel left-to-right, in `order`.
        let mut placed: Vec<(layout::Node, f32, f32)> = (0..n)
            .map(|i| {
                let level = levels[i];
                let tree_idx = slot(i, level);
                let node = self.ensure_element(tree, i, level).as_widget_mut().layout(
                    &mut tree.children[tree_idx],
                    renderer,
                    &natural,
                );
                let h = node.size().height;
                (node, 0.0, h)
            })
            .collect();
        let mut x = 0.0f32;
        for (k, &i) in order.iter().filter(|&&i| Some(i) != left).enumerate() {
            if k > 0 {
                x -= squeeze;
            }
            placed[i].1 = x;
            x += placed[i].0.size().width;
        }
        // Centered, the spare room is split over both ends of the row. A
        // panel dragged off the row still counts, so the others close up
        // toward the left instead of jumping to a new middle.
        let dragged_out = left.map_or(0.0, |i| placed[i].0.size().width);
        let shift = centered_shift(self.centered, x + dragged_out, max_w);
        if shift > 0.0 {
            for (_, node_x, _) in &mut placed {
                *node_x += shift;
            }
            x += shift;
        }

        // A row too wide even at its narrowest (a phone) scrolls: arrows at
        // its ends move it.
        let room = limits.max().width;
        let state = tree.state.downcast_mut::<State>();
        state.overflow = if room.is_finite() {
            (x - room).max(0.0)
        } else {
            0.0
        };
        state.scroll = state.scroll.clamp(0.0, state.overflow);
        for (_, node_x, _) in &mut placed {
            *node_x -= state.scroll;
        }

        // The row is as tall as the tallest shown panel, so the ribbon height
        // shrinks as its panels degrade to shorter collapsed / tight buttons.
        // Auto centers against the heights it measured; a forced mode derives the
        // height from the placed panels (nothing was measured).
        let row_h = if auto {
            if n == 0 {
                self.row_h
            } else {
                (0..n)
                    .map(|i| heights[i][levels[i] as usize])
                    .fold(0.0f32, f32::max)
            }
        } else {
            placed.iter().map(|(_, _, h)| *h).fold(self.row_h, f32::max)
        };
        let children: Vec<layout::Node> = placed
            .into_iter()
            .map(|(node, node_x, h)| {
                let y = ((row_h - h) / 2.0).max(0.0);
                node.move_to(Point::new(node_x, y))
            })
            .collect();

        if let Some(out) = &self.height_out {
            out.store(row_h.to_bits(), Ordering::Relaxed);
        }

        // As wide as the space, so the title strip reaches its right edge.
        let width = if room.is_finite() { room } else { x };
        layout::Node::with_children(Size::new(width, row_h), children)
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let levels = self.levels_snapshot(self.panels.len());
        let mut cursor = cursor;
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let (back, on) = scroll_arrows(bounds, state.scroll, state.overflow);
        let on_arrow =
            |at: Point| back.is_some_and(|r| r.contains(at)) || on.is_some_and(|r| r.contains(at));
        // Android and Windows turn a tap into a mouse press too; the browser
        // sends the finger alone.
        let pressed = match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => cursor.position(),
            #[cfg(target_arch = "wasm32")]
            Event::Touch(iced::touch::Event::FingerPressed { position, .. }) => Some(*position),
            _ => None,
        };
        if let Some(at) = pressed.filter(|&at| on_arrow(at)) {
            let step = (bounds.width - 2.0 * SCROLL_ARROW_W).max(SCROLL_ARROW_W) * 0.8;
            let step = if back.is_some_and(|r| r.contains(at)) {
                -step
            } else {
                step
            };
            state.scroll = (state.scroll + step).clamp(0.0, state.overflow);
            shell.invalidate_layout();
            shell.request_redraw();
            shell.capture_event();
            return;
        }
        if cursor.position().is_some_and(on_arrow) {
            cursor = mouse::Cursor::Unavailable;
        }
        // A row that overflows also follows a drag along it, as a finger
        // moves it; a press that hardly moves stays a click on its button.
        state.pan_row(pan_phase(event, cursor, bounds), &mut cursor, shell);
        if self.drag_panel(state, event, layout, &levels, &mut cursor, shell) {
            return;
        }
        for (i, child_layout) in layout.children().enumerate() {
            let level = levels[i];
            let tree_idx = slot(i, level);
            let Some(shown) = self.shown_mut(i, level) else {
                continue;
            };
            shown.as_widget_mut().update(
                &mut tree.children[tree_idx],
                event,
                child_layout,
                cursor,
                renderer,
                shell,
                viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        if tree
            .state
            .downcast_ref::<State>()
            .drag
            .as_ref()
            .is_some_and(|drag| drag.moving)
        {
            return mouse::Interaction::Grabbing;
        }
        let levels = self.levels_snapshot(self.panels.len());
        let mut interaction = mouse::Interaction::default();
        for (i, child_layout) in layout.children().enumerate() {
            let level = levels[i];
            let tree_idx = slot(i, level);
            let Some(shown) = self.shown(i, level) else {
                continue;
            };
            let it = shown.as_widget().mouse_interaction(
                &tree.children[tree_idx],
                child_layout,
                cursor,
                viewport,
                renderer,
            );
            if it != mouse::Interaction::default() {
                interaction = it;
            }
        }
        interaction
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        let levels = self.levels_snapshot(self.panels.len());
        for (i, child_layout) in layout.children().enumerate() {
            let level = levels[i];
            let tree_idx = slot(i, level);
            let Some(shown) = self.shown_mut(i, level) else {
                continue;
            };
            shown.as_widget_mut().operate(
                &mut tree.children[tree_idx],
                child_layout,
                renderer,
                operation,
            );
        }
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        renderer.with_layer(layout.bounds(), |renderer| {
            self.draw_row(tree, renderer, theme, style, layout, cursor, viewport);
        });
        // A layer of their own: the row's layer is drawn over its parent's.
        renderer.with_layer(layout.bounds(), |renderer| {
            let state = tree.state.downcast_ref::<State>();
            let (back, on) = scroll_arrows(layout.bounds(), state.scroll, state.overflow);
            for (area, path) in [(back, "M15 5l-7 7 7 7"), (on, "M9 5l7 7-7 7")] {
                let Some(area) = area else { continue };
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: area,
                        border: Border {
                            color: chrome::border(theme),
                            width: 1.0,
                            radius: 0.0.into(),
                        },
                        shadow: Shadow::default(),
                        snap: true,
                    },
                    Background::Color(chrome::bar(theme)),
                );
                let icon = Rectangle {
                    x: area.center_x() - 8.0,
                    y: area.center_y() - 8.0,
                    width: 16.0,
                    height: 16.0,
                };
                iced::advanced::svg::Renderer::draw_svg(
                    renderer,
                    iced::advanced::svg::Svg::new(arrow_svg(path)).color(chrome::title_text(theme)),
                    icon,
                    area,
                );
            }
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut widget::Tree,
        layout: Layout<'b>,
        _renderer: &Renderer,
        _viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let levels = self.levels_snapshot(self.panels.len());

        // A dragged panel's copy follows the pointer; nothing else shows.
        let dragged = tree
            .state
            .downcast_ref::<State>()
            .drag
            .as_ref()
            .filter(|drag| drag.moving)
            .map(|drag| (drag.panel, drag.grab, drag.cursor, drag.outside));
        if let Some((p, grab, at, outside)) = dragged {
            let level = levels.get(p).copied().unwrap_or(Level::Full);
            // Off the ribbon the copy is the full panel, as it will float.
            let level = if outside && self.panels.get(p)?.elements[Level::Full as usize].is_some() {
                Level::Full
            } else {
                level
            };
            let content = self.panels.get_mut(p)?.elements[level as usize].as_mut()?;
            return Some(overlay::Element::new(Box::new(GhostOverlay {
                content,
                tree: &mut tree.children[slot(p, level)],
                grab,
                at,
                outside,
            })));
        }

        // Forward the SHOWN children's overlays. Every ribbon
        // tooltip is an iced overlay produced inside these children, so
        // returning None here left all of them permanently dead (#411 — a
        // regression from the day this widget replaced the plain row).
        // Split borrows so each shown child and its tree slot are disjoint.
        let mut overlays = Vec::new();
        let mut tree_rest = tree.children.as_mut_slice();
        for ((i, panel), child_layout) in self.panels.iter_mut().enumerate().zip(layout.children())
        {
            if tree_rest.len() < SLOTS {
                break;
            }
            let (chunk, rest) = tree_rest.split_at_mut(SLOTS);
            tree_rest = rest;
            let level = levels.get(i).copied().unwrap_or(Level::Full);
            let Some(child) = panel.elements[level as usize].as_mut() else {
                continue;
            };
            if let Some(o) = child.as_widget_mut().overlay(
                &mut chunk[level as usize],
                child_layout,
                _renderer,
                _viewport,
                translation,
            ) {
                overlays.push(o);
            }
        }
        if overlays.is_empty() {
            None
        } else {
            Some(overlay::Group::with_children(overlays).overlay())
        }
    }
}

impl CollapsePanels<'_> {
    /// The panels and the lines between them.
    #[allow(clippy::too_many_arguments)]
    fn draw_row(
        &self,
        tree: &widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let levels = self.levels_snapshot(self.panels.len());
        let n = self.panels.len();
        let drag = tree
            .state
            .downcast_ref::<State>()
            .drag
            .as_ref()
            .filter(|drag| drag.moving && drag.order.len() == n);
        for (i, child_layout) in layout.children().enumerate() {
            // Off the ribbon it leaves no place behind.
            if drag.is_some_and(|drag| drag.panel == i && drag.outside) {
                continue;
            }
            if drag.is_some_and(|drag| drag.panel == i) {
                // The dragged panel's place: a fill with a dashed outline.
                let b = child_layout.bounds();
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: b,
                        border: Border::default(),
                        shadow: Shadow::default(),
                        snap: true,
                    },
                    Background::Color(chrome::title_bar(theme)),
                );
                crate::ui::kit::dashed_outline(
                    renderer,
                    b.shrink(PLACEHOLDER_INSET),
                    chrome::accent(theme),
                );
                continue;
            }
            let level = levels[i];
            let tree_idx = slot(i, level);
            let Some(shown) = self.shown(i, level) else {
                continue;
            };
            shown.as_widget().draw(
                &tree.children[tree_idx],
                renderer,
                theme,
                style,
                child_layout,
                cursor,
                viewport,
            );
        }

        // 1px divider between adjacent panels, except between two button-form
        // panels (collapsed or tight — they read better with no line between).
        let is_btn = |lv: Level| lv == Level::Collapsed || lv == Level::Tight;
        let bounds: Vec<Rectangle> = layout.children().map(|l| l.bounds()).collect();
        let wb = layout.bounds();
        // The title strip after the last panel, with its line on top, and a
        // divider closing the last panel.
        let quad = |x: f32, y: f32, width: f32, height: f32| renderer::Quad {
            bounds: Rectangle {
                x,
                y,
                width,
                height,
            },
            border: Border::default(),
            shadow: Shadow::default(),
            snap: true,
        };
        // Centered, the strip also runs from the row's left edge to the first
        // panel, which a divider opens. A panel dragged off the row is not
        // in it.
        let in_row = |i: &usize| !drag.is_some_and(|drag| drag.outside && drag.panel == *i);
        let start = (0..bounds.len())
            .filter(in_row)
            .map(|i| bounds[i].x)
            .fold(f32::INFINITY, f32::min);
        if self.drag_strip > 0.0 && start.is_finite() && start > wb.x {
            let top = wb.y + wb.height - self.drag_strip;
            let width = start - wb.x;
            renderer.fill_quad(
                quad(wb.x, top, width, self.drag_strip),
                Background::Color(chrome::title_bar(theme)),
            );
            renderer.fill_quad(
                quad(wb.x, top, width, crate::ui::icons::hairline()),
                Background::Color(chrome::page(theme)),
            );
            renderer.fill_quad(
                quad(start, wb.y, crate::ui::icons::hairline(), wb.height),
                Background::Color(chrome::page(theme)),
            );
        }
        let end = (0..bounds.len())
            .filter(in_row)
            .map(|i| bounds[i].x + bounds[i].width)
            .fold(wb.x, f32::max);
        if self.drag_strip > 0.0 && end < wb.x + wb.width {
            let top = wb.y + wb.height - self.drag_strip;
            let width = wb.x + wb.width - end;
            renderer.fill_quad(
                quad(end, top, width, self.drag_strip),
                Background::Color(chrome::title_bar(theme)),
            );
            renderer.fill_quad(
                quad(end, top, width, crate::ui::icons::hairline()),
                Background::Color(chrome::page(theme)),
            );
            if !bounds.is_empty() {
                renderer.fill_quad(
                    quad(end, wb.y, crate::ui::icons::hairline(), wb.height),
                    Background::Color(chrome::page(theme)),
                );
            }
        }
        let order: Vec<usize> = drag.map_or_else(
            || (0..n).collect(),
            |drag| {
                drag.order
                    .iter()
                    .copied()
                    .filter(|&i| !(drag.outside && i == drag.panel))
                    .collect()
            },
        );
        for pair in order.windows(2) {
            let (left, right) = (pair[0], pair[1]);
            if is_btn(levels[left]) && is_btn(levels[right]) {
                continue;
            }
            renderer.fill_quad(
                quad(
                    bounds[right].x,
                    wb.y,
                    crate::ui::icons::hairline(),
                    wb.height,
                ),
                Background::Color(chrome::page(theme)),
            );
        }
    }
}

/// The back and on arrows of a row scrolled `scroll` of its `overflow`.
fn scroll_arrows(
    bounds: Rectangle,
    scroll: f32,
    overflow: f32,
) -> (Option<Rectangle>, Option<Rectangle>) {
    let arrow = |x: f32| Rectangle {
        x,
        y: bounds.y,
        width: SCROLL_ARROW_W,
        height: bounds.height,
    };
    (
        (scroll > 0.5).then(|| arrow(bounds.x)),
        (scroll < overflow - 0.5).then(|| arrow(bounds.x + bounds.width - SCROLL_ARROW_W)),
    )
}

fn arrow_svg(path: &'static str) -> iced::advanced::svg::Handle {
    thread_local! {
        static ARROWS: RefCell<Vec<(&'static str, iced::advanced::svg::Handle)>> =
            const { RefCell::new(Vec::new()) };
    }
    ARROWS.with(|arrows| {
        let mut arrows = arrows.borrow_mut();
        if let Some((_, handle)) = arrows.iter().find(|(p, _)| *p == path) {
            return handle.clone();
        }
        let source = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
        );
        let handle = iced::advanced::svg::Handle::from_memory(source.into_bytes());
        arrows.push((path, handle.clone()));
        handle
    })
}

impl<'a> From<CollapsePanels<'a>> for Element<'a, Message> {
    fn from(w: CollapsePanels<'a>) -> Self {
        Element::new(w)
    }
}

/// The copy of a dragged panel that follows the pointer, drawn faded and
/// taking no pointer input.
struct GhostOverlay<'a, 'b> {
    content: &'b mut Element<'a, Message>,
    tree: &'b mut widget::Tree,
    /// The press point within the panel.
    grab: Vector,
    /// Pointer position to use when the draw has none.
    at: Point,
    /// Off the ribbon: outlined in `border`, over it in `accent`.
    outside: bool,
}

impl overlay::Overlay<Message, Theme, Renderer> for GhostOverlay<'_, '_> {
    fn layout(&mut self, renderer: &Renderer, _bounds: Size) -> layout::Node {
        let natural = layout::Limits::new(Size::ZERO, Size::new(f32::INFINITY, f32::INFINITY));
        let node = self
            .content
            .as_widget_mut()
            .layout(self.tree, renderer, &natural);
        layout::Node::with_children(node.size(), vec![node])
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        // Drawn at the pointer, so moving it needs a redraw, not a layout.
        let b = layout.bounds();
        let top_left = cursor.position().unwrap_or(self.at) - self.grab;
        // The tool area's background (see `Ribbon::view`).
        let background = chrome::panel(theme);
        let quad = |bounds| renderer::Quad {
            bounds,
            border: Border::default(),
            shadow: Shadow::default(),
            snap: true,
        };
        renderer.with_translation(top_left - b.position(), |renderer| {
            renderer.fill_quad(
                quad(b),
                Background::Color(background.scale_alpha(GHOST_ALPHA)),
            );
            if let Some(child) = layout.children().next() {
                self.content.as_widget().draw(
                    self.tree,
                    renderer,
                    theme,
                    style,
                    child,
                    mouse::Cursor::Unavailable,
                    &b,
                );
            }
            // A veil of the background fades the panel's own colours too.
            renderer.fill_quad(
                quad(b),
                Background::Color(background.scale_alpha(1.0 - GHOST_ALPHA)),
            );
            // A 1 px outline: `border` off the ribbon, `accent` over it.
            renderer.fill_quad(
                renderer::Quad {
                    bounds: b,
                    border: Border {
                        color: if self.outside {
                            chrome::border(theme)
                        } else {
                            chrome::accent(theme)
                        },
                        width: crate::ui::icons::hairline(),
                        radius: 0.0.into(),
                    },
                    shadow: Shadow::default(),
                    snap: true,
                },
                Background::Color(Color::TRANSPARENT),
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rects(widths: &[f32]) -> Vec<Rectangle> {
        let mut x = 0.0;
        widths
            .iter()
            .map(|&w| {
                let r = Rectangle::new(Point::new(x, 0.0), Size::new(w, 80.0));
                x += w;
                r
            })
            .collect()
    }

    #[test]
    fn a_dragged_panel_swaps_once_the_pointer_passes_a_neighbours_middle() {
        // Panels 0..3, 100 px each; panel 1 is dragged.
        let bounds = rects(&[100.0, 100.0, 100.0]);
        let mut order = vec![0, 1, 2];
        assert!(!drag_to(&mut order, 1, 160.0, &bounds));
        assert!(!drag_to(&mut order, 1, 249.0, &bounds));
        assert!(drag_to(&mut order, 1, 251.0, &bounds));
        assert_eq!(order, [0, 2, 1]);

        let mut order = vec![0, 1, 2];
        assert!(drag_to(&mut order, 1, 40.0, &bounds));
        assert_eq!(order, [1, 0, 2]);
    }

    #[test]
    fn a_panel_leaves_the_row_more_than_the_margin_above_or_below_it() {
        let row = Rectangle::new(Point::new(0.0, 50.0), Size::new(800.0, 99.0));
        assert!(!off_row(row, Point::new(10.0, 50.0 - FLOAT_MARGIN)));
        assert!(off_row(row, Point::new(10.0, 50.0 - FLOAT_MARGIN - 1.0)));
        assert!(!off_row(row, Point::new(10.0, 149.0 + FLOAT_MARGIN)));
        assert!(off_row(row, Point::new(10.0, 149.0 + FLOAT_MARGIN + 1.0)));
        // Sideways it stays on the ribbon.
        assert!(!off_row(row, Point::new(-500.0, 100.0)));
    }

    #[test]
    fn a_fast_drag_passes_several_panels_at_once() {
        let bounds = rects(&[100.0, 100.0, 100.0, 100.0]);
        let mut order = vec![0, 1, 2, 3];
        assert!(drag_to(&mut order, 0, 390.0, &bounds));
        assert_eq!(order, [1, 2, 3, 0]);
    }

    #[test]
    fn a_swap_does_not_swing_back_with_unequal_widths() {
        // A narrow panel passes a wide one; after the swap the wide one's
        // middle is behind the pointer, so the order holds.
        let mut order = vec![0, 1];
        let before = rects(&[50.0, 300.0]);
        assert!(drag_to(&mut order, 0, 201.0, &before));
        assert_eq!(order, [1, 0]);
        let after = vec![
            Rectangle::new(Point::new(300.0, 0.0), Size::new(50.0, 80.0)),
            Rectangle::new(Point::new(0.0, 0.0), Size::new(300.0, 80.0)),
        ];
        assert!(!drag_to(&mut order, 0, 201.0, &after));
        assert_eq!(order, [1, 0]);
    }

    #[test]
    fn centering_splits_only_spare_room() {
        assert_eq!(centered_shift(true, 600.0, 1000.0), 200.0);
        // Odd room rounds down to whole pixels.
        assert_eq!(centered_shift(true, 601.0, 1000.0), 199.0);
        // A full or overflowing row stays where it was.
        assert_eq!(centered_shift(true, 1000.0, 1000.0), 0.0);
        assert_eq!(centered_shift(true, 1200.0, 1000.0), 0.0);
        // Unbounded or off, nothing moves.
        assert_eq!(centered_shift(true, 600.0, f32::INFINITY), 0.0);
        assert_eq!(centered_shift(false, 600.0, 1000.0), 0.0);
    }

    /// Lays two 200 px panels out in a row `width` wide and returns their x.
    fn panel_xs(centered: bool, width: f32) -> Vec<f32> {
        let panel = |id: &'static str| {
            Panel::deferred(id, |level| {
                let w = match level {
                    Level::Full => 200.0,
                    Level::Compact => 150.0,
                    Level::Collapsed => 100.0,
                    Level::Tight => 50.0,
                };
                iced::widget::container(iced::widget::text(""))
                    .width(Length::Fixed(w))
                    .height(Length::Fixed(80.0))
                    .into()
            })
        };
        let mut element: Element<'_, Message> =
            CollapsePanels::new(vec![panel("a"), panel("b")], 80.0)
                .centered(centered)
                .into();
        let _one = crate::ui::headless_ui_lock();
        let renderer = iced_test::futures::futures::executor::block_on(
            <Renderer as iced_test::core::renderer::Headless>::new(
                iced_test::core::renderer::Settings::default(),
                std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
            ),
        )
        .expect("headless renderer");
        let mut tree = widget::Tree::new(element.as_widget());
        tree.diff(element.as_widget_mut());
        let limits = layout::Limits::new(Size::ZERO, Size::new(width, 200.0));
        let node = element
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        // The row spans the space either way, so its title strip does too.
        assert_eq!(node.size().width, width);
        node.children().iter().map(|c| c.bounds().x).collect()
    }

    #[test]
    fn centered_panels_sit_in_the_middle_of_a_wide_row() {
        assert_eq!(panel_xs(false, 1000.0), [0.0, 200.0]);
        assert_eq!(panel_xs(true, 1000.0), [300.0, 500.0]);
    }

    #[test]
    fn centered_panels_that_must_shrink_start_at_the_left_edge() {
        // 400 px of full panels in 300 px: the right one shrinks to its
        // 100 px button and the row is full, with nothing left to center.
        assert_eq!(panel_xs(true, 300.0), [0.0, 200.0]);
        assert_eq!(panel_xs(true, 300.0), panel_xs(false, 300.0));
    }

    #[test]
    fn auto_builds_all_densities_once_then_only_the_selected_density() {
        use iced_test::runtime::user_interface::{Cache, UserInterface};
        use std::sync::atomic::{AtomicUsize, Ordering};

        fn view(counter: Arc<AtomicUsize>) -> Element<'static, Message> {
            let panel = Panel::deferred("test", move |level| {
                counter.fetch_add(1, Ordering::Relaxed);
                let (width, height) = match level {
                    Level::Full => (200.0, 80.0),
                    Level::Compact => (150.0, 70.0),
                    Level::Collapsed => (100.0, 50.0),
                    Level::Tight => (50.0, 30.0),
                };
                iced::widget::container(iced::widget::text("panel"))
                    .width(Length::Fixed(width))
                    .height(Length::Fixed(height))
                    .into()
            });
            CollapsePanels::new(vec![panel], 80.0)
                .measure_key(17)
                .into()
        }

        let count = Arc::new(AtomicUsize::new(0));
        let _one = crate::ui::headless_ui_lock();
        let mut renderer = iced_test::futures::futures::executor::block_on(
            <Renderer as iced_test::core::renderer::Headless>::new(
                iced_test::core::renderer::Settings::default(),
                std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
            ),
        )
        .expect("headless renderer");

        let ui = UserInterface::build(
            view(count.clone()),
            Size::new(1000.0, 100.0),
            Cache::default(),
            &mut renderer,
        );
        assert_eq!(count.load(Ordering::Relaxed), 4);

        let ui = UserInterface::build(
            view(count.clone()),
            Size::new(1000.0, 100.0),
            ui.into_cache(),
            &mut renderer,
        );
        assert_eq!(count.load(Ordering::Relaxed), 5, "only Full is rebuilt");

        let ui = UserInterface::build(
            view(count.clone()),
            Size::new(170.0, 100.0),
            ui.into_cache(),
            &mut renderer,
        );
        assert_eq!(count.load(Ordering::Relaxed), 6, "resize builds Compact");

        let _ui = UserInterface::build(
            view(count.clone()),
            Size::new(20.0, 100.0),
            ui.into_cache(),
            &mut renderer,
        );
        assert_eq!(
            count.load(Ordering::Relaxed),
            7,
            "tight selection builds only Tight"
        );
    }

    fn w(full: f32, compact: f32, button: f32, tight: f32) -> Widths {
        Widths {
            full,
            compact,
            button,
            tight,
        }
    }

    /// Forced modes pin every panel to the same level, regardless of width.
    #[test]
    fn forced_modes_pin_every_panel() {
        let widths = [w(200.0, 150.0, 100.0, 50.0), w(180.0, 130.0, 90.0, 40.0)];
        assert_eq!(
            decide_levels_with(CollapseMode::Full, &widths, &[], 10.0),
            vec![Level::Full, Level::Full]
        );
        assert_eq!(
            decide_levels_with(CollapseMode::Compact, &widths, &[], 10.0),
            vec![Level::Compact, Level::Compact]
        );
        assert_eq!(
            decide_levels_with(CollapseMode::Collapsed, &widths, &[], 10.0),
            vec![Level::Collapsed, Level::Collapsed]
        );
    }

    /// A panel set never to collapse stays full; one set to go last gives
    /// way only after the automatic ones.
    #[test]
    fn panels_give_way_as_their_tab_says() {
        let widths = [
            w(200.0, 150.0, 100.0, 50.0),
            w(200.0, 150.0, 100.0, 50.0),
            w(200.0, 150.0, 100.0, 50.0),
        ];
        let how = [Collapse::Last, Collapse::Auto, Collapse::Never];
        // Room for one panel to drop to compact: the automatic one does.
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &how, 550.0),
            vec![Level::Full, Level::Compact, Level::Full]
        );
        // Very little room: the never one still stays full.
        let levels = decide_levels_with(CollapseMode::Auto, &widths, &how, 10.0);
        assert_eq!(levels[2], Level::Full);
        assert_eq!(levels[0], Level::Tight);
    }

    /// A huge Auto width keeps every panel full.
    #[test]
    fn auto_huge_width_keeps_everything_full() {
        let widths = [w(200.0, 150.0, 100.0, 50.0), w(180.0, 130.0, 90.0, 40.0)];
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], 1e9),
            vec![Level::Full, Level::Full]
        );
    }

    /// Auto degrades from the right: the overflowing rightmost panel shrinks to
    /// compact first, and stops as soon as the row fits.
    #[test]
    fn auto_degrades_from_the_right_one_panel_at_a_time() {
        let widths = [w(50.0, 40.0, 30.0, 20.0), w(200.0, 100.0, 60.0, 30.0)];
        // Full row = 250 > 240; rightmost compact => 50 + 100 = 150 <= 240.
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], 240.0),
            vec![Level::Full, Level::Compact]
        );
    }

    /// The row only keeps degrading left while it still overflows.
    #[test]
    fn auto_stops_degrading_once_the_row_fits() {
        let widths = [w(50.0, 25.0, 20.0, 15.0), w(50.0, 25.0, 20.0, 15.0)];
        // Full row 100 > 75; rightmost compact => 75 <= 75; left panel stays FULL.
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], 75.0),
            vec![Level::Full, Level::Compact]
        );
    }

    /// A single panel past its collapse limit and still overflowing drops right
    /// through to a tight small-icon button.
    #[test]
    fn auto_escalates_a_single_panel_past_collapsed_to_tight() {
        let widths = [w(50.0, 40.0, 30.0, 20.0)];
        // full 50 > 25 -> compact 40 > 25 -> collapsed 30 > 25 -> all-collapsed
        // (still) overflows -> TIGHT.
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], 25.0),
            vec![Level::Tight]
        );
    }

    /// When even the all-collapsed row overflows, every collapsed panel drops to
    /// tight at once.
    #[test]
    fn auto_cascade_drops_every_collapsed_panel_to_tight() {
        let widths = [w(100.0, 90.0, 50.0, 30.0), w(100.0, 90.0, 50.0, 30.0)];
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], 20.0),
            vec![Level::Tight, Level::Tight]
        );
    }

    /// A panel shrinks all the way to its collapsed button before the next
    /// panel to its left shrinks: the left panel keeps its large buttons.
    #[test]
    fn auto_collapses_a_panel_before_shrinking_the_next() {
        let widths = [w(30.0, 26.0, 15.0, 12.0), w(100.0, 80.0, 40.0, 20.0)];
        // right: 130 > 100 -> compact 30 + 80 = 110 > 100 -> collapsed 70 fits.
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], 100.0),
            vec![Level::Full, Level::Collapsed]
        );
    }

    /// Room the cascade's last step freed goes back to a panel to its right.
    #[test]
    fn auto_gives_spare_room_back() {
        let right = w(200.0, 150.0, 80.0, 60.0);
        let widths = [w(300.0, 100.0, 60.0, 40.0), right, right, right];
        // All three right panels collapse (540), the left one turns compact
        // (340); 80 spare lets the first right panel be compact again.
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], 420.0),
            vec![
                Level::Compact,
                Level::Compact,
                Level::Collapsed,
                Level::Collapsed
            ]
        );
    }

    /// No panels means no levels, in Auto and every forced mode.
    #[test]
    fn no_panels_stays_empty() {
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &[], &[], 1e9),
            vec![]
        );
        assert_eq!(
            decide_levels_with(CollapseMode::Full, &[], &[], 1e9),
            vec![]
        );
        assert_eq!(
            decide_levels_with(CollapseMode::Collapsed, &[], &[], 1e9),
            vec![]
        );
    }

    /// A single panel walked the whole ladder as the width shrinks: FULL,
    /// COMPACT, COLLAPSED, then TIGHT once it still overflows.
    #[test]
    fn single_panel_walks_the_whole_ladder() {
        let widths = [w(100.0, 60.0, 40.0, 20.0)];
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], 1e9),
            vec![Level::Full]
        );
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], 100.0),
            vec![Level::Full]
        );
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], 75.0),
            vec![Level::Compact]
        );
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], 45.0),
            vec![Level::Collapsed]
        );
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], 20.0),
            vec![Level::Tight]
        );
    }

    /// Zero natural widths never overflow, even against a zero-width row: the
    /// first total (0) satisfies `<= max_w` immediately.
    #[test]
    fn zero_widths_never_overflow() {
        let widths = [w(0.0, 0.0, 0.0, 0.0), w(0.0, 0.0, 0.0, 0.0)];
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], 0.0),
            vec![Level::Full, Level::Full]
        );
    }

    /// An endless row (max_w = 0) degrades everything to tight, same as positive
    /// widths against an impossible budget.
    #[test]
    fn endless_row_degrades_everything_to_tight() {
        let widths = [w(50.0, 30.0, 20.0, 10.0), w(50.0, 30.0, 20.0, 10.0)];
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], 0.0),
            vec![Level::Tight, Level::Tight]
        );
    }

    /// An unbounded row keeps every panel full.
    #[test]
    fn unbounded_row_keeps_everything_full() {
        let widths = [w(50.0, 30.0, 20.0, 10.0), w(50.0, 30.0, 20.0, 10.0)];
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], f32::INFINITY),
            vec![Level::Full, Level::Full]
        );
    }

    /// A NaN budget is not a number, so every `<=` / `>` comparison is false:
    /// both phases fully degrade (all Collapsed) but the tight cascade never
    /// fires. Degenerate input; the point is it must not panic and must be
    /// deterministic.
    #[test]
    fn nan_budget_degrades_both_phases_but_no_tight_cascade() {
        let widths = [w(50.0, 30.0, 20.0, 10.0), w(50.0, 30.0, 20.0, 10.0)];
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], f32::NAN),
            vec![Level::Collapsed, Level::Collapsed]
        );
    }

    /// A row that fits exactly at full width stays full (<=, not <).
    #[test]
    fn exact_fit_at_full_stays_full() {
        let widths = [w(30.0, 20.0, 15.0, 10.0), w(40.0, 25.0, 15.0, 10.0)];
        assert_eq!(
            decide_levels_with(CollapseMode::Auto, &widths, &[], 70.0),
            vec![Level::Full, Level::Full]
        );
    }

    /// `decide_levels_with` equals a plain `u8` version of its algorithm (each panel
    /// from the right through its steps + the tight cascade) on a
    /// deterministic sweep of widths and budgets, including the degenerate
    /// 0 / 0 / inf / NaN corner cases.
    #[test]
    fn matches_the_plain_algorithm() {
        fn legacy(mode: CollapseMode, widths: &[Widths], max_w: f32) -> Vec<u8> {
            let forced = match mode {
                CollapseMode::Auto => None,
                CollapseMode::Full => Some(0),
                CollapseMode::Compact => Some(1),
                CollapseMode::Collapsed => Some(2),
            };
            if let Some(level) = forced {
                return vec![level; widths.len()];
            }
            let width_of = |lv: u8, i: usize| match lv {
                0 => widths[i].full,
                1 => widths[i].compact,
                2 => widths[i].button,
                _ => widths[i].tight,
            };
            let total =
                |levels: &[u8]| -> f32 { (0..levels.len()).map(|i| width_of(levels[i], i)).sum() };
            let mut levels = vec![0u8; widths.len()];
            'panels: for i in (0..widths.len()).rev() {
                for degraded in [1u8, 2u8] {
                    if total(&levels) <= max_w {
                        break 'panels;
                    }
                    levels[i] = degraded;
                }
            }
            if total(&levels) > max_w {
                levels.iter_mut().filter(|l| **l == 2).for_each(|l| *l = 3);
            }
            for i in 0..levels.len() {
                for better in 0..levels[i] {
                    let was = std::mem::replace(&mut levels[i], better);
                    if total(&levels) <= max_w {
                        break;
                    }
                    levels[i] = was;
                }
            }
            levels
        }

        let mut rng: u64 = 0x243F_6A88_85A3_08D3;
        for n in 0..=6usize {
            for _ in 0..40 {
                let mut widths = Vec::with_capacity(n);
                for _ in 0..n {
                    rng = rng
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    let full = (rng % 2000) as f32 / 10.0;
                    rng = rng
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    let compact = (rng % (full as u64 * 10 + 1)) as f32 / 10.0;
                    rng = rng
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    let button = (rng % (compact as u64 * 10 + 1)) as f32 / 10.0;
                    rng = rng
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    let tight = (rng % (button as u64 * 10 + 1)) as f32 / 10.0;
                    widths.push(Widths {
                        full,
                        compact,
                        button,
                        tight,
                    });
                }
                let budgets = [
                    0.0,
                    0.5,
                    1.0,
                    (rng % 3000) as f32 / 10.0,
                    800.0,
                    1e9,
                    f32::INFINITY,
                    f32::NAN,
                ];
                for mw in budgets {
                    let now: Vec<u8> = decide_levels_with(CollapseMode::Auto, &widths, &[], mw)
                        .iter()
                        .map(|&l| l as u8)
                        .collect();
                    assert_eq!(
                        now,
                        legacy(CollapseMode::Auto, &widths, mw),
                        "n={n} widths={widths:?} max_w={mw}"
                    );
                }
            }
        }
    }
}
