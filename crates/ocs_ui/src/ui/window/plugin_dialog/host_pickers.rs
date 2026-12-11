//! The host's own pickers in plugin windows (API v61): a layer, linetype or
//! text style name from the drawing, with the host's searchable list, and a
//! drawing colour, with the host's colour field.

use document::types::Color as AcadColor;
use iced::widget::{column, combo_box, text};
use ocs_plugin_api::dialog::{CadColor, HostTable};

use crate::ui::color_select::{ColorExtras, color_selector};
use crate::ui::messages::{ColorPickTarget, ColorWindowMsg};

use super::*;

const TABLES: [HostTable; 3] = [HostTable::Layer, HostTable::Linetype, HostTable::TextStyle];

/// The drawing's names each host picker lists, filled by the application
/// when a picker opens, and the colour field whose list is open.
#[derive(Debug, Clone)]
pub struct HostPickers {
    names: HashMap<HostTable, combo_box::State<String>>,
    open_color: Option<String>,
}

impl Default for HostPickers {
    fn default() -> Self {
        Self {
            names: TABLES
                .into_iter()
                .map(|table| (table, combo_box::State::new(Vec::new())))
                .collect(),
            open_color: None,
        }
    }
}

/// The name lists are the drawing's, read again at every opening; only the
/// open colour field is the window's own state.
impl PartialEq for HostPickers {
    fn eq(&self, other: &Self) -> bool {
        self.open_color == other.open_color
    }
}

impl HostPickers {
    /// The drawing's names of `table`, as the application read them.
    pub fn set_names(&mut self, table: HostTable, names: Vec<String>) {
        self.names.insert(table, combo_box::State::new(names));
    }

    /// Opens the colour list of the field `id`, or closes it when open.
    pub fn toggle_color(&mut self, id: &str) {
        self.open_color = match self.open_color.as_deref() {
            Some(open) if open == id => None,
            _ => Some(id.to_string()),
        };
    }

    pub fn close_color(&mut self) {
        self.open_color = None;
    }

    pub fn color_open(&self, id: &str) -> bool {
        self.open_color.as_deref() == Some(id)
    }

    fn names(&self, table: HostTable) -> Option<&combo_box::State<String>> {
        self.names.get(&table)
    }
}

/// The host's colour for a plugin's.
pub fn acad_color(color: CadColor) -> AcadColor {
    match color {
        CadColor::ByLayer => AcadColor::ByLayer,
        CadColor::ByBlock => AcadColor::ByBlock,
        CadColor::Index(index) => AcadColor::Index(index),
        CadColor::Rgb([r, g, b]) => AcadColor::Rgb { r, g, b },
    }
}

/// A plugin's colour for the host's; no colour at all reads as by layer.
pub fn cad_color(color: AcadColor) -> CadColor {
    match color {
        AcadColor::ByBlock => CadColor::ByBlock,
        AcadColor::Index(index) => CadColor::Index(index),
        AcadColor::Rgb { r, g, b } => CadColor::Rgb([r, g, b]),
        _ => CadColor::ByLayer,
    }
}

/// The messages of one plugin window's host pickers: its dialog's
/// (`panel` `None`) or a panel's.
#[derive(Clone)]
pub(crate) struct PickerMessages {
    pub panel: Option<String>,
}

impl PickerMessages {
    pub fn open_names(&self, table: HostTable) -> Message {
        match &self.panel {
            Some(p) => Message::PluginPanel(PluginPanelMsg::HostPickerOpen(p.clone(), table)),
            None => Message::PluginDialog(PluginDialogMsg::HostPickerOpen(table)),
        }
    }

    pub fn name(&self, id: &str, name: String) -> Message {
        match &self.panel {
            Some(p) => {
                Message::PluginPanel(PluginPanelMsg::TextChange(p.clone(), id.to_string(), name))
            }
            None => Message::PluginDialog(PluginDialogMsg::TextChange(id.to_string(), name)),
        }
    }

    pub fn toggle_color(&self, id: &str) -> Message {
        match &self.panel {
            Some(p) => {
                Message::PluginPanel(PluginPanelMsg::CadColorToggle(p.clone(), id.to_string()))
            }
            None => Message::PluginDialog(PluginDialogMsg::CadColorToggle(id.to_string())),
        }
    }

    pub fn color(&self, id: &str, color: CadColor) -> Message {
        match &self.panel {
            Some(p) => Message::PluginPanel(PluginPanelMsg::CadColorPick(
                p.clone(),
                id.to_string(),
                color,
            )),
            None => Message::PluginDialog(PluginDialogMsg::CadColorPick(id.to_string(), color)),
        }
    }

    /// The host's full colour window, its pick coming back to the field.
    pub fn more_colors(&self, id: &str, current: CadColor) -> Message {
        Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
            ColorPickTarget::PluginControl {
                panel: self.panel.clone(),
                id: id.to_string(),
            },
            acad_color(current),
        ))
    }
}

/// The name field of a host picker: the drawing's names of `table`, read
/// when the list opens, filtered as the user types.
pub(crate) fn host_name_field<'a>(
    pickers: &'a HostPickers,
    messages: PickerMessages,
    id: &str,
    table: HostTable,
    current: &str,
    is_disabled: bool,
) -> Element<'a, Message> {
    let Some(state) = pickers.names(table).filter(|_| !is_disabled) else {
        return text(current.to_string()).into();
    };
    let selected = current.to_string();
    let cid = id.to_string();
    let on_pick = messages.clone();
    combo_box(state, "", Some(&selected), move |name| {
        on_pick.name(&cid, name)
    })
    .on_open(messages.open_names(table))
    .input_style(crate::ui::kit::combo_style)
    .menu_style(crate::ui::kit::pick_menu_style)
    .width(Fill)
    .into()
}

/// The colour field of a host picker: by layer, by block, the index
/// colours and the full colour window, as an entity's colour row offers.
pub(crate) fn host_color_field<'a>(
    pickers: &HostPickers,
    messages: PickerMessages,
    id: &str,
    current: CadColor,
    is_disabled: bool,
) -> Element<'a, Message> {
    let extras = ColorExtras {
        by_layer: true,
        by_block: true,
        ..Default::default()
    };
    let cid = id.to_string();
    let on_pick = messages.clone();
    // A disabled field stays shut.
    let toggle = if is_disabled {
        Message::Noop
    } else {
        messages.toggle_color(id)
    };
    color_selector(
        acad_color(current),
        !is_disabled && pickers.color_open(id),
        extras,
        move |color| on_pick.color(&cid, cad_color(color)),
        toggle,
        messages.more_colors(id, current),
    )
}

/// The colour a colour field shows: what the user or the plugin set, else
/// the control's default.
pub(crate) fn current_cad_color(
    text_values: &HashMap<String, String>,
    id: &str,
    default: CadColor,
) -> CadColor {
    text_values
        .get(id)
        .and_then(|text| text.parse().ok())
        .unwrap_or(default)
}

impl<'a> FormControlView<'a> {
    fn picker_messages(&self) -> PickerMessages {
        PickerMessages {
            panel: self.panel_id.map(str::to_string),
        }
    }

    /// A host name picker under its label.
    pub(super) fn host_picker(
        &self,
        id: &'a str,
        label: &'a str,
        table: HostTable,
        default: &'a str,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let current = self.text_values.get(id).map_or(default, String::as_str);
        let field = host_name_field(
            self.host_pickers,
            self.picker_messages(),
            id,
            table,
            current,
            is_disabled,
        );
        column![text(label).size(11), field]
            .spacing(4)
            .width(Fill)
            .into()
    }

    /// A host colour field under its label.
    pub(super) fn cad_color_picker(
        &self,
        id: &'a str,
        label: &'a str,
        default: CadColor,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let current = current_cad_color(self.text_values, id, default);
        let field = host_color_field(
            self.host_pickers,
            self.picker_messages(),
            id,
            current,
            is_disabled,
        );
        column![text(label).size(11), field]
            .spacing(4)
            .width(Fill)
            .into()
    }
}
