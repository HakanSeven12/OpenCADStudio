//! The window's small dialogs: "Add toolbar" (and menu, submenu) asks a
//! title; "Add tool" picks an available tool or makes a new one; "Manage
//! your customizations" lists the user's changes and the loaded files, to
//! keep or put back; closing with edits not applied asks whether to apply them.

use iced::widget::{column, container, mouse_area, scrollable, text_input, Space};
use iced::{Element, Length};

use super::look;
use super::{msg, Ctx, Dialog, Msg, TitleFor, ToolDraft, ToolField};
use crate::ui::cui::changes::{Category, Change, Kind, Part};
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;
use crate::ui::style::panel_look as pl;
use crate::ui::style::panel_look::input_style as field_style;
use crate::ui::style::text as ui_text;

/// "Manage your customizations…": its width, and its lists' height.
const MANAGE_W: f32 = 760.0;
const MANAGE_H: f32 = 320.0;

/// A category's heading in the list of changes.
pub(super) fn category_name(category: Category) -> String {
    match category {
        Category::Files => crate::tr!("cui", "manage-files"),
        Category::Workspaces => crate::tr!("cui", "node-workspaces"),
        Category::Toolbars => crate::tr!("cui", "node-toolbars"),
        Category::Menus => crate::tr!("cui", "node-menus"),
        Category::ShortcutMenus => crate::tr!("cui", "node-shortcut-menus"),
        Category::Ribbon => crate::tr!("cui", "tab-ribbon"),
        Category::Qat => crate::tr!("cui", "node-qat"),
        Category::Mouse => crate::tr!("cui", "tab-mouse"),
        Category::ObjectProps => crate::tr!("cui", "tab-properties"),
        Category::Commands => crate::tr!("cui", "manage-commands"),
        Category::Keys => crate::tr!("ribbon-customize", "shortcuts"),
    }
}

/// A change's colour: added green, modified blue, removed red.
fn kind_color(theme: &iced::Theme, kind: Kind) -> iced::Color {
    use crate::ui::style::chrome;
    let color = match kind {
        Kind::Added => chrome::success(theme),
        Kind::Modified => chrome::accent(theme),
        Kind::Removed => chrome::danger(theme),
    };
    // Lighter on a dark theme, so a name reads on the list's background.
    if chrome::is_dark(theme) {
        chrome::mix(color, iced::Color::WHITE, 0.35)
    } else {
        color
    }
}

/// The heading of a list of a change's (a workspace's Menus, …).
fn list_name(key: &str) -> String {
    match key {
        "ws-menus" => crate::tr!("cui", "ws-menus"),
        "ws-toolbars" => crate::tr!("cui", "ws-toolbars"),
        "ws-panels" => crate::tr!("cui", "ws-panels"),
        _ => crate::tr!("cui", "ws-ribbon"),
    }
}

/// The key a heading of the list (a category, a change, a list of a
/// change's) is folded shut under.
fn manage_key(what: &str) -> String {
    format!("manage:{what}")
}

/// The change `part` names, an entry of one too.
fn find_change<'c>(changes: &'c [Change], part: &Part) -> Option<&'c Change> {
    changes.iter().find_map(|change| {
        if &change.part == part {
            Some(change)
        } else {
            find_change(&change.children, part)
        }
    })
}

/// A change's row, then (unfolded) the changes inside it under the
/// headings of their lists.
fn change_rows<'a>(
    ctx: &Ctx<'a>,
    change: &Change,
    depth: u16,
    out: &mut Vec<Element<'a, Message>>,
) {
    use iced::widget::checkbox;
    let state = &ctx.state.manage;
    let part = change.part.clone();
    let key = manage_key(&format!("{:?}", change.part));
    let open = !state.closed.contains(&key);
    let kind = change.kind;
    let title = if change.title.is_empty() {
        category_name(change.part.category())
    } else {
        change.title.clone()
    };
    let check = part.clone();
    let mut row = ctx
        .row(title)
        .depth(depth)
        .icon(
            checkbox(!state.unchecked.contains(&change.part))
                .on_toggle(move |on| msg(Msg::ManageCheck(check.clone(), on)))
                .size(km::FORM_CHECK),
        )
        .tint(move |theme| kind_color(theme, kind))
        .selected(state.picked.as_ref() == Some(&change.part))
        .active(ctx.active)
        .on_press(msg(Msg::ManagePick(part)));
    let has_shown = change
        .children
        .iter()
        .any(|c| state.positional || !c.positional);
    row = if !has_shown {
        row.caret_room()
    } else {
        row.fold(open, msg(Msg::ManageFold(key)))
    };
    out.push(row.view());
    if !open {
        return;
    }
    let mut heading: Option<&'static str> = None;
    for child in change
        .children
        .iter()
        .filter(|c| state.positional || !c.positional)
    {
        let mut at = depth + 1;
        if let Some(name) = child.heading {
            if heading != Some(name) {
                heading = Some(name);
                out.push(
                    ctx.row(list_name(name))
                        .depth(depth + 1)
                        .caret_room()
                        .view(),
                );
            }
            at += 1;
        }
        change_rows(ctx, child, at, out);
    }
}

/// A value longer than this (in characters) shows on lines of its own in
/// Manage's details.
const LONG_VALUE: usize = 40;

/// "Manage your customizations…": the user's changes by category as a
/// tree, each element with what changed inside it, each checked to keep or
/// unchecked to put back on OK, the picked one's properties beside them.
fn manage_dialog<'a>(ctx: &Ctx<'a>) -> Element<'a, Message> {
    use iced::widget::{row, text};
    ctx.new_tree();
    let state = &ctx.state.manage;
    let close = msg(Msg::Dialog(None));
    let shown: Vec<&Change> = ctx
        .changes
        .iter()
        .filter(|c| state.positional || !c.positional)
        .collect();
    let mut list: Vec<Element<'a, Message>> = Vec::new();
    let mut heading = None;
    let mut open = true;
    for change in &shown {
        let category = change.part.category();
        if heading != Some(category) {
            heading = Some(category);
            let key = manage_key(&format!("{category:?}"));
            open = !state.closed.contains(&key);
            list.push(
                ctx.row(category_name(category))
                    .fold(open, msg(Msg::ManageFold(key)))
                    .view(),
            );
        }
        if open {
            change_rows(ctx, change, 1, &mut list);
        }
    }
    if shown.is_empty() {
        list.push(kit::form::hint(crate::tr!("cui", "manage-none"), false));
    }
    let picked = state
        .picked
        .as_ref()
        .and_then(|part| find_change(&ctx.changes, part));
    // The picked change's properties as card rows: the name on the left,
    // the value on the right, one that differs from the main file's
    // marked and in blue.
    let mut props: Vec<crate::ui::style::settings::Setting<'a>> = Vec::new();
    if let Some(change) = picked {
        use crate::ui::style::settings::Setting;
        for prop in &change.props {
            let changed = change.kind == Kind::Modified && prop.changed();
            let style = move |theme: &iced::Theme| text::Style {
                color: changed.then(|| kind_color(theme, Kind::Modified)),
            };
            let name = crate::ui::cui::changes::prop_label(&prop.name);
            let value = text(prop.now.clone()).size(13).style(style);
            // A long value (the order of a list) wraps under its name: the
            // row would cut it.
            if prop.now.chars().count() > LONG_VALUE {
                props.push(Setting::block(
                    name.clone(),
                    column![
                        text(name).size(13).style(style),
                        container(value).padding(iced::Padding::ZERO.left(km::INDENT)),
                    ]
                    .spacing(4),
                ));
            } else {
                props.push(Setting::new(name, value).changed(changed));
            }
        }
        let hint = match change.kind {
            Kind::Added => crate::tr!("cui", "manage-hint-added"),
            Kind::Modified => crate::tr!("cui", "manage-hint-modified"),
            Kind::Removed => crate::tr!("cui", "manage-hint-removed"),
        };
        props.push(Setting::note(hint));
    }
    let count = props.len();
    let mut details = column![];
    for (index, setting) in props.into_iter().enumerate() {
        details = details.push(crate::ui::style::settings::setting_row(setting));
        if index + 1 < count {
            details = details.push(pl::card_divider());
        }
    }
    let frame = |content: Element<'a, Message>| {
        container(
            scrollable(container(content).padding(iced::Padding {
                right: 10.0,
                ..iced::Padding::ZERO
            }))
            .direction(iced::widget::scrollable::Direction::Vertical(pl::thin_bar()))
            .style(pl::scroll_style),
        )
        .width(Length::FillPortion(1))
        .height(Length::Fixed(MANAGE_H))
        .padding(4)
        .style(pl::well_style)
    };
    let legend = |kind: Kind, name: String| -> Element<'a, Message> {
        text(format!("● {name}"))
            .size(ui_text::UI)
            .style(move |theme: &iced::Theme| text::Style {
                color: Some(kind_color(theme, kind)),
            })
            .into()
    };
    let body = column![
        kit::form::note(crate::tr!("cui", "manage-intro"), false),
        row![frame(column(list).into()), frame(details.into()),].spacing(10),
        row![
            kit::form::check(
                crate::tr!("cui", "manage-positional"),
                state.positional,
                Some(msg(Msg::ManagePositional(!state.positional))),
            ),
            legend(Kind::Added, crate::tr!("cui", "manage-added")),
            legend(Kind::Modified, crate::tr!("cui", "manage-modified")),
            legend(Kind::Removed, crate::tr!("cui", "manage-removed")),
        ]
        .spacing(km::FORM_SECTION_GAP)
        .align_y(iced::Center),
    ]
    .spacing(km::FORM_BUTTON_GAP);
    look::popover(
        crate::tr!("cui", "manage-title"),
        close.clone(),
        body,
        Some(look::footer_split(
            vec![
                look::button(
                    crate::tr!("cui", "manage-retain"),
                    msg(Msg::ManageAll(true)),
                ),
                look::button(
                    crate::tr!("cui", "manage-revert"),
                    msg(Msg::ManageAll(false)),
                ),
            ],
            vec![
                look::btn(crate::tr!("cui", "ok"), msg(Msg::ManageOk)),
                look::btn(crate::tr!("cui", "cancel"), close),
            ],
        )),
        MANAGE_W,
    )
}

/// The pick list's height in the "Add tool" dialog, its search included.
const PICK_H: f32 = 300.0;
/// The Add tool dialog's body in both modes: the pick list with room
/// under it for the picked tool's summary, so switching modes or picking
/// a tool leaves the dialog the same height and its top in place.
const TOOL_BODY_H: f32 = PICK_H + 100.0;
/// The "Add tool" dialog's width: room for a tool's help and command.
const TOOL_W: f32 = 560.0;
/// A picture's tile in the "Add tool" form.
const TILE: f32 = 32.0;

/// A field of the "Add tool" form, typed into for `field`, in the code font
/// when `mono` (a command); `placeholder` shows greyed while empty.
fn tool_input<'a>(
    value: &str,
    field: ToolField,
    mono: bool,
    placeholder: &str,
) -> Element<'a, Message> {
    let input = input(placeholder, value, move |s| Msg::DialogField(field, s));
    if mono {
        input.font(iced::Font::MONOSPACE).into()
    } else {
        input.into()
    }
}

fn field<'a>(value: &str, on_input: impl Fn(String) -> Msg + 'a) -> Element<'a, Message> {
    input("", value, on_input).into()
}

/// A field of a dialog: Enter is its OK.
fn input<'a>(
    placeholder: &str,
    value: &str,
    on_input: impl Fn(String) -> Msg + 'a,
) -> iced::widget::TextInput<'a, Message> {
    text_input(placeholder, value)
        .on_input(move |s| msg(on_input(s)))
        .on_submit(msg(Msg::DialogOk))
        .size(ui_text::UI)
        .padding([5, 8])
        .style(field_style)
}

fn ok_cancel<'a>(ok: bool) -> Element<'a, Message> {
    look::footer(vec![
        look::btn_if(crate::tr!("cui", "ok"), msg(Msg::DialogOk), ok),
        look::btn(crate::tr!("cui", "cancel"), msg(Msg::Dialog(None))),
    ])
}

pub fn view<'a>(ctx: &Ctx<'a>, dialog: &Dialog) -> Element<'a, Message> {
    let close = msg(Msg::Dialog(None));
    let popover = match dialog {
        Dialog::Title(kind, title) => {
            let heading = match kind {
                TitleFor::Toolbar(_) => crate::tr!("cui", "new-toolbar"),
                TitleFor::Menu(_) => crate::tr!("cui", "new-menu"),
                TitleFor::Submenu => crate::tr!("cui", "add-submenu"),
                TitleFor::Workspace(_) => crate::tr!("cui", "new-workspace"),
                TitleFor::Toolbox(_) => crate::tr!("cui", "new-toolbox"),
                TitleFor::WorkspaceCopy { .. } => crate::tr!("cui", "copy-to-partial"),
            };
            let label = match kind {
                TitleFor::Workspace(_) | TitleFor::WorkspaceCopy { .. } => {
                    crate::tr!("cui", "ws-name")
                }
                TitleFor::Toolbox(_) => crate::tr!("cui", "prop-name"),
                _ => crate::tr!("cui", "prop-title"),
            };
            let mut rows = vec![kit::form::row(label, field(title, Msg::DialogTitle))];
            if let TitleFor::WorkspaceCopy { along, .. } = kind {
                if !along.is_empty() {
                    let list = along.join(", ");
                    let text = crate::tr!("cui", "ws-copy-along", list = list);
                    rows.push(kit::form::label_note(text, false));
                }
                rows.push(kit::form::label_note(
                    crate::tr!("cui", "ws-copy-not"),
                    false,
                ));
            }
            popover(
                heading,
                close,
                kit::form::rows(rows),
                Some(ok_cancel(!title.trim().is_empty())),
            )
        }
        Dialog::Tool {
            create,
            picked,
            draft,
            ..
        } => tool_dialog(ctx, *create, picked.as_ref(), draft, None, None),
        Dialog::Mouse {
            place,
            create,
            picked,
            draft,
        } => {
            let top = super::mouse::dialog_top(ctx, place);
            tool_dialog(ctx, *create, picked.as_ref(), draft, None, Some(top))
        }
        Dialog::Manage => manage_dialog(ctx),
        Dialog::ContextMenu(draft) => super::context_menu::view(draft),
        Dialog::Picture(draft) => super::picture::view(draft),
        Dialog::NewTool {
            into,
            create,
            picked,
            draft,
            ..
        } => tool_dialog(ctx, *create, picked.as_ref(), draft, Some(into), None),
        Dialog::Notice(heading, text) => popover(
            heading.clone(),
            close.clone(),
            kit::form::rows(vec![kit::form::note(text.clone(), false)]),
            Some(look::footer(vec![look::btn(
                crate::tr!("cui", "ok"),
                close,
            )])),
        ),
        Dialog::ConfirmToolbox(name) => confirm_dialog(
            crate::tr!("cui", "delete-toolbox"),
            crate::tr!(
                "cui",
                "delete-toolbox-ask",
                name = super::tools::toolbox_title(&ctx.partials, name)
            ),
        ),
        Dialog::ConfirmTool(id) => confirm_dialog(
            crate::tr!("cui", "delete-tool"),
            crate::tr!(
                "cui",
                "delete-tool-ask",
                name = ctx.cui.command(id).map_or_else(
                    || id.clone(),
                    crate::ui::cui::command::CommandDef::shown_name
                )
            ),
        ),
        Dialog::PickTab(_, _, picked) => pick_tab_dialog(ctx, picked.as_deref()),
        Dialog::PickPanel(_, _, picked) => pick_panel_dialog(ctx, picked.as_deref()),
        Dialog::ConfirmWorkspace(index) => confirm_workspace_dialog(ctx, *index),
        Dialog::Import(import) => super::import_view::view(ctx, import),
        Dialog::ConfirmClose => ask_dialog(
            crate::tr!("cui", "confirm-close"),
            crate::tr!("cui", "confirm-close-text"),
            crate::tr!("cui", "apply"),
            crate::tr!("cui", "discard"),
            Msg::CloseAnswer,
        ),
        Dialog::PartialChanged(_, path, _) => ask_dialog(
            crate::tr!("cui", "file-changed"),
            crate::tr!("cui", "file-changed-text", path = path.clone()),
            crate::tr!("cui", "overwrite"),
            crate::tr!("cui", "save-partial-as"),
            Msg::PartialAnswer,
        ),
        Dialog::UnsavedPartial(group, _) => ask_dialog(
            crate::tr!("cui", "unsaved-partial"),
            crate::tr!("cui", "unsaved-partial-text", group = group.clone()),
            crate::tr!("cui", "save-partial"),
            crate::tr!("cui", "dont-save"),
            Msg::PartialAnswer,
        ),
    };
    // Over the window, which a press outside the dialog does not reach,
    // nor the pointer: the rows under the dialog do not light up as it
    // moves over the dialog's own.
    let catcher = mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
        .on_press(Message::Noop)
        .interaction(iced::mouse::Interaction::Idle);
    // In the middle, moved as far as its head was dragged.
    let at = ctx.state.dialog_at;
    let placed = container(popover)
        .center(Length::Fill)
        .padding(iced::Padding {
            top: (2.0 * at.y).max(0.0),
            bottom: (-2.0 * at.y).max(0.0),
            left: (2.0 * at.x).max(0.0),
            right: (-2.0 * at.x).max(0.0),
        });
    // Always the same shape: while the head is held, the pointer's moves
    // and its release anywhere over the window move and drop the dialog.
    let mut layer = mouse_area(iced::widget::stack![catcher, placed]);
    if ctx.state.dialog_grab.is_some() {
        layer = layer
            .on_move(|at| msg(Msg::DialogMove(at)))
            .on_release(msg(Msg::DialogDrop))
            .interaction(iced::mouse::Interaction::Grabbing);
    }
    // Over the dialog's own rows too; always wrapped, so they keep their
    // state.
    crate::ui::kit::pointer_look(
        layer,
        ctx.state
            .dialog_grab
            .is_some()
            .then_some(iced::mouse::Interaction::Grabbing),
    )
}

/// "Add tool…": a switch between picking an available tool, from one box
/// holding the search and the tools with the picked one summed up under
/// it, and making a new one in a short form. The main button names what
/// it does. `top` holds the rows of the place it is for, on the Mouse page.
fn tool_dialog<'a>(
    ctx: &Ctx<'a>,
    create: bool,
    picked: Option<&ToolDraft>,
    draft: &ToolDraft,
    into: Option<&str>,
    top: Option<super::mouse::DialogTop<'a>>,
) -> Element<'a, Message> {
    let close = msg(Msg::Dialog(None));
    let mode = pl::segmented(
        vec![
            (
                crate::tr!("cui", "mode-pick"),
                msg(Msg::DialogCreate(false)),
            ),
            (
                crate::tr!("cui", "mode-create"),
                msg(Msg::DialogCreate(true)),
            ),
        ],
        usize::from(create),
    );
    let body: Element<'a, Message> = if create {
        tool_form(ctx, draft, into)
    } else {
        // The search as the box's top row, as in the Command List.
        let rows = super::tools::pick_rows(ctx, picked);
        let list = look::search_list(
            &ctx.state.dialog_search,
            |s| msg(Msg::DialogSearch(s)),
            scrollable(column(rows)),
        );
        match picked {
            Some(tool) => column![list, look::tool_summary(tool)].spacing(10).into(),
            None => list.into(),
        }
    };
    let (ok, label) = if create {
        (
            !draft.command.trim().is_empty(),
            crate::tr!("cui", "create-and-add"),
        )
    } else {
        (picked.is_some(), crate::tr!("cui", "add"))
    };
    let mut content = column![].spacing(12);
    let mut height = TOOL_BODY_H;
    let (title, ok, label) = match top {
        Some(top) => {
            content = content.push(look::form_surface(top.rows));
            if let Some(note) = top.note {
                content = content.push(kit::form::note(note, false));
            }
            // The rows on top take their room from the list.
            height = PICK_H;
            let label = if top.change {
                crate::tr!("cui", "ok")
            } else {
                label
            };
            (top.title, ok && top.ready, label)
        }
        None if ctx.state.node == super::Node::Workspaces => {
            (crate::tr!("cui", "ws-add-onswitch"), ok, label)
        }
        None => (crate::tr!("cui", "add-tool"), ok, label),
    };
    let content = content.push(mode).push(
        container(body)
            .height(Length::Fixed(height))
            .align_y(iced::Top),
    );
    look::popover(
        title,
        close.clone(),
        content,
        Some(look::footer(vec![
            look::btn_if(label, msg(Msg::DialogOk), ok),
            look::btn(crate::tr!("cui", "cancel"), close),
        ])),
        TOOL_W,
    )
}

/// The "Add tool" form for a new tool: where it is kept, then its name,
/// command, help and picture, on one surface.
fn tool_form<'a>(ctx: &Ctx<'a>, draft: &ToolDraft, into: Option<&str>) -> Element<'a, Message> {
    let kept = match into {
        Some(into) => super::tools::toolbox_title(&ctx.partials, into),
        None => crate::tr!("cui", "tool-kept-user"),
    };
    let mut rows: Vec<(String, Element<'a, Message>)> = vec![
        (
            crate::tr!("cui", "prop-toolbox"),
            iced::widget::text(kept)
                .size(ui_text::UI)
                .color(pl::MUTED())
                .into(),
        ),
        (
            crate::tr!("cui", "prop-title"),
            tool_input(&draft.title, ToolField::Title, false, ""),
        ),
        (
            crate::tr!("cui", "prop-command"),
            tool_input(&draft.command, ToolField::Command, true, ""),
        ),
        (
            crate::tr!("cui", "prop-help"),
            tool_input(
                &draft.help,
                ToolField::Help,
                false,
                // Empty, the text its tooltip shows.
                &crate::ui::ribbon::command_help(&draft.command).unwrap_or_default(),
            ),
        ),
    ];
    // The picture itself with its name, and Choose… (Tool Image); both
    // pictures when the small and large ones differ.
    let tile = |picture: &str| -> Element<'a, Message> {
        let art = crate::ui::cui::Image::from_attr(picture)
            .and_then(|image| image.picture())
            .unwrap_or_else(|| super::tools::draft_picture(draft));
        container(crate::ui::icons::tool(art, km::ROW_ICON))
            .center_x(Length::Fixed(TILE))
            .center_y(Length::Fixed(TILE))
            .style(super::well_style)
            .into()
    };
    let mut pictures = iced::widget::row![tile(&draft.small)]
        .spacing(6)
        .align_y(iced::Center);
    if draft.two_pictures() {
        pictures = pictures.push(tile(&draft.large));
    }
    let name = super::tools::shown_image(draft);
    rows.push((
        crate::tr!("cui", "prop-image"),
        iced::widget::row![
            pictures,
            iced::widget::text(name)
                .size(ui_text::UI)
                .color(pl::MUTED())
                .width(Length::Fill),
            look::button(crate::tr!("cui", "image-choose"), msg(Msg::ToolImage)),
        ]
        .spacing(10)
        .align_y(iced::Center)
        .into(),
    ));
    look::form_surface(rows)
}

/// A question with two ways on, `yes` (`Some(true)`) and `no`
/// (`Some(false)`), and Cancel back to the window (`None`).
fn ask_dialog<'a>(
    heading: String,
    text: String,
    yes: String,
    no: String,
    answer: fn(Option<bool>) -> Msg,
) -> Element<'a, Message> {
    let back = msg(answer(None));
    popover(
        heading,
        back.clone(),
        kit::form::rows(vec![kit::form::note(text, false)]),
        Some(look::footer(vec![
            look::btn(yes, msg(answer(Some(true)))),
            look::btn(no, msg(answer(Some(false)))),
            look::btn(crate::tr!("cui", "cancel"), back),
        ])),
    )
}

/// A question to delete a toolbox or a tool: Delete or Cancel.
fn confirm_dialog<'a>(heading: String, text: String) -> Element<'a, Message> {
    let back = msg(Msg::DeleteAnswer(false));
    popover(
        heading,
        back.clone(),
        kit::form::rows(vec![kit::form::note(text, false)]),
        Some(look::footer(vec![
            look::btn(crate::tr!("cui", "delete"), msg(Msg::DeleteAnswer(true))),
            look::btn(crate::tr!("cui", "cancel"), back),
        ])),
    )
}

/// "Select Ribbon Tab": every tab a workspace can list; OK adds the
/// picked one.
fn pick_tab_dialog<'a>(ctx: &Ctx<'a>, picked: Option<&str>) -> Element<'a, Message> {
    use super::workspaces::{all_tabs, WsEdit};
    let back = msg(Msg::Dialog(None));
    let list: Vec<Element<'a, Message>> = all_tabs(ctx)
        .into_iter()
        .map(|(id, title)| {
            let on = picked.is_some_and(|p| p.eq_ignore_ascii_case(&id));
            kit::tree_row(title)
                .selected(on)
                .active(true)
                .on_press(msg(Msg::Ws(WsEdit::PickTab(id))))
                .view()
        })
        .collect();
    popover(
        crate::tr!("cui", "ws-select-tab"),
        back,
        kit::form::rows(vec![iced::widget::scrollable(iced::widget::column(list))
            .direction(iced::widget::scrollable::Direction::Vertical(pl::side_bar()))
            .style(pl::scroll_style)
            .height(Length::Fixed(km::FORM_PICK_LIST_H))
            .into()]),
        Some(ok_cancel(picked.is_some())),
    )
}

/// "Add panel…": every panel by its title, in a box with the search as
/// its top row, as in Add tool; a double-click takes one.
fn pick_panel_dialog<'a>(ctx: &Ctx<'a>, picked: Option<&str>) -> Element<'a, Message> {
    use super::ribbon::RibbonEdit;
    let needle = ctx.state.dialog_search.trim().to_lowercase();
    let mut panels: Vec<(String, String)> = ctx
        .cui
        .ribbon_panels
        .iter()
        .map(|p| {
            let title = crate::ui::toolbars::button::title(p.tree_title());
            (title, p.alias.clone())
        })
        .filter(|(title, _)| needle.is_empty() || title.to_lowercase().contains(&needle))
        .collect();
    panels.sort_by_key(|(title, _)| title.to_lowercase());
    let rows: Vec<Element<'a, Message>> = panels
        .into_iter()
        .map(|(title, alias)| {
            let on = picked.is_some_and(|p| p.eq_ignore_ascii_case(&alias));
            kit::tree_row(title)
                .selected(on)
                .active(true)
                .on_press(msg(Msg::Ribbon(RibbonEdit::PanelPicked(alias))))
                .on_double_click(msg(Msg::DialogOk))
                .view()
        })
        .collect();
    let list = look::search_list(
        &ctx.state.dialog_search,
        |s| msg(Msg::DialogSearch(s)),
        iced::widget::scrollable(iced::widget::column(rows)),
    )
    .height(Length::Fixed(PICK_H));
    popover(
        crate::tr!("cui", "pick-panel"),
        msg(Msg::Dialog(None)),
        list,
        Some(ok_cancel(picked.is_some())),
    )
}

/// Delete the workspace at switch-list entry `index`? Its default role is
/// named.
fn confirm_workspace_dialog<'a>(ctx: &Ctx<'a>, index: usize) -> Element<'a, Message> {
    use super::workspaces::WsEdit;
    let back = msg(Msg::Ws(WsEdit::DeleteAnswer(false)));
    let name = super::workspaces::entry_workspace(ctx.cui, index).unwrap_or_default();
    let mut rows = vec![kit::form::note(
        crate::tr!(
            "cui",
            "ws-confirm-delete",
            name = crate::ui::cui::workspace_title(&name)
        ),
        false,
    )];
    if ctx.cui.workspace(&name).is_some_and(|w| w.default) {
        rows.push(kit::form::note(
            crate::tr!("cui", "ws-confirm-default"),
            true,
        ));
    }
    popover(
        crate::tr!("cui", "ws-delete"),
        back.clone(),
        kit::form::rows(rows),
        Some(look::footer(vec![
            look::btn(
                crate::tr!("cui", "delete"),
                msg(Msg::Ws(WsEdit::DeleteAnswer(true))),
            ),
            look::btn(crate::tr!("cui", "cancel"), back),
        ])),
    )
}

fn popover<'a>(
    title: String,
    on_close: Message,
    body: impl Into<Element<'a, Message>>,
    footer: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    look::popover(title, on_close, body, footer, km::FORM_W)
}
