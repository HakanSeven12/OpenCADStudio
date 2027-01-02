//! The Keyboard shortcuts page: the keys by the file they come from, with
//! OCS's built-in ones in a group of their own, the picked key's properties
//! and right-click menus. What the rows hold is in `shortcuts`.

use iced::widget::{button, container, row, text, Space};
use iced::{Element, Length};

use super::mouse::Place;
use super::props::{
    command_props, instant_field, prop_head_edited, prop_note, prop_row, read_only, Prop,
};
use super::{msg, Ctx, Dialog, Msg, ToolDraft, TreeTarget};
use crate::ui::kit::menu::Item;
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;
use crate::ui::style::panel_look as pl;
use crate::ui::style::panel_look::art;
use crate::ui::style::settings::{self as ss, Setting};
use crate::ui::window::shortcuts::{KeyRow, KeysView, PluginKey, PluginKeys, ShortcutMsg};

fn key(m: ShortcutMsg) -> Message {
    msg(Msg::Key(m))
}

/// The key under which the built-in keys' group is folded *open* in
/// `State::folded`: it starts shut.
pub const BUILT_IN_FOLD: &str = "keys:built-in";

/// Likewise for the group of the plugins' keys.
pub const PLUGINS_FOLD: &str = "keys:plugins";

/// The key under which plugin `id` in that group is folded *shut*.
fn plugin_fold(id: &str) -> String {
    format!("keys:plugin:{id}")
}

// ── The tree ───────────────────────────────────────────────────────────────

/// The search above the rows, in it the button that searches for the next
/// key pressed.
pub(super) fn search<'a>(ctx: &Ctx<'a>) -> Element<'a, Message> {
    let editor = ctx.keys.as_ref().map(|view| view.editor);
    let pressing = editor.is_some_and(|e| e.shortcut_capture_search);
    let hint = match pressing {
        true => crate::t!("Press a key combination...").into_owned(),
        false => crate::tr!("ribbon-customize", "keys-search"),
    };
    let press = pl::icon_button_tinted(
        art::KEYBOARD,
        crate::tr!("cui", "keys-search-press"),
        Some(key(ShortcutMsg::CaptureSearch)),
        if pressing { pl::ACCENT() } else { pl::MUTED() },
    );
    pl::search_clear(
        &hint,
        editor.map_or("", |e| &e.shortcut_filter),
        |typed| key(ShortcutMsg::EditorFilter(typed)),
        Some(press),
    )
}

/// Whether the search keeps a key of the main file (`None`, with the
/// built-in ones) or partial file `group`.
pub(super) fn finds(ctx: &Ctx<'_>, group: Option<&str>) -> bool {
    ctx.keys.as_ref().is_some_and(|view| {
        let mut shown = view.shown().into_iter().map(|idx| &view.rows[idx]);
        shown.any(|row| match row.built_in {
            true => group.is_none(),
            false => row.file.as_deref() == group,
        }) || (group.is_none() && view.finds_plugin_key())
    })
}

/// The keys of the main file (`None`) or partial file `group`; under the
/// main file's the built-in ones and those of the plugins.
pub(super) fn tree_rows<'a>(
    ctx: &Ctx<'a>,
    group: Option<&str>,
    rows: &mut Vec<Element<'a, Message>>,
) {
    let Some(view) = ctx.keys.as_ref() else {
        return;
    };
    let shown = view.shown();
    let (built_in, own): (Vec<usize>, Vec<usize>) =
        shown.into_iter().partition(|idx| view.rows[*idx].built_in);
    for idx in own {
        if view.rows[idx].file.as_deref() == group {
            rows.push(key_row(ctx, idx, &view.rows[idx], 2));
        }
    }
    if group.is_some() {
        return;
    }
    if !built_in.is_empty() {
        built_in_rows(ctx, view, built_in, rows);
    }
    if view.finds_plugin_key() {
        plugin_rows(ctx, view, rows);
    }
}

/// The group of OCS's built-in keys.
fn built_in_rows<'a>(
    ctx: &Ctx<'a>,
    view: &KeysView<'_>,
    built_in: Vec<usize>,
    rows: &mut Vec<Element<'a, Message>>,
) {
    let open = view.searching() || ctx.state.folded.contains(BUILT_IN_FOLD);
    let fold = msg(Msg::FoldTree(BUILT_IN_FOLD.to_string()));
    rows.push(
        ctx.row(crate::tr!("cui", "keys-built-in"))
            .depth(ctx.indent(2))
            .fold(open, fold.clone())
            .active(ctx.active)
            .on_press(fold)
            .menu(ctx.row_menu(TreeTarget::BuiltInKeys))
            .view(),
    );
    if open {
        for idx in built_in {
            rows.push(key_row(ctx, idx, &view.rows[idx], 3));
        }
    }
}

/// The group of the keys plugins bring, each plugin's on a fold of its own.
fn plugin_rows<'a>(ctx: &Ctx<'a>, view: &KeysView<'_>, rows: &mut Vec<Element<'a, Message>>) {
    let open = view.searching() || ctx.state.folded.contains(PLUGINS_FOLD);
    let fold = msg(Msg::FoldTree(PLUGINS_FOLD.to_string()));
    rows.push(
        ctx.row(crate::t!("Plugins").into_owned())
            .depth(ctx.indent(2))
            .fold(open, fold.clone())
            .active(ctx.active)
            .on_press(fold)
            .view(),
    );
    if !open {
        return;
    }
    let picked = view.plugin_key_picked();
    for plugin in &view.plugins {
        let keys = view.plugin_keys_shown(plugin);
        if keys.is_empty() {
            continue;
        }
        let key = plugin_fold(&plugin.id);
        let open = view.searching() || !ctx.state.folded.contains(&key);
        let fold = msg(Msg::FoldTree(key));
        rows.push(
            ctx.row(plugin.name.clone())
                .depth(ctx.indent(3))
                .fold(open, fold.clone())
                .active(ctx.active)
                .on_press(fold)
                .view(),
        );
        for its in keys.into_iter().filter(|_| open) {
            let lit = picked.is_some_and(|(of, key)| of.id == plugin.id && key.key == its.key);
            let press = Msg::SelectPluginKey(plugin.id.clone(), its.key.clone());
            rows.push(
                ctx.row(its.name.clone())
                    .depth(ctx.indent(4))
                    .caret_room()
                    .icon(key_and_picture(pl::keycaps(&its.key), its.picture))
                    .muted(its.taken_by.is_some())
                    .selected(lit)
                    .active(ctx.active)
                    .on_press(msg(press))
                    .view(),
            );
        }
    }
}

/// What stands before a key's name: its caps and its command's picture.
fn key_and_picture<'a>(
    caps: Element<'a, Message>,
    picture: Option<&'static [u8]>,
) -> iced::widget::Row<'a, Message> {
    let picture: Element<'a, Message> = match picture {
        Some(picture) => crate::ui::icons::tool(picture, km::ROW_ICON),
        None => pl::ui_icon(art::KEYBOARD, km::ROW_ICON, pl::MUTED()),
    };
    row![container(caps).width(Length::Fixed(km::CUI_KEY_W)), picture]
        .spacing(km::TOOL_GAP)
        .align_y(iced::Center)
}

/// Whether the search keeps nothing.
pub(super) fn none_found(ctx: &Ctx<'_>) -> Option<String> {
    let view = ctx.keys.as_ref()?;
    let query = &view.editor.shortcut_filter;
    (view.searching() && view.shown().is_empty() && !view.finds_plugin_key())
        .then(|| crate::tf!("No shortcut matches \"{}\"", query).into_owned())
}

fn key_row<'a>(ctx: &Ctx<'a>, idx: usize, shown: &KeyRow, depth: u16) -> Element<'a, Message> {
    let editor = ctx.keys.as_ref().map(|view| view.editor);
    let armed = editor.is_some_and(|e| e.shortcut_capture_row == Some(idx));
    let mut label = shown.name.clone();
    if shown.edited {
        label = format!("{label}  ({})", crate::tr!("cui", "edited"));
    }
    let caps: Element<'a, Message> = match shown.key.as_str() {
        "" => {
            let words = if armed { "…" } else { "—" };
            let color = if armed { pl::ACCENT() } else { pl::FAINT() };
            text(words).size(12).color(color).into()
        }
        key => pl::keycaps(key),
    };
    ctx.row(label)
        .depth(ctx.indent(depth))
        .caret_room()
        .icon(key_and_picture(caps, shown.picture))
        .muted(shown.key.is_empty() && !armed)
        .selected(editor.is_some_and(|e| e.shortcut_selected == Some(idx)))
        .active(ctx.active)
        .on_press(msg(Msg::SelectKey(idx)))
        .menu(ctx.row_menu(TreeTarget::Key(idx)))
        .view()
}

// ── Right-click menus ──────────────────────────────────────────────────────

/// The dialog to pick a command: for row `at`, else for a new one.
fn dialog(at: Option<usize>) -> Message {
    msg(Msg::Dialog(Some(Dialog::Mouse {
        place: Place::Key(at),
        create: false,
        picked: None,
        draft: ToolDraft::default(),
    })))
}

/// "New shortcut…".
pub(super) fn add_item() -> Item {
    Item::new(add_label(), add())
}

pub(super) fn add_label() -> String {
    format!("{}…", crate::tr!("cui", "new-shortcut"))
}

/// What "New shortcut…" does.
pub(super) fn add() -> Message {
    dialog(None)
}

/// "Reset all to default".
pub(super) fn reset_item() -> Item {
    Item::new(
        crate::tr!("cui", "keys-reset"),
        key(ShortcutMsg::EditorResetAsk),
    )
}

pub(super) fn menu_items(ctx: &Ctx<'_>, target: &TreeTarget) -> Option<Vec<Item>> {
    let idx = match target {
        TreeTarget::BuiltInKeys => return Some(vec![add_item(), reset_item()]),
        TreeTarget::Key(idx) => *idx,
        _ => return None,
    };
    let view = ctx.keys.as_ref()?;
    let shown = view.rows.get(idx)?;
    let mut out = vec![Item::new(
        format!("{}…", crate::tr!("cui", "change-key")),
        key(ShortcutMsg::CaptureStart(idx)),
    )];
    if !shown.built_in {
        out.push(Item::new(
            format!("{}…", crate::tr!("cui", "replace-command")),
            dialog(Some(idx)),
        ));
    }
    out.extend([Item::Separator, add_item(), Item::Separator]);
    out.push(
        Item::new(
            crate::tr!("cui", "revert"),
            key(ShortcutMsg::EditorRevert(idx)),
        )
        .icon(art::ROTATE)
        .enabled(shown.edited && view.came),
    );
    let gone = key(ShortcutMsg::EditorRemove(idx));
    out.push(if shown.built_in {
        Item::new(crate::tr!("cui", "mouse-clear"), gone).enabled(!shown.key.is_empty())
    } else {
        Item::new(crate::tr!("cui", "delete"), gone)
    });
    Some(out)
}

// ── The properties ─────────────────────────────────────────────────────────

/// The picked row's key, then its command's properties.
pub(super) fn props<'a>(ctx: &Ctx<'a>) -> Vec<Prop<'a>> {
    let none = || vec![prop_note(crate::tr!("cui", "pick-key"), false)];
    let Some(view) = ctx.keys.as_ref() else {
        return none();
    };
    if let Some((plugin, its)) = view.plugin_key_picked() {
        return plugin_key_props(plugin, its);
    }
    let Some(idx) = view.editor.shortcut_selected else {
        return none();
    };
    let Some(shown) = view.rows.get(idx) else {
        return none();
    };
    let revert = (shown.edited && view.came).then(|| key(ShortcutMsg::EditorRevert(idx)));
    let mut out = vec![
        prop_head_edited(crate::tr!("cui", "shortcut-props"), revert),
        prop_row(crate::tr!("cui", "prop-keys"), key_field(ctx, idx, shown)),
    ];
    if let Some(taken) = view.editor.shortcut_taken.as_ref().filter(|t| t.row == idx) {
        let by = view.rows.get(taken.by).map_or("", |row| row.name.as_str());
        let words = crate::tr!("cui", "key-assigned-to", name = by.to_string());
        let buttons = row![
            pl::primary_button(
                crate::tr!("cui", "key-use-here"),
                Some(key(ShortcutMsg::UseHere)),
            ),
            pl::secondary_button(
                crate::tr!("cui", "key-other"),
                Some(key(ShortcutMsg::CaptureStart(idx))),
            ),
        ]
        .spacing(8);
        let ask = iced::widget::column![text(words.clone()).size(13).color(pl::DANGER()), buttons,]
            .spacing(8);
        out.push(Prop::Row(Setting::block(words, ask)));
    }
    let plugins = match shown.key.as_str() {
        "" => Vec::new(),
        key => view.plugins_with(key),
    };
    if !plugins.is_empty() {
        let plugins = plugins.join(", ");
        out.push(prop_note(crate::tr!("cui", "key-plugin-too", plugins = plugins), false));
    }
    if let Some(id) = &shown.command {
        out.extend(command_props(ctx, id, &|which, value, hint| {
            instant_field(ctx, which, value, hint)
        }));
        return out;
    }
    out.push(read_only(crate::tr!("cui", "prop-name"), &shown.name));
    // By its button's name: the command itself too.
    let runs = view.editor.shortcut_editor_rows.get(idx);
    let runs = runs.map_or("", |(_, action)| action.as_str());
    if !shown.built_in && !runs.is_empty() && !runs.eq_ignore_ascii_case(&shown.name) {
        out.push(read_only(crate::tr!("cui", "prop-command"), runs));
    }
    if !view.help.is_empty() && view.help != shown.name {
        out.push(read_only(crate::tr!("cui", "prop-help"), &view.help));
    }
    if shown.built_in {
        out.push(prop_note(crate::tr!("cui", "keys-built-in-hint"), false));
    } else if shown.list {
        out.push(prop_note(crate::tr!("cui", "key-is-list"), true));
    } else if shown.unknown {
        out.push(prop_note(
            crate::tf!("Unknown command: {}", shown.name).into_owned(),
            true,
        ));
    }
    out
}

/// A plugin's key: what it runs, to read only.
fn plugin_key_props<'a>(plugin: &PluginKeys, its: &PluginKey) -> Vec<Prop<'a>> {
    let mut out = vec![
        prop_head_edited(crate::tr!("cui", "shortcut-props"), None),
        prop_row(crate::tr!("cui", "prop-keys"), pl::keycaps(&its.key)),
        read_only(crate::tr!("cui", "prop-name"), &its.name),
    ];
    if !its.action.eq_ignore_ascii_case(&its.name) {
        out.push(read_only(crate::tr!("cui", "prop-command"), &its.action));
    }
    if let Some(name) = &its.taken_by {
        let words = crate::tr!("cui", "key-plugin-taken", name = name.clone());
        out.push(prop_note(words, true));
    }
    let words = crate::tr!("cui", "keys-plugin-hint", plugin = plugin.name.clone());
    out.push(prop_note(words, false));
    out
}

/// The key as caps in a field, with "…": a press on either takes the next
/// key pressed.
fn key_field<'a>(ctx: &Ctx<'a>, idx: usize, shown: &KeyRow) -> Element<'a, Message> {
    let editor = ctx.keys.as_ref().map(|view| view.editor);
    let armed = editor.is_some_and(|e| e.shortcut_capture_row == Some(idx));
    let taken = editor.and_then(|e| e.shortcut_taken.as_ref().filter(|t| t.row == idx));
    let value: Element<'a, Message> = if armed {
        text(crate::t!("Press a key combination...").into_owned())
            .size(13)
            .color(pl::ACCENT())
            .into()
    } else {
        match taken.map_or(shown.key.as_str(), |taken| taken.key.as_str()) {
            "" => text(crate::tr!("cui", "key-none"))
                .size(13)
                .color(pl::FAINT())
                .into(),
            key => pl::keycaps(key),
        }
    };
    let lit = armed || taken.is_some();
    let field = button(
        row![value, Space::new().width(Length::Fill)]
            .align_y(iced::Center)
            .height(Length::Fixed(20.0)),
    )
    .padding([4, 8])
    .width(Length::Fill)
    .on_press(key(ShortcutMsg::CaptureStart(idx)))
    .style(move |_: &iced::Theme, _| button::Style {
        background: Some(iced::Background::Color(pl::FIELD())),
        text_color: pl::TEXT(),
        border: iced::Border {
            color: if lit { pl::ACCENT() } else { pl::BORDER() },
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    });
    row![
        field,
        ss::row_button("…", Some(key(ShortcutMsg::CaptureStart(idx)))).padding([5, 10]),
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}
