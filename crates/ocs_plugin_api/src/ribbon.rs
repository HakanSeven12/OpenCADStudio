//! Ribbon description types — the plain-data vocabulary a [`CadModule`] uses to
//! declare its tab. No UI-framework dependency: the host renders these.

pub mod owned;

// ── Events ────────────────────────────────────────────────────────────────

/// Events a module tool can emit to the host application.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum ModuleEvent {
    /// Fire a named CAD command (e.g. "LINE", "CIRCLE").
    Command(String),
    /// Open the OS file dialog.
    OpenFileDialog,
    /// Remove all loaded models from the scene.
    #[allow(dead_code)]
    ClearModels,
    /// Put the active viewport in a named visual style.
    ///
    /// The name is one of the render modes the viewport can be drawn in:
    /// `WIREFRAME2D`, `WIREFRAME3D`, `HIDDENLINE`, `FLATSHADED`,
    /// `GOURAUDSHADED`, `FLATSHADEDWITHEDGES`, `GOURAUDSHADEDWITHEDGES`
    /// (case-insensitive). The host resolves it against the same list its own
    /// ribbon and commands read, so an add-on offers exactly the styles the
    /// application does. An unknown name is reported and nothing changes.
    SetVisualStyle(String),
    /// Toggle the layer manager panel.
    ToggleLayers,
    /// Ask the host to open a native file picker. On selection the host
    /// dispatches `"<command> <path>"` back to the plugin (full original case,
    /// bypassing the command line so case-sensitive paths/args survive); on
    /// cancel nothing happens. Lets an add-on import files without owning any
    /// dialog UI.
    PluginFileDialog {
        /// Plugin command to dispatch with the chosen path appended.
        command: String,
        /// Dialog window title.
        title: String,
        /// Human label for the file-type filter (e.g. "PNEZD Points").
        filter_name: String,
        /// Accepted extensions, without the dot (e.g. `["csv", "txt"]`).
        extensions: Vec<String>,
    },
    /// Ask the host to open a native folder picker (API v30). On selection the
    /// host dispatches `"<command> <folder>"` back to the plugin, exactly as
    /// for [`ModuleEvent::PluginFileDialog`]; on cancel nothing happens. Lets
    /// an add-on work on a whole folder (a project, a batch of drawings).
    /// Appended so older variants keep their wire index; a v29 host cannot
    /// decode it, so a plugin that sends it declares v30.
    PluginFolderDialog {
        /// Plugin command to dispatch with the chosen folder appended.
        command: String,
        /// Dialog window title.
        title: String,
    },
}

// ── Data types ────────────────────────────────────────────────────────────

/// Icon source for a ribbon tool button.
#[derive(Clone, Copy)]
pub enum IconKind {
    /// Unicode glyph rendered as text (fast, no file needed).
    Glyph(&'static str),
    /// Raw SVG bytes embedded at compile time via `include_bytes!`.
    Svg(&'static [u8]),
}

/// A single tool button shown in the ribbon.
#[derive(Clone)]
pub struct ToolDef {
    /// Unique command id, e.g. "LINE".
    pub id: &'static str,
    /// Short label shown under the icon.
    pub label: &'static str,
    /// Icon — either a unicode glyph or embedded SVG bytes.
    pub icon: IconKind,
    /// Event emitted when the tool is clicked.
    pub event: ModuleEvent,
}

/// One item in a ribbon group — plain button or dropdown, in small
/// (1-row), medium (half the panel) or large (3-row) size.
#[derive(Clone)]
pub enum RibbonItem {
    /// 1-row button — icon only, no label.
    Tool(ToolDef),
    /// 1-row button — icon and label.
    LabeledTool(ToolDef),
    /// 3-row button — icon + label below; full ribbon height.
    LargeTool(ToolDef),
    /// 1-row dropdown — icon + ▾ on right, no label.
    Dropdown {
        id: &'static str,
        icon: IconKind,
        items: Vec<(&'static str, &'static str, IconKind)>,
        default: &'static str,
    },
    /// 1-row split dropdown — icon and fixed label, plus a menu arrow. With an
    /// empty `default` the face opens the list too and keeps its own icon: it
    /// does not follow the item chosen.
    LabeledDropdown {
        id: &'static str,
        label: &'static str,
        icon: IconKind,
        items: Vec<(&'static str, &'static str, IconKind)>,
        default: &'static str,
    },
    /// 3-row dropdown — icon + label + ▾ below label; full ribbon height.
    LargeDropdown {
        id: &'static str,
        label: &'static str,
        icon: IconKind,
        items: Vec<(&'static str, &'static str, IconKind)>,
        default: &'static str,
    },
    /// Explicit columns of small icon-only buttons.
    ToolGrid { columns: Vec<Vec<ToolDef>> },
    /// Layer combo + two rows of small tools below.
    /// row2: operates on the layer of a selected object (off/freeze/lock/make-current)
    /// row3: all-layers operations + match (on/thaw/unlock/match)
    LayerComboGroup {
        row2: Vec<ToolDef>,
        row3: Vec<ToolDef>,
    },
    /// Match Properties (large button) + Color / Linetype / Lineweight combos on the right.
    PropertiesGroup { match_prop: ToolDef },
    /// A style selector combobox (text / dim / mleader / table style) with
    /// optional small tool rows below it.
    StyleComboGroup {
        /// Which style domain this combo controls.
        style_key: StyleKey,
        /// Unique dropdown id (must be unique across the ribbon).
        combo_id: &'static str,
        /// Optional command to run when the user opens the style manager.
        manager_cmd: Option<&'static str>,
        /// Small tool rows rendered below the combo (0–2 rows).
        rows: Vec<Vec<ToolDef>>,
    },
    /// Medium button (API v117): a 24 px icon, two rows in the height of a
    /// large button. With `show_label` its name stands beside the icon.
    MediumTool { tool: ToolDef, show_label: bool },
    /// Medium split dropdown (API v117): [`RibbonItem::LabeledDropdown`] in
    /// the size of a [`RibbonItem::MediumTool`]. Without `show_label` only the
    /// icon and the menu arrow show; the label still names it in lists.
    MediumDropdown {
        id: &'static str,
        label: &'static str,
        icon: IconKind,
        items: Vec<(&'static str, &'static str, IconKind)>,
        default: &'static str,
        show_label: bool,
    },
}

/// A [`RibbonItem::LargeDropdown`] label that shows the icon and name of the
/// item last chosen, which the face then runs.
pub const FOLLOW_CHOSEN: &str = "\u{1}";

/// Identifies which style list a `StyleComboGroup` refers to.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum StyleKey {
    TextStyle,
    DimStyle,
    MLeaderStyle,
    TableStyle,
}

impl From<ToolDef> for RibbonItem {
    fn from(t: ToolDef) -> Self {
        RibbonItem::Tool(t)
    }
}

/// A named group of tool buttons shown together in the ribbon.
#[derive(Clone)]
pub struct RibbonGroup {
    pub title: &'static str,
    pub tools: Vec<RibbonItem>,
}

// ── Trait ─────────────────────────────────────────────────────────────────

/// A CAD module owns a set of ribbon groups shown when its tab is active.
/// Each module is a stateless unit struct — all UI state lives in Ribbon.
pub trait CadModule: Send + Sync {
    #[allow(dead_code)]
    fn id(&self) -> &'static str;
    fn title(&self) -> &'static str;
    fn ribbon_groups(&self) -> &[RibbonGroup];
}

/// One extra ribbon tab of a plugin (API v27), see
/// [`crate::BuiltinPlugin::ribbon_tabs`]. The module's `id` must be unique
/// within the plugin.
pub struct RibbonTab {
    pub module: Box<dyn CadModule>,
    /// `Some`: a contextual tab, shown only while the selection matches.
    pub contextual: Option<ContextualTab>,
}

/// When a contextual tab is shown: some selected entity carries an XDATA
/// record of application `xdata_app`, and, when `value_prefix` is set, that
/// record holds a string value starting with it (`"CIVIL-CLASS:CORRIDOR"`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ContextualTab {
    pub xdata_app: String,
    pub value_prefix: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The v30 folder picker is appended: earlier events keep their wire
    /// index, and the new one round-trips with its command and title.
    #[test]
    fn plugin_folder_dialog_v30_is_appended() {
        let index = |event: &ModuleEvent| {
            let bytes = bincode::serialize(event).expect("serialize");
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        };
        let file = ModuleEvent::PluginFileDialog {
            command: "EX_IMPORT".into(),
            title: "Import".into(),
            filter_name: "CSV".into(),
            extensions: vec!["csv".into()],
        };
        let folder = ModuleEvent::PluginFolderDialog {
            command: "EX_PROJECT".into(),
            title: "Project folder".into(),
        };
        assert_eq!(index(&ModuleEvent::ToggleLayers), 4);
        assert_eq!(index(&file), 5);
        assert_eq!(index(&folder), 6);
        let bytes = bincode::serialize(&folder).expect("serialize");
        match bincode::deserialize::<ModuleEvent>(&bytes).expect("deserialize") {
            ModuleEvent::PluginFolderDialog { command, title } => {
                assert_eq!((command.as_str(), title.as_str()), ("EX_PROJECT", "Project folder"));
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

}
