//! The user's own ribbon tabs: each is a module of the ribbon whose groups
//! are the user's panels, made into the ribbon's own items (see
//! `user_panel`), so a tab of the user's works as a shipped one does.

use super::user_panel::tab_module_id;
use super::Ribbon;
use crate::modules::{CadModule, RibbonGroup, RibbonItem};
use crate::ui::cui::ribbon::{PanelItem, RibbonPanelDef, RibbonTabDef};
use crate::ui::message::Message;

/// The module of a tab of the customization: one that comes with OCS, or
/// one of the user's.
pub(super) struct TabModule {
    pub(super) id: &'static str,
    pub(super) title: &'static str,
    pub(super) groups: Vec<RibbonGroup>,
}

impl CadModule for TabModule {
    fn id(&self) -> &'static str {
        self.id
    }

    fn title(&self) -> &'static str {
        self.title
    }

    fn ribbon_groups(&self) -> &[RibbonGroup] {
        &self.groups
    }
}

/// The module id of customization tab `alias` when it is one of the tabs
/// that come with OCS (`rtDraw` → `draw`): a tab of `main.cui` other than
/// My Tools.
pub(super) fn shipped_module(alias: &str) -> Option<String> {
    if alias.eq_ignore_ascii_case(crate::ui::cui::ribbon::MY_TOOLS) {
        return None;
    }
    crate::ui::cui::main_cui().ribbon_tab(alias)?;
    super::native::tab_module(alias)
}

/// The module id of customization tab `alias`, one of OCS's or the user's.
pub fn tab_module_of(alias: &str) -> String {
    shipped_module(alias).unwrap_or_else(|| tab_module_id(alias))
}

/// Whether module `id` is one of the user's tabs.
pub(super) fn is_user_tab(id: &str) -> bool {
    id.starts_with("user:")
}

/// Tab `id` as a list of tabs names it: the tabs of one kind, such as Home,
/// each their own way.
pub fn list_title(id: &str, title: &str) -> String {
    match id {
        "home3d" => crate::t!("Home 3D").into_owned(),
        "home3d_basics" => crate::t!("Home 3D Basics").into_owned(),
        "home_civil" => crate::t!("Home Civil").into_owned(),
        "insert_civil" => crate::t!("Insert Civil").into_owned(),
        "annotate_civil" => crate::t!("Annotate Civil").into_owned(),
        "modify_civil" => crate::t!("Modify Civil").into_owned(),
        "analyze_civil" => crate::t!("Analyze Civil").into_owned(),
        "output_civil" => crate::t!("Output Civil").into_owned(),
        _ => crate::i18n::ribbon_module_title(id, title),
    }
}

impl Ribbon {
    /// The tabs that come with OCS the user deleted: every one `tabs` (those
    /// in effect) lacks. The next [`Self::set_user_ribbon`] leaves them out.
    pub fn set_deleted_tabs(&mut self, tabs: &[RibbonTabDef]) {
        self.deleted_tabs = crate::ui::cui::main_cui()
            .ribbon_tabs
            .iter()
            .map(|tab| tab.alias.clone())
            .filter(|alias| !tabs.iter().any(|t| t.alias.eq_ignore_ascii_case(alias)))
            .collect();
    }

    /// The modules of those tabs: a workspace's list still knows of them.
    pub fn deleted_modules(&self) -> impl Iterator<Item = String> + '_ {
        self.deleted_tabs.iter().filter_map(|t| shipped_module(t))
    }

    /// Put the user's tabs and panels on the ribbon: the tabs `shown` lets
    /// through that hold at least one of `panels`, after the shipped tabs.
    /// The tab on show stays when it still exists.
    pub fn set_user_ribbon(
        &mut self,
        tabs: &[RibbonTabDef],
        panels: &[RibbonPanelDef],
        shown: impl Fn(&str) -> bool,
    ) {
        let active_id = self.modules.get(self.active).map(|module| module.id());
        // The toggles are counted afresh: one no longer on the ribbon is
        // not worked out any more (the app lights them again next update).
        self.toggle_states.borrow_mut().clear();
        self.toggles_on.clear();
        self.user_panels = panels.to_vec();
        self.shipped_cui = tabs
            .iter()
            .filter(|tab| shipped_module(&tab.alias).is_some())
            .cloned()
            .collect();
        self.user_tabs = tabs
            .iter()
            .filter(|tab| shipped_module(&tab.alias).is_none())
            .filter(|tab| shown(&tab.alias))
            .filter(|tab| {
                tab.panels
                    .iter()
                    .any(|alias| panels.iter().any(|p| p.alias.eq_ignore_ascii_case(alias)))
            })
            .cloned()
            .collect();
        self.read_collapses();
        self.push_user_modules();
        self.user_generation = self.user_generation.wrapping_add(1);
        match active_id.and_then(|id| self.modules.iter().position(|m| m.id() == id)) {
            // One the workspace leaves out gives way, now that the tabs the
            // workspace does list are here.
            Some(index) => {
                self.active = index;
                self.show_a_visible_tab();
            }
            // The tab on show went: the first tab comes up, never whatever
            // module slid into its place (a contextual one, say).
            None => self.show_first_tab(),
        }
    }

    /// How panel `title` on tab `module` gives way when the row is too
    /// narrow, as its tab in the customization says.
    pub(super) fn panel_collapse(
        &self,
        module: &str,
        title: &str,
    ) -> crate::ui::cui::ribbon::Collapse {
        self.collapses
            .get(module)
            .and_then(|panels| panels.get(title))
            .copied()
            .unwrap_or_default()
    }

    /// What [`Self::panel_collapse`] answers, worked out from the tabs and
    /// panels in use: again whenever these are set.
    fn read_collapses(&mut self) {
        let shipped = self
            .shipped_cui
            .iter()
            .filter_map(|tab| Some((shipped_module(&tab.alias)?, tab)));
        let own = self
            .user_tabs
            .iter()
            .map(|tab| (tab_module_id(&tab.alias), tab));
        let mut out: super::Collapses = Default::default();
        for (module, tab) in shipped.chain(own) {
            if out.contains_key(&module) {
                continue;
            }
            let panels = out.entry(module).or_default();
            for alias in &tab.panels {
                for panel in &self.user_panels {
                    if panel.alias.eq_ignore_ascii_case(alias) {
                        panels
                            .entry(panel.title.clone())
                            .or_insert_with(|| tab.collapse_of(alias));
                    }
                }
            }
        }
        self.collapses = out;
    }

    /// Bring up the first tab of the tab row, as a workspace switch does.
    pub fn show_first_tab(&mut self) {
        let first = self
            .shown_tabs()
            .into_iter()
            .find(|&index| !self.is_contextual(self.modules[index].id()));
        if let Some(index) = first {
            self.active = index;
        }
    }

    /// The tabs that come with OCS, in tab-row order: their id and title
    /// (a key for `t!`). The Block Editor's tab is left out.
    pub fn shipped_tabs(&self) -> Vec<(&'static str, &'static str)> {
        self.modules
            .iter()
            .filter(|module| !is_user_tab(module.id()) && module.id() != "block_editor")
            .map(|module| (module.id(), module.title()))
            .collect()
    }

    /// The user's tabs as modules after the shipped ones, again: after the
    /// module list was set anew (a plugin enabled), or the tabs changed.
    pub(super) fn push_user_modules(&mut self) {
        self.modules.retain(|module| !is_user_tab(module.id()));
        let mut built = Vec::new();
        self.read_shipped_tabs(&mut built);
        for tab in &self.user_tabs {
            let id = self.name(&tab_module_id(&tab.alias));
            let title = self.name(if tab.title.trim().is_empty() {
                &tab.alias
            } else {
                &tab.title
            });
            let mut groups = Vec::new();
            for alias in &tab.panels {
                let Some(def) = self
                    .user_panels
                    .iter()
                    .find(|panel| panel.alias.eq_ignore_ascii_case(alias))
                else {
                    continue;
                };
                let panel = self.build_user_panel(def, "ribbon", id);
                groups.push(panel.group.clone());
                built.push((id, panel));
            }
            self.modules.push(Box::new(TabModule { id, title, groups }));
        }
        self.user_built = built;
        if self.active >= self.modules.len() {
            self.active = self.modules.len().saturating_sub(1);
        }
    }

    /// The tabs that come with OCS, as the customization holds them (as
    /// `main.cui` does, should the customization lose one), first; the
    /// modules the host gives (Layout, the plugins' tabs) after them. A
    /// panel in the shape the ribbon's own code draws is drawn by it, its
    /// slide-out and launcher included; one the user reshaped is drawn as
    /// a panel of the user's, into `built`.
    fn read_shipped_tabs(&mut self, built: &mut Vec<(&'static str, super::user_panel::Built)>) {
        self.shipped_codes.clear();
        let main = crate::ui::cui::main_cui();
        let mut tabs: Vec<RibbonTabDef> = self.shipped_cui.clone();
        for tab in &main.ribbon_tabs {
            let known = tabs
                .iter()
                .any(|t| t.alias.eq_ignore_ascii_case(&tab.alias));
            let deleted = self.deleted_tabs.contains(&tab.alias);
            if !known && !deleted && shipped_module(&tab.alias).is_some() {
                tabs.push(tab.clone());
            }
        }
        let mut out: Vec<Box<dyn CadModule>> = Vec::new();
        for tab in &tabs {
            let Some(module) = shipped_module(&tab.alias) else {
                continue;
            };
            let id = self.name(&module);
            super::keytips::tab_code_into(&mut self.shipped_codes, id, &tab.keytip);
            let title = match (tab.title.trim(), main.ribbon_tab(&tab.alias)) {
                ("", Some(shipped)) if !shipped.title.trim().is_empty() => {
                    self.name(&shipped.title)
                }
                ("", _) => self.name(&tab.alias),
                (title, _) => self.name(title),
            };
            let mut groups = Vec::new();
            for alias in &tab.panels {
                let found = self
                    .user_panels
                    .iter()
                    .chain(&main.ribbon_panels)
                    .find(|panel| panel.alias.eq_ignore_ascii_case(alias))
                    .cloned();
                let Some(def) = found else {
                    continue;
                };
                super::keytips::cui_codes(id, &def, &mut self.shipped_codes);
                match self.native_panel(&def, id) {
                    Some(group) => {
                        for item in crate::ui::cui::ribbon::items_deep(&def.rows) {
                            if let PanelItem::Split(split) = item {
                                let list = self.name(&split.id);
                                self.keep_breaks(list, &split.breaks);
                                if split.behavior.follows() {
                                    self.no_follow.borrow_mut().remove(list);
                                } else {
                                    self.no_follow.borrow_mut().insert(list);
                                }
                            }
                        }
                        groups.push(group);
                    }
                    None => {
                        let panel = self.build_user_panel(&def, "ribbon", id);
                        groups.push(panel.group.clone());
                        built.push((id, panel));
                    }
                }
            }
            out.push(Box::new(TabModule { id, title, groups }));
        }
        // The host's modules: a tab the customization holds wins over a
        // module of the same id.
        let taken: Vec<&'static str> = out.iter().map(|module| module.id()).collect();
        out.extend(
            std::mem::take(&mut self.modules)
                .into_iter()
                .filter(|module| !is_user_tab(module.id()) && !taken.contains(&module.id())),
        );
        self.modules = out;
    }

    /// Panel `def` of tab `module` as the ribbon's own code draws it, when
    /// it is in that shape and its slide-out, launcher and trailing control
    /// are the ones the code has for it.
    fn native_panel(&self, def: &RibbonPanelDef, module: &str) -> Option<RibbonGroup> {
        use super::native;
        // Unchanged from `main.cui`: the panel as converted once.
        let main = crate::ui::cui::main_cui();
        if main.ribbon_panel(&def.alias) == Some(def) {
            if let Some(shipped) = native::shipped()
                .iter()
                .find(|panel| panel.module == module && panel.alias == def.alias)
            {
                let key = super::extras::panel_key(module, shipped.native.group.title);
                let extras = shipped.native.extras.as_ref().map(std::ptr::from_ref);
                let own = super::extras::for_panel(&key).map(std::ptr::from_ref) == extras
                    && shipped.native.trail
                        == native::trail_for(&key).into_iter().collect::<Vec<_>>();
                return own.then(|| shipped.native.group.clone());
            }
        }
        let intern = |text: &str| self.name(text);
        let found = native::to_native(def, module, &intern)?;
        let key = super::extras::panel_key(module, found.group.title);
        let host = super::extras::for_panel(&key);
        (native::print_extras(found.extras.as_ref()) == native::print_extras(host)
            && found.trail == native::trail_for(&key).into_iter().collect::<Vec<_>>())
        .then_some(found.group)
    }

    /// Whether a panel of the user's holds list `kind`.
    pub fn my_tools_has_control(&self, kind: crate::ui::cui::ControlKind) -> bool {
        self.own_panels().any(|panel| {
            crate::ui::cui::ribbon::items_deep(&panel.rows)
                .any(|item| matches!(item, PanelItem::Control { kind: held, .. } if *held == kind))
        })
    }

    /// Whether a panel of the user's has a button running `command`.
    pub fn my_tools_has(&self, command: &str) -> bool {
        let command = command.trim();
        self.own_panels().any(|panel| {
            panel
                .tools()
                .iter()
                .any(|tool| crate::ui::cui::command::same_macro(&tool.command, command))
        })
    }

    /// The panels kept in the settings before the customization file held
    /// them, taken out: they move there once.
    pub fn take_legacy_panels(&mut self) -> Vec<super::CustomPanel> {
        std::mem::take(&mut self.layout.custom_panels)
    }

    /// The first panel of the tab on show, when it is one of the user's.
    pub fn active_user_panel(&self) -> Option<String> {
        let id = self.modules.get(self.active)?.id();
        self.user_built
            .iter()
            .find(|(module, _)| *module == id)
            .map(|(_, built)| built.alias.clone())
    }

    /// The index of the user's tab `alias` among the ribbon's tabs.
    pub fn user_tab_index(&self, alias: &str) -> Option<usize> {
        let id = tab_module_id(alias);
        self.modules.iter().position(|module| module.id() == id)
    }

    /// The KeyTip the user gave tab module `id`, if any.
    pub(super) fn user_tab_keytip(&self, id: &str) -> Option<String> {
        self.user_tabs
            .iter()
            .find(|tab| tab_module_id(&tab.alias) == id)
            .map(|tab| tab.keytip.trim().to_uppercase())
            .filter(|code| !code.is_empty())
    }

    /// The key tips of the user's tab `index`: each panel's buttons and
    /// split buttons, at the anchors the ribbon's widgets give them, made
    /// from their titles; a panel's own KeyTip goes on its folded button.
    pub(super) fn user_module_tips(&self, index: usize) -> Vec<super::keytips::Tip> {
        use crate::ui::messages::PanelsMsg;
        let Some(module) = self.modules.get(index) else {
            return Vec::new();
        };
        let mut tips = Vec::new();
        let mut taken: Vec<String> = Vec::new();
        let code = |preferred: &str, title: &str, taken: &mut Vec<String>| {
            let preferred = preferred.trim().to_uppercase();
            let code = if !preferred.is_empty() && !taken.contains(&preferred) {
                preferred
            } else {
                super::keytips::made_code(title, taken)
            };
            taken.push(code.clone());
            code
        };
        for group in module.ribbon_groups() {
            let own = self.own_keytips(group.title);
            let own = |id: &str| {
                own.iter()
                    .find(|(key, _)| {
                        id == key || (key.starts_with('/') && id.ends_with(key.as_str()))
                    })
                    .map_or("", |(_, tip)| tip.as_str())
            };
            for item in &group.tools {
                match item {
                    RibbonItem::Tool(tool)
                    | RibbonItem::LabeledTool(tool)
                    | RibbonItem::LargeTool(tool)
                    | RibbonItem::MediumTool { tool, .. } => {
                        let title = crate::t!(if tool.label.is_empty() {
                            tool.id
                        } else {
                            tool.label
                        });
                        tips.push(super::keytips::Tip::run(
                            tool.id.to_string(),
                            tool.id.to_string(),
                            code(own(tool.id), &title, &mut taken),
                            Message::Ribbon(super::RibbonMsg::ToolClick {
                                tool_id: tool.id.to_string(),
                                event: tool.event.clone(),
                            }),
                        ));
                    }
                    RibbonItem::Dropdown { id, items, .. }
                    | RibbonItem::LabeledDropdown { id, items, .. }
                    | RibbonItem::LargeDropdown { id, items, .. }
                    | RibbonItem::MediumDropdown { id, items, .. } => {
                        let title = items
                            .first()
                            .map_or(String::new(), |(_, label, _)| crate::t!(label).into_owned());
                        tips.push(super::keytips::Tip::open(
                            id.to_string(),
                            id.to_string(),
                            code(own(id), &title, &mut taken),
                            Message::Panels(PanelsMsg::ToggleRibbonDropdown(id.to_string())),
                        ));
                    }
                    _ => {}
                }
            }
            let keytip = self
                .user_panels
                .iter()
                .find(|panel| panel.title == group.title || panel.alias == group.title)
                .map(|panel| panel.keytip.clone())
                .unwrap_or_default();
            tips.push(super::keytips::Tip::open(
                super::keytips::collapsed_anchor(group.title),
                group.title.to_string(),
                code(&keytip, group.title, &mut taken),
                Message::RibbonMinimize(super::minimize::MinimizeMsg::Click(
                    super::minimize::Opener::Panel(group.title),
                )),
            ));
        }
        tips
    }

    /// The key tips the user's panel `title` gives its buttons (by the
    /// command they start) and split buttons (by the end of their id).
    fn own_keytips(&self, title: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let Some(panel) = self
            .user_panels
            .iter()
            .find(|panel| panel.title == title || panel.alias == title)
        else {
            return out;
        };
        let alias = &panel.alias;
        for item in crate::ui::cui::ribbon::items_deep(&panel.rows) {
            match item {
                PanelItem::Button { tool, .. } if !tool.keytip.is_empty() => out.push((
                    super::user_panel::run_line(&tool.command).to_string(),
                    tool.keytip.clone(),
                )),
                PanelItem::Split(split) if !split.keytip.is_empty() => {
                    out.push((format!("/{alias}/{}", split.id), split.keytip.clone()))
                }
                _ => {}
            }
        }
        out
    }

    /// The panels of tab `module`, as the ribbon draws them.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn module_groups(&self, module: &str) -> &[RibbonGroup] {
        self.modules
            .iter()
            .find(|m| m.id() == module)
            .map_or(&[], |m| m.ribbon_groups())
    }

    /// The titles of the tabs on the tab row, in order.
    pub fn tab_titles(&self) -> Vec<String> {
        self.shown_tabs()
            .into_iter()
            .map(|index| crate::t!(self.modules[index].title()).into_owned())
            .collect()
    }

    /// The user's panels the ribbon has, in their order.
    pub fn user_panels(&self) -> Vec<&RibbonPanelDef> {
        self.own_panels().collect()
    }

    /// The panels of the customization that are not on a tab that comes
    /// with OCS.
    fn own_panels(&self) -> impl Iterator<Item = &RibbonPanelDef> {
        self.user_panels.iter().filter(|panel| {
            !self.shipped_cui.iter().any(|tab| {
                tab.panels
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(&panel.alias))
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::cui::ribbon::{ButtonStyle, PanelItem, PanelRow};
    use crate::ui::cui::Tool;
    use crate::ui::ribbon::CollapseMode;

    fn panel(alias: &str) -> RibbonPanelDef {
        RibbonPanelDef {
            alias: alias.into(),
            title: alias.into(),
            rows: vec![PanelRow {
                title: String::new(),
                items: vec![PanelItem::Button {
                    tool: Tool {
                        command: "CIRCLE".into(),
                        ..Tool::default()
                    },
                    style: ButtonStyle::LargeVertical,
                }],
            }],
            slideout_from: Some(1),
            launcher: Some("DSETTINGS".into()),
            ..RibbonPanelDef::default()
        }
    }

    fn tab(alias: &str, panels: &[&str]) -> RibbonTabDef {
        RibbonTabDef {
            alias: alias.into(),
            title: alias.into(),
            panels: panels.iter().map(|p| p.to_string()).collect(),
            ..RibbonTabDef::default()
        }
    }

    /// A toggle button lights while its state gave `!.`, and only then.
    #[test]
    fn a_toggle_lights_while_its_state_is_on() {
        let mut ribbon = Ribbon::new();
        let state = "$(if,$(getvar,GRIDMODE),!.)";
        let mut a = panel("a");
        if let PanelItem::Button { tool, .. } = &mut a.rows[0].items[0] {
            tool.toggle = Some(state.into());
        }
        // The shipped tabs have toggles of their own.
        let held = |ribbon: &Ribbon| ribbon.toggle_states().iter().any(|s| s == state);
        // A toggle taken off the ribbon is no longer worked out.
        ribbon.set_user_ribbon(&[tab("Mine", &["a"])], &[a.clone()], |_| true);
        ribbon.set_user_ribbon(&[tab("Mine", &["a"])], &[panel("a")], |_| true);
        assert!(!held(&ribbon));
        ribbon.set_user_ribbon(&[tab("Mine", &["a"])], &[a], |_| true);
        assert!(held(&ribbon));
        let index = ribbon.user_tab_index("Mine").expect("shown");
        let id = ribbon.modules[index].ribbon_groups()[0]
            .tools
            .iter()
            .find_map(|item| match item {
                RibbonItem::LargeTool(tool) => Some(tool.id),
                _ => None,
            })
            .expect("the toggle");
        let lit = |ribbon: &Ribbon| {
            super::super::widgets::is_active_tool(id, &None, &ribbon.toggle_state(false))
        };
        assert!(!lit(&ribbon));
        assert!(Ribbon::toggle_is_on("!.Grid"));
        assert!(!Ribbon::toggle_is_on("Grid"));
        let switch = |ribbon: &mut Ribbon, on: bool| {
            let states: Vec<bool> = ribbon
                .toggle_states()
                .iter()
                .map(|s| on && s == state)
                .collect();
            ribbon.set_toggles_on(states);
        };
        switch(&mut ribbon, true);
        assert!(lit(&ribbon));
        switch(&mut ribbon, false);
        assert!(!lit(&ribbon));
    }

    /// What a plugin's tab offers shows with its name and picture on a
    /// panel of the user's, a list as the whole list; gone with the plugin,
    /// it shows its command, grey.
    #[test]
    fn a_plugin_tool_and_list_show_on_a_panel_of_the_users() {
        use crate::modules::{IconKind, ModuleEvent, ToolDef};
        use crate::ui::cui::tool_title;
        static ART: &[u8] = b"<svg/>";
        let plugin = || {
            let tool = ToolDef {
                id: "PLG_LINE",
                label: "Feature\nline",
                icon: IconKind::Svg(ART),
                event: ModuleEvent::Command("PLG_LINE".into()),
            };
            let list = RibbonItem::LargeDropdown {
                id: "PLG_MENU",
                label: "Rail",
                icon: IconKind::Svg(ART),
                items: vec![("PLG_A", "Track", IconKind::Svg(ART))],
                default: "PLG_A",
            };
            Box::new(TabModule {
                id: "plg",
                title: "Plugin",
                groups: vec![RibbonGroup {
                    title: "Tools",
                    tools: vec![RibbonItem::LargeTool(tool), list],
                }],
            }) as Box<dyn CadModule>
        };
        let mut own = panel("a");
        let button = |command: &str, title: &str| PanelItem::Button {
            tool: Tool {
                command: command.into(),
                title: title.into(),
                ..Tool::default()
            },
            style: ButtonStyle::SmallWithText,
        };
        // As My Tools (no title) and the Quick Access Toolbar (its command
        // for one) keep them.
        own.rows[0].items = vec![button("PLG_LINE", "PLG_LINE"), button("PLG_MENU", "")];
        let mut ribbon = Ribbon::new();
        ribbon.set_modules(vec![plugin()]);
        ribbon.set_user_ribbon(&[tab("Mine", &["a"])], &[own.clone()], |_| true);
        let tools = |ribbon: &Ribbon| {
            let index = ribbon.user_tab_index("Mine").expect("shown");
            ribbon.modules[index].ribbon_groups()[0].tools.clone()
        };
        let shown = tools(&ribbon);
        assert!(matches!(&shown[0], RibbonItem::LabeledTool(t)
            if t.label == "Feature line" && matches!(t.icon, IconKind::Svg(art) if art == ART)));
        assert!(
            matches!(&shown[1], RibbonItem::LabeledDropdown { label: "Rail", items, .. }
            if items[0].0 == "PLG_A")
        );
        // Right-clicked it is the plugin's list, not the copy.
        assert_eq!(
            super::super::ribbon_menu::item_qat(&shown[1]),
            Some(super::super::QatItem::Command("PLG_MENU".into()))
        );
        assert_eq!(ribbon.list_command("plg_menu"), Some("PLG_A"));
        // A command of that name goes before the list.
        crate::ui::runnable::register("PLG_MENU");
        assert_eq!(ribbon.list_command("PLG_MENU"), None);
        crate::ui::runnable::unregister("PLG_MENU");
        assert!(super::super::widgets::tool_enabled("PLG_LINE"));
        // The other places look them up by their line.
        let PanelItem::Button { tool, .. } = &own.rows[0].items[1] else {
            unreachable!()
        };
        assert_eq!(tool_title(tool), "Rail");
        assert_eq!(crate::ui::cui::tool_icon(tool), Some(ART));
        ribbon.set_modules(Vec::new());
        assert_eq!(tool_title(tool), "PLG_MENU");
        assert!(matches!(&tools(&ribbon)[1], RibbonItem::LabeledTool(t) if t.label == "PLG_MENU"));
        assert!(!super::super::widgets::tool_enabled("PLG_LINE"));
    }

    /// When the tab on show goes, the first tab comes up, not a contextual
    /// one that slid into its place; a switch asks for the first tab too.
    #[test]
    fn the_first_tab_comes_up_not_a_contextual_one() {
        let mut ribbon = Ribbon::new();
        let tabs = [tab("Mine", &["a"])];
        ribbon.set_user_ribbon(&tabs, &[panel("a")], |_| true);
        ribbon.active = ribbon.user_tab_index("Mine").expect("shown");
        ribbon.set_user_ribbon(&tabs, &[panel("a")], |_| false);
        let first = ribbon.shown_tabs()[0];
        assert_eq!(ribbon.active, first);
        let table = ribbon
            .modules
            .iter()
            .position(|m| m.id() == "table_cell")
            .expect("a table tab");
        ribbon.active = table;
        ribbon.show_first_tab();
        assert_eq!(ribbon.active, first);
    }

    /// A workspace that lists its tabs shows them in its order, the user's
    /// tabs mixed in among those of OCS, not in the file's order.
    #[test]
    fn the_tab_row_follows_the_workspace_order() {
        let mut ribbon = Ribbon::new();
        let tabs = [tab("Zeta", &["a"]), tab("Alpha", &["a"])];
        ribbon.set_user_ribbon(&tabs, &[panel("a")], |_| true);
        let home = ribbon.modules[0].id().to_string();
        ribbon.set_workspace_tabs(Some(vec!["alpha".into(), home, "Zeta".into()]));
        let titles = ribbon.tab_titles();
        assert_eq!(titles.len(), 3, "{titles:?}");
        assert_eq!(titles[0], "Alpha");
        assert_eq!(titles[2], "Zeta");
        // A tab of OCS listed by its CUI ID (`rtDraw`) shows as by its module.
        let module = ribbon.modules[0].id().to_string();
        ribbon.set_workspace_tabs(Some(vec![module.clone()]));
        let by_module = ribbon.tab_titles();
        ribbon.set_workspace_tabs(Some(vec![super::super::native::tab_alias(&module)]));
        assert_eq!(ribbon.tab_titles(), by_module);
        assert!(by_module.len() < titles.len() + ribbon.shipped_tabs().len());
    }

    /// A tab shows when the workspace lets it and it holds a panel that
    /// exists; applying again neither doubles the tabs nor leaks per call.
    #[test]
    fn the_users_tabs_follow_their_panels_and_the_workspace() {
        let mut ribbon = Ribbon::new();
        let shipped = ribbon.modules.len();
        let tabs = [
            tab("MyTools", &["a"]),
            tab("empty", &["missing"]),
            tab("hidden", &["a"]),
        ];
        let panels = [panel("a")];
        ribbon.set_user_ribbon(&tabs, &panels, |alias| alias != "hidden");
        let names = ribbon.user_names.borrow().len();
        for _ in 0..3 {
            ribbon.set_user_ribbon(&tabs, &panels, |alias| alias != "hidden");
        }
        assert_eq!(
            ribbon.user_names.borrow().len(),
            names,
            "applying again keeps nothing new"
        );
        assert_eq!(ribbon.modules.len(), shipped + 1);
        let index = shipped;
        assert_eq!(ribbon.modules[index].id(), "user:MyTools");
        assert_eq!(ribbon.modules[index].ribbon_groups().len(), 1);
        assert!(matches!(
            ribbon.modules[index].ribbon_groups()[0].tools[0],
            RibbonItem::LargeTool(_)
        ));
        // The panel draws at every width, and in the preview.
        ribbon.active = index;
        for mode in [
            CollapseMode::Full,
            CollapseMode::Compact,
            CollapseMode::Collapsed,
        ] {
            let _ = ribbon.tool_area(false, false, false, None, mode);
        }
        let _ = ribbon.user_panel_preview(&panels[0], true, true, None);
        // Key tips: the tab gets one from its title, the button and the
        // folded panel one each, all different.
        let tab = super::super::keytips::made_code("MyTools", &[]);
        assert_eq!(tab, "M");
        let tips = ribbon.user_module_tips(index);
        assert_eq!(tips.len(), 2, "the button and the folded panel");
        let codes: Vec<_> = tips.iter().filter_map(|t| t.code.clone()).collect();
        assert_eq!(codes.len(), 2);
        assert_ne!(codes[0], codes[1]);
        assert_eq!(
            super::super::keytips::made_code("Circle", &["C".into()]),
            "I",
            "the first letter taken: the next"
        );
        ribbon.set_user_ribbon(&[], &[], |_| true);
        assert_eq!(ribbon.modules.len(), shipped);
        assert!(ribbon.active < ribbon.modules.len());
    }
}
