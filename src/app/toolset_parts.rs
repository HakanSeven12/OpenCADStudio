//! The commands of the MEP, Mechanical and Plant tabs carried out.

use crate::app::OpenCADStudio;
use crate::modules::surface::command::SurfaceRequest;
use crate::modules::{mechanical, mep, plant};

pub(super) fn is_toolset_command(name: &str) -> bool {
    [mep::COMMANDS, mechanical::COMMANDS, plant::COMMANDS].iter().any(|commands| commands.contains(&name))
}

impl OpenCADStudio {
    /// Carries out a command of the MEP, Mechanical or Plant tab.
    // TEMPORARY: no command writes its objects yet; each arm is filled in turn.
    pub(super) fn toolset_part(&mut self, _i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let pending = || Err(crate::t!("This command is not available yet.").into_owned());
        match req.command {
            // MEP
            "DUCTADD" => pending(),
            "DUCTROUNDADD" => pending(),
            "DUCTFLEXADD" => pending(),
            "PIPEADD" => pending(),
            "PIPEFLEXADD" => pending(),
            "PLUMBINGLINEADD" => pending(),
            "CABLETRAYADD" => pending(),
            "CONDUITADD" => pending(),
            "WIREADD" => pending(),
            "DEVICEADD" => pending(),
            "PANELADD" => pending(),
            "MVPARTADD" => pending(),
            "LABELCURVEADD" => pending(),
            // Mechanical
            "AMPARTREF" => pending(),
            "AMBALLOON" => pending(),
            "AMPARTLIST" => pending(),
            "AMDATUMID" => pending(),
            "AMNOTE" => pending(),
            "AMFCFRAME" => pending(),
            "AMWELDSYMBOL" => pending(),
            "AMSECTIONLINE" => pending(),
            "AMDETAIL" => pending(),
            "AMHOLECHART" => pending(),
            // Plant
            "PLANTPIPEADD" => pending(),
            "PLANTSUPPORTADD" => pending(),
            "PLANTPARTADD" => pending(),
            "PLANTEQUIPMENTADD" => pending(),
            "PIDLINEADD" => pending(),
            "PIDASSETADD" => pending(),
            "PIDOFFPAGEADD" => pending(),
            "PLANTSTRUCTUREMEMBER" => pending(),
            "PLANTSTRUCTUREPLATE" => pending(),
            "PLANTSTRUCTUREGRATING" => pending(),
            "PLANTSTRUCTURERAILING" => pending(),
            "PLANTSTRUCTURELADDER" => pending(),
            "PLANTSTRUCTUREFOOTING" => pending(),
            _ => Err(crate::t!("Unknown surface command.").into_owned()),
        }
    }
}
