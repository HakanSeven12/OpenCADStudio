//! The plane of a multileader. Its places and directions are stored as those of
//! the drawing, and its angles in the object coordinates of its normal. There
//! its plane is level, whichever way it stands in the drawing, and so there its
//! text, landing, frame and mask are laid out (measured).

use std::borrow::Cow;

use document::entities::{LeaderContentType, MultiLeader};
use document::types::Vector3;
use glam::DVec3;

use crate::entities::transform::{ocs_axes, WorkingPlane};

pub fn dvec(v: Vector3) -> DVec3 {
    DVec3::new(v.x, v.y, v.z)
}

pub fn vector(v: DVec3) -> Vector3 {
    Vector3::new(v.x, v.y, v.z)
}

/// The object coordinates of a multileader: those of the normal of its content
/// or, without one, of its leaders. For a level one they are the coordinates of
/// the drawing.
pub fn coordinates_of(ml: &MultiLeader) -> WorkingPlane {
    let context = &ml.context;
    let content = match ml.content_type {
        // An empty text can keep a normal that means nothing (measured).
        LeaderContentType::MText if !context.text_string.is_empty() => context.text_normal,
        LeaderContentType::Block if context.has_block_contents => context.block_content_normal,
        _ => Vector3::ZERO,
    };
    let leaders = context.base_direction.cross(&context.base_vertical);
    let normals = [content, leaders].map(|normal| dvec(normal).try_normalize());
    let z = normals[0].or(normals[1]).unwrap_or(DVec3::Z);
    if z.abs_diff_eq(DVec3::Z, 1e-10) {
        return WorkingPlane::default();
    }
    let (x, y) = ocs_axes(z.into());
    WorkingPlane {
        origin: DVec3::ZERO,
        x: x.into(),
        y: y.into(),
        z,
    }
}

/// Make a change that gives a multileader another content, or a text where it
/// had none, and leave it in its plane: a file stores no normal for the content
/// a multileader does not have.
pub fn change_content(ml: &mut MultiLeader, change: impl FnOnce(&mut MultiLeader)) {
    let normal = vector(coordinates_of(ml).z);
    change(ml);
    ml.context.text_normal = normal;
    ml.context.block_content_normal = normal;
}

/// The object coordinates of a multileader that is not level.
pub fn own_plane(ml: &MultiLeader) -> Option<WorkingPlane> {
    Some(coordinates_of(ml)).filter(|plane| !plane.is_identity())
}

/// A multileader in its object coordinates, and those coordinates.
pub fn leveled(ml: &MultiLeader) -> (Cow<'_, MultiLeader>, WorkingPlane) {
    let plane = coordinates_of(ml);
    if plane.is_identity() {
        return (Cow::Borrowed(ml), plane);
    }
    let mut level = ml.clone();
    level_in(&mut level, plane);
    (Cow::Owned(level), plane)
}

/// Take the places and the directions a multileader is drawn by into the
/// coordinates of `plane`.
pub fn level_in(ml: &mut MultiLeader, plane: WorkingPlane) {
    if plane.is_identity() {
        return;
    }
    let place = |at: &mut Vector3| *at = vector(plane.to_local(dvec(*at)));
    let direction = |way: &mut Vector3| *way = vector(plane.vector_to_local(dvec(*way)));
    let context = &mut ml.context;
    place(&mut context.content_base_point);
    place(&mut context.text_location);
    place(&mut context.block_content_location);
    place(&mut context.base_point);
    direction(&mut context.text_normal);
    direction(&mut context.text_direction);
    direction(&mut context.block_content_normal);
    direction(&mut context.base_direction);
    direction(&mut context.base_vertical);
    for root in &mut context.leader_roots {
        place(&mut root.connection_point);
        direction(&mut root.direction);
        for line in &mut root.lines {
            line.points.iter_mut().for_each(place);
        }
    }
}
