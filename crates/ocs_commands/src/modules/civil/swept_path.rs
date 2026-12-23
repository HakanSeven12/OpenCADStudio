//! SWEPTPATH: drives a design vehicle along a picked path (its front axle
//! on the path) and draws the wheel tracks, the body corner tracks, the
//! swept envelope and body outlines along the way, then says the largest
//! steering angle the path asks for against the vehicle's lock.

use document::entities::{LwPolyline, LwVertex};
use document::types::{Color, Vector2};
use document::{EntityType, Handle};
use glam::DVec3;
use ocs_geom::geom2d::swept_path::{sweep, Unit, Vehicle};

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::command::result::DocumentEdit;
use crate::entities::curve::entity_curve_xy;
use crate::{t, tf};

/// The design vehicles offered, in metres.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Car,
    Van,
    Truck,
    Bus,
    Articulated,
    Refuse,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Car => "Car (4.7 m)",
            Kind::Van => "Delivery van (6.9 m)",
            Kind::Truck => "Rigid truck (10 m)",
            Kind::Bus => "Bus (12 m)",
            Kind::Articulated => "Articulated truck (16.5 m)",
            Kind::Refuse => "Refuse truck (9.9 m)",
        }
    }

    fn vehicle(self) -> Vehicle {
        let unit = |wheelbase, front_overhang, rear_overhang, width, track| Unit { wheelbase, front_overhang, rear_overhang, width, track };
        let (lead, trailers, steer) = match self {
            Kind::Car => (unit(2.70, 0.90, 1.10, 1.80, 1.60), Vec::new(), 35.0),
            Kind::Van => (unit(3.95, 1.00, 1.95, 2.10, 1.90), Vec::new(), 36.0),
            Kind::Truck => (unit(6.10, 1.20, 2.70, 2.50, 2.30), Vec::new(), 35.0),
            Kind::Bus => (unit(6.00, 2.70, 3.30, 2.55, 2.35), Vec::new(), 42.0),
            Kind::Refuse => (unit(4.80, 1.40, 3.70, 2.50, 2.30), Vec::new(), 40.0),
            // A tractor coupled 0.5 m ahead of its rear axle to a 13.6 m
            // trailer.
            Kind::Articulated => (
                unit(3.80, 1.43, 0.80, 2.55, 2.35),
                vec![(unit(7.70, 1.60, 4.30, 2.55, 2.35), 0.5)],
                35.0,
            ),
        };
        Vehicle { lead, trailers, max_steer: f64::to_radians(steer) }
    }
}

enum Step {
    Path,
    Vehicle,
    Outlines,
}

pub struct SweptPathCommand {
    step: Step,
    picked: Option<EntityType>,
    path: Vec<[f64; 2]>,
    metres_per_unit: f64,
    kind: Kind,
}

impl Default for SweptPathCommand {
    fn default() -> Self {
        Self { step: Step::Path, picked: None, path: Vec::new(), metres_per_unit: 1.0, kind: Kind::Car }
    }
}

fn polyline(points: &[[f64; 2]], closed: bool, color: Color) -> EntityType {
    let mut line = LwPolyline::new();
    line.vertices = points.iter().map(|p| LwVertex::new(Vector2::new(p[0], p[1]))).collect();
    line.is_closed = closed;
    line.common.color = color;
    EntityType::LwPolyline(line)
}

impl SweptPathCommand {
    fn finish(&self, every_metres: f64) -> CmdResult {
        let unit = self.metres_per_unit;
        let mut vehicle = self.kind.vehicle();
        // The vehicle in drawing units.
        let scale = |u: &mut Unit| {
            for v in [&mut u.wheelbase, &mut u.front_overhang, &mut u.rear_overhang, &mut u.width, &mut u.track] {
                *v /= unit;
            }
        };
        scale(&mut vehicle.lead);
        for (trailer, coupling) in &mut vehicle.trailers {
            scale(trailer);
            *coupling /= unit;
        }
        let step = vehicle.lead.width / 10.0;
        let Some(s) = sweep(&self.path, &vehicle, step, every_metres / unit) else {
            return CmdResult::ReportMessage(t!("SWEPTPATH: the path is too short.").into_owned());
        };
        let mut entities = Vec::new();
        entities.extend(s.envelope.iter().map(|ring| polyline(ring, true, Color::Index(1))));
        entities.extend(s.wheel_tracks.iter().filter(|t| t.len() > 1).map(|t| polyline(t, false, Color::Index(2))));
        entities.extend(s.corner_tracks.iter().map(|t| polyline(t, false, Color::Index(4))));
        entities.extend(s.outlines.iter().map(|ring| polyline(ring, true, Color::Index(8))));
        let (needed, lock) = (s.max_steer.to_degrees(), vehicle.max_steer.to_degrees());
        let at = s.max_steer_at * unit;
        let message = if needed > lock {
            tf!(
                "SWEPTPATH: the path needs a steering angle of {:.1}° at {:.1} m; the vehicle turns its wheels {:.0}° at most, so it cannot follow the path there.",
                needed, at, lock
            )
        } else {
            tf!("SWEPTPATH: largest steering angle {:.1}° at {:.1} m (the vehicle's lock is {:.0}°).", needed, at, lock)
        };
        CmdResult::Edit(DocumentEdit::CommitEntitiesAndReport(entities, message.into_owned()))
    }
}

impl CadCommand for SweptPathCommand {
    fn name(&self) -> &'static str {
        "SWEPTPATH"
    }

    fn prompt(&self) -> String {
        match self.step {
            Step::Path => t!("SWEPTPATH  Select the path the front axle follows (line, arc, polyline, spline):").into_owned(),
            Step::Vehicle => tf!(
                "SWEPTPATH  Vehicle [Car/Van/Truck/Bus/Articulated/Refuse] <{}>:",
                t!(self.kind.name())
            )
            .into_owned(),
            Step::Outlines => t!("SWEPTPATH  Draw the body every how many metres (0 for none) <5>:").into_owned(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::Vehicle => vec![
                CmdOption::new("Car", "CAR"),
                CmdOption::new("Van", "VAN"),
                CmdOption::new("Truck", "TRUCK"),
                CmdOption::new("Bus", "BUS"),
                CmdOption::new("Articulated", "ARTICULATED"),
                CmdOption::new("Refuse", "REFUSE"),
            ],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::Path => InputKind::Point,
            Step::Vehicle | Step::Outlines => InputKind::SingleToken,
        }
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, Step::Path)
    }

    fn on_entity_pick(&mut self, _handle: Handle, _pick: DVec3) -> CmdResult {
        let path = self.picked.take().and_then(|e| entity_curve_xy(&e)).map(|curve| {
            // Sampled finely for the vehicle: a few millimetres off the curve.
            curve.tessellate_within(0.002 / self.metres_per_unit)
        });
        match path {
            Some(path) if path.len() >= 2 => {
                self.path = path;
                self.step = Step::Vehicle;
                CmdResult::NeedPoint
            }
            _ => CmdResult::ReportMessage(t!("SWEPTPATH: pick a line, arc, polyline or spline.").into_owned()),
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let value = text.trim().to_ascii_uppercase();
        match self.step {
            Step::Path => None,
            Step::Vehicle => {
                self.kind = match value.as_str() {
                    "C" | "CAR" => Kind::Car,
                    "V" | "VAN" => Kind::Van,
                    "T" | "TRUCK" => Kind::Truck,
                    "B" | "BUS" => Kind::Bus,
                    "A" | "ARTICULATED" => Kind::Articulated,
                    "R" | "REFUSE" => Kind::Refuse,
                    _ => return None,
                };
                self.step = Step::Outlines;
                Some(CmdResult::NeedPoint)
            }
            Step::Outlines => value.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).map(|v| self.finish(v)),
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Path => CmdResult::Cancel,
            Step::Vehicle => {
                self.step = Step::Outlines;
                CmdResult::NeedPoint
            }
            Step::Outlines => self.finish(5.0),
        }
    }

    fn commit_preferences(&self) -> Option<&dyn crate::command::CommitPreferences> {
        Some(self)
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

/// The envelope, tracks and outlines keep their own colours, so they stay
/// apart on the current layer.
impl crate::command::CommitPreferences for SweptPathCommand {
    fn preserve_commit_appearance(&self) -> bool {
        true
    }
}

impl crate::command::SelectionOptions for SweptPathCommand {
    fn selection_entity_filter(&self) -> Option<fn(&EntityType) -> bool> {
        matches!(self.step, Step::Path).then_some(|e: &EntityType| entity_curve_xy(e).is_some())
    }
}

impl crate::command::PickInjection for SweptPathCommand {
    fn inject_before_entity_pick(&self) -> bool {
        self.needs_entity_pick()
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(entity);
    }
    fn inject_picked_from(&mut self, document: &document::Document) {
        self.metres_per_unit = crate::entities::civil::metres_per_unit(document);
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["SWEPTPATH"] });

inventory::submit!(crate::command::CommandStart::new(&["SWEPTPATH"], || Box::new(SweptPathCommand::default())));
