use super::*;
use crate::ui::window::title_block::place::Clash;
use crate::ui::window::title_block::sheets::Page;
use crate::ui::window::title_block::wizard::{Kind, Number};
use crate::ui::window::title_block::Block;
use document::entities::{BoundaryEdge, Insert, Line, Viewport};
use document::types::Vector3;
use document::{Document, EntityType, Handle};
use ocs_model::title_block::block;
use ocs_model::title_block::{Content, Design, Source, Style};

fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 4;
    app.block_dialogs.block_palette.library_dir = None;
    app.block_dialogs.block_palette.libraries.clear();
    app
}

fn doc(app: &OpenCADStudio) -> &Document {
    &app.tabs[app.active_tab].scene.session.document
}

fn doc_mut(app: &mut OpenCADStudio) -> &mut Document {
    let i = app.active_tab;
    &mut app.tabs[i].scene.session.document
}

fn run(app: &mut OpenCADStudio, command: &str) {
    let _ = app.run_command_line(command);
}

fn wizard(app: &mut OpenCADStudio, message: TitleBlockMsg) {
    let _ = app.update(Message::TitleBlock(message));
}

fn place(app: &mut OpenCADStudio, message: TitlePlaceMsg) {
    let _ = app.update(Message::TitlePlace(message));
}

fn manage(app: &mut OpenCADStudio, message: TitleSheetsMsg) {
    let _ = app.update(Message::TitleSheets(message));
}

fn design_state(app: &OpenCADStudio) -> &wizard::State {
    &app.dialogs.title_block.as_ref().expect("no wizard").state
}

fn place_state(app: &OpenCADStudio) -> &place::State {
    &app.dialogs.title_place.as_ref().expect("no window").state
}

fn sheets_state(app: &OpenCADStudio) -> &sheets::State {
    &app.dialogs.title_sheets.as_ref().expect("no window").state
}

fn draw(app: &mut OpenCADStudio, to: (f64, f64)) {
    let line = Line::from_points(Vector3::ZERO, Vector3::new(to.0, to.1, 0.0));
    let i = app.active_tab;
    app.tabs[i].scene.add_entity(EntityType::Line(line));
}

/// Makes the block `name` in the drawing with every default.
fn build(app: &mut OpenCADStudio, name: &str) {
    run(app, "TITLEBLOCK");
    assert_eq!(app.active_modal, Some(ModalKind::TitleBlock));
    wizard(app, TitleBlockMsg::Name(name.into()));
    wizard(app, TitleBlockMsg::Place(false));
    wizard(app, TitleBlockMsg::Finish);
    assert_eq!(app.active_modal, None);
}

/// Puts `block` on a new sheet with these values.
fn put(app: &mut OpenCADStudio, block: &str, sheet: &str, values: &[(&str, &str)]) {
    run(app, "TITLEBLOCKPLACE");
    place(app, TitlePlaceMsg::Choose(Choice::Drawing(block.into())));
    place(app, TitlePlaceMsg::Layout(None));
    place(app, TitlePlaceMsg::Name(sheet.into()));
    for (tag, value) in values {
        place(
            app,
            TitlePlaceMsg::Value(tag.to_string(), value.to_string()),
        );
    }
    place(app, TitlePlaceMsg::Apply);
    assert_eq!(
        app.active_modal,
        None,
        "{:?}",
        app.dialogs.title_place.as_ref().map(|d| &d.state.error)
    );
}

fn design_of(app: &OpenCADStudio, name: &str) -> Design {
    let found = block::design_of(doc(app).entities_in_block(name));
    found.expect("no title block").expect("no design")
}

fn insert(app: &OpenCADStudio, sheet: &str) -> Insert {
    let scene = &app.tabs[app.active_tab].scene;
    let found = scene.title_sheets();
    let own = found
        .iter()
        .find(|own| own.layout == sheet)
        .expect("no sheet");
    match doc(app).get_entity(own.insert) {
        Some(EntityType::Insert(insert)) => insert.clone(),
        _ => panic!("no reference"),
    }
}

fn value(app: &OpenCADStudio, sheet: &str, tag: &str) -> String {
    let insert = insert(app, sheet);
    let own = insert.attributes.iter().find(|own| own.tag == tag);
    own.unwrap_or_else(|| panic!("no {tag}"))
        .get_value()
        .to_string()
}

fn viewports(app: &OpenCADStudio, sheet: &str) -> Vec<Viewport> {
    let owner = insert(app, sheet).common.owner_handle;
    let found = doc(app).entities().filter_map(|entity| match entity {
        EntityType::Viewport(vp)
            if vp.common.owner_handle == owner
                && !crate::scene::Scene::is_sheet_viewport(doc(app), vp) =>
        {
            Some((**vp).clone())
        }
        _ => None,
    });
    found.collect()
}

fn cell_of(design: &Design, tag: &str) -> u32 {
    let found = design
        .cells()
        .into_iter()
        .find(|cell| matches!(&cell.content, Content::Field(own) if own.tag == tag));
    found.expect("no cell").id
}

/// Opens the wizard to change block `name`.
fn change(app: &mut OpenCADStudio, name: &str) {
    run(app, "TITLEBLOCK");
    wizard(app, TitleBlockMsg::Start(Start::Change(name.into())));
}

fn select(app: &mut OpenCADStudio, tag: &str) {
    let id = cell_of(&design_state(app).design, tag);
    wizard(app, TitleBlockMsg::Select(id));
}

fn finish(app: &mut OpenCADStudio) {
    let problem = design_state(app).request().err();
    assert_eq!(problem, None);
    wizard(app, TitleBlockMsg::Finish);
    assert_eq!(app.active_modal, None);
}

#[test]
fn a_beginner_goes_from_the_wizard_to_a_filled_sheet() {
    let mut app = app();
    draw(&mut app, (10_000.0, 5_000.0));
    run(&mut app, "TITLEBLOCK");
    for step in 1..=4 {
        wizard(&mut app, TitleBlockMsg::Step(step));
        assert_eq!(design_state(&app).step_problem(step), None);
    }
    wizard(&mut app, TitleBlockMsg::Finish);
    assert_eq!(app.active_modal, Some(ModalKind::TitlePlace));
    place(
        &mut app,
        TitlePlaceMsg::Shared("Project".into(), "Bridge".into()),
    );
    place(
        &mut app,
        TitlePlaceMsg::Value("TITLE_1".into(), "Plan".into()),
    );
    place(&mut app, TitlePlaceMsg::Name("S-01".into()));
    place(&mut app, TitlePlaceMsg::Apply);
    assert_eq!(app.active_modal, None);
    assert_eq!(
        app.tabs[app.active_tab].scene.session.current_layout,
        "S-01"
    );
    for (tag, shown) in [
        ("PROJECT", "Bridge"),
        ("TITLE_1", "Plan"),
        ("SHEET", "S-01"),
    ] {
        assert_eq!(value(&app, "S-01", tag), shown, "{tag}");
    }
    // 10 m on a sheet of 390 mm: the next scale of the list after 1:26.
    assert_eq!(value(&app, "S-01", "SCALE"), "1:50");
    let page = app.tabs[app.active_tab]
        .scene
        .layout_page_mm("S-01")
        .unwrap();
    assert!(
        page.abs_diff_eq(glam::DVec2::new(420.0, 297.0), 0.01),
        "{page}"
    );
    let own = insert(&app, "S-01");
    assert_eq!(own.common.layer, block::LAYER);
    assert!((own.x_scale() - 1.0).abs() < 1e-9);
}

#[test]
fn finish_is_one_undo_step_and_cancel_changes_nothing() {
    let mut app = app();
    run(&mut app, "TITLEBLOCK");
    let before = doc(&app).clone();
    wizard(&mut app, TitleBlockMsg::Style(Style::RightStrip));
    let _ = app.update(Message::CloseModal);
    assert!(*doc(&app) == before);
    build(&mut app, "Company");
    assert_eq!(design_of(&app, "Company").style, Style::BottomStrip);
    run(&mut app, "U");
    assert!(doc(&app).block_records.get("Company").is_none());
    assert!(doc(&app).summary_info.custom_properties.is_empty());
}

#[test]
fn a_placed_sheet_is_one_undo_step() {
    let mut app = app();
    build(&mut app, "Company");
    let names = app.tabs[app.active_tab].scene.layout_names();
    put(&mut app, "Company", "S-01", &[("DRAWN", "TH")]);
    run(&mut app, "U");
    assert_eq!(app.tabs[app.active_tab].scene.layout_names(), names);
    assert!(app.tabs[app.active_tab].scene.title_sheets().is_empty());
    assert!(doc(&app).block_records.get("Company").is_some());
}

#[test]
fn ten_sheets_keep_every_value_through_a_design_change_in_one_step() {
    let mut app = app();
    build(&mut app, "Company");
    let sheets: Vec<String> = (1..=10).map(|n| format!("S-{n:02}")).collect();
    for sheet in &sheets {
        put(
            &mut app,
            "Company",
            sheet,
            &[("DRAWN", sheet), ("TITLE_1", "Plan"), ("TITLE_2", "Level")],
        );
    }
    change(&mut app, "Company");
    assert!(design_state(&app).locked());
    // The cell gets another name, another place and another size.
    select(&mut app, "DRAWN");
    wizard(&mut app, TitleBlockMsg::Tag("author".into()));
    let (a, b) = {
        let design = &design_state(&app).design;
        (cell_of(design, "AUTHOR"), cell_of(design, "SHEET"))
    };
    wizard(&mut app, TitleBlockMsg::Swap(a, b));
    wizard(
        &mut app,
        TitleBlockMsg::Number(Number::AreaHeight, "45".into()),
    );
    // The paper is that of the sheets.
    wizard(&mut app, TitleBlockMsg::Turn);
    assert_eq!(design_state(&app).design.sheet.width, 420.0);
    let first = design_of(&app, "Company").edition;
    finish(&mut app);
    assert_ne!(design_of(&app, "Company").edition, first);
    for sheet in &sheets {
        assert_eq!(value(&app, sheet, "AUTHOR"), *sheet);
        assert_eq!(value(&app, sheet, "TITLE_2"), "Level");
        assert_eq!(value(&app, sheet, "SHEET"), *sheet);
        assert!(insert(&app, sheet)
            .attributes
            .iter()
            .all(|own| own.tag != "DRAWN"));
    }
    run(&mut app, "U");
    assert_eq!(design_of(&app, "Company").edition, first);
    assert_eq!(value(&app, "S-03", "DRAWN"), "S-03");
}

#[test]
fn a_removed_cell_with_values_asks_first() {
    let mut app = app();
    build(&mut app, "Company");
    put(&mut app, "Company", "S-01", &[("DRAWN", "TH")]);
    change(&mut app, "Company");
    select(&mut app, "CHECKED");
    wizard(&mut app, TitleBlockMsg::Remove);
    assert!(
        design_state(&app).request().is_ok(),
        "it is empty on every sheet"
    );
    select(&mut app, "DRAWN");
    wizard(&mut app, TitleBlockMsg::Kind(Kind::Empty));
    assert!(design_state(&app).request().is_err());
    wizard(&mut app, TitleBlockMsg::Finish);
    assert_eq!(app.active_modal, Some(ModalKind::TitleBlock));
    wizard(&mut app, TitleBlockMsg::AcceptLoss(true));
    finish(&mut app);
    assert!(insert(&app, "S-01")
        .attributes
        .iter()
        .all(|own| own.tag != "DRAWN"));
}

#[test]
fn values_that_become_shared_are_chosen_and_then_follow_the_property() {
    let mut app = app();
    build(&mut app, "Company");
    for (sheet, drawn) in [("S-01", "Ann"), ("S-02", "Bob")] {
        put(&mut app, "Company", sheet, &[("DRAWN", drawn)]);
    }
    change(&mut app, "Company");
    select(&mut app, "DRAWN");
    wizard(
        &mut app,
        TitleBlockMsg::Source(Source::Shared("Author".into())),
    );
    assert!(design_state(&app).request().is_err());
    wizard(&mut app, TitleBlockMsg::Join("Author".into(), "Bob".into()));
    finish(&mut app);
    for sheet in ["S-01", "S-02"] {
        assert_eq!(value(&app, sheet, "DRAWN"), "Bob");
    }
    run(&mut app, "TITLEBLOCKMANAGE");
    manage(
        &mut app,
        TitleSheetsMsg::Shared("Author".into(), "Cleo".into()),
    );
    manage(&mut app, TitleSheetsMsg::Save);
    assert_eq!(value(&app, "S-01", "DRAWN"), "Cleo");
    let _ = app.update(Message::CloseModal);
    // And back: each sheet keeps what it shows, and the property lets it be.
    change(&mut app, "Company");
    select(&mut app, "DRAWN");
    wizard(&mut app, TitleBlockMsg::Source(Source::Sheet));
    finish(&mut app);
    block::set_property(doc_mut(&mut app), "Author", "Dan");
    let i = app.active_tab;
    app.tabs[i].scene.update_summary_field_hosts();
    assert_eq!(value(&app, "S-01", "DRAWN"), "Cleo");
}

#[test]
fn the_values_of_sheets_are_saved_in_one_step() {
    let mut app = app();
    build(&mut app, "Company");
    for sheet in ["S-01", "S-02"] {
        put(&mut app, "Company", sheet, &[]);
    }
    run(&mut app, "TITLEBLOCKMANAGE");
    manage(&mut app, TitleSheetsMsg::Page(Page::Sheets));
    let inserts: Vec<Handle> = sheets_state(&app)
        .sheets()
        .iter()
        .map(|own| own.insert)
        .collect();
    for (insert, name) in inserts.iter().zip(["Ann", "Bob"]) {
        manage(
            &mut app,
            TitleSheetsMsg::Value(*insert, "DRAWN".into(), name.into()),
        );
    }
    // Several words and a percent sign stay as they are.
    manage(
        &mut app,
        TitleSheetsMsg::Value(inserts[0], "TITLE_1".into(), "50% plan of it".into()),
    );
    manage(&mut app, TitleSheetsMsg::Save);
    assert_eq!(app.active_modal, Some(ModalKind::TitleSheets));
    assert_eq!(value(&app, "S-01", "TITLE_1"), "50% plan of it");
    assert_eq!(
        (value(&app, "S-01", "DRAWN"), value(&app, "S-02", "DRAWN")),
        ("Ann".into(), "Bob".into())
    );
    assert_eq!(sheets_state(&app).values_request(), Default::default());
    let _ = app.update(Message::CloseModal);
    run(&mut app, "U");
    assert_eq!(
        (value(&app, "S-01", "DRAWN"), value(&app, "S-02", "DRAWN")),
        Default::default()
    );
}

#[test]
fn a_revision_goes_on_the_picked_sheets_and_says_when_one_goes() {
    let mut app = app();
    build(&mut app, "Company");
    for sheet in ["S-01", "S-02"] {
        put(&mut app, "Company", sheet, &[]);
    }
    run(&mut app, "TITLEBLOCKMANAGE");
    let second = sheets_state(&app).sheets()[1].insert;
    for no in ["A", "B", "C", "D"] {
        assert_eq!(sheets_state(&app).full().is_empty(), no != "D");
        manage(&mut app, TitleSheetsMsg::Revision(0, no.into()));
        manage(&mut app, TitleSheetsMsg::AddRevision);
        // A second click must not add it again.
        assert_eq!(sheets_state(&app).revision, <[String; 4]>::default());
        manage(&mut app, TitleSheetsMsg::Pick(second, false));
    }
    let numbers = |app: &OpenCADStudio, sheet: &str| {
        [1, 2, 3].map(|row| value(app, sheet, &format!("REV{row}_NO")))
    };
    assert_eq!(numbers(&app, "S-01"), ["B", "C", "D"]);
    assert_eq!(numbers(&app, "S-02"), ["A", "", ""]);
}

#[test]
fn a_wrong_scale_is_found_and_corrected() {
    let mut app = app();
    draw(&mut app, (10_000.0, 5_000.0));
    build(&mut app, "Company");
    put(&mut app, "Company", "S-01", &[]);
    let right = value(&app, "S-01", "SCALE");
    run(&mut app, "TITLEBLOCKMANAGE");
    assert!(sheets_state(&app).wrong_scales().is_empty());
    let _ = app.update(Message::CloseModal);
    // Another program or command changes the view, not the annotation scale.
    let vp = viewports(&app, "S-01")[0].common.handle;
    let Some(EntityType::Viewport(own)) = doc_mut(&mut app).get_entity_mut(vp) else {
        panic!("no viewport");
    };
    own.custom_scale = 1.0 / 73.0;
    own.view_height = own.height * 73.0;
    run(&mut app, "TITLEBLOCKMANAGE");
    let wrong: Vec<String> = sheets_state(&app)
        .wrong_scales()
        .iter()
        .map(|(_, own)| own.to_string())
        .collect();
    assert_eq!(wrong, [right]);
    manage(&mut app, TitleSheetsMsg::CorrectScales);
    assert_eq!(value(&app, "S-01", "SCALE"), "1:73");
    assert!(sheets_state(&app).wrong_scales().is_empty());
    // Two scales on one sheet, then no viewport at all.
    let mut second = viewports(&app, "S-01")[0].clone();
    second.common.handle = Handle::NULL;
    second.id = 3;
    second.custom_scale = 1.0 / 20.0;
    second.view_height = second.height * 20.0;
    let i = app.active_tab;
    let second = app.tabs[i]
        .scene
        .add_entity(EntityType::Viewport(Box::new(second)));
    manage(&mut app, TitleSheetsMsg::CorrectScales);
    assert_eq!(value(&app, "S-01", "SCALE"), t!("As noted"));
    app.tabs[i].scene.erase_entities(&[vp, second]);
    manage(&mut app, TitleSheetsMsg::CorrectScales);
    assert_eq!(value(&app, "S-01", "SCALE"), "NTS");
}

#[test]
fn a_new_title_block_on_a_sheet_takes_the_values_of_the_old_one() {
    let mut app = app();
    build(&mut app, "One");
    put(&mut app, "One", "S-01", &[("DRAWN", "TH")]);
    run(&mut app, "TITLEBLOCK");
    wizard(&mut app, TitleBlockMsg::Style(Style::CornerBlock));
    wizard(&mut app, TitleBlockMsg::Turn);
    wizard(&mut app, TitleBlockMsg::Name("Two".into()));
    wizard(&mut app, TitleBlockMsg::Place(false));
    wizard(&mut app, TitleBlockMsg::Finish);
    let views = viewports(&app, "S-01").len();
    run(&mut app, "TITLEBLOCKPLACE");
    place(
        &mut app,
        TitlePlaceMsg::Choose(Choice::Drawing("Two".into())),
    );
    place(&mut app, TitlePlaceMsg::Layout(Some("S-01".into())));
    let (_, rows) = place_state(&app).rows();
    assert!(rows
        .iter()
        .any(|(tag, _, value)| tag == "DRAWN" && value == "TH"));
    place(&mut app, TitlePlaceMsg::Page(false));
    place(&mut app, TitlePlaceMsg::Apply);
    let scene = &app.tabs[app.active_tab].scene;
    assert_eq!(scene.title_sheets().len(), 1);
    assert_eq!(insert(&app, "S-01").block_name, "Two");
    assert_eq!(value(&app, "S-01", "DRAWN"), "TH");
    assert_eq!(
        scene.layout_page_mm("S-01").unwrap().x,
        420.0,
        "the page was to stay"
    );
    assert_eq!(viewports(&app, "S-01").len(), views);
}

#[test]
fn an_inch_block_has_its_size_on_a_page_in_millimetres() {
    let mut app = app();
    run(&mut app, "TITLEBLOCK");
    let paper = "ANSI D";
    let name = ocs_model::catalog::paper_catalog::catalog()
        .iter()
        .find(|own| own.label.contains(paper))
        .unwrap()
        .display();
    wizard(&mut app, TitleBlockMsg::Paper(name));
    assert_eq!(design_state(&app).shown(Number::Left), "0.75");
    // A length can name its unit.
    wizard(
        &mut app,
        TitleBlockMsg::Number(Number::Right, "25.4mm".into()),
    );
    assert!((design_state(&app).design.sheet.right - 1.0).abs() < 1e-9);
    wizard(&mut app, TitleBlockMsg::Name("Inch".into()));
    wizard(&mut app, TitleBlockMsg::Place(false));
    finish(&mut app);
    put(&mut app, "Inch", "S-01", &[]);
    assert!((insert(&app, "S-01").x_scale() - 25.4).abs() < 1e-9);
    let page = app.tabs[app.active_tab]
        .scene
        .layout_page_mm("S-01")
        .unwrap();
    assert!((page.x - 34.0 * 25.4).abs() < 0.01, "{page}");
}

#[test]
fn a_long_value_gets_narrower_and_then_is_told() {
    let mut app = app();
    build(&mut app, "Company");
    put(&mut app, "Company", "S-01", &[("DRAWN", "TH")]);
    let width = |app: &OpenCADStudio, tag: &str| {
        let insert = insert(app, "S-01");
        insert
            .attributes
            .iter()
            .find(|own| own.tag == tag)
            .unwrap()
            .width_factor
    };
    assert_eq!(width(&app, "DRAWN"), 1.0);
    run(&mut app, "TITLEBLOCKMANAGE");
    let own = sheets_state(&app).sheets()[0].insert;
    let long = |n: usize| TitleSheetsMsg::Value(own, "DRAWN".into(), "M".repeat(n));
    let told = |app: &OpenCADStudio| match &sheets_state(app).notice {
        Some(Ok(words)) => words.contains("S-01"),
        other => panic!("{other:?}"),
    };
    let mut narrower = false;
    for n in 5..40 {
        manage(&mut app, long(n));
        manage(&mut app, TitleSheetsMsg::Save);
        let factor = width(&app, "DRAWN");
        narrower |= factor < 1.0 && factor > 0.7 && !told(&app);
        if told(&app) {
            assert_eq!(factor, 0.7);
            assert!(narrower, "it was told before it was made narrower");
            return;
        }
    }
    panic!("40 letters fit");
}

#[test]
fn the_library_keeps_a_title_block_and_the_drawing_stays_as_it_is() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = app();
    app.block_dialogs.block_palette.library_dir = Some(folder.path().to_path_buf());
    run(&mut app, "TITLEBLOCK");
    let before = doc(&app).clone();
    wizard(&mut app, TitleBlockMsg::Style(Style::RightStrip));
    wizard(&mut app, TitleBlockMsg::Name("Büro A3".into()));
    wizard(&mut app, TitleBlockMsg::ToDrawing(false));
    wizard(&mut app, TitleBlockMsg::ToLibrary(true));
    let design = design_state(&app).design.clone();
    finish(&mut app);
    assert!(*doc(&app) == before);
    assert_eq!(library_files(folder.path()), ["Büro A3"]);
    let read = super::super::title_block::read_library(folder.path(), "Büro A3").unwrap();
    let edition = read.design.edition.clone();
    assert!(!edition.is_empty());
    assert_eq!(
        read.design,
        Design {
            edition: edition.clone(),
            ..design
        }
    );

    // The same name asks before it replaces the file.
    run(&mut app, "TITLEBLOCK");
    wizard(&mut app, TitleBlockMsg::Name("büro a3".into()));
    wizard(&mut app, TitleBlockMsg::ToLibrary(true));
    assert!(design_state(&app).request().is_err());
    wizard(&mut app, TitleBlockMsg::Replace(true));
    assert!(design_state(&app).request().is_ok());
    let _ = app.update(Message::CloseModal);

    // From the library onto a sheet.
    run(&mut app, "TITLEBLOCKPLACE");
    place(
        &mut app,
        TitlePlaceMsg::Choose(Choice::Library("Büro A3".into())),
    );
    assert!(place_state(&app).request().is_err());
    place(
        &mut app,
        TitlePlaceMsg::Loaded("Büro A3".into(), Ok(Box::new(read.clone()))),
    );
    place(&mut app, TitlePlaceMsg::Name("S-01".into()));
    place(
        &mut app,
        TitlePlaceMsg::Shared("Project".into(), "Bridge".into()),
    );
    place(&mut app, TitlePlaceMsg::Apply);
    assert_eq!(value(&app, "S-01", "PROJECT"), "Bridge");

    // A newer one of the same name.
    let mut newer = read;
    newer.design.edition = "7".into();
    newer.design.area.0 += 10.0;
    for (clash, block, now) in [
        (Clash::UseDrawing, "Büro A3", edition.as_str()),
        (Clash::NewName, "Büro A3 2", "7"),
        (Clash::Update, "Büro A3", "7"),
    ] {
        run(&mut app, "TITLEBLOCKPLACE");
        place(
            &mut app,
            TitlePlaceMsg::Choose(Choice::Library("Büro A3".into())),
        );
        place(
            &mut app,
            TitlePlaceMsg::Loaded("Büro A3".into(), Ok(Box::new(newer.clone()))),
        );
        assert!(place_state(&app).request().is_err(), "it asks");
        place(&mut app, TitlePlaceMsg::Clash(clash));
        place(&mut app, TitlePlaceMsg::Layout(None));
        let sheet = format!("{clash:?}");
        place(&mut app, TitlePlaceMsg::Name(sheet.clone()));
        place(&mut app, TitlePlaceMsg::Apply);
        assert_eq!(insert(&app, &sheet).block_name, block);
        assert_eq!(design_of(&app, block).edition, now, "{clash:?}");
    }
    assert_eq!(value(&app, "S-01", "PROJECT"), "Bridge");
}

#[test]
fn a_file_that_is_no_title_block_says_so() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("bad.dwg"), b"nothing").unwrap();
    let mut plain = Document::new();
    let _ = plain.add_entity(EntityType::Line(Line::new()));
    crate::io::save_wblock_snapshot(plain, &folder.path().join("plain.dwg"), None).unwrap();
    for name in ["bad", "plain", "gone"] {
        let error = super::super::title_block::read_library(folder.path(), name).unwrap_err();
        assert!(error.contains(name), "{error}");
    }
}

#[test]
fn a_saved_drawing_opens_with_its_title_blocks() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = app();
    build(&mut app, "Company");
    put(&mut app, "Company", "S-01", &[("DRAWN", "TH")]);
    let design = design_of(&app, "Company");
    for file in ["a.dwg", "a.dxf"] {
        let path = folder.path().join(file);
        crate::io::save(doc(&app), &path).unwrap();
        let mut scene = crate::scene::Scene::new();
        scene.session.document = crate::io::load_file(&path).unwrap();
        let shown = super::super::title_block::drawing(&scene);
        assert_eq!(shown.blocks.len(), 1, "{file}");
        assert_eq!(shown.blocks[0].design, design, "{file}");
        assert!(!shown.blocks[0].by_hand, "{file}");
        assert_eq!(shown.sheets[0].values["DRAWN"], "TH", "{file}");
        assert_eq!(shown.sheets[0].layout, "S-01", "{file}");
    }
}

#[test]
fn a_locked_layer_and_the_block_editor_refuse() {
    let mut app = app();
    build(&mut app, "Company");
    put(&mut app, "Company", "S-01", &[]);
    doc_mut(&mut app)
        .layers
        .get_mut(block::LAYER)
        .unwrap()
        .flags
        .locked = true;
    for command in ["TITLEBLOCK", "TITLEBLOCKPLACE", "TITLEBLOCKMANAGE"] {
        run(&mut app, command);
        assert_eq!(app.active_modal, None, "{command}");
    }
}

#[test]
fn a_logo_stays_with_the_block() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("logo.svg");
    std::fs::write(
        &path,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40"><rect width="80" height="40"/></svg>"#,
    )
    .unwrap();
    let mut app = app();
    run(&mut app, "TITLEBLOCK");
    let file = crate::io::title_block_logo::read(&path).map(Box::new);
    wizard(&mut app, TitleBlockMsg::LogoRead(Some(file)));
    wizard(&mut app, TitleBlockMsg::Name("Company".into()));
    wizard(&mut app, TitleBlockMsg::Place(false));
    finish(&mut app);
    let hatches = |app: &OpenCADStudio| {
        let own = doc(app).entities_in_block("Company");
        own.filter(|own| matches!(own, EntityType::Hatch(_)))
            .count()
    };
    assert_eq!(hatches(&app), 1);
    // The next change keeps it, and can remove it.
    change(&mut app, "Company");
    wizard(&mut app, TitleBlockMsg::Place(false));
    finish(&mut app);
    assert_eq!(hatches(&app), 1);
    change(&mut app, "Company");
    wizard(&mut app, TitleBlockMsg::Place(false));
    wizard(&mut app, TitleBlockMsg::RemoveLogo);
    finish(&mut app);
    assert_eq!(hatches(&app), 0);
}

#[test]
fn the_areas_of_a_logo_are_filled_after_the_drawing_is_saved() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40"><rect width="80" height="40"/></svg>"#;
    let folder = tempfile::tempdir().unwrap();
    let mut app = app();
    run(&mut app, "TITLEBLOCK");
    let file = crate::io::title_block_logo::from_bytes("logo.svg", svg.into()).map(Box::new);
    wizard(&mut app, TitleBlockMsg::LogoRead(Some(file)));
    wizard(&mut app, TitleBlockMsg::Name("Company".into()));
    wizard(&mut app, TitleBlockMsg::Place(false));
    finish(&mut app);
    for file in ["a.dwg", "a.dxf"] {
        let path = folder.path().join(file);
        crate::io::save(doc(&app), &path).unwrap();
        let read = crate::io::load_file(&path).unwrap();
        let outlines: Vec<usize> = read
            .entities_in_block("Company")
            .filter_map(|entity| match entity {
                EntityType::Hatch(hatch) => {
                    let edges = hatch.paths.iter().flat_map(|path| &path.edges);
                    Some(edges.filter(|edge| matches!(edge, BoundaryEdge::Polyline(own) if own.vertices.len() >= 4)).count())
                }
                _ => None,
            })
            .collect();
        assert_eq!(outlines, [1], "{file}");
    }
}

#[test]
fn a_new_value_gets_its_short_name_from_its_label() {
    let mut app = app();
    run(&mut app, "TITLEBLOCK");
    select(&mut app, "CHECKED");
    wizard(&mut app, TitleBlockMsg::Add);
    wizard(&mut app, TitleBlockMsg::Kind(Kind::Value));
    wizard(&mut app, TitleBlockMsg::Label("Job no.".into()));
    cell_of(&design_state(&app).design, "JOB_NO");
    // A name that is taken counts up.
    wizard(&mut app, TitleBlockMsg::Label("Drawn".into()));
    cell_of(&design_state(&app).design, "DRAWN_2");
    // A label of a cell that is there does not change its name.
    select(&mut app, "CLIENT");
    wizard(&mut app, TitleBlockMsg::Label("Customer".into()));
    cell_of(&design_state(&app).design, "CLIENT");
}

#[test]
fn a_wrong_number_keeps_the_last_good_one_and_stops_the_step() {
    let mut app = app();
    run(&mut app, "TITLEBLOCK");
    wizard(&mut app, TitleBlockMsg::Number(Number::Left, "2x".into()));
    let state = design_state(&app);
    assert_eq!(
        (state.design.sheet.left, state.shown(Number::Left)),
        (20.0, "2x".into())
    );
    assert!(state.step_problem(0).is_some());
    wizard(&mut app, TitleBlockMsg::Number(Number::Left, "400".into()));
    assert!(
        design_state(&app).step_problem(0).is_some(),
        "no room is left"
    );
    wizard(&mut app, TitleBlockMsg::Number(Number::Left, "25".into()));
    assert_eq!(design_state(&app).step_problem(0), None);
}

#[test]
fn a_new_sheet_shows_a_model_that_is_larger_than_the_listed_scales() {
    let mut app = app();
    let model = 123_456_789.0;
    draw(&mut app, (model, 1_000.0));
    build(&mut app, "Company");
    put(&mut app, "Company", "S-01", &[]);
    let view = &viewports(&app, "S-01")[0];
    assert!(view.width / view.custom_scale >= model);
    assert!(view.status.locked);
}

#[test]
fn a_sheet_of_an_empty_drawing_has_a_view_that_can_move() {
    let mut app = app();
    build(&mut app, "Company");
    put(&mut app, "Company", "S-01", &[]);
    assert!(!viewports(&app, "S-01")[0].status.locked);
}

#[test]
fn a_sheet_gets_the_paper_of_its_new_title_block_and_keeps_no_old_fields() {
    let mut app = app();
    build(&mut app, "One");
    put(&mut app, "One", "S-01", &[]);
    run(&mut app, "TITLEBLOCK");
    wizard(&mut app, TitleBlockMsg::Turn);
    wizard(&mut app, TitleBlockMsg::Name("Two".into()));
    wizard(&mut app, TitleBlockMsg::Place(false));
    finish(&mut app);
    let fields = |app: &OpenCADStudio| {
        let objects = doc(app).objects.values();
        objects
            .filter(|own| matches!(own, document::objects::ObjectType::Field(_)))
            .count()
    };
    let before = fields(&app);
    run(&mut app, "TITLEBLOCKPLACE");
    place(
        &mut app,
        TitlePlaceMsg::Choose(Choice::Drawing("Two".into())),
    );
    place(&mut app, TitlePlaceMsg::Layout(Some("S-01".into())));
    place(&mut app, TitlePlaceMsg::Page(true));
    place(&mut app, TitlePlaceMsg::Apply);
    let page = app.tabs[app.active_tab].scene.layout_page_mm("S-01");
    let page = page.expect("no page");
    assert_eq!((page.x, page.y), (297.0, 420.0));
    assert_eq!(fields(&app), before);
}

#[test]
fn only_a_single_viewport_gives_the_scale_field() {
    let mut app = app();
    draw(&mut app, (10_000.0, 5_000.0));
    build(&mut app, "Company");
    put(&mut app, "Company", "S-01", &[]);
    let view = viewports(&app, "S-01").remove(0);
    let i = app.active_tab;
    let (scale, field) = app.tabs[i].scene.sheet_scale("S-01");
    assert_eq!(field, Some(view.common.handle));
    // Of two, the other one can change alone.
    let mut second = view;
    second.common.handle = Handle::NULL;
    second.id = 3;
    let scene = &mut app.tabs[i].scene;
    scene.add_entity(EntityType::Viewport(Box::new(second)));
    assert_eq!(scene.sheet_scale("S-01"), (scale, None));
}

#[test]
fn a_library_file_that_is_open_or_cannot_be_written_stays_as_it_is() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = app();
    app.block_dialogs.block_palette.library_dir = Some(folder.path().to_path_buf());
    let i = app.active_tab;
    let save = |app: &mut OpenCADStudio, name: &str| {
        run(app, "TITLEBLOCK");
        wizard(app, TitleBlockMsg::Name(name.into()));
        wizard(app, TitleBlockMsg::ToDrawing(false));
        wizard(app, TitleBlockMsg::ToLibrary(true));
        wizard(app, TitleBlockMsg::Finish);
        design_state(app).error.is_some()
    };
    // Some systems ignore the capitals of a file name.
    for open in ["Open.dwg", "OPEN.dwg"] {
        app.tabs[i].current_path = Some(folder.path().join(open));
        assert!(save(&mut app, "Open"), "{open}");
        assert!(library_files(folder.path()).is_empty());
        let _ = app.update(Message::CloseModal);
    }
    app.tabs[i].current_path = None;
    // A folder has the name of the file.
    std::fs::create_dir(folder.path().join("Taken.dwg")).unwrap();
    assert!(save(&mut app, "Taken"));
    let left = std::fs::read_dir(folder.path()).unwrap().count();
    assert_eq!(left, 1, "a part of the file is left");
}

#[test]
fn a_read_only_session_changes_no_title_block() {
    let mut app = app();
    build(&mut app, "Company");
    run(&mut app, "TITLEBLOCKPLACE");
    place(
        &mut app,
        TitlePlaceMsg::Choose(Choice::Drawing("Company".into())),
    );
    place(&mut app, TitlePlaceMsg::Name("S-01".into()));
    app.lifecycle.read_only = true;
    place(&mut app, TitlePlaceMsg::Apply);
    assert!(place_state(&app).error.is_some());
    assert!(app.tabs[app.active_tab].scene.title_sheets().is_empty());
}

/// Opens the window to place `block`, as the library file `name` has it.
fn load(app: &mut OpenCADStudio, name: &str, block: &Block) {
    run(app, "TITLEBLOCKPLACE");
    let choice = Choice::Library(name.into());
    place(app, TitlePlaceMsg::Choose(choice));
    let read = Ok(Box::new(block.clone()));
    place(app, TitlePlaceMsg::Loaded(name.into(), read));
}

fn block_of(app: &OpenCADStudio, name: &str) -> Block {
    let shown = super::super::title_block::drawing(&app.tabs[app.active_tab].scene);
    shown.block(name).expect("no block").clone()
}

#[test]
fn a_library_title_block_of_someone_else_never_moves_a_value() {
    let mut app = app();
    build(&mut app, "Company");
    put(
        &mut app,
        "Company",
        "S-01",
        &[("DRAWN", "TH"), ("CHECKED", "KM")],
    );
    // Theirs has the same name, and other values in the same cells.
    let mut theirs = block_of(&app, "Company");
    theirs.design.id = "theirs".into();
    let (drawn, checked) = (
        cell_of(&theirs.design, "DRAWN"),
        cell_of(&theirs.design, "CHECKED"),
    );
    for (cell, new, shared) in [(drawn, "OTHER", false), (checked, "DRAWN", false)]
        .into_iter()
        .chain([(cell_of(&theirs.design, "DATE"), "CHECKED", true)])
    {
        if let Some(Content::Field(field)) =
            theirs.design.cell_mut(cell).map(|cell| &mut cell.content)
        {
            field.tag = new.into();
            if shared {
                field.source = Source::Shared("Checker".into());
            }
        }
    }
    let first = design_of(&app, "Company");
    if let Some(Content::Field(field)) = theirs
        .design
        .cell_mut(cell_of(&first, "TITLE"))
        .map(|cell| &mut cell.content)
    {
        field.lines = 1;
    }
    run(&mut app, "TITLEBLOCKMANAGE");
    let sheet = sheets_state(&app).sheets()[0].insert;
    manage(
        &mut app,
        TitleSheetsMsg::Value(sheet, "TITLE_2".into(), "East".into()),
    );
    manage(&mut app, TitleSheetsMsg::Save);
    let _ = app.update(Message::CloseModal);

    load(&mut app, "Company", &theirs);
    place(&mut app, TitlePlaceMsg::Clash(Clash::Update));
    place(&mut app, TitlePlaceMsg::Layout(None));
    place(&mut app, TitlePlaceMsg::Name("S-02".into()));
    assert!(place_state(&app).request().is_err(), "it asks for TITLE_2");
    place(&mut app, TitlePlaceMsg::AcceptLoss(true));
    place(&mut app, TitlePlaceMsg::Apply);
    assert_eq!(app.active_modal, None);
    assert_eq!(value(&app, "S-01", "DRAWN"), "TH");
    assert_eq!(value(&app, "S-01", "OTHER"), "");
    // The one that every sheet shares now came along.
    assert_eq!(value(&app, "S-01", "CHECKED"), "KM");
    assert_eq!(value(&app, "S-02", "CHECKED"), "KM");
}

#[test]
fn a_name_in_other_capitals_is_the_same_block() {
    let mut app = app();
    build(&mut app, "BÜRO");
    let mut theirs = block_of(&app, "BÜRO");
    theirs.name = "Büro".into();
    run(&mut app, "TITLEBLOCK");
    wizard(&mut app, TitleBlockMsg::Name("Büro".into()));
    assert!(design_state(&app).request().is_err());
    let _ = app.update(Message::CloseModal);
    theirs.design.edition = "other".into();
    load(&mut app, "Büro", &theirs);
    assert!(place_state(&app).request().is_err(), "it asks");
}

#[test]
fn a_title_block_made_again_is_another_edition() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = app();
    app.block_dialogs.block_palette.library_dir = Some(folder.path().to_path_buf());
    run(&mut app, "TITLEBLOCK");
    wizard(&mut app, TitleBlockMsg::Name("Company".into()));
    wizard(&mut app, TitleBlockMsg::ToLibrary(true));
    wizard(&mut app, TitleBlockMsg::Place(false));
    finish(&mut app);
    let read =
        || super::super::title_block::read_library(folder.path(), "Company").expect("no file");
    let first = read();
    // The one in the drawing is the one in the file.
    load(&mut app, "Company", &first);
    place(&mut app, TitlePlaceMsg::Layout(None));
    assert!(place_state(&app).request().is_ok());
    let _ = app.update(Message::CloseModal);
    // Changed in the library only.
    run(&mut app, "TITLEBLOCK");
    wizard(
        &mut app,
        TitleBlockMsg::Start(Start::Library("Company".into())),
    );
    wizard(
        &mut app,
        TitleBlockMsg::Loaded("Company".into(), Ok(Box::new(first))),
    );
    wizard(
        &mut app,
        TitleBlockMsg::Number(Number::AreaHeight, "45".into()),
    );
    wizard(&mut app, TitleBlockMsg::Name("Company".into()));
    wizard(&mut app, TitleBlockMsg::ToDrawing(false));
    wizard(&mut app, TitleBlockMsg::ToLibrary(true));
    wizard(&mut app, TitleBlockMsg::Replace(true));
    finish(&mut app);
    load(&mut app, "Company", &read());
    assert!(place_state(&app).request().is_err(), "it asks");
}

#[test]
fn a_new_paper_keeps_the_units_and_the_views_of_a_sheet() {
    let mut app = app();
    draw(&mut app, (10_000.0, 5_000.0));
    let i = app.active_tab;
    // A sheet in inches in a drawing in millimetres.
    doc_mut(&mut app).header.insertion_units = 1;
    build(&mut app, "Inches");
    put(&mut app, "Inches", "S-01", &[]);
    doc_mut(&mut app).header.insertion_units = 4;
    run(&mut app, "TITLEBLOCK");
    wizard(&mut app, TitleBlockMsg::Name("Metric".into()));
    wizard(&mut app, TitleBlockMsg::Place(false));
    finish(&mut app);
    let design = design_of(&app, "Metric");
    assert_eq!(design.sheet.size_mm(), (420.0, 297.0));
    let units = |app: &OpenCADStudio| {
        let mut objects = doc(app).objects.values();
        objects.find_map(|own| match own {
            document::objects::ObjectType::Layout(own) if own.name == "S-01" => {
                Some(own.plot_paper_units)
            }
            _ => None,
        })
    };
    let before = (units(&app), viewports(&app, "S-01"));
    assert_eq!(before.0, Some(0), "the sheet is not in inches");
    run(&mut app, "TITLEBLOCKPLACE");
    place(
        &mut app,
        TitlePlaceMsg::Choose(Choice::Drawing("Metric".into())),
    );
    place(&mut app, TitlePlaceMsg::Layout(Some("S-01".into())));
    place(&mut app, TitlePlaceMsg::Apply);
    assert_eq!((units(&app), viewports(&app, "S-01")), before);
    let page = app.tabs[i].scene.layout_page_mm("S-01").expect("no page");
    assert!(page.abs_diff_eq(glam::DVec2::new(420.0, 297.0), 0.01));
    let scale = insert(&app, "S-01").x_scale();
    assert!((scale - 1.0 / 25.4).abs() < 1e-9, "{scale}");
}

#[test]
fn a_smaller_title_block_asks_before_values_go() {
    let mut app = app();
    build(&mut app, "One");
    put(
        &mut app,
        "One",
        "S-01",
        &[("TITLE_1", "Plan"), ("TITLE_2", "East")],
    );
    run(&mut app, "TITLEBLOCKMANAGE");
    for no in ["A", "B", "C"] {
        manage(&mut app, TitleSheetsMsg::Revision(0, no.into()));
        manage(&mut app, TitleSheetsMsg::AddRevision);
    }
    let _ = app.update(Message::CloseModal);
    run(&mut app, "TITLEBLOCK");
    let revisions = design_state(&app)
        .design
        .cells()
        .iter()
        .find(|cell| matches!(cell.content, Content::Revisions { .. }))
        .expect("no table")
        .id;
    wizard(&mut app, TitleBlockMsg::Select(revisions));
    wizard(&mut app, TitleBlockMsg::Lines(2));
    wizard(&mut app, TitleBlockMsg::Name("Two".into()));
    wizard(&mut app, TitleBlockMsg::Place(false));
    finish(&mut app);
    run(&mut app, "TITLEBLOCKPLACE");
    place(
        &mut app,
        TitlePlaceMsg::Choose(Choice::Drawing("Two".into())),
    );
    place(&mut app, TitlePlaceMsg::Layout(Some("S-01".into())));
    place(&mut app, TitlePlaceMsg::Apply);
    assert_eq!(insert(&app, "S-01").block_name, "One", "it did not ask");
    place(&mut app, TitlePlaceMsg::AcceptLoss(true));
    place(&mut app, TitlePlaceMsg::Apply);
    assert_eq!(value(&app, "S-01", "TITLE_2"), "East");
    // The newest ones stay.
    let numbers = [1, 2].map(|row| value(&app, "S-01", &format!("REV{row}_NO")));
    assert_eq!(numbers, ["B", "C"]);
}

#[test]
fn a_title_block_in_the_model_follows_a_change() {
    let mut app = app();
    build(&mut app, "Company");
    put(&mut app, "Company", "S-01", &[("DRAWN", "TH")]);
    let mut own = insert(&app, "S-01");
    own.common.handle = Handle::NULL;
    own.common.owner_handle = Handle::NULL;
    for attribute in &mut own.attributes {
        attribute.common.handle = Handle::NULL;
    }
    let i = app.active_tab;
    app.tabs[i].scene.session.current_layout = "Model".into();
    let copy = app.tabs[i].scene.add_entity(EntityType::Insert(own));
    let loose = app.tabs[i].scene.loose_title_blocks();
    assert_eq!(loose.len(), 1);
    assert_eq!(loose[0].layout, "Model");
    change(&mut app, "Company");
    select(&mut app, "DRAWN");
    wizard(&mut app, TitleBlockMsg::Tag("AUTHOR".into()));
    finish(&mut app);
    let Some(EntityType::Insert(own)) = doc(&app).get_entity(copy) else {
        panic!("no reference");
    };
    let author = own.attributes.iter().find(|own| own.tag == "AUTHOR");
    assert_eq!(author.map(|own| own.get_value()), Some("TH"));
    // What goes there is listed too.
    change(&mut app, "Company");
    select(&mut app, "AUTHOR");
    wizard(&mut app, TitleBlockMsg::Remove);
    assert_eq!(design_state(&app).losses().len(), 2);
    // It cannot follow on a locked layer.
    let _ = app.update(Message::CloseModal);
    let mut layer = document::tables::Layer::new("Kept");
    layer.lock();
    let _ = doc_mut(&mut app).layers.add(layer);
    if let Some(EntityType::Insert(own)) = doc_mut(&mut app).get_entity_mut(copy) {
        own.common.layer = "Kept".into();
    }
    assert!(app.tabs[i].scene.title_block_barrier().is_some());
}

#[test]
fn a_change_of_the_design_waits_for_unsaved_values() {
    let mut app = app();
    build(&mut app, "Company");
    put(&mut app, "Company", "S-01", &[]);
    run(&mut app, "TITLEBLOCKMANAGE");
    let sheet = sheets_state(&app).sheets()[0].insert;
    let typed = TitleSheetsMsg::Value(sheet, "DRAWN".into(), "TH".into());
    manage(&mut app, typed);
    manage(&mut app, TitleSheetsMsg::Edit("Company".into()));
    assert_eq!(app.active_modal, Some(ModalKind::TitleSheets));
    assert!(sheets_state(&app).unsaved());
    manage(&mut app, TitleSheetsMsg::Save);
    manage(&mut app, TitleSheetsMsg::Edit("Company".into()));
    assert_eq!(app.active_modal, Some(ModalKind::TitleBlock));
}

#[test]
fn a_shared_value_finds_its_property_in_any_spelling() {
    let mut app = app();
    doc_mut(&mut app).summary_info.custom_properties.extend([
        ("BÜRO".into(), "Bremen".into()),
        ("Job ".into(), "Old".into()),
    ]);
    run(&mut app, "TITLEBLOCK");
    for (tag, name) in [("CLIENT", "Büro"), ("PROJECT", " Job ")] {
        select(&mut app, tag);
        wizard(&mut app, TitleBlockMsg::Property(name.into()));
    }
    wizard(&mut app, TitleBlockMsg::Name("Company".into()));
    wizard(&mut app, TitleBlockMsg::Place(false));
    finish(&mut app);
    run(&mut app, "TITLEBLOCKPLACE");
    place(
        &mut app,
        TitlePlaceMsg::Shared("Job".into(), "Bridge".into()),
    );
    place(&mut app, TitlePlaceMsg::Layout(None));
    place(&mut app, TitlePlaceMsg::Name("S-01".into()));
    place(&mut app, TitlePlaceMsg::Apply);
    assert_eq!(value(&app, "S-01", "CLIENT"), "Bremen");
    assert_eq!(value(&app, "S-01", "PROJECT"), "Bridge");
}

#[test]
fn a_late_library_file_does_not_undo_another_choice() {
    let mut app = app();
    build(&mut app, "Company");
    run(&mut app, "TITLEBLOCK");
    wizard(
        &mut app,
        TitleBlockMsg::Start(Start::Library("Slow".into())),
    );
    // Until it is there, nothing can be edited.
    let before = design_state(&app).design.clone();
    wizard(&mut app, TitleBlockMsg::Style(Style::RightStrip));
    assert_eq!(design_state(&app).design, before);
    assert!(design_state(&app).request().is_err());
    wizard(
        &mut app,
        TitleBlockMsg::Start(Start::Change("Company".into())),
    );
    let own = design_state(&app).design.clone();
    wizard(
        &mut app,
        TitleBlockMsg::Loaded("Slow".into(), Err("broken".into())),
    );
    assert_eq!(design_state(&app).design, own);
    assert_eq!(design_state(&app).error, None);
}

#[test]
fn a_read_only_session_writes_no_library_file() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = app();
    app.block_dialogs.block_palette.library_dir = Some(folder.path().to_path_buf());
    run(&mut app, "TITLEBLOCK");
    wizard(&mut app, TitleBlockMsg::ToDrawing(false));
    wizard(&mut app, TitleBlockMsg::ToLibrary(true));
    app.lifecycle.read_only = true;
    wizard(&mut app, TitleBlockMsg::Finish);
    assert!(design_state(&app).error.is_some());
    assert!(library_files(folder.path()).is_empty());
}

#[test]
fn a_sheet_from_another_language_is_not_wrong() {
    let mut app = app();
    draw(&mut app, (10_000.0, 5_000.0));
    build(&mut app, "Company");
    put(&mut app, "Company", "S-01", &[]);
    let mut second = viewports(&app, "S-01").remove(0);
    second.common.handle = Handle::NULL;
    second.id = 3;
    second.custom_scale /= 2.0;
    second.view_height *= 2.0;
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene.add_entity(EntityType::Viewport(Box::new(second)));
    let own = scene.title_sheets()[0].insert;
    scene.set_title_values(own, &[("SCALE".into(), "Wie angegeben".into())]);
    run(&mut app, "TITLEBLOCKMANAGE");
    assert!(sheets_state(&app).wrong_scales().is_empty());
    let scene = &mut app.tabs[i].scene;
    scene.set_title_values(own, &[("SCALE".into(), "1:50".into())]);
    run(&mut app, "TITLEBLOCKMANAGE");
    assert_eq!(sheets_state(&app).wrong_scales().len(), 1);
}

#[test]
fn the_file_name_comes_without_its_folder() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = app();
    run(&mut app, "TITLEBLOCK");
    select(&mut app, "DRAWN");
    wizard(&mut app, TitleBlockMsg::Source(Source::FileName));
    wizard(&mut app, TitleBlockMsg::Name("Company".into()));
    wizard(&mut app, TitleBlockMsg::Place(false));
    finish(&mut app);
    put(&mut app, "Company", "S-01", &[]);
    let path = folder.path().join("House.dwg");
    let save = serde_json::json!({"op": "save", "path": path.to_string_lossy()});
    let saved = app.automation_op(&save.to_string());
    assert_eq!(saved["ok"], true, "{saved}");
    let i = app.active_tab;
    app.tabs[i].scene.refresh_all_title_fields();
    assert_eq!(value(&app, "S-01", "DRAWN"), "House.dwg");
}
