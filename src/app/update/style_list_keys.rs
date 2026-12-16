//! Up and Down in the lists of the style managers (text, dimension, table,
//! multileader, multiline) and of the Scale List, after a click in them.
//! The Linetype Manager has its own (`linetype_manager.rs`).

use super::*;
use crate::app::{ModalKind, StyleKind};
use crate::ui::style::dimstyle::{DsMsg, OVERRIDES};
use crate::ui::style::mleaderstyle::{MLeaderMsg, MlsMsg};
use crate::ui::style::mlstyle::MlMsg;
use crate::ui::style::scale_manager::ScaleManagerMsg;
use crate::ui::style::tablestyle::{TableStyleMsg, TsCellMsg};
use crate::ui::style::textstyle::TextStyleMsg;

impl OpenCADStudio {
    /// The multiline styles, as their manager lists them.
    pub(in crate::app) fn mline_style_list(&self) -> Vec<String> {
        use document::objects::ObjectType;
        let doc = &self.tabs[self.active_tab].scene.session.document;
        doc.objects
            .values()
            .filter_map(|o| match o {
                ObjectType::MLineStyle(s) => Some(s.name.clone()),
                _ => None,
            })
            .collect()
    }

    /// The table styles, as their manager lists them, its filter included.
    pub(in crate::app) fn table_style_list(&self) -> Vec<String> {
        use document::objects::ObjectType;
        let doc = &self.tabs[self.active_tab].scene.session.document;
        doc.objects
            .values()
            .filter_map(|o| match o {
                ObjectType::TableStyle(s) => Some(s.name.clone()),
                _ => None,
            })
            .filter(|name| {
                !self.table_style_manager.tablestyle_in_use_only
                    || self.style_in_use(StyleKind::Table, name)
            })
            .collect()
    }

    /// The multileader styles by name, each with whether it is annotative,
    /// and the names of those that multileaders use.
    pub(in crate::app) fn mleader_style_list(&self) -> (Vec<(String, bool)>, Vec<String>) {
        use document::objects::ObjectType;
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let mut styles: Vec<(String, bool)> = doc
            .objects
            .values()
            .filter_map(|o| match o {
                ObjectType::MultiLeaderStyle(s) => Some((s.name.clone(), s.is_annotative)),
                _ => None,
            })
            .collect();
        styles.sort_by_key(|(name, _)| name.to_lowercase());
        // A set: the lookup below runs once per object of the drawing.
        let used: std::collections::HashSet<document::Handle> = doc
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::MultiLeader(leader) => leader.style_handle,
                _ => None,
            })
            .collect();
        let in_use = doc
            .objects
            .iter()
            .filter_map(|(handle, o)| match o {
                ObjectType::MultiLeaderStyle(s) if used.contains(handle) => Some(s.name.clone()),
                _ => None,
            })
            .collect();
        (styles, in_use)
    }

    /// The rows that the list of the window `kind` shows, in its order, and
    /// the place of the selected one. `None`: not one of these windows.
    pub(super) fn style_list_rows(&self, kind: ModalKind) -> Option<(Vec<String>, Option<usize>)> {
        let (rows, selected) = match kind {
            ModalKind::TextStyle => (
                self.textstyle_list().0,
                &self.text_style_manager.textstyle_selected,
            ),
            ModalKind::DimStyle => {
                return Some(crate::ui::style::dimstyle::list_names(
                    &self.dim_style_view(),
                ));
            }
            ModalKind::TableStyle => (
                self.table_style_list(),
                &self.table_style_manager.tablestyle_selected,
            ),
            ModalKind::MLeaderStyle => {
                let (styles, in_use) = self.mleader_style_list();
                let only_used = self.style_dialogs.mls.in_use_only;
                let listed = crate::ui::style::mleaderstyle::listed(&styles, &in_use, only_used);
                (
                    listed.into_iter().map(|(name, _)| name.clone()).collect(),
                    &self.style_dialogs.mleaderstyle_selected,
                )
            }
            ModalKind::MlStyle => (
                self.mline_style_list(),
                &self.style_dialogs.mlstyle_selected,
            ),
            ModalKind::ScaleManager => {
                let rows = self.tabs[self.active_tab].scene.scale_names_in_list_order();
                // Scale names match in any letter case, as in the window.
                let at = rows.iter().position(|name| {
                    name.eq_ignore_ascii_case(&self.scale_list.scale_manager_selected)
                });
                return Some((rows, at));
            }
            _ => return None,
        };
        let at = rows.iter().position(|name| name == selected);
        Some((rows, at))
    }

    /// Whether Up and Down step the list of the window `kind`.
    pub(in crate::app) fn has_style_list_keys(&self, kind: ModalKind) -> bool {
        matches!(
            kind,
            ModalKind::TextStyle
                | ModalKind::DimStyle
                | ModalKind::TableStyle
                | ModalKind::MLeaderStyle
                | ModalKind::MlStyle
                | ModalKind::ScaleManager
        )
    }

    /// A click in a list gives it Up and Down; typing in a field of its
    /// window takes them back, so an arrow there does not leave the style.
    pub(super) fn note_style_list_keys(&mut self, msg: &Message) {
        let (kind, active) = match msg {
            Message::TextStyle(TextStyleMsg::DialogSelect(_) | TextStyleMsg::Context(_)) => {
                (ModalKind::TextStyle, true)
            }
            Message::TextStyle(
                TextStyleMsg::Edit { .. }
                | TextStyleMsg::Sample(_)
                | TextStyleMsg::Font(_)
                | TextStyleMsg::BigFont(_),
            ) => (ModalKind::TextStyle, false),
            Message::DimStyleDlg(
                DsMsg::Select(_) | DsMsg::SelectOverrides | DsMsg::Context(Some(_)),
            ) => (ModalKind::DimStyle, true),
            Message::DimStyleDlg(DsMsg::Text(..)) => (ModalKind::DimStyle, false),
            Message::TableStyle(TableStyleMsg::DialogSelect(_)) => (ModalKind::TableStyle, true),
            // The cell styles are a second list: a click there leaves this one.
            Message::TableStyle(
                TableStyleMsg::Edit { .. }
                | TableStyleMsg::CellEdit { .. }
                | TableStyleMsg::CellSelect(_),
            )
            | Message::TableStyleCells(
                TsCellMsg::BorderSpacing(_) | TsCellMsg::QuickRenameText(_),
            ) => (ModalKind::TableStyle, false),
            Message::MLeaderStyleDlg(MlsMsg::Select(_)) => (ModalKind::MLeaderStyle, true),
            Message::MLeader(MLeaderMsg::StyleEdit { .. }) => (ModalKind::MLeaderStyle, false),
            Message::Ml(MlMsg::StyleDialogSelect(_)) => (ModalKind::MlStyle, true),
            Message::Ml(MlMsg::StyleEdit { .. } | MlMsg::StyleElementEdit { .. }) => {
                (ModalKind::MlStyle, false)
            }
            Message::ScaleManager(ScaleManagerMsg::Select(_)) => (ModalKind::ScaleManager, true),
            _ => return,
        };
        self.style_manager.list_keys.entry(kind).or_default().active = active;
    }

    /// A card, a question or a name field is open over the list, or the
    /// selected style holds a value that it cannot apply: the list waits.
    fn style_list_waits(&self, kind: ModalKind) -> bool {
        if self.style_manager.style_rename.is_some() || self.style_manager.style_import.is_some() {
            return true;
        }
        match kind {
            ModalKind::TextStyle => {
                self.text_style_manager.textstyle_card.is_some()
                    || self.style_editor_blocked(StyleKind::Text)
            }
            ModalKind::DimStyle => {
                let d = &self.style_dialogs.dsd;
                d.notice.is_some()
                    || d.delete_ask.is_some()
                    || d.discard_ask.is_some()
                    || d.create.is_some()
                    || d.reload_ask.is_some()
                    || d.load.is_some()
                    || d.pick.is_some()
                    || d.compare.is_some()
                    || d.rename.is_some()
            }
            ModalKind::TableStyle => {
                let cards = &self.table_style_dialog.ts_cards;
                cards.create.is_some()
                    || cards.manage.is_some()
                    || cards.linetype.is_some()
                    || cards.load.is_some()
                    || cards.reload_ask.is_some()
                    || cards.quick_rename.is_some()
                    || cards.quick_notice.is_some()
                    || cards.quick_delete
            }
            ModalKind::MLeaderStyle => {
                let d = &self.style_dialogs.mls;
                d.notice.is_some()
                    || d.delete_ask.is_some()
                    || d.create.is_some()
                    || d.reload_ask.is_some()
                    || d.load.is_some()
                    || d.pick.is_some()
            }
            ModalKind::ScaleManager => {
                self.scale_list.scale_rename.is_some()
                    || self.scale_list.scale_reset_asking
                    || self.scale_list.scale_delete_asking
            }
            _ => false,
        }
    }

    /// Up or Down in the list of the window `kind`: the row above or below
    /// in the order shown, selected as a click selects it and kept in view.
    /// It stops at the first and the last row.
    pub(super) fn style_list_arrow(
        &mut self,
        kind: ModalKind,
        direction: ArrowKey,
    ) -> Task<Message> {
        let active = self
            .style_manager
            .list_keys
            .get(&kind)
            .is_some_and(|keys| keys.active);
        if !active || self.style_list_waits(kind) {
            return Task::none();
        }
        let Some((rows, at)) = self.style_list_rows(kind) else {
            return Task::none();
        };
        let Some(target) = crate::ui::list_keys::step(at, rows.len(), 1, direction) else {
            return Task::none();
        };
        let name = rows[target].clone();
        let selected = match kind {
            ModalKind::TextStyle => {
                self.update(Message::TextStyle(TextStyleMsg::DialogSelect(name.clone())))
            }
            ModalKind::DimStyle if name == OVERRIDES => {
                self.update(Message::DimStyleDlg(DsMsg::SelectOverrides))
            }
            ModalKind::DimStyle => self.update(Message::DimStyleDlg(DsMsg::Select(name.clone()))),
            ModalKind::TableStyle => self.update(Message::TableStyle(TableStyleMsg::DialogSelect(
                name.clone(),
            ))),
            ModalKind::MLeaderStyle => {
                self.update(Message::MLeaderStyleDlg(MlsMsg::Select(name.clone())))
            }
            ModalKind::MlStyle => self.update(Message::Ml(MlMsg::StyleDialogSelect(name.clone()))),
            ModalKind::ScaleManager => {
                // Not the click's message: with Ctrl held that adds a row.
                self.scale_list.scale_manager_multi = vec![name.clone()];
                self.load_scale_editor(&name);
                Task::none()
            }
            _ => Task::none(),
        };
        // A style with a change that is not applied asks first, or stays on
        // a value that it refuses: the list follows only a real move. The
        // step can also apply a change that moves the rows.
        let Some((rows, Some(at))) = self.style_list_rows(kind) else {
            return selected;
        };
        if rows[at] != name {
            return selected;
        }
        let id = crate::ui::style::style_manager::list_id(kind);
        let keys = self.style_manager.list_keys.entry(kind).or_default();
        Task::batch([selected, keys.show_row(id, at, rows.len())])
    }
}
