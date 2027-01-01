// SOLIDEDIT and XEDGES: editing a solid's faces, edges and body, and
// drawing its edges as curves.

use std::collections::HashMap;

use document::{
    entities::{Arc, Circle, Ellipse, EntityCommon, Line, Region, Solid3D, Spline, Surface, SurfaceKind},
    types::{Color, Vector3},
    EntityType, Handle,
};
use glam::DVec3;
use iced::Task;
use ocs_solid::model::{self, r, Brep};

use super::Message;
use crate::command::{FacePick, SolidEditAction, SolidEditRequest};
use crate::scene::convert::acis_import::{body_colors, body_materials, paint_body, paint_materials};
use crate::scene::model::solid_model;

/// What a face has of its own.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct FaceLook {
    color: Option<Color>,
    material: Option<Handle>,
}

type FaceColors = HashMap<u32, FaceLook>;
type EdgeColors = HashMap<u32, Color>;

/// A solid's body as its ACIS data holds it, with the colours its faces and
/// edges carry of their own.
struct Painted {
    body: Brep,
    faces: FaceColors,
    edges: EdgeColors,
}

fn painted(acis: &document::entities::AcisData) -> Option<Painted> {
    let document = crate::scene::convert::solid3d_tess::acis_document(acis)?;
    let (mut bodies, loss) = ocs_solid::lift(&document);
    if !loss.is_empty() || bodies.len() != 1 {
        return None;
    }
    let body = bodies.pop()?;
    let (colors, edges) = body_colors(&document, &body);
    let mut faces = FaceColors::new();
    for (face, color) in colors {
        faces.entry(face).or_default().color = Some(color);
    }
    for (face, material) in body_materials(&document, &body) {
        faces.entry(face).or_default().material = Some(material);
    }
    Some(Painted { body: body.brep, faces, edges })
}

fn acis_of(entity: &EntityType) -> Option<&document::entities::AcisData> {
    match entity {
        EntityType::Solid3D(solid) => Some(&solid.acis_data),
        EntityType::Region(region) => Some(&region.acis_data),
        EntityType::Surface(surface) => Some(&surface.acis_data),
        EntityType::Body(body) => Some(&body.acis_data),
        _ => None,
    }
}

/// The faces the picks name, in the order picked.
fn picked_faces(body: &Brep, picks: &[FacePick]) -> Option<Vec<u32>> {
    let mut faces: Vec<u32> = Vec::new();
    for pick in picks {
        match *pick {
            FacePick::Add(point) => {
                let face = model::face_at_point(body, point.to_array(), f64::INFINITY)?;
                if !faces.contains(&face) {
                    faces.push(face);
                }
            }
            FacePick::Remove(point) => {
                let face = model::face_at_point(body, point.to_array(), f64::INFINITY)?;
                faces.retain(|other| *other != face);
            }
            FacePick::All => faces = (0..body.faces.len() as u32).collect(),
        }
    }
    (!faces.is_empty()).then_some(faces)
}

/// The edges the picks name, in the order picked.
fn picked_edges(body: &Brep, picks: &[FacePick]) -> Option<Vec<u32>> {
    let mut edges: Vec<u32> = Vec::new();
    for pick in picks {
        match *pick {
            FacePick::Add(point) => {
                let edge = solid_model::nearest_edge(body, point.to_array())?;
                if !edges.contains(&edge) {
                    edges.push(edge);
                }
            }
            FacePick::Remove(point) => {
                let edge = solid_model::nearest_edge(body, point.to_array())?;
                edges.retain(|other| *other != edge);
            }
            FacePick::All => edges = (0..body.edges.len() as u32).collect(),
        }
    }
    (!edges.is_empty()).then_some(edges)
}

/// Writes what the faces and edges of `body` have of their own into its data.
fn paint(
    document: &mut document::entities::acis::SatDocument,
    body: &Brep,
    faces: &FaceColors,
    edges: &EdgeColors,
) {
    let colors = faces.iter().filter_map(|(face, look)| Some((*face, look.color?))).collect();
    let materials = faces.iter().filter_map(|(face, look)| Some((*face, look.material?))).collect();
    paint_body(document, body, &colors, edges);
    paint_materials(document, body, &materials);
}

/// An own colour, or none for ByLayer and ByBlock: the object's own then.
fn own_color(color: Color) -> Option<Color> {
    (!matches!(color, Color::ByLayer | Color::ByBlock)).then_some(color)
}

fn vector(point: [f64; 3]) -> Vector3 {
    Vector3::new(point[0], point[1], point[2])
}

/// The axes an entity normal's object coordinate system uses.
fn ocs_axes(normal: DVec3) -> (DVec3, DVec3) {
    let (x, y) = crate::scene::view::transform::ocs_axes((normal.x, normal.y, normal.z));
    (DVec3::new(x.0, x.1, x.2), DVec3::new(y.0, y.1, y.2))
}

/// A record curve over `span` as the drawing object that draws it, moved by `shift`.
pub(super) fn curve_entity(curve: &r::Curve, span: [f64; 2], shift: DVec3) -> Option<EntityType> {
    let at = |t: f64| ocs_solid::geometry::point_on(curve, t).map(|p| DVec3::from_array(p) + shift);
    let whole = span[1] - span[0] >= std::f64::consts::TAU - 1e-9;
    let spline = |degree: usize, points: Vec<[f64; 3]>, knots: Vec<f64>, weights: Option<Vec<f64>>| {
        ocs_geom::space::NurbsCurve3::new(degree, points, knots, weights)
    };
    Some(match curve {
        r::Curve::Line { .. } => {
            EntityType::Line(Line::from_points(vector(at(span[0])?.to_array()), vector(at(span[1])?.to_array())))
        }
        r::Curve::Circle { frame, radius } => {
            let normal = DVec3::from_array(frame.x_axis).cross(DVec3::from_array(frame.y_axis)).try_normalize()?;
            let centre = DVec3::from_array(frame.origin) + shift;
            let (x, y) = ocs_axes(normal);
            let local = |point: DVec3| DVec3::new(point.dot(x), point.dot(y), point.dot(normal));
            if whole {
                let mut entity = Circle::new();
                entity.center = vector(local(centre).to_array());
                entity.radius = *radius;
                entity.normal = vector(normal.to_array());
                EntityType::Circle(entity)
            } else {
                let angle = |point: DVec3| {
                    let offset = point - centre;
                    offset.dot(y).atan2(offset.dot(x))
                };
                let mut entity = Arc::new();
                entity.center = vector(local(centre).to_array());
                entity.radius = *radius;
                entity.start_angle = angle(at(span[0])?).rem_euclid(std::f64::consts::TAU);
                entity.end_angle = angle(at(span[1])?).rem_euclid(std::f64::consts::TAU);
                entity.normal = vector(normal.to_array());
                EntityType::Arc(entity)
            }
        }
        r::Curve::Ellipse { frame, radii } => {
            let x = DVec3::from_array(frame.x_axis);
            let y = DVec3::from_array(frame.y_axis);
            let mut entity = Ellipse::new();
            entity.center = vector((DVec3::from_array(frame.origin) + shift).to_array());
            entity.normal = vector(x.cross(y).normalize_or_zero().to_array());
            // The major axis is the longer; a parameter measured from the
            // other one turns by a quarter.
            let (major, ratio, turn) = if radii[0] >= radii[1] {
                (x * radii[0], radii[1] / radii[0], 0.0)
            } else {
                (y * radii[1], radii[0] / radii[1], -std::f64::consts::FRAC_PI_2)
            };
            entity.major_axis = vector(major.to_array());
            entity.minor_axis_ratio = ratio;
            if whole {
                entity.start_parameter = 0.0;
                entity.end_parameter = std::f64::consts::TAU;
            } else {
                entity.start_parameter = (span[0] + turn).rem_euclid(std::f64::consts::TAU);
                entity.end_parameter = (span[1] + turn).rem_euclid(std::f64::consts::TAU);
            }
            EntityType::Ellipse(Box::new(entity))
        }
        r::Curve::SurfaceIntersection { leader, .. } => return curve_entity(leader, span, shift),
        r::Curve::Polyline { .. } | r::Curve::Spline { .. } | r::Curve::RationalSpline { .. } => {
            let spatial = match curve {
                r::Curve::Polyline { points } => {
                    // Degree one: segment i over [i, i + 1].
                    let last = points.len().checked_sub(1)? as f64;
                    let mut knots = vec![0.0];
                    knots.extend((0..points.len()).map(|i| i as f64));
                    knots.push(last);
                    spline(1, points.clone(), knots, None)?
                }
                r::Curve::Spline { knots, points } => {
                    spline(knots.len().checked_sub(points.len() + 1)?, points.clone(), knots.clone(), None)?
                }
                r::Curve::RationalSpline { knots, homogeneous } => spline(
                    knots.len().checked_sub(homogeneous.len() + 1)?,
                    homogeneous.iter().map(|h| [h[0] / h[3], h[1] / h[3], h[2] / h[3]]).collect(),
                    knots.clone(),
                    Some(homogeneous.iter().map(|h| h[3]).collect()),
                )?,
                _ => return None,
            };
            let (from, to) = spatial.domain();
            let mut piece = spatial;
            if span[0] > from + 1e-12 {
                piece = piece.split_at(span[0]).map_or(piece.clone(), |(_, right)| right);
            }
            if span[1] < to - 1e-12 {
                piece = piece.split_at(span[1]).map_or(piece.clone(), |(left, _)| left);
            }
            let mut entity = Spline::new();
            entity.degree = piece.degree() as i32;
            entity.knots = piece.knots().to_vec();
            entity.control_points = piece
                .control_points()
                .iter()
                .map(|point| vector((DVec3::from_array(*point) + shift).to_array()))
                .collect();
            if piece.is_rational() {
                entity.weights = piece.weights().to_vec();
                entity.flags.rational = true;
            }
            EntityType::Spline(Box::new(entity))
        }
    })
}

/// Each of `edges` as a drawing object in `common`, coloured as the edge is
/// when it has a colour of its own.
fn edge_entities(
    body: &Brep,
    edges: &[u32],
    colors: &EdgeColors,
    common: &EntityCommon,
    shift: DVec3,
) -> Vec<EntityType> {
    edges
        .iter()
        .filter_map(|key| {
            let edge = body.edges.get(*key as usize)?;
            let (curve, interval) = ocs_solid::geometry::labelled(body, edge)?;
            let mut entity = curve_entity(&curve, interval, shift)?;
            let target = entity.common_mut();
            let handle = target.handle;
            *target = common.clone();
            target.handle = handle;
            if let Some(color) = colors.get(key) {
                target.color = *color;
            }
            Some(entity)
        })
        .collect()
}

/// The colours of `before`'s faces and edges carried to `after`: to the face or edge at the same
/// index where it is still on the same surface or curve, else to every one that is.
// ponytail: matched by geometry, so a face an edit moved loses its colour.
fn carried(before: &Brep, after: &Brep, faces: &FaceColors, edges: &EdgeColors) -> (FaceColors, EdgeColors) {
    let mut out_faces = FaceColors::new();
    for (key, color) in faces {
        let Some(old) = before.faces.get(*key as usize) else { continue };
        if after.faces.get(*key as usize).is_some_and(|new| new.surface == old.surface) {
            out_faces.insert(*key, *color);
            continue;
        }
        for (index, new) in after.faces.iter().enumerate() {
            if new.surface == old.surface {
                out_faces.insert(index as u32, *color);
            }
        }
    }
    let mut out_edges = EdgeColors::new();
    for (key, color) in edges {
        let Some(old) = before.edges.get(*key as usize) else { continue };
        let same = |new: &r::Edge| new.curve == old.curve && new.interval == old.interval;
        if after.edges.get(*key as usize).is_some_and(same) {
            out_edges.insert(*key, *color);
            continue;
        }
        for (index, new) in after.edges.iter().enumerate() {
            if same(new) {
                out_edges.insert(index as u32, *color);
            }
        }
    }
    (out_faces, out_edges)
}

/// The faces `picked` turned `angle` about `axis` through `origin`, then moved by `shift`, one
/// at a time; their neighbours extend or trim to meet them.
fn moved_faces(body: &Brep, picked: &[u32], shift: DVec3, origin: DVec3, axis: DVec3, angle: f64) -> Option<Brep> {
    let surfaces = picked
        .iter()
        .map(|face| body.faces.get(*face as usize).map(|node| node.surface.clone()))
        .collect::<Option<Vec<_>>>()?;
    let mut out = body.clone();
    for surface in surfaces {
        // Earlier faces' edits renumber the faces; an unmoved face keeps its surface.
        let face = out.faces.iter().position(|node| node.surface == surface)? as u32;
        out = model::transform_face(&out, face, shift.to_array(), origin.to_array(), axis.to_array(), angle).ok()?;
    }
    Some(out)
}

fn fresh_common(source: &EntityCommon) -> EntityCommon {
    let mut common = source.clone();
    common.handle = Handle::NULL;
    common.owner_handle = Handle::NULL;
    common
}

impl super::OpenCADStudio {
    /// Outline the faces the active solid edit has picked so far (they stay
    /// shown after the click, until the command ends). Rebuilt only when
    /// the picks change.
    pub(in crate::app) fn refresh_picked_faces(&mut self, i: usize) {
        use std::hash::{Hash, Hasher};
        let tab = &mut self.tabs[i];
        let picks = tab
            .active_cmd
            .as_ref()
            .and_then(|command| command.host_display().and_then(|c| c.picked_faces()));
        let key = picks.map_or(0, |(handle, picks)| {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            handle.value().hash(&mut hasher);
            for pick in picks {
                match pick {
                    FacePick::Add(p) => (0u8, p.to_array().map(f64::to_bits)).hash(&mut hasher),
                    FacePick::Remove(p) => (1u8, p.to_array().map(f64::to_bits)).hash(&mut hasher),
                    FacePick::All => 2u8.hash(&mut hasher),
                }
            }
            hasher.finish() | 1
        });
        if picks.is_none() {
            // Other part picks (surface edges, mesh faces): each keeps the
            // halo of what it named.
            let parts = tab
                .active_cmd
                .as_ref()
                .and_then(|command| command.entity_pick_options())
                .map_or(Vec::new(), |c| c.entity_picked_parts());
            let key = if parts.is_empty() {
                0
            } else {
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                for (handle, point, part) in &parts {
                    (handle.value(), point.to_array().map(f64::to_bits), *part as u8).hash(&mut hasher);
                }
                hasher.finish() | 1
            };
            if key != tab.scene.picked_faces_key() {
                tab.scene.set_picked_part_points(key, &parts);
            }
            return;
        }
        if key == tab.scene.picked_faces_key() {
            return;
        }
        let edges = tab
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.host_display().is_some_and(|c| c.picks_edges()));
        let parts = picks.and_then(|(handle, picks)| {
            tab.scene.restore_solid_models(&[handle]);
            let body = tab.scene.models.solid_models.get(&handle)?;
            let parts = if edges { picked_edges(body, picks) } else { picked_faces(body, picks) };
            Some((handle, parts.unwrap_or_default()))
        });
        tab.scene.set_picked_parts(
            key,
            parts.as_ref().map(|(handle, parts)| (*handle, &parts[..])),
            edges,
        );
    }

    /// The solid `handle` with its body and colours, or a message why not.
    fn solid_to_edit(&mut self, i: usize, handle: Handle) -> Option<(EntityType, Painted)> {
        let source = self.tabs[i].scene.session.document.get_entity(handle).cloned()?;
        if !matches!(source, EntityType::Solid3D(_)) {
            self.command_line
                .push_error(crate::t!("Select a 3D solid.").as_ref());
            return None;
        }
        let solid = acis_of(&source).and_then(painted).or_else(|| {
            self.tabs[i].scene.restore_solid_models(&[handle]);
            let body = self.tabs[i].scene.models.solid_models.get(&handle)?.clone();
            Some(Painted { body, faces: HashMap::new(), edges: HashMap::new() })
        });
        let Some(solid) = solid else {
            self.command_line
                .push_error(crate::t!("The solid geometry could not be restored.").as_ref());
            return None;
        };
        Some((source, solid))
    }

    pub(super) fn solid_edit(&mut self, request: SolidEditRequest) -> Task<Message> {
        let i = self.active_tab;
        let handle = request.handle;
        if self.reject_locked_edit(i, handle) {
            return Task::none();
        }
        let Some((source, Painted { body, mut faces, mut edges })) =
            self.solid_to_edit(i, handle)
        else {
            return Task::none();
        };
        let unresolved = |app: &mut Self| {
            app.command_line
                .push_error(crate::t!("A selected face or edge could not be resolved.").as_ref());
            Task::none()
        };
        let failed = |app: &mut Self| {
            app.command_line.push_error(
                crate::t!("The edit could not be made on this solid; it was left unchanged.")
                    .as_ref(),
            );
            Task::none()
        };

        let edited = match &request.action {
            SolidEditAction::ExtrudeFaces { height, taper } => {
                let Some(picked) = picked_faces(&body, &request.picks) else {
                    return unresolved(self);
                };
                faces.clear();
                edges.clear();
                model::extrude_faces(&body, &picked, *height, *taper).ok()
            }
            SolidEditAction::MoveFaces { from, to } => {
                let Some(picked) = picked_faces(&body, &request.picks) else {
                    return unresolved(self);
                };
                moved_faces(&body, &picked, *to - *from, DVec3::ZERO, DVec3::Z, 0.0)
            }
            SolidEditAction::RotateFaces { origin, axis, angle } => {
                let Some(picked) = picked_faces(&body, &request.picks) else {
                    return unresolved(self);
                };
                let Some(axis) = axis.try_normalize() else {
                    return failed(self);
                };
                moved_faces(&body, &picked, DVec3::ZERO, *origin, axis, *angle)
            }
            SolidEditAction::OffsetFaces { distance } => {
                let Some(picked) = picked_faces(&body, &request.picks) else {
                    return unresolved(self);
                };
                model::offset_faces(&body, &picked, *distance).ok()
            }
            SolidEditAction::TaperFaces { base, toward, angle } => {
                let Some(picked) = picked_faces(&body, &request.picks) else {
                    return unresolved(self);
                };
                let axis = (*toward - *base).to_array();
                model::draft(&body, &picked, base.to_array(), axis, axis, *angle).ok()
            }
            SolidEditAction::DeleteFaces => {
                let Some(picked) = picked_faces(&body, &request.picks) else {
                    return unresolved(self);
                };
                if model::is_solid(&body) {
                    model::delete_faces(&body, &picked)
                } else {
                    model::remove_faces(&body, &picked).ok()
                }
            }
            SolidEditAction::ColorFaces(color) => {
                let Some(picked) = picked_faces(&body, &request.picks) else {
                    return unresolved(self);
                };
                for face in picked {
                    faces.entry(face).or_default().color = own_color(*color);
                }
                Some(body.clone())
            }
            SolidEditAction::MaterialFaces(material) => {
                let Some(picked) = picked_faces(&body, &request.picks) else {
                    return unresolved(self);
                };
                for face in picked {
                    faces.entry(face).or_default().material = *material;
                }
                Some(body.clone())
            }
            SolidEditAction::ColorEdges(color) => {
                let Some(picked) = picked_edges(&body, &request.picks) else {
                    return unresolved(self);
                };
                for edge in picked {
                    match own_color(*color) {
                        Some(color) => edges.insert(edge, color),
                        None => edges.remove(&edge),
                    };
                }
                Some(body.clone())
            }
            SolidEditAction::MoveVertices(moves) => {
                let moves: Vec<_> = moves.iter().map(|(from, to)| (from.to_array(), to.to_array())).collect();
                let moved = model::move_vertices(&body, &moves);
                if moved.is_none() {
                    self.command_line.push_error(
                        crate::t!("The corners could not be moved: this needs a solid of flat faces and straight edges, and a valid shape after the move.")
                            .as_ref(),
                    );
                    return Task::none();
                }
                moved
            }
            SolidEditAction::Clean => {
                model::clean(&body).ok()
            }
            SolidEditAction::Imprint { tool, delete_tool } => {
                return self.solid_imprint(handle, &source, body, faces, edges, *tool, *delete_tool);
            }
            SolidEditAction::CopyFaces { from, to } => {
                let Some(picked) = picked_faces(&body, &request.picks) else {
                    return unresolved(self);
                };
                return self.copy_faces(&source, &body, &picked, &faces, *to - *from);
            }
            SolidEditAction::CopyEdges { from, to } => {
                let Some(picked) = picked_edges(&body, &request.picks) else {
                    return unresolved(self);
                };
                return self.copy_edges(&source, &body, &picked, &edges, *to - *from);
            }
            SolidEditAction::Separate => {
                return self.separate_solid(handle, &source, &Painted { body, faces, edges });
            }
            SolidEditAction::Check => {
                return self.report_solid_check(&body);
            }
        };
        let Some(result) = edited else {
            return failed(self);
        };
        let before = Painted { body, faces, edges };
        if self.replace_solid_body(i, handle, source, &before, &result) {
            self.command_line
                .push_output(crate::t!("SOLIDEDIT: solid updated.").as_ref());
        }
        Task::none()
    }

    /// Writes `result` into the solid `handle`, carrying the face and edge
    /// colours over to the nodes it still has, and draws it from that data.
    fn replace_solid_body(
        &mut self,
        i: usize,
        handle: Handle,
        mut source: EntityType,
        before: &Painted,
        result: &Brep,
    ) -> bool {
        let Some(mut document) = crate::scene::convert::acis_export::solid_to_sat(result) else {
            self.command_line
                .push_error(crate::t!("The result could not be encoded as ACIS.").as_ref());
            return false;
        };
        let (faces, edges) = carried(&before.body, result, &before.faces, &before.edges);
        paint(&mut document, result, &faces, &edges);
        if self.tabs[i]
            .scene
            .prepare_solid_model_display(handle, result)
            .is_none_or(|display| !display.0.complete)
        {
            self.command_line.push_error(
                crate::t!("The result could not be displayed completely. The original solid was retained.")
                    .as_ref(),
            );
            return false;
        }
        let EntityType::Solid3D(entity) = &mut source else {
            return false;
        };
        entity.wires = solid_model::edge_wires(result);
        entity.silhouettes.clear();
        entity.history_handle = None;
        entity.set_sat_document(&document);
        self.push_undo_snapshot(i, "SOLIDEDIT");
        // A history replay would rebuild the body without the colours its
        // data now carries.
        self.tabs[i].scene.delete_solid_history(handle);
        if !self.tabs[i].scene.update_entity(source) {
            self.command_line
                .push_error(crate::t!("The solid could not be updated.").as_ref());
            return false;
        }
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].scene.select_entity(handle, false);
        self.tabs[i].dirty = true;
        self.refresh_properties();
        true
    }

    /// Adds a body as a new solid in `common`, painted.
    fn add_painted_solid(
        &mut self,
        i: usize,
        common: &EntityCommon,
        before: &Brep,
        body: &Brep,
        faces: &FaceColors,
        edges: &EdgeColors,
    ) -> Option<Handle> {
        let mut document = crate::scene::convert::acis_export::solid_to_sat(body)?;
        let (faces, edges) = carried(before, body, faces, edges);
        paint(&mut document, body, &faces, &edges);
        let mut solid = Solid3D::new();
        solid.common = fresh_common(common);
        solid.wires = solid_model::edge_wires(body);
        solid.set_sat_document(&document);
        let handle = self.commit_entity_handle_preserve_style(EntityType::Solid3D(Box::new(solid)))?;
        self.tabs[i].scene.refresh_meshes_for_handles(&[handle]);
        Some(handle)
    }

    pub(super) fn commit_new_curves(&mut self, entities: Vec<EntityType>) -> usize {
        let i = self.active_tab;
        let mut count = 0;
        for entity in entities {
            if self.commit_entity_handle_preserve_style(entity).is_some() {
                count += 1;
            }
        }
        if count > 0 {
            self.tabs[i].dirty = true;
        }
        count
    }

    #[allow(clippy::too_many_arguments)]
    fn solid_imprint(
        &mut self,
        handle: Handle,
        source: &EntityType,
        body: Brep,
        faces: FaceColors,
        edges: EdgeColors,
        tool: Handle,
        delete_tool: bool,
    ) -> Task<Message> {
        let i = self.active_tab;
        let Some(tool_entity) = self.tabs[i].scene.session.document.get_entity(tool).cloned() else {
            return Task::none();
        };
        let result = if let Some(tool_body) = acis_of(&tool_entity).and_then(painted) {
            model::imprint(&body, &tool_body.body).ok().filter(|(_, changed)| *changed).map(|(target, _)| target)
        } else {
            entity_curves(&tool_entity)
                .and_then(|curves| model::imprint_curves(&body, &curves).ok())
                .filter(|(_, cut)| *cut)
                .map(|(target, _)| target)
        };
        let Some(result) = result else {
            self.command_line.push_error(
                crate::t!("The object does not cross any face of the solid; nothing was imprinted.")
                    .as_ref(),
            );
            return Task::none();
        };
        let before = Painted { body, faces, edges };
        if !self.replace_solid_body(i, handle, source.clone(), &before, &result) {
            return Task::none();
        }
        if delete_tool {
            self.tabs[i].scene.erase_entities(&[tool]);
        }
        self.command_line
            .push_output(crate::t!("IMPRINT: the object was imprinted on the solid.").as_ref());
        Task::none()
    }

    fn copy_edges(
        &mut self,
        source: &EntityType,
        body: &Brep,
        picked: &[u32],
        colors: &EdgeColors,
        shift: DVec3,
    ) -> Task<Message> {
        let i = self.active_tab;
        let entities =
            edge_entities(body, picked, colors, &fresh_common(source.common()), shift);
        self.push_undo_snapshot(i, "SOLIDEDIT");
        let count = self.commit_new_curves(entities);
        self.command_line
            .push_output(crate::tf!("SOLIDEDIT: copied {count} edge(s).").as_ref());
        Task::none()
    }

    /// Tell whether `body` is a valid solid.
    fn report_solid_check(&mut self, body: &Brep) -> Task<Message> {
        let problems = model::check(body);
        if problems.is_empty() {
            self.command_line
                .push_output(crate::t!("This object is a valid solid.").as_ref());
        } else {
            self.command_line.push_output(
                crate::tf!("This object is not a valid solid: {}.", problems.join("; "))
                    .as_ref(),
            );
        }
        Task::none()
    }

    fn copy_faces(
        &mut self,
        source: &EntityType,
        body: &Brep,
        picked: &[u32],
        colors: &FaceColors,
        shift: DVec3,
    ) -> Task<Message> {
        let i = self.active_tab;
        self.push_undo_snapshot(i, "SOLIDEDIT");
        let place = model::Placement { origin: shift.to_array(), ..model::Placement::IDENTITY };
        let mut count = 0;
        for face in picked {
            let Some(sheet) = model::face_sheet(body, &[*face])
                .and_then(|sheet| model::placed(&sheet, &place).ok())
            else {
                continue;
            };
            let mut common = fresh_common(source.common());
            let look = colors.get(face).copied().unwrap_or_default();
            if let Some(color) = look.color {
                common.color = color;
            }
            if let Some(material) = look.material {
                common.material_flags = 3;
                common.material_handle = Some(material);
            }
            let planar = model::face_plane(body, *face).is_some();
            let handle = if planar {
                let mut region = Region::new();
                region.common = common;
                self.add_region_model_preserving_style(region, sheet)
            } else {
                let mut surface = Surface::new(SurfaceKind::Generic);
                surface.common = common;
                self.add_surface_model_preserving_style(EntityType::Surface(Box::new(surface)), sheet)
            };
            if !handle.is_null() {
                count += 1;
            }
        }
        if count > 0 {
            self.tabs[i].dirty = true;
        }
        self.command_line
            .push_output(crate::tf!("SOLIDEDIT: copied {count} face(s).").as_ref());
        Task::none()
    }

    fn separate_solid(
        &mut self,
        handle: Handle,
        source: &EntityType,
        before: &Painted,
    ) -> Task<Message> {
        let i = self.active_tab;
        let Painted { body, faces, edges } = before;
        let pieces = model::separated(body);
        if pieces.len() < 2 {
            self.command_line.push_output(
                crate::t!("The solid is one piece; there is nothing to separate.").as_ref(),
            );
            return Task::none();
        }
        let (first, others) = (&pieces[0], &pieces[1..]);
        if !self.replace_solid_body(i, handle, source.clone(), before, first) {
            return Task::none();
        }
        let mut count = 1;
        for piece in others {
            if self.add_painted_solid(i, source.common(), body, piece, faces, edges).is_some() {
                count += 1;
            }
        }
        self.command_line
            .push_output(crate::tf!("SOLIDEDIT: separated into {count} solids.").as_ref());
        Task::none()
    }

    /// XEDGES: every edge of the solids, regions and surfaces in `handles`
    /// drawn as curves in each object's layer and colour.
    pub(super) fn extract_edges(&mut self, handles: &[Handle]) -> Task<Message> {
        let i = self.active_tab;
        let mut entities = Vec::new();
        for handle in handles {
            let Some(entity) = self.tabs[i].scene.session.document.get_entity(*handle) else {
                continue;
            };
            let common = fresh_common(entity.common());
            let solid = acis_of(entity).and_then(painted).or_else(|| {
                self.tabs[i].scene.restore_solid_models(&[*handle]);
                let body = self.tabs[i].scene.models.solid_models.get(handle)?.clone();
                Some(Painted { body, faces: HashMap::new(), edges: HashMap::new() })
            });
            let Some(solid) = solid else {
                continue;
            };
            let keys: Vec<u32> = (0..solid.body.edges.len() as u32).collect();
            entities.extend(edge_entities(&solid.body, &keys, &solid.edges, &common, DVec3::ZERO));
        }
        if entities.is_empty() {
            self.command_line
                .push_output(crate::t!("XEDGES: the selection has no edges to extract.").as_ref());
            return Task::none();
        }
        self.push_undo_snapshot(i, "XEDGES");
        let count = self.commit_new_curves(entities);
        self.command_line
            .push_output(crate::tf!("XEDGES: extracted {count} edge(s).").as_ref());
        Task::none()
    }
}

/// The curves an object draws, each with its middle, for imprinting.
fn entity_curves(entity: &EntityType) -> Option<Vec<(solidcore_ops::sweep::Curve, [f64; 3])>> {
    use solidcore_ops::sweep::Curve as S;
    let tau = std::f64::consts::TAU;
    let point = |vector: &Vector3| DVec3::new(vector.x, vector.y, vector.z);
    let arc = |center: &Vector3, normal: &Vector3, radius: f64, start: f64, end: f64| {
        let normal = point(normal).try_normalize()?;
        let (x, y) = ocs_axes(normal);
        let centre = x * center.x + y * center.y + normal * center.z;
        let half = 0.5 * (start + end);
        let middle = centre + (x * half.cos() + y * half.sin()) * radius;
        Some((
            S::Arc {
                center: centre.to_array(),
                axis: normal.to_array(),
                reference: x.to_array(),
                radius,
                start,
                end,
            },
            middle.to_array(),
        ))
    };
    Some(match entity {
        EntityType::Line(line) => {
            let (start, end) = (point(&line.start), point(&line.end));
            vec![(S::Line { start: start.to_array(), end: end.to_array() }, ((start + end) * 0.5).to_array())]
        }
        EntityType::Circle(entity) => vec![arc(&entity.center, &entity.normal, entity.radius, 0.0, tau)?],
        EntityType::Arc(entity) => {
            let start = entity.start_angle;
            let end = start + (entity.end_angle - start).rem_euclid(tau);
            vec![arc(&entity.center, &entity.normal, entity.radius, start, end)?]
        }
        _ => return None,
    })
}

/// Points along an edge curve over `span`, its ends included.
fn edge_points(curve: &r::Curve, span: [f64; 2], count: usize) -> Vec<DVec3> {
    (0..=count)
        .filter_map(|k| {
            let t = span[0] + (span[1] - span[0]) * k as f64 / count as f64;
            ocs_solid::geometry::point_on(curve, t).map(DVec3::from_array)
        })
        .collect()
}

fn polyline_distance(p: DVec3, points: &[DVec3]) -> f64 {
    points
        .windows(2)
        .map(|w| {
            let d = w[1] - w[0];
            let t = if d.length_squared() > 0.0 { ((p - w[0]).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
            p.distance(w[0] + d * t)
        })
        .fold(f64::INFINITY, f64::min)
}

impl super::OpenCADStudio {
    /// The curves where the surfaces and solids `handles` meet one another: each edge imprinting
    /// one on another adds, drawn in the first one's layer and colour.
    pub(super) fn extract_intersections(&mut self, i: usize, handles: &[Handle]) -> Result<String, String> {
        let bodies: Vec<(EntityCommon, Brep)> = handles
            .iter()
            .filter_map(|h| {
                let common = fresh_common(self.tabs[i].scene.session.document.get_entity(*h)?.common());
                Some((common, self.surfacing_body(i, *h)?))
            })
            .collect();
        if bodies.len() < 2 {
            return Err(crate::t!("Select at least two surfaces or solids.").into_owned());
        }
        let mut entities = Vec::new();
        for a in 0..bodies.len() {
            for b in a + 1..bodies.len() {
                let (body, tool) = (&bodies[a].1, &bodies[b].1);
                let Ok((imprinted, true)) = model::imprint(body, tool) else { continue };
                let tolerance = model::size(body).max(1e-9) * 1e-6;
                let old: Vec<Vec<DVec3>> = body
                    .edges
                    .iter()
                    .filter_map(|e| ocs_solid::geometry::labelled(body, e))
                    .map(|(c, span)| edge_points(&c, span, 64))
                    .collect();
                // An edge is new where its middle lies on no edge the body had.
                let new: Vec<u32> = imprinted
                    .edges
                    .iter()
                    .enumerate()
                    .filter_map(|(k, e)| {
                        let (c, span) = ocs_solid::geometry::labelled(&imprinted, e)?;
                        let middle = DVec3::from_array(ocs_solid::geometry::point_on(&c, (span[0] + span[1]) / 2.0)?);
                        old.iter().all(|points| polyline_distance(middle, points) > tolerance).then_some(k as u32)
                    })
                    .collect();
                entities.extend(edge_entities(&imprinted, &new, &EdgeColors::new(), &bodies[a].0, DVec3::ZERO));
            }
        }
        if entities.is_empty() {
            return Err(crate::t!("The objects do not intersect.").into_owned());
        }
        self.push_undo_snapshot(i, "EXTRACTINTERSECTIONS");
        let count = self.commit_new_curves(entities);
        Ok(crate::tf!("{count} intersection curve(s) extracted.").into_owned())
    }

    /// OFFSETEDGE: the outer edges of the planar face picked at `at` on `handle`, offset in its
    /// plane through `through` as a closed polyline; `rounded` rounds the corners.
    pub(super) fn offset_edge(&mut self, i: usize, handle: Handle, at: DVec3, through: DVec3, rounded: bool) -> Result<String, String> {
        let (body, face) = self.surfacing_face(i, handle, at).ok_or_else(|| crate::t!("Select a planar face.").into_owned())?;
        let (origin, normal) = model::face_plane(&body, face).ok_or_else(|| crate::t!("Select a planar face.").into_owned())?;
        let node = &body.faces[face as usize];
        let Some(r::Loop::Edges { edges }) = node.loops.first() else {
            return Err(crate::t!("Select a planar face.").into_owned());
        };
        // The loop in the face plane's object coordinates: circular edges as bulged spans (at
        // most a half turn each), other curves divided finely.
        let normal = DVec3::from_array(normal);
        let (ax, ay) = ocs_axes(normal);
        let flat = |p: DVec3| [p.dot(ax), p.dot(ay)];
        let elevation = DVec3::from_array(origin).dot(normal);
        use ocs_geom::geom2d::{offset_polyline_with_gap, OffsetGap, Polyline, PolylineVertex};
        let mut vertices: Vec<PolylineVertex> = Vec::new();
        for used in edges {
            let edge = body.edges.get(used.edge as usize).ok_or("no edge")?;
            let (curve, span) = ocs_solid::geometry::labelled(&body, edge).ok_or("no edge")?;
            if let r::Curve::Circle { frame, .. } = &curve {
                let axis = DVec3::from_array(frame.x_axis).cross(DVec3::from_array(frame.y_axis));
                let total = span[1] - span[0];
                let mut sweep = if axis.dot(normal) > 0.0 { total } else { -total };
                if !used.forward {
                    sweep = -sweep;
                }
                let count = (total / std::f64::consts::PI).ceil().max(1.0) as usize;
                for k in 0..count {
                    let share = total * k as f64 / count as f64;
                    let t = if used.forward { span[0] + share } else { span[1] - share };
                    let point = ocs_solid::geometry::point_on(&curve, t).ok_or("no edge")?;
                    vertices.push(PolylineVertex { position: flat(DVec3::from_array(point)), bulge: (sweep / count as f64 / 4.0).tan() });
                }
                continue;
            }
            let count = if matches!(curve, r::Curve::Line { .. }) { 1 } else { 48 };
            let mut points = edge_points(&curve, span, count);
            if !used.forward {
                points.reverse();
            }
            points.pop();
            vertices.extend(points.iter().map(|p| PolylineVertex { position: flat(*p), bulge: 0.0 }));
        }
        if vertices.len() < 2 {
            return Err(crate::t!("Select a planar face.").into_owned());
        }
        let source = Polyline { vertices, closed: true };
        let side = flat(through);
        let distance = ocs_geom::geom2d::distance_to(&ocs_geom::geom2d::Curve::Polyline(source.clone()), side);
        let gap = if rounded { OffsetGap::Fillet } else { OffsetGap::Extend };
        let offsets = offset_polyline_with_gap(&source, distance, side, gap);
        if offsets.is_empty() {
            return Err(crate::t!("The face cannot be offset that far.").into_owned());
        }
        let common = fresh_common(self.tabs[i].scene.session.document.get_entity(handle).ok_or("no object")?.common());
        let entities: Vec<EntityType> = offsets
            .iter()
            .map(|polyline| {
                let mut entity = document::entities::LwPolyline::new();
                entity.vertices = polyline
                    .vertices
                    .iter()
                    .map(|v| {
                        let mut vertex = document::entities::LwVertex::from_coords(v.position[0], v.position[1]);
                        vertex.bulge = v.bulge;
                        vertex
                    })
                    .collect();
                entity.is_closed = polyline.closed;
                entity.elevation = elevation;
                entity.normal = vector(normal.to_array());
                entity.common = common.clone();
                EntityType::LwPolyline(entity)
            })
            .collect();
        self.push_undo_snapshot(i, "OFFSETEDGE");
        self.commit_new_curves(entities);
        Ok(String::new())
    }
}
