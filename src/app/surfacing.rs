//! The surface modelling commands carried out: what each [`SurfaceRequest`] asks, done with
//! Solidcore through [`ocs_solid::surfacing`], its results added to the drawing or put in place
//! of the objects they change, as one undo step.

use document::entities::{Surface, SurfaceKind};
use document::{EntityType, Handle};
use glam::DVec3;
use iced::Task;
use ocs_solid::model::Brep;
use ocs_geom::space::{NurbsCurve3, Plane, PlanarCurve};
use ocs_solid::surfacing::{self, Span};
use solidcore_record::brep as r;

use crate::app::{Message, OpenCADStudio};
use crate::modules::surface::command::SurfaceRequest;
pub(crate) use crate::modules::surface::{modeling_mode, set_modeling_mode};

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["SURFACEMODELINGMODE"]));

/// How closely surfaces are fitted to the curves they are made through, mm.
const TOLERANCE: f64 = 1e-3;

fn new_surface_kind() -> SurfaceKind {
    if modeling_mode() == 1 {
        SurfaceKind::Nurb
    } else {
        SurfaceKind::Generic
    }
}

fn v3(v: &document::types::Vector3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

/// A curve lying in `plane`, as record curve spans (one per segment of a polyline with arcs).
fn planar_record_curves(planar: &PlanarCurve) -> Option<Vec<Span>> {
    use ocs_geom::geom2d::Curve as C;
    let plane = planar.plane;
    let lift = |p: [f64; 2]| plane.point_at(p);
    let unit = |v: [f64; 3]| {
        let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        (length > 0.0).then(|| v.map(|x| x / length))
    };
    let circle = |centre: [f64; 2], radius: f64, from: f64, to: f64| -> Option<Span> {
        let frame = r::Frame { origin: lift(centre), x_axis: unit(plane.x_axis)?, y_axis: unit(plane.y_axis)? };
        Some((r::Curve::Circle { frame, radius }, [from, to]))
    };
    let line = |a: [f64; 2], b: [f64; 2]| (r::Curve::Line { start: lift(a), end: lift(b) }, [0.0, 1.0]);
    Some(match &planar.curve {
        C::Line(l) => vec![line(l.start, l.end)],
        C::Circle(c) => vec![circle(c.centre, c.radius, 0.0, std::f64::consts::TAU)?],
        C::Arc(a) => vec![circle(a.centre, a.radius, a.start_angle, a.start_angle + a.sweep())?],
        C::Ellipse(e) => {
            let el = &e.ellipse;
            let frame = r::Frame {
                origin: lift(el.centre),
                x_axis: unit(plane.vector_at(el.major_axis))?,
                y_axis: unit(plane.vector_at(el.minor_axis()))?,
            };
            let mut to = e.end_parameter;
            while to <= e.start_parameter {
                to += std::f64::consts::TAU;
            }
            let curve = r::Curve::Ellipse { frame, radii: [el.major_radius, el.minor_radius] };
            vec![(curve, [e.start_parameter, to])]
        }
        C::Polyline(p) => {
            let n = p.vertices.len();
            let segments = if p.closed { n } else { n.saturating_sub(1) };
            if p.vertices.iter().take(segments).all(|v| v.bulge.abs() < 1e-12) {
                let mut points: Vec<[f64; 3]> = p.vertices.iter().map(|v| lift(v.position)).collect();
                if p.closed {
                    points.push(lift(p.vertices.first()?.position));
                }
                return Some(vec![surfacing::whole(r::Curve::Polyline { points })]);
            }
            let mut out = Vec::new();
            for i in 0..segments {
                let a = p.vertices[i].position;
                let b = p.vertices[(i + 1) % n].position;
                match p.segment_arc(i) {
                    Some(arc) => {
                        let (from, to) = if arc.sweep >= 0.0 {
                            (arc.start_angle, arc.start_angle + arc.sweep)
                        } else {
                            (arc.end_angle, arc.end_angle - arc.sweep)
                        };
                        out.push(circle(arc.center, arc.radius, from, to)?);
                    }
                    None => out.push(line(a, b)),
                }
            }
            out
        }
        C::Nurbs(n) => {
            let lifted = NurbsCurve3::new(
                n.degree(),
                n.control_points().iter().map(|p| lift(*p)).collect(),
                n.knots().to_vec(),
                Some(n.weights().to_vec()),
            )?;
            vec![surfacing::whole(surfacing::record_nurbs(&lifted))]
        }
        _ => return None,
    })
}

/// A drawing curve as record curve spans.
fn entity_record_curves(entity: &EntityType) -> Option<Vec<Span>> {
    match entity {
        EntityType::Line(l) => Some(vec![(r::Curve::Line { start: v3(&l.start), end: v3(&l.end) }, [0.0, 1.0])]),
        EntityType::Spline(s) if s.control_points.len() > s.degree.max(1) as usize => {
            let points: Vec<[f64; 3]> = s.control_points.iter().map(v3).collect();
            let weights = (s.weights.len() == points.len()).then(|| s.weights.clone());
            let curve = NurbsCurve3::new(s.degree.max(1) as usize, points, s.knots.clone(), weights)?;
            Some(vec![surfacing::whole(surfacing::record_nurbs(&curve))])
        }
        // A spline held by the points it passes through.
        EntityType::Spline(s) => {
            Some(vec![surfacing::whole(surfacing::record_nurbs(&crate::entities::spline::fit_nurbs3(s)?))])
        }
        EntityType::Polyline3D(p) => {
            let mut points: Vec<[f64; 3]> = p.vertices.iter().map(|v| v3(&v.position)).collect();
            if p.flags.closed {
                points.push(*points.first()?);
            }
            (points.len() >= 2).then(|| vec![surfacing::whole(r::Curve::Polyline { points })])
        }
        _ => planar_record_curves(&crate::entities::curve::entity_curve(entity)?),
    }
}

impl OpenCADStudio {
    /// The B-rep of a surface, solid or region.
    pub(super) fn surfacing_body(&mut self, i: usize, handle: Handle) -> Option<Brep> {
        self.tabs[i].scene.restore_solid_models(&[handle]);
        if let Some(body) = self.tabs[i].scene.models.solid_models.get(&handle) {
            return Some(body.clone());
        }
        match self.tabs[i].scene.session.document.get_entity(handle)? {
            EntityType::Surface(surface) => crate::scene::convert::solid3d_tess::surface_record(surface),
            _ => None,
        }
    }

    /// The record curves of the drawing curves `handles`, each object's on its own.
    fn surfacing_curves(&self, i: usize, handles: &[Handle]) -> Result<Vec<Vec<Span>>, String> {
        handles
            .iter()
            .map(|h| {
                self.tabs[i]
                    .scene
                    .session.document
                    .get_entity(*h)
                    .and_then(entity_record_curves)
                    .ok_or_else(|| crate::t!("An object is not a curve these surfaces are made through.").into_owned())
            })
            .collect()
    }

    /// `body` as a new surface entity of `kind`.
    fn surfacing_add_surface(&mut self, body: Brep, kind: SurfaceKind) -> Handle {
        self.add_surface_model(EntityType::Surface(Box::new(Surface::new(kind))), body)
    }

    /// `body` in place of the B-rep of `handle`, the entity a surface of `kind` where given.
    fn surfacing_replace(&mut self, i: usize, handle: Handle, body: Brep, kind: Option<SurfaceKind>) -> bool {
        let Some(display) = self.tabs[i]
            .scene
            .prepare_solid_model_display(handle, &body)
            .filter(|display| display.0.complete)
        else {
            return false;
        };
        let Some(entity) = self.tabs[i].scene.session.document.get_entity(handle).cloned() else {
            return false;
        };
        let Some(mut entity) = super::model_ops::entity_with_boolean_body(entity, &body) else {
            return false;
        };
        if let (Some(kind), EntityType::Surface(surface)) = (kind, &mut entity) {
            // The subtype data goes with the kind: a NURBSURFACE record written with another
            // kind's data cannot be read back.
            surface.kind = kind;
            surface.surface_data = Surface::new(kind).surface_data;
        }
        if !self.tabs[i].scene.update_entity(entity) {
            return false;
        }
        self.tabs[i].scene.register_prepared_solid_model(handle, body, display);
        self.tabs[i].dirty = true;
        true
    }

    /// The edge of `handle`'s body nearest `point`.
    fn surfacing_edge(&mut self, i: usize, handle: Handle, point: DVec3) -> Option<(Brep, u32)> {
        let body = self.surfacing_body(i, handle)?;
        let edge = crate::scene::model::solid_model::nearest_edge(&body, point.to_array())?;
        Some((body, edge))
    }

    /// The face of `handle`'s body at `point` (its only face for a one-face surface).
    pub(super) fn surfacing_face(&mut self, i: usize, handle: Handle, point: DVec3) -> Option<(Brep, u32)> {
        let body = self.surfacing_body(i, handle)?;
        let face = ocs_solid::model::face_at_point(&body, point.to_array(), f64::INFINITY)
            .or_else(|| (body.faces.len() == 1).then_some(0))?;
        Some((body, face))
    }

    /// The UCS z axis: the direction curves are projected along.
    fn surfacing_ucs_z(&self, i: usize) -> DVec3 {
        match self.tabs[i].active_ucs.as_ref() {
            Some(ucs) => super::helpers::ucs_z_axis(ucs),
            None => DVec3::Z,
        }
    }

    /// Carries out a surface command.
    pub(super) fn handle_surfacing(&mut self, request: SurfaceRequest) -> Task<Message> {
        let i = self.active_tab;
        // The command has gathered all it asks: it ends here, as THICKEN's does.
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        let name = request.command;
        let outcome = if crate::modules::civil::COMMANDS.contains(&name) {
            self.civil(i, &request)
        } else if crate::modules::arch::COMMANDS.contains(&name) {
            self.building(i, &request)
        } else if super::toolset_parts::is_toolset_command(name) {
            self.toolset_part(i, &request)
        } else if super::meshing::is_mesh_command(name) {
            self.meshing(i, &request)
        } else {
            self.surfacing(i, &request)
        };
        match outcome {
            Ok(message) => {
                if !message.is_empty() {
                    self.command_line.push_output(&message);
                }
            }
            Err(error) => self.command_line.push_error(&format!("{name}: {error}")),
        }
        self.refresh_properties();
        Task::none()
    }

    /// CVREBUILD of splines: each one refitted with the number of control
    /// vertices and the degree asked for, in its place or beside it; the
    /// values become REBUILD2DCV, REBUILD2DDEGREE and REBUILD2DOPTION.
    fn rebuild_splines(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let count = req.value("cv_count", 6.0).round().clamp(2.0, 1000.0) as usize;
        let degree = req.value("degree", 3.0).round().clamp(1.0, 11.0) as usize;
        let delete = req.value("delete", 1.0) >= 0.5;
        if count <= degree {
            return Err(format!("a degree {degree} spline needs at least {} control vertices", degree + 1));
        }
        let document = &self.tabs[i].scene.session.document;
        let mut made = Vec::new();
        let mut worst = 0.0_f64;
        for handle in &req.objects[0] {
            let Some(EntityType::Spline(spline)) = document.get_entity(*handle) else {
                continue;
            };
            let curve = crate::entities::spline::nurbs3(spline).ok_or("a spline could not be read")?;
            let (rebuilt, moved) = curve.rebuilt(degree, count).ok_or("a spline could not be rebuilt")?;
            worst = worst.max(moved);
            let mut new = spline.clone();
            crate::entities::spline::replace_with_nurbs(&mut new, &rebuilt);
            new.fit_points.clear();
            new.weights.clear();
            new.flags.rational = false;
            made.push(new);
        }
        self.prefs.rebuild_2d_cv = count as i16;
        self.prefs.rebuild_2d_degree = degree as i16;
        self.prefs.rebuild_2d_option = i16::from(delete);
        self.save_config();
        self.push_undo_snapshot(i, req.command);
        for mut spline in made {
            if delete {
                self.tabs[i].scene.update_entity(EntityType::Spline(spline));
            } else {
                let common = &mut spline.common;
                common.handle = Handle::NULL;
                common.reactors.clear();
                common.xdictionary_handle = None;
                common.extended_data = Default::default();
                self.commit_entity_handle_preserve_style(EntityType::Spline(spline));
            }
        }
        self.tabs[i].dirty = true;
        Ok(crate::tf!("Rebuilt; the curve moved at most {}.", crate::entities::common::format_length(worst)).into_owned())
    }

    /// PLANESURF.
    fn planar_surfaces(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let name = req.command;
        let mut bodies = Vec::new();
        if req.points.len() == 2 {
            let z = self.surfacing_ucs_z(i);
            let (x, _) = crate::scene::view::transform::ocs_axes((z.x, z.y, z.z));
            let plane = Plane::orthonormal(req.points[0].to_array(), [x.0, x.1, x.2], z.to_array())
                .ok_or("no plane")?;
            let corner = plane.project(req.points[1].to_array()).ok_or("no plane")?;
            use ocs_geom::geom2d::{Curve, Line};
            let rect = [[0.0, 0.0], [corner[0], 0.0], corner, [0.0, corner[1]]];
            let loop_: Vec<Curve> = (0..4)
                .map(|k| Curve::Line(Line { start: rect[k], end: rect[(k + 1) % 4] }))
                .collect();
            bodies.push(ocs_solid::model::planar_region(plane, &[loop_]).ok_or("the corners make no area")?);
        } else {
            for handle in &req.objects[0] {
                let Some(planar) = self.tabs[i]
                    .scene
                    .session.document
                    .get_entity(*handle)
                    .and_then(crate::entities::curve::entity_curve)
                else {
                    continue;
                };
                if let Some(body) = ocs_solid::model::planar_region(planar.plane, &[vec![planar.curve.clone()]]) {
                    bodies.push(body);
                }
            }
        }
        if bodies.is_empty() {
            return Err(crate::t!("No closed planar objects to make planar surfaces of.").into_owned());
        }
        self.push_undo_snapshot(i, name);
        let count = bodies.len();
        for body in bodies {
            self.surfacing_add_surface(body, SurfaceKind::Plane);
        }
        Ok(crate::tf!("{count} planar surface(s) created.").into_owned())
    }

    /// SURFBLEND.
    fn blend_surfaces(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let name = req.command;
        let picked = |slot: usize| req.picks[slot].first().copied();
        let ((ha, pa), (hb, pb)) = (picked(0).ok_or("no first edge")?, picked(1).ok_or("no second edge")?);
        let (a, ea) = self.surfacing_edge(i, ha, pa).ok_or("the first pick is no surface edge")?;
        let (b, eb) = self.surfacing_edge(i, hb, pb).ok_or("the second pick is no surface edge")?;
        let continuity = req.value("continuity", 1.0).round().clamp(0.0, 2.0) as u8;
        let crown = (req.value("bulge", 0.5).clamp(0.0, 1.0) - 0.5) * 2.0;
        let body = surfacing::blend(&a, ea, &b, eb, [continuity; 2], [crown; 2])?;
        self.push_undo_snapshot(i, name);
        self.surfacing_add_surface(body, new_surface_kind());
        Ok(String::new())
    }

    /// SURFFILLET.
    fn fillet_surfaces(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let name = req.command;
        let picked = |slot: usize| req.picks[slot].first().copied();
        let ((ha, pa), (hb, pb)) = (picked(0).ok_or("no first surface")?, picked(1).ok_or("no second surface")?);
        let a = self.surfacing_body(i, ha).ok_or("the first pick is no surface")?;
        let b = self.surfacing_body(i, hb).ok_or("the second pick is no surface")?;
        let radius = req.value("radius", 1.0);
        let trim = req.value("trim", 1.0) >= 0.5;
        let picks = Some((pa.to_array(), pb.to_array()));
        let (fillet, trimmed) = surfacing::fillet(&a, &b, radius, trim, picks)?;
        self.push_undo_snapshot(i, name);
        self.surfacing_add_surface(fillet, new_surface_kind());
        if let Some((ta, tb)) = trimmed {
            self.surfacing_replace(i, ha, ta, None);
            self.surfacing_replace(i, hb, tb, None);
        }
        Ok(String::new())
    }

    /// SURFEXTEND.
    fn extend_surfaces(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let name = req.command;
        let distance = req.value("distance", 1.0);
        let stretch = req.value("stretch", 0.0) >= 0.5;
        let mut changed: Vec<(Handle, Brep)> = Vec::new();
        for (handle, point) in &req.picks[0] {
            let body = match changed.iter().position(|(h, _)| h == handle) {
                Some(k) => changed[k].1.clone(),
                None => self.surfacing_body(i, *handle).ok_or("a pick is no surface")?,
            };
            let edge = crate::scene::model::solid_model::nearest_edge(&body, point.to_array())
                .ok_or("a pick is no surface edge")?;
            let extended = surfacing::extend(&body, edge, distance, stretch)?;
            match changed.iter_mut().find(|(h, _)| h == handle) {
                Some(slot) => slot.1 = extended,
                None => changed.push((*handle, extended)),
            }
        }
        self.push_undo_snapshot(i, name);
        for (handle, body) in changed {
            self.surfacing_replace(i, handle, body, None);
        }
        Ok(String::new())
    }

    /// SURFTRIM.
    fn trim_surface(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let name = req.command;
        let picked = |slot: usize| req.picks[slot].first().copied();
        let (handle, point) = picked(0).ok_or("no area picked")?;
        if !req.objects[0].contains(&handle) {
            return Err(crate::t!("The area picked is not on a surface being trimmed.").into_owned());
        }
        let (body, face) = self.surfacing_face(i, handle, point).ok_or("the pick is no surface")?;
        let curves: Vec<Span> = self.surfacing_curves(i, &req.objects[1])?.into_iter().flatten().collect();
        let z = self.surfacing_ucs_z(i).to_array();
        // Projected onto the surface along the UCS z axis, or as they are where they lie on it.
        let on: Vec<Span> = match surfacing::project(&body, face, &curves, z) {
            Ok(projected) if !projected.is_empty() => projected,
            _ => curves,
        };
        let trimmed = surfacing::trim(&body, face, &on, point.to_array())?;
        self.push_undo_snapshot(i, name);
        self.surfacing_replace(i, handle, trimmed, None);
        Ok(String::new())
    }

    /// SURFSCULPT.
    fn sculpt_solid(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let name = req.command;
        let bodies: Vec<Brep> = req.objects[0]
            .iter()
            .map(|h| self.surfacing_body(i, *h).ok_or("an object is no surface"))
            .collect::<Result<_, _>>()?;
        let refs: Vec<&Brep> = bodies.iter().collect();
        let (body, closed) = surfacing::sew(&refs, TOLERANCE)?;
        if !closed {
            return Err(crate::t!("The surfaces do not enclose a volume.").into_owned());
        }
        self.push_undo_snapshot(i, name);
        let history = crate::scene::model::solid_history::brep_op(&body);
        self.add_solid_model(crate::modules::insert::solid3d_cmds::empty_solid3d(), body, history);
        Ok(String::new())
    }

    /// CONVTONURBS.
    fn convert_to_nurbs(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let name = req.command;
        let mut made: Vec<(Handle, Vec<Brep>)> = Vec::new();
        for handle in &req.objects[0] {
            let body = self.surfacing_body(i, *handle).ok_or("an object has no B-rep")?;
            made.push((*handle, surfacing::to_nurbs_sheets(&body)?));
        }
        self.push_undo_snapshot(i, name);
        let mut count = 0;
        for (handle, sheets) in made {
            for sheet in sheets {
                self.surfacing_add_surface(sheet, SurfaceKind::Nurb);
                count += 1;
            }
            self.tabs[i].scene.erase_entities(&[handle]);
        }
        Ok(crate::tf!("{count} NURBS surface(s) created.").into_owned())
    }

    /// CVADD and CVREMOVE.
    fn change_control_rows(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let name = req.command;
        let picked = |slot: usize| req.picks[slot].first().copied();
        let (handle, point) = picked(0).ok_or("no surface picked")?;
        let body = self.surfacing_body(i, handle).ok_or("the pick is no surface")?;
        let along_v = req.value("direction", 0.0) >= 0.5;
        let changed = if name == "CVADD" {
            surfacing::add_control_row(&body, point.to_array(), along_v)?
        } else {
            surfacing::remove_control_row(&body, along_v, TOLERANCE)?
        };
        self.push_undo_snapshot(i, name);
        self.surfacing_replace(i, handle, changed.clone(), Some(SurfaceKind::Nurb));
        if self.tabs[i].scene.control_net_shown(handle) {
            if let Ok(net) = surfacing::control_net(&changed) {
                self.tabs[i].scene.show_control_net(handle, &net);
            }
        }
        Ok(String::new())
    }

    /// CVREBUILD on surfaces.
    fn rebuild_surfaces(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let name = req.command;
        let counts = [req.value("u_count", 8.0), req.value("v_count", 8.0)].map(|c| c.round().max(2.0) as usize);
        let degrees = [req.value("u_degree", 3.0), req.value("v_degree", 3.0)].map(|d| d.round().clamp(1.0, 7.0) as usize);
        let spans = [0, 1].map(|k| counts[k].saturating_sub(degrees[k]).max(1));
        let mut made = Vec::new();
        let document = &self.tabs[i].scene.session.document;
        let surfaces: Vec<Handle> = (req.objects[0].iter().copied())
            .filter(|h| !matches!(document.get_entity(*h), Some(EntityType::Spline(_))))
            .collect();
        for handle in &surfaces {
            let body = self.surfacing_body(i, *handle).ok_or("an object is no surface")?;
            // Rebuilt to the net asked for however far that moves it; how far is said.
            let (rebuilt, moved) = surfacing::rebuild(&body, degrees, spans, 1e3)?;
            made.push((*handle, rebuilt, moved));
        }
        self.push_undo_snapshot(i, name);
        let mut worst = 0.0_f64;
        for (handle, body, moved) in made {
            worst = worst.max(moved);
            self.surfacing_replace(i, handle, body, Some(SurfaceKind::Nurb));
        }
        Ok(crate::tf!("Rebuilt; the surface moved at most {}.", crate::entities::common::format_length(worst)).into_owned())
    }

    /// PROJECTGEOMETRY.
    fn project_geometry(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let name = req.command;
        let picked = |slot: usize| req.picks[slot].first().copied();
        let (handle, point) = picked(0).ok_or("no target picked")?;
        let (body, face) = self.surfacing_face(i, handle, point).ok_or("the target is no surface or solid face")?;
        let curves: Vec<Span> = self.surfacing_curves(i, &req.objects[0])?.into_iter().flatten().collect();
        let direction = match req.value("project", 0.0) as i32 {
            1 => {
                let camera = self.tabs[i].scene.view_state.camera.borrow().clone();
                (camera.rotation * glam::Vec3::NEG_Z).as_dvec3()
            }
            2 => match req.points[..] {
                [from, to, ..] if from.distance(to) > 0.0 => to - from,
                _ => return Err(crate::t!("The two points must differ.").into_owned()),
            },
            _ => self.surfacing_ucs_z(i),
        }
        .to_array();
        let projected = surfacing::project(&body, face, &curves, direction)?;
        let entities: Vec<EntityType> = projected
            .iter()
            .filter_map(|(c, interval)| super::solid_edit_ops::curve_entity(c, *interval, DVec3::ZERO))
            .collect();
        if entities.is_empty() {
            return Err(crate::t!("Nothing projects onto the target.").into_owned());
        }
        self.push_undo_snapshot(i, name);
        // SURFACEAUTOTRIM: a surface loses the area the projected curves enclose.
        let trimmed = crate::modules::mesh::var("SURFACEAUTOTRIM") != 0.0
            && matches!(self.tabs[i].scene.session.document.get_entity(handle), Some(EntityType::Surface(_)))
            && {
                let middle = projected
                    .iter()
                    .filter_map(|(c, span)| ocs_solid::geometry::point_on(c, (span[0] + span[1]) / 2.0))
                    .fold((DVec3::ZERO, 0usize), |(sum, n), p| (sum + DVec3::from_array(p), n + 1));
                let inside = (middle.0 / middle.1.max(1) as f64).to_array();
                surfacing::trim(&body, face, &projected, inside)
                    .ok()
                    .is_some_and(|cut| self.surfacing_replace(i, handle, cut, None))
            };
        if trimmed {
            return Ok(crate::t!("The surface was trimmed by the projected curves.").into_owned());
        }
        let count = self.commit_new_curves(entities);
        Ok(crate::tf!("{count} curve(s) projected.").into_owned())
    }

    fn surfacing(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let name = req.command;
        let picked = |slot: usize| req.picks[slot].first().copied();
        let refused = |e: String| e;
        match name {
            "PLANESURF" => {
                self.planar_surfaces(i, req)
            }
            "SURFNETWORK" => {
                let us: Vec<Span> = self.surfacing_curves(i, &req.objects[0])?.into_iter().flatten().collect();
                let vs: Vec<Span> = self.surfacing_curves(i, &req.objects[1])?.into_iter().flatten().collect();
                let body = surfacing::network(&us, &vs).map_err(refused)?;
                self.push_undo_snapshot(i, name);
                self.surfacing_add_surface(body, new_surface_kind());
                Ok(String::new())
            }
            "SURFPATCH" => {
                let curves: Vec<Span> = self.surfacing_curves(i, &req.objects[0])?.into_iter().flatten().collect();
                let body = surfacing::patch(&curves).map_err(refused)?;
                self.push_undo_snapshot(i, name);
                self.surfacing_add_surface(body, new_surface_kind());
                Ok(String::new())
            }
            "SURFBLEND" => {
                self.blend_surfaces(i, req)
            }
            "SURFFILLET" => {
                self.fillet_surfaces(i, req)
            }
            "SURFEXTEND" => {
                self.extend_surfaces(i, req)
            }
            "SURFTRIM" => {
                self.trim_surface(i, req)
            }
            "SURFUNTRIM" => {
                let (handle, point) = picked(0).ok_or("no surface picked")?;
                let (body, face) = self.surfacing_face(i, handle, point).ok_or("the pick is no surface")?;
                let untrimmed = surfacing::untrim(&body, face, true).map_err(refused)?;
                self.push_undo_snapshot(i, name);
                self.surfacing_replace(i, handle, untrimmed, None);
                Ok(String::new())
            }
            "SURFOFFSET" => {
                let distance = req.value("distance", 1.0);
                let mut made = Vec::new();
                for handle in &req.objects[0] {
                    let body = self.surfacing_body(i, *handle).ok_or("an object is no surface")?;
                    made.push(surfacing::offset(&body, distance).map_err(refused)?);
                }
                self.push_undo_snapshot(i, name);
                for body in made {
                    self.surfacing_add_surface(body, new_surface_kind());
                }
                Ok(String::new())
            }
            "SURFSCULPT" => {
                self.sculpt_solid(i, req)
            }
            "SURFEXTRACTCURVE" => {
                let (handle, point) = picked(0).ok_or("no surface picked")?;
                let (body, face) = self.surfacing_face(i, handle, point).ok_or("the pick is no surface")?;
                let along_v = req.value("direction", 0.0) >= 0.5;
                let curve = surfacing::isoline(&body, face, point.to_array(), along_v).ok_or("no isoline through the point")?;
                let (a, b) = curve.domain();
                let entity = super::solid_edit_ops::curve_entity(&surfacing::record_nurbs(&curve), [a, b], DVec3::ZERO)
                    .ok_or("the isoline makes no curve")?;
                self.push_undo_snapshot(i, name);
                self.commit_new_curves(vec![entity]);
                Ok(String::new())
            }
            "CONVTONURBS" => {
                self.convert_to_nurbs(i, req)
            }
            "CVSHOW" => {
                for handle in &req.objects[0] {
                    if let Some(body) = self.surfacing_body(i, *handle) {
                        if let Ok(net) = surfacing::control_net(&body) {
                            self.tabs[i].scene.show_control_net(*handle, &net);
                        }
                    }
                }
                Ok(String::new())
            }
            "CVHIDE" => {
                self.tabs[i].scene.hide_control_nets();
                Ok(String::new())
            }
            "CVADD" | "CVREMOVE" => {
                self.change_control_rows(i, req)
            }
            "CVREBUILD" if req.objects[0].iter().all(|h| {
                matches!(self.tabs[i].scene.session.document.get_entity(*h), Some(EntityType::Spline(_)))
            }) =>
            {
                self.rebuild_splines(i, req)
            }
            "CVREBUILD" => {
                self.rebuild_surfaces(i, req)
            }
            "3DEDITBAR" => {
                let (handle, point) = picked(0).ok_or("no surface picked")?;
                let target = *req.points.first().ok_or("no new location")?;
                let body = self.surfacing_body(i, handle).ok_or("the pick is no surface")?;
                let moved = surfacing::drag_point(&body, point.to_array(), target.to_array()).map_err(refused)?;
                self.push_undo_snapshot(i, name);
                self.surfacing_replace(i, handle, moved, Some(SurfaceKind::Nurb));
                Ok(String::new())
            }
            "PROJECTGEOMETRY" => {
                self.project_geometry(i, req)
            }
            "OFFSETEDGE" => {
                let (handle, at) = picked(0).ok_or("no face picked")?;
                let through = *req.points.first().ok_or("no through point")?;
                self.offset_edge(i, handle, at, through, req.value("rounded", 0.0) != 0.0)
            }
            "EXTRACTINTERSECTIONS" => self.extract_intersections(i, &req.objects[0]),
            "ANALYSISZEBRA" | "ANALYSISCURVATURE" | "ANALYSISDRAFT" => {
                let mode = match name {
                    "ANALYSISZEBRA" => crate::scene::analysis::Mode::Zebra,
                    "ANALYSISCURVATURE" => crate::scene::analysis::Mode::Curvature,
                    _ => crate::scene::analysis::Mode::Draft,
                };
                let on = crate::scene::analysis::toggle(mode);
                self.tabs[i].scene.invalidate_solid_meshes();
                Ok(if on { crate::t!("Analysis on.").into_owned() } else { crate::t!("Analysis off.").into_owned() })
            }
            "ANALYSISOPTIONS" => {
                crate::scene::analysis::set_options(
                    req.values.get("stripes").copied(),
                    req.values.get("curvature").copied(),
                    req.values.get("draft_min").copied(),
                    req.values.get("draft_max").copied(),
                );
                self.tabs[i].scene.invalidate_solid_meshes();
                Ok(String::new())
            }
            _ => Err(crate::t!("Unknown surface command.").into_owned()),
        }
    }
}

impl OpenCADStudio {
    /// SURFACEMODELINGMODE asked for or set.
    fn set_modeling_mode_variable(&mut self, value: Option<&str>) -> Task<Message> {
        let ask = |app: &mut Self| {
            app.command_line.push_output(&crate::ui::command_line::value_prompt(
                "SURFACEMODELINGMODE",
                &modeling_mode().to_string(),
            ));
            app.pending.pending_setvar = Some("SURFACEMODELINGMODE".to_string());
        };
        match value.map(str::trim).filter(|v| !v.is_empty()) {
            None => ask(self),
            Some(v) => match v.parse::<i16>().ok().filter(|v| (0..=1).contains(v)) {
                Some(v) => set_modeling_mode(v),
                None => {
                    self.command_line.push_rejection("Requires 0 or 1 only.");
                    ask(self);
                }
            },
        }
        Task::none()
    }

    /// Starts a surface command, or sets SURFACEMODELINGMODE; `None` for any other command.
    pub(super) fn dispatch_surface(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let (verb, rest) = cmd.split_once(char::is_whitespace).unwrap_or((cmd, ""));
        let verb = verb.trim_start_matches(['_', '.', '\'']).to_ascii_uppercase();
        let rest = rest.trim();
        if verb == "SURFACEMODELINGMODE" {
            return Some(self.set_modeling_mode_variable(Some(rest).filter(|r| !r.is_empty())));
        }
        if verb == "SETVAR" {
            let (name, value) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            if name.eq_ignore_ascii_case("SURFACEMODELINGMODE") {
                return Some(self.set_modeling_mode_variable(Some(value)));
            }
            return None;
        }
        let name: &'static str = crate::modules::surface::COMMANDS
            .iter()
            .chain(crate::modules::civil::COMMANDS)
            .chain(crate::modules::arch::COMMANDS)
            .chain(crate::modules::mep::COMMANDS)
            .chain(crate::modules::mechanical::COMMANDS)
            .chain(crate::modules::plant::COMMANDS)
            .copied()
            .find(|c| *c == verb)?;
        let metre = 1.0 / crate::entities::civil::metres_per_unit(&self.tabs[i].scene.session.document);
        let building = crate::modules::arch::COMMANDS.contains(&name) || super::toolset_parts::is_toolset_command(name);
        if name == "MASSELEMENTADD" && crate::modules::arch::mass_shape(rest).is_none() {
            use crate::command::CadCommand;
            let command = crate::modules::mesh::ChooseCommand::mass();
            self.command_line.push_info(&command.prompt());
            self.tabs[i].active_cmd = Some(Box::new(command));
            return Some(Task::none());
        }
        let mut steps = crate::modules::surface::steps(name)
            .or_else(|| crate::modules::civil::steps(name))
            .or_else(|| crate::modules::arch::steps(name, rest, metre))
            .or_else(|| crate::modules::mep::steps(name, metre))
            .or_else(|| crate::modules::mechanical::steps(name, metre))
            .or_else(|| crate::modules::plant::steps(name, metre))?;
        // PROJECTGEOMETRY projects along the UCS z axis, the view direction, or two points.
        let project = match rest.to_ascii_uppercase().as_str() {
            "V" | "VIEW" => 1.0,
            "P" | "POINTS" => 2.0,
            _ => 0.0,
        };
        if name == "PROJECTGEOMETRY" && project == 2.0 {
            steps.push(crate::modules::surface::command::Step::Point { prompt: "Specify start point of direction:" });
            steps.push(crate::modules::surface::command::Step::Point { prompt: "Specify end point of direction:" });
        }
        let selected = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(handle, entity)| (handle, entity.clone()))
            .collect();
        let mut command = crate::modules::surface::command::SurfaceCommand::new(name, steps, selected).with_value("project", project);
        if name == "CVREBUILD" {
            command = command
                .with_value("cv_count", f64::from(self.prefs.rebuild_2d_cv))
                .with_value("degree", f64::from(self.prefs.rebuild_2d_degree))
                .with_value("delete", f64::from(self.prefs.rebuild_2d_option));
        }
        if building {
            command = command.building(metre);
            if let Some(shape) = crate::modules::arch::mass_shape(rest) {
                command = command.with_value("shape", shape as f64);
            }
        }
        if command.ready() {
            return Some(self.handle_surfacing(command.take_request()));
        }
        use crate::command::CadCommand;
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
        Some(Task::none())
    }
}

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 280,
    dispatch: |app, cmd, i| app.dispatch_surface(cmd, i),
});

#[cfg(test)]
mod curve_rebuild_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Spline;
    use document::types::Vector3;
    use document::{EntityType, Handle};

    /// A degree-3 spline on 21 control vertices along a quarter circle.
    fn dense_spline() -> Spline {
        let mut spline = Spline::new();
        spline.degree = 3;
        spline.control_points = (0..=20)
            .map(|k| {
                let a = k as f64 / 20.0 * std::f64::consts::FRAC_PI_2;
                Vector3::new(100.0 * a.cos(), 100.0 * a.sin(), 0.0)
            })
            .collect();
        let n = spline.control_points.len();
        spline.knots = (0..n + 4)
            .map(|k| (k.saturating_sub(3).min(n - 3)) as f64)
            .collect();
        spline
    }

    fn splines(app: &OpenCADStudio, i: usize) -> Vec<Spline> {
        (app.tabs[i].scene.session.document.entities())
            .filter_map(|e| match e {
                EntityType::Spline(s) => Some(s.as_ref().clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn cvrebuild_refits_a_spline_with_the_count_and_degree_asked_for() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let handle: Handle = app.tabs[i].scene.add_entity(EntityType::Spline(Box::new(dense_spline())));
        app.tabs[i].scene.replace_selection_exact(&[handle]);

        // Splines alone: the command asks a curve's count and degree.
        let _ = app.dispatch_surface("CVREBUILD", i);
        let prompt = app.tabs[i].active_cmd.as_ref().map(|c| c.prompt()).unwrap_or_default();
        assert_eq!(prompt, "Number of control vertices <6>:");
        app.tabs[i].active_cmd = None;

        let mut request = crate::modules::surface::command::SurfaceRequest {
            command: "CVREBUILD",
            ..Default::default()
        };
        request.objects[0] = vec![handle];
        request.values.insert("cv_count", 5.0);
        request.values.insert("degree", 2.0);
        request.values.insert("delete", 0.0);
        let _ = app.handle_surfacing(request.clone());
        let all = splines(&app, i);
        assert_eq!(all.len(), 2, "the original stays");
        let rebuilt = all.iter().find(|s| s.common.handle != handle).unwrap();
        assert_eq!((rebuilt.degree, rebuilt.control_points.len()), (2, 5));
        assert_eq!(rebuilt.control_points[0], Vector3::new(100.0, 0.0, 0.0));
        assert_eq!(
            (app.prefs.rebuild_2d_cv, app.prefs.rebuild_2d_degree, app.prefs.rebuild_2d_option),
            (5, 2, 0)
        );

        // Deleting the input rebuilds it in its place.
        request.values.insert("delete", 1.0);
        request.values.insert("degree", 1.0);
        let _ = app.handle_surfacing(request);
        let all = splines(&app, i);
        assert_eq!(all.len(), 2);
        let same = all.iter().find(|s| s.common.handle == handle).unwrap();
        assert_eq!((same.degree, same.control_points.len()), (1, 5));
    }
}
