use std::borrow::Cow;

use document::types::aci_table::aci_to_rgb;
use document::Document;

use crate::display::render_entity::{GlyphRun, TextStroke};
use crate::entities::mtext_break::{BreakKind, Breaks};
use crate::entities::mtext_columns::FlowLine;
pub use crate::entities::mtext_columns::{
    clamp_mtext_column_count, MTextColumns, MAX_MTEXT_COLUMNS,
};
use crate::entities::mtext_line::{line_box, LineBox, Spacing};
use crate::entities::mtext_run::{
    char_cells, line_content, measure, place_line, AtomKind, FontKind, Formats,
    LayoutAtom, PlacedLine, RunFormat, Spread, StackKind,
};
use crate::entities::mtext_source;
use crate::entities::mtext_tabs::{FillingPen, Tabs};
use crate::text::font_face::{Face, BIG_FONT_SEP};
use crate::text::font_name::FontFiles;
use crate::text::lff;
use crate::text::signs::{Sign, Signs};

/// `font_name` in bold / italic when it is a TrueType family (see
/// `sysfont::styled_family`); `None` for a stroke font or a big-font pairing —
/// bold stroke text keeps its wider pen, italic its slant.
pub fn styled_font(font_name: &str, bold: bool, italic: bool) -> Option<String> {
    if !(bold || italic) || font_name.contains(BIG_FONT_SEP) {
        return None;
    }
    match Face::resolve(font_name) {
        Face::Ttf { family, .. } => {
            crate::text::sysfont::styled_family(&family, bold, italic)
        }
        // A typeface that is not here has a room for its bold letters too.
        face @ Face::Fitted(_) if face.is_typeface() => {
            Some(crate::text::sysfont::with_style(font_name, bold, italic))
        }
        _ => None,
    }
}

/// Italic bit of a text style's TrueType typeface flags.
pub const TTF_FLAG_ITALIC: i32 = 0x0100_0000;
/// Bold bit of a text style's TrueType typeface flags.
pub const TTF_FLAG_BOLD: i32 = 0x0200_0000;

#[derive(Clone, Default)]
pub struct ResolvedTextStyle {
    pub font_name: String,
    pub width_factor: f32,
    pub oblique_angle: f32,
    pub is_backward: bool,
    pub is_upside_down: bool,
    pub is_vertical: bool,
    /// Where the fonts named inside a text are looked for.
    pub files: FontFiles,
}

impl ResolvedTextStyle {
    /// The font of the drawing's style `Standard`.
    pub fn standard_font(&self) -> Option<String> {
        style_font(self.files.standard.as_deref()?, &self.files)
    }
}

pub fn resolve_text_style(style_name: &str, document: &Document) -> ResolvedTextStyle {
    let style = document.text_styles.iter().find(|entry| {
        entry.name.eq_ignore_ascii_case(style_name)
            || (style_name.trim().is_empty() && entry.name.eq_ignore_ascii_case("Standard"))
    });
    resolve_style(style, style_name, document)
}

/// [`resolve_text_style`] for multiline text (MTEXT, multileader and table
/// cell text): a style's Backward and Upside down settings turn single-line
/// text only and leave multiline text as it is (#5661).
pub fn resolve_mtext_style(
    style_name: &str,
    document: &Document,
) -> ResolvedTextStyle {
    ResolvedTextStyle {
        is_backward: false,
        is_upside_down: false,
        ..resolve_text_style(style_name, document)
    }
}

/// [`resolve_text_style`] for a style record that need not be stored yet,
/// such as the style manager's unapplied draft. Its fonts are looked up next
/// to `document`.
pub fn resolve_text_style_record(
    style: &document::tables::TextStyle,
    document: &Document,
) -> ResolvedTextStyle {
    resolve_style(Some(style), &style.name, document)
}

/// The font that `style` names, if it does.
fn style_font(style: &document::tables::TextStyle, files: &FontFiles) -> Option<String> {
    // A TrueType style: its typeface in the bold and the italic its flags ask
    // for. Its font file does not count then.
    if !style.true_type_font.trim().is_empty() {
        let font = files.typeface(&style.true_type_font);
        let bold = style.true_type_font_flags & TTF_FLAG_BOLD != 0;
        let italic = style.true_type_font_flags & TTF_FLAG_ITALIC != 0;
        return Some(styled_font(&font, bold, italic).unwrap_or(font));
    }
    // Any other one a font *file*: `romans.shx`, `GOST2304_TypeA.ttf`,
    // sometimes with a directory.
    (!style.font_file.trim().is_empty()).then(|| files.file(&style.font_file))
}

fn resolve_style(
    style: Option<&document::tables::TextStyle>,
    style_name: &str,
    document: &Document,
) -> ResolvedTextStyle {
    let mut files = FontFiles::of(document);
    let font_name = style.and_then(|style| style_font(style, &files)).unwrap_or_else(|| {
        // The name of a style without a font, or of one that is not there,
        // may be the name of a font.
        match style.map_or(style_name, |style| &style.name).trim() {
            "" => "Standard".to_string(),
            name if lff::is_builtin(name) => name.to_string(),
            name => files.typeface(name),
        }
    });
    let font_name = match style {
        Some(style) => files.with_big_font(font_name, &style.big_font_file),
        None => font_name,
    };
    files.lacks_big = style.is_some_and(|style| !style.big_font_file.trim().is_empty())
        && !font_name.contains(BIG_FONT_SEP);

    ResolvedTextStyle {
        font_name,
        width_factor: style.map(|s| s.width_factor as f32).unwrap_or(1.0),
        oblique_angle: style.map(|s| s.oblique_angle as f32).unwrap_or(0.0),
        is_backward: style.map(|s| s.is_backward()).unwrap_or(false),
        is_upside_down: style.map(|s| s.is_upside_down()).unwrap_or(false),
        is_vertical: style.map(|s| s.is_vertical).unwrap_or(false),
        files,
    }
}

pub struct TextLocalBounds {
    /// Inked extent (glyph strokes only) — drives vertical alignment, where
    /// the cap / baseline geometry is what matters.
    pub ink_min: [f32; 2],
    pub ink_max: [f32; 2],
    /// Pen advance along the baseline, including leading / trailing spaces and
    /// inter-glyph spacing. Drives horizontal alignment so spaces in the string
    /// keep their width instead of collapsing to the first / last inked glyph.
    pub advance: f32,
}

pub fn text_local_bounds(
    font_name: &str,
    text: &str,
    height: f32,
    width_factor: f32,
    oblique_angle: f32,
) -> Option<TextLocalBounds> {
    if text.is_empty() || height <= 0.0 {
        return None;
    }

    let face = Face::resolve(font_name);
    let scale = height / 9.0;
    let wf = width_factor.abs().clamp(0.01, 100.0);
    let ob = oblique_angle.tan();
    let mut cursor_x = 0.0_f32;
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;

    let shaping_family = face.ttf_family().or_else(|| face.shaping_family(text));
    if let Some(family) = shaping_family {
        if let Some(run) = crate::text::ttf_glyph::shape_run(family, text) {
            let advance = run.advance * scale * wf;
            for g in &run.glyphs {
                for stroke in &g.strokes {
                    for &[gx, gy] in stroke {
                        let sx = gx * scale * wf + gy * scale * ob;
                        let sy = gy * scale;
                        min_x = min_x.min(sx);
                        max_x = max_x.max(sx);
                        min_y = min_y.min(sy);
                        max_y = max_y.max(sy);
                    }
                }
            }
            if min_x.is_finite() && min_y.is_finite() && max_x.is_finite() && max_y.is_finite() {
                return Some(TextLocalBounds {
                    ink_min: [min_x, min_y],
                    ink_max: [max_x, max_y],
                    advance,
                });
            } else if advance > 0.0 {
                return Some(TextLocalBounds {
                    ink_min: [0.0, 0.0],
                    ink_max: [advance, height],
                    advance,
                });
            }
        }
    }

    for ch in text.chars() {
        if ch == ' ' {
            cursor_x += face.word_spacing();
            continue;
        }
        match face.glyph(ch) {
            Some(glyph) => {
                for stroke in &glyph.strokes {
                    for &[gx, gy] in stroke {
                        let sx = (cursor_x + gx) * scale * wf + gy * scale * ob;
                        let sy = gy * scale;
                        min_x = min_x.min(sx);
                        max_x = max_x.max(sx);
                        min_y = min_y.min(sy);
                        max_y = max_y.max(sy);
                    }
                }
                cursor_x += glyph.advance + face.spacing_after(ch);
            }
            None => {
                cursor_x += 6.0 + face.letter_spacing();
            }
        }
    }

    // Pen advance is measured at the baseline, so oblique shear (which skews x
    // only by gy) does not enter it. Valid even for an all-space string.
    let advance = cursor_x * scale * wf;

    if min_x.is_finite() && min_y.is_finite() && max_x.is_finite() && max_y.is_finite() {
        Some(TextLocalBounds {
            ink_min: [min_x, min_y],
            ink_max: [max_x, max_y],
            advance,
        })
    } else {
        None
    }
}

/// Each character's [left, right] pen cell along a TEXT line (DXF specials
/// already resolved), measured as [`text_local_bounds`] lays the line out:
/// the shaper's glyph cells for a TrueType font or a script that needs
/// shaping, else the stroke font's advances.
pub fn text_char_cells(
    font_name: &str,
    text: &str,
    height: f32,
    width_factor: f32,
) -> Vec<(f32, f32)> {
    let face = Face::resolve(font_name);
    let scale = height / 9.0;
    let wf = width_factor.abs().clamp(0.01, 100.0);
    let shaping_family = face.ttf_family().or_else(|| face.shaping_family(text));
    if let Some(run) =
        shaping_family.and_then(|family| crate::text::ttf_glyph::shape_run(family, text))
    {
        return crate::text::ttf_glyph::char_cells(&run, text)
            .into_iter()
            .map(|(x0, x1)| (x0 * scale * wf, x1 * scale * wf))
            .collect();
    }
    let mut cursor = 0.0_f32;
    text.chars()
        .map(|ch| {
            let advance = if ch == ' ' {
                face.word_spacing()
            } else {
                match face.glyph(ch) {
                    Some(glyph) => glyph.advance + face.spacing_after(ch),
                    None => 6.0 + face.letter_spacing(),
                }
            };
            let cell = (cursor * scale * wf, (cursor + advance) * scale * wf);
            cursor += advance;
            cell
        })
        .collect()
}

/// The characters a TEXT value spells, its `%%` signs read and the lines along
/// them left out.
pub fn resolve_dxf_special_chars(s: &str) -> String {
    let shown = |sign| match sign {
        Sign::Char(ch) => Some(ch),
        Sign::Line(_) => None,
    };
    Signs(s).filter_map(shown).collect()
}

// ──────────────────────────────────────────────────────────────────────────
// Rich MTEXT parser — full inline format-code coverage
//
// Recognised codes (DXF MTEXT inline):
//   Escapes:  \\  \{  \}  \~  \t  \P  \n  \N  \U+XXXX  \u+XXXX
//   Toggles:  \L\l  \O\o  \K\k  (underline / overline / strike)
//   State:    \H<v>[x];  \W<v>[x];  \Q<v>;  \T<v>[x];  \A<n>;
//             \C<aci>;   \c<rgb>;
//             \f<name>|b<0/1>|i<0/1>|c<n>|p<n>;   \F<file>;
//             \M+<n>;    \X   \S<u><sep><l>;
//   Paragraph: \p[xi<v>,l<v>,r<v>,q[lcrjd],t<positions>,s<v>...];
//   Scope:    { ... }   push/pop full state
// ──────────────────────────────────────────────────────────────────────────

/// Paragraph alignment encoded inline via `\p...q[lcrjd]...;`.
/// `Justify` spreads the words of a line, `Distribute` its letters too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParagraphAlign {
    Left,
    Center,
    Right,
    Justify,
    Distribute,
}

/// Inline colour override (`\C` ACI or `\c` 24-bit true colour). Resolved to
/// linear RGB at render time via the document's ACI table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InlineColor {
    Aci(u8),
    True([f32; 3]),
    /// `\C256;`: the entity's layer colour.
    ByLayer,
}

/// How a tab stop sets the text after its tab, up to the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabKind {
    Left,
    Center,
    Right,
    /// The text places its first such character there, or its end when it has
    /// none.
    Decimal(char),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabStop {
    pub position: f32,
    pub kind: TabKind,
}

/// The characters a paragraph sets in runs of their own: some scripts even in a
/// font that has all of them (measured).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunScript {
    /// Latin, Greek, digits, punctuation and everything else.
    #[default]
    Common,
    /// The same, out of a typeface that lends them to the font of the text.
    Lent,
    Cyrillic,
    /// Ideographs, kana and Hangul with their punctuation.
    EastAsian,
}

impl RunScript {
    pub fn of(ch: char) -> Self {
        match ch {
            '\u{0}'..='\u{3FF}' => Self::Common,
            '\u{400}'..='\u{52F}' => Self::Cyrillic,
            _ if crate::text::ttf_glyph::is_full_width(ch) => Self::EastAsian,
            _ => Self::Common,
        }
    }
}

/// Per-run formatting state. All fields are multipliers / overrides relative
/// to the entity-level defaults; `mtext_run::RunFormat` composes them with the
/// resolved text style.
#[derive(Clone, Debug, PartialEq)]
pub struct RunState {
    /// Multiplier on entity text height (`\H<v>x;` → ×v; `\H<v>;` → v / entity_h)
    pub height_mul: f32,
    /// Multiplier on the (signed) style width-factor (`\W<v>;` → v / style's,
    /// `\W<v>x;` → ×v)
    pub width_mul: f32,
    /// Slant in radians that replaces the style's (`\Q<deg>;`)
    pub oblique_rad: Option<f32>,
    /// Letter tracking factor (`\T<v>;`), see `Face::step`
    pub tracking: f32,
    /// Vertical alignment of the run within its line box (0=baseline / 1=center
    /// / 2=top). Mainly used for fractions and superscript-like layout (`\A`).
    pub valign: u8,
    pub script: RunScript,
    /// Font-name override, `None` ⇒ inherit the resolved style font.
    pub font: Option<String>,
    /// `font` names a font file (`\F`), and its big font after a comma, not a
    /// typeface (`\f`).
    pub font_file: bool,
    /// Colour override, `None` ⇒ inherit entity colour.
    pub color: Option<InlineColor>,
    pub underline: bool,
    pub overline: bool,
    pub strike: bool,
    /// Bold run — in a TrueType family's bold, or a wider SDF pen (thicker
    /// strokes) for a stroke font.
    pub bold: bool,
    /// Italic run — in a TrueType family's italic, or a slant for the stroke
    /// font that stands in for one.
    pub italic: bool,
}

impl Default for RunState {
    fn default() -> Self {
        Self {
            height_mul: 1.0,
            width_mul: 1.0,
            oblique_rad: None,
            tracking: 1.0,
            valign: 0,
            script: RunScript::Common,
            font: None,
            font_file: false,
            color: None,
            underline: false,
            overline: false,
            strike: false,
            bold: false,
            italic: false,
        }
    }
}

#[derive(Clone, Debug)]
pub enum MTextRunKind {
    /// Renderable glyph text (DXF specials resolved, decoration markers stripped).
    Glyphs(String),
    /// `\t` — jump the cursor to the next tab stop (or default tab interval).
    /// Handled in the layout matches but not emitted by the parser yet.
    #[allow(dead_code)]
    Tab,
    /// A `\S` stack: `numerator` over `denominator`, sharing one horizontal
    /// slot. Either half may be empty.
    Stack {
        numerator: String,
        denominator: String,
        kind: StackKind,
    },
}

/// The characters a stack counts as, for the caret and the glyph boxes: its
/// halves and the sign between them. The blank after a `^` belongs to the lower
/// half but is no character of its own.
pub fn stack_characters(numerator: &str, denominator: &str, kind: StackKind) -> String {
    let lower = match kind {
        StackKind::Limits => denominator.strip_prefix(' ').unwrap_or(denominator),
        _ => denominator,
    };
    let sign = if lower.is_empty() { "" } else { "/" };
    format!("{numerator}{sign}{lower}")
}

#[derive(Clone, Debug)]
pub struct MTextRun {
    pub kind: MTextRunKind,
    pub state: RunState,
}

/// One paragraph of MTEXT after parsing. Each line is a sequence of runs that
/// share text content + a snapshot of formatting state, plus paragraph-level
/// layout (alignment, indents, tab stops). `\P` / `\n` / `\N` start a new
/// line; paragraph properties carry forward until the next `\p...;` block.
#[derive(Clone, Debug, Default)]
pub struct MTextLine {
    pub runs: Vec<MTextRun>,
    pub align: Option<ParagraphAlign>,
    pub indent_first: f32,
    pub indent_left: f32,
    pub indent_right: f32,
    pub tab_stops: Vec<TabStop>,
    /// Set when this line opened a new column (`\N`, not `\P`). Layout starts a
    /// fresh column here when the entity defines any; with no columns it reads
    /// as a plain line break, which is what `\N` degrades to anyway.
    pub starts_column: bool,
    /// Blank space above the paragraph, in drawing units (`\p…b#;`). Widens
    /// the gap before the paragraph's first line so stacked paragraphs read
    /// apart.
    pub space_before: f32,
    /// Blank space below the paragraph, in drawing units (`\p…a#;`).
    pub space_after: f32,
    /// Per-paragraph line spacing (`\psm#`, `\pse#`, `\psa#`), overriding the
    /// entity-level factor for this paragraph's own lines.
    pub line_spacing: Option<ParaLineSpacing>,
    /// The format in force where the paragraph ends: its line goes by the
    /// height of that one, and by the lines along it, when it holds nothing.
    pub end: RunState,
}

/// A paragraph's own line-spacing rule, overriding the entity's DXF-44 factor
/// for that paragraph (see `mtext_line::Spacing`).
#[derive(Clone, Copy, Debug)]
pub enum ParaLineSpacing {
    /// `sm#`: a multiple of what each line holds.
    Multiple(f32),
    /// `se#`: this room for every line, in drawing units.
    Exact(f32),
    /// `sa#`: this room at least, in drawing units; a line holding taller text
    /// takes its own.
    AtLeast(f32),
}

/// The characters the MTEXT string `s` lays out, in order: those of its text,
/// a tab for each tab, the ones a stack shows and a line feed for each paragraph
/// break. The `vis` index of [`layout_mtext`]'s glyph boxes counts them.
pub fn mtext_visible_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for (i, para) in adapt_mtext_paragraphs(s, 1.0, 1.0).iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        for run in &para.runs {
            match &run.kind {
                MTextRunKind::Glyphs(text) => out.push_str(text),
                MTextRunKind::Tab => out.push('\t'),
                MTextRunKind::Stack { numerator, denominator, kind } => {
                    out.push_str(&stack_characters(numerator, denominator, *kind));
                }
            }
        }
    }
    out
}

/// The visible-character offset that follows the MTEXT string `s` — the
/// `vis` index [`layout_mtext`]'s glyph boxes give the first character of
/// whatever comes after `s` in a longer string.
pub fn mtext_visible_count(s: &str) -> usize {
    mtext_visible_text(s).chars().count()
}

/// Parse an MTEXT string into the layout's `Vec<MTextLine>`, using document's
/// structured `mtext_format::parse_mtext` — OCS keeps only the layout engine
/// (`layout_mtext` and callers read `MTextLine`/`RunState`), not a second MTEXT
/// inline parser.
///
/// Representation notes:
///  - The string is spelled out first as the format reads it
///    (`mtext_source::readable`); `%%d`/`%%p`/`%%c` arrive as the characters
///    they draw.
///  - `\H`: a relative factor (`\Hx`) applies directly; an absolute height is
///    divided by the entity height. See `document::…::MTextScalar`.
///  - `\W` replaces the style's width factor, `style_width`, or multiplies it.
///  - A blank paragraph is a line wherever it is, but for the one that a last
///    `\P` would open.
pub fn adapt_mtext_paragraphs(s: &str, entity_height: f32, style_width: f32) -> Vec<MTextLine> {
    use document::entities::mtext_format::{
        parse_mtext, MTextColor, MTextLineAlignment, MTextLineSpacing, MTextParagraphAlignment,
        MTextScalar, SpanProperties, StackingType,
    };

    let entity_height = entity_height.max(1e-6);
    let style_width = style_width.max(0.01);
    let doc = parse_mtext(&mtext_source::readable(s, style_width), true);
    // Paragraph indents, tab stops, spaces before and after and line rooms:
    // from a text's first `\px…;` code on, every paragraph code measures them
    // in text heights, the bare `\p…;`
    // codes after it included (one `\px` code opens the text, the paragraphs
    // after it write `\p`), whatever that first code sets: an alignment
    // (`\pxqc;`) or a line spacing (`\pxsm1.5;`) switches the units as an
    // indent does. Codes before it measure in drawing units, as a text with
    // bare codes only does (older editors and text-to-MTEXT converters,
    // which centre each line with it; #1918). The explode of a text reads
    // its codes the same way.
    let mut in_text_heights = false;

    fn map_align(a: MTextParagraphAlignment) -> Option<ParagraphAlign> {
        match a {
            MTextParagraphAlignment::Left => Some(ParagraphAlign::Left),
            MTextParagraphAlignment::Right => Some(ParagraphAlign::Right),
            MTextParagraphAlignment::Center => Some(ParagraphAlign::Center),
            MTextParagraphAlignment::Justified => Some(ParagraphAlign::Justify),
            MTextParagraphAlignment::Distributed => Some(ParagraphAlign::Distribute),
            MTextParagraphAlignment::Default => None,
        }
    }
    fn color_of(p: &SpanProperties) -> Option<InlineColor> {
        if let Some((r, g, b)) = p.color_rgb {
            return Some(InlineColor::True([
                r as f32 / 255.0,
                g as f32 / 255.0,
                b as f32 / 255.0,
            ]));
        }
        match p.color {
            Some(MTextColor::Index(n)) => Some(InlineColor::Aci(n.min(255) as u8)),
            Some(MTextColor::ByLayer) => Some(InlineColor::ByLayer),
            _ => None,
        }
    }

    // Relative `\H…x;` is a factor applied directly; absolute `\H…;` is a
    // drawing-unit height resolved against the entity height.
    let height_of = |p: &SpanProperties| match p.height {
        Some(MTextScalar::Factor(f)) => f as f32,
        Some(MTextScalar::Absolute(a)) => a as f32 / entity_height,
        None => 1.0,
    };
    let state_of = |p: &SpanProperties| {
        // `\f` names a typeface and carries its style flags; `\F` names a
        // font file and has none.
        let named = p
            .font
            .as_ref()
            .filter(|f| f.name != mtext_source::STYLE_FONT);
        let font_file = named.is_some_and(|f| !f.bold_explicit);
        let font = named.map(|f| match f.extra.first() {
            Some(big) if font_file => format!("{},{big}", f.name),
            _ => f.name.clone(),
        });
        RunState {
            height_mul: height_of(p),
            width_mul: p.width_factor.map_or(1.0, |w| w as f32 / style_width),
            oblique_rad: p.oblique_angle.map(|q| (q as f32).to_radians()),
            tracking: p.tracking.map(|t| t as f32).unwrap_or(1.0),
            valign: match p.line_align {
                Some(MTextLineAlignment::Middle) => 1,
                Some(MTextLineAlignment::Top) => 2,
                _ => 0,
            },
            script: RunScript::Common,
            font,
            font_file,
            bold: p.font.as_ref().map(|f| f.bold).unwrap_or(false),
            italic: p.font.as_ref().is_some_and(|f| f.italic),
            color: color_of(p),
            underline: p.stroke.underline(),
            overline: p.stroke.overline(),
            strike: p.stroke.strikethrough(),
        }
    };

    // Each value a `\p...;` code sets stays in force until a later `\p` sets
    // that same value again — a paragraph opened by a bare `\P` / `\N`
    // inherits them all, and `\pql;` changes the alignment only, keeping the
    // indents and tabs set before it. The parser records only the literal codes
    // (a paragraph with no `\p` carries none), so persistence is applied here:
    // without it, the second line of a centred or right column
    // (`\pxqc;col2\P≡`) would fall back to the left edge while its heading
    // stayed aligned.
    let mut lines: Vec<MTextLine> = Vec::new();
    let mut carried_align: Option<ParagraphAlign> = None;
    let mut carried_first = 0.0_f32;
    let mut carried_left = 0.0_f32;
    let mut carried_right = 0.0_f32;
    let mut carried_tabs: Vec<TabStop> = Vec::new();
    // Paragraph spacing (`b`/`a`) and line spacing (`sm`/`se`) are sticky
    // per-field: a `\p…;` block that names some codes leaves the rest at their
    // previous value, so spacing set once (`\pxb0.25;`) applies to every later
    // paragraph until re-specified. The alignment/indent carry above is
    // all-or-nothing, which would drop spacing at the first `\p` that only
    // touches alignment — so spacing is tracked independently here.
    let mut carried_sb = 0.0_f32;
    let mut carried_sa = 0.0_f32;
    let mut carried_ls: Option<ParaLineSpacing> = None;
    for para in &doc.paragraphs {
        let props = &para.properties;
        in_text_heights |= props.in_text_heights;
        let para_unit = if in_text_heights { entity_height } else { 1.0 };
        if let Some(v) = props.spacing_before {
            carried_sb = v as f32 * para_unit;
        }
        if let Some(v) = props.spacing_after {
            carried_sa = v as f32 * para_unit;
        }
        match props.line_spacing {
            Some(MTextLineSpacing::Multiple(m)) => {
                carried_ls = Some(ParaLineSpacing::Multiple(m as f32))
            }
            Some(MTextLineSpacing::Exact(e)) => {
                carried_ls = Some(ParaLineSpacing::Exact(e as f32 * para_unit))
            }
            Some(MTextLineSpacing::AtLeast(a)) => {
                carried_ls = Some(ParaLineSpacing::AtLeast(a as f32 * para_unit))
            }
            Some(MTextLineSpacing::Default) => carried_ls = None,
            None => {}
        }
        // Values are in `para_unit`, and the first-line indent is relative to
        // the left indent (a numbered list's hanging indent is `i-3,l3`:
        // number at the margin, wrapped lines 3 units in).
        if let Some(alignment) = props.alignment {
            carried_align = map_align(alignment);
        }
        if let Some(first) = props.first_line_indent {
            carried_first = first as f32 * para_unit;
        }
        if let Some(left) = props.left_margin {
            carried_left = left as f32 * para_unit;
        }
        if let Some(right) = props.right_margin {
            carried_right = right as f32 * para_unit;
        }
        if !props.tab_stops.is_empty() {
            carried_tabs = props
                .tab_stops
                .iter()
                .map(|ts| {
                    use document::entities::mtext_format::TabStop as ATab;
                    let kind = match ts {
                        ATab::Left(_) => TabKind::Left,
                        ATab::Center(_) => TabKind::Center,
                        ATab::Right(_) => TabKind::Right,
                        ATab::Decimal(_) => TabKind::Decimal('.'),
                        ATab::DecimalWithCharacter { character, .. } => {
                            TabKind::Decimal(*character)
                        }
                    };
                    TabStop {
                        position: ts.position() as f32 * para_unit,
                        kind,
                    }
                })
                .collect();
        }
        let (align, indent_first, indent_left, indent_right, tab_stops) = (
            carried_align,
            // No further out than the edge of the column (measured, #5812).
            (carried_left + carried_first).max(0.0),
            carried_left,
            carried_right,
            carried_tabs.clone(),
        );
        let mut line = MTextLine {
            align,
            starts_column: para.starts_column,
            indent_first,
            indent_left,
            indent_right,
            tab_stops,
            runs: Vec::new(),
            space_before: carried_sb,
            space_after: carried_sa,
            line_spacing: carried_ls,
            end: state_of(&para.end_properties),
        };
        for span in &para.spans {
            let state = state_of(&span.properties);
            if let Some(st) = &span.stacking {
                // `\S` stacks the two halves in one slot.
                let mut denominator = mtext_source::stack_half(&st.denominator);
                let kind = match st.stacking_type {
                    StackingType::Horizontal => StackKind::Fraction,
                    StackingType::Diagonal => StackKind::Diagonal,
                    // The lower half opens with the sign to line up on.
                    StackingType::Decimal if !denominator.is_empty() => {
                        StackKind::Aligned(denominator.remove(0))
                    }
                    _ => StackKind::Limits,
                };
                line.runs.push(MTextRun {
                    kind: MTextRunKind::Stack {
                        numerator: mtext_source::stack_half(&st.numerator),
                        denominator,
                        kind,
                    },
                    state,
                });
                continue;
            }
            let text = span.text.clone();
            if text.is_empty() {
                continue;
            }
            line.runs.push(MTextRun {
                kind: MTextRunKind::Glyphs(text),
                state,
            });
        }
        lines.push(line);
    }
    lines
}

// Legacy MText helpers (`strip_mtext_codes`, `split_mtext_lines`,
// `measure_mtext_chars`, `word_wrap`) were removed when every text-bearing
// entity switched to the run-aware pipeline below. The pipeline now owns
// per-run width measurement and word-wrap; MTEXT inline parsing now comes from
// document via `adapt_mtext_paragraphs`. The supported surface for callers is
// `adapt_mtext_paragraphs`, `layout_mtext`, `mtext_visible_text`,
// `text_local_bounds`, and `resolve_dxf_special_chars`.

// ──────────────────────────────────────────────────────────────────────────────
// Shared MText layout / render pipeline
// ──────────────────────────────────────────────────────────────────────────────
//
// `layout_mtext` is the entry point used by every text-bearing entity that
// stores MText-formatted content (MTEXT, MLEADER text content, TABLE cell,
// ATTRIB / ATTDEF with `mtext_flag` set, and DIMENSION `text_override` when
// it carries inline codes).
//
// The pipeline mirrors the MTEXT renderer:
//   1. Parse — via `adapt_mtext_paragraphs` (document `parse_mtext`).
//   2. Atomise — turn each MTextLine.runs into a flat sequence of atoms
//      (Word / Space / Tab) so the wrapper operates at break boundaries
//      while keeping per-character formatting state.
//   3. Wrap — accumulate atoms into sub-lines using paragraph indents and
//      tab stops; each Tab jumps the cursor to the next user-defined stop,
//      or to the next of the default ones, four text heights apart.
//   4. Render — for each sub-line: pick paragraph alignment + indent, walk
//      atoms left → right, emit one TextStroke per Word using the atom's
//      RunState (height / width / oblique / tracking / font / colour /
//      decorations / valign).
//
// In addition to the strokes, the helper returns enough geometry (line
// widths, line height, v_offset, h_anchor) for the caller to draw a frame /
// background rectangle, run a low-detail LOD path, or compute snap bounds.

// A `\S` stack is measured against the height of the run it sits in, and that
// run has usually already been dropped for the purpose — `\H0.7x;\S1/2;\H1.429x;`
// is how a 70 %-scaled fraction is spelled, so the 0.7 *is* the fraction's size.
// Shrinking again on top of it is what buries the halves.
//
// So a half is the full run height (measured) and the stack ends up over twice that:
// it is meant to grow past the line, numerator above the cap and denominator on
// the baseline — not to be squeezed into one line's worth of height. Halves of
// digits in a stroke font reach the cap, which gives the figures below; see
// `mtext_line::StackRows` for any other.
/// Each half of a `\S` stack, as a fraction of the run's own height.
pub const STACK_HALF_SCALE: f32 = 1.0;
/// Baseline of the numerator above the denominator's, as a fraction of the run's
/// height (measured: 4/3; a diagonal stack raises it one height).
pub const STACK_RAISE: f32 = 4.0 / 3.0;

/// Right-to-left characters, defined with the shaper in `text`.
pub use crate::text::ttf_glyph::is_rtl_char;

/// Left-to-right mark: keeps the shaper's paragraph direction left to right
/// and closes a right-to-left run inside a word.
pub use crate::text::ttf_glyph::LRM;

/// Whether a word is written right to left as a whole: right-to-left
/// letters (and their marks) only.
fn is_rtl_word(w: &str) -> bool {
    w.chars().any(is_rtl_char)
        && w.chars().all(|c| {
            matches!(
                unicode_bidi::bidi_class(c),
                unicode_bidi::BidiClass::R
                    | unicode_bidi::BidiClass::AL
                    | unicode_bidi::BidiClass::NSM
            )
        })
}

/// A word as the reference draws it inside MTEXT: each run of right-to-left
/// letters reads backwards in place, everything else (digits, punctuation,
/// Latin) keeps its order — `אב_123_גד` shows `בא_123_דג`. A mark after
/// each right-to-left run keeps the shaper from carrying neutrals and
/// numbers into it.
pub fn rtl_display_word(word: String) -> String {
    if !word.chars().any(is_rtl_char) || is_rtl_word(&word) {
        return word;
    }
    let mut out = String::with_capacity(word.len() + 6);
    let mut in_rtl = false;
    for c in word.chars() {
        let rtl = matches!(
            unicode_bidi::bidi_class(c),
            unicode_bidi::BidiClass::R | unicode_bidi::BidiClass::AL
        ) || (in_rtl && unicode_bidi::bidi_class(c) == unicode_bidi::BidiClass::NSM);
        if in_rtl && !rtl {
            out.push(LRM);
        }
        out.push(c);
        in_rtl = rtl;
    }
    out
}

/// The reference's MTEXT line order: words keep their order left to right,
/// except that a run of right-to-left words — with the spaces between and
/// after them — reads backwards as a whole (`אבג דה abc` shows
/// ` הד גבאabc`). Each right-to-left word is itself shaped backwards.
///
/// A run does not end at a number or at punctuation standing between its
/// words, as in the Unicode bidirectional algorithm: `شارع 25 متر` shows
/// `متر 25 شارع` and `العرض 25` shows `25 العرض`, the number keeping its
/// own digits in order. A number before the first right-to-left word, and
/// punctuation after the last one, stay where they are.
///
/// A word whose font draws it itself (`Face::draws_unshaped`, a Persian SHX
/// font) keeps its place: such a font reads left to right.
pub fn reorder_rtl_runs(atoms: Vec<LayoutAtom>, formats: &Formats) -> Vec<LayoutAtom> {
    let class = |a: &LayoutAtom| match &a.kind {
        AtomKind::Word(w) => match rtl_run_class(w) {
            RtlRunClass::Rtl if formats[a.format].face.draws_unshaped(w) => RtlRunClass::Other,
            class => class,
        },
        _ => RtlRunClass::Other,
    };
    let space = |a: &LayoutAtom| matches!(a.kind, AtomKind::Space);
    if !atoms.iter().any(|a| class(a) == RtlRunClass::Rtl) {
        return atoms;
    }
    let mut atoms = atoms;
    // The blanks a line ends with stay there.
    let text_end = atoms.iter().rposition(|a| !space(a)).map_or(0, |i| i + 1);
    let mut i = 0;
    while i < atoms.len() {
        if class(&atoms[i]) != RtlRunClass::Rtl {
            i += 1;
            continue;
        }
        // The run reaches to its last right-to-left word or number, over
        // the numbers, punctuation and spaces in between.
        let mut end = i + 1;
        let mut scan = end;
        while scan < atoms.len() {
            match class(&atoms[scan]) {
                RtlRunClass::Rtl | RtlRunClass::Number => {
                    scan += 1;
                    end = scan;
                }
                RtlRunClass::Neutral => scan += 1,
                RtlRunClass::Other if space(&atoms[scan]) => scan += 1,
                RtlRunClass::Other => break,
            }
        }
        // The spaces after it turn round with it, up to a change of format:
        // from there they belong to what follows (#5860), also when the code
        // changes nothing, as `\H1x;` (measured).
        while end < text_end && space(&atoms[end]) && atoms[end].run == atoms[end - 1].run {
            end += 1;
        }
        atoms[i..end].reverse();
        i = end;
    }
    atoms
}

/// What a word is to a right-to-left run (`reorder_rtl_runs`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RtlRunClass {
    /// Right-to-left letters, with or without digits and punctuation, and
    /// no left-to-right letter: starts a run and continues one.
    Rtl,
    /// Digits with their signs and separators (`25`, `12.50`, `-3%`):
    /// stays in a run that a right-to-left word started.
    Number,
    /// Punctuation only (`:`, `-`, `/`): stays in a run between two of its
    /// words.
    Neutral,
    /// A word with a left-to-right letter, or not a word: ends the run.
    Other,
}

fn rtl_run_class(word: &str) -> RtlRunClass {
    use unicode_bidi::BidiClass as B;
    let (mut rtl, mut digit) = (false, false);
    for c in word.chars() {
        // The mark `rtl_display_word` puts after a right-to-left run is not
        // a letter of the word.
        if c == LRM {
            continue;
        }
        match unicode_bidi::bidi_class(c) {
            B::R | B::AL => rtl = true,
            B::EN | B::AN => digit = true,
            B::L | B::LRE | B::LRO | B::LRI => return RtlRunClass::Other,
            _ => {}
        }
    }
    if rtl {
        RtlRunClass::Rtl
    } else if digit {
        RtlRunClass::Number
    } else if word.is_empty() {
        RtlRunClass::Other
    } else {
        RtlRunClass::Neutral
    }
}

/// The font a run draws with: the one its codes name, or its text style's,
/// in the run's bold and italic.
pub fn resolve_font(state: &RunState, style: &ResolvedTextStyle) -> String {
    let font = match state.font.as_deref() {
        None => style.font_name.clone(),
        Some(name) if state.font_file => {
            let (name, big) = name.split_once(',').unwrap_or((name, ""));
            style.files.with_big_font(style.files.file(name), big)
        }
        Some(name) => style.files.typeface(name),
    };
    styled_font(&font, state.bold, state.italic).unwrap_or(font)
}

/// A word's font runs, in logical order: `true` for a stretch the shaper
/// draws, `false` for one the font sets letter by letter. With a stroke font
/// the reference draws a mixed word run by run — Latin, digits and punctuation
/// in the style's font, the letters of a script that needs shaping (with the
/// marks that close them) in a TrueType face — so `שלום|12` keeps a thin
/// bar and digits. A TrueType style shapes the whole word.
pub fn word_runs<'t>(text: &'t str, face: &Face) -> Vec<(&'t str, bool)> {
    use crate::text::web_font::requires_shaping;
    let needs_shaper = face.needs_shaper(text);
    if face.ttf_family().is_some() || !needs_shaper {
        return vec![(text, needs_shaper)];
    }
    let mut runs: Vec<(&str, bool)> = Vec::new();
    let mut start = 0;
    let mut shaped_run = None;
    for (i, c) in text.char_indices() {
        let mut buf = [0u8; 4];
        let shaped = requires_shaping(c.encode_utf8(&mut buf))
            || (shaped_run == Some(true)
                && (c == LRM
                    // Zero-width (non-)joiners pick a conjunct's form, so
                    // they stay in the run they shape (Bengali `র‍্য`).
                    || c == '\u{200C}'
                    || c == '\u{200D}'
                    || unicode_bidi::bidi_class(c) == unicode_bidi::BidiClass::NSM));
        match shaped_run {
            Some(prev) if prev != shaped => {
                runs.push((&text[start..i], prev));
                start = i;
            }
            _ => {}
        }
        shaped_run = Some(shaped);
    }
    if let Some(shaped) = shaped_run {
        runs.push((&text[start..], shaped));
    }
    runs
}

/// Where the word that `next` continues begins in `line`: the trailing atoms
/// of `line` that no break parts from `next`, as when a format change splits one
/// word into runs or a stack is set against it ("55" then `\S5^;`, #4889).
/// `line.len()` when `next` starts a word of its own.
fn joined_word_start(line: &[LayoutAtom], next: &LayoutAtom) -> usize {
    let mut start = line.len();
    let mut breaks = next.breaks;
    while start > 0 && !breaks {
        start -= 1;
        breaks = line[start].breaks;
    }
    start
}

/// Where `line` breaks for the word that starts at `word`: the blanks before it
/// stay behind, but when nothing else than tabs parts it from the text before,
/// the last of them goes on with it (measured).
fn break_before(line: &[LayoutAtom], word: usize) -> usize {
    let gap = |atom: &LayoutAtom| matches!(atom.kind, AtomKind::Space | AtomKind::Tab);
    let text = line[..word].iter().rposition(|atom| !gap(atom));
    let gap = &line[text.map_or(0, |i| i + 1)..word];
    let tabs = !gap.is_empty() && gap.iter().all(|atom| matches!(atom.kind, AtomKind::Tab));
    word - usize::from(tabs)
}

/// Whether nothing but blanks stands in the run of the blank `atom` before it,
/// at the end of `line`.
fn opens_its_run(line: &[LayoutAtom], atom: &LayoutAtom) -> bool {
    let mut before = line.iter().rev();
    let other = before.find(|a| a.format != atom.format || !matches!(a.kind, AtomKind::Space));
    other.is_none_or(|a| a.format != atom.format || !matches!(a.kind, AtomKind::Word(_)))
}

/// Whether what ends at `x` runs past the right `edge` of its line. A box often
/// is as wide as its text, to the last digit, and then it holds it (measured):
/// the sum of the letters may come out a hair longer here.
fn runs_past(x: f32, edge: f32) -> bool {
    x > edge + edge.abs() * 1e-5
}

/// How many bytes of `text` a line whose pen is at `pen` still takes before
/// `edge`, by its own ink like a whole word (measured). On a line without
/// letters the first one always stays.
fn fitting(text: &str, format: &RunFormat, pen: f32, edge: f32, line_is_empty: bool) -> usize {
    let end = |letters: usize| text.char_indices().nth(letters).map_or(text.len(), |(at, _)| at);
    let fits = |letters: usize| {
        !runs_past(pen + measure(format, &text[..end(letters)]).fitted(), edge)
    };
    // Few letters of a long text are measured: twice as many each time, and
    // then halfway between those that fit and those that do not.
    let (mut stay, mut go) = (0, 1);
    while fits(go) {
        if end(go) == text.len() {
            return text.len();
        }
        (stay, go) = (go, go * 2);
    }
    while go - stay > 1 {
        let half = (stay + go) / 2;
        if fits(half) {
            stay = half;
        } else {
            go = half;
        }
    }
    end(stay.max(usize::from(line_is_empty)))
}

/// Break a flat MText paragraph atom stream into wrap-fit sub-lines. The first
/// starts at `indent_first`, the others at the left indent. A word wider than
/// its line runs past the edge, or with `break_long_words`, as in a table cell,
/// it goes on in the next line from the letter that does not fit.
pub fn wrap_paragraph(
    atoms: Vec<LayoutAtom>,
    formats: &Formats,
    indent_first: f32,
    tabs: &Tabs,
    break_long_words: bool,
) -> Vec<Vec<LayoutAtom>> {
    let mut sublines: Vec<Vec<LayoutAtom>> = Vec::new();
    let mut cur: Vec<LayoutAtom> = Vec::new();
    // The room an atom takes on its line, and how much of it its ink needs:
    // the letter spacing after the last glyph and the word's own bearings may
    // run past the edge.
    let width = |atom: &LayoutAtom| match &atom.kind {
        AtomKind::Stack { room, .. } => room.counted[1],
        _ => atom.room.taken(),
    };
    let ink_width = |atom: &LayoutAtom| match &atom.kind {
        AtomKind::Stack { room, .. } => room.counted[0],
        _ => atom.room.fitted(),
    };
    let is_gap = |atom: &LayoutAtom| matches!(atom.kind, AtomKind::Space | AtomKind::Tab);

    let mut pen = FillingPen::new(tabs, formats, indent_first);
    for mut atom in atoms {
        match &atom.kind {
            // A stack is one unbreakable slot — it wraps exactly like a word.
            AtomKind::Word(_) | AtomKind::Stack { .. } => {
                // Runs that meet with no space between (a font or colour change
                // inside a word) are one word: a wrap moves them together.
                let end = break_before(&cur, joined_word_start(&cur, &atom));
                // The last blank between two words keeps its whole advance in a
                // tracking that draws the letters of an SHX font together, but
                // only to tell what fits: it is drawn as tight as they are
                // (measured).
                if let Some(blank) = cur.last().filter(|_| !cur.iter().all(is_gap)) {
                    if matches!(blank.kind, AtomKind::Space) {
                        pen.x += blank.room.tail;
                    }
                }
                // A word fits when its ink does, counted from where its pen
                // starts: the text before it keeps its full advance (measured
                // with romans.shx: CODE BOOK, COAL TAR and ABCD EFGH stay on
                // one line down to 104 + 79, 99 + 51 and 102 + 72 font units,
                // where their full advances are 190, 154 and 182; and with
                // Arial). Blanks alone let a line break too, and leave it empty.
                if end > 0 && runs_past(pen.x + ink_width(&atom), tabs.edge) {
                    let next = cur.split_off(end);
                    sublines.push(std::mem::replace(&mut cur, next));
                    pen = FillingPen::new(tabs, formats, tabs.indent);
                    for (i, moved) in cur.iter().enumerate() {
                        match moved.kind {
                            AtomKind::Tab => {
                                pen.tab(&cur[..i], width);
                            }
                            _ => pen.x += width(moved),
                        }
                    }
                }
                if break_long_words && runs_past(pen.x + ink_width(&atom), tabs.edge) {
                    let text = match &mut atom.kind {
                        AtomKind::Word(text) => std::mem::take(text),
                        _ => String::new(),
                    };
                    // A stack has no letters to leave behind.
                    if text.is_empty() && !cur.iter().all(is_gap) {
                        sublines.push(std::mem::take(&mut cur));
                        pen = FillingPen::new(tabs, formats, tabs.indent);
                    }
                    let format = &formats[atom.format];
                    let mut rest = text.as_str();
                    while !rest.is_empty() {
                        let line_is_empty = cur.iter().all(is_gap);
                        let cut = fitting(rest, format, pen.x, tabs.edge, line_is_empty);
                        let (head, tail) = rest.split_at(cut);
                        atom.kind = AtomKind::Word(head.to_string());
                        atom.room = measure(format, head);
                        rest = tail;
                        if rest.is_empty() {
                            break;
                        }
                        let letters = head.chars().filter(|letter| *letter != LRM).count();
                        if letters > 0 {
                            cur.push(atom.clone());
                        }
                        sublines.push(std::mem::take(&mut cur));
                        pen = FillingPen::new(tabs, formats, tabs.indent);
                        atom.char_offset += letters;
                        atom.breaks = true;
                    }
                }
                pen.x += width(&atom);
                cur.push(atom);
            }
            AtomKind::Space => {
                // A letter wider than the whole line closes it (measured).
                let is_full = cur.last().is_some_and(|last| {
                    !is_gap(last) && runs_past(pen.x - width(last) + ink_width(last), tabs.edge)
                });
                if break_long_words && is_full {
                    sublines.push(std::mem::take(&mut cur));
                    pen = FillingPen::new(tabs, formats, tabs.indent);
                }
                pen.x += width(&atom);
                if opens_its_run(&cur, &atom) {
                    pen.x += atom.room.tail;
                }
                cur.push(atom);
            }
            AtomKind::Tab => {
                if !pen.tab(&cur, width) {
                    sublines.push(std::mem::take(&mut cur));
                    pen = FillingPen::new(tabs, formats, tabs.indent);
                    pen.tab(&cur, width);
                }
                cur.push(atom);
            }
        }
    }
    if !cur.is_empty() {
        sublines.push(cur);
    }
    if sublines.is_empty() {
        sublines.push(Vec::new());
    }
    sublines
}

/// A run's inline colour index, when it has one.
fn inline_aci(state: &RunState) -> Option<u8> {
    match state.color {
        Some(InlineColor::Aci(index)) => Some(index),
        _ => None,
    }
}

/// The colour of layer `layer`, for an entity's `\C256;` (ByLayer) runs.
/// `None` when the layer is missing or has no colour of its own.
pub fn layer_inline_color(layer: &str, document: &Document) -> Option<InlineColor> {
    let layer = document.layers.get(layer)?;
    match layer.color {
        document::types::Color::Index(index) => Some(InlineColor::Aci(index)),
        document::types::Color::Rgb { r, g, b } => Some(InlineColor::True([
            r as f32 / 255.0,
            g as f32 / 255.0,
            b as f32 / 255.0,
        ])),
        _ => None,
    }
}

/// `layer` is the entity's layer colour, which `\C256;` asks for; without it
/// such a run keeps the entity colour.
pub fn resolve_inline_color(c: &InlineColor, layer: Option<&InlineColor>) -> Option<[f32; 3]> {
    match c {
        InlineColor::ByLayer => layer
            .filter(|l| **l != InlineColor::ByLayer)
            .and_then(|l| resolve_inline_color(l, None)),
        InlineColor::Aci(idx) => {
            aci_to_rgb(*idx).map(|_| crate::display::screen_palette::screen_rgb(*idx))
        }
        InlineColor::True(rgb) => Some(crate::display::tess_util::authored_rgb(*rgb)),
    }
}

#[derive(Clone, Copy, Debug)]
pub enum MTextVAnchor {
    /// Block top edge at insertion (first line's cap = insertion.y).
    Top,
    /// Block midpoint at insertion.
    Middle,
    /// Block bottom edge at insertion (last line's baseline = insertion.y).
    Bottom,
}

/// Flow axis + signed attachment-side factor for a text box's width/wrap
/// grip. ONE place for every text-bearing entity (MTEXT, MLEADER, …):
///
/// - `dir`: the flow axis — the rotated baseline for horizontal text, DOWN
///   the column for top-to-bottom text.
/// - `k`: which side of the insertion the box actually forms on, from the
///   attachment that governs the flow axis: start-attached `+1`, centre
///   `±half`, end-attached `-1` (a right-attached horizontal text forms LEFT
///   of its insertion; a bottom-anchored vertical text forms UP).
///
/// Grip position = `insertion + dir · (k · width)`; a drag re-derives
/// `width = proj(dir) / k`, so pulling the grip on either side widens the
/// same box.
pub fn flow_grip_axis(
    rotation: f64,
    vertical: bool,
    h_anchor: f32,
    v_anchor: MTextVAnchor,
) -> (glam::DVec3, f64) {
    let (c, s) = (rotation.cos(), rotation.sin());
    let dir = if vertical {
        glam::DVec3::new(s, -c, 0.0)
    } else {
        glam::DVec3::new(c, s, 0.0)
    };
    let k = if vertical {
        match v_anchor {
            MTextVAnchor::Top => 1.0,
            MTextVAnchor::Middle => 0.5,
            MTextVAnchor::Bottom => -1.0,
        }
    } else if h_anchor >= 0.75 {
        -1.0
    } else if h_anchor >= 0.25 {
        0.5
    } else {
        1.0
    };
    (dir, k)
}

/// Render inputs for [`layout_mtext`]. The caller resolves the text style
/// once and feeds the entity's geometry; the helper handles the entire
/// parse → wrap → render pipeline and returns both the rendered strokes and
/// the layout metrics (so callers can also draw frames / fills / LOD
/// substitutes from the same numbers).
pub struct MTextRenderOpts<'a> {
    /// Raw MText-formatted value (the string the parser walks).
    pub value: &'a str,
    /// World-space insertion point — strokes are emitted with this as their
    /// origin (after the per-sub-line rotation + cursor offset).
    pub insertion: [f64; 3],
    /// Entity text height in world units.
    pub height: f32,
    /// Box width for word-wrap (0 → no wrap; lines flow at the insertion).
    pub rect_w: f32,
    /// Rotation in radians.
    pub rotation: f32,
    /// Resolved style (font + width factor + oblique). An MTEXT takes no
    /// notice of a backward or upside down style.
    pub style: &'a ResolvedTextStyle,
    /// Horizontal anchor of the text block at the insertion point:
    /// 0.0 = left, 0.5 = center, 1.0 = right.
    pub attach_h_anchor: f32,
    /// Vertical anchor of the text block at the insertion point.
    pub v_anchor: MTextVAnchor,
    /// DXF code 44 — multiplier on the default 5/3-em baseline gap.
    pub line_spacing_factor: f32,
    /// `true` fixes every baseline advance to the entity spacing. `false`
    /// sizes each advance from the taller of its two adjacent lines.
    pub exact_line_spacing: bool,
    /// User-defined text-box/column height. Zero means content-driven.
    pub rectangle_height: f32,
    /// `true` when the entity is laid out top-to-bottom (DXF code 71 = 2).
    pub vertical_text: bool,
    /// When true, `layout_mtext` also fills `MTextLayout::glyph_boxes` with
    /// one world-space box per visible character (used by the MText editor's
    /// click-to-select preview). Off in the hot render path.
    pub want_glyph_boxes: bool,
    /// Break a word wider than the box between its characters, as a table
    /// cell does; MTEXT lets such a word run past its box.
    pub break_long_words: bool,
    /// The entity's column layout. `Default` (count 0) = a single column, which
    /// is what everything but an MTEXT wants.
    pub columns: MTextColumns,
    /// The entity's layer colour, for runs coloured `\C256;` (ByLayer).
    /// `None` leaves them in the entity colour.
    pub layer_color: Option<InlineColor>,
}

/// One selectable character in the laid-out text: its world-space AABB plus
/// the running index of visible characters (in reading order) so the editor
/// can map a clicked box back to an offset in the value.
#[derive(Clone, Copy, Debug)]
pub struct GlyphBox {
    pub vis: usize,
    pub xmin: f32,
    pub xmax: f32,
    pub ymin: f32,
    pub ymax: f32,
    /// The baseline of its line, which a stack or a letter of another height
    /// may stand off.
    pub baseline: f32,
    pub is_rtl: bool,
    /// The same cell unrotated, relative to the insertion point
    /// [left, bottom, right, top]: exact for rotated text, where the world
    /// box above is only the bounds of two corners.
    pub local: [f32; 4],
}

/// Output of [`layout_mtext`]: stroke groups + the geometry the caller
/// needs for surrounding chrome (frame / fill / LOD baseline-or-rect).
pub struct MTextLayout {
    /// One TextStroke per Word atom (Tab / Space contribute only to cursor
    /// advance). The `color` field on each stroke carries the inline
    /// `\C` / `\c` override when one was set, otherwise `None`.
    pub strokes: Vec<TextStroke>,
    /// Per-sub-line width in entity-local (pre-rotation) units. Includes
    /// any trailing whitespace that survived the trim — kept in sync with
    /// the cursor advance so the alignment numbers and the visible glyphs
    /// line up.
    pub line_widths: Vec<f32>,
    /// Sub-line count (≥ 1; an entity with an empty value still reports 1).
    pub line_count: usize,
    /// Baseline-to-baseline gap used when stepping between sub-lines.
    pub line_height: f32,
    /// Y of the first sub-line's baseline relative to the insertion point
    /// (in the entity-local, pre-rotation frame).
    pub v_offset: f32,
    /// Every sub-line's baseline relative to the insertion point, in the same
    /// local frame. Unlike `v_offset - index * line_height`, these include
    /// paragraph spacing and exact line-spacing adjustments.
    pub line_baselines: Vec<f32>,
    /// The character height of every sub-line: its tallest character, inline
    /// `\H` included.
    pub line_caps: Vec<f32>,
    /// Where every sub-line starts along the text, and which of the characters
    /// of [`mtext_visible_text`] it holds.
    pub line_starts: Vec<f32>,
    pub line_chars: Vec<std::ops::Range<usize>>,
    /// One world-space AABB per visible character — only populated when
    /// `MTextRenderOpts::want_glyph_boxes` is set.
    pub glyph_boxes: Vec<GlyphBox>,
    /// Pre-rotation glyph bounds in entity-local coordinates relative to the
    /// insertion point: [min_x, min_y, max_x, max_y]. Inverted (min > max)
    /// when the layout produced no glyphs. Valid for horizontal AND vertical
    /// flow, so frame/background boxes can wrap what was actually drawn.
    pub local_bounds: [f32; 4],
    /// The box the attachment goes by, same coordinates: from the top of the
    /// first line to the lowest point of the last, as wide as the longest line
    /// or as all the columns.
    pub block: [f32; 4],
    /// What the background of the text covers, same coordinates, a box for each
    /// column: the one it was defined with, or as much as its lines need.
    pub background: Vec<[f32; 4]>,
    /// How many columns the block has room for: those the text takes when they
    /// are dynamic, 1 without columns.
    pub columns: usize,
    /// Whether a font of the text is nowhere, so that its lines may be longer
    /// or shorter than where it is.
    pub lacks_a_font: bool,
}

/// The characters `line` holds; the empty one of a paragraph starts at `start`.
fn line_chars(line: &[LayoutAtom], start: usize) -> std::ops::Range<usize> {
    let chars = |atom: &LayoutAtom| match &atom.kind {
        AtomKind::Word(text) => text.chars().filter(|ch| *ch != LRM).count(),
        AtomKind::Space | AtomKind::Tab => 1,
        AtomKind::Stack { numerator, denominator, kind, .. } => {
            stack_characters(numerator, denominator, *kind).chars().count()
        }
    };
    let first = line.iter().map(|atom| atom.char_offset).min().unwrap_or(start);
    let end = line.iter().map(|atom| atom.char_offset + chars(atom)).max();
    first..end.unwrap_or(first)
}

/// Widths up to this fraction of the text height do not wrap an MTEXT.
const NO_WRAP_WIDTH_RATIO: f32 = 0.1;

/// Lay out and render an MText-formatted value, returning the stroke
/// groups plus the layout metrics needed by callers that draw chrome
/// (text frame, background fill, low-detail LOD substitutes) around the
/// text block.
pub fn layout_mtext(opts: &MTextRenderOpts) -> MTextLayout {
    layout_mtext_breaking(opts, 1.0)
}

/// How far the widths of two fonts of one family may lie apart when a line
/// just fits in one of them, as a share of the box.
const BREAK_TOLERANCE: f32 = 0.01;

/// [`layout_mtext`] for a text that carries the width of its widest line from
/// the program that wrote it. Where a line ends within a hair of the box edge,
/// a stand-in font can break it at another word than the original font did.
/// Then the breaks whose widest line has the stored width are taken. A width
/// that fits none of them (the text was changed since) counts for nothing.
///
/// `stored` holds the candidates: the DWG reader gives the width and height of
/// a multi-line attribute the wrong way round, so that caller passes both.
pub fn layout_mtext_as_stored(opts: &MTextRenderOpts, stored: &[f64]) -> MTextLayout {
    let layout = layout_mtext(opts);
    let edge = match opts.columns.active() {
        true => opts.columns.width,
        false => opts.rect_w,
    };
    if edge <= 0.0 || opts.vertical_text || opts.columns.count > 1 {
        return layout;
    }
    let widest = |l: &MTextLayout| l.line_widths.iter().copied().fold(0.0_f32, f32::max);
    let error = |l: &MTextLayout| {
        stored
            .iter()
            .map(|w| (widest(l) - *w as f32).abs())
            .fold(f32::INFINITY, f32::min)
    };
    let near = |w: f32, share: f32| w > edge * (1.0 - share * BREAK_TOLERANCE);
    // A line that only just fits may have been too long, and one that is only
    // just too long may have fitted.
    let shorter = near(widest(&layout), 1.0).then_some(1.0 - BREAK_TOLERANCE);
    let longer = stored
        .iter()
        .any(|w| near(*w as f32, 2.0) && *w as f32 <= edge * (1.0 + BREAK_TOLERANCE))
        .then_some(1.0 + BREAK_TOLERANCE);
    let mut best = layout;
    for scale in [shorter, longer].into_iter().flatten() {
        let other = layout_mtext_breaking(opts, scale);
        if error(&other) < error(&best) && error(&other) <= edge * BREAK_TOLERANCE {
            best = other;
        }
    }
    best
}

/// `break_scale` widens or narrows the width the lines break at; the box they
/// are aligned in stays.
fn layout_mtext_breaking(opts: &MTextRenderOpts, break_scale: f32) -> MTextLayout {
    // Vertical text stacks characters one per cell and has no runs to turn.
    // A run whose font draws it itself (a Persian SHX font) keeps its words
    // as stored.
    let display_word = |word: String, format: &RunFormat| {
        let stored = opts.vertical_text
            || !word.chars().any(is_rtl_char)
            || format.face.draws_unshaped(&word);
        if stored {
            word
        } else {
            rtl_display_word(word)
        }
    };
    // A text without a height is too small to be seen, as a TEXT without one.
    let entity_h = opts.height.max(1.0e-6).min(1.0e18);
    let mut formats = Formats::new(opts.style, entity_h);
    // A horizontal MTEXT whose width is at most a tenth of its text height
    // lays out as if it had no width: each paragraph stays on one line.
    let rect_w = if !opts.vertical_text && opts.rect_w <= NO_WRAP_WIDTH_RATIO * entity_h {
        0.0
    } else {
        opts.rect_w
    };

    // ── 1. Parse ─────────────────────────────────────────────────────────
    let paragraphs = adapt_mtext_paragraphs(opts.value, entity_h, opts.style.width_factor);

    // ── 2. Atomise + wrap each paragraph into sub-lines ──────────────────
    struct SubLine {
        atoms: Vec<LayoutAtom>,
        align: Option<ParagraphAlign>,
        indent_first: f32,
        indent_left: f32,
        indent_right: f32,
        tab_stops: Vec<TabStop>,
        is_first_in_paragraph: bool,
        /// The character offset just past the paragraph break before this
        /// line's paragraph: the editor's caret slot at the line's start.
        line_start_offset: usize,
        starts_column: bool,
        /// Extra gap above (paragraph's first wrapped line only) / below (last
        /// line only), in drawing units, from `\p…b#/a#;`.
        space_before: f32,
        space_after: f32,
        /// Paragraph line-spacing override applied to this line's room.
        line_spacing: Option<ParaLineSpacing>,
        /// The format that measures the line when it holds nothing.
        blank: usize,
    }

    let mut cols = opts.columns.clone();
    if cols.count <= 1 && rect_w <= 0.0 {
        // The one column of a box without a width has no edge to break at.
        cols = MTextColumns::default();
    }
    let mut sub_lines: Vec<SubLine> = Vec::new();
    let mut doc_char_offset: usize = 0;
    for (para_idx, para) in paragraphs.iter().enumerate() {
        if para_idx > 0 {
            doc_char_offset += 1;
        }
        let line_start_offset = doc_char_offset;
        let mut atoms: Vec<LayoutAtom> = Vec::new();
        let runs = para.runs.iter().enumerate();
        let pieces: Vec<(usize, usize, Cow<MTextRunKind>)> = runs
            .flat_map(|(run, written)| {
                let pieces = formats.pieces(written).into_iter();
                pieces.map(move |(format, kind)| (run, format, kind))
            })
            .collect();
        let mut line_breaks = Breaks::default();
        for (run, format, kind) in &pieces {
            let format_of = &formats[*format];
            let atom = |kind: AtomKind, char_offset: usize, breaks: bool| LayoutAtom {
                room: match &kind {
                    AtomKind::Word(text) => measure(format_of, text),
                    AtomKind::Space => measure(format_of, " "),
                    AtomKind::Tab | AtomKind::Stack { .. } => Default::default(),
                },
                kind,
                format: *format,
                run: *run,
                char_offset,
                breaks,
            };
            match kind.as_ref() {
                MTextRunKind::Glyphs(text) => {
                    let mut word = String::new();
                    let (mut word_start, mut word_breaks) = (doc_char_offset, false);
                    for ch in text.chars() {
                        if ch == ' ' || ch == '\t' {
                            if !word.is_empty() {
                                let word = display_word(std::mem::take(&mut word), format_of);
                                atoms.push(atom(AtomKind::Word(word), word_start, word_breaks));
                            }
                            // A literal tab (document keeps `^I` / `\t` as a tab
                            // char in the span) advances to the paragraph's next
                            // tab stop, aligning the field that follows it.
                            let kind = if ch == '\t' {
                                AtomKind::Tab
                            } else {
                                AtomKind::Space
                            };
                            atoms.push(atom(kind, doc_char_offset, false));
                            line_breaks.blank();
                        } else {
                            // CJK text carries no spaces: a long Chinese
                            // sentence must not stay one unbreakable word that
                            // overshoots its column.
                            let breaks = line_breaks.step(format_of.break_kind(ch));
                            if breaks && !word.is_empty() {
                                let word = display_word(std::mem::take(&mut word), format_of);
                                atoms.push(atom(AtomKind::Word(word), word_start, word_breaks));
                            }
                            if word.is_empty() {
                                (word_start, word_breaks) = (doc_char_offset, breaks);
                            }
                            // Non-breaking space (`\~`): it still renders as a
                            // space, but the words it joins stay together.
                            word.push(match ch {
                                '\u{00A0}' => format_of.no_break_space(),
                                _ => ch,
                            });
                        }
                        doc_char_offset += 1;
                    }
                    if !word.is_empty() {
                        let word = AtomKind::Word(display_word(word, format_of));
                        atoms.push(atom(word, word_start, word_breaks));
                    }
                }
                MTextRunKind::Tab => {
                    atoms.push(atom(AtomKind::Tab, doc_char_offset, false));
                    line_breaks.blank();
                    doc_char_offset += 1;
                }
                MTextRunKind::Stack {
                    numerator,
                    denominator,
                    kind,
                } => {
                    let stack = AtomKind::Stack {
                        numerator: numerator.clone(),
                        denominator: denominator.clone(),
                        kind: *kind,
                        room: formats.measure_stack(*format, numerator, denominator, *kind),
                    };
                    let breaks = line_breaks.step(BreakKind::Letter);
                    atoms.push(atom(stack, doc_char_offset, breaks));
                    doc_char_offset += stack_characters(numerator, denominator, *kind)
                        .chars()
                        .count();
                }
            }
        }

        // The blanks a line ends with draw nothing and its alignment leaves
        // them out, while leading ones keep their width; they still count for
        // its height, and the editor gives each its caret box. A column of
        // vertical text has no cell for them.
        if opts.vertical_text && !opts.want_glyph_boxes {
            while matches!(atoms.last().map(|a| &a.kind), Some(AtomKind::Space)) {
                atoms.pop();
            }
        }

        // The reference lays every MTEXT paragraph out left to right, also
        // one that starts with Hebrew or Arabic: alignment follows the
        // attachment, and only right-to-left runs read backwards in place
        // (`reorder_rtl_runs`).

        // Wrap to the column the text actually flows down, not to the block:
        // measuring against the full width would let a line run across the
        // gutter and over its neighbour. Vertical flow never pre-wraps
        // horizontally — there rect_w is the COLUMN length, applied by the
        // render's own down-the-column word wrap.
        let wrap_w = if opts.vertical_text {
            0.0
        } else if cols.active() {
            cols.width * break_scale
        } else {
            rect_w * break_scale
        };
        let wrapped = if wrap_w > 0.0 {
            let tabs = Tabs {
                stops: &para.tab_stops,
                indent: para.indent_left,
                edge: wrap_w - para.indent_right,
                height: entity_h,
            };
            wrap_paragraph(atoms, &formats, para.indent_first, &tabs, opts.break_long_words)
        } else {
            vec![atoms]
        };
        let n_wrapped = wrapped.len();
        let blank = formats.of(&para.end);
        for (idx, atoms) in wrapped.into_iter().enumerate() {
            let atoms = if opts.vertical_text {
                atoms
            } else {
                reorder_rtl_runs(atoms, &formats)
            };
            sub_lines.push(SubLine {
                atoms,
                align: para.align,
                indent_first: para.indent_first,
                indent_left: para.indent_left,
                indent_right: para.indent_right,
                tab_stops: para.tab_stops.clone(),
                is_first_in_paragraph: idx == 0,
                line_start_offset,
                starts_column: idx == 0 && para.starts_column,
                // The gap above rides the first wrapped line; the gap below the
                // last, so an interior wrap keeps normal single spacing.
                space_before: if idx == 0 { para.space_before } else { 0.0 },
                space_after: if idx + 1 == n_wrapped {
                    para.space_after
                } else {
                    0.0
                },
                line_spacing: para.line_spacing,
                blank,
            });
        }
    }
    if sub_lines.is_empty() {
        sub_lines.push(SubLine {
            atoms: Vec::new(),
            align: None,
            indent_first: 0.0,
            indent_left: 0.0,
            indent_right: 0.0,
            tab_stops: Vec::new(),
            is_first_in_paragraph: true,
            line_start_offset: 0,
            starts_column: false,
            space_before: 0.0,
            space_after: 0.0,
            line_spacing: None,
            blank: formats.of(&RunState::default()),
        });
    }

    // ── 3. Block geometry (line spacing, attachment, rotation) ───────────
    // DXF code 44 — multiplier on the default room of a line.
    let ls_factor = if opts.line_spacing_factor > 0.0 {
        opts.line_spacing_factor
    } else {
        1.0
    };
    let entity_spacing = if opts.exact_line_spacing {
        Spacing::Exactly(ls_factor)
    } else {
        Spacing::AtLeast(ls_factor)
    };
    struct LineMetrics {
        room: LineBox,
        /// How high the line reaches above its baseline.
        ascent: f32,
        /// Letter height.
        cap: f32,
    }
    let metrics: Vec<LineMetrics> = sub_lines
        .iter()
        .map(|line| {
            let (content, cap) = line_content(&line.atoms, &formats, line.blank);
            let spacing = match line.line_spacing {
                Some(ParaLineSpacing::Multiple(m)) if m > 0.0 => Spacing::Multiple(m),
                Some(ParaLineSpacing::Exact(e)) if e > 0.0 => Spacing::Exact(e),
                Some(ParaLineSpacing::AtLeast(a)) if a > 0.0 => Spacing::Least(a),
                _ => entity_spacing,
            };
            LineMetrics {
                room: line_box(spacing, content, entity_h),
                ascent: content.ascent,
                cap,
            }
        })
        .collect();

    // Every line in its column: it sits `top` below where the room of the one
    // above it ends, past the space a paragraph leaves after it and the space
    // the next one asks for. (The column's first paragraph opens its own space
    // as a top margin.)
    let lines: Vec<FlowLine> = sub_lines
        .iter()
        .zip(&metrics)
        .map(|(line, metrics)| FlowLine {
            opens_column: line.starts_column,
            room: metrics.room,
            before: line.space_before,
            after: line.space_after,
        })
        .collect();
    let places = cols.flow(&lines, opts.rectangle_height);
    if cols.dynamic {
        cols.count = places.last().map_or(1, |place| place.column + 1);
    }
    // How deep each column reaches.
    let mut depths = vec![0.0_f32; cols.count.max(1)];
    for (place, line) in places.iter().zip(&metrics) {
        let depth = &mut depths[place.column];
        *depth = depth.max(place.baseline + line.room.bottom);
    }

    // Each column hangs from the attachment by itself (measured).
    let top_of = |depth: f32| match opts.v_anchor {
        MTextVAnchor::Top => 0.0,
        MTextVAnchor::Middle => depth * 0.5,
        MTextVAnchor::Bottom => depth,
    };
    let baselines: Vec<f32> = places
        .iter()
        .map(|place| top_of(depths[place.column]) - place.baseline)
        .collect();
    let attach_h_anchor = opts.attach_h_anchor;
    let block_width = if cols.active() {
        cols.total_width()
    } else {
        rect_w
    };
    let box_left = -attach_h_anchor * block_width;
    let rot = opts.rotation;
    let (cos_r, sin_r) = (rot.cos(), rot.sin());
    let ins_x = opts.insertion[0];
    let ins_y = opts.insertion[1];

    // ── 4. Render each sub-line ──────────────────────────────────────────
    let mut all_strokes: Vec<TextStroke> = Vec::new();
    let mut local_bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    // Vertical-flow block metrics: each sub-line is a COLUMN (1.2h step), each
    // atom cell 1.4h tall. The justification anchors place this block the way
    // the horizontal path places its line stack.
    // With a defined width (the flow grip, measuring DOWN the column for
    // vertical text), a column wraps: characters past the limit spill into a
    // fresh column to the right.
    let v_cell = entity_h * 1.4;
    let v_col_limit: usize = if opts.vertical_text && rect_w > 0.0 {
        ((rect_w / v_cell).floor() as usize).max(1)
    } else {
        usize::MAX
    };
    let (v_block_w, v_block_h) = if opts.vertical_text {
        // Mirror the render's WORD-boundary column wrap exactly (a word that
        // would overrun moves whole to the next column; an over-long word
        // overflows its own column; a space at a column start/break is
        // consumed) — a char-count estimate here under-counts columns and
        // over/under-sizes the block, which drags every non-start-anchored
        // text away from its attachment.
        let sim_line = |sub: &SubLine| -> (usize, usize) {
            let mut cols = 1usize;
            let mut cur = 0usize;
            let mut tallest = 0usize;
            for a in &sub.atoms {
                match &a.kind {
                    AtomKind::Word(t) => {
                        let w = t.chars().count();
                        if v_col_limit != usize::MAX && cur > 0 && cur + w > v_col_limit {
                            cols += 1;
                            cur = 0;
                        }
                        cur += w;
                        tallest = tallest.max(cur);
                    }
                    _ => {
                        if cur == 0 {
                            continue;
                        }
                        if v_col_limit != usize::MAX && cur + 1 > v_col_limit {
                            cols += 1;
                            cur = 0;
                        } else {
                            cur += 1;
                            tallest = tallest.max(cur);
                        }
                    }
                }
            }
            (cols, tallest.max(1))
        };
        let mut total_cols = 0usize;
        let mut tallest = 0usize;
        for sub in &sub_lines {
            let (c, t) = sim_line(sub);
            total_cols += c;
            tallest = tallest.max(t);
        }
        (
            total_cols.max(1) as f32 * entity_h * 1.2,
            tallest as f32 * v_cell,
        )
    } else {
        (0.0, 0.0)
    };
    // Running column index across sub-lines (vertical flow): overflow columns
    // shift every later paragraph's column right.
    let mut v_col: usize = 0;
    let mut line_widths: Vec<f32> = Vec::with_capacity(sub_lines.len());
    let mut line_starts: Vec<f32> = Vec::with_capacity(sub_lines.len());
    // The widest line of each column, and what all the lines span together.
    let mut widest = vec![0.0_f32; depths.len()];
    let mut span = [f32::MAX, f32::MIN];
    let mut glyph_boxes: Vec<GlyphBox> = Vec::new();
    for (i, sub) in sub_lines.iter().enumerate() {
        // The block anchors on its full width; each column then sits at its own
        // offset inside it and wraps to its own width, not the block's.
        let (box_left, rect_w) = if cols.active() {
            (box_left + cols.offset_of(places[i].column), cols.width)
        } else {
            (box_left, rect_w)
        };
        if opts.vertical_text && i > 0 {
            // Each paragraph starts a fresh column after the previous
            // paragraph's (possibly wrapped) columns.
            v_col += 1;
        }
        let v_col_start = v_col;
        let (line_lx, line_ly) = if opts.vertical_text {
            // Anchor the column block: X by the attachment's horizontal
            // anchor over the block width, Y so the block hangs below /
            // straddles / sits above the insertion per the vertical anchor
            // (columns run DOWN from their line_ly).
            let top_y = match opts.v_anchor {
                MTextVAnchor::Top => 0.0,
                MTextVAnchor::Middle => v_block_h * 0.5,
                MTextVAnchor::Bottom => v_block_h,
            };
            (
                -attach_h_anchor * v_block_w + v_col as f32 * entity_h * 1.2,
                top_y,
            )
        } else {
            (0.0, baselines[i])
        };
        let line_base_x = line_lx * cos_r - line_ly * sin_r;
        let line_base_y = line_lx * sin_r + line_ly * cos_r;
        // From the line's own frame, along its baseline and up from it, to
        // the world.
        let turned = |x: f32, y: f32| [x * cos_r - y * sin_r, x * sin_r + y * cos_r];
        let origin_at = |x: f32, y: f32| -> [f64; 2] {
            let [dx, dy] = turned(x, y);
            [
                ins_x + (line_base_x + dx) as f64,
                ins_y + (line_base_y + dy) as f64,
            ]
        };
        // The caret box of character `vis` between two corners.
        let glyph_box = |vis: usize, [x0, y0, x1, y1]: [f32; 4], is_rtl: bool| {
            let world = |x: f32, y: f32| {
                let [dx, dy] = turned(x, y);
                [ins_x as f32 + line_base_x + dx, ins_y as f32 + line_base_y + dy]
            };
            let (a, b) = (world(x0, y0), world(x1, y1));
            GlyphBox {
                vis,
                xmin: a[0].min(b[0]),
                xmax: a[0].max(b[0]),
                ymin: a[1].min(b[1]),
                ymax: a[1].max(b[1]),
                // The characters of a column stand below each other.
                baseline: if opts.vertical_text {
                    a[1].min(b[1])
                } else {
                    ins_y as f32 + line_base_y
                },
                is_rtl,
                local: [line_lx + x0, line_ly + y0, line_lx + x1, line_ly + y1],
            }
        };
        // Where its content starts and ends, from the left edge of its column.
        let start = if rect_w <= 0.0 {
            0.0
        } else if sub.is_first_in_paragraph {
            sub.indent_first
        } else {
            sub.indent_left
        };
        let edge = if rect_w > 0.0 { rect_w - sub.indent_right } else { 0.0 };
        let content_w = (edge - start).max(0.0);
        let tabs = Tabs {
            stops: &sub.tab_stops,
            indent: sub.indent_left,
            edge,
            height: entity_h,
        };

        let line_anchor: f32 = match sub.align {
            Some(ParagraphAlign::Left) => 0.0,
            // Where a line stands that nothing spreads, such as the last one
            // of a justified paragraph: by the attachment when justified,
            // centred when distributed (measured).
            Some(ParagraphAlign::Justify) => attach_h_anchor,
            Some(ParagraphAlign::Distribute) => 0.5,
            Some(ParagraphAlign::Center) => 0.5,
            Some(ParagraphAlign::Right) => 1.0,
            None => attach_h_anchor,
        };

        // The line as it sets on its own. It spans its ink (measured: the box
        // of an `o` runs from bowl to bowl, and a centred or right-aligned
        // line puts that ink on the anchor).
        let natural = place_line(&sub.atoms, &formats, Spread::default(), start, &tabs);
        let line_w = natural.right - natural.left;

        // Justify / distribute fill the line to the content width. `qj` spreads
        // only the word gaps and leaves the paragraph's last line ragged; `qd`
        // spreads every glyph gap (letters and words) on every line. The slack
        // is shared as one gap `δ`: added to each space, and — for distribute —
        // after each glyph but the last, which ends on the content edge, so
        // `δ·(chars+spaces−1) = slack`. What stands before the last tab keeps
        // its place, and a paragraph that goes on in the next column fills
        // this one down to its last line (measured).
        let is_last_in_para = sub_lines
            .get(i + 1)
            .is_none_or(|next| next.is_first_in_paragraph);
        let justify = matches!(sub.align, Some(ParagraphAlign::Justify)) && !is_last_in_para;
        let distribute = matches!(sub.align, Some(ParagraphAlign::Distribute));
        let slack = content_w - line_w;
        let spreads = (justify || distribute) && rect_w > 0.0 && slack > 1e-6 && !opts.vertical_text;
        let after_tabs = |atoms: &[LayoutAtom]| {
            let tab = atoms.iter().rposition(|a| matches!(a.kind, AtomKind::Tab));
            tab.map_or(0, |index| index + 1)
        };
        // A distributed line sets its letters one by one, but for a word whose
        // script joins or reorders them.
        let letters: Option<Vec<LayoutAtom>> = (spreads && distribute).then(|| {
            let (before, after) = sub.atoms.split_at(after_tabs(&sub.atoms));
            let after = after.iter().flat_map(|atom| match &atom.kind {
                AtomKind::Word(text) if !formats[atom.format].face.needs_shaper(text) => text
                    .chars()
                    .enumerate()
                    .map(|(index, ch)| {
                        let letter = ch.to_string();
                        LayoutAtom {
                            room: measure(&formats[atom.format], &letter),
                            kind: AtomKind::Word(letter),
                            format: atom.format,
                            run: atom.run,
                            char_offset: atom.char_offset + index,
                            breaks: false,
                        }
                    })
                    .collect::<Vec<_>>(),
                _ => vec![atom.clone()],
            });
            before.iter().cloned().chain(after).collect()
        });
        let atoms: &[LayoutAtom] = letters.as_deref().unwrap_or(&sub.atoms);
        let last_visible = atoms
            .iter()
            .rposition(|a| !matches!(a.kind, AtomKind::Space));
        let gaps = if spreads {
            atoms[..last_visible.unwrap_or(0)]
                .iter()
                .skip(after_tabs(atoms))
                .filter(|atom| match atom.kind {
                    AtomKind::Space => true,
                    AtomKind::Word(_) => distribute,
                    _ => false,
                })
                .count()
        } else {
            0
        };
        line_widths.push(if gaps > 0 { content_w } else { line_w });

        let cursor_start = if rect_w > 0.0 {
            box_left + start + if gaps > 0 { 0.0 } else { slack * line_anchor }
        } else if line_anchor > 0.0 {
            -line_w * line_anchor
        } else {
            0.0
        };
        let column = &mut widest[places[i].column];
        *column = column.max(line_widths[i]);
        line_starts.push(cursor_start);
        span = [
            span[0].min(cursor_start),
            span[1].max(cursor_start + line_widths[i]),
        ];

        // A paragraph break (explicit `\n` / `\P`) that started this line gets
        // a zero-width caret slot at the line start, so the MText editor can
        // place the caret on a fresh/empty line. Size it to the line's own text
        // height (the surrounding text for an empty line), not the raw entity
        // height — otherwise a blank line's caret is entity-tall, which is many
        // times the visible text when `\H…x;` runs shrink it.
        if opts.want_glyph_boxes && i > 0 && sub.is_first_in_paragraph {
            let caret = [cursor_start, 0.0, cursor_start, metrics[i].cap];
            glyph_boxes.push(glyph_box(sub.line_start_offset, caret, false));
        }

        let pen_start = if opts.vertical_text {
            0.0
        } else {
            cursor_start - natural.left
        };
        let placed: PlacedLine = if gaps == 0 {
            natural
        } else {
            let gap = slack / gaps as f32;
            let letter = if distribute { gap } else { 0.0 };
            place_line(atoms, &formats, Spread { blank: gap, letter }, start, &tabs)
        };

        // How far `\A` lifts a run of letters `height` high in this line. One of
        // an exact height counts by that, however far its ink reaches over it
        // (measured).
        let line_ascent = metrics[i].ascent.min(metrics[i].room.top);
        let raise = |valign: u8, height: f32| match valign {
            1 => (line_ascent - height) * 0.5,
            2 => line_ascent - height,
            _ => 0.0,
        };
        let layer = opts.layer_color.as_ref();
        let mut cursor_x = 0.0_f32;
        for (ai, atom) in atoms.iter().enumerate() {
            let format = &formats[atom.format];
            let run_h = format.height;
            if !opts.vertical_text {
                cursor_x = pen_start + placed.pens[ai][0];
            }
            let pen_end = pen_start + placed.pens[ai][1];
            match &atom.kind {
                AtomKind::Word(text) => {
                    if opts.vertical_text {
                        // Vertical (top-to-bottom) text: every character sits
                        // in its own cell stacked DOWN the column — the line
                        // cursor runs down, not across. Each char becomes its
                        // own single-glyph run so the SDF path draws it at its
                        // cell origin; 1.4×height is the classic vertical cell
                        // advance.
                        let cell = run_h * 1.4;
                        // Word wrap, vertically: a word that would overrun the
                        // column limit moves WHOLE to the next column (the
                        // vertical analogue of space-boundary wrapping). A word
                        // longer than the limit overflows its own column, like
                        // a long word overflows a narrow horizontal box.
                        let word_len = text.chars().count() as f32 * cell;
                        if v_col_limit != usize::MAX
                            && cursor_x > 0.0
                            && cursor_x + word_len > v_col_limit as f32 * v_cell + 1e-3
                        {
                            v_col += 1;
                            cursor_x = 0.0;
                        }
                        for (index, ch) in text.chars().enumerate() {
                            let col_dx = (v_col - v_col_start) as f32 * entity_h * 1.2;
                            let ly = -(cursor_x + cell);
                            all_strokes.push(glyph_stroke(
                                ch.encode_utf8(&mut [0u8; 4]),
                                format,
                                rot,
                                origin_at(col_dx, ly),
                                layer,
                            ));
                            let gx = line_lx + col_dx;
                            let (gy0, gy1) = (line_ly + ly, line_ly + ly + run_h);
                            local_bounds[0] = local_bounds[0].min(gx);
                            local_bounds[1] = local_bounds[1].min(gy0);
                            local_bounds[2] = local_bounds[2].max(gx + run_h);
                            local_bounds[3] = local_bounds[3].max(gy1);
                            // Editor hit-testing: one box per character cell.
                            if opts.want_glyph_boxes {
                                let cell_box = [col_dx, ly, col_dx + run_h, ly + cell];
                                glyph_boxes.push(glyph_box(
                                    atom.char_offset + index,
                                    cell_box,
                                    false,
                                ));
                            }
                            cursor_x += cell;
                        }
                        continue;
                    }
                    let ly = raise(format.state.valign, run_h);
                    // A mixed word draws run by run (see `word_runs`), each at
                    // its own pen.
                    let parts = word_runs(text, &format.face);
                    let mut part_x = cursor_x;
                    for (part, _) in &parts {
                        all_strokes.push(glyph_stroke(
                            part,
                            format,
                            rot,
                            origin_at(part_x, ly),
                            layer,
                        ));
                        if parts.len() > 1 {
                            part_x += measure(format, part).advance;
                        }
                    }
                    if opts.want_glyph_boxes {
                        let is_rtl =
                            text.chars().any(is_rtl_char) && !format.face.draws_unshaped(text);
                        for (ci, [x0, x1]) in char_cells(format, text).into_iter().enumerate() {
                            glyph_boxes.push(glyph_box(
                                atom.char_offset + ci,
                                [cursor_x + x0, ly, cursor_x + x1, ly + run_h],
                                is_rtl,
                            ));
                        }
                    }
                    // The box around an SHX line ends at its ink, the one
                    // around a TrueType line at its pen (measured).
                    let by_ink = format.kind == FontKind::Shx;
                    let ink_x0 = cursor_x
                        + if by_ink && ai == 0 { atom.room.lead() } else { 0.0 };
                    let ink_x1 = cursor_x
                        + if format.kind != FontKind::TrueType && Some(ai) == last_visible {
                            atom.room.right
                        } else {
                            atom.room.advance
                        };
                    local_bounds[0] = local_bounds[0].min(ink_x0);
                    local_bounds[1] = local_bounds[1].min(line_ly + ly);
                    local_bounds[2] = local_bounds[2].max(ink_x1);
                    local_bounds[3] = local_bounds[3].max(line_ly + ly + run_h);
                }
                AtomKind::Stack {
                    numerator,
                    denominator,
                    kind,
                    room,
                } => {
                    let [upper_y, lower_y] =
                        room.rows.baselines(format.state.valign, line_ascent);
                    let halves = [(numerator, upper_y), (denominator, lower_y)];
                    for (half, (text, ly)) in halves.into_iter().enumerate() {
                        if text.is_empty() {
                            continue;
                        }
                        let x = cursor_x + room.pens[half];
                        all_strokes.push(glyph_stroke(text, format, rot, origin_at(x, ly), layer));
                        for y in decoration_rows(format) {
                            let line = decoration(format, x, cursor_x + room.ends[half], ly, y);
                            all_strokes.push(line_stroke(line, format, &origin_at, &turned, layer));
                        }
                    }
                    let (bottom, top) = (upper_y.min(lower_y), upper_y + room.rows.upper);
                    let slots = stack_characters(numerator, denominator, *kind)
                        .chars()
                        .count();
                    if opts.want_glyph_boxes {
                        for index in 0..slots {
                            let x0 = cursor_x + room.right * index as f32 / slots as f32;
                            let x1 = cursor_x + room.right * (index + 1) as f32 / slots as f32;
                            let vis = atom.char_offset + index;
                            // The bounds of all four corners.
                            let other = glyph_box(vis, [x1, bottom, x0, top], false);
                            let slot = glyph_box(vis, [x0, bottom, x1, top], false);
                            glyph_boxes.push(GlyphBox {
                                xmin: slot.xmin.min(other.xmin),
                                xmax: slot.xmax.max(other.xmax),
                                ymin: slot.ymin.min(other.ymin),
                                ymax: slot.ymax.max(other.ymax),
                                ..slot
                            });
                        }
                    }
                    // A rule is plain geometry, not a glyph, so it rides a
                    // run-less group — those keep their strokes, while a group
                    // carrying a `GlyphRun` renders as SDF quads and has its
                    // strokes suppressed. A half that holds nothing keeps it.
                    let rule = match kind {
                        _ if numerator.is_empty() && denominator.is_empty() => None,
                        // Measured: two heights long at 55°, on the baseline of
                        // the upper half.
                        StackKind::Diagonal => {
                            let (x, angle) = (cursor_x + room.slash, 55f32.to_radians());
                            let (dx, dy) = (run_h * angle.cos(), run_h * angle.sin());
                            Some([[x - dx, upper_y - dy], [x + dx, upper_y + dy]])
                        }
                        // Along the wider half, in the middle of the gap.
                        StackKind::Fraction => {
                            let y = lower_y + room.rows.lower + room.rows.gap * 0.5;
                            Some([[cursor_x, y], [cursor_x + room.right, y]])
                        }
                        StackKind::Limits | StackKind::Aligned(_) => None,
                    };
                    if let Some(rule) = rule {
                        all_strokes.push(line_stroke(rule, format, &origin_at, &turned, layer));
                    }
                    local_bounds[0] = local_bounds[0].min(cursor_x);
                    local_bounds[1] = local_bounds[1].min(line_ly + bottom);
                    local_bounds[2] = local_bounds[2].max(cursor_x + room.right);
                    local_bounds[3] = local_bounds[3].max(line_ly + top);
                    cursor_x += room.advance;
                }
                AtomKind::Space | AtomKind::Tab if opts.vertical_text => {
                    // One empty cell down the column; a blank that lands on a
                    // column break is consumed by it (no leading blank cell at
                    // the top of a column).
                    let cell = run_h * 1.4;
                    // Editor hit-testing: the space's own cell (empty at the
                    // top of a column, where it is consumed).
                    if opts.want_glyph_boxes {
                        let col_dx = (v_col - v_col_start) as f32 * entity_h * 1.2;
                        let ly = -(cursor_x + cell);
                        let h = if cursor_x <= 1e-6 { 0.0 } else { cell };
                        let cell_box = [col_dx, ly, col_dx + run_h, ly + h];
                        glyph_boxes.push(glyph_box(atom.char_offset, cell_box, false));
                    }
                    if cursor_x <= 1e-6 {
                        continue;
                    }
                    if v_col_limit != usize::MAX
                        && cursor_x + cell > v_col_limit as f32 * v_cell + 1e-3
                    {
                        v_col += 1;
                        cursor_x = 0.0;
                    } else {
                        cursor_x += cell;
                    }
                }
                // Nothing is drawn for a blank or a tab: only their caret box,
                // over the gap they open.
                AtomKind::Space | AtomKind::Tab => {
                    // The caret has no place among the blanks a line breaks at.
                    let broken_at = !is_last_in_para && Some(ai) > last_visible;
                    if opts.want_glyph_boxes && !broken_at {
                        let blank = [cursor_x, 0.0, pen_end.max(cursor_x), run_h];
                        glyph_boxes.push(glyph_box(atom.char_offset, blank, false));
                    }
                    cursor_x = pen_end;
                }
            }
        }
        // Underline, overline and strikethrough are lines, not glyphs: drawn
        // run by run, over the blanks inside it too, in groups of their own.
        if !opts.vertical_text {
            for run in &placed.runs {
                let format = &formats[run.format];
                let ly = raise(format.state.valign, format.height);
                for y in decoration_rows(format) {
                    let (x0, x1) = (pen_start + run.start, pen_start + run.end);
                    let line = decoration(format, x0, x1, ly, y);
                    all_strokes.push(line_stroke(line, format, &origin_at, &turned, layer));
                }
            }
        }
    }

    let deepest = (0..depths.len()).fold(0, |a, b| if depths[b] > depths[a] { b } else { a });
    let block_top = top_of(depths[deepest]);
    let width = if cols.active() {
        block_width
    } else {
        widest[0]
    };
    let block_left = -attach_h_anchor * width;
    let block = [
        block_left,
        block_top - depths[deepest],
        block_left + width,
        block_top,
    ];

    // The background keeps to the box the text was defined with, and to that of
    // each column. Without a width it goes from where the first line starts to
    // where the last one ends (measured).
    let background = if opts.vertical_text {
        vec![local_bounds]
    } else {
        let column_box = |(column, depth): (usize, &f32)| {
            let defined = cols.height_of(column, opts.rectangle_height);
            let height = defined.unwrap_or(0.0).max(*depth);
            let top = top_of(height);
            let (left, room) = if cols.active() {
                (box_left + cols.offset_of(column), cols.width)
            } else {
                (box_left, rect_w)
            };
            let [left, right] = if room > 0.0 {
                let width = room.max(widest[column]);
                let left = left + attach_h_anchor * (room - width);
                [left, left + width]
            } else {
                span
            };
            [left, top - height, right, top]
        };
        let boxes = depths.iter().enumerate().map(column_box);
        boxes.filter(|[_, bottom, _, top]| top > bottom).collect()
    };

    MTextLayout {
        strokes: all_strokes,
        line_widths,
        line_count: sub_lines.len(),
        line_height: entity_h * ls_factor * (5.0 / 3.0),
        v_offset: baselines[0],
        line_baselines: baselines,
        line_caps: metrics.iter().map(|m| m.cap).collect(),
        line_starts,
        line_chars: sub_lines
            .iter()
            .map(|line| line_chars(&line.atoms, line.line_start_offset))
            .collect(),
        glyph_boxes,
        local_bounds,
        block,
        background,
        columns: cols.count.max(1),
        lacks_a_font: formats.lacks_a_font(),
    }
}

/// `text`, which holds no code, as what draws it and what searches it have to
/// get it: both read codes in the text of a run.
pub(super) fn as_typed(text: &str) -> std::borrow::Cow<'_, str> {
    const SIGNS: [char; 4] = ['%', '\\', '{', '}'];
    if !text.contains(SIGNS) {
        return text.into();
    }
    let spelled = |ch| match ch {
        ch if SIGNS.contains(&ch) => format!("%%{:03}", ch as u32),
        ch => ch.to_string(),
    };
    text.chars().map(spelled).collect::<String>().into()
}

/// A piece of text drawn from `origin` in a run's format.
fn glyph_stroke(
    text: &str,
    format: &RunFormat,
    rotation: f32,
    origin: [f64; 2],
    layer: Option<&InlineColor>,
) -> TextStroke {
    let text = as_typed(text);
    let state = &format.state;
    let (strokes, fill_tris) = lff::tessellate_text_run(
        [0.0, 0.0],
        format.height,
        rotation,
        format.width,
        format.oblique,
        state.tracking,
        &format.font,
        &text,
    );
    TextStroke {
        strokes,
        origin,
        color: state.color.as_ref().and_then(|c| resolve_inline_color(c, layer)),
        by_layer: matches!(state.color, Some(InlineColor::ByLayer)),
        fill_tris,
        plane: None,
        run: Some(GlyphRun {
            text: text.into_owned(),
            font: format.font.clone(),
            height: format.height,
            rotation,
            width_factor: format.width,
            oblique: format.oblique,
            tracking: state.tracking,
            bold: state.bold,
            aci: inline_aci(state),
        }),
    }
}

/// The heights above the baseline of the lines a run's format draws along it.
fn decoration_rows(format: &RunFormat) -> impl Iterator<Item = f32> {
    let state = &format.state;
    let drawn = [state.underline, state.overline, state.strike];
    let rows = if drawn == [false; 3] {
        [0.0; 3]
    } else {
        format.face.decoration_rows()
    };
    let up = format.scales()[1];
    std::iter::zip(rows, drawn).filter_map(move |(row, drawn)| drawn.then_some(row * up))
}

/// The line `y` above the baseline `ly` of a run that goes from `x0` to `x1`:
/// a TrueType font slants it along with its letters (measured).
fn decoration(format: &RunFormat, x0: f32, x1: f32, ly: f32, y: f32) -> [[f32; 2]; 2] {
    let lean = match format.kind {
        FontKind::TrueType => y * format.oblique.tan(),
        _ => 0.0,
    };
    [[x0 + lean, ly + y], [x1 + lean, ly + y]]
}

/// A straight line in a run's colour, given in the frame of its text line.
fn line_stroke(
    [from, to]: [[f32; 2]; 2],
    format: &RunFormat,
    origin_at: &dyn Fn(f32, f32) -> [f64; 2],
    turned: &dyn Fn(f32, f32) -> [f32; 2],
    layer: Option<&InlineColor>,
) -> TextStroke {
    let color = &format.state.color;
    TextStroke {
        strokes: vec![vec![[0.0, 0.0], turned(to[0] - from[0], to[1] - from[1])]],
        origin: origin_at(from[0], from[1]),
        color: color.as_ref().and_then(|c| resolve_inline_color(c, layer)),
        by_layer: matches!(color, Some(InlineColor::ByLayer)),
        fill_tris: Vec::new(),
        plane: None,
        run: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_codes_take_no_room_in_the_measured_text() {
        assert_eq!(resolve_dxf_special_chars("%%uA%%u%%OB%%o%%kC%%K"), "ABC");
    }

    fn style(font_name: &str) -> ResolvedTextStyle {
        ResolvedTextStyle {
            font_name: font_name.to_string(),
            width_factor: 1.0,
            oblique_angle: 0.0,
            is_backward: false,
            is_upside_down: false,
            is_vertical: false,
            files: Default::default(),
        }
    }

    fn stroke_point_count(layout: &MTextLayout) -> usize {
        layout
            .strokes
            .iter()
            .map(|s| s.strokes.iter().map(Vec::len).sum::<usize>() + s.fill_tris.len())
            .sum()
    }

    /// A style whose `.shx` file is not on disk is searched for in the font
    /// folders once, not again for every text drawn in that style.
    #[test]
    fn a_missing_font_file_is_searched_for_once_for_many_texts() {
        let mut doc = document::CadDocument::default();
        let mut gone = document::tables::TextStyle::new("GONE");
        gone.font_file = "ocs_no_such_font_for_lookup.shx".into();
        doc.text_styles.add(gone).unwrap();
        let doc: document::Document = doc.into();
        let searches = || crate::text::font_repo::FOLDER_SEARCHES.with(std::cell::Cell::get);
        let _keep = crate::text::font_repo::KEEP_FONT_PATHS
            .write()
            .unwrap_or_else(|e| e.into_inner());

        let before = searches();
        for _ in 0..50 {
            assert_eq!(
                resolve_text_style("GONE", &doc).font_name,
                "ocs_no_such_font_for_lookup.shx"
            );
        }
        assert_eq!(
            searches() - before,
            1,
            "fifty texts in one style must share one search of the font folders"
        );
    }

    /// AutoCAD 2025 places a bottom-attached MTEXT by the ink of its last
    /// line (in romand.shx "-3,45" sits 0.1905·h up, "Agp" 0.3333·h, "ABC"
    /// on the point) and centres a middle-attached one on its ink box.
    #[test]
    fn bottom_and_middle_attachments_follow_the_ink() {
        let layout = |value: &str, v_anchor| {
            layout_mtext(&MTextRenderOpts {
                layer_color: None,
                columns: Default::default(),
                value,
                insertion: [0.0, 0.0, 0.0],
                height: 10.0,
                rect_w: 0.0,
                rotation: 0.0,
                style: &style("txt"),
                attach_h_anchor: 0.5,
                v_anchor,
                line_spacing_factor: 1.0,
                exact_line_spacing: false,
                rectangle_height: 0.0,
                vertical_text: false,
                want_glyph_boxes: false,
                break_long_words: false,
            })
        };

        // Baseline above the point, as AutoCAD measures with txt.shx at h 10.
        let close = |value: &str, v_anchor, expected: f32| {
            let v_offset = layout(value, v_anchor).v_offset;
            assert!(
                (v_offset - expected).abs() < 1e-3,
                "{value}: {v_offset} != {expected}"
            );
        };
        close("ABC", MTextVAnchor::Bottom, 0.0);
        close("Agp", MTextVAnchor::Bottom, 10.0 / 3.0);
        close("ABC", MTextVAnchor::Middle, -5.0);
        close("Agp", MTextVAnchor::Middle, -10.0 / 3.0);

        // Only the last line's descender counts.
        let two = layout("Agp\\PABC", MTextVAnchor::Bottom);
        assert!((two.v_offset - two.line_height).abs() < 1e-3);
        let two = layout("ABC\\PAgp", MTextVAnchor::Bottom);
        assert!((two.v_offset - two.line_height - 10.0 / 3.0).abs() < 1e-3);
    }

    /// A typeface that is not installed draws in the stand-in of any missing
    /// font, not in the text style's.
    #[test]
    fn unresolved_inline_font_still_draws() {
        let base = "txt";
        let missing = "__definitely_not_an_installed_font__";
        let mut state = RunState::default();
        state.font = Some(missing.to_string());

        assert_eq!(resolve_font(&state, &style(base)), missing);

        let layout = layout_mtext(&MTextRenderOpts {
            layer_color: None,
            columns: Default::default(),
            value: "{\\f__definitely_not_an_installed_font__|b0|i0|c0|p34;Storage Units}",
            insertion: [0.0, 0.0, 0.0],
            height: 2.5,
            rect_w: 0.0,
            rotation: 0.0,
            style: &style(base),
            attach_h_anchor: 0.0,
            v_anchor: MTextVAnchor::Top,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: false,
            break_long_words: false,
        });

        assert!(
            stroke_point_count(&layout) > 0,
            "unresolvable inline \\f should still render"
        );
    }

    #[test]
    fn block_style_font_name_from_ttf_file_renders_mtext() {
        let layout = layout_mtext(&MTextRenderOpts {
            layer_color: None,
            columns: Default::default(),
            value: "FERRAGAMO",
            insertion: [0.0, 0.0, 0.0],
            height: 20.0,
            rect_w: 0.0,
            rotation: 0.0,
            style: &style("arial"),
            attach_h_anchor: 0.0,
            v_anchor: MTextVAnchor::Top,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: false,
            break_long_words: false,
        });

        assert!(
            stroke_point_count(&layout) > 0,
            "style font derived from arial.ttf should produce drawable block text"
        );
    }

    #[test]
    fn explicit_column_break_is_not_balanced_twice() {
        let layout = layout_mtext(&MTextRenderOpts {
            layer_color: None,
            columns: MTextColumns {
                count: 3,
                width: 10.0,
                gutter: 2.0,
                auto_height: true,
                ..Default::default()
            },
            value: "one\\Ptwo\\Nthree",
            insertion: [0.0, 0.0, 0.0],
            height: 1.0,
            rect_w: 34.0,
            rotation: 0.0,
            style: &style("txt"),
            attach_h_anchor: 0.0,
            v_anchor: MTextVAnchor::Top,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: false,
            break_long_words: false,
        });

        let origin_x = |text: &str| {
            layout
                .strokes
                .iter()
                .find_map(|stroke| {
                    stroke
                        .run
                        .as_ref()
                        .filter(|run| run.text == text)
                        .map(|_| stroke.origin[0])
                })
                .unwrap()
        };
        assert!((origin_x("two") - origin_x("one")).abs() < 1e-6);
        assert!((origin_x("three") - 12.0).abs() < 1e-6);
    }
}

#[cfg(test)]
mod adapter_tests {
    use super::*;

    /// Glyph text + state of the first renderable run.
    fn first_run(lines: &[MTextLine]) -> (String, RunState) {
        for l in lines {
            for r in &l.runs {
                if let MTextRunKind::Glyphs(t) = &r.kind {
                    return (t.clone(), r.state.clone());
                }
            }
        }
        panic!("no glyph run produced");
    }

    #[test]
    fn plain_text_is_default_state() {
        let lines = adapt_mtext_paragraphs("Hello", 2.5, 1.0);
        assert_eq!(lines.len(), 1);
        let (t, st) = first_run(&lines);
        assert_eq!(t, "Hello");
        assert_eq!(st, RunState::default());
    }

    #[test]
    fn relative_height_is_a_factor() {
        // `\H2x;` multiplies the current height → height_mul 2.0, independent of
        // the entity height. (This is the case that needed document's MTextScalar.)
        let (_, st) = first_run(&adapt_mtext_paragraphs("\\H2x;big", 2.5, 1.0));
        assert!((st.height_mul - 2.0).abs() < 1e-4, "got {}", st.height_mul);
    }

    #[test]
    fn absolute_height_resolves_against_entity_height() {
        // `\H5;` is an absolute height → divided by the entity height (2.5) → 2.0.
        let (_, st) = first_run(&adapt_mtext_paragraphs("\\H5;abs", 2.5, 1.0));
        assert!((st.height_mul - 2.0).abs() < 1e-4, "got {}", st.height_mul);
    }

    /// `\W0.7;` replaces the width factor of the style; `\W0.7x;` multiplies
    /// the one in force (#5846). A run keeps it relative to the style's.
    #[test]
    fn an_absolute_width_code_replaces_the_width_of_the_style() {
        let drawn = |value: &str, style: f32| {
            let (_, state) = first_run(&adapt_mtext_paragraphs(value, 2.5, style));
            state.width_mul * style
        };
        for (value, style, width) in [
            ("x", 0.7, 0.7),
            ("\\W0.7;x", 1.0, 0.7),
            ("\\W0.7;x", 0.7, 0.7),
            ("{\\W1;x}", 0.75, 1.0),
            ("\\W0.5x;x", 0.8, 0.4),
            ("\\W2;\\W0.5x;x", 0.8, 1.0),
        ] {
            assert!((drawn(value, style) - width).abs() < 1e-5, "{value} in {style}");
        }
        // Outside the braces the text is in the style's width again.
        let lines = adapt_mtext_paragraphs("{\\W1;a}b\\Pc", 2.5, 0.75);
        let widths: Vec<f32> = lines
            .iter()
            .flat_map(|line| &line.runs)
            .map(|run| run.state.width_mul * 0.75)
            .collect();
        assert_eq!(widths.len(), 3);
        assert!((widths[0] - 1.0).abs() < 1e-5 && widths[1] == 0.75 && widths[2] == 0.75);
    }

    #[test]
    fn color_font_oblique_valign_decoration() {
        let (_, c) = first_run(&adapt_mtext_paragraphs("\\C1;red", 2.5, 1.0));
        assert_eq!(c.color, Some(InlineColor::Aci(1)));

        let (_, f) = first_run(&adapt_mtext_paragraphs("\\fArial;x", 2.5, 1.0));
        assert_eq!(f.font.as_deref(), Some("Arial"));

        let (_, q) = first_run(&adapt_mtext_paragraphs("\\Q15;x", 2.5, 1.0));
        assert!((q.oblique_rad.unwrap() - 15f32.to_radians()).abs() < 1e-4);

        let (_, w) = first_run(&adapt_mtext_paragraphs("\\W1.5;x", 2.5, 1.0));
        assert!((w.width_mul - 1.5).abs() < 1e-4);

        let (_, a) = first_run(&adapt_mtext_paragraphs("\\A1;x", 2.5, 1.0));
        assert_eq!(a.valign, 1);

        let (_, d) = first_run(&adapt_mtext_paragraphs("\\Lunder\\l", 2.5, 1.0));
        assert!(d.underline);
    }

    #[test]
    fn font_italic_flag_is_kept_apart_from_the_oblique_angle() {
        // The face or the slant of italics is picked with the font
        // (`RunFormat::new`).
        let (_, it) = first_run(&adapt_mtext_paragraphs("\\fArial|i1;x", 2.5, 1.0));
        assert_eq!((it.italic, it.oblique_rad), (true, None));
        let (_, up) = first_run(&adapt_mtext_paragraphs("\\fArial|i0;x", 2.5, 1.0));
        assert_eq!((up.italic, up.oblique_rad), (false, None));
        let (_, q) = first_run(&adapt_mtext_paragraphs("\\Q30;\\fArial|i1;x", 2.5, 1.0));
        let slant = q.oblique_rad.unwrap();
        assert!((slant - 30f32.to_radians()).abs() < 1e-4, "got {slant}");
    }

    /// `\F` names a font file, folder and all, and the big font of it.
    #[test]
    fn a_font_code_keeps_the_names_of_its_files() {
        let font = |value: &str| {
            let (_, state) = first_run(&adapt_mtext_paragraphs(value, 2.5, 1.0));
            (state.font.unwrap(), state.font_file)
        };
        let file = |name: &str| (name.to_string(), true);
        assert_eq!(font("{\\Fromans|c0;x}"), file("romans"));
        assert_eq!(font("{\\Fromans.shx,gbcbig.shx|c134;x}"), file("romans.shx,gbcbig.shx"));
        assert_eq!(font("{\\FC:/Fonts/romans.shx;x}"), file("C:/Fonts/romans.shx"));
        assert_eq!(font("{\\fArial|b0|i0|c0|p34;x}"), ("Arial".to_string(), false));
    }

    #[test]
    fn stacking_keeps_its_halves_apart() {
        // `\S` reaches layout as a stack, not as flattened text: the halves
        // share one slot, which is what keeps a fraction from widening the line.
        let stack = |value: &str| {
            let lines = adapt_mtext_paragraphs(value, 2.5, 1.0);
            match &lines[0].runs[0].kind {
                MTextRunKind::Stack {
                    numerator,
                    denominator,
                    kind,
                } => (numerator.clone(), denominator.clone(), *kind),
                other => panic!("expected a stack run, got {other:?}"),
            }
        };
        let halves = |a: &str, b: &str, kind| (a.to_string(), b.to_string(), kind);
        assert_eq!(stack("\\S1/2;"), halves("1", "2", StackKind::Fraction));
        assert_eq!(stack("\\S1^2;"), halves("1", "2", StackKind::Limits));
        assert_eq!(stack("\\S1#2;"), halves("1", "2", StackKind::Diagonal));
        // The character after `~` is the one the halves line up on.
        assert_eq!(stack("\\S1.5~.2.25;"), halves("1.5", "2.25", StackKind::Aligned('.')));
        assert_eq!(stack("\\S1,5~,2,25;"), halves("1,5", "2,25", StackKind::Aligned(',')));
        // Without a sign there is only an upper half, and either may be empty.
        assert_eq!(stack("\\S1;"), halves("1", "", StackKind::Limits));
        assert_eq!(stack("\\S/2;"), halves("", "2", StackKind::Fraction));
        assert_eq!(stack("\\S;"), halves("", "", StackKind::Limits));
    }

    #[test]
    fn paragraph_breaks_split_lines() {
        let lines = adapt_mtext_paragraphs("a\\Pb\\Pc", 2.5, 1.0);
        assert_eq!(lines.len(), 3);
    }
}

#[cfg(test)]
mod v_anchor_tests {
    use super::*;

    /// The highest point the layout actually DRAWS, in entity-local units.
    /// `glyph_boxes` are the cap box the editor's caret rides on, not the ink,
    /// so they cannot answer this.
    fn ink_top(l: &MTextLayout) -> f32 {
        l.strokes
            .iter()
            .flat_map(|s| {
                s.strokes
                    .iter()
                    .flatten()
                    .map(move |p| s.origin[1] as f32 + p[1])
            })
            .fold(f32::MIN, f32::max)
    }

    fn txt_style() -> ResolvedTextStyle {
        ResolvedTextStyle {
            font_name: "txt".to_string(),
            width_factor: 1.0,
            oblique_angle: 0.0,
            is_backward: false,
            is_upside_down: false,
            is_vertical: false,
            files: Default::default(),
        }
    }

    fn layout_at_top(value: &str, height: f32) -> MTextLayout {
        let style = txt_style();
        layout_mtext(&MTextRenderOpts {
            layer_color: None,
            columns: Default::default(),
            value,
            insertion: [0.0, 0.0, 0.0],
            height,
            rect_w: 0.0,
            rotation: 0.0,
            style: &style,
            attach_h_anchor: 0.0,
            v_anchor: MTextVAnchor::Top,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: true,
            break_long_words: false,
        })
    }

    #[test]
    fn a_fraction_centres_its_halves_but_a_tolerance_stays_left() {
        // Where the half that draws `text` starts and ends.
        let style = txt_style();
        let mut formats = Formats::new(&style, 2.5);
        let format = formats.of(&RunState::default());
        let at = |layout: &MTextLayout, text: &str| {
            let stroke = layout
                .strokes
                .iter()
                .find(|s| s.run.as_ref().is_some_and(|r| r.text == text))
                .unwrap();
            let pen = stroke.origin[0] as f32;
            let room = measure(&formats[format], text);
            (pen + room.lead(), pen + room.right)
        };
        let layout = layout_at_top(r"\S12/axbxc;", 2.5);
        let ((nl, nr), (dl, dr)) = (at(&layout, "12"), at(&layout, "axbxc"));
        assert!(nl > dl, "the narrower numerator is indented");
        assert!(
            ((nl + nr) - (dl + dr)).abs() < 1e-3,
            "both halves share one centre"
        );
        let layout = layout_at_top(r"\S+0.1^-0.25;", 2.5);
        let ((tl, _), (bl, _)) = (at(&layout, "+0.1"), at(&layout, "-0.25"));
        assert!((tl - bl).abs() < 1e-3, "a tolerance stack stays left");
    }

    #[test]
    fn tabs_and_vertical_text_get_one_caret_box_per_character() {
        // A tab is one caret slot spanning the gap up to its stop.
        let layout = layout_at_top("a\tb", 2.5);
        let mut boxes: Vec<_> = layout.glyph_boxes.iter().collect();
        boxes.sort_by_key(|b| b.vis);
        assert_eq!(boxes.iter().map(|b| b.vis).collect::<Vec<_>>(), [0, 1, 2]);
        let (a, tab, b) = (boxes[0], boxes[1], boxes[2]);
        assert!((tab.xmin - a.xmax).abs() < 1e-3 && (tab.xmax - b.xmin).abs() < 1e-3);
        // Vertical text: every character and space has its cell, going down.
        let style = ResolvedTextStyle {
            font_name: "txt".to_string(),
            width_factor: 1.0,
            oblique_angle: 0.0,
            is_backward: false,
            is_upside_down: false,
            is_vertical: true,
            files: Default::default(),
        };
        let layout = layout_mtext(&MTextRenderOpts {
            layer_color: None,
            columns: Default::default(),
            value: "ab c",
            insertion: [0.0, 0.0, 0.0],
            height: 2.5,
            rect_w: 0.0,
            rotation: 0.0,
            style: &style,
            attach_h_anchor: 0.0,
            v_anchor: MTextVAnchor::Top,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: true,
            want_glyph_boxes: true,
            break_long_words: false,
        });
        let mut boxes: Vec<_> = layout.glyph_boxes.iter().collect();
        boxes.sort_by_key(|b| b.vis);
        assert_eq!(
            boxes.iter().map(|b| b.vis).collect::<Vec<_>>(),
            [0, 1, 2, 3]
        );
        assert!(boxes.windows(2).all(|w| w[1].ymax <= w[0].ymin + 1e-3));
    }

    /// The top of what a line draws sits at the insertion point.
    ///
    /// For ordinary letters that is the cap height and nothing moves. A symbol
    /// font's glyphs straddle the cap box on purpose — the diameter sign's
    /// stroke overhangs it — and anchoring by the nominal cap hung the glyph
    /// above where the drawing expects it, by the size of the overhang.
    #[test]
    fn a_glyph_that_overhangs_the_cap_still_starts_at_the_insertion_point() {
        // The benchmark's own case: a diameter sign at height 3, whose stroke
        // reaches 11.2117 of 9 cap units — 3.7372 in world units, not 3.
        let top = ink_top(&layout_at_top("{\\Fgdt.shx;n}", 3.0));
        assert!(
            top.abs() < 0.05,
            "the glyph draws down from {top}, not from the insertion point"
        );
    }

    /// …and plain text must not move: its letters stop at the cap, so the top
    /// anchor stays the cap height exactly as before.
    #[test]
    fn plain_text_still_hangs_from_its_cap_height() {
        for s in ["ABC", "abc", "Hello world"] {
            let top = ink_top(&layout_at_top(s, 3.0));
            assert!(top <= 0.05, "{s:?} drew above the insertion point ({top})");
            // An all-lowercase line stops at its x-height and must NOT be
            // pulled up to meet the insertion point.
            assert!(
                top > -3.0,
                "{s:?} was pushed down to {top}; the cap should still anchor it"
            );
        }
    }

    #[test]
    fn right_to_left_runs_read_backwards_in_place() {
        fn reorder(words: &[&str]) -> Vec<String> {
            let atoms: Vec<super::LayoutAtom> = words
                .iter()
                .map(|w| super::LayoutAtom {
                    kind: if *w == " " {
                        super::AtomKind::Space
                    } else {
                        super::AtomKind::Word(w.to_string())
                    },
                    format: 0,
                    run: 0,
                    char_offset: 0,
                    room: Default::default(),
                    breaks: true,
                })
                .collect();
            let style = super::ResolvedTextStyle::default();
            let mut formats = super::Formats::new(&style, 1.0);
            assert_eq!(formats.of(&super::RunState::default()), 0);
            super::reorder_rtl_runs(atoms, &formats)
                .into_iter()
                .map(|a| match a.kind {
                    super::AtomKind::Word(w) => w,
                    super::AtomKind::Space => " ".to_string(),
                    _ => String::new(),
                })
                .collect()
        }

        // A run of right-to-left words turns round with the spaces after it;
        // everything else keeps its order.
        assert_eq!(
            reorder(&["אבג", " ", "דה", " ", "abc"]),
            vec![" ", "דה", " ", "אבג", "abc"]
        );
        assert_eq!(
            reorder(&["Hello", " ", "world"]),
            vec!["Hello", " ", "world"]
        );
        // A word starting with multi-byte punctuation ends the run whole.
        assert_eq!(reorder(&["שלום", " ", "«x"]), vec![" ", "שלום", "«x"]);
    }

    /// A space formatted apart from the right-to-left words before it is not
    /// theirs: `{\\fArial|b0|i0|c178|p34;رقم اللوحة } AR-3007`, as another
    /// program writes it, keeps the gap before `AR-3007`.
    #[test]
    fn a_space_of_another_format_does_not_turn_round_with_the_run() {
        let style = super::ResolvedTextStyle::default();
        let mut formats = super::Formats::new(&style, 1.0);
        let plain = formats.of(&super::RunState::default());
        let arabic = formats.of(&super::RunState {
            font: Some("Arial".to_string()),
            ..Default::default()
        });
        let line = |spaces: &[usize]| -> String {
            // Each format is a run of its own.
            let atom = |kind, format| super::LayoutAtom {
                kind,
                format,
                run: format,
                char_offset: 0,
                room: Default::default(),
                breaks: true,
            };
            let word = |w: &str, format| atom(super::AtomKind::Word(w.to_string()), format);
            let space = |format| atom(super::AtomKind::Space, format);
            let mut atoms = vec![word("رقم", arabic), space(arabic), word("اللوحة", arabic)];
            atoms.extend(spaces.iter().map(|format| space(*format)));
            atoms.push(word("AR-3007", plain));
            super::reorder_rtl_runs(atoms, &formats)
                .into_iter()
                .map(|a| match a.kind {
                    super::AtomKind::Word(w) => w,
                    _ => " ".to_string(),
                })
                .collect()
        };
        assert_eq!(line(&[arabic, plain]), " اللوحة رقم AR-3007");
        assert_eq!(line(&[plain]), "اللوحة رقم AR-3007");
        // Its own spaces still turn round with it.
        assert_eq!(line(&[arabic]), " اللوحة رقمAR-3007");
        assert_eq!(line(&[arabic, arabic]), "  اللوحة رقمAR-3007");
    }

    /// #4975: a number inside an Arabic sentence split it into runs that
    /// each turned round alone, so the words came out in the wrong order
    /// with the number glued to one of them.
    #[test]
    fn a_number_does_not_end_a_right_to_left_run() {
        fn reorder(text: &str) -> String {
            let mut atoms: Vec<super::LayoutAtom> = Vec::new();
            for (i, w) in text.split(' ').enumerate() {
                if i > 0 {
                    atoms.push(super::LayoutAtom {
                        kind: super::AtomKind::Space,
                        format: 0,
                        run: 0,
                        char_offset: 0,
                        room: Default::default(),
                        breaks: true,
                    });
                }
                atoms.push(super::LayoutAtom {
                    kind: super::AtomKind::Word(w.to_string()),
                    format: 0,
                    run: 0,
                    char_offset: 0,
                    room: Default::default(),
                    breaks: true,
                });
            }
            let style = super::ResolvedTextStyle::default();
            let mut formats = super::Formats::new(&style, 1.0);
            assert_eq!(formats.of(&super::RunState::default()), 0);
            super::reorder_rtl_runs(atoms, &formats)
                .into_iter()
                .map(|a| match a.kind {
                    super::AtomKind::Word(w) => w,
                    _ => " ".to_string(),
                })
                .collect()
        }

        // Between two words, and after the last one.
        assert_eq!(reorder("شارع 25 متر"), "متر 25 شارع");
        assert_eq!(reorder("العرض 25"), "25 العرض");
        assert_eq!(reorder("عرض الشارع 12.50 م"), "م 12.50 الشارع عرض");
        assert_eq!(reorder("שלום 25 עולם"), "עולם 25 שלום");
        // A word of letters and digits is part of the run.
        assert_eq!(reorder("مساحة 20 م2"), "م2 20 مساحة");
        // The same word as the layout hands it over, with the mark that
        // `rtl_display_word` puts after its letters.
        let marked = super::rtl_display_word("م2".to_string());
        assert_ne!(marked, "م2");
        assert_eq!(
            reorder(&format!("مساحة 20 {marked}")),
            format!("{marked} 20 مساحة")
        );
        // Punctuation between two words of the run stays in it; after the
        // last one it stays where it is.
        assert_eq!(reorder("طول : عرض"), "عرض : طول");
        assert_eq!(reorder("طول عرض -"), " عرض طول-");
        // A number before the first right-to-left word stays in front, and
        // a left-to-right word still ends the run.
        assert_eq!(reorder("25 متر"), "25 متر");
        assert_eq!(reorder("العرض 25 mm"), " 25 العرضmm");
        // Without right-to-left words nothing moves.
        assert_eq!(reorder("width 25 - 30 mm"), "width 25 - 30 mm");
    }

    /// An SHX word fits its line on its own ink, from where its pen starts:
    /// the text before it counts at full advance, the word without its two
    /// bearings. In `bear_shx_style` at height 8 the second word of
    /// `AAAA AAAA` starts at 38 and inks 28 (66 in all); `BBBB AAAA` too (66,
    /// though its line inks 68); `AAAA BBBB` needs 38 + 30 = 68 (though its
    /// line inks 66).
    #[test]
    fn an_shx_word_fits_its_line_on_its_own_ink() {
        use crate::entities::text_support::{layout_mtext, MTextRenderOpts, MTextVAnchor};
        let style = crate::text::test_font::bear_shx_style();
        let lines = |value: &str, rect_w: f32| {
            layout_mtext(&MTextRenderOpts {
                layer_color: None,
                columns: Default::default(),
                value,
                insertion: [0.0, 0.0, 0.0],
                height: 8.0,
                rect_w,
                rotation: 0.0,
                style: &style,
                attach_h_anchor: 0.0,
                v_anchor: MTextVAnchor::Top,
                line_spacing_factor: 1.0,
                exact_line_spacing: false,
                rectangle_height: 0.0,
                vertical_text: false,
                want_glyph_boxes: false,
                break_long_words: false,
            })
            .line_count
        };
        assert_eq!(lines("AAAA AAAA", 71.0), 1, "the full advances fit");
        assert_eq!(lines("AAAA AAAA", 67.0), 1, "the word's ink fits");
        assert_eq!(lines("AAAA AAAA", 65.0), 2, "the word's ink does not fit");
        assert_eq!(lines("BBBB AAAA", 67.0), 1, "the first word keeps its bearing");
        assert_eq!(lines("AAAA BBBB", 67.0), 2, "the second word inks from its pen");
        assert_eq!(lines("AAAA BBBB", 68.5), 1);
        // An arc counts by the box around its chord: `C` inks 4 wide and
        // takes 4 + 0.207 * 4.
        assert_eq!(lines("AAAA C", 42.5), 2, "its ink would fit: 38 + 4");
        assert_eq!(lines("AAAA C", 43.0), 1, "38 + 4.83");
        // Slanted 45 degrees the stem of `I` leans 8: `AAAI` inks 2 to 36,
        // not to 28, and `IIII`, as long as it leans, takes no more room
        // before a word than upright.
        assert_eq!(lines("AAAA AAAI", 64.5), 1, "upright: 38 + 28 - 2");
        assert_eq!(lines("\\Q45;AAAA AAAI", 71.5), 2, "slanted: 38 + 36 - 2");
        assert_eq!(lines("\\Q45;AAAA AAAI", 72.5), 1);
        assert_eq!(lines("\\Q45;IIII AAAA", 66.5), 1, "38 + 30 - 2");
        assert_eq!(lines("\\Q45;IIII AAAA", 65.5), 2);
    }

    /// An SHX line sits on its ink, as a TrueType one does: its first
    /// glyph's left bearing and its last glyph's right bearing stay out of
    /// the line, so a left-aligned line inks from the edge and a centred or
    /// right-aligned one puts its ink on the anchor (the reference explodes a
    /// romans.shx `CODE BOOK` into a text at -3, -95 and -187 for the three:
    /// `C` has a left bearing of 3, `K` a right one of 3, and the line
    /// advances 190). In `bear_shx_style` `AAAA` advances 32 and inks 28,
    /// `BBBB` inks 30.
    #[test]
    fn an_shx_line_sits_on_its_ink() {
        use crate::entities::text_support::{layout_mtext, MTextRenderOpts, MTextVAnchor};
        let style = crate::text::test_font::bear_shx_style();
        let ink = |value: &str, rect_w: f32, attach_h_anchor: f32| {
            let layout = layout_mtext(&MTextRenderOpts {
                layer_color: None,
                columns: Default::default(),
                value,
                insertion: [0.0, 0.0, 0.0],
                height: 8.0,
                rect_w,
                rotation: 0.0,
                style: &style,
                attach_h_anchor,
                v_anchor: MTextVAnchor::Top,
                line_spacing_factor: 1.0,
                exact_line_spacing: false,
                rectangle_height: 0.0,
                vertical_text: false,
                want_glyph_boxes: false,
                break_long_words: false,
            });
            let xs: Vec<f32> = layout
                .strokes
                .iter()
                .flat_map(|run| {
                    run.strokes
                        .iter()
                        .flatten()
                        .map(move |point| run.origin[0] as f32 + point[0])
                })
                .collect();
            let min = xs.iter().copied().fold(f32::INFINITY, f32::min);
            let max = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let [x0, _, x1, _] = layout.local_bounds;
            assert!((x0 - min).abs() < 1e-3 && (x1 - max).abs() < 1e-3, "box {x0} {x1}");
            [min, max, layout.line_widths[0]]
        };
        let near = |got: [f32; 3], want: [f32; 3]| {
            assert!(
                got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-3),
                "ink {got:?}, want {want:?}"
            );
        };
        near(ink("AAAA", 0.0, 0.0), [0.0, 28.0, 28.0]);
        near(ink("AAAA", 0.0, 0.5), [-14.0, 14.0, 28.0]);
        near(ink("AAAA", 0.0, 1.0), [-28.0, 0.0, 28.0]);
        near(ink("BBBB", 0.0, 1.0), [-30.0, 0.0, 30.0]);
        near(ink("AAAA", 40.0, 0.5), [-14.0, 14.0, 28.0]);
        // Without a box there is nothing to fill: a justified line goes by the
        // attachment, and a distributed one is centred whatever that is.
        near(ink("\\pxqj;AAAA", 0.0, 0.5), [-14.0, 14.0, 28.0]);
        near(ink("\\pxqj;AAAA", 0.0, 1.0), [-28.0, 0.0, 28.0]);
        near(ink("\\pxqd;AAAA", 0.0, 0.0), [-14.0, 14.0, 28.0]);
        near(ink("\\pxqd;AAAA", 0.0, 1.0), [-14.0, 14.0, 28.0]);
        near(ink("\\pxql;AAAA", 0.0, 1.0), [0.0, 28.0, 28.0]);
        // The ink is the slanted one: at 45 degrees the stem of `I`, at 4,
        // leans to 12, past its advance of 8, and `AI` inks 2 to 20.
        near(ink("\\Q45;AI", 0.0, 0.0), [0.0, 18.0, 18.0]);
        near(ink("\\Q45;AI", 0.0, 1.0), [-18.0, 0.0, 18.0]);
        // At 70 degrees it passes the `A` after it (4 + 8 tan 70 = 25.98).
        let end = 4.0 + 8.0 * 70f32.to_radians().tan();
        near(ink("\\Q70;IA", 0.0, 1.0), [4.0 - end, 0.0, end - 4.0]);
    }

    /// A width up to a tenth of the text height does not wrap: the title
    /// block of #2470 stores widths of 1.0 to 1.4 for 25 to 40 high text.
    /// Past that it wraps word by word, at any height.
    #[test]
    fn a_width_up_to_a_tenth_of_the_height_does_not_wrap() {
        use crate::entities::text_support::{
            layout_mtext, MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
        };
        let style = ResolvedTextStyle {
            font_name: "Standard".to_string(),
            width_factor: 1.0,
            oblique_angle: 0.0,
            is_backward: false,
            is_upside_down: false,
            is_vertical: false,
            files: Default::default(),
        };
        let lines = |height: f32, rect_w: f32| {
            layout_mtext(&MTextRenderOpts {
                layer_color: None,
                columns: Default::default(),
                value: "AAA BBB CCC",
                insertion: [0.0, 0.0, 0.0],
                height,
                rect_w,
                rotation: 0.0,
                style: &style,
                attach_h_anchor: 0.5,
                v_anchor: MTextVAnchor::Top,
                line_spacing_factor: 1.0,
                exact_line_spacing: false,
                rectangle_height: 0.0,
                vertical_text: false,
                want_glyph_boxes: false,
                break_long_words: false,
            })
            .line_count
        };
        for height in [4.0, 40.0, 400.0] {
            assert_eq!(lines(height, 0.0), 1, "h {height}, no width");
            assert_eq!(lines(height, 0.032 * height), 1, "h {height}, title block");
            assert_eq!(lines(height, 0.1 * height), 1, "h {height}, a tenth");
            assert_eq!(lines(height, 0.11 * height), 3, "h {height}, past a tenth");
            assert_eq!(lines(height, 0.15 * height), 3, "h {height}");
        }
        // A width that holds the line keeps it whole, as before.
        assert_eq!(lines(40.0, 1000.0), 1);
    }

    /// A TrueType word fits its line on its own ink too, not on the line's:
    /// the reference breaks `LINE 2` in a box as wide as the line's ink, up
    /// to the bearing `L` has over that of `2` (Arial at height 10: ink
    /// 40.95, one line from 41.56). Slanted, every word leans by its box.
    /// The line itself is as wide as its ink, leant by its tallest word.
    #[test]
    fn a_truetype_word_fits_its_line_on_its_own_ink() {
        use crate::entities::text_support::{
            layout_mtext, text_local_bounds, MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
        };
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fonts/latin.ttf"
        ))
        .expect("bundled web font");
        let (family, _) = crate::text::sysfont::register_font_file("WrapOnInk-Test.ttf", &bytes)
            .expect("a face");
        let layout = |value: &str, rect_w: f32, oblique_angle: f32| {
            layout_mtext(&MTextRenderOpts {
                layer_color: None,
                columns: Default::default(),
                value,
                insertion: [0.0, 0.0, 0.0],
                height: 10.0,
                rect_w,
                rotation: 0.0,
                style: &ResolvedTextStyle {
                    font_name: family.clone(),
                    width_factor: 1.0,
                    oblique_angle,
                    is_backward: false,
                    is_upside_down: false,
                    is_vertical: false,
                    files: Default::default(),
                },
                attach_h_anchor: 0.0,
                v_anchor: MTextVAnchor::Top,
                line_spacing_factor: 1.0,
                exact_line_spacing: false,
                rectangle_height: 0.0,
                vertical_text: false,
                want_glyph_boxes: false,
                break_long_words: false,
            })
        };
        let one_line_from = |value: &str, need: f32, oblique: f32| {
            let lines = |rect_w: f32| layout(value, rect_w, oblique).line_count;
            assert_eq!(lines(need + 0.01), 1, "{value} at {oblique} in {need}");
            assert_eq!(lines(need - 0.01), 2, "{value} at {oblique} in {need}");
        };
        let bounds = |text: &str| text_local_bounds(&family, text, 10.0, 1.0, 0.0).unwrap();
        let bearing = |text: &str| bounds(text).ink_min[0];
        let top = |text: &str| bounds(text).ink_max[1];
        let ink = |value: &str| layout(value, 0.0, 0.0).line_widths[0];

        assert!(bearing("L") > bearing("2") + 0.1);
        one_line_from("LINE 2", ink("LINE 2") + bearing("L") - bearing("2"), 0.0);
        one_line_from("2 LINE", ink("2 LINE") + bearing("2") - bearing("L"), 0.0);
        let slant = 15f32.to_radians();
        let lean = |text: &str| slant.tan() * top(text);
        one_line_from(
            "LINE 2",
            ink("LINE 2") + bearing("L") - bearing("2") + lean("LINE") + lean("2"),
            slant,
        );

        let near = |got: f32, want: f32| assert!((got - want).abs() < 1e-3, "{got}, want {want}");
        // `f` inks past its advance, and that counts.
        let of = bounds("of");
        assert!(of.ink_max[0] > of.advance + 0.1);
        near(ink("of"), of.ink_max[0] - of.ink_min[0]);
        near(layout("H on", 0.0, slant).line_widths[0], ink("H on") + lean("H"));
        // Slanted, the line still starts at `H`, whatever `g` reaches.
        near(layout("Hg", 0.0, slant).line_widths[0], ink("Hg") + lean("H"));
    }

    /// A word split into runs by a format change wraps as one word: the
    /// title block of #2470 stores "BİLGİLERİ" as "B", a font change, then
    /// "İLGİLERİ", and it was cut between the two.
    #[test]
    fn a_word_split_by_a_format_change_wraps_whole() {
        use crate::entities::text_support::{
            layout_mtext, MTextLayout, MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
        };
        let style = ResolvedTextStyle {
            font_name: "Standard".to_string(),
            width_factor: 1.0,
            oblique_angle: 0.0,
            is_backward: false,
            is_upside_down: false,
            is_vertical: false,
            files: Default::default(),
        };
        let layout = |value: &str, rect_w: f32| -> MTextLayout {
            layout_mtext(&MTextRenderOpts {
                layer_color: None,
                columns: Default::default(),
                value,
                insertion: [0.0, 0.0, 0.0],
                height: 17.5,
                rect_w,
                rotation: 0.0,
                style: &style,
                attach_h_anchor: 0.0,
                v_anchor: MTextVAnchor::Top,
                line_spacing_factor: 1.0,
                exact_line_spacing: false,
                rectangle_height: 0.0,
                vertical_text: false,
                want_glyph_boxes: false,
                break_long_words: false,
            })
        };
        // One word, narrower box: it stays on one line.
        assert_eq!(layout("B\\C1;ILGILERI", 8.44).line_count, 1);
        assert_eq!(layout("{\\C2;B}ILGILERI", 8.44).line_count, 1);
        // The word moves to the next line whole, as the same word without
        // the change does.
        let plain = layout("AAA BBB", 80.0);
        let split = layout("AAA B\\C1;BB", 80.0);
        assert_eq!(plain.line_count, 2);
        assert_eq!(split.line_count, 2);
        for (a, b) in plain.line_widths.iter().zip(&split.line_widths) {
            assert!((a - b).abs() < 1e-3, "{a} vs {b}");
        }
    }

    /// Baseline of each line, as a multiple of the text height, for a
    /// top-left MTEXT at the origin.
    fn baselines_in_heights(value: &str, height: f32, exact: bool, factor: f32) -> Vec<f32> {
        use crate::entities::text_support::{
            layout_mtext, MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
        };
        let style = ResolvedTextStyle {
            font_name: "Standard".to_string(),
            width_factor: 1.0,
            oblique_angle: 0.0,
            is_backward: false,
            is_upside_down: false,
            is_vertical: false,
            files: Default::default(),
        };
        let layout = layout_mtext(&MTextRenderOpts {
            layer_color: None,
            columns: Default::default(),
            value,
            insertion: [0.0, 0.0, 0.0],
            height,
            rect_w: 6.0 * height,
            rotation: 0.0,
            style: &style,
            attach_h_anchor: 0.0,
            v_anchor: MTextVAnchor::Top,
            line_spacing_factor: factor,
            exact_line_spacing: exact,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: false,
            break_long_words: false,
        });
        // One run per line here; its lowest point is the baseline of "AAA",
        // "BBB" or "CCC".
        layout
            .strokes
            .iter()
            .map(|run| {
                let low = run
                    .strokes
                    .iter()
                    .flatten()
                    .map(|p| p[1])
                    .fold(f32::INFINITY, f32::min);
                (run.origin[1] as f32 + low) / height
            })
            .collect()
    }

    fn assert_baselines_with_style(value: &str, exact: bool, expected: &[f32]) {
        for height in [2.0, 10.0] {
            let got = baselines_in_heights(value, height, exact, 1.0);
            assert_eq!(got.len(), expected.len(), "{value} at h {height}: {got:?}");
            for (g, e) in got.iter().zip(expected) {
                assert!(
                    (g - e).abs() < 0.02,
                    "{value} at h {height}: baselines {got:?}, expected {expected:?}"
                );
            }
        }
    }

    fn assert_baselines(value: &str, expected: &[f32]) {
        assert_baselines_with_style(value, false, expected);
    }

    /// `\pxb#;` and `\pxa#;` are multiples of the text height, like the
    /// `\px` indents: two heights of space before or after a paragraph.
    #[test]
    fn paragraph_space_before_and_after_are_multiples_of_the_text_height() {
        assert_baselines(r"AAA\PBBB", &[-1.0, -2.667]);
        assert_baselines(r"AAA\P\pxb2;BBB", &[-1.0, -4.667]);
        assert_baselines(r"\pxa2;AAA\P\pxa0;BBB", &[-1.0, -4.667]);
        // The space before carries to the next paragraph.
        assert_baselines(r"AAA\P\pxb2;BBB\PCCC", &[-1.0, -4.667, -8.333]);
    }

    /// Baselines from decomposing synthetic MTEXT to single-line TEXT in ODA.
    #[test]
    fn at_least_line_spacing_follows_both_adjacent_line_heights() {
        assert_baselines(r"\H0.5x;AAA\PBBB\PCCC", &[-0.5, -1.5, -2.5]);
        assert_baselines(r"AAA\P\H0.5x;BBB\P\H2x;CCC", &[-1.0, -2.167, -3.667]);
        assert_baselines(r"AAA\P\H2x;BBB\P\H0.5x;CCC", &[-1.0, -3.667, -5.667]);
        assert_baselines(r"AAA\P\P\H0.5x;BBB", &[-1.0, -3.833]);
        for (factor, baseline) in [(0.5, -1.333), (1.5, -3.0)] {
            let got = baselines_in_heights(r"AAA\P\H0.5x;BBB", 2.0, false, factor);
            assert!((got[1] - baseline).abs() < 0.02, "factor {factor}: {got:?}");
        }
    }

    /// Lay out `value` in an object of height 4 with the given anchor.
    fn layout_anchored(value: &str, anchor: MTextVAnchor) -> MTextLayout {
        let style = ResolvedTextStyle {
            font_name: "txt".to_string(),
            width_factor: 1.0,
            oblique_angle: 0.0,
            is_backward: false,
            is_upside_down: false,
            is_vertical: false,
            files: Default::default(),
        };
        layout_mtext(&MTextRenderOpts {
            layer_color: None,
            columns: Default::default(),
            value,
            insertion: [0.0, 0.0, 0.0],
            height: 4.0,
            rect_w: 0.0,
            rotation: 0.0,
            style: &style,
            attach_h_anchor: 0.0,
            v_anchor: anchor,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: false,
            break_long_words: false,
        })
    }

    const ALL_H1: &str = r"{\H1;test}\P{\H1;123}";

    /// Every character of both lines is sized by an inline `\H1;` inside an
    /// object of height 4: with a top anchor the first line hangs one text
    /// height (1) from the insertion point, not 4. The line pitch keeps the
    /// measured rule (the line's height plus a third of its own and the
    /// object's height), which the `\H0.5x` tests above pin.
    #[test]
    fn a_top_anchored_text_sized_by_inline_height_hangs_from_the_insertion() {
        let layout = layout_anchored(ALL_H1, MTextVAnchor::Top);
        assert_eq!(layout.line_caps, vec![1.0, 1.0]);
        assert!((layout.line_baselines[0] + 1.0).abs() < 0.02, "{:?}", layout.line_baselines);
        let pitch = layout.line_baselines[0] - layout.line_baselines[1];
        assert!((pitch - (4.0 + 4.0) / 3.0).abs() < 0.02, "pitch {pitch}");
        // Text without an inline height is laid out by the object's.
        let plain = layout_anchored(r"test\P123", MTextVAnchor::Top);
        assert_eq!(plain.line_caps, vec![4.0, 4.0]);
        assert!((plain.line_baselines[0] + 4.0).abs() < 0.02, "{:?}", plain.line_baselines);
        let pitch = plain.line_baselines[0] - plain.line_baselines[1];
        assert!((pitch - 4.0 * 5.0 / 3.0).abs() < 0.02, "plain pitch {pitch}");
    }

    /// Exactly keeps the entity-height pitch even when every run is smaller,
    /// and its first line sits as low as one of the entity's height does
    /// (measured).
    #[test]
    fn exact_line_spacing_ignores_inline_height_shrinking() {
        assert_baselines_with_style(r"\H0.5x;AAA\PBBB\PCCC", true, &[-1.0, -2.667, -4.333]);
    }

    /// `\pxse#;` is a factor of the default line pitch (5/3 of the height),
    /// like `\pxsm#;`, but each of its lines also sits that many heights
    /// below the top of its slot, so its first line drops (# - 1) heights.
    #[test]
    fn exact_paragraph_line_spacing_is_a_factor_of_the_line_pitch() {
        assert_baselines(r"\pxsm2;AAA\PBBB\PCCC", &[-1.0, -4.333, -7.667]);
        assert_baselines(r"\pxse2;AAA\PBBB\PCCC", &[-2.0, -5.333, -8.667]);
        assert_baselines(r"\pxse0.5;AAA\PBBB\PCCC", &[-0.5, -1.333, -2.167]);
        assert_baselines(r"AAA\P\pxse2;BBB\PCCC", &[-1.0, -3.667, -7.0]);
        assert_baselines(r"\pxse2;AAA\P\pxb2;BBB\PCCC", &[-2.0, -7.333, -12.667]);
    }

    /// `\pxsa#;` lines take 5M/3 with M = max(# x H, line height) and sit
    /// (4M - height)/3 below their top. AutoCAD 2022, romans.shx, H 2.5,
    /// `\pxsa2;ABC\PDEF` explodes to baselines -5.8333 and -14.1667.
    #[test]
    fn at_least_paragraph_spacing_sets_the_line_slot() {
        assert_baselines(r"\pxsa2;AAA\PBBB", &[-2.333, -5.667]);
        // Below the line height the paragraph value changes nothing.
        assert_baselines(r"\pxsa0.5;AAA\PBBB", &[-1.0, -2.667]);
    }

    /// A lower line whose ink rises above its capitals (an accented capital)
    /// drops by that overshoot, as AutoCAD 2022 explodes it: romans.shx
    /// H 2.5 `ABC\PÁÉÍO` gives -7.1429 against -6.6667 for `ABC\PDEF`.
    #[test]
    fn accented_capitals_lower_their_line() {
        let plain = baselines_in_heights(r"AAA\PBBB", 2.0, false, 1.0);
        // Flat-bottomed letters only: the lowest stroke is the baseline.
        let accented = baselines_in_heights("AAA\\P\u{c1}\u{c9}\u{cd}", 2.0, false, 1.0);
        assert!((plain[0] - accented[0]).abs() < 1e-3, "{plain:?} {accented:?}");
        assert!(accented[1] < plain[1] - 0.05, "{plain:?} {accented:?}");
    }

    #[test]
    fn cjk_paragraph_wraps_between_ideographs() {
        use crate::entities::text_support::{
            layout_mtext, MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
        };
        let style = ResolvedTextStyle {
            font_name: "Standard".to_string(),
            width_factor: 1.0,
            oblique_angle: 0.0,
            is_backward: false,
            is_upside_down: false,
            is_vertical: false,
            files: Default::default(),
        };
        // 40 ideographs with no spaces in a column ~12 characters wide used
        // to stay one unbreakable word: a single line overshooting the box.
        let value = "本工程之各種平面圖均須相互配合如有不符或須更正處均按工程慣例施工至完整並請於估價前提出";
        let opts = MTextRenderOpts {
            layer_color: None,
            columns: Default::default(),
            value,
            insertion: [0.0, 0.0, 0.0],
            height: 2.5,
            rect_w: 30.0,
            rotation: 0.0,
            style: &style,
            attach_h_anchor: 0.0,
            v_anchor: MTextVAnchor::Top,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: true,
            break_long_words: false,
        };
        let layout = layout_mtext(&opts);
        assert!(
            layout.line_count >= 3,
            "a 40-ideograph paragraph in a 30-unit column must wrap (got {} line(s))",
            layout.line_count
        );
        assert!(
            layout.line_widths.iter().all(|w| *w <= 30.0 + 1e-3),
            "no wrapped line may overshoot the column: {:?}",
            layout.line_widths
        );
    }

    /// A bare `\pi…;` list measures in drawing units and its tab stop from the
    /// column edge: the text after `1.<tab>` lines up with its wrapped lines.
    #[test]
    fn bare_p_hanging_list_aligns_on_its_tab_stop() {
        use crate::entities::text_support::{
            layout_mtext, MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
        };
        let style = ResolvedTextStyle {
            font_name: "Standard".to_string(),
            width_factor: 1.0,
            oblique_angle: 0.0,
            is_backward: false,
            is_upside_down: false,
            is_vertical: false,
            files: Default::default(),
        };
        let layout = layout_mtext(&MTextRenderOpts {
            layer_color: None,
            columns: Default::default(),
            value: "\\pi-36,l36,t36;1.\tAAA BBB CCC DDD EEE FFF GGG HHH III JJJ",
            insertion: [0.0, 0.0, 0.0],
            height: 12.0,
            rect_w: 200.0,
            rotation: 0.0,
            style: &style,
            attach_h_anchor: 0.0,
            v_anchor: MTextVAnchor::Top,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: false,
            break_long_words: false,
        });
        let first = &layout.strokes[1];
        let wrapped = layout
            .strokes
            .iter()
            .find(|s| s.origin[1] < first.origin[1] - 1.0)
            .expect("the list item must wrap");
        assert!(layout.strokes[0].origin[0].abs() < 1e-3);
        assert!((first.origin[0] - 36.0).abs() < 1e-3, "{:?}", first.origin);
        assert!(
            (wrapped.origin[0] - 36.0).abs() < 1e-3,
            "{:?}",
            wrapped.origin
        );
    }

    /// Paragraph indents with bare `\p` and paragraph alignment `\pqc` must
    /// measure in drawing units without being scaled by text height. (#1918)
    #[test]
    fn bare_p_with_alignment_measures_in_drawing_units() {
        use crate::entities::text_support::adapt_mtext_paragraphs;
        // Case 1: AutoCAD standard bare \pi with drawing units (e.g. beam label SB5: height 250, indent -250, left 500)
        let doc1 = adapt_mtext_paragraphs("\\A1;\\pi-250,l500,t500,1000;{\\W1;SB5}", 250.0, 1.0);
        assert_eq!(doc1.len(), 1);
        assert!(
            (doc1[0].indent_first - 250.0).abs() < 1e-3,
            "first indent should be 250, got {}",
            doc1[0].indent_first
        );
        assert!(
            (doc1[0].indent_left - 500.0).abs() < 1e-3,
            "left margin should be 500, got {}",
            doc1[0].indent_left
        );
        assert_eq!(doc1[0].tab_stops.len(), 2);
        assert!((doc1[0].tab_stops[0].position - 500.0).abs() < 1e-3);
        assert!((doc1[0].tab_stops[1].position - 1000.0).abs() < 1e-3);

        // Case 2: an alignment written `\pxqc;` opens the text, so the bare
        // indents after it are in text heights.
        let doc2 = adapt_mtext_paragraphs("\\pxqc;\\pi-1,l2;SB5", 250.0, 1.0);
        assert_eq!(doc2.len(), 1);
        assert!(
            (doc2[0].indent_first - 250.0).abs() < 1e-3,
            "first indent should be 250, got {}",
            doc2[0].indent_first
        );
        assert!(
            (doc2[0].indent_left - 500.0).abs() < 1e-3,
            "left margin should be 500, got {}",
            doc2[0].indent_left
        );

        // Case 3: Bare \p with alignment first (\pqc,i-250,l500;)
        let doc3 = adapt_mtext_paragraphs("\\pqc,i-250,l500;SB5", 250.0, 1.0);
        assert_eq!(doc3.len(), 1);
        assert!(
            (doc3[0].indent_first - 250.0).abs() < 1e-3,
            "first indent should be 250, got {}",
            doc3[0].indent_first
        );
        assert!(
            (doc3[0].indent_left - 500.0).abs() < 1e-3,
            "left margin should be 500, got {}",
            doc3[0].indent_left
        );

        // Case 4: left alignment beside the extended form keeps text heights.
        let doc4 = adapt_mtext_paragraphs("\\pql;\\pxi-1,l2;SB5", 250.0, 1.0);
        assert!(
            (doc4[0].indent_left - 500.0).abs() < 1e-3,
            "got {}",
            doc4[0].indent_left
        );

        // Case 5: the bare codes after an extended one are in text heights.
        let doc5 = adapt_mtext_paragraphs("\\pxl2;A\\P\\pl4;B", 250.0, 1.0);
        assert!(
            (doc5[1].indent_left - 1000.0).abs() < 1e-3,
            "got {}",
            doc5[1].indent_left
        );
    }

    /// The first `\px…;` code of a text puts every paragraph code from there
    /// on in text heights, whatever that code sets: a numbered list after a
    /// line-spacing code (`\pxsm1.5;`) or an alignment code (`\pxqc;`) hangs
    /// three heights in. The MTEXT editor writes its codes this way (the first
    /// `\px…;`, the later ones bare), its list indents in text heights.
    #[test]
    fn paragraph_codes_after_any_px_code_measure_in_text_heights() {
        use crate::entities::text_support::adapt_mtext_paragraphs;
        for raw in [
            "\\pxsm1.5;\\pi-3,l3,t3;1.\tALPHA",
            "\\pxqc;\\pi-3,l3,t3;1.\tALPHA",
            "\\pxsm1.5;HEAD\\P\\pi-3,l3,s*,t3;1.\tALPHA",
        ] {
            let lines = adapt_mtext_paragraphs(raw, 2.0, 1.0);
            let item = lines.last().expect("the list item");
            assert!(
                (item.indent_left - 6.0).abs() < 1e-3,
                "{raw}: left indent {}",
                item.indent_left
            );
            assert!(
                item.indent_first.abs() < 1e-3,
                "{raw}: first line at {}",
                item.indent_first
            );
            assert!(
                (item.tab_stops[0].position - 6.0).abs() < 1e-3,
                "{raw}: tab stop at {}",
                item.tab_stops[0].position
            );
        }
    }

    /// A code before the text's first `\px…;` code stays in drawing units,
    /// and so do its values carried into the paragraphs after it.
    #[test]
    fn paragraph_codes_before_the_first_px_code_measure_in_drawing_units() {
        use crate::entities::text_support::adapt_mtext_paragraphs;
        let lines =
            adapt_mtext_paragraphs("\\pi-3,l3,t3;1.\tALPHA\\P\\pxql;2.\tBRAVO", 2.0, 1.0);
        assert_eq!(lines.len(), 2);
        for line in &lines {
            assert!(
                (line.indent_left - 3.0).abs() < 1e-3,
                "left indent {}",
                line.indent_left
            );
        }
    }

    /// The wrapped lines of a numbered list after a `\px…;` code line up
    /// with the text after `1.<tab>`, three heights in.
    #[test]
    fn a_list_after_a_line_spacing_code_hangs_in_text_heights() {
        use crate::entities::text_support::{
            layout_mtext, MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
        };
        let style = ResolvedTextStyle {
            font_name: "Standard".to_string(),
            width_factor: 1.0,
            oblique_angle: 0.0,
            is_backward: false,
            is_upside_down: false,
            is_vertical: false,
            files: Default::default(),
        };
        let layout = layout_mtext(&MTextRenderOpts {
            layer_color: None,
            columns: Default::default(),
            value: "\\pxsm1.5;\\pi-3,l3,t3;1.\tAAA BBB CCC DDD EEE FFF GGG HHH III JJJ",
            insertion: [0.0, 0.0, 0.0],
            height: 12.0,
            rect_w: 200.0,
            rotation: 0.0,
            style: &style,
            attach_h_anchor: 0.0,
            v_anchor: MTextVAnchor::Top,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: false,
            break_long_words: false,
        });
        let first = &layout.strokes[1];
        let wrapped = layout
            .strokes
            .iter()
            .find(|s| s.origin[1] < first.origin[1] - 1.0)
            .expect("the list item must wrap");
        assert!(layout.strokes[0].origin[0].abs() < 1e-3);
        assert!((first.origin[0] - 36.0).abs() < 1e-3, "{:?}", first.origin);
        assert!(
            (wrapped.origin[0] - 36.0).abs() < 1e-3,
            "{:?}",
            wrapped.origin
        );
    }

    #[test]
    fn mtext_arabic_bidi_layout() {
        use crate::entities::text_support::{
            layout_mtext, MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
        };

        let style = ResolvedTextStyle {
            font_name: "Standard".to_string(),
            width_factor: 1.0,
            oblique_angle: 0.0,
            is_backward: false,
            is_upside_down: false,
            is_vertical: false,
            files: Default::default(),
        };

        let opts = MTextRenderOpts {
            layer_color: None,
            columns: Default::default(),
            value: "بسم الله الرحمن الرحيم",
            insertion: [0.0, 0.0, 0.0],
            height: 2.5,
            rect_w: 0.0,
            rotation: 0.0,
            style: &style,
            attach_h_anchor: 0.0,
            v_anchor: MTextVAnchor::Top,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: true,
            break_long_words: false,
        };

        let layout = layout_mtext(&opts);
        // There should be 4 stroke groups (one per word)
        assert_eq!(layout.strokes.len(), 4);

        // Stroke origins should increase monotonically in X (left to right visual order)
        let origins_x: Vec<f64> = layout.strokes.iter().map(|s| s.origin[0]).collect();
        for w in origins_x.windows(2) {
            assert!(
                w[0] < w[1],
                "Each subsequent visual word must sit further to the right: {:?}",
                origins_x
            );
        }

        // For RTL text with rect_w == 0.0, the last visual word (which is "بسم", the first spoken word)
        // should end near X = 0.0 (anchored at right edge / insertion point)
        let line_w = layout.line_widths[0];
        assert!(origins_x[0] <= 0.0, "First visual word must start to the left of insertion (near -line_w): origin_x={}, line_w={}", origins_x[0], line_w);

        // Glyph boxes should have is_rtl = true for Arabic words
        let rtl_boxes: Vec<_> = layout.glyph_boxes.iter().filter(|b| b.is_rtl).collect();
        assert!(
            !rtl_boxes.is_empty(),
            "Arabic characters must produce is_rtl = true glyph boxes"
        );

        // Test mixed multilingual string in wrapped box (rect_w = 200.0)
        let opts_mixed = MTextRenderOpts {
            layer_color: None,
            columns: Default::default(),
            value: "یہ اردو ہے۔ مرحبا! שלום שנה 2026 is here!",
            insertion: [0.0, 0.0, 0.0],
            height: 2.5,
            rect_w: 200.0,
            rotation: 0.0,
            style: &style,
            attach_h_anchor: 0.0,
            v_anchor: MTextVAnchor::Top,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: true,
            break_long_words: false,
        };
        let layout_mixed = layout_mtext(&opts_mixed);
        assert!(!layout_mixed.strokes.is_empty());
        // A paragraph starting with right-to-left text still follows the
        // attachment: left-anchored in a 200-wide box, it starts at the left.
        let min_origin = layout_mixed
            .strokes
            .iter()
            .map(|s| s.origin[0])
            .fold(f64::INFINITY, f64::min);
        // (The space after the turned run leads, as the reference shows it.)
        assert!(
            min_origin < 5.0,
            "a left-anchored paragraph starts at the left margin (got min_origin={min_origin})"
        );

        // Test single Arabic word "ميل"
        let opts_mayl = MTextRenderOpts {
            layer_color: None,
            columns: Default::default(),
            value: "ميل",
            insertion: [0.0, 0.0, 0.0],
            height: 2.5,
            rect_w: 0.0,
            rotation: 0.0,
            style: &style,
            attach_h_anchor: 0.0,
            v_anchor: MTextVAnchor::Top,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: true,
            break_long_words: false,
        };
        let layout_mayl = layout_mtext(&opts_mayl);
        assert_eq!(layout_mayl.strokes.len(), 1);
        let s = &layout_mayl.strokes[0];
        assert!(
            !s.strokes.is_empty() || !s.fill_tris.is_empty(),
            "Shaped glyphs must produce vector geometry"
        );
    }
}

#[cfg(test)]
mod font_style_tests {
    use super::{resolve_font, resolve_text_style, RunState, TTF_FLAG_BOLD};
    use crate::text::sysfont;
    use crate::text::font_face::Face;

    /// The font of a style that names `family` and `file`, with these flags.
    fn font_of(family: &str, file: &str, flags: i32) -> String {
        let mut doc = document::Document::new();
        let mut style = document::tables::TextStyle::new("S");
        style.true_type_font = family.into();
        style.font_file = file.into();
        style.true_type_font_flags = flags;
        doc.text_styles.add(style).unwrap();
        resolve_text_style("S", &doc).font_name
    }

    /// How long `font` draws a text, and whether in the letters of a typeface.
    fn drawn(font: &str) -> (f32, bool) {
        let line = crate::entities::single_line::SingleLine::new("Plan of the site 1234", font, 9.0, 1.0);
        (line.advance, Face::resolve(font).is_typeface())
    }

    /// A TrueType font that is not installed draws in the strokes of `simplex`,
    /// whatever class the style states for it: serif, fixed pitch or none
    /// (measured).
    #[test]
    fn a_missing_truetype_font_draws_in_strokes() {
        let strokes = drawn(&font_of("", "simplex.shx", 0));
        assert!(!strokes.1);
        let gone = "Zz Not Installed";
        for flags in [0x22, 0x12, 0x31, 0x22 | TTF_FLAG_BOLD, 0x0202] {
            assert_eq!(drawn(&font_of(gone, "zzgone.ttf", flags)), strokes, "{flags:#x}");
        }
        assert_eq!(drawn(&font_of("", "zzgone.ttf", 0)), strokes);
    }

    /// Older drawings name the PostScript fonts of their time by file. Such a
    /// text draws as the TrueType edition of the font does: in its letters, or
    /// where that is not installed in an outline face, at its widths.
    #[test]
    fn a_postscript_font_file_draws_in_an_outline_face() {
        for (file, edition) in [
            ("ROMB____.PFB", "romab___.ttf"),
            ("sas_____.pfb", "sanss___.ttf"),
            (r"C:\fonts\sasbo___.pfb", "sanssbo_.ttf"),
        ] {
            let text = drawn(&font_of("", file, 0));
            assert_eq!(text, drawn(&font_of("", edition, 0)), "{file}");
            assert!(text.1, "{file} draws in strokes");
        }
        // Where the font is not here, the common face nearest to it, in the same cut.
        let nearest = sysfont::canonical_family_name("Times New Roman");
        for (file, bold, italic) in [
            ("rom_____.pfb", false, false),
            ("ROMB____.PFB", true, false),
            ("euro____.pfb", false, true),
        ] {
            let face = Face::resolve(&font_of("", file, 0));
            let (Face::Fitted(face), Some(nearest)) = (&face, &nearest) else {
                continue;
            };
            let family = face.drawn().ttf_family().expect("letters of a typeface");
            let nearest = sysfont::split_style(nearest).0;
            assert_eq!(sysfont::split_style(family), (nearest, bold, italic), "{file}");
        }
        // One of another name is a font that is nowhere.
        let strokes = drawn(&font_of("", "simplex.shx", 0));
        assert_eq!(drawn(&font_of("", "unknown_.pfb", 0)), strokes);
    }

    /// Bold — inline or the style's — draws the family's own bold face, a
    /// separate file, not the regular one (#1974). Skips where no family
    /// with a bold file is installed.
    #[test]
    fn bold_draws_the_bold_face() {
        let Some(family) = ["Liberation Sans", "DejaVu Sans", "Arial"]
            .into_iter()
            .find(|f| {
                sysfont::styled_family(f, true, false)
                    .is_some_and(|bold| !sysfont::simulated(&bold).any())
            })
        else {
            eprintln!("no family with a bold face installed; skipping");
            return;
        };
        let state = RunState {
            font: Some(family.to_string()),
            bold: true,
            ..Default::default()
        };
        let bold = resolve_font(&state, &Default::default());
        assert_eq!(sysfont::split_style(&bold), (family, true, false));
        let width = |f: &str| {
            crate::text::ttf_glyph::shape_run(f, "Bold text")
                .expect("shaped")
                .advance
        };
        assert!(width(&bold) > width(family), "the bold face was not used");

        let mut doc = document::Document::new();
        let mut style = document::tables::TextStyle::with_truetype("B", family);
        style.true_type_font_flags |= TTF_FLAG_BOLD;
        style.handle = doc.allocate_handle();
        doc.text_styles.add(style).unwrap();
        assert_eq!(resolve_text_style("B", &doc).font_name, bold);
    }

    #[test]
    fn chinese_shx_aliases_to_chineset_shx_when_chinese_is_not_a_bigfont() {
        let dir = std::env::temp_dir().join(format!("ocs-bigfont-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A dummy non-bigfont chinese.shx (e.g. shapes container)
        std::fs::write(dir.join("chinese.shx"), b"AutoCAD-86 shapes 1.0\r\n\x1a").unwrap();
        // A valid synthetic bigfont chineset.shx
        std::fs::write(
            dir.join("chineset.shx"),
            &crate::text::shx::tests::synthetic_bigfont(),
        )
        .unwrap();

        let mut doc = document::Document::new();
        doc.source_path = Some(dir.join("drawing.dwg").to_string_lossy().into_owned());
        let mut style = document::tables::TextStyle::new("TOMO");
        style.font_file = "txt.shx".into();
        style.big_font_file = "chinese.shx".into();
        doc.text_styles.add(style).unwrap();

        let resolved = resolve_text_style("TOMO", &doc);
        assert!(
            resolved.font_name.contains("chineset.shx"),
            "expected alias to chineset.shx, got {}",
            resolved.font_name
        );
    }

    /// A style's TrueType family draws with that face even when an .shx of
    /// the same name sits next to the drawing; a bare font *file* name still
    /// finds its .shx.
    #[test]
    fn a_truetype_family_is_not_looked_up_as_an_shx_file() {
        let dir = std::env::temp_dir().join(format!("ocs-ttf-family-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("NLCS-ISO.shx"), b"AutoCAD-86 shapes 1.0\r\n\x1a").unwrap();
        let mut doc = document::Document::new();
        doc.source_path = Some(dir.join("drawing.dwg").to_string_lossy().into_owned());
        let mut ttf = document::tables::TextStyle::new("TTF");
        ttf.true_type_font = "NLCS-ISO".into();
        doc.text_styles.add(ttf).unwrap();
        let mut shx = document::tables::TextStyle::new("SHX");
        shx.font_file = "NLCS-ISO".into();
        doc.text_styles.add(shx).unwrap();

        let ttf = resolve_text_style("TTF", &doc).font_name;
        assert!(!ttf.to_ascii_lowercase().ends_with(".shx"), "{ttf}");
        let shx = resolve_text_style("SHX", &doc).font_name;
        assert!(shx.ends_with("NLCS-ISO.shx"), "{shx}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_legacy_shx_style_carries_the_documents_code_page() {
        let dir =
            std::env::temp_dir().join(format!("ocs-cp1250-style-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("cs_ENGINEERING.shx"),
            crate::text::shx::tests::synthetic_shapes(&[0xEC, 0xF9]),
        )
        .unwrap();
        let mut doc = document::Document::new();
        doc.header.code_page = "ANSI_1250".into();
        doc.source_path = Some(dir.join("drawing.dwg").to_string_lossy().into_owned());
        let mut style = document::tables::TextStyle::new("CS");
        style.font_file = "cs_ENGINEERING.shx".into();
        doc.text_styles.add(style).unwrap();

        let resolved = resolve_text_style("CS", &doc);
        let (path, page) = resolved
            .font_name
            .split_once(crate::text::font_face::CODE_PAGE_SEP)
            .expect("the resolved SHX identity carries its code page");
        assert!(path.ends_with("cs_ENGINEERING.shx"), "{path}");
        assert_eq!(page, "ANSI_1250");
        let face = crate::text::font_face::Face::resolve(&resolved.font_name);
        assert!(face.own_glyph('ě').is_some());
        assert!(face.own_glyph('ů').is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

