//! A Quick Profile chart on paper: the chart is a list of [`Mark`]s (lines,
//! dots and text in points, y down from the top of the page), written here
//! as a one-page vector PDF or as SVG (which the application turns into a
//! picture). Text the PDF's standard font cannot write (Korean names, for
//! example) is set in a system font that has it, embedded as a subset.

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream, StringFormat};
use std::collections::{BTreeSet, HashMap};

/// How a text sits on its point across: its start, middle or end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// One thing drawn. Colours are RGBA from 0 to 1; on paper a colour with
/// alpha below 1 is mixed with white.
#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    Line { points: Vec<[f32; 2]>, color: [f32; 4], width: f32 },
    Dot { at: [f32; 2], radius: f32, color: [f32; 4] },
    /// Squares `side` wide centred on each of `at`, filled: the points of a
    /// point cloud of one colour.
    Squares { at: Vec<[f32; 2]>, side: f32, color: [f32; 4] },
    /// `at` is the middle of the text's height.
    Text { at: [f32; 2], text: String, size: f32, color: [f32; 4], align: Align },
}

impl Mark {
    /// The same mark moved by `by`.
    pub fn moved(mut self, by: [f32; 2]) -> Mark {
        let shift = |p: &mut [f32; 2]| {
            p[0] += by[0];
            p[1] += by[1];
        };
        match &mut self {
            Mark::Line { points, .. } | Mark::Squares { at: points, .. } => points.iter_mut().for_each(shift),
            Mark::Dot { at, .. } | Mark::Text { at, .. } => shift(at),
        }
        self
    }
}

/// Paper sizes, landscape, in points.
pub const A4: [f32; 2] = [842.0, 595.0];
pub const A3: [f32; 2] = [1191.0, 842.0];

/// About how wide `text` is in Helvetica (or Arial) of `size`.
pub fn text_width(text: &str, size: f32) -> f32 {
    text.chars().map(|c| if c == ' ' { 0.28 } else if c.is_ascii_uppercase() { 0.67 } else { 0.55 }).sum::<f32>() * size
}

fn on_white(c: [f32; 4]) -> [f32; 3] {
    let mix = |v: f32| (v * c[3] + 1.0 - c[3]).clamp(0.0, 1.0);
    [mix(c[0]), mix(c[1]), mix(c[2])]
}

/// `c` in WinAnsi, the encoding of the PDF's standard font, if it has it.
fn win_ansi_char(c: char) -> Option<&'static [u8]> {
    const LATIN1: [u8; 256] = {
        let mut t = [0u8; 256];
        let mut i = 0;
        while i < 256 {
            t[i] = i as u8;
            i += 1;
        }
        t
    };
    match c {
        '−' | '–' => Some(b"-"),
        '→' => Some(b"->"),
        '•' => Some(&[0x95]),
        c if (c as u32) < 0x80 || (0xA0..=0xFF).contains(&(c as u32)) => Some(std::slice::from_ref(&LATIN1[c as usize])),
        _ => None,
    }
}

/// `text` in WinAnsi; what it cannot write becomes `?`.
fn win_ansi(text: &str) -> Vec<u8> {
    text.chars().flat_map(|c| win_ansi_char(c).unwrap_or(b"?".as_slice()).iter().copied()).collect()
}

/// Fonts tried first for letters the standard font lacks.
const PREFERRED: [&str; 10] = ["Arial", "Segoe UI", "Malgun Gothic", "Microsoft YaHei", "Yu Gothic", "Nirmala UI", "Noto Sans", "Noto Sans CJK KR", "DejaVu Sans", "Arial Unicode MS"];

/// A TrueType face (data and index) of the fonts the program knows that
/// has every one of `chars`: an upright regular one of [`PREFERRED`] first.
fn face_with(chars: &BTreeSet<char>) -> Option<(Vec<u8>, u32)> {
    let db = ocs_model::text::sysfont::fontdb_snapshot();
    let rank = |f: &fontdb::FaceInfo| {
        let named = f.families.iter().filter_map(|(n, _)| PREFERRED.iter().position(|p| p.eq_ignore_ascii_case(n))).min().unwrap_or(PREFERRED.len());
        (named, f.style != fontdb::Style::Normal, (i32::from(f.weight.0) - 400).abs())
    };
    let mut faces: Vec<&fontdb::FaceInfo> = db.faces().collect();
    faces.sort_by_key(|f| rank(f));
    faces.into_iter().find_map(|f| {
        db.with_face_data(f.id, |data, index| {
            let face = ttf_parser::Face::parse(data, index).ok()?;
            (face.tables().glyf.is_some() && chars.iter().all(|c| face.glyph_index(*c).is_some())).then(|| (data.to_vec(), index))
        })
        .flatten()
    })
}

/// A face embedded for the texts the standard font cannot write: each
/// character's glyph in the subset, and the glyphs' widths per 1000 em.
struct Embedded {
    glyph: HashMap<char, u16>,
    widths: Vec<f32>,
}

impl Embedded {
    fn width(&self, text: &str, size: f32) -> f32 {
        text.chars().map(|c| self.glyph.get(&c).map_or(0.0, |g| self.widths[*g as usize])).sum::<f32>() * size / 1000.0
    }

    /// `text` as the subset's two-byte glyph numbers.
    fn encode(&self, text: &str) -> Vec<u8> {
        text.chars().flat_map(|c| self.glyph.get(&c).copied().unwrap_or(0).to_be_bytes()).collect()
    }
}

/// Embeds, as font `F2` of `doc`, a subset of a face with every character
/// of `texts`; `None` when no font the program knows has them all.
fn embed_face(doc: &mut Document, texts: &[&str]) -> Option<(Embedded, lopdf::ObjectId)> {
    let chars: BTreeSet<char> = texts.iter().flat_map(|t| t.chars()).collect();
    let (data, index) = face_with(&chars)?;
    let face = ttf_parser::Face::parse(&data, index).ok()?;
    let per_mille = 1000.0 / f32::from(face.units_per_em().max(1));
    // `.notdef` stays glyph 0; the subset numbers glyphs in list order.
    let mut gids = vec![0u16];
    let mut glyph = HashMap::new();
    let mut first_char: HashMap<u16, char> = HashMap::new();
    for c in &chars {
        let g = face.glyph_index(*c)?.0;
        let new = match gids.iter().position(|x| *x == g) {
            Some(k) => k as u16,
            None => {
                gids.push(g);
                (gids.len() - 1) as u16
            }
        };
        glyph.insert(*c, new);
        first_char.entry(new).or_insert(*c);
    }
    let widths: Vec<f32> = gids.iter().map(|g| f32::from(face.glyph_hor_advance(ttf_parser::GlyphId(*g)).unwrap_or(0)) * per_mille).collect();
    let program = {
        use allsorts::binary::read::ReadScope;
        use allsorts::font_data::FontData;
        use allsorts::subset::{subset, CmapTarget, SubsetProfile};
        let font = ReadScope::new(&data).read::<FontData<'_>>().ok()?;
        let provider = font.table_provider(index as usize).ok()?;
        subset(&provider, &gids, &SubsetProfile::Pdf, CmapTarget::Unrestricted).ok()?
    };
    let name: String = face
        .names()
        .into_iter()
        .find(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME)
        .and_then(|n| n.to_string())
        .unwrap_or_else(|| "Font".into())
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let base = format!("OCSQPR+{name}");
    let bbox = face.global_bounding_box();
    let n = |v: f32| Object::Real(v);
    let file = doc.add_object(Stream::new(dictionary! { "Length1" => program.len() as i64 }, program));
    let descriptor = doc.add_object(dictionary! {
        "Type" => "FontDescriptor",
        "FontName" => Object::Name(base.clone().into_bytes()),
        "Flags" => 32,
        "FontBBox" => vec![n(f32::from(bbox.x_min) * per_mille), n(f32::from(bbox.y_min) * per_mille), n(f32::from(bbox.x_max) * per_mille), n(f32::from(bbox.y_max) * per_mille)],
        "ItalicAngle" => 0,
        "Ascent" => n(f32::from(face.ascender()) * per_mille),
        "Descent" => n(f32::from(face.descender()) * per_mille),
        "CapHeight" => n(f32::from(face.capital_height().unwrap_or(face.ascender())) * per_mille),
        "StemV" => 80,
        "FontFile2" => file,
    });
    let cid = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "CIDFontType2",
        "BaseFont" => Object::Name(base.clone().into_bytes()),
        "CIDSystemInfo" => dictionary! { "Registry" => Object::string_literal("Adobe"), "Ordering" => Object::string_literal("Identity"), "Supplement" => 0 },
        "FontDescriptor" => descriptor,
        "CIDToGIDMap" => "Identity",
        "W" => vec![0.into(), Object::Array(widths.iter().map(|w| n(*w)).collect())],
    });
    // So the text can be searched and copied out of the PDF.
    let mut cmap = String::from("/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def /CMapName /Adobe-Identity-UCS def /CMapType 2 def 1 begincodespacerange <0000> <FFFF> endcodespacerange\n");
    let pairs: Vec<(u16, char)> = {
        let mut v: Vec<(u16, char)> = first_char.into_iter().collect();
        v.sort();
        v
    };
    for chunk in pairs.chunks(100) {
        cmap += &format!("{} beginbfchar\n", chunk.len());
        for (g, c) in chunk {
            let utf16: String = c.encode_utf16(&mut [0; 2]).iter().map(|u| format!("{u:04X}")).collect();
            cmap += &format!("<{g:04X}> <{utf16}>\n");
        }
        cmap += "endbfchar\n";
    }
    cmap += "endcmap CMapName currentdict /CMap defineresource pop end end\n";
    let to_unicode = doc.add_object(Stream::new(dictionary! {}, cmap.into_bytes()));
    let font = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type0",
        "BaseFont" => Object::Name(base.into_bytes()),
        "Encoding" => "Identity-H",
        "DescendantFonts" => vec![cid.into()],
        "ToUnicode" => to_unicode,
    });
    Some((Embedded { glyph, widths }, font))
}

/// The marks on one page `size` points wide and high, as a PDF.
pub fn pdf(marks: &[Mark], size: [f32; 2]) -> Result<Vec<u8>, String> {
    let [w, h] = size;
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
    // Texts with letters the standard font lacks: in an embedded face.
    let wide: Vec<&str> = marks.iter().filter_map(|m| if let Mark::Text { text, .. } = m { text.chars().any(|c| win_ansi_char(c).is_none()).then_some(text.as_str()) } else { None }).collect();
    let embedded = if wide.is_empty() { None } else { embed_face(&mut doc, &wide) };
    let mut fonts = dictionary! { "F1" => font };
    if let Some((_, f2)) = &embedded {
        fonts.set("F2", *f2);
    }
    let resources = doc.add_object(dictionary! { "Font" => fonts });
    let n = |v: f32| Object::Real(v);
    let rgb = |c: [f32; 4]| on_white(c).iter().map(|v| Object::Real(*v)).collect::<Vec<_>>();
    let mut ops = vec![Operation::new("J", vec![1.into()]), Operation::new("j", vec![1.into()])];
    for mark in marks {
        match mark {
            Mark::Line { points, color, width } => {
                let Some((first, rest)) = points.split_first() else { continue };
                if rest.is_empty() {
                    continue;
                }
                ops.push(Operation::new("RG", rgb(*color)));
                ops.push(Operation::new("w", vec![n(*width)]));
                ops.push(Operation::new("m", vec![n(first[0]), n(h - first[1])]));
                for p in rest {
                    ops.push(Operation::new("l", vec![n(p[0]), n(h - p[1])]));
                }
                ops.push(Operation::new("S", vec![]));
            }
            Mark::Dot { at, radius, color } => {
                // A circle of four Bézier quarters.
                let (x, y, r) = (at[0], h - at[1], *radius);
                let k = 0.5523 * r;
                ops.push(Operation::new("rg", rgb(*color)));
                ops.push(Operation::new("m", vec![n(x + r), n(y)]));
                for [a, b, c, d, e, f] in [[x + r, y + k, x + k, y + r, x, y + r], [x - k, y + r, x - r, y + k, x - r, y], [x - r, y - k, x - k, y - r, x, y - r], [x + k, y - r, x + r, y - k, x + r, y]] {
                    ops.push(Operation::new("c", vec![n(a), n(b), n(c), n(d), n(e), n(f)]));
                }
                ops.push(Operation::new("f", vec![]));
            }
            Mark::Squares { at, side, color } => {
                if at.is_empty() {
                    continue;
                }
                ops.push(Operation::new("rg", rgb(*color)));
                for p in at {
                    ops.push(Operation::new("re", vec![n(p[0] - side / 2.0), n(h - p[1] - side / 2.0), n(*side), n(*side)]));
                }
                ops.push(Operation::new("f", vec![]));
            }
            Mark::Text { at, text, size, color, align } => {
                let own = embedded.as_ref().filter(|_| text.chars().any(|c| win_ansi_char(c).is_none())).map(|(e, _)| e);
                let wide = own.map_or_else(|| text_width(text, *size), |e| e.width(text, *size));
                let x = at[0] - match align {
                    Align::Left => 0.0,
                    Align::Center => wide / 2.0,
                    Align::Right => wide,
                };
                ops.push(Operation::new("BT", vec![]));
                ops.push(Operation::new("Tf", vec![if own.is_some() { "F2" } else { "F1" }.into(), n(*size)]));
                ops.push(Operation::new("rg", rgb(*color)));
                ops.push(Operation::new("Td", vec![n(x), n(h - at[1] - 0.35 * size)]));
                let shown = match own {
                    Some(e) => Object::String(e.encode(text), StringFormat::Hexadecimal),
                    None => Object::string_literal(win_ansi(text)),
                };
                ops.push(Operation::new("Tj", vec![shown]));
                ops.push(Operation::new("ET", vec![]));
            }
        }
    }
    let content = Content { operations: ops }.encode().map_err(|e| e.to_string())?;
    let contents = doc.add_object(Stream::new(dictionary! {}, content));
    let page = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages,
        "Contents" => contents,
        "Resources" => resources,
        "MediaBox" => vec![0.into(), 0.into(), n(w), n(h)],
    });
    doc.objects.insert(pages, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }));
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// The marks on a white page `size` wide and high, as SVG.
pub fn svg(marks: &[Mark], size: [f32; 2]) -> String {
    use std::fmt::Write;
    let colour = |c: [f32; 4]| {
        let [r, g, b] = on_white(c).map(|v| (v * 255.0).round() as u8);
        format!("#{r:02x}{g:02x}{b:02x}")
    };
    let escape = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let [w, h] = size;
    let mut out = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\"><rect width=\"{w}\" height=\"{h}\" fill=\"#ffffff\"/>");
    for mark in marks {
        let _ = match mark {
            Mark::Line { points, color, width } => {
                let pts: Vec<String> = points.iter().map(|p| format!("{:.2},{:.2}", p[0], p[1])).collect();
                write!(out, "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{width}\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/>", pts.join(" "), colour(*color))
            }
            Mark::Squares { at, side, color } if !at.is_empty() => {
                let d: String = at.iter().map(|p| format!("M{:.2} {:.2}h{side}v{side}h-{side}z", p[0] - side / 2.0, p[1] - side / 2.0)).collect();
                write!(out, "<path d=\"{d}\" fill=\"{}\"/>", colour(*color))
            }
            Mark::Squares { .. } => Ok(()),
            Mark::Dot { at, radius, color } => write!(out, "<circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{radius}\" fill=\"{}\"/>", at[0], at[1], colour(*color)),
            Mark::Text { at, text, size, color, align } => {
                let anchor = match align {
                    Align::Left => "start",
                    Align::Center => "middle",
                    Align::Right => "end",
                };
                write!(out, "<text x=\"{:.2}\" y=\"{:.2}\" font-family=\"Arial, Helvetica, sans-serif\" font-size=\"{size}\" fill=\"{}\" text-anchor=\"{anchor}\">{}</text>", at[0], at[1] + 0.35 * size, colour(*color), escape(text))
            }
        };
    }
    out.push_str("</svg>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks() -> Vec<Mark> {
        vec![
            Mark::Line { points: vec![[10.0, 10.0], [100.0, 50.0]], color: [0.0, 0.0, 1.0, 1.0], width: 1.5 },
            Mark::Dot { at: [50.0, 50.0], radius: 2.0, color: [0.0, 0.0, 0.0, 0.5] },
            Mark::Text { at: [20.0, 80.0], text: "Design A−B <1>".into(), size: 10.0, color: [0.0, 0.0, 0.0, 1.0], align: Align::Center },
            Mark::Squares { at: vec![[30.0, 30.0], [40.0, 31.0]], side: 1.0, color: [1.0, 0.0, 0.0, 1.0] },
        ]
    }

    #[test]
    fn a_pdf_page_of_the_marks() {
        let bytes = pdf(&marks(), A4).unwrap();
        assert!(bytes.starts_with(b"%PDF-1.5"));
        let doc = Document::load_mem(&bytes).unwrap();
        let pages = doc.get_pages();
        assert_eq!(pages.len(), 1);
        let page = *pages.values().next().unwrap();
        let ops = Content::decode(&doc.get_page_content(page)).unwrap().operations;
        let find = |name: &str| ops.iter().filter(|o| o.operator == name).map(|o| o.operands.iter().map(|v| v.as_float().unwrap_or(f32::NAN)).collect::<Vec<f32>>()).collect::<Vec<_>>();
        // Drawn as vectors, y up from the bottom of the page.
        assert_eq!(find("m")[0], [10.0, 585.0]);
        assert_eq!(find("l")[0], [100.0, 545.0]);
        assert_eq!(find("c").len(), 4);
        let shown: Vec<&Object> = ops.iter().filter(|o| o.operator == "Tj").map(|o| &o.operands[0]).collect();
        assert_eq!(shown[0].as_str().unwrap(), b"Design A-B <1>");
        // Half black on white is grey.
        assert_eq!(find("rg")[0], [0.5, 0.5, 0.5]);
        // The cloud's points: a square each, filled together.
        assert_eq!(find("re"), [[29.5, 564.5, 1.0, 1.0], [39.5, 563.5, 1.0, 1.0]]);
        assert_eq!(find("rg")[2], [1.0, 0.0, 0.0]);
    }

    #[test]
    fn svg_of_the_marks() {
        let s = svg(&marks(), [200.0, 100.0]);
        assert!(s.contains("points=\"10.00,10.00 100.00,50.00\"") && s.contains("stroke=\"#0000ff\""));
        assert!(s.contains("text-anchor=\"middle\">Design A−B &lt;1&gt;</text>"));
        assert!(s.contains("fill=\"#808080\""));
        assert!(s.contains("<path d=\"M29.50 29.50h1v1h-1zM39.50 30.50h1v1h-1z\" fill=\"#ff0000\"/>"), "{s}");
    }

    #[test]
    fn marks_move_together() {
        let moved: Vec<Mark> = marks().into_iter().map(|m| m.moved([5.0, -5.0])).collect();
        assert_eq!(moved[0], Mark::Line { points: vec![[15.0, 5.0], [105.0, 45.0]], color: [0.0, 0.0, 1.0, 1.0], width: 1.5 });
    }

    /// Letters the standard font lacks come from an embedded face that has
    /// them, where the program knows one.
    #[test]
    fn letters_outside_the_standard_font_come_from_an_embedded_face() {
        let word = "Čelik 설계";
        let marks = vec![
            Mark::Text { at: [20.0, 20.0], text: word.into(), size: 10.0, color: [0.0, 0.0, 0.0, 1.0], align: Align::Left },
            Mark::Text { at: [20.0, 40.0], text: "Design".into(), size: 10.0, color: [0.0, 0.0, 0.0, 1.0], align: Align::Left },
        ];
        let bytes = pdf(&marks, A4).unwrap();
        let doc = Document::load_mem(&bytes).unwrap();
        let page = *doc.get_pages().values().next().unwrap();
        let ops = Content::decode(&doc.get_page_content(page)).unwrap().operations;
        let shown: Vec<&Object> = ops.iter().filter(|o| o.operator == "Tj").map(|o| &o.operands[0]).collect();
        assert_eq!(shown[1].as_str().unwrap(), b"Design");
        if face_with(&word.chars().collect()).is_none() {
            // No font here has them: the standard font's `?`.
            assert_eq!(shown[0].as_str().unwrap(), b"?elik ??");
            return;
        }
        let has = |text: &[u8]| bytes.windows(text.len()).any(|w| w == text);
        assert!(has(b"Identity-H") && has(b"FontFile2") && has(b"ToUnicode"));
        let glyphs = shown[0].as_str().unwrap();
        assert_eq!(glyphs.len(), 2 * word.chars().count());
        // Every letter has its glyph (0 is the missing glyph); the space too.
        assert!(glyphs.chunks(2).all(|g| g != [0, 0]), "{glyphs:?}");
    }
}
