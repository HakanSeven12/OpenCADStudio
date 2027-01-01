//! The Mouse page: what the mouse buttons and a double-click on an object
//! run. Its tree rows, right-click menus and properties, and the rows the
//! tool dialog gets on top when it picks a command for one of them.
//!
//! A row of the main file goes by its kind of object or button group
//! (`CIRCLE`, `AUX2`), one of a partial file has that file's group in front
//! (`ET:CIRCLE`), as everywhere in the window.

use std::rc::Rc;

use iced::widget::text;
use iced::Element;

use super::props::{
    command_props, hinted_field, instant_field, prop_head_edited, prop_marked, prop_note,
    read_only, Prop,
};
use super::tree_search::fits;
use super::{look, msg, Ctx, Dialog, Msg, Node, ToolDraft, TreeTarget};
use crate::ui::cui::command::CommandDef;
use crate::ui::cui::merge::{group_alias, without_group, Cui, Revision};
use crate::ui::cui::mouse::{
    self, button_title, file_kind, group_title, kind_from_file, kind_title, ButtonSlot,
    DoubleClick, OfPartial, BUTTONS, GROUPS, MIDDLE, RIGHT,
};
use crate::ui::cui::partial_move::What;
use crate::ui::kit::menu::Item;
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;
use crate::ui::style::panel_look as pl;
use crate::ui::style::text as ui_text;

/// An edit on the Mouse page.
#[derive(Clone, Debug)]
pub enum MouseEdit {
    /// A row picked in the tree.
    Select(TreeTarget),
    /// Take a row's command away: the button does what it does by itself,
    /// the double-click nothing.
    Clear(TreeTarget),
    /// Put a row back as it is without the user's own change.
    Revert(TreeTarget),
    /// Take a double-click action out of its file.
    Remove(TreeTarget),
    /// The picked double-click action's name, as typed.
    Name(String),
    /// In the dialog: the kind of object picked ([`OTHER`]: one to type).
    Kind(String),
    /// In the dialog: the DXF name of a kind OCS does not list.
    DxfName(String),
    /// In the dialog: the new action's name.
    NewName(String),
}

/// The Object type list's last row: a DXF name to type.
pub const OTHER: &str = "\u{1}other";

/// What the tool dialog picks a command for on this page.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    DoubleClick {
        /// The partial file it goes in, by its group.
        file: Option<String>,
        /// The kind of object; empty until one is picked.
        kind: String,
        name: String,
        /// `kind` is typed as a DXF name.
        other: bool,
        /// The action exists: its kind stays.
        fixed: bool,
    },
    Button(String, usize),
    /// A row of the Keyboard shortcuts page, by its place; `None` for a new
    /// one.
    Key(Option<usize>),
}

impl Place {
    /// The row it is for; `None` while no kind of object is picked, and for
    /// a key.
    pub fn target(&self) -> Option<TreeTarget> {
        match self {
            Place::DoubleClick { file, kind, .. } => {
                let kind = kind_from_file(kind);
                if kind.is_empty() {
                    return None;
                }
                Some(TreeTarget::DoubleClick(match file {
                    Some(group) => group_alias(group, &kind),
                    None => kind,
                }))
            }
            Place::Button(alias, button) => Some(TreeTarget::MouseButton(alias.clone(), *button)),
            Place::Key(_) => None,
        }
    }
}

// ── What the rows stand for ────────────────────────────────────────────────

/// The partial file `id` has in front, and its kind or group there.
fn split<'c>(cui: &'c Cui, id: &'c str) -> (Option<&'c OfPartial>, &'c str) {
    for partial in cui.partials() {
        if let Some(own) = without_group(&partial.group, id) {
            return (cui.mouse_of(&partial.group), own);
        }
    }
    (None, id)
}

/// The group of the partial file `id` is of.
fn file<'c>(cui: &'c Cui, id: &'c str) -> Option<&'c str> {
    split(cui, id).0.map(|of| of.group.as_str())
}

/// The double-click action of row `id`.
pub fn action<'c>(cui: &'c Cui, id: &'c str) -> Option<&'c DoubleClick> {
    match split(cui, id) {
        (Some(of), kind) => of
            .double_clicks
            .iter()
            .find(|d| d.kind.eq_ignore_ascii_case(kind)),
        (None, kind) => cui.resolved().double_click(kind),
    }
}

/// What a button of row group `id` has; on the main file's rows not what a
/// partial file fills in there.
pub fn slot<'c>(cui: &'c Cui, id: &'c str, button: usize) -> Option<&'c ButtonSlot> {
    match split(cui, id) {
        (Some(of), alias) => of
            .mouse_buttons
            .iter()
            .find(|g| g.alias.eq_ignore_ascii_case(alias))?
            .slot(button),
        (None, alias) => cui.user().mouse_button(alias, button).or_else(|| {
            // Ctrl and the right button are the Mac's own right-click.
            let mac = cfg!(target_os = "macos") && alias == GROUPS[2] && button == RIGHT;
            cui.main().mouse_button(alias, button).filter(|_| !mac)
        }),
    }
}

/// The command row `target` runs, by its ID; `None` when it runs none.
pub fn command_of(cui: &Cui, target: &TreeTarget) -> Option<String> {
    let id = match target {
        TreeTarget::DoubleClick(id) => &action(cui, id)?.command,
        TreeTarget::MouseButton(id, button) => &slot(cui, id, *button)?.command,
        _ => return None,
    };
    (!id.is_empty()).then(|| id.clone())
}

/// Whether the main file's rows show the action for `kind`: OCS or the user
/// has one. Else it is a partial file's.
fn of_main(cui: &Cui, kind: &str) -> bool {
    cui.main().double_click(kind).is_some() || cui.user().double_click(kind).is_some()
}

/// The row that shows what `target` (as in effect) runs: a partial file's
/// when that file filled it in.
pub fn row_of(cui: &Cui, target: TreeTarget) -> TreeTarget {
    match target {
        TreeTarget::DoubleClick(id) if file(cui, &id).is_none() && !of_main(cui, &id) => {
            let from = cui
                .partials()
                .iter()
                .find(|p| p.double_click(&id).is_some());
            TreeTarget::DoubleClick(match from {
                Some(partial) => group_alias(&partial.group, &id),
                None => id,
            })
        }
        TreeTarget::MouseButton(id, button)
            if file(cui, &id).is_none()
                && slot(cui, &id, button).is_none_or(|s| s.command.is_empty()) =>
        {
            let from = cui.partials().iter().find(|p| {
                p.mouse_button(&id, button)
                    .is_some_and(|slot| !slot.command.is_empty())
            });
            match from {
                Some(partial) => TreeTarget::MouseButton(group_alias(&partial.group, &id), button),
                None => TreeTarget::MouseButton(id, button),
            }
        }
        target => target,
    }
}

/// Whether row `target` of a partial file is what runs: not when OCS, the
/// user or a file loaded before has its own.
fn in_use(cui: &Cui, target: &TreeTarget) -> bool {
    let (TreeTarget::DoubleClick(id) | TreeTarget::MouseButton(id, _)) = target else {
        return true;
    };
    let (Some(_), own) = split(cui, id) else {
        return true;
    };
    let plain = match target {
        TreeTarget::MouseButton(_, button) => TreeTarget::MouseButton(own.to_string(), *button),
        _ => TreeTarget::DoubleClick(own.to_string()),
    };
    row_of(cui, plain) == *target
}

/// The node of the page row `target` is under.
pub fn node_of(target: &TreeTarget) -> Node {
    match target {
        TreeTarget::MouseButton(..) => Node::MouseButtons,
        _ => Node::DoubleClick,
    }
}

/// The key the fold of button group `id` is kept under in `State::folded`.
pub fn button_fold(id: &str) -> String {
    super::tree::fold_key(&format!("mouse:{id}"))
}

// ── The tree ───────────────────────────────────────────────────────────────

/// What a row that takes a command shows.
#[derive(Debug)]
struct PlaceRow {
    target: TreeTarget,
    label: String,
    /// The command's picture, none without a command.
    picture: Option<&'static [u8]>,
    /// It has no command.
    empty: bool,
    /// It is what runs (see [`in_use`]).
    used: bool,
}

impl PlaceRow {
    fn new(cui: &Cui, target: TreeTarget, label: String, command: &str) -> PlaceRow {
        PlaceRow {
            label,
            picture: cui
                .resolved()
                .command(command)
                .map(|c| super::tools::draft_picture(&super::tools::command_draft(c))),
            empty: command.is_empty(),
            used: in_use(cui, &target),
            target,
        }
    }
}

/// The Object type list: each kind with its label.
type Choices = Rc<[(String, String)]>;

/// The page's lists. Each looks up a command per row among all of them, so
/// they are worked out once per change to the customization or the
/// language, not each time the window is drawn.
#[derive(Debug, Default)]
pub struct Lists {
    /// The customization's revision and the language they are of.
    of: (Revision, u64),
    /// The rows of a node, in the main file (`None`) or a partial file.
    rows: Vec<(Node, Option<String>, Rc<[PlaceRow]>)>,
    choices: Vec<(Option<String>, Choices)>,
}

impl Clone for Lists {
    /// The copy works out its own.
    fn clone(&self) -> Self {
        Lists::default()
    }
}

/// The lists kept, emptied when they are of another state than now.
fn lists<'s>(ctx: &'s Ctx<'_>) -> std::cell::RefMut<'s, Lists> {
    let mut lists = ctx.state.mouse_lists.borrow_mut();
    let now = (ctx.loaded.revision(), crate::i18n::language_generation());
    if lists.of != now {
        *lists = Lists {
            of: now,
            ..Lists::default()
        };
    }
    lists
}

/// The rows of `node` in the main file or partial file `group`.
fn place_rows(ctx: &Ctx<'_>, node: Node, group: Option<&str>) -> Rc<[PlaceRow]> {
    let mut lists = lists(ctx);
    let kept = lists
        .rows
        .iter()
        .find(|(n, g, _)| *n == node && g.as_deref() == group);
    if let Some((_, _, rows)) = kept {
        return rows.clone();
    }
    let rows: Rc<[PlaceRow]> = match node {
        Node::MouseButtons => button_rows(ctx.loaded, group),
        _ => double_click_rows(ctx.loaded, group),
    }
    .into();
    lists
        .rows
        .push((node, group.map(str::to_string), rows.clone()));
    rows
}

/// The row id of `own` in the main file or partial file `group`.
fn id_in(group: Option<&str>, own: &str) -> String {
    match group {
        Some(group) => group_alias(group, own),
        None => own.to_string(),
    }
}

/// The buttons of each group, in order.
fn button_rows(cui: &Cui, group: Option<&str>) -> Vec<PlaceRow> {
    let mut rows = Vec::new();
    for alias in GROUPS {
        let id = id_in(group, alias);
        for button in BUTTONS {
            let command = slot(cui, &id, button).map_or("", |s| s.command.as_str());
            let target = TreeTarget::MouseButton(id.clone(), button);
            rows.push(PlaceRow::new(cui, target, button_title(button), command));
        }
    }
    rows
}

/// The double-click actions, A to Z.
fn double_click_rows(cui: &Cui, group: Option<&str>) -> Vec<PlaceRow> {
    let actions: Vec<&DoubleClick> = match group {
        Some(group) => cui
            .mouse_of(group)
            .map(|of| of.double_clicks.iter().collect())
            .unwrap_or_default(),
        None => cui
            .resolved()
            .double_clicks
            .iter()
            .filter(|d| of_main(cui, &d.kind))
            .collect(),
    };
    let mut rows: Vec<PlaceRow> = actions
        .into_iter()
        .map(|action| {
            let target = TreeTarget::DoubleClick(id_in(group, &action.kind));
            PlaceRow::new(cui, target, action.title(), &action.command)
        })
        .collect();
    rows.sort_by_cached_key(|row| row.label.to_lowercase());
    rows
}

/// A row that takes a command: its picture and name, grey when it is not in
/// effect or a mouse button has no command.
fn place_row<'a>(ctx: &Ctx<'a>, shown: &PlaceRow, depth: u16) -> Element<'a, Message> {
    let target = &shown.target;
    let idle = shown.empty && matches!(target, TreeTarget::MouseButton(..));
    let mut row = ctx
        .row(shown.label.clone())
        .depth(depth)
        .caret_room()
        .muted(idle || !shown.used)
        .selected(ctx.state.mouse_pick.as_ref() == Some(target))
        .active(ctx.active)
        .on_press(msg(Msg::Mouse(MouseEdit::Select(target.clone()))))
        .menu(ctx.row_menu(target.clone()));
    row = match shown.picture {
        Some(picture) => row.icon(crate::ui::icons::tool(picture, km::ROW_ICON)),
        None => row.icon(
            iced::widget::Space::new()
                .width(km::ROW_ICON)
                .height(km::ROW_ICON),
        ),
    };
    super::tree::drop_target(ctx, row.view(), target.clone())
}

/// Whether the search keeps a button or a double-click of `group`.
pub(super) fn finds(ctx: &Ctx<'_>, node: Node, group: Option<&str>, needle: &str) -> bool {
    place_rows(ctx, node, group)
        .iter()
        .any(|row| fits(needle, &row.label))
        || node == Node::MouseButtons && GROUPS.iter().any(|a| fits(needle, &group_title(a)))
}

/// The rows of `node` in the main file (`None`) or partial file `group`.
pub fn tree_rows<'a>(
    ctx: &Ctx<'a>,
    node: Node,
    group: Option<&str>,
    rows: &mut Vec<Element<'a, Message>>,
) {
    let places = place_rows(ctx, node, group);
    let needle = super::tree_search::needle(ctx);
    if node != Node::MouseButtons {
        let found = places.iter().filter(|place| fits(&needle, &place.label));
        rows.extend(found.map(|place| place_row(ctx, place, 2)));
        return;
    }
    for (alias, buttons) in GROUPS.iter().zip(places.chunks(BUTTONS.len())) {
        let key = button_fold(&id_in(group, alias));
        let open = !needle.is_empty() || !ctx.state.folded.contains(&key);
        let fold = msg(Msg::FoldTree(key));
        // A group found shows all its buttons.
        let title = group_title(alias);
        let all = fits(&needle, &title);
        let kept = |place: &&PlaceRow| all || fits(&needle, &place.label);
        if !buttons.iter().any(|place| kept(&place)) {
            continue;
        }
        rows.push(
            ctx.row(title)
                .depth(2)
                .fold(open, fold.clone())
                .active(ctx.active)
                .on_press(fold)
                .view(),
        );
        if open {
            let kept = buttons.iter().filter(kept);
            rows.extend(kept.map(|place| place_row(ctx, place, 3)));
        }
    }
}

// ── Right-click menus ──────────────────────────────────────────────────────

fn dialog(place: Place) -> Msg {
    Msg::Dialog(Some(Dialog::Mouse {
        place,
        create: false,
        picked: None,
        draft: ToolDraft::default(),
    }))
}

/// "Add double-click action…" into the user's file or partial file `file`.
pub fn add_item(file: Option<String>) -> Item {
    Item::new(
        format!("{}…", crate::tr!("cui", "add-double-click")),
        msg(dialog(Place::DoubleClick {
            file,
            kind: String::new(),
            name: String::new(),
            other: false,
            fixed: false,
        })),
    )
}

/// The right-click menu of a row of the page. One row in it has the bin, as
/// the button above the tree: **Delete** for an action that goes, **Do
/// nothing** and **Clear** for what stays without its command.
pub fn menu_items(ctx: &Ctx<'_>, target: &TreeTarget) -> Option<Vec<Item>> {
    let row = |key: &str, edit: MouseEdit| {
        Item::new(
            crate::i18n::loader().get_attr("cui", key),
            msg(Msg::Mouse(edit)),
        )
    };
    let change = |place: Place| {
        Item::new(
            format!("{}…", crate::tr!("cui", "change-command")),
            msg(dialog(place)),
        )
    };
    let cui = ctx.loaded;
    let runs = command_of(cui, target).is_some();
    Some(match target {
        TreeTarget::MouseButton(id, button) => {
            let mut out = vec![change(Place::Button(id.clone(), *button)), Item::Separator];
            if file(cui, id).is_none() {
                let edited = ctx.user.mouse_button(id, *button).is_some();
                out.push(row("revert", MouseEdit::Revert(target.clone())).enabled(edited));
            }
            // A button without a command has nothing to take along.
            if runs {
                let what = What::MouseButton(id.clone(), *button);
                out.push(super::tree_menu::to_partial(ctx, what, id, false));
            }
            out.push(row("mouse-clear", MouseEdit::Clear(target.clone())).enabled(runs));
            out
        }
        TreeTarget::DoubleClick(id) => {
            let (of, kind) = split(cui, id);
            let of = of.map(|of| of.group.clone());
            let name = action(cui, id).map(|a| a.name.clone()).unwrap_or_default();
            let mut out = vec![
                add_item(of.clone()),
                change(Place::DoubleClick {
                    file: of.clone(),
                    kind: kind.to_string(),
                    name,
                    other: false,
                    fixed: true,
                }),
            ];
            let shipped = of.is_none() && ctx.main.double_click(kind).is_some();
            out.push(Item::Separator);
            if shipped {
                let edited = ctx.user.double_click(kind).is_some();
                out.push(row("revert", MouseEdit::Revert(target.clone())).enabled(edited));
            }
            if runs {
                let what = What::DoubleClick(id.clone());
                let own = of.is_none() && !shipped;
                out.push(super::tree_menu::to_partial(ctx, what, id, own));
            }
            out.push(if shipped {
                row("do-nothing", MouseEdit::Clear(target.clone())).enabled(runs)
            } else {
                row("delete", MouseEdit::Remove(target.clone()))
            });
            out
        }
        _ => return None,
    })
}

// ── The properties ─────────────────────────────────────────────────────────

/// The keys held for button group `alias`.
fn held_keys(alias: &str) -> String {
    match GROUPS.iter().position(|g| g.eq_ignore_ascii_case(alias)) {
        Some(1) => "Shift".to_string(),
        Some(2) => "Ctrl".to_string(),
        Some(3) => "Shift+Ctrl".to_string(),
        _ => crate::tr!("cui", "mouse-no-key"),
    }
}

/// The picked row's own properties, then its command's.
pub(super) fn props<'a>(ctx: &Ctx<'a>) -> Vec<Prop<'a>> {
    let Some(target) = ctx.state.mouse_pick.as_ref() else {
        return vec![prop_note(crate::tr!("cui", "pick-mouse"), false)];
    };
    let cui = ctx.loaded;
    let command = command_of(cui, target);
    let revert = |edited: bool| edited.then(|| msg(Msg::Mouse(MouseEdit::Revert(target.clone()))));
    let mut out: Vec<Prop<'a>> = Vec::new();
    match target {
        TreeTarget::DoubleClick(id) => {
            let Some(action) = action(cui, id) else {
                return vec![prop_note(crate::tr!("cui", "pick-mouse"), false)];
            };
            let own = file(cui, id).is_none();
            let edited =
                own && ctx.user.double_click(id).is_some() && ctx.main.double_click(id).is_some();
            let was = own.then(|| ctx.applied.double_click(id)).flatten();
            out.push(prop_head_edited(
                crate::tr!("cui", "double-click"),
                revert(edited),
            ));
            out.push(prop_marked(
                crate::tr!("cui", "prop-name"),
                hinted_field(&action.name, &kind_title(&action.kind), |s| {
                    Msg::Mouse(MouseEdit::Name(s))
                }),
                own && was.is_none_or(|was| was.name != action.name),
            ));
            out.push(read_only(
                crate::tr!("cui", "prop-object-type"),
                &kind_title(&action.kind),
            ));
            out.push(read_only(
                crate::tr!("cui", "prop-dxf-name"),
                file_kind(&action.kind),
            ));
            if command.is_none() {
                out.push(prop_note(crate::tr!("cui", "do-nothing-hint"), false));
            }
        }
        TreeTarget::MouseButton(id, button) => {
            let (of, alias) = split(cui, id);
            let edited = of.is_none() && ctx.user.mouse_button(alias, *button).is_some();
            out.push(prop_head_edited(
                crate::tr!("cui", "mouse-button-props"),
                revert(edited),
            ));
            out.push(read_only(
                crate::tr!("cui", "prop-button"),
                &button_title(*button),
            ));
            out.push(read_only(crate::tr!("cui", "prop-with"), &held_keys(alias)));
            if command.is_none() {
                out.push(prop_note(crate::tr!("cui", "mouse-empty-hint"), false));
            } else if *button == RIGHT && alias.eq_ignore_ascii_case(GROUPS[0]) {
                out.push(prop_note(crate::tr!("cui", "mouse-right-hint"), false));
            }
            if *button == MIDDLE {
                out.push(prop_note(
                    if ctx.mbutton_pan {
                        crate::tr!("cui", "mouse-middle-pans")
                    } else {
                        crate::tr!("cui", "mouse-middle-runs")
                    },
                    false,
                ));
            }
        }
        _ => {}
    }
    if command.is_some() && !in_use(cui, target) {
        out.push(prop_note(crate::tr!("cui", "mouse-not-used"), false));
    }
    if let Some(id) = command {
        out.extend(command_props(ctx, &id, &|which, value, hint| {
            instant_field(ctx, which, value, hint)
        }));
    }
    out
}

// ── The dialog ─────────────────────────────────────────────────────────────

/// What the tool dialog shows above its own rows for [`Dialog::Mouse`].
pub(super) struct DialogTop<'a> {
    pub title: String,
    pub rows: Vec<(String, Element<'a, Message>)>,
    /// Under the rows: the command the place has now.
    pub note: Option<String>,
    /// The place is known: the dialog's button may light.
    pub ready: bool,
    /// The place exists: its command changes, nothing is added.
    pub change: bool,
}

/// The commands' names, by ID.
fn command_name(ctx: &Ctx<'_>, id: &str) -> Option<String> {
    ctx.cui.command(id).map(CommandDef::shown_name)
}

/// The kinds to choose from, A to Z, one with an action with what it runs
/// behind it; last one to type.
fn kind_choices(ctx: &Ctx<'_>, file: Option<&str>) -> Choices {
    let mut lists = lists(ctx);
    let kept = lists.choices.iter().find(|(f, _)| f.as_deref() == file);
    if let Some((_, choices)) = kept {
        return choices.clone();
    }
    let mut out: Vec<(String, String)> = mouse::all_kinds()
        .map(|kind| {
            let title = kind_title(kind);
            let runs = now_runs(ctx, file, kind).and_then(|id| command_name(ctx, &id));
            let label = match runs {
                Some(command) => format!("{title}  ({command})"),
                None => title,
            };
            (kind.to_string(), label)
        })
        .collect();
    out.sort_by_cached_key(|(_, label)| label.to_lowercase());
    out.push((OTHER.to_string(), crate::tr!("cui", "kind-other")));
    let choices: Choices = out.into();
    lists
        .choices
        .push((file.map(str::to_string), choices.clone()));
    choices
}

/// The command `kind` runs now in partial file `file`, or in effect.
fn now_runs(ctx: &Ctx<'_>, file: Option<&str>, kind: &str) -> Option<String> {
    let id = match file {
        Some(group) => group_alias(group, kind),
        None => kind.to_string(),
    };
    command_of(ctx.loaded, &TreeTarget::DoubleClick(id))
}

pub(super) fn dialog_top<'a>(ctx: &Ctx<'a>, place: &Place) -> DialogTop<'a> {
    let shown = |value: String| -> Element<'a, Message> {
        text(value).size(ui_text::UI).color(pl::MUTED()).into()
    };
    let input = |hint: &str, value: &str, to: fn(String) -> MouseEdit| -> Element<'a, Message> {
        look::input(hint, value)
            .on_input(move |s| msg(Msg::Mouse(to(s))))
            .on_submit(msg(Msg::DialogOk))
            .into()
    };
    match place {
        Place::Key(at) => {
            let view = ctx.keys.as_ref();
            let row = at.and_then(|idx| view?.rows.get(idx));
            DialogTop {
                title: match at {
                    Some(_) => crate::tr!("cui", "replace-command"),
                    None => crate::tr!("cui", "new-shortcut"),
                },
                rows: row
                    .map(|row| (crate::tr!("cui", "prop-keys"), pl::keycaps(&row.key)))
                    .into_iter()
                    .collect(),
                note: None,
                ready: true,
                change: at.is_some(),
            }
        }
        Place::Button(id, button) => DialogTop {
            title: crate::tr!("cui", "change-command"),
            rows: vec![
                (
                    crate::tr!("cui", "prop-button"),
                    shown(button_title(*button)),
                ),
                (
                    crate::tr!("cui", "prop-with"),
                    shown(held_keys(split(ctx.loaded, id).1)),
                ),
            ],
            note: None,
            ready: true,
            change: true,
        },
        Place::DoubleClick {
            file,
            kind,
            name,
            other,
            fixed,
        } => {
            let known = kind_from_file(kind);
            let title = if known.is_empty() {
                String::new()
            } else {
                kind_title(&known)
            };
            let object: Element<'a, Message> = if *fixed {
                shown(title.clone())
            } else {
                let current = if *other {
                    OTHER.to_string()
                } else {
                    known.clone()
                };
                pl::choice_of(kind_choices(ctx, file.as_deref()), &current, |kind| {
                    msg(Msg::Mouse(MouseEdit::Kind(kind)))
                })
            };
            let dxf = if *other && !*fixed {
                input("", kind, MouseEdit::DxfName)
            } else {
                shown(file_kind(&known).to_string())
            };
            let note = (!*fixed && !known.is_empty())
                .then(|| now_runs(ctx, file.as_deref(), &known))
                .flatten()
                .and_then(|id| command_name(ctx, &id))
                .map(|command| crate::tr!("cui", "mouse-replaces", command = command));
            DialogTop {
                title: if *fixed {
                    crate::tr!("cui", "change-command")
                } else {
                    crate::tr!("cui", "add-double-click")
                },
                rows: vec![
                    (crate::tr!("cui", "prop-object-type"), object),
                    (
                        crate::tr!("cui", "prop-name"),
                        input(&title, name, MouseEdit::NewName),
                    ),
                    (crate::tr!("cui", "prop-dxf-name"), dxf),
                ],
                note,
                ready: !known.is_empty(),
                change: *fixed,
            }
        }
    }
}
