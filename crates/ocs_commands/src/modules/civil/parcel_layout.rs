//! The command line of Parcel Creation Tools: "Select from the layout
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
            _ => return None,
        })
    }

    /// A tool that picks lot line pieces or parcels rather than points.
    pub fn picks(self) -> bool {
        matches!(self, Tool::DeleteSub | Tool::PickSub | Tool::Union | Tool::UnionJoin | Tool::Dissolve)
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
}

impl ParcelLayoutCommand {
    pub fn new(tool: Tool, last_radius: f64) -> Self {
        ParcelLayoutCommand { tool, points: Vec::new(), radius: Radius::Asking, last_radius }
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

impl CadCommand for ParcelLayoutCommand {
    fn name(&self) -> &'static str {
        "CREATEPARCELBYLAYOUT"
    }

    fn prompt(&self) -> String {
        let n = self.points.len();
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
                Radius::Degree => crate::t!("Specify degree of curvature:").into_owned(),
                Radius::Direction(_) => crate::t!("Specify curve direction [Clockwise/cOunterclockwise] <Clockwise>:").into_owned(),
                Radius::End(..) => crate::t!("Specify end point:").into_owned(),
            },
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        let o = |label: &str, key: &str| CmdOption::new(label, key);
        match (self.tool, self.radius) {
            (Tool::Idle, _) => vec![o("eXit", "X")],
            (Tool::Curve2R, Radius::Asking | Radius::SecondPoint(_)) if !self.points.is_empty() => vec![o("Degree of curvature", "D")],
            (Tool::Curve2R, Radius::Direction(_)) => vec![o("Clockwise", "C"), o("cOunterclockwise", "O")],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn needs_entity_pick(&self) -> bool {
        self.tool.picks()
    }

    /// The pick goes to the application, which finds the lot line piece or
    /// parcel under it.
    fn on_entity_pick(&mut self, handle: document::Handle, pt: DVec3) -> CmdResult {
        CmdResult::Dispatch(format!("{LAYOUT_PICK} {} {:X} {} {}", self.tool.keyword(), handle.value(), pt.x, pt.y))
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let typed = text.trim().to_ascii_uppercase();
        if typed.is_empty() {
            return None;
        }
        let coordinate = is_typed_point(&typed);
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
                        self.last_radius = r;
                        self.radius = Radius::Direction(r);
                        Some(CmdResult::NeedPoint)
                    }
                    None => Some(CmdResult::ReportError(crate::t!("Invalid input").into_owned())),
                },
                Radius::SecondPoint(_) if !coordinate => Some(CmdResult::ReportError(crate::t!("Invalid input").into_owned())),
                Radius::Degree => match degrees(&typed).filter(|v| *v > 0.0) {
                    // Arc definition: the angle a 100-unit arc subtends.
                    Some(d) => {
                        let r = 100.0 * 180.0 / (std::f64::consts::PI * d);
                        self.last_radius = r;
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
        match self.tool {
            Tool::Idle => CmdResult::ReportError(crate::t!("Invalid option keyword.").into_owned()),
            Tool::DeleteSub | Tool::PickSub | Tool::Union | Tool::UnionJoin | Tool::Dissolve => CmdResult::NeedPoint,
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
                        self.last_radius = r;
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
        }
    }

    fn on_enter(&mut self) -> CmdResult {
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
        assert_eq!(c.last_radius, 2000.0);
        // A typed point with units at a pick is handed on as a point.
        let mut c = ParcelLayoutCommand::new(Tool::DeleteSub, 5.0);
        assert!(in_units(4, || c.on_text_input("2m,30cm")).is_none());
    }
}
