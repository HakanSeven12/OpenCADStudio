//! The direction of an MTEXT in `entget` / `entmake` / `entmod`: DXF groups 210, the normal of the
//! plane it stands in, 11, the way its lines run in the drawing, and 50, the angle they have in the
//! object coordinates of that plane. Groups 11 and 50 say the same thing. Of the two the last one
//! in a list counts, as in the format.

use super::dxf_to_f64;
use lisp_cad::bridge::DxfValue;
use ocs_plugin_api::host::codec::entities::MText;
use ocs_plugin_api::host::codec::types::{Matrix3, Vector3};

/// The way the lines run. `rotation`, the angle seen from above, counts where the stored direction
/// has another one. A direction that runs straight up or down has none.
fn direction(mt: &MText) -> Vector3 {
    let (sin, cos) = mt.rotation.sin_cos();
    let agrees = |along: &Vector3| {
        let length = along.x.hypot(along.y);
        let (ahead, aside) = (along.x * cos + along.y * sin, along.x * sin - along.y * cos);
        length <= 1e-12 || (ahead > 0.0 && aside.abs() <= 1e-9 * length)
    };
    mt.dwg_x_direction
        .filter(agrees)
        .unwrap_or(Vector3::new(cos, sin, 0.0))
}

fn run_along(mt: &mut MText, along: Vector3) {
    // What rounding leaves of X and Y in one that runs straight up would be read as an angle.
    let along = match along.x.hypot(along.y) <= 1e-12 {
        true => Vector3::new(0.0, 0.0, along.z.signum()),
        false => along,
    };
    mt.rotation = along.y.atan2(along.x);
    mt.dwg_x_direction = Some(along);
}

/// Makes the lines run at this angle in the plane the text stands in.
pub(super) fn turn_to(mt: &mut MText, angle: f64) {
    if mt.normal == Vector3::UNIT_Z {
        (mt.rotation, mt.dwg_x_direction) = (angle, None);
    } else {
        run_along(
            mt,
            Matrix3::arbitrary_axis(mt.normal) * Vector3::new(angle.cos(), angle.sin(), 0.0),
        );
    }
}

/// Takes the groups 210, 11 and 50 of `elist` into `mt`: the plane first, wherever it stands in the
/// list, for an angle is one in that plane, then 11 and 50 one after another. A text that is given
/// a plane alone keeps its angle there. A list as `groups` gives it changes nothing.
pub(super) fn apply(mt: &mut MText, elist: &[(i16, DxfValue)]) {
    let (before, was_along) = ((mt.normal, mt.rotation, mt.dwg_x_direction), direction(mt));
    let was_at = angle(mt);
    let unit = |p: &[f64; 3]| {
        let v = Vector3::new(p[0], p[1], p[2]);
        let length = v.length();
        (length > 1e-12 && length.is_finite()).then(|| v * (1.0 / length))
    };
    for (code, value) in elist {
        if let (210, DxfValue::Point(p)) = (*code, value) {
            mt.normal = unit(p).unwrap_or(mt.normal);
        }
    }
    if mt.normal != before.0 {
        turn_to(mt, was_at);
    }
    for (code, value) in elist {
        match (*code, value) {
            (11, DxfValue::Point(p)) => {
                if let Some(along) = unit(p) {
                    run_along(mt, along);
                }
            }
            (50, value) => {
                if let Some(angle) = dxf_to_f64(value) {
                    turn_to(mt, angle);
                }
            }
            _ => {}
        }
    }
    let same = |a: Vector3, b: Vector3| (a - b).length() <= 1e-12;
    if same(mt.normal, before.0) && same(direction(mt), was_along) {
        (mt.normal, mt.rotation, mt.dwg_x_direction) = before;
    }
}

/// The angle of the lines in the plane the text stands in.
pub(super) fn angle(mt: &MText) -> f64 {
    if mt.normal == Vector3::UNIT_Z {
        return mt.rotation;
    }
    let inside = Matrix3::arbitrary_axis(mt.normal).transpose() * direction(mt);
    inside.y.atan2(inside.x)
}

/// Groups 210, 11 and 50. In this order a list in which only the angle was changed gives that one.
pub(super) fn groups(mt: &MText) -> [(i16, DxfValue); 3] {
    let point = |v: Vector3| DxfValue::Point([v.x, v.y, v.z]);
    [
        (210, point(mt.normal)),
        (11, point(direction(mt))),
        (
            50,
            DxfValue::Real(angle(mt).rem_euclid(std::f64::consts::TAU)),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use ocs_plugin_api::host::codec::entities::{AttributeDefinition, MText};
    use ocs_plugin_api::host::codec::types::Vector3;
    use ocs_plugin_api::host::codec::EntityType;
    use ocs_plugin_api::host::HostApi;

    use crate::context::DebugHost;
    use std::f64::consts::FRAC_PI_2;

    /// `head` is an MTEXT without a direction, `front` the normal of a wall that faces the viewer
    /// and `slanted` that of one 30 degrees off it.
    const HELPERS: &str = r#"
      (defun rad (a) (* pi (/ a 180.0)))
      (defun to (a) (list 11 (cos (rad a)) (sin (rad a)) 0.0))
      (defun at (a) (cons 50 (rad a)))
      (setq head '((0 . "MTEXT") (10 1.0 2.0 3.0) (40 . 2.5) (1 . "NOTE")) front '(210 0.0 -1.0 0.0)
            slanted (list 210 0.5 (- (/ (sqrt 3.0) 2.0)) 0.0) up '(11 0.0 0.0 1.0))
      (defun make (more) (entmakex (append head more)))
      (defun swap (e new) (entmod (subst new (assoc (car new) (entget e)) (entget e))))
      (defun say (all) (foreach v all (princ (rtos v 2 12)) (terpri)))
      (defun turned (g) (append (cdr (assoc 11 g)) (list (cdr (assoc 50 g)))))
    "#;

    fn run(host: &mut DebugHost, code: &str) {
        let ok = crate::rust_lisp::eval_lisp_expr(&format!("{HELPERS}{code}"), host);
        assert!(ok, "{code}: {:?}", host.captured_output.lock().unwrap());
    }

    fn paragraph(host: &DebugHost) -> MText {
        let found = host.document().entities().find_map(|e| match e {
            EntityType::MText(text) => Some((**text).clone()),
            _ => None,
        });
        found.expect("an MTEXT")
    }

    /// The angle a direction has from above. One that runs straight up or down has none.
    fn from_above(along: Vector3) -> f64 {
        if along.x.hypot(along.y) < 1e-9 {
            0.0
        } else {
            along.y.atan2(along.x)
        }
    }

    /// The text runs this way, and its angle says the same: a drawing is drawn and saved by both.
    fn assert_runs(text: &MText, along: [f64; 3], what: &str) {
        let along = Vector3::new(along[0], along[1], along[2]);
        let (sin, cos) = text.rotation.sin_cos();
        let stored = text.dwg_x_direction.unwrap_or(Vector3::new(cos, sin, 0.0));
        assert!(
            (stored - along).length() < 1e-9,
            "{what}: runs along {stored:?}, not {along:?}"
        );
        let turn = (text.rotation - from_above(along)).sin().abs()
            + (text.rotation - from_above(along)).cos()
            - 1.0;
        assert!(
            turn.abs() < 1e-9,
            "{what}: rotation {}, not {}",
            text.rotation,
            from_above(along)
        );
    }

    /// The numbers `code` prints, one a line.
    fn printed(host: &mut DebugHost, code: &str) -> Vec<f64> {
        host.captured_output.lock().unwrap().clear();
        run(host, code);
        let out = host.captured_output.lock().unwrap().join("\n");
        out.lines().filter_map(|l| l.trim().parse().ok()).collect()
    }

    fn assert_numbers(got: &[f64], expected: &[f64], what: &str) {
        let same = got.len() == expected.len()
            && got.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-9);
        assert!(same, "{what}: {got:?}, not {expected:?}");
    }

    const S30: f64 = 0.5;
    const C30: f64 = 0.866_025_403_784_438_6;
    const S80: f64 = 0.984_807_753_012_208;
    const C80: f64 = 0.173_648_177_666_930_35;

    /// Group 11 is a direction in the drawing, 50 an angle in the plane of the text: the last one
    /// given counts, and `entget` lists both.
    #[test]
    fn a_paragraph_is_made_with_its_direction_or_its_angle() {
        for (more, along, angle) in [
            ("(list '(11 0.0 5.0 0.0))", [0.0, 1.0, 0.0], 90.0),
            ("(list (at 80))", [C80, S80, 0.0], 80.0),
            ("(list (to 60) (at 80))", [C80, S80, 0.0], 80.0),
            ("(list (at 80) (to 60))", [S30, C30, 0.0], 60.0),
            ("(list front up)", [0.0, 0.0, 1.0], 90.0),
            ("(list front (at 90))", [0.0, 0.0, 1.0], 90.0),
            ("(list front (at 30))", [C30, 0.0, S30], 30.0),
            ("(list (at 30) front)", [C30, 0.0, S30], 30.0),
            ("(list slanted (at 0))", [C30, S30, 0.0], 0.0),
            ("(list slanted up)", [0.0, 0.0, 1.0], 90.0),
        ] {
            let mut host = DebugHost::new(None);
            run(&mut host, &format!("(make {more})"));
            assert_runs(&paragraph(&host), along, more);
            let listed = printed(&mut host, "(say (turned (entget (entlast))))");
            assert_numbers(
                &listed,
                &[along[0], along[1], along[2], f64::to_radians(angle)],
                &format!("{more}: groups 11 and 50"),
            );
        }
    }

    #[test]
    fn a_paragraph_is_turned_with_entmod() {
        for (change, along) in [
            ("(swap e (at 80))", [C80, S80, 0.0]),
            (
                "(entmod (append (entget e) (list (to 60))))",
                [S30, C30, 0.0],
            ),
            (
                "(entmod (append (entget e) (list (at 80))))",
                [C80, S80, 0.0],
            ),
            (
                "(entmod (append (entget e) (list front up)))",
                [0.0, 0.0, 1.0],
            ),
            // Put on a wall, it keeps its angle in the plane.
            ("(swap e front)", [C30, 0.0, S30]),
            (
                "(entmod (append (entget e) (list front)))",
                [C30, 0.0, S30],
            ),
            ("(entmod (list (cons -1 e) front))", [C30, 0.0, S30]),
        ] {
            let mut host = DebugHost::new(None);
            run(
                &mut host,
                &format!("(setq e (make (list (to 30)))) {change}"),
            );
            assert_runs(&paragraph(&host), along, change);
        }
    }

    /// A list that comes back as `entget` gave it changes nothing, to the last bit.
    #[test]
    fn an_unchanged_list_leaves_the_paragraph_as_it_was() {
        for more in [
            "(list (to 200))",
            "(list front up)",
            "(list slanted (at 33))",
        ] {
            let mut host = DebugHost::new(None);
            run(&mut host, &format!("(setq e (make {more}))"));
            let made = paragraph(&host);
            run(&mut host, "(entmod (entget (entlast)))");
            let after = paragraph(&host);
            assert_eq!(
                (after.rotation, after.dwg_x_direction),
                (made.rotation, made.dwg_x_direction),
                "{more}"
            );
        }
    }

    /// The paragraph of an attribute of several lines runs at the angle of the attribute, in the
    /// plane of both.
    #[test]
    fn an_attribute_on_a_wall_turns_its_paragraph() {
        let mut host = DebugHost::new(None);
        run(
            &mut host,
            r#"(entmake '((0 . "ATTDEF") (8 . "0") (10 5.0 6.0 0.0) (40 . 2.5) (1 . "") (50 . 0.0)
                 (72 . 0) (11 5.0 6.0 0.0) (210 0.0 -1.0 0.0) (3 . "Note") (2 . "NOTE") (70 . 0)
                 (73 . 0) (74 . 3) (280 . 0) (71 . 4) (72 . 0) (11 5.0 6.0 0.0)
                 (101 . "Embedded Object") (10 5.0 6.0 0.0) (40 . 2.5) (41 . 30.0) (71 . 1)
                 (72 . 5) (1 . "One\\PTwo")))"#,
        );
        let paragraph = |host: &DebugHost| {
            let found = host.document().entities().find_map(|e| match e {
                EntityType::AttributeDefinition(AttributeDefinition { embedded_mtext, .. }) => {
                    embedded_mtext.clone()
                }
                _ => None,
            });
            *found.expect("an attribute of several lines")
        };
        assert_runs(&paragraph(&host), [1.0, 0.0, 0.0], "as made");
        run(&mut host, "(swap (entlast) (at 90))");
        assert_runs(&paragraph(&host), [0.0, 0.0, 1.0], "turned up the wall");
        let listed = printed(
            &mut host,
            "(setq g (entget (entlast))) (say (turned (cdr (member (assoc 101 g) g))))",
        );
        assert_numbers(
            &listed,
            &[0.0, 0.0, 1.0, FRAC_PI_2],
            "groups 11 and 50 of the paragraph",
        );
    }

    /// A box goes by the angle in the plane of the text. This one, as a file has it, runs along a
    /// side wall, 20 wide and 2.5 high.
    #[test]
    fn the_box_of_a_paragraph_stands_in_its_plane() {
        let mut host = DebugHost::new(None);
        let mut text = MText::with_value("NOTE", Vector3::new(1.0, 2.0, 3.0))
            .with_height(2.5)
            .with_width(20.0);
        (text.normal, text.rotation) = (Vector3::UNIT_X, FRAC_PI_2);
        text.dwg_x_direction = Some(Vector3::UNIT_Y);
        host.add_entity(EntityType::MText(Box::new(text)));
        let corners = printed(
            &mut host,
            r#"(vla-GetBoundingBox (vlax-ename->vla-object (entlast)) 'lo 'hi)
               (say (append (vlax-safearray->list lo) (vlax-safearray->list hi)))"#,
        );
        assert_numbers(&corners, &[1.0, 2.0, 0.5, 1.0, 22.0, 3.0], "the corners");
    }
}
