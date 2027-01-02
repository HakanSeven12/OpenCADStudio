//! Animated previews in the tooltips of ribbon commands: a short loop that
//! shows what the command does. They are drawn from geometry in the theme's
//! colours, so there are no recordings to keep in step with the interface.

use std::cell::Cell;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, tree, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Shell};
use iced::time::Instant;
use iced::widget::canvas;
use iced::{Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector};

use crate::ui::message::Message;
use crate::ui::style::chrome;

mod draw_guide;
mod ellipse_guide;
use draw_guide::DrawGuide;
use ellipse_guide::EllipseGuide;

pub(super) fn illustrated(command: &str) -> bool {
    DrawGuide::for_command(command).is_some() || EllipseGuide::for_command(command).is_some()
}

/// The picture's size inside the tooltip.
const SIZE: Size = Size::new(200.0, 120.0);
/// How long the motion takes, and how long its end is shown before it starts
/// over.
const MOTION: f32 = 1.6;
const HOLD: f32 = 1.2;
/// The time between two frames: smooth enough for a small picture, and the
/// window redraws no more often than that.
const FRAME: Duration = Duration::from_millis(33);

/// Every command with a preview.
const COMMANDS: &[&str] = &[
    "EXTRUDE", "REVOLVE", "LOFT", "SWEEP", "PRESSPULL", "UNION", "SUBTRACT", "INTERSECT", "SLICE",
    "THICKEN", "SHELL", "FILLETEDGE", "CHAMFEREDGE", "OFFSET", "MIRROR", "ROTATE", "SCALE",
    "STRETCH", "TRIM", "EXTEND", "FILLET", "CHAMFER", "ARRAYRECT", "ARRAYPOLAR",
];

static ENABLED: AtomicBool = AtomicBool::new(true);

/// Turn the previews on or off (the ribbon's own option).
pub(super) fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// The preview of the command line `command` runs, when it has one. A macro
/// (`^C^C_SWEEP;MO;SO`) goes by the command it starts.
fn preview_of(command: &str) -> Option<&'static str> {
    let command = crate::ui::cui::xml::plain_line(command).split(';').next()?.trim();
    COMMANDS.iter().copied().find(|c| *c == command)
}

/// Whether the tooltip of `command` plays a preview now.
pub(super) fn plays(command: &str) -> bool {
    ENABLED.load(Ordering::Relaxed) && preview_of(command).is_some()
}

/// `content` with `tip` beside it, and under the text the preview of
/// `command` when it has one.
pub(super) fn tooltip<'a>(
    content: impl Into<Element<'a, Message>>,
    tip: String,
    command: &str,
    position: crate::ui::kit::TipPosition,
    gap: f32,
) -> Element<'a, Message> {
    // A numbered construction diagram has no clock. Respect the same
    // preference as moving previews, retaining the text when switched off.
    if ENABLED.load(Ordering::Relaxed) {
        if let Some(guide) = DrawGuide::for_command(command) {
            let picture = canvas::Canvas::new(guide).width(260.0).height(148.0);
            return crate::ui::kit::tooltip_with(content, tip, Some(picture.into()), position, gap);
        }
        if let Some(guide) = EllipseGuide::for_command(command) {
            let picture = canvas::Canvas::new(guide).width(230.0).height(126.0);
            return crate::ui::kit::tooltip_with(content, tip, Some(picture.into()), position, gap);
        }
    }
    let Some(command) = preview_of(command).filter(|_| plays(command)) else {
        return crate::ui::kit::tooltip_gap(content, tip, position, gap);
    };
    // A tooltip's contents get no events, so the button drives the clock.
    let progress = Rc::new(Cell::new(0.0));
    let picture = canvas::Canvas::new(Picture { command, progress: progress.clone() })
        .width(SIZE.width)
        .height(SIZE.height);
    Element::new(Clock {
        content: crate::ui::kit::tooltip_with(content, tip, Some(picture.into()), position, gap),
        progress,
    })
}

// ── Clock ──────────────────────────────────────────────────────────────────

/// Runs the preview while the pointer is on `content`.
struct Clock<'a> {
    content: Element<'a, Message>,
    progress: Rc<Cell<f32>>,
}

/// When the preview began: with the tooltip, not with the hover.
#[derive(Default)]
struct Started(Option<Instant>);

/// The motion's progress (0 to 1) `seconds` after its start.
fn progress_at(seconds: f32) -> f32 {
    let t = (seconds.max(0.0) % (MOTION + HOLD) / MOTION).min(1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Widget<Message, Theme, Renderer> for Clock<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Started>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Started::default())
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.content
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
        if let Event::Window(iced::window::Event::RedrawRequested(now)) = event {
            let started = tree.state.downcast_mut::<Started>();
            if cursor.is_over(layout.bounds()) {
                let start = *started.0.get_or_insert(*now + crate::ui::kit::TIP_DELAY);
                let seconds = now.saturating_duration_since(start).as_secs_f32();
                self.progress.set(progress_at(seconds));
                // Nothing moves before the tooltip opens or while the end is
                // held, so nothing is drawn then either.
                let into = seconds % (MOTION + HOLD);
                shell.request_redraw_at(if *now < start {
                    start
                } else if into < MOTION {
                    *now + FRAME
                } else {
                    *now + Duration::from_secs_f32(MOTION + HOLD - into) + Duration::from_millis(1)
                });
            } else {
                started.0 = None;
            }
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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
        self.content
            .as_widget()
            .draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

// ── Picture ────────────────────────────────────────────────────────────────

type P3 = [f32; 3];
type P2 = [f32; 2];

/// What a shape is in the picture.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Role {
    /// What was there before the command.
    Base,
    /// What the command makes.
    Made,
    /// Where something was, or a helper such as a cutting plane.
    Ghost,
}

/// One shape, drawn over the ones before it.
struct Shape {
    points: Vec<P3>,
    role: Role,
    /// A face with its share of light; a line without.
    light: Option<f32>,
    /// A piece of a curved face: its border is no edge of the solid.
    smooth: bool,
    closed: bool,
}

struct Picture {
    command: &'static str,
    progress: Rc<Cell<f32>>,
}

/// A point on the picture's plane, one unit up being up: solids are seen from
/// the corner where x, y and z are positive, flat work from above.
fn project(p: P3, solid: bool) -> P2 {
    if solid {
        [(p[1] - p[0]) * 0.866, p[2] - (p[0] + p[1]) * 0.5]
    } else {
        [p[0], p[1]]
    }
}

impl canvas::Program<Message> for Picture {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let (solid, shapes) = scene(self.command, self.progress.get());
        let unit = bounds.height / (2.0 * half_height(solid));
        let at = |p: &P3| {
            let [x, y] = project(*p, solid);
            Point::new(bounds.width / 2.0 + x * unit, bounds.height / 2.0 - y * unit)
        };
        let panel = chrome::panel(theme);
        for shape in &shapes {
            let path = canvas::Path::new(|b| {
                for (i, p) in shape.points.iter().enumerate() {
                    if i == 0 { b.move_to(at(p)) } else { b.line_to(at(p)) }
                }
                if shape.closed {
                    b.close();
                }
            });
            let ink = match shape.role {
                Role::Base => chrome::text(theme),
                Role::Made => chrome::accent(theme),
                Role::Ghost => chrome::muted(theme),
            };
            let mut edge = ink;
            if let Some(light) = shape.light {
                let fill = match shape.role {
                    Role::Ghost => Color { a: 0.25, ..ink },
                    // The ink is the bright end of a dark theme and the
                    // dark end of a light one.
                    _ if chrome::is_dark(theme) => chrome::mix(panel, ink, 0.15 + 0.4 * light),
                    _ => chrome::mix(panel, ink, 0.55 - 0.4 * light),
                };
                frame.fill(&path, fill);
                if shape.smooth {
                    edge = fill;
                }
            }
            let width = if shape.light.is_some() { 0.75 } else { 1.5 };
            frame.stroke(&path, canvas::Stroke::default().with_color(edge).with_width(width));
        }
        vec![frame.into_geometry()]
    }
}

/// Half the height of the picture in the units its scene is drawn in.
fn half_height(solid: bool) -> f32 {
    if solid { 1.75 } else { 1.5 }
}

// ── Scenes ─────────────────────────────────────────────────────────────────

/// The shapes of `command`'s preview at `t` (0 to 1), and whether it shows a
/// solid.
fn scene(command: &str, t: f32) -> (bool, Vec<Shape>) {
    let mut s = Vec::new();
    let solid = profile_scene(&mut s, command, t) || solid_edit_scene(&mut s, command, t);
    if !solid {
        flat_scene(&mut s, command, t);
    }
    (solid, s)
}

/// Solids made from a profile. Whether `command` is one of them.
fn profile_scene(s: &mut Vec<Shape>, command: &str, t: f32) -> bool {
    match command {
        "EXTRUDE" => {
            let profile = [[-0.9, -0.9], [0.9, -0.9], [0.9, 0.0], [0.0, 0.0], [0.0, 0.9], [-0.9, 0.9]];
            prism(s, &profile, -0.4, -0.4 + 1.2 * t, Role::Made);
            line(s, profile.map(|[x, y]| [x, y, -0.4]).to_vec(), true, Role::Base);
            true
        }
        "REVOLVE" => {
            let section = [[0.5, 0.35], [0.75, 0.35], [1.1, 0.0], [1.1, -0.35], [0.5, -0.35]];
            let place = |angle: f32| section.map(|[r, z]| [r * angle.cos(), r * angle.sin(), z]).to_vec();
            line(s, vec![[0.0, 0.0, -0.8], [0.0, 0.0, 1.0]], false, Role::Ghost);
            if t > 0.01 {
                let steps = (36.0 * t).ceil().max(1.0) as usize;
                let rings: Vec<_> = (0..=steps).map(|i| place(TAU * t * i as f32 / steps as f32)).collect();
                tube(s, &rings, t < 0.999, Role::Made);
            }
            line(s, place(0.0), true, Role::Base);
            true
        }
        "LOFT" => {
            // A square below, a circle above, and the solid between them.
            let ring = |k: f32| -> Vec<P3> {
                (0..32)
                    .map(|i| {
                        let a = TAU * (i as f32 + 0.5) / 32.0;
                        let square = 0.85 / a.cos().abs().max(a.sin().abs());
                        let r = square + (0.5 - square) * k;
                        [r * a.cos(), r * a.sin(), -0.6 + 1.4 * k]
                    })
                    .collect()
            };
            if t > 0.01 {
                let rings: Vec<_> = (0..=8).map(|i| ring(t * i as f32 / 8.0)).collect();
                tube(s, &rings, true, Role::Made);
            }
            line(s, ring(0.0), true, Role::Base);
            line(s, ring(1.0), true, Role::Base);
            true
        }
        "SWEEP" => {
            // The path lies flat: a straight run, a bend, a straight run.
            let path = |k: f32| -> (P2, f32) {
                let (run, r) = (0.9, 0.7);
                let bend = r * PI / 2.0;
                let d = k * (2.0 * run + bend);
                if d < run {
                    ([-1.0 + d, 0.8], 0.0)
                } else if d < run + bend {
                    let a = (d - run) / r;
                    ([-1.0 + run + r * a.sin(), 0.8 - r + r * a.cos()], -a)
                } else {
                    ([-1.0 + run + r, 0.8 - r - (d - run - bend)], -PI / 2.0)
                }
            };
            let ring = |k: f32| -> Vec<P3> {
                let ([x, y], heading) = path(k);
                (0..20)
                    .map(|i| {
                        let a = TAU * i as f32 / 20.0;
                        let side = 0.3 * a.cos();
                        [x - side * heading.sin(), y + side * heading.cos(), 0.3 * a.sin()]
                    })
                    .collect()
            };
            let whole = (0..=40).map(|i| path(i as f32 / 40.0).0).map(|[x, y]| [x, y, 0.0]).collect();
            line(s, whole, false, Role::Ghost);
            if t > 0.01 {
                let steps = (32.0 * t).ceil().max(1.0) as usize;
                let rings: Vec<_> = (0..=steps).map(|i| ring(t * i as f32 / steps as f32)).collect();
                tube(s, &rings, true, Role::Made);
            }
            line(s, ring(0.0), true, Role::Base);
            true
        }
        "PRESSPULL" => {
            prism(s, &rect(-1.0, -1.0, 1.0, 1.0), -0.7, 0.0, Role::Base);
            prism(s, &rect(-0.45, -0.45, 0.45, 0.45), 0.0, 0.8 * t, Role::Made);
            true
        }
        _ => false,
    }
}

/// Changes to a solid. Whether `command` is one of them.
fn solid_edit_scene(s: &mut Vec<Shape>, command: &str, t: f32) -> bool {
    match command {
        "UNION" | "SUBTRACT" | "INTERSECT" => {
            // Two boxes slide into each other, then the result takes over.
            let slide = (t / 0.6).min(1.0);
            let off = 0.55 * (1.0 - slide);
            let (a, b) = ([-1.0, -0.3, 0.3, 1.0], [-0.3, -1.0, 1.0, 0.3]);
            let moved = |r: [f32; 4], d: f32| rect(r[0] + d, r[1] - d, r[2] + d, r[3] - d);
            let (z0, z1) = (-0.4, 0.4);
            if t < 0.75 {
                prism(s, &moved(a, -off), z0, z1, Role::Base);
                prism(s, &moved(b, off), z0, z1, Role::Ghost);
            } else {
                match command {
                    "UNION" => {
                        let outline = [
                            [-0.3, -1.0], [1.0, -1.0], [1.0, 0.3], [0.3, 0.3],
                            [0.3, 1.0], [-1.0, 1.0], [-1.0, -0.3], [-0.3, -0.3],
                        ];
                        prism(s, &outline, z0, z1, Role::Made);
                    }
                    "SUBTRACT" => {
                        let outline = [
                            [-1.0, -0.3], [-0.3, -0.3], [-0.3, 0.3],
                            [0.3, 0.3], [0.3, 1.0], [-1.0, 1.0],
                        ];
                        prism(s, &outline, z0, z1, Role::Made);
                    }
                    _ => prism(s, &rect(-0.3, -0.3, 0.3, 0.3), z0, z1, Role::Made),
                }
            }
            true
        }
        "SLICE" => {
            let gap = 0.4 * ((t - 0.4) / 0.6).max(0.0);
            prism(s, &rect(-0.8 - gap, -0.8, -gap, 0.8), -0.5, 0.5, Role::Base);
            let reach = -1.0 + 2.0 * (t / 0.4).min(1.0);
            let plane = vec![[0.0, -1.0, -0.8], [0.0, reach, -0.8], [0.0, reach, 0.8], [0.0, -1.0, 0.8]];
            s.push(Shape { points: plane, role: Role::Ghost, light: Some(0.5), smooth: false, closed: true });
            let role = if gap > 0.0 { Role::Made } else { Role::Base };
            prism(s, &rect(gap, -0.8, 0.8 + gap, 0.8), -0.5, 0.5, role);
            true
        }
        "THICKEN" => {
            // A wavy sheet grows upwards.
            let wave = |x: f32| -0.3 + 0.18 * (x * 3.0).sin();
            let xs: Vec<f32> = (0..=24).map(|i| -1.0 + 2.0 * i as f32 / 24.0).collect();
            let up = 0.02 + 0.45 * t;
            for w in xs.windows(2) {
                let (a, b) = (wave(w[0]) + up, wave(w[1]) + up);
                let quad = vec![[w[0], -0.9, a], [w[1], -0.9, b], [w[1], 0.9, b], [w[0], 0.9, a]];
                face(s, quad, Role::Made);
            }
            for quad in s.iter_mut() {
                quad.smooth = true;
            }
            let mut front: Vec<P3> = xs.iter().map(|x| [*x, 0.9, wave(*x)]).collect();
            front.extend(xs.iter().rev().map(|x| [*x, 0.9, wave(*x) + up]));
            front.reverse();
            face(s, front, Role::Made);
            let (x, z) = (1.0, wave(1.0));
            face(s, vec![[x, -0.9, z], [x, 0.9, z], [x, 0.9, z + up], [x, -0.9, z + up]], Role::Made);
            line(s, xs.iter().map(|x| [*x, 0.9, wave(*x)]).collect(), false, Role::Base);
            true
        }
        "SHELL" => {
            let (o, i, z0, z1) = (0.95, 0.75, -0.7, 0.6);
            let floor = z1 - (z1 - z0 - 0.2) * t;
            // Inside first: its floor and the two walls facing the viewer.
            face(s, rect(-i, -i, i, i).map(|[x, y]| [x, y, floor]).to_vec(), Role::Made);
            if t > 0.0 {
                face(s, vec![[-i, -i, floor], [-i, i, floor], [-i, i, z1], [-i, -i, z1]], Role::Made);
                face(s, vec![[i, -i, floor], [-i, -i, floor], [-i, -i, z1], [i, -i, z1]], Role::Made);
            }
            // The near walls hide what is behind them.
            face(s, vec![[o, -o, z0], [o, o, z0], [o, o, z1], [o, -o, z1]], Role::Base);
            face(s, vec![[o, o, z0], [-o, o, z0], [-o, o, z1], [o, o, z1]], Role::Base);
            for rim in [
                [[-o, -o], [o, -o], [i, -i], [-i, -i]],
                [[-o, o], [-o, -o], [-i, -i], [-i, i]],
                [[o, -o], [o, o], [i, i], [i, -i]],
                [[o, o], [-o, o], [-i, i], [i, i]],
            ] {
                face(s, rim.map(|[x, y]| [x, y, z1]).to_vec(), Role::Base);
            }
            true
        }
        "FILLETEDGE" | "CHAMFEREDGE" => {
            // The upright edge nearest the viewer.
            let (c, r) = (0.9, 0.8 * t);
            let mut profile = vec![[-c, -c], [c, -c]];
            let steps = if command == "FILLETEDGE" { 12 } else { 1 };
            if r > 0.01 {
                profile.extend((0..=steps).map(|i| {
                    let a = PI / 2.0 * i as f32 / steps as f32;
                    [c - r + r * a.cos(), c - r + r * a.sin()]
                }));
            } else {
                profile.push([c, c]);
            }
            profile.push([-c, c]);
            prism(s, &profile, -0.6, 0.6, Role::Base);
            for shape in s.iter_mut() {
                // The new faces are the ones whose corners all lie on the cut.
                let cut = |p: &P3| p[0] + p[1] > 2.0 * c - r - 1e-3;
                if r > 0.01 && shape.points.len() == 4 && shape.points.iter().all(cut) {
                    shape.role = Role::Made;
                    shape.smooth = steps > 1;
                }
            }
            true
        }
        _ => false,
    }
}

/// Changes to a flat drawing.
fn flat_scene(s: &mut Vec<Shape>, command: &str, t: f32) {
    match command {
        "OFFSET" => {
            let d = 0.6 * t;
            line(s, flat(&[[-1.6, 1.0], [-1.6, -0.9], [1.6, -0.9]]), false, Role::Base);
            line(s, flat(&[[-1.6 + d, 1.0], [-1.6 + d, -0.9 + d], [1.6, -0.9 + d]]), false, Role::Made);
        }
        "MIRROR" => {
            let half = [[0.3, -0.9], [1.6, -0.9], [0.3, 0.9]];
            line(s, flat(&[[0.0, -1.3], [0.0, 1.3]]), false, Role::Ghost);
            line(s, flat(&half.map(|[x, y]| [-x, y])), true, Role::Base);
            line(s, flat(&half.map(|[x, y]| [x * (2.0 * t - 1.0), y])), true, Role::Made);
        }
        "ROTATE" => {
            let (sin, cos) = (PI / 3.0 * t).sin_cos();
            let shape = [[0.0, 0.0], [1.7, 0.0], [1.7, 0.7], [0.0, 0.7]].map(|[x, y]: P2| [x - 0.6, y - 0.8]);
            let turned = shape.map(|[x, y]| {
                let (x, y) = (x + 0.6, y + 0.8);
                [x * cos - y * sin - 0.6, x * sin + y * cos - 0.8]
            });
            line(s, flat(&shape), true, Role::Ghost);
            line(s, flat(&turned), true, Role::Made);
        }
        "SCALE" => {
            let shape = [[0.0, 0.0], [1.4, 0.0], [1.4, 0.7], [0.7, 1.2], [0.0, 0.7]];
            let place = |k: f32| flat(&shape.map(|[x, y]: P2| [x * k - 1.3, y * k - 1.1]));
            line(s, place(1.0), true, Role::Ghost);
            line(s, place(1.0 + 0.8 * t), true, Role::Made);
        }
        "STRETCH" => {
            let x = 0.4 + 1.2 * t;
            line(s, flat(&rect(0.0, -1.0, 0.8, 1.0)), true, Role::Ghost);
            line(s, flat(&[[-1.6, -0.6], [x, -0.6], [x, 0.2], [x - 0.5, 0.6], [-1.6, 0.6]]), true, Role::Made);
        }
        "TRIM" => {
            for x in [-0.6, 0.6] {
                line(s, flat(&[[x, -1.1], [x, 1.1]]), false, Role::Base);
            }
            let k = 0.6 * t;
            line(s, flat(&[[-1.7, 0.0], [-0.6, 0.0]]), false, Role::Made);
            line(s, flat(&[[0.6, 0.0], [1.7, 0.0]]), false, Role::Made);
            if k < 0.59 {
                line(s, flat(&[[-0.6 + k, 0.0], [0.6 - k, 0.0]]), false, Role::Ghost);
            }
        }
        "EXTEND" => {
            line(s, flat(&[[1.2, -1.1], [1.2, 1.1]]), false, Role::Base);
            for (y, x) in [(-0.5, -0.2), (0.0, 0.3), (0.5, -0.5)] {
                line(s, flat(&[[-1.6, y], [x, y]]), false, Role::Base);
                line(s, flat(&[[x, y], [x + (1.2 - x) * t, y]]), false, Role::Made);
            }
        }
        "FILLET" | "CHAMFER" => {
            let (c, r) = ([1.2, 0.9], 1.1 * t);
            line(s, flat(&[[-1.6, c[1]], c, [c[0], -1.1]]), false, Role::Ghost);
            line(s, flat(&[[-1.6, c[1]], [c[0] - r, c[1]]]), false, Role::Base);
            line(s, flat(&[[c[0], c[1] - r], [c[0], -1.1]]), false, Role::Base);
            let steps = if command == "FILLET" { 16 } else { 1 };
            let corner: Vec<P2> = (0..=steps)
                .map(|i| {
                    let a = PI / 2.0 * i as f32 / steps as f32;
                    [c[0] - r + r * a.sin(), c[1] - r + r * a.cos()]
                })
                .collect();
            line(s, flat(&corner), false, Role::Made);
        }
        "ARRAYRECT" => {
            let shown = 1 + (11.0 * t).round() as usize;
            for i in 0..shown {
                let (x, y) = (-1.65 + 0.95 * (i % 4) as f32, -1.1 + 0.8 * (i / 4) as f32);
                line(s, flat(&rect(x, y, x + 0.45, y + 0.45)), true, if i == 0 { Role::Base } else { Role::Made });
            }
        }
        "ARRAYPOLAR" => {
            let shown = 1 + (7.0 * t).round() as usize;
            for i in 0..shown {
                let (sin, cos) = (TAU * i as f32 / 8.0).sin_cos();
                let item = rect(0.7, -0.18, 1.25, 0.18).map(|[x, y]| [x * cos - y * sin, x * sin + y * cos]);
                line(s, flat(&item), true, if i == 0 { Role::Base } else { Role::Made });
            }
        }
        _ => {}
    }
}

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> [P2; 4] {
    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn flat(points: &[P2]) -> Vec<P3> {
    points.iter().map(|[x, y]| [*x, *y, 0.0]).collect()
}

fn line(s: &mut Vec<Shape>, points: Vec<P3>, closed: bool, role: Role) {
    s.push(Shape { points, role, light: None, smooth: false, closed });
}

/// The normal of a face whose corners run anticlockwise seen from outside
/// (Newell's sum, so a face may be concave).
fn normal(points: &[P3]) -> P3 {
    let mut n = [0.0; 3];
    for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if length > 1e-9 { n.map(|c| c / length) } else { [0.0; 3] }
}

/// A face, when it is turned to the viewer.
fn face(s: &mut Vec<Shape>, points: Vec<P3>, role: Role) {
    let n = normal(&points);
    if n[0] + n[1] + n[2] > 1e-4 {
        let light = (0.25 * n[0] + 0.5 * n[1] + n[2]).clamp(0.0, 1.0);
        s.push(Shape { points, role, light: Some(light), smooth: false, closed: true });
    }
}

/// `faces` from the farthest to the nearest.
fn faces(s: &mut Vec<Shape>, mut faces: Vec<Vec<P3>>, role: Role) {
    let near = |f: &Vec<P3>| f.iter().map(|p| p[0] + p[1] + p[2]).sum::<f32>() / f.len() as f32;
    faces.sort_by(|a, b| near(a).total_cmp(&near(b)));
    for f in faces {
        face(s, f, role);
    }
}

/// An upright prism over an anticlockwise `profile`.
fn prism(s: &mut Vec<Shape>, profile: &[P2], z0: f32, z1: f32, role: Role) {
    let sides = profile
        .iter()
        .zip(profile.iter().cycle().skip(1))
        .map(|(a, b)| vec![[a[0], a[1], z0], [b[0], b[1], z0], [b[0], b[1], z1], [a[0], a[1], z1]])
        .collect();
    faces(s, sides, role);
    // The top is over every side, so it comes last.
    face(s, profile.iter().map(|[x, y]| [*x, *y, z1]).collect(), role);
}

/// The skin through `rings` of equally many points, with its ends when
/// `capped`. A ring runs anticlockwise seen from the end of the row.
fn tube(s: &mut Vec<Shape>, rings: &[Vec<P3>], capped: bool, role: Role) {
    let from = s.len();
    let mut all = Vec::new();
    for pair in rings.windows(2) {
        for i in 0..pair[0].len() {
            let j = (i + 1) % pair[0].len();
            all.push(vec![pair[0][i], pair[0][j], pair[1][j], pair[1][i]]);
        }
    }
    if let (true, Some(first), Some(last)) = (capped, rings.first(), rings.last()) {
        all.push(first.iter().rev().copied().collect());
        all.push(last.clone());
    }
    faces(s, all, role);
    // The skin's pieces have four corners, an end has the whole ring's.
    for piece in &mut s[from..] {
        piece.smooth = piece.points.len() == 4;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every preview is a ribbon command's, stays inside its picture the
    /// whole way and shows something happening.
    #[test]
    fn every_preview_belongs_to_a_command_moves_and_stays_in_its_picture() {
        for command in COMMANDS {
            assert!(crate::command::command_summary(command).is_some(), "{command} is no command");
            let high = half_height(scene(command, 0.0).0);
            let wide = high * SIZE.width / SIZE.height;
            let points = |t: f32| -> Vec<P2> {
                let (solid, shapes) = scene(command, t);
                shapes.iter().flat_map(|s| &s.points).map(|p| project(*p, solid)).collect()
            };
            for step in 0..=20 {
                for [x, y] in points(step as f32 / 20.0) {
                    assert!(x.abs() <= wide && y.abs() <= high, "{command} at {step}: {x}, {y}");
                }
            }
            assert_ne!(points(0.0), points(1.0), "{command} does not move");
        }
        assert_eq!(preview_of("SWEEP;MO;SO"), Some("SWEEP"));
        assert_eq!(preview_of("LINE"), None);
    }

    /// A tube's rings turn the right way: its outside is what is drawn.
    #[test]
    fn the_solids_show_their_outside() {
        for command in ["REVOLVE", "LOFT", "SWEEP", "EXTRUDE"] {
            let (_, shapes) = scene(command, 1.0);
            let lit = shapes.iter().filter(|s| s.light.is_some()).collect::<Vec<_>>();
            // The top is what the light and the viewer are over.
            assert!(lit.iter().any(|s| s.light > Some(0.95)), "{command} has no lit top");
        }
    }

    #[test]
    fn the_motion_ends_holds_and_starts_over() {
        assert_eq!(progress_at(0.0), 0.0);
        assert_eq!(progress_at(MOTION + HOLD / 2.0), 1.0);
        assert!(progress_at(MOTION + HOLD + 0.1) < 0.1);
    }
}
