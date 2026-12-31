//! Headless interaction coverage for the cell editor.
use super::{ArrowKey, Message, OpenCADStudio};
use document::entities::Table;
use document::types::Vector3;
use document::{EntityType, Handle};
use glam::DVec3;
use crate::ui::window::shortcuts::ShortcutMsg;
use crate::ui::messages::MTextMsg;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::SnapMsg;
use crate::ui::messages::TableMsg;
use crate::ui::messages::TabMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::HistoryMsg;
use crate::ui::messages::ViewCubeMsg;
use crate::ui::messages::SelectionEditMsg;

pub(super) fn fixture(raw: &str) -> (OpenCADStudio, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let mut table = Table::new(Vector3::ZERO, 3, 4);
    for col in &mut table.columns {
        col.width = 20.0;
    }
    for row in &mut table.rows {
        row.height = 10.0;
    }
    table.cell_mut(0, 0).unwrap().set_text(raw);
    table.cell_mut(0, 1).unwrap().set_text("neighbour");
    let i = app.active_tab;
    let handle = app.tabs[i]
        .scene
        .add_entity(EntityType::Table(Box::new(table)));
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    (app, handle)
}

fn start(app: &mut OpenCADStudio, handle: Handle) {
    let _ = app.dispatch_command("TABLEDIT");
    let _ = app.feed_command(crate::command::StepInput::Point(DVec3::new(
        10.0, -5.0, 0.0,
    )));
    assert_eq!(
        app.table_edit_ui.table_cell_editor.as_ref().map(|c| c.handle),
        Some(handle),
        "a visible editor must own the picked cell"
    );
}

fn source(app: &OpenCADStudio, handle: Handle) -> String {
    let Some(EntityType::Table(table)) = app.tabs[app.active_tab].scene.session.document.get_entity(handle)
    else {
        panic!("table")
    };
    table.cell(0, 0).unwrap().contents[0].value.text.clone()
}

/// The code of the formula field in cell A1, if the cell holds one.
fn formula_code(app: &OpenCADStudio, handle: Handle) -> Option<String> {
    use document::objects::ObjectType;
    let document = &app.tabs[app.active_tab].scene.session.document;
    let Some(EntityType::Table(table)) = document.get_entity(handle) else {
        panic!("table")
    };
    let container = table.cell(0, 0)?.contents.first()?.field_handle?;
    let Some(ObjectType::Field(container)) = document.objects.get(&container) else {
        return None;
    };
    let [child] = container.child_fields.as_slice() else {
        return None;
    };
    match document.objects.get(child) {
        Some(ObjectType::Field(child)) if child.evaluator_id == "AcExpr" => {
            Some(child.code.clone())
        }
        _ => None,
    }
}

fn entities(app: &OpenCADStudio) -> Vec<EntityType> {
    app.tabs[app.active_tab]
        .scene
        .session.document
        .entities()
        .cloned()
        .collect()
}

#[test]
fn opens_with_source_caret_style_and_highlight_without_document_mutation() {
    let (mut app, handle) = fixture("=SUM(A1:D1)");
    let before = entities(&app);
    let objects = app.tabs[app.active_tab].scene.session.document.objects.clone();
    app.tabs[app.active_tab].dirty = false;
    start(&mut app, handle);
    let ed = app.mtext_editor.as_ref().unwrap();
    assert_eq!(ed.content.text(), "=SUM(A1:D1)");
    assert_eq!(ed.caret, "=SUM(A1:D1)".chars().count());
    let cell = app.table_edit_ui.table_cell_editor.as_ref().unwrap();
    assert_eq!(ed.height_value(), cell.picture.text.height);
    assert_eq!(ed.style, cell.picture.text.style);
    assert_eq!(
        app.tabs[app.active_tab].scene.session.selection_set.table_cells.unwrap().anchor,
        (0, 0)
    );
    let canvas = app.table_cell_canvas().expect("projected cell");
    let center = iced::Point::new(
        (canvas.corners[0].x + canvas.corners[2].x) * 0.5,
        (canvas.corners[0].y + canvas.corners[2].y) * 0.5,
    );
    assert!(canvas.contains(center));
    let (x, y) = canvas.unproject(canvas.project(1.25, -0.75));
    assert!((x - 1.25).abs() < 1e-4 && (y + 0.75).abs() < 1e-4);
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("x".into())));
    assert_eq!(entities(&app), before, "typing changed the document");
    assert_eq!(app.tabs[app.active_tab].scene.session.document.objects, objects);
    assert!(!app.tabs[app.active_tab].dirty);
    let _ = app.run_action("CANCEL");
    assert!(app.table_edit_ui.table_cell_editor.is_none());
    assert!(app.mtext_editor.is_none());
    assert_eq!(entities(&app), before);
    assert!(app.tabs[app.active_tab].scene.previews.preview_wires.is_empty());
}

#[test]
fn formula_character_edit_outside_commit_and_drawing_undo() {
    let (mut app, handle) = fixture("=SUM(A1:D1)");
    start(&mut app, handle);
    let _ = app.update(Message::ArrowKeyPressed {
        direction: ArrowKey::Left,
        shortcut: "LEFT".into(),
        extend_selection: false,
    });
    let _ = app.update(Message::CommandLine(CommandLineMsg::Backspace));
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("2".into())));
    assert_eq!(
        app.mtext_editor.as_ref().unwrap().content.text(),
        "=SUM(A1:D2)"
    );
    assert_eq!(source(&app, handle), "=SUM(A1:D1)");
    let _ = app.update(Message::Table(TableMsg::EditorClick(iced::Point::new(
        -1000.0, -1000.0,
    ))));
    assert_eq!(
        formula_code(&app, handle).as_deref(),
        Some(r"\AcExpr (SUM(A1:D2))")
    );
    assert!(app.table_edit_ui.table_cell_editor.is_none());
    assert!(app.mtext_editor.is_none());
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(source(&app, handle), "=SUM(A1:D1)");
    let _ = app.dispatch_command("LINE");
    assert_eq!(
        app.tabs[app.active_tab].active_cmd.as_ref().unwrap().name(),
        "LINE"
    );
}

#[test]
fn empty_cell_commit_and_escape_have_different_effects() {
    let (mut app, handle) = fixture("keep");
    start(&mut app, handle);
    app.mtext_select_all();
    let _ = app.update(Message::SelectionEdit(SelectionEditMsg::DeleteSelected));
    assert_eq!(app.mtext_editor.as_ref().unwrap().content.text(), "");
    assert!(app.commit_table_cell_editor());
    assert_eq!(source(&app, handle), "");
    start(&mut app, handle);
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("discard".into())));
    let _ = app.update(Message::MText(MTextMsg::Cancel));
    assert_eq!(source(&app, handle), "");
}

#[test]
fn alt_enter_breaks_the_line_in_the_cell_and_enter_still_moves_down() {
    let (mut app, handle) = fixture("a");
    start(&mut app, handle);
    app.mtext_select_all();
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("a".into())));
    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ALT+ENTER".into())));
    let cell = app.table_edit_ui.table_cell_editor.as_ref().expect("Alt+Enter keeps the cell editor open");
    assert_eq!((cell.row, cell.column), (0, 0), "Alt+Enter must not leave the cell");
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("b".into())));
    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("SHIFT+ENTER".into())));
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("c".into())));
    assert_eq!(app.mtext_editor.as_ref().unwrap().content.text(), r"a\Pb\Pc");
    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ENTER".into())));
    assert_eq!(source(&app, handle), r"a\Pb\Pc");
    let cell = app.table_edit_ui.table_cell_editor.as_ref().unwrap();
    assert_eq!((cell.row, cell.column), (1, 0), "plain Enter still moves down");
}

/// A new line opened under a middle aligned text moves the text up; the caret
/// stands below it, not through it.
#[test]
fn the_caret_of_a_new_line_stands_clear_of_the_text_above() {
    let (mut app, handle) = fixture("PUMP");
    let i = app.active_tab;
    if let Some(EntityType::Table(table)) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
        let style = table.cell_mut(0, 0).unwrap().style.get_or_insert_with(Default::default);
        style.alignment = 5;
        style.property_flags.insert(document::entities::table::CellStylePropertyFlags::ALIGNMENT);
    }
    start(&mut app, handle);
    let ink = |app: &OpenCADStudio| {
        app.mtext_editor
            .as_ref()
            .unwrap()
            .preview_wires
            .iter()
            .flat_map(|wire| wire.points.iter())
            .filter(|p| p[1].is_finite())
            .fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])))
    };
    let before = ink(&app);
    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ALT+ENTER".into())));
    let after = ink(&app);
    let editor = app.mtext_editor.as_ref().unwrap();
    let caret = editor.glyph_boxes.iter().find(|b| b.vis == editor.caret).expect("a caret place");
    assert!(after.0 > before.0, "the text makes room: {before:?} -> {after:?}");
    assert!(
        caret.ymax <= after.0 + 1e-4,
        "caret {}..{} runs into the text {after:?}",
        caret.ymin,
        caret.ymax
    );
}

/// A text taller than its cell is typed from the cell's top edge down, in a
/// box that grows with it; the table itself waits for the end of the edit.
#[test]
fn the_typing_box_grows_down_from_the_top_of_the_cell() {
    for (alignment, flow_up, typed) in
        [(5, false, "WORD\n"), (2, false, "WORD\n"), (8, false, "WORD\n"), (5, true, "WORD\n")]
    {
        let what = format!("alignment {alignment}, flow up {flow_up}");
        let (mut app, handle) = fixture("PUMP");
        let i = app.active_tab;
        if let Some(EntityType::Table(table)) =
            app.tabs[i].scene.session.document.get_entity_mut(handle)
        {
            let style = table.cell_mut(0, 0).unwrap().style.get_or_insert_with(Default::default);
            style.alignment = alignment;
            style
                .property_flags
                .insert(document::entities::table::CellStylePropertyFlags::ALIGNMENT);
            if flow_up {
                let legacy = table.legacy_style_override.get_or_insert_with(Default::default);
                legacy.flags |= 0x0004;
                legacy.flow_direction = Some(1);
            }
        }
        assert!(app.open_table_cell_editor(handle, 0, 0), "{what}");
        let frame = |app: &OpenCADStudio| {
            let canvas = app.table_cell_canvas().expect("a cell frame");
            let ys = canvas.corners.map(|p| p.y);
            let ink = app.mtext_editor.as_ref().unwrap().glyph_boxes.iter().fold(
                (f32::MAX, f32::MIN),
                |(top, bottom), b| {
                    let a = canvas.project(b.xmin, b.ymax).y;
                    let z = canvas.project(b.xmin, b.ymin).y;
                    (top.min(a), bottom.max(z))
                },
            );
            let top = ys.into_iter().fold(f32::MAX, f32::min);
            let bottom = ys.into_iter().fold(f32::MIN, f32::max);
            (top, bottom, ink, canvas)
        };
        let (top, bottom, ink, _) = frame(&app);
        assert!(ink.0 >= top && ink.1 <= bottom, "{what}: the short text fits its cell");
        let before = source(&app, handle);

        app.mtext_type(&typed.repeat(60));
        let (grown_top, grown_bottom, ink, canvas) = frame(&app);
        assert!((grown_top - top).abs() < 0.01, "{what}: the top edge moved");
        assert!(grown_bottom > bottom + 1.0, "{what}: the box did not grow");
        assert!(
            ink.0 > grown_top && ink.1 < grown_bottom,
            "{what}: text {ink:?} leaves the box {grown_top}..{grown_bottom}"
        );
        let (above, below) = (ink.0 - grown_top, grown_bottom - ink.1);
        assert!((above - below).abs() < 0.05, "{what}: margins {above} and {below}");
        // A click in the part below the cell belongs to the text.
        let x = (canvas.corners[0].x + canvas.corners[1].x) * 0.5;
        assert!(canvas.contains(iced::Point::new(x, (bottom + grown_bottom) * 0.5)), "{what}");
        assert!(canvas.fill.is_some_and(|fill| fill.a == 1.0), "{what}: the box is see-through");
        assert_eq!(source(&app, handle), before, "{what}: the table changed while typing");
    }
}

#[test]
fn tab_enter_and_arrows_move_the_editor_and_highlight() {
    let (mut app, handle) = fixture("first");
    start(&mut app, handle);
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("!".into())));
    let _ = app.update(Message::CommandLine(CommandLineMsg::DynTabNext));
    assert_eq!(source(&app, handle), "first!");
    let cell = app.table_edit_ui.table_cell_editor.as_ref().unwrap();
    assert_eq!((cell.row, cell.column), (0, 1));
    assert_eq!(
        app.mtext_editor.as_ref().unwrap().content.text(),
        "neighbour"
    );
    let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
    let cell = app.table_edit_ui.table_cell_editor.as_ref().unwrap();
    assert_eq!((cell.row, cell.column), (1, 1));
    let _ = app.update(Message::ArrowKeyPressed {
        direction: ArrowKey::Up,
        shortcut: "UP".into(),
        extend_selection: false,
    });
    assert_eq!(
        app.tabs[app.active_tab].scene.session.selection_set.table_cells.unwrap().anchor,
        (0, 1)
    );
    let _ = app.update(Message::CommandLine(CommandLineMsg::DynTabPrev));
    assert_eq!(
        app.tabs[app.active_tab].scene.session.selection_set.table_cells.unwrap().anchor,
        (0, 0)
    );
}

#[test]
fn find_inserts_a_native_cell_field_and_editor_undo_is_local() {
    use crate::ui::window::field_dialog::{FieldDialogMsg, CATEGORIES};
    let (mut app, handle) = fixture("prefix ");
    app.tabs[app.active_tab]
        .scene
        .session.document
        .summary_info
        .custom_properties = vec![("Job No".into(), "42".into())];
    start(&mut app, handle);
    let before = source(&app, handle);
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("x".into())));
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(app.mtext_editor.as_ref().unwrap().content.text(), before);
    assert_eq!(source(&app, handle), before);
    let _ = app.run_action("FIND");
    assert!(
        app.field_dialogs.field_dialog.is_some(),
        "FIND must insert a field while editing"
    );
    let category = CATEGORIES
        .iter()
        .position(|(name, _)| *name == "Document")
        .unwrap();
    let _ = app.on_field_dialog(FieldDialogMsg::Category(category));
    let pick = app
        .field_dialogs.field_dialog
        .as_ref()
        .unwrap()
        .entries()
        .into_iter()
        .find(|e| e.0 == "Job No")
        .unwrap();
    let _ = app.on_field_dialog(pick.2);
    let _ = app.on_field_dialog(FieldDialogMsg::Ok);
    assert_eq!(
        app.mtext_editor.as_ref().unwrap().content.text(),
        "prefix 42"
    );
    assert!(app.commit_table_cell_editor());
    let Some(EntityType::Table(table)) = app.tabs[app.active_tab].scene.session.document.get_entity(handle)
    else {
        panic!("table")
    };
    assert!(table.cell(0, 0).unwrap().contents[0].field_handle.is_some());
    start(&mut app, handle);
    app.mtext_type(" suffix");
    assert!(app.commit_table_cell_editor());
    let Some(EntityType::Table(table)) = app.tabs[app.active_tab].scene.session.document.get_entity(handle)
    else {
        panic!("table")
    };
    assert!(
        table.cell(0, 0).unwrap().contents[0].field_handle.is_some(),
        "editing around a field detached it"
    );
    assert_eq!(table.cell_text(0, 0), Some("prefix 42 suffix"));
    let task = app.run_action("FIND");
    use iced::futures::StreamExt;
    if let Some(mut stream) = iced_runtime::task::into_stream(task) {
        while let Some(action) = iced::futures::executor::block_on(stream.next()) {
            if let iced_runtime::Action::Output(message) = action {
                let _ = app.update(message);
            }
        }
    }
    assert_eq!(app.active_modal, Some(super::ModalKind::FindReplace));
}

#[test]
fn cursor_motion_with_nearest_snap_never_runs_snapping_during_editing() {
    let (mut app, handle) = fixture("typing");
    app.snapper.snap_enabled = true;
    app.snapper.enabled.insert(crate::snap::SnapType::Nearest);
    start(&mut app, handle);
    let epoch = app.tabs[app.active_tab].scene.epochs.geometry_epoch;
    for p in [
        iced::Point::new(400.0, 300.0),
        iced::Point::new(410.0, 320.0),
    ] {
        let _ = app.update(Message::Viewport(ViewportMsg::Move(p)));
        let _ = app.update(Message::Snap(SnapMsg::DwellTick));
        assert!(app.tabs[app.active_tab].snap_result.is_none());
        assert!(app.snap_ui.snap_dwell.is_none());
    }
    assert_eq!(app.tabs[app.active_tab].scene.epochs.geometry_epoch, epoch);
    assert_eq!(source(&app, handle), "typing");
}

#[test]
fn scripted_table_edit_keeps_the_free_text_command_path() {
    let (mut app, handle) = fixture("before");
    let _ = app.run_command_line("TABLEDIT 10,-5 after");
    assert!(app.table_edit_ui.table_cell_editor.is_none());
    assert_eq!(source(&app, handle), "after");
    let _ = app.dispatch_command("-TABLEDIT");
    let _ = app.feed_command(crate::command::StepInput::Point(DVec3::new(
        10.0, -5.0, 0.0,
    )));
    assert!(app.tabs[app.active_tab]
        .active_cmd
        .as_ref()
        .unwrap()
        .host_display().and_then(|c| c.table_cell())
        .is_some());
    assert!(app.mtext_editor.is_none());
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    let _ = app.begin_table_cell_edit(app.active_tab, handle, DVec3::new(10.0, -5.0, 0.0));
    assert!(
        app.table_edit_ui.table_cell_editor.is_some(),
        "a cancelled command-line edit must not change double-click editing"
    );
}

#[test]
fn double_click_entry_preserves_authored_text_geometry() {
    let (mut app, handle) = fixture("authored");
    let i = app.active_tab;
    let Some(EntityType::Table(table)) = app.tabs[i].scene.session.document.get_entity(handle) else {
        panic!("table")
    };
    let picture =
        crate::entities::table::cell_picture(&app.tabs[i].scene.session.document, table, 0, 0).unwrap();
    let member = picture.members[0];
    if let Some(EntityType::MText(text)) = app.tabs[i].scene.session.document.get_entity_mut(member) {
        text.height = 2.25;
        text.rotation = 0.3;
        text.rectangle_width = 13.5;
    }
    let before = entities(&app);
    let result = app.begin_table_cell_edit(i, handle, DVec3::new(10.0, -5.0, 0.0));
    assert_eq!(
        result,
        crate::modules::annotate::table_cmd::TableCellEditStart::Started
    );
    let ed = app.mtext_editor.as_ref().expect("in-place text surface");
    assert_eq!(ed.height_value(), 2.25);
    assert!((ed.rotation_input_value().unwrap() - 0.3).abs() < 1e-8);
    assert_eq!(ed.rect_width, 13.5);
    app.mtext_cancel();
    assert_eq!(entities(&app), before);
}

#[test]
fn pictureless_table_preview_and_cancel_never_create_document_entities() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let mut table = Table::new(Vector3::ZERO, 1, 1);
    table.columns[0].width = 20.0;
    table.rows[0].height = 10.0;
    table.cell_mut(0, 0).unwrap().set_text("source");
    let i = app.active_tab;
    let handle = app.tabs[i]
        .scene
        .session.document
        .add_entity(EntityType::Table(Box::new(table)))
        .unwrap();
    let before = entities(&app);
    start(&mut app, handle);
    assert_eq!(entities(&app), before);
    app.mtext_type("draft");
    app.mtext_cancel();
    assert_eq!(entities(&app), before);
}

#[test]
fn tab_skips_merged_followers_and_locks_then_extends_the_last_row() {
    use document::entities::table::{CellRange, CellStateFlags};
    let (mut app, handle) = fixture("merged");
    let i = app.active_tab;
    if let Some(EntityType::Table(table)) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
        table.merged_ranges.push(CellRange::new(0, 0, 0, 1));
        table
            .cell_mut(0, 2)
            .unwrap()
            .state
            .insert(CellStateFlags::CONTENT_LOCKED);
        table.block_record_handle = None;
    }
    app.tabs[i]
        .scene
        .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
    start(&mut app, handle);
    let _ = app.update(Message::CommandLine(CommandLineMsg::DynTabNext));
    assert_eq!(app.tabs[i].scene.session.selection_set.table_cells.unwrap().anchor, (0, 3));
    assert!(app.open_table_cell_editor(handle, 2, 3));
    let _ = app.update(Message::CommandLine(CommandLineMsg::DynTabNext));
    let Some(EntityType::Table(table)) = app.tabs[i].scene.session.document.get_entity(handle) else {
        panic!("table")
    };
    assert_eq!(table.row_count(), 4);
    assert_eq!(app.tabs[i].scene.session.selection_set.table_cells.unwrap().anchor, (3, 0));
    assert_eq!(app.mtext_editor.as_ref().unwrap().content.text(), "");
}

#[test]
fn a_value_type_question_returns_to_the_cell_or_commits_and_moves() {
    use crate::ui::window::table_cell_dialog::TableCellDialogMsg as M;
    use document::entities::table::{CellStyle, CellStylePropertyFlags as P};
    let (mut app, handle) = fixture("12");
    let i = app.active_tab;
    if let Some(EntityType::Table(table)) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
        let mut style = CellStyle::default();
        style.property_flags.insert(P::DATA_TYPE);
        style.value_data_type = 2;
        table.cell_mut(0, 0).unwrap().style = Some(style);
    }
    start(&mut app, handle);
    app.mtext_select_all();
    app.mtext_type("word");
    let _ = app.update(Message::CommandLine(CommandLineMsg::DynTabNext));
    assert_eq!(app.active_modal, Some(super::ModalKind::TableCellEntry));
    assert_eq!(source(&app, handle), "12");
    let _ = app.update(Message::TableCellDialog(M::EntryValue));
    assert!(app.table_edit_ui.table_cell_editor.is_some());
    let _ = app.update(Message::CommandLine(CommandLineMsg::DynTabNext));
    let _ = app.update(Message::TableCellDialog(M::EntryType));
    assert_eq!(source(&app, handle), "word");
    assert_eq!(app.tabs[i].scene.session.selection_set.table_cells.unwrap().anchor, (0, 1));
}

#[test]
fn field_object_pick_suspends_the_surface_and_returns_to_the_same_draft() {
    use crate::ui::window::field_dialog::{FieldDialogMsg, FieldTarget};
    let (mut app, handle) = fixture("draft");
    let i = app.active_tab;
    let line =
        app.tabs[i]
            .scene
            .add_entity(EntityType::Line(document::entities::Line::from_points(
                Vector3::new(100.0, 100.0, 0.0),
                Vector3::new(120.0, 100.0, 0.0),
            )));
    start(&mut app, handle);
    app.mtext_type("!");
    let _ = app.run_action("FIND");
    let _ = app.on_field_dialog(FieldDialogMsg::SelectObject);
    assert!(app.tabs[i].active_cmd.is_some());
    assert!(
        app.table_cell_canvas().is_none(),
        "the cell surface must yield to the field pick"
    );
    let _ = app.feed_command(crate::command::StepInput::EntityPick(
        line,
        DVec3::new(110.0, 100.0, 0.0),
    ));
    assert!(
        app.table_edit_ui.table_cell_editor.is_some(),
        "the field callback committed the cell prematurely"
    );
    assert_eq!(app.mtext_editor.as_ref().unwrap().content.text(), "draft!");
    assert_eq!(source(&app, handle), "draft");
    assert_eq!(
        app.field_dialogs.field_dialog.as_ref().unwrap().target,
        FieldTarget::EditorInsert
    );
    app.close_field_dialog();
    assert!(app.table_cell_canvas().is_some());
    app.mtext_cancel();
    assert_eq!(source(&app, handle), "draft");
}

#[test]
fn cursor_hover_keeps_the_draft_open_and_an_outside_viewport_click_commits() {
    let (mut app, handle) = fixture("draft");
    start(&mut app, handle);
    app.mtext_type("!");
    let _ = app.update(Message::ViewCube(ViewCubeMsg::CursorMoved(iced::Point::new(2.0, 2.0), None)));
    assert!(
        app.table_edit_ui.table_cell_editor.is_some(),
        "hover must not commit a draft"
    );
    assert_eq!(source(&app, handle), "draft");
    let _ = app.update(Message::Viewport(ViewportMsg::Click(None)));
    assert!(app.table_edit_ui.table_cell_editor.is_none());
    assert_eq!(source(&app, handle), "draft!");
}

#[test]
fn a_field_in_one_cell_leaves_the_other_cells_editable() {
    use crate::ui::window::field_dialog::{FieldDialogMsg, CATEGORIES};
    let (mut app, handle) = fixture("prefix ");
    let i = app.active_tab;
    app.tabs[i].scene.session.document.summary_info.custom_properties =
        vec![("Job No".into(), "42".into())];
    start(&mut app, handle);
    let _ = app.run_action("FIND");
    let category = CATEGORIES
        .iter()
        .position(|(name, _)| *name == "Document")
        .unwrap();
    let _ = app.on_field_dialog(FieldDialogMsg::Category(category));
    let pick = app
        .field_dialogs.field_dialog
        .as_ref()
        .unwrap()
        .entries()
        .into_iter()
        .find(|e| e.0 == "Job No")
        .unwrap();
    let _ = app.on_field_dialog(pick.2);
    let _ = app.on_field_dialog(FieldDialogMsg::Ok);
    assert!(app.commit_table_cell_editor());
    let _ = app.dispatch_command("TABLEDIT");
    let _ = app.feed_command(crate::command::StepInput::Point(DVec3::new(
        30.0, -15.0, 0.0,
    )));
    let cell = app.table_edit_ui.table_cell_editor.as_ref().map(|c| (c.row, c.column));
    assert_eq!(cell, Some((1, 1)), "the plain cell B2 must be open");
    app.mtext_type("typed");
    assert_eq!(
        app.mtext_editor.as_ref().unwrap().content.text(),
        "typed",
        "a field in A1 must not lock the plain cell B2"
    );
    assert!(app.commit_table_cell_editor());
    let Some(EntityType::Table(table)) = app.tabs[i].scene.session.document.get_entity(handle) else {
        panic!("table")
    };
    assert_eq!(table.cell_text(1, 1), Some("typed"));
}

/// A table filled the way a user fills one: plain text, numbers, two
/// formulas, an empty cell, a long text that wraps, and a field. The field
/// goes in last, so typing the other cells never meets a field elsewhere
/// in the table.
fn table_of_every_kind() -> (OpenCADStudio, Handle) {
    use crate::ui::window::field_dialog::{FieldDialogMsg, CATEGORIES};
    let (mut app, handle) = fixture("10");
    let i = app.active_tab;
    app.tabs[i].scene.session.document.summary_info.custom_properties =
        vec![("Job No".into(), "42".into())];
    let open = |app: &mut OpenCADStudio, row: usize, column: usize| {
        let _ = app.dispatch_command("TABLEDIT");
        let _ = app.feed_command(crate::command::StepInput::Point(DVec3::new(
            20.0 * column as f64 + 10.0,
            -(10.0 * row as f64 + 5.0),
            0.0,
        )));
        assert_eq!(
            app.table_edit_ui.table_cell_editor
                .as_ref()
                .map(|c| (c.handle, c.row, c.column)),
            Some((handle, row, column)),
            "the editor opens cell ({row}, {column})"
        );
    };
    let typed: [(usize, usize, String); 5] = [
        (0, 2, "20".into()),
        (1, 0, "=A1+C1".into()),
        (1, 1, "=SUM(A1:C1)".into()),
        (1, 3, "plain text".into()),
        (2, 0, "wrap ".repeat(40).trim_end().to_string()),
    ];
    for (row, column, text) in &typed {
        open(&mut app, *row, *column);
        app.mtext_select_all();
        app.mtext_type(text);
        assert!(app.commit_table_cell_editor());
    }
    open(&mut app, 0, 3);
    let _ = app.run_action("FIND");
    let category = CATEGORIES
        .iter()
        .position(|(name, _)| *name == "Document")
        .unwrap();
    let _ = app.on_field_dialog(FieldDialogMsg::Category(category));
    let pick = app
        .field_dialogs.field_dialog
        .as_ref()
        .unwrap()
        .entries()
        .into_iter()
        .find(|e| e.0 == "Job No")
        .unwrap();
    let _ = app.on_field_dialog(pick.2);
    let _ = app.on_field_dialog(FieldDialogMsg::Ok);
    assert!(app.commit_table_cell_editor());
    (app, handle)
}

fn table_in(document: &document::Document, handle: Handle) -> &Table {
    match document.get_entity(handle) {
        Some(EntityType::Table(table)) => table,
        _ => panic!("table {handle:?}"),
    }
}

/// The glyphs the scene really draws for a table (its picture block when it
/// has one, else its cells): each text vertex's place relative to the table's
/// insertion point and its atlas spot (which glyph), sorted.
fn drawn_glyphs(document: &document::Document, table: &Table) -> Vec<[f64; 4]> {
    let origin = table.insertion_point;
    let none = std::collections::HashSet::default();
    let mut glyphs: Vec<[f64; 4]> = crate::scene::tessellate_entity(
        document,
        &none,
        None,
        [0.0, 0.0, 0.0, 1.0],
        1.0,
        None,
        &EntityType::Table(Box::new(table.clone())),
        None,
        None,
        None,
        None,
        &none,
        Default::default(),
    )
    .iter()
    .flat_map(|wire| wire.text_verts.iter())
    .map(|v| {
        let at = |k: usize| f64::from(v.pos[k]) + f64::from(v.pos_low[k]);
        [
            at(0) - origin.x,
            at(1) - origin.y,
            f64::from(v.uv[0]),
            f64::from(v.uv[1]),
        ]
    })
    .collect();
    glyphs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    glyphs
}

/// The MTEXTs of a table's picture block (what a file stores and other
/// programs show): text, wrap width, height and place in the table (the
/// block is drawn at the table's insertion point, so it holds table-local
/// coordinates).
fn picture_texts(document: &document::Document, table: &Table) -> Option<Vec<String>> {
    let record = table
        .block_record_handle
        .and_then(|h| document.block_records.iter().find(|r| r.handle == h))
        .or_else(|| document.block_records.get(&table.block_name))?;
    let mut texts: Vec<String> = record
        .entity_handles
        .iter()
        .filter_map(|h| match document.get_entity(*h) {
            Some(EntityType::MText(text)) => Some(format!(
                "{:?} w{:.4} h{:.4} at ({:.4}, {:.4})",
                text.value,
                text.rectangle_width,
                text.height,
                text.insertion_point.x,
                text.insertion_point.y
            )),
            _ => None,
        })
        .collect();
    texts.sort();
    Some(texts)
}

/// Every way a copy differs from its source.
fn copy_mismatches(
    source_doc: &document::Document,
    source: Handle,
    copy_doc: &document::Document,
    copy: Handle,
    same_drawing: bool,
) -> Vec<String> {
    use crate::entities::table::shown_cell_text;
    let (a, b) = (table_in(source_doc, source), table_in(copy_doc, copy));
    let mut out = Vec::new();
    if a.rows.len() != b.rows.len() || a.columns.len() != b.columns.len() {
        out.push(format!(
            "size {}x{} became {}x{}",
            a.rows.len(),
            a.columns.len(),
            b.rows.len(),
            b.columns.len()
        ));
        return out;
    }
    for (r, (ra, rb)) in a.rows.iter().zip(&b.rows).enumerate() {
        if (ra.height - rb.height).abs() > 1e-6 {
            out.push(format!(
                "row {} height {} became {}",
                r + 1,
                ra.height,
                rb.height
            ));
        }
    }
    for (c, (ca, cb)) in a.columns.iter().zip(&b.columns).enumerate() {
        if (ca.width - cb.width).abs() > 1e-6 {
            out.push(format!("column {c} width {} became {}", ca.width, cb.width));
        }
    }
    for r in 0..a.rows.len() {
        for c in 0..a.columns.len() {
            let name = format!("{}{}", crate::entities::table::column_label(c), r + 1);
            let (shown_a, shown_b) = (
                shown_cell_text(source_doc, a, r, c),
                shown_cell_text(copy_doc, b, r, c),
            );
            if shown_a != shown_b {
                out.push(format!("{name} shows {shown_b:?}, the source {shown_a:?}"));
            }
            let (Some(cell_a), Some(cell_b)) = (a.cell(r, c), b.cell(r, c)) else {
                continue;
            };
            if cell_a.contents.len() != cell_b.contents.len() {
                out.push(format!(
                    "{name} has {} contents, the source {}",
                    cell_b.contents.len(),
                    cell_a.contents.len()
                ));
                continue;
            }
            for (ka, kb) in cell_a.contents.iter().zip(&cell_b.contents) {
                if ka.value.text != kb.value.text {
                    out.push(format!(
                        "{name} stores {:?}, the source {:?}",
                        kb.value.text, ka.value.text
                    ));
                }
                match (ka.field_handle, kb.field_handle) {
                    (Some(_), None) => out.push(format!("{name} lost its field")),
                    (None, Some(_)) => out.push(format!("{name} gained a field")),
                    (Some(fa), Some(fb)) => {
                        if same_drawing && fa == fb {
                            out.push(format!("{name} shares the source's FIELD {fa:?}"));
                        }
                        if !matches!(
                            copy_doc.objects.get(&fb),
                            Some(document::objects::ObjectType::Field(_))
                        ) {
                            out.push(format!("{name}: its FIELD {fb:?} is not in the drawing"));
                        }
                        if !b.field_handles.contains(&fb) {
                            out.push(format!("{name}: the copy does not list its FIELD {fb:?}"));
                        }
                    }
                    (None, None) => {}
                }
            }
        }
    }
    if same_drawing {
        for shared in b
            .field_handles
            .iter()
            .filter(|h| a.field_handles.contains(h))
        {
            out.push(format!("the copy lists the source's FIELD {shared:?}"));
        }
    }
    if b.block_name.is_empty() || (same_drawing && b.block_name == a.block_name) {
        out.push(format!(
            "the copy's picture block name {:?} is empty or the source's {:?}",
            b.block_name, a.block_name
        ));
    } else if !copy_doc
        .block_records
        .get(&b.block_name)
        .is_some_and(|r| !r.entity_handles.is_empty())
    {
        out.push(format!(
            "the copy's picture block {:?} is missing or empty",
            b.block_name
        ));
    }
    if a.block_record_handle.is_none() != b.block_record_handle.is_none() {
        out.push(format!(
            "the source is drawn from {}, the copy from {}",
            if a.block_record_handle.is_none() {
                "its cells"
            } else {
                "its picture"
            },
            if b.block_record_handle.is_none() {
                "its cells"
            } else {
                "its picture"
            },
        ));
    }
    let (glyphs_a, glyphs_b) = (drawn_glyphs(source_doc, a), drawn_glyphs(copy_doc, b));
    if glyphs_a.len() != glyphs_b.len() {
        out.push(format!(
            "draws {} text vertices, the source {}",
            glyphs_b.len(),
            glyphs_a.len()
        ));
    } else {
        let moved = glyphs_a
            .iter()
            .zip(&glyphs_b)
            // Positions only: the UVs are places in the shared glyph atlas,
            // which other tests running at the same time grow.
            .filter(|(x, y)| x[..2].iter().zip(&y[..2]).any(|(p, q)| (p - q).abs() > 1e-3))
            .count();
        if moved > 0 {
            out.push(format!(
                "{moved} of {} text vertices drawn elsewhere",
                glyphs_a.len()
            ));
        }
    }
    match (picture_texts(source_doc, a), picture_texts(copy_doc, b)) {
        (Some(pa), Some(pb)) if pa != pb => {
            out.push(format!("picture texts {pb:?}, the source {pa:?}"))
        }
        (Some(_), None) => out.push("the copy has no picture block".into()),
        _ => {}
    }
    out
}

fn tables(app: &OpenCADStudio, tab: usize) -> Vec<Handle> {
    app.tabs[tab]
        .scene
        .session.document
        .entities()
        .filter(|e| matches!(e, EntityType::Table(_)))
        .map(|e| e.common().handle)
        .collect()
}

/// Copy a table holding every kind of cell content by COPY, by Ctrl+C /
/// Ctrl+V in the same drawing, and by Ctrl+C / Ctrl+V into another drawing:
/// each copy must show, store, size and draw every cell like the source,
/// and own its fields. All differences of all routes are reported at once.
#[test]
fn a_table_copy_keeps_every_kind_of_cell_by_every_route() {
    use crate::command::StepInput;
    let mut report = Vec::new();
    // One route that panics is reported with the others, not instead.
    let run = |report: &mut Vec<String>, route: &str, body: &dyn Fn() -> Vec<String>| {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)) {
            Ok(found) => report.extend(found),
            Err(panic) => report.push(format!(
                "{route}: panicked: {}",
                panic
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default()
            )),
        }
    };

    // The source itself: the formulas compute, the long text wraps.
    {
        let (app, handle) = table_of_every_kind();
        let doc = &app.tabs[app.active_tab].scene.session.document;
        let table = table_in(doc, handle);
        for (r, c) in [(1, 0), (1, 1)] {
            let shown = crate::entities::table::shown_cell_text(doc, table, r, c);
            assert!(
                !shown.starts_with('='),
                "the source's formula shows {shown:?}"
            );
        }
        assert!(
            table.cell(0, 3).unwrap().contents[0].field_handle.is_some(),
            "the source's D1 holds a field"
        );
        // A3's glyphs spread over several lines, A1's over one.
        let glyphs = drawn_glyphs(doc, table);
        let spread = |top: f64, bottom: f64| {
            let ys: Vec<f64> = glyphs
                .iter()
                .filter(|g| g[0] < 20.0 && g[1] <= top && g[1] > bottom)
                .map(|g| g[1])
                .collect();
            ys.iter().cloned().fold(f64::MIN, f64::max)
                - ys.iter().cloned().fold(f64::MAX, f64::min)
        };
        let (a1, a3) = (spread(0.0, -10.0), spread(-20.0, -1000.0));
        assert!(a3 > 2.0 * a1, "A3 wraps over lines: A3 spans {a3}, A1 {a1}");
    }

    // COPY.
    run(&mut report, "COPY", &|| {
        let mut found = Vec::new();
        let (mut app, handle) = table_of_every_kind();
        let i = app.active_tab;
        let before = tables(&app, i);
        app.tabs[i].scene.select_entity(handle, true);
        let _ = app.dispatch_command("COPY");
        let _ = app.feed_command(StepInput::Point(DVec3::ZERO));
        let _ = app.feed_command(StepInput::Point(DVec3::new(200.0, 0.0, 0.0)));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        let new: Vec<_> = tables(&app, i)
            .into_iter()
            .filter(|h| !before.contains(h))
            .collect();
        assert_eq!(new.len(), 1, "COPY makes one table");
        let doc = &app.tabs[i].scene.session.document;
        found.extend(
            copy_mismatches(doc, handle, doc, new[0], true)
                .into_iter()
                .map(|m| format!("COPY: {m}")),
        );
        found
    });

    // Ctrl+C / Ctrl+V in the same drawing.
    run(&mut report, "paste", &|| {
        let mut found = Vec::new();
        let (mut app, handle) = table_of_every_kind();
        let i = app.active_tab;
        let before = tables(&app, i);
        app.tabs[i].scene.select_entity(handle, true);
        let _ = app.dispatch_command("COPYCLIP");
        app.tabs[i].scene.session.deselect_all();
        let _ = app.dispatch_command("PASTECLIP");
        let _ = app.feed_command(StepInput::Point(DVec3::new(0.0, -200.0, 0.0)));
        let new: Vec<_> = tables(&app, i)
            .into_iter()
            .filter(|h| !before.contains(h))
            .collect();
        assert_eq!(new.len(), 1, "the paste makes one table");
        let doc = &app.tabs[i].scene.session.document;
        found.extend(
            copy_mismatches(doc, handle, doc, new[0], true)
                .into_iter()
                .map(|m| format!("paste: {m}")),
        );
        found
    });

    // Ctrl+C, then Ctrl+V into another drawing.
    run(&mut report, "paste into another drawing", &|| {
        let mut found = Vec::new();
        let (mut app, handle) = table_of_every_kind();
        let i = app.active_tab;
        app.tabs[i].scene.select_entity(handle, true);
        let _ = app.dispatch_command("COPYCLIP");
        app.tabs[i].scene.session.deselect_all();
        let _ = app.update(Message::Tab(TabMsg::New));
        let j = app.active_tab;
        assert_ne!(i, j, "a second drawing is open");
        let _ = app.dispatch_command("PASTECLIP");
        let _ = app.feed_command(StepInput::Point(DVec3::ZERO));
        let new = tables(&app, j);
        assert_eq!(new.len(), 1, "the paste makes one table");
        found.extend(
            copy_mismatches(
                &app.tabs[i].scene.session.document,
                handle,
                &app.tabs[j].scene.session.document,
                new[0],
                false,
            )
            .into_iter()
            .map(|m| format!("paste into another drawing: {m}")),
        );
        found
    });

    assert!(
        report.is_empty(),
        "{} differences:\n{}",
        report.len(),
        report.join("\n")
    );
}

/// A table in an associative array is a member of the array's block: it shows
/// what its source showed and owns the fields its cells name (the source is
/// erased).
#[test]
fn a_table_in_an_associative_array_keeps_its_fields() {
    let (mut app, original) = table_of_every_kind();
    let (pristine, source) = table_of_every_kind();
    let i = app.active_tab;
    crate::scene::assoc_array::create_from_spec(
        &mut app.tabs[i].scene,
        &[original],
        DVec3::ZERO,
        &crate::scene::assoc_array::AssocArraySpec::Rectangular {
                levels: 1,
                level_spacing: 1.0,
            columns: 3,
            rows: 1,
            column_spacing: 200.0,
            row_spacing: 50.0,
        },
    )
    .expect("the array is made");
    let doc = &app.tabs[i].scene.session.document;
    let pristine_doc = &pristine.tabs[pristine.active_tab].scene.session.document;
    assert!(
        doc.get_entity(original).is_none(),
        "the source moved into the array"
    );
    let members: Vec<Handle> = doc
        .block_records
        .iter()
        .flat_map(|record| record.entity_handles.iter().copied())
        .filter(|h| matches!(doc.get_entity(*h), Some(EntityType::Table(_))))
        .collect();
    assert_eq!(members.len(), 1, "one table, in the array's source block");
    let member = members[0];
    let mut found = copy_mismatches(pristine_doc, source, doc, member, false);
    let fields = crate::scene::table_fields::table_fields(doc, table_in(doc, member));
    assert!(!fields.is_empty(), "the table has a field cell");
    for field in &fields {
        if field.owner != member && !doc.objects.contains_key(&field.owner) {
            found.push(format!(
                "field {:?} is owned by {:?}, which is not in the drawing",
                field.handle, field.owner
            ));
        }
    }
    assert!(
        found.is_empty(),
        "{}",
        found.join(
            "
"
        )
    );
}

/// A formula typed in the cell editor: the edit drops the picture handle, the
/// picture is redrawn by name, and its MTEXT must carry the computed value.
#[test]
fn a_formula_typed_in_a_cell_is_saved_in_the_picture_as_its_value() {
    let (mut app, handle) = fixture("=C1+D2");
    {
        let i = app.active_tab;
        let Some(EntityType::Table(table)) = app.tabs[i].scene.session.document.get_entity_mut(handle)
        else {
            panic!("table")
        };
        table.cell_mut(0, 2).unwrap().set_text("2");
        table.cell_mut(0, 3).unwrap().set_text("3");
    }
    start(&mut app, handle);
    let _ = app.update(Message::CommandLine(CommandLineMsg::Backspace));
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("1".into())));
    let _ = app.update(Message::Table(TableMsg::EditorClick(iced::Point::new(
        -1000.0, -1000.0,
    ))));
    let document = &app.tabs[app.active_tab].scene.session.document;
    let texts = picture_texts(document, table_in(document, handle)).expect("picture");
    assert!(
        texts.iter().any(|t| t.starts_with("\"5\"")),
        "the picture should hold the value 5: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("=C1+D1")),
        "the picture holds the formula text: {texts:?}"
    );
}

/// A formula typed in the cell editor is stored as a formula field, so a
/// program that rebuilds the table from its cells computes it instead of
/// showing the typed text. Editing a referenced cell updates the value.
#[test]
fn a_formula_typed_in_a_cell_is_stored_as_a_formula_field() {
    let (mut app, handle) = fixture("=C1+D2");
    {
        let i = app.active_tab;
        let Some(EntityType::Table(table)) = app.tabs[i].scene.session.document.get_entity_mut(handle)
        else {
            panic!("table")
        };
        table.cell_mut(0, 2).unwrap().set_text("2");
        table.cell_mut(0, 3).unwrap().set_text("3");
    }
    start(&mut app, handle);
    let _ = app.update(Message::CommandLine(CommandLineMsg::Backspace));
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("1".into())));
    let _ = app.update(Message::Table(TableMsg::EditorClick(iced::Point::new(
        -1000.0, -1000.0,
    ))));
    assert_eq!(
        formula_code(&app, handle).as_deref(),
        Some(r"\AcExpr (C1+D1)")
    );
    assert_eq!(source(&app, handle), "5");
    let document = &app.tabs[app.active_tab].scene.session.document;
    let table = table_in(document, handle);
    let container = table.cell(0, 0).unwrap().contents[0].field_handle.unwrap();
    assert!(table.field_handles.contains(&container));
    let texts = picture_texts(document, table).expect("picture");
    assert!(
        texts.iter().any(|t| t.starts_with("\"5\"")),
        "the picture should hold the value 5: {texts:?}"
    );

    // Edit a referenced cell: the formula follows.
    let i = app.active_tab;
    let Some(EntityType::Table(table)) = app.tabs[i].scene.session.document.get_entity_mut(handle) else {
        panic!("table")
    };
    table.cell_mut(0, 2).unwrap().set_text("10");
    table.block_record_handle = None;
    app.tabs[i]
        .scene
        .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
    let document = &app.tabs[i].scene.session.document;
    let texts = picture_texts(document, table_in(document, handle)).expect("picture");
    assert!(
        texts.iter().any(|t| t.starts_with("\"13\"")),
        "the picture should follow C1: {texts:?}"
    );
}

/// The open cell editor marks its table so the scene keeps
/// the row and column labels; closing it clears the mark.
#[test]
fn the_cell_editor_marks_its_table_for_the_labels() {
    let (mut app, handle) = fixture("x");
    start(&mut app, handle);
    let i = app.active_tab;
    assert_eq!(app.tabs[i].scene.table_edit.table_cell_editing, Some(handle));
    app.close_table_cell_editor();
    assert_eq!(app.tabs[i].scene.table_edit.table_cell_editing, None);
}

/// Opening a formula cell again shows the formula, not its
/// value, and an edit of that formula is stored as the new formula.
#[test]
fn reopening_a_formula_cell_shows_the_formula() {
    let (mut app, handle) = fixture("x");
    {
        let i = app.active_tab;
        let Some(EntityType::Table(table)) = app.tabs[i].scene.session.document.get_entity_mut(handle)
        else {
            panic!("table")
        };
        table.cell_mut(0, 2).unwrap().set_text("2");
        table.cell_mut(0, 3).unwrap().set_text("3");
    }
    let _ = app.run_command_line("TABLEDIT 10,-5 =C1+D1");
    assert_eq!(source(&app, handle), "5");
    start(&mut app, handle);
    let shown = app.mtext_editor.as_ref().unwrap().content.text();
    assert_eq!(
        shown, "=C1+D1",
        "the editor should show the formula, not its value"
    );
    // Unchanged: closing keeps the formula field.
    let _ = app.update(Message::Table(TableMsg::EditorClick(iced::Point::new(
        -1000.0, -1000.0,
    ))));
    assert_eq!(
        formula_code(&app, handle).as_deref(),
        Some(r"\AcExpr (C1+D1)")
    );
    assert_eq!(source(&app, handle), "5");
    // Edited: the new formula replaces the old one.
    start(&mut app, handle);
    for _ in 0..3 {
        let _ = app.update(Message::CommandLine(CommandLineMsg::Backspace));
    }
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("*".into())));
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("D1".into())));
    let _ = app.update(Message::Table(TableMsg::EditorClick(iced::Point::new(
        -1000.0, -1000.0,
    ))));
    assert_eq!(
        formula_code(&app, handle).as_deref(),
        Some(r"\AcExpr (C1*D1)")
    );
    assert_eq!(source(&app, handle), "6");
}

/// A formula with a number format after it (`\f "%lu2%pr3"`, as the
/// reference and the Field dialog write it) opens with its formula too,
/// not empty, and an edit of it keeps the format.
#[test]
fn a_formatted_formula_cell_opens_with_its_formula_and_keeps_its_format() {
    use document::objects::ObjectType;
    let (mut app, handle) = fixture("x");
    {
        let i = app.active_tab;
        let Some(EntityType::Table(table)) = app.tabs[i].scene.session.document.get_entity_mut(handle)
        else {
            panic!("table")
        };
        table.cell_mut(0, 2).unwrap().set_text("2");
        table.cell_mut(0, 3).unwrap().set_text("3");
    }
    let _ = app.run_command_line("TABLEDIT 10,-5 =C1+D1");
    // The stored formula as the reference writes it: a function with
    // parentheses of its own, then a number format.
    {
        let document = &mut app.tabs[app.active_tab].scene.session.document;
        let Some(EntityType::Table(table)) = document.get_entity(handle) else {
            panic!("table")
        };
        let container = table.cell(0, 0).unwrap().contents[0].field_handle.unwrap();
        let Some(ObjectType::Field(container)) = document.objects.get(&container) else {
            panic!("field")
        };
        let child = container.child_fields[0];
        let Some(ObjectType::Field(child)) = document.objects.get_mut(&child) else {
            panic!("child field")
        };
        child.code = r#"\AcExpr (Sum(C1:D1)) \f "%lu2%pr3""#.to_string();
    }
    start(&mut app, handle);
    let shown = app.mtext_editor.as_ref().unwrap().content.text();
    assert_eq!(shown, "=Sum(C1:D1)", "a formatted formula opens without its formula");
    // Edited to =C1*D1: the new formula keeps the number format.
    for _ in 0.."Sum(C1:D1)".len() {
        let _ = app.update(Message::CommandLine(CommandLineMsg::Backspace));
    }
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("C1*D1".into())));
    let _ = app.update(Message::Table(TableMsg::EditorClick(iced::Point::new(
        -1000.0, -1000.0,
    ))));
    assert_eq!(
        formula_code(&app, handle).as_deref(),
        Some(r#"\AcExpr (C1*D1) \f "%lu2%pr3""#)
    );
    assert_eq!(source(&app, handle), "6.000");
}

/// A formula entered on the command line (TABLEDIT, scripts) is stored as
/// a formula field too, and undo brings back the cell as it was.
#[test]
fn a_formula_entered_on_the_command_line_is_stored_as_a_formula_field() {
    let (mut app, handle) = fixture("before");
    {
        let i = app.active_tab;
        let Some(EntityType::Table(table)) = app.tabs[i].scene.session.document.get_entity_mut(handle)
        else {
            panic!("table")
        };
        table.cell_mut(0, 2).unwrap().set_text("2");
        table.cell_mut(0, 3).unwrap().set_text("3");
    }
    let _ = app.run_command_line("TABLEDIT 10,-5 =C1+D1");
    assert_eq!(
        formula_code(&app, handle).as_deref(),
        Some(r"\AcExpr (C1+D1)")
    );
    assert_eq!(source(&app, handle), "5");
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(formula_code(&app, handle), None);
    assert_eq!(source(&app, handle), "before");
}

/// A Shift+letter bound to a command types the letter in a
/// cell editor; it must not run the command.
#[test]
fn a_shift_shortcut_types_its_letter_in_the_cell_editor() {
    let (mut app, handle) = fixture("x");
    app.shortcut_editor.shortcut_bindings
        .insert("SHIFT+D".to_string(), "QUADTOGGLE".to_string());
    let before = app.prefs.quad;
    start(&mut app, handle);
    app.keys.shift_down = true;
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("D".into())));
    app.keys.shift_down = false;
    assert_eq!(app.prefs.quad, before, "SHIFT+D must not run its shortcut");
    assert_eq!(
        app.mtext_editor
            .as_ref()
            .map(|e| e.content.text())
            .as_deref(),
        Some("xD")
    );
}

/// A copy of a table with a formula cell computes its own
/// formula; editing a number in the copy updates the copy's sum.
#[test]
fn copied_table_formula_follows_the_copys_cells() {
    let (mut app, handle) = fixture("1");
    let i = app.active_tab;
    let edit = |app: &mut OpenCADStudio, at: DVec3, text: &str| {
        let _ = app.dispatch_command("TABLEDIT");
        let _ = app.feed_command(crate::command::StepInput::Point(at));
        assert!(app.table_edit_ui.table_cell_editor.is_some(), "editor opens at {at:?}");
        app.mtext_select_all();
        app.mtext_type(text);
        assert!(app.commit_table_cell_editor());
    };
    edit(&mut app, DVec3::new(30.0, -5.0, 0.0), "2");
    edit(&mut app, DVec3::new(50.0, -5.0, 0.0), "=SUM(A1:B1)");
    let shown = |app: &OpenCADStudio, h: Handle| -> (String, bool) {
        let doc = &app.tabs[app.active_tab].scene.session.document;
        let table = table_in(doc, h);
        (
            table.cell(0, 2).unwrap().contents[0].value.display().to_string(),
            picture_texts(doc, table)
                .unwrap_or_default()
                .iter()
                .any(|t| t.starts_with("\"12\"")),
        )
    };
    assert_eq!(shown(&app, handle).0, "3");

    let copies = app.tabs[i].scene.copy_entities(
        &[handle],
        &crate::entities::transform::EntityTransform::Translate(DVec3::new(0.0, -100.0, 0.0)),
    );
    let copy = copies[0];
    edit(&mut app, DVec3::new(10.0, -105.0, 0.0), "10");
    assert_eq!(
        table_in(&app.tabs[i].scene.session.document, copy).cell_text(0, 0),
        Some("10"),
        "the copy's A1 was edited"
    );
    let (copy_sum, copy_picture) = shown(&app, copy);
    assert_eq!(copy_sum, "12", "copy's sum");
    assert!(copy_picture, "copy's picture shows 12");
    assert_eq!(shown(&app, handle).0, "3", "source's sum");
    // And the other way round: the source's edit leaves the copy alone.
    edit(&mut app, DVec3::new(10.0, -5.0, 0.0), "5");
    assert_eq!(shown(&app, handle).0, "7", "source's sum after its edit");
    assert_eq!(shown(&app, copy).0, "12", "copy's sum after the source's edit");
}

/// An associative array of a formula table, exploded: every
/// table it leaves computes its own formula from its own cells.
#[test]
fn exploded_array_tables_keep_their_own_formulas() {
    let (mut app, handle) = fixture("1");
    let i = app.active_tab;
    let edit = |app: &mut OpenCADStudio, at: DVec3, text: &str| {
        let _ = app.dispatch_command("TABLEDIT");
        let _ = app.feed_command(crate::command::StepInput::Point(at));
        assert!(app.table_edit_ui.table_cell_editor.is_some(), "editor opens at {at:?}");
        app.mtext_select_all();
        app.mtext_type(text);
        assert!(app.commit_table_cell_editor());
    };
    edit(&mut app, DVec3::new(30.0, -5.0, 0.0), "2");
    edit(&mut app, DVec3::new(50.0, -5.0, 0.0), "=SUM(A1:B1)");
    let top_tables = |app: &OpenCADStudio| -> Vec<Handle> {
        let doc = &app.tabs[app.active_tab].scene.session.document;
        doc.entities()
            .filter(|e| matches!(e, EntityType::Table(_)))
            .map(|e| e.common().handle)
            .filter(|h| {
                doc.block_records
                    .iter()
                    .all(|record| record.is_layout() || !record.entity_handles.contains(h))
            })
            .collect()
    };
    let before: Vec<Handle> = app.tabs[i]
        .scene
        .session.document
        .entities()
        .filter(|e| matches!(e, EntityType::Insert(_)))
        .map(|e| e.common().handle)
        .collect();
    crate::scene::assoc_array::create_from_spec(
        &mut app.tabs[i].scene,
        &[handle],
        DVec3::ZERO,
        &crate::scene::assoc_array::AssocArraySpec::Rectangular {
                levels: 1,
                level_spacing: 1.0,
            columns: 2,
            rows: 1,
            column_spacing: 200.0,
            row_spacing: 50.0,
        },
    )
    .expect("the array is made");
    let array: Vec<Handle> = app.tabs[i]
        .scene
        .session.document
        .entities()
        .filter(|e| matches!(e, EntityType::Insert(_)))
        .map(|e| e.common().handle)
        .filter(|h| !before.contains(h))
        .filter(|h| {
            let doc = &app.tabs[i].scene.session.document;
            doc.block_records
                .iter()
                .all(|record| record.is_layout() || !record.entity_handles.contains(h))
        })
        .collect();
    assert_eq!(array.len(), 1, "one array insert");
    // EXPLODE until tables are top-level (an array may explode into its items).
    for _ in 0..2 {
        if top_tables(&app).len() >= 2 {
            break;
        }
        let selection: Vec<Handle> = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter(|e| matches!(e, EntityType::Insert(_)))
            .map(|e| e.common().handle)
            .filter(|h| !before.contains(h))
            .filter(|h| {
                let doc = &app.tabs[i].scene.session.document;
                doc.block_records
                    .iter()
                    .all(|record| record.is_layout() || !record.entity_handles.contains(h))
            })
            .collect();
        app.tabs[i].scene.session.selection_set.selected.clear();
        app.tabs[i].scene.session.selection_set.selected.extend(selection);
        let _ = app.dispatch_command("EXPLODE");
    }
    let mut tables = top_tables(&app);
    assert_eq!(tables.len(), 2, "two tables after EXPLODE");
    let x_of = |app: &OpenCADStudio, h: Handle| {
        table_in(&app.tabs[app.active_tab].scene.session.document, h)
            .insertion_point
            .x
    };
    tables.sort_by(|a, b| x_of(&app, *a).total_cmp(&x_of(&app, *b)));
    let sum = |app: &OpenCADStudio, h: Handle| {
        table_in(&app.tabs[app.active_tab].scene.session.document, h)
            .cell(0, 2)
            .unwrap()
            .contents[0]
            .value
            .display()
            .to_string()
    };
    assert_eq!(sum(&app, tables[0]), "3", "first item's sum after EXPLODE");
    assert_eq!(sum(&app, tables[1]), "3", "second item's sum after EXPLODE");
    edit(&mut app, DVec3::new(10.0, -5.0, 0.0), "10");
    edit(&mut app, DVec3::new(210.0, -5.0, 0.0), "20");
    assert_eq!(sum(&app, tables[0]), "12", "first item follows its own A1");
    assert_eq!(sum(&app, tables[1]), "22", "second item follows its own A1");
}

/// A cell as a template file keeps it: a decimal value with a format and no
/// source text of its own.
#[test]
fn a_decimal_cell_without_source_text_opens_with_its_value() {
    use document::entities::table::{CellValueType, ValueUnitType};
    let (mut app, handle) = fixture("x");
    {
        let i = app.active_tab;
        let Some(EntityType::Table(table)) = app.tabs[i].scene.session.document.get_entity_mut(handle)
        else {
            panic!("table")
        };
        let value = &mut table.cell_mut(0, 0).unwrap().contents[0].value;
        value.value_type = CellValueType::Double;
        value.unit_type = ValueUnitType::NoUnits;
        value.numeric_value = 9.1;
        value.format = "%zs8".into();
        value.formatted_value = "9.1".into();
        value.text.clear();
    }
    start(&mut app, handle);
    assert_eq!(app.mtext_editor.as_ref().unwrap().content.text(), "9.1");
}

/// The same cell holding a field: Properties shows the field's value, and
/// the editor must open with it, with no regeneration of the table first.
#[test]
fn a_field_cell_without_source_text_opens_with_its_value() {
    let (mut app, handle) = fixture("x");
    {
        let i = app.active_tab;
        let document = &mut app.tabs[i].scene.session.document;
        document
            .set_table_cell_field(
                handle,
                0,
                0,
                r"%<\_FldIdx 0>%",
                vec![document::fields::NewField::new(r"\AcVar userr1", "9.1")],
            )
            .expect("field");
        let Some(EntityType::Table(table)) = document.get_entity_mut(handle) else {
            panic!("table")
        };
        let value = &mut table.cell_mut(0, 0).unwrap().contents[0].value;
        value.text.clear();
        value.formatted_value.clear();
    }
    start(&mut app, handle);
    assert_eq!(app.mtext_editor.as_ref().unwrap().content.text(), "9.1");
}

/// The cell editor draws the table's lines as preview wires; a middle-button
/// pan must not take them away with the rubber band.
#[test]
fn the_table_lines_stay_drawn_while_the_view_is_panned_in_a_cell_edit() {
    let (mut app, handle) = fixture("x");
    start(&mut app, handle);
    let i = app.active_tab;
    let lines = |app: &OpenCADStudio| {
        app.tabs[app.active_tab]
            .scene
            .shown_rubber_band()
            .1
            .len()
    };
    let shown = lines(&app);
    assert!(shown > 0, "the edited table's lines are drawn");
    // A pan starts where the pointer last moved.
    app.tabs[i].scene.selection.borrow_mut().input.last_move_pos = Some(iced::Point::new(400.0, 300.0));
    let _ = app.update(Message::Viewport(ViewportMsg::MiddlePress));
    assert!(!app.tabs[i].scene.drawing_feedback_shown());
    assert_eq!(lines(&app), shown, "a pan keeps the table's lines");
    let _ = app.update(Message::Viewport(ViewportMsg::MiddleRelease));
    assert_eq!(lines(&app), shown);
}

/// A formula cell stored with a field inside its formula (the 455 of
/// `=(B7*455)/1000`, as a saved drawing stores one) opens with the formula text, the
/// field written as its value, not with the bare result.
#[test]
fn a_formula_cell_holding_a_field_opens_with_its_formula() {
    let (mut app, handle) = fixture("x");
    {
        let i = app.active_tab;
        let document = &mut app.tabs[i].scene.session.document;
        document.summary_info.custom_properties = vec![("Power".into(), "455".into())];
        let Some(EntityType::Table(table)) = document.get_entity_mut(handle) else {
            panic!("table")
        };
        table.cell_mut(1, 1).unwrap().set_text("10");
        document
            .set_table_cell_field(
                handle,
                0,
                0,
                r"%<\_FldIdx 0>%",
                vec![document::fields::NewField::new(
                    r"\AcExpr ((B2*%<\AcVar CustomDP.Power>%)/1000)",
                    "4.55",
                )],
            )
            .expect("field");
    }
    start(&mut app, handle);
    assert_eq!(
        app.mtext_editor.as_ref().unwrap().content.text(),
        "=(B2*455)/1000"
    );
    // Nothing typed: closing the editor leaves the cell's fields alone.
    assert!(app.commit_table_cell_editor());
    let i = app.active_tab;
    let document = &app.tabs[i].scene.session.document;
    let Some(EntityType::Table(table)) = document.get_entity(handle) else {
        panic!("table")
    };
    assert!(
        crate::entities::table::cell_formula_shown(document, table, 0, 0).is_some(),
        "the formula field is still there"
    );
}

/// A cell A1 holding `=(B2*<power field>)/1000`, the way a saved drawing stores it.
fn formula_cell_with_a_field(app: &mut OpenCADStudio, handle: Handle) {
    let i = app.active_tab;
    let document = &mut app.tabs[i].scene.session.document;
    document.summary_info.custom_properties = vec![("Power".into(), "455".into())];
    let Some(EntityType::Table(table)) = document.get_entity_mut(handle) else {
        panic!("table")
    };
    table.cell_mut(1, 1).unwrap().set_text("10");
    document
        .set_table_cell_field(
            handle,
            0,
            0,
            r"%<\_FldIdx 0>%",
            vec![document::fields::NewField::new(
                r"\AcExpr ((B2*%<\AcVar CustomDP.Power>%)/1000)",
                "4.55",
            )],
        )
        .expect("field");
}

fn cell_field_handle(app: &OpenCADStudio, handle: Handle) -> Option<Handle> {
    let Some(EntityType::Table(table)) = app.tabs[app.active_tab].scene.session.document.get_entity(handle)
    else {
        panic!("table")
    };
    table.cell(0, 0)?.contents.first()?.field_handle
}

/// A field inside the shown formula is shaded like a field in a text (the
/// 455 of `=(B2*455)/1000`), and the shading follows the text when it is
/// edited around the field.
#[test]
fn a_field_inside_a_shown_formula_is_shaded() {
    let (mut app, handle) = fixture("x");
    formula_cell_with_a_field(&mut app, handle);
    start(&mut app, handle);
    let ed = app.mtext_editor.as_ref().unwrap();
    assert_eq!(ed.field_shading(), vec![(5, 8)]);
    // Typing after the field keeps it shaded where it is.
    app.mtext_type("+1");
    let ed = app.mtext_editor.as_ref().unwrap();
    assert_eq!(ed.content.text(), "=(B2*455)/1000+1");
    assert_eq!(ed.field_shading(), vec![(5, 8)]);
}

/// The spans follow an edit before them and drop when it touches them.
#[test]
fn operand_ranges_follow_the_edited_text() {
    use crate::app::mtext_editor::operand_ranges;
    let old = "=(B2*455)/1000";
    let spans = [5..8];
    assert_eq!(operand_ranges(old, "=(B2*455)/1000+1", &spans), vec![Some(5..8)]);
    assert_eq!(operand_ranges(old, "=(B22*455)/1000", &spans), vec![Some(6..9)]);
    assert_eq!(operand_ranges(old, "=(B2*4)/1000", &spans), vec![None]);
    // Typed at the end of the field, the character is outside it.
    assert_eq!(operand_ranges(old, "=(B2*4555)/1000", &spans), vec![Some(5..8)]);
    assert_eq!(operand_ranges(old, "=(B2*45)/1000", &spans), vec![None]);
}

/// Double-clicking the shaded field opens the Field window on it; a
/// double-click elsewhere does not, and closing it leaves the cell alone.
#[test]
fn double_clicking_a_field_in_a_shown_formula_opens_the_field_window() {
    use crate::ui::window::field_dialog::FieldTarget;
    let (mut app, handle) = fixture("x");
    formula_cell_with_a_field(&mut app, handle);
    let field = cell_field_handle(&app, handle);
    start(&mut app, handle);
    app.mtext_select_word(2);
    assert!(app.field_dialogs.field_dialog.is_none(), "B2 is not a field");
    app.mtext_select_word(6);
    let dialog = app.field_dialogs.field_dialog.as_ref().expect("the Field window");
    assert_eq!(dialog.target, FieldTarget::CellOperand(handle));
    assert!(
        dialog.code().0.contains("Power"),
        "the window shows the field: {:?}",
        dialog.code().0
    );
    app.close_field_dialog();
    assert!(app.mtext_editor.is_some(), "back in the cell editor");
    assert_eq!(
        app.mtext_editor.as_ref().unwrap().content.text(),
        "=(B2*455)/1000"
    );
    assert!(app.commit_table_cell_editor());
    assert_eq!(cell_field_handle(&app, handle), field, "the field tree stays");
}

/// A colour picked for the whole text of a formula in a number cell: the
/// formula fits the cell's data type (no question about changing it), stays
/// a formula with the colour as the cell's text colour, and its content
/// keeps the format it had (text height, data type and picture).
#[test]
fn a_colour_over_a_formula_in_a_number_cell_keeps_the_formula_and_its_format() {
    use document::entities::table::CellStylePropertyFlags as P;
    use document::types::Color;
    let (mut app, handle) = fixture("x");
    let i = app.active_tab;
    let own = P::TEXT_HEIGHT | P::DATA_TYPE | P::DATA_FORMAT;
    {
        let Some(EntityType::Table(table)) =
            app.tabs[i].scene.session.document.get_entity_mut(handle)
        else {
            panic!("table")
        };
        table.cell_mut(0, 2).unwrap().set_text("2");
        table.cell_mut(0, 3).unwrap().set_text("3");
    }
    let _ = app.run_command_line("TABLEDIT 10,-5 =C1+D1");
    assert!(
        formula_code(&app, handle).is_some(),
        "the cell starts as a formula"
    );
    {
        // The format sits on the content itself, as a file keeps it: a
        // Decimal Number with two decimals, 0.3 high.
        let Some(EntityType::Table(table)) =
            app.tabs[i].scene.session.document.get_entity_mut(handle)
        else {
            panic!("table")
        };
        let content = &mut table.cell_mut(0, 0).unwrap().contents[0];
        content.text_height = 0.3;
        content.format_value_data_type = 2;
        content.format_value_unit_type = 0;
        content.value_format = "%lu2%pr2".to_string();
        content.format_override_flags |= own.bits() as i32;
        assert_eq!(
            crate::entities::table::cell_data_kind(table, 0, 0).map(|(kind, _)| kind),
            Some(3),
            "the cell reads as a Decimal Number"
        );
    }
    start(&mut app, handle);
    let len = app
        .mtext_editor
        .as_ref()
        .unwrap()
        .content
        .text()
        .chars()
        .count();
    app.mtext_editor.as_mut().unwrap().sel = Some((0, len));
    let _ = app.update(Message::MText(MTextMsg::ColorChanged(Color::Index(1))));
    let _ = app.update(Message::Table(TableMsg::EditorClick(iced::Point::new(
        -1000.0, -1000.0,
    ))));
    assert_ne!(
        app.active_modal,
        Some(super::ModalKind::TableCellEntry),
        "a formula must not ask to change the cell's data type"
    );
    assert!(
        app.table_edit_ui.table_cell_editor.is_none(),
        "the edit is committed"
    );
    let code = formula_code(&app, handle).expect("the cell is still a formula");
    assert!(code.contains("C1+D1"), "{code}");
    let Some(EntityType::Table(table)) = app.tabs[i].scene.session.document.get_entity(handle)
    else {
        panic!("table")
    };
    let cell = table.cell(0, 0).unwrap();
    let content = &cell.contents[0];
    assert_eq!(content.text_height, 0.3, "the text height the content had");
    assert!(
        content.sets(own),
        "the content still sets its height, type and picture"
    );
    assert_eq!(
        (
            content.format_value_data_type,
            content.format_value_unit_type,
            content.value_format.as_str()
        ),
        (2, 0, "%lu2%pr2")
    );
    assert_eq!(
        crate::entities::table::cell_data_kind(table, 0, 0),
        Some((3, "%lu2%pr2".to_string())),
        "the cell is still a Decimal Number with its picture"
    );
    let style = cell.style.as_ref().expect("the colour is the cell's own");
    assert!(style.property_flags.contains(P::CONTENT_COLOR));
    assert_eq!(style.content_color, Color::Index(1));
}

/// A text colour picked in Properties for ONE cell colours that cell's text,
/// not the table (its grid and every other cell): the row sets its own field,
/// in the palette and through the control protocol alike.
#[test]
fn a_cell_text_color_from_properties_colours_only_that_cell() {
    use document::entities::table::CellStylePropertyFlags;
    use document::types::Color;
    let (mut app, handle) = fixture("x");
    let i = app.active_tab;
    let before = app.tabs[i]
        .scene
        .session
        .document
        .get_entity(handle)
        .unwrap()
        .common()
        .color;
    app.tabs[i]
        .scene
        .select_table_cells(crate::scene::TableCellSelection {
            table: handle,
            anchor: (0, 0),
            end: (0, 0),
        });
    app.refresh_properties();
    let row = app.tabs[i]
        .properties
        .sections
        .iter()
        .flat_map(|section| &section.props)
        .find(|property| property.field == "tbl_cell_content_color")
        .cloned()
        .expect("the picked cell shows a Text color row");
    let _ = app.set_property_value(row, &serde_json::json!(3)).unwrap();
    app.finish_pending_history(i);
    let document = &app.tabs[i].scene.session.document;
    let Some(EntityType::Table(table)) = document.get_entity(handle) else {
        panic!("table")
    };
    assert_eq!(
        table.common.color, before,
        "the table's own colour (its grid) changed"
    );
    let style = table
        .cell(0, 0)
        .unwrap()
        .style
        .as_ref()
        .expect("the cell gets a style of its own");
    assert!(style
        .property_flags
        .contains(CellStylePropertyFlags::CONTENT_COLOR));
    assert_eq!(style.content_color, Color::Index(3));
    assert!(
        table
            .cell(0, 1)
            .unwrap()
            .style
            .as_ref()
            .is_none_or(|s| s.content_color != Color::Index(3)),
        "a cell that was not picked took the colour"
    );
    // The palette draws the row with a picker of its own for the same reason.
    for field in ["tbl_cell_content_color", "tbl_cell_background_color"] {
        assert!(
            crate::ui::properties::is_field_color(field),
            "{field} must get its own colour picker in the palette, not the entity colour's"
        );
    }
}

#[test]
fn the_first_colour_edit_of_a_table_opened_from_a_file_redraws_its_picture() {
    first_colour_edit_redraws(true);
}

#[test]
fn the_first_colour_edit_of_a_table_made_in_the_session_redraws_its_picture() {
    first_colour_edit_redraws(false);
}

#[test]
fn the_first_colour_edit_of_a_table_without_a_block_name_redraws_its_picture() {
    first_colour_edit_redraws_named(true, true);
}

fn first_colour_edit_redraws(reload: bool) {
    first_colour_edit_redraws_named(reload, false);
}

fn first_colour_edit_redraws_named(reload: bool, nameless: bool) {
    use document::types::Color;
    let (app, handle) = fixture("x");
    // One file per variant: the tests run in parallel and removed each other's file.
    let path = std::env::temp_dir().join(format!(
        "ocs_tblcol_{}_{}_{}.dxf",
        std::process::id(),
        reload as u8,
        nameless as u8
    ));
    let _ = std::fs::remove_file(&path);
    crate::io::save(&app.tabs[app.active_tab].scene.session.document, &path).unwrap();
    let mut app = if reload { OpenCADStudio::new_for_test() } else { app };
    let p = path.to_string_lossy().replace('\\', "\\\\");
    if reload {
        let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#));
        assert_eq!(opened["ok"], true, "{}", opened["error"]);
    }
    let i = app.active_tab;
    let handle = {
        let doc = &app.tabs[i].scene.session.document;
        doc.entities()
            .find_map(|e| match e {
                EntityType::Table(t) => Some(t.common.handle),
                _ => None,
            })
            .unwrap_or(handle)
    };
    if nameless {
        if let Some(EntityType::Table(t)) =
            app.tabs[i].scene.session.document.get_entity_mut(handle)
        {
            t.block_name.clear();
        }
    }
    app.tabs[i]
        .scene
        .select_table_cells(crate::scene::TableCellSelection {
            table: handle,
            anchor: (0, 0),
            end: (0, 0),
        });
    app.refresh_properties();
    let row = app.tabs[i]
        .properties
        .sections
        .iter()
        .flat_map(|section| &section.props)
        .find(|property| property.field == "tbl_cell_content_color")
        .cloned()
        .expect("Text color row");
    let before: Vec<[f32; 4]> = app.tabs[i]
        .scene
        .entity_wires()
        .iter()
        .filter(|wire| wire.name == handle.value().to_string())
        .flat_map(|wire| table_wire_colors(wire))
        .collect();
    let _ = app.set_property_value(row, &serde_json::json!(3)).unwrap();
    app.finish_pending_history(i);
    let _ = std::fs::remove_file(&path);
    let green = crate::display::tess_util::aci_to_rgba(&Color::Index(3));
    let drawn = |app: &OpenCADStudio| -> Vec<[f32; 4]> {
        let name = handle.value().to_string();
        app.tabs[app.active_tab]
            .scene
            .entity_wires()
            .iter()
            .filter(|wire| wire.name.starts_with(&name))
            .flat_map(|wire| table_wire_colors(wire))
            .collect()
    };
    let after = drawn(&app);
    assert!(
        after.iter().any(|c| (c[0] - green[0]).abs() < 1e-3
            && (c[1] - green[1]).abs() < 1e-3
            && (c[2] - green[2]).abs() < 1e-3),
        "no wire of the table is drawn in the new colour; before {before:?}, after {after:?}"
    );
}

/// Every colour a table wire is drawn with: the stroke colour, the raw colour
/// and the colour of each glyph vertex.
fn table_wire_colors(wire: &crate::display::wire_model::WireModel) -> Vec<[f32; 4]> {
    let mut colors = vec![wire.color];
    colors.extend(wire.text_verts.iter().map(|v| v.color));
    colors
}

/// A table made shorter than its text, by the bottom arrow or by the Table
/// height property, keeps every row high enough for its wrapped lines: the
/// rows grow back instead of sliding under the texts of their neighbours.
#[test]
fn a_table_made_shorter_keeps_its_rows_as_high_as_their_text() {
    let long = "word ".repeat(40);
    let heights = |app: &OpenCADStudio, handle: Handle| -> Vec<f64> {
        match app.tabs[app.active_tab]
            .scene
            .session
            .document
            .get_entity(handle)
        {
            Some(EntityType::Table(table)) => table.rows.iter().map(|row| row.height).collect(),
            _ => panic!("table"),
        }
    };
    let needed = {
        let (app, handle) = fixture(&long);
        let document = &app.tabs[app.active_tab].scene.session.document;
        let Some(EntityType::Table(table)) = document.get_entity(handle) else {
            panic!("table")
        };
        let mut table = (**table).clone();
        for row in &mut table.rows {
            row.height = 1.0e-6;
        }
        crate::entities::table::settle_table(&mut table, document);
        table.rows.iter().map(|row| row.height).collect::<Vec<_>>()
    };
    let fits = |found: &[f64], how: &str| {
        for (row, (height, need)) in found.iter().zip(&needed).enumerate() {
            assert!(
                *height >= need - 1e-6,
                "{how}: row {row} is {height} high, its text needs {need}"
            );
        }
        assert!(
            found.iter().sum::<f64>() < 30.0,
            "{how}: the table got shorter"
        );
    };

    let (mut app, handle) = fixture(&long);
    let i = app.active_tab;
    let dragged = app.perform_grip_drag(i, handle, 2, [0.0, -0.5, 0.0]);
    assert!(dragged.is_ok(), "the drag was refused");
    fits(&heights(&app, handle), "grip");
    app.undo_active_tab();
    assert_eq!(
        heights(&app, handle),
        [10.0; 3],
        "one undo brings the rows back"
    );

    let (mut app, handle) = fixture(&long);
    app.automation_op(&format!(
        r#"{{"op":"select","handles":["{:X}"]}}"#,
        handle.value()
    ));
    app.refresh_properties();
    let _ = app.update(Message::Prop(crate::ui::properties::PropMsg::GeomInput {
        field: "tbl_height",
        value: "0.5".to_owned(),
    }));
    let _ = app.update(Message::Prop(crate::ui::properties::PropMsg::GeomCommit(
        "tbl_height",
    )));
    fits(&heights(&app, handle), "property");
}

/// The fixture's document saved as a DWG and opened again.
fn reopened_from_dwg(app: &OpenCADStudio, name: &str) -> (OpenCADStudio, Handle) {
    let path = std::env::temp_dir().join(format!("ocs_{name}_{}.dwg", std::process::id()));
    let _ = std::fs::remove_file(&path);
    crate::io::save(&app.tabs[app.active_tab].scene.session.document, &path).unwrap();
    let mut app = OpenCADStudio::new_for_test();
    let p = path.to_string_lossy().replace('\\', "\\\\");
    let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#));
    let _ = std::fs::remove_file(&path);
    assert_eq!(opened["ok"], true, "{}", opened["error"]);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let handle = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .find_map(|e| match e {
            EntityType::Table(t) => Some(t.common.handle),
            _ => None,
        })
        .expect("the table");
    (app, handle)
}

/// A table drawn from the picture of its file snaps where its borders meet,
/// and at nothing else: no middles, no text insertion points.
#[test]
fn a_table_drawn_from_its_picture_snaps_where_its_borders_meet() {
    use crate::display::wire_model::SnapHint;
    let (app, _) = fixture("x");
    let (app, handle) = reopened_from_dwg(&app, "picture_snaps");
    let scene = &app.tabs[app.active_tab].scene;
    assert!(
        table_in(&scene.session.document, handle).block_record_handle.is_some(),
        "the table is drawn from its picture"
    );
    let name = handle.value().to_string();
    let wires = scene.entity_wires();
    let mut points: Vec<(i64, i64)> = Vec::new();
    for wire in wires.iter().filter(|wire| wire.name == name) {
        assert!(wire.key_vertices.is_empty(), "segment middles are read from these");
        for (point, hint) in wire.iter_snap_points() {
            assert!(matches!(hint, SnapHint::Endpoint), "{hint:?} at {point}");
            points.push((point.x.round() as i64, -point.y.round() as i64));
        }
    }
    points.sort_unstable();
    let corners: Vec<(i64, i64)> = (0..=4)
        .flat_map(|column| (0..=3).map(move |row| (column * 20, row * 10)))
        .collect();
    assert_eq!(points, corners);
}

/// A word wider than its cell wraps while it is typed as it does in the
/// finished table; an ordinary MTEXT still lets it run past its width.
#[test]
fn a_long_word_wraps_in_the_cell_editor_as_in_the_table() {
    let lines = |app: &OpenCADStudio| {
        let mut tops: Vec<i64> = app
            .mtext_editor
            .as_ref()
            .unwrap()
            .glyph_boxes
            .iter()
            .map(|b| (b.local[1] * 1000.0).round() as i64)
            .collect();
        tops.sort_unstable();
        tops.dedup();
        tops.len()
    };
    let word = "ABCDEFGHIJ".repeat(40);
    let (mut app, handle) = fixture(&word);
    start(&mut app, handle);
    assert!(lines(&app) > 1, "the long word stayed on one line");
    app.rebuild_mtext_preview();
    assert!(lines(&app) > 1, "a rebuild put the word back on one line");
    let template = app.table_edit_ui.table_cell_editor.as_ref().unwrap().picture.text.clone();
    app.mtext_cancel();
    app.open_mtext_editor(DVec3::ZERO, None, &word, template.height, Some(template));
    assert_eq!(lines(&app), 1, "an ordinary MTEXT must not break a word");
}

/// How far the glyphs of a table reach right and down from its corner.
fn glyph_reach(app: &OpenCADStudio, handle: Handle) -> (f64, f64) {
    let document = &app.tabs[app.active_tab].scene.session.document;
    drawn_glyphs(document, table_in(document, handle))
        .iter()
        .fold((0.0, 0.0), |(x, y), g| (f64::max(x, g[0]), f64::max(y, -g[1])))
}

/// A long word typed in a table that came from a DWG stays in its cell, and
/// the row grows to hold its lines, at once and after the drawing is saved and
/// opened again.
#[test]
fn a_long_word_typed_in_a_table_from_a_dwg_stays_in_its_cell() {
    let (mut app, handle) = fixture("x");
    let i = app.active_tab;
    if let Some(EntityType::Table(t)) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
        t.cell_mut(0, 1).unwrap().set_text("");
    }
    let (mut app, handle) = reopened_from_dwg(&app, "longword_a");
    start(&mut app, handle);
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("ABCDEFGHIJ".repeat(40))));
    assert!(app.commit_table_cell_editor());
    let height = |app: &OpenCADStudio, handle| {
        table_in(&app.tabs[app.active_tab].scene.session.document, handle).rows[0].height
    };
    let row = height(&app, handle);
    let (right, bottom) = glyph_reach(&app, handle);
    assert!(row > 10.0, "the row kept its height {row}");
    assert!(right <= 20.0, "the text runs {right} past its 20 wide cell");
    assert!(bottom <= row, "the text ends {bottom} down in a row {row} high");

    let (app, handle) = reopened_from_dwg(&app, "longword_b");
    let row = height(&app, handle);
    let (right, bottom) = glyph_reach(&app, handle);
    assert!(right <= 20.0, "after reopening the text runs {right} past its cell");
    assert!(bottom <= row, "after reopening the text ends {bottom} down in a row {row} high");
}
