//! Persisted IFC view metadata. Storage schema, generation and source scope
//! are explicit and independent; unrecognized combinations fail closed.
// SPDX-License-Identifier: GPL-3.0-or-later
use bim_drawing::input::ProjectionProfile;
use document::xdata::{ExtendedDataRecord, XDataValue};
use ocs_ifc::PlanModel;
const VIEW_APP: &str = "OPENAEC_IFC_XREF";
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub layers: ocs_ifc::layers::LayerMode,
    pub(super) project: String,
    pub(super) storey: String,
    pub(super) cut: f64,
    pub(super) depth: f64,
    pub(super) profile: ProjectionProfile,
    pub(super) token: Option<String>,
    /// Generation of the saved baseline, independent of the current engine.
    pub(super) accepted_generation: Option<u32>,
}

impl View {
    /// Whether this persisted view participates in tracked line correspondence.
    pub fn is_tracked(&self) -> bool {
        self.token.is_some()
    }

    /// The storey the plan is cut from, its cut height and its projection
    /// depth, as the reference was attached.
    pub fn storey(&self) -> &str {
        &self.storey
    }

    pub fn cut(&self) -> f64 {
        self.cut
    }

    pub fn depth(&self) -> f64 {
        self.depth
    }

    pub fn new(
        model: &PlanModel,
        storey_index: usize,
        cut: f64,
        depth: f64,
    ) -> Result<Self, String> {
        let project = model
            .project_global_id
            .clone()
            .ok_or("IFC project GlobalId is missing.")?;
        let storey = if model.storeys.is_empty() {
            String::new()
        } else {
            model
                .storeys
                .get(storey_index)
                .and_then(|s| s.global_id.clone())
                .ok_or("IFC storey GlobalId is missing.")?
        };
        Ok(Self {
            layers: ocs_ifc::layers::LayerMode::LegacyStandard,
            project,
            storey,
            cut,
            depth,
            profile: ProjectionProfile::SharedV2,
            token: None,
            accepted_generation: None,
        })
    }

    pub fn set_on_insert(&self, insert: &mut document::entities::Insert) {
        let mut record = ExtendedDataRecord::new(VIEW_APP);
        let version = if self.token.is_some() {
            "tracked-v1"
        } else {
            match self.profile {
                ProjectionProfile::OcsLegacyV1 => "v1",
                ProjectionProfile::SharedV2 => "v2",
                ProjectionProfile::Current => "v4",
            }
        };
        for value in [
            version.into(),
            self.project.clone(),
            self.storey.clone(),
            self.cut.to_string(),
            self.depth.to_string(),
        ] {
            record.add_value(XDataValue::String(value));
        }
        if self.profile != ProjectionProfile::OcsLegacyV1 {
            let revision = self.accepted_generation.unwrap_or(
                if self.profile == ProjectionProfile::SharedV2 {
                    2
                } else {
                    4
                },
            );
            record.add_value(XDataValue::String(format!(
                "bim-drawing.downward-plan/{revision}"
            )));
        }
        if let Some(token) = &self.token {
            record.add_value(XDataValue::String(token.clone()));
            match self.layers {
                ocs_ifc::layers::LayerMode::LegacyStandard => (),
                ocs_ifc::layers::LayerMode::Standard => record.add_value(XDataValue::String("layers/roles-1".into())),
                ocs_ifc::layers::LayerMode::LegacyObject => record.add_value(XDataValue::String("layers/object-1".into())),
                ocs_ifc::layers::LayerMode::Object => record.add_value(XDataValue::String("layers/object-2".into())),
                ocs_ifc::layers::LayerMode::Current => record.add_value(XDataValue::String("layers/inherit-1".into())),
            }
        }
        insert.common.extended_data.upsert_record(record);
    }

    pub(super) fn from_insert(insert: &document::entities::Insert) -> Option<Self> {
        let record = insert.common.extended_data.get_record(VIEW_APP)?;
        let (fields, layers) = match record.values.as_slice() {
            [XDataValue::String(v), _, _, _, _, _, _, XDataValue::String(mode)] if v == "tracked-v1" => {
                let mode = match mode.as_str() {
                    "layers/roles-1" => ocs_ifc::layers::LayerMode::Standard,
                    "layers/object-1" => ocs_ifc::layers::LayerMode::LegacyObject,
                    "layers/object-2" => ocs_ifc::layers::LayerMode::Object,
                    "layers/inherit-1" => ocs_ifc::layers::LayerMode::Current,
                    _ => return None,
                };
                (&record.values[..7],mode)
            }
            values => (values, ocs_ifc::layers::LayerMode::LegacyStandard),
        };
        let (values, profile, token, accepted_generation) = match fields {
            [XDataValue::String(version), ..] if version == "v1" && record.values.len() == 5 => (
                record.values.as_slice(),
                ProjectionProfile::OcsLegacyV1,
                None,
                None,
            ),
            [XDataValue::String(version), _, _, _, _, XDataValue::String(profile)]
                if version == "v2" && profile == "bim-drawing.downward-plan/2" =>
            {
                (&record.values[..5], ProjectionProfile::SharedV2, None, None)
            }
            [XDataValue::String(version), _, _, _, _, XDataValue::String(profile), XDataValue::String(token)]
                if version == "tracked-v1" && valid_token(token) =>
            {
                let (profile, generation) = match profile.as_str() {
                    "bim-drawing.downward-plan/2" => (ProjectionProfile::SharedV2, 2),
                    "bim-drawing.downward-plan/3" => (ProjectionProfile::Current, 3),
                    "bim-drawing.downward-plan/4" => (ProjectionProfile::Current, 4),
                    _ => return None,
                };
                (
                    &record.values[..5],
                    profile,
                    Some(token.clone()),
                    Some(generation),
                )
            }
            _ => return None,
        };
        let [XDataValue::String(_), XDataValue::String(project), XDataValue::String(storey), XDataValue::String(cut), XDataValue::String(depth)] =
            values
        else {
            return None;
        };
        Some(Self {
            layers,
            project: project.clone(),
            storey: storey.clone(),
            cut: cut.parse().ok()?,
            depth: depth.parse().ok()?,
            profile,
            token,
            accepted_generation,
        })
    }

    pub(super) fn elevation(&self, model: &PlanModel) -> Result<f64, String> {
        if model.project_global_id.as_deref() != Some(self.project.as_str()) {
            return Err(
                "The IFC file is from a different project. Attach it as a new reference.".into(),
            );
        }
        if self.storey.is_empty() && model.storeys.is_empty() {
            return Ok(self.cut);
        }
        let mut levels = model
            .storeys
            .iter()
            .filter(|s| s.global_id.as_deref() == Some(self.storey.as_str()));
        match (levels.next(), levels.next()) {
            (Some(level), None) => Ok(level.elevation + self.cut),
            _ => Err("The IFC storey is missing or its GlobalId is ambiguous.".into()),
        }
    }
}

impl View {
    pub fn tracked(&self, profile: ProjectionProfile, token: &str) -> Result<Self, String> {
        if profile == ProjectionProfile::OcsLegacyV1 || !valid_token(token) {
            return Err(
                "Tracked IFC view requires a supported generation and valid scope token".into(),
            );
        }
        let mut view = self.clone();
        view.profile = profile;
        view.token = Some(token.into());
        view.accepted_generation = Some(if profile == ProjectionProfile::SharedV2 {
            2
        } else {
            4
        });
        Ok(view)
    }
}
fn valid_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 128
        && token
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}
