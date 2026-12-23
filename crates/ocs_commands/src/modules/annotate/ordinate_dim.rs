use document::entities::{Dimension, DimensionOrdinate};
use document::types::Vector3;
use document::EntityType;
use glam::DVec3;

use crate::command::{
    CadCommand, CmdOption, CmdResult, DimensionAssociationInput, DimensionPreview, InputKind,
    WorkingPlane,
};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::scene::model::wire_model::WireModel;
use crate::t;
use crate::command::result::HostRequest;
use crate::command::result::DocumentEdit;

pub fn tool() -> ToolDef {
    ToolDef {
        id: "DIMORDINATE",
        label: "Ordinate",
        icon: IconKind::Svg(include_bytes!("../../../../../assets/icons/dim_ordinate.svg")),
        event: ModuleEvent::Command("DIMORDINATE".to_string()),
    }
}

enum Step {
    FeaturePoint,
    LeaderEndpoint { feature: DVec3 },
}

#[derive(Clone, Copy)]
enum DatumMode {
    Automatic,
    X,
    Y,
}

pub struct OrdinateDimCommand {
    step: Step,
    plane: WorkingPlane,
    datum_mode: DatumMode,
    text_override: Option<String>,
    awaiting_text: bool,
    text_angle: Option<f64>,
    awaiting_angle: bool,
}

impl Default for OrdinateDimCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl OrdinateDimCommand {
    pub fn new() -> Self {
        Self {
            step: Step::FeaturePoint,
            plane: WorkingPlane::default(),
            datum_mode: DatumMode::Automatic,
            text_override: None,
            awaiting_text: false,
            text_angle: None,
            awaiting_angle: false,
        }
    }

    fn editor_anchor(&self) -> DVec3 {
        match self.step {
            Step::FeaturePoint => DVec3::ZERO,
            Step::LeaderEndpoint { feature } => feature,
        }
    }

    fn build_dimension(&self, feature: DVec3, point: DVec3) -> EntityType {
        let feature = self.plane.to_local(feature);
        // The leader stays level with the feature, whatever height the pick had.
        let point = self.plane.to_local(point).with_z(feature.z);
        let is_x = match self.datum_mode {
            DatumMode::Automatic => is_x_type(feature, point),
            DatumMode::X => true,
            DatumMode::Y => false,
        };
        let mut dim = DimensionOrdinate::new(v3(feature), v3(point), is_x);
        crate::entities::dimension::set_dimension_text_override(
            &mut dim.base,
            self.text_override.clone(),
        );
        if let Some(angle) = self.text_angle {
            dim.base.text_rotation = angle;
        }
        dim.refresh_measurement();
        self.plane
            .place_entity(EntityType::Dimension(Box::new(Dimension::Ordinate(dim))))
    }
}

impl CadCommand for OrdinateDimCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "DIMORDINATE"
    }

    fn prompt(&self) -> String {
        if self.awaiting_text {
            return t!("DIMORDINATE  Enter dimension text (blank = measured value):").into_owned();
        }
        if self.awaiting_angle {
            return t!("DIMORDINATE  Specify text angle:").into_owned();
        }
        match self.step {
            Step::FeaturePoint => t!("DIMORDINATE  Specify feature location:").into_owned(),
            Step::LeaderEndpoint { .. } => {
                t!("DIMORDINATE  Specify leader endpoint [Xdatum/Ydatum/Mtext/Text/Angle]:")
                    .into_owned()
            }
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            Step::FeaturePoint => {
                self.step = Step::LeaderEndpoint { feature: pt };
                CmdResult::NeedPoint
            }
            Step::LeaderEndpoint { feature } => CmdResult::Edit(DocumentEdit::CommitDimension {
                entity: self.build_dimension(feature, pt),
                association: DimensionAssociationInput::Infer(None),
                preserve_base_style: false,
                continue_command: false,
            }),
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.awaiting_text {
            self.awaiting_text = false;
            return CmdResult::NeedPoint;
        }
        if self.awaiting_angle {
            self.awaiting_angle = false;
            return CmdResult::NeedPoint;
        }
        CmdResult::Cancel
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn input_kind(&self) -> InputKind {
        if self.awaiting_text {
            InputKind::FreeText
        } else if self.awaiting_angle {
            InputKind::SingleToken
        } else {
            InputKind::Point
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        !self.awaiting_text && !self.awaiting_angle
    }

    fn options(&self) -> Vec<CmdOption> {
        if matches!(self.step, Step::LeaderEndpoint { .. })
            && !self.awaiting_text
            && !self.awaiting_angle
        {
            vec![
                CmdOption::new("Xdatum", "XDATUM"),
                CmdOption::new("Ydatum", "YDATUM"),
                CmdOption::new("MText", "MTEXT"),
                CmdOption::new("Text", "TEXT"),
                CmdOption::new("Angle", "ANGLE"),
            ]
        } else {
            Vec::new()
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.awaiting_text {
            let value = text.trim();
            self.text_override = if value.is_empty() || value == "<>" {
                None
            } else {
                Some(value.to_string())
            };
            self.awaiting_text = false;
            return Some(CmdResult::NeedPoint);
        }
        if self.awaiting_angle {
            let value = text.trim();
            self.text_angle = if value.is_empty() {
                None
            } else {
                crate::entities::common::parse_typed_angle(value)
            };
            self.awaiting_angle = false;
            return Some(CmdResult::NeedPoint);
        }
        if !matches!(self.step, Step::LeaderEndpoint { .. }) {
            return None;
        }
        match text.trim().to_ascii_uppercase().as_str() {
            "X" | "XDATUM" => {
                self.datum_mode = DatumMode::X;
                Some(CmdResult::NeedPoint)
            }
            "Y" | "YDATUM" => {
                self.datum_mode = DatumMode::Y;
                Some(CmdResult::NeedPoint)
            }
            "T" | "TEXT" => {
                self.awaiting_text = true;
                Some(CmdResult::NeedPoint)
            }
            "M" | "MTEXT" => Some(CmdResult::Request(HostRequest::SuspendForMTextInput {
                pos: self.editor_anchor(),
                initial: self.text_override.clone().unwrap_or_default(),
                height: 2.5,
            })),
            "A" | "ANGLE" => {
                self.awaiting_angle = true;
                Some(CmdResult::NeedPoint)
            }
            _ => None,
        }
    }

    fn on_editor_closed(&mut self, _committed: bool) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        let feature = match self.step {
            Step::LeaderEndpoint { feature } => feature,
            _ => return None,
        };
        let feature = self.plane.to_local(feature);
        let pt = self.plane.to_local(pt).with_z(feature.z);
        let is_x = match self.datum_mode {
            DatumMode::Automatic => is_x_type(feature, pt),
            DatumMode::X => true,
            DatumMode::Y => false,
        };
        let dim = DimensionOrdinate::new(v3(feature), v3(pt), is_x);
        let points = crate::entities::dimension::ordinate_leader_points(&dim, 0.44, 0.0, None);
        Some(preview_wire(
            points
                .into_iter()
                .map(|point| self.plane.to_world(DVec3::new(point.x, point.y, point.z)))
                .collect(),
        ))
    }

    fn dimension_input(&self) -> Option<&dyn crate::command::DimensionInput> {
        Some(self)
    }

    fn dimension_input_mut(&mut self) -> Option<&mut dyn crate::command::DimensionInput> {
        Some(self)
    }

    fn text_editing(&self) -> Option<&dyn crate::command::TextEditing> {
        Some(self)
    }

    fn text_editing_mut(&mut self) -> Option<&mut dyn crate::command::TextEditing> {
        Some(self)
    }
}

inventory::submit!(crate::command::CommandStart::new(&["DIMORDINATE"], || {
    Box::new(OrdinateDimCommand::new())
}));

impl crate::command::TextEditing for OrdinateDimCommand {
    fn on_editor_text(&mut self, value: String) {
        let value = value.trim();
        self.text_override = if value.is_empty() || value == "<>" {
            None
        } else {
            Some(value.to_string())
        };
    }
}

impl crate::command::DimensionInput for OrdinateDimCommand {
    fn dimension_preview(&self, cursor: DVec3) -> Option<Vec<DimensionPreview>> {
        let Step::LeaderEndpoint { feature } = self.step else {
            return None;
        };
        Some(vec![DimensionPreview::current_style(
            self.build_dimension(feature, cursor),
        )])
    }
}

fn v3(p: DVec3) -> Vector3 {
    Vector3::new(p.x, p.y, p.z)
}

fn is_x_type(feature: DVec3, leader: DVec3) -> bool {
    let dx = (leader.x - feature.x).abs();
    let dy = (leader.y - feature.y).abs();
    dy > dx
}

fn preview_wire(points: Vec<DVec3>) -> WireModel {
    WireModel::solid_f64(
        "dimordinate_preview".into(),
        points.into_iter().map(|point| point.to_array()).collect(),
        WireModel::CYAN,
        false,
    )
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["DIMORDINATE"]
}); // OrdinateDimCommand
