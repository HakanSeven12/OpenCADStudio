//! The Customize window's frame, as the Options window's: the rail of
//! pages on the left (a page list on a narrow screen), the page on the
//! right (its title, the preview, the three columns) and the footer.

use iced::widget::{column, container, row, text, Space};
use iced::{Element, Length};

use super::{look, msg, props, tools, tree, tree_menu, Ctx, Dialog, Msg, Node, Tab, TreeTarget};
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
const NARROW_LIST_H: f32 = 300.0;

/// The pages of the rail, by group.
fn groups() -> Vec<(String, &'static [Tab])> {
    let mut groups: Vec<(String, &'static [Tab])> = vec![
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
    ];
    // The browser runs no LISP.
    if cfg!(not(target_arch = "wasm32")) {
        groups.push((crate::tr!("cui", "group-programs"), &[Tab::Lisp]));
    }
    groups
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
        // The aliases: a card of rows in place of the columns.
        Some(page) => container(page).padding([0.0, margin]).into(),
        None => columns(&ctx, narrow, margin),
    };
    // A panel opened from a tab has the way back in place of the hint.
    let header = match super::ribbon::back_link(&ctx).filter(|_| tab == Tab::Ribbon) {
        Some(back) => pl::page_header_over(tab.label(), back),
        None => pl::page_header(tab.label(), tab.hint()),
    };
    let help = pl::icon_button(
        pl::art::HELP,
        crate::tr!("cui", "help"),
        Some(msg(Msg::ShowHelp)),
    );
    let header = row![container(header).width(Length::Fill), help].spacing(10);
    let header = container(header).padding([0.0, margin]);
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
        catcher = catcher.on_move(|at| msg(Msg::DragMove(at)));
    }
    // Let go anywhere: the drag ends (over a tree row, after the drop).
    let catcher = kit::released(catcher, msg(Msg::DragEnd));
    // The rows under a drag show the grabbing hand, not their own pointer.
    // Always wrapped: a new layer round the body would lose the trees'
    // scroll places.
    let catcher = kit::pointer_look(
        catcher,
        state
            .dragging()
            .then_some(iced::mouse::Interaction::Grabbing),
    );
    let body = kit::press_at(catcher, |at, size| msg(Msg::PressAt(at, size)));
    let none = || -> Element<'a, Message> { Space::new().width(0).height(0).into() };
    // A row with nothing to offer (a palette of a workspace) opens no menu.
    let items = match (&state.tree_menu, state.menu_at) {
        (Some(target), Some(at)) => Some((tree_menu::items(&ctx, target), at)),
        (None, Some(at)) if state.add_menu => Some((
            match state.node {
                Node::ObjectProps => super::object_props::copy_items(&ctx),
                _ => tree_menu::add_items(&ctx),
            },
            at,
        )),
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
    let choices: Vec<(Tab, String)> = groups()
        .iter()
        .flat_map(|(_, pages)| pages.iter())
        .map(|t| (*t, t.label()))
        .collect();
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

/// The right column: its heading and search stay put, its rows scroll.
fn list_column<'a>(
    head: Element<'a, Message>,
    search: Element<'a, Message>,
    rows: Element<'a, Message>,
) -> Element<'a, Message> {
    let rows = look::scroll(rows, pl::side_bar())
        .id(iced::widget::Id::new(tools::LIST_ID))
        .on_scroll(|viewport| {
            msg(Msg::ListScroll(
                viewport.absolute_offset().y,
                viewport.bounds().height,
            ))
        })
        .height(Length::Fill);
    column![head, column![search, rows].spacing(6)]
        .spacing(8)
        .into()
}

/// The Command Aliases or Properties page, on those tabs: it fills the place
/// of the columns.
fn page<'a>(ctx: &Ctx<'a>) -> Option<Element<'a, Message>> {
    let page: Element<'a, Message> = match ctx.state.node {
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
    // Only the tree's rows in view are built too (see `tree::view`).
    let rows = look::scroll(tree::view(ctx), pl::side_bar())
        .id(iced::widget::Id::new(tree::TREE_ID))
        .on_scroll(|viewport| msg(Msg::TreeScroll(viewport.absolute_offset().y)))
        .height(Length::Fill);
    let rows = iced::widget::sensor(rows)
        .on_show(|size| msg(Msg::TreeHeight(size.height)))
        .on_resize(|size| msg(Msg::TreeHeight(size.height)));
    let keys = ctx.state.node == Node::Keyboard;
    let rows: Element<'a, Message> = match super::tree_search::none_found(ctx) {
        Some(words) => pl::empty(words),
        None => rows.into(),
    };
    // Under the rows too, a right-click opens the file's menu.
    let rows: Element<'a, Message> = match keys {
        true => iced::widget::mouse_area(rows)
            .on_right_press(msg(Msg::TreeMenu(TreeTarget::Group)))
            .into(),
        false => rows,
    };
    let tree = column![
        tree_head(ctx),
        column![super::tree_search::field(ctx), rows].spacing(6)
    ]
    .spacing(8);
    // The Command List's search stays put at its top; its rows scroll, and
    // only those in view are built (see `tools::list`).
    // Where the picked row takes a panel, a toolbar and the like, the list
    // of those stands in its place.
    let (head, search, rows) = match super::pick::column_of(ctx.state) {
        super::pick::Column::Items(of) => super::pick::column_parts(ctx, of),
        _ => (tools::head(ctx), tools::search(ctx), tools::list(ctx)),
    };
    let list: Option<Element<'a, Message>> = match super::pick::column_of(ctx.state) {
        super::pick::Column::None => None,
        super::pick::Column::Hint => Some(super::pick::hint()),
        _ => Some(list_column(head, search, rows)),
    };
    let side_w = if keys { km::CUI_KEYS_W } else { km::CUI_TREE_W };
    let surface = surface(tree.into(), side_w, None, props::view(ctx), list, narrow);
    let surface = container(surface).padding([0.0, margin]);
    let preview = preview(ctx, margin);
    if narrow {
        let stacked = match preview {
            Some((preview, _)) => column![preview, surface],
            None => column![surface],
        };
        return look::scroll(stacked, pl::thin_bar())
            .height(Length::Fill)
            .into();
    }
    let (room, over): (Element<'a, Message>, Element<'a, Message>) = match preview {
        // A slide-out higher than its panel moves the columns down.
        Some((preview, None)) => (preview, Space::new().width(0).height(0).into()),
        // The preview over the surface, for its shadow; it lets the pointer
        // through.
        Some((preview, Some(reserved))) => (Space::new().height(reserved).into(), preview),
        None => return surface.into(),
    };
    // Always the same shape, so the trees keep their scroll when a panel
    // with a slide-out is picked after one without.
    iced::widget::stack![column![room, surface].height(Length::Fill), over].into()
}

/// One surface with three columns split by thin lines: `side` (a tree,
/// `side_w` wide),
/// `middle`, which scrolls (under a heading and by an id of its own with
/// `middle_head`), and `end` (a list), if the page has one. In a narrow window they stack at
/// their own height, for the page to scroll.
pub(super) fn surface<'a>(
    side: Element<'a, Message>,
    side_w: f32,
    middle_head: Option<(Element<'a, Message>, &'static str)>,
    middle: Element<'a, Message>,
    end: Option<Element<'a, Message>>,
    narrow: bool,
) -> Element<'a, Message> {
    let [pad, pad_end] = km::CUI_COLUMN_PAD;
    let column_box = |content: Element<'a, Message>| {
        container(content).padding(iced::Padding {
            top: pad,
            left: pad,
            right: pad_end,
            bottom: pad_end,
        })
    };
    if narrow {
        let list =
            |content: Element<'a, Message>| container(content).height(Length::Fixed(NARROW_LIST_H));
        let mut stacked = column![
            column_box(list(side).into()),
            pl::rule(),
            column_box(match middle_head {
                Some((head, _)) => column![head, middle].spacing(8).into(),
                None => middle,
            }),
        ];
        if let Some(end) = end {
            stacked = stacked.push(pl::rule()).push(column_box(list(end).into()));
        }
        return container(stacked).style(pl::card_style).into();
    }
    // The scroll bar runs in the column's right room.
    let middle = container(middle).padding(iced::Padding {
        right: 10.0,
        bottom: 6.0,
        ..Default::default()
    });
    let middle = look::scroll(middle, pl::thin_bar())
        .width(Length::Fill)
        .height(Length::Fill);
    let middle: Element<'a, Message> = match middle_head {
        Some((head, id)) => column![head, middle.id(iced::widget::Id::new(id))]
            .spacing(8)
            .into(),
        None => middle.into(),
    };
    let mut columns = row![
        column_box(side).width(Length::Fixed(side_w)),
        pl::vertical_rule(),
        column_box(middle).width(Length::Fill),
    ];
    if let Some(end) = end {
        columns = columns
            .push(pl::vertical_rule())
            .push(column_box(end).width(Length::Fixed(km::CUI_LIST_W)));
    }
    container(columns.height(Length::Fill))
        .style(pl::card_style)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// The heading of a column: its title, and `buttons` at the right.
pub(super) fn column_head<'a>(
    title: String,
    buttons: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    column_head_in(title, pl::MUTED(), buttons)
}

/// The line between the buttons of a [`column_head`].
pub(super) fn head_rule<'a>() -> Element<'a, Message> {
    let line = container(Space::new().width(1).height(16))
        .style(|_: &iced::Theme| pl::fill(pl::DIVIDER()));
    container(line).padding([0, 2]).into()
}

/// A [`column_head`] whose title is `color`.
pub(super) fn column_head_in<'a>(
    title: String,
    color: iced::Color,
    buttons: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    row![
        text(title).size(13).color(color),
        Space::new().width(Length::Fill),
    ]
    .extend(buttons)
    .spacing(2)
    .padding(iced::Padding::ZERO.left(4))
    .align_y(iced::Center)
    .height(Length::Fixed(pl::HEAD_H))
    .into()
}

/// The tree's heading: the page's name, then + (a menu of what can be
/// added, for the keys their dialog), and up, down and delete for the picked row, each enabled as
/// the row's right-click menu has it.
fn tree_head<'a>(ctx: &Ctx<'a>) -> Element<'a, Message> {
    let actions = tree_menu::actions(ctx);
    // Only a key can be added there: + asks for its command at once.
    let (tip, add) = match ctx.state.node {
        Node::Keyboard => (super::keys::add_label(), Some(super::keys::add())),
        _ => (
            crate::tr!("cui", "add-menu"),
            (!tree_menu::add_items(ctx).is_empty()).then(|| msg(Msg::AddMenu)),
        ),
    };
    let mut buttons = vec![pl::icon_button(pl::art::PLUS, tip, add), head_rule()];
    // The keys have no order of their own.
    if ctx.state.node != Node::Keyboard {
        buttons.extend([
            pl::icon_button(pl::art::UP, crate::tr!("cui", "move-up"), actions.up),
            pl::icon_button(pl::art::DOWN, crate::tr!("cui", "move-down"), actions.down),
        ]);
    }
    buttons.push(pl::icon_button_tinted(
        pl::art::TRASH,
        crate::tr!("cui", "delete"),
        actions.delete,
        pl::DANGER(),
    ));
    column_head(ctx.state.node.tab().label(), buttons)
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
