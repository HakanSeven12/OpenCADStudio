// DIMOVERRIDE — set or clear per-object dimension-variable overrides.
//
// Variables and their values are gathered here; the assembled list is handed
// to `DIMOVERRIDE_APPLY <NAME=value;…>` (or `DIMOVERRIDE_APPLY CLEAR`), which
// asks for the dimensions and writes the overrides.

use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::entities::dim_override::{
    exact_text, named_var, parse_var_value, style_real, style_value_text, VarKind,
};
use crate::t;

/// The variables whose values are names: arrowhead blocks and the text style.
pub const NAMED_VALUE_VARS: [&str; 5] = ["DIMBLK", "DIMBLK1", "DIMBLK2", "DIMLDRBLK", "DIMTXSTY"];

/// What a named-value variable can take in the drawing, and its current value.
#[derive(Default)]
pub struct NamedValues {
    /// The current value of each of `NAMED_VALUE_VARS`, as shown in `<…>`.
    pub defaults: Vec<(String, String)>,
    pub blocks: Vec<String>,
    pub text_styles: Vec<String>,
}

/// The variable whose value is asked.
struct Pending {
    name: String,
    kind: VarKind,
    /// The current value as the prompt shows it.
    shown: String,
    /// The current value as Enter keeps it: a real in full, because the text
    /// shown is rounded.
    kept: String,
}

pub struct DimOverrideCommand {
    vars: Vec<(String, String)>,
    pending: Option<Pending>,
    /// The current dimension style, whose values are the defaults.
    style: Option<document::tables::DimStyle>,
    named: NamedValues,
}

impl DimOverrideCommand {
    pub fn new(style: Option<document::tables::DimStyle>, named: NamedValues) -> Self {
        Self {
            vars: Vec::new(),
            pending: None,
            style,
            named,
        }
    }

    /// Why a named value is refused: an arrowhead block that is neither
    /// standard nor in the drawing, or a text style the drawing lacks.
    fn named_refusal(&self, name: &str, value: &str) -> Option<String> {
        if name == "DIMTXSTY" {
            let known = self
                .named
                .text_styles
                .iter()
                .any(|style| style.eq_ignore_ascii_case(value.trim()));
            return (!known).then(|| t!("No style found.").into_owned());
        }
        let known = crate::entities::arrowheads::typed_standard_block(value).is_some()
            || self
                .named
                .blocks
                .iter()
                .any(|block| block.eq_ignore_ascii_case(value.trim()));
        (!known).then(|| crate::tf!("Block \"{value}\" not defined").into_owned())
    }

    /// Record `value` for the variable being asked, or say why it is refused.
    fn accept(&mut self, value: &str) -> CmdResult {
        let Some(pending) = self.pending.take() else {
            return CmdResult::NeedPoint;
        };
        let refused = if NAMED_VALUE_VARS.contains(&pending.name.as_str()) {
            self.named_refusal(&pending.name, value)
        } else {
            self.value_refusal(&pending.name, pending.kind, value)
        };
        if let Some(message) = refused {
            self.pending = Some(pending);
            return CmdResult::ReportError(message);
        }
        let name = pending.name;
        self.vars.retain(|(known, _)| *known != name);
        self.vars.push((name, value.to_string()));
        CmdResult::NeedPoint
    }

    fn value_refusal(&self, name: &str, kind: VarKind, value: &str) -> Option<String> {
        match (kind, parse_var_value(name, kind, value)) {
            // The jog angle is not a distance.
            (_, None) if kind == VarKind::Real && name != "DIMJOGANG" => {
                Some(t!("Requires numeric distance or two points.").into_owned())
            }
            (_, None) => Some(t!("DIMOVERRIDE: invalid value for this variable.").into_owned()),
            (_, Some(document::xdata::XDataValue::Real(number)))
                if number <= 0.0 && matches!(name, "DIMASZ" | "DIMTXT" | "DIMTSZ") =>
            {
                (number < 0.0).then(|| t!("Value must be positive.").into_owned())
            }
            _ => None,
        }
    }
}

impl CadCommand for DimOverrideCommand {
    fn name(&self) -> &'static str {
        "DIMOVERRIDE"
    }

    fn prompt(&self) -> String {
        match &self.pending {
            None if self.vars.is_empty() => {
                t!("DIMOVERRIDE  Enter dimension variable name to override or [Clear overrides]:")
                    .into_owned()
            }
            None => t!("DIMOVERRIDE  Enter dimension variable name to override:").into_owned(),
            // The reference names no variable here: "dimension variable".
            Some(pending) => format!(
                "DIMOVERRIDE  {}",
                crate::command::prompt::value_prompt(
                    t!("dimension variable").as_ref(),
                    &pending.shown
                )
            ),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.pending.is_some() || !self.vars.is_empty() {
            return Vec::new();
        }
        vec![CmdOption::new("Clear overrides", "CLEAR")]
    }

    fn input_kind(&self) -> InputKind {
        if matches!(&self.pending, Some(pending) if pending.kind == VarKind::Text) {
            InputKind::FreeText
        } else {
            InputKind::SingleToken
        }
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let value = text.trim();
        if self.pending.is_some() {
            if value.is_empty() {
                return None;
            }
            return Some(self.accept(value));
        }
        if value.is_empty() {
            return None;
        }
        let upper = value.to_ascii_uppercase();
        if self.vars.is_empty() && matches!(upper.trim_start_matches('_'), "C" | "CLEAR") {
            return Some(CmdResult::Dispatch("DIMOVERRIDE_APPLY CLEAR".to_string()));
        }
        if let Some(var) = NAMED_VALUE_VARS.iter().find(|var| **var == upper) {
            let current = self
                .named
                .defaults
                .iter()
                .find(|(name, _)| name == var)
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            self.pending = Some(Pending {
                name: upper,
                kind: VarKind::Text,
                kept: current.clone(),
                shown: current,
            });
            return Some(CmdResult::NeedPoint);
        }
        Some(match named_var(&upper) {
            Some((code, kind)) => {
                let style = self.style.as_ref();
                let shown = style
                    .and_then(|style| style_value_text(style, code))
                    .unwrap_or_default();
                let kept = style
                    .and_then(|style| style_real(style, code))
                    .map_or_else(|| shown.clone(), |value| exact_text(code, value));
                self.pending = Some(Pending {
                    name: upper,
                    kind,
                    shown,
                    kept,
                });
                CmdResult::NeedPoint
            }
            None => {
                CmdResult::ReportError(crate::tf!("Variable \"{upper}\" not found.").into_owned())
            }
        })
    }

    fn on_point(&mut self, _point: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        // Enter at the value keeps the current one.
        if let Some(pending) = &self.pending {
            let kept = pending.kept.clone();
            return self.accept(&kept);
        }
        if self.vars.is_empty() {
            return CmdResult::Cancel;
        }
        let spec: Vec<String> = self
            .vars
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        CmdResult::Dispatch(format!("DIMOVERRIDE_APPLY {}", spec.join(";")))
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}

/// Parse a `NAME=value;…` list into record pairs; the error names the first bad entry.
pub fn parse_spec(spec: &str) -> Result<Vec<(i16, document::xdata::XDataValue)>, String> {
    spec.split(';')
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| {
            let (name, value) = entry.split_once('=').unwrap_or((entry, ""));
            named_var(name)
                .and_then(|(code, kind)| Some((code, parse_var_value(name, kind, value)?)))
                .ok_or_else(|| entry.trim().to_string())
        })
        .collect()
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["DIMOVERRIDE"]
});

#[cfg(test)]
mod typed_unit_tests {
    use super::parse_spec;
    use crate::command::{CadCommand, CmdResult};
    use crate::entities::common::{set_unit_context, unit_context, UnitContext};
    use crate::entities::dim_override as ov;
    use document::xdata::XDataValue;

    #[test]
    fn an_override_list_reads_sizes_with_unit_names_and_factors_with_arithmetic() {
        let saved = unit_context();
        set_unit_context(UnitContext {
            insunits: 4,
            ..saved
        });
        let pairs = parse_spec("DIMASZ=2cm;DIMSCALE==3/2");
        let refused = parse_spec("DIMSCALE=2m");
        set_unit_context(saved);
        assert_eq!(
            pairs,
            Ok(vec![
                (ov::DIMASZ, XDataValue::Real(20.0)),
                (ov::DIMSCALE, XDataValue::Real(1.5)),
            ])
        );
        assert_eq!(refused, Err("DIMSCALE=2m".to_string()));
    }

    /// DIMOVERRIDE asking for `variable` in a drawing with a 0.18004 arrow and
    /// architectural units to 1/4".
    fn asking(variable: &str) -> super::DimOverrideCommand {
        let mut style = document::tables::DimStyle::new("Test");
        style.dimasz = 0.18004;
        style.dimtxt = 18.0;
        style.dimlfac = 2.0;
        let mut command = super::DimOverrideCommand::new(Some(style), Default::default());
        let _ = command.on_text_input(variable);
        command
    }

    /// The prompt for the value of `variable`.
    fn value_prompt(variable: &str) -> String {
        use crate::modules::prompt_units_test_support::{in_drawing_units, plain};
        plain(&in_drawing_units(|| asking(variable).prompt()))
    }

    #[test]
    fn the_current_value_shows_a_size_in_the_drawing_units_and_a_factor_as_a_decimal() {
        let size = value_prompt("DIMTXT");
        assert!(size.ends_with("<1'-6\">:"), "{size}");
        let factor = value_prompt("DIMLFAC");
        assert!(factor.ends_with("<2.00>:"), "{factor}");
    }

    #[test]
    fn enter_keeps_the_current_value_in_full_not_the_rounded_text() {
        use crate::modules::prompt_units_test_support::in_drawing_units;
        // The prompt rounds it to the 1/4" of LUPREC.
        assert!(value_prompt("DIMASZ").ends_with("<0 1/4\">:"));
        let line = in_drawing_units(|| {
            let mut command = asking("DIMASZ");
            let _ = command.on_enter();
            match command.on_enter() {
                CmdResult::Dispatch(line) => line,
                _ => panic!("the overrides go to DIMOVERRIDE_APPLY"),
            }
        });
        assert_eq!(line, "DIMOVERRIDE_APPLY DIMASZ=0.18004");
    }

    #[test]
    fn a_text_value_can_hold_a_space_and_a_number_cannot() {
        use crate::command::InputKind;
        assert!(matches!(
            asking("DIMPOST").input_kind(),
            InputKind::FreeText
        ));
        assert!(matches!(
            asking("DIMASZ").input_kind(),
            InputKind::SingleToken
        ));
    }

    #[test]
    fn the_jog_angle_shows_and_keeps_degrees() {
        let prompt = value_prompt("DIMJOGANG");
        assert!(prompt.ends_with("<45.00>:"), "{prompt}");
        let mut command = asking("DIMJOGANG");
        // Radians are out of the range of degrees.
        let Some(CmdResult::ReportError(refusal)) = command.on_text_input("0.7854") else {
            panic!("refused");
        };
        assert!(refusal.contains("invalid value"), "{refusal}");
        let _ = command.on_enter();
        let CmdResult::Dispatch(line) = command.on_enter() else {
            panic!("the overrides go to DIMOVERRIDE_APPLY");
        };
        assert_eq!(line, "DIMOVERRIDE_APPLY DIMJOGANG=45");
        assert_eq!(
            parse_spec("DIMJOGANG=45"),
            Ok(vec![(
                ov::DIMJOGANG,
                XDataValue::Real(std::f64::consts::FRAC_PI_4)
            )])
        );
    }

    #[test]
    fn only_a_refused_size_or_factor_asks_for_a_distance() {
        let refusal = |variable: &str| match asking(variable).on_text_input("abc") {
            Some(CmdResult::ReportError(message)) => message,
            _ => panic!("{variable} takes no text"),
        };
        for variable in ["DIMASZ", "DIMLFAC"] {
            let message = refusal(variable);
            assert!(message.contains("numeric distance"), "{message}");
        }
        for variable in ["DIMJOGANG", "DIMTAD"] {
            let message = refusal(variable);
            assert!(message.contains("invalid value"), "{message}");
        }
    }
}
