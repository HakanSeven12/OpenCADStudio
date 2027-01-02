//! The commands that place part references, balloons, parts lists and the
//! symbols and views of a mechanical drawing. The commands reuse the surface
//! module's steps; `app::toolset_parts` carries them out.

use crate::modules::surface::command::{Filter, Opt, OptKind, Step};

// AMWELDSYM is an alias of WELDSYM, which draws the symbol as plain geometry.
pub const COMMANDS: &[&str] = &[
    "AMPARTREF",
    "AMBALLOON",
    "AMPARTLIST",
    "AMDATUMID",
    "AMNOTE",
    "AMFCFRAME",
    "AMWELDSYMBOL",
    "AMSECTIONLINE",
    "AMDETAIL",
    "AMHOLECHART",
];

/// The geometric characteristics a feature control frame can state.
pub const CHARACTERISTICS: [&str; 8] = [
    "Position",
    "Flatness",
    "Straightness",
    "Circularity",
    "Perpendicularity",
    "Parallelism",
    "Concentricity",
    "Runout",
];

const fn text(label: &'static str, keyword: &'static str, key: &'static str, prompt: &'static str) -> Opt {
    Opt { label, keyword, key, prompt, kind: OptKind::Text }
}

const PART: &[Opt] = &[
    text("Name", "N", "name", "Enter name"),
    text("Description", "D", "description", "Enter description"),
    text("Material", "M", "material", "Enter material"),
    text("Standard", "S", "standard", "Enter standard"),
    text("Quantity", "Q", "quantity", "Enter quantity"),
];

const DATUMS: &[Opt] = &[
    text("First Datum", "F", "datum_a", "Enter first datum"),
    text("Second Datum", "S", "datum_b", "Enter second datum"),
    text("Third Datum", "T", "datum_c", "Enter third datum"),
];

/// The steps of the command `name` in a drawing of `metre` units to the metre.
pub fn steps(name: &str, metre: f64) -> Option<Vec<Step>> {
    let ask = |key, prompt, kind| Step::Ask(Opt { label: "", keyword: "", key, prompt, kind });
    let letter = ask("letter", "Enter letter", OptKind::TextOr("A"));
    let options = |options| Step::Accept { prompt: "Press Enter to create or choose an option:", options };
    let arrow = Step::Point { prompt: "Specify arrow point:" };
    let leader = Step::Points { prompt: "Specify leader points:" };
    let point = Step::Point { prompt: "Specify insertion point:" };
    Some(match name {
        "AMPARTREF" => vec![Step::Points { prompt: "Specify insertion points:" }, options(PART)],
        "AMBALLOON" => vec![
            Step::Objects { prompt: "Select a part reference:", filter: Filter::PartReferences, slot: 0 },
            Step::Points { prompt: "Specify the bends of the leader and the center of the balloon:" },
        ],
        "AMPARTLIST" => vec![point],
        "AMDATUMID" => vec![Step::Point { prompt: "Specify a point on the edge:" }, leader, letter],
        "AMNOTE" => vec![arrow, leader, ask("text", "Enter text", OptKind::Text)],
        "AMFCFRAME" => vec![
            arrow,
            leader,
            ask("symbol", "Enter geometric characteristic (? to list)", OptKind::Choice(|| CHARACTERISTICS.to_vec())),
            ask("tolerance", "Enter tolerance", OptKind::Text),
            options(DATUMS),
        ],
        "AMWELDSYMBOL" => vec![arrow, leader, ask("text", "Enter weld size", OptKind::Text)],
        "AMSECTIONLINE" => vec![Step::Points { prompt: "Specify the points of the path:" }, letter],
        "AMDETAIL" => vec![
            Step::Point { prompt: "Specify center point:" },
            Step::Value { prompt: "Specify radius", key: "radius", default: 0.02 * metre },
            letter,
        ],
        "AMHOLECHART" => vec![
            Step::Objects { prompt: "Select circles:", filter: Filter::Circles, slot: 0 },
            Step::Point { prompt: "Specify origin point:" },
            point,
        ],
        _ => return None,
    })
}
