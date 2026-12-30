//! The Customize window's frame, as the Options window's: the rail of
//! pages on the left (a page list on a narrow screen), the page on the
//! right (its title, the preview, the three columns) and the footer.

use iced::widget::{column, container, row, scrollable, text, Space};
use iced::{Element, Length};

use super::{msg, props, tools, tree, tree_menu, Ctx, Dialog, Msg, Node, Tab, TreeTarget};
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;
use crate::ui::style::panel_look as pl;
use crate::ui::style::ribbon_metrics as rm;
use crate::ui::style::settings as ss;
use crate::ui::style::toolbar_metrics as tm;
use crate::ui::toolbars::floating::ItemPick;

/// The room between the files menu and its button.
const FILES_MENU_GAP: f32 = 4.0;
/// The tree's and the Command List's height in a narrow window, where the
/// columns stack.
pub(super) const NARROW_LIST_H: f32 = 300.0;

/// The pages of the rail, by group.
fn groups() -> [(String, &'static [Tab]); 3] {
    [
        (
            crate::tr!("cui", "group-interface"),
            &[
                Tab::Workspaces,
                Tab::Ribbon,
                Tab::Toolbars,
                Tab::Qat,
                Tab::Menus,
                Tab::ShortcutMenus,
            ],
        ),
        (
            crate::tr!("cui", "group-input"),
            &[Tab::Mouse, Tab::Keyboard, Tab::Aliases],
        ),
        (crate::tr!("cui", "group-objects"), &[Tab::Properties]),
    ]
}

pub fn view_window<'a>(ctx: Ctx<'a>) -> Element<'a, Message> {
    let state = ctx.state;
    let tab = state.node.tab();
    let narrow = crate::ui::narrow();
    let side = if narrow {
        page_list(tab)
    } else {
        rail(&ctx, tab)
    };
    // The page's room either side; the preview alone runs on to the
    // window's right edge.
    let margin = if narrow { 16.0 } else { 28.0 };
    let content = match page(&ctx) {
        // The keys and the aliases: a card of rows in place of the columns.
        Some(page) => container(page).padding([0.0, margin]).into(),
        None => columns(&ctx, narrow, margin),
    };
    let header = container(pl::page_header(tab.label(), tab.hint())).padding([0.0, margin]);
    let pane = column![
        column![header, content]
            .spacing(18)
            .padding(iced::Padding {
                top: 18.0,
                bottom: 8.0,
                ..Default::default()
            })
            .height(Length::Fill),
        footer(&ctx, narrow),
    ]
    .width(Length::Fill)
    .height(Length::Fill);
    let body: Element<'a, Message> = if narrow {
        column![side, pane].into()
    } else {
        row![side, pane].into()
    };
    let body = container(body)
        .style(ss::window_style)
        .width(Length::Fill)
        .height(Length::Fill);
    // Always the same shape (a drag catcher round the body, then the menu
    // and the dialog layers, empty when closed), so the trees keep their
    // scroll and a double-click its first click while these come and go.
    let mut catcher = iced::widget::mouse_area(body);
    if state.drag.is_some() {
        // Let go anywhere: the drag ends (over a tree row, after the drop).
        catcher = catcher
            .on_move(|at| msg(Msg::DragMove(at)))
            .on_release(msg(Msg::DragEnd))
            .interaction(iced::mouse::Interaction::Grabbing);
    }
    // The rows under a drag show the grabbing hand, not their own pointer.
    // Always wrapped: a new layer round the body would lose the trees'
    // scroll places.
    let catcher = kit::pointer_look(
        catcher,
        state
            .drag
            .is_some()
            .then_some(iced::mouse::Interaction::Grabbing),
    );
    let body = kit::press_at(catcher, |at, size| msg(Msg::PressAt(at, size)));
    let none = || -> Element<'a, Message> { Space::new().width(0).height(0).into() };
    // A row with nothing to offer (a palette of a workspace) opens no menu.
    let items = match (&state.tree_menu, state.menu_at) {
        (Some(target), Some(at)) => Some((tree_menu::items(&ctx, target), at)),
        (None, Some(at)) if state.add_menu => Some((tree_menu::add_items(&ctx), at)),
        _ => None,
    };
    let menu = match items {
        Some((items, mut at)) if !items.is_empty() => {
            let items = tree_menu::decorate(items);
            // Under a row's ⋯ button: its right edge on the button's.
            let look = kit::menu::Look::Window;
            if state.menu_below {
                at.x = (at.x - kit::menu::width_look(&items, look)).max(0.0);
            }
            kit::menu::popup_at_look(items, at, state.area, msg(Msg::MenuClose), look)
        }
        _ => files_menu(state).unwrap_or_else(none),
    };
    let preview = super::drag_preview(&ctx).unwrap_or_else(none);
    // Reset all keys or aliases? over the window.
    let ask = ctx
        .keys
        .as_ref()
        .and_then(super::super::shortcuts::reset_popup)
        .or_else(|| {
            ctx.aliases
                .as_ref()
                .and_then(super::super::alias_editor::reset_popup)
        })
        .unwrap_or_else(none);
    iced::widget::stack![body, preview, menu, ask].into()
}

/// The pages in groups, the picked one lit; at the foot the Customization
/// files menu and Manage changes.
fn rail<'a>(ctx: &Ctx<'a>, tab: Tab) -> Element<'a, Message> {
    let groups = groups()
        .into_iter()
        .map(|(caption, pages)| {
            let items = pages
                .iter()
                .map(|page| {
                    pl::nav_item(
                        page.icon(),
                        page.label(),
                        *page == tab,
                        msg(Msg::Tab(*page)),
                    )
                })
                .collect();
            (caption, items)
        })
        .collect();
    let manage = pl::nav_text_item(
        pl::art::EDIT,
        crate::tr!("cui", "manage-changes"),
        msg(Msg::Dialog(Some(Dialog::Manage))),
    );
    let manage = iced::widget::tooltip(
        manage,
        pl::tip_box(crate::tr!("cui", "manage-tip")),
        iced::widget::tooltip::Position::Right,
    )
    .gap(4);
    pl::rail_grouped(groups, vec![files_button(ctx.state), manage.into()])
}

/// A narrow window's page list in place of the rail, as Options has.
fn page_list<'a>(tab: Tab) -> Element<'a, Message> {
    let choices: Vec<(Tab, String)> = Tab::ALL.iter().map(|t| (*t, t.label())).collect();
    let pick = pl::choice_of(choices, &tab, |tab| msg(Msg::Tab(tab)));
    container(pick)
        .width(Length::Fill)
        .padding([12, 16])
        .style(ss::rail_style)
        .into()
}

/// Status on the left (what the last edit could not do, or a note); Cancel,
/// Apply and OK on the right, as in Options.
fn footer<'a>(ctx: &Ctx<'a>, narrow: bool) -> Element<'a, Message> {
    let state = ctx.state;
    let status: Element<'a, Message> = match (&state.error, &state.note) {
        (Some(error), _) => text(error.clone()).size(12).color(pl::DANGER()).into(),
        (None, Some(note)) => text(note.clone()).size(12).color(pl::MUTED()).into(),
        (None, None) if ctx.changed => text(crate::tr!("options", "unapplied"))
            .size(12)
            .color(pl::ACCENT())
            .into(),
        (None, None) => Space::new().into(),
    };
    let cancel = pl::secondary_button(crate::tr!("cui", "cancel"), Some(msg(Msg::Cancel)));
    let apply = pl::secondary_button(
        crate::tr!("cui", "apply"),
        ctx.changed.then(|| msg(Msg::Apply)),
    );
    let ok = pl::primary_button(crate::tr!("cui", "ok"), Some(msg(Msg::Ok)));
    let footer: Element<'a, Message> = if narrow {
        column![
            status,
            row![Space::new().width(Length::Fill), cancel, apply, ok].spacing(10),
        ]
        .spacing(8)
        .into()
    } else {
        row![
            container(status).width(Length::Fill).clip(true),
            cancel,
            apply,
            ok
        ]
        .spacing(10)
        .align_y(iced::Center)
        .into()
    };
    container(footer)
        .padding(if narrow { [10, 16] } else { [12, 28] })
        .into()
}

/// The Keyboard Shortcuts or Command Aliases page, on those tabs: it fills
/// the place of the columns.
fn page<'a>(ctx: &Ctx<'a>) -> Option<Element<'a, Message>> {
    let page: Element<'a, Message> = match ctx.state.node {
        Node::Keyboard => {
            let keys = ctx.keys.as_ref()?;
            let none = |_: &str| String::new();
            let does: &dyn Fn(&str) -> String = ctx.does.as_deref().unwrap_or(&none);
            super::super::shortcuts::page(keys, does, |n| {
                super::keyed(super::KeyList::Keys, msg(Msg::SelectKey(n)))
            })
        }
        Node::Aliases => super::super::alias_editor::page(ctx.aliases.as_ref()?),
        Node::ObjectProps => super::object_props::page(ctx, crate::ui::narrow()),
        _ => return None,
    };
    Some(container(page).height(Length::Fill).into())
}

/// The preview on top, on the pages with one, standing free; under it one
/// surface with the tree, the properties and the Command List side by side
/// (stacked when narrow), split by thin lines. `margin` is the room either
/// side of the page.
fn columns<'a>(ctx: &Ctx<'a>, narrow: bool, margin: f32) -> Element<'a, Message> {
    let list_h = if narrow {
        Length::Fixed(NARROW_LIST_H)
    } else {
        Length::Fill
    };
    // Only the tree's rows in view are built too (see `tree::view`).
    let rows = scrollable(tree::view(ctx))
        .id(iced::widget::Id::new(tree::TREE_ID))
        .on_scroll(|viewport| msg(Msg::TreeScroll(viewport.absolute_offset().y)))
        .direction(scrollable::Direction::Vertical(pl::side_bar()))
        .style(pl::scroll_style)
        .height(Length::Fill);
    let rows = iced::widget::sensor(rows)
        .on_show(|size| msg(Msg::TreeHeight(size.height)))
        .on_resize(|size| msg(Msg::TreeHeight(size.height)));
    let tree = column![tree_head(ctx), rows].spacing(8).height(list_h);
    // The Command List's search stays put at its top; its rows scroll, and
    // only those in view are built (see `tools::list`).
    let rows = scrollable(tools::list(ctx))
        .id(iced::widget::Id::new(tools::LIST_ID))
        .on_scroll(|viewport| {
            msg(Msg::ListScroll(
                viewport.absolute_offset().y,
                viewport.bounds().height,
            ))
        })
        .direction(scrollable::Direction::Vertical(pl::side_bar()))
        .style(pl::scroll_style)
        .height(Length::Fill);
    let list = column![
        tools::head(ctx),
        column![tools::search(ctx), rows].spacing(6)
    ]
    .spacing(8)
    .height(list_h);
    let [pad, pad_end] = km::CUI_COLUMN_PAD;
    let column_box = |content: Element<'a, Message>| {
        container(content).padding(iced::Padding {
            top: pad,
            left: pad,
            right: pad_end,
            bottom: pad_end,
        })
    };
    let preview = preview(ctx, margin);
    if narrow {
        let surface = container(column![
            column_box(tree.into()),
            pl::rule(),
            column_box(props::view(ctx)),
            pl::rule(),
            column_box(list.into()),
        ])
        .style(pl::card_style);
        let stacked = container(surface).padding([0.0, margin]);
        let stacked = match preview {
            Some((preview, _)) => column![preview, stacked],
            None => column![stacked],
        };
        return scrollable(stacked)
            .direction(scrollable::Direction::Vertical(pl::thin_bar()))
            .style(pl::scroll_style)
            .height(Length::Fill)
            .into();
    }
    // The scroll bar runs in the column's right room.
    let props = scrollable(container(props::view(ctx)).padding(iced::Padding {
        right: 10.0,
        bottom: 6.0,
        ..Default::default()
    }))
    .direction(scrollable::Direction::Vertical(pl::thin_bar()))
    .style(pl::scroll_style)
    .width(Length::Fill)
    .height(Length::Fill);
    let surface = container(
        row![
            column_box(tree.into()).width(Length::Fixed(km::CUI_TREE_W)),
            pl::vertical_rule(),
            column_box(props.into()).width(Length::Fill),
            pl::vertical_rule(),
            column_box(list.into()).width(Length::Fixed(km::CUI_LIST_W)),
        ]
        .height(Length::Fill),
    )
    .style(pl::card_style)
    .width(Length::Fill)
    .height(Length::Fill);
    let surface = container(surface).padding([0.0, margin]);
    match preview {
        // A slide-out higher than its panel moves the columns down.
        Some((preview, None)) => column![preview, surface].height(Length::Fill).into(),
        // The preview over the surface, for its shadow; it lets the pointer
        // through.
        Some((preview, Some(reserved))) => iced::widget::stack![
            column![Space::new().height(reserved), surface].height(Length::Fill),
            preview,
        ]
        .into(),
        None => surface.into(),
    }
}

/// The tree's heading: the page's name, then + (a menu of what can be
/// added), and up, down and delete for the picked row, each enabled as
/// the row's right-click menu has it.
fn tree_head<'a>(ctx: &Ctx<'a>) -> Element<'a, Message> {
    let actions = tree_menu::actions(ctx);
    let add = (!tree_menu::add_items(ctx).is_empty()).then(|| msg(Msg::AddMenu));
    let rule = container(Space::new().width(1).height(16))
        .style(|_: &iced::Theme| pl::fill(pl::DIVIDER()));
    row![
        text(ctx.state.node.tab().label())
            .size(13)
            .color(pl::MUTED()),
        Space::new().width(Length::Fill),
        pl::icon_button(pl::art::PLUS, crate::tr!("cui", "add-menu"), add),
        container(rule).padding([0, 2]),
        pl::icon_button(pl::art::UP, crate::tr!("cui", "move-up"), actions.up),
        pl::icon_button(pl::art::DOWN, crate::tr!("cui", "move-down"), actions.down),
        pl::icon_button_tinted(
            pl::art::TRASH,
            crate::tr!("cui", "delete"),
            actions.delete,
            pl::DANGER(),
        ),
    ]
    .spacing(2)
    .padding(iced::Padding::ZERO.left(4))
    .align_y(iced::Center)
    .height(Length::Fixed(pl::HEAD_H))
    .into()
}

/// The preview of the page: the picked toolbar, the picked ribbon tab or
/// panel, or the Quick Access Toolbar, as the app draws them, standing free
/// from `margin` on, in a row as high as one of them that scrolls sideways
/// (picking a row does not move the page), and the height it takes above
/// the columns. A panel with its slide-out beside it is as high as the
/// higher of the two and has no height set. The pages without one get none.
fn preview<'a>(ctx: &Ctx<'a>, margin: f32) -> Option<(Element<'a, Message>, Option<f32>)> {
    let faint =
        |words: String| -> Element<'a, Message> { text(words).size(13).color(pl::FAINT()).into() };
    let size = ctx
        .toolbar_look
        .as_ref()
        .map(|look| look.size)
        .unwrap_or_default();
    let mut open = false;
    let (content, height) = match ctx.state.node {
        Node::Toolbars => (
            ctx.state
                .toolbar
                .as_deref()
                .and_then(|alias| ctx.cui.toolbar(alias))
                .and_then(|toolbar| {
                    // Its buttons picked here are picked in the tree, and
                    // the other way.
                    let alias = toolbar.alias.clone();
                    let on_pick = move |index| {
                        msg(Msg::Reveal(TreeTarget::ToolbarItem(alias.clone(), index)))
                    };
                    let pick = ItemPick {
                        picked: ctx.state.item,
                        on_pick: &on_pick,
                        is_list: &|_| false,
                    };
                    props::toolbar_preview(ctx, toolbar, pick)
                })
                .unwrap_or_else(|| faint(crate::tr!("cui", "preview-pick-toolbar"))),
            tm::button(size) + 2.0 * tm::FLOAT_BORDER,
        ),
        Node::RibbonTabs | Node::RibbonPanels => (
            match super::ribbon::preview(ctx) {
                Some((panels, slide_open)) => {
                    open = slide_open;
                    panels
                }
                None => faint(crate::tr!("cui", "preview-pick-ribbon")),
            },
            // A panel with its title, and the lines round it.
            rm::TOOL_AREA_H + 2.0 * crate::ui::icons::hairline(),
        ),
        Node::Qat => {
            // Drawn as the toolbar previews are: its items as a toolbar of
            // one row.
            let qat = crate::ui::cui::Toolbar {
                alias: "QAT".into(),
                items: ctx
                    .cui
                    .qat
                    .as_ref()
                    .map(|qat| qat.items.clone())
                    .unwrap_or_default(),
                ..Default::default()
            };
            (
                props::toolbar_preview(
                    ctx,
                    &qat,
                    ItemPick {
                        picked: ctx.state.qat_item,
                        on_pick: &|index| msg(Msg::Reveal(TreeTarget::QatItem(index))),
                        is_list: &|tool| ctx.ribbon.is_some_and(|r| r.is_list(&tool.command)),
                    },
                )
                .unwrap_or_else(|| Space::new().width(0).height(0).into()),
                tm::button(size) + 2.0 * tm::FLOAT_BORDER,
            )
        }
        _ => return None,
    };
    let room = km::CUI_SHADOW_ROOM;
    let reserved = height + room * 4.0 / 3.0;
    if open {
        // At least as high as the other previews, higher where the slide-out is.
        let layer = container(content).padding(iced::Padding {
            top: room / 3.0,
            left: margin,
            bottom: room,
            ..Default::default()
        });
        return Some((row![Space::new().height(reserved), layer].into(), None));
    }
    let free = pl::preview_free(
        content,
        height,
        margin,
        room,
        km::CUI_FADE_W,
        pl::WINDOW(),
        super::PREVIEW_ID,
    );
    Some((free, Some(reserved)))
}

/// The `list` key of the open Customization files menu.
const FILES: &str = "file";

/// The Customization files button at the rail's foot, lit while its menu
/// is open; a press tells the window where the button is (see
/// [`files_menu`]).
fn files_button<'a>(state: &super::State) -> Element<'a, Message> {
    let open = state.list == Some(FILES);
    let head = pl::nav_text_item_lit(
        pl::art::FILE,
        crate::tr!("cui", "files"),
        open,
        msg(Msg::List((!open).then_some(FILES))),
    );
    kit::press_at(head, |inside, _| msg(Msg::FilesAt(inside)))
}

/// The Customization files menu: the user's own file (export it, import
/// from another, show it in its folder), and loading or starting a partial file.
fn files_items() -> Vec<kit::menu::Item> {
    use kit::menu::Item;
    let item = |key: &str, m: Msg| {
        let label = crate::i18n::loader().get_attr("cui", key);
        let item = Item::new(label, msg(m));
        match tree_menu::icon_of(key) {
            Some(art) => item.icon(art),
            None => item,
        }
    };
    vec![
        Item::Heading(crate::tr!("cui", "files-mine")),
        item("export", Msg::Export),
        item("import", Msg::PickImport),
        item("show-file", Msg::ShowFile),
        Item::Separator,
        Item::Heading(crate::tr!("cui", "files-partial")),
        item("load-partial", Msg::LoadPartial),
        item("new-partial", Msg::NewPartial),
    ]
}

/// The open Customization files menu, above its button with the left
/// edges in line.
fn files_menu<'a>(state: &super::State) -> Option<Element<'a, Message>> {
    let corner = state.files_at.filter(|_| state.list == Some(FILES))?;
    let look = kit::menu::Look::Window;
    let items = files_items();
    let up = kit::menu::height_look(&items, look) + FILES_MENU_GAP;
    let at = iced::Point::new(corner.x, (corner.y - up).max(0.0));
    Some(kit::menu::popup_at_look(
        items,
        at,
        state.area,
        msg(Msg::List(None)),
        look,
    ))
}
