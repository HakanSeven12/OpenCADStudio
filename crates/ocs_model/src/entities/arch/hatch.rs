//! The hatches a display representation gives the parts of an object in plan.

use super::look::paint;
use super::Frame;
use crate::catalog::patterns::PatLineDef;
use crate::display::hatch_patterns;
use crate::entities::proxy_graphics::{Decoded, ProxyColor, ProxyFill, ProxyPolyline, ProxyStyle, LT_BYLAYER};
use document::classes::aec::{AecRecord, AecValue};
use document::types::Color;
use document::Document;
use glam::{DVec2, DVec3};
use std::sync::Arc;

/// Parallel lines, in the frame of the pattern.
#[derive(Clone, Debug, PartialEq)]
struct Family {
    angle: f64,
    at: DVec2,
    /// To the next line: along the lines, and across them.
    step: DVec2,
    /// Lengths drawn (0 for a dot) and left out (negative); none for a whole line.
    dashes: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Hatch {
    style: ProxyStyle,
    /// `None` for a solid fill.
    families: Option<Vec<Family>>,
    angle: f64,
    /// Laid out along the object, and not in the axes of the drawing.
    along: bool,
    offset: DVec2,
}

/// A hatch over a part of an object, in the drawing.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Fill {
    style: ProxyStyle,
    strokes: Vec<Arc<Vec<[f64; 3]>>>,
    triangles: Vec<[f64; 3]>,
}

/// Where more strokes than this are needed for one object, its hatch is too
/// dense to read and is left out.
// ponytail: a plain ceiling; draw it solid if a drawing ever needs one.
const MOST_STROKES: usize = 20_000;

impl Hatch {
    /// The hatch of a part of display properties. `None` for a pattern this
    /// program does not have.
    pub(super) fn read(document: &Document, part: &AecRecord) -> Option<Self> {
        // The values of the hatch follow the last version number, those of
        // the part itself.
        let own = part.fields.iter().rposition(|field| matches!(field.value, AecValue::Version(_)))? + 1;
        let values: Vec<&AecValue> = part.fields[own..].iter().map(|field| &field.value).collect();
        let [AecValue::Short(kind), AecValue::Text(name), AecValue::Real(scale), AecValue::Real(angle), AecValue::Bit(along), AecValue::Real(spacing), AecValue::Bit(double), rest @ ..] =
            values.as_slice()
        else {
            return None;
        };
        const USER: i16 = 0;
        const SOLID: i16 = 3;
        let families = match *kind {
            SOLID => None,
            USER => {
                let family = |angle| Family { angle, at: DVec2::ZERO, step: DVec2::new(0.0, *spacing), dashes: Vec::new() };
                let mut families = vec![family(0.0)];
                families.extend(double.then(|| family(std::f64::consts::FRAC_PI_2)));
                Some(families)
            }
            _ => {
                let pattern = hatch_patterns::find(name)?;
                let size = scale * hatch_patterns::unit_factor(name, document.header.measurement);
                (!pattern.pat_lines.is_empty())
                    .then(|| pattern.pat_lines.iter().map(|line| Family::of_pattern(line, size)).collect())
            }
        };
        let offset = match rest {
            [AecValue::Real(x), AecValue::Real(y), ..] => DVec2::new(*x, *y),
            _ => DVec2::ZERO,
        };
        let paint = paint(document, part);
        let layer = paint.layer.and_then(|name| document.layers.iter().position(|layer| layer.name == name));
        let named = |name: &str| !name.eq_ignore_ascii_case("ByLayer") && !name.eq_ignore_ascii_case("ByBlock");
        let linetype = part
            .reference("linetype")
            .and_then(|handle| document.line_types.iter().filter(|lt| named(&lt.name)).position(|lt| lt.handle == handle))
            .and_then(|index| u32::try_from(index).ok())
            .unwrap_or(LT_BYLAYER);
        let style = ProxyStyle {
            color: match paint.color {
                None | Some(Color::ByBlock | Color::None) => ProxyColor::ByBlock,
                Some(Color::ByLayer) => ProxyColor::ByLayer,
                Some(Color::Index(index)) => ProxyColor::Aci(index),
                Some(Color::Rgb { r, g, b }) => ProxyColor::Rgb(r, g, b),
            },
            layer: layer.and_then(|index| u32::try_from(index).ok()),
            lineweight: part.integer("line_weight").and_then(|w| i16::try_from(w).ok()).unwrap_or(-1),
            linetype,
        };
        Some(Self { style, families, angle: *angle, along: *along, offset })
    }

    /// The hatch within `rings`, outlines in the plane of `frame`.
    pub(super) fn fill(&self, frame: &Frame, rings: impl Iterator<Item = Vec<DVec2>>) -> Option<Fill> {
        let mut fill = Fill { style: self.style, strokes: Vec::new(), triangles: Vec::new() };
        // The axes the pattern is laid out in, seen in the plane.
        let level = !self.along && frame.z.z > 1.0 - 1e-9;
        let (turn, base) = if level {
            (-frame.x.y.atan2(frame.x.x), frame.local(DVec3::new(0.0, 0.0, frame.origin.z)).truncate())
        } else {
            (0.0, DVec2::ZERO)
        };
        let base = base + DVec2::from_angle(turn).rotate(self.offset);
        for ring in rings {
            let Some(families) = &self.families else {
                let ring = [ring.iter().map(|p| frame.at(*p)).collect::<Vec<_>>()];
                fill.triangles
                    .extend(ocs_geom::space::polygon::triangulate_rings(&ring, ocs_geom::geom2d::Tolerance::default()));
                continue;
            };
            for family in families {
                let strokes = family.strokes(&ring, base, turn + self.angle, MOST_STROKES - fill.strokes.len())?;
                fill.strokes.extend(strokes.into_iter().map(|s| Arc::new(s.map(|p| frame.at(p)).to_vec())));
            }
        }
        Some(fill)
    }
}

impl Family {
    fn of_pattern(line: &PatLineDef, size: f64) -> Self {
        let sized = |x: f32, y: f32| DVec2::new(f64::from(x), f64::from(y)) * size;
        Self {
            angle: f64::from(line.angle_deg).to_radians(),
            at: sized(line.x0, line.y0),
            step: sized(line.dx, line.dy),
            dashes: line.dashes.iter().map(|dash| f64::from(*dash) * size).collect(),
        }
    }

    /// The strokes within `ring` of the pattern that starts at `base` and is
    /// turned by `turn`. `None` for more than `most`.
    fn strokes(&self, ring: &[DVec2], base: DVec2, turn: f64, most: usize) -> Option<Vec<[DVec2; 2]>> {
        let start = base + DVec2::from_angle(turn).rotate(self.at);
        let way = DVec2::from_angle(turn + self.angle);
        let across = way.perp();
        // Seen along the lines.
        let ring: Vec<DVec2> = ring.iter().map(|p| *p - start).map(|p| DVec2::new(p.dot(way), p.dot(across))).collect();
        let (low, high) = ring.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| (l.min(p.y), h.max(p.y)));
        let (first, last) = (low / self.step.y, high / self.step.y);
        let (first, last) = (first.min(last).ceil(), first.max(last).floor());
        // Not a number either, where the lines have no distance.
        if !(last - first < most as f64) {
            return None;
        }
        let period: f64 = self.dashes.iter().map(|dash| dash.abs()).sum();
        let mut strokes = Vec::new();
        for k in 0..=(last - first).max(-1.0) as i64 {
            let line = self.step * (first + k as f64);
            let mut stroke = |from: f64, to: f64| {
                strokes.push([from, to].map(|x| start + way * x + across * line.y));
            };
            let mut crossings: Vec<f64> = (0..ring.len())
                .map(|i| (ring[i], ring[(i + 1) % ring.len()]))
                .filter(|(a, b)| (a.y < line.y) != (b.y < line.y))
                .map(|(a, b)| a.x + (b.x - a.x) * (line.y - a.y) / (b.y - a.y))
                .collect();
            crossings.sort_by(f64::total_cmp);
            for span in crossings.chunks_exact(2) {
                let [from, to] = [span[0], span[1]];
                if !(period > 0.0) {
                    stroke(from, to);
                    continue;
                }
                if (to - from) / period * self.dashes.len() as f64 > most as f64 {
                    return None;
                }
                let mut at = line.x + ((from - line.x) / period).floor() * period;
                while at < to {
                    for dash in &self.dashes {
                        // A dot is a stroke too short to see its length.
                        let drawn = if *dash == 0.0 { period * 1e-3 } else { *dash };
                        let (a, b) = (at.max(from), (at + drawn).min(to));
                        if drawn > 0.0 && a < b {
                            stroke(a, b);
                        }
                        at += dash.abs();
                    }
                }
            }
            if strokes.len() > most {
                return None;
            }
        }
        Some(strokes)
    }
}

impl Fill {
    pub(super) fn draw(self, out: &mut Decoded) {
        let style = self.style;
        out.polylines.extend(self.strokes.into_iter().map(|points| ProxyPolyline { points, style }));
        if !self.triangles.is_empty() {
            out.fills.push(ProxyFill { tris: self.triangles, style });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first lines a drawing holds in its own picture of a wall hatched
    /// with ANSI33 at 0.05, 0.6 thick, from (14.4, 29.38) up to an opening:
    /// laid out from the origin of the drawing, not along the wall.
    #[test]
    fn a_hatch_runs_as_the_saved_picture_of_a_wall_shows() {
        let pattern = hatch_patterns::find("ANSI33").expect("a bundled pattern");
        let hatch = Hatch {
            style: ProxyStyle::default(),
            families: Some(pattern.pat_lines.iter().map(|line| Family::of_pattern(line, 0.05)).collect()),
            angle: 0.0,
            along: false,
            offset: DVec2::ZERO,
        };
        let frame = Frame { origin: DVec3::new(14.4, 29.38, 0.0), x: DVec3::Y, y: -DVec3::X, z: DVec3::Z };
        let ring = [[0.0, 0.0], [1.48, 0.0], [1.48, -0.6], [0.0, -0.6]].map(DVec2::from).to_vec();
        let fill = hatch.fill(&frame, std::iter::once(ring)).expect("a hatch");
        for (from, to) in [
            // Whole lines, then dashes.
            ([14.4, 30.5645], [14.6955, 30.86]),
            ([14.4, 30.1154], [15.0, 30.7154]),
            ([14.4, 29.6664], [15.0, 30.2664]),
            ([14.4, 30.789], [14.4245, 30.8135]),
            ([14.5368, 30.4767], [14.649, 30.589]),
            ([14.9858, 30.0277], [15.0, 30.0419]),
        ] {
            let near = |p: [f64; 3], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) < 2e-4;
            assert!(fill.strokes.iter().any(|s| near(s[0], from) && near(s[1], to)), "{from:?} {to:?}");
        }
    }
}
