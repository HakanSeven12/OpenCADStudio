use crate::ui::messages::PanelsMsg;
use crate::ui::window::block_definition::BlockDefMsg;
use crate::app::OpenCADStudio;

fn fresh_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

#[test]
fn ncopy_starts_nested_object_selection() {
    let mut app = fresh_app();
    let _ = app.run_command_line("NCOPY");
    assert_eq!(
        app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .map(|active| active.name()),
        Some("NCOPY")
    );
}

// Words after -WBLOCK answer its prompts, whatever FILEDIA says: the file
// name, then what to write.
#[test]
fn wblock_on_one_line_writes_the_block_to_the_named_file() {
    let folder = std::env::temp_dir().join(format!("ocs-wblock-line-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("chair.dwg");
    let mut app = fresh_app();
    for line in [
        "LINE 0,0 10,0".to_string(),
        "-BLOCK CHAIR 0,0 ALL \"\"".to_string(),
        format!("-WBLOCK \"{}\" CHAIR", path.display()),
    ] {
        let request = serde_json::json!({ "op": "run", "cmd": line }).to_string();
        let reply = app.automation_op(&request);
        assert_eq!(reply["ok"], true, "{line}: {reply}");
    }
    assert!(path.exists());
    let _ = std::fs::remove_dir_all(&folder);
}

// MINSERT on one line: scale and rotation, then rows and columns.
#[test]
fn minsert_on_one_line_places_the_whole_array() {
    let mut app = fresh_app();
    for line in ["LINE 0,0 10,0", "-BLOCK B 0,0 ALL \"\"", "MINSERT B 50,0 1 1 0 2 3 20 30"] {
        let _ = app.run_command_line(line);
    }
    let i = app.active_tab;
    assert!(app.tabs[i].active_cmd.is_none());
    let array = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .filter_map(|e| match e {
            document::EntityType::Insert(ins) if ins.is_minsert() => Some(ins),
            _ => None,
        })
        .next()
        .expect("an array of references");
    assert_eq!((array.row_count, array.column_count), (2, 3));
    assert_eq!((array.row_spacing, array.column_spacing), (20.0, 30.0));
}

// The Write Block dialog prints coordinates the way the drawing prints
// them, and a picked point lands in the same field.
#[test]
fn write_block_dialog_prints_coordinates_at_the_drawing_precision() {
    let mut app = fresh_app();
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.linear_unit_precision = 2;
    let _ = app.run_command_line("WBLOCK");
    let state = app.dialogs.wblock.as_ref().expect("the dialog opens");
    assert_eq!(state.base_point_x, "0.00", "bare zero at LUPREC 2");
    let _ = app.dispatch_command("WBLOCK_POINT_PICKED 2.5 7.126 0");
    let state = app.dialogs.wblock.as_ref().expect("the dialog stays open");
    assert_eq!(state.base_point_x, "2.50");
    assert_eq!(state.base_point_y, "7.13");
    assert_eq!(state.base_point_z, "0.00");
}

// BLOCK opens its dialog with keyboard focus on the Name field: the command
// hands back a focus task instead of nothing (232).
#[test]
fn block_dialog_asks_for_keyboard_focus_on_the_name_field() {
    let mut app = fresh_app();
    let task = app.dispatch_command("BLOCK");
    assert!(app.block_dialogs.block_definition.is_some());
    assert!(task.units() > 0, "a focus task runs when the dialog opens");
}

// The Block dialog prints its base point the same way the drawing does, and
// a point picked from the drawing lands in the same fields.
#[test]
fn block_dialog_prints_coordinates_at_the_drawing_precision() {
    let mut app = fresh_app();
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.linear_unit_precision = 2;
    app.tabs[i].scene.define_block_raw(
        "PRE_BASE",
        document::Vector3::new(10.0, 5.0, 0.0),
        vec![document::EntityType::Line(
            document::entities::Line::from_points(
                document::Vector3::new(10.0, 5.0, 0.0),
                document::Vector3::new(30.0, 5.0, 0.0),
            ),
        )],
    );
    let _ = app.run_command_line("BLOCK");
    let state = app
        .block_dialogs.block_definition
        .as_ref()
        .expect("the dialog opens with the drawing's precision");
    assert_eq!(state.base_point_x, "0.00", "bare zero at LUPREC 2");
    let _ = app.dispatch_command("BLOCK_POINT_PICKED 2.5 7.126 0");
    let state = app
        .block_dialogs.block_definition
        .as_ref()
        .expect("the dialog stays open");
    assert_eq!(state.base_point_x, "2.50");
    assert_eq!(state.base_point_y, "7.13");
    assert_eq!(state.base_point_z, "0.00");
    assert_eq!(
        state.parse_base_point(),
        glam::DVec3::new(2.5, 7.13, 0.0),
        "the printed text reads back as the point it shows"
    );

    // Choosing an existing definition prefills from its base, printed the
    // same way rather than at a fixed number of decimals.
    let _ = app.update(crate::app::Message::BlockDef(BlockDefMsg::NameSelect(
        "PRE_BASE".to_string(),
    )));
    let state = app
        .block_dialogs.block_definition
        .as_ref()
        .expect("the dialog stays open");
    assert_eq!(state.base_point_x, "10.00");
    assert_eq!(state.base_point_y, "5.00");
    assert_eq!(state.base_point_z, "0.00");
    assert_eq!(
        state.parse_base_point(),
        glam::DVec3::new(10.0, 5.0, 0.0),
        "the prefilled base reads back exactly"
    );
}

/// Run one command line and return only the command-line text it appended.
fn run_capture(app: &mut OpenCADStudio, cmd: &str) -> String {
    let start = app.command_line.history.len();
    let _ = app.run_command_line(cmd);
    app.command_line.history[start..]
        .iter()
        .map(|e| e.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn define_line_block(app: &mut OpenCADStudio, tab: usize, name: &str) {
    let mut line = document::entities::Line::new();
    line.start = document::types::Vector3::ZERO;
    line.end = document::types::Vector3::new(10.0, 0.0, 0.0);
    app.tabs[tab]
        .scene
        .define_block_from_owned_entities(
            vec![document::EntityType::Line(line)],
            name,
            glam::DVec3::ZERO,
        )
        .unwrap();
}

fn feed(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(crate::app::Message::CommandInput(text.to_string()));
    let _ = app.update(crate::app::Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
}

// -INSERT remembers the last block used in *this* drawing, so the
// bracketed default is always one of the definitions it offers.
#[test]
fn insert_default_name_is_remembered_per_drawing() {
    let mut app = fresh_app();
    let first = app.active_tab;
    define_line_block(&mut app, first, "ALPHA");
    app.record_block_insert("ALPHA");
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(2));
    app.active_tab = 1;
    define_line_block(&mut app, 1, "BETA");
    app.record_block_insert("BETA");
    app.tabs[1].active_cmd = None;

    app.active_tab = first;
    let out = run_capture(&mut app, "-INSERT");
    assert!(out.contains("<ALPHA>"), "{out}");
    assert!(!out.contains("<BETA>"), "{out}");
    app.tabs[first].active_cmd = None;

    app.active_tab = 1;
    let out = run_capture(&mut app, "-INSERT");
    assert!(out.contains("<BETA>"), "{out}");
    assert!(!out.contains("<ALPHA>"), "{out}");
}

// A remembered name that no longer names a definition of the drawing is
// not offered as the default.
#[test]
fn insert_default_name_is_dropped_when_the_block_is_not_defined() {
    let mut app = fresh_app();
    let i = app.active_tab;
    define_line_block(&mut app, i, "REAL");
    let _ = app.run_command_line("INSNAME GHOST");
    let out = run_capture(&mut app, "-INSERT");
    assert!(out.contains("Enter block name or [?]:"), "{out}");
    assert!(!out.contains("GHOST"), "{out}");
}

// `?` prints the definitions into the transcript and returns to the name
// prompt, so the operator can still pick one.
#[test]
fn insert_listing_prints_and_returns_to_the_name_prompt() {
    let mut app = fresh_app();
    let i = app.active_tab;
    define_line_block(&mut app, i, "ALPHA");
    let _ = app.run_command_line("-INSERT");
    let start = app.command_line.history.len();
    feed(&mut app, "?");
    feed(&mut app, "*");
    let out = app.command_line.history[start..]
        .iter()
        .map(|e| e.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(out.contains("Defined blocks."), "{out}");
    assert!(out.contains("\"ALPHA\""), "{out}");
    let cmd = app.tabs[i]
        .active_cmd
        .as_ref()
        .expect("-INSERT stays active after the listing");
    assert_eq!(cmd.prompt(), "Enter block name or [?]:");
    assert!(out.contains("Enter block name or [?]:"), "{out}");
}

/// A drawing named at -INSERT's block prompt comes in at the scale its
/// INSUNITS asks for against the host's, as an XREF of it does: a 10 m
/// line in a millimetre drawing is 10,000 mm long. (#3474)
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn insert_of_a_drawing_file_converts_its_units() {
    const MILLIMETERS: i16 = 4;
    let cases = [
        ("metres", 6, 1000.0),
        ("feet", 2, 304.8),
        ("inches", 1, 25.4),
        ("millimetres", MILLIMETERS, 1.0),
        ("unitless", 0, 1.0),
    ];
    let mut scales = Vec::new();
    for (name, units, _) in cases {
        let mut source = fresh_app();
        let s = source.active_tab;
        let mut line = document::entities::Line::new();
        line.end = document::types::Vector3::new(10.0, 0.0, 0.0);
        source.tabs[s]
            .scene
            .add_entity(document::EntityType::Line(line));
        source.tabs[s].scene.session.document.header.insertion_units = units;
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join(format!("{name}.dwg"));
        crate::io::save(&source.tabs[s].scene.session.document, &path).expect("write the source drawing");

        let mut app = fresh_app();
        let i = app.active_tab;
        app.tabs[i].scene.session.document.header.insertion_units = MILLIMETERS;
        let _ = app.run_command_line(&format!("-INSERT {} 0,0 1 1 0", path.display()));
        let transcript = app
            .command_line
            .history
            .iter()
            .map(|e| e.text.as_str())
            .collect::<Vec<_>>()
            .join(" | ");
        let scale = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Insert(insert) => Some(insert.x_scale()),
                _ => None,
            });
        scales.push((name, scale, transcript));
    }
    for ((name, _, expected), (_, scale, transcript)) in cases.iter().zip(&scales) {
        let scale =
            scale.unwrap_or_else(|| panic!("{name}: no block reference was inserted: {transcript}"));
        assert!(
            (scale - expected).abs() < 1e-9,
            "{name} drawing inserted into a millimetre drawing at scale {scale}, expected \
             {expected}; all scales: {:?}",
            scales.iter().map(|(n, s, _)| (n, s)).collect::<Vec<_>>()
        );
    }
}

// ATTMAN and BATTMAN open the Block Attribute Manager. A drawing without
// attributed blocks has nothing to manage, which both report instead of
// opening it.
#[test]
fn attman_and_battman_report_a_drawing_without_attributed_blocks() {
    for command in ["ATTMAN", "BATTMAN"] {
        let output = run_capture(&mut fresh_app(), command);
        assert_eq!(
            output, "This drawing contains no attributed blocks.",
            "{command}"
        );
    }
}

#[test]
fn blockpalette_toggles_panel() {
    let mut app = fresh_app();
    assert!(!app.panels_shown.show_block_palette);
    let _ = app.run_command_line("BLOCKPALETTE");
    assert!(app.panels_shown.show_block_palette);
    assert!(
        app.dock_ui.dock_peek == Some(crate::ui::dock::PanelId::BlockPalette),
        "palette must open expanded, not as the collapsed bar"
    );
    // BLOCKSPALETTE only opens; BLOCKSPALETTECLOSE closes.
    let _ = app.run_command_line("BLOCKSPALETTE");
    assert!(app.panels_shown.show_block_palette);
    let _ = app.run_command_line("BLOCKSPALETTECLOSE");
    assert!(!app.panels_shown.show_block_palette);
}

#[test]
fn blockpalette_refresh_lists_blocks() {
    let mut app = fresh_app();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut line = document::entities::Line::new();
    line.start = document::types::Vector3::ZERO;
    line.end = document::types::Vector3::new(10.0, 0.0, 0.0);
    app.tabs[i]
        .scene
        .define_block_from_owned_entities(
            vec![document::EntityType::Line(line)],
            "Widget",
            glam::DVec3::ZERO,
        )
        .unwrap();
    let _ = app.run_command_line("BLOCKPALETTE");
    assert!(app.panels_shown.show_block_palette);
    assert_eq!(app.block_dialogs.block_palette.cached_names, vec!["Widget"]);
    assert_eq!(app.block_dialogs.block_palette.blocks.len(), 1);
}

#[test]
fn blockpalette_refresh_if_stale() {
    let mut app = fresh_app();
    app.automation_op(r#"{"op":"new"}"#);
    app.panels_shown.show_block_palette = true;
    app.refresh_block_palette();
    assert!(app.block_dialogs.block_palette.blocks.is_empty());
    let i = app.active_tab;
    let mut line = document::entities::Line::new();
    line.start = document::types::Vector3::ZERO;
    line.end = document::types::Vector3::new(10.0, 0.0, 0.0);
    app.tabs[i]
        .scene
        .define_block_from_owned_entities(
            vec![document::EntityType::Line(line)],
            "Widget",
            glam::DVec3::ZERO,
        )
        .unwrap();
    app.refresh_block_palette_if_stale();
    assert!(app.block_dialogs.block_palette.blocks.iter().any(|b| b.name == "Widget"));
}

#[test]
fn blockpalette_click_on_a_drawing_block_keeps_the_previews() {
    let mut app = fresh_app();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut line = document::entities::Line::new();
    line.end = document::types::Vector3::new(10.0, 0.0, 0.0);
    app.tabs[i]
        .scene
        .define_block_from_owned_entities(
            vec![document::EntityType::Line(line)],
            "Widget",
            glam::DVec3::ZERO,
        )
        .unwrap();
    app.refresh_block_palette();
    let before = std::rc::Rc::clone(&app.block_dialogs.block_palette.blocks[0].preview);
    let _ = app.palette_insert(
        crate::ui::window::block_palette::Item::Current("Widget".into()),
        None,
    );
    assert_eq!(app.block_dialogs.block_palette.placing.as_deref(), Some("Widget"));
    // No rebuild: the same preview (and its drawn thumbnail) stays.
    assert!(std::rc::Rc::ptr_eq(
        &app.block_dialogs.block_palette.blocks[0].preview,
        &before
    ));
}

#[test]
fn blockpalette_drop_keeps_the_block_at_the_cursor_for_a_typed_point() {
    let mut app = fresh_app();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut line = document::entities::Line::new();
    line.end = document::types::Vector3::new(10.0, 0.0, 0.0);
    app.tabs[i]
        .scene
        .define_block_from_owned_entities(
            vec![document::EntityType::Line(line)],
            "Widget",
            glam::DVec3::ZERO,
        )
        .unwrap();
    app.refresh_block_palette();
    let inserts = |app: &OpenCADStudio| -> Vec<document::types::Vector3> {
        app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Insert(ins) if ins.block_name == "Widget" => {
                    Some(ins.insert_point)
                }
                _ => None,
            })
            .collect()
    };
    let dropped = glam::DVec3::new(500.0, 300.0, 0.0);
    // Insertion point on screen (the default): the drop leaves the block at
    // the cursor; a typed point places it there.
    assert!(app.block_dialogs.block_palette.options.insertion_point);
    let _ = app.palette_insert(
        crate::ui::window::block_palette::Item::Current("Widget".into()),
        Some(dropped),
    );
    assert!(
        inserts(&app).is_empty(),
        "the drop must not place the block yet"
    );
    assert!(app.tabs[i].active_cmd.is_some());
    // The dynamic-input boxes are there straight away (0 Tab 0 without
    // moving the mouse first).
    assert!(!app.tabs[i].dyn_fields.is_empty());
    let _ = app.feed_command(crate::command::StepInput::Point(glam::DVec3::ZERO));
    assert_eq!(inserts(&app), vec![document::types::Vector3::ZERO]);
    // Without it the block goes in where it lands.
    app.block_dialogs.block_palette.options.insertion_point = false;
    let _ = app.palette_insert(
        crate::ui::window::block_palette::Item::Current("Widget".into()),
        Some(dropped),
    );
    assert_eq!(
        inserts(&app).last().copied(),
        Some(document::types::Vector3::new(500.0, 300.0, 0.0))
    );
}

#[test]
fn blockpalette_refresh_keeps_previews_of_blocks_a_change_did_not_touch() {
    use std::rc::Rc;
    let mut app = fresh_app();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let line = |x: f64| {
        let mut line = document::entities::Line::new();
        line.end = document::types::Vector3::new(x, 0.0, 0.0);
        document::EntityType::Line(line)
    };
    let insert = |name: &str| {
        document::EntityType::Insert(Box::new(document::entities::Insert::new(
            name.to_string(),
            document::types::Vector3::ZERO,
        )))
    };
    let scene = &mut app.tabs[i].scene;
    scene.define_block_raw("Part", document::types::Vector3::ZERO, vec![line(1.0)]);
    scene.define_block_raw(
        "Holder",
        document::types::Vector3::ZERO,
        vec![insert("Part")],
    );
    scene.define_block_raw(
        "Outer",
        document::types::Vector3::ZERO,
        vec![insert("Holder")],
    );
    scene.define_block_raw("Other", document::types::Vector3::ZERO, vec![line(2.0)]);
    app.refresh_block_palette();
    let preview = |app: &crate::app::OpenCADStudio, name: &str| {
        Rc::clone(&app.block_dialogs.block_palette.current_entry(name).unwrap().preview)
    };
    // A preview is worked out once shown, and the one kept for Recent /
    // Favorites is the same, not a copy.
    let kept = |app: &crate::app::OpenCADStudio, name: &str| {
        let key = format!("|{}", name.to_ascii_uppercase());
        app.block_dialogs.block_palette
            .ref_wires
            .iter()
            .find(|(k, _)| k.ends_with(&key))
            .map(|(_, p)| Rc::clone(p))
            .expect("kept preview")
    };
    assert!(preview(&app, "Part").wires().is_none());
    app.ensure_block_previews();
    assert!(preview(&app, "Part").wires().is_some_and(|w| !w.is_empty()));
    assert!(Rc::ptr_eq(&kept(&app, "Part"), &preview(&app, "Part")));
    let before: Vec<_> = ["Part", "Holder", "Outer", "Other"]
        .iter()
        .map(|n| preview(&app, n))
        .collect();
    // Redefining Part redraws it and the blocks holding it, directly or
    // nested; Other keeps its preview.
    let fresh = !app.block_palette_stale();
    app.tabs[i]
        .scene
        .redefine_block_raw("Part", document::types::Vector3::ZERO, vec![line(5.0)])
        .unwrap();
    app.note_block_changes(fresh, ["Part"]);
    app.refresh_block_palette();
    let after: Vec<_> = ["Part", "Holder", "Outer", "Other"]
        .iter()
        .map(|n| preview(&app, n))
        .collect();
    for k in 0..3 {
        assert!(!Rc::ptr_eq(&before[k], &after[k]), "{k}");
    }
    assert!(Rc::ptr_eq(&before[3], &after[3]));
    assert!(Rc::ptr_eq(&kept(&app, "Part"), &after[0]));
    // A change made while the palette was out of date rebuilds all.
    app.note_block_changes(false, ["Part"]);
    app.refresh_block_palette();
    assert!(!Rc::ptr_eq(&preview(&app, "Other"), &after[3]));
    // Without a hint every preview is rebuilt, as before.
    let other = preview(&app, "Other");
    app.refresh_block_palette();
    assert!(!Rc::ptr_eq(&preview(&app, "Other"), &other));
    // A hint only lives for the message that made it.
    let fresh = !app.block_palette_stale();
    app.note_block_changes(fresh, ["Part"]);
    let _ = app.update(crate::app::Message::Dock(
        crate::ui::dock::DockMsg::HoverExit,
    ));
    assert_eq!(
        app.block_dialogs.block_palette.change_hint,
        crate::ui::window::block_palette::ChangeHint::Unknown
    );
}

#[test]
fn blockpalette_works_out_only_the_previews_it_shows() {
    use crate::ui::window::block_palette::{BlockPaletteMsg, ViewMode};
    let mut app = fresh_app();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    for k in 0..300 {
        let mut line = document::entities::Line::new();
        line.end = document::types::Vector3::new(1.0 + k as f64, 0.0, 0.0);
        app.tabs[i].scene.define_block_raw(
            &format!("B{k:03}"),
            document::types::Vector3::ZERO,
            vec![document::EntityType::Line(line)],
        );
    }
    app.panels_shown.show_block_palette = true;
    app.block_dialogs.block_palette.view = ViewMode::Large;
    let built = |app: &crate::app::OpenCADStudio| {
        app.block_dialogs.block_palette
            .blocks
            .iter()
            .filter(|b| b.preview.wires().is_some())
            .map(|b| b.name.clone())
            .collect::<Vec<_>>()
    };
    // Before the list reports its viewport: about a screenful.
    let _ = app.update(crate::app::Message::BlockPalette(
        BlockPaletteMsg::Scrolled {
            offset: 0.0,
            height: 0.0,
            width: 0.0,
        },
    ));
    let first = built(&app);
    assert!(first.contains(&"B000".to_string()));
    assert!(first.len() < 100, "{}", first.len());
    // Scrolled far down: those rows are worked out too, the rest not.
    let _ = app.update(crate::app::Message::BlockPalette(
        BlockPaletteMsg::Scrolled {
            offset: 5000.0,
            height: 400.0,
            width: 0.0,
        },
    ));
    let now = built(&app);
    assert!(now.len() > first.len() && now.len() < 150, "{}", now.len());
    assert!(!now.contains(&"B299".to_string()));
    // The List view shows no thumbnails and works out none.
    app.refresh_block_palette();
    app.block_dialogs.block_palette.view = ViewMode::List;
    let _ = app.update(crate::app::Message::BlockPalette(BlockPaletteMsg::Refresh));
    assert!(built(&app).is_empty());
    // Placing a block works out its preview for the drag.
    let _ = app.palette_insert(
        crate::ui::window::block_palette::Item::Current("B299".into()),
        None,
    );
    assert_eq!(built(&app), vec!["B299".to_string()]);
}

#[test]
fn block_gallery_works_out_only_the_previews_it_shows() {
    use crate::ui::window::block_palette::BlockPaletteMsg;
    let gallery = crate::modules::insert::insert_block::GALLERY_ID.to_string();
    let mut app = fresh_app();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let define = |app: &mut crate::app::OpenCADStudio, name: &str| {
        app.tabs[i].scene.define_block_raw(
            name,
            document::types::Vector3::ZERO,
            vec![document::EntityType::Line(document::entities::Line::new())],
        );
    };
    for k in 0..300 {
        define(&mut app, &format!("B{k:03}"));
    }
    let built = |app: &crate::app::OpenCADStudio| {
        app.block_dialogs.block_palette
            .blocks
            .iter()
            .filter(|b| b.preview.wires().is_some())
            .map(|b| b.name.clone())
            .collect::<Vec<_>>()
    };
    // Opening the gallery (with the palette hidden) works out its first
    // rows only.
    assert!(!app.panels_shown.show_block_palette);
    let _ = app.update(crate::app::Message::Panels(PanelsMsg::ToggleRibbonDropdown(gallery.clone())));
    let first = built(&app);
    assert!(first.contains(&"B000".to_string()));
    assert!(first.len() < 40, "{}", first.len());
    // Scrolled down: those rows are worked out too, the rest not.
    let _ = app.update(crate::app::Message::BlockPalette(
        BlockPaletteMsg::GalleryScrolled(2000.0),
    ));
    let now = built(&app);
    assert!(now.len() > first.len() && now.len() < 80, "{}", now.len());
    assert!(!now.contains(&"B299".to_string()));
    // Opened again, it starts at the top.
    let _ = app.update(crate::app::Message::Panels(PanelsMsg::ToggleRibbonDropdown(gallery.clone())));
    let _ = app.update(crate::app::Message::Panels(PanelsMsg::ToggleRibbonDropdown(gallery)));
    assert_eq!(app.block_dialogs.block_palette.gallery_offset, 0.0);
    // A block defined while it is open replaces the previews, and the
    // ones in view are worked out again.
    define(&mut app, "ZNEW");
    let _ = app.update(crate::app::Message::BlockPalette(
        BlockPaletteMsg::GalleryScrolled(0.0),
    ));
    assert!(app.block_dialogs.block_palette.current_entry("ZNEW").is_some());
    assert!(built(&app).contains(&"B000".to_string()));
}

#[test]
fn blockpalette_library_thumbnails_arrive_in_the_background() {
    use crate::ui::window::block_palette::BlockPaletteMsg;
    let dir = std::env::temp_dir().join(format!(
        "ocs_palette_thumbs_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let drawing = dir.join("part.dwg");
    std::fs::write(&drawing, b"not a drawing").unwrap();
    let mut app = fresh_app();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.update(crate::app::Message::BlockPalette(
        BlockPaletteMsg::LibrarySelect(dir.display().to_string()),
    ));
    // Listed at once, without its thumbnail: that is read in the
    // background once the message is handled.
    let entry = |app: &crate::app::OpenCADStudio| {
        app.block_dialogs.block_palette
            .library_entries
            .iter()
            .find(|e| e.path == drawing)
            .map(|e| e.thumb.is_some())
    };
    assert_eq!(entry(&app), Some(false));
    assert!(app.block_dialogs.block_palette.thumb_requests.is_empty());
    // The read thumbnail lands on its entry.
    let handle = iced::widget::image::Handle::from_rgba(1, 1, vec![0; 4]);
    let _ = app.update(crate::app::Message::BlockPalette(
        BlockPaletteMsg::Thumbnails(vec![(drawing.clone(), Some(handle))]),
    ));
    assert_eq!(entry(&app), Some(true));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn xref_dash_alias_lists_like_xref() {
    // `-XREF` asks on the command line: `?` then Enter prints the
    // reference table; `XREF ?` keeps the legacy list output for scripts.
    let mut app = fresh_app();
    let out = run_capture(&mut app, "-XREF ?");
    assert!(out.contains("Total Xref(s): 0"), "got: {out:?}");
}

#[test]
fn xref_question_mark_lists_count() {
    let mut app = fresh_app();
    let out = run_capture(&mut app, "XREF ?");
    assert!(out.contains("No external references") || out.contains("External references"));
}

#[test]
fn externalreferences_opens_palette() {
    // EXTERNALREFERENCES is the palette command; XREFMAN is not kept,
    // not even as an alias (single-token verbs take the no-suggest path,
    // so an unknown verb reports "Unknown command").
    let mut app = fresh_app();
    let out = run_capture(&mut app, "EXTERNALREFERENCES");
    assert!(!out.contains("Unknown command"), "got: {out:?}");
    let out_old = run_capture(&mut app, "XREFMAN");
    assert!(out_old.contains("Unknown command"), "got: {out_old:?}");
}

#[test]
fn externalreferences_populates_panel_table() {
    // The panel table must list whatever `XREF ?` lists: opening the
    // palette refreshes entries synchronously in the command arm.
    let mut app = fresh_app();
    add_dwg_xref(&mut app, "PLAN", "old/plan.dwg");
    let list = run_capture(&mut app, "XREF ?");
    assert!(list.contains("PLAN"), "CLI lists it, got: {list:?}");
    let _ = run_capture(&mut app, "EXTERNALREFERENCES");
    assert!(app.panels_shown.show_external_references);
    assert!(
        app.xref_ui.xref_manager.entries.iter().any(|e| e.name == "PLAN"),
        "panel table must list what XREF lists"
    );
    assert!(app.xref_ui.xref_manager.display_rows().len() >= 2);
}

#[test]
fn xref_reload_no_match_resolves_nothing() {
    let mut app = fresh_app();
    let dirty_before = app.tabs[0].dirty;
    let out = run_capture(&mut app, "XREF Reload ZZZ_NO_SUCH_REF");
    assert!(out.contains("no references match"));
    assert_eq!(app.tabs[0].dirty, dirty_before);
}

fn add_dwg_xref(app: &mut OpenCADStudio, name: &str, saved: &str) {
    let i = app.active_tab;
    let mut br = document::tables::BlockRecord::new(name);
    br.flags.is_xref = true;
    br.xref_path = saved.to_string();
    br.handle = app.tabs[i].scene.session.document.allocate_handle();
    app.tabs[i].scene.session.document.block_records.add(br).unwrap();
}

#[test]
fn xref_path_stores_verbatim() {
    let mut app = fresh_app();
    add_dwg_xref(&mut app, "PLAN", "old/plan.dwg");
    let out = run_capture(&mut app, "XREF Path PLAN new\\raw path.dwg");
    assert!(out.contains("Path set"), "got: {out:?}");
    let i = app.active_tab;
    assert_eq!(
        app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("PLAN")
            .unwrap()
            .xref_path,
        "new\\raw path.dwg"
    );
}

#[test]
fn xref_pathtype_across_drives_errors() {
    let mut app = fresh_app();
    add_dwg_xref(&mut app, "PLAN", "D:/Lib/plan.dwg");
    let i = app.active_tab;
    app.tabs[i].current_path = Some(std::path::PathBuf::from("C:/Drawings/host.dwg"));
    let out = run_capture(&mut app, "XREF Pathtype Relative PLAN");
    assert!(out.contains("across drives"), "got: {out:?}");
}

#[test]
fn xref_overlay_on_image_errors() {
    use document::objects::{ImageDefinition, ObjectType};
    let mut app = fresh_app();
    let i = app.active_tab;
    let h = app.tabs[i].scene.session.document.allocate_handle();
    let mut def = ImageDefinition::with_dimensions("img.png", 8, 8);
    def.handle = h;
    app.tabs[i]
        .scene
        .session.document
        .objects
        .insert(h, ObjectType::ImageDefinition(def));
    // Reference it so collect_entries lists it.
    let mut img = document::entities::RasterImage::new(
        "img.png",
        document::types::Vector3::ZERO,
        8.0,
        8.0,
    );
    img.definition_handle = Some(h);
    app.tabs[i]
        .scene
        .session.document
        .add_entity(document::EntityType::RasterImage(Box::new(img)))
        .unwrap();
    let out = run_capture(&mut app, "XREF Overlay img.png");
    assert!(
        out.contains("overlays apply to drawing references only"),
        "got: {out:?}"
    );
}

#[test]
fn xref_reload_image_reloads_it_no_spurious_match() {
    // Reloading an unloaded image row loads it again (#3368) and does not
    // follow with a spurious no-match error.
    use document::objects::{ImageDefinition, ObjectType};
    let mut app = fresh_app();
    let i = app.active_tab;
    let h = app.tabs[i].scene.session.document.allocate_handle();
    let mut def = ImageDefinition::with_dimensions("img.png", 8, 8);
    def.handle = h;
    app.tabs[i]
        .scene
        .session.document
        .objects
        .insert(h, ObjectType::ImageDefinition(def));
    let mut img = document::entities::RasterImage::new(
        "img.png",
        document::types::Vector3::ZERO,
        8.0,
        8.0,
    );
    img.definition_handle = Some(h);
    app.tabs[i]
        .scene
        .session.document
        .add_entity(document::EntityType::RasterImage(Box::new(img)))
        .unwrap();
    app.tabs[i].current_path = Some(std::path::PathBuf::from("C:/Drawings/host.dwg"));
    app.tabs[i].xref_unloaded.add(h.value());
    let out = run_capture(&mut app, "XREF Reload img.png");
    assert!(
        !out.contains("no references match"),
        "spurious no-match, got: {out:?}"
    );
    assert!(
        !app.tabs[i].xref_unloaded.is_unloaded(h.value()),
        "image must be loaded again"
    );
}

#[test]
fn xref_unload_reload_session_set_roundtrip() {
    let mut app = fresh_app();
    add_dwg_xref(&mut app, "PLAN", "old/plan.dwg");
    let i = app.active_tab;
    let key = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("PLAN")
        .unwrap()
        .handle
        .value();
    let out = run_capture(&mut app, "XREF Unload PLAN");
    assert!(out.contains("unloaded"), "got: {out:?}");
    assert!(
        app.tabs[i].xref_unloaded.is_unloaded(key),
        "unload must record the session set"
    );
    // Reload clears the session set even though the file is missing
    // (status report says Not found; the key leaves the set first).
    let dir = std::env::temp_dir();
    app.tabs[i].current_path = Some(dir.join("ocs_xref_host.dwg"));
    let out = run_capture(&mut app, "XREF Reload PLAN");
    assert!(!app.tabs[i].xref_unloaded.is_unloaded(key), "got: {out:?}");
}

#[test]
fn xref_detach_nested_guard_errors() {
    use document::tables::BlockRecord;
    // Host file on disk containing its own xref "INNER".
    let dir = std::env::temp_dir().join(format!(
        "ocs_xref_nested_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut host_doc = document::Document::new();
    let mut inner = BlockRecord::new("INNER");
    inner.flags.is_xref = true;
    inner.xref_path = "inner.dwg".to_string();
    host_doc.block_records.add(inner).unwrap();
    let bytes = crate::io::save_to_bytes(&host_doc, "dwg", host_doc.version).unwrap();
    std::fs::write(dir.join("host.dwg"), &bytes).unwrap();
    // App drawing references the host file; give the app a path in the
    // same dir so nested enumeration resolves.
    let mut app = fresh_app();
    let host_path = dir.join("host.dwg").to_string_lossy().into_owned();
    add_dwg_xref(&mut app, "HOST", &host_path);
    let i = app.active_tab;
    app.tabs[i].current_path = Some(dir.join("app.dwg"));
    let out = run_capture(&mut app, "XREF Detach INNER");
    assert!(out.contains("cannot detach nested"), "got: {out:?}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn xref_bind_basic_rewrites_symbols() {
    let dir = std::env::temp_dir().join(format!(
        "ocs_xref_bind_cli_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut xref_doc = document::Document::new();
    xref_doc
        .layers
        .add(document::tables::Layer::new("WALLS"))
        .unwrap();
    let mut line = document::entities::Line::new();
    line.common.layer = "WALLS".to_string();
    xref_doc
        .add_entity(document::EntityType::Line(line))
        .unwrap();
    let bytes = crate::io::save_to_bytes(&xref_doc, "dwg", xref_doc.version).unwrap();
    let xref_path = dir.join("plan.dwg");
    std::fs::write(&xref_path, &bytes).unwrap();

    let mut app = fresh_app();
    add_dwg_xref(&mut app, "PLAN", &xref_path.to_string_lossy());
    let i = app.active_tab;
    app.tabs[i].current_path = Some(dir.join("app.dwg"));
    let out = run_capture(&mut app, "XREF Bind PLAN");
    assert!(out.contains("bound \"PLAN\""), "got: {out:?}");
    let doc = &app.tabs[i].scene.session.document;
    assert!(doc.layers.get("PLAN$0$WALLS").is_some());
    let br = doc.block_records.get("PLAN").unwrap();
    assert!(!br.flags.is_xref && br.xref_path.is_empty());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn xref_bind_reports_unremapped_handles() {
    let dir = std::env::temp_dir().join(format!(
        "ocs_xref_bind_limited_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut xref_doc = document::Document::new();
    let mut line = document::entities::Line::new();
    line.common.plotstyle_flags = 0b11;
    line.common.plotstyle_handle = Some(xref_doc.allocate_handle());
    xref_doc
        .add_entity(document::EntityType::Line(line))
        .unwrap();
    let bytes = crate::io::save_to_bytes(&xref_doc, "dwg", xref_doc.version).unwrap();
    let xref_path = dir.join("plan.dwg");
    std::fs::write(&xref_path, &bytes).unwrap();

    let mut app = fresh_app();
    add_dwg_xref(&mut app, "PLAN", &xref_path.to_string_lossy());
    let i = app.active_tab;
    app.tabs[i].current_path = Some(dir.join("app.dwg"));
    let out = run_capture(&mut app, "XREF Bind PLAN");
    assert!(
        out.contains("with 1 unremapped style handles (see bind limitations)"),
        "got: {out:?}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn xref_bind_pdf_errors() {
    use document::objects::{ObjectType, UnderlayDefinition};
    let mut app = fresh_app();
    let i = app.active_tab;
    let h = app.tabs[i].scene.session.document.allocate_handle();
    let mut def = UnderlayDefinition::pdf("doc.pdf", "1");
    def.handle = h;
    app.tabs[i]
        .scene
        .session.document
        .objects
        .insert(h, ObjectType::UnderlayDefinition(def));
    app.tabs[i].current_path = Some(std::env::temp_dir().join("ocs_xref_bind_host.dwg"));
    let out = run_capture(&mut app, "XREF Bind doc.pdf");
    assert!(
        out.contains("PDF bind (vector import) is not available"),
        "got: {out:?}"
    );
}

#[test]
fn xref_bind_nested_guard_errors() {
    use document::tables::BlockRecord;
    let dir = std::env::temp_dir().join(format!(
        "ocs_xref_bind_nested_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut host_doc = document::Document::new();
    let mut inner = BlockRecord::new("INNER");
    inner.flags.is_xref = true;
    inner.xref_path = "inner.dwg".to_string();
    host_doc.block_records.add(inner).unwrap();
    let bytes = crate::io::save_to_bytes(&host_doc, "dwg", host_doc.version).unwrap();
    std::fs::write(dir.join("host.dwg"), &bytes).unwrap();
    let mut app = fresh_app();
    let host_path = dir.join("host.dwg").to_string_lossy().into_owned();
    add_dwg_xref(&mut app, "HOST", &host_path);
    let i = app.active_tab;
    app.tabs[i].current_path = Some(dir.join("app.dwg"));
    let out = run_capture(&mut app, "XREF Bind INNER");
    assert!(out.contains("cannot bind nested"), "got: {out:?}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn xattach_definition_undo_removes_definition() {
    // F3: the CommitAndExit driver begins the undo transaction (structure
    // image, delta-unsafe) BEFORE prepare_xref_block + the INSERT commit,
    // so undo after XATTACH removes the definition, not just the entity.
    // This mirrors that ordering: begin first, then prepare, then undo.
    let mut app = fresh_app();
    let i = app.active_tab;
    app.tabs[i].current_path = Some(std::path::PathBuf::from("C:/Drawings/host.dwg"));
    let base = std::path::PathBuf::from("C:/Drawings");
    let pending = app.begin_undo(i, "ENTITY", 1, false).expect("begin undo");
    let name = crate::modules::insert::xattach::prepare_xref_block(
        &mut app.tabs[i].scene,
        "C:/refs/plan.dwg",
        Some(&base),
    );
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .block_records
            .get(&name)
            .is_some(),
        "prepare must create the definition"
    );
    app.commit_undo_delta(i, pending);
    app.undo_active_tab();
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .block_records
            .get(&name)
            .is_none(),
        "undo after XATTACH must remove the definition"
    );
}

#[test]
fn xref_reload_pushes_undo() {
    // A successful merge must be undoable. Use a real source: a missing
    // file must not create an empty undo step just to satisfy this test.
    let dir = tempfile::tempdir().unwrap();
    let mut source = document::Document::new();
    let mut line = document::entities::Line::new();
    line.end = document::types::Vector3::new(10.0, 0.0, 0.0);
    source.add_entity(document::EntityType::Line(line)).unwrap();
    let bytes = crate::io::save_to_bytes(&source, "dwg", source.version).unwrap();
    std::fs::write(dir.path().join("plan.dwg"), bytes).unwrap();
    let mut app = fresh_app();
    add_dwg_xref(&mut app, "PLAN", "plan.dwg");
    let i = app.active_tab;
    app.tabs[i].current_path = Some(dir.path().join("host.dwg"));
    let block = app.tabs[i].scene.session.document.block_records.get("PLAN").unwrap().handle;
    let body_count = |app: &OpenCADStudio| app.tabs[i].scene.session.document.entities()
        .filter(|e| e.common().owner_handle == block).count();
    assert_eq!(body_count(&app), 0);
    let out = run_capture(&mut app, "XREF Reload PLAN");
    assert!(out.contains("Reloaded"), "got: {out:?}");
    assert_eq!(body_count(&app), 1, "source content must actually be merged");
    assert_eq!(
        app.tabs[i].history.pending.as_ref().map(|p| p.label.as_str()),
        Some("XREF-RELOAD"),
        "successful reload must push an undo snapshot, got: {out:?}"
    );
    app.undo_active_tab();
    assert!(app.tabs[i].history.pending.is_none());
    assert_eq!(body_count(&app), 0, "undo removes the imported source body");
    app.redo_active_tab();
    assert_eq!(body_count(&app), 1, "redo restores the imported source body");
}

#[test]
fn xref_reload_missing_source_keeps_state_without_empty_undo() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = fresh_app();
    add_dwg_xref(&mut app, "PLAN", "missing/plan.dwg");
    let i = app.active_tab;
    app.tabs[i].current_path = Some(dir.path().join("host.dwg"));
    let mut line = document::entities::Line::new();
    line.end = document::types::Vector3::new(20.0, 0.0, 0.0);
    let handle = app.tabs[i].scene.session.document.add_entity(document::EntityType::Line(line)).unwrap();
    let entity = app.tabs[i].scene.session.document.get_entity(handle).cloned();
    let undo_count = app.tabs[i].history.undo_stack.len();
    let dirty = app.tabs[i].dirty;
    let out = run_capture(&mut app, "XREF Reload PLAN");
    assert!(out.contains("Not found"), "got: {out:?}");
    assert!(app.tabs[i].history.pending.is_none(), "failed reload has no pending undo");
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_count);
    assert_eq!(app.tabs[i].scene.session.document.get_entity(handle), entity.as_ref());
    assert_eq!(app.tabs[i].scene.session.document.block_records.get("PLAN").unwrap().xref_path, "missing/plan.dwg");
    assert_eq!(app.tabs[i].dirty, dirty);
}

#[test]
fn xref_attach_with_file_starts_placement() {
    // F10: `XREF Attach <file>` threads the file into the XATTACH
    // placement command (same flow as the picker result). A missing file
    // is rejected up front, so the reference has to exist.
    let dir = std::env::temp_dir().join(format!("ocs_xref_attach_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("plan.dwg");
    std::fs::write(&file, b"fake").unwrap();
    let mut app = fresh_app();
    let out = run_capture(&mut app, &format!("XREF Attach {}", file.to_string_lossy()));
    std::fs::remove_dir_all(&dir).ok();
    assert!(
        !out.contains("ships with reference operations"),
        "dead-end text must be gone, got: {out:?}"
    );
    let i = app.active_tab;
    assert_eq!(
        app.tabs[i].active_cmd.as_ref().map(|c| c.name()),
        Some("XATTACH")
    );
}

#[test]
fn xref_attach_bare_requests_picker_without_dead_end() {
    // F10: bare `XREF Attach` launches the file picker flow (the
    // returned task); nothing starts synchronously and the Task 8/9
    // dead-end text is gone.
    let mut app = fresh_app();
    let out = run_capture(&mut app, "XREF Attach");
    assert!(
        !out.contains("ships with reference operations"),
        "dead-end text must be gone, got: {out:?}"
    );
    let i = app.active_tab;
    assert!(app.tabs[i].active_cmd.is_none());
}

#[test]
fn xref_selective_reload_touches_only_matched_baselines() {
    // F5 (targeted reload): `resolve_xrefs_for_keys` re-merges ONLY the
    // matched refs, so stat baselines refresh for the matched subset
    // alone. Unmatched rows keep their prior baseline (and their content
    // is untouched), so no false Stale can arise from this reload.
    let dir = std::env::temp_dir().join(format!(
        "ocs_xref_reload_skew_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let a_path = dir.join("plan_a.dwg");
    let b_path = dir.join("plan_b.dwg");
    std::fs::write(&a_path, b"fake-a").unwrap();
    std::fs::write(&b_path, b"fake-b").unwrap();
    let mut app = fresh_app();
    add_dwg_xref(&mut app, "PLAN-A", &a_path.to_string_lossy());
    add_dwg_xref(&mut app, "PLAN-B", &b_path.to_string_lossy());
    let i = app.active_tab;
    app.tabs[i].current_path = Some(dir.join("app.dwg"));
    let key_a = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("PLAN-A")
        .unwrap()
        .handle
        .value();
    let key_b = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("PLAN-B")
        .unwrap()
        .handle
        .value();
    let out = run_capture(&mut app, "XREF Reload PLAN-A");
    assert!(!out.contains("no references match"), "got: {out:?}");
    assert!(
        app.tabs[i].xref_stat_cache.0.contains_key(&key_a),
        "matched entry baseline refreshed, got: {out:?}"
    );
    assert!(
        !app.tabs[i].xref_stat_cache.0.contains_key(&key_b),
        "unmatched entry baseline untouched, got: {out:?}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn xref_bind_undo_restores_xref_state() {
    let dir = std::env::temp_dir().join(format!(
        "ocs_xref_bind_undo_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut xref_doc = document::Document::new();
    xref_doc
        .layers
        .add(document::tables::Layer::new("WALLS"))
        .unwrap();
    let mut line = document::entities::Line::new();
    line.common.layer = "WALLS".to_string();
    xref_doc
        .add_entity(document::EntityType::Line(line))
        .unwrap();
    let bytes = crate::io::save_to_bytes(&xref_doc, "dwg", xref_doc.version).unwrap();
    let xref_path = dir.join("plan.dwg");
    std::fs::write(&xref_path, &bytes).unwrap();
    let saved = xref_path.to_string_lossy().into_owned();

    let mut app = fresh_app();
    add_dwg_xref(&mut app, "PLAN", &saved);
    let i = app.active_tab;
    app.tabs[i].current_path = Some(dir.join("app.dwg"));
    // Resolve first so `PLAN|*` names exist pre-bind.
    let out = run_capture(&mut app, "XREF Reload PLAN");
    assert!(out.contains("Reloaded"), "got: {out:?}");
    assert!(app.tabs[i]
        .scene
        .session.document
        .layers
        .get("PLAN|WALLS")
        .is_some());
    let out = run_capture(&mut app, "XREF Bind PLAN");
    assert!(out.contains("bound \"PLAN\""), "got: {out:?}");
    assert!(app.tabs[i]
        .scene
        .session.document
        .layers
        .get("PLAN$0$WALLS")
        .is_some());

    app.undo_active_tab();
    let doc = &app.tabs[i].scene.session.document;
    let br = doc.block_records.get("PLAN").unwrap();
    assert!(br.flags.is_xref, "undo must restore the xref flag");
    assert_eq!(br.xref_path, saved, "undo must restore the xref path");
    assert!(
        doc.layers.get("PLAN|WALLS").is_some(),
        "undo must restore `|` names"
    );
    assert!(
        !doc.layers.names().any(|n| n.contains("PLAN$0")),
        "undo must drop the bound names"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn blockpalette_refreshes_when_switching_to_same_named_block_in_another_tab() {
    let mut app = fresh_app();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut line = document::entities::Line::new();
    line.end = document::types::Vector3::new(10.0, 0.0, 0.0);
    app.tabs[i]
        .scene
        .define_block_from_owned_entities(
            vec![document::EntityType::Line(line)],
            "Widget",
            glam::DVec3::ZERO,
        )
        .unwrap();
    app.panels_shown.show_block_palette = true;
    app.refresh_block_palette();
    let first_tab_id = app.tabs[i].id;

    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let other = app.tabs.len() - 1;
    let mut line = document::entities::Line::new();
    line.end = document::types::Vector3::new(50.0, 0.0, 0.0);
    app.tabs[other]
        .scene
        .define_block_from_owned_entities(
            vec![document::EntityType::Line(line)],
            "Widget",
            glam::DVec3::ZERO,
        )
        .unwrap();
    app.active_tab = other;
    app.refresh_block_palette_if_stale();

    assert_ne!(app.tabs[other].id, first_tab_id);
    assert_eq!(app.block_dialogs.block_palette.source_tab_id, Some(app.tabs[other].id));
    assert_eq!(
        app.block_dialogs.block_palette.source_block_epoch,
        app.tabs[other].scene.epochs.block_epoch
    );
}
