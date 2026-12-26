//! A single line of text, as a TEXT or an attribute holds it: the characters
//! its value spells and the lines along them, how far both reach, and where a
//! justification puts them.
//!
//! The line is measured upright from the pen's start; a slant or a mirrored
//! text only changes how it is drawn. (Every rule here was measured, in both
//! kinds of fonts.)

use std::f64::consts::PI;
use std::ops::Range;

use document::types::Vector3;

use super::mtext_run::{char_cells, measure, FontKind, RunFormat};
use super::text_support::{as_typed, ResolvedTextStyle};
use crate::display::render_entity::{ocs_text_plane, GlyphRun, TextStroke};
use crate::text::lff::{self, Deco};
use crate::text::signs::{Sign, Signs};
use crate::text::ttf_glyph::{CAP_UNITS, LRM};

/// How far before its letters a stroke font draws the lines along them, in
/// text heights.
const LINE_LEAD: f32 = 0.15;

/// A line of text laid out in one font.
pub struct SingleLine {
    /// The characters it draws.
    pub text: String,
    /// The pen's way through it.
    pub advance: f32,
    /// Where each line along the letters starts and ends, and how high it runs.
    lines: Vec<([f32; 2], f32)>,
    /// What it draws: left, bottom, right and top. The lines along a TrueType
    /// text do not count.
    pub ink: [f32; 4],
    /// What a justification goes by, the same way.
    bounds: [f32; 4],
    height: f32,
    descent: f32,
}

impl SingleLine {
    /// `value` in letters `height` high, `width` times as wide as `font` has
    /// them.
    pub fn new(value: &str, font: &str, height: f32, width: f32) -> Self {
        let format = RunFormat::upright(font, height, width);
        let truetype = format.kind == FontKind::TrueType;
        let (text, lines) = read(value, |ch| match ch {
            // A control character is a character the font lacks.
            ch if !ch.is_control() || format.face.own_glyph(ch).is_some() => Some(ch),
            _ => (!truetype).then_some('?'),
        });
        let room = measure(&format, &text);
        let [across, up] = format.scales();
        let lines: Vec<_> = if lines.is_empty() {
            Vec::new()
        } else {
            let cells = char_cells(&format, &text);
            let rows = format.face.decoration_rows();
            let lead = if truetype {
                0.0
            } else {
                LINE_LEAD * CAP_UNITS * across
            };
            let reach = |chars: Range<usize>| {
                let [from, to] = span(cells.get(chars)?)?;
                Some([from - lead, to - lead])
            };
            let line = |(deco, chars)| Some((reach(chars)?, rows[deco as usize] * up));
            lines.into_iter().filter_map(line).collect()
        };

        let pen = [0.0, 0.0, room.advance, 0.0];
        let mut ink = pen;
        if room.inked {
            ink = [room.sides[0], room.ink[0], room.sides[1], room.ink[1]];
        }
        if !truetype {
            for &([from, to], y) in &lines {
                ink = joined(ink, [from, y, to, y]);
            }
        }
        Self {
            ink,
            // In a stroke font the blanks a line ends with keep their room, and
            // those it opens with do not.
            bounds: if truetype || text.ends_with(' ') {
                joined(ink, pen)
            } else {
                ink
            },
            text,
            advance: room.advance,
            lines,
            height,
            descent: height * format.face.descent_ratio(),
        }
    }

    /// The point of the line that a justification (groups 72 and 73) puts on
    /// the alignment point.
    pub fn anchor(&self, [horizontal, vertical]: [i16; 2]) -> [f32; 2] {
        let [left, bottom, right, top] = self.bounds;
        let middle = (left + right) * 0.5;
        let y = match vertical {
            1 => -self.descent,
            2 => self.height * 0.5,
            3 => self.height,
            _ => 0.0,
        };
        match horizontal {
            1 => [middle, y],
            2 => [right, y],
            // Aligned and Fit run from the insertion point to this one.
            3 | 5 => [right, 0.0],
            4 => [middle, (bottom + top) * 0.5],
            _ => [0.0, y],
        }
    }
}

/// The characters `value` spells, each as `shown` has it, and the ones that
/// each line along them covers.
fn read(value: &str, shown: impl Fn(char) -> Option<char>) -> (String, Vec<(Deco, Range<usize>)>) {
    let mut text = String::with_capacity(value.len());
    let mut lines: Vec<(Deco, Range<usize>)> = Vec::new();
    let mut open: [Option<usize>; 3] = [None; 3];
    let mut count = 0;
    for sign in Signs(value) {
        match sign {
            Sign::Char(ch) => {
                let Some(ch) = shown(ch) else { continue };
                text.push(ch);
                // A direction mark has no cell.
                count += usize::from(ch != LRM);
            }
            Sign::Line(deco) => match open[deco as usize].take() {
                Some(from) => lines.push((deco, from..count)),
                None => open[deco as usize] = Some(count),
            },
        }
    }
    for deco in [Deco::Under, Deco::Over, Deco::Strike] {
        lines.extend(open[deco as usize].map(|from| (deco, from..count)));
    }
    lines.retain(|(_, chars)| !chars.is_empty());
    (text, lines)
}

fn span(cells: &[[f32; 2]]) -> Option<[f32; 2]> {
    let ends = |[from, to]: [f32; 2], cell: &[f32; 2]| [from.min(cell[0]), to.max(cell[1])];
    let first = *cells.first()?;
    Some(cells.iter().fold(first, ends))
}

fn joined(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

/// Whether a line is drawn backward (mirrored end for end) and whether upside
/// down (over its baseline): as its own `flags` (group 71) or its style say.
pub fn turned_over(style: &ResolvedTextStyle, flags: i16) -> (bool, bool) {
    (
        style.is_backward || flags & 2 != 0,
        style.is_upside_down || flags & 4 != 0,
    )
}

/// What a TEXT or an attribute says of its line.
#[derive(Clone, Copy)]
pub struct LineSpec<'a> {
    pub value: &'a str,
    pub insertion: Vector3,
    pub alignment: Vector3,
    pub height: f64,
    pub rotation: f64,
    pub width_factor: f64,
    pub oblique: f64,
    /// Group 71: backward (2) and upside down (4).
    pub flags: i16,
    /// Groups 72 and 73.
    pub justification: [i16; 2],
}

/// A line of text laid out where its entity puts it.
pub struct PlacedLine {
    pub line: SingleLine,
    /// Where its pen starts, in the entity's own coordinates.
    pub origin: [f64; 2],
    pub font: String,
    pub height: f32,
    pub rotation: f32,
    /// Negative in a mirrored text.
    pub width_factor: f32,
    /// Slant of the strokes in radians, to the other side in a mirrored text.
    pub oblique: f32,
}

impl LineSpec<'_> {
    /// Whether its justification, Aligned or Fit, puts it between two points.
    pub fn has_two_points(&self) -> bool {
        matches!(self.justification[0], 3 | 5)
    }

    /// From the first of its two points to the second, when they are apart.
    fn span(&self) -> Option<[f64; 2]> {
        let (dx, dy) = (
            self.alignment.x - self.insertion.x,
            self.alignment.y - self.insertion.y,
        );
        (self.has_two_points() && dx.hypot(dy) > 1.0e-9).then_some([dx, dy])
    }

    /// The angle its baseline runs at: its own or, between two points, from the
    /// first to the second, for a backward text too.
    pub fn direction(&self, style: &ResolvedTextStyle) -> f64 {
        let (backward, _) = turned_over(style, self.flags);
        match self.span() {
            Some([dx, dy]) if backward => dy.atan2(dx) + PI,
            Some([dx, dy]) => dy.atan2(dx),
            None => self.rotation,
        }
    }

    /// Lays the line out in `style`, to be drawn `annotation_scale` times as
    /// large from its start.
    pub fn place(&self, style: &ResolvedTextStyle, annotation_scale: f32) -> PlacedLine {
        // End for end and over the baseline are the same mirror, half a turn
        // apart.
        let (backward, upside_down) = turned_over(style, self.flags);
        let side = if backward == upside_down { 1.0 } else { -1.0 };
        let rotation = self.direction(style) + if upside_down { PI } else { 0.0 };
        let [horizontal, _] = self.justification;

        // The width factor and the slant are the entity's own, taken from its
        // style when it was made; only a width read as zero was left out.
        let mut width = match self.width_factor as f32 {
            own if own.abs() > 1.0e-9 => own.clamp(0.01, 100.0),
            _ => style.width_factor.max(0.01),
        };
        let mut height = self.height.max(1.0e-9) as f32;
        let laid_out = |height, width| SingleLine::new(self.value, &style.font_name, height, width);
        let mut line = laid_out(height, width);
        let [reach, _] = line.anchor(self.justification);
        if let Some([dx, dy]) = self.span().filter(|_| reach > 1.0e-6) {
            // Aligned scales the letters, Fit only their width.
            let scale = (dx.hypot(dy) as f32 / annotation_scale / reach).max(1.0e-6);
            match horizontal {
                3 => height *= scale,
                _ => width *= scale,
            }
            line = laid_out(height, width);
        }

        let mut placed = PlacedLine {
            line,
            origin: [self.insertion.x, self.insertion.y],
            font: style.font_name.clone(),
            height,
            rotation: rotation as f32,
            width_factor: width * side,
            oblique: self.oblique as f32 * side,
        };
        if !self.has_two_points() && self.justification != [0, 0] {
            // In f64: far from the origin f32 would put lines on a coarse grid.
            let at = [self.alignment.x, self.alignment.y];
            let [x, y] = placed.offset(placed.line.anchor(self.justification));
            placed.origin = [at[0] - x, at[1] - y];
        }
        placed
    }
}

impl PlacedLine {
    /// Where a point of the line falls, seen from the pen's start.
    fn offset(&self, [x, y]: [f32; 2]) -> [f64; 2] {
        let (sin, cos) = (self.rotation as f64).sin_cos();
        let (x, y) = ((x * self.width_factor.signum()) as f64, y as f64);
        [x * cos - y * sin, x * sin + y * cos]
    }

    /// Where the point that a justification goes by falls.
    pub fn anchor(&self, justification: [i16; 2]) -> [f64; 2] {
        let [x, y] = self.offset(self.line.anchor(justification));
        [self.origin[0] + x, self.origin[1] + y]
    }

    /// Its strokes: the letters, then the lines along them. A text out of the
    /// XY plane lies in the object coordinates of its `normal`.
    pub fn strokes(&self, normal: Vector3, elevation: f64) -> Vec<TextStroke> {
        if self.line.text.is_empty() {
            return Vec::new();
        }
        let group = |strokes, fill_tris, run| TextStroke {
            strokes,
            origin: self.origin,
            color: None,
            by_layer: false,
            fill_tris,
            plane: ocs_text_plane(normal, self.origin, elevation),
            run,
        };
        let text = as_typed(&self.line.text);
        let (strokes, fill_tris) = lff::tessellate_text_ex(
            [0.0, 0.0],
            self.height,
            self.rotation,
            self.width_factor,
            self.oblique,
            &self.font,
            &text,
        );
        let run = GlyphRun {
            text: text.into_owned(),
            font: self.font.clone(),
            height: self.height,
            rotation: self.rotation,
            width_factor: self.width_factor,
            oblique: self.oblique,
            tracking: 1.0,
            bold: false,
            aci: None,
        };
        let mut out = vec![group(strokes, fill_tris, Some(run))];
        if !self.line.lines.is_empty() {
            let slope = self.oblique.tan() * self.width_factor.signum();
            let drawn = |x, y| self.offset([x + y * slope, y]).map(|v| v as f32);
            let along = self.line.lines.iter();
            let strokes = along.map(|&([from, to], y)| vec![drawn(from, y), drawn(to, y)]);
            out.push(group(strokes.collect(), Vec::new(), None));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::test_font::{bar_font, bear_shx_style};
    use rstest::rstest;

    fn near(got: &[f32], want: &[f32]) -> bool {
        got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3)
    }

    /// The point of `value` that `justification` goes by, one unit of the font
    /// to the drawing's.
    fn anchor(font: &str, height: f32, value: &str, justification: [i16; 2]) -> [f32; 2] {
        SingleLine::new(value, font, height, 1.0).anchor(justification)
    }

    /// `A` inks 2 to 6 of the 8 it advances and lies on the baseline, a blank
    /// advances 6: Center, Right and Middle go by the ink, with the blanks the
    /// text ends in and the lines along it. A no-break space is as wide as a
    /// blank, and does not count at the end.
    #[rstest]
    #[case("AA", 2.0, 14.0, 0.0)]
    #[case("AA ", 0.0, 22.0, 0.0)]
    #[case("  AA", 14.0, 26.0, 0.0)]
    #[case("  ", 0.0, 12.0, 0.0)]
    #[case("A\u{A0}A", 2.0, 20.0, 0.0)]
    #[case("\u{A0}AA", 8.0, 20.0, 0.0)]
    #[case("AA\u{A0}", 2.0, 14.0, 0.0)]
    #[case("%%uAA%%u", -1.2, 14.8, -1.6)]
    #[case("%%uAA", -1.2, 14.8, -1.6)]
    #[case("A%%o %%oA", 2.0, 20.0, 9.6)]
    #[case("%%u%%uAA", 2.0, 14.0, 0.0)]
    fn a_justified_shx_text_goes_by_its_ink(
        #[case] value: &str,
        #[case] left: f32,
        #[case] right: f32,
        #[case] line: f32,
    ) {
        let style = bear_shx_style();
        let at = |justification| anchor(&style.font_name, 8.0, value, justification);
        assert_eq!(at([0, 0]), [0.0, 0.0]);
        let middle = (left + right) / 2.0;
        assert!(near(&at([1, 0]), &[middle, 0.0]), "{:?}", at([1, 0]));
        assert!(near(&at([2, 0]), &[right, 0.0]), "{:?}", at([2, 0]));
        assert!(near(&at([4, 0]), &[middle, line / 2.0]), "{:?}", at([4, 0]));
        let rows = [1, 2, 3].map(|vertical| at([0, vertical])[1]);
        assert_eq!(rows, [-2.0, 4.0, 8.0], "bottom, middle and top");
    }

    /// A TrueType text goes by its pen, and by a letter that reaches beyond
    /// it; Middle by the letters' box, which holds the baseline, a raised
    /// letter set down on it. The lines along it do not count.
    #[rstest]
    #[case("A", 0.0, 6.0, 0.0, 7.0)]
    #[case("AF", 0.0, 10.0, 0.0, 7.0)]
    #[case("JA", -0.5, 7.0, -2.0, 7.0)]
    #[case("-", 0.0, 5.0, 0.0, 1.0)]
    #[case("%%u%%oA%%u", 0.0, 6.0, 0.0, 7.0)]
    #[case("A ", 0.0, 8.0, 0.0, 7.0)]
    #[case(" ", 0.0, 2.0, 0.0, 0.0)]
    fn a_justified_true_type_text_goes_by_its_pen(
        #[case] value: &str,
        #[case] left: f32,
        #[case] right: f32,
        #[case] bottom: f32,
        #[case] top: f32,
    ) {
        let codes: String = value.bytes().map(|b| b.to_string()).collect();
        let font = bar_font(&format!("Line {codes}"));
        let at = |justification| anchor(&font, 7.0, value, justification);
        let middle = (left + right) / 2.0;
        assert!(near(&at([1, 0]), &[middle, 0.0]), "{:?}", at([1, 0]));
        assert!(near(&at([2, 0]), &[right, 0.0]), "{:?}", at([2, 0]));
        let centre = [middle, (bottom + top) / 2.0];
        assert!(near(&at([4, 0]), &centre), "{:?}", at([4, 0]));
        // The bottom is the depth its line has, 250 of the em.
        let rows = [1, 2, 3].map(|vertical| at([0, vertical])[1]);
        assert!(near(&rows, &[-2.5, 3.5, 7.0]), "{rows:?}");
    }

    /// `value` as an entity at (100, 50) has it, in letters 8 high.
    fn spec(value: &str) -> LineSpec<'_> {
        LineSpec {
            value,
            insertion: Vector3::new(100.0, 50.0, 0.0),
            alignment: Vector3::new(100.0, 50.0, 0.0),
            height: 8.0,
            rotation: 0.0,
            width_factor: 1.0,
            oblique: 0.0,
            flags: 0,
            justification: [0, 0],
        }
    }

    /// The strokes as drawn, seen from (100, 50).
    fn drawn(line: &PlacedLine) -> Vec<Vec<[f32; 2]>> {
        let from = [line.origin[0] - 100.0, line.origin[1] - 50.0].map(|v| v as f32);
        let groups = line.strokes(Vector3::new(0.0, 0.0, 1.0), 0.0);
        let strokes = groups.into_iter().flat_map(|group| group.strokes);
        let place = |[x, y]: [f32; 2]| [from[0] + x, from[1] + y].map(|v| (v * 1e3).round() / 1e3);
        strokes
            .map(|stroke| stroke.into_iter().map(place).collect())
            .collect()
    }

    /// Backward (2) mirrors a text end for end, slant and all; upside down (4)
    /// over its baseline; both turn it round. Its own flags and its style's add
    /// up. `I` is a stem at 4, slanted by a half here.
    #[rstest]
    #[case(0, 0, [[4.0, 0.0], [8.0, 8.0]])]
    #[case(2, 0, [[-4.0, 0.0], [-8.0, 8.0]])]
    #[case(0, 2, [[-4.0, 0.0], [-8.0, 8.0]])]
    #[case(2, 2, [[-4.0, 0.0], [-8.0, 8.0]])]
    #[case(4, 0, [[4.0, 0.0], [8.0, -8.0]])]
    #[case(4, 4, [[4.0, 0.0], [8.0, -8.0]])]
    #[case(6, 0, [[-4.0, 0.0], [-8.0, -8.0]])]
    #[case(2, 4, [[-4.0, 0.0], [-8.0, -8.0]])]
    fn mirrored_text(#[case] own: i16, #[case] style: i16, #[case] stem: [[f32; 2]; 2]) {
        let style = ResolvedTextStyle {
            is_backward: style & 2 != 0,
            is_upside_down: style & 4 != 0,
            ..bear_shx_style()
        };
        let line = LineSpec {
            oblique: 0.5_f64.atan(),
            flags: own,
            ..spec("I")
        };
        assert_eq!(drawn(&line.place(&style, 1.0)), [stem.to_vec()]);
        // Its justification point stays where it is: here the right end.
        let right = LineSpec {
            justification: [2, 3],
            ..line
        }
        .place(&style, 1.0);
        let [x, y] = right.anchor([2, 3]);
        assert!((x - 100.0).hypot(y - 50.0) < 1e-4, "{x} {y}");
        let far = |v: f32| v.signum() * 8.0;
        let side = stem[0][0].signum();
        let moved = stem.map(|[x, y]| [x - side * 4.0, y - far(stem[1][1])]);
        assert_eq!(drawn(&right), [moved.to_vec()]);
    }

    /// Between two points a text runs from the first to the second, scaled by
    /// how far it reaches: `AA` reaches 14. Aligned scales its height, Fit its
    /// width. A mirrored one hangs from the line between them.
    #[rstest]
    #[case(3, 0, [4.0, 12.0], 16.0)]
    #[case(5, 0, [4.0, 12.0], 8.0)]
    #[case(5, 2, [4.0, 12.0], -8.0)]
    #[case(5, 4, [4.0, 12.0], -8.0)]
    #[case(5, 6, [4.0, 12.0], 8.0)]
    fn text_between_two_points(
        #[case] horizontal: i16,
        #[case] flags: i16,
        #[case] first: [f32; 2],
        #[case] top: f32,
    ) {
        let style = bear_shx_style();
        let line = LineSpec {
            alignment: Vector3::new(128.0, 50.0, 0.0),
            // What it was before it was put between them.
            rotation: 1.0,
            flags,
            justification: [horizontal, 0],
            ..spec("AA")
        }
        .place(&style, 1.0);
        let strokes = drawn(&line);
        assert_eq!(strokes[0], first.map(|x| [x, 0.0]));
        assert_eq!(strokes[1][1], [28.0, 0.0]);
        let standing = line.offset([0.0, line.height]);
        assert!((standing[1] - top as f64).abs() < 1e-4, "{standing:?}");
        let [x, y] = line.anchor([horizontal, 0]);
        assert!((x - 128.0).hypot(y - 50.0) < 1e-4, "{x} {y}");
    }

    /// The lines along a slanted text lean with it, a fifth of its height
    /// under the letters and over them, half way through them, and start a
    /// little before it. A line nobody turns off runs to the end.
    #[test]
    fn lines_along_a_text() {
        let style = bear_shx_style();
        let slanted = |value| LineSpec {
            oblique: 0.5_f64.atan(),
            ..spec(value)
        };
        let line = slanted("%%uA%%u%%oA").place(&style, 1.0);
        let groups = line.strokes(Vector3::new(0.0, 0.0, 1.0), 0.0);
        assert!(groups[0].run.is_some() && groups[1].run.is_none());
        let strokes = drawn(&line);
        assert_eq!(strokes[2], [[-2.0, -1.6], [6.0, -1.6]]);
        assert_eq!(strokes[3], [[11.6, 9.6], [19.6, 9.6]]);
        let strokes = drawn(&spec("%%kI").place(&style, 1.0));
        assert_eq!(strokes[1], [[-1.2, 4.0], [6.8, 4.0]]);
    }

    /// A sign spells its character once: what it spells is not read again.
    #[test]
    fn what_a_sign_spells_is_not_a_sign() {
        let style = bear_shx_style();
        for (value, text) in [("%%037%%037uA", "%%uA"), ("\\LA", "\\LA"), ("{A}", "{A}")] {
            let line = spec(value).place(&style, 1.0);
            assert_eq!(line.line.text, text);
            let groups = line.strokes(Vector3::new(0.0, 0.0, 1.0), 0.0);
            assert_eq!(groups.len(), 1, "no line along {value}");
            let run = groups[0].run.as_ref().unwrap();
            let shown = Signs(&run.text).map(|sign| match sign {
                Sign::Char(ch) => ch,
                Sign::Line(_) => panic!("{} toggles a line", run.text),
            });
            assert_eq!(shown.collect::<String>(), text);
        }
    }
}
