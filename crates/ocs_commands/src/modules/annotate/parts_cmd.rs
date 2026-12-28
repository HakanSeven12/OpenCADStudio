// PARTSLIST, AUTOBALLOON and PARTSLISTEDIT: the numbered parts of the
// assemblies a layout viewport shows, as a table and as balloons.
//
// Workflow:
//   1. Select the viewport (skipped when one is selected, or the layout
//      has only one)
//   2. PARTSLIST: specify the table's insertion point, or first how far
//      to take the assembly apart (Level)
//
// The host does the rest (`app::commands::parts_list`), handed
// `_PARTSLISTPLACE x,y,z viewport [level]` and `_PARTSLISTFOR command viewport`.

use document::{EntityType, Handle};
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::modules::{IconKind, ModuleEvent, ToolDef};

pub fn list_tool() -> ToolDef {
    ToolDef {
        id: "PARTSLIST",
        label: "Parts List",
        icon: IconKind::Svg(include_bytes!("../../../../../assets/icons/parts_list.svg")),
        event: ModuleEvent::Command("PARTSLIST".to_string()),
    }
}

pub fn balloon_tool() -> ToolDef {
    ToolDef {
        id: "AUTOBALLOON",
        label: "Auto Balloon",
        icon: IconKind::Svg(include_bytes!("../../../../../assets/icons/auto_balloon.svg")),
        event: ModuleEvent::Command("AUTOBALLOON".to_string()),
    }
}

pub fn edit_tool() -> ToolDef {
    ToolDef {
        id: "PARTSLISTEDIT",
        label: "Edit Parts List",
        icon: IconKind::Svg(include_bytes!("../../../../../assets/icons/parts_list_edit.svg")),
        event: ModuleEvent::Command("PARTSLISTEDIT".to_string()),
    }
}

pub struct PartsCommand {
    name: &'static str,
    viewport: Option<Handle>,
    picked: Option<EntityType>,
    /// How many levels the assembly has, and the one to list (0: all).
    levels: usize,
    level: usize,
    asking_level: bool,
}

impl PartsCommand {
    /// Asks for the viewport of the command `name`.
    pub fn pick(name: &'static str) -> Self {
        Self { name, viewport: None, picked: None, levels: 1, level: 0, asking_level: false }
    }

    /// Asks where the table of `viewport` goes, listing `level` of the
    /// assembly's `levels` (0: all).
    pub fn place(viewport: Handle, level: usize, levels: usize) -> Self {
        Self { viewport: Some(viewport), level, levels, ..Self::pick("PARTSLIST") }
    }

    fn level_name(&self) -> String {
        if self.level == 0 { crate::t!("All").into_owned() } else { self.level.to_string() }
    }
}

impl CadCommand for PartsCommand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn prompt(&self) -> String {
        let step = if self.viewport.is_none() {
            crate::t!("Select a viewport:")
        } else if self.asking_level {
            let (levels, current) = (self.levels, self.level_name());
            crate::tf!("Specify how many levels to list, 1 to {levels}, or [All] <{current}>:")
        } else if self.levels > 1 {
            let current = self.level_name();
            crate::tf!("Specify insertion point or [Level] (level: {current}):")
        } else {
            crate::t!("Specify insertion point:")
        };
        format!("{}  {step}", self.name)
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.asking_level {
            let levels = (1..self.levels).map(|level| level.to_string());
            levels.map(|level| CmdOption::new(&level, &level)).chain([CmdOption::new("All", "A")]).collect()
        } else if self.viewport.is_some() && self.levels > 1 {
            vec![CmdOption::new("Level", "L")]
        } else {
            Vec::new()
        }
    }

    fn input_kind(&self) -> InputKind {
        if self.asking_level { InputKind::SingleToken } else { InputKind::Point }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let answer = text.trim().trim_start_matches('_').to_ascii_uppercase();
        if self.asking_level {
            self.level = match answer.as_str() {
                "" => self.level,
                "A" | "ALL" => 0,
                number => match number.parse::<usize>() {
                    // The last level is all there is.
                    Ok(level) if level > 0 => if level < self.levels { level } else { 0 },
                    _ => {
                        let why = crate::t!("Enter a whole number greater than 0.");
                        return Some(CmdResult::ReportError(why.into_owned()));
                    }
                },
            };
            self.asking_level = false;
            return Some(CmdResult::NeedPoint);
        }
        if self.viewport.is_some() && self.levels > 1 && matches!(answer.as_str(), "L" | "LEVEL") {
            self.asking_level = true;
            return Some(CmdResult::NeedPoint);
        }
        None
    }

    fn needs_entity_pick(&self) -> bool {
        self.viewport.is_none()
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        // Which viewport a table or a balloon belongs to, the host knows.
        if !matches!(
            self.picked.take(),
            Some(EntityType::Viewport(_) | EntityType::Table(_) | EntityType::MultiLeader(_))
        ) {
            return CmdResult::ReportError(crate::t!("Object selected was not a viewport.").into_owned());
        }
        CmdResult::Dispatch(format!("_PARTSLISTFOR {} {:X}", self.name, handle.value()))
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.viewport {
            Some(viewport) if pt.is_finite() && !self.asking_level => CmdResult::Dispatch(format!(
                "_PARTSLISTPLACE {:?},{:?},{:?} {:X} {}",
                pt.x,
                pt.y,
                pt.z,
                viewport.value(),
                self.level
            )),
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.asking_level {
            self.asking_level = false;
            return CmdResult::NeedPoint;
        }
        CmdResult::Cancel
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::PickInjection for PartsCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(entity);
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["PARTSLIST", "AUTOBALLOON", "PARTSLISTEDIT"] }); // PartsCommand
