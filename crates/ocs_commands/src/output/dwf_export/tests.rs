use super::*;
use crate::output::plot::{PlotContent, PlotImage, PlotOptions, PlotQuality, PlotWire};
use crate::scene::model::hatch_model::{GradientKind, HatchModel, HatchPattern, PatFamily};
use crate::scene::model::image_model::{ImageModel, ImageQuadVertex};
use crate::scene::model::underlay_vector::dwf as reader;
use crate::scene::model::underlay_vector::{Segment, Sheet, SubPath};
use crate::scene::WireModel;
use std::io::Read;

/// One graphics unit on paper, in millimetres: what a coordinate may be
/// off by after rounding to the stream's integers.
const UNIT_MM: f64 = 25.4 / 1200.0;

fn page(content: PlotContent, w: f64, h: f64) -> PlotPage {
    PlotPage {
        content,
        paper_w: w,
        paper_h: h,
        offset_x: 0.0,
        offset_y: 0.0,
        rotation_deg: 0,
        content_rotation: 0.0,
        scale: 1.0,
        clip: None,
        options: PlotOptions::default(),
        plot_style: None,
        geopdf: None,
        stamp: None,
    }
}

fn wire(points: Vec<[f32; 3]>, color: [f32; 4]) -> WireModel {
    WireModel::solid("1A".to_string(), points, color, false)
}

fn wires(list: Vec<WireModel>) -> PlotContent {
    PlotContent {
        wires: std::sync::Arc::new(
            list.into_iter()
                .map(|wire| PlotWire {
                    wire,
                    draw_depth: 0.5,
                })
                .collect(),
        ),
        ..Default::default()
    }
}

fn square_hatch(pattern: HatchPattern, name: &str, color: [f32; 4]) -> HatchModel {
    HatchModel {
        entity: None,
        effective_layer: None,
        pattern_origin: None,
        render_instance: None,
        world_origin: [0.0, 0.0],
        boundary: std::sync::Arc::new(vec![
            [20.0, 20.0],
            [40.0, 20.0],
            [40.0, 40.0],
            [20.0, 40.0],
        ]),
        boundary_wcs: None,
        fill_plane: None,
        fill_plane_boundary: None,
        boundary_exterior: None,
        boundary_sources: None,
        boundary_paths: None,
        style: document::entities::HatchStyleType::Normal,
        pattern,
        name: name.to_string(),
        color,
        aci: 0,
        line_weight_px: 1.0,
        angle_offset: 0.0,
        scale: 1.0,
        draw_depth: 0.3,
    }
}

fn run(text: &str, origin: [f64; 2], height: f32, rotation: f32, font: &str) -> WireModel {
    WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: crate::scene::model::wire_model::WireExtras {
                searchable_text: vec![SearchableTextRun {
                    text: text.to_string(),
                    origin: [origin[0], origin[1], 0.0],
                    height,
                    rotation,
                    color: [0.0, 0.0, 1.0, 1.0],
                    bold: false,
                    font: font.to_string(),
                    adv_width: 10.0,
                    ..Default::default()
                }],
                ..Default::default()
            }
            .into_optional(),
            ..Default::default()
        }),
        ..WireModel::default()
    }
}

/// The page as the sheet "Model" of a package, read back by the underlay
/// reader.
fn read(page: &PlotPage) -> Sheet {
    let bytes = build_dwf(
        &[DwfSheet {
            name: "Model",
            page,
        }],
        None,
    )
    .expect("builds");
    reader::sheet(&bytes, "Model").expect("the reader opens the sheet")
}

/// [`read`] with the glyphs of the atlas the page's text was laid out on.
fn read_with(page: &PlotPage, glyphs: &GlyphSnapshot) -> Sheet {
    let bytes = build_dwf_with_glyphs(
        &[DwfSheet {
            name: "Model",
            page,
        }],
        None,
        Some(glyphs),
        &[],
    )
    .expect("builds");
    reader::sheet(&bytes, "Model").expect("the reader opens the sheet")
}

/// `text` 10 high at (20, 20) in a font of pen strokes: its glyph quads,
/// the run the search layer carries for it and the atlas it was laid out
/// on. An atlas of its own, so no other test moves its tiles.
fn pen_text(text: &str) -> (WireModel, GlyphSnapshot) {
    laid_out(text, 0.0, 1.0, 0.0)
}

/// [`pen_text`] turned by `rotation`, with a width factor and an oblique
/// angle; its run is turned with it.
fn laid_out(
    text: &str,
    rotation: f32,
    width_factor: f32,
    oblique: f32,
) -> (WireModel, GlyphSnapshot) {
    let mut atlas = crate::scene::text::sdf_atlas::GlyphAtlas::new(256, 256);
    let (quads, _) = crate::scene::text::glyph_quads::layout_glyph_quads(
        &mut atlas,
        10.0,
        rotation,
        width_factor,
        oblique,
        1.0,
        "txt",
        false,
        text,
    );
    let mut wire = run(text, [20.0, 20.0], 10.0, rotation, "txt");
    crate::scene::pipeline::text_gpu::push_glyph_vertices(
        &mut wire.text_verts,
        &quads,
        [20.0, 20.0, 0.0],
        1.0,
        [0.0, 0.0, 1.0, 1.0],
        0.0,
    );
    (wire, GlyphSnapshot::from_atlas(&atlas))
}

/// Makes a glyph of the atlas a filled one: the lower right half of its
/// tile.
fn fill_half(glyph: &mut crate::scene::text::sdf_atlas::GlyphExport) {
    let (low, high) = (glyph.plane_min, glyph.plane_max);
    glyph.fill_tris = vec![low, [high[0], low[1]], high];
}

/// The corners of a glyph quad: lower left, lower right, upper right,
/// upper left.
fn quad_corners(quad: &[crate::scene::pipeline::text_gpu::TextVertex]) -> [[f64; 2]; 4] {
    [0, 1, 2, 3].map(|index| {
        let vertex = &quad[index];
        [
            vertex.pos[0] as f64 + vertex.pos_low[0] as f64,
            vertex.pos[1] as f64 + vertex.pos_low[1] as f64,
        ]
    })
}

/// The area of a glyph quad.
fn quad_area(quad: &[crate::scene::pipeline::text_gpu::TextVertex]) -> f64 {
    let [a, b, _, d] = quad_corners(quad);
    ((b[0] - a[0]) * (d[1] - a[1]) - (b[1] - a[1]) * (d[0] - a[0])).abs()
}

/// The straight pieces of the sheet's stroked paths, in order.
fn strokes(sheet: &Sheet) -> Vec<[[f64; 2]; 2]> {
    sheet
        .paths
        .iter()
        .filter(|path| path.stroke.is_some())
        .flat_map(|path| &path.subpaths)
        .flat_map(|subpath| &subpath.segments)
        .map(|segment| match segment {
            Segment::Line(a, b) => [*a, *b],
            Segment::Cubic(a, _, _, d) => [*a, *d],
        })
        .collect()
}

/// Twice the area the sheet's filled paths cover, each closed subpath a
/// polygon.
fn filled_area(sheet: &Sheet) -> f64 {
    sheet
        .paths
        .iter()
        .filter(|path| path.fill.is_some())
        .flat_map(|path| &path.subpaths)
        .map(|subpath| {
            subpath
                .segments
                .iter()
                .map(|segment| match segment {
                    Segment::Line(a, b) | Segment::Cubic(a, _, _, b) => {
                        a[0] * b[1] - b[0] * a[1]
                    }
                })
                .sum::<f64>()
                .abs()
                / 2.0
        })
        .sum()
}

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
/// A quad 40 by 20 standing upright with its lower left corner at (20, 30).
const QUAD: [[f32; 2]; 4] = [[20.0, 30.0], [60.0, 30.0], [60.0, 50.0], [20.0, 50.0]];

/// A pixel as the stream holds it: blue, green, red, alpha.
fn bgra([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    [b, g, r, a]
}

/// A picture `width` pixels wide on the quad `corners` (lower left, lower
/// right, upper right, upper left), whole and opaque, its pixels given
/// from the top row.
fn picture(pixels: &[[u8; 4]], width: u32, corners: [[f32; 2]; 4]) -> PlotImage {
    let corners = corners.map(|[x, y]| [x, y, 0.0]);
    let vertex = |corner: usize, uv: [f32; 2]| ImageQuadVertex {
        pos: corners[corner],
        uv,
        pos_low: [0.0; 3],
    };
    PlotImage {
        image: ImageModel {
            render_instance: None,
            entity: None,
            file_path: String::new(),
            pixels: std::sync::Arc::new(pixels.concat()),
            width,
            height: pixels.len() as u32 / width,
            opacity: 1.0,
            corners,
            corners_low: [[0.0; 3]; 4],
            draw_depth: 0.4,
            backdrop: false,
            verts: vec![
                vertex(0, [0.0, 1.0]),
                vertex(1, [1.0, 1.0]),
                vertex(2, [1.0, 0.0]),
                vertex(0, [0.0, 1.0]),
                vertex(2, [1.0, 0.0]),
                vertex(3, [0.0, 0.0]),
            ],
            pixelated: true,
            use_alpha: true,
            cuts: Vec::new(),
            turned_cuts: Vec::new(),
            atlas: None,
        },
        clips: Vec::new(),
        raster_fade: 0,
        region_adjustments: None,
        underlay_page: None,
    }
}

fn pictures(list: Vec<PlotImage>) -> PlotContent {
    PlotContent {
        images: list,
        ..Default::default()
    }
}

/// A raster image of a sheet's stream.
struct StreamImage {
    cols: usize,
    rows: usize,
    /// Its lower left and upper right corners on the sheet, millimetres.
    low: [f64; 2],
    high: [f64; 2],
    /// Four bytes a pixel (blue, green, red, alpha), rows from the top.
    pixels: Vec<u8>,
}

impl StreamImage {
    /// The pixel that covers a point of the sheet.
    fn at(&self, mm: [f64; 2]) -> [u8; 4] {
        let across = (mm[0] - self.low[0]) / (self.high[0] - self.low[0]);
        let down = (self.high[1] - mm[1]) / (self.high[1] - self.low[1]);
        let col = ((across * self.cols as f64) as usize).min(self.cols - 1);
        let row = ((down * self.rows as f64) as usize).min(self.rows - 1);
        let k = (row * self.cols + col) * 4;
        [
            self.pixels[k],
            self.pixels[k + 1],
            self.pixels[k + 2],
            self.pixels[k + 3],
        ]
    }
}

/// The raster images of the page's stream. The stream is walked opcode
/// by opcode, since an image's corners are given from the current point
/// like every other coordinate.
fn stream_images(page: &PlotPage) -> Vec<StreamImage> {
    let bytes = build_dwf(
        &[DwfSheet {
            name: "Model",
            page,
        }],
        None,
    )
    .expect("builds");
    let files = unzip(&bytes);
    let stream = files
        .iter()
        .find(|(name, _)| name.ends_with(".w2d"))
        .map(|(_, data)| data.as_slice())
        .expect("a graphics stream");
    let short = |i: usize| i16::from_le_bytes([stream[i], stream[i + 1]]) as i64;
    let long = |i: usize| i32::from_le_bytes(stream[i..i + 4].try_into().unwrap()) as i64;
    let word = |i: usize| u16::from_le_bytes([stream[i], stream[i + 1]]) as usize;
    let mut at = [0i64; 2];
    let mut images = Vec::new();
    let mut i = 0;
    while i < stream.len() {
        match stream[i] {
            b' ' | b'\t' | b'\r' | b'\n' | b'V' | b'v' => i += 1,
            b'(' => {
                // To the bracket that closes it, quoted text aside.
                let (mut depth, mut quoted) = (0, false);
                loop {
                    let c = stream[i];
                    i += 1;
                    match c {
                        b'\'' => quoted = !quoted,
                        b'(' if !quoted => depth += 1,
                        b')' if !quoted => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
            0x03 | 0x17 => i += 5,
            b'O' => {
                at = [long(i + 1), long(i + 5)];
                i += 9;
            }
            op @ (0x10 | 0x14 | b'p' | b't') => {
                i += 1;
                let mut count = stream[i] as usize;
                i += 1;
                if count == 0 {
                    count = 256 + word(i);
                    i += 2;
                }
                for _ in 0..count {
                    if matches!(op, b'p' | b't') {
                        at = [at[0] + long(i), at[1] + long(i + 4)];
                        i += 8;
                    } else {
                        at = [at[0] + short(i), at[1] + short(i + 2)];
                        i += 4;
                    }
                }
            }
            // The writer's font: a mask and its four fields.
            0x06 => i += 11,
            b'x' => {
                at = [at[0] + long(i + 1), at[1] + long(i + 5)];
                i += 9;
                if stream[i] == b'{' {
                    i += 5 + 2 * long(i + 1) as usize + 1;
                } else {
                    i += 1;
                    while stream[i] != b'\'' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'{' => {
                let size = long(i + 1) as usize;
                let body = i + 5;
                if word(body) == 0x0007 {
                    let (cols, rows) = (word(body + 2), word(body + 4));
                    let low = [at[0] + long(body + 6), at[1] + long(body + 10)];
                    let high = [low[0] + long(body + 14), low[1] + long(body + 18)];
                    let length = long(body + 26) as usize;
                    assert_eq!(length, cols * rows * 4, "four bytes a pixel");
                    assert_eq!(size, 2 + 28 + length + 1, "the size of the block");
                    assert_eq!(stream[body + 30 + length], b'}', "the block closes");
                    images.push(StreamImage {
                        cols,
                        rows,
                        low: low.map(|v| v as f64 / UNITS_PER_MM),
                        high: high.map(|v| v as f64 / UNITS_PER_MM),
                        pixels: stream[body + 30..body + 30 + length].to_vec(),
                    });
                    // The current point ends on the image's far corner.
                    at = high;
                }
                i += 5 + size;
            }
            other => panic!("an opcode the walk does not know: {other:#04x} at {i}"),
        }
    }
    images
}

fn near(a: [f64; 2], b: [f64; 2], tolerance: f64) -> bool {
    (a[0] - b[0]).abs() <= tolerance && (a[1] - b[1]).abs() <= tolerance
}

fn unzip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a zip");
    (0..archive.len())
        .map(|index| {
            let mut file = archive.by_index(index).expect("an entry");
            let mut data = Vec::new();
            file.read_to_end(&mut data).expect("inflates");
            (file.name().expect("an entry name").to_string(), data)
        })
        .collect()
}

#[test]
fn a_dwf_export_removes_the_temporary_file_of_a_stopped_export() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("plan.dwf");
    let stopped = crate::io::stopped_save_temp(&path).unwrap();

    export_dwf(&page(PlotContent::default(), 297.0, 210.0), "Model", &path).unwrap();

    assert!(path.exists());
    assert!(!stopped.exists());
}

#[test]
fn an_empty_page_is_a_dwf_6_package_with_one_sheet() {
    let empty = page(PlotContent::default(), 297.0, 210.0);
    let bytes = build_dwf(
        &[DwfSheet {
            name: "Model",
            page: &empty,
        }],
        None,
    )
    .expect("builds");

    assert!(bytes.starts_with(b"(DWF V06.00)"), "the package tag");
    let files = unzip(&bytes);
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names[0], "manifest.xml", "{names:?}");
    assert_eq!(
        names
            .iter()
            .filter(|name| name.ends_with("descriptor.xml"))
            .count(),
        1,
        "{names:?}"
    );
    let stream = files
        .iter()
        .find(|(name, _)| name.ends_with(".w2d"))
        .map(|(_, data)| data)
        .expect("a graphics stream");
    assert!(stream.starts_with(b"(W2D V06.00)"));
    assert!(stream.ends_with(b"(EndOfDWF)"));
    assert_eq!(reader::sheet_names(&bytes), Some(vec!["Model".to_string()]));
}

#[test]
fn the_zip_counts_its_offsets_from_the_start_of_the_file() {
    let empty = page(PlotContent::default(), 297.0, 210.0);
    let bytes = build_dwf(
        &[DwfSheet {
            name: "Model",
            page: &empty,
        }],
        None,
    )
    .expect("builds");

    // The end record names where the directory starts, and the
    // directory where its first file does: right after the tag.
    let end = bytes
        .windows(4)
        .rposition(|window| window == b"PK\x05\x06")
        .expect("the zip's end record");
    let offset = |at: usize| {
        u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes")) as usize
    };
    let directory = offset(end + 16);
    assert_eq!(&bytes[directory..directory + 4], b"PK\x01\x02");
    assert_eq!(offset(directory + 42), 12);
    assert_eq!(&bytes[12..16], b"PK\x03\x04");
}

#[test]
fn the_sheet_reads_back_at_its_paper_size() {
    let sheet = read(&page(PlotContent::default(), 297.0, 210.0));

    let [x0, y0, x1, y1] = sheet.rect;
    assert!(near([x0, y0], [0.0, 0.0], UNIT_MM), "{:?}", sheet.rect);
    assert!(near([x1, y1], [297.0, 210.0], UNIT_MM), "{:?}", sheet.rect);
}

#[test]
fn the_descriptor_names_the_paper_and_the_scale_to_it() {
    let empty = page(PlotContent::default(), 420.0, 297.0);
    let bytes = build_dwf(
        &[DwfSheet {
            name: "A3 <plan>",
            page: &empty,
        }],
        None,
    )
    .expect("builds");

    let files = unzip(&bytes);
    let descriptor = files
        .iter()
        .find(|(name, _)| name.ends_with("descriptor.xml"))
        .map(|(_, data)| String::from_utf8(data.clone()).expect("utf-8"))
        .expect("a descriptor");
    let xml = roxmltree::Document::parse(&descriptor).expect("well-formed descriptor");
    let page_node = xml.root_element();
    assert_eq!(page_node.attribute("name"), Some("A3 <plan>"));
    let paper = xml
        .descendants()
        .find(|node| node.tag_name().name() == "Paper")
        .expect("a Paper element");
    assert_eq!(paper.attribute("units"), Some("mm"));
    assert_eq!(paper.attribute("width"), Some("420"));
    assert_eq!(paper.attribute("height"), Some("297"));
    let graphics = xml
        .descendants()
        .find(|node| node.tag_name().name() == "GraphicResource")
        .expect("a graphics resource");
    let transform: Vec<f64> = graphics
        .attribute("transform")
        .expect("a transform")
        .split_whitespace()
        .map(|value| value.parse().expect("a number"))
        .collect();
    assert_eq!(transform.len(), 16);
    assert!((transform[0] - UNIT_MM).abs() < 1e-12, "{transform:?}");
    assert!((transform[5] - UNIT_MM).abs() < 1e-12, "{transform:?}");
    let manifest = files
        .iter()
        .find(|(name, _)| name == "manifest.xml")
        .map(|(_, data)| String::from_utf8(data.clone()).expect("utf-8"))
        .expect("a manifest");
    roxmltree::Document::parse(&manifest).expect("well-formed manifest");
}

#[test]
fn a_wire_reads_back_where_it_was_drawn_in_its_colour() {
    let content = wires(vec![wire(
        vec![[10.0, 20.0, 0.0], [110.0, 20.0, 0.0], [110.0, 70.0, 0.0]],
        [1.0, 0.0, 0.0, 1.0],
    )]);

    let sheet = read(&page(content, 297.0, 210.0));

    let lines = strokes(&sheet);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(near(lines[0][0], [10.0, 20.0], UNIT_MM), "{lines:?}");
    assert!(near(lines[0][1], [110.0, 20.0], UNIT_MM), "{lines:?}");
    assert!(near(lines[1][1], [110.0, 70.0], UNIT_MM), "{lines:?}");
    assert_eq!(
        sheet.paths[0].stroke.map(|stroke| stroke.0),
        Some([255, 0, 0])
    );
}

#[test]
fn a_plot_scale_reads_back_in_drawing_units() {
    // Half a millimetre of paper for each drawing unit.
    let content = wires(vec![wire(
        vec![[0.0, 0.0, 0.0], [100.0, 40.0, 0.0]],
        [0.0, 0.0, 0.0, 1.0],
    )]);
    let mut scaled = page(content, 297.0, 210.0);
    scaled.scale = 0.5;

    let sheet = read(&scaled);

    let lines = strokes(&sheet);
    assert!(near(lines[0][1], [100.0, 40.0], 2.0 * UNIT_MM), "{lines:?}");
    assert!(
        near(
            [sheet.rect[2], sheet.rect[3]],
            [594.0, 420.0],
            2.0 * UNIT_MM
        ),
        "{:?}",
        sheet.rect
    );
}

#[test]
fn a_pen_up_starts_a_new_stroke() {
    let content = wires(vec![wire(
        vec![
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [f32::NAN, f32::NAN, f32::NAN],
            [50.0, 5.0, 0.0],
            [60.0, 5.0, 0.0],
        ],
        [0.0, 0.0, 0.0, 1.0],
    )]);

    let sheet = read(&page(content, 297.0, 210.0));

    let lines = strokes(&sheet);
    assert_eq!(lines.len(), 2, "no stroke joins the two runs: {lines:?}");
    assert!(near(lines[1][0], [50.0, 5.0], UNIT_MM), "{lines:?}");
}

#[test]
fn a_lineweight_reads_back_in_millimetres() {
    let mut thick = wire(
        vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
        [0.0, 0.0, 0.0, 1.0],
    );
    // 96 px to the inch: 0.5 mm.
    thick.line_weight_px = 0.5 * 96.0 / 25.4;

    let sheet = read(&page(wires(vec![thick]), 297.0, 210.0));

    let width = sheet.paths[0].stroke.expect("a stroke").1;
    assert!((width - 0.5).abs() <= UNIT_MM, "{width}");
}

#[test]
fn a_white_wire_plots_black_as_on_paper() {
    let content = wires(vec![wire(
        vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
        [1.0, 1.0, 1.0, 1.0],
    )]);

    let sheet = read(&page(content, 297.0, 210.0));

    assert_eq!(
        sheet.paths[0].stroke.map(|stroke| stroke.0),
        Some([0, 0, 0])
    );
}

#[test]
fn a_wire_drawn_on_top_comes_later_in_the_stream() {
    let red = wire(
        vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
        [1.0, 0.0, 0.0, 1.0],
    );
    let blue = wire(
        vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
        [0.0, 0.0, 1.0, 1.0],
    );
    let content = PlotContent {
        wires: std::sync::Arc::new(vec![
            PlotWire {
                wire: red,
                draw_depth: 0.8,
            },
            PlotWire {
                wire: blue,
                draw_depth: 0.2,
            },
        ]),
        ..Default::default()
    };

    let sheet = read(&page(content, 297.0, 210.0));

    let colors: Vec<[u8; 3]> = sheet
        .paths
        .iter()
        .filter_map(|path| path.stroke.map(|stroke| stroke.0))
        .collect();
    assert_eq!(colors, vec![[0, 0, 255], [255, 0, 0]]);
}

#[test]
fn a_filled_triangle_reads_back_filled() {
    let mut fill = WireModel {
        color: [0.0, 0.0, 1.0, 1.0],
        ..WireModel::default()
    };
    fill.fill_tris = vec![[5.0, 5.0, 0.0], [25.0, 5.0, 0.0], [5.0, 15.0, 0.0]];

    let sheet = read(&page(wires(vec![fill]), 297.0, 210.0));

    let filled: Vec<_> = sheet
        .paths
        .iter()
        .filter(|path| path.fill.is_some())
        .collect();
    assert_eq!(filled.len(), 1);
    assert_eq!(filled[0].fill, Some([0, 0, 255]));
    assert!(
        (filled_area(&sheet) - 100.0).abs() < 1.0,
        "{}",
        filled_area(&sheet)
    );
}

/// A face of a shaded view keeps the tones of its light, whatever a plot style makes of
/// the colour of its object.
#[test]
fn a_plot_style_leaves_the_faces_of_a_shaded_view_alone() {
    let mut black = PlotStyleTable::identity("black.ctb");
    black.aci_entries[5].color = Some([0; 3]);
    for (of_a_view, color) in [(true, [51, 102, 204]), (false, [0; 3])] {
        let mut face = WireModel {
            color: [0.2, 0.4, 0.8, 1.0],
            ..WireModel::default()
        };
        face.fill_tris = vec![[5.0, 5.0, 0.0], [25.0, 5.0, 0.0], [5.0, 15.0, 0.0]];
        (face.aci, face.fill_is_3d) = (5, of_a_view);
        let mut page = page(wires(vec![face]), 297.0, 210.0);
        page.plot_style = Some(black.clone());
        let filled: Vec<_> = read(&page).paths.iter().filter_map(|path| path.fill).collect();
        assert_eq!(filled, [color]);
    }
}

#[test]
fn a_solid_hatch_reads_back_as_its_area() {
    let content = PlotContent {
        hatches: vec![square_hatch(
            HatchPattern::Solid,
            "SOLID",
            [1.0, 1.0, 0.0, 1.0],
        )],
        ..Default::default()
    };

    let sheet = read(&page(content, 297.0, 210.0));

    assert!(
        (filled_area(&sheet) - 400.0).abs() < 1.0,
        "{}",
        filled_area(&sheet)
    );
    assert!(sheet
        .paths
        .iter()
        .all(|path| path.fill == Some([255, 255, 0])));
}

/// A gradient page: red to white over a square at 30°, for colour 1.
fn gradient_page(kind: GradientKind, invert: bool) -> PlotPage {
    let pattern = HatchPattern::Gradient {
        angle_deg: 30.0,
        color2: [1.0; 4],
        kind,
        invert,
        shift: 0.4,
        frame: None,
    };
    let mut hatch = square_hatch(pattern, "GRADIENT", [1.0, 0.0, 0.0, 1.0]);
    hatch.aci = 1;
    page(PlotContent { hatches: vec![hatch], ..Default::default() }, 297.0, 210.0)
}

/// The colour the sheet shows at a point: that of the last fill over it.
fn shown_at(sheet: &Sheet, [x, y]: [f64; 2]) -> Option<[u8; 3]> {
    let covers = |subpaths: &[SubPath]| {
        subpaths.iter().any(|triangle| {
            let sides = triangle.segments.iter().map(|segment| match segment {
                Segment::Line(a, b) | Segment::Cubic(a, _, _, b) => {
                    (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])
                }
            });
            let sides: Vec<f64> = sides.collect();
            sides.iter().all(|s| *s >= 0.0) || sides.iter().all(|s| *s <= 0.0)
        })
    };
    let mut drawn = sheet.paths.iter().rev().filter(|path| path.fill.is_some());
    drawn.find(|path| covers(&path.subpaths))?.fill
}

/// Every gradient shape is drawn between its own two colours, as on the
/// screen: its white stays white and a colour-dependent table leaves it
/// alone.
#[test]
fn a_gradient_reads_back_in_its_shades() {
    let mut table = PlotStyleTable::identity("Grey.ctb");
    table.aci_entries[1].color = Some([90; 3]);
    for (kind, invert) in GradientKind::CHOICES {
        let mut page = gradient_page(kind, invert);
        page.plot_style = Some(table.clone());
        let sheet = read(&page);
        let frame = page.content.hatches[0].gradient_box(30.0).unwrap();
        for (x, y) in (0..81).map(|k| (21.0 + 2.25 * (k % 9) as f64, 21.0 + 2.25 * (k / 9) as f64)) {
            let [u, w] = frame.along([x, y]);
            let light = (frame.mix(kind, invert, 0.4, u, w) * 255.0) as i32;
            let [r, g, b] = shown_at(&sheet, [x, y]).expect("the fill covers the point");
            assert!(
                r == 255 && g == b && (g as i32 - light).abs() <= 5,
                "{kind:?} {invert} at ({x}, {y}): {:?}, not {light}",
                [r, g, b]
            );
        }
    }
}

/// A named plot style with a colour paints the whole fill in it.
#[test]
fn a_named_plot_style_colours_the_whole_gradient() {
    let mut page = gradient_page(GradientKind::Linear, false);
    let mut table = PlotStyleTable::identity("Grey.stb");
    table.is_stb = true;
    let mut normal = table.aci_entries[1].clone();
    normal.color = Some([90; 3]);
    table.named_entries.insert("Normal".to_string(), normal);
    page.plot_style = Some(table);
    let sheet = read(&page);
    assert!(!sheet.paths.is_empty());
    assert!(sheet.paths.iter().all(|path| path.fill == Some([90; 3])));
}

#[test]
fn a_wipeout_reads_back_white() {
    let content = PlotContent {
        wipeouts: vec![square_hatch(
            HatchPattern::Solid,
            "WIPEOUT_FILL",
            [0.2, 0.2, 0.2, 1.0],
        )],
        ..Default::default()
    };

    let sheet = read(&page(content, 297.0, 210.0));

    assert!(
        (filled_area(&sheet) - 400.0).abs() < 1.0,
        "{}",
        filled_area(&sheet)
    );
    assert!(sheet
        .paths
        .iter()
        .all(|path| path.fill == Some([255, 255, 255])));
}

#[test]
fn a_pattern_hatch_reads_back_as_its_lines() {
    // Horizontal lines 5 apart across a square from 20 to 40.
    let pattern = HatchPattern::Pattern(vec![PatFamily {
        angle_deg: 0.0,
        x0: 0.0,
        y0: 0.0,
        dx: 0.0,
        dy: 5.0,
        dashes: Vec::new(),
    }]);
    let content = PlotContent {
        hatches: vec![square_hatch(pattern, "LINES", [0.0, 1.0, 0.0, 1.0])],
        ..Default::default()
    };

    let sheet = read(&page(content, 297.0, 210.0));

    let lines = strokes(&sheet);
    assert!(lines.len() >= 3, "{lines:?}");
    for [a, b] in &lines {
        assert!((a[1] - b[1]).abs() <= UNIT_MM, "a level line: {a:?} {b:?}");
        assert!((a[0] - b[0]).abs() > 19.0, "across the square: {a:?} {b:?}");
    }
    assert_eq!(filled_area(&sheet), 0.0, "no fill for a pattern");
}

#[test]
fn text_reads_back_with_its_font_height_and_rotation() {
    let quarter = std::f32::consts::FRAC_PI_2;
    let content = wires(vec![run("ROOM 12", [20.0, 30.0], 5.0, quarter, "Arial")]);

    let sheet = read(&page(content, 297.0, 210.0));

    assert_eq!(sheet.texts.len(), 1);
    let text = &sheet.texts[0];
    assert_eq!(text.text, "ROOM 12");
    assert!(
        near(text.origin, [20.0, 30.0], UNIT_MM),
        "{:?}",
        text.origin
    );
    assert!((text.height - 5.0).abs() < 0.02, "{}", text.height);
    assert!(
        (text.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-3,
        "{}",
        text.rotation
    );
    assert_eq!(text.font, "Arial");
    assert_eq!(text.color, [0, 0, 255]);
}

#[test]
fn text_beyond_ascii_reads_back() {
    let content = wires(vec![
        run("Ñandú ø 25 — «sala»", [20.0, 30.0], 5.0, 0.0, "Arial"),
        run("it's 3\\4", [20.0, 50.0], 5.0, 0.0, "Arial"),
    ]);

    let sheet = read(&page(content, 297.0, 210.0));

    let texts: Vec<&str> = sheet.texts.iter().map(|text| text.text.as_str()).collect();
    assert_eq!(texts, vec!["Ñandú ø 25 — «sala»", "it's 3\\4"]);
}

#[test]
fn text_beyond_ascii_goes_between_braces() {
    let content = wires(vec![run("Ñandú", [20.0, 30.0], 5.0, 0.0, "Arial")]);
    let written = page(content, 297.0, 210.0);

    let bytes = build_dwf(
        &[DwfSheet {
            name: "Model",
            page: &written,
        }],
        None,
    )
    .expect("builds");

    let files = unzip(&bytes);
    let stream = files
        .iter()
        .find(|(name, _)| name.ends_with(".w2d"))
        .map(|(_, data)| data)
        .expect("a graphics stream");
    // A brace, the count of characters in 32 bits, the UTF-16 units, a brace.
    let mut string = vec![b'{'];
    string.extend_from_slice(&5i32.to_le_bytes());
    for unit in "Ñandú".encode_utf16() {
        string.extend_from_slice(&unit.to_le_bytes());
    }
    string.push(b'}');
    assert!(
        stream
            .windows(string.len())
            .any(|window| window == string.as_slice()),
        "the string in the stream's binary form"
    );
}

#[test]
fn text_in_a_font_of_pen_strokes_goes_out_as_its_strokes() {
    use crate::scene::text::glyph_to_world::{self, QuadBasis};

    let (mut text, glyphs) = pen_text("A");
    text.line_weight_px = 2.0;
    let text_px = text.line_weight_px;
    // Every piece of the glyph's strokes, where its quad places it.
    let quad = glyph_to_world::wire_quads(&text).next().expect("a glyph");
    let glyph = glyphs
        .glyph(glyph_to_world::quad_uv_key(quad))
        .expect("the glyph of the quad");
    assert!(glyph.fill_tris.is_empty(), "a glyph of pen strokes");
    let basis = QuadBasis::of(quad, glyph).expect("a quad with a size");
    let expected: Vec<[[f64; 2]; 2]> = glyph
        .strokes
        .iter()
        .flat_map(|stroke| stroke.windows(2))
        .map(|piece| [basis.world(&piece[0]), basis.world(&piece[1])])
        .collect();
    assert!(expected.len() >= 3, "{expected:?}");
    let pen_mm = f64::from(text_px) * PX_TO_MM;

    let sheet = read_with(&page(wires(vec![text]), 297.0, 210.0), &glyphs);

    assert!(sheet.texts.is_empty(), "{:?}", sheet.texts);
    let drawn = strokes(&sheet);
    assert_eq!(drawn.len(), expected.len(), "{drawn:?}");
    for (got, want) in drawn.iter().zip(&expected) {
        assert!(
            near(got[0], want[0], UNIT_MM) && near(got[1], want[1], UNIT_MM),
            "{got:?} for {want:?}"
        );
    }
    for path in &sheet.paths {
        let (color, width) = path.stroke.expect("a stroke");
        assert_eq!(color, [0, 0, 255]);
        assert!(
            (width - pen_mm).abs() <= UNIT_MM,
            "{width} for a pen of {pen_mm}"
        );
        assert!(path.fill.is_none());
    }
}

#[test]
fn text_whose_glyphs_the_atlas_does_not_know_stays_text() {
    let (mut text, glyphs) = pen_text("A");
    for vertex in &mut text.text_verts {
        vertex.uv = [-1.0, -1.0];
    }

    let sheet = read_with(&page(wires(vec![text]), 297.0, 210.0), &glyphs);

    let texts: Vec<&str> = sheet.texts.iter().map(|text| text.text.as_str()).collect();
    assert_eq!(texts, vec!["A"]);
    assert!(sheet.paths.is_empty(), "{:?}", sheet.paths);
}

#[test]
fn a_filled_glyph_stays_text_until_outlines_are_asked_for() {
    let (text, mut glyphs) = pen_text("A");
    glyphs.table.values_mut().for_each(fill_half);
    let half_quad = quad_area(&text.text_verts[..4]) / 2.0;
    let mut written = page(wires(vec![text]), 297.0, 210.0);

    let as_text = read_with(&written, &glyphs);
    written.options.text_as_outlines = true;
    let as_outlines = read_with(&written, &glyphs);

    let texts: Vec<&str> = as_text
        .texts
        .iter()
        .map(|text| text.text.as_str())
        .collect();
    assert_eq!(texts, vec!["A"]);
    assert!(as_text.paths.is_empty(), "{:?}", as_text.paths);

    assert!(as_outlines.texts.is_empty(), "{:?}", as_outlines.texts);
    assert!(
        strokes(&as_outlines).is_empty(),
        "a filled glyph has no pen"
    );
    let area = filled_area(&as_outlines);
    assert!(
        (area - half_quad).abs() < half_quad * 0.01,
        "{area} of {half_quad}"
    );
    assert!(as_outlines
        .paths
        .iter()
        .all(|path| path.fill == Some([0, 0, 255])));
}

#[test]
fn a_wire_of_pen_and_filled_glyphs_goes_out_drawn() {
    let (text, mut glyphs) = pen_text("AB");
    glyphs
        .table
        .values_mut()
        .filter(|glyph| glyph.ch == 'B')
        .for_each(fill_half);
    let half_quad = quad_area(&text.text_verts[4..8]) / 2.0;

    let sheet = read_with(&page(wires(vec![text]), 297.0, 210.0), &glyphs);

    assert!(sheet.texts.is_empty(), "{:?}", sheet.texts);
    assert!(!strokes(&sheet).is_empty(), "the strokes of the A");
    let area = filled_area(&sheet);
    assert!(
        (area - half_quad).abs() < half_quad * 0.01,
        "{area} of {half_quad}"
    );
}

#[test]
fn an_underline_goes_out_as_a_filled_bar() {
    use crate::scene::text::glyph_to_world;

    // Under text that is drawn, and under text that stays text.
    for filled in [false, true] {
        let (text, mut glyphs) = pen_text(r"\LG\l");
        if filled {
            glyphs.table.values_mut().for_each(fill_half);
        }
        let bar = glyph_to_world::wire_quads(&text)
            .find(|quad| glyph_to_world::quad_uv_key(quad) == glyphs.solid_key)
            .expect("the bar of the underline");
        let bar_area = quad_area(bar);
        let [low, _, high, _] = quad_corners(bar);
        // Each edge may move half a graphics unit.
        let slack = ((high[0] - low[0]) + (high[1] - low[1])) * UNIT_MM;

        let sheet = read_with(&page(wires(vec![text]), 297.0, 210.0), &glyphs);

        assert_eq!(sheet.texts.len(), usize::from(filled));
        let area = filled_area(&sheet);
        assert!(
            (area - bar_area).abs() <= slack,
            "{area} of {bar_area}, filled glyphs: {filled}"
        );
        let bar_path = sheet
            .paths
            .iter()
            .find(|path| path.fill.is_some())
            .expect("a filled path");
        for segment in &bar_path.subpaths[0].segments {
            let (Segment::Line(a, _) | Segment::Cubic(a, _, _, _)) = segment;
            assert!(
                a[0] >= low[0] - UNIT_MM
                    && a[0] <= high[0] + UNIT_MM
                    && a[1] >= low[1] - UNIT_MM
                    && a[1] <= high[1] + UNIT_MM,
                "{a:?} outside the bar {low:?} {high:?}"
            );
        }
    }
}

#[test]
fn a_pen_font_text_turns_with_the_page_and_keeps_its_pen() {
    use crate::scene::text::glyph_to_world::{self, QuadBasis};

    let (mut text, glyphs) = pen_text("A");
    text.line_weight_px = 2.0;
    let text_px = text.line_weight_px;
    let quad = glyph_to_world::wire_quads(&text).next().expect("a glyph");
    let glyph = glyphs
        .glyph(glyph_to_world::quad_uv_key(quad))
        .expect("the glyph of the quad");
    let basis = QuadBasis::of(quad, glyph).expect("a quad with a size");
    let first = basis.world(&glyph.strokes[0][0]);
    let pen_mm = f64::from(text_px) * PX_TO_MM;
    let mut written = page(wires(vec![text]), 297.0, 210.0);
    written.scale = 0.5;
    written.rotation_deg = 90;

    let sheet = read_with(&written, &glyphs);

    // The sheet reads back in drawing units: a quarter turn about the
    // origin, then the paper's width (594 at this scale) to the right.
    let turned = [594.0 - first[1], first[0]];
    let drawn = strokes(&sheet);
    assert!(
        near(drawn[0][0], turned, 2.0 * UNIT_MM),
        "{:?} for {turned:?}",
        drawn[0][0]
    );
    // The pen is the text's own on paper: at half the scale it is twice as
    // wide in the drawing units the sheet reads back in.
    let width = 0.5 * sheet.paths[0].stroke.expect("a stroke").1;
    assert!(
        (width - pen_mm).abs() <= 2.0 * UNIT_MM,
        "{width} for a pen of {pen_mm}"
    );
}

#[test]
fn a_filled_glyph_stays_text_when_its_run_turns_with_it() {
    let (text, mut glyphs) = laid_out("A", 0.5, 1.0, 0.0);
    glyphs.table.values_mut().for_each(fill_half);

    let sheet = read_with(&page(wires(vec![text]), 297.0, 210.0), &glyphs);

    assert_eq!(sheet.texts.len(), 1, "{:?}", sheet.texts);
    assert!(
        (sheet.texts[0].rotation - 0.5).abs() < 1e-3,
        "{}",
        sheet.texts[0].rotation
    );
    assert!(sheet.paths.is_empty(), "{:?}", sheet.paths);
}

#[test]
fn a_filled_glyph_a_run_cannot_place_goes_out_as_outlines() {
    // A run carries a font, a height and a rotation. It does not carry a
    // width factor or an oblique angle, a glyph seen from the side, a
    // mirrored one, or a baseline other than its own.
    let narrow = laid_out("A", 0.0, 0.5, 0.0);
    let slanted = laid_out("A", 0.0, 1.0, 0.35);
    let mut tilted = laid_out("A", 0.0, 1.0, 0.0);
    for vertex in &mut tilted.0.text_verts {
        let (dx, dy) = (vertex.pos[0] - 20.0, vertex.pos[1] - 20.0);
        vertex.pos[0] = 20.0 + dx + 0.5 * dy;
        vertex.pos[1] = 20.0 + 0.5 * dy;
    }
    let mut mirrored = laid_out("A", 0.0, 1.0, 0.0);
    for vertex in &mut mirrored.0.text_verts {
        vertex.pos[0] = 40.0 - vertex.pos[0];
    }
    let mut astray = laid_out("A", 0.0, 1.0, 0.0);
    astray.0.searchable_text[0].rotation = 0.5;

    for (case, (text, mut glyphs)) in [
        ("a width factor", narrow),
        ("an oblique angle", slanted),
        ("seen from the side", tilted),
        ("mirrored", mirrored),
        ("off its run's baseline", astray),
    ] {
        glyphs.table.values_mut().for_each(fill_half);

        let sheet = read_with(&page(wires(vec![text]), 297.0, 210.0), &glyphs);

        assert!(sheet.texts.is_empty(), "{case}: {:?}", sheet.texts);
        assert!(filled_area(&sheet) > 1.0, "{case}: nothing is drawn");
    }
}

/// A text a face hides in part comes with the letters that show and an outline of
/// that part: its run would write the others too.
#[test]
fn a_text_cut_in_a_plot_goes_out_as_the_glyphs_it_has_left() {
    let around = [[0.0, 0.0], [200.0, 0.0], [200.0, 200.0], [0.0, 200.0]];
    for (written, texts) in [("A", 1), ("AB", 0)] {
        let (mut text, mut glyphs) = laid_out("A", 0.0, 1.0, 0.0);
        glyphs.table.values_mut().for_each(fill_half);
        text.searchable_text[0].text = written.into();
        text.plot_clip = Some(around.to_vec().into());

        let sheet = read_with(&page(wires(vec![text]), 297.0, 210.0), &glyphs);

        assert_eq!(sheet.texts.len(), texts, "{written}: {:?}", sheet.texts);
        assert_eq!(filled_area(&sheet) > 1.0, texts == 0, "{written}");
    }
    // However many points the outline has.
    let turn = |i: usize| (i as f64 * std::f64::consts::TAU / 30_000.0).sin_cos();
    let round: Vec<[f64; 2]> = (0..30_000).map(turn).map(|(y, x)| [x, y]).collect();
    assert!(shows_at(&round, [0.5, -0.5]) && !shows_at(&round, [0.8, -0.8]));
}

#[test]
fn filled_glyphs_without_a_run_are_drawn() {
    let (mut text, mut glyphs) = laid_out("A", 0.0, 1.0, 0.0);
    text.searchable_text.clear();
    glyphs.table.values_mut().for_each(fill_half);

    let sheet = read_with(&page(wires(vec![text]), 297.0, 210.0), &glyphs);

    assert!(sheet.texts.is_empty(), "{:?}", sheet.texts);
    assert!(filled_area(&sheet) > 1.0, "nothing is drawn");
}

#[test]
fn an_upright_image_goes_out_as_its_own_pixels_between_its_corners() {
    let content = pictures(vec![picture(&[RED, GREEN, BLUE, WHITE], 2, QUAD)]);

    let images = stream_images(&page(content, 297.0, 210.0));

    assert_eq!(images.len(), 1);
    let image = &images[0];
    assert_eq!((image.cols, image.rows), (2, 2));
    assert!(
        near(image.low, [20.0, 30.0], UNIT_MM) && near(image.high, [60.0, 50.0], UNIT_MM),
        "{:?} {:?}",
        image.low,
        image.high
    );
    assert_eq!(image.pixels, [RED, GREEN, BLUE, WHITE].map(bgra).concat());
}

#[test]
fn a_turned_image_keeps_each_pixel_where_its_quad_puts_it() {
    // Turned a quarter: the picture's left side lies along the bottom,
    // its top along the left.
    let turned = [[60.0, 30.0], [60.0, 70.0], [20.0, 70.0], [20.0, 30.0]];
    let content = pictures(vec![picture(&[RED, GREEN, BLUE, WHITE], 2, turned)]);

    let images = stream_images(&page(content, 297.0, 210.0));

    assert_eq!(images.len(), 1);
    let image = &images[0];
    assert!(
        near(image.low, [20.0, 30.0], 0.2) && near(image.high, [60.0, 70.0], 0.2),
        "{:?} {:?}",
        image.low,
        image.high
    );
    assert_eq!(image.at([30.0, 40.0]), bgra(RED));
    assert_eq!(image.at([30.0, 60.0]), bgra(GREEN));
    assert_eq!(image.at([50.0, 40.0]), bgra(BLUE));
    assert_eq!(image.at([50.0, 60.0]), bgra(WHITE));
}

#[test]
fn an_image_on_its_corner_is_clear_around_its_quad() {
    // A square of 40 across its diagonals, about (100, 100).
    let diamond = [[100.0, 80.0], [120.0, 100.0], [100.0, 120.0], [80.0, 100.0]];
    let content = pictures(vec![picture(&[RED; 4], 2, diamond)]);

    let images = stream_images(&page(content, 297.0, 210.0));

    assert_eq!(images.len(), 1);
    let image = &images[0];
    assert!(
        near(image.low, [80.0, 80.0], 0.2) && near(image.high, [120.0, 120.0], 0.2),
        "{:?} {:?}",
        image.low,
        image.high
    );
    assert_eq!(image.at([100.0, 100.0]), bgra(RED));
    assert_eq!(image.at([100.0, 84.0]), bgra(RED));
    for outside in [[82.0, 82.0], [118.0, 82.0], [82.0, 118.0], [118.0, 118.0]] {
        assert_eq!(image.at(outside)[3], 0, "{outside:?}");
    }
}

#[test]
fn an_image_is_cut_to_the_sheet() {
    let over_the_corner = [[-20.0, -10.0], [40.0, -10.0], [40.0, 30.0], [-20.0, 30.0]];
    let off_the_sheet = [[400.0, 10.0], [420.0, 10.0], [420.0, 30.0], [400.0, 30.0]];
    let content = pictures(vec![
        picture(&[RED; 4], 2, over_the_corner),
        picture(&[GREEN; 4], 2, off_the_sheet),
    ]);

    let images = stream_images(&page(content, 297.0, 210.0));

    assert_eq!(images.len(), 1, "what is off the sheet is not written");
    let image = &images[0];
    assert!(
        image.low[0] > -UNIT_MM && image.low[1] > -UNIT_MM,
        "{:?}",
        image.low
    );
    assert!(
        near(image.low, [0.0, 0.0], 0.2) && near(image.high, [40.0, 30.0], 0.2),
        "{:?} {:?}",
        image.low,
        image.high
    );
    assert_eq!(image.at([10.0, 10.0]), bgra(RED));
}

#[test]
fn a_clipped_image_shows_only_inside_its_clips() {
    // The first shows its lower right half; the second lies under a clip
    // over its left half.
    let mut halved = picture(&[RED; 4], 2, QUAD);
    halved.image.verts.truncate(3);
    let mut ringed = picture(&[GREEN; 4], 2, QUAD.map(|[x, y]| [x + 100.0, y]));
    ringed.clips = vec![vec![
        [120.0, 30.0],
        [140.0, 30.0],
        [140.0, 50.0],
        [120.0, 50.0],
    ]];
    let content = pictures(vec![halved, ringed]);

    let images = stream_images(&page(content, 297.0, 210.0));

    assert_eq!(images.len(), 2);
    assert_eq!(images[0].at([55.0, 33.0]), bgra(RED));
    assert_eq!(images[0].at([25.0, 47.0])[3], 0);
    assert_eq!(images[1].at([125.0, 40.0]), bgra(GREEN));
    assert_eq!(images[1].at([155.0, 40.0])[3], 0);
}

#[test]
fn an_image_carries_its_opacity_and_its_own_alpha() {
    let mut faded = picture(&[RED; 4], 2, QUAD);
    faded.image.opacity = 0.5;
    let glass = picture(&[[0, 0, 255, 0]; 4], 2, QUAD);
    let mut solid = glass.clone();
    solid.image.use_alpha = false;

    let mut see_through = page(pictures(vec![faded.clone()]), 297.0, 210.0);
    see_through.options.transparency = true;
    let alpha = stream_images(&see_through)[0].pixels[3];
    assert!((127..=128).contains(&alpha), "{alpha}");
    // Without plotted transparency the image is as solid as its pixels.
    let opaque = stream_images(&page(pictures(vec![faded]), 297.0, 210.0));
    assert_eq!(opaque[0].pixels[3], 255);
    // Its fade shows either way.
    let mut faded = picture(&[RED; 4], 2, QUAD);
    faded.raster_fade = 50;
    let pale = stream_images(&page(pictures(vec![faded]), 297.0, 210.0));
    assert!((127..=128).contains(&pale[0].pixels[3]), "{}", pale[0].pixels[3]);

    // Pixels that are all clear draw nothing; with the image's alpha
    // off they are as solid as their colour.
    assert!(stream_images(&page(pictures(vec![glass]), 297.0, 210.0)).is_empty());
    let solid = stream_images(&page(pictures(vec![solid]), 297.0, 210.0));
    assert_eq!(solid[0].at([40.0, 40.0]), bgra(BLUE));
}

#[test]
fn a_fine_image_is_written_as_fine_as_the_plot_quality_allows() {
    // 400 pixels across 10 mm: over a thousand to the inch.
    let fine = picture(
        &vec![RED; 400 * 400],
        400,
        [[20.0, 20.0], [30.0, 20.0], [30.0, 30.0], [20.0, 30.0]],
    );
    let mut written = page(pictures(vec![fine]), 297.0, 210.0);
    // 150, 300 and 600 pixels to the inch over 10 mm.
    for (quality, columns) in [
        (PlotQuality::Low, 57..=61),
        (PlotQuality::Normal, 115..=121),
        (PlotQuality::High, 233..=239),
    ] {
        written.options.quality = quality;

        let images = stream_images(&written);

        assert!(
            columns.contains(&images[0].cols) && images[0].rows == images[0].cols,
            "{quality:?}: {} by {}",
            images[0].cols,
            images[0].rows
        );
        assert_eq!(images[0].at([25.0, 25.0]), bgra(RED));
    }
}

#[test]
fn an_image_whose_pixels_do_not_fill_its_size_fails_the_export() {
    let mut broken = picture(&[RED; 4], 2, QUAD);
    broken.image.width = 3;
    let written = page(pictures(vec![broken]), 297.0, 210.0);

    let result = build_dwf(
        &[DwfSheet {
            name: "Model",
            page: &written,
        }],
        None,
    );

    assert!(
        result.as_ref().is_err_and(|error| error.contains("bitmap")),
        "{:?}",
        result.map(|bytes| bytes.len())
    );
}

#[test]
fn what_follows_an_image_reads_back_where_it_was_drawn() {
    // A reader that skips the image has not followed the current point
    // through its corners: the stream gives the point again after it.
    let mut content = pictures(vec![picture(&[RED; 4], 2, QUAD)]);
    content.wires = std::sync::Arc::new(vec![PlotWire {
        wire: wire(
            vec![[100.0, 100.0, 0.0], [150.0, 120.0, 0.0]],
            [0.0, 0.0, 0.0, 1.0],
        ),
        draw_depth: 0.5,
    }]);

    let sheet = read(&page(content, 297.0, 210.0));

    let lines = strokes(&sheet);
    assert!(
        near(lines[0][0], [100.0, 100.0], UNIT_MM)
            && near(lines[0][1], [150.0, 120.0], UNIT_MM),
        "{lines:?}"
    );
}

#[test]
fn the_plot_stamp_is_written_on_a_page_that_asks_for_it() {
    let mut stamped = page(PlotContent::default(), 297.0, 210.0);
    stamped.options.stamp = true;

    let sheet = read(&stamped);

    assert_eq!(sheet.texts.len(), 1, "{:?}", sheet.texts);
    let stamp = &sheet.texts[0];
    assert!(
        stamp.text.starts_with("Open CAD Studio | "),
        "{}",
        stamp.text
    );
    // 4 mm in and 3 mm up, six points to the em, a dark grey.
    assert!(
        near(stamp.origin, [4.0, 3.0], UNIT_MM),
        "{:?}",
        stamp.origin
    );
    let em = 6.0 * 25.4 / 72.0;
    assert!(
        (stamp.height - em * CAP_PER_EM).abs() < 0.02,
        "{}",
        stamp.height
    );
    assert_eq!(stamp.color, [64, 64, 64]);
    // And none on a page that does not ask.
    let plain = read(&page(PlotContent::default(), 297.0, 210.0));
    assert!(plain.texts.is_empty(), "{:?}", plain.texts);
}

#[test]
fn the_stamp_stays_on_the_paper_whatever_the_plot_scale_turn_and_window() {
    let mut stamped = page(PlotContent::default(), 297.0, 210.0);
    stamped.options.stamp = true;
    stamped.scale = 0.5;
    stamped.rotation_deg = 90;
    // A plot window far from the stamp's corner.
    stamped.clip = Some((200.0, 200.0, 100.0, 100.0));

    let sheet = read(&stamped);

    // The sheet reads back in drawing units, two to the millimetre.
    assert_eq!(sheet.texts.len(), 1, "{:?}", sheet.texts);
    let stamp = &sheet.texts[0];
    assert!(
        near(stamp.origin, [8.0, 6.0], 2.0 * UNIT_MM),
        "{:?}",
        stamp.origin
    );
    assert!(stamp.rotation.abs() < 1e-6, "{}", stamp.rotation);
    let em = 6.0 * 25.4 / 72.0 * 2.0;
    assert!(
        (stamp.height - em * CAP_PER_EM).abs() < 0.04,
        "{}",
        stamp.height
    );
}

#[test]
fn with_outlines_the_stamp_is_drawn_and_not_written() {
    let mut stamped = page(PlotContent::default(), 297.0, 210.0);
    stamped.options.stamp = true;
    stamped.options.text_as_outlines = true;

    let sheet = read(&stamped);

    assert!(sheet.texts.is_empty(), "{:?}", sheet.texts);
    assert!(!sheet.paths.is_empty(), "the stamp's glyphs");
    // Along the bottom of the paper from 4 mm in, no taller than its line.
    let points: Vec<[f64; 2]> = sheet
        .paths
        .iter()
        .flat_map(|path| &path.subpaths)
        .flat_map(|subpath| &subpath.segments)
        .map(|segment| match segment {
            Segment::Line(a, _) | Segment::Cubic(a, _, _, _) => *a,
        })
        .collect();
    for [x, y] in points {
        assert!(
            (3.5..120.0).contains(&x) && (2.0..6.5).contains(&y),
            "({x}, {y}) is off the stamp's line"
        );
    }
}

#[test]
fn several_sheets_keep_their_names_and_order() {
    let first = page(
        wires(vec![wire(
            vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
            [0.0, 0.0, 0.0, 1.0],
        )]),
        297.0,
        210.0,
    );
    let second = page(
        wires(vec![wire(
            vec![[0.0, 0.0, 0.0], [0.0, 30.0, 0.0]],
            [0.0, 0.0, 0.0, 1.0],
        )]),
        420.0,
        297.0,
    );

    let bytes = build_dwf(
        &[
            DwfSheet {
                name: "Plan",
                page: &first,
            },
            DwfSheet {
                name: "Details",
                page: &second,
            },
        ],
        None,
    )
    .expect("builds");

    assert_eq!(
        reader::sheet_names(&bytes),
        Some(vec!["Plan".to_string(), "Details".to_string()])
    );
    let details = reader::sheet(&bytes, "Details").expect("the second sheet");
    assert!(near(strokes(&details)[0][1], [0.0, 30.0], UNIT_MM));
    assert!(near(
        [details.rect[2], details.rect[3]],
        [420.0, 297.0],
        UNIT_MM
    ));
}

#[test]
fn a_long_wire_keeps_every_point() {
    // More points than one polyline of the stream can count.
    let points: Vec<[f32; 3]> = (0..70_000)
        .map(|index| [(index % 200) as f32, (index / 200) as f32 * 0.5, 0.0])
        .collect();
    let count = points.len();

    let sheet = read(&page(
        wires(vec![wire(points, [0.0, 0.0, 0.0, 1.0])]),
        297.0,
        210.0,
    ));

    let lines = strokes(&sheet);
    assert_eq!(lines.len(), count - 1);
    assert!(near(lines[count - 2][1], [199.0, 174.5], UNIT_MM));
}

#[test]
fn a_large_sheet_keeps_its_far_points() {
    // Across an A0 sheet: further than a 16-bit step reaches.
    let content = wires(vec![wire(
        vec![[5.0, 5.0, 0.0], [1180.0, 835.0, 0.0], [5.0, 835.0, 0.0]],
        [0.0, 0.0, 0.0, 1.0],
    )]);

    let sheet = read(&page(content, 1189.0, 841.0));

    let lines = strokes(&sheet);
    assert!(near(lines[0][1], [1180.0, 835.0], UNIT_MM), "{lines:?}");
    assert!(near(lines[1][1], [5.0, 835.0], UNIT_MM), "{lines:?}");
}

#[test]
fn a_dashed_wire_is_cut_into_its_dashes() {
    let mut dashed = wire(
        vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]],
        [0.0, 0.0, 0.0, 1.0],
    );
    dashed.set_dash_pattern(10.0, [6.0, -4.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);

    let sheet = read(&page(wires(vec![dashed]), 297.0, 210.0));

    let lines = strokes(&sheet);
    assert!(lines.len() >= 9, "several dashes: {lines:?}");
    let lit: f64 = lines.iter().map(|[a, b]| (b[0] - a[0]).abs()).sum();
    assert!(lit > 50.0 && lit < 75.0, "about six tenths lit: {lit}");
}

#[test]
fn a_page_turned_a_quarter_reads_back_turned() {
    // The page turns the content a quarter: +x of the content runs up
    // the sheet, +y towards its left edge.
    let content = wires(vec![wire(
        vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]],
        [0.0, 0.0, 0.0, 1.0],
    )]);
    let mut turned = page(content, 210.0, 297.0);
    turned.rotation_deg = 90;

    let sheet = read(&turned);

    let lines = strokes(&sheet);
    assert!(near(lines[0][0], [210.0, 0.0], UNIT_MM), "{lines:?}");
    assert!(near(lines[0][1], [210.0, 100.0], UNIT_MM), "{lines:?}");
}
