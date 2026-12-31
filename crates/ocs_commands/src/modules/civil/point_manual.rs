//! CREATEPOINTMANUAL: COGO points one at a time, each asked for its
//! location, description and elevation and written as soon as it is
//! complete; Enter at the location ends the command, Esc drops only the
//! point in progress. The whole run is one undo step.
//!
//! The location can come from a direction mode typed at its prompt (or
//! started by the menu): `'NE` northing and easting, `'PBD` bearing and
//! distance, `'ZD` azimuth and distance, `'AD` angle and distance and `'DD`
//! deflection and distance. A mode stays on for the next points (each from
//! the last one) until Enter at its first prompt ('NE: Esc) hands the
//! location prompt back.
//!
//! A run starts from the last point the command wrote (in any mode): a
//! bearing or azimuth asks its direction straight away, an angle or
//! deflection its end point; with two points written the angle is turned at
//! the last one from the one before it and asked straight away.

use super::typed::{degrees, length, spaced_dms};
use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use glam::DVec3;
use crate::command::result::DocumentEdit;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Manual,
    NorthingEasting,
    Bearing,
    Azimuth,
    Angle,
    Deflection,
}

impl Mode {
    fn of(word: &str) -> Option<Mode> {
        Some(match word.trim().trim_start_matches('\'').to_ascii_uppercase().as_str() {
            "NE" => Mode::NorthingEasting,
            "PBD" => Mode::Bearing,
            "ZD" => Mode::Azimuth,
            "AD" => Mode::Angle,
            "DD" => Mode::Deflection,
            _ => return None,
        })
    }
}

enum Step {
    Location,
    Northing,
    Easting(f64),
    /// The starting point of a bearing, azimuth, angle or deflection run.
    Start,
    /// Angle and deflection: a line, or `Points`.
    Line,
    End,
    Quadrant,
    Bearing(u8),
    Azimuth,
    Angle,
    /// Distance along the direction (degrees, measured from north for a
    /// bearing or azimuth, from east for an angle or deflection).
    Distance(f64),
    Description(DVec3),
    Elevation(DVec3, Option<String>),
}

pub struct CreatePointManualCommand {
    step: Step,
    mode: Mode,
    /// The description the next point offers: the last one given, none
    /// (".") at first.
    description: Option<String>,
    /// Northing and easting the 'NE prompts offer.
    ne: (f64, f64),
    /// Where the direction run starts.
    from: Option<DVec3>,
    /// The other end of the angle or deflection's reference line.
    to: Option<DVec3>,
    /// The last point the command wrote and the one before it.
    last: Option<DVec3>,
    before: Option<DVec3>,
    counter_clockwise: bool,
    /// A line picked at the line prompt (its two ends).
    picked: Option<(DVec3, DVec3)>,
}

const RESUMING: &str = "Resuming CREATEPOINTMANUAL command.";
const QUADRANTS: &str = "Quadrants - NE = 1, SE = 2, SW = 3, NW = 4";
const DIRECTION_UNIT: &str = "Current direction unit: degree, Input: DD° MM' SS.SS\" (spaced)";
const ANGLE_UNIT: &str = "Current angle unit: degree, Input: decimal";

fn t(s: &'static str) -> String {
    crate::t!(s).into_owned()
}

impl CreatePointManualCommand {
    pub fn new() -> Self {
        Self::with_mode(Mode::Manual)
    }

    /// The command started by a menu entry in a direction mode.
    pub fn with_mode(mode: Mode) -> Self {
        let mut c = Self { step: Step::Location, mode: Mode::Manual, description: None, ne: (0.0, 0.0), from: None, to: None, last: None, before: None, counter_clockwise: false, picked: None };
        c.enter_mode(mode);
        c
    }

    /// The mode's first prompt, chained from the points already written.
    fn enter_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.from = self.last;
        self.to = self.before;
        self.step = match (mode, self.last, self.before) {
            (Mode::Manual, ..) => Step::Location,
            (Mode::NorthingEasting, ..) => Step::Northing,
            (Mode::Bearing, Some(_), _) => Step::Quadrant,
            (Mode::Azimuth, Some(_), _) => Step::Azimuth,
            (Mode::Bearing | Mode::Azimuth, None, _) => Step::Start,
            (Mode::Angle | Mode::Deflection, Some(_), Some(_)) => Step::Angle,
            (Mode::Angle | Mode::Deflection, Some(_), None) => Step::End,
            (Mode::Angle | Mode::Deflection, None, _) => Step::Line,
        };
    }

    /// Leaves the direction mode: the plain location prompt again.
    fn resume(&mut self) -> CmdResult {
        self.mode = Mode::Manual;
        self.step = Step::Location;
        CmdResult::ReportMessage(t(RESUMING))
    }

    /// The location found: the point's description is asked next (the
    /// host answers it when the drawing's settings say so).
    fn located(&mut self, at: DVec3) -> CmdResult {
        self.step = Step::Description(DVec3::new(at.x, at.y, 0.0));
        self.asking()
    }

    /// The description known: the elevation is asked next.
    fn described(&mut self, at: DVec3, d: Option<String>) -> CmdResult {
        self.step = Step::Elevation(at, d);
        self.asking()
    }

    /// A prompt of the point itself: the direction modes say they resume.
    fn asking(&self) -> CmdResult {
        if self.mode == Mode::Manual {
            CmdResult::NeedPoint
        } else {
            CmdResult::ReportMessage(t(RESUMING))
        }
    }

    /// Writes the point and goes on with the mode.
    fn write(&mut self, at: DVec3, d: Option<String>, elevation: Option<f64>) -> CmdResult {
        // The mode's next point starts where this one is.
        self.before = self.last.replace(at);
        self.enter_mode(self.mode);
        let then = match self.unit_line() {
            CmdResult::ReportMessage(m) => Some(m),
            _ => None,
        };
        CmdResult::Edit(DocumentEdit::AddCogoPoint { position: at, description: d, elevation, echo: true, then })
    }

    fn shown(d: &Option<String>) -> &str {
        d.as_deref().unwrap_or(".")
    }

    /// The description typed at its prompt: Enter keeps the offered one,
    /// "." gives none.
    fn description_of(&self, typed: &str) -> Option<String> {
        match typed.trim() {
            "" => self.description.clone(),
            "." => None,
            t => Some(t.to_string()),
        }
    }

    /// The point `distance` along the direction (`degrees`; from north,
    /// clockwise, for bearings and azimuths).
    fn travel(&self, degrees: f64, distance: f64) -> Option<DVec3> {
        let from = self.from?;
        let (dx, dy) = match self.mode {
            Mode::Bearing | Mode::Azimuth => {
                let a = degrees.to_radians();
                (a.sin(), a.cos())
            }
            _ => {
                // Angle: turned from the start→end direction; deflection: from
                // the line's extension back through the start. Clockwise unless
                // Counter-clockwise was chosen.
                let to = self.to?;
                let base = if self.mode == Mode::Deflection { from - to } else { to - from };
                let turn = if self.counter_clockwise { degrees } else { -degrees };
                let a = base.y.atan2(base.x) + turn.to_radians();
                (a.cos(), a.sin())
            }
        };
        Some(from + DVec3::new(dx, dy, 0.0) * distance)
    }

    fn invalid() -> Option<CmdResult> {
        Some(CmdResult::ReportError(t("Invalid input")))
    }

    fn point_required() -> Option<CmdResult> {
        Some(CmdResult::ReportError(t("Point or option keyword required.")))
    }

    fn numeric() -> Option<CmdResult> {
        Some(CmdResult::ReportError(t("Requires numeric value.")))
    }

    /// A point given at a prompt that takes one.
    fn point_at(&mut self, pt: DVec3) -> CmdResult {
        let pt = DVec3::new(pt.x, pt.y, 0.0);
        match self.step {
            Step::Location => self.located(pt),
            Step::Start => {
                self.from = Some(pt);
                self.step = match self.mode {
                    Mode::Bearing => Step::Quadrant,
                    Mode::Azimuth => Step::Azimuth,
                    _ => Step::End,
                };
                self.unit_line()
            }
            Step::End => {
                self.to = Some(pt);
                self.step = Step::Angle;
                CmdResult::ReportMessage(t(ANGLE_UNIT))
            }
            Step::Elevation(..) => CmdResult::ReportError(t("Invalid input")),
            _ => CmdResult::NeedPoint,
        }
    }

    /// The unit line shown before a direction prompt.
    fn unit_line(&self) -> CmdResult {
        match self.step {
            Step::Quadrant => CmdResult::ReportMessage(t(QUADRANTS)),
            Step::Azimuth => CmdResult::ReportMessage(t(DIRECTION_UNIT)),
            Step::Angle => CmdResult::ReportMessage(t(ANGLE_UNIT)),
            _ => CmdResult::NeedPoint,
        }
    }
}

impl Default for CreatePointManualCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl CreatePointManualCommand {
    /// The angle typed: on to the distance, or refused; `C` turns the sense.
    fn angle_given(&mut self, typed: &str) -> Option<CmdResult> {
        if typed.eq_ignore_ascii_case("C") {
            self.counter_clockwise = !self.counter_clockwise;
            self.step = Step::Angle;
            return Some(CmdResult::NeedPoint);
        }
        // Measured: an angle within ±360° is taken, negative too.
        self.step = Step::Angle;
        match degrees(typed) {
            Some(a) if a.abs() <= 360.0 => self.step = Step::Distance(a),
            Some(a) => {
                return Some(CmdResult::ReportError(format!(
                    "{}\n{}",
                    crate::tf!("'Transparent Commands Angle Property' validation error - value '{:.4} (d)' out of range.", a),
                    crate::tf!("Please enter a value greater than or equal to {} and less than or equal to {}", "-360.0000 (d)", "360.0000 (d)"),
                )));
            }
            None => return Self::invalid(),
        }
        Some(self.unit_line())
    }

    /// The bearing typed in quadrant `q`: on to the distance, or refused.
    fn bearing_given(&mut self, q: u8, typed: &str) -> CmdResult {
        use super::point_intersect::{azimuth_of, bearing_text};
        // Measured: each refusal writes the unit line again; a bearing
        // above 90° is shown as that azimuth's bearing against the
        // first quadrant's range, whatever the quadrant.
        let refused = |why: String| CmdResult::ReportError(format!("{why}\n{}", t(DIRECTION_UNIT)));
        self.step = Step::Bearing(q);
        match spaced_dms(typed) {
            // The bearing turns from north or south toward east or west.
            Some(b) if (0.0..=90.0).contains(&b) => self.step = Step::Distance(azimuth_of(q, b)),
            Some(b) if b < 0.0 => return refused(t("Please specify a positive bearing value.")),
            Some(b) => {
                return refused(format!(
                    "{}\n{}",
                    crate::tf!("'Transparent Commands Bearing Property' validation error - value '{}' out of range.", bearing_text(b)),
                    crate::tf!("Please enter a value greater than or equal to {} and less than or equal to {}", "N0° 00' 00\"E", "N90° 00' 00\"E"),
                ));
            }
            None => return refused(t("Invalid input")),
        }
        self.unit_line()
    }
}

impl CadCommand for CreatePointManualCommand {
    fn point_field(&self) -> Option<crate::command::PointField> {
        match self.step {
            Step::Description(_) => Some(crate::command::PointField::Description),
            Step::Elevation(..) => Some(crate::command::PointField::Elevation),
            _ => None,
        }
    }

    fn name(&self) -> &'static str {
        "CREATEPOINTMANUAL"
    }

    fn prompt(&self) -> String {
        match &self.step {
            Step::Location => t("Please specify a location for the new point:"),
            Step::Northing => crate::tf!(">>>>Enter northing <{:.4}>:", self.ne.0).into_owned(),
            Step::Easting(_) => crate::tf!(">>>>Enter easting <{:.4}>:", self.ne.1).into_owned(),
            Step::Start if matches!(self.mode, Mode::Bearing | Mode::Azimuth) => t(">>Select starting point or [.P/.N/.G]:"),
            Step::Start => t(">>Specify starting point or [.P/.N/.G]:"),
            Step::Line => t(">>Select line or [Points]:"),
            Step::End => t(">>Specify ending point or [.P/.N/.G]:"),
            Step::Quadrant => t(">>Specify quadrant (1-4):"),
            Step::Bearing(_) => t(">>Specify bearing:"),
            Step::Azimuth => t(">>Specify azimuth:"),
            Step::Angle if self.counter_clockwise => t(">>Specify angle or [Clockwise]:"),
            Step::Angle => t(">>Specify angle or [Counter-clockwise]:"),
            Step::Distance(_) => t(">>Specify distance:"),
            Step::Description(_) => crate::tf!("Enter a point description <{}>:", Self::shown(&self.description)).into_owned(),
            Step::Elevation(..) => t("Specify a point elevation <.>:"),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::Line => vec![CmdOption::new("Points", "P")],
            Step::Angle if self.counter_clockwise => vec![CmdOption::new("Clockwise", "C")],
            Step::Angle => vec![CmdOption::new("Counter-clockwise", "C")],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::Location | Step::Start | Step::End | Step::Line => InputKind::Point,
            // Raw text: a number only, not an expression or a point (measured:
            // both are refused).
            _ => InputKind::FreeText,
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, Step::Location | Step::Line)
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, Step::Line)
    }

    fn on_entity_pick(&mut self, _handle: document::Handle, _pt: DVec3) -> CmdResult {
        match self.picked.take() {
            Some((start, end)) => {
                self.from = Some(start);
                self.to = Some(end);
                self.step = Step::Angle;
                CmdResult::ReportMessage(t(ANGLE_UNIT))
            }
            None => CmdResult::ReportError(t("Nothing selected.")),
        }
    }

    fn groups_undo(&self) -> bool {
        true
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        self.point_at(pt)
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let typed = text.trim();
        match std::mem::replace(&mut self.step, Step::Location) {
            Step::Location => {
                let mode = Mode::of(typed).filter(|_| typed.starts_with('\''))?;
                self.enter_mode(mode);
                return Some(self.unit_line());
            }
            Step::Line => {
                self.step = Step::Line;
                if typed.eq_ignore_ascii_case("P") || typed.eq_ignore_ascii_case("Points") {
                    self.step = Step::Start;
                    return Some(CmdResult::NeedPoint);
                }
                return Some(CmdResult::ReportError(t("Nothing selected.")));
            }
            Step::Northing => match if typed.is_empty() {
                Some(self.ne.0)
            } else {
                length(typed)
            } {
                Some(n) => {
                    self.ne.0 = n;
                    self.step = Step::Easting(n);
                }
                None => {
                    self.step = Step::Northing;
                    return Self::numeric();
                }
            },
            Step::Easting(n) => match if typed.is_empty() {
                Some(self.ne.1)
            } else {
                length(typed)
            } {
                Some(e) => {
                    self.ne.1 = e;
                    return Some(self.located(DVec3::new(e, n, 0.0)));
                }
                None => {
                    self.step = Step::Easting(n);
                    return Self::numeric();
                }
            },
            Step::Quadrant => {
                if typed.is_empty() {
                    return Some(self.resume());
                }
                match typed.parse::<u8>() {
                    Ok(q @ 1..=4) => {
                        self.step = Step::Bearing(q);
                        return Some(CmdResult::ReportMessage(t(DIRECTION_UNIT)));
                    }
                    _ => {
                        self.step = Step::Quadrant;
                        return Some(CmdResult::ReportError(format!("{}\n{}", t("Invalid quadrant. Please try again"), t(QUADRANTS))));
                    }
                }
            }
            Step::Bearing(q) => {
                return Some(self.bearing_given(q, typed));
            }
            Step::Azimuth => {
                if typed.is_empty() {
                    return Some(self.resume());
                }
                // Measured: text it cannot read asks again silently; any
                // azimuth not below zero is taken (400 too).
                self.step = Step::Azimuth;
                match spaced_dms(typed) {
                    Some(a) if a < 0.0 => return Some(CmdResult::ReportError(t("Please specify a positive azimuth value."))),
                    Some(a) => self.step = Step::Distance(a),
                    None => return Some(CmdResult::NeedPoint),
                }
            }
            Step::End => {
                self.step = Step::End;
                // A number is a direct distance toward the cursor (measured).
                return if length(typed).is_some() {
                    None
                } else {
                    Self::point_required()
                };
            }
            Step::Angle => {
                if typed.is_empty() {
                    return Some(self.resume());
                }
                return self.angle_given(typed);
            }
            Step::Distance(direction) => {
                if typed.is_empty() {
                    return Some(self.resume());
                }
                match length(typed).and_then(|d| self.travel(direction, d)) {
                    Some(at) => return Some(self.located(at)),
                    None => {
                        self.step = Step::Distance(direction);
                        return Some(CmdResult::ReportError(format!("{}
{}", t("Invalid input"), t("Requires numeric distance. Please try again."))));
                    }
                }
            }
            Step::Start => {
                self.step = Step::Start;
                return if length(typed).is_some() {
                    None
                } else {
                    Self::point_required()
                };
            }
            Step::Description(at) => {
                let d = self.description_of(text);
                self.description = d.clone();
                let r = self.described(at, d);
                // The elevation prompt follows the description's directly.
                return Some(if matches!(self.step, Step::Elevation(..)) { CmdResult::NeedPoint } else { r });
            }
            Step::Elevation(at, d) => {
                let elevation = match typed {
                    "" | "." => None,
                    _ => match length(typed) {
                        Some(z) => Some(z),
                        None => {
                            self.step = Step::Elevation(at, d);
                            return Self::invalid();
                        }
                    },
                };
                return Some(self.write(at, d, elevation));
            }
        }
        Some(self.unit_line())
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Location => CmdResult::Done,
            Step::Line => self.resume(),
            _ => self.on_text_input("").unwrap_or(CmdResult::NeedPoint),
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        // Measured: Esc at a direction mode's prompt writes `*Cancel*` and
        // drops back to the location prompt; at the description or the
        // elevation it ends the command.
        match (self.mode, &self.step) {
            (Mode::Manual, _) | (_, Step::Description(_) | Step::Elevation(..)) => CmdResult::Cancel,
            _ => {
                let _ = self.resume();
                CmdResult::ReportMessage(format!("{}\n{}", t("*Cancel*"), t(RESUMING)))
            }
        }
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for CreatePointManualCommand {
    /// A direct distance at the ending point runs from the run's start (the
    /// last point written in a chain); elsewhere from the last point given.
    fn resolved_anchor(&self) -> Option<DVec3> {
        match self.step {
            Step::End => self.from,
            _ => None,
        }
    }
}

impl crate::command::PickInjection for CreatePointManualCommand {
    fn inject_before_entity_pick(&self) -> bool {
        matches!(self.step, Step::Line)
    }
    fn inject_picked_entity(&mut self, entity: document::EntityType) {
        self.picked = match entity {
            document::EntityType::Line(l) => Some((DVec3::new(l.start.x, l.start.y, 0.0), DVec3::new(l.end.x, l.end.y, 0.0))),
            _ => None,
        };
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["CREATEPOINTMANUAL", "CREATEPOINTNORTHINGEASTING", "CREATEPOINTBEARING", "CREATEPOINTAZIMUTH", "CREATEPOINTANGLE", "CREATEPOINTDEFLECTION"]
});

#[cfg(test)]
mod tests {
    use super::*;

    fn run(c: &mut CreatePointManualCommand, inputs: &[&str]) -> Vec<CmdResult> {
        inputs.iter().map(|i| c.on_text_input(i).unwrap()).collect()
    }

    fn added(r: &CmdResult) -> DVec3 {
        match r {
            CmdResult::Edit(DocumentEdit::AddCogoPoint { position, .. }) => *position,
            _ => panic!("no point"),
        }
    }

    #[test]
    fn direction_modes_land_where_measured() {
        // 'ZD from (10,20): azimuth 1°, 45 → (10.7854, 64.9931).
        let mut c = CreatePointManualCommand::with_mode(Mode::Azimuth);
        c.on_point(DVec3::new(10.0, 20.0, 0.0));
        let r = run(&mut c, &["1", "45", "", ""]);
        let p = added(&r[3]);
        assert!((p.x - 10.7854).abs() < 1e-4 && (p.y - 64.9931).abs() < 1e-4);
        // 'PBD from (10,20): quadrant 1, 45°, 30 → (31.2132, 41.2132).
        let mut c = CreatePointManualCommand::with_mode(Mode::Bearing);
        c.on_point(DVec3::new(10.0, 20.0, 0.0));
        let r = run(&mut c, &["1", "45", "30", "", ""]);
        let p = added(&r[4]);
        assert!((p.x - 31.2132).abs() < 1e-4 && (p.y - 41.2132).abs() < 1e-4);
        // 'AD on (0,0)-(10,0): 30°, 20 → (17.3205, -10); then end (40,40): 30°, 20 → (33.5822, 1.6429).
        let mut c = CreatePointManualCommand::with_mode(Mode::Angle);
        c.on_text_input("P");
        c.on_point(DVec3::ZERO);
        c.on_point(DVec3::new(10.0, 0.0, 0.0));
        let r = run(&mut c, &["30", "20", "", ""]);
        let p = added(&r[3]);
        assert!((p.x - 17.3205).abs() < 1e-4 && (p.y + 10.0).abs() < 1e-4);
        c.on_point(DVec3::new(40.0, 40.0, 0.0));
        let r = run(&mut c, &["30", "20", "", ""]);
        let p = added(&r[3]);
        assert!((p.x - 33.5822).abs() < 1e-4 && (p.y - 1.6429).abs() < 1e-4);
        // Third point: turned at the last point from the one before, no end asked.
        let r = run(&mut c, &["35", "20", "", ""]);
        let p = added(&r[3]);
        assert!((p.x - 13.5833).abs() < 1e-4 && (p.y - 1.4329).abs() < 1e-4);
        // 'DD on (0,0)-(10,0): 90°, 20 → (0, 20).
        let mut c = CreatePointManualCommand::with_mode(Mode::Deflection);
        c.on_text_input("P");
        c.on_point(DVec3::ZERO);
        c.on_point(DVec3::new(10.0, 0.0, 0.0));
        let r = run(&mut c, &["90", "20", "", ""]);
        let p = added(&r[3]);
        assert!(p.x.abs() < 1e-9 && (p.y - 20.0).abs() < 1e-9);
        // 'DD after two plain points (100,100), (200,100): 90°, 20 → (200, 80).
        let mut c = CreatePointManualCommand::new();
        for at in [DVec3::new(100.0, 100.0, 0.0), DVec3::new(200.0, 100.0, 0.0)] {
            c.on_point(at);
            run(&mut c, &["", ""]);
        }
        run(&mut c, &["'DD"]);
        let r = run(&mut c, &["90", "20", "", ""]);
        let p = added(&r[3]);
        assert!((p.x - 200.0).abs() < 1e-9 && (p.y - 80.0).abs() < 1e-9);
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;
    use crate::modules::draw::draw::typed_units_tests::in_units;

    fn run(c: &mut CreatePointManualCommand, inputs: &[&str]) -> Vec<CmdResult> {
        inputs.iter().map(|i| c.on_text_input(i).unwrap()).collect()
    }

    #[test]
    fn northing_easting_and_elevation_read_units() {
        let r = in_units(4, || {
            run(
                &mut CreatePointManualCommand::with_mode(Mode::NorthingEasting),
                &["1cm", "=2*3", "", "1m"],
            )
        });
        match &r[3] {
            CmdResult::Edit(DocumentEdit::AddCogoPoint {
                position,
                elevation,
                ..
            }) => {
                assert_eq!((position.x, position.y), (6.0, 10.0));
                assert_eq!(*elevation, Some(1000.0));
            }
            _ => panic!("no point"),
        }
    }

    #[test]
    fn an_azimuth_takes_arithmetic_and_a_distance_units() {
        // As "1" and "45" in the direction test: (10.7854, 64.9931).
        let mut c = CreatePointManualCommand::with_mode(Mode::Azimuth);
        c.on_point(DVec3::new(10.0, 20.0, 0.0));
        let r = in_units(4, || run(&mut c, &["=2/2", "4.5cm", "", ""]));
        match &r[3] {
            CmdResult::Edit(DocumentEdit::AddCogoPoint { position: p, .. }) => {
                assert!((p.x - 10.7854).abs() < 1e-4 && (p.y - 64.9931).abs() < 1e-4)
            }
            _ => panic!("no point"),
        }
    }
}
