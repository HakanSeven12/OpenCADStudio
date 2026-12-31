//! Where the ribbon offers a command, so a command started from the command
//! line, an alias, a shortcut or Repeat lights the same button a click on it
//! would. Seeing which button runs a typed command is how its place in the
//! ribbon is learned.

use crate::modules::{IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};

use super::{draw_panel, extras, Ribbon};

/// One button of a group: the id its highlight is keyed on, and the command
/// line it dispatches (`None` for a button that raises a non-command event).
type Entry<'a> = (&'static str, Option<&'a str>);

fn tool_entry(t: &ToolDef) -> Entry<'_> {
    match &t.event {
        ModuleEvent::Command(cmd) => (t.id, Some(cmd.as_str())),
        _ => (t.id, None),
    }
}

/// The buttons one ribbon item shows: itself, the items of a dropdown, or the
/// small tools under a combo. A dropdown item is keyed on the command it
/// dispatches, which is what the dropdown's highlight looks for.
fn item_entries(item: &RibbonItem) -> Vec<Entry<'_>> {
    match item {
        RibbonItem::Tool(t)
        | RibbonItem::LabeledTool(t)
        | RibbonItem::LargeTool(t)
        | RibbonItem::MediumTool { tool: t, .. } => {
            vec![tool_entry(t)]
        }
        RibbonItem::PropertiesGroup { match_prop } => vec![tool_entry(match_prop)],
        RibbonItem::Dropdown { items, .. }
        | RibbonItem::LabeledDropdown { items, .. }
        | RibbonItem::LargeDropdown { items, .. }
        | RibbonItem::MediumDropdown { items, .. } => {
            items.iter().map(|(cmd, _, _)| (*cmd, Some(*cmd))).collect()
        }
        RibbonItem::ToolGrid { columns } | RibbonItem::StyleComboGroup { rows: columns, .. } => {
            columns.iter().flatten().map(tool_entry).collect()
        }
        RibbonItem::LayerComboGroup { row2, row3 } => {
            row2.iter().chain(row3).map(tool_entry).collect()
        }
    }
}

/// Every button `group`, the panel `key`, offers: its items' buttons and the
/// tools of its title slide-out, keyed like dropdown items on the command they
/// dispatch.
pub(super) fn group_entries<'g>(key: &str, group: &'g RibbonGroup) -> Vec<Entry<'g>> {
    let mut out: Vec<_> = group.tools.iter().flat_map(item_entries).collect();
    out.extend(draw_panel::slide_out_commands(key).map(|cmd| (cmd, Some(cmd))));
    out
}

/// Whether `group`, the panel `key`, holds the button keyed `id`.
pub(super) fn group_holds(key: &str, group: &RibbonGroup, id: &str) -> bool {
    group_entries(key, group)
        .iter()
        .any(|(entry, _)| *entry == id)
}

/// The label and icon `item` shows for the command line or dropdown id
/// `want` (ignoring case), if it offers it.
fn item_face(item: &RibbonItem, want: &str) -> Option<(&'static str, IconKind)> {
    let tool_face = |tool: &ToolDef| {
        let runs = match &tool.event {
            ModuleEvent::Command(cmd) => cmd.eq_ignore_ascii_case(want),
            _ => false,
        };
        (runs || tool.id.eq_ignore_ascii_case(want)).then_some((tool.label, tool.icon))
    };
    match item {
        RibbonItem::Tool(t)
        | RibbonItem::LabeledTool(t)
        | RibbonItem::LargeTool(t)
        | RibbonItem::MediumTool { tool: t, .. } => tool_face(t),
        RibbonItem::PropertiesGroup { match_prop } => tool_face(match_prop),
        RibbonItem::ToolGrid { columns } | RibbonItem::StyleComboGroup { rows: columns, .. } => {
            columns.iter().flatten().find_map(tool_face)
        }
        RibbonItem::LayerComboGroup { row2, row3 } => row2.iter().chain(row3).find_map(tool_face),
        RibbonItem::Dropdown {
            id,
            icon,
            items,
            default,
        } => {
            if id.eq_ignore_ascii_case(want) {
                let label = items
                    .iter()
                    .find(|(cmd, _, _)| cmd == default)
                    .map_or(*id, |(_, label, _)| *label);
                return Some((label, *icon));
            }
            dropdown_item_face(items, want)
        }
        RibbonItem::LabeledDropdown {
            id,
            label,
            icon,
            items,
            default,
        }
        | RibbonItem::LargeDropdown {
            id,
            label,
            icon,
            items,
            default,
        }
        | RibbonItem::MediumDropdown {
            id,
            label,
            icon,
            items,
            default,
            ..
        } => {
            if id.eq_ignore_ascii_case(want) {
                return Some((dropdown_name(label, items, default), *icon));
            }
            dropdown_item_face(items, want)
        }
    }
}

fn dropdown_item_face(
    items: &[(&'static str, &'static str, IconKind)],
    want: &str,
) -> Option<(&'static str, IconKind)> {
    items
        .iter()
        .find(|(cmd, _, _)| cmd.eq_ignore_ascii_case(want))
        .map(|(_, label, icon)| (*label, *icon))
}

/// The list `item` is, if it is one: its id, name and picture.
pub(crate) fn list_face(item: &RibbonItem) -> Option<(&'static str, (&'static str, IconKind))> {
    match item {
        RibbonItem::Dropdown {
            id,
            icon,
            items,
            default,
        } => Some((id, (dropdown_name("", items, default), *icon))),
        RibbonItem::LabeledDropdown {
            id,
            label,
            icon,
            items,
            default,
        }
        | RibbonItem::LargeDropdown {
            id,
            label,
            icon,
            items,
            default,
        }
        | RibbonItem::MediumDropdown {
            id,
            label,
            icon,
            items,
            default,
            ..
        } => Some((id, (dropdown_name(label, items, default), *icon))),
        _ => None,
    }
}

/// The name of a dropdown: its text, or its default item's when its face
/// follows the choice and it has none.
fn dropdown_name(
    text: &'static str,
    items: &[(&'static str, &'static str, IconKind)],
    default: &str,
) -> &'static str {
    if !text.is_empty() && text != ocs_plugin_api::ribbon::FOLLOW_CHOSEN {
        return text;
    }
    items
        .iter()
        .find(|(cmd, _, _)| *cmd == default)
        .or(items.first())
        .map_or("", |(_, label, _)| *label)
}

impl Ribbon {
    /// The label and icon of the ribbon button that runs the command line
    /// (or opens the dropdown) `want`, on any tab, shown or not: its own
    /// tools, dropdown items and slide-out tools.
    pub(super) fn ribbon_face(&self, want: &str) -> Option<(&'static str, IconKind)> {
        // The ribbon runs its macros without the cancels in front.
        let want = crate::ui::cui::xml::plain_line(want);
        self.modules.iter().find_map(|module| {
            module.ribbon_groups().iter().find_map(|group| {
                group
                    .tools
                    .iter()
                    .find_map(|item| item_face(item, want))
                    .or_else(|| {
                        let key = extras::panel_key(module.id(), group.title);
                        extras::for_panel(&key)?.tools().find_map(|more| {
                            if let Some(split) = &more.split {
                                return item_face(split, want);
                            }
                            more.command()
                                .eq_ignore_ascii_case(want)
                                .then_some((more.tool.label, more.tool.icon))
                        })
                    })
            })
        })
    }

    /// The items of every tab's panels, then the split buttons in the
    /// slide-outs.
    fn all_items(&self) -> impl Iterator<Item = &RibbonItem> {
        let slide_outs = extras::all()
            .flat_map(|panel| panel.tools())
            .filter_map(|tool| tool.split.as_ref());
        self.modules
            .iter()
            .flat_map(|module| module.ribbon_groups())
            .flat_map(|group| &group.tools)
            .chain(slide_outs)
    }

    /// The ribbon dropdown `id` (ignoring case), on any tab: its id, label,
    /// items and default item.
    #[allow(clippy::type_complexity)]
    pub(super) fn ribbon_dropdown(
        &self,
        id: &str,
    ) -> Option<(
        &'static str,
        &'static str,
        &[(&'static str, &'static str, IconKind)],
        &'static str,
    )> {
        let id = id.trim();
        self.all_items().find_map(|item| match item {
            RibbonItem::Dropdown {
                id: dd,
                items,
                default,
                ..
            } if dd.eq_ignore_ascii_case(id) => {
                let label = items
                    .iter()
                    .find(|(cmd, _, _)| cmd == default)
                    .map_or(*dd, |(_, label, _)| *label);
                Some((*dd, label, items.as_slice(), *default))
            }
            RibbonItem::LabeledDropdown {
                id: dd,
                label,
                items,
                default,
                ..
            }
            | RibbonItem::LargeDropdown {
                id: dd,
                label,
                items,
                default,
                ..
            }
            | RibbonItem::MediumDropdown {
                id: dd,
                label,
                items,
                default,
                ..
            } if dd.eq_ignore_ascii_case(id) => {
                let name = dropdown_name(label, items, default);
                Some((*dd, name, items.as_slice(), *default))
            }
            _ => None,
        })
    }

    /// The item of the ribbon list `id` (ignoring case), on any tab.
    pub(super) fn list_item(&self, id: &str) -> Option<&RibbonItem> {
        let id = id.trim();
        self.all_items()
            .find(|item| list_face(item).is_some_and(|(own, _)| own.eq_ignore_ascii_case(id)))
    }

    /// Whether `line` is no command but a list of the ribbon.
    pub fn is_list(&self, line: &str) -> bool {
        self.ribbon_dropdown(line).is_some()
    }

    /// The command the face of the ribbon list `line` runs, for a place
    /// that holds the list but shows it as a plain button. `None` for a
    /// line that is a command itself, as `CIRCLE` is beside its list.
    pub fn list_command(&self, line: &str) -> Option<&'static str> {
        if crate::ui::runnable::is_command(line) {
            return None;
        }
        let (_, _, items, default) = self.ribbon_dropdown(line)?;
        if default.is_empty() {
            items.first().map(|(command, _, _)| *command)
        } else {
            Some(default)
        }
    }

    /// Every button of every tab, with the index of the tab it is on. The
    /// tab on show comes first, so a command offered on two tabs lights the
    /// button the user can already see.
    fn entries(&self) -> impl Iterator<Item = (usize, Entry<'_>)> {
        let order = std::iter::once(self.active)
            .chain((0..self.modules.len()).filter(move |i| *i != self.active));
        order.flat_map(|i| {
            let module_id = self.modules[i].id();
            self.shown_groups(i)
                .flat_map(move |group| {
                    group_entries(&extras::panel_key(module_id, group.title), group)
                })
                .map(move |entry| (i, entry))
        })
    }

    /// The button id that runs the command line `cmd`: an exact match first,
    /// then a button that runs its bare verb (`OFFSET 5` → Offset).
    pub(super) fn tool_for_command(&self, cmd: &str) -> Option<&'static str> {
        let cmd = cmd.trim();
        let verb = cmd.split_whitespace().next().unwrap_or(cmd);
        [cmd, verb].into_iter().find_map(|want| {
            self.entries()
                .find(|(_, (_, runs))| runs.is_some_and(|runs| runs.eq_ignore_ascii_case(want)))
                .map(|(_, (id, _))| id)
        })
    }

    /// Light the ribbon button of the command line `cmd` that is starting,
    /// however it was started. A button the user just clicked to run `cmd`
    /// stays lit, so a command offered on two tabs keeps the clicked one; a
    /// command with no button clears the previous command's highlight.
    pub fn show_command(&mut self, cmd: &str) {
        let clicked = self.active_tool.as_deref().is_some_and(|current| {
            self.entries().any(|(_, (id, runs))| {
                id == current && runs.is_some_and(|runs| runs.eq_ignore_ascii_case(cmd.trim()))
            })
        });
        if !clicked {
            self.active_tool = self.tool_for_command(cmd).map(str::to_string);
        }
    }

    /// The tab holding the lit button, when it is not the tab on show: its
    /// header lights instead, pointing at where the button lives. The Layout
    /// module has no tab (its tools are on the side toolbar).
    pub(super) fn tab_holding_active_tool(&self) -> Option<usize> {
        let id = self.active_tool.as_deref()?;
        let holds = |i: usize| {
            let module_id = self.modules[i].id();
            self.shown_groups(i)
                .any(|group| group_holds(&extras::panel_key(module_id, group.title), group, id))
        };
        if self
            .modules
            .get(self.active)
            .is_some_and(|_| holds(self.active))
        {
            return None;
        }
        (0..self.modules.len())
            .find(|i| !self.contextual_off(self.modules[*i].id()) && !self.tab_hidden(*i) && holds(*i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::{CadModule, IconKind};

    struct TestTab {
        id: &'static str,
        groups: Vec<RibbonGroup>,
    }

    impl CadModule for TestTab {
        fn id(&self) -> &'static str {
            self.id
        }
        fn title(&self) -> &'static str {
            self.id
        }
        fn ribbon_groups(&self) -> &[RibbonGroup] {
            &self.groups
        }
    }

    fn tool(id: &'static str, cmd: &str) -> ToolDef {
        ToolDef {
            id,
            label: id,
            icon: IconKind::Glyph("x"),
            event: ModuleEvent::Command(cmd.to_string()),
        }
    }

    /// Two tabs of a plugin after the shipped ones, with commands the
    /// shipped ribbon does not have. Home: TOFFSET (button id differs from
    /// its command), a TCIRCLE dropdown, TLAYERS (a non-command event).
    /// View: TZOOM EXTENTS and a second TOFFSET. Home is on show.
    fn ribbon() -> Ribbon {
        let mut layers = tool("TLAYERS", "");
        layers.event = ModuleEvent::ToggleLayers;
        let home = TestTab {
            id: "test_home",
            groups: vec![RibbonGroup {
                title: "Modify",
                tools: vec![
                    RibbonItem::LargeTool(tool("TOFFSET_TOOL", "TOFFSET")),
                    RibbonItem::Dropdown {
                        id: "tcircle_dd",
                        icon: IconKind::Glyph("o"),
                        items: vec![
                            ("TCIRCLE", "Center, Radius", IconKind::Glyph("o")),
                            ("TCIRCLE_2P", "2-Point", IconKind::Glyph("o")),
                        ],
                        default: "TCIRCLE",
                    },
                    RibbonItem::Tool(layers),
                ],
            }],
        };
        let view = TestTab {
            id: "test_view",
            groups: vec![RibbonGroup {
                title: "Navigate",
                tools: vec![
                    RibbonItem::Tool(tool("TZOOM_EXTENTS", "TZOOM EXTENTS")),
                    RibbonItem::Tool(tool("TOFFSET_VIEW", "TOFFSET")),
                ],
            }],
        };
        let mut ribbon = Ribbon::with_modules(vec![Box::new(home), Box::new(view)]);
        ribbon.select(tab(&ribbon, "test_home"));
        ribbon
    }

    /// The index of tab `id`.
    fn tab(ribbon: &Ribbon, id: &str) -> usize {
        ribbon
            .modules
            .iter()
            .position(|module| module.id() == id)
            .unwrap_or_else(|| panic!("{id} on the ribbon"))
    }

    #[test]
    fn a_command_lights_the_button_that_runs_it_not_one_named_like_it() {
        let mut r = ribbon();
        r.show_command("TOFFSET");
        assert_eq!(r.active_tool.as_deref(), Some("TOFFSET_TOOL"));
        assert_eq!(r.tab_holding_active_tool(), None);
    }

    #[test]
    fn a_dropdown_item_is_keyed_on_its_command_so_the_dropdown_lights() {
        let mut r = ribbon();
        r.show_command("tcircle_2p");
        assert_eq!(r.active_tool.as_deref(), Some("TCIRCLE_2P"));
    }

    #[test]
    fn a_button_on_another_tab_lights_that_tab() {
        let mut r = ribbon();
        let view = tab(&r, "test_view");
        r.show_command("TZOOM EXTENTS");
        assert_eq!(r.active_tool.as_deref(), Some("TZOOM_EXTENTS"));
        assert_eq!(r.tab_holding_active_tool(), Some(view));
        r.select(view);
        assert_eq!(r.tab_holding_active_tool(), None);
    }

    #[test]
    fn a_command_on_two_tabs_prefers_the_tab_on_show_then_the_clicked_one() {
        let mut r = ribbon();
        let (home, view) = (tab(&r, "test_home"), tab(&r, "test_view"));
        r.select(view);
        r.show_command("TOFFSET");
        assert_eq!(r.active_tool.as_deref(), Some("TOFFSET_VIEW"));
        // A clicked button keeps its highlight when its command dispatches,
        // even though another button for the same command comes first.
        r.select(home);
        r.activate_tool("TOFFSET_VIEW");
        r.show_command("TOFFSET");
        assert_eq!(r.active_tool.as_deref(), Some("TOFFSET_VIEW"));
    }

    #[test]
    fn arguments_fall_back_to_the_bare_verb() {
        let mut r = ribbon();
        r.show_command("TOFFSET 5");
        assert_eq!(r.active_tool.as_deref(), Some("TOFFSET_TOOL"));
    }

    #[test]
    fn a_command_without_a_button_clears_the_previous_highlight() {
        let mut r = ribbon();
        r.show_command("TOFFSET");
        r.show_command("TNOBUTTON");
        assert_eq!(r.active_tool, None);
        assert_eq!(r.tab_holding_active_tool(), None);
        // A non-command button has no command line to match.
        r.show_command("TLAYERS");
        assert_eq!(r.active_tool, None);
    }

    #[test]
    fn slide_out_tools_and_their_options_belong_to_their_group() {
        // The Draw group's title slide-out holds SPLINE; the Modify one holds
        // the draw-order submenu.
        let draw = RibbonGroup {
            title: "Draw",
            tools: vec![],
        };
        assert!(group_holds("draw/Draw", &draw, "SPLINE"));
        let modify = RibbonGroup {
            title: "Modify",
            tools: vec![],
        };
        assert!(group_holds("draw/Modify", &modify, "DRAWORDER_BACK"));
    }

    #[test]
    fn the_shipped_ribbon_resolves_its_own_commands() {
        let mut r = Ribbon::default();
        for cmd in ["LINE", "OFFSET", "SPLINE", "ZOOM EXTENTS"] {
            r.show_command(cmd);
            assert!(r.active_tool.is_some(), "{cmd} has no ribbon button");
        }
    }
}
