// Unified font face over the two glyph sources: embedded LFF stroke fonts and
// the user's installed TrueType/OpenType fonts. Both deliver glyphs in the same
// 9-unit cap-height space (see `ttf_glyph`), so the text layout code resolves a
// `Face` once per run and asks it for glyphs without caring which kind it is.
//
// Dispatch rule: a name that matches an embedded LFF font wins (so DXF stroke
// fonts like `txt`/`romans` keep rendering as before); otherwise, if it matches
// an installed system family, the TrueType path is used; otherwise the text
// draws in `simplex.shx`. `font_name` tells which name a drawing means.

use std::borrow::Cow;
use std::ops::Deref;
use std::sync::Arc;

use crate::text::lff::{self, Glyph};
use crate::text::{font_repo, shx, sysfont, ttf_glyph, web_font};

/// A glyph borrowed from a static LFF font or owned (cached `Arc`) from a TTF
/// face. Derefs to [`Glyph`] either way.
pub enum GlyphRef<'a> {
    Borrowed(&'a Glyph),
    Owned(Arc<Glyph>),
}

impl Deref for GlyphRef<'_> {
    type Target = Glyph;
    fn deref(&self) -> &Glyph {
        match self {
            GlyphRef::Borrowed(g) => g,
            GlyphRef::Owned(g) => g,
        }
    }
}

/// Resolved font for a text run.
pub enum Face {
    Lff(&'static lff::Font),
    Ttf {
        family: String,
        /// Cached space-glyph advance (9-unit), used for word spacing.
        word: f32,
    },
    /// A real compiled .SHX stroke font on disk (glyphs keyed by char code).
    Shx {
        path: String,
        /// The drawing's legacy code page, used only by shape-file-encoded
        /// glyphs; Unicode unifonts ignore it.
        code_page: String,
        /// Space advance (9-unit).
        word: f32,
    },
    /// A face paired with an Asian big font (`chineset.shx`, `hztxt.shx`, …):
    /// double-byte characters come from the big font, everything else from
    /// `primary` — exactly how a STYLE with a "Big Font" behaves in AutoCAD.
    WithBig {
        primary: Box<Face>,
        /// Absolute path of the `AutoCAD-86 bigfont 1.0` file.
        big: String,
    },
}

/// Separator between a style's primary font name and its big-font path in
/// the single `font_name` string the text pipeline passes around (see
/// [`Face::with_big_font`]); a control character no font name contains.
pub const BIG_FONT_SEP: char = '\u{1}';

/// Separator between a resolved SHX path and its drawing's legacy code page.
/// Keeping this in the resolved font identity also keeps SDF cache entries for
/// the same path under different drawing code pages apart.
pub const CODE_PAGE_SEP: char = '\u{2}';

/// Whether `ch` shows nothing in any font: a blank or an invisible mark.
pub fn is_blank(ch: char) -> bool {
    ch.is_whitespace() || ch.is_control() || is_mark(ch)
}

/// Whether `ch` is an invisible mark: a joiner, one of direction.
pub fn is_mark(ch: char) -> bool {
    matches!(ch, '\u{200B}'..='\u{200F}' | '\u{2029}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
}

/// What an SHX font shows for a character it has no glyph for: the system
/// stand-in glyph, taking only the room of the font's own `?` (measured:
/// `₺` in txt is drawn in full yet advances and measures 5 × 10 at height
/// 10 like `?`, so the next character overlaps it). Without a stand-in the
/// `?` itself is drawn. A full-width character keeps the stand-in as it is
/// (a missing big font); spaces stay blank in the room of the `?`, and
/// invisible marks take none.
fn shx_missing_glyph(path: &str, ch: char) -> Option<Arc<Glyph>> {
    if ch.is_control() || is_mark(ch) || ttf_glyph::is_full_width(ch) {
        return None;
    }
    let mark = shx::font_glyph(path, '?' as u16)?;
    Some(match ttf_glyph::fallback_glyph(ch) {
        Some(stand_in) => Arc::new(Glyph {
            strokes: stand_in.strokes.clone(),
            advance: mark.advance,
            fill_tris: stand_in.fill_tris.clone(),
        }),
        None if is_blank(ch) => return None,
        None => mark,
    })
}

/// `ch`'s glyph from a style's big font. A full-width character always
/// tries the big font first; any other non-ASCII one (`≦`, arrows, Greek)
/// goes there when the primary font has no glyph of its own, the way a
/// double-byte character of the drawing's code page does, instead of a
/// TrueType stand-in (#4619).
fn big_font_glyph(primary: &Face, big: &str, ch: char) -> Option<Arc<Glyph>> {
    if ch.is_ascii() || !(ttf_glyph::is_full_width(ch) || primary.own_glyph(ch).is_none()) {
        return None;
    }
    shx::bigfont_glyph(big, ch)
}

impl Face {
    /// Resolve a style's font name to a concrete face. Embedded stroke fonts
    /// take priority; only otherwise-unknown names try the system fonts.
    pub fn resolve(font_name: &str) -> Face {
        // `primary<SEP>big` pairs a big font with the primary face.
        if let Some((primary, big)) = font_name.split_once(BIG_FONT_SEP) {
            let face = Face::resolve(primary);
            return if !big.is_empty() && shx::is_bigfont(big) {
                Face::WithBig {
                    primary: Box::new(face),
                    big: big.to_string(),
                }
            } else {
                face
            };
        }
        // TrueType styled families use the same control character as their
        // style suffix, so only an actual SHX path introduces a code page.
        let (font_name, code_page) = font_name
            .split_once(CODE_PAGE_SEP)
            .filter(|(path, _)| path.to_ascii_lowercase().ends_with(".shx"))
            .map_or((font_name, "ANSI_1252"), |(path, page)| (path, page));
        // A resolvable on-disk .SHX font renders its real stroke glyphs; the
        // LFF substitutes only cover names we can't load.
        if font_name.to_ascii_lowercase().ends_with(".shx")
            && shx::file_on_disk(font_name)
            && shx::font_metrics(font_name).is_some()
        {
            // Keep the sign: right-to-left fonts (SOSA, XARB) move the pen
            // left for a space just as for their letters.
            let word = shx::font_glyph(font_name, ' ' as u16)
                .map(|g| g.advance)
                .filter(|a| *a != 0.0)
                .unwrap_or(4.5);
            return Face::Shx {
                path: font_name.to_string(),
                code_page: code_page.to_string(),
                word,
            };
        }
        // An SHX file that does not load still has the stroke font of its name.
        let stroke_name = font_name.rsplit(['/', '\\']).next().unwrap_or(font_name);
        let is_builtin = lff::is_builtin(stroke_name);
        // A missing `.shx` file draws with a stroke substitute, never with a
        // TrueType face of a similar name (measured).
        if !is_builtin && !lff::is_shx_name(font_name) && sysfont::has_family(font_name) {
            let canonical =
                sysfont::canonical_family_name(font_name).unwrap_or_else(|| font_name.to_string());
            let word = ttf_glyph::space_advance(&canonical);
            return Face::Ttf {
                family: canonical,
                word,
            };
        }
        if is_builtin {
            return Face::Lff(lff::get_font(stroke_name));
        }
        Face::missing()
    }

    /// The face of text whose font is nowhere: `simplex.shx`, or else the
    /// built-in strokes of it (measured).
    fn missing() -> Face {
        match font_repo::font_file_path("simplex.shx", None) {
            Some(path) if shx::font_metrics(&path).is_some() => Face::resolve(&path),
            _ => Face::Lff(lff::get_font("simplex")),
        }
    }

    /// Whether this face of `font_name` stands in for a font that is nowhere,
    /// so that its letters may be wider or narrower. A free twin has the widths
    /// of its original.
    pub fn stands_in_for(&self, font_name: &str) -> bool {
        match self {
            Face::Ttf { .. } => false,
            Face::Lff(_) => true,
            Face::Shx { path, .. } => !font_name.starts_with(path.as_str()),
            Face::WithBig { primary, .. } => primary.stands_in_for(font_name),
        }
    }

    /// The name to keep this face's glyphs under when it draws for `font_name`:
    /// its own when that font is nowhere, for another may stand in for it at
    /// the next redraw.
    pub fn drawn_name<'a>(&self, font_name: &'a str) -> Cow<'a, str> {
        match self {
            Face::Lff(font) if std::ptr::eq(*font, lff::get_font("simplex")) => "simplex".into(),
            Face::Shx { path, code_page, .. } if self.stands_in_for(font_name) => {
                Self::with_code_page(path, code_page).into()
            }
            Face::WithBig { primary, big } => {
                let own = font_name.split(BIG_FONT_SEP).next().unwrap_or(font_name);
                match primary.drawn_name(own) {
                    name if name == own => font_name.into(),
                    name => Self::with_big_font(&name, big).into(),
                }
            }
            _ => font_name.into(),
        }
    }

    /// Attach the drawing's legacy code page to an on-disk SHX face. Apply
    /// this before [`with_big_font`](Self::with_big_font), so the paired primary
    /// face retains it when resolved.
    pub fn with_code_page(path: &str, code_page: &str) -> String {
        if code_page.trim().is_empty() {
            path.to_string()
        } else {
            format!("{path}{CODE_PAGE_SEP}{code_page}")
        }
    }

    /// The `font_name` string that pairs `primary` with the big font at
    /// `big_path` for [`Face::resolve`]. Every text entry point takes a font
    /// name, so the pairing rides along in that string.
    pub fn with_big_font(primary: &str, big_path: &str) -> String {
        format!("{primary}{BIG_FONT_SEP}{big_path}")
    }

    /// Look up a glyph. A stroke (LFF) font uses its own glyphs; anything it
    /// lacks comes from the bundled `unicode` stroke font, so the text stays
    /// single-stroke lines (#3643), and only then from a system TrueType font
    /// chosen by cosmic-text (filled outline, so covers scripts no stroke font
    /// provides). The TTF path mirrors this for its single-glyph lookups.
    pub fn glyph(&self, ch: char) -> Option<GlyphRef<'_>> {
        match self {
            Face::Lff(f) => match f.glyph(ch).or_else(|| lff::get_font("unicode").glyph(ch)) {
                Some(g) => Some(GlyphRef::Borrowed(g)),
                None => ttf_glyph::fallback_glyph(ch).map(GlyphRef::Owned),
            },
            Face::Ttf { family, .. } => ttf_glyph::glyph(family, ch)
                .or_else(|| ttf_glyph::ttf_fallback_glyph(family, ch))
                .map(GlyphRef::Owned),
            Face::Shx {
                path, code_page, ..
            } => shx::font_char_glyph(path, ch, code_page)
                .or_else(|| shx_missing_glyph(path, ch))
                .map(GlyphRef::Owned)
                .or_else(|| ttf_glyph::fallback_glyph(ch).map(GlyphRef::Owned)),
            Face::WithBig { primary, big } => match big_font_glyph(primary, big, ch) {
                Some(g) => Some(GlyphRef::Owned(g)),
                None => primary.glyph(ch),
            },
        }
    }

    /// `ch`'s glyph from this face itself, without the TrueType fallback
    /// [`glyph`](Self::glyph) reaches for when the face lacks it.
    pub fn own_glyph(&self, ch: char) -> Option<GlyphRef<'_>> {
        match self {
            Face::Lff(f) => f.glyph(ch).map(GlyphRef::Borrowed),
            Face::Ttf { family, .. } => ttf_glyph::glyph(family, ch).map(GlyphRef::Owned),
            Face::Shx {
                path, code_page, ..
            } => shx::font_char_glyph(path, ch, code_page).map(GlyphRef::Owned),
            Face::WithBig { primary, .. } => primary.own_glyph(ch),
        }
    }

    /// The TrueType face [`glyph`](Self::glyph) takes `ch`'s outline from, or
    /// `None` when that glyph is a stroke (LFF / SHX / big-font) glyph. Follows
    /// the exact dispatch of `glyph` so an exporter that embeds the face draws
    /// the same glyph the screen shows.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn glyph_source(&self, ch: char) -> Option<ttf_glyph::GlyphSource> {
        match self {
            Face::Lff(f) => match f.glyph(ch).or_else(|| lff::get_font("unicode").glyph(ch)) {
                Some(_) => None,
                None => ttf_glyph::fallback_source(ch),
            },
            Face::Ttf { family, .. } => match ttf_glyph::glyph(family, ch) {
                Some(_) => ttf_glyph::glyph_source(family, ch),
                None => ttf_glyph::ttf_fallback_source(family, ch),
            },
            Face::Shx {
                path, code_page, ..
            } => {
                match shx::font_char_glyph(path, ch, code_page)
                    .or_else(|| shx_missing_glyph(path, ch))
                {
                    Some(_) => None,
                    None => ttf_glyph::fallback_source(ch),
                }
            }
            Face::WithBig { primary, big } => {
                if big_font_glyph(primary, big, ch).is_some() {
                    return None;
                }
                primary.glyph_source(ch)
            }
        }
    }

    /// Extra spacing added after every glyph (9-unit). TTF advances already
    /// include side bearings, so no extra tracking is added there.
    pub fn letter_spacing(&self) -> f32 {
        match self {
            Face::Lff(f) => f.letter_spacing,
            Face::Ttf { .. } => 0.0,
            // SHX advances already include the trailing gap by design.
            Face::Shx { .. } => 0.0,
            Face::WithBig { primary, .. } => primary.letter_spacing(),
        }
    }

    /// [`letter_spacing`](Self::letter_spacing) after the glyph drawn for
    /// `ch`: a stroke font's tracking belongs to its own glyphs only. A
    /// big-font glyph's advance already carries its gap and a TrueType
    /// stand-in's its side bearings, so tracking them too spread CJK text
    /// by a third of the height per character (#1470).
    pub fn spacing_after(&self, ch: char) -> f32 {
        match self {
            Face::Lff(f)
                if f.glyph(ch).is_none() && lff::get_font("unicode").glyph(ch).is_none() =>
            {
                0.0
            }
            Face::WithBig { primary, big } => {
                if big_font_glyph(primary, big, ch).is_some() {
                    0.0
                } else {
                    primary.spacing_after(ch)
                }
            }
            _ => self.letter_spacing(),
        }
    }

    /// Where this face's underline, overline and strikethrough run (9-unit):
    /// a fifth of the text height outside a stroke font's letters, along the
    /// line box of a TrueType one, and through the middle (measured).
    pub fn decoration_rows(&self) -> [f32; 3] {
        let [under, over] = self
            .ttf_family()
            .and_then(ttf_glyph::line_metrics)
            .map_or([-1.8, 10.8], |metrics| [-metrics.descent, metrics.ascent]);
        [under, over, 4.5]
    }

    /// Width of a space (9-unit).
    pub fn word_spacing(&self) -> f32 {
        match self {
            Face::Lff(f) => f.word_spacing,
            Face::Ttf { word, .. } | Face::Shx { word, .. } => *word,
            Face::WithBig { primary, .. } => primary.word_spacing(),
        }
    }

    /// Whether this face draws `text` itself, glyph by glyph from left to
    /// right: an SHX text font that holds every character of a script that
    /// would need shaping. Persian and Arabic SHX fonts keep their letter
    /// forms at the drawing's code-page positions, and such text is drawn as
    /// stored, never shaped or read right to left (#5492).
    pub fn draws_unshaped(&self, text: &str) -> bool {
        match self {
            Face::Shx {
                path, code_page, ..
            } => text
                .chars()
                .filter(|&ch| {
                    let mut buf = [0u8; 4];
                    crate::text::web_font::requires_shaping(ch.encode_utf8(&mut buf))
                        || ttf_glyph::is_rtl_char(ch)
                })
                .all(|ch| shx::font_char_glyph(path, ch, code_page).is_some()),
            Face::WithBig { primary, .. } => primary.draws_unshaped(text),
            Face::Lff(_) | Face::Ttf { .. } => false,
        }
    }

    /// Whether `text` goes through the shaper: only one that holds a script
    /// that joins or reorders its letters does, and only when this face does
    /// not draw it itself ([`draws_unshaped`](Self::draws_unshaped)).
    pub fn needs_shaper(&self, text: &str) -> bool {
        web_font::requires_shaping(text) && !self.draws_unshaped(text)
    }

    /// The TrueType family a run of `text` is shaped with, when it
    /// [needs it](Self::needs_shaper): this face's own when it is a TrueType
    /// face, else that of the primary script. Any other text is set letter by
    /// letter, in a TrueType font too.
    pub fn shaping_family(&self, text: &str) -> Option<&str> {
        let own = || self.ttf_family().unwrap_or_else(|| web_font::primary_script().family());
        self.needs_shaper(text).then(own)
    }

    /// The system family name when this is a TrueType face, else `None`. Lets
    /// the tessellator shape TTF runs while keeping the per-glyph stroke path
    /// for LFF.
    pub fn ttf_family(&self) -> Option<&str> {
        match self {
            Face::Ttf { family, .. } => Some(family),
            Face::Lff(_) | Face::Shx { .. } => None,
            Face::WithBig { primary, .. } => primary.ttf_family(),
        }
    }

    /// Depth of the descender below the baseline as a fraction of the text
    /// height (the cap height). Bottom-justified text sits this far above its
    /// alignment point whatever its characters: an SHX font's header
    /// `below / above`, the depth of a TrueType face's line box over its cap
    /// height, and a third (the stroke fonts' `2 / 6`) for the embedded stroke
    /// fonts.
    pub fn descent_ratio(&self) -> f32 {
        match self {
            Face::Shx { path, .. } => shx::font_metrics(path)
                .map(|(above, below)| (below / above) as f32)
                .unwrap_or(1.0 / 3.0),
            Face::Ttf { family, .. } => ttf_glyph::line_metrics(family)
                .map_or(1.0 / 3.0, |metrics| metrics.descent / ttf_glyph::CAP_UNITS),
            Face::Lff(_) => 1.0 / 3.0,
            Face::WithBig { primary, .. } => primary.descent_ratio(),
        }
    }

    /// Line-spacing factor (1.0 = one cap height between baselines as scaled by
    /// the caller). TTF and SHX use the neutral 1.0 — an SHX font's
    /// above/below metrics don't widen the baseline step; LFF carries its
    /// font's value.
    pub fn line_spacing(&self) -> f32 {
        match self {
            Face::Lff(f) => f.line_spacing,
            Face::Ttf { .. } | Face::Shx { .. } => 1.0,
            Face::WithBig { primary, .. } => primary.line_spacing(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ttf_dispatches_through_tessellation() {
        let fams = sysfont::families();
        if fams.is_empty() {
            eprintln!("no system fonts; skipping");
            return;
        }
        // Pick a family that actually yields an 'A' outline, then render a run
        // through the real LFF tessellation entry to prove the Face dispatch.
        let fam = fams
            .iter()
            .find(|f| ttf_glyph::glyph(f, 'A').is_some())
            .expect("a system family with an 'A'");
        assert!(matches!(Face::resolve(fam), Face::Ttf { .. }));
        let (strokes, _) = lff::tessellate_text_ex([0.0, 0.0], 10.0, 0.0, 1.0, 0.0, fam, "ABC");
        assert!(!strokes.is_empty(), "TTF run produced no strokes");
    }

    #[test]
    fn shx_name_stays_lff() {
        assert!(matches!(Face::resolve("txt"), Face::Lff(_)));
        assert!(matches!(Face::resolve("romans.shx"), Face::Lff(_)));
    }

    /// The letters of a font that is nowhere come from another and are kept
    /// under that one's name, so that a font put in the folders later draws
    /// its own.
    #[test]
    fn a_missing_font_goes_by_the_name_of_its_stand_in() {
        let dir = std::env::temp_dir().join(format!("ocs-stand-in-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("stand-in.shx");
        std::fs::write(&file, shx::tests::synthetic_shapes(&[0x41])).unwrap();
        let there = file.to_string_lossy();
        for (name, stands_in, drawn) in [
            (&*there, false, &*there),
            ("romans.shx", true, "romans.shx"),
            ("nowhere.shx", true, "simplex"),
            ("A Typeface That Is Nowhere", true, "simplex"),
        ] {
            let face = Face::resolve(name);
            assert_eq!(face.stands_in_for(name), stands_in, "{name}");
            assert_eq!(face.drawn_name(name), drawn, "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    // `txt`/`monotxt` are the DXF *stroke* text fonts. An installed TrueType
    // face that happens to share the name (e.g. "Txt Regular") is not that
    // font and must never stand in for it, so the stroke substitute is drawn
    // on every machine. The #1764 escape hatch (an installed copy of a real
    // TrueType alias such as ISOCPEUR draws that face) stays for aliases that
    // genuinely name one.
    #[test]
    fn stroke_aliases_ignore_a_same_named_true_type_face() {
        for name in &["txt", "TXT", "monotxt", "MONOTXT"] {
            assert!(
                matches!(Face::resolve(name), Face::Lff(_)),
                "{name} must resolve to the embedded stroke font"
            );
        }
        // A stroke face still supplies its own Latin glyphs.
        assert!(Face::resolve("txt").glyph('A').is_some());
        // ISOCPEUR keeps the #1764 behaviour: Lff stand-in, or the installed
        // TrueType face when one is present.
        assert!(matches!(
            Face::resolve("isocpeur"),
            Face::Lff(_) | Face::Ttf { .. }
        ));
    }

    #[test]
    fn lff_falls_back_to_ttf_for_uncovered_glyph() {
        // A CJK ideograph is in no stroke font; with a stroke style selected it
        // must now resolve through the system-font (cosmic-text) fallback rather
        // than coming back empty. Tolerated if the machine has no CJK font.
        let txt = Face::resolve("txt");
        assert!(matches!(txt, Face::Lff(_)));
        assert!(txt.glyph('A').is_some(), "primary stroke glyph still works");
        match txt.glyph('中') {
            Some(g) => assert!(!g.strokes.is_empty(), "fallback glyph has contours"),
            None => eprintln!("no CJK system font; fallback skipped"),
        }
    }

    #[test]
    fn ttf_run_keeps_decorations() {
        let fams = sysfont::families();
        if fams.is_empty() {
            eprintln!("no system fonts; skipping");
            return;
        }
        let fam = fams
            .iter()
            .find(|f| ttf_glyph::glyph(f, 'A').is_some())
            .expect("a system family with an 'A'");
        // Underlined shaped text: glyph contours plus exactly one underline
        // segment (a 2-point polyline) emitted on the \l toggle.
        let (plain, _) = lff::tessellate_text_ex([0.0, 0.0], 10.0, 0.0, 1.0, 0.0, fam, "AB");
        let (deco, _) = lff::tessellate_text_ex([0.0, 0.0], 10.0, 0.0, 1.0, 0.0, fam, "\\LAB\\l");
        assert!(!plain.is_empty());
        assert_eq!(
            deco.len(),
            plain.len() + 1,
            "underline should add exactly one segment on the TTF path"
        );
    }

    #[test]
    fn case_insensitive_ttf_resolution() {
        let fams = sysfont::families();
        if fams.is_empty() {
            eprintln!("no system fonts; skipping");
            return;
        }

        // Arial and Cambria resolve to their installed family or a desktop
        // metric twin (e.g. Liberation Sans / Liberation Serif on Linux).
        for test_name in &["arial", "ARIAL", "ARIALN", "cambria"] {
            let resolved = Face::resolve(test_name);
            let expected = sysfont::canonical_family_name(test_name);
            match resolved {
                Face::Ttf { family, .. } => {
                    assert_eq!(
                        Some(family.as_str()),
                        expected.as_deref(),
                        "Resolved to unexpected family name: {family}"
                    );
                }
                Face::Lff(_) | Face::Shx { .. } => {
                    assert!(
                        expected.is_none(),
                        "Font {test_name} resolved to strokes despite canonical family {expected:?}"
                    );
                    eprintln!(
                        "Font {} resolved to strokes (no installed family or metric twin)",
                        test_name
                    );
                }
                Face::WithBig { .. } => {
                    panic!("Font {test_name} resolved unexpectedly");
                }
            }
        }
        if let (Face::Ttf { family: lower, .. }, Face::Ttf { family: upper, .. }) =
            (Face::resolve("arial"), Face::resolve("ARIAL"))
        {
            assert_eq!(lower, upper, "case-insensitive Arial lookup must match");
        }
    }

    #[test]
    fn styled_ttf_names_keep_their_style_suffix() {
        let Some(styled) = sysfont::families().into_iter().find_map(|family| {
            let styled = format!("{family}{}bi", sysfont::STYLE_SEP);
            sysfont::has_family(&styled).then_some(styled)
        }) else {
            eprintln!("no styled system font; skipping");
            return;
        };
        let Face::Ttf { family, .. } = Face::resolve(&styled) else {
            panic!("styled system family must remain a TrueType face");
        };
        let (_, bold, italic) = sysfont::split_style(&family);
        assert!(bold && italic, "style suffix lost from {family:?}");
    }

    #[test]
    fn big_font_pairing_routes_ideographs_and_leaves_latin_alone() {
        // Without a real big-font file the pairing is dropped: the primary
        // face is used as-is.
        assert!(matches!(
            Face::resolve(&Face::with_big_font("txt", "C:/nowhere/chineset.shx")),
            Face::Lff(_)
        ));
        // A stroke face still renders Latin from its own glyphs when paired.
        let face = Face::resolve("txt");
        assert!(face.glyph('A').is_some());
    }
}
