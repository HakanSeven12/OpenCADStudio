//! Values setvar refuses, as the reference refuses them: the wrong type for the variable, a number
//! outside the variable's range, a read-only variable. Checked against the reference variable by
//! variable; a variable with no rule here takes any value of its type.

use lisp_cad::bridge::DxfValue;

/// Variables a script can read but not set.
const READ_ONLY: &[&str] = &[
    "TDCREATE", "TDUPDATE", "TDINDWG", "TDUCREATE", "TDUUPDATE", "DWGNAME", "DWGPREFIX", "DWGTITLED",
    "ACADVER", "MILLISECS", "DATE", "CDATE", "CMDACTIVE", "WORLDUCS", "PLATFORM", "LOGINNAME",
    "TEMPPREFIX", "EXTMIN", "EXTMAX",
];

/// Integer variables and the values they take.
const INT_RANGES: &[(&str, i64, i64)] = &[
    ("OSMODE", 0, 32767),
    ("LUPREC", 0, 8),
    ("AUPREC", 0, 8),
    ("DIMDEC", 0, 8),
    ("LUNITS", 1, 5),
    ("AUNITS", 0, 4),
    ("DIMZIN", 0, 15),
    ("ORTHOMODE", 0, 1),
    ("CMDECHO", 0, 1),
    ("CHAMMODE", 0, 1),
    ("TRIMMODE", 0, 1),
    ("POLYSIDES", 3, 1024),
    ("FILEDIA", 0, 1),
    ("ANGDIR", 0, 1),
    ("MIRRTEXT", 0, 1),
    ("NOMUTT", 0, 1),
    ("PICKBOX", 0, 50),
    ("APERTURE", 1, 50),
    ("USERI1", -32768, 32767),
    ("USERI2", -32768, 32767),
    ("USERI3", -32768, 32767),
    ("USERI4", -32768, 32767),
    ("USERI5", -32768, 32767),
];

/// Real variables that refuse zero, and those that refuse anything below zero.
const NOT_ZERO: &[&str] = &["TEXTSIZE", "HPSCALE", "OFFSETDIST"];
const POSITIVE: &[&str] = &["LTSCALE", "CIRCLERAD", "DONUTOD"];
const NOT_NEGATIVE: &[&str] = &[
    "DIMSCALE", "DIMASZ", "PLINEWID", "FILLETRAD", "CHAMFERA", "CHAMFERB", "CHAMFERC", "CHAMFERD",
    "DONUTID",
];

/// Whether `val` is refused for `key`, whose value is now `current` (None = not known here).
pub(super) fn refused(key: &str, current: Option<&DxfValue>, val: &DxfValue) -> bool {
    if READ_ONLY.contains(&key) {
        return true;
    }
    let number = match val {
        DxfValue::Int(n) => Some(*n as f64),
        DxfValue::Real(r) => Some(*r),
        _ => None,
    };
    let wrong_type = match current {
        Some(DxfValue::Int(_)) => !matches!(number, Some(n) if n.fract() == 0.0),
        Some(DxfValue::Real(_)) => number.is_none(),
        Some(DxfValue::Str(_)) => !matches!(val, DxfValue::Str(_)),
        Some(DxfValue::Point(_)) => !matches!(val, DxfValue::Point(_)),
        _ => false,
    };
    if wrong_type {
        return true;
    }
    if let Some(n) = number {
        if let Some((_, lo, hi)) = INT_RANGES.iter().find(|(k, _, _)| *k == key) {
            return n < *lo as f64 || n > *hi as f64;
        }
        if NOT_ZERO.contains(&key) && n == 0.0 {
            return true;
        }
        if POSITIVE.contains(&key) && n <= 0.0 {
            return true;
        }
        if NOT_NEGATIVE.contains(&key) && n < 0.0 {
            return true;
        }
    }
    if key == "SNAPUNIT" {
        if let DxfValue::Point(p) = val {
            return p[0] <= 0.0 || p[1] <= 0.0;
        }
    }
    false
}

/// The table a name variable points into, for variables that must name an existing entry.
pub(super) fn named_table(key: &str, val: &DxfValue) -> Option<(&'static str, String)> {
    let DxfValue::Str(name) = val else { return None };
    let table = match key {
        "CLAYER" => "LAYER",
        "CELTYPE" if !name.eq_ignore_ascii_case("BYLAYER") && !name.eq_ignore_ascii_case("BYBLOCK") => "LTYPE",
        "TEXTSTYLE" => "STYLE",
        "DIMSTYLE" => "DIMSTYLE",
        _ => return None,
    };
    Some((table, name.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use DxfValue::{Int, Point, Real, Str};

    #[test]
    fn dimstyle_must_name_an_existing_style() {
        assert_eq!(named_table("DIMSTYLE", &Str("WD-M".into())), Some(("DIMSTYLE", "WD-M".to_owned())));
    }

    /// setvar in a drawing: the refusal is an error a script can catch, and the value stays.
    #[test]
    fn setvar_refuses_with_the_reference_message() {
        let mut host = crate::context::DebugHost::new(None);
        let ok = super::super::eval_lisp_expr(r#"
          (defun try (n v / r)
            (setq r (vl-catch-all-apply 'setvar (list n v)))
            (if (vl-catch-all-error-p r) (vl-catch-all-error-message r) (vl-prin1-to-string r)))
          (setvar "OSMODE" 3)
          (princ (strcat "
A=" (try "OSMODE" 32768)))
          (princ (strcat "
B=" (itoa (getvar "OSMODE"))))
          (princ (strcat "
C=" (try "CLAYER" "nolayer")))
          (princ (strcat "
D=" (try "CLAYER" "0")))
          (princ (strcat "
E=" (try "CECOLOR" 1)))
          (princ (strcat "
F=" (try "LIMMAX" '(1 2 3))))
          (princ (strcat "
G=" (try "USERI1" 2.0)))
        "#, &mut host);
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(ok, "{out}");
        for want in [
            "A=variable setting rejected: \"OSMODE\" 32768",
            "B=3",
            "C=variable setting rejected: \"CLAYER\" \"nolayer\"",
            "D=\"0\"",
            "E=variable setting rejected: \"CECOLOR\" 1",
            "F=variable setting rejected: \"LIMMAX\" (1 2 3)",
            "G=2.0",
        ] {
            assert!(out.contains(want), "missing {want}: {out}");
        }
    }

    #[test]
    fn refuses_what_the_reference_refuses() {
        let int = Some(&Int(0));
        let real = Some(&Real(1.0));
        let text = Some(&Str(String::new()));
        let point = Some(&Point([0.0; 3]));
        for (key, current, val) in [
            ("OSMODE", int, Int(32768)),
            ("OSMODE", int, Int(-1)),
            ("OSMODE", int, Real(3.5)),
            ("OSMODE", int, Str("3".into())),
            ("LUNITS", int, Int(0)),
            ("USERI1", int, Int(40000)),
            ("TEXTSIZE", real, Real(0.0)),
            ("TEXTSIZE", real, Str("2.5".into())),
            ("LTSCALE", real, Real(-1.0)),
            ("DIMSCALE", real, Real(-1.0)),
            ("CECOLOR", text, Int(1)),
            ("USERS1", text, Int(2)),
            ("INSBASE", point, Int(1)),
            ("SNAPUNIT", point, Point([0.0, 0.0, 0.0])),
            ("TDCREATE", real, Real(1.0)),
            ("DATE", real, Real(2460000.0)),
            ("CDATE", real, Real(20260101.0)),
            ("CMDACTIVE", int, Int(1)),
            ("WORLDUCS", int, Int(0)),
            ("PLATFORM", text, Str("Linux".into())),
            ("LOGINNAME", text, Str("nobody".into())),
            ("TEMPPREFIX", text, Str("/tmp".into())),
            ("EXTMIN", point, Point([0.0, 0.0, 0.0])),
            ("EXTMAX", point, Point([1.0, 1.0, 0.0])),
        ] {
            assert!(refused(key, current, &val), "{key} {val:?}");
        }
        for (key, current, val) in [
            ("OSMODE", int, Int(16384)),
            ("OSMODE", int, Real(3.0)),
            ("TEXTSIZE", real, Int(2)),
            ("TEXTSIZE", real, Real(-1.0)),
            ("DIMSCALE", real, Real(0.0)),
            ("ATTDIA", int, Int(2)),
            ("PDMODE", int, Int(100)),
            ("OFFSETDIST", real, Real(-1.0)),
            ("SNAPUNIT", point, Point([1.0, 1.0, 0.0])),
            ("NEWVAR", None, Int(5)),
        ] {
            assert!(!refused(key, current, &val), "{key} {val:?}");
        }
    }
}
