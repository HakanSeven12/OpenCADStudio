//! A palette panel's host pickers (API v61): a drawing name and a drawing
//! colour, as grid rows.

use ocs_plugin_api::dialog::{CadColor, HostTable};

use super::*;

impl PluginPanelState {
    fn picker_messages(&self) -> PickerMessages {
        PickerMessages {
            panel: Some(self.def.id.clone()),
        }
    }

    /// A host name picker as a grid row.
    pub(super) fn palette_host_picker<'a>(
        &'a self,
        id: &str,
        label: &str,
        table: HostTable,
        default: &str,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let current = self.text_values.get(id).map_or(default, String::as_str);
        let field = host_name_field(
            &self.host_pickers,
            self.picker_messages(),
            id,
            table,
            current,
            is_disabled,
        );
        grid_row(label, field)
    }

    /// A drawing colour field as a grid row.
    pub(super) fn palette_cad_color<'a>(
        &'a self,
        id: &str,
        label: &str,
        default: CadColor,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let current = current_cad_color(&self.text_values, id, default);
        let field = host_color_field(
            &self.host_pickers,
            self.picker_messages(),
            id,
            current,
            is_disabled,
        );
        grid_row(label, field)
    }
}
