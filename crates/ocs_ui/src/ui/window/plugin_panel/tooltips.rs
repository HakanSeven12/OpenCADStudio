//! A plugin control's tooltip (API v59) in a palette-style dock panel.

use crate::ui::kit::{TipPosition, tooltip};

use super::*;

impl PluginPanelState {
    /// `control` as the palette lays it out, under its tooltip if it has one.
    pub(super) fn view_control_inner<'a>(
        &'a self,
        control: &'a DialogControl,
        parent_disabled: bool,
    ) -> Element<'a, Message> {
        self.tipped(control, self.view_control_bare(control, parent_disabled))
    }

    /// `control` as a grid row, under its tooltip if it has one.
    pub(super) fn view_field_item<'a>(
        &'a self,
        control: &'a DialogControl,
        parent_disabled: bool,
    ) -> Element<'a, Message> {
        self.tipped(control, self.view_field_item_bare(control, parent_disabled))
    }

    fn tipped<'a>(
        &self,
        control: &DialogControl,
        shown: Element<'a, Message>,
    ) -> Element<'a, Message> {
        let by_row = |id: &&str| !self.marks.tips_by_row(id);
        match control.id().filter(by_row).and_then(|id| self.def.tooltips.get(id)) {
            Some(tip) => tooltip(shown, tip.as_str(), TipPosition::Bottom),
            None => shown,
        }
    }
}
