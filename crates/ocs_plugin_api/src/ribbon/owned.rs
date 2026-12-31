//! Owned, serializable versions of the ribbon vocabulary for IPC.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::ribbon::{CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, StyleKey, ToolDef};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OwnedToolDef {
    pub id: String,
    pub label: String,
    pub icon: OwnedIconKind,
    pub event: ModuleEvent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OwnedIconKind {
    Glyph(String),
    Svg(Vec<u8>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum OwnedRibbonItem {
    Tool(OwnedToolDef),
    LabeledTool(OwnedToolDef),
    LargeTool(OwnedToolDef),
    Dropdown {
        id: String,
        icon: OwnedIconKind,
        items: Vec<(String, String, OwnedIconKind)>,
        default: String,
    },
    LabeledDropdown {
        id: String,
        label: String,
        icon: OwnedIconKind,
        items: Vec<(String, String, OwnedIconKind)>,
        default: String,
    },
    LargeDropdown {
        id: String,
        label: String,
        icon: OwnedIconKind,
        items: Vec<(String, String, OwnedIconKind)>,
        default: String,
    },
    ToolGrid {
        columns: Vec<Vec<OwnedToolDef>>,
    },
    LayerComboGroup {
        row2: Vec<OwnedToolDef>,
        row3: Vec<OwnedToolDef>,
    },
    PropertiesGroup {
        match_prop: OwnedToolDef,
    },
    StyleComboGroup {
        style_key: StyleKey,
        combo_id: String,
        manager_cmd: Option<String>,
        rows: Vec<Vec<OwnedToolDef>>,
    },
    // Appended in API v117: earlier items keep their wire index.
    MediumTool {
        tool: OwnedToolDef,
        show_label: bool,
    },
    MediumDropdown {
        id: String,
        label: String,
        icon: OwnedIconKind,
        items: Vec<(String, String, OwnedIconKind)>,
        default: String,
        show_label: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OwnedRibbonGroup {
    pub title: String,
    pub tools: Vec<OwnedRibbonItem>,
}

/// Wire form of [`crate::ribbon::RibbonTab`] (API v27).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OwnedRibbonTab {
    pub id: String,
    pub title: String,
    pub groups: Vec<OwnedRibbonGroup>,
    pub contextual: Option<crate::ribbon::ContextualTab>,
}

impl From<&crate::ribbon::RibbonTab> for OwnedRibbonTab {
    fn from(tab: &crate::ribbon::RibbonTab) -> Self {
        Self {
            id: tab.module.id().to_string(),
            title: tab.module.title().to_string(),
            groups: tab.module.ribbon_groups().iter().map(OwnedRibbonGroup::from).collect(),
            contextual: tab.contextual.clone(),
        }
    }
}

impl OwnedRibbonGroup {
    /// Every command id a user could invoke from this group's tools. The host
    /// feeds these into the command-line autocomplete so a loaded plugin's
    /// commands are discoverable by typing, not just via ribbon buttons (#272).
    pub fn command_ids(&self) -> Vec<String> {
        let mut out = Vec::new();
        for item in &self.tools {
            collect_item_command_ids(item, &mut out);
        }
        out
    }
}

fn push_tool_command(tool: &OwnedToolDef, out: &mut Vec<String>) {
    if let ModuleEvent::Command(cmd) = &tool.event {
        out.push(cmd.clone());
    }
}

fn collect_item_command_ids(item: &OwnedRibbonItem, out: &mut Vec<String>) {
    match item {
        OwnedRibbonItem::Tool(t)
        | OwnedRibbonItem::LabeledTool(t)
        | OwnedRibbonItem::LargeTool(t)
        | OwnedRibbonItem::MediumTool { tool: t, .. } => push_tool_command(t, out),
        OwnedRibbonItem::Dropdown { items, .. }
        | OwnedRibbonItem::LabeledDropdown { items, .. }
        | OwnedRibbonItem::LargeDropdown { items, .. }
        | OwnedRibbonItem::MediumDropdown { items, .. } => {
            // Each entry is (command id, label, icon).
            out.extend(items.iter().map(|(id, _, _)| id.clone()));
        }
        OwnedRibbonItem::ToolGrid { columns } => {
            for tool in columns.iter().flatten() {
                push_tool_command(tool, out);
            }
        }
        OwnedRibbonItem::LayerComboGroup { row2, row3 } => {
            for t in row2.iter().chain(row3.iter()) {
                push_tool_command(t, out);
            }
        }
        OwnedRibbonItem::PropertiesGroup { match_prop } => push_tool_command(match_prop, out),
        OwnedRibbonItem::StyleComboGroup {
            rows, manager_cmd, ..
        } => {
            for t in rows.iter().flatten() {
                push_tool_command(t, out);
            }
            if let Some(cmd) = manager_cmd {
                out.push(cmd.clone());
            }
        }
    }
}

/// Owned mirror of [`crate::manifest::EntityClasses`]: the entity-class
/// declaration as it travels on the registered manifest across the IPC wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedEntityClasses {
    /// XDATA application name whose records carry the class-identity keys.
    pub app_id: String,
    /// Prefix that marks a string XDATA value as a class-identity key.
    pub class_prefix: String,
    /// Class key → display label.
    pub labels: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OwnedPluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub api_version: u32,
    pub ribbon_order: i32,
    pub xdata_apps: Vec<String>,
    pub command_prefixes: Vec<String>,
    /// Entity-class display declarations (API v10), folded in by the runner
    /// for plugins that declare them. `#[serde(default)]` keeps manifests
    /// serialized before the field existed decoding as `None`.
    #[serde(default)]
    pub entity_classes: Option<OwnedEntityClasses>,
}

impl From<IconKind> for OwnedIconKind {
    fn from(i: IconKind) -> Self {
        match i {
            IconKind::Glyph(g) => OwnedIconKind::Glyph(g.to_string()),
            IconKind::Svg(b) => OwnedIconKind::Svg(b.to_vec()),
        }
    }
}

impl From<&IconKind> for OwnedIconKind {
    fn from(i: &IconKind) -> Self {
        match *i {
            IconKind::Glyph(g) => OwnedIconKind::Glyph(g.to_string()),
            IconKind::Svg(b) => OwnedIconKind::Svg(b.to_vec()),
        }
    }
}

/// The most bytes of SVG art the host draws for one icon of a panel or a quad
/// menu item.
pub const MAX_ICON_SVG_BYTES: usize = 8 * 1024;

/// The art of `svg`, kept for the life of the program: once, however often it
/// comes in.
fn kept_svg(svg: Vec<u8>) -> &'static [u8] {
    use std::collections::HashSet;
    use std::sync::{LazyLock, Mutex};
    static KEPT: LazyLock<Mutex<HashSet<&'static [u8]>>> = LazyLock::new(Mutex::default);

    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(art) = kept.get(svg.as_slice()) {
        return art;
    }
    let art: &'static [u8] = Box::leak(svg.into_boxed_slice());
    kept.insert(art);
    art
}

impl OwnedIconKind {
    /// Leak the owned data to reconstruct an `IconKind` with `&'static` lifetime.
    pub fn to_static(self) -> IconKind {
        match self {
            OwnedIconKind::Glyph(g) => IconKind::Glyph(&*Box::leak(g.into_boxed_str())),
            OwnedIconKind::Svg(b) => IconKind::Svg(kept_svg(b)),
        }
    }

    /// Whether this is SVG art the host can draw: at most
    /// [`MAX_ICON_SVG_BYTES`], and SVG by its first characters.
    pub fn is_drawable_svg(&self) -> bool {
        let Self::Svg(bytes) = self else {
            return false;
        };
        bytes.len() <= MAX_ICON_SVG_BYTES
            && std::str::from_utf8(bytes).is_ok_and(|text| {
                let head = text.trim_start();
                ["<svg", "<?xml", "<!--"].iter().any(|start| head.starts_with(start))
            })
    }
}

impl From<ToolDef> for OwnedToolDef {
    fn from(t: ToolDef) -> Self {
        Self {
            id: t.id.to_string(),
            label: t.label.to_string(),
            icon: t.icon.into(),
            event: t.event,
        }
    }
}

impl From<&ToolDef> for OwnedToolDef {
    fn from(t: &ToolDef) -> Self {
        Self {
            id: t.id.to_string(),
            label: t.label.to_string(),
            icon: (&t.icon).into(),
            event: t.event.clone(),
        }
    }
}

impl OwnedToolDef {
    pub fn to_static(self) -> ToolDef {
        ToolDef {
            id: &*Box::leak(self.id.into_boxed_str()),
            label: &*Box::leak(self.label.into_boxed_str()),
            icon: self.icon.to_static(),
            event: self.event,
        }
    }
}

impl From<RibbonItem> for OwnedRibbonItem {
    fn from(item: RibbonItem) -> Self {
        match item {
            RibbonItem::Tool(t) => OwnedRibbonItem::Tool(t.into()),
            RibbonItem::LabeledTool(t) => OwnedRibbonItem::LabeledTool(t.into()),
            RibbonItem::LargeTool(t) => OwnedRibbonItem::LargeTool(t.into()),
            RibbonItem::Dropdown {
                id,
                icon,
                items,
                default,
            } => OwnedRibbonItem::Dropdown {
                id: id.to_string(),
                icon: icon.into(),
                items: items
                    .into_iter()
                    .map(|(a, b, i)| (a.to_string(), b.to_string(), i.into()))
                    .collect(),
                default: default.to_string(),
            },
            RibbonItem::LabeledDropdown {
                id,
                label,
                icon,
                items,
                default,
            } => OwnedRibbonItem::LabeledDropdown {
                id: id.to_string(),
                label: label.to_string(),
                icon: icon.into(),
                items: items
                    .into_iter()
                    .map(|(a, b, i)| (a.to_string(), b.to_string(), i.into()))
                    .collect(),
                default: default.to_string(),
            },
            RibbonItem::LargeDropdown {
                id,
                label,
                icon,
                items,
                default,
            } => OwnedRibbonItem::LargeDropdown {
                id: id.to_string(),
                label: label.to_string(),
                icon: icon.into(),
                items: items
                    .into_iter()
                    .map(|(a, b, i)| (a.to_string(), b.to_string(), i.into()))
                    .collect(),
                default: default.to_string(),
            },
            RibbonItem::MediumTool { tool, show_label } => OwnedRibbonItem::MediumTool {
                tool: tool.into(),
                show_label,
            },
            RibbonItem::MediumDropdown {
                id,
                label,
                icon,
                items,
                default,
                show_label,
            } => OwnedRibbonItem::MediumDropdown {
                id: id.to_string(),
                label: label.to_string(),
                icon: icon.into(),
                items: items
                    .into_iter()
                    .map(|(a, b, i)| (a.to_string(), b.to_string(), i.into()))
                    .collect(),
                default: default.to_string(),
                show_label,
            },
            RibbonItem::ToolGrid { columns } => OwnedRibbonItem::ToolGrid {
                columns: columns
                    .into_iter()
                    .map(|column| column.into_iter().map(Into::into).collect())
                    .collect(),
            },
            RibbonItem::LayerComboGroup { row2, row3 } => OwnedRibbonItem::LayerComboGroup {
                row2: row2.into_iter().map(Into::into).collect(),
                row3: row3.into_iter().map(Into::into).collect(),
            },
            RibbonItem::PropertiesGroup { match_prop } => OwnedRibbonItem::PropertiesGroup {
                match_prop: match_prop.into(),
            },
            RibbonItem::StyleComboGroup {
                style_key,
                combo_id,
                manager_cmd,
                rows,
            } => OwnedRibbonItem::StyleComboGroup {
                style_key,
                combo_id: combo_id.to_string(),
                manager_cmd: manager_cmd.map(|s| s.to_string()),
                rows: rows
                    .into_iter()
                    .map(|r| r.into_iter().map(Into::into).collect())
                    .collect(),
            },
        }
    }
}

impl OwnedRibbonItem {
    pub fn to_static(self) -> RibbonItem {
        match self {
            OwnedRibbonItem::Tool(t) => RibbonItem::Tool(t.to_static()),
            OwnedRibbonItem::LabeledTool(t) => RibbonItem::LabeledTool(t.to_static()),
            OwnedRibbonItem::LargeTool(t) => RibbonItem::LargeTool(t.to_static()),
            OwnedRibbonItem::Dropdown {
                id,
                icon,
                items,
                default,
            } => RibbonItem::Dropdown {
                id: &*Box::leak(id.into_boxed_str()),
                icon: icon.to_static(),
                items: items
                    .into_iter()
                    .map(|(a, b, i)| {
                        (
                            &*Box::leak(a.into_boxed_str()),
                            &*Box::leak(b.into_boxed_str()),
                            i.to_static(),
                        )
                    })
                    .collect(),
                default: &*Box::leak(default.into_boxed_str()),
            },
            OwnedRibbonItem::LabeledDropdown {
                id,
                label,
                icon,
                items,
                default,
            } => RibbonItem::LabeledDropdown {
                id: &*Box::leak(id.into_boxed_str()),
                label: &*Box::leak(label.into_boxed_str()),
                icon: icon.to_static(),
                items: items
                    .into_iter()
                    .map(|(a, b, i)| {
                        (
                            &*Box::leak(a.into_boxed_str()),
                            &*Box::leak(b.into_boxed_str()),
                            i.to_static(),
                        )
                    })
                    .collect(),
                default: &*Box::leak(default.into_boxed_str()),
            },
            OwnedRibbonItem::LargeDropdown {
                id,
                label,
                icon,
                items,
                default,
            } => RibbonItem::LargeDropdown {
                id: &*Box::leak(id.into_boxed_str()),
                label: &*Box::leak(label.into_boxed_str()),
                icon: icon.to_static(),
                items: items
                    .into_iter()
                    .map(|(a, b, i)| {
                        (
                            &*Box::leak(a.into_boxed_str()),
                            &*Box::leak(b.into_boxed_str()),
                            i.to_static(),
                        )
                    })
                    .collect(),
                default: &*Box::leak(default.into_boxed_str()),
            },
            OwnedRibbonItem::MediumTool { tool, show_label } => RibbonItem::MediumTool {
                tool: tool.to_static(),
                show_label,
            },
            OwnedRibbonItem::MediumDropdown {
                id,
                label,
                icon,
                items,
                default,
                show_label,
            } => RibbonItem::MediumDropdown {
                id: &*Box::leak(id.into_boxed_str()),
                label: &*Box::leak(label.into_boxed_str()),
                icon: icon.to_static(),
                items: items
                    .into_iter()
                    .map(|(a, b, i)| {
                        (
                            &*Box::leak(a.into_boxed_str()),
                            &*Box::leak(b.into_boxed_str()),
                            i.to_static(),
                        )
                    })
                    .collect(),
                default: &*Box::leak(default.into_boxed_str()),
                show_label,
            },
            OwnedRibbonItem::ToolGrid { columns } => RibbonItem::ToolGrid {
                columns: columns
                    .into_iter()
                    .map(|column| column.into_iter().map(OwnedToolDef::to_static).collect())
                    .collect(),
            },
            OwnedRibbonItem::LayerComboGroup { row2, row3 } => RibbonItem::LayerComboGroup {
                row2: row2.into_iter().map(|t| t.to_static()).collect(),
                row3: row3.into_iter().map(|t| t.to_static()).collect(),
            },
            OwnedRibbonItem::PropertiesGroup { match_prop } => RibbonItem::PropertiesGroup {
                match_prop: match_prop.to_static(),
            },
            OwnedRibbonItem::StyleComboGroup {
                style_key,
                combo_id,
                manager_cmd,
                rows,
            } => RibbonItem::StyleComboGroup {
                style_key,
                combo_id: &*Box::leak(combo_id.into_boxed_str()),
                manager_cmd: manager_cmd.map(|s| &*Box::leak(s.into_boxed_str())),
                rows: rows
                    .into_iter()
                    .map(|r| r.into_iter().map(|t| t.to_static()).collect())
                    .collect(),
            },
        }
    }
}

impl From<&RibbonItem> for OwnedRibbonItem {
    fn from(item: &RibbonItem) -> Self {
        match item {
            RibbonItem::Tool(t) => OwnedRibbonItem::Tool(t.into()),
            RibbonItem::LabeledTool(t) => OwnedRibbonItem::LabeledTool(t.into()),
            RibbonItem::LargeTool(t) => OwnedRibbonItem::LargeTool(t.into()),
            RibbonItem::Dropdown {
                id,
                icon,
                items,
                default,
            } => OwnedRibbonItem::Dropdown {
                id: id.to_string(),
                icon: icon.into(),
                items: items
                    .iter()
                    .map(|(a, b, i)| (a.to_string(), b.to_string(), i.into()))
                    .collect(),
                default: default.to_string(),
            },
            RibbonItem::LabeledDropdown {
                id,
                label,
                icon,
                items,
                default,
            } => OwnedRibbonItem::LabeledDropdown {
                id: id.to_string(),
                label: label.to_string(),
                icon: icon.into(),
                items: items
                    .iter()
                    .map(|(a, b, i)| (a.to_string(), b.to_string(), i.into()))
                    .collect(),
                default: default.to_string(),
            },
            RibbonItem::LargeDropdown {
                id,
                label,
                icon,
                items,
                default,
            } => OwnedRibbonItem::LargeDropdown {
                id: id.to_string(),
                label: label.to_string(),
                icon: icon.into(),
                items: items
                    .iter()
                    .map(|(a, b, i)| (a.to_string(), b.to_string(), i.into()))
                    .collect(),
                default: default.to_string(),
            },
            RibbonItem::MediumTool { tool, show_label } => OwnedRibbonItem::MediumTool {
                tool: tool.into(),
                show_label: *show_label,
            },
            RibbonItem::MediumDropdown {
                id,
                label,
                icon,
                items,
                default,
                show_label,
            } => OwnedRibbonItem::MediumDropdown {
                id: id.to_string(),
                label: label.to_string(),
                icon: icon.into(),
                items: items
                    .iter()
                    .map(|(a, b, i)| (a.to_string(), b.to_string(), i.into()))
                    .collect(),
                default: default.to_string(),
                show_label: *show_label,
            },
            RibbonItem::ToolGrid { columns } => OwnedRibbonItem::ToolGrid {
                columns: columns
                    .iter()
                    .map(|column| column.iter().map(Into::into).collect())
                    .collect(),
            },
            RibbonItem::LayerComboGroup { row2, row3 } => OwnedRibbonItem::LayerComboGroup {
                row2: row2.iter().map(Into::into).collect(),
                row3: row3.iter().map(Into::into).collect(),
            },
            RibbonItem::PropertiesGroup { match_prop } => OwnedRibbonItem::PropertiesGroup {
                match_prop: match_prop.into(),
            },
            RibbonItem::StyleComboGroup {
                style_key,
                combo_id,
                manager_cmd,
                rows,
            } => OwnedRibbonItem::StyleComboGroup {
                style_key: *style_key,
                combo_id: combo_id.to_string(),
                manager_cmd: manager_cmd.map(|s| s.to_string()),
                rows: rows
                    .iter()
                    .map(|r| r.iter().map(Into::into).collect())
                    .collect(),
            },
        }
    }
}

impl From<RibbonGroup> for OwnedRibbonGroup {
    fn from(g: RibbonGroup) -> Self {
        Self {
            title: g.title.to_string(),
            tools: g.tools.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<&RibbonGroup> for OwnedRibbonGroup {
    fn from(g: &RibbonGroup) -> Self {
        Self {
            title: g.title.to_string(),
            tools: g.tools.iter().map(Into::into).collect(),
        }
    }
}

impl OwnedRibbonGroup {
    pub fn to_static(self) -> RibbonGroup {
        RibbonGroup {
            title: &*Box::leak(self.title.into_boxed_str()),
            tools: self.tools.into_iter().map(|t| t.to_static()).collect(),
        }
    }
}

/// Convert owned ribbon groups into a `CadModule` by leaking the strings once.
pub fn to_module(id: String, title: String, groups: Vec<OwnedRibbonGroup>) -> Box<dyn CadModule> {
    struct M {
        id: &'static str,
        title: &'static str,
        groups: Vec<RibbonGroup>,
    }
    impl CadModule for M {
        fn id(&self) -> &'static str {
            self.id
        }
        fn title(&self) -> &'static str {
            self.title
        }
        fn ribbon_groups(&self) -> &[RibbonGroup] {
            &self.groups
        }
    }
    let id = &*Box::leak(id.into_boxed_str());
    let title = &*Box::leak(title.into_boxed_str());
    Box::new(M {
        id,
        title,
        groups: groups
            .into_iter()
            .map(OwnedRibbonGroup::to_static)
            .collect(),
    })
}

/// A cheaply-cloneable `CadModule` wrapper for plugin ribbon data.
#[derive(Clone)]
pub struct SharedCadModule(Arc<dyn CadModule>);

impl CadModule for SharedCadModule {
    fn id(&self) -> &'static str {
        self.0.id()
    }
    fn title(&self) -> &'static str {
        self.0.title()
    }
    fn ribbon_groups(&self) -> &[RibbonGroup] {
        self.0.ribbon_groups()
    }
}

/// Convert owned ribbon groups into a shareable `CadModule`.
pub fn to_shared_module(
    id: String,
    title: String,
    groups: Vec<OwnedRibbonGroup>,
) -> SharedCadModule {
    let module = to_module(id, title, groups);
    SharedCadModule(Arc::from(module))
}

/// The ribbon tab a plugin's declared commands synthesize (stage S07): the
/// declared tab title and, per declared group in first-seen order, one
/// labeled button per bound command in declaration order. The button's id
/// and dispatch string are the same `plugincommand:` scheme string, so the
/// host's one route serves both the click and the enable state; a `Command`
/// kind's dispatch inside the route is the ordinary command dispatch (the
/// plugin carries it out), a `HostOp` kind's is the host's registry run.
/// `None` when no command declares a ribbon binding. The command's title is
/// the label; without a declared icon the button shows the title's first
/// letter as a glyph, the quad items' fallback. Host-only: the declared
/// commands are a host-feature type.
#[cfg(feature = "host")]
pub fn declared_commands_tab(
    plugin_id: &str,
    commands: &[crate::ops::DeclaredCommand],
) -> Option<(String, Vec<OwnedRibbonGroup>)> {
    const PREFIX: &str = crate::ops::PLUGIN_COMMAND_PREFIX;
    let tab = commands
        .iter()
        .find_map(|command| command.ribbon.as_ref().map(|binding| binding.tab.clone()))?;
    let mut groups: Vec<(String, OwnedRibbonGroup)> = Vec::new();
    for command in commands {
        let Some(binding) = &command.ribbon else {
            continue;
        };
        let dispatch = format!("{PREFIX}{plugin_id}:{}", command.id);
        let glyph = command
            .title
            .chars()
            .next()
            .map(|ch| ch.to_uppercase().to_string())
            .unwrap_or_else(|| "?".to_owned());
        let tool = OwnedToolDef {
            id: dispatch.clone(),
            label: command.title.clone(),
            icon: OwnedIconKind::Glyph(glyph),
            event: ModuleEvent::Command(dispatch),
        };
        let item = match binding.size {
            crate::ops::DeclaredButtonSize::Small => OwnedRibbonItem::LabeledTool(tool),
            crate::ops::DeclaredButtonSize::Large => OwnedRibbonItem::LargeTool(tool),
        };
        match groups
            .iter_mut()
            .find(|(title, _)| *title == binding.group)
        {
            Some((_, group)) => group.tools.push(item),
            None => groups.push((
                binding.group.clone(),
                OwnedRibbonGroup {
                    title: binding.group.clone(),
                    tools: vec![item],
                },
            )),
        }
    }
    Some((
        tab,
        groups
            .into_iter()
            .map(|(_, group)| group)
            .collect(),
    ))
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    #[test]
    fn owned_ribbon_group_round_trips_through_static() {
        let owned = OwnedRibbonGroup {
            title: "Geometry".to_string(),
            tools: vec![OwnedRibbonItem::Tool(OwnedToolDef {
                id: "line".to_string(),
                label: "Line".to_string(),
                icon: OwnedIconKind::Glyph("L".to_string()),
                event: ModuleEvent::Command("LINE".to_string()),
            })],
        };
        let static_group = owned.clone().to_static();
        assert_eq!(static_group.title, "Geometry");
        assert_eq!(static_group.tools.len(), 1);
        let back: OwnedRibbonGroup = static_group.into();
        assert_eq!(back.title, owned.title);
    }

    #[test]
    fn shared_module_clones_without_re_leaking() {
        let owned = vec![OwnedRibbonGroup {
            title: "Draw".to_string(),
            tools: vec![OwnedRibbonItem::Tool(OwnedToolDef {
                id: "circle".to_string(),
                label: "Circle".to_string(),
                icon: OwnedIconKind::Glyph("C".to_string()),
                event: ModuleEvent::Command("CIRCLE".to_string()),
            })],
        }];
        let shared = to_shared_module("opencad.demo".to_string(), "Demo".to_string(), owned);
        let cloned = shared.clone();
        assert_eq!(shared.title(), "Demo");
        assert_eq!(shared.id(), "opencad.demo");
        assert_eq!(cloned.title(), shared.title());
        assert_eq!(shared.ribbon_groups().len(), cloned.ribbon_groups().len());
    }

    #[test]
    fn command_ids_covers_tools_and_dropdown_items() {
        let group = OwnedRibbonGroup {
            title: "Labels".to_string(),
            tools: vec![
                OwnedRibbonItem::Tool(OwnedToolDef {
                    id: "ls_label".to_string(),
                    label: "Label".to_string(),
                    icon: OwnedIconKind::Glyph("L".to_string()),
                    event: ModuleEvent::Command("LS_LABEL".to_string()),
                }),
                OwnedRibbonItem::LargeDropdown {
                    id: "ls_menu".to_string(),
                    label: "More".to_string(),
                    icon: OwnedIconKind::Glyph("M".to_string()),
                    items: vec![(
                        "LS_AUTOLABEL".to_string(),
                        "Auto".to_string(),
                        OwnedIconKind::Glyph("A".to_string()),
                    )],
                    default: "LS_AUTOLABEL".to_string(),
                },
            ],
        };
        let ids = group.command_ids();
        assert!(ids.contains(&"LS_LABEL".to_string()), "got {ids:?}");
        assert!(ids.contains(&"LS_AUTOLABEL".to_string()), "got {ids:?}");
    }

    /// The declared commands' tab (stage S07): one tab named by the first
    /// binding, groups in first-seen order, one button per bound command in
    /// declaration order, each dispatching the `plugincommand:` scheme; a
    /// plugin with no bound commands synthesizes no tab.
    #[test]
    fn declared_commands_tab_groups_the_bound_commands() {
        use crate::ops::{
            DeclaredButtonSize, DeclaredCommand, DeclaredCommandKind, DeclaredRibbonBinding,
            PLUGIN_COMMAND_PREFIX,
        };
        let command = |id: &str, title: &str, binding: Option<DeclaredRibbonBinding>| DeclaredCommand {
            id: id.to_owned(),
            title: title.to_owned(),
            kind: DeclaredCommandKind::HostOp,
            op: Some("entity.create@1".to_owned()),
            input_schema: None,
            undo_label: "U".to_owned(),
            applies_to: Vec::new(),
            ribbon: binding,
            quad: false,
            recipe: None,
        };
        let binding = |group: &str, size: DeclaredButtonSize| DeclaredRibbonBinding {
            tab: "Civil".to_owned(),
            group: group.to_owned(),
            size,
        };
        let commands = vec![
            command("a.one", "Ädd One", Some(binding("Design", DeclaredButtonSize::Large))),
            command("a.two", "Two", Some(binding("Design", DeclaredButtonSize::Small))),
            command("a.three", "Three", Some(binding("Review", DeclaredButtonSize::Small))),
            command("a.unbound", "Unbound", None),
        ];
        let (tab, groups) = declared_commands_tab("test.plugin", &commands).expect("a tab");
        assert_eq!(tab, "Civil");
        assert_eq!(
            groups.iter().map(|group| group.title.as_str()).collect::<Vec<_>>(),
            vec!["Design", "Review"]
        );
        let tools = |group: &str| -> Vec<&OwnedToolDef> {
            let group = groups.iter().find(|g| g.title == group).expect("group");
            group.tools.iter().map(|item| match item {
                OwnedRibbonItem::LabeledTool(tool) | OwnedRibbonItem::LargeTool(tool) => tool,
                other => panic!("a plain button, got {other:?}"),
            }).collect()
        };
        let dispatch_of = |item: &OwnedRibbonItem| -> String {
            let item = match item {
                OwnedRibbonItem::LabeledTool(tool) | OwnedRibbonItem::LargeTool(tool) => tool,
                other => panic!("a plain button, got {other:?}"),
            };
            match &item.event {
                ModuleEvent::Command(cmd) => cmd.clone(),
                other => panic!("a command dispatch, got {other:?}"),
            }
        };
        let design = tools("Design");
        assert_eq!(design.len(), 2);
        // The LargeTool size and the scheme dispatch; the title is the label.
        assert!(matches!(groups[0].tools[0], OwnedRibbonItem::LargeTool(_)));
        assert_eq!(design[0].label, "Ädd One");
        assert_eq!(
            dispatch_of(&groups[0].tools[0]),
            format!("{PLUGIN_COMMAND_PREFIX}test.plugin:a.one")
        );
        assert!(matches!(groups[0].tools[1], OwnedRibbonItem::LabeledTool(_)));
        // Multi-byte titles are kept exactly.
        assert_eq!(
            design[0].icon,
            OwnedIconKind::Glyph("Ä".to_string())
        );
        let review = tools("Review");
        assert_eq!(review.len(), 1);
        assert_eq!(
            dispatch_of(&groups[1].tools[0]),
            format!("{PLUGIN_COMMAND_PREFIX}test.plugin:a.three")
        );

        // No binding at all — no tab.
        assert!(declared_commands_tab("test.plugin", &[command("a.x", "X", None)]).is_none());
        // The module it converts to reports the tab under the plugin id.
        let module = to_shared_module(
            "test.plugin::declared_commands".to_owned(),
            tab.clone(),
            groups.clone(),
        );
        assert_eq!(CadModule::id(&module), "test.plugin::declared_commands");
        assert_eq!(CadModule::title(&module), "Civil");
        assert_eq!(module.ribbon_groups().len(), 2);
    }

    /// The v117 medium buttons are appended: earlier items keep their wire
    /// index, and the new ones keep what they hold.
    #[test]
    fn medium_buttons_v117_are_appended() {
        let index = |item: &OwnedRibbonItem| {
            let bytes = bincode::serialize(item).expect("serialize");
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        };
        let tool = ToolDef {
            id: "LINE",
            label: "Line",
            icon: IconKind::Glyph("l"),
            event: ModuleEvent::Command("LINE".to_string()),
        };
        let medium = RibbonItem::MediumTool {
            tool,
            show_label: true,
        };
        let list = RibbonItem::MediumDropdown {
            id: "ARCS",
            label: "Arc",
            icon: IconKind::Glyph("a"),
            items: vec![("ARC", "3-Point", IconKind::Glyph("a"))],
            default: "ARC",
            show_label: false,
        };
        let combo = OwnedRibbonItem::StyleComboGroup {
            style_key: StyleKey::TextStyle,
            combo_id: String::new(),
            manager_cmd: None,
            rows: Vec::new(),
        };
        assert_eq!(index(&combo), 9);
        let wire = |item: &RibbonItem, tag: u32| {
            let owned = OwnedRibbonItem::from(item);
            assert_eq!(index(&owned), tag);
            let bytes = bincode::serialize(&owned).expect("serialize");
            bincode::deserialize::<OwnedRibbonItem>(&bytes)
                .expect("deserialize")
                .to_static()
        };
        assert!(matches!(
            wire(&medium, 10),
            RibbonItem::MediumTool { tool, show_label: true } if tool.id == "LINE"
        ));
        assert!(matches!(
            wire(&list, 11),
            RibbonItem::MediumDropdown {
                id: "ARCS", label: "Arc", default: "ARC", show_label: false, items, ..
            } if items.len() == 1
        ));
        let group = OwnedRibbonGroup {
            title: String::new(),
            tools: vec![medium.into(), list.into()],
        };
        assert_eq!(group.command_ids(), ["LINE", "ARC"]);
    }

    #[test]
    fn command_ids_covers_labeled_tools_and_tool_grids() {
        let tool = |id: &str| OwnedToolDef {
            id: id.to_lowercase(),
            label: id.to_string(),
            icon: OwnedIconKind::Glyph("·".to_string()),
            event: ModuleEvent::Command(id.to_string()),
        };
        let group = OwnedRibbonGroup {
            title: "Constraints".to_string(),
            tools: vec![
                OwnedRibbonItem::LabeledTool(tool("SHOW_ALL")),
                OwnedRibbonItem::LabeledDropdown {
                    id: "visibility".to_string(),
                    label: "Show/Hide".to_string(),
                    icon: OwnedIconKind::Glyph("·".to_string()),
                    items: vec![(
                        "SHOW_SELECTED".to_string(),
                        "Show".to_string(),
                        OwnedIconKind::Glyph("·".to_string()),
                    )],
                    default: "SHOW_SELECTED".to_string(),
                },
                OwnedRibbonItem::ToolGrid {
                    columns: vec![vec![tool("PARALLEL"), tool("PERPENDICULAR")]],
                },
            ],
        };

        let ids = group.command_ids();
        assert_eq!(
            ids,
            ["SHOW_ALL", "SHOW_SELECTED", "PARALLEL", "PERPENDICULAR"]
        );
        let round_trip: OwnedRibbonGroup = group.to_static().into();
        assert_eq!(round_trip.command_ids(), ids);
    }
}
