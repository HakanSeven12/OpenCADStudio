//! The commands of the MEP, Mechanical and Plant tabs carried out.

use crate::app::OpenCADStudio;
use crate::modules::surface::command::SurfaceRequest;
use crate::modules::{mechanical, mep, plant};

pub(super) fn is_toolset_command(name: &str) -> bool {
    [mep::COMMANDS, mechanical::COMMANDS, plant::COMMANDS].iter().any(|commands| commands.contains(&name))
}

impl OpenCADStudio {
    /// Carries out a command of the MEP, Mechanical or Plant tab.
    pub(super) fn toolset_part(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        if mep::COMMANDS.contains(&req.command) {
            self.mep_part(i, req)
        } else if mechanical::COMMANDS.contains(&req.command) {
            self.mechanical_part(i, req)
        } else {
            self.plant_part(i, req)
        }
    }
}
