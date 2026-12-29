//! Up and Down in the lists of the block and attribute dialogs after a click
//! in them.

use crate::app::{ArrowKey, Message, ModalKind, OpenCADStudio};
use crate::ui::list_keys::{ListKeys, ListView};
use crate::ui::messages::{BlockCycleMsg, BlockEditMsg, BlockWindowsMsg};
use crate::ui::window::attman_dialog::{self, AttManMsg};
use crate::ui::window::attribute_editor::{self, AttrAnswer, AttrField, AttrMsg, AttrTab};
use crate::ui::window::block_visibility::Action;
use crate::ui::window::{block_cycle_order, block_edit_picker, block_visibility};
use document::entities::{AttributeDefinition, AttributeEntity, Insert, Line};
use document::types::Vector3;
use document::EntityType;

/// One dialog, as the tests that hold for each of them drive it.
struct Dialog {
    name: &'static str,
    /// A drawing with the dialog open on a list of this many rows.
    open: fn(usize) -> OpenCADStudio,
    /// What a click on the row sends.
    click: fn(&OpenCADStudio, usize) -> Message,
    selected: fn(&OpenCADStudio) -> Option<usize>,
    keys: fn(&OpenCADStudio) -> ListKeys,
    /// What typing in each of the dialog's fields sends.
    typing: fn() -> Vec<Message>,
    scrolled: fn(ListView) -> Message,
    id: fn() -> iced::widget::Id,
    /// A text only the row shows.
    row_text: fn(&OpenCADStudio, usize) -> String,
    /// Heading rows that scroll with the list.
    header: usize,
}

const DIALOGS: [Dialog; 5] = [
    Dialog {
        name: "Block Attribute Manager",
        open: open_attman,
        click: |_, index| Message::AttMan(AttManMsg::Select(index)),
        selected: |app| app.attribute_dialogs.attman.as_ref().unwrap().selected,
        keys: |app| app.attribute_dialogs.attman.as_ref().unwrap().list_keys,
        typing: || {
            [
                AttManMsg::Tag("TYPED".into()),
                AttManMsg::Prompt("typed".into()),
                AttManMsg::Default("typed".into()),
                AttManMsg::Height("2".into()),
                AttManMsg::Rotation("2".into()),
                AttManMsg::Width("2".into()),
                AttManMsg::Oblique("2".into()),
                AttManMsg::Boundary("2".into()),
            ]
            .map(Message::AttMan)
            .to_vec()
        },
        scrolled: |view| Message::AttMan(AttManMsg::ListScrolled(view)),
        id: attman_dialog::list_id,
        row_text: |_, index| format!("ROW{index}"),
        header: 0,
    },
    Dialog {
        name: "Enhanced Attribute Editor",
        open: open_attribute_editor,
        click: |_, index| Message::Attr(AttrMsg::EditorSelect(index)),
        selected: |app| Some(app.attribute_editor.attr_editor_selected),
        keys: |app| app.attribute_editor.attr_editor_list_keys,
        typing: || {
            [
                AttrMsg::EditorInput {
                    idx: 0,
                    value: "typed".into(),
                },
                AttrMsg::EditorTemplate {
                    idx: 0,
                    template: "typed".into(),
                },
                AttrMsg::EditorHeight("2".into()),
                AttrMsg::EditorRotation("2".into()),
                AttrMsg::EditorWidth("2".into()),
                AttrMsg::EditorOblique("2".into()),
                AttrMsg::EditorBoundary("2".into()),
            ]
            .map(Message::Attr)
            .to_vec()
        },
        scrolled: |view| Message::Attr(AttrMsg::EditorListScrolled(view)),
        id: attribute_editor::list_id,
        row_text: |_, index| format!("ROW{index}"),
        header: 0,
    },
    Dialog {
        name: "Grip Cycle Order",
        open: open_cycle_order,
        click: |_, index| Message::BlockCycle(BlockCycleMsg::Select(index)),
        selected: |app| cycle(app).selected,
        keys: |app| cycle(app).list_keys,
        typing: Vec::new,
        scrolled: |view| Message::BlockCycle(BlockCycleMsg::ListScrolled(view)),
        id: block_cycle_order::list_id,
        row_text: |app, index| cycle(app).rows[index].name.clone(),
        header: 1,
    },
    Dialog {
        name: "Visibility States",
        open: open_visibility,
        click: |_, index| visibility_message(Action::Select(index)),
        selected: |app| Some(visibility(app).selected),
        keys: |app| visibility(app).list_keys,
        typing: || vec![visibility_message(Action::Name("typed".into()))],
        scrolled: |view| visibility_message(Action::ListScrolled(view)),
        id: block_visibility::list_id,
        row_text: |app, index| visibility(app).edited.states[index].name.clone(),
        header: 0,
    },
    Dialog {
        name: "Edit Block Definition",
        open: open_picker,
        click: |app, index| {
            let name = picker(app).existing_names[index].clone();
            Message::BlockEdit(BlockEditMsg::PickerSelect(name))
        },
        selected: |app| picker(app).selected(),
        keys: |app| picker(app).list_keys,
        // The name of the first row: typed, it still selects that row.
        typing: || vec![Message::BlockEdit(BlockEditMsg::PickerName("ROW00".into()))],
        scrolled: |view| Message::BlockEdit(BlockEditMsg::PickerListScrolled(view)),
        id: block_edit_picker::list_id,
        row_text: |app, index| picker(app).existing_names[index].clone(),
        header: 0,
    },
];

fn visibility_message(action: Action) -> Message {
    Message::BlockWindows(BlockWindowsMsg::Visibility(action))
}

fn cycle(app: &OpenCADStudio) -> &block_cycle_order::State {
    app.block_dialogs.block_cycle_order.as_ref().unwrap()
}

fn visibility(app: &OpenCADStudio) -> &block_visibility::State {
    app.block_dialogs.block_visibility.as_ref().unwrap()
}

fn picker(app: &OpenCADStudio) -> &block_edit_picker::State {
    app.block_dialogs.block_edit_picker.as_ref().unwrap()
}

fn drawing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

fn open_attman(rows: usize) -> OpenCADStudio {
    let mut app = drawing();
    let i = app.active_tab;
    let definitions = (0..rows)
        .map(|n| {
            EntityType::AttributeDefinition(Box::new(AttributeDefinition {
                height: 1.0 + n as f64,
                ..AttributeDefinition::new(format!("ROW{n}"), String::new(), String::new())
            }))
        })
        .collect();
    app.tabs[i]
        .scene
        .define_block_raw("TITLED", Vector3::ZERO, definitions);
    let _ = app.dispatch_command("BATTMAN");
    assert_eq!(app.active_modal, Some(ModalKind::AttMan));
    app
}

fn open_attribute_editor(rows: usize) -> OpenCADStudio {
    let mut app = drawing();
    let i = app.active_tab;
    let mut insert = Insert::new("TITLED", Vector3::ZERO);
    for n in 0..rows {
        insert.attributes.push(AttributeEntity::new(
            format!("ROW{n}"),
            format!("value {n}"),
        ));
    }
    let handle = app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(insert)));
    let _ = app.update(Message::Attr(AttrMsg::EditorOpen(handle)));
    assert_eq!(app.active_modal, Some(ModalKind::AttributeEditor));
    app
}

/// The Block Editor open on a block with one line.
fn block_editor() -> OpenCADStudio {
    let mut app = drawing();
    let i = app.active_tab;
    let line = Line::from_points(Vector3::ZERO, Vector3::UNIT_X);
    app.tabs[i]
        .scene
        .define_block_raw("EDITED", Vector3::ZERO, vec![EntityType::Line(line)]);
    let insert = Insert::new("EDITED", Vector3::ZERO);
    let reference = app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(insert)));
    let _ = app.dispatch_command(&format!("BEDIT_BEGIN:{}", reference.value()));
    app
}

fn open_cycle_order(rows: usize) -> OpenCADStudio {
    let mut app = block_editor();
    for n in 0..rows {
        let _ = app.run_command_line(&format!("BPARAMETER POINT {n},4 {n},6"));
    }
    let _ = app.dispatch_command("BCYCLEORDER");
    assert_eq!(app.active_modal, Some(ModalKind::BlockCycleOrder));
    assert_eq!(cycle(&app).rows.len(), rows);
    app
}

fn open_visibility(rows: usize) -> OpenCADStudio {
    let mut app = block_editor();
    let _ = app.run_command_line("BPARAMETER VISIBILITY 0,0");
    let target = app.block_visibility_context().unwrap().target;
    let _ = app.update(visibility_message(Action::Open(target)));
    for n in 1..rows {
        let _ = app.update(visibility_message(Action::Name(format!("State {n}"))));
        let _ = app.update(visibility_message(Action::New));
    }
    assert_eq!(visibility(&app).edited.states.len(), rows);
    app
}

fn open_picker(rows: usize) -> OpenCADStudio {
    let mut app = drawing();
    let i = app.active_tab;
    for n in 0..rows {
        let name = format!("ROW{n:02}");
        let line = Line::from_points(Vector3::ZERO, Vector3::UNIT_X);
        app.tabs[i]
            .scene
            .define_block_raw(&name, Vector3::ZERO, vec![EntityType::Line(line)]);
        let records = &mut app.tabs[i].scene.session.document.block_records;
        records.get_mut(&name).unwrap().description = format!("about {name}");
    }
    let _ = app.dispatch_command("BEDIT");
    assert_eq!(app.active_modal, Some(ModalKind::BlockEditPicker));
    assert_eq!(picker(&app).existing_names.len(), rows);
    app
}

fn arrow(app: &mut OpenCADStudio, direction: ArrowKey) {
    let _ = app.update(Message::ArrowKeyPressed {
        direction,
        shortcut: String::new(),
        extend_selection: false,
    });
}

impl Dialog {
    fn click(&self, app: &mut OpenCADStudio, index: usize) {
        let message = (self.click)(app, index);
        let _ = app.update(message);
        assert_eq!((self.selected)(app), Some(index), "{}: a click", self.name);
    }
}

#[test]
fn after_a_click_up_and_down_step_through_the_rows_and_stop_at_the_ends() {
    for dialog in &DIALOGS {
        let mut app = (dialog.open)(3);
        dialog.click(&mut app, 0);
        for expected in [1, 2, 2] {
            arrow(&mut app, ArrowKey::Down);
            assert_eq!(
                (dialog.selected)(&app),
                Some(expected),
                "{}: Down",
                dialog.name
            );
        }
        for expected in [1, 0, 0] {
            arrow(&mut app, ArrowKey::Up);
            assert_eq!(
                (dialog.selected)(&app),
                Some(expected),
                "{}: Up",
                dialog.name
            );
        }
    }
}

#[test]
fn without_a_click_in_the_list_the_arrows_do_nothing() {
    for dialog in &DIALOGS {
        let mut app = (dialog.open)(3);
        let opened = (dialog.selected)(&app);
        arrow(&mut app, ArrowKey::Down);
        arrow(&mut app, ArrowKey::Up);
        assert_eq!((dialog.selected)(&app), opened, "{}", dialog.name);
    }
}

#[test]
fn typing_in_a_field_gives_the_arrows_back_until_the_next_click() {
    for dialog in &DIALOGS {
        for typed in (dialog.typing)() {
            let mut app = (dialog.open)(3);
            let what = format!("{}: {typed:?}", dialog.name);
            dialog.click(&mut app, 0);
            let _ = app.update(typed);
            arrow(&mut app, ArrowKey::Down);
            assert_eq!((dialog.selected)(&app), Some(0), "{what}");
            dialog.click(&mut app, 0);
            arrow(&mut app, ArrowKey::Down);
            assert_eq!((dialog.selected)(&app), Some(1), "{what}, then a click");
        }
    }
}

#[test]
fn the_list_scrolls_to_the_reached_row() {
    for dialog in &DIALOGS {
        let mut app = (dialog.open)(5);
        dialog.click(&mut app, 0);
        // Rows 22 tall with 1 between, the heading row among them; two show.
        let content = (5 + dialog.header) as f32 * 23.0 - 1.0;
        let _ = app.update((dialog.scrolled)(ListView {
            offset: 0.0,
            height: 45.0,
            content,
        }));
        let offset = |app: &OpenCADStudio| (dialog.keys)(app).view.unwrap().offset;
        for _ in 0..4 {
            arrow(&mut app, ArrowKey::Down);
        }
        assert_eq!(
            offset(&app),
            content - 45.0,
            "{}: the last row",
            dialog.name
        );
        for _ in 0..4 {
            arrow(&mut app, ArrowKey::Up);
        }
        assert_eq!(
            offset(&app),
            dialog.header as f32 * 23.0,
            "{}: the first row",
            dialog.name
        );
    }
}

/// The real window: a click on the row's own widget turns the keys on, and
/// the list that scrolls has the id and reports where it is.
#[test]
fn a_click_on_the_row_in_the_window_turns_the_keys_on() {
    crate::ui::with_headless_ui(|| {
        for dialog in &DIALOGS {
            let mut app = (dialog.open)(30);
            let text = (dialog.row_text)(&app, 1);
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(1280.0, 900.0),
                app.view_main(),
            );
            assert!(ui.find((dialog.id)()).is_ok(), "{}: the id", dialog.name);
            ui.click(text.as_str())
                .unwrap_or_else(|_| panic!("{}: no row {text:?}", dialog.name));
            ui.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(
                std::time::Instant::now(),
            ))]);
            let messages: Vec<Message> = ui.into_messages().collect();
            for message in messages {
                let _ = app.update(message);
            }
            assert_eq!((dialog.selected)(&app), Some(1), "{}", dialog.name);
            let keys = (dialog.keys)(&app);
            assert!(keys.active, "{}: the keys are on", dialog.name);
            let view = keys
                .view
                .unwrap_or_else(|| panic!("{}: no scroll position", dialog.name));
            assert!(view.content > view.height, "{}: {view:?}", dialog.name);
            arrow(&mut app, ArrowKey::Down);
            assert_eq!((dialog.selected)(&app), Some(2), "{}: Down", dialog.name);
        }
    });
}

#[test]
fn a_step_in_the_attribute_manager_shows_the_rows_values_and_changes_nothing() {
    let mut app = open_attman(3);
    let _ = app.update(Message::AttMan(AttManMsg::Select(0)));
    arrow(&mut app, ArrowKey::Down);
    let state = app.attribute_dialogs.attman.as_ref().unwrap();
    assert_eq!(state.drafts.tag, "ROW1");
    assert_eq!(state.drafts.height, "2.0000");
    assert!(!state.dirty);
    let tags: Vec<&str> = state.rows.iter().map(|row| row.def.tag.as_str()).collect();
    assert_eq!(tags, ["ROW0", "ROW1", "ROW2"]);
}

#[test]
fn the_attribute_editor_steps_only_while_it_shows_the_list() {
    let mut app = open_attribute_editor(3);
    let selected = |app: &OpenCADStudio| app.attribute_editor.attr_editor_selected;
    let _ = app.update(Message::Attr(AttrMsg::EditorSelect(0)));
    for tab in [AttrTab::TextOptions, AttrTab::Properties] {
        let _ = app.update(Message::Attr(AttrMsg::EditorTab(tab)));
        arrow(&mut app, ArrowKey::Down);
        assert_eq!(selected(&app), 0, "{tab:?}");
    }
    let _ = app.update(Message::Attr(AttrMsg::EditorTab(AttrTab::Attribute)));
    arrow(&mut app, ArrowKey::Down);
    assert_eq!(selected(&app), 1, "back on the list");

    // A pending change: Select block asks first, in the list's place.
    let _ = app.update(Message::Attr(AttrMsg::EditorInput {
        idx: 1,
        value: "changed".into(),
    }));
    let _ = app.update(Message::Attr(AttrMsg::EditorSelect(1)));
    let _ = app.update(Message::Attr(AttrMsg::EditorSelectBlock));
    assert!(app.attribute_editor.attr_editor_asking);
    arrow(&mut app, ArrowKey::Down);
    assert_eq!(selected(&app), 1, "the question covers the list");
    let _ = app.update(Message::Attr(AttrMsg::EditorAnswer(AttrAnswer::Stay)));
    arrow(&mut app, ArrowKey::Down);
    assert_eq!(selected(&app), 2);
    assert_eq!(app.attribute_editor.attr_editor_rows[1].value, "changed");
}

/// A value the window cannot keep refuses a step as it refuses a click.
#[test]
fn a_step_in_the_attribute_editor_checks_the_field_it_leaves() {
    let mut app = open_attribute_editor(3);
    let _ = app.update(Message::Attr(AttrMsg::EditorSelect(0)));
    let editor = &mut app.attribute_editor;
    editor.attr_editor_rows[0].height = "abc".into();
    editor.attr_editor_editing = Some(AttrField::Height);
    arrow(&mut app, ArrowKey::Down);
    let editor = &app.attribute_editor;
    assert_eq!(editor.attr_editor_selected, 0);
    assert!(editor.attr_editor_error.is_some());
    assert_eq!(editor.attr_editor_tab, AttrTab::TextOptions);
    assert_eq!(editor.attr_editor_rows[0].height, "abc");
}

#[test]
fn a_step_in_the_attribute_editor_forgets_the_caret_as_a_click_does() {
    let mut app = open_attribute_editor(3);
    let _ = app.update(Message::Attr(AttrMsg::EditorSelect(0)));
    // A caret move alone is not typing.
    let _ = app.update(Message::Attr(AttrMsg::EditorCaret(2)));
    arrow(&mut app, ArrowKey::Down);
    assert_eq!(app.attribute_editor.attr_editor_selected, 1);
    assert_eq!(app.attribute_editor.attr_editor_caret, None);
}

#[test]
fn opening_the_attribute_editor_again_turns_the_keys_off() {
    let mut app = open_attribute_editor(3);
    let _ = app.update(Message::Attr(AttrMsg::EditorSelect(1)));
    let handle = app.attribute_editor.attr_editor_handle.unwrap();
    let _ = app.update(Message::Attr(AttrMsg::EditorCancel));
    let _ = app.update(Message::Attr(AttrMsg::EditorOpen(handle)));
    arrow(&mut app, ArrowKey::Down);
    assert_eq!(app.attribute_editor.attr_editor_selected, 0);
}

#[test]
fn a_step_in_the_cycle_order_switches_no_grip_and_keeps_the_order() {
    let mut app = open_cycle_order(3);
    let before: Vec<_> = cycle(&app)
        .rows
        .iter()
        .map(|row| (row.handle, row.enabled))
        .collect();
    let _ = app.update(Message::BlockCycle(BlockCycleMsg::Select(0)));
    arrow(&mut app, ArrowKey::Down);
    arrow(&mut app, ArrowKey::Down);
    let after: Vec<_> = cycle(&app)
        .rows
        .iter()
        .map(|row| (row.handle, row.enabled))
        .collect();
    assert_eq!(before, after);
    // A click on the checkbox of a row selects the row too.
    let _ = app.update(Message::CloseModal);
    let _ = app.dispatch_command("BCYCLEORDER");
    let enabled = cycle(&app).rows[0].enabled;
    let _ = app.update(Message::BlockCycle(BlockCycleMsg::Enable(0, !enabled)));
    arrow(&mut app, ArrowKey::Down);
    assert_eq!(cycle(&app).selected, Some(1));
}

#[test]
fn a_step_in_the_visibility_states_names_the_state_and_keeps_the_current_one() {
    let mut app = open_visibility(3);
    let current = visibility(&app).current;
    let _ = app.update(visibility_message(Action::Select(0)));
    arrow(&mut app, ArrowKey::Down);
    assert_eq!(visibility(&app).name, "State 1");
    assert_eq!(visibility(&app).current, current);
}

#[test]
fn a_step_in_the_block_list_shows_the_blocks_preview_and_description() {
    let mut app = open_picker(3);
    let _ = app.update(Message::BlockEdit(BlockEditMsg::PickerSelect(
        "ROW00".into(),
    )));
    arrow(&mut app, ArrowKey::Down);
    let state = picker(&app);
    assert_eq!(state.name, "ROW01");
    assert_eq!(state.description, "about ROW01");
    assert!(!state.preview.is_empty());
    assert_eq!(app.active_modal, Some(ModalKind::BlockEditPicker));
}
