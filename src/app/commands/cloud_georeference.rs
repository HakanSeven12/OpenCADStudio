//! The two boxes of Attach Point Cloud, Georeferenced and Scaled to grid:
//! what they do to where a cloud is placed, the state that the drawing keeps
//! of it, and what is said of a cloud that is not georeferenced.

use super::*;
use crate::command::requests::{CloudGeoreference, PointCloudPlacement};
use crate::entities::point_cloud_state::CloudState;
use crate::modules::civil::point_geodetic::combined_factor;
use crate::ui::window::pdf_dialogs::{PdfDialogMsg, PointCloudAttachState};
use document::entities::ExtendedEntityData;
use document::{Document, EntityType, Handle};
use glam::DVec3;

/// A cloud whose middle is nearer to 0,0 than this (metres) has hardly got
/// the coordinates of a survey.
const NEAR_ZERO: f64 = 1000.0;

/// The middle of a cloud's box in the drawing.
pub(super) fn middle(bounds: Option<[[f64; 3]; 2]>, insertion: DVec3, axes: [DVec3; 3]) -> DVec3 {
    let [low, high] = bounds.unwrap_or_default();
    let mid = |k: usize| (low[k] + high[k]) / 2.0;
    insertion + axes[0] * mid(0) + axes[1] * mid(1) + axes[2] * mid(2)
}

pub(super) fn near_zero(document: &Document, middle: DVec3) -> bool {
    let metres = crate::entities::units::insunits_to_mm(document.header.insertion_units).map_or(1.0, |mm| mm / 1000.0);
    middle.truncate().length() * metres < NEAR_ZERO
}

/// Scales the plan of a placement by the combined factor when the boxes ask
/// for it, about the point that stays in place. The Z axis and the level of
/// the origin are left as they are, so every point keeps its height. The
/// state to save comes back; none when no factor can be worked out.
pub(super) fn georeference(
    document: &Document,
    bounds: Option<[[f64; 3]; 2]>,
    placement: &mut PointCloudPlacement,
) -> Option<CloudState> {
    let said = placement.options.georeference;
    let mut state = CloudState { georeferenced: said.georeferenced, scaled: said.scaled, ..CloudState::default() };
    if !said.scales() {
        return Some(state);
    }
    let middle = middle(bounds, placement.insertion, placement.axes);
    let (factor, height) = match said.factor {
        Some(typed) => (typed, None),
        None => (combined_factor(document, middle)?.factor(), Some(middle.z)),
    };
    let fixed = said.fixed.unwrap_or(middle.truncate());
    let [x, y, z] = &mut placement.axes;
    let origin = &mut placement.insertion;
    // The plan of the cloud is its X and Y axes; across them nothing moves.
    let up = z.normalize_or(DVec3::Z);
    let mut away = *origin - fixed.extend(origin.z);
    away -= up * away.dot(up);
    if up == DVec3::Z {
        origin.x = fixed.x + away.x * factor;
        origin.y = fixed.y + away.y * factor;
    } else {
        *origin += away * (factor - 1.0);
    }
    *x *= factor;
    *y *= factor;
    state.scaled = true;
    state.factor = factor;
    state.height = height;
    Some(state)
}

/// What the window's boxes and fields say; the reason when a field that is
/// used does not read.
pub(super) fn typed(state: &PointCloudAttachState) -> Result<CloudGeoreference, String> {
    use crate::entities::common::{parse_prop, parse_typed_length, PropKind};
    let mut said = CloudGeoreference {
        georeferenced: state.georeferenced,
        scaled: state.scaled,
        ..CloudGeoreference::default()
    };
    if !said.scales() {
        return Ok(said);
    }
    // Left as worked out, the factor is worked out again where the cloud is
    // placed; without a coordinate system it has to be typed.
    let on_screen = state.insert_on_screen || state.scale_on_screen || state.rotation_on_screen;
    if state.factor_typed || (state.factor.is_empty() && !on_screen) {
        let factor = parse_prop(&state.factor, PropKind::Factor).filter(|v| *v > 0.0);
        said.factor = Some(factor.ok_or_else(|| {
            crate::t!("Type the combined scale factor, a positive number.").into_owned()
        })?);
    }
    if state.fixed_typed {
        let [Some(e), Some(n)] = [0, 1].map(|k| parse_typed_length(&state.fixed[k])) else {
            return Err("Requires numeric value.".to_string());
        };
        said.fixed = Some(glam::DVec2::new(e, n));
    }
    Ok(said)
}

/// The sentence for a cloud that is not on the coordinates of the survey.
pub(super) fn floating_text() -> String {
    crate::t!("Not georeferenced: the point cloud is at true size, not scaled, and is listed under Floating in the Point Cloud Manager.").into_owned()
}

pub(super) fn near_zero_text() -> String {
    crate::t!("The point cloud lies near 0,0. Is it georeferenced?").into_owned()
}

impl OpenCADStudio {
    /// Whether the drawing has a coordinate system with a scale factor.
    pub(in crate::app) fn has_projected_system(&self, i: usize) -> bool {
        let document = &self.tabs[i].scene.session.document;
        matches!(crate::io::crs::document_crs(document), Ok(Some(crs)) if !crs.is_geographic())
    }

    /// A box or a field of the georeferencing part of the window.
    pub(super) fn edit_cloud_georeference(&mut self, message: PdfDialogMsg) {
        let Some(state) = self.point_ui.point_cloud_attach.as_mut() else {
            return;
        };
        match message {
            PdfDialogMsg::CloudGeoreferenced(on) => state.georeferenced = on,
            PdfDialogMsg::CloudScaled(on) => state.scaled = on,
            PdfDialogMsg::CloudFactor(value) => {
                state.factor = value;
                state.factor_typed = true;
            }
            PdfDialogMsg::CloudFixed(k, value) => {
                state.fixed[k.min(1)] = value;
                state.fixed_typed = true;
            }
            _ => return,
        }
        self.refresh_cloud_georeference();
    }

    /// Works out what the window shows of the factor and the warnings, from
    /// the placement it has now.
    pub(super) fn refresh_cloud_georeference(&mut self) {
        use crate::entities::common::{parse_prop, parse_typed_length, PropKind};
        let document = &self.tabs[self.active_tab].scene.session.document;
        let there = matches!(crate::io::crs::document_crs(document), Ok(Some(crs)) if !crs.is_geographic());
        let Some(state) = self.point_ui.point_cloud_attach.as_mut() else {
            return;
        };
        // Where the cloud goes, when the window says all of it.
        let on_screen = state.insert_on_screen || state.scale_on_screen || state.rotation_on_screen;
        let middle = (!on_screen).then_some(()).and_then(|()| {
            let [x, y, z] = [0, 1, 2].map(|k| parse_typed_length(&state.insert[k]));
            let scale = parse_prop(&state.scale, PropKind::Factor)?;
            let turn = parse_prop(&state.rotation, PropKind::Angle)?.to_radians();
            let (sin, cos) = turn.sin_cos();
            let axes = [DVec3::new(cos, sin, 0.0), DVec3::new(-sin, cos, 0.0), DVec3::Z].map(|axis| axis * scale);
            Some(middle(state.bounds, DVec3::new(x?, y?, z?), axes))
        });
        let found = middle.and_then(|at| combined_factor(document, at).map(|found| (at, found)));
        if !state.factor_typed {
            state.factor = found.map_or(String::new(), |(_, found)| format!("{:.8}", found.factor()));
        }
        state.factor_note = match found {
            _ if state.factor_typed => crate::t!("Typed. East and north only: heights are not scaled.").into_owned(),
            Some((at, found)) => crate::tf!(
                "Grid {} × height {}, worked out at height {}. East and north only: heights are not scaled.",
                format!("{:.8}", found.grid),
                format!("{:.8}", found.height),
                format!("{:.3}", at.z)
            )
            .into_owned(),
            None if !there => crate::t!("The drawing has no coordinate system. Type the factor, or set the system with GEOGRAPHICLOCATION first.").into_owned(),
            None if on_screen => crate::t!("Worked out where the cloud is placed. East and north only: heights are not scaled.").into_owned(),
            None => crate::t!("No scale factor can be worked out at the position of the point cloud. Type it.").into_owned(),
        };
        if !state.fixed_typed {
            state.fixed = middle.map_or_else(Default::default, |at| [at.x, at.y].map(|v| format!("{v:.3}")));
        }
        state.warning = if !state.georeferenced {
            floating_text()
        } else if middle.is_some_and(|at| near_zero(document, at)) {
            near_zero_text()
        } else {
            String::new()
        };
    }

    /// What the command line says of the placement of a cloud just attached.
    pub(super) fn say_georeference(&mut self, i: usize, state: &CloudState, middle: DVec3) {
        if !state.georeferenced {
            self.command_line.push_warning(&floating_text());
            return;
        }
        if near_zero(&self.tabs[i].scene.session.document, middle) {
            self.command_line.push_warning(&near_zero_text());
        }
        let factor = format!("{:.8}", state.factor);
        match state.height {
            Some(height) => self.command_line.push_info(&crate::tf!(
                "Scaled in east and north by the combined factor (grid and height) {}, worked out at height {}. Heights are not scaled.",
                factor,
                format!("{height:.3}")
            )),
            None if state.factor != 1.0 => self.command_line.push_info(&crate::tf!(
                "Scaled in east and north by the typed combined factor (grid and height) {}. Heights are not scaled.",
                factor
            )),
            None => {}
        }
    }

    /// [`Self::warn_of_floating_clouds`] for every cloud of the drawing.
    pub(in crate::app) fn warn_of_all_floating_clouds(&mut self, i: usize) {
        let entities = self.tabs[i].scene.session.document.entities();
        let clouds: Vec<Handle> = entities
            .filter(|entity| matches!(entity, EntityType::Extended(extended) if matches!(extended.data, ExtendedEntityData::PointCloudEx(_))))
            .map(|entity| entity.common().handle)
            .collect();
        self.warn_of_floating_clouds(i, &clouds);
    }

    /// Before levels, volumes or a surface are taken from clouds: names those
    /// that are not georeferenced.
    pub(in crate::app) fn warn_of_floating_clouds(&mut self, i: usize, clouds: &[Handle]) {
        let document = &self.tabs[i].scene.session.document;
        let floating: Vec<String> = clouds
            .iter()
            .filter_map(|handle| match document.get_entity(*handle)? {
                EntityType::Extended(extended) => match &extended.data {
                    ExtendedEntityData::PointCloudEx(data) => (!CloudState::of(&extended.common).georeferenced).then(|| data.name.clone()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        for name in floating {
            self.command_line.push_warning(&crate::tf!("Point cloud \"{}\" is not georeferenced: its levels and positions are not those of the survey.", name));
        }
    }
}
