//! The room each letter takes in the fonts that drawings commonly name. Text
//! in one of them that this computer does not have is drawn in another font,
//! and with this it keeps the length its author saw, letter by letter.
//!
//! The widths come from fonts, data and standards that anyone may use and whose
//! letters are as wide as those of the font that is named; where there is none, from
//! the free font that comes nearest. `known_fonts.txt` says which for every name, and
//! `known_fonts.bin` holds them: the ignored test `write_the_table` below makes the
//! second of the first.

use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

use super::lff::Glyph;
use super::sysfont;
use super::ttf_glyph::is_full_width;

static DATA: &[u8] = include_bytes!("../../../../assets/fonts/known_fonts.bin");

/// Steps to a glyph unit (a ninth of the text height) of the blank before and
/// after a letter's ink, and the one of a letter without ink.
const BLANK_STEPS: f32 = 20.0;
const NO_INK: i8 = i8::MIN;

/// The one that stands for every ideograph and syllable of East Asia: they are
/// all as wide in a font.
const IDEOGRAPH: char = '中';

/// The row of a name that goes without widths.
const NO_ROW: u16 = u16::MAX;

/// A font that drawings name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KnownFont {
    /// Where its letters are; `None` for a typeface known by its name alone.
    row: Option<u16>,
    /// How wide they are next to the ones there, in ten-thousandths.
    wide: u16,
    /// Its letters are outlines, not the strokes of an SHX font.
    pub is_typeface: bool,
    /// They are those of an italic.
    pub is_italic: bool,
    is_east_asian: bool,
}

/// What a letter takes along the line, in glyph units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub advance: f32,
    /// Where its ink starts and ends.
    pub ink: Option<[f32; 2]>,
}

/// How the letter of another font moves along the line into that room: its
/// points times `scale` plus `shift`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub scale: f32,
    pub shift: f32,
    pub advance: f32,
    /// The letter is a blank in the font.
    pub is_blank: bool,
}

struct Table {
    characters: HashMap<char, usize>,
    fonts: HashMap<String, KnownFont>,
    /// The files of the typefaces, each with the name of the one it is of, in
    /// its style.
    files: HashMap<String, String>,
    /// By row, the glyph units an advance counts in.
    units: Vec<f32>,
    /// By row, then by character; 0 for one it does not tell of.
    advances: Vec<u16>,
    before: Vec<i8>,
    after: Vec<i8>,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut data = Vec::new();
        flate2::read::ZlibDecoder::new(DATA)
            .read_to_end(&mut data)
            .expect("the table comes with the program");
        read(&data).expect("the table comes with the program")
    })
}

/// The number of characters and their codes; that of names, each with its
/// length, its row, how wide it is and whether it is of East Asia; that of font
/// files, each with the typeface it is of; that of rows and their units; then the
/// advances and the blanks before and after, row by row. Numbers take two bytes,
/// units four, the low one first.
fn read(data: &[u8]) -> Option<Table> {
    fn take<'a>(rest: &mut &'a [u8], len: usize) -> Option<&'a [u8]> {
        let (head, tail) = rest.split_at_checked(len)?;
        *rest = tail;
        Some(head)
    }
    fn numbers(rest: &mut &[u8], count: usize) -> Option<Vec<u16>> {
        let bytes = take(rest, 2 * count)?.chunks_exact(2);
        Some(bytes.map(|b| u16::from_le_bytes([b[0], b[1]])).collect())
    }
    fn text(rest: &mut &[u8]) -> Option<String> {
        let len = usize::from(take(rest, 1)?[0]);
        Some(std::str::from_utf8(take(rest, len)?).ok()?.to_string())
    }
    let mut rest = data;
    let one = |rest: &mut &[u8]| numbers(rest, 1).map(|n| n[0]);
    let count = usize::from(one(&mut rest)?);
    let codes = numbers(&mut rest, count)?;
    let characters = codes.iter().zip(0..);
    let characters =
        characters.filter_map(|(code, at)| Some((char::from_u32((*code).into())?, at)));
    let mut names = HashMap::new();
    for _ in 0..one(&mut rest)? {
        let name = text(&mut rest)?;
        let font = KnownFont {
            row: Some(one(&mut rest)?).filter(|row| *row != NO_ROW),
            wide: one(&mut rest)?,
            is_typeface: !name.ends_with(".shx"),
            is_italic: sysfont::split_style(&name).2,
            is_east_asian: take(&mut rest, 1)?[0] != 0,
        };
        names.insert(name, font);
    }
    let mut files = HashMap::new();
    for _ in 0..one(&mut rest)? {
        files.insert(text(&mut rest)?, text(&mut rest)?);
    }
    let rows = usize::from(one(&mut rest)?);
    let units = take(&mut rest, 4 * rows)?.chunks_exact(4);
    let units = units
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    let cells = rows * count;
    let advances = numbers(&mut rest, cells)?;
    let mut blanks = || Some(take(&mut rest, cells)?.iter().map(|b| *b as i8).collect());
    Some(Table {
        characters: characters.collect(),
        fonts: names,
        files,
        units,
        advances,
        before: blanks()?,
        after: blanks()?,
    })
}

/// The font a name means, as [`Face::resolve`](super::font_face::Face::resolve)
/// takes it: an SHX file, a typeface with the style of a
/// [`styled_family`](sysfont::styled_family) name, or the bare name of either
/// kind of font file.
pub fn find(name: &str) -> Option<KnownFont> {
    // A name for writing in columns is that of a font of East Asia.
    if let Some(name) = name.strip_prefix('@') {
        return find(name).filter(|font| font.is_east_asian);
    }
    let fonts = &table().fonts;
    let name = name.to_lowercase();
    // A bare name is that of an SHX file first; one with a style, if an empty
    // one, is a typeface. A style it has no face for takes the room of the
    // regular one, and a bold italic that of the italic or else of the bold one.
    let (base, bold, italic) = sysfont::split_style(&name);
    let is_file = !name.contains(sysfont::STYLE_SEP);
    let file = is_file.then(|| fonts.get(&format!("{name}.shx"))).flatten();
    let one_of_both = || {
        let of = |style| fonts.get(&format!("{base}{}{style}", sysfont::STYLE_SEP));
        (bold && italic)
            .then(|| of("i").or_else(|| of("b")))
            .flatten()
    };
    let typeface = || {
        fonts
            .get(&name)
            .or_else(one_of_both)
            .or_else(|| fonts.get(base))
    };
    let of_the_file = || find(&typeface_of(&name)?);
    file.or_else(typeface).copied().or_else(of_the_file)
}

/// The typeface, in its style, that the name of a font file means, with or
/// without its extension: `arialbd` is Arial in bold, and leans too where an
/// italic is asked of it. `None` for the name of a font itself.
pub fn typeface_of(file: &str) -> Option<String> {
    if let Some(file) = file.strip_prefix('@') {
        return Some(format!("@{}", typeface_of(file)?));
    }
    let Table { fonts, files, .. } = table();
    let (file, bold, italic) = sysfont::split_style(file);
    let file = file.to_lowercase();
    let is_a_font = |end| fonts.contains_key(&format!("{file}{end}"));
    if is_a_font("") || is_a_font(".shx") {
        return None;
    }
    let of = |end| files.get(&format!("{file}{end}"));
    let ends = ["", ".ttf", ".ttc", ".otf"];
    let typeface = ends.into_iter().find_map(of)?;
    Some(sysfont::with_style(typeface, bold, italic))
}

/// The SHX font `name`, without its extension.
pub fn shx(name: &str) -> Option<KnownFont> {
    table()
        .fonts
        .get(&format!("{}.shx", name.to_lowercase()))
        .copied()
}

/// The characters the table tells the room of.
pub fn characters() -> impl Iterator<Item = char> {
    table().characters.keys().copied()
}

impl KnownFont {
    /// Whether the table tells the room of `ch` in it.
    pub fn tells(self, ch: char) -> bool {
        self.room(ch).is_some()
    }

    fn room(self, ch: char) -> Option<Room> {
        let table = table();
        let row = usize::from(self.row?);
        let of_its_kind = || {
            table
                .characters
                .get(&IDEOGRAPH)
                .filter(|_| is_full_width(ch))
        };
        let column = *table.characters.get(&ch).or_else(of_its_kind)?;
        let at = row * table.characters.len() + column;
        let wide = f32::from(self.wide) / 10_000.0;
        let advance = f32::from(*table.advances.get(at)?) * table.units[row] * wide;
        let [before, after] = [table.before[at], table.after[at]];
        let blank = |blank: i8| f32::from(blank) / BLANK_STEPS * wide;
        (advance > 0.0).then(|| Room {
            advance,
            ink: (before != NO_INK).then(|| [blank(before), advance - blank(after)]),
        })
    }

    /// The advance of its blank.
    pub fn space(self) -> Option<f32> {
        self.room(' ').map(|room| room.advance)
    }

    /// How `glyph`, the one another font draws `ch` with, takes its room here,
    /// scaled to its ink. A letter of outlines far from the `usual` scale of
    /// its font has another shape there, and stays nearer to it: a bar that
    /// draws for a loop would grow into a block, and the stem of a `1` with a
    /// foot shrink to a hair. An ideograph is as wide as any other. `None` for one
    /// the table does not tell of.
    pub fn fit(self, ch: char, glyph: &Glyph, usual: Option<f32>) -> Option<Fit> {
        let Room { advance, ink } = self.room(ch)?;
        if is_full_width(ch) {
            return Some(Fit {
                scale: if glyph.advance > 0.0 {
                    advance / glyph.advance
                } else {
                    1.0
                },
                shift: 0.0,
                advance,
                is_blank: false,
            });
        }
        let points = glyph.strokes.iter().flatten().chain(&glyph.fill_tris);
        let (from, to) = points.fold((f32::INFINITY, f32::NEG_INFINITY), |(from, to), p| {
            (from.min(p[0]), to.max(p[0]))
        });
        let (Some([left, right]), true) = (ink, from <= to) else {
            return Some(Fit {
                scale: 1.0,
                shift: 0.0,
                advance,
                is_blank: ink.is_none(),
            });
        };
        let width = to - from;
        let scale = match ((right - left) / width, usual) {
            _ if width <= 0.1 => 1.0,
            // As wide as its room holds, half a unit from each side.
            (scale, Some(usual)) if scale < 0.7 * usual => {
                scale.max((0.85 * usual).min((advance - 1.0) / width))
            }
            (scale, Some(usual)) => scale.min(1.25 * usual),
            (scale, None) => scale,
        };
        let scale = scale.max(0.25);
        let shift = (left + right - (from + to) * scale) / 2.0;
        Some(Fit {
            scale,
            shift,
            advance,
            is_blank: false,
        })
    }
}

impl Fit {
    pub fn place(self, glyph: &Glyph) -> Glyph {
        let glyph = match self.is_blank {
            true => Glyph::default(),
            false => glyph.moved(|p| [p[0] * self.scale + self.shift, p[1]]),
        };
        Glyph {
            advance: self.advance,
            ..glyph
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::lff;
    use crate::text::ttf_glyph::glyph_id;
    use std::collections::BTreeMap;
    use std::io::Write;
    use std::path::Path;

    /// A glyph of one stroke from `from` to `to`.
    fn stroke(from: f32, to: f32) -> Glyph {
        Glyph {
            strokes: vec![vec![[from, 0.0], [to, 9.0]]],
            advance: 7.0,
            ..Glyph::default()
        }
    }

    /// The L of `romans` starts further from its edge than the A, and neither
    /// touches the next letter.
    #[test]
    fn a_letter_takes_the_place_it_has_in_the_font() {
        let romans = find("ROMANS.SHX").unwrap();
        for (ch, ink, advance) in [('A', [1.0, 17.0], 18.0), ('L', [4.0, 16.0], 17.0)] {
            let glyph = romans
                .fit(ch, &stroke(-1.0, 3.0), None)
                .unwrap()
                .place(&stroke(-1.0, 3.0));
            let to_steps = |x: f32| x / 9.0 * 21.0;
            assert!(
                (to_steps(glyph.advance) - advance).abs() < 1e-3,
                "{ch}: {}",
                glyph.advance
            );
            for (point, x) in glyph.strokes[0].iter().zip(ink) {
                assert!(
                    (to_steps(point[0]) - x).abs() < 0.1,
                    "{ch}: {point:?} for {x}"
                );
            }
        }
    }

    /// The bar of another font's `I` is not stretched into its serifs, and a
    /// wide letter is not pressed into a line.
    #[test]
    fn a_letter_of_another_shape_keeps_its_middle() {
        let romans = find("romans.shx").unwrap();
        let middle = |glyph: &Glyph| (glyph.strokes[0][0][0] + glyph.strokes[0][1][0]) / 2.0;
        let bar = romans.fit('L', &stroke(2.0, 2.0), None).unwrap();
        assert_eq!(bar.scale, 1.0);
        let wide = romans.fit('I', &stroke(0.0, 8.0), None).unwrap();
        assert_eq!(wide.scale, 0.25);
        for (fit, glyph, ch) in [(bar, stroke(2.0, 2.0), 'L'), (wide, stroke(0.0, 8.0), 'I')] {
            let [from, to] = romans.room(ch).unwrap().ink.unwrap();
            assert!(
                (middle(&fit.place(&glyph)) - (from + to) / 2.0).abs() < 1e-3,
                "{ch}"
            );
        }
    }

    /// Outlines keep their stems about as thick as those of their neighbours.
    #[test]
    fn an_outline_of_another_shape_stays_near_the_usual_scale() {
        let gothic = find("Century Gothic").unwrap();
        let scale = |ch, width| {
            gothic
                .fit(ch, &stroke(0.0, width), Some(1.0))
                .unwrap()
                .scale
        };
        assert_eq!(scale('n', 1.0), 1.25);
        // Its `1` is a bar in a wide room, its `l` one in a narrow room.
        assert_eq!(scale('1', 5.0), 0.85);
        let room = gothic.room('l').unwrap();
        assert!(scale('l', 5.0) * 5.0 <= room.advance);
        // Any other takes its place to the point.
        let [from, to] = gothic.room('n').unwrap().ink.unwrap();
        assert!((scale('n', 5.0) * 5.0 - (to - from)).abs() < 1e-3);
    }

    /// The signs of a `%%` code are letters with a stroke or two more, and stand in
    /// the room of those; a marked letter goes no further than the plain one. What
    /// nobody tells of is left to the font that draws.
    #[test]
    fn a_sign_takes_the_room_of_the_letter_it_is_made_of() {
        let romans = find("romans.shx").unwrap();
        for (sign, like) in [('Ø', 'O'), ('∅', 'o'), ('±', '+')] {
            assert_eq!(romans.room(sign), romans.room(like), "{sign}");
        }
        for (marked, plain) in [('Í', 'I'), ('ñ', 'n'), ('ž', 'z')] {
            let [marked, plain] = [marked, plain].map(|ch| romans.room(ch).unwrap());
            assert_eq!(marked.advance, plain.advance);
            let [marked, plain] = [marked, plain].map(|room| room.ink.unwrap());
            assert!(
                (marked[0] + marked[1] - plain[0] - plain[1]).abs() < 0.11,
                "{marked:?} {plain:?}"
            );
        }
        assert!(!romans.tells('€') && romans.fit('€', &stroke(0.0, 8.0), None).is_none());
    }

    /// ISO 3098: letters stand three tenths of the height apart, measured on the
    /// middle of their lines, and in the middle of their room.
    #[test]
    fn the_letters_of_the_iso_fonts_go_by_the_standard() {
        let to_heights = |x: f32| x / 9.0;
        let room = |name: &str, ch| {
            let Room { advance, ink } = find(name).unwrap().room(ch).unwrap();
            let [from, to] = ink.unwrap();
            [from, to, advance].map(to_heights)
        };
        for (name, ch, right) in [
            ("isocp.shx", 'A', [0.15, 0.75, 0.9]),
            ("isocp.shx", 'i', [0.15, 0.15, 0.3]),
            ("ISOCPEUR", 'A', [0.1, 0.8, 0.9]),
            ("isoct.shx", 'A', [0.25, 0.85, 1.1]),
        ] {
            let near = room(name, ch)
                .iter()
                .zip(right)
                .all(|(a, b)| (a - b).abs() < 5e-3);
            assert!(near, "{name} {ch}: {:?} for {right:?}", room(name, ch));
        }
        let space = |name: &str| to_heights(find(name).unwrap().space().unwrap());
        assert!((space("isocp.shx") - 0.4).abs() < 1e-3 && (space("ISOCPEUR") - 0.6).abs() < 1e-3);
    }

    /// Letters take half a cell and ideographs a whole one, as they are: neither
    /// wider nor narrower than their neighbours. A western font leaves them to
    /// others.
    #[test]
    fn a_font_of_cells_has_a_room_for_ideographs() {
        let simsun = find("SimSun").unwrap();
        for (ch, cells) in [('A', 0.5), ('i', 0.5), ('°', 1.0), ('图', 1.0), ('。', 1.0)] {
            let advance = simsun.room(ch).unwrap().advance / 9.0;
            assert!(
                (advance - cells * 10.0 / 7.0).abs() < 1e-3,
                "{ch}: {advance}"
            );
        }
        let fits = [stroke(1.0, 2.0), stroke(0.0, 7.0)].map(|glyph| simsun.fit('图', &glyph, None));
        assert_eq!(fits[0], fits[1]);
        assert!(!find("Arial").unwrap().tells('图'));
    }

    /// No free font has the widths of these. They go by the nearest one of their kind,
    /// for what stands in is far wider or narrower.
    #[test]
    fn a_typeface_without_a_free_twin_goes_by_the_nearest_one() {
        let wide = |name: &str| {
            let font = find(name).unwrap_or_else(|| panic!("{name}"));
            let rooms = "PLANTA general 120"
                .chars()
                .map(|ch| font.room(ch).expect(name));
            rooms.map(|room| room.advance).sum::<f32>()
        };
        for name in [
            "Swis721 Cn BT",
            "Bahnschrift Condensed",
            "Impact",
            "Franklin Gothic Demi Cond",
        ] {
            assert!(wide(name) < 0.9 * wide("Arial"), "{name}");
        }
        assert!(wide("Verdana") > 1.05 * wide("Arial") && wide("Arial Black") > wide("Verdana"));
        assert!(wide("Consolas") < 0.9 * wide("Courier New"));
        let [narrow, wide] = ['i', 'W'].map(|ch| find("Consolas").unwrap().room(ch).unwrap());
        assert_eq!(narrow.advance, wide.advance);
    }

    /// An SHX font, a typeface of the same name and the file of one.
    #[test]
    fn a_font_is_found_by_any_name_a_drawing_gives_it() {
        let font = |name: &str| find(name).unwrap_or_else(|| panic!("{name}"));
        for name in ["RomanS", "romans.shx"] {
            assert!(!font(name).is_typeface, "{name}");
        }
        let typeface = font("RomanS\u{2}");
        assert!(typeface.is_typeface);
        assert_eq!(font("Arial Narrow"), font("ARIALN.TTF"));
        assert_eq!(font("Arial Narrow\u{2}bi"), font("arialnbi"));
        for (name, same) in [
            ("Arial Unicode MS", "@Arial Unicode MS"),
            ("SimSun", "宋体"),
            ("MS PGothic", "@ＭＳ Ｐゴシック"),
            ("Malgun Gothic\u{2}b", "맑은 고딕\u{2}b"),
        ] {
            assert_eq!(font(name), font(same), "{same}");
        }
        assert_ne!(font("Arial Narrow"), font("Arial Narrow\u{2}b"));
        // It has no bold of its own.
        assert_eq!(typeface, font("RomanS\u{2}b"));
        // Nor this one a bold italic: its bold leans.
        assert_eq!(font("Tahoma\u{2}bi"), font("Tahoma\u{2}b"));
        assert_ne!(font("Tahoma\u{2}bi"), font("Tahoma\u{2}i"));
        // Known as a typeface, by its name alone.
        assert!(font("MS Gothic").is_typeface && !font("MS Gothic").tells('A'));
        // The symbols of `gdt` are drawn at the size of OCS's own.
        for name in ["gdt", "gdt.shx", "nowhere", "nowhere.shx", "@Arial"] {
            assert!(find(name).is_none(), "{name}");
        }
    }

    /// A style may name the file of a face alone, and that says which face it is.
    #[test]
    fn a_font_file_means_a_typeface_in_a_style() {
        for (file, typeface) in [
            ("ArialBD.ttf", "arial\u{2}b"),
            ("couri", "courier new\u{2}i"),
            ("cambriaz", "cambria\u{2}bi"),
            ("romab___", "romantic\u{2}b"),
            ("techb___", "technicbold\u{2}"),
            ("msgothic", "ms gothic\u{2}"),
            ("@msgothic", "@ms gothic\u{2}"),
            ("arial.ttf\u{2}b", "arial\u{2}b"),
            ("arialbd\u{2}b", "arial\u{2}b"),
            ("arialbd\u{2}i", "arial\u{2}bi"),
        ] {
            assert_eq!(typeface_of(file).as_deref(), Some(typeface), "{file}");
        }
        // Names of fonts themselves, an SHX one too, and one that nobody knows.
        for name in [
            "arial",
            "Arial\u{2}b",
            "romans",
            "txt.shx",
            "nowhere",
            "nowhere.ttf",
        ] {
            assert_eq!(typeface_of(name), None, "{name}");
        }
    }

    /// The list of the names, and of the fonts that their widths come from.
    const LIST: &str = include_str!("../../../../assets/fonts/known_fonts.txt");

    /// The styles of a font, as the end of its name says them.
    const STYLES: [&str; 4] = ["", "b", "i", "bi"];

    /// A line of names of the list, which mean fonts of the same letters.
    struct Entry {
        /// The line in brackets above it.
        source: &'static str,
        names: Vec<&'static str>,
        is_east_asian: bool,
        /// Their own files, by style; none for those of the source.
        files: Vec<&'static str>,
        heights: Vec<f32>,
    }

    fn list() -> Vec<Entry> {
        let mut source = "";
        let mut entries = Vec::new();
        let lines = LIST
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'));
        for line in lines {
            if let Some(line) = line.strip_prefix('[') {
                source = line.strip_suffix(']').expect("a line in brackets");
                continue;
            }
            let mut parts = line.split('|').map(str::trim);
            let names = parts.next().unwrap_or_default();
            entries.push(Entry {
                source,
                names: names.trim_start_matches(['@', '~']).split(", ").collect(),
                is_east_asian: names.starts_with('@'),
                files: parts
                    .next()
                    .unwrap_or_default()
                    .split_whitespace()
                    .collect(),
                heights: parts
                    .flat_map(str::split_whitespace)
                    .map(|height| height.parse().expect("a height"))
                    .collect(),
            });
        }
        entries
    }

    /// The font files a line in brackets names, by style; none for the other
    /// sources.
    fn outline_files(source: &'static str) -> [Option<&'static str>; 4] {
        let is_font = |file: &str| [".ttf", ".otf"].iter().any(|end| file.contains(end));
        let mut files = source.split_whitespace();
        let is_cells = source.starts_with("cells ");
        [(); 4].map(|()| files.next().filter(|file| is_font(file) && !is_cells))
    }

    /// Whether the letters of `source` are there in each style.
    fn styles(source: &'static str) -> [bool; 4] {
        match outline_files(source).map(|file| file.is_some()) {
            [false, false, false, false] => [!source.is_empty(), false, false, false],
            styles => styles,
        }
    }

    /// The file of `entry` in each style, those of its source by default.
    fn own_files(entry: &Entry) -> [Option<String>; 4] {
        let of_the_source = outline_files(entry.source);
        [0, 1, 2, 3].map(|style| {
            let file = match entry.files.is_empty() {
                true => of_the_source[style],
                false => entry.files.get(style).copied(),
            };
            let file = file.filter(|file| *file != "-")?.split('@').next()?;
            Some(file.to_lowercase())
        })
    }

    /// The names the table has for `entry`, each with the style its letters are of.
    fn names(entry: &Entry) -> Vec<(String, usize)> {
        let (there, files) = (styles(entry.source), own_files(entry));
        let mut names = Vec::new();
        for name in &entry.names {
            names.push((name.to_string(), 0));
            for style in (1..4).filter(|style| there[*style] && files[*style].is_some()) {
                names.push((
                    format!("{name}{}{}", sysfont::STYLE_SEP, STYLES[style]),
                    style,
                ));
            }
        }
        names
    }

    /// The font files of `entries`, each with the typeface it is of, in its style.
    /// That of a variable font is there once for all its weights.
    fn files(entries: &[Entry]) -> BTreeMap<String, String> {
        let mut files = BTreeMap::new();
        for entry in entries {
            for (file, end) in own_files(entry).into_iter().zip(STYLES) {
                let typeface = format!("{}{}{end}", entry.names[0], sysfont::STYLE_SEP);
                file.map(|file| files.entry(file).or_insert(typeface));
            }
        }
        files
    }

    /// Nothing is in the table that the list does not name with its source.
    #[test]
    fn the_table_holds_what_the_list_says() {
        let table = table();
        let entries = list();
        let mut listed = 0;
        for entry in &entries {
            for (name, _) in names(entry) {
                let font = table.fonts.get(&name).unwrap_or_else(|| panic!("{name}"));
                assert_eq!(font.row.is_some(), !entry.source.is_empty(), "{name}");
                listed += 1;
            }
        }
        assert_eq!(
            table.fonts.len(),
            listed,
            "a name is there twice, or in the table alone"
        );
        let files: HashMap<_, _> = files(&entries).into_iter().collect();
        assert_eq!(table.files, files);
        for (file, typeface) in &table.files {
            let font = find(typeface).unwrap_or_else(|| panic!("{typeface}"));
            assert_eq!(find(file), Some(font), "{file}");
        }
        let mut sources: Vec<&str> = entries.iter().map(|entry| entry.source).collect();
        sources.dedup();
        let rows = sources
            .iter()
            .map(|source| styles(source).iter().filter(|is| **is).count());
        assert_eq!(table.units.len(), rows.sum::<usize>());
    }

    /// The letters, signs and digits of the western scripts, and an ideograph.
    fn all_characters() -> Vec<char> {
        let runs = [
            ' '..='~',
            '\u{A0}'..='\u{17F}',
            '\u{384}'..='\u{3CE}',
            '\u{401}'..='\u{45F}',
            '\u{2010}'..='\u{2044}',
            IDEOGRAPH..=IDEOGRAPH,
        ];
        let signs = "€№™\u{2126}←↑→↓∂∅∆√∞≈≠≤≥";
        runs.into_iter().flatten().chain(signs.chars()).collect()
    }

    /// The letters with a mark, after the plain one.
    const MARKED: &str = "AÀÁÂÃÄÅĀĂĄ CÇĆĈĊČ DĎĐ EÈÉÊËĒĔĖĘĚ GĜĞĠĢ HĤĦ IÌÍÎÏĨĪĬĮİ JĴ KĶ \
        LĹĻĽŁ NÑŃŅŇ OÒÓÔÕÖŌŎŐ RŔŖŘ SŚŜŞŠ TŢŤŦ UÙÚÛÜŨŪŬŮŰŲ WŴ YÝŶŸ ZŹŻŽ \
        aàáâãäåāăą cçćĉċč dďđ eèéêëēĕėęě gĝğġģ hĥħ iìíîïĩīĭįı jĵ kķ lĺļľł \
        nñńņň oòóôõöōŏő rŕŗř sśŝşš tţťŧ uùúûüũūŭůűų wŵ yýÿŷ zźżž";

    /// The letters of a font, in heights of its capitals.
    struct Letters {
        /// What its advances count in.
        step: f32,
        /// How high a capital stands, in ems.
        capital: f32,
        rooms: HashMap<char, Room>,
    }

    /// Where the strokes of a letter start and end, in text heights.
    fn extent(glyph: Option<&Glyph>) -> Option<[f32; 2]> {
        let points = || {
            glyph
                .into_iter()
                .flat_map(|glyph| glyph.strokes.iter().flatten())
        };
        let [from, to] = [
            points().map(|p| p[0]).fold(f32::INFINITY, f32::min),
            points().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max),
        ];
        (from <= to).then_some([from / 9.0, to / 9.0])
    }

    /// The letters of the outline font `name`, which may ask for a weight.
    fn outlines(folder: &Path, name: &str) -> Letters {
        struct Unseen;
        impl ttf_parser::OutlineBuilder for Unseen {
            fn move_to(&mut self, _: f32, _: f32) {}
            fn line_to(&mut self, _: f32, _: f32) {}
            fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
            fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
            fn close(&mut self) {}
        }
        let (file, weight) = name.split_once('@').unwrap_or((name, ""));
        let data =
            std::fs::read(folder.join(file)).unwrap_or_else(|error| panic!("{file}: {error}"));
        let mut face = ttf_parser::Face::parse(&data, 0).unwrap();
        if let Ok(weight) = weight.parse() {
            face.set_variation(ttf_parser::Tag::from_bytes(b"wght"), weight)
                .unwrap();
        }
        let bounds = |id| face.outline_glyph(id, &mut Unseen);
        let capital = f32::from(bounds(glyph_id(&face, 'A').unwrap()).unwrap().y_max);
        let room = |ch: char| {
            let id = glyph_id(&face, ch)?;
            let ink = bounds(id).map(|ink| [ink.x_min, ink.x_max].map(|x| f32::from(x) / capital));
            let advance = f32::from(face.glyph_hor_advance(id)?) / capital;
            Some((ch, Room { advance, ink }))
        };
        let mut rooms: HashMap<char, Room> =
            all_characters().into_iter().filter_map(room).collect();
        // Few typefaces have the diameter sign, for which the `Ø` draws.
        if let Some(room) = rooms.get(&'Ø').copied() {
            rooms.insert('∅', room);
        }
        Letters {
            step: 1.0 / capital,
            capital: capital / f32::from(face.units_per_em()),
            rooms,
        }
    }

    /// The letters of a file of Hershey's. A line has the number of a letter, how
    /// many pairs of characters follow and those: where its room starts and ends,
    /// then its points, ` R` for the pen going up. The first letter is the blank and
    /// the others follow ASCII; twenty-one steps are a text height, and the blank
    /// is that wide. The font `drawn` has the marked letters. With `apart` they start
    /// at the left end of their room, that many steps from the next one or more.
    fn hershey(data: &str, apart: Option<f32>, drawn: &lff::Font) -> Letters {
        let mut rooms = HashMap::new();
        for (ch, line) in (' '..='~').zip(data.lines()) {
            let (room, points) = line.as_bytes()[8..].split_at(2);
            let [from, to] = [room[0], room[1]].map(f32::from);
            let points = points.chunks_exact(2).filter(|point| *point != b" R");
            let points = points.map(|point| (f32::from(point[0]) - from) / 21.0);
            let ends = [
                points.clone().fold(f32::INFINITY, f32::min),
                points.fold(f32::NEG_INFINITY, f32::max),
            ];
            let (start, width) = (ends[0], ends[1] - ends[0]);
            let advance = (to - from) / 21.0;
            let room = match apart {
                _ if ch == ' ' => Room {
                    advance: 1.0,
                    ink: None,
                },
                None => Room {
                    advance,
                    ink: Some(ends),
                },
                Some(apart) => Room {
                    advance: advance.max(width + apart / 21.0),
                    ink: Some(ends.map(|end| end - start)),
                },
            };
            rooms.insert(ch, room);
        }
        for (sign, like) in [('Ø', 'O'), ('ø', 'o'), ('∅', 'o'), ('±', '+')] {
            rooms.insert(sign, rooms[&like]);
        }
        for group in MARKED.split_whitespace() {
            let mut group = group.chars();
            let Room { advance, ink } = rooms[&group.next().unwrap()];
            let middle = ink.map_or(0.0, |[from, to]| (from + to) / 2.0);
            for marked in group {
                if let Some([from, to]) = extent(drawn.drawn(marked)) {
                    let half = (to - from) / 2.0;
                    let ink = Some([middle - half, middle + half]);
                    rooms.insert(marked, Room { advance, ink });
                }
            }
        }
        Letters {
            step: 1.0 / 21.0,
            capital: 1.0,
            rooms,
        }
    }

    /// The letters of the standard, as the list tells. Those of the file stand a
    /// text height tall on the middle of their lines, so nine tenths of one here.
    fn iso_3098(drawn: &lff::Font, kind: &str) -> Letters {
        let [height, pen, blank] = match kind {
            "strokes" | "cells" => [1.0, 0.0, 0.4],
            "outlines" => [1.0, 0.1, 0.6],
            "middle" => [0.9, 0.0, 0.4],
            _ => panic!("{kind}"),
        };
        let width = |ch| {
            let [from, to] = extent(drawn.glyph(ch))?;
            Some((9.0 * (to - from)).round() / 10.0)
        };
        let widest = (kind == "cells").then(|| width('W').unwrap() + 0.3);
        let room = |ch| {
            let (advance, ink) = match width(ch) {
                _ if ch == ' ' => (widest.unwrap_or(blank), None),
                None => return None,
                Some(width) => {
                    let advance = widest.unwrap_or(width + 0.3);
                    let gap = (advance - width - pen) / 2.0;
                    (advance, Some([gap, advance - gap].map(|x| x / height)))
                }
            };
            Some((
                ch,
                Room {
                    advance: advance / height,
                    ink,
                },
            ))
        };
        let mut rooms: HashMap<char, Room> =
            all_characters().into_iter().filter_map(room).collect();
        // The stroke of the diameter sign sticks out of its circle.
        rooms.insert('∅', rooms[&'Q']);
        Letters {
            step: 0.1 / height,
            capital: 1.0,
            rooms,
        }
    }

    /// The letters, digits and signs of `drawn` with strokes two thirds of the height
    /// wide, in rooms as wide as the text is high. Those narrower than a quarter are
    /// as they are, in a room `narrow`.
    fn two_thirds_wide(drawn: &lff::Font, narrow: f32) -> Letters {
        let letters = all_characters().into_iter();
        let letters = letters.filter(|ch| ch.is_ascii_graphic() || ch.is_alphabetic());
        let mut rooms: HashMap<char, Room> = letters
            .filter_map(|ch| {
                let [from, to] = extent(drawn.glyph(ch))?;
                let room = match to - from < 0.25 {
                    true => Room {
                        advance: narrow,
                        ink: Some([from, to]),
                    },
                    false => Room {
                        advance: 1.0,
                        ink: Some([0.0, 2.0 / 3.0]),
                    },
                };
                Some((ch, room))
            })
            .collect();
        for (sign, like) in [('∅', 'o'), ('±', '+')] {
            rooms.insert(sign, rooms[&like]);
        }
        rooms.insert(
            ' ',
            Room {
                advance: 1.0,
                ink: None,
            },
        );
        Letters {
            step: 0.5,
            capital: 1.0,
            rooms,
        }
    }

    /// The letters of one width of a font in half a cell each, and what fonts of
    /// East Asia have as wide as an ideograph in a whole one.
    fn cells(of: Letters) -> Letters {
        let half = 5.0 / 7.0;
        let is_wide = |ch| {
            matches!(ch, '¤' | '§' | '¨' | '°' | '±' | '·' | '×' | '÷'
                | 'Α'..='ω' | 'Ё'..='ё' | '‐'..='≥')
                || is_full_width(ch)
        };
        let room = |(ch, Room { advance, ink }): (char, Room)| {
            let to = if is_wide(ch) { 2.0 * half } else { half };
            let ink = ink.map(|ink| ink.map(|x| (x - advance / 2.0) * half / advance + to / 2.0));
            (ch, Room { advance: to, ink })
        };
        let mut rooms: HashMap<char, Room> = of.rooms.into_iter().map(room).collect();
        rooms.insert(
            IDEOGRAPH,
            Room {
                advance: 2.0 * half,
                ink: None,
            },
        );
        Letters {
            step: 1.0 / 7.0,
            capital: 1.0,
            rooms,
        }
    }

    /// The letters of `source` in each of its styles. `name` is the first one that
    /// has their widths.
    fn letters(source: &'static str, name: &str, folder: &Path) -> [Option<Letters>; 4] {
        let regular = |letters| [Some(letters), None, None, None];
        let (file, how) = source.split_once(' ').unwrap_or((source, ""));
        let strokes = |file: &str| lff::own_font(file.trim_end_matches(".lff"));
        match file {
            "" => [None, None, None, None],
            "cells" => regular(cells(outlines(folder, how))),
            "standard.lff" => regular(two_thirds_wide(strokes(file), how.parse().unwrap())),
            "iso3098.lff" => regular(iso_3098(strokes(file), how)),
            _ if file.ends_with(".jhf") => {
                let data = std::fs::read_to_string(folder.join(file)).expect(file);
                let apart = how
                    .strip_prefix("flush ")
                    .map(|steps| steps.parse().unwrap());
                regular(hershey(
                    &data,
                    apart,
                    lff::own_font(name.trim_end_matches(".shx")),
                ))
            }
            _ => outline_files(source).map(|file| Some(outlines(folder, file?))),
        }
    }

    /// Makes the table of the list, with the files it names in the folder
    /// OCS_FONT_FOLDER.
    #[test]
    #[ignore = "writes assets/fonts/known_fonts.bin"]
    fn write_the_table() {
        let folder = std::env::var_os("OCS_FONT_FOLDER").expect("the folder with the fonts");
        let characters = all_characters();
        let mut rows: Vec<Letters> = Vec::new();
        let mut table = BTreeMap::new();
        let mut last = ("", [None; 4]);
        let entries = list();
        for entry in &entries {
            if entry.source != last.0 {
                let there = letters(entry.source, entry.names[0], folder.as_ref());
                last = (
                    entry.source,
                    there.map(|letters| {
                        rows.push(letters?);
                        Some(rows.len() - 1)
                    }),
                );
            }
            for (name, style) in names(entry) {
                let wide = last.1[style].map_or(0.0, |row| {
                    let own = rows[row].capital;
                    let height = entry.heights.get(style).or(entry.heights.first());
                    height.map_or(1.0, |height| own / height)
                });
                let row = last.1[style].map_or(NO_ROW, |row| row as u16);
                let wide = (wide * 10_000.0).round() as u16;
                table.insert(name, (row, wide, entry.is_east_asian));
            }
        }
        let packed = pack(&characters, &table, &files(&entries), &rows);
        println!(
            "{} rows, {} names, {} bytes",
            rows.len(),
            table.len(),
            packed.len()
        );
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/known_fonts.bin"
        );
        std::fs::write(path, packed).unwrap();
    }

    fn pack(
        characters: &[char],
        names: &BTreeMap<String, (u16, u16, bool)>,
        files: &BTreeMap<String, String>,
        rows: &[Letters],
    ) -> Vec<u8> {
        let mut data = Vec::new();
        let number = |value: usize, data: &mut Vec<u8>| {
            data.extend(u16::try_from(value).unwrap().to_le_bytes());
        };
        number(characters.len(), &mut data);
        characters
            .iter()
            .for_each(|ch| number(*ch as usize, &mut data));
        let text = |text: &str, data: &mut Vec<u8>| {
            data.push(u8::try_from(text.len()).unwrap());
            data.extend(text.as_bytes());
        };
        number(names.len(), &mut data);
        for (name, (row, wide, is_east_asian)) in names {
            text(name, &mut data);
            data.extend(row.to_le_bytes());
            data.extend(wide.to_le_bytes());
            data.push(u8::from(*is_east_asian));
        }
        number(files.len(), &mut data);
        for (file, typeface) in files {
            text(file, &mut data);
            text(typeface, &mut data);
        }
        number(rows.len(), &mut data);
        rows.iter()
            .for_each(|row| data.extend((9.0 * row.step).to_le_bytes()));
        let blank = |blank: f32| (blank * 9.0 * BLANK_STEPS).round().clamp(-127.0, 127.0) as i8;
        let cells = || {
            rows.iter()
                .flat_map(|row| characters.iter().map(move |ch| (row, row.rooms.get(ch))))
        };
        for (row, room) in cells() {
            number(
                room.map_or(0, |room| (room.advance / row.step).round() as usize),
                &mut data,
            );
        }
        for side in [0, 1] {
            data.extend(cells().map(|(_, room)| match room {
                None => 0,
                Some(Room { ink: None, .. }) => NO_INK as u8,
                Some(Room {
                    ink: Some([from, _]),
                    ..
                }) if side == 0 => blank(*from) as u8,
                Some(Room {
                    ink: Some([_, to]),
                    advance,
                }) => blank(advance - to) as u8,
            }));
        }
        let mut file = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        file.write_all(&data).unwrap();
        file.finish().unwrap()
    }
}
