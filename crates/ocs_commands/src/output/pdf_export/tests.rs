/// A Flate RGB image stream of `rgb`, `width` × `height`.
fn rgb_image_stream(rgb: Vec<u8>, width: i64, height: i64) -> lopdf::Stream {
    let mut dict = lopdf::Dictionary::new();
    dict.set("Type", lopdf::Object::Name(b"XObject".to_vec()));
    dict.set("Subtype", lopdf::Object::Name(b"Image".to_vec()));
    dict.set("Width", lopdf::Object::Integer(width));
    dict.set("Height", lopdf::Object::Integer(height));
    dict.set("ColorSpace", lopdf::Object::Name(b"DeviceRGB".to_vec()));
    dict.set("BitsPerComponent", lopdf::Object::Integer(8));
    let mut stream = lopdf::Stream::new(dict, rgb);
    stream.compress().unwrap();
    stream
}

/// A photograph becomes JPEG with its size kept; line art and a small
/// image stay Flate.
#[test]
fn photographs_become_jpeg_and_line_art_stays_lossless() {
    let (w, h) = (256_usize, 256_usize);
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let photo: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            // A smooth gradient with noise, like an aerial photograph.
            let (x, y) = ((i % w) as u32, (i / w) as u32);
            let n = (seed % 24) as u32;
            [
                (x / 2 + n) as u8,
                (y / 2 + n) as u8,
                ((x + y) / 4 + n) as u8,
            ]
        })
        .collect();
    let line_art: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            if i % 97 == 0 {
                [0, 0, 0]
            } else {
                [255, 255, 255]
            }
        })
        .collect();
    let small: Vec<u8> = photo[..64 * 64 * 3].to_vec();

    let mut doc = lopdf::Document::with_version("1.7");
    let photo_id = doc.add_object(rgb_image_stream(photo, w as i64, h as i64));
    let art_id = doc.add_object(rgb_image_stream(line_art, w as i64, h as i64));
    let small_id = doc.add_object(rgb_image_stream(small, 64, 64));
    super::photos_as_jpeg(&mut doc, 85);

    let filter = |id| {
        let stream = doc.get_object(id).unwrap().as_stream().unwrap();
        stream
            .dict
            .get(b"Filter")
            .unwrap()
            .as_name()
            .unwrap()
            .to_vec()
    };
    assert_eq!(filter(photo_id), b"DCTDecode");
    assert_eq!(filter(art_id), b"FlateDecode");
    assert_eq!(filter(small_id), b"FlateDecode");
    let jpeg = &doc
        .get_object(photo_id)
        .unwrap()
        .as_stream()
        .unwrap()
        .content;
    let decoded = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (w as u32, h as u32));
}

#[test]
fn vector_step_is_one_dpi_step_on_paper_at_any_plot_scale() {
    let mut options = super::PdfPlotOptions::default();
    assert_eq!(super::vector_step(options, 1.0), None);
    options.vector_dpi = Some(600);
    for scale in [0.01_f32, 1.0, 10.0, 1000.0] {
        let step = super::vector_step(options, scale).unwrap();
        // Under the CTM the step grows by `scale`: it must stay 1/600 in.
        assert!((step * scale - 72.0 / 600.0).abs() < 1e-5, "scale {scale}");
    }
}

fn path(points: &[(f32, f32, bool)]) -> Vec<LinePoint> {
    points
        .iter()
        .map(|&(x, y, bezier)| LinePoint { p: Point { x: Pt(x), y: Pt(y) }, bezier })
        .collect()
}

fn off_line(p: (f32, f32), line: &[LinePoint]) -> f32 {
    let p = glam::Vec2::new(p.0, p.1);
    line.windows(2)
        .map(|pair| {
            let a = glam::Vec2::new(pair[0].p.x.0, pair[0].p.y.0);
            let d = glam::Vec2::new(pair[1].p.x.0, pair[1].p.y.0) - a;
            let t = ((p - a).dot(d) / d.length_squared().max(1e-20)).clamp(0.0, 1.0);
            (p - a - d * t).length()
        })
        .fold(f32::INFINITY, f32::min)
}

/// Steps finer than the written digits go, and the line stays in place.
#[test]
fn a_line_in_tiny_steps_is_written_with_the_points_it_needs() {
    let wave: Vec<(f32, f32, bool)> = (0..5000)
        .map(|i| i as f32 * 0.004)
        .map(|x| (x, x.sin(), false))
        .collect();
    let thin = super::thinned(&path(&wave), 0.005).into_owned();
    assert!(thin.len() < 300, "{} points", thin.len());
    for &(x, y, _) in &wave {
        assert!(off_line((x, y), &thin) <= 0.0051, "{x}, {y}");
    }
    // Corners stay, and so does a line drawn there and back.
    for corners in [
        &[(0.0, 0.0, false), (10.0, 0.0, false), (10.0, 5.0, false)][..],
        &[(0.0, 0.0, false), (10.0, 0.0, false), (4.0, 0.0, false)][..],
    ] {
        assert_eq!(super::thinned(&path(corners), 0.005).len(), 3);
    }
}

/// A curve is written whole or left out; a tiny closed one stays a mark.
#[test]
fn curves_too_small_to_write_are_left_out() {
    let mut curves = vec![(0.0, 0.0, false)];
    for i in 0..100 {
        let x = i as f32 * 0.0001;
        curves.extend([(x, 0.0, true), (x, 0.0, true), (x, 0.0, false)]);
    }
    curves.extend([(1.0, 1.0, true), (2.0, 1.0, true), (3.0, 0.0, false)]);
    let thin = super::thinned(&path(&curves), 0.005).into_owned();
    let kinds: Vec<bool> = thin.iter().map(|point| point.bezier).collect();
    assert!(thin.len() <= 7, "{} points", thin.len());
    assert_eq!(kinds[kinds.len() - 4..], [false, true, true, false]);

    let speck = [
        (5.0, 5.0, false),
        (5.001, 5.0, false),
        (5.003, 5.0, false),
        (5.001, 5.001, false),
        (5.0, 5.0, false),
    ];
    let thin = super::thinned(&path(&speck), 0.005).into_owned();
    assert_eq!(thin.len(), 3);
    assert_eq!(thin[1].p.x.0, 5.003);
}

#[test]
fn dash_ranges_align_a_run_on_its_end_dashes() {
    let mut pattern = [0.0; 8];
    pattern[0] = 20.0;
    pattern[1] = -20.0;
    // L = 110, k = 2, D = 25: 0-25, 45-65, 85-110.
    let ranges = super::dash_ranges(0.0, 110.0, 110.0, 40.0, &pattern, 0.0);
    let expected = [[0.0, 25.0], [45.0, 65.0], [85.0, 110.0]];
    assert_eq!(ranges.len(), expected.len(), "{ranges:?}");
    for (range, want) in ranges.iter().zip(expected) {
        assert!((range[0] * 110.0 - want[0]).abs() < 1e-2, "{ranges:?}");
        assert!((range[1] * 110.0 - want[1]).abs() < 1e-2, "{ranges:?}");
    }
    // The same run in two segments, split inside its middle dash.
    let first = super::dash_ranges(0.0, 55.0, 110.0, 40.0, &pattern, 0.0);
    assert_eq!(first.len(), 2);
    assert!((first[1][1] - 1.0).abs() < 1e-4, "{first:?}");
    let second = super::dash_ranges(55.0, 110.0, 110.0, 40.0, &pattern, 0.0);
    assert!(second[0][0].abs() < 1e-4, "{second:?}");
    // A run no longer than a period is one dash.
    assert_eq!(
        super::dash_ranges(0.0, 30.0, 30.0, 40.0, &pattern, 0.0),
        vec![[0.0, 1.0]]
    );
}

#[test]
fn a_dot_sits_on_its_station_and_moves_no_dash() {
    let near = |ranges: &[[f32; 2]], length: f32, want: &[[f32; 2]]| {
        assert_eq!(ranges.len(), want.len(), "{ranges:?}");
        for (range, want) in ranges.iter().zip(want) {
            assert!((range[0] * length - want[0]).abs() < 1e-3, "{ranges:?}");
            assert!((range[1] * length - want[1]).abs() < 1e-3, "{ranges:?}");
        }
    };
    let dash_dot = [10.0, -5.0, 0.0, -5.0, 0.0, 0.0, 0.0, 0.0];
    let want = [[0.0, 10.0], [14.5, 15.5], [20.0, 30.0]];
    near(&super::dash_ranges(0.0, 30.0, 0.0, 20.0, &dash_dot, 1.0), 30.0, &want);
    // The same stretch from its other end.
    let want = [[0.0, 10.0], [14.5, 15.5], [20.0, 30.0]];
    near(&super::dash_ranges(30.0, 0.0, 0.0, 20.0, &dash_dot, 1.0), 30.0, &want);
    // Dots alone, and a stretch that begins in the middle of one.
    let dots = [0.0, -5.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    let want = [[0.0, 0.5], [4.5, 5.5], [9.5, 10.5]];
    near(&super::dash_ranges(0.0, 12.0, 0.0, 5.0, &dots, 1.0), 12.0, &want);
    assert!(super::dash_ranges(1.0, 4.0, 0.0, 5.0, &dots, 1.0).is_empty());
    // Only a pen with a butt end needs a length to show one.
    assert_eq!(super::linetype_dot_mm(true, 0.5), 0.5);
    assert!(super::linetype_dot_mm(false, 0.5) < 0.1);
}

/// The dots in the linetype of an arrow are as long as its pen is wide, whatever the
/// scale of the plot. In one of 1:100 each was as long as a hundred, and closed the gaps.
#[test]
fn the_dots_of_a_tapered_line_are_points_on_the_paper() {
    let points = vec![[1000.0, 1000.0, 0.0], [9000.0, 1000.0, 0.0]];
    let mut wire = WireModel::solid("synthetic".into(), points, WireModel::WHITE, false);
    wire.world_width = 1.0;
    wire.taper_widths = vec![0.0; 2];
    wire.set_dash_pattern(1000.0, [500.0, -250.0, 0.0, -250.0, 0.0, 0.0, 0.0, 0.0]);
    let mut page = test_page(vec![PlotWire { wire, draw_depth: 0.0 }]);
    page.scale = 0.01;
    let text = pdf_stream_text(&render_pdf_bytes(&[page], None).unwrap());
    let across = |line: &str| line.split(' ').next().unwrap().parse::<f32>().unwrap();
    let (mut from, mut lengths) = (0.0, Vec::new());
    for line in text.lines() {
        if line.ends_with(" m") {
            from = across(line);
        } else if line.ends_with(" l") {
            lengths.push(across(line) - from);
        }
    }
    // The page is drawn in hundredths of a point, and a dash is 5 mm long.
    let mm = 100.0 * MM_TO_PT;
    let dashes = lengths.iter().filter(|length| (**length - 5.0 * mm).abs() < 2.0).count();
    let dots = lengths.iter().filter(|length| **length < mm).count();
    assert!(dashes >= 6 && dots >= 6, "{lengths:?}");
}

/// Two dashed segments that meet, the sheet showing only the corner. The
/// dash across it stays one stroke, and the others stay where they were.
#[test]
fn a_dashed_corner_far_along_its_line_plots_like_a_near_one() {
    let ends = |reach: f32| {
        let mut wire = WireModel::solid(
            "synthetic".into(),
            vec![[100.0 - reach, 50.0, 0.0], [100.0, 50.0, 0.0], [100.0, 50.0 + reach, 0.0]],
            WireModel::WHITE,
            false,
        );
        wire.set_dash_pattern(20.0, [12.0, -8.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        // Tiled from the corner, whatever the length.
        wire.pattern_stations = vec![-reach, 0.0, reach, 0.0];
        let page = test_page(vec![PlotWire { wire, draw_depth: 0.0 }]);
        let text = pdf_stream_text(&render_pdf_bytes(&[page], None).unwrap());
        let on_sheet = text
            .lines()
            .filter(|line| line.ends_with(" l") || line.ends_with(" m"))
            .filter(|line| {
                let at = |i: usize| line.split(' ').nth(i).unwrap().parse::<f32>().unwrap();
                (0.0..500.0).contains(&at(0)) && (0.0..500.0).contains(&at(1))
            })
            .map(String::from)
            .collect::<Vec<_>>();
        (on_sheet, text.len())
    };
    let (near, near_bytes) = ends(2_000.0);
    let (far, far_bytes) = ends(200_000.0);
    assert!(near.len() > 10, "{near:?}");
    assert_eq!(near, far);
    assert!(far_bytes < 2 * near_bytes, "{near_bytes} and {far_bytes} bytes");
}

#[test]
fn dash_ranges_fit_a_closed_path() {
    let mut pattern = [0.0; 8];
    pattern[0] = 20.0;
    pattern[1] = -20.0;
    // L = 100 holds 2 periods of 50: 0-25, 50-75.
    let ranges = super::dash_ranges(0.0, 100.0, -100.0, 40.0, &pattern, 0.0);
    let expected = [[0.0, 25.0], [50.0, 75.0]];
    assert_eq!(ranges.len(), expected.len(), "{ranges:?}");
    for (range, want) in ranges.iter().zip(expected) {
        assert!((range[0] * 100.0 - want[0]).abs() < 1e-2, "{ranges:?}");
        assert!((range[1] * 100.0 - want[1]).abs() < 1e-2, "{ranges:?}");
    }
    // Before the start of the pattern, as on a polyline's first segment:
    // the gap that closes the last period, and the dash ahead of it.
    assert!(super::dash_ranges(-25.0, 0.0, -100.0, 40.0, &pattern, 0.0).is_empty());
    assert_eq!(
        super::dash_ranges(-50.0, -25.0, -100.0, 40.0, &pattern, 0.0),
        vec![[0.0, 1.0]]
    );
    // Shorter than a period: solid.
    assert_eq!(
        super::dash_ranges(0.0, 39.0, -39.0, 40.0, &pattern, 0.0),
        vec![[0.0, 1.0]]
    );
}

use super::*;
use crate::scene::model::hatch_model::GradientKind;

#[test]
fn only_colour_7_adapts_to_the_white_sheet() {
    assert_eq!(adapt_to_paper([1.0, 1.0, 1.0]), [0.0, 0.0, 0.0]);
    for rgb in [[1.0, 1.0, 0.0], [0.0, 1.0, 1.0], [1.0, 1.0, 0.5]] {
        assert_eq!(adapt_to_paper(rgb), rgb, "{rgb:?} must plot as drawn");
    }
}

#[test]
fn an_index_colour_plots_in_its_plot_shade() {
    use crate::display::screen_palette::screen_rgb;
    let steps = |rgb: [f32; 3]| rgb.map(|c| (c * 255.0).round() as u8);
    assert_eq!(steps(object_to_paper(12, screen_rgb(12))), [221, 0, 0]);
    // The lightest grey is not colour 7 and does not turn black.
    assert_eq!(steps(object_to_paper(254, screen_rgb(254))), [219; 3]);
    // One word in index 14 inside a text in colour 7, or in a true colour.
    assert_eq!(steps(object_to_paper(7, screen_rgb(14))), [184, 0, 0]);
    assert_eq!(steps(object_to_paper(0, screen_rgb(14))), [184, 0, 0]);
    assert_eq!(object_to_paper(7, [1.0; 3]), [0.0; 3]);
    // A true colour plots as chosen.
    let chosen = [0.9, 0.9, 0.9];
    assert_eq!(object_to_paper(0, chosen), chosen);
}

fn test_page(wires: Vec<PlotWire>) -> PdfPageInput {
    PdfPageInput {
        content: PlotContent {
            wires: std::sync::Arc::new(wires),
            ..Default::default()
        },
        paper_w: 210.0,
        paper_h: 297.0,
        offset_x: 0.0,
        offset_y: 0.0,
        rotation_deg: 0,
        content_rotation: 0.0,
        scale: 1.0,
        clip: None,
        options: PdfPlotOptions::default(),
        plot_style: None,
        geopdf: None,
        stamp: None,
    }
}

fn geopdf_test_page(rotation_deg: i32) -> PdfPageInput {
    let mut page = test_page(Vec::new());
    let origin = [-742_925.271_389_167_2, -1_043_020.310_123_933_5];
    page.paper_w = 200.0;
    page.paper_h = 100.0;
    page.offset_x = -origin[0];
    page.offset_y = -origin[1];
    page.scale = 2.0;
    page.rotation_deg = rotation_deg;
    let crs = crate::io::crs::CrsDefinition::from_epsg(5514).unwrap();
    page.geopdf = Some(
        crate::output::geopdf_export::GeoPdfFrame::for_window(
            &crs,
            Some(1000.0),
            (origin[0], origin[1], origin[0] + 20.0, origin[1] + 10.0),
        )
        .unwrap(),
    );
    page
}

#[test]
fn geopdf_plot_export_is_opt_in_precise_and_excluded_from_plain_rendering() {
    let page = geopdf_test_page(0);
    let plain = render_pdf_bytes(std::slice::from_ref(&page), None).unwrap();
    assert!(plain.starts_with(b"%PDF-1.7"));
    assert!(!plain.windows(b"/VP".len()).any(|window| window == b"/VP"));

    let bytes = render_plot_pdf_bytes(std::slice::from_ref(&page), None).unwrap();
    assert!(bytes.starts_with(b"%PDF-2.0"));
    assert!(bytes
        .windows(b"\nxref\n".len())
        .any(|window| window == b"\nxref\n"));
    let text = String::from_utf8_lossy(&bytes);
    for expected in ["/VP", "/GEOGCS", "/PROJCS", "4156", "5514"] {
        assert!(text.contains(expected), "missing {expected}");
    }
    let frame = page.geopdf.as_ref().unwrap();
    let precise = format!("{} {}", frame.gpts[0][0], frame.gpts[0][1]);
    assert!(text.contains(&precise), "GPTS lost f64 tokens: {precise}");

    let pdf = hayro::hayro_syntax::Pdf::new(std::sync::Arc::new(bytes)).unwrap();
    assert_eq!(pdf.pages().len(), 1);
    assert!(pdf.pages()[0].raw().contains_key(b"VP"));
    let crs = crate::io::crs::CrsDefinition::from_epsg(5514).unwrap();
    let placement = crate::io::geopdf::placement_for_pdf_page(&pdf, 0, &crs, 1000.0)
        .expect("exported page must round-trip through the underlay reader");
    let origin = [-742_925.271_389_167_2, -1_043_020.310_123_933_5];
    for (actual, expected) in placement.insertion.into_iter().zip(origin) {
        assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
    }
    assert!((placement.x_scale - 12.7).abs() < 1e-5);
    assert!((placement.y_scale - 12.7).abs() < 1e-5);
    assert!(placement.rotation.abs() < 1e-9);
}

#[test]
fn geopdf_opt_in_is_per_page_and_supports_upside_down_frames() {
    let geo = geopdf_test_page(180);
    let plain = test_page(Vec::new());
    let bytes = render_plot_pdf_bytes(&[geo, plain], None).unwrap();
    let pdf = hayro::hayro_syntax::Pdf::new(std::sync::Arc::new(bytes)).unwrap();
    assert_eq!(pdf.pages().len(), 2);
    assert!(pdf.pages()[0].raw().contains_key(b"VP"));
    assert!(!pdf.pages()[1].raw().contains_key(b"VP"));
    let crs = crate::io::crs::CrsDefinition::from_epsg(5514).unwrap();
    let placement = crate::io::geopdf::placement_for_pdf_page(&pdf, 0, &crs, 1000.0)
        .expect("180-degree GeoPDF frame");
    assert!((placement.rotation.abs() - std::f64::consts::PI).abs() < 1e-8);
    assert!((placement.x_scale - 12.7).abs() < 1e-5);
    assert!((placement.y_scale - 12.7).abs() < 1e-5);
}

// The precise GPTS/bounds rewrite lengthens objects after lopdf has
// written the file, so it rebuilds the classic xref table by hand. Readers
// such as hayro repair a broken table silently, so check the table itself:
// startxref finds it, every entry has the 20-byte form the PDF specification
// requires (`nnnnnnnnnn ggggg n \n`, as lopdf writes it), every in-use
// offset lands on its own `N G obj`, and the entry count matches the
// trailer's /Size.
#[test]
fn geopdf_precision_rewrite_keeps_a_valid_classic_xref_table() {
    fn number(bytes: &[u8]) -> usize {
        let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
        std::str::from_utf8(&bytes[..digits])
            .unwrap()
            .parse()
            .unwrap()
    }
    let bytes = render_plot_pdf_bytes(&[geopdf_test_page(0)], None).unwrap();
    assert!(
        bytes.ends_with(b"%%EOF\n"),
        "file ends with the EOF marker line"
    );

    let marker = bytes
        .windows(b"startxref\n".len())
        .rposition(|window| window == b"startxref\n")
        .expect("startxref");
    let xref = number(&bytes[marker + b"startxref\n".len()..]);
    assert!(
        bytes[xref..].starts_with(b"xref\n"),
        "startxref points at the table"
    );

    let trailer = xref
        + bytes[xref..]
            .windows(b"trailer".len())
            .position(|window| window == b"trailer")
            .expect("trailer");
    let table = std::str::from_utf8(&bytes[xref + b"xref\n".len()..trailer]).unwrap();
    let mut lines = table.split_terminator('\n');
    let mut entries = 0;
    let mut in_use = 0;
    while let Some(header) = lines.next() {
        let (start, count) = header.split_once(' ').expect("subsection header");
        let (start, count): (usize, usize) = (start.parse().unwrap(), count.parse().unwrap());
        for number_in_section in start..start + count {
            let entry = lines.next().expect("entry line");
            // 19 bytes plus the '\n' split off: the last field is followed by a space.
            assert!(entry.len() == 19 && entry.ends_with(' '), "entry {entry:?}");
            let fields: Vec<&str> = entry.trim_end().split(' ').collect();
            assert_eq!(fields.len(), 3, "entry {entry:?}");
            assert!(fields[0].len() == 10 && fields[0].bytes().all(|b| b.is_ascii_digit()));
            assert!(fields[1].len() == 5 && fields[1].bytes().all(|b| b.is_ascii_digit()));
            let generation: u16 = fields[1].parse().unwrap();
            match fields[2] {
                "n" => {
                    let offset: usize = fields[0].parse().unwrap();
                    let header = format!("{number_in_section} {generation} obj");
                    assert!(
                        bytes[offset..].starts_with(header.as_bytes()),
                        "xref entry for object {number_in_section} points at {:?}",
                        String::from_utf8_lossy(&bytes[offset..(offset + 20).min(bytes.len())])
                    );
                    in_use += 1;
                }
                "f" => assert!(number_in_section != 0 || generation == 65535),
                kind => panic!("entry kind {kind:?}"),
            }
            entries += 1;
        }
    }
    assert!(in_use > 1, "the table lists the document's objects");

    let size_at = trailer
        + bytes[trailer..]
            .windows(b"/Size ".len())
            .position(|window| window == b"/Size ")
            .expect("/Size in the trailer");
    assert_eq!(entries, number(&bytes[size_at + b"/Size ".len()..]));
}

#[test]
fn invalid_geopdf_page_transforms_are_export_errors() {
    for case in 0..3 {
        let mut page = geopdf_test_page(0);
        match case {
            0 => page.scale = 0.0,
            1 => page.paper_w = f64::NAN,
            _ => page.rotation_deg = 45,
        }
        assert!(render_plot_pdf_bytes(std::slice::from_ref(&page), None).is_err());
    }
}

/// Objects drawn through one viewport share one clip: the clip path is
/// written once for the run, not once per object, and a different clip
/// or no clip ends it.
#[test]
fn a_viewport_clip_is_written_once_for_its_objects() {
    let clip: std::sync::Arc<[[f64; 2]]> =
        std::sync::Arc::from(vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]]);
    let other: std::sync::Arc<[[f64; 2]]> =
        std::sync::Arc::from(vec![[0.0, 0.0], [50.0, 0.0], [50.0, 50.0]]);
    let wire = |y: f32, depth: f32, ring: Option<&std::sync::Arc<[[f64; 2]]>>| {
        let mut wire = WireModel::solid(
            "126".into(),
            vec![[10.0, y, 0.0], [30.0, y, 0.0]],
            WireModel::WHITE,
            false,
        );
        wire.plot_clip = ring.cloned();
        PlotWire {
            wire,
            draw_depth: depth,
        }
    };
    let page = test_page(vec![
        wire(10.0, 0.1, Some(&clip)),
        wire(20.0, 0.2, Some(&clip)),
        wire(30.0, 0.3, Some(&clip)),
        wire(40.0, 0.4, Some(&other)),
        wire(50.0, 0.5, None),
    ]);
    let text = pdf_stream_text(&render_pdf_bytes(&[page], None).unwrap());
    let clips = text.split_whitespace().filter(|op| *op == "W*").count();
    assert_eq!(clips, 2, "{text}");
    let saves = text.split_whitespace().filter(|op| *op == "q").count();
    let restores = text.split_whitespace().filter(|op| *op == "Q").count();
    assert_eq!(saves, restores, "{text}");
    let strokes = text.split_whitespace().filter(|op| *op == "S").count();
    assert_eq!(strokes, 5, "{text}");
}

#[test]
fn optional_content_uses_per_occurrence_layers_before_handle_fallback() {
    let wire = |layer: &str, depth| {
        let mut wire = WireModel::solid(
            "126".into(),
            vec![[10.0, 20.0, 0.0], [30.0, 40.0, 0.0]],
            WireModel::WHITE,
            false,
        );
        wire.set_effective_layer(Some(std::sync::Arc::from(layer)));
        PlotWire {
            wire,
            draw_depth: depth,
        }
    };
    let mut page = test_page(vec![wire("FIRST_LAYER", 0.4), wire("SECOND_LAYER", 0.5)]);
    page.content.entity_layers = std::collections::HashMap::from([(
        crate::scene::Scene::handle_from_wire_name("126").expect("handle parses"),
        "OUTER_INSERT".to_string(),
    )]);
    let text = pdf_stream_text(&render_pdf_bytes(&[page], None).unwrap());
    assert!(text.contains("FIRST_LAYER"), "{text}");
    assert!(text.contains("SECOND_LAYER"), "{text}");
    assert!(!text.contains("OUTER_INSERT"), "{text}");
}

#[test]
fn a_flat_pdf_has_no_optional_content() {
    let mut wire = WireModel::solid(
        "126".into(),
        vec![[10.0, 20.0, 0.0], [30.0, 40.0, 0.0]],
        WireModel::WHITE,
        false,
    );
    wire.set_effective_layer(Some(std::sync::Arc::from("FIRST_LAYER")));
    let mut page = test_page(vec![PlotWire {
        wire,
        draw_depth: 0.0,
    }]);
    page.options.pdf_layers = false;
    let bytes = render_pdf_bytes(&[page], None).unwrap();
    let text = pdf_stream_text(&bytes);
    assert!(!text.contains("FIRST_LAYER"), "{text}");
    assert!(!String::from_utf8_lossy(&bytes).contains("OCProperties"));
}

#[test]
fn short_aligned_dashes_plot_the_complete_run() {
    let mut missing = Vec::new();
    for stationed in [false, true] {
        let mut wire = WireModel::solid(
            "synthetic".into(),
            vec![[10.0, 20.0, 0.0], [12.0, 20.0, 0.0]],
            WireModel::WHITE,
            false,
        );
        wire.set_dash_pattern(4.0, [0.25, -3.75, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        if stationed {
            // A clipped, independently patterned run can start in a gap.
            wire.plinegen = false;
            wire.pattern_stations = vec![1.0, 3.0, 8.0];
        }
        let page = test_page(vec![PlotWire {
            wire,
            draw_depth: 0.0,
        }]);
        let text = pdf_stream_text(&render_pdf_bytes(&[page], None).unwrap());
        let tokens: Vec<_> = text.split_whitespace().collect();
        let ends: Vec<f32> = tokens
            .windows(3)
            .filter(|items| items[2] == "l")
        .map(|items| items[0].parse().unwrap())
            .collect();
        // Coordinates are written to 0.01 pt (`pdf_compact`).
        if ends.len() != 1 || (ends[0] - 12.0 * MM_TO_PT).abs() > 0.005 {
            missing.push((stationed, ends));
        }
    }
    assert!(
        missing.is_empty(),
        "short runs must reach their endpoints: {missing:?}"
    );
}

/// One wire of separate edges (pen-up between them), as a text frame or
/// a table's cells arrive.
fn edges_page(edges: &[[[f32; 2]; 2]], plot_style_end: Option<u8>) -> String {
    let mut points = Vec::new();
    for (i, [a, b]) in edges.iter().enumerate() {
        if i > 0 {
            points.push([f32::NAN, f32::NAN, 0.0]);
        }
        points.push([a[0], a[1], 0.0]);
        points.push([b[0], b[1], 0.0]);
    }
    let mut wire = WireModel::solid("edges".into(), points, [1.0, 0.0, 0.0, 1.0], false);
    wire.aci = 1;
    let page = test_page(vec![PlotWire {
        wire,
        draw_depth: 0.0,
    }]);
    let style = plot_style_end.map(|end| {
        let mut table = PlotStyleTable::builtin("monochrome.ctb").unwrap();
        table.aci_entries[1].end_style = end;
        table
    });
    pdf_stream_text(&render_pdf_bytes(&[page], style.as_ref()).unwrap())
}

fn count(text: &str, operator: &str) -> usize {
    text.split_whitespace().filter(|t| *t == operator).count()
}

/// A frame of four separate edges is one `re`, and edges meeting end to
/// start are one path: with round caps and joins it draws the same.
#[test]
fn edges_meeting_end_to_start_are_one_path_and_a_frame_one_rectangle() {
    let frame = [
        [[10.0, 20.0], [30.0, 20.0]],
        [[30.0, 20.0], [30.0, 40.0]],
        [[30.0, 40.0], [10.0, 40.0]],
        [[10.0, 40.0], [10.0, 20.0]],
    ];
    let text = edges_page(&frame, None);
    assert_eq!(count(&text, "re"), 2, "the paper and the frame: {text}");
    assert_eq!((count(&text, "m"), count(&text, "S")), (0, 1), "{text}");
    let tokens: Vec<_> = text.split_whitespace().collect();
    let at = tokens.iter().rposition(|t| *t == "re").unwrap();
    let rect: Vec<f32> = tokens[at - 4..at]
        .iter()
        .map(|t| t.parse().unwrap())
        .collect();
    for (got, want) in rect.iter().zip([10.0, 20.0, 20.0, 20.0]) {
        assert!((got - want * MM_TO_PT).abs() <= 0.02, "{rect:?}");
    }

    let corner = [[[10.0, 20.0], [30.0, 20.0]], [[30.0, 20.0], [30.0, 40.0]]];
    let text = edges_page(&corner, None);
    assert_eq!(count(&text, "re"), 1, "the paper only: {text}");
    assert_eq!(
        (count(&text, "m"), count(&text, "l"), count(&text, "S")),
        (1, 2, 1),
        "one path of two edges: {text}"
    );

    let apart = [[[10.0, 20.0], [30.0, 20.0]], [[40.0, 20.0], [60.0, 20.0]]];
    assert_eq!(count(&edges_page(&apart, None), "S"), 2);
}

/// Square or flat ends from the plot style keep each edge its own
/// stroke: joining them would fill the corner the ends leave open.
#[test]
fn edges_stay_strokes_of_their_own_with_flat_ends() {
    let frame = [
        [[10.0, 20.0], [30.0, 20.0]],
        [[30.0, 20.0], [30.0, 40.0]],
        [[30.0, 40.0], [10.0, 40.0]],
        [[10.0, 40.0], [10.0, 20.0]],
    ];
    let text = edges_page(&frame, Some(0));
    assert_eq!(count(&text, "S"), 4, "{text}");
    assert_eq!(count(&text, "re"), 1, "the paper only: {text}");
}

#[test]
fn short_start_phased_dashes_keep_their_gap() {
    let mut wire = WireModel::solid(
        "synthetic".into(),
        vec![[10.0, 20.0, 0.0], [12.0, 20.0, 0.0]],
        WireModel::WHITE,
        false,
    );
    wire.set_dash_pattern(4.0, [0.25, -3.75, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    wire.dash_from_start = true;
    let page = test_page(vec![PlotWire {
        wire,
        draw_depth: 0.0,
    }]);
    let text = pdf_stream_text(&render_pdf_bytes(&[page], None).unwrap());
    let tokens: Vec<_> = text.split_whitespace().collect();
    let ends: Vec<f32> = tokens
        .windows(3)
        .filter(|items| items[2] == "l")
        .map(|items| items[0].parse().unwrap())
        .collect();
    assert_eq!(ends.len(), 1);
    // Coordinates are written to 0.01 pt (`pdf_compact`).
    assert!((ends[0] - 10.25 * MM_TO_PT).abs() <= 0.005);
}

#[test]
fn short_clip_of_a_long_continuous_dash_keeps_its_gap() {
    let mut wire = WireModel::solid(
        "synthetic".into(),
        vec![[10.0, 20.0, 0.0], [12.0, 20.0, 0.0]],
        WireModel::WHITE,
        false,
    );
    wire.set_dash_pattern(4.0, [0.25, -3.75, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    wire.pattern_stations = vec![1.0, 3.0, 8.0];
    let page = test_page(vec![PlotWire {
        wire,
        draw_depth: 0.0,
    }]);
    let text = pdf_stream_text(&render_pdf_bytes(&[page], None).unwrap());
    assert!(!text.split_whitespace().any(|token| token == "S"));
}

#[test]
fn atomic_write_replaces_an_existing_pdf() {
    let path = std::env::temp_dir().join(format!(
        "ocs-pdf-replace-{}-{}.pdf",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::write(&path, b"old").unwrap();

    write_pdf_atomically(&path, b"new").unwrap();

    assert_eq!(std::fs::read(&path).unwrap(), b"new");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_pdf_export_removes_the_temporary_file_of_a_stopped_export() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("plan.pdf");
    let stopped = crate::io::stopped_save_temp(&path).unwrap();

    write_pdf_atomically(&path, b"new").unwrap();

    assert!(path.exists());
    assert!(!stopped.exists());
}

#[test]
fn clip_and_scale_emit_pdf_bytes() {
    let w = PlotWire {
        wire: WireModel::solid(
            "test".into(),
            vec![[0.0, 0.0, 0.0], [50.0, 50.0, 0.0]],
            WireModel::WHITE,
            false,
        ),
        draw_depth: 0.0,
    };
    let mut page = test_page(vec![w]);
    page.scale = 2.0;
    page.clip = Some((10.0, 10.0, 100.0, 100.0));
    let bytes = render_pdf_bytes(&[page], None).unwrap();
    // A valid PDF is produced (starts with the PDF header) and is non-trivial.
    assert!(bytes.starts_with(b"%PDF"), "not a PDF");
    assert!(bytes.len() > 200, "suspiciously small: {}", bytes.len());
}

#[test]
fn plot_transparency_keeps_colour_and_plots_alpha() {
    // A half-transparent red line: with plot transparency on it keeps its
    // red and plots through a graphics-state alpha, so what lies beneath
    // stays visible; with it off it plots opaque without any alpha state.
    let make_page = |transparency: bool| {
        let wire = PlotWire {
            wire: WireModel::solid(
                "test".into(),
                vec![[0.0, 0.0, 0.0], [50.0, 50.0, 0.0]],
                [1.0, 0.0, 0.0, 0.5],
                false,
            ),
            draw_depth: 0.0,
        };
        let mut page = test_page(vec![wire]);
        page.options.transparency = transparency;
        page
    };
    let on = pdf_stream_text(&render_pdf_bytes(&[make_page(true)], None).unwrap());
    assert!(
        on.contains("/ca 0.5") || on.contains("/CA 0.5"),
        "alpha state missing"
    );
    assert!(
        on.contains("1.0 0.0 0.0 RG"),
        "colour must not be blended towards white"
    );
    let off = pdf_stream_text(&render_pdf_bytes(&[make_page(false)], None).unwrap());
    assert!(
        !off.contains("/ca ") && !off.contains("/CA "),
        "no alpha without transparency"
    );
    assert!(off.contains("1.0 0.0 0.0 RG"), "opaque red without transparency");
}

#[test]
fn fully_opaque_objects_get_no_alpha_state() {
    let wire = PlotWire {
        wire: WireModel::solid(
            "test".into(),
            vec![[0.0, 0.0, 0.0], [50.0, 50.0, 0.0]],
            [0.0, 0.0, 1.0, 1.0],
            false,
        ),
        draw_depth: 0.0,
    };
    let mut page = test_page(vec![wire]);
    page.options.transparency = true;
    let text = pdf_stream_text(&render_pdf_bytes(&[page], None).unwrap());
    assert!(!text.contains("/ca ") && !text.contains("/CA "));
}

#[test]
fn export_fallback_plot_style_recolors_wires() {
    // ACI 1 carrying pure device red: without a style it must export as an
    // RGB operator; the monochrome fallback must recolor it. Guards the
    // automation plot path, where the per-page style can be dropped.
    let make_page = || {
        let mut wire = PlotWire {
            wire: WireModel::solid(
                "test".into(),
                vec![[0.0, 0.0, 0.0], [50.0, 50.0, 0.0]],
                [1.0, 0.0, 0.0, 1.0],
                false,
            ),
            draw_depth: 0.0,
        };
        wire.wire.aci = 1;
        test_page(vec![wire])
    };

    let unstyled = pdf_stream_text(&render_pdf_bytes(&[make_page()], None).unwrap());
    let monochrome =
        PlotStyleTable::builtin("monochrome.ctb").expect("shipped monochrome.ctb parses");
    let styled = pdf_stream_text(&render_pdf_bytes(&[make_page()], Some(&monochrome)).unwrap());

    assert!(
        unstyled.contains("1.0 0.0 0.0 rg") || unstyled.contains("1.0 0.0 0.0 RG"),
        "unstyled export should keep the wire's RGB color"
    );
    assert!(
        !styled.contains("1.0 0.0 0.0 rg") && !styled.contains("1.0 0.0 0.0 RG"),
        "monochrome fallback must recolor the wire"
    );
}

/// Parse every stroke-width operator (`<pt> w`) out of the content text.
fn stroke_widths(text: &str) -> Vec<f32> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    tokens
        .windows(2)
        .filter_map(|pair| {
            if pair[1] == "w" {
                pair[0].parse::<f32>().ok()
            } else {
                None
            }
        })
        .collect()
}

fn distinct_widths(mut widths: Vec<f32>) -> Vec<f32> {
    widths.sort_by(|a, b| a.partial_cmp(b).unwrap());
    widths.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    widths
}

#[test]
fn named_style_table_recolors_wires_through_normal() {
    // An STB table applies its `Normal` object style to everything that
    // does not name a style explicitly: objects carry no plot-style
    // handle in this build, so Normal is the honoured style.
    let make_page = || {
        let mut wire = PlotWire {
            wire: WireModel::solid(
                "test".into(),
                vec![[0.0, 0.0, 0.0], [50.0, 50.0, 0.0]],
                [1.0, 0.0, 0.0, 1.0],
                false,
            ),
            draw_depth: 0.0,
        };
        wire.wire.aci = 1;
        test_page(vec![wire])
    };
    let mut named = PlotStyleTable::identity("Mono.stb");
    named.is_stb = true;
    let normal = crate::io::plot_style::PlotStyleEntry {
        name: "Normal".to_string(),
        color: Some([0, 0, 0]),
        color_policy: 0,
        screening: 100,
        ..crate::io::plot_style::PlotStyleEntry::default()
    };
    named.named_entries.insert("Normal".to_string(), normal);
    let styled = pdf_stream_text(&render_pdf_bytes(&[make_page()], Some(&named)).unwrap());
    assert!(
        !styled.contains("1.0 0.0 0.0 rg") && !styled.contains("1.0 0.0 0.0 RG"),
        "STB Normal (black) must recolor the wire"
    );
}

/// A face of a shaded view keeps the tones of its light. A black and white plot style
/// made one black shape of a solid.
#[test]
fn a_plot_style_leaves_the_faces_of_a_shaded_view_alone() {
    let mut black = PlotStyleTable::identity("black.ctb");
    black.aci_entries[5].color = Some([0; 3]);
    for of_a_view in [true, false] {
        let mut face = WireModel::solid("1".into(), Vec::new(), [0.25, 0.5, 0.75, 1.0], false);
        face.fill_tris = vec![[0.0, 0.0, 0.0], [20.0, 0.0, 0.0], [20.0, 20.0, 0.0]];
        (face.aci, face.fill_is_3d) = (5, of_a_view);
        let page = test_page(vec![PlotWire { wire: face, draw_depth: 0.0 }]);
        let drawn = pdf_stream_text(&render_pdf_bytes(&[page], Some(&black)).unwrap());
        assert_eq!(drawn.contains("0.25 0.5 0.75 rg"), of_a_view, "{drawn}");
    }
}

#[test]
fn stb_plot_style_applies_per_entity_and_rejects_a_missing_entry() {
    // Two red wires: entity 10 takes "Blue" and entity 11 takes "Normal".
    let entry = |name: &str, rgb: [u8; 3]| {
        crate::io::plot_style::PlotStyleEntry {
            name: name.to_string(),
            color: Some(rgb),
            screening: 100,
            ..crate::io::plot_style::PlotStyleEntry::default()
        }
    };
    let mut named = PlotStyleTable::identity("Named.stb");
    named.is_stb = true;
    named
        .named_entries
        .insert("Normal".to_string(), entry("Normal", [0, 255, 0]));
    named
        .named_entries
        .insert("Blue".to_string(), entry("Blue", [0, 0, 255]));
    let wire = |handle: &str, aci| {
        let mut w = PlotWire {
            wire: WireModel::solid(
                handle.into(),
                vec![[0.0, 0.0, 0.0], [50.0, 50.0, 0.0]],
                [1.0, 0.0, 0.0, 1.0],
                false,
            ),
            draw_depth: 0.0,
        };
        w.wire.aci = aci;
        w
    };
    let mut page = test_page(vec![wire("10", 0), wire("11", 1)]);
    page.content.entity_plot_styles = [
        ((document::Handle::new(10), None), "blue".to_string()),
        ((document::Handle::new(11), None), "Normal".to_string()),
    ]
    .into_iter()
    .collect();
    let text =
        pdf_stream_text(&render_pdf_bytes(std::slice::from_ref(&page), Some(&named)).unwrap());
    assert!(
        text.contains("0.0 0.0 1.0 RG"),
        "named style Blue applies: {text}"
    );
    assert!(text.contains("0.0 1.0 0.0 RG"), "explicit Normal applies");
    assert!(
        !text.contains("1.0 0.0 0.0 RG"),
        "no wire keeps its object colour"
    );
    page.content
        .entity_plot_styles
        .insert((document::Handle::new(11), None), "Missing".into());
    let error = page.validate_plot_styles(Some(&named)).unwrap_err();
    assert!(
        error.contains("Named.stb") && error.contains("Missing") && error.contains("0 matches"),
        "{error}"
    );
    let text = pdf_stream_text(&render_pdf_bytes(&[page], Some(&named)).unwrap());
    assert!(text.contains("0.0 1.0 0.0 RG"), "a missing style plots with Normal");
}

#[test]
fn plot_honors_per_object_lineweight_with_and_without_style() {
    // Two objects whose resolved lineweights differ (as two layers set to
    // 0.13 mm and 0.50 mm produce): the PDF must carry two distinct pen
    // widths, and a plot style that leaves weights at "use object" must
    // keep that hierarchy.
    let make_page = |px: f32| {
        let mut wire = PlotWire {
            wire: WireModel::solid(
                "test".into(),
                vec![[0.0, 0.0, 0.0], [50.0, 50.0, 0.0]],
                [1.0, 0.0, 0.0, 1.0],
                false,
            ),
            draw_depth: 0.0,
        };
        wire.wire.aci = 7;
        wire.wire.line_weight_px = px;
        test_page(vec![wire])
    };

    let monochrome =
        PlotStyleTable::builtin("monochrome.ctb").expect("shipped monochrome.ctb parses");
    eprintln!(
        "monochrome resolve_lineweight(7) = {:?}",
        monochrome.resolve_lineweight(7)
    );

    let unstyled = stroke_widths(&pdf_stream_text(
        &render_pdf_bytes(&[make_page(1.0), make_page(3.0)], None).unwrap(),
    ));
    let unstyled = distinct_widths(unstyled);
    assert_eq!(
        unstyled.len(),
        2,
        "two object weights, two pens: {unstyled:?}"
    );
    assert!(
        (unstyled[1] / unstyled[0] - 3.0).abs() < 0.1,
        "pen widths follow the object weights 1px:3px: {unstyled:?}"
    );

    let styled = stroke_widths(&pdf_stream_text(
        &render_pdf_bytes(&[make_page(1.0), make_page(3.0)], Some(&monochrome)).unwrap(),
    ));
    let styled = distinct_widths(styled);
    assert_eq!(
        styled.len(),
        2,
        "monochrome.ctb leaves weights at 'use object', so the two weights survive: {styled:?}"
    );
    assert!(
        (styled[1] / styled[0] - 3.0).abs() < 0.1,
        "weight hierarchy matches the unstyled plot: {styled:?}"
    );
}

#[test]
fn a_line_of_no_weight_is_written_as_the_thinnest_the_device_draws() {
    let wire = |px: f32, y: f32| {
        let mut wire = PlotWire {
            wire: WireModel::solid(
                "test".into(),
                vec![[0.0, y, 0.0], [2.0, y, 0.0]],
                [1.0, 0.0, 0.0, 1.0],
                false,
            ),
            draw_depth: 0.0,
        };
        wire.wire.line_weight_px = px;
        wire
    };
    let widths = |wires, object_lineweights| {
        let mut page = test_page(wires);
        page.options.object_lineweights = object_lineweights;
        stroke_widths(&pdf_stream_text(&render_pdf_bytes(&[page], None).unwrap()))
    };
    let drawn = widths(vec![wire(0.0, 1.0), wire(2.0, 2.0)], true);
    assert!(drawn.contains(&0.0), "{drawn:?}");
    assert!(drawn.iter().any(|w| (w - 2.0 * LW_PX_TO_PT).abs() < 1e-3), "{drawn:?}");
    let thin = widths(vec![wire(2.0, 2.0)], false);
    assert!(!thin.is_empty() && thin.iter().all(|w| *w == 0.0), "{thin:?}");
}

#[test]
fn a_drawing_in_metres_keeps_the_pens_of_its_objects_apart() {
    // 1:20 in metres enlarges the drawing 50 times, so pens of 0.9 pt and
    // 1.2 pt are written as 0.018 and 0.024.
    let wire = |px: f32, y: f32| {
        let mut wire = PlotWire {
            wire: WireModel::solid(
                "test".into(),
                vec![[0.0, y, 0.0], [2.0, y, 0.0]],
                [1.0, 0.0, 0.0, 1.0],
                false,
            ),
            draw_depth: 0.0,
        };
        wire.wire.line_weight_px = px;
        wire
    };
    let mut page = test_page(vec![wire(1.2, 1.0), wire(1.6, 2.0)]);
    page.scale = 50.0;
    let text = pdf_stream_text(&render_pdf_bytes(&[page], None).unwrap());
    let mut widths = stroke_widths(&text);
    widths.retain(|w| *w > 0.0 && *w < 0.1);
    assert_eq!(widths.len(), 2, "one pen for each line: {widths:?}");
    assert!((widths[1] / widths[0] - 1.6 / 1.2).abs() < 0.01, "{widths:?}");
}

// Build a WireModel carrying the SDF glyph quads for `text` in the embedded
// "txt" stroke font, laid out into the process-wide atlas emit_text reads.
fn text_wire(text: &str, origin: [f64; 3]) -> PlotWire {
    use crate::scene::pipeline::text_gpu::push_glyph_vertices;
    use crate::scene::text::{glyph_quads::layout_glyph_quads, sdf_atlas};
    let (quads, _) = {
        let mut atlas = sdf_atlas::text_atlas().lock().unwrap();
        layout_glyph_quads(&mut atlas, 10.0, 0.0, 1.0, 0.0, 1.0, "txt", false, text)
    };
    assert!(!quads.is_empty(), "stroke glyphs laid out for {text:?}");
    let mut verts = Vec::new();
    push_glyph_vertices(&mut verts, &quads, origin, 1.0, [1.0, 0.0, 0.0, 1.0], 0.0);
    PlotWire {
        wire: WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: crate::scene::model::wire_model::WireExtras {
                    text_verts: verts,
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..WireModel::solid("t".into(), Vec::new(), WireModel::WHITE, false)
        },
        draw_depth: 0.0,
    }
}

#[test]
fn a_pen_font_text_is_drawn_with_the_pen_of_its_object() {
    let widths = |px: f32, scale: f32, options: PdfPlotOptions| {
        let mut wire = text_wire("HELLO", [20.0, 20.0, 0.0]).wire;
        wire.line_weight_px = px;
        let mut ops = Vec::new();
        let mut fonts = TextFonts::default();
        emit_text(&mut ops, &mut fonts, &[wire], Sheet::plain(scale, options));
        let mut widths: Vec<f32> = ops
            .iter()
            .filter_map(|op| match op {
                Op::SetOutlineThickness { pt } => Some(pt.0 * scale),
                _ => None,
            })
            .collect();
        widths.dedup();
        widths
    };
    let plain = PdfPlotOptions::default();
    for (px, scale) in [(1.0, 1.0), (2.0, 1.0), (2.0, 0.02), (4.0, 50.0)] {
        let drawn = widths(px, scale, plain);
        assert_eq!(drawn.len(), 1, "{drawn:?}");
        assert!(
            (drawn[0] - px * LW_PX_TO_PT).abs() < 1e-3,
            "{px} px at {scale}: {drawn:?}"
        );
    }
    let thin = PdfPlotOptions {
        object_lineweights: false,
        ..plain
    };
    let drawn = widths(4.0, 1.0, thin);
    assert_eq!(drawn, [0.0], "no lineweights");
}

// Draw ops `emit_text` produces for one run of glyph vertices.
fn glyph_draw_ops(verts: &[crate::scene::pipeline::text_gpu::TextVertex]) -> usize {
    let wire = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: crate::scene::model::wire_model::WireExtras {
                text_verts: verts.to_vec(),
                ..Default::default()
            }
            .into_optional(),
            ..Default::default()
        }),
        ..WireModel::solid("t".into(), Vec::new(), WireModel::WHITE, false)
    };
    let mut ops = Vec::new();
    emit_text(
        &mut ops,
        &mut TextFonts::default(),
        &[wire],
        Sheet::plain(1.0, PdfPlotOptions::default()),
    );
    ops.iter()
        .filter(|op| matches!(op, Op::DrawLine { .. } | Op::DrawPolygon { .. }))
        .count()
}

// The halo of a text: paper around a coloured text, black around a white
// one, twice its reach wider than the pen. The text itself plots as ever.
#[test]
fn a_text_with_a_halo_plots_it_before_its_glyphs() {
    let plotted = |halo: bool, rgb: [f32; 3], scale: f32| {
        let mut wire = text_wire("L", [20.0, 20.0, 0.0]).wire;
        wire.line_weight_px = 1.0;
        wire.set_text_halo(halo);
        for vertex in &mut wire.geom_mut().text_verts {
            vertex.color = [rgb[0], rgb[1], rgb[2], 1.0];
        }
        let mut ops = Vec::new();
        let options = PdfPlotOptions::default();
        emit_text(&mut ops, &mut TextFonts::default(), &[wire], Sheet::plain(scale, options));
        ops
    };
    let pens = |ops: &[Op], scale: f32| -> Vec<([f32; 3], f32)> {
        let mut color = [0.0; 3];
        ops.iter()
            .filter_map(|op| match op {
                Op::SetOutlineColor { col: Color::Rgb(rgb) } => {
                    color = [rgb.r, rgb.g, rgb.b];
                    None
                }
                Op::SetOutlineThickness { pt } => Some((color, pt.0 * scale)),
                _ => None,
            })
            .collect()
    };
    let red = [1.0, 0.0, 0.0];
    // A letter 10 mm high has the most the halo reaches, one of 1 mm less.
    for (scale, reach) in [(1.0, 0.5), (0.1, 1.0 / 9.0)] {
        let (plain, haloed) = (plotted(false, red, scale), plotted(true, red, scale));
        let ([(color, pen)], [(tone, wide), glyph]) = (&pens(&plain, scale)[..], &pens(&haloed, scale)[..]) else {
            panic!("one pen, and one more for the halo");
        };
        assert_eq!((*color, *tone, *glyph), (red, [1.0; 3], (red, *pen)));
        assert!((wide - pen - 2.0 * reach * MM_TO_PT).abs() < 0.05, "{wide} around {pen} at {scale}");
        let glyphs = format!("{:?}", &plain[1..]);
        assert!(format!("{haloed:?}").ends_with(&glyphs[1..]), "the glyphs changed");
    }
    let white = crate::scene::convert::tess_util::authored_rgb([1.0; 3]);
    assert_eq!(pens(&plotted(true, white, 1.0), 1.0)[0].0, [0.0; 3]);
}

// Each glyph is one four-corner quad. Every quad of a stroke-font run is
// drawn, the run draws exactly what its quads draw one at a time, and
// 1 to 3 stray vertices after the last whole quad are ignored, not drawn
// and not a panic.
#[test]
fn every_glyph_quad_is_drawn_and_a_partial_trailing_quad_is_ignored() {
    let verts = text_wire("HELLO", [20.0, 20.0, 0.0]).wire.text_verts.clone();
    assert_eq!(verts.len() % 4, 0);
    let per_quad: Vec<usize> = verts.chunks(4).map(glyph_draw_ops).collect();
    assert_eq!(per_quad.len(), 5, "one quad per glyph");
    assert!(
        per_quad.iter().all(|&ops| ops > 0),
        "every glyph draws: {per_quad:?}"
    );
    let whole = glyph_draw_ops(&verts);
    assert_eq!(whole, per_quad.iter().sum::<usize>());
    for stray in 1..4 {
        let mut padded = verts.clone();
        padded.extend_from_slice(&verts[..stray]);
        assert_eq!(glyph_draw_ops(&padded), whole, "{stray} stray vertices");
    }
}

// End-to-end: a page whose only content is SDF text produces a larger PDF
// than the same page with the text stripped — proving text reaches the file.
#[test]
fn text_grows_the_pdf_vs_no_text() {
    let wire = text_wire("HELLO", [20.0, 20.0, 0.0]);
    let mut blank = wire.clone();
    blank.wire.text_verts.clear();

    let with_text = render_pdf_bytes(&[test_page(vec![wire])], None).unwrap();
    let no_text = render_pdf_bytes(&[test_page(vec![blank])], None).unwrap();
    assert!(with_text.starts_with(b"%PDF"));
    assert!(
        with_text.len() > no_text.len(),
        "text did not add content: {} !> {}",
        with_text.len(),
        no_text.len()
    );
}

fn searchable_wire(text: &str, origin: [f64; 3]) -> PlotWire {
    use crate::scene::model::wire_model::SearchableTextRun;
    PlotWire {
        wire: WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: crate::scene::model::wire_model::WireExtras {
                    searchable_text: vec![SearchableTextRun {
                        text: text.to_string(),
                        origin,
                        height: 10.0,
                        rotation: 0.0,
                        color: [0.0, 0.0, 0.0, 1.0],
                        bold: false,
                        font: "txt".into(),
                        adv_width: 10.0 * text.chars().count().max(1) as f32,
                        ..Default::default()
                    }],
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..WireModel::solid("t".into(), Vec::new(), WireModel::WHITE, false)
        },
        draw_depth: 0.0,
    }
}

/// The first page's text, as a reader extracts it.
fn extracted_text(bytes: &[u8]) -> String {
    lopdf::Document::load_mem(bytes)
        .unwrap()
        .extract_text(&[1])
        .unwrap()
        .trim()
        .to_string()
}

// Outline-only export exposes zero BT operators and no extractable text;
// a preserved run must emit a real invisible (`Tr 3`) `BT … Tj ET` with
// the string, on top of the unchanged outlines.
#[test]
fn searchable_text_emits_bt_tj_with_string() {
    let wire = searchable_wire("CMa-03", [20.0, 30.0, 0.0]);
    let bytes = render_pdf_bytes(&[test_page(vec![wire])], None).unwrap();
    assert!(bytes.starts_with(b"%PDF"), "not a PDF");
    let stream = pdf_stream_text(&bytes);
    assert!(
        stream.contains("BT"),
        "no text object (BT) in searchable export"
    );
    assert_eq!(extracted_text(&bytes), "CMa-03");
    assert!(
        stream.contains("Tj") || stream.contains("TJ"),
        "no text-showing operator (Tj/TJ)"
    );
    assert!(
        stream.contains("Tr"),
        "searchable layer must be invisible (Tr rendering mode)"
    );
    // `Tr` outlives `ET`: unless the run restores the graphics state,
    // every embedded TrueType glyph drawn after it is invisible (#2007).
    assert!(
        stream.contains("q\nBT") && stream.contains("ET\nQ"),
        "searchable run must be wrapped in q/Q"
    );
}

// Invisible layer coexists with outlines: the searchable file carries the
// string while the outlines-only file does not, and the outlines are
// identical in both (zero visual change — the layer only adds bytes).
#[test]
fn searchable_layer_coexists_with_outlines() {
    use crate::scene::text::sdf_atlas;
    // Other tests share the glyph atlas; a re-bake between laying out the
    // glyphs and exporting them moves the outline lookups, so build and
    // export under one atlas generation.
    let (outline_bytes, searchable_bytes) = loop {
        let generation = sdf_atlas::generation();
        let mut outline_only = text_wire("HELLO", [20.0, 20.0, 0.0]);
        outline_only.wire.searchable_text.clear();
        let mut searchable = text_wire("HELLO", [20.0, 20.0, 0.0]);
        searchable.wire.searchable_text =
            searchable_wire("HELLO", [20.0, 20.0, 0.0]).wire.searchable_text.clone();

        // Outlines are never suppressed: both wires keep their glyph quads.
        assert!(
            !searchable.wire.text_verts.is_empty(),
            "searchable wire must keep its outline quads"
        );

        let outline_bytes = render_pdf_bytes(&[test_page(vec![outline_only])], None).unwrap();
        let searchable_bytes = render_pdf_bytes(&[test_page(vec![searchable])], None).unwrap();
        if sdf_atlas::generation() == generation {
            break (outline_bytes, searchable_bytes);
        }
    };
    let outline_stream = pdf_stream_text(&outline_bytes);
    let searchable_stream = pdf_stream_text(&searchable_bytes);

    assert!(
        !outline_stream.contains("BT") && extracted_text(&outline_bytes).is_empty(),
        "outline path must not leak extractable text"
    );
    assert!(
        searchable_stream.contains("BT"),
        "searchable path must carry BT/Tj text"
    );
    assert_eq!(extracted_text(&searchable_bytes), "HELLO");
    assert!(
        searchable_stream.contains("Tr"),
        "searchable text must render invisibly (Tr)"
    );
    assert!(
        searchable_bytes.len() > outline_bytes.len(),
        "invisible layer adds bytes ({} > {}); visuals come from the kept outlines",
        searchable_bytes.len(),
        outline_bytes.len()
    );
}

// A stroke font has no font program, whatever the script: its text still
// reads back whole.
#[test]
fn stroke_font_text_is_searchable_in_any_script() {
    for text in ["Secțiune ăâîșț", "Кабель", "中文", "ΩΩ ≤ 4"] {
        let wire = searchable_wire(text, [20.0, 20.0, 0.0]);
        let bytes = render_pdf_bytes(&[test_page(vec![wire])], None).unwrap();
        assert_eq!(extracted_text(&bytes), text);
    }
}

// The invisible text is as wide as the drawn one, letter by letter, so a
// selection covers it: a wide W is not given the room of an i.
#[test]
fn blank_font_has_the_drawn_advances() {
    use crate::scene::text::font_face::Face;
    let mut doc = printpdf::PdfDocument::new("blank");
    let font = blank_font(&mut doc, "romans.shx", &"Wi ".chars().collect());
    let face = Face::resolve("romans.shx");
    let drawn = |c| (face.glyph(c).unwrap().advance + face.spacing_after(c)) * 700.0 / 9.0;
    for c in ['W', 'i'] {
        let width = font.width_of[&font.gid_of[&c]] as f32;
        assert!((width - drawn(c)).abs() <= 1.0, "{c}: {width}");
    }
    let program = blank_font_program(1000, &[0, 640, 210]);
    let parsed = ttf_parser::Face::parse(&program, 0).unwrap();
    assert_eq!(parsed.number_of_glyphs(), 3);
    assert_eq!(parsed.units_per_em(), 1000);
    assert_eq!(parsed.glyph_hor_advance(ttf_parser::GlyphId(1)), Some(640));
}

// Rotation must ride a text matrix (Tm), not just an angle — a 90° run
// keeps its string and emits a rotated Tm.
#[test]
fn searchable_text_rotation_uses_text_matrix() {
    let mut wire = searchable_wire("AB", [20.0, 20.0, 0.0]);
    wire.wire.searchable_text[0].rotation = std::f32::consts::FRAC_PI_2;
    let bytes = render_pdf_bytes(&[test_page(vec![wire])], None).unwrap();
    let stream = pdf_stream_text(&bytes);
    assert_eq!(extracted_text(&bytes), "AB", "rotated run lost its string");
    assert!(
        stream.contains("Tm"),
        "rotated run needs an explicit text matrix (Tm)"
    );
}

#[test]
fn width_factor_matches_laid_to_natural_advance() {
    use std::collections::BTreeMap;
    let sub = EmbeddedSubset {
        family: "Test".into(),
        bold: false,
        font_id: printpdf::FontId::new(),
        gid_of: [('A', 1), ('B', 2)].into_iter().collect::<BTreeMap<_, _>>(),
        width_of: [(1, 600), (2, 620)].into_iter().collect::<BTreeMap<_, _>>(),
        upem: 1000,
        cap_ratio: 0.7,
    };
    let run = SearchableTextRun {
        text: "AB".into(),
        origin: [0.0, 0.0, 0.0],
        height: 10.0,
        rotation: 0.0,
        color: [0.0, 0.0, 0.0, 1.0],
        bold: false,
        font: "Test".into(),
        // Laid advance exactly equals natural at cap height, so k = 1:
        // adv = height * Σw / (upem * cap) = 10*1220/(1000*0.7).
        adv_width: 10.0 * 1220.0 / (1000.0 * 0.7),
        ..Default::default()
    };
    assert!((sub.width_factor(&run) - 1.0).abs() < 1e-4);
    let mut wide = run.clone();
    wide.adv_width *= 2.0;
    assert!((sub.width_factor(&wide) - 2.0).abs() < 1e-4);
    let mut empty = run;
    empty.adv_width = 0.0;
    assert_eq!(sub.width_factor(&empty), 1.0);
}

// A TTF-backed run embeds a subset of its own family with ToUnicode —
// the DWG font, not Helvetica. Skips where no test font is installed.
#[test]
fn subset_embeds_the_runs_own_family_with_tounicode() {
    let family = ["DejaVu Sans", "Liberation Sans", "Arial"]
        .into_iter()
        .find(|f| {
            crate::scene::text::sysfont::with_face_data_weighted(
                f,
                fontdb::Weight::NORMAL,
                |_, _| true,
            )
            .unwrap_or(false)
        });
    let Some(family) = family else {
        eprintln!("no test TTF installed; skipping subset test");
        return;
    };
    let full_len = crate::scene::text::sysfont::with_face_data_weighted(
        family,
        fontdb::Weight::NORMAL,
        |data, _| data.len(),
    )
    .unwrap();
    let mut wire = searchable_wire("CMa-03 pincé", [20.0, 30.0, 0.0]);
    wire.wire.searchable_text[0].font = family.to_string();
    // Unit level: the subset is built for the run's family and maps the
    // used chars (extractability source of truth — the content stream
    // carries hex GIDs, resolved via ToUnicode, not literal text).
    let mut probe = printpdf::PdfDocument::new("subset-probe");
    let fonts = SearchableFontSet::build(&mut probe, &[test_page(vec![wire.clone()])]);
    let sub = fonts
        .find(family, false)
        .expect("subset embedded for the run's own family");
    assert!(sub.gid_of.contains_key(&'C'), "used chars must be mapped");
    assert!(
        sub.gid_of.contains_key(&'é'),
        "accents must survive subsetting"
    );
    // PDF level: ToUnicode + embedded bytes, and no Helvetica fallback.
    let bytes = render_pdf_bytes(&[test_page(vec![wire])], None).unwrap();
    let stream = pdf_stream_text(&bytes);
    assert!(
        stream.contains("ToUnicode"),
        "subset font must carry a ToUnicode CMap"
    );
    assert!(
        stream.contains("FontFile2"),
        "subset font must embed its (TrueType) bytes"
    );
    assert!(
        !stream.contains("/Helvetica"),
        "own-family run must not fall back to Helvetica"
    );
    // The program is Flate-compressed and inflates to the length it records.
    let doc = lopdf::Document::load_mem(&bytes).unwrap();
    let program = doc
        .objects
        .values()
        .filter_map(|object| object.as_dict().ok())
        .find_map(|dict| {
            dict.get(b"FontFile2")
                .and_then(lopdf::Object::as_reference)
                .ok()
        })
        .expect("a font descriptor names the program");
    let program = doc.get_object(program).unwrap().as_stream().unwrap();
    assert_eq!(
        program.dict.get(b"Filter").unwrap().as_name().unwrap(),
        b"FlateDecode"
    );
    assert_eq!(
        program.decompressed_content().unwrap().len() as i64,
        program.dict.get(b"Length1").unwrap().as_i64().unwrap()
    );
    assert!(
        bytes.len() < full_len,
        "subset PDF ({} bytes) must be lighter than the full font ({} bytes)",
        bytes.len(),
        full_len
    );
}

/// A page with one gradient fill over the square (20, 20)–(40, 40) mm.
fn gradient_page(
    kind: GradientKind,
    color: [f32; 4],
    color2: [f32; 4],
    aci: u8,
) -> PdfPageInput {
    let mut page = test_page(Vec::new());
    page.content.hatches = vec![HatchModel {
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
        pattern: HatchPattern::Gradient {
            angle_deg: 0.0,
            color2,
            kind,
            invert: false,
            shift: 0.0,
            frame: None,
        },
        name: "GRADIENT".into(),
        color,
        aci,
        line_weight_px: 1.0,
        angle_offset: 0.0,
        scale: 1.0,
        draw_depth: 0.0,
    }];
    page
}

/// The shadings the first page names in its resources.
fn page_shadings(doc: &lopdf::Document) -> Vec<lopdf::Object> {
    let page = doc.get_pages().into_values().next().unwrap();
    let page = doc.get_dictionary(page).unwrap();
    let resources = match page.get(b"Resources").unwrap() {
        lopdf::Object::Reference(id) => doc.get_dictionary(*id).unwrap(),
        other => other.as_dict().unwrap(),
    };
    let names = match resources.get(b"Shading") {
        Ok(lopdf::Object::Reference(id)) => doc.get_dictionary(*id).ok(),
        Ok(other) => other.as_dict().ok(),
        Err(_) => None,
    };
    let Some(names) = names else {
        return Vec::new();
    };
    names
        .iter()
        .map(|(_, value)| match value {
            lopdf::Object::Reference(id) => doc.get_object(*id).unwrap().clone(),
            other => other.clone(),
        })
        .collect()
}

/// A curved blue-to-white fill of colour 252 under a table that plots
/// 252 grey shades from blue at the top to white at the bottom, as
/// BricsCAD plots it; before, it went out as one grey fill.
#[test]
fn a_gradient_shades_in_its_own_colours_under_a_colour_table() {
    let mut table = PlotStyleTable::identity("Display.ctb");
    table.aci_entries[252].color = Some([132, 132, 132]);
    let page = gradient_page(GradientKind::Curved, [0.0, 0.5, 1.0, 1.0], [1.0; 4], 252);
    let bytes = render_pdf_bytes(&[page], Some(&table)).unwrap();
    assert!(
        pdf_stream_text(&bytes).contains("/OcsSh0 sh"),
        "the fill paints its shading"
    );
    let doc = lopdf::Document::load_mem(&bytes).unwrap();
    let shadings = page_shadings(&doc);
    assert_eq!(shadings.len(), 1);
    let mesh = shadings[0].as_stream().unwrap();
    assert_eq!(mesh.dict.get(b"ShadingType").unwrap().as_i64().unwrap(), 5);
    let per_row = mesh.dict.get(b"VerticesPerRow").unwrap().as_i64().unwrap() as usize;
    let data = mesh.decompressed_content().unwrap();
    let color = |row: usize, column: usize| {
        let at = (row * per_row + column) * 11 + 8;
        [data[at], data[at + 1], data[at + 2]]
    };
    let middle = per_row / 2;
    // Rows run from the bottom up.
    let bottom = color(0, middle);
    let top = color(data.len() / 11 / per_row - 1, middle);
    assert!(
        bottom.iter().all(|&c| c > 245),
        "white at the bottom: {bottom:?}"
    );
    assert!(top[0] < 80 && top[2] == 255, "blue at the top: {top:?}");
    assert!(
        !(0..per_row).any(|c| color(per_row / 2, c) == [132, 132, 132]),
        "the table's grey does not paint the fill"
    );
}

/// A linear fill is an axial shading from its first colour at one edge
/// to its second at the other; a white end stays white on paper.
#[test]
fn a_linear_gradient_is_an_axial_shading_across_the_fill() {
    let page = gradient_page(GradientKind::Linear, [1.0, 0.0, 0.0, 1.0], [1.0; 4], 1);
    let bytes = render_pdf_bytes(&[page], None).unwrap();
    let doc = lopdf::Document::load_mem(&bytes).unwrap();
    let shadings = page_shadings(&doc);
    let axial = shadings[0].as_dict().unwrap();
    assert_eq!(axial.get(b"ShadingType").unwrap().as_i64().unwrap(), 2);
    let numbers = |object: &lopdf::Object| -> Vec<f32> {
        object
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_float().unwrap())
            .collect()
    };
    let coords = numbers(axial.get(b"Coords").unwrap());
    let expected = [20.0, 30.0, 40.0, 30.0].map(|mm| mm * MM_TO_PT);
    for (got, want) in coords.iter().zip(expected) {
        assert!((got - want).abs() < 0.01, "{coords:?}");
    }
    let function = axial.get(b"Function").unwrap().as_dict().unwrap();
    assert_eq!(numbers(function.get(b"C0").unwrap()), vec![1.0, 0.0, 0.0]);
    assert_eq!(numbers(function.get(b"C1").unwrap()), vec![1.0, 1.0, 1.0]);
}

/// A page with a 20 × 10 mm rectangle plotted for object 31, at (30, 40).
fn linked_page() -> PdfPageInput {
    let wire = PlotWire {
        wire: WireModel::solid(
            "31".into(),
            vec![
                [30.0, 40.0, 0.0],
                [50.0, 40.0, 0.0],
                [50.0, 50.0, 0.0],
                [30.0, 50.0, 0.0],
                [30.0, 40.0, 0.0],
            ],
            [0.0, 0.0, 0.0, 1.0],
            false,
        ),
        draw_depth: 0.0,
    };
    let mut page = test_page(vec![wire]);
    page.content.links = vec![
        crate::output::plot::PlotLink {
            entity: Some(document::Handle::new(31)),
            url: "https://example.org/a b".into(),
            ..Default::default()
        },
        // Plots nothing: its own area, opening a page of the file.
        crate::output::plot::PlotLink {
            entity: Some(document::Handle::new(32)),
            bounds: Some([100.0, 100.0, 140.0, 110.0]),
            url: "sheets/b.dwg".into(),
            location: "A1".into(),
            destination: Some("Sheet B".into()),
            ..Default::default()
        },
        // An address naming nothing and no page to open: no link.
        crate::output::plot::PlotLink {
            bounds: Some([0.0, 0.0, 10.0, 10.0]),
            ..Default::default()
        },
    ];
    page
}

fn near(rect: [f32; 4], mm: [f64; 4]) -> bool {
    rect.iter()
        .zip(mm)
        .all(|(got, mm)| (*got as f64 - mm * MM_TO_PT as f64).abs() < 0.01)
}

/// A file of several layouts lists them as bookmarks, each opening its
/// page; a file of one page has nothing to list.
#[test]
fn several_layouts_are_listed_as_bookmarks() {
    let sheet = |name: &str| {
        let mut page = linked_page();
        page.content.sheet_name = Some(name.into());
        page
    };
    let pages = [sheet("A1"), sheet("Fațadă"), sheet("Detail")];
    let doc = lopdf::Document::load_mem(&render_pdf_bytes(&pages, None).unwrap()).unwrap();
    let catalog = doc.catalog().unwrap();
    assert_eq!(catalog.get(b"PageMode").unwrap().as_name().unwrap(), b"UseOutlines");
    let root = catalog.get(b"Outlines").unwrap().as_reference().unwrap();
    let root = doc.get_dictionary(root).unwrap();
    assert_eq!(root.get(b"Count").unwrap().as_i64().unwrap(), 3);
    let page_ids: Vec<_> = doc.get_pages().into_values().collect();
    let mut next = root.get(b"First").ok().cloned();
    let mut listed = Vec::new();
    while let Some(id) = next.and_then(|item| item.as_reference().ok()) {
        let item = doc.get_dictionary(id).unwrap();
        let title = lopdf::decode_text_string(item.get(b"Title").unwrap()).unwrap();
        let page = item.get(b"Dest").unwrap().as_array().unwrap()[0].as_reference().unwrap();
        listed.push((title, page_ids.iter().position(|id| *id == page)));
        next = item.get(b"Next").ok().cloned();
    }
    assert_eq!(
        listed,
        [("A1".into(), Some(0)), ("Fațadă".into(), Some(1)), ("Detail".into(), Some(2))]
    );
    let one = lopdf::Document::load_mem(&render_pdf_bytes(&pages[..1], None).unwrap()).unwrap();
    assert!(one.catalog().unwrap().get(b"Outlines").is_err());
}

/// A viewer measures the sheet in paper units and a viewport in model
/// units, and names each page after its layout.
#[test]
fn a_page_carries_its_scales_and_its_layouts_name() {
    let mut page = linked_page();
    page.content.sheet_name = Some("Fațadă".into());
    page.content.scales = vec![
        crate::output::plot::PlotScaleArea { area: None, ratio: 1.0, unit: "mm" },
        // 1:100 of a drawing in metres.
        crate::output::plot::PlotScaleArea {
            area: Some([20.0, 30.0, 120.0, 90.0]),
            ratio: 0.1,
            unit: "m",
        },
        // Off the page: nothing to measure in.
        crate::output::plot::PlotScaleArea {
            area: Some([-90.0, -90.0, -20.0, -20.0]),
            ratio: 0.1,
            unit: "m",
        },
    ];
    let bytes = render_pdf_bytes(&[page], None).unwrap();
    let doc = lopdf::Document::load_mem(&bytes).unwrap();
    let id = doc.get_pages().into_values().next().unwrap();
    let viewports = doc.get_dictionary(id).unwrap().get(b"VP").unwrap().as_array().unwrap();
    let read = |index: usize| {
        let viewport = viewports[index].as_dict().unwrap();
        let numbers: Vec<f32> = viewport.get(b"BBox").unwrap().as_array().unwrap().iter()
            .map(|v| v.as_float().unwrap()).collect();
        let measure = viewport.get(b"Measure").unwrap().as_dict().unwrap();
        let x = measure.get(b"X").unwrap().as_array().unwrap()[0].as_dict().unwrap();
        let ratio = String::from_utf8(measure.get(b"R").unwrap().as_str().unwrap().to_vec());
        let unit = String::from_utf8(x.get(b"U").unwrap().as_str().unwrap().to_vec());
        (
            <[f32; 4]>::try_from(numbers).unwrap(),
            x.get(b"C").unwrap().as_float().unwrap(),
            unit.unwrap(),
            ratio.unwrap(),
        )
    };
    assert_eq!(viewports.len(), 2);
    let (_, per_point, unit, ratio) = read(0);
    assert!((per_point - 25.4 / 72.0).abs() < 1e-5, "{per_point}");
    assert_eq!((unit.as_str(), ratio.as_str()), ("mm", "1 mm = 1 mm"));
    let (rect, per_point, unit, ratio) = read(1);
    assert!(near(rect, [20.0, 30.0, 120.0, 90.0]), "{rect:?}");
    assert!((per_point - 2.54 / 72.0).abs() < 1e-6, "{per_point}");
    assert_eq!((unit.as_str(), ratio.as_str()), ("m", "1 mm = 0.1 m"));
    let labels = doc.catalog().unwrap().get(b"PageLabels").unwrap().as_dict().unwrap();
    let labels = labels.get(b"Nums").unwrap().as_array().unwrap();
    let label = labels[1].as_dict().unwrap().get(b"P").unwrap();
    assert_eq!(lopdf::decode_text_string(label).unwrap(), "Fațadă");
}

/// A link covers its object's plotted ink, or its own area where it
/// plots none, and opens its address or a page of the file.
#[test]
fn links_cover_their_objects_and_open_their_targets() {
    let annotations = page_link_annotations(&linked_page());
    assert_eq!(annotations.len(), 2);
    assert!(
        near(annotations[0].0, [30.0, 40.0, 50.0, 50.0]),
        "{annotations:?}"
    );
    assert_eq!(
        annotations[0].1,
        LinkAction::Uri("https://example.org/a%20b".into())
    );
    assert!(near(annotations[1].0, [100.0, 100.0, 140.0, 110.0]));
    assert_eq!(annotations[1].1, LinkAction::Destination("Sheet B".into()));

    // A page turned a quarter: x' = width - y, y' = x.
    let mut turned = linked_page();
    turned.rotation_deg = 90;
    let annotations = page_link_annotations(&turned);
    assert!(near(
        annotations[0].0,
        [210.0 - 50.0, 30.0, 210.0 - 40.0, 50.0]
    ));
    // A plot window leaves only what lies in it.
    let mut windowed = linked_page();
    windowed.clip = Some((0.0, 0.0, 40.0, 297.0));
    let annotations = page_link_annotations(&windowed);
    assert_eq!(annotations.len(), 1);
    assert!(near(annotations[0].0, [30.0, 40.0, 40.0, 50.0]));
}

/// A line that runs level or upright has no width of its own: the link on
/// it is wide enough to click. One off the plot window has none.
#[test]
fn a_link_on_a_level_line_can_be_clicked() {
    let line = |a: [f32; 3], b: [f32; 3]| {
        let mut page = test_page(vec![PlotWire {
            wire: WireModel::solid("31".into(), vec![a, b], [0.0, 0.0, 0.0, 1.0], false),
            draw_depth: 0.0,
        }]);
        page.content.links = vec![crate::output::plot::PlotLink {
            entity: Some(document::Handle::new(31)),
            url: "https://example.org".into(),
            ..Default::default()
        }];
        page
    };
    // Four points across.
    let half = 2.0 / MM_TO_PT as f64;
    let level = line([30.0, 40.0, 0.0], [50.0, 40.0, 0.0]);
    let links = page_link_annotations(&level);
    assert_eq!(links.len(), 1);
    assert!(near(links[0].0, [30.0, 40.0 - half, 50.0, 40.0 + half]), "{links:?}");
    let upright = line([30.0, 40.0, 0.0], [30.0, 60.0, 0.0]);
    let links = page_link_annotations(&upright);
    assert!(near(links[0].0, [30.0 - half, 40.0, 30.0 + half, 60.0]), "{links:?}");

    let mut elsewhere = line([30.0, 40.0, 0.0], [50.0, 40.0, 0.0]);
    elsewhere.clip = Some((0.0, 40.5, 100.0, 100.0));
    assert!(page_link_annotations(&elsewhere).is_empty());
    let dot = line([30.0, 40.0, 0.0], [30.1, 40.0, 0.0]);
    assert!(page_link_annotations(&dot).is_empty());
}

/// The PDF carries the links as annotations, and names the pages links
/// reach.
#[test]
fn links_become_annotations_and_named_pages() {
    let mut target = test_page(Vec::new());
    target.content.destination = Some("Sheet B".into());
    let bytes = render_pdf_bytes(&[linked_page(), target], None).unwrap();
    let doc = lopdf::Document::load_mem(&bytes).unwrap();
    let pages: Vec<lopdf::ObjectId> = doc.get_pages().into_values().collect();
    let page = doc.get_dictionary(pages[0]).unwrap();
    let annotations: Vec<&lopdf::Dictionary> = page
        .get(b"Annots")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|a| doc.get_dictionary(a.as_reference().unwrap()).unwrap())
        .collect();
    assert_eq!(annotations.len(), 2);
    let action = |index: usize| annotations[index].get(b"A").unwrap().as_dict().unwrap();
    assert_eq!(action(0).get(b"S").unwrap().as_name().unwrap(), b"URI");
    assert_eq!(
        action(0).get(b"URI").unwrap().as_str().unwrap(),
        b"https://example.org/a%20b"
    );
    assert_eq!(action(1).get(b"S").unwrap().as_name().unwrap(), b"GoTo");
    assert_eq!(action(1).get(b"D").unwrap().as_str().unwrap(), b"Sheet B");
    let names = doc
        .catalog()
        .unwrap()
        .get(b"Names")
        .unwrap()
        .as_dict()
        .unwrap();
    let list = names
        .get(b"Dests")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Names")
        .unwrap()
        .as_array()
        .unwrap();
    assert_eq!(list[0].as_str().unwrap(), b"Sheet B");
    assert_eq!(
        list[1].as_array().unwrap()[0].as_reference().unwrap(),
        pages[1]
    );
    // A page without links carries no annotations.
    let annots = doc.get_dictionary(pages[1]).unwrap().get(b"Annots");
    assert!(annots.is_err() || annots.unwrap().as_array().unwrap().is_empty());
}

#[test]
fn link_addresses_become_uris() {
    assert_eq!(link_uri("Blätter/a b.dwg", false), "Bl%C3%A4tter/a%20b.dwg");
    assert_eq!(link_uri("..\\x\\y.dwg", false), "../x/y.dwg");
    assert_eq!(link_uri("C:\\p\\y.dwg", false), "file:///C:/p/y.dwg");
    assert_eq!(link_uri("/p/y.dwg", false), "file:///p/y.dwg");
    assert_eq!(link_uri("mailto:a@b.de", true), "mailto:a@b.de");
}

// Runs fully outside the export window never reach the content stream.
#[test]
fn clip_culls_runs_outside_the_export_window() {
    let inside = searchable_wire("IN", [20.0, 20.0, 0.0]);
    let outside = searchable_wire("OUT", [500.0, 500.0, 0.0]);
    // Same page, windowed clip around the origin run only.
    let mut page = test_page(vec![inside, outside]);
    page.clip = Some((0.0, 0.0, 100.0, 100.0));
    let text = extracted_text(&render_pdf_bytes(&[page], None).unwrap());
    assert_eq!(text, "IN", "only the inside run survives the clip");
}
/// A letter that takes the room of another font's is scaled and moved along
/// the line, and so is the one embedded in its place.
#[test]
fn an_embedded_glyph_moves_with_its_outline() {
    use crate::scene::text::ttf_glyph::{FontBlob, GlyphSource};
    let blob = FontBlob { data: Vec::new(), index: 0, id: (0, 0, 0) };
    let source = GlyphSource {
        font: std::sync::Arc::new(blob),
        gid: 1,
        k: 0.01,
        units_per_em: 1000,
        along: [0.5, 2.0],
    };
    // The tile of the outline starts at (3, 1) and is 4 units by 10.
    let (bl, br, tl) = ([100.0, 50.0], [104.0, 50.0], [100.0, 60.0]);
    let m = glyph_text_matrix(&source, [3.0, 1.0], [4.0, 10.0], bl, br, tl, 0.0, 0.0);
    for [x, y] in [[0.0_f32, 0.0], [400.0, 700.0]] {
        let drawn = [100.0 + x * 0.01 * 0.5 + 2.0 - 3.0, 50.0 + y * 0.01 - 1.0];
        let [x, y] = [x / 1000.0, y / 1000.0];
        let embedded = [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]];
        for (a, b) in embedded.iter().zip(drawn) {
            assert!((a - b * MM_TO_PT).abs() < 1e-2, "{embedded:?} for {drawn:?} mm");
        }
    }
}

// A filled TrueType glyph exports as text in an embedded subset of its
// face — not as its tessellated outline, which for a CJK face is hundreds
// of triangles per glyph (a 28-sheet DFKai-SB set came out at 320 MB).
#[test]
fn truetype_text_embeds_a_subset_font() {
    use crate::scene::pipeline::text_gpu::push_glyph_vertices;
    use crate::scene::text::font_face::Face;
    use crate::scene::text::{glyph_quads::layout_glyph_quads, sdf_atlas, sysfont};

    // Any installed TrueType family that draws 'H'; hosts without fonts skip.
    // Names starting with a dot are macOS's hidden system faces, whose
    // subset can fail and fall back to outlines.
    let Some((family, source)) = sysfont::families().iter().find_map(|family| {
        if family.starts_with('.') {
            return None;
        }
        let face = Face::resolve(family);
        matches!(face, Face::Ttf { .. })
            .then(|| face.glyph_source('H'))
            .flatten()
            .map(|source| (family.clone(), source))
    }) else {
        eprintln!("no TrueType font installed; skipped");
        return;
    };
    // The atlas and TEXTFILL are process-wide and other tests reset, grow
    // or unfill them concurrently; a change between laying the quads out
    // and exporting them invalidates their tile keys, so retry until one
    // export runs against a stable, filled atlas.
    let (bytes, text, whole) = (0..20)
        .find_map(|_| {
            let generation = sdf_atlas::generation();
            if !sdf_atlas::textfill() {
                std::thread::yield_now();
                return None;
            }
            let (quads, _) = {
                let mut atlas = sdf_atlas::text_atlas().lock().unwrap();
                layout_glyph_quads(&mut atlas, 10.0, 0.0, 1.0, 0.0, 1.0, &family, false, "HHH")
            };
            assert_eq!(quads.len(), 3, "three glyphs laid out in {family}");
            let mut verts = Vec::new();
            push_glyph_vertices(
                &mut verts,
                &quads,
                [20.0, 20.0, 0.0],
                1.0,
                [0.0, 0.0, 0.0, 1.0],
                0.0,
            );
            let wire = PlotWire {
                wire: WireModel {
                    geom: std::sync::Arc::new(crate::scene::WireGeom {
                        extras: crate::scene::model::wire_model::WireExtras {
                            text_verts: verts,
                            ..Default::default()
                        }
                        .into_optional(),
                        ..Default::default()
                    }),
                    ..WireModel::solid("t".into(), Vec::new(), WireModel::WHITE, false)
                },
                draw_depth: 0.0,
            };
            let pages = [test_page(vec![wire])];
            let bytes = render_pdf_bytes(&pages, None).unwrap();
            let whole = render_pdf_document(&pages, None, FontEmbedding::Whole).unwrap();
            let stable = sdf_atlas::generation() == generation && sdf_atlas::textfill();
            stable.then(|| {
                let text = pdf_stream_text(&bytes);
                (bytes, text, whole)
            })
        })
        .expect("the shared glyph atlas never held still for one export");
    assert!(text.contains(" Tf"), "glyphs drawn as text in a font");
    assert_eq!(text.matches(" TJ").count(), 3, "each glyph shown once");
    assert_eq!(
        text.matches("BT").count(),
        1,
        "the glyphs of a run share one text object"
    );
    assert!(
        String::from_utf8_lossy(&bytes).contains("/FontFile2"),
        "the TrueType program is embedded"
    );
    // A subset of a handful of glyphs, not the whole face.
    assert!(
        bytes.len() < source.font.data.len().max(200_000) / 2,
        "PDF {} bytes vs font file {} bytes",
        bytes.len(),
        source.font.data.len()
    );
    // For a published set a plain TrueType face goes in whole, so every
    // drawing embeds the same program; the glyphs keep their ids.
    let programs: Vec<Vec<u8>> = whole
        .objects
        .values()
        .filter_map(|object| object.as_dict().ok())
        .filter_map(|dict| dict.get(b"FontFile2").ok()?.as_reference().ok())
        .map(|id| {
            let stream = whole.get_object(id).unwrap().as_stream().unwrap();
            stream
                .decompressed_content()
                .unwrap_or(stream.content.clone())
        })
        .collect();
    assert_eq!(programs.len(), 1, "one face embedded");
    let font = &source.font;
    let plain_truetype = font.index == 0
        && font.data.len() <= 4 << 20
        && (font.data.starts_with(&[0, 1, 0, 0]) || font.data.starts_with(b"true"));
    if plain_truetype {
        assert!(programs[0] == font.data, "the face is embedded whole");
        let gid = source.gid;
        let shown = format!("<{gid:04X}>");
        let page = whole.get_pages().into_values().next().unwrap();
        let content =
            String::from_utf8_lossy(&whole.get_page_content(page)).into_owned();
        assert!(
            content.contains(&shown),
            "glyph {gid} keeps its id in {content}"
        );
    } else {
        assert!(
            programs[0].len() < font.data.len(),
            "a collection or a big face is subset"
        );
    }
}

/// Every filled path of `ops`, as its rings in sheet millimetres.
fn filled_paths(ops: &[Op]) -> Vec<Vec<Vec<[f32; 2]>>> {
    ops.iter()
        .filter_map(|op| match op {
            Op::DrawPolygon { polygon } if polygon.mode == PaintMode::Fill => Some(
                polygon
                    .rings
                    .iter()
                    .map(|ring| {
                        let mm = |v: Pt| (v.0 / MM_TO_PT * 1e3).round() / 1e3;
                        ring.points.iter().map(|p| [mm(p.p.x), mm(p.p.y)]).collect()
                    })
                    .collect(),
            ),
            _ => None,
        })
        .collect()
}

/// Two triangles filled one by one leave a hairline of paper along the
/// edge between them; one path round both has no edge there.
#[test]
fn a_fill_of_triangles_is_one_path_round_them() {
    let mut wire = WireModel {
        color: [1.0, 0.0, 0.0, 1.0],
        ..WireModel::default()
    };
    wire.fill_tris = vec![
        [0.0, 0.0, 0.0],
        [20.0, 0.0, 0.0],
        [20.0, 20.0, 0.0],
        // The other half, given the other way round.
        [0.0, 0.0, 0.0],
        [0.0, 20.0, 0.0],
        [20.0, 20.0, 0.0],
    ];
    let mut ops = Vec::new();
    let options = PdfPlotOptions::default();
    let mut shadings = GradientShadings::default();
    let sheet = Sheet { ox: 5.0, ..Sheet::plain(1.0, options) };
    emit_wire_fills(&mut ops, &mut shadings, &[wire], 0.0, sheet);
    let paths = filled_paths(&ops);
    assert_eq!(paths.len(), 1, "{paths:?}");
    assert_eq!(paths[0].len(), 1, "{paths:?}");
    let mut corners = paths[0][0].clone();
    corners.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(corners, [[5.0, 0.0], [5.0, 20.0], [25.0, 0.0], [25.0, 20.0]]);
}

#[test]
fn light_truecolor_wire_fill_and_text_preserve_rgb() {
    let pale_teal = [0.90_f32, 0.95, 0.94, 1.0];
    let mut fill_wire = WireModel {
        aci: 0, // explicit TrueColor
        color: pale_teal,
        ..WireModel::default()
    };
    fill_wire.fill_tris = vec![[0.0, 0.0, 0.0], [20.0, 0.0, 0.0], [20.0, 20.0, 0.0]];
    fill_wire.geom = std::sync::Arc::new(crate::scene::WireGeom {
        extras: crate::scene::model::wire_model::WireExtras {
            searchable_text: vec![crate::scene::model::wire_model::SearchableTextRun {
                text: "TINT".to_string(),
                origin: [5.0, 5.0, 0.0],
                height: 3.0,
                rotation: 0.0,
                color: pale_teal,
                bold: false,
                font: "Helvetica".to_string(),
                adv_width: 10.0,
                ..Default::default()
            }],
            ..Default::default()
        }
        .into_optional(),
        ..Default::default()
    });
    let pages = [test_page(vec![PlotWire {
        wire: fill_wire,
        draw_depth: 0.0,
    }])];
    let bytes = render_pdf_bytes(&pages, None).unwrap();
    let stream = pdf_stream_text(&bytes);
    assert!(
        !stream.contains("0 0 0 rg"),
        "light TrueColor WireFill/Text must not invert to black: {stream}"
    );
    assert!(
        stream.contains("0.9 0.95 0.94 rg"),
        "light TrueColor WireFill/Text should preserve its RGB color: {stream}"
    );
}
