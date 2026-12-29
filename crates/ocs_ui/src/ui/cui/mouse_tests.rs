use super::super::merge::Cui;
use super::super::xml::{read, write};
use super::super::{main_cui, CuiFile};
use super::*;

fn action(kind: &str, command: &str) -> DoubleClick {
    DoubleClick {
        kind: kind.into(),
        command: command.into(),
        ..DoubleClick::default()
    }
}

fn button(alias: &str, button: usize, command: &str) -> Vec<ButtonGroup> {
    let mut file = CuiFile::default();
    put_button(&mut file, alias, button, command);
    file.mouse_buttons
}

/// A loaded file `ET` with a command `erase` of its own.
fn partial() -> CuiFile {
    CuiFile {
        group: "ET".into(),
        commands: vec![CommandDef {
            id: "wipe".into(),
            name: "Wipe".into(),
            macro_: "^C^C_ERASE".into(),
            ..CommandDef::default()
        }],
        ..CuiFile::default()
    }
}

/// Both sections come back from a file as they were written, a kind OCS
/// does not know, a name of its own and "do nothing" included.
#[test]
fn a_file_with_mouse_actions_reads_back_the_same() {
    let named = DoubleClick {
        name: "My circle".into(),
        ..action("CIRCLE", "wipe")
    };
    let mut file = CuiFile {
        double_clicks: vec![named, action("AECC_POINT", "wipe"), action("LINE", "")],
        mouse_buttons: button("AUX2", MIDDLE, "wipe"),
        ..partial()
    };
    put_button(&mut file, "AUX3", RIGHT, "");
    let back = read(&write(&file)).expect("reads");
    let shown = |file: &CuiFile| -> Vec<(String, String, String)> {
        file.double_clicks
            .iter()
            .map(|d| (d.kind.clone(), d.name.clone(), d.command.clone()))
            .collect()
    };
    assert_eq!(shown(&back), shown(&file));
    assert_eq!(back.mouse_button("AUX2", RIGHT), None);
    assert_eq!(back.mouse_button("AUX2", MIDDLE).unwrap().command, "wipe");
    assert_eq!(back.mouse_button("AUX3", RIGHT).unwrap().command, "");
}

/// Without a name of its own an action is called after its kind, also read
/// back from a file, where that name is written out.
#[test]
fn an_action_without_a_name_is_called_after_its_kind() {
    let file = CuiFile {
        double_clicks: vec![action("CIRCLE", "wipe")],
        ..partial()
    };
    let text = write(&file);
    assert!(text.contains("<Name>Circle</Name>"), "{text}");
    let back = read(&text).expect("reads");
    assert_eq!(back.double_click("CIRCLE").unwrap().name, "");
}

/// Every action OCS comes with is for a kind it knows, and its buttons open
/// the snap menu.
#[test]
fn the_shipped_actions_are_complete() {
    let main = main_cui();
    assert!(main.double_clicks.len() > 50);
    let kinds: Vec<&str> = all_kinds().collect();
    for action in &main.double_clicks {
        assert!(kinds.contains(&action.kind.as_str()), "{}", action.kind);
    }
    for group in &main.mouse_buttons {
        assert!(GROUPS.contains(&group.alias.as_str()));
        for slot in group.slots.iter().filter(|s| !s.command.is_empty()) {
            let command = main.command(&slot.command).expect(&slot.command);
            assert!(opens_snap_menu(&command.macro_));
        }
    }
}

/// The user's action goes before OCS's, "do nothing" too; a loaded file
/// only fills a kind that has none.
#[test]
fn a_loaded_file_only_fills_what_is_free() {
    let free = "AECC_POINT";
    let user = CuiFile {
        double_clicks: vec![action("LINE", "")],
        ..CuiFile::default()
    };
    let loaded = CuiFile {
        double_clicks: vec![
            action("LINE", "wipe"),
            action("CIRCLE", "wipe"),
            action(free, "wipe"),
        ],
        mouse_buttons: button("AUX2", RIGHT, "wipe"),
        ..partial()
    };
    let cui = Cui::new(main_cui().clone(), vec![loaded], user);
    let resolved = cui.resolved();
    assert_eq!(resolved.double_click("LINE").unwrap().command, "");
    assert_eq!(
        resolved.double_click("CIRCLE").unwrap().command,
        main_cui().double_click("CIRCLE").unwrap().command
    );
    assert_eq!(resolved.double_click(free).unwrap().command, "ET:wipe");
    assert_eq!(
        resolved.mouse_button("AUX2", RIGHT).unwrap().command,
        "snapmenu"
    );
}

/// A macro of a loaded file OCS cannot run (a grip menu) counts as none:
/// the right button keeps its shortcut menu.
#[test]
fn a_macro_ocs_cannot_run_counts_as_no_command() {
    let mut loaded = partial();
    loaded.commands[0].macro_ = "$M=$(if,$(eq,$(getvar,GRIPS),1),$P0=GRIPS $P0=*)".into();
    loaded.mouse_buttons = button("AUX1", RIGHT, "wipe");
    let cui = Cui::new(main_cui().clone(), vec![loaded], CuiFile::default());
    let slot = cui.resolved().mouse_button("AUX1", RIGHT);
    assert!(slot.is_none_or(|slot| slot.command.is_empty()));
    // Another program's way to open the snap menu is OCS's Snap Menu.
    assert!(opens_snap_menu("$P0=SNAP $P0=*"));
}

#[test]
fn a_key_name_finds_its_button() {
    assert_eq!(button_of_key("RIGHTCLICK"), Some(("AUX1", RIGHT)));
    assert_eq!(button_of_key("CTRL+RIGHTCLICK"), Some(("AUX3", RIGHT)));
    assert_eq!(
        button_of_key("ctrl+shift+middleclick"),
        Some(("AUX4", MIDDLE))
    );
    assert_eq!(button_of_key("ALT+RIGHTCLICK"), None);
    assert_eq!(button_of_key("CTRL+R"), None);
}
