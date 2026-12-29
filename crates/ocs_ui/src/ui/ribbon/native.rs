//! A panel of the CUI as one of the ribbon's own.
//!
//! A CUI panel ([`RibbonPanelDef`]) in one of the shapes below becomes a
//! [`RibbonGroup`], with the extras the host keeps for it (slide-out,
//! launcher), so the ribbon draws it with its own code. A panel the user
//! reshaped beyond that is drawn as one of the user's (`user_panel`).
//!
//! The shapes, item by item, in the panel's first row:
//!
//! | Ribbon item | CUI |
//! |---|---|
//! | `Tool` / `LabeledTool` / `LargeTool` | button, small without / with text, large |
//! | `Dropdown` / `LabeledDropdown` / `LargeDropdown` | split button, small without / with text, large |
//! | `ToolGrid` | sub-panel of rows of small buttons (the columns read across) |
//!
//! The slide-out is one row per group of extra tools, titled; a tool with a
//! submenu is a split button. A last row holding one of the special
//! controls (xref fading, text layer, text format, center layer) gives the
//! slide-out that look. The text editor's lists and the block editor's
//! visibility states are a control at the end of the first row.

use crate::modules::panel_extras::{Layout, MoreGroup, MoreTool, PanelExtras};
use crate::modules::{IconKind, ModuleEvent, RibbonGroup, RibbonItem, StyleKey, ToolDef};
use crate::ui::cui::ribbon::{
    ButtonStyle, PanelItem, PanelRow, RibbonPanelDef, SplitBehavior, SplitDef,
};
use crate::ui::cui::{ControlKind, Image, Tool};
use ocs_plugin_api::ribbon::FOLLOW_CHOSEN;

/// Makes text `'static`, kept once (`Ribbon::name`).
pub type Intern<'a> = &'a dyn Fn(&str) -> &'static str;

/// An [`Intern`] for tables made once for the whole run (the command
/// table, the shipped slide-outs): the text is kept until the app ends.
pub(crate) fn keep(text: &str) -> &'static str {
    Box::leak(text.to_string().into_boxed_str())
}

/// A CUI panel as the ribbon's own panel.
pub struct Native {
    pub group: RibbonGroup,
    /// Its slide-out and launcher, when it has either.
    pub extras: Option<PanelExtras>,
    /// The controls at the end of its first row the host draws after the
    /// buttons (the text editor's lists, the visibility states).
    pub trail: Vec<ControlKind>,
}

/// The CUI's ID of the tab of module `module`: `block_editor` →
/// `rtBlockEditor`.
pub fn tab_alias(module: &str) -> String {
    format!("rt{}", pascal(module))
}

/// The module of shipped tab `alias`: `rtBlockEditor` → `block_editor`.
pub fn tab_module(alias: &str) -> Option<String> {
    let name = alias.strip_prefix("rt")?;
    let mut out = String::new();
    for (n, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if n > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else if c.is_ascii_alphanumeric() {
            out.push(c);
        } else {
            return None;
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Whether tab `id` (its CUI ID or its module) is made for the 3D or the
/// Civil workspaces, such as their Home tab, or for All Tools (Civil): only
/// a workspace that lists it shows it.
pub fn is_workspace_tab(id: &str) -> bool {
    let module = tab_module(id);
    let module = module.as_deref().unwrap_or(id);
    matches!(module, "home3d" | "home3d_basics" | "civil") || module.ends_with("_civil")
}

/// The CUI's ID of panel `title` on the tab of `module`: `rpDrawModify`.
pub fn panel_alias(module: &str, title: &str) -> String {
    format!("rp{}{}", pascal(module), pascal(title))
}

/// `block_editor`, `Object Snap` → `BlockEditor`, `ObjectSnap`.
fn pascal(text: &str) -> String {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or(String::new(), |first| {
                first.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect()
}

/// The controls the host draws after a panel's buttons, by panel key.
pub fn trail_for(key: &str) -> Option<ControlKind> {
    match key {
        "text_editor/Formatting" => Some(ControlKind::TextFormatLists),
        "block_editor/Visibility" => Some(ControlKind::VisibilityState),
        _ => None,
    }
}

fn layout_control(layout: Layout) -> Option<ControlKind> {
    match layout {
        // Properties has two: see `property_rows`.
        Layout::Grid | Layout::Properties => None,
        Layout::Reference => Some(ControlKind::XrefFade),
        Layout::TextLayer => Some(ControlKind::TextLayer),
        Layout::TextEditorFormat => Some(ControlKind::TextFormat),
        Layout::CenterLayer => Some(ControlKind::CenterLayer),
    }
}

fn control_layout(kind: ControlKind) -> Option<Layout> {
    [
        Layout::Reference,
        Layout::TextLayer,
        Layout::TextEditorFormat,
        Layout::CenterLayer,
    ]
    .into_iter()
    .find(|layout| layout_control(*layout) == Some(kind))
}

/// What the CUI calls the Clear Models button's event.
const CLEAR_MODELS: &str = "_OCSCLEARMODELS";

/// A style list's own id and the command its manager button runs.
pub(super) fn style_combo(kind: ControlKind) -> Option<(StyleKey, &'static str, &'static str)> {
    Some(match kind {
        ControlKind::TextStyle => (StyleKey::TextStyle, "TEXT_STYLE_COMBO", "STYLE"),
        ControlKind::DimStyle => (StyleKey::DimStyle, "DIM_STYLE_COMBO", "DIMSTYLE"),
        ControlKind::MleaderStyle => (
            StyleKey::MLeaderStyle,
            "MLEADER_STYLE_COMBO",
            "MLEADERSTYLE",
        ),
        ControlKind::TableStyle => (StyleKey::TableStyle, "TABLE_STYLE_COMBO", "TABLESTYLE"),
        _ => return None,
    })
}

fn is_small(item: &RibbonItem) -> bool {
    matches!(
        item,
        RibbonItem::Tool(_)
            | RibbonItem::LabeledTool(_)
            | RibbonItem::Dropdown { .. }
            | RibbonItem::LabeledDropdown { .. }
    )
}

/// A column of up to three small items as the ribbon's items.
fn column_items(rows: &[PanelRow], intern: Intern<'_>) -> Option<Vec<RibbonItem>> {
    if rows.is_empty() || rows.len() > 3 {
        return None;
    }
    rows.iter()
        .map(|row| match row.items.as_slice() {
            [item] => item_to_ribbon(item, intern).filter(is_small),
            _ => None,
        })
        .collect()
}

fn image_icon(image: Option<&Image>, intern: Intern<'_>) -> Option<IconKind> {
    match image? {
        Image::Glyph(text) => Some(IconKind::Glyph(intern(text))),
        image => image.picture().map(IconKind::Svg),
    }
}

/// A tool's icon: its picture, else (a name OCS has no picture for) its
/// command's.
fn tool_icon(tool: &Tool, intern: Intern<'_>) -> Option<IconKind> {
    match &tool.small {
        Some(Image::Builtin(_)) => crate::ui::cui::tool_icon(tool).map(IconKind::Svg),
        image => image_icon(image.as_ref(), intern),
    }
}

/// The command line `tool` runs, without the cancels in front. A point
/// modifier keeps its `_`, by which the app knows it.
pub(super) fn run_line(tool: &Tool) -> &str {
    if crate::ui::cui::xml::is_point_modifier(&tool.command) {
        return tool.command.trim();
    }
    crate::ui::cui::xml::plain_line(&tool.command)
}

/// The text a tool shows: its own, else its command's name.
fn tool_text(tool: &Tool) -> &str {
    if tool.label.is_empty() {
        &tool.title
    } else {
        &tool.label
    }
}

fn tool_def(tool: &Tool, intern: Intern<'_>) -> Option<ToolDef> {
    // A toggle is drawn as the user's (the ribbon's own buttons have
    // none); key tips are read beside (`keytips::cui_codes`).
    if tool.toggle.is_some() {
        return None;
    }
    let command = run_line(tool);
    let event = if command == CLEAR_MODELS {
        ModuleEvent::ClearModels
    } else {
        ModuleEvent::Command(command.to_string())
    };
    let id = if tool.ribbon_id.is_empty() {
        command
    } else {
        &tool.ribbon_id
    };
    Some(ToolDef {
        id: intern(id),
        label: intern(tool_text(tool)),
        icon: tool_icon(tool, intern)?,
        event,
    })
}

fn listed(tool: &Tool, intern: Intern<'_>) -> (&'static str, &'static str, IconKind) {
    (
        intern(run_line(tool)),
        intern(tool_text(tool)),
        tool_icon(tool, intern).unwrap_or(IconKind::Glyph("")),
    )
}

fn small_defs(row: &PanelRow, intern: Intern<'_>) -> Option<Vec<ToolDef>> {
    row.items
        .iter()
        .map(|item| match item {
            PanelItem::Button {
                tool,
                style: ButtonStyle::SmallWithoutText,
            } => tool_def(tool, intern),
            _ => None,
        })
        .collect()
}

fn single_control(row: &PanelRow) -> Option<ControlKind> {
    match row.items.as_slice() {
        // A width of its own draws from the CUI.
        [PanelItem::Control { kind, width, .. }] if width.min.is_none() && width.max.is_none() => {
            Some(*kind)
        }
        _ => None,
    }
}

/// The rows after the plot style and transparency lists, for a slide-out
/// that starts with them.
fn property_rows(rows: &[PanelRow]) -> Option<&[PanelRow]> {
    let [first, second, rest @ ..] = rows else {
        return None;
    };
    let lists = first.title.is_empty()
        && second.title.is_empty()
        && single_control(first) == Some(ControlKind::PlotStyle)
        && single_control(second) == Some(ControlKind::Transparency);
    lists.then_some(rest)
}

fn sub_to_item(rows: &[PanelRow], intern: Intern<'_>) -> Option<RibbonItem> {
    // Lists (the layer, property and style lists) and a large button in a
    // sub-panel are drawn from the CUI as it is, not by the ribbon's own
    // code: the CUI decides the layout.
    let plain = rows.iter().flat_map(|row| &row.items).all(|item| {
        matches!(
            item,
            PanelItem::Button {
                style: ButtonStyle::SmallWithText | ButtonStyle::SmallWithoutText,
                ..
            }
        )
    });
    if !plain {
        return None;
    }
    // A grid: its rows read across, its columns down.
    let rows: Vec<Vec<ToolDef>> = rows
        .iter()
        .map(|r| small_defs(r, intern))
        .collect::<Option<_>>()?;
    let width = rows.first().map_or(0, Vec::len);
    let columns = (0..width)
        .map(|n| rows.iter().filter_map(|r| r.get(n).cloned()).collect())
        .collect();
    Some(RibbonItem::ToolGrid { columns })
}

fn split_to_item(split: &SplitDef, intern: Intern<'_>) -> Option<RibbonItem> {
    if split.tools.iter().any(|t| t.toggle.is_some()) {
        return None;
    }
    let items: Vec<_> = split.tools.iter().map(|t| listed(t, intern)).collect();
    let icon = image_icon(split.image.as_ref(), intern)
        .or_else(|| items.first().map(|(_, _, icon)| *icon))?;
    let id = intern(&split.id);
    let default = match split.behavior {
        // The face stays the first tool and runs it (the ribbon keeps such
        // lists apart); one with its name beside it opens the list.
        SplitBehavior::NoFollow if split.style != ButtonStyle::SmallWithText => {
            items.first().map_or("", |(c, _, _)| *c)
        }
        SplitBehavior::NoFollow | SplitBehavior::DropDown | SplitBehavior::DropDownFollow => "",
        _ if split.default.is_empty() => items.first().map_or("", |(c, _, _)| *c),
        _ => intern(&split.default),
    };
    Some(match split.style {
        ButtonStyle::SmallWithoutText => RibbonItem::Dropdown {
            id,
            icon,
            items,
            default,
        },
        ButtonStyle::SmallWithText => RibbonItem::LabeledDropdown {
            id,
            // Without one it names the tool picked.
            label: if split.behavior == SplitBehavior::Follow {
                ""
            } else {
                intern(&split.title)
            },
            icon,
            items,
            default,
        },
        _ => RibbonItem::LargeDropdown {
            id,
            label: if split.behavior.names_pick() {
                FOLLOW_CHOSEN
            } else {
                intern(&split.title)
            },
            icon,
            items,
            default,
        },
    })
}

fn item_to_ribbon(item: &PanelItem, intern: Intern<'_>) -> Option<RibbonItem> {
    match item {
        PanelItem::Button { tool, style } => {
            let def = tool_def(tool, intern)?;
            Some(match style {
                ButtonStyle::SmallWithoutText => RibbonItem::Tool(def),
                ButtonStyle::SmallWithText => RibbonItem::LabeledTool(def),
                ButtonStyle::LargeVertical => RibbonItem::LargeTool(def),
                _ => return None,
            })
        }
        PanelItem::Split(split) => split_to_item(split, intern),
        // A centred sub-panel is drawn as the user's panels draw it.
        PanelItem::SubPanel(rows) if !rows.top_justify => None,
        PanelItem::SubPanel(rows) => sub_to_item(rows, intern),
        PanelItem::Control { .. }
        | PanelItem::Separator
        | PanelItem::Spacer
        | PanelItem::Kept(_) => None,
    }
}

fn more_tool(item: &PanelItem, intern: Intern<'_>) -> Option<MoreTool> {
    match item {
        PanelItem::Button {
            tool,
            style: style @ (ButtonStyle::SmallWithText | ButtonStyle::SmallWithoutText),
        } => Some(MoreTool {
            tool: tool_def(tool, intern)?,
            split: None,
            labelled: *style == ButtonStyle::SmallWithText,
        }),
        // Without an id of its own the list is drawn from the CUI.
        PanelItem::Split(split)
            if !split.id.is_empty()
                && matches!(
                    split.style,
                    ButtonStyle::SmallWithText | ButtonStyle::SmallWithoutText
                ) =>
        {
            Some(MoreTool {
                tool: tool_def(split.tools.first()?, intern)?,
                split: Some(split_to_item(split, intern)?),
                labelled: split.style == ButtonStyle::SmallWithText,
            })
        }
        _ => None,
    }
}

/// A panel of a ribbon tab of `main.cui` in the ribbon's own shape, made
/// once (see [`shipped`]).
pub struct Shipped {
    /// The panel's alias in `main.cui`.
    pub alias: &'static str,
    /// The module id of its tab (`draw`).
    pub module: String,
    /// Whether its tab is one of the tabs that come with OCS (not My Tools
    /// or Layout).
    pub on_shipped_tab: bool,
    pub native: Native,
}

/// Every panel of `main.cui`'s ribbon tabs in the ribbon's own shape, in
/// tab order, converted once for the whole run: the ribbon, the command
/// table and the slide-outs all read it.
pub fn shipped() -> &'static [Shipped] {
    static SHIPPED: std::sync::OnceLock<Vec<Shipped>> = std::sync::OnceLock::new();
    SHIPPED.get_or_init(|| {
        let main = crate::ui::cui::main_cui();
        let mut out = Vec::new();
        for tab in &main.ribbon_tabs {
            let Some(module) = tab_module(&tab.alias) else {
                continue;
            };
            let on_shipped_tab = super::user_tabs::shipped_module(&tab.alias).is_some();
            for alias in &tab.panels {
                let Some(panel) = main.ribbon_panel(alias) else {
                    continue;
                };
                if let Some(native) = to_native(panel, &module, &keep) {
                    out.push(Shipped {
                        alias: panel.alias.as_str(),
                        module: module.clone(),
                        on_shipped_tab,
                        native,
                    });
                }
            }
        }
        out
    })
}

/// CUI panel `panel` on tab `module` as the ribbon's own panel, when it is
/// in a shape the ribbon draws itself.
pub fn to_native(
    panel: &RibbonPanelDef,
    module: &str,
    intern: Intern<'_>,
) -> Option<Native> {
    let title = intern(if panel.title.trim().is_empty() {
        &panel.alias
    } else {
        &panel.title
    });
    let key = crate::modules::panel_extras::panel_key(module, title);
    let items = match panel.main_rows() {
        [first] => first.items.as_slice(),
        // Only the controls the running command gives it.
        [] if super::hatch_tab::has_trail(&key) => &[],
        _ => return None,
    };
    let mut tools = Vec::new();
    let mut trail = Vec::new();
    for item in items {
        match item {
            PanelItem::Control { kind, width, .. }
                if Some(*kind) == trail_for(&key) && width.min.is_none() && width.max.is_none() =>
            {
                trail.push(*kind)
            }
            item => {
                let column = match item {
                    PanelItem::SubPanel(rows) if rows.top_justify => column_items(rows, intern),
                    _ => None,
                };
                match column {
                    Some(column) => tools.extend(column),
                    None => tools.push(item_to_ribbon(item, intern)?),
                }
            }
        }
    }
    let extras = if panel.slide_id.is_empty() {
        if panel.launcher.is_some() || !panel.slideout_rows().is_empty() {
            return None;
        }
        None
    } else {
        let mut more = Vec::new();
        let mut layout = Layout::Grid;
        let mut rows = panel.slideout_rows();
        if let Some(rest) = property_rows(rows) {
            layout = Layout::Properties;
            rows = rest;
        }
        for (n, row) in rows.iter().enumerate() {
            if layout == Layout::Grid && n + 1 == rows.len() && row.title.is_empty() {
                if let Some(found) = single_control(row).and_then(control_layout) {
                    layout = found;
                    continue;
                }
            }
            more.push(MoreGroup {
                title: intern(&row.title),
                tools: row
                    .items
                    .iter()
                    .map(|item| more_tool(item, intern))
                    .collect::<Option<_>>()?,
            });
        }
        Some(PanelExtras {
            more,
            dialog: panel.launcher.as_deref().map(intern),
            dialog_label: intern(&panel.launcher_label),
            launcher: intern(&panel.launcher_anchor),
            key: intern(&key),
            id: intern(&panel.slide_id),
            layout,
        })
    };
    Some(Native {
        group: RibbonGroup { title, tools },
        extras,
        trail,
    })
}

fn print_icon(icon: &IconKind) -> String {
    match icon {
        IconKind::Glyph(text) => format!("glyph {text:?}"),
        IconKind::Svg(bytes) => format!(
            "svg {}",
            crate::ui::icons::builtin_icon_name(bytes).unwrap_or("UNNAMED")
        ),
    }
}

fn print_def(def: &ToolDef) -> String {
    format!(
        "{}|{}|{}|{:?}",
        def.id,
        def.label,
        print_icon(&def.icon),
        def.event
    )
}

/// What a slide-out and launcher are, written out.
pub fn print_extras(extras: Option<&PanelExtras>) -> String {
    let Some(e) = extras else {
        return "none".into();
    };
    let more: Vec<String> = e
        .more
        .iter()
        .map(|g| {
            let tools: Vec<String> = g
                .tools
                .iter()
                .map(|t| {
                    let list: Vec<String> = t
                        .list()
                        .iter()
                        .map(|(cmd, label, icon)| format!("{cmd}|{label}|{}", print_icon(icon)))
                        .collect();
                    format!("{} {:?} {list:?}", print_def(&t.tool), t.list_id())
                })
                .collect();
            format!("{:?}: {}", g.title, tools.join("; "))
        })
        .collect();
    format!(
        "dialog {:?} label {:?} launcher {:?} key {} id {} layout {:?} more {more:?}",
        e.dialog, e.dialog_label, e.launcher, e.key, e.id, e.layout
    )
}

#[cfg(test)]
#[path = "native_tests.rs"]
mod tests;
