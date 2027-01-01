//! The properties pane under the trees: the picked toolbar's, menu's or
//! item's properties (Title, Tool ID, Help, Command,
//! Image). What is added or removed is in the tree's right-click menus.

use iced::widget::{container, text};
use iced::{Element, Length};

use super::look::{self, FIELD_PAD};
use super::{msg, Ctx, Msg, Node, TreeTarget};
use crate::ui::cui::{ControlKind, Image, Toolbar, ToolbarItem, ToolbarPos};
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;
use crate::ui::style::panel_look as pl;
use crate::ui::style::settings::{self as ss, Setting};
use crate::ui::style::text as ui_text;

fn field<'a>(value: &str, on_input: impl Fn(String) -> Msg + 'a) -> Element<'a, Message> {
    hinted_field(value, "", on_input)
}

/// [`field`] showing `hint` greyed while it is empty.
pub(super) fn hinted_field<'a>(
    value: &str,
    hint: &str,
    on_input: impl Fn(String) -> Msg + 'a,
) -> Element<'a, Message> {
    look::input(hint, value)
        .on_input(move |s| msg(on_input(s)))
        .into()
}

/// A text field as high as its text, for a description or a help text.
/// What is typed goes to `to`; Enter sends `on_enter`. The editor is the
/// window's one ([`super::State::long_text`]), kept at the text shown; until
/// it is, a field of one line stands in.
pub(super) fn long_field<'a>(
    ctx: &Ctx<'a>,
    value: &str,
    hint: &str,
    to: fn(String) -> Msg,
    on_enter: Option<Message>,
) -> Element<'a, Message> {
    use iced::keyboard::{key::Named, Key};
    use iced::widget::text_editor::{Binding, Status};
    use iced::widget::{stack, text_editor};
    let content = &ctx.state.long_text;
    if content.text().trim() != value.trim() {
        return hinted_field(value, hint, to);
    }
    let editor = text_editor(content)
        .placeholder(hint.to_string())
        .on_action(move |action| msg(Msg::LongText(action, to)))
        .key_binding(move |press| match press.key.as_ref() {
            Key::Named(Named::Enter) => match press.status {
                Status::Focused { .. } => on_enter.clone().map(Binding::Custom),
                _ => None,
            },
            _ => Binding::from_key_press(press),
        })
        .size(13)
        .padding(FIELD_PAD)
        .style(pl::editor);
    if !value.is_empty() || hint.is_empty() {
        return editor.into();
    }
    // The hint gives an empty field its height.
    stack![
        container(
            text(hint.to_string())
                .size(13)
                .color(iced::Color::TRANSPARENT)
        )
        .padding(FIELD_PAD)
        .width(Length::Fill),
        editor.height(Length::Fill),
    ]
    .into()
}

/// "…" beside a field, which opens a dialog to pick its value.
pub(super) fn more_button<'a>(on_press: Message) -> Element<'a, Message> {
    ss::row_button("…", Some(on_press)).padding([5, 10]).into()
}

// ── Property cards ─────────────────────────────────────────────────────────

/// A part of the properties: a card's heading, or a row of the card under
/// the last heading.
pub(super) enum Prop<'a> {
    /// A heading, and the "edited" tag beside it.
    Head(String, Option<Element<'a, Message>>),
    Row(Setting<'a>),
}

/// A card's heading.
pub(super) fn prop_head<'a>(title: String) -> Prop<'a> {
    Prop::Head(title, None)
}

/// A card's heading with the "edited" tag when there is something to put
/// back (`revert`), its ↺ doing that.
pub(super) fn prop_head_edited<'a>(title: String, revert: Option<Message>) -> Prop<'a> {
    let tag = revert.map(|m| {
        pl::tag_pill(
            crate::tr!("cui", "edited"),
            Some((crate::tr!("cui", "revert-tip"), m)),
        )
    });
    Prop::Head(title, tag)
}

/// A property: its name on the left, its control on the right.
pub(super) fn prop_row<'a>(label: String, control: Element<'a, Message>) -> Prop<'a> {
    Prop::Row(Setting::new(
        label,
        container(control).width(Length::Fixed(ss::CONTROL_WIDTH)),
    ))
}

/// [`prop_row`] marked when it differs from what is in effect.
pub(super) fn prop_marked<'a>(
    label: String,
    control: Element<'a, Message>,
    changed: bool,
) -> Prop<'a> {
    match prop_row(label, control) {
        Prop::Row(setting) => Prop::Row(setting.changed(changed)),
        head => head,
    }
}

/// Muted words across the card (red when `error`).
pub(super) fn prop_note<'a>(words: String, error: bool) -> Prop<'a> {
    if error {
        Prop::Row(Setting::block(words.clone(), look::note(words, true)))
    } else {
        Prop::Row(Setting::note(words))
    }
}

/// An on/off property: a switch, inert without `toggle`.
pub(super) fn prop_check<'a>(label: String, on: bool, toggle: Option<Message>) -> Prop<'a> {
    let mut switch = ss::switch(on);
    if let Some(toggle) = toggle {
        switch = switch.on_toggle(move |_| toggle.clone());
    }
    Prop::Row(Setting::new(label, switch))
}

/// The parts as flat sections, one per heading, the first heading level
/// with the columns beside it; rows before any heading go first, without
/// one.
fn sections<'a>(parts: Vec<Prop<'a>>) -> Element<'a, Message> {
    let mut out: Vec<Element<'a, Message>> = Vec::new();
    let mut title: Option<(String, Option<Element<'a, Message>>)> = None;
    let mut rows: Vec<Setting<'a>> = Vec::new();
    let flush = |title: Option<(String, Option<Element<'a, Message>>)>,
                 rows: Vec<Setting<'a>>,
                 out: &mut Vec<Element<'a, Message>>| {
        match title {
            Some((heading, tag)) => out.push(ss::section_tagged(heading, tag, rows)),
            None if rows.is_empty() => {}
            None => out.push(ss::section_tagged(String::new(), None, rows)),
        }
    };
    for part in parts {
        match part {
            Prop::Head(heading, tag) => {
                flush(title.take(), std::mem::take(&mut rows), &mut out);
                title = Some((heading, tag));
            }
            Prop::Row(row) => rows.push(row),
        }
    }
    flush(title, rows, &mut out);
    iced::widget::Column::with_children(out)
        .spacing(22)
        .width(Length::Fill)
        .into()
}

/// A picture as its field shows it: a built-in icon by its shortest name.
fn image_text(image: &Option<Image>) -> String {
    match image {
        Some(Image::Builtin(name)) => {
            let path = crate::ui::icons::icon_path(name).unwrap_or(name);
            crate::ui::icons::short_icon_name(path).to_string()
        }
        Some(image) => image.to_attr(),
        None => String::new(),
    }
}

/// A property of a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CmdField {
    Name,
    Macro,
    Help,
    /// Small and large at once, while they are the same picture.
    Image,
    Small,
    Large,
}

/// A command's property field that changes it as it is typed.
pub(super) fn instant_field<'a>(
    ctx: &Ctx<'a>,
    which: CmdField,
    value: &str,
    hint: &str,
) -> Element<'a, Message> {
    if which == CmdField::Help {
        return long_field(ctx, value, hint, Msg::Help, None);
    }
    let to: fn(String) -> Msg = match which {
        CmdField::Name => Msg::ToolTitle,
        CmdField::Macro => Msg::Command,
        CmdField::Help => Msg::Help,
        CmdField::Image => Msg::Image,
        CmdField::Small => Msg::SmallImage,
        CmdField::Large => Msg::LargeImage,
    };
    hinted_field(value, hint, to)
}

/// The properties of command `id`, shared by every place that uses it:
/// its name, id, macro, help and pictures, where it is used, and Revert
/// (a changed shipped command) or Delete (one of the user's). `field`
/// draws an editable property: its value, and a hint shown while empty.
pub(super) fn command_props<'a>(
    ctx: &Ctx<'a>,
    id: &str,
    field: &dyn Fn(CmdField, &str, &str) -> Element<'a, Message>,
) -> Vec<Prop<'a>> {
    use crate::ui::cui::edit_command::{is_edited, is_shipped};
    let Some(command) = ctx.cui.command(id) else {
        return vec![prop_note(
            crate::tr!("cui", "command-missing", id = id.to_string()),
            true,
        )];
    };
    let edited = is_edited(ctx.user, ctx.base, id);
    let then = ctx.applied.command(id);
    let changed = |now: &str, was: fn(&crate::ui::cui::command::CommandDef) -> String| {
        then.is_none_or(|then| was(then) != now)
    };
    let mut out = vec![
        prop_head_edited(
            crate::tr!("cui", "command-props"),
            edited.then(|| msg(Msg::RevertCommand(id.to_string()))),
        ),
        prop_marked(
            crate::tr!("cui", "prop-command-name"),
            // Without a name of its own, the one its places show, greyed.
            field(CmdField::Name, &command.name, &command.shown_name()),
            changed(&command.name, |c| c.name.clone()),
        ),
        read_only(crate::tr!("cui", "prop-command-id"), &command.id),
        prop_marked(
            crate::tr!("cui", "prop-command"),
            field(CmdField::Macro, &command.macro_, ""),
            changed(&command.macro_, |c| c.macro_.clone()),
        ),
        prop_marked(
            crate::tr!("cui", "prop-help"),
            // Without a help of its own, the text its tooltip shows,
            // greyed in the box.
            field(
                CmdField::Help,
                &command.help,
                &crate::ui::ribbon::command_help(&command.macro_).unwrap_or_default(),
            ),
            changed(&command.help, |c| c.help.clone()),
        ),
    ];
    let (small, large) = (image_text(&command.small), image_text(&command.large));
    if small == large || small.is_empty() || large.is_empty() {
        // One picture for both sizes (or only one set): one field shows
        // it and sets both.
        let one = if small.is_empty() { &large } else { &small };
        out.push(prop_marked(
            crate::tr!("cui", "prop-image"),
            with_picker(field(CmdField::Image, one, ""), command),
            then.is_none_or(|c| image_text(&c.small) != small || image_text(&c.large) != large),
        ));
    } else {
        out.push(prop_marked(
            crate::tr!("cui", "prop-image-small"),
            with_picker(field(CmdField::Small, &small, ""), command),
            changed(&small, |c| image_text(&c.small)),
        ));
        out.push(prop_marked(
            crate::tr!("cui", "prop-image-large"),
            with_picker(field(CmdField::Large, &large, ""), command),
            changed(&large, |c| image_text(&c.large)),
        ));
    }
    out.push(used_in(ctx, id));
    // The user's own and a partial file's can be deleted, when unused.
    if !is_shipped(ctx.base, id) || super::tools::owner(&ctx.partials, id).is_some() {
        out.push(prop_row(
            String::new(),
            ss::row_button(
                crate::tr!("cui", "delete-tool"),
                Some(msg(Msg::DeleteTool(id.to_string()))),
            )
            .into(),
        ));
    }
    out
}

/// A picture's field with "…", which opens Tool Image for the command's
/// pictures.
fn with_picker<'a>(
    field: Element<'a, Message>,
    command: &crate::ui::cui::command::CommandDef,
) -> Element<'a, Message> {
    // Only a command without a picture of its own needs its fallback.
    let fallback = if command.small.is_none() && command.large.is_none() {
        crate::ui::menu_bar::command_icon_name(&command.macro_)
    } else {
        None
    };
    let open = super::picture::PicDraft::of(
        &command.id,
        command.small.as_ref(),
        command.large.as_ref(),
        fallback,
    );
    iced::widget::row![
        iced::widget::container(field).width(iced::Length::Fill),
        more_button(msg(Msg::Dialog(Some(super::Dialog::Picture(Box::new(
            open
        )))))),
    ]
    .spacing(km::FORM_BUTTON_GAP)
    .align_y(iced::alignment::Vertical::Center)
    .into()
}

pub(super) fn position_name(pos: ToolbarPos) -> String {
    match pos {
        ToolbarPos::Floating => crate::tr!("cui", "pos-floating"),
        ToolbarPos::Top => crate::tr!("cui", "pos-top"),
        ToolbarPos::Left => crate::tr!("cui", "pos-left"),
        ToolbarPos::Bottom => crate::tr!("cui", "pos-bottom"),
        ToolbarPos::Right => crate::tr!("cui", "pos-right"),
    }
}

/// A drop-down of `options` (value, label), the Options window's; picking
/// sends `pick(value)`.
pub(super) fn select<'a, T: Copy + PartialEq + 'a>(
    current: T,
    options: Vec<(T, String)>,
    pick: impl Fn(T) -> Msg + 'a,
) -> Element<'a, Message> {
    pl::choice_of(options, &current, move |value| msg(pick(value)))
}

fn toolbar_props<'a>(ctx: &Ctx<'a>, toolbar: &'a Toolbar) -> Vec<Prop<'a>> {
    let alias = ctx
        .state
        .alias_draft
        .clone()
        .unwrap_or_else(|| toolbar.alias.clone());
    let alias_field = look::input("", &alias)
        .on_input(|s| msg(Msg::AliasDraft(s)))
        .on_submit(msg(Msg::AliasCommit));
    let then = ctx.applied.toolbar(&toolbar.alias);
    let changed = |was: &dyn Fn(&Toolbar) -> bool| then.is_none_or(|then| !was(then));
    let positions = ToolbarPos::ALL
        .into_iter()
        .map(|pos| (pos, position_name(pos)))
        .collect();
    // A shipped toolbar the user changed can be put back.
    let edited = ctx.below_user.toolbar(&toolbar.alias).is_some()
        && ctx.user.toolbar(&toolbar.alias).is_some();
    vec![
        prop_head_edited(
            crate::tr!("cui", "toolbar-props"),
            edited.then(|| msg(Msg::Revert)),
        ),
        prop_marked(
            crate::tr!("cui", "prop-title"),
            field(&toolbar.title, Msg::Title),
            changed(&|t| t.title == toolbar.title),
        ),
        element_id(if toolbar.uid.is_empty() {
            &toolbar.alias
        } else {
            &toolbar.uid
        }),
        prop_row(crate::tr!("cui", "prop-alias"), alias_field.into()),
        prop_marked(
            crate::tr!("cui", "prop-position"),
            select(toolbar.pos, positions, Msg::Position),
            changed(&|t| t.pos == toolbar.pos),
        ),
        prop_check(
            crate::tr!("cui", "prop-display"),
            toolbar.display,
            Some(msg(Msg::Display(!toolbar.display))),
        ),
        prop_marked(
            crate::tr!("cui", "prop-rows"),
            field(&toolbar.rows.to_string(), Msg::Rows),
            changed(&|t| t.rows == toolbar.rows),
        ),
        prop_marked(
            crate::tr!("cui", "prop-x"),
            field(&toolbar.x.to_string(), Msg::X),
            changed(&|t| t.x == toolbar.x),
        ),
        prop_marked(
            crate::tr!("cui", "prop-y"),
            field(&toolbar.y.to_string(), Msg::Y),
            changed(&|t| t.y == toolbar.y),
        ),
        places_prop(ctx, &toolbar.alias, toolbar_uses(ctx, &toolbar.alias)),
    ]
}

/// Where toolbar `alias` is used: the workspaces that show it, and the
/// toolbars with a flyout button that opens it.
fn toolbar_uses(ctx: &Ctx<'_>, alias: &str) -> Vec<UsedAt> {
    use crate::ui::cui::edit::opens;
    use crate::ui::cui::edit_workspace::WsList;
    let mut out = super::workspaces::uses_in(ctx, WsList::Toolbars, alias);
    let flyout = |items: &[ToolbarItem]| items.iter().position(|item| opens(item, alias));
    for toolbar in &ctx.cui.toolbars {
        if let Some(at) = flyout(&toolbar.items) {
            out.push((
                crate::tr!("cui", "place-toolbar"),
                crate::ui::toolbars::button::title(&toolbar.title),
                TreeTarget::ToolbarItem(toolbar.alias.clone(), at),
            ));
        }
    }
    if let Some(at) = ctx.cui.qat.as_ref().and_then(|qat| flyout(&qat.items)) {
        out.push((
            crate::tr!("cui", "place-toolbar"),
            crate::tr!("cui", "node-qat"),
            TreeTarget::QatItem(at),
        ));
    }
    out
}

fn item_props<'a>(ctx: &Ctx<'a>, item: &'a ToolbarItem) -> Vec<Prop<'a>> {
    match item {
        ToolbarItem::Tool(tool) => {
            command_props(ctx, &tool.cmd, &|w, v, h| instant_field(ctx, w, v, h))
        }
        ToolbarItem::Flyout(flyout) => {
            let targets: Vec<(usize, String)> = ctx
                .cui
                .toolbars
                .iter()
                .enumerate()
                .map(|(i, t)| (i, crate::t!(&t.title).into_owned()))
                .collect();
            let current = ctx
                .cui
                .toolbars
                .iter()
                .position(|t| t.alias.eq_ignore_ascii_case(&flyout.target))
                .unwrap_or(usize::MAX);
            let aliases: Vec<String> = ctx.cui.toolbars.iter().map(|t| t.alias.clone()).collect();
            vec![
                prop_head(crate::tr!("cui", "flyout-props")),
                prop_row(
                    crate::tr!("cui", "prop-target"),
                    select(current, targets, move |i| {
                        Msg::FlyoutTarget(aliases.get(i).cloned().unwrap_or_default())
                    }),
                ),
                prop_check(
                    crate::tr!("cui", "prop-own-icon"),
                    flyout.own_icon.is_some(),
                    Some(msg(Msg::OwnIcon(flyout.own_icon.is_none()))),
                ),
            ]
        }
        ToolbarItem::Control(kind, width) => {
            let kinds = ControlKind::ALL
                .into_iter()
                .filter(|k| !k.ribbon_only() && !k.qat_only())
                .map(|k| (k, super::tree::control_name(k)))
                .collect();
            // On the Quick Access Toolbar a list takes what room there is.
            let own = match ctx.state.node {
                Node::Qat => None,
                _ => crate::ui::toolbars::controls::own_len(*kind),
            };
            vec![
                prop_head(crate::tr!("cui", "control-props")),
                prop_row(
                    crate::tr!("cui", "prop-control"),
                    select(*kind, kinds, Msg::Control),
                ),
                // Empty: its own width, greyed.
                prop_row(
                    crate::tr!("cui", "width"),
                    hinted_field(
                        &width.map(|w| w.to_string()).unwrap_or_default(),
                        &look::default_hint(own),
                        Msg::ControlWidth,
                    ),
                ),
            ]
        }
        ToolbarItem::Separator => vec![prop_note(crate::tr!("cui", "separator-hint"), false)],
        ToolbarItem::Kept(_) => vec![prop_note(crate::tr!("cui", "kept-hint"), false)],
    }
}

/// The preview of the picked toolbar (also while one of its items is
/// picked), as it floats: the toolbars' own frame, but inert.
pub(super) fn toolbar_preview<'a>(
    ctx: &Ctx<'a>,
    toolbar: &Toolbar,
    pick: crate::ui::toolbars::floating::ItemPick<'_>,
) -> Option<Element<'a, Message>> {
    let look = ctx.toolbar_look.as_ref()?;
    let layout = crate::ui::toolbars::layout::ToolbarLayout::default();
    let toolbars = crate::ui::toolbars::band::Ctx {
        cui: ctx.cui,
        layout: &layout,
        size: look.size,
        flyout_last: look.flyout_last,
        tint: None,
        controls: &*look.controls,
        held_rows: [0; 4],
        busy_flyout: None,
    };
    Some(crate::ui::toolbars::floating::preview(
        &toolbars,
        toolbar,
        Some(pick),
    ))
}

pub fn view<'a>(ctx: &Ctx<'a>) -> Element<'a, Message> {
    let state = ctx.state;
    let mut parts: Vec<Prop<'a>> = Vec::new();
    // A command picked in the Command List shows until a row of the tree
    // is picked.
    if let Some(id) = &state.command_pick {
        parts.extend(command_props(ctx, id, &|w, v, h| {
            instant_field(ctx, w, v, h)
        }));
        return sections(parts);
    }
    // So does a file or toolbox picked there.
    // A file's Tabs or Panels has none, as the main file's.
    let file = state.tools_pick.as_ref();
    if let Some(target) = file.filter(|t| !matches!(t, TreeTarget::RibbonNode(..))) {
        parts.extend(tools_props(ctx, target));
        return sections(parts);
    }
    match state.node {
        // Pages of rows of their own, without a tree.
        Node::ObjectProps | Node::Aliases => {}
        Node::Keyboard => parts.extend(super::keys::props(ctx)),
        Node::Toolbars => {
            let toolbar = state
                .toolbar
                .as_deref()
                .and_then(|alias| ctx.cui.toolbar(alias));
            match (toolbar, state.item) {
                (Some(toolbar), Some(index)) => {
                    if let Some(item) = toolbar.items.get(index) {
                        parts.extend(item_props(ctx, item));
                    }
                }
                (Some(toolbar), None) => parts.extend(toolbar_props(ctx, toolbar)),
                _ => {
                    parts.extend(group_props(ctx));
                    parts.push(prop_note(crate::tr!("cui", "pick-toolbar"), false));
                }
            }
        }
        Node::RibbonTabs | Node::RibbonPanels => parts.extend(super::ribbon::props(ctx)),
        Node::Menus => {
            if state.menu.is_none() {
                parts.extend(group_props(ctx));
            }
            parts.extend(menu_props(ctx));
        }
        Node::Qat => {
            let items = ctx
                .cui
                .qat
                .as_ref()
                .map(|q| q.items.as_slice())
                .unwrap_or_default();
            match state.qat_item.and_then(|i| items.get(i)) {
                Some(item) => parts.extend(item_props(ctx, item)),
                None => parts.push(prop_note(crate::tr!("cui", "pick-qat"), false)),
            }
        }
        Node::ShortcutMenus => match state.menu.as_ref() {
            Some((key, path)) if path.is_empty() => match ctx.cui.shortcut_menu(key) {
                Some(menu) => parts.extend(shortcut_menu_props(ctx, menu)),
                None => parts.push(prop_note(crate::tr!("cui", "shortcut-menus-hint"), false)),
            },
            Some(_) => parts.extend(menu_props(ctx)),
            None => parts.push(prop_note(crate::tr!("cui", "shortcut-menus-hint"), false)),
        },
        Node::Workspaces => parts.extend(super::workspaces::props(ctx)),
        Node::Lisp => parts.extend(super::lisp::props(ctx)),
        Node::MouseButtons | Node::DoubleClick => parts.extend(super::mouse::props(ctx)),
    }
    sections(parts)
}

/// A file's or a toolbox's properties, picked in the Command List.
fn tools_props<'a>(ctx: &Ctx<'a>, target: &TreeTarget) -> Vec<Prop<'a>> {
    match target {
        TreeTarget::FileGroup(None) | TreeTarget::Group => group_props(ctx),
        TreeTarget::FileGroup(Some(group)) | TreeTarget::Partial(group) => {
            // The file it came from, where Save writes, and OCS's copy.
            let origin = ctx.loaded.origins().get(&group.to_ascii_lowercase());
            let path = origin.and_then(|origin| origin.path.clone());
            let mut out = vec![
                prop_head(crate::tr!("cui", "menu-group")),
                read_only(crate::tr!("cui", "prop-name"), &ctx.partial_name(group)),
                read_only(
                    crate::tr!("cui", "prop-file"),
                    &path.unwrap_or_else(|| crate::tr!("cui", "file-unknown")),
                ),
            ];
            if let Some(copy) = crate::ui::cui::store::partial_file(group) {
                out.push(read_only(
                    crate::tr!("cui", "prop-copy"),
                    &copy.display().to_string(),
                ));
            }
            out
        }
        TreeTarget::Toolbox(name) => {
            let shown = super::tools::toolbox_title(&ctx.partials, name);
            let typed = ctx
                .state
                .toolbox_draft
                .clone()
                .unwrap_or_else(|| shown.clone());
            let old = name.clone();
            let submit = typed.clone();
            vec![
                prop_head(crate::tr!("cui", "toolbox")),
                prop_row(
                    crate::tr!("cui", "prop-name"),
                    look::input("", &typed)
                        .on_input(|s| msg(Msg::ToolboxDraft(s)))
                        .on_submit(msg(Msg::RenameToolbox(old, submit)))
                        .into(),
                ),
            ]
        }
        _ => Vec::new(),
    }
}

/// The group's properties: its name and file.
fn group_props<'a>(ctx: &Ctx<'a>) -> Vec<Prop<'a>> {
    vec![
        prop_head(crate::tr!("cui", "menu-group")),
        read_only(
            crate::tr!("cui", "prop-name"),
            &super::tree::group_name(ctx.main),
        ),
        read_only(crate::tr!("cui", "prop-file"), &ctx.main_file),
    ]
}

/// A whole right-click menu: its title, ID and the aliases it shows for,
/// with "…" to change them.
fn shortcut_menu_props<'a>(ctx: &Ctx<'a>, menu: &crate::ui::cui::Menu) -> Vec<Prop<'a>> {
    let changed = ctx
        .applied
        .shortcut_menu(&menu.alias)
        .is_none_or(|m| m.title != menu.title);
    let aliases: Vec<String> = menu.answers().iter().map(|a| a.to_string()).collect();
    let edit = msg(Msg::Dialog(Some(super::Dialog::ContextMenu(Box::new(
        super::context_menu::CtxDraft::editing(&menu.alias, &menu.title, aliases.clone()),
    )))));
    let mut out = vec![
        prop_head_edited(
            crate::tr!("cui", "menu-props"),
            menu_edited(ctx, &menu.alias).then(|| msg(Msg::Revert)),
        ),
        prop_marked(
            crate::tr!("cui", "prop-title"),
            field(&menu.title, Msg::MenuTitle),
            changed,
        ),
        element_id(&shortcut_id(ctx, menu)),
        prop_row(
            crate::tr!("cui", "prop-aliases"),
            iced::widget::row![look::input("", &aliases.join(", ")), more_button(edit),]
                .spacing(4)
                .align_y(iced::Center)
                .into(),
        ),
    ];
    out.extend(menu_in_use(ctx, menu).map(|note| prop_note(note, false)));
    out
}

/// The ID right-click menu `menu` has in its file: one known by its alias
/// (`OBJECT_TEXT`) has the ID made from it (`cmObjectText`).
fn shortcut_id(ctx: &Ctx<'_>, menu: &crate::ui::cui::Menu) -> String {
    use crate::ui::cui::merge::without_group;
    let file = super::tree::owner(ctx, Node::ShortcutMenus, &menu.alias);
    let id = file
        .and_then(|group| without_group(group, &menu.alias))
        .unwrap_or(&menu.alias);
    if crate::ui::cui::xml::is_shortcut_menu_alias(id) {
        crate::ui::cui::ids::shortcut_menu_id(&id.to_ascii_uppercase())
    } else {
        id.to_string()
    }
}

/// Where right-click menu `menu` shows, when the workspace in use shows
/// another one for the same alias.
fn menu_in_use(ctx: &Ctx<'_>, menu: &crate::ui::cui::Menu) -> Option<String> {
    use super::tree::owner;
    let file = owner(ctx, Node::ShortcutMenus, &menu.alias);
    let workspace = owner(ctx, Node::Workspaces, &ctx.current_workspace);
    let shown = menu.answers().iter().any(|alias| {
        let (own, _) = ctx.cui.shortcut_menus_in(alias, workspace);
        own.iter().any(|m| m.alias == menu.alias)
    });
    if shown {
        return None;
    }
    Some(match file.or(workspace) {
        Some(group) if file.is_some() => {
            crate::tr!("cui", "shortcut-menu-of-file", file = group)
        }
        Some(group) => crate::tr!("cui", "shortcut-menu-not-now", file = group),
        None => return None,
    })
}

/// Whether the menu or right-click menu `alias` comes with OCS and the
/// user changed it: Revert puts it back.
fn menu_edited(ctx: &Ctx<'_>, alias: &str) -> bool {
    let shipped = ctx.main.menu(alias).is_some() || ctx.main.shortcut_menu(alias).is_some();
    shipped && (ctx.user.menu(alias).is_some() || ctx.user.shortcut_menu(alias).is_some())
}

pub(super) fn element_id<'a>(id: &str) -> Prop<'a> {
    read_only(crate::tr!("cui", "prop-element-id"), id)
}

/// A kind with more places than this shows its first [`PLACES_SHOWN`].
const PLACES_MAX: usize = 5;
const PLACES_SHOWN: usize = 3;

/// Where something is used: the kind of place, its name there and its row.
pub(super) type UsedAt = (String, String, TreeTarget);

/// Where a command is used (see [`places_prop`]); last the keys it has.
fn used_in<'a>(ctx: &Ctx<'a>, id: &str) -> Prop<'a> {
    places_prop(ctx, id, command_places(ctx, id))
}

/// Where LISP command `name` is used: the places of every command whose
/// macro starts it, by its name or as `(c:name)`.
pub(super) fn lisp_used_in<'a>(ctx: &Ctx<'a>, name: &str) -> Prop<'a> {
    let starts = |macro_: &str| {
        let verb = crate::ui::cui::xml::cli_command(macro_);
        let called = verb.strip_prefix("(C:").map(|v| v.trim_end_matches(')'));
        called.unwrap_or(&verb).eq_ignore_ascii_case(name)
    };
    let commands = ctx.cui.commands.iter().filter(|c| starts(&c.macro_));
    let mut places: Vec<UsedAt> = commands.flat_map(|c| command_places(ctx, &c.id)).collect();
    // Of several commands: kind by kind.
    places.sort_by(|a, b| a.0.cmp(&b.0));
    places_prop(ctx, name, places)
}

fn command_places(ctx: &Ctx<'_>, id: &str) -> Vec<UsedAt> {
    let places = crate::ui::cui::command::uses_of(ctx.cui, id);
    let places = places.into_iter().map(|place| used_at(ctx, place));
    let keys = ctx.keys_of.as_ref().map(|of| of(id)).unwrap_or_default();
    let keys = keys.into_iter().map(|key| {
        let shown = crate::ui::window::shortcuts::key_text(&key);
        let kind = crate::tr!("cui", "place-keyboard");
        (kind, shown, TreeTarget::KeyNamed(key))
    });
    places.chain(keys).collect()
}

/// Used in: what to do, and under it a quieter row for each kind of the
/// `places` of `id` with their names. A double click on one opens it on its
/// page, its row picked.
pub(super) fn places_prop<'a>(ctx: &Ctx<'a>, id: &str, places: Vec<UsedAt>) -> Prop<'a> {
    let words = crate::tr!("cui", "used-in");
    if places.is_empty() {
        return read_only(words, &crate::tr!("cui", "used-nowhere"));
    }
    let line = |name: Element<'a, Message>, value: Element<'a, Message>| {
        iced::widget::row![
            container(name).width(Length::Fill),
            container(value).width(Length::Fixed(ss::CONTROL_WIDTH)),
        ]
        .spacing(24)
    };
    let how = text(crate::tr!("cui", "used-in-hint"))
        .size(ui_text::UI)
        .color(pl::MUTED());
    let head = line(text(words.clone()).size(13).into(), how.into());
    let mut rows = iced::widget::column![head].spacing(6);
    // The places come kind after kind.
    let mut kinds: Vec<(String, Vec<(String, TreeTarget)>)> = Vec::new();
    for (kind, name, target) in places {
        match kinds.last_mut() {
            Some((last, of)) if *last == kind => of.push((name, target)),
            _ => kinds.push((kind, vec![(name, target)])),
        }
    }
    for (kind, places) in kinds {
        let key = format!("used:{id}:{kind}");
        let long = places.len() > PLACES_MAX;
        let open = ctx.state.folded.contains(&key);
        let hidden = if long && !open {
            places.len() - PLACES_SHOWN
        } else {
            0
        };
        let shown = places.len() - hidden;
        let mut chips: Vec<Element<'a, Message>> = places
            .into_iter()
            .take(shown)
            .map(|(name, target)| place_chip(name, target))
            .collect();
        if long {
            let label = if open {
                crate::tr!("cui", "place-less")
            } else {
                format!("+{hidden}")
            };
            let words = move |color: iced::Color| {
                container(text(label.clone()).size(ui_text::UI).color(color)).padding([0, 4])
            };
            chips.push(quiet_link(words, msg(Msg::FoldTree(key))));
        }
        let name = container(text(kind).size(ui_text::UI).color(pl::MUTED()))
            .padding(iced::Padding::ZERO.left(km::INDENT));
        let chips = iced::widget::Row::with_children(chips)
            .spacing(km::FORM_TILE_GAP)
            .wrap()
            .vertical_spacing(km::FORM_TILE_GAP);
        rows = rows.push(line(name.into(), chips.into()));
    }
    Prop::Row(Setting::block(words, rows))
}

/// The name of a kind of place. The Quick Access Toolbar is a toolbar.
fn place_kind(kind: crate::ui::cui::command::PlaceKind) -> String {
    use crate::ui::cui::command::PlaceKind;
    match kind {
        PlaceKind::Toolbar | PlaceKind::Qat => crate::tr!("cui", "place-toolbar"),
        PlaceKind::RibbonPanel => crate::tr!("cui", "place-panel"),
        PlaceKind::Menu => crate::tr!("cui", "place-menu"),
        PlaceKind::ShortcutMenu => crate::tr!("cui", "place-shortcut-menu"),
        PlaceKind::DoubleClick => crate::tr!("cui", "place-double-click"),
        PlaceKind::MouseButton => crate::tr!("cui", "place-mouse-button"),
    }
}

/// Grey words that light up under the pointer; a press sends `on_press`.
/// `words` draws them in a colour.
pub(super) fn quiet_link<'a, E: Into<Element<'a, Message>>>(
    words: impl Fn(iced::Color) -> E,
    on_press: Message,
) -> Element<'a, Message> {
    iced::widget::mouse_area(iced::widget::hover(words(pl::MUTED()), words(pl::TEXT())))
        .on_press(on_press)
        .interaction(iced::mouse::Interaction::Pointer)
        .into()
}

/// A command's `place` as [`places_prop`] shows it.
fn used_at(ctx: &Ctx<'_>, place: crate::ui::cui::command::Place) -> UsedAt {
    use crate::ui::cui::command::{PlaceAt, PlaceKind};
    use crate::ui::cui::ribbon::Part;
    let label = match &place.at {
        PlaceAt::Menu(alias, _) if place.kind == PlaceKind::ShortcutMenu => ctx
            .cui
            .shortcut_menu(alias)
            .map_or(place.title, super::tree::shortcut_title),
        _ => place.title,
    };
    let target = match place.at {
        PlaceAt::Toolbar(alias, index) => TreeTarget::ToolbarItem(alias, index),
        PlaceAt::Qat(index) => TreeTarget::QatItem(index),
        PlaceAt::Panel(alias, path, index, entry) => TreeTarget::PanelPart(
            alias,
            match entry {
                Some(entry) => Part::Entry(path, index, entry),
                None => Part::Item(path, index),
            },
        ),
        PlaceAt::Menu(alias, path) => TreeTarget::Menu((alias, path)),
        PlaceAt::DoubleClick(kind) => TreeTarget::DoubleClick(kind),
        PlaceAt::MouseButton(alias, button) => TreeTarget::MouseButton(alias, button),
    };
    (place_kind(place.kind), label, target)
}

/// One place of [`places_prop`]: lit under the pointer, opened by a double
/// click.
fn place_chip<'a>(label: String, target: TreeTarget) -> Element<'a, Message> {
    use crate::ui::style::chrome;
    let chip = |lit: bool| {
        iced::widget::container(iced::widget::text(label.clone()).size(ui_text::UI))
            .padding([0, 6])
            .style(move |theme: &iced::Theme| iced::widget::container::Style {
                background: Some(iced::Background::Color(if lit {
                    chrome::hover(theme)
                } else {
                    chrome::row_selected_inactive(theme)
                })),
                border: iced::Border {
                    radius: 3.0.into(),
                    ..Default::default()
                },
                text_color: Some(chrome::text(theme)),
                ..Default::default()
            })
    };
    iced::widget::mouse_area(iced::widget::hover(chip(false), chip(true)))
        .on_double_click(msg(Msg::Reveal(target)))
        .interaction(iced::mouse::Interaction::Pointer)
        .into()
}

/// A property shown, not edited: its value in muted text.
pub(super) fn read_only<'a>(name: String, value: &str) -> Prop<'a> {
    prop_row(
        name,
        text(value.to_string())
            .size(13)
            .color(pl::MUTED())
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
            .into(),
    )
}

fn menu_props<'a>(ctx: &Ctx<'a>) -> Vec<Prop<'a>> {
    use crate::ui::cui::MenuItem;
    let Some(path) = ctx.state.menu.as_ref() else {
        return vec![prop_note(crate::tr!("cui", "pick-menu"), false)];
    };
    if path.1.is_empty() {
        let Some(menu) = ctx.cui.menu(&path.0) else {
            return Vec::new();
        };
        let changed = ctx
            .applied
            .menu(&path.0)
            .is_none_or(|m| m.title != menu.title);
        return vec![
            prop_head_edited(
                crate::tr!("cui", "menu-props"),
                menu_edited(ctx, &menu.alias).then(|| msg(Msg::Revert)),
            ),
            element_id(&menu.alias),
            prop_marked(
                crate::tr!("cui", "prop-title"),
                field(&menu.title, Msg::MenuTitle),
                changed,
            ),
            prop_note(crate::tr!("cui", "mnemonic-hint"), false),
            places_prop(
                ctx,
                &menu.alias,
                super::workspaces::uses_in(
                    ctx,
                    crate::ui::cui::edit_workspace::WsList::Menus,
                    &menu.alias,
                ),
            ),
        ];
    }
    let then = crate::ui::cui::edit::menu_entry(ctx.applied, path);
    match crate::ui::cui::edit::menu_entry(ctx.cui, path) {
        Some(MenuItem::Item(tool)) => {
            let was = match then {
                Some(MenuItem::Item(was)) => Some(was),
                _ => None,
            };
            let mut out = vec![
                prop_head(crate::tr!("cui", "menu-item-props")),
                prop_marked(
                    crate::tr!("cui", "prop-name"),
                    // Without a name of its own, the command's, greyed.
                    hinted_field(
                        &tool.label,
                        &crate::ui::toolbars::button::title(&crate::ui::cui::tool_title(tool)),
                        Msg::Label,
                    ),
                    was.is_none_or(|was| was.label != tool.label),
                ),
                prop_note(crate::tr!("cui", "menu-item-hint"), false),
            ];
            out.extend(command_props(ctx, &tool.cmd, &|w, v, h| {
                instant_field(ctx, w, v, h)
            }));
            out
        }
        Some(MenuItem::Sub(sub)) => vec![
            prop_head(crate::tr!("cui", "menu-props")),
            element_id(&sub.alias),
            prop_marked(
                crate::tr!("cui", "prop-title"),
                field(&sub.title, Msg::MenuTitle),
                !matches!(then, Some(MenuItem::Sub(was)) if was.title == sub.title),
            ),
        ],
        Some(MenuItem::Separator) => {
            vec![prop_note(crate::tr!("cui", "separator-hint"), false)]
        }
        Some(MenuItem::Kept(_)) => vec![prop_note(crate::tr!("cui", "kept-hint"), false)],
        None => Vec::new(),
    }
}
