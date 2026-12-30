//! A plugin's web map (API v95): the host drags and zooms it by itself and
//! asks the plugin only for the pictures it lacks, so no movement waits for
//! an answer.
//!
//! Positions are kept on the square of the web Mercator projection, 0 to 1
//! from its north west corner.

use iced::advanced::image::{self as adv_image, Renderer as _};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Renderer as _, Shell, mouse, renderer};
use iced::widget::canvas::{Frame, Path, Stroke};
use iced::widget::image::Handle;
use iced::{Color, Event, Point, Radians, Rectangle, Renderer, Size, Vector, border, window};
use ocs_plugin_api::dialog::{LonLat, MapTile, MapTileId, MapUpdate, MapView};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::*;

const TILE: f64 = 256.0;
const DEEPEST: f64 = 19.0;
/// Zoom levels of one wheel notch.
const NOTCH: f64 = 0.5;
/// How far the pointer may stray for a press to stay a click.
const CLICK: f32 = 4.0;
/// How near a side the pointer takes hold of it.
const REACH: f32 = 7.0;
/// An area smaller than this on screen has no sides to take hold of.
const HOLDABLE: f32 = 36.0;
/// How often the plugin hears of a side that moves.
const TELL: Duration = Duration::from_millis(60);
/// How many levels up a missing tile is looked for.
const LEVELS_UNDER: u8 = 6;
/// Pictures kept past those of the view.
const KEPT: usize = 1500;

type World = [f64; 2];
/// What arrived, `None` where the plugin has nothing.
type Tiles = BTreeMap<MapTileId, Option<Handle>>;

pub(super) fn world([lon, lat]: LonLat) -> World {
    let lat = lat.clamp(-85.051_128, 85.051_128).to_radians();
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0;
    [(lon + 180.0) / 360.0, y]
}

pub(super) fn lonlat([x, y]: World) -> LonLat {
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees();
    [x * 360.0 - 180.0, lat]
}

/// The pictures, view and area the plugin gave each map, by control id.
#[derive(Debug, Clone, PartialEq)]
pub struct Maps {
    given: HashMap<String, Given>,
    /// The number of the dialog they belong to.
    dialog: u64,
}

impl Default for Maps {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self { given: HashMap::new(), dialog: NEXT.fetch_add(1, Ordering::Relaxed) }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Given {
    tiles: Tiles,
    arrival: Vec<MapTileId>,
    view: Option<MapView>,
    views: u64,
    area: Option<Vec<LonLat>>,
    areas: u64,
}

impl Maps {
    /// Takes the map updates out of a plugin's value update.
    pub fn take_updates(&mut self, values: &mut HashMap<String, DialogValue>) {
        values.retain(|id, value| match value {
            DialogValue::Map(update) => {
                self.given.entry(id.clone()).or_default().take(std::mem::take(update));
                false
            }
            _ => true,
        });
    }

    fn get(&self, id: &str) -> Option<&Given> {
        self.given.get(id)
    }
}

impl Given {
    fn take(&mut self, MapUpdate { tiles, view, area }: MapUpdate) {
        for MapTile { id, picture } in tiles {
            let picture = (!picture.is_empty()).then(|| Handle::from_bytes(picture));
            if self.tiles.insert(id, picture).is_none() {
                self.arrival.push(id);
            }
        }
        if let Some(over) = self.arrival.len().checked_sub(KEPT) {
            for id in self.arrival.drain(..over) {
                self.tiles.remove(&id);
            }
        }
        if view.is_some() {
            self.view = view;
            self.views += 1;
        }
        if area.is_some() {
            self.area = area;
            self.areas += 1;
        }
    }
}

/// The map `control` with its credit in the corner.
pub(super) fn map_view<'a>(control: &'a DialogControl, maps: &'a Maps) -> Element<'a, Message> {
    let DialogControl::Map { id, height, view, area, credit } = control else {
        return Space::new().into();
    };
    let given = maps.get(id);
    let height = if height.is_finite() { height.clamp(80.0, 2000.0) } else { 320.0 };
    let map = Map {
        id,
        height,
        start: given.and_then(|given| given.view).unwrap_or(*view),
        views: given.map_or(0, |given| given.views),
        area: given.and_then(|given| given.area.as_ref()).unwrap_or(area),
        areas: given.map_or(0, |given| given.areas),
        tiles: given.map(|given| &given.tiles),
        dialog: maps.dialog,
    };
    let credit = container(iced::widget::text(credit).size(10).color(Color::from_rgb8(40, 40, 40)))
        .padding([1, 5])
        .style(|_| container::Style::default().background(Color::from_rgba8(255, 255, 255, 0.8)));
    iced::widget::stack![
        Element::new(map),
        container(credit)
            .width(Fill)
            .height(height)
            .align_x(iced::alignment::Horizontal::Right)
            .align_y(iced::alignment::Vertical::Bottom),
    ]
    .into()
}

/// What a panel shows in place of a map.
pub(crate) fn only_in_a_dialog<'a>() -> Element<'a, Message> {
    iced::widget::text("(a map shows in a dialog only)").size(11).into()
}

/// The part of the map in a box: the point in its middle and the zoom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Seen {
    center: World,
    zoom: f64,
}

/// The tiles across the view at one level: columns run on past the date
/// line, rows do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Grid {
    zoom: u8,
    columns: [i64; 2],
    rows: [i64; 2],
}

impl Seen {
    pub(super) fn of(view: MapView) -> Self {
        let mut seen = Self { center: world(view.center), zoom: view.zoom };
        seen.settle();
        seen
    }

    fn settle(&mut self) {
        if !self.zoom.is_finite() || self.center.iter().any(|v| !v.is_finite()) {
            *self = Self { center: [0.5, 0.5], zoom: 1.0 };
        }
        self.zoom = self.zoom.clamp(1.0, DEEPEST);
        self.center = [self.center[0].rem_euclid(1.0), self.center[1].clamp(0.0, 1.0)];
    }

    fn size(&self) -> f64 {
        TILE * self.zoom.exp2()
    }

    pub(super) fn at(&self, bounds: Rectangle, point: Point) -> World {
        let from = point - bounds.center();
        [
            self.center[0] + f64::from(from.x) / self.size(),
            self.center[1] + f64::from(from.y) / self.size(),
        ]
    }

    fn on_screen(&self, bounds: Rectangle, [x, y]: World) -> Point {
        let middle = bounds.center();
        Point::new(
            middle.x + ((x - self.center[0]) * self.size()) as f32,
            middle.y + ((y - self.center[1]) * self.size()) as f32,
        )
    }

    /// Zooms by `levels`; the point under `cursor` stays there.
    pub(super) fn zoom_at(&mut self, bounds: Rectangle, cursor: Point, levels: f64) {
        let held = self.at(bounds, cursor);
        self.zoom = (self.zoom + levels).clamp(1.0, DEEPEST);
        let now = self.at(bounds, cursor);
        self.center = [0, 1].map(|i| self.center[i] + held[i] - now[i]);
        self.settle();
    }

    fn level(&self) -> u8 {
        self.zoom.round() as u8
    }

    fn grid(&self, bounds: Rectangle, zoom: u8) -> Grid {
        let count = f64::from(zoom).exp2();
        let first = self.at(bounds, bounds.position());
        let last = self.at(bounds, bounds.position() + Vector::new(bounds.width, bounds.height));
        let tile = |v: f64| (v * count).floor() as i64;
        let row = |v: f64| tile(v).clamp(0, count as i64 - 1);
        Grid {
            zoom,
            columns: [tile(first[0]), tile(last[0])],
            rows: [row(first[1]), row(last[1])],
        }
    }
}

impl Grid {
    fn id(&self, column: i64, row: i64) -> MapTileId {
        let count = 1i64 << self.zoom;
        MapTileId { zoom: self.zoom, x: column.rem_euclid(count) as u32, y: row as u32 }
    }

    fn places(self) -> impl Iterator<Item = (i64, i64)> {
        (self.rows[0]..=self.rows[1])
            .flat_map(move |row| (self.columns[0]..=self.columns[1]).map(move |column| (column, row)))
    }

    /// Its tiles not in `have`, those in the middle first.
    fn lacking(self, have: Option<&Tiles>) -> Vec<MapTileId> {
        let middle = |[a, b]: [i64; 2]| a + b;
        let far = |(column, row): &(i64, i64)| {
            (2 * column - middle(self.columns)).pow(2) + (2 * row - middle(self.rows)).pow(2)
        };
        let mut places: Vec<_> = self.places().collect();
        places.sort_by_key(far);
        let mut lacking: Vec<MapTileId> = Vec::new();
        for (column, row) in places {
            let id = self.id(column, row);
            if have.is_none_or(|have| !have.contains_key(&id)) && !lacking.contains(&id) {
                lacking.push(id);
            }
        }
        lacking.truncate(ocs_plugin_api::dialog::MAX_MAP_TILES);
        lacking
    }

    fn place(&self, seen: &Seen, bounds: Rectangle, column: i64, row: i64) -> Rectangle {
        let count = f64::from(self.zoom).exp2();
        let corner = |column: i64, row: i64| {
            let at = seen.on_screen(bounds, [column as f64 / count, row as f64 / count]);
            Point::new(at.x.round(), at.y.round())
        };
        let (first, last) = (corner(column, row), corner(column + 1, row + 1));
        Rectangle::new(first, Size::new(last.x - first.x, last.y - first.y))
    }
}

/// The sides of an area the pointer holds: `[i]` runs from corner `i` to the
/// next; at a corner two sides.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct Sides([bool; 4]);

impl Sides {
    pub(super) fn near(corners: &[Point; 4], pointer: Point) -> Option<Self> {
        let xs = corners.map(|p| p.x);
        let ys = corners.map(|p| p.y);
        let wide = |v: [f32; 4]| v.into_iter().fold(f32::MIN, f32::max) - v.into_iter().fold(f32::MAX, f32::min);
        if wide(xs).min(wide(ys)) < HOLDABLE {
            return None;
        }
        let sides = [0, 1, 2, 3].map(|i| distance(pointer, corners[i], corners[(i + 1) % 4]) <= REACH);
        sides.contains(&true).then_some(Self(sides))
    }

    fn cursor(self, corners: &[Point; 4]) -> mouse::Interaction {
        let held: Vec<usize> = (0..4).filter(|&i| self.0[i]).collect();
        let along = |i: usize| corners[(i + 1) % 4] - corners[i];
        match held[..] {
            [one] if along(one).x.abs() > along(one).y.abs() => mouse::Interaction::ResizingVertically,
            [_] => mouse::Interaction::ResizingHorizontally,
            _ => {
                let middle = corners.iter().fold(Vector::ZERO, |sum, p| sum + Vector::new(p.x, p.y)) * 0.25;
                let corner = if self.0[0] && self.0[3] { 0 } else { held[1] };
                let from = corners[corner] - Point::new(middle.x, middle.y);
                if from.x * from.y > 0.0 {
                    mouse::Interaction::ResizingDiagonallyDown
                } else {
                    mouse::Interaction::ResizingDiagonallyUp
                }
            }
        }
    }

    /// `corners` with the held sides moved by `by`, each across itself only;
    /// the area keeps its angle and does not turn inside out.
    pub(super) fn moved(self, corners: [World; 4], by: World, least: f64) -> [World; 4] {
        let mut now = corners;
        for i in (0..4).filter(|&i| self.0[i]) {
            let (a, b) = (i, (i + 1) % 4);
            let inner = corners[(i + 3) % 4];
            let out = [corners[a][0] - inner[0], corners[a][1] - inner[1]];
            let length = out[0].hypot(out[1]);
            if length <= 0.0 {
                continue;
            }
            let out = [out[0] / length, out[1] / length];
            let step = (by[0] * out[0] + by[1] * out[1]).max(least.min(length) - length);
            for corner in [a, b] {
                now[corner] = [now[corner][0] + out[0] * step, now[corner][1] + out[1] * step];
            }
        }
        now
    }
}

fn distance(p: Point, a: Point, b: Point) -> f32 {
    let (along, to) = (b - a, p - a);
    let length = along.x * along.x + along.y * along.y;
    let t = if length > 0.0 { ((to.x * along.x + to.y * along.y) / length).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + along * t)
}

struct Map<'a> {
    id: &'a str,
    height: f32,
    start: MapView,
    views: u64,
    area: &'a [LonLat],
    areas: u64,
    tiles: Option<&'a Tiles>,
    dialog: u64,
}

#[derive(Debug, Clone, Copy)]
enum Drag {
    Map { from: Point, center: World, moved: bool },
    Sides { sides: Sides, from: Point, corners: [World; 4], told: Instant },
}

struct State {
    seen: Seen,
    views: u64,
    /// The area as the user is changing it, until the plugin answers.
    changed: Option<[World; 4]>,
    areas: u64,
    drag: Option<Drag>,
    /// What it asked for last, and for which dialog.
    asked: Option<(u64, Grid)>,
}

impl Map<'_> {
    fn corners(&self, state: &State) -> Option<[World; 4]> {
        let given = || Some([0, 1, 2, 3].map(|i| self.area.get(i).copied().map(world)));
        state.changed.or_else(|| {
            let [a, b, c, d] = given()?;
            Some([a?, b?, c?, d?])
        })
    }

    fn held(&self, state: &State, bounds: Rectangle, pointer: Point) -> Option<(Sides, [Point; 4])> {
        let corners = self.corners(state)?.map(|corner| state.seen.on_screen(bounds, corner));
        Some((Sides::near(&corners, pointer)?, corners))
    }

    fn tell(&self, shell: &mut Shell<'_, Message>, action: &str, value: DialogValue) {
        shell.publish(Message::PluginDialog(PluginDialogMsg::ControlEvent(
            self.id.to_owned(),
            action.to_owned(),
            Some(value),
        )));
    }

    fn ask(&self, state: &mut State, bounds: Rectangle, shell: &mut Shell<'_, Message>) {
        let grid = state.seen.grid(bounds, state.seen.level());
        // A dialog put in the place of this one starts without pictures.
        let asking = Some((self.dialog, grid));
        if bounds.width < 1.0 || state.asked == asking {
            return;
        }
        state.asked = asking;
        let lacking = grid.lacking(self.tiles);
        if !lacking.is_empty() {
            self.tell(shell, "tiles", DialogValue::MapTiles(lacking));
        }
    }
}

impl Widget<Message, Theme, Renderer> for Map<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            seen: Seen::of(self.start),
            views: self.views,
            changed: None,
            areas: self.areas,
            drag: None,
            asked: None,
        })
    }

    fn diff(&mut self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.views != self.views {
            state.views = self.views;
            state.seen = Seen::of(self.start);
            state.drag = None;
        }
        if state.areas != self.areas && !matches!(state.drag, Some(Drag::Sides { .. })) {
            state.areas = self.areas;
            state.changed = None;
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Length::Fixed(self.height))
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Fill, Length::Fixed(self.height))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<State>();
        match event {
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let Some(at) = cursor.position_over(bounds) else { return };
                let notches = crate::ui::kit::notches(*delta);
                if state.drag.is_none() {
                    state.seen.zoom_at(bounds, at, f64::from(notches) * NOTCH);
                }
                shell.request_redraw();
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left | mouse::Button::Middle)) => {
                let Some(from) = cursor.position_over(bounds) else { return };
                let held = self.held(state, bounds, from).zip(self.corners(state));
                state.drag = Some(match held {
                    Some(((sides, _), corners)) => Drag::Sides { sides, from, corners, told: Instant::now() },
                    None => Drag::Map { from, center: state.seen.center, moved: false },
                });
                shell.request_redraw();
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let size = state.seen.size();
                let by = |from: Point| [position.x - from.x, position.y - from.y].map(|v| f64::from(v) / size);
                match &mut state.drag {
                    Some(Drag::Map { from, center, moved }) => {
                        *moved |= position.distance(*from) > CLICK;
                        if *moved {
                            let by = by(*from);
                            state.seen.center = [center[0] - by[0], center[1] - by[1]];
                            state.seen.settle();
                        }
                    }
                    Some(Drag::Sides { sides, from, corners, told }) => {
                        let now = sides.moved(*corners, by(*from), f64::from(REACH) / size);
                        state.changed = Some(now);
                        if told.elapsed() >= TELL {
                            *told = Instant::now();
                            self.tell(shell, "resize", DialogValue::MapPoints(now.map(lonlat).to_vec()));
                        }
                    }
                    None => return,
                }
                shell.request_redraw();
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonReleased(button)) => match state.drag.take() {
                Some(Drag::Map { from, moved: false, .. }) if *button == mouse::Button::Left => {
                    let at = lonlat(state.seen.at(bounds, from));
                    self.tell(shell, "click", DialogValue::MapPoints(vec![at]));
                }
                Some(Drag::Sides { .. }) => {
                    if let Some(now) = state.changed {
                        self.tell(shell, "resized", DialogValue::MapPoints(now.map(lonlat).to_vec()));
                    }
                }
                _ => {}
            },
            Event::Window(window::Event::RedrawRequested(_)) => {
                self.ask(state, bounds, shell);
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        if let Some(Drag::Sides { sides, .. }) = state.drag {
            let corners = self.corners(state).map(|c| c.map(|corner| state.seen.on_screen(bounds, corner)));
            return corners.map_or(mouse::Interaction::None, |corners| sides.cursor(&corners));
        }
        if let Some(Drag::Map { moved: true, .. }) = state.drag {
            return mouse::Interaction::Grabbing;
        }
        let Some(at) = cursor.position_over(bounds) else {
            return mouse::Interaction::None;
        };
        match self.held(state, bounds, at) {
            Some((sides, corners)) => sides.cursor(&corners),
            None => mouse::Interaction::Crosshair,
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        renderer.fill_quad(
            renderer::Quad { bounds, ..renderer::Quad::default() },
            Color::from_rgb8(226, 226, 222),
        );
        if let Some(tiles) = self.tiles {
            renderer.with_layer(clip, |renderer| {
                for (place, handle) in shown(&state.seen, bounds, tiles) {
                    renderer.draw_image(
                        adv_image::Image {
                            handle: handle.clone(),
                            filter_method: adv_image::FilterMethod::Linear,
                            rotation: Radians(0.0),
                            border_radius: border::Radius::default(),
                            opacity: 1.0,
                        },
                        place,
                        clip,
                    );
                }
            });
        }
        let Some(corners) = self.corners(state) else {
            return;
        };
        renderer.with_layer(clip, |renderer| {
            use iced::advanced::graphics::geometry::Renderer as _;
            let own = Rectangle::with_size(bounds.size());
            let corners = corners.map(|corner| state.seen.on_screen(own, corner));
            let mut frame = Frame::new(renderer, bounds.size());
            draw_area(&mut frame, &corners);
            let drawn = frame.into_geometry();
            renderer.with_translation(Vector::new(bounds.x, bounds.y), |renderer| renderer.draw_geometry(drawn));
        });
    }
}

/// The pictures that cover the view, the coarse ones first: where one is
/// missing, what is known from another level shows through.
fn shown<'t>(
    seen: &Seen,
    bounds: Rectangle,
    tiles: &'t Tiles,
) -> Vec<(Rectangle, &'t Handle)> {
    let level = seen.level();
    let whole = seen.grid(bounds, level);
    let complete = whole.places().all(|(column, row)| tiles.get(&whole.id(column, row)).is_some_and(Option::is_some));
    let under = level.saturating_sub(if complete { 1 } else { LEVELS_UNDER })..level;
    let finer = (!complete).then_some(level + 1).filter(|finer| f64::from(*finer) <= DEEPEST);
    under
        .chain(finer)
        .chain([level])
        .flat_map(|zoom| {
            let grid = seen.grid(bounds, zoom);
            grid.places().filter_map(move |(column, row)| {
                Some((grid.place(seen, bounds, column, row), tiles.get(&grid.id(column, row))?.as_ref()?))
            })
        })
        .collect()
}

fn draw_area(frame: &mut Frame, corners: &[Point; 4]) {
    let blue = Color::from_rgb8(24, 98, 214);
    let ring = Path::new(|path| {
        path.move_to(corners[0]);
        corners[1..].iter().for_each(|corner| path.line_to(*corner));
        path.close();
    });
    frame.fill(&ring, Color { a: 0.12, ..blue });
    frame.stroke(&ring, Stroke::default().with_color(blue).with_width(2.0));
    let between = |a: Point, b: Point| Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
    if Sides::near(corners, corners[0]).is_some() {
        for i in 0..4 {
            for at in [corners[i], between(corners[i], corners[(i + 1) % 4])] {
                let handle = Path::rectangle(at - Vector::new(4.0, 4.0), Size::new(8.0, 8.0));
                frame.fill(&handle, Color::WHITE);
                frame.stroke(&handle, Stroke::default().with_color(blue).with_width(1.5));
            }
        }
    }
    let middle = Path::circle(between(corners[0], corners[2]), 5.0);
    frame.fill(&middle, Color::from_rgb8(214, 60, 32));
    frame.stroke(&middle, Stroke::default().with_color(Color::WHITE).with_width(2.0));
}
