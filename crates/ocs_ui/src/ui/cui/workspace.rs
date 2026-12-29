//! What a workspace holds besides its toolbars: the switch list with its
//! separators, the menus, ribbon tabs and panels it shows, and the commands
//! it runs when switched to.

/// The name a separator has in the switch list.
pub const SEPARATOR: &str = "--SEPARATOR--";

/// On, off, or left as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tristate {
    On,
    Off,
    #[default]
    Keep,
}

impl Tristate {
    pub const ALL: [Tristate; 3] = [Tristate::On, Tristate::Off, Tristate::Keep];

    pub fn of(on: bool) -> Tristate {
        if on {
            Tristate::On
        } else {
            Tristate::Off
        }
    }

    /// The value it sets; `None` leaves the current one.
    pub fn value(self) -> Option<bool> {
        match self {
            Tristate::On => Some(true),
            Tristate::Off => Some(false),
            Tristate::Keep => None,
        }
    }

    /// `on`/`off`/`ignore`, as the file's `MenuBar` and `ScrollBars` have it.
    pub fn on_off_key(self) -> &'static str {
        match self {
            Tristate::On => "on",
            Tristate::Off => "off",
            Tristate::Keep => "ignore",
        }
    }

    /// `yes`/`no`/`ignore`, as a panel's `Display` has it.
    pub fn yes_no_key(self) -> &'static str {
        match self {
            Tristate::On => "yes",
            Tristate::Off => "no",
            Tristate::Keep => "ignore",
        }
    }

    /// Any of the file's spellings; an empty or unknown one leaves it.
    pub fn from_key(key: &str) -> Tristate {
        match key.trim().to_ascii_lowercase().as_str() {
            "on" | "yes" | "true" | "1" => Tristate::On,
            "off" | "no" | "false" | "0" => Tristate::Off,
            _ => Tristate::Keep,
        }
    }
}

/// An entry of the switch list: a workspace by name, or a separator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WsListEntry {
    pub name: String,
    /// Whether the switch lists show it.
    pub display: bool,
}

impl WsListEntry {
    pub fn workspace(name: impl Into<String>) -> WsListEntry {
        WsListEntry {
            name: name.into(),
            display: true,
        }
    }

    pub fn separator() -> WsListEntry {
        WsListEntry::workspace(SEPARATOR)
    }

    pub fn is_separator(&self) -> bool {
        self.name == SEPARATOR
    }
}

/// A menu or ribbon tab a workspace shows, by the id it has in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WsRef {
    pub id: String,
    pub display: bool,
    /// A ribbon tab's panels the workspace names (to hide one), by id.
    pub panels: Vec<WsRef>,
}

impl WsRef {
    pub fn new(id: impl Into<String>) -> WsRef {
        WsRef {
            id: id.into(),
            display: true,
            panels: Vec::new(),
        }
    }
}

/// Where a panel goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelState {
    Floating,
    Top,
    Left,
    Bottom,
    Right,
}

impl PanelState {
    pub const ALL: [PanelState; 5] = [
        PanelState::Floating,
        PanelState::Top,
        PanelState::Left,
        PanelState::Bottom,
        PanelState::Right,
    ];

    pub fn key(self) -> &'static str {
        match self {
            PanelState::Floating => "floating",
            PanelState::Top => "top",
            PanelState::Left => "left",
            PanelState::Bottom => "bottom",
            PanelState::Right => "right",
        }
    }

    pub fn from_key(key: &str) -> Option<PanelState> {
        Self::ALL
            .into_iter()
            .find(|s| s.key().eq_ignore_ascii_case(key.trim()))
    }
}

/// A panel a workspace opens, closes or places (the file's `WSESW`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WsPanel {
    /// The file's `ClassName` (`PROPERTIES`, `LAYERS`, …).
    pub id: String,
    pub title: String,
    /// Show, hide, or leave as it is.
    pub display: Tristate,
    /// Where it goes; `None` leaves it.
    pub state: Option<PanelState>,
    /// The side's stack it is in (`LDOCK`, `RDOCK`).
    pub stack: String,
    /// Its place in the side's icon strip.
    pub order: Option<u32>,
    /// OCS's group on the side (`OcsGroup`); see `palette_layout`.
    pub group: Option<u32>,
    pub dock_width: Option<f32>,
    pub dock_height: Option<f32>,
    pub dock_x: Option<f32>,
    pub dock_y: Option<f32>,
    /// The floating frame.
    pub float_x: Option<f32>,
    pub float_y: Option<f32>,
    pub float_width: Option<f32>,
    pub float_height: Option<f32>,
    /// Attributes this version does not use, kept for the next save.
    pub attrs: Vec<(String, String)>,
}

/// A docked group's settings (the file's `WSESWStack`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WsStack {
    pub id: String,
    /// The panel in front.
    pub active: String,
    pub collapse: String,
}

/// The id a new workspace called `name` gets: `ws` and its words in
/// CamelCase, made unique against `taken`.
pub fn new_workspace_id(name: &str, taken: impl Fn(&str) -> bool) -> String {
    super::ids::new_id(super::ids::IdKind::Workspace, name, taken)
}

/// The command id an On Switch entry refers to, without the group in
/// front (`OTHER.line` → `line`).
pub fn command_of_ref<'a>(reference: &'a str, group: &str) -> &'a str {
    let reference = reference.trim();
    match reference.split_once('.') {
        Some((head, rest)) if !group.is_empty() && head.eq_ignore_ascii_case(group) => rest,
        _ => reference,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_spellings_of_on_off_and_leave() {
        assert_eq!(Tristate::from_key("on"), Tristate::On);
        assert_eq!(Tristate::from_key("no"), Tristate::Off);
        assert_eq!(Tristate::from_key("ignore"), Tristate::Keep);
        assert_eq!(Tristate::from_key(""), Tristate::Keep);
    }

    #[test]
    fn an_on_switch_reference_drops_its_group() {
        assert_eq!(
            command_of_ref("OTHER.gc_coincident", "OTHER"),
            "gc_coincident"
        );
        assert_eq!(command_of_ref("line", "OCS"), "line");
    }
}

/// An entry of the workspace switch lists (the Quick Access Toolbar's,
/// the status bar's gear, the toolbars' menu): a workspace, or a
/// separator when `name` is empty.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SwitchItem {
    /// The workspace's name; empty for a separator.
    pub name: String,
    /// The name as shown.
    pub title: String,
    /// Its description, shown as a tooltip.
    pub description: String,
}

impl SwitchItem {
    /// A line between workspaces.
    pub fn is_separator(&self) -> bool {
        self.name.is_empty()
    }
}
