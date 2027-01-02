//! The commands that build walls, doors, stairs, roofs and the other parts of a
//! building, written as their native records. The commands reuse the surface
//! module's steps; `app::building` carries them out.

use crate::modules::surface::command::{Filter, Opt, OptKind, Step};

pub const COMMANDS: &[&str] = &[
    "WALLADD",
    "CURTAINWALLADD",
    "CWUNITADD",
    "DOORADD",
    "DOORWINASSEMBLYADD",
    "OPENINGADD",
    "WINDOWADD",
    "CORNERWINDOWADD",
    "ROOFADD",
    "ROOFSLABADD",
    "SLABADD",
    "STAIRADD",
    "STAIRTOWERGENERATE",
    "RAILINGADD",
    "SPACEADD",
    "SPACEAUTOGENERATE",
    "ZONEADD",
    "COLUMNGRIDADD",
    "CUSTOMGRIDADD",
    "CUSTOMGRIDCONVERT",
    "COLUMNADD",
    "CUSTOMCOLUMNADD",
    "BEAMADD",
    "BRACEADD",
    "CEILINGGRIDADD",
    "MASSELEMENTADD",
    "DRAPEADD",
    "BLDGSECTIONLINEADD",
    "BLDGELEVATIONLINEADD",
    "BLDGSECTIONLINEGENERATE",
    "BLDGELEVATIONLINEGENERATE",
    "HORIZONTALSECTION",
    "QUICKSLICE",
    "CREATEHLR",
    "2DSECTIONRESULTREFRESH",
];

/// The ways CREATEHLR lays its picture down.
pub const HLR_PLACES: [&str; 2] = ["Plan", "Current view"];

/// The forms of a mass element: as the prompt shows them and as
/// MASSELEMENTADD takes them.
pub const MASS_SHAPES: [(&str, &str); 11] = [
    ("Box", "BOX"),
    ("Pyramid", "PYRAMID"),
    ("Cylinder", "CYLINDER"),
    ("Right Triangle", "RIGHTTRIANGLE"),
    ("Isosceles Triangle", "ISOSCELESTRIANGLE"),
    ("Cone", "CONE"),
    ("Dome", "DOME"),
    ("Sphere", "SPHERE"),
    ("Gable", "GABLE"),
    ("Arch", "ARCH"),
    ("Barrel Vault", "BARRELVAULT"),
];

/// The place among [`MASS_SHAPES`] of the one `typed` names.
pub fn mass_shape(typed: &str) -> Option<usize> {
    MASS_SHAPES.iter().position(|(_, shape)| shape.eq_ignore_ascii_case(typed.trim()))
}

const NAME: &[Opt] = &[Opt { label: "Name", keyword: "N", key: "name", prompt: "Enter name", kind: OptKind::Text }];

/// The steps of the command `name`, typed with `rest` after it, in a drawing
/// of `metre` units to the metre.
pub fn steps(name: &str, rest: &str, metre: f64) -> Option<Vec<Step>> {
    let size = |prompt, key, metres: f64| Step::Value { prompt, key, default: metres * metre };
    let number = |prompt, key, default| Step::Value { prompt, key, default };
    let width = |metres| size("Specify width", "width", metres);
    let height = |metres| size("Specify height", "height", metres);
    let sill = |metres| size("Specify sill height", "sill", metres);
    let walls = Step::Picks { prompt: "Select the place in a wall:", slot: 0, once: false };
    let outline = Step::Points { prompt: "Specify the corners of the outline:" };
    let path = Step::Points { prompt: "Specify the points of the path:" };
    let point = Step::Point { prompt: "Specify insertion point:" };
    let direction = Step::Point { prompt: "Specify direction:" };
    let places = Step::Points { prompt: "Specify insertion points:" };
    let models = Step::Objects { prompt: "Select objects:", filter: Filter::Models, slot: 0 };
    let lines = |prompt| Step::Objects { prompt, filter: Filter::Paths, slot: 0 };
    Some(match name {
        "WALLADD" => vec![width(0.2), height(3.0), path],
        "CURTAINWALLADD" => vec![height(3.0), path],
        "CWUNITADD" => vec![width(1.0), height(3.0), point, direction],
        "DOORADD" => vec![width(0.9), height(2.1), walls],
        "DOORWINASSEMBLYADD" => vec![width(2.0), height(2.4), sill(0.0), walls],
        "OPENINGADD" => vec![width(1.0), height(2.1), sill(0.0), walls],
        "WINDOWADD" | "CORNERWINDOWADD" => vec![width(1.2), height(1.2), sill(0.9), walls],
        "ROOFADD" => vec![
            number("Specify slope angle", "slope", 30.0),
            height(3.0),
            size("Specify overhang", "overhang", 0.5),
            size("Specify thickness", "thickness", 0.25),
            outline,
        ],
        "ROOFSLABADD" => vec![
            number("Specify slope angle", "slope", 30.0),
            height(3.0),
            size("Specify thickness", "thickness", 0.25),
            outline,
        ],
        "SLABADD" => vec![size("Specify thickness", "thickness", 0.3), outline],
        "STAIRADD" => vec![width(1.0), height(3.0), size("Specify tread depth", "tread", 0.28), point, direction],
        "STAIRTOWERGENERATE" => vec![
            Step::Objects { prompt: "Select stairs:", filter: Filter::Stairs, slot: 0 },
            number("Specify number of floors", "floors", 3.0),
            height(3.0),
        ],
        "RAILINGADD" => vec![path],
        "SPACEADD" => vec![height(2.7), outline, Step::Accept { prompt: "Press Enter to create or choose an option:", options: NAME }],
        "SPACEAUTOGENERATE" => vec![height(2.7), Step::Points { prompt: "Specify internal points:" }],
        "ZONEADD" => vec![
            Step::Objects { prompt: "Select spaces:", filter: Filter::Spaces, slot: 0 },
            point,
            Step::Accept { prompt: "Press Enter to create or choose an option:", options: NAME },
        ],
        "COLUMNGRIDADD" => vec![
            size("Specify X bay width", "x_bay", 6.0),
            size("Specify Y bay width", "y_bay", 6.0),
            number("Specify number of X bays", "x_count", 3.0),
            number("Specify number of Y bays", "y_count", 3.0),
            point,
        ],
        "CUSTOMGRIDADD" => {
            const BAYS: &[Opt] = &[
                Opt { label: "X bays", keyword: "X", key: "x_bays", prompt: "Enter bay widths separated by spaces", kind: OptKind::Text },
                Opt { label: "Y bays", keyword: "Y", key: "y_bays", prompt: "Enter bay widths separated by spaces", kind: OptKind::Text },
            ];
            vec![Step::Accept { prompt: "Press Enter to create or choose an option:", options: BAYS }, point]
        }
        "CUSTOMGRIDCONVERT" => vec![lines("Select the lines of the grid:")],
        "COLUMNADD" => vec![height(3.0), places],
        "CUSTOMCOLUMNADD" => vec![lines("Select a closed polyline:"), height(3.0), places],
        "BEAMADD" => vec![size("Specify elevation", "elevation", 3.0), path],
        "BRACEADD" => vec![
            size("Specify start elevation", "start_elevation", 0.0),
            size("Specify end elevation", "elevation", 3.0),
            point,
            Step::Point { prompt: "Specify end point:" },
        ],
        "CEILINGGRIDADD" => vec![
            size("Specify bay width", "x_bay", 0.6),
            size("Specify elevation", "elevation", 2.7),
            point,
            Step::Point { prompt: "Specify opposite corner:" },
        ],
        "MASSELEMENTADD" => {
            let depth = size("Specify depth", "depth", 1.0);
            let radius = size("Specify radius", "radius", 0.5);
            let (width, height) = (width(1.0), height(1.0));
            let mut steps = match MASS_SHAPES[mass_shape(rest)?].1 {
                "CYLINDER" | "CONE" => vec![radius, height],
                "DOME" | "SPHERE" => vec![radius],
                "BARRELVAULT" => vec![radius, width],
                "GABLE" => vec![width, depth, height, size("Specify rise", "rise", 0.4)],
                "ARCH" => vec![width, depth, height, size("Specify radius", "radius", 0.4)],
                _ => vec![width, depth, height],
            };
            steps.push(point);
            steps
        }
        "BLDGSECTIONLINEADD" | "BLDGELEVATIONLINEADD" => vec![path, size("Specify depth", "depth", 6.0)],
        "BLDGSECTIONLINEGENERATE" | "BLDGELEVATIONLINEGENERATE" => {
            let (prompt, filter) = match name {
                "BLDGSECTIONLINEGENERATE" => ("Select a section line:", Filter::SectionLines),
                _ => ("Select an elevation line:", Filter::ElevationLines),
            };
            vec![Step::Objects { prompt, filter, slot: 1 }, models, point]
        }
        "HORIZONTALSECTION" => vec![
            Step::Point { prompt: "Specify first corner:" },
            Step::Point { prompt: "Specify opposite corner:" },
            size("Specify elevation", "elevation", 1.2),
            size("Specify depth", "depth", 1.2),
            models,
            point,
        ],
        "QUICKSLICE" => vec![models, Step::Point { prompt: "Specify start point:" }, Step::Point { prompt: "Specify end point:" }],
        "CREATEHLR" => {
            const PLACE: &[Opt] = &[Opt {
                label: "View",
                keyword: "V",
                key: "place",
                prompt: "Lay the picture in the plan or in the current view (? to list)",
                kind: OptKind::Choice(|| HLR_PLACES.to_vec()),
            }];
            vec![models, point, Step::Accept { prompt: "Press Enter to create or choose an option:", options: PLACE }]
        }
        "2DSECTIONRESULTREFRESH" => vec![Step::Objects {
            prompt: "Select sections and elevations or press Enter for all:",
            filter: Filter::OptionalSections,
            slot: 0,
        }],
        "DRAPEADD" => vec![lines("Select contours:"), size("Specify base thickness", "thickness", 1.0)],
        _ => return None,
    })
}
