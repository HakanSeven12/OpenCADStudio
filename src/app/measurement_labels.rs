//! Where the values of a live measurement sit on the screen: each beside the
//! visible part of the line it measures.
use super::OpenCADStudio;
use crate::command::{MeasurementAngle, MeasurementLabel, MeasurementReadout};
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

/// An angle between two edges, in canvas pixels.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ScreenAngle {
    /// `None` for a right angle, which shows as a small square.
    pub text: Option<String>,
    pub corner: Point,
    /// The far end of each edge.
    pub ends: [Point; 2],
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
        let labels = self
            .shown_measurement(index)
            .map(|readout| readout.measurement_labels())
            .unwrap_or_default();
        self.on_measured_view(index, bottom_inset, &labels, |label, project, area| {
            screen_label(label, project, area)
        })
    }

    /// The angles of the running command whose corners are in the same area.
    pub(super) fn measurement_screen_angles(
        &self,
        index: usize,
        bottom_inset: f32,
    ) -> Vec<ScreenAngle> {
        let angles = self
            .shown_measurement(index)
            .map(|readout| readout.measurement_angles())
            .unwrap_or_default();
        self.on_measured_view(index, bottom_inset, &angles, |angle, project, area| {
            screen_angle(angle, project, area)
        })
        .0
    }

    /// The centres of the regions the running command counts, on the screen,
    /// each with its name.
    pub(super) fn area_screen_marks(&self, index: usize, bottom_inset: f32) -> Vec<(Point, String)> {
        let marks = self.tabs[index]
            .active_cmd
            .as_ref()
            .and_then(|command| command.host_display())
            .map_or(&[][..], |display| display.area_marks());
        self.on_measured_view(index, bottom_inset, marks, |(at, name), project, area| {
            Some((project(*at).filter(|&at| area.contains(at))?, name.clone()))
        })
        .0
    }

    /// The live measurement whose lines are in the drawing now.
    fn shown_measurement(&self, index: usize) -> Option<&dyn MeasurementReadout> {
        let tab = &self.tabs[index];
        tab.active_cmd
            .as_ref()
            // A label without its line says nothing.
            .filter(|_| {
                tab.measurement.live_visible && !tab.scene.previews.preview_wires.is_empty()
            })
            .and_then(|command| command.live_readout())
    }

    /// The part of `items` in the active view, and the area of that view above
    /// the command line. `to_screen` puts one item on the screen.
    fn on_measured_view<T, S>(
        &self,
        index: usize,
        bottom_inset: f32,
        items: &[T],
        to_screen: impl Fn(&T, &dyn Fn(DVec3) -> Option<Point>, Rectangle) -> Option<S>,
    ) -> (Vec<S>, Rectangle) {
        if items.is_empty() {
            return (Vec::new(), Rectangle::default());
        }
        let tab = &self.tabs[index];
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
        let shown = items
            .iter()
            .filter_map(|item| to_screen(item, &project, area))
            .collect();
        (shown, area)
    }
}

/// Gap between a line and its text, in pixels.
const GAP: f32 = 4.0;
/// Where along the visible line the text may sit, best place first.
const PLACES: [f32; 5] = [0.5, 0.35, 0.65, 0.2, 0.8];
/// Side of the square that marks a right angle, in pixels.
const SQUARE: f32 = 10.0;
/// How far out the text of an angle may move, in units of the nearest place.
const STEPS: [f32; 4] = [1.0, 1.3, 1.6, 2.0];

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

/// The angle on the screen. `None` when its corner is not in `area`, or an
/// edge ends behind the eye.
pub(super) fn screen_angle(
    angle: &MeasurementAngle,
    project: impl Fn(DVec3) -> Option<Point>,
    area: Rectangle,
) -> Option<ScreenAngle> {
    let corner = project(angle.corner).filter(|&corner| area.contains(corner))?;
    let [a, b] = angle.ends;
    Some(ScreenAngle {
        text: angle.text.clone(),
        corner,
        ends: [project(a)?, project(b)?],
    })
}

/// The two sides of the square that marks a right angle, from one edge over
/// the inner corner to the other edge. `None` for another angle, or when an
/// edge is too short on the screen for it.
pub(super) fn right_angle_mark(angle: &ScreenAngle) -> Option<[Point; 3]> {
    if angle.text.is_some()
        || angle
            .ends
            .iter()
            .any(|end| end.distance(angle.corner) < 2.0 * SQUARE)
    {
        return None;
    }
    let [a, b] = angle.ends.map(|end| unit(end - angle.corner) * SQUARE);
    Some([angle.corner + a, angle.corner + a + b, angle.corner + b])
}

/// `v` at length 1, or zero when it has no direction.
fn unit(v: Vector) -> Vector {
    let length = v.x.hypot(v.y);
    if length > 0.0 {
        Vector::new(v.x / length, v.y / length)
    } else {
        Vector::ZERO
    }
}

/// Where the text of each angle sits: between its edges, as near the corner as
/// it fits, clear of the rectangles in `taken` and of each other. `None` for a
/// text with no free place.
pub(super) fn place_angles(
    angles: &[ScreenAngle],
    sizes: &[Size],
    area: Rectangle,
    taken: &[Option<Rectangle>],
) -> Vec<Option<Rectangle>> {
    let mut taken: Vec<Rectangle> = taken.iter().flatten().copied().collect();
    angles
        .iter()
        .zip(sizes)
        .map(|(angle, &size)| {
            angle.text.as_ref()?;
            let [a, b] = angle.ends.map(|end| unit(end - angle.corner));
            let middle = unit(a + b);
            // Sine and cosine of half the angle.
            let (sin, cos) = (
                (middle.x * a.y - middle.y * a.x).abs(),
                middle.x * a.x + middle.y * a.y,
            );
            // How far out the text clears an edge: half its size across it.
            let clear = |edge: Vector| {
                (GAP + edge.y.abs() * size.width / 2.0 + edge.x.abs() * size.height / 2.0) / sin
            };
            let nearest = clear(a).max(clear(b));
            let edge = angle.ends.map(|end| end.distance(angle.corner));
            let free = STEPS.into_iter().find_map(|step| {
                let out = nearest * step;
                let center = angle.corner + middle * out;
                let spot = Rectangle::new(
                    Point::new(center.x - size.width / 2.0, center.y - size.height / 2.0),
                    size,
                );
                (out * cos <= edge[0].min(edge[1])
                    && spot.is_within(&area)
                    && taken.iter().all(|other| !other.intersects(&spot)))
                .then_some(spot)
            })?;
            taken.push(free);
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

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rectangle = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };
    const SIZE: Size = Size::new(50.0, 18.0);

    fn on(a: (f32, f32), b: (f32, f32), away_from: Option<(f32, f32)>) -> ScreenLabel {
        ScreenLabel {
            text: "1".into(),
            line: [a.into(), b.into()],
            away_from: away_from.map(Into::into),
        }
    }

    fn place(labels: &[ScreenLabel]) -> Vec<Option<Rectangle>> {
        place_labels(labels, &vec![SIZE; labels.len()], AREA)
    }

    fn assert_center(label: ScreenLabel, x: f32, y: f32) {
        let at = place(&[label])[0].expect("shown").center();
        assert!((at.x - x).abs() < 0.01 && (at.y - y).abs() < 0.01, "{at:?}");
    }

    fn apart(shown: &[Rectangle]) -> bool {
        shown
            .iter()
            .enumerate()
            .all(|(i, a)| shown[i + 1..].iter().all(|b| a.intersection(b).is_none()))
    }

    #[test]
    fn text_sits_beside_the_middle_away_from_the_point() {
        let level = |away| on((100.0, 300.0), (300.0, 300.0), away);
        assert_center(level(Some((200.0, 350.0))), 200.0, 287.0);
        assert_center(level(Some((200.0, 250.0))), 200.0, 313.0);
        assert_center(level(None), 200.0, 287.0);
        let upright = |away| on((200.0, 100.0), (200.0, 300.0), away);
        assert_center(upright(Some((250.0, 200.0))), 171.0, 200.0);
        assert_center(upright(None), 229.0, 200.0);
    }

    #[test]
    fn text_beside_a_slanted_line_does_not_touch_it() {
        // 30 degrees, rising to the right on the screen.
        let (a, b) = ((200.0, 400.0), (373.205, 300.0));
        for away in [(300.0, 500.0), (250.0, 200.0)] {
            let r = place(&[on(a, b, Some(away))])[0].expect("shown");
            let side = |x: f32, y: f32| (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0);
            let far = side(away.0, away.1).signum();
            for (x, y) in [
                (r.x, r.y),
                (r.x + r.width, r.y),
                (r.x, r.y + r.height),
                (r.x + r.width, r.y + r.height),
            ] {
                assert!(side(x, y) * far < 0.0, "corner {x},{y} with {away:?}");
            }
        }
    }

    #[test]
    fn a_point_on_the_line_gives_the_default_side() {
        assert_center(
            on((100.0, 300.0), (300.0, 300.0), Some((200.0, 300.0))),
            200.0,
            287.0,
        );
    }

    #[test]
    fn the_default_side_is_the_same_for_both_directions_of_a_line() {
        let (left, right) = ((100.0, 300.0), (300.0, 300.0));
        assert_center(on(left, right, None), 200.0, 287.0);
        assert_center(on(right, left, None), 200.0, 287.0);
        let (top, bottom) = ((200.0, 100.0), (200.0, 300.0));
        assert_center(on(top, bottom, None), 229.0, 200.0);
        assert_center(on(bottom, top, None), 229.0, 200.0);
    }

    #[test]
    fn a_line_of_no_length_still_gets_its_text_above() {
        assert_center(on((200.0, 300.0), (200.0, 300.0), None), 200.0, 287.0);
    }

    #[test]
    fn labels_at_the_center_of_a_rectangle_do_not_meet() {
        for (w, h) in [(400.0, 300.0), (120.0, 90.0), (60.0, 60.0)] {
            let (l, t) = (300.0, 200.0);
            let (r, b, c) = (l + w, t + h, (l + w / 2.0, t + h / 2.0));
            let shown: Vec<_> = place(&[
                on(c, (r, c.1), None),
                on(c, (c.0, t), None),
                on((l, b), (r, b), Some(c)),
                on((l, t), (l, b), Some(c)),
            ])
            .into_iter()
            .flatten()
            .collect();
            // The smallest has no room for all four.
            assert!(shown.len() >= if w > 100.0 { 4 } else { 3 }, "{w} x {h}");
            assert!(apart(&shown), "{w} x {h}: {shown:?}");
        }
    }

    #[test]
    fn a_label_takes_the_other_side_at_the_border() {
        assert_center(
            on((100.0, 5.0), (300.0, 5.0), Some((200.0, 50.0))),
            200.0,
            18.0,
        );
    }

    #[test]
    fn a_later_label_moves_then_hides() {
        let same = vec![on((100.0, 300.0), (300.0, 300.0), None); 11];
        let two: Vec<_> = place(&same[..2]).into_iter().flatten().collect();
        assert_eq!(two.len(), 2);
        assert!(apart(&two), "{two:?}");
        let all = place(&same);
        assert_eq!(all[0].expect("the first keeps its place").center().x, 200.0);
        assert!(all.iter().any(Option::is_none));
        assert!(apart(&all.into_iter().flatten().collect::<Vec<_>>()));
    }

    /// A flat view of `scale` pixels per unit with `center` at the middle.
    fn view(center: DVec3, scale: f64) -> impl Fn(DVec3) -> Option<Point> {
        move |p| {
            let d = (p - center) * scale;
            Some(Point::new(400.0 + d.x as f32, 300.0 - d.y as f32))
        }
    }

    fn world(a: DVec3, b: DVec3) -> MeasurementLabel {
        MeasurementLabel {
            text: "1".into(),
            line: [a, b],
            away_from: None,
        }
    }

    #[test]
    fn a_partly_visible_line_keeps_its_visible_part() {
        let label = world(DVec3::new(-800.0, 0.0, 0.0), DVec3::ZERO);
        let seen = screen_label(&label, view(DVec3::ZERO, 1.0), AREA).expect("visible");
        assert_eq!(
            seen.line,
            [Point::new(0.0, 300.0), Point::new(400.0, 300.0)]
        );
    }

    #[test]
    fn a_line_off_the_screen_or_behind_the_eye_has_no_label() {
        let above = world(DVec3::new(-10.0, 900.0, 0.0), DVec3::new(10.0, 900.0, 0.0));
        assert_eq!(screen_label(&above, view(DVec3::ZERO, 1.0), AREA), None);
        let across = world(DVec3::new(-10.0, 0.0, 0.0), DVec3::new(10.0, 0.0, 0.0));
        let half = |p: DVec3| (p.x > 0.0).then_some(Point::new(400.0, 300.0));
        assert_eq!(screen_label(&across, half, AREA), None);
    }

    #[test]
    fn a_level_or_upright_line_outside_each_border_has_no_visible_part() {
        let hidden = |p: (f32, f32), q: (f32, f32)| visible_range(p.into(), q.into(), AREA);
        assert_eq!(hidden((-1.0, 100.0), (-1.0, 500.0)), None);
        assert_eq!(hidden((801.0, 100.0), (801.0, 500.0)), None);
        assert_eq!(hidden((100.0, -1.0), (700.0, -1.0)), None);
        assert_eq!(hidden((100.0, 601.0), (700.0, 601.0)), None);
        assert_eq!(hidden((799.0, 100.0), (799.0, 500.0)), Some((0.0, 1.0)));
    }

    #[test]
    fn a_long_line_at_deep_zoom_keeps_an_exact_place() {
        let (a, b) = (DVec3::new(-1e6, 0.0, 0.0), DVec3::new(1e6, 1.4e6, 0.0));
        let along = (b - a).normalize();
        let on_line = a.lerp(b, 0.371);
        for shift in [0.0, 0.001] {
            let project = view(on_line + along * shift, 1000.0);
            let [p, q] = screen_label(&world(a, b), project, AREA)
                .expect("visible")
                .line;
            let middle = Point::new((p.x + q.x) / 2.0, (p.y + q.y) / 2.0);
            assert!(
                middle.distance(Point::new(400.0, 300.0)) < 1.0,
                "{middle:?}"
            );
            // It rises 7 in 10, so it leaves at the left and right borders, and
            // an error along the line shows in y.
            assert!(
                (p.x - 0.0).abs() < 1.0 && (p.y - 580.0).abs() < 1.0,
                "{p:?}"
            );
            assert!(
                (q.x - 800.0).abs() < 1.0 && (q.y - 20.0).abs() < 1.0,
                "{q:?}"
            );
        }
    }

    fn corner(text: Option<&str>, at: (f32, f32), ends: [(f32, f32); 2]) -> ScreenAngle {
        ScreenAngle {
            text: text.map(Into::into),
            corner: at.into(),
            ends: ends.map(Into::into),
        }
    }

    #[test]
    fn an_angle_shows_only_while_its_corner_is_in_the_view() {
        let angle = |x: f64| MeasurementAngle {
            text: None,
            corner: DVec3::new(x, 0.0, 0.0),
            ends: [DVec3::new(x + 1e5, 0.0, 0.0), DVec3::new(x, 10.0, 0.0)],
        };
        let shown = |x: f64| screen_angle(&angle(x), view(DVec3::ZERO, 10.0), AREA);
        let at = shown(5.0).expect("in the view");
        assert_eq!(at.corner, Point::new(450.0, 300.0));
        assert_eq!(at.ends[1], Point::new(450.0, 200.0));
        assert_eq!(shown(41.0), None);
        assert_eq!(screen_angle(&angle(5.0), |_| None, AREA), None);
    }

    #[test]
    fn a_right_angle_has_a_small_square_at_any_zoom_and_turn() {
        let mark = |ends| right_angle_mark(&corner(None, (100.0, 300.0), ends));
        let expected = [(110.0, 300.0), (110.0, 290.0), (100.0, 290.0)].map(Point::from);
        assert_eq!(mark([(120.0, 300.0), (100.0, 280.0)]), Some(expected));
        assert_eq!(mark([(9e5, 300.0), (100.0, 0.0)]), Some(expected));
        let turned = mark([(130.0, 340.0), (140.0, 270.0)]).expect("a square");
        for (p, (x, y)) in turned
            .iter()
            .zip([(106.0, 308.0), (114.0, 302.0), (108.0, 294.0)])
        {
            assert!(p.distance(Point::new(x, y)) < 1e-3, "{turned:?}");
        }
        assert_eq!(mark([(119.0, 300.0), (100.0, 200.0)]), None, "too short");
        let other = corner(Some("45°"), (0.0, 0.0), [(90.0, 0.0), (90.0, 90.0)]);
        assert_eq!(right_angle_mark(&other), None);
    }

    #[test]
    fn the_text_of_an_angle_sits_between_its_edges() {
        let at = (400.0, 300.0);
        for degrees in [20.0_f32, 45.0, 60.0, 120.0, 170.0] {
            for turn in [0.0_f32, 35.0, 90.0, 200.0, 310.0] {
                let end = |angle: f32| {
                    let (sin, cos) = angle.to_radians().sin_cos();
                    (at.0 + 220.0 * cos, at.1 + 220.0 * sin)
                };
                let ends = [end(turn), end(turn + degrees)];
                let angle = corner(Some("1"), at, ends);
                let r = place_angles(&[angle], &[SIZE], AREA, &[])[0].expect("shown");
                for (i, (x, y)) in ends.into_iter().enumerate() {
                    let side = |px: f32, py: f32| {
                        ((x - at.0) * (py - at.1) - (y - at.1) * (px - at.0)) / 220.0
                    };
                    let inward = if i == 0 { 1.0 } else { -1.0 };
                    let gap = [
                        (r.x, r.y),
                        (r.x + r.width, r.y),
                        (r.x, r.y + r.height),
                        (r.x + r.width, r.y + r.height),
                    ]
                    .into_iter()
                    .map(|(px, py)| side(px, py) * inward)
                    .fold(f32::INFINITY, f32::min);
                    assert!(gap > GAP - 0.01, "{degrees} turned {turn}: {gap}");
                }
            }
        }
    }

    #[test]
    fn the_text_of_an_angle_gives_way() {
        let at = |size: f32| {
            corner(
                Some("45°"),
                (100.0, 300.0),
                [(100.0 + size, 300.0), (100.0 + size, 300.0 - size)],
            )
        };
        let place = |angle: ScreenAngle, taken: &[Option<Rectangle>]| {
            place_angles(&[angle], &[SIZE], AREA, taken)[0]
        };
        let free = place(at(300.0), &[]).expect("shown");
        assert_eq!(
            place(at(300.0), &[None, Some(free)]).map(|r| r.intersects(&free)),
            Some(false)
        );
        assert_eq!(place(at(300.0), &[Some(AREA)]), None, "no room");
        assert_eq!(place(at(30.0), &[]), None, "past the ends of the edges");
        let square = corner(None, (100.0, 300.0), [(400.0, 300.0), (100.0, 0.0)]);
        assert_eq!(place(square, &[]), None, "a right angle has no text");
        let two = place_angles(&[at(300.0), at(300.0)], &[SIZE; 2], AREA, &[]);
        assert!(!two[0].unwrap().intersects(&two[1].unwrap()), "{two:?}");
    }
}
