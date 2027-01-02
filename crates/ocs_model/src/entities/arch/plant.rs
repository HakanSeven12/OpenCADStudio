//! What piping, P&ID and steel objects draw, rebuilt from their records.
//! Parts of a catalogue are the block the record names, in the part's own
//! frame; pipes and steel members are bodies built from their sizes.

use super::body::Body;
use super::{placed_block, vec3, Frame, Line};
use document::classes::aec::{AecRecord, AecValue};
use document::entities::Insert;
use document::{Document, EntityType};
use glam::{DMat3, DVec2, DVec3};
use std::f64::consts::TAU;

/// The sides a round section is drawn with. As many as leave the edges
/// between them smooth, see [`Body::loft`].
const SIDES: usize = 32;

/// The kinds with a body built here.
pub(super) fn is_solid(class: &str) -> bool {
    matches!(
        class,
        "ACPPPIPE"
            | "ACPPSTRUCTUREBEAM"
            | "ACPPSTRUCTUREPLATE"
            | "ACPPSTRUCTUREGRATING"
            | "ACPPSTRUCTURERAILING"
            | "ACPPSTRUCTURELADDER"
            | "ACPPSTRUCTUREANCHORAGE"
    )
}

/// The kinds that show blocks.
pub(super) fn has_blocks(class: &str) -> bool {
    matches!(
        class,
        "ACPPPIPEINLINEASSET"
            | "ACPPSUPPORT"
            | "ACPPDB3DISOSPHERESYMBOL"
            | "ACPPEQUIPMENT"
            | "ACPPCONNECTOR"
            | "ACPPASSET"
            | "ACPPDYNAMICASSET"
            | "ACPPDYNAMICOFFPAGE"
    )
}

/// The blocks the object shows, each as a reference that places it.
pub(super) fn blocks(class: &str, entity: &EntityType, record: &AecRecord, document: &Document) -> Option<Vec<Insert>> {
    let block = |from: &AecRecord, frame: &Frame, scale: [f64; 3]| {
        from.reference("block").and_then(|block| placed_block(entity, document, block, frame, scale))
    };
    let mut shown = Vec::new();
    match class {
        "ACPPPIPEINLINEASSET" | "ACPPSUPPORT" | "ACPPDB3DISOSPHERESYMBOL" | "ACPPEQUIPMENT" | "ACPPCONNECTOR" => {
            let frame = part_frame(record)?;
            shown.extend(block(record, &frame, [1.0; 3]));
            // The nozzles of equipment, the gasket and alike of a joint.
            for part in record.fields.iter().filter_map(|field| field.value.as_object()) {
                if let Some(frame) = sub_frame(&frame, part) {
                    shown.extend(block(part, &frame, [1.0; 3]));
                }
            }
        }
        "ACPPASSET" | "ACPPDYNAMICASSET" | "ACPPDYNAMICOFFPAGE" => {
            let (x, z) = (point(record, "x_axis")?.try_normalize()?, point(record, "normal")?.try_normalize()?);
            let frame = Frame { origin: point(record, "position")?, x, y: z.cross(x), z };
            shown.extend(block(record, &frame, ["scale_x", "scale_y", "scale_z"].map(|name| record.real(name).unwrap_or(1.0))));
        }
        _ => return None,
    }
    Some(shown)
}

fn point(record: &AecRecord, name: &str) -> Option<DVec3> {
    record.point(name).map(vec3).filter(|p| p.is_finite())
}

/// The frame of a part: its record leaves the Y axis out.
fn part_frame(record: &AecRecord) -> Option<Frame> {
    let (x, z) = (point(record, "x_axis")?, point(record, "z_axis")?);
    Some(Frame { origin: point(record, "origin")?, x, y: z.cross(x), z })
}

/// Where a piece of a part stands: its matrix, by rows, on the frame of the part.
fn sub_frame(frame: &Frame, part: &AecRecord) -> Option<Frame> {
    let m: Vec<f64> = part.all("transform").filter_map(|value| if let AecValue::Real(v) = value { Some(*v) } else { None }).collect();
    let m: [f64; 12] = m.try_into().ok()?;
    let turn = DMat3::from_cols(frame.x, frame.y, frame.z);
    let column = |k: usize| turn * DVec3::new(m[k], m[4 + k], m[8 + k]);
    Some(Frame { origin: frame.origin + column(3), x: column(0), y: column(1), z: column(2) })
}

/// The lines of an object without a stored picture.
pub(super) fn lines(class: &str, record: &AecRecord) -> Option<Vec<Line>> {
    match class {
        "SLINE" => run_lines(record),
        class if is_solid(class) => Some(body(class, record)?.edges.into_iter().map(|edge| edge.map(|p| p.to_array()).to_vec()).collect()),
        _ => None,
    }
}

/// A P&ID line, open where a symbol sits in it.
fn run_lines(record: &AecRecord) -> Option<Vec<Line>> {
    let vertices: Vec<DVec3> = record.all("vertex").filter_map(|value| if let AecValue::Point(p) = value { Some(vec3(*p)) } else { None }).collect();
    // For every segment the number of its symbols, and then these.
    let mut gaps: Vec<Vec<[DVec3; 2]>> = Vec::new();
    for field in &record.fields {
        match (field.name.as_str(), &field.value) {
            ("inline", AecValue::Long(_)) => gaps.push(Vec::new()),
            ("inline", AecValue::Object(item)) => gaps.last_mut()?.push([point(item, "from")?, point(item, "to")?]),
            _ => {}
        }
    }
    let mut lines = Vec::new();
    let mut line: Line = vec![vertices.first()?.to_array()];
    for (k, end) in vertices.iter().enumerate().skip(1) {
        for [from, to] in gaps.get(k - 1).into_iter().flatten() {
            line.push(from.to_array());
            lines.push(std::mem::replace(&mut line, vec![to.to_array()]));
        }
        line.push(end.to_array());
    }
    lines.push(line);
    lines.retain(|line| line.windows(2).any(|ends| ends[0] != ends[1]));
    Some(lines)
}

pub(super) fn body(class: &str, record: &AecRecord) -> Option<Body> {
    let size = |name: &str| record.real(name).filter(|v| v.is_finite());
    let mut body = Body::default();
    match class {
        "ACPPPIPE" => {
            let (start, end) = (point(record, "start")?, point(record, "end")?);
            let way = (end - start).try_normalize()?;
            let (from, to) = (start + way * size("start_cut")?, end - way * size("end_cut")?);
            round(&mut body, from, to, size("radius")?);
        }
        "ACPPSTRUCTUREBEAM" => {
            let (start, end) = (point(record.object("start_frame")?, "origin")?, point(record.object("end_frame")?, "origin")?);
            let shape = record.object("shape")?;
            member(&mut body, shape, &Frame::read(shape.object("frame")?)?, start, end)?;
        }
        "ACPPSTRUCTUREPLATE" | "ACPPSTRUCTUREGRATING" => {
            let (bottom, top) = (Frame::read(record.object("bottom")?)?, Frame::read(record.object("top")?)?);
            // Triples: what leads to a corner, and the corner.
            let numbers = sizes(record.object("shape")?)?;
            let corners: Vec<DVec2> = numbers.as_chunks::<3>().0.iter().map(|[_, x, y]| DVec2::new(*x, *y)).collect();
            let mut ring: Vec<DVec3> = corners.iter().map(|p| DVec3::from(bottom.at(*p))).collect();
            if ring.len() > 1 && ring.first() == ring.last() {
                ring.pop();
            }
            body.extrude(&[ring], top.origin - bottom.origin);
        }
        "ACPPSTRUCTUREANCHORAGE" => {
            let frame = Frame::read(record)?;
            let half = DVec2::new(size("length")?, size("width")?) / 2.0;
            let ring = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| DVec3::from(frame.at(half * DVec2::new(x, y))));
            body.extrude(&[ring.to_vec()], -frame.z * size("depth")?);
        }
        "ACPPSTRUCTURERAILING" => {
            let (from, to) = (Frame::read(record.object("start_frame")?)?, Frame::read(record.object("end_frame")?)?);
            let run = to.origin - from.origin;
            for rail in ["handrail", "middle_rail", "toe_plate"] {
                let Some(shape) = record.object(rail) else { continue };
                let frame = Frame::read(shape.object("frame")?)?;
                member(&mut body, shape, &frame, frame.origin, frame.origin + run);
            }
            let (post, way) = (record.object("post")?, run.try_normalize()?);
            let frame = Frame::read(post.object("frame")?)?;
            for at in record.text("post_positions")?.split(',').filter_map(|at| at.trim().parse::<f64>().ok()) {
                let foot = from.origin + way * at;
                member(&mut body, post, &frame, foot, foot + frame.z * size("height")?);
            }
        }
        "ACPPSTRUCTURELADDER" => {
            /// From rung to rung, where nothing better is known.
            const RUNGS: f64 = 0.5;
            let frame = Frame::read(record.object("frame")?)?;
            let (length, width) = (size("length")?, size("width")?);
            let side = frame.z * (width / 2.0);
            let radius = |name: &str| Some(sizes(record.object(name)?)?.first()? / 2.0);
            for side in [-side, side] {
                round(&mut body, frame.origin + side, frame.origin + side + frame.x * length, radius("rail")?);
            }
            let rungs = (length / (width * RUNGS)).clamp(1.0, 1000.0) as usize;
            for at in (1..=rungs).map(|k| frame.origin + frame.x * (length * k as f64 / (rungs + 1) as f64)) {
                round(&mut body, at - side, at + side, radius("rung")?);
            }
        }
        _ => return None,
    }
    Some(body)
}

/// A round bar or pipe, with the lines along it that show it from the side.
fn round(body: &mut Body, from: DVec3, to: DVec3, radius: f64) {
    let Some(way) = (to - from).try_normalize().filter(|_| radius > 0.0) else { return };
    let (x, y) = way.any_orthonormal_pair();
    let ring: Vec<DVec3> = (0..SIDES)
        .map(|k| {
            let (sin, cos) = (TAU * k as f64 / SIDES as f64).sin_cos();
            from + (x * cos + y * sin) * radius
        })
        .collect();
    body.edges.extend(ring.iter().step_by(SIDES / 4).map(|p| [*p, *p + (to - from)]));
    body.extrude(&[ring], to - from);
}

/// The numbers that give the section of a steel shape, in units of the drawing.
fn sizes(shape: &AecRecord) -> Option<Vec<f64>> {
    let profile = shape.object("profile")?;
    let unit = profile.real("unit_scale").filter(|unit| *unit > 0.0).unwrap_or(1.0);
    Some(profile.all("size").filter_map(|value| if let AecValue::Real(v) = value { Some(*v * unit) } else { None }).collect())
}

/// A steel member from `start` to `end`, its section in the X and Y axes of `frame`.
fn member(body: &mut Body, shape: &AecRecord, frame: &Frame, start: DVec3, end: DVec3) -> Option<()> {
    const I_SECTION: i32 = 1;
    const ROUND: i32 = 4;
    let sizes = sizes(shape)?;
    let corners: Vec<(f64, f64)> = match (shape.integer("kind")?, &sizes[..]) {
        (ROUND, [diameter, ..]) => {
            round(body, start, end, diameter / 2.0);
            return Some(());
        }
        (I_SECTION, [depth, width, web, flange, ..]) => {
            let (d, b, w, f) = (depth / 2.0, width / 2.0, web / 2.0, depth / 2.0 - flange);
            vec![(-b, -d), (b, -d), (b, -f), (w, -f), (w, f), (b, f), (b, d), (-b, d), (-b, f), (-w, f), (-w, -f), (-b, -f)]
        }
        (_, [depth, width, ..]) => {
            let (d, b) = (depth / 2.0, width / 2.0);
            vec![(-b, -d), (b, -d), (b, d), (-b, d)]
        }
        _ => return None,
    };
    let ring = corners.into_iter().map(|(x, y)| start + frame.x * x + frame.y * y).collect();
    body.extrude(&[ring], end - start);
    Some(())
}
