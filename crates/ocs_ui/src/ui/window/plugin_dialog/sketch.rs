//! A plugin's small drawing (API v64): lines, polylines, arcs and text the
//! host draws from the list alone, with no call to the plugin per frame.

use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use iced::{Point, Radians, Rectangle, Renderer};
use ocs_plugin_api::dialog::SketchItem;

use super::*;

/// The drawing the plugin last sent each sketch, by control id; a sketch
/// not listed shows the drawing of its definition.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sketches(HashMap<String, Vec<SketchItem>>);

impl Sketches {
    /// Takes the sketch drawings out of a plugin's value update.
    pub fn take_updates(&mut self, values: &mut HashMap<String, DialogValue>) {
        let ids: Vec<String> = values
            .iter()
            .filter(|(_, value)| matches!(value, DialogValue::Sketch(_)))
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            if let Some(DialogValue::Sketch(items)) = values.remove(&id) {
                self.0.insert(id, items);
            }
        }
    }

    pub fn get(&self, id: &str) -> Option<&Vec<SketchItem>> {
        self.0.get(id)
    }
}

/// The drawing `items`, `width` by `height` logical pixels; in a panel with
/// less room than that it draws smaller, so nothing falls off its edge.
pub(crate) fn sketch_view<'a>(
    items: &'a [SketchItem],
    width: f32,
    height: f32,
) -> Element<'a, Message> {
    let (width, height) = (side(width), side(height));
    canvas::Canvas::new(SketchProgram { items, width })
        .width(width)
        .height(height)
        .into()
}

/// The side of a sketch in logical pixels.
fn side(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(1.0, 2000.0)
    } else {
        1.0
    }
}

struct SketchProgram<'a> {
    items: &'a [SketchItem],
    width: f32,
}

/// How much smaller a sketch `width` wide draws in `room`; never larger.
pub(super) fn fit(width: f32, room: f32) -> f32 {
    (room / side(width)).clamp(f32::EPSILON, 1.0)
}

fn point([x, y]: [f32; 2]) -> Option<Point> {
    (x.is_finite() && y.is_finite()).then(|| Point::new(x, y))
}

fn color(color: Option<[u8; 3]>, ink: iced::Color) -> iced::Color {
    color.map_or(ink, |[r, g, b]| iced::Color::from_rgb8(r, g, b))
}

/// The path of one line-work mark; `None` for text or a mark with a
/// coordinate that is no number.
pub(super) fn mark_path(item: &SketchItem) -> Option<Path> {
    match item {
        SketchItem::Line { from, to, .. } => Some(Path::line(point(*from)?, point(*to)?)),
        SketchItem::Polyline { points, closed, .. } => {
            let points: Option<Vec<Point>> = points.iter().copied().map(point).collect();
            let points = points?;
            let (first, rest) = points.split_first()?;
            Some(Path::new(|b| {
                b.move_to(*first);
                for p in rest {
                    b.line_to(*p);
                }
                if *closed {
                    b.close();
                }
            }))
        }
        // Counter-clockwise on screen from `start` to `end` is clockwise,
        // the screen's own sense, from -end to -start.
        SketchItem::Arc {
            center,
            radius,
            start,
            end,
            ..
        } => {
            let center = point(*center)?;
            if !(radius.is_finite() && start.is_finite() && end.is_finite()) || *radius <= 0.0 {
                return None;
            }
            let mut sweep = (end - start).rem_euclid(360.0);
            if sweep == 0.0 {
                sweep = 360.0;
            }
            let from = -(start + sweep);
            Some(Path::new(|b| {
                b.arc(canvas::path::Arc {
                    center,
                    radius: *radius,
                    start_angle: Radians(from.to_radians()),
                    end_angle: Radians((from + sweep).to_radians()),
                });
            }))
        }
        SketchItem::Text { .. } => None,
    }
}

impl canvas::Program<Message> for SketchProgram<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: iced::advanced::mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        frame.scale(fit(self.width, bounds.width));
        let ink = theme.palette().background.base.text;
        for item in self.items {
            match item {
                SketchItem::Text {
                    at,
                    text,
                    size,
                    color: c,
                } => {
                    let Some(at) = point(*at) else { continue };
                    frame.fill_text(canvas::Text {
                        content: text.clone(),
                        position: at,
                        color: color(*c, ink),
                        size: iced::Pixels(if size.is_finite() {
                            size.clamp(4.0, 200.0)
                        } else {
                            12.0
                        }),
                        ..Default::default()
                    });
                }
                SketchItem::Line { color: c, .. }
                | SketchItem::Polyline { color: c, .. }
                | SketchItem::Arc { color: c, .. } => {
                    if let Some(path) = mark_path(item) {
                        frame.stroke(
                            &path,
                            Stroke::default().with_color(color(*c, ink)).with_width(1.0),
                        );
                    }
                }
            }
        }
        vec![frame.into_geometry()]
    }
}
