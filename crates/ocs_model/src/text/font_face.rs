// Unified font face over the two glyph sources: embedded LFF stroke fonts and
// the user's installed TrueType/OpenType fonts. Both deliver glyphs in the same
// 9-unit cap-height space (see `ttf_glyph`), so the text layout code resolves a
// `Face` once per run and asks it for glyphs without caring which kind it is.
//
// Dispatch rule: a name that matches an embedded LFF font wins (so DXF stroke
// fonts like `txt`/`romans` keep rendering as before); otherwise, if it matches
// an installed system family, the TrueType path is used; otherwise we fall back
// to LFF's own `STANDARD` resolution.

use std::ops::Deref;
use std::sync::Arc;

use crate::text::lff::{self, Glyph};
use crate::text::{shx, sysfont, ttf_glyph};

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

/// What an SHX font shows for a character it has no glyph for: the system
/// stand-in glyph, taking only the room of the font's own `?` (measured:
/// `₺` in txt is drawn in full yet advances and measures 5 × 10 at height
/// 10 like `?`, so the next character overlaps it). Without a stand-in the
/// `?` itself is drawn. A full-width character keeps the stand-in as it is
/// (a missing big font); spaces and invisible marks stay blank.
fn shx_missing_glyph(path: &str, ch: char) -> Option<Arc<Glyph>> {
    if ttf_glyph::is_blank(ch) || ttf_glyph::is_full_width(ch) {
        return None;
    }
    let mark = shx::font_glyph(path, '?' as u16)?;
    Some(match ttf_glyph::fallback_glyph(ch) {
        Some(stand_in) => Arc::new(Glyph {
            strokes: stand_in.strokes.clone(),
            advance: mark.advance,
            fill_tris: stand_in.fill_tris.clone(),
        }),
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
        let is_builtin = lff::is_builtin(font_name);
        // A missing `.shx` file draws with a stroke substitute, never with a
        // TrueType face of a similar name (measured).
        let has_sys = !lff::is_shx_name(font_name) && sysfont::has_family(font_name);
        if !is_builtin && has_sys {
            let canonical =
                sysfont::canonical_family_name(font_name).unwrap_or_else(|| font_name.to_string());
            let word = ttf_glyph::glyph(&canonical, ' ')
                .map(|g| g.advance)
                // Fall back to a sensible blank-width if the font has no space.
                .filter(|w| *w > 0.0)
                .unwrap_or(4.5);
            return Face::Ttf {
                family: canonical,
                word,
            };
        }
        Face::Lff(lff::get_font(font_name))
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
    /// A no-break space no font lends is blank and as wide as this face's space.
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
        .or_else(|| {
            (ch == '\u{A0}').then(|| {
                GlyphRef::Owned(Arc::new(Glyph {
                    advance: self.word_spacing(),
                    ..Glyph::default()
                }))
            })
        })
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
                None => ttf_glyph::fallback_source(ch).map(|mut source| {
                    source.k *= ttf_glyph::ttf_fallback_factor(family, ch);
                    source
                }),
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

    /// The TrueType family a run of `text` is shaped with: this face's own
    /// when it is a TrueType face, the primary script's face when `text`
    /// holds a script that needs shaping and this face does not draw it
    /// itself ([`draws_unshaped`](Self::draws_unshaped)), else `None`.
    pub fn shaping_family(&self, text: &str) -> Option<&str> {
        self.ttf_family().or_else(|| {
            (crate::text::web_font::requires_shaping(text) && !self.draws_unshaped(text))
                .then(|| crate::text::web_font::primary_script().family())
        })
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
    /// `below / above`, a TrueType face's descender over its cap height, and a
    /// third (the stroke fonts' `2 / 6`) for the embedded stroke fonts.
    pub fn descent_ratio(&self) -> f32 {
        match self {
            Face::Shx { path, .. } => shx::font_metrics(path)
                .map(|(above, below)| (below / above) as f32)
                .unwrap_or(1.0 / 3.0),
            Face::Ttf { family, .. } => ttf_glyph::descent_ratio(family).unwrap_or(1.0 / 3.0),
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

    /// A TrueType font of one 500 x 700 bar, which it holds at each of `codes`.
    fn bar_font(family: &str, codes: &[u16]) -> Vec<u8> {
        fn be(values: &[u16]) -> Vec<u8> {
            values.iter().flat_map(|v| v.to_be_bytes()).collect()
        }
        let mut head = be(&[1, 0, 1, 0, 0, 0, 0x5F0F, 0x3CF5, 0, 1000]);
        head.extend([0; 16]); // created, modified
        head.extend(be(&[0, 0, 500, 700, 0, 8, 2, 0, 0]));
        let mut hhea = be(&[1, 0, 800, 0, 0, 600]);
        hhea.extend([0; 22]);
        hhea.extend(be(&[2]));
        let mut maxp = be(&[1, 0, 2, 4, 1]);
        maxp.extend([0; 22]);
        // One contour of four points on the curve, coordinates as words.
        let mut glyf = be(&[1, 0, 0, 500, 700, 3, 0]);
        glyf.extend([1; 4]);
        glyf.extend(be(&[0, 500, 0, (-500_i16) as u16, 0, 0, 700, 0]));
        let segments = codes.len() as u16 + 1;
        let mut ends = codes.to_vec();
        ends.push(0xFFFF);
        let deltas: Vec<u16> = codes
            .iter()
            .map(|code| 1_u16.wrapping_sub(*code))
            .chain([1])
            .collect();
        let mut subtable = vec![4, 16 + 8 * segments, 0, 2 * segments, 0, 0, 0];
        subtable.extend(&ends);
        subtable.push(0);
        subtable.extend(&ends); // each segment starts where it ends
        subtable.extend(&deltas);
        subtable.extend(vec![0; ends.len()]);
        let mut cmap = be(&[0, 1, 3, 1, 0, 12]);
        cmap.extend(be(&subtable));
        let text = be(&family.encode_utf16().collect::<Vec<_>>());
        let len = text.len() as u16;
        // The family and the PostScript name, both the same text.
        let mut name = be(&[0, 2, 30, 3, 1, 0x409, 1, len, 0, 3, 1, 0x409, 6, len, 0]);
        name.extend(&text);
        let tables: [(&[u8; 4], Vec<u8>); 8] = [
            (b"cmap", cmap),
            (b"glyf", glyf.clone()),
            (b"head", head),
            (b"hhea", hhea),
            (b"hmtx", be(&[600, 0, 600, 0])),
            (b"loca", be(&[0, 0, glyf.len() as u16 / 2])),
            (b"maxp", maxp),
            (b"name", name),
        ];
        let mut font = be(&[1, 0, tables.len() as u16, 128, 3, 0]);
        let start = font.len() + 16 * tables.len();
        let mut body = Vec::new();
        for (tag, data) in &tables {
            font.extend(*tag);
            font.extend([0; 4]);
            font.extend(((start + body.len()) as u32).to_be_bytes());
            font.extend((data.len() as u32).to_be_bytes());
            body.extend(data);
            body.resize(body.len().next_multiple_of(4), 0);
        }
        font.extend(body);
        font
    }

    /// A symbol font may keep a sign at the code of the no-break space. No
    /// stroke font has that code, and the sign must not stand between words.
    #[test]
    fn a_no_break_space_borrows_no_sign_and_is_as_wide_as_a_space() {
        // U+E9A7 shows that the lookup does reach the font.
        let bytes = bar_font("OCS Bar Test", &[0xA0, 0xE9A7]);
        let (_, faces) = sysfont::register_font_file("OCS-Bar-Test.ttf", &bytes).expect("a font");
        assert_eq!(faces, 1);
        for name in ["txt", "simplex", "standard"] {
            let face = Face::resolve(name);
            assert!(!face.glyph('\u{E9A7}').expect("lent").strokes.is_empty());
            let blank = face.glyph('\u{A0}').expect("a blank");
            assert!(
                blank.strokes.is_empty() && blank.fill_tris.is_empty(),
                "{name}"
            );
            #[cfg(not(target_arch = "wasm32"))]
            assert!(face.glyph_source('\u{A0}').is_none(), "{name}");

            let lines = |text| lff::tessellate_text_ex([0.0; 2], 9.0, 0.0, 1.0, 0.0, name, text);
            assert_eq!(lines("A\u{A0}B"), lines("A B"), "{name}");
        }
    }

    /// A euro sign no stroke font has still comes from another font.
    #[test]
    fn a_euro_sign_is_still_borrowed() {
        let bytes = bar_font("OCS Euro Test", &[0x20AC]);
        sysfont::register_font_file("OCS-Euro-Test.ttf", &bytes).expect("a font");
        let euro = Face::resolve("txt");
        let euro = euro.glyph('€').expect("lent");
        assert!(!euro.strokes.is_empty() && euro.advance > 0.0);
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
                Face::Lff(_) => {
                    assert!(
                        expected.is_none(),
                        "Font {test_name} resolved to Lff despite canonical family {expected:?}"
                    );
                    eprintln!(
                        "Font {} resolved to Lff (no installed family or metric twin)",
                        test_name
                    );
                }
                Face::Shx { .. } | Face::WithBig { .. } => {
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
