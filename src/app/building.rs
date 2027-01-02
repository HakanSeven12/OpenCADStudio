//! The commands that build walls, doors, stairs, roofs and the other parts of a building
//! carried out: each [`SurfaceRequest`] written into the drawing as native records by the
//! codec, as one undo step.

use document::classes::aec::arch::{
    add_arch_objects, add_member_style, standard_style, ArchObject, ArchPlace, MassForm, MemberUse, NewArchObject, OpeningFill,
    WallSeat,
};
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};
use glam::{DVec2, DVec3};

use crate::app::OpenCADStudio;
use crate::entities::arch;
use crate::modules::surface::command::SurfaceRequest;
use crate::scene::ChangeKind;

type New = (ArchObject, ArchPlace);

pub(super) fn stored(p: DVec3) -> Vector3 {
    Vector3::new(p.x, p.y, p.z)
}

pub(super) fn flat(p: DVec2) -> Vector2 {
    Vector2::new(p.x, p.y)
}

/// The place at `origin` whose axes run along `x` and, upright to it, `z`.
pub(super) fn place(origin: DVec3, x: DVec3, z: DVec3) -> ArchPlace {
    ArchPlace { origin: stored(origin), x_axis: stored(x), y_axis: stored(z.cross(x)), z_axis: stored(z) }
}

/// The level place at `origin`, its X axis towards `to`.
fn towards(origin: DVec3, to: DVec3) -> Option<(ArchPlace, f64)> {
    let way = (to - origin).truncate();
    let x = way.try_normalize()?.extend(0.0);
    Some((place(origin, x, DVec3::Z), way.length()))
}

/// The place of an outline at its first corner, and its corners from there.
pub(super) fn outlined(points: &[DVec3], height: f64) -> Result<(ArchPlace, Vec<DVec2>), String> {
    let first = *points.first().ok_or_else(few_points)?;
    let mut corners: Vec<DVec2> = points.iter().map(|p| (*p - first).truncate()).collect();
    corners.dedup_by(|a, b| a.distance(*b) < 1e-9);
    if corners.len() > 1 && corners.last().is_some_and(|last| last.length() < 1e-9) {
        corners.pop();
    }
    if corners.len() < 3 {
        return Err(few_points());
    }
    let area: f64 = (0..corners.len()).map(|i| corners[i].perp_dot(corners[(i + 1) % corners.len()])).sum();
    if area == 0.0 {
        return Err(few_points());
    }
    if area < 0.0 {
        corners.reverse();
    }
    Ok((place(first + DVec3::Z * height, DVec3::X, DVec3::Z), corners))
}

pub(super) fn few_points() -> String {
    crate::t!("The points are too few or too close together.").into_owned()
}

/// The corners of a closed line or polyline, without its arcs.
fn section(entity: &EntityType) -> Result<Vec<DVec2>, String> {
    let points = super::civil::vertices(entity)?;
    let points: Vec<DVec3> = points.iter().map(|(p, _)| DVec3::new(p.x, p.y, 0.0)).collect();
    let closed = points.first().zip(points.last()).is_some_and(|(a, b)| a.distance(*b) < 1e-9);
    if !closed {
        return Err(few_points());
    }
    let (_, corners) = outlined(&points, 0.0)?;
    let low = corners.iter().copied().fold(DVec2::INFINITY, DVec2::min);
    let high = corners.iter().copied().fold(DVec2::NEG_INFINITY, DVec2::max);
    Ok(corners.into_iter().map(|p| p - (low + high) / 2.0).collect())
}

/// The lines of a grid `count` bays of `bay` wide.
fn bays(bay: f64, count: f64) -> Vec<f64> {
    (0..=count.round().clamp(1.0, 1000.0) as usize).map(|k| k as f64 * bay).collect()
}

/// The lines of a grid with the bay widths typed in `text`.
fn typed_bays(text: Option<&str>, metre: f64) -> Result<Vec<f64>, String> {
    let Some(text) = text else { return Ok(bays(6.0 * metre, 3.0)) };
    let mut lines = vec![0.0];
    for word in text.split_whitespace() {
        let bay = crate::entities::common::parse_typed_length(word).filter(|bay| bay.is_finite() && *bay > 0.0);
        let bay = bay.ok_or_else(|| crate::t!("One of the values is out of range.").into_owned())?;
        lines.push(lines[lines.len() - 1] + bay);
    }
    Ok(lines)
}

impl OpenCADStudio {
    /// Carries out a command that builds parts of a building.
    pub(super) fn building(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let document = &self.tabs[i].scene.session.document;
        let metre = 1.0 / crate::entities::civil::metres_per_unit(document);
        if let Some(done) = self.building_section(i, req, metre) {
            return done;
        }
        let document = &self.tabs[i].scene.session.document;
        let size = |key: &str| {
            let value = req.value(key, 0.0);
            if value > 0.0 { Ok(value) } else { Err(crate::t!("One of the values is out of range.").into_owned()) }
        };
        let points = &req.points[..];
        let pair = || points.first().copied().zip(points.get(1).copied()).ok_or_else(few_points);
        // What runs from each picked point to the next.
        let chain = |lift: f64, make: &dyn Fn(f64) -> ArchObject| {
            let runs = points.windows(2).filter_map(|ends| towards(ends[0] + DVec3::Z * lift, ends[1]));
            let made: Vec<New> = runs.map(|(place, length)| (make(length), place)).collect();
            if made.is_empty() { Err(few_points()) } else { Ok(made) }
        };
        let corners = |ring: Vec<DVec2>| ring.into_iter().map(flat).collect::<Vec<_>>();
        let new: Vec<New> = match req.command {
            "WALLADD" => {
                let (width, height) = (size("width")?, size("height")?);
                chain(0.0, &|length| ArchObject::Wall { length, width, height })?
            }
            "CURTAINWALLADD" => {
                let height = size("height")?;
                chain(0.0, &|length| ArchObject::CurtainWall { length, height })?
            }
            "CWUNITADD" => {
                let (at, to) = pair()?;
                let object = ArchObject::CurtainWallUnit { width: size("width")?, height: size("height")? };
                vec![(object, towards(at, to).ok_or_else(few_points)?.0)]
            }
            "DOORADD" => return self.add_openings(i, req, metre, OpeningFill::Door),
            "DOORWINASSEMBLYADD" => return self.add_openings(i, req, metre, OpeningFill::Assembly),
            "OPENINGADD" => return self.add_openings(i, req, metre, OpeningFill::Nothing),
            "WINDOWADD" => return self.add_openings(i, req, metre, OpeningFill::Window),
            "CORNERWINDOWADD" => return self.add_openings(i, req, metre, OpeningFill::CornerWindow),
            "ROOFADD" => {
                let slope = req.value("slope", 30.0);
                if !(0.0..=80.0).contains(&slope) {
                    return Err(crate::t!("One of the values is out of range.").into_owned());
                }
                let (place, ring) = outlined(points, 0.0)?;
                let object = ArchObject::Roof {
                    outline: corners(ring),
                    thickness: size("thickness")?,
                    slope: slope.to_radians(),
                    plate: req.value("height", 0.0),
                    overhang: req.value("overhang", 0.0).max(0.0),
                };
                vec![(object, place)]
            }
            "ROOFSLABADD" => {
                let slope = req.value("slope", 30.0);
                if !(0.0..=80.0).contains(&slope) {
                    return Err(crate::t!("One of the values is out of range.").into_owned());
                }
                let (place, ring) = outlined(points, req.value("height", 0.0))?;
                // It rises from its first side; the outline is the one seen from above.
                let first = DVec3::new(place.origin.x, place.origin.y, place.origin.z);
                let foot = ring[0];
                let along = (ring[1] - foot).try_normalize().ok_or_else(few_points)?;
                let (sin, cos) = slope.to_radians().sin_cos();
                let x = along.extend(0.0);
                let up = along.perp().extend(0.0) * cos + DVec3::Z * sin;
                let tilted = ring.iter().map(|p| {
                    let p = *p - foot;
                    DVec2::new(p.dot(along), p.dot(along.perp()) / cos)
                });
                let outline = corners(tilted.collect());
                vec![(
                    ArchObject::RoofSlab { outline, thickness: size("thickness")? },
                    self::place(first + foot.extend(0.0), x, x.cross(up)),
                )]
            }
            "SLABADD" => {
                let (place, ring) = outlined(points, 0.0)?;
                vec![(ArchObject::Slab { outline: corners(ring), thickness: size("thickness")? }, place)]
            }
            "STAIRADD" => {
                let (at, to) = pair()?;
                let height = size("height")?;
                // Risers as near to 17.5 cm as whole steps allow.
                let risers = (height / (0.175 * metre)).round().clamp(2.0, 500.0) as i32;
                let object = ArchObject::Stair { width: size("width")?, height, tread: size("tread")?, risers };
                vec![(object, towards(at, to).ok_or_else(few_points)?.0)]
            }
            "STAIRTOWERGENERATE" => {
                let (floors, height) = (req.value("floors", 2.0).round(), size("height")?);
                if !(2.0..=200.0).contains(&floors) {
                    return Err(crate::t!("One of the values is out of range.").into_owned());
                }
                self.push_undo_snapshot(i, req.command);
                let up: Vec<_> = (1..floors as usize)
                    .map(|floor| crate::command::EntityTransform::Translate(DVec3::Z * height * floor as f64))
                    .collect();
                let made = self.tabs[i].scene.copy_entities_at_transforms(&req.objects[0], &up);
                self.tabs[i].dirty = true;
                return Ok(crate::tf!("{} object(s) created.", made.len()).into_owned());
            }
            "RAILINGADD" => {
                let first = *points.first().ok_or_else(few_points)?;
                let mut path: Vec<DVec2> = points.iter().map(|p| (*p - first).truncate()).collect();
                path.dedup_by(|a, b| a.distance(*b) < 1e-9);
                if path.len() < 2 {
                    return Err(few_points());
                }
                vec![(ArchObject::Railing { path: corners(path) }, place(first, DVec3::X, DVec3::Z))]
            }
            "SPACEADD" => {
                let (place, ring) = outlined(points, 0.0)?;
                let name = req.text("name").map_or_else(|| crate::t!("Room").into_owned(), str::to_owned);
                vec![(ArchObject::Space { outline: corners(ring), height: size("height")?, name }, place)]
            }
            "SPACEAUTOGENERATE" => {
                let sources = self.room_sources(i);
                let mut made = Vec::new();
                for (k, at) in points.iter().enumerate() {
                    let xy = [at.x, at.y];
                    let faces = crate::scene::boundary_faces_around(&sources, xy, 0.0);
                    let rings = crate::modules::draw::draw::hatch::resolve_hatch_rings(&faces, xy);
                    let ring = rings.and_then(|rings| rings.into_iter().next());
                    let ring = ring.ok_or_else(|| crate::t!("No closed area was found around the point.").into_owned())?;
                    let ring: Vec<DVec3> = ring.iter().map(|p| DVec3::new(p[0], p[1], at.z)).collect();
                    let (place, ring) = outlined(&ring, 0.0)?;
                    let name = format!("{} {}", crate::t!("Room"), k + 1);
                    made.push((ArchObject::Space { outline: corners(ring), height: size("height")?, name }, place));
                }
                made
            }
            "ZONEADD" => {
                let at = *points.first().ok_or_else(few_points)?;
                let name = req.text("name").unwrap_or_default().to_owned();
                vec![(ArchObject::Zone { name, spaces: req.objects[0].clone() }, place(at, DVec3::X, DVec3::Z))]
            }
            "COLUMNGRIDADD" | "CUSTOMGRIDADD" => {
                let at = *points.first().ok_or_else(few_points)?;
                let (x, y) = if req.command == "COLUMNGRIDADD" {
                    (bays(size("x_bay")?, size("x_count")?), bays(size("y_bay")?, size("y_count")?))
                } else {
                    (typed_bays(req.text("x_bays"), metre)?, typed_bays(req.text("y_bays"), metre)?)
                };
                vec![(ArchObject::ColumnGrid { x, y }, place(at, DVec3::X, DVec3::Z))]
            }
            "CUSTOMGRIDCONVERT" => vec![self.grid_from_lines(i, &req.objects[0])?],
            "CEILINGGRIDADD" => {
                let (from, to) = pair()?;
                let (low, high) = (from.min(to), from.max(to));
                let (bay, size) = (size("x_bay")?, high - low);
                let lines = |size: f64| {
                    let count = (size / bay + 1e-6).floor();
                    (1.0..=1000.0).contains(&count).then(|| bays(bay, count))
                };
                let (x, y) = lines(size.x)
                    .zip(lines(size.y))
                    .ok_or_else(|| crate::t!("One of the values is out of range.").into_owned())?;
                let at = DVec3::new(low.x, low.y, from.z + req.value("elevation", 0.0));
                vec![(ArchObject::CeilingGrid { x, y }, place(at, DVec3::X, DVec3::Z))]
            }
            "COLUMNADD" | "CUSTOMCOLUMNADD" => {
                let object = ArchObject::Member { length: size("height")?, role: MemberUse::Column };
                // Along the column up, its section in the plan as drawn.
                points.iter().map(|at| (object.clone(), place(*at, DVec3::Z, DVec3::Y))).collect()
            }
            "BEAMADD" => {
                let lift = req.value("elevation", 0.0);
                chain(lift, &|length| ArchObject::Member { length, role: MemberUse::Beam })?
            }
            "BRACEADD" => {
                let (from, to) = pair()?;
                let from = from + DVec3::Z * req.value("start_elevation", 0.0);
                let to = to + DVec3::Z * req.value("elevation", 0.0);
                let x = (to - from).try_normalize().ok_or_else(few_points)?;
                let side = DVec3::Z.cross(x).try_normalize().unwrap_or(DVec3::Y);
                let object = ArchObject::Member { length: from.distance(to), role: MemberUse::Brace };
                vec![(object, place(from, x, x.cross(side)))]
            }
            "MASSELEMENTADD" => {
                let at = *points.first().ok_or_else(few_points)?;
                let (width, depth, height, radius) = (size("width"), size("depth"), size("height"), size("radius"));
                let shape = crate::modules::arch::MASS_SHAPES.get(req.value("shape", 0.0) as usize);
                let form = match shape.map_or("BOX", |shape| shape.1) {
                    "PYRAMID" => MassForm::Pyramid { width: width?, depth: depth?, height: height? },
                    "CYLINDER" => MassForm::Cylinder { radius: radius?, height: height? },
                    "RIGHTTRIANGLE" => MassForm::RightTriangle { width: width?, depth: depth?, height: height? },
                    "ISOSCELESTRIANGLE" => MassForm::IsoscelesTriangle { width: width?, depth: depth?, height: height? },
                    "CONE" => MassForm::Cone { radius: radius?, height: height? },
                    "DOME" => MassForm::Dome { radius: radius? },
                    "SPHERE" => MassForm::Sphere { radius: radius? },
                    "BARRELVAULT" => MassForm::BarrelVault { radius: radius?, width: width? },
                    "GABLE" => {
                        let (height, rise) = (height?, size("rise")?);
                        if rise > height {
                            return Err(crate::t!("One of the values is out of range.").into_owned());
                        }
                        MassForm::Gable { width: width?, depth: depth?, height, rise }
                    }
                    "ARCH" => {
                        let (width, height, radius) = (width?, height?, radius?);
                        if radius * 2.0 > width || radius >= height {
                            return Err(crate::t!("One of the values is out of range.").into_owned());
                        }
                        MassForm::Arch { width, depth: depth?, radius, height }
                    }
                    _ => MassForm::Box { width: width?, depth: depth?, height: height? },
                };
                vec![(ArchObject::Mass(form), place(at, DVec3::X, DVec3::Z))]
            }
            "DRAPEADD" => return self.add_drape(i, req, size("thickness")?),
            _ => return Err(req.command.to_string()),
        };
        if new.is_empty() {
            return Ok(String::new());
        }
        let outline = match req.command {
            "CUSTOMCOLUMNADD" => {
                let source = req.objects[0].first().and_then(|source| document.get_entity(*source));
                Some(section(source.ok_or_else(few_points)?)?)
            }
            _ => None,
        };
        self.push_undo_snapshot(i, req.command);
        let document = &mut self.tabs[i].scene.session.document;
        let style = match outline {
            Some(outline) => {
                let handle = document.header.handle_seed;
                let name = format!("{} {handle:X}", crate::t!("Custom Column"));
                Some(add_member_style(document, metre, &name, &corners(outline)).map_err(|error| error.to_string())?)
            }
            None => None,
        };
        self.add_building_parts(i, metre, new, style)
    }

    /// Adds `new` to the space worked in, inside an undo step already begun, and tells how many.
    pub(super) fn add_building_parts(&mut self, i: usize, metre: f64, new: Vec<New>, style: Option<Handle>) -> Result<String, String> {
        let added = self.place_building_parts(i, metre, new, style)?;
        Ok(crate::tf!("{} object(s) created.", added.len()).into_owned())
    }

    pub(super) fn place_building_parts(
        &mut self,
        i: usize,
        metre: f64,
        new: Vec<New>,
        style: Option<Handle>,
    ) -> Result<Vec<Handle>, String> {
        let scene = &mut self.tabs[i].scene;
        let owner = scene.current_layout_block_handle_pub();
        let new: Vec<NewArchObject> = new
            .into_iter()
            .map(|(object, place)| NewArchObject { object, place, style, identifier: ocs_session::block_authoring::new_guid() })
            .collect();
        let document = &mut scene.session.document;
        let added = add_arch_objects(document, metre, Some(owner), &new).map_err(|error| error.to_string())?;
        let neighbours = arch::redraw_neighbours(document, &added);
        let mut changes: Vec<_> = added.iter().map(|handle| (*handle, ChangeKind::Added)).collect();
        changes.extend(neighbours.changed().map(|handle| (handle, ChangeKind::Modified)));
        // The wall an opening is in shows the gap for it.
        for new in &new {
            if let ArchObject::Opening { seat: Some(seat), .. } = &new.object {
                changes.push((seat.wall, ChangeKind::Modified));
            }
        }
        scene.bump_entities(&changes);
        self.tabs[i].dirty = true;
        Ok(added)
    }

    /// Doors, windows and openings where walls were picked.
    fn add_openings(&mut self, i: usize, req: &SurfaceRequest, metre: f64, fill: OpeningFill) -> Result<String, String> {
        let (width, height, sill) = (req.value("width", 0.0), req.value("height", 0.0), req.value("sill", 0.0));
        if !(width > 0.0 && height > 0.0 && sill >= 0.0) {
            return Err(crate::t!("One of the values is out of range.").into_owned());
        }
        self.push_undo_snapshot(i, req.command);
        let document = &mut self.tabs[i].scene.session.document;
        let object = ArchObject::Opening { fill, width, height, seat: None };
        let style = standard_style(document, metre, &object).map_err(|error| error.to_string())?;
        let mut new = Vec::new();
        for (wall, at) in &req.picks[0] {
            let at_end = fill == OpeningFill::CornerWindow;
            let seat = arch::seat_at(document, *wall, *at, DVec2::new(width, height), sill, style, at_end)
                .ok_or_else(|| crate::t!("The wall is too small for the opening.").into_owned())?;
            let place = ArchPlace { origin: stored(seat.origin), x_axis: stored(seat.x), y_axis: stored(seat.y), z_axis: stored(seat.z) };
            let seat = WallSeat { wall: *wall, along: seat.along, sill, reversed: false, flipped: seat.flipped };
            new.push((ArchObject::Opening { fill, width, height, seat: Some(seat) }, place));
        }
        self.add_building_parts(i, metre, new, style)
    }

    /// What encloses the rooms of the space worked in: its walls, whole as if
    /// they had no doors, and its lines.
    fn room_sources(&self, i: usize) -> rustc_hash::FxHashMap<Handle, crate::scene::BoundarySource> {
        let scene = &self.tabs[i].scene;
        let document = &scene.session.document;
        let plane = crate::entities::transform::WorkingPlane::default();
        let mut sources = scene.boundary_sources_on_plane(plane, 1e-6);
        sources.retain(|handle, _| document.get_entity(*handle).is_some_and(|entity| arch::class(entity).is_none()));
        let owner = scene.current_layout_block_handle_pub();
        for entity in document.entities().filter(|entity| entity.common().owner_handle == owner) {
            let Some(outline) = arch::wall_outline(entity) else { continue };
            let n = outline.len();
            let side = |k: usize| ocs_geom::geom2d::Line {
                start: outline[k].truncate().to_array(),
                end: outline[(k + 1) % n].truncate().to_array(),
            };
            let source = crate::scene::BoundarySource { segments: (0..n).map(side).collect(), curves: Vec::new() };
            sources.insert(entity.common().handle, source);
        }
        sources
    }

    /// The grid whose lines are the straight lines among `handles`, which run
    /// two ways at right angles.
    fn grid_from_lines(&self, i: usize, handles: &[Handle]) -> Result<New, String> {
        let document = &self.tabs[i].scene.session.document;
        let mut lines: Vec<[DVec3; 2]> = Vec::new();
        for entity in handles.iter().filter_map(|handle| document.get_entity(*handle)) {
            let points = super::civil::vertices(entity)?;
            let at = |p: &Vector3| DVec3::new(p.x, p.y, p.z);
            lines.extend(points.windows(2).map(|ends| [at(&ends[0].0), at(&ends[1].0)]));
        }
        let wrong = || crate::t!("The lines must run two ways at right angles.").into_owned();
        let [from, to] = *lines.first().ok_or_else(wrong)?;
        let mut x = (to - from).truncate().try_normalize().ok_or_else(wrong)?;
        // The X axis runs along the more level of the two ways.
        if x.x.abs() < x.y.abs() {
            x = -x.perp();
        }
        if x.x < 0.0 {
            x = -x;
        }
        let y = x.perp();
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        for [a, b] in &lines {
            let (a, b) = (a.truncate(), b.truncate());
            let way = (b - a).normalize_or_zero();
            if way.dot(y).abs() > 1.0 - 1e-6 {
                xs.push(a.dot(x));
            } else if way.dot(x).abs() > 1.0 - 1e-6 {
                ys.push(a.dot(y));
            } else {
                return Err(wrong());
            }
        }
        let origin = |lines: &mut Vec<f64>| {
            lines.sort_by(f64::total_cmp);
            let first = *lines.first()?;
            let size = lines.last()? - first;
            lines.dedup_by(|a, b| (*a - *b).abs() <= 1e-6 * size);
            lines.iter_mut().for_each(|at| *at -= first);
            (lines.len() > 1).then_some(first)
        };
        let (x0, y0) = (origin(&mut xs).ok_or_else(wrong)?, origin(&mut ys).ok_or_else(wrong)?);
        let at = (x * x0 + y * y0).extend(from.z);
        Ok((ArchObject::ColumnGrid { x: xs, y: ys }, place(at, x.extend(0.0), DVec3::Z)))
    }

    /// The ground over contour lines, as a mesh: the native form of a drape
    /// holds a body whose layout is not known.
    fn add_drape(&mut self, i: usize, req: &SurfaceRequest, thickness: f64) -> Result<String, String> {
        let document = &self.tabs[i].scene.session.document;
        let mut points = Vec::new();
        for entity in req.objects[0].iter().filter_map(|handle| document.get_entity(*handle)) {
            points.extend(super::civil::vertices(entity)?.iter().map(|(p, _)| DVec3::new(p.x, p.y, p.z)));
        }
        let mesh = arch::draped(&points, thickness).ok_or_else(few_points)?;
        self.push_undo_snapshot(i, req.command);
        self.tabs[i].scene.add_entity(EntityType::Mesh(Box::new(mesh)));
        self.tabs[i].dirty = true;
        Ok(crate::tf!("{} object(s) created.", 1).into_owned())
    }
}
