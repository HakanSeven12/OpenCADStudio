//! The surface modelling commands. Each is a list of steps — objects gathered, picks on
//! surfaces, points, values, and a closing prompt whose options set values — collected here
//! into one [`SurfaceRequest`] the app carries out with Solidcore.

use crate::command::SelectionGathering;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use document::{EntityType, Handle};
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind, SelectionEntity};
pub use crate::command::requests::SurfaceRequest;
pub use crate::entities::civil::civil_class;
use crate::entities::arch::class as arch_class;
use crate::command::result::DocumentEdit;

/// What a gathering step keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    /// Lines, arcs, circles, ellipses, polylines and splines.
    Curves,
    /// Surfaces.
    Surfaces,
    /// Splines and surfaces (CVREBUILD).
    SplinesOrSurfaces,
    /// Surfaces, solids and regions.
    Bodies,
    /// Civil 3D COGO points.
    CogoPoints,
    /// COGO points and points.
    SurfacePoints,
    /// Civil 3D alignments.
    Alignments,
    /// Civil 3D assemblies.
    Assemblies,
    /// Civil 3D corridors; a step of them may be passed with none selected.
    OptionalCorridors,
    /// Civil 3D sample line groups.
    SampleLineGroups,
    /// Civil 3D TIN surfaces; a step of them may be passed with none selected.
    TinSurfaces,
    /// Civil 3D feature lines.
    FeatureLines,
    /// Civil 3D layout profiles.
    Profiles,
    /// Civil 3D profile views.
    ProfileViews,
    /// Civil 3D section views.
    SectionViews,
    /// Civil 3D gradings; a step of them may be passed with none selected.
    Gradings,
    /// Civil 3D lot lines (parcel segments).
    ParcelSegments,
    /// Lines, 2D and 3D polylines.
    Paths,
    /// Lines, arcs, 2D and 3D polylines (what becomes a lot line).
    LotLineSources,
    /// Parcel records (sites share their class).
    Parcels,
    /// Lines, 2D and 3D polylines; a step of them may be passed with none selected.
    OptionalPaths,
    /// 3D polylines, feature lines and survey figures (a batter's base string).
    BaseStrings,
    /// Civil 3D alignments; a step of them may be passed with none selected.
    OptionalAlignments,
    /// Subdivision meshes.
    Meshes,
    /// Subdivision meshes, polygon meshes and polyface meshes.
    AnyMeshes,
    /// What converts to a subdivision mesh: solids, surfaces, regions, 3D faces, polygon and
    /// polyface meshes.
    MeshSources,
    /// What converts to a surface: meshes, solids and regions.
    SurfaceSources,
    /// Civil 3D gravity network pipes and structures.
    NetworkParts,
    /// Civil 3D gravity network pipes.
    NetworkPipes,
    /// Civil 3D pressure network pipes, fittings and appurtenances.
    PressureParts,
    /// Network parts drawn in a profile view.
    ProfileNetworkParts,
    /// Stairs of a building.
    Stairs,
    /// Spaces of a building.
    Spaces,
    /// Section lines of a building.
    SectionLines,
    /// Elevation lines of a building.
    ElevationLines,
    /// Pictures of sections and elevations; a step of them may be passed with none selected.
    OptionalSections,
    /// What has a body: solids, surfaces, meshes, references and parts of a building.
    Models,
    /// Block references.
    BlockReferences,
    /// Circles.
    Circles,
    /// Part references of a mechanical drawing.
    PartReferences,
    /// Ducts, pipes, conduits, cable trays and wires of building services.
    Runs,
}

/// The DXF name of an object of building services or of a mechanical drawing.
fn toolset_class(entity: &EntityType) -> Option<&str> {
    use document::entities::ExtendedEntityData::{Mechanical, Mep};
    match entity {
        EntityType::Extended(extended) => match &extended.data {
            Mep(data) | Mechanical(data) => Some(data.dxf_name.as_str()),
            _ => None,
        },
        _ => None,
    }
}

impl Filter {
    fn keeps(self) -> fn(&EntityType) -> bool {
        match self {
            Filter::Curves => |e| {
                matches!(
                    e,
                    EntityType::Line(_)
                        | EntityType::Arc(_)
                        | EntityType::Circle(_)
                        | EntityType::Ellipse(_)
                        | EntityType::Spline(_)
                        | EntityType::LwPolyline(_)
                        | EntityType::Polyline2D(_)
                        | EntityType::Polyline3D(_)
                        | EntityType::Helix(_)
                )
            },
            Filter::Surfaces => |e| matches!(e, EntityType::Surface(_)),
            Filter::SplinesOrSurfaces => |e| matches!(e, EntityType::Spline(_) | EntityType::Surface(_)),
            Filter::Bodies => |e| {
                matches!(e, EntityType::Surface(_) | EntityType::Solid3D(_) | EntityType::Region(_))
            },
            Filter::CogoPoints => |e| civil_class(e) == Some("AECC_COGO_POINT"),
            Filter::SurfacePoints => |e| matches!(e, EntityType::Point(_)) || civil_class(e) == Some("AECC_COGO_POINT"),
            Filter::Alignments | Filter::OptionalAlignments => |e| civil_class(e) == Some("AECC_ALIGNMENT"),
            Filter::BaseStrings => |e| matches!(e, EntityType::Polyline3D(_)) || matches!(civil_class(e), Some("AECC_FEATURE_LINE" | "AECC_SVFIGURE")),
            Filter::Assemblies => |e| civil_class(e) == Some("AECC_ASSEMBLY"),
            Filter::OptionalCorridors => |e| civil_class(e) == Some("AECC_CORRIDOR"),
            Filter::SampleLineGroups => |e| civil_class(e) == Some("AECC_SAMPLE_LINE_GROUP"),
            Filter::TinSurfaces => |e| civil_class(e) == Some("AECC_TIN_SURFACE"),
            Filter::FeatureLines => |e| civil_class(e) == Some("AECC_FEATURE_LINE"),
            Filter::Profiles => |e| civil_class(e) == Some("AECC_PROFILE"),
            Filter::ProfileViews => |e| civil_class(e) == Some("AECC_PROFILE_VIEW"),
            Filter::SectionViews => |e| civil_class(e) == Some("AECC_GRAPH_SECTION_VIEW"),
            Filter::Gradings => |e| civil_class(e) == Some("AECC_GRADING"),
            Filter::ParcelSegments => |e| civil_class(e) == Some("AECC_PARCEL_SEGMENT"),
            Filter::Parcels => |e| civil_class(e) == Some("AECC_PARCEL"),
            Filter::NetworkParts => |e| matches!(civil_class(e), Some("AECC_PIPE" | "AECC_STRUCTURE")),
            Filter::NetworkPipes => |e| civil_class(e) == Some("AECC_PIPE"),
            Filter::PressureParts => |e| matches!(civil_class(e), Some("AECC_PRESSUREPIPE" | "AECC_FITTING" | "AECC_APPURTENANCE")),
            Filter::ProfileNetworkParts => |e| civil_class(e) == Some("AECC_GRAPH_PROFILE_NETWORK_PART"),
            Filter::Stairs => |e| arch_class(e) == Some("AEC_STAIR"),
            Filter::Spaces => |e| arch_class(e) == Some("AEC_SPACE"),
            Filter::SectionLines => |e| arch_class(e) == Some("AEC_BDG_SECTIONLINE"),
            Filter::ElevationLines => |e| arch_class(e) == Some("AEC_BDG_ELEVLINE"),
            Filter::OptionalSections => |e| arch_class(e) == Some("AEC_2D_SECTION"),
            // A space is air, and a section line is no part of what it shows.
            Filter::Models => |e| match arch_class(e) {
                Some(class) => !matches!(class, "AEC_SPACE" | "AEC_ZONE" | "AEC_BDG_SECTIONLINE" | "AEC_BDG_ELEVLINE" | "AEC_2D_SECTION"),
                None => {
                    matches!(
                        e,
                        EntityType::Solid3D(_)
                            | EntityType::Surface(_)
                            | EntityType::Region(_)
                            | EntityType::Mesh(_)
                            | EntityType::PolygonMesh(_)
                            | EntityType::PolyfaceMesh(_)
                            | EntityType::Insert(_)
                    )
                }
            },
            Filter::BlockReferences => |e| matches!(e, EntityType::Insert(_)),
            Filter::Circles => |e| matches!(e, EntityType::Circle(_)),
            Filter::PartReferences => |e| toolset_class(e) == Some("ACMPARTREF"),
            Filter::Runs => |e| {
                matches!(
                    toolset_class(e),
                    Some(
                        "AECB_DUCT"
                            | "AECB_PIPE"
                            | "AECB_CONDUIT"
                            | "AECB_CABLETRAY"
                            | "AECB_DUCTFLEX"
                            | "AECB_PIPEFLEX"
                            | "AECB_WIRE"
                            | "AECB_SCHEMATIC_PIPE"
                    )
                )
            },
            Filter::LotLineSources => |e| {
                matches!(e, EntityType::Line(_) | EntityType::Arc(_) | EntityType::LwPolyline(_) | EntityType::Polyline2D(_) | EntityType::Polyline3D(_))
            },
            Filter::Meshes => |e| matches!(e, EntityType::Mesh(_)),
            Filter::AnyMeshes => |e| matches!(e, EntityType::Mesh(_) | EntityType::PolygonMesh(_) | EntityType::PolyfaceMesh(_)),
            Filter::MeshSources => crate::modules::mesh::mesh_source,
            Filter::SurfaceSources => |e| {
                matches!(
                    e,
                    EntityType::Mesh(_) | EntityType::PolygonMesh(_) | EntityType::PolyfaceMesh(_) | EntityType::Solid3D(_) | EntityType::Region(_)
                )
            },
            Filter::Paths => |e| {
                matches!(e, EntityType::Line(_) | EntityType::LwPolyline(_) | EntityType::Polyline2D(_) | EntityType::Polyline3D(_))
            },
            // A surface's breaklines and boundary: feature lines too, their arcs
            // chorded when the surface is built.
            Filter::OptionalPaths => |e| match e {
                EntityType::Line(_) | EntityType::LwPolyline(_) | EntityType::Polyline2D(_) | EntityType::Polyline3D(_) => true,
                EntityType::Extended(x) => matches!(&x.data, document::entities::ExtendedEntityData::Civil(a) if a.dxf_name == "AECC_FEATURE_LINE"),
                _ => false,
            },
        }
    }
}

/// An option of a closing prompt: typing its keyword asks for the value it sets.
#[derive(Clone, Copy, Debug)]
pub struct Opt {
    pub label: &'static str,
    pub keyword: &'static str,
    /// The value it sets.
    pub key: &'static str,
    /// What it asks.
    pub prompt: &'static str,
    pub kind: OptKind,
}

/// What an option's value is.
#[derive(Clone, Copy, Debug)]
pub enum OptKind {
    /// A number, kept in `values`.
    Number,
    /// Text, kept in `texts`.
    Text,
    /// One of a list (typed in part; `?` lists it), kept in `texts`.
    Choice(fn() -> Vec<&'static str>),
    /// Text, kept in `texts`, offered at this until one is given.
    TextOr(&'static str),
}

/// Create Parcel from Objects' prompt for objects inside references.
pub const XREF_PROMPT: &str = "Select from XREF:";

/// One step of a surface command.
#[derive(Clone, Copy, Debug)]
pub enum Step {
    /// Objects gathered by any selection, kept by `filter`, into `objects[slot]`.
    Objects { prompt: &'static str, filter: Filter, slot: usize },
    /// Points picked on objects (an edge, a face, a place on a surface), into `picks[slot]`;
    /// `once` moves on after one pick, otherwise Enter does.
    Picks { prompt: &'static str, slot: usize, once: bool },
    /// A point, into `points`.
    Point { prompt: &'static str },
    /// Points, into `points`, until Enter.
    Points { prompt: &'static str },
    /// A number, kept under `key`, offered at its last value.
    Value { prompt: &'static str, key: &'static str, default: f64 },
    /// What an option asks, asked on its own: a text or a choice no object goes without.
    Ask(Opt),
    /// The closing prompt: Enter carries the command out; an option sets its value first.
    Accept { prompt: &'static str, options: &'static [Opt] },
}

impl Step {
    /// The part of an object a pick step names (its hover and selection ring
    /// that part alone); `None` for a pick of a whole object or a place.
    pub fn part(self) -> Option<crate::scene::sub_select::PartPick> {
        use crate::scene::sub_select::PartPick;
        let Step::Picks { prompt, .. } = self else {
            return None;
        };
        match prompt {
            "Select first surface edge to blend:"
            | "Select second surface edge to blend:"
            | "Select surface edges to extend:"
            | "Select crease to remove:"
            | "Select connecting mesh edges to create a new mesh face:" => Some(PartPick::Edge),
            "Select face:"
            | "Select a surface or solid face to project onto:"
            | "Select mesh faces to extrude:"
            | "Select a mesh face to split:"
            | "Select adjacent mesh faces to merge:"
            | "Select first triangular mesh face to spin:"
            | "Select second adjacent triangular mesh face to spin:" => Some(PartPick::Face),
            "Select mesh edges or faces to crease:" | "Select mesh face or edge to collapse:" => {
                Some(PartPick::EdgeOrFace)
            }
            _ => None,
        }
    }
}

impl SurfaceRequest {
    /// The value under `key`, or `default`.
    pub fn value(&self, key: &str, default: f64) -> f64 {
        self.values.get(key).copied().unwrap_or(default)
    }

    /// The text under `key`, if one was given.
    pub fn text(&self, key: &str) -> Option<&str> {
        self.texts.get(key).map(String::as_str).filter(|t| !t.is_empty())
    }
}

/// The place of the entry of `choices` that `typed` names: the one equal to it, else the
/// first that holds every word of it (case ignored).
fn choose<S: AsRef<str>>(choices: &[S], typed: &str) -> Option<usize> {
    let typed = typed.to_lowercase();
    let choices: Vec<String> = choices.iter().map(|c| c.as_ref().to_lowercase()).collect();
    choices
        .iter()
        .position(|c| *c == typed)
        .or_else(|| choices.iter().position(|c| typed.split_whitespace().all(|word| c.contains(word))))
}

/// An entry of the choice kept under `key` as it is shown: words of the program in the
/// language of the user, names out of the drawing as they are.
fn shown_choice(key: &str, choice: &str) -> String {
    match key {
        "symbol" | "profile" => crate::t!(choice).into_owned(),
        _ => choice.to_string(),
    }
}

/// What the commands took last, by command and key: offered next time.
struct Remembered {
    /// Each with the drawing unit it was given in: 200 mm is no default for
    /// a drawing in metres.
    values: BTreeMap<(&'static str, &'static str), (Option<f64>, f64)>,
    texts: BTreeMap<(&'static str, &'static str), String>,
}

fn remembered() -> MutexGuard<'static, Remembered> {
    static LAST: Mutex<Remembered> = Mutex::new(Remembered {
        values: BTreeMap::new(),
        texts: BTreeMap::new(),
    });
    LAST.lock().unwrap_or_else(|e| e.into_inner())
}

/// A surface command running its steps.
pub struct SurfaceCommand {
    request: SurfaceRequest,
    steps: Vec<Step>,
    at: usize,
    /// An option chosen at the closing prompt, waiting for its value.
    asking: Option<Opt>,
    /// For a command that builds parts of a building, the drawing units to
    /// the metre.
    building: Option<f64>,
}

impl SurfaceCommand {
    /// The command `name` with its `steps`; objects already selected fill the first gathering
    /// step they fit, which is then passed.
    pub fn new(name: &'static str, steps: Vec<Step>, preselection: Vec<(Handle, EntityType)>) -> Self {
        let mut command = Self {
            request: SurfaceRequest {
                command: name,
                ..SurfaceRequest::default()
            },
            steps,
            at: 0,
            asking: None,
            building: None,
        };
        if let Some(Step::Objects { filter, slot, .. }) = command.steps.first().copied() {
            let keeps = filter.keeps();
            let (kept, preselection_kinds): (Vec<Handle>, Vec<bool>) = preselection
                .into_iter()
                .filter(|(_, e)| keeps(e))
                .map(|(h, e)| (h, matches!(e, EntityType::Spline(_))))
                .unzip();
            if !kept.is_empty() {
                command.request.objects[slot] = kept;
                command.at = 1;
                command.fit_steps_to_objects(&preselection_kinds);
            }
        }
        command
    }

    /// CVREBUILD of splines alone asks a curve's count and degree instead of
    /// a surface's; `kinds` says which of the gathered objects are splines.
    fn fit_steps_to_objects(&mut self, kinds: &[bool]) {
        if self.request.command != "CVREBUILD" {
            return;
        }
        let splines = !kinds.is_empty() && kinds.iter().all(|spline| *spline);
        let Some(mut steps) = super::steps("CVREBUILD") else {
            return;
        };
        if splines {
            steps.truncate(1);
            steps.extend(super::curve_rebuild_steps());
        }
        self.steps = steps;
    }

    /// A command that draws parts of a building, in a drawing of `metre`
    /// units to the metre: it shows its points as they are picked.
    pub fn building(mut self, metre: f64) -> Self {
        self.building = Some(metre);
        self
    }

    /// A value set before the first step (a mode the command was started with).
    pub fn with_value(mut self, key: &'static str, value: f64) -> Self {
        self.request.values.insert(key, value);
        self
    }

    /// Objects given to `slot` before the first step.
    pub fn with_objects(mut self, slot: usize, objects: Vec<Handle>) -> Self {
        self.request.objects[slot] = objects;
        self
    }

    /// Whether every step is passed: the request is ready as the command starts.
    pub fn ready(&self) -> bool {
        self.at >= self.steps.len()
    }

    /// The request, taken.
    pub fn take_request(&mut self) -> SurfaceRequest {
        std::mem::take(&mut self.request)
    }

    fn step(&self) -> Option<Step> {
        self.steps.get(self.at).copied()
    }

    /// What is asked for now: an option chosen at the closing prompt, or a step of its own.
    fn asked(&self) -> Option<Opt> {
        self.asking.or(match self.step() {
            Some(Step::Ask(opt)) => Some(opt),
            _ => None,
        })
    }

    /// What was asked for is given: back to the closing prompt, or on to the next step.
    fn answered(&mut self) -> CmdResult {
        match self.asking.take() {
            Some(_) => CmdResult::NeedPoint,
            None => self.advance(),
        }
    }

    fn advance(&mut self) -> CmdResult {
        self.at += 1;
        if self.at >= self.steps.len() {
            return CmdResult::Edit(DocumentEdit::Surfacing(Box::new(std::mem::take(&mut self.request))));
        }
        CmdResult::NeedPoint
    }

    /// Whether its points run from one to the next and may end at the first.
    fn closes(&self) -> bool {
        self.building.is_some()
            && self.request.points.len() > 2
            && matches!(
                self.step(),
                Some(Step::Points { prompt: "Specify the points of the path:" | "Specify the corners of the outline:" })
            )
    }

    /// Whether each of its points is the place of an object of its own.
    fn places(&self) -> bool {
        matches!(self.step(), Some(Step::Points { prompt: "Specify insertion points:" | "Specify internal points:" }))
    }

    fn set(&mut self, key: &'static str, value: f64) {
        remembered().values.insert((self.request.command, key), (self.building, value));
        self.request.values.insert(key, value);
    }

    fn set_text(&mut self, key: &'static str, text: String) {
        remembered().texts.insert((self.request.command, key), text.clone());
        self.request.texts.insert(key, text);
    }

    /// The text an option holds: given, else remembered, else a choice's first entry.
    fn current_text(&self, opt: &Opt) -> String {
        self.request.texts.get(opt.key).cloned().or_else(|| {
            remembered()
                .texts
                .get(&(self.request.command, opt.key))
                .cloned()
        }).or_else(|| match opt.kind {
            OptKind::Choice(choices) => choices().first().map(|c| c.to_string()),
            OptKind::TextOr(default) => Some(default.to_string()),
            _ => None,
        }).unwrap_or_default()
    }

    fn current(&self, key: &'static str, default: f64) -> f64 {
        self.request
            .values
            .get(key)
            .copied()
            .or_else(|| {
                let known = remembered().values.get(&(self.request.command, key)).copied();
                known.filter(|(unit, _)| *unit == self.building).map(|(_, value)| value)
            })
            .unwrap_or(default)
    }
}

/// The number typed for `key`: a mesh setting reads as its class says, any
/// other value as a length.
fn number(key: &str, text: &str) -> Option<f64> {
    match crate::modules::mesh::setting(key) {
        Some(var) => var.read(text.trim()),
        None => crate::entities::common::parse_typed_length(text.trim()).filter(|v| v.is_finite()),
    }
}

/// How a prompt shows the value `key` holds, by the same rule as [`number`].
fn number_text(key: &str, value: f64) -> String {
    match crate::modules::mesh::setting(key) {
        Some(var) => var.text(value),
        None => crate::entities::common::format_length(value),
    }
}

impl CadCommand for SurfaceCommand {
    fn name(&self) -> &'static str {
        self.request.command
    }

    fn prompt(&self) -> String {
        if let Some(opt) = self.asked() {
            let current = match opt.kind {
                OptKind::Number => number_text(opt.key, self.current(opt.key, 0.0)),
                OptKind::Text | OptKind::TextOr(_) => self.current_text(&opt),
                OptKind::Choice(_) => shown_choice(opt.key, &self.current_text(&opt)),
            };
            return format!("{} <{}>:", crate::t!(opt.prompt), current);
        }
        match self.step() {
            Some(
                Step::Objects { prompt, .. }
                | Step::Picks { prompt, .. }
                | Step::Point { prompt }
                | Step::Points { prompt }
                | Step::Accept { prompt, .. },
            ) => {
                crate::t!(prompt).into_owned()
            }
            Some(Step::Value { prompt, key, default }) => {
                let current = self.current(key, default);
                let shown = if key == "crease" && current < 0.0 {
                    crate::t!("Always").into_owned()
                } else if matches!(
                    key,
                    "start" | "angle" | "level" | "crease" | "u_count" | "v_count" | "u_degree" | "v_degree" | "cv_count" | "degree" | "slope" | "floors"
                        | "x_count" | "y_count" | "rotation" | "scale"
                ) {
                    // Counts and angles, not lengths.
                    format!("{current}")
                } else {
                    number_text(key, current)
                };
                format!("{} <{}>:", crate::t!(prompt), shown)
            }
            // Asked above.
            Some(Step::Ask(_)) | None => String::new(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match (self.asking, self.step()) {
            (None, Some(Step::Accept { options, .. })) => {
                options.iter().map(|o| CmdOption::new(o.label, o.keyword)).collect()
            }
            (None, Some(Step::Points { .. })) if self.closes() => vec![CmdOption::new("Close", "C")],
            _ => Vec::new(),
        }
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<crate::scene::model::wire_model::WireModel> {
        self.building?;
        let chained = matches!(self.step(), Some(Step::Points { .. } | Step::Point { .. })) && !self.places();
        let mut points: Vec<[f64; 3]> = self.request.points.iter().map(|p| p.to_array()).collect();
        (chained && !points.is_empty()).then(|| {
            points.push(pt.to_array());
            let color = crate::scene::model::wire_model::WireModel::CYAN;
            crate::scene::model::wire_model::WireModel::solid_f64("building_preview".into(), points, color, false)
        })
    }

    fn input_kind(&self) -> InputKind {
        match (self.asked(), self.step()) {
            // The names and notes of parts have spaces in them.
            (Some(Opt { kind: OptKind::Text | OptKind::TextOr(_) | OptKind::Choice(_), .. }), _) if self.building.is_some() => InputKind::FreeText,
            (Some(_), _) | (None, Some(Step::Value { .. } | Step::Accept { .. })) => InputKind::SingleToken,
            _ => InputKind::Point,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        if let Some(opt) = self.asked() {
            match opt.kind {
                OptKind::Number => {
                    let value = number(opt.key, text)?;
                    self.set(opt.key, value);
                }
                OptKind::Text | OptKind::TextOr(_) => self.set_text(opt.key, text.to_string()),
                OptKind::Choice(choices) => {
                    let choices = choices();
                    let shown: Vec<String> = choices.iter().map(|choice| shown_choice(opt.key, choice)).collect();
                    if text == "?" {
                        return Some(CmdResult::ReportMessage(shown.join("\n")));
                    }
                    match choose(&shown, text).or_else(|| choose(&choices, text)) {
                        Some(k) => self.set_text(opt.key, choices[k].to_string()),
                        None => return Some(CmdResult::ReportError(crate::t!("No such entry; type ? to list them.").into_owned())),
                    }
                }
            }
            return Some(self.answered());
        }
        match self.step()? {
            // A crease value may be Always: sharp at every smoothness level.
            Step::Value { key: "crease", .. } if "ALWAYS".starts_with(&text.to_ascii_uppercase()) => {
                self.set("crease", -1.0);
                Some(self.advance())
            }
            Step::Value { key, .. } => match number(key, text) {
                Some(value) => {
                    self.set(key, value);
                    Some(self.advance())
                }
                None => Some(CmdResult::ReportError(crate::t!("Requires a number.").into_owned())),
            },
            Step::Accept { options, .. } => {
                let typed = text.to_ascii_uppercase();
                match options.iter().find(|o| o.keyword.starts_with(&typed) || typed.starts_with(o.keyword)) {
                    Some(opt) => {
                        self.asking = Some(*opt);
                        Some(CmdResult::NeedPoint)
                    }
                    None => Some(CmdResult::ReportError(crate::t!("Invalid option keyword.").into_owned())),
                }
            }
            Step::Points { .. } if self.closes() && "CLOSE".starts_with(&text.to_ascii_uppercase()) => {
                self.request.points.push(*self.request.points.first()?);
                Some(self.advance())
            }
            // Create Parcel from Objects' Xref: the objects come from
            // inside attached references, picked one by one.
            Step::Objects { slot: 0, .. } if matches!(self.request.command, "CREATEPARCELFROMOBJECTS" | "CREATEFEATURELINES" | "CREATEFEATURELINE") && matches!(text.to_ascii_uppercase().as_str(), "X" | "XREF") => {
                self.steps.insert(self.at + 1, Step::Picks { prompt: XREF_PROMPT, slot: 0, once: false });
                self.at += 1;
                Some(CmdResult::NeedPoint)
            }
            _ => None,
        }
    }

    fn on_point(&mut self, point: DVec3) -> CmdResult {
        match self.step() {
            Some(Step::Point { .. }) => {
                self.request.points.push(point);
                self.advance()
            }
            Some(Step::Points { .. }) => {
                self.request.points.push(point);
                CmdResult::NeedPoint
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        if let Some(opt) = self.asked() {
            match opt.kind {
                OptKind::Number => {
                    let value = self.current(opt.key, 0.0);
                    self.set(opt.key, value);
                }
                OptKind::Text | OptKind::TextOr(_) | OptKind::Choice(_) => {
                    let text = self.current_text(&opt);
                    self.set_text(opt.key, text);
                }
            }
            return self.answered();
        }
        // PLANESURF: Enter at its first corner selects the objects to make planar surfaces of.
        if self.request.command == "PLANESURF" && self.at == 0 && matches!(self.step(), Some(Step::Point { .. })) {
            self.steps = vec![Step::Objects { prompt: "Select objects:", filter: Filter::Curves, slot: 0 }];
            return CmdResult::NeedPoint;
        }
        match self.step() {
            // Enter with nothing selected ends the command.
            Some(Step::Objects { slot, filter, .. })
                if self.request.objects[slot].is_empty()
                    && !matches!(filter, Filter::TinSurfaces | Filter::CogoPoints | Filter::SurfacePoints | Filter::OptionalPaths | Filter::Gradings | Filter::OptionalAlignments | Filter::OptionalCorridors | Filter::OptionalSections) =>
            {
                CmdResult::Done
            }
            Some(Step::Points { .. }) if self.request.points.is_empty() => CmdResult::Done,
            Some(Step::Picks { slot, .. }) if self.request.picks[slot].is_empty() => {
                CmdResult::Measurement(crate::t!("Nothing picked.").into_owned())
            }
            Some(Step::Value { key, default, .. }) => {
                let value = self.current(key, default);
                self.set(key, value);
                self.advance()
            }
            Some(_) => self.advance(),
            None => CmdResult::NeedPoint,
        }
    }

    fn needs_entity_pick(&self) -> bool {
        self.asking.is_none() && matches!(self.step(), Some(Step::Picks { .. }))
    }

    fn on_entity_pick(&mut self, handle: Handle, point: DVec3) -> CmdResult {
        if let Some(Step::Picks { slot, once, prompt }) = self.step() {
            self.request.picks[slot].push((handle, point));
            if once {
                return self.advance();
            }
            // Measured: "1 found", then "1 found, 2 total".
            if prompt == XREF_PROMPT {
                let total = self.request.picks[slot].len();
                let line = if total == 1 { crate::tf!("{} found", 1).into_owned() } else { crate::tf!("{} found, {} total", 1, total).into_owned() };
                return CmdResult::ReportMessage(line);
            }
        }
        CmdResult::NeedPoint
    }

    fn on_undo_step(&mut self) -> Option<CmdResult> {
        if self.asking.take().is_some() {
            return Some(CmdResult::NeedPoint);
        }
        if let Some(Step::Picks { slot, .. }) = self.step() {
            if self.request.picks[slot].pop().is_some() {
                return Some(CmdResult::NeedPoint);
            }
        }
        if let Some(Step::Points { .. }) = self.step() {
            if self.request.points.pop().is_some() {
                return Some(CmdResult::NeedPoint);
            }
        }
        if self.at > 0 {
            self.at -= 1;
            if let Some(Step::Point { .. }) = self.step() {
                self.request.points.pop();
            }
            return Some(CmdResult::NeedPoint);
        }
        None
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn selection_entities(&self) -> Option<&dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn selection_entities_mut(&mut self) -> Option<&mut dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for SurfaceCommand {
    fn picks_rectangle_corner(&self) -> bool {
        self.request.command == "PLANESURF" && self.at == 1
    }
}

impl crate::command::SelectionGathering for SurfaceCommand {
    fn is_selection_gathering(&self) -> bool {
        self.asking.is_none() && matches!(self.step(), Some(Step::Objects { .. }))
    }
    fn on_selection_complete(&mut self, _handles: Vec<Handle>) -> CmdResult {
        CmdResult::NeedPoint
    }
}

impl crate::command::SelectionEntities for SurfaceCommand {
    fn needs_selection_entities(&self) -> bool {
        true
    }
    fn inject_selection_entities(&mut self, entities: Vec<SelectionEntity>) {
        if let Some(Step::Objects { filter, slot, .. }) = self.step() {
            let keeps = filter.keeps();
            let (kept, kinds): (Vec<Handle>, Vec<bool>) = entities
                .into_iter()
                .filter(|e| keeps(&e.entity))
                .map(|e| (e.handle, matches!(e.entity, EntityType::Spline(_))))
                .unzip();
            self.request.objects[slot] = kept;
            self.fit_steps_to_objects(&kinds);
        }
    }
}

/// Why a pick step asking `prompt` cannot use `entity`: what the command would
/// only say after its last prompt.
fn pick_refusal(prompt: &str, entity: &EntityType) -> Option<String> {
    use crate::modules::draw::inquiry::divide::points_along;
    let body = || matches!(entity, EntityType::Surface(_) | EntityType::Solid3D(_) | EntityType::Region(_) | EntityType::Body(_));
    let curve = || points_along(entity, 1).is_some();
    let open = || points_along(entity, 1).is_some_and(|(_, closed)| !closed);
    let (fits, reason) = match prompt {
        "Select first surface edge to blend:" | "Select second surface edge to blend:" | "Select surface edges to extend:" => {
            (body(), crate::t!("Select a 3D solid or surface edge."))
        }
        "Select first surface to fillet:"
        | "Select second surface to fillet:"
        | "Select surface to un-trim:"
        | "Select point on surface:"
        | "Select point on a NURBS surface:"
        | "Select face:"
        | "Select a surface or solid face to project onto:" => (body(), crate::t!("Select a surface or a 3D solid.")),
        "Select object to revolve:" | "Select first defining curve:" | "Select second defining curve:" | "Select object for path curve:" => {
            (curve(), crate::t!("The object is not a curve that can define a mesh."))
        }
        "Select object that defines the axis of revolution:" => (open(), crate::t!("The axis must be a line or an open polyline.")),
        "Select object for direction vector:" => (open(), crate::t!("The direction vector must be a line or an open polyline.")),
        "Select object 1 for surface edge:"
        | "Select object 2 for surface edge:"
        | "Select object 3 for surface edge:"
        | "Select object 4 for surface edge:" => (open(), crate::t!("Each edge must be an open curve.")),
        "Select the place in a wall:" => (arch_class(entity) == Some("AEC_WALL"), crate::t!("Select a wall.")),
        _ => return None,
    };
    (!fits).then(|| reason.into_owned())
}

impl crate::command::EntityPickOptions for SurfaceCommand {
    fn entity_pick_refusal(&self, document: &document::Document, handle: Handle) -> Option<String> {
        let Some(Step::Picks { prompt, .. }) = self.step() else {
            return None;
        };
        pick_refusal(prompt, document.get_entity(handle)?)
    }
    fn entity_pick_includes_fills(&self) -> bool {
        true
    }
    fn entity_pick_uses_surface_point(&self) -> bool {
        true
    }
    fn entity_pick_highlights_hover(&self) -> bool {
        true
    }
    fn entity_pick_part(&self) -> Option<crate::scene::sub_select::PartPick> {
        self.asking.is_none().then(|| self.step().and_then(Step::part)).flatten()
    }
    fn entity_picked_parts(&self) -> Vec<(Handle, DVec3, crate::scene::sub_select::PartPick)> {
        let mut parts = Vec::new();
        for step in &self.steps[..=self.at.min(self.steps.len().saturating_sub(1))] {
            if let (Step::Picks { slot, .. }, Some(part)) = (step, step.part()) {
                let picks = self.request.picks.get(*slot).map_or(&[][..], |picks| &picks[..]);
                parts.extend(picks.iter().map(|&(handle, point)| (handle, point, part)));
            }
        }
        parts
    }
}

impl crate::command::SelectionOptions for SurfaceCommand {
    fn selection_forces_add(&self) -> bool {
        self.is_selection_gathering()
    }
    fn selection_entity_filter(&self) -> Option<fn(&EntityType) -> bool> {
        match self.step() {
            Some(Step::Objects { filter, .. }) => Some(filter.keeps()),
            _ => None,
        }
    }
}
