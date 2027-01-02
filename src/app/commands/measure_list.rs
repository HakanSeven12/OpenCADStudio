//! The list that `MEASURELENGTH` and `MEASUREAREA` keep beside the drawing:
//! a line per part with a × that takes it out, the total, and the units.
//!
//! Every click in it is a step of the command, `<command>STEP …`.

use super::*;
use crate::app::tool_form::{FormRead, ToolForm};
use crate::app::ModalKind;
use crate::command::CadCommand;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogEvent, DialogRow, HorizontalAlign};

/// The units a length can be read and shown in, with their size in metres.
const UNITS: [(&str, i16, f64); 8] = [
    ("mm", 4, 0.001),
    ("cm", 5, 0.01),
    ("m", 6, 1.0),
    ("km", 7, 1000.0),
    ("in", 1, 0.0254),
    ("ft", 2, 0.3048),
    ("yd", 10, 0.9144),
    ("mi", 3, 1609.344),
];

#[derive(Default)]
pub(in crate::app) struct MeasureList {
    /// The drawing it measures, and the command that does.
    tab: Option<u64>,
    command: &'static str,
    /// Its window is open.
    open: bool,
    /// "Select objects" runs for the list.
    pub(super) selecting: bool,
    /// The unit of the drawing and the one to show, as places in [`UNITS`]:
    /// the drawing's own format without a second one.
    from: usize,
    to: Option<usize>,
    /// Decimals of a converted value: those of the drawing (LUPREC).
    places: usize,
}

impl MeasureList {
    /// `value` in the unit to show, rounded for the eye only.
    fn converted(&self, value: f64, power: i32) -> Option<String> {
        let (from, to) = (UNITS[self.from], UNITS[self.to?]);
        let places = self.places.clamp(3, 8);
        let mark = if power == 2 { "²" } else { "" };
        let text = format!("{:.places$} {}{mark}", value * (from.2 / to.2).powi(power), to.0);
        Some(crate::entities::common::without_negative_zero(text))
    }

    pub(super) fn length(&self, value: f64) -> String {
        self.converted(value, 1).unwrap_or_else(|| crate::entities::prompt_values::length(value))
    }

    pub(super) fn area(&self, value: f64) -> String {
        self.converted(value, 2).unwrap_or_else(|| crate::entities::prompt_values::area(value))
    }

    pub(super) fn set_units(&mut self, from: usize, to: Option<usize>) {
        self.from = from.min(UNITS.len() - 1);
        self.to = to.filter(|to| *to < UNITS.len());
    }
}

impl OpenCADStudio {
    /// Whether the list of a running command stands beside drawing `i`.
    pub(in crate::app) fn measures_beside(&self, i: usize) -> bool {
        self.dialogs.measure_list.tab == Some(self.tabs[i].id)
    }

    pub(super) fn measures_in_list(&self, i: usize, command: &str) -> bool {
        self.measures_beside(i) && self.dialogs.measure_list.command == command
    }

    /// The command whose list is open.
    pub(in crate::app) fn open_measure_list(&self) -> Option<&'static str> {
        let list = &self.dialogs.measure_list;
        (list.open && self.tool_form().is_some()).then_some(list.command)
    }

    /// The list outlived its command: another one took its place.
    pub(in crate::app) fn measure_list_lost_its_command(&self) -> bool {
        let list = &self.dialogs.measure_list;
        let Some(tab) = list.tab else { return false };
        let runs = |command: &Option<Box<dyn CadCommand>>| {
            command.as_ref().is_some_and(|command| command.name() == list.command || list.selecting)
        };
        !self.tabs.iter().any(|t| t.id == tab && (runs(&t.active_cmd) || runs(&t.suspended_cmd)))
    }

    /// An empty list for `command` in drawing `i`, in the drawing's units.
    pub(super) fn start_measure_list(&mut self, i: usize, command: &'static str) {
        self.close_measure_list();
        let header = &self.tabs[i].scene.session.document.header;
        let (units, places) = (header.insertion_units, header.linear_unit_precision.max(0) as usize);
        self.dialogs.measure_list = MeasureList {
            tab: Some(self.tabs[i].id),
            command,
            places,
            from: UNITS.iter().position(|(_, code, _)| *code == units).unwrap_or(0),
            ..Default::default()
        };
    }

    /// Show `lines` (what, how much) and their total. `mode`: what a pick takes.
    pub(super) fn show_measure_list(
        &mut self,
        title: String,
        mode: Option<DialogControl>,
        lines: Vec<(String, String)>,
        total: String,
    ) {
        let state = &self.dialogs.measure_list;
        // The window keeps the size it opens with: there is room for a few
        // rows from the start, and more of them scroll.
        const ROOM: usize = 6;
        let count = lines.len();
        let mut lines = lines.into_iter();
        let rows = (0..count.max(ROOM))
            .map(|index| {
                let (title, note) = lines.next().unzip();
                DialogControl::ListRow {
                    id: format!("row{index}"),
                    title: title.unwrap_or_else(|| " ".into()),
                    detail: None,
                    detail_style: Default::default(),
                    mark: None,
                    button: note.as_ref().map(|_: &String| "×".into()),
                    note,
                    icon: None,
                    tree: Default::default(),
                    heads_group: false,
                }
            })
            .collect();
        let units: Vec<String> = UNITS.iter().map(|(name, ..)| name.to_string()).collect();
        let shown = std::iter::once(crate::t!("As in the drawing").into_owned()).chain(units.iter().cloned()).collect();
        let choice = |id: &str, label: &str, options: Vec<String>, default_index: usize| DialogControl::Choice {
            id: id.into(),
            label: crate::i18n::translate(label).into_owned(),
            options,
            default_index,
        };
        let button = |id: &str, label: &str| DialogControl::Button {
            id: id.into(),
            label: crate::i18n::translate(label).into_owned(),
            action: None,
            align_h: None,
            width: None,
        };
        let mut def = DialogDef::new(title);
        if let Some(mode) = mode {
            def = def.with_control(mode);
        }
        let mut def = def
            .with_control(DialogControl::Scroll { controls: rows, max_height: 140.0 })
            .with_control(DialogControl::Label { id: "total".into(), text: total, align_h: Some(HorizontalAlign::Right) })
            .with_row(DialogRow::new(vec![
                choice("from", "Drawing unit", units, state.from),
                choice("to", "Show in", shown, state.to.map_or(0, |to| to + 1)),
            ]))
            .with_row(DialogRow::new(vec![button("copy", "Copy Total"), button("clear", "Clear")]));
        if state.to.is_none() {
            def.disabled = vec!["from".into()];
        }
        def.disabled.extend((count..ROOM).map(|index| format!("row{index}")));
        if count == 0 {
            def.disabled.extend(["copy".to_string(), "clear".to_string()]);
        }
        def.submit_label = crate::t!("Done").into_owned();
        def.cancel_label = crate::t!("Cancel").into_owned();
        def.width = Some(430.0);
        if self.open_measure_list().is_some() {
            self.replace_plugin_dialog(def);
        } else {
            self.dialogs.measure_list.open = true;
            self.open_tool_form(def, ToolForm { event: list_event, accept: |app, _| app.measure_step("done") });
        }
    }

    /// The list goes with its command, and what it counted.
    pub(super) fn close_measure_list(&mut self) {
        let had = std::mem::take(&mut self.dialogs.measure_list).open;
        self.dialogs.total_length = Default::default();
        self.dialogs.picked_areas = Default::default();
        if had && self.tool_form().is_some() && self.focus_dialog(ModalKind::PluginDialog) {
            self.close_active_modal();
            self.tool_ui.tool_windows.retain(|tool| tool.kind != ModalKind::PluginDialog);
        }
    }

    /// A step of the command the list belongs to.
    pub(in crate::app) fn measure_step(&mut self, line: &str) -> Task<Message> {
        let command = self.dialogs.measure_list.command;
        match line {
            // These end the command as well.
            "done" | "cancel" => self.update(Message::Command(format!("{command}STEP {line}"))),
            _ if command == "MEASUREAREA" => self.area_step(self.active_tab, line),
            _ => self.length_step(self.active_tab, line),
        }
    }
}

fn list_event(app: &mut OpenCADStudio, event: &DialogEvent) -> Task<Message> {
    if !app.measures_beside(app.active_tab) {
        return Task::none();
    }
    let values = &event.current_values;
    let line = match event.control_id.as_str() {
        "mode" if values.index("mode") == 1 => "whole".to_string(),
        "mode" => "segments".into(),
        "clear" => "clear".into(),
        "copy" => "copy".into(),
        "from" | "to" => {
            app.dialogs.measure_list.set_units(values.index("from"), values.index("to").checked_sub(1));
            "units".into()
        }
        id => match id.strip_prefix("row") {
            Some(row) if event.action == "button" => format!("remove {row}"),
            _ => return Task::none(),
        },
    };
    app.measure_step(&line)
}
