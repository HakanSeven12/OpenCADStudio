// The text of a PDF page: the fonts it embeds, the glyphs it shows and the
// invisible text a reader searches.

use super::*;

// ── Text (SDF glyph quads → vector strokes / fills) ────────────────────────

/// Absolute world XY of a glyph vertex (double-single high + low parts folded).
///
/// The fold must happen in f64: the pair exists because the absolute coordinate
/// does not fit an f32, so `pos + pos_low` evaluated in f32 rounds straight back
/// to `pos` and throws away the residual it was carrying.
pub(super) fn glyph_world_xy(v: &crate::scene::pipeline::text_gpu::TextVertex) -> [f64; 2] {
    [
        v.pos[0] as f64 + v.pos_low[0] as f64,
        v.pos[1] as f64 + v.pos_low[1] as f64,
    ]
}

/// Adapt a screen colour to the white sheet, shared by every PDF/SVG pass:
/// only near-white (colour 7) turns black. Every other colour, yellow and
/// cyan included, plots as drawn. (#1926)
pub fn adapt_to_paper([r, g, b]: [f32; 3]) -> [f32; 3] {
    // An authored white (not colour 7) plots as drawn, like on screen.
    let is_light = r > 0.80
        && g > 0.80
        && b > 0.80
        && !crate::scene::convert::tess_util::is_authored_white([r, g, b]);
    if is_light {
        [0.0, 0.0, 0.0]
    } else {
        [r, g, b]
    }
}

/// [`adapt_to_paper`] for a colour drawn by index `aci`: the sheet takes the
/// shade the index plots in, not the colour the screen draws it in. Only colour
/// 7 turns black; the light grey of index 254 stays a light grey.
pub fn index_to_paper(aci: u8, rgb: [f32; 3]) -> [f32; 3] {
    use crate::display::screen_palette::{plot_index, plot_rgb};
    match plot_index(aci, rgb) {
        Some(_) => plot_rgb(aci, rgb),
        None => adapt_to_paper(rgb),
    }
}

/// The sheet colour of a line or a glyph of an object drawn by index `aci`.
/// `aci == 0` is a true colour and plots as drawn, but for a part with an index
/// colour of its own (a word of a text) and for pure white, an unresolved
/// colour 7.
pub fn object_to_paper(aci: u8, rgb: [f32; 3]) -> [f32; 3] {
    let by_index = aci != 0
        || rgb == [1.0; 3]
        || crate::display::screen_palette::plot_index(aci, rgb).is_some();
    if by_index {
        index_to_paper(aci, rgb)
    } else {
        rgb
    }
}

/// Invisible searchable text layer for laid-out runs (`Tr 3`).
///
/// Each `SearchableTextRun` carries the visible string plus its final
/// world-space baseline origin, cap height, advance width and rotation — all
/// baked by the layout stage (MTEXT `\P` newlines arrive as separate per-line
/// runs, `attachment_point`/width wrapping and block placement already
/// applied), so the exporter only places a `BT … Tj ET` with an
/// arbitrary-rotation text matrix (`Tm`), honouring the MTEXT traps by
/// construction.
///
/// Design (review V2): the vector outlines are **always** drawn — the plot
/// looks pixel-identical with or without this layer — and the runs add an
/// invisible (`Tr 3`) text layer for searching, copying and screen readers.
/// A gap here can only affect extractability, never the rendered sheet.
/// Decorations (underline/overline/strike), stroke fonts, shaped and mixed
/// scripts keep working because their outlines are untouched.
///
/// Font choice per run (review V3 — the DWG font where it can be embedded):
/// - A run whose style resolves to an installed TrueType family is set in a
///   **subset CIDFontType2 of that exact family** (+ `/ToUnicode`), cut down
///   by `allsorts` to the glyphs the plot uses. Bold runs resolve the bold
///   face via fontdb weight matching.
/// - Every other run (an SHX/LFF stroke font, which has no font program behind
///   its pen strokes, a face that cannot be embedded, or a family that lacks
///   some of the run's characters) is set in a small embedded font of empty
///   glyphs (see [`blank_font`]) that carries the drawn font's advances and
///   the characters. It reads in any script, and a selection covers what is
///   drawn.
/// - `Tf` takes an *em* size but `run.height` is a *cap* height: the em size
///   is `height / cap_ratio` (the face's capital A height) so
///   the invisible run aligns with the drawn cap height.
/// - Width-matching (`Tz`, baked into the `Tm` x-basis — equivalent, and the
///   only horizontal scaling printpdf exposes): `k = laid_advance /
///   natural_advance` from the run's stored pen advance and the font's hmtx
///   advances, so centered/right-aligned runs highlight where they draw.
/// - Scaling: the font size is converted world-mm → points via `MM_TO_PT`;
///   the page CTM (plot scale/rotation/clip) applies on top inside the same
///   graphics state as the wire geometry, so text and outlines scale together.
/// - Runs fully outside the export-window clip are skipped (rect overlap on
///   the run rect — same space as the clip polygon).
///
/// Returns the number of runs emitted.
pub(super) fn emit_searchable_text(
    ops: &mut Vec<Op>,
    wires: &[WireModel],
    sheet: Sheet,
    clip: Option<(f32, f32, f32, f32)>,
    fonts: &SearchableFontSet,
) -> usize {
    let Sheet {
        ox,
        oy,
        scale,
        plot_style,
        options,
        ..
    } = sheet;
    use crate::scene::model::wire_model::run_rect_overlap;
    // Sizes are in page user space (under the plot CTM): floor at 0.1 pt on paper.
    let min_size = 0.1 / scale.max(1e-6);
    let mut emitted = 0;
    for wire in wires {
        if wire.searchable_text.is_empty() {
            continue;
        }
        let mut ctb_color: Option<[f32; 3]> = None;
        let mut screening = 1.0;
        if let Some(ctb) = plot_style {
            if wire.aci > 0 || ctb.is_stb {
                ctb_color = ctb.resolve_style_color(wire.aci);
                screening = ctb.resolve_style_screening(wire.aci);
            }
        }
        for run in &wire.searchable_text {
            if run.text.is_empty() || run.height <= 0.0 || !run.height.is_finite() {
                continue;
            }
            // Export-window clip culls by run rect (origin + advance × cap
            // height box); the survivors inherit the clip path anyway.
            if let Some((cx, cy, cw, ch)) = clip {
                let px = run.origin[0] + ox;
                let py = run.origin[1] + oy;
                if !run_rect_overlap(
                    [px, py],
                    run.rotation,
                    run.adv_width as f64,
                    run.height as f64,
                    [cx as f64, cy as f64, (cx + cw) as f64, (cy + ch) as f64],
                ) {
                    continue;
                }
            }
            let Some(font) = fonts.pick(run) else {
                continue;
            };
            let rgb = ctb_color.unwrap_or_else(|| {
                let raw = [run.color[0], run.color[1], run.color[2]];
                object_to_paper(wire.aci, raw)
            });
            let [r, g, b] = plotted_color(rgb, run.color[3], screening, options);
            // World mm → page points; the page CTM (plot scale/rotation/clip)
            // applies on top, exactly as for the wire geometry.
            let x_pt = ((run.origin[0] + ox) * MM_TO_PT as f64) as f32;
            let y_pt = ((run.origin[1] + oy) * MM_TO_PT as f64) as f32;
            if !x_pt.is_finite() || !y_pt.is_finite() {
                continue;
            }
            // Em size from cap height, and width-match factor baked into the
            // Tm x-basis (= Tz, the only horizontal scaling printpdf exposes).
            let size_pt = (run.height * MM_TO_PT / font.cap_ratio).max(min_size);
            let width_k = font.width_factor(run);
            if !size_pt.is_finite() {
                continue;
            }
            let (sin_r, cos_r) = run.rotation.sin_cos();
            // `Tr` and the fill colour are graphics state that `ET` keeps:
            // without the save/restore, every embedded-font run drawn after
            // this one would inherit the invisible mode.
            ops.push(Op::SaveGraphicsState);
            ops.push(Op::StartTextSection);
            ops.push(Op::SetFont {
                font: PdfFontHandle::External(font.font_id.clone()),
                size: Pt(size_pt),
            });
            ops.push(Op::SetTextRenderingMode {
                mode: TextRenderingMode::Invisible,
            });
            ops.push(Op::SetTextMatrix {
                matrix: printpdf::TextMatrix::Raw([
                    cos_r * width_k,
                    sin_r * width_k,
                    -sin_r,
                    cos_r,
                    x_pt,
                    y_pt,
                ]),
            });
            ops.push(Op::SetFillColor {
                col: Color::Rgb(Rgb {
                    r,
                    g,
                    b,
                    icc_profile: None,
                }),
            });
            ops.push(Op::ShowText {
                items: vec![TextItem::Text(run.text.clone())],
            });
            ops.push(Op::EndTextSection);
            ops.push(Op::RestoreGraphicsState);
            emitted += 1;
        }
    }
    emitted
}

// ── Embedded subset fonts (one system family × weight, cut to used glyphs) ──

/// One embedded TrueType font for the search layer: a single system family at
/// one weight, cut by `allsorts` to the glyphs the plot uses, or the empty
/// glyphs of [`blank_font`].
pub(super) struct EmbeddedSubset {
    /// The system family, or for a blank font the run's font name.
    pub(super) family: String,
    pub(super) bold: bool,
    pub(super) font_id: printpdf::FontId,
    /// Subset-space GID per char, re-parsed from the subset bytes (never
    /// assumed from allsorts' assignment order).
    pub(super) gid_of: std::collections::BTreeMap<char, u16>,
    /// Raw advance per subset GID, in font units (hmtx, for Tz).
    pub(super) width_of: std::collections::BTreeMap<u16, u16>,
    pub(super) upem: u16,
    /// Cap-height fraction of em (OS/2 sCapHeight, else 0.7).
    pub(super) cap_ratio: f32,
}

impl EmbeddedSubset {
    /// Width-match factor for a run: laid advance ÷ natural advance at the
    /// run's cap height. 1.0 when the widths are unknown (never explodes a
    /// selection highlight: clamped to a sane band).
    pub(super) fn width_factor(&self, run: &SearchableTextRun) -> f32 {
        let natural: u32 = run
            .text
            .chars()
            .filter_map(|c| self.gid_of.get(&c))
            .filter_map(|g| self.width_of.get(g))
            .map(|w| *w as u32)
            .sum();
        if natural == 0 || run.adv_width <= 0.0 || run.height <= 0.0 {
            return 1.0;
        }
        // laid (drawing mm) vs natural at cap height, both in em fractions:
        // k = adv / (height * Σw / (upem * cap)).
        let k = run.adv_width * self.upem as f32 * self.cap_ratio / (run.height * natural as f32);
        if !k.is_finite() {
            1.0
        } else {
            k.clamp(0.25, 4.0)
        }
    }
}

/// Embedded fonts of the search layer for one export.
#[derive(Default)]
pub(super) struct SearchableFontSet {
    subsets: Vec<EmbeddedSubset>,
    /// Empty-glyph fonts for the runs no subset covers, by run font name.
    blanks: Vec<EmbeddedSubset>,
}

impl SearchableFontSet {
    /// Collect every TTF-resolvable run's chars per (family, bold), subset
    /// each bucket with `allsorts`, and register the subsets on the document.
    /// The runs no subset covers (SHX/LFF names, big-font pairs, CFF outlines,
    /// missing files or characters) share one blank font per font name.
    pub(super) fn build(doc: &mut PdfDocument, pages: &[PdfPageInput]) -> Self {
        use std::collections::{BTreeMap, BTreeSet};
        let mut buckets: BTreeMap<(String, bool), BTreeSet<char>> = BTreeMap::new();
        for page in pages {
            for wire in page.content.wires.iter() {
                for run in &wire.searchable_text {
                    if run.text.is_empty() {
                        continue;
                    }
                    if let crate::scene::text::font_face::Face::Ttf { family, .. } =
                        crate::scene::text::font_face::Face::resolve(&run.font)
                    {
                        buckets
                            .entry((family, run.bold))
                            .or_default()
                            .extend(run.text.chars());
                    }
                }
            }
        }
        let mut out = Self::default();
        for ((family, bold), chars) in &buckets {
            if let Some(subset) = subset_family(doc, family, *bold, chars) {
                out.subsets.push(subset);
            }
        }
        let mut uncovered: BTreeMap<&str, BTreeSet<char>> = BTreeMap::new();
        for page in pages {
            for wire in page.content.wires.iter() {
                for run in &wire.searchable_text {
                    if !run.text.is_empty() && out.subset_for(run).is_none() {
                        uncovered
                            .entry(&run.font)
                            .or_default()
                            .extend(run.text.chars());
                    }
                }
            }
        }
        for (font, chars) in &uncovered {
            out.blanks.push(blank_font(doc, font, chars));
        }
        out
    }

    /// The subset of the run's own family, when it holds every character.
    fn subset_for(&self, run: &SearchableTextRun) -> Option<&EmbeddedSubset> {
        let crate::scene::text::font_face::Face::Ttf { family, .. } =
            crate::scene::text::font_face::Face::resolve(&run.font)
        else {
            return None;
        };
        self.find(&family, run.bold)
            .filter(|subset| run.text.chars().all(|c| subset.gid_of.contains_key(&c)))
    }

    /// The font the run's text is set in.
    fn pick(&self, run: &SearchableTextRun) -> Option<&EmbeddedSubset> {
        self.subset_for(run)
            .or_else(|| self.blanks.iter().find(|blank| blank.family == run.font))
    }

    pub(super) fn find(&self, family: &str, bold: bool) -> Option<&EmbeddedSubset> {
        self.subsets
            .iter()
            .find(|s| s.family == family && s.bold == bold)
    }
}

/// Subset one system family to `chars`, embed the subset, and register it.
/// Returns `None` whenever embedding is impossible or pointless (no file, CFF
/// outlines the stub can't describe, subset failure, nothing mappable) — the
/// caller falls back to a [`blank_font`], never to an invalid font dict.
fn subset_family(
    doc: &mut PdfDocument,
    family: &str,
    bold: bool,
    chars: &std::collections::BTreeSet<char>,
) -> Option<EmbeddedSubset> {
    use allsorts::{binary::read::ReadScope, font_data::FontData, tables::FontTableProvider};
    let weight = if bold {
        fontdb::Weight::BOLD
    } else {
        fontdb::Weight::NORMAL
    };
    let (bytes, index) =
        crate::scene::text::sysfont::with_face_data_weighted(family, weight, |data, index| {
            (data.to_vec(), index)
        })?;
    // Original GIDs for the used chars (+ .notdef, mandatory for subsetting).
    let orig = ttf_parser::Face::parse(&bytes, index).ok()?;
    let mut ids: Vec<u16> = vec![0];
    for c in chars {
        if let Some(gid) = orig.glyph_index(*c) {
            if !ids.contains(&gid.0) {
                ids.push(gid.0);
            }
        }
    }
    if ids.len() <= 1 {
        return None;
    }
    let scope = ReadScope::new(&bytes);
    let font_file = scope.read::<FontData<'_>>().ok()?;
    let provider = font_file.table_provider(index as usize).ok()?;
    // The no-text_layout ParsedFont stub can only describe TrueType
    // (CIDFontType2 + FontFile2) — never mislabel CFF outlines as TrueType.
    if provider.has_table(allsorts::tag::CFF) || provider.has_table(allsorts::tag::CFF2) {
        return None;
    }
    let subset_bytes = allsorts::subset::subset(
        &provider,
        &ids,
        &allsorts::subset::SubsetProfile::Pdf,
        allsorts::subset::CmapTarget::Unicode,
    )
    .ok()?;
    // Re-parse the SUBSET: GID assignment is allsorts' business, and the maps
    // below must be in subset space. Anything unmappable stays out.
    let sub = ttf_parser::Face::parse(&subset_bytes, 0).ok()?;
    let upem = sub.units_per_em().max(1);
    // The drawn text's capital measure, read from the full face: the subset
    // may not hold its A.
    let cap_ratio = Some(
        crate::scene::text::ttf_glyph::capital_units(&orig, index)
            / orig.units_per_em().max(1) as f32,
    )
    .filter(|r| (0.2..=1.0).contains(r))
    .unwrap_or(0.7);
    let mut gid_chars: std::collections::BTreeMap<char, u16> = std::collections::BTreeMap::new();
    let mut width_of: std::collections::BTreeMap<u16, u16> = std::collections::BTreeMap::new();
    for c in chars {
        if let Some(gid) = sub.glyph_index(*c) {
            gid_chars.insert(*c, gid.0);
            width_of.insert(gid.0, sub.glyph_hor_advance(gid).unwrap_or(0));
        }
    }
    if gid_chars.is_empty() {
        return None;
    }
    // printpdf (no text_layout) embeds `original_bytes` verbatim as the
    // CIDFontType2 stream and derives ToUnicode/widths from these maps — so
    // handing it the SUBSET bytes + subset-space maps yields a true subset
    // embed with no lopdf surgery. (Metrics out before the bytes move.)
    let (ascent, descent) = (sub.ascender(), sub.descender());
    let cp_map: std::collections::BTreeMap<u32, u16> =
        gid_chars.iter().map(|(c, g)| (*c as u32, *g)).collect();
    let name = embedded_font_name(&bytes, index, Some(&ids)).unwrap_or_else(|| {
        // A styled family (its bold / italic face) reads as a plain font name.
        let (base, styled_bold, italic) = crate::scene::text::sysfont::split_style(family);
        format!(
            "{base}{}{}",
            if styled_bold { " Bold" } else { "" },
            if italic { " Italic" } else { "" }
        )
    });
    let parsed = printpdf::ParsedFont::with_glyph_data(
        subset_bytes,
        0,
        Some(name),
        cp_map,
        width_of.clone(),
        upem,
        printpdf::FontMetrics { ascent, descent },
    );
    let font_id = doc.add_font(&parsed);
    Some(EmbeddedSubset {
        family: family.to_string(),
        bold,
        font_id,
        gid_of: gid_chars,
        width_of,
        upem,
        cap_ratio,
    })
}

/// Embed a font of empty glyphs for `chars`, each as wide as the run font
/// `font` draws it. The text layer it sets is invisible, so the glyphs need no
/// outlines: only the characters, and the widths a selection follows.
pub(super) fn blank_font(
    doc: &mut PdfDocument,
    font: &str,
    chars: &std::collections::BTreeSet<char>,
) -> EmbeddedSubset {
    use crate::scene::text::font_face::{Face, BIG_FONT_SEP, CODE_PAGE_SEP};
    const UPEM: u16 = 1000;
    const CAP: f32 = 700.0;
    let face = Face::resolve(font);
    let mut gid_of = std::collections::BTreeMap::new();
    let mut width_of = std::collections::BTreeMap::new();
    let mut widths = vec![0u16];
    // Glyph 0 is `.notdef`; a font numbers its glyphs in 16 bits.
    for (&c, gid) in chars.iter().zip(1..u16::MAX) {
        let advance = if c.is_whitespace() {
            face.word_spacing()
        } else {
            face.glyph(c)
                .map_or(0.0, |g| g.advance + face.spacing_after(c))
        };
        // Glyph space has its capitals 9 units high.
        let width = (advance.abs() * CAP / 9.0).round().min(f32::from(i16::MAX)) as u16;
        gid_of.insert(c, gid);
        width_of.insert(gid, width);
        widths.push(width);
    }
    let name: String = font
        .split([BIG_FONT_SEP, CODE_PAGE_SEP])
        .next()
        .and_then(|name| name.rsplit(['/', '\\']).next())
        .map(|name| name.split('.').next().unwrap_or(name))
        .into_iter()
        .flat_map(str::chars)
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .collect();
    let parsed = printpdf::ParsedFont::with_glyph_data(
        blank_font_program(UPEM, &widths),
        0,
        Some(if name.is_empty() { "Text".into() } else { name }),
        gid_of.iter().map(|(c, g)| (*c as u32, *g)).collect(),
        width_of.clone(),
        UPEM,
        printpdf::FontMetrics {
            ascent: BLANK_ASCENT,
            descent: BLANK_DESCENT,
        },
    );
    EmbeddedSubset {
        family: font.to_string(),
        bold: false,
        font_id: doc.add_font(&parsed),
        gid_of,
        width_of,
        upem: UPEM,
        cap_ratio: CAP / f32::from(UPEM),
    }
}

const BLANK_ASCENT: i16 = 750;
const BLANK_DESCENT: i16 = -250;

/// The bytes of a TrueType font whose glyphs are all empty, one per entry of
/// `widths`: the tables a CIDFontType2 program must hold and no more.
pub(super) fn blank_font_program(upem: u16, widths: &[u16]) -> Vec<u8> {
    fn words(values: &[i32]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|v| (*v as u16).to_be_bytes())
            .collect()
    }
    let count = widths.len() as i32;
    let widest = widths.iter().copied().max().unwrap_or(0) as i32;
    let (ascent, descent) = (BLANK_ASCENT as i32, BLANK_DESCENT as i32);
    // version 1.0, revision 1.0, checksum (set below), magic number, flags,
    // units per em, two dates, bounds, style, smallest size, direction, short
    // glyph offsets, glyph format.
    let mut head = words(&[1, 0, 1, 0, 0, 0, 0x5F0F, 0x3CF5, 0, upem as i32]);
    head.extend([0; 16]);
    head.extend(words(&[0, descent, widest, ascent, 0, 8, 2, 0, 0]));
    let mut hhea = words(&[1, 0, ascent, descent, 0, widest, 0, 0, widest, 1, 0, 0]);
    hhea.extend(words(&[0, 0, 0, 0, 0, count]));
    let mut maxp = words(&[1, 0, count, 0, 0, 0, 0, 2]);
    maxp.extend([0; 16]);
    let hmtx: Vec<u8> = widths
        .iter()
        .flat_map(|w| words(&[*w as i32, 0]))
        .collect();
    // Tables in tag order.
    let tables: [(&[u8; 4], Vec<u8>); 6] = [
        (b"glyf", vec![0; 4]),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", vec![0; (widths.len() + 1) * 2]),
        (b"maxp", maxp),
    ];
    let sum = |bytes: &[u8]| {
        bytes.chunks(4).fold(0u32, |sum, chunk| {
            let mut word = [0; 4];
            word[..chunk.len()].copy_from_slice(chunk);
            sum.wrapping_add(u32::from_be_bytes(word))
        })
    };
    // Six tables: search range 64, selector 2, shift 32.
    let mut out = words(&[1, 0, tables.len() as i32, 64, 2, 32]);
    let mut offset = out.len() + tables.len() * 16;
    let mut head_at = 0;
    for (tag, data) in &tables {
        if *tag == b"head" {
            head_at = offset;
        }
        out.extend(*tag);
        out.extend(sum(data).to_be_bytes());
        out.extend((offset as u32).to_be_bytes());
        out.extend((data.len() as u32).to_be_bytes());
        offset += data.len().next_multiple_of(4);
    }
    for (_, data) in &tables {
        out.extend(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let adjust = 0xB1B0_AFBAu32.wrapping_sub(sum(&out));
    out[head_at + 8..head_at + 12].copy_from_slice(&adjust.to_be_bytes());
    out
}

/// The strokes of a pen-font or hollow glyph as polylines, placed by `map`.
fn emit_glyph_strokes(
    ops: &mut Vec<Op>,
    ge: &crate::scene::text::sdf_atlas::GlyphExport,
    [r, g, b]: [f32; 3],
    pen: f32,
    map: impl Fn([f32; 2]) -> Point,
) {
    ops.push(Op::SetOutlineColor {
        col: Color::Rgb(Rgb {
            r,
            g,
            b,
            icc_profile: None,
        }),
    });
    ops.push(Op::SetOutlineThickness { pt: Pt(pen) });
    for stroke in &ge.strokes {
        if stroke.len() < 2 {
            continue;
        }
        ops.push(Op::DrawLine {
            line: Line {
                points: stroke
                    .iter()
                    .map(|&p| LinePoint {
                        p: map(p),
                        bezier: false,
                    })
                    .collect(),
                is_closed: false,
            },
        });
    }
}

/// An underline, overline or strike bar.
fn emit_text_bar(ops: &mut Vec<Op>, [r, g, b]: [f32; 3], corners: [Point; 4]) {
    ops.push(Op::SetFillColor {
        col: Color::Rgb(Rgb {
            r,
            g,
            b,
            icc_profile: None,
        }),
    });
    ops.push(Op::DrawPolygon {
        polygon: Polygon {
            rings: vec![PolygonRing {
                points: corners
                    .into_iter()
                    .map(|p| LinePoint { p, bezier: false })
                    .collect(),
            }],
            mode: PaintMode::Fill,
            winding_order: WindingOrder::NonZero,
        },
    });
}

/// The plot style's colour, the screening and the pen (points under the plot
/// CTM) of a wire's text.
fn text_ink(
    wire: &WireModel,
    plot_style: Option<&PlotStyleTable>,
    scale: f32,
    options: PdfPlotOptions,
) -> (Option<[f32; 3]>, f32, f32) {
    // Mirror the wire pass: indexed style color, screening, and pen width.
    let mut ctb_color: Option<[f32; 3]> = None;
    let mut lw_override: Option<f32> = None;
    let mut screening = 1.0;
    if let Some(ctb) = plot_style {
        if wire.aci > 0 || ctb.is_stb {
            ctb_color = ctb.resolve_style_color(wire.aci);
            lw_override = ctb
                .resolve_style_lineweight(wire.aci)
                .map(|mm| pen_pt(mm * MM_TO_PT));
            screening = ctb.resolve_style_screening(wire.aci);
        }
    }
    // Under the plot CTM, as the wire pass writes its pens.
    let physical = if options.object_lineweights {
        lw_override.unwrap_or_else(|| pen_pt(wire.line_weight_px * LW_PX_TO_PT))
    } else {
        0.0
    };
    let stroke_pen = if options.scale_lineweights {
        physical
    } else {
        physical / scale.max(1e-6)
    };
    (ctb_color, screening, stroke_pen)
}

/// Re-emit every wire's SDF text as vector geometry.
///
/// Each visible glyph rides on `wire.text_verts` as one 4-corner quad (two
/// triangles) whose corners are the glyph's atlas `plane` rect run through the
/// text transform. We recover the glyph's outline / fill from the atlas by the
/// quad's `uv_min` and map it into that quad by affine interpolation of the
/// plane rect — so a stroke (LFF) font emits polylines and a filled TrueType
/// glyph emits filled triangles, exactly where the SDF quad sits.
///
/// Always drawn: the visible glyph rendering (strokes for LFF/SHX pen fonts,
/// fills for TrueType outlines, solid bars for decorations). The invisible
/// searchable layer above adds extractability; it never replaces this.
pub(super) fn emit_text(
    ops: &mut Vec<Op>,
    fonts: &mut TextFonts,
    wires: &[WireModel],
    sheet: Sheet,
) -> bool {
    let Sheet {
        ox,
        oy,
        scale,
        plot_style,
        options,
        ..
    } = sheet;
    use crate::scene::text::glyph_to_world;

    if wires.iter().all(|w| w.text_verts.is_empty()) {
        return false;
    }
    // The atlas' baked-glyph geometry, snapshotted once per export.
    let Some(snapshot) = fonts.glyph_table() else {
        return false;
    };
    let (table, solid_key) = (&snapshot.table, snapshot.solid_key);

    // `Op::SetLineDashPattern` is persistent graphics state and the wire pass
    // above only re-emits it on change, so whatever the last wire needed is
    // still active here — without this reset a drawing whose last wire carries a
    // HIDDEN/CENTER linetype prints its glyph outlines dashed.
    ops.push(Op::SetLineDashPattern {
        dash: LineDashPattern::default(),
    });

    let mut embedded = true;
    for wire in wires {
        let verts = &wire.text_verts;
        if verts.is_empty() {
            embedded = false;
            continue;
        }
        // A run drawn wholly in faces the PDF can embed goes out as real text
        // and is its own searchable layer. Any other run keeps its outlines and
        // the invisible layer carries its text: one copy of the text either way.
        let embed = fonts.embeds_all(verts, table, solid_key);
        embedded &= embed;
        let (ctb_color, screening, stroke_pen) = text_ink(wire, plot_style, scale, options);
        // A CTB colour override wins over the white-sheet adaptation, exactly
        // as in the wire pass — else a monochrome.ctb plot plots the lines
        // black and leaves the text on its screen colour.
        let color_of = |quad: &[crate::scene::pipeline::text_gpu::TextVertex; 4]| {
            let rgb = ctb_color.unwrap_or_else(|| {
                let raw = [quad[0].color[0], quad[0].color[1], quad[0].color[2]];
                object_to_paper(wire.aci, raw)
            });
            plotted_color(rgb, quad[0].color[3], screening, options)
        };
        if wire.text_halo() {
            let most = crate::output::plot::HALO_MM / f64::from(scale.max(1e-6));
            emit_text_halo(ops, verts, table, (ox, oy), most, stroke_pen, color_of);
        }
        for quad in verts.as_chunks::<4>().0 {
            let a = quad[0].color[3];
            if a < 0.01 {
                continue;
            }
            let [r, g, b] = color_of(quad);

            // Quad corners in world XY; `tl` carries uv = (uv_min.x, uv_min.y)
            // — the atlas tile key.
            let key = glyph_to_world::quad_uv_key(quad);

            // Cancel the offset in f64, then narrow: the sheet-mm result is a
            // small number even when the world coordinate is UTM-scale.
            let point = |wx: f64, wy: f64| Point::new(Mm((wx + ox) as f32), Mm((wy + oy) as f32));

            if let Some(ge) = table.get(&key) {
                // Affine basis of the quad: plane_min → bl, +x → br, +y → tl,
                // shared with the SVG outline path. `None` on a degenerate
                // plane measure, which draws nothing.
                let Some(basis) = glyph_to_world::QuadBasis::of(quad, ge) else {
                    continue;
                };
                let (bl, br, tl) = (basis.bl, basis.br, basis.tl);
                let (pmin, plane) = (basis.plane_min, basis.plane_size());
                let map = |p: [f32; 2]| -> Point {
                    let [wx, wy] = basis.world(&p);
                    point(wx, wy)
                };

                if !ge.fill_tris.is_empty() {
                    ops.push(Op::SetFillColor {
                        col: Color::Rgb(Rgb {
                            r,
                            g,
                            b,
                            icc_profile: None,
                        }),
                    });
                    // Filled TrueType glyph from a face we can embed: draw it as
                    // text in that font. Its outline tessellates into hundreds
                    // of triangles for a CJK face, which made text-heavy sheets
                    // export at hundreds of MB and crawl in viewers.
                    if let Some(source) = ge.source.as_ref().filter(|_| embed) {
                        if let Some(font) = fonts.font_for(source, ge.ch) {
                            let matrix = glyph_text_matrix(source, pmin, plane, bl, br, tl, ox, oy);
                            push_glyph_text(ops, font, source.gid, ge.ch, matrix);
                            continue;
                        }
                    }
                    // Otherwise the outline of its triangles, in one path.
                    let corners: Vec<[f32; 2]> = ge
                        .fill_tris
                        .iter()
                        .map(|p| {
                            let [wx, wy] = basis.world(p);
                            [(wx + ox) as f32, (wy + oy) as f32]
                        })
                        .collect();
                    emit_merged_fill(ops, corners.as_chunks::<3>().0.iter().map(|t| &t[..]));
                } else {
                    // Stroke (LFF/SHX pen) font or hollow glyph: polylines.
                    // Its strokes are lines of the object and take the pen its
                    // lines take: the plot style's, else the object's own.
                    let pen = if ge.bold { stroke_pen * 1.7 } else { stroke_pen };
                    emit_glyph_strokes(ops, ge, [r, g, b], pen, map);
                }
            } else if key == solid_key {
                // Decoration bar (underline / overline / strike): the quad is a
                // solid-texel rectangle — fill it directly from its corners.
                let corners = [0, 1, 2, 3].map(|index| glyph_world_xy(&quad[index]));
                emit_text_bar(ops, [r, g, b], corners.map(|c| point(c[0], c[1])));
            }
        }
    }
    embedded
}

/// The halos of a text's glyphs (`WireStyle::text_halo`), before any of them.
fn emit_text_halo(
    ops: &mut Vec<Op>,
    verts: &[crate::scene::pipeline::text_gpu::TextVertex],
    table: &std::collections::HashMap<u64, crate::scene::text::sdf_atlas::GlyphExport>,
    (ox, oy): (f64, f64),
    most: f64,
    stroke_pen: f32,
    color_of: impl Fn(&[crate::scene::pipeline::text_gpu::TextVertex; 4]) -> [f32; 3],
) {
    use crate::scene::text::glyph_to_world;

    let mut state = None;
    for quad in verts.as_chunks::<4>().0.iter().filter(|quad| quad[0].color[3] >= 0.01) {
        let Some(glyph) = table.get(&glyph_to_world::quad_uv_key(quad)) else {
            continue;
        };
        let Some(basis) = glyph_to_world::QuadBasis::of(quad, glyph) else {
            continue;
        };
        let halo = crate::output::plot::glyph_halo(&basis, glyph, most);
        let glyph_pen = match (halo.outline, glyph.bold) {
            (true, _) => 0.0,
            (false, true) => stroke_pen * 1.7,
            (false, false) => stroke_pen,
        };
        let tone = crate::output::plot::halo_tone(color_of(quad));
        let pen = glyph_pen + (2.0 * halo.reach) as f32 * MM_TO_PT;
        if state != Some((tone, pen)) {
            let [r, g, b] = tone;
            ops.push(Op::SetOutlineColor {
                col: Color::Rgb(Rgb { r, g, b, icc_profile: None }),
            });
            ops.push(Op::SetOutlineThickness { pt: Pt(pen) });
            state = Some((tone, pen));
        }
        for line in halo.lines {
            let points = line.into_iter().map(|[x, y]| LinePoint {
                p: Point::new(Mm((x + ox) as f32), Mm((y + oy) as f32)),
                bezier: false,
            });
            ops.push(Op::DrawLine {
                line: Line { points: points.collect(), is_closed: false },
            });
        }
    }
}

// ── Embedded TrueType text ─────────────────────────────────────────────────

/// The atlas export snapshot, shared with the SVG outline path — the quad
/// maths (uv key, plane mapping, glyph units) lives in
/// [`crate::scene::text::glyph_to_world`].
type GlyphTable = std::sync::Arc<crate::scene::text::glyph_to_world::GlyphSnapshot>;

/// The TrueType faces a PDF export draws text with, and the glyphs each uses.
///
/// Pages register glyphs as they are drawn (each under a font id fixed up
/// front); once every page is done, [`TextFonts::install`] subsets each face to
/// the glyphs actually used, renumbers them in the page streams, and adds the
/// subset fonts to the document. printpdf 0.9 would otherwise embed whole
/// fonts (its own subsetting is disabled), and a CJK face is megabytes.
#[derive(Default)]
pub(super) struct TextFonts {
    /// The atlas export table, snapshotted once: every page's text quads are
    /// laid out before the export starts, so one snapshot serves the whole
    /// document. Re-walking the atlas per text wire made a 28-sheet set with
    /// ~4 000 text entities take over nine minutes.
    glyphs: Option<GlyphTable>,
    fonts: Vec<EmbeddedFont>,
    /// Font file identity → index into `fonts`; `None` = printpdf can't parse
    /// the face, so its glyphs keep the outline fill.
    by_blob: std::collections::HashMap<(usize, u32, u32), Option<usize>>,
}

struct EmbeddedFont {
    blob: std::sync::Arc<crate::scene::text::ttf_glyph::FontBlob>,
    id: FontId,
    /// Original glyph id → the character it draws (for ToUnicode).
    used: std::collections::BTreeMap<u16, char>,
}

impl TextFonts {
    /// The atlas' glyph export table (and solid-tile key), built on first use.
    fn glyph_table(&mut self) -> Option<GlyphTable> {
        use crate::scene::text::glyph_to_world::GlyphSnapshot;
        if self.glyphs.is_none() {
            let atlas = crate::scene::text::sdf_atlas::text_atlas().lock().ok()?;
            self.glyphs = Some(std::sync::Arc::new(GlyphSnapshot::from_atlas(&atlas)));
        }
        self.glyphs.clone()
    }

    /// The font id to draw `source`'s glyph with, recording the glyph as used.
    /// `None` when the face can't be embedded.
    fn font_for(
        &mut self,
        source: &crate::scene::text::ttf_glyph::GlyphSource,
        ch: char,
    ) -> Option<FontId> {
        let slot = self.slot(source)?;
        let font = &mut self.fonts[slot];
        font.used.entry(source.gid).or_insert(ch);
        Some(font.id.clone())
    }

    /// The `fonts` slot of `source`'s face; `None` when printpdf can't parse it.
    fn slot(&mut self, source: &crate::scene::text::ttf_glyph::GlyphSource) -> Option<usize> {
        match self.by_blob.get(&source.font.id) {
            Some(slot) => *slot,
            None => {
                let parses =
                    ParsedFont::from_bytes(&source.font.data, source.font.index as usize, &mut Vec::new())
                        .is_some();
                let slot = parses.then(|| {
                    self.fonts.push(EmbeddedFont {
                        blob: source.font.clone(),
                        id: FontId::new(),
                        used: std::collections::BTreeMap::new(),
                    });
                    self.fonts.len() - 1
                });
                self.by_blob.insert(source.font.id, slot);
                slot
            }
        }
    }

    /// Whether every glyph of `verts` is a filled glyph of a face the PDF can
    /// embed, so the whole run can go out as real text.
    fn embeds_all(
        &mut self,
        verts: &[crate::scene::pipeline::text_gpu::TextVertex],
        table: &std::collections::HashMap<u64, crate::scene::text::sdf_atlas::GlyphExport>,
        solid_key: u64,
    ) -> bool {
        use crate::scene::text::sdf_atlas;
        let mut any = false;
        for quad in verts.as_chunks::<4>().0 {
            if quad[0].color[3] < 0.01 {
                continue;
            }
            let key = sdf_atlas::uv_key([quad[3].uv[0], quad[3].uv[1]]);
            if key == solid_key {
                continue;
            }
            let Some(ge) = table.get(&key) else {
                continue;
            };
            let Some(source) = ge.source.as_ref().filter(|_| !ge.fill_tris.is_empty()) else {
                return false;
            };
            if self.slot(source).is_none() {
                return false;
            }
            any = true;
        }
        any
    }

    /// Subset each face to its used glyphs, renumber those glyphs in the page
    /// streams, and register the fonts under the ids the pages already use.
    /// A face that fails to subset is embedded whole, ids unchanged.
    pub(super) fn install(self, doc: &mut PdfDocument, fonts_as: FontEmbedding) {
        // A face only probed by `embeds_all` for a run that kept its outlines
        // draws nothing.
        for font in self.fonts.into_iter().filter(|font| !font.used.is_empty()) {
            // A collection cannot be embedded as it is; a big face is subset.
            let plain_truetype = font.blob.index == 0
                && font.blob.data.len() <= 4 << 20
                && (font.blob.data.starts_with(&[0, 1, 0, 0])
                    || font.blob.data.starts_with(b"true"));
            if fonts_as == FontEmbedding::Whole && plain_truetype {
                if let Some(mut parsed) = parsed_with_widths(font.blob.data.clone(), 0) {
                    parsed.font_name = embedded_font_name(&font.blob.data, 0, None);
                    doc.resources
                        .fonts
                        .map
                        .insert(font.id, PdfFont::new(parsed));
                    continue;
                }
            }
            // `.notdef` must stay glyph 0; the subset numbers glyphs in list order.
            let gids: Vec<u16> = std::iter::once(0)
                .chain(font.used.keys().copied().filter(|&gid| gid != 0))
                .collect();
            let subset =
                subset_font(&font.blob, &gids).and_then(|bytes| parsed_with_widths(bytes, 0));
            let parsed = match subset {
                Some(mut parsed) => {
                    parsed.font_name =
                        embedded_font_name(&font.blob.data, font.blob.index, Some(&gids));
                    let remap: std::collections::HashMap<u16, u16> = gids
                        .iter()
                        .enumerate()
                        .map(|(new, &old)| (old, new as u16))
                        .collect();
                    renumber_glyphs(&mut doc.pages, &font.id, &remap);
                    parsed
                }
                None => {
                    log::warn!("PDF export: font subsetting failed; embedding the whole face");
                    let whole = parsed_with_widths(font.blob.data.clone(), font.blob.index);
                    match whole {
                        Some(mut parsed) => {
                            parsed.font_name =
                                embedded_font_name(&font.blob.data, font.blob.index, None);
                            parsed
                        }
                        None => continue, // `font_for` already checked it parses
                    }
                }
            };
            doc.resources
                .fonts
                .map
                .insert(font.id, PdfFont::new(parsed));
        }
    }
}

/// The name a PDF gives an embedded font: the face's PostScript name, which
/// readers list and preflight tools match, after the six-letter tag that marks
/// a subset (ISO 32000-1, 9.6.4). The tag follows the glyphs, so two different
/// subsets of one face are told apart. `None` for a face without a name.
pub(super) fn embedded_font_name(data: &[u8], index: u32, subset: Option<&[u16]>) -> Option<String> {
    use std::hash::{Hash, Hasher};
    let face = ttf_parser::Face::parse(data, index).ok()?;
    let named = |id| {
        face.names()
            .into_iter()
            .filter(|name| name.name_id == id)
            .find_map(|name| name.to_string())
    };
    let name: String = named(ttf_parser::name_id::POST_SCRIPT_NAME)
        .or_else(|| named(ttf_parser::name_id::FULL_NAME))?
        .chars()
        .filter(|c| c.is_ascii_graphic() && !"()<>[]{}/%#+".contains(*c))
        .collect();
    if name.is_empty() {
        return None;
    }
    let Some(gids) = subset else {
        return Some(name);
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (&name, gids).hash(&mut hasher);
    let mut hash = hasher.finish();
    let tag: String = std::iter::repeat_with(|| {
        let letter = char::from(b'A' + (hash % 26) as u8);
        hash /= 26;
        letter
    })
    .take(6)
    .collect();
    Some(format!("{tag}+{name}"))
}

/// A [`ParsedFont`] for `bytes` that carries the face's real glyph advances
/// and metrics.
///
/// printpdf without `text_layout` builds `/W` from `ParsedFont::glyph_widths`
/// (scaled by `units_per_em`), but its `from_bytes` stub leaves that map
/// empty and assumes 1000 units per em, so every glyph went out with width 0
/// and PDF readers split visible TrueType text into one "word" per letter.
fn parsed_with_widths(bytes: Vec<u8>, index: u32) -> Option<ParsedFont> {
    let face = ttf_parser::Face::parse(&bytes, index).ok()?;
    let widths: std::collections::BTreeMap<u16, u16> = (0..face.number_of_glyphs())
        .map(|g| (g, face.glyph_hor_advance(ttf_parser::GlyphId(g)).unwrap_or(0)))
        .collect();
    let units_per_em = face.units_per_em().max(1);
    // The descriptor's /Ascent and /Descent are glyph-space (1000 per em);
    // printpdf writes `FontMetrics` as given, so scale from font units.
    let per_mille = |v: i16| (i32::from(v) * 1000 / i32::from(units_per_em)) as i16;
    let metrics = printpdf::FontMetrics {
        ascent: per_mille(face.ascender()),
        descent: per_mille(face.descender()),
    };
    Some(ParsedFont::with_glyph_data(
        bytes,
        index,
        None,
        std::collections::BTreeMap::new(),
        widths,
        units_per_em,
        metrics,
    ))
}

/// `blob`'s face reduced to `gids` (glyph 0 first), keeping the hinting tables
/// a tricky CJK face (DFKai-SB, MingLiU) needs to draw its strokes in place.
fn subset_font(blob: &crate::scene::text::ttf_glyph::FontBlob, gids: &[u16]) -> Option<Vec<u8>> {
    use allsorts::binary::read::ReadScope;
    use allsorts::font_data::FontData;
    use allsorts::subset::{subset, CmapTarget, SubsetProfile};

    let font = ReadScope::new(&blob.data).read::<FontData<'_>>().ok()?;
    let provider = font.table_provider(blob.index as usize).ok()?;
    subset(
        &provider,
        gids,
        &SubsetProfile::Pdf,
        CmapTarget::Unrestricted,
    )
    .ok()
}

/// Rewrite the glyph ids shown in font `id` through `remap` (original → subset).
fn renumber_glyphs(
    pages: &mut [PdfPage],
    id: &FontId,
    remap: &std::collections::HashMap<u16, u16>,
) {
    for page in pages {
        let mut in_font = false;
        for op in &mut page.ops {
            match op {
                Op::SetFont { font, .. } => {
                    in_font = matches!(font, PdfFontHandle::External(fid) if fid == id);
                }
                Op::ShowText { items } if in_font => {
                    for item in items {
                        if let TextItem::GlyphIds(codepoints) = item {
                            for codepoint in codepoints {
                                if let Some(&gid) = remap.get(&codepoint.gid) {
                                    codepoint.gid = gid;
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// Text matrix that lays the embedded glyph exactly over its SDF quad.
///
/// The quad maps the glyph's 9-unit tile rect `pmin .. pmin + size` onto the
/// world corners `bl`/`br`/`tl`; the outline was normalised font-unit × `k`,
/// so one em (`units_per_em` font units) spans `k · units_per_em` 9-units.
/// With `Tf` size 1 a text-space unit is one em, which this matrix carries to
/// sheet points under the page's CTM — the same space the wire pass draws in.
/// An outline scaled and moved along the line takes the glyph with it.
#[allow(clippy::too_many_arguments)]
pub(super) fn glyph_text_matrix(
    source: &crate::scene::text::ttf_glyph::GlyphSource,
    pmin: [f32; 2],
    size: [f64; 2],
    bl: [f64; 2],
    br: [f64; 2],
    tl: [f64; 2],
    ox: f64,
    oy: f64,
) -> [f32; 6] {
    let em = source.k as f64 * source.units_per_em.max(1) as f64;
    let (sx, sy) = (size[0], size[1]);
    // World displacement per 9-unit along the glyph's x and y axes.
    let ex = [(br[0] - bl[0]) / sx, (br[1] - bl[1]) / sx];
    let ey = [(tl[0] - bl[0]) / sy, (tl[1] - bl[1]) / sy];
    let [along, shift] = source.along.map(f64::from);
    // Glyph origin (9-unit 0,0 = pen position on the baseline) in world space.
    let (px, py) = (pmin[0] as f64 - shift, pmin[1] as f64);
    let origin = [
        bl[0] - px * ex[0] - py * ey[0],
        bl[1] - px * ex[1] - py * ey[1],
    ];
    let pt = MM_TO_PT as f64;
    [
        (ex[0] * along * em * pt) as f32,
        (ex[1] * along * em * pt) as f32,
        (ey[0] * em * pt) as f32,
        (ey[1] * em * pt) as f32,
        ((origin[0] + ox) * pt) as f32,
        ((origin[1] + oy) * pt) as f32,
    ]
}

/// One glyph as a text object: font `font` at size 1, positioned by `matrix`.
/// The character rides along as the glyph's Unicode so the text is searchable.
fn push_glyph_text(ops: &mut Vec<Op>, font: FontId, gid: u16, ch: char, matrix: [f32; 6]) {
    ops.push(Op::StartTextSection);
    ops.push(Op::SetFont {
        font: PdfFontHandle::External(font),
        size: Pt(1.0),
    });
    ops.push(Op::SetTextMatrix {
        matrix: TextMatrix::Raw(matrix),
    });
    ops.push(Op::ShowText {
        items: vec![TextItem::GlyphIds(vec![Codepoint {
            gid,
            offset: 0.0,
            cid: Some(ch.to_string()),
        }])],
    });
    ops.push(Op::EndTextSection);
}

/// Everything searchable in an exported file: the raw bytes (printpdf
/// leaves small content streams uncompressed) plus any zlib streams that
/// decode to mostly-printable text, so the assertions hold either way.
#[cfg(all(any(test, feature = "test-hooks"), not(target_arch = "wasm32")))]
pub fn pdf_stream_text(bytes: &[u8]) -> String {
    use std::io::Read as _;
    let mut text = String::from_utf8_lossy(bytes).into_owned();
    for start in 0..bytes.len().saturating_sub(2) {
        // zlib streams start with a 2-byte header: deflate method, valid check.
        let (cmf, flg) = (bytes[start], bytes[start + 1]);
        if cmf & 0x0f != 8 || !((cmf as u16) << 8 | flg as u16).is_multiple_of(31) {
            continue;
        }
        let mut decoded = Vec::new();
        if flate2::read::ZlibDecoder::new(&bytes[start..])
            .read_to_end(&mut decoded)
            .is_ok()
            && decoded.len() > 32
        {
            let printable = decoded
                .iter()
                .filter(|&&b| matches!(b, b'\n' | b'\r' | b'\t' | 32..=126))
                .count();
            if printable * 10 >= decoded.len() * 9 {
                text.push_str(&String::from_utf8_lossy(&decoded));
            }
        }
    }
    text
}
