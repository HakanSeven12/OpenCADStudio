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
mod mission_m029_tests {
    use super::super::super::*;
    use super::all_output;

    #[test]
    fn scale_list_reports_ratio_and_in_use_count() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("SCALELISTEDIT ADD 1:75");
        let _ = app.run_command_line("CANNOSCALE 1:75");
        let _ = app.run_command_line("SCALELISTEDIT LIST");
        let output = all_output(&app);
        assert!(output.contains("1:75"), "{output}");
        assert!(output.contains("in use: 0"), "{output}");
        assert!(output.contains("(current)"), "{output}");
    }

    /// `SCALELISTEDIT ADD <name> <ratio>` adds a scale under its own name;
    /// the ratio alone still names the scale after itself.
    #[test]
    fn scale_list_add_takes_a_name_before_the_ratio() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("SCALELISTEDIT ADD Site_plan 1:500");
        let _ = app.run_command_line("SCALELISTEDIT ADD 1:75");
        let scales = app.tabs[app.active_tab].scene.scale_list();
        let names: Vec<&str> = scales.iter().map(|(name, ..)| name.as_str()).collect();
        assert!(names.contains(&"Site_plan"), "{names:?}");
        assert!(names.contains(&"1:75"), "{names:?}");
        let _ = app.run_command_line("CANNOSCALE Site_plan");
        let _ = app.run_command_line("SCALELISTEDIT LIST");
        let output = all_output(&app);
        assert!(
            output.contains("Site_plan  factor=0.002000  in use: 0  (current)"),
            "{output}"
        );
        let _ = app.run_command_line("SCALELISTEDIT ADD Site_plan 1:500");
        assert!(all_output(&app).contains("Scale Site_plan already exists."));
    }

    #[test]
    fn deleting_the_current_scale_is_refused() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("SCALELISTEDIT ADD 1:75");
        let _ = app.run_command_line("CANNOSCALE 1:75");
        let _ = app.run_command_line("SCALELISTEDIT DELETE 1:75");
        let output = all_output(&app);
        assert!(output.contains("Cannot delete the current annotation scale"));
        assert_eq!(
            app.tabs[app.active_tab]
                .scene
                .session.document
                .header
                .current_annotation_scale,
            "1:75"
        );
    }

    /// Deleting every unused scale at the -SCALELISTEDIT prompt keeps the
    /// scale a viewport keeps as its annotation scale.
    #[test]
    fn deleting_every_unused_scale_keeps_the_one_a_viewport_keeps() {
        use crate::command::StepInput;
        use crate::scene::annotative::ensure_scale_object;
        use document::entities::Viewport;
        use document::objects::Scale;
        use document::EntityType;

        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        {
            let document = &mut app.tabs[i].scene.session.document;
            let mut viewport = Viewport::new();
            viewport.id = 2;
            viewport.width = 100.0;
            viewport.height = 100.0;
            viewport.view_height = 5000.0;
            let viewport = document
                .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), "Layout1")
                .unwrap();
            let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
            ensure_scale_object(document, &Scale::new("1:20", 1.0, 20.0));
            document.set_viewport_annotation_scale(viewport, at_50);
        }

        let _ = app.run_command_line("-SCALELISTEDIT");
        for answer in ["D", "*", "E"] {
            let _ = app.feed_command(StepInput::Text(answer.to_string()));
        }
        let session = &app.tabs[i].scene.session;
        assert!(session.scale_object_handle("1:20").is_none(), "the unused scale goes");
        assert!(
            session.scale_object_handle("1:50").is_some(),
            "the scale the viewport keeps stays"
        );
    }

    #[test]
    fn an_unused_scale_can_be_deleted_and_disappears_from_the_list() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("SCALELISTEDIT ADD 1:75");
        let _ = app.run_command_line("SCALELISTEDIT DELETE 1:75");
        let _ = app.run_command_line("SCALELISTEDIT LIST");
        let output = all_output(&app);
        assert!(output.contains("Removed annotation scale 1:75"), "{output}");
        assert!(!output.contains("1:75  factor"), "{output}");
    }

    /// SCALELISTEDIT DELETE keeps a scale a viewport keeps as its annotation
    /// scale, here the sheet's own, and says why; FORCE still removes it.
    #[test]
    fn deleting_a_scale_the_sheet_keeps_needs_force() {
        use crate::scene::annotative::ensure_scale_object;
        use document::entities::Viewport;
        use document::objects::Scale;
        use document::EntityType;

        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        {
            let document = &mut app.tabs[i].scene.session.document;
            let mut sheet = Viewport::new();
            sheet.id = 1;
            sheet.width = 420.0;
            sheet.height = 297.0;
            sheet.view_height = 297.0;
            let sheet = document
                .add_entity_to_layout(EntityType::Viewport(Box::new(sheet)), "Layout1")
                .unwrap();
            let at_75 = ensure_scale_object(document, &Scale::new("1:75", 1.0, 75.0));
            document.set_viewport_annotation_scale(sheet, at_75);
        }

        let _ = app.run_command_line("SCALELISTEDIT DELETE 1:75");
        assert!(
            app.tabs[i].scene.session.scale_object_handle("1:75").is_some(),
            "the scale the sheet keeps stays in the list"
        );
        let output = all_output(&app);
        assert!(output.contains("1 viewport(s) keep it"), "{output}");

        let _ = app.run_command_line("SCALELISTEDIT DELETE FORCE 1:75");
        assert!(
            app.tabs[i].scene.session.scale_object_handle("1:75").is_none(),
            "FORCE still removes it"
        );
    }
}

#[cfg(test)]
mod mission_m051_tests {
    use super::super::super::*;
    use super::all_output;
    use document::entities::{Line, Text};
    use document::types::Vector3;

    fn add_note(app: &mut OpenCADStudio) -> (document::Handle, document::Handle) {
        let i = app.active_tab;
        let mut text = Text::with_value("NOTE", Vector3::ZERO);
        text.height = 2.0;
        let text = app.tabs[i]
            .scene
            .add_entity(document::EntityType::Text(Box::new(text)));
        let line = app.tabs[i]
            .scene
            .add_entity(document::EntityType::Line(Line::from_points(
                Vector3::new(-5.0, 0.5, 0.0),
                Vector3::new(15.0, 0.5, 0.0),
            )));
        (text, line)
    }

    fn masks(app: &OpenCADStudio) -> Vec<document::Handle> {
        app.tabs[app.active_tab]
            .scene
            .session.document
            .entities()
            .filter(|entity| matches!(entity, document::EntityType::Wipeout(_)))
            .map(|entity| entity.common().handle)
            .collect()
    }

    fn bounds(app: &OpenCADStudio, handle: document::Handle) -> ([f32; 3], [f32; 3]) {
        let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
        for wire in app.tabs[app.active_tab].scene.wire_models_for(&[handle]) {
            for point in &wire.points {
                for k in 0..3 {
                    min[k] = min[k].min(point[k]);
                    max[k] = max[k].max(point[k]);
                }
            }
        }
        (min, max)
    }

    fn mask_selection(app: &mut OpenCADStudio) {
        let _ = app.run_command_line("TEXTMASK");
        let _ = app.feed_command(crate::command::StepInput::Enter);
    }

    #[test]
    fn masking_text_adds_a_wipeout_and_off_removes_it_again() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let (text, _line) = add_note(&mut app);
        let i = app.active_tab;

        assert!(masks(&app).is_empty());
        app.tabs[i].scene.select_entity(text, false);
        mask_selection(&mut app);
        assert_eq!(masks(&app).len(), 1, "{}", all_output(&app));

        app.tabs[i].scene.select_entity(text, false);
        let _ = app.run_command_line("TEXTMASK OFF");
        assert!(masks(&app).is_empty(), "{}", all_output(&app));
        app.tabs[i].scene.select_entity(text, false);
        let record = app.tabs[i]
            .scene
            .session.document
            .get_entity(text)
            .unwrap()
            .common()
            .extended_data
            .get_record("TEXTMASK");
        assert!(record.is_none(), "the association must be dropped on OFF");
    }

    #[test]
    fn one_undo_takes_a_mask_away() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let (text, _line) = add_note(&mut app);
        let i = app.active_tab;
        app.tabs[i].scene.select_entity(text, false);
        mask_selection(&mut app);
        assert_eq!(masks(&app).len(), 1, "{}", all_output(&app));

        app.undo_active_tab();
        assert!(masks(&app).is_empty());
        assert!(app.tabs[i].scene.session.document.get_entity(text).is_some());
        app.redo_active_tab();
        assert_eq!(masks(&app).len(), 1);
    }

    #[test]
    fn a_larger_offset_grows_the_masked_area() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let (text, _line) = add_note(&mut app);
        let i = app.active_tab;

        app.tabs[i].scene.select_entity(text, false);
        mask_selection(&mut app);
        let before = masks(&app);
        assert_eq!(before.len(), 1);
        let (min_before, max_before) = bounds(&app, before[0]);

        let _ = app.run_command_line("TEXTMASK OFFSET 0.5");
        assert!(
            all_output(&app).contains("offset = 0.5"),
            "{}",
            all_output(&app)
        );
        assert_eq!(
            crate::io::drawing_variable(&app.tabs[i].scene.session.document, "TEXTMASKOFFSET").as_deref(),
            Some("0.5")
        );
        app.tabs[i].scene.select_entity(text, false);
        mask_selection(&mut app);
        let after = masks(&app);
        assert_eq!(after.len(), 1, "the old mask must be replaced, not stacked");
        let (min_after, max_after) = bounds(&app, after[0]);

        assert!(
            (max_after[0] - min_after[0]) > (max_before[0] - min_before[0]) + 0.2,
            "offset 0.5 must grow the mask: before {:?}, after {:?}",
            (min_before, max_before),
            (min_after, max_after)
        );
        assert!((min_after[0] - (min_before[0] - 0.2)).abs() < 1e-3);
    }

    #[test]
    fn off_without_a_selection_clears_every_mask_in_the_drawing() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let (text, _line) = add_note(&mut app);
        let i = app.active_tab;

        app.tabs[i].scene.select_entity(text, false);
        mask_selection(&mut app);
        app.tabs[i].scene.session.deselect_all();
        assert_eq!(masks(&app).len(), 1);

        let _ = app.run_command_line("TEXTMASK OFF");
        assert!(masks(&app).is_empty());
        assert!(all_output(&app).contains("removed 1 mask"));
    }
}

#[cfg(test)]
mod mission_m062_tests {
    use super::super::super::*;
    use super::all_output;
    use document::entities::Line;
    use document::types::Vector3;

    fn temp_pdf(tag: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join(format!("ocs_m062_{tag}.pdf"));
        (dir, path)
    }

    #[test]
    fn exporting_the_current_layout_writes_a_real_pdf_and_reports_it() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .add_entity(document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(100.0, 100.0, 0.0),
            )));
        let (_path_guard, path) = temp_pdf("current");

        let _ = app.run_command_line(&format!("EXPORTPDF {}", path.display()));

        let output = all_output(&app);
        assert!(output.contains("Exported:"), "{output}");
        assert!(output.contains("1 page(s)"), "{output}");
        assert!(output.contains("mm"), "{output}");
        let bytes = std::fs::read(&path).expect("the command must create the file");
        assert!(bytes.len() > 100, "a real PDF, not a stub: {output}");
        assert!(
            bytes.starts_with(b"%PDF"),
            "the file must carry a PDF header"
        );
    }

    #[test]
    fn exporting_all_layouts_reports_the_page_count() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .add_entity(document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(50.0, 25.0, 0.0),
            )));
        app.tabs[i].scene.add_layout("Sheet1").unwrap();
        app.tabs[i].scene.initialize_layout_page_setup("Sheet1");
        app.tabs[i].scene.add_layout_default_viewport("Sheet1");
        let expected_pages = app.tabs[i]
            .scene
            .layout_names()
            .into_iter()
            .filter(|name| name != "Model")
            .count();
        let (_path_guard, path) = temp_pdf("all");

        let _ = app.run_command_line(&format!("EXPORTPDF {} ALL", path.display()));

        let output = all_output(&app);
        assert!(output.contains("Exported:"), "{output}");
        assert!(
            output.contains(&format!("{expected_pages} page(s)")),
            "expected {expected_pages} paper layouts: {output}"
        );
        let bytes = std::fs::read(&path).expect("the command must create the file");
        assert!(bytes.starts_with(b"%PDF"));
    }

    #[test]
    fn a_missing_output_path_is_refused_with_usage_text() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("EXPORTPDF ");
        assert!(all_output(&app).contains("Usage: EXPORTPDF"));
    }

    fn temp_dwf(tag: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let (dir, path) = temp_pdf(tag);
        (dir, path.with_extension("dwf"))
    }

    #[test]
    fn exporting_the_current_layout_to_dwf_writes_it_as_a_sheet() {
        use crate::scene::model::underlay_vector::dwf as reader;
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .add_entity(document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(100.0, 100.0, 0.0),
            )));
        let layout = app.tabs[i].scene.session.current_layout.clone();
        let (_path_guard, path) = temp_dwf("current");

        let _ = app.run_command_line(&format!("EXPORTDWF {}", path.display()));

        let output = all_output(&app);
        assert!(output.contains("Exported:"), "{output}");
        assert!(output.contains("1 sheet(s)"), "{output}");
        assert!(output.contains("mm"), "{output}");
        let bytes = std::fs::read(&path).expect("the command must create the file");
        assert!(bytes.starts_with(b"(DWF V06.00)"), "the package tag");
        assert_eq!(reader::sheet_names(&bytes), Some(vec![layout.clone()]));
        let sheet = reader::sheet(&bytes, &layout).expect("the sheet opens");
        assert!(
            sheet.paths.iter().any(|path| path.stroke.is_some()),
            "the line is on the sheet: {output}"
        );
    }

    #[test]
    fn exporting_all_layouts_to_dwf_names_a_sheet_after_each() {
        use crate::scene::model::underlay_vector::dwf as reader;
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .add_entity(document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(50.0, 25.0, 0.0),
            )));
        app.tabs[i].scene.add_layout("Sheet1").unwrap();
        app.tabs[i].scene.initialize_layout_page_setup("Sheet1");
        app.tabs[i].scene.add_layout_default_viewport("Sheet1");
        let layouts: Vec<String> = app.tabs[i]
            .scene
            .layout_names()
            .into_iter()
            .filter(|name| name != "Model")
            .collect();
        let (_path_guard, path) = temp_dwf("all");

        let _ = app.run_command_line(&format!("EXPORTDWF {} ALL", path.display()));

        let output = all_output(&app);
        assert!(
            output.contains(&format!("{} sheet(s)", layouts.len())),
            "one sheet for each paper layout: {output}"
        );
        let bytes = std::fs::read(&path).expect("the command must create the file");
        let _ = std::fs::remove_file(&path);
        assert_eq!(reader::sheet_names(&bytes), Some(layouts));
    }

    #[test]
    fn a_missing_dwf_path_is_refused_with_usage_text() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("EXPORTDWF ");
        assert!(all_output(&app).contains("Usage: EXPORTDWF"));
    }
}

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
mod mission_m042_tests {
    use super::super::super::*;
    use super::all_output;
    use document::entities::Text;
    use document::types::Vector3;

    fn add_text(app: &mut OpenCADStudio) -> document::Handle {
        let i = app.active_tab;
        let text = app.tabs[i]
            .scene
            .add_entity(document::EntityType::Text(Box::new(Text::with_value(
                "OLD",
                Vector3::ZERO,
            ))));
        text
    }

    fn text_value(app: &OpenCADStudio, handle: document::Handle) -> String {
        match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
            Some(document::EntityType::Text(text)) => text.value.clone(),
            Some(document::EntityType::MText(text)) => text.value.clone(),
            _ => panic!("text host disappeared"),
        }
    }

    #[test]
    fn a_filename_field_is_inserted_and_follows_the_drawing_name() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.session.document.source_path = Some(r"C:\work\TITLEBLOCK.dwg".to_string());
        let text = add_text(&mut app);

        let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", text.value()));

        let output = all_output(&app);
        assert!(output.contains(r"\AcVar Filename"), "{output}");
        assert_eq!(text_value(&app, text), "TITLEBLOCK.dwg", "{output}");
        let (code, _) = crate::entities::field::whole_text_field(&app.tabs[i].scene.session.document, text)
            .expect("the text must carry a field expression");
        assert!(code.contains("Filename"), "{code}");

        app.tabs[i].scene.session.document.source_path = Some(r"C:\work\PLAN.dwg".to_string());
        let (changed, _) = crate::entities::field::update_fields(
            &mut app.tabs[i].scene.session.document,
            32,
            Some(&[text]),
        );
        assert_eq!(changed, vec![text]);
        assert_eq!(text_value(&app, text), "PLAN.dwg");
    }

    #[test]
    fn a_date_field_uses_the_requested_format() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let text = add_text(&mut app);

        let _ = app.run_command_line(&format!(r#"-FIELD {:X} DATE "yyyy/MM/dd""#, text.value()));

        let output = all_output(&app);
        assert!(output.contains("yyyy/MM/dd"), "{output}");
        let value = text_value(&app, text);
        let bytes = value.as_bytes();
        assert_eq!(bytes.len(), 10, "date value: {value}");
        assert_eq!(bytes[4], b'/');
        assert_eq!(bytes[7], b'/');
        assert!(
            value.chars().filter(char::is_ascii_digit).count() == 8,
            "{value}"
        );
    }

    /// #4913: an attribute of a block reference takes a field too.
    #[test]
    fn a_field_goes_onto_an_attribute() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.session.document.source_path = Some(r"C:\work\SHEET.dwg".to_string());
        let mut insert = document::entities::Insert::new("FRAME", document::types::Vector3::new(0.0, 0.0, 0.0));
        insert
            .attributes
            .push(document::entities::AttributeEntity::new("TITLE".into(), "old".into()));
        let insert = app.tabs[i].scene.add_entity(document::EntityType::Insert(Box::new(insert)));
        let attribute = |app: &OpenCADStudio| match app.tabs[i].scene.session.document.get_entity(insert) {
            Some(document::EntityType::Insert(ins)) => ins.attributes[0].clone(),
            _ => panic!("the insert is gone"),
        };
        let handle = attribute(&app).common.handle;

        let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", handle.value()));

        assert_eq!(attribute(&app).get_value(), "SHEET.dwg", "{}", all_output(&app));
        let (code, _) = crate::entities::field::whole_text_field(&app.tabs[i].scene.session.document, handle)
            .expect("the attribute carries the field");
        assert!(code.contains("Filename"), "{code}");
    }

    /// The block FRAME with one attribute definition, TITLE, in a drawing
    /// named SHEET.dwg. Returns the definition.
    fn tagged_block(app: &mut OpenCADStudio) -> document::Handle {
        use document::entities::AttributeDefinition;
        use document::EntityType;
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let scene = &mut app.tabs[app.active_tab].scene;
        scene.session.document.source_path = Some(r"C:\work\SHEET.dwg".to_string());
        scene.define_block_raw(
            "FRAME",
            Vector3::ZERO,
            vec![EntityType::AttributeDefinition(Box::new(AttributeDefinition {
                insertion_point: Vector3::new(2.0, 2.0, 0.0),
                height: 1.0,
                ..AttributeDefinition::new("TITLE".into(), "Title".into(), "old".into())
            }))],
        );
        let document = &scene.session.document;
        document
            .block_records
            .get("FRAME")
            .expect("the block")
            .entity_handles
            .iter()
            .copied()
            .find(|h| {
                matches!(
                    document.get_entity(*h),
                    Some(EntityType::AttributeDefinition(_))
                )
            })
            .expect("the definition")
    }

    fn definition(
        app: &OpenCADStudio,
        handle: document::Handle,
    ) -> &document::entities::AttributeDefinition {
        let document = &app.tabs[app.active_tab].scene.session.document;
        match document.get_entity(handle) {
            Some(document::EntityType::AttributeDefinition(definition)) => definition,
            _ => panic!("the definition is gone"),
        }
    }

    fn field_code(app: &OpenCADStudio, handle: document::Handle) -> Option<String> {
        let document = &app.tabs[app.active_tab].scene.session.document;
        crate::entities::field::whole_text_field(document, handle).map(|(code, _)| code)
    }

    /// The TITLE attribute of the one placed reference of FRAME.
    fn placed_title(app: &OpenCADStudio) -> document::entities::AttributeEntity {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Insert(insert) if insert.block_name == "FRAME" => {
                    insert.attributes.iter().find(|a| a.tag == "TITLE").cloned()
                }
                _ => None,
            })
            .expect("a placed TITLE")
    }

    fn place_frame(app: &mut OpenCADStudio) {
        let i = app.active_tab;
        let _ = app.run_command_line("-INSERT FRAME 0,0 1 1 0");
        for _ in 0..4 {
            if app.tabs[i].active_cmd.is_some() {
                let _ = app.feed_active_cmd("");
            }
        }
        app.finish_pending_history(i);
    }

    #[test]
    fn a_field_goes_onto_an_attribute_definition() {
        let mut app = OpenCADStudio::new_for_test();
        let handle = tagged_block(&mut app);
        let i = app.active_tab;
        app.tabs[i].dirty = false;

        let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", handle.value()));

        assert_eq!(
            definition(&app, handle).default_value,
            "SHEET.dwg",
            "{}",
            all_output(&app)
        );
        let code = field_code(&app, handle).expect("the definition carries the field");
        assert!(code.contains("Filename"), "{code}");
        assert!(app.tabs[i].dirty);
    }

    #[test]
    fn a_block_inserted_after_the_field_shows_its_value() {
        let mut app = OpenCADStudio::new_for_test();
        let handle = tagged_block(&mut app);
        let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", handle.value()));

        place_frame(&mut app);

        let title = placed_title(&app);
        assert_eq!(title.get_value(), "SHEET.dwg", "{}", all_output(&app));
        let document = &app.tabs[app.active_tab].scene.session.document;
        assert!(crate::entities::field::common_hosts_field(
            document,
            &title.common
        ));
    }

    #[test]
    fn placed_references_follow_the_new_field_after_attsync() {
        let mut app = OpenCADStudio::new_for_test();
        let handle = tagged_block(&mut app);
        place_frame(&mut app);

        let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", handle.value()));
        assert_eq!(
            placed_title(&app).get_value(),
            "old",
            "only ATTSYNC reaches it"
        );
        let _ = app.run_command_line("ATTSYNC FRAME");

        assert_eq!(
            placed_title(&app).get_value(),
            "SHEET.dwg",
            "{}",
            all_output(&app)
        );
    }

    #[test]
    fn a_field_on_a_definition_is_undone_in_one_step() {
        let mut app = OpenCADStudio::new_for_test();
        let handle = tagged_block(&mut app);
        let i = app.active_tab;
        app.finish_pending_history(i);
        let before = app.tabs[i].history.undo_stack.len();

        let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", handle.value()));
        app.finish_pending_history(i);
        assert_eq!(app.tabs[i].history.undo_stack.len(), before + 1);
        app.undo_steps(1);

        assert_eq!(definition(&app, handle).default_value, "old");
        assert_eq!(field_code(&app, handle), None);
    }

    #[test]
    fn a_definition_on_a_locked_layer_takes_no_field() {
        let mut app = OpenCADStudio::new_for_test();
        let handle = tagged_block(&mut app);
        let i = app.active_tab;
        app.finish_pending_history(i);
        let layer = definition(&app, handle).common.layer.clone();
        app.tabs[i]
            .scene
            .session
            .document
            .layers
            .get_mut(&layer)
            .expect("the layer of the definition")
            .flags
            .locked = true;
        let before = app.tabs[i].history.undo_stack.len();

        let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", handle.value()));
        app.finish_pending_history(i);

        assert_eq!(definition(&app, handle).default_value, "old");
        assert_eq!(field_code(&app, handle), None);
        assert_eq!(app.tabs[i].history.undo_stack.len(), before);
        let output = all_output(&app);
        assert!(output.contains("locked layer"), "{output}");
    }

    #[test]
    fn a_multiline_definition_shows_the_field_in_both_texts() {
        let mut app = OpenCADStudio::new_for_test();
        let handle = tagged_block(&mut app);
        let i = app.active_tab;
        if let Some(document::EntityType::AttributeDefinition(definition)) =
            app.tabs[i].scene.session.document.get_entity_mut(handle)
        {
            let mut text = document::entities::MText::new();
            text.value = "old".into();
            definition.is_multiline = true;
            definition.embedded_mtext = Some(Box::new(text));
        }

        let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", handle.value()));

        let definition = definition(&app, handle);
        assert_eq!(
            definition.default_value,
            "SHEET.dwg",
            "{}",
            all_output(&app)
        );
        let text = definition.embedded_mtext.as_ref().expect("still multiline");
        assert_eq!(text.value, "SHEET.dwg");
    }

    #[test]
    fn the_field_of_a_definition_can_be_read_back() {
        let mut app = OpenCADStudio::new_for_test();
        let handle = tagged_block(&mut app);
        let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", handle.value()));

        let _ = app.run_command_line(&format!("-FIELD {:X}", handle.value()));

        let output = all_output(&app);
        let shown = output.matches(r"Field: %<\AcVar Filename").count();
        assert_eq!(shown, 2, "once set, once read: {output}");
    }

    #[test]
    fn a_field_code_with_its_brackets_still_updates() {
        let mut app = OpenCADStudio::new_for_test();
        let handle = tagged_block(&mut app);
        let i = app.active_tab;

        let _ = app.run_command_line(&format!(
            r#"-FIELD {:X} CODE "%<\AcVar Filename>%""#,
            handle.value()
        ));

        assert_eq!(
            field_code(&app, handle).as_deref(),
            Some(r"\AcVar Filename")
        );
        let document = &mut app.tabs[i].scene.session.document;
        document.source_path = Some(r"C:\work\RENAMED.dwg".to_string());
        crate::entities::field::update_fields(document, 2, None);
        let value = &definition(&app, handle).default_value;
        assert!(value.contains("RENAMED"), "{value}");
    }

    #[test]
    fn a_line_still_takes_no_field() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let line =
            document::entities::Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
        let line = document::EntityType::Line(line);
        let line = app.tabs[i].scene.add_entity(line);

        let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", line.value()));

        let output = all_output(&app);
        assert!(
            output.contains("must name a Text, MText or attribute object"),
            "{output}"
        );
    }

    #[test]
    fn the_expression_can_be_read_back_without_changing_it() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let text = add_text(&mut app);
        let _ = app.run_command_line(&format!("-FIELD {:X} FILENAME", text.value()));
        let before = text_value(&app, text);

        let _ = app.run_command_line(&format!("-FIELD {:X}", text.value()));

        let output = all_output(&app);
        assert!(output.contains("Field: %<"), "{output}");
        assert!(output.contains(r"\AcVar Filename"), "{output}");
        assert_eq!(text_value(&app, text), before);
    }
}

#[cfg(test)]
mod mission_m055_tests {
    use super::super::super::*;
    use super::all_output;

    fn enter_layout(app: &mut OpenCADStudio) {
        let i = app.active_tab;
        let name = app.tabs[i]
            .scene
            .layout_names()
            .into_iter()
            .find(|name| name != "Model")
            .expect("a paper layout");
        app.tabs[i].scene.set_current_layout(name);
        app.tabs[i].scene.load_current_layout_state();
    }

    fn viewport_rects(app: &OpenCADStudio) -> Vec<(i64, i64, i64, i64)> {
        let i = app.active_tab;
        let layout_block = app.tabs[i].scene.current_layout_block_handle_pub();
        let mut rects: Vec<(i64, i64, i64, i64)> = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Viewport(vp)
                    if vp.id > 1 && vp.common.owner_handle == layout_block =>
                {
                    Some((
                        (vp.center.x * 1000.0).round() as i64,
                        (vp.center.y * 1000.0).round() as i64,
                        (vp.width * 1000.0).round() as i64,
                        (vp.height * 1000.0).round() as i64,
                    ))
                }
                _ => None,
            })
            .collect();
        rects.sort();
        rects
    }

    #[test]
    fn four_viewports_can_be_saved_and_restored_after_deleting_two() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        enter_layout(&mut app);

        let _ = app.run_command_line("VPORTS 4");
        let _ = app.feed_active_cmd("F");
        assert_eq!(viewport_rects(&app).len(), 4, "{}", all_output(&app));
        let saved = viewport_rects(&app);

        let _ = app.run_command_line("VPORTS SAVE FOUR");
        assert!(all_output(&app).contains("saved configuration 'FOUR'"));
        let i = app.active_tab;
        let layout_block = app.tabs[i].scene.current_layout_block_handle_pub();
        let two: Vec<document::Handle> = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Viewport(vp)
                    if vp.id > 1 && vp.common.owner_handle == layout_block =>
                {
                    Some(vp.common.handle)
                }
                _ => None,
            })
            .take(2)
            .collect();
        app.tabs[i].scene.erase_entities(&two);
        assert_eq!(viewport_rects(&app).len(), 2);

        let _ = app.run_command_line("VPORTS RESTORE FOUR");
        assert!(all_output(&app).contains("restored 'FOUR' with 4 viewport(s)"));
        assert_eq!(
            viewport_rects(&app),
            saved,
            "restore must recreate the same rectangles"
        );
    }

    #[test]
    fn saved_configurations_are_listed_and_can_be_deleted() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        enter_layout(&mut app);
        let _ = app.run_command_line("VPORTS 2V");
        let _ = app.feed_active_cmd("F");
        let _ = app.run_command_line("VPORTS SAVE TWO");

        let _ = app.run_command_line("VPORTS LIST");
        let output = all_output(&app);
        assert!(output.contains("TWO  (2 viewport(s))"), "{output}");

        let _ = app.run_command_line("VPORTS DELETE TWO");
        let output = all_output(&app);
        assert!(output.contains("deleted 'TWO'"), "{output}");
        let before = app.command_line.history.len();
        let _ = app.run_command_line("VPORTS LIST");
        let listed = app.command_line.history[before..]
            .iter()
            .map(|e| e.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!listed.contains("TWO  (2 viewport(s))"), "{listed}");
        assert!(
            listed.contains("No saved viewport configurations."),
            "{listed}"
        );

        let _ = app.run_command_line("VPORTS RESTORE TWO");
        assert!(all_output(&app).contains("no saved configuration named 'TWO'"));
    }

    #[test]
    fn restoring_an_unknown_configuration_names_the_missing_one() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        enter_layout(&mut app);

        let _ = app.run_command_line("VPORTS RESTORE NOPE");

        assert!(all_output(&app).contains("no saved configuration named 'NOPE'"));
    }
}

#[cfg(test)]
mod mission_m058_tests {
    use super::super::super::*;
    use super::all_output;

    fn enter_layout(app: &mut OpenCADStudio) {
        let i = app.active_tab;
        let name = app.tabs[i]
            .scene
            .layout_names()
            .into_iter()
            .find(|name| name != "Model")
            .expect("a paper layout");
        app.tabs[i].scene.set_current_layout(name);
        app.tabs[i].scene.load_current_layout_state();
    }

    fn viewports(app: &OpenCADStudio) -> Vec<document::Handle> {
        let i = app.active_tab;
        let layout_block = app.tabs[i].scene.current_layout_block_handle_pub();
        app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Viewport(vp)
                    if vp.id > 1 && vp.common.owner_handle == layout_block =>
                {
                    Some(vp.common.handle)
                }
                _ => None,
            })
            .collect()
    }

    fn vp(app: &OpenCADStudio, handle: document::Handle) -> &document::entities::Viewport {
        match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
            Some(document::EntityType::Viewport(vp)) => vp,
            _ => panic!("viewport missing"),
        }
    }

    #[test]
    fn maximizing_keeps_the_scale_and_restoring_puts_the_viewport_back() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        enter_layout(&mut app);
        let _ = app.run_command_line("VPORTS 2H");
        let _ = app.feed_active_cmd("F");
        let handles = viewports(&app);
        assert_eq!(handles.len(), 2, "{}", all_output(&app));
        let (target, other) = (handles[0], handles[1]);
        let i = app.active_tab;

        let ((x0, y0), (x1, y1)) = app.tabs[i].scene.printable_area_limits().unwrap();
        if let Some(document::EntityType::Viewport(vp)) =
            app.tabs[i].scene.session.document.get_entity_mut(target)
        {
            // 1:50, as a view 50 times the viewport's height: with no view
            // height the sheet frames the model by itself, not at 1:50.
            vp.custom_scale = 0.02;
            vp.view_height = vp.height * 50.0;
            vp.status.locked = true;
        }
        app.tabs[i].scene.session.active_viewport = Some(target);
        let before = vp(&app, target).clone();
        let other_before = vp(&app, other).clone();

        let _ = app.run_command_line("VPMAX");

        let output = all_output(&app);
        assert!(output.contains("scale 1:50"), "{output}");
        let maximized = vp(&app, target);
        assert!((maximized.width - (x1 - x0)).abs() < 1e-6);
        assert!((maximized.height - (y1 - y0)).abs() < 1e-6);
        assert!((maximized.center.x - (x0 + x1) / 2.0).abs() < 1e-6);
        assert!(maximized.status.locked, "the lock state must survive");
        assert!(
            (crate::scene::vp_effective_scale(
                maximized.custom_scale,
                maximized.view_height,
                maximized.height
            ) - 0.02)
                .abs()
                < 1e-9
        );

        let _ = app.run_command_line("VPMIN");

        let restored = vp(&app, target);
        assert!((restored.width - before.width).abs() < 1e-9);
        assert!((restored.height - before.height).abs() < 1e-9);
        assert!((restored.center.x - before.center.x).abs() < 1e-9);
        assert!((restored.center.z - before.center.z).abs() < 1e-9);
        assert!((restored.view_target.x - before.view_target.x).abs() < 1e-9);
        assert!(restored.status.locked);
        assert!(
            (crate::scene::vp_effective_scale(
                restored.custom_scale,
                restored.view_height,
                restored.height
            ) - 0.02)
                .abs()
                < 1e-9
        );
        assert_eq!(
            app.tabs[i].scene.session.active_viewport, None,
            "VPMIN returns to the sheet"
        );
        let other_after = vp(&app, other);
        assert!((other_after.width - other_before.width).abs() < 1e-9);
        assert!((other_after.center.x - other_before.center.x).abs() < 1e-9);
    }

    #[test]
    fn restoring_without_maximizing_is_refused() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        enter_layout(&mut app);
        let _ = app.run_command_line("VPORTS SINGLE");
        let _ = app.feed_active_cmd("F");

        let _ = app.run_command_line("VPMIN");

        assert!(all_output(&app).contains("no viewport is maximized"));
    }

    #[test]
    fn maximizing_in_model_space_is_refused() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);

        let _ = app.run_command_line("VPMAX");

        assert!(all_output(&app).contains("switch to a paper layout first"));
    }

    #[test]
    fn maximizing_centres_the_viewport_on_the_printable_area() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        enter_layout(&mut app);
        let _ = app.run_command_line("VPORTS SINGLE");
        let _ = app.feed_active_cmd("F");
        let handles = viewports(&app);
        assert_eq!(handles.len(), 1, "{}", all_output(&app));
        let i = app.active_tab;
        let ((x0, y0), (x1, y1)) = app.tabs[i].scene.printable_area_limits().unwrap();
        app.tabs[i].scene.session.active_viewport = Some(handles[0]);

        let _ = app.run_command_line("VPMAX");

        let center = vp(&app, handles[0]).center;
        let expected = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0);
        assert!(
            (center.x - expected.0).abs() < 1e-6
                && (center.y - expected.1).abs() < 1e-6
                && center.z.abs() < 1e-6,
            "the maximized viewport is centred on the printable area at {expected:?}; \
             its centre is ({}, {}, {})",
            center.x,
            center.y,
            center.z
        );
    }

    /// Two viewports from `VPORTS 2H`, the first one active.
    fn two_viewports() -> (OpenCADStudio, document::Handle) {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        enter_layout(&mut app);
        let _ = app.run_command_line("VPORTS 2H");
        let _ = app.feed_active_cmd("F");
        let handles = viewports(&app);
        assert_eq!(handles.len(), 2, "{}", all_output(&app));
        let i = app.active_tab;
        app.tabs[i].scene.session.active_viewport = Some(handles[0]);
        (app, handles[0])
    }

    /// The rectangle the sheet outlines `viewport` with: the bounds of the
    /// wire named after it, from the sheet's cached wires.
    fn drawn_outline(app: &OpenCADStudio, viewport: document::Handle) -> [f64; 4] {
        let wires = app.tabs[app.active_tab].scene.entity_wires_arc();
        let outline = wires
            .wires
            .iter()
            .find(|wire| wire.name == viewport.value().to_string())
            .expect("the sheet outlines the viewport");
        // The drawn line itself: the wire's box also reaches the viewport's
        // snap points, its rectangle's corners.
        let mut drawn = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for (k, high) in outline.points.iter().enumerate() {
            let low = outline.points_low.get(k).unwrap_or([0.0; 3]);
            let (x, y) = (
                high[0] as f64 + low[0] as f64,
                high[1] as f64 + low[1] as f64,
            );
            if x.is_finite() && y.is_finite() {
                drawn = [
                    drawn[0].min(x),
                    drawn[1].min(y),
                    drawn[2].max(x),
                    drawn[3].max(y),
                ];
            }
        }
        drawn
    }

    /// The rectangle `viewport` covers on the sheet.
    fn covered(app: &OpenCADStudio, viewport: document::Handle) -> [f64; 4] {
        let vp = vp(app, viewport);
        let (half_width, half_height) = (vp.width / 2.0, vp.height / 2.0);
        [
            vp.center.x - half_width,
            vp.center.y - half_height,
            vp.center.x + half_width,
            vp.center.y + half_height,
        ]
    }

    fn same_rectangle(a: [f64; 4], b: [f64; 4]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3)
    }

    #[test]
    fn maximizing_redraws_the_viewport_outline() {
        let (mut app, target) = two_viewports();
        assert!(same_rectangle(
            drawn_outline(&app, target),
            covered(&app, target)
        ));

        let _ = app.run_command_line("VPMAX");

        let (drawn, maximized) = (drawn_outline(&app, target), covered(&app, target));
        assert!(
            same_rectangle(drawn, maximized),
            "the sheet outlines the maximized viewport at {maximized:?}, not at {drawn:?}"
        );
    }

    #[test]
    fn restoring_redraws_the_viewport_outline() {
        let (mut app, target) = two_viewports();
        let _ = app.run_command_line("VPMAX");
        // A wheel zoom inside the maximized viewport redraws the sheet with
        // the maximized outline.
        let i = app.active_tab;
        app.tabs[i].scene.zoom_active_viewport(1.0, None);
        assert!(same_rectangle(
            drawn_outline(&app, target),
            covered(&app, target)
        ));

        let _ = app.run_command_line("VPMIN");

        let (drawn, restored) = (drawn_outline(&app, target), covered(&app, target));
        assert!(
            same_rectangle(drawn, restored),
            "the sheet outlines the restored viewport at {restored:?}, not at {drawn:?}"
        );
    }

    /// A new drawing with a short model line, on a paper layout with the four
    /// viewports of `VPORTS 4`, one in each corner of the sheet. Returns the
    /// line.
    fn sheet_over_a_line(app: &mut OpenCADStudio) -> document::Handle {
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let line = app.tabs[i].scene.add_entity(document::EntityType::Line(
            document::entities::Line::from_points(
                document::types::Vector3::new(480.0, 290.0, 0.0),
                document::types::Vector3::new(520.0, 310.0, 0.0),
            ),
        ));
        enter_layout(app);
        let _ = app.run_command_line("VPORTS 4");
        let _ = app.feed_active_cmd("F");
        assert_eq!(viewports(app).len(), 4, "{}", all_output(app));
        line
    }

    /// Where `points` of the model show on the sheet through `viewport`.
    fn on_sheet(
        app: &OpenCADStudio,
        viewport: document::Handle,
        points: &[glam::DVec3],
    ) -> Vec<glam::DVec3> {
        let frame = app.tabs[app.active_tab]
            .scene
            .viewport_frame(viewport)
            .expect("the viewport shows the model on the sheet");
        points
            .iter()
            .map(|&point| frame.model_to_paper(point))
            .collect()
    }

    #[test]
    fn maximizing_keeps_the_model_where_it_is_on_the_sheet() {
        use document::types::Vector3;
        let target = Vector3::new(500.0, 300.0, 0.0);
        // The view: its direction, twist, target and centre, and whether
        // VPMAX starts on the sheet. The last two are views saved with their
        // target at the origin and their position in the view centre.
        let cases = [
            (
                "plan view",
                Vector3::UNIT_Z,
                0.0,
                target,
                Vector3::ZERO,
                false,
            ),
            (
                "twisted plan view",
                Vector3::UNIT_Z,
                30f64.to_radians(),
                target,
                Vector3::ZERO,
                false,
            ),
            (
                "isometric view",
                Vector3::new(-1.0, -1.0, 1.0),
                0.0,
                target,
                Vector3::ZERO,
                false,
            ),
            (
                "view centre, from the sheet",
                Vector3::UNIT_Z,
                0.0,
                Vector3::ZERO,
                target,
                true,
            ),
            (
                "isometric view centre, from the sheet",
                Vector3::new(-1.0, -1.0, 1.0),
                0.0,
                Vector3::ZERO,
                target,
                true,
            ),
        ];
        for (case, direction, twist, view_target, view_center, from_the_sheet) in cases {
            let mut app = OpenCADStudio::new_for_test();
            sheet_over_a_line(&mut app);
            let i = app.active_tab;
            let viewport = app.tabs[i].scene.first_user_viewport().expect("a viewport");
            if let Some(document::EntityType::Viewport(vp)) =
                app.tabs[i].scene.session.document.get_entity_mut(viewport)
            {
                vp.view_direction = direction;
                vp.twist_angle = twist;
                vp.view_target = view_target;
                vp.view_center = view_center;
                vp.view_height = vp.height * 50.0; // 1:50
                vp.custom_scale = 0.02;
            }
            app.tabs[i].scene.notify_viewport_changed(viewport);
            if !from_the_sheet {
                app.tabs[i].scene.session.active_viewport = Some(viewport);
            }
            let (center, height) = (vp(&app, viewport).center, vp(&app, viewport).height);
            let points = [
                glam::DVec3::new(500.0, 300.0, 0.0),
                glam::DVec3::new(540.0, 325.0, 0.0),
                glam::DVec3::new(470.0, 310.0, 15.0),
            ];
            let before = on_sheet(&app, viewport, &points);

            let _ = app.run_command_line("VPMAX");

            // The viewport grew, and its centre moved right and down the sheet.
            let maximized = vp(&app, viewport);
            assert!(
                maximized.height > height + 1.0
                    && (maximized.center.x - center.x).abs() > 1.0
                    && (maximized.center.y - center.y).abs() > 1.0,
                "{case}: {}",
                all_output(&app)
            );
            let after = on_sheet(&app, viewport, &points);
            for (point, (before, after)) in points.iter().zip(before.iter().zip(&after)) {
                assert!(
                    (*after - *before).length() < 1e-3,
                    "{case}: the model point {point} moved on the sheet from {before} to {after}"
                );
            }
        }
    }

    #[test]
    fn maximizing_from_inside_keeps_a_view_the_sheet_frames_in_place() {
        use document::types::Vector3;
        // Inside the viewport with a view the sheet frames by itself, as an
        // undo inside it can leave one: a view with no height, and a view
        // saved at the origin whose centre misses the model.
        let cases = [
            (
                "no view height",
                Vector3::new(500.0, 300.0, 0.0),
                Vector3::ZERO,
                0.0,
            ),
            (
                "a view saved at the origin that misses the model",
                Vector3::ZERO,
                Vector3::new(5000.0, -3000.0, 0.0),
                50.0,
            ),
        ];
        // Every case reports what moved, so one case does not hide another.
        let close = |a: glam::DVec3, b: glam::DVec3| (a - b).length() < 1e-3;
        let mut moved = Vec::new();
        for (case, view_target, view_center, model_per_sheet) in cases {
            let mut app = OpenCADStudio::new_for_test();
            sheet_over_a_line(&mut app);
            let i = app.active_tab;
            // The sheet frames the line at about 2:1, so the points show
            // apart from one another.
            app.tabs[i].scene.display_settings.local_extent_max = 25.0;
            let viewport = app.tabs[i].scene.first_user_viewport().expect("a viewport");
            if let Some(document::EntityType::Viewport(vp)) =
                app.tabs[i].scene.session.document.get_entity_mut(viewport)
            {
                vp.view_target = view_target;
                vp.view_center = view_center;
                vp.view_height = vp.height * model_per_sheet;
            }
            app.tabs[i].scene.notify_viewport_changed(viewport);
            app.tabs[i].scene.session.active_viewport = Some(viewport);
            let points = [
                glam::DVec3::new(500.0, 300.0, 0.0),
                glam::DVec3::new(540.0, 325.0, 0.0),
                glam::DVec3::new(470.0, 310.0, 15.0),
            ];
            let before = on_sheet(&app, viewport, &points);
            let centre = vp(&app, viewport).center;
            assert!(
                close(before[0], glam::DVec3::new(centre.x, centre.y, 0.0)),
                "{case}: the sheet frames the model by itself, so the line's middle shows \
                 at the viewport's centre {centre:?}, not at {}",
                before[0]
            );

            let _ = app.run_command_line("VPMAX");

            let after = on_sheet(&app, viewport, &points);
            for (point, (before, after)) in points.iter().zip(before.iter().zip(&after)) {
                if !close(*after, *before) {
                    moved.push(format!(
                        "{case}: VPMAX moved the model point {point} on the sheet from {before} to {after}"
                    ));
                }
            }

            let _ = app.run_command_line("VPMIN");

            let restored = on_sheet(&app, viewport, &points);
            for (point, (before, restored)) in points.iter().zip(before.iter().zip(&restored)) {
                if !close(*restored, *before) {
                    moved.push(format!(
                        "{case}: after VPMIN the model point {point} shows at {restored}, not at {before}"
                    ));
                }
            }
        }
        assert!(moved.is_empty(), "{}", moved.join("\n"));
    }

    #[test]
    fn restoring_gives_back_the_whole_view() {
        use document::types::Vector3;
        let (mut app, viewport) = two_viewports();
        let i = app.active_tab;
        let layer = app.tabs[i]
            .scene
            .session
            .document
            .layers
            .get("0")
            .map(|layer| layer.handle)
            .expect("layer 0");
        if let Some(document::EntityType::Viewport(vp)) =
            app.tabs[i].scene.session.document.get_entity_mut(viewport)
        {
            vp.view_target = Vector3::new(500.0, 300.0, 0.0);
            vp.view_center = Vector3::new(2.0, 3.0, 0.0);
            vp.view_height = vp.height * 50.0;
            vp.custom_scale = 0.02;
            vp.twist_angle = 0.25;
            vp.front_clip_z = 5.0;
            vp.back_clip_z = -5.0;
        }
        let before = vp(&app, viewport).clone();

        let _ = app.run_command_line("VPMAX");
        // While maximized: a wheel zoom at the cursor, a pan, a view turned in
        // 3-D with its own centre, twist, lens and clipping, a layer frozen in
        // the viewport, and its display locked.
        let center = vp(&app, viewport).center;
        app.tabs[i].scene.zoom_active_viewport(
            2.0,
            Some(glam::Vec2::new(
                center.x as f32 + 20.0,
                center.y as f32 + 10.0,
            )),
        );
        app.tabs[i].scene.pan_active_viewport(
            30.0,
            -20.0,
            iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(1000.0, 800.0)),
        );
        if let Some(document::EntityType::Viewport(vp)) =
            app.tabs[i].scene.session.document.get_entity_mut(viewport)
        {
            vp.view_direction = Vector3::new(1.0, -1.0, 1.0);
            vp.view_center = Vector3::new(7.0, -4.0, 0.0);
            vp.twist_angle = 0.5;
            vp.lens_length = 35.0;
            vp.status.perspective = true;
            vp.status.front_clipping = true;
            vp.status.back_clipping = true;
            vp.status.front_clip_not_at_eye = true;
            vp.front_clip_z = 12.0;
            vp.back_clip_z = -12.0;
            vp.custom_scale = 0.01;
            vp.frozen_layers.push(layer);
            vp.status.locked = true;
        }
        assert_ne!(vp(&app, viewport).view_target, before.view_target);

        let _ = app.run_command_line("VPMIN");

        let restored = vp(&app, viewport);
        assert_eq!(
            (restored.center, restored.width, restored.height),
            (before.center, before.width, before.height)
        );
        assert_eq!(restored.view_target, before.view_target);
        assert_eq!(restored.view_center, before.view_center);
        assert_eq!(restored.view_height, before.view_height);
        assert_eq!(restored.custom_scale, before.custom_scale);
        assert_eq!(restored.view_direction, before.view_direction);
        assert_eq!(restored.twist_angle, before.twist_angle);
        assert_eq!(restored.lens_length, before.lens_length);
        assert_eq!(
            (restored.front_clip_z, restored.back_clip_z),
            (before.front_clip_z, before.back_clip_z)
        );
        let flags = |vp: &document::entities::Viewport| {
            (
                vp.status.perspective,
                vp.status.front_clipping,
                vp.status.back_clipping,
                vp.status.front_clip_not_at_eye,
            )
        };
        assert_eq!(flags(restored), flags(&before));
        assert!(
            restored.frozen_layers.contains(&layer),
            "a layer frozen in the viewport while maximized stays frozen"
        );
        assert!(restored.status.locked, "a lock set while maximized stays");
    }

    #[test]
    fn restoring_gives_back_a_view_saved_in_its_centre() {
        use document::types::Vector3;
        // From the sheet, a view saved with its target at the origin and its
        // position in the view centre: entering the viewport moves the
        // position into the target, and VPMIN puts the view back as saved.
        let mut app = OpenCADStudio::new_for_test();
        sheet_over_a_line(&mut app);
        let i = app.active_tab;
        let viewport = app.tabs[i].scene.first_user_viewport().expect("a viewport");
        if let Some(document::EntityType::Viewport(vp)) =
            app.tabs[i].scene.session.document.get_entity_mut(viewport)
        {
            vp.view_target = Vector3::ZERO;
            vp.view_center = Vector3::new(500.0, 300.0, 0.0);
            vp.view_height = vp.height * 50.0; // 1:50
            vp.custom_scale = 0.02;
        }
        app.tabs[i].scene.notify_viewport_changed(viewport);
        let before = vp(&app, viewport).clone();
        let points = [
            glam::DVec3::new(500.0, 300.0, 0.0),
            glam::DVec3::new(540.0, 325.0, 0.0),
        ];
        let shown = on_sheet(&app, viewport, &points);

        let _ = app.run_command_line("VPMAX");

        assert_ne!(
            vp(&app, viewport).view_center,
            before.view_center,
            "precondition: VPMAX enters the viewport, which moves its view centre into the \
             target"
        );

        let _ = app.run_command_line("VPMIN");

        let restored = vp(&app, viewport);
        assert_eq!(
            (
                restored.view_target,
                restored.view_center,
                restored.view_height
            ),
            (before.view_target, before.view_center, before.view_height)
        );
        let after = on_sheet(&app, viewport, &points);
        for (point, (shown, after)) in points.iter().zip(shown.iter().zip(&after)) {
            assert!(
                (*after - *shown).length() < 1e-3,
                "after VPMIN the model point {point} shows at {after}, not at {shown}"
            );
        }
    }

    /// The annotation scale `viewport` names, as the drawing keeps it.
    fn annotation_scale(
        app: &OpenCADStudio,
        viewport: document::Handle,
    ) -> Option<document::Handle> {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .viewport_annotation_scale(viewport)
    }

    #[test]
    fn restoring_gives_back_the_annotation_scale() {
        // At 1:50 before VPMAX, and 1:100 picked from the scale list while
        // maximized.
        let (mut app, viewport) = two_viewports();
        let i = app.active_tab;
        let fifty = app.tabs[i]
            .scene
            .set_viewport_scale_named_for(viewport, "1:50");
        assert!(fifty.is_some());
        let _ = app.run_command_line("VPMAX");
        assert!(app.tabs[i]
            .scene
            .set_viewport_scale_named_for(viewport, "1:100")
            .is_some());

        let _ = app.run_command_line("VPMIN");

        assert_eq!(
            annotation_scale(&app, viewport),
            fifty,
            "VPMIN gives back the 1:50 annotation scale with the 1:50 scale"
        );

        // No annotation scale before VPMAX, and 1:100 picked while
        // maximized.
        let (mut app, viewport) = two_viewports();
        let i = app.active_tab;
        if let Some(record) = app.tabs[i]
            .scene
            .session
            .document
            .xrecord_mut(viewport, "ASDK_XREC_ANNOTATION_SCALE_INFO")
        {
            record.remove_by_code(340);
        }
        assert_eq!(annotation_scale(&app, viewport), None);
        let _ = app.run_command_line("VPMAX");
        assert!(app.tabs[i]
            .scene
            .set_viewport_scale_named_for(viewport, "1:100")
            .is_some());

        let _ = app.run_command_line("VPMIN");

        assert_eq!(
            annotation_scale(&app, viewport),
            None,
            "VPMIN leaves the viewport naming no annotation scale, as before"
        );

        // At 1:50 before VPMAX, and the 1:50 scale deleted from the drawing
        // while maximized.
        let (mut app, viewport) = two_viewports();
        let i = app.active_tab;
        assert!(app.tabs[i]
            .scene
            .set_viewport_scale_named_for(viewport, "1:50")
            .is_some());
        let _ = app.run_command_line("VPMAX");
        assert!(app.tabs[i].scene.remove_scale("1:50"));

        let _ = app.run_command_line("VPMIN");

        assert_eq!(
            annotation_scale(&app, viewport),
            None,
            "VPMIN names no scale for a scale deleted while maximized"
        );
    }

    /// Selects `handle`, with its grips and its Properties.
    fn select(app: &mut OpenCADStudio, handle: document::Handle) {
        let i = app.active_tab;
        app.tabs[i].scene.select_entity(handle, true);
        app.tabs[i].selected_handle = Some(handle);
        app.refresh_properties();
        assert_ne!(app.tabs[i].properties.title, "No selection");
        assert!(!app.tabs[i].selected_grips.is_empty());
    }

    fn assert_nothing_selected(app: &OpenCADStudio, after: &str) {
        let tab = &app.tabs[app.active_tab];
        assert!(
            tab.scene.selected_handles_in_order().is_empty(),
            "after {after}, nothing is selected"
        );
        assert_eq!(
            tab.properties.title, "No selection",
            "after {after}, Properties shows no selection"
        );
        assert!(
            tab.selected_grips.is_empty(),
            "after {after}, no grips are left on the drawing"
        );
        assert!(
            !app.ucs_icon_ui.ucs_icon_selected,
            "after {after}, the UCS icon is not selected"
        );
    }

    #[test]
    fn maximizing_and_restoring_drop_the_selection() {
        let mut app = OpenCADStudio::new_for_test();
        let line = sheet_over_a_line(&mut app);
        let i = app.active_tab;
        let viewport = app.tabs[i].scene.first_user_viewport().expect("a viewport");
        let other = viewports(&app)
            .into_iter()
            .find(|&handle| handle != viewport)
            .expect("a second viewport");
        // On the sheet, the other viewport and the UCS icon are selected.
        select(&mut app, other);
        app.ucs_icon_ui.ucs_icon_selected = true;

        let _ = app.run_command_line("VPMAX");

        assert_eq!(
            app.tabs[i].scene.session.active_viewport,
            Some(viewport),
            "VPMAX works in the viewport it maximizes"
        );
        assert_nothing_selected(&app, "VPMAX");

        // In the maximized viewport, the model line and the UCS icon are
        // selected.
        select(&mut app, line);
        app.ucs_icon_ui.ucs_icon_selected = true;

        let _ = app.run_command_line("VPMIN");

        assert_eq!(
            app.tabs[i].scene.session.active_viewport, None,
            "VPMIN returns to the sheet"
        );
        assert_nothing_selected(&app, "VPMIN");

        // Inside the viewport, the line and the UCS icon are selected.
        app.tabs[i].scene.session.active_viewport = Some(viewport);
        select(&mut app, line);
        app.ucs_icon_ui.ucs_icon_selected = true;

        let _ = app.run_command_line("VPMAX");

        assert_nothing_selected(&app, "VPMAX from inside the viewport");

        // Back on the sheet while maximized, the other viewport and the UCS
        // icon are selected.
        app.tabs[i].scene.session.active_viewport = None;
        select(&mut app, other);
        app.ucs_icon_ui.ucs_icon_selected = true;

        let _ = app.run_command_line("VPMIN");

        assert_nothing_selected(&app, "VPMIN from the sheet");
    }

    #[test]
    fn maximizing_keeps_a_scale_set_exactly() {
        // A view height that f32 does not hold: entering the viewport pins
        // its view, and VPMAX works at the scale that was set.
        let mut changed = Vec::new();
        for (case, inside) in [
            ("from the sheet", false),
            ("from inside the viewport", true),
        ] {
            let (mut app, viewport) = two_viewports();
            let i = app.active_tab;
            if let Some(document::EntityType::Viewport(vp)) =
                app.tabs[i].scene.session.document.get_entity_mut(viewport)
            {
                vp.view_height = 6172.8;
            }
            app.tabs[i].scene.notify_viewport_changed(viewport);
            if !inside {
                app.tabs[i].scene.session.active_viewport = None;
            }
            let scale = |app: &OpenCADStudio| {
                let vp = vp(app, viewport);
                crate::scene::vp_effective_scale(vp.custom_scale, vp.view_height, vp.height)
            };
            let before = scale(&app);

            let _ = app.run_command_line("VPMAX");

            let after = scale(&app);
            if ((after - before) / before).abs() > 1e-12 {
                changed.push(format!(
                    "{case}: VPMAX works at scale {after}, not at {before}"
                ));
            }
        }
        assert!(changed.is_empty(), "{}", changed.join("\n"));
    }

    #[test]
    fn maximizing_shows_a_clipped_viewport_whole() {
        let (mut app, viewport) = two_viewports();
        let i = app.active_tab;
        // A triangle inside the viewport's lower left half clips it.
        let [x0, y0, x1, y1] = covered(&app, viewport);
        let (x0, y0, x1, y1) = (x0 + 10.0, y0 + 10.0, x1 - 10.0, y1 - 10.0);
        let mut triangle = document::entities::LwPolyline::from_points(
            [(x0, y0), (x1, y0), (x0, y1)]
                .map(|(x, y)| document::types::Vector2::new(x, y))
                .to_vec(),
        );
        triangle.is_closed = true;
        let triangle = app.tabs[i]
            .scene
            .add_entity(document::EntityType::LwPolyline(triangle));
        if let Some(document::EntityType::Viewport(vp)) =
            app.tabs[i].scene.session.document.get_entity_mut(viewport)
        {
            vp.clip_boundary_handle = triangle;
            vp.status.non_rectangular_clipping = true;
        }
        // As VPCLIP tells the sheet.
        app.tabs[i].scene.bump_entities(&[
            (viewport, crate::scene::ChangeKind::Modified),
            (triangle, crate::scene::ChangeKind::Modified),
        ]);
        app.tabs[i].scene.epochs.camera_generation += 1;
        // Near the upper right corner: inside the rectangle, outside the
        // triangle.
        let corner = glam::DVec2::new(x1 - 1.0, y1 - 1.0);
        let shows = |app: &OpenCADStudio| {
            app.tabs[app.active_tab]
                .scene
                .viewport_displays_paper_point(viewport, corner)
        };
        assert!(
            !shows(&app),
            "precondition: the triangle clips the corner away"
        );
        let clipped = [x0, y0, x1, y1];
        let drawn = drawn_outline(&app, viewport);
        assert!(
            same_rectangle(drawn, clipped),
            "precondition: the sheet outlines the clipped viewport by its triangle, \
             {clipped:?}, not {drawn:?}"
        );

        let _ = app.run_command_line("VPMAX");

        assert!(
            !crate::entities::viewport::is_clipped(vp(&app, viewport)),
            "the maximized viewport is not clipped"
        );
        assert!(shows(&app), "the maximized viewport shows its whole area");
        let (drawn, maximized) = (drawn_outline(&app, viewport), covered(&app, viewport));
        assert!(
            same_rectangle(drawn, maximized),
            "the sheet outlines the maximized viewport at {maximized:?}, not at {drawn:?}"
        );

        let _ = app.run_command_line("VPMIN");

        let restored = vp(&app, viewport);
        assert!(
            crate::entities::viewport::is_clipped(restored)
                && restored.clip_boundary_handle == triangle,
            "VPMIN clips the viewport by the triangle again"
        );
        assert!(
            !shows(&app),
            "the restored viewport clips the corner away again"
        );
        let drawn = drawn_outline(&app, viewport);
        assert!(
            same_rectangle(drawn, clipped),
            "the sheet outlines the restored viewport by its triangle, {clipped:?}, not \
             {drawn:?}"
        );
    }

    #[test]
    fn restoring_a_viewport_an_undo_took_away_returns_to_the_sheet() {
        let (mut app, viewport) = two_viewports();
        let i = app.active_tab;
        let _ = app.run_command_line("VPMAX");
        // The undo takes back VPORTS, and the maximized viewport with it.
        let _ = app.update(crate::app::Message::History(
            crate::ui::messages::HistoryMsg::Undo,
        ));
        assert!(
            app.tabs[i]
                .scene
                .session
                .document
                .get_entity(viewport)
                .is_none(),
            "precondition: the undo took the viewport away"
        );

        let _ = app.run_command_line("VPMIN");

        assert!(
            all_output(&app).contains("VPMIN: the maximized viewport is gone."),
            "{}",
            all_output(&app)
        );
        assert_eq!(
            app.tabs[i].scene.session.active_viewport, None,
            "VPMIN returns to the sheet"
        );
    }

    #[test]
    fn each_drawing_keeps_its_own_maximized_viewport() {
        let (mut app, viewport) = two_viewports();
        let first = app.active_tab;
        let before = covered(&app, viewport);
        let _ = app.run_command_line("VPMAX");

        // A second drawing, on a layout of the same name.
        let _ = app.update(crate::app::Message::Tab(crate::ui::messages::TabMsg::New));
        let _ = app.automation_op(r#"{"op":"new"}"#);
        enter_layout(&mut app);
        assert_ne!(
            app.active_tab, first,
            "precondition: the second drawing is active"
        );
        let _ = app.run_command_line("VPMIN");
        assert!(
            all_output(&app).contains("VPMIN: no viewport is maximized."),
            "the second drawing has no viewport maximized: {}",
            all_output(&app)
        );

        let _ = app.update(crate::app::Message::Tab(
            crate::ui::messages::TabMsg::Switch(first),
        ));
        let _ = app.run_command_line("VPMIN");

        let restored = covered(&app, viewport);
        assert!(
            same_rectangle(restored, before),
            "VPMIN in the first drawing puts its viewport back at {before:?}, not at \
             {restored:?}"
        );
    }

    #[test]
    fn restoring_follows_a_renamed_layout() {
        let (mut app, viewport) = two_viewports();
        let i = app.active_tab;
        let before = covered(&app, viewport);
        let _ = app.run_command_line("VPMAX");
        // Renamed while maximized, as the Layout Manager renames it.
        let name = app.tabs[i].scene.session.current_layout.clone();
        app.tabs[i].scene.rename_layout(&name, "Renamed");
        app.tabs[i].scene.set_current_layout("Renamed".to_string());

        let _ = app.run_command_line("VPMIN");

        let restored = covered(&app, viewport);
        assert!(
            same_rectangle(restored, before),
            "VPMIN puts the viewport back at {before:?}, not at {restored:?}: {}",
            all_output(&app)
        );
        assert_eq!(
            app.tabs[i].scene.session.active_viewport, None,
            "VPMIN returns to the sheet"
        );
    }

    #[test]
    fn a_viewport_maximized_in_a_layout_or_drawing_gone_does_not_hold_vpmax() {
        let mut held = Vec::new();
        for case in ["its layout deleted", "a new drawing in its tab"] {
            let (mut app, _) = two_viewports();
            let i = app.active_tab;
            let _ = app.run_command_line("VPMAX");
            if case == "its layout deleted" {
                app.tabs[i]
                    .scene
                    .add_layout("Other")
                    .expect("a second layout");
                let name = app.tabs[i].scene.session.current_layout.clone();
                let _ = app.update(crate::app::Message::Layout(
                    crate::ui::messages::LayoutMsg::Delete(name),
                ));
            } else {
                let _ = app.automation_op(r#"{"op":"new"}"#);
            }
            enter_layout(&mut app);
            let _ = app.run_command_line("VPORTS 2H");
            let _ = app.feed_active_cmd("F");

            let _ = app.run_command_line("VPMAX");

            let output = all_output(&app);
            if output.contains("VPMAX: a viewport is already maximized.")
                || output.matches("VPMAX: viewport maximized").count() != 2
            {
                held.push(format!("{case}: VPMAX does not maximize again:\n{output}"));
            }
        }
        assert!(held.is_empty(), "{}", held.join("\n"));
    }

    /// Model points near the line of `sheet_over_a_line`.
    const NEAR_THE_LINE: [glam::DVec3; 3] = [
        glam::DVec3::new(500.0, 300.0, 0.0),
        glam::DVec3::new(540.0, 325.0, 0.0),
        glam::DVec3::new(470.0, 310.0, 15.0),
    ];

    /// The first of the four viewports of `sheet_over_a_line`, at 1:50 over
    /// the line and entered; with `clipped`, a triangle over its lower left
    /// half clips it. Returns the viewport and the triangle.
    fn viewport_over_a_line(
        app: &mut OpenCADStudio,
        clipped: bool,
    ) -> (document::Handle, document::Handle) {
        sheet_over_a_line(app);
        let i = app.active_tab;
        let viewport = app.tabs[i].scene.first_user_viewport().expect("a viewport");
        if let Some(document::EntityType::Viewport(vp)) =
            app.tabs[i].scene.session.document.get_entity_mut(viewport)
        {
            vp.view_target = document::types::Vector3::new(500.0, 300.0, 0.0);
            vp.view_center = document::types::Vector3::ZERO;
            vp.view_height = vp.height * 50.0;
            vp.custom_scale = 0.02;
        }
        let triangle = if clipped {
            let [x0, y0, x1, y1] = covered(app, viewport);
            let mut triangle = document::entities::LwPolyline::from_points(
                [(x0, y0), (x1, y0), (x0, y1)]
                    .map(|(x, y)| document::types::Vector2::new(x, y))
                    .to_vec(),
            );
            triangle.is_closed = true;
            let triangle = app.tabs[i]
                .scene
                .add_entity(document::EntityType::LwPolyline(triangle));
            if let Some(document::EntityType::Viewport(vp)) =
                app.tabs[i].scene.session.document.get_entity_mut(viewport)
            {
                vp.clip_boundary_handle = triangle;
                vp.status.non_rectangular_clipping = true;
            }
            triangle
        } else {
            document::Handle::NULL
        };
        app.tabs[i].scene.notify_viewport_changed(viewport);
        app.tabs[i].scene.session.active_viewport = Some(viewport);
        (viewport, triangle)
    }

    /// A four-sided boundary inside the rectangle `[x0, y0, x1, y1]`, and its
    /// extents.
    fn boundary_inside([x0, y0, x1, y1]: [f64; 4]) -> (Vec<(f64, f64)>, [f64; 4]) {
        let (w, h) = (x1 - x0, y1 - y0);
        let points = [(0.2, 0.2), (0.8, 0.3), (0.7, 0.8), (0.3, 0.7)]
            .map(|(u, v)| (x0 + u * w, y0 + v * h))
            .to_vec();
        (
            points,
            [x0 + 0.2 * w, y0 + 0.2 * h, x0 + 0.8 * w, y0 + 0.8 * h],
        )
    }

    /// VPCLIP on `viewport`, typed while it is maximized: Polygonal through
    /// `boundary`, or with no point, Delete. Then VPMIN, as after any work
    /// in a maximized viewport. Whether VPCLIP took every answer.
    fn clip_while_maximized(
        app: &mut OpenCADStudio,
        viewport: document::Handle,
        boundary: &[(f64, f64)],
    ) -> bool {
        clip_with_while_maximized(app, "VPCLIP", viewport, boundary)
    }

    /// [`clip_while_maximized`] with `command`: VPCLIP, or CLIP, which
    /// hands a viewport to VPCLIP.
    fn clip_with_while_maximized(
        app: &mut OpenCADStudio,
        command: &str,
        viewport: document::Handle,
        boundary: &[(f64, f64)],
    ) -> bool {
        use crate::command::StepInput;
        let i = app.active_tab;
        let _ = app.run_command_line(command);
        let _ = app.feed_command(StepInput::EntityPick(viewport, glam::DVec3::ZERO));
        if boundary.is_empty() {
            let _ = app.feed_command(StepInput::Text("D".into()));
        } else {
            let _ = app.feed_command(StepInput::Enter);
            for &(x, y) in boundary {
                let _ = app.feed_command(StepInput::Point(glam::DVec3::new(x, y, 0.0)));
            }
            let _ = app.feed_command(StepInput::Text("C".into()));
        }
        let done = app.tabs[i].active_cmd.is_none();
        if !done {
            let _ = app.feed_command(StepInput::Escape);
        }
        let _ = app.run_command_line("VPMIN");
        done
    }

    #[test]
    fn a_boundary_drawn_while_maximized_clips_the_viewport_put_back() {
        // Whether the viewport was clipped before VPMAX, and the command:
        // VPCLIP, or CLIP handing the viewport to VPCLIP.
        let mut wrong = Vec::new();
        for (case, clipped, command) in [
            ("clipped before", true, "VPCLIP"),
            ("not clipped before", false, "VPCLIP"),
            ("clipped before, through CLIP", true, "CLIP"),
            ("not clipped before, through CLIP", false, "CLIP"),
        ] {
            let mut app = OpenCADStudio::new_for_test();
            let (viewport, triangle) = viewport_over_a_line(&mut app, clipped);
            let i = app.active_tab;
            let before = vp(&app, viewport).clone();
            let on_sheet_before = on_sheet(&app, viewport, &NEAR_THE_LINE);
            let (boundary, extents) = boundary_inside(covered(&app, viewport));
            let _ = app.run_command_line("VPMAX");

            if !clip_with_while_maximized(&mut app, command, viewport, &boundary) {
                wrong.push(format!("{case}: VPCLIP did not end:\n{}", all_output(&app)));
                continue;
            }

            let after = vp(&app, viewport).clone();
            if !crate::entities::viewport::is_clipped(&after)
                || after.clip_boundary_handle == triangle
            {
                wrong.push(format!(
                    "{case}: the viewport is not clipped by the new boundary \
                     (boundary {:?}, clipping {})",
                    after.clip_boundary_handle, after.status.non_rectangular_clipping
                ));
            }
            if clipped
                && app.tabs[i]
                    .scene
                    .session
                    .document
                    .get_entity(triangle)
                    .is_some()
            {
                wrong.push(format!("{case}: the old boundary stays in the drawing"));
            }
            let covers = covered(&app, viewport);
            if !same_rectangle(covers, extents) {
                wrong.push(format!(
                    "{case}: the viewport covers {covers:?}, not the boundary's extents {extents:?}"
                ));
            }
            let on_sheet_after = on_sheet(&app, viewport, &NEAR_THE_LINE);
            for (point, (b, a)) in NEAR_THE_LINE
                .iter()
                .zip(on_sheet_before.iter().zip(&on_sheet_after))
            {
                if (*a - *b).length() > 1e-3 {
                    wrong.push(format!(
                        "{case}: the model point {point} moved on the sheet from {b} to {a}"
                    ));
                }
            }
            let scale = |vp: &document::entities::Viewport| {
                crate::scene::vp_effective_scale(vp.custom_scale, vp.view_height, vp.height)
            };
            if (scale(&after) - scale(&before)).abs() > 1e-9 {
                wrong.push(format!(
                    "{case}: the scale went from {} to {}",
                    scale(&before),
                    scale(&after)
                ));
            }
            let (x0, y0, x1, y1) = (extents[0], extents[1], extents[2], extents[3]);
            let shows = |x: f64, y: f64| {
                app.tabs[i]
                    .scene
                    .viewport_displays_paper_point(viewport, glam::DVec2::new(x, y))
            };
            // Inside the boundary, and inside its extents but outside it.
            if !shows((x0 + x1) / 2.0, (y0 + y1) / 2.0) || shows(x1 - 0.5, y0 + 0.5) {
                wrong.push(format!(
                    "{case}: the viewport is not clipped to the boundary"
                ));
            }
            if app.tabs[i].vpmax_state.is_some() {
                wrong.push(format!("{case}: a viewport is still maximized"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn deleting_the_clip_while_maximized_unclips_the_viewport_put_back() {
        let mut app = OpenCADStudio::new_for_test();
        let (viewport, triangle) = viewport_over_a_line(&mut app, true);
        let i = app.active_tab;
        let before = covered(&app, viewport);
        let on_sheet_before = on_sheet(&app, viewport, &NEAR_THE_LINE);
        let _ = app.run_command_line("VPMAX");

        assert!(
            clip_while_maximized(&mut app, viewport, &[]),
            "VPCLIP takes Delete for a viewport clipped before VPMAX:\n{}",
            all_output(&app)
        );

        let after = vp(&app, viewport);
        assert!(
            after.clip_boundary_handle.is_null() && !after.status.non_rectangular_clipping,
            "the clip is gone (boundary {:?}, clipping {})",
            after.clip_boundary_handle,
            after.status.non_rectangular_clipping
        );
        assert!(
            app.tabs[i]
                .scene
                .session
                .document
                .get_entity(triangle)
                .is_none(),
            "the old boundary goes with the clip"
        );
        let covers = covered(&app, viewport);
        assert!(
            same_rectangle(covers, before),
            "the viewport covers {covers:?}, not {before:?} as before VPMAX"
        );
        let on_sheet_after = on_sheet(&app, viewport, &NEAR_THE_LINE);
        for (b, a) in on_sheet_before.iter().zip(&on_sheet_after) {
            assert!(
                (*a - *b).length() < 1e-3,
                "the model moved on the sheet from {b} to {a}"
            );
        }
        // Near the upper right corner: outside the triangle, shown again.
        assert!(app.tabs[i].scene.viewport_displays_paper_point(
            viewport,
            glam::DVec2::new(before[2] - 1.0, before[3] - 1.0)
        ));
        assert!(
            app.tabs[i].vpmax_state.is_none(),
            "no viewport stays maximized"
        );
    }

    #[test]
    fn undoing_a_clip_drawn_while_maximized_gives_back_the_viewport() {
        let mut app = OpenCADStudio::new_for_test();
        let (viewport, triangle) = viewport_over_a_line(&mut app, true);
        let i = app.active_tab;
        let before = covered(&app, viewport);
        let on_sheet_before = on_sheet(&app, viewport, &NEAR_THE_LINE);
        let (boundary, _) = boundary_inside(before);
        let _ = app.run_command_line("VPMAX");
        assert!(clip_while_maximized(&mut app, viewport, &boundary));

        let _ = app.update(crate::app::Message::History(
            crate::ui::messages::HistoryMsg::Undo,
        ));

        let after = vp(&app, viewport);
        assert!(
            crate::entities::viewport::is_clipped(after)
                && after.clip_boundary_handle == triangle
                && app.tabs[i]
                    .scene
                    .session
                    .document
                    .get_entity(triangle)
                    .is_some(),
            "the undo clips the viewport by the triangle again (boundary {:?}, clipping {})",
            after.clip_boundary_handle,
            after.status.non_rectangular_clipping
        );
        let covers = covered(&app, viewport);
        assert!(
            same_rectangle(covers, before),
            "the viewport covers {covers:?}, not {before:?} as before VPMAX"
        );
        let on_sheet_after = on_sheet(&app, viewport, &NEAR_THE_LINE);
        for (b, a) in on_sheet_before.iter().zip(&on_sheet_after) {
            assert!(
                (*a - *b).length() < 1e-3,
                "the model moved on the sheet from {b} to {a}"
            );
        }
    }
}

#[cfg(test)]
mod mission_m059_tests {
    use super::super::super::*;
    use super::all_output;

    fn open_layout(app: &mut OpenCADStudio, name: &str) {
        let i = app.active_tab;
        app.tabs[i].scene.set_current_layout(name.to_string());
        app.tabs[i].scene.load_current_layout_state();
    }

    fn set_sheet(app: &mut OpenCADStudio, width: f64, height: f64, style: &str) {
        let i = app.active_tab;
        let layout = app.tabs[i].scene.session.current_layout.clone();
        let mut ps = app.tabs[i]
            .scene
            .session.effective_plot_settings()
            .expect("the layout has plot settings");
        ps.paper_width = width;
        ps.paper_height = height;
        ps.current_style_sheet = style.to_string();
        ps.paper_size = format!("TEST_{width}x{height}");
        app.tabs[i].scene.set_layout_plot_settings(&layout, &ps);
    }

    #[test]
    fn two_named_setups_can_be_saved_listed_and_applied() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let first = app.tabs[i]
            .scene
            .layout_names()
            .into_iter()
            .find(|name| name != "Model")
            .expect("a paper layout");
        app.tabs[i].scene.add_layout("Sheet2").unwrap();
        app.tabs[i].scene.initialize_layout_page_setup("Sheet2");
        open_layout(&mut app, &first);
        set_sheet(&mut app, 420.0, 297.0, "mono.ctb");
        let _ = app.run_command_line("-PAGESETUP SAVE A3-MONO");

        open_layout(&mut app, "Sheet2");
        set_sheet(&mut app, 841.0, 594.0, "colour.ctb");
        let _ = app.run_command_line("-PAGESETUP SAVE A1-COLOUR");

        let _ = app.run_command_line("-PAGESETUP LIST");
        let output = all_output(&app);
        assert!(
            output.contains("A3-MONO: 420.0×297.0 mm  style=mono.ctb"),
            "{output}"
        );
        assert!(
            output.contains("A1-COLOUR: 841.0×594.0 mm  style=colour.ctb"),
            "{output}"
        );

        let _ = app.run_command_line("-PAGESETUP APPLY A3-MONO");
        let applied = app.tabs[i].scene.session.effective_plot_settings().unwrap();
        assert!((applied.paper_width - 420.0).abs() < 1e-9, "{applied:?}");
        assert!((applied.paper_height - 297.0).abs() < 1e-9, "{applied:?}");
        assert_eq!(applied.current_style_sheet, "mono.ctb");
        let output = all_output(&app);
        assert!(output.contains("applied 'A3-MONO' to Sheet2"), "{output}");
    }

    #[test]
    fn a_setup_can_be_renamed_and_deleted() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let first = app.tabs[i]
            .scene
            .layout_names()
            .into_iter()
            .find(|name| name != "Model")
            .expect("a paper layout");
        open_layout(&mut app, &first);
        set_sheet(&mut app, 420.0, 297.0, "mono.ctb");
        let _ = app.run_command_line("-PAGESETUP SAVE OLD");

        let _ = app.run_command_line("-PAGESETUP RENAME OLD NEW");
        assert_eq!(
            app.tabs[i].scene.page_setup_names(),
            vec!["NEW".to_string()]
        );
        assert!(app.tabs[i].scene.page_setup_get("NEW").is_some());

        let _ = app.run_command_line("-PAGESETUP DELETE NEW");
        assert!(app.tabs[i].scene.page_setup_get("NEW").is_none());
        assert!(all_output(&app).contains("deleted 'NEW'"));
    }

    #[test]
    fn applying_an_unknown_setup_is_refused() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let first = app.tabs[i]
            .scene
            .layout_names()
            .into_iter()
            .find(|name| name != "Model")
            .expect("a paper layout");
        open_layout(&mut app, &first);

        let _ = app.run_command_line("-PAGESETUP APPLY NOPE");

        assert!(all_output(&app).contains("no setup named 'NOPE'"));
    }
}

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
mod mission_m070_tests {
    use super::super::super::*;
    use super::all_output;

    fn fixture_dir(tag: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join(format!("ocs_m070_{tag}"));
        std::fs::create_dir_all(&path).expect("the temporary directory");
        (dir, path)
    }

    fn write_source(dir: &std::path::Path) {
        let mut source = document::Document::new();
        source
            .layers
            .add(document::tables::Layer::new("WALLS"))
            .unwrap();
        source
            .layers
            .add(document::tables::Layer::new("HIDDEN"))
            .unwrap();
        source
            .text_styles
            .add(document::tables::TextStyle::new("NOTE"))
            .unwrap();
        let mut title = document::tables::BlockRecord::new("TITLE");
        title.handle = source.allocate_handle();
        let title_handle = title.handle;
        source.block_records.add(title).unwrap();
        let mut line = document::entities::Line::new();
        line.common.layer = "WALLS".to_string();
        line.common.owner_handle = title_handle;
        source.add_entity(document::EntityType::Line(line)).unwrap();
        let mut text = document::entities::Text::new();
        text.style = "NOTE".to_string();
        text.common.owner_handle = title_handle;
        source.add_entity(document::EntityType::Text(Box::new(text))).unwrap();
        let bytes = crate::io::save_to_bytes(&source, "dwg", source.version).unwrap();
        std::fs::write(dir.join("plan.dwg"), bytes).unwrap();
    }

    fn attach(app: &mut OpenCADStudio, dir: &std::path::Path) -> u64 {
        let i = app.active_tab;
        app.tabs[i].current_path = Some(dir.join("host.dwg"));
        let mut record = document::tables::BlockRecord::new("PLAN");
        record.flags.is_xref = true;
        record.xref_path = "plan.dwg".to_string();
        record.handle = app.tabs[i].scene.session.document.allocate_handle();
        let key = record.handle.value();
        app.tabs[i]
            .scene
            .session.document
            .block_records
            .add(record)
            .unwrap();
        key
    }

    #[test]
    fn a_layer_and_a_block_can_be_bound_from_the_command_line() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let (_dir_guard, dir) = fixture_dir("cmd");
        write_source(&dir);
        let _ = attach(&mut app, &dir);
        let i = app.active_tab;

        let _ = app.run_command_line("XBIND PLAN LAYER WALLS");
        let output = all_output(&app);
        assert!(output.contains("layer WALLS -> PLAN$0$WALLS"), "{output}");
        assert!(app.tabs[i]
            .scene
            .session.document
            .layers
            .get("PLAN$0$WALLS")
            .is_some());
        assert!(app.tabs[i]
            .scene
            .session.document
            .layers
            .get("PLAN$0$HIDDEN")
            .is_none());
        assert!(
            app.tabs[i]
                .scene
                .session.document
                .block_records
                .get("PLAN")
                .unwrap()
                .flags
                .is_xref
        );

        let _ = app.run_command_line("XBIND PLAN BLOCK TITLE");
        let output = all_output(&app);
        assert!(output.contains("block TITLE -> PLAN$0$TITLE"), "{output}");
        let block = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("PLAN$0$TITLE")
            .expect("bound block")
            .clone();
        let owned = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter(|entity| entity.common().owner_handle == block.handle)
            .count();
        assert_eq!(owned, 2, "{output}");
        assert!(app.tabs[i]
            .scene
            .session.document
            .text_styles
            .get("PLAN$0$NOTE")
            .is_some());

        let _ = app.run_command_line("XBIND PLAN");
        let output = all_output(&app);
        assert!(output.contains("Bindable symbols in \"PLAN\""), "{output}");
        assert!(output.contains("layer WALLS"), "{output}");
        assert!(output.contains("block TITLE"), "{output}");

        let _ = app.run_command_line("XBIND PLAN LAYER NOPE");
        assert!(all_output(&app).contains("no layer matching 'NOPE'"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_unknown_reference_is_refused_and_nothing_is_copied() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let (_dir_guard, dir) = fixture_dir("missingref");
        write_source(&dir);
        let _ = attach(&mut app, &dir);
        let i = app.active_tab;

        let _ = app.run_command_line("XBIND GHOST LAYER WALLS");

        assert!(all_output(&app).contains("no reference matches 'GHOST'"));
        assert!(!app.tabs[i]
            .scene
            .session.document
            .layers
            .names()
            .any(|name| name.contains("$0$")));
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod mission_m076_tests {
    use super::super::super::*;
    use super::all_output;

    /// A layer state keys each row by layer handle, so a test layer needs a
    /// real one — exactly what the LAYER command does when it creates a row.
    fn add_layer(app: &mut OpenCADStudio, name: &str) {
        let i = app.active_tab;
        let mut layer = document::tables::Layer::new(name);
        layer.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.layers.add(layer).unwrap();
    }

    fn layer_off(app: &OpenCADStudio, name: &str) -> bool {
        app.tabs[app.active_tab]
            .scene
            .session.document
            .layers
            .get(name)
            .expect("layer")
            .flags
            .off
    }

    fn set_off(app: &mut OpenCADStudio, name: &str, off: bool) {
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .session.document
            .layers
            .get_mut(name)
            .expect("layer")
            .flags
            .off = off;
    }

    fn set_color(app: &mut OpenCADStudio, name: &str, index: u8) {
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .session.document
            .layers
            .get_mut(name)
            .expect("layer")
            .color = document::types::Color::Index(index);
    }

    fn layer_color(app: &OpenCADStudio, name: &str) -> document::types::Color {
        app.tabs[app.active_tab]
            .scene
            .session.document
            .layers
            .get(name)
            .expect("layer")
            .color
    }

    fn temp_las(tag: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join(format!("ocs_m076_{tag}.las"));
        (dir, path)
    }

    #[test]
    fn three_layers_turned_off_come_back_on() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        for name in ["WALLS", "DOORS", "WINDOWS"] {
            add_layer(&mut app, name);
        }

        let _ = app.run_command_line("-LAYERSTATE SAVE ALL-ON");
        assert!(all_output(&app).contains("saved \"ALL-ON\""));

        for name in ["WALLS", "DOORS", "WINDOWS"] {
            set_off(&mut app, name, true);
        }
        let _ = app.run_command_line("-LAYERSTATE RESTORE ALL-ON");

        for name in ["WALLS", "DOORS", "WINDOWS"] {
            assert!(!layer_off(&app, name), "{name} must come back on");
        }
        let output = all_output(&app);
        assert!(output.contains("restored \"ALL-ON\""), "{output}");
        assert!(
            app.active_modal.is_none(),
            "-LAYERSTATE must not open the dialog"
        );
    }

    #[test]
    fn a_restore_filter_touches_only_the_named_properties() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        add_layer(&mut app, "WALLS");
        set_color(&mut app, "WALLS", 1);
        let _ = app.run_command_line("-LAYERSTATE SAVE PALETTE");

        set_color(&mut app, "WALLS", 5);
        set_off(&mut app, "WALLS", true);

        let _ = app.run_command_line("-LAYERSTATE RESTORE PALETTE ON");
        assert!(!layer_off(&app, "WALLS"));
        assert_eq!(layer_color(&app, "WALLS"), document::types::Color::Index(5));

        let _ = app.run_command_line("-LAYERSTATE RESTORE PALETTE COLOR");
        assert_eq!(layer_color(&app, "WALLS"), document::types::Color::Index(1));
        assert!(!layer_off(&app, "WALLS"));

        let _ = app.run_command_line("-LAYERSTATE RESTORE PALETTE NONSENSE");
        assert!(all_output(&app).contains("unknown restore property 'NONSENSE'"));
    }

    #[test]
    fn a_state_can_be_renamed_and_round_tripped_through_a_las_file() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        add_layer(&mut app, "WALLS");
        set_off(&mut app, "WALLS", true);
        let _ = app.run_command_line("-LAYERSTATE SAVE OLD-NAME");
        let (_path_guard, path) = temp_las("roundtrip");

        let _ = app.run_command_line(&format!("-LAYERSTATE EXPORT OLD-NAME {}", path.display()));
        assert!(path.exists(), "{}", all_output(&app));
        let _ = app.run_command_line("-LAYERSTATE RENAME OLD-NAME NEW-NAME");
        assert!(app.tabs[app.active_tab]
            .scene
            .session.document
            .layer_state("NEW-NAME")
            .is_some());
        assert!(app.tabs[app.active_tab]
            .scene
            .session.document
            .layer_state("OLD-NAME")
            .is_none());

        let _ = app.run_command_line("-LAYERSTATE DELETE NEW-NAME");
        assert!(app.tabs[app.active_tab]
            .scene
            .session.document
            .layer_state("NEW-NAME")
            .is_none());
        let task = app.run_command_line(&format!("-LAYERSTATE IMPORT {}", path.display()));
        app.drive_headless_task(task).expect("the read task");
        let imported = app.tabs[app.active_tab]
            .scene
            .session.document
            .layer_state("OLD-NAME")
            .expect("the exported state returns from the file");
        assert_eq!(imported.layers.len(), 2, "layer 0 and WALLS");
        assert!(imported
            .layers
            .iter()
            .any(|layer| layer.layer_name == "WALLS" && layer.off));

        set_off(&mut app, "WALLS", false);
        let _ = app.run_command_line("-LAYERSTATE RESTORE OLD-NAME");
        assert!(layer_off(&app, "WALLS"), "{}", all_output(&app));
        std::fs::remove_file(&path).ok();
    }
}

#[cfg(test)]
mod mission_m078_tests {
    use super::super::super::*;
    use super::all_output;

    fn temp_dir(tag: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join(format!("ocs_m078_{tag}"));
        std::fs::create_dir_all(&path).expect("the temporary directory");
        (dir, path)
    }

    /// A layer a translation can act on needs a real handle.
    fn add_layer(app: &mut OpenCADStudio, name: &str) {
        let i = app.active_tab;
        let mut layer = document::tables::Layer::new(name);
        layer.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.layers.add(layer).unwrap();
    }

    fn add_line(app: &mut OpenCADStudio, layer: &str) {
        let i = app.active_tab;
        let mut line = document::entities::Line::new();
        line.common.layer = layer.to_string();
        app.tabs[i]
            .scene
            .add_entity(document::EntityType::Line(line));
    }

    fn line_layers(app: &OpenCADStudio) -> Vec<String> {
        app.tabs[app.active_tab]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Line(_) => Some(entity.common().layer.clone()),
                _ => None,
            })
            .collect()
    }

    /// A standards drawing holding the office layer names.
    fn write_standards(dir: &std::path::Path, layers: &[&str]) -> std::path::PathBuf {
        let mut document = document::Document::new();
        for name in layers {
            document
                .layers
                .add(document::tables::Layer::new(*name))
                .unwrap();
        }
        let bytes = crate::io::save_to_bytes(&document, "dwg", document.version).unwrap();
        let path = dir.join("office.dwg");
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn a_mapping_moves_objects_and_purges_the_source() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{ "op": "new" }"#);
        let (_dir_guard, dir) = temp_dir("apply");
        let standards = write_standards(&dir, &["WALLS"]);
        let i = app.active_tab;
        add_layer(&mut app, "A-WALL");
        add_line(&mut app, "A-WALL");
        add_line(&mut app, "0");

        let task = app.run_command_line(&format!("-LAYTRANS {} A-WALL=WALLS", standards.display()));
        app.drive_headless_task(task).expect("the read task");

        let output = all_output(&app);
        assert!(
            output.contains("LAYTRANS: \"A-WALL\" -> \"WALLS\" (1 object(s))."),
            "{output}"
        );
        assert!(
            output.contains("translated 1 layer(s), 1 object(s)"),
            "{output}"
        );
        assert_eq!(
            line_layers(&app),
            vec!["WALLS".to_string(), "0".to_string()]
        );
        assert!(app.tabs[i].scene.session.document.layers.get("WALLS").is_some());
        assert!(
            app.tabs[i].scene.session.document.layers.get("A-WALL").is_none(),
            "the empty source layer is purged"
        );
        assert!(
            app.active_modal.is_none(),
            "-LAYTRANS must not open the dialog"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_saved_mapping_list_can_be_reused_on_another_drawing() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{ "op": "new" }"#);
        let (_dir_guard, dir) = temp_dir("reuse");
        let standards = write_standards(&dir, &["WALLS", "DOORS"]);
        let map_file = dir.join("office.map");

        let _ = app.run_command_line(&format!(
            "-LAYTRANS SAVE {} A-WALL=WALLS A-DOOR=DOORS",
            map_file.display()
        ));
        assert!(map_file.exists(), "{}", all_output(&app));
        let text = std::fs::read_to_string(&map_file).unwrap();
        assert!(text.contains("A-WALL -> WALLS"), "{text}");

        let task = app.run_command_line(&format!("-LAYTRANS LIST {}", standards.display()));
        app.drive_headless_task(task).expect("the read task");
        let output = all_output(&app);
        assert!(output.contains("target layer(s)"), "{output}");
        assert!(output.contains("  WALLS"), "{output}");
        assert!(output.contains("  DOORS"), "{output}");

        // Another drawing, same mapping list, no dialog in the way.
        let _ = app.automation_op(r#"{ "op": "new" }"#);
        add_layer(&mut app, "A-WALL");
        add_layer(&mut app, "A-DOOR");
        add_line(&mut app, "A-WALL");
        add_line(&mut app, "A-DOOR");

        let task = app.run_command_line(&format!(
            "-LAYTRANS LOAD {} {}",
            map_file.display(),
            standards.display()
        ));
        app.drive_headless_task(task).expect("the read task");
        let output = all_output(&app);
        assert!(
            output.contains("translated 2 layer(s), 2 object(s)"),
            "{output}"
        );
        let mut layers = line_layers(&app);
        layers.sort();
        assert_eq!(layers, vec!["DOORS".to_string(), "WALLS".to_string()]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_target_the_standards_do_not_define_is_reported_and_nothing_moves() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{ "op": "new" }"#);
        let (_dir_guard, dir) = temp_dir("missing");
        let standards = write_standards(&dir, &["WALLS"]);
        add_layer(&mut app, "A-WALL");
        add_line(&mut app, "A-WALL");

        let task = app.run_command_line(&format!("-LAYTRANS {} A-WALL=GHOST", standards.display()));
        app.drive_headless_task(task).expect("the read task");

        let output = all_output(&app);
        assert!(
            output.contains("target layer is not in the loaded set"),
            "{output}"
        );
        assert_eq!(line_layers(&app), vec!["A-WALL".to_string()]);
        assert!(app.tabs[app.active_tab]
            .scene
            .session.document
            .layers
            .get("A-WALL")
            .is_some());
        std::fs::remove_dir_all(&dir).ok();
    }
}
