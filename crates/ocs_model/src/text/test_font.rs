//! Fonts written for the tests: a few straight-sided letters and only what a
//! test is about, so it runs alike on a machine with other fonts or none.
//! Every one has 1000 units to the em.

/// A letter: its character (none for the missing glyph), its advance, the
/// left side bearing the font states and its contours, each point on the
/// curve or off it.
#[derive(Clone, Default)]
pub(crate) struct Letter {
    pub ch: Option<char>,
    pub advance: u16,
    pub bearing: i16,
    pub contours: Vec<Vec<(i16, i16, bool)>>,
    pub program: Vec<u8>,
}

impl Letter {
    /// A bar from corner to corner, as far from its advance as from its pen.
    pub(crate) fn bar(ch: impl Into<Option<char>>, low: (i16, i16), high: (i16, i16)) -> Self {
        let corners = [low, (low.0, high.1), high, (high.0, low.1)];
        Self {
            ch: ch.into(),
            advance: (low.0 + high.0) as u16,
            bearing: low.0,
            contours: vec![corners.map(|(x, y)| (x, y, true)).to_vec()],
            program: Vec::new(),
        }
    }

    fn data(&self) -> Vec<u8> {
        let points: Vec<_> = self.contours.concat();
        let Some(&(x, y, _)) = points.first() else {
            return Vec::new();
        };
        let (low, high) = points.iter().fold(((x, y), (x, y)), |(low, high), p| {
            (
                (low.0.min(p.0), low.1.min(p.1)),
                (high.0.max(p.0), high.1.max(p.1)),
            )
        });
        let mut data = words(&[self.contours.len() as i16, low.0, low.1, high.0, high.1]);
        let mut end = -1;
        for contour in &self.contours {
            end += contour.len() as i16;
            data.extend(words(&[end]));
        }
        data.extend(words(&[self.program.len() as i16]));
        data.extend(&self.program);
        data.extend(points.iter().map(|p| u8::from(p.2)));
        for axis in [|p: &(i16, i16, bool)| p.0, |p: &(i16, i16, bool)| p.1] {
            let mut at = 0;
            for point in &points {
                data.extend(words(&[axis(point) - at]));
                at = axis(point);
            }
        }
        data.resize(data.len().next_multiple_of(4), 0);
        data
    }
}

#[derive(Default)]
pub(crate) struct TestFont {
    /// By their number in the `name` table: 1 is the family. The database
    /// takes no face without a PostScript name, 6.
    pub names: Vec<(u16, String)>,
    pub weight: u16,
    pub italic: bool,
    /// Its letters are symbols, reached by their Windows symbol codes alone.
    pub symbol: bool,
    /// The first is the missing glyph.
    pub letters: Vec<Letter>,
    pub tables: Vec<([u8; 4], Vec<u8>)>,
}

impl TestFont {
    pub(crate) fn new(family: &str, letters: Vec<Letter>) -> Self {
        Self {
            names: vec![(1, family.into()), (6, family.replace(' ', ""))],
            weight: 400,
            letters,
            ..Self::default()
        }
    }

    pub(crate) fn bytes(&self) -> Vec<u8> {
        let count = self.letters.len() as i16;
        let (mut glyf, mut loca, mut hmtx) = (Vec::new(), long(0), Vec::new());
        for letter in &self.letters {
            glyf.extend(letter.data());
            loca.extend(long(glyf.len() as i32));
            hmtx.extend(words(&[letter.advance as i16, letter.bearing]));
        }
        let mut codes: Vec<(u32, u32)> = (0..)
            .zip(&self.letters)
            .filter_map(|(glyph, letter)| Some((u32::from(letter.ch?), glyph)))
            .map(|(code, glyph)| (code + if self.symbol { 0xF000 } else { 0 }, glyph))
            .collect();
        codes.sort_unstable();
        let mut cmap = words(&[0, 1, 3, if self.symbol { 0 } else { 10 }]);
        cmap.extend(long(12));
        cmap.extend(words(&[12, 0]));
        cmap.extend(longs(&[
            16 + 12 * codes.len() as i32,
            0,
            codes.len() as i32,
        ]));
        for (code, glyph) in codes {
            cmap.extend(longs(&[code as i32, code as i32, glyph as i32]));
        }
        let bold = self.weight >= 600;
        let head = [
            longs(&[0x0001_0000, 0x0001_0000, 0, 0x5F0F_3CF5]),
            words(&[0, 1000, 0, 0, 0, 0, 0, 0, 0, 0, 0, -250, 2000, 1000]),
            words(&[i16::from(bold) | i16::from(self.italic) << 1, 8, 2, 1, 0]),
        ];
        let hhea = [
            long(0x0001_0000),
            words(&[
                1000, -250, 0, 2000, 0, 0, 2000, 1, 0, 0, 0, 0, 0, 0, 0, count,
            ]),
        ];
        let maxp = [
            long(0x0001_0000),
            words(&[count, 64, 8, 0, 0, 2, 0, 0, 0, 0, 16, 64, 0, 0]),
        ];
        let selection = match (bold, self.italic) {
            (false, false) => 0x40,
            (bold, italic) => i16::from(italic) | i16::from(bold) << 5,
        };
        let os2 = [
            words(&[4, 500, self.weight as i16, 5]),
            vec![0; 2 + 20 + 2 + 10 + 16 + 4],
            words(&[selection, 32, 255, 1000, -250, 0, 1000, 250]),
            vec![0; 8],
            words(&[500, 700, 0, 32, 1]),
        ];
        let mut names = self.names.clone();
        names.sort();
        let (mut name, mut text) = (words(&[0, names.len() as i16]), Vec::new());
        name.extend(words(&[6 + 12 * names.len() as i16]));
        for (id, value) in &names {
            let value: Vec<u8> = value.encode_utf16().flat_map(u16::to_be_bytes).collect();
            name.extend(words(&[3, 1, 0x409, *id as i16]));
            name.extend(words(&[value.len() as i16, text.len() as i16]));
            text.extend(value);
        }
        name.extend(text);
        let mut post = long(0x0003_0000);
        post.resize(32, 0);
        let mut tables = self.tables.clone();
        tables.extend([
            (*b"OS/2", os2.concat()),
            (*b"cmap", cmap),
            (*b"glyf", glyf),
            (*b"head", head.concat()),
            (*b"hhea", hhea.concat()),
            (*b"hmtx", hmtx),
            (*b"loca", loca),
            (*b"maxp", maxp.concat()),
            (*b"name", name),
            (*b"post", post),
        ]);
        tables.sort();
        let mut font = long(0x0001_0000);
        font.extend(words(&[tables.len() as i16, 0, 0, 0]));
        let (mut at, mut body, mut head_at) = (12 + 16 * tables.len(), Vec::new(), 0);
        for (tag, mut table) in tables {
            if tag == *b"head" {
                head_at = at;
            }
            font.extend(tag);
            font.extend(longs(&[0, at as i32, table.len() as i32]));
            table.resize(table.len().next_multiple_of(4), 0);
            at += table.len();
            body.extend(table);
        }
        font.extend(body);
        // The checksum tells two fonts apart ([`FaceKey`](super::ttf_glyph)).
        let words = font
            .chunks_exact(4)
            .map(|word| u32::from_be_bytes(word.try_into().unwrap()));
        let sum = words.fold(0_u32, u32::wrapping_add);
        let adjustment = head_at + 8..head_at + 12;
        font[adjustment].copy_from_slice(&0xB1B0_AFBA_u32.wrapping_sub(sum).to_be_bytes());
        font
    }

    /// The font in the database under `file`, which no two tests share, and
    /// its family.
    pub(crate) fn register(&self, file: &str) -> String {
        let (family, _) = super::sysfont::register_font_file(file, &self.bytes()).expect("a face");
        family
    }
}

pub(crate) fn words(values: &[i16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

pub(crate) fn longs(values: &[i32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

fn long(value: i32) -> Vec<u8> {
    longs(&[value])
}
