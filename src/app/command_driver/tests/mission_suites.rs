use super::all_output;

#[cfg(test)]
mod mission_m025_tests {
    use super::super::super::*;
    use super::all_output;

    #[test]
    fn annotation_and_hatch_variables_read_and_write_through_setvar() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);

        let _ = app.run_command_line("SETVAR CANNOSCALE 1:75");
        assert_eq!(
            app.tabs[app.active_tab]
                .scene
                .session.document
                .header
                .current_annotation_scale,
            "1:75"
        );
        let _ = app.run_command_line("SETVAR CANNOSCALE");
        assert!(all_output(&app).contains("CANNOSCALE <\"1:75\">"));

        let _ = app.run_command_line("SETVAR ANNOALLVISIBLE 0");
        assert!(!app.tabs[app.active_tab].scene.annotation_all_visible());
        let _ = app.run_command_line("SETVAR ANNOALLVISIBLE 1");
        assert!(app.tabs[app.active_tab].scene.annotation_all_visible());
        let _ = app.run_command_line("SETVAR ANNOALLVISIBLE");
        assert!(all_output(&app).contains("ANNOALLVISIBLE <1>"));

        let _ = app.run_command_line("SETVAR ANNOAUTOSCALE 2");
        assert_eq!(app.anno_scale.annotation_auto_scale, 2);
        let _ = app.run_command_line("SETVAR ANNOAUTOSCALE");
        assert!(all_output(&app).contains("ANNOAUTOSCALE <2>"));

        let _ = app.run_command_line("SETVAR HPLAYER");
        assert!(all_output(&app).contains("HPLAYER = ."));
    }

    #[test]
    fn annotation_variables_reject_out_of_range_values_with_a_typed_error() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);

        let _ = app.run_command_line("SETVAR ANNOAUTOSCALE 9");
        assert_eq!(app.anno_scale.annotation_auto_scale, -4);
        assert!(all_output(&app).contains("Requires an integer between -4 and 4."));

        let _ = app.run_command_line("SETVAR ANNOALLVISIBLE 2");
        assert!(all_output(&app).contains("Requires 0 or 1 only."));
    }
}

#[cfg(test)]
mod mission_m027_tests {
    use super::super::super::*;
    use super::all_output;
    use document::entities::Line;
    use document::types::Vector3;

    #[test]
    fn annoupdate_gathers_a_selection_instead_of_refusing() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let tab = app.active_tab;
        app.tabs[tab]
            .scene
            .add_entity(document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            )));

        let _ = app.run_command_line("ANNOUPDATE");
        assert!(
            app.tabs[tab].active_cmd.is_some(),
            "ANNOUPDATE must prompt for a selection, not error immediately"
        );
        assert!(!all_output(&app).contains("select annotation objects first"));

        let _ = app.run_command_line("ALL");
        assert!(app.tabs[tab].active_cmd.is_none());
    }

    #[test]
    fn annoupdate_all_explains_when_nothing_is_annotative() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let tab = app.active_tab;
        app.tabs[tab]
            .scene
            .add_entity(document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            )));

        let _ = app.run_command_line("ANNOUPDATE ALL");
        assert!(all_output(&app).contains("1 found 0 were updated"));
    }

    #[test]
    fn annoupdate_on_a_preselected_non_annotative_object_is_a_no_op_with_reason() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let tab = app.active_tab;
        let line = app.tabs[tab]
            .scene
            .add_entity(document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            )));
        app.tabs[tab].scene.select_entity(line, false);

        let before = format!("{:?}", app.tabs[tab].scene.session.document.get_entity(line));
        let _ = app.run_command_line("ANNOUPDATE");
        let output = all_output(&app);
        assert!(output.contains("Select objects:"), "{output}");
        assert_eq!(
            format!("{:?}", app.tabs[tab].scene.session.document.get_entity(line)),
            before
        );
    }
}

#[cfg(test)]
mod mission_m029_tests;

#[cfg(test)]
mod mission_m051_tests;

#[cfg(test)]
mod mission_m062_tests;

#[cfg(test)]
mod mission_m060_tests {
    use super::super::super::*;
    use super::all_output;

    fn temp_pdf(tag: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join(format!("ocs_m060_{tag}.pdf"));
        (dir, path)
    }

    fn paper_layouts(app: &mut OpenCADStudio) -> Vec<String> {
        let i = app.active_tab;
        let names: Vec<String> = app.tabs[i]
            .scene
            .layout_names()
            .into_iter()
            .filter(|name| name != "Model")
            .collect();
        for name in &names {
            app.tabs[i].scene.initialize_layout_page_setup(name);
        }
        names
    }

    #[test]
    fn publishing_three_layouts_writes_one_pdf_with_three_pages() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.add_layout("Sheet1").unwrap();
        app.tabs[i].scene.add_layout("Sheet2").unwrap();
        let names = paper_layouts(&mut app);
        assert_eq!(names.len(), 3, "expected three paper layouts: {names:?}");
        let (_path_guard, path) = temp_pdf("three");

        let _ = app.run_command_line(&format!("PUBLISH {}", path.display()));

        let output = all_output(&app);
        assert!(output.contains("Publishing 3 sheet(s)"), "{output}");
        assert!(
            output.contains("Published:") && output.contains("3 page(s)"),
            "{output}"
        );
        for name in &names {
            assert!(output.contains(&format!("  {name}:")), "{output}");
        }
        let bytes = std::fs::read(&path).expect("publish must create the PDF");
        assert!(bytes.starts_with(b"%PDF"), "a real PDF was written");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn choosing_two_sheets_publishes_two_pages() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.add_layout("Sheet2").unwrap();
        app.tabs[i].scene.add_layout("Sheet3").unwrap();
        let names = paper_layouts(&mut app);
        let chosen = [names[0].clone(), names[1].clone()];
        let (_path_guard, path) = temp_pdf("two");

        let _ = app.run_command_line(&format!(
            "PUBLISH {} {},{}",
            path.display(),
            chosen[0],
            chosen[1]
        ));

        let output = all_output(&app);
        assert!(output.contains("Publishing 2 sheet(s)"), "{output}");
        assert!(output.contains("2 page(s)"), "{output}");
        assert!(!output.contains(&format!("  {}:", names[2])), "{output}");
        let bytes = std::fs::read(&path).expect("publish must create the PDF");
        assert!(bytes.starts_with(b"%PDF"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn an_unknown_sheet_name_is_refused_before_writing() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        paper_layouts(&mut app);
        let (_path_guard, path) = temp_pdf("unknown");

        let _ = app.run_command_line(&format!("PUBLISH {} MISSING-SHEET", path.display()));

        let output = all_output(&app);
        assert!(
            output.contains("no layout named 'MISSING-SHEET'"),
            "{output}"
        );
        assert!(
            !path.exists(),
            "nothing should be written on an unknown sheet"
        );
    }
}

#[cfg(test)]
mod mission_m042_tests;

#[cfg(test)]
mod mission_m055_tests;

#[cfg(test)]
mod mission_m058_tests;

#[cfg(test)]
mod mission_m059_tests;

#[cfg(test)]
mod mission_m061_tests {
    use super::super::super::*;
    use super::all_output;
    use document::entities::Line;
    use document::types::Vector3;

    fn temp_svg(tag: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join(format!("ocs_m061_{tag}.svg"));
        (dir, path)
    }

    fn add_diagonal(app: &mut OpenCADStudio) {
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .add_entity(document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(100.0, 60.0, 0.0),
            )));
    }

    fn viewbox(svg: &str) -> Option<(f64, f64)> {
        let start = svg.find("viewBox=\"")? + "viewBox=\"".len();
        let rest = &svg[start..];
        let end = rest.find('"')?;
        let mut numbers = rest[..end].split_whitespace();
        let _x = numbers.next()?.parse::<f64>().ok()?;
        let _y = numbers.next()?.parse::<f64>().ok()?;
        let width = numbers.next()?.parse::<f64>().ok()?;
        let height = numbers.next()?.parse::<f64>().ok()?;
        Some((width, height))
    }

    #[test]
    fn preview_writes_a_real_svg_with_the_layout_paper_aspect() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        add_diagonal(&mut app);
        let (_path_guard, path) = temp_svg("model");

        let _ = app.run_command_line(&format!("PREVIEW {}", path.display()));

        let output = all_output(&app);
        assert!(output.contains("Preview:"), "{output}");
        assert!(output.contains("297.0×210.0 mm"), "{output}");
        let svg = std::fs::read_to_string(&path).expect("the preview file must exist");
        assert!(svg.contains("<svg"), "a real SVG, not a stub");
        let (width, height) = viewbox(&svg).expect("the SVG has a viewBox");
        assert!((width - 297.0).abs() < 0.5, "viewBox width: {width}");
        assert!((height - 210.0).abs() < 0.5, "viewBox height: {height}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn preview_follows_the_layout_page_setup() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        add_diagonal(&mut app);
        app.tabs[i].scene.add_layout("Sheet1").unwrap();
        app.tabs[i].scene.initialize_layout_page_setup("Sheet1");
        app.tabs[i].scene.set_current_layout("Sheet1".into());
        app.tabs[i].scene.load_current_layout_state();
        let layout = app.tabs[i].scene.session.current_layout.clone();
        let mut ps = app.tabs[i].scene.session.effective_plot_settings().unwrap();
        ps.paper_size = "ISO_A3_(297.00_x_420.00_MM)".to_string();
        ps.paper_width = 297.0;
        ps.paper_height = 420.0;
        ps.rotation = document::objects::PlotRotation::Degrees90;
        app.tabs[i].scene.set_layout_plot_settings(&layout, &ps);
        let (_path_guard, path) = temp_svg("a3");

        let _ = app.run_command_line(&format!("PREVIEW {}", path.display()));

        let output = all_output(&app);
        assert!(output.contains("420.0×297.0 mm"), "{output}");
        let svg = std::fs::read_to_string(&path).expect("the preview file must exist");
        let (width, height) = viewbox(&svg).expect("the SVG has a viewBox");
        assert!(
            (width / height - 420.0 / 297.0).abs() < 0.01,
            "{width}x{height}"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_preview_of_empty_space_is_refused() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let (_path_guard, path) = temp_svg("empty");

        let _ = app.run_command_line(&format!("PREVIEW {}", path.display()));

        assert!(all_output(&app).contains("Nothing to preview"));
        assert!(!path.exists());
    }
}

#[cfg(test)]
mod mission_m070_tests;

#[cfg(test)]
mod mission_m076_tests;

#[cfg(test)]
mod mission_m078_tests;
