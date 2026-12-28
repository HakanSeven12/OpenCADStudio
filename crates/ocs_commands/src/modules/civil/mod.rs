// Civil 3D objects: COGO points and point groups, alignments, TIN surfaces and layout
// profiles, written as their native records by the codec's civil writers. The commands reuse
// the surface module's steps; `app::civil` carries them out.

use crate::modules::surface::command::{Filter, Opt, OptKind, Step};
use crate::modules::{CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};

pub mod color_schemes;
pub mod point_interp;
pub mod point_manual;
pub mod point_geodetic;
pub mod point_intersect;
pub mod point_object;
pub mod point_alignment;
pub mod point_surface;
pub mod point_slope;
pub mod point_group_query;
pub mod point_convert;
pub mod point_pick;
pub mod surface_pick;
pub mod cloud_adjust;
pub mod cloud_align;
pub mod cloud_compare;
pub mod cloud_weed;
pub mod cloud_pick;
pub mod traverse;
pub mod traverse_pick;
pub mod parcel_layout;
pub mod grading_tools;
pub mod parcel_solve;
pub mod linework;
pub mod quick_profile;
pub mod quick_profile_bodies;
pub mod quick_profile_clouds;
pub mod quick_profile_steps;
#[cfg(test)]
mod quick_profile_steps_tests;
pub mod section_sheets;
pub mod section_volumes;
pub mod sections;
pub mod water_drop;
pub mod swept_path;
pub mod surface_tools;
pub mod composite;
pub mod change_elevation;
pub mod surface_elevations;
pub mod surface_offset;
pub mod conform;
pub mod alignment_report;
pub mod alignreport;
pub mod cutfill;
pub mod pointcloud_class;
pub mod stockpile;
pub mod cutfill_map;
pub mod conform_drainage;
pub mod conform_string;
pub mod mc_export;
pub mod grade;
pub mod extend_grade;
pub mod conform_point;
pub mod feature_line;
mod typed;

pub struct CivilModule;

macro_rules! icon {
    ($name:literal) => {
        IconKind::Svg(include_bytes!(concat!("../../../../../assets/icons/civil/", $name, ".svg")))
    };
}

fn tool(id: &'static str, label: &'static str, icon: IconKind) -> RibbonItem {
    RibbonItem::LargeTool(ToolDef {
        id,
        label,
        icon,
        event: ModuleEvent::Command(id.to_string()),
    })
}

/// The Surfaces menu's commands that are not written yet; they answer
/// "not yet implemented".
// ponytail: drop each from here as its command lands.
pub const SURFACES_PENDING: &[&str] = &[
    "CREATESURFACEFROMTIN",
    "CREATESURFACEFROMGISDATA",
];

inventory::submit!(crate::command::CommandRegistration {
    names: &["TRAVERSEEDITOR", "TRAVERSEADJUSTMENT"]
});

inventory::submit!(crate::command::CommandRegistration {
    names: &["CREATEPARCELBYLAYOUT", "AECCEDITSITE", "EDITPARCELNUMBERS"]
});

inventory::submit!(crate::command::CommandRegistration {
    names: &["CREATESURFACE", "CREATESURFACEFROMPOINTCLOUD", "SURFACEFROMPOINTCLOUD", "CREATESURFACEGRIDFROMDEM", "-CREATESURFACE", "CREATEDETACHEDGRADINGSURF", "CORRIDOREXTRACTSURFACES", "CREATECROPSURFACE"]
});

/// The civil commands this module runs.
pub const COMMANDS: &[&str] = &[
    "CREATEPOINTS",
    "CREATEPOINTLABELSTYLE",
    "CREATEALIGNMENT",
    "CREATEOFFSETALIGNMENT",
    // The command-line form of Create Surface: a TIN from points, breaklines
    // and an outer boundary (CREATESURFACE opens the window).
    "-CREATESURFACE",
    // Lines added to a surface's definition, an empty one included (#5801).
    "ADDSURFACEBREAKLINES",
    "ADDSURFACEBOUNDARIES",
    // Batters from a base string to a surface, kept live (#4699).
    "SURFACETIE",
    "ADDDESIGNSPEEDS",
    "ADDSTATIONEQUATIONS",
    "ADDSUPERELEVATION",
    "CREATEPROFILE",
    "EDITPROFILEGEOMETRY",
    "EDITALIGNMENTGEOMETRY",
    "CREATESURFACEPROFILE",
    // The live line where two surfaces cross (#4699).
    "SURFACEINTERSECT",
    "CREATEOFFSETPROFILE",
    "CREATEPROFILEVIEW",
    "CREATEFEATURELINES",
    "CREATEFEATURELINE",
    "EDITFEATURELINE",
    "CREATEPARCEL",
    "CREATEPARCELFROMOBJECTS",
    "CREATEPARCELROW",
    "CREATECORRIDOR",
    "REBUILDCORRIDOR",
    "CREATESAMPLELINES",
    "CREATESECTIONVIEWS",
    "CREATEINTERSECTION",
    "CREATECURBRETURN",
    "CREATEASSEMBLY",
    "CREATEPIPENETWORK",
    "CREATEPRESSURENETWORK",
    "ADDPRESSUREPART",
    "ADDNETWORKPARTPLANLABEL",
    "ADDSPANNINGPIPEPLANLABEL",
    "ADDNETWORKPARTPROFLABEL",
    "CREATESITE",
    "CREATESURVEYFIGURE",
    "CREATEMASSHAULLINE",
    "ADDALIGNMENTLABELGROUP",
    "ADDPROFILELABELGROUP",
    "ADDSECTIONBAND",
    "ADDSEGMENTLABEL",
    "ADDPARCELSEGMENTLABEL",
];

const VIEW_OPTIONS: &[Opt] = &[
    Opt { label: "Start station", keyword: "S", key: "station_start", prompt: "Start station of the view", kind: OptKind::Number },
    Opt { label: "End station", keyword: "E", key: "station_end", prompt: "End station of the view", kind: OptKind::Number },
    Opt { label: "Minimum elevation", keyword: "MI", key: "elevation_min", prompt: "Minimum elevation of the view", kind: OptKind::Number },
    Opt { label: "Maximum elevation", keyword: "MA", key: "elevation_max", prompt: "Maximum elevation of the view", kind: OptKind::Number },
    Opt { label: "Vertical exaggeration", keyword: "V", key: "exaggeration", prompt: "Vertical exaggeration of the view", kind: OptKind::Number },
    Opt { label: "Bands", keyword: "B", key: "bands", prompt: "Bands below the view (? to list)", kind: OptKind::Choice(view_bands) },
];

/// The band sets CREATEPROFILEVIEW writes below a view.
pub const VIEW_BANDS: [&str; 5] = ["None", "Profile data", "Vertical geometry", "Horizontal geometry", "All"];

fn view_bands() -> Vec<&'static str> {
    VIEW_BANDS.to_vec()
}

const INTERSECTION_OPTIONS: &[Opt] = &[
    Opt { label: "Offset width", keyword: "O", key: "offset_width", prompt: "Width of the offset alignments on each side of both roads (0 for none)", kind: OptKind::Number },
];

const CURB_RETURN_OPTIONS: &[Opt] = &[
    Opt { label: "Radius", keyword: "R", key: "radius", prompt: "Curb return radius", kind: OptKind::Number },
    Opt { label: "Offset", keyword: "O", key: "offset", prompt: "Offset of the curb lines from both roads", kind: OptKind::Number },
    Opt { label: "Overlap", keyword: "V", key: "overlap", prompt: "Straight length kept along each road before and after the arc", kind: OptKind::Number },
];

const ASSEMBLY_OPTIONS: &[Opt] = &[
    Opt { label: "Lane width", keyword: "LW", key: "LaneWidth", prompt: "Lane width", kind: OptKind::Number },
    Opt { label: "Lane slope", keyword: "LS", key: "LaneSlope", prompt: "Lane cross slope (rise over run, -0.02 falls 2%)", kind: OptKind::Number },
    Opt { label: "Shoulder width", keyword: "SW", key: "ShoulderWidth", prompt: "Shoulder width", kind: OptKind::Number },
    Opt { label: "Shoulder slope", keyword: "SS", key: "ShoulderSlope", prompt: "Shoulder cross slope (rise over run)", kind: OptKind::Number },
    Opt { label: "Pavement depth", keyword: "D", key: "PaveDepth", prompt: "Pavement depth", kind: OptKind::Number },
    Opt { label: "Side slope width", keyword: "W", key: "SideSlopeWidth", prompt: "Side slope width", kind: OptKind::Number },
    Opt { label: "Side slope", keyword: "G", key: "SideSlope", prompt: "Side slope (rise over run, -0.5 is 2:1 down)", kind: OptKind::Number },
];

/// The alignment types CREATEALIGNMENT writes.
pub const ALIGNMENT_TYPES: [&str; 3] = ["Centerline", "Utility", "Rail"];

fn alignment_types() -> Vec<&'static str> {
    ALIGNMENT_TYPES.to_vec()
}

const ALIGNMENT_OPTIONS: &[Opt] = &[
    Opt { label: "Radius", keyword: "R", key: "radius", prompt: "Curve radius at the corners (0 for none)", kind: OptKind::Number },
    Opt { label: "Spiral length", keyword: "S", key: "spiral", prompt: "Spiral length on each side of a curve (0 for none)", kind: OptKind::Number },
    Opt { label: "Type", keyword: "T", key: "type", prompt: "Alignment type (? to list)", kind: OptKind::Choice(alignment_types) },
    Opt { label: "Gauge", keyword: "G", key: "gauge", prompt: "Track gauge of a rail alignment", kind: OptKind::Number },
];

/// What CREATEPROFILE's curve value gives.
pub const PROFILE_CURVES: [&str; 3] = ["Length", "K value", "Radius"];

fn profile_curves() -> Vec<&'static str> {
    PROFILE_CURVES.to_vec()
}

/// How CREATEPROFILE writes the profile: by its PVIs, or entity by entity with fixed
/// tangents and parabolas.
pub const PROFILE_LAYOUTS: [&str; 2] = ["PVIs", "Fixed entities"];

fn profile_layouts() -> Vec<&'static str> {
    PROFILE_LAYOUTS.to_vec()
}

const PROFILE_OPTIONS: &[Opt] = &[
    Opt { label: "Curve type", keyword: "C", key: "curve_type", prompt: "What the curve value gives (? to list)", kind: OptKind::Choice(profile_curves) },
    Opt { label: "Layout", keyword: "L", key: "layout", prompt: "Write the profile by its PVIs or as fixed entities (? to list)", kind: OptKind::Choice(profile_layouts) },
];

const SUPERELEVATION_OPTIONS: &[Opt] = &[
    Opt { label: "Normal slope", keyword: "N", key: "normal", prompt: "Normal crown slope of the lanes (0.02 falls 2%)", kind: OptKind::Number },
    Opt { label: "Superelevation rate", keyword: "R", key: "rate", prompt: "Full superelevation rate (0.06 is 6%)", kind: OptKind::Number },
    Opt { label: "Runoff length", keyword: "L", key: "runoff", prompt: "Runoff length from level crown to full superelevation", kind: OptKind::Number },
];

/// What EDITFEATURELINE does with each point.
pub const FEATURE_LINE_EDITS: [&str; 2] = ["Insert", "Delete"];

fn feature_line_edits() -> Vec<&'static str> {
    FEATURE_LINE_EDITS.to_vec()
}

const PVI_OPTIONS: &[Opt] = &[
    Opt { label: "Station", keyword: "S", key: "station", prompt: "Specify the PVI's station:", kind: OptKind::Number },
    Opt { label: "Elevation", keyword: "E", key: "elevation", prompt: "Specify the PVI's elevation:", kind: OptKind::Number },
];

const FEATURE_LINE_OPTIONS: &[Opt] = &[
    Opt { label: "Mode", keyword: "M", key: "mode", prompt: "Insert or set elevation points, or delete points (? to list)", kind: OptKind::Choice(feature_line_edits) },
];

/// The orientations a point label style may take.
pub const LABEL_ORIENTATIONS: [&str; 3] = ["Object", "View", "World"];

fn label_orientations() -> Vec<&'static str> {
    LABEL_ORIENTATIONS.to_vec()
}

const LABEL_STYLE_OPTIONS: &[Opt] = &[
    Opt { label: "Name", keyword: "N", key: "name", prompt: "Name of the label style", kind: OptKind::Text },
    Opt { label: "Text height", keyword: "H", key: "height", prompt: "Plotted text height of the label's texts (mm, or inches in imperial drawings)", kind: OptKind::Number },
    Opt { label: "Color", keyword: "C", key: "color", prompt: "Color number of the label's texts (1-255)", kind: OptKind::Number },
    Opt { label: "Orientation", keyword: "O", key: "orientation", prompt: "Orient the label to the object, the view or the world (? to list)", kind: OptKind::Choice(label_orientations) },
];

/// Which way the stations ahead of ADDSTATIONEQUATIONS' equations run.
pub const EQUATION_DIRECTIONS: [&str; 2] = ["Increasing", "Decreasing"];

fn equation_directions() -> Vec<&'static str> {
    EQUATION_DIRECTIONS.to_vec()
}

const EQUATION_OPTIONS: &[Opt] = &[
    Opt { label: "Direction", keyword: "D", key: "direction", prompt: "Whether the stations ahead increase or decrease (? to list)", kind: OptKind::Choice(equation_directions) },
];

/// Whether a family of the codec's parts list is a pipe's (every pipe family's name ends
/// so; no structure family's does).
fn is_pipe_family(name: &str) -> bool {
    name.ends_with("Pipe") || name.ends_with("Culvert")
}

fn structure_families() -> Vec<&'static str> {
    document::classes::aec::civil::network_part_families().into_iter().filter(|f| !is_pipe_family(f)).collect()
}

fn pipe_families() -> Vec<&'static str> {
    document::classes::aec::civil::network_part_families().into_iter().filter(|f| is_pipe_family(f)).collect()
}

/// The kinds of breakline ADDSURFACEBREAKLINES adds.
pub const BREAKLINE_TYPES: [&str; 3] = ["Standard", "Proximity", "Non-destructive"];

fn breakline_types() -> Vec<&'static str> {
    BREAKLINE_TYPES.to_vec()
}

const BREAKLINE_OPTIONS: &[Opt] = &[
    Opt { label: "Type", keyword: "T", key: "type", prompt: "Breakline type (? to list)", kind: OptKind::Choice(breakline_types) },
];

/// The kinds of boundary ADDSURFACEBOUNDARIES adds.
pub const BOUNDARY_TYPES: [&str; 4] = ["Outer", "Show", "Hide", "Data clip"];

fn boundary_types() -> Vec<&'static str> {
    BOUNDARY_TYPES.to_vec()
}

const BOUNDARY_OPTIONS: &[Opt] = &[
    Opt { label: "Type", keyword: "T", key: "type", prompt: "Boundary type (? to list)", kind: OptKind::Choice(boundary_types) },
    Opt { label: "Non-destructive", keyword: "N", key: "cut", prompt: "Cut the triangles the boundary crosses instead of leaving them out (? to list)", kind: OptKind::Choice(no_yes) },
];

/// SURFACEINTERSECT's closing options.
const INTERSECT_OPTIONS: &[Opt] = &[Opt {
    label: "Minimum length",
    keyword: "M",
    key: "min_length",
    prompt: "Shortest string to keep (drawing units)",
    kind: OptKind::Number,
}];

/// The sides SURFACETIE runs its batters on, looking along the base string.
pub const TIE_SIDES: [&str; 3] = ["Right", "Left", "Both"];

fn tie_sides() -> Vec<&'static str> {
    TIE_SIDES.to_vec()
}

/// How SURFACETIE's batters go round the outside of a corner.
pub const TIE_CORNERS: [&str; 2] = ["Round", "Square"];

fn tie_corners() -> Vec<&'static str> {
    TIE_CORNERS.to_vec()
}

fn no_yes() -> Vec<&'static str> {
    vec!["No", "Yes"]
}

/// SURFACETIE's closing options.
const TIE_OPTIONS: &[Opt] = &[
    Opt { label: "Side", keyword: "SI", key: "side", prompt: "Side of the base string for the batters (? to list)", kind: OptKind::Choice(tie_sides) },
    Opt { label: "Cut slope", keyword: "C", key: "cut", prompt: "Cut slope (1 in x, x:1 or %)", kind: OptKind::TextOr("1 in 2") },
    Opt { label: "Fill slope", keyword: "F", key: "fill", prompt: "Fill slope (1 in x, x:1 or %)", kind: OptKind::TextOr("1 in 4") },
    Opt { label: "Corners", keyword: "R", key: "corners", prompt: "Corners on the outside of a turn (? to list)", kind: OptKind::Choice(tie_corners) },
    Opt { label: "Start chainage", keyword: "ST", key: "start", prompt: "Chainage the batters start at (. for the start)", kind: OptKind::TextOr(".") },
    Opt { label: "End chainage", keyword: "E", key: "stop", prompt: "Chainage the batters end at (. for the end)", kind: OptKind::TextOr(".") },
    Opt { label: "Batter lines", keyword: "B", key: "lines", prompt: "Draw the batter lines too (? to list)", kind: OptKind::Choice(no_yes) },
    Opt { label: "Surface", keyword: "SU", key: "surface", prompt: "Make a TIN surface of the batters (? to list)", kind: OptKind::Choice(no_yes) },
];

/// The surfaces CREATECORRIDOR offers to build, by the link codes they follow.
pub const CORRIDOR_SURFACES: [&str; 4] = ["Top", "Datum", "Top and Datum", "None"];

fn corridor_surfaces() -> Vec<&'static str> {
    CORRIDOR_SURFACES.to_vec()
}

/// What CREATECORRIDOR locks its region to.
pub const CORRIDOR_LOCKS: [&str; 2] = ["Stations", "Geometry"];

fn corridor_locks() -> Vec<&'static str> {
    CORRIDOR_LOCKS.to_vec()
}

const CORRIDOR_OPTIONS: &[Opt] = &[
    Opt { label: "Surfaces", keyword: "S", key: "surfaces", prompt: "Corridor surfaces to build (? to list)", kind: OptKind::Choice(corridor_surfaces) },
    Opt { label: "Lock", keyword: "L", key: "lock", prompt: "Lock the region to the alignment's stations or geometry (? to list)", kind: OptKind::Choice(corridor_locks) },
];

const PIPE_NETWORK_OPTIONS: &[Opt] = &[
    Opt { label: "Structure family", keyword: "S", key: "structure", prompt: "Structure family (? to list)", kind: OptKind::Choice(structure_families) },
    Opt { label: "Pipe family", keyword: "P", key: "pipe", prompt: "Pipe family (? to list)", kind: OptKind::Choice(pipe_families) },
];

fn pressure_pipe_sizes() -> Vec<&'static str> {
    document::classes::aec::civil::pressure_part_descriptions().into_iter().filter(|d| d.starts_with("pipe-")).collect()
}

const PRESSURE_NETWORK_OPTIONS: &[Opt] = &[
    Opt { label: "Pipe size", keyword: "P", key: "pipe", prompt: "Pressure pipe (? to list)", kind: OptKind::Choice(pressure_pipe_sizes) },
];

fn pressure_fittings() -> Vec<&'static str> {
    document::classes::aec::civil::pressure_part_descriptions().into_iter().filter(|d| !d.starts_with("pipe-")).collect()
}

const PRESSURE_PART_OPTIONS: &[Opt] = &[
    Opt { label: "Part", keyword: "P", key: "part", prompt: "Fitting or appurtenance (? to list)", kind: OptKind::Choice(pressure_fittings) },
    Opt { label: "Rotation", keyword: "R", key: "rotation", prompt: "Rotation of the part about Z in degrees", kind: OptKind::Number },
];

const SITE_OPTIONS: &[Opt] = &[
    Opt { label: "Description", keyword: "D", key: "description", prompt: "Description of the site", kind: OptKind::Text },
];

const MASS_HAUL_OPTIONS: &[Opt] = &[
    Opt { label: "Free haul", keyword: "F", key: "free_haul", prompt: "Free haul distance", kind: OptKind::Number },
];

/// The label sets ADDALIGNMENTLABELGROUP places along an alignment.
pub const ALIGNMENT_LABEL_GROUPS: [&str; 3] = ["Major stations", "Minor stations", "Geometry points"];

fn alignment_label_groups() -> Vec<&'static str> {
    ALIGNMENT_LABEL_GROUPS.to_vec()
}

const ALIGNMENT_LABEL_GROUP_OPTIONS: &[Opt] = &[
    Opt { label: "Kind", keyword: "K", key: "kind", prompt: "Which labels to place (? to list)", kind: OptKind::Choice(alignment_label_groups) },
    Opt { label: "Increment", keyword: "I", key: "increment", prompt: "Distance between the labels", kind: OptKind::Number },
];

/// The label sets ADDPROFILELABELGROUP places on a profile's view.
pub const PROFILE_LABEL_GROUPS: [&str; 5] = ["Sag curves", "Crest curves", "Stations", "Minor stations", "Horizontal geometry points"];

fn profile_label_groups() -> Vec<&'static str> {
    PROFILE_LABEL_GROUPS.to_vec()
}

const PROFILE_LABEL_GROUP_OPTIONS: &[Opt] = &[
    Opt { label: "Kind", keyword: "K", key: "kind", prompt: "Which labels to place (? to list)", kind: OptKind::Choice(profile_label_groups) },
];

const SEGMENT_LABEL_OPTIONS: &[Opt] = &[
    Opt { label: "Station", keyword: "S", key: "station", prompt: "Station of the label along the feature line", kind: OptKind::Number },
];

const PARCEL_SEGMENT_LABEL_OPTIONS: &[Opt] = &[
    Opt { label: "Segment", keyword: "S", key: "segment", prompt: "Which segment of the lot line the label anchors to (0-based)", kind: OptKind::Number },
    Opt { label: "Fraction", keyword: "F", key: "fraction", prompt: "How far along that segment the label sits (0-1)", kind: OptKind::Number },
];

/// The package parameters CREATEASSEMBLY's options set.
pub const ASSEMBLY_KEYS: [&str; 7] = ["LaneWidth", "LaneSlope", "ShoulderWidth", "ShoulderSlope", "PaveDepth", "SideSlopeWidth", "SideSlope"];

/// The steps of civil command `name`; `None` for a command this module does not run.
pub fn steps(name: &str) -> Option<Vec<Step>> {
    use Filter::*;
    Some(match name {
        "CREATEPOINTS" => vec![Step::Points { prompt: "Specify location of point (x,y,z) or press Enter to end:" }],
        "CREATEALIGNMENT" => vec![
            Step::Objects { prompt: "Select a line or polyline to make an alignment of:", filter: Paths, slot: 0 },
            Step::Accept { prompt: "Press Enter to create the alignment or [Radius/Spiral length/Type/Gauge]:", options: ALIGNMENT_OPTIONS },
        ],
        "CREATEOFFSETALIGNMENT" => vec![
            Step::Objects { prompt: "Select the parent alignment:", filter: Alignments, slot: 0 },
            Step::Value { prompt: "Specify offset from the parent (negative to the left)", key: "offset", default: 3.5 },
        ],
        "ADDDESIGNSPEEDS" => vec![
            Step::Objects { prompt: "Select an alignment for the design speeds:", filter: Alignments, slot: 0 },
            Step::Points { prompt: "Specify station,design speed or press Enter to end:" },
        ],
        "ADDSTATIONEQUATIONS" => vec![
            Step::Objects { prompt: "Select an alignment for the station equations:", filter: Alignments, slot: 0 },
            Step::Points { prompt: "Specify station,station ahead or press Enter to end:" },
            Step::Accept { prompt: "Press Enter to add the station equations or [Direction]:", options: EQUATION_OPTIONS },
        ],
        "ADDSUPERELEVATION" => vec![
            Step::Objects { prompt: "Select an alignment with curves for the superelevation:", filter: Alignments, slot: 0 },
            Step::Accept { prompt: "Press Enter to add the superelevation or [Normal slope/Superelevation rate/Runoff length]:", options: SUPERELEVATION_OPTIONS },
        ],
        "EDITPROFILEGEOMETRY" => vec![
            Step::Objects { prompt: "Select a profile view:", filter: ProfileViews, slot: 0 },
            Step::Point { prompt: "Specify a point near the PVI to move:" },
            Step::Point { prompt: "Specify the PVI's new place:" },
            Step::Accept { prompt: "Press Enter to move the PVI or [Station/Elevation]:", options: PVI_OPTIONS },
        ],
        "EDITALIGNMENTGEOMETRY" => vec![
            Step::Objects { prompt: "Select an alignment to edit:", filter: Alignments, slot: 0 },
            Step::Point { prompt: "Specify a point near the PI to move:" },
            Step::Point { prompt: "Specify the PI's new place:" },
        ],
        "EDITFEATURELINE" => vec![
            Step::Objects { prompt: "Select a feature line to edit:", filter: FeatureLines, slot: 0 },
            Step::Points { prompt: "Specify point (x,y,elevation) or press Enter to end:" },
            Step::Accept { prompt: "Press Enter to edit the feature line or [Mode]:", options: FEATURE_LINE_OPTIONS },
        ],
        "CREATEPOINTLABELSTYLE" => vec![
            Step::Objects { prompt: "Select COGO points to give the label style or press Enter for none:", filter: CogoPoints, slot: 0 },
            Step::Accept { prompt: "Press Enter to create the label style or [Name/Text height/Color/Orientation]:", options: LABEL_STYLE_OPTIONS },
        ],
        "-CREATESURFACE" => vec![
            Step::Objects { prompt: "Select COGO points or points to make the surface of or press Enter for none:", filter: SurfacePoints, slot: 0 },
            Step::Objects { prompt: "Select lines or polylines to use as breaklines or press Enter for none:", filter: OptionalPaths, slot: 1 },
            Step::Objects { prompt: "Select a closed polyline as the outer boundary or press Enter for none:", filter: OptionalPaths, slot: 2 },
        ],
        "ADDSURFACEBREAKLINES" => vec![
            Step::Objects { prompt: "Select a TIN surface or press Enter for the newest empty one:", filter: TinSurfaces, slot: 0 },
            Step::Objects { prompt: "Select lines, polylines or feature lines to add as breaklines:", filter: OptionalPaths, slot: 1 },
            Step::Accept { prompt: "Press Enter to add the breaklines or [Type]:", options: BREAKLINE_OPTIONS },
        ],
        "ADDSURFACEBOUNDARIES" => vec![
            Step::Objects { prompt: "Select a TIN surface or press Enter for the newest empty one:", filter: TinSurfaces, slot: 0 },
            Step::Objects { prompt: "Select a closed polyline to add as a boundary:", filter: OptionalPaths, slot: 1 },
            Step::Accept { prompt: "Press Enter to add the boundary or [Type/Non-destructive]:", options: BOUNDARY_OPTIONS },
        ],
        "CREATEPROFILE" => vec![
            Step::Objects { prompt: "Select an alignment for the profile:", filter: Alignments, slot: 0 },
            Step::Points { prompt: "Specify PVI (station,elevation) or press Enter to end:" },
            Step::Value { prompt: "Specify vertical curve length, K value or radius at the inner PVIs (0 for none)", key: "curve", default: 0.0 },
            Step::Accept { prompt: "Press Enter to create the profile or [Curve type/Layout]:", options: PROFILE_OPTIONS },
        ],
        "SURFACEINTERSECT" => vec![
            Step::Objects { prompt: "Select the first surface:", filter: TinSurfaces, slot: 0 },
            Step::Objects { prompt: "Select the second surface:", filter: TinSurfaces, slot: 1 },
            Step::Accept { prompt: "Press Enter to create the intersection or [Minimum length]:", options: INTERSECT_OPTIONS },
        ],
        "SURFACETIE" => vec![
            Step::Objects { prompt: "Select the base string (3D polyline, feature line or survey figure):", filter: BaseStrings, slot: 0 },
            Step::Objects { prompt: "Select the target surface:", filter: TinSurfaces, slot: 1 },
            Step::Objects { prompt: "Select an alignment for the chainages, or Enter for the base string's own:", filter: OptionalAlignments, slot: 2 },
            Step::Value { prompt: "Interval between batters along the base string", key: "interval", default: 1.0 },
            Step::Value { prompt: "Longest batter (plan distance)", key: "max_distance", default: 50.0 },
            Step::Accept { prompt: "Press Enter to create the tie or [Side/Cut slope/Fill slope/Corners/Start chainage/End chainage/Batter lines/Surface]:", options: TIE_OPTIONS },
        ],
        "CREATESURFACEPROFILE" => vec![
            Step::Objects { prompt: "Select an alignment for the surface profile:", filter: Alignments, slot: 0 },
            Step::Objects { prompt: "Select the TIN surface to sample:", filter: TinSurfaces, slot: 1 },
            Step::Value { prompt: "Specify offset from the alignment (negative to the left)", key: "offset", default: 0.0 },
        ],
        "CREATEOFFSETPROFILE" => vec![
            Step::Objects { prompt: "Select an offset alignment:", filter: Alignments, slot: 0 },
            Step::Value { prompt: "Specify slope across the offset (rise over run)", key: "slope", default: 0.0 },
        ],
        "CREATEPROFILEVIEW" => vec![
            Step::Objects { prompt: "Select an alignment for the profile view:", filter: Alignments, slot: 0 },
            Step::Point { prompt: "Specify lower left corner of the profile view:" },
            Step::Accept {
                prompt: "Press Enter to create the view or [Start station/End station/Minimum elevation/Maximum elevation/Vertical exaggeration/Bands]:",
                options: VIEW_OPTIONS,
            },
        ],
        "CREATECORRIDOR" => vec![
            Step::Objects { prompt: "Select a baseline alignment that has a profile:", filter: Alignments, slot: 0 },
            Step::Objects { prompt: "Select an assembly:", filter: Assemblies, slot: 1 },
            Step::Accept { prompt: "Press Enter to create the corridor or [Surfaces/Lock]:", options: CORRIDOR_OPTIONS },
        ],
        "REBUILDCORRIDOR" => vec![
            Step::Objects { prompt: "Select corridors to rebuild or press Enter for all:", filter: OptionalCorridors, slot: 0 },
        ],
        "CREATESAMPLELINES" => vec![
            Step::Objects { prompt: "Select an alignment for the sample lines:", filter: Alignments, slot: 0 },
            Step::Objects { prompt: "Select TIN surfaces to sample or press Enter for none:", filter: TinSurfaces, slot: 1 },
            Step::Value { prompt: "Specify sample line increment", key: "increment", default: 20.0 },
            Step::Value { prompt: "Specify swath width on each side", key: "swath", default: 20.0 },
        ],
        "CREATESECTIONVIEWS" => vec![
            Step::Objects { prompt: "Select a sample line group:", filter: SampleLineGroups, slot: 0 },
            Step::Point { prompt: "Specify the lower left corner of the section views:" },
        ],
        "CREATEINTERSECTION" => vec![
            Step::Objects { prompt: "Select the main road alignment:", filter: Alignments, slot: 0 },
            Step::Objects { prompt: "Select the crossing road alignment:", filter: Alignments, slot: 1 },
            Step::Accept { prompt: "Press Enter to create the intersection or [Offset width]:", options: INTERSECTION_OPTIONS },
        ],
        "CREATECURBRETURN" => vec![
            Step::Objects { prompt: "Select the first road alignment:", filter: Alignments, slot: 0 },
            Step::Objects { prompt: "Select the second road alignment:", filter: Alignments, slot: 1 },
            Step::Point { prompt: "Specify a point in the corner to round:" },
            Step::Accept { prompt: "Press Enter to create the curb return or [Radius/Offset/Overlap]:", options: CURB_RETURN_OPTIONS },
        ],
        "CREATEPARCEL" => vec![Step::Objects { prompt: "Select lines or polylines to make lot lines of:", filter: Paths, slot: 0 }],
        "CREATEPARCELFROMOBJECTS" => vec![Step::Objects { prompt: "Select lines, arcs, or polylines to convert into parcels or [Xref]:", filter: LotLineSources, slot: 0 }],
        "CREATEPARCELROW" => vec![Step::Objects { prompt: "Select parcels:", filter: Parcels, slot: 0 }],
        "CREATEASSEMBLY" => vec![
            Step::Point { prompt: "Specify assembly baseline location:" },
            Step::Accept {
                prompt: "Press Enter to create the assembly or [Lane width/Lane slope/Shoulder width/Shoulder slope/Pavement depth/Side slope width/Side slope]:",
                options: ASSEMBLY_OPTIONS,
            },
        ],
        "CREATEPIPENETWORK" => vec![
            Step::Points { prompt: "Specify structure location or press Enter to end:" },
            Step::Accept { prompt: "Press Enter to create the pipe network or [Structure family/Pipe family]:", options: PIPE_NETWORK_OPTIONS },
        ],
        "CREATEPRESSURENETWORK" => vec![
            Step::Points { prompt: "Specify pipe vertex or press Enter to end:" },
            Step::Accept { prompt: "Press Enter to create the pressure network or [Pipe size]:", options: PRESSURE_NETWORK_OPTIONS },
        ],
        "ADDPRESSUREPART" => vec![
            Step::Objects { prompt: "Select a part of the pressure network:", filter: PressureParts, slot: 0 },
            Step::Point { prompt: "Specify the location of the fitting or appurtenance:" },
            Step::Accept { prompt: "Press Enter to add the part or [Part/Rotation]:", options: PRESSURE_PART_OPTIONS },
        ],
        "ADDNETWORKPARTPLANLABEL" => vec![Step::Objects { prompt: "Select pipes and structures to label:", filter: NetworkParts, slot: 0 }],
        "ADDSPANNINGPIPEPLANLABEL" => vec![
            Step::Objects { prompt: "Select the pipe the label starts on:", filter: NetworkPipes, slot: 0 },
            Step::Objects { prompt: "Select the further pipes and structures it spans:", filter: NetworkParts, slot: 1 },
        ],
        "ADDNETWORKPARTPROFLABEL" => vec![
            Step::Objects { prompt: "Select pipes and structures in a profile view to label:", filter: ProfileNetworkParts, slot: 0 },
            Step::Objects { prompt: "Select the profile view they are drawn in:", filter: ProfileViews, slot: 1 },
        ],
        "CREATEFEATURELINES" | "CREATEFEATURELINE" => vec![Step::Objects { prompt: "Select lines, arcs, polylines or 3d polylines to convert to feature lines or [Xref]:", filter: LotLineSources, slot: 0 }],
        "CREATESITE" => vec![Step::Accept { prompt: "Press Enter to create the site or [Description]:", options: SITE_OPTIONS }],
        "CREATESURVEYFIGURE" => vec![
            Step::Objects { prompt: "Select closed polylines to make survey figures of:", filter: Paths, slot: 0 },
            Step::Accept { prompt: "Press Enter to create the survey figures:", options: &[] },
        ],
        "CREATEMASSHAULLINE" => vec![
            Step::Objects { prompt: "Select a sample line group for the mass haul line:", filter: SampleLineGroups, slot: 0 },
            Step::Points { prompt: "Specify station,cumulative volume or press Enter to end:" },
            Step::Accept { prompt: "Press Enter to create the mass haul line or [Free haul]:", options: MASS_HAUL_OPTIONS },
        ],
        "ADDALIGNMENTLABELGROUP" => vec![
            Step::Objects { prompt: "Select an alignment to label:", filter: Alignments, slot: 0 },
            Step::Accept { prompt: "Press Enter to add the label group or [Kind/Increment]:", options: ALIGNMENT_LABEL_GROUP_OPTIONS },
        ],
        "ADDPROFILELABELGROUP" => vec![
            Step::Objects { prompt: "Select a profile to label:", filter: Profiles, slot: 0 },
            Step::Objects { prompt: "Select the profile view to label it in:", filter: ProfileViews, slot: 1 },
            Step::Accept { prompt: "Press Enter to add the label group or [Kind]:", options: PROFILE_LABEL_GROUP_OPTIONS },
        ],
        "ADDSECTIONBAND" => vec![Step::Objects { prompt: "Select a section view to give a data band:", filter: SectionViews, slot: 0 }],
        "ADDSEGMENTLABEL" => vec![
            Step::Objects { prompt: "Select a feature line to label:", filter: FeatureLines, slot: 0 },
            Step::Accept { prompt: "Press Enter to add the segment label or [Station]:", options: SEGMENT_LABEL_OPTIONS },
        ],
        "ADDPARCELSEGMENTLABEL" => vec![
            Step::Objects { prompt: "Select a lot line to label:", filter: ParcelSegments, slot: 0 },
            Step::Point { prompt: "Specify the label position:" },
            Step::Accept { prompt: "Press Enter to add the label or [Segment/Fraction]:", options: PARCEL_SEGMENT_LABEL_OPTIONS },
        ],
        _ => return None,
    })
}

impl CadModule for CivilModule {
    fn id(&self) -> &'static str {
        "civil"
    }

    fn title(&self) -> &'static str {
        "Civil"
    }

    fn ribbon_groups(&self) -> &[RibbonGroup] {
        static GROUPS: std::sync::OnceLock<Vec<RibbonGroup>> = std::sync::OnceLock::new();
        GROUPS.get_or_init(|| {
            vec![
                RibbonGroup {
                    title: "Create Ground Data",
                    tools: vec![
                        RibbonItem::LargeTool(ToolDef {
                            id: "CREATEPOINTS",
                            label: "Create Points",
                            icon: icon!("points"),
                            event: ModuleEvent::Command(crate::modules::civil::OPEN_COMMAND.to_string()),
                        }),
                        tool("CREATEPOINTGROUP", "Create Point Group", icon!("pointgroup")),
                        tool("CREATEPOINTLABELSTYLE", "Create Point Label Style", icon!("pointlabelstyle")),
                        RibbonItem::LabeledDropdown {
                            id: "SURFACES_DROPDOWN",
                            label: "Surfaces",
                            icon: icon!("surfaces/create"),
                            items: vec![
                                ("CREATESURFACE", "Create Surface", icon!("surfaces/create")),
                                ("-CREATESURFACE", "Create Surface from Points and Breaklines", icon!("surfaces/tin")),
                                ("CREATECOMPOSITESURFACE", "Create Composite Surface", icon!("surfaces/composite")),
                                ("SURFACEEXPLORER", "Surface Explorer", icon!("surfaces/explorer")),
                                ("CREATESURFACEGRIDFROMDEM", "Create Surface from DEM", icon!("surfaces/dem")),
                                ("SURFACEFROMPOINTCLOUD", "Create Surface from Point Cloud", icon!("surfaces/pointcloud")),
                                ("CREATESURFACEFROMTIN", "Create Surface from TIN", icon!("surfaces/tin")),
                                ("CREATESURFACEFROMGISDATA", "Create Surface from GIS Data", icon!("surfaces/gis")),
                                ("CREATEDETACHEDGRADINGSURF", "Create Surface from Grading", icon!("surfaces/grading")),
                                ("CORRIDOREXTRACTSURFACES", "Create Surface from Corridor", icon!("surfaces/corridor")),
                                ("SURFACETIE", "Surface Tie", icon!("surfaces/tie")),
                                ("CREATECROPSURFACE", "Create Cropped Surface", icon!("surfaces/cropped")),
                                ("SURFACEINTERSECT", "Surface Intersection", icon!("surfaces/intersect")),
                                ("WATERDROP", "Water Drop", icon!("surfaces/waterdrop")),
                                ("SURFACEWATERSHEDS", "Watersheds", icon!("surfaces/watersheds")),
                                ("SURFACECATCHMENT", "Catchment", icon!("surfaces/catchment")),
                                ("SURFACESLOPEBANDS", "Slope Bands", icon!("surfaces/slopebands")),
                                ("SURFACEELEVATIONS", "Elevation Colors", icon!("surfaces/elevations")),
                                ("SURFACEELEVATIONBANDS", "Elevation Bands", icon!("surfaces/elevationbands")),
                                ("SURFACEASPECTS", "Aspects", icon!("surfaces/aspects")),
                                ("SURFACESLOPEARROWS", "Slope Arrows", icon!("surfaces/slopearrows")),
                                ("SURFACEEXTRACT", "Extract Contours", icon!("surfaces/extract")),
                                ("SURFACEDRAPE", "Drape Objects", icon!("surfaces/drape")),
                                ("CHANGEELEVATION", "Change Elevation", icon!("surfaces/changeelevation")),
                                ("ADDSURFACEBREAKLINES", "Add Breaklines", icon!("surfaces/addbreaklines")),
                                ("ADDSURFACEBOUNDARIES", "Add Boundary", icon!("surfaces/addboundary")),
                                ("SURFACEADDPOINT", "Add Point", icon!("surfaces/addpoint")),
                                ("SURFACEDELETEPOINT", "Delete Point", icon!("surfaces/deletepoint")),
                                ("SURFACESWAPEDGE", "Swap Edge", icon!("surfaces/swapedge")),
                                ("SURFACERAISE", "Raise/Lower Surface", icon!("surfaces/raise")),
                                ("SURFACEOFFSET", "Offset Surface", icon!("surfaces/offset")),
                                ("CUTFILLMAP", "Cut/Fill Map", icon!("surfaces/cutfill")),
                                ("SURFACEBOUNDEDVOLUME", "Bounded Volume", icon!("surfaces/boundedvolume")),
                                ("SURFACESMOOTH", "Smooth Surface", icon!("surfaces/smooth")),
                                ("SURFACESIMPLIFY", "Simplify Surface", icon!("surfaces/simplify")),
                            ],
                            // The face opens the list and keeps its own icon.
                            default: "",
                        },
                        RibbonItem::LabeledDropdown {
                            id: "TRAVERSE_DROPDOWN",
                            label: "Traverse",
                            icon: icon!("traverse"),
                            items: vec![
                                ("TRAVERSEEDITOR", "Traverse Editor", icon!("traverse/editor")),
                                ("TRAVERSEADJUSTMENT", "Traverse Adjustment", icon!("traverse/adjust")),
                            ],
                            default: "",
                        },
                        tool("CREATESITE", "Create Site", icon!("site")),
                        tool("CREATESURVEYFIGURE", "Create Survey Figure", icon!("surveyfigure")),
                    ],
                },
                RibbonGroup {
                    title: "Design",
                    tools: vec![
                        RibbonItem::LabeledDropdown {
                            id: "PARCEL_DROPDOWN",
                            label: "Parcel",
                            icon: icon!("parcel"),
                            items: vec![
                                ("CREATEPARCELBYLAYOUT", "Parcel Creation Tools", icon!("parcel")),
                                ("CREATEPARCELFROMOBJECTS", "Create Parcel from Objects", icon!("parcel/objects")),
                                ("CREATEPARCELROW", "Create Right of Way", icon!("parcel/row")),
                                ("ADDPARCELTABLE", "Add Parcel Table", icon!("parcel")),
                            ],
                            // The face opens the list and keeps its own icon.
                            default: "",
                        },
                        RibbonItem::LabeledDropdown {
                            id: "FEATURE_LINE_DROPDOWN",
                            label: "Feature Line",
                            icon: icon!("featureline"),
                            items: vec![
                                ("DRAWFEATURELINE", "Create Feature Line", icon!("featureline")),
                                ("CREATEFEATURELINES", "Create Feature Lines from Objects", icon!("featureline")),
                                ("CREATEFEATURELINEFROMALIGN", "Create Feature Lines from Alignment", icon!("alignment")),
                                ("FEATURELINESFROMCORRIDOR", "Create Feature Line from Corridor", icon!("corridor")),
                                ("OFFSETFEATURE", "Create Feature Line from Stepped Offset", icon!("offsetalignment")),
                            ],
                            default: "",
                        },
                        RibbonItem::LabeledDropdown {
                            id: "GRADING_DROPDOWN",
                            label: "Grading",
                            icon: icon!("grading"),
                            items: vec![
                                ("GRADINGTOOLS", "Grading Creation Tools", icon!("grading")),
                                ("CREATEGRADINGINFILL", "Create Grading Infill", icon!("gradinginfill")),
                                ("CREATEGRADINGGROUP", "Create Grading Group", icon!("gradinggroup")),
                                ("EXTENDGRADE", "Extend Grade", icon!("extendgrade")),
                            ],
                            default: "",
                        },
                        tool("CREATEALIGNMENT", "Create Alignment", icon!("alignment")),
                        tool("CREATEOFFSETALIGNMENT", "Create Offset Alignment", icon!("offsetalignment")),
                        tool("ADDDESIGNSPEEDS", "Add Design Speeds", icon!("designspeeds")),
                        tool("ADDSTATIONEQUATIONS", "Add Station Equations", icon!("stationequations")),
                        tool("ALIGNMENTREPORT", "Alignment Report", icon!("alignmentreport")),
                        tool("ADDSUPERELEVATION", "Add Superelevation", icon!("superelevation")),
                        tool("CREATEPROFILE", "Create Profile", icon!("profile")),
                        tool("CREATESURFACEPROFILE", "Create Surface Profile", icon!("surfaceprofile")),
                        tool("CREATEOFFSETPROFILE", "Create Offset Profile", icon!("offsetprofile")),
                        tool("CREATEPROFILEVIEW", "Create Profile View", icon!("profileview")),
                        tool("EDITPROFILEGEOMETRY", "Edit Profile Geometry", icon!("editprofile")),
                        tool("EDITALIGNMENTGEOMETRY", "Edit Alignment Geometry", icon!("editalignment")),
                        tool("EDITFEATURELINE", "Edit Feature Line", icon!("editfeatureline")),
                        tool("CREATEASSEMBLY", "Create Assembly", icon!("assembly")),
                        tool("CREATECORRIDOR", "Create Corridor", icon!("corridor")),
                        tool("REBUILDCORRIDOR", "Rebuild Corridor", icon!("rebuildcorridor")),
                        tool("EDITCORRIDORPROPERTIES", "Corridor Properties", icon!("corridorproperties")),
                        tool("VIEWEDITCORRIDORSECTION", "Corridor Section", icon!("corridorsection")),
                        tool("CREATESAMPLELINES", "Create Sample Lines", icon!("samplelines")),
                        tool("CREATESECTIONVIEWS", "Create Section Views", icon!("sectionviews")),
                        tool("CREATEINTERSECTION", "Create Intersection", icon!("intersection")),
                        tool("CREATECURBRETURN", "Create Curb Return", icon!("curbreturn")),
                        tool("SWEPTPATH", "Swept Path", icon!("sweptpath")),
                        tool("CREATEMASSHAULLINE", "Create Mass Haul Line", icon!("masshaul")),
                        tool("SECTIONVOLUMES", "Section Volumes", icon!("sectionvolumes")),
                        tool("SECTIONSHEETS", "Section Sheets", icon!("sectionsheets")),
                        tool("ADDALIGNMENTLABELGROUP", "Add Alignment Label Group", icon!("alignmentlabelgroup")),
                        tool("ADDPROFILELABELGROUP", "Add Profile Label Group", icon!("profilelabelgroup")),
                        tool("ADDSECTIONBAND", "Add Section Data Band", icon!("sectionband")),
                        tool("ADDSEGMENTLABEL", "Add Segment Label", icon!("segmentlabel")),
                        tool("ADDPARCELSEGMENTLABEL", "Add Parcel Segment Label", icon!("parcelsegmentlabel")),
                    ],
                },
                RibbonGroup {
                    title: "Networks",
                    tools: vec![
                        tool("CREATEPIPENETWORK", "Create Pipe Network", icon!("pipenetwork")),
                        tool("CREATEPRESSURENETWORK", "Create Pressure Network", icon!("pressurenetwork")),
                        tool("ADDPRESSUREPART", "Add Fitting or Appurtenance", icon!("pressurenetwork")),
                        tool("ADDNETWORKPARTPLANLABEL", "Add Network Part Label", icon!("segmentlabel")),
                        tool("ADDSPANNINGPIPEPLANLABEL", "Add Spanning Pipe Label", icon!("segmentlabel")),
                        tool("ADDNETWORKPARTPROFLABEL", "Add Network Part Profile Label", icon!("profilelabelgroup")),
                    ],
                },
                RibbonGroup {
                    title: "Conformance",
                    tools: vec![
                        tool("CONFORMSURFACE", "Surface Conformance", icon!("conformance/surface")),
                        tool("CONFORMSTRING", "String Conformance", icon!("conformance/string")),
                        tool("CONFORMDRAINAGE", "Drainage Conformance", icon!("conformance/drainage")),
                        tool("CONFORMPOINT", "Point Conformance", icon!("conformance/point")),
                    ],
                },
                RibbonGroup {
                    title: "Machine Control",
                    tools: vec![tool("MCEXPORT", "Machine Control Export", icon!("mcexport"))],
                },
            ]
        })
    }
}

/// What the ribbon's Create Points button runs: it opens or closes this menu.
pub const OPEN_COMMAND: &str = "_CIVILPOINTSMENU";
