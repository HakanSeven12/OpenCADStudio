const HELPERS: &str = r#"
(defun show (k v) (princ (strcat k "=" (vl-prin1-to-string v))) (terpri))
(defun all (c e) (mapcar 'cdr (vl-remove-if-not '(lambda (p) (= (car p) c)) (entget e))))
(defun one (c e) (cdr (assoc c (entget e))))
(defun fails (f a) (if (vl-catch-all-error-p (vl-catch-all-apply f a)) "error" "done"))
(defun make (l) (if (vl-catch-all-error-p (vl-catch-all-apply 'entmake (list l))) "refused" "made"))
(defun obj (l) (vlax-ename->vla-object (entmakex l)))
(defun pline (closed pts)
  (obj (append (list '(0 . "LWPOLYLINE") '(100 . "AcDbEntity") '(100 . "AcDbPolyline")
    (cons 90 (length pts)) (cons 70 closed)) (mapcar '(lambda (p) (cons 10 p)) pts))))
(defun box (o / a b) (vla-GetBoundingBox o 'a 'b) (mapcar 'vlax-safearray->list (list a b)))
(setq ms (obj '((0 . "POINT") (10 0.0 0.0 0.0))) ms (vla-get-ModelSpace (vla-get-Document ms)))
(setq square '((0.0 0.0) (10.0 0.0) (10.0 10.0) (0.0 10.0)))
(setq lines '((78 . 1) (53 . 0.785398) (43 . 0.0) (44 . 0.0) (45 . -2.0) (46 . 2.0) (79 . 2) (49 . 1.0) (49 . -0.5)))
(defun hlist (pat) (append (list '(0 . "HATCH") '(100 . "AcDbEntity") '(8 . "0") '(100 . "AcDbHatch")
  '(10 0.0 0.0 0.0) '(210 0.0 0.0 1.0) (cons 2 pat) (cons 70 (if (= pat "SOLID") 1 0)) '(71 . 0) '(91 . 1)
  '(92 . 2) '(72 . 0) '(73 . 1) '(93 . 3) '(10 0.0 0.0) '(10 4.0 0.0) '(10 0.0 3.0) '(97 . 0) '(75 . 0) '(76 . 1))
  (if (= pat "SOLID") nil (append '((52 . 0.0) (41 . 1.0) (77 . 0)) lines)) '((98 . 1) (10 0.0 0.0 0.0))))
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
fn lists_make_and_change_a_hatch() {
    let out = run(r#"
(setq s (entmakex (hlist "SOLID")))
(show "solid" (list (one 0 s) (one 2 s) (one 70 s) (assoc 41 (entget s)) (one 93 s) (length (all 10 s))))
(setq e (entmakex (hlist "MINE")))
(show "own" (list (one 2 e) (one 41 e) (all 49 e) (one 46 e)))
(entmod (subst '(41 . 2.0) (assoc 41 (entget e)) (entget e)))
(show "scaled" (list (one 41 e) (one 46 e)))
(entmod (list (cons -1 e) '(8 . "WALL")))
(show "layer" (list (one 8 e) (one 93 e) (one 41 e)))
(entmod (subst '(2 . "OTHER") '(2 . "MINE") (entget e)))
(show "renamed" (list (one 2 e) (one 78 e) (one 93 e)))
(show "no name" (make (vl-remove '(2 . "MINE") (hlist "MINE"))))
(show "no lines" (make (vl-remove '(78 . 1) (hlist "MINE"))))
(show "count" (make (subst '(93 . 5) '(93 . 3) (hlist "SOLID"))))
"#);
    check(
        &out,
        &[
            r#"solid=("HATCH" "SOLID" 1 nil 3 5)"#,
            r#"own=("MINE" 1.0 (1.0 -0.5) 2.0)"#,
            "scaled=(2.0 2.0)",
            r#"layer=("WALL" 3 2.0)"#,
            r#"renamed=("OTHER" 0 3)"#,
            r#"no name="refused""#,
            r#"no lines="refused""#,
            r#"count="refused""#,
        ],
    );
}

/// Every kind of edge reads back as it was written.
#[test]
fn edges_survive_a_copy_of_the_list() {
    let out = run(r#"
(setq h (vla-AddHatch ms 1 "SOLID" :vlax-false))
(vla-AppendOuterLoop h (list
  (obj '((0 . "LINE") (10 0.0 0.0 0.0) (11 10.0 0.0 0.0)))
  (obj (list '(0 . "ARC") '(10 10.0 5.0 0.0) '(40 . 5.0) (cons 50 (/ pi -2)) (cons 51 (/ pi 2))))
  (obj '((0 . "SPLINE") (100 . "AcDbSpline") (70 . 8) (71 . 2) (72 . 6) (73 . 3) (74 . 0)
    (40 . 0.0) (40 . 0.0) (40 . 0.0) (40 . 1.0) (40 . 1.0) (40 . 1.0)
    (10 0.0 0.0 0.0) (10 -3.0 5.0 0.0) (10 10.0 10.0 0.0)))))
(vla-Evaluate h)
(setq e (vlax-vla-object->ename h))
(show "edges" (list (one 92 e) (one 93 e) (all 72 e) (all 98 e)))
(setq c (entmakex (vl-remove-if '(lambda (p) (member (car p) '(-1 5 330))) (entget e))))
(defun body (e) (cdr (member '(100 . "AcDbHatch") (entget e))))
(show "same" (equal (body e) (body c) 1e-9))
"#);
    check(&out, &["edges=(1 3 (1 2 4) (1))", "same=T"]);
}

#[test]
fn objects_bound_a_hatch() {
    let out = run(r#"
(setq p (pline 1 square) i (pline 1 '((2.0 2.0) (4.0 2.0) (4.0 4.0) (2.0 4.0))))
(setq h (vla-AddHatch ms acHatchPatternTypePreDefined "ANSI31" :vlax-true))
(vla-put-PatternScale h 0.5)
(vlax-invoke h 'AppendOuterLoop (list p))
(vlax-invoke h 'AppendInnerLoop (list i))
(vla-Evaluate h)
(vla-put-Layer h "FILL")
(setq e (vlax-vla-object->ename h))
(show "groups" (list (one 2 e) (one 41 e) (one 71 e) (one 8 e) (all 92 e) (all 93 e) (all 97 e)))
(show "source" (equal (cdr (assoc 330 (cdr (member '(100 . "AcDbHatch") (entget e))))) (vlax-vla-object->ename p)))
(show "props" (list (vla-get-PatternName h) (vla-get-PatternScale h) (vla-get-NumberOfLoops h)
  (vla-get-PatternType h) (vla-get-AssociativeHatch h) (vla-get-ObjectName h)))
(show "area" (rtos (vla-get-Area h) 2 3))
(show "box" (box h))
(show "has" (list (vlax-method-applicable-p h 'AppendOuterLoop) (vlax-property-available-p h 'PatternScale T)
  (vlax-property-available-p h 'PatternName T) (vlax-method-applicable-p ms 'AddHatch)))
"#);
    check(
        &out,
        &[
            r#"groups=("ANSI31" 0.5 1 "FILL" (1 16) (4 4) (1 1))"#,
            "source=T",
            r#"props=("ANSI31" 0.5 2 1 :VLAX-TRUE "AcDbHatch")"#,
            r#"area="96.000""#,
            "box=((0.0 0.0 0.0) (10.0 10.0 0.0))",
            "has=(T T nil T)",
        ],
    );
}

/// The pieces may come in any order and direction, but have to close.
#[test]
fn pieces_are_joined_to_one_loop() {
    let out = run(r#"
(defun ln (a b) (obj (list '(0 . "LINE") (cons 10 a) (cons 11 b))))
(defun new () (vla-AddHatch ms 1 "SOLID" :vlax-false))
(setq a (ln '(0.0 0.0 0.0) '(10.0 0.0 0.0)) b (ln '(0.0 10.0 0.0) '(0.0 0.0 0.0)) c (ln '(0.0 10.0 0.0) '(10.0 0.0 0.0)))
(setq h (new))
(vla-AppendOuterLoop h (list a b c))
(setq e (vlax-vla-object->ename h))
(show "starts" (cdr (all 10 e)))
(show "ends" (all 11 e))
(show "open" (fails 'vla-AppendOuterLoop (list (new) (list a b))))
(show "two loops" (fails 'vla-AppendOuterLoop (list (new) (list (pline 1 square) a))))
(show "open pline" (fails 'vla-AppendOuterLoop (list (new) (list (pline 0 square)))))
(show "text" (fails 'vla-AppendOuterLoop (list (new) (list (obj '((0 . "TEXT") (10 0.0 0.0 0.0) (40 . 1.0) (1 . "x")))))))
(show "height" (fails 'vla-AppendOuterLoop (list h (list (obj '((0 . "CIRCLE") (10 0.0 0.0 7.0) (40 . 1.0)))))))
(show "evaluate" (fails 'vla-Evaluate (list (new))))
(show "gradient" (fails 'vla-AddHatch (list ms 1 "LINEAR" :vlax-true 1)))
(show "loops" (vla-get-NumberOfLoops h))
"#);
    check(
        &out,
        &[
            "starts=((0.0 0.0 0.0) (10.0 0.0 0.0) (0.0 10.0 0.0)",
            "ends=((10.0 0.0 0.0) (0.0 10.0 0.0) (0.0 0.0 0.0))",
            r#"open="error""#,
            r#"two loops="error""#,
            r#"open pline="error""#,
            r#"text="error""#,
            r#"height="error""#,
            r#"evaluate="error""#,
            r#"gradient="error""#,
            "loops=1",
        ],
    );
}

#[test]
fn a_bulge_becomes_an_arc() {
    let out = run(r#"
(defun r (l) (mapcar '(lambda (x) (rtos x 2 4)) l))
(setq p (obj '((0 . "LWPOLYLINE") (100 . "AcDbEntity") (100 . "AcDbPolyline") (90 . 4) (70 . 1)
  (10 0.0 0.0) (10 10.0 0.0) (10 10.0 10.0) (42 . 0.5) (10 0.0 10.0))))
(setq h (vla-AddHatch ms 1 "SOLID" :vlax-false))
(vla-AppendOuterLoop h (list p))
(setq e (vlax-vla-object->ename h))
(show "arc" (list (r (list (one 40 e) (one 50 e) (one 51 e))) (all 72 e)))
(show "box" (mapcar 'r (box h)))
(show "area" (rtos (vla-get-Area h) 2 3))
"#);
    check(
        &out,
        &[
            r#"arc=(("6.2500" "0.6435" "2.4981") (1 1 2 1))"#,
            r#"box=(("0.0000" "0.0000" "0.0000") ("10.0000" "12.5000" "0.0000"))"#,
            r#"area="117.472""#,
        ],
    );
}

#[test]
fn a_hatch_moves_and_copies() {
    let out = run(r#"
(defun r (l) (mapcar '(lambda (p) (mapcar '(lambda (x) (rtos x 2 3)) p)) l))
(setq h (vla-AddHatch ms 1 "ANSI31" :vlax-true))
(vla-AppendOuterLoop h (list (pline 1 square)))
(setq c (vla-Copy h) m (vla-Mirror h '(0.0 0.0 0.0) '(0.0 1.0 0.0)))
(vla-Move c '(0.0 0.0 0.0) '(5.0 6.0 0.0))
(show "copy" (r (box c)))
(show "copy ties" (list (one 71 (vlax-vla-object->ename c)) (one 97 (vlax-vla-object->ename c))))
(show "mirror" (r (box m)))
(show "old" (list (r (box h)) (vla-get-AssociativeHatch h)))
(vla-Rotate c '(5.0 6.0 0.0) (/ pi 2))
(show "turned" (r (box c)))
(vla-ScaleEntity c '(5.0 6.0 0.0) 2.0)
(show "scaled" (list (r (box c)) (vla-get-PatternScale c)))
(vla-put-AssociativeHatch h :vlax-false)
(show "free" (one 97 (vlax-vla-object->ename h)))
(show "tie again" (fails 'vla-put-AssociativeHatch (list h :vlax-true)))
(vla-SetPattern h 1 "SOLID")
(show "pattern" (list (vla-get-PatternName h) (vla-get-PatternScale h)))
"#);
    check(
        &out,
        &[
            r#"copy=(("5.000" "6.000" "0.000") ("15.000" "16.000" "0.000"))"#,
            "copy ties=(0 0)",
            r#"mirror=(("-10.000" "0.000" "0.000") ("0.000" "10.000" "0.000"))"#,
            r#"old=((("0.000" "0.000" "0.000") ("10.000" "10.000" "0.000")) :VLAX-TRUE)"#,
            r#"turned=(("-5.000" "6.000" "0.000") ("5.000" "16.000" "0.000"))"#,
            r#"scaled=((("-15.000" "6.000" "0.000") ("5.000" "26.000" "0.000")) 2.0)"#,
            "free=0",
            r#"tie again="error""#,
            r#"pattern=("SOLID" 1.0)"#,
        ],
    );
}

/// A turned half ellipse: its box touches the curve, not the axes.
#[test]
fn the_box_of_an_ellipse_is_tight() {
    let out = run(r#"
(defun r (l) (mapcar '(lambda (p) (mapcar '(lambda (x) (rtos x 2 3)) p)) l))
(defun ell (a b turn) (append (list '(0 . "HATCH") '(100 . "AcDbEntity") '(8 . "0") '(100 . "AcDbHatch") '(10 0.0 0.0 0.0)
  '(210 0.0 0.0 1.0) '(2 . "SOLID") '(70 . 1) '(71 . 0) '(91 . 1) '(92 . 1) '(93 . 1) '(72 . 3) '(10 0.0 0.0)
  '(11 4.0 4.0) '(40 . 0.5) (cons 50 a) (cons 51 b) (cons 73 turn)) '((97 . 0) (75 . 0) (76 . 1) (98 . 0))))
(show "full" (r (box (obj (ell 0.0 (* 2 pi) 1)))))
(show "half" (r (box (obj (ell 0.0 pi 1)))))
(show "other half" (r (box (obj (ell 0.0 pi 0)))))
"#);
    check(
        &out,
        &[
            r#"full=(("-4.472" "-4.472" "0.000") ("4.472" "4.472" "0.000"))"#,
            r#"half=(("-4.472" "-4.000" "0.000") ("4.000" "4.472" "0.000"))"#,
            r#"other half=(("-4.000" "-4.472" "0.000") ("4.472" "4.000" "0.000"))"#,
        ],
    );
}

/// Objects drawn in a plane seen from below have mirrored coordinates.
#[test]
fn objects_seen_from_below_bound_a_hatch() {
    use super::super::hatch_loops;
    use lisp_cad::bridge::HatchEdit;
    use ocs_plugin_api::host::codec::entities::{Arc, Entity, Line, LwPolyline, LwVertex};
    use ocs_plugin_api::host::codec::types::{Vector2, Vector3};
    use ocs_plugin_api::host::EntityType;
    use std::f64::consts::PI;

    let below = Vector3::new(0.0, 0.0, -1.0);
    let outline = |objects: &[EntityType]| {
        let mut hatch = super::Hatch::new();
        let edit = HatchEdit::Loop {
            flags: 1,
            objects: Vec::new(),
        };
        hatch_loops::edit(&mut hatch, &edit, objects).unwrap();
        (hatch.elevation, hatch.area().unwrap(), hatch.bounding_box())
    };

    let mut line = Line::new();
    (line.start, line.end) = (Vector3::new(3.0, 0.0, 4.0), Vector3::new(7.0, 0.0, 4.0));
    let mut arc = Arc::new();
    (arc.center, arc.radius) = (Vector3::new(-5.0, 0.0, -4.0), 2.0);
    (arc.start_angle, arc.end_angle, arc.normal) = (0.0, PI, below);
    let (height, area, _) = outline(&[EntityType::Line(line), EntityType::Arc(arc)]);
    assert_eq!(height, 4.0);
    assert!((area - 2.0 * PI).abs() < 1e-9, "{area}");

    let mut pline = LwPolyline::new();
    (pline.is_closed, pline.normal) = (true, below);
    pline.vertices = [(-1.0, 0.0), (-5.0, 0.0), (-5.0, 2.0)]
        .map(|(x, y)| LwVertex::new(Vector2::new(x, y)))
        .to_vec();
    pline.vertices[0].bulge = -1.0;
    let (_, area, bounds) = outline(&[EntityType::LwPolyline(pline)]);
    assert_eq!((bounds.min.x, bounds.max.x), (1.0, 5.0));
    assert!((area - (4.0 + 2.0 * PI)).abs() < 1e-9, "{area}");
}
