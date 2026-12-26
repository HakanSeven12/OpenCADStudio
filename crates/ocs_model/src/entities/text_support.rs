use document::types::aci_table::aci_to_rgb;
use document::Document;

use crate::display::render_entity::{GlyphRun, TextStroke};
use crate::text::font_face::Face;
use crate::text::lff;

/// A font reference a drawing holds — a style's font file, or an inline `\f`
/// code — turned into an installed family.
///
/// An embedded stroke font wins over anything installed, so `romans.shx` keeps
/// rendering as it did even where a font of that name happens to be installed;
/// only a name no stroke font answers to is looked up among the system faces,
/// first by family and then by file name (see `sysfont::family_for_reference`).
fn resolve_font_reference(reference: &str) -> Option<String> {
    if lff::is_builtin(reference) {
        return None;
    }
    crate::text::sysfont::family_for_reference(reference)
}

fn resolve_font_reference_at(reference: &str, document: &Document) -> Option<String> {
    if lff::is_builtin(reference) {
        return None;
    }
    let base = crate::entities::common::drawing_dir(document);
    crate::text::sysfont::family_for_reference_at(reference, base)
}

/// `font_name` naming its own bold / italic face when it is a TrueType
/// family that has one (see `sysfont::styled_family`); `None` for a stroke
/// font, a big-font pairing, or a family without such a face — bold stroke
/// text keeps its wider pen, italic its slant.
pub fn styled_font(font_name: &str, bold: bool, italic: bool) -> Option<String> {
    if !(bold || italic) || font_name.contains(crate::text::font_face::BIG_FONT_SEP) {
        return None;
    }
    match Face::resolve(font_name) {
        Face::Ttf { family, .. } => {
            crate::text::sysfont::styled_family(&family, bold, italic)
        }
        _ => None,
    }
}

/// Italic bit of a text style's TrueType typeface flags.
pub const TTF_FLAG_ITALIC: i32 = 0x0100_0000;
/// Bold bit of a text style's TrueType typeface flags.
pub const TTF_FLAG_BOLD: i32 = 0x0200_0000;

/// The common family nearest to a style's TrueType font, for a font that is
/// not installed: an outline font must not turn into a stroke font. The style
/// states the class of its font (serif, fixed pitch, ...) next to its name.
/// `None` for a style that names no TrueType font, and for a symbol font,
/// whose signs no text face has.
fn nearest_truetype_family(style: &document::tables::TextStyle) -> Option<String> {
    let flags = if style.true_type_font.trim().is_empty() {
        let file = style.font_file.trim().to_ascii_lowercase();
        [".ttf", ".otf", ".ttc"]
            .iter()
            .any(|extension| file.ends_with(extension))
            .then_some(0)?
    } else {
        style.true_type_font_flags
    };
    const SYMBOL_CHARSET: i32 = 2;
    if (flags >> 8) & 0xFF == SYMBOL_CHARSET {
        return None;
    }
    let nearest = match flags & 0xF0 {
        0x10 => "Times New Roman",
        0x30 => "Courier New",
        _ => "Arial",
    };
    crate::text::sysfont::canonical_family_name(nearest)
}

pub struct ResolvedTextStyle {
    pub font_name: String,
    pub width_factor: f32,
    pub oblique_angle: f32,
    pub is_backward: bool,
    pub is_upside_down: bool,
    pub is_vertical: bool,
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

fn resolve_style(
    style: Option<&document::tables::TextStyle>,
    style_name: &str,
    document: &Document,
) -> ResolvedTextStyle {
    let mut font_name = if let Some(style) = style {
        // A style names a font *file* — `GOST2304_TypeA_italic.ttf`,
        // `romans.shx`, sometimes with a directory; `true_type_font` carries the
        // same thing for the styles that set it.
        let from_true_type = !style.true_type_font.trim().is_empty();
        let file = if from_true_type {
            style.true_type_font.trim()
        } else {
            style.font_file.trim()
        };
        if !file.is_empty() {
            // A .shx font that resolves on disk (as stored, or next to the
            // drawing) renders its REAL stroke glyphs — pass the absolute
            // path through so `Face::resolve` picks the SHX face. Fonts fetched
            // from the community repository live in the per-user fonts folder,
            // so that is searched last, after the drawing folder. A bare name
            // (`txt`) is looked up as its .shx file first, before any
            // installed face (measured: `Txt` draws txt.shx, `swiss` swiss.ttf).
            let explicit_shx = lff::is_shx_name(file);
            let shx_file = if explicit_shx {
                Some(file.to_string())
            } else if !from_true_type && std::path::Path::new(file).extension().is_none() {
                // Only a font *file* name: a bare TrueType family
                // (`NLCS-ISO`) is that face even when an .shx of the same
                // name sits in the support folder.
                Some(format!("{file}.shx"))
            } else {
                None
            };
            let shx_path = shx_file.and_then(|shx_file| {
                let base = document
                    .source_path
                    .as_deref()
                    .map(std::path::Path::new)
                    .and_then(|p| p.parent());
                crate::text::font_repo::font_file_path(&shx_file, base)
            });
            if let Some(p) = shx_path {
                p
            } else if explicit_shx {
                // A missing .shx file draws with the stroke substitute of its
                // name, never with an installed TrueType face (measured).
                file.rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(file)
                    .trim()
                    .to_string()
            } else if let Some(family) = resolve_font_reference_at(file, document) {
                // The file is installed, so its family is the face to draw with.
                // Substituting a stroke font instead drops every letter that
                // font does not have — for a Cyrillic drawing, all of them.
                family
            } else {
                let basename = file.rsplit(['/', '\\']).next().unwrap_or(file);
                let stem = basename.split('.').next().unwrap_or(basename).trim();
                if !stem.is_empty() {
                    stem.to_string()
                } else if !style.name.trim().is_empty() {
                    style.name.trim().to_string()
                } else {
                    "Standard".to_string()
                }
            }
        } else if !style.name.trim().is_empty() {
            style.name.trim().to_string()
        } else {
            "Standard".to_string()
        }
    } else if style_name.trim().is_empty() {
        "Standard".to_string()
    } else {
        style_name.trim().to_string()
    };

    if !lff::is_builtin(&font_name) && !lff::is_shx_name(&font_name) {
        if let Some(canonical) = crate::text::sysfont::canonical_family_name(&font_name) {
            font_name = canonical;
        } else if let Some(family) = style.and_then(nearest_truetype_family) {
            font_name = family;
        }
    }

    // A TrueType style's font style (Bold / Italic) rides in its typeface
    // flags.
    if let Some(style) = style.filter(|s| !s.true_type_font.trim().is_empty()) {
        let flags = style.true_type_font_flags;
        if let Some(styled) = styled_font(
            &font_name,
            flags & TTF_FLAG_BOLD != 0,
            flags & TTF_FLAG_ITALIC != 0,
        ) {
            font_name = styled;
        }
    }

    // Legacy SHX glyphs are keyed in the drawing's code page, not necessarily
    // by Unicode. Carry that page in the resolved font identity so every text
    // renderer and the SDF cache uses the right shape; Unicode unifonts ignore
    // it. Apply this before pairing a big font so its primary face keeps it.
    if font_name.to_ascii_lowercase().ends_with(".shx")
        && crate::text::shx::file_on_disk(&font_name)
        && crate::text::shx::font_metrics(&font_name).is_some()
    {
        font_name = Face::with_code_page(&font_name, &document.header.code_page);
    }

    // A style's "Big Font" (`chineset.shx`, `hztxt.shx`, …) supplies the
    // double-byte characters. Resolve it like the primary font (next to the
    // drawing, then the per-user fonts folder) and pair it with the face; an
    // unresolvable big font just leaves those characters to the fallback.
    if let Some(big) =
        style.and_then(|s| crate::text::font_repo::style_shx_file(&s.big_font_file))
    {
        let big = big.as_str();
        let base = document
            .source_path
            .as_deref()
            .map(std::path::Path::new)
            .and_then(|p| p.parent());
        let resolve_big = |name: &str| crate::text::font_repo::font_file_path(name, base);
        let mut big_path = resolve_big(big);
        // If the referenced big font is not a valid big font (e.g. legacy Chinese
        // shape-only container `chinese.shx`), try the standard Big5 big font
        // `chineset.shx`.
        if big_path
            .as_deref()
            .map_or(true, |p| !crate::text::shx::is_bigfont(p))
        {
            let stem = big.rsplit(['/', '\\']).next().unwrap_or(big);
            if stem.eq_ignore_ascii_case("chinese.shx") {
                if let Some(alt) = resolve_big("chineset.shx") {
                    if crate::text::shx::is_bigfont(&alt) {
                        big_path = Some(alt);
                    }
                }
            }
        }
        if let Some(big_path) = big_path {
            font_name = Face::with_big_font(&font_name, &big_path);
        }
    }

    ResolvedTextStyle {
        font_name,
        width_factor: style.map(|s| s.width_factor as f32).unwrap_or(1.0),
        oblique_angle: style.map(|s| s.oblique_angle as f32).unwrap_or(0.0),
        is_backward: style.map(|s| s.is_backward()).unwrap_or(false),
        is_upside_down: style.map(|s| s.is_upside_down()).unwrap_or(false),
        is_vertical: style.map(|s| s.is_vertical).unwrap_or(false),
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

/// The descender depth of `font_name` as a fraction of the text height.
pub fn descent_ratio(font_name: &str) -> f32 {
    Face::resolve(font_name).descent_ratio()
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

    let shaping_family = face.shaping_family(text);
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
    let shaping_family = face.shaping_family(text);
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

/// Expand DXF `%%x` special-character sequences that appear in both TEXT and MTEXT values:
/// - `%%d` / `%%D` → `°`
/// - `%%p` / `%%P` → `±`
/// - `%%c` / `%%C` → `∅` (U+2205, the native diameter sign)
/// - `%%u` / `%%U` → underline toggle (stripped — not renderable with stroke fonts)
/// - `%%o` / `%%O` → overline toggle (stripped)
/// - `%%k` / `%%K` → strikethrough toggle (stripped)
/// - `%%%%` → `%`
/// - `%%nnn` (3 decimal digits) → Unicode scalar `nnn`
/// Any unrecognised `%%x` is passed through unchanged.
pub fn resolve_dxf_special_chars(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();

    while let Some(c) = chars.next() {
        if c != '%' || chars.peek() != Some(&'%') {
            out.push(c);
            continue;
        }
        chars.next(); // consume second '%'
        match chars.peek().map(|c| c.to_ascii_lowercase()) {
            Some('d') => {
                chars.next();
                out.push('°');
            }
            Some('p') => {
                chars.next();
                out.push('±');
            }
            Some('c') => {
                chars.next();
                out.push('∅');
            }
            Some('u') | Some('o') | Some('k') => {
                chars.next();
            } // toggle codes — strip silently
            Some('%') => {
                chars.next();
                out.push('%');
            }
            Some(d) if d.is_ascii_digit() => {
                let mut digits = String::with_capacity(3);
                for _ in 0..3 {
                    match chars.peek() {
                        Some(&ch) if ch.is_ascii_digit() => {
                            digits.push(chars.next().unwrap());
                        }
                        _ => break,
                    }
                }
                if digits.len() == 3 {
                    if let Ok(n) = digits.parse::<u32>() {
                        if let Some(ch) = char::from_u32(n) {
                            out.push(ch);
                            continue;
                        }
                    }
                }
                out.push('%');
                out.push('%');
                out.push_str(&digits);
            }
            _ => {
                out.push('%');
                out.push('%');
            }
        }
    }

    out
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
/// `Justify` / `Distribute` render as `Left` (full inter-word redistribution
/// is not implemented in the stroke renderer).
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

/// Tab-stop alignment kind (from `\pt<L|C|R><pos>` entries). `Center` / `Right`
/// are DXF-spec kinds the parser does not emit yet (only `Left` is produced).
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabKind {
    Left,
    Center,
    Right,
    /// Dot-aligned: the text after the tab places its decimal point on the stop.
    Decimal,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabStop {
    pub position: f32,
    pub kind: TabKind,
}

/// Per-run formatting state. All fields are multipliers / overrides relative
/// to the entity-level defaults; the renderer composes them with the resolved
/// text style at draw time.
#[derive(Clone, Debug, PartialEq)]
pub struct RunState {
    /// Multiplier on entity text height (`\H<v>x;` → ×v; `\H<v>;` → v / entity_h)
    pub height_mul: f32,
    /// Multiplier on the (signed) style width factor. [`mtext_paragraphs_in_style`]
    /// divides the style's own out of a `\W<v>;`, which replaces it.
    pub width_mul: f32,
    /// Absolute oblique angle override in radians (`\Q<deg>;`)
    pub oblique_rad: f32,
    /// Tracking multiplier on `font.letter_spacing` (`\T<v>;`)
    pub tracking: f32,
    /// Vertical alignment of the run within its line box (0=baseline / 1=center
    /// / 2=top). Mainly used for fractions and superscript-like layout (`\A`).
    pub valign: u8,
    /// Font-name override, `None` ⇒ inherit the resolved style font.
    pub font: Option<String>,
    /// Colour override, `None` ⇒ inherit entity colour.
    pub color: Option<InlineColor>,
    pub underline: bool,
    pub overline: bool,
    pub strike: bool,
    /// Bold run — the family's bold face, or a wider SDF pen (thicker
    /// strokes) for a stroke font.
    pub bold: bool,
    /// Italic run drawn with the family's own italic face (otherwise italic
    /// is the `oblique_rad` slant).
    pub italic: bool,
}

impl Default for RunState {
    fn default() -> Self {
        Self {
            height_mul: 1.0,
            width_mul: 1.0,
            oblique_rad: 0.0,
            tracking: 1.0,
            valign: 0,
            font: None,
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
    /// slot. `bar` draws the fraction rule between them (`\S1/2;`); without it
    /// the two just sit one above the other (`\S1^2;`, a limit).
    Stack {
        numerator: String,
        denominator: String,
        bar: bool,
        /// A decimal stack (`\S1.5~.2.25;`): the halves line up on their
        /// decimal points.
        decimal: bool,
        /// A diagonal stack (`\S1#2;`): the numerator raised one height,
        /// the denominator after it on the baseline, a slanted rule between.
        diagonal: bool,
    },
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
    /// Blank space above the paragraph, in drawing units: `\p…b#;` times the
    /// entity height. Widens the gap before the paragraph's first line so
    /// stacked paragraphs read apart.
    pub space_before: f32,
    /// Blank space below the paragraph, in drawing units: `\p…a#;` times the
    /// entity height.
    pub space_after: f32,
    /// Per-paragraph line spacing (`\psm#` multiple / `\pse#` exact), overriding
    /// the entity-level factor for this paragraph's own lines.
    pub line_spacing: Option<ParaLineSpacing>,
}

/// A paragraph's own line-spacing rule from `\psm#` / `\pse#`, overriding the
/// entity's DXF-44 factor for that paragraph.
#[derive(Clone, Copy, Debug)]
pub enum ParaLineSpacing {
    /// Multiple of the default baseline gap (`sm#`).
    Multiple(f32),
    /// `se#`: a factor of the default line pitch, as for `Multiple`, but
    /// each line's baseline sits `#` entity heights below the top of its
    /// slot instead of one, so the first line drops `# - 1` heights.
    Exact(f32),
    /// `sa#`: at least `#` entity heights' default pitch; a line holding
    /// taller text takes its own.
    AtLeast(f32),
}

impl MTextLine {
    /// Whether the line holds no character at all, not even a space.
    fn is_empty(&self) -> bool {
        self.runs
            .iter()
            .all(|run| matches!(&run.kind, MTextRunKind::Glyphs(text) if text.is_empty()))
    }

    /// The height factor of a line of spaces: its tallest space, `None` for a
    /// line that shows something or holds nothing.
    fn blank_height_mul(&self) -> Option<f32> {
        let mut tallest = None;
        for run in &self.runs {
            match &run.kind {
                MTextRunKind::Glyphs(text) if text.is_empty() => {}
                MTextRunKind::Glyphs(text) if text.trim().is_empty() => {
                    tallest = Some(run.state.height_mul.max(tallest.unwrap_or(0.0)));
                }
                _ => return None,
            }
        }
        tallest
    }
}

/// Font-name stem: drop any path and extension, so a `\F` font path like
/// `C:\\fonts\\arial.ttf` and a plain `\f` name `arial` resolve to the same font.
fn font_stem(name: &str) -> String {
    name.rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .split('.')
        .next()
        .unwrap_or(name)
        .to_string()
}

/// The visible-character offset that follows the MTEXT string `s` — the
/// `vis` index [`layout_mtext`]'s glyph boxes give the first character of
/// whatever comes after `s` in a longer string: every laid-out character,
/// a tab or stack slot, and one per paragraph break.
pub fn mtext_visible_count(s: &str) -> usize {
    adapt_mtext_paragraphs(s, 1.0, false)
        .iter()
        .enumerate()
        .map(|(i, para)| {
            usize::from(i > 0)
                + para
                    .runs
                    .iter()
                    .map(|run| match &run.kind {
                        MTextRunKind::Glyphs(text) => text.chars().count(),
                        MTextRunKind::Tab => 1,
                        MTextRunKind::Stack {
                            numerator,
                            denominator,
                            ..
                        } => {
                            numerator.chars().count()
                                + denominator.chars().count()
                                + usize::from(!denominator.is_empty())
                        }
                    })
                    .sum::<usize>()
        })
        .sum()
}

/// [`adapt_mtext_paragraphs`] for a text in a style of width factor `style_width`:
/// `\W<v>;` replaces the style's width factor, and only `\W<v>x;` multiplies the
/// one in force (#5846). The text is read with the style's width set at its
/// start, so each run knows its own; the runs keep it relative to the style's.
fn mtext_paragraphs_in_style(
    s: &str,
    entity_height: f32,
    drop_empty_end: bool,
    style_width: f32,
) -> Vec<MTextLine> {
    if style_width == 1.0 || !(s.contains("\\W") || s.contains("\\w")) {
        return adapt_mtext_paragraphs(s, entity_height, drop_empty_end);
    }
    let in_style = format!("\\W{style_width};{s}");
    let mut lines = adapt_mtext_paragraphs(&in_style, entity_height, drop_empty_end);
    for run in lines.iter_mut().flat_map(|line| &mut line.runs) {
        run.state.width_mul /= style_width;
    }
    lines
}

/// Parse an MTEXT string into the layout's `Vec<MTextLine>`, using document's
/// structured `mtext_format::parse_mtext` — OCS keeps only the layout engine
/// (`layout_mtext` and callers read `MTextLine`/`RunState`), not a second MTEXT
/// inline parser.
///
/// Representation notes:
///  - DXF `%%d`/`%%p`/`%%c` arrive already resolved to Unicode from document;
///    the stroke tokenizer treats those as ordinary glyphs.
///  - Stacking (`\S`) is flattened inline to `num<sep>den` (`^` for limit, else
///    `/`) since the stroke path has no fraction layout.
///  - `\H`: a relative factor (`\Hx`) applies directly; an absolute height is
///    divided by the entity height. See `document::…::MTextScalar`.
pub fn adapt_mtext_paragraphs(
    s: &str,
    entity_height: f32,
    drop_empty_end: bool,
) -> Vec<MTextLine> {
    use document::entities::mtext_format::{
        parse_mtext, MTextColor, MTextLineAlignment, MTextLineSpacing, MTextParagraphAlignment,
        MTextScalar, SpanProperties, StackingType,
    };

    let entity_height = entity_height.max(1e-6);
    let doc = parse_mtext(s, true);
    // Paragraph indents and tab stops: from a text's first `\px…;` code on,
    // every paragraph code measures them in text heights, the bare `\p…;`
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
        // `b#` and `a#` are multiples of the text height, like the `\px`
        // indents: `\pxb2;` leaves two heights of space before the paragraph.
        if let Some(v) = props.spacing_before {
            carried_sb = v as f32 * entity_height;
        }
        if let Some(v) = props.spacing_after {
            carried_sa = v as f32 * entity_height;
        }
        match props.line_spacing {
            Some(MTextLineSpacing::Multiple(m)) => {
                carried_ls = Some(ParaLineSpacing::Multiple(m as f32))
            }
            Some(MTextLineSpacing::Exact(e)) => carried_ls = Some(ParaLineSpacing::Exact(e as f32)),
            Some(MTextLineSpacing::AtLeast(a)) => {
                carried_ls = Some(ParaLineSpacing::AtLeast(a as f32))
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
                        ATab::Decimal(..) | ATab::DecimalWithCharacter { .. } => {
                            TabKind::Decimal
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
            // No further out than the edge of the text's box (#5812).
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
        };
        for span in &para.spans {
            let p = &span.properties;
            let font = p.font.as_ref().map(|f| font_stem(&f.name));
            // A family with its own italic face draws it; the slant stands in
            // for the rest.
            let italic_face = p.font.as_ref().is_some_and(|f| f.italic)
                && font
                    .as_deref()
                    .and_then(resolve_font_reference)
                    .and_then(|family| styled_font(&family, false, true))
                    .is_some();
            let state = RunState {
                // Relative `\H…x;` is a factor applied directly; absolute `\H…;`
                // is a drawing-unit height resolved against the entity height.
                height_mul: match p.height {
                    Some(MTextScalar::Factor(f)) => f as f32,
                    Some(MTextScalar::Absolute(a)) => a as f32 / entity_height,
                    None => 1.0,
                },
                width_mul: p.width_factor.map(|w| w as f32).unwrap_or(1.0),
                // Explicit `\Q` oblique wins; otherwise the font italic flag
                // (`\f…|i1;`) renders as the same ~15° slant the editor's Italic
                // button applies, so imported italic text isn't shown upright.
                oblique_rad: match p.oblique_angle {
                    Some(q) => (q as f32).to_radians(),
                    None if p.font.as_ref().is_some_and(|f| f.italic) && !italic_face => {
                        15.0_f32.to_radians()
                    }
                    None => 0.0,
                },
                tracking: p.tracking.map(|t| t as f32).unwrap_or(1.0),
                valign: match p.line_align {
                    Some(MTextLineAlignment::Middle) => 1,
                    Some(MTextLineAlignment::Top) => 2,
                    _ => 0,
                },
                font,
                bold: p.font.as_ref().map(|f| f.bold).unwrap_or(false),
                italic: italic_face,
                color: color_of(p),
                underline: p.stroke.underline(),
                overline: p.stroke.overline(),
                strike: p.stroke.strikethrough(),
            };
            if let Some(st) = &span.stacking {
                // `\S` stacks the two halves in one slot.
                if !st.numerator.is_empty() || !st.denominator.is_empty() {
                    line.runs.push(MTextRun {
                        kind: MTextRunKind::Stack {
                            numerator: st.numerator.clone(),
                            denominator: st.denominator.clone(),
                            bar: matches!(st.stacking_type, StackingType::Horizontal),
                            decimal: matches!(st.stacking_type, StackingType::Decimal),
                            diagonal: matches!(st.stacking_type, StackingType::Diagonal),
                        },
                        state,
                    });
                }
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

    // A break at the very end opens a paragraph without a character: it takes
    // no line. One that holds a space does, and so does every paragraph above
    // the text, which stands lower for it.
    if drop_empty_end {
        let end = lines
            .iter()
            .rposition(|line| !line.is_empty())
            .map_or(0, |last| last + 1);
        lines.truncate(end);
    }
    lines
}

// Legacy MText helpers (`strip_mtext_codes`, `split_mtext_lines`,
// `measure_mtext_chars`, `word_wrap`) were removed when every text-bearing
// entity switched to the run-aware pipeline below. The pipeline now owns
// per-run width measurement and word-wrap; MTEXT inline parsing now comes from
// document via `adapt_mtext_paragraphs`. The supported surface for callers is
// `adapt_mtext_paragraphs`, `layout_mtext`, `mtext_line_count`,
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
//      tab stops; each Tab jumps the cursor to the next user-defined stop
//      (or a 4-em default grid).
//   4. Render — for each sub-line: pick paragraph alignment + indent, walk
//      atoms left → right, emit one TextStroke per Word using the atom's
//      RunState (height / width / oblique / tracking / font / colour /
//      decorations / valign).
//
// In addition to the strokes, the helper returns enough geometry (line
// widths, line height, v_offset, h_anchor) for the caller to draw a frame /
// background rectangle, run a low-detail LOD path, or compute snap bounds.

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
        bar: bool,
        /// A decimal stack (`\S1.5~.2.25;`): the halves line up on their
        /// decimal points.
        decimal: bool,
        /// A diagonal stack (`\S1#2;`): the numerator raised one height,
        /// the denominator after it on the baseline, a slanted rule between.
        diagonal: bool,
    },
}

// A `\S` stack is measured against the height of the run it sits in, and that
// run has usually already been dropped for the purpose — `\H0.7x;\S1/2;\H1.429x;`
// is how a 70 %-scaled fraction is spelled, so the 0.7 *is* the fraction's size.
// Shrinking again on top of it is what buries the halves.
//
// So a half is the full run height (measured) and the stack ends up over twice that:
// it is meant to grow past the line, numerator above the cap and denominator on
// the baseline — not to be squeezed into one line's worth of height.
//
// The three must stay ordered — denominator cap, then rule, then numerator
// baseline — or the rule cuts through a half.
/// Each half of a `\S` stack, as a fraction of the run's own height.
pub const STACK_HALF_SCALE: f32 = 1.0;
/// Height of the fraction rule above the denominator's baseline, as a fraction
/// of the run's height (measured: 7/6, a sixth under the numerator's baseline).
pub const STACK_BAR_Y: f32 = 7.0 / 6.0;
/// Baseline of the numerator above the denominator's, as a fraction of the run's
/// height (measured: 4/3; a diagonal stack raises it one height).
pub const STACK_RAISE: f32 = 4.0 / 3.0;

/// Where a stack's parts sit above its baseline, from the halves' ink in
/// their own font (measured in stroke and TrueType fonts alike): the
/// numerator's ink starts a third of a height above the denominator's ink top
/// (right on it for a diagonal stack), the rule a sixth of a height above that
/// top. A stroke font's digits reach the cap, which gives the 4/3 and 7/6 of
/// `STACK_RAISE` and `STACK_BAR_Y`; a TrueType digit or an old-style figure
/// moves them with its own height. Returns (numerator baseline, rule, top).
fn stack_layout(
    atom: &LayoutAtom,
    entity_h: f32,
    base_wf: f32,
    base_font: &str,
) -> Option<(f32, f32, f32)> {
    let AtomKind::Stack {
        numerator,
        denominator,
        diagonal,
        ..
    } = &atom.kind
    else {
        return None;
    };
    if numerator.is_empty() {
        return None;
    }
    let h = atom.state.height_mul * entity_h * STACK_HALF_SCALE;
    let font = resolve_font(&atom.state, base_font);
    let wf = atom.state.width_mul * base_wf.abs();
    let ink = |t: &str| text_local_bounds(&font, t, h, wf, 0.0);
    let den_top = ink(denominator).map_or(h, |b| b.ink_max[1]);
    let (num_bottom, num_top) = ink(numerator).map_or((0.0, h), |b| (b.ink_min[1], b.ink_max[1]));
    let gap = if *diagonal { 0.0 } else { h / 3.0 };
    let raise = den_top + gap - num_bottom;
    Some((raise, den_top + h / 6.0, raise + num_top))
}

/// How far an atom reaches above its baseline: a stack to its numerator's top.
fn stack_top(atom: &LayoutAtom, entity_h: f32, base_wf: f32, base_font: &str) -> f32 {
    stack_layout(atom, entity_h, base_wf, base_font)
        .map_or(atom.state.height_mul * entity_h, |(_, _, top)| top)
}

#[derive(Clone)]
pub struct LayoutAtom {
    pub kind: AtomKind,
    pub state: RunState,
    pub char_offset: usize,
}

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
pub fn reorder_rtl_runs(atoms: Vec<LayoutAtom>, base_font: &str) -> Vec<LayoutAtom> {
    let class = |a: &LayoutAtom| match &a.kind {
        AtomKind::Word(w) => match rtl_run_class(w) {
            RtlRunClass::Rtl
                if Face::resolve(&resolve_font(&a.state, base_font)).draws_unshaped(w) =>
            {
                RtlRunClass::Other
            }
            class => class,
        },
        _ => RtlRunClass::Other,
    };
    let space = |a: &LayoutAtom| matches!(a.kind, AtomKind::Space);
    if !atoms.iter().any(|a| class(a) == RtlRunClass::Rtl) {
        return atoms;
    }
    let mut atoms = atoms;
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
        // from there they belong to what follows.
        while end < atoms.len()
            && space(&atoms[end])
            && atoms[end].state == atoms[end - 1].state
        {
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

pub fn run_scale(state: &RunState, entity_h: f32, base_wf: f32) -> f32 {
    (state.height_mul * entity_h / 9.0) * (state.width_mul * base_wf.abs())
}

/// The font a run draws with: its `\f` override (else `base`), in the bold
/// / italic face the run asks for when the family has one.
/// A font that takes no letter tracking: no letter spacing (TrueType).
fn tracking_free(font_name: &str) -> bool {
    Face::resolve(font_name).letter_spacing().abs() <= 1e-6
}

pub fn resolve_font<'a>(state: &'a RunState, base: &'a str) -> std::borrow::Cow<'a, str> {
    let font = run_font(state, base);
    match styled_font(&font, state.bold, state.italic) {
        Some(styled) => std::borrow::Cow::Owned(styled),
        None => font,
    }
}

fn run_font<'a>(state: &'a RunState, base: &'a str) -> std::borrow::Cow<'a, str> {
    let Some(font) = state
        .font
        .as_deref()
        .map(str::trim)
        .filter(|f| !f.is_empty())
    else {
        return std::borrow::Cow::Borrowed(base);
    };
    if lff::is_builtin(font) {
        return std::borrow::Cow::Borrowed(font);
    }
    match resolve_font_reference(font) {
        Some(canonical) => std::borrow::Cow::Owned(canonical),
        None => std::borrow::Cow::Borrowed(base),
    }
}

/// Whether a line may break between `prev` and `next`. Ideographic text has
/// no spaces, so a break is allowed on either side of a full-width character,
/// except before a closing mark (`，。、）」…`) or after an opening one
/// (`（「《…`) — the basic kinsoku rule.
pub fn cjk_break_between(prev: char, next: char) -> bool {
    use crate::text::ttf_glyph::is_full_width;
    const CLOSING: &str = "，。、；：？！）」』】〕》〉』﹚﹞．～…‥、〞”’,.;:!?)]}%";
    const OPENING: &str = "（「『【〔《〈﹙﹝“‘([{";
    if !(is_full_width(prev) || is_full_width(next)) {
        return false;
    }
    !CLOSING.contains(next) && !OPENING.contains(prev)
}

/// A word's font runs, in logical order: `true` for a stretch the shaper
/// draws, `false` for one the stroke font draws. With a stroke font the
/// reference draws a mixed word run by run — Latin, digits and punctuation
/// in the style's font, the letters of a script that needs shaping (with the
/// marks that close them) in a TrueType face — so `שלום|12` keeps a thin
/// bar and digits. A TrueType style shapes the whole word.
pub fn word_runs<'t>(text: &'t str, face: &Face) -> Vec<(&'t str, bool)> {
    use crate::text::web_font::requires_shaping;
    if face.ttf_family().is_some() {
        return vec![(text, true)];
    }
    if !requires_shaping(text) || face.draws_unshaped(text) {
        return vec![(text, false)];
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

/// The shaper's face for a word run.
fn run_family(face: &Face) -> &str {
    face.ttf_family()
        .unwrap_or_else(|| crate::text::web_font::primary_script().family())
}

/// Advance of a stroke-font run (glyph units × `scale`).
fn stroke_run_width(face: &Face, text: &str, tracking: f32, scale: f32) -> f32 {
    // The direction mark takes no room.
    text.chars()
        .filter(|ch| *ch != LRM)
        .map(|ch| match face.glyph(ch) {
            Some(g) => (g.advance + face.spacing_after(ch) * tracking) * scale,
            None => (6.0 + face.letter_spacing() * tracking) * scale,
        })
        .sum()
}

/// Width of one word run, as it is drawn.
pub fn run_width(face: &Face, text: &str, shaped: bool, tracking: f32, scale: f32) -> f32 {
    if shaped {
        if let Some(run) = crate::text::ttf_glyph::shape_run(run_family(face), text) {
            return run.advance * scale;
        }
    }
    stroke_run_width(face, text, tracking, scale)
}

pub fn measure_word(
    text: &str,
    state: &RunState,
    entity_h: f32,
    base_wf: f32,
    base_font: &str,
) -> f32 {
    let scale = run_scale(state, entity_h, base_wf);
    let font_name = resolve_font(state, base_font);
    let face = Face::resolve(&font_name);
    word_runs(text, &face)
        .into_iter()
        .map(|(run, shaped)| run_width(&face, run, shaped, state.tracking, scale))
        .sum()
}

/// Per-character cells of a word laid out by the shaper — the visual
/// [left, right] of each character in logical order, from the word start,
/// in drawing units — when the word is shaped (a TrueType font or a script
/// that needs shaping), as [`measure_word`] measures it. A glyph that
/// covers several characters (a ligature) shares its cell among them.
pub fn word_cells(
    text: &str,
    state: &RunState,
    entity_h: f32,
    base_wf: f32,
    base_font: &str,
) -> Option<Vec<(f32, f32)>> {
    let scale = run_scale(state, entity_h, base_wf);
    let font_name = resolve_font(state, base_font);
    let face = Face::resolve(&font_name);
    let runs = word_runs(text, &face);
    if !runs.iter().any(|(_, shaped)| *shaped) {
        return None;
    }
    let mut cells = Vec::new();
    let mut x = 0.0_f32;
    for (run, shaped) in runs {
        let shaped_run = shaped
            .then(|| crate::text::ttf_glyph::shape_run(run_family(&face), run))
            .flatten();
        match shaped_run {
            Some(shaped_run) => {
                cells.extend(
                    crate::text::ttf_glyph::char_cells(&shaped_run, run)
                        .into_iter()
                        .zip(run.chars())
                        .filter(|(_, c)| *c != LRM)
                        .map(|((x0, x1), _)| (x + x0 * scale, x + x1 * scale)),
                );
                x += shaped_run.advance * scale;
            }
            None => {
                for ch in run.chars().filter(|c| *c != LRM) {
                    let w = stroke_run_width(
                        &face,
                        ch.encode_utf8(&mut [0u8; 4]),
                        state.tracking,
                        scale,
                    );
                    cells.push((x, x + w));
                    x += w;
                }
            }
        }
    }
    Some(cells)
}

/// The letter spacing a stroke-font word leaves after its last glyph (0 for
/// shaped words, whose advance carries no extra spacing).
fn trailing_letter_gap(atom: &LayoutAtom, entity_h: f32, base_wf: f32, base_font: &str) -> f32 {
    let AtomKind::Word(text) = &atom.kind else {
        return 0.0;
    };
    let font_name = resolve_font(&atom.state, base_font);
    let face = Face::resolve(&font_name);
    let Some((text, false)) = word_runs(text, &face).last().copied() else {
        return 0.0;
    };
    text.chars().rev().find(|c| *c != LRM).map_or(0.0, |c| {
        face.spacing_after(c) * atom.state.tracking * run_scale(&atom.state, entity_h, base_wf)
    })
}

/// Whether `atom` draws with an SHX stroke font file.
fn draws_with_shx(atom: &LayoutAtom, base_font: &str) -> bool {
    match Face::resolve(&resolve_font(&atom.state, base_font)) {
        Face::Shx { .. } => true,
        Face::WithBig { primary, .. } => matches!(*primary, Face::Shx { .. }),
        _ => false,
    }
}

/// The side bearings a TrueType line drops at its ends: the first glyph's
/// left bearing and the last glyph's right bearing. An MTEXT line spans its
/// ink (measured: the box of an `o` runs from bowl to bowl, and a centred or
/// right-aligned line puts that ink on the anchor), so positive bearings are
/// dropped; negative ones and stroke fonts keep their pen extent.
///
/// `shx_too` drops an SHX font's bearings as well, for the test of whether a
/// word fits its line (see `wrap_paragraph`).
fn side_bearing(
    atom: &LayoutAtom,
    entity_h: f32,
    base_wf: f32,
    base_font: &str,
    trailing: bool,
    shx_too: bool,
) -> f32 {
    let AtomKind::Word(text) = &atom.kind else {
        return 0.0;
    };
    let font_name = resolve_font(&atom.state, base_font);
    let face = Face::resolve(&font_name);
    let shx = match &face {
        Face::Shx { .. } => true,
        Face::WithBig { primary, .. } => matches!(**primary, Face::Shx { .. }),
        _ => false,
    };
    if face.ttf_family().is_none() && !(shx_too && shx) {
        return 0.0;
    }
    let mut chars = text.chars().filter(|c| *c != LRM);
    let ch = if trailing {
        chars.next_back()
    } else {
        chars.next()
    };
    let Some(glyph) = ch.and_then(|c| face.glyph(c)) else {
        return 0.0;
    };
    let xs = || {
        glyph
            .strokes
            .iter()
            .flatten()
            .chain(glyph.fill_tris.iter())
            .map(|point| point[0])
    };
    let bearing = if trailing {
        glyph.advance - xs().fold(f32::NEG_INFINITY, f32::max)
    } else {
        xs().fold(f32::INFINITY, f32::min)
    };
    if bearing.is_finite() && bearing > 0.0 {
        bearing * run_scale(&atom.state, entity_h, base_wf)
    } else {
        0.0
    }
}

pub fn measure_space(state: &RunState, entity_h: f32, base_wf: f32, base_font: &str) -> f32 {
    let scale = run_scale(state, entity_h, base_wf);
    let font_name = resolve_font(state, base_font);
    Face::resolve(&font_name).word_spacing() * scale
}

pub fn atom_width(atom: &LayoutAtom, entity_h: f32, base_wf: f32, base_font: &str) -> f32 {
    match &atom.kind {
        AtomKind::Word(t) => measure_word(t, &atom.state, entity_h, base_wf, base_font),
        AtomKind::Space => measure_space(&atom.state, entity_h, base_wf, base_font),
        AtomKind::Tab => 0.0,
        AtomKind::Stack {
            numerator,
            denominator,
            bar,
            decimal,
            diagonal,
        } => {
            // Measured at the height the halves draw at.
            let mut half = atom.state.clone();
            half.height_mul *= STACK_HALF_SCALE;
            let w = |t: &str| measure_word(t, &half, entity_h, base_wf, base_font);
            stack_slot(numerator, denominator, *bar, *decimal, *diagonal, w).0
        }
    }
}

/// A stack's slot width and each half's offset into it. Halves start at the
/// slot's left edge; a fraction (`/`) centres them; a decimal stack lines
/// their decimal points up when both have one; a diagonal stack puts the
/// denominator after the numerator.
pub fn stack_slot(
    numerator: &str,
    denominator: &str,
    bar: bool,
    decimal: bool,
    diagonal: bool,
    w: impl Fn(&str) -> f32,
) -> (f32, f32, f32) {
    let (n, d) = (w(numerator), w(denominator));
    if diagonal {
        return (n + d, 0.0, n);
    }
    if decimal {
        if let (Some(np), Some(dp)) = (numerator.find('.'), denominator.find('.')) {
            let (np, dp) = (w(&numerator[..np]), w(&denominator[..dp]));
            let pre = np.max(dp);
            return ((n - np).max(d - dp) + pre, pre - np, pre - dp);
        }
    }
    let slot = n.max(d);
    if bar {
        (slot, (slot - n) * 0.5, (slot - d) * 0.5)
    } else {
        (slot, 0.0, 0.0)
    }
}

/// Cursor position after a `\t` atom: advance to the next user-defined tab
/// stop that lies past `cur_x`, falling back to a 4-em default grid when no
/// stop is reached. `cur_x` and the stops are measured from the column's left
/// edge, not from the paragraph indent: a hanging list `i-3,l3,t3` puts the
/// text after `1.<tab>` at 3, in line with its wrapped lines. (#1918)
pub fn next_tab_position(
    cur_x: f32,
    tab_stops: &[TabStop],
    indent_left: f32,
    entity_h: f32,
) -> f32 {
    if let Some(ts) = tab_stops.iter().find(|ts| ts.position > cur_x + 1e-4) {
        return ts.position;
    }
    let local = cur_x - indent_left;
    let default_interval = entity_h * 4.0;
    let n = (local / default_interval).floor() + 1.0;
    indent_left + n * default_interval
}

/// Where the word that `next` continues begins in `line`: the trailing words
/// of `line` that meet `next` with no space and no break between them, as
/// when a format change splits one word into runs. `line.len()` when `next`
/// starts a word of its own.
fn joined_word_start(line: &[LayoutAtom], next: &LayoutAtom) -> usize {
    let joins = |left: &LayoutAtom, right: &LayoutAtom| match (&left.kind, &right.kind) {
        (AtomKind::Word(a), AtomKind::Word(b)) => match (a.chars().last(), b.chars().next()) {
            (Some(prev), Some(first)) => !cjk_break_between(prev, first),
            _ => false,
        },
        // A stack set against a word ("55" then `\S5^;`) is part of it. (#4889)
        (AtomKind::Word(_) | AtomKind::Stack { .. }, AtomKind::Word(_) | AtomKind::Stack { .. }) => true,
        _ => false,
    };
    let mut start = line.len();
    let mut right = next;
    while start > 0 && joins(&line[start - 1], right) {
        start -= 1;
        right = &line[start];
    }
    start
}

/// Break a flat MText paragraph atom stream into wrap-fit sub-lines.
pub fn wrap_paragraph(
    atoms: Vec<LayoutAtom>,
    rect_w: f32,
    indent_first: f32,
    indent_left: f32,
    indent_right: f32,
    tab_stops: &[TabStop],
    entity_h: f32,
    base_wf: f32,
    base_font: &str,
    break_long_words: bool,
) -> Vec<Vec<LayoutAtom>> {
    if rect_w <= 0.0 {
        return vec![atoms];
    }
    let mut sublines: Vec<Vec<LayoutAtom>> = Vec::new();
    let mut cur: Vec<LayoutAtom> = Vec::new();
    let mut cur_w = 0.0_f32;
    let mut subline_idx: usize = 0;
    // The field after a center/right/decimal tab is aligned on the stop, so it
    // reaches only part of its width to the right — don't wrap it off the line
    // by its full width as a left-flushed word would be.
    let mut after_align_tab = false;
    let line_start_x = |idx: usize| if idx == 0 { indent_first } else { indent_left };
    let line_max_w = |idx: usize| (rect_w - indent_right - line_start_x(idx)).max(0.0);
    // A word wider than a whole line breaks between its characters: each
    // piece fills a line, the last one carries on (measured: a table cell's
    // "$1234.5678" reads "$1234.5" over "7").
    let ink = |atom: &LayoutAtom| {
        atom_width(atom, entity_h, base_wf, base_font)
            - trailing_letter_gap(atom, entity_h, base_wf, base_font)
            - side_bearing(atom, entity_h, base_wf, base_font, false, true)
            - side_bearing(atom, entity_h, base_wf, base_font, true, true)
    };
    let full_w = line_max_w(1);
    let atoms: Vec<LayoutAtom> = atoms
        .into_iter()
        .flat_map(|atom| {
            let AtomKind::Word(text) = &atom.kind else {
                return vec![atom];
            };
            if !break_long_words
                || full_w <= 0.0
                || ink(&atom) <= full_w
                || text.chars().count() < 2
            {
                return vec![atom];
            }
            let chars: Vec<char> = text.chars().collect();
            let mut pieces = Vec::new();
            let mut start = 0;
            while start < chars.len() {
                let mut end = start + 1;
                while end < chars.len() {
                    let mut probe = atom.clone();
                    probe.kind = AtomKind::Word(chars[start..=end].iter().collect());
                    if ink(&probe) > full_w {
                        break;
                    }
                    end += 1;
                }
                let mut piece = atom.clone();
                piece.kind = AtomKind::Word(chars[start..end].iter().collect());
                piece.char_offset = atom.char_offset + start;
                pieces.push(piece);
                start = end;
            }
            pieces
        })
        .collect();

    for atom in atoms {
        match &atom.kind {
            // A stack is one unbreakable slot — it wraps exactly like a word.
            AtomKind::Word(_) | AtomKind::Stack { .. } => {
                let w = atom_width(&atom, entity_h, base_wf, base_font);
                let max_w = line_max_w(subline_idx);
                // Runs that meet with no space between (a font or colour change
                // inside a word) are one word: a wrap moves them together.
                let word_start = if break_long_words {
                    cur.len()
                } else {
                    joined_word_start(&cur, &atom)
                };
                let has_content = cur[..word_start]
                    .iter()
                    .any(|a| !matches!(a.kind, AtomKind::Space));
                // A word fits when its ink does: the letter spacing after its
                // last glyph may run past the edge, and so may the bearings a
                // TrueType line drops at its ends (the line is laid out on its
                // ink, see `side_bearing`). An SHX word counts its own ink
                // from where its pen starts, the text before it at full
                // advance (measured with romans.shx: CODE BOOK, COAL TAR and
                // ABCD EFGH stay on one line down to 104 + 79, 99 + 51 and
                // 102 + 72 font units, where their full advances are 190, 154
                // and 182).
                let leading = if draws_with_shx(&atom, base_font) {
                    side_bearing(&atom, entity_h, base_wf, base_font, false, true)
                } else {
                    cur.first().map_or(0.0, |first| {
                        side_bearing(first, entity_h, base_wf, base_font, false, false)
                    })
                };
                let ink_w = w
                    - trailing_letter_gap(&atom, entity_h, base_wf, base_font)
                    - side_bearing(&atom, entity_h, base_wf, base_font, true, true)
                    - leading;
                if has_content && cur_w + ink_w > max_w && !after_align_tab {
                    let word = cur.split_off(word_start);
                    while matches!(cur.last().map(|a| &a.kind), Some(AtomKind::Space)) {
                        cur.pop();
                    }
                    sublines.push(std::mem::take(&mut cur));
                    cur_w = word
                        .iter()
                        .map(|a| atom_width(a, entity_h, base_wf, base_font))
                        .sum();
                    cur = word;
                    subline_idx += 1;
                }
                after_align_tab = false;
                cur.push(atom);
                cur_w += w;
            }
            AtomKind::Space => {
                after_align_tab = false;
                // A wrapped line does not start with the spaces it broke at;
                // the paragraph's own leading spaces keep their width.
                if cur.is_empty() && subline_idx > 0 {
                    continue;
                }
                cur_w += atom_width(&atom, entity_h, base_wf, base_font);
                cur.push(atom);
            }
            AtomKind::Tab => {
                let step = |cur_w: f32, idx: usize| {
                    let start_x = line_start_x(idx);
                    next_tab_position(cur_w + start_x, tab_stops, indent_left, entity_h) - start_x
                };
                let mut new_w = step(cur_w, subline_idx);
                if new_w > line_max_w(subline_idx) && !cur.is_empty() {
                    // A tab whose stop lies past the edge starts the next line
                    // and moves the text after it to that line's first stop.
                    sublines.push(std::mem::take(&mut cur));
                    cur_w = 0.0;
                    subline_idx += 1;
                    new_w = step(cur_w, subline_idx);
                }
                let local = cur_w + line_start_x(subline_idx);
                after_align_tab = tab_stops
                    .iter()
                    .find(|ts| ts.position > local + 1e-4)
                    .is_some_and(|ts| !matches!(ts.kind, TabKind::Left));
                cur.push(atom);
                cur_w = new_w.min(line_max_w(subline_idx));
            }
        }
    }
    // A tab that ends the paragraph past the edge makes no line of its own.
    if !sublines.is_empty() && cur.iter().all(|a| matches!(a.kind, AtomKind::Tab)) {
        cur.clear();
    }
    if !cur.is_empty() {
        sublines.push(cur);
    }
    if sublines.is_empty() {
        sublines.push(Vec::new());
    }
    sublines
}

pub fn line_total_width(
    atoms: &[LayoutAtom],
    entity_h: f32,
    base_wf: f32,
    base_font: &str,
    line_start_x: f32,
    indent_left: f32,
    tab_stops: &[TabStop],
) -> f32 {
    let mut x = line_start_x;
    for atom in atoms {
        match atom.kind {
            AtomKind::Tab => {
                x = next_tab_position(x, tab_stops, indent_left, entity_h);
            }
            _ => x += atom_width(atom, entity_h, base_wf, base_font),
        }
    }
    x - line_start_x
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

/// Wrap a run's glyph text with MTEXT decoration markers so lff's
/// `tessellate_text_run` emits the underline / overline / strikethrough
/// strokes for us — keeps decoration geometry in one place rather than
/// duplicating the y-position constants.
fn decorated(text: &str, state: &RunState) -> String {
    if !(state.underline || state.overline || state.strike) {
        return text.to_string();
    }
    let mut s = String::with_capacity(text.len() + 6);
    if state.underline {
        s.push_str("\\L");
    }
    if state.overline {
        s.push_str("\\O");
    }
    if state.strike {
        s.push_str("\\K");
    }
    s.push_str(text);
    if state.underline {
        s.push_str("\\l");
    }
    if state.overline {
        s.push_str("\\o");
    }
    if state.strike {
        s.push_str("\\k");
    }
    s
}

#[derive(Clone, Copy, Debug)]
pub enum MTextVAnchor {
    /// Block top edge at insertion (first line's cap = insertion.y).
    Top,
    /// Block midpoint at insertion.
    Middle,
    /// Block bottom edge at insertion (last line's baseline = insertion.y).
    Bottom,
    /// MLEADER `MiddleOfTopLine` — first line's vertical centre at insertion.
    MiddleOfTopLine,
    /// MLEADER `MiddleOfBottomLine` — last line's vertical centre at insertion.
    MiddleOfBottomLine,
    /// MLEADER `BottomOfTopLineUnderline*` — first line's baseline at insertion.
    BottomOfTopLine,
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
            MTextVAnchor::Top | MTextVAnchor::MiddleOfTopLine | MTextVAnchor::BottomOfTopLine => {
                1.0
            }
            MTextVAnchor::Middle => 0.5,
            MTextVAnchor::Bottom | MTextVAnchor::MiddleOfBottomLine => -1.0,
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
    /// Final rotation in radians (already composed with `is_upside_down`).
    pub rotation: f32,
    /// Resolved style (font + width factor + oblique). Width factor sign
    /// honours `is_backward` (negative → mirror).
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
    /// is what everything except a multi-column MTEXT wants.
    pub columns: MTextColumns,
    /// The entity's layer colour, for runs coloured `\C256;` (ByLayer).
    /// `None` leaves them in the entity colour.
    pub layer_color: Option<InlineColor>,
}

/// An MTEXT's column layout, flattened from its `column_data`.
///
/// Content moves to the next column at an explicit `\N` break or when the
/// configured manual/automatic column height is exhausted.
pub const MAX_MTEXT_COLUMNS: i32 = 256;

pub fn clamp_mtext_column_count(count: i32) -> i32 {
    count.clamp(1, MAX_MTEXT_COLUMNS)
}

#[derive(Clone, Debug, Default)]
pub struct MTextColumns {
    /// Column count. 0 or 1 both mean "no column layout".
    pub count: usize,
    /// Width of one column, world units.
    pub width: f32,
    /// Gap between two adjacent columns, world units.
    pub gutter: f32,
    /// Whether logical column flow starts at the opposite side.
    pub flow_reversed: bool,
    /// Dynamic-column height is balanced from content when true.
    pub auto_height: bool,
    /// Optional manual height for each logical column.
    pub heights: Vec<f32>,
}

impl MTextColumns {
    /// Whether this describes a real multi-column layout.
    pub fn active(&self) -> bool {
        self.count > 1 && self.width > 1e-6
    }

    /// Left edge of column `i`, relative to the text block's own left edge.
    pub fn offset_of(&self, i: usize) -> f32 {
        let physical = if self.flow_reversed {
            self.count.saturating_sub(1).saturating_sub(i)
        } else {
            i
        };
        physical as f32 * (self.width + self.gutter)
    }

    fn total_width(&self) -> f32 {
        self.width * self.count as f32 + self.gutter.max(0.0) * self.count.saturating_sub(1) as f32
    }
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
    /// `\H` included (a blank line takes the one above's).
    pub line_caps: Vec<f32>,
    /// One world-space AABB per visible character — only populated when
    /// `MTextRenderOpts::want_glyph_boxes` is set.
    pub glyph_boxes: Vec<GlyphBox>,
    /// Pre-rotation glyph bounds in entity-local coordinates relative to the
    /// insertion point: [min_x, min_y, max_x, max_y]. Inverted (min > max)
    /// when the layout produced no glyphs. Valid for horizontal AND vertical
    /// flow, so frame/background boxes can wrap what was actually drawn.
    pub local_bounds: [f32; 4],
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
    if opts.rect_w <= 0.0 || opts.vertical_text || opts.columns.active() {
        return layout;
    }
    let widest = |l: &MTextLayout| l.line_widths.iter().copied().fold(0.0_f32, f32::max);
    let error = |l: &MTextLayout| {
        stored
            .iter()
            .map(|w| (widest(l) - *w as f32).abs())
            .fold(f32::INFINITY, f32::min)
    };
    let near = |w: f32, share: f32| w > opts.rect_w * (1.0 - share * BREAK_TOLERANCE);
    // A line that only just fits may have been too long, and one that is only
    // just too long may have fitted.
    let shorter = near(widest(&layout), 1.0).then_some(1.0 - BREAK_TOLERANCE);
    let longer = stored
        .iter()
        .any(|w| near(*w as f32, 2.0) && *w as f32 <= opts.rect_w * (1.0 + BREAK_TOLERANCE))
        .then_some(1.0 + BREAK_TOLERANCE);
    let mut best = layout;
    for scale in [shorter, longer].into_iter().flatten() {
        let other = layout_mtext_breaking(opts, scale);
        if error(&other) < error(&best) && error(&other) <= opts.rect_w * BREAK_TOLERANCE {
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
    let display_word = |word: String, state: &RunState| {
        if opts.vertical_text
            || !word.chars().any(is_rtl_char)
            || Face::resolve(&resolve_font(state, &opts.style.font_name)).draws_unshaped(&word)
        {
            word
        } else {
            rtl_display_word(word)
        }
    };
    let base_font_name = opts.style.font_name.clone();
    let base_font = Face::resolve(&base_font_name);
    let base_wf_abs = opts.style.width_factor.max(0.01);
    let base_wf = if opts.style.is_backward {
        -base_wf_abs
    } else {
        base_wf_abs
    };
    let base_oblique = opts.style.oblique_angle;
    let entity_h = opts.height;
    // A horizontal MTEXT whose width is at most a tenth of its text height
    // lays out as if it had no width: each paragraph stays on one line.
    let rect_w = if !opts.vertical_text && opts.rect_w <= NO_WRAP_WIDTH_RATIO * entity_h {
        0.0
    } else {
        opts.rect_w
    };

    // ── 1. Parse ─────────────────────────────────────────────────────────
    // The editor (want_glyph_boxes) keeps an empty end so a freshly typed
    // trailing newline yields an empty paragraph the caret can sit on.
    let paragraphs =
        mtext_paragraphs_in_style(opts.value, entity_h, !opts.want_glyph_boxes, base_wf_abs);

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
        /// Which column this line lives in; always 0 without a column layout.
        column: usize,
        /// Extra gap above (paragraph's first wrapped line only) / below (last
        /// line only), in drawing units, from `\p…b#/a#;`.
        space_before: f32,
        space_after: f32,
        /// Paragraph line-spacing override applied to this line's advance.
        line_spacing: Option<ParaLineSpacing>,
        /// The character height of a line that holds only spaces.
        blank_cap: Option<f32>,
    }

    let cols = opts.columns.clone();
    // A `\N` past the last column has nowhere to go — keep those lines in the
    // last one rather than laying them out beyond the block.
    let last_col = cols.count.saturating_sub(1);
    let mut column = 0usize;

    let mut sub_lines: Vec<SubLine> = Vec::new();
    let mut doc_char_offset: usize = 0;
    for (para_idx, para) in paragraphs.iter().enumerate() {
        // The editor puts a space on an empty last line for the caret: that
        // line is no taller than the one above it.
        let caret_line = opts.want_glyph_boxes && para_idx + 1 == paragraphs.len();
        if cols.active() && para.starts_column {
            column = (column + 1).min(last_col);
        }
        if para_idx > 0 {
            doc_char_offset += 1;
        }
        let line_start_offset = doc_char_offset;
        let mut atoms: Vec<LayoutAtom> = Vec::new();
        for run in &para.runs {
            match &run.kind {
                MTextRunKind::Glyphs(text) => {
                    let mut word = String::new();
                    let mut word_start = doc_char_offset;
                    for ch in text.chars() {
                        if ch == '\u{00A0}' {
                            // Non-breaking space (`\~`): keep it inside the word
                            // so the line can't wrap here. It still renders as a
                            // space — the font advances over the ' ' — but the
                            // words it joins stay together.
                            word.push(' ');
                            doc_char_offset += 1;
                        } else if ch == ' ' || ch == '\t' {
                            if !word.is_empty() {
                                atoms.push(LayoutAtom {
                                    kind: AtomKind::Word(display_word(
                                        std::mem::take(&mut word),
                                        &run.state,
                                    )),
                                    state: run.state.clone(),
                                    char_offset: word_start,
                                });
                            }
                            // A literal tab (document keeps `^I` / `\t` as a tab
                            // char in the span) advances to the paragraph's next
                            // tab stop, aligning the field that follows it.
                            atoms.push(LayoutAtom {
                                kind: if ch == '\t' {
                                    AtomKind::Tab
                                } else {
                                    AtomKind::Space
                                },
                                state: run.state.clone(),
                                char_offset: doc_char_offset,
                            });
                            doc_char_offset += 1;
                            word_start = doc_char_offset;
                        } else {
                            // CJK text carries no spaces: every ideograph is a
                            // wrap opportunity (bar the usual "no line starts
                            // with a closing mark / ends with an opening one"
                            // rule), so a long Chinese sentence must not stay
                            // one unbreakable word that overshoots its column.
                            if let Some(prev) = word.chars().last() {
                                if cjk_break_between(prev, ch) {
                                    atoms.push(LayoutAtom {
                                        kind: AtomKind::Word(display_word(
                                            std::mem::take(&mut word),
                                            &run.state,
                                        )),
                                        state: run.state.clone(),
                                        char_offset: word_start,
                                    });
                                    word_start = doc_char_offset;
                                }
                            }
                            word.push(ch);
                            doc_char_offset += 1;
                        }
                    }
                    if !word.is_empty() {
                        atoms.push(LayoutAtom {
                            kind: AtomKind::Word(display_word(word, &run.state)),
                            state: run.state.clone(),
                            char_offset: word_start,
                        });
                    }
                }
                MTextRunKind::Tab => {
                    atoms.push(LayoutAtom {
                        kind: AtomKind::Tab,
                        state: run.state.clone(),
                        char_offset: doc_char_offset,
                    });
                    doc_char_offset += 1;
                }
                MTextRunKind::Stack {
                    numerator,
                    denominator,
                    bar,
                    decimal,
                    diagonal,
                } => {
                    let slots = numerator.chars().count()
                        + denominator.chars().count()
                        + usize::from(!denominator.is_empty());
                    atoms.push(LayoutAtom {
                        kind: AtomKind::Stack {
                            numerator: numerator.clone(),
                            denominator: denominator.clone(),
                            bar: *bar,
                            decimal: *decimal,
                            diagonal: *diagonal,
                        },
                        state: run.state.clone(),
                        char_offset: doc_char_offset,
                    });
                    doc_char_offset += slots;
                }
            }
        }

        // Trailing Space atoms draw nothing; the line width that centring /
        // right-alignment use leaves them out (see `line_w` below), while
        // leading spaces keep their width, as in the reference application.
        //
        // Kept when emitting glyph boxes (the MText editor) so a space the
        // user just typed at the end keeps a selectable box and the caret can
        // sit after it.
        if !opts.want_glyph_boxes {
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
            cols.width
        } else {
            rect_w * break_scale
        };
        let wrapped = wrap_paragraph(
            atoms,
            wrap_w,
            para.indent_first,
            para.indent_left,
            para.indent_right,
            &para.tab_stops,
            entity_h,
            base_wf,
            &base_font_name,
            opts.break_long_words,
        );
        let n_wrapped = wrapped.len();
        for (idx, atoms) in wrapped.into_iter().enumerate() {
            let atoms = if opts.vertical_text {
                atoms
            } else {
                reorder_rtl_runs(atoms, &base_font_name)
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
                column,
                // The gap above rides the first wrapped line; the gap below the
                // last, so an interior wrap keeps normal single spacing.
                space_before: if idx == 0 { para.space_before } else { 0.0 },
                space_after: if idx + 1 == n_wrapped {
                    para.space_after
                } else {
                    0.0
                },
                line_spacing: para.line_spacing,
                blank_cap: para
                    .blank_height_mul()
                    .filter(|_| !caret_line)
                    .map(|mul| mul * entity_h),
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
            column: 0,
            space_before: 0.0,
            space_after: 0.0,
            line_spacing: None,
            blank_cap: None,
        });
    }

    // ── 3. Block geometry (line spacing, attachment, rotation) ───────────
    let ls_factor = if opts.line_spacing_factor > 0.0 {
        opts.line_spacing_factor
    } else {
        1.0
    };
    // DXF code 44 — multiplier on the default 5/3-em baseline-to-baseline gap.
    let line_h = entity_h * ls_factor * (5.0 / 3.0) * base_font.line_spacing();
    let h = entity_h;
    struct LineMetrics {
        cap: f32,
        ascent: f32,
        advance: f32,
    }
    // A line of spaces has their height, an empty one the height of the line
    // above it.
    let mut last_cap = entity_h;
    let metrics: Vec<LineMetrics> = sub_lines
        .iter()
        .enumerate()
        .map(|(_index, line)| {
            let spacing = line.line_spacing.filter(|mode| match *mode {
                ParaLineSpacing::Exact(n)
                | ParaLineSpacing::Multiple(n)
                | ParaLineSpacing::AtLeast(n) => n > 0.0,
            });
            // Every line's glyph ink counts: AutoCAD 2022 drops a line whose
            // ink rises above its capitals (an accented capital, the dot of a
            // j) by that overshoot, with SHX and TrueType fonts alike
            // (measured by exploding MTEXT to TEXT).
            let measure_ascent = true;
            let mut cap = line.blank_cap.unwrap_or(0.0);
            let mut ascent = 0.0_f32;
            for atom in &line.atoms {
                match &atom.kind {
                    AtomKind::Word(text) => {
                        let height = atom.state.height_mul * entity_h;
                        cap = cap.max(height);
                        if measure_ascent {
                            let font = resolve_font(&atom.state, &base_font_name);
                            if let Some(bounds) = text_local_bounds(
                                &font,
                                text,
                                height,
                                atom.state.width_mul * base_wf.abs(),
                                atom.state.oblique_rad,
                            ) {
                                ascent = ascent.max(bounds.ink_max[1]);
                            }
                        }
                    }
                    AtomKind::Stack { .. } if measure_ascent => {
                        ascent = ascent.max(stack_top(atom, entity_h, base_wf, &base_font_name));
                    }
                    _ => {}
                }
            }
            if cap > 0.0 {
                last_cap = cap;
            }
            let cap = last_cap;
            // Symbols and stacked numerators can extend above the nominal cap.
            let ascent = ascent.max(cap);
            let font_spacing = base_font.line_spacing();
            let advance = match spacing {
                Some(ParaLineSpacing::Exact(e)) => entity_h * e * (5.0 / 3.0) * font_spacing,
                Some(ParaLineSpacing::Multiple(m)) => cap * m * (5.0 / 3.0) * font_spacing,
                Some(ParaLineSpacing::AtLeast(a)) => {
                    (entity_h * a).max(cap) * (5.0 / 3.0) * font_spacing
                }
                None if opts.exact_line_spacing => line_h,
                // The top-to-top pitch is the line's character height plus
                // one third of each of the run and entity heights as leading.
                None => (cap + (cap + entity_h) / 3.0) * ls_factor * font_spacing,
            };
            LineMetrics {
                cap,
                ascent,
                advance,
            }
        })
        .collect();
    // With exact spacing (the entity's or the first paragraph's) AutoCAD
    // seats the first line by its character height, not its ink: a 2.5
    // TrueType "ABC" lands at 2.5000, not at its 2.5336 ink top.
    let first_exact = opts.exact_line_spacing
        || matches!(
            sub_lines.first().and_then(|line| line.line_spacing),
            Some(ParaLineSpacing::Exact(e)) if e > 0.0
        );
    let first_line_ascent = metrics
        .first()
        .map_or(entity_h, |m| if first_exact { m.cap } else { m.ascent });
    // Paragraph "at least" spacing (`\pxsa#;`), measured in AutoCAD 2022:
    // with M = max(# x H, line height) the line takes 5M/3 and its baseline
    // sits (4M - height)/3 below the line top; ink only drops the line when
    // it reaches past that. It overrides the entity factor and spacing style.
    let at_least_m: Vec<Option<f32>> = sub_lines
        .iter()
        .zip(&metrics)
        .map(|(line, m)| match line.line_spacing {
            Some(ParaLineSpacing::AtLeast(a)) if a > 0.0 => Some((a * entity_h).max(m.cap)),
            _ => None,
        })
        .collect();
    let exact_depth: Vec<Option<f32>> = sub_lines
        .iter()
        .map(|line| match line.line_spacing {
            Some(ParaLineSpacing::Exact(e)) if e > 0.0 => Some(e * entity_h),
            _ => None,
        })
        .collect();
    let font_spacing = base_font.line_spacing();

    // Flow lines into the next column when the active column's configured
    // height is exhausted. An explicit `\N` already defines the dynamic flow;
    // balancing it again would consume another column before that break.
    // Static/manual columns use their stored height (falling back to the entity
    // rectangle height).
    let has_explicit_column_break = sub_lines.iter().any(|line| line.starts_column);
    if cols.active() && !(cols.auto_height && has_explicit_column_break) {
        let mut pending_after = 0.0_f32;
        let total_advance: f32 = sub_lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                if line.starts_column {
                    pending_after = 0.0;
                }
                let spacing = if line.is_first_in_paragraph {
                    line.space_before + pending_after
                } else {
                    0.0
                };
                pending_after = line.space_after;
                metrics[index].advance + spacing
            })
            .sum();
        let balanced = (total_advance / cols.count.max(1) as f32).max(entity_h);
        let mut current_column = 0usize;
        let mut used = 0.0_f32;
        let mut pending_after = 0.0_f32;
        for (index, line) in sub_lines.iter_mut().enumerate() {
            if line.starts_column {
                current_column = (current_column + 1).min(cols.count - 1);
                used = 0.0;
                pending_after = 0.0;
            }
            let limit = if cols.auto_height {
                balanced
            } else {
                cols.heights
                    .get(current_column)
                    .copied()
                    .filter(|height| *height > 0.0)
                    .unwrap_or(opts.rectangle_height)
            };
            let line_advance = metrics[index].advance;
            let spacing = if line.is_first_in_paragraph {
                line.space_before + pending_after
            } else {
                0.0
            };
            let mut advance = line_advance + spacing;
            if limit > 0.0
                && used > 0.0
                && used + advance > limit
                && current_column + 1 < cols.count
            {
                current_column += 1;
                used = 0.0;
                advance = line_advance
                    + if line.is_first_in_paragraph {
                        line.space_before
                    } else {
                        0.0
                    };
            }
            line.column = current_column;
            used += advance;
            pending_after = line.space_after;
        }
    }
    let line_y_offset: Vec<f32> = {
        let mut col_y = vec![0.0_f32; cols.count.max(1)];
        let mut started = vec![false; cols.count.max(1)];
        // Space owed below the previous paragraph in each column, paid into the
        // gap at the next paragraph's first line (alongside its space-before).
        let mut pending_after = vec![0.0_f32; cols.count.max(1)];
        sub_lines
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let c = s.column.min(col_y.len().saturating_sub(1));
                if started[c] {
                    let above = &metrics[i - 1];
                    let below = &metrics[i];
                    // AutoCAD 2022 "at least" spacing: the capital top of the
                    // lower line sits f(4 h_above + H)/3 below the capital top
                    // of the line above; ink of the lower line that reaches
                    // above its capitals drops it by that much, unscaled.
                    let h_prev = above.cap;
                    let top_next = below.ascent;
                    let leading_prev = || match sub_lines[i - 1].line_spacing {
                        Some(ParaLineSpacing::Multiple(m)) if m > 0.0 => {
                            m * (4.0 * h_prev + entity_h) / 3.0 * font_spacing - h_prev
                        }
                        // With the entity factor, the ink of the line above
                        // that reaches above its capitals adds (f - 1) times
                        // (measured with factors 1.5 and 0.8).
                        _ => {
                            ls_factor * (4.0 * h_prev + entity_h) / 3.0 * font_spacing - h_prev
                                + (ls_factor - 1.0) * (above.ascent - h_prev)
                        }
                    };
                    col_y[c] -= if at_least_m[i].is_some() || at_least_m[i - 1].is_some() {
                        let below_prev = if let Some(m) = at_least_m[i - 1] {
                            5.0 * m / 3.0 * font_spacing - (4.0 * m - h_prev) / 3.0
                        } else if let Some(depth) = exact_depth[i - 1] {
                            above.advance - depth
                        } else if opts.exact_line_spacing {
                            above.advance - h_prev
                        } else {
                            leading_prev()
                        };
                        let above_next = if let Some(m) = at_least_m[i] {
                            ((4.0 * m - below.cap) / 3.0).max(top_next)
                        } else if let Some(depth) = exact_depth[i] {
                            depth
                        } else {
                            top_next
                        };
                        below_prev + above_next
                    } else if exact_depth[i].is_some() || exact_depth[i - 1].is_some() {
                        above.advance - exact_depth[i - 1].unwrap_or(h_prev)
                            + exact_depth[i].unwrap_or(below.cap)
                    } else if opts.exact_line_spacing {
                        above.advance.max(below.advance)
                    } else {
                        leading_prev() + top_next
                    };
                    if s.is_first_in_paragraph {
                        col_y[c] -= s.space_before + pending_after[c];
                    }
                } else {
                    started[c] = true;
                    // The column's first paragraph still opens its space-before as
                    // a top margin — that gap is the entity's own `\p…b#;`, not a
                    // heuristic, so the heading sits where the drawing places it.
                    col_y[c] -= s.space_before;
                    if let Some(depth) = exact_depth[i] {
                        col_y[c] -= depth - metrics[i].cap;
                    } else if let Some(m) = at_least_m[i] {
                        // The first line also drops to (4M - height)/3; ink
                        // above the capitals has already lowered it here.
                        col_y[c] -= ((4.0 * m - metrics[i].cap) / 3.0 - metrics[i].ascent).max(0.0);
                    }
                }
                pending_after[c] = s.space_after;
                col_y[c]
            })
            .collect()
    };
    let total_depth = -line_y_offset.iter().copied().fold(0.0_f32, f32::min);
    // The bottom of the text is the ink of its deepest line, not its baseline:
    // AutoCAD 2025 seats a bottom-attached "-3,45" in romand.shx 0.1905·h above
    // the point (the comma's depth), "Agp" 0.3333·h, and "ABC" on it. A
    // descender on an earlier line does not count.
    let last_line_index = line_y_offset
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.total_cmp(b.1))
        .map(|(index, _)| index);
    // How far the ink of a line reaches below its baseline.
    let line_descent = |index: usize| {
        sub_lines.get(index).map_or(0.0, |line| {
            line.atoms
                .iter()
                .filter_map(|atom| {
                    let AtomKind::Word(text) = &atom.kind else {
                        return None;
                    };
                    let font = resolve_font(&atom.state, &base_font_name);
                    text_local_bounds(
                        &font,
                        text,
                        atom.state.height_mul * entity_h,
                        atom.state.width_mul * base_wf.abs(),
                        atom.state.oblique_rad,
                    )
                    .map(|b| -b.ink_min[1])
                })
                .fold(0.0_f32, f32::max)
        })
    };
    let last_line_descent = last_line_index.map_or(0.0, line_descent);

    let v_offset = match opts.v_anchor {
        MTextVAnchor::Top => -first_line_ascent,
        // Centred on the ink box, from the first line's top to the last
        // line's bottom.
        MTextVAnchor::Middle => (total_depth + last_line_descent - first_line_ascent) * 0.5,
        MTextVAnchor::Bottom => total_depth + last_line_descent,
        // The middle of the first / last line lies halfway between the top of
        // THAT line's character height, which an inline `\H` can make smaller
        // or larger than the object's, and the bottom of its ink: a descender
        // lifts the line.
        MTextVAnchor::MiddleOfTopLine => {
            (line_descent(0) - metrics.first().map_or(h, |m| m.cap)) * 0.5
        }
        MTextVAnchor::MiddleOfBottomLine => {
            let cap = last_line_index.and_then(|i| metrics.get(i)).map_or(h, |m| m.cap);
            total_depth + (last_line_descent - cap) * 0.5
        }
        MTextVAnchor::BottomOfTopLine => 0.0,
    };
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
    let mut glyph_boxes: Vec<GlyphBox> = Vec::new();
    // Transform an entity-local point to world space (mirrors the stroke
    // origin maths) so glyph boxes line up with the drawn glyphs.
    let to_world = |line_base_x: f32, line_base_y: f32, lx: f32, ly: f32| -> (f32, f32) {
        let wdx = lx * cos_r - ly * sin_r;
        let wdy = lx * sin_r + ly * cos_r;
        (
            ins_x as f32 + line_base_x + wdx,
            ins_y as f32 + line_base_y + wdy,
        )
    };
    for (i, sub) in sub_lines.iter().enumerate() {
        // The block anchors on its full width; each column then sits at its own
        // offset inside it and wraps to its own width, not the block's.
        let (box_left, rect_w) = if cols.active() {
            (box_left + cols.offset_of(sub.column), cols.width)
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
                MTextVAnchor::Top | MTextVAnchor::MiddleOfTopLine => 0.0,
                MTextVAnchor::BottomOfTopLine => entity_h * 1.4,
                MTextVAnchor::Middle => v_block_h * 0.5,
                MTextVAnchor::Bottom | MTextVAnchor::MiddleOfBottomLine => v_block_h,
            };
            (
                -attach_h_anchor * v_block_w + v_col as f32 * entity_h * 1.2,
                top_y,
            )
        } else {
            (0.0, line_y_offset[i] + v_offset)
        };
        let line_base_x = line_lx * cos_r - line_ly * sin_r;
        let line_base_y = line_lx * sin_r + line_ly * cos_r;

        let content_left = if rect_w > 0.0 {
            box_left
                + if sub.is_first_in_paragraph {
                    sub.indent_first
                } else {
                    sub.indent_left
                }
        } else {
            0.0
        };
        let content_right = if rect_w > 0.0 {
            box_left + rect_w - sub.indent_right
        } else {
            0.0
        };

        let line_anchor: f32 = match sub.align {
            Some(ParagraphAlign::Left)
            | Some(ParagraphAlign::Justify)
            | Some(ParagraphAlign::Distribute) => 0.0,
            Some(ParagraphAlign::Center) => 0.5,
            Some(ParagraphAlign::Right) => 1.0,
            None => attach_h_anchor,
        };

        let visible_atoms = sub
            .atoms
            .iter()
            .rposition(|a| !matches!(a.kind, AtomKind::Space))
            .map_or(0, |i| i + 1);
        let line_w = line_total_width(
            &sub.atoms[..visible_atoms],
            entity_h,
            base_wf,
            &base_font_name,
            0.0,
            sub.indent_left,
            &sub.tab_stops,
        )
        // Aligned on the last glyph's ink: the letter spacing after it is not
        // part of the width centring / right alignment use (the reference
        // puts a right-aligned line's last stroke on the edge).
        - sub.atoms[..visible_atoms]
            .last()
            .map_or(0.0, |atom| trailing_letter_gap(atom, entity_h, base_wf, &base_font_name));
        // A TrueType line spans its glyphs' ink.
        let (lead, trail) = if opts.vertical_text {
            (0.0, 0.0)
        } else {
            let visible = &sub.atoms[..visible_atoms];
            let bearing = |atom: Option<&LayoutAtom>, trailing| {
                atom.map_or(0.0, |atom| {
                    side_bearing(atom, entity_h, base_wf, &base_font_name, trailing, false)
                })
            };
            (
                bearing(visible.first(), false),
                bearing(visible.last(), true),
            )
        };
        let line_w = line_w - lead - trail;
        line_widths.push(line_w);

        let cursor_start = if rect_w > 0.0 {
            let content_w = (content_right - content_left).max(0.0);
            content_left + (content_w - line_w) * line_anchor
        } else if line_anchor > 0.0 {
            -line_w * line_anchor
        } else {
            0.0
        };

        let line_max_h = sub
            .atoms
            .iter()
            .map(|a| stack_top(a, entity_h, base_wf, &base_font_name))
            .fold(entity_h, f32::max);

        // A paragraph break (explicit `\n` / `\P`) that started this line gets
        // a zero-width caret slot at the line start, so the MText editor can
        // place the caret on a fresh/empty line. Size it to the line's own text
        // height (the surrounding text for an empty line), not the raw entity
        // height — otherwise a blank line's caret is entity-tall, which is many
        // times the visible text when `\H…x;` runs shrink it.
        if opts.want_glyph_boxes && i > 0 && sub.is_first_in_paragraph {
            let caret_h = metrics[i].cap;
            let (ax, ay) = to_world(line_base_x, line_base_y, cursor_start, 0.0);
            let (_, by) = to_world(line_base_x, line_base_y, cursor_start, caret_h);
            glyph_boxes.push(GlyphBox {
                vis: sub.line_start_offset,
                xmin: ax,
                xmax: ax,
                ymin: ay.min(by),
                ymax: ay.max(by),
                is_rtl: false,
                local: [
                    line_lx + cursor_start,
                    line_ly,
                    line_lx + cursor_start,
                    line_ly + caret_h,
                ],
            });
        }

        // Justify / distribute fill the line to the content width. `qj` spreads
        // only the word gaps and leaves the paragraph's last line ragged; `qd`
        // spreads every glyph gap (letters and words) on every line. The slack
        // is shared as one gap `δ`: added to each space, and — for distribute —
        // after each glyph but the last, which ends on the content edge, so
        // `δ·(chars+spaces−1) = slack`.
        let is_last_in_para = sub_lines
            .get(i + 1)
            .is_none_or(|n| n.is_first_in_paragraph || n.column != sub.column);
        let (spread_letters, gap) = {
            let justify = matches!(sub.align, Some(ParagraphAlign::Justify)) && !is_last_in_para;
            let distribute = matches!(sub.align, Some(ParagraphAlign::Distribute));
            let slack = (content_right - content_left).max(0.0) - line_w;
            if rect_w > 0.0 && (justify || distribute) && slack > 1e-6 {
                // The gaps the measured width holds: none after the last
                // visible atom, and no direction marks.
                let spaces = sub.atoms[..visible_atoms]
                    .iter()
                    .filter(|a| matches!(a.kind, AtomKind::Space))
                    .count();
                if distribute {
                    let chars: usize = sub.atoms[..visible_atoms]
                        .iter()
                        .filter_map(|a| match &a.kind {
                            AtomKind::Word(t) => Some(t.chars().filter(|c| *c != LRM).count()),
                            _ => None,
                        })
                        .sum();
                    let n = (chars + spaces).saturating_sub(1);
                    (true, if n > 0 { slack / n as f32 } else { 0.0 })
                } else if spaces > 0 {
                    (false, slack / spaces as f32)
                } else {
                    (false, 0.0)
                }
            } else {
                (false, 0.0)
            }
        };

        let mut cursor_x = if opts.vertical_text {
            0.0
        } else {
            cursor_start - lead
        };
        // A font without letter spacing (TrueType) takes no letter tracking:
        // its distributed words are laid out one character at a time, each
        // followed by the gap.
        let letter_atoms: Option<Vec<LayoutAtom>> =
            (spread_letters && !opts.vertical_text).then(|| {
                sub.atoms
                    .iter()
                    .flat_map(|atom| match &atom.kind {
                        AtomKind::Word(text)
                            if tracking_free(&resolve_font(&atom.state, &base_font_name)) =>
                        {
                            text.chars()
                                .enumerate()
                                .map(|(index, ch)| LayoutAtom {
                                    kind: AtomKind::Word(ch.to_string()),
                                    state: atom.state.clone(),
                                    char_offset: atom.char_offset + index,
                                })
                                .collect::<Vec<_>>()
                        }
                        _ => vec![atom.clone()],
                    })
                    .collect()
            });
        let atoms: &[LayoutAtom] = letter_atoms.as_deref().unwrap_or(&sub.atoms);
        for (ai, atom) in atoms.iter().enumerate() {
            match &atom.kind {
                AtomKind::Word(text) => {
                    let run_h = atom.state.height_mul * entity_h;
                    let signed_wf = base_wf.signum() * atom.state.width_mul * base_wf.abs();
                    let oblique = base_oblique + atom.state.oblique_rad;
                    let font_name = resolve_font(&atom.state, &base_font_name);
                    if opts.vertical_text {
                        // Vertical (top-to-bottom) text: every character sits
                        // in its own cell stacked DOWN the column — the line
                        // cursor runs down, not across. Each char becomes its
                        // own single-glyph run so the SDF path draws it at its
                        // cell origin; 1.4×height is the classic vertical cell
                        // advance.
                        let color = atom
                            .state
                            .color
                            .as_ref()
                            .and_then(|c| resolve_inline_color(c, opts.layer_color.as_ref()));
                        let by_layer = matches!(atom.state.color, Some(InlineColor::ByLayer));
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
                            let s = ch.to_string();
                            let (strokes, fill_tris) = lff::tessellate_text_run(
                                [0.0, 0.0],
                                run_h,
                                rot,
                                signed_wf,
                                oblique,
                                atom.state.tracking,
                                &font_name,
                                &s,
                            );
                            let ly = -(cursor_x + cell);
                            let world_dx = col_dx * cos_r - ly * sin_r;
                            let world_dy = col_dx * sin_r + ly * cos_r;
                            let origin: [f64; 2] = [
                                ins_x + (line_base_x + world_dx) as f64,
                                ins_y + (line_base_y + world_dy) as f64,
                            ];
                            all_strokes.push(TextStroke {
                                strokes,
                                origin,
                                color,
                                by_layer,
                                fill_tris,
                                plane: None,
                                run: Some(GlyphRun {
                                    text: s,
                                    font: font_name.to_string(),
                                    height: run_h,
                                    rotation: rot,
                                    width_factor: signed_wf,
                                    oblique,
                                    tracking: atom.state.tracking,
                                    bold: atom.state.bold,
                                    aci: inline_aci(&atom.state),
                                }),
                            });
                            let gx = line_lx + col_dx;
                            let (gy0, gy1) = (line_ly + ly, line_ly + ly + run_h);
                            local_bounds[0] = local_bounds[0].min(gx);
                            local_bounds[1] = local_bounds[1].min(gy0);
                            local_bounds[2] = local_bounds[2].max(gx + run_h);
                            local_bounds[3] = local_bounds[3].max(gy1);
                            // Editor hit-testing: one box per character cell.
                            if opts.want_glyph_boxes {
                                let (ax, ay) = to_world(line_base_x, line_base_y, col_dx, ly);
                                let (bx, by) =
                                    to_world(line_base_x, line_base_y, col_dx + run_h, ly + cell);
                                glyph_boxes.push(GlyphBox {
                                    vis: atom.char_offset + index,
                                    xmin: ax.min(bx),
                                    xmax: ax.max(bx),
                                    ymin: ay.min(by),
                                    ymax: ay.max(by),
                                    is_rtl: false,
                                    local: [gx, line_ly + ly, gx + run_h, line_ly + ly + cell],
                                });
                            }
                            cursor_x += cell;
                        }
                        continue;
                    }
                    // Distribute widens letter tracking so each glyph advances an
                    // extra `gap`; `tracking` scales the font's letter_spacing, so
                    // invert that to land the exact world gap. A zero-spacing font
                    // (TTF) can't take letter tracking — its words stay solid and
                    // only the word gaps spread.
                    let tracking = if spread_letters {
                        let l = Face::resolve(&font_name).letter_spacing();
                        let wf = signed_wf.abs().max(1e-6);
                        let scale = run_h / 9.0;
                        if l.abs() > 1e-6 && scale > 0.0 {
                            atom.state.tracking + gap / (l * scale * wf)
                        } else {
                            atom.state.tracking
                        }
                    } else {
                        atom.state.tracking
                    };
                    let valign_dy = match atom.state.valign {
                        1 => (line_max_h - run_h) * 0.5,
                        2 => line_max_h - run_h,
                        _ => 0.0,
                    };
                    let color = atom
                        .state
                        .color
                        .as_ref()
                        .and_then(|c| resolve_inline_color(c, opts.layer_color.as_ref()));
                    let by_layer = matches!(atom.state.color, Some(InlineColor::ByLayer));

                    let lx = cursor_x;
                    let ly = valign_dy;
                    let world_dx = lx * cos_r - ly * sin_r;
                    let world_dy = lx * sin_r + ly * cos_r;
                    let origin: [f64; 2] = [
                        ins_x + (line_base_x + world_dx) as f64,
                        ins_y + (line_base_y + world_dy) as f64,
                    ];
                    // Glyphs from the plain word — the SDF run and the stroke
                    // fallback both draw clean characters. A mixed word draws
                    // run by run (see `word_runs`), each at its own pen.
                    let face = Face::resolve(&font_name);
                    let run_scale_x = run_h / 9.0 * signed_wf.abs();
                    let mut run_x = 0.0_f32;
                    for (run_text, shaped) in word_runs(text, &face) {
                        let (strokes, fill_tris) = lff::tessellate_text_run(
                            [0.0, 0.0],
                            run_h,
                            rot,
                            signed_wf,
                            oblique,
                            tracking,
                            &font_name,
                            run_text,
                        );
                        let (dx, dy) = (run_x * cos_r, run_x * sin_r);
                        all_strokes.push(TextStroke {
                            strokes,
                            origin: [origin[0] + dx as f64, origin[1] + dy as f64],
                            color,
                            by_layer,
                            fill_tris,
                            plane: None,
                            run: Some(GlyphRun {
                                text: run_text.to_string(),
                                font: font_name.to_string(),
                                height: run_h,
                                rotation: rot,
                                width_factor: signed_wf,
                                oblique,
                                tracking,
                                bold: atom.state.bold,
                                aci: inline_aci(&atom.state),
                            }),
                        });
                        // Underline / overline / strike are lines, not glyphs;
                        // a run-group's strokes are suppressed by the SDF path,
                        // so emit the decorations in their own RUN-LESS group,
                        // run by run so they span what is drawn. Reuse lff's
                        // exact positions by tessellating the decorated run and
                        // taking the strokes it appends after the glyphs.
                        if atom.state.underline || atom.state.overline || atom.state.strike {
                            let tessellate = |body: &str| {
                                lff::tessellate_text_run(
                                    [0.0, 0.0],
                                    run_h,
                                    rot,
                                    signed_wf,
                                    oblique,
                                    tracking,
                                    &font_name,
                                    body,
                                )
                                .0
                            };
                            let glyph_n = tessellate(run_text).len();
                            let deco = tessellate(&decorated(run_text, &atom.state));
                            if deco.len() > glyph_n {
                                all_strokes.push(TextStroke {
                                    strokes: deco[glyph_n..].to_vec(),
                                    origin: [origin[0] + dx as f64, origin[1] + dy as f64],
                                    color,
                                    by_layer,
                                    fill_tris: vec![],
                                    plane: None,
                                    run: None,
                                });
                            }
                        }
                        run_x += run_width(&face, run_text, shaped, tracking, run_scale_x);
                    }
                    if opts.want_glyph_boxes {
                        let run_h = atom.state.height_mul * entity_h;
                        let count = text.chars().filter(|c| *c != LRM).count();
                        let is_rtl = text.chars().any(is_rtl_char);
                        if is_rtl && count > 0 {
                            let word_w = if tracking != atom.state.tracking {
                                let mut st = atom.state.clone();
                                st.tracking = tracking;
                                measure_word(text, &st, entity_h, base_wf, &base_font_name)
                            } else {
                                measure_word(text, &atom.state, entity_h, base_wf, &base_font_name)
                            };
                            // The shaper's own glyph cells (visual positions,
                            // per character in logical order); evenly divided
                            // slots only when the word is not shaped.
                            let slot_w = word_w / count as f32;
                            let cells =
                                word_cells(text, &atom.state, entity_h, base_wf, &base_font_name)
                                    .unwrap_or_else(|| {
                                        (0..count)
                                            .map(|ci| {
                                                let x = (count - 1 - ci) as f32 * slot_w;
                                                (x, x + slot_w)
                                            })
                                            .collect()
                                    });
                            for (ci, (x0, x1)) in cells.into_iter().enumerate() {
                                let (cx0, cx1) = (cursor_x + x0, cursor_x + x1);
                                let (ax, ay) = to_world(line_base_x, line_base_y, cx0, ly);
                                let (bx, by) = to_world(line_base_x, line_base_y, cx1, ly + run_h);
                                glyph_boxes.push(GlyphBox {
                                    vis: atom.char_offset + ci,
                                    xmin: ax.min(bx),
                                    xmax: ax.max(bx),
                                    ymin: ay.min(by),
                                    ymax: ay.max(by),
                                    is_rtl: true,
                                    local: [
                                        line_lx + cx0,
                                        line_ly + ly,
                                        line_lx + cx1,
                                        line_ly + ly + run_h,
                                    ],
                                });
                            }
                        } else {
                            // Per-character boxes, advancing exactly as
                            // `measure_word` does so they track the glyphs.
                            // A shaped word (TrueType or a complex script)
                            // takes the shaper's cells, as it draws.
                            let scale = run_scale(&atom.state, entity_h, base_wf);
                            let face = Face::resolve(&font_name);
                            let shaped =
                                word_cells(text, &atom.state, entity_h, base_wf, &base_font_name);
                            let mut cx = cursor_x;
                            for (ci, ch) in text.chars().filter(|c| *c != LRM).enumerate() {
                                let adv = match face.glyph(ch) {
                                    Some(g) => {
                                        (g.advance + face.spacing_after(ch) * tracking) * scale
                                    }
                                    None => (6.0 + face.letter_spacing() * tracking) * scale,
                                };
                                let (cx0, cx1) =
                                    match shaped.as_ref().and_then(|cells| cells.get(ci)) {
                                        Some(&(x0, x1)) => (cursor_x + x0, cursor_x + x1),
                                        None => (cx, cx + adv),
                                    };
                                let (ax, ay) = to_world(line_base_x, line_base_y, cx0, ly);
                                let (bx, by) = to_world(line_base_x, line_base_y, cx1, ly + run_h);
                                glyph_boxes.push(GlyphBox {
                                    vis: atom.char_offset + ci,
                                    xmin: ax.min(bx),
                                    xmax: ax.max(bx),
                                    ymin: ay.min(by),
                                    ymax: ay.max(by),
                                    is_rtl: false,
                                    local: [
                                        line_lx + cx0,
                                        line_ly + ly,
                                        line_lx + cx1,
                                        line_ly + ly + run_h,
                                    ],
                                });
                                cx += adv;
                            }
                        }
                    }
                    // Advance by the same tracking the glyphs drew with, so a
                    // distributed word's letters and the atoms after it stay put.
                    let word_x0 = lx;
                    if tracking != atom.state.tracking {
                        let mut st = atom.state.clone();
                        st.tracking = tracking;
                        cursor_x += measure_word(text, &st, entity_h, base_wf, &base_font_name);
                    } else {
                        cursor_x +=
                            measure_word(text, &atom.state, entity_h, base_wf, &base_font_name);
                        // A character laid out on its own (above) is followed
                        // by the distributed gap.
                        if letter_atoms.is_some() && tracking_free(&font_name) {
                            cursor_x += gap;
                        }
                    }
                    local_bounds[0] = local_bounds[0].min(word_x0);
                    local_bounds[1] = local_bounds[1].min(line_ly + ly);
                    local_bounds[2] = local_bounds[2].max(cursor_x);
                    local_bounds[3] = local_bounds[3].max(line_ly + ly + run_h);
                }
                AtomKind::Stack {
                    numerator,
                    denominator,
                    bar,
                    decimal,
                    diagonal,
                } => {
                    let run_h = atom.state.height_mul * entity_h;
                    let signed_wf = base_wf.signum() * atom.state.width_mul * base_wf.abs();
                    let oblique = base_oblique + atom.state.oblique_rad;
                    let font_name = resolve_font(&atom.state, &base_font_name);
                    let tracking = atom.state.tracking;
                    let color = atom
                        .state
                        .color
                        .as_ref()
                        .and_then(|c| resolve_inline_color(c, opts.layer_color.as_ref()));
                    let by_layer = matches!(atom.state.color, Some(InlineColor::ByLayer));
                    // `\A` moves the text around a stack, not the stack: the
                    // stack is measured whole, so as the line's tallest part
                    // it stays on the baseline.
                    let stack_h = stack_top(atom, entity_h, base_wf, &base_font_name);
                    let (stack_raise, stack_bar, _) = stack_layout(atom, entity_h, base_wf, &base_font_name)
                        .unwrap_or((run_h * STACK_RAISE, run_h * STACK_BAR_Y, run_h));
                    let valign_dy = match atom.state.valign {
                        1 => (line_max_h - stack_h) * 0.5,
                        2 => line_max_h - stack_h,
                        _ => 0.0,
                    };

                    // Both halves draw at the shrunk height; the numerator sits
                    // a fixed lift above the denominator's baseline, so the two
                    // occupy one slot instead of running on horizontally.
                    let mut half_state = atom.state.clone();
                    half_state.height_mul *= STACK_HALF_SCALE;
                    let half_h = run_h * STACK_HALF_SCALE;

                    // A fraction (`/`, with its rule) centres each half over
                    // the slot; a decimal stack lines up the decimal points;
                    // a `^` stack (tolerance, index) stays left.
                    let (slot_w, num_dx, den_dx) =
                        stack_slot(numerator, denominator, *bar, *decimal, *diagonal, |t: &str| {
                            measure_word(t, &half_state, entity_h, base_wf, &base_font_name)
                        });
                    let mut emit = |text: &str, ly: f32, dx: f32| {
                        if text.is_empty() {
                            return;
                        }
                        let lx = cursor_x + dx;
                        let world_dx = lx * cos_r - ly * sin_r;
                        let world_dy = lx * sin_r + ly * cos_r;
                        let origin: [f64; 2] = [
                            ins_x + (line_base_x + world_dx) as f64,
                            ins_y + (line_base_y + world_dy) as f64,
                        ];
                        let (strokes, fill_tris) = lff::tessellate_text_run(
                            [0.0, 0.0],
                            half_h,
                            rot,
                            signed_wf,
                            oblique,
                            tracking,
                            &font_name,
                            text,
                        );
                        all_strokes.push(TextStroke {
                            strokes,
                            origin,
                            color,
                            by_layer,
                            fill_tris,
                            plane: None,
                            run: Some(GlyphRun {
                                text: text.to_string(),
                                font: font_name.to_string(),
                                height: half_h,
                                rotation: rot,
                                width_factor: signed_wf,
                                oblique,
                                tracking,
                                bold: atom.state.bold,
                                aci: inline_aci(&atom.state),
                            }),
                        });
                    };
                    // A `^` stack with no top half is a subscript: its
                    // bottom half drops below the baseline (#2236).
                    let bottom_dy = if numerator.is_empty() && !*bar {
                        valign_dy - run_h * STACK_RAISE * 0.5
                    } else {
                        valign_dy
                    };
                    emit(denominator, bottom_dy, den_dx);
                    emit(numerator, valign_dy + stack_raise, num_dx);

                    if opts.want_glyph_boxes {
                        let slots = numerator.chars().count()
                            + denominator.chars().count()
                            + usize::from(!denominator.is_empty());
                        if slots > 0 {
                            let valign_dy = bottom_dy;
                            let top = valign_dy + stack_h;
                            for index in 0..slots {
                                let x0 = cursor_x + slot_w * index as f32 / slots as f32;
                                let x1 = cursor_x + slot_w * (index + 1) as f32 / slots as f32;
                                let corners = [
                                    to_world(line_base_x, line_base_y, x0, valign_dy),
                                    to_world(line_base_x, line_base_y, x1, valign_dy),
                                    to_world(line_base_x, line_base_y, x0, top),
                                    to_world(line_base_x, line_base_y, x1, top),
                                ];
                                let xmin =
                                    corners.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
                                let xmax = corners
                                    .iter()
                                    .map(|p| p.0)
                                    .fold(f32::NEG_INFINITY, f32::max);
                                let ymin =
                                    corners.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
                                let ymax = corners
                                    .iter()
                                    .map(|p| p.1)
                                    .fold(f32::NEG_INFINITY, f32::max);
                                glyph_boxes.push(GlyphBox {
                                    vis: atom.char_offset + index,
                                    xmin,
                                    xmax,
                                    ymin,
                                    ymax,
                                    is_rtl: false,
                                    local: [
                                        line_lx + x0,
                                        line_ly + valign_dy,
                                        line_lx + x1,
                                        line_ly + top,
                                    ],
                                });
                            }
                        }
                    }

                    let p = |lx: f32, ly: f32| -> [f32; 2] {
                        [lx * cos_r - ly * sin_r, lx * sin_r + ly * cos_r]
                    };
                    let mut rule = |from: [f32; 2], to: [f32; 2]| {
                        let start = p(from[0], from[1]);
                        let end = p(to[0] - from[0], to[1] - from[1]);
                        all_strokes.push(TextStroke {
                            strokes: vec![vec![[0.0, 0.0], end]],
                            origin: [
                                ins_x + (line_base_x + start[0]) as f64,
                                ins_y + (line_base_y + start[1]) as f64,
                            ],
                            color,
                            by_layer,
                            fill_tris: Vec::new(),
                            plane: None,
                            run: None,
                        });
                    };
                    if *diagonal && !numerator.is_empty() && !denominator.is_empty() {
                        // Measured: a rule two heights long at 55°, centred on the
                        // numerator's baseline and a sixth of a height before the
                        // denominator.
                        let (cx, cy) = (cursor_x + den_dx - half_h / 6.0, valign_dy + stack_raise);
                        let (dx, dy) = (half_h * 55f32.to_radians().cos(), half_h * 55f32.to_radians().sin());
                        rule([cx - dx, cy - dy], [cx + dx, cy + dy]);
                    }
                    if *bar && slot_w > 0.0 {
                        // The rule is plain geometry, not a glyph, so it rides a
                        // run-less group — those keep their strokes, while a
                        // group carrying a `GlyphRun` renders as SDF quads and
                        // has its strokes suppressed. Measured: it runs from the
                        // slot's start to the wider half's last glyph, leaving
                        // out a stroke font's letter spacing after it.
                        let wider = if num_dx <= den_dx { numerator } else { denominator };
                        let gap = wider.chars().next_back().map_or(0.0, |c| {
                            Face::resolve(&font_name).spacing_after(c)
                                * atom.state.tracking
                                * run_scale(&half_state, entity_h, base_wf)
                        });
                        let by = valign_dy + stack_bar;
                        rule([cursor_x, by], [cursor_x + (slot_w - gap).max(0.0), by]);
                    }
                    local_bounds[0] = local_bounds[0].min(cursor_x);
                    local_bounds[1] = local_bounds[1].min(line_ly + valign_dy);
                    local_bounds[2] = local_bounds[2].max(cursor_x + slot_w);
                    local_bounds[3] = local_bounds[3].max(line_ly + valign_dy + stack_h);
                    cursor_x += slot_w;
                }
                AtomKind::Space => {
                    if opts.vertical_text {
                        // One empty cell down the column; a space that lands
                        // on a column break is consumed by it (no leading
                        // blank cell at the top of a column).
                        let cell = atom.state.height_mul * entity_h * 1.4;
                        // Editor hit-testing: the space's own cell (empty at
                        // the top of a column, where it is consumed).
                        if opts.want_glyph_boxes {
                            let col_dx = (v_col - v_col_start) as f32 * entity_h * 1.2;
                            let run_h = atom.state.height_mul * entity_h;
                            let ly = -(cursor_x + cell);
                            let h = if cursor_x <= 1e-6 { 0.0 } else { cell };
                            let (ax, ay) = to_world(line_base_x, line_base_y, col_dx, ly);
                            let (bx, by) =
                                to_world(line_base_x, line_base_y, col_dx + run_h, ly + h);
                            glyph_boxes.push(GlyphBox {
                                vis: atom.char_offset,
                                xmin: ax.min(bx),
                                xmax: ax.max(bx),
                                ymin: ay.min(by),
                                ymax: ay.max(by),
                                is_rtl: false,
                                local: [
                                    line_lx + col_dx,
                                    line_ly + ly,
                                    line_lx + col_dx + run_h,
                                    line_ly + ly + h,
                                ],
                            });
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
                        continue;
                    }
                    // Justify / distribute widen every word gap by `gap`.
                    let adv = measure_space(&atom.state, entity_h, base_wf, &base_font_name) + gap;
                    // A space inside a decorated span carries the underline /
                    // overline / strike state but draws no glyph, so without this
                    // the rule breaks at every inter-word gap. Emit the decoration
                    // for the blank the same way words do — lff advances a space by
                    // exactly `measure_space`, so the rule meets the neighbours'.
                    if atom.state.underline || atom.state.overline || atom.state.strike {
                        let run_h = atom.state.height_mul * entity_h;
                        let signed_wf = base_wf.signum() * atom.state.width_mul * base_wf.abs();
                        let oblique = base_oblique + atom.state.oblique_rad;
                        let font_name = resolve_font(&atom.state, &base_font_name);
                        let tracking = atom.state.tracking;
                        let valign_dy = match atom.state.valign {
                            1 => (line_max_h - run_h) * 0.5,
                            2 => line_max_h - run_h,
                            _ => 0.0,
                        };
                        let color = atom
                            .state
                            .color
                            .as_ref()
                            .and_then(|c| resolve_inline_color(c, opts.layer_color.as_ref()));
                        let by_layer = matches!(atom.state.color, Some(InlineColor::ByLayer));
                        let lx = cursor_x;
                        let ly = valign_dy;
                        let origin: [f64; 2] = [
                            ins_x + (line_base_x + lx * cos_r - ly * sin_r) as f64,
                            ins_y + (line_base_y + lx * sin_r + ly * cos_r) as f64,
                        ];
                        let body = decorated(" ", &atom.state);
                        let (deco, _) = lff::tessellate_text_run(
                            [0.0, 0.0],
                            run_h,
                            rot,
                            signed_wf,
                            oblique,
                            tracking,
                            &font_name,
                            &body,
                        );
                        if !deco.is_empty() {
                            all_strokes.push(TextStroke {
                                strokes: deco,
                                origin,
                                color,
                                by_layer,
                                fill_tris: vec![],
                                plane: None,
                                run: None,
                            });
                        }
                    }
                    if opts.want_glyph_boxes {
                        let run_h = atom.state.height_mul * entity_h;
                        let (ax, ay) = to_world(line_base_x, line_base_y, cursor_x, 0.0);
                        let (bx, by) = to_world(line_base_x, line_base_y, cursor_x + adv, run_h);
                        glyph_boxes.push(GlyphBox {
                            vis: atom.char_offset,
                            xmin: ax.min(bx),
                            xmax: ax.max(bx),
                            ymin: ay.min(by),
                            ymax: ay.max(by),
                            is_rtl: false,
                            local: [
                                line_lx + cursor_x,
                                line_ly,
                                line_lx + cursor_x + adv,
                                line_ly + run_h,
                            ],
                        });
                    }
                    cursor_x += adv;
                }
                AtomKind::Tab => {
                    // A center/right/decimal stop aligns the field that follows
                    // the tab (the run of words up to the next space/tab) rather
                    // than just advancing the pen. Decimal places the first `.`
                    // on the stop; right the field's end; center its middle.
                    //
                    // Stop positions are measured from `box_left` (the column's
                    // left, which `cursor_x` already carries) — not the raw
                    // indent, or a second column's tabs miss every stop and
                    // shoot off right.
                    let tab_base = box_left;
                    let tab_x0 = cursor_x;
                    let local = cursor_x - tab_base;
                    let stop = sub
                        .tab_stops
                        .iter()
                        .find(|ts| ts.position > local + 1e-4)
                        .copied();
                    match stop.map(|s| s.kind) {
                        Some(TabKind::Center | TabKind::Right | TabKind::Decimal) => {
                            let sx = tab_base + stop.unwrap().position;
                            let mut field_w = 0.0_f32;
                            let mut before_dot: Option<f32> = None;
                            for next in &atoms[ai + 1..] {
                                match &next.kind {
                                    AtomKind::Word(t) => {
                                        if before_dot.is_none() {
                                            if let Some(dp) = t.find('.') {
                                                let pre: String = t[..dp].to_string();
                                                before_dot = Some(
                                                    field_w
                                                        + measure_word(
                                                            &pre,
                                                            &next.state,
                                                            entity_h,
                                                            base_wf,
                                                            &base_font_name,
                                                        ),
                                                );
                                            }
                                        }
                                        field_w += measure_word(
                                            t,
                                            &next.state,
                                            entity_h,
                                            base_wf,
                                            &base_font_name,
                                        );
                                    }
                                    AtomKind::Stack { .. } => {
                                        field_w +=
                                            atom_width(next, entity_h, base_wf, &base_font_name);
                                    }
                                    _ => break,
                                }
                            }
                            let offset = match stop.unwrap().kind {
                                TabKind::Right => field_w,
                                TabKind::Center => field_w * 0.5,
                                // No dot in the field → align its end, as AutoCAD
                                // does for a decimal tab with no decimal point.
                                TabKind::Decimal => before_dot.unwrap_or(field_w),
                                TabKind::Left => 0.0,
                            };
                            // The stop wins even when the field is wider than the
                            // room before it — the dot/edge lands on the stop and
                            // the field overruns to the left, matching AutoCAD.
                            cursor_x = sx - offset;
                        }
                        _ => {
                            cursor_x = tab_base
                                + next_tab_position(
                                    local,
                                    &sub.tab_stops,
                                    sub.indent_left,
                                    entity_h,
                                );
                        }
                    }
                    // Editor hit-testing only: the tab is one caret slot,
                    // spanning the gap it opens (nothing is drawn for it).
                    if opts.want_glyph_boxes {
                        let run_h = atom.state.height_mul * entity_h;
                        let x1 = cursor_x.max(tab_x0);
                        let (ax, ay) = to_world(line_base_x, line_base_y, tab_x0, 0.0);
                        let (bx, by) = to_world(line_base_x, line_base_y, x1, run_h);
                        glyph_boxes.push(GlyphBox {
                            vis: atom.char_offset,
                            xmin: ax.min(bx),
                            xmax: ax.max(bx),
                            ymin: ay.min(by),
                            ymax: ay.max(by),
                            is_rtl: false,
                            local: [line_lx + tab_x0, line_ly, line_lx + x1, line_ly + run_h],
                        });
                    }
                }
            }
        }
    }

    MTextLayout {
        strokes: all_strokes,
        line_widths,
        line_count: sub_lines.len(),
        line_height: line_h,
        v_offset,
        line_baselines: line_y_offset.iter().map(|y| y + v_offset).collect(),
        line_caps: metrics.iter().map(|m| m.cap).collect(),
        glyph_boxes,
        local_bounds,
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

    /// A line that shows nothing is placed like one that does, with the height
    /// of its spaces. Only a break with nothing behind it opens no line.
    #[test]
    fn a_blank_line_at_an_edge_takes_its_place() {
        let baselines = |value: &str, v_anchor| {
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
            .line_baselines
        };
        for v_anchor in [MTextVAnchor::Top, MTextVAnchor::Middle, MTextVAnchor::Bottom] {
            for (blank, shown) in [
                ("ABC\\P ", "ABC\\PABC"),
                ("ABC\\P\\H0.5x; ", "ABC\\P\\H0.5x;ABC"),
                ("\\PABC", "ABC\\PABC"),
                (" \\PABC", "ABC\\PABC"),
                ("ABC\\P", "ABC"),
                ("ABC\\P\\P", "ABC"),
                ("{\\H2x;{\\H0.5x;ABC}\\P}", "ABC"),
            ] {
                let (blank_at, shown_at) =
                    (baselines(blank, v_anchor), baselines(shown, v_anchor));
                assert_eq!(blank_at.len(), shown_at.len(), "{blank}");
                for (a, b) in blank_at.iter().zip(&shown_at) {
                    assert!((a - b).abs() < 1e-3, "{blank}: {blank_at:?} {shown_at:?}");
                }
            }
        }
    }

    #[test]
    fn unresolved_inline_font_falls_back_to_style_font() {
        let base = "txt";
        let mut state = RunState::default();
        state.font = Some("__definitely_not_an_installed_font__".to_string());

        assert_eq!(resolve_font(&state, base), base);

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
            "unresolvable inline \\f should render through the style font"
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
        let lines = adapt_mtext_paragraphs("Hello", 2.5, true);
        assert_eq!(lines.len(), 1);
        let (t, st) = first_run(&lines);
        assert_eq!(t, "Hello");
        assert_eq!(st, RunState::default());
    }

    #[test]
    fn relative_height_is_a_factor() {
        // `\H2x;` multiplies the current height → height_mul 2.0, independent of
        // the entity height. (This is the case that needed document's MTextScalar.)
        let (_, st) = first_run(&adapt_mtext_paragraphs("\\H2x;big", 2.5, true));
        assert!((st.height_mul - 2.0).abs() < 1e-4, "got {}", st.height_mul);
    }

    #[test]
    fn absolute_height_resolves_against_entity_height() {
        // `\H5;` is an absolute height → divided by the entity height (2.5) → 2.0.
        let (_, st) = first_run(&adapt_mtext_paragraphs("\\H5;abs", 2.5, true));
        assert!((st.height_mul - 2.0).abs() < 1e-4, "got {}", st.height_mul);
    }

    /// `\W0.7;` replaces the width factor of the style; `\W0.7x;` multiplies
    /// the one in force (#5846). A run keeps it relative to the style's.
    #[test]
    fn an_absolute_width_code_replaces_the_width_of_the_style() {
        let drawn = |value: &str, style: f32| {
            let (_, state) = first_run(&mtext_paragraphs_in_style(value, 2.5, true, style));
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
        let lines = mtext_paragraphs_in_style("{\\W1;a}b\\Pc", 2.5, true, 0.75);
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
        let (_, c) = first_run(&adapt_mtext_paragraphs("\\C1;red", 2.5, true));
        assert_eq!(c.color, Some(InlineColor::Aci(1)));

        let (_, f) = first_run(&adapt_mtext_paragraphs("\\fArial;x", 2.5, true));
        assert_eq!(f.font.as_deref(), Some("Arial"));

        let (_, q) = first_run(&adapt_mtext_paragraphs("\\Q15;x", 2.5, true));
        assert!((q.oblique_rad - 15f32.to_radians()).abs() < 1e-4);

        let (_, w) = first_run(&adapt_mtext_paragraphs("\\W1.5;x", 2.5, true));
        assert!((w.width_mul - 1.5).abs() < 1e-4);

        let (_, a) = first_run(&adapt_mtext_paragraphs("\\A1;x", 2.5, true));
        assert_eq!(a.valign, 1);

        let (_, d) = first_run(&adapt_mtext_paragraphs("\\Lunder\\l", 2.5, true));
        assert!(d.underline);
    }

    #[test]
    fn font_italic_flag_renders_as_oblique() {
        // A `\f…|i1;` italic font has no true-italic glyphs in the stroke/SDF
        // faces, so it must render as the same slant the editor's Italic button
        // applies (~15°) — not upright.
        let (_, it) = first_run(&adapt_mtext_paragraphs("\\fArial|i1;x", 2.5, true));
        assert!(
            it.italic || (it.oblique_rad - 15f32.to_radians()).abs() < 1e-4,
            "italic flag should slant or use italic face, got {}",
            it.oblique_rad
        );
        // A non-italic font stays upright.
        let (_, up) = first_run(&adapt_mtext_paragraphs("\\fArial|i0;x", 2.5, true));
        assert!(up.oblique_rad.abs() < 1e-4, "got {}", up.oblique_rad);
        // An explicit `\Q` wins over the italic flag (no double slant).
        let (_, q) = first_run(&adapt_mtext_paragraphs("\\Q30;\\fArial|i1;x", 2.5, true));
        assert!(
            (q.oblique_rad - 30f32.to_radians()).abs() < 1e-4,
            "got {}",
            q.oblique_rad
        );
    }

    #[test]
    fn stacking_keeps_its_halves_apart() {
        // `\S` reaches layout as a stack, not as flattened text: the halves
        // share one slot, which is what keeps a fraction from widening the line.
        let lines = adapt_mtext_paragraphs("\\S1/2;", 2.5, true);
        match &lines[0].runs[0].kind {
            MTextRunKind::Stack {
                numerator,
                denominator,
                bar,
                ..
            } => {
                assert_eq!((numerator.as_str(), denominator.as_str()), ("1", "2"));
                assert!(*bar, "`/` draws a fraction rule");
            }
            other => panic!("expected a stack run, got {other:?}"),
        }

        // A decimal stack lines its halves up on the decimal point: `12.5`
        // over `3.125` puts `3` under `2`; with a point missing they stay
        // left, as the reference lays out `\S10~.2.25;`.
        let digit = |t: &str| t.chars().count() as f32;
        assert_eq!(stack_slot("12.5", "3.125", false, true, false, digit), (6.0, 0.0, 1.0));
        assert_eq!(stack_slot("10", "2.25", false, true, false, digit), (4.0, 0.0, 0.0));
        let lines = adapt_mtext_paragraphs("\\S1.5~.2.25;", 2.5, true);
        assert!(matches!(
            &lines[0].runs[0].kind,
            MTextRunKind::Stack { decimal: true, bar: false, .. }
        ));

        // `^` is the same stack without the rule.
        let lines = adapt_mtext_paragraphs("\\S1^2;", 2.5, true);
        match &lines[0].runs[0].kind {
            MTextRunKind::Stack { bar, .. } => assert!(!*bar, "`^` is a limit, no rule"),
            other => panic!("expected a stack run, got {other:?}"),
        }

        // A diagonal stack is a stack too: the denominator after the
        // numerator, under a slanted rule.
        let lines = adapt_mtext_paragraphs("\\S1#2;", 2.5, true);
        assert!(matches!(
            &lines[0].runs[0].kind,
            MTextRunKind::Stack { diagonal: true, bar: false, .. }
        ));
        assert_eq!(stack_slot("1", "2", false, false, true, digit), (2.0, 0.0, 1.0));
    }

    #[test]
    fn paragraph_breaks_split_lines() {
        let lines = adapt_mtext_paragraphs("a\\Pb\\Pc", 2.5, true);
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

    fn layout_at_top(value: &str, height: f32) -> MTextLayout {
        let style = ResolvedTextStyle {
            font_name: "txt".to_string(),
            width_factor: 1.0,
            oblique_angle: 0.0,
            is_backward: false,
            is_upside_down: false,
            is_vertical: false,
        };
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
        // (x, width) of the run that draws `text`, at the stack half height.
        let at = |layout: &MTextLayout, text: &str| {
            let stroke = layout
                .strokes
                .iter()
                .find(|s| s.run.as_ref().is_some_and(|r| r.text == text))
                .unwrap();
            let run = stroke.run.as_ref().unwrap();
            let state = RunState {
                height_mul: STACK_HALF_SCALE,
                ..Default::default()
            };
            let w = measure_word(text, &state, 2.5, 1.0, &run.font);
            (stroke.origin[0] as f32, w)
        };
        let layout = layout_at_top(r"\S12/axbxc;", 2.5);
        let ((nx, nw), (dx, dw)) = (at(&layout, "12"), at(&layout, "axbxc"));
        assert!(nx > dx, "the narrower numerator is indented");
        assert!(
            ((nx + nw * 0.5) - (dx + dw * 0.5)).abs() < 1e-3,
            "both halves share one centre"
        );
        let layout = layout_at_top(r"\S+0.1^-0.25;", 2.5);
        let ((tx, _), (bx, _)) = (at(&layout, "+0.1"), at(&layout, "-0.25"));
        assert!((tx - bx).abs() < 1e-6, "a tolerance stack stays left");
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
                    state: Default::default(),
                    char_offset: 0,
                })
                .collect();
            super::reorder_rtl_runs(atoms, "txt")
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
        let arabic = super::RunState {
            font: Some("Arial".to_string()),
            ..Default::default()
        };
        let line = |spaces: &[&super::RunState]| -> String {
            let word = |w: &str, state: &super::RunState| super::LayoutAtom {
                kind: super::AtomKind::Word(w.to_string()),
                state: state.clone(),
                char_offset: 0,
            };
            let space = |state: &super::RunState| super::LayoutAtom {
                kind: super::AtomKind::Space,
                state: state.clone(),
                char_offset: 0,
            };
            let mut atoms = vec![word("رقم", &arabic), space(&arabic), word("اللوحة", &arabic)];
            atoms.extend(spaces.iter().map(|state| space(state)));
            atoms.push(word("AR-3007", &Default::default()));
            super::reorder_rtl_runs(atoms, "txt")
                .into_iter()
                .map(|a| match a.kind {
                    super::AtomKind::Word(w) => w,
                    _ => " ".to_string(),
                })
                .collect()
        };
        let plain = super::RunState::default();
        assert_eq!(line(&[&arabic, &plain]), " اللوحة رقم AR-3007");
        assert_eq!(line(&[&plain]), "اللوحة رقم AR-3007");
        // Its own spaces still turn round with it.
        assert_eq!(line(&[&arabic]), " اللوحة رقمAR-3007");
        assert_eq!(line(&[&arabic, &arabic]), "  اللوحة رقمAR-3007");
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
                        state: Default::default(),
                        char_offset: 0,
                    });
                }
                atoms.push(super::LayoutAtom {
                    kind: super::AtomKind::Word(w.to_string()),
                    state: Default::default(),
                    char_offset: 0,
                });
            }
            super::reorder_rtl_runs(atoms, "txt")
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
    /// bearings. A synthetic font, cap height 8: `A` advances 8 and inks 2 to
    /// 6, `B` advances 8 and inks 0 to 6, a space advances 6. At height 8 the
    /// second word of `AAAA AAAA` starts at 38 and inks 28 (66 in all);
    /// `BBBB AAAA` too (66, though its line inks 68); `AAAA BBBB` needs 38 +
    /// 30 = 68 (though its line inks 66).
    #[test]
    fn an_shx_word_fits_its_line_on_its_own_ink() {
        use crate::entities::text_support::{
            layout_mtext, resolve_text_style, MTextRenderOpts, MTextVAnchor,
        };
        // AutoCAD-86 shapes 1.0: shape 0 holds the name and the cap height
        // (above 8, below 2, horizontal); each glyph is a name byte, pen
        // codes (1 down, 2 up), moves (high nibble length, low nibble
        // direction, 0 = east) and 0.
        let head: Vec<u8> = [b"BEAR\x00".as_slice(), &[8, 2, 0]].concat();
        let space: &[u8] = &[0x00, 0x02, 0x60, 0x00];
        let a: &[u8] = &[0x00, 0x02, 0x20, 0x01, 0x40, 0x02, 0x20, 0x00];
        let b: &[u8] = &[0x00, 0x60, 0x02, 0x20, 0x00];
        let shapes = [
            (0u16, head.as_slice()),
            (b' ' as u16, space),
            (b'A' as u16, a),
            (b'B' as u16, b),
        ];
        let mut font = b"AutoCAD-86 shapes 1.0\r\n\x1a".to_vec();
        font.extend_from_slice(&0u16.to_le_bytes());
        font.extend_from_slice(&(b'B' as u16).to_le_bytes());
        font.extend_from_slice(&(shapes.len() as u16).to_le_bytes());
        for (code, data) in shapes {
            font.extend_from_slice(&code.to_le_bytes());
            font.extend_from_slice(&(data.len() as u16).to_le_bytes());
        }
        for (_, data) in shapes {
            font.extend_from_slice(data);
        }
        let dir = std::env::temp_dir().join(format!("ocs-shx-ink-wrap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bear.shx"), &font).unwrap();
        let mut doc = document::Document::new();
        doc.source_path = Some(dir.join("drawing.dwg").to_string_lossy().into_owned());
        let mut style = document::tables::TextStyle::new("BEAR");
        style.font_file = "bear.shx".into();
        doc.text_styles.add(style).unwrap();
        let style = resolve_text_style("BEAR", &doc);
        assert!(style.font_name.contains("bear.shx"), "{}", style.font_name);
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
    }

    /// A line that ends at the very edge of the box breaks where the stored
    /// width says, whichever side of the edge the font at hand puts it.
    #[test]
    fn a_line_at_the_edge_breaks_as_the_stored_width_says() {
        let style = ResolvedTextStyle {
            font_name: "standard".into(),
            width_factor: 1.0,
            oblique_angle: 0.0,
            is_backward: false,
            is_upside_down: false,
            is_vertical: false,
        };
        let layout = |rect_w: f32, stored: &[f64]| {
            layout_mtext_as_stored(
                &MTextRenderOpts {
                    layer_color: None,
                    columns: Default::default(),
                    value: "Plan of the site",
                    insertion: [0.0; 3],
                    height: 2.0,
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
                },
                stored,
            )
        };
        let whole = layout(0.0, &[]).line_widths[0];
        let (under, over) = (whole * 0.997, whole * 1.003);
        assert_eq!(layout(under, &[]).line_count, 2);
        assert_eq!(layout(over, &[]).line_count, 1);
        let first = layout(under, &[]).line_widths[0] as f64;
        // It fitted, by the stored width; so it does here.
        assert_eq!(layout(under, &[under as f64 * 0.999]).line_count, 1);
        // The height first, as an attribute from a DWG has them.
        assert_eq!(layout(under, &[2.1, under as f64 * 0.999]).line_count, 1);
        // It broke, and the first line was the widest.
        assert_eq!(layout(over, &[first]).line_count, 2);
        // The width of another text says nothing.
        assert_eq!(layout(under, &[whole as f64 * 0.4]).line_count, 2);
        assert_eq!(layout(over, &[whole as f64 * 0.4]).line_count, 1);
        // Nor does a width when no line comes near the edge.
        assert_eq!(layout(whole * 1.2, &[first]).line_count, 1);
        assert_eq!(layout(whole * 0.9, &[whole as f64 * 0.9]).line_count, 2);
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

    /// A TrueType line wraps on its ink, the width it is laid out with: a
    /// box as wide as the line's ink holds it, though the pen runs past that
    /// by the first glyph's left bearing and the last glyph's right one.
    #[test]
    fn a_truetype_line_as_wide_as_its_ink_stays_on_one_line() {
        use crate::entities::text_support::{
            layout_mtext, MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
        };
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fonts/latin.ttf"
        ))
        .expect("bundled web font");
        let (family, _) = crate::text::sysfont::register_font_file("WrapOnInk-Test.ttf", &bytes)
            .expect("a face");
        let style = ResolvedTextStyle {
            font_name: family,
            width_factor: 1.0,
            oblique_angle: 0.0,
            is_backward: false,
            is_upside_down: false,
            is_vertical: false,
        };
        let layout = |rect_w: f32| {
            layout_mtext(&MTextRenderOpts {
                layer_color: None,
                columns: Default::default(),
                value: "LINE 2",
                insertion: [0.0, 0.0, 0.0],
                height: 10.0,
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
        let free = layout(0.0);
        assert_eq!(free.line_count, 1);
        let ink = free.line_widths[0];
        assert_eq!(layout(ink * 1.0001).line_count, 1, "a box as wide as the ink {ink}");
        assert_eq!(layout(ink * 0.98).line_count, 2, "a box narrower than the ink {ink}");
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

    /// "Middle of top line" puts the middle of the FIRST LINE at the point,
    /// that line's height (1), not the object's (4), deciding where it is.
    #[test]
    fn middle_of_top_line_uses_the_height_of_that_line() {
        let layout = layout_anchored(ALL_H1, MTextVAnchor::MiddleOfTopLine);
        assert!((layout.line_baselines[0] + 0.5).abs() < 0.02, "{:?}", layout.line_baselines);
        // Plain text is unchanged: half the object height.
        let plain = layout_anchored(r"test\P123", MTextVAnchor::MiddleOfTopLine);
        assert!((plain.line_baselines[0] + 2.0).abs() < 0.02, "{:?}", plain.line_baselines);
    }

    /// "Middle of bottom line" puts the middle of the LAST LINE at the point.
    #[test]
    fn middle_of_bottom_line_uses_the_height_of_that_line() {
        let layout = layout_anchored(ALL_H1, MTextVAnchor::MiddleOfBottomLine);
        assert!((layout.line_baselines[1] + 0.5).abs() < 0.02, "{:?}", layout.line_baselines);
        let mixed = layout_anchored(r"{\H2;ab}\P{\H1;cd}", MTextVAnchor::MiddleOfBottomLine);
        assert!((mixed.line_baselines[1] + 0.5).abs() < 0.02, "{:?}", mixed.line_baselines);
        let plain = layout_anchored(r"test\P123", MTextVAnchor::MiddleOfBottomLine);
        assert!((plain.line_baselines[1] + 2.0).abs() < 0.02, "{:?}", plain.line_baselines);
    }

    /// A descender in the line that meets the leader lifts it by half its
    /// depth; one in another line does not.
    #[test]
    fn the_middle_of_a_line_counts_its_descenders() {
        let baseline = |value: &str, anchor, line: usize| {
            layout_anchored(value, anchor).line_baselines[line]
        };
        // The depth of the "p": the bottom attachment rests on it.
        let depth = layout_anchored("pin", MTextVAnchor::Bottom).line_baselines[0];
        assert!(depth > 0.5, "no descender: {depth}");
        let lifted = -2.0 + depth * 0.5;
        for (value, anchor, line, wanted) in [
            ("pin", MTextVAnchor::MiddleOfTopLine, 0, lifted),
            ("pin", MTextVAnchor::MiddleOfBottomLine, 0, lifted),
            (r"pin\Pin", MTextVAnchor::MiddleOfTopLine, 0, lifted),
            (r"in\Ppin", MTextVAnchor::MiddleOfTopLine, 0, -2.0),
            (r"in\Ppin", MTextVAnchor::MiddleOfBottomLine, 1, lifted),
            (r"pin\Pin", MTextVAnchor::MiddleOfBottomLine, 1, -2.0),
        ] {
            let got = baseline(value, anchor, line);
            assert!((got - wanted).abs() < 0.02, "{value}: {got}, wanted {wanted}");
        }
    }

    /// Exactly keeps the entity-height pitch even when every run is smaller.
    #[test]
    fn exact_line_spacing_ignores_inline_height_shrinking() {
        assert_baselines_with_style(r"\H0.5x;AAA\PBBB\PCCC", true, &[-0.5, -2.167, -3.833]);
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
        // Breaks are allowed between ideographs but not before a closing mark
        // or after an opening one.
        assert!(cjk_break_between('工', '程'));
        assert!(cjk_break_between('程', 'A'));
        assert!(!cjk_break_between('工', '，'));
        assert!(!cjk_break_between('（', '工'));
        assert!(!cjk_break_between('a', 'b'));

        let style = ResolvedTextStyle {
            font_name: "Standard".to_string(),
            width_factor: 1.0,
            oblique_angle: 0.0,
            is_backward: false,
            is_upside_down: false,
            is_vertical: false,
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

    /// A tab whose stop lies past the edge goes to the next line and moves the
    /// words after it to that line's first stop. At the end of a paragraph it makes no line.
    #[test]
    fn a_tab_past_the_edge_leads_the_next_line() {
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
        };
        // Stops every 48 units, the last one before the edge at 144.
        let starts = |value: &str| -> Vec<(f64, f64)> {
            let layout = layout_mtext(&MTextRenderOpts {
                layer_color: None,
                columns: Default::default(),
                value,
                insertion: [0.0, 0.0, 0.0],
                height: 12.0,
                rect_w: 160.0,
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
            let mut lines: Vec<(f64, f64)> = Vec::new();
            for stroke in &layout.strokes {
                let (x, y) = (stroke.origin[0] as f64, stroke.origin[1] as f64);
                match lines.iter_mut().find(|line| (line.1 - y).abs() < 1.0) {
                    Some(line) => line.0 = line.0.min(x),
                    None => lines.push((x, y)),
                }
            }
            lines
        };
        // The words end at 66, the tabs after them at 96, 144 and 192.
        let lines = starts("\tAA\t\t\tBB");
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!((lines[0].0 - 48.0).abs() < 0.01, "{lines:?}");
        assert!((lines[1].0 - 48.0).abs() < 0.01, "{lines:?}");
        let gap = |value: &str| {
            let lines = starts(value);
            assert_eq!(lines.len(), 2, "{value:?}: {lines:?}");
            lines[0].1 - lines[1].1
        };
        assert!((gap("\tAA\t\t\t\\PBB") - gap("\tAA\\PBB")).abs() < 0.01);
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
        let doc1 = adapt_mtext_paragraphs("\\A1;\\pi-250,l500,t500,1000;{\\W1;SB5}", 250.0, true);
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
        let doc2 = adapt_mtext_paragraphs("\\pxqc;\\pi-1,l2;SB5", 250.0, true);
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
        let doc3 = adapt_mtext_paragraphs("\\pqc,i-250,l500;SB5", 250.0, true);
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
        let doc4 = adapt_mtext_paragraphs("\\pql;\\pxi-1,l2;SB5", 250.0, true);
        assert!(
            (doc4[0].indent_left - 500.0).abs() < 1e-3,
            "got {}",
            doc4[0].indent_left
        );

        // Case 5: the bare codes after an extended one are in text heights.
        let doc5 = adapt_mtext_paragraphs("\\pxl2;A\\P\\pl4;B", 250.0, true);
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
            let lines = adapt_mtext_paragraphs(raw, 2.0, true);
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
            adapt_mtext_paragraphs("\\pi-3,l3,t3;1.\tALPHA\\P\\pxql;2.\tBRAVO", 2.0, true);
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

    /// Bold — inline or the style's — draws the family's own bold face, a
    /// separate file, not the regular one (#1974). Skips where no family
    /// with a bold file is installed.
    #[test]
    fn bold_draws_the_bold_face() {
        let Some(family) = ["Liberation Sans", "DejaVu Sans", "Arial"]
            .into_iter()
            .find(|f| sysfont::styled_family(f, true, false).is_some())
        else {
            eprintln!("no family with a bold face installed; skipping");
            return;
        };
        let state = RunState {
            font: Some(family.to_string()),
            bold: true,
            ..Default::default()
        };
        let bold = resolve_font(&state, "Standard").into_owned();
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

    /// A TrueType font that is not installed is drawn in the common face of its
    /// class, not in a stroke font. Symbol fonts and stroke fonts are left alone.
    #[test]
    fn a_missing_truetype_font_draws_in_an_outline_face() {
        use crate::text::sysfont::{canonical_family_name, split_style};
        let resolve = |family: &str, file: &str, flags: i32| {
            let mut doc = document::Document::new();
            let mut style = document::tables::TextStyle::new("S");
            style.true_type_font = family.into();
            style.font_file = file.into();
            style.true_type_font_flags = flags;
            doc.text_styles.add(style).unwrap();
            resolve_text_style("S", &doc).font_name
        };
        let gone = "Zz Not Installed";
        for (flags, nearest) in [
            (0x22, "Arial"),
            (0x12, "Times New Roman"),
            (0x31, "Courier New"),
        ] {
            let Some(expected) = canonical_family_name(nearest) else {
                continue;
            };
            let expected = split_style(&expected).0;
            assert_eq!(split_style(&resolve(gone, "zzgone.ttf", flags)).0, expected);
            let bold = resolve(gone, "zzgone.ttf", flags | TTF_FLAG_BOLD);
            assert_eq!(split_style(&bold).0, expected);
        }
        if let Some(sans) = canonical_family_name("Arial") {
            assert_eq!(split_style(&resolve("", "zzgone.ttf", 0)).0, split_style(&sans).0);
        }
        assert_eq!(resolve(gone, "zzgone.ttf", 0x0202), gone);
        assert_eq!(resolve("", "zzgone", 0), "zzgone");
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

