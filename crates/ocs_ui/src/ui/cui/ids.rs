//! The IDs of a customization file's elements. Each starts with a prefix
//! that says what it is, then its name in CamelCase: `wsClassic`,
//! `tbDraw`, `mnFile`, `cmDefault`, `rtMyTools`, `rpLayers`; a toolbar's
//! alias is `TB_` and its name (`TB_Draw`). Commands are
//! named after what they run, in lower case with `_` between the words
//! (`zoom_in`). A file made elsewhere keeps the IDs it has.

/// The kind of element an ID belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdKind {
    Workspace,
    Toolbar,
    /// A pull-down menu or a submenu.
    Menu,
    /// A right-click menu.
    ShortcutMenu,
    RibbonTab,
    RibbonPanel,
}

impl IdKind {
    pub const ALL: [IdKind; 6] = [
        IdKind::Workspace,
        IdKind::Toolbar,
        IdKind::Menu,
        IdKind::ShortcutMenu,
        IdKind::RibbonTab,
        IdKind::RibbonPanel,
    ];

    /// The letters its IDs start with.
    pub fn prefix(self) -> &'static str {
        match self {
            IdKind::Workspace => "ws",
            IdKind::Toolbar => "tb",
            IdKind::Menu => "mn",
            IdKind::ShortcutMenu => "cm",
            IdKind::RibbonTab => "rt",
            IdKind::RibbonPanel => "rp",
        }
    }

    /// What it is called when no title gives it a name.
    fn fallback(self) -> &'static str {
        match self {
            IdKind::Workspace => "Workspace",
            IdKind::Toolbar => "Toolbar",
            IdKind::Menu => "Menu",
            IdKind::ShortcutMenu => "Menu",
            IdKind::RibbonTab => "Tab",
            IdKind::RibbonPanel => "Panel",
        }
    }
}

/// The kind `id` names by its prefix, followed by a capital or a digit.
pub fn kind_of(id: &str) -> Option<IdKind> {
    IdKind::ALL.into_iter().find(|kind| {
        id.strip_prefix(kind.prefix())
            .and_then(|rest| rest.chars().next())
            .is_some_and(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    })
}

/// `text` in CamelCase: each word starts with a capital, the rest as typed,
/// anything but letters and digits left out (`my  tools 2` → `MyTools2`).
pub fn camel(text: &str) -> String {
    let mut out = String::new();
    for word in text.split(|c: char| !c.is_alphanumeric()) {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.extend(chars);
        }
    }
    out
}

/// A new ID of `kind` named after `title` (`tb` + `My Toolbar` →
/// `tbMyToolbar`), with `2`, `3`… after it when `taken` holds it.
pub fn new_id(kind: IdKind, title: &str, taken: impl Fn(&str) -> bool) -> String {
    let name = match camel(title) {
        name if name.is_empty() => kind.fallback().to_string(),
        name => name,
    };
    numbered(&format!("{}{name}", kind.prefix()), "", taken)
}

/// A new command ID made from `text`: lower case, `_` between the words
/// (`Zoom In` → `zoom_in`), then `zoom_in_2`… when `taken` holds it.
pub fn new_command_id(text: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut base = String::new();
    for c in text.trim().chars() {
        if c.is_ascii_alphanumeric() {
            base.push(c.to_ascii_lowercase());
        } else if !base.is_empty() && !base.ends_with('_') {
            base.push('_');
        }
    }
    let base = base.trim_end_matches('_');
    let base = if base.is_empty() { "command" } else { base };
    numbered(base, "_", taken)
}

/// The alias that goes with toolbar ID `uid`: `TB_` and the rest of it
/// (`tbMyToolbar` → `TB_MyToolbar`).
pub fn toolbar_alias(uid: &str) -> String {
    let name = uid.strip_prefix(IdKind::Toolbar.prefix()).unwrap_or(uid);
    format!("TB_{name}")
}

/// The ID of the right-click menu with fixed name `alias` (`CMDEFAULT` →
/// `cmDefault`, `OBJECTS_LINE` → `cmObjectsLine`, the snap menu `POP0` →
/// `cmSnap`).
pub fn shortcut_menu_id(alias: &str) -> String {
    let alias = alias.trim();
    if alias.eq_ignore_ascii_case(super::shortcut::SNAP) {
        return "cmSnap".to_string();
    }
    let name = match alias.strip_prefix("CM") {
        Some(rest) if !rest.is_empty() => rest,
        _ => alias,
    };
    let words: Vec<String> = name
        .split('_')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let lower = word.to_ascii_lowercase();
            let mut chars = lower.chars();
            chars
                .next()
                .map(|first| first.to_ascii_uppercase().to_string() + chars.as_str())
                .unwrap_or_default()
        })
        .collect();
    format!("cm{}", words.concat())
}

/// `base`, or `base` + `sep` + `2`, `3`… whichever `taken` does not hold.
pub(super) fn numbered(base: &str, sep: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base}{sep}{n}"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| base.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_id_starts_with_its_kind_and_is_made_unique() {
        assert_eq!(
            new_id(IdKind::Toolbar, " My  toolbar ", |_| false),
            "tbMyToolbar"
        );
        assert_eq!(
            new_id(IdKind::RibbonPanel, "Mine", |id| id == "rpMine"),
            "rpMine2"
        );
        assert_eq!(new_id(IdKind::Workspace, "3D work", |_| false), "ws3DWork");
        assert_eq!(new_id(IdKind::RibbonTab, "  ", |_| false), "rtTab");
        assert_eq!(new_id(IdKind::Menu, "&Mine", |_| false), "mnMine");
        // Was `a_command_id_is_lower_case_with_underscores`.
        {
            assert_eq!(new_command_id("^C^C_ZOOM _E", |_| false), "c_c_zoom_e");
            assert_eq!(new_command_id("Zoom In", |_| false), "zoom_in");
            assert_eq!(new_command_id("zoom in", |id| id == "zoom_in"), "zoom_in_2");
            assert_eq!(new_command_id("--", |_| false), "command");
        }
        // Was `a_right_click_menu_id_comes_from_its_fixed_name`.
        {
            assert_eq!(shortcut_menu_id("CMDEFAULT"), "cmDefault");
            assert_eq!(shortcut_menu_id("GRIPS"), "cmGrips");
            assert_eq!(shortcut_menu_id("POP0"), "cmSnap");
            assert_eq!(shortcut_menu_id("OBJECTS_LINE"), "cmObjectsLine");
            assert_eq!(shortcut_menu_id("OBJECT_CIRCLE"), "cmObjectCircle");
        }
        // Was `the_kind_is_told_by_the_prefix`.
        {
            assert_eq!(kind_of("tbDraw"), Some(IdKind::Toolbar));
            assert_eq!(kind_of("ws3DModeling"), Some(IdKind::Workspace));
            assert_eq!(kind_of("cmDefault"), Some(IdKind::ShortcutMenu));
            assert_eq!(kind_of("mnFile"), Some(IdKind::Menu));
            assert_eq!(kind_of("table"), None);
            assert_eq!(kind_of("rpx"), None);
        }
        // Was `a_toolbar_alias_is_tb_and_its_name`.
        {
            assert_eq!(toolbar_alias("tbStyles"), "TB_Styles");
            assert_eq!(toolbar_alias("tbMyToolbar2"), "TB_MyToolbar2");
        }
        // Was `a_new_toolbar_gets_a_tb_id`.
        {
            let main = crate::ui::cui::CuiFile::default();
            let mut user = crate::ui::cui::CuiFile::default();
            let alias =
                crate::ui::cui::edit::append_toolbar(&mut user, &main, "My Bar").expect("made");
            assert_eq!(alias, "TB_MyBar");
            assert_eq!(user.toolbars[0].uid, "tbMyBar");
        }
        // Was `a_new_id_is_ws_and_the_name_made_unique`.
        {
            use crate::ui::cui::workspace::new_workspace_id;
            assert_eq!(new_workspace_id("asd asd", |_| false), "wsAsdAsd");
            assert_eq!(new_workspace_id("Test", |id| id == "wsTest"), "wsTest2");
        }
    }
}
