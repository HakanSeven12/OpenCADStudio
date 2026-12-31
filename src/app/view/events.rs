//! Window and keyboard events as messages.

use super::*;
#[cfg(target_arch = "wasm32")]
use crate::ui::messages::WebMsg;
use crate::ui::properties::PropMsg;
use crate::ui::messages::OsWindowMsg;

/// `main_window_event`, after watching the keys for Windows Alt codes
/// (#3317); kept out of `main_window_event` so tests never type keys.
pub(super) fn window_event(
    ev: iced::Event,
    status: iced::event::Status,
    win_id: window::Id,
) -> Option<Message> {
    #[cfg(windows)]
    if let iced::Event::Keyboard(key) = &ev {
        crate::app::alt_code::observe(key);
    }
    main_window_event(ev, status, win_id)
}

/// The app-wide input events: keys for the command line and shortcuts,
/// pointer presses, window changes. Split out of `subscription` so tests
/// can feed it real events.
pub(crate) fn main_window_event(
    ev: iced::Event,
    status: iced::event::Status,
    win_id: window::Id,
) -> Option<Message> {
    #[cfg(not(target_arch = "wasm32"))]
    let is_main = crate::app::tool_windows::is_main_window(win_id);
    #[cfg(target_arch = "wasm32")]
    let is_main = true;
    window_event_with_context(ev, status, win_id, is_main)
}

/// Classify an event using the window identity resolved by the caller.
pub(crate) fn window_event_with_context(
    ev: iced::Event,
    status: iced::event::Status,
    win_id: window::Id,
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))] is_main: bool,
) -> Option<Message> {
    use iced::event::Status;
    #[cfg(not(target_arch = "wasm32"))]
    let is_doc_win = crate::app::tool_windows::is_document_window(win_id);
    #[cfg(target_arch = "wasm32")]
    let is_doc_win = false;
    #[cfg(not(target_arch = "wasm32"))]
    if crate::app::tool_windows::pointer_feed() == Some(win_id) {
        if let Some(message) = pallet_drag_event(&ev, win_id) {
            return Some(message);
        }
    }
    match ev {
        // The pointer over a window of its own: an auto-hiding pallet's
        // window folds while it is away.
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Mouse(iced::mouse::Event::CursorEntered) if !is_main => Some(Message::Dock(
            crate::ui::dock::DockMsg::WindowHover(win_id, true),
        )),
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Mouse(iced::mouse::Event::CursorLeft) if !is_main => Some(Message::Dock(
            crate::ui::dock::DockMsg::WindowHover(win_id, false),
        )),
        iced::Event::Mouse(iced::mouse::Event::ButtonPressed(_))
            if crate::ui::ribbon::keytips_active() =>
        {
            crate::ui::ribbon::keytip_pointer_pressed();
            Some(Message::Ribbon(RibbonMsg::KeyTip(crate::ui::ribbon::KeyTipInput::Hide)))
        }
        iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)) => {
            crate::ui::ribbon::keytip_pointer_pressed();
            Some(Message::Prop(PropMsg::PointerPressed))
        }
        // A popup (a tab's right-click menu) that the press closed still
        // takes the release of that press, so the viewport never hears it.
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left))
            if status == Status::Captured && (is_main || is_doc_win) =>
        {
            crate::ui::ribbon::keytip_pointer_pressed();
            Some(Message::Viewport(ViewportMsg::LeftReleaseCaptured))
        }
        iced::Event::Mouse(
            iced::mouse::Event::ButtonPressed(_)
            | iced::mouse::Event::ButtonReleased(_)
            | iced::mouse::Event::WheelScrolled { .. },
        ) => {
            crate::ui::ribbon::keytip_pointer_pressed();
            None
        }
        iced::Event::Window(event) => window_state_event(event, win_id, is_main),
        // Keys typed in a window of its own stay with its widgets; only Esc,
        // an unclaimed Enter and a list's arrow keys reach its dialog.
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modifiers,
            text,
            repeat,
            ..
        }) if !is_main && !is_doc_win => {
            own_window_key(win_id, key, modifiers, text.as_deref(), repeat, status)
        }
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Keyboard(keyboard::Event::KeyReleased { .. }) if !is_main && !is_doc_win => {
            None
        }
        iced::Event::Keyboard(keyboard::Event::KeyReleased { key, .. }) => {
            crate::ui::ribbon::keytip_key_released(&key).or_else(|| {
                matches!(key, keyboard::Key::Character(_)).then_some(Message::CommandLine(CommandLineMsg::HeldOverrideRelease))
            })
        }
        iced::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
            // `command()` is Cmd on macOS, Ctrl elsewhere — the
            // platform multi-select modifier for the layer list.
            Some(Message::SetModifiers {
                shift: m.shift(),
                ctrl: m.command() || m.control(),
                alt: m.alt(),
            })
        }
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            physical_key,
            modifiers,
            text,
            repeat,
            ..
        }) => {
            main_window_key(key, physical_key, modifiers, text.as_deref(), repeat, status, is_main)
        }
        _ => None,
    }
}

/// What a change to a window itself (its size, place, files dragged over
/// it) means for the app.
fn window_state_event(
    event: window::Event,
    win_id: window::Id,
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))] is_main: bool,
) -> Option<Message> {
    match event {
        window::Event::CloseRequested => {
            Some(Message::Window(WindowMsg::CloseRequested(win_id)))
        }
        window::Event::Closed => Some(Message::OsWindow(OsWindowMsg::Closed(win_id))),
        #[cfg(not(target_arch = "wasm32"))]
        window::Event::Resized(sz) if !is_main => {
            Some(Message::OsWindow(OsWindowMsg::Resized(win_id, sz.width, sz.height)))
        }
        // The main window's moves too: dialogs open over it (`os_window_moved`).
        #[cfg(not(target_arch = "wasm32"))]
        window::Event::Moved(at) => Some(Message::OsWindow(OsWindowMsg::Moved(win_id, at))),
        window::Event::Resized(sz) => {
            Some(Message::Window(WindowMsg::Resized(sz.width, sz.height)))
        }
        #[cfg(not(target_arch = "wasm32"))]
        window::Event::Opened { scale_factor, .. } if !is_main => {
            Some(Message::OsWindow(OsWindowMsg::Scale(win_id, scale_factor)))
        }
        #[cfg(not(target_arch = "wasm32"))]
        window::Event::Rescaled(scale_factor) if !is_main => {
            Some(Message::OsWindow(OsWindowMsg::Scale(win_id, scale_factor)))
        }
        // The ribbon's arrows sit on whole physical pixels.
        window::Event::Opened {
            scale_factor, size, ..
        } => {
            crate::ui::icons::set_scale_factor(scale_factor);
            Some(Message::Window(WindowMsg::Opened(win_id, size.width, size.height)))
        }
        window::Event::Rescaled(scale_factor) => {
            crate::ui::icons::set_scale_factor(scale_factor);
            None
        }
        #[cfg(not(target_arch = "wasm32"))]
        window::Event::FileHovered(_) => {
            Some(Message::DocumentFile(DocumentFileMsg::FileHovered(win_id)))
        }
        #[cfg(not(target_arch = "wasm32"))]
        window::Event::FilesHoveredLeft => Some(Message::DocumentFile(
            DocumentFileMsg::FilesHoveredLeft(win_id),
        )),
        #[cfg(not(target_arch = "wasm32"))]
        window::Event::FileDropped(path) => {
            Some(Message::DocumentFile(DocumentFileMsg::FileDroppedOn(win_id, path)))
        }
        #[cfg(target_arch = "wasm32")]
        window::Event::FileDropped(path) => {
            Some(Message::DocumentFile(DocumentFileMsg::FileDropped(path)))
        }
        #[cfg(not(target_arch = "wasm32"))]
        window::Event::DragEntered {
            mime_types,
            position,
        } => Some(Message::Window(WindowMsg::DragEntered {
            window: win_id,
            mime_types,
            position,
        })),
        #[cfg(not(target_arch = "wasm32"))]
        window::Event::DragMoved(position) => {
            Some(Message::Window(WindowMsg::DragMoved {
                window: win_id,
                position,
            }))
        }
        #[cfg(not(target_arch = "wasm32"))]
        window::Event::DragLeft => {
            Some(Message::Window(WindowMsg::DragLeft(win_id)))
        }
        #[cfg(not(target_arch = "wasm32"))]
        window::Event::DragDropped {
            mime,
            data,
            position,
        } => Some(Message::Window(WindowMsg::DragDropped {
            window: win_id,
            mime,
            data,
            position,
        })),
        _ => None,
    }
}

/// A pallet's window dragged by its title bar: its raw pointer, which the
/// system keeps sending while the button is held, even outside it.
#[cfg(not(target_arch = "wasm32"))]
fn pallet_drag_event(ev: &iced::Event, win_id: window::Id) -> Option<Message> {
    use crate::ui::dock::DockMsg;
    match ev {
        iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
            Some(Message::Dock(DockMsg::WindowPointer(win_id, *position)))
        }
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
            crate::ui::ribbon::keytip_pointer_pressed();
            Some(Message::Dock(DockMsg::WindowRelease(win_id)))
        }
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Escape),
            ..
        }) => Some(Message::Dock(DockMsg::DragCancel)),
        _ => None,
    }
}

/// A key pressed in a window of its own.
#[cfg(not(target_arch = "wasm32"))]
fn own_window_key(
    win_id: window::Id,
    key: keyboard::Key,
    modifiers: keyboard::Modifiers,
    text: Option<&str>,
    repeat: bool,
    status: iced::event::Status,
) -> Option<Message> {
    use iced::event::Status;
    let name = match key {
        keyboard::Key::Character(ref value)
            if status == Status::Ignored
                && !repeat
                && !modifiers.control()
                && !modifiers.alt()
                && !modifiers.logo()
                && text.is_some_and(|s| s.eq_ignore_ascii_case(value.as_str()))
                && ["s", "n", "c"]
                    .iter()
                    .any(|s| value.eq_ignore_ascii_case(s)) =>
        {
            return Some(Message::OsWindow(OsWindowMsg::Key(win_id, value.to_ascii_uppercase())));
        }
        // Ctrl+A and F2 of a pallet's list (the Layer manager selects
        // every row, renames the current one); a text field keeps them.
        keyboard::Key::Character(ref value)
            if status == Status::Ignored
                && modifiers.command()
                && value.eq_ignore_ascii_case("a") =>
        {
            "CTRL+A"
        }
        keyboard::Key::Named(keyboard::key::Named::F2) if status == Status::Ignored => "F2",
        // An open drop-down list took it to close itself.
        keyboard::Key::Named(keyboard::key::Named::Escape)
            if status == Status::Captured
                && crate::ui::dropdown_list::take_dropdown_escape_captured() =>
        {
            return None;
        }
        keyboard::Key::Named(keyboard::key::Named::Escape) => "ESCAPE",
        // Not the repeats of a held key: the Enter that opened a dialog
        // must not answer it too.
        keyboard::Key::Named(keyboard::key::Named::Enter)
            if status == Status::Ignored && !repeat =>
        {
            "ENTER"
        }
        // A list's or a grid's arrow keys, with Shift for a list that
        // extends its selection; a focused text field keeps them.
        keyboard::Key::Named(
            named @ (keyboard::key::Named::ArrowUp
            | keyboard::key::Named::ArrowDown
            | keyboard::key::Named::ArrowLeft
            | keyboard::key::Named::ArrowRight),
        ) if status == Status::Ignored => {
            let arrow = match named {
                keyboard::key::Named::ArrowUp => "ARROWUP",
                keyboard::key::Named::ArrowDown => "ARROWDOWN",
                keyboard::key::Named::ArrowLeft => "ARROWLEFT",
                _ => "ARROWRIGHT",
            };
            if modifiers.shift() {
                return Some(Message::OsWindow(OsWindowMsg::Key(
                    win_id,
                    format!("SHIFT+{arrow}"),
                )));
            }
            arrow
        }
        // Tab and Shift+Tab step through a dialog's text fields; a
        // text editor that takes Tab keeps it.
        keyboard::Key::Named(keyboard::key::Named::Tab) if status == Status::Ignored => {
            if modifiers.shift() {
                "SHIFT+TAB"
            } else {
                "TAB"
            }
        }
        // A pallet's list in a window of its own (the External
        // References list detaches on Delete); a text field keeps it.
        keyboard::Key::Named(keyboard::key::Named::Delete) if status == Status::Ignored => {
            "DELETE"
        }
        _ => return None,
    };
    Some(Message::OsWindow(OsWindowMsg::Key(win_id, name.to_string())))
}

/// A key pressed in the main window or a document window: a typed character,
/// a list or history arrow, or a shortcut.
fn main_window_key(
    key: keyboard::Key,
    physical_key: keyboard::key::Physical,
    modifiers: keyboard::Modifiers,
    text: Option<&str>,
    repeat: bool,
    status: iced::event::Status,
    is_main: bool,
) -> Option<Message> {
    use iced::event::Status;
    if let Some(keytip) = crate::ui::ribbon::keytip_key_pressed(&key, modifiers, repeat) {
        return keytip;
    }
    // The focused field has taken the letter; the text editor on the
    // drawing also wants to know its key (#6368).
    if status == Status::Captured {
        if let Some((letter, key)) =
            crate::app::text_inline::arabic_key(text, &physical_key, modifiers.shift())
        {
            return Some(Message::TextInline(crate::ui::messages::TextInlineMsg::TypedKey(letter, key)));
        }
    }
    #[cfg(target_arch = "wasm32")]
    let accel = modifiers.command();
    // AltGr reaches Windows apps as Ctrl+Alt, and a macOS
    // layout types some characters with Option: when such a
    // chord produces a printable glyph (`@`, `<`, `{` on many
    // European layouts) it is typing, not a shortcut. (#1236)
    let types_glyph = text.is_some_and(|value| {
        !value.is_empty()
            && value
                .chars()
                .all(|ch| !ch.is_control() && !ch.is_whitespace())
    });
    let altgr = modifiers.control() && modifiers.alt();
    let mac_option = cfg!(target_os = "macos")
        && modifiers.alt()
        && !modifiers.control()
        && !modifiers.logo();
    let shortcut_modifier = (modifiers.control() || modifiers.alt() || modifiers.logo())
        && !(types_glyph && (altgr || mac_option));
    if !shortcut_modifier && status == Status::Ignored {
        if let Some(typed) = typed_text(physical_key, text) {
            return Some(Message::CommandLine(CommandLineMsg::AppendChar(typed)));
        }
    }
    let has_printable_text = text.is_some_and(|value| {
        !value.is_empty()
            && value
                .chars()
                .all(|ch| !ch.is_control() && !ch.is_whitespace())
    });
    let arrow = match &key {
        keyboard::Key::Named(keyboard::key::Named::ArrowUp) => Some(ArrowKey::Up),
        keyboard::Key::Named(keyboard::key::Named::ArrowDown) => Some(ArrowKey::Down),
        keyboard::Key::Named(keyboard::key::Named::ArrowLeft) => Some(ArrowKey::Left),
        keyboard::Key::Named(keyboard::key::Named::ArrowRight) => Some(ArrowKey::Right),
        _ => None,
    };
    if !has_printable_text && status == Status::Ignored {
        if let Some(direction) = arrow {
            return Some(Message::ArrowKeyPressed {
                direction,
                shortcut: shortcut_key_name(&key, modifiers)?,
                extend_selection: modifiers.shift(),
            });
        }
    }
    if !has_printable_text
        && status == Status::Captured
        && matches!(arrow, Some(ArrowKey::Up | ArrowKey::Down))
        && !crate::ui::dropdown_list::take_dropdown_arrow_captured()
    {
        return Some(Message::CommandLine(CommandLineMsg::ArrowProbe {
            direction: arrow?,
            extend_selection: modifiers.shift(),
        }));
    }
    // A focused web text field needs the browser clipboard;
    // drawing shortcuts only run for ignored C/V events.
    #[cfg(target_arch = "wasm32")]
    if accel && status == Status::Captured {
        if let keyboard::Key::Character(value) = &key {
            if value.eq_ignore_ascii_case("v") {
                return Some(Message::Web(WebMsg::FieldPaste));
            }
            if value.eq_ignore_ascii_case("c") {
                return Some(Message::Web(WebMsg::FieldCopy));
            }
        }
    }
    // With an input method open (Bopomofo, Pinyin, ...) a character key
    // arrives without text and the method hands what it composes to the
    // focused field; it is not a shortcut, so the field keeps focus (#2835).
    #[cfg(not(target_arch = "wasm32"))]
    if status == Status::Ignored
        && !shortcut_modifier
        && text.is_none_or(str::is_empty)
        && matches!(key, keyboard::Key::Character(_))
    {
        return None;
    }
    let shortcut = pressed_shortcut(&key, &physical_key, modifiers, shortcut_modifier)?;
    if shortcut == "ESCAPE"
        && status == Status::Captured
        && crate::ui::dropdown_list::take_dropdown_escape_captured()
    {
        return None;
    }
    // A text field used Ctrl+Z or Ctrl+Y for its own text.
    if status == Status::Captured
        && crate::ui::kit::undo_or_redo(&key, physical_key, modifiers).is_some()
        && crate::ui::kit::take_undo_captured()
    {
        return None;
    }
    if status == Status::Ignored || crate::app::shortcuts::is_global_key(&shortcut) {
        return Some(Message::Shortcut(ShortcutMsg::Pressed(shortcut)));
    }
    // Only in the main window: there one field at a time has the focus,
    // while a field of another window leaves the command line its own.
    if is_main && crate::app::shortcuts::is_text_chord(&shortcut) {
        return Some(Message::CommandLine(CommandLineMsg::ChordProbe(shortcut)));
    }
    // A text field captured the key. SPACE rebound away from
    // COMMANDSPACE still fires from the command line, but
    // only there: other fields keep typing spaces. This
    // closure is a plain fn, so the binding is read from a
    // flag and the focus is asked for in update. (#1710)
    (shortcut == "SPACE"
        && crate::app::shortcuts::SPACE_REBOUND_OFF_COMMANDSPACE
            .load(std::sync::atomic::Ordering::Relaxed))
    .then_some(Message::CommandLine(CommandLineMsg::SpaceProbe))
}

/// The text a key types into the command line, `None` for any other key.
fn typed_text(physical_key: keyboard::key::Physical, text: Option<&str>) -> Option<String> {
    // Any key that produces a printable glyph types it,
    // even when its logical key resolves to navigation
    // (NumLock-on Numpad8 / Numpad2 arrive as
    // ArrowUp / ArrowDown but still carry text "8" /
    // "2"). Checked before the Arrow / history arms so
    // those numpad digits aren't swallowed as history
    // navigation. Whitespace / control text (Space,
    // Enter, Tab) falls through to the named handlers.
    // The numpad decimal key emits the OS-layout separator
    // (a comma on German/European layouts), which the
    // coordinate parser rejects. Force it to a decimal point
    // from the physical key, independent of layout, unless the
    // user keeps the layout's character (Options › User
    // Preferences; there a comma separates coordinates, #3641).
    // A key an input method composes arrives without text: it is
    // the method's, and the focused field keeps it (#2835).
    if keypad_decimal_point()
        && text.is_some_and(|t| !t.is_empty())
        && matches!(
            physical_key,
            keyboard::key::Physical::Code(
                keyboard::key::Code::NumpadDecimal | keyboard::key::Code::NumpadComma
            )
        )
    {
        return Some(".".to_string());
    }
    text.filter(|t| !t.is_empty() && t.chars().all(|c| !c.is_control() && !c.is_whitespace()))
        .map(str::to_string)
}

/// The name of the pressed chord.
fn pressed_shortcut(
    key: &keyboard::Key,
    physical_key: &keyboard::key::Physical,
    modifiers: keyboard::Modifiers,
    shortcut_modifier: bool,
) -> Option<String> {
    // An input method (Bopomofo, Pinyin, ...) takes the key, so
    // Ctrl+9 arrives without a logical key, or as the layout's own
    // letter (Bopomofo's ㄞ on the 9 key): name the chord from the
    // key's place on the keyboard instead (#4321, #4904).
    let physical = || {
        physical_glyph(physical_key)
            .filter(|_| shortcut_modifier)
            .and_then(|glyph| shortcut_key_name(&glyph, modifiers))
    };
    match key {
        keyboard::Key::Character(value) if !value.is_ascii() => {
            physical().or_else(|| shortcut_key_name(key, modifiers))
        }
        // A keypad digit names its digit whatever the key reports
        // with Ctrl held (#5046). With NumLock off the key is its
        // navigation key (Ctrl+9 there is Ctrl+PageUp, #5327).
        _ if !matches!(key, keyboard::Key::Named(_))
            && matches!(physical_key, keyboard::key::Physical::Code(code) if format!("{code:?}").starts_with("Numpad")) =>
        {
            physical().or_else(|| shortcut_key_name(key, modifiers))
        }
        _ => shortcut_key_name(key, modifiers).or_else(physical),
    }
}

pub(super) fn hatch_pattern_key_event(
    event: iced::Event,
    status: iced::event::Status,
    _window: window::Id,
) -> Option<Message> {
    if !matches!(status, iced::event::Status::Captured) {
        return None;
    }
    let iced::Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) = event else {
        return None;
    };
    match key {
        keyboard::Key::Named(keyboard::key::Named::ArrowLeft) => {
            Some(Message::Prop(PropMsg::HatchPatternNavigate(-1)))
        }
        keyboard::Key::Named(keyboard::key::Named::ArrowRight) => {
            Some(Message::Prop(PropMsg::HatchPatternNavigate(1)))
        }
        keyboard::Key::Named(keyboard::key::Named::ArrowUp) => {
            Some(Message::Prop(PropMsg::HatchPatternNavigate(-2)))
        }
        keyboard::Key::Named(keyboard::key::Named::ArrowDown) => {
            Some(Message::Prop(PropMsg::HatchPatternNavigate(2)))
        }
        _ => None,
    }
}

pub(super) fn shortcut_capture_key_event(
    event: iced::Event,
    _status: iced::event::Status,
    _window: window::Id,
) -> Option<Message> {
    let iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event else {
        return None;
    };
    // Ignore bare modifier presses so holding Ctrl+Shift before the final
    // key doesn't end the capture early.
    if let keyboard::Key::Named(named) = &key {
        if matches!(
            named,
            keyboard::key::Named::Control
                | keyboard::key::Named::Shift
                | keyboard::key::Named::Alt
                | keyboard::key::Named::Super
                | keyboard::key::Named::Meta
        ) {
            return None;
        }
    }
    // Esc backs out of capture (and abandons an unfinished draft row) —
    // binding the ESCAPE key itself is still possible via SHORTCUTS SET.
    if matches!(key, keyboard::Key::Named(keyboard::key::Named::Escape)) {
        return Some(Message::Shortcut(ShortcutMsg::CaptureCancel));
    }
    shortcut_key_name(&key, modifiers).map(|v0| Message::Shortcut(ShortcutMsg::CaptureKey(v0)))
}

/// The letter or digit printed on a physical key (`KeyS` → `s`, `Digit9` → `9`).
fn physical_glyph(physical: &keyboard::key::Physical) -> Option<keyboard::Key> {
    let keyboard::key::Physical::Code(code) = physical else {
        return None;
    };
    let name = format!("{code:?}");
    let glyph = name
        .strip_prefix("Digit")
        .or_else(|| name.strip_prefix("Key"))
        // Ctrl+1 on the numeric keypad is Ctrl+1 too (#5046).
        .or_else(|| name.strip_prefix("Numpad"))
        .filter(|glyph| glyph.len() == 1)?;
    Some(keyboard::Key::Character(glyph.to_lowercase().as_str().into()))
}

fn shortcut_key_name(key: &keyboard::Key, modifiers: keyboard::Modifiers) -> Option<String> {
    let key = match key {
        keyboard::Key::Character(value) if !value.is_empty() => value.to_uppercase(),
        keyboard::Key::Named(named) => {
            let name = format!("{named:?}");
            match name.as_str() {
                "ArrowUp" => "UP".to_string(),
                "ArrowDown" => "DOWN".to_string(),
                "ArrowLeft" => "LEFT".to_string(),
                "ArrowRight" => "RIGHT".to_string(),
                "PageUp" => "PAGEUP".to_string(),
                "PageDown" => "PAGEDOWN".to_string(),
                "Enter" | "Space" | "Escape" | "Delete" | "Backspace" | "Tab" | "Home" | "End"
                | "Insert" => name.to_uppercase(),
                _ if name.starts_with('F') && name[1..].chars().all(|ch| ch.is_ascii_digit()) => {
                    name
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    let mut parts = Vec::with_capacity(5);
    if modifiers.control() {
        parts.push("CTRL".to_string());
    }
    if modifiers.logo() {
        parts.push("CMD".to_string());
    }
    if modifiers.alt() {
        parts.push("ALT".to_string());
    }
    if modifiers.shift() {
        parts.push("SHIFT".to_string());
    }
    parts.push(key);
    Some(parts.join("+"))
}

static KEYPAD_DECIMAL_POINT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);

/// Whether the numeric keypad's decimal key always types a decimal point
/// (`true`) or the character the keyboard layout gives it.
pub fn keypad_decimal_point() -> bool {
    KEYPAD_DECIMAL_POINT.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_keypad_decimal_point(on: bool) {
    KEYPAD_DECIMAL_POINT.store(on, std::sync::atomic::Ordering::Relaxed);
}
