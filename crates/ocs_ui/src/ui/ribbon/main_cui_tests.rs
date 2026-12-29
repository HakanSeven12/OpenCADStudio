//! The ribbon `main.cui` holds: every command and picture resolves.

use super::user_tabs::shipped_module;
use crate::ui::cui::ribbon::{PanelItem, PanelRow};
use crate::ui::cui::{main_cui, Image};

fn resolves(image: &Image) -> bool {
    matches!(image, Image::Glyph(_) | Image::Text(_)) || image.picture().is_some()
}

/// Every tab names panels the file has; every button, list and list item
/// refers to a command of the file whose picture OCS has; every panel is
/// in the shape the ribbon's own code draws.
#[test]
fn every_ribbon_command_and_picture_resolves() {
    // A slide-out's split tool lists its options as text only.
    fn rows(list: &[PanelRow], panel: &str, slide: bool, bad: &mut Vec<String>) {
        for item in list.iter().flat_map(|row| &row.items) {
            match item {
                PanelItem::Button { tool, .. } => {
                    tools(std::slice::from_ref(tool), panel, true, bad)
                }
                PanelItem::Split(split) => {
                    if split.image.as_ref().is_some_and(|image| !resolves(image)) {
                        bad.push(format!("{panel}: the picture of list {}", split.id));
                    }
                    let (first, rest) = split.tools.split_at(split.tools.len().min(1));
                    tools(first, panel, true, bad);
                    tools(rest, panel, !slide, bad);
                }
                PanelItem::SubPanel(sub) => rows(sub, panel, slide, bad),
                PanelItem::Control { .. }
                | PanelItem::Separator
                | PanelItem::Spacer
                | PanelItem::Kept(_) => {}
            }
        }
        fn tools(
            list: &[crate::ui::cui::Tool],
            panel: &str,
            pictured: bool,
            bad: &mut Vec<String>,
        ) {
            for tool in list {
                if main_cui().command(&tool.cmd).is_none() {
                    bad.push(format!("{panel}: no command {:?}", tool.cmd));
                }
                if tool.command.trim().is_empty() {
                    bad.push(format!("{panel}: {:?} runs nothing", tool.cmd));
                }
                // The `_` is part of the name of a contextual tab's tool.
                if tool.command.starts_with('_')
                    && crate::ui::cui::xml::button_line(&tool.command) != tool.command
                {
                    bad.push(format!("{panel}: {} loses its `_`", tool.cmd));
                }
                match &tool.small {
                    Some(image) if resolves(image) => {}
                    None if !pictured => {}
                    other => bad.push(format!("{panel}: {} has picture {other:?}", tool.cmd)),
                }
            }
        }
    }
    let main = main_cui();
    let mut bad = Vec::new();
    let mut shipped = 0;
    for tab in &main.ribbon_tabs {
        let Some(_module) = shipped_module(&tab.alias) else {
            continue;
        };
        shipped += 1;
        for alias in &tab.panels {
            let Some(panel) = main.ribbon_panel(alias) else {
                bad.push(format!("{}: no panel {alias}", tab.alias));
                continue;
            };
            rows(panel.main_rows(), alias, false, &mut bad);
            rows(panel.slideout_rows(), alias, true, &mut bad);
        }
    }
    assert!(shipped >= 13, "only {shipped} shipped tabs");
    assert!(bad.is_empty(), "{bad:#?}");
}
