//! The Quick Access Toolbar in the customization file: its items as the
//! ribbon draws them, and back.
//!
//! A command is a tool, a built-in (Undo, the lists, Switch Windows) a
//! control, a separator a separator. The ribbon draws no flyouts yet, so a
//! flyout shows its first tool.

use super::{ControlKind, QatDef, Tool, ToolbarItem};
use crate::ui::ribbon::{QatBuiltin, QatItem};

fn builtin(kind: ControlKind) -> Option<QatBuiltin> {
    Some(match kind {
        ControlKind::UndoList => QatBuiltin::Undo,
        ControlKind::RedoList => QatBuiltin::Redo,
        ControlKind::Layer => QatBuiltin::LayerCombo,
        ControlKind::SwitchWindows => QatBuiltin::SwitchWindows,
        ControlKind::UserInterface => QatBuiltin::UserInterface,
        ControlKind::Workspace => QatBuiltin::Workspace,
        ControlKind::Color => QatBuiltin::Color,
        ControlKind::Linetype => QatBuiltin::Linetype,
        ControlKind::Lineweight => QatBuiltin::Lineweight,
        ControlKind::TextStyle => QatBuiltin::TextStyle,
        ControlKind::DimStyle => QatBuiltin::DimStyle,
        ControlKind::MleaderStyle => QatBuiltin::MleaderStyle,
        ControlKind::TableStyle => QatBuiltin::TableStyle,
        ControlKind::DimLayer => QatBuiltin::DimLayer,
        ControlKind::MleaderLayer => QatBuiltin::MleaderLayer,
        ControlKind::CenterLayer => QatBuiltin::CenterLayer,
        ControlKind::PlotStyle => QatBuiltin::PlotStyle,
        ControlKind::VisualStyle => QatBuiltin::VisualStyle,
        ControlKind::NamedView => QatBuiltin::NamedView,
        ControlKind::Ucs => QatBuiltin::Ucs,
        ControlKind::ViewportScale => QatBuiltin::ViewportScale,
        ControlKind::TextLayer => QatBuiltin::TextLayer,
        ControlKind::TextFind => QatBuiltin::TextFind,
        ControlKind::TextHeight => QatBuiltin::TextHeight,
        ControlKind::XrefFade => QatBuiltin::XrefFade,
        _ => return None,
    })
}

/// Whether the Quick Access Toolbar can show control `kind`.
pub fn shows(kind: ControlKind) -> bool {
    builtin(kind).is_some()
}

/// The control list `builtin` is, when it is a list a ribbon panel can
/// hold (not the history buttons or the toolbar's own controls).
pub fn list_kind(builtin: QatBuiltin) -> Option<ControlKind> {
    match builtin {
        QatBuiltin::Undo
        | QatBuiltin::Redo
        | QatBuiltin::SwitchWindows
        | QatBuiltin::UserInterface => None,
        builtin => Some(control_of(builtin)),
    }
}

/// The control `builtin` stands for.
pub fn control_of(builtin: QatBuiltin) -> ControlKind {
    match builtin {
        QatBuiltin::Undo => ControlKind::UndoList,
        QatBuiltin::Redo => ControlKind::RedoList,
        QatBuiltin::LayerCombo => ControlKind::Layer,
        QatBuiltin::SwitchWindows => ControlKind::SwitchWindows,
        QatBuiltin::UserInterface => ControlKind::UserInterface,
        QatBuiltin::Workspace => ControlKind::Workspace,
        QatBuiltin::Color => ControlKind::Color,
        QatBuiltin::Linetype => ControlKind::Linetype,
        QatBuiltin::Lineweight => ControlKind::Lineweight,
        QatBuiltin::TextStyle => ControlKind::TextStyle,
        QatBuiltin::DimStyle => ControlKind::DimStyle,
        QatBuiltin::MleaderStyle => ControlKind::MleaderStyle,
        QatBuiltin::TableStyle => ControlKind::TableStyle,
        QatBuiltin::DimLayer => ControlKind::DimLayer,
        QatBuiltin::MleaderLayer => ControlKind::MleaderLayer,
        QatBuiltin::CenterLayer => ControlKind::CenterLayer,
        QatBuiltin::PlotStyle => ControlKind::PlotStyle,
        QatBuiltin::VisualStyle => ControlKind::VisualStyle,
        QatBuiltin::NamedView => ControlKind::NamedView,
        QatBuiltin::Ucs => ControlKind::Ucs,
        QatBuiltin::ViewportScale => ControlKind::ViewportScale,
        QatBuiltin::TextLayer => ControlKind::TextLayer,
        QatBuiltin::TextFind => ControlKind::TextFind,
        QatBuiltin::TextHeight => ControlKind::TextHeight,
        QatBuiltin::XrefFade => ControlKind::XrefFade,
    }
}

/// The QAT's items as the ribbon draws them. `file` resolves flyouts.
pub fn to_ribbon(def: &QatDef, file: &super::CuiFile) -> Vec<QatItem> {
    to_ribbon_placed(def, file)
        .into_iter()
        .map(|(_, item)| item)
        .collect()
}

/// [`to_ribbon`], each item with its place in `def` (an item the ribbon
/// cannot draw is left out).
pub fn to_ribbon_placed(def: &QatDef, file: &super::CuiFile) -> Vec<(usize, QatItem)> {
    def.items
        .iter()
        .enumerate()
        .filter_map(|(at, item)| ribbon_item(item, file).map(|item| (at, item)))
        .collect()
}

/// One item of the QAT as the ribbon draws it.
fn ribbon_item(item: &ToolbarItem, file: &super::CuiFile) -> Option<QatItem> {
    match item {
        ToolbarItem::Tool(tool) => Some(QatItem::Command(ribbon_line(&tool.command))),
        ToolbarItem::Separator => Some(QatItem::Separator),
        ToolbarItem::Kept(_) => None,
        ToolbarItem::Control(kind, _) => builtin(*kind).map(QatItem::Builtin),
        ToolbarItem::Flyout(flyout) => {
            file.toolbar(&flyout.target)?
                .items
                .iter()
                .find_map(|item| match item {
                    ToolbarItem::Tool(tool) => Some(QatItem::Command(ribbon_line(&tool.command))),
                    _ => None,
                })
        }
    }
}

/// The widths `def` gives its lists, in its order; `None` for a list's own.
pub fn widths(def: &QatDef) -> Vec<(QatBuiltin, Option<u16>)> {
    def.items
        .iter()
        .filter_map(|item| match item {
            ToolbarItem::Control(kind, width) => builtin(*kind).map(|b| (b, *width)),
            _ => None,
        })
        .collect()
}

/// The ribbon's QAT items as the customization file keeps them, each tool
/// with an id of its own and each list with its width in `widths` (those
/// the file had, in its order).
pub fn from_ribbon(items: &[QatItem], widths: &[(QatBuiltin, Option<u16>)]) -> QatDef {
    let mut widths = widths.to_vec();
    let mut ids: Vec<String> = Vec::new();
    let items = items
        .iter()
        .map(|item| match item {
            QatItem::Command(command) => {
                let base: String = command
                    .to_ascii_lowercase()
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                    .collect();
                let base = format!("qat.{}", base.trim_matches('-'));
                let id = super::edit::unique(&base, |id| ids.iter().any(|known| known == id));
                ids.push(id.clone());
                ToolbarItem::Tool(Tool {
                    id,
                    title: command.clone(),
                    command: command.clone(),
                    ..Tool::default()
                })
            }
            QatItem::Builtin(b) => {
                let width = widths
                    .iter()
                    .position(|(held, _)| held == b)
                    .and_then(|at| widths.remove(at).1);
                ToolbarItem::Control(control_of(*b), width)
            }
            QatItem::Separator => ToolbarItem::Separator,
        })
        .collect();
    QatDef { items }
}

/// The command line the ribbon's QAT holds for a macro: `^C^C_QSAVE` →
/// `QSAVE`; one with pauses or Enters stays as it is.
fn ribbon_line(macro_: &str) -> String {
    super::xml::macro_as_line(macro_).unwrap_or_else(|| macro_.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ribbon_item_maps_both_ways() {
        let mut items = vec![
            QatItem::Command("QSAVE".into()),
            QatItem::Separator,
            QatItem::Command("ZOOM E".into()),
        ];
        for kind in ControlKind::ALL {
            // The text and block editor controls stay on their own tab.
            assert!(!(kind.ribbon_only() && shows(kind)), "{kind:?}");
            if let Some(b) = builtin(kind) {
                assert_eq!(control_of(b), kind);
                items.push(QatItem::Builtin(b));
            }
        }
        // Each list keeps the width the file gave it, also when others come
        // or go before it.
        let set: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                QatItem::Builtin(b) => Some(*b),
                _ => None,
            })
            .zip(100..)
            .map(|(b, w)| (b, Some(w)))
            .collect();
        let def = from_ribbon(&items, &set);
        assert_eq!(to_ribbon(&def, &super::super::CuiFile::default()), items);
        assert_eq!(widths(&def), set);
        items.retain(|item| *item != QatItem::Builtin(set[0].0));
        assert_eq!(widths(&from_ribbon(&items, &set)), set[1..]);
    }
}
