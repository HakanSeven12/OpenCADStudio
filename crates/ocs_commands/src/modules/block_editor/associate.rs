use crate::command::{CadCommand, CmdOption, CmdResult, InputKind, PointPickContext};
use crate::scene::block_actions::{self as actions, Kind, Parameter, XyKeyPoint};
use document::{Document, Handle};
use glam::DVec3;
use crate::command::result::DocumentEdit;

inventory::submit!(crate::command::CommandRegistration {
    names: &["BASSOCIATE"]
});

struct Candidate {
    handle: Handle,
    name: String,
    at: DVec3,
    kind: Kind,
    expected: document::objects::ObjectType,
}

pub struct AssociateCommand {
    document: u64,
    definition: Handle,
    candidates: Vec<Candidate>,
    parameters: Vec<Parameter>,
    action: Option<usize>,
    parameter: Option<usize>,
    context: Option<PointPickContext>,
}

impl AssociateCommand {
    pub fn new(
        document: u64,
        definition: Handle,
        doc: &Document,
        selected: Option<Handle>,
    ) -> Self {
        let orphaned = actions::association::orphaned(doc, definition);
        let candidates = actions::actions(doc, definition)
            .into_iter()
            .filter(|(h, _, _, _)| orphaned.contains(h))
            .map(|(handle, action, kind, _)| Candidate {
                handle,
                name: action.element.name.clone(),
                at: actions::v(action.display_location),
                kind,
                expected: doc.objects[&handle].clone(),
            })
            .collect::<Vec<_>>();
        let action = candidates
            .iter()
            .position(|candidate| Some(candidate.handle) == selected);
        Self {
            document,
            definition,
            candidates,
            parameters: actions::all_parameters(doc, definition),
            action,
            parameter: None,
            context: None,
        }
    }
    /// The action being associated.
    fn chosen_action(&self) -> Option<&Candidate> {
        self.action.and_then(|index| self.candidates.get(index))
    }
    /// The parameter it gets.
    fn chosen_parameter(&self) -> Option<&Parameter> {
        self.parameter.and_then(|index| self.parameters.get(index))
    }
    fn finish(&self, key_point: Option<XyKeyPoint>) -> CmdResult {
        // One of the two is still to be picked: ask for it.
        let (Some(action), Some(parameter)) = (self.chosen_action(), self.chosen_parameter())
        else {
            return CmdResult::NeedPoint;
        };
        CmdResult::Edit(DocumentEdit::AssociateBlockAction {
            document: self.document,
            definition: self.definition,
            action: action.handle,
            expected: Box::new(action.expected.clone()),
            parameter: parameter.handle,
            key_point,
        })
    }
    fn choose_parameter(&mut self, index: usize, clicked_key: Option<XyKeyPoint>) -> CmdResult {
        self.parameter = Some(index);
        let Some(kind) = self.chosen_action().map(|action| action.kind) else {
            return CmdResult::NeedPoint;
        };
        if matches!(kind, Kind::Move | Kind::Stretch | Kind::PolarStretch)
            && !self.parameters[index].point
        {
            clicked_key.map_or(CmdResult::NeedPoint, |key| self.finish(Some(key)))
        } else {
            self.finish(None)
        }
    }
}

impl CadCommand for AssociateCommand {
    fn name(&self) -> &'static str {
        "BASSOCIATE"
    }
    fn input_kind(&self) -> InputKind {
        if self.parameter.is_some() {
            InputKind::SingleToken
        } else {
            InputKind::FreeText
        }
    }
    fn prompt(&self) -> String {
        crate::t!(if self.action.is_none() {
            "BASSOCIATE  Select an unassociated action marker or enter its name:"
        } else if self.parameter.is_none() {
            "BASSOCIATE  Select a compatible parameter key point or enter its name:"
        } else if self.chosen_parameter().is_some_and(|p| p.xy) {
            "BASSOCIATE  Parameter key point [Base/X/Y/End] <End>:"
        } else {
            "BASSOCIATE  Parameter key point [Base/End] <End>:"
        })
        .into_owned()
    }
    fn options(&self) -> Vec<CmdOption> {
        if let Some(index) = self.parameter {
            let mut options = vec![CmdOption::new("Base", "Base")];
            if self.parameters[index].xy {
                options.extend([CmdOption::new("X", "X"), CmdOption::new("Y", "Y")]);
            }
            options.push(CmdOption::new("End", "End"));
            options
        } else {
            vec![]
        }
    }
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let text = text.trim();
        let Some(kind) = self.chosen_action().map(|action| action.kind) else {
            let matches = self
                .candidates
                .iter()
                .enumerate()
                .filter(|(_, candidate)| candidate.name.eq_ignore_ascii_case(text))
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            return Some(if matches.len() == 1 {
                self.action = Some(matches[0]);
                CmdResult::NeedPoint
            } else {
                CmdResult::ReportError(
                    crate::t!("Enter a unique unassociated action name or pick its marker.")
                        .into_owned(),
                )
            });
        };
        if self.parameter.is_none() {
            let matches = self
                .parameters
                .iter()
                .enumerate()
                .filter(|(_, p)| actions::compatible(p, kind) && p.name.eq_ignore_ascii_case(text))
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            return Some(if matches.len() == 1 {
                self.choose_parameter(matches[0], None)
            } else {
                CmdResult::ReportError(
                    crate::t!("Enter a unique compatible parameter name or pick its key point.")
                        .into_owned(),
                )
            });
        }
        let xy = self.chosen_parameter().is_some_and(|p| p.xy);
        let key = match text.to_ascii_uppercase().as_str() {
            "BASE" | "B" => Some(XyKeyPoint::Base),
            "END" | "E" => Some(XyKeyPoint::End),
            "X" if xy => Some(XyKeyPoint::X),
            "Y" if xy => Some(XyKeyPoint::Y),
            _ => None,
        };
        Some(key.map(|key| self.finish(Some(key))).unwrap_or_else(|| {
            CmdResult::ReportError(
                crate::t!("Choose an available parameter key point.").into_owned(),
            )
        }))
    }
    fn on_enter(&mut self) -> CmdResult {
        if self.parameter.is_some() {
            self.finish(Some(XyKeyPoint::End))
        } else {
            CmdResult::Cancel
        }
    }
    fn on_point(&mut self, point: DVec3) -> CmdResult {
        let Some(context) = self.context else {
            return CmdResult::ReportError(
                crate::t!("Enter an action or parameter name.").into_owned(),
            );
        };
        let Some(kind) = self.chosen_action().map(|action| action.kind) else {
            let chosen = crate::scene::view::projection::nearest_in_aperture(
                context.view,
                context.eye,
                context.bounds,
                point,
                context.aperture_px,
                self.candidates.iter().enumerate().map(|(index, _)| index),
                |index| self.candidates[*index].at,
            );
            return if let Some(index) = chosen {
                self.action = Some(index);
                CmdResult::NeedPoint
            } else {
                CmdResult::ReportError(
                    crate::t!("Pick an unassociated action marker.").into_owned(),
                )
            };
        };
        let chosen = crate::scene::view::projection::nearest_in_aperture(
            context.view,
            context.eye,
            context.bounds,
            point,
            context.aperture_px,
            self.parameters
                .iter()
                .enumerate()
                .filter(|(_, p)| actions::compatible(p, kind))
                .flat_map(|(index, p)| {
                    let mut points = vec![
                        (index, XyKeyPoint::Base, p.base),
                        (index, XyKeyPoint::End, p.end),
                    ];
                    if p.xy {
                        points.extend([
                            (index, XyKeyPoint::X, DVec3::new(p.end.x, p.base.y, p.end.z)),
                            (index, XyKeyPoint::Y, DVec3::new(p.base.x, p.end.y, p.end.z)),
                        ]);
                    }
                    points
                }),
            |candidate| candidate.2,
        );
        chosen
            .map(|(index, key, _)| self.choose_parameter(index, Some(key)))
            .unwrap_or_else(|| {
                CmdResult::ReportError(
                    crate::t!("Pick a compatible parameter key point.").into_owned(),
                )
            })
    }

    fn scene_placement(&self) -> Option<&dyn crate::command::ScenePlacement> {
        Some(self)
    }

    fn scene_placement_mut(&mut self) -> Option<&mut dyn crate::command::ScenePlacement> {
        Some(self)
    }
}

impl crate::command::ScenePlacement for AssociateCommand {
    fn wants_point_pick_context(&self) -> bool {
        self.parameter.is_none()
    }
    fn set_point_pick_context(&mut self, context: Option<PointPickContext>) {
        self.context = context;
    }
}
