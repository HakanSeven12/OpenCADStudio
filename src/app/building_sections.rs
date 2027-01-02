//! Section and elevation lines of a building, the pictures taken from them, quick slices and
//! hidden line pictures.

use document::classes::aec::arch::{set_section_segments, set_sectioned_objects, ArchObject, ArchPlace, SectionSegment};
use document::entities::{Insert, Line, LwPolyline, LwVertex};
use document::types::{Matrix3, Vector2, Vector3};
use document::{EntityType, Handle};
use glam::{DVec2, DVec3};

use super::building::{few_points, flat, place, stored};
use crate::app::OpenCADStudio;
use crate::entities::arch::{section_line, sectioned_by, SectionLine};
use crate::modules::surface::command::SurfaceRequest;
use crate::scene::section::{PictureFrame, PictureLine, Slab};
use crate::scene::{ChangeKind, Scene};

/// What the straight pieces of `line` show. A piece that runs away from the eye shows nothing:
/// it is the jog between two others.
fn slabs(line: &SectionLine) -> Vec<Slab> {
    let (first, last) = (line.path[0], line.path[line.path.len() - 1]);
    let long = first.distance(last);
    let far = (first.y + line.depth[0]).max(last.y + line.depth[1]);
    let up = line.heights.unwrap_or([f64::NEG_INFINITY, f64::INFINITY]);
    let piece = |ends: &[DVec2]| {
        let (a, b) = if ends[0].x <= ends[1].x { (ends[0], ends[1]) } else { (ends[1], ends[0]) };
        (b.x - a.x > 1e-6 * long).then_some(Slab { x: [a.x, b.x], near: [a.y, b.y], far, up })
    };
    line.path.windows(2).filter_map(piece).collect()
}

/// The segments of the picture `line` takes of `objects`.
fn segments(scene: &Scene, line: &SectionLine, objects: &[Handle]) -> Vec<SectionSegment> {
    let frame = PictureFrame { origin: line.origin, right: line.right, up: line.up };
    let drawn = scene.picture_lines(objects, &frame, &slabs(line));
    let segment = |PictureLine { ends: [from, to], cut, .. }| SectionSegment { from: flat(from), to: flat(to), cut };
    drawn.into_iter().map(segment).collect()
}

fn nothing_shown() -> String {
    crate::t!("The selected objects show nothing there.").into_owned()
}

/// What an entity extruded along `normal` has for its own axes.
fn own_axes(normal: DVec3) -> Matrix3 {
    Matrix3::arbitrary_axis(stored(normal)).transpose()
}

impl OpenCADStudio {
    /// Carries out the commands of sections and elevations; `None` for another one.
    pub(super) fn building_section(&mut self, i: usize, req: &SurfaceRequest, metre: f64) -> Option<Result<String, String>> {
        Some(match req.command {
            "BLDGSECTIONLINEADD" | "BLDGELEVATIONLINEADD" => self.add_section_line(i, req, metre),
            "BLDGSECTIONLINEGENERATE" | "BLDGELEVATIONLINEGENERATE" => match req.objects[1].first() {
                Some(line) => {
                    self.push_undo_snapshot(i, req.command);
                    let taken = self.take_section(i, req, metre, *line);
                    if taken.is_err() {
                        self.discard_last_undo_entry(i);
                    }
                    taken
                }
                None => Err(few_points()),
            },
            "HORIZONTALSECTION" => self.add_horizontal_section(i, req, metre),
            "QUICKSLICE" => self.add_quick_slice(i, req),
            "CREATEHLR" => self.add_hidden_line_picture(i, req),
            "2DSECTIONRESULTREFRESH" => self.refresh_sections(i, req),
            _ => return None,
        })
    }

    fn add_section_line(&mut self, i: usize, req: &SurfaceRequest, metre: f64) -> Result<String, String> {
        let depth = req.value("depth", 0.0);
        if depth <= 0.0 {
            return Err(crate::t!("One of the values is out of range.").into_owned());
        }
        let first = *req.points.first().ok_or_else(few_points)?;
        let mut path: Vec<DVec2> = req.points.iter().map(|p| (*p - first).truncate()).collect();
        path.dedup_by(|a, b| a.distance(*b) < 1e-9);
        let x = path.get(1).and_then(|next| next.try_normalize()).ok_or_else(few_points)?;
        let path = path.iter().map(|p| Vector2::new(p.dot(x), p.dot(x.perp()))).collect();
        let object = ArchObject::SectionLine {
            path,
            elevation: req.command == "BLDGELEVATIONLINEADD",
            depth,
            height: 3.0 * metre,
            lower_extension: 0.0,
            model_extents: true,
        };
        self.push_undo_snapshot(i, req.command);
        self.add_building_parts(i, metre, vec![(object, place(first, x.extend(0.0), DVec3::Z))], None)
    }

    /// Adds the picture `line` takes of the objects picked, inside an undo step already begun.
    fn take_section(&mut self, i: usize, req: &SurfaceRequest, metre: f64, line: Handle) -> Result<String, String> {
        let at = *req.points.last().ok_or_else(few_points)?;
        let scene = &mut self.tabs[i].scene;
        let document = &scene.session.document;
        let entity = document.get_entity_arc(line).ok_or_else(few_points)?;
        let elevation = crate::entities::arch::class(&entity) == Some("AEC_BDG_ELEVLINE");
        let read = section_line(&entity).ok_or_else(few_points)?;
        let segments = segments(scene, &read, &req.objects[0]);
        if segments.is_empty() {
            return Err(nothing_shown());
        }
        set_sectioned_objects(&mut scene.session.document, line, &req.objects[0]).map_err(|error| error.to_string())?;
        scene.bump_entities(&[(line, ChangeKind::Modified)]);
        let object = ArchObject::Section { line, elevation, segments };
        self.add_building_parts(i, metre, vec![(object, place(at, DVec3::X, DVec3::Z))], None)
    }

    /// A section line that looks down on the rectangle between two corners, and its picture.
    fn add_horizontal_section(&mut self, i: usize, req: &SurfaceRequest, metre: f64) -> Result<String, String> {
        let depth = req.value("depth", 0.0);
        let [a, b, ..] = req.points[..] else { return Err(few_points()) };
        let (low, high) = (a.min(b), a.max(b));
        let size = high - low;
        if depth <= 0.0 || size.x <= 0.0 || size.y <= 0.0 {
            return Err(crate::t!("One of the values is out of range.").into_owned());
        }
        let object = ArchObject::SectionLine {
            path: vec![Vector2::new(0.0, 0.0), Vector2::new(size.x, 0.0)],
            elevation: false,
            depth,
            height: size.y,
            lower_extension: 0.0,
            model_extents: false,
        };
        // Its heights run up the page, so what lies away from the eye is below.
        let at = DVec3::new(low.x, low.y, a.z + req.value("elevation", 0.0));
        let place = ArchPlace {
            origin: stored(at),
            x_axis: Vector3::UNIT_X,
            y_axis: stored(DVec3::NEG_Z),
            z_axis: Vector3::UNIT_Y,
        };
        self.push_undo_snapshot(i, req.command);
        let line = *self.place_building_parts(i, metre, vec![(object, place)], None)?.first().ok_or_else(few_points)?;
        let taken = self.take_section(i, req, metre, line);
        if taken.is_err() {
            self.tabs[i].scene.erase_entities(&[line]);
            self.discard_last_undo_entry(i);
        }
        taken
    }

    /// The outlines of what the upright plane through two points cuts out of the objects picked.
    fn add_quick_slice(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let [a, b, ..] = req.points[..] else { return Err(few_points()) };
        let right = (b - a).truncate().try_normalize().ok_or_else(few_points)?.extend(0.0);
        let frame = PictureFrame { origin: a, right, up: DVec3::Z };
        let normal = right.cross(DVec3::Z);
        let own = own_axes(normal);
        let scene = &mut self.tabs[i].scene;
        let polyline = |ring: Vec<DVec2>| {
            let corners = ring.iter().map(|p| own * stored(frame.point_at(p.extend(0.0))));
            let corners: Vec<Vector3> = corners.collect();
            let mut line = LwPolyline::new();
            line.vertices = corners.iter().map(|p| LwVertex::new(Vector2::new(p.x, p.y))).collect();
            line.is_closed = true;
            line.normal = stored(normal);
            line.elevation = corners.first().map_or(0.0, |p| p.z);
            EntityType::LwPolyline(line)
        };
        let outlines = scene.slice_outlines(&req.objects[0], &frame);
        let drawn: Vec<EntityType> = outlines.into_iter().map(|(_, ring)| polyline(ring)).collect();
        if drawn.is_empty() {
            return Err(nothing_shown());
        }
        self.push_undo_snapshot(i, req.command);
        let added = self.tabs[i].scene.add_entities(drawn);
        self.tabs[i].dirty = true;
        Ok(crate::tf!("{} object(s) created.", added.len()).into_owned())
    }

    /// The view of the objects picked as a block of lines, without what is hidden in it.
    fn add_hidden_line_picture(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let at = *req.points.first().ok_or_else(few_points)?;
        let scene = &mut self.tabs[i].scene;
        let camera = scene.session.active_viewport.and_then(|viewport| scene.camera_for_viewport(viewport));
        let turn = camera.unwrap_or_else(|| scene.view_state.camera.borrow().clone()).rotation.as_dquat();
        let frame = PictureFrame { origin: DVec3::ZERO, right: turn * DVec3::X, up: turn * DVec3::Y };
        let lines = scene.picture_lines(&req.objects[0], &frame, &[]);
        if lines.is_empty() {
            return Err(nothing_shown());
        }
        // The picture begins at its lower left corner.
        let low = lines.iter().flat_map(|line| line.ends).fold(DVec2::INFINITY, DVec2::min);
        let document = &scene.session.document;
        let drawn = lines.iter().map(|PictureLine { ends, of, .. }| {
            let [from, to] = ends.map(|end| stored((end - low).extend(0.0)));
            let mut line = Line::from_points(from, to);
            if let Some(common) = document.get_entity(*of).map(EntityType::common) {
                line.common.layer = common.layer.clone();
                line.common.color = common.color;
                line.common.line_weight = common.line_weight;
            }
            EntityType::Line(line)
        });
        let drawn: Vec<EntityType> = drawn.collect();
        let name = crate::scene::assoc_array::next_anonymous_name(document);
        let mut insert = Insert::new(name.clone(), stored(at));
        if req.text("place") == Some(crate::modules::arch::HLR_PLACES[1]) {
            let normal = frame.right.cross(frame.up);
            let own = own_axes(normal);
            let x = own * stored(frame.right);
            insert.normal = stored(normal);
            insert.insert_point = own * stored(at);
            insert.rotation = x.y.atan2(x.x);
        }
        self.push_undo_snapshot(i, req.command);
        let scene = &mut self.tabs[i].scene;
        scene.define_block_raw(&name, Vector3::ZERO, drawn);
        scene.add_entity(EntityType::Insert(Box::new(insert)));
        self.tabs[i].dirty = true;
        Ok(crate::tf!("{} object(s) created.", 1).into_owned())
    }

    /// Takes the pictures picked, or all of the drawing, again from their lines.
    fn refresh_sections(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let scene = &mut self.tabs[i].scene;
        let document = &scene.session.document;
        let picked = &req.objects[0];
        let pictures = document.entities().filter(|entity| picked.is_empty() || picked.contains(&entity.common().handle));
        let pictures = pictures.filter_map(|entity| Some((entity.common().handle, sectioned_by(entity)?)));
        let taken = pictures.filter_map(|(picture, line)| {
            let line = section_line(document.get_entity(line)?)?;
            Some((picture, segments(scene, &line, &line.objects)))
        });
        let taken: Vec<_> = taken.collect();
        if taken.is_empty() {
            return Err(crate::t!("No section or elevation with a line was found.").into_owned());
        }
        self.push_undo_snapshot(i, req.command);
        let scene = &mut self.tabs[i].scene;
        for (picture, segments) in &taken {
            set_section_segments(&mut scene.session.document, *picture, segments).map_err(|error| error.to_string())?;
        }
        let changes: Vec<_> = taken.iter().map(|(picture, _)| (*picture, ChangeKind::Modified)).collect();
        scene.bump_entities(&changes);
        self.tabs[i].dirty = true;
        Ok(crate::tf!("{} object(s) updated successfully.", taken.len()).into_owned())
    }
}
