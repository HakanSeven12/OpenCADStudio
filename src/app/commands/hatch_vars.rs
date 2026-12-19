//! HPNAME: the pattern a new hatch starts with. Session only: not saved and
//! not part of the profile; it starts as `_SOLID`. Typed alone it asks for
//! the name; `SETVAR HPNAME name` sets it. `.` is the pattern file's first
//! pattern; a name the pattern file does not have is refused.
//! HPSCALE and HPANG (degrees) are the scale and angle it starts with, also
//! for the session only (#5263).

use crate::app::{Message, OpenCADStudio};
use crate::modules::draw::draw::hatch::{
    hpang, hpname, hpname_value, hpscale, set_hpang, set_hpname, set_hpscale,
};
use iced::Task;

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec![
    "HPNAME", "HPSCALE", "HPANG"
]));

impl OpenCADStudio {
    pub(super) fn dispatch_hatch_var(&mut self, cmd: &str) -> Option<Task<Message>> {
        let rest = cmd.strip_prefix("SETVAR ").map(str::trim).unwrap_or(cmd);
        let (name, value) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let name = match name.trim_start_matches(['_', '.']).to_ascii_uppercase().as_str() {
            "HPNAME" => "HPNAME",
            "HPSCALE" => "HPSCALE",
            "HPANG" => "HPANG",
            _ => return None,
        };
        let value = value.trim();
        if value.is_empty() {
            let current = match name {
                "HPNAME" => format!("\"{}\"", hpname()),
                "HPSCALE" => hpscale().to_string(),
                _ => hpang().to_string(),
            };
            self.command_line.push_output(
                crate::tf!("Enter new value for {name} <{current}>:", name = name).as_ref(),
            );
            self.pending.pending_setvar = Some(name.to_string());
            return Some(Task::none());
        }
        let number = || value.parse::<f64>().ok();
        let accepted = match name {
            "HPNAME" => hpname_value(value).map(|pattern| set_hpname(&pattern)).is_some(),
            "HPSCALE" => number().is_some_and(set_hpscale),
            _ => number().is_some_and(set_hpang),
        };
        if !accepted {
            let message = match name {
                "HPNAME" => crate::t!("Cannot set HPNAME to that value."),
                "HPSCALE" => crate::t!("Value must be positive and nonzero."),
                _ => crate::t!("Requires a number."),
            };
            self.command_line.push_output(message.as_ref());
            self.command_line.push_output("*Invalid*");
        }
        Some(Task::none())
    }
}

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 50,
    dispatch: |app, cmd, _i| app.dispatch_hatch_var(cmd),
});
