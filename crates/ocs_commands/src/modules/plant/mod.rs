//! The commands that build the piping, the P&ID and the steel structure of a
//! plant. The commands reuse the surface module's steps; `app::toolset_parts`
//! carries them out.

use crate::modules::surface::command::{Filter, Opt, OptKind, Step};

pub const COMMANDS: &[&str] = &[
    "PLANTPIPEADD",
    "PLANTSUPPORTADD",
    "PLANTPARTADD",
    "PLANTEQUIPMENTADD",
    "PIDLINEADD",
    "PIDASSETADD",
    "PIDOFFPAGEADD",
    "PLANTSTRUCTUREMEMBER",
    "PLANTSTRUCTUREPLATE",
    "PLANTSTRUCTUREGRATING",
    "PLANTSTRUCTURERAILING",
    "PLANTSTRUCTURELADDER",
    "PLANTSTRUCTUREFOOTING",
];

/// The profiles of a steel member.
pub const PROFILES: [&str; 5] = ["I section", "H section", "Pipe", "Round bar", "Flat bar"];

const TAG: &[Opt] = &[Opt { label: "Tag", keyword: "T", key: "tag", prompt: "Enter tag", kind: OptKind::Text }];

/// The steps of the command `name` in a drawing of `metre` units to the metre.
pub fn steps(name: &str, metre: f64) -> Option<Vec<Step>> {
    let size = |prompt, key, metres: f64| Step::Value { prompt, key, default: metres * metre };
    let width = |metres| size("Specify width", "width", metres);
    let height = |metres| size("Specify height", "height", metres);
    let depth = |metres| size("Specify depth", "depth", metres);
    let thickness = |metres| size("Specify thickness", "thickness", metres);
    let elevation = size("Specify elevation", "elevation", 0.0);
    let path = Step::Points { prompt: "Specify the points of the path:" };
    let outline = Step::Points { prompt: "Specify the corners of the outline:" };
    let block = Step::Objects { prompt: "Select a block:", filter: Filter::BlockReferences, slot: 0 };
    let point = Step::Point { prompt: "Specify insertion point:" };
    let direction = Step::Point { prompt: "Specify direction:" };
    let start = Step::Point { prompt: "Specify start point:" };
    let end = Step::Point { prompt: "Specify end point:" };
    let rotation = Step::Value { prompt: "Specify rotation angle", key: "rotation", default: 0.0 };
    let tag = Step::Accept { prompt: "Press Enter to create or choose an option:", options: TAG };
    Some(match name {
        "PLANTPIPEADD" => vec![size("Specify diameter", "diameter", 0.1), elevation, path],
        "PLANTSUPPORTADD" | "PLANTPARTADD" => vec![block, point, direction],
        "PLANTEQUIPMENTADD" => vec![block, point, rotation],
        "PIDLINEADD" => vec![path, tag],
        "PIDASSETADD" | "PIDOFFPAGEADD" => vec![
            block,
            Step::Points { prompt: "Specify insertion points:" },
            Step::Value { prompt: "Specify scale factor", key: "scale", default: 1.0 },
            rotation,
            tag,
        ],
        "PLANTSTRUCTUREMEMBER" => vec![
            Step::Ask(Opt {
                label: "",
                keyword: "",
                key: "profile",
                prompt: "Enter profile (? to list)",
                kind: OptKind::Choice(|| PROFILES.to_vec()),
            }),
            depth(0.2),
            width(0.1),
            elevation,
            start,
            end,
        ],
        "PLANTSTRUCTUREPLATE" => vec![thickness(0.01), outline],
        "PLANTSTRUCTUREGRATING" => vec![thickness(0.03), outline],
        "PLANTSTRUCTURERAILING" => vec![height(1.1), size("Specify post spacing", "spacing", 1.5), start, end],
        "PLANTSTRUCTURELADDER" => vec![width(0.5), height(3.0), point, direction],
        "PLANTSTRUCTUREFOOTING" => vec![size("Specify length", "length", 1.0), width(1.0), depth(0.3), point],
        _ => return None,
    })
}
