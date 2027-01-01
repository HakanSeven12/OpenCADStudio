//! Status-bar customization — which toggle pills are shown on the bar.
//!
//! The customization menu (opened from the bar's far-right handle) lists every
//! pill with a check mark next to the ones currently shown. Toggling a row
//! adds or removes that pill from the bar. The choice is persisted so it
//! survives across sessions.

use rustc_hash::FxHashSet as HashSet;
use serde::{Deserialize, Serialize};

/// Identifies a toggleable status-bar pill.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum StatusPill {
    SpaceMouse,
    Coords,
    Grid,
    Snap,
    Ortho,
    Lwt,
    Polar,
    Dyn,
    Otrack,
    Ducs,
    Osnap,
    Quad,
    Space,
    Scale,
    AnnoVisibility,
    AnnoAutoAdd,
    VpScaleSync,
    VpLock,
    Units,
    Geo,
    Transparency,
    Isolate,
    QuickProps,
    RolloverTips,
    SelFilter,
    SelCycle,
    /// Press and drag selects with a lasso (PICKAUTO bit 4, #5061).
    Lasso,
    Vp,
    ViewDirection,
    VisualStyle,
    Workspace,
    CleanScreen,
}

impl StatusPill {
    /// Every pill, in status-bar display order. Drives both the bar layout and
    /// the customization menu.
    pub const ALL: &'static [StatusPill] = &[
        StatusPill::SpaceMouse,
        StatusPill::Coords,
        StatusPill::Grid,
        StatusPill::Snap,
        StatusPill::Ortho,
        StatusPill::Lwt,
        StatusPill::Polar,
        StatusPill::Dyn,
        StatusPill::Otrack,
        StatusPill::Ducs,
        StatusPill::Osnap,
        StatusPill::Quad,
        StatusPill::Space,
        StatusPill::Scale,
        StatusPill::AnnoVisibility,
        StatusPill::AnnoAutoAdd,
        StatusPill::VpScaleSync,
        StatusPill::VpLock,
        StatusPill::Units,
        StatusPill::Geo,
        StatusPill::Transparency,
        StatusPill::Isolate,
        StatusPill::QuickProps,
        StatusPill::RolloverTips,
        StatusPill::SelFilter,
        StatusPill::SelCycle,
        StatusPill::Lasso,
        StatusPill::Vp,
        StatusPill::ViewDirection,
        StatusPill::VisualStyle,
        StatusPill::Workspace,
        StatusPill::CleanScreen,
    ];

    /// Stable identifier used for persistence.
    pub fn id(self) -> &'static str {
        match self {
            StatusPill::SpaceMouse => "spacemouse",
            StatusPill::Coords => "coords",
            StatusPill::Grid => "grid",
            StatusPill::Snap => "snap",
            StatusPill::Ortho => "ortho",
            StatusPill::Lwt => "lwt",
            StatusPill::Polar => "polar",
            StatusPill::Dyn => "dyn",
            StatusPill::Otrack => "otrack",
            StatusPill::Ducs => "ducs",
            StatusPill::Osnap => "osnap",
            StatusPill::Quad => "quad",
            StatusPill::Space => "space",
            StatusPill::Scale => "scale",
            StatusPill::AnnoVisibility => "anno_visibility",
            StatusPill::AnnoAutoAdd => "anno_auto_add",
            StatusPill::VpScaleSync => "vp_scale_sync",
            StatusPill::VpLock => "vp_lock",
            StatusPill::Units => "units",
            StatusPill::Geo => "gis_coordinates",
            StatusPill::Transparency => "transparency",
            StatusPill::Isolate => "isolate",
            StatusPill::QuickProps => "quickprops",
            StatusPill::RolloverTips => "rollovertips",
            StatusPill::SelFilter => "selfilter",
            StatusPill::SelCycle => "selcycle",
            StatusPill::Lasso => "lasso",
            StatusPill::Vp => "vp",
            StatusPill::ViewDirection => "view_direction",
            StatusPill::VisualStyle => "visual_style",
            StatusPill::Workspace => "workspace",
            StatusPill::CleanScreen => "cleanscreen",
        }
    }

    /// Label shown in the customization menu.
    pub fn label(self) -> &'static str {
        match self {
            StatusPill::SpaceMouse => "SpaceMouse",
            StatusPill::Coords => "Coordinates",
            StatusPill::Grid => "Grid",
            StatusPill::Snap => "Snap",
            StatusPill::Ortho => "Ortho Mode",
            StatusPill::Lwt => "Show Lineweight",
            StatusPill::Polar => "Polar Tracking",
            StatusPill::Dyn => "Dynamic Input",
            StatusPill::Otrack => "Object Snap Tracking",
            StatusPill::Ducs => "Dynamic UCS",
            StatusPill::Osnap => "Object Snap",
            StatusPill::Quad => "Quad Cursor Menu",
            StatusPill::Space => "Model/Paper Space",
            StatusPill::Scale => "Annotation Scale",
            StatusPill::AnnoVisibility => "Show Annotation Objects",
            StatusPill::AnnoAutoAdd => "Automatically Add Scales",
            StatusPill::VpScaleSync => "Viewport / Annotation Scale Sync",
            StatusPill::VpLock => "Lock/Unlock Viewport",
            StatusPill::Units => "Drawing Units",
            StatusPill::Geo => "GIS Coordinates",
            StatusPill::Transparency => "Show Transparency",
            StatusPill::Isolate => "Isolate Objects",
            StatusPill::QuickProps => "Quick Properties",
            StatusPill::RolloverTips => "Rollover Tips",
            StatusPill::SelFilter => "Selection Filtering",
            StatusPill::SelCycle => "Selection Cycling",
            StatusPill::Lasso => "Allow Press and Drag for Lasso",
            StatusPill::Vp => "Viewport Count",
            StatusPill::ViewDirection => "View Direction",
            StatusPill::VisualStyle => "Visual Style",
            StatusPill::Workspace => "Workspace Switching",
            StatusPill::CleanScreen => "Clean Screen",
        }
    }
}

/// Tracks which pills the user has hidden. Serialized as the "statusbar" section
/// of the app config (`app::config`).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatusBarConfig {
    hidden: HashSet<StatusPill>,
    /// The workspace's name beside the Workspace Switching gear.
    pub workspace_label: bool,
    /// The revision of the default set this bar has been given. A file saved
    /// before the field existed reads as 0, not as the struct's default.
    #[serde(default)]
    defaults_revision: u32,
}

/// Raise when more pills become hidden by default, and hide them in `migrate`.
const DEFAULTS_REVISION: u32 = 1;

/// Hidden from revision 1 on. All but the last two repeat what the viewport
/// controls bar and the ViewCube already offer; the pills are for those who
/// hide these (#3181).
const HIDDEN_SINCE_1: [StatusPill; 6] = [
    StatusPill::Grid,
    StatusPill::Snap,
    StatusPill::VisualStyle,
    StatusPill::ViewDirection,
    StatusPill::Quad,
    StatusPill::Lasso,
];

impl Default for StatusBarConfig {
    /// The out-of-the-box bar: a few informational / niche pills are hidden by
    /// default to keep it uncluttered, and the user turns them on from the
    /// customization (⚙) menu if wanted. The mode toggles that matter most
    /// (Ortho, Polar, Otrack, Osnap, …) stay visible.
    fn default() -> Self {
        let hidden = [
            StatusPill::Coords,
            StatusPill::Lwt,
            StatusPill::Dyn,
            StatusPill::Space,
            StatusPill::Units,
            StatusPill::Transparency,
            StatusPill::SelCycle,
            StatusPill::Vp,
        ]
        .into_iter()
        .chain(HIDDEN_SINCE_1)
        .collect();
        Self {
            hidden,
            workspace_label: false,
            defaults_revision: DEFAULTS_REVISION,
        }
    }
}

impl StatusBarConfig {
    /// Hide, once, the pills that became hidden by default after this bar was
    /// saved. One turned back on afterwards stays on.
    pub fn migrate(&mut self) {
        if self.defaults_revision < 1 {
            self.hidden.extend(HIDDEN_SINCE_1);
        }
        self.defaults_revision = self.defaults_revision.max(DEFAULTS_REVISION);
    }

    pub fn is_visible(&self, pill: StatusPill) -> bool {
        !self.hidden.contains(&pill)
    }

    /// Flip a pill's visibility. Persistence is handled by the caller via the
    /// consolidated app config (`save_config`).
    pub fn toggle(&mut self, pill: StatusPill) {
        if !self.hidden.remove(&pill) {
            self.hidden.insert(pill);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visual_style_pill_is_offered_and_starts_hidden() {
        assert!(StatusPill::ALL.contains(&StatusPill::VisualStyle));
        assert_eq!(StatusPill::VisualStyle.id(), "visual_style");
        assert_eq!(StatusPill::VisualStyle.label(), "Visual Style");

        let mut config = StatusBarConfig::default();
        assert!(!config.is_visible(StatusPill::VisualStyle));
        config.toggle(StatusPill::VisualStyle);
        assert!(config.is_visible(StatusPill::VisualStyle));
    }

    #[test]
    fn pill_ids_are_unique() {
        let ids: HashSet<&str> = StatusPill::ALL.iter().map(|pill| pill.id()).collect();
        assert_eq!(ids.len(), StatusPill::ALL.len());
    }
}
