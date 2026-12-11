//! A COGO point's coordinate status (where its coordinates come from)
//! and source file (the survey file it was imported from) (#4613). It is stored as a user-defined point property (an enumeration
//! in the "Survey" classification), so it travels with the drawing and
//! shows and edits in Properties like any other point property.
//!
//! IMPORTJOBXML sets it from the controller's records; ADJUSTNETWORK holds
//! the Control points, never moves a Control point it does not hold, and
//! marks the points it moves Adjusted.

use document::classes::civil::{self as c3d, CogoPoint, PropertyValue};
use document::Handle;

const CLASSIFICATION: &str = "Survey";
const PROPERTY: &str = "Coordinate status";
const DESCRIPTION: &str = "Where the point's coordinates come from: keyed in, surveyed, adjusted by a network adjustment, or control.";

/// The statuses, in the order of the property's choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    KeyedIn,
    Surveyed,
    Adjusted,
    Control,
}

const SOURCE: &str = "Source file";
const SOURCE_DESCRIPTION: &str = "The survey file the point was imported from.";

const CHOICES: [&str; 4] = ["Keyed in", "Surveyed", "Adjusted", "Control"];
const ALL: [Status; 4] = [
    Status::KeyedIn,
    Status::Surveyed,
    Status::Adjusted,
    Status::Control,
];

impl Status {
    fn index(self) -> u32 {
        ALL.iter().position(|s| *s == self).unwrap_or(0) as u32
    }

    /// The status as Properties shows it.
    pub(crate) fn label(self) -> &'static str {
        CHOICES[self.index() as usize]
    }

    /// The status of a JobXML point: the controller's Control class wins,
    /// then how it was made. Copied and other points get none: the file
    /// does not say where their coordinates come from.
    pub(crate) fn of_job_point(p: &ocs_survey::SurveyPoint) -> Option<Status> {
        if p.classification
            .as_deref()
            .is_some_and(|c| c.eq_ignore_ascii_case("Control"))
        {
            return Some(Status::Control);
        }
        match p.source {
            ocs_survey::PointSource::KeyedIn => Some(Status::KeyedIn),
            ocs_survey::PointSource::Gnss | ocs_survey::PointSource::TotalStation => {
                Some(Status::Surveyed)
            }
            ocs_survey::PointSource::Copied | ocs_survey::PointSource::Other => None,
        }
    }
}

/// How good coordinates of a status are: Control, then Adjusted, then
/// Surveyed, then Keyed in, then none (a point drawn by hand or copied).
fn rank(s: Option<Status>) -> u8 {
    s.map_or(0, |s| s.index() as u8 + 1)
}

/// Whether coordinates with status `incoming` replace a point's with
/// status `existing`: only when they are as good or better, so a Control
/// or Adjusted point is never overwritten by a lower status. At the same
/// status the newer coordinates win.
pub(crate) fn replaces(existing: Option<Status>, incoming: Option<Status>) -> bool {
    rank(incoming) >= rank(existing)
}

/// The key of the drawing's coordinate status property, if it has one.
pub(crate) fn key(doc: &document::Document) -> Option<String> {
    c3d::point_properties(doc)
        .into_iter()
        .find(|p| {
            p.classification.eq_ignore_ascii_case(CLASSIFICATION)
                && p.name.eq_ignore_ascii_case(PROPERTY)
                && p.choices.len() == CHOICES.len()
                && p.choices.iter().zip(CHOICES).all(|(a, b)| a == b)
        })
        .map(|p| p.key)
}

/// Add a property with `add` to the Survey classification, adding the
/// classification first when the drawing has none.
fn add_in_classification(
    doc: &mut document::Document,
    add: impl Fn(&mut document::Document) -> Result<String, document::DxfError>,
) -> Result<String, String> {
    let has_classification = c3d::point_properties(doc)
        .iter()
        .any(|p| p.classification.eq_ignore_ascii_case(CLASSIFICATION));
    match add(doc) {
        Ok(k) => Ok(k),
        Err(_) if !has_classification => {
            // An empty classification lists no property: adding it fails
            // when it is there already, which is fine.
            let _ = c3d::add_point_property_classification(doc, CLASSIFICATION);
            add(doc).map_err(|e| e.to_string())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// The key of the coordinate status property, added (with its
/// classification) when the drawing has none.
pub(crate) fn ensure(doc: &mut document::Document) -> Result<String, String> {
    if let Some(k) = key(doc) {
        return Ok(k);
    }
    add_in_classification(doc, |doc| {
        c3d::add_point_choice_property(
            doc,
            CLASSIFICATION,
            PROPERTY,
            DESCRIPTION,
            &CHOICES,
            Status::Surveyed.index(),
            false,
        )
    })
}

/// The key of the drawing's source file property, if it has one.
pub(crate) fn source_key(doc: &document::Document) -> Option<String> {
    c3d::point_properties(doc)
        .into_iter()
        .find(|p| {
            p.classification.eq_ignore_ascii_case(CLASSIFICATION)
                && p.name.eq_ignore_ascii_case(SOURCE)
                && matches!(p.default, PropertyValue::Text(_))
        })
        .map(|p| p.key)
}

/// The key of the source file property (the file a point was imported
/// from), added when the drawing has none.
pub(crate) fn ensure_source(doc: &mut document::Document) -> Result<String, String> {
    if let Some(k) = source_key(doc) {
        return Ok(k);
    }
    add_in_classification(doc, |doc| {
        c3d::add_point_property(
            doc,
            CLASSIFICATION,
            SOURCE,
            SOURCE_DESCRIPTION,
            PropertyValue::Text(String::new()),
            false,
            None,
        )
    })
}

/// Give point `point` the source file `file`.
pub(crate) fn set_source(
    doc: &mut document::Document,
    point: Handle,
    key: &str,
    file: &str,
) -> Result<(), String> {
    c3d::set_cogo_point_property(doc, point, key, Some(PropertyValue::Text(file.to_string())))
        .map_err(|e| e.to_string())
}

/// The status point `p` holds under `key`.
pub(crate) fn of(p: &CogoPoint, key: &str) -> Option<Status> {
    p.properties.iter().find_map(|(k, v)| match v {
        PropertyValue::Choice(i) if k == key => ALL.get(*i as usize).copied(),
        _ => None,
    })
}

/// Give point `point` the status `status`.
pub(crate) fn set(
    doc: &mut document::Document,
    point: Handle,
    key: &str,
    status: Status,
) -> Result<(), String> {
    c3d::set_cogo_point_property(doc, point, key, Some(PropertyValue::Choice(status.index())))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::types::Vector3;

    #[test]
    fn the_status_is_a_point_property() {
        let mut app = crate::app::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;
        let h = c3d::add_cogo_point(doc, Some(1), Vector3::new(1.0, 2.0, 3.0), None, None, None)
            .unwrap();
        assert_eq!(key(doc), None);
        let k = ensure(doc).unwrap();
        assert_eq!(ensure(doc).unwrap(), k, "added once");
        set(doc, h, &k, Status::Control).unwrap();
        let p = &c3d::cogo_points(doc)[0];
        assert_eq!(of(p, &k), Some(Status::Control));
        set(doc, h, &k, Status::Adjusted).unwrap();
        assert_eq!(of(&c3d::cogo_points(doc)[0], &k), Some(Status::Adjusted));
        let s = ensure_source(doc).unwrap();
        assert_eq!(ensure_source(doc).unwrap(), s, "added once");
        assert_eq!(ensure(doc).unwrap(), k, "the status is kept");
        set_source(doc, h, &s, "day one.jxl").unwrap();
        let p = &c3d::cogo_points(doc)[0];
        assert!(p
            .properties
            .contains(&(s.clone(), PropertyValue::Text("day one.jxl".into()))));
        assert_eq!(of(p, &k), Some(Status::Adjusted));
    }

    #[test]
    fn better_coordinates_win() {
        use Status::*;
        let order = [
            None,
            Some(KeyedIn),
            Some(Surveyed),
            Some(Adjusted),
            Some(Control),
        ];
        for (i, a) in order.iter().enumerate() {
            for (j, b) in order.iter().enumerate() {
                assert_eq!(replaces(*a, *b), j >= i, "{a:?} by {b:?}");
            }
        }
        assert_eq!(Control.label(), "Control");
        assert_eq!(KeyedIn.label(), "Keyed in");
    }
}
