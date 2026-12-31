//! A line that follows another line at a fixed distance (#3765). The source is
//! a line of the same drawing or one inside a block or an external reference.
//! The relation is XDATA on the following line, which stays an ordinary LINE
//! for every reader that does not know it.
use document::entities::Line;
use document::types::Vector3;
use document::xdata::{ExtendedData, XDataValue};
use document::{Document, EntityType, Handle};

use super::dispatch;

pub const APP: &str = "OCS_FOLLOW_LINE";

/// One object on the way from the outermost block reference to the source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// The object in this drawing. An external reference's objects are copies
    /// that last one session, so a file holds a null handle for them.
    pub object: Handle,
    /// For an object of an external reference, its handle in that drawing.
    pub in_reference: Option<Handle>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Follow {
    /// Distance to the source; positive is left of it, looking from its start
    /// to its end in its own drawing.
    pub offset: f64,
    /// Where the relation last put the line. A line found elsewhere was
    /// changed by hand.
    pub start: Vector3,
    pub end: Vector3,
    /// The source line itself, or the block reference that shows it.
    pub root: Handle,
    /// From inside `root` down to the source line; empty for a plain line.
    pub path: Vec<Step>,
}

fn close(a: Vector3, b: Vector3) -> bool {
    let size = [a.x, a.y, a.z].iter().fold(1.0f64, |m, c| m.max(c.abs()));
    [a.x - b.x, a.y - b.y, a.z - b.z]
        .iter()
        .all(|d| d.abs() <= size * 1e-9)
}

/// Whether `line` runs from `ends.0` to `ends.1`.
pub fn is_at(line: &Line, ends: (Vector3, Vector3)) -> bool {
    close(line.start, ends.0) && close(line.end, ends.1)
}

/// `source` moved sideways in plan by `offset`, positive to its left.
pub fn parallel(source: (Vector3, Vector3), offset: f64) -> Option<(Vector3, Vector3)> {
    let (dx, dy) = (source.1.x - source.0.x, source.1.y - source.0.y);
    let length = dx.hypot(dy);
    if !(length.is_finite() && offset.is_finite()) || length < 1e-12 {
        return None;
    }
    let by = Vector3::new(-dy / length * offset, dx / length * offset, 0.0);
    Some((source.0 + by, source.1 + by))
}

/// How far `point` lies to the left of `source` in plan.
pub fn distance_left_of(source: (Vector3, Vector3), point: Vector3) -> f64 {
    let (dx, dy) = (source.1.x - source.0.x, source.1.y - source.0.y);
    (dx * (point.y - source.0.y) - dy * (point.x - source.0.x)) / dx.hypot(dy)
}

impl Follow {
    pub fn read(data: &ExtendedData) -> Option<Self> {
        let values = &data.get_record(APP)?.values;
        let [XDataValue::Real(offset), XDataValue::Point3D(start), XDataValue::Point3D(end), XDataValue::Handle(root), steps @ ..] =
            values.as_slice()
        else {
            return None;
        };
        if steps.len() % 2 != 0 {
            return None;
        }
        let path = steps
            .as_chunks::<2>().0
            .iter()
            .map(|step| {
                let [XDataValue::String(source), XDataValue::Handle(object)] = step else {
                    return None;
                };
                let in_reference = match source.as_str() {
                    "" => None,
                    source => Some(Handle::new(u64::from_str_radix(source, 16).ok()?)),
                };
                Some(Step { object: *object, in_reference })
            })
            .collect::<Option<_>>()?;
        Some(Self { offset: *offset, start: *start, end: *end, root: *root, path })
    }

    pub fn values(&self) -> Vec<XDataValue> {
        let mut values = vec![
            XDataValue::Real(self.offset),
            XDataValue::Point3D(self.start),
            XDataValue::Point3D(self.end),
            XDataValue::Handle(self.root),
        ];
        for step in &self.path {
            let source = step.in_reference.map(|h| format!("{:X}", h.value()));
            values.push(XDataValue::String(source.unwrap_or_default()));
            values.push(XDataValue::Handle(step.object));
        }
        values
    }

    /// The objects from the outermost one down to the source line.
    pub fn chain(&self) -> Vec<Handle> {
        std::iter::once(self.root)
            .chain(self.path.iter().map(|step| step.object))
            .collect()
    }
}

/// The relation of the line `handle`, if it has one.
pub fn of(doc: &Document, handle: Handle) -> Option<Follow> {
    match doc.get_entity(handle)? {
        EntityType::Line(line) => Follow::read(&line.common.extended_data),
        _ => None,
    }
}

/// Every line of the drawing that follows another one.
pub fn followers(doc: &Document) -> Vec<Handle> {
    if !doc.app_ids.contains(APP) {
        return Vec::new();
    }
    doc.entities()
        .filter(|entity| {
            matches!(entity, EntityType::Line(line)
                if line.common.extended_data.get_record(APP).is_some())
        })
        .map(|entity| entity.common().handle)
        .collect()
}

/// Write the relation of the line `handle`; `None` ends it.
pub fn set(doc: &mut Document, handle: Handle, follow: Option<&Follow>) {
    dispatch::set_entity_xdata(doc, handle, APP, follow.map(Follow::values));
}

/// Point the steps inside the reference whose inserts `placed` accepts at
/// `object_of` their handle in the reference's own drawing; null where it
/// gives none. With `bound` the reference became a block of this drawing, so
/// its objects are this drawing's own from now on.
pub fn relink(
    doc: &mut Document,
    placed: impl Fn(Handle) -> bool,
    bound: bool,
    object_of: impl Fn(Handle) -> Option<Handle>,
) {
    for handle in followers(doc) {
        let Some(mut follow) = of(doc, handle) else {
            continue;
        };
        let Some(at) = follow.chain().iter().position(|h| placed(*h)) else {
            continue;
        };
        let before = follow.clone();
        for step in &mut follow.path[at..] {
            if let Some(source) = step.in_reference {
                step.object = object_of(source).unwrap_or(Handle::NULL);
                if bound {
                    step.in_reference = None;
                }
            }
        }
        if follow != before {
            set(doc, handle, Some(&follow));
        }
    }
}
