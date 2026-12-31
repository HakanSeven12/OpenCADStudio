//! The plot stamp: a line of text at the edge of the paper that says what the
//! sheet is and when it was plotted (`PLOTSTAMP`, #6447).

use crate::output::plot::PlotPage;
use crate::scene::model::wire_model::WireModel;
use crate::scene::text::glyph_quads::layout_glyph_quads_shared;
use serde::{Deserialize, Serialize};

/// Capital height of Helvetica in its em.
const CAP_PER_EM: f64 = 0.718;
/// Six points.
const DEFAULT_EM_MM: f64 = 2.12;
/// The font a stamp has while none is chosen: each format's own sans-serif.
const PLAIN_FONT: &str = "Helvetica";

/// What the stamp says and where it stands; kept with the plot settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StampSetup {
    pub program: bool,
    pub drawing: bool,
    pub sheet: bool,
    pub date: bool,
    pub login: bool,
    pub device: bool,
    pub paper: bool,
    pub scale: bool,
    /// A text of the user's own, at the end.
    pub text: String,
    /// Counted from the lower left, against the clock:
    /// 0 lower left, 1 lower right, 2 upper right, 3 upper left.
    pub corner: u8,
    /// From the corner, in mm: along the horizontal and the vertical edge.
    pub offset: [f64; 2],
    /// Along the vertical edge, read from the right.
    pub vertical: bool,
    /// Empty: a plain sans-serif.
    pub font: String,
    /// Height of the text (its em) in mm.
    pub height: f64,
}

impl Default for StampSetup {
    fn default() -> Self {
        Self {
            program: true,
            drawing: false,
            sheet: false,
            date: true,
            login: true,
            device: false,
            paper: false,
            scale: false,
            text: String::new(),
            corner: 0,
            offset: [4.0, 3.0],
            vertical: false,
            font: String::new(),
            height: DEFAULT_EM_MM,
        }
    }
}

/// What the fields of a stamp stand for on one page.
#[derive(Clone, Debug, Default)]
pub struct StampFacts {
    pub drawing: String,
    pub sheet: String,
    pub device: String,
    pub paper: String,
    pub scale: String,
}

/// A stamp laid out for one page.
#[derive(Clone, Debug, PartialEq)]
pub struct PlotStamp {
    pub label: String,
    /// Start of the baseline on the paper, in mm from its lower left corner.
    pub at: [f64; 2],
    /// Turned up along the vertical edge.
    pub vertical: bool,
    /// The em, in mm.
    pub height: f64,
    pub font: String,
}

impl StampSetup {
    pub fn label(&self, facts: &StampFacts) -> String {
        let user = || {
            std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "user".into())
        };
        let parts = [
            self.program.then(|| "Open CAD Studio".to_string()),
            self.drawing.then(|| facts.drawing.clone()),
            self.sheet.then(|| facts.sheet.clone()),
            self.login.then(user),
            self.date.then(crate::entities::field::sortable_date_time_now),
            self.device.then(|| facts.device.clone()),
            self.paper.then(|| facts.paper.clone()),
            self.scale.then(|| facts.scale.clone()),
            Some(self.text.trim().to_string()),
        ];
        parts.into_iter().flatten().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" | ")
    }

    /// The stamp of a page of `paper` mm; `None` when it would say nothing.
    pub fn place(&self, facts: &StampFacts, paper: [f64; 2]) -> Option<PlotStamp> {
        let label = self.label(facts);
        if label.is_empty() {
            return None;
        }
        let height = if self.height.is_finite() { self.height.clamp(0.5, 50.0) } else { DEFAULT_EM_MM };
        let mut stamp = PlotStamp { label, at: [0.0; 2], vertical: self.vertical, height, font: self.font.clone() };
        let length = stamp.quads().1;
        let cap = height * CAP_PER_EM;
        let (right, upper) = (matches!(self.corner, 1 | 2), matches!(self.corner, 2 | 3));
        // The box of the text, its corner at the offset from the paper's.
        let size = if self.vertical { [cap, length] } else { [length, cap] };
        let low = |axis: usize, far: bool| {
            if far { paper[axis] - self.offset[axis] - size[axis] } else { self.offset[axis] }
        };
        let corner = [low(0, right), low(1, upper)];
        // Turned up, the baseline is the right side of the box.
        stamp.at = if self.vertical { [corner[0] + cap, corner[1]] } else { corner };
        Some(stamp)
    }
}

impl PlotStamp {
    fn quads(&self) -> (Vec<crate::scene::text::glyph_quads::GlyphQuad>, f64) {
        let turn = if self.vertical { std::f32::consts::FRAC_PI_2 } else { 0.0 };
        let cap = (self.height * CAP_PER_EM) as f32;
        let (quads, length) = layout_glyph_quads_shared(cap, turn, 1.0, 0.0, 1.0, self.family(), false, &self.label);
        (quads, f64::from(length))
    }

    /// The font to lay the stamp out in.
    pub fn family(&self) -> &str {
        if self.font.is_empty() { PLAIN_FONT } else { &self.font }
    }

    /// Whether a format's own sans-serif writes it: no font chosen, and
    /// nothing beyond Latin-1, which the fonts built into a PDF end at.
    pub fn is_plain(&self) -> bool {
        self.font.is_empty() && self.label.chars().all(|c| (c as u32) < 0x100)
    }

    /// The stamp as glyphs on the paper, in mm.
    pub fn wire(&self) -> WireModel {
        let mut wire = WireModel::default();
        crate::scene::pipeline::text_gpu::push_glyph_vertices(
            &mut wire.text_verts,
            &self.quads().0,
            [self.at[0], self.at[1], 0.0],
            1.0,
            [0.25, 0.25, 0.25, 1.0],
            0.0,
        );
        wire
    }
}

impl PlotPage {
    /// The stamp this page is plotted with, if it asks for one.
    pub fn plot_stamp(&self) -> Option<PlotStamp> {
        if !self.options.stamp {
            return None;
        }
        self.stamp
            .clone()
            .or_else(|| StampSetup::default().place(&StampFacts::default(), [self.paper_w, self.paper_h]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> StampFacts {
        StampFacts {
            drawing: "Plan.dwg".into(),
            sheet: "A-101".into(),
            device: "Office".into(),
            paper: "ISO A3".into(),
            scale: "1:50".into(),
        }
    }

    #[test]
    fn a_stamp_says_the_fields_chosen() {
        let mut setup = StampSetup { program: false, login: false, date: false, ..StampSetup::default() };
        assert_eq!(setup.place(&facts(), [420.0, 297.0]), None, "nothing to say");
        (setup.drawing, setup.sheet, setup.scale, setup.paper, setup.device) = (true, true, true, true, true);
        setup.text = "Draft".into();
        assert_eq!(setup.label(&facts()), "Plan.dwg | A-101 | Office | ISO A3 | 1:50 | Draft");
        let label = StampSetup::default().label(&facts());
        let when = label.rsplit(" | ").next().unwrap();
        assert!(label.starts_with("Open CAD Studio | "), "{label}");
        let shape: String = when.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
        assert_eq!(shape, "0000-00-00 00:00", "{label}");
    }

    /// In each corner and both ways the text keeps the offset from both edges.
    #[test]
    fn a_stamp_stands_in_the_corner_chosen() {
        let paper = [420.0, 297.0];
        for vertical in [false, true] {
            for corner in 0..4 {
                let setup = StampSetup {
                    corner,
                    vertical,
                    offset: [10.0, 7.0],
                    height: 4.0,
                    ..StampSetup::default()
                };
                let stamp = setup.place(&facts(), paper).unwrap();
                let quads = stamp.wire().text_verts;
                assert!(!quads.is_empty());
                let length = stamp.quads().1;
                let cap = 4.0 * CAP_PER_EM;
                let [x, y] = stamp.at;
                let (low, high) =
                    if vertical { ([x - cap, y], [x, y + length]) } else { ([x, y], [x + length, y + cap]) };
                for (axis, far) in [(0, matches!(corner, 1 | 2)), (1, matches!(corner, 2 | 3))] {
                    let gap = if far { paper[axis] - high[axis] } else { low[axis] };
                    assert!((gap - setup.offset[axis]).abs() < 1e-6, "corner {corner} vertical {vertical}: {gap}");
                }
            }
        }
    }
}
