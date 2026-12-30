//! Checks on the shipped customization file. That its commands exist is
//! checked with the whole registry in `src/ui_tests/cui_main.rs`.

use std::collections::BTreeSet;

use super::ribbon::{PanelItem, PanelRow};
use super::*;

/// The shipped file with its places filled from their commands.
fn main() -> CuiFile {
    let mut file = xml::read(MAIN_CUI).expect("the shipped customization file reads");
    command::resolve(&mut file);
    file
}

fn every_tool(file: &CuiFile) -> Vec<(&str, &Tool)> {
    let mut out = Vec::new();
    for toolbar in &file.toolbars {
        for item in &toolbar.items {
            if let ToolbarItem::Tool(tool) = item {
                out.push((toolbar.alias.as_str(), tool));
            }
        }
    }
    if let Some(qat) = &file.qat {
        for item in &qat.items {
            if let ToolbarItem::Tool(tool) = item {
                out.push(("qat", tool));
            }
        }
    }
    out
}

#[test]
fn the_shipped_file_reads_and_writes_back_unchanged() {
    let raw = xml::read(MAIN_CUI).expect("reads");
    assert_eq!(raw.group, "OCS");
    assert!(raw.extra.is_empty(), "unknown elements: {:?}", raw.extra);
    assert_eq!(xml::read(&xml::write(&raw)).expect("reads back"), raw);
    assert_eq!(*main_cui(), main());
}

/// Every title the shipped file shows has a key in the locale catalogs, or
/// it stays English in every language. A new title needs an entry in
/// `crates/ocs_base/src/locale_catalog.rs` and in each
/// `locales/<tag>/opencadstudio.ftl` (see the Translating wiki page).
#[test]
fn every_title_can_be_translated() {
    fn menu(item: &MenuItem, titles: &mut BTreeSet<String>) {
        match item {
            MenuItem::Item(tool) => {
                titles.insert(crate::ui::menu_bar::plain_title(&tool.title));
            }
            MenuItem::Sub(sub) => {
                titles.insert(crate::ui::menu_bar::plain_title(&sub.title));
                sub.items.iter().for_each(|item| menu(item, titles));
            }
            MenuItem::Separator | MenuItem::Kept(_) => {}
        }
    }
    fn rows(list: &[PanelRow], titles: &mut BTreeSet<String>) {
        for item in list.iter().flat_map(|row| &row.items) {
            match item {
                PanelItem::Button { tool, .. } => {
                    titles.extend([tool.title.clone(), tool.label.clone()]);
                }
                PanelItem::Split(split) => {
                    titles.insert(split.title.clone());
                    for tool in &split.tools {
                        titles.extend([tool.title.clone(), tool.label.clone()]);
                    }
                }
                PanelItem::SubPanel(sub) => rows(sub, titles),
                PanelItem::Control { .. }
                | PanelItem::Separator
                | PanelItem::Spacer
                | PanelItem::Kept(_) => {}
            }
        }
    }
    let file = main();
    let mut titles: BTreeSet<String> = file.commands.iter().map(|c| c.name.clone()).collect();
    for toolbar in &file.toolbars {
        titles.insert(toolbar.title.clone());
        for item in &toolbar.items {
            if let ToolbarItem::Flyout(flyout) = item {
                titles.insert(flyout.title.clone());
            }
        }
    }
    titles.extend(
        every_tool(&file)
            .into_iter()
            .map(|(_, tool)| tool.title.clone()),
    );
    for m in file.menus.iter().chain(&file.shortcut_menus) {
        titles.insert(crate::ui::menu_bar::plain_title(&m.title));
        m.items.iter().for_each(|item| menu(item, &mut titles));
    }
    for tab in &file.ribbon_tabs {
        titles.extend([tab.title.clone(), tab.tree_title().to_string()]);
    }
    for panel in &file.ribbon_panels {
        titles.extend([panel.title.clone(), panel.tree_title().to_string()]);
        rows(&panel.rows, &mut titles);
    }
    let missing: Vec<&String> = titles
        .iter()
        .filter(|title| !title.trim().is_empty() && !ocs_base::i18n::in_catalog(title))
        .collect();
    assert!(missing.is_empty(), "titles without a key: {missing:#?}");
}

#[test]
fn aliases_and_ids_are_unique() {
    let file = main();
    let mut aliases = BTreeSet::new();
    for toolbar in &file.toolbars {
        assert!(
            aliases.insert(toolbar.alias.to_ascii_lowercase()),
            "toolbar {} twice",
            toolbar.alias
        );
    }
    let mut ids = BTreeSet::new();
    for (_, tool) in every_tool(&file) {
        assert!(!tool.id.is_empty(), "{} has no id", tool.command);
        assert!(ids.insert(tool.id.clone()), "tool id {} twice", tool.id);
    }
    for toolbar in &file.toolbars {
        for item in &toolbar.items {
            if let ToolbarItem::Flyout(flyout) = item {
                assert!(
                    !flyout.id.is_empty(),
                    "a flyout in {} has no id",
                    toolbar.alias
                );
                assert!(
                    ids.insert(flyout.id.clone()),
                    "flyout id {} twice",
                    flyout.id
                );
            }
        }
    }
    // Was `every_shipped_id_starts_with_its_kind`.
    {
        use super::ids::{kind_of, IdKind};
        let mut wrong = Vec::new();
        // The UIDs as the file has them (menus are read by them, shortcut menus
        // by their alias).
        for (tag, kinds) in [
            ("<Workspace UID=\"", &[IdKind::Workspace][..]),
            ("<Toolbar ", &[IdKind::Toolbar]),
            ("<PopMenu UID=\"", &[IdKind::Menu, IdKind::ShortcutMenu]),
            ("<RibbonTabSource UID=\"", &[IdKind::RibbonTab]),
            ("<RibbonPanelSource UID=\"", &[IdKind::RibbonPanel]),
        ] {
            for (at, _) in MAIN_CUI.match_indices(tag) {
                let rest = &MAIN_CUI[at..];
                let tag_end = rest.find('>').unwrap_or(rest.len());
                let uid = rest[..tag_end].split(" UID=\"").nth(1).unwrap_or("");
                let uid = &uid[..uid.find('"').unwrap_or(uid.len())];
                if !kind_of(uid).is_some_and(|kind| kinds.contains(&kind)) {
                    wrong.push(rest[..tag_end].to_string());
                }
            }
        }
        for command in &main().commands {
            let id = command.id.as_str();
            if id.is_empty()
                || !id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            {
                wrong.push(id.to_string());
            }
        }
        assert!(wrong.is_empty(), "IDs without their prefix: {wrong:?}");
    }
    // Was `shipped_tabs_and_panels_have_their_own_titles`.
    {
        let main = crate::ui::cui::main_cui();
        let mut seen = std::collections::HashSet::new();
        for panel in &main.ribbon_panels {
            assert!(
                seen.insert(panel.tree_title()),
                "{} twice",
                panel.tree_title()
            );
            assert!(
                panel.tree_title().ends_with(panel.title.as_str()),
                "{}",
                panel.alias
            );
        }
        let mut seen = std::collections::HashSet::new();
        for tab in &main.ribbon_tabs {
            assert!(seen.insert(tab.tree_title()), "{} twice", tab.tree_title());
        }
        let editor = main
            .ribbon_tab(&crate::ui::ribbon::native::tab_alias("text_editor"))
            .expect("text editor");
        assert!(editor.tree_title().starts_with("Contextual "));
    }
}

#[test]
fn every_flyout_targets_a_hidden_toolbar_of_tools() {
    let file = main();
    for toolbar in &file.toolbars {
        for item in &toolbar.items {
            if let ToolbarItem::Flyout(flyout) = item {
                let target = file
                    .toolbar(&flyout.target)
                    .unwrap_or_else(|| panic!("{}: no toolbar {}", toolbar.alias, flyout.target));
                assert!(!target.display, "{} shows by default", target.alias);
                assert!(
                    target
                        .items
                        .iter()
                        .all(|i| matches!(i, ToolbarItem::Tool(_))),
                    "{} holds more than tools",
                    target.alias
                );
            }
        }
    }
    // And every `fly-` toolbar is some flyout's target.
    for toolbar in file.toolbars.iter().filter(|t| t.alias.starts_with("fly-")) {
        assert!(
            file.toolbars.iter().any(|t| t
                .items
                .iter()
                .any(|i| matches!(i, ToolbarItem::Flyout(f) if f.target == toolbar.alias))),
            "{} is no flyout's target",
            toolbar.alias
        );
    }
}

#[test]
fn every_builtin_picture_exists() {
    let file = main();
    for (toolbar, tool) in every_tool(&file) {
        for image in [&tool.small, &tool.large].into_iter().flatten() {
            if let Image::Builtin(name) = image {
                assert!(
                    crate::ui::icons::builtin_icon(name).is_some(),
                    "{toolbar}: no icon {name}"
                );
            }
        }
    }
}

/// Every ribbon workspace starts with a Home tab, and its partner with
/// toolbars has the same tabs.
#[test]
fn the_ribbon_workspaces_show_their_tabs() {
    let file = main();
    let tabs = |id: &str| -> Vec<&str> {
        let workspace = file.workspace_by_id(id).expect(id);
        let tabs = workspace.ribbon_tabs.as_ref().expect("lists its tabs");
        tabs.iter().map(|tab| tab.id.as_str()).collect()
    };
    for (ribbon, classic) in crate::ui::cui::WORKSPACE_PARTNERS {
        let home = file.ribbon_tab(tabs(ribbon)[0]).expect(ribbon);
        assert_eq!(home.title, "Home", "{ribbon}");
        if !matches!(ribbon, "wsAllTools" | "ws3dBasics") {
            assert_eq!(tabs(ribbon), tabs(classic), "{ribbon}");
        }
    }
    assert!(!tabs("wsDraftingAnnotation").contains(&"rtModel"));
    assert!(tabs("ws3dModeling").contains(&"rtModel"));
    assert!(tabs("wsCivil").contains(&"rtModifyCivil"));
    assert!(!tabs("wsDraftingAnnotation").contains(&"rtModifyCivil"));
    // All Tools leaves out no command another ribbon workspace has, but for
    // the 3D forms of Move, Rotate, Mirror, Array and Align (in its menus,
    // and Align on Home) and the base view of a layout, which the Layout
    // tab has.
    let elsewhere = [
        "3DMOVE", "3DROTATE", "3DMIRROR", "3DARRAY", "3DALIGN", "VIEWBASE",
    ];
    let panels = |id: &str| -> std::collections::BTreeSet<&str> {
        let tabs = tabs(id).into_iter().filter_map(|tab| file.ribbon_tab(tab));
        tabs.flat_map(|tab| tab.panels.iter().map(String::as_str))
            .collect()
    };
    let commands = |id: &str| -> std::collections::BTreeSet<String> {
        let mut only = file.clone();
        let shown = panels(id);
        only.ribbon_panels
            .retain(|panel| shown.contains(panel.alias.as_str()));
        only.toolbars.clear();
        only.menus.clear();
        only.shortcut_menus.clear();
        let mut out = std::collections::BTreeSet::new();
        crate::ui::cui::command::for_each_tool(&mut only, &mut |tool| {
            out.insert(tool.command.trim().to_uppercase());
        });
        out
    };
    let every = commands("wsAllTools");
    for (ribbon, _) in crate::ui::cui::WORKSPACE_PARTNERS {
        let mut missing: Vec<String> = commands(ribbon).difference(&every).cloned().collect();
        missing.retain(|c| !elsewhere.iter().any(|m| c.contains(m)));
        assert!(missing.is_empty(), "{ribbon}: {missing:?}");
    }
}

#[test]
fn workspaces_name_known_toolbars() {
    let file = main();
    let names: Vec<&str> = file.workspaces.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "All Tools",
            "Drafting & Annotation",
            "3D Basics",
            "3D Modeling",
            "Civil",
            "Classic",
            "3D Modeling Classic",
            "Civil Classic"
        ]
    );
    for workspace in &file.workspaces {
        for shown in &workspace.toolbars {
            let toolbar = file
                .toolbar(&shown.alias)
                .unwrap_or_else(|| panic!("{}: no toolbar {}", workspace.name, shown.alias));
            assert!(
                !toolbar.alias.starts_with("TB_Fly"),
                "{} shows a flyout target",
                workspace.name
            );
        }
    }
    let classic = file.workspace("classic").expect("classic");
    let at = |alias: &str| {
        classic
            .toolbars
            .iter()
            .find(|t| t.alias == alias)
            .map(|t| t.pos)
    };
    for top in ["TB_Standard", "TB_Styles", "TB_Layers", "TB_Properties"] {
        assert_eq!(at(top), Some(ToolbarPos::Top), "{top}");
    }
    assert_eq!(at("TB_Draw"), Some(ToolbarPos::Left));
    assert_eq!(at("TB_Modify"), Some(ToolbarPos::Right));
}

/// The shipped file holds its command list: every place refers to a
/// command that is there, and no tool is written out whole.
#[test]
fn every_shipped_place_refers_to_a_listed_command() {
    let file = crate::ui::cui::xml::read(crate::ui::cui::MAIN_CUI).expect("reads");
    let mut file = file;
    let mut bad = Vec::new();
    let commands = file.commands.clone();
    crate::ui::cui::command::for_each_tool(&mut file, &mut |tool| {
        if tool.cmd.is_empty() || !commands.iter().any(|c| c.id == tool.cmd) {
            bad.push(tool.id.clone());
        }
    });
    assert!(bad.is_empty(), "{bad:?}");
    let mut ids: Vec<&str> = commands.iter().map(|c| c.id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), commands.len(), "command ids are unique");
}

/// Each command line is in the shipped file once, so the ribbon, the menus
/// and the toolbars refer to the same command; a variant with a picture of
/// its own (Boundary for a hatch, the named viewports) is the exception.
#[test]
fn every_shipped_command_line_comes_once() {
    let key = |line: &str| {
        let mut rest = line.trim();
        while let Some(after) = rest.strip_prefix("^C").or_else(|| rest.strip_prefix("^c")) {
            rest = after;
        }
        let (quote, rest) = match rest.strip_prefix('\'') {
            Some(after) => ("'", after),
            None => ("", rest),
        };
        let words: Vec<String> = rest
            .split([' ', ';'])
            .map(|w| w.trim_start_matches(['_', '.']).to_ascii_uppercase())
            .collect();
        format!("{quote}{}", words.join(";"))
    };
    let mut seen: std::collections::HashMap<String, &str> = Default::default();
    let mut twice = Vec::new();
    for command in &main().commands {
        let line = key(&command.macro_);
        // A cancel or an Enter alone is no command; the two variants with a
        // picture of their own are kept apart.
        if !line.chars().any(|c| c.is_ascii_alphabetic())
            || matches!(line.as_str(), "BOUNDARY" | "VPORTS")
        {
            continue;
        }
        if let Some(first) = seen.insert(line.clone(), &command.id) {
            twice.push(format!("{line}: {first} and {}", command.id));
        }
    }
    assert!(twice.is_empty(), "{twice:#?}");
}

/// Each toolbox of the shipped file comes once, and every command is in
/// one the file lists.
#[test]
fn every_shipped_command_is_in_a_listed_toolbox() {
    let file = main();
    let mut seen = BTreeSet::new();
    for toolbox in &file.toolboxes {
        assert!(
            seen.insert(toolbox.name.to_lowercase()),
            "toolbox {:?} twice",
            toolbox.name
        );
    }
    for command in &file.commands {
        assert!(
            file.toolbox(&command.group).is_some(),
            "{} is in no toolbox",
            command.id
        );
    }
    // Was `every_shipped_command_has_a_group`.
    {
        let file = main();
        let missing: Vec<&str> = file
            .commands
            .iter()
            .filter(|c| c.group.trim().is_empty())
            .map(|c| c.id.as_str())
            .collect();
        assert!(missing.is_empty(), "{missing:?}");
        let groups = file.toolbox_names();
        for wanted in [
            "Draw",
            "Modify",
            "Dimensions",
            "View",
            "Civil Points",
            "Surfaces",
        ] {
            assert!(groups.iter().any(|g| g == wanted), "{wanted}");
        }
        assert!(groups
            .iter()
            .all(|g| !g.to_lowercase().contains("bricscad")));
    }
}

/// The shipped lists name only properties there are, by the names their
/// rows have in the file, for kinds OCS knows.
#[test]
fn the_shipped_property_lists_name_real_properties() {
    use super::object_props::{Catalog, ALL};
    let file = main();
    let catalog = Catalog::new();
    assert!(!file.object_props.is_empty());
    let mut unknown = BTreeSet::new();
    for props in &file.object_props {
        // Two rows of one name would be ticked together.
        let mut names = BTreeSet::new();
        for (id, _) in catalog.of(&props.kind).iter().flat_map(|c| &c.rows) {
            assert!(names.insert(id), "{}: {id} twice", props.kind);
        }
        let quick = props.quick.iter().flatten();
        for (id, _) in props.rollover.iter().chain(quick) {
            if !catalog.has(&props.kind, id) && !catalog.has(ALL, id) {
                unknown.insert(format!("{}: {id}", props.kind));
            }
        }
    }
    assert!(unknown.is_empty(), "{unknown:?}");
}
