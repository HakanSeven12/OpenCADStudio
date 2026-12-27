// VIEWTITLE and SCALEBAR: a title and a scale bar that follow the scale of a
// layout viewport.
//
// Workflow:
//   1. Select the viewport (skipped when one is selected, or the layout
//      has only one)
//   2. VIEWTITLE: enter the view name (skipped when the viewport has one)
//   3. Specify the insertion point, or Enter for the place below the viewport
//      SCALEBAR: Units switches between metric and imperial first
//
// The host does the rest (`app::commands::view_marks`), handed
// `_VIEWMARKFOR command viewport` and
// `_VIEWMARKPLACE command viewport units point name`.

use document::{EntityType, Handle};
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult};
use crate::entities::view_mark::Units;
use crate::modules::{IconKind, ModuleEvent, ToolDef};

pub const TITLE: &str = "VIEWTITLE";
pub const BAR: &str = "SCALEBAR";

pub fn title_tool() -> ToolDef {
    ToolDef {
        id: TITLE,
        label: "View Title",
        icon: IconKind::Svg(include_bytes!("../../../../../assets/icons/view_title.svg")),
        event: ModuleEvent::Command(TITLE.to_string()),
    }
}

pub fn bar_tool() -> ToolDef {
    ToolDef {
        id: BAR,
        label: "Scale Bar",
        icon: IconKind::Svg(include_bytes!("../../../../../assets/icons/scale_bar.svg")),
        event: ModuleEvent::Command(BAR.to_string()),
    }
}

enum Step {
    Pick,
    Name(Handle),
    Place(Handle),
}

pub struct ViewMarkCommand {
    command: &'static str,
    step: Step,
    picked: Option<EntityType>,
    units: Units,
    /// The name on offer, then the one that was given.
    name: String,
}

impl ViewMarkCommand {
    /// Asks for the viewport of `command`.
    pub fn pick(command: &'static str) -> Self {
        Self {
            command,
            step: Step::Pick,
            picked: None,
            units: Units::Metric,
            name: String::new(),
        }
    }

    /// Asks for the name of `viewport`, with `offered` on Enter, and then
    /// where its title goes.
    pub fn name(viewport: Handle, offered: String) -> Self {
        Self {
            step: Step::Name(viewport),
            name: offered,
            ..Self::pick(TITLE)
        }
    }

    /// Asks where the title or the bar of `viewport` goes.
    pub fn place(command: &'static str, viewport: Handle, units: Units) -> Self {
        Self {
            step: Step::Place(viewport),
            units,
            ..Self::pick(command)
        }
    }

    fn done(&self, viewport: Handle, point: &str) -> CmdResult {
        CmdResult::Dispatch(format!(
            "_VIEWMARKPLACE {} {:X} {} {point} {}",
            self.command,
            viewport.value(),
            self.units.key(),
            self.name
        ))
    }
}

impl CadCommand for ViewMarkCommand {
    fn name(&self) -> &'static str {
        self.command
    }

    fn prompt(&self) -> String {
        let step = match self.step {
            Step::Pick => crate::t!("Select a viewport:"),
            Step::Name(_) => crate::tf!("Enter view name <{}>:", self.name),
            Step::Place(_) => crate::t!("Specify insertion point <below the viewport>:"),
        };
        format!("{}  {step}", self.command)
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.command != BAR || !matches!(self.step, Step::Place(_)) {
            return Vec::new();
        }
        // The one that is not in use.
        vec![match self.units {
            Units::Metric => CmdOption::new("Imperial", "I"),
            Units::Imperial => CmdOption::new("Metric", "M"),
        }]
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, Step::Pick)
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        // A title or a bar stands for its viewport: the host knows which.
        if !matches!(
            self.picked.take(),
            Some(EntityType::Viewport(_) | EntityType::Insert(_))
        ) {
            return CmdResult::ReportError(
                crate::t!("Object selected was not a viewport.").into_owned(),
            );
        }
        CmdResult::Dispatch(format!(
            "_VIEWMARKFOR {} {:X}",
            self.command,
            handle.value()
        ))
    }

    fn wants_text_input(&self) -> bool {
        matches!(self.step, Step::Name(_)) || !self.options().is_empty()
    }

    /// A view name has spaces in it.
    fn is_free_text_step(&self) -> bool {
        matches!(self.step, Step::Name(_))
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let text = text.trim();
        match self.step {
            Step::Name(viewport) => {
                if !text.is_empty() {
                    self.name = text.to_string();
                }
                self.step = Step::Place(viewport);
                Some(CmdResult::NeedPoint)
            }
            Step::Place(_) if self.command == BAR => {
                self.units = match text.to_ascii_uppercase().as_str() {
                    "I" | "IMPERIAL" => Units::Imperial,
                    "M" | "METRIC" => Units::Metric,
                    _ => return None,
                };
                Some(CmdResult::NeedPoint)
            }
            _ => None,
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            Step::Place(viewport) if pt.is_finite() => {
                self.done(viewport, &format!("{:?},{:?}", pt.x, pt.y))
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Pick => CmdResult::Cancel,
            Step::Name(viewport) => {
                self.step = Step::Place(viewport);
                CmdResult::NeedPoint
            }
            Step::Place(viewport) => self.done(viewport, "-"),
        }
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::PickInjection for ViewMarkCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(entity);
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &[TITLE, BAR]
}); // ViewMarkCommand
