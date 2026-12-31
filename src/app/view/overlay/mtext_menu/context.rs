//! The editor's right-click menu and the tag under text AutoStack or an
//! automatic list just changed. Submenus open beside the menu.
use super::*;
use crate::app::mtext_editor::context_menu::{ContextGroup as G, SmartTag};
use crate::ui::messages::MTextMsg;
use crate::ui::kit::menu as K;

macro_rules! m {
    ($id:literal) => {
        crate::tr!("text-editor-menu", $id)
    };
}

const BOLT: &[u8] = include_bytes!("../../../../../assets/icons/ui/bolt.svg");

fn run(command: &str) -> Message {
    Message::MText(MTextMsg::ContextRun(command.to_string()))
}

/// A row: its mark, label and shortcut hint; greyed when `command` is None.
fn line(
    mark: impl Into<Mark>,
    name: String,
    hint: &str,
    command: Option<&str>,
    indent: bool,
) -> Element<'static, Message> {
    button(
        row![
            Space::new().width(if indent { km::MENU_CHECK_W } else { 0.0 }),
            mark_cell(mark.into()),
            text(name)
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .width(Fill)
                .wrapping(iced::widget::text::Wrapping::None),
            text(hint.to_string())
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .style(|theme: &Theme| text::Style {
                    color: Some(dim(theme)),
                }),
        ]
        .align_y(iced::Alignment::Center)
        .height(Fill),
    )
    .on_press_maybe(command.map(run))
    .padding(iced::Padding::ZERO.right(km::MENU_PAD_X))
    .width(Fill)
    .height(ROW_H)
    .style(item_style)
    .into()
}

fn separator() -> K::Item {
    K::Item::Separator
}

/// A row running `command` (greyed when None), with its key at the end.
fn act(name: String, hint: &str, command: Option<&str>) -> K::Item {
    let item = K::Item::new(name, run(command.unwrap_or_default())).enabled(command.is_some());
    if hint.is_empty() {
        item
    } else {
        item.shortcut(hint)
    }
}

/// A toggle row: checked when `on`.
fn toggle(on: bool, name: String, command: Option<&str>) -> K::Item {
    act(name, "", command).mark(K::Mark::Check(on))
}

/// A submenu row: its items open beside the menu while it is the open one.
fn group(open: Option<G>, enabled: bool, name: String, group: G, items: Vec<K::Item>) -> K::Item {
    K::Item::submenu(name, Message::MText(MTextMsg::ContextGroup(Some(group))), items)
        .open(open == Some(group))
        .enabled(enabled)
}

/// The misspelled word's corrections, then what else to do with it.
fn push_suggestions(items: &mut Vec<K::Item>, open: Option<G>, suggestions: &[String]) {
    if suggestions.is_empty() {
        items.push(act(m!("no-suggestions"), "", None));
    }
    for word in suggestions.iter().take(3) {
        items.push(act(word.clone(), "", Some(&format!("_MTED SPELLREPLACE {word}"))));
    }
    if suggestions.len() > 3 {
        let more = suggestions
            .iter()
            .skip(3)
            .take(10)
            .map(|w| act(w.clone(), "", Some(&format!("_MTED SPELLREPLACE {w}"))))
            .collect();
        items.push(group(open, true, m!("more-suggestions"), G::Suggestions, more));
    }
    items.extend([
        separator(),
        act(m!("add-to-dictionary"), "", Some("_MTED SPELLADD")),
        act(m!("ignore-all"), "", Some("_MTED SPELLIGNORE")),
        separator(),
    ]);
}

/// The Symbol submenu.
fn symbol_rows() -> Vec<K::Item> {
    let mut symbol_rows: Vec<K::Item> = symbols()
        .into_iter()
        .map(|(symbol, name)| {
            let command = format!(
                "_MTED SYMBOL \\U+{:04X}",
                symbol.chars().next().unwrap_or(' ') as u32
            );
            act(format!("{symbol}  {name}"), "", Some(&command))
        })
        .collect();
    symbol_rows.push(separator());
    symbol_rows.push(act(m!("other-symbol"), "", Some("_MTED CHARMAP")));
    symbol_rows
}

/// The Columns submenu.
fn column_rows() -> Vec<K::Item> {
    let mut column_rows = vec![
        act(m!("no-columns"), "", Some("_MTED COLUMNS NONE")),
        act(m!("dynamic-auto"), "", Some("_MTED COLUMNS DYNAMIC AUTO")),
        act(m!("dynamic-manual"), "", Some("_MTED COLUMNS DYNAMIC MANUAL")),
    ];
    for n in 2..=6 {
        column_rows.push(act(
            format!("{}: {n}", m!("static-columns")),
            "",
            Some(&format!("_MTED COLUMNS STATIC {n}")),
        ));
    }
    column_rows.extend([
        separator(),
        act(m!("insert-column-break"), "Alt+Enter", Some("_MTED COLUMNBREAK")),
        act(m!("column-settings"), "", Some("_MTED COLUMNSETTINGS")),
    ]);
    column_rows
}

/// The Bullets and Lists submenu; `kind` is the list the text is in.
fn list_rows(kind: Option<ListKind>) -> Vec<K::Item> {
    let p = crate::app::mtext_prefs::prefs();
    let lists = p.allow_lists;
    let list_item = |on: bool, key: String, arg: &str| {
        toggle(on, key, lists.then(|| format!("_MTED LIST {arg}")).as_deref())
    };
    vec![
        list_item(kind.is_none(), m!("list-off"), "OFF"),
        list_item(kind == Some(ListKind::LowerLetter), m!("list-lowercase"), "LOWER"),
        list_item(kind == Some(ListKind::UpperLetter), m!("list-uppercase"), "UPPER"),
        list_item(kind == Some(ListKind::Number), m!("list-numbered"), "NUMBER"),
        list_item(kind == Some(ListKind::Bullet), m!("list-bulleted"), "BULLET"),
        separator(),
        list_item(false, m!("list-start"), "START"),
        list_item(false, m!("list-continue"), "CONTINUE"),
        separator(),
        toggle(
            p.allow_auto_lists,
            m!("allow-auto-lists"),
            lists.then_some("_MTED LIST AUTO"),
        ),
        toggle(lists, m!("allow-lists"), Some("_MTED LIST ALLOW")),
    ]
}

/// The Editor Settings submenu.
fn settings_rows(ruler: bool, toolbar: bool) -> Vec<K::Item> {
    let p = crate::app::mtext_prefs::prefs();
    vec![
        toggle(p.wysiwyg, m!("wysiwyg"), Some("_MTED WYSIWYG")),
        toggle(toolbar, m!("show-toolbar"), Some("_MTED TOOLBAR")),
        // The toolbar's options row always shows with it: checked, greyed.
        toggle(true, m!("show-options"), None),
        toggle(ruler, m!("show-ruler"), Some("_MTED RULER")),
        toggle(p.show_background, m!("show-background"), Some("_MTED BACKGROUND")),
        separator(),
        toggle(p.spell_check, m!("check-spelling"), Some("_MTED SPELL")),
        act(m!("spelling-settings"), "", Some("_MTED SPELLSETTINGS")),
        act(m!("dictionaries"), "", Some("_MTED DICTIONARIES")),
        separator(),
        act(m!("highlight-color"), "", Some("_MTED HIGHLIGHT")),
    ]
}

/// The right-click menu, when open. Its submenus open beside it, as the
/// app's other menus do (#5070).
pub(in crate::app::view::overlay) fn context_menu(
    ed: &MTextEditorState,
    toolbar: bool,
) -> Option<(iced::Point, Element<'static, Message>)> {
    let menu = ed.context_menu.as_ref()?;
    let open = menu.open;
    let has_selection = ed.sel.is_some_and(|(a, b)| a != b);
    let mut items = vec![K::Item::Heading(m!("title"))];
    if menu.word.is_some() {
        push_suggestions(&mut items, open, &menu.suggestions);
    }
    items.extend([
        act(m!("select-all"), "Ctrl+A", Some("_MTED SELECTALL")),
        act(m!("cut"), "Ctrl+X", has_selection.then_some("_MTED CUT")),
        act(m!("copy"), "Ctrl+C", has_selection.then_some("_MTED COPY")),
        act(m!("paste"), "Ctrl+V", Some("_MTED PASTE")),
        group(
            open,
            true,
            m!("paste-special"),
            G::PasteSpecial,
            vec![
                act(m!("paste-no-character"), "", Some("_MTED PASTE NOCHAR")),
                act(m!("paste-no-paragraph"), "", Some("_MTED PASTE NOPARA")),
                act(m!("paste-plain"), "", Some("_MTED PASTE PLAIN")),
            ],
        ),
        separator(),
        act(m!("insert-field"), "Ctrl+F", Some("_MTED FIELD")),
        group(open, true, m!("symbol"), G::Symbol, symbol_rows()),
        act(m!("import-text"), "", Some("_MTED IMPORT")),
        separator(),
        group(
            open,
            true,
            m!("paragraph-alignment"),
            G::Alignment,
            [
                (m!("align-left"), "LEFT"),
                (m!("align-center"), "CENTER"),
                (m!("align-right"), "RIGHT"),
                (m!("align-justify"), "JUSTIFY"),
                (m!("align-distribute"), "DISTRIBUTE"),
            ]
            .into_iter()
            .map(|(name, arg)| act(name, "", Some(&format!("_MTED ALIGN {arg}"))))
            .collect(),
        ),
        act(m!("paragraph"), "", Some("_MTED PARAGRAPH")),
        group(
            open,
            true,
            m!("bullets-and-lists"),
            G::Lists,
            list_rows(ed.list_kind()),
        ),
        separator(),
        group(open, true, m!("columns"), G::Columns, column_rows()),
        separator(),
        act(m!("find-and-replace"), "Ctrl+R", Some("_MTED FIND")),
        group(
            open,
            true,
            m!("change-case"),
            G::Case,
            vec![
                act(m!("uppercase"), "Ctrl+Shift+U", has_selection.then_some("_MTED CASE UPPER")),
                act(m!("lowercase"), "Ctrl+Shift+L", has_selection.then_some("_MTED CASE LOWER")),
            ],
        ),
        toggle(ed.auto_caps, m!("all-caps"), Some("_MTED AUTOCAPS")),
        group(
            open,
            true,
            m!("character-set"),
            G::Charset,
            crate::ui::window::mtext_tool_dialogs::CHARSETS
                .iter()
                .map(|(code, name)| {
                    act(crate::t!(*name).into_owned(), "", Some(&format!("_MTED CHARSET {code}")))
                })
                .collect(),
        ),
        separator(),
        act(m!("combine-paragraphs"), "", has_selection.then_some("_MTED COMBINE")),
        group(
            open,
            has_selection,
            m!("remove-formatting"),
            G::RemoveFormatting,
            vec![
                act(m!("remove-character"), "Ctrl+Space", Some("_MTED CLEAR")),
                act(m!("remove-paragraph"), "", Some("_MTED CLEAR PARA")),
                act(m!("remove-all"), "", Some("_MTED CLEAR ALL")),
            ],
        ),
        act(m!("background-mask"), "", Some("_MTED MASK")),
        separator(),
        group(
            open,
            true,
            m!("editor-settings"),
            G::Settings,
            settings_rows(ed.ruler, toolbar),
        ),
        act(m!("help"), "F1", Some("_MTED HELP")),
        separator(),
        act(m!("cancel"), "", Some("_MTED CANCEL")),
    ]);
    let body = K::with_submenus(items, Message::MText(MTextMsg::ContextGroup(None)));
    // Taller than the drawing area, the menu scrolls rather than run off it.
    Some((menu.at, iced::widget::scrollable(body).into()))
}

/// The tag's button under the text, with its menu while open; `place`
/// turns a point of the text's own frame into the canvas.
pub(in crate::app::view::overlay) fn smart_tag(
    ed: &MTextEditorState,
    place: impl Fn(f32, f32) -> iced::Point,
) -> Option<(iced::Point, Element<'static, Message>)> {
    let tag = ed.smart_tag?;
    let at = match tag {
        SmartTag::Stack(at) | SmartTag::List(at) => at,
    };
    // The character, not the zero-width caret slot of its line's start.
    let glyph = ed
        .glyph_boxes
        .iter()
        .filter(|b| b.vis == at)
        .max_by(|a, b| (a.xmax - a.xmin).total_cmp(&(b.xmax - b.xmin)))?;
    // Under a stack; left of a list marker, level with its line.
    let anchor = match tag {
        SmartTag::Stack(_) => place(glyph.local[0], glyph.local[1]),
        SmartTag::List(_) => {
            let p = place(glyph.local[0], glyph.local[3]);
            iced::Point::new(p.x - 24.0, p.y)
        }
    };
    let base = button(crate::ui::icons::semantic(BOLT, 14.0))
        .on_press(Message::MText(MTextMsg::SmartTag(!ed.smart_tag_open)))
        .padding(3)
        .style(trigger_style(ed.smart_tag_open));
    let panel = ed.smart_tag_open.then(|| match tag {
        SmartTag::Stack(_) => {
            let kind = ed.stack_kind_at(at);
            Panel::new(m!("stack-tag"), 220.0)
                .push(line(
                    check(kind == Some(StackingType::Diagonal)),
                    m!("diagonal"),
                    "",
                    Some("_MTED STACKTAG DIAGONAL"),
                    false,
                ))
                .push(line(
                    check(kind == Some(StackingType::Horizontal)),
                    m!("horizontal"),
                    "",
                    Some("_MTED STACKTAG HORIZONTAL"),
                    false,
                ))
                .separator()
                .push(line("", m!("unstack"), "", Some("_MTED STACKTAG UNSTACK"), false))
                .push(line("", m!("stack-properties"), "", Some("_MTED STACKTAG PROPERTIES"), false))
                .build()
        }
        SmartTag::List(_) => {
            let mut panel = Panel::new(m!("list-tag"), 260.0)
                .push(line("", m!("list-start"), "", Some("_MTED LISTTAG START"), false))
                .push(line("", m!("list-continue"), "", Some("_MTED LISTTAG CONTINUE"), false));
            panel = if ed.list_tag_removed() {
                panel.push(line("", m!("redo-list"), "", Some("_MTED LISTTAG REDO"), false))
            } else {
                panel.push(line("", m!("remove-list"), "", Some("_MTED LISTTAG REMOVE"), false))
            };
            panel
                .push(line("", m!("stop-auto-lists"), "", Some("_MTED LISTTAG STOP"), false))
                .build()
        }
    });
    Some((
        iced::Point::new(anchor.x, anchor.y + 2.0),
        popup::anchored(base, panel, Message::MText(MTextMsg::SmartTag(false))),
    ))
}
