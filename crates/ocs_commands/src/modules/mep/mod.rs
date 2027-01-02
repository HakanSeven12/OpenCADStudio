//! The commands that build ducts, pipes, cable trays, devices and the other
//! parts of building services. The commands reuse the surface module's steps;
//! `app::toolset_parts` carries them out.

use crate::modules::surface::command::{Filter, Opt, OptKind, Step};

pub const COMMANDS: &[&str] = &[
    "DUCTADD",
    "DUCTROUNDADD",
    "DUCTFLEXADD",
    "PIPEADD",
    "PIPEFLEXADD",
    "PLUMBINGLINEADD",
    "CABLETRAYADD",
    "CONDUITADD",
    "WIREADD",
    "DEVICEADD",
    "PANELADD",
    "MVPARTADD",
    "LABELCURVEADD",
];

/// The steps of the command `name` in a drawing of `metre` units to the metre.
pub fn steps(name: &str, metre: f64) -> Option<Vec<Step>> {
    let size = |prompt, key, metres: f64| Step::Value { prompt, key, default: metres * metre };
    let width = size("Specify width", "width", 0.3);
    let height = |metres| size("Specify height", "height", metres);
    let diameter = |metres| size("Specify diameter", "diameter", metres);
    let elevation = |metres| size("Specify elevation", "elevation", metres);
    let path = Step::Points { prompt: "Specify the points of the path:" };
    let block = Step::Objects { prompt: "Select a block:", filter: Filter::BlockReferences, slot: 0 };
    let places = Step::Points { prompt: "Specify insertion points:" };
    let rotation = Step::Value { prompt: "Specify rotation angle", key: "rotation", default: 0.0 };
    Some(match name {
        "DUCTADD" => vec![width, height(0.3), elevation(2.7), path],
        "DUCTROUNDADD" | "DUCTFLEXADD" => vec![diameter(0.25), elevation(2.7), path],
        "PIPEADD" | "PIPEFLEXADD" => vec![diameter(0.1), elevation(2.7), path],
        "PLUMBINGLINEADD" => vec![elevation(0.0), path],
        "CABLETRAYADD" => vec![width, height(0.1), elevation(2.7), path],
        "CONDUITADD" => vec![diameter(0.025), elevation(2.7), path],
        "WIREADD" => vec![path],
        "DEVICEADD" | "PANELADD" => vec![block, places, rotation],
        "MVPARTADD" => vec![block, elevation(0.0), places, rotation],
        "LABELCURVEADD" => {
            const TEXT: &[Opt] = &[Opt { label: "Text", keyword: "T", key: "text", prompt: "Enter text", kind: OptKind::Text }];
            vec![
                Step::Objects { prompt: "Select the ducts, pipes and other runs to label:", filter: Filter::Runs, slot: 0 },
                Step::Accept { prompt: "Press Enter to create or choose an option:", options: TEXT },
            ]
        }
        _ => return None,
    })
}
