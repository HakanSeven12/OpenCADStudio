use super::*;
use crate::output::plot::{PlotContent, PlotWire};
use crate::scene::model::hatch_model::GradientKind;

fn page_with(content: crate::output::plot::PlotContent, w: f64, h: f64) -> PlotPage {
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

#[test]
fn an_svg_export_removes_the_temporary_file_of_a_stopped_export() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("plan.svg");
    let stopped = crate::io::stopped_save_temp(&path).unwrap();

    export_svg(&page_with(Default::default(), 210.0, 297.0), &path).unwrap();

    assert!(path.exists());
    assert!(!stopped.exists());
}

#[test]
fn empty_page_builds_a_valid_svg_shell() {
    let page = page_with(Default::default(), 210.0, 297.0);
    let svg = build_svg(&page, None).expect("builds");
    assert!(svg.starts_with("<?xml"), "{svg}");
    assert!(svg.contains("viewBox=\"0 0 210 297\""), "{svg}");
    assert!(svg.contains("width=\"210mm\""), "{svg}");
    assert!(svg.contains("<rect"), "{svg}");
    assert!(svg.trim_end().ends_with("</svg>"), "{svg}");
}

#[test]
fn svg_font_family_omits_resolved_shx_metadata() {
    let font =
        crate::scene::text::font_face::Face::with_code_page("cs_ENGINEERING.shx", "ANSI_1250");
    let paired = crate::scene::text::font_face::Face::with_big_font(&font, "chineset.shx");
    assert_eq!(svg_font_family(&font), "cs_ENGINEERING.shx, sans-serif");
    assert_eq!(svg_font_family(&paired), "cs_ENGINEERING.shx, sans-serif");
}

/// See-through objects keep their colour and carry the transparency once,
/// as the element's opacity: a paler colour as well would fade them twice.
#[test]
fn transparency_is_the_opacity_and_not_a_paler_colour() {
    let wire = WireModel {
        color: [1.0, 0.0, 0.0, 0.4],
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: vec![[0.0, 0.0, 0.0], [20.0, 0.0, 0.0]].into(),
            extras: crate::scene::model::wire_model::WireExtras {
                fill_tris: vec![[0.0, 0.0, 0.0], [20.0, 0.0, 0.0], [20.0, 20.0, 0.0]],
                ..Default::default()
            }
            .into_optional(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let map = PageMap {
        paper_w: 100.0,
        paper_h: 100.0,
        scale: 1.0,
        rotation_deg: 0,
    };
    let options = PlotOptions {
        transparency: true,
        ..Default::default()
    };
    let mut line = String::new();
    emit_wire(&mut line, &wire, 0.0, 0.0, None, options, &map, None);
    assert!(line.contains("stroke=\"#ff0000\""), "{line}");
    assert_eq!(line.matches("opacity=\"0.4\"").count(), 1, "{line}");
    let mut fill = String::new();
    emit_wire_fills(&mut fill, &wire, 0.0, 0.0, None, options, &map);
    assert!(fill.contains("fill=\"#ff0000\""), "{fill}");
    assert_eq!(fill.matches("opacity=\"0.4\"").count(), 1, "{fill}");
}

#[test]
fn a_wide_polyline_keeps_its_corners_and_its_taper() {
    let draw = |widths: Vec<f32>| {
        let gap = [f32::NAN; 3];
        let [a, b, c] = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]];
        let wire = WireModel {
            color: [1.0, 0.0, 0.0, 1.0],
            world_width: 2.0,
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![a, b, gap, b, c, gap, c, a].into(),
                extras: crate::scene::model::wire_model::WireExtras {
                    taper_widths: widths,
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let map = PageMap {
            paper_w: 100.0,
            paper_h: 100.0,
            scale: 1.0,
            rotation_deg: 0,
        };
        let mut out = String::new();
        emit_wire(&mut out, &wire, 0.0, 0.0, None, PlotOptions::default(), &map, None);
        out
    };
    // One closed path with mitred corners and square ends.
    let band = draw(Vec::new());
    assert_eq!(band.matches("M ").count(), 1, "{band}");
    assert!(band.contains("Z\""), "{band}");
    assert!(band.contains("stroke-linejoin=\"miter\""), "{band}");
    assert!(band.contains("stroke-linecap=\"butt\""), "{band}");
    // Each tapered segment is a filled area, not a stroke of one width.
    let taper = draw(vec![0.0, 2.0, 0.0, 2.0, 2.0, 0.0, 2.0, 0.0]);
    assert_eq!(taper.matches("Z").count(), 3, "{taper}");
    assert!(taper.contains("stroke=\"none\""), "{taper}");
}

#[test]
fn y_flip_puts_bottom_left_geometry_at_the_svg_bottom() {
    // A wire point at paper y=0 (sheet bottom) must land at y=paper_h in SVG.
    let map = PageMap {
        paper_w: 210.0,
        paper_h: 297.0,
        scale: 1.0,
        rotation_deg: 0,
    };
    assert_eq!(map.apply(10.0, 0.0), (10.0, 297.0));
    assert_eq!(map.apply(0.0, 297.0), (0.0, 0.0));
}

#[test]
fn wires_land_in_data_layer_groups_when_the_option_is_on() {
    let content = PlotContent {
        wires: std::sync::Arc::new(vec![PlotWire {
            wire: WireModel::solid(
                "126".to_string(),
                vec![[10.0, 20.0, 0.0], [30.0, 40.0, 0.0]],
                [1.0, 0.0, 0.0, 1.0],
                false,
            ),
            draw_depth: 0.5,
        }]),
        entity_layers: std::collections::HashMap::from([(
            crate::scene::Scene::handle_from_wire_name("126").expect("handle parses"),
            "Parcels".to_string(),
        )]),
        ..Default::default()
    };

    // Default: no layer groups, output unchanged.
    let mut page = page_with(Default::default(), 210.0, 297.0);
    page.content = content;
    let svg = build_svg(&page, None).expect("builds");
    assert!(
        !svg.contains("data-layer"),
        "default output must carry no layer markup: {svg}"
    );

    // Opt-in: every drawn item sits in its drawing-layer group.
    page.options = PlotOptions {
        layer_attributes: true,
        pdf_layers: true,
        ..Default::default()
    };
    let svg = build_svg(&page, None).expect("builds");
    assert!(
        svg.contains("<g data-layer=\"Parcels\">"),
        "the wire must sit in its layer group: {svg}"
    );
}

#[test]
fn data_layer_groups_escape_the_layer_name() {
    let content = PlotContent {
        wires: std::sync::Arc::new(vec![PlotWire {
            wire: WireModel::solid(
                "127".to_string(),
                vec![[10.0, 20.0, 0.0], [30.0, 40.0, 0.0]],
                [1.0, 0.0, 0.0, 1.0],
                false,
            ),
            draw_depth: 0.5,
        }]),
        entity_layers: std::collections::HashMap::from([(
            crate::scene::Scene::handle_from_wire_name("127").expect("handle parses"),
            "a\"b<&c".to_string(),
        )]),
        ..Default::default()
    };
    let mut page = page_with(Default::default(), 210.0, 297.0);
    page.content = content;
    page.options = PlotOptions {
        layer_attributes: true,
        pdf_layers: true,
        ..Default::default()
    };
    let svg = build_svg(&page, None).expect("builds");
    assert!(
        svg.contains("<g data-layer=\"a&quot;b&lt;&amp;c\">"),
        "attribute escaping: {svg}"
    );
}

#[test]
fn per_occurrence_layers_override_a_shared_insert_handle() {
    let wire = |layer: &str, depth| {
        let mut wire = WireModel::solid(
            "126".to_string(),
            vec![[10.0, 20.0, 0.0], [30.0, 40.0, 0.0]],
            [1.0, 0.0, 0.0, 1.0],
            false,
        );
        wire.set_effective_layer(Some(std::sync::Arc::from(layer)));
        PlotWire {
            wire,
            draw_depth: depth,
        }
    };
    let content = PlotContent {
        wires: std::sync::Arc::new(vec![wire("FIRST", 0.4), wire("SECOND", 0.5)]),
        entity_layers: std::collections::HashMap::from([(
            crate::scene::Scene::handle_from_wire_name("126").expect("handle parses"),
            "OUTER_INSERT".to_string(),
        )]),
        ..Default::default()
    };
    let mut page = page_with(content, 210.0, 297.0);
    page.options = PlotOptions {
        layer_attributes: true,
        pdf_layers: true,
        ..Default::default()
    };
    let svg = build_svg(&page, None).expect("builds");
    assert!(svg.contains("<g data-layer=\"FIRST\">"), "{svg}");
    assert!(svg.contains("<g data-layer=\"SECOND\">"), "{svg}");
    assert!(!svg.contains("data-layer=\"OUTER_INSERT\""), "{svg}");
}

#[test]
fn hatches_land_in_layer_groups_through_their_plotted_entity() {
    // Hatch models name their fill pattern in `name` — `SOLID`, `ANSI31`,
    // … — which parses to nothing. The layer attribution must come from
    // the entity the model plots for instead.
    let mut tagged = HatchModel {
        entity: None,
        effective_layer: None,
        pattern_origin: None,
        render_instance: None,
        world_origin: [0.0, 0.0],
        boundary: std::sync::Arc::new(vec![[20.0, 20.0], [40.0, 20.0], [40.0, 40.0]]),
        boundary_wcs: None,
        fill_plane: None,
        fill_plane_boundary: None,
        boundary_exterior: None,
        boundary_sources: None,
        boundary_paths: None,
        style: document::entities::HatchStyleType::Normal,
        pattern: HatchPattern::Solid,
        name: "SOLID".into(),
        color: [1.0, 1.0, 0.0, 1.0],
        aci: 0,
        line_weight_px: 1.0,
        angle_offset: 0.0,
        scale: 1.0,
        draw_depth: 0.3,
    };
    let content_for = |hatch: HatchModel| crate::output::plot::PlotContent {
        hatches: vec![hatch],
        entity_layers: std::collections::HashMap::from([(
            crate::scene::Scene::handle_from_wire_name("128").expect("handle parses"),
            "Parcels".to_string(),
        )]),
        ..Default::default()
    };
    let mut page = page_with(Default::default(), 210.0, 297.0);
    page.options = PlotOptions {
        layer_attributes: true,
        pdf_layers: true,
        ..Default::default()
    };

    // A hatch whose entity is unknown carries no layer markup.
    page.content = content_for(tagged.clone());
    let svg = build_svg(&page, None).expect("builds");
    assert!(
        !svg.contains("data-layer=\"Parcels\""),
        "no entity set: {svg}"
    );

    // With the plotted entity recorded, the fill sits in its layer group.
    tagged.entity = Some(crate::scene::Scene::handle_from_wire_name("128").expect("handle"));
    page.content = content_for(tagged.clone());
    let svg = build_svg(&page, None).expect("builds");
    assert!(
        svg.contains("<g data-layer=\"Parcels\">"),
        "the hatch fill must sit in its layer group: {svg}"
    );

    tagged.effective_layer = Some(std::sync::Arc::from("INHERITED_PLACEMENT"));
    page.content = content_for(tagged);
    let svg = build_svg(&page, None).expect("builds");
    assert!(
        svg.contains("<g data-layer=\"INHERITED_PLACEMENT\">"),
        "placement metadata must beat the raw entity fallback: {svg}"
    );
    assert!(!svg.contains("data-layer=\"Parcels\""), "{svg}");
}

/// A page of 60 × 50 mm with a gradient from red to white over a square at
/// 30°, for colour 1.
fn gradient_page(kind: GradientKind, invert: bool) -> PlotPage {
    let hatch = HatchModel {
        entity: None,
        effective_layer: None,
        pattern_origin: None,
        render_instance: None,
        world_origin: [10.0, 10.0],
        boundary: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]].into(),
        boundary_wcs: None,
        fill_plane: None,
        fill_plane_boundary: None,
        boundary_exterior: None,
        boundary_sources: None,
        boundary_paths: None,
        style: document::entities::HatchStyleType::Normal,
        pattern: HatchPattern::Gradient {
            angle_deg: 30.0,
            color2: [1.0; 4],
            kind,
            invert,
            shift: 0.4,
            frame: None,
        },
        name: "GRADIENT".into(),
        color: [1.0, 0.0, 0.0, 1.0],
        aci: 1,
        line_weight_px: 1.0,
        angle_offset: 0.0,
        scale: 1.0,
        draw_depth: 0.3,
    };
    page_with(PlotContent { hatches: vec![hatch], ..Default::default() }, 60.0, 50.0)
}

/// Every gradient shape is drawn between its own two colours, as on the
/// screen: its white stays white and a colour-dependent table leaves it
/// alone. The page is turned and scaled, which the shades follow.
#[test]
fn a_gradient_is_drawn_in_its_shades() {
    const PIXELS_PER_MM: f64 = 10.0;
    let mut table = PlotStyleTable::identity("Grey.ctb");
    table.aci_entries[1].color = Some([90; 3]);
    for (kind, invert) in GradientKind::CHOICES {
        let mut page = gradient_page(kind, invert);
        page.rotation_deg = 90;
        page.scale = 1.5;
        let svg = build_svg(&page, Some(&table)).expect("builds");
        let native = svg.matches("Gradient id=").count();
        assert_eq!(native, usize::from(kind != GradientKind::Curved), "{svg}");

        let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).expect("reads");
        let mut picture = resvg::tiny_skia::Pixmap::new(600, 500).unwrap();
        let fit = 600.0 / tree.size().width();
        let to_pixels = resvg::tiny_skia::Transform::from_scale(fit, fit);
        resvg::render(&tree, to_pixels, &mut picture.as_mut());

        let map = PageMap { paper_w: 60.0, paper_h: 50.0, scale: 1.5, rotation_deg: 90 };
        let frame = page.content.hatches[0].gradient_box(30.0).unwrap();
        for (x, y) in (0..81).map(|k| (1.0 + 2.25 * (k % 9) as f64, 1.0 + 2.25 * (k / 9) as f64)) {
            let [u, w] = frame.along([x, y]);
            let light = (frame.mix(kind, invert, 0.4, u, w) * 255.0) as i32;
            let (px, py) = map.apply(x + 10.0, y + 10.0);
            let at = |mm: f64| (mm * PIXELS_PER_MM) as u32;
            let shown = picture.pixel(at(px), at(py)).unwrap();
            let (r, g, b) = (shown.red(), shown.green(), shown.blue());
            assert!(
                r == 255 && g == b && (g as i32 - light).abs() <= 5,
                "{kind:?} {invert} at ({x}, {y}): {:?}, not {light}",
                [r, g, b]
            );
        }
    }
}

/// Two gradients of a page have their own names, a see-through one carries
/// the transparency once, and a named plot style with a colour paints the
/// whole fill in it.
#[test]
fn gradients_keep_their_names_transparency_and_plot_style() {
    for (kind, uses) in [(GradientKind::Linear, "fill"), (GradientKind::Curved, "clip-path")] {
        let mut page = gradient_page(kind, false);
        page.content.hatches[0].color[3] = 0.4;
        page.content.hatches.push(page.content.hatches[0].clone());
        page.options.transparency = true;
        let svg = build_svg(&page, None).expect("builds");
        for name in ["gradient-0", "gradient-1"] {
            assert_eq!(svg.matches(&format!("id=\"{name}\"")).count(), 1, "{svg}");
            assert_eq!(svg.matches(&format!("{uses}=\"url(#{name})\"")).count(), 1, "{svg}");
        }
        assert_eq!(svg.matches("opacity=\"0.4\"").count(), 2, "{svg}");

        let mut table = PlotStyleTable::identity("Grey.stb");
        table.is_stb = true;
        let mut normal = table.aci_entries[1].clone();
        normal.color = Some([90; 3]);
        table.named_entries.insert("Normal".to_string(), normal);
        let svg = build_svg(&page, Some(&table)).expect("builds");
        assert!(svg.contains("fill=\"#5a5a5a\"") && !svg.contains("gradient-"), "{svg}");
    }
}

#[test]
fn non_scaling_stroke_is_opt_in_and_only_marks_stroked_paths() {
    use crate::scene::model::hatch_model::PatFamily;

    let line = WireModel::solid(
        "L1".to_string(),
        vec![[10.0, 20.0, 0.0], [30.0, 40.0, 0.0]],
        [1.0, 0.0, 0.0, 1.0],
        false,
    );
    let mut fill = WireModel {
        color: [0.0, 0.0, 1.0, 1.0],
        ..WireModel::default()
    };
    fill.fill_tris = vec![[5.0, 5.0, 0.0], [10.0, 5.0, 0.0], [5.0, 10.0, 0.0]];
    let wires = std::sync::Arc::new(vec![
        PlotWire {
            wire: line,
            draw_depth: 0.5,
        },
        PlotWire {
            wire: fill,
            draw_depth: 0.4,
        },
    ]);
    let hatch = |pattern, color| HatchModel {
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
        name: "GENERATED".into(),
        color,
        aci: 0,
        line_weight_px: 1.0,
        angle_offset: 0.0,
        scale: 1.0,
        draw_depth: 0.3,
    };
    let hatches = vec![
        hatch(
            HatchPattern::Pattern(vec![PatFamily {
                angle_deg: 0.0,
                x0: 0.0,
                y0: 0.0,
                dx: 0.0,
                dy: 5.0,
                dashes: Vec::new(),
            }]),
            [0.0, 1.0, 0.0, 1.0],
        ),
        hatch(HatchPattern::Solid, [1.0, 1.0, 0.0, 1.0]),
    ];
    let render = |enabled| {
        let content = crate::output::plot::PlotContent {
            wires: wires.clone(),
            hatches: hatches.clone(),
            ..Default::default()
        };
        let mut page = page_with(content, 210.0, 297.0);
        page.options.non_scaling_stroke = enabled;
        build_svg(&page, None).expect("SVG")
    };
    assert!(!render(false).contains("vector-effect"));
    let svg = render(true);
    let stroked = svg
        .lines()
        .find(|line| line.contains("stroke=\"#ff0000\""))
        .expect("stroked line");
    assert!(stroked.contains("vector-effect=\"non-scaling-stroke\""));
    let filled = svg
        .lines()
        .find(|line| line.contains("fill=\"#0000ff\""))
        .expect("filled triangle");
    assert!(!filled.contains("vector-effect"));
    let pattern = svg
        .lines()
        .find(|line| line.contains("stroke=\"#00ff00\""))
        .expect("pattern-hatch stroke");
    assert!(pattern.contains("vector-effect=\"non-scaling-stroke\""));
    let solid_hatch = svg
        .lines()
        .find(|line| line.contains("fill=\"#ffff00\""))
        .expect("solid hatch fill");
    assert!(!solid_hatch.contains("vector-effect"));
    assert_eq!(svg.matches("vector-effect=").count(), 2);
    roxmltree::Document::parse(&svg).expect("well-formed SVG");

    let pdf = |enabled| {
        let content = crate::output::plot::PlotContent {
            wires: wires.clone(),
            hatches: hatches.clone(),
            ..Default::default()
        };
        let mut page = page_with(content, 210.0, 297.0);
        page.options.non_scaling_stroke = enabled;
        crate::output::pdf_export::render_pdf_bytes(&[page], None).expect("PDF")
    };
    // Raw bytes and the stream-text trailer carry a per-render document ID;
    // the decoded content stream is the deterministic part and must not
    // react to this SVG-only flag.
    let stream_text = |bytes: &[u8]| {
        let text = crate::output::pdf_export::pdf_stream_text(bytes);
        text.rsplit_once("%%EOF")
            .map(|(_, content)| content.to_string())
            .unwrap_or(text)
    };
    assert_eq!(
        stream_text(&pdf(false)),
        stream_text(&pdf(true)),
        "the SVG-only flag changed the PDF content stream"
    );
}

#[test]
fn rotation_matches_the_pdf_ctm_convention() {
    // PDF 90°: x' = paper_w - s*y, y' = s*x, then SVG flips y.
    let map = PageMap {
        paper_w: 297.0,
        paper_h: 210.0,
        scale: 1.0,
        rotation_deg: 90,
    };
    let (x, y) = map.apply(0.0, 0.0);
    assert_eq!((x, y), (297.0, 210.0));
    let (x, y) = map.apply(5.0, 7.0);
    assert_eq!((x, y), (297.0 - 7.0, 210.0 - 5.0));
    let map = PageMap {
        paper_w: 210.0,
        paper_h: 297.0,
        scale: 1.0,
        rotation_deg: 180,
    };
    let (x, y) = map.apply(0.0, 0.0);
    assert_eq!((x, y), (210.0, 0.0));
}

#[test]
fn wire_points_become_a_stroked_path() {
    let wire = WireModel::solid(
        "L1".to_string(),
        vec![[10.0, 20.0, 0.0], [30.0, 40.0, 0.0]],
        [1.0, 0.0, 0.0, 1.0],
        false,
    );
    let content = crate::output::plot::PlotContent {
        wires: std::sync::Arc::new(vec![PlotWire {
            wire,
            draw_depth: 0.5,
        }]),
        ..Default::default()
    };
    let svg = build_svg(&page_with(content, 210.0, 297.0), None).expect("builds");
    // y=20 → 277, y=40 → 257 after the flip.
    assert!(svg.contains("M 10 277 L 30 257"), "{svg}");
    assert!(svg.contains("stroke=\"#ff0000\""), "{svg}");
}

#[test]
fn a_dashed_line_ends_on_dashes_like_on_the_screen() {
    let mut wire = WireModel::solid(
        "L1".to_string(),
        vec![[10.0, 20.0, 0.0], [120.0, 20.0, 0.0]],
        [1.0, 0.0, 0.0, 1.0],
        false,
    );
    let mut pattern = [0.0; 8];
    pattern[0] = 20.0;
    pattern[1] = -20.0;
    wire.set_dash_pattern(40.0, pattern);
    let content = crate::output::plot::PlotContent {
        wires: std::sync::Arc::new(vec![PlotWire {
            wire,
            draw_depth: 0.5,
        }]),
        ..Default::default()
    };
    let svg = build_svg(&page_with(content, 210.0, 297.0), None).expect("builds");
    // 110 units hold 25 + gap + 20 + gap + 25.
    assert!(
        svg.contains("M 10 277 L 35 277 M 55 277 L 75 277 M 95 277 L 120 277"),
        "{svg}"
    );
    assert!(!svg.contains("stroke-dasharray"), "{svg}");
}

/// A drawing in metres at 1:20. The dots were a point long in the units of
/// the drawing, and the dashes shrank to make room for them.
#[test]
fn the_dots_of_a_linetype_are_points_on_paper_at_any_scale() {
    let mut wire = WireModel::solid(
        "L1".to_string(),
        vec![[0.0, 1.0, 0.0], [2.5, 1.0, 0.0]],
        [1.0, 0.0, 0.0, 1.0],
        false,
    );
    wire.set_dash_pattern(1.0, [0.5, -0.25, 0.0, -0.25, 0.0, 0.0, 0.0, 0.0]);
    let content = crate::output::plot::PlotContent {
        wires: std::sync::Arc::new(vec![PlotWire {
            wire,
            draw_depth: 0.5,
        }]),
        ..Default::default()
    };
    let mut page = page_with(content, 210.0, 297.0);
    page.scale = 50.0;
    let svg = build_svg(&page, None).expect("builds");
    // On paper 25 - 12.5 - dot - 12.5, with a whole dash at each end.
    assert!(
        svg.contains(
            "M 0 247 L 25 247 M 37.475 247 L 37.525 247 M 50 247 L 75 247 \
             M 87.475 247 L 87.525 247 M 100 247 L 125 247"
        ),
        "{svg}"
    );
}

/// A line of a million units through the sheet, dashed 20 with gaps of 5.
#[test]
fn only_the_part_of_a_long_line_on_the_sheet_is_cut_into_dashes() {
    let mut wire = WireModel::solid(
        "L1".to_string(),
        vec![[-1_000_000.0, 100.0, 0.0], [1_000_000.0, 100.0, 0.0]],
        [1.0, 0.0, 0.0, 1.0],
        false,
    );
    wire.set_dash_pattern(25.0, [20.0, -5.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let content = crate::output::plot::PlotContent {
        wires: std::sync::Arc::new(vec![PlotWire {
            wire,
            draw_depth: 0.5,
        }]),
        ..Default::default()
    };
    let svg = build_svg(&page_with(content, 210.0, 297.0), None).expect("builds");
    let path = svg
        .lines()
        .find(|line| line.contains("stroke=\"#ff0000\""))
        .expect("the line");
    // The sheet is 210 wide, with a margin on each side.
    let dashes = path.matches("M ").count();
    assert!((9..=13).contains(&dashes), "{dashes} dashes: {path}");
    assert_eq!(path.matches(" L ").count(), dashes, "{path}");
}

#[test]
fn nan_splits_subpaths_and_helpers_stay_paper_coloured() {
    let wire = WireModel::solid(
        "L1".to_string(),
        vec![
            [0.0, 0.0, 0.0],
            [f32::NAN, f32::NAN, 0.0],
            [5.0, 5.0, 0.0],
            [6.0, 5.0, 0.0],
        ],
        [0.0, 0.0, 1.0, 1.0],
        false,
    );
    let content = crate::output::plot::PlotContent {
        wires: std::sync::Arc::new(vec![PlotWire {
            wire,
            draw_depth: 0.5,
        }]),
        ..Default::default()
    };
    let svg = build_svg(&page_with(content, 100.0, 100.0), None).expect("builds");
    assert!(svg.contains("M 0 100"), "{svg}");
    assert!(svg.contains("M 5 95 L 6 95"), "{svg}");
    // Screen helpers never plot.
    let helper = WireModel::solid(
        "__paper_boundary__".to_string(),
        vec![[0.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
        [0.0, 0.0, 0.0, 1.0],
        false,
    );
    let content = crate::output::plot::PlotContent {
        wires: std::sync::Arc::new(vec![PlotWire {
            wire: helper,
            draw_depth: 0.5,
        }]),
        ..Default::default()
    };
    let svg = build_svg(&page_with(content, 100.0, 100.0), None).expect("builds");
    assert!(!svg.contains("<path d=\"M"), "{svg}");
}

#[test]
fn colour_number_and_escape_helpers() {
    assert_eq!(xml_escape("a&b<c>\"d\""), "a&amp;b&lt;c&gt;&quot;d&quot;");
    assert_eq!(hex_color([1.0, 0.0, 0.0]), "#ff0000");
    assert_eq!(fmt(10.0), "10");
    assert_eq!(fmt(2.5004), "2.5");
    assert_eq!(fmt(0.0001), "0");
}

#[test]
fn mtext_canvas_mask_is_white_on_paper_but_explicit_fill_keeps_its_color() {
    for (flags, expected_fill) in [(0x03, "#ffffff"), (0x01, "#ff0000")] {
        let mut text = document::entities::MText::with_value(
            "MASK",
            document::types::Vector3::new(10.0, 10.0, 0.0),
        );
        text.height = 2.5;
        text.background_fill_flags = flags;
        text.background_color = document::types::Color::Index(1);
        let wires = crate::scene::convert::tessellate::tessellate(
            &document::Document::new(),
            document::Handle::new(123),
            &document::EntityType::MText(Box::new(text)),
            crate::scene::convert::tessellate::WireDraw::new([1.0; 4], [0.0, 0.0, 0.0, 1.0]),
        );
        let fills = wires
            .into_iter()
            .filter(|wire| wire.points.is_empty() && !wire.fill_tris.is_empty())
            .map(|wire| PlotWire {
                wire,
                draw_depth: 0.5,
            })
            .collect::<Vec<_>>();
        assert_eq!(fills.len(), 1, "flags={flags:#x}");
        let content = crate::output::plot::PlotContent {
            wires: std::sync::Arc::new(fills),
            ..Default::default()
        };
        let svg = build_svg(&page_with(content, 210.0, 297.0), None).expect("builds");
        assert!(
            svg.lines().any(|line| {
                line.starts_with("<path") && line.contains(&format!("fill=\"{expected_fill}\""))
            }),
            "flags={flags:#x}: wrong mask color in {svg}"
        );
    }
}
#[test]
fn text_as_outlines_replaces_font_dependent_text_with_vector_paths() {
    // Other tests share and can reset the global atlas. Rebuild the quads
    // whenever that happens, as the existing PDF export regressions do.
    let mut text = String::new();
    let mut outlined = String::new();
    let mut fallback = String::new();
    let mut stable = false;
    for _ in 0..8 {
        let generation = crate::scene::text::sdf_atlas::generation();
        let mtext = document::entities::MText::with_value(
            "AB",
            document::types::Vector3::new(10.0, 10.0, 0.0),
        );
        let wires = crate::scene::convert::tessellate::tessellate(
            &document::Document::new(),
            document::Handle::new(124),
            &document::EntityType::MText(Box::new(mtext)),
            crate::scene::convert::tessellate::WireDraw::new([1.0; 4], [1.0; 4]),
        );
        assert!(wires.iter().any(|wire| !wire.text_verts.is_empty()));
        let wires = wires
            .into_iter()
            .map(|wire| PlotWire {
                wire,
                draw_depth: 0.5,
            })
            .collect::<Vec<_>>();
        let render = |outlines| {
            let content = crate::output::plot::PlotContent {
                wires: std::sync::Arc::new(wires.clone()),
                ..Default::default()
            };
            let mut page = page_with(content, 210.0, 297.0);
            page.options.text_as_outlines = outlines;
            page.options.stamp = true;
            build_svg(&page, None).expect("builds")
        };
        text = render(false);
        outlined = render(true);

        // A stale/unknown atlas key must not drop the label or emit a
        // partial outline run: retain the original searchable text.
        let mut fallback_wires = wires.clone();
        for vertex in fallback_wires
            .iter_mut()
            .flat_map(|wire| wire.wire.text_verts.iter_mut())
        {
            vertex.uv = [-1.0, -1.0];
        }
        let content = crate::output::plot::PlotContent {
            wires: std::sync::Arc::new(fallback_wires),
            ..Default::default()
        };
        let mut page = page_with(content, 210.0, 297.0);
        page.options.text_as_outlines = true;
        fallback = build_svg(&page, None).expect("fallback builds");
        if crate::scene::text::sdf_atlas::generation() == generation {
            stable = true;
            break;
        }
    }
    assert!(stable, "glyph atlas did not stabilize after eight attempts");

    assert!(text.contains("<text"), "default mode must keep text runs");
    assert!(
        text.contains("Open CAD Studio |"),
        "the default plot stamp remains searchable"
    );
    assert!(
        !outlined.contains("<text") && !outlined.contains("font-family"),
        "outline mode must not need a viewer font: {outlined}"
    );
    assert!(
        outlined.lines().any(|line| line.starts_with("<path")),
        "outline mode emitted no vector glyphs: {outlined}"
    );
    roxmltree::Document::parse(&outlined).expect("outline SVG is well-formed XML");
    assert!(fallback.contains(">AB</text>"), "{fallback}");
}
#[test]
fn text_outlines_preserve_inline_colors_rotation_and_decoration_placement() {
    use crate::scene::text::sdf_atlas::{self, GlyphAtlas};

    // A local atlas keeps this geometry assertion independent of other
    // tests resetting the process-global atlas used by the full builder.
    let mut atlas = GlyphAtlas::new(512, 512);
    let mut wire = WireModel::default();
    for (text, origin, color) in [
        ("R", [40.0, 50.0, 0.0], [1.0, 0.0, 0.0, 1.0]),
        (r"\LG\l", [45.0, 50.0, 0.0], [0.0, 1.0, 0.0, 1.0]),
    ] {
        let (quads, _) = crate::scene::text::glyph_quads::layout_glyph_quads(
            &mut atlas,
            2.5,
            std::f32::consts::FRAC_PI_6,
            1.0,
            0.0,
            1.0,
            "txt",
            false,
            text,
        );
        crate::scene::pipeline::text_gpu::push_glyph_vertices(
            &mut wire.text_verts,
            &quads,
            origin,
            1.0,
            color,
            0.0,
        );
    }
    let glyphs = GlyphSnapshot {
        table: atlas.export_table(),
        solid_key: sdf_atlas::uv_key(atlas.solid_uv()),
    };
    let vertex_xy = |vertex: &crate::scene::pipeline::text_gpu::TextVertex| {
        [
            vertex.pos[0] as f64 + vertex.pos_low[0] as f64,
            vertex.pos[1] as f64 + vertex.pos_low[1] as f64,
        ]
    };
    let decoration = wire
        .text_verts
        .as_chunks::<4>()
        .0
        .iter()
        .find(|quad| sdf_atlas::uv_key([quad[3].uv[0], quad[3].uv[1]]) == glyphs.solid_key)
        .expect("generated underline quad");
    let corners = [0, 1, 2, 3].map(|index| vertex_xy(&decoration[index]));
    let map = PageMap {
        paper_w: 210.0,
        paper_h: 297.0,
        scale: 1.0,
        rotation_deg: 0,
    };
    let points = corners.map(|point| map.apply(point[0], point[1]));
    let expected_decoration = format!(
        "M {} {} L {} {} L {} {} L {} {} Z",
        fmt(points[0].0),
        fmt(points[0].1),
        fmt(points[1].0),
        fmt(points[1].1),
        fmt(points[2].0),
        fmt(points[2].1),
        fmt(points[3].0),
        fmt(points[3].1),
    );

    let emit = |wire: &WireModel, glyphs: &GlyphSnapshot| {
        let mut out = String::new();
        let emitted = emit_text_outlines(
            &mut out,
            wire,
            OutlineContext {
                ox: 0.0,
                oy: 0.0,
                plot_style: None,
                options: PlotOptions {
                    text_as_outlines: true,
                    ..Default::default()
                },
                map: &map,
                glyphs,
            },
        );
        (emitted, out)
    };
    let (emitted, paths) = emit(&wire, &glyphs);
    assert!(emitted);
    assert!(!paths.contains("<text") && !paths.contains("font-family"));
    assert!(paths.contains("#ff0000"), "red run missing: {paths}");
    assert!(paths.contains("#00ff00"), "green run missing: {paths}");
    assert!(
        paths.contains(&expected_decoration),
        "rotated underline moved: expected {expected_decoration} in {paths}"
    );
    // The strokes take the pen of the object, not one of the glyph's size.
    let mut heavy = wire.clone();
    heavy.line_weight_px = 3.0;
    let (_, heavy) = emit(&heavy, &glyphs);
    let pens: Vec<f64> = heavy
        .split("stroke-width=\"")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap().parse().unwrap())
        .collect();
    assert!(!pens.is_empty(), "{heavy}");
    assert!(
        pens.iter().all(|pen| (pen - 3.0 * PX_TO_MM).abs() < 1e-3),
        "{pens:?}"
    );
    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\">{paths}</svg>");
    roxmltree::Document::parse(&svg).expect("well-formed outline SVG");

    // The second quad is malformed after a valid first quad. Nothing from
    // the valid prefix may escape before the whole-wire fallback decision.
    let mut malformed = wire.clone();
    malformed.text_verts[4].pos[0] = f32::NAN;
    let (emitted, partial) = emit(&malformed, &glyphs);
    assert!(!emitted && partial.is_empty(), "partial label: {partial}");

    let first_key = sdf_atlas::uv_key([wire.text_verts[3].uv[0], wire.text_verts[3].uv[1]]);
    let mut degenerate = GlyphSnapshot {
        table: glyphs.table.clone(),
        solid_key: glyphs.solid_key,
    };
    let glyph = degenerate.table.get_mut(&first_key).expect("first glyph");
    glyph.plane_max = glyph.plane_min;
    let (emitted, partial) = emit(&wire, &degenerate);
    assert!(!emitted && partial.is_empty(), "partial label: {partial}");

    let mut nonfinite_alpha = wire.clone();
    nonfinite_alpha.text_verts[4].color[3] = f32::NAN;
    nonfinite_alpha.text_verts[7].uv = [-1.0, -1.0];
    let (emitted, partial) = emit(&nonfinite_alpha, &glyphs);
    assert!(!emitted && partial.is_empty(), "partial label: {partial}");

    // Empty substrokes are ignored and a one-point stroke becomes a
    // zero-length segment, painted as a dot by the inherited round cap.
    let point_wire = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: crate::scene::model::wire_model::WireExtras {
                text_verts: wire.text_verts[..4].to_vec(),
                ..Default::default()
            }
            .into_optional(),
            ..Default::default()
        }),
        ..WireModel::default()
    };
    let mut point_glyphs = GlyphSnapshot {
        table: glyphs.table.clone(),
        solid_key: glyphs.solid_key,
    };
    let glyph = point_glyphs.table.get_mut(&first_key).expect("point glyph");
    let point = glyph.plane_min;
    glyph.fill_tris.clear();
    glyph.strokes = vec![Vec::new(), vec![point]];
    let (emitted, point_path) = emit(&point_wire, &point_glyphs);
    let origin = vertex_xy(&point_wire.text_verts[0]);
    let (x, y) = map.apply(origin[0], origin[1]);
    let expected_dot = format!("M {} {} L {} {}", fmt(x), fmt(y), fmt(x), fmt(y));
    assert!(
        emitted && point_path.contains(&expected_dot),
        "{point_path}"
    );
}
/// With the atlas keeping its UVs across growth (tiles persist), one
/// snapshot taken after the stamp's layout serves the page text and the
/// stamp alike: the drawing quads laid out before the growth still
/// resolve, and there is no pre-stamp snapshot to keep.
#[test]
fn stamp_atlas_growth_keeps_one_post_stamp_snapshot_valid() {
    use crate::scene::text::glyph_quads::layout_glyph_quads;
    use crate::scene::text::sdf_atlas::{self, GlyphAtlas};

    let mut atlas = GlyphAtlas::new(64, 64);
    let (drawing_quads, _) =
        layout_glyph_quads(&mut atlas, 2.5, 0.0, 1.0, 0.0, 1.0, "txt", false, "A");
    let mut drawing = WireModel::default();
    crate::scene::pipeline::text_gpu::push_glyph_vertices(
        &mut drawing.text_verts,
        &drawing_quads,
        [20.0, 20.0, 0.0],
        1.0,
        [0.0, 0.0, 0.0, 1.0],
        0.0,
    );
    let drawing_key =
        sdf_atlas::uv_key([drawing.text_verts[3].uv[0], drawing.text_verts[3].uv[1]]);

    let height_before_stamp = atlas.height();
    let label = crate::output::plot_stamp::StampSetup::default().label(&Default::default());
    let (stamp_quads, _) =
        layout_glyph_quads(&mut atlas, 2.5, 0.0, 1.0, 0.0, 1.0, "txt", false, &label);
    let mut stamp = WireModel::default();
    crate::scene::pipeline::text_gpu::push_glyph_vertices(
        &mut stamp.text_verts,
        &stamp_quads,
        [4.0, 3.0, 0.0],
        1.0,
        [0.25, 0.25, 0.25, 1.0],
        0.0,
    );
    assert!(
        atlas.height() > height_before_stamp,
        "the generated stamp must force this small atlas to grow"
    );
    // The single post-stamp snapshot is all the export keeps.
    let glyphs = GlyphSnapshot::from_atlas(&atlas);
    assert!(
        glyphs.table.contains_key(&drawing_key),
        "growth keeps UVs, so the one post-stamp snapshot still serves the page"
    );
    let map = PageMap {
        paper_w: 210.0,
        paper_h: 297.0,
        scale: 1.0,
        rotation_deg: 0,
    };
    let emit = |wire: &WireModel, glyphs: &GlyphSnapshot| {
        let mut out = String::new();
        let emitted = emit_text_outlines(
            &mut out,
            wire,
            OutlineContext {
                ox: 0.0,
                oy: 0.0,
                plot_style: None,
                options: PlotOptions {
                    text_as_outlines: true,
                    ..Default::default()
                },
                map: &map,
                glyphs,
            },
        );
        (emitted, out)
    };
    let (emitted, page_paths) = emit(&drawing, &glyphs);
    assert!(emitted && !page_paths.is_empty(), "page text: {page_paths}");
    let (emitted, stamp_paths) = emit(&stamp, &glyphs);
    assert!(
        emitted && !stamp_paths.is_empty(),
        "stamp text: {stamp_paths}"
    );
}

#[test]
fn xml_escape_replaces_every_codepoint_forbidden_by_xml_10() {
    assert_eq!(
        xml_escape("A\u{0}\u{2}\u{b}\u{c}\u{1f}B"),
        "A\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}B"
    );
    assert_eq!(xml_escape("\u{fffe}\u{ffff}"), "\u{fffd}\u{fffd}");
    assert_eq!(xml_escape("tab\tline\ncarriage\r"), "tab\tline\ncarriage\r");
    assert_eq!(
        xml_escape("C1:\u{80}; Unicode:č😀"),
        "C1:\u{80}; Unicode:č😀"
    );
    assert_eq!(
        xml_attr("a\u{0}b\u{7}\"'<>&"),
        "a\u{fffd}b\u{fffd}&quot;&apos;&lt;&gt;&amp;"
    );
}

#[test]
fn forbidden_xml_control_in_text_does_not_invalidate_the_document() {
    let wire = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            extras: crate::scene::model::wire_model::WireExtras {
                searchable_text: vec![crate::scene::model::wire_model::SearchableTextRun {
                    text: "before\u{2}after".to_string(),
                    origin: [10.0, 20.0, 0.0],
                    height: 2.0,
                    rotation: 0.0,
                    color: [0.0, 0.0, 0.0, 1.0],
                    bold: false,
                    font: "Arial".to_string(),
                    adv_width: 10.0,
                    ..Default::default()
                }],
                ..Default::default()
            }
            .into_optional(),
            ..Default::default()
        }),
        ..WireModel::default()
    };
    let content = crate::output::plot::PlotContent {
        wires: std::sync::Arc::new(vec![PlotWire {
            wire,
            draw_depth: 0.5,
        }]),
        ..Default::default()
    };
    let svg = build_svg(&page_with(content, 210.0, 297.0), None).expect("builds");
    assert!(svg.contains("before\u{fffd}after"), "{svg}");
    roxmltree::Document::parse(&svg).expect("the exported SVG is well-formed XML");
}

/// A `<text>` stands on its run: its width whatever the font, turned with
/// the page, leaning or mirrored through a matrix about its origin.
#[test]
fn text_takes_the_width_turn_lean_and_mirroring_of_its_run() {
    let drawn = |rotation: f32, shear: f32, mirrored: bool, page_turn: i32| {
        let wire = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: crate::scene::model::wire_model::WireExtras {
                    searchable_text: vec![crate::scene::model::wire_model::SearchableTextRun {
                        text: "TEST 123".to_string(),
                        origin: [10.0, 20.0, 0.0],
                        height: 5.0,
                        adv_width: 14.0,
                        rotation,
                        shear,
                        mirrored,
                        color: [0.0, 0.0, 0.0, 1.0],
                        font: "Arial".to_string(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..WireModel::default()
        };
        let map = PageMap { paper_w: 100.0, paper_h: 100.0, scale: 1.0, rotation_deg: page_turn };
        let mut out = String::new();
        emit_searchable_text(&mut out, &wire, 0.0, 0.0, None, PlotOptions::default(), &map);
        out
    };
    let level = drawn(0.0, 0.0, false, 0);
    assert!(level.contains("textLength=\"14\" lengthAdjust=\"spacingAndGlyphs\""), "{level}");
    assert!(!level.contains("transform"), "{level}");
    let turned = drawn(0.0, 0.0, false, 90);
    assert!(turned.contains("rotate(-90 80 90)"), "{turned}");
    let leaning = drawn(0.0, 0.5, false, 0);
    assert!(leaning.contains("translate(10 80) matrix(1 0 -0.5 1 0 0) translate(-10 -80)"), "{leaning}");
    let mirrored = drawn(std::f32::consts::PI, 0.0, true, 0);
    assert!(mirrored.contains("matrix(-1 0 0 1 0 0)"), "{mirrored}");
}

#[test]
fn clip_rect_becomes_a_clip_path() {
    let mut page = page_with(Default::default(), 210.0, 297.0);
    page.clip = Some((10.0, 20.0, 100.0, 50.0));
    let svg = build_svg(&page, None).expect("builds");
    assert!(svg.contains("<clipPath id=\"plot-clip\">"), "{svg}");
    // y-flipped: rect y = 297 - (20 + 50) = 227.
    assert!(
        svg.contains("x=\"10\" y=\"227\" width=\"100\" height=\"50\""),
        "{svg}"
    );
}

/// A red picture of 40 by 40 at 10,10 of the sheet.
fn picture() -> PlotImage {
    let image = crate::scene::model::image_model::ImageModel::from_rgba_rect(
        [200, 0, 0, 255].repeat(4),
        2,
        2,
        [10.0, 10.0, 50.0, 50.0],
    );
    PlotImage {
        image: image.expect("a picture"),
        clips: Vec::new(),
        raster_fade: 0,
        region_adjustments: None,
        underlay_page: None,
    }
}

fn drawn(picture: PlotImage) -> String {
    let content = crate::output::plot::PlotContent {
        images: vec![picture],
        ..Default::default()
    };
    let svg = build_svg(&page_with(content, 100.0, 100.0), None).expect("builds");
    roxmltree::Document::parse(&svg).expect("valid SVG XML");
    svg
}

/// The fade of a picture shows in a plot without transparency too.
#[test]
fn a_faded_picture_is_drawn_pale() {
    assert!(!drawn(picture()).contains("opacity"));
    let mut faded = picture();
    faded.raster_fade = 40;
    let svg = drawn(faded);
    assert!(svg.contains(" opacity=\"0.6\""), "{svg}");
}

/// Outlines that cut a picture leave what is inside all of them: SVG shows
/// what is inside any shape of one clip path, so each has a clip path and
/// they go one in the other.
#[test]
fn a_picture_is_cut_by_each_of_its_outlines() {
    let mut picture = picture();
    let square = |low: f64, high: f64| vec![[low, low], [high, low], [high, high], [low, high]];
    picture.clips = vec![square(5.0, 30.0), square(20.0, 90.0)];
    let svg = drawn(picture);
    assert_eq!(svg.matches("<clipPath id=\"img-clip-").count(), 2, "{svg}");
    let document = roxmltree::Document::parse(&svg).unwrap();
    let image = document
        .descendants()
        .find(|node| node.has_tag_name("image"))
        .expect("the picture");
    let cuts = image.ancestors().filter(|node| {
        node.attribute("clip-path")
            .is_some_and(|clip| clip.starts_with("url(#img-clip-"))
    });
    assert_eq!(cuts.count(), 2, "{svg}");
    // The outline of a block with a part cut out crosses itself.
    for path in document.descendants().filter(|node| {
        node.has_tag_name("path")
            && node
                .parent_element()
                .and_then(|parent| parent.attribute("id"))
                .is_some_and(|id| id.starts_with("img-clip-"))
    }) {
        assert_eq!(path.attribute("clip-rule"), Some("evenodd"), "{svg}");
    }
}

/// A picture with a clip of its own shows the part of it that its triangles
/// cover; a whole one needs no cut.
#[test]
fn a_picture_keeps_the_clip_of_its_own() {
    assert!(!drawn(picture()).contains("img-clip"), "a whole picture");
    let mut half = picture();
    half.image.verts.truncate(3);
    let svg = drawn(half);
    // y-flipped: the triangle 10,10 50,10 50,50 of the sheet.
    assert!(svg.contains("M 10 90 L 50 90 L 50 50 Z"), "{svg}");
    assert!(svg.contains("<g clip-path=\"url(#img-clip-"), "{svg}");
}

/// A face of a shaded view keeps the tones of its light, whatever a plot style makes of
/// the colour of its object.
#[test]
fn a_plot_style_leaves_the_faces_of_a_shaded_view_alone() {
    let mut black = PlotStyleTable::identity("black.ctb");
    black.aci_entries[5].color = Some([0; 3]);
    let drawn = |of_a_view: bool| {
        let mut face = WireModel {
            color: [0.2, 0.4, 0.8, 1.0],
            ..WireModel::default()
        };
        face.fill_tris = vec![[10.0, 10.0, 0.0], [50.0, 10.0, 0.0], [50.0, 50.0, 0.0]];
        (face.aci, face.fill_is_3d) = (5, of_a_view);
        let content = crate::output::plot::PlotContent {
            wires: std::sync::Arc::new(vec![PlotWire { wire: face, draw_depth: 0.0 }]),
            ..Default::default()
        };
        build_svg(&page_with(content, 100.0, 100.0), Some(&black)).expect("builds")
    };
    let (face, fill) = (drawn(true), drawn(false));
    assert!(face.to_lowercase().contains("#3366cc"), "{face}");
    assert!(!fill.to_lowercase().contains("#3366cc"), "{fill}");
}

#[test]
fn wire_plot_clip_emits_evenodd_clip_path() {
    let mut wire = WireModel {
        color: [0.0, 0.0, 0.0, 1.0],
        ..WireModel::default()
    };
    wire.points = vec![[0.0, 0.0, 0.0], [100.0, 100.0, 0.0]].into();
    wire.plot_clip = Some(std::sync::Arc::from(
        [[10.0, 10.0], [90.0, 10.0], [50.0, 90.0]].as_slice(),
    ));
    let content = crate::output::plot::PlotContent {
        wires: std::sync::Arc::new(vec![PlotWire {
            wire,
            draw_depth: 0.5,
        }]),
        ..Default::default()
    };
    let svg = build_svg(&page_with(content, 100.0, 100.0), None).expect("builds");
    assert!(svg.contains("<clipPath id=\"vp-clip-0\">"), "{svg}");
    assert!(svg.contains("clip-rule=\"evenodd\""), "{svg}");
    assert!(svg.contains("<g clip-path=\"url(#vp-clip-0)\">"), "{svg}");
    roxmltree::Document::parse(&svg).expect("valid SVG XML");
}
