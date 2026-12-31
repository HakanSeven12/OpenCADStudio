//! Swept path analysis: a design vehicle driven along a path, its front axle
//! on the path and every axle behind it following as a towed axle does (a
//! tractrix), with the tracks its wheels and body corners leave and the area
//! its body sweeps.

use super::vec::Vec2;

/// One rigid part of a vehicle: a tractor, a bus, or a trailer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unit {
    /// Steered (front) axle to rear axle; for a trailer, the coupling to its
    /// axle.
    pub wheelbase: f64,
    /// How far the body reaches ahead of the front axle (the coupling, for a
    /// trailer).
    pub front_overhang: f64,
    /// How far the body reaches behind the rear axle.
    pub rear_overhang: f64,
    pub width: f64,
    /// Outer edge to outer edge of the tyres of one axle.
    pub track: f64,
}

/// A design vehicle: the leading unit and the trailers it tows.
#[derive(Clone, Debug, PartialEq)]
pub struct Vehicle {
    pub lead: Unit,
    /// Each trailer and where it is coupled: the distance ahead of the
    /// rear axle of the unit in front (negative behind it).
    pub trailers: Vec<(Unit, f64)>,
    /// The largest steering angle of the front wheels, radians.
    pub max_steer: f64,
    /// The largest angle between a unit and the trailer it tows, radians.
    pub max_articulation: f64,
}

impl Vehicle {
    /// The radius the middle of the front axle runs on at full lock.
    pub fn min_radius(&self) -> f64 {
        self.lead.wheelbase / self.max_steer.sin().max(1e-9)
    }
}

/// What driving a vehicle along a path leaves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sweep {
    /// The tracks of the outer edges of the tyres, two per axle.
    pub wheel_tracks: Vec<Vec<[f64; 2]>>,
    /// The tracks of the four body corners of each unit.
    pub corner_tracks: Vec<Vec<[f64; 2]>>,
    /// The outline of the area the bodies sweep: outer rings and holes.
    pub envelope: Vec<Vec<[f64; 2]>>,
    /// The body outlines at the poses asked for, each a closed ring.
    pub outlines: Vec<Vec<[f64; 2]>>,
    /// The largest steering angle the path asks for, radians.
    pub max_steer: f64,
    /// Where along the path (its length) that angle is needed.
    pub max_steer_at: f64,
    /// Where the front axle is when the path first asks for more than the
    /// vehicle's lock, once for each stretch that does.
    pub steer_exceeded: Vec<[f64; 2]>,
    /// Where a coupling is when a trailer first turns more than the
    /// vehicle allows against the unit towing it, once for each stretch.
    pub articulation_exceeded: Vec<[f64; 2]>,
}

/// A unit's pose: its rear axle and its heading (unit vector forwards).
#[derive(Clone, Copy)]
struct Pose {
    rear: Vec2,
    heading: Vec2,
}

impl Unit {
    /// The body's four corners, anticlockwise from front left.
    fn corners(&self, p: Pose) -> [Vec2; 4] {
        let side = p.heading.perpendicular() * (self.width / 2.0);
        let front = p.rear + p.heading * (self.wheelbase + self.front_overhang);
        let back = p.rear - p.heading * self.rear_overhang;
        [front + side, back + side, back - side, front - side]
    }
}

/// `path` resampled every `step` of its length.
fn resample(path: &[[f64; 2]], step: f64) -> Vec<Vec2> {
    let mut out = Vec::new();
    let mut carried = 0.0;
    for pair in path.windows(2) {
        let (a, b) = (Vec2::from(pair[0]), Vec2::from(pair[1]));
        let length = (b - a).length();
        if length <= 0.0 {
            continue;
        }
        let mut s = carried;
        while s < length {
            out.push(a + (b - a) * (s / length));
            s += step;
        }
        carried = s - length;
    }
    if let Some(last) = path.last() {
        out.push(Vec2::from(*last));
    }
    out
}

/// Drives `vehicle` with its front axle centre along `path`, starting lined
/// up with the path's first segment. `step` is the sampling step (a tenth of
/// the vehicle's width is plenty) and `outline_every` the path length
/// between the body outlines drawn (none for zero). `None` when the path
/// is shorter than one step.
pub fn sweep(path: &[[f64; 2]], vehicle: &Vehicle, step: f64, outline_every: f64) -> Option<Sweep> {
    if step.is_nan() || step <= 0.0 {
        return None;
    }
    let points = resample(path, step);
    if points.len() < 2 {
        return None;
    }
    let start = (points[1] - points[0]).normalize()?;
    // The units lined up behind each other along the start direction.
    let lead = vehicle.lead;
    let mut poses = vec![Pose { rear: points[0] - start * lead.wheelbase, heading: start }];
    for (unit, coupling) in &vehicle.trailers {
        let ahead = poses[poses.len() - 1];
        let hitch = ahead.rear + ahead.heading * *coupling;
        poses.push(Pose { rear: hitch - start * unit.wheelbase, heading: start });
    }
    let units: Vec<Unit> = std::iter::once(lead).chain(vehicle.trailers.iter().map(|(u, _)| *u)).collect();
    let mut sweep = Sweep {
        wheel_tracks: vec![Vec::new(); units.len() * 2 + 2],
        corner_tracks: vec![Vec::new(); units.len() * 4],
        ..Sweep::default()
    };
    // Every unit's corners at every step, for the envelope.
    let mut bodies: Vec<Vec<[Vec2; 4]>> = vec![Vec::new(); units.len()];
    let mut travelled = 0.0;
    let mut next_outline = 0.0;
    let mut over_lock = false;
    let mut over_articulation = vec![false; vehicle.trailers.len()];
    for (n, front) in points.iter().enumerate() {
        if n > 0 {
            travelled += (*front - points[n - 1]).length();
        }
        // Each axle is pulled straight towards the point that tows it.
        let mut tow = *front;
        for (k, unit) in units.iter().enumerate() {
            let pose = &mut poses[k];
            let Some(heading) = (tow - pose.rear).normalize() else { continue };
            *pose = Pose { rear: tow - heading * unit.wheelbase, heading };
            if let Some((_, coupling)) = vehicle.trailers.get(k) {
                tow = pose.rear + heading * *coupling;
            }
        }
        // The front wheels point along the path.
        // The path's direction here: across the neighbours, which is the
        // tangent of an arc and not the chord to the next point.
        let ahead = *points.get(n + 1).unwrap_or(front) - *points.get(n.wrapping_sub(1)).unwrap_or(front);
        if let Some(direction) = ahead.normalize() {
            let steer = poses[0].heading.cross(direction).atan2(poses[0].heading.dot(direction)).abs();
            if steer > sweep.max_steer {
                sweep.max_steer = steer;
                sweep.max_steer_at = travelled;
            }
            let over = steer > vehicle.max_steer + 1e-9;
            if over && !over_lock {
                sweep.steer_exceeded.push((*front).into());
            }
            over_lock = over;
        }
        for (k, (_, coupling)) in vehicle.trailers.iter().enumerate() {
            let (ahead, behind) = (poses[k].heading, poses[k + 1].heading);
            let over = ahead.cross(behind).atan2(ahead.dot(behind)).abs() > vehicle.max_articulation + 1e-9;
            if over && !over_articulation[k] {
                sweep.articulation_exceeded.push((poses[k].rear + ahead * *coupling).into());
            }
            over_articulation[k] = over;
        }
        let last = n + 1 == points.len();
        for (k, unit) in units.iter().enumerate() {
            let pose = poses[k];
            let side = pose.heading.perpendicular() * (unit.track / 2.0);
            let front_axle = pose.rear + pose.heading * unit.wheelbase;
            if k == 0 {
                sweep.wheel_tracks[0].push((front_axle + side).into());
                sweep.wheel_tracks[1].push((front_axle - side).into());
            }
            sweep.wheel_tracks[2 + 2 * k].push((pose.rear + side).into());
            sweep.wheel_tracks[3 + 2 * k].push((pose.rear - side).into());
            let corners = unit.corners(pose);
            for (c, corner) in corners.iter().enumerate() {
                sweep.corner_tracks[4 * k + c].push((*corner).into());
            }
            bodies[k].push(corners);
            // The start and the end are always shown.
            if (outline_every > 0.0 && travelled + 1e-9 >= next_outline) || n == 0 || last {
                sweep.outlines.push(corners.iter().map(|c| <[f64; 2]>::from(*c)).collect());
            }
        }
        if outline_every > 0.0 && travelled + 1e-9 >= next_outline {
            next_outline += outline_every;
        }
    }
    // Between two poses a few steps apart the body covers about the hull
    // of both: half the narrowest width apart keeps that close.
    let narrowest = units.iter().map(|u| u.width).fold(f64::INFINITY, f64::min);
    let stride = ((narrowest / 2.0 / step) as usize).max(1);
    let mut hulls = Vec::new();
    for poses in &bodies {
        let mut picked: Vec<&[Vec2; 4]> = poses.iter().step_by(stride).collect();
        if let Some(last) = poses.last().filter(|_| (poses.len() - 1) % stride != 0) {
            picked.push(last);
        }
        hulls.extend(picked.windows(2).map(|pair| hull(pair[0].iter().chain(pair[1]).copied().collect())));
        if picked.len() == 1 {
            hulls.push(picked[0].iter().map(|c| <[f64; 2]>::from(*c)).collect());
        }
    }
    sweep.envelope = union(hulls);
    Some(sweep)
}

/// The convex hull of `points`, anticlockwise.
fn hull(mut points: Vec<Vec2>) -> Vec<[f64; 2]> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let mut out: Vec<Vec2> = Vec::new();
    for pass in [false, true] {
        let floor = out.len();
        let ordered: Box<dyn Iterator<Item = &Vec2>> = if pass { Box::new(points.iter().rev()) } else { Box::new(points.iter()) };
        for p in ordered {
            while out.len() >= floor + 2 && (out[out.len() - 1] - out[out.len() - 2]).cross(*p - out[out.len() - 2]) <= 0.0 {
                out.pop();
            }
            out.push(*p);
        }
        out.pop();
    }
    out.into_iter().map(Into::into).collect()
}

/// A drive from `start`, heading along `heading`, to each of `targets` in
/// turn: the tightest turn the vehicle makes (radius `radius`) until it
/// faces the target, then straight to it. Polyline vertices with the
/// bulge of the segment that leaves each. `Err(k)` when target `k` lies
/// inside the turning circle, so the vehicle cannot reach it that way.
pub fn drive_through(start: [f64; 2], heading: [f64; 2], targets: &[[f64; 2]], radius: f64) -> Result<Vec<([f64; 2], f64)>, usize> {
    let mut at = Vec2::from(start);
    let mut heading = Vec2::from(heading).normalize().ok_or(0usize)?;
    let mut out = Vec::new();
    for (k, target) in targets.iter().enumerate() {
        let q = Vec2::from(*target);
        let to = q - at;
        if to.length() <= 1e-9 {
            continue;
        }
        let ahead = heading.dot(to);
        let side = heading.cross(to);
        if side.abs() <= 1e-9 * to.length() && ahead > 0.0 {
            out.push((at.into(), 0.0));
            heading = to.normalize().ok_or(k)?;
            at = q;
            continue;
        }
        // Left (anticlockwise) when the target is to the left.
        let s = if side >= 0.0 { 1.0 } else { -1.0 };
        let centre = at + heading.perpendicular() * (s * radius);
        let v = q - centre;
        if v.length() < radius * (1.0 + 1e-9) {
            return Err(k);
        }
        let tangent = v.angle() - s * (radius / v.length()).acos();
        let from = (at - centre).angle();
        let sweep = (s * (tangent - from)).rem_euclid(std::f64::consts::TAU);
        let touch = centre + Vec2::new(tangent.cos(), tangent.sin()) * radius;
        if sweep > 1e-9 {
            out.push((at.into(), s * (sweep / 4.0).tan()));
        }
        out.push((touch.into(), 0.0));
        heading = (q - touch).normalize().ok_or(k)?;
        at = q;
    }
    out.push((at.into(), 0.0));
    Ok(out)
}

/// The outline of the union of anticlockwise rings.
fn union(rings: Vec<Vec<[f64; 2]>>) -> Vec<Vec<[f64; 2]>> {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::float::simplify::SimplifyShape;
    rings.simplify_shape(FillRule::NonZero).into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn car() -> Vehicle {
        let unit = Unit { wheelbase: 2.7, front_overhang: 0.9, rear_overhang: 1.1, width: 1.8, track: 1.6 };
        Vehicle { lead: unit, trailers: Vec::new(), max_steer: 35f64.to_radians(), max_articulation: 1.2 }
    }

    /// A right-angle drive: a quarter turn at the radius, then straight.
    #[test]
    fn drive_round_a_corner() {
        let path = drive_through([0.0, 0.0], [1.0, 0.0], &[[10.0, 20.0]], 10.0).unwrap();
        assert_eq!(path.len(), 3);
        let (corner, bulge) = path[0];
        assert_eq!(corner, [0.0, 0.0]);
        assert!((bulge - (std::f64::consts::FRAC_PI_2 / 4.0).tan()).abs() < 1e-9);
        assert!((path[1].0[0] - 10.0).abs() < 1e-9 && (path[1].0[1] - 10.0).abs() < 1e-9);
        assert_eq!(drive_through([0.0, 0.0], [1.0, 0.0], &[[0.0, 5.0]], 10.0), Err(0));
    }

    /// Straight ahead the body sweeps a strip of its own width; round a
    /// circle the rear axle runs inside the front one, at the radius the
    /// geometry gives (√(R² − L²)), and the steering angle is asin(L / R).
    #[test]
    fn straight_and_circle() {
        let s = sweep(&[[0.0, 0.0], [50.0, 0.0]], &car(), 0.05, 0.0).unwrap();
        let ys: Vec<f64> = s.envelope.iter().flatten().map(|p| p[1]).collect();
        let (lo, hi) = ys.iter().fold((f64::MAX, f64::MIN), |(l, h), y| (l.min(*y), h.max(*y)));
        assert!((lo + 0.9).abs() < 1e-6 && (hi - 0.9).abs() < 1e-6);
        assert!(s.max_steer < 1e-9);

        let r = 12.0;
        let circle: Vec<[f64; 2]> = (0..=2000)
            .map(|i| {
                let a = i as f64 / 2000.0 * std::f64::consts::TAU * 1.5;
                [r * a.sin(), r - r * a.cos()]
            })
            .collect();
        let s = sweep(&circle, &car(), 0.02, 0.0).unwrap();
        let rear = s.wheel_tracks[2].len() - 1;
        let mid = |k: usize| Vec2::from(s.wheel_tracks[k][rear]).lerp(Vec2::from(s.wheel_tracks[k + 1][rear]), 0.5);
        let radius = (mid(2) - Vec2::new(0.0, r)).length();
        assert!((radius - (r * r - 2.7 * 2.7).sqrt()).abs() < 0.05, "rear axle radius {radius}");
        assert!((s.max_steer - (2.7 / r).asin()).abs() < 0.01, "steer {}", s.max_steer.to_degrees());
        assert!(s.steer_exceeded.is_empty());
        // Tighter than the lock allows: one warning where it starts.
        let tight: Vec<[f64; 2]> = circle.iter().map(|p| [p[0] / 3.0, p[1] / 3.0]).collect();
        assert_eq!(sweep(&tight, &car(), 0.02, 0.0).unwrap().steer_exceeded.len(), 1);
    }
}
