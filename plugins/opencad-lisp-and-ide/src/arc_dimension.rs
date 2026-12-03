//! `entmake` of an arc length dimension (ARC_DIMENSION), as `vla-AddDimArc` makes it.
//!
//! Points: 15 the center, 13 and 14 the ends of the arc, 10 a point on the dimension
//! arc (its distance to the center is the radius of the dimension line), 11 the text.
//! The list of a drawing has groups 40, 41, 70 and 71 twice: in the common dimension
//! part and in the arc part. The arc part comes after the center (15): there 40 / 41
//! are the start / end of the measured arc, 70 says it is a partial arc, 71 that it has
//! a leader (from 16 to 17).
//! Without a start and an end the measured arc is the one between 13 and 14 that the
//! point in group 10 lies on, as the reference does.

use super::{dxf_to_f64, dxf_to_i64};
use lisp_cad::bridge::DxfValue;
use ocs_plugin_api::host::codec::entities::DimensionArc;
use ocs_plugin_api::host::codec::types::Vector3;

pub(super) const DXF_NAME: &str = "ARC_DIMENSION";

const TAU: f64 = std::f64::consts::TAU;

fn point(groups: &[(i16, DxfValue)], code: i16) -> Option<Vector3> {
    groups.iter().find_map(|(c, v)| match v {
        DxfValue::Point(p) if *c == code => Some(Vector3::new(p[0], p[1], p[2])),
        _ => None,
    })
}

fn angle(center: Vector3, at: Vector3) -> f64 {
    (at.y - center.y).atan2(at.x - center.x)
}

/// Start and end angle (end > start) of the arc from `first` to `second` that holds `at`.
pub(super) fn measured_arc(
    center: Vector3,
    first: Vector3,
    second: Vector3,
    at: Vector3,
) -> (f64, f64) {
    let a1 = angle(center, first);
    let a2 = angle(center, second);
    let sweep = (a2 - a1).rem_euclid(TAU);
    if (angle(center, at) - a1).rem_euclid(TAU) <= sweep {
        (a1, a1 + sweep)
    } else {
        (a2, a2 + (TAU - sweep))
    }
}

pub(super) fn from_elist(elist: &[(i16, DxfValue)]) -> Result<DimensionArc, String> {
    for code in [10, 13, 14, 15] {
        if point(elist, code).is_none() {
            return Err(format!("An ARC_DIMENSION needs a point in group {}", code));
        }
    }
    let (Some(at), Some(first), Some(second), Some(center)) = (
        point(elist, 10),
        point(elist, 13),
        point(elist, 14),
        point(elist, 15),
    ) else {
        unreachable!("checked above");
    };
    if (at - center).length() <= 1e-12
        || (first - center).length() <= 1e-12
        || (second - center).length() <= 1e-12
    {
        return Err("An ARC_DIMENSION needs points away from its center".into());
    }
    let arc_part = elist
        .iter()
        .position(|(c, _)| *c == 15)
        .map_or(&elist[..0], |i| &elist[i + 1..]);
    let real = |code| {
        arc_part
            .iter()
            .find(|(c, _)| *c == code)
            .and_then(|(_, v)| dxf_to_f64(v))
    };
    let int = |code| {
        arc_part
            .iter()
            .find(|(c, _)| *c == code)
            .and_then(|(_, v)| dxf_to_i64(v))
    };
    let flags = elist
        .iter()
        .find(|(c, _)| *c == 70)
        .and_then(|(_, v)| dxf_to_i64(v))
        .unwrap_or(0);

    let mut dim = DimensionArc::default();
    dim.center_point = center;
    dim.first_extension_point = first;
    dim.second_extension_point = second;
    dim.definition_point = at;
    let (start, end) = match (real(40), real(41)) {
        (Some(s), Some(e)) if (e - s).abs() > 1e-12 => (s, e),
        _ => measured_arc(center, first, second, at),
    };
    dim.arc_start_parameter = start;
    dim.arc_end_parameter = end;
    dim.is_partial = int(70).unwrap_or(0) != 0;
    dim.has_leader = int(71).unwrap_or(0) != 0;
    if dim.has_leader {
        dim.first_leader_point = point(arc_part, 16).unwrap_or(at);
        dim.second_leader_point = point(arc_part, 17).unwrap_or(at);
    }
    let measurement = dim.measurement();
    let base = &mut dim.base;
    base.definition_point = at;
    base.insertion_point = at;
    base.text_middle_point = point(elist, 11).unwrap_or(at);
    base.text_user_positioned = flags & 128 != 0;
    base.actual_measurement = measurement;
    Ok(dim)
}

/// `entget`: the arc part, right after the center (15) as in a drawing's list, so that
/// `entmake` of the list reads it before the common groups.
pub(super) fn push_arc_part(list: &mut Vec<(i16, DxfValue)>, dim: &DimensionArc) {
    list.push((70, DxfValue::Int(i64::from(dim.is_partial))));
    list.push((40, DxfValue::Real(dim.arc_start_parameter)));
    list.push((41, DxfValue::Real(dim.arc_end_parameter)));
    list.push((71, DxfValue::Int(i64::from(dim.has_leader))));
    let (a, b) = (dim.first_leader_point, dim.second_leader_point);
    list.push((16, DxfValue::Point([a.x, a.y, a.z])));
    list.push((17, DxfValue::Point([b.x, b.y, b.z])));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f64, y: f64) -> Vector3 {
        Vector3::new(x, y, 0.0)
    }

    fn make(at: Vector3, first: Vector3, second: Vector3) -> DimensionArc {
        from_elist(&[
            (0, DxfValue::Str(DXF_NAME.into())),
            (13, DxfValue::Point([first.x, first.y, 0.0])),
            (14, DxfValue::Point([second.x, second.y, 0.0])),
            (15, DxfValue::Point([0.0, 0.0, 0.0])),
            (10, DxfValue::Point([at.x, at.y, 0.0])),
        ])
        .expect("arc dimension")
    }

    // Reference: center 0,0, ends 10,0 and 0,10: 15.708 with the arc point at 9,9 (both
    // orders of the ends), 47.1239 with it at -5,-5.
    #[test]
    fn measures_the_arc_the_point_lies_on() {
        let quarter = 10.0 * std::f64::consts::FRAC_PI_2;
        assert!(
            (make(v(9.0, 9.0), v(10.0, 0.0), v(0.0, 10.0)).measurement() - quarter).abs() < 1e-9
        );
        assert!(
            (make(v(9.0, 9.0), v(0.0, 10.0), v(10.0, 0.0)).measurement() - quarter).abs() < 1e-9
        );
        assert!(
            (make(v(-5.0, -5.0), v(10.0, 0.0), v(0.0, 10.0)).measurement() - 3.0 * quarter).abs()
                < 1e-9
        );
    }

    #[test]
    fn keeps_the_points_as_given() {
        let d = make(v(9.0, 9.0), v(0.0, 10.0), v(10.0, 0.0));
        assert_eq!(d.first_extension_point, v(0.0, 10.0));
        assert_eq!(d.second_extension_point, v(10.0, 0.0));
        assert_eq!(d.definition_point, v(9.0, 9.0));
        assert!((d.base.actual_measurement - d.measurement()).abs() < 1e-12);
    }

    #[test]
    fn reads_the_arc_part_after_the_center() {
        // The common 40 / 41 / 70 / 71 come first; only the ones after 15 are the arc's.
        let d = from_elist(&[
            (0, DxfValue::Str(DXF_NAME.into())),
            (10, DxfValue::Point([0.0, 12.0, 0.0])),
            (70, DxfValue::Int(37)),
            (71, DxfValue::Int(5)),
            (41, DxfValue::Real(1.0)),
            (13, DxfValue::Point([10.0, 0.0, 0.0])),
            (14, DxfValue::Point([-10.0, 0.0, 0.0])),
            (15, DxfValue::Point([0.0, 0.0, 0.0])),
            (70, DxfValue::Int(1)),
            (40, DxfValue::Real(0.5)),
            (41, DxfValue::Real(1.0)),
            (71, DxfValue::Int(0)),
        ])
        .expect("arc dimension");
        assert!(d.is_partial);
        assert!(!d.has_leader);
        assert_eq!((d.arc_start_parameter, d.arc_end_parameter), (0.5, 1.0));
    }

    #[test]
    fn refuses_a_list_without_the_points() {
        let err = from_elist(&[
            (0, DxfValue::Str(DXF_NAME.into())),
            (15, DxfValue::Point([0.0; 3])),
        ]);
        assert!(err.is_err());
    }
}
