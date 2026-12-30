//! The value of a system variable as a plugin's `getvar` reads it: what SETVAR
//! shows, without the question SETVAR asks (#5849).

use super::*;
use SettingValue::{Number, Text};

/// A number, or anything else as text. The plugin host has a type of its own,
/// which the web build has not.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SettingValue {
    Number(f64),
    Text(String),
}

impl OpenCADStudio {
    /// The variable `name` (upper case) of tab `i`, when SETVAR knows it. An
    /// angle is in degrees and a point is `"x,y"`, as SETVAR takes them.
    pub(crate) fn setting_value(&mut self, i: usize, name: &str) -> Option<SettingValue> {
        use crate::entities::header_vars::HeaderValue;
        use crate::scene::frame;
        let flag = |on: bool| Some(Number(f64::from(u8::from(on))));
        let header = &self.tabs[i].scene.session.document.header;
        if let Some(var) = crate::entities::header_vars::find(name) {
            return match &var.value {
                HeaderValue::Real { get, .. } => Some(Number(get(header))),
                HeaderValue::Int { get, .. } => Some(Number(f64::from(get(header)))),
                HeaderValue::Bool { get, .. } => flag(get(header)),
            };
        }
        if let Some((code, _)) = crate::entities::dim_override::named_var(name) {
            return self.dimension_value(i, code);
        }
        if let Some(kind) = frame::kind_for_name(name) {
            let document = &self.tabs[i].scene.session.document;
            return Some(Number(frame::mode(document, kind, self.prefs.image_frame).into()));
        }
        match name {
            "FRAME" => {
                let document = &self.tabs[i].scene.session.document;
                Some(Number(frame::master_mode(document, self.prefs.image_frame).into()))
            }
            "LWDISPLAY" => flag(header.lineweight_display),
            "FACETRES" => Some(Number(header.facet_resolution)),
            "UCSICON" => Some(Number(f64::from(
                u8::from(self.prefs.show_ucs_icon) + 2 * u8::from(self.prefs.ucs_icon_at_origin),
            ))),
            "SAVETIME" => Some(Number(self.prefs.savetime_min.into())),
            "OSNAPZ" => Some(Number(self.osnapz().into())),
            "OSOPTIONS" => Some(Number(self.prefs.os_options.into())),
            "GEOMARKERVISIBILITY" => flag(crate::scene::scene_markers::shows_geographic_marker(
                &self.tabs[i].scene.session.document,
            )),
            "PROJMODE" => Some(Number(self.prefs.proj_mode.into())),
            "POLARANG" => Some(Number(self.prefs.polar_increment_deg.into())),
            "POLARMODE" => flag(self.prefs.polar_relative),
            "SNAPMODE" => flag(self.snapper.grid_snap()),
            "SNAPTYPE" => flag(self.prefs.isometric_drafting),
            "SNAPISOPAIR" => Some(Number(match self.prefs.iso_plane {
                crate::app::settings::IsoPlane::Left => 0.0,
                crate::app::settings::IsoPlane::Top => 1.0,
                crate::app::settings::IsoPlane::Right => 2.0,
            })),
            "GRIDMODE" => flag(self.panels_shown.show_grid),
            "QPMODE" => Some(Number(self.quick_properties_mode().into())),
            "QPLOCATION" => flag(self.prefs.quick_properties_float),
            "GRIDUNIT" | "SNAPUNIT" => {
                let spacing = self.tabs[i].scene.active_view_spacing();
                let [x, y] = if name == "SNAPUNIT" { spacing.snap } else { spacing.grid };
                Some(Text(format!("{x},{y}")))
            }
            "FILEDIA" => flag(crate::sys::file_dia()),
            #[cfg(not(target_arch = "wasm32"))]
            "LOGFILEMODE" => flag(crate::ui::log_file::log_file_mode()),
            #[cfg(not(target_arch = "wasm32"))]
            "LOGFILEPATH" => {
                Some(Text(crate::ui::log_file::log_file_folder_setting()))
            }
            "MSLTSCALE" | "ANNOALLVISIBLE" | "ANNOAUTOSCALE" | "SELECTIONANNODISPLAY"
            | "ANNOMONITOR" => Some(Number(self.anno_ranged_value(i, name).into())),
            _ => {
                // The settings SETVAR reads and writes through one table.
                let var = crate::app::sysvars::find(name)?;
                let (shown, _) = (var.run)(self, i, &name.to_owned(), &None).ok()?;
                let text = shown.split_once('=').map_or("", |(_, value)| value.trim());
                let value = crate::app::sysvars::typed_value(name, text);
                Some(value.parse().map_or_else(|_| Text(text.to_owned()), Number))
            }
        }
    }

    /// [`Self::setting_value`] as SETVAR shows it.
    pub(crate) fn setting_text(&mut self, i: usize, name: &str) -> Option<String> {
        Some(match self.setting_value(i, name)? {
            Number(value) => value.to_string(),
            Text(value) => value,
        })
    }

    /// The dimension variable stored under `code`: the override for the
    /// dimensions drawn next, else the current dimension style's.
    fn dimension_value(&self, i: usize, code: i16) -> Option<SettingValue> {
        use crate::entities::dim_override as ov;
        use document::xdata::XDataValue;
        let scene = &self.tabs[i].scene;
        let document = &scene.session.document;
        let current = &document.header.current_dimstyle_name;
        let style = document.dim_styles.iter().find(|s| s.name.eq_ignore_ascii_case(current));
        let overridden = scene
            .annotation_edits
            .dim_overrides
            .as_ref()
            .filter(|(owner, _)| owner.eq_ignore_ascii_case(current))
            .and_then(|(_, values)| values.iter().find(|(c, _)| *c == code));
        let text = match overridden.map(|(_, value)| value) {
            Some(XDataValue::Real(value)) => return Some(Number(*value)),
            Some(XDataValue::Integer16(value)) => return Some(Number((*value).into())),
            Some(XDataValue::String(value)) => value.clone(),
            _ => {
                let style = style?;
                if let Some(value) = ov::style_real(style, code) {
                    return Some(Number(value));
                }
                ov::style_value_text(style, code)?
            }
        };
        Some(match text.as_str() {
            "BYBLOCK" => Number(0.0),
            "BYLAYER" => Number(256.0),
            text => text.parse().map_or_else(|_| Text(text.to_owned()), Number),
        })
    }
}
