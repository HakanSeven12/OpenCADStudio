//! The dependents lookup (API v47, stage S03c): the objects that depend on
//! one civil object.
//!
//! `entity.dependents@1` ([`crate::plugin::reads`]) answers the bounded
//! list; the delete stage (S05) reuses the same lookup for its dependency
//! closure. The lookup scans the document's entities once and knows these
//! dependencies in this version:
//!
//! - **The profiles of an alignment.** The alignment's own class-body
//!   references name the profiles that belong to it — the walk
//!   `newest_profile` (`app::civil`) uses to find an alignment's newest
//!   profile, kept for every profile instead of the newest one.
//! - **The offset alignments of an alignment.** An offset alignment names
//!   its parent as its last reference (`alignment_offset_parent`).
//!
//! Not known in this version: the surface profiles that name a surface. A
//! surface profile carries its surface in its reference stream, and no
//! decode function reads that reference back, so the host cannot tell
//! which surface a profile samples. Nothing here writes.
//!
//! For the delete stage (S05b) the module also answers which **named point
//! groups list a point** ([`groups_listing_point`]): the list
//! `entity.delete@1` refuses a point on, and the list its `cascade` removes
//! the point from.

use document::entities::{EntityType, ExtendedEntityData};
use document::Handle;

/// One dependent: the kind id of the object that depends on the requested
/// one, and its handle.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Dependent {
    pub kind: &'static str,
    pub handle: Handle,
}

/// The DXF name an arch record carries to be a profile of an alignment.
const PROFILE_DXF: &str = "AECC_PROFILE";

/// The DXF name an arch record carries to be an alignment.
const ALIGNMENT_DXF: &str = "AECC_ALIGNMENT";

/// The arch record of `handle`, when it is an extended entity of `dxf_name`
/// — the same recognition the kind registry reads go through.
fn arch_named<'a>(
    document: &'a document::Document,
    handle: Handle,
    dxf_name: &str,
) -> Option<&'a document::classes::ToolsetEntity> {
    let EntityType::Extended(extended) = document.get_entity(handle)? else {
        return None;
    };
    let ExtendedEntityData::Civil(data) = &extended.data else {
        return None;
    };
    (data.dxf_name == dxf_name).then_some(data)
}

/// Every dependency of `target` this version knows, in scan order — the
/// document's entity order, an alignment's profiles in its reference
/// order, each handle once. The scan visits every entity of the document
/// once; when the visit would pass `cap` rows examined, it stops with
/// `Err(rows)` and no partial list. Pure read.
pub(crate) fn dependents_of(
    document: &document::Document,
    target: Handle,
    cap: u64,
) -> Result<Vec<Dependent>, usize> {
    let mut found: Vec<Dependent> = Vec::new();
    // Handles reported once: an alignment's references may name the same
    // profile twice, and the total must count dependents, not references.
    let mut seen: rustc_hash::FxHashSet<u64> = rustc_hash::FxHashSet::default();
    let mut examined = 0usize;
    for entity in document.entities() {
        examined += 1;
        if u64::try_from(examined).unwrap_or(u64::MAX) > cap {
            return Err(examined);
        }
        let EntityType::Extended(extended) = entity else {
            continue;
        };
        let ExtendedEntityData::Civil(data) = &extended.data else {
            continue;
        };
        if data.dxf_name != ALIGNMENT_DXF {
            continue;
        }
        let handle = extended.common.handle;
        if handle == target {
            // The target alignment's own references name its profiles, the
            // way `newest_profile` finds the newest one of them.
            for (value, _) in data.typed_handles() {
                let referenced = Handle::new(value);
                if value == 0 || !seen.insert(value) {
                    continue;
                }
                if arch_named(document, referenced, PROFILE_DXF).is_some() {
                    found.push(Dependent {
                        kind: "profile",
                        handle: referenced,
                    });
                }
            }
        } else if data.alignment_offset_parent() == Some(target.value())
            && seen.insert(handle.value())
        {
            found.push(Dependent {
                kind: "alignment",
                handle,
            });
        }
    }
    Ok(found)
}

// ------------------------------------------------- the groups of a point

/// One named point group whose member list carries a point's number.
#[derive(Debug)]
pub(crate) struct PointGroupListing {
    pub handle: Handle,
    /// The group's name as its record carries it (the first text, the way
    /// the reads serve it); empty when the record names none.
    pub name: String,
}

/// The DXF name an arch object carries to be a point group.
const POINT_GROUP_DXF: &str = "AECC_POINT_PG";

/// The text the drawing's automatic group (`_All Points`) carries in its
/// record; its members resolve from its query instead of being its own.
const ALL_POINTS_MARKER: &str = "AeccImpAllPointsPG";

/// The named point groups whose member list carries `number`, in scan
/// order — the list the delete op checks before it removes a point, and
/// the list its `cascade` removes the point from. The automatic group
/// `_All Points` is left out: every point of the drawing is its member by
/// the query it resolves, and the host's own point functions rewrite its
/// record from the point database whenever a point changes, so a point
/// leaves it through the change itself. The scan visits every object of
/// the document once; when the visit would pass `cap` rows examined, it
/// stops with `Err(rows)` and no partial list. Pure read.
pub(crate) fn groups_listing_point(
    document: &document::Document,
    number: u32,
    cap: u64,
) -> Result<Vec<PointGroupListing>, usize> {
    let mut found: Vec<PointGroupListing> = Vec::new();
    let mut examined = 0usize;
    for object in document.objects.values() {
        examined += 1;
        if u64::try_from(examined).unwrap_or(u64::MAX) > cap {
            return Err(examined);
        }
        let document::objects::ObjectType::Civil(record) = object else {
            continue;
        };
        if record.dxf_name != POINT_GROUP_DXF {
            continue;
        }
        let decoded = record.decode();
        if decoded.strings.iter().any(|s| s == ALL_POINTS_MARKER) {
            continue;
        }
        if record.point_group_numbers().contains(&number) {
            found.push(PointGroupListing {
                handle: record.handle,
                name: decoded
                    .strings
                    .first()
                    .filter(|name| !name.is_empty())
                    .cloned()
                    .unwrap_or_default(),
            });
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::reads::test_support::{alignment, drawing, profile};
    use document::classes::aec::civil as c3d;

    /// The lookup answers the profiles of the alignment and the offset
    /// alignments whose parent it is, and nothing for an object nothing
    /// depends on.
    #[test]
    fn the_lookup_answers_profiles_and_offset_alignments_of_an_alignment() {
        let mut document = drawing();
        let target = alignment(&mut document, "AL-T");
        let child = alignment(&mut document, "AL-B");
        let first = profile(&mut document, target, "PROF-1");
        let second = profile(&mut document, target, "PROF-2");
        profile(&mut document, child, "PROF-3");
        let offset = c3d::add_offset_alignment(&mut document, target, "OFF", 10.0, None, None)
            .expect("the test offset alignment is created");
        let found = dependents_of(&document, target, u64::MAX).expect("under the cap");
        let named: Vec<(&str, Handle)> = found
            .iter()
            .map(|dependent| (dependent.kind, dependent.handle))
            .collect();
        assert_eq!(
            named,
            vec![
                ("profile", first),
                ("profile", second),
                ("alignment", offset)
            ],
            "the alignment's profiles in reference order, then the offset alignment"
        );
        // The child alignment's profile names nobody: an alignment is no
        // dependent of an alignment that merely shares the drawing.
        assert!(dependents_of(&document, child, u64::MAX)
            .expect("under the cap")
            .iter()
            .all(|dependent| dependent.kind == "profile"));
        // The profile kind's dependents are not known in this version.
        assert!(dependents_of(&document, first, u64::MAX)
            .expect("under the cap")
            .is_empty());
    }

    /// The scan cap stops the scan with the rows examined and no partial
    /// list; a cap that fits answers whole.
    #[test]
    fn the_scan_stops_at_its_cap_with_no_partial_list() {
        let mut document = drawing();
        let target = alignment(&mut document, "AL-CAP");
        profile(&mut document, target, "PROF-CAP");
        let entities = document.entities().count();
        assert!(entities >= 2, "the alignment and its profile are there");
        let outcome = dependents_of(&document, target, entities as u64 - 1);
        let examined = outcome.expect_err("the cap stops the scan");
        assert_eq!(examined, entities, "the row that passed the cap");
        let found = dependents_of(&document, target, entities as u64)
            .expect("a cap that fits answers whole");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, "profile");
    }

    /// An empty drawing names no dependents for any handle.
    #[test]
    fn an_empty_drawing_holds_no_dependents() {
        let document = document::Document::default();
        let found =
            dependents_of(&document, Handle::new(0x2A), u64::MAX).expect("nothing to scan past");
        assert!(found.is_empty());
    }

    /// The named point groups whose member list carries a point's number,
    /// in scan order; the automatic group `_All Points` is left out, and
    /// the scan cap stops it with the rows examined and no partial list.
    #[test]
    fn the_group_lookup_answers_the_named_groups_listing_a_number() {
        let mut document = drawing();
        let _point = c3d::add_cogo_point(
            &mut document,
            None,
            document::types::Vector3::new(1.0, 2.0, 3.0),
            None,
            None,
            None,
        )
        .expect("the test point is created");
        let number = c3d::cogo_points(&document)[0].number;
        let listed = c3d::add_point_group(&mut document, "Listed", None, &[number])
            .expect("the listing group is created");
        // A group whose member list stays empty: the codec takes numbers the
        // drawing does not have and resolves none of them.
        let other = c3d::add_point_group(&mut document, "Other", None, &[999_999])
            .expect("an empty group is created");
        let found = groups_listing_point(&document, number, u64::MAX).expect("under the cap");
        assert_eq!(
            found.iter().map(|g| g.handle).collect::<Vec<_>>(),
            vec![listed],
            "only the group whose list carries the number"
        );
        assert_eq!(found[0].name, "Listed");
        // A number no named group carries, and the automatic group's own
        // record (which lists every point): both answer empty.
        assert!(groups_listing_point(&document, 999, u64::MAX)
            .expect("under the cap")
            .is_empty());
        assert_ne!(other, listed);
        // The cap stops the scan with the rows examined.
        let objects = document.objects.len();
        let examined = groups_listing_point(&document, number, objects as u64 - 1)
            .expect_err("the cap stops the scan");
        assert_eq!(examined, objects);
    }
}
