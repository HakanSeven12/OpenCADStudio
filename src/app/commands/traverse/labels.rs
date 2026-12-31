//! The Traverse Editor's temporary labels: each side's bearing and length,
//! the angles turned at the stations and the mark of the current row.

use super::*;
use document::types::Color;

const GREY: Color = Color::Rgb { r: 204, g: 204, b: 204 };

/// A side to label: its solved row, its kind and its length.
struct Leg {
    solved: trv::Solved,
    side: Side,
    length: f64,
}

/// The sides of the traverse and its initial back sight (a point and the
/// direction from it).
fn legs_and_backsight(t: &TraverseEditor) -> (Vec<Leg>, Option<([f64; 2], f64)>) {
    let mut legs = Vec::new();
    let mut backsight: Option<([f64; 2], f64)> = None;
    for (row, r) in t.rows.iter().zip(&t.solved) {
        let Some(Ok(s)) = r else { continue };
        if row.side == Side::Point {
            // Measured: only a Point row with a backsight angle typed
            // has the "Initial Backsight" label.
            if backsight.is_none() && legs.is_empty() && !row.angle.trim().is_empty() {
                backsight = Some((s.end, s.direction));
            }
        } else {
            legs.push(Leg {
                solved: s.clone(),
                side: row.side,
                length: (s.end[0] - s.start[0]).hypot(s.end[1] - s.start[1]).max(1e-9),
            });
        }
    }
    (legs, backsight)
}

/// How wide `text` draws in `font` at height 1; nothing when it has no ink.
fn text_width(font: &str, text: &str) -> Option<f64> {
    crate::entities::text_support::text_local_bounds(font, text, 1.0, 1.0, 0.0).map(|b| f64::from(b.ink_max[0] - b.ink_min[0].min(0.0)))
}

/// What the labels are drawn with.
struct LabelPen {
    /// The text style of the side labels and the font it names.
    label_style: String,
    font: String,
    /// The same of the turned angles.
    angle_style: String,
    angle_font: String,
    annotation_scale: f64,
    /// World units per screen (physical) pixel: the sizes measured in pixels
    /// are the screen's own.
    wpp: f64,
    /// Each label is sized for its own side, not for the mean one.
    auto_scale: bool,
    mean: f64,
}

impl LabelPen {
    /// A side label `value` at `at` along `dir`, above the side or below it.
    fn side_text(&self, value: String, at: [f64; 2], dir: f64, h: f64, above: bool) -> EntityType {
        // Readable: never upside down.
        let mut a = dir;
        if a.cos() < -1e-9 || (a.cos().abs() <= 1e-9 && a.sin() < 0.0) {
            a += std::f64::consts::PI;
        }
        // Measured: a label's middle 0.855 of its height above the
        // side, 0.83 below (about a third of a capital's gap).
        let off = if above { 0.855 * h } else { -0.83 * h };
        let p = [at[0] - off * a.sin(), at[1] + off * a.cos()];
        let mut t = document::entities::Text::new();
        t.value = value;
        t.style = self.label_style.clone();
        t.height = h;
        t.rotation = a;
        t.horizontal_alignment = document::entities::TextHorizontalAlignment::Center;
        t.vertical_alignment = document::entities::TextVerticalAlignment::Middle;
        t.insertion_point = Vector3::new(p[0], p[1], 0.0);
        t.alignment_point = Some(Vector3::new(p[0], p[1], 0.0));
        EntityType::Text(Box::new(t))
    }

    /// A label pair is as tall as makes its longer text a quarter of the
    /// side long (measured: "100.030", "N 00°00'10\" E", "40.000",
    /// "30.000" and "N 45°00'00\" E" each span 25% of their side),
    /// in the labels' own font.
    fn height(&self, len: f64, texts: &[&str]) -> f64 {
        let wide = texts
            .iter()
            .filter_map(|t| text_width(&self.font, t))
            .fold(0.0_f64, f64::max);
        if wide > 1e-9 { 0.25 * len / wide } else { 0.05 * len }
    }

    /// The bearing and length of each side, and the initial back sight.
    fn side_labels(&self, legs: &[Leg], backsight: Option<([f64; 2], f64)>, ents: &mut Vec<EntityType>) {
        for Leg { solved: s, side, length } in legs {
            // Measured: a Radial Arc is labelled along its radius (the
            // radial direction and the radius), the others along the
            // side or chord.
            let (a, b, len) = match (side, s.center) {
                (Side::RadialArc, Some(c)) => (s.start, c, s.radius.abs()),
                _ => (s.start, s.end, *length),
            };
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let d = (b[1] - a[1]).atan2(b[0] - a[0]);
            let bearing = trv::bearing_label(d);
            let distance = format!("{len:.3}");
            let h = self.height(if self.auto_scale { len } else { self.mean }, &[&bearing, &distance]);
            ents.push(self.side_text(bearing, mid, d, h, true));
            ents.push(self.side_text(distance, mid, d, h, false));
        }
        if let Some((p, dir)) = backsight {
            // Measured: halfway along a line as long as the first side, on
            // the distance's side, as tall as a bearing label of that side.
            let first = legs.first().map_or(self.mean, |l| l.length).max(1e-6);
            let h = self.height(first, &["N 00°00'00\" E"]);
            let at = [p[0] + 0.5 * first * dir.cos(), p[1] + 0.5 * first * dir.sin()];
            ents.push(self.side_text(crate::t!("Initial Backsight").into_owned(), at, dir, h, false));
        }
    }

    /// The angle turned at each station (measured): a grey (204) arc
    /// about the station from the back sight clockwise to the side (a
    /// Radial Arc's radial direction), broken for its text in simplex,
    /// an eighth of the arc's radius, level at the arc's middle
    /// ("89°59'50\""), with a filled arrowhead onto each line.
    fn angle_labels(&self, t: &TraverseEditor, ents: &mut Vec<EntityType>) {
        let paper = self.annotation_scale;
        let norm = |a: f64| a.rem_euclid(std::f64::consts::TAU);
        let mut back: Option<f64> = None;
        for (k, (row, r)) in t.rows.iter().zip(&t.solved).enumerate() {
            let Some(Ok(s)) = r else { continue };
            let chord = (s.end[0] - s.start[0]).hypot(s.end[1] - s.start[1]);
            if row.side == Side::Point {
                back = (!row.angle.trim().is_empty()).then_some(s.direction);
                continue;
            }
            let forward = match (row.side, s.center) {
                (Side::RadialArc, Some(c)) => (c[1] - s.start[1]).atan2(c[0] - s.start[0]),
                _ => s.direction,
            };
            if let Some(b) = back {
                let turned = norm(b - forward);
                // Measured: half a paper unit at the annotation scale
                // (0.25 / 0.5 / 2.5 m at 1:500 / 1:1000 / 1:5000, the
                // same at any zoom), at most a quarter of the side
                // turned onto, a Radial Arc's radius (24.8 for a 100
                // side, 2.5 for a 10 side at 1:100000; feet at
                // 1" = 40': 20, 10 after a 40 side, 7.5 for a radius 30).
                let onto = match (row.side, s.center) {
                    (Side::RadialArc, Some(_)) => s.radius.abs(),
                    _ => chord,
                };
                // Measured: a side shot's arc is a fifth of that (0.5 m
                // at 1:5000, 1.0 for a 20 side at 1:100000).
                let shot = row.side == Side::SideShot;
                let r = if shot { (0.1 * paper).min(0.05 * onto) } else { (0.5 * paper).min(0.25 * onto) };
                if turned > 1e-9 && r > 1e-9 {
                    let angle = TurnedAngle::new(self, s.start, b, turned, r);
                    if shot {
                        let core = if k == t.selected {
                            Color::Rgb { r: 127, g: 255, b: 127 }
                        } else {
                            GREY
                        };
                        angle.side_shot(core, ents);
                    } else {
                        angle.side(ents);
                    }
                }
            }
            if row.side == Side::SideShot {
                continue;
            }
            back = Some(match (row.side, s.center) {
                (Side::RadialArc, Some(c)) => (c[1] - s.end[1]).atan2(c[0] - s.end[0]),
                (Side::ChordArc, _) if trv::number(&row.radius).is_some_and(|v| v < 0.0) => s.direction,
                _ => norm(s.direction + std::f64::consts::PI),
            });
        }
    }

    /// Measured: a label or angle text under 3.05 pixels high
    /// shows as a filled bar as long and as tall as its text (2 and 3
    /// pixels: solid rows; 3.1 and up: strokes with gaps); it is drawn
    /// again at each zoom.
    fn small_text_as_bars(&self, ents: &mut [EntityType]) {
        let wpp = self.wpp;
        if wpp <= 0.0 {
            return;
        }
        for e in ents.iter_mut() {
            let EntityType::Text(tx) = e else { continue };
            if tx.height / wpp >= 3.05 {
                continue;
            }
            let f = if tx.style == self.angle_style { &self.angle_font } else { &self.font };
            let w = text_width(f, &tx.value).unwrap_or(0.6 * tx.value.chars().count() as f64)
                * tx.height;
            let c = tx.alignment_point.unwrap_or(tx.insertion_point);
            let (dx, dy) = (0.5 * w * tx.rotation.cos(), 0.5 * w * tx.rotation.sin());
            let mut p = document::entities::LwPolyline::new();
            p.vertices = vec![
                document::entities::LwVertex::new(Vector2::new(c.x - dx, c.y - dy)),
                document::entities::LwVertex::new(Vector2::new(c.x + dx, c.y + dy)),
            ];
            // At least two pixels (measured: a text 1.5 or 2 pixels high
            // fills two rows); the band draws one pixel wider than its
            // width.
            p.constant_width = tx.height.max(2.0 * wpp) - wpp;
            p.common.color = tx.common.color;
            *e = EntityType::LwPolyline(p);
        }
    }

    /// Zoom Current Row marks the row (measured): its side in blue and a
    /// yellow instrument stand on its occupied point, 6 paper units tall.
    fn row_mark(&self, s: &trv::Solved, kind: Option<Side>, screen: &Screen, ents: &mut Vec<EntityType>) {
        // Measured: the line marked is the one labelled: a Radial Arc's
        // radius (start to centre), a Chord Arc's chord, a side.
        // A Radial Arc marks both its radii (measured: start to centre
        // and centre to end).
        let path: Vec<[f64; 2]> = match (kind, s.center) {
            (Some(Side::RadialArc), Some(c)) => vec![s.start, c, s.end],
            _ => vec![s.start, s.end],
        };
        if matches!(kind, Some(Side::RadialArc | Side::ChordArc)) {
            // Measured: the labelled chord (a Radial Arc's first radius)
            // glows like a side but has a gap each side of its label
            // pair: the line runs on under the labels (as wide as the
            // wider label, a quarter of the base length) and stops from
            // half that width to the full width out from the middle.
            let (a, b) = (path[0], path[1]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            let w = 0.25 * if self.auto_scale { len } else { self.mean };
            let at = |u: f64| [a[0] + (b[0] - a[0]) * u / len.max(1e-12), a[1] + (b[1] - a[1]) * u / len.max(1e-12)];
            let m = len / 2.0;
            for (u, v) in [(0.0, m - w), (m - w / 2.0, m + w / 2.0), (m + w, len)] {
                let (u, v) = (u.max(0.0), v.min(len));
                if v - u > 1e-9 {
                    self.glow(&[at(u), at(v)], 0.0, screen, ents);
                }
            }
            if path.len() > 2 {
                self.glow(&path[1..], 0.0, screen, ents);
            }
        } else {
            self.glow(&path, s.bulge, screen, ents);
        }
        let h = 6.0 * self.annotation_scale;
        let [x, y] = s.start;
        ents.push(line([x - 0.29 * h, y], [x, y + h]));
        ents.push(line([x + 0.29 * h, y], [x, y + h]));
        ents.push(line([x - 0.435 * h, y + h], [x + 0.435 * h, y + h]));
    }

    /// A white line in a blue glow (measured: about three pixels each side,
    /// fading out) along `path` (vertices as given).
    fn glow(&self, path: &[[f64; 2]], bulge: f64, screen: &Screen, ents: &mut Vec<EntityType>) {
        let wpp = self.wpp;
        let shift = if bulge == 0.0 { screen.align(path, wpp) } else { [0.0; 2] };
        let layers: &[(f64, [u8; 3])] = if wpp > 0.0 {
            &[(7.0, [35, 50, 74]), (5.0, [39, 69, 124]), (3.0, [61, 95, 160]), (1.0, [255, 255, 255])]
        } else {
            &[(0.0, [255, 255, 255])]
        };
        for (width_px, c) in layers {
            let mut p = document::entities::LwPolyline::new();
            p.vertices = path
                .iter()
                .map(|q| {
                    let mut v = document::entities::LwVertex::new(Vector2::new(q[0] + shift[0], q[1] + shift[1]));
                    v.bulge = bulge;
                    v
                })
                .collect();
            // A world-wide band draws one pixel wider than its width
            // (the core is a band one pixel wide).
            p.constant_width = ((width_px - 1.0) * wpp).max(1e-3 * wpp);
            p.common.color = rgb(*c);
            ents.push(EntityType::LwPolyline(p));
        }
    }
}

/// The angle turned at a station: an arc of `radius` about `start` from the
/// back sight clockwise by `turned`, with its text.
struct TurnedAngle<'a> {
    pen: &'a LabelPen,
    start: [f64; 2],
    back: f64,
    turned: f64,
    radius: f64,
    label: String,
    /// The text's width.
    wide: f64,
}

impl<'a> TurnedAngle<'a> {
    fn new(pen: &'a LabelPen, start: [f64; 2], back: f64, turned: f64, radius: f64) -> Self {
        let total = (turned.to_degrees() * 3600.0).round() as i64;
        let label = format!("{}°{}'{}\"", total / 3600, total / 60 % 60, total % 60);
        let wide = text_width(&pen.angle_font, &label).unwrap_or(0.6 * label.chars().count() as f64) * (radius / 8.0);
        Self { pen, start, back, turned, radius, label, wide }
    }

    fn text_height(&self) -> f64 {
        self.radius / 8.0
    }

    /// The point of the arc in direction `a`.
    fn at(&self, a: f64) -> [f64; 2] {
        [self.start[0] + self.radius * a.cos(), self.start[1] + self.radius * a.sin()]
    }

    fn arc(&self, from: f64, to: f64) -> Vec<[f64; 2]> {
        let n = (((to - from).abs() / 0.05).ceil() as usize).max(2);
        (0..=n).map(|k| self.at(from + (to - from) * k as f64 / n as f64)).collect()
    }

    fn poly(&self, pts: &[[f64; 2]], color: Color, width: f64) -> EntityType {
        let mut p = document::entities::LwPolyline::new();
        p.vertices = pts.iter().map(|q| document::entities::LwVertex::new(Vector2::new(q[0], q[1]))).collect();
        // A world-wide band draws one pixel wider than its
        // width (half a pixel of edge each side); a line
        // is a band one pixel wide (a plain line draws a
        // logical pixel, wider than one on screen).
        p.constant_width = (width - self.pen.wpp).max(1e-3 * self.pen.wpp);
        p.common.color = color;
        EntityType::LwPolyline(p)
    }

    fn text(&self, value: String, q: [f64; 2], left: bool, color: Color) -> EntityType {
        let mut tx = document::entities::Text::new();
        tx.value = value;
        tx.style = self.pen.angle_style.clone();
        tx.common.color = color;
        tx.height = self.text_height();
        tx.horizontal_alignment = if left {
            document::entities::TextHorizontalAlignment::Left
        } else {
            document::entities::TextHorizontalAlignment::Center
        };
        tx.vertical_alignment = document::entities::TextVerticalAlignment::Middle;
        tx.insertion_point = Vector3::new(q[0], q[1], 0.0);
        tx.alignment_point = Some(Vector3::new(q[0], q[1], 0.0));
        EntityType::Text(Box::new(tx))
    }

    /// The angle onto a side.
    fn side(&self, ents: &mut Vec<EntityType>) {
        let (r, th, wide, turned, wpp) = (self.radius, self.text_height(), self.wide, self.turned, self.pen.wpp);
        let (b, mid, e) = (self.back, self.back - turned / 2.0, self.back - turned);
        let gap = ((wide / 2.0 + 0.3 * th) / r).min(turned / 2.0);
        // Measured: the arrowheads (0.175 and 0.065 of the
        // radius) end the arc; a tiny one still shows as a
        // small block of about 3 x 2 pixels.
        let len = (1.4 * th).max(3.0 * wpp);
        let half = (0.26 * th).max(wpp);
        ents.push(self.poly(&self.arc(b - len / r, mid + gap), GREY, 0.0));
        ents.push(self.poly(&self.arc(mid - gap, e + len / r), GREY, 0.0));
        for (a, sign) in [(b, 1.0), (e, -1.0)] {
            ents.push(arrow(self.at(a), self.at(a - sign * len / r), half, GREY));
        }
        ents.push(self.text(self.label.clone(), self.at(mid), false, GREY));
    }

    /// A side shot's angle (measured, a 0.5 m radius at
    /// 1:5000): a grey core in a blue glow three pixels
    /// wide, dark blue arrowheads 0.40 x 0.14 of the
    /// radius. Arrows go outside an arc shorter than two
    /// of them; the text goes outside, on a level hook
    /// 0.47 r long beyond an arc extension 0.47 r long,
    /// unless it fits with its arrows and that extension
    /// (then inside on the arc, the arrows outside when
    /// they do not fit as well, with no arc between).
    /// Thresholds fitted to 10..270 degrees at one size.
    fn side_shot(&self, core: Color, ents: &mut Vec<EntityType>) {
        let (r, th, wide, turned, wpp) = (self.radius, self.text_height(), self.wide, self.turned, self.pen.wpp);
        let (b, mid, e) = (self.back, self.back - turned / 2.0, self.back - turned);
        let fill = Color::Rgb { r: 40, g: 74, b: 140 };
        let (a, half, ext, hook) = (0.40 * r, 0.05 * r, 0.47 * r, 0.47 * r);
        let l = turned * r;
        let both = l >= wide + 2.0 * a + 2.0 * ext;
        let text_in = l >= wide + 2.0 * a + ext;
        let arrows_in = both || (!text_in && l >= 2.0 * a);
        let mut paths: Vec<Vec<[f64; 2]>> = Vec::new();
        let mut heads = Vec::new();
        if arrows_in {
            if both {
                let gap = ((wide / 2.0 + 0.3 * th) / r).min(turned / 2.0);
                paths.push(self.arc(b - a / r, mid + gap));
                paths.push(self.arc(mid - gap, e + a / r));
            } else {
                paths.push(self.arc(b - a / r, e + a / r));
            }
            heads.push((self.at(b), self.at(b - a / r)));
            heads.push((self.at(e), self.at(e + a / r)));
        } else {
            paths.push(self.arc(b + (a + ext) / r, b + a / r));
            heads.push((self.at(b), self.at(b + a / r)));
            heads.push((self.at(e), self.at(e - a / r)));
        }
        let mut texts = Vec::new();
        if both || text_in {
            if !arrows_in {
                paths.push(self.arc(e - a / r, e - (a + ext) / r));
            }
            texts.push((self.at(mid), false));
        } else {
            let from = if arrows_in { e } else { e - a / r };
            let to = from - ext / r;
            let mut p = self.arc(from, to);
            let q = self.at(to);
            p.push([q[0] + hook, q[1]]);
            paths.push(p);
            texts.push(([q[0] + hook + 0.2 * r, q[1]], true));
        }
        // Measured: the arc's glow is brighter next to the
        // line (44, 96, 198) than the hook's (41, 78, 150).
        let hooked = !(both || text_in);
        if wpp > 0.0 {
            for (n, p) in paths.iter().enumerate() {
                let inner = if hooked && n + 1 == paths.len() { [41, 78, 150] } else { [44, 96, 198] };
                for (px, c) in [(7.0, [35, 50, 73]), (5.0, [39, 69, 124]), (3.0, inner)] {
                    ents.push(self.poly(p, Color::Rgb { r: c[0], g: c[1], b: c[2] }, px * wpp));
                }
            }
        }
        for p in &paths {
            ents.push(self.poly(p, core, 0.0));
        }
        // Measured: the line runs on through the second
        // arrowhead to its tip, with its bright glow.
        for (n, (tip, base)) in heads.into_iter().enumerate() {
            ents.push(arrow(tip, base, half, fill));
            if n == 1 {
                if wpp > 0.0 {
                    ents.push(self.poly(&[base, tip], Color::Rgb { r: 44, g: 96, b: 198 }, 3.0 * wpp));
                }
                ents.push(self.poly(&[base, tip], core, 0.0));
            }
        }
        for (q, left) in texts {
            if wpp > 0.0 {
                for (px, c) in [(2.0, [38, 64, 112]), (1.0, [46, 106, 223])] {
                    let c = Color::Rgb { r: c[0], g: c[1], b: c[2] };
                    for d in 0..8 {
                        let an = f64::from(d) * std::f64::consts::FRAC_PI_4;
                        let o = [q[0] + px * wpp * an.cos(), q[1] + px * wpp * an.sin()];
                        ents.push(self.text(self.label.clone(), o, left, c));
                    }
                }
            }
            ents.push(self.text(self.label.clone(), q, left, core));
        }
    }
}

/// A filled arrowhead from its base to its tip.
fn arrow(tip: [f64; 2], base: [f64; 2], half: f64, color: Color) -> EntityType {
    let mut p = document::entities::LwPolyline::new();
    let mut v = document::entities::LwVertex::new(Vector2::new(base[0], base[1]));
    v.start_width = 2.0 * half;
    v.end_width = 0.0;
    p.vertices = vec![v, document::entities::LwVertex::new(Vector2::new(tip[0], tip[1]))];
    p.common.color = color;
    EntityType::LwPolyline(p)
}

/// Where the drawing's view stands on the screen.
struct Screen {
    /// The view's middle in physical pixels.
    middle: [f64; 2],
    /// The point of the drawing shown there.
    target: [f64; 2],
}

impl Screen {
    fn of(scene: &crate::scene::Scene) -> Self {
        let size = scene.selection.borrow().view.vp_size;
        let target = scene.view_state.camera.borrow().target;
        let k = f64::from(crate::scene::view::device_scale());
        let (ox, oy) = crate::scene::view::canvas_origin_px();
        Self {
            middle: [f64::from(ox) + f64::from(size.0) / 2.0 * k, f64::from(oy) + f64::from(size.1) / 2.0 * k],
            target: [target.x, target.y],
        }
    }

    /// Measured: a level or upright glow has its white core on one
    /// whole screen pixel; it is moved by less than half a pixel onto
    /// the nearest pixel centre (drawn again when the view pans).
    fn align(&self, path: &[[f64; 2]], wpp: f64) -> [f64; 2] {
        let ([a, b], true) = ([path[0], path[path.len() - 1]], path.len() == 2 && wpp > 0.0) else { return [0.0; 2] };
        let x = self.middle[0] + (a[0] - self.target[0]) / wpp;
        let y = self.middle[1] - (a[1] - self.target[1]) / wpp;
        let to_centre = |v: f64| v.floor() + 0.5 - v;
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        if dy.abs() <= 1e-6 * dx.abs() {
            [0.0, -to_centre(y) * wpp]
        } else if dx.abs() <= 1e-6 * dy.abs() {
            [to_centre(x) * wpp, 0.0]
        } else {
            [0.0; 2]
        }
    }
}

fn rgb(c: [u8; 3]) -> Color {
    Color::Rgb { r: c[0], g: c[1], b: c[2] }
}

/// A line of the yellow instrument stand.
fn line(a: [f64; 2], b: [f64; 2]) -> EntityType {
    let mut l = document::entities::Line::from_points(Vector3::new(a[0], a[1], 0.0), Vector3::new(b[0], b[1], 0.0));
    l.common.color = rgb([229, 229, 6]);
    EntityType::Line(l)
}

impl OpenCADStudio {
    /// The temporary labels: each side's bearing and length along it, and
    /// the initial back sight.
    pub(super) fn traverse_labels(&mut self) {
        let i = self.active_tab;
        self.palettes.traverse_labels_target = None;
        let (legs, backsight) = legs_and_backsight(&self.palettes.traverse);
        if legs.is_empty() && backsight.is_none() {
            let ents = self.traverse_adjust_preview_entities();
            let wires = self.tabs[i].scene.wires_for_entities(&ents);
            self.tabs[i].scene.set_temp_graphics(wires);
            return;
        }
        let pen = self.traverse_label_pen(i, &legs);
        let t = &self.palettes.traverse;
        let mut ents = Vec::new();
        pen.side_labels(&legs, backsight, &mut ents);
        pen.angle_labels(t, &mut ents);
        let current = (t.zoom == ZoomMode::CurrentRow).then(|| t.solved.get(t.selected).and_then(|r| r.as_ref()).and_then(|r| r.as_ref().ok())).flatten();
        if let Some(s) = current {
            let screen = Screen::of(&self.tabs[i].scene);
            pen.row_mark(s, t.rows.get(t.selected).map(|r| r.side), &screen, &mut ents);
            self.palettes.traverse_labels_target = Some(screen.target);
        }
        self.palettes.traverse_labels_wpp = pen.wpp;
        pen.small_text_as_bars(&mut ents);
        ents.extend(self.traverse_adjust_preview_entities());
        let wires = self.tabs[i].scene.wires_for_entities(&ents);
        self.tabs[i].scene.set_temp_graphics(wires);
    }

    fn traverse_label_pen(&mut self, i: usize, legs: &[Leg]) -> LabelPen {
        let doc = &mut self.tabs[i].scene.session.document;
        // Measured: the side labels are in Arial and the turned angles in
        // simplex whatever the drawing's Standard is (stroke-font Standard:
        // labels still Arial).
        let label_style = font_text_style(doc, "arial.ttf", "Arial").map_or_else(|| "Standard".to_string(), |f| f.0);
        let angle_style = font_text_style(doc, "simplex.shx", "Simplex").map_or_else(|| "Standard".to_string(), |f| f.0);
        let font = crate::entities::text_support::resolve_text_style(&label_style, doc).font_name;
        let angle_font = crate::entities::text_support::resolve_text_style(&angle_style, doc).font_name;
        let scene = &self.tabs[i].scene;
        LabelPen {
            label_style,
            font,
            angle_style,
            angle_font,
            annotation_scale: f64::from(scene.display_settings.annotation_scale),
            wpp: scene.camera_world_per_pixel().unwrap_or(0.0) / f64::from(crate::ui::icons::pixel_scale()),
            auto_scale: self.palettes.traverse.settings.label_auto_scale,
            mean: legs.iter().map(|l| l.length).sum::<f64>() / legs.len().max(1) as f64,
        }
    }
}
