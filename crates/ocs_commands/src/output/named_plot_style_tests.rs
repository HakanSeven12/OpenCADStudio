//! A named plot style table (STB) gives each object the style it names: the
//! colour, the lineweight, the line ends and joins and the fill, in every
//! plot format.

use super::plot::{PlotContent, PlotOptions, PlotPage, PlotWire};
use crate::io::plot_style::{PlotStyleEntry, PlotStyleTable};
use crate::scene::model::hatch_model::{HatchModel, HatchPattern};
use crate::scene::model::underlay_vector::dwf as reader;
use crate::scene::WireModel;
use document::Handle;

/// `Normal` is green and 0.25 mm with round ends; `Heavy` blue and 1 mm with
/// square-cut ends, mitred corners and a hatched fill.
fn table() -> PlotStyleTable {
    let mut table = PlotStyleTable::identity("Named.stb");
    table.is_stb = true;
    let weight = |mm: f32| {
        1 + table
            .lineweights
            .iter()
            .position(|&known| (known - mm).abs() < 1.0e-4)
            .unwrap() as u8
    };
    let (light, heavy) = (weight(0.25), weight(1.0));
    let mut entry = |name: &str, color, lineweight, ends: [u8; 2], fill_style| {
        let mut entry = PlotStyleEntry {
            name: name.into(),
            color: Some(color),
            color_policy: 0,
            screening: 100,
            lineweight,
            ..PlotStyleEntry::default()
        };
        [entry.end_style, entry.join_style] = ends;
        entry.fill_style = fill_style;
        table.named_entries.insert(name.into(), entry);
    };
    entry("Normal", [0, 255, 0], light, [2, 2], 73);
    entry("Heavy", [0, 0, 255], heavy, [0, 0], 66);
    table
}

/// A red line of a true colour (no index) and a red solid fill, both on
/// `style`; `None` leaves them without a style name.
fn page(style: Option<&str>) -> PlotPage {
    let mut wire = WireModel::solid(
        // A wire is named by the handle of its object, in decimal.
        0x10.to_string(),
        vec![[10.0, 10.0, 0.0], [60.0, 10.0, 0.0]],
        [1.0, 0.0, 0.0, 1.0],
        false,
    );
    wire.aci = 0;
    let mut content = PlotContent {
        wires: std::sync::Arc::new(vec![PlotWire {
            wire,
            draw_depth: 0.5,
        }]),
        hatches: vec![HatchModel {
            entity: Some(Handle::new(0x11)),
            ..fill()
        }],
        ..Default::default()
    };
    for handle in [0x10, 0x11] {
        if let Some(style) = style {
            content
                .entity_plot_styles
                .insert((Handle::new(handle), None), style.into());
        }
    }
    PlotPage {
        content,
        paper_w: 210.0,
        paper_h: 297.0,
        offset_x: 0.0,
        offset_y: 0.0,
        rotation_deg: 0,
        content_rotation: 0.0,
        scale: 1.0,
        clip: None,
        options: PlotOptions::default(),
        plot_style: Some(table()),
        geopdf: None,
        stamp: None,
    }
}

fn fill() -> HatchModel {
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
        pattern: HatchPattern::Solid,
        name: "SOLID".into(),
        color: [1.0, 0.0, 0.0, 1.0],
        aci: 0,
        line_weight_px: 1.0,
        angle_offset: 0.0,
        scale: 1.0,
        draw_depth: 0.1,
    }
}

fn pdf(style: Option<&str>) -> String {
    let bytes = super::pdf_export::render_pdf_bytes(&[page(style)], None).unwrap();
    super::pdf_export::pdf_stream_text(&bytes)
}

fn has(text: &str, operator: &str) -> bool {
    let words: Vec<_> = text.split_whitespace().collect();
    let wanted: Vec<_> = operator.split_whitespace().collect();
    words.windows(wanted.len()).any(|found| found == wanted)
}

#[test]
fn a_pdf_line_takes_the_ends_and_joins_of_its_named_style() {
    let heavy = pdf(Some("Heavy"));
    assert!(has(&heavy, "0 J") && has(&heavy, "0 j"), "{heavy}");
    let normal = pdf(Some("Normal"));
    assert!(has(&normal, "1 J") && has(&normal, "1 j"), "{normal}");
}

#[test]
fn a_pdf_fill_takes_the_fill_of_its_named_style() {
    let strokes = |text: &str| text.split_whitespace().filter(|word| *word == "l").count();
    let (heavy, normal) = (pdf(Some("Heavy")), pdf(Some("Normal")));
    assert!(
        strokes(&heavy) > strokes(&normal) + 5,
        "a crosshatch of lines, not an area: {heavy}"
    );
}

#[test]
fn an_svg_takes_the_named_style_of_each_object() {
    let svg = |style| super::svg_export::build_svg(&page(style), None).unwrap();
    let heavy = svg(Some("Heavy"));
    assert!(heavy.contains("#0000ff") && !heavy.contains("#ff0000"), "{heavy}");
    assert!(heavy.contains("stroke-width=\"1\""), "{heavy}");
    assert!(heavy.contains("stroke-linecap=\"butt\""), "{heavy}");
    for style in [None, Some("Normal"), Some("Unknown")] {
        let plain = svg(style);
        assert!(plain.contains("#00ff00") && !plain.contains("#ff0000"), "{style:?}: {plain}");
        assert!(plain.contains("stroke-width=\"0.25\""), "{style:?}: {plain}");
    }
}

#[test]
fn a_dwf_takes_the_named_style_of_each_object() {
    let sheet = |style| {
        let page = page(style);
        let sheets = [super::dwf_export::DwfSheet {
            name: "Model",
            page: &page,
        }];
        let bytes = super::dwf_export::build_dwf(&sheets, None).unwrap();
        reader::sheet(&bytes, "Model").unwrap()
    };
    for (style, rgb, mm) in [
        (Some("Heavy"), [0, 0, 255], 1.0),
        (Some("Normal"), [0, 255, 0], 0.25),
        (None, [0, 255, 0], 0.25),
    ] {
        let sheet = sheet(style);
        let stroke = sheet.paths.iter().find_map(|path| path.stroke).unwrap();
        assert_eq!(stroke.0, rgb, "{style:?}");
        assert!((stroke.1 - mm).abs() < 0.03, "{style:?}: {}", stroke.1);
        assert!(
            sheet.paths.iter().filter_map(|path| path.fill).all(|fill| fill != [255, 0, 0]),
            "{style:?}: the fill too"
        );
    }
}
