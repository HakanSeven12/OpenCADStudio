//! Even strokes for the viewport grid.
//!
//! A line about one pixel wide at a fractional position is smeared over two
//! or three pixels, each neighbour differently, and translucent lines leave a
//! brighter dot wherever two of them cross. Lines along the screen axes are
//! therefore placed on whole physical pixels and cut so that no pixel is
//! covered twice; other lines (rotated or orbited views) are left to a stroke.

use iced::widget::canvas;
use iced::{Color, Point, Size};

/// Where the physical pixels lie under a canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelGrid {
    /// Physical pixels per logical pixel.
    pub scale: f32,
    /// The canvas's own position in the window, in logical pixels.
    pub origin: Point,
}

impl Default for PixelGrid {
    fn default() -> Self {
        Self {
            scale: 1.0,
            origin: Point::ORIGIN,
        }
    }
}

/// Lines of one look. In a list of layers the first one wins where lines meet.
pub struct LineLayer {
    pub segments: Vec<(Point, Point)>,
    pub color: Color,
    /// Width in physical pixels.
    pub width: i32,
}

/// A line along a screen axis in whole physical pixels: `at..at + width`
/// across, `from..to` along.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PixelLine {
    layer: usize,
    at: i32,
    width: i32,
    from: i32,
    to: i32,
}

/// The logical deviation up to which a segment counts as parallel to a screen
/// axis: the rounding of a projected top view, far below a visible slant.
const STRAIGHT: f32 = 0.05;

/// Sort `segments` into upright and level pixel lines; the rest is returned.
fn to_pixels(
    layer: usize,
    lines: &LineLayer,
    pixels: PixelGrid,
    upright: &mut Vec<PixelLine>,
    level: &mut Vec<PixelLine>,
) -> Vec<(Point, Point)> {
    let mut rest = Vec::new();
    let x = |v: f32| (v + pixels.origin.x) * pixels.scale;
    let y = |v: f32| (v + pixels.origin.y) * pixels.scale;
    let width = lines.width.max(1);
    let start = |centre: f32| (centre - width as f32 * 0.5).round() as i32;
    for &(a, b) in &lines.segments {
        let (dx, dy) = ((a.x - b.x).abs(), (a.y - b.y).abs());
        if dx <= STRAIGHT && dy <= STRAIGHT {
            continue; // seen end on
        }
        if dx <= STRAIGHT {
            upright.push(PixelLine {
                layer,
                at: start(x((a.x + b.x) * 0.5)),
                width,
                from: y(a.y.min(b.y)).round() as i32,
                to: y(a.y.max(b.y)).round() as i32,
            });
        } else if dy <= STRAIGHT {
            level.push(PixelLine {
                layer,
                at: start(y((a.y + b.y) * 0.5)),
                width,
                from: x(a.x.min(b.x)).round() as i32,
                to: x(a.x.max(b.x)).round() as i32,
            });
        } else {
            rest.push((a, b));
        }
    }
    rest
}

/// Drop each line that lies within a parallel line of an earlier layer.
fn without_covered(lines: &mut Vec<PixelLine>) {
    lines.sort_by_key(|line| (line.layer, line.at));
    let mut kept: Vec<PixelLine> = Vec::with_capacity(lines.len());
    // Wider lines are few (the axes); only they and equal positions can cover.
    let mut taken = std::collections::HashMap::<i32, Vec<usize>>::new();
    for line in lines.drain(..) {
        let covered = taken.get(&line.at).is_some_and(|over| {
            over.iter().any(|&index| {
                let other: &PixelLine = &kept[index];
                other.at + other.width >= line.at + line.width
                    && other.from <= line.from
                    && other.to >= line.to
            })
        });
        if !covered {
            for column in line.at..line.at + line.width {
                taken.entry(column).or_default().push(kept.len());
            }
            kept.push(line);
        }
    }
    *lines = kept;
}

/// The parts of `line` that no line of `across` covers which `wins` over it.
/// `across` is sorted by position.
fn pieces(
    line: &PixelLine,
    across: &[PixelLine],
    wins: impl Fn(&PixelLine) -> bool,
) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    let mut from = line.from;
    for other in across {
        if other.at >= line.to {
            break;
        }
        if !wins(other) || other.from > line.at || other.to < line.at + line.width {
            continue;
        }
        if other.at > from {
            out.push((from, other.at));
        }
        from = from.max(other.at + other.width);
    }
    if from < line.to {
        out.push((from, line.to));
    }
    out
}

/// A filled rectangle `[left, top, width, height]` in physical pixels, with
/// the layer it belongs to.
type PixelRect = (usize, [i32; 4]);

/// Opacity up to which a crossing painted twice does not stand out from its
/// lines. Such lines are not cut where they cross each other.
const FAINT: f32 = 0.008;

/// Opacity below which a line leaves an 8-bit channel unchanged.
const INVISIBLE: f32 = 0.5 / 255.0;

/// Rectangles covering every line once, without two of them on one pixel where
/// an upright and a level line meet. Lines of a `faint` layer still give way to
/// other layers, but not to each other: a dense grid has thousands of crossings.
fn rectangles(
    mut upright: Vec<PixelLine>,
    mut level: Vec<PixelLine>,
    faint: impl Fn(usize) -> bool,
) -> Vec<PixelRect> {
    without_covered(&mut upright);
    without_covered(&mut level);
    upright.sort_by_key(|line| line.at);
    level.sort_by_key(|line| line.at);
    let mut out = Vec::new();
    for line in &upright {
        for (from, to) in pieces(line, &level, |other| other.layer < line.layer) {
            out.push((line.layer, [line.at, from, line.width, to - from]));
        }
    }
    for line in &level {
        let same = !faint(line.layer);
        let wins = |other: &PixelLine| {
            other.layer < line.layer || (same && other.layer == line.layer)
        };
        for (from, to) in pieces(line, &upright, wins) {
            out.push((line.layer, [from, line.at, to - from, line.width]));
        }
    }
    out
}

/// Draw the layers, the first one on top.
pub fn draw(frame: &mut canvas::Frame, layers: &[LineLayer], pixels: PixelGrid) {
    let (mut upright, mut level) = (Vec::new(), Vec::new());
    let mut slanted = Vec::with_capacity(layers.len());
    for (index, layer) in layers.iter().enumerate() {
        slanted.push(if layer.color.a < INVISIBLE {
            Vec::new()
        } else {
            to_pixels(index, layer, pixels, &mut upright, &mut level)
        });
    }
    let faint = |layer: usize| layers[layer].color.a <= FAINT;
    for (layer, [left, top, width, height]) in rectangles(upright, level, faint) {
        frame.fill_rectangle(
            Point::new(
                left as f32 / pixels.scale - pixels.origin.x,
                top as f32 / pixels.scale - pixels.origin.y,
            ),
            Size::new(width as f32 / pixels.scale, height as f32 / pixels.scale),
            layers[layer].color,
        );
    }
    for (layer, segments) in layers.iter().zip(slanted).rev() {
        if segments.is_empty() {
            continue;
        }
        let path = canvas::Path::new(|builder| {
            for (a, b) in &segments {
                builder.move_to(*a);
                builder.line_to(*b);
            }
        });
        frame.stroke(
            &path,
            canvas::Stroke {
                width: layer.width.max(1) as f32 / pixels.scale,
                style: canvas::Style::Solid(layer.color),
                ..Default::default()
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(width: i32, segments: &[[f32; 4]]) -> LineLayer {
        LineLayer {
            segments: segments
                .iter()
                .map(|s| (Point::new(s[0], s[1]), Point::new(s[2], s[3])))
                .collect(),
            color: Color::WHITE,
            width,
        }
    }

    fn rects(layers: &[LineLayer], pixels: PixelGrid) -> Vec<PixelRect> {
        let (mut upright, mut level) = (Vec::new(), Vec::new());
        for (index, one) in layers.iter().enumerate() {
            assert!(to_pixels(index, one, pixels, &mut upright, &mut level).is_empty());
        }
        rectangles(upright, level, |layer| layers[layer].color.a <= FAINT)
    }

    /// Lines at any fractional position all get the same whole width.
    #[test]
    fn every_line_is_equally_wide_at_every_scale() {
        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            let pixels = PixelGrid {
                scale,
                origin: Point::new(226.4, 121.7),
            };
            let lines: Vec<[f32; 4]> = (0..40)
                .map(|i| [i as f32 * 23.37, 0.0, i as f32 * 23.37, 50.0])
                .collect();
            let out = rects(&[layer(1, &lines)], pixels);
            assert_eq!(out.len(), 40);
            for ((_, rect), line) in out.iter().zip(&lines) {
                assert_eq!(rect[2], 1);
                let centre = rect[0] as f32 + 0.5;
                let wanted = (line[0] + pixels.origin.x) * scale;
                assert!((centre - wanted).abs() <= 0.51, "{centre} {wanted}");
            }
        }
    }

    /// No pixel is painted twice, and none of the lines loses a pixel.
    #[test]
    fn crossings_are_painted_once() {
        let axes = layer(2, &[[20.0, 0.0, 20.0, 60.0], [0.0, 30.0, 60.0, 30.0]]);
        let major = layer(1, &[[20.0, 0.0, 20.0, 60.0], [40.0, 0.0, 40.0, 60.0], [0.0, 10.0, 60.0, 10.0]]);
        let minor = layer(1, &[[33.0, 0.0, 33.0, 60.0], [0.0, 17.0, 60.0, 17.0], [0.0, 45.0, 60.0, 45.0]]);
        let out = rects(&[axes, major, minor], PixelGrid::default());
        let mut painted = std::collections::HashMap::new();
        for (layer, [left, top, width, height]) in out {
            for x in left..left + width {
                for y in top..top + height {
                    assert_eq!(painted.insert((x, y), layer), None, "twice at {x},{y}");
                }
            }
        }
        let on = |x, y| painted.get(&(x, y)).copied();
        assert_eq!(on(19, 5), Some(0), "the axis covers the major line on it");
        assert_eq!(on(40, 30), Some(0), "the axis wins over a major line");
        assert_eq!(on(33, 10), Some(1), "a major line wins over a minor one");
        assert_eq!(on(33, 17), Some(2));
        assert_eq!(on(34, 17), Some(2));
        assert_eq!(on(35, 5), None);
        for y in 0..60 {
            assert!(on(33, y).is_some() && on(40, y).is_some());
        }
    }

    /// Lines too faint to show a crossing painted twice are not cut by each
    /// other, only by the stronger lines.
    #[test]
    fn faint_lines_are_cut_only_by_stronger_ones() {
        let net: Vec<[f32; 4]> = (0..20)
            .map(|i| i as f32 * 20.0 + 5.0)
            .flat_map(|at| [[at, 0.0, at, 400.0], [0.0, at, 400.0, at]])
            .collect();
        let major = || layer(1, &[[210.0, 0.0, 210.0, 400.0]]);
        let with_alpha = |a: f32| {
            let mut minor = layer(1, &net);
            minor.color.a = a;
            rects(&[major(), minor], PixelGrid::default()).len()
        };
        assert_eq!(with_alpha(FAINT), 1 + 20 + 20 * 2);
        assert_eq!(with_alpha(FAINT * 2.0), 1 + 20 + 20 * 22);
    }

    /// A line cut off by a wipeout or the limits does not cut lines beyond it.
    #[test]
    fn a_short_line_cuts_only_what_it_crosses() {
        let lines = layer(1, &[[10.0, 0.0, 10.0, 20.0], [0.0, 40.0, 60.0, 40.0]]);
        let out = rects(&[lines], PixelGrid::default());
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn slanted_lines_are_left_to_the_stroke() {
        let slanted = layer(1, &[[0.0, 0.0, 50.0, 30.0], [5.0, 5.0, 5.0, 5.0]]);
        let (mut upright, mut level) = (Vec::new(), Vec::new());
        let rest = to_pixels(0, &slanted, PixelGrid::default(), &mut upright, &mut level);
        assert_eq!(rest.len(), 1);
        assert!(upright.is_empty() && level.is_empty());
    }
}
