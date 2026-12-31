//! The plot operation.

use super::*;

#[test]
fn plot_op_applies_per_layer_lineweights() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    {
        let scene = &mut app.tabs[app.active_tab].scene;
        // Two layers set to different pen weights; entities fully ByLayer.
        for (name, weight) in [
            ("THIN", document::types::LineWeight::Value(13)),
            ("THICK", document::types::LineWeight::Value(50)),
        ] {
            let mut layer = document::tables::Layer::new(name);
            layer.line_weight = weight;
            let _ = scene.session.document.layers.add(layer);
        }
        for (name, origin) in [("THIN", 0.0), ("THICK", 3000.0)] {
            let mut line = document::entities::Line::new();
            line.common.layer = name.to_string();
            line.start = document::types::Vector3::new(origin, origin, 0.0);
            line.end = document::types::Vector3::new(origin + 3000.0, origin + 2000.0, 0.0);
            scene.add_entity(document::EntityType::Line(line));
        }
    }

    let pdf = std::env::temp_dir().join(format!("ocs-plot-lw-{}.pdf", std::process::id()));
    let response = request(
        &mut app,
        json!({"op":"plot","path":pdf.to_string_lossy(),"plot_style":"monochrome.ctb"}),
    );
    assert_eq!(response["status"], "completed", "{response}");

    // The plotted PDF carries two distinct pen widths — the per-layer
    // 0.13 mm / 0.50 mm hierarchy survives the plot style at its true
    // ratio; the screen's 1 px floor does not reach the plot (#1749).
    let text =
        crate::output::pdf_export::pdf_stream_text(&std::fs::read(&pdf).expect("pdf written"));
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut widths: Vec<f32> = tokens
        .windows(2)
        .filter_map(|pair| {
            if pair[1] == "w" {
                pair[0].parse::<f32>().ok()
            } else {
                None
            }
        })
        .collect();
    widths.sort_by(|a, b| a.partial_cmp(b).unwrap());
    widths.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    widths.retain(|width| *width > 0.2);
    assert_eq!(
        widths.len(),
        2,
        "two layer weights in the plotted PDF: {widths:?}"
    );
    assert!(
        (widths[1] / widths[0] - 50.0 / 13.0).abs() < 0.15,
        "0.50 mm vs 0.13 mm hierarchy: {widths:?}"
    );
    let _ = std::fs::remove_file(&pdf);
}

#[test]
fn plot_op_geopdf_preserves_model_pages_in_single_mixed_and_per_page_pdfs() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 100,80"}));
    app.tabs[app.active_tab]
        .scene
        .session.document
        .header
        .insertion_units = 6;
    let crs = crate::io::crs::CrsDefinition::from_epsg(5514).unwrap();
    crate::io::crs::set_document_crs(&mut app.tabs[app.active_tab].scene.session.document, &crs)
        .unwrap();
    app.plot_ui.plot_dialog.geopdf = true;
    // The destination extension, not this stale device selection, decides
    // whether the output is PDF and needs GeoPDF validation.
    app.plot_ui.plot_dialog.file_svg = true;
    let model_index = app.tabs[app.active_tab]
        .scene
        .layout_names()
        .iter()
        .position(|name| name == "Model")
        .unwrap();
    let vp_by_page = |path: &std::path::Path| {
        let pdf = hayro::hayro_syntax::Pdf::new(std::sync::Arc::new(
            std::fs::read(path).expect("plot PDF"),
        ))
        .unwrap();
        pdf.pages()
            .iter()
            .map(|page| crate::io::geopdf::is_geospatial(page))
            .collect::<Vec<_>>()
    };

    for (kind, layout) in [("model", "Model"), ("mixed", "all")] {
        let path = std::env::temp_dir().join(format!(
            "ocs-geopdf-control-{kind}-{}.pdf",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut plot = json!({"op":"plot","layout":layout,"path":path.to_string_lossy()});
        if kind == "mixed" {
            // Paper-space non-Layout areas are deliberately plain. They
            // must not inherit the model page's GeoPDF eligibility check.
            plot["area"] = "window".into();
            plot["window"] = json!([0, 0, 297, 210]);
        }
        let response = request(&mut app, plot);
        assert_eq!(response["status"], "completed", "{response}");
        let flags = vp_by_page(&path);
        if kind == "model" {
            assert_eq!(flags, [true]);
        } else {
            assert!(flags.len() > 1);
            assert!(flags[model_index]);
            assert!(flags
                .iter()
                .enumerate()
                .all(|(index, vp)| { index == model_index || !vp }));
        }
        let _ = std::fs::remove_file(&path);
    }

    let path = std::env::temp_dir().join(format!(
        "ocs-geopdf-control-per-page-{}.pdf",
        std::process::id()
    ));
    let response = request(
        &mut app,
        json!({
            "op":"plot",
            "layout":"all",
            "per_page":true,
            "path":path.to_string_lossy(),
            "area":"window",
            "window":[0,0,297,210]
        }),
    );
    assert_eq!(response["status"], "completed", "{response}");
    for file in response["result"]["files"].as_array().unwrap() {
        let path = std::path::Path::new(file["path"].as_str().unwrap());
        assert_eq!(vp_by_page(path), [file["layout"] == "Model"]);
        let _ = std::fs::remove_file(path);
    }
}

fn vp_by_page(bytes: Vec<u8>) -> Vec<bool> {
    let pdf = hayro::hayro_syntax::Pdf::new(std::sync::Arc::new(bytes)).unwrap();
    pdf.pages()
        .iter()
        .map(|page| crate::io::geopdf::is_geospatial(page))
        .collect()
}

#[test]
fn plot_op_geopdf_missing_crs_falls_back_to_plain_pdf_and_blocks_nothing() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 100,80"}));
    app.plot_ui.plot_dialog.geopdf = true;
    app.plot_ui.plot_dialog.file_svg = true;
    let pdf = std::env::temp_dir().join(format!(
        "ocs-geopdf-control-missing-crs-{}.pdf",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&pdf);

    // A drawing without a CRS exports as an ordinary plain PDF; the
    // GeoPDF opt-in neither fails the plot nor writes geospatial metadata.
    let response = request(&mut app, json!({"op":"plot","path":pdf.to_string_lossy()}));
    assert_eq!(response["status"], "completed", "{response}");
    assert!(pdf.exists(), "{response}");
    assert_eq!(
        vp_by_page(std::fs::read(&pdf).expect("fallback PDF")),
        [false]
    );
    let _ = std::fs::remove_file(&pdf);

    let svg = std::env::temp_dir().join(format!(
        "ocs-geopdf-control-missing-crs-{}.svg",
        std::process::id()
    ));
    let response = request(&mut app, json!({"op":"plot","path":svg.to_string_lossy()}));
    assert_eq!(response["status"], "completed", "{response}");
    roxmltree::Document::parse(&std::fs::read_to_string(&svg).unwrap()).unwrap();
    let _ = std::fs::remove_file(&svg);
}

#[test]
fn plot_op_svg_text_as_outlines_uses_vector_paths() {
    let svg = std::env::temp_dir().join(format!("ocs-outline-{}.svg", std::process::id()));
    let mut svg_text = String::new();
    let mut stable = false;
    for _ in 0..8 {
        let mut app = OpenCADStudio::new_for_test();
        request(&mut app, json!({"op":"new"}));
        let generation = crate::scene::text::sdf_atlas::generation();
        let text = document::entities::MText::with_value(
            "OUTLINE",
            document::types::Vector3::new(10.0, 10.0, 0.0),
        );
        app.tabs[app.active_tab]
            .scene
            .add_entity(document::EntityType::MText(Box::new(text)));
        let response = request(
            &mut app,
            json!({"op":"plot","path":svg.to_string_lossy(),"text_as_outlines":true}),
        );
        assert_eq!(response["status"], "completed", "{response}");
        svg_text = std::fs::read_to_string(&svg).expect("SVG written");
        if crate::scene::text::sdf_atlas::generation() == generation {
            stable = true;
            break;
        }
    }
    assert!(stable, "glyph atlas did not stabilize after eight attempts");
    assert!(!svg_text.contains("<text"));
    assert!(!svg_text.contains("font-family"));
    assert!(svg_text.contains("<path"));
    roxmltree::Document::parse(&svg_text).expect("well-formed outline SVG");
    let _ = std::fs::remove_file(&svg);
}

#[test]
fn plot_op_applies_ctb_colors_through_layer_aci() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    {
        let scene = &mut app.tabs[app.active_tab].scene;
        // Frame layer carries the classic cyan ACI 4; its entity is ByLayer.
        let mut frame = document::tables::Layer::new("FRAME-CYAN");
        frame.color = document::types::Color::Index(4);
        let _ = scene.session.document.layers.add(frame);
        let mut frame_line = document::entities::Line::new();
        frame_line.common.layer = "FRAME-CYAN".to_string();
        frame_line.start = document::types::Vector3::new(0.0, 0.0, 0.0);
        frame_line.end = document::types::Vector3::new(3000.0, 0.0, 0.0);
        scene.add_entity(document::EntityType::Line(frame_line));

        // An explicit red ACI 1 and a true-color green: index must map
        // through the CTB, the true color must stay RGB (aci 0).
        let mut red = document::entities::Line::new();
        red.common.color = document::types::Color::Index(1);
        red.start = document::types::Vector3::new(0.0, 1000.0, 0.0);
        red.end = document::types::Vector3::new(3000.0, 1000.0, 0.0);
        scene.add_entity(document::EntityType::Line(red));

        let mut true_color = document::entities::Line::new();
        true_color.common.color = document::types::Color::from_true_color_value(0x0000FF00);
        true_color.start = document::types::Vector3::new(0.0, 2000.0, 0.0);
        true_color.end = document::types::Vector3::new(3000.0, 2000.0, 0.0);
        scene.add_entity(document::EntityType::Line(true_color));
    }

    let pdf = std::env::temp_dir().join(format!("ocs-plot-aci-{}.pdf", std::process::id()));
    let response = request(
        &mut app,
        json!({"op":"plot","path":pdf.to_string_lossy(),"plot_style":"monochrome.ctb"}),
    );
    assert_eq!(response["status"], "completed", "{response}");

    let text =
        crate::output::pdf_export::pdf_stream_text(&std::fs::read(&pdf).expect("pdf written"));
    // Monochrome maps every index colour (ByLayer cyan frame, explicit
    // red) to black; the true-color line keeps its RGB by definition.
    assert!(
        !text.contains("0.0 1.0 1.0 rg") && !text.contains("0.0 1.0 1.0 RG"),
        "cyan frame must be CTB-mapped to monochrome"
    );
    assert!(
        !text.contains("1.0 0.0 0.0 rg") && !text.contains("1.0 0.0 0.0 RG"),
        "explicit red must be CTB-mapped to monochrome"
    );
    assert!(
        text.contains("0.0 1.0 0.0 rg") || text.contains("0.0 1.0 0.0 RG"),
        "true-color line keeps its RGB (aci 0 is not CTB-mapped)"
    );
    assert!(
        text.contains("0.0 0.0 0.0 rg") || text.contains("0.0 0.0 0.0 RG"),
        "monochrome strokes must plot black"
    );

    // Without a plot style the same drawing keeps its colours: the cyan
    // frame plots as the dark-blue print remap, the red line stays red.
    let plain =
        std::env::temp_dir().join(format!("ocs-plot-aci-plain-{}.pdf", std::process::id()));
    let response = request(
        &mut app,
        json!({"op":"plot","path":plain.to_string_lossy()}),
    );
    assert_eq!(response["status"], "completed", "{response}");
    let text =
        crate::output::pdf_export::pdf_stream_text(&std::fs::read(&plain).expect("pdf written"));
    let color_ops: Vec<[f32; 3]> = {
        let tokens: Vec<&str> = text.split_whitespace().collect();
        tokens
            .windows(4)
            .filter_map(|quad| {
                if quad[3] != "rg" && quad[3] != "RG" {
                    return None;
                }
                Some([
                    quad[0].parse::<f32>().ok()?,
                    quad[1].parse::<f32>().ok()?,
                    quad[2].parse::<f32>().ok()?,
                ])
            })
            .collect()
    };
    let near = |color: &[f32; 3], target: [f32; 3]| {
        color
            .iter()
            .zip(target)
            .all(|(channel, expected)| (channel - expected).abs() < 0.02)
    };
    assert!(
        color_ops.iter().any(|c| near(c, [0.0, 1.0, 1.0])),
        "unstyled cyan frame keeps its colour on paper (#1926): {color_ops:?}"
    );
    assert!(
        color_ops.iter().any(|c| near(c, [1.0, 0.0, 0.0])),
        "unstyled red line keeps its colour: {color_ops:?}"
    );
    assert!(
        color_ops.iter().any(|c| near(c, [0.0, 1.0, 0.0])),
        "unstyled true-color line keeps its colour: {color_ops:?}"
    );
    let _ = std::fs::remove_file(&pdf);
    let _ = std::fs::remove_file(&plain);
}

#[test]
fn plot_op_applies_svg_stroke_and_explicit_plot_overrides() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 100,100"}));
    let mut widths = Vec::new();
    for scale_lineweights in [false, true] {
        let svg = std::env::temp_dir().join(format!(
            "ocs-stroke-options-{}-{}.svg",
            std::process::id(),
            scale_lineweights
        ));
        let response = request(
            &mut app,
            json!({
                "op":"plot",
                "path":svg.to_string_lossy(),
                "scale":"10:1",
                "lineweights":true,
                "scale_lineweights":scale_lineweights,
                "non_scaling_stroke":true,
                "shade":"2d wireframe",
                "paperspace_last":true,
                "apply_plot_styles":false
            }),
        );
        assert_eq!(response["status"], "completed", "{response}");
        let svg_text = std::fs::read_to_string(&svg).expect("SVG written");
        let document = roxmltree::Document::parse(&svg_text).expect("well-formed SVG");
        let path = document
            .descendants()
            .find(|node| {
                node.tag_name().name() == "path" && node.attribute("stroke") != Some("none")
            })
            .expect("stroked line");
        assert_eq!(path.attribute("vector-effect"), Some("non-scaling-stroke"));
        widths.push(
            path.attribute("stroke-width")
                .expect("stroke width")
                .parse::<f64>()
                .expect("numeric stroke width"),
        );
        let _ = std::fs::remove_file(&svg);
    }
    assert!(
        (widths[1] / widths[0] - 10.0).abs() < 0.03,
        "scale_lineweights must apply the explicit 10:1 scale: {widths:?}"
    );

    let rejected = request(
        &mut app,
        json!({"op":"plot","path":"/tmp/invalid-shade.svg","shade":"not-a-mode"}),
    );
    assert_eq!(rejected["status"], "failed");
    assert_eq!(rejected["code"], "invalid_value");
}

#[test]
fn plot_op_explicitly_disabled_plot_style_wins_over_requested_table() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let mut line = document::entities::Line::from_points(
        document::types::Vector3::ZERO,
        document::types::Vector3::new(100.0, 100.0, 0.0),
    );
    line.common.color = document::types::Color::Index(1);
    app.tabs[app.active_tab]
        .scene
        .add_entity(document::EntityType::Line(line));

    for (enabled, expected) in [(false, "#ff0000"), (true, "#000000")] {
        let svg = std::env::temp_dir().join(format!(
            "ocs-plot-style-enabled-{}-{}.svg",
            std::process::id(),
            enabled
        ));
        let response = request(
            &mut app,
            json!({
                "op":"plot",
                "path":svg.to_string_lossy(),
                "plot_style":"monochrome.ctb",
                "apply_plot_styles":enabled
            }),
        );
        assert_eq!(response["status"], "completed", "{response}");
        let svg_text = std::fs::read_to_string(&svg).expect("SVG written");
        let document = roxmltree::Document::parse(&svg_text).expect("well-formed SVG");
        let stroke = document
            .descendants()
            .find(|node| {
                node.tag_name().name() == "path" && node.attribute("stroke") != Some("none")
            })
            .and_then(|node| node.attribute("stroke"))
            .expect("stroked line");
        assert_eq!(stroke, expected, "apply_plot_styles={enabled}");
        let _ = std::fs::remove_file(&svg);
    }

    // Repeat on a named layout with a stored enabled table. The explicit
    // false must survive both setup loading and the export-level fallback.
    let scene = &mut app.tabs[app.active_tab].scene;
    scene.set_current_layout("Layout1".into());
    scene.load_current_layout_state();
    let mut paper_line = document::entities::Line::from_points(
        document::types::Vector3::new(10.0, 10.0, 0.0),
        document::types::Vector3::new(100.0, 100.0, 0.0),
    );
    paper_line.common.color = document::types::Color::Index(1);
    scene.add_entity(document::EntityType::Line(paper_line));
    let mut setup = scene.session.plot_settings_for("Layout1").expect("Layout1 setup");
    setup.current_style_sheet = "monochrome.ctb".into();
    setup.flags.plot_plot_styles = true;
    assert!(scene.set_layout_plot_settings("Layout1", &setup));
    for include_requested_table in [false, true] {
        let svg = std::env::temp_dir().join(format!(
            "ocs-layout-style-disabled-{}-{}.svg",
            std::process::id(),
            include_requested_table
        ));
        let response = request(
            &mut app,
            json!({
                "op":"plot",
                "layout":"Layout1",
                "path":svg.to_string_lossy(),
                "plot_style":if include_requested_table {
                    json!("monochrome.ctb")
                } else {
                    Value::Null
                },
                "apply_plot_styles":false
            }),
        );
        assert_eq!(response["status"], "completed", "{response}");
        let svg_text = std::fs::read_to_string(&svg).expect("SVG written");
        let document = roxmltree::Document::parse(&svg_text).expect("well-formed SVG");
        let stroke = document
            .descendants()
            .find(|node| {
                node.tag_name().name() == "path" && node.attribute("stroke") != Some("none")
            })
            .and_then(|node| node.attribute("stroke"))
            .expect("stroked paper line");
        assert_eq!(
            stroke, "#ff0000",
            "requested table={include_requested_table}"
        );
        let _ = std::fs::remove_file(&svg);
    }
}
