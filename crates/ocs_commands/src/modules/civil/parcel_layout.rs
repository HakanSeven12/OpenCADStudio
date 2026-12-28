//! The command line of the Create Parcels pallet: "Select from the layout
//! tools or [eXit]:" and the drawing tools the pallet starts (measured
//! prompts). A drawn lot line is handed back to the application, which
//! adds it and starts the tool again for the next one.

use super::typed::{degrees, length};
use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::modules::draw::draw::centerline::is_typed_point;
use glam::DVec3;

/// A lot line drawn by a tool: `<tool> <closed 0|1> x y bulge …`.
pub const LAYOUT_ADD: &str = "_PARCELLAYOUT_ADD";
/// The tools' command ended: the pallet closes.
pub const LAYOUT_END: &str = "_PARCELLAYOUT_END";
/// A pallet button: `<tool>`.
pub const LAYOUT_TOOL: &str = "_PARCELLAYOUT_TOOL";
/// A pick of a sub-entity or parcel tool: `<tool> <handle hex> <x> <y>`
/// (handle 0 when nothing lay under the pick).
pub const LAYOUT_PICK: &str = "_PARCELLAYOUT_PICK";
/// Parcel Union's parcels were picked (Enter): the union is made.
pub const LAYOUT_JOIN: &str = "_PARCELLAYOUT_JOIN";
/// A slide or swing line asked for: `<tool> <parcel hex> <x> <y> <line hex>
/// <start x> <start y> <end x> <end y> A <degrees> | S <x> <y> | P <x> <y>`.
pub const LAYOUT_SOLVE: &str = "_PARCELLAYOUT_SOLVE";
/// Accept result answered: `Y` or `N`.
pub const LAYOUT_ACCEPT: &str = "_PARCELLAYOUT_ACCEPT";
/// A free form line: `<x> <y> P` (square to the boundary), `A <radians>`
/// or `T <x> <y>` (toward a point).
pub const LAYOUT_FREE: &str = "_PARCELLAYOUT_FREE";
/// A PI tool's point: `<tool> <lot line hex> <x> <y> [distance]`.
pub const LAYOUT_PI: &str = "_PARCELLAYOUT_PI";

/// The drawing tools this command runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// "Select from the layout tools or [eXit]:".
    Idle,
    FixedLine,
    Curve3,
    Curve2R,
    Tangents,
    /// "Select subentity to remove:" (Delete Sub-entity).
    DeleteSub,
    /// "Select subentity:" (Pick Sub-entity).
    PickSub,
    /// "Select the destination parcel:" (Parcel Union).
    Union,
    /// "Select Parcels and press Enter:" (Parcel Union, after the
    /// destination).
    UnionJoin,
    /// "Select Parcel:" (Dissolve Parcel Union).
    Dissolve,
    SlideCreate,
    SlideEdit,
    SwingCreate,
    SwingEdit,
    FreeForm,
    InsertPi,
    DeletePi,
    BreakPi,
}

/// Where a slide, swing, free form or PI tool stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// "Select parcel to be subdivided or [Pick]:".
    Parcel,
    /// "Pick a point within the parcel to be subdivided or [Select]:".
    PickInside,
    /// "Select attached lot line to adjust:".
    AttachedLine,
    /// "Select a parcel to adjust:".
    AdjustParcel,
    FrontStart,
    FrontEnd,
    /// "Specify angle or [Bearing/aZimuth]:".
    Angle,
    /// "Specify swing point:".
    Swing,
    /// "Adjust parcel layout parameters or [Angle/eXit] <eXit>:".
    NoSolution,
    /// "Accept result? [Yes/No] <Yes>:".
    Accept,
    /// "Select attachment point:".
    Attach,
    /// "Specify lot line direction ( ENTER for perpendicular ) or
    /// [Bearing/aZimuth]:".
    Direction,
    /// "Select lot line:".
    LotLine,
    /// "Pick point near PI to insert/delete/split:".
    PiPoint,
    /// "Enter distance by which to split PI:".
    SplitDistance,
    /// "Specify quadrant (1-4) or [aZimuth/Angle]:" (the Bearing option of
    /// the angle or direction prompt).
    Quadrant,
    /// "Specify bearing at start point or [aZimuth/Angle]:".
    Bearing,
    /// "Specify azimuth or [Bearing/Angle]:".
    Azimuth,
}

/// What a slide, swing, free form or PI tool has taken so far.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Picks {
    /// The parcel's pick (its record, or 0 with the point inside it).
    pub parcel: Option<(u64, DVec3)>,
    /// The attached lot line to adjust, or the lot line a PI tool works on.
    pub line: u64,
    pub start: Option<DVec3>,
    pub end: Option<DVec3>,
    /// The free form line's attachment point, or the PI to split.
    pub at: Option<DVec3>,
    /// Where the pointer was when the frontage's end was given (it shows
    /// which way round the boundary the frontage runs).
    pub toward: Option<DVec3>,
}

impl Tool {
    pub fn from_keyword(k: &str) -> Option<Tool> {
        Some(match k {
            "FIXEDLINE" => Tool::FixedLine,
            "CURVE3" => Tool::Curve3,
            "CURVE2R" => Tool::Curve2R,
            "TANGENTS" => Tool::Tangents,
            "DELETESUB" => Tool::DeleteSub,
            "PICKSUB" => Tool::PickSub,
            "UNION" => Tool::Union,
            "UNIONJOIN" => Tool::UnionJoin,
            "DISSOLVE" => Tool::Dissolve,
            "SLIDECREATE" => Tool::SlideCreate,
            "SLIDEEDIT" => Tool::SlideEdit,
            "SWINGCREATE" => Tool::SwingCreate,
            "SWINGEDIT" => Tool::SwingEdit,
            "FREEFORM" => Tool::FreeForm,
            "INSERTPI" => Tool::InsertPi,
            "DELETEPI" => Tool::DeletePi,
            "BREAKPI" => Tool::BreakPi,
            _ => return None,
        })
    }

    /// A tool that picks lot line pieces or parcels rather than points.
    pub fn picks(self) -> bool {
        matches!(self, Tool::DeleteSub | Tool::PickSub | Tool::Union | Tool::UnionJoin | Tool::Dissolve)
    }

    /// A tool that edits what is there rather than drawing a new lot line
    /// (Create Parcels - Layout is not asked first).
    pub fn edits(self) -> bool {
        self.picks() || matches!(self, Tool::SlideEdit | Tool::SwingEdit | Tool::InsertPi | Tool::DeletePi | Tool::BreakPi)
    }

    /// The step the tool starts at.
    pub fn first_step(self) -> Step {
        match self {
            Tool::SlideEdit | Tool::SwingEdit => Step::AttachedLine,
            Tool::FreeForm => Step::Attach,
            Tool::InsertPi | Tool::DeletePi | Tool::BreakPi => Step::LotLine,
            _ => Step::Parcel,
        }
    }

    fn slide(self) -> bool {
        matches!(self, Tool::SlideCreate | Tool::SlideEdit)
    }

    pub fn keyword(self) -> &'static str {
        match self {
            Tool::Idle => "IDLE",
            Tool::FixedLine => "FIXEDLINE",
            Tool::Curve3 => "CURVE3",
            Tool::Curve2R => "CURVE2R",
            Tool::Tangents => "TANGENTS",
            Tool::DeleteSub => "DELETESUB",
            Tool::PickSub => "PICKSUB",
            Tool::Union => "UNION",
            Tool::UnionJoin => "UNIONJOIN",
            Tool::Dissolve => "DISSOLVE",
            Tool::SlideCreate => "SLIDECREATE",
            Tool::SlideEdit => "SLIDEEDIT",
            Tool::SwingCreate => "SWINGCREATE",
            Tool::SwingEdit => "SWINGEDIT",
            Tool::FreeForm => "FREEFORM",
            Tool::InsertPi => "INSERTPI",
            Tool::DeletePi => "DELETEPI",
            Tool::BreakPi => "BREAKPI",
        }
    }
}

/// Where Two points and radius stands after its start point.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Radius {
    /// "Specify radius or [Degree of curvature] <r>:".
    Asking,
    /// A first point was given: the radius is the distance to the second.
    SecondPoint(DVec3),
    /// "Specify degree of curvature:".
    Degree,
    /// "Specify curve direction [Clockwise/cOunterclockwise] <Clockwise>:".
    Direction(f64),
    /// "Specify end point:".
    End(f64, bool),
}

pub struct ParcelLayoutCommand {
    tool: Tool,
    points: Vec<DVec3>,
    radius: Radius,
    /// The radius Two points and radius offered last (drawing units).
    last_radius: f64,
    step: Step,
    picks: Picks,
    /// The bearing's quadrant (1 NE, 2 SE, 3 SW, 4 NW).
    quadrant: u8,
    /// The solved lines Accept result shows.
    preview: Vec<[DVec3; 2]>,
    /// The measures it shows with them.
    marks: Vec<LayoutMark>,
    /// World units per screen pixel, for the marks' fixed size.
    world_per_pixel: f64,
    /// Hidden while the solution shows (the parcel solved and its label).
    hidden: Vec<document::Handle>,
    /// The pointer's last place in the drawing.
    pointer: Option<DVec3>,
}

/// A measure the solution preview shows (measured: the frontage's ends,
/// each parcel's width at the frontage offset and the minimum frontage, the
/// width that binds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LayoutMark {
    /// A measure line.
    Line(DVec3, DVec3),
    /// A measure line that ends at an arrowhead.
    Shaft(DVec3, DVec3),
    /// An arrowhead, its tip at the point, pointing along the
    /// direction.
    Arrow(DVec3, DVec3),
    /// The mark behind the arrowhead that ends a parcel's width.
    Check(DVec3, DVec3),
    /// The frontage's start.
    Start(DVec3),
    /// The frontage's end, pointing along the direction.
    End(DVec3, DVec3),
    /// A stretch of the frontage offset line (measured: the line at the
    /// frontage offset runs the whole frontage, from where the boundary
    /// behind the start leaves the first leg's line).
    Guide(DVec3, DVec3),
}

impl ParcelLayoutCommand {
    pub fn new(tool: Tool, last_radius: f64) -> Self {
        ParcelLayoutCommand { tool, points: Vec::new(), radius: Radius::Asking, last_radius, step: tool.first_step(), picks: Picks::default(), quadrant: 1, preview: Vec::new(), marks: Vec::new(), world_per_pixel: 0.0, hidden: Vec::new(), pointer: None }
    }

    /// The tool at `step` with what it has taken (the application hands a
    /// tool back after a pick it checked or a line it solved).
    pub fn at(tool: Tool, step: Step, picks: Picks, last_radius: f64) -> Self {
        ParcelLayoutCommand { step, picks, ..Self::new(tool, last_radius) }
    }

    /// The lines Accept result shows while it asks.
    pub fn with_preview(mut self, lines: Vec<[DVec3; 2]>, marks: Vec<LayoutMark>, hidden: Vec<document::Handle>) -> Self {
        self.preview = lines;
        self.marks = marks;
        self.hidden = hidden;
        self
    }

    /// A step of the slide, swing, free form and PI tools.
    fn stepped(&self) -> bool {
        matches!(self.tool, Tool::SlideCreate | Tool::SlideEdit | Tool::SwingCreate | Tool::SwingEdit | Tool::FreeForm | Tool::InsertPi | Tool::DeletePi | Tool::BreakPi)
    }

    fn solve(&self, how: String) -> CmdResult {
        let p = &self.picks;
        let (parcel, at) = p.parcel.unwrap_or((0, DVec3::ZERO));
        let (a, b) = (p.start.unwrap_or_default(), p.end.unwrap_or_default());
        let t = p.toward.unwrap_or(DVec3::NAN);
        CmdResult::Dispatch(format!("{LAYOUT_SOLVE} {} {parcel:X} {} {} {:X} {} {} {} {} {} {} {how}", self.tool.keyword(), at.x, at.y, p.line, a.x, a.y, b.x, b.y, t.x, t.y))
    }

    fn step_prompt(&self) -> String {
        match self.step {
            Step::Parcel => crate::t!("Select parcel to be subdivided or [Pick]:").into_owned(),
            Step::PickInside => crate::t!("Pick a point within the parcel to be subdivided or [Select]:").into_owned(),
            Step::AttachedLine => crate::t!("Select attached lot line to adjust:").into_owned(),
            Step::AdjustParcel => crate::t!("Select a parcel to adjust:").into_owned(),
            Step::FrontStart => crate::t!("Select start point on frontage:").into_owned(),
            Step::FrontEnd => crate::t!("Select end point on frontage:").into_owned(),
            Step::Angle => crate::t!("Specify angle or [Bearing/aZimuth]:").into_owned(),
            Step::Swing => crate::t!("Specify swing point:").into_owned(),
            Step::NoSolution => crate::t!("Adjust parcel layout parameters or [Angle/eXit] <eXit>:").into_owned(),
            Step::Accept => crate::t!("Accept result? [Yes/No] <Yes>:").into_owned(),
            Step::Attach => crate::t!("Select attachment point:").into_owned(),
            Step::Direction => crate::t!("Specify lot line direction ( ENTER for perpendicular ) or [Bearing/aZimuth]:").into_owned(),
            Step::LotLine => crate::t!("Select lot line:").into_owned(),
            Step::PiPoint => match self.tool {
                Tool::InsertPi => crate::t!("Pick point near PI to insert:").into_owned(),
                Tool::DeletePi => crate::t!("Pick point near PI to delete:").into_owned(),
                _ => crate::t!("Pick point near PI to split:").into_owned(),
            },
            Step::SplitDistance => crate::t!("Enter distance by which to split PI:").into_owned(),
            Step::Quadrant => format!("{}\n{}", crate::t!("Quadrants - NE = 1, SE = 2, SW = 3, NW = 4"), crate::t!("Specify quadrant (1-4) or [aZimuth/Angle]:")),
            Step::Bearing => crate::t!("Specify bearing at start point or [aZimuth/Angle]:").into_owned(),
            Step::Azimuth => crate::t!("Specify azimuth or [Bearing/Angle]:").into_owned(),
        }
    }

    /// The prompt the Angle option goes back to.
    fn angle_step(&self) -> Step {
        if self.tool == Tool::FreeForm { Step::Direction } else { Step::Angle }
    }

    /// A direction given as a bearing or azimuth (degrees clockwise from
    /// north): the slide line's or free form line's direction, measured
    /// counterclockwise from east.
    fn absolute(&self, azimuth: f64) -> CmdResult {
        let angle = (90.0 - azimuth).to_radians();
        if self.tool == Tool::FreeForm {
            let at = self.picks.at.unwrap_or_default();
            CmdResult::Dispatch(format!("{LAYOUT_FREE} {} {} A {angle}", at.x, at.y))
        } else {
            self.solve(format!("D {angle}"))
        }
    }

    fn step_options(&self) -> Vec<CmdOption> {
        let o = |label: &str, key: &str| CmdOption::new(label, key);
        match self.step {
            Step::Parcel => vec![o("Pick", "P")],
            Step::PickInside => vec![o("Select", "S")],
            Step::NoSolution => vec![o("Angle", "A"), o("eXit", "X")],
            Step::Angle | Step::Direction => vec![o("Bearing", "B"), o("aZimuth", "Z")],
            Step::Quadrant | Step::Bearing => vec![o("aZimuth", "Z"), o("Angle", "A")],
            Step::Azimuth => vec![o("Bearing", "B"), o("Angle", "A")],
            Step::Accept => vec![o("Yes", "Y"), o("No", "N")],
            _ => Vec::new(),
        }
    }

    /// The step after the frontage: the slide line's angle or the swing
    /// point.
    fn after_frontage(&self) -> Step {
        if self.tool.slide() { Step::Angle } else { Step::Swing }
    }

    /// Typed text at a step of the slide, swing, free form and PI tools.
    fn step_text(&mut self, typed: &str, number: Option<f64>, coordinate: bool) -> Option<CmdResult> {
        let invalid_selection = |what: &str| Some(CmdResult::ReportError(format!("{}\n{}", crate::t!("*Invalid selection*"), what)));
        let point_required = || Some(CmdResult::ReportError(crate::t!("Point or option keyword required.").into_owned()));
        match self.step {
            Step::Parcel => match typed {
                "P" | "PICK" => {
                    self.step = Step::PickInside;
                    Some(CmdResult::NeedPoint)
                }
                _ if coordinate => None,
                _ => invalid_selection(&crate::t!("Expects a point or [Last/Pick]:")),
            },
            Step::PickInside => match typed {
                "S" | "SELECT" => {
                    self.step = Step::Parcel;
                    Some(CmdResult::NeedPoint)
                }
                _ if coordinate => None,
                _ => point_required(),
            },
            Step::AttachedLine | Step::LotLine if !coordinate => invalid_selection(&crate::t!("Expects a point or Last/FIlter")),
            Step::Angle | Step::Direction | Step::Quadrant | Step::Bearing | Step::Azimuth if matches!(typed, "B" | "BEARING") && self.step != Step::Bearing && self.step != Step::Quadrant => {
                self.step = Step::Quadrant;
                Some(CmdResult::NeedPoint)
            }
            Step::Angle | Step::Direction | Step::Quadrant | Step::Bearing if matches!(typed, "Z" | "AZIMUTH") => {
                self.step = Step::Azimuth;
                Some(CmdResult::NeedPoint)
            }
            Step::Quadrant | Step::Bearing | Step::Azimuth if matches!(typed, "A" | "ANGLE") => {
                self.step = self.angle_step();
                Some(CmdResult::NeedPoint)
            }
            Step::Quadrant => match typed.parse::<u8>() {
                Ok(q @ 1..=4) => {
                    self.quadrant = q;
                    self.step = Step::Bearing;
                    Some(CmdResult::NeedPoint)
                }
                _ => Some(CmdResult::ReportError(crate::t!("Invalid quadrant. Please try again").into_owned())),
            },
            Step::Bearing => match number.filter(|b| !coordinate && (0.0..=90.0).contains(b)) {
                Some(b) => {
                    let azimuth = match self.quadrant {
                        1 => b,
                        2 => 180.0 - b,
                        3 => 180.0 + b,
                        _ => 360.0 - b,
                    };
                    Some(self.absolute(azimuth))
                }
                None => Some(CmdResult::ReportError(crate::t!("Invalid input").into_owned())),
            },
            Step::Azimuth => match number.filter(|_| !coordinate) {
                Some(z) => Some(self.absolute(z)),
                None => Some(CmdResult::ReportError(crate::t!("Invalid input").into_owned())),
            },
            Step::Angle => match number {
                Some(deg) if !coordinate => Some(self.solve(format!("A {deg}"))),
                _ if coordinate => None,
                _ => Some(CmdResult::ReportError(crate::t!("Invalid input").into_owned())),
            },
            Step::NoSolution => match typed {
                "A" | "ANGLE" => {
                    self.step = self.after_frontage();
                    Some(CmdResult::NeedPoint)
                }
                "X" | "EXIT" => {
                    self.step = self.tool.first_step();
                    self.picks = Picks::default();
                    Some(CmdResult::NeedPoint)
                }
                _ => Some(CmdResult::ReportError(format!("{}\n{}", crate::t!("Invalid option keyword."), crate::t!("No solution found.")))),
            },
            Step::Accept => match typed {
                "Y" | "YES" => Some(CmdResult::Dispatch(format!("{LAYOUT_ACCEPT} Y"))),
                // Measured: No asks for the angle (or swing point) again.
                "N" | "NO" => {
                    self.step = self.after_frontage();
                    Some(CmdResult::Dispatch(format!("{LAYOUT_ACCEPT} N")))
                }
                _ => Some(CmdResult::ReportError(crate::t!("Invalid option keyword.").into_owned())),
            },
            Step::Direction => match number {
                Some(deg) if !coordinate => {
                    let at = self.picks.at.unwrap_or_default();
                    Some(CmdResult::Dispatch(format!("{LAYOUT_FREE} {} {} A {}", at.x, at.y, deg.to_radians())))
                }
                _ if coordinate => None,
                _ => Some(CmdResult::ReportError(crate::t!("Invalid input").into_owned())),
            },
            Step::SplitDistance => match number.filter(|d| *d > 0.0 && !coordinate) {
                Some(d) => {
                    let at = self.picks.at.unwrap_or_default();
                    Some(CmdResult::Dispatch(format!("{LAYOUT_PI} BREAKPI {:X} {} {} {d}", self.picks.line, at.x, at.y)))
                }
                None if coordinate => None,
                None => Some(CmdResult::ReportError(crate::t!("Invalid input").into_owned())),
            },
            _ if coordinate => None,
            _ => point_required(),
        }
    }

    /// A point at a step of the slide, swing, free form and PI tools.
    fn step_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            Step::PickInside => {
                self.picks.parcel = Some((0, pt));
                self.step = Step::FrontStart;
            }
            Step::AdjustParcel => {
                self.picks.parcel = Some((0, pt));
                self.step = Step::FrontStart;
            }
            Step::FrontStart => {
                self.picks.start = Some(pt);
                self.step = Step::FrontEnd;
            }
            // The application checks the frontage's length (measured:
            // "The distance selected is less than the minimum frontage of
            // 100.000m." and the start point asked again) before the
            // angle or swing point.
            Step::FrontEnd => {
                self.picks.end = Some(pt);
                self.picks.toward = self.pointer;
                return self.solve("F".into());
            }
            // A point gives the angle of the line toward it from the
            // frontage's start.
            Step::Angle => return self.solve(format!("P {} {}", pt.x, pt.y)),
            Step::Swing => return self.solve(format!("S {} {}", pt.x, pt.y)),
            Step::Attach => {
                self.picks.at = Some(pt);
                self.step = Step::Direction;
            }
            Step::Direction => {
                let at = self.picks.at.unwrap_or_default();
                return CmdResult::Dispatch(format!("{LAYOUT_FREE} {} {} T {} {}", at.x, at.y, pt.x, pt.y));
            }
            Step::PiPoint if self.tool == Tool::BreakPi => {
                self.picks.at = Some(pt);
                self.step = Step::SplitDistance;
            }
            Step::PiPoint => return CmdResult::Dispatch(format!("{LAYOUT_PI} {} {:X} {} {}", self.tool.keyword(), self.picks.line, pt.x, pt.y)),
            _ => {}
        }
        CmdResult::NeedPoint
    }

    fn add(&self, points: &[(DVec3, f64)], closed: bool) -> CmdResult {
        let mut s = format!("{LAYOUT_ADD} {} {}", self.tool.keyword(), u8::from(closed));
        for (p, b) in points {
            s.push_str(&format!(" {} {} {}", p.x, p.y, b));
        }
        if self.tool == Tool::Curve2R {
            s.push_str(&format!(" r {}", self.last_radius));
        }
        CmdResult::Dispatch(s)
    }

    fn idle(&mut self) -> CmdResult {
        self.tool = Tool::Idle;
        self.points.clear();
        CmdResult::Dispatch(format!("{LAYOUT_TOOL} IDLE"))
    }

    fn radius_text(&self) -> String {
        format!("{:.3}m", self.last_radius)
    }

    /// The degree of curvature of the last radius, as the prompt offers it.
    fn degree_text(&self) -> String {
        let d = if self.last_radius > 0.0 { unit_arc() * 180.0 / (std::f64::consts::PI * self.last_radius) } else { 0.0 };
        format!("{d:.4}")
    }
}

/// The unit arc of the degree of curvature: 100 feet, in drawing units.
fn unit_arc() -> f64 {
    length("100ft").unwrap_or(100.0)
}

/// The bulge of the arc through `a`, `b` (on it) and `c`; `None` when the
/// three are in line.
pub fn three_point_bulge(a: DVec3, b: DVec3, c: DVec3) -> Option<f64> {
    let (ab, ac) = (b - a, c - a);
    let cross = ab.x * ac.y - ab.y * ac.x;
    if cross.abs() < 1e-12 * ab.length() * ac.length() {
        return None;
    }
    // The angle at b subtends the arc not containing b; the arc through b
    // sweeps 2·(π − angle at b), counterclockwise when b is to the right.
    let (ba, bc) = (a - b, c - b);
    let at_b = (ba.x * bc.y - ba.y * bc.x).atan2(ba.x * bc.x + ba.y * bc.y).abs();
    let sweep = 2.0 * (std::f64::consts::PI - at_b);
    let sign = if cross > 0.0 { 1.0 } else { -1.0 };
    Some(sign * (sweep / 4.0).tan())
}

/// The bulge of the minor arc of radius `r` from `a` to `b`, clockwise or
/// not; `None` when the chord is longer than the diameter.
pub fn radius_bulge(a: DVec3, b: DVec3, r: f64, clockwise: bool) -> Option<f64> {
    let half = (b - a).truncate().length() / 2.0;
    if half <= 0.0 || r < half - 1e-9 {
        return None;
    }
    let sweep = 2.0 * (half / r).min(1.0).asin();
    let bulge = (sweep / 4.0).tan();
    Some(if clockwise { -bulge } else { bulge })
}

impl crate::command::PointerPath for ParcelLayoutCommand {
    fn set_world_per_pixel(&mut self, world_per_pixel: f64) {
        self.world_per_pixel = world_per_pixel;
    }
}

impl crate::command::PreviewExtras for ParcelLayoutCommand {
    /// Measured: the parcel solved shows without its label while Accept
    /// result asks.
    fn preview_hidden_handles(&self) -> &[document::Handle] {
        if self.step == Step::Accept { &self.hidden } else { &[] }
    }

    /// The solved lines and their measures while Accept result asks
    /// (sizes in screen pixels, measured).
    fn persistent_preview_wires(&self) -> Vec<crate::scene::model::wire_model::WireModel> {
        use crate::scene::model::wire_model::WireModel;
        if self.step != Step::Accept || self.preview.is_empty() {
            return Vec::new();
        }
        let gap = [f64::NAN; 3];
        let pt = |v: DVec3| [v.x, v.y, v.z];
        let wire = |name: &str, runs: Vec<Vec<DVec3>>, rgb: [f32; 3], width: f32| {
            let mut points = Vec::new();
            for run in runs {
                if !points.is_empty() {
                    points.push(gap);
                }
                points.extend(run.into_iter().map(pt));
            }
            let mut w = WireModel::solid_f64(name.into(), points, [rgb[0], rgb[1], rgb[2], 1.0], false);
            w.set_fixed_screen_width(width);
            w
        };
        // OpenCAD's own look: the marks keep the measured places, not the
        // reference colours or shapes.
        const SOLUTION: [f32; 3] = [1.0, 0.55, 0.1];
        const MEASURE: [f32; 3] = [0.15, 0.8, 0.85];
        const CHECK: [f32; 3] = [0.95, 0.35, 0.85];
        const FRONTAGE: [f32; 3] = [0.9, 0.95, 1.0];
        const GUIDE: [f32; 3] = [0.55, 0.6, 0.68];
        let mut wires = vec![wire("parcel_layout_solution", self.preview.iter().map(|l| l.to_vec()).collect(), SOLUTION, 3.0)];
        // Without a view scale, a hundredth of the solution's extent.
        let px = if self.world_per_pixel > 0.0 {
            self.world_per_pixel
        } else {
            self.preview.iter().map(|[a, b]| a.distance(*b)).fold(0.0, f64::max) / 1000.0
        };
        let (mut lines, mut heads, mut checks, mut ends, mut guides) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        // A chevron 10 px long and 12 px wide.
        let head = |tip: DVec3, d: DVec3| {
            let d = d.normalize_or_zero();
            let n = DVec3::new(-d.y, d.x, 0.0);
            let base = tip - d * 10.0 * px;
            vec![base + n * 6.0 * px, tip, base - n * 6.0 * px]
        };
        for m in &self.marks {
            match *m {
                LayoutMark::Line(a, b) => lines.push(vec![a, b]),
                LayoutMark::Shaft(a, b) => lines.push(vec![a, b]),
                LayoutMark::Arrow(tip, d) => heads.push(head(tip, d)),
                LayoutMark::Check(tip, d) => {
                    // A tick across the line, a little behind the tip.
                    let d = d.normalize_or_zero();
                    let n = DVec3::new(-d.y, d.x, 0.0);
                    let at = tip - d * 14.0 * px;
                    checks.push(vec![at + n * 7.0 * px, at - n * 7.0 * px]);
                }
                LayoutMark::Start(c) => {
                    // A diamond on the frontage's start.
                    let r = 7.0 * px;
                    ends.push(vec![c + DVec3::X * r, c + DVec3::Y * r, c - DVec3::X * r, c - DVec3::Y * r, c + DVec3::X * r]);
                }
                LayoutMark::Guide(a, b) => {
                    // Dots 2 px long every 8 px, OpenCAD's own.
                    let len = a.distance(b);
                    let step = 8.0 * px;
                    if len > 1e-12 && step > 0.0 {
                        let d = (b - a) / len;
                        let mut t = 0.0;
                        while t < len {
                            guides.push(vec![a + d * t, a + d * (t + 2.0 * px).min(len)]);
                            t += step;
                        }
                    }
                }
                LayoutMark::End(tip, d) => {
                    // A closed triangle on the frontage's end.
                    let d = d.normalize_or_zero();
                    let n = DVec3::new(-d.y, d.x, 0.0);
                    let back = tip - d * 12.0 * px;
                    ends.push(vec![tip, back + n * 6.0 * px, back - n * 6.0 * px, tip]);
                }
            }
        }
        wires.push(wire("parcel_layout_guide", guides, GUIDE, 2.0));
        wires.push(wire("parcel_layout_measures", lines, MEASURE, 2.0));
        wires.push(wire("parcel_layout_heads", heads, MEASURE, 2.0));
        wires.push(wire("parcel_layout_checks", checks, CHECK, 2.5));
        wires.push(wire("parcel_layout_frontage", ends, FRONTAGE, 2.0));
        wires
    }
}

impl CadCommand for ParcelLayoutCommand {
    fn name(&self) -> &'static str {
        "CREATEPARCELBYLAYOUT"
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<crate::scene::model::wire_model::WireModel> {
        self.pointer = Some(pt);
        None
    }

    fn preview_extras(&self) -> Option<&dyn crate::command::PreviewExtras> {
        Some(self)
    }

    fn preview_extras_mut(&mut self) -> Option<&mut dyn crate::command::PreviewExtras> {
        Some(self)
    }

    fn pointer_path(&self) -> Option<&dyn crate::command::PointerPath> {
        Some(self)
    }

    fn pointer_path_mut(&mut self) -> Option<&mut dyn crate::command::PointerPath> {
        Some(self)
    }

    fn prompt(&self) -> String {
        let n = self.points.len();
        if self.stepped() {
            return self.step_prompt();
        }
        match self.tool {
            Tool::Idle => crate::t!("Select from the layout tools or [eXit]:").into_owned(),
            Tool::DeleteSub => crate::t!("Select subentity to remove:").into_owned(),
            Tool::PickSub => crate::t!("Select subentity:").into_owned(),
            Tool::Union => crate::t!("Select the destination parcel:").into_owned(),
            Tool::UnionJoin => crate::t!("Select Parcels and press Enter:").into_owned(),
            Tool::Dissolve => crate::t!("Select Parcel:").into_owned(),
            _ if n == 0 => crate::t!("Specify start point:").into_owned(),
            Tool::FixedLine | Tool::Tangents => crate::t!("Specify next point:").into_owned(),
            Tool::Curve3 if n == 1 => crate::t!("Specify second point:").into_owned(),
            Tool::Curve3 => crate::t!("Specify end point:").into_owned(),
            Tool::Curve2R => match self.radius {
                Radius::Asking => crate::tf!("Specify radius or [Degree of curvature] <{}>:", self.radius_text()).into_owned(),
                Radius::SecondPoint(_) => crate::tf!("Specify second point or [Degree of curvature] <{}>:", self.radius_text()).into_owned(),
                Radius::Degree => crate::tf!("Specify degree of curvature or [Radius] <{} (d)>:", self.degree_text()).into_owned(),
                Radius::Direction(_) => crate::t!("Specify curve direction [Clockwise/cOunterclockwise] <Clockwise>:").into_owned(),
                Radius::End(..) => crate::t!("Specify end point:").into_owned(),
            },
            _ => self.step_prompt(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        let o = |label: &str, key: &str| CmdOption::new(label, key);
        if self.stepped() {
            return self.step_options();
        }
        match (self.tool, self.radius) {
            (Tool::Idle, _) => vec![o("eXit", "X")],
            (Tool::Curve2R, Radius::Asking | Radius::SecondPoint(_)) if !self.points.is_empty() => vec![o("Degree of curvature", "D")],
            (Tool::Curve2R, Radius::Direction(_)) => vec![o("Clockwise", "C"), o("cOunterclockwise", "O")],
            (Tool::Curve2R, Radius::Degree) => vec![o("Radius", "R")],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn needs_entity_pick(&self) -> bool {
        self.tool.picks() || (self.stepped() && matches!(self.step, Step::Parcel | Step::AttachedLine | Step::LotLine))
    }

    /// The pick goes to the application, which finds the lot line piece or
    /// parcel under it.
    fn on_entity_pick(&mut self, handle: document::Handle, pt: DVec3) -> CmdResult {
        if self.stepped() && self.step == Step::Parcel {
            self.picks.parcel = Some((handle.value(), pt));
            self.step = Step::FrontStart;
            return CmdResult::NeedPoint;
        }
        CmdResult::Dispatch(format!("{LAYOUT_PICK} {} {:X} {} {}", self.tool.keyword(), handle.value(), pt.x, pt.y))
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let typed = text.trim().to_ascii_uppercase();
        if typed.is_empty() {
            return None;
        }
        let coordinate = is_typed_point(&typed);
        if self.stepped() {
            let number = super::typed::factor(&typed);
            return self.step_text(&typed, number, coordinate);
        }
        match self.tool {
            Tool::Idle => match typed.as_str() {
                "X" | "EXIT" => Some(CmdResult::Dispatch(LAYOUT_END.to_string())),
                _ => Some(CmdResult::ReportError(crate::t!("Invalid option keyword.").into_owned())),
            },
            t if t.picks() && !coordinate => Some(CmdResult::ReportError(crate::t!("*Invalid selection*").into_owned())),
            Tool::Curve2R if !self.points.is_empty() => match self.radius {
                Radius::Asking | Radius::SecondPoint(_) if typed == "D" || typed == "DEGREE" => {
                    self.radius = Radius::Degree;
                    Some(CmdResult::NeedPoint)
                }
                Radius::Asking if !coordinate => match length(&typed).filter(|v| *v > 0.0) {
                    Some(r) => {
                        self.radius = Radius::Direction(r);
                        Some(CmdResult::NeedPoint)
                    }
                    None => Some(CmdResult::ReportError(crate::t!("Invalid input").into_owned())),
                },
                Radius::SecondPoint(_) if !coordinate => Some(CmdResult::ReportError(crate::t!("Invalid input").into_owned())),
                Radius::Degree if typed == "R" || typed == "RADIUS" => {
                    self.radius = Radius::Asking;
                    Some(CmdResult::NeedPoint)
                }
                Radius::Degree => match degrees(&typed).filter(|v| *v > 0.0) {
                    // Measured (curve calculator): arc definition, the
                    // angle a unit arc of 100 feet subtends (30.480m in a
                    // metric drawing).
                    Some(d) => {
                        let r = unit_arc() * 180.0 / (std::f64::consts::PI * d);
                        self.radius = Radius::Direction(r);
                        Some(CmdResult::NeedPoint)
                    }
                    None => Some(CmdResult::ReportError(crate::t!("Invalid input").into_owned())),
                },
                Radius::Direction(r) => match typed.as_str() {
                    "C" | "CLOCKWISE" => {
                        self.radius = Radius::End(r, true);
                        Some(CmdResult::NeedPoint)
                    }
                    "O" | "COUNTERCLOCKWISE" => {
                        self.radius = Radius::End(r, false);
                        Some(CmdResult::NeedPoint)
                    }
                    _ => Some(CmdResult::ReportError(crate::t!("Invalid option keyword.").into_owned())),
                },
                _ if coordinate => None,
                _ => Some(CmdResult::ReportError(crate::t!("Point or option keyword required.").into_owned())),
            },
            _ if coordinate => None,
            _ => Some(CmdResult::ReportError(crate::t!("Point or option keyword required.").into_owned())),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.stepped() {
            return self.step_point(pt);
        }
        match self.tool {
            Tool::Idle => CmdResult::ReportError(crate::t!("Invalid option keyword.").into_owned()),
            Tool::FixedLine => {
                self.points.push(pt);
                if self.points.len() == 2 {
                    return self.add(&[(self.points[0], 0.0), (pt, 0.0)], false);
                }
                CmdResult::NeedPoint
            }
            Tool::Tangents => {
                if self.points.last().is_some_and(|p| p.truncate() == pt.truncate()) {
                    return CmdResult::NeedPoint;
                }
                self.points.push(pt);
                CmdResult::NeedPoint
            }
            Tool::Curve3 => {
                self.points.push(pt);
                if self.points.len() < 3 {
                    return CmdResult::NeedPoint;
                }
                let [a, b, c] = [self.points[0], self.points[1], self.points[2]];
                match three_point_bulge(a, b, c) {
                    Some(bulge) => self.add(&[(a, bulge), (c, 0.0)], false),
                    None => {
                        self.points.pop();
                        CmdResult::ReportError(crate::t!("The three points are in line.").into_owned())
                    }
                }
            }
            Tool::Curve2R => {
                if self.points.is_empty() {
                    self.points.push(pt);
                    self.radius = Radius::Asking;
                    return CmdResult::NeedPoint;
                }
                match self.radius {
                    Radius::Asking => {
                        self.radius = Radius::SecondPoint(pt);
                        CmdResult::NeedPoint
                    }
                    Radius::SecondPoint(first) => {
                        let r = (pt - first).truncate().length();
                        if r <= 0.0 {
                            return CmdResult::ReportError(crate::t!("Invalid input").into_owned());
                        }
                        self.radius = Radius::Direction(r);
                        CmdResult::NeedPoint
                    }
                    Radius::End(r, clockwise) => match radius_bulge(self.points[0], pt, r, clockwise) {
                        Some(bulge) => self.add(&[(self.points[0], bulge), (pt, 0.0)], false),
                        None => CmdResult::ReportError(crate::t!("The radius is too small for the points.").into_owned()),
                    },
                    Radius::Degree | Radius::Direction(_) => CmdResult::ReportError(crate::t!("Invalid input").into_owned()),
                }
            }
            // Picks and the stepped tools take their points elsewhere.
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.stepped() {
            return match self.step {
                // Measured: Enter takes the default (eXit / Yes /
                // perpendicular); elsewhere (the PI prompts included) the
                // tool ends.
                Step::NoSolution => {
                    self.step = self.tool.first_step();
                    self.picks = Picks::default();
                    CmdResult::NeedPoint
                }
                Step::Accept => CmdResult::Dispatch(format!("{LAYOUT_ACCEPT} Y")),
                Step::Direction => {
                    let at = self.picks.at.unwrap_or_default();
                    CmdResult::Dispatch(format!("{LAYOUT_FREE} {} {} P", at.x, at.y))
                }
                Step::AttachedLine => CmdResult::NeedPoint,
                _ => self.idle(),
            };
        }
        match self.tool {
            // Measured: Enter at the tools' prompt asks again.
            Tool::Idle => CmdResult::NeedPoint,
            // Measured: Enter ends Parcel Union's selection and makes the
            // union; at the other pick prompts it ends the tool.
            Tool::UnionJoin => CmdResult::Dispatch(LAYOUT_JOIN.to_string()),
            t if t.picks() => self.idle(),
            _ if self.points.is_empty() => self.idle(),
            Tool::Tangents if self.points.len() >= 2 => {
                let mut points: Vec<(DVec3, f64)> = self.points.iter().map(|p| (*p, 0.0)).collect();
                // Ended on its start point: one closed lot line.
                let closed = points.len() > 3 && points[0].0.truncate() == points[points.len() - 1].0.truncate();
                if closed {
                    points.pop();
                }
                self.add(&points, closed)
            }
            Tool::Curve2R if self.radius == Radius::Asking => {
                if self.last_radius > 0.0 {
                    self.radius = Radius::Direction(self.last_radius);
                    return CmdResult::NeedPoint;
                }
                CmdResult::ReportError(crate::t!("Invalid input").into_owned())
            }
            Tool::Curve2R if matches!(self.radius, Radius::Direction(_)) => {
                if let Radius::Direction(r) = self.radius {
                    self.radius = Radius::End(r, true);
                }
                CmdResult::NeedPoint
            }
            // Measured: Enter after the start point starts over.
            _ => {
                self.points.clear();
                self.radius = Radius::Asking;
                CmdResult::NeedPoint
            }
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        // Measured: Esc ends the tool (back to the tools' prompt); at the
        // tools' prompt it ends the command and the pallet closes.
        match self.tool {
            Tool::Idle => CmdResult::Dispatch(LAYOUT_END.to_string()),
            _ => self.idle(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_points_give_a_half_circle_bulge() {
        let b = three_point_bulge(DVec3::new(0.0, 0.0, 0.0), DVec3::new(10.0, 10.0, 0.0), DVec3::new(20.0, 0.0, 0.0)).unwrap();
        assert!((b + 1.0).abs() < 1e-9, "{b}");
        let b = three_point_bulge(DVec3::new(0.0, 0.0, 0.0), DVec3::new(10.0, -10.0, 0.0), DVec3::new(20.0, 0.0, 0.0)).unwrap();
        assert!((b - 1.0).abs() < 1e-9, "{b}");
        assert!(three_point_bulge(DVec3::ZERO, DVec3::new(1.0, 0.0, 0.0), DVec3::new(2.0, 0.0, 0.0)).is_none());
    }

    #[test]
    fn radius_bulge_is_the_minor_arc() {
        let b = radius_bulge(DVec3::ZERO, DVec3::new(20.0, 0.0, 0.0), 10.0, false).unwrap();
        assert!((b - 1.0).abs() < 1e-9);
        assert!(radius_bulge(DVec3::ZERO, DVec3::new(20.0, 0.0, 0.0), 9.0, true).is_none());
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;
    use crate::modules::draw::draw::typed_units_tests::in_units;

    #[test]
    fn a_radius_reads_units_and_a_pick_takes_a_point_with_units() {
        let mut c = ParcelLayoutCommand::new(Tool::Curve2R, 5.0);
        c.points.push(DVec3::ZERO);
        let r = in_units(4, || c.on_text_input("2m"));
        assert!(matches!(r, Some(CmdResult::NeedPoint)));
        assert!(matches!(c.radius, Radius::Direction(r) if r == 2000.0));
        // A typed point with units at a pick is handed on as a point.
        let mut c = ParcelLayoutCommand::new(Tool::DeleteSub, 5.0);
        assert!(in_units(4, || c.on_text_input("2m,30cm")).is_none());
    }
}

/// Create Parcels' Pick from Drawing (`<what>` site or style): the pick
/// goes back to the window.
pub const DIALOG_PICK: &str = "_PARCELDIALOG_PICK";

pub struct DialogPickCommand {
    what: &'static str,
}

impl DialogPickCommand {
    pub fn new(what: &'static str) -> Self {
        DialogPickCommand { what }
    }
}

impl CadCommand for DialogPickCommand {
    fn name(&self) -> &'static str {
        "CREATEPARCELFROMOBJECTS"
    }

    fn prompt(&self) -> String {
        match self.what {
            // Measured (sic).
            "style" => crate::t!("Select an Parcel style:"),
            _ => crate::t!("Select object in site:"),
        }
        .into_owned()
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_entity_pick(&mut self, handle: document::Handle, _pt: DVec3) -> CmdResult {
        CmdResult::Dispatch(format!("{DIALOG_PICK} {} {:X}", self.what, handle.value()))
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Dispatch(format!("{DIALOG_PICK} {}", self.what))
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Dispatch(format!("{DIALOG_PICK} {}", self.what))
    }
}

/// Renumber/Rename Parcels' path: `_PARCELRENUMBER <x y ...>` (a path's
/// points) or `_PARCELRENUMBER P <handle ...>` (polylines), `S` for its
/// Site window, `E` to end.
pub const RENUMBER: &str = "_PARCELRENUMBER";

/// The path Renumber takes the parcels along (measured: "Specify start
/// point or [Polylines/Site]:", "End point or [Undo]:", Enter renumbers
/// and asks "Start point:" for the next path; Enter there ends;
/// Polylines: "Select polyline paths:").
pub struct RenumberCommand {
    points: Vec<DVec3>,
    polylines: Option<Vec<document::Handle>>,
    again: bool,
}

impl RenumberCommand {
    pub fn new(again: bool) -> Self {
        RenumberCommand { points: Vec::new(), polylines: None, again }
    }
}

impl CadCommand for RenumberCommand {
    fn name(&self) -> &'static str {
        "EDITPARCELNUMBERS"
    }

    fn prompt(&self) -> String {
        if self.polylines.is_some() {
            return crate::t!("Select polyline paths:").into_owned();
        }
        match (self.points.is_empty(), self.again) {
            (true, false) => crate::t!("Specify start point or [Polylines/Site]:"),
            (true, true) => crate::t!("Start point:"),
            (false, _) => crate::t!("End point or [Undo]:"),
        }
        .into_owned()
    }

    fn options(&self) -> Vec<CmdOption> {
        let o = |label: &str, key: &str| CmdOption::new(label, key);
        match (self.polylines.is_some(), self.points.is_empty(), self.again) {
            (true, _, _) => Vec::new(),
            (false, true, false) => vec![o("Polylines", "P"), o("Site", "S")],
            (false, true, true) => Vec::new(),
            (false, false, _) => vec![o("Undo", "U")],
        }
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn needs_entity_pick(&self) -> bool {
        self.polylines.is_some()
    }

    fn on_entity_pick(&mut self, handle: document::Handle, _pt: DVec3) -> CmdResult {
        if let Some(list) = self.polylines.as_mut() {
            if !list.contains(&handle) {
                list.push(handle);
            }
        }
        CmdResult::NeedPoint
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.polylines.is_none() {
            self.points.push(pt);
        }
        CmdResult::NeedPoint
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let typed = text.trim().to_uppercase();
        if self.polylines.is_some() {
            return None;
        }
        match (typed.as_str(), self.points.is_empty(), self.again) {
            ("P" | "POLYLINES", true, false) => {
                self.polylines = Some(Vec::new());
                Some(CmdResult::NeedPoint)
            }
            ("S" | "SITE", true, false) => Some(CmdResult::Dispatch(format!("{RENUMBER} S"))),
            ("U" | "UNDO", false, _) => {
                self.points.pop();
                Some(CmdResult::NeedPoint)
            }
            _ if is_typed_point(text) => None,
            _ => Some(CmdResult::ReportError(crate::t!("Invalid option keyword.").into_owned())),
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        if let Some(list) = &self.polylines {
            if list.is_empty() {
                return CmdResult::Done;
            }
            let handles: Vec<String> = list.iter().map(|h| format!("{:X}", h.value())).collect();
            return CmdResult::Dispatch(format!("{RENUMBER} P {}", handles.join(" ")));
        }
        if self.points.len() < 2 {
            return CmdResult::Done;
        }
        let coords: Vec<String> = self.points.iter().map(|p| format!("{} {}", p.x, p.y)).collect();
        CmdResult::Dispatch(format!("{RENUMBER} {}", coords.join(" ")))
    }
}
