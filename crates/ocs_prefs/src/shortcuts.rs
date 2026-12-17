//! The key bindings a fresh profile ships with.

use std::collections::BTreeMap;

#[cfg(target_os = "macos")]
pub const ACCEL: &str = "CMD";
#[cfg(not(target_os = "macos"))]
pub const ACCEL: &str = "CTRL";

/// Bindings a platform expects of every application. Cmd+W closes the
/// active drawing there, so selection cycling rides Ctrl+W instead (#4113).
#[cfg(target_os = "macos")]
pub const PLATFORM_BINDINGS: &[(&str, &str)] = &[
    ("CMD+,", "OPTIONS"),
    ("CMD+W", "CLOSE"),
    ("CTRL+W", "TOGGLESELECTIONCYCLING"),
];
/// Ctrl+click is the right-click of a one-button macOS mouse, so only the
/// other platforms give Ctrl+right-click the snap menu. Ctrl+F4 closes the
/// active drawing, the document-window key there (#4418).
#[cfg(not(target_os = "macos"))]
pub const PLATFORM_BINDINGS: &[(&str, &str)] = &[
    ("CTRL+RIGHTCLICK", "SNAPMENU"),
    ("CTRL+F4", "CLOSE"),
    ("CTRL+W", "TOGGLESELECTIONCYCLING"),
];

/// Every active binding shipped with a fresh configuration. Values are command
/// names where possible; the small set of input actions is resolved below.
pub fn default_bindings() -> BTreeMap<String, String> {
    [
        ("F1".to_string(), "HELP"),
        ("F2".to_string(), "COMMANDHISTORY"),
        // The text window: the Command History pallet, which can go into a
        // window of its own.
        ("CTRL+F2".to_string(), "TEXTSCR"),
        ("F3".to_string(), "TOGGLEOSNAP"),
        ("F4".to_string(), "TOGGLE3DOSNAP"),
        ("F5".to_string(), "ISOPLANE"),
        ("F6".to_string(), "TOGGLEDUCS"),
        ("F7".to_string(), "GRID"),
        ("F8".to_string(), "ORTHO"),
        ("F9".to_string(), "SNAP"),
        ("F10".to_string(), "POLAR"),
        ("F11".to_string(), "OTRACK"),
        ("F12".to_string(), "DYNINPUT"),
        // F12 itself is Dynamic Input (as in the commercial solutions this
        // application mirrors), so the quad's master toggle rides the
        // nearest free seat beside it: Shift+F12.
        ("SHIFT+F12".to_string(), "QUADTOGGLE"),
        // Right-click with a modifier, the CUI mouse buttons (#3955).
        ("SHIFT+RIGHTCLICK".to_string(), "SNAPMENU"),
        // The next and the previous open drawing.
        ("CTRL+TAB".to_string(), "NEXTDRAWING"),
        ("CTRL+SHIFT+TAB".to_string(), "PREVDRAWING"),
        // The next and the previous layout tab of the drawing.
        (format!("{ACCEL}+PAGEDOWN"), "NEXTLAYOUT"),
        (format!("{ACCEL}+PAGEUP"), "PREVLAYOUT"),
        (format!("{ACCEL}+0"), "CLEANSCREEN"),
        (format!("{ACCEL}+9"), "COMMANDLINETOGGLE"),
        (format!("{ACCEL}+1"), "PROPERTIES"),
        (format!("{ACCEL}+K"), "HYPERLINK"),
        (format!("{ACCEL}+N"), "NEW"),
        (format!("{ACCEL}+O"), "OPEN"),
        (format!("{ACCEL}+P"), "PLOT"),
        (format!("{ACCEL}+R"), "NEXTVIEWPORT"),
        (format!("{ACCEL}+Q"), "QUIT"),
        (format!("{ACCEL}+S"), "SAVE"),
        (format!("{ACCEL}+SHIFT+S"), "SAVEAS"),
        (format!("{ACCEL}+Z"), "UNDO"),
        (format!("{ACCEL}+SHIFT+Z"), "REDO"),
        (format!("{ACCEL}+Y"), "REDO"),
        (format!("{ACCEL}+F"), "FIND"),
        (format!("{ACCEL}+A"), "SELECTALL"),
        (format!("{ACCEL}+C"), "COPYCLIP"),
        (format!("{ACCEL}+SHIFT+C"), "COPYBASE"),
        (format!("{ACCEL}+X"), "CUTCLIP"),
        (format!("{ACCEL}+SHIFT+X"), "CUTBASE"),
        (format!("{ACCEL}+V"), "PASTECLIP"),
        (format!("{ACCEL}+SHIFT+V"), "PASTEBLOCK"),
        // Group selection on and off (PICKSTYLE bit 1), as in AutoCAD.
        (format!("{ACCEL}+SHIFT+A"), "TOGGLEGROUPS"),
        (format!("{ACCEL}+H"), "TOGGLEGROUPS"),
        // Quick Properties on and off (#5043).
        (format!("{ACCEL}+SHIFT+P"), "QPTOGGLE"),
        ("ENTER".to_string(), "FINALIZE"),
        ("SPACE".to_string(), "COMMANDSPACE"),
        ("ESCAPE".to_string(), "CANCEL"),
        ("DELETE".to_string(), "DELETESELECTED"),
        ("BACKSPACE".to_string(), "BACKSPACE"),
        ("TAB".to_string(), "DYNTAB"),
        ("SHIFT+TAB".to_string(), "DYNTABPREV"),
        ("UP".to_string(), "HISTORYPREV"),
        ("DOWN".to_string(), "HISTORYNEXT"),
        ("LEFT".to_string(), "CARETLEFT"),
        ("RIGHT".to_string(), "CARETRIGHT"),
    ]
    .into_iter()
    .chain(
        PLATFORM_BINDINGS
            .iter()
            .map(|(key, action)| (key.to_string(), *action)),
    )
    .map(|(key, action)| (key, action.to_string()))
    .collect()
}
