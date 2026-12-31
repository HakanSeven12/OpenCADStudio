//! DWF (6.x, a zip after a "(DWF V06.00)" tag, sheets as W2D streams) and
//! DWFx (an XPS package, sheets as fixed pages) underlays: sheet names, and
//! each sheet's plotted geometry mapped back to the model units it was
//! plotted from, which is how an underlay places it. A W2D sheet's raster
//! images are read with it.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use super::model::{
    arc_cubics, paths_bounds, CAP_PER_EM, Path, PathBuilder, Segment, Sheet, SheetImage, SubPath,
    Text,
};

/// The package's files, with `\` separators turned into `/`.
fn unzip(bytes: &[u8]) -> Option<HashMap<String, Vec<u8>>> {
    // A DWF 6 package is a zip after a short tag; the archive reader finds
    // the offset itself.
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut files = HashMap::new();
    // Total inflated size a package may reach: far above any real sheet
    // set, and a crafted archive cannot exhaust memory.
    let mut budget: u64 = 1 << 30;
    for i in 0..archive.len() {
        let file = archive.by_index(i).ok()?;
        let name = file
            .name()
            .ok()?
            .replace('\\', "/")
            .trim_start_matches('/')
            .to_string();
        let mut data = Vec::new();
        file.take(budget + 1).read_to_end(&mut data).ok()?;
        budget = budget.checked_sub(data.len() as u64)?;
        files.insert(name, data);
    }
    Some(files)
}

/// One plotted sheet of the package.
struct SheetEntry {
    name: String,
    order: i64,
    /// The sheet's graphics: a W2D stream or an XPS fixed page.
    graphics: String,
    /// Paper millimetres per graphics unit and the paper offset (mm).
    paper: ([f64; 2], [f64; 2]),
    paper_height_mm: f64,
    /// DWFx: the W2X resource holding the model units transform.
    w2x: Option<String>,
}

fn attr<'a>(node: roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == name)
        .map(|a| a.value())
}

fn numbers(text: &str) -> Vec<f64> {
    text.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect()
}

/// Ceiling on element nesting depth before roxmltree sees the text. Its
/// tokenizer recurses once per level (`parse_element` ↔ `parse_content`,
/// present in 0.20 and 0.21), so a 100 000-deep fpage overflows the stack
/// *inside* `Document::parse`. Real pages and descriptors nest single
/// digits; 256 keeps the frames well under the thread stack budget.
const MAX_XML_DEPTH: usize = 256;

/// `roxmltree::Document::parse` behind the depth ceiling (`MAX_XML_DEPTH`).
fn parse_xml(text: &str) -> Option<roxmltree::Document<'_>> {
    if !crate::xml_depth::within(text, MAX_XML_DEPTH) {
        log::warn!(
            "XML nests deeper than {MAX_XML_DEPTH} levels ({} bytes); document rejected",
            text.len()
        );
        return None;
    }
    roxmltree::Document::parse(text).ok()
}

/// Every sheet the package plots, in plot order.
fn sheets(files: &HashMap<String, Vec<u8>>) -> Vec<SheetEntry> {
    let mut out = Vec::new();
    for (name, data) in files {
        if !name.ends_with("descriptor.xml") {
            continue;
        }
        let Ok(text) = std::str::from_utf8(data) else {
            continue;
        };
        let Some(doc) = parse_xml(text.trim_start_matches('\u{feff}')) else {
            continue;
        };
        let page = doc.root_element();
        if page.tag_name().name() != "Page" {
            continue;
        }
        let dir = name.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        let resolve = |href: &str| -> String {
            let href = href.replace('\\', "/");
            let href = href.split('?').next().unwrap_or("").to_string();
            if let Some(abs) = href.strip_prefix('/') {
                abs.to_string()
            } else if files.contains_key(&href) {
                href
            } else {
                // Relative to the descriptor's section folder or its parent.
                let joined = format!("{dir}/{href}");
                if files.contains_key(&joined) {
                    joined
                } else {
                    let parent = dir.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
                    format!("{parent}/{href}")
                        .trim_start_matches('/')
                        .to_string()
                }
            }
        };
        let mut graphics = None;
        let mut paper = ([0.0254 * 1000.0 / 1200.0; 2], [0.0; 2]);
        let mut w2x = None;
        let mut paper_height_mm = 0.0;
        for node in page.descendants() {
            match node.tag_name().name() {
                "Paper" => {
                    let scale = match attr(node, "units") {
                        Some("in") => 25.4,
                        _ => 1.0,
                    };
                    paper_height_mm = attr(node, "height")
                        .and_then(|v| v.parse::<f64>().ok())
                        .unwrap_or(0.0)
                        * scale;
                }
                "GraphicResource" if attr(node, "role") == Some("2d streaming graphics") => {
                    graphics = attr(node, "href").map(resolve);
                    let t = attr(node, "transform").map(numbers).unwrap_or_default();
                    if t.len() == 16 {
                        paper = ([t[0], t[5]], [t[12], t[13]]);
                    }
                }
                "Resource" if attr(node, "role") == Some("2d graphics extension") => {
                    w2x = attr(node, "href").map(resolve);
                }
                _ => {}
            }
        }
        let Some(graphics) = graphics else { continue };
        out.push(SheetEntry {
            name: attr(page, "name").unwrap_or("").to_string(),
            order: attr(page, "plotOrder")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            graphics,
            paper,
            paper_height_mm,
            w2x,
        });
    }
    out.sort_by(|a, b| a.order.cmp(&b.order).then(a.name.cmp(&b.name)));
    out
}

/// Names of the package's sheets, in plot order.
pub fn sheet_names(bytes: &[u8]) -> Option<Vec<String>> {
    let files = unzip(bytes)?;
    let names: Vec<String> = sheets(&files).into_iter().map(|s| s.name).collect();
    (!names.is_empty()).then_some(names)
}

/// Graphics units → model units: model = (graphics − offset) / scale.
#[derive(Clone, Copy, Debug)]
struct Units {
    scale: [f64; 2],
    offset: [f64; 2],
}

impl Units {
    fn identity() -> Self {
        Self {
            scale: [1.0, 1.0],
            offset: [0.0, 0.0],
        }
    }
    fn model(&self, p: [f64; 2]) -> [f64; 2] {
        [
            (p[0] - self.offset[0]) / self.scale[0],
            (p[1] - self.offset[1]) / self.scale[1],
        ]
    }
    fn length(&self, v: f64) -> f64 {
        v / self.scale[0].abs().max(1e-12)
    }
    /// A 4×4 matrix written row by row, translation in the last row.
    fn from_matrix(m: &[f64]) -> Option<Self> {
        (m.len() == 16 && m[0] != 0.0 && m[5] != 0.0).then(|| Self {
            scale: [m[0], m[5]],
            offset: [m[12], m[13]],
        })
    }
}

/// The named sheet's geometry in model units.
pub fn sheet(bytes: &[u8], name: &str) -> Option<Sheet> {
    let files = unzip(bytes)?;
    let entries = sheets(&files);
    let entry = entries
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(name))
        .or_else(|| (name.is_empty()).then(|| entries.first()).flatten())?;
    let data = files.get(&entry.graphics)?;
    let (paths, view, texts, images) = if entry.graphics.to_ascii_lowercase().ends_with(".w2d") {
        w2d::read(data)?
    } else {
        let w2x = entry.w2x.as_ref().and_then(|p| files.get(p));
        // An embedded font (FontUri, relative to the page) names its family.
        let page_dir = entry
            .graphics
            .rsplit_once('/')
            .map(|(d, _)| d.to_string())
            .unwrap_or_default();
        let family = |uri: &str| -> Option<String> {
            let uri = uri.trim_start_matches("./");
            let key = if let Some(abs) = uri.strip_prefix('/') {
                abs.to_string()
            } else {
                format!("{page_dir}/{uri}")
            };
            let data = files.get(&key)?;
            let name = key.rsplit('/').next()?;
            font_family(&deobfuscate(data, name)?)
        };
        let (paths, view, texts) = xps::read(data, w2x.map(|v| v.as_slice()), entry, &family)?;
        (paths, view, texts, Vec::new())
    };
    let rect = view.or_else(|| paths_bounds(&paths))?;
    Some(Sheet {
        rect,
        paths,
        texts,
        images,
        sub_per_master: 1.0,
        table_colors: false,
        element_colors: Vec::new(),
    })
}

/// An XPS obfuscated font (.odttf): its first 32 bytes are XORed with the
/// GUID of its file name, byte order reversed.
fn deobfuscate(data: &[u8], file_name: &str) -> Option<Vec<u8>> {
    let hex: String = file_name
        .split('.')
        .next()?
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect();
    if hex.len() != 32 || data.len() < 32 {
        return None;
    }
    let bytes: Vec<u8> = (0..16)
        .filter_map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok())
        .collect();
    let key: Vec<u8> = bytes.into_iter().rev().collect();
    let mut out = data.to_vec();
    for i in 0..32 {
        out[i] ^= key[i % 16];
    }
    Some(out)
}

/// The family name (name id 1) of a TrueType font.
fn font_family(font: &[u8]) -> Option<String> {
    let u16be = |at: usize| Some(u16::from_be_bytes(font.get(at..at + 2)?.try_into().ok()?));
    let u32be = |at: usize| Some(u32::from_be_bytes(font.get(at..at + 4)?.try_into().ok()?));
    let tables = u16be(4)? as usize;
    let name = (0..tables).find_map(|t| {
        let at = 12 + t * 16;
        (font.get(at..at + 4)? == b"name")
            .then(|| u32be(at + 8))
            .flatten()
    })? as usize;
    let count = u16be(name + 2)? as usize;
    let strings = name + u16be(name + 4)? as usize;
    let mut fallback = None;
    for r in 0..count {
        let at = name + 6 + r * 12;
        let (platform, name_id) = (u16be(at)?, u16be(at + 6)?);
        if name_id != 1 {
            continue;
        }
        let (len, off) = (u16be(at + 8)? as usize, u16be(at + 10)? as usize);
        let raw = font.get(strings + off..strings + off + len)?;
        match platform {
            // Windows: UTF-16 big endian.
            3 | 0 => {
                let units: Vec<u16> = raw
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_be_bytes([c[0], c[1]]))
                    .collect();
                return Some(String::from_utf16_lossy(&units));
            }
            _ => fallback = Some(String::from_utf8_lossy(raw).to_string()),
        }
    }
    fallback
}

/// The default colour map of a W2D stream: ten system colours, a 6×6×6
/// colour cube from index 10 (red 36 steps, green 6, blue 1), a grey ramp
/// at 226-245 and ten more system colours (measured against plotted files:
/// the cube, the ramp, 7 and 248).
fn default_color(index: u8) -> [u8; 3] {
    let i = index as usize;
    const LEVELS: [u8; 6] = [0, 51, 102, 153, 204, 255];
    const LOW: [[u8; 3]; 10] = [
        [0, 0, 0],
        [128, 0, 0],
        [0, 128, 0],
        [128, 128, 0],
        [0, 0, 128],
        [128, 0, 128],
        [0, 128, 128],
        [192, 192, 192],
        [192, 220, 192],
        [166, 202, 240],
    ];
    const HIGH: [[u8; 3]; 10] = [
        [255, 251, 240],
        [160, 160, 164],
        [128, 128, 128],
        [255, 0, 0],
        [0, 255, 0],
        [255, 255, 0],
        [0, 0, 255],
        [255, 0, 255],
        [0, 255, 255],
        [255, 255, 255],
    ];
    match i {
        0..=9 => LOW[i],
        10..=225 => {
            let c = i - 10;
            [LEVELS[c / 36], LEVELS[(c / 6) % 6], LEVELS[c % 6]]
        }
        226..=245 => {
            let g = ((i - 226) * 255 / 19) as u8;
            [g, g, g]
        }
        _ => HIGH[i - 246],
    }
}

mod w2d {
    use super::*;

    struct Reader<'a> {
        b: &'a [u8],
        i: usize,
    }

    impl<'a> Reader<'a> {
        fn u8(&mut self) -> Option<u8> {
            let v = *self.b.get(self.i)?;
            self.i += 1;
            Some(v)
        }
        fn i16(&mut self) -> Option<i16> {
            let v = i16::from_le_bytes(self.b.get(self.i..self.i + 2)?.try_into().ok()?);
            self.i += 2;
            Some(v)
        }
        fn u16(&mut self) -> Option<u16> {
            let v = u16::from_le_bytes(self.b.get(self.i..self.i + 2)?.try_into().ok()?);
            self.i += 2;
            Some(v)
        }
        fn i32(&mut self) -> Option<i32> {
            let v = i32::from_le_bytes(self.b.get(self.i..self.i + 4)?.try_into().ok()?);
            self.i += 4;
            Some(v)
        }
        /// An offset from the point before: 32-bit when `wide`, else 16-bit.
        fn offset(&mut self, wide: bool) -> Option<(f64, f64)> {
            Some(if wide {
                (self.i32()? as f64, self.i32()? as f64)
            } else {
                (self.i16()? as f64, self.i16()? as f64)
            })
        }
        fn count(&mut self) -> Option<usize> {
            match self.u8()? {
                0 => Some(self.u16()? as usize + 256),
                n => Some(n as usize),
            }
        }
        /// An extended ASCII opcode "(Name ...)": its name and body.
        fn extended(&mut self) -> Option<(String, &'a [u8])> {
            let start = self.i;
            let mut depth = 0i32;
            let mut quote = false;
            while self.i < self.b.len() {
                let c = self.b[self.i];
                self.i += 1;
                match c {
                    b'\'' => quote = !quote,
                    b'(' if !quote => depth += 1,
                    b')' if !quote => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
            }
            // A stream cut off right after its '(' has no body at all.
            let end = self.i.saturating_sub(1).max(start + 1);
            let body = self.b.get(start + 1..end)?;
            let name_len = body
                .iter()
                .position(|c| c.is_ascii_whitespace() || *c == b'(')
                .unwrap_or(body.len());
            Some((
                String::from_utf8_lossy(&body[..name_len]).to_string(),
                &body[name_len..],
            ))
        }
    }

    /// "((a b c d)(e f g h)(i j k l)(m n o p))" inside a Units opcode.
    fn units_of(body: &[u8]) -> Option<Units> {
        let text = String::from_utf8_lossy(body);
        let text = text.split_once("((").map(|(_, rest)| rest).unwrap_or(&text);
        let values: Vec<f64> = text
            .split(|c: char| c == '(' || c == ')' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse().ok())
            .collect();
        Units::from_matrix(&values[..values.len().min(16)])
    }

    /// Integer points of "(View x,y x,y)" or a Contour's points.
    fn points_of(body: &[u8]) -> Vec<[f64; 2]> {
        let text = String::from_utf8_lossy(body);
        text.split_whitespace()
            .filter_map(|tok| {
                let (x, y) = tok.split_once(',')?;
                Some([
                    x.trim_matches(')').parse().ok()?,
                    y.trim_matches(')').parse().ok()?,
                ])
            })
            .collect()
    }

    fn rect_of(points: &[[f64; 2]]) -> Option<[f64; 4]> {
        let mut r = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for p in points {
            r = [
                r[0].min(p[0]),
                r[1].min(p[1]),
                r[2].max(p[0]),
                r[3].max(p[1]),
            ];
        }
        (r[0] < r[2] && r[1] < r[3]).then_some(r)
    }

    /// The rectangle that holds both.
    fn union(a: Option<[f64; 4]>, b: Option<[f64; 4]>) -> Option<[f64; 4]> {
        match (a, b) {
            (Some(a), Some(b)) => Some([
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]),
            (a, b) => a.or(b),
        }
    }

    /// The most pixels an image of a sheet may have.
    const MAX_IMAGE_PIXELS: usize = 1 << 26;

    /// A raster image of the stream: what follows the size of its block.
    ///
    /// The block is "{", the size of what follows, a format, the columns
    /// and rows of the pixel array, the lower-left corner, the upper-right
    /// corner, an identifier, and then the pixels as the format has them,
    /// before the closing "}".
    struct ImageBlock<'a> {
        format: u16,
        columns: usize,
        rows: usize,
        /// The lower-left corner, from the point before the image.
        low: [f64; 2],
        /// The upper-right corner, from the lower-left one.
        high: [f64; 2],
        /// What follows the identifier.
        rest: &'a [u8],
    }

    impl<'a> ImageBlock<'a> {
        const RGB: u16 = 0x0006;
        const RGBA: u16 = 0x0007;
        const JPEG: u16 = 0x0008;
        const PNG: u16 = 0x000C;

        /// The image of a block; `None` for a block of another kind.
        fn of(body: &'a [u8]) -> Option<Self> {
            let mut r = Reader { b: body, i: 0 };
            let format = r.u16()?;
            // The formats that start alike: mapped, indexed and Group 3
            // (0x0002 to 0x0005), which are not drawn, and the four above.
            if !matches!(format, 0x0002..=0x0008 | Self::PNG) {
                return None;
            }
            let (columns, rows) = (r.u16()? as usize, r.u16()? as usize);
            let low = [r.i32()? as f64, r.i32()? as f64];
            let high = [r.i32()? as f64, r.i32()? as f64];
            // The identifier other opcodes may name the image by.
            r.i32()?;
            Some(Self {
                format,
                columns,
                rows,
                low,
                high,
                rest: &body[r.i..],
            })
        }

        /// The image's size and its pixels as RGBA, rows from the top;
        /// `None` when the format is not drawn or the pixels are not all
        /// there.
        fn pixels(&self) -> Option<Pixels> {
            let mut r = Reader { b: self.rest, i: 0 };
            let size = usize::try_from(r.i32()?).ok()?;
            let data = self.rest.get(r.i..r.i.checked_add(size)?)?;
            let count = self.columns.checked_mul(self.rows)?;
            if count == 0 || count > MAX_IMAGE_PIXELS {
                return None;
            }
            let size = (self.columns as u32, self.rows as u32);
            match self.format {
                Self::RGB => {
                    let data = data.get(..count * 3)?;
                    let pixels = data
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .flat_map(|p| [p[0], p[1], p[2], 255])
                        .collect();
                    Some((size.0, size.1, pixels))
                }
                // Blue first, as the files plotted with it have it.
                Self::RGBA => {
                    let data = data.get(..count * 4)?;
                    let pixels = data
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .flat_map(|p| [p[2], p[1], p[0], p[3]])
                        .collect();
                    Some((size.0, size.1, pixels))
                }
                Self::JPEG => decoded(data, image::ImageFormat::Jpeg),
                Self::PNG => decoded(data, image::ImageFormat::Png),
                _ => None,
            }
        }
    }

    /// A picture file's size and pixels as RGBA, rows from the top.
    fn decoded(data: &[u8], format: image::ImageFormat) -> Option<Pixels> {
        let reader = || image::ImageReader::with_format(std::io::Cursor::new(data), format);
        let (width, height) = reader().into_dimensions().ok()?;
        let count = (width as usize).checked_mul(height as usize)?;
        if count == 0 || count > MAX_IMAGE_PIXELS {
            return None;
        }
        let picture = reader().decode().ok()?.into_rgba8();
        Some((width, height, picture.into_raw()))
    }

    /// What a stream draws, in model units: its geometry, the rectangle of
    /// its sheet (its view together with the contours of its viewports), its
    /// text and its raster images.
    pub type Drawn = (Vec<Path>, Option<[f64; 4]>, Vec<Text>, Vec<SheetImage>);

    /// The font text is drawn in, in graphics units.
    #[derive(Clone)]
    struct Font {
        family: String,
        em: f64,
        /// Radians.
        rotation: f64,
        width: f64,
    }

    /// A path in graphics units: its colour, weight and whether it shows. A
    /// weight under zero fills it.
    type RawPath = (Vec<SubPath>, [u8; 3], f64, bool);

    /// A decoded picture: its size and its pixels.
    pub type Pixels = (u32, u32, Vec<u8>);

    /// A stream being read, with what it has set and drawn so far.
    struct Stream<'a> {
        r: Reader<'a>,
        font: Font,
        texts: Vec<(String, [f64; 2], Font, [u8; 3])>,
        units: Units,
        view: Option<[f64; 4]>,
        /// The contours of the viewports: where the sheet's geometry is drawn.
        /// The view is only the rectangle to show first, and may hold less.
        drawn: Option<[f64; 4]>,
        color: [u8; 3],
        weight: f64,
        visible: bool,
        at: [f64; 2],
        raw: Vec<RawPath>,
        /// The images: how many paths the stream held before each, its
        /// corners, its size and its pixels.
        pictures: Vec<(usize, [[f64; 2]; 2], Pixels)>,
    }

    /// Moves `at` by an offset and gives where it is then.
    fn rel(at: &mut [f64; 2], dx: f64, dy: f64) -> [f64; 2] {
        at[0] += dx;
        at[1] += dy;
        *at
    }

    pub fn read(b: &[u8]) -> Option<Drawn> {
        let mut stream = Stream {
            r: Reader { b, i: 0 },
            font: Font {
                family: String::from("Arial"),
                em: 0.0,
                rotation: 0.0,
                width: 1.0,
            },
            texts: Vec::new(),
            units: Units::identity(),
            view: None,
            drawn: None,
            color: [0, 0, 0],
            weight: 0.0,
            visible: true,
            at: [0.0; 2],
            raw: Vec::new(),
            pictures: Vec::new(),
        };
        while let Some(&op) = b.get(stream.r.i) {
            if !stream.play(op)? {
                break;
            }
        }
        Some(stream.finish())
    }

    impl Stream<'_> {
        /// Plays the operation `op` that the stream is at. False when it cannot
        /// be read past.
        fn play(&mut self, op: u8) -> Option<bool> {
            match op {
                b' ' | b'\t' | b'\r' | b'\n' => self.r.i += 1,
                b'(' => self.extended()?,
                b'{' => self.image()?,
                b'O' => {
                    // Set origin: the absolute point later relative
                    // coordinates continue from (plot-optimized streams
                    // start each drawing with it).
                    self.r.i += 1;
                    self.at = [self.r.i32()? as f64, self.r.i32()? as f64];
                }
                b'V' => {
                    self.visible = true;
                    self.r.i += 1;
                }
                b'v' => {
                    self.visible = false;
                    self.r.i += 1;
                }
                b'c' => {
                    self.r.i += 1;
                    self.color = default_color(self.r.u8()?);
                }
                0x03 => {
                    self.r.i += 1;
                    let (cr, cg, cb) = (self.r.u8()?, self.r.u8()?, self.r.u8()?);
                    self.r.u8()?; // alpha
                    self.color = [cr, cg, cb];
                }
                0x17 => {
                    self.r.i += 1;
                    self.weight = self.r.i32()? as f64;
                }
                0x0C | b'l' => {
                    self.r.i += 1;
                    self.polyline(2, op == b'l')?;
                }
                0x10 | b'p' => {
                    self.r.i += 1;
                    let n = self.r.count()?;
                    self.polyline(n, op == b'p')?;
                }
                0x14 | b't' => self.triangles(op == b't')?,
                0x92 => self.arc()?,
                b'e' | b'E' => self.ellipse(op == b'E')?,
                0x06 => return self.set_font(),
                b'x' => self.text()?,
                _ => return Some(false),
            }
            Some(true)
        }

        /// An extended operation, by its name in brackets.
        fn extended(&mut self) -> Option<()> {
            let (name, body) = self.r.extended()?;
            match name.as_str() {
                "Units" => self.units = units_of(body).unwrap_or(self.units),
                "View" => self.view = rect_of(&points_of(body)).or(self.view),
                "Viewport" => {
                    let contour = rect_of(&points_of(body));
                    if self.view.is_none() {
                        self.view = contour;
                        if let Some(u) = units_of(body) {
                            self.units = u;
                        }
                    }
                    self.drawn = union(self.drawn, contour);
                }
                "Color" => {
                    let v = super::numbers(&String::from_utf8_lossy(body));
                    if v.len() >= 3 {
                        self.color = [v[0] as u8, v[1] as u8, v[2] as u8];
                    }
                }
                // "(FontExtension 'logfont name' 'canonical name')"
                "FontExtension" => {
                    let body = String::from_utf8_lossy(body);
                    if let Some(name) = body.split('\'').nth(1).filter(|n| !n.is_empty()) {
                        self.font.family = name.to_string();
                    }
                }
                _ => {}
            }
            Some(())
        }

        fn image(&mut self) -> Option<()> {
            self.r.i += 1;
            let size = self.r.i32()?;
            let end = self.r.i.checked_add(size.max(0) as usize)?;
            if let Some(block) = self.r.b.get(self.r.i..end).and_then(ImageBlock::of) {
                // The corners are relative like every other point,
                // and what follows goes on from the second one.
                let low = rel(&mut self.at, block.low[0], block.low[1]);
                let high = rel(&mut self.at, block.high[0], block.high[1]);
                if let Some(pixels) = block.pixels().filter(|_| self.visible) {
                    self.pictures.push((self.raw.len(), [low, high], pixels));
                }
            }
            self.r.i = end;
            Some(())
        }

        /// A line through `n` relative points.
        fn polyline(&mut self, n: usize, wide: bool) -> Option<()> {
            let mut pb = PathBuilder::default();
            for k in 0..n {
                let (dx, dy) = self.r.offset(wide)?;
                let p = rel(&mut self.at, dx, dy);
                if k == 0 {
                    pb.move_to(p)
                } else {
                    pb.line_to(p)
                }
            }
            self.raw
                .push((pb.finish(), self.color, self.weight, self.visible));
            Some(())
        }

        fn triangles(&mut self, wide: bool) -> Option<()> {
            self.r.i += 1;
            let n = self.r.count()?;
            let mut pts = Vec::with_capacity(n);
            for _ in 0..n {
                let (dx, dy) = self.r.offset(wide)?;
                pts.push(rel(&mut self.at, dx, dy));
            }
            // A triangle strip: each point closes a triangle with the
            // two before it.
            let subpaths = pts
                .windows(3)
                .map(|t| SubPath {
                    segments: vec![
                        Segment::Line(t[0], t[1]),
                        Segment::Line(t[1], t[2]),
                        Segment::Line(t[2], t[0]),
                    ],
                    closed: true,
                })
                .collect();
            self.raw.push((subpaths, self.color, -1.0, self.visible));
            Some(())
        }

        fn arc(&mut self) -> Option<()> {
            // Circle or circular arc: relative centre, radius, start
            // and end in 1/65536 turns (an end of 0 is a full turn).
            self.r.i += 1;
            let c = rel(&mut self.at, self.r.i32()? as f64, self.r.i32()? as f64);
            let radius = self.r.i32()? as f64;
            let (s, e) = (self.r.u16()? as f64, self.r.u16()? as f64);
            let turn = std::f64::consts::TAU / 65536.0;
            let start = s * turn;
            let mut sweep = (e - s) * turn;
            if e == 0.0 && s == 0.0 || sweep == 0.0 {
                sweep = std::f64::consts::TAU;
            } else if sweep < 0.0 {
                sweep += std::f64::consts::TAU;
            }
            self.raw.push((
                arc_path(c, radius, radius, 0.0, start, sweep),
                self.color,
                self.weight,
                self.visible,
            ));
            Some(())
        }

        fn ellipse(&mut self, fill: bool) -> Option<()> {
            // Ellipse: relative centre, major and minor radius, start
            // and end (1/65536 turns) and tilt.
            self.r.i += 1;
            let c = rel(&mut self.at, self.r.i32()? as f64, self.r.i32()? as f64);
            let (major, minor) = (self.r.i32()? as f64, self.r.i32()? as f64);
            let (s, e, tilt) = (self.r.u16()? as f64, self.r.u16()? as f64, self.r.u16()? as f64);
            let turn = std::f64::consts::TAU / 65536.0;
            let mut sweep = (e - s) * turn;
            if sweep <= 0.0 {
                sweep += std::f64::consts::TAU;
            }
            self.raw.push((
                arc_path(c, major, minor, tilt * turn, s * turn, sweep),
                self.color,
                if fill { -1.0 } else { self.weight },
                self.visible,
            ));
            Some(())
        }

        /// Font: a field mask, then the fields it names in order. False for a
        /// field that is not read.
        fn set_font(&mut self) -> Option<bool> {
            self.r.i += 1;
            let mask = self.r.u16()?;
            if mask & !0x07fe != 0 {
                // A font name field (or one unknown here) — its
                // encoding is not read, so stop.
                return Some(false);
            }
            for bit in 1..11 {
                if mask & (1 << bit) == 0 {
                    continue;
                }
                match 1u16 << bit {
                    // charset, pitch, family, style
                    0x0002 | 0x0004 | 0x0008 | 0x0010 => {
                        self.r.u8()?;
                    }
                    0x0020 => self.font.em = self.r.i32()? as f64,
                    0x0040 => {
                        self.font.rotation =
                            self.r.u16()? as f64 * std::f64::consts::TAU / 65536.0
                    }
                    0x0080 => self.font.width = self.r.u16()? as f64 / 1024.0,
                    // oblique, spacing
                    0x0100 | 0x0200 => {
                        self.r.u16()?;
                    }
                    _ => {
                        self.r.i32()?;
                    }
                }
            }
            Some(true)
        }

        fn text(&mut self) -> Option<()> {
            // Text at a relative position. Stroke-font text is also
            // plotted as outlines with the text itself hidden, so only
            // visible text is kept.
            self.r.i += 1;
            let p = rel(&mut self.at, self.r.i32()? as f64, self.r.i32()? as f64);
            let s = read_string(&mut self.r)?;
            if self.visible && self.font.em > 0.0 && !s.trim().is_empty() {
                self.texts.push((s, p, self.font.clone(), self.color));
            }
            Some(())
        }

        /// What the whole stream draws, in model units.
        fn finish(self) -> Drawn {
            let Self {
                texts,
                units,
                view,
                drawn,
                raw,
                pictures,
                ..
            } = self;
            let images = pictures
                .into_iter()
                .filter_map(|(before, [low, high], (width, height, pixels))| {
                    let (a, b) = (units.model(low), units.model(high));
                    let rect = [
                        a[0].min(b[0]),
                        a[1].min(b[1]),
                        a[0].max(b[0]),
                        a[1].max(b[1]),
                    ];
                    (rect[0] < rect[2] && rect[1] < rect[3]).then(|| SheetImage {
                        rect,
                        width,
                        height,
                        pixels: std::sync::Arc::new(pixels),
                        // Paths drawn while nothing shows are not kept.
                        after: raw[..before].iter().filter(|path| path.3).count(),
                    })
                })
                .collect();
            let paths = raw
                .into_iter()
                .filter(|(_, _, _, visible)| *visible)
                .map(|(subpaths, color, weight, _)| {
                    let subpaths = subpaths
                        .into_iter()
                        .map(|sp| map_subpath(sp, |p| units.model(p)))
                        .collect();
                    if weight < 0.0 {
                        Path {
                            subpaths,
                            stroke: None,
                            fill: Some(color),
                        }
                    } else {
                        Path {
                            subpaths,
                            stroke: Some((color, units.length(weight))),
                            fill: None,
                        }
                    }
                })
                .collect();
            let view = union(view, drawn).map(|v| {
                let a = units.model([v[0], v[1]]);
                let b = units.model([v[2], v[3]]);
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[0].max(b[0]),
                    a[1].max(b[1]),
                ]
            });
            let texts = texts
                .into_iter()
                .map(|(text, p, font, color)| Text {
                    text,
                    origin: units.model(p),
                    height: units.length(font.em) * CAP_PER_EM,
                    width_factor: font.width,
                    rotation: font.rotation,
                    color,
                    font: font.family,
                })
                .collect();
            (paths, view, texts, images)
        }
    }

    /// A W2D string: quoted ASCII; between braces, a 32-bit count of
    /// characters and their UTF-16 units, which is how a binary stream
    /// writes a string that is not plain ASCII; or a short count followed by
    /// UTF-16 units.
    fn read_string(r: &mut Reader) -> Option<String> {
        if r.b.get(r.i) == Some(&b'\'') {
            r.i += 1;
            let start = r.i;
            while *r.b.get(r.i)? != b'\'' {
                r.i += 1;
            }
            r.i += 1;
            Some(String::from_utf8_lossy(&r.b[start..r.i - 1]).to_string())
        } else if let Some(text) = braced_string(r) {
            Some(text)
        } else {
            let n = r.count()?;
            let units: Vec<u16> =
                r.b.get(r.i..r.i + n * 2)?
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
            r.i += n * 2;
            Some(String::from_utf16_lossy(&units))
        }
    }

    /// "{" count units "}": the string, with the reader past it. `None`
    /// leaves the reader where it was: the bytes are not that form unless
    /// the closing brace stands where the count says.
    fn braced_string(r: &mut Reader) -> Option<String> {
        let start = r.i;
        let text = (|| {
            if r.u8()? != b'{' {
                return None;
            }
            let count = usize::try_from(r.i32()?).ok()?;
            let end = r.i.checked_add(count.checked_mul(2)?)?;
            if r.b.get(end) != Some(&b'}') {
                return None;
            }
            let units: Vec<u16> = r.b[r.i..end]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            r.i = end + 1;
            Some(String::from_utf16_lossy(&units))
        })();
        if text.is_none() {
            r.i = start;
        }
        text
    }
}

fn arc_path(c: [f64; 2], rx: f64, ry: f64, rot: f64, start: f64, sweep: f64) -> Vec<SubPath> {
    let pieces = arc_cubics(c, rx, ry, rot, start, sweep);
    let closed = (sweep.abs() - std::f64::consts::TAU).abs() < 1e-9;
    vec![SubPath {
        segments: pieces
            .into_iter()
            .map(|[a, b, cc, d]| Segment::Cubic(a, b, cc, d))
            .collect(),
        closed,
    }]
}

fn map_subpath(sp: SubPath, f: impl Fn([f64; 2]) -> [f64; 2]) -> SubPath {
    SubPath {
        segments: sp
            .segments
            .into_iter()
            .map(|s| match s {
                Segment::Line(a, b) => Segment::Line(f(a), f(b)),
                Segment::Cubic(a, b, c, d) => Segment::Cubic(f(a), f(b), f(c), f(d)),
            })
            .collect(),
        closed: sp.closed,
    }
}

mod xps {
    use super::*;

    /// Affine a, b, c, d, e, f: x' = a·x + c·y + e, y' = b·x + d·y + f.
    type Affine = [f64; 6];

    fn mul(outer: Affine, inner: Affine) -> Affine {
        let [a, b, c, d, e, f] = outer;
        let [a2, b2, c2, d2, e2, f2] = inner;
        [
            a * a2 + c * b2,
            b * a2 + d * b2,
            a * c2 + c * d2,
            b * c2 + d * d2,
            a * e2 + c * f2 + e,
            b * e2 + d * f2 + f,
        ]
    }

    fn apply(m: Affine, p: [f64; 2]) -> [f64; 2] {
        [
            m[0] * p[0] + m[2] * p[1] + m[4],
            m[1] * p[0] + m[3] * p[1] + m[5],
        ]
    }

    fn parse_affine(text: &str) -> Option<Affine> {
        let v = numbers(text);
        (v.len() == 6).then(|| [v[0], v[1], v[2], v[3], v[4], v[5]])
    }

    pub(super) fn parse_color(text: &str) -> Option<[u8; 3]> {
        let hex = text.trim().strip_prefix('#')?;
        if !hex.is_ascii() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let hex = match hex.len() {
            8 => &hex[2..],
            6 => hex,
            _ => return None,
        };
        let v = u32::from_str_radix(hex, 16).ok()?;
        Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
    }

    /// A page's paths and text, and the plotted view.
    pub type Page = (Vec<Path>, Option<[f64; 4]>, Vec<Text>);

    /// The fixed page's paths and text in model units, and the plotted view.
    pub fn read(
        page: &[u8],
        w2x: Option<&[u8]>,
        entry: &SheetEntry,
        family: &dyn Fn(&str) -> Option<String>,
    ) -> Option<Page> {
        let mut units = Units::identity();
        let mut view_log = None;
        if let Some(w2x) = w2x.and_then(|b| std::str::from_utf8(b).ok()) {
            if let Some(doc) = parse_xml(w2x.trim_start_matches('\u{feff}')) {
                for node in doc.descendants() {
                    match node.tag_name().name() {
                        "Units" => {
                            if let Some(u) = attr(node, "Transform")
                                .map(numbers)
                                .and_then(|m| Units::from_matrix(&m))
                            {
                                units = u;
                            }
                        }
                        "View" => {
                            let v = attr(node, "Area").map(numbers).unwrap_or_default();
                            if v.len() == 4 {
                                view_log = Some([v[0], v[1], v[2], v[3]]);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        let text = std::str::from_utf8(page).ok()?;
        let doc = parse_xml(text.trim_start_matches('\u{feff}'))?;
        // Page units (1/96 inch, y down) → graphics units: paper millimetres
        // with y up, less the paper offset, over the graphics scale.
        let (scale, offset) = entry.paper;
        let px_mm = 25.4 / 96.0;
        let to_logical = |p: [f64; 2]| {
            let x = p[0] * px_mm;
            let y = entry.paper_height_mm - p[1] * px_mm;
            [(x - offset[0]) / scale[0], (y - offset[1]) / scale[1]]
        };
        let mut paths = Vec::new();
        let mut texts = Vec::new();
        walk(
            doc.root_element(),
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            &mut |node, m| {
                let m = match attr(node, "RenderTransform").and_then(parse_affine) {
                    Some(local) => mul(m, local),
                    None => m,
                };
                if node.tag_name().name() == "Glyphs" {
                    // Text: its baseline origin and em size in page units (y
                    // down), drawn in the embedded font's family.
                    let num = |name: &str| attr(node, name).and_then(|v| v.parse::<f64>().ok());
                    let (Some(em), Some(text)) =
                        (num("FontRenderingEmSize"), attr(node, "UnicodeString"))
                    else {
                        return;
                    };
                    let o = [num("OriginX").unwrap_or(0.0), num("OriginY").unwrap_or(0.0)];
                    let map = |p: [f64; 2]| units.model(to_logical(apply(m, p)));
                    let (a, along, up) = (map(o), map([o[0] + em, o[1]]), map([o[0], o[1] - em]));
                    let len = |p: [f64; 2]| ((p[0] - a[0]).powi(2) + (p[1] - a[1]).powi(2)).sqrt();
                    if !text.trim().is_empty() {
                        texts.push(Text {
                            text: text.to_string(),
                            origin: a,
                            height: len(up) * CAP_PER_EM,
                            width_factor: if len(up) > 0.0 {
                                len(along) / len(up)
                            } else {
                                1.0
                            },
                            rotation: (along[1] - a[1]).atan2(along[0] - a[0]),
                            color: attr(node, "Fill")
                                .and_then(parse_color)
                                .unwrap_or([0, 0, 0]),
                            font: attr(node, "FontUri")
                                .and_then(family)
                                .unwrap_or_else(|| "Arial".to_string()),
                        });
                    }
                    return;
                }
                let Some(data) = attr(node, "Data") else {
                    return;
                };
                let map = |p: [f64; 2]| units.model(to_logical(apply(m, p)));
                let subpaths: Vec<SubPath> = parse_data(data)
                    .into_iter()
                    .map(|sp| map_subpath(sp, map))
                    .collect();
                if subpaths.is_empty() {
                    return;
                }
                let stroke_scale = (m[0] * m[3] - m[1] * m[2]).abs().sqrt() * px_mm
                    / scale[0]
                    / units.scale[0].abs();
                let stroke = attr(node, "Stroke").and_then(parse_color).map(|c| {
                    let t = attr(node, "StrokeThickness")
                        .and_then(|v| v.parse::<f64>().ok())
                        .unwrap_or(0.0);
                    (c, t * stroke_scale)
                });
                let fill = attr(node, "Fill").and_then(parse_color);
                if stroke.is_some() || fill.is_some() {
                    paths.push(Path {
                        subpaths,
                        stroke,
                        fill,
                    });
                }
            },
            0,
        );
        let view = view_log.map(|v: [f64; 4]| {
            let a = units.model([v[0], v[1]]);
            let b = units.model([v[2], v[3]]);
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[0].max(b[0]),
                a[1].max(b[1]),
            ]
        });
        Some((paths, view, texts))
    }

    /// Deepest `<Canvas>` nesting `walk` will follow. It recurses once per
    /// level on file-controlled XML (roxmltree parses iteratively, so only
    /// this walk bounds depth): ~10k levels overflowed the stack. Real
    /// pages nest single digits; 64 matches the DGN CFB walker's cap.
    const MAX_CANVAS_DEPTH: usize = 64;

    fn walk(
        node: roxmltree::Node,
        m: Affine,
        f: &mut impl FnMut(roxmltree::Node, Affine),
        depth: usize,
    ) {
        for child in node.children().filter(|n| n.is_element()) {
            match child.tag_name().name() {
                "Canvas" => {
                    if depth >= MAX_CANVAS_DEPTH {
                        continue;
                    }
                    let m2 = match attr(child, "RenderTransform").and_then(parse_affine) {
                        Some(local) => mul(m, local),
                        None => m,
                    };
                    walk(child, m2, f, depth + 1);
                }
                "Path" | "Glyphs" => f(child, m),
                _ => {}
            }
        }
    }

    /// The commands and numbers of the path mini-language.
    fn tokens(data: &str) -> Vec<Tok> {
        let mut toks: Vec<Tok> = Vec::new();
        let bytes = data.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let c = bytes[i] as char;
            if c.is_ascii_alphabetic() && c != 'e' && c != 'E' {
                if c == 'F' {
                    // Fill rule prefix "F0"/"F1".
                    i += 2;
                    continue;
                }
                toks.push(Tok::Cmd(c));
                i += 1;
            } else if c == '-' || c == '+' || c == '.' || c.is_ascii_digit() {
                let start = i;
                i += 1;
                while i < bytes.len() {
                    let d = bytes[i] as char;
                    let prev = bytes[i - 1] as char;
                    if d.is_ascii_digit()
                        || d == '.'
                        || d == 'e'
                        || d == 'E'
                        || ((d == '-' || d == '+') && (prev == 'e' || prev == 'E'))
                    {
                        i += 1;
                    } else {
                        break;
                    }
                }
                if let Ok(v) = data[start..i].parse() {
                    toks.push(Tok::Num(v));
                }
            } else {
                i += 1;
            }
        }
        toks
    }

    /// The path mini-language: M L H V C Q S A Z and their relative forms.
    fn parse_data(data: &str) -> Vec<SubPath> {
        let toks = tokens(data);
        let mut pb = PathBuilder::default();
        let mut cmd = 'M';
        let mut k = 0;
        let mut last_ctrl: Option<[f64; 2]> = None;
        let num = |toks: &Vec<Tok>, k: &mut usize| -> Option<f64> {
            match toks.get(*k) {
                Some(Tok::Num(v)) => {
                    *k += 1;
                    Some(*v)
                }
                _ => None,
            }
        };
        while k < toks.len() {
            if let Tok::Cmd(c) = toks[k] {
                cmd = c;
                k += 1;
                if c == 'Z' || c == 'z' {
                    pb.close();
                    continue;
                }
            }
            let cur = pb.current().unwrap_or([0.0, 0.0]);
            let relative = cmd.is_ascii_lowercase();
            let pt = |x: f64, y: f64| {
                if relative {
                    [cur[0] + x, cur[1] + y]
                } else {
                    [x, y]
                }
            };
            match cmd.to_ascii_uppercase() {
                'M' => {
                    let (Some(x), Some(y)) = (num(&toks, &mut k), num(&toks, &mut k)) else {
                        break;
                    };
                    pb.move_to(pt(x, y));
                    cmd = if relative { 'l' } else { 'L' };
                }
                'L' => {
                    let (Some(x), Some(y)) = (num(&toks, &mut k), num(&toks, &mut k)) else {
                        break;
                    };
                    pb.line_to(pt(x, y));
                }
                'H' => {
                    let Some(x) = num(&toks, &mut k) else { break };
                    pb.line_to([if relative { cur[0] + x } else { x }, cur[1]]);
                }
                'V' => {
                    let Some(y) = num(&toks, &mut k) else { break };
                    pb.line_to([cur[0], if relative { cur[1] + y } else { y }]);
                }
                'C' => {
                    let v: Vec<f64> = (0..6).filter_map(|_| num(&toks, &mut k)).collect();
                    if v.len() < 6 {
                        break;
                    }
                    let (c1, c2, p) = (pt(v[0], v[1]), pt(v[2], v[3]), pt(v[4], v[5]));
                    pb.cubic_to(c1, c2, p);
                    last_ctrl = Some(c2);
                    continue;
                }
                'S' => {
                    let v: Vec<f64> = (0..4).filter_map(|_| num(&toks, &mut k)).collect();
                    if v.len() < 4 {
                        break;
                    }
                    let c1 = last_ctrl
                        .map(|c| [2.0 * cur[0] - c[0], 2.0 * cur[1] - c[1]])
                        .unwrap_or(cur);
                    let (c2, p) = (pt(v[0], v[1]), pt(v[2], v[3]));
                    pb.cubic_to(c1, c2, p);
                    last_ctrl = Some(c2);
                    continue;
                }
                'Q' => {
                    let v: Vec<f64> = (0..4).filter_map(|_| num(&toks, &mut k)).collect();
                    if v.len() < 4 {
                        break;
                    }
                    let (q, p) = (pt(v[0], v[1]), pt(v[2], v[3]));
                    let c1 = [
                        cur[0] + 2.0 / 3.0 * (q[0] - cur[0]),
                        cur[1] + 2.0 / 3.0 * (q[1] - cur[1]),
                    ];
                    let c2 = [
                        p[0] + 2.0 / 3.0 * (q[0] - p[0]),
                        p[1] + 2.0 / 3.0 * (q[1] - p[1]),
                    ];
                    pb.cubic_to(c1, c2, p);
                }
                'A' => {
                    let v: Vec<f64> = (0..7).filter_map(|_| num(&toks, &mut k)).collect();
                    if v.len() < 7 {
                        break;
                    }
                    let end = pt(v[5], v[6]);
                    for [_, c1, c2, p] in svg_arc(
                        cur,
                        v[0],
                        v[1],
                        v[2].to_radians(),
                        v[3] != 0.0,
                        v[4] != 0.0,
                        end,
                    ) {
                        pb.cubic_to(c1, c2, p);
                    }
                }
                _ => k += 1,
            }
            last_ctrl = None;
        }
        pb.finish()
    }

    enum Tok {
        Cmd(char),
        Num(f64),
    }

    /// An SVG/XPS endpoint arc as cubic pieces.
    fn svg_arc(
        p0: [f64; 2],
        rx: f64,
        ry: f64,
        phi: f64,
        large: bool,
        sweep: bool,
        p1: [f64; 2],
    ) -> Vec<[[f64; 2]; 4]> {
        let (mut rx, mut ry) = (rx.abs(), ry.abs());
        if rx == 0.0 || ry == 0.0 || p0 == p1 {
            return vec![[p0, p0, p1, p1]];
        }
        let (c, s) = (phi.cos(), phi.sin());
        let dx = (p0[0] - p1[0]) / 2.0;
        let dy = (p0[1] - p1[1]) / 2.0;
        let x1 = c * dx + s * dy;
        let y1 = -s * dx + c * dy;
        let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
        if lambda > 1.0 {
            rx *= lambda.sqrt();
            ry *= lambda.sqrt();
        }
        let num = (rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1).max(0.0);
        let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
        let mut coef = if den > 0.0 { (num / den).sqrt() } else { 0.0 };
        if large == sweep {
            coef = -coef;
        }
        let cx1 = coef * rx * y1 / ry;
        let cy1 = -coef * ry * x1 / rx;
        let cx = c * cx1 - s * cy1 + (p0[0] + p1[0]) / 2.0;
        let cy = s * cx1 + c * cy1 + (p0[1] + p1[1]) / 2.0;
        let ang = |ux: f64, uy: f64, vx: f64, vy: f64| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
        let t1 = ang(1.0, 0.0, (x1 - cx1) / rx, (y1 - cy1) / ry);
        let mut dt = ang(
            (x1 - cx1) / rx,
            (y1 - cy1) / ry,
            (-x1 - cx1) / rx,
            (-y1 - cy1) / ry,
        );
        if !sweep && dt > 0.0 {
            dt -= std::f64::consts::TAU;
        } else if sweep && dt < 0.0 {
            dt += std::f64::consts::TAU;
        }
        let mut pieces = arc_cubics([cx, cy], rx, ry, phi, t1, dt);
        // Pin the ends so the path joins exactly.
        if let Some(first) = pieces.first_mut() {
            first[0] = p0;
        }
        if let Some(last) = pieces.last_mut() {
            last[3] = p1;
        }
        pieces
    }
}

/// Streams and packages for tests of what a sheet draws.
#[cfg(any(test, feature = "test-hooks"))]
pub mod samples {
    /// An image block of `columns` by `rows` pixels: its lower-left corner
    /// `low` from the point before it, its upper-right corner `high` from
    /// the lower-left one, and `data` in the format of `opcode`.
    pub fn image(
        opcode: u16,
        [columns, rows]: [u16; 2],
        low: [i32; 2],
        high: [i32; 2],
        data: &[u8],
    ) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend(opcode.to_le_bytes());
        body.extend(columns.to_le_bytes());
        body.extend(rows.to_le_bytes());
        for v in [low[0], low[1], high[0], high[1]] {
            body.extend(v.to_le_bytes());
        }
        // The image's identifier.
        body.extend(1i32.to_le_bytes());
        body.extend((data.len() as i32).to_le_bytes());
        body.extend(data);
        body.push(b'}');
        let mut block = vec![b'{'];
        block.extend((body.len() as i32).to_le_bytes());
        block.extend(body);
        block
    }

    /// A line whose first point is `start` from the point before it and
    /// whose second is `run` from the first.
    pub fn line(start: [i32; 2], run: [i32; 2]) -> Vec<u8> {
        let mut bytes = vec![b'l'];
        for v in [start[0], start[1], run[0], run[1]] {
            bytes.extend(v.to_le_bytes());
        }
        bytes
    }

    /// A package of one sheet, "Sheet", 300 by 200 units with one graphics
    /// unit to the unit, whose stream draws `parts`.
    pub fn package(parts: &[&[u8]]) -> Vec<u8> {
        use std::io::Write;
        let mut stream = b"(W2D V06.00)(View 0,0 300,200)".to_vec();
        for part in parts {
            stream.extend(*part);
        }
        stream.extend(b"(EndOfDWF)");
        let mut package = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        let descriptor = br#"<Page name="Sheet"><GraphicResource role="2d streaming graphics" href="sheet\sheet.w2d"/></Page>"#;
        for (name, data) in [
            ("sheet/descriptor.xml", &descriptor[..]),
            ("sheet/sheet.w2d", &stream[..]),
        ] {
            package.start_file(name, options).expect("a file starts");
            package.write_all(data).expect("a file is written");
        }
        package.finish().expect("the package ends").into_inner()
    }
}

#[cfg(test)]
mod w2d_image_tests {
    use super::samples::{image, line};
    use super::w2d;
    use super::{Path, Segment, SheetImage};

    /// One graphics unit to the model unit.
    const HEADER: &[u8] = b"(W2D V06.00)(View 0,0 1000,1000)";

    /// What a stream of `parts` draws: its paths and its images.
    fn read(parts: &[&[u8]]) -> (Vec<Path>, Vec<SheetImage>) {
        let mut stream = HEADER.to_vec();
        for part in parts {
            stream.extend(*part);
        }
        stream.extend(b"(EndOfDWF)");
        let (paths, _, _, images) = w2d::read(&stream).expect("the stream reads");
        (paths, images)
    }

    /// Where a path starts.
    fn start(path: &Path) -> [f64; 2] {
        match path.subpaths[0].segments[0] {
            Segment::Line(a, _) | Segment::Cubic(a, ..) => a,
        }
    }

    /// Two by two pixels, four bytes each in the order blue, green, red,
    /// alpha, rows from the top.
    const BGRA: [u8; 16] = [
        10, 20, 30, 255, 40, 50, 60, 128, //
        70, 80, 90, 0, 100, 110, 120, 255,
    ];

    #[test]
    fn an_rgba_image_is_read_at_its_place_with_its_pixels() {
        let (_, images) = read(&[&image(0x0007, [2, 2], [100, 200], [300, 400], &BGRA)]);

        assert_eq!(images.len(), 1);
        assert_eq!(images[0].rect, [100.0, 200.0, 400.0, 600.0]);
        assert_eq!((images[0].width, images[0].height), (2, 2));
        assert_eq!(
            images[0].pixels.as_slice(),
            [
                30, 20, 10, 255, 60, 50, 40, 128, //
                90, 80, 70, 0, 120, 110, 100, 255,
            ],
            "red, green, blue, alpha"
        );
    }

    #[test]
    fn an_rgb_image_is_opaque() {
        let data = [10, 20, 30, 40, 50, 60];
        let (_, images) = read(&[&image(0x0006, [2, 1], [0, 0], [20, 10], &data)]);

        assert_eq!(images.len(), 1);
        assert_eq!((images[0].width, images[0].height), (2, 1));
        assert_eq!(
            images[0].pixels.as_slice(),
            [10, 20, 30, 255, 40, 50, 60, 255]
        );
    }

    #[test]
    fn a_png_image_is_decoded() {
        let picture = image::RgbaImage::from_fn(4, 2, |x, y| {
            image::Rgba([x as u8 * 60, y as u8 * 200, 90, 255 - x as u8 * 40])
        });
        let mut png = Vec::new();
        picture
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("the picture is written");
        let (_, images) = read(&[&image(0x000C, [4, 2], [0, 0], [40, 20], &png)]);

        assert_eq!(images.len(), 1);
        assert_eq!((images[0].width, images[0].height), (4, 2));
        assert_eq!(images[0].pixels.as_slice(), picture.as_raw().as_slice());
    }

    #[test]
    fn a_jpeg_image_is_decoded() {
        let picture = image::RgbImage::from_pixel(16, 8, image::Rgb([200, 40, 40]));
        let mut jpeg = Vec::new();
        picture
            .write_to(
                &mut std::io::Cursor::new(&mut jpeg),
                image::ImageFormat::Jpeg,
            )
            .expect("the picture is written");
        let (_, images) = read(&[&image(0x0008, [16, 8], [0, 0], [160, 80], &jpeg)]);

        assert_eq!(images.len(), 1);
        assert_eq!((images[0].width, images[0].height), (16, 8));
        let pixel = &images[0].pixels[..4];
        assert!(
            pixel[0] > 180 && pixel[1] < 70 && pixel[2] < 70 && pixel[3] == 255,
            "{pixel:?}"
        );
    }

    #[test]
    fn an_image_lies_where_the_units_of_the_stream_put_it() {
        // Two graphics units to the model unit, the model's origin 100 of
        // them along x.
        let units = b"(Units '' ((2 0 0 0)(0 2 0 0)(0 0 1 0)(100 0 0 1)))";
        let (_, images) = read(&[units, &image(0x0007, [2, 2], [100, 200], [300, 400], &BGRA)]);

        assert_eq!(images[0].rect, [0.0, 100.0, 150.0, 300.0]);
    }

    #[test]
    fn what_is_drawn_after_an_image_goes_on_from_its_upper_right_corner() {
        let (paths, _) = read(&[
            &image(0x0007, [2, 2], [100, 200], [300, 400], &BGRA),
            &line([10, 10], [50, 0]),
        ]);

        assert_eq!(start(&paths[0]), [410.0, 610.0]);
    }

    #[test]
    fn an_image_in_a_format_that_is_not_drawn_still_moves_the_point() {
        // A Group 3 image: its lines are not decoded.
        let (paths, images) = read(&[
            &image(0x0003, [2, 2], [100, 200], [300, 400], &[0; 12]),
            &line([10, 10], [50, 0]),
        ]);

        assert!(images.is_empty());
        assert_eq!(start(&paths[0]), [410.0, 610.0]);
    }

    #[test]
    fn an_image_knows_how_many_paths_are_drawn_before_it() {
        let (paths, images) = read(&[
            &line([0, 0], [50, 0]),
            &line([0, 10], [50, 0]),
            &image(0x0007, [2, 2], [100, 200], [300, 400], &BGRA),
            &line([0, 10], [50, 0]),
        ]);

        assert_eq!(paths.len(), 3);
        assert_eq!(images[0].after, 2);
    }

    #[test]
    fn what_is_drawn_while_nothing_shows_is_left_out() {
        // "v" turns visibility off and "V" on: the first line and the first
        // image are not on the sheet.
        let (paths, images) = read(&[
            b"v",
            &line([0, 0], [50, 0]),
            &image(0x0007, [2, 2], [100, 200], [300, 400], &BGRA),
            b"V",
            &image(0x0007, [2, 2], [100, 200], [300, 400], &BGRA),
            &line([0, 10], [50, 0]),
        ]);

        assert_eq!(paths.len(), 1);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].after, 0, "the hidden line does not count");
        assert_eq!(images[0].rect, [550.0, 800.0, 850.0, 1200.0]);
    }

    #[test]
    fn an_image_without_all_its_pixels_is_left_out_and_the_stream_goes_on() {
        let (paths, images) = read(&[
            &image(0x0007, [2, 2], [100, 200], [300, 400], &BGRA[..8]),
            &line([10, 10], [50, 0]),
        ]);

        assert!(images.is_empty());
        assert_eq!(paths.len(), 1);
        assert_eq!(start(&paths[0]), [410.0, 610.0]);
    }

    #[test]
    fn an_image_without_size_is_left_out() {
        let (_, images) = read(&[
            &image(0x0007, [2, 2], [100, 200], [0, 400], &BGRA),
            &image(0x0007, [0, 2], [100, 200], [300, 400], &[]),
        ]);

        assert!(images.is_empty());
    }

    #[test]
    fn a_block_cut_short_ends_the_stream_where_it_is() {
        let mut stream = HEADER.to_vec();
        stream.extend(line([0, 0], [50, 0]));
        let block = image(0x0007, [2, 2], [100, 200], [300, 400], &BGRA);
        stream.extend(&block[..block.len() - 6]);
        let (paths, _, _, images) = w2d::read(&stream).expect("the stream reads");

        assert_eq!(paths.len(), 1);
        assert!(images.is_empty());
    }
}

#[cfg(test)]
mod w2d_sheet_rect_tests {
    use super::w2d;

    /// Two graphics units to the model unit, the model's origin 100 of them
    /// along x.
    const UNITS: &str = "((2 0 0 0)(0 2 0 0)(0 0 1 0)(100 0 0 1))";
    /// A viewport 1000 by 1000 model units from the origin, and one beside it.
    const VIEWPORT: &str = "2100,0 2100,2000 100,2000 100,0";
    const SECOND_VIEWPORT: &str = "4100,0 4100,2000 2100,2000 2100,0";

    /// The sheet rectangle of a stream with the given view and viewport
    /// contours.
    fn sheet_rect(view: Option<&str>, contours: &[&str]) -> Option<[f64; 4]> {
        let mut stream = format!("(W2D V06.00)(Units '' {UNITS})");
        if let Some(view) = view {
            stream.push_str(&format!("(View {view})"));
        }
        for contour in contours {
            stream.push_str(&format!(
                "(Viewport '' (Contour 1 4 {contour}) (Units '' {UNITS}))"
            ));
        }
        stream.push_str("(EndOfDWF)");
        w2d::read(stream.as_bytes()).expect("the stream reads").1
    }

    #[test]
    fn a_view_narrower_than_its_viewport_does_not_narrow_the_sheet() {
        // The view shows the viewport's whole width and the middle of its
        // height: what the viewport draws above and below it is on the sheet.
        let sheet = sheet_rect(Some("100,200 2100,1800"), &[VIEWPORT]);

        assert_eq!(sheet, Some([0.0, 0.0, 1000.0, 1000.0]));
    }

    #[test]
    fn the_sheet_holds_every_viewport() {
        // The view shows the first of two viewports side by side.
        let sheet = sheet_rect(Some("100,0 2100,2000"), &[VIEWPORT, SECOND_VIEWPORT]);

        assert_eq!(sheet, Some([0.0, 0.0, 2000.0, 1000.0]));
    }

    #[test]
    fn a_stream_without_a_view_is_as_large_as_its_viewports() {
        assert_eq!(
            sheet_rect(None, &[VIEWPORT]),
            Some([0.0, 0.0, 1000.0, 1000.0])
        );
        assert_eq!(
            sheet_rect(None, &[VIEWPORT, SECOND_VIEWPORT]),
            Some([0.0, 0.0, 2000.0, 1000.0])
        );
    }

    #[test]
    fn a_view_wider_than_its_viewport_stays_the_sheet() {
        let sheet = sheet_rect(Some("100,0 4100,3000"), &[VIEWPORT]);

        assert_eq!(sheet, Some([0.0, 0.0, 2000.0, 1500.0]));
    }

    #[test]
    fn a_view_alone_is_the_sheet() {
        let sheet = sheet_rect(Some("100,200 2100,1800"), &[]);

        assert_eq!(sheet, Some([0.0, 100.0, 1000.0, 900.0]));
    }
}

#[cfg(test)]
mod xps_depth_tests {
    use super::{xps, SheetEntry};

    fn entry() -> SheetEntry {
        SheetEntry {
            name: "Page1".into(),
            order: 0,
            graphics: String::new(),
            paper: ([1.0, 1.0], [0.0, 0.0]),
            paper_height_mm: 297.0,
            w2x: None,
        }
    }

    /// The report's 100 000-deep `<Canvas>` chain. roxmltree's tokenizer
    /// itself recurses per level (`parse_element` ↔ `parse_content`), so
    /// unguarded `Document::parse` died with STATUS_STACK_OVERFLOW before
    /// `walk` ever ran; `walk` was separately unbounded (both capped now).
    /// The page is rejected instead of parsed.
    #[test]
    fn deeply_nested_canvases_do_not_overflow_the_stack() {
        const DEPTH: usize = 100_000;
        let mut xml = String::with_capacity(DEPTH * 17 + 128);
        xml.push_str(
            r#"<FixedPage xmlns="http://schemas.microsoft.com/xps/2005/08" Width="100" Height="100">"#,
        );
        for _ in 0..DEPTH {
            xml.push_str("<Canvas>");
        }
        for _ in 0..DEPTH {
            xml.push_str("</Canvas>");
        }
        xml.push_str("</FixedPage>");

        assert!(xps::read(xml.as_bytes(), None, &entry(), &|_| None).is_none());
    }

    /// Ordinary nesting still walks through (and still emits geometry).
    #[test]
    fn modestly_nested_canvases_still_walk() {
        let xml = r##"<FixedPage xmlns="http://schemas.microsoft.com/xps/2005/08" Width="100" Height="100">
            <Canvas><Canvas><Path Data="M 10 10 L 50 50" Stroke="#FF0000"/></Canvas></Canvas>
        </FixedPage>"##;
        let (paths, _view, _texts) =
            xps::read(xml.as_bytes(), None, &entry(), &|_| None).expect("page parses");
        assert_eq!(paths.len(), 1);
    }

    /// Boundary at MAX_XML_DEPTH, and markup that must not count:
    /// quoted attribute values (with `</`+`<` inside), comments, CDATA,
    /// processing instructions, and self-closing tags.
    #[test]
    fn depth_scanner_counts_real_elements_only() {
        let nest = |n: usize| -> String {
            let mut s = "<r>".repeat(n);
            s.push_str(&"</r>".repeat(n));
            s
        };
        assert!(crate::xml_depth::within(
            &nest(super::MAX_XML_DEPTH),
            super::MAX_XML_DEPTH
        ));
        assert!(!crate::xml_depth::within(
            &nest(super::MAX_XML_DEPTH + 1),
            super::MAX_XML_DEPTH
        ));

        // 1000 hostile-looking chunks, actual depth 1 each.
        let mut s = String::from("<r>");
        for _ in 0..1000 {
            s.push_str(
                r#"<n t="</n><n><!-- --> <![CDATA[<b></b>]]>"/>
"#,
            );
        }
        s.push_str(&"</r>".repeat(1000));
        assert!(crate::xml_depth::within(&s, super::MAX_XML_DEPTH));

        // Self-closing tags add no depth; only real opens do.
        assert!(crate::xml_depth::within(
            &"<a/>".repeat(5000),
            super::MAX_XML_DEPTH
        ));
        assert!(crate::xml_depth::within(
            &format!(
                "<?xml version='1.0'?><a><!-- {} --></a>",
                "<b></b>".repeat(1000)
            ),
            super::MAX_XML_DEPTH
        ));
    }

    /// The w2x units resource goes through the same guarded parse; a deep
    /// one is skipped while the page itself still renders.
    #[test]
    fn deep_w2x_is_skipped_without_hurting_the_page() {
        let mut deep = String::from("<Units>");
        for _ in 0..100_000 {
            deep.push_str("<Canvas>");
        }
        for _ in 0..100_000 {
            deep.push_str("</Canvas>");
        }
        deep.push_str("</Units>");
        let xml = r##"<FixedPage xmlns="http://schemas.microsoft.com/xps/2005/08" Width="100" Height="100">
            <Path Data="M 10 10 L 50 50" Stroke="#FF0000"/>
        </FixedPage>"##;
        let (paths, _view, _texts) =
            xps::read(xml.as_bytes(), Some(deep.as_bytes()), &entry(), &|_| None)
                .expect("page parses");
        assert_eq!(paths.len(), 1);
    }

    /// A hostile descriptor.xml is dropped instead of crashing `sheets`.
    #[test]
    fn deep_descriptor_produces_no_sheets() {
        let mut deep = String::from("<Page>");
        for _ in 0..100_000 {
            deep.push_str("<Canvas>");
        }
        for _ in 0..100_000 {
            deep.push_str("</Canvas>");
        }
        deep.push_str("</Page>");
        let mut files = std::collections::HashMap::new();
        files.insert("3D/descriptor.xml".to_string(), deep.into_bytes());
        assert!(super::sheets(&files).is_empty());
    }
}

#[cfg(test)]
mod w2d_string_tests {
    use super::w2d;

    /// A stream with texts from (100, 200) on, each 50 above the one before:
    /// a font height, then a text opcode for each of `strings`, given as the
    /// bytes of its string operand.
    fn text_stream(strings: &[Vec<u8>]) -> Vec<u8> {
        let mut stream = b"(W2D V06.00)V".to_vec();
        stream.extend_from_slice(&[0x06, 0x20, 0x00]);
        stream.extend_from_slice(&500i32.to_le_bytes());
        for (index, string) in strings.iter().enumerate() {
            let (dx, dy) = if index == 0 { (100, 200) } else { (0, 50) };
            stream.push(b'x');
            stream.extend_from_slice(&i32::to_le_bytes(dx));
            stream.extend_from_slice(&i32::to_le_bytes(dy));
            stream.extend_from_slice(string);
        }
        stream.extend_from_slice(b"(EndOfDWF)");
        stream
    }

    /// A string as a binary stream writes one that is not plain ASCII: a
    /// brace, a 32-bit count of characters, their UTF-16 units and a brace.
    fn braced(text: &str) -> Vec<u8> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut string = vec![b'{'];
        string.extend_from_slice(&(units.len() as i32).to_le_bytes());
        for unit in units {
            string.extend_from_slice(&unit.to_le_bytes());
        }
        string.push(b'}');
        string
    }

    #[test]
    fn a_string_between_braces_is_its_utf16_units() {
        let text = "\u{d1}and\u{fa} \u{f8} 25 \u{2014} \u{ab}sala\u{bb}";

        let (_, _, texts, _) = w2d::read(&text_stream(&[braced(text)])).expect("the stream reads");

        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0].text, text);
        assert_eq!(texts[0].origin, [100.0, 200.0]);
    }

    #[test]
    fn what_follows_a_braced_string_is_still_read() {
        let stream = text_stream(&[braced("caf\u{e9}"), b"'ROOM 12'".to_vec()]);

        let (_, _, texts, _) = w2d::read(&stream).expect("the stream reads");

        let read: Vec<&str> = texts.iter().map(|text| text.text.as_str()).collect();
        assert_eq!(read, vec!["caf\u{e9}", "ROOM 12"]);
        assert_eq!(texts[1].origin, [100.0, 250.0]);
    }

    #[test]
    fn quoted_and_counted_strings_read_as_before() {
        let counted = {
            let units: Vec<u16> = "na\u{ef}ve".encode_utf16().collect();
            let mut string = vec![units.len() as u8];
            for unit in units {
                string.extend_from_slice(&unit.to_le_bytes());
            }
            string
        };
        let stream = text_stream(&[b"'ROOM 12'".to_vec(), counted]);

        let (_, _, texts, _) = w2d::read(&stream).expect("the stream reads");

        let read: Vec<&str> = texts.iter().map(|text| text.text.as_str()).collect();
        assert_eq!(read, vec!["ROOM 12", "na\u{ef}ve"]);
    }

    #[test]
    fn xps_parse_color_rejects_multibyte_and_invalid_hex() {
        assert_eq!(super::xps::parse_color("#112233"), Some([0x11, 0x22, 0x33]));
        assert_eq!(
            super::xps::parse_color("#80112233"),
            Some([0x11, 0x22, 0x33])
        );
        // 8-byte UTF-8 payloads must not panic on `&hex[2..]`.
        assert_eq!(super::xps::parse_color("#éééé"), None);
        assert_eq!(super::xps::parse_color("#日本語ab"), None);
        assert_eq!(super::xps::parse_color("#ZZZZZZ"), None);
        assert_eq!(super::xps::parse_color("#ZZZZZZZZ"), None);
    }
}
