//! A plugin control's tooltip (API v59) in a dialog or form panel.

use crate::ui::kit::{TipPosition, tooltip};

use super::*;

impl<'a> FormControlView<'a> {
    /// `control` as the form lays it out, under its tooltip if it has one.
    pub fn view_control_inner(
        &self,
        control: &'a DialogControl,
        parent_disabled: bool,
    ) -> Element<'a, Message> {
        self.tipped(control, self.view_control_bare(control, parent_disabled))
    }

    /// `control` as a field-group row, under its tooltip if it has one.
    pub(super) fn view_field_item(
        &self,
        control: &'a DialogControl,
        parent_disabled: bool,
    ) -> Element<'a, Message> {
        self.tipped(control, self.view_field_item_bare(control, parent_disabled))
    }

    fn tipped(&self, control: &DialogControl, shown: Element<'a, Message>) -> Element<'a, Message> {
        let by_row = |id: &&str| !self.marks.tips_by_row(id);
        match control.id().filter(by_row).and_then(|id| self.tooltips.get(id)) {
            Some(tip) => tooltip(shown, tip.as_str(), TipPosition::Bottom),
            None => shown,
        }
    }
}
