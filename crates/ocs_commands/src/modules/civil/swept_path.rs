//! SWEPTPATH: drives a design vehicle along a picked path, or along a drive
//! laid out by points with the vehicle's tightest turns, and draws the
//! swept envelope, the wheel and body corner tracks, body outlines (the
//! start and the end always) and warning circles where the path asks for
//! more steering or articulation than the vehicle has. Every piece carries
//! the vehicle and its path, so Regenerate draws them again after the path
//! was edited.

use std::sync::Mutex;

use document::entities::{Circle, LwPolyline, LwVertex};
use document::types::{Color, Vector2, Vector3};
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{EntityType, Handle};
use glam::DVec3;
use ocs_geom::geom2d::swept_path::{drive_through, sweep, Unit, Vehicle};

use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::entities::curve::entity_curve_xy;
use crate::{t, tf};

/// The XDATA application the generated pieces are tagged with.
const APP: &str = "OCS_SWEPTPATH";

fn unit(wheelbase: f64, front_overhang: f64, rear_overhang: f64, width: f64, track: f64) -> Unit {
    Unit { wheelbase, front_overhang, rear_overhang, width, track }
}

/// The design vehicles offered, in metres, and the custom one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Car,
    Van,
    Truck,
    Bus,
    Articulated,
    Refuse,
    Custom,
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
            Kind::Custom => "Custom",
        }
    }

    fn vehicle(self) -> Vehicle {
        let single = |lead, steer: f64| Vehicle { lead, trailers: Vec::new(), max_steer: steer.to_radians(), max_articulation: 70f64.to_radians() };
        match self {
            Kind::Car => single(unit(2.70, 0.90, 1.10, 1.80, 1.60), 35.0),
            Kind::Van => single(unit(3.95, 1.00, 1.95, 2.10, 1.90), 36.0),
            Kind::Truck => single(unit(6.10, 1.20, 2.70, 2.50, 2.30), 35.0),
            Kind::Bus => single(unit(6.00, 2.70, 3.30, 2.55, 2.35), 42.0),
            Kind::Refuse => single(unit(4.80, 1.40, 3.70, 2.50, 2.30), 40.0),
            // A tractor coupled 0.5 m ahead of its rear axle to a 13.6 m
            // trailer.
            Kind::Articulated => Vehicle {
                trailers: vec![(unit(7.70, 1.60, 4.30, 2.55, 2.35), 0.5)],
                ..single(unit(3.80, 1.43, 0.80, 2.55, 2.35), 35.0)
            },
            Kind::Custom => CUSTOM.lock().ok().and_then(|v| v.clone()).unwrap_or_else(|| Kind::Truck.vehicle()),
        }
    }
}

/// The custom vehicle last described, offered again in this session.
static CUSTOM: Mutex<Option<Vehicle>> = Mutex::new(None);

/// One value of the custom vehicle, in metres or degrees.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Field {
    Wheelbase,
    FrontOverhang,
    RearOverhang,
    Width,
    Track,
    Lock,
    Trailer,
    Coupling,
    TrailerWheelbase,
    TrailerFrontOverhang,
    TrailerRearOverhang,
    Articulation,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Path,
    Regenerate,
    Vehicle,
    Custom(Field),
    Outlines,
    Start,
    Direction,
    Next,
}

pub struct SweptPathCommand {
    step: Step,
    picked: Option<EntityType>,
    picked_handle: Handle,
    path: Vec<[f64; 2]>,
    /// The drive laid out by points: vertices and bulges.
    drive: Vec<([f64; 2], f64)>,
    points: Vec<[f64; 2]>,
    start: [f64; 2],
    heading: [f64; 2],
    metres_per_unit: f64,
    kind: Kind,
    custom: Vehicle,
    every: f64,
    /// Regenerate: the run, and its pieces to replace (its path piece
    /// stays).
    run: String,
    old: Vec<Handle>,
}

impl Default for SweptPathCommand {
    fn default() -> Self {
        Self {
            step: Step::Path,
            picked: None,
            picked_handle: Handle::NULL,
            path: Vec::new(),
            drive: Vec::new(),
            points: Vec::new(),
            start: [0.0; 2],
            heading: [1.0, 0.0],
            metres_per_unit: 1.0,
            kind: Kind::Car,
            custom: Kind::Custom.vehicle(),
            every: 5.0,
            run: String::new(),
            old: Vec::new(),
        }
    }
}

fn polyline(vertices: impl IntoIterator<Item = ([f64; 2], f64)>, closed: bool, color: u8, layer: &str) -> EntityType {
    let mut line = LwPolyline::new();
    line.vertices = vertices
        .into_iter()
        .map(|(p, bulge)| {
            let mut v = LwVertex::new(Vector2::new(p[0], p[1]));
            v.bulge = bulge;
            v
        })
        .collect();
    line.is_closed = closed;
    line.common.color = Color::Index(color);
    line.common.layer = layer.to_string();
    EntityType::LwPolyline(line)
}

fn straight(points: &[[f64; 2]]) -> impl Iterator<Item = ([f64; 2], f64)> + '_ {
    points.iter().map(|p| (*p, 0.0))
}

/// The vehicle and the outline interval, as the pieces store them (metres
/// and radians).
fn encode(vehicle: &Vehicle, every: f64, record: &mut ExtendedDataRecord) {
    record.add_value(XDataValue::Real(vehicle.max_steer));
    record.add_value(XDataValue::Real(vehicle.max_articulation));
    record.add_value(XDataValue::Real(every));
    record.add_value(XDataValue::Integer16(vehicle.trailers.len() as i16));
    let units = std::iter::once((&vehicle.lead, 0.0)).chain(vehicle.trailers.iter().map(|(u, c)| (u, *c)));
    for (u, coupling) in units {
        for v in [u.wheelbase, u.front_overhang, u.rear_overhang, u.width, u.track, coupling] {
            record.add_value(XDataValue::Real(v));
        }
    }
}

/// What a piece stores: its run, its role, its path, the vehicle, the
/// outline interval.
fn decode(record: &ExtendedDataRecord) -> Option<(String, String, Handle, Vehicle, f64)> {
    let [XDataValue::String(run), XDataValue::String(role), XDataValue::Handle(path), rest @ ..] = record.values.as_slice() else {
        return None;
    };
    let [XDataValue::Real(max_steer), XDataValue::Real(max_articulation), XDataValue::Real(every), XDataValue::Integer16(count), rest @ ..] = rest else {
        return None;
    };
    let reals: Vec<f64> = rest.iter().map(|v| if let XDataValue::Real(r) = v { Some(*r) } else { None }).collect::<Option<_>>()?;
    let units: Vec<(Unit, f64)> = reals.as_chunks::<6>().0.iter().map(|r| (unit(r[0], r[1], r[2], r[3], r[4]), r[5])).collect();
    (units.len() == usize::try_from(*count).ok()? + 1).then_some(())?;
    let (lead, _) = units[0];
    let trailers = units[1..].to_vec();
    Some((run.clone(), role.clone(), *path, Vehicle { lead, trailers, max_steer: *max_steer, max_articulation: *max_articulation }, *every))
}

impl SweptPathCommand {
    fn vehicle(&self) -> Vehicle {
        if self.kind == Kind::Custom {
            self.custom.clone()
        } else {
            self.kind.vehicle()
        }
    }

    fn after_vehicle(&mut self) -> CmdResult {
        self.step = Step::Outlines;
        CmdResult::NeedPoint
    }

    fn after_outlines(&mut self) -> CmdResult {
        if self.path.is_empty() {
            self.step = Step::Start;
            CmdResult::NeedPoint
        } else {
            self.finish()
        }
    }

    /// Everything SWEPTPATH draws for `path` with `vehicle` (metres),
    /// tagged with `run`; and its report.
    fn draw(&self, vehicle: &Vehicle, path: &[[f64; 2]], every: f64, run: &str) -> Result<(Vec<EntityType>, String), String> {
        let unit = self.metres_per_unit;
        // The vehicle in drawing units.
        let mut scaled = vehicle.clone();
        let scale = |u: &mut Unit| {
            for v in [&mut u.wheelbase, &mut u.front_overhang, &mut u.rear_overhang, &mut u.width, &mut u.track] {
                *v /= unit;
            }
        };
        scale(&mut scaled.lead);
        for (trailer, coupling) in &mut scaled.trailers {
            scale(trailer);
            *coupling /= unit;
        }
        // Fine enough that the towed axles lag the front one by a fraction
        // of a degree.
        let step = scaled.lead.width / 50.0;
        let s = sweep(path, &scaled, step, every / unit).ok_or_else(|| t!("SWEPTPATH: the path is too short.").into_owned())?;
        let mut pieces: Vec<EntityType> = Vec::new();
        pieces.extend(s.envelope.iter().map(|ring| polyline(straight(ring), true, 1, "SWEPTPATH-ENVELOPE")));
        pieces.extend(s.wheel_tracks.iter().filter(|t| t.len() > 1).map(|t| polyline(straight(t), false, 2, "SWEPTPATH-WHEELS")));
        pieces.extend(s.corner_tracks.iter().map(|t| polyline(straight(t), false, 4, "SWEPTPATH-CORNERS")));
        pieces.extend(s.outlines.iter().map(|ring| polyline(straight(ring), true, 8, "SWEPTPATH-OUTLINES")));
        for at in s.steer_exceeded.iter().chain(&s.articulation_exceeded) {
            let mut circle = Circle::from_center_radius(Vector3::new(at[0], at[1], 0.0), scaled.lead.width);
            circle.common.color = Color::Index(1);
            circle.common.layer = "SWEPTPATH-WARNINGS".to_string();
            pieces.push(EntityType::Circle(circle));
        }
        for piece in &mut pieces {
            self.tag(piece, run, "piece", vehicle, every);
        }
        let (needed, lock) = (s.max_steer.to_degrees(), vehicle.max_steer.to_degrees());
        let at = s.max_steer_at * unit;
        let mut message = if s.steer_exceeded.is_empty() {
            tf!("SWEPTPATH: largest steering angle {:.1}° at {:.1} m (the vehicle's lock is {:.0}°).", needed, at, lock).into_owned()
        } else {
            tf!(
                "SWEPTPATH: the path needs a steering angle of {:.1}° at {:.1} m; the vehicle turns its wheels {:.0}° at most, so it cannot follow the path there.",
                needed, at, lock
            )
            .into_owned()
        };
        if !s.articulation_exceeded.is_empty() {
            message.push(' ');
            message.push_str(&tf!(
                "A trailer turns more than {:.0}° against the unit towing it at {} place(s), marked with red circles.",
                vehicle.max_articulation.to_degrees(),
                s.articulation_exceeded.len()
            ));
        }
        Ok((pieces, message))
    }

    fn tag(&self, piece: &mut EntityType, run: &str, role: &str, vehicle: &Vehicle, every: f64) {
        let mut record = ExtendedDataRecord::new(APP);
        record.add_value(XDataValue::String(run.to_string()));
        record.add_value(XDataValue::String(role.to_string()));
        record.add_value(XDataValue::Handle(self.picked_handle));
        encode(vehicle, every, &mut record);
        piece.common_mut().extended_data.upsert_record(record);
    }

    /// A run's name: unique for the path, the vehicle and the interval.
    fn run_name(&self, vehicle: &Vehicle, every: f64) -> String {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for p in self.path.iter().chain(self.drive.iter().map(|(p, _)| p)) {
            p[0].to_bits().hash(&mut h);
            p[1].to_bits().hash(&mut h);
        }
        format!("{vehicle:?}{every}").hash(&mut h);
        format!("{:016x}", h.finish())
    }

    fn finish(&mut self) -> CmdResult {
        let vehicle = self.vehicle();
        if self.kind == Kind::Custom {
            if let Ok(mut kept) = CUSTOM.lock() {
                *kept = Some(vehicle.clone());
            }
        }
        if !self.drive.is_empty() {
            let line = polyline(self.drive.clone(), false, 7, "SWEPTPATH-PATH");
            self.path = entity_curve_xy(&line).map(|c| c.tessellate_within(0.002 / self.metres_per_unit)).unwrap_or_default();
        }
        let run = self.run_name(&vehicle, self.every);
        match self.draw(&vehicle, &self.path, self.every, &run) {
            Ok((mut pieces, message)) => {
                if !self.drive.is_empty() {
                    let mut line = polyline(self.drive.clone(), false, 7, "SWEPTPATH-PATH");
                    self.tag(&mut line, &run, "path", &vehicle, self.every);
                    pieces.push(line);
                }
                CmdResult::Edit(DocumentEdit::CommitEntitiesAndReport(pieces, message))
            }
            Err(message) => CmdResult::ReportMessage(message),
        }
    }

    /// Drives on to the points picked so far; refuses a point the vehicle
    /// cannot reach.
    fn add_point(&mut self, point: [f64; 2]) -> CmdResult {
        // A little wider than full lock, which a vehicle holds only at a
        // standstill.
        let radius = self.vehicle().min_radius() * 1.02 / self.metres_per_unit;
        let mut points = self.points.clone();
        points.push(point);
        match drive_through(self.start, self.heading, &points, radius) {
            Ok(drive) => {
                self.points = points;
                self.drive = drive;
                CmdResult::NeedPoint
            }
            Err(_) => CmdResult::ReportMessage(
                tf!("SWEPTPATH: that point lies inside the vehicle's turning circle ({:.1} m); pick one farther away.", radius * self.metres_per_unit)
                    .into_owned(),
            ),
        }
    }

    fn custom_value(&mut self, field: Field) -> Option<&mut f64> {
        let v = &mut self.custom;
        let trailer = v.trailers.first_mut();
        Some(match field {
            Field::Wheelbase => &mut v.lead.wheelbase,
            Field::FrontOverhang => &mut v.lead.front_overhang,
            Field::RearOverhang => &mut v.lead.rear_overhang,
            Field::Width => &mut v.lead.width,
            Field::Track => &mut v.lead.track,
            Field::Lock => &mut v.max_steer,
            Field::Articulation => &mut v.max_articulation,
            Field::Coupling => &mut trailer?.1,
            Field::TrailerWheelbase => &mut trailer?.0.wheelbase,
            Field::TrailerFrontOverhang => &mut trailer?.0.front_overhang,
            Field::TrailerRearOverhang => &mut trailer?.0.rear_overhang,
            Field::Trailer => return None,
        })
    }

    fn next_field(&mut self, field: Field) -> CmdResult {
        use Field::*;
        let next = match field {
            Wheelbase => FrontOverhang,
            FrontOverhang => RearOverhang,
            RearOverhang => Width,
            Width => Track,
            Track => Lock,
            Lock => Trailer,
            Trailer if self.custom.trailers.is_empty() => return self.after_vehicle(),
            Trailer => Coupling,
            Coupling => TrailerWheelbase,
            TrailerWheelbase => TrailerFrontOverhang,
            TrailerFrontOverhang => TrailerRearOverhang,
            TrailerRearOverhang => Articulation,
            Articulation => return self.after_vehicle(),
        };
        self.step = Step::Custom(next);
        CmdResult::NeedPoint
    }

    /// Regenerate: the run `picked` belongs to, drawn again from its path
    /// in `document`, replacing its pieces.
    fn regenerate(&mut self, document: &document::Document, picked: Handle) -> Result<(), String> {
        let refused = || t!("SWEPTPATH: that object was not drawn by SWEPTPATH.").into_owned();
        let record = |e: &EntityType| e.common().extended_data.get_record(APP).and_then(decode);
        let (run, _, path, vehicle, every) = document.get_entity(picked).and_then(record).ok_or_else(refused)?;
        let mut drawn_path = None;
        for e in document.entities() {
            if let Some((_, role, ..)) = record(e).filter(|(r, ..)| *r == run) {
                if role == "path" {
                    drawn_path = Some(e.clone());
                } else {
                    self.old.push(e.common().handle);
                }
            }
        }
        let source = drawn_path.or_else(|| document.get_entity(path).cloned());
        let curve = source.as_ref().and_then(entity_curve_xy).ok_or_else(|| t!("SWEPTPATH: the path of these objects is gone.").into_owned())?;
        self.picked_handle = path;
        self.path = curve.tessellate_within(0.002 / self.metres_per_unit);
        self.kind = Kind::Custom;
        self.custom = vehicle;
        self.every = every;
        // The run keeps its name, so its path piece still belongs to it.
        self.run = run;
        Ok(())
    }
}

impl CadCommand for SweptPathCommand {
    fn name(&self) -> &'static str {
        "SWEPTPATH"
    }

    fn prompt(&self) -> String {
        let m = |v: f64| format!("{v:.2}");
        let deg = |v: f64| format!("{:.0}", v.to_degrees());
        let c = &self.custom;
        let tr = c.trailers.first().copied();
        match self.step {
            Step::Path => t!("SWEPTPATH  Select the path the front axle follows or [Points/Regenerate]:").into_owned(),
            Step::Regenerate => t!("SWEPTPATH  Select an object drawn by SWEPTPATH:").into_owned(),
            Step::Vehicle => tf!("SWEPTPATH  Vehicle [Car/Van/Truck/Bus/Articulated/Refuse/Custom] <{}>:", t!(self.kind.name())).into_owned(),
            Step::Custom(field) => match field {
                Field::Wheelbase => tf!("SWEPTPATH  Wheelbase, front to rear axle (m) <{}>:", m(c.lead.wheelbase)),
                Field::FrontOverhang => tf!("SWEPTPATH  Front overhang ahead of the front axle (m) <{}>:", m(c.lead.front_overhang)),
                Field::RearOverhang => tf!("SWEPTPATH  Rear overhang behind the rear axle (m) <{}>:", m(c.lead.rear_overhang)),
                Field::Width => tf!("SWEPTPATH  Body width (m) <{}>:", m(c.lead.width)),
                Field::Track => tf!("SWEPTPATH  Track, outside of the tyres (m) <{}>:", m(c.lead.track)),
                Field::Lock => tf!("SWEPTPATH  Largest steering angle (degrees) <{}>:", deg(c.max_steer)),
                Field::Trailer => tf!("SWEPTPATH  Tows a trailer [Yes/No] <{}>:", if tr.is_some() { "Yes" } else { "No" }),
                Field::Coupling => tf!("SWEPTPATH  Coupling ahead of the rear axle (m, behind it negative) <{}>:", m(tr.map_or(0.5, |t| t.1))),
                Field::TrailerWheelbase => tf!("SWEPTPATH  Trailer: coupling to axle (m) <{}>:", m(tr.map_or(7.7, |t| t.0.wheelbase))),
                Field::TrailerFrontOverhang => tf!("SWEPTPATH  Trailer: front ahead of the coupling (m) <{}>:", m(tr.map_or(1.6, |t| t.0.front_overhang))),
                Field::TrailerRearOverhang => tf!("SWEPTPATH  Trailer: rear overhang behind its axle (m) <{}>:", m(tr.map_or(4.3, |t| t.0.rear_overhang))),
                Field::Articulation => tf!("SWEPTPATH  Largest angle between tractor and trailer (degrees) <{}>:", deg(c.max_articulation)),
            }
            .into_owned(),
            Step::Outlines => tf!("SWEPTPATH  Draw the body every how many metres (0 for start and end only) <{}>:", self.every).into_owned(),
            Step::Start => t!("SWEPTPATH  Specify where the front axle starts:").into_owned(),
            Step::Direction => t!("SWEPTPATH  Specify the direction it faces:").into_owned(),
            Step::Next => t!("SWEPTPATH  Specify the next point to drive to <done>:").into_owned(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::Path => vec![CmdOption::new("Points", "POINTS"), CmdOption::new("Regenerate", "REGENERATE")],
            Step::Vehicle => vec![
                CmdOption::new("Car", "CAR"),
                CmdOption::new("Van", "VAN"),
                CmdOption::new("Truck", "TRUCK"),
                CmdOption::new("Bus", "BUS"),
                CmdOption::new("Articulated", "ARTICULATED"),
                CmdOption::new("Refuse", "REFUSE"),
                CmdOption::new("Custom", "CUSTOM"),
            ],
            Step::Custom(Field::Trailer) => vec![CmdOption::new("Yes", "YES"), CmdOption::new("No", "NO")],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::Path | Step::Regenerate | Step::Start | Step::Direction | Step::Next => InputKind::Point,
            Step::Vehicle | Step::Custom(_) | Step::Outlines => InputKind::SingleToken,
        }
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, Step::Path | Step::Regenerate)
    }

    fn on_entity_pick(&mut self, handle: Handle, _pick: DVec3) -> CmdResult {
        if self.step == Step::Regenerate {
            return if self.path.is_empty() {
                CmdResult::ReportMessage(t!("SWEPTPATH: that object was not drawn by SWEPTPATH.").into_owned())
            } else {
                match self.draw(&self.custom, &self.path, self.every, &self.run) {
                    Ok((pieces, _)) => {
                        let old = std::mem::take(&mut self.old).into_iter().map(|h| (h, Vec::new())).collect();
                        CmdResult::Edit(DocumentEdit::ReplaceMany(old, pieces))
                    }
                    Err(message) => CmdResult::ReportMessage(message),
                }
            };
        }
        let path = self.picked.take().and_then(|e| entity_curve_xy(&e)).map(|curve| {
            // Sampled finely for the vehicle: a few millimetres off the curve.
            curve.tessellate_within(0.002 / self.metres_per_unit)
        });
        match path {
            Some(path) if path.len() >= 2 => {
                self.path = path;
                self.picked_handle = handle;
                self.step = Step::Vehicle;
                CmdResult::NeedPoint
            }
            _ => CmdResult::ReportMessage(t!("SWEPTPATH: pick a line, arc, polyline or spline.").into_owned()),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let p = [pt.x, pt.y];
        match self.step {
            Step::Start => {
                self.start = p;
                self.step = Step::Direction;
                CmdResult::NeedPoint
            }
            Step::Direction => {
                let d = [p[0] - self.start[0], p[1] - self.start[1]];
                if d[0].hypot(d[1]) <= 1e-12 {
                    return CmdResult::NeedPoint;
                }
                self.heading = d;
                self.step = Step::Next;
                CmdResult::NeedPoint
            }
            Step::Next => self.add_point(p),
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let value = text.trim().to_ascii_uppercase();
        let number = value.parse::<f64>().ok().filter(|v| v.is_finite());
        match self.step {
            Step::Path => match value.as_str() {
                "P" | "POINTS" => {
                    self.step = Step::Vehicle;
                    Some(CmdResult::NeedPoint)
                }
                "R" | "REGENERATE" => {
                    self.step = Step::Regenerate;
                    Some(CmdResult::NeedPoint)
                }
                _ => None,
            },
            Step::Regenerate | Step::Start | Step::Direction | Step::Next => None,
            Step::Vehicle => {
                self.kind = match value.as_str() {
                    "C" | "CAR" => Kind::Car,
                    "V" | "VAN" => Kind::Van,
                    "T" | "TRUCK" => Kind::Truck,
                    "B" | "BUS" => Kind::Bus,
                    "A" | "ARTICULATED" => Kind::Articulated,
                    "R" | "REFUSE" => Kind::Refuse,
                    "CU" | "CUSTOM" => {
                        self.kind = Kind::Custom;
                        self.custom = Kind::Custom.vehicle();
                        self.step = Step::Custom(Field::Wheelbase);
                        return Some(CmdResult::NeedPoint);
                    }
                    _ => return None,
                };
                Some(self.after_vehicle())
            }
            Step::Custom(Field::Trailer) => {
                match value.as_str() {
                    "Y" | "YES" if self.custom.trailers.is_empty() => {
                        self.custom.trailers.push((unit(7.70, 1.60, 4.30, self.custom.lead.width, self.custom.lead.track), 0.5));
                    }
                    "Y" | "YES" => {}
                    "N" | "NO" => self.custom.trailers.clear(),
                    _ => return None,
                }
                Some(self.next_field(Field::Trailer))
            }
            Step::Custom(field) => {
                let v = number?;
                let angle = matches!(field, Field::Lock | Field::Articulation);
                let overhang = matches!(field, Field::FrontOverhang | Field::RearOverhang | Field::TrailerFrontOverhang | Field::TrailerRearOverhang);
                let ok = match field {
                    _ if angle => v > 0.0 && v < 90.0,
                    Field::Coupling => v.abs() < 20.0,
                    _ if overhang => v >= 0.0,
                    _ => v > 0.0,
                };
                if !ok {
                    return None;
                }
                let width = (self.custom.lead.width, self.custom.lead.track);
                *self.custom_value(field)? = if angle { v.to_radians() } else { v };
                // A trailer is as wide as its tractor.
                if let Some((trailer, _)) = self.custom.trailers.first_mut() {
                    (trailer.width, trailer.track) = width;
                }
                Some(self.next_field(field))
            }
            Step::Outlines => number.filter(|v| *v >= 0.0).map(|v| {
                self.every = v;
                self.after_outlines()
            }),
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Path | Step::Regenerate | Step::Start | Step::Direction => CmdResult::Cancel,
            Step::Vehicle if self.kind == Kind::Custom => {
                self.step = Step::Custom(Field::Wheelbase);
                CmdResult::NeedPoint
            }
            Step::Vehicle => self.after_vehicle(),
            Step::Custom(field) => self.next_field(field),
            Step::Outlines => self.after_outlines(),
            Step::Next if self.drive.is_empty() => CmdResult::Cancel,
            Step::Next => self.finish(),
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

/// The pieces keep their own colours and layers.
impl crate::command::CommitPreferences for SweptPathCommand {
    fn preserve_commit_appearance(&self) -> bool {
        true
    }
    fn preserve_commit_layer(&self) -> bool {
        true
    }
}

impl crate::command::SelectionOptions for SweptPathCommand {
    fn selection_entity_filter(&self) -> Option<fn(&EntityType) -> bool> {
        match self.step {
            Step::Path => Some(|e: &EntityType| entity_curve_xy(e).is_some()),
            Step::Regenerate => Some(|e: &EntityType| e.common().extended_data.get_record(APP).is_some()),
            _ => None,
        }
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
        if self.step == Step::Regenerate {
            self.path.clear();
            self.old.clear();
            let picked = self.picked.as_ref().map_or(Handle::NULL, |e| e.common().handle);
            if self.regenerate(document, picked).is_err() {
                self.path.clear();
            }
        }
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["SWEPTPATH"] });

inventory::submit!(crate::command::CommandStart::new(&["SWEPTPATH"], || Box::new(SweptPathCommand::default())));

#[cfg(test)]
mod tests {
    use super::*;

    /// A piece's record reads back as the vehicle it was drawn with.
    #[test]
    fn vehicle_round_trips_through_the_record() {
        let vehicle = Kind::Articulated.vehicle();
        let mut record = ExtendedDataRecord::new(APP);
        record.add_value(XDataValue::String("run".into()));
        record.add_value(XDataValue::String("piece".into()));
        record.add_value(XDataValue::Handle(Handle::new(0x2A)));
        encode(&vehicle, 5.0, &mut record);
        let (run, role, path, back, every) = decode(&record).unwrap();
        assert_eq!((run.as_str(), role.as_str(), path, every), ("run", "piece", Handle::new(0x2A), 5.0));
        assert_eq!(back, vehicle);
    }
}
