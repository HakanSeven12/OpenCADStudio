use super::*;

fn print_list(items: &[(&str, &str, IconKind)]) -> String {
    items
        .iter()
        .map(|(c, l, i)| format!("{c}|{l}|{}", print_icon(i)))
        .collect::<Vec<_>>()
        .join("; ")
}

fn print_defs(defs: &[ToolDef]) -> String {
    defs.iter().map(print_def).collect::<Vec<_>>().join("; ")
}

/// What a ribbon item is, written out: equal text, equal item.
fn print_item(item: &RibbonItem) -> String {
    match item {
        RibbonItem::Tool(d) => format!("Tool {}", print_def(d)),
        RibbonItem::LabeledTool(d) => format!("LabeledTool {}", print_def(d)),
        RibbonItem::LargeTool(d) => format!("LargeTool {}", print_def(d)),
        RibbonItem::Dropdown {
            id,
            icon: i,
            items,
            default,
        } => format!(
            "Dropdown {id} {} [{}] {default}",
            print_icon(i),
            print_list(items)
        ),
        RibbonItem::LabeledDropdown {
            id,
            label,
            icon: i,
            items,
            default,
        } => format!(
            "LabeledDropdown {id} {label:?} {} [{}] {default}",
            print_icon(i),
            print_list(items)
        ),
        RibbonItem::LargeDropdown {
            id,
            label,
            icon: i,
            items,
            default,
        } => format!(
            "LargeDropdown {id} {label:?} {} [{}] {default}",
            print_icon(i),
            print_list(items)
        ),
        // Plugins only: the customization file has no such button.
        RibbonItem::MediumTool { .. } | RibbonItem::MediumDropdown { .. } => "Medium".into(),
        RibbonItem::ToolGrid { columns } => format!(
            "ToolGrid {}",
            columns
                .iter()
                .map(|c| format!("[{}]", print_defs(c)))
                .collect::<String>()
        ),
        RibbonItem::LayerComboGroup { row2, row3 } => {
            format!("Layers [{}] [{}]", print_defs(row2), print_defs(row3))
        }
        RibbonItem::PropertiesGroup { match_prop } => {
            format!("Properties {}", print_def(match_prop))
        }
        RibbonItem::StyleComboGroup {
            style_key,
            combo_id,
            manager_cmd,
            rows,
        } => format!(
            "Style {style_key:?} {combo_id} {manager_cmd:?} {}",
            rows.iter()
                .map(|r| format!("[{}]", print_defs(r)))
                .collect::<String>()
        ),
    }
}

/// What a panel is, written out: equal text, equal panel.
fn group(group: &RibbonGroup) -> Vec<String> {
    let mut out = vec![format!("title {}", group.title)];
    out.extend(group.tools.iter().map(print_item));
    out
}

/// The panels of the tabs that come with OCS, read from `main.cui`: tab
/// module and panel, in the ribbon's order.
fn shipped_panels() -> Vec<(String, &'static RibbonPanelDef)> {
    let main = crate::ui::cui::main_cui();
    let mut out = Vec::new();
    for tab in &main.ribbon_tabs {
        let Some(module) = tab_module(&tab.alias) else {
            continue;
        };
        for alias in &tab.panels {
            if let Some(panel) = main.ribbon_panel(alias) {
                out.push((module.clone(), panel));
            }
        }
    }
    out
}

/// The ribbon reads its tabs from `main.cui`: a panel in the ribbon's own
/// shape draws with its own code, any other from the CUI as it is.
#[test]
fn the_ribbon_reads_its_tabs_from_main_cui() {
    let main = crate::ui::cui::main_cui();
    let mut ribbon = crate::ui::ribbon::Ribbon::new();
    ribbon.set_user_ribbon(&main.ribbon_tabs, &main.ribbon_panels, |_| true);
    let from_cui = shipped_panels()
        .into_iter()
        .filter(|(module, panel)| to_native(panel, module, &keep).is_none())
        .count();
    assert_eq!(ribbon.user_built.len(), from_cui);
    assert!(ribbon
        .user_built
        .iter()
        .any(|(id, built)| *id == "draw" && built.group.title == "Properties"));
    for tab in &main.ribbon_tabs {
        let Some(id) = super::super::user_tabs::shipped_module(&tab.alias) else {
            continue;
        };
        let module = ribbon
            .modules
            .iter()
            .find(|m| m.id() == id)
            .unwrap_or_else(|| panic!("{id} not on the ribbon"));
        let shipped: Vec<_> = tab
            .panels
            .iter()
            .map(|alias| main.ribbon_panel(alias).expect("panel"))
            .filter_map(|panel| to_native(panel, &id, &keep))
            .map(|native| group(&native.group))
            .collect();
        let read: Vec<_> = module
            .ribbon_groups()
            .iter()
            .map(group)
            .filter(|read| shipped.contains(read))
            .collect();
        assert_eq!(read, shipped, "{id}");
    }
    // Read again (the customization changed), nothing doubles.
    let count = ribbon.modules.len();
    ribbon.set_user_ribbon(&main.ribbon_tabs, &main.ribbon_panels, |_| true);
    assert_eq!(ribbon.modules.len(), count);
}

/// A shipped panel the user changed draws as the user's panel, on its own
/// tab and in its own place; the others stay the ribbon's.
#[test]
fn a_changed_shipped_panel_draws_as_the_users_in_its_place() {
    let main = crate::ui::cui::main_cui();
    let mut panels = main.ribbon_panels.clone();
    let alias = panel_alias("draw", "Modify");
    let modify = panels
        .iter_mut()
        .find(|p| p.alias == alias)
        .expect("Modify");
    // Fewer buttons (the first column only): still a panel the ribbon's
    // code draws.
    modify.rows[0].items.truncate(1);
    let mut ribbon = crate::ui::ribbon::Ribbon::new();
    ribbon.set_user_ribbon(&main.ribbon_tabs, &main.ribbon_panels, |_| true);
    let from_cui = ribbon.user_built.len();
    ribbon.set_user_ribbon(&main.ribbon_tabs, &panels, |_| true);
    assert_eq!(ribbon.user_built.len(), from_cui);
    let draw = ribbon
        .modules
        .iter()
        .find(|m| m.id() == "draw")
        .expect("Draw");
    let modify = draw
        .ribbon_groups()
        .iter()
        .find(|g| g.title == "Modify")
        .expect("Modify");
    assert_eq!(modify.tools.len(), 3);
    // A separator the code has no place for: drawn as the user's.
    panels
        .iter_mut()
        .find(|p| p.alias == alias)
        .expect("Modify")
        .rows[0]
        .items
        .push(crate::ui::cui::ribbon::PanelItem::Separator);
    ribbon.set_user_ribbon(&main.ribbon_tabs, &panels, |_| true);
    // Once on each tab that has it.
    let tabs = main.ribbon_tabs.iter();
    let tabs = tabs.filter(|t| t.panels.contains(&alias)).count();
    assert_eq!(ribbon.user_built.len(), from_cui + tabs);
    assert!(ribbon
        .user_built
        .iter()
        .any(|(id, built)| *id == "draw" && built.group.title == "Modify"));
    let draw = ribbon
        .modules
        .iter()
        .find(|m| m.id() == "draw")
        .expect("Draw");
    let titles: Vec<_> = draw.ribbon_groups().iter().map(|g| g.title).collect();
    let code: Vec<_> = main
        .ribbon_tab(&tab_alias("draw"))
        .expect("Draw tab")
        .panels
        .iter()
        .map(|alias| main.ribbon_panel(alias).expect("panel").title.as_str())
        .collect();
    assert_eq!(titles, code);
    assert!(ribbon.user_layout("draw", "Modify").is_some());
    // Was `a_reshaped_panel_is_drawn_as_the_users`.
    {
        let main = crate::ui::cui::main_cui();
        let mut panel = main
            .ribbon_panel(&panel_alias("draw", "Draw"))
            .expect("Draw")
            .clone();
        assert!(to_native(&panel, "draw", &keep).is_some());
        panel.rows[0].items.push(PanelItem::Separator);
        assert!(to_native(&panel, "draw", &keep).is_none());
    }
}

/// The states show the tabs their rules name: a tab of the user's put on
/// the block editor's shows only while a block is open, and the Block
/// Editor tab, taken off, shows all the time.
#[test]
fn a_state_shows_the_tabs_its_rule_names() {
    use crate::ui::cui::ribbon::{ContextRule, RibbonTabDef, TabRule};
    let main = crate::ui::cui::main_cui();
    let mut tabs = main.ribbon_tabs.clone();
    tabs.push(RibbonTabDef {
        alias: "rtMine".into(),
        title: "Mine".into(),
        panels: vec![panel_alias("draw", "Draw")],
        ..RibbonTabDef::default()
    });
    let mut ribbon = crate::ui::ribbon::Ribbon::new();
    ribbon.set_user_ribbon(&tabs, &main.ribbon_panels, |_| true);
    ribbon.set_context_rules(&[TabRule {
        rule: ContextRule::BlockEdit,
        tabs: vec!["rtMine".into()],
    }]);
    assert!(!ribbon.tab_state("user:rtMine").1);
    assert!(ribbon.tab_state("block_editor").1);
    ribbon.set_block_editing(true);
    assert_eq!(ribbon.tab_state("user:rtMine"), ("user:rtMine", true));
    ribbon.set_block_editing(false);
    assert!(!ribbon.tab_state("user:rtMine").1);
    // No rules at all: no tab waits for a state.
    ribbon.set_context_rules(&[]);
    assert!(ribbon.tab_state("block_editor").1);
    assert!(ribbon.tab_state("user:rtMine").1);
}
