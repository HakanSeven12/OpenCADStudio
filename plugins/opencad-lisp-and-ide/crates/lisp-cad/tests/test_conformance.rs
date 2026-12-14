use std::sync::{Arc, Mutex};
use lisp_cad::{create_cad_env, MockCadBridge};
use lisp_core::{eval_str, Value};

fn setup_env() -> (Arc<Mutex<MockCadBridge>>, std::rc::Rc<std::cell::RefCell<lisp_core::Env>>) {
    let mock = Arc::new(Mutex::new(MockCadBridge::new()));
    let env = create_cad_env(mock.clone());
    (mock, env)
}

#[test]
fn test_conformance_special_forms() {
    let (_mock, mut env) = setup_env();

    // quote
    assert_eq!(eval_str("'(1 2 3)", &mut env).unwrap(), Value::from_slice(&[Value::Int(1), Value::Int(2), Value::Int(3)]));
    // setq & defun
    eval_str("(defun add2 (x) (+ x 2))", &mut env).unwrap();
    assert_eq!(eval_str("(add2 5)", &mut env).unwrap(), Value::Int(7));
    // if
    assert_eq!(eval_str("(if (= 1 1) \"yes\" \"no\")", &mut env).unwrap(), Value::Str("yes".into()));
    assert_eq!(eval_str("(if (= 1 2) \"yes\" \"no\")", &mut env).unwrap(), Value::Str("no".into()));
    // cond
    let cond_code = "(cond ((= 1 2) \"one\") ((= 2 2) \"two\") (t \"default\"))";
    assert_eq!(eval_str(cond_code, &mut env).unwrap(), Value::Str("two".into()));
    // while
    let while_code = "(setq i 0 acc 0) (while (< i 5) (setq acc (+ acc i)) (setq i (+ i 1))) acc";
    assert_eq!(eval_str(while_code, &mut env).unwrap(), Value::Int(10));
    // repeat
    let rep_code = "(setq r 1) (repeat 4 (setq r (* r 2))) r";
    assert_eq!(eval_str(rep_code, &mut env).unwrap(), Value::Int(16));
    // foreach
    let foreach_code = "(setq sum 0) (foreach x '(10 20 30) (setq sum (+ sum x))) sum";
    assert_eq!(eval_str(foreach_code, &mut env).unwrap(), Value::Int(60));
    // progn
    assert_eq!(eval_str("(progn (setq a 1) (setq b 2) (+ a b))", &mut env).unwrap(), Value::Int(3));
    // and / or
    assert_eq!(eval_str("(and 1 2 3)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(and 1 nil 3)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(or nil nil 42 nil)", &mut env).unwrap(), Value::T);
}

#[test]
fn test_conformance_core_eval() {
    let (_mock, mut env) = setup_env();

    // eval
    assert_eq!(eval_str("(eval '(+ 10 20))", &mut env).unwrap(), Value::Int(30));
    // apply
    assert_eq!(eval_str("(apply '+ '(1 2 3 4))", &mut env).unwrap(), Value::Int(10));
    // mapcar
    assert_eq!(eval_str("(mapcar '1+ '(10 20 30))", &mut env).unwrap(), Value::from_slice(&[Value::Int(11), Value::Int(21), Value::Int(31)]));
    // set & boundp
    eval_str("(set (quote myvar) 99)", &mut env).unwrap();
    assert_eq!(eval_str("myvar", &mut env).unwrap(), Value::Int(99));
    assert_eq!(eval_str("(boundp 'myvar)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(boundp 'nonexistent_xyz)", &mut env).unwrap(), Value::Nil);
    // null & not
    assert_eq!(eval_str("(null nil)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(null 5)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(not nil)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(type 42)", &mut env).unwrap(), Value::Sym(lisp_core::Symbol::new("INT")));
}

#[test]
fn test_conformance_math_and_bitwise() {
    let (_mock, mut env) = setup_env();

    assert_eq!(eval_str("(+ 1 2 3)", &mut env).unwrap(), Value::Int(6));
    assert_eq!(eval_str("(- 10 3 2)", &mut env).unwrap(), Value::Int(5));
    assert_eq!(eval_str("(* 2 3 4)", &mut env).unwrap(), Value::Int(24));
    assert_eq!(eval_str("(/ 20 2 2)", &mut env).unwrap(), Value::Int(5));
    assert_eq!(eval_str("(1+ 9)", &mut env).unwrap(), Value::Int(10));
    assert_eq!(eval_str("(1- 10)", &mut env).unwrap(), Value::Int(9));
    assert_eq!(eval_str("(abs -42)", &mut env).unwrap(), Value::Int(42));
    assert_eq!(eval_str("(max 1 5 3)", &mut env).unwrap(), Value::Int(5));
    assert_eq!(eval_str("(min 10 2 8)", &mut env).unwrap(), Value::Int(2));
    assert_eq!(eval_str("(rem 10 3)", &mut env).unwrap(), Value::Int(1));
    assert_eq!(eval_str("(sqrt 16.0)", &mut env).unwrap(), Value::Real(4.0));
    assert_eq!(eval_str("(expt 2 8)", &mut env).unwrap(), Value::Real(256.0));
    assert_eq!(eval_str("(fix 3.8)", &mut env).unwrap(), Value::Int(3));
    assert_eq!(eval_str("(float 5)", &mut env).unwrap(), Value::Real(5.0));
    assert_eq!(eval_str("(gcd 24 36)", &mut env).unwrap(), Value::Int(12));

    // Log & Exp
    assert_eq!(eval_str("(log (exp 1.0))", &mut env).unwrap(), Value::Real(1.0));

    // Bitwise: logand, logior, ~, lsh, boole
    assert_eq!(eval_str("(logand 7 3)", &mut env).unwrap(), Value::Int(3));
    assert_eq!(eval_str("(logior 4 2 1)", &mut env).unwrap(), Value::Int(7));
    assert_eq!(eval_str("(~ 0)", &mut env).unwrap(), Value::Int(-1));
    assert_eq!(eval_str("(lsh 1 4)", &mut env).unwrap(), Value::Int(16));
    assert_eq!(eval_str("(lsh 16 -2)", &mut env).unwrap(), Value::Int(4));
    assert_eq!(eval_str("(boole 1 5 3)", &mut env).unwrap(), Value::Int(1)); // AND
    assert_eq!(eval_str("(boole 7 5 3)", &mut env).unwrap(), Value::Int(7)); // OR
    assert_eq!(eval_str("(boole 6 5 3)", &mut env).unwrap(), Value::Int(6)); // XOR
}

#[test]
fn test_conformance_lists() {
    let (_mock, mut env) = setup_env();

    let tree = "'(((1 . 2) . (3 . 4)) . ((5 . 6) . (7 . 8)))";
    eval_str(&format!("(setq t1 {})", tree), &mut env).unwrap();

    assert_eq!(eval_str("(caar t1)", &mut env).unwrap(), Value::cons(Value::Int(1), Value::Int(2)));
    assert_eq!(eval_str("(cadr t1)", &mut env).unwrap(), Value::cons(Value::Int(5), Value::Int(6)));
    assert_eq!(eval_str("(caaar t1)", &mut env).unwrap(), Value::Int(1));
    assert_eq!(eval_str("(cdaar t1)", &mut env).unwrap(), Value::Int(2));
    assert_eq!(eval_str("(cadar t1)", &mut env).unwrap(), Value::Int(3));
    assert_eq!(eval_str("(cddar t1)", &mut env).unwrap(), Value::Int(4));
    assert_eq!(eval_str("(caadr t1)", &mut env).unwrap(), Value::Int(5));
    assert_eq!(eval_str("(cdadr t1)", &mut env).unwrap(), Value::Int(6));
    assert_eq!(eval_str("(caddr '((1) (2) 3))", &mut env).unwrap(), Value::Int(3));

    // 4th-level permutations
    let tree4 = "'((((1 . 2) . (3 . 4)) . ((5 . 6) . (7 . 8))) . (((9 . 10) . (11 . 12)) . ((13 . 14) . (15 . 16))))";
    eval_str(&format!("(setq t4 {})", tree4), &mut env).unwrap();

    assert_eq!(eval_str("(caaaar t4)", &mut env).unwrap(), Value::Int(1));
    assert_eq!(eval_str("(cdaaar t4)", &mut env).unwrap(), Value::Int(2));
    assert_eq!(eval_str("(cadaar t4)", &mut env).unwrap(), Value::Int(3));
    assert_eq!(eval_str("(cddaar t4)", &mut env).unwrap(), Value::Int(4));
    assert_eq!(eval_str("(caadar t4)", &mut env).unwrap(), Value::Int(5));
    assert_eq!(eval_str("(cdadar t4)", &mut env).unwrap(), Value::Int(6));
    assert_eq!(eval_str("(caddar t4)", &mut env).unwrap(), Value::Int(7));
    assert_eq!(eval_str("(cdddar t4)", &mut env).unwrap(), Value::Int(8));

    assert_eq!(eval_str("(caaadr t4)", &mut env).unwrap(), Value::Int(9));
    assert_eq!(eval_str("(cdaadr t4)", &mut env).unwrap(), Value::Int(10));
    assert_eq!(eval_str("(cadadr t4)", &mut env).unwrap(), Value::Int(11));
    assert_eq!(eval_str("(cddadr t4)", &mut env).unwrap(), Value::Int(12));
    assert_eq!(eval_str("(caaddr t4)", &mut env).unwrap(), Value::Int(13));
    assert_eq!(eval_str("(cdaddr t4)", &mut env).unwrap(), Value::Int(14));
    assert_eq!(eval_str("(cadddr t4)", &mut env).unwrap(), Value::Int(15));
    assert_eq!(eval_str("(cddddr t4)", &mut env).unwrap(), Value::Int(16));

    // nth, last, reverse, length, append, subst, assoc
    assert_eq!(eval_str("(nth 2 '(10 20 30 40))", &mut env).unwrap(), Value::Int(30));
    assert_eq!(eval_str("(last '(10 20 30))", &mut env).unwrap(), Value::Int(30));
    assert_eq!(eval_str("(reverse '(1 2 3))", &mut env).unwrap(), Value::from_slice(&[Value::Int(3), Value::Int(2), Value::Int(1)]));
    assert_eq!(eval_str("(length '(1 2 3 4))", &mut env).unwrap(), Value::Int(4));
    assert_eq!(eval_str("(append '(1 2) '(3 4))", &mut env).unwrap(), Value::from_slice(&[Value::Int(1), Value::Int(2), Value::Int(3), Value::Int(4)]));
    assert_eq!(eval_str("(assoc 10 '((0 . \"LINE\") (10 0 0 0)))", &mut env).unwrap(), Value::from_slice(&[Value::Int(10), Value::Int(0), Value::Int(0), Value::Int(0)]));
    assert_eq!(eval_str("(subst 99 2 '(1 2 3 2))", &mut env).unwrap(), Value::from_slice(&[Value::Int(1), Value::Int(99), Value::Int(3), Value::Int(99)]));
}

#[test]
fn test_conformance_strings_and_chars() {
    let (_mock, mut env) = setup_env();

    assert_eq!(eval_str("(strcat \"Open\" \"CAD\" \" Studio\")", &mut env).unwrap(), Value::Str("OpenCAD Studio".into()));
    assert_eq!(eval_str("(strlen \"OpenCADLISP\")", &mut env).unwrap(), Value::Int(11));
    assert_eq!(eval_str("(substr \"OpenCADLISP\" 8 4)", &mut env).unwrap(), Value::Str("LISP".into()));
    assert_eq!(eval_str("(strcase \"Hello World\")", &mut env).unwrap(), Value::Str("HELLO WORLD".into()));
    assert_eq!(eval_str("(strcase \"Hello World\" t)", &mut env).unwrap(), Value::Str("hello world".into()));
    assert_eq!(eval_str("(itoa 123)", &mut env).unwrap(), Value::Str("123".into()));
    assert_eq!(eval_str("(atoi \"456\")", &mut env).unwrap(), Value::Int(456));
    assert_eq!(eval_str("(atof \"3.14\")", &mut env).unwrap(), Value::Real(3.14));
    assert_eq!(eval_str("(rtos 12.3456 2 2)", &mut env).unwrap(), Value::Str("12.35".into()));
    assert_eq!(eval_str("(ascii \"A\")", &mut env).unwrap(), Value::Int(65));
    assert_eq!(eval_str("(chr 65)", &mut env).unwrap(), Value::Str("A".into()));
    assert_eq!(eval_str("(wcmatch \"WALL-100\" \"WALL-*\")", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(wcmatch \"DOOR-100\" \"WALL-*\")", &mut env).unwrap(), Value::Nil);

    // angtof & distof
    let ang = eval_str("(angtof \"180\")", &mut env).unwrap();
    assert_eq!(ang, Value::Real(std::f64::consts::PI));
    assert_eq!(eval_str("(distof \"123.45\")", &mut env).unwrap(), Value::Real(123.45));
}

#[test]
fn test_conformance_geometry() {
    let (_mock, mut env) = setup_env();

    // distance
    assert_eq!(eval_str("(distance '(0 0 0) '(3 4 0))", &mut env).unwrap(), Value::Real(5.0));
    // angle
    let ang = eval_str("(angle '(0 0 0) '(1 1 0))", &mut env).unwrap();
    assert_eq!(ang, Value::Real(std::f64::consts::FRAC_PI_4));
    // polar
    let pt = eval_str("(polar '(0 0 0) 0.0 10.0)", &mut env).unwrap();
    let pt_vec = pt.to_vec().unwrap();
    assert_eq!(pt_vec[0], Value::Real(10.0));
    assert_eq!(pt_vec[1], Value::Real(0.0));

    // inters: intersecting cross at (5, 5, 0)
    let isect = eval_str("(inters '(0 5 0) '(10 5 0) '(5 0 0) '(5 10 0))", &mut env).unwrap();
    assert_eq!(isect, Value::from_slice(&[Value::Real(5.0), Value::Real(5.0), Value::Real(0.0)]));
    // parallel lines
    assert_eq!(eval_str("(inters '(0 0 0) '(10 0 0) '(0 5 0) '(10 5 0))", &mut env).unwrap(), Value::Nil);
}

#[test]
fn test_conformance_vl_extensions() {
    let (_mock, mut env) = setup_env();

    // vl-string-*
    assert_eq!(eval_str("(vl-string-search \"cad\" \"opencad\")", &mut env).unwrap(), Value::Int(4));
    assert_eq!(eval_str("(vl-string-subst \"CAD\" \"cad\" \"opencad\")", &mut env).unwrap(), Value::Str("openCAD".into()));
    assert_eq!(eval_str("(vl-string-trim \"*\" \"***hello***\")", &mut env).unwrap(), Value::Str("hello".into()));
    assert_eq!(eval_str("(vl-string-translate \"abc\" \"123\" \"a-b-c-d\")", &mut env).unwrap(), Value::Str("1-2-3-d".into()));

    // vl-list-*
    assert_eq!(eval_str("(vl-list-length '(1 2 3))", &mut env).unwrap(), Value::Int(3));
    assert_eq!(eval_str("(vl-sort '(3 1 4 1 5) '<)", &mut env).unwrap(), Value::from_slice(&[Value::Int(1), Value::Int(3), Value::Int(4), Value::Int(5)]));
    assert_eq!(eval_str("(vl-sort-i '(30 10 20) '<)", &mut env).unwrap(), Value::from_slice(&[Value::Int(1), Value::Int(2), Value::Int(0)]));
    assert_eq!(eval_str("(vl-remove 2 '(1 2 3 2 4))", &mut env).unwrap(), Value::from_slice(&[Value::Int(1), Value::Int(3), Value::Int(4)]));
    assert_eq!(eval_str("(vl-every 'numberp '(1 2 3))", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vl-every 'numberp '(1 \"two\" 3))", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vl-some 'numberp '(\"a\" 2 \"c\"))", &mut env).unwrap(), Value::T);

    // vl-member-if
    let m = eval_str("(vl-member-if 'numberp '(\"a\" \"b\" 42 \"c\"))", &mut env).unwrap();
    assert_eq!(m, Value::from_slice(&[Value::Int(42), Value::Str("c".into())]));

    // vl-filename-*
    assert_eq!(eval_str("(vl-filename-base \"C:/drawings/floorplan.dwg\")", &mut env).unwrap(), Value::Str("floorplan".into()));
    assert_eq!(eval_str("(vl-filename-extension \"C:/drawings/floorplan.dwg\")", &mut env).unwrap(), Value::Str(".dwg".into()));

    // vl-catch-all-*
    eval_str("(setq err (vl-catch-all-apply '/ '(10 0)))", &mut env).unwrap();
    assert_eq!(eval_str("(vl-catch-all-error-p err)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vl-catch-all-error-p \"not an error\")", &mut env).unwrap(), Value::Nil);
}

#[test]
fn test_conformance_cad_and_vlax() {
    let (_mock, mut env) = setup_env();

    // Database: entmake, entlast, entget, entmod, entupd, handent
    eval_str("(entmake '((0 . \"LINE\") (8 . \"WALL\") (10 0.0 0.0 0.0) (11 100.0 0.0 0.0)))", &mut env).unwrap();
    let last_e = eval_str("(setq e1 (entlast))", &mut env).unwrap();
    assert!(matches!(last_e, Value::Ename(_)));

    let _elist = eval_str("(entget e1)", &mut env).unwrap();
    assert_eq!(eval_str("(cdr (assoc 8 (entget e1)))", &mut env).unwrap(), Value::Str("WALL".into()));

    eval_str("(entmod (subst '(8 . \"PARTITION\") '(8 . \"WALL\") (entget e1)))", &mut env).unwrap();
    assert_eq!(eval_str("(cdr (assoc 8 (entget e1)))", &mut env).unwrap(), Value::Str("PARTITION".into()));
    assert_eq!(eval_str("(entupd e1)", &mut env).unwrap(), last_e);

    // handent
    assert_eq!(eval_str("(handent \"1\")", &mut env).unwrap(), last_e);

    // Selection Sets
    eval_str("(entmake '((0 . \"LINE\") (8 . \"WALL\")))", &mut env).unwrap();
    let ss = eval_str("(setq ss1 (ssget \"X\"))", &mut env).unwrap();
    assert!(matches!(ss, Value::PickSet(_)));
    assert_eq!(eval_str("(sslength ss1)", &mut env).unwrap(), Value::Int(2));
    assert_eq!(eval_str("(ssname ss1 0)", &mut env).unwrap(), last_e);
    assert_eq!(eval_str("(ssmemb e1 ss1)", &mut env).unwrap(), eval_str("e1", &mut env).unwrap());

    // Interactive inputs
    let pt = eval_str("(getpoint \"Pick a point: \")", &mut env).unwrap();
    assert_eq!(pt, Value::from_slice(&[Value::Real(10.0), Value::Real(20.0), Value::Real(0.0)]));
    assert_eq!(eval_str("(getdist '(0 0 0) \"Pick dist: \")", &mut env).unwrap(), Value::Real(50.0));
    assert_eq!(eval_str("(getcorner '(0 0 0) \"Corner: \")", &mut env).unwrap(), Value::from_slice(&[Value::Real(10.0), Value::Real(20.0), Value::Real(0.0)]));
    assert_eq!(eval_str("(getint \"Enter count: \")", &mut env).unwrap(), Value::Int(42));
    assert_eq!(eval_str("(getreal \"Enter float: \")", &mut env).unwrap(), Value::Real(3.14159));
    assert_eq!(eval_str("(getstring \"Enter text: \")", &mut env).unwrap(), Value::Str("TEST_STRING".into()));
    assert_eq!(eval_str("(getkword \"Option [Yes/No]: \")", &mut env).unwrap(), Value::Str("YES".into()));
    assert_eq!(eval_str("(initget 1 \"Yes No\")", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(getorient '(0 0 0) \"Direction: \")", &mut env).unwrap(), Value::Real(1.1071487177940905));

    // VLAX Object Model emulation
    eval_str("(setq vla (vlax-ename->vla-object e1))", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-vla-object->ename vla)", &mut env).unwrap(), last_e);
    assert_eq!(eval_str("(vlax-get-property vla 'Layer)", &mut env).unwrap(), Value::Str("PARTITION".into()));
    assert_eq!(eval_str("(vlax-get vla 'Layer)", &mut env).unwrap(), Value::Str("PARTITION".into()));
    eval_str("(vlax-put-property vla 'Layer \"EXTERIOR\")", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-get vla 'Layer)", &mut env).unwrap(), Value::Str("EXTERIOR".into()));
    assert_eq!(eval_str("(vlax-method-applicable-p vla 'Delete)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vlax-property-available-p vla 'Layer)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vlax-variant-value (vlax-make-variant 42))", &mut env).unwrap(), Value::Int(42));

    // VLAX Curves (LINE is parameterized by arc length: 0.0 -> length)
    assert_eq!(eval_str("(vlax-curve-getstartpoint e1)", &mut env).unwrap(), Value::from_slice(&[Value::Real(0.0), Value::Real(0.0), Value::Real(0.0)]));
    assert_eq!(eval_str("(vlax-curve-getendpoint e1)", &mut env).unwrap(), Value::from_slice(&[Value::Real(100.0), Value::Real(0.0), Value::Real(0.0)]));
    assert_eq!(eval_str("(vlax-curve-getendparam e1)", &mut env).unwrap(), Value::Real(100.0));
    assert_eq!(eval_str("(vlax-curve-getdistatparam e1 25.0)", &mut env).unwrap(), Value::Real(25.0));
    assert_eq!(eval_str("(vlax-curve-getparamatdist e1 75.0)", &mut env).unwrap(), Value::Real(75.0));

    // VLAX LData
    eval_str("(vlax-ldata-put \"PROJECT\" \"REV\" \"1.0.4\")", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-ldata-get \"PROJECT\" \"REV\")", &mut env).unwrap(), Value::Str("1.0.4".into()));
    let ldata_list = eval_str("(vlax-ldata-list \"PROJECT\")", &mut env).unwrap();
    assert_eq!(ldata_list, Value::from_slice(&[Value::cons(Value::Str("REV".into()), Value::Str("1.0.4".into()))]));
    assert_eq!(eval_str("(vlax-ldata-delete \"PROJECT\" \"REV\")", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vlax-ldata-get \"PROJECT\" \"REV\")", &mut env).unwrap(), Value::Nil);

    // ── Clipboard Operations (get_clipboard, set_clipboard) ──
    assert_eq!(eval_str("(set_clipboard \"OpenCAD Clipboard Text 123\")", &mut env).unwrap(), Value::Str("OpenCAD Clipboard Text 123".into()));
    assert_eq!(eval_str("(get_clipboard)", &mut env).unwrap(), Value::Str("OpenCAD Clipboard Text 123".into()));
}

#[test]
fn test_table_and_curve_features() {
    let (mock, mut env) = setup_env();

    // 1. Symbol table search (tblsearch) for all standard tables
    assert!(eval_str("(tblsearch \"LAYER\" \"0\")", &mut env).unwrap() != Value::Nil);
    assert!(eval_str("(tblsearch \"LTYPE\" \"CONTINUOUS\")", &mut env).unwrap() != Value::Nil);
    assert!(eval_str("(tblsearch \"STYLE\" \"STANDARD\")", &mut env).unwrap() != Value::Nil);
    assert!(eval_str("(tblsearch \"BLOCK\" \"*MODEL_SPACE\")", &mut env).unwrap() != Value::Nil);
    assert!(eval_str("(tblsearch \"DIMSTYLE\" \"STANDARD\")", &mut env).unwrap() != Value::Nil);
    assert!(eval_str("(tblsearch \"APPID\" \"ACAD\")", &mut env).unwrap() != Value::Nil);
    assert!(eval_str("(tblsearch \"VIEW\" \"TOP\")", &mut env).unwrap() != Value::Nil);
    assert!(eval_str("(tblsearch \"VPORT\" \"*ACTIVE\")", &mut env).unwrap() != Value::Nil);
    assert!(eval_str("(tblsearch \"UCS\" \"WORLD\")", &mut env).unwrap() != Value::Nil);
    assert_eq!(eval_str("(tblsearch \"LAYER\" \"NON_EXISTENT\")", &mut env).unwrap(), Value::Nil);

    // 2. Symbol table next (tblnext)
    let next_layer = eval_str("(tblnext \"LAYER\" T)", &mut env).unwrap();
    assert!(next_layer != Value::Nil);
    let next_layer2 = eval_str("(tblnext \"LAYER\")", &mut env).unwrap();
    assert!(next_layer2 != Value::Nil);

    // 3. Selection (entsel, nentsel, nentselp)
    eval_str("(entmake '((0 . \"LINE\") (8 . \"0\") (10 0.0 0.0 0.0) (11 50.0 0.0 0.0)))", &mut env).unwrap();
    let es = eval_str("(entsel \"Pick: \")", &mut env).unwrap();
    assert!(matches!(es, Value::Cons(_)));
    let nes = eval_str("(nentsel)", &mut env).unwrap();
    assert!(matches!(nes, Value::Cons(_)));
    let nesp = eval_str("(nentselp \"Pick nested: \" '(0.0 0.0 0.0))", &mut env).unwrap();
    assert!(matches!(nesp, Value::Cons(_)));
    assert!(eval_str("(entsel 123)", &mut env).is_err());
    eval_str("(command \"_.ERASE\" (entsel \"Pick to erase: \") \"\")", &mut env).unwrap();
    assert!(
        mock.lock()
            .unwrap()
            .executed_commands
            .last()
            .is_some_and(|cmd| cmd.starts_with("_.ERASE ") && !cmd.contains("0.0000")),
        "Passing (entsel) to (command) should serialize the entity handle, not the pick point"
    );

    // 4. Undo Marks
    assert_eq!(mock.lock().unwrap().undo_marks, 0);
    eval_str("(vla-StartUndoMark (vla-get-ActiveDocument (vlax-get-acad-object)))", &mut env).unwrap();
    assert_eq!(mock.lock().unwrap().undo_marks, 1);
    eval_str("(vla-EndUndoMark (vla-get-ActiveDocument (vlax-get-acad-object)))", &mut env).unwrap();
    assert_eq!(mock.lock().unwrap().undo_marks, 0);

    // 5. Lightweight Polyline Curve Geometry & Coordinates
    eval_str(r#"(entmake '(
        (0 . "LWPOLYLINE")
        (100 . "AcDbEntity")
        (100 . "AcDbPolyline")
        (90 . 4)
        (70 . 1)
        (10 0.0 0.0 0.0)
        (10 100.0 0.0 0.0)
        (10 100.0 50.0 0.0)
        (10 0.0 50.0 0.0)
    ))"#, &mut env).unwrap();
    eval_str("(setq pline (entlast))", &mut env).unwrap();

    let coords = eval_str("(vlax-safearray->list (vlax-variant-value (vla-get-Coordinates (vlax-ename->vla-object pline))))", &mut env).unwrap();
    assert_eq!(coords, Value::from_slice(&[
        Value::Real(0.0), Value::Real(0.0),
        Value::Real(100.0), Value::Real(0.0),
        Value::Real(100.0), Value::Real(50.0),
        Value::Real(0.0), Value::Real(50.0),
    ]));

    assert_eq!(eval_str("(vlax-curve-isClosed pline)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vlax-curve-getEndParam pline)", &mut env).unwrap(), Value::Real(4.0));
    assert_eq!(eval_str("(vlax-curve-getPointAtParam pline 0.5)", &mut env).unwrap(), Value::from_slice(&[Value::Real(50.0), Value::Real(0.0), Value::Real(0.0)]));
    assert_eq!(eval_str("(vlax-curve-getPointAtParam pline 1.5)", &mut env).unwrap(), Value::from_slice(&[Value::Real(100.0), Value::Real(25.0), Value::Real(0.0)]));
    assert_eq!(eval_str("(vlax-curve-getFirstDeriv pline 0.5)", &mut env).unwrap(), Value::from_slice(&[Value::Real(100.0), Value::Real(0.0), Value::Real(0.0)]));
    assert_eq!(eval_str("(vlax-curve-getClosestPointTo pline '(50.0 10.0 0.0))", &mut env).unwrap(), Value::from_slice(&[Value::Real(50.0), Value::Real(0.0), Value::Real(0.0)]));
    assert_eq!(eval_str("(vlax-curve-getDistAtParam pline 4.0)", &mut env).unwrap(), Value::Real(300.0));
    assert_eq!(eval_str("(vlax-curve-getPointAtDist pline 150.0)", &mut env).unwrap(), Value::from_slice(&[Value::Real(100.0), Value::Real(50.0), Value::Real(0.0)]));

    // 6. Special form LET
    let let_res = eval_str("(let ((x 10) (y 25)) (+ x y))", &mut env).unwrap();
    assert_eq!(let_res, Value::Int(35));

    // 7. initdia, vl-cmdf, command-s
    assert_eq!(eval_str("(initdia)", &mut env).unwrap(), Value::Nil);
    assert!(mock.lock().unwrap().init_dia_flag);
    assert_eq!(eval_str("(initdia 0)", &mut env).unwrap(), Value::Nil);
    assert!(!mock.lock().unwrap().init_dia_flag);
    assert_eq!(eval_str("(initdia 1)", &mut env).unwrap(), Value::Nil);
    assert!(mock.lock().unwrap().init_dia_flag);
    assert_eq!(eval_str("(initdia nil)", &mut env).unwrap(), Value::Nil);
    assert!(!mock.lock().unwrap().init_dia_flag);

    assert_eq!(eval_str("(vl-cmdf \"LINE\" '(0 0) '(10 10) \"\")", &mut env).unwrap(), Value::T);
    assert_eq!(
        mock.lock().unwrap().executed_commands.last().map(|s| s.as_str()),
        Some("LINE 0.0000,0.0000 10.0000,10.0000 ENTER")
    );
    assert_eq!(eval_str("(command-s \"LINE\" '(1 1) '(5 5) \"\")", &mut env).unwrap(), Value::Nil);
    assert_eq!(
        mock.lock().unwrap().executed_commands.last().map(|s| s.as_str()),
        Some("LINE 1.0000,1.0000 5.0000,5.0000 ENTER")
    );
}

#[test]
fn test_conformance_eq() {
    let (_mock, mut env) = setup_env();

    eval_str("(entmake '((0 . \"CIRCLE\") (8 . \"0\") (10 0.0 0.0 0.0) (40 5.0)))", &mut env).unwrap();
    eval_str("(setq e1 (entlast))", &mut env).unwrap();
    assert_eq!(eval_str("(eq e1 (entlast))", &mut env).unwrap(), Value::T);

    eval_str("(entmake '((0 . \"LINE\") (8 . \"0\") (10 0.0 0.0 0.0) (11 10.0 0.0 0.0)))", &mut env).unwrap();
    eval_str("(setq e2 (entlast))", &mut env).unwrap();
    assert_eq!(eval_str("(eq e1 e2)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(eq (cdr (assoc 0 (entget e2))) \"LINE\")", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(eq (cdr (assoc 0 (entget e2))) \"CIRCLE\")", &mut env).unwrap(), Value::Nil);

    eval_str("(setq ss1 (ssadd) ss2 ss1 ss3 (ssadd))", &mut env).unwrap();
    assert_eq!(eval_str("(eq ss1 ss2)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(eq ss1 ss3)", &mut env).unwrap(), Value::Nil);

    assert_eq!(eval_str("(eq (vlax-ename->vla-object e1) (vlax-ename->vla-object e1))", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(eq (vlax-ename->vla-object e1) (vlax-ename->vla-object e2))", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(eq e1 (vlax-ename->vla-object e1))", &mut env).unwrap(), Value::Nil);
}

#[test]
fn test_issue_15_vlax_curve_arc_circle_and_bulged_polyline() {
    let (_mock, mut env) = setup_env();
    let pi = std::f64::consts::PI;

    let pt_near = |val: Value, expected: [f64; 3]| {
        let coords = val.to_vec().expect("point list");
        assert_eq!(coords.len(), 3);
        for (i, exp) in expected.iter().enumerate() {
            let actual = match coords[i] {
                Value::Real(r) => r,
                Value::Int(n) => n as f64,
                ref other => panic!("expected numeric coord, got {other:?}"),
            };
            assert!(
                (actual - exp).abs() < 1e-5,
                "coord[{i}] mismatch: actual={actual}, expected={exp}"
            );
        }
    };
    let num_near = |val: Value, expected: f64| {
        let actual = match val {
            Value::Real(r) => r,
            Value::Int(n) => n as f64,
            other => panic!("expected number, got {other:?}"),
        };
        assert!(
            (actual - expected).abs() < 1e-5,
            "number mismatch: actual={actual}, expected={expected}"
        );
    };

    // Quarter-circle ARC centered at (10, 20), R=5, from 0 to pi/2
    eval_str(
        &format!(
            "(entmake '((0 . \"ARC\") (8 . \"0\") (10 10.0 20.0 0.0) (40 . 5.0) (50 . 0.0) (51 . {})))",
            pi / 2.0
        ),
        &mut env,
    )
    .unwrap();
    eval_str("(setq arc (entlast))", &mut env).unwrap();

    pt_near(eval_str("(vlax-curve-getStartPoint arc)", &mut env).unwrap(), [15.0, 20.0, 0.0]);
    pt_near(eval_str("(vlax-curve-getEndPoint arc)", &mut env).unwrap(), [10.0, 25.0, 0.0]);
    num_near(eval_str("(vlax-curve-getStartParam arc)", &mut env).unwrap(), 0.0);
    num_near(eval_str("(vlax-curve-getEndParam arc)", &mut env).unwrap(), pi / 2.0);
    let mid_r = 5.0 * (pi / 4.0).cos();
    pt_near(
        eval_str(&format!("(vlax-curve-getPointAtParam arc {})", pi / 4.0), &mut env).unwrap(),
        [10.0 + mid_r, 20.0 + mid_r, 0.0],
    );
    pt_near(eval_str("(vlax-curve-getFirstDeriv arc 0.0)", &mut env).unwrap(), [0.0, 5.0, 0.0]);
    num_near(
        eval_str(&format!("(vlax-curve-getDistAtParam arc {})", pi / 2.0), &mut env).unwrap(),
        2.5 * pi,
    );
    num_near(
        eval_str(&format!("(vlax-curve-getParamAtDist arc {})", 1.25 * pi), &mut env).unwrap(),
        pi / 4.0,
    );
    pt_near(
        eval_str("(vlax-curve-getClosestPointTo arc '(20.0 30.0 0.0))", &mut env).unwrap(),
        [10.0 + mid_r, 20.0 + mid_r, 0.0],
    );
    pt_near(
        eval_str("(vlax-curve-getClosestPointTo arc '(10.0 10.0 0.0))", &mut env).unwrap(),
        [15.0, 20.0, 0.0],
    );
    num_near(
        eval_str(
            &format!("(vlax-curve-getParamAtPoint arc '({} {} 0.0))", 10.0 + mid_r, 20.0 + mid_r),
            &mut env,
        )
        .unwrap(),
        pi / 4.0,
    );
    num_near(
        eval_str(
            &format!("(vlax-curve-getDistAtPoint arc '({} {} 0.0))", 10.0 + mid_r, 20.0 + mid_r),
            &mut env,
        )
        .unwrap(),
        1.25 * pi,
    );
    // Off-curve point returns nil
    assert_eq!(eval_str("(vlax-curve-getParamAtPoint arc '(10.0 20.0 0.0))", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vlax-curve-isClosed arc)", &mut env).unwrap(), Value::Nil);

    // CIRCLE centered at (0, 0), R=4
    eval_str("(entmake '((0 . \"CIRCLE\") (8 . \"0\") (10 0.0 0.0 0.0) (40 . 4.0)))", &mut env).unwrap();
    eval_str("(setq cir (entlast))", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-curve-isClosed cir)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vlax-curve-isPeriodic cir)", &mut env).unwrap(), Value::T);
    num_near(eval_str("(vlax-curve-getArea cir)", &mut env).unwrap(), pi * 16.0);
    num_near(
        eval_str(&format!("(vlax-curve-getDistAtParam cir {})", 2.0 * pi), &mut env).unwrap(),
        8.0 * pi,
    );

    // Bulged LWPOLYLINE: semicircle from (0,0) to (10,0) with bulge +1.0 (CCW through (5,-5))
    eval_str(
        "(entmake '((0 . \"LWPOLYLINE\") (8 . \"0\") (70 . 0) (10 0.0 0.0 0.0) (42 . 1.0) (10 10.0 0.0 0.0) (42 . 0.0)))",
        &mut env,
    )
    .unwrap();
    eval_str("(setq bpl (entlast))", &mut env).unwrap();
    pt_near(eval_str("(vlax-curve-getPointAtParam bpl 0.5)", &mut env).unwrap(), [5.0, -5.0, 0.0]);
    num_near(eval_str("(vlax-curve-getDistAtParam bpl 1.0)", &mut env).unwrap(), 5.0 * pi);
    pt_near(eval_str("(vlax-curve-getClosestPointTo bpl '(5.0 -10.0 0.0))", &mut env).unwrap(), [5.0, -5.0, 0.0]);
    num_near(eval_str("(vlax-curve-getParamAtPoint bpl '(5.0 -5.0 0.0))", &mut env).unwrap(), 0.5);
    num_near(eval_str("(vlax-curve-getDistAtPoint bpl '(5.0 -5.0 0.0))", &mut env).unwrap(), 2.5 * pi);

    // Closed 2-vertex circle made of two semicircular bulges (R=5, area = 25*pi)
    eval_str(
        "(entmake '((0 . \"LWPOLYLINE\") (8 . \"0\") (70 . 1) (10 0.0 0.0 0.0) (42 . 1.0) (10 10.0 0.0 0.0) (42 . 1.0)))",
        &mut env,
    )
    .unwrap();
    eval_str("(setq bcirc (entlast))", &mut env).unwrap();
    num_near(eval_str("(vlax-curve-getArea bcirc)", &mut env).unwrap(), 25.0 * pi);
}

#[test]
fn vlax_curve_derivatives_periodic_and_projection_follow_the_reference() {
    let (_mock, mut env) = setup_env();
    let near = |val: Value, expected: [f64; 3]| {
        let items: Vec<f64> = val
            .to_vec()
            .expect("point list")
            .iter()
            .map(|v| match v {
                Value::Real(r) => *r,
                Value::Int(n) => *n as f64,
                other => panic!("expected a number, got {other:?}"),
            })
            .collect();
        assert_eq!(items.len(), 3, "{val}");
        for k in 0..3 {
            assert!((items[k] - expected[k]).abs() < 1e-6, "{items:?} vs {expected:?}");
        }
    };
    eval_str("(setq pl (entmakex '((0 . \"LWPOLYLINE\") (100 . \"AcDbEntity\") (100 . \"AcDbPolyline\") (90 . 3) (70 . 0) (10 0.0 30.0) (42 . 1.0) (10 10.0 30.0) (42 . -0.5) (10 10.0 40.0) (10 20.0 40.0))))", &mut env).unwrap();
    // Arc segments: derivatives with respect to the angle; straight ones: the chord.
    near(eval_str("(vlax-curve-getFirstDeriv pl 0.0)", &mut env).unwrap(), [0.0, -5.0, 0.0]);
    near(eval_str("(vlax-curve-getSecondDeriv pl 0.5)", &mut env).unwrap(), [0.0, 5.0, 0.0]);
    near(eval_str("(vlax-curve-getFirstDeriv pl 1.0)", &mut env).unwrap(), [-5.0, 3.75, 0.0]);
    near(eval_str("(vlax-curve-getSecondDeriv pl 1.5)", &mut env).unwrap(), [-6.25, 0.0, 0.0]);
    near(eval_str("(vlax-curve-getFirstDeriv pl 2.5)", &mut env).unwrap(), [10.0, 0.0, 0.0]);
    assert_eq!(eval_str("(vlax-curve-getFirstDeriv pl 4.0)", &mut env).unwrap(), Value::Nil);
    near(
        eval_str("(vlax-curve-getClosestPointToProjection pl '(5.0 20.0 7.0) '(0.0 0.0 1.0))", &mut env).unwrap(),
        [5.0, 25.0, 0.0],
    );
    eval_str("(setq ln (entmakex '((0 . \"LINE\") (10 0.0 0.0 0.0) (11 10.0 0.0 0.0))))", &mut env).unwrap();
    near(
        eval_str("(vlax-curve-getClosestPointToProjection ln '(5.0 3.0 2.0) '(0.0 1.0 1.0))", &mut env).unwrap(),
        [5.0, 0.0, 0.0],
    );

    // Periodic: a closed polyline is, but takes no parameter past its end; one that
    // only ends on its first vertex is neither closed nor periodic.
    eval_str("(setq pc (entmakex '((0 . \"LWPOLYLINE\") (100 . \"AcDbEntity\") (100 . \"AcDbPolyline\") (90 . 4) (70 . 1) (10 0.0 0.0) (10 100.0 0.0) (10 100.0 50.0) (10 0.0 50.0))))", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-curve-isPeriodic pc)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vlax-curve-getPointAtParam pc 4.5)", &mut env).unwrap(), Value::Nil);
    eval_str("(setq po (entmakex '((0 . \"LWPOLYLINE\") (100 . \"AcDbEntity\") (100 . \"AcDbPolyline\") (90 . 3) (70 . 0) (10 0.0 0.0) (10 5.0 0.0) (10 0.0 0.0))))", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-curve-isPeriodic po)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vlax-curve-isClosed po)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vlax-curve-getEndParam po)", &mut env).unwrap(), Value::Real(2.0));

    // Not a curve.
    eval_str("(setq tx (entmakex '((0 . \"TEXT\") (10 0.0 0.0 0.0) (40 . 1.0) (1 . \"a\"))))", &mut env).unwrap();
    let msg = eval_str("(vl-catch-all-error-message (vl-catch-all-apply 'vlax-curve-getEndParam (list tx)))", &mut env).unwrap();
    assert!(msg.to_string().contains("bad argument value: AcDbCurve"), "{msg}");
}

#[test]
fn test_issue_16_and_19_missing_builtins_and_activex() {
    let (mock, mut env) = setup_env();

    // Non-numeric = and /=
    assert_eq!(eval_str("(= '(1 2) 'a)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(= '(1 2) '(1 2))", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(= 1 1.0)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(= 1 \"1\")", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(/= '(1 2) 'a)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(/= '(1 2) '(1 2))", &mut env).unwrap(), Value::Nil);

    // vl-list*
    assert_eq!(
        eval_str("(vl-list* 1 2 '(3 4))", &mut env).unwrap(),
        Value::from_slice(&[Value::Int(1), Value::Int(2), Value::Int(3), Value::Int(4)])
    );
    assert_eq!(eval_str("(vl-list* 1 2)", &mut env).unwrap(), Value::cons(Value::Int(1), Value::Int(2)));
    assert_eq!(eval_str("(vl-list* 'x)", &mut env).unwrap(), Value::Sym(lisp_core::Symbol::new("X")));

    // menucmd DIESEL: edtime, other functions & fallback
    assert_eq!(
        eval_str("(menucmd \"M=$(if,$(eq,$(getvar,clayer),0),$(rtos,1.256,2,2),no)\")", &mut env).unwrap(),
        Value::Str("1.26".into())
    );
    eval_str("(setvar \"DATE\" 2451544.91568287)", &mut env).unwrap();
    assert_eq!(
        eval_str("(menucmd \"m=$(edtime,0,DD.MO.YYYY)\")", &mut env).unwrap(),
        Value::Str("31.12.1999".into())
    );
    let yr = eval_str("(menucmd \"m=$(edtime,0,yyyy)\")", &mut env).unwrap();
    if let Value::Str(s) = yr {
        assert_eq!(s.len(), 4);
        assert!(s.chars().all(|c| c.is_ascii_digit()));
    } else {
        panic!("expected string from menucmd");
    }
    assert_eq!(eval_str("(menucmd \"S=SCREEN\")", &mut env).unwrap(), Value::Str(String::new()));

    // trans WCS <-> UCS and OCS Arbitrary Axis Algorithm
    assert_eq!(
        eval_str("(trans '(1 2 3) 0 1)", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(1.0), Value::Real(2.0), Value::Real(3.0)])
    );
    // Extrusion normal (0 1 0) -> Arbitrary Axis: ax = Wz x N = (0,0,1)x(0,1,0) = (-1,0,0)
    assert_eq!(
        eval_str("(trans '(1 0 0) '(0 1 0) 0 1)", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(-1.0), Value::Real(0.0), Value::Real(0.0)])
    );

    // ActiveX document, modelspace, layers, vlax-for, ObjectName casing, strict errors (#19)
    eval_str("(setq app (vlax-get-acad-object))", &mut env).unwrap();
    eval_str("(setq doc (vla-get-activedocument app))", &mut env).unwrap();
    eval_str("(setq ms (vla-get-modelspace doc))", &mut env).unwrap();
    assert_eq!(eval_str("(vla-get-objectname app)", &mut env).unwrap(), Value::Str("IAcadApplication".into()));
    assert_eq!(eval_str("(vla-get-objectname doc)", &mut env).unwrap(), Value::Str("IAcadDocument".into()));
    assert_eq!(eval_str("(vla-get-objectname ms)", &mut env).unwrap(), Value::Str("IAcadModelSpace".into()));

    eval_str("(setq ln (vla-addline ms (vlax-3d-point 0 0 0) (vlax-3d-point 10 0 0)))", &mut env).unwrap();
    eval_str("(setq txt (vla-addtext ms \"Hello\" (vlax-3d-point 2 3 0) 2.5))", &mut env).unwrap();
    eval_str("(entmake '((0 . \"LWPOLYLINE\") (70 . 0) (10 0 0 0) (10 5 5 0)))", &mut env).unwrap();
    eval_str("(setq pl (vlax-ename->vla-object (entlast)))", &mut env).unwrap();
    eval_str("(entmake '((0 . \"INSERT\") (2 . \"BLK\") (10 1 2 0)))", &mut env).unwrap();
    eval_str("(setq ins (vlax-ename->vla-object (entlast)))", &mut env).unwrap();

    // Standard ObjectName casing
    assert_eq!(eval_str("(vla-get-objectname ln)", &mut env).unwrap(), Value::Str("AcDbLine".into()));
    assert_eq!(eval_str("(vla-get-objectname txt)", &mut env).unwrap(), Value::Str("AcDbText".into()));
    assert_eq!(eval_str("(vla-get-objectname pl)", &mut env).unwrap(), Value::Str("AcDbPolyline".into()));
    assert_eq!(eval_str("(vla-get-objectname ins)", &mut env).unwrap(), Value::Str("AcDbBlockReference".into()));

    // TextString get/put
    assert_eq!(eval_str("(vla-get-textstring txt)", &mut env).unwrap(), Value::Str("Hello".into()));
    eval_str("(vla-put-textstring txt \"World\")", &mut env).unwrap();
    assert_eq!(eval_str("(vla-get-textstring txt)", &mut env).unwrap(), Value::Str("World".into()));

    // vlax-for over ModelSpace and Layers
    assert_eq!(
        eval_str("(setq cnt 0) (vlax-for o ms (setq cnt (1+ cnt))) cnt", &mut env).unwrap(),
        Value::Int(4)
    );
    eval_str("(setq layers (vla-get-layers doc))", &mut env).unwrap();
    eval_str("(setq wlay (vla-add layers \"WALLS\"))", &mut env).unwrap();
    eval_str("(vla-put-color wlay 1)", &mut env).unwrap();
    assert_eq!(eval_str("(vla-get-color (vla-item layers \"WALLS\"))", &mut env).unwrap(), Value::Int(1));
    let layer_names = eval_str(
        "(setq lnames nil) (vlax-for l layers (setq lnames (cons (vla-get-name l) lnames))) lnames",
        &mut env,
    )
    .unwrap()
    .to_vec()
    .unwrap();
    assert!(layer_names.contains(&Value::Str("WALLS".into())));

    // ActiveX entity transforms & GetBoundingBox out-parameters
    eval_str("(vla-move ln '(0 0 0) '(5 5 0))", &mut env).unwrap();
    assert_eq!(
        eval_str("(vla-get-startpoint ln)", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(5.0), Value::Real(5.0), Value::Real(0.0)])
    );
    eval_str("(vla-getboundingbox ln 'bbmin 'bbmax)", &mut env).unwrap();
    assert_eq!(
        eval_str("(vlax-safearray->list bbmin)", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(5.0), Value::Real(5.0), Value::Real(0.0)])
    );
    assert_eq!(
        eval_str("(vlax-safearray->list bbmax)", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(15.0), Value::Real(5.0), Value::Real(0.0)])
    );
    eval_str("(setq ln2 (vla-copy ln))", &mut env).unwrap();
    eval_str("(setq ln3 (vla-mirror ln '(0 0 0) '(0 10 0)))", &mut env).unwrap();
    assert_eq!(
        eval_str("(vla-get-startpoint ln3)", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(-5.0), Value::Real(5.0), Value::Real(0.0)])
    );
    eval_str("(vla-delete ln2)", &mut env).unwrap();

    // Strict errors on unsupported properties/methods (NOT silent nil!)
    assert!(eval_str("(vla-get-nonexistentprop ln)", &mut env).is_err());
    assert!(eval_str("(vlax-put-property ln 'Length 99.0)", &mut env).is_err());
    assert!(eval_str("(vlax-invoke-method ln 'NonExistentMethod)", &mut env).is_err());
    assert!(eval_str("(vlax-vla-object->ename doc)", &mut env).is_err());

    // Accurate reflection predicates
    assert_eq!(eval_str("(vlax-property-available-p ln 'Layer)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vlax-property-available-p ln 'Layer T)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vlax-property-available-p ln 'Length)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vlax-property-available-p ln 'Length T)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vlax-property-available-p ln 'DoesNotExist)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vlax-method-applicable-p ln 'Move)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vlax-method-applicable-p ln 'DoesNotExist)", &mut env).unwrap(), Value::Nil);

    // Selection set additions: sssetfirst, ssgetfirst, ssnamex
    eval_str("(setq ss (ssget \"X\"))", &mut env).unwrap();
    eval_str("(sssetfirst nil ss)", &mut env).unwrap();
    assert!(!mock.lock().unwrap().pickfirst_selection.is_empty());
    assert_eq!(
        eval_str("(sslength (cadr (ssgetfirst)))", &mut env).unwrap(),
        eval_str("(sslength ss)", &mut env).unwrap()
    );
    assert!(eval_str("(car (ssnamex ss 0))", &mut env).unwrap() == Value::Int(0));

    // Transient graphics: grdraw, grvecs, redraw, grread (headless)
    eval_str("(grdraw '(0 0) '(10 0) 1)", &mut env).unwrap();
    eval_str("(grvecs '(3 (0 0) (5 5) (5 5) (10 0)))", &mut env).unwrap();
    assert_eq!(mock.lock().unwrap().gr_vectors.len(), 3);
    eval_str("(redraw)", &mut env).unwrap();
    assert!(mock.lock().unwrap().gr_vectors.is_empty());
    assert_eq!(eval_str("(grread)", &mut env).unwrap(), Value::Nil);

    // Command handle formatting uses explicit 0x prefix (#17a)
    eval_str("(command \"_.ERASE\" (vlax-vla-object->ename ln) \"\")", &mut env).unwrap();
    let last_cmd = mock.lock().unwrap().executed_commands.last().cloned().unwrap();
    assert!(
        last_cmd.contains(" 0x"),
        "expected 0x-prefixed hex handle token in command: {last_cmd}"
    );

    // Audit checks: (type vla-*) is SUBR, vl-catch-all-apply works with vla-*,
    // :vlax-true/:vlax-false and vlax-safearray-fill work as expected
    for name in [
        "vla-mirror",
        "vla-delete",
        "vla-copy",
        "vla-move",
        "vla-get-modelspace",
        "vla-get-textstring",
        "vla-put-textstring",
        "vlax-3d-point",
        "sssetfirst",
        "ssgetfirst",
        "ssnamex",
        "vl-list*",
        "menucmd",
        "trans",
        "grread",
        "grdraw",
        "grvecs",
        "redraw",
        "vlax-curve-getParamAtPoint",
        "vlax-curve-getDistAtPoint",
    ] {
        assert_eq!(
            eval_str(&format!("(type {name})"), &mut env).unwrap(),
            Value::Sym(lisp_core::Symbol::new("SUBR")),
            "expected (type {name}) to be SUBR"
        );
    }
    assert_eq!(
        eval_str("(vl-catch-all-error-p (vl-catch-all-apply 'vla-get-nonexistent (list pl)))", &mut env).unwrap(),
        Value::T
    );
    eval_str("(vla-put-closed pl :vlax-true)", &mut env).unwrap();
    assert_eq!(eval_str("(= (vla-get-closed pl) :vlax-true)", &mut env).unwrap(), Value::T);
    eval_str("(vla-put-closed pl :vlax-false)", &mut env).unwrap();
    assert_eq!(eval_str("(= (vla-get-closed pl) :vlax-false)", &mut env).unwrap(), Value::T);
    assert_eq!(
        eval_str("(vlax-safearray->list (vlax-safearray-fill (vlax-make-safearray vlax-vbDouble '(0 . 3)) '(0 0 10 0)))", &mut env).unwrap(),
        Value::from_slice(&[Value::Int(0), Value::Int(0), Value::Int(10), Value::Int(0)])
    );
}

#[test]
fn test_issue_16_followup_builtins_strings_sys_activex_dicts() {
    let mock = Arc::new(Mutex::new(MockCadBridge::new()));
    mock.lock().unwrap().mock_getfiled = Some("C:/drawings/demo.dwg".to_string());
    let mut env = create_cad_env(mock.clone());

    // ── Group 1: Strings / lists / text ────────────────────────────────────────
    assert_eq!(eval_str("(vl-string-position (ascii \"a\") \"abracadabra\")", &mut env).unwrap(), Value::Int(0));
    assert_eq!(eval_str("(vl-string-position (ascii \"a\") \"abracadabra\" 1)", &mut env).unwrap(), Value::Int(3));
    assert_eq!(eval_str("(vl-string-position (ascii \"a\") \"abracadabra\" nil T)", &mut env).unwrap(), Value::Int(10));
    // Standard CAD LISP: start-pos is the lower bound even when from-end-p is T
    assert_eq!(eval_str("(vl-string-position (ascii \"a\") \"abracadabra\" 4 T)", &mut env).unwrap(), Value::Int(10));
    assert_eq!(eval_str("(vl-string-position (ascii \"b\") \"abracadabra\" 9 T)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vl-string-position (ascii \"z\") \"abracadabra\")", &mut env).unwrap(), Value::Nil);

    assert_eq!(eval_str("(vl-string-elt \"ABC\" 0)", &mut env).unwrap(), Value::Int(65));
    assert_eq!(eval_str("(vl-string-elt \"ABC\" 2)", &mut env).unwrap(), Value::Int(67));
    assert!(eval_str("(vl-string-elt \"ABC\" 3)", &mut env).is_err());

    assert_eq!(eval_str("(vl-string-mismatch \"vl-fun\" \"vl-var\")", &mut env).unwrap(), Value::Int(3));
    assert_eq!(eval_str("(vl-string-mismatch \"VL-FUN\" \"vl-var\" 0 0 T)", &mut env).unwrap(), Value::Int(3));
    assert_eq!(eval_str("(vl-string-mismatch \"xxabc\" \"yyabz\" 2 2)", &mut env).unwrap(), Value::Int(2));
    assert_eq!(eval_str("(vl-string-mismatch \"same\" \"same\")", &mut env).unwrap(), Value::Int(4));

    assert_eq!(eval_str("(snvalid \"Layer_01\")", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(snvalid \"Bad*Name\")", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(snvalid \"Xref|Layer\")", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(snvalid \"Xref|Layer\" 1)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(snvalid \"|LeadingBar\" 1)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(snvalid \"A|B|C\" 1)", &mut env).unwrap(), Value::Nil);

    assert_eq!(
        eval_str("(acad_strlsort '(\"c\" \"a\" \"b\"))", &mut env).unwrap(),
        Value::from_slice(&[
            Value::Str("a".into()),
            Value::Str("b".into()),
            Value::Str("c".into()),
        ])
    );
    assert_eq!(eval_str("(acad_strlsort nil)", &mut env).unwrap(), Value::Nil);

    eval_str("(setq tb (textbox '((1 . \"HELLO\") (40 . 2.0) (41 . 1.0))))", &mut env).unwrap();
    assert_eq!(
        eval_str("(car tb)", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(0.0), Value::Real(0.0), Value::Real(0.0)])
    );
    let tb_w = match eval_str("(car (cadr tb))", &mut env).unwrap() {
        Value::Real(r) => r,
        other => panic!("expected Real textbox width, got {other}"),
    };
    let tb_h = match eval_str("(cadr (cadr tb))", &mut env).unwrap() {
        Value::Real(r) => r,
        other => panic!("expected Real textbox height, got {other}"),
    };
    assert!(tb_w > 5.0 && tb_w < 10.0, "unexpected textbox width {tb_w}");
    assert!((tb_h - 2.0).abs() < 1e-9);
    // Empty text returns zero-area bounding box
    assert_eq!(
        eval_str("(textbox '((1 . \"\")))", &mut env).unwrap(),
        Value::from_slice(&[
            Value::from_slice(&[Value::Real(0.0), Value::Real(0.0), Value::Real(0.0)]),
            Value::from_slice(&[Value::Real(0.0), Value::Real(0.0), Value::Real(0.0)]),
        ])
    );

    // ── Group 2: Files / system / safety net ───────────────────────────────────
    assert_eq!(eval_str("(terpri)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(textpage)", &mut env).unwrap(), Value::Nil);

    let tmp_dir = std::env::temp_dir().to_string_lossy().replace('\\', "/");
    assert_eq!(
        eval_str(&format!("(vl-file-directory-p \"{tmp_dir}\")"), &mut env).unwrap(),
        Value::T
    );
    assert_eq!(
        eval_str("(vl-file-directory-p \"Z:/nonexistent_dir_xyz_987654\")", &mut env).unwrap(),
        Value::Nil
    );
    let tmp_file = match eval_str("(vl-filename-mktemp \"ocs\" nil \".tmp\")", &mut env).unwrap() {
        Value::Str(s) => s,
        other => panic!("expected temp filename string, got {other}"),
    };
    assert!(tmp_file.ends_with(".tmp"), "expected .tmp suffix, got {tmp_file}");

    assert_eq!(
        eval_str("(getfiled \"Select Drawing\" \"\" \"dwg\" 0)", &mut env).unwrap(),
        Value::Str("C:/drawings/demo.dwg".into())
    );

    assert_eq!(
        eval_str("(vl-registry-write \"HKEY_CURRENT_USER\\\\Software\\\\OpenCADTest\" \"SettingA\" \"hello\")", &mut env).unwrap(),
        Value::Str("hello".into())
    );
    // Forward/backslash equivalence & case-insensitive key/value lookup
    assert_eq!(
        eval_str("(vl-registry-read \"hkey_current_user/software/opencadtest\" \"settinga\")", &mut env).unwrap(),
        Value::Str("hello".into())
    );
    eval_str("(vl-registry-write \"HKEY_CURRENT_USER\\\\Software\\\\OpenCADTest\" \"Count\" 42)", &mut env).unwrap();
    eval_str("(vl-registry-write \"HKEY_CURRENT_USER\\\\Software\\\\OpenCADTest\\\\ChildA\" \"Val\" 1)", &mut env).unwrap();
    eval_str("(vl-registry-write \"HKEY_CURRENT_USER\\\\Software\\\\OpenCADTest\\\\ChildB\")", &mut env).unwrap();
    assert_eq!(
        eval_str("(vl-registry-read \"HKEY_CURRENT_USER\\\\Software\\\\OpenCADTest\" \"Count\")", &mut env).unwrap(),
        Value::Int(42)
    );
    assert_eq!(
        eval_str("(vl-registry-read \"HKEY_CURRENT_USER\\\\Software\\\\OpenCADTest\" \"Missing\")", &mut env).unwrap(),
        Value::Nil
    );
    assert_eq!(
        eval_str("(vl-registry-descendents \"HKEY_CURRENT_USER\\\\Software\\\\OpenCADTest\")", &mut env).unwrap(),
        Value::from_slice(&[Value::Str("ChildA".into()), Value::Str("ChildB".into())])
    );
    assert_eq!(
        eval_str("(vl-registry-descendents \"HKEY_CURRENT_USER\\\\Software\\\\OpenCADTest\" T)", &mut env).unwrap(),
        Value::from_slice(&[Value::Str("Count".into()), Value::Str("SettingA".into())])
    );
    // Deleting parent key with subkeys returns nil; deleting leaf keys and values returns T
    assert_eq!(
        eval_str("(vl-registry-delete \"HKEY_CURRENT_USER\\\\Software\\\\OpenCADTest\")", &mut env).unwrap(),
        Value::Nil
    );
    assert_eq!(
        eval_str("(vl-registry-delete \"HKEY_CURRENT_USER\\\\Software\\\\OpenCADTest\" \"Count\")", &mut env).unwrap(),
        Value::T
    );
    assert_eq!(
        eval_str("(vl-registry-read \"HKEY_CURRENT_USER\\\\Software\\\\OpenCADTest\" \"Count\")", &mut env).unwrap(),
        Value::Nil
    );
    assert_eq!(
        eval_str("(vl-registry-delete \"HKEY_CURRENT_USER\\\\Software\\\\OpenCADTest\\\\ChildA\")", &mut env).unwrap(),
        Value::T
    );
    assert_eq!(
        eval_str("(vl-registry-delete \"HKEY_CURRENT_USER\\\\Software\\\\OpenCADTest\\\\ChildB\")", &mut env).unwrap(),
        Value::T
    );
    assert_eq!(
        eval_str("(vl-registry-delete \"HKEY_CURRENT_USER\\\\Software\\\\OpenCADTest\")", &mut env).unwrap(),
        Value::T
    );
    // Portable JSON save/load round-trip
    let tmp_reg = std::env::temp_dir().join(format!("ocs_reg_test_{}.json", std::process::id()));
    {
        let mut store = lisp_cad::registry::RegistryStore::default();
        store.write("HKEY_CURRENT_USER\\Software\\Portable", Some("Theme"), Some(lisp_cad::DxfValue::Str("dark".into()))).unwrap();
        store.save_to_file(&tmp_reg).unwrap();
        let loaded = lisp_cad::registry::RegistryStore::load_from_file(&tmp_reg);
        assert_eq!(
            loaded.read("HKEY_CURRENT_USER/Software/Portable", Some("theme")),
            Some(lisp_cad::DxfValue::Str("dark".into()))
        );
    }
    let _ = std::fs::remove_file(&tmp_reg);

    assert_eq!(
        eval_str("(acet-ui-message \"Hello\" \"Title\" 0)", &mut env).unwrap(),
        Value::Int(1)
    );
    assert_eq!(eval_str("(acet-sys-shift-down)", &mut env).unwrap(), Value::Nil);

    // ── Group 3: ActiveX helpers ───────────────────────────────────────────────
    eval_str("(setq ms (vla-get-modelspace (vla-get-activedocument (vlax-get-acad-object))))", &mut env).unwrap();
    eval_str("(setq ln (vla-addline ms '(0 0 0) '(10 0 0)))", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-erased-p ln)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vlax-object-released-p ln)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vlax-write-enabled-p ln)", &mut env).unwrap(), Value::T);

    // Locking the entity's layer makes vlax-write-enabled-p return nil
    eval_str("(setq lyr0 (vla-item (vla-get-layers (vla-get-activedocument (vlax-get-acad-object))) \"0\"))", &mut env).unwrap();
    eval_str("(vla-put-lock lyr0 :vlax-true)", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-write-enabled-p ln)", &mut env).unwrap(), Value::Nil);
    eval_str("(vla-put-lock lyr0 :vlax-false)", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-write-enabled-p ln)", &mut env).unwrap(), Value::T);

    // Release & erase tracking
    eval_str("(setq ln_rel (vla-copy ln))", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-release-object ln_rel)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vlax-object-released-p ln_rel)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vlax-write-enabled-p ln_rel)", &mut env).unwrap(), Value::Nil);
    eval_str("(vla-delete ln)", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-erased-p ln)", &mut env).unwrap(), Value::T);

    // Variant type & tmatrix
    assert_eq!(eval_str("(vlax-variant-type (vlax-make-variant 42))", &mut env).unwrap(), Value::Int(3));
    assert_eq!(eval_str("(vlax-variant-type (vlax-make-variant 3.5))", &mut env).unwrap(), Value::Int(5));
    assert_eq!(eval_str("(vlax-variant-type (vlax-make-variant \"hi\"))", &mut env).unwrap(), Value::Int(8));
    assert_eq!(eval_str("(vlax-variant-type ms)", &mut env).unwrap(), Value::Int(9));
    assert_eq!(eval_str("(vlax-variant-type :vlax-true)", &mut env).unwrap(), Value::Int(11));
    eval_str("(setq tm (vlax-tmatrix '((1 0 0 5) (0 1 0 6) (0 0 1 0) (0 0 0 1))))", &mut env).unwrap();
    assert_eq!(
        eval_str("(= (vlax-variant-type tm) (+ vlax-vbArray vlax-vbDouble))", &mut env).unwrap(),
        Value::T
    );
    assert_eq!(
        eval_str("(nth 3 (car (vlax-safearray->list (vlax-variant-value tm))))", &mut env).unwrap(),
        Value::Real(5.0)
    );
    assert_eq!(eval_str("vlax-vbArray", &mut env).unwrap(), Value::Int(8192));
    assert_eq!(eval_str("(= (vlax-variant-type '(1.0 2.0)) (+ vlax-vbArray vlax-vbDouble))", &mut env).unwrap(), Value::T);
    // vla-transformby with vlax-tmatrix translates entity in place
    eval_str("(setq ln_xf (vla-addline ms '(0 0 0) '(10 0 0)))", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-method-applicable-p ln_xf 'TransformBy)", &mut env).unwrap(), Value::T);
    eval_str("(vla-transformby ln_xf tm)", &mut env).unwrap();
    assert_eq!(
        eval_str("(vla-get-startpoint ln_xf)", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(5.0), Value::Real(6.0), Value::Real(0.0)])
    );
    assert_eq!(
        eval_str("(vla-get-endpoint ln_xf)", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(15.0), Value::Real(6.0), Value::Real(0.0)])
    );
    eval_str("(vla-delete ln_xf)", &mut env).unwrap();

    // ── Group 4: Symbol-table objects & Dictionaries ───────────────────────────
    eval_str("(setq l0obj (tblobjname \"LAYER\" \"0\"))", &mut env).unwrap();
    assert!(matches!(eval_str("l0obj", &mut env).unwrap(), Value::Ename(_)));
    assert_eq!(eval_str("(tblobjname \"LAYER\" \"NO_SUCH_LAYER\")", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(cdr (assoc 2 (entget l0obj)))", &mut env).unwrap(), Value::Str("0".into()));
    assert_eq!(eval_str("(cdr (assoc -1 (entget l0obj)))", &mut env).unwrap(), eval_str("l0obj", &mut env).unwrap());

    eval_str("(setq root (namedobjdict))", &mut env).unwrap();
    assert_eq!(eval_str("(cdr (assoc 0 (entget root)))", &mut env).unwrap(), Value::Str("DICTIONARY".into()));

    eval_str("(setq sub (entmakex '((0 . \"DICTIONARY\") (100 . \"AcDbDictionary\"))))", &mut env).unwrap();
    eval_str("(dictadd root \"MY_APP_DICT\" sub)", &mut env).unwrap();
    assert_eq!(
        eval_str("(cdr (assoc 0 (dictsearch root \"my_app_dict\")))", &mut env).unwrap(),
        Value::Str("DICTIONARY".into())
    );

    eval_str("(setq xr1 (entmakex '((0 . \"XRECORD\") (100 . \"AcDbXrecord\") (1 . \"Alpha\") (40 . 1.25))))", &mut env).unwrap();
    eval_str("(setq xr2 (entmakex '((0 . \"XRECORD\") (100 . \"AcDbXrecord\") (1 . \"Beta\") (40 . 2.5))))", &mut env).unwrap();
    eval_str("(dictadd sub \"FIRST\" xr1)", &mut env).unwrap();
    eval_str("(dictadd sub \"SECOND\" xr2)", &mut env).unwrap();
    // Standard CAD LISP: dictadd refuses duplicate keys and returns nil
    assert_eq!(eval_str("(dictadd sub \"first\" xr2)", &mut env).unwrap(), Value::Nil);

    assert_eq!(
        eval_str("(cdr (assoc 1 (dictsearch sub \"FIRST\")))", &mut env).unwrap(),
        Value::Str("Alpha".into())
    );
    // entmod on XRECORD updates stored data
    eval_str("(setq xdata (dictsearch sub \"FIRST\"))", &mut env).unwrap();
    eval_str("(entmod (subst '(1 . \"AlphaUpdated\") (assoc 1 xdata) xdata))", &mut env).unwrap();
    assert_eq!(
        eval_str("(cdr (assoc 1 (dictsearch sub \"FIRST\")))", &mut env).unwrap(),
        Value::Str("AlphaUpdated".into())
    );

    // dictnext iteration with rewind and dictsearch setnext=T
    assert_eq!(
        eval_str("(cdr (assoc 1 (dictnext sub T)))", &mut env).unwrap(),
        Value::Str("AlphaUpdated".into())
    );
    assert_eq!(
        eval_str("(cdr (assoc 1 (dictnext sub)))", &mut env).unwrap(),
        Value::Str("Beta".into())
    );
    assert_eq!(eval_str("(dictnext sub)", &mut env).unwrap(), Value::Nil);

    // dictsearch with setnext=T advances dictnext cursor to the following entry
    assert_eq!(
        eval_str("(cdr (assoc 1 (dictsearch sub \"FIRST\" T)))", &mut env).unwrap(),
        Value::Str("AlphaUpdated".into())
    );
    assert_eq!(
        eval_str("(cdr (assoc 1 (dictnext sub)))", &mut env).unwrap(),
        Value::Str("Beta".into())
    );

    // ── Companion Builtins: dictrename/dictremove, vl-symbol-*, vl-mkdir, cvunit, osnap, gr*, vlax-read-enabled-p ──
    assert_eq!(
        eval_str("(dictrename sub \"FIRST\" \"PRIMARY\")", &mut env).unwrap(),
        Value::Str("PRIMARY".into())
    );
    assert_eq!(eval_str("(dictsearch sub \"FIRST\")", &mut env).unwrap(), Value::Nil);
    assert_eq!(
        eval_str("(cdr (assoc 1 (dictsearch sub \"PRIMARY\")))", &mut env).unwrap(),
        Value::Str("AlphaUpdated".into())
    );
    // Refuses collision with existing key
    assert_eq!(eval_str("(dictrename sub \"PRIMARY\" \"SECOND\")", &mut env).unwrap(), Value::Nil);
    // dictremove returns removed ename and removes entry
    assert_eq!(
        eval_str("(dictremove sub \"PRIMARY\")", &mut env).unwrap(),
        eval_str("xr1", &mut env).unwrap()
    );
    assert_eq!(eval_str("(dictsearch sub \"PRIMARY\")", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(dictremove sub \"PRIMARY\")", &mut env).unwrap(), Value::Nil);

    // vl-symbolp / vl-symbol-value
    eval_str("(setq _my_sym_val 99)", &mut env).unwrap();
    assert_eq!(eval_str("(vl-symbolp '_my_sym_val)", &mut env).unwrap(), Value::T);
    // nil is the empty list in the reference, not a symbol.
    assert_eq!(eval_str("(vl-symbolp nil)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vl-symbolp T)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vl-symbolp 99)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vl-symbol-value '_my_sym_val)", &mut env).unwrap(), Value::Int(99));
    assert_eq!(eval_str("(vl-symbol-value '_unbound_sym_xyz)", &mut env).unwrap(), Value::Nil);

    // vl-mkdir
    let mk_dir = std::env::temp_dir().join(format!("ocs_vl_mkdir_test_{}", std::process::id()));
    let _ = std::fs::remove_dir(&mk_dir);
    let mk_str = mk_dir.to_string_lossy().replace('\\', "/");
    assert_eq!(eval_str(&format!("(vl-mkdir \"{mk_str}\")"), &mut env).unwrap(), Value::T);
    assert_eq!(eval_str(&format!("(vl-file-directory-p \"{mk_str}\")"), &mut env).unwrap(), Value::T);
    // A folder that is already there counts as made, as in the reference.
    assert_eq!(eval_str(&format!("(vl-mkdir \"{mk_str}\")"), &mut env).unwrap(), Value::T);
    let _ = std::fs::remove_dir(&mk_dir);

    // textscr / graphscr / grclear / grtext
    assert_eq!(eval_str("(textscr)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(graphscr)", &mut env).unwrap(), Value::Nil);
    eval_str("(grdraw '(0 0) '(1 1) 1)", &mut env).unwrap();
    assert_eq!(mock.lock().unwrap().gr_vectors.len(), 1);
    assert_eq!(eval_str("(grclear)", &mut env).unwrap(), Value::Nil);
    assert!(mock.lock().unwrap().gr_vectors.is_empty());
    assert_eq!(eval_str("(grtext -1 \"Status Ready\")", &mut env).unwrap(), Value::Str("Status Ready".into()));
    assert_eq!(eval_str("(grtext)", &mut env).unwrap(), Value::Nil);

    // cvunit (length, point list, angle, temperature, incompatible)
    match eval_str("(cvunit 1.0 \"inch\" \"mm\")", &mut env).unwrap() {
        Value::Real(r) => assert!((r - 25.4).abs() < 1e-9),
        other => panic!("expected Real, got {other}"),
    }
    match eval_str("(cvunit 180.0 \"degrees\" \"radians\")", &mut env).unwrap() {
        Value::Real(r) => assert!((r - std::f64::consts::PI).abs() < 1e-9),
        other => panic!("expected Real, got {other}"),
    }
    match eval_str("(cvunit 100.0 \"celsius\" \"fahrenheit\")", &mut env).unwrap() {
        Value::Real(r) => assert!((r - 212.0).abs() < 1e-9),
        other => panic!("expected Real, got {other}"),
    }
    assert_eq!(
        eval_str("(cvunit '(1.0 2.0) \"feet\" \"inches\")", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(12.0), Value::Real(24.0)])
    );
    assert_eq!(eval_str("(cvunit 1.0 \"inch\" \"kilogram\")", &mut env).unwrap(), Value::Nil);

    // vlax-read-enabled-p
    eval_str("(setq ln_ro (vla-addline ms '(0 0 0) '(20 0 0)))", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-read-enabled-p ln_ro)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vlax-read-enabled-p ms)", &mut env).unwrap(), Value::T);
    eval_str("(vlax-release-object ln_ro)", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-read-enabled-p ln_ro)", &mut env).unwrap(), Value::Nil);

    // osnap (END, MID, CEN, QUA, PER, NOD, INS)
    eval_str("(entmake '((0 . \"CIRCLE\") (10 100.0 0.0 0.0) (40 . 10.0)))", &mut env).unwrap();
    eval_str("(entmake '((0 . \"POINT\") (10 50.0 50.0 0.0)))", &mut env).unwrap();
    eval_str("(entmake '((0 . \"TEXT\") (1 . \"T\") (10 -20.0 -30.0 0.0) (40 . 2.0)))", &mut env).unwrap();
    assert_eq!(
        eval_str("(osnap '(19.0 1.0 0.0) \"END\")", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(20.0), Value::Real(0.0), Value::Real(0.0)])
    );
    assert_eq!(
        eval_str("(osnap '(9.5 1.0 0.0) \"MID\")", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(10.0), Value::Real(0.0), Value::Real(0.0)])
    );
    assert_eq!(
        eval_str("(osnap '(101.0 1.0 0.0) \"CEN\")", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(100.0), Value::Real(0.0), Value::Real(0.0)])
    );
    assert_eq!(
        eval_str("(osnap '(111.0 0.5 0.0) \"QUA\")", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(110.0), Value::Real(0.0), Value::Real(0.0)])
    );
    assert_eq!(
        eval_str("(osnap '(51.0 49.0 0.0) \"NOD\")", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(50.0), Value::Real(50.0), Value::Real(0.0)])
    );
    assert_eq!(
        eval_str("(osnap '(-19.0 -31.0 0.0) \"INS\")", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(-20.0), Value::Real(-30.0), Value::Real(0.0)])
    );
    assert_eq!(
        eval_str("(osnap '(7.0 5.0 0.0) \"PER\")", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(7.0), Value::Real(0.0), Value::Real(0.0)])
    );

    // ── Veteran CAD LISP Edge Cases ────────────────────────────────────────────
    // 1. vlax-curve out-of-range returns nil (canonical stationing while-loop terminates!)
    eval_str("(setq _cln (entmakex '((0 . \"LINE\") (10 0.0 0.0 0.0) (11 10.0 0.0 0.0))))", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-curve-getPointAtDist _cln -1.0)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vlax-curve-getPointAtDist _cln 11.0)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vlax-curve-getParamAtDist _cln 11.0)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vlax-curve-getPointAtParam _cln 11.0)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vlax-curve-getDistAtParam _cln -0.5)", &mut env).unwrap(), Value::Nil);
    // A line's derivatives exist at any parameter (the reference gives them past the end).
    assert_eq!(eval_str("(vlax-curve-getFirstDeriv _cln 15.0)", &mut env).unwrap(), Value::from_slice(&[Value::Real(10.0), Value::Real(0.0), Value::Real(0.0)]));
    assert_eq!(eval_str("(vlax-curve-getSecondDeriv _cln 15.0)", &mut env).unwrap(), Value::from_slice(&[Value::Real(0.0), Value::Real(0.0), Value::Real(0.0)]));
    assert_eq!(
        eval_str("(progn (setq _d 0.0 _cnt 0) (while (vlax-curve-getPointAtDist _cln _d) (setq _cnt (1+ _cnt) _d (+ _d 5.0))) _cnt)", &mut env).unwrap(),
        Value::Int(3) // d = 0.0, 5.0, 10.0
    );

    // 2. vlax-curve-getClosestPointTo with extend=T projects onto infinite line
    assert_eq!(
        eval_str("(vlax-curve-getClosestPointTo _cln '(15.0 4.0 0.0))", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(10.0), Value::Real(0.0), Value::Real(0.0)])
    );
    assert_eq!(
        eval_str("(vlax-curve-getClosestPointTo _cln '(15.0 4.0 0.0) T)", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(15.0), Value::Real(0.0), Value::Real(0.0)])
    );

    // 3. ssnamex returns standard 3-element descriptor (method ename gsmarker)
    eval_str("(setq _ssx (ssadd _cln))", &mut env).unwrap();
    assert_eq!(eval_str("(length (ssnamex _ssx 0))", &mut env).unwrap(), Value::Int(3));
    assert_eq!(eval_str("(caddr (ssnamex _ssx 0))", &mut env).unwrap(), Value::Int(0));

    // 4. vl-list-length returns nil on dotted/improper lists (not an error)
    assert_eq!(eval_str("(vl-list-length '(1 . 2))", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vl-list-length '(1 2 . 3))", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vl-list-length nil)", &mut env).unwrap(), Value::Int(0));

    // 5. vl-string-search & vl-string-subst UTF-8 char safety (CAD symbols Ø, °, ±) + nil start-pos
    assert_eq!(eval_str("(vl-string-search \"10\" \"Ø10°\" 1)", &mut env).unwrap(), Value::Int(1));
    assert_eq!(eval_str("(vl-string-search \"°\" \"Ø10°\" nil)", &mut env).unwrap(), Value::Int(3));
    assert_eq!(eval_str("(vl-string-subst \"20\" \"10\" \"Ø10°\" 1)", &mut env).unwrap(), Value::Str("Ø20°".into()));

    // 6. Single-argument comparison operators return T
    assert_eq!(eval_str("(< 5)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(<= \"a\")", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(> 3.14)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(>= 0)", &mut env).unwrap(), Value::T);

    // 7. vl-file-copy refuses overwrite without append, appends when append=T
    let tmp_base = std::env::temp_dir();
    let f_src = tmp_base.join(format!("ocs_copy_src_{}.txt", std::process::id()));
    let f_dst = tmp_base.join(format!("ocs_copy_dst_{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&f_src);
    let _ = std::fs::remove_file(&f_dst);
    std::fs::write(&f_src, "ABC").unwrap();
    let s_src = f_src.to_string_lossy().replace('\\', "/");
    let s_dst = f_dst.to_string_lossy().replace('\\', "/");
    assert_eq!(eval_str(&format!("(vl-file-copy \"{s_src}\" \"{s_dst}\")"), &mut env).unwrap(), Value::Int(3));
    assert_eq!(eval_str(&format!("(vl-file-copy \"{s_src}\" \"{s_dst}\")"), &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str(&format!("(vl-file-copy \"{s_src}\" \"{s_dst}\" T)"), &mut env).unwrap(), Value::Int(3));
    assert_eq!(std::fs::read_to_string(&f_dst).unwrap(), "ABCABC");
    let _ = std::fs::remove_file(&f_src);
    let _ = std::fs::remove_file(&f_dst);

    // 8. osnap INT finds line-line intersection
    eval_str("(entmake '((0 . \"LINE\") (10 5.0 -5.0 0.0) (11 5.0 5.0 0.0)))", &mut env).unwrap();
    assert_eq!(
        eval_str("(osnap '(5.2 0.2 0.0) \"INT\")", &mut env).unwrap(),
        Value::from_slice(&[Value::Real(5.0), Value::Real(0.0), Value::Real(0.0)])
    );
}
