use super::*;
use crate::ui::cui::command::CommandDef;
use crate::ui::cui::merge::Cui;
use crate::ui::cui::ribbon::{PanelItem, PanelRow, RibbonPanelDef, RibbonTabDef};
use crate::ui::cui::{main_cui, Flyout, MenuItem, Tool, Toolbar, WorkspaceToolbar};

fn tool(cmd: &str) -> ToolbarItem {
    ToolbarItem::Tool(Tool {
        cmd: cmd.into(),
        ..Tool::default()
    })
}

fn flyout(target: &str) -> ToolbarItem {
    ToolbarItem::Flyout(Flyout {
        target: target.into(),
        ..Flyout::default()
    })
}

fn own(id: &str) -> CommandDef {
    CommandDef {
        id: id.into(),
        name: id.into(),
        macro_: format!("^C^C_{id}"),
        ..CommandDef::default()
    }
}

fn bar(alias: &str, items: Vec<ToolbarItem>) -> Toolbar {
    Toolbar {
        alias: alias.into(),
        title: alias.into(),
        items,
        ..Toolbar::default()
    }
}

/// An empty partial file ET is loaded over the user's `user`.
fn setup(user: CuiFile) -> Cui {
    let partial = CuiFile {
        group: "ET".into(),
        ..CuiFile::default()
    };
    let mut cui = Cui::new(main_cui().clone(), vec![partial], user);
    cui.set_shipped_tabs(
        main_cui()
            .ribbon_tabs
            .iter()
            .map(|t| t.alias.clone())
            .collect(),
    );
    cui
}

fn put(cui: &mut Cui, what: What) -> Taken {
    let mut user = cui.user().clone();
    let mut partials = cui.partials().to_vec();
    let files = Files {
        user: &mut user,
        partials: &mut partials,
    };
    let taken = take(files, cui.main(), cui.resolved(), &what, "ET").expect("goes in");
    cui.set_edited(user, partials);
    taken
}

/// The partial file as a fresh OCS reads it, with nothing of the user's.
fn elsewhere(cui: &Cui) -> Cui {
    let text = crate::ui::cui::xml::write(&cui.partials()[0]);
    let file = crate::ui::cui::xml::read(&text).expect("reads");
    Cui::new(main_cui().clone(), vec![file], CuiFile::default())
}

/// A double-click action for a kind OCS has none for, with a command of the
/// user's own: both go, and work where only the file is loaded.
#[test]
fn a_double_click_moves_with_its_command() {
    let mut cui = setup(CuiFile {
        commands: vec![CommandDef {
            macro_: "^C^C_ERASE".into(),
            ..own("mine")
        }],
        double_clicks: vec![crate::ui::cui::mouse::DoubleClick {
            kind: "AECC_POINT".into(),
            name: "My point".into(),
            command: "mine".into(),
            ..Default::default()
        }],
        ..CuiFile::default()
    });
    let taken = put(&mut cui, What::DoubleClick("AECC_POINT".into()));
    assert_eq!(taken.alias, "ET:AECC_POINT");
    assert!(cui.user().double_clicks.is_empty());
    for cui in [&cui, &elsewhere(&cui)] {
        let action = cui.resolved().double_click("AECC_POINT").expect("kept");
        assert_eq!(action.name, "My point");
        let command = cui.resolved().command(&action.command).expect("there");
        assert_eq!(command.macro_, "^C^C_ERASE");
    }
}

#[test]
fn a_toolbar_moves_with_its_commands_and_flyouts() {
    let shown = |alias: &str| WorkspaceToolbar {
        alias: alias.into(),
        ..WorkspaceToolbar::default()
    };
    let mut cui = setup(CuiFile {
        commands: vec![own("mine"), own("inner"), own("both")],
        toolbars: vec![
            bar(
                "TB_Mine",
                vec![
                    tool("mine"),
                    tool("both"),
                    flyout("TB_Inner"),
                    flyout("TB_Shared"),
                ],
            ),
            bar("TB_Inner", vec![tool("inner")]),
            bar("TB_Shared", vec![tool("both")]),
            bar("TB_Other", vec![tool("both"), flyout("TB_Shared")]),
        ],
        workspaces: vec![Workspace {
            toolbars: vec![shown("TB_Mine")],
            ..Workspace::named("Mine", "wsMine")
        }],
        ..CuiFile::default()
    });
    let taken = put(&mut cui, What::Toolbar("TB_Mine".into()));
    assert_eq!(taken.alias, "ET:TB_Mine");

    // What only it used is gone from the user's file; the rest stays.
    let user: Vec<&str> = cui.user().toolbars.iter().map(|t| &*t.alias).collect();
    assert_eq!(user, ["TB_Shared", "TB_Other"]);
    let commands: Vec<&str> = cui.user().commands.iter().map(|c| &*c.id).collect();
    assert_eq!(commands, ["both"]);
    let mine = cui.resolved().workspace("Mine").expect("mine");
    assert_eq!(mine.toolbars[0].alias, "ET:TB_Mine");

    // All of it is in the file.
    let fresh = elsewhere(&cui);
    let toolbar = fresh.resolved().toolbar("ET:TB_Mine").expect("toolbar");
    for item in &toolbar.items {
        match item {
            ToolbarItem::Tool(tool) => assert!(fresh.resolved().command(&tool.cmd).is_some()),
            ToolbarItem::Flyout(f) => assert!(fresh.resolved().toolbar(&f.target).is_some()),
            _ => {}
        }
    }
    assert_eq!(toolbar.items.len(), 4);
}

#[test]
fn a_toolbar_of_ocs_is_copied() {
    let mut cui = setup(CuiFile::default());
    let from = main_cui().toolbars[0].alias.clone();
    let taken = put(&mut cui, What::Toolbar(from.clone()));
    assert!(taken.toolbars.is_empty());
    assert!(cui.user() == &CuiFile::default());
    let copy = cui.resolved().toolbar(&taken.alias).expect("copy");
    let original = cui.resolved().toolbar(&from).expect("original");
    assert_eq!(copy.items.len(), original.items.len());
}

#[test]
fn a_moved_menu_stays_in_the_menu_bar() {
    let menu = |alias: &str, items: Vec<MenuItem>| Menu {
        alias: alias.into(),
        title: alias.into(),
        items,
        ..Menu::default()
    };
    let item = MenuItem::Item(Tool {
        cmd: "mine".into(),
        ..Tool::default()
    });
    let mut cui = setup(CuiFile {
        commands: vec![own("mine")],
        menus: vec![menu(
            "MN_Mine",
            vec![MenuItem::Sub(menu("MN_Sub", vec![item]))],
        )],
        workspaces: vec![Workspace::named("All", "wsAll")],
        ..CuiFile::default()
    });
    let shown = |cui: &Cui, name: &str, alias: &str| {
        let workspace = cui.resolved().workspace(name).expect("workspace");
        workspace.shown_menus().expect("a list").contains(&alias)
    };
    let names: Vec<String> = cui
        .resolved()
        .workspaces
        .iter()
        .map(|w| w.name.clone())
        .collect();
    let before: Vec<bool> = names.iter().map(|n| shown(&cui, n, "MN_Mine")).collect();
    assert!(shown(&cui, "All", "MN_Mine"));
    put(&mut cui, What::Menu("MN_Mine".into()));
    let after: Vec<bool> = names.iter().map(|n| shown(&cui, n, "ET:MN_Mine")).collect();
    assert_eq!(before, after);
    assert!(cui.user().menus.is_empty() && cui.user().commands.is_empty());
    assert!(elsewhere(&cui).resolved().menu("ET:MN_Mine").is_some());
}

/// An own ribbon tab with an own panel that runs an own command.
fn ribbon() -> CuiFile {
    CuiFile {
        commands: vec![own("mine")],
        ribbon_panels: vec![RibbonPanelDef {
            alias: "RP_Mine".into(),
            title: "Mine".into(),
            rows: vec![PanelRow {
                items: vec![PanelItem::Button {
                    tool: Tool {
                        cmd: "mine".into(),
                        ..Tool::default()
                    },
                    style: Default::default(),
                }],
                ..Default::default()
            }],
            ..RibbonPanelDef::default()
        }],
        ribbon_tabs: vec![RibbonTabDef {
            alias: "RT_Mine".into(),
            title: "Mine".into(),
            panels: vec!["RP_Mine".into()],
            ..RibbonTabDef::default()
        }],
        workspaces: vec![Workspace::named("All", "wsAll")],
        ..CuiFile::default()
    }
}

#[test]
fn a_moved_ribbon_tab_still_shows_with_its_panel() {
    let mut cui = setup(ribbon());
    put(&mut cui, What::Tab("RT_Mine".into()));
    let user = cui.user();
    assert!(user.ribbon_tabs.is_empty() && user.ribbon_panels.is_empty());
    assert!(user.commands.is_empty());
    let all = cui.resolved().workspace("All").expect("all");
    let tabs = all.ribbon_tabs.as_ref().expect("written out");
    assert!(tabs.iter().any(|t| t.id == "ET:RT_Mine" && t.display));
    // OCS's own tabs are still in it.
    assert!(tabs.iter().any(|t| t.id == "rtInsert" && t.display));
    let fresh = elsewhere(&cui);
    let tab = fresh.resolved().ribbon_tab("ET:RT_Mine").expect("tab");
    assert_eq!(tab.panels, ["ET:RP_Mine"]);
    assert!(fresh.resolved().ribbon_panel("ET:RP_Mine").is_some());
}

#[test]
fn a_workspace_is_copied_with_what_it_shows() {
    let mut user = ribbon();
    user.toolbars = vec![bar("TB_Mine", vec![tool("mine")])];
    user.workspaces[0].toolbars = vec![WorkspaceToolbar {
        alias: "TB_Mine".into(),
        ..WorkspaceToolbar::default()
    }];
    let mut cui = setup(user);
    let before = cui.user().clone();
    let taken = put(
        &mut cui,
        What::Workspace {
            name: "All".into(),
            title: "Office".into(),
        },
    );
    assert_eq!(taken.alias, "Office");
    assert!(cui.user() == &before, "the user's own stays as it is");
    let fresh = elsewhere(&cui);
    let office = fresh.resolved().workspace("Office").expect("office");
    assert_eq!(office.toolbars[0].alias, "ET:TB_Mine");
    let tabs = office.ribbon_tabs.as_ref().expect("listed");
    assert!(tabs.iter().any(|t| t.id == "ET:RT_Mine"));
    assert!(office.menus.as_ref().is_some_and(|m| !m.is_empty()));
    assert!(fresh.resolved().toolbar("ET:TB_Mine").is_some());
}

/// A toolbox of OCS is copied with all its commands, once.
#[test]
fn a_toolbox_of_ocs_is_copied_whole() {
    let mut cui = setup(CuiFile::default());
    let name = main_cui().toolboxes[0].name.clone();
    let count = main_cui().toolbox_tools(&name).len();
    for _ in 0..2 {
        put(&mut cui, What::Toolbox(name.clone()));
        let there = elsewhere(&cui);
        let tools = there.resolved().toolbox_tools(&format!("ET:{name}"));
        assert_eq!(tools.len(), count);
        assert!(tools.iter().all(|c| c.id.starts_with("ET:")));
    }
    assert_eq!(cui.resolved().toolbox_tools(&name).len(), count);
}

/// A command of the user's own moves, but one a toolbar uses stays there
/// and is copied.
#[test]
fn a_command_in_use_is_copied_and_another_moves() {
    let mut cui = setup(CuiFile {
        commands: vec![own("used"), own("free")],
        toolbars: vec![bar("TB_Mine", vec![tool("used")])],
        ..CuiFile::default()
    });
    put(&mut cui, What::Command("used".into()));
    put(&mut cui, What::Command("free".into()));
    let left: Vec<_> = cui.user().commands.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(left, ["used"]);
    assert_eq!(elsewhere(&cui).partials()[0].commands.len(), 2);
}
