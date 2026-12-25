//! Where the values of a live measurement sit on the screen: each beside the
//! visible part of the line it measures.
use super::OpenCADStudio;
use crate::command::MeasurementLabel;
use glam::DVec3;
use iced::{Point, Rectangle, Size, Vector};

/// A value and the visible part of its line, in canvas pixels.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ScreenLabel {
    pub text: String,
    pub line: [Point; 2],
    /// The text goes on the side away from this point; `None`: above or right.
    pub away_from: Option<Point>,
}

impl OpenCADStudio {
    /// The live labels of the running command, on the visible part of their
    /// lines, and the area of the active view that they may use.
    /// `bottom_inset`: the height the command line covers.
    pub(super) fn measurement_screen_labels(
        &self,
        index: usize,
        bottom_inset: f32,
    ) -> (Vec<ScreenLabel>, Rectangle) {
        let tab = &self.tabs[index];
        let labels = tab
            .active_cmd
            .as_ref()
            // A label without its line says nothing.
            .filter(|_| {
                tab.measurement.live_visible && !tab.scene.previews.preview_wires.is_empty()
            })
            .and_then(|command| command.live_readout())
            .map(|readout| readout.measurement_labels())
            .unwrap_or_default();
        if labels.is_empty() {
            return (Vec::new(), Rectangle::default());
        }
        let (width, height) = tab.scene.selection.borrow().view.vp_size;
        let (camera, bounds) = tab
            .scene
            .viewport_edit_frame((width, height))
            .unwrap_or_else(|| {
                (
                    tab.scene.view_state.camera.borrow().clone(),
                    tab.scene.active_model_tile_bounds(width, height),
                )
            });
        let canvas = Size::new(width, (height - bottom_inset).max(0.0));
        let Some(area) = bounds.intersection(&Rectangle::with_size(canvas)) else {
            return (Vec::new(), Rectangle::default());
        };
        let to_view = camera.projector(bounds);
        let project = |world: DVec3| {
            to_view(world)
                .filter(|p| p.is_finite())
                .map(|p| Point::new(bounds.x + p.x, bounds.y + p.y))
        };
        let shown = labels
            .iter()
            .filter_map(|label| screen_label(label, project, area))
            .collect();
        (shown, area)
    }
}

/// Gap between a line and its text, in pixels.
const GAP: f32 = 4.0;
/// Where along the visible line the text may sit, best place first.
const PLACES: [f32; 5] = [0.5, 0.35, 0.65, 0.2, 0.8];

/// The visible part of a label's line. `None` when no part of it is in `area`,
/// or an end is behind the eye.
pub(super) fn screen_label(
    label: &MeasurementLabel,
    project: impl Fn(DVec3) -> Option<Point>,
    area: Rectangle,
) -> Option<ScreenLabel> {
    let [mut a, mut b] = label.line;
    let diagonal = f64::from(area.width).hypot(f64::from(area.height));
    let mut line = None;
    for _ in 0..4 {
        let (p, q) = (project(a)?, project(b)?);
        let (from, to) = visible_range(p, q, area)?;
        let at = |t: f64| {
            let mix = |p: f32, q: f32| (f64::from(p) + (f64::from(q) - f64::from(p)) * t) as f32;
            Point::new(mix(p.x, q.x), mix(p.y, q.y))
        };
        line = Some([at(from), at(to)]);
        let length = f64::from(q.x - p.x).hypot(f64::from(q.y - p.y));
        if length <= diagonal * 16.0 {
            break;
        }
        // Screen points are f32: far outside the view they are pixels off, so
        // cut the line down in world f64 and project the short piece again.
        let (start, end) = (a, b);
        a = start.lerp(end, (from - 0.01).max(0.0));
        b = start.lerp(end, (to + 0.01).min(1.0));
    }
    Some(ScreenLabel {
        text: label.text.clone(),
        line: line?,
        away_from: label.away_from.and_then(project),
    })
}

/// The part of `p`-`q` inside `area`, as fractions of its length.
fn visible_range(p: Point, q: Point, area: Rectangle) -> Option<(f64, f64)> {
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    for (start, end, low, size) in [
        (p.x, q.x, area.x, area.width),
        (p.y, q.y, area.y, area.height),
    ] {
        let (start, end) = (f64::from(start), f64::from(end));
        let (low, high) = (f64::from(low), f64::from(low) + f64::from(size));
        let run = end - start;
        if !run.is_finite() {
            return None;
        }
        if run == 0.0 {
            if start < low || start > high {
                return None;
            }
            continue;
        }
        let (enter, leave) = ((low - start) / run, (high - start) / run);
        from = from.max(enter.min(leave));
        to = to.min(enter.max(leave));
    }
    (from <= to).then_some((from, to))
}

/// Where each text of `sizes` sits: beside the middle of its line, or the
/// nearest free place along it. `None` for a label with no free place. Earlier
/// labels win.
pub(super) fn place_labels(
    labels: &[ScreenLabel],
    sizes: &[Size],
    area: Rectangle,
) -> Vec<Option<Rectangle>> {
    let mut placed: Vec<Rectangle> = Vec::new();
    labels
        .iter()
        .zip(sizes)
        .map(|(label, &size)| {
            let free = [1.0, -1.0].into_iter().find_map(|side| {
                PLACES.into_iter().find_map(|t| {
                    let spot = beside(label, size, t, side);
                    (spot.is_within(&area)
                        && placed.iter().all(|p| p.intersection(&spot).is_none()))
                    .then_some(spot)
                })
            })?;
            placed.push(free);
            Some(free)
        })
        .collect()
}

/// The text's rectangle beside its line at fraction `t`: on the preferred side
/// (`side` 1) or the other one (-1), clear of the line at any slope.
fn beside(label: &ScreenLabel, size: Size, t: f32, side: f32) -> Rectangle {
    let [p, q] = label.line;
    let run = q - p;
    let length = run.x.hypot(run.y);
    let mut n = if length < 1e-3 {
        Vector::new(0.0, -1.0)
    } else {
        Vector::new(run.y / length, -run.x / length)
    };
    // How far the point to keep away from is on the side `n` points to.
    let toward = label
        .away_from
        .map(|away| (away - p).x * n.x + (away - p).y * n.y)
        .filter(|distance| distance.abs() >= 0.5);
    let flip = match toward {
        Some(distance) => distance > 0.0,
        None if n.y.abs() < 1e-3 => n.x < 0.0,
        None => n.y > 0.0,
    };
    if flip {
        n = -n;
    }
    let reach = side * (GAP + n.x.abs() * size.width / 2.0 + n.y.abs() * size.height / 2.0);
    let center = p + run * t + n * reach;
    Rectangle::new(
        Point::new(center.x - size.width / 2.0, center.y - size.height / 2.0),
        size,
    )
}
