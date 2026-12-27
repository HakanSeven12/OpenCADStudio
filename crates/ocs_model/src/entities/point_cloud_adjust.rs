//! What the drawing keeps of the adjustment of its point clouds: the group a
//! cloud hangs together with, the targets marked on it, and how the last
//! adjustment moved it.
//!
//! Each is XDATA of the cloud under an application name of its own. A cloud
//! without them was never linked, marked or adjusted.

use document::entities::EntityCommon;
use document::xdata::XDataValue;

/// The application names of the records.
pub const GROUP_APP: &str = "OCS_POINTCLOUD_GROUP";
pub const TARGETS_APP: &str = "OCS_POINTCLOUD_TARGETS";
pub const ADJUST_APP: &str = "OCS_POINTCLOUD_ADJUST";

const VERSION: i16 = 1;

/// What a string of XDATA holds at most, in bytes.
const LONGEST: usize = 255;

fn cut(name: &str) -> String {
    let mut end = name.len().min(LONGEST);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name[..end].to_string()
}

fn flag(on: bool) -> XDataValue {
    XDataValue::Integer16(i16::from(on))
}

/// The values of a record, read one after the other.
struct Values<'a>(std::slice::Iter<'a, XDataValue>);

impl<'a> Values<'a> {
    /// The record of `app`; none without it, or when a later version wrote it.
    fn of(common: &'a EntityCommon, app: &str) -> Option<Self> {
        let mut values = Self(common.extended_data.get_record(app)?.values.iter());
        (values.whole()? == VERSION).then_some(values)
    }

    fn whole(&mut self) -> Option<i16> {
        match self.0.next()? {
            XDataValue::Integer16(v) => Some(*v),
            _ => None,
        }
    }

    fn reals<const N: usize>(&mut self) -> Option<[f64; N]> {
        let mut out = [0.0; N];
        for v in &mut out {
            match self.0.next()? {
                XDataValue::Real(value) => *v = *value,
                _ => return None,
            }
        }
        Some(out)
    }

    fn text(&mut self) -> Option<String> {
        match self.0.next()? {
            XDataValue::String(text) => Some(text.clone()),
            _ => None,
        }
    }
}

fn write(document: &mut document::Document, handle: document::Handle, app: &str, values: Option<Vec<XDataValue>>) {
    let values = values.map(|rest| std::iter::once(XDataValue::Integer16(VERSION)).chain(rest).collect());
    super::dispatch::set_entity_xdata(document, handle, app, values);
}

/// The group a cloud hangs together with, as another program linked it.
#[derive(Clone, Debug, PartialEq)]
pub struct CloudGroup {
    /// Clouds with the same name are one group.
    pub name: String,
    /// Where the cloud lay when it was linked: its origin and its three axes,
    /// in drawing units. The places of a group say how its clouds lie to each
    /// other, wherever the group goes.
    pub place: [f64; 12],
}

impl CloudGroup {
    pub fn of(common: &EntityCommon) -> Option<Self> {
        let mut values = Values::of(common, GROUP_APP)?;
        Some(Self { name: values.text()?, place: values.reals()? })
    }

    /// Writes the group of a cloud, or takes the cloud out with none.
    pub fn write(group: Option<&Self>, document: &mut document::Document, handle: document::Handle) {
        let values = group.map(|g| {
            let name = std::iter::once(XDataValue::String(cut(&g.name)));
            name.chain(g.place.map(XDataValue::Real)).collect()
        });
        write(document, handle, GROUP_APP, values);
    }
}

/// A point of a cloud whose coordinates are known.
#[derive(Clone, Debug, PartialEq)]
pub struct CloudTarget {
    pub name: String,
    /// In the coordinates of the cloud's own file.
    pub at: [f64; 3],
    /// In the drawing.
    pub known: [f64; 3],
    /// False: it only checks the adjustment.
    pub used: bool,
}

/// The targets of a cloud.
pub fn targets_of(common: &EntityCommon) -> Vec<CloudTarget> {
    let Some(mut values) = Values::of(common, TARGETS_APP) else { return Vec::new() };
    let mut one = || Some(CloudTarget { name: values.text()?, used: values.whole()? != 0, at: values.reals()?, known: values.reals()? });
    std::iter::from_fn(&mut one).collect()
}

/// Writes the targets of a cloud; none is no XDATA at all.
pub fn write_targets(targets: &[CloudTarget], document: &mut document::Document, handle: document::Handle) {
    let one = |t: &CloudTarget| {
        let head = [XDataValue::String(cut(&t.name)), flag(t.used)];
        head.into_iter().chain(t.at.into_iter().chain(t.known).map(XDataValue::Real))
    };
    let values = (!targets.is_empty()).then(|| targets.iter().flat_map(one).collect());
    write(document, handle, TARGETS_APP, values);
}

/// How the last adjustment moved a cloud. Lengths are metres, turns radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CloudAdjust {
    /// How far its points moved: the root of the mean square.
    pub moved: f64,
    /// How far it turned.
    pub turned: f64,
    /// How well it is known in east, north and height, and its heading.
    pub accuracy: [f64; 4],
    /// Another pair, a loop or a target checks it.
    pub checked: bool,
}

impl CloudAdjust {
    pub fn of(common: &EntityCommon) -> Option<Self> {
        let mut values = Values::of(common, ADJUST_APP)?;
        let checked = values.whole()? != 0;
        let [moved, turned, east, north, height, heading] = values.reals()?;
        Some(Self { moved, turned, accuracy: [east, north, height, heading], checked })
    }

    pub fn write(&self, document: &mut document::Document, handle: document::Handle) {
        let reals = [self.moved, self.turned].into_iter().chain(self.accuracy).map(XDataValue::Real);
        write(document, handle, ADJUST_APP, Some(std::iter::once(flag(self.checked)).chain(reals).collect()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_records_read_back_as_written() {
        let mut document = document::Document::new();
        let handle = document.add_entity(document::EntityType::Point(Default::default())).expect("added");
        let common = |document: &document::Document| document.get_entity(handle).expect("there").common().clone();
        assert!(CloudGroup::of(&common(&document)).is_none() && targets_of(&common(&document)).is_empty());
        assert!(CloudAdjust::of(&common(&document)).is_none());

        let group = CloudGroup { name: "Group 1".into(), place: std::array::from_fn(|k| 500_000.0 + k as f64 * 0.1) };
        let target = |name: &str, used| CloudTarget { name: name.into(), at: [1.0, -2.0, 1.6], known: [500_000.0, 6_900_000.0, 40.0], used };
        let targets = vec![target("T1", true), target("T2", false)];
        let adjust = CloudAdjust { moved: 0.0123, turned: 0.0004, accuracy: [0.001, 0.002, 0.003, 1e-5], checked: true };
        CloudGroup::write(Some(&group), &mut document, handle);
        write_targets(&targets, &mut document, handle);
        adjust.write(&mut document, handle);
        assert_eq!(CloudGroup::of(&common(&document)), Some(group));
        assert_eq!(targets_of(&common(&document)), targets);
        assert_eq!(CloudAdjust::of(&common(&document)), Some(adjust));

        CloudGroup::write(None, &mut document, handle);
        write_targets(&[], &mut document, handle);
        assert!(CloudGroup::of(&common(&document)).is_none() && targets_of(&common(&document)).is_empty());
    }

    #[test]
    fn a_long_name_is_cut_between_letters() {
        assert_eq!(cut(&"é".repeat(200)).len(), 254);
    }
}
