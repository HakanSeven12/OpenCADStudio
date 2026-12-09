use super::*;

// ── API v53: right-click menu entries of plugins that own the selection ──

use super::double_click::app_with_owned_hatch;
use crate::app::Message;
use crate::ui::messages::ContextMenuMsg;
use crate::ui::popup::context_menu::{MenuAction, MenuRow};
use document::types::Vector3;

// The tests' stand-in owner of an XDATA app: its app, plugin id, entries
// and answer; and the picks it was handed, as (entry, handles).
thread_local! {
    pub(in crate::app::plugin_host) static TEST_CONTEXT_MENU_OWNER: std::cell::RefCell<
        Option<(String, String, Vec<(String, String)>, bool)>,
    > = const { std::cell::RefCell::new(None) };
    pub(in crate::app::plugin_host) static TEST_CONTEXT_MENU_PICKS:
        std::cell::RefCell<Vec<(String, Vec<Handle>)>> =
            const { std::cell::RefCell::new(Vec::new()) };
}

/// The plugin rows of the right-click menu, as (label, action).
fn plugin_items(app: &OpenCADStudio) -> Vec<(String, MenuAction)> {
    app.current_context_menu()
        .rows
        .into_iter()
        .filter_map(|row| match row {
            MenuRow::Item(item) if matches!(item.action, MenuAction::Plugin { .. }) => {
                Some((item.label, item.action))
            }
            _ => None,
        })
        .collect()
}

/// With an entity of a plugin's XDATA app selected, the right-click menu
/// ends with that plugin's declared entries, after a separator and after
/// the user's customised rows, and not in the list the menu editor offers.
/// Picking one hands the entry and the selected entities the plugin owns
/// to the plugin, leaving out a plain line selected with them. Nothing
/// selected, or an entity of another app, shows no plugin entries.
#[test]
fn a_plugin_adds_its_entries_to_the_right_click_menu_of_its_entities() {
    for (app_name, select, shown) in [
        ("OWNERAPP", true, true),
        ("OWNERAPP", false, false),
        ("OTHERAPP", true, false),
    ] {
        let (mut app, handle, _) = app_with_owned_hatch(app_name);
        let i = app.active_tab;
        if select {
            let line = app.tabs[i]
                .scene
                .add_entity(EntityType::Line(Line::from_points(
                    Vector3::new(20.0, 0.0, 0.0),
                    Vector3::new(30.0, 0.0, 0.0),
                )));
            app.tabs[i].scene.select_entity(line, true);
            app.tabs[i].scene.select_entity(handle, true);
        }
        TEST_CONTEXT_MENU_OWNER.with(|owner| {
            *owner.borrow_mut() = Some((
                "OWNERAPP".to_owned(),
                "ownerplugin".to_owned(),
                vec![("edit".to_owned(), "Edit owned".to_owned())],
                true,
            ));
        });
        TEST_CONTEXT_MENU_PICKS.with(|picks| picks.borrow_mut().clear());

        let items = plugin_items(&app);
        let edit = MenuAction::Plugin {
            plugin: "ownerplugin".to_owned(),
            entry: "edit".to_owned(),
        };
        if !shown {
            assert!(items.is_empty(), "{app_name}, selected {select}: {items:?}");
            TEST_CONTEXT_MENU_OWNER.with(|owner| *owner.borrow_mut() = None);
            continue;
        }
        assert_eq!(items, [("Edit owned".to_owned(), edit.clone())]);
        let rows = app.current_context_menu().rows;
        let n = rows.len();
        assert!(
            matches!(rows[n - 2], MenuRow::Separator),
            "the group starts with a separator"
        );
        assert!(
            matches!(&rows[n - 1], MenuRow::Item(item) if item.action == edit),
            "the group ends the menu"
        );
        let editor_rows = app.uncustomized_context_menu().rows;
        let is_plugin_row = |row: &MenuRow| match row {
            MenuRow::Item(item) => matches!(item.action, MenuAction::Plugin { .. }),
            _ => false,
        };
        assert!(!editor_rows.iter().any(is_plugin_row));

        let _ = app.update(Message::ContextMenu(ContextMenuMsg::Pick(edit)));
        let picks = TEST_CONTEXT_MENU_PICKS.with(|picks| picks.borrow().clone());
        TEST_CONTEXT_MENU_OWNER.with(|owner| *owner.borrow_mut() = None);
        assert_eq!(picks, [("edit".to_owned(), vec![handle])]);
    }
}
