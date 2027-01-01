//! `cui_set` with a file that CUIEXPORT wrote: what the export adds beside
//! the customization is taken out again, so it does not pile up.

use crate::app::OpenCADStudio;
use crate::ui::cui::{command::CommandDef, share, xml, CuiFile, Image, Toolbar};
use crate::ui::user_icons;
use serde_json::json;

const SHARED: &str = "<OcsShared";

fn user_with_a_toolbar() -> CuiFile {
    CuiFile {
        toolbars: vec![Toolbar {
            alias: "TB_Mine".into(),
            title: "Mine".into(),
            ..Toolbar::default()
        }],
        ..CuiFile::default()
    }
}

fn shared_with_an_alias(command: &str) -> share::Shared {
    share::Shared {
        aliases: [("QQ".to_string(), command.to_string())].into(),
        ..share::Shared::default()
    }
}

/// The text CUIEXPORT writes. Each call uses the same file name, which is
/// the group of the file, so two exports can be compared.
fn exported(app: &mut OpenCADStudio) -> String {
    let dir = tempfile::tempdir().expect("a folder");
    let path = dir.path().join("mine.cui");
    app.export_customizations_to(&path.display().to_string());
    std::fs::read_to_string(path).expect("an exported file")
}

fn restore(app: &mut OpenCADStudio, text: &str) {
    app.control_cui_set(&json!({ "value": text }))
        .expect("the file is taken");
}

/// The user's file as the `cui` read gives it.
fn user_xml(app: &OpenCADStudio) -> String {
    let read = app.control_cui(&json!({}));
    read["user"].as_str().expect("the user's file").to_string()
}

/// Export, restore and export again, twice: every export is the same file,
/// with one list of aliases.
#[test]
fn a_restored_export_is_exported_the_same_again() {
    let _file = crate::app::update::customization_file_lock();
    let mut app = OpenCADStudio::new_for_test();
    app.cui.set_user(user_with_a_toolbar());
    app.command_aliases.insert("QQ".into(), "LINE".into());

    let first = exported(&mut app);
    assert_eq!(first.matches(SHARED).count(), 1);
    for _ in 0..2 {
        restore(&mut app, &first);
        assert!(app.cui.resolved().toolbar("TB_Mine").is_some());
        assert!(!user_xml(&app).contains(SHARED), "{}", user_xml(&app));
        assert_eq!(exported(&mut app), first);
    }
    let _ = crate::ui::cui::store::save_user(&CuiFile::default());
}

/// A file that earlier restores gave two lists loses both.
#[test]
fn a_file_with_two_alias_lists_is_repaired() {
    let _file = crate::app::update::customization_file_lock();
    let mut app = OpenCADStudio::new_for_test();
    let once = share::pack(
        &user_with_a_toolbar(),
        &shared_with_an_alias("LINE"),
        "mine",
    );
    let once = xml::read(&once).expect("it reads");
    let twice = share::pack(&once, &shared_with_an_alias("PLINE"), "mine");
    assert_eq!(twice.matches(SHARED).count(), 2);

    restore(&mut app, &twice);
    assert!(app.cui.resolved().toolbar("TB_Mine").is_some());
    assert!(!user_xml(&app).contains(SHARED), "{}", user_xml(&app));
    let _ = crate::ui::cui::store::save_user(&CuiFile::default());
}

/// The pictures are in the same part of the file as the aliases: they are
/// kept in the settings folder, and the button uses the copy.
#[test]
fn the_pictures_of_a_restored_export_are_kept() {
    let _file = crate::app::update::customization_file_lock();
    let mut app = OpenCADStudio::new_for_test();
    let picture = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><path d="M0 0h8v5z"/></svg>"#;
    let user = CuiFile {
        commands: vec![CommandDef {
            id: "mine".into(),
            name: "Mine".into(),
            macro_: "^C^C_LINE".into(),
            small: Some(Image::File("from-another-computer.svg".into())),
            ..CommandDef::default()
        }],
        ..CuiFile::default()
    };
    let shared = share::Shared {
        pictures: [("from-another-computer.svg".to_string(), picture.to_vec())].into(),
        ..share::Shared::default()
    };

    restore(&mut app, &share::pack(&user, &shared, "mine"));
    let names = share::picture_names(app.cui.user());
    let [name] = names.as_slice() else {
        panic!("one picture: {names:?}");
    };
    assert_eq!(user_icons::bytes(name).as_deref(), Some(&picture[..]));
    let _ = crate::ui::cui::store::save_user(&CuiFile::default());
}
