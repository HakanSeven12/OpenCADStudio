//! The runs of an MTEXT line: the room each piece of text takes and where the
//! next one starts.
//!
//! A run is all the text, blanks included, that a line sets in one format. Its
//! letters follow one another by their advances; the run after it starts past
//! its ink as well. An SHX font is measured on its slanted strokes, a TrueType
//! one on its upright box, which leans as a whole where the run ends. (Every
//! rule here was measured, in both kinds of fonts.)

use std::borrow::Cow;
use std::cell::OnceCell;
use std::ops::Range;
use std::sync::Arc;

use super::mtext_break::BreakKind;
use super::mtext_line::{Content, StackRows};
use super::mtext_tabs::{find_point, Tabs};
use super::text_support::{
    resolve_font, word_runs, MTextRun, MTextRunKind, ResolvedTextStyle, RunScript, RunState,
    TabKind,
};
use crate::text::font_face::{is_mark, Face};
use crate::text::ttf_glyph::{self, is_east_asian_sign, CAP_UNITS, LRM};
use crate::text::{lff, sysfont, web_font};

/// How far below and above a stroke font's baseline an underline and an
/// overline reach, in letter heights; a line makes room for them in any font.
const UNDERLINE: f32 = 0.2;
const OVERLINE: f32 = 1.2;

/// The slant of italics in a stroke font, 15 degrees.
const ITALIC_LEAN: f32 = std::f32::consts::PI / 12.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontKind {
    Shx,
    TrueType,
    /// A built-in stroke font: a word takes its advances, without the letter
    /// spacing after its last letter.
    BuiltIn,
}

/// How a run draws, its codes put over the text's style.
pub struct RunFormat {
    pub state: RunState,
    pub font: String,
    pub face: Face,
    pub kind: FontKind,
    pub height: f32,
    /// Width factor.
    pub width: f32,
    /// Slant, in radians.
    pub oblique: f32,
    /// Whether the font has the characters every one should.
    has_ascii: bool,
    /// Between which heights (9-unit) its letters count: the line box of a
    /// TrueType font, past which some accents and commas below reach
    /// (measured).
    line: [f32; 2],
}

impl RunFormat {
    fn new(state: &RunState, style: &ResolvedTextStyle, entity_height: f32) -> Self {
        let font = resolve_font(state, style);
        let upright = Self::upright(
            &font,
            state.height_mul * entity_height,
            state.width_mul * style.width_factor.max(0.01),
        );
        // The stroke font of a typeface that is not installed has no italics
        // of its own: it leans instead.
        let strokes = !upright.face.is_typeface() && lff::is_builtin(sysfont::split_style(&font).0);
        let leans = state.italic && state.font.is_some() && strokes;
        let own = if leans {
            ITALIC_LEAN
        } else {
            style.oblique_angle
        };
        let lacks = |ch: &char| upright.face.lacks(*ch);
        Self {
            state: state.clone(),
            oblique: state.oblique_rad.unwrap_or(own),
            has_ascii: !['A', 'z', '0', '%', '|', '~'].iter().any(lacks),
            ..upright
        }
    }

    /// Upright text of no other format in `font`, its letters `height` high
    /// and `width` times as wide as the font has them.
    pub fn upright(font: &str, height: f32, width: f32) -> Self {
        let face = Face::resolve(font);
        let kind = FontKind::of(&face);
        let line = match (kind, face.decoration_rows()) {
            (FontKind::TrueType, [under, over, _]) => [under, over],
            _ => [f32::NEG_INFINITY, f32::INFINITY],
        };
        Self {
            state: RunState::default(),
            font: font.to_string(),
            kind,
            line,
            has_ascii: true,
            face,
            height,
            width,
            oblique: 0.0,
        }
    }

    /// Whether text of this format and of `other` make one run.
    fn continues(&self, other: &Self) -> bool {
        let (a, b) = (&self.state, &other.state);
        self.font == other.font
            && self.height == other.height
            && self.width == other.width
            && self.oblique == other.oblique
            && a.script == b.script
            && a.tracking == b.tracking
            && a.valign == b.valign
            && a.color == b.color
            && (a.underline, a.overline, a.strike) == (b.underline, b.overline, b.strike)
            // A TrueType font has its bold face in `font`.
            && (a.bold == b.bold || self.kind == FontKind::TrueType)
    }

    /// Drawing units per glyph unit, along the line and across it.
    pub fn scales(&self) -> [f32; 2] {
        let scale = self.height / CAP_UNITS;
        [scale * self.width, scale]
    }

    /// Text of the same size, slant and tracking in `font`.
    fn in_font(&self, font: &str) -> Self {
        let mut format = Self::upright(font, self.height, self.width);
        format.oblique = self.oblique;
        format.state.tracking = self.state.tracking;
        format
    }

    /// How far a TrueType run leans past the right end of its upright box, whose
    /// bottom and top are `ink`: by its top, or by what hangs from it when it
    /// slants backwards.
    fn lean(&self, ink: [f32; 2]) -> f32 {
        match self.kind {
            FontKind::TrueType => {
                let [low, high] = ink.map(|y| y * self.oblique.tan());
                low.max(high).max(0.0)
            }
            _ => 0.0,
        }
    }

    /// How `ch` takes part in the breaks of a line.
    pub fn break_kind(&self, ch: char) -> BreakKind {
        BreakKind::of(ch, || {
            self.state.script == RunScript::EastAsian || self.face.takes_from_big_font(ch)
        })
    }

    /// What a no-break space is drawn as.
    pub fn no_break_space(&self) -> char {
        if self.face.has_as_its_blank('\u{A0}') {
            ' '
        } else {
            '\u{A0}'
        }
    }

    /// Whether `ch` has to come from another typeface than this font. The
    /// stand-in for an ideograph of a big font that is nowhere keeps the room it
    /// has in one, the drawing being laid out for it.
    fn borrows(&self, ch: char, lacks_big: bool) -> bool {
        let big = lacks_big && self.kind != FontKind::TrueType && ttf_glyph::is_in_cells(ch);
        !big && !(ch.is_ascii() && self.has_ascii) && self.face.lacks(ch)
    }

    /// `ink` with the reach of the lines drawn along it.
    fn with_lines(&self, [bottom, top]: [f32; 2]) -> [f32; 2] {
        [
            if self.state.underline {
                bottom.min(-UNDERLINE * self.height)
            } else {
                bottom
            },
            if self.state.overline {
                top.max(OVERLINE * self.height)
            } else {
                top
            },
        ]
    }
}

impl FontKind {
    /// A font that is not here is of its own kind, whatever draws for it.
    fn of(face: &Face) -> Self {
        if face.is_typeface() {
            FontKind::TrueType
        } else if face.is_shx() {
            FontKind::Shx
        } else {
            FontKind::BuiltIn
        }
    }
}

/// Who lends a text the characters its font lacks.
#[derive(Default)]
struct Lenders {
    /// The font they are lent to. In another one it all starts afresh.
    font: String,
    /// The typeface of the last character, if it is not that font.
    last: Option<&'static str>,
    /// The last one that lent before a letter of the font itself, or the one of
    /// the symbol menu from the moment it lends (measured).
    in_force: Option<&'static str>,
    /// The format of the text before, `None` after a stack.
    format: Option<usize>,
}

impl Lenders {
    /// The typeface that lends `ch` to a text in `own`, `None` when its font has
    /// it.
    fn lender(&mut self, own: &RunFormat, ch: char, lacks_big: bool) -> Option<&'static str> {
        if matches!(ch, ' ' | '\u{A0}') || ch.is_control() || is_mark(ch) {
            return None;
        }
        let borrowed = own.borrows(ch, lacks_big);
        let lender = borrowed
            .then(|| own.face.lender(ch, self.in_force))
            .flatten();
        if lender.is_none() {
            self.in_force = self.last.or(self.in_force);
        } else if lender == Some(ttf_glyph::SIGNS_LENDER) {
            self.in_force = lender;
        }
        self.last = lender;
        lender
    }
}

/// The formats of a text, each resolved once: two pieces of a line belong to
/// one run when their formats have the same index.
pub struct Formats<'a> {
    style: &'a ResolvedTextStyle,
    height: f32,
    states: Vec<(RunState, usize)>,
    list: Vec<RunFormat>,
    lenders: Lenders,
    /// The font of the drawing's style `Standard`, once it is asked for.
    standard: OnceCell<Option<String>>,
}

impl<'a> Formats<'a> {
    pub fn new(style: &'a ResolvedTextStyle, height: f32) -> Self {
        Self {
            style,
            height,
            states: Vec::new(),
            list: Vec::new(),
            lenders: Lenders::default(),
            standard: OnceCell::new(),
        }
    }

    pub fn of(&mut self, state: &RunState) -> usize {
        if let Some((_, index)) = self.states.iter().find(|(known, _)| known == state) {
            return *index;
        }
        let format = RunFormat::new(state, self.style, self.height);
        let same = self.list.iter().position(|known| known.continues(&format));
        let index = same.unwrap_or_else(|| {
            self.list.push(format);
            self.list.len() - 1
        });
        self.states.push((state.clone(), index));
        index
    }

    /// The room of a stack of the format `format`. One with nothing in its upper
    /// half, such as an index, is drawn in its TrueType font, but the length of
    /// its line counts it in that of the drawing's style `Standard` (measured).
    pub fn measure_stack(
        &self,
        format: usize,
        upper: &str,
        lower: &str,
        kind: StackKind,
    ) -> StackRoom {
        let own = &self.list[format];
        let mut room = measure_stack(own, upper, lower, kind);
        if upper.is_empty() && own.kind == FontKind::TrueType {
            if let Some(font) = self.standard.get_or_init(|| self.style.standard_font()) {
                room.counted = measure_stack(&own.in_font(font), upper, lower, kind).counted;
            }
        }
        room
    }

    /// Whether a font of the text is nowhere and another stands in for it.
    pub fn lacks_a_font(&self) -> bool {
        self.list
            .iter()
            .any(|format| format.face.stands_in_for(&format.font))
    }

    /// `run` cut into the runs a paragraph sets it in, each with its format. A
    /// character its font lacks is set in the typeface that lends it, in the
    /// height, the width, the slant and the weight of the rest; Cyrillic and
    /// ideographs have runs of their own in any font. A blank goes with the
    /// character before it; one that opens a text of its format, or comes after a
    /// sign of the symbol menu, with the character after it (measured). A text
    /// whose letters join or stack stays whole: the shaper finds the font of
    /// each.
    pub fn pieces<'r>(&mut self, run: &'r MTextRun) -> Vec<(usize, Cow<'r, MTextRunKind>)> {
        let format = self.of(&run.state);
        let whole = || vec![(format, Cow::Borrowed(&run.kind))];
        let MTextRunKind::Glyphs(text) = &run.kind else {
            self.lenders.format = None;
            return whole();
        };
        let own = &self.list[format];
        let lenders = &mut self.lenders;
        if lenders.font != own.font {
            *lenders = Lenders {
                font: own.font.clone(),
                ..Lenders::default()
            };
        }
        let opens = lenders.format.replace(format) != Some(format);
        let mut kinds: Vec<(RunScript, Option<&str>)> = text
            .chars()
            .map(|ch| {
                let lender = lenders.lender(own, ch, self.style.files.lacks_big);
                let script = match RunScript::of(ch) {
                    _ if lender.is_some() && is_east_asian_sign(ch) => RunScript::EastAsian,
                    RunScript::Common if lender.is_some() => RunScript::Lent,
                    script => script,
                };
                (script, lender)
            })
            .collect();
        let plain = (RunScript::default(), None);
        if kinds.iter().all(|kind| *kind == plain) || own.face.needs_shaper(text) {
            return whole();
        }
        let chars: Vec<char> = text.chars().collect();
        for at in (0..chars.len()).filter(|at| chars[*at] == ' ') {
            let before = at.checked_sub(1);
            kinds[at] = match before.filter(|at| !ttf_glyph::is_menu_sign(chars[*at])) {
                Some(before) => kinds[before],
                None if before.is_some() || opens => {
                    let after = (at..chars.len()).find(|at| chars[*at] != ' ');
                    let after = after.filter(|at| !ttf_glyph::is_menu_sign(chars[*at]));
                    after.map_or(plain, |after| kinds[after])
                }
                None => plain,
            };
        }
        let (bold, italic) = match own.kind {
            FontKind::TrueType => {
                let (_, bold, italic) = sysfont::split_style(&own.font);
                (bold, italic)
            }
            _ => (false, false),
        };
        let mut pieces: Vec<(usize, String)> = Vec::new();
        let mut last = None;
        for (ch, kind) in chars.into_iter().zip(kinds) {
            if last != Some(kind) {
                let (script, lender) = kind;
                let mut state = RunState {
                    script,
                    ..run.state.clone()
                };
                if let Some(name) = lender {
                    state.font = Some(name.to_string());
                    state.font_file = lff::is_shx_name(name);
                    (state.bold, state.italic) = (bold, italic);
                }
                pieces.push((self.of(&state), String::new()));
                last = Some(kind);
            }
            if let Some((_, piece)) = pieces.last_mut() {
                piece.push(ch);
            }
        }
        pieces
            .into_iter()
            .map(|(format, piece)| (format, Cow::Owned(MTextRunKind::Glyphs(piece))))
            .collect()
    }
}

impl std::ops::Index<usize> for Formats<'_> {
    type Output = RunFormat;
    fn index(&self, index: usize) -> &RunFormat {
        &self.list[index]
    }
}

/// The left end of some ink, from the pen's start.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Edge {
    at: f32,
    /// How far the slant of a TrueType font takes it back.
    lean: f32,
}

impl Edge {
    /// Ink that starts before the pen does not count.
    fn leaning(&self) -> f32 {
        (self.at + self.lean).max(0.0)
    }
}

/// The room a piece of text takes along its line, from its pen's start, in
/// drawing units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Room {
    /// The pen's way through it.
    pub advance: f32,
    /// What a tracking that draws the letters of an SHX font together takes
    /// off the advance of the last one. The pen goes that much further when
    /// another run follows.
    pub tail: f32,
    /// How much a tracking that spreads an SHX font adds to the right end of a
    /// stack's half.
    stretch: f32,
    first: Edge,
    whole: Edge,
    /// Right end of its ink, that of the upright box in a TrueType font.
    pub right: f32,
    /// Bottom and top of its ink. A TrueType letter that hangs above the
    /// baseline counts as if it were set down on it.
    pub ink: [f32; 2],
    /// Left and right ends of its ink, whatever of them its line counts.
    pub sides: [f32; 2],
    /// How far a TrueType slant leans it to the right when a line is broken.
    pub lean: f32,
    pub inked: bool,
}

impl Room {
    /// Where the ink of its first letter starts: a line that opens with it
    /// starts there.
    pub fn lead(&self) -> f32 {
        self.first.leaning()
    }

    /// The width a line needs for it, from where its pen starts.
    pub fn fitted(&self) -> f32 {
        self.right.max(0.0) + self.lean - self.whole.leaning()
    }

    /// The width a line has less after it.
    pub fn taken(&self) -> f32 {
        self.advance + self.lean
    }
}

/// A blank of typesetting, or the ideographic one.
fn is_wide_blank(ch: char) -> bool {
    matches!(
        ch,
        '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// The [`Room`] of `text`, which has no line break and no tab.
pub fn measure(format: &RunFormat, text: &str) -> Room {
    measure_tracked(format, text, format.state.tracking)
}

fn measure_tracked(format: &RunFormat, text: &str, tracking: f32) -> Room {
    let face = &format.face;
    let [across, up] = format.scales();
    let slope = format.oblique.tan();
    let shaped_in_strokes = format.kind != FontKind::TrueType && face.needs_shaper(text);
    let by_ink = format.kind != FontKind::BuiltIn && !shaped_in_strokes;
    // Slant of the strokes, and of the box around them.
    let (shear, tilt) = match format.kind {
        FontKind::Shx => (slope, 0.0),
        FontKind::TrueType => (0.0, slope),
        FontKind::BuiltIn => (0.0, 0.0),
    };

    let mut room = Room::default();
    // Left, bottom, right and top of the ink so far, and the first letter's.
    let mut ink = NO_INK;
    let mut first = None;
    // The last letter's untracked advance, the letter spacing in it, and what
    // the tracking of a TrueType font puts after it.
    let (mut last_advance, mut last_gap, mut last_share) = (0.0, 0.0, 0.0);
    // Where the last blank inside a TrueType word starts.
    let mut last_blank = 0.0_f32;
    let mut add = |points: &mut dyn Iterator<Item = [f32; 2]>, pen: f32| {
        let mut letter = NO_INK;
        for [x, y] in points {
            let [x, y] = [pen + x * across + y * up * shear, y * up];
            letter = joined(letter, [x, y, x, y]);
        }
        if letter[0] > letter[2] {
            first.get_or_insert(None);
            return;
        }
        let [bottom, top] = format.line.map(|y| y * up);
        // Letters no higher than nothing have no box to keep to.
        [letter[1], letter[3]] = [letter[1], letter[3]].map(|y| y.max(bottom).min(top));
        if format.kind == FontKind::TrueType && letter[1] > 0.0 {
            letter = [letter[0], 0.0, letter[2], letter[3] - letter[1]];
        }
        first.get_or_insert(Some(letter));
        ink = joined(ink, letter);
    };
    for (part, shaped) in word_runs(text, face) {
        if let Some(run) = shaped.then(|| shape(face, part)).flatten() {
            for glyph in &run.glyphs {
                add(&mut glyph.extent.iter().copied(), room.advance);
            }
            room.advance += run.advance * across;
            (last_advance, last_gap, last_share) = (0.0, 0.0, 0.0);
            continue;
        }
        for ch in part.chars().filter(|ch| *ch != LRM) {
            if matches!(ch, ' ' | '\u{A0}') {
                last_blank = room.advance;
            }
            let glyph = (ch != ' ').then(|| face.glyph(ch)).flatten();
            match &glyph {
                // A wide blank of a typeface counts as a dot at its pen: at the
                // end of a line the last one adds nothing (measured).
                Some(_) if is_wide_blank(ch) && format.kind == FontKind::TrueType => {
                    add(&mut std::iter::once([0.0; 2]), room.advance)
                }
                Some(glyph) if !glyph.extent.is_empty() => {
                    add(&mut glyph.extent.iter().copied(), room.advance)
                }
                Some(glyph) => add(&mut glyph.strokes.iter().flatten().copied(), room.advance),
                None => add(&mut std::iter::empty(), room.advance),
            }
            let advance = glyph.as_ref().map(|glyph| glyph.advance);
            let step = face.step(ch, advance, tracking) * across;
            room.advance += step;
            last_advance = face.step(ch, advance, 1.0) * across;
            last_share = step - last_advance;
            last_gap = match ch {
                ' ' => 0.0,
                _ => face.spacing_after(ch) * tracking * across,
            };
        }
    }
    let first = first.flatten();

    if format.kind == FontKind::Shx {
        room.tail = (tracking.max(1.0) - tracking) * last_advance;
        room.stretch = (tracking.max(1.0) - 1.0) * last_advance;
    }
    room.inked = ink[0] <= ink[2];
    if room.inked {
        room.ink = [ink[1], ink[3]];
        room.sides = [ink[0], ink[2]];
    }
    if !by_ink {
        room.right = room.advance - last_gap;
        return room;
    }
    if !room.inked {
        return room;
    }
    let lean = |[_, bottom, _, top]: [f32; 4]| [tilt * bottom, tilt * top];
    let edge = |letter: [f32; 4]| {
        let [low, high] = lean(letter);
        Edge {
            at: letter[0],
            lean: low.min(high).min(0.0),
        }
    };
    room.first = first.map(edge).unwrap_or_default();
    room.whole = edge(ink);
    room.right = ink[2].max(0.0);
    if format.kind == FontKind::TrueType {
        // The word reaches the blank it ends with, and it is no narrower than
        // nothing however tight its tracking.
        room.right = (room.right + last_share).max(ink[0]).max(last_blank);
    }
    let [low, high] = lean(ink);
    room.lean = low.max(high).max(0.0);
    room
}

/// The pen cell of each character of `text`, in logical order, from the word's
/// pen: where the caret and a match's highlight go.
pub fn char_cells(format: &RunFormat, text: &str) -> Vec<[f32; 2]> {
    let face = &format.face;
    let across = format.scales()[0];
    let mut cells = Vec::with_capacity(text.len());
    let mut pen = 0.0_f32;
    let mut shaped_any = false;
    for (part, shaped) in word_runs(text, face) {
        if let Some(run) = shaped.then(|| shape(face, part)).flatten() {
            shaped_any = true;
            let part_cells = ttf_glyph::char_cells(&run, part).into_iter();
            cells.extend(
                part_cells
                    .zip(part.chars())
                    .filter(|(_, ch)| *ch != LRM)
                    .map(|((x0, x1), _)| [pen + x0 * across, pen + x1 * across]),
            );
            pen += run.advance * across;
            continue;
        }
        for ch in part.chars().filter(|ch| *ch != LRM) {
            let advance = (ch != ' ').then(|| face.glyph(ch)).flatten();
            let advance = advance.map(|glyph| glyph.advance);
            let end = pen + face.step(ch, advance, format.state.tracking) * across;
            cells.push([pen, end]);
            pen = end;
        }
    }
    if !shaped_any && text.chars().any(ttf_glyph::is_rtl_char) {
        // Right-to-left letters that nothing shapes: even slots, backwards.
        let slot = pen / cells.len().max(1) as f32;
        let count = cells.len();
        for (i, cell) in cells.iter_mut().enumerate() {
            let x = (count - 1 - i) as f32 * slot;
            *cell = [x, x + slot];
        }
    }
    cells
}

/// `text` drawn by the shaper, in a TrueType face or in the one that stands in
/// for a stroke font.
fn shape(face: &Face, text: &str) -> Option<Arc<ttf_glyph::ShapedRun>> {
    let family = face
        .ttf_family()
        .unwrap_or_else(|| web_font::primary_script().family());
    ttf_glyph::shape_run(family, text)
}

const NO_INK: [f32; 4] = [
    f32::INFINITY,
    f32::INFINITY,
    f32::NEG_INFINITY,
    f32::NEG_INFINITY,
];

fn joined(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

/// How the two halves of a `\S` stack sit in their slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StackKind {
    /// `\S1/2;`: each half centred, a rule between them.
    Fraction,
    /// `\S1#2;`: the lower half after the upper one, a slanted rule between.
    Diagonal,
    /// `\S+0.1^-0.2;`: both at the left.
    Limits,
    /// `\S12.5~.3.125;`: both at this character, or as [`Limits`](Self::Limits)
    /// when one of them lacks it.
    Aligned(char),
}

/// The room of a stack in its line, from the left of its slot, in drawing
/// units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StackRoom {
    /// Where the pen of the upper and of the lower half starts.
    pub pens: [f32; 2],
    /// Where a line drawn along each half ends.
    pub ends: [f32; 2],
    /// The slot's right end: that of its ink.
    pub right: f32,
    /// Where the pen goes on.
    pub advance: f32,
    /// Its right end and its advance as the length of the line counts them.
    pub counted: [f32; 2],
    /// Middle of a diagonal stack's rule.
    pub slash: f32,
    pub rows: StackRows,
}

/// A half without the blanks after its last letter, which take no room.
fn stack_text(half: &str) -> &str {
    let trimmed = half.trim_end_matches(' ');
    if trimmed.is_empty() {
        half
    } else {
        trimmed
    }
}

/// The [`StackRoom`] of `upper` over `lower`.
fn measure_stack(format: &RunFormat, upper: &str, lower: &str, kind: StackKind) -> StackRoom {
    let halves = [stack_text(upper), stack_text(lower)];
    let rooms = halves.map(|half| measure(format, half));
    // How far ink that starts at `at` and leans out before its pen is moved in.
    let moved_in = |at: f32, room: &Room| (-at - room.whole.lean).max(0.0);
    // The slot leaves the right bearing of a digit after it.
    let zero = measure_tracked(format, "0", 1.0);
    let bearing = (moved_in(zero.whole.at, &zero) + zero.advance - zero.right).max(0.0);
    let opens_with_a_blank = halves.map(|half| half.starts_with([' ', '\u{A0}']));
    // The ink of each half, a slanted TrueType one as the box that leans. One
    // that opens with a blank goes from its pen to the end of its way or of its
    // ink, whichever is further.
    let spans: [[f32; 2]; 2] = std::array::from_fn(|i| {
        let room = &rooms[i];
        if halves[i].is_empty() {
            [0.0, 0.0]
        } else if opens_with_a_blank[i] {
            let end = room.advance.max(room.right);
            [0.0, (end - bearing).max(0.0) + room.lean]
        } else {
            [room.whole.leaning(), room.right + room.stretch + room.lean]
        }
    });
    let widths = spans.map(|[left, right]| right - left);
    let gap = match kind {
        StackKind::Diagonal => 0.0,
        _ => format.height / 3.0,
    };
    // Where each half's pen sits when the ink of both starts at the slot's
    // left. One that is moved in counts no wider for it.
    let flush = std::array::from_fn(|i| {
        let at = if opens_with_a_blank[i] {
            0.0
        } else {
            rooms[i].whole.at
        };
        moved_in(at, &rooms[i]) - spans[i][0]
    });
    let mut slash = 0.0;
    let (pens, right) = match kind {
        StackKind::Limits => (flush, widths[0].max(widths[1])),
        StackKind::Fraction => {
            let slot = widths[0].max(widths[1]);
            let pen = |i: usize| flush[i] + (slot - widths[i]) * 0.5;
            ([pen(0), pen(1)], slot)
        }
        StackKind::Diagonal => {
            let lower = widths[0] + format.height / 3.0;
            slash = lower - format.height / 6.0;
            ([flush[0], flush[1] + lower], lower + widths[1])
        }
        StackKind::Aligned(mark) => {
            let before = |half: &str| {
                let at = half.find(mark)?;
                Some(measure(format, &half[..at]).advance)
            };
            match (before(halves[0]), before(halves[1])) {
                (Some(upper), Some(lower)) => {
                    let pens = [0.0, upper - lower];
                    let left = (pens[0] + spans[0][0]).min(pens[1] + spans[1][0]);
                    let right = (pens[0] + spans[0][1]).max(pens[1] + spans[1][1]);
                    (pens.map(|pen| pen - left), right - left)
                }
                _ => (flush, widths[0].max(widths[1])),
            }
        }
    };
    // The box of a half that opens with a blank starts on the baseline.
    let height = |i: usize| {
        if !rooms[i].inked {
            return 0.0;
        }
        let [bottom, top] = format.with_lines(rooms[i].ink);
        match opens_with_a_blank[i] {
            true => top.max(0.0) - bottom.min(0.0),
            false => top - bottom,
        }
    };
    let advance = right + bearing;
    StackRoom {
        pens,
        ends: std::array::from_fn(|i| pens[i] + format.line_end(rooms[i].advance, rooms[i].right)),
        right,
        advance,
        counted: [right, advance],
        slash,
        rows: StackRows {
            upper: height(0),
            lower: height(1),
            gap,
            height: format.height,
        },
    }
}

impl RunFormat {
    /// How far a line drawn along some text runs from its pen's start, which
    /// goes on `advance` past it: to the end of its ink at least, slanted in an
    /// SHX font.
    fn line_end(&self, advance: f32, right: f32) -> f32 {
        match self.kind {
            FontKind::Shx => advance.max(right),
            _ => advance,
        }
    }
}

#[derive(Clone)]
pub enum AtomKind {
    Word(String),
    Space,
    Tab,
    /// A `\S` stack — both halves share this one slot, so it measures as wide
    /// as the wider of them rather than as the two laid end to end.
    Stack {
        numerator: String,
        denominator: String,
        kind: StackKind,
        room: StackRoom,
    },
}

/// A piece of a line that no wrap splits.
#[derive(Clone)]
pub struct LayoutAtom {
    pub kind: AtomKind,
    /// Index of its format in the text's [`Formats`].
    pub format: usize,
    /// Index of the run of its paragraph it was written in. A code that changes
    /// nothing starts another run of the same format.
    pub run: usize,
    pub char_offset: usize,
    /// The room of a word or a blank.
    pub room: Room,
    /// Whether a line may break before it. A blank goes with what is before it.
    pub breaks: bool,
}

/// What a justified or distributed line adds after each blank and each letter.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spread {
    pub blank: f32,
    pub letter: f32,
}

/// A run of a line that a line is drawn along.
#[derive(Clone, Debug)]
pub struct PlacedRun {
    pub format: usize,
    /// Its atoms, without the blanks a line ends with.
    pub atoms: Range<usize>,
    pub start: f32,
    pub end: f32,
}

/// Where each atom of a line sits, from the left edge of its column.
#[derive(Clone, Debug, Default)]
pub struct PlacedLine {
    /// Where the pen of each atom starts and ends.
    pub pens: Vec<[f32; 2]>,
    pub runs: Vec<PlacedRun>,
    /// The two ends of the line, which its alignment goes by.
    pub left: f32,
    pub right: f32,
}

impl PlacedLine {
    /// Adds `run`, which goes on with the last one when only a tab of their
    /// format parts them.
    fn draw_along(&mut self, run: PlacedRun) {
        match self.runs.last_mut() {
            Some(open) if open.format == run.format && open.atoms.end == run.atoms.start => {
                open.atoms.end = run.atoms.end;
                open.end = open.end.max(run.end);
            }
            _ => self.runs.push(run),
        }
    }
}

/// The run being laid out.
struct OpenRun {
    format: usize,
    first: usize,
    start: f32,
    /// See [`Room::tail`].
    tail: f32,
    right: f32,
    /// Bottom and top of its ink, see [`Room::ink`].
    ink: [f32; 2],
    inked: bool,
    /// Holds something else than plain blanks.
    text: bool,
}

impl OpenRun {
    /// Where the next run starts when `pen` stands at the end of this one.
    fn next_pen(&self, format: &RunFormat, pen: f32) -> f32 {
        match format.kind {
            FontKind::BuiltIn => pen,
            FontKind::Shx => (pen + self.tail).max(self.right),
            FontKind::TrueType => pen.max(self.right) + format.lean(self.ink),
        }
    }
}

/// A line without tabs, or what stands between two tabs of one, from its pen's
/// start.
#[derive(Default)]
struct Stretch {
    pens: Vec<[f32; 2]>,
    runs: Vec<PlacedRun>,
    /// Its two ends: those of its ink, unless a run of it holds nothing but
    /// blanks. A stack may be counted longer or shorter than it is drawn.
    left: f32,
    right: f32,
    /// Where a tab after it stands.
    pen: f32,
}

/// Lays the atoms `part` of a line out. The blanks from `visible` on are those
/// the line ends with.
fn stretch(
    atoms: &[LayoutAtom],
    part: Range<usize>,
    visible: usize,
    formats: &Formats,
    spread: Spread,
) -> Stretch {
    let mut line = Stretch::default();
    let mut pen = 0.0_f32;
    let mut open: Option<OpenRun> = None;
    let mut blank_run = false;
    // How much longer than they are drawn the stacks so far are counted.
    let mut longer = 0.0_f32;
    // Ends `run` before the atom `next`.
    let mut close = |line: &mut Stretch, run: &OpenRun, next: usize, longer: f32| {
        let format = &formats[run.format];
        let last = next.min(visible);
        if last > run.first {
            line.runs.push(PlacedRun {
                format: run.format,
                atoms: run.first..last,
                start: run.start,
                end: format.line_end(line.pens[last - 1 - part.start][1], run.right),
            });
        }
        if run.inked && run.first < visible {
            line.right = run.right + format.lean(run.ink) + longer;
        }
        blank_run |= !run.text;
    };
    for i in part.clone() {
        let atom = &atoms[i];
        let plain = matches!(atom.kind, AtomKind::Word(_) | AtomKind::Space);
        if let Some(run) = open.take_if(|run| !plain || run.format != atom.format) {
            close(&mut line, &run, i, longer);
            pen = run.next_pen(&formats[run.format], pen);
        }
        let start = pen;
        if let AtomKind::Stack { room, .. } = &atom.kind {
            let [right, advance] = room.counted;
            line.right = start + longer + right;
            pen += room.advance;
            longer += advance - room.advance;
        } else {
            let run = open.get_or_insert(OpenRun {
                format: atom.format,
                first: i,
                start,
                tail: 0.0,
                right: start,
                ink: [0.0; 2],
                inked: false,
                text: false,
            });
            let blank = matches!(atom.kind, AtomKind::Space);
            // The blanks a run opens with are as wide as they are untracked in
            // a tracking that draws the letters of an SHX font together
            // (measured).
            let kept = if blank && !run.text {
                atom.room.tail
            } else {
                0.0
            };
            run.text |= !blank;
            run.tail = atom.room.tail - kept;
            if atom.room.inked {
                run.inked = true;
                run.right = run.right.max(start + atom.room.right);
                let [bottom, top] = atom.room.ink;
                run.ink = [run.ink[0].min(bottom), run.ink[1].max(top)];
            }
            pen += atom.room.advance + kept;
            if i + 1 < visible {
                pen += if blank { spread.blank } else { spread.letter };
            }
        }
        line.pens.push([start, pen]);
    }
    if let Some(run) = &open {
        close(&mut line, run, part.end, longer);
        pen = run.next_pen(&formats[run.format], pen);
    }
    line.pen = pen;
    let lead = match atoms[part].first() {
        Some(atom) if matches!(atom.kind, AtomKind::Word(_)) => atom.room.lead(),
        _ => 0.0,
    };
    if blank_run {
        // As wide as its ink, but it starts at its pen.
        line.right -= lead;
    } else {
        line.left = lead;
    }
    line
}

/// Lays `atoms` out on a line whose left end is at `start`. What a justified or
/// distributed line adds goes in after its last tab.
///
/// A tab starts the line anew (measured): the ink of what follows it goes on
/// the stop, not its pen, and up to the next tab all of it is set against a
/// centre, right or decimal stop. That text stays within the right edge, but
/// does not go back over the text before the tab.
pub fn place_line(
    atoms: &[LayoutAtom],
    formats: &Formats,
    spread: Spread,
    start: f32,
    tabs: &Tabs,
) -> PlacedLine {
    let visible = atoms
        .iter()
        .rposition(|atom| !matches!(atom.kind, AtomKind::Space))
        .map_or(0, |i| i + 1);
    let mut line = PlacedLine::default();
    let (mut first, mut pen) = (0, start);
    loop {
        let tab = atoms[first..]
            .iter()
            .position(|atom| matches!(atom.kind, AtomKind::Tab))
            .map(|i| first + i);
        let end = tab.unwrap_or(atoms.len());
        let spread = if tab.is_none() {
            spread
        } else {
            Spread::default()
        };
        let mut part = stretch(atoms, first..end, visible, formats, spread);
        let mut left = start;
        if first > 0 {
            left = part.set_at(pen, start, tabs, &atoms[first..end], formats);
            line.pens.push([pen, pen.max(left - part.left)]);
            if left > pen {
                line.draw_along(PlacedRun {
                    format: atoms[first - 1].format,
                    atoms: first - 1..first,
                    start: pen,
                    end: left,
                });
            }
        }
        let shift = left - part.left;
        let moved = |[from, to]: &[f32; 2]| [from + shift, to + shift];
        line.pens.extend(part.pens.iter().map(moved));
        for run in part.runs {
            let [start, end] = moved(&[run.start, run.end]);
            line.draw_along(PlacedRun { start, end, ..run });
        }
        pen = part.pen + shift;
        if tab.is_none() {
            line.left = start;
            line.right = part.right + shift;
            return line;
        }
        first = end + 1;
    }
}

impl Stretch {
    /// Where its left end goes after a tab at `pen` on a line that starts at
    /// `start`.
    fn set_at(
        &mut self,
        pen: f32,
        start: f32,
        tabs: &Tabs,
        atoms: &[LayoutAtom],
        formats: &Formats,
    ) -> f32 {
        let stop = tabs.after(pen);
        if pen <= start && !tabs.hold(&stop) {
            return pen;
        }
        let before = match stop.kind {
            TabKind::Left => return stop.position,
            TabKind::Center => (self.right - self.left) * 0.5,
            TabKind::Right => self.right - self.left,
            TabKind::Decimal(point) => match find_point(atoms, formats, point) {
                Some((index, x)) => self.pens[index][0] + x - self.left,
                // A field without one ends at its pen, not at its ink.
                None => {
                    self.right = self.pen;
                    self.right - self.left
                }
            },
        };
        let width = self.right - self.left;
        (stop.position - before).min(tabs.edge - width).max(pen)
    }
}

/// What a line holds, and its letter height. A line without text counts as a
/// letter in the format `blank`, with the lines along it (measured).
pub fn line_content(atoms: &[LayoutAtom], formats: &Formats, blank: usize) -> (Content, f32) {
    let mut content = Content::default();
    let mut letters = 0.0_f32;
    let mut add = |ascent: f32, leading: f32, descent: f32| {
        content.ascent = content.ascent.max(ascent);
        content.depth = content.depth.max(ascent + leading);
        content.descent = content.descent.max(descent);
    };
    for atom in atoms {
        let format = &formats[atom.format];
        let height = format.height;
        letters = letters.max(height);
        match &atom.kind {
            AtomKind::Word(_) if atom.room.inked => {
                let [bottom, top] = format.with_lines(atom.room.ink);
                add(top.max(height), height / 3.0, -bottom);
            }
            AtomKind::Word(_) | AtomKind::Space | AtomKind::Tab => add(height, height / 3.0, 0.0),
            AtomKind::Stack { room, .. } => add(room.rows.ascent(), 0.0, 0.0),
        }
    }
    if atoms.is_empty() {
        let format = &formats[blank];
        letters = format.height;
        let [bottom, top] = format.with_lines([0.0, letters]);
        add(top, letters / 3.0, -bottom);
    }
    (content, letters)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::text_support::{layout_mtext, MTextLayout, MTextRenderOpts, MTextVAnchor};
    use crate::text::test_font::{bar_font, bear_shx_style, bear_standard_style, Letter, TestFont};
    use rstest::rstest;

    fn near(got: &[f32], want: &[f32]) -> bool {
        got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3)
    }

    /// A style in [`bear_shx_style`]'s font or in [`bar_font`], and the height
    /// at which a unit of the one and a hundred of the other are one.
    fn style(truetype: bool, name: &str) -> (ResolvedTextStyle, f32) {
        if truetype {
            let style = ResolvedTextStyle {
                font_name: bar_font(name),
                width_factor: 1.0,
                ..Default::default()
            };
            (style, 7.0)
        } else {
            (bear_shx_style(), 8.0)
        }
    }

    /// Where the pen of each piece of `value` starts, from the point the text
    /// hangs from, and how wide its first line is.
    fn pens((style, height): &(ResolvedTextStyle, f32), value: &str) -> (Vec<f32>, f32) {
        let layout = laid_out(style, *height, value);
        let pieces = layout.strokes.iter().filter(|stroke| stroke.run().is_some());
        let pens = pieces.map(|stroke| stroke.origin[0] as f32).collect();
        (pens, layout.line_widths[0])
    }

    fn laid_out(style: &ResolvedTextStyle, height: f32, value: &str) -> MTextLayout {
        layout_mtext(&MTextRenderOpts {
            layer_color: None,
            columns: Default::default(),
            value,
            insertion: [0.0, 0.0, 0.0],
            height,
            rect_w: 0.0,
            rotation: 0.0,
            style,
            attach_h_anchor: 0.0,
            v_anchor: MTextVAnchor::Top,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: false,
            break_long_words: false,
        })
    }

    /// An italic typeface leans in the stroke font that stands in for it, as
    /// that one has no italics of its own; in the font of anything missing it
    /// stays upright (measured).
    #[test]
    fn a_stroke_stand_in_leans_for_its_italics() {
        let (style, height) = style(false, "lean");
        let oblique = |font: &str, italic, oblique_rad| {
            let font = Some(font.to_string());
            let state = RunState {
                font,
                italic,
                oblique_rad,
                ..Default::default()
            };
            RunFormat::new(&state, &style, height).oblique
        };
        assert!((oblique("iso3098", true, None) - 15_f32.to_radians()).abs() < 1e-6);
        assert_eq!(oblique("iso3098", true, Some(0.5)), 0.5);
        assert_eq!(oblique("iso3098", false, None), 0.0);
        assert_eq!(oblique("Ocs Nowhere", true, None), 0.0);
    }

    /// The text of one format goes on by its advances; the one after it starts
    /// past its ink, which a slant takes further: an SHX font by its strokes, a
    /// TrueType one by its box. The line starts where its first letter does.
    #[rstest]
    #[case("AI", &[-2.0], 10.0)]
    #[case("A{\\C1;I}", &[-2.0, 6.0], 10.0)]
    #[case("A{\\H1x;I}", &[-2.0, 6.0], 10.0)]
    #[case("\\Q45;I A", &[-4.0, 10.0], 16.0)]
    #[case("\\Q45;I{\\C1;A}", &[-4.0, 8.0], 14.0)]
    #[case("\\Q45;I {\\C1;A}", &[-4.0, 10.0], 16.0)]
    fn an_shx_run_starts_past_the_ink_before_it(
        #[case] value: &str,
        #[case] want: &[f32],
        #[case] width: f32,
    ) {
        let name: String = value.chars().filter(char::is_ascii_alphanumeric).collect();
        let (got, wide) = pens(&style(false, &format!("run {name} {}", value.len())), value);
        assert!(
            near(&got, want) && near(&[wide], &[width]),
            "{got:?} {wide}"
        );
    }

    #[rstest]
    #[case("AA", &[-1.0], 10.0)]
    #[case("A{\\C1;A}", &[-1.0, 5.0], 10.0)]
    #[case("F{\\C1;A}", &[-0.5, 3.5], 8.5)]
    #[case("\\Q45;A{\\C1;A}", &[-1.0, 12.0], 24.0)]
    // A raised letter leans as if it lay on the baseline.
    #[case("\\Q45;-{\\C1;A}", &[-1.0, 5.0], 17.0)]
    // Leaning back, what hangs under the baseline is what reaches the farthest.
    #[case("\\Q-45;J{\\C1;A}", &[0.0, 3.0], 8.0)]
    fn a_true_type_run_starts_past_the_box_before_it(
        #[case] value: &str,
        #[case] want: &[f32],
        #[case] width: f32,
    ) {
        let codes: String = value.bytes().map(|b| b.to_string()).collect();
        let (got, wide) = pens(&style(true, &format!("Run {codes}")), value);
        assert!(
            near(&got, want) && near(&[wide], &[width]),
            "{got:?} {wide}"
        );
    }

    /// A run of nothing but blanks makes its line start at its pen instead of
    /// at its first letter; the line is no wider for it.
    #[test]
    fn a_run_of_blanks_starts_its_line_at_the_pen() {
        let style = style(false, "blank run");
        assert_eq!(pens(&style, "A B"), (vec![-2.0, 12.0], 18.0));
        assert_eq!(pens(&style, "A{\\C1; }B"), (vec![0.0, 14.0], 18.0));
    }

    /// A line that holds nothing is as high as a letter of the format its
    /// paragraph ends in, with the lines along that one; a blank typed on it
    /// leaves them out.
    #[rstest]
    #[case("A\\P\\PA", 13.0 / 3.0)]
    #[case("A\\P{\\O\\P}A", 13.0 / 3.0 + 0.2)]
    #[case("A\\P{\\H2x;\\O\\P}A", 17.0 / 3.0 + 0.4)]
    #[case("A\\P{\\O }\\PA", 13.0 / 3.0)]
    #[case("A\\P{\\O}\\PA", 13.0 / 3.0)]
    #[case("A\\P\\P", 8.0 / 3.0)]
    #[case("A\\P\\L\\P", 8.0 / 3.0 + 0.2)]
    #[case("A\\P{\\L \\P}", 8.0 / 3.0)]
    fn an_empty_line_counts_as_a_letter_of_its_format(#[case] value: &str, #[case] want: f32) {
        let (style, height) = style(false, "empty line");
        let [_, bottom, _, top] = laid_out(&style, height, value).block;
        assert!(
            near(&[top - bottom], &[want * height]),
            "{value}: {}",
            (top - bottom) / height
        );
    }

    /// A tracking multiplies the advances of an SHX font, though the last
    /// letter of a run keeps its own when the next run follows a tight one. In
    /// a TrueType font every letter gets a share of the average width, here
    /// 500, the line's last one too.
    #[test]
    fn tracking_moves_the_letters_apart() {
        let shx = style(false, "tracking");
        assert_eq!(pens(&shx, "\\T2;AB"), (vec![-2.0], 20.0));
        assert_eq!(pens(&shx, "\\T2;AB\\T1;I"), (vec![-2.0, 30.0], 34.0));
        assert_eq!(pens(&shx, "\\T0.75;AB\\T1;I"), (vec![-2.0, 12.0], 16.0));
        // A blank advances 6, or 4.5 as tight as this, but those that a run
        // opens with keep their whole advance.
        assert_eq!(pens(&shx, "\\T0.75;A B"), (vec![-2.0, 8.5], 14.5));
        assert_eq!(pens(&shx, "\\T0.75;  AB"), (vec![12.0], 24.0));
        assert_eq!(pens(&shx, "A{\\T0.75; B}"), (vec![-2.0, 12.0], 18.0));
        assert_eq!(pens(&shx, "{\\T0.75; }AB"), (vec![6.0], 20.0));
        let bars = style(true, "Tracking");
        let (got, wide) = pens(&bars, "\\T2;AA\\T1;A");
        assert!(
            near(&got, &[-1.0, 21.0]) && near(&[wide], &[26.0]),
            "{got:?} {wide}"
        );
        let (_, wide) = pens(&bars, "\\T2;AA");
        assert!(near(&[wide], &[20.0]), "{wide}");
        // The share is whole units of the font: 50 for a tracking of 50.75.
        let (_, wide) = pens(&bars, "\\T1.1015;AA");
        assert!(near(&[wide], &[11.0]), "{wide}");
    }

    /// The halves of a stack go by their ink: both at the left, each centred on
    /// the rule, one after the other, or by the character they share. The slot
    /// leaves the right bearing of a digit after it, 3 here.
    #[rstest]
    #[case("A", "B", StackKind::Limits, 0.0, [-2.0, 0.0], 6.0)]
    #[case("A", "", StackKind::Limits, 0.0, [-2.0, 0.0], 4.0)]
    #[case("A", "B", StackKind::Fraction, 0.0, [-1.0, 0.0], 6.0)]
    #[case("A", "B", StackKind::Diagonal, 0.0, [-2.0, 4.0 + 8.0 / 3.0], 10.0 + 8.0 / 3.0)]
    #[case("AB", "B", StackKind::Aligned('B'), 0.0, [-2.0, 6.0], 12.0)]
    #[case("A", "B", StackKind::Aligned('B'), 0.0, [-2.0, 0.0], 6.0)]
    // A half that opens with a blank goes by its pen, one that ends with a
    // blank does without it.
    #[case(" A", "B ", StackKind::Limits, 0.0, [0.0, 0.0], 11.0)]
    // `I`, a stroke 8 high and 4 from its pen, leans back to 4 before it and is
    // moved in, or leans out past its advance (measured).
    #[case("I", "A", StackKind::Limits, -45.0, [4.0, -2.0], 4.0)]
    #[case(" I", "A", StackKind::Limits, 45.0, [0.0, -2.0], 15.0)]
    fn stack_halves_go_by_their_ink(
        #[case] upper: &str,
        #[case] lower: &str,
        #[case] kind: StackKind,
        #[case] degrees: f32,
        #[case] want: [f32; 2],
        #[case] right: f32,
    ) {
        let name = format!("stack-{upper}-{lower}-{kind:?}").replace(['(', ')', '\'', ' '], "_");
        let (style, height) = style(false, &name);
        let mut format = RunFormat::upright(&style.font_name, height, 1.0);
        format.oblique = degrees.to_radians();
        let room = measure_stack(&format, upper, lower, kind);
        assert!(near(&room.pens, &want), "{:?}", room.pens);
        assert!(
            near(&[room.right, room.advance], &[right, right + 3.0]),
            "{room:?}"
        );
    }

    /// A half is as high as its ink. The box of one that opens with a blank, as a
    /// zero under a tolerance does, starts on the baseline (measured).
    #[test]
    fn a_blank_takes_the_box_of_a_half_to_the_baseline() {
        let (style, height) = style(false, "tolerance");
        let format = RunFormat::upright(&style.font_name, height, 1.0);
        let rows = |half| measure_stack(&format, half, half, StackKind::Limits).rows;
        assert_eq!([rows("-").upper, rows("-").lower], [0.0; 2]);
        assert_eq!([rows(" -").upper, rows(" -").lower], [3.0; 2]);
    }

    /// An index, a stack with nothing in its upper half, is drawn in the TrueType
    /// font of its text, but counts in the length of its line in the font of the
    /// style `Standard`; a power counts as it is drawn (measured).
    #[test]
    fn an_index_counts_in_the_font_of_the_standard_style() {
        let mut bars = style(true, "Index");
        bars.0.files = bear_standard_style().files;
        let bear = bars.0.standard_font().expect("the font of the style");
        let [own, lent] = [&bars.0.font_name, &bear].map(|font| {
            let format = RunFormat::upright(font, bars.1, 1.0);
            measure_stack(&format, "A", "", StackKind::Limits)
        });
        let ends_there = lent.right - own.right;
        let goes_on = lent.advance - own.advance;
        assert!(goes_on.abs() > 0.1, "{lent:?}");
        for (tail, longer) in [("", ends_there), ("A", goes_on)] {
            let (power, drawn) = pens(&bars, &format!("A\\SA^;{tail}"));
            let (index, counted) = pens(&bars, &format!("A\\S^A;{tail}"));
            assert!(near(&index, &power), "{index:?} {power:?}");
            assert!(
                near(&[counted], &[drawn + longer]),
                "{counted} {drawn} {longer}"
            );
        }
    }

    /// Each half of a slanted TrueType stack goes by the box that leans: `A` is
    /// 4 wide and leans by its 7, `J` hangs 2 under the baseline and starts half
    /// a unit before its pen, `F` ends 1 past its advance, `-` is 3 wide and 1
    /// high. What starts before its pen is moved in, but counts no wider for it:
    /// all of them leaning back, the digit whose bearing the slot leaves after it
    /// too. The box of a half that opens with a blank starts at its pen
    /// (measured).
    #[rstest]
    #[case("J", "A", StackKind::Limits, 45.0, [2.5, -1.0], [11.0, 11.5])]
    #[case(" J", "A", StackKind::Limits, 45.0, [2.0, -1.0], [11.0, 11.5])]
    #[case(" F", "A", StackKind::Limits, 45.0, [0.0, -1.0], [12.5, 13.0])]
    #[case("-", "A", StackKind::Fraction, 45.0, [2.5, -1.0], [11.0, 11.5])]
    #[case("A", "A", StackKind::Diagonal, 45.0, [-1.0, 37.0 / 3.0], [73.0 / 3.0, 74.5 / 3.0])]
    #[case("-", "A", StackKind::Fraction, -45.0, [0.5, 6.0], [5.0, 12.0])]
    fn each_half_of_a_true_type_stack_leans_as_a_box(
        #[case] upper: &str,
        #[case] lower: &str,
        #[case] kind: StackKind,
        #[case] degrees: f32,
        #[case] pens: [f32; 2],
        #[case] ends: [f32; 2],
    ) {
        let (style, height) = style(true, &format!("Stack {kind:?} {degrees}"));
        let mut format = RunFormat::upright(&style.font_name, height, 1.0);
        format.oblique = degrees.to_radians();
        let room = measure_stack(&format, upper, lower, kind);
        assert!(near(&room.pens, &pens), "{:?}", room.pens);
        assert!(near(&[room.right, room.advance], &ends), "{room:?}");
    }

    /// A TrueType letter that hangs above the baseline is as tall as if it lay
    /// on it, and one below the baseline deepens its line, no further than the
    /// line box of its font; an overline and an underline make room for
    /// themselves, in any font.
    #[rstest]
    #[case("-", RunState::default(), [7.0, 0.0])]
    #[case("J", RunState::default(), [7.0, 2.0])]
    #[case("|", RunState::default(), [10.0, 2.5])]
    #[case("A", RunState { overline: true, ..Default::default() }, [8.4, 0.0])]
    #[case("A", RunState { underline: true, ..Default::default() }, [7.0, 1.4])]
    #[case("J", RunState { underline: true, ..Default::default() }, [7.0, 2.0])]
    #[case(" ", RunState { overline: true, ..Default::default() }, [7.0, 0.0])]
    fn a_line_holds_its_letters_and_the_lines_along_them(
        #[case] text: &str,
        #[case] state: RunState,
        #[case] want: [f32; 2],
    ) {
        let [ascent, descent] = want;
        let name = format!(
            "Content {} {} {}",
            text.as_bytes()[0],
            state.overline,
            state.underline
        );
        let (style, height) = style(true, &name);
        let mut formats = Formats::new(&style, height);
        let format = formats.of(&state);
        let atom = LayoutAtom {
            room: measure(&formats[format], text),
            kind: match text {
                " " => AtomKind::Space,
                _ => AtomKind::Word(text.to_string()),
            },
            format,
            run: 0,
            char_offset: 0,
            breaks: true,
        };
        let (content, letters) = line_content(&[atom], &formats, format);
        let depth = ascent + height / 3.0;
        assert!(
            near(
                &[content.ascent, content.depth, content.descent],
                &[ascent, depth, descent]
            ),
            "{content:?}"
        );
        assert_eq!(letters, height);
    }

    /// The pieces a paragraph in `style` cuts `text` into, each after the name
    /// of its font, without the mark that a typeface nobody installed ends in.
    fn cut(style: &ResolvedTextStyle, text: &str) -> Vec<(String, String)> {
        let mut formats = Formats::new(style, 1.0);
        let run = MTextRun {
            kind: MTextRunKind::Glyphs(text.to_string()),
            state: RunState::default(),
        };
        let pieces = formats.pieces(&run);
        let piece = |(format, kind): &(usize, Cow<MTextRunKind>)| {
            let MTextRunKind::Glyphs(text) = kind.as_ref() else {
                panic!("{kind:?}");
            };
            let font = formats[*format].font.trim_end_matches(sysfont::STYLE_SEP);
            (font.to_string(), text.clone())
        };
        pieces.iter().map(piece).collect()
    }

    #[rstest]
    #[case("A\u{2013}A", &["A", "\u{2013}", "A"])]
    #[case("A \u{2013} A", &["A ", "\u{2013} ", "A"])]
    // A no-break space goes with the text.
    #[case("A\u{2013}\u{A0}A", &["A", "\u{2013}", "\u{A0}A"])]
    #[case("\u{416}\u{A0}\u{416}", &["\u{416}", "\u{A0}", "\u{416}"])]
    // After a sign of the symbol menu the text goes on in its own font, and a
    // blank there goes with what follows it.
    #[case("A\u{B2} A", &["A", "\u{B2}", " A"])]
    #[case(" \u{2013}A", &[" \u{2013}", "A"])]
    #[case("AB 0.C", &["AB 0.C"])]
    fn a_paragraph_borrows_what_its_font_lacks(#[case] text: &str, #[case] want: &[&str]) {
        let style = bear_shx_style();
        // The computer may have none of the fonts that lend.
        let Some(dash) = ttf_glyph::lender('\u{2013}', None, None) else {
            return;
        };
        let cyrillic = ttf_glyph::lender('\u{416}', None, None).unwrap_or(&style.font_name);
        let Some(sign) = ttf_glyph::lender('\u{B2}', None, None).filter(|name| *name != dash)
        else {
            return;
        };
        let want: Vec<(String, String)> = want
            .iter()
            .map(|piece| {
                let font = match piece.trim_start().chars().next() {
                    Some('\u{2013}') => dash.to_string(),
                    Some('\u{416}') => cyrillic.to_string(),
                    Some('\u{B2}') => sign.to_string(),
                    _ => style.font_name.clone(),
                };
                (font, piece.to_string())
            })
            .collect();
        assert_eq!(cut(&style, text), want);
    }

    /// The typeface that lent the last sign goes on lending what it has, once a
    /// letter of the font of the text has come between. Only the font itself tells
    /// what that is.
    #[rstest]
    #[case("A\u{B2}A\u{2013}A", &["", "ISOCPEUR", "", "ISOCPEUR", ""])]
    #[case("A\u{B2} \u{2013} A", &["", "ISOCPEUR", ""])]
    fn a_typeface_goes_on_lending(#[case] text: &str, #[case] want: &[&str]) {
        if !sysfont::has_family("ISOCPEUR") {
            return;
        }
        let style = bear_shx_style();
        let got: Vec<String> = cut(&style, text)
            .into_iter()
            .map(|(font, _)| font)
            .collect();
        let want = want.iter().map(|name| match *name {
            "" => style.font_name.as_str(),
            name => name,
        });
        assert!(want.eq(got.iter().map(String::as_str)), "{got:?}");
    }

    /// The drawing was laid out for the big font it names, so the stand-in of
    /// an ideograph keeps the room it has there.
    #[rstest]
    fn an_ideograph_of_a_big_font_that_is_nowhere_is_not_borrowed(
        #[values(false, true)] lacks_big: bool,
    ) {
        let mut style = bear_shx_style();
        style.files.lacks_big = lacks_big;
        let Some(lender) = ttf_glyph::lender('\u{4E2D}', None, None) else {
            return;
        };
        let font = if lacks_big { &style.font_name } else { lender };
        let want = [(style.font_name.as_str(), "A"), (font, "\u{4E2D}")];
        let want = want.map(|(font, piece)| (font.to_string(), piece.to_string()));
        assert_eq!(cut(&style, "A\u{4E2D}"), want);
    }

    #[test]
    fn a_borrowed_character_takes_its_own_room() {
        let style = (bear_shx_style(), 9.0);
        // One that is known but not installed lends it in the room it has there.
        let lender = ttf_glyph::lender('\u{2014}', None, None)
            .map(|name| Face::resolve(&format!("{name}{}", sysfont::STYLE_SEP)));
        let Some(dash) = lender.as_ref().and_then(|face| face.glyph('\u{2014}')) else {
            return;
        };
        let right = dash
            .extent
            .iter()
            .map(|p| p[0])
            .fold(dash.advance, f32::max);
        let (pens, _) = pens(&style, "A\u{2014}A");
        // The line hangs from the ink of its first letter, a quarter in.
        assert!(
            near(&pens, &[-2.25, 6.75, 6.75 + right]),
            "{pens:?} {right}"
        );
    }

    /// A wide blank counts as a dot at its pen, so the last one of a line adds
    /// nothing to its length: the ideographic ones here, of a font of its own
    /// that has them 10 wide, after `A`, 6 wide and in by 1.
    #[rstest]
    #[case("A\u{3000}", 5.0)]
    #[case("A\u{3000}\u{3000}", 15.0)]
    #[case("\u{3000}A", 15.0)]
    fn a_wide_blank_counts_as_a_dot(#[case] value: &str, #[case] width: f32) {
        let bar = |ch| Letter::bar(ch, (100, 0), (500, 700));
        let blank = Letter {
            ch: Some('\u{3000}'),
            advance: 1000,
            ..Letter::default()
        };
        let letters = vec![bar(None), bar(Some('A')), blank];
        let codes: String = value
            .chars()
            .map(|ch| format!(" {:x}", u32::from(ch)))
            .collect();
        let name = format!("Ocs Wide{codes}");
        let style = ResolvedTextStyle {
            font_name: TestFont::new(&name, letters).register(&format!("{name}.ttf")),
            width_factor: 1.0,
            ..Default::default()
        };
        let (_, wide) = pens(&(style, 7.0), value);
        assert!(near(&[wide], &[width]), "{wide}");
    }

    /// `F` and the letters like it reach 1 past the 3 they advance: a run after
    /// them starts there, and only there.
    #[rstest]
    #[case("FF", &[0.0], 7.0)]
    #[case("F\u{3A9}F", &[0.0], 10.0)]
    #[case("F\u{416}F", &[0.0, 4.0, 8.0], 12.0)]
    #[case("F\u{416}\u{416}", &[0.0, 4.0], 11.0)]
    #[case("\u{416} F", &[0.0, 5.0], 9.0)]
    #[case("\u{416}F", &[0.0, 4.0], 8.0)]
    fn cyrillic_makes_runs_of_its_own(
        #[case] value: &str,
        #[case] want: &[f32],
        #[case] width: f32,
    ) {
        let bar = |ch| Letter {
            advance: 300,
            ..Letter::bar(ch, (0, 0), (400, 700))
        };
        let blank = Letter {
            ch: Some(' '),
            advance: 200,
            ..Letter::default()
        };
        let mut letters: Vec<Letter> = [Some('A'), Some('F'), Some('\u{3A9}'), Some('\u{416}')]
            .into_iter()
            .map(bar)
            .collect();
        letters.insert(0, bar(None));
        letters.push(blank);
        let name = format!(
            "Ocs Cyrillic {:x}",
            value.chars().map(u32::from).sum::<u32>()
        );
        let style = ResolvedTextStyle {
            font_name: TestFont::new(&name, letters).register(&format!("{name}.ttf")),
            width_factor: 1.0,
            ..Default::default()
        };
        let (pens, got) = pens(&(style, 7.0), value);
        assert!(
            near(&pens, want) && near(&[got], &[width]),
            "{pens:?} {got}"
        );
    }
}
