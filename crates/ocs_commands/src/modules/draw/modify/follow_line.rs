// FOLLOWLINE: a line that follows another one at a fixed distance (#3765),
// also one inside an external reference.
//
//   1. Distance, or Detach / Rebind for lines that already follow
//   2. Pick the line to follow, 3. pick the side; repeats until Enter

use document::{EntityType, Handle};
use glam::DVec3;

use crate::command::result::{DocumentEdit, FollowLineEdit};
use crate::command::{CadCommand, CmdOption, CmdResult};
use crate::entities::follow_line::Follow;
use crate::modules::draw::defaults;

#[derive(Clone, Copy)]
enum Step {
    Distance,
    Source { distance: f64 },
    Side { distance: f64, source: (Handle, DVec3) },
    Detach,
    Rebind,
    NewSource { line: Handle },
}

pub struct FollowLineCommand {
    step: Step,
    picked: Option<EntityType>,
}

impl Default for FollowLineCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl FollowLineCommand {
    pub fn new() -> Self {
        Self { step: Step::Distance, picked: None }
    }

    fn take(&mut self, distance: f64) -> CmdResult {
        defaults::set_offset_dist(distance.max(1e-9));
        self.step = Step::Source { distance };
        CmdResult::NeedPoint
    }
}

impl CadCommand for FollowLineCommand {
    fn name(&self) -> &'static str {
        "FOLLOWLINE"
    }

    fn prompt(&self) -> String {
        match self.step {
            Step::Distance => {
                let current = crate::entities::prompt_values::length(defaults::get_offset_dist());
                crate::tr!("follow-line", "distance", current = current)
            }
            Step::Source { .. } => crate::tr!("follow-line", "source"),
            Step::Side { .. } => crate::tr!("follow-line", "side"),
            Step::Detach => crate::tr!("follow-line", "detach"),
            Step::Rebind => crate::tr!("follow-line", "rebind"),
            Step::NewSource { .. } => crate::tr!("follow-line", "new-source"),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::Distance => vec![
                CmdOption::new("Detach", "D"),
                CmdOption::new("Rebind", "R"),
                CmdOption::enter(&crate::entities::prompt_values::length(
                    defaults::get_offset_dist(),
                )),
            ],
            _ => Vec::new(),
        }
    }

    fn wants_text_input(&self) -> bool {
        matches!(self.step, Step::Distance)
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if !matches!(self.step, Step::Distance) {
            return None;
        }
        match text.trim().to_uppercase().as_str() {
            "D" | "DETACH" => self.step = Step::Detach,
            "R" | "REBIND" => self.step = Step::Rebind,
            _ => {
                let distance = crate::entities::common::parse_typed_length(text.trim())?;
                if distance < 0.0 {
                    return crate::command::refuse_value("Value must be positive.");
                }
                return Some(self.take(distance));
            }
        }
        Some(CmdResult::NeedPoint)
    }

    fn needs_entity_pick(&self) -> bool {
        !matches!(self.step, Step::Distance | Step::Side { .. })
    }

    fn on_entity_pick(&mut self, handle: Handle, point: DVec3) -> CmdResult {
        let Some(picked) = self.picked.take().filter(|_| !handle.is_null()) else {
            return CmdResult::NeedPoint;
        };
        match self.step {
            Step::Detach | Step::Rebind => {
                let follows = matches!(&picked, EntityType::Line(line)
                    if Follow::read(&line.common.extended_data).is_some());
                if !follows {
                    return CmdResult::ReportError(crate::tr!("follow-line", "not-following"));
                }
                if matches!(self.step, Step::Detach) {
                    return CmdResult::Edit(DocumentEdit::FollowLine(FollowLineEdit::Detach(handle)));
                }
                self.step = Step::NewSource { line: handle };
                CmdResult::NeedPoint
            }
            _ if !matches!(picked, EntityType::Line(_) | EntityType::Insert(_)) => {
                CmdResult::ReportError(crate::tr!("follow-line", "no-line"))
            }
            Step::Source { distance } => {
                self.step = Step::Side { distance, source: (handle, point) };
                CmdResult::NeedPoint
            }
            Step::NewSource { line } => {
                self.step = Step::Rebind;
                CmdResult::Edit(DocumentEdit::FollowLine(FollowLineEdit::Rebind {
                    line,
                    source: (handle, point),
                }))
            }
            Step::Distance | Step::Side { .. } => CmdResult::NeedPoint,
        }
    }

    fn on_point(&mut self, side: DVec3) -> CmdResult {
        let Step::Side { distance, source } = self.step else {
            return CmdResult::NeedPoint;
        };
        self.step = Step::Source { distance };
        CmdResult::Edit(DocumentEdit::FollowLine(FollowLineEdit::Create { distance, source, side }))
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Distance => self.take(defaults::get_offset_dist()),
            _ => CmdResult::Done,
        }
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::PickInjection for FollowLineCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(entity);
    }
}

impl crate::command::EntityPickOptions for FollowLineCommand {
    fn typed_point_picks_entity(&self) -> bool {
        true
    }
}

inventory::submit!(crate::command::CommandStart::new(&["FOLLOWLINE"], || {
    Box::new(FollowLineCommand::new())
}));
