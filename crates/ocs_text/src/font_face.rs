// Unified font face over the two glyph sources: embedded LFF stroke fonts and
// the user's installed TrueType/OpenType fonts. Both deliver glyphs in the same
// 9-unit cap-height space (see `ttf_glyph`), so the text layout code resolves a
// `Face` once per run and asks it for glyphs without caring which kind it is.
//
// Dispatch rule: a name that matches an embedded LFF font wins (so DXF stroke
// fonts like `txt`/`romans` keep rendering as before); otherwise, if it matches
// an installed system family, the TrueType path is used; otherwise a font like
// it draws, or `simplex.shx`, with each letter in the room it has in the missing
// font (see `known_fonts`). `font_name` tells which name a drawing means.

use std::borrow::Cow;
use std::ops::Deref;
use std::sync::{Arc, Mutex, OnceLock};

use rustc_hash::FxHashMap;

use crate::known_fonts::{self, KnownFont};
use crate::lff::{self, Glyph};
use crate::ttf_glyph::Borrower;
use crate::{font_repo, shx, sysfont, ttf_glyph, web_font};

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
        /// Space advance (9-unit): the big font's own, where it has one
        /// (measured).
        word: f32,
    },
    /// A font this computer does not have, in the letters of another one.
    Fitted(Arc<Fitted>),
}

/// The letters of `drawn` in place of those of a `font` that is not here: each
/// takes the room it has in that one, so that lines keep their length.
pub struct Fitted {
    name: String,
    font: KnownFont,
    drawn: Face,
    /// The scale most of its letters take, for outlines.
    usual: Option<f32>,
    /// It asks for an italic, and strokes draw for it.
    leans: bool,
    glyphs: Mutex<FxHashMap<char, Option<Arc<Glyph>>>>,
}

/// The stroke font of text whose own is nowhere.
const PLAIN: &str = "simplex.shx";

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
fn shx_missing_glyph(path: &str, ch: char, borrower: Borrower) -> Option<Arc<Glyph>> {
    if ch.is_control() || is_mark(ch) || ttf_glyph::is_full_width(ch) {
        return None;
    }
    let mark = shx::font_glyph(path, '?' as u16)?;
    Some(match ttf_glyph::fallback_glyph(ch, borrower) {
        Some(stand_in) => Arc::new(Glyph {
            strokes: stand_in.strokes.clone(),
            advance: mark.advance,
            fill_tris: stand_in.fill_tris.clone(),
            extent: mark.extent.clone(),
        }),
        None if is_blank(ch) => return None,
        None => mark,
    })
}

/// `ch`'s glyph from a style's big font. Every character but the ASCII ones
/// tries the big font first, the way a double-byte character of the drawing's
/// code page does (#4619), whatever glyph the primary font has for it: `§`, `÷`,
/// `≤` and Cyrillic too. The `%%d`, `%%p` and `%%c` signs are the primary font's
/// (measured).
fn big_font_glyph(primary: &Face, big: &str, ch: char) -> Option<Arc<Glyph>> {
    if ch.is_ascii() || (matches!(ch, '°' | '±' | '∅') && primary.own_glyph(ch).is_some()) {
        return None;
    }
    shx::bigfont_glyph(big, ch)
}

/// Whether text in `font` shows `ch` in its strokes or in those of `unicode`.
fn draws_in_strokes(font: &lff::Font, ch: char, borrower: Borrower) -> bool {
    let in_a_typeface =
        || font.leaves_to_typeface(ch) && ttf_glyph::fallback_glyph(ch, borrower).is_some();
    font.drawn(ch).is_some() && !in_a_typeface()
}

/// Those in use, by the name of the font.
fn fitted_faces() -> &'static Mutex<FxHashMap<String, Arc<Fitted>>> {
    static FACES: OnceLock<Mutex<FxHashMap<String, Arc<Fitted>>>> = OnceLock::new();
    FACES.get_or_init(Default::default)
}

/// Forgets what draws for the fonts that are not here, for others may have
/// come.
pub fn clear_fitted_faces() {
    fitted_faces().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Typefaces whose lines are as thin as strokes.
const THIN: &[&str] = &["CityBlueprint", "CountryBlueprint", "TechnicLite"];

/// Whether the name of a typeface tells of heavy letters: Arial Black,
/// TechnicBold, Swis721 BlkCn BT.
fn is_heavy(name: &str) -> bool {
    name.to_lowercase().split(' ').any(|word| {
        matches!(word, "black" | "demi" | "heavy" | "impact")
            || word.ends_with("bold")
            || word.starts_with("blk")
    })
}

/// The scale that most letters of `drawn` take in the room of `font`; `None`
/// for strokes, whose pen does not scale.
fn usual_scale(drawn: &Face, font: KnownFont) -> Option<f32> {
    let letters = "HOno".chars().filter(|_| drawn.is_typeface());
    let scale = |ch| Some(font.fit(ch, &*drawn.glyph(ch)?, None)?.scale);
    let mut scales: Vec<f32> = letters.filter_map(scale).collect();
    scales.sort_by(f32::total_cmp);
    scales.get(scales.len() / 2).copied()
}

impl Fitted {
    fn new(name: &str, font: KnownFont, drawn: Face, italic: bool) -> Self {
        Self {
            name: name.to_string(),
            font,
            usual: usual_scale(&drawn, font),
            leans: italic && !drawn.is_typeface(),
            drawn,
            glyphs: Mutex::default(),
        }
    }

    /// The face the letters come from.
    pub fn drawn(&self) -> &Face {
        &self.drawn
    }

    fn glyph(&self, ch: char) -> Option<Arc<Glyph>> {
        let glyphs = || self.glyphs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = glyphs().get(&ch) {
            return hit.clone();
        }
        let glyph = self.drawn.glyph(ch).map(|glyph| {
            let own = glyph.advance + self.drawn.spacing_after(ch);
            // The room is that of a leaning letter, or else of the upright one
            // that leans.
            let leans_first = self.leans && self.font.is_italic;
            let glyph = if leans_first { ttf_glyph::leaning(&glyph) } else { glyph.clone() };
            let fitted = match self.font.fit(ch, &glyph, self.usual) {
                Some(fit) => fit.place(&glyph),
                None => Glyph { advance: own, ..glyph },
            };
            let leans_then = self.leans && !leans_first;
            let fitted = if leans_then { ttf_glyph::leaning(&fitted) } else { fitted };
            Arc::new(fitted)
        });
        glyphs().insert(ch, glyph.clone());
        glyph
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn glyph_source(&self, ch: char) -> Option<ttf_glyph::GlyphSource> {
        let source = self.drawn.glyph_source(ch).filter(|_| !self.leans)?;
        Some(match self.font.fit(ch, &*self.drawn.glyph(ch)?, self.usual) {
            Some(fit) => source.along([fit.scale, fit.shift]),
            None => source,
        })
    }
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
                    word: shx::font_glyph(big, ' ' as u16)
                        .map_or(face.word_spacing(), |blank| blank.advance),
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
        let name = font_name.rsplit(['/', '\\']).next().unwrap_or(font_name);
        if lff::is_builtin(name) {
            return Face::Lff(lff::get_font(name));
        }
        // A missing `.shx` file draws with a stroke substitute, never with a
        // TrueType face of a similar name (measured).
        if !lff::is_shx_name(name) && !sysfont::is_look_alike(font_name) {
            if let Some(family) = sysfont::canonical_family_name(font_name) {
                return Face::of_family(family);
            }
        }
        Face::stand_in(name)
    }

    fn of_family(family: String) -> Face {
        let word = ttf_glyph::space_advance(&family);
        Face::Ttf { family, word }
    }

    /// The face of text in a font `name` that is not here: a typeface like it, or
    /// the built-in strokes of its name, or else `simplex` (measured). Where the
    /// room of its letters is known they take it. The name of a font file means the
    /// face it is of: `arialbd` a bold one.
    fn stand_in(name: &str) -> Face {
        let faces = || fitted_faces().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(face) = faces().get(name) {
            return Face::Fitted(face.clone());
        }
        if let Some(typeface) = known_fonts::typeface_of(name) {
            let face = Face::stand_in(&typeface);
            if let Face::Fitted(face) = &face {
                faces().insert(name.to_string(), face.clone());
            }
            return face;
        }
        let font = known_fonts::find(name);
        let (base, bold, italic) = sysfont::split_style(name);
        let plain = || sysfont::plain_family().filter(|_| font.is_some_and(|font| font.is_typeface));
        let is_thin = THIN.iter().any(|name| name.eq_ignore_ascii_case(base));
        let strokes = if is_thin { "simplex" } else { base };
        let drawn = if lff::is_builtin(strokes) {
            Face::Lff(lff::get_font(strokes))
        } else if lff::is_shx_name(name) {
            Face::missing()
        } else {
            let bold = bold || is_heavy(base);
            let family = sysfont::canonical_family_name(base).or_else(plain);
            family.map_or_else(Face::missing, |family| {
                Face::of_family(sysfont::styled_family(&family, bold, italic).unwrap_or(family))
            })
        };
        let Some(font) = font else {
            return drawn;
        };
        let face = Arc::new(Fitted::new(name, font, drawn, italic));
        faces().insert(name.to_string(), face.clone());
        Face::Fitted(face)
    }

    /// The face of text whose font is nowhere: `simplex.shx`, or else the
    /// built-in strokes of it (measured).
    fn missing() -> Face {
        match font_repo::font_file_path(PLAIN, None) {
            Some(path) if shx::font_metrics(&path).is_some() => Face::resolve(&path),
            _ => Face::Lff(lff::get_font("simplex")),
        }
    }

    /// Whether this face of `font_name` stands in for a font that is nowhere,
    /// so that its letters may be wider or narrower.
    pub fn stands_in_for(&self, font_name: &str) -> bool {
        match self {
            Face::Ttf { .. } => false,
            Face::Lff(_) | Face::Fitted(_) => true,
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
            Face::Fitted(face) if face.name != font_name => face.name.clone().into(),
            Face::Shx { path, code_page, .. } if self.stands_in_for(font_name) => {
                Self::with_code_page(path, code_page).into()
            }
            Face::WithBig { primary, big, .. } => {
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
    /// provides). An ideograph comes from the system first, for `unicode` holds
    /// too few of them. The TTF path mirrors this for its single-glyph lookups.
    /// A no-break space is blank, and as wide as this face's space.
    pub fn glyph(&self, ch: char) -> Option<GlyphRef<'_>> {
        if self.has_as_its_blank(ch) {
            return Some(GlyphRef::Owned(Arc::new(Glyph {
                advance: self.word_spacing(),
                ..Glyph::default()
            })));
        }
        self.glyph_beside(ch, None)
    }

    /// The same beside a big font, whose country tells who lends what neither
    /// has.
    fn glyph_beside(&self, ch: char, beside: Option<&'static str>) -> Option<GlyphRef<'_>> {
        let borrower = Borrower::strokes(beside);
        match self {
            Face::Lff(f) => match f.drawn(ch) {
                Some(g) if draws_in_strokes(f, ch, borrower) => Some(GlyphRef::Borrowed(g)),
                _ => ttf_glyph::fallback_glyph(ch, borrower).map(GlyphRef::Owned),
            },
            Face::Ttf { family, .. } => ttf_glyph::glyph(family, ch)
                .or_else(|| ttf_glyph::ttf_fallback_glyph(family, ch))
                .map(GlyphRef::Owned),
            Face::Shx {
                path, code_page, ..
            } => shx::font_char_glyph(path, ch, code_page)
                .or_else(|| shx_missing_glyph(path, ch, borrower))
                .or_else(|| ttf_glyph::fallback_glyph(ch, borrower))
                .map(GlyphRef::Owned),
            Face::WithBig { primary, big, .. } => match big_font_glyph(primary, big, ch) {
                Some(g) => Some(GlyphRef::Owned(g)),
                None => primary.glyph_beside(ch, self.lender_beside()),
            },
            Face::Fitted(face) => face.glyph(ch).map(GlyphRef::Owned),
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
            Face::Fitted(face) if face.font.tells(ch) => face.glyph(ch).map(GlyphRef::Owned),
            Face::Fitted(face) => face.drawn.own_glyph(ch),
        }
    }

    /// The typeface that lends first what this font and the big one beside it
    /// lack; `None` without a big font.
    fn lender_beside(&self) -> Option<&'static str> {
        match self {
            Face::WithBig { big, .. } => Some(shx::country_typeface(big).unwrap_or("SimSun")),
            _ => None,
        }
    }

    /// The font that lends `ch` to a paragraph in this one, which lacks it, after
    /// the typeface `in_force` (see [`ttf_glyph::lender`]). Beside a big font
    /// [`PLAIN`] lends what the typeface of its country has not (measured).
    pub fn lender(&self, ch: char, in_force: Option<&'static str>) -> Option<&'static str> {
        if let Face::WithBig { big, .. } = self {
            let of_its_country = shx::country_typeface(big);
            let lends = of_its_country.is_some_and(|name| ttf_glyph::draws(name, ch));
            if !lends && Face::missing().own_glyph(ch).is_some() {
                return Some(PLAIN);
            }
        }
        ttf_glyph::lender(ch, in_force, self.lender_beside())
    }

    /// Whether `ch` comes from the style's big font.
    pub fn takes_from_big_font(&self, ch: char) -> bool {
        matches!(self, Face::WithBig { primary, big, .. } if big_font_glyph(primary, big, ch).is_some())
    }

    /// Whether neither this font nor the big font paired with it has `ch`.
    pub fn lacks(&self, ch: char) -> bool {
        match self {
            Face::Lff(f) => f.lacks(ch),
            Face::WithBig { primary, big, .. } => {
                big_font_glyph(primary, big, ch).is_none() && primary.lacks(ch)
            }
            _ => self.own_glyph(ch).is_none(),
        }
    }

    /// Whether `ch` is a no-break space and this font draws its blank for it: a
    /// typeface may have one of another width, a stroke font never (measured),
    /// unless it keeps a letter there: Persian SHX fonts have the joined ن at
    /// that position (#6252).
    pub fn has_as_its_blank(&self, ch: char) -> bool {
        ch == '\u{A0}'
            && match self.is_typeface() {
                true => self.lacks(ch),
                false => self.own_glyph(ch).is_none_or(|glyph| glyph.strokes.is_empty()),
            }
    }

    /// The TrueType face [`glyph`](Self::glyph) takes `ch`'s outline from, or
    /// `None` when that glyph is a stroke (LFF / SHX / big-font) glyph. Follows
    /// the exact dispatch of `glyph` so an exporter that embeds the face draws
    /// the same glyph the screen shows.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn glyph_source(&self, ch: char) -> Option<ttf_glyph::GlyphSource> {
        if self.has_as_its_blank(ch) {
            return None;
        }
        self.glyph_source_beside(ch, None)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn glyph_source_beside(
        &self,
        ch: char,
        beside: Option<&'static str>,
    ) -> Option<ttf_glyph::GlyphSource> {
        let borrower = Borrower::strokes(beside);
        match self {
            Face::Lff(f) => match draws_in_strokes(f, ch, borrower) {
                true => None,
                false => ttf_glyph::fallback_source(ch, borrower),
            },
            Face::Ttf { family, .. } => match ttf_glyph::glyph(family, ch) {
                Some(_) => ttf_glyph::glyph_source(family, ch),
                None => ttf_glyph::ttf_fallback_source(family, ch),
            },
            Face::Shx {
                path, code_page, ..
            } => {
                match shx::font_char_glyph(path, ch, code_page)
                    .or_else(|| shx_missing_glyph(path, ch, borrower))
                {
                    Some(_) => None,
                    None => ttf_glyph::fallback_source(ch, borrower),
                }
            }
            Face::WithBig { primary, big, .. } => {
                if big_font_glyph(primary, big, ch).is_some() {
                    return None;
                }
                primary.glyph_source_beside(ch, self.lender_beside())
            }
            Face::Fitted(face) => face.glyph_source(ch),
        }
    }

    /// Extra spacing added after every glyph (9-unit). TTF advances already
    /// include side bearings, so no extra tracking is added there.
    pub fn letter_spacing(&self) -> f32 {
        match self {
            Face::Lff(f) => f.letter_spacing,
            Face::Ttf { .. } => 0.0,
            // SHX advances already include the trailing gap by design, and the
            // room of a letter does too.
            Face::Shx { .. } | Face::Fitted(_) => 0.0,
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
            _ if self.has_as_its_blank(ch) => 0.0,
            Face::Lff(f) if !draws_in_strokes(f, ch, Borrower::strokes(None)) => 0.0,
            Face::WithBig { primary, big, .. } => {
                if big_font_glyph(primary, big, ch).is_some() {
                    0.0
                } else {
                    primary.spacing_after(ch)
                }
            }
            _ => self.letter_spacing(),
        }
    }

    /// How far the pen goes for `ch`, whose glyph advances by `advance`
    /// (`None` when nothing draws it), at a tracking factor (`\T`). Tracking
    /// scales the whole advance of a stroke font, a space's too; in a TrueType
    /// font it adds its share of the average letter width (measured).
    pub fn step(&self, ch: char, advance: Option<f32>, tracking: f32) -> f32 {
        let plain = match advance {
            _ if ch == ' ' => self.word_spacing(),
            Some(advance) => advance + self.spacing_after(ch),
            None => ttf_glyph::MISSING_ADVANCE + self.letter_spacing(),
        };
        if tracking == 1.0 {
            return plain;
        }
        match self.tracked(tracking) {
            Some(share) => plain + share,
            None => plain * tracking,
        }
    }

    /// What a tracking factor adds after each letter of a TrueType face
    /// (9-unit).
    fn tracked(&self, tracking: f32) -> Option<f32> {
        match self {
            Face::Ttf { family, .. } => {
                Some(ttf_glyph::line_metrics(family).map_or(0.0, |line| line.tracked(tracking)))
            }
            Face::Fitted(face) if face.font.is_typeface => {
                Some(face.drawn.tracked(tracking).unwrap_or(0.0) * face.usual.unwrap_or(1.0))
            }
            Face::WithBig { primary, .. } => primary.tracked(tracking),
            Face::Lff(_) | Face::Shx { .. } | Face::Fitted(_) => None,
        }
    }

    /// Where this face's underline, overline and strikethrough run (9-unit):
    /// a fifth of the text height outside a stroke font's letters, along the
    /// line box of a TrueType one, and through the middle (measured).
    pub fn decoration_rows(&self) -> [f32; 3] {
        if let Face::Fitted(face) = self {
            return face.drawn.decoration_rows();
        }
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
            Face::Ttf { word, .. } | Face::Shx { word, .. } | Face::WithBig { word, .. } => *word,
            Face::Fitted(face) => face.font.space().unwrap_or_else(|| face.drawn.word_spacing()),
        }
    }

    /// Whether the letters are those of an SHX font, there or not.
    pub fn is_shx(&self) -> bool {
        match self {
            Face::Shx { .. } => true,
            Face::Fitted(face) => !face.font.is_typeface,
            Face::WithBig { primary, .. } => primary.is_shx(),
            Face::Lff(f) => f.is_shx(),
            Face::Ttf { .. } => false,
        }
    }

    /// Whether they are those of a TrueType font, there or not.
    pub fn is_typeface(&self) -> bool {
        match self {
            Face::Ttf { .. } => true,
            Face::Fitted(face) => face.font.is_typeface,
            Face::WithBig { primary, .. } => primary.is_typeface(),
            Face::Lff(_) | Face::Shx { .. } => false,
        }
    }

    /// The TrueType family that the shaper sets a script that needs it in.
    fn family_to_shape_in(&self) -> &str {
        match self {
            Face::Ttf { family, .. } => family,
            Face::WithBig { primary, .. } => primary.family_to_shape_in(),
            Face::Fitted(face) => face.drawn.family_to_shape_in(),
            Face::Lff(_) | Face::Shx { .. } => web_font::primary_script().family(),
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
                    crate::web_font::requires_shaping(ch.encode_utf8(&mut buf))
                        || ttf_glyph::is_rtl_char(ch)
                })
                .all(|ch| shx::font_char_glyph(path, ch, code_page).is_some()),
            Face::WithBig { primary, .. } => primary.draws_unshaped(text),
            Face::Lff(_) | Face::Ttf { .. } | Face::Fitted(_) => false,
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
        self.needs_shaper(text).then(|| self.family_to_shape_in())
    }

    /// The system family name when this is a TrueType face, else `None`. Lets
    /// the tessellator shape TTF runs while keeping the per-glyph stroke path
    /// for LFF.
    pub fn ttf_family(&self) -> Option<&str> {
        match self {
            Face::Ttf { family, .. } => Some(family),
            Face::Lff(_) | Face::Shx { .. } | Face::Fitted(_) => None,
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
            // The big font states it for the SHX one it is paired with (measured).
            Face::WithBig { primary, big, .. } => match shx::font_metrics(big) {
                Some((above, below)) if primary.is_shx() => (below / above) as f32,
                _ => primary.descent_ratio(),
            },
            Face::Fitted(face) => face.drawn.descent_ratio(),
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
            Face::Fitted(face) => face.drawn.line_spacing(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_font::{bear_shx_style, Letter, TestFont};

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

    /// The first and last point of `ch` along the line, and its advance.
    fn room(face: &Face, ch: char) -> [f32; 3] {
        let glyph = face.glyph(ch).unwrap();
        let points = || glyph.strokes.iter().flatten().map(|p| p[0]);
        let [from, to] = [points().fold(f32::MAX, f32::min), points().fold(f32::MIN, f32::max)];
        [from, to, glyph.advance + face.spacing_after(ch)]
    }

    /// The built-in strokes leave the same gaps between letters as the font
    /// whose name they answer to.
    #[test]
    fn built_in_strokes_take_the_room_of_the_shx_font() {
        for (name, ch, steps) in [
            ("romans.shx", 'A', [1.0, 17.0, 18.0]),
            ("romans.shx", 'L', [4.0, 16.0, 17.0]),
            ("simplex", 'L', [0.0, 12.0, 17.0]),
        ] {
            let got = room(&Face::resolve(name), ch).map(|x| x / 9.0 * 21.0);
            let near = got.iter().zip(steps).all(|(a, b)| (a - b).abs() < 0.1);
            assert!(near, "{name} {ch}: {got:?} for {steps:?}");
        }
        let space = Face::resolve("romans.shx").word_spacing();
        assert!((space / 9.0 * 21.0 - 21.0).abs() < 1e-3, "{space}");
    }

    /// Text in a typeface this computer does not have is as long as it was,
    /// in bold too.
    #[test]
    fn a_known_typeface_that_is_nowhere_keeps_its_widths() {
        for name in [
            "Century Gothic",
            "Century Gothic\u{2}b",
            "RomanS\u{2}",
            "ISOCPEUR\u{2}i",
            "geniso.shx",
        ] {
            let font = known_fonts::find(name).unwrap();
            let face = Face::stand_in(name);
            assert!(face.stands_in_for(name) && face.drawn_name(name) == name, "{name}");
            assert_eq!(face.is_shx(), name.ends_with(".shx"), "{name}");
            assert_eq!(face.word_spacing(), font.space().unwrap());
            for ch in "PLANTAGeneral".chars() {
                let fit = font.fit(ch, &face.glyph(ch).unwrap(), None).unwrap();
                let [from, to, advance] = room(&face, ch);
                assert!((advance - fit.advance).abs() < 1e-4, "{name} {ch}");
                // It stands in the middle of its place, where another fit leaves it,
                // unless it leans out of there.
                let middle = (from + to) / 2.0;
                let is_there = (middle * fit.scale + fit.shift - middle).abs() < 1e-2;
                assert!(is_there || name.ends_with('i'), "{name} {ch}: {fit:?}");
            }
        }
        let [plain, bold] = ["", "\u{2}b"].map(|style| {
            room(&Face::stand_in(&format!("Century Gothic{style}")), 'l')[2]
        });
        assert_ne!(plain, bold);
        // The strokes that draw for an italic lean, stem and all.
        let stem = |name: &str| {
            let glyph = Face::stand_in(name).glyph('I').unwrap().strokes.concat();
            let end = |up: f32| glyph.iter().find(|p| p[1] == up).unwrap()[0];
            let top = glyph.iter().map(|p| p[1]).fold(0.0, f32::max);
            end(top) - end(0.0)
        };
        for name in ["RomanS", "ISOCPEUR"] {
            assert_eq!(stem(&format!("{name}\u{2}")), 0.0, "{name}");
            assert!(stem(&format!("{name}\u{2}i")) > 1.0, "{name}");
        }
    }

    /// Text in a font that is not installed keeps the widths it has where the
    /// font is: the line breaks and alignments of a drawing depend on them.
    #[test]
    fn a_stand_in_font_sets_text_as_wide_as_its_original() {
        // The advance of an H, in 2048ths of the em, and the height of the
        // capitals, in ems.
        for (font, advance, capital) in [
            ("Arial", 1479.0, 0.7163),
            ("Times New Roman", 1479.0, 0.674),
            ("Courier New", 1229.0, 0.5713),
        ] {
            let wide = advance / 2048.0 / capital * ttf_glyph::CAP_UNITS;
            let one = room(&Face::stand_in(font), 'H')[2];
            assert!((one - wide).abs() < 0.02, "{font}: {one}, not {wide}");
        }
    }

    /// The file of a bold or italic face asks a stand-in for that face too, and
    /// takes its room.
    #[test]
    fn a_missing_font_file_keeps_its_face() {
        for (file, typeface, bold, italic) in [
            ("arial", "Arial\u{2}", false, false),
            ("arialbd", "Arial\u{2}b", true, false),
            ("ARIALI", "Arial\u{2}i", false, true),
            ("timesbi", "Times New Roman\u{2}bi", true, true),
            ("couri", "Courier New\u{2}i", false, true),
            ("romab___", "Romantic\u{2}b", true, false),
            ("techb___", "TechnicBold", true, false),
            ("arialbd\u{2}i", "Arial\u{2}bi", true, true),
        ] {
            let face = Face::stand_in(file);
            let Face::Fitted(fitted) = &face else {
                panic!("{file} is not known");
            };
            match fitted.drawn.ttf_family().map(sysfont::split_style) {
                Some((_, b, i)) => assert_eq!((b, i), (bold, italic), "{file}"),
                None => assert_eq!(fitted.leans, italic, "{file}"),
            }
            let wanted = Face::stand_in(typeface);
            for ch in "PLANta1".chars() {
                let [a, b] = [&face, &wanted].map(|face| room(face, ch));
                let near = a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3);
                assert!(near, "{file} {ch}: {a:?}, not {b:?}");
            }
        }
    }

    /// One whose widths nobody may hand on is known as a typeface all the same, and
    /// drawn in the outlines of another one, at the widths of that one.
    #[test]
    fn a_typeface_known_by_its_name_draws_as_what_stands_in() {
        let name = "MS Gothic";
        let Face::Fitted(face) = Face::stand_in(name) else {
            panic!("{name} is known");
        };
        assert!(face.font.is_typeface && !face.font.tells('A'));
        let drawn = |ch| room(&face.drawn, ch);
        let face = Face::Fitted(face.clone());
        assert!(face.is_typeface() && face.stands_in_for(name));
        for ch in "PLANTAGeneralñ1".chars() {
            assert_eq!(room(&face, ch), drawn(ch), "{ch}");
        }
        if let Some(plain) = sysfont::plain_family() {
            let drawn = face.drawn_name(name);
            assert_eq!(drawn, name, "{plain} draws under the name it stands for");
        }
    }

    /// What draws for it is bold too.
    #[test]
    fn a_heavy_typeface_is_told_by_its_name() {
        for (name, heavy) in [
            ("Arial Black", true),
            ("TechnicBold", true),
            ("Swis721 BlkCn BT", true),
            ("Segoe UI Semibold", true),
            ("Blackadder ITC", false),
            ("Swis721 BT", false),
        ] {
            assert_eq!(is_heavy(name), heavy, "{name}");
        }
    }

    /// Its stem would become a block.
    #[test]
    fn a_bar_that_draws_for_a_letter_with_a_loop_stays_a_bar() {
        let Some(plain) = sysfont::plain_family() else {
            eprintln!("no plain typeface installed; skipping");
            return;
        };
        let script = known_fonts::find("Monotype Corsiva").unwrap();
        let face = Fitted::new("Monotype Corsiva", script, Face::of_family(plain), false);
        let face = Face::Fitted(Arc::new(face));
        let width = |ch| room(&face, ch)[1] - room(&face, ch)[0];
        assert!(width('l') < 0.3 * width('n'), "{} {}", width('l'), width('n'));
    }

    /// An export embeds the font that draws and moves its letter the same way.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_letter_that_stands_in_is_exported_from_its_own_font() {
        let name = "Century Gothic";
        let Face::Fitted(face) = Face::stand_in(name) else {
            panic!("{name} is known");
        };
        let Some(own) = face.drawn().glyph_source('R') else {
            eprintln!("no TrueType font draws for it; skipping");
            return;
        };
        let [scale, shift] = Face::stand_in(name).glyph_source('R').unwrap().along;
        assert_eq!(own.along, [1.0, 0.0]);
        let (drawn, fitted) = (face.drawn().glyph('R').unwrap(), face.glyph('R').unwrap());
        for (from, to) in drawn.fill_tris.iter().zip(&fitted.fill_tris) {
            assert!((from[0] * scale + shift - to[0]).abs() < 1e-4);
        }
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

    /// The strokes hold `基` and not `础`: a text would come half in them and half
    /// in a typeface. They draw where there is no typeface for it.
    #[test]
    fn ideographs_come_from_one_font() {
        let romans = Face::resolve("romans.shx");
        let strokes = lff::get_font("unicode");
        assert!(strokes.glyph('基').is_some() && strokes.glyph('础').is_none());
        let typeface = ttf_glyph::fallback_glyph('基', Borrower::strokes(None));
        let drawn = romans.glyph('基').expect("strokes at least");
        match &typeface {
            Some(glyph) => assert_eq!(drawn.strokes, glyph.strokes),
            None => assert_eq!(drawn.strokes, strokes.glyph('基').unwrap().strokes),
        }
        assert_eq!(romans.glyph_source('基').is_some(), typeface.is_some());
        // Letters with marks stay strokes, and `unicode` draws what it has.
        assert!(romans.glyph('Ş').unwrap().fill_tris.is_empty());
        let own = Face::resolve("unicode").glyph('基').unwrap().strokes.clone();
        assert_eq!(own, strokes.glyph('基').unwrap().strokes);
    }

    /// Text in a font of East Asia that is nowhere is as long as it was, and its
    /// letters are as wide as one another where they were.
    #[test]
    fn a_typeface_of_east_asia_that_is_nowhere_keeps_its_widths() {
        let em = 10.0 / 7.0 * 9.0;
        for name in ["SimSun", "宋体"] {
            let face = Face::stand_in(name);
            assert!(face.stands_in_for(name) && face.is_typeface(), "{name}");
            for ch in "Ai1".chars() {
                assert!((room(&face, ch)[2] - em / 2.0).abs() < 1e-2, "{name} {ch}");
            }
            if face.glyph('图').is_some() {
                assert!((room(&face, '图')[2] - em).abs() < 1e-2, "{name}");
            }
        }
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

    /// A font of one bar, which it holds at each of `codes`.
    fn signs(family: &str, codes: &[char]) {
        let bar = |ch: Option<char>| Letter::bar(ch, (0, 0), (500, 700));
        let letters = std::iter::once(None).chain(codes.iter().copied().map(Some));
        TestFont::new(family, letters.map(bar).collect()).register(&format!("{family}.ttf"));
    }

    /// A symbol font may keep a sign at the code of the no-break space. No
    /// stroke font has that code, and the sign must not stand between words.
    #[test]
    fn a_no_break_space_borrows_no_sign_and_is_as_wide_as_a_space() {
        // U+E9A7 shows that the lookup does reach the font.
        signs("Sign In A Blank", &['\u{A0}', '\u{E9A7}']);
        for name in ["txt", "simplex", "standard", &bear_shx_style().font_name] {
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

    /// A Persian SHX font keeps the joined ن at the position of the no-break
    /// space (#6252).
    #[test]
    fn a_letter_at_the_no_break_space_of_an_shx_font_is_drawn() {
        let path = std::env::temp_dir().join(format!("ocs-letter-at-a0-{}.shx", std::process::id()));
        std::fs::write(&path, shx::tests::synthetic_shapes(&[0x41, 0xA0])).unwrap();
        let name = Face::with_code_page(path.to_str().unwrap(), "ANSI_1256");
        let face = Face::resolve(&name);
        let strokes = |ch| face.glyph(ch).expect("a letter").strokes.clone();
        assert!(!strokes('A').is_empty());
        assert_eq!(strokes('\u{A0}'), strokes('A'));
        let lines = |text| lff::tessellate_text_ex([0.0; 2], 9.0, 0.0, 1.0, 0.0, &name, text);
        assert_eq!(lines("A\u{A0}A"), lines("AAA"));
        let _ = std::fs::remove_file(path);
    }

    /// That of a typeface that is nowhere is blank too, and as wide as its space.
    #[test]
    fn a_missing_typeface_has_a_no_break_space() {
        for name in ["Arial", "Arial\u{2}b", "Times New Roman", "Courier New", "MS Gothic"] {
            let face = Face::stand_in(name);
            let blank = face.glyph('\u{A0}').expect("a blank");
            assert!(blank.strokes.is_empty() && blank.fill_tris.is_empty(), "{name}");
            let wide = blank.advance + face.spacing_after('\u{A0}');
            assert!((wide - face.word_spacing()).abs() < 1e-3, "{name}: {wide}");
        }
    }

    /// A euro sign the font lacks still comes from another one.
    #[test]
    fn a_euro_sign_is_still_borrowed() {
        signs("Sign For A Euro", &['€']);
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
                Face::Fitted(_) => assert!(
                    expected.is_none() || sysfont::is_look_alike(test_name),
                    "{expected:?} is there for {test_name}"
                ),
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
