//! Host-side extras of ribbon panels: the "more tools" slide-out under a
//! panel's title and the panel's dialog launcher, keyed by the panel key the
//! host derives from a `RibbonGroup`, so the plugin API stays unchanged.
//!
//! Only the kinds live here; the extras of the panels that come with OCS are
//! read from the shipped customization file (`ocs_ui::ui::ribbon::extras`).

use crate::modules::{IconKind, RibbonItem, ToolDef};

/// The stable key of the panel `title` on the tab of module `module_id`.
pub fn panel_key(module_id: &str, title: &str) -> String {
    format!("{module_id}/{title}")
}

/// How a slide-out shows its tools.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    /// Rows of icon buttons.
    Grid,
    /// The icon buttons, then the xref fading switch and amount.
    Reference,
    /// The plot style and the transparency, then the icon buttons.
    Properties,
    /// The icon buttons, then the list of layers new text goes on.
    TextLayer,
    /// No buttons: the Text Editor's oblique angle, tracking and width
    /// factor boxes.
    TextEditorFormat,
    /// No buttons: the list of the layer new centre marks and lines go on.
    CenterLayer,
}

/// A slide-out tool: a plain button, or a split button as the panels have.
pub struct MoreTool {
    /// The button, or the first tool of the split button's list.
    pub tool: ToolDef,
    pub split: Option<RibbonItem>,
    /// Shows its name after its picture (a small button with text).
    pub labelled: bool,
}

impl MoreTool {
    pub fn command(&self) -> &'static str {
        self.tool.id
    }

    /// The tools in its list, the first one included; none for a button.
    pub fn list(&self) -> &[(&'static str, &'static str, IconKind)] {
        match &self.split {
            Some(
                RibbonItem::Dropdown { items, .. }
                | RibbonItem::LabeledDropdown { items, .. }
                | RibbonItem::LargeDropdown { items, .. }
                | RibbonItem::MediumDropdown { items, .. },
            ) => items,
            _ => &[],
        }
    }

    /// The dropdown id of its list.
    pub fn list_id(&self) -> Option<&'static str> {
        match &self.split {
            Some(
                RibbonItem::Dropdown { id, .. }
                | RibbonItem::LabeledDropdown { id, .. }
                | RibbonItem::LargeDropdown { id, .. }
                | RibbonItem::MediumDropdown { id, .. },
            ) => Some(id),
            _ => None,
        }
    }

    /// Every command it runs: the button's, or the list's.
    pub fn commands(&self) -> impl Iterator<Item = &'static str> + '_ {
        let own = self.split.is_none().then(|| self.command());
        own.into_iter()
            .chain(self.list().iter().map(|(cmd, _, _)| *cmd))
    }

    /// Whether the slide-out lights this tool: it or one in its list runs.
    pub fn is_active(&self, active_tool: Option<&str>) -> bool {
        active_tool.is_some_and(|active| self.commands().any(|cmd| cmd == active))
    }
}

/// A titled run of slide-out tools.
pub struct MoreGroup {
    /// Labels the group once a slide-out has more than one.
    pub title: &'static str,
    pub tools: Vec<MoreTool>,
}

/// What a panel offers beyond its own tools.
pub struct PanelExtras {
    /// The slide-out's tool groups.
    pub more: Vec<MoreGroup>,
    /// The command the panel's dialog launcher runs.
    pub dialog: Option<&'static str>,
    /// What the launcher's tooltip calls the dialog.
    pub dialog_label: &'static str,
    /// The key tip anchor of the dialog launcher.
    pub launcher: &'static str,
    /// The panel key.
    pub key: &'static str,
    /// The slide-out's dropdown id, which key tips and anchors are keyed on.
    pub id: &'static str,
    pub layout: Layout,
}

impl PanelExtras {
    /// The title of the panel.
    pub fn title(&self) -> &'static str {
        self.key
            .split_once('/')
            .map_or(self.key, |(_, title)| title)
    }

    /// Every slide-out tool, in display order.
    pub fn tools(&self) -> impl Iterator<Item = &MoreTool> {
        self.more.iter().flat_map(|group| &group.tools)
    }

    /// Whether the panel has a slide-out: tools, or a list of its own.
    pub fn has_slide_out(&self) -> bool {
        self.tools().next().is_some()
            || matches!(
                self.layout,
                Layout::Properties
                    | Layout::TextLayer
                    | Layout::CenterLayer
                    | Layout::TextEditorFormat
            )
    }
}

// The key tip anchors of the dialog launchers (`PanelExtras::launcher`).
/// The Reference panel's corner arrow.
pub const XREF_LAUNCHER: &str = "XREF_LAUNCHER";
/// The Text panel's corner arrow (Text Style).
pub const TEXT_LAUNCHER: &str = "TEXT_LAUNCHER";
/// The Text Editor's Paragraph and Spell Check launchers.
pub const MTED_PARAGRAPH_LAUNCHER: &str = "MTED_PARAGRAPH_LAUNCHER";
pub const MTED_SPELL_LAUNCHER: &str = "MTED_SPELL_LAUNCHER";
/// The Dimensions panel's corner arrow (Dimension Style).
pub const DIMENSION_LAUNCHER: &str = "DIMENSION_LAUNCHER";
/// The Leaders panel's corner arrow (Multileader Style).
pub const LEADER_LAUNCHER: &str = "LEADER_LAUNCHER";
/// Annotate > Tables: the corner arrow to the table styles.
pub const TABLE_LAUNCHER: &str = "TABLE_LAUNCHER";

pub const REFERENCE_ID: &str = "reference_extension";
pub const CENTERLINES_ID: &str = "centerlines_extension";
