//! WIPEOUT in `entget` / `entmake` / `entmod`.
//!
//! Group 10 is a corner, 11 and 12 are the sides. The boundary (14) is given in
//! the unit square of those sides: x from -0.5 to 0.5, y from 0.5 (at the
//! corner) down to -0.5.

use super::{dxf_to_f64, dxf_to_i64};
use lisp_cad::bridge::DxfValue;
use ocs_plugin_api::host::codec::entities::{
    Wipeout, WipeoutClipMode, WipeoutClipType, WipeoutDisplayFlags,
};
use ocs_plugin_api::host::codec::types::{Vector2, Vector3};

fn same(a: &Vector2, b: &Vector2) -> bool {
    (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9
}

/// Builds a wipeout from an `entmake` list. Without a boundary it is the whole
/// rectangle of 10, 11 and 12.
pub(super) fn from_elist(elist: &[(i16, DxfValue)]) -> Result<Wipeout, String> {
    let mut wo = Wipeout::new();
    wo.clipping_enabled = false;
    update(&mut wo, elist)?;
    Ok(wo)
}

/// Takes the groups of an `entmod` list into `wo`. Groups the list does not
/// have keep their value; a list with a wrong boundary changes nothing.
pub(super) fn apply(wo: &mut Wipeout, elist: &[(i16, DxfValue)]) {
    let mut changed = wo.clone();
    if update(&mut changed, elist).is_ok() {
        *wo = changed;
    }
}

fn update(wo: &mut Wipeout, elist: &[(i16, DxfValue)]) -> Result<(), String> {
    let last = |code: i16| elist.iter().rev().find(|(c, _)| *c == code).map(|(_, v)| v);
    let int = |code: i16| last(code).and_then(dxf_to_i64);
    let percent = |code: i16| {
        last(code)
            .and_then(dxf_to_f64)
            .map(|v| v.clamp(0.0, 100.0) as u8)
    };
    let point = |code: i16| match last(code) {
        Some(DxfValue::Point(p)) => Some(Vector3::new(p[0], p[1], p[2])),
        _ => None,
    };

    if let Some(corner) = point(10) {
        wo.insertion_point = corner;
    }
    if let Some(side) = point(11) {
        wo.u_vector = side;
    }
    if let Some(side) = point(12) {
        wo.v_vector = side;
    }
    if let Some(flags) = int(70) {
        wo.flags = WipeoutDisplayFlags::from_bits_truncate(flags as i16);
    }
    if let Some(on) = int(280) {
        wo.clipping_enabled = on != 0;
    }
    if let Some(value) = percent(281) {
        wo.brightness = value;
    }
    if let Some(value) = percent(282) {
        wo.contrast = value;
    }
    if let Some(value) = percent(283) {
        wo.fade = value;
    }
    if let Some(inverted) = int(290) {
        wo.clip_mode = if inverted != 0 {
            WipeoutClipMode::Inside
        } else {
            WipeoutClipMode::Outside
        };
    }

    // The points are counted: group 91 may be missing or wrong.
    let boundary: Vec<Vector2> = elist
        .iter()
        .filter_map(|(c, v)| match v {
            DxfValue::Point(p) if *c == 14 => Some(Vector2::new(p[0], p[1])),
            _ => None,
        })
        .collect();
    match int(71) {
        Some(2) => {
            let closed = boundary.len() >= 4 && same(&boundary[0], &boundary[boundary.len() - 1]);
            if !closed {
                return Err("WIPEOUT boundary (group 14) must end at its first point".into());
            }
            wo.clip_type = WipeoutClipType::Polygonal;
            wo.clip_boundary_vertices = boundary;
        }
        Some(1) => {
            if boundary.len() < 2 {
                return Err("WIPEOUT rectangle needs two corners (group 14)".into());
            }
            wo.clip_type = WipeoutClipType::Rectangular;
            wo.clip_boundary_vertices = boundary[..2].to_vec();
        }
        _ => {}
    }
    Ok(())
}

/// The groups of a wipeout after its layer and colour.
pub(super) fn push_groups(wo: &Wipeout, list: &mut Vec<(i16, DxfValue)>) {
    let point = |p: &Vector3| DxfValue::Point([p.x, p.y, p.z]);
    let polygon = matches!(wo.clip_type, WipeoutClipType::Polygonal);
    let mut boundary = wo.clip_boundary_vertices.clone();
    // A polygon may be stored without its last point; it is always listed closed.
    if let (true, Some(&first), Some(last)) = (polygon, boundary.first(), boundary.last()) {
        if !same(&first, last) {
            boundary.push(first);
        }
    }
    list.push((90, DxfValue::Int(wo.class_version as i64)));
    list.push((10, point(&wo.insertion_point)));
    list.push((11, point(&wo.u_vector)));
    list.push((12, point(&wo.v_vector)));
    list.push((13, DxfValue::Point([wo.size.x, wo.size.y, 0.0])));
    list.push((70, DxfValue::Int(wo.flags.bits() as i64)));
    list.push((280, DxfValue::Int(wo.clipping_enabled as i64)));
    list.push((281, DxfValue::Int(wo.brightness as i64)));
    list.push((282, DxfValue::Int(wo.contrast as i64)));
    list.push((283, DxfValue::Int(wo.fade as i64)));
    list.push((
        290,
        DxfValue::Int(matches!(wo.clip_mode, WipeoutClipMode::Inside) as i64),
    ));
    list.push((71, DxfValue::Int(if polygon { 2 } else { 1 })));
    list.push((91, DxfValue::Int(boundary.len() as i64)));
    list.extend(
        boundary
            .iter()
            .map(|p| (14, DxfValue::Point([p.x, p.y, 0.0]))),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELPERS: &str = r#"
      (defun show (k v) (princ (strcat k "=" (vl-prin1-to-string v))) (terpri))
      (defun from (c e) (member (assoc c (entget e)) (entget e)))
      (defun make (l) (if (vl-catch-all-error-p (vl-catch-all-apply 'entmake (list l))) "refused" "made"))
      (setq head '((0 . "WIPEOUT") (100 . "AcDbEntity") (8 . "Cover") (100 . "AcDbWipeout") (90 . 0)
                   (10 1.0 2.0 0.0) (11 4.0 0.0 0.0) (12 0.0 3.0 0.0) (13 1.0 1.0 0.0)
                   (70 . 7) (280 . 1) (281 . 50) (282 . 50) (283 . 0))
            ring '((14 -0.5 -0.5) (14 0.5 -0.5) (14 0.5 0.5) (14 -0.5 0.5) (14 -0.5 -0.5)))
    "#;

    fn run(code: &str) -> String {
        let mut host = crate::context::DebugHost::new(None);
        let code = format!("{HELPERS}{code}");
        let ok = super::super::eval_lisp_expr(&code, &mut host);
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(ok, "{out}");
        out
    }

    fn check(out: &str, wants: &[&str]) {
        for want in wants {
            assert!(out.contains(want), "missing {want}: {out}");
        }
    }

    #[test]
    fn made_read_back_and_changed() {
        let out = run(r#"
          (show "MAKE" (make (append head '((71 . 2) (91 . 5)) ring)))
          (setq e (entlast))
          (show "HEAD" (list (cdr (assoc 0 (entget e))) (cdr (assoc 8 (entget e)))))
          (show "GROUPS" (from 90 e))
          (entmod (subst '(10 7.0 8.0 0.0) (assoc 10 (entget e)) (entget e)))
          (show "MOVED" (list (cdr (assoc 10 (entget e))) (cdr (assoc 91 (entget e)))))
          (entmod (list (cons -1 e) '(8 . "Other")))
          (show "LAYER" (list (cdr (assoc 8 (entget e))) (cdr (assoc 10 (entget e))) (cdr (assoc 91 (entget e)))))
        "#);
        check(&out, &[
            "MAKE=\"made\"",
            "HEAD=(\"WIPEOUT\" \"Cover\")",
            "GROUPS=((90 . 0) (10 1.0 2.0 0.0) (11 4.0 0.0 0.0) (12 0.0 3.0 0.0) (13 1.0 1.0 0.0) (70 . 7) \
             (280 . 1) (281 . 50) (282 . 50) (283 . 0) (290 . 0) (71 . 2) (91 . 5) (14 -0.5 -0.5 0.0) \
             (14 0.5 -0.5 0.0) (14 0.5 0.5 0.0) (14 -0.5 0.5 0.0) (14 -0.5 -0.5 0.0))",
            "MOVED=((7.0 8.0 0.0) 5)",
            "LAYER=(\"Other\" (7.0 8.0 0.0) 5)",
        ]);
    }

    #[test]
    fn the_boundary_is_counted_and_must_be_closed() {
        let out = run(r#"
          (show "OPEN" (make (append head '((71 . 2) (91 . 3) (14 -0.5 -0.5) (14 0.5 -0.5) (14 0.5 0.5)))))
          (show "NOCOUNT" (list (make (append head '((71 . 2)) ring)) (cdr (assoc 91 (entget (entlast))))))
          (show "TWO" (list (make (append head '((71 . 1) (91 . 2) (14 -0.5 -0.5) (14 0.5 0.5)))) (from 71 (entlast))))
          (show "BARE" (list (make '((0 . "WIPEOUT") (10 1.0 2.0))) (cdr (assoc 280 (entget (entlast)))) (cdr (assoc 11 (entget (entlast))))))
        "#);
        check(
            &out,
            &[
                "OPEN=\"refused\"",
                "NOCOUNT=(\"made\" 5)",
                "TWO=(\"made\" ((71 . 1) (91 . 2) (14 -0.5 -0.5 0.0) (14 0.5 0.5 0.0)))",
                "BARE=(\"made\" 0 (1.0 0.0 0.0))",
            ],
        );
    }

    #[test]
    fn a_polygon_stored_open_is_listed_closed() {
        let mut wo = Wipeout::new();
        wo.clip_type = WipeoutClipType::Polygonal;
        wo.clip_boundary_vertices = vec![
            Vector2::new(-0.5, -0.5),
            Vector2::new(0.5, -0.5),
            Vector2::new(0.5, 0.5),
        ];
        let mut list = Vec::new();
        push_groups(&wo, &mut list);
        assert!(list.contains(&(91, DxfValue::Int(4))), "{list:?}");
        assert_eq!(list.last(), Some(&(14, DxfValue::Point([-0.5, -0.5, 0.0]))));
        apply(&mut wo, &list);
        assert_eq!(wo.clip_boundary_vertices.len(), 4);
    }

    /// The sides are directions and the boundary has its own coordinates: a move
    /// changes the corner only, a rotation and a scale also change the sides.
    #[test]
    fn activex_moves_rotates_scales_and_measures() {
        let out = run(r#"
          (defun frame () (mapcar '(lambda (c) (mapcar '(lambda (x) (/ (fix (+ (* x 1000.0) (if (< x 0) -0.5 0.5))) 1000.0)) (cdr (assoc c (entget e))))) '(10 11 12 13 14)))
          (defun box () (vla-getboundingbox obj 'a 'b) (mapcar 'vlax-safearray->list (list a b)))
          (make (append head '((71 . 2) (91 . 4) (14 -0.5 0.5) (14 0.0 0.5) (14 0.0 -0.5) (14 -0.5 0.5))))
          (setq e (entlast) obj (vlax-ename->vla-object e))
          (show "BOX" (box))
          (vla-move obj (vlax-3d-point '(0.0 0.0 0.0)) (vlax-3d-point '(10.0 20.0 0.0)))
          (show "MOVED" (frame))
          (vla-scaleentity obj (vlax-3d-point '(11.0 22.0 0.0)) 2.0)
          (show "SCALED" (frame))
          (vla-rotate obj (vlax-3d-point '(11.0 22.0 0.0)) (/ pi 2))
          (show "ROTATED" (cadr (frame)))
        "#);
        check(
            &out,
            &[
                "BOX=((1.0 2.0 0.0) (3.0 5.0 0.0))",
                "MOVED=((11.0 22.0 0.0) (4.0 0.0 0.0) (0.0 3.0 0.0) (1.0 1.0 0.0) (-0.5 0.5 0.0))",
                "SCALED=((11.0 22.0 0.0) (8.0 0.0 0.0) (0.0 6.0 0.0) (1.0 1.0 0.0) (-0.5 0.5 0.0))",
                "ROTATED=(0.0 8.0 0.0)",
            ],
        );
    }
}
