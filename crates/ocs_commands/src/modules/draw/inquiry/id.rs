// ID command — report coordinates of a picked point.

use crate::t;
use glam::DVec3;

use crate::command::{CadCommand, CmdResult, WorkingPlane};

pub struct IdCommand {
    plane: WorkingPlane,
}

impl Default for IdCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl IdCommand {
    pub fn new() -> Self {
        Self {
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for IdCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ID"
    }

    fn prompt(&self) -> String {
        t!("ID  Specify point:").into_owned()
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let local = self.plane.to_local(pt);
        let x = local.x;
        let y = local.y;
        let z = local.z;
        // A command-line result: every LUPREC place and the zero inches,
        // whatever DIMZIN says, as LIST and MEASUREGEOM write them.
        let x_s = crate::entities::prompt_values::length(x);
        let y_s = crate::entities::prompt_values::length(y);
        let z_s = crate::entities::prompt_values::length(z);
        let msg = t!("X = %{x},  Y = %{y},  Z = %{z}", x = x_s, y = y_s, z = z_s).into_owned();
        CmdResult::Measurement(msg)
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration { names: &["ID"] }); // IdCommand

inventory::submit!(crate::command::CommandStart::new(&["ID"], || Box::new(
    IdCommand::new()
)));
