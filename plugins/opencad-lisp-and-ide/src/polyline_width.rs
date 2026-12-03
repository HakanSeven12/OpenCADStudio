//! Widths of an LWPOLYLINE in `entget` / `entmake` / `entmod`: group 43 (one width for
//! every segment) next to the start and end width of each vertex (40 / 41).
//!
//! A drawing can hold the constant width only (the vertices at 0), so the width of a
//! segment is the constant one when that is set.
//! - `entget` gives 43 when every segment has one width, and each vertex its real widths.
//! - A 43 in an `entmake` or `entmod` list gives every segment that width, whatever the
//!   vertices of the list say.
//! - A list without 43 that gives vertices keeps their own widths.

use super::dxf_to_f64;
use lisp_cad::bridge::DxfValue;
use ocs_plugin_api::host::codec::entities::LwPolyline;

/// The start and end width of each vertex.
pub(super) fn widths(p: &LwPolyline) -> Vec<(f64, f64)> {
    p.vertices
        .iter()
        .map(|v| {
            if p.constant_width != 0.0 {
                (p.constant_width, p.constant_width)
            } else {
                (v.start_width, v.end_width)
            }
        })
        .collect()
}

/// The one width every segment has; `None` when they differ.
pub(super) fn constant(p: &LwPolyline) -> Option<f64> {
    if p.constant_width != 0.0 {
        return Some(p.constant_width);
    }
    let first = p.vertices.first().map_or(0.0, |v| v.start_width);
    p.vertices
        .iter()
        .all(|v| v.start_width == first && v.end_width == first)
        .then_some(first)
}

/// Gives every segment the width `w`.
pub(super) fn set_constant(p: &mut LwPolyline, w: f64) {
    p.constant_width = w;
    for v in &mut p.vertices {
        v.start_width = w;
        v.end_width = w;
    }
}

/// The value of group 43 in a list.
pub(super) fn group_43(elist: &[(i16, DxfValue)]) -> Option<f64> {
    elist
        .iter()
        .find(|(c, _)| *c == 43)
        .and_then(|(_, v)| dxf_to_f64(v))
}

/// After the groups of an `entmake` / `entmod` list are in `p`.
/// `new_vertices`: the list gave the vertices (and with them their widths).
pub(super) fn apply(p: &mut LwPolyline, elist: &[(i16, DxfValue)], new_vertices: bool) {
    if let Some(w) = group_43(elist) {
        set_constant(p, w);
    } else if new_vertices {
        p.constant_width = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{apply_elist_to_entity, dxf_to_entity, entity_to_dxf};
    use lisp_cad::bridge::DxfValue;
    use ocs_plugin_api::host::codec::entities::EntityType;

    type List = Vec<(i16, DxfValue)>;

    fn pline(extra: &[(i16, DxfValue)], verts: &[&[(i16, f64)]]) -> List {
        let mut l: List = vec![
            (0, DxfValue::Str("LWPOLYLINE".into())),
            (70, DxfValue::Int(0)),
        ];
        l.extend_from_slice(extra);
        for (i, v) in verts.iter().enumerate() {
            l.push((10, DxfValue::Point([i as f64 * 10.0, 0.0, 0.0])));
            l.extend(v.iter().map(|(c, w)| (*c, DxfValue::Real(*w))));
        }
        l
    }

    fn real(l: &[(i16, DxfValue)], code: i16) -> Vec<f64> {
        l.iter()
            .filter(|(c, _)| *c == code)
            .map(|(_, v)| match v {
                DxfValue::Real(r) => *r,
                other => panic!("group {code}: {other:?}"),
            })
            .collect()
    }

    fn make(l: &[(i16, DxfValue)]) -> EntityType {
        dxf_to_entity(l, "0", None).expect("entmake LWPOLYLINE")
    }

    const VARYING: &[&[(i16, f64)]] = &[&[(40, 0.2), (41, 0.4)], &[(40, 1.0), (41, 0.0)], &[]];

    // Reference: entmake with 43 gives every segment that width, even when the vertices
    // of the list say otherwise; entget then lists 43 and the same width per vertex.
    #[test]
    fn group_43_at_entmake_sets_every_width() {
        let l = entity_to_dxf(&make(&pline(&[(43, DxfValue::Real(0.5))], VARYING)));
        assert_eq!(real(&l, 43), vec![0.5]);
        assert_eq!(real(&l, 40), vec![0.5; 3]);
        assert_eq!(real(&l, 41), vec![0.5; 3]);
        let at_70 = l.iter().position(|(c, _)| *c == 70).unwrap();
        assert_eq!(l[at_70 + 1].0, 43, "43 comes right after 70");
    }

    // Reference: 43 only when every width is equal (0 included).
    #[test]
    fn entget_gives_43_only_for_one_width() {
        let none = entity_to_dxf(&make(&pline(&[], &[&[], &[], &[]])));
        assert_eq!(real(&none, 43), vec![0.0]);
        let equal = entity_to_dxf(&make(&pline(
            &[],
            &[
                &[(40, 0.3), (41, 0.3)],
                &[(40, 0.3), (41, 0.3)],
                &[(40, 0.3), (41, 0.3)],
            ],
        )));
        assert_eq!(real(&equal, 43), vec![0.3]);
        let varying = entity_to_dxf(&make(&pline(&[], VARYING)));
        assert!(real(&varying, 43).is_empty());
        assert_eq!(real(&varying, 40), vec![0.2, 1.0, 0.0]);
    }

    // Reference: entmod that adds or changes only 43 sets the width of all segments.
    #[test]
    fn group_43_at_entmod_sets_every_width() {
        let mut e = make(&pline(&[], VARYING));
        let mut l = entity_to_dxf(&e);
        l.push((43, DxfValue::Real(0.7)));
        apply_elist_to_entity(&mut e, &l, None, None);
        let after = entity_to_dxf(&e);
        assert_eq!(real(&after, 43), vec![0.7]);
        assert_eq!(real(&after, 40), vec![0.7; 3]);

        let mut l = entity_to_dxf(&e);
        let i = l.iter().position(|(c, _)| *c == 43).unwrap();
        l[i].1 = DxfValue::Real(0.9);
        apply_elist_to_entity(&mut e, &l, None, None);
        assert_eq!(real(&entity_to_dxf(&e), 41), vec![0.9; 3]);
    }

    // Reference: with 43 still in the list, a changed 40 does nothing (43 wins); without
    // 43 the vertices keep their own widths.
    #[test]
    fn vertex_widths_count_only_without_43() {
        let mut e = make(&pline(&[(43, DxfValue::Real(0.5))], &[&[], &[], &[]]));
        let mut l = entity_to_dxf(&e);
        let i = l.iter().position(|(c, _)| *c == 40).unwrap();
        l[i].1 = DxfValue::Real(0.1);
        apply_elist_to_entity(&mut e, &l, None, None);
        assert_eq!(real(&entity_to_dxf(&e), 40), vec![0.5; 3]);

        l.retain(|(c, _)| *c != 43);
        apply_elist_to_entity(&mut e, &l, None, None);
        let after = entity_to_dxf(&e);
        assert!(real(&after, 43).is_empty());
        assert_eq!(real(&after, 40), vec![0.1, 0.5, 0.5]);
    }
}
