//! MTEXT background mask in `entget` / `entmake` / `entmod`: DXF groups
//! 90 (flags: 1 fill, 2 drawing window colour, 16 text frame), 63 (colour index),
//! 421 (true colour), 45 (border offset factor) and 441 (transparency).

use super::{dxf_to_f64, dxf_to_i64};
use lisp_cad::bridge::DxfValue;
use ocs_plugin_api::host::codec::entities::MText;
use ocs_plugin_api::host::codec::types::Color;

/// Takes the mask groups of `elist` into `mt`. When a group appears twice the
/// last one counts; 421 wins over 63 whatever their order.
pub(super) fn apply(mt: &mut MText, elist: &[(i16, DxfValue)]) {
    let last = |code: i16| elist.iter().rev().find(|(c, _)| *c == code).map(|(_, v)| v);
    if let Some(flags) = last(90).and_then(dxf_to_i64) {
        mt.background_fill_flags = flags as i32;
    }
    if let Some(rgb) = last(421).and_then(dxf_to_i64) {
        mt.background_color = Color::from_true_color_value(rgb as i32);
    } else if let Some(index) = last(63).and_then(dxf_to_i64) {
        mt.background_color = Color::from_index(index as i16);
    }
    if let Some(scale) = last(45).and_then(dxf_to_f64) {
        mt.background_scale = scale;
    }
    if let Some(transparency) = last(441).and_then(dxf_to_i64) {
        mt.background_transparency = transparency as i32;
    }
}

/// The mask groups as the reference program lists them: none while the flags
/// are 0, else 90, 63, 421 (true colour only), 45, 441.
pub(super) fn push_groups(mt: &MText, list: &mut Vec<(i16, DxfValue)>) {
    if mt.background_fill_flags == 0 {
        return;
    }
    list.push((90, DxfValue::Int(mt.background_fill_flags as i64)));
    let index = match mt.background_color {
        Color::Rgb { .. } => mt.background_color.approximate_index() as i64,
        other => other.index().map_or(256, i64::from),
    };
    list.push((63, DxfValue::Int(index)));
    if let Some(rgb) = mt.background_color.to_true_color_value() {
        list.push((421, DxfValue::Int(rgb as i64)));
    }
    list.push((45, DxfValue::Real(mt.background_scale)));
    list.push((441, DxfValue::Int(mt.background_transparency as i64)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask_groups(mt: &MText) -> Vec<(i16, DxfValue)> {
        let mut list = Vec::new();
        push_groups(mt, &mut list);
        list
    }

    #[test]
    fn true_colour_wins_over_the_index_and_reads_back() {
        let mut mt = MText::default();
        let elist = [
            (90, DxfValue::Int(17)),
            (421, DxfValue::Int(0xFF0000)),
            (63, DxfValue::Int(5)),
            (45, DxfValue::Real(1.2)),
            (441, DxfValue::Int(0)),
        ];
        apply(&mut mt, &elist);
        assert_eq!(mt.background_fill_flags, 17);
        assert_eq!(mt.background_color, Color::from_rgb(255, 0, 0));
        assert_eq!(mt.background_scale, 1.2);
        assert_eq!(
            mask_groups(&mt),
            vec![
                (90, DxfValue::Int(17)),
                (63, DxfValue::Int(1)),
                (421, DxfValue::Int(0xFF0000)),
                (45, DxfValue::Real(1.2)),
                (441, DxfValue::Int(0)),
            ]
        );
    }

    #[test]
    fn no_groups_without_a_mask() {
        assert!(mask_groups(&MText::default()).is_empty());
    }

    /// The two ways the vendor routines switch the mask, on real entities:
    /// `(~ (vlax-get obj 'backgroundfill))` and an `entmod` that swaps the mask groups.
    #[test]
    fn routines_switch_the_mask_through_activex_and_entmod() {
        let mut host = crate::context::DebugHost::new(None);
        let code = r#"
          (defun mask (e) (vl-remove-if-not '(lambda (p) (member (car p) '(90 63 421 45 441))) (entget e)))
          (defun show (k v) (princ (strcat k "=" (vl-prin1-to-string v))) (terpri))
          (entmake '((0 . "MTEXT") (10 0.0 0.0 0.0) (40 . 2.5) (1 . "A")))
          (setq e (entlast) obj (vlax-ename->vla-object e))
          (show "PLAIN" (list (mask e) (vlax-get obj 'backgroundfill) (vla-get-backgroundfill obj)
                              (vlax-property-available-p obj 'backgroundfill t)))
          (vlax-put obj 'backgroundfill (~ (vlax-get obj 'backgroundfill)))
          (show "ON" (list (mask e) (vlax-get obj 'backgroundfill)))
          (vla-put-backgroundfill obj :vlax-false)
          (show "OFF" (mask e))
          (entmod (append (vl-remove-if '(lambda (p) (member (car p) '(45 63 90 421 431 441))) (entget e))
                          '((90 . 1)) '((63 . 3)) (list (cons 45 1.25) '(441 . 0))))
          (show "ENTMOD" (list (mask e) (vlax-get obj 'backgroundfill)))
          (vla-put-backgroundfill obj :vlax-false)
          (vla-put-backgroundfill obj :vlax-true)
          (show "AGAIN" (mask e))
          (entmake '((0 . "MTEXT") (10 0.0 9.0 0.0) (40 . 2.5) (1 . "B") (90 . 17) (63 . 1) (421 . 255) (45 . 1.5) (441 . 0)))
          (show "MADE" (mask (entlast)))
        "#;
        assert!(super::super::eval_lisp_expr(code, &mut host), "{:?}", host.captured_output.lock().unwrap());
        let out = host.captured_output.lock().unwrap().join("|");
        for want in [
            "PLAIN=(nil 0 :vlax-false T)",
            "ON=(((90 . 3) (63 . 256) (45 . 1.5) (441 . 0)) -1)",
            "OFF=nil",
            "ENTMOD=(((90 . 1) (63 . 3) (45 . 1.25) (441 . 0)) -1)",
            "AGAIN=((90 . 3) (63 . 3) (45 . 1.25) (441 . 0))",
            "MADE=((90 . 17) (63 . 5) (421 . 255) (45 . 1.5) (441 . 0))",
        ] {
            assert!(out.contains(want), "missing {want}: {out}");
        }
    }
}
