//! The lines sections and elevations are taken from, and their pictures.

use super::{arch_data, Frame, Line};
use crate::entities::proxy_graphics::ProxyStyle;
use document::classes::aec::arch::is_cut_component;
use document::classes::aec::{AecRecord, AecValue};
use document::classes::ToolsetEntity;
use document::types::Handle;
use document::EntityType;
use glam::{DVec2, DVec3};

/// The lineweight of what a section cuts, in 0.01 mm.
const CUT_WEIGHT: i16 = 50;

/// The line of a section or an elevation as its record has it.
///
/// ponytail: the sides run square to the line; the record can turn them, to
/// show a wider or a narrower part of the model than the line is long.
pub struct SectionLine {
    /// Where the line starts, along it, and up. It looks along `up` × `right`.
    pub origin: DVec3,
    pub right: DVec3,
    pub up: DVec3,
    /// Its points: along `right`, and away from the eye.
    pub path: Vec<DVec2>,
    /// How far from its two ends it reaches.
    pub depth: [f64; 2],
    /// The heights it shows; `None` for all of the model.
    pub heights: Option<[f64; 2]>,
    /// The objects it shows.
    pub objects: Vec<Handle>,
}

fn read(frame: &Frame, record: &AecRecord) -> Option<SectionLine> {
    // A mirrored line looks the other way: it runs from right to left.
    let hand = frame.x.cross(frame.y).dot(frame.z).signum();
    let path: Vec<DVec2> = record
        .all("vertices")
        .filter_map(|value| match value {
            AecValue::Pair(p) => Some(DVec2::new(p.x * hand, p.y)),
            _ => None,
        })
        .collect();
    let objects = record.all("sectioned").filter_map(|value| match value {
        AecValue::Reference(handle, _) => Some(*handle),
        _ => None,
    });
    let heights = [-record.real("lower_extension")?, record.real("height")?];
    (path.len() > 1).then_some(SectionLine {
        origin: frame.origin,
        right: frame.x * hand,
        up: frame.z,
        path,
        depth: [record.real("start_depth")?, record.real("end_depth")?],
        heights: (record.integer("model_extents")? == 0).then_some(heights),
        objects: objects.collect(),
    })
}

/// The section or elevation line `entity` is.
pub fn section_line(entity: &EntityType) -> Option<SectionLine> {
    let data = arch_data(entity).filter(|data| matches!(data.dxf_name.as_str(), "AEC_BDG_SECTIONLINE" | "AEC_BDG_ELEVLINE"))?;
    let record = data.native_record().ok()?;
    let record = record.body()?;
    read(&Frame::read(record)?, record)
}

/// The line the picture `entity` is taken from.
pub fn sectioned_by(entity: &EntityType) -> Option<Handle> {
    let data = arch_data(entity).filter(|data| data.dxf_name == "AEC_2D_SECTION")?;
    data.native_record().ok()?.body()?.reference("section_line")
}

/// A section line from above: the line, the sides of what it shows, and at
/// each end an arrow the way it looks. One that looks up or down shows the
/// rectangle it covers.
pub(super) fn line_plan(frame: &Frame, record: &AecRecord) -> Option<Vec<Line>> {
    let line = read(frame, record)?;
    let frame = Frame { x: line.right, ..*frame };
    let (first, last) = (line.path[0], line.path[line.path.len() - 1]);
    if frame.z.z.abs() < 0.5 {
        let up = frame.z * record.real("height")?;
        let [a, b] = [first, last].map(|end| DVec3::from(frame.at(end)));
        return Some(vec![[a, b, b + up, a + up, a].map(|p| p.to_array()).to_vec()]);
    }
    let far = [first + DVec2::Y * line.depth[0], last + DVec2::Y * line.depth[1]];
    let arrow = (0.15 * (line.depth[0] + line.depth[1]) / 2.0).min(0.1 * first.distance(last));
    let mut lines = vec![frame.line(line.path.iter().copied()), frame.line([first, far[0], far[1], last])];
    for end in [first, last] {
        let [side, tip] = [DVec2::X * arrow / 2.0, DVec2::Y * arrow];
        lines.push(frame.line([end - side, end + tip, end + side, end - side]));
    }
    Some(lines)
}

/// The lines of a picture, each with the number of its display component.
pub(super) fn picture(frame: &Frame, record: &AecRecord) -> Option<Vec<(i32, Line)>> {
    let segments = record.items("groups").flat_map(|group| group.items("segments"));
    let line = |segment: &AecRecord| {
        let end = |name: &str| match segment.get(name) {
            Some(AecValue::Pair(p)) => Some(DVec2::new(p.x, p.y)),
            _ => None,
        };
        Some((segment.integer("component")?, frame.line([end("from")?, end("to")?])))
    };
    segments.map(line).collect()
}

/// The lines of a picture, what the section cuts in heavy ones.
pub(super) fn styled_picture(data: &ToolsetEntity) -> Option<Vec<(ProxyStyle, Line)>> {
    let record = data.native_record().ok()?;
    let record = record.body()?;
    let style = |component| match is_cut_component(component) {
        true => ProxyStyle { lineweight: CUT_WEIGHT, ..ProxyStyle::default() },
        false => ProxyStyle::default(),
    };
    let lines = picture(&Frame::read(record)?, record)?;
    Some(lines.into_iter().map(|(component, line)| (style(component), line)).collect())
}
