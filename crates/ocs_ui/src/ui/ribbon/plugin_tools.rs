//! What the loaded plugins offer, plugin by plugin: the Customize window's
//! Command List shows a toolbox for each.

use crate::modules::{CadModule, RibbonItem, ToolDef};
use crate::ui::command_table::publish_command;

use super::{ribbon_menu, QatItem, Ribbon};

/// A tool of a plugin: its name and the command line or list it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginTool {
    pub title: String,
    pub command: String,
}

/// A loaded plugin's name and its tools, in the order of its tabs.
#[derive(Clone, Debug, Default)]
pub struct PluginBox {
    pub name: String,
    pub tools: Vec<PluginTool>,
}

impl PluginBox {
    pub fn new(name: String) -> Self {
        PluginBox {
            name,
            tools: Vec::new(),
        }
    }

    /// The tool that runs `line`, once; its name on one line.
    fn add(&mut self, line: &str, title: &str) {
        let known = |tool: &PluginTool| tool.command.eq_ignore_ascii_case(line);
        if line.trim().is_empty() || self.tools.iter().any(known) {
            return;
        }
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        self.tools.push(PluginTool {
            title: if title.is_empty() {
                line.to_string()
            } else {
                title
            },
            command: line.to_string(),
        });
    }

    /// The buttons and lists of ribbon tab `module`: a list as a whole,
    /// then the tools in it.
    pub fn add_tab(&mut self, module: &dyn CadModule) {
        for item in module.ribbon_groups().iter().flat_map(|group| &group.tools) {
            self.add_item(item);
        }
    }

    fn add_tool(&mut self, tool: &ToolDef) {
        if let Some(QatItem::Command(line)) = ribbon_menu::tool_qat(tool) {
            self.add(&line, tool.label);
        }
    }

    fn add_item(&mut self, item: &RibbonItem) {
        match item {
            RibbonItem::Tool(tool)
            | RibbonItem::LabeledTool(tool)
            | RibbonItem::LargeTool(tool)
            | RibbonItem::MediumTool { tool, .. }
            | RibbonItem::PropertiesGroup { match_prop: tool } => self.add_tool(tool),
            RibbonItem::Dropdown { items, .. }
            | RibbonItem::LabeledDropdown { items, .. }
            | RibbonItem::LargeDropdown { items, .. }
            | RibbonItem::MediumDropdown { items, .. } => {
                if let Some((id, (title, _))) = super::locate::list_face(item) {
                    self.add(id, title);
                }
                for (line, title, _) in items {
                    self.add(line, title);
                }
            }
            RibbonItem::ToolGrid { columns }
            | RibbonItem::StyleComboGroup { rows: columns, .. } => {
                columns
                    .iter()
                    .flatten()
                    .for_each(|tool| self.add_tool(tool));
            }
            RibbonItem::LayerComboGroup { row2, row3 } => {
                row2.iter().chain(row3).for_each(|tool| self.add_tool(tool));
            }
        }
    }

    /// Command line `line` of the plugin, which may have no button: known
    /// from here on under `title`, as those on its tabs are.
    pub fn add_command(&mut self, line: &str, title: &str) {
        let before = self.tools.len();
        self.add(line, title);
        if self.tools.len() > before {
            publish_command(line, title);
        }
    }
}

impl Ribbon {
    /// The tools of the loaded plugins. Set after the tabs
    /// ([`Ribbon::set_modules`]).
    pub fn set_plugin_tools(&mut self, tools: Vec<PluginBox>) {
        self.plugin_tools = tools;
    }

    /// The loaded plugins that have tools.
    pub fn plugin_tools(&self) -> &[PluginBox] {
        &self.plugin_tools
    }
}
