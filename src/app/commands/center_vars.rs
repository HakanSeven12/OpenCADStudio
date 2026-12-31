//! CENTEREXE, CENTERLAYER, CENTERLTYPE, CENTERLTSCALE, CENTERLTYPEFILE,
//! CENTERCROSSSIZE, CENTERCROSSGAP and CENTERMARKEXE: the settings of new
//! centre marks and centre lines, with the reference's prompts and checks.

use crate::app::{Message, OpenCADStudio};
use crate::scene::centerline::CenterLineSettings;
use document::Document;
use iced::Task;

/// A cross size or gap as typed: a positive length, a positive factor of
/// the diameter (`0.1x`) or ByLinetype. Returns the factor when relative.
fn measure(value: &str) -> Option<Option<f64>> {
    let value = value.trim();
    if value.eq_ignore_ascii_case("ByLinetype") {
        return Some(None);
    }
    if let Some(factor) = value.strip_suffix(['x', 'X']) {
        let factor = factor.trim().parse::<f64>().ok()?;
        return (factor.is_finite() && factor > 0.0).then_some(Some(factor));
    }
    let length = value.parse::<f64>().ok()?;
    (length.is_finite() && length > 0.0).then_some(None)
}

/// One of these variables: what its prompt shows between angle brackets, and
/// what is wrong with a typed value, one line for each error.
struct CenterVar {
    name: &'static str,
    show: fn(&CenterLineSettings) -> String,
    errors: fn(&str, &mut Document) -> Vec<String>,
}

const VARS: [CenterVar; 8] = [
    CenterVar {
        name: "CENTEREXE",
        show: |settings| crate::entities::prompt_values::length(settings.extension),
        errors: |value, _| match value.parse::<f64>() {
            Ok(number) if number.is_finite() => Vec::new(),
            _ => vec![crate::tr!("center-cmd", "var-numeric")],
        },
    },
    CenterVar {
        name: "CENTERLAYER",
        show: |settings| {
            if settings.layer.trim() == "." || settings.layer.is_empty() {
                quoted(&crate::tr!("center-cmd", "var-use-current"))
            } else {
                quoted(&settings.layer)
            }
        },
        errors: |value, _| {
            if value.is_empty() {
                vec![crate::tr!("center-cmd", "var-layer")]
            } else {
                Vec::new()
            }
        },
    },
    CenterVar {
        name: "CENTERLTYPE",
        show: |settings| {
            if settings.linetype.trim() == "." {
                quoted(&crate::tr!("center-cmd", "var-use-current"))
            } else {
                quoted(&settings.linetype)
            }
        },
        errors: |value, document| {
            let known = value.is_empty()
                || value == "."
                || value.eq_ignore_ascii_case("ByLayer")
                || value.eq_ignore_ascii_case("ByBlock")
                || document.line_types.contains(value)
                || crate::io::linetypes::ensure_catalog_linetype(document, value);
            if known {
                Vec::new()
            } else {
                vec![crate::tr!("center-cmd", "var-ltype")]
            }
        },
    },
    CenterVar {
        name: "CENTERLTSCALE",
        show: |settings| crate::entities::prompt_values::decimal(settings.linetype_scale),
        errors: |value, _| match value.parse::<f64>() {
            Ok(number) if number.is_finite() && number > 0.0 => Vec::new(),
            _ => vec![crate::tr!("center-cmd", "var-ltscale")],
        },
    },
    CenterVar {
        name: LINETYPE_FILE,
        show: |settings| quoted(&settings.linetype_file),
        errors: |_, _| Vec::new(),
    },
    CenterVar {
        name: "CENTERCROSSSIZE",
        show: |settings| quoted(&settings.cross_size),
        errors: |value, _| match measure(value) {
            Some(_) => Vec::new(),
            None => vec![crate::tr!("center-cmd", "var-format")],
        },
    },
    CenterVar {
        name: "CENTERCROSSGAP",
        show: |settings| quoted(&settings.cross_gap),
        errors: |value, _| match measure(value) {
            Some(Some(factor)) if factor > 0.45 => vec![
                crate::tr!("center-cmd", "var-value"),
                crate::tr!("center-cmd", "var-gap"),
            ],
            Some(_) => Vec::new(),
            None => vec![crate::tr!("center-cmd", "var-format")],
        },
    },
    CenterVar {
        name: MARK_EXTENSIONS,
        show: |settings| if settings.mark_extensions { "ON" } else { "OFF" }.to_string(),
        errors: |value, _| match on_off(value) {
            Some(_) => Vec::new(),
            None => vec![crate::tr!("center-cmd", "var-markexe")],
        },
    },
];

const LINETYPE_FILE: &str = "CENTERLTYPEFILE";
const MARK_EXTENSIONS: &str = "CENTERMARKEXE";

pub(crate) const NAMES: [&str; VARS.len()] = {
    let mut names = [""; VARS.len()];
    let mut k = 0;
    while k < names.len() {
        names[k] = VARS[k].name;
        k += 1;
    }
    names
};

fn quoted(value: &str) -> String {
    format!("\"{value}\"")
}

/// `1`, `ON`, `0` or `OFF` as typed.
fn on_off(value: &str) -> Option<bool> {
    if value == "1" || value.eq_ignore_ascii_case("ON") {
        Some(true)
    } else if value == "0" || value.eq_ignore_ascii_case("OFF") {
        Some(false)
    } else {
        None
    }
}

fn variable(name: &str) -> Option<CenterVar> {
    VARS.into_iter().find(|variable| variable.name == name)
}

impl OpenCADStudio {
    fn center_variable_prompt(&mut self, variable: &CenterVar, i: usize) {
        let name = variable.name;
        let current = (variable.show)(&self.tabs[i].scene.centerline_settings());
        let prompt = if matches!(name, "CENTERLAYER" | "CENTERLTYPE") {
            crate::tr!(
                "center-cmd",
                "var-prompt-current",
                name = name,
                current = current
            )
        } else {
            crate::tr!("center-cmd", "var-prompt", name = name, current = current)
        };
        self.command_line.push_output(&prompt);
        self.pending.pending_setvar = Some(name.to_string());
    }

    /// `CENTEREXE [value]` (etc.) and `SETVAR CENTEREXE value`: prompt for a
    /// value, or check and store the one given; a rejected value is reported
    /// and asked for again.
    pub(crate) fn center_setvar(
        &mut self,
        name: &str,
        value: Option<&str>,
        i: usize,
    ) -> Task<Message> {
        let Some(variable) = variable(&name.to_ascii_uppercase()) else {
            return Task::none();
        };
        let Some(value) = value.map(|value| value.trim().trim_matches('"').to_string()) else {
            self.center_variable_prompt(&variable, i);
            return Task::none();
        };
        if variable.name == LINETYPE_FILE {
            #[cfg(target_arch = "wasm32")]
            if !value.is_empty()
                && !value.eq_ignore_ascii_case("acadiso.lin")
                && !value.eq_ignore_ascii_case("acad.lin")
            {
                return Task::perform(
                    crate::io::pick_linetype_file_web(),
                    |v0| Message::FileImport(crate::ui::messages::FileImportMsg::CenterlineLinetypeFilePicked(v0)),
                );
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Ok(source) = std::fs::read_to_string(&value) {
                crate::io::linetypes::populate_document_from_source(
                    &mut self.tabs[i].scene.session.document,
                    &source,
                    std::path::Path::new(&value).parent(),
                );
            }
        }
        let errors = (variable.errors)(&value, &mut self.tabs[i].scene.session.document);
        if !errors.is_empty() {
            for error in &errors {
                self.command_line.push_error(error);
            }
            self.center_variable_prompt(&variable, i);
            return Task::none();
        }
        let stored = match on_off(&value) {
            Some(on) if variable.name == MARK_EXTENSIONS => u8::from(on).to_string(),
            _ => value,
        };
        self.tabs[i].scene.set_centerline_setting(variable.name, &stored);
        self.tabs[i].dirty = true;
        Task::none()
    }
}
