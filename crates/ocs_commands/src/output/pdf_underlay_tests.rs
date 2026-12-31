use lopdf::{Dictionary, Document, Object, ObjectId};

use crate::output::pdf_export::render_pdf_bytes;
use crate::output::plot::{PlotContent, PlotImage, PlotOptions, PlotPage};
use crate::scene::model::image_model::{ImageModel, ImageQuadVertex};
use crate::scene::UnderlayPage;

/// A PDF from the bodies of its objects, the catalog first; registered under
/// `name`, which is returned.
fn source(name: &str, bodies: &[&str]) -> String {
    let mut bytes = b"%PDF-1.5\n".to_vec();
    let mut offsets = Vec::new();
    for body in bodies {
        offsets.push(bytes.len());
        bytes.extend(format!("{} 0 obj\n{body}\nendobj\n", offsets.len()).bytes());
    }
    let xref = bytes.len();
    bytes.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).bytes());
    for offset in &offsets {
        bytes.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    bytes.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            offsets.len() + 1
        )
        .bytes(),
    );
    let path = format!("memory://{name}.pdf");
    crate::scene::model::pdf_raster::register_source(&path, std::sync::Arc::new(bytes));
    path
}

fn stream(content: &str) -> String {
    format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len())
}

/// The first page of `path` as an underlay 100 mm wide and 50 mm high, its
/// lower-left corner at (20, 30) on the sheet, with a one-pixel raster.
fn underlay(path: &str) -> PlotImage {
    let corners = [[20.0, 30.0], [120.0, 30.0], [120.0, 80.0], [20.0, 80.0]]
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
            file_path: path.to_string(),
            pixels: std::sync::Arc::new(vec![200, 0, 0, 255]),
            width: 1,
            height: 1,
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
            pixelated: false,
            use_alpha: true,
            cuts: Vec::new(),
            turned_cuts: Vec::new(),
            atlas: None,
        },
        clips: Vec::new(),
        raster_fade: 0,
        region_adjustments: None,
        underlay_page: Some(UnderlayPage {
            source: path.to_string(),
            page: 0,
            white_clear: false,
        }),
    }
}

fn sheet(images: Vec<PlotImage>, options: PlotOptions) -> PlotPage {
    PlotPage {
        content: PlotContent {
            images,
            ..Default::default()
        },
        paper_w: 210.0,
        paper_h: 148.0,
        offset_x: 0.0,
        offset_y: 0.0,
        rotation_deg: 0,
        content_rotation: 0.0,
        scale: 1.0,
        clip: None,
        options,
        plot_style: None,
        geopdf: None,
        stamp: None,
    }
}

fn plotted(pages: &[PlotPage]) -> Document {
    Document::load_mem(&render_pdf_bytes(pages, None).expect("the sheet plots"))
        .expect("the plot reads back")
}

/// The external objects a page can draw: name, id.
fn drawn(doc: &Document, page: u32) -> Vec<(String, ObjectId)> {
    let page = doc.get_dictionary(doc.get_pages()[&page]).unwrap();
    let dict = |object: &Object| -> Dictionary {
        doc.dereference(object).unwrap().1.as_dict().unwrap().clone()
    };
    let resources = dict(page.get(b"Resources").unwrap());
    let Ok(objects) = resources.get(b"XObject") else {
        return Vec::new();
    };
    dict(objects)
        .iter()
        .map(|(name, id)| {
            (
                String::from_utf8_lossy(name).into_owned(),
                id.as_reference().unwrap(),
            )
        })
        .collect()
}

/// The page's only form, and its content.
fn form(doc: &Document) -> (Dictionary, String) {
    let objects = drawn(doc, 1);
    assert_eq!(objects.len(), 1, "one object, the page: {objects:?}");
    let stream = doc.get_object(objects[0].1).unwrap().as_stream().unwrap();
    assert_eq!(stream.dict.get(b"Subtype").unwrap().as_name().unwrap(), b"Form");
    let content = stream.decompressed_content().unwrap();
    (
        stream.dict.clone(),
        String::from_utf8(content).unwrap(),
    )
}

fn numbers(dict: &Dictionary, key: &[u8]) -> Vec<f32> {
    let list = dict.get(key).unwrap().as_array().unwrap();
    list.iter().map(|n| n.as_float().unwrap()).collect()
}

/// Where the sheet puts the point (x, y) of the form's page, millimetres.
fn on_sheet(doc: &Document, form: &Dictionary, [x, y]: [f32; 2]) -> [f32; 2] {
    let page = doc.get_pages()[&1];
    let content = lopdf::content::Content::decode(&doc.get_page_content(page)).unwrap();
    let mut matrices = vec![numbers(form, b"Matrix")];
    let draw = content
        .operations
        .iter()
        .position(|op| op.operator == "Do")
        .expect("the page draws the form");
    // The placement is the last matrix set before the form is drawn.
    let placed = content.operations[..draw]
        .iter()
        .rfind(|op| op.operator == "cm")
        .expect("the form is placed");
    matrices.push(placed.operands.iter().map(|n| n.as_float().unwrap()).collect());
    let mut point = [x, y];
    for m in matrices {
        point = [
            m[0] * point[0] + m[2] * point[1] + m[4],
            m[1] * point[0] + m[3] * point[1] + m[5],
        ];
    }
    point.map(|value| value * 25.4 / 72.0)
}

fn near(a: [f32; 2], b: [f32; 2]) -> bool {
    (0..2).all(|i| (a[i] - b[i]).abs() < 0.01)
}

/// An underlay's page is plotted as its own lines and text, not as a picture.
#[test]
fn an_underlay_page_keeps_its_lines_and_text() {
    let path = source(
        "ul-text",
        &[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 200 100] \
             /Resources << /Font << /F1 6 0 R >> >> >>",
            "<< /Type /Page /Parent 2 0 R /Contents [4 0 R 5 0 R] >>",
            &stream("0 0 m 200 100 l S BT /F1 12 Tf"),
            &stream("(Plan) Tj ET"),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        ],
    );
    let doc = plotted(&[sheet(vec![underlay(&path)], PlotOptions::default())]);
    let (form, content) = form(&doc);
    assert_eq!(content, "0 0 m 200 100 l S BT /F1 12 Tf\n(Plan) Tj ET\n");
    assert_eq!(numbers(&form, b"BBox"), [0.0, 0.0, 200.0, 100.0]);
    assert!(near(on_sheet(&doc, &form, [0.0, 0.0]), [20.0, 30.0]));
    assert!(near(on_sheet(&doc, &form, [200.0, 100.0]), [120.0, 80.0]));

    // The font came along.
    let fonts = form.get(b"Resources").unwrap().as_dict().unwrap();
    let fonts = fonts.get(b"Font").unwrap().as_dict().unwrap();
    let font = doc
        .get_dictionary(fonts.get(b"F1").unwrap().as_reference().unwrap())
        .unwrap();
    assert_eq!(font.get(b"BaseFont").unwrap().as_name().unwrap(), b"Helvetica");
}

/// A page shown turned and cropped lies on the sheet the way it is shown.
#[test]
fn a_turned_and_cropped_underlay_page_lies_as_it_is_shown() {
    // A clockwise quarter turn: the lower-left corner of the page is its
    // upper-left corner when shown.
    for (angle, lower_left, upper_right) in [
        (90, [110.0, 20.0], [10.0, 220.0]),
        (-90, [10.0, 220.0], [110.0, 20.0]),
        (180, [110.0, 220.0], [10.0, 20.0]),
    ] {
        let page = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 300] /CropBox [10 20 110 220] \
             /Rotate {angle} /Contents 4 0 R >>"
        );
        let path = source(
            &format!("ul-turned{angle}"),
            &[
                "<< /Type /Catalog /Pages 2 0 R >>",
                "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
                &page,
                &stream("0 0 m 200 100 l S"),
            ],
        );
        let doc = plotted(&[sheet(vec![underlay(&path)], PlotOptions::default())]);
        let (form, _) = form(&doc);
        assert_eq!(numbers(&form, b"BBox"), [10.0, 20.0, 110.0, 220.0]);
        let at = on_sheet(&doc, &form, lower_left);
        assert!(near(at, [20.0, 30.0]), "{angle}: {at:?}");
        let at = on_sheet(&doc, &form, upper_right);
        assert!(near(at, [120.0, 80.0]), "{angle}: {at:?}");
    }
}

/// Two sheets with the page share one copy of it, and nothing of the
/// source's page tree comes along.
#[test]
fn sheets_share_the_underlay_page() {
    let path = source(
        "ul-shared",
        &[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R \
             /Resources << /XObject << /X 5 0 R >> >> >>",
            &stream("/X Do"),
            // A form that names the page it came from.
            "<< /Type /XObject /Subtype /Form /BBox [0 0 9 9] /StructParent 3 /Pg 3 0 R \
             /Length 11 >>\nstream\n0 0 5 5 re f\nendstream",
        ],
    );
    let one = || sheet(vec![underlay(&path)], PlotOptions::default());
    let doc = plotted(&[one(), one()]);
    assert_eq!(doc.get_pages().len(), 2);
    let (first, second) = (drawn(&doc, 1), drawn(&doc, 2));
    assert_eq!(first.len(), 1);
    assert_eq!(first, second);
    let pages = doc.objects.values().filter(|object| {
        object
            .as_dict()
            .is_ok_and(|dict| dict.has_type(b"Page"))
    });
    assert_eq!(pages.count(), 2, "the source's page is not copied");
}

/// A layer the underlay hides stays hidden, and a flat plot, which has no
/// layers, takes the raster.
#[test]
fn an_underlay_layer_that_is_off_stays_off() {
    let path = source(
        "ul-layers",
        &[
            "<< /Type /Catalog /Pages 2 0 R /OCProperties << /OCGs [5 0 R 6 0 R] \
             /D << /OFF [6 0 R] >> >> >>",
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R \
             /Resources << /Properties << /A 5 0 R /B 6 0 R >> >> >>",
            &stream("/OC /A BDC 0 0 m 9 9 l S EMC /OC /B BDC 0 9 m 9 0 l S EMC"),
            "<< /Type /OCG /Name (Walls) >>",
            "<< /Type /OCG /Name (Notes) >>",
        ],
    );
    let doc = plotted(&[sheet(vec![underlay(&path)], PlotOptions::default())]);
    form(&doc);
    let properties = doc.catalog().unwrap().get(b"OCProperties").unwrap();
    let properties = properties.as_dict().unwrap();
    let names = |object: &Object| -> Vec<Vec<u8>> {
        let list = object.as_array().unwrap().iter();
        list.map(|id| {
            let layer = doc.get_dictionary(id.as_reference().unwrap()).unwrap();
            layer.get(b"Name").unwrap().as_str().unwrap().to_vec()
        })
        .collect()
    };
    let config = properties.get(b"D").unwrap().as_dict().unwrap();
    assert_eq!(names(config.get(b"OFF").unwrap()), [b"Notes".to_vec()]);
    let all = names(properties.get(b"OCGs").unwrap());
    assert!(all.contains(&b"Walls".to_vec()) && all.contains(&b"Notes".to_vec()));

    let flat = PlotOptions {
        pdf_layers: false,
        ..Default::default()
    };
    let doc = plotted(&[sheet(vec![underlay(&path)], flat)]);
    assert!(is_picture(&doc), "a flat plot has no layers to hide");
}

fn is_picture(doc: &Document) -> bool {
    let objects = drawn(doc, 1);
    objects.len() == 1 && {
        let stream = doc.get_object(objects[0].1).unwrap().as_stream().unwrap();
        stream.dict.get(b"Subtype").unwrap().as_name().unwrap() == b"Image"
    }
}

/// A page that does not come over whole stays the raster it was: a missing
/// object, content that does not decode.
#[test]
fn an_underlay_page_that_does_not_read_stays_a_picture() {
    let catalog = "<< /Type /Catalog /Pages 2 0 R >>";
    let pages = "<< /Type /Pages /Kids [3 0 R] /Count 1 >>";
    let page = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R \
                /Resources << /Font << /F1 5 0 R >> >> >>";
    let font = "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>";
    let lines = stream("0 0 m 9 9 l S");
    let unknown = "<< /Length 3 /Filter /NoSuchFilter >>\nstream\nabc\nendstream";
    let whole = source("ul-whole", &[catalog, pages, page, &lines, font]);
    let missing = source("ul-missing", &[catalog, pages, page, &lines]);
    let undecoded = source("ul-undecoded", &[catalog, pages, page, unknown, font]);
    let plot = |path: &str| plotted(&[sheet(vec![underlay(path)], PlotOptions::default())]);
    assert!(!is_picture(&plot(&whole)));
    assert!(is_picture(&plot(&missing)));
    assert!(is_picture(&plot(&undecoded)));
}

/// An underlay adjusted for the paper lets what is under it show through its
/// white: the page multiplies as one group.
#[test]
fn a_clear_underlay_page_multiplies() {
    let path = source(
        "ul-clear",
        &[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R >>",
            &stream("1 g 0 0 200 100 re f"),
        ],
    );
    let mut image = underlay(&path);
    image.underlay_page.as_mut().unwrap().white_clear = true;
    let doc = plotted(&[sheet(vec![image], PlotOptions::default())]);
    let (form, _) = form(&doc);
    let group = form.get(b"Group").unwrap().as_dict().unwrap();
    assert_eq!(group.get(b"S").unwrap().as_name().unwrap(), b"Transparency");
    let blended = doc.objects.values().any(|object| {
        let states = |dict: &Dictionary| {
            dict.get(b"BM")
                .is_ok_and(|mode| format!("{mode:?}").contains("Multiply"))
        };
        object.as_dict().is_ok_and(|dict| {
            states(dict)
                || dict
                    .iter()
                    .any(|(_, value)| value.as_dict().is_ok_and(states))
        })
    });
    assert!(blended, "a graphics state multiplies");
}

/// The fade of an underlay shows whether or not the plot has transparency.
#[test]
fn a_faded_underlay_page_is_drawn_pale() {
    let path = source(
        "ul-faded",
        &[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R >>",
            &stream("0 0 m 200 100 l S"),
        ],
    );
    let mut image = underlay(&path);
    let opacities = |image: PlotImage| -> Vec<f32> {
        let doc = plotted(&[sheet(vec![image], PlotOptions::default())]);
        form(&doc);
        let mut found = Vec::new();
        let mut read = |dict: &Dictionary| {
            found.extend(dict.get(b"ca").ok().and_then(|value| value.as_float().ok()));
        };
        for object in doc.objects.values() {
            let Ok(dict) = object.as_dict() else {
                continue;
            };
            read(dict);
            for (_, value) in dict.iter() {
                if let Ok(inner) = value.as_dict() {
                    read(inner);
                }
            }
        }
        found
    };
    assert_eq!(opacities(image.clone()), Vec::<f32>::new());
    image.raster_fade = 60;
    let pale = opacities(image);
    assert!(pale.iter().any(|value| (value - 0.4).abs() < 1e-3), "{pale:?}");
}
