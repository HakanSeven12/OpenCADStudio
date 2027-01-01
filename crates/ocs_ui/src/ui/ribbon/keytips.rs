//! Key tips: a lone Alt shows a code on every ribbon tab and quick-access
//! button; typing a tab's code opens it and shows the codes of its buttons.
//! A button runs, a dropdown or slide-out opens and shows the codes of its
//! items, and Esc goes back one level. The codes come from the reference
//! ribbon; buttons it has no counterpart for get none.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

use iced::advanced::layout::{self, Layout};
use iced::advanced::text::{self as advanced_text, Paragraph as _, Renderer as _};
use iced::advanced::widget::{self, Widget};
use iced::advanced::{mouse, overlay, renderer, Renderer as _};
use iced::keyboard::{self, key::Named, Key};
use iced::{
    Background, Border, Color, Element, Length, Pixels, Point, Rectangle, Renderer, Shadow, Size,
    Theme, Vector,
};

use super::{draw_panel, extras, Ribbon};
use crate::modules::{RibbonItem, ToolDef};
use crate::ui::message::Message;
use crate::ui::messages::HistoryMsg;
use crate::ui::messages::PanelsMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::window::xref_manager::XrefMsg;
use crate::ui::wrap_bar::{fresh_bounds, PosReport};

/// Key tip input, from the keyboard listener or automation.
#[derive(Debug, Clone)]
pub enum KeyTipInput {
    /// Alt was pressed and released on its own.
    AltTap,
    /// Show the tab level; `refocus` returns the focus to the command line
    /// when the tips close.
    Open {
        refocus: bool,
    },
    /// One typed character (upper case).
    Char(String),
    /// Settle a code that also starts a longer one.
    Enter,
    Escape,
    Hide,
}

/// What a typed code leads to.
pub enum KeyTipStep {
    /// Nothing matched; the key is ignored.
    Ignore,
    /// A partial code, or a tab that is now open.
    Stay,
    /// A dropdown, slide-out or collapsed panel opens; the tips stay.
    Open(Message),
    /// A command runs and the tips close.
    Run(Message),
}

#[derive(Clone)]
enum Action {
    Tab(usize),
    Open(Message),
    Run(Message),
}

/// One code shown on one widget.
pub struct Tip {
    /// The id the widget reports its bounds under.
    pub anchor: String,
    /// The table key: tool id, dropdown id, group title or command.
    pub target: std::borrow::Cow<'static, str>,
    pub code: Option<String>,
    action: Action,
}

impl Tip {
    /// A code that runs `message`.
    pub(super) fn run(anchor: String, target: String, code: String, message: Message) -> Tip {
        Tip {
            anchor,
            target: target.into(),
            code: Some(code),
            action: Action::Run(message),
        }
    }

    /// A code that opens a list or a panel with `message`.
    pub(super) fn open(anchor: String, target: String, code: String, message: Message) -> Tip {
        Tip {
            anchor,
            target: target.into(),
            code: Some(code),
            action: Action::Open(message),
        }
    }
}

/// Open key tips.
pub(super) struct State {
    /// Showing the tab codes rather than the open tab's buttons.
    top: bool,
    /// Codes of the levels entered so far.
    path: Vec<String>,
    /// The start of a longer code.
    typed: String,
    /// The command line had the focus when the tips opened.
    refocus: bool,
    /// The ribbon is open: its tabs and the Quick Access Toolbar get codes.
    ribbon: bool,
    /// The menu bar shows: its menus get codes beside the tabs'.
    menus: bool,
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Alt is down and nothing else was pressed since.
static ALT_ALONE: AtomicBool = AtomicBool::new(false);
/// Timestamp (ms) when a lone Alt was pressed down.
static ALT_PRESSED_AT_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Timestamp (ms) of the last window focus gain or loss.
static LAST_FOCUS_CHANGE_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Timestamp (ms) of the last command, pick, or automation operation completion.
static LAST_COMMAND_FINISH_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

thread_local! {
    /// Anchors that carried a code in the last drawn frame.
    static SHOWN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Label and panel-title widgets a code must not cover.
    static OBSTACLES: RefCell<rustc_hash::FxHashSet<String>> =
        RefCell::new(rustc_hash::FxHashSet::default());
}

/// Id of the whole ribbon (tab row and tools), for the hint bar.
const RIBBON_AREA: &str = "KEYTIP_RIBBON_AREA";
/// The xref fading switch in the Reference slide-out.
pub(super) const XREF_FADE: &str = "XREF_FADE";
/// The Text panel's text height box.
pub(super) const TEXT_HEIGHT: &str = "TEXT_HEIGHT";
const COLLAPSED_PREFIX: &str = "panel:";

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// Starts the anchor of a menu title.
const MENU_PREFIX: &str = "menu:";

/// The anchor of the menu bar's `index`th menu title.
pub fn menu_anchor(index: usize) -> String {
    format!("{MENU_PREFIX}{index}")
}

/// Record the bounds of the menu bar's `index`th title while key tips show.
pub fn menu_title_anchor<'a>(
    index: usize,
    el: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    anchor_with(|| menu_anchor(index), el)
}

/// Record `el`'s bounds under `id` while key tips show.
pub(super) fn anchor<'a>(
    id: &'static str,
    el: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    if active() {
        PosReport::new(id, el).into()
    } else {
        el.into()
    }
}

/// `anchor` under an id built only while key tips show.
pub(super) fn anchor_with<'a>(
    id: impl FnOnce() -> String,
    el: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    if active() {
        PosReport::owned(id(), el).into()
    } else {
        el.into()
    }
}

/// Record the bounds of a label or panel title under `id` while key tips
/// show, so no code is drawn over it.
pub(super) fn label_anchor<'a>(
    id: impl FnOnce() -> String,
    el: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    if !active() {
        return el.into();
    }
    let id = id();
    OBSTACLES.with(|ids| {
        ids.borrow_mut().insert(id.clone());
    });
    PosReport::owned(id, el).into()
}

/// Id of the label (or panel title) of the widget with anchor `anchor`.
pub(super) fn label_id(anchor: &str) -> String {
    format!("label:{anchor}")
}

/// Anchor id of item `cmd` in dropdown or slide-out `dropdown`.
pub(super) fn item_anchor(dropdown: &str, cmd: &str) -> String {
    format!("{dropdown}/{cmd}")
}

/// Anchor id of a quick-access button (its command can also be a tool's).
pub(super) fn quick_access_anchor(id: &str) -> String {
    if id == super::widgets::UNDO_HISTORY_ID || id == super::widgets::REDO_HISTORY_ID {
        id.to_string()
    } else {
        format!("qa:{id}")
    }
}

/// Anchor id of a collapsed panel's button.
pub(super) fn collapsed_anchor(title: &str) -> String {
    format!("{COLLAPSED_PREFIX}{title}")
}

/// Keyboard listener hook for a key press. `Some` while key tips own the
/// keyboard (the inner value is the message to send, if any).
pub fn key_pressed(
    key: &Key,
    modifiers: keyboard::Modifiers,
    repeat: bool,
) -> Option<Option<Message>> {
    let alt = matches!(key, Key::Named(Named::Alt));
    if !repeat {
        let is_lone_alt = alt && !modifiers.control() && !modifiers.shift() && !modifiers.logo();
        ALT_ALONE.store(is_lone_alt, Ordering::Relaxed);
        if is_lone_alt {
            let now_ms = now_ms();
            ALT_PRESSED_AT_MS.store(now_ms, Ordering::Relaxed);
        } else {
            ALT_PRESSED_AT_MS.store(0, Ordering::Relaxed);
        }
    }
    if !active() {
        return None;
    }
    Some(match key {
        Key::Named(Named::Escape) => Some(Message::Ribbon(RibbonMsg::KeyTip(KeyTipInput::Escape))),
        Key::Named(Named::Enter) => Some(Message::Ribbon(RibbonMsg::KeyTip(KeyTipInput::Enter))),
        Key::Character(value) if !modifiers.control() && !modifiers.alt() => value
            .chars()
            .next()
            .filter(|ch| ch.is_alphanumeric())
            // A dotted capital I (Turkish layouts) types the code letter I.
            .map(|ch| if ch == 'İ' { 'I' } else { ch })
            .map(|ch| {
                Message::Ribbon(RibbonMsg::KeyTip(KeyTipInput::Char(
                    ch.to_uppercase().collect(),
                )))
            }),
        _ => None,
    })
}

/// Keyboard listener hook for a key release: a lone Alt toggles the tips.
pub fn key_released(key: &Key) -> Option<Message> {
    if matches!(key, Key::Named(Named::Alt)) && ALT_ALONE.swap(false, Ordering::Relaxed) {
        let pressed_at = ALT_PRESSED_AT_MS.swap(0, Ordering::Relaxed);
        let now_ms = now_ms();
        let last_focus = LAST_FOCUS_CHANGE_MS.load(Ordering::Relaxed);
        let last_cmd = LAST_COMMAND_FINISH_MS.load(Ordering::Relaxed);
        // Suppress Alt if focus changed or a command/debugging step finished within the last 1.2s.
        // Synthetic events, Alt-Tab window switching, and completion tails must never trigger keytips.
        if now_ms.saturating_sub(last_focus) < 1200 || now_ms.saturating_sub(last_cmd) < 1200 {
            return None;
        }
        // Key tips only open on an intentional, quick tap of lone Alt (<= 500ms).
        if pressed_at > 0 && now_ms.saturating_sub(pressed_at) <= 500 {
            return Some(Message::Ribbon(RibbonMsg::KeyTip(KeyTipInput::AltTap)));
        }
    }
    None
}

/// Milliseconds since the first call. `iced::time::Instant` also runs in the
/// browser, where `std::time::SystemTime::now` panics.
fn now_ms() -> u64 {
    static START: std::sync::OnceLock<iced::time::Instant> = std::sync::OnceLock::new();
    // Starts at 1 so that 0 keeps meaning "not set" for the timestamps.
    START
        .get_or_init(iced::time::Instant::now)
        .elapsed()
        .as_millis() as u64
        + 1
}

/// Clear any pending lone-Alt state.
pub fn clear_alt_alone() {
    ALT_ALONE.store(false, Ordering::Relaxed);
    ALT_PRESSED_AT_MS.store(0, Ordering::Relaxed);
}

/// Note that window focus changed (gained or lost), suppressing any Alt release artifacts.
pub fn note_focus_changed() {
    clear_alt_alone();
    let now_ms = now_ms();
    LAST_FOCUS_CHANGE_MS.store(now_ms, Ordering::Relaxed);
}

/// Note that a command, pick session, or automation operation finished.
pub fn note_command_finished() {
    clear_alt_alone();
    let now_ms = now_ms();
    LAST_COMMAND_FINISH_MS.store(now_ms, Ordering::Relaxed);
}

/// A pointer press ends a lone Alt.
pub fn pointer_pressed() {
    clear_alt_alone();
}

/// A code made from `title` that clashes with none of `taken` (neither is
/// the start of the other): its first letter, another of its letters, its
/// first two, its first letter and a digit, or two others of its letters.
pub(super) fn made_code(title: &str, taken: &[String]) -> String {
    let letters: Vec<char> = title
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect();
    let first = letters.first().copied().unwrap_or('U');
    let mut candidates = vec![first.to_string()];
    candidates.extend(letters.iter().skip(1).map(char::to_string));
    if let Some(second) = letters.get(1) {
        candidates.push(format!("{first}{second}"));
    }
    candidates.extend((1..=9).map(|n| format!("{first}{n}")));
    for a in &letters {
        let others = letters.iter().filter(|b| *b != a);
        candidates.extend(others.map(|b| format!("{a}{b}")));
    }
    candidates.extend((1..).take(99).map(|n| format!("U{n}")));
    candidates
        .into_iter()
        .find(|code| is_free(code, taken))
        .unwrap_or_else(|| format!("{first}0"))
}

/// Whether no code in `taken` is `code`, starts it or starts with it.
fn is_free(code: &str, taken: &[String]) -> bool {
    !taken.iter().any(|t| {
        t.eq_ignore_ascii_case(code) || t.starts_with(code) || code.starts_with(t.as_str())
    })
}

/// Quick-access buttons with the number the reference toolbar gives the same
/// button (its 5 and 9, the web and mobile and workspace items, have no
/// counterpart here).
const QUICK_ACCESS: &[(&str, &str)] = &[
    ("QNEW", "1"),
    ("OPEN", "2"),
    ("SAVE", "3"),
    ("SAVEAS", "4"),
    ("PRINT", "6"),
    (super::widgets::UNDO_HISTORY_ID, "7"),
    (super::widgets::REDO_HISTORY_ID, "8"),
];

/// The code of each Quick Access item, in order: a built-in button on the
/// toolbar keeps its reference code (`QUICK_ACCESS`); every other item but
/// a separator takes the next code no other item has, from 1–9, then 01–09,
/// then 0A–0Z. They follow the order whenever it changes. An item past the
/// last code gets none.
pub(super) fn qat_codes(items: &[super::layout::QatItem]) -> Vec<Option<String>> {
    use super::layout::{QatBuiltin, QatItem};
    let reserved = |item: &QatItem| -> Option<&'static str> {
        let id = match item {
            QatItem::Command(cmd) => cmd.trim(),
            QatItem::Builtin(QatBuiltin::Undo) => super::widgets::UNDO_HISTORY_ID,
            QatItem::Builtin(QatBuiltin::Redo) => super::widgets::REDO_HISTORY_ID,
            _ => return None,
        };
        QUICK_ACCESS
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(id))
            .map(|(_, code)| *code)
    };
    let mut taken: Vec<String> = Vec::new();
    // The first item holding a reserved code keeps it; a repeat does not.
    let kept: Vec<Option<&'static str>> = items
        .iter()
        .map(|item| {
            let code = reserved(item).filter(|code| !taken.iter().any(|t| t == code))?;
            taken.push(code.to_string());
            Some(code)
        })
        .collect();
    let mut free = ('1'..='9')
        .map(|c| c.to_string())
        .chain(('1'..='9').map(|c| format!("0{c}")))
        .chain(('A'..='Z').map(|c| format!("0{c}")))
        .filter(|code| !taken.contains(code));
    items
        .iter()
        .zip(kept)
        .map(|(item, kept)| match (item, kept) {
            (QatItem::Separator, _) => None,
            (_, Some(code)) => Some(code.to_string()),
            _ => free.next(),
        })
        .collect()
}

/// The widget a control's key tip reaches, and the one its part key tip
/// reaches (see [`PanelItem::Control`](crate::ui::cui::ribbon::PanelItem)).
fn control_anchors(
    kind: crate::ui::cui::ControlKind,
) -> (Option<&'static str>, Option<&'static str>) {
    use super::widgets::{
        CENTER_LAYER_COMBO, DIM_LAYER_COMBO, LAYER_COMBO_ID, MLEADER_LAYER_COMBO, PROP_COLOR_ID,
        PROP_LINETYPE_ID, PROP_LW_ID,
    };
    use crate::ui::cui::ControlKind;
    match kind {
        ControlKind::Layer => (Some(LAYER_COMBO_ID), None),
        ControlKind::Color => (Some(PROP_COLOR_ID), None),
        ControlKind::Linetype => (Some(PROP_LINETYPE_ID), None),
        ControlKind::Lineweight => (Some(PROP_LW_ID), None),
        ControlKind::TextStyle => (Some("TEXT_STYLE_COMBO"), Some(TEXT_HEIGHT)),
        ControlKind::DimStyle => (Some("DIM_STYLE_COMBO"), Some(DIM_LAYER_COMBO)),
        ControlKind::MleaderStyle => (Some("MLEADER_STYLE_COMBO"), Some(MLEADER_LAYER_COMBO)),
        ControlKind::TableStyle => (Some("TABLE_STYLE_COMBO"), None),
        ControlKind::DimLayer => (Some(DIM_LAYER_COMBO), None),
        ControlKind::MleaderLayer => (Some(MLEADER_LAYER_COMBO), None),
        ControlKind::CenterLayer => (Some(CENTER_LAYER_COMBO), None),
        ControlKind::TextLayer => (Some(super::widgets::TEXT_LAYER_COMBO), None),
        ControlKind::XrefFade => (Some(XREF_FADE), None),
        ControlKind::TextFind => (Some(super::widgets::TEXT_FIND_ID), None),
        ControlKind::TextHeight => (Some(TEXT_HEIGHT), None),
        kind => (crate::ui::toolbars::controls::ribbon_app_list(kind), None),
    }
}

/// The scope under which a shipped tab's own code is kept.
const TAB_SCOPE: &str = "";

/// The key tips panel `panel` of tab `module` gives in the CUI file, into
/// `out` by (scope, target): the panel's under its title, a button's under
/// its id, a list's under its id and its items' under the list's id, a
/// control's under its widget's id, the launcher's under its anchor, a
/// slide-out's tools and controls under the slide-out's id. The first code
/// given for a key stays.
pub(super) fn cui_codes(
    module: &str,
    panel: &crate::ui::cui::ribbon::RibbonPanelDef,
    out: &mut super::CodeMap,
) {
    use crate::ui::cui::ribbon::{PanelItem, PanelRow};
    fn tool_id(tool: &crate::ui::cui::Tool) -> &str {
        if tool.ribbon_id.is_empty() {
            super::native::run_line(tool)
        } else {
            &tool.ribbon_id
        }
    }
    fn rows(out: &mut super::CodeMap, scope: &str, list: &[PanelRow], slide: bool) {
        for item in list.iter().flat_map(|row| &row.items) {
            match item {
                PanelItem::Button { tool, .. } => put(out, scope, tool_id(tool), &tool.keytip),
                PanelItem::Split(split) if slide => {
                    for tool in &split.tools {
                        put(out, scope, super::native::run_line(tool), &tool.keytip);
                    }
                }
                PanelItem::Split(split) => {
                    put(out, scope, &split.id, &split.keytip);
                    for tool in &split.tools {
                        put(out, &split.id, super::native::run_line(tool), &tool.keytip);
                    }
                }
                PanelItem::SubPanel(sub) => rows(out, scope, sub, slide),
                PanelItem::Control {
                    kind,
                    keytip,
                    part_keytip,
                    ..
                } => {
                    let (main, part) = control_anchors(*kind);
                    for (anchor, code) in [(main, keytip), (part, part_keytip)] {
                        if let Some(anchor) = anchor {
                            put(out, scope, anchor, code);
                        }
                    }
                }
                PanelItem::Separator | PanelItem::Spacer | PanelItem::Kept(_) => {}
            }
        }
    }
    put(out, module, &panel.title, &panel.keytip);
    put(out, module, &panel.launcher_anchor, &panel.launcher_keytip);
    rows(out, module, panel.main_rows(), false);
    if !panel.slide_id.is_empty() {
        rows(out, &panel.slide_id, panel.slideout_rows(), true);
    }
}

/// Keeps the code shipped tab `module` has in the CUI file.
pub(super) fn tab_code_into(out: &mut super::CodeMap, module: &str, keytip: &str) {
    put(out, TAB_SCOPE, module, keytip);
}

/// Keeps `code` for `target` in `scope`, unless it has one.
fn put(out: &mut super::CodeMap, scope: &str, target: &str, code: &str) {
    let code = code.trim();
    if !code.is_empty() {
        out.entry((scope.to_string(), target.to_string()))
            .or_insert_with(|| code.to_uppercase());
    }
}

impl Ribbon {
    /// The code of `target` in `scope`, as the CUI gives it.
    fn code(&self, scope: &str, target: &str) -> Option<String> {
        self.shipped_codes
            .get(&(scope.to_string(), target.to_string()))
            .cloned()
    }

    /// The code of shipped tab `module`, as the CUI gives it.
    fn tab_code(&self, module: &str) -> Option<String> {
        self.shipped_codes
            .get(&(TAB_SCOPE.to_string(), module.to_string()))
            .cloned()
    }

    fn tool_tip(&self, scope: &str, tool: &ToolDef) -> Tip {
        Tip {
            anchor: tool.id.to_string(),
            target: tool.id.into(),
            code: self.code(scope, tool.id),
            action: Action::Run(Message::Ribbon(RibbonMsg::ToolClick {
                tool_id: tool.id.to_string(),
                event: tool.event.clone(),
            })),
        }
    }

    fn dropdown_tip(&self, scope: &str, id: &'static str) -> Tip {
        Tip {
            anchor: id.to_string(),
            target: id.into(),
            code: self.code(scope, id),
            action: Action::Open(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
                id.to_string(),
            ))),
        }
    }

    pub fn keytips_active(&self) -> bool {
        self.keytips.is_some()
    }

    pub fn show_keytips(&mut self, refocus: bool) {
        self.show_keytips_on(refocus, true, false);
    }

    /// Key tips on the ribbon (when `ribbon`) and the menu bar's menus
    /// (when `menus`).
    pub fn show_keytips_on(&mut self, refocus: bool, ribbon: bool, menus: bool) {
        self.close_dropdown();
        self.collapsed_open = None;
        self.keytips = Some(State {
            top: true,
            path: Vec::new(),
            typed: String::new(),
            refocus,
            ribbon,
            menus,
        });
        ACTIVE.store(true, Ordering::Relaxed);
        // Bounds reported before now belong to an earlier frame.
        crate::ui::wrap_bar::end_frame();
    }

    /// Close the tips; true when the command line should get the focus back.
    pub fn hide_keytips(&mut self) -> bool {
        ACTIVE.store(false, Ordering::Relaxed);
        self.keytips.take().is_some_and(|state| state.refocus)
    }

    /// Esc: drop a partial code, close the open dropdown or flyout, or go
    /// back to the tab codes. False when the tips should close.
    pub fn keytip_escape(&mut self) -> bool {
        let dropdown_open = self.open_dropdown.is_some();
        let flyout_open = self.collapsed_open.is_some();
        let Some(state) = self.keytips.as_mut() else {
            return false;
        };
        if !state.typed.is_empty() {
            state.typed.clear();
            return true;
        }
        if state.top {
            return false;
        }
        state.path.pop();
        if dropdown_open {
            // A submenu goes back to its slide-out.
            if !self.escape_extension() {
                self.close_dropdown();
            }
        } else if flyout_open {
            self.collapsed_open = None;
        } else {
            state.top = true;
            state.path.clear();
        }
        true
    }

    /// One typed character; `None` confirms a code that is also the start of
    /// a longer one (Enter).
    pub fn keytip_type(&mut self, ch: Option<&str>) -> KeyTipStep {
        let tips = self.keytip_list();
        let Some(state) = self.keytips.as_mut() else {
            return KeyTipStep::Ignore;
        };
        let codes = || tips.iter().filter_map(|tip| tip.code.as_deref());
        // Two buttons with one code: the first on the ribbon runs.
        let exact = |typed: &str| tips.iter().find(|tip| tip.code.as_deref() == Some(typed));
        let longer =
            |typed: &str| codes().any(|code| code.len() > typed.len() && code.starts_with(typed));
        let typed = ch.map(|ch| format!("{}{ch}", state.typed));
        let chosen = match typed {
            Some(typed) if codes().any(|code| code.starts_with(&typed)) => {
                if longer(&typed) || exact(&typed).is_none() {
                    state.typed = typed;
                    return KeyTipStep::Stay;
                }
                typed
            }
            // A key that extends no code (or Enter) settles a code that is
            // also the start of a longer one ("3" beside "3D").
            _ if exact(&state.typed).is_some() => std::mem::take(&mut state.typed),
            _ => return KeyTipStep::Ignore,
        };
        let Some(tip) = exact(&chosen) else {
            return KeyTipStep::Ignore;
        };
        state.typed.clear();
        state.path.push(chosen);
        match tip.action.clone() {
            Action::Tab(index) => {
                state.top = false;
                self.keytip_tab(index);
                KeyTipStep::Stay
            }
            Action::Open(message) => KeyTipStep::Open(message),
            Action::Run(message) => KeyTipStep::Run(message),
        }
    }

    /// The codes of the current level, with the widgets they sit on.
    pub fn keytip_list(&self) -> Vec<Tip> {
        let Some(state) = &self.keytips else {
            return Vec::new();
        };
        if state.top {
            let mut tips = if state.ribbon {
                self.tab_tips()
            } else {
                Vec::new()
            };
            if state.menus {
                let menus = self.menu_tips(&tips);
                tips.extend(menus);
            }
            return tips;
        }
        if let Some(open) = self.open_dropdown.as_deref() {
            return self.item_tips(self.active, open);
        }
        self.module_tips(self.active)
    }

    /// The menu bar's menus: each its marked letter, or where a tab or a
    /// Quick Access item already has that code (or one starting with it),
    /// that letter with another of its title, else another free code.
    fn menu_tips(&self, others: &[Tip]) -> Vec<Tip> {
        let mut taken: Vec<String> = others.iter().filter_map(|t| t.code.clone()).collect();
        let mut tips = Vec::new();
        for (index, menu) in self.menu_set.menus().iter().enumerate() {
            let shown = crate::ui::menu_bar::shown_title(&menu.title).to_uppercase();
            let letters: Vec<char> = shown.chars().filter(|c| c.is_alphanumeric()).collect();
            let Some(first) = crate::ui::menu_bar::access_letter(&menu.title, &shown)
                .or_else(|| letters.first().copied())
            else {
                continue;
            };
            let mut candidates = vec![first.to_string()];
            candidates.extend(
                letters
                    .iter()
                    .filter(|c| **c != first)
                    .map(|c| format!("{first}{c}")),
            );
            // Then its other letters, alone or two together: a letter that
            // is not in the title cannot be underlined.
            candidates.extend(letters.iter().skip(1).map(char::to_string));
            for (at, a) in letters.iter().enumerate() {
                candidates.extend(letters[at + 1..].iter().map(|b| format!("{a}{b}")));
            }
            let code = candidates
                .into_iter()
                .find(|c| is_free(c, &taken))
                .unwrap_or_else(|| made_code(&shown, &taken));
            taken.push(code.clone());
            tips.push(Tip {
                anchor: menu_anchor(index),
                target: menu.alias.clone().into(),
                code: Some(code),
                action: Action::Run(Message::Ribbon(RibbonMsg::OpenMenuBarMenu(index))),
            });
        }
        tips
    }

    fn tab_tips(&self) -> Vec<Tip> {
        let tabs = self.modules.iter().enumerate().filter(|(index, module)| {
            !self.contextual_off(module.id()) && !self.tab_hidden(*index)
        });
        let mut tips: Vec<Tip> = tabs
            .map(|(index, module)| Tip {
                anchor: format!("tab:{}", module.id()),
                target: module.id().into(),
                code: self
                    .tab_code(module.id())
                    .or_else(|| self.user_tab_keytip(module.id())),
                action: Action::Tab(index),
            })
            .collect();
        // Tabs without a KeyTip of their own (the user's, a partial
        // file's) get one made from their title.
        let mut taken: Vec<String> = Vec::new();
        for tip in &mut tips {
            // Two Home tabs: the second gets another code.
            match &tip.code {
                Some(code) if taken.contains(code) => tip.code = None,
                Some(code) => taken.push(code.clone()),
                None => {}
            }
        }
        for (tip, (_, module)) in
            tips.iter_mut()
                .zip(self.modules.iter().enumerate().filter(|(index, module)| {
                    !self.contextual_off(module.id())
                        && !self.tab_hidden(*index)
                }))
        {
            if tip.code.is_none() {
                let code = made_code(&crate::t!(module.title()), &taken);
                taken.push(code.clone());
                tip.code = Some(code);
            }
        }
        tips.extend(self.qat_tips());
        tips
    }

    /// The Quick Access items: the built-in buttons keep the reference's
    /// codes, every other item takes the next free one (`qat_codes`).
    pub(super) fn qat_tips(&self) -> Vec<Tip> {
        use super::layout::{QatBuiltin, QatItem};
        // A hidden toolbar has no buttons to point at.
        if self.layout.qat_hidden {
            return Vec::new();
        }
        use super::qat::{QAT_SWITCH_ID, QAT_UI_ID};
        let open = |id: &str| {
            Action::Open(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
                id.to_string(),
            )))
        };
        let codes = qat_codes(&self.layout.qat);
        self.layout
            .qat
            .iter()
            .enumerate()
            .zip(codes)
            .filter_map(|((at, item), code)| {
                // A repeated control's copy opens its own list.
                let copy = super::qat::copy_id("", &self.layout.qat, at);
                let is_list =
                    matches!(item, QatItem::Builtin(c) if super::qat::list_ids(*c).is_some());
                if !copy.is_empty() && !is_list {
                    return None;
                }
                let (target, action): (std::borrow::Cow<'static, str>, Action) = match item {
                    QatItem::Command(cmd) => match self.qat_look(cmd) {
                        // A split item runs its face, as a click on it does.
                        super::qat::QatLook::Split {
                            id, items, default, ..
                        } => (
                            id.into(),
                            Action::Run(Message::MenuCommand(
                                self.qat_face_command(id, &items, default).to_string(),
                            )),
                        ),
                        // A command OCS does not have yet gets no key tip.
                        super::qat::QatLook::Plain { runs: false, .. } => return None,
                        super::qat::QatLook::Plain { .. } => (
                            cmd.clone().into(),
                            Action::Run(Message::MenuCommand(cmd.clone())),
                        ),
                    },
                    QatItem::Builtin(QatBuiltin::Undo) => (
                        super::widgets::UNDO_HISTORY_ID.into(),
                        Action::Run(Message::History(HistoryMsg::Undo)),
                    ),
                    QatItem::Builtin(QatBuiltin::Redo) => (
                        super::widgets::REDO_HISTORY_ID.into(),
                        Action::Run(Message::History(HistoryMsg::Redo)),
                    ),
                    QatItem::Builtin(QatBuiltin::SwitchWindows) => {
                        (QAT_SWITCH_ID.into(), open(QAT_SWITCH_ID))
                    }
                    QatItem::Builtin(QatBuiltin::UserInterface) => {
                        (QAT_UI_ID.into(), open(QAT_UI_ID))
                    }
                    QatItem::Builtin(QatBuiltin::Workspace) => {
                        let id = super::qat::QAT_WORKSPACE_ID;
                        (id.into(), open(id))
                    }
                    // A list opens its dropdown.
                    QatItem::Builtin(control) => {
                        let (id, _) = super::qat::list_ids(*control)?;
                        let id = super::qat::copy_id(id, &self.layout.qat, at);
                        let action = open(&id);
                        (id.into(), action)
                    }
                    QatItem::Separator => return None,
                };
                Some(Tip {
                    anchor: quick_access_anchor(&target),
                    target,
                    code,
                    action,
                })
            })
            .collect()
    }

    /// Every button, dropdown, slide-out and collapsed panel of tab `index`.
    fn module_tips(&self, index: usize) -> Vec<Tip> {
        let Some(module) = self.modules.get(index) else {
            return Vec::new();
        };
        if super::user_tabs::is_user_tab(module.id()) {
            return self.user_module_tips(index);
        }
        let scope = module.id();
        let mut tips = Vec::new();
        for group in self.groups_for(index) {
            // A panel drawn from the CUI has the controls and the slide-out
            // it was built with.
            let drawn = self.user_layout(scope, group.title);
            if let Some(built) = drawn {
                self.part_tips(scope, &built.main, false, &mut tips);
                if let Some((command, anchor)) = built.launcher {
                    tips.push(Tip {
                        anchor: anchor.to_string(),
                        target: anchor.into(),
                        code: self.code(scope, built.launcher_code),
                        action: Action::Run(draw_panel::launcher_message(command)),
                    });
                }
            }
            for item in group.tools.iter().filter(|_| drawn.is_none()) {
                match item {
                    RibbonItem::Tool(tool)
                    | RibbonItem::LabeledTool(tool)
                    | RibbonItem::LargeTool(tool)
                    | RibbonItem::MediumTool { tool, .. } => {
                        tips.push(self.tool_tip(scope, tool))
                    }
                    RibbonItem::Dropdown { id, .. }
                    | RibbonItem::LabeledDropdown { id, .. }
                    | RibbonItem::LargeDropdown { id, .. }
                    | RibbonItem::MediumDropdown { id, .. } => {
                        tips.push(self.dropdown_tip(scope, id))
                    }
                    RibbonItem::ToolGrid { columns } => tips.extend(
                        columns
                            .iter()
                            .flatten()
                            .map(|tool| self.tool_tip(scope, tool)),
                    ),
                    RibbonItem::LayerComboGroup { row2, row3 } => {
                        tips.push(self.dropdown_tip(scope, super::widgets::LAYER_COMBO_ID));
                        tips.extend(
                            row2.iter()
                                .chain(row3)
                                .map(|tool| self.tool_tip(scope, tool)),
                        );
                    }
                    RibbonItem::PropertiesGroup { match_prop } => {
                        tips.push(self.tool_tip(scope, match_prop));
                        for id in [
                            super::widgets::PROP_COLOR_ID,
                            super::widgets::PROP_LINETYPE_ID,
                            super::widgets::PROP_LW_ID,
                        ] {
                            tips.push(self.dropdown_tip(scope, id));
                        }
                    }
                    RibbonItem::StyleComboGroup { combo_id, rows, .. } => {
                        tips.push(self.dropdown_tip(scope, combo_id));
                        if *combo_id == "MLEADER_STYLE_COMBO" {
                            tips.push(
                                self.dropdown_tip(scope, super::widgets::MLEADER_LAYER_COMBO),
                            );
                        }
                        tips.extend(rows.iter().flatten().map(|tool| self.tool_tip(scope, tool)));
                    }
                }
            }
            // The panel code opens the collapsed panel's flyout, or else the
            // panel's slide-out. Both carry it; only the drawn one shows, and
            // the form the panel had in the last frame comes first, so the
            // code runs that one.
            let collapsed = collapsed_anchor(group.title);
            let was_collapsed = crate::ui::wrap_bar::recent_bounds(&collapsed).is_some();
            let flyout = Tip {
                anchor: collapsed,
                target: group.title.into(),
                code: self.code(scope, group.title),
                action: Action::Open(Message::Panels(PanelsMsg::ToggleRibbonPanel(
                    group.title.to_string(),
                ))),
            };
            let key = extras::panel_key(scope, group.title);
            // The panel's dialog launcher, with or without a slide-out.
            if let Some(panel) = extras::for_panel(&key).filter(|_| drawn.is_none()) {
                if let Some(dialog) = panel.dialog {
                    tips.push(Tip {
                        anchor: panel.launcher.to_string(),
                        target: panel.launcher.into(),
                        code: self.code(scope, panel.launcher),
                        action: Action::Run(draw_panel::launcher_message(dialog)),
                    });
                }
            }
            let slide = match drawn {
                Some(built) => built.slide_id,
                None => draw_panel::slide_out_id(&key),
            };
            let Some(id) = slide else {
                tips.push(flyout);
                continue;
            };
            let slide_out = Tip {
                anchor: id.to_string(),
                target: group.title.into(),
                code: self.code(scope, group.title),
                action: Action::Open(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
                    id.to_string(),
                ))),
            };
            // In the open flyout the code reaches the slide-out.
            if was_collapsed && self.collapsed_open.as_deref() != Some(group.title) {
                tips.extend([flyout, slide_out]);
            } else {
                tips.extend([slide_out, flyout]);
            }
        }
        self.fill_codes(index, &mut tips);
        tips
    }

    /// The tips of `rows` of a panel drawn from the CUI, at the anchors its
    /// widgets report. The CUI keeps a list of the `slide`-out under its
    /// first tool, another under its own id.
    fn part_tips(
        &self,
        scope: &str,
        rows: &[Vec<super::user_panel::Part>],
        slide: bool,
        tips: &mut Vec<Tip>,
    ) {
        use super::user_panel::Part;
        for part in rows.iter().flatten() {
            match part {
                Part::Item { item, .. } => match item {
                    RibbonItem::Tool(tool)
                    | RibbonItem::LabeledTool(tool)
                    | RibbonItem::LargeTool(tool)
                    | RibbonItem::MediumTool { tool, .. } => {
                        tips.push(self.tool_tip(scope, tool))
                    }
                    RibbonItem::Dropdown { id, items, .. }
                    | RibbonItem::LabeledDropdown { id, items, .. }
                    | RibbonItem::LargeDropdown { id, items, .. }
                    | RibbonItem::MediumDropdown { id, items, .. } => {
                        let held = if slide {
                            items.first().map_or("", |(command, _, _)| *command)
                        } else {
                            self.list_name_in_cui(id)
                        };
                        tips.push(Tip {
                            code: self.code(scope, held),
                            ..self.dropdown_tip(scope, id)
                        });
                    }
                    _ => {}
                },
                Part::Wide(tool) => tips.push(self.tool_tip(scope, tool)),
                Part::Control(kind, _) => {
                    let (Some(held), _) = control_anchors(*kind) else {
                        continue;
                    };
                    if held == TEXT_HEIGHT {
                        tips.push(Tip {
                            anchor: TEXT_HEIGHT.to_string(),
                            target: TEXT_HEIGHT.into(),
                            code: self.code(scope, TEXT_HEIGHT),
                            action: Action::Run(Message::Ribbon(RibbonMsg::TextHeightFocus)),
                        });
                        continue;
                    }
                    use crate::ui::cui::ControlKind;
                    // A list the app fills opens as a toolbar's does.
                    if crate::ui::toolbars::controls::ribbon_app_list(*kind).is_some() {
                        let id = crate::ui::toolbars::controls::ribbon_app_list_id(*kind);
                        tips.push(Tip {
                            anchor: id.clone(),
                            target: held.into(),
                            code: self.code(scope, held),
                            action: Action::Run(Message::Toolbars(
                                crate::ui::toolbars::Msg::ListToggle(id),
                            )),
                        });
                        continue;
                    }
                    // The annotation layer lists open by the ribbon's own
                    // id, the others by that of their copy on the panel.
                    let id = match kind {
                        ControlKind::DimLayer
                        | ControlKind::MleaderLayer
                        | ControlKind::CenterLayer
                        | ControlKind::TextLayer => held.to_string(),
                        kind => {
                            let Some((list, _)) = crate::ui::toolbars::controls::ribbon_list(*kind)
                                .and_then(super::qat::list_ids)
                            else {
                                continue;
                            };
                            super::qat::toolbar_list_id(list, "ribbon")
                        }
                    };
                    tips.push(Tip {
                        anchor: id.clone(),
                        target: held.into(),
                        code: self.code(scope, held),
                        action: Action::Open(Message::Panels(PanelsMsg::ToggleRibbonDropdown(id))),
                    });
                }
                Part::SubPanel(rows, _) => self.part_tips(scope, rows, slide, tips),
                Part::Separator | Part::Spacer => {}
            }
        }
    }

    /// The id the CUI gives the list `id` of a panel drawn from it; `id`
    /// itself for another.
    pub fn list_name_in_cui<'s>(&self, id: &'s str) -> &'s str {
        self.list_ids.borrow().get(id).copied().unwrap_or(id)
    }

    /// Codes for the buttons, lists and panels of tab `index` that have
    /// none in the CUI (a user's panel, a partial file's): made from their
    /// names when the tips show, clashing with no code of the tab.
    fn fill_codes(&self, index: usize, tips: &mut [Tip]) {
        // Panels made for another tab may bring a code twice: the later one
        // gets another.
        for at in 1..tips.len() {
            let (before, rest) = tips.split_at_mut(at);
            let tip = &mut rest[0];
            if tip.code.is_some()
                && before
                    .iter()
                    .any(|b| b.code == tip.code && b.target != tip.target)
            {
                tip.code = None;
            }
        }
        if tips.iter().all(|tip| tip.code.is_some()) {
            return;
        }
        let name = |target: &str| -> String {
            for group in self.groups_for(index) {
                if group.title == target {
                    return crate::t!(group.title).into_owned();
                }
                for item in &group.tools {
                    match item {
                        RibbonItem::Tool(tool)
                        | RibbonItem::LabeledTool(tool)
                        | RibbonItem::LargeTool(tool)
                        | RibbonItem::MediumTool { tool, .. }
                            if tool.id == target =>
                        {
                            return crate::t!(tool.label).into_owned();
                        }
                        RibbonItem::Dropdown { id, items, .. }
                        | RibbonItem::LabeledDropdown { id, items, .. }
                        | RibbonItem::LargeDropdown { id, items, .. }
                        | RibbonItem::MediumDropdown { id, items, .. }
                            if *id == target =>
                        {
                            return items
                                .first()
                                .map(|(_, label, _)| crate::t!(label).into_owned())
                                .unwrap_or_default();
                        }
                        _ => {}
                    }
                }
            }
            target.to_string()
        };
        let mut taken: Vec<String> = tips.iter().filter_map(|t| t.code.clone()).collect();
        // A panel's flyout and slide-out share their code.
        let mut made: Vec<(String, String)> = Vec::new();
        for tip in tips.iter_mut().filter(|tip| tip.code.is_none()) {
            let code = match made.iter().find(|(target, _)| *target == tip.target) {
                Some((_, code)) => code.clone(),
                None => {
                    let code = made_code(&name(&tip.target), &taken);
                    taken.push(code.clone());
                    made.push((tip.target.to_string(), code.clone()));
                    code
                }
            };
            tip.code = Some(code);
        }
    }

    /// The items of the open dropdown, slide-out or submenu `open` of tab
    /// `index`. Items the reference gives no code are numbered.
    fn item_tips(&self, index: usize, open: &str) -> Vec<Tip> {
        // The slide-out of a panel drawn from the CUI.
        if let Some((_, built)) = self
            .user_built
            .iter()
            .find(|(_, built)| built.slide_id == Some(open))
        {
            let mut tips = Vec::new();
            self.part_tips(built.slide_scope, &built.slide, true, &mut tips);
            for (position, tip) in tips.iter_mut().enumerate() {
                tip.code.get_or_insert_with(|| (position + 1).to_string());
            }
            return tips;
        }
        let scope = self.list_name_in_cui(open);
        let numbered = |position: usize| (position + 1).to_string();
        let run = |position: usize, dropdown_id: &'static str, cmd: &'static str| Tip {
            anchor: item_anchor(dropdown_id, cmd),
            target: cmd.into(),
            code: Some(self.code(scope, cmd).unwrap_or_else(|| numbered(position))),
            action: Action::Run(Message::DropdownSelectItem { dropdown_id, cmd }),
        };
        let mut tips: Vec<Tip> = match self.panel_for_dropdown(open) {
            Some(panel) => panel
                .tools()
                .enumerate()
                .map(|(position, tool)| match tool.list_id() {
                    // The CUI keeps its code under its first tool.
                    Some(list) => Tip {
                        code: Some(
                            self.code(scope, tool.command())
                                .unwrap_or_else(|| numbered(position)),
                        ),
                        ..self.dropdown_tip(scope, list)
                    },
                    None => run(position, panel.id, tool.command()),
                })
                .collect(),
            None => self
                .groups_for(index)
                .flat_map(|group| &group.tools)
                .chain(self.slide_out_lists())
                .find_map(|item| match item {
                    RibbonItem::Dropdown { id, items, .. }
                    | RibbonItem::LabeledDropdown { id, items, .. }
                    | RibbonItem::LargeDropdown { id, items, .. }
                    | RibbonItem::MediumDropdown { id, items, .. }
                        if *id == open =>
                    {
                        Some((*id, items))
                    }
                    _ => None,
                })
                .map(|(id, items)| {
                    items
                        .iter()
                        .filter(|(cmd, _, _)| !super::widgets::is_disabled_item(cmd))
                        .enumerate()
                        .map(|(position, (cmd, _, _))| run(position, id, cmd))
                        .collect()
                })
                .unwrap_or_default(),
        };
        if open == extras::CENTERLINES_ID {
            tips.push(self.dropdown_tip(open, super::widgets::CENTER_LAYER_COMBO));
        }
        if open == extras::REFERENCE_ID {
            tips.push(Tip {
                anchor: item_anchor(open, XREF_FADE),
                target: XREF_FADE.into(),
                code: self.code(open, XREF_FADE),
                action: Action::Run(Message::Xref(XrefMsg::FadeToggle)),
            });
        }
        tips
    }

    /// Whether a button of any tab has tool id `id`.
    pub fn has_tool(&self, id: &str) -> bool {
        (0..self.modules.len())
            .any(|index| self.module_tips(index).iter().any(|tip| tip.target == id))
    }

    /// What clicking button `button` (its anchor or target, as the `all`
    /// state lists them, coded or not) on tab `tab` sends: a tool runs, a
    /// dropdown or panel opens. For automation.
    pub fn press_message(&self, tab: &str, button: &str) -> Option<Message> {
        let index = self.modules.iter().position(|module| module.id() == tab)?;
        let tip = self
            .module_tips(index)
            .into_iter()
            .find(|tip| tip.anchor == button || tip.target == button)?;
        match tip.action {
            Action::Run(message) | Action::Open(message) => Some(message),
            Action::Tab(_) => None,
        }
    }

    /// The state for automation: level, path, and the codes with whether
    /// their widget showed in the last frame. `all` adds every tab's buttons
    /// and their dropdown items, coded or not.
    pub fn keytips_json(&self, all: bool) -> serde_json::Value {
        use serde_json::json;
        let shown = SHOWN.with(|shown| shown.borrow().clone());
        let entry = |tip: &Tip| {
            json!({
                "code": tip.code,
                "target": tip.target,
                "anchor": tip.anchor,
                "shown": shown.contains(&tip.anchor),
            })
        };
        let mut out = match &self.keytips {
            Some(state) => json!({
                "ok": true,
                "active": true,
                "level": if state.top { "tabs" } else if self.open_dropdown.is_some() { "items" } else { "tab" },
                "tab": self.modules.get(self.active).map(|m| m.id()),
                "open": self.open_dropdown,
                "path": state.path,
                "typed": state.typed,
                "tips": self.keytip_list().iter().filter(|tip| tip.code.is_some()).map(entry).collect::<Vec<_>>(),
            }),
            None => json!({"ok": true, "active": false}),
        };
        if all {
            let tabs: Vec<_> = (0..self.modules.len())
                .map(|index| {
                    let buttons: Vec<_> = self
                        .module_tips(index)
                        .iter()
                        .map(|tip| {
                            let mut value = entry(tip);
                            let items = self.item_tips(index, &tip.anchor);
                            if !items.is_empty() {
                                value["items"] = items.iter().map(entry).collect();
                            }
                            value
                        })
                        .collect();
                    json!({"tab": self.modules[index].id(), "code": self.tab_code(self.modules[index].id()), "buttons": buttons})
                })
                .collect();
            out["all"] = json!(tabs);
        }
        out
    }

    /// While the key tips show, the letters underlined in the menu bar's
    /// titles: each menu's index and the places of its code's letters in the
    /// title as shown, for the codes that can still be typed.
    pub fn menu_marks(&self) -> Vec<(usize, Vec<usize>)> {
        let Some(state) = self.keytips.as_ref().filter(|s| s.top && s.menus) else {
            return Vec::new();
        };
        self.keytip_list()
            .iter()
            .filter_map(|tip| {
                let code = tip.code.as_deref()?;
                let marks = self.marks_of(&tip.anchor, code)?;
                code.starts_with(&state.typed).then_some(marks)
            })
            .collect()
    }

    /// Menu title `anchor`'s index and the places of `code`'s letters in it;
    /// `None` for another anchor or when the title lacks one of them.
    fn marks_of(&self, anchor: &str, code: &str) -> Option<(usize, Vec<usize>)> {
        let index: usize = anchor.strip_prefix(MENU_PREFIX)?.parse().ok()?;
        let title = &self.menu_set.menus().get(index)?.title;
        let shown = crate::ui::menu_bar::shown_title(title);
        Some((index, crate::ui::menu_bar::code_marks(title, &shown, code)?))
    }

    /// The hint bar layer and the codes layer.
    pub fn keytip_layers(&self) -> Option<(Element<'_, Message>, Element<'_, Message>)> {
        let state = self.keytips.as_ref()?;
        let tips: Vec<(String, String, bool, f32)> = self
            .keytip_list()
            .into_iter()
            .filter_map(|tip| {
                let code = tip.code?;
                // A menu's code is underlined in its title.
                if self.marks_of(&tip.anchor, &code).is_some() {
                    return None;
                }
                let dropdown = matches!(
                    tip.action,
                    Action::Open(Message::Panels(PanelsMsg::ToggleRibbonDropdown(_)))
                );
                // A collapsed panel's title is centred in a wider box: its
                // text width places the code beside the words.
                let title_w = if tip.anchor.starts_with(COLLAPSED_PREFIX) {
                    text_width(&crate::t!(tip.target.as_ref()), 9.0, iced::Font::default())
                } else {
                    0.0
                };
                code.starts_with(&state.typed)
                    .then_some((tip.anchor, code, dropdown, title_w))
            })
            .collect();
        let mut path = state.path.join(" › ");
        if !state.top {
            path.push_str(" › ");
        }
        path.push_str(&state.typed);
        if path.is_empty() {
            path.push('—');
        }
        let hint = if state.top {
            crate::tr!("keytips", "hint-tabs")
        } else if self.open_dropdown.is_some() || self.collapsed_open.is_some() {
            crate::tr!("keytips", "hint-items")
        } else {
            let module = &self.modules[self.active];
            crate::tr!(
                "keytips",
                "hint-tab",
                tab = crate::i18n::ribbon_module_title(module.id(), module.title())
            )
        };
        let bar = KeyTipLayer {
            tips: Vec::new(),
            typed: 0,
            bar: Some([
                crate::tr!("keytips", "title"),
                crate::tr!("keytips", "typed", path = path),
                hint,
            ]),
        };
        let codes = KeyTipLayer {
            tips,
            typed: state.typed.chars().count(),
            bar: None,
        };
        Some((Element::new(bar), Element::new(codes)))
    }
}

/// Fills the window without taking input. With `bar` it draws the hint bar
/// (beneath open dropdowns); otherwise it draws the codes in an overlay, so
/// they sit above flyouts and dropdowns, after their widgets reported where
/// they are.
struct KeyTipLayer {
    /// (anchor, code, opens a dropdown, collapsed panel title width).
    tips: Vec<(String, String, bool, f32)>,
    /// Characters of a partial code, shown dimmed on matching tips.
    typed: usize,
    bar: Option<[String; 3]>,
}

impl Widget<Message, Theme, Renderer> for KeyTipLayer {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        _tree: &mut widget::Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        _tree: &widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        if let Some(parts) = &self.bar {
            draw_bar(renderer, theme, parts);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        _tree: &'b mut widget::Tree,
        _layout: Layout<'b>,
        _renderer: &Renderer,
        _viewport: &Rectangle,
        _translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.bar
            .is_none()
            .then(|| overlay::Element::new(Box::new(KeyTipOverlay { layer: self })))
    }
}

struct KeyTipOverlay<'b> {
    layer: &'b KeyTipLayer,
}

const PILL_H: f32 = 16.0;
const PILL_TEXT: f32 = 11.0;
const BAR_H: f32 = 24.0;
const BAR_TEXT: f32 = 12.0;

fn bold(renderer: &Renderer) -> iced::Font {
    iced::Font {
        weight: iced::font::Weight::Semibold,
        ..renderer.default_font()
    }
}

pub fn text_width(content: &str, size: f32, font: iced::Font) -> f32 {
    <Renderer as advanced_text::Renderer>::Paragraph::with_text(advanced_text::Text {
        content,
        bounds: Size::INFINITE,
        size: Pixels(size),
        line_height: advanced_text::LineHeight::default(),
        font,
        align_x: advanced_text::Alignment::Left,
        align_y: iced::alignment::Vertical::Top,
        shaping: advanced_text::Shaping::Advanced,
        wrapping: advanced_text::Wrapping::None,
        ellipsis: advanced_text::Ellipsis::None,
        // Hinting is off in the pinned iced: `iced_graphics::text::hint_factor`
        // returns `None`; follow `renderer.hint_factor()` once it is enabled.
        hint_factor: None,
    })
    .min_bounds()
    .width
}

/// The size, font and colour of a text drawn on the ribbon.
struct TextLook {
    size: f32,
    font: iced::Font,
    color: Color,
}

fn draw_text(
    renderer: &mut Renderer,
    content: &str,
    at: Point,
    look: TextLook,
    clip: Rectangle,
) {
    let TextLook {
        size,
        font,
        color,
    } = look;
    renderer.fill_text(
        advanced_text::Text {
            content: content.to_string(),
            bounds: Size::INFINITE,
            size: Pixels(size),
            line_height: advanced_text::LineHeight::default(),
            font,
            align_x: advanced_text::Alignment::Left,
            align_y: iced::alignment::Vertical::Center,
            shaping: advanced_text::Shaping::Advanced,
            wrapping: advanced_text::Wrapping::None,
            ellipsis: advanced_text::Ellipsis::None,
            // Hinting is off in the pinned iced: `iced_graphics::text::hint_factor`
            // returns `None`; follow `renderer.hint_factor()` once it is enabled.
            hint_factor: None,
        },
        crate::ui::style::text::snap_point(at),
        color,
        clip,
    );
}

/// Pill and text colours: a dark accent-edged pill on dark themes, a light
/// one on light themes.
fn colors(theme: &Theme) -> (Color, Color, Color) {
    let palette = theme.palette();
    let accent = palette.primary.base.color;
    if palette.is_dark {
        (
            Color::from_rgb8(0x0f, 0x2a, 0x36),
            accent,
            Color::from_rgb8(0x7f, 0xe0, 0xff),
        )
    } else {
        (
            Color::from_rgb8(0xe3, 0xf5, 0xfd),
            accent,
            Color::from_rgb8(0x00, 0x4a, 0x6b),
        )
    }
}

impl overlay::Overlay<Message, Theme, Renderer> for KeyTipOverlay<'_> {
    fn layout(&mut self, _renderer: &Renderer, bounds: Size) -> layout::Node {
        layout::Node::new(bounds)
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
    ) {
        let window = layout.bounds();
        let (fill, edge, ink) = colors(theme);
        let font = bold(renderer);
        let mut shown = Vec::new();
        renderer.with_layer(window, |renderer| {
            // Place every code at the first spot, nearest the reference
            // place first, that covers no label, panel title or code placed
            // before it.
            // A collapsed panel's title counts only where its words are.
            let narrow = |id: &str, rect: Rectangle| {
                let title_w = self.layer.tips.iter().find_map(|(anchor, _, _, title_w)| {
                    (*title_w > 0.0 && label_id(anchor) == id).then_some(*title_w)
                });
                match title_w {
                    Some(w) if w < rect.width => Rectangle::new(
                        Point::new(rect.center_x() - w / 2.0, rect.y),
                        Size::new(w, rect.height),
                    ),
                    _ => rect,
                }
            };
            let mut blocked: Vec<Rectangle> = OBSTACLES.with(|ids| {
                ids.borrow()
                    .iter()
                    .filter_map(|id| fresh_bounds(id).map(|rect| narrow(id, rect)))
                    .collect()
            });
            let free = |rect: &Rectangle, blocked: &[Rectangle]| {
                // Touching edges do not count.
                !blocked.iter().any(|other| {
                    other
                        .intersection(rect)
                        .is_some_and(|r| r.width > 1.0 && r.height > 1.0)
                })
            };
            let mut pills: Vec<(&String, &String, Rectangle)> = Vec::new();
            for (anchor, code, dropdown, title_w) in &self.layer.tips {
                let Some(b) = fresh_bounds(anchor) else {
                    continue;
                };
                let width = text_width(code, PILL_TEXT, font) + 10.0;
                let rects: Vec<Rectangle> = pill_candidates(anchor, b, width, *dropdown, *title_w)
                    .into_iter()
                    .map(|center| {
                        let x = (center.x - width / 2.0)
                            .clamp(window.x, (window.width - width).max(window.x));
                        let y = (center.y - PILL_H / 2.0)
                            .clamp(window.y, (window.height - PILL_H).max(window.y));
                        Rectangle::new(Point::new(x, y), Size::new(width, PILL_H))
                    })
                    .collect();
                let Some(&first) = rects.first() else {
                    continue;
                };
                let pill = rects
                    .iter()
                    .copied()
                    .find(|rect| free(rect, &blocked))
                    .unwrap_or(first);
                blocked.push(pill);
                pills.push((anchor, code, pill));
            }
            for (anchor, code, pill) in pills {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: pill,
                        border: Border {
                            color: edge,
                            width: 1.0,
                            radius: (PILL_H / 2.0).into(),
                        },
                        shadow: Shadow {
                            color: Color::BLACK.scale_alpha(0.6),
                            offset: Vector::new(0.0, 1.0),
                            blur_radius: 4.0,
                        },
                        snap: true,
                    },
                    Background::Color(fill),
                );
                // The part already typed is dimmed.
                let split = code
                    .char_indices()
                    .nth(self.layer.typed)
                    .map_or(code.len(), |(at, _)| at);
                let (done, rest) = code.split_at(split);
                let done_w = text_width(done, PILL_TEXT, font);
                let rest_w = text_width(rest, PILL_TEXT, font);
                let left = pill.center_x() - (done_w + rest_w) / 2.0;
                let clip = Rectangle {
                    width: pill.width + 2.0,
                    ..pill
                };
                if !done.is_empty() {
                    draw_text(
                        renderer,
                        done,
                        Point::new(left, pill.center_y() - 0.5),
                        TextLook {
                            size: PILL_TEXT,
                            font,
                            color: ink.scale_alpha(0.45),
                        },
                        clip,
                    );
                }
                draw_text(
                    renderer,
                    rest,
                    Point::new(left + done_w, pill.center_y() - 0.5),
                    TextLook {
                        size: PILL_TEXT,
                        font,
                        color: ink,
                    },
                    clip,
                );
                shown.push(anchor.clone());
            }
        });
        SHOWN.with(|cell| *cell.borrow_mut() = shown);
        crate::ui::wrap_bar::end_frame();
    }
}

/// The hint bar under the ribbon: title, the typed path and what to do next.
fn draw_bar(renderer: &mut Renderer, theme: &Theme, parts: &[String; 3]) {
    let Some(ribbon) = fresh_bounds(RIBBON_AREA) else {
        return;
    };
    let (fill, edge, ink) = colors(theme);
    let font = bold(renderer);
    // Under a minimized ribbon's open popup, which hangs below the ribbon.
    let top = fresh_bounds(super::minimize::POPUP_ID).map_or(ribbon.y + ribbon.height, |popup| {
        (popup.y + popup.height).max(ribbon.y + ribbon.height)
    });
    let bar = Rectangle::new(Point::new(ribbon.x, top), Size::new(ribbon.width, BAR_H));
    renderer.fill_quad(
        renderer::Quad {
            bounds: bar,
            border: Border::default(),
            shadow: Shadow::default(),
            snap: true,
        },
        Background::Color(fill),
    );
    renderer.fill_quad(
        renderer::Quad {
            bounds: Rectangle::new(bar.position(), Size::new(bar.width, 1.0)),
            border: Border::default(),
            shadow: Shadow::default(),
            snap: true,
        },
        Background::Color(edge),
    );
    let mut x = bar.x + 12.0;
    let y = bar.center_y();
    let regular = renderer.default_font();
    for (index, part) in parts.iter().enumerate() {
        let (part_font, color) = match index {
            0 => (font, ink),
            1 => (regular, ink),
            _ => (regular, ink.scale_alpha(0.6)),
        };
        draw_text(
            renderer,
            part,
            Point::new(x, y),
            TextLook {
                size: BAR_TEXT,
                font: part_font,
                color,
            },
            bar,
        );
        x += text_width(part, BAR_TEXT, part_font) + 18.0;
    }
}

/// Anchor for the whole ribbon (the hint bar sits under it).
pub(super) fn ribbon_area<'a>(el: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    anchor(RIBBON_AREA, el)
}

/// Spots for a code on its widget, nearest the reference ribbon's place
/// first: under a tab's label; with its corner at the icon's centre on
/// quick-access, small and slide-out buttons; under a large button's label or
/// on a large dropdown's arrow strip; beside a panel title (the reference
/// centres it on the title) or on the corner launcher. Menu rows of dropdown
/// lists, which the reference gives no codes, carry it at their right end.
/// Later spots move off a label: the icon's other corners, a combo box's
/// arrow, above the label, beside the widget.
fn pill_candidates(
    anchor: &str,
    b: Rectangle,
    width: f32,
    dropdown: bool,
    title_w: f32,
) -> Vec<Point> {
    let corner = |x: f32, y: f32| Point::new(x + width / 2.0, y + PILL_H / 2.0);
    let left_corner = |x: f32, y: f32| Point::new(x - width / 2.0, y + PILL_H / 2.0);
    let label = fresh_bounds(&label_id(anchor));
    if anchor.starts_with("tab:") || anchor.starts_with("menu:") {
        return vec![Point::new(
            b.center_x(),
            b.y + b.height - 4.0 + PILL_H / 2.0,
        )];
    }
    if anchor.starts_with("qa:")
        || anchor == super::widgets::UNDO_HISTORY_ID
        || anchor == super::widgets::REDO_HISTORY_ID
    {
        return vec![
            corner(b.x + 14.0, b.center_y()),
            Point::new(b.x + 14.0, b.center_y()),
        ];
    }
    if anchor.ends_with("_LAUNCHER") {
        return vec![
            b.center(),
            Point::new(b.x + b.width + 2.0 + width / 2.0, b.center_y()),
            Point::new(b.center_x(), b.y - 1.0 - PILL_H / 2.0),
            Point::new(b.x - 2.0 - width / 2.0, b.center_y()),
        ];
    }
    if anchor.ends_with("_extension") || anchor.starts_with(COLLAPSED_PREFIX) {
        let mut title = label.unwrap_or(b);
        if title_w > 0.0 && title_w < title.width {
            title = Rectangle::new(
                Point::new(title.center_x() - title_w / 2.0, title.y),
                Size::new(title_w, title.height),
            );
        }
        let mut spots = vec![
            Point::new(title.x + title.width + 3.0 + width / 2.0, title.center_y()),
            Point::new(title.x - 3.0 - width / 2.0, title.center_y()),
            Point::new(title.center_x(), title.y - PILL_H / 2.0 - 1.0),
        ];
        if b.height >= 40.0 {
            spots.insert(0, Point::new(b.center_x(), b.y + b.height + 1.0));
        }
        return spots;
    }
    let slide_out_item = anchor
        .split_once('/')
        .is_some_and(|(parent, _)| parent.ends_with("_extension"));
    if anchor.contains('/') && !slide_out_item && b.width >= 60.0 {
        return vec![
            Point::new(b.x + b.width - width / 2.0 - 4.0, b.center_y()),
            Point::new(b.x + width / 2.0 + 2.0, b.center_y()),
        ];
    }
    if b.height >= 40.0 {
        let label = label.unwrap_or(Rectangle::new(
            Point::new(b.x, b.y + b.height - 18.0),
            Size::new(b.width, 14.0),
        ));
        let icon = Point::new(b.center_x(), (b.y + label.y) / 2.0);
        let mut spots = Vec::new();
        if dropdown {
            // The arrow lies under the label.
            spots.push(Point::new(
                b.center_x(),
                b.y + b.height - crate::ui::style::ribbon_metrics::LARGE_ARROW_BOTTOM,
            ));
        }
        spots.extend([
            Point::new(b.center_x(), label.y + label.height + 1.0 + PILL_H / 2.0),
            corner(icon.x, icon.y),
            left_corner(icon.x, icon.y),
            Point::new(b.center_x(), label.y - 1.0 - PILL_H / 2.0),
            icon,
        ]);
        return spots;
    }
    let icon = Point::new(b.x + (b.width / 2.0).min(15.0), b.center_y());
    let mut spots = vec![corner(icon.x, icon.y), icon, left_corner(icon.x, icon.y)];
    if b.width >= 60.0 {
        // A combo box: on its arrow, at the right end.
        spots.push(Point::new(b.x + b.width - width / 2.0 - 2.0, b.center_y()));
    }
    spots.extend([
        corner(icon.x, icon.y - PILL_H),
        left_corner(icon.x, icon.y - PILL_H),
        Point::new(b.x - 2.0 - width / 2.0, b.center_y()),
        Point::new(b.x + b.width + 2.0 + width / 2.0, b.center_y()),
        Point::new(icon.x, b.y + b.height + PILL_H / 2.0 - 2.0),
    ]);
    spots
}

#[cfg(test)]
mod tests {
    use super::super::layout::{default_qat, QatBuiltin, QatItem, RibbonLayout};
    use super::{qat_codes, Ribbon};
    use crate::ui::messages::PanelsMsg;

    fn some(list: &[&str]) -> Vec<Option<String>> {
        list.iter().map(|code| Some(code.to_string())).collect()
    }

    #[test]
    fn quick_access_codes_keep_the_reference_ones_and_number_the_rest() {
        assert_eq!(
            qat_codes(&default_qat()),
            // A separator has none; the workspace list takes the first
            // number left.
            [
                some(&["1", "2", "3", "4", "6", "7", "8"]),
                vec![None],
                some(&["5"])
            ]
            .concat()
        );

        // Others take 5, 9, then 01... in order; a separator takes none.
        let mut items = default_qat();
        items.insert(3, QatItem::Separator);
        items.push(QatItem::Command("HATCH".into()));
        items.push(QatItem::Builtin(QatBuiltin::LayerCombo));
        items.push(QatItem::Command("ZOOM E".into()));
        let got = qat_codes(&items);
        assert_eq!(got[3], None);
        assert_eq!(got[9..], some(&["5", "9", "01", "02"]));

        // Without Save its 3 is free for the next item.
        let items = vec![
            QatItem::Command("QNEW".into()),
            QatItem::Command("HATCH".into()),
            QatItem::Command("LINE".into()),
            QatItem::Command("CIRCLE".into()),
        ];
        assert_eq!(qat_codes(&items), some(&["1", "2", "3", "4"]));
    }

    #[test]
    fn past_nine_the_codes_go_01_to_09_then_0a_to_0z_without_repeating() {
        let many: Vec<QatItem> = (0..60)
            .map(|i| QatItem::Command(format!("CMD{i}")))
            .collect();
        let got: Vec<String> = qat_codes(&many).into_iter().flatten().collect();
        assert_eq!(got.len(), 9 + 9 + 26);
        assert_eq!(got[9], "01");
        assert_eq!(got[18], "0A");
        assert_eq!(got.last().map(String::as_str), Some("0Z"));
        let mut unique = got.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), got.len());
    }

    #[test]
    fn a_repeated_item_stays_and_its_copy_takes_no_anchor_of_the_first() {
        let layout = RibbonLayout {
            qat: vec![
                QatItem::Command("HATCH".into()),
                QatItem::Separator,
                QatItem::Command("hatch".into()),
                QatItem::Command("LINE".into()),
                QatItem::Builtin(QatBuiltin::LayerCombo),
                QatItem::Builtin(QatBuiltin::LayerCombo),
            ],
            ..RibbonLayout::default()
        };
        let mut ribbon = Ribbon::default();
        ribbon.set_layout(layout);
        assert_eq!(
            ribbon.layout().qat,
            [
                QatItem::Command("HATCH".into()),
                QatItem::Separator,
                QatItem::Command("hatch".into()),
                QatItem::Command("LINE".into()),
                QatItem::Builtin(QatBuiltin::LayerCombo),
                QatItem::Builtin(QatBuiltin::LayerCombo),
            ]
        );
        let tips = ribbon.qat_tips();
        assert_eq!(tips.len(), 4);
        let mut anchors: Vec<_> = tips.iter().map(|tip| tip.anchor.clone()).collect();
        anchors.sort();
        anchors.dedup();
        assert_eq!(anchors.len(), 4);
        // A hidden toolbar offers no key tips.
        ribbon.layout.qat_hidden = true;
        assert!(ribbon.qat_tips().is_empty());
        ribbon.layout.qat_hidden = false;
        let mut anchors: Vec<&str> = tips.iter().map(|tip| tip.anchor.as_str()).collect();
        anchors.sort_unstable();
        anchors.dedup();
        assert_eq!(anchors.len(), tips.len());
    }

    /// With the menu bar on, Alt gives each menu a code too: its marked
    /// letter, or another free one where a tab has it (Help beside Draw's
    /// H), and no two codes are the same.
    #[test]
    fn the_menus_get_codes_that_do_not_clash_with_the_tabs() {
        let mut ribbon = Ribbon::new();
        ribbon.menu_set = crate::ui::menu_bar::MenuSet::new(crate::ui::cui::main_cui(), 0);
        ribbon.show_keytips_on(false, true, true);
        let tips = ribbon.keytip_list();
        let code = |alias: &str| {
            tips.iter()
                .find(|t| t.anchor.starts_with("menu:") && t.target.eq_ignore_ascii_case(alias))
                .and_then(|t| t.code.clone())
        };
        assert_eq!(code("mnFile").as_deref(), Some("F"));
        let help = code("mnHelp").expect("Help has a code");
        // Draw keeps H; Help takes a free letter of its title.
        assert_ne!(help, "H");
        assert!(help.chars().all(|c| "HELP".contains(c)), "{help}");
        let codes: Vec<&str> = tips.iter().filter_map(|t| t.code.as_deref()).collect();
        for (n, c) in codes.iter().enumerate() {
            assert!(!codes[n + 1..].contains(c), "{c} twice");
        }
        // They show underlined in the titles.
        let marks = ribbon.menu_marks();
        assert_eq!(marks.len(), ribbon.menu_set.menus().len());
        assert!(marks.contains(&(0, vec![0])), "{marks:?}");
        ribbon.hide_keytips();
    }

    /// The lists, boxes and launchers take their codes from the shipped
    /// file: a control's key tip, the part beside a style list, the panel's
    /// launcher and a control in a slide-out.
    #[test]
    fn controls_and_launchers_take_their_codes_from_the_file() {
        let ribbon = Ribbon::new();
        let code = |scope: &str, target: &str| ribbon.code(scope, target);
        assert_eq!(
            code("draw", super::super::widgets::LAYER_COMBO_ID).as_deref(),
            Some("LA")
        );
        assert_eq!(code("annotate", "DIM_STYLE_COMBO").as_deref(), Some("DY"));
        assert_eq!(
            code("annotate", super::super::widgets::DIM_LAYER_COMBO).as_deref(),
            Some("DA")
        );
        assert_eq!(code("annotate", super::TEXT_HEIGHT).as_deref(), Some("TH"));
        assert_eq!(code("annotate", "TEXT_LAUNCHER").as_deref(), Some("TS"));
        assert_eq!(
            code("reference_extension", super::XREF_FADE).as_deref(),
            Some("XF")
        );
    }

    #[test]
    fn a_toolbar_list_gets_a_key_tip_that_opens_its_list() {
        let mut ribbon = Ribbon::default();
        ribbon.set_layout(RibbonLayout {
            qat: vec![
                QatItem::Builtin(QatBuiltin::Color),
                QatItem::Builtin(QatBuiltin::CenterLayer),
            ],
            ..RibbonLayout::default()
        });
        let tips = ribbon.qat_tips();
        assert_eq!(tips.len(), 2);
        for (tip, id) in tips.iter().zip(["QAT_COLOR", "QAT_CENTER_LAYER"]) {
            assert_eq!(tip.target, id);
            assert!(matches!(
                &tip.action,
                super::Action::Open(crate::ui::message::Message::Panels(PanelsMsg::ToggleRibbonDropdown(open))) if open == id
            ));
        }
    }
}
