//! The variables of Quick Properties and the tooltip with an object's
//! properties: QPMODE and the ROLLOVER ones.

use super::OpenCADStudio;

/// The ROLLOVER variables, each with its range.
const ROLLOVER_VARS: [(&str, u8, u8); 4] = [
    ("ROLLOVERTIPS", 0, 1),
    ("ROLLOVEROPACITY", 10, 100),
    ("ROLLOVERSELECTIONSET", 0, 2),
    ("ROLLOVERPARAMS", 0, 1),
];

/// ROLLOVERTIPS, ROLLOVEROPACITY, ROLLOVERSELECTIONSET and ROLLOVERPARAMS.
pub(super) fn setvar_rollover(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
) -> Result<(String, bool), String> {
    let Some((_, min, max)) = ROLLOVER_VARS.iter().find(|(var, ..)| var == name) else {
        return Err(format!("{name}: unknown variable."));
    };
    let Some(text) = value else {
        let now = match name.as_str() {
            "ROLLOVERTIPS" => app.prefs.rollover_tips.into(),
            "ROLLOVEROPACITY" => app.prefs.rollover_opacity,
            "ROLLOVERSELECTIONSET" => app.prefs.rollover_selection_set,
            _ => app.prefs.rollover_params.into(),
        };
        return Ok((format!("{name} = {now}"), false));
    };
    let value = text.trim().parse::<u8>().ok();
    let Some(value) = value.filter(|value| (min..=max).contains(&value)) else {
        return Err(format!("{name}: integer from {min} to {max} required."));
    };
    match name.as_str() {
        "ROLLOVERTIPS" => app.prefs.rollover_tips = value != 0,
        "ROLLOVEROPACITY" => app.prefs.rollover_opacity = value,
        "ROLLOVERSELECTIONSET" => app.prefs.rollover_selection_set = value,
        _ => app.prefs.rollover_params = value != 0,
    }
    Ok((format!("{name} = {value}"), true))
}

impl OpenCADStudio {
    /// QPMODE: 0 off, 1 for every object, 2 for the kinds in the list.
    pub(super) fn quick_properties_mode(&self) -> u8 {
        match (
            self.prefs.quick_properties,
            self.prefs.quick_properties_listed,
        ) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => 2,
        }
    }
}
