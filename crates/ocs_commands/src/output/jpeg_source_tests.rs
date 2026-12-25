use std::sync::Arc;

use lopdf::{Document, Object, Stream};

use super::plain_jpeg;
use crate::output::pdf_export::render_pdf_bytes;
use crate::output::plot::{PlotContent, PlotImage, PlotOptions, PlotPage, PlotQuality};
use crate::scene::model::image_model::{ImageModel, ImageQuadVertex};

const SIDE: u32 = 160;

/// A photograph-like JPEG file: many colours over smooth shades.
fn photo(gray: bool) -> Vec<u8> {
    let mut rgb = Vec::new();
    for y in 0..SIDE {
        for x in 0..SIDE {
            let grain = (x * 7919 + y * 104_729) % 23;
            rgb.extend([x + grain, y + grain, (x + y) / 2 + grain].map(|c| c.min(255) as u8));
        }
    }
    let picture = image::RgbImage::from_raw(SIDE, SIDE, rgb).unwrap();
    let mut file = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 97);
    if gray {
        encoder.encode_image(&image::DynamicImage::from(picture).into_luma8())
    } else {
        encoder.encode_image(&picture)
    }
    .unwrap();
    file
}

/// `file` with the segment `marker` holding `body` after its start mark.
fn with_segment(file: &[u8], marker: u8, body: &[u8]) -> Vec<u8> {
    let mut out = file[..2].to_vec();
    out.extend([0xff, marker]);
    out.extend((body.len() as u16 + 2).to_be_bytes());
    out.extend(body);
    out.extend(&file[2..]);
    out
}

/// The image `file`, registered under `name`, as it plots on 100 x 100 mm.
fn placed(name: &str, file: &[u8]) -> PlotImage {
    let path = format!("memory://jpeg-source/{name}");
    ocs_model::media::image_source::register_source(&path, Arc::new(file.to_vec()));
    let decoded = image::load_from_memory(file).unwrap().into_rgba8();
    let corners = [[20.0, 30.0], [120.0, 30.0], [120.0, 130.0], [20.0, 130.0]]
        .map(|[x, y]: [f32; 2]| [x, y, 0.0]);
    let vertex = |corner: usize, uv| ImageQuadVertex {
        pos: corners[corner],
        uv,
        pos_low: [0.0; 3],
    };
    PlotImage {
        image: ImageModel {
            render_instance: None,
            entity: None,
            file_path: path,
            width: decoded.width(),
            height: decoded.height(),
            pixels: Arc::new(decoded.into_raw()),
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
            use_alpha: false,
            atlas: None,
        },
        clips: Vec::new(),
        raster_fade: 0,
        region_adjustments: None,
        underlay_page: None,
    }
}

/// The one image stream of the PDF `image` plots to.
fn plotted(image: PlotImage, options: PlotOptions) -> Stream {
    let page = PlotPage {
        content: PlotContent {
            images: vec![image],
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
        options,
        plot_style: None,
        geopdf: None,
    };
    let pdf = render_pdf_bytes(&[page], None).unwrap();
    let doc = Document::load_mem(&pdf).unwrap();
    let mut images = doc.objects.values().filter_map(|object| {
        let stream = object.as_stream().ok()?;
        let subtype = stream.dict.get(b"Subtype").and_then(Object::as_name);
        subtype
            .is_ok_and(|name| name == b"Image")
            .then(|| stream.clone())
    });
    let image = images.next().expect("the page has an image");
    assert!(images.next().is_none(), "one image, no mask");
    image
}

fn name<'a>(stream: &'a Stream, key: &[u8]) -> &'a [u8] {
    stream.dict.get(key).and_then(Object::as_name).unwrap()
}

#[test]
fn a_jpeg_image_plots_with_the_data_of_its_file() {
    for (gray, space) in [(false, &b"DeviceRGB"[..]), (true, b"DeviceGray")] {
        let file = photo(gray);
        let image = plotted(
            placed(&format!("as-is-{gray}.jpg"), &file),
            PlotOptions::default(),
        );
        assert_eq!(name(&image, b"Filter"), b"DCTDecode");
        assert_eq!(name(&image, b"ColorSpace"), space);
        assert!(image.content == file, "the file's data, not a new encoding");
    }
}

#[test]
fn a_changed_jpeg_image_plots_as_it_is_shown() {
    let file = photo(false);
    let own = |image: PlotImage, options: PlotOptions| plotted(image, options).content == file;

    let mut brighter = placed("brighter.jpg", &file);
    let pixels = Arc::make_mut(&mut brighter.image.pixels);
    pixels.iter_mut().for_each(|c| *c = c.saturating_add(40));
    assert!(!own(brighter, PlotOptions::default()));

    let mut faded = placed("faded.jpg", &file);
    faded.raster_fade = 50;
    let opaque = PlotOptions {
        transparency: false,
        ..Default::default()
    };
    assert!(!own(faded, opaque));

    let low = PlotOptions {
        quality: PlotQuality::Low,
        ..Default::default()
    };
    assert!(!own(placed("low.jpg", &file), low));

    let reduced = PlotOptions {
        raster_dpi: Some(20),
        ..Default::default()
    };
    assert!(!own(placed("reduced.jpg", &file), reduced));
}

#[test]
fn the_metadata_of_a_jpeg_file_stays_out() {
    let file = photo(false);
    let mut tagged = with_segment(&file, 0xe1, b"Exif\0\0taken at 45.0 N");
    tagged = with_segment(&tagged, 0xfe, b"a comment");
    tagged.extend(b"a second picture\xff\xd9");
    let (plain, gray) = plain_jpeg(&tagged, SIDE, SIDE).unwrap();
    assert!(!gray);
    assert!(plain == file);
}

#[test]
fn a_jpeg_file_a_viewer_could_read_otherwise_is_not_used() {
    let file = photo(false);
    assert!(plain_jpeg(&file, SIDE, SIDE).is_some());
    assert!(plain_jpeg(&file, SIDE, SIDE + 1).is_none());
    assert!(plain_jpeg(&file[..file.len() / 2], SIDE, SIDE).is_none());
    // An Adobe segment: YCbCr is what a reader takes anyway, RGB is not.
    let adobe = |transform| {
        let mut body = b"Adobe\0\x64\0\0\0\0".to_vec();
        body.push(transform);
        with_segment(&file, 0xee, &body)
    };
    assert!(plain_jpeg(&adobe(1), SIDE, SIDE).is_some_and(|(plain, _)| plain == file));
    assert!(plain_jpeg(&adobe(0), SIDE, SIDE).is_none());
}
