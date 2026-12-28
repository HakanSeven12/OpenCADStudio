//! What a workspace does when it becomes current: the menu bar and its
//! menus, the ribbon and its tabs, the Quick Access Toolbar's place, the
//! panels, and on a real switch the commands it runs (On Switch).

use iced::Task;

use crate::app::OpenCADStudio;
use crate::ui::cui::{palette_layout, PanelState, Tristate, Workspace, WsPanel, WsQat, WsStack};
use crate::ui::dock::{DockGroup, FloatPanel, PanelId};
use crate::ui::message::Message;
use crate::ui::prefs::DockSide;

/// The stack a docked panel of a side is in, as the customization file
/// names it.
fn stack_of(side: DockSide) -> &'static str {
    match side {
        DockSide::Left => palette_layout::LEFT_STACK,
        DockSide::Right => palette_layout::RIGHT_STACK,
    }
}

/// The toolbars `shown` lists, then those of `before` it keeps hidden.
fn with_hidden(
    mut shown: Vec<crate::ui::cui::WorkspaceToolbar>,
    before: &[crate::ui::cui::WorkspaceToolbar],
) -> Vec<crate::ui::cui::WorkspaceToolbar> {
    for toolbar in before.iter().filter(|t| !t.display) {
        if !shown
            .iter()
            .any(|t| t.alias.eq_ignore_ascii_case(&toolbar.alias))
        {
            shown.push(toolbar.clone());
        }
    }
    shown
}

/// Every panel as `now` has it, with the name and other settings `before`
/// gave it; the panels OCS does not have stay as `before`.
pub(crate) fn with_kept(mut now: Vec<WsPanel>, before: &[WsPanel]) -> Vec<WsPanel> {
    for panel in &mut now {
        if let Some(old) = before.iter().find(|p| p.id.eq_ignore_ascii_case(&panel.id)) {
            panel.title = old.title.clone();
            panel.attrs = old.attrs.clone();
        }
    }
    now.extend(
        before
            .iter()
            .filter(|p| PanelId::from_cui_id(&p.id).is_none())
            .cloned(),
    );
    now
}

/// Where a panel floats when its workspace gives no frame.
const FLOAT_AT: (f32, f32) = (300.0, 160.0);
const FLOAT_H: f32 = 420.0;

impl OpenCADStudio {
    /// Switch to workspace `name`, as WSCURRENT and the switch lists do:
    /// it becomes current, and its On Switch commands run, in order.
    pub(crate) fn switch_workspace(&mut self, name: &str) -> Task<Message> {
        let Some(workspace) = self.cui.resolved().workspace(name).cloned() else {
            return Task::none();
        };
        // Switching to the one in use applies it again, as saved.
        if self.prefs.ws_autosave && !workspace.name.eq_ignore_ascii_case(&self.workspace_name()) {
            self.keep_workspace_state();
        }
        self.forget_session_toolbars(&workspace.name);
        let shown = self.set_workspace(&workspace.name);
        // A switch starts on the first tab of the new ribbon.
        self.ribbon.show_first_tab();
        Task::batch([shown, self.run_on_switch(&workspace)])
    }

    /// What workspace `workspace` sets, other than its toolbars (kept per
    /// workspace, see `toolbar_layout`). "Don't change" leaves a setting
    /// as it is.
    pub(crate) fn apply_workspace(&mut self, workspace: &Workspace) -> Task<Message> {
        // First: a save on the way must not take the last workspace's
        // hidden tabs and panels for this one's.
        self.show_workspace_ribbon_hidden(Some(workspace));
        if let Some(on) = workspace.ribbon.value() {
            self.prefs.ribbon_closed = !on;
            self.ribbon.closed = !on;
        }
        if let Some(on) = workspace.menubar.value() {
            self.prefs.show_menu_bar = on;
        }
        self.ribbon.menu_set = self.ribbon.menu_set.next_for(&self.cui, &workspace.name);
        let mut layout = self.ribbon.layout().clone();
        workspace.qat.apply(&mut layout);
        // Its ribbon tabs follow in `show_user_ribbon`.
        if layout != *self.ribbon.layout() {
            self.ribbon.set_layout(layout);
        }
        self.apply_workspace_panels(workspace)
    }

    /// Place, open and close the panels as `workspace` says: each side's
    /// groups in their order, the group in front and whether the side is
    /// folded; the floating ones where they float.
    fn apply_workspace_panels(&mut self, workspace: &Workspace) -> Task<Message> {
        let named: Vec<(PanelId, &WsPanel)> = workspace
            .panels
            .iter()
            .filter_map(|panel| Some((PanelId::from_cui_id(&panel.id)?, panel)))
            // "Don't change" places a panel only while it is open.
            .filter(|(id, panel)| panel.display != Tristate::Keep || self.dock_panel_wanted(*id))
            .collect();
        for (id, panel) in &named {
            if panel.state == Some(PanelState::Floating) {
                let (x, y) = FLOAT_AT;
                self.dock_ui.dock.float(FloatPanel::new(
                    *id,
                    panel.float_x.unwrap_or(x),
                    panel.float_y.unwrap_or(y),
                    panel.float_width.unwrap_or_else(|| id.default_width()),
                    panel.float_height.unwrap_or(FLOAT_H),
                ));
            }
        }
        for side in [DockSide::Left, DockSide::Right] {
            self.place_side(side, &named, &workspace.stacks);
        }
        let mut tasks = Vec::new();
        for (id, panel) in &named {
            let open = self.dock_panel_wanted(*id);
            match panel.display {
                Tristate::Off if open => tasks.push(self.dock_set_open(*id, false)),
                Tristate::On if !open => tasks.push(self.dock_set_open(*id, true)),
                _ => {}
            }
        }
        Task::batch(tasks)
    }

    /// Side `side`'s groups as `named` says (see `palette_layout` for
    /// how they are written), the group in front and whether the side is
    /// folded.
    fn place_side(&mut self, side: DockSide, named: &[(PanelId, &WsPanel)], stacks: &[WsStack]) {
        let wanted = match side {
            DockSide::Left => PanelState::Left,
            DockSide::Right => PanelState::Right,
        };
        let panels: Vec<&WsPanel> = named
            .iter()
            .filter(|(_, p)| p.state == Some(wanted))
            .map(|(_, p)| *p)
            .collect();
        if panels.is_empty() {
            return;
        }
        let setting = stacks
            .iter()
            .find(|s| s.id.eq_ignore_ascii_case(stack_of(side)));
        let tall = self.dock_group_height();
        let (read, front) = palette_layout::read_side(&panels, setting.map(|s| s.active.as_str()));
        let groups: Vec<DockGroup> = read
            .into_iter()
            .filter_map(|group| {
                // Heights as shares of the group's height, around 1 as the
                // dock keeps them (it bounds a share).
                let (panels, heights): (Vec<PanelId>, Vec<f32>) = group
                    .panels
                    .iter()
                    .zip(group.heights(tall))
                    .filter_map(|((id, _), height)| Some((PanelId::from_cui_id(id)?, height)))
                    .unzip();
                let mean = heights.iter().sum::<f32>() / heights.len().max(1) as f32;
                let weights: Vec<f32> = heights
                    .iter()
                    .map(|h| if mean > 0.0 { h / mean } else { 1.0 })
                    .collect();
                let first = *panels.first()?;
                let mut dock_group = DockGroup::single(first);
                dock_group.panels = panels;
                dock_group.weights = weights;
                dock_group.width = group.width.unwrap_or(0.0);
                Some(dock_group)
            })
            .collect();
        let dock = &mut self.dock_ui.dock;
        dock.place_groups(side, groups);
        dock.show_group(side, front);
        if let Some(setting) = setting {
            let fold = palette_layout::SideFold::from_key(&setting.collapse);
            dock.set_edge_auto_hide(side, fold == palette_layout::SideFold::AutoHide);
            dock.set_folded(side, fold == palette_layout::SideFold::Folded);
        }
    }

    /// WSAUTOSAVE: the workspace in use keeps how its panels, menu bar,
    /// ribbon, toolbars and their button size are now, on a switch and
    /// when OCS closes. Settings it leaves alone ("Don't change") stay
    /// so. A user file that cannot be written keeps it for this session,
    /// and says so once.
    pub(crate) fn keep_workspace_state(&mut self) {
        let name = self.workspace_name();
        let Some(before) = self.cui.resolved().workspace(&name).cloned() else {
            return;
        };
        let mut after = before.clone();
        (after.panels, after.stacks) = self.palettes_to_keep(&before);
        if after.menubar != Tristate::Keep {
            after.menubar = Tristate::of(self.prefs.show_menu_bar);
        }
        if after.ribbon != Tristate::Keep {
            after.ribbon = Tristate::of(!self.ribbon.closed);
        }
        if after.qat != WsQat::Keep {
            after.qat = WsQat::of(self.ribbon.layout());
        }
        // Toolbars moved this session; the ones it keeps hidden stay.
        if let Some(layout) = self.prefs.toolbar_layouts.get(&name) {
            after.toolbars = with_hidden(layout.to_workspace(), &before.toolbars);
        }
        after.button_size = self.toolbar_button_size();
        if after == before {
            return;
        }
        let mut user = self.cui.user().clone();
        if crate::ui::cui::edit::edit_workspace(&mut user, self.cui.resolved(), &name, |w| {
            *w = after
        })
        .is_err()
        {
            return;
        }
        self.cui.set_user(user);
        self.cui_changed();
        if crate::ui::cui::store::save_user(self.cui.user()).is_err()
            && !self.lifecycle.layout_not_saved_told
        {
            self.lifecycle.layout_not_saved_told = true;
            self.command_line
                .push_error(&crate::tr!("cui", "layout-not-saved"));
        }
    }

    /// The palettes and side settings `workspace` keeps: those on screen,
    /// or its own as they are when the screen already shows them. So a
    /// workspace that names only a few palettes, as the shipped ones do,
    /// is not written out as changed.
    fn palettes_to_keep(&self, workspace: &Workspace) -> (Vec<WsPanel>, Vec<WsStack>) {
        let panels = self.workspace_panels_now();
        let stacks = self.workspace_stacks_now(&workspace.stacks);
        if self.shows_palettes_of(workspace, &panels, &stacks) {
            return (workspace.panels.clone(), workspace.stacks.clone());
        }
        (with_kept(panels, &workspace.panels), stacks)
    }

    /// Whether the screen (`now`, `stacks`) shows the palettes as
    /// `workspace` says: the same ones open, in the same groups and sizes.
    /// Where it gives no size, the usual one counts; where a closed palette
    /// is does not.
    fn shows_palettes_of(
        &self,
        workspace: &Workspace,
        now: &[WsPanel],
        stacks: &[WsStack],
    ) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() < 1.0;
        let mut open = Vec::new();
        for panel in now {
            let shown = panel.display == Tristate::On;
            let Some(named) = workspace
                .panels
                .iter()
                .find(|p| p.id.eq_ignore_ascii_case(&panel.id))
            else {
                if shown {
                    return false;
                }
                continue;
            };
            if panel.display != Tristate::Keep
                && named.display != Tristate::Keep
                && named.display != panel.display
            {
                return false;
            }
            // A palette placed nowhere may be anywhere.
            if !shown || named.state.is_none() {
                continue;
            }
            if named.state != panel.state {
                return false;
            }
            if panel.state == Some(PanelState::Floating) {
                let usual = PanelId::from_cui_id(&panel.id).map_or(0.0, |id| id.default_width());
                let same = |now: Option<f32>, named: Option<f32>, usual: f32| {
                    near(now.unwrap_or(usual), named.unwrap_or(usual))
                };
                if !(same(panel.float_x, named.float_x, FLOAT_AT.0)
                    && same(panel.float_y, named.float_y, FLOAT_AT.1)
                    && same(panel.float_width, named.float_width, usual)
                    && same(panel.float_height, named.float_height, FLOAT_H))
                {
                    return false;
                }
            } else {
                open.push((panel, named));
            }
        }
        [DockSide::Left, DockSide::Right].into_iter().all(|side| {
            let state = match side {
                DockSide::Left => PanelState::Left,
                DockSide::Right => PanelState::Right,
            };
            let (now, named): (Vec<&WsPanel>, Vec<&WsPanel>) = open
                .iter()
                .filter(|(panel, _)| panel.state == Some(state))
                .copied()
                .unzip();
            if now.is_empty() {
                return true;
            }
            let setting = |stacks: &[WsStack]| {
                let stack = stacks
                    .iter()
                    .find(|s| s.id.eq_ignore_ascii_case(stack_of(side)));
                stack.map(|s| {
                    let fold = palette_layout::SideFold::from_key(&s.collapse);
                    (s.active.clone(), fold)
                })
            };
            let (now_set, named_set) = (setting(stacks), setting(&workspace.stacks));
            let active = |set: &Option<(String, palette_layout::SideFold)>| {
                set.as_ref().map(|(active, _)| active.clone())
            };
            let fold = |set: &Option<(String, palette_layout::SideFold)>| {
                set.as_ref()
                    .map_or_else(Default::default, |(_, fold)| *fold)
            };
            let (now, now_front) = palette_layout::read_side(&now, active(&now_set).as_deref());
            let (named, named_front) =
                palette_layout::read_side(&named, active(&named_set).as_deref());
            fold(&now_set) == fold(&named_set)
                && now_front == named_front
                && now.len() == named.len()
                && now
                    .iter()
                    .zip(&named)
                    .all(|(now, named)| self.same_group(now, named))
        })
    }

    /// Whether two docked groups hold the same palettes in the same order,
    /// as wide and with the same shares of the height.
    fn same_group(
        &self,
        now: &palette_layout::PaletteGroup,
        named: &palette_layout::PaletteGroup,
    ) -> bool {
        // A group never sized is as wide as its widest palette.
        let usual = || {
            now.panels
                .iter()
                .filter_map(|(id, _)| PanelId::from_cui_id(id))
                .map(|id| self.dock_ui.dock.settings(id).width)
                .fold(0.0, f32::max)
        };
        let shares = |group: &palette_layout::PaletteGroup| -> Vec<f32> {
            let heights = group.heights(self.dock_group_height());
            let sum: f32 = heights.iter().sum::<f32>().max(1.0);
            heights.iter().map(|height| height / sum).collect()
        };
        now.panels.len() == named.panels.len()
            && now
                .panels
                .iter()
                .zip(&named.panels)
                .all(|((a, _), (b, _))| a.eq_ignore_ascii_case(b))
            && now
                .width
                .is_none_or(|width| (width - named.width.unwrap_or_else(usual)).abs() < 1.0)
            && shares(now)
                .iter()
                .zip(shares(named))
                .all(|(a, b)| (a - b).abs() < 0.01)
    }

    /// The palettes `before` names and `after` does not (its changes went
    /// back to the shipped workspace) close.
    pub(crate) fn close_unnamed_palettes(
        &mut self,
        before: &Workspace,
        after: &Workspace,
    ) -> Task<Message> {
        let names = |workspace: &Workspace, id: PanelId| {
            workspace
                .panels
                .iter()
                .any(|p| PanelId::from_cui_id(&p.id) == Some(id))
        };
        let gone: Vec<PanelId> = PanelId::ALL
            .into_iter()
            .filter(|id| names(before, *id) && !names(after, *id))
            .filter(|id| !id.opened_by_its_command() && self.dock_panel_wanted(*id))
            .collect();
        Task::batch(gone.into_iter().map(|id| self.dock_set_open(id, false)))
    }

    /// WSAUTOSAVE, on Apply in Customize: palettes moved while the window
    /// was open stay where they are, unless the window changed the
    /// palettes of the workspace in use; then its changes count.
    pub(crate) fn keep_live_palettes(&self, draft: &mut crate::ui::cui::merge::Cui) {
        let name = self.workspace_name();
        let (Some(saved), Some(edited)) = (
            self.cui.resolved().workspace(&name),
            draft.resolved().workspace(&name),
        ) else {
            return;
        };
        if saved.panels != edited.panels || saved.stacks != edited.stacks {
            return;
        }
        let (panels, stacks) = self.palettes_to_keep(edited);
        if panels == edited.panels && stacks == edited.stacks {
            return;
        }
        let mut user = draft.user().clone();
        if crate::ui::cui::edit::edit_workspace(&mut user, draft.resolved(), &name, |w| {
            w.panels = panels;
            w.stacks = stacks;
        })
        .is_ok()
        {
            draft.set_user(user);
        }
    }

    /// The panels as they are now, as a workspace keeps them (WSSAVE):
    /// see `palette_layout` for how the groups are written.
    pub(crate) fn workspace_panels_now(&self) -> Vec<WsPanel> {
        let dock = &self.dock_ui.dock;
        // A palette's share of its group's height, written in pixels.
        let tall = self.dock_group_height();
        let pixels = |weight: f32, all: &[f32]| {
            let sum: f32 = all.iter().sum();
            if sum > 0.0 {
                (weight / sum * tall).round().max(1.0)
            } else {
                tall
            }
        };
        // Each side's palettes where `palette_layout` writes them.
        let docked: Vec<(DockSide, Vec<(PanelId, palette_layout::PanelPos)>)> =
            [DockSide::Left, DockSide::Right]
                .into_iter()
                .map(|side| {
                    let groups: Vec<palette_layout::PaletteGroup> = dock
                        .groups(side)
                        .iter()
                        .enumerate()
                        .map(|(gi, group)| palette_layout::PaletteGroup {
                            panels: group
                                .panels
                                .iter()
                                .zip(&group.weights)
                                .filter_map(|(id, w)| {
                                    Some((
                                        id.cui_id()?.to_string(),
                                        Some(pixels(*w, &group.weights)),
                                    ))
                                })
                                .collect(),
                            width: Some(dock.group_width(side, gi)),
                        })
                        .filter(|group| !group.panels.is_empty())
                        .collect();
                    let positions = palette_layout::write_side(&groups)
                        .into_iter()
                        .filter_map(|(id, pos)| Some((PanelId::from_cui_id(&id)?, pos)))
                        .collect();
                    (side, positions)
                })
                .collect();
        PanelId::ALL
            .into_iter()
            .filter_map(|id| {
                let cui_id = id.cui_id()?;
                let mut panel = WsPanel {
                    id: cui_id.to_string(),
                    title: crate::t!(id.title()).into_owned(),
                    display: if id.opened_by_its_command() {
                        Tristate::Keep
                    } else {
                        Tristate::of(self.dock_panel_wanted(id))
                    },
                    ..WsPanel::default()
                };
                if let Some(rect) = dock.float_rect(id) {
                    panel.state = Some(PanelState::Floating);
                    panel.float_x = Some(rect.x);
                    panel.float_y = Some(rect.y);
                    panel.float_width = Some(rect.w);
                    panel.float_height = Some(rect.h);
                } else if let Some((side, pos)) = docked
                    .iter()
                    .find_map(|(side, list)| Some((*side, list.iter().find(|(p, _)| *p == id)?.1)))
                {
                    panel.state = Some(match side {
                        DockSide::Left => PanelState::Left,
                        DockSide::Right => PanelState::Right,
                    });
                    panel.stack = stack_of(side).to_string();
                    panel.order = Some(pos.order);
                    panel.group = Some(pos.group);
                    panel.dock_y = Some(pos.row as f32);
                    panel.dock_height = pos.height;
                    panel.dock_width = pos.width;
                }
                Some(panel)
            })
            .collect()
    }

    /// Each side's stack settings as they are now: the panel in front and
    /// whether the side is folded. Stacks of other names stay as `before`.
    pub(crate) fn workspace_stacks_now(&self, before: &[WsStack]) -> Vec<WsStack> {
        let dock = &self.dock_ui.dock;
        let mut stacks: Vec<WsStack> = before
            .iter()
            .filter(|s| {
                ![DockSide::Left, DockSide::Right]
                    .iter()
                    .any(|d| s.id.eq_ignore_ascii_case(stack_of(*d)))
            })
            .cloned()
            .collect();
        for side in [DockSide::Left, DockSide::Right] {
            let Some(group) = dock.groups(side).get(dock.shown(side)) else {
                continue;
            };
            stacks.push(WsStack {
                id: stack_of(side).to_string(),
                active: group
                    .panels
                    .first()
                    .and_then(|id| id.cui_id())
                    .unwrap_or_default()
                    .to_string(),
                collapse: self.side_fold(side).key().to_string(),
            });
        }
        stacks
    }

    /// The height a docked group has, in pixels (a window not drawn yet
    /// counts as a usual one).
    fn dock_group_height(&self) -> f32 {
        let (_, tall) = self.dock_workspace_size();
        if tall > 0.0 {
            tall
        } else {
            FLOAT_H * 2.0
        }
    }

    /// How `side` shows its palettes now. An edge auto-hides by its own
    /// setting (a narrow window makes both do so, which is not kept).
    fn side_fold(&self, side: DockSide) -> palette_layout::SideFold {
        let dock = &self.dock_ui.dock;
        let auto_hide = match side {
            DockSide::Left => dock.auto_hide.0,
            DockSide::Right => dock.auto_hide.1,
        };
        if auto_hide {
            palette_layout::SideFold::AutoHide
        } else if dock.folded(side) {
            palette_layout::SideFold::Folded
        } else {
            palette_layout::SideFold::Open
        }
    }

    /// Run `workspace`'s On Switch commands, in order, each once.
    fn run_on_switch(&mut self, workspace: &Workspace) -> Task<Message> {
        let macros: Vec<String> = workspace
            .on_switch
            .iter()
            .filter_map(|id| self.cui.resolved().command(id))
            .map(|c| c.macro_.clone())
            .filter(|m| !m.trim().is_empty())
            .collect();
        Task::batch(
            macros
                .into_iter()
                .map(|m| self.update(Message::MenuCommand(m)))
                .collect::<Vec<_>>(),
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;
    use crate::ui::cui::{Tristate, WsPanel, WsRef};
    use crate::ui::dock::PanelId;

    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    /// Put `change` into workspace "Drafting & Annotation" (the user's copy).
    fn change(app: &mut OpenCADStudio, change: impl FnOnce(&mut crate::ui::cui::Workspace)) {
        app.edit_cui(|user, resolved| {
            crate::ui::cui::edit::edit_workspace(user, resolved, "Drafting & Annotation", change)
        });
    }

    #[test]
    fn a_workspace_listing_one_shipped_tab_hides_the_others() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = app();
        let tabs: Vec<String> = app
            .ribbon
            .shipped_tabs()
            .iter()
            .map(|(id, _)| id.to_string())
            .collect();
        let titles = |app: &OpenCADStudio| app.ribbon.tab_titles().len();
        app.ribbon.set_workspace_tabs(None);
        let all = titles(&app);
        let keep = tabs[0].clone();
        change(&mut app, |w| w.ribbon_tabs = Some(vec![WsRef::new(keep)]));
        let _ = app.switch_workspace("Drafting & Annotation");
        assert!(titles(&app) < all);
        // The tabs the user hid are not touched.
        assert!(app.ribbon.layout().hidden_tabs.is_empty());
        // A list of none shows them all again.
        change(&mut app, |w| w.ribbon_tabs = None);
        let _ = app.switch_workspace("Drafting & Annotation");
        assert_eq!(titles(&app), all);
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// At start the workspace in use shows only the tabs it lists, as it
    /// does after a switch.
    #[test]
    fn the_workspace_in_use_at_start_shows_only_its_tabs() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = app();
        let _ = app.set_workspace("Drafting & Annotation");
        let titles = |app: &OpenCADStudio| app.ribbon.tab_titles().len();
        app.ribbon.set_workspace_tabs(None);
        let all = titles(&app);
        let keep = app.ribbon.shipped_tabs()[0].0.to_string();
        change(&mut app, |w| w.ribbon_tabs = Some(vec![WsRef::new(keep)]));
        // A fresh start: the ribbon shows every tab until the file is read.
        app.ribbon.set_workspace_tabs(None);
        assert_eq!(titles(&app), all);
        app.load_customization();
        assert!(titles(&app) < all);
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// Loading a file leaves the workspace in use alone, also when the file
    /// marks one of its own as the default. Its workspace, once in use,
    /// comes up at start on the first of its tabs.
    #[test]
    fn a_partial_files_workspace_waits_to_be_picked() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = app();
        let _ = app.set_workspace("Drafting & Annotation");
        // As in a first session: no workspace picked yet.
        app.prefs.workspace.clear();
        let before = app.workspace_name();
        let file = crate::ui::cui::xml::read(
            "<CustSection><Header><WorkspaceRoot>\
             <Workspace UID=\"wsAcme\" DefaultWorkspace=\"1\"><Name>Acme</Name><WSRibbonRoot>\
             <WSRibbonTabSourceReference MenuGroup=\"ACME\" TabId=\"rtAcme\"/></WSRibbonRoot>\
             </Workspace></WorkspaceRoot></Header>\
             <MenuGroup Name=\"ACME\"><MacroGroup Name=\"Go\"><MenuMacro UID=\"go\"><Macro>\
             <Name>Go</Name><Command>^C^C_LINE</Command></Macro></MenuMacro></MacroGroup>\
             <MenuRoot><RibbonRoot><RibbonPanelSourceCollection>\
             <RibbonPanelSource UID=\"rpAcme\" Text=\"Acme\"><RibbonRow>\
             <RibbonCommandButton MenuMacroID=\"go\"/></RibbonRow></RibbonPanelSource>\
             </RibbonPanelSourceCollection><RibbonTabSourceCollection>\
             <RibbonTabSource UID=\"rtAcme\" Text=\"Acme\">\
             <RibbonPanelSourceReference PanelId=\"rpAcme\"/></RibbonTabSource>\
             </RibbonTabSourceCollection></RibbonRoot></MenuRoot></MenuGroup></CustSection>",
        )
        .expect("reads");
        assert!(file.workspaces[0].default);
        app.finish_partial_load("acme.cui", Ok((file, String::new())));
        assert_eq!(app.workspace_name(), before);
        app.start_in_default_workspace();
        assert_eq!(app.workspace_name(), before);

        let _ = app.set_workspace("Acme");
        assert_eq!(app.workspace_name(), "Acme");
        let shown = app.ribbon.tab_state("").0;
        assert!(shown.to_ascii_lowercase().contains("rtacme"), "{shown}");
        let _ = app.dispatch_command("CUIUNLOAD ACME");
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// A drop-down's items and a panel's launcher in a loaded file run OCS's
    /// command where the file names it differently, as its buttons do.
    #[test]
    fn a_loaded_drop_down_runs_ocss_command() {
        use crate::modules::RibbonItem;
        let _file = crate::app::update::customization_file_lock();
        let mut app = app();
        let file = crate::ui::cui::xml::read(
            "<CustSection><Header><WorkspaceRoot>\
             <Workspace UID=\"wsAcme\"><Name>Acme</Name><WSRibbonRoot>\
             <WSRibbonTabSourceReference MenuGroup=\"ACME\" TabId=\"rtAcme\"/></WSRibbonRoot>\
             </Workspace></WorkspaceRoot></Header>\
             <MenuGroup Name=\"ACME\"><MacroGroup Name=\"Go\">\
             <MenuMacro UID=\"go\"><Macro><Name>Go</Name>\
             <Command>^C^C_AeccCreateProfileFromSurface </Command></Macro></MenuMacro>\
             <MenuMacro UID=\"line\"><Macro><Name>Line</Name>\
             <Command>^C^C_LINE</Command></Macro></MenuMacro></MacroGroup>\
             <MenuRoot><RibbonRoot><RibbonPanelSourceCollection>\
             <RibbonPanelSource UID=\"rpAcme\" Text=\"Acme\"><RibbonRow>\
             <RibbonSplitButton Id=\"pick\" Text=\"Pick\">\
             <RibbonCommandButton MenuMacroID=\"line\"/>\
             <RibbonCommandButton MenuMacroID=\"go\"/></RibbonSplitButton></RibbonRow>\
             </RibbonPanelSource></RibbonPanelSourceCollection><RibbonTabSourceCollection>\
             <RibbonTabSource UID=\"rtAcme\" Text=\"Acme\">\
             <RibbonPanelSourceReference PanelId=\"rpAcme\"/></RibbonTabSource>\
             </RibbonTabSourceCollection></RibbonRoot></MenuRoot></MenuGroup></CustSection>",
        )
        .expect("reads");
        app.finish_partial_load("acme.cui", Ok((file, String::new())));
        let _ = app.set_workspace("Acme");
        let tab = app.ribbon.tab_state("").0;
        let items = app
            .ribbon
            .module_groups(&tab)
            .iter()
            .flat_map(|group| &group.tools)
            .find_map(|item| match item {
                RibbonItem::Dropdown { id, items, .. }
                | RibbonItem::LabeledDropdown { id, items, .. }
                | RibbonItem::LargeDropdown { id, items, .. } => Some((*id, items.clone())),
                _ => None,
            });
        let (dropdown_id, items) = items.expect("the drop-down");
        for (at, runs) in [(0, "LINE"), (1, "CREATESURFACEPROFILE")] {
            let _ = app.update(crate::ui::message::Message::DropdownSelectItem {
                dropdown_id,
                cmd: items[at].0,
            });
            let running = app.tabs[app.active_tab].active_cmd.as_ref();
            assert_eq!(running.map(|c| c.name()), Some(runs), "{}", items[at].0);
        }
        let _ = app.dispatch_command("CUIUNLOAD ACME");
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// The workspace of a loaded file that shows all its menus shows those,
    /// not OCS's beside them; OCS's own workspaces keep theirs.
    #[test]
    fn a_loaded_workspace_shows_its_files_menus_alone() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = app();
        let titles = |app: &OpenCADStudio| -> Vec<String> {
            let menus = app.ribbon.menu_set.menus().iter();
            menus.map(|m| m.alias.clone()).collect()
        };
        let _ = app.set_workspace("Drafting & Annotation");
        let shipped = titles(&app);
        let file = crate::ui::cui::xml::read(
            "<CustSection><Header><WorkspaceRoot>\
             <Workspace UID=\"wsAcme\"><Name>Acme</Name><WSPopRoot>\
             <WSPop MenuGroup=\"ACME\" pUID=\"mnOne\" Display=\"1\"/>\
             <WSPop MenuGroup=\"ACME\" pUID=\"mnTwo\" Display=\"1\"/></WSPopRoot>\
             </Workspace></WorkspaceRoot></Header>\
             <MenuGroup Name=\"ACME\"><MenuRoot><PopMenuRoot>\
             <PopMenu UID=\"mnOne\"><Alias>One</Alias><Name>One</Name></PopMenu>\
             <PopMenu UID=\"mnTwo\"><Alias>Two</Alias><Name>Two</Name></PopMenu>\
             </PopMenuRoot></MenuRoot></MenuGroup></CustSection>",
        )
        .expect("reads");
        assert_eq!(file.menus.len(), 2);
        app.finish_partial_load("acme.cui", Ok((file, String::new())));
        assert_eq!(titles(&app), shipped);
        let _ = app.set_workspace("Acme");
        let shown = titles(&app);
        assert_eq!(shown.len(), 2, "{shown:?}");
        assert!(shown.iter().all(|m| m.starts_with("ACME:")), "{shown:?}");
        let _ = app.set_workspace("Drafting & Annotation");
        assert_eq!(titles(&app), shipped);
        let _ = app.dispatch_command("CUIUNLOAD ACME");
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    #[test]
    fn the_menu_bar_shows_the_workspace_menus_in_order() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = app();
        change(&mut app, |w| {
            w.menus = Some(vec![WsRef::new("mnEdit"), WsRef::new("mnFile")]);
        });
        let _ = app.switch_workspace("Drafting & Annotation");
        let aliases: Vec<String> = app
            .ribbon
            .menu_set
            .menus()
            .iter()
            .map(|m| m.alias.clone())
            .collect();
        assert_eq!(aliases, ["mnEdit", "mnFile"]);
    }

    #[test]
    fn on_switch_runs_its_commands_and_none_when_empty() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = app();
        let running = |app: &OpenCADStudio| app.tabs[app.active_tab].active_cmd.is_some();
        let _ = app.switch_workspace("Drafting & Annotation");
        assert!(!running(&app));
        app.edit_cui(|user, _| {
            user.commands.push(crate::ui::cui::command::CommandDef {
                id: "test-line".into(),
                name: "Line".into(),
                macro_: "^C^C_LINE".into(),
                ..Default::default()
            });
            Ok(())
        });
        change(&mut app, |w| w.on_switch = vec!["test-line".into()]);
        // Making it current without switching (Apply, WSSAVE) runs nothing.
        let _ = app.set_workspace("Drafting & Annotation");
        assert!(!running(&app));
        let _ = app.switch_workspace("Drafting & Annotation");
        assert!(running(&app));
    }

    #[test]
    fn wsautosave_keeps_the_panels_of_the_workspace_left() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = app();
        let layers = |display| WsPanel {
            id: "LAYERS".into(),
            display,
            ..WsPanel::default()
        };
        change(&mut app, |w| w.panels = vec![layers(Tristate::Off)]);
        let _ = app.switch_workspace("Drafting & Annotation");
        let _ = app.dock_set_open(PanelId::Layers, true);
        // Off: the workspace stays as saved.
        app.prefs.ws_autosave = false;
        let _ = app.switch_workspace("Classic");
        let kept = |app: &OpenCADStudio| {
            let ribbon = app
                .cui
                .resolved()
                .workspace("Drafting & Annotation")
                .unwrap();
            ribbon
                .panels
                .iter()
                .find(|p| p.id == "LAYERS")
                .unwrap()
                .display
        };
        assert_eq!(kept(&app), Tristate::Off);
        // On: it keeps the panel open.
        let _ = app.switch_workspace("Drafting & Annotation");
        let _ = app.dock_set_open(PanelId::Layers, true);
        app.prefs.ws_autosave = true;
        let _ = app.switch_workspace("Classic");
        assert_eq!(kept(&app), Tristate::On);
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// A workspace hides the Quick Access Toolbar, puts it somewhere or
    /// leaves it alone; one that leaves it alone keeps doing so when what is
    /// on screen is saved into it.
    #[test]
    fn a_workspace_hides_places_or_leaves_the_quick_access_toolbar() {
        use crate::ui::cui::WsQat;
        use crate::ui::ribbon::QatPosition;
        let _file = crate::app::update::customization_file_lock();
        let mut app = app();
        let shown = |app: &OpenCADStudio| WsQat::of(app.ribbon.layout());
        change(&mut app, |w| w.qat = WsQat::Hidden);
        let _ = app.switch_workspace("Drafting & Annotation");
        assert_eq!(shown(&app), WsQat::Hidden);
        let below = WsQat::At(QatPosition::BelowRibbon);
        change(&mut app, |w| w.qat = below);
        let _ = app.switch_workspace("Drafting & Annotation");
        assert_eq!(shown(&app), below);
        change(&mut app, |w| w.qat = WsQat::Keep);
        let _ = app.switch_workspace("Drafting & Annotation");
        assert_eq!(shown(&app), below);
        app.prefs.ws_autosave = true;
        let _ = app.switch_workspace("Classic");
        let saved = app
            .cui
            .resolved()
            .workspace("Drafting & Annotation")
            .unwrap();
        assert_eq!(saved.qat, WsQat::Keep);
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// Every group of a side comes back as it was: its palettes stacked in
    /// order, the group in front, the side folded or auto-hiding.
    #[test]
    fn a_workspace_keeps_every_palette_group() {
        use crate::ui::prefs::DockSide;
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&Default::default());
        let mut app = app();
        app.prefs.ws_autosave = true;
        let _ = app.switch_workspace("Drafting & Annotation");
        let _ = app.dock_set_open(PanelId::Properties, true);
        let _ = app.dock_set_open(PanelId::GraphicAttributes, true);
        let _ = app.dock_set_open(PanelId::Layers, true);
        let dock = &mut app.dock_ui.dock;
        dock.dock(PanelId::Properties, DockSide::Left, 0);
        dock.join_group(PanelId::GraphicAttributes, DockSide::Left, 0, 1);
        dock.dock(PanelId::Layers, DockSide::Left, 1);
        dock.show_group(DockSide::Left, 1);
        dock.set_folded(DockSide::Left, true);
        dock.set_edge_auto_hide(DockSide::Right, true);
        let before: Vec<Vec<PanelId>> = dock
            .groups(DockSide::Left)
            .iter()
            .map(|g| g.panels.clone())
            .collect();
        let _ = app.switch_workspace("Classic");
        // Scatter them, then come back.
        let dock = &mut app.dock_ui.dock;
        dock.dock(PanelId::GraphicAttributes, DockSide::Right, 0);
        dock.dock(PanelId::Layers, DockSide::Right, 0);
        dock.set_folded(DockSide::Left, false);
        dock.set_edge_auto_hide(DockSide::Right, false);
        app.prefs.ws_autosave = false;
        let _ = app.switch_workspace("Drafting & Annotation");
        let dock = &app.dock_ui.dock;
        let after: Vec<Vec<PanelId>> = dock
            .groups(DockSide::Left)
            .iter()
            .map(|g| g.panels.clone())
            .take(before.len())
            .collect();
        assert_eq!(after, before);
        assert_eq!(dock.shown(DockSide::Left), 1);
        assert!(dock.folded(DockSide::Left));
        assert!(dock.edge_auto_hide(DockSide::Right));
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// WSAUTOSAVE: Customize opens with the palettes as they are on
    /// screen, so a palette changed there and applied keeps its group.
    #[test]
    fn customize_shows_and_applies_the_palette_groups_on_screen() {
        use crate::ui::prefs::DockSide;
        use crate::ui::window::cui_editor::Msg;
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&Default::default());
        let mut app = app();
        app.prefs.ws_autosave = true;
        let _ = app.switch_workspace("Drafting & Annotation");
        let _ = app.dock_set_open(PanelId::Properties, true);
        let _ = app.dock_set_open(PanelId::GraphicAttributes, true);
        let dock = &mut app.dock_ui.dock;
        dock.dock(PanelId::Properties, DockSide::Left, 0);
        dock.join_group(PanelId::GraphicAttributes, DockSide::Left, 0, 1);
        let _ = app.open_customize(None);
        let Some(draft) = app.cui_editor.as_mut().and_then(|s| s.draft.as_mut()) else {
            panic!("Customize is open");
        };
        let mut user = draft.cui.user().clone();
        crate::ui::cui::edit::edit_workspace(
            &mut user,
            draft.cui.resolved(),
            "Drafting & Annotation",
            |w| {
                for panel in &mut w.panels {
                    if panel.id.eq_ignore_ascii_case("PROPERTIES") {
                        panel.dock_width = Some(500.0);
                    }
                }
            },
        )
        .expect("edits");
        draft.cui.set_user(user);
        let _ = app.update(crate::ui::message::Message::Cui(
            crate::ui::cui::Msg::Editor(Msg::Apply),
        ));
        let groups = app.dock_ui.dock.groups(DockSide::Left);
        assert!(groups.iter().any(|g| g.panels
            == [PanelId::Properties, PanelId::GraphicAttributes]
            && g.width.round() == 500.0));
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// Reverted to the defaults in Manage and applied, the workspace in use
    /// closes the palettes opened in it, and is not listed as changed when
    /// Customize opens again.
    #[test]
    fn a_reverted_workspace_closes_its_palettes_and_stays_reverted() {
        use crate::ui::window::cui_editor::{Dialog, Msg};
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&Default::default());
        let mut app = app();
        app.prefs.ws_autosave = true;
        let _ = app.switch_workspace("Classic");
        let _ = app.switch_workspace("Drafting & Annotation");
        let _ = app.dock_set_open(PanelId::Layers, true);
        let _ = app.open_customize(None);
        assert!(app.cui.user().workspace("Drafting & Annotation").is_some());
        for msg in [
            Msg::Dialog(Some(Dialog::Manage)),
            Msg::ManageAll(false),
            Msg::ManageOk,
            Msg::Ok,
        ] {
            let _ = app.update(crate::ui::message::Message::Cui(
                crate::ui::cui::Msg::Editor(msg),
            ));
        }
        assert!(!app.dock_panel_wanted(PanelId::Layers));
        let _ = app.open_customize(None);
        assert_eq!(app.cui.user().workspace("Drafting & Annotation"), None);
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }
}
