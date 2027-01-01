//! The search above each page's tree: what it looks for, and what it keeps.
//! It looks at the names of the page's own parts (toolbars, tabs and panels,
//! menus …), not at every tool in them.

use iced::Element;

use super::{msg, Ctx, Msg, Node, State, Tab};
use crate::ui::cui::{Menu, MenuItem};
use crate::ui::message::Message;
use crate::ui::style::panel_look as pl;
use crate::ui::toolbars::button::title;

impl State {
    /// The text searched for on page `tab`, as typed.
    pub fn tree_search(&self, tab: Tab) -> &str {
        self.tree_search
            .iter()
            .find_map(|(of, text)| (*of == tab).then_some(text.as_str()))
            .unwrap_or_default()
    }

    /// `text` is searched for on page `tab` until the window closes.
    pub fn set_tree_search(&mut self, tab: Tab, text: String) {
        self.tree_search.retain(|(of, _)| *of != tab);
        if !text.is_empty() {
            self.tree_search.push((tab, text));
        }
    }

    /// Whether the page shown lists only what its search finds.
    pub fn tree_searching(&self) -> bool {
        !self.tree_search(self.node.tab()).trim().is_empty()
    }
}

/// What a name must hold to be kept; empty, every name is.
pub(super) fn needle(ctx: &Ctx<'_>) -> String {
    let typed = ctx.state.tree_search(ctx.state.node.tab());
    typed.trim().to_lowercase()
}

pub(super) fn fits(needle: &str, name: &str) -> bool {
    needle.is_empty() || name.to_lowercase().contains(needle)
}

/// Whether menu `menu` or a submenu in it is kept.
pub(super) fn menu_fits(needle: &str, menu: &Menu) -> bool {
    fits(needle, &crate::ui::menu_bar::shown_title(&menu.title)) || sub_fits(needle, menu)
}

/// Whether a submenu in `menu` is kept.
fn sub_fits(needle: &str, menu: &Menu) -> bool {
    menu.items
        .iter()
        .any(|entry| matches!(entry, MenuItem::Sub(sub) if menu_fits(needle, sub)))
}

/// Whether the page's search keeps something of `node` in the main file
/// (`None`) or partial file `group`.
pub(super) fn finds(ctx: &Ctx<'_>, node: Node, group: Option<&str>) -> bool {
    let needle = &needle(ctx);
    let mine = |key: &str| super::tree::owner(ctx, node, key) == group;
    match node {
        Node::Toolbars => ctx
            .cui
            .toolbars
            .iter()
            .any(|t| fits(needle, &title(&t.title)) && mine(&t.alias)),
        Node::Menus => ctx
            .cui
            .menus
            .iter()
            .any(|m| menu_fits(needle, m) && mine(&m.alias)),
        Node::ShortcutMenus => ctx
            .cui
            .shortcut_menus
            .iter()
            .any(|m| fits(needle, &super::tree::shortcut_title(m)) && mine(&m.alias)),
        Node::Qat => {
            let mut items = ctx.cui.qat.iter().flat_map(|qat| &qat.items);
            group.is_none()
                && items.any(|item| fits(needle, &super::tree::item_label(ctx.cui, item)))
        }
        Node::Workspaces => ctx.cui.switch_list().iter().any(|entry| {
            !entry.is_separator()
                && fits(needle, &crate::ui::cui::workspace_title(&entry.name))
                && mine(&entry.name)
        }),
        Node::RibbonTabs | Node::RibbonPanels => super::ribbon::finds(ctx, node, group, needle),
        Node::MouseButtons | Node::DoubleClick => super::mouse::finds(ctx, node, group, needle),
        Node::Lisp => super::lisp::finds(ctx, group, needle),
        Node::Keyboard => super::keys::finds(ctx, group),
        Node::ObjectProps => super::object_props::finds(needle),
        Node::Aliases => false,
    }
}

/// What the list says when the page's search keeps nothing.
pub(super) fn none_found(ctx: &Ctx<'_>) -> Option<String> {
    if ctx.state.node == Node::Keyboard {
        return super::keys::none_found(ctx);
    }
    if !ctx.state.tree_searching() {
        return None;
    }
    let files = || std::iter::once(None).chain(ctx.partials.iter().map(|g| Some(g.as_str())));
    let nodes = ctx.state.node.tab().nodes();
    let found = nodes
        .iter()
        .any(|node| files().any(|group| finds(ctx, *node, group)));
    (!found).then(|| crate::tr!("cui", "nothing-found"))
}

/// The search field of the page shown.
pub(super) fn field<'a>(ctx: &Ctx<'a>) -> Element<'a, Message> {
    let tab = ctx.state.node.tab();
    let hint = match tab {
        Tab::Keyboard => return super::keys::search(ctx),
        // Its page has a search of its own.
        Tab::Aliases => crate::tr!("ribbon-customize", "aliases-search"),
        Tab::Workspaces => crate::tr!("cui", "search-workspaces"),
        Tab::Ribbon => crate::tr!("cui", "search-ribbon"),
        Tab::Toolbars => crate::tr!("cui", "search-toolbars"),
        Tab::Qat => crate::tr!("cui", "search-qat"),
        Tab::Menus => crate::tr!("cui", "search-menus"),
        Tab::ShortcutMenus => crate::tr!("cui", "search-shortcut-menus"),
        Tab::Mouse => crate::tr!("cui", "search-mouse"),
        Tab::Properties => crate::tr!("cui", "search-objects"),
        Tab::Lisp => crate::tr!("cui", "search-lisp"),
    };
    pl::search_clear(
        &hint,
        ctx.state.tree_search(tab),
        |typed| msg(Msg::TreeSearch(typed)),
        None,
    )
}
