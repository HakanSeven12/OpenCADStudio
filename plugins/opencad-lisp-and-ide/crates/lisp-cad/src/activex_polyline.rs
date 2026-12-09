//! Lightweight polyline methods and properties behind the `vla-` functions:
//! `GetBulge` / `SetBulge`, `GetWidth` / `SetWidth` per vertex and `ConstantWidth`.
//!
//! They work on the `entget` list: a vertex is its group 10 with the 40 / 41 / 42 / 91
//! after it, and group 43 is the one width of every segment.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use lisp_core::{Env, LispError, Symbol, Value};

use crate::activex::{dxf_f64, val_to_f64};
use crate::bridge::{CadBridge, DxfValue};

pub(crate) const DXF_NAME: &str = "LWPOLYLINE";

const METHODS: [&str; 4] = ["GETBULGE", "SETBULGE", "GETWIDTH", "SETWIDTH"];

type Records = Vec<(i16, DxfValue)>;

/// The groups of each vertex.
fn vertices(records: &[(i16, DxfValue)]) -> Vec<Range<usize>> {
    let starts: Vec<usize> = records
        .iter()
        .enumerate()
        .filter(|(_, (c, _))| *c == 10)
        .map(|(i, _)| i)
        .collect();
    starts
        .iter()
        .map(|&start| {
            let end = records[start + 1..]
                .iter()
                .position(|(c, _)| !matches!(c, 40 | 41 | 42 | 91))
                .map_or(records.len(), |n| start + 1 + n);
            start..end
        })
        .collect()
}

fn vertex(records: &[(i16, DxfValue)], index: &Value) -> Result<Range<usize>, LispError> {
    let n = val_to_f64(index)?;
    let all = vertices(records);
    if n.fract() != 0.0 || n < 0.0 || n as usize >= all.len() {
        return Err(LispError::Cad(format!("Invalid vertex index {index}")));
    }
    Ok(all[n as usize].clone())
}

fn group(records: &[(i16, DxfValue)], span: &Range<usize>, code: i16) -> f64 {
    dxf_f64(&records[span.clone()], code).unwrap_or(0.0)
}

/// Sets `code` inside the vertex, adding it after the vertex point when it is not there.
fn set_group(records: &mut Records, span: &mut Range<usize>, code: i16, value: f64) {
    match records[span.clone()].iter().position(|(c, _)| *c == code) {
        Some(i) => records[span.start + i].1 = DxfValue::Real(value),
        None => {
            records.insert(span.start + 1, (code, DxfValue::Real(value)));
            span.end += 1;
        }
    }
}

/// The width every segment has; `None` when they differ.
fn constant_width(records: &[(i16, DxfValue)]) -> Option<f64> {
    if let Some(w) = dxf_f64(records, 43) {
        return Some(w);
    }
    let mut all = vertices(records)
        .into_iter()
        .flat_map(|span| [group(records, &span, 40), group(records, &span, 41)]);
    let first = all.next().unwrap_or(0.0);
    all.all(|w| w == first).then_some(first)
}

/// Writes the vertex widths out and drops group 43, so the vertices keep their own.
fn spread_constant_width(records: &mut Records) {
    let Some(i) = records.iter().position(|(c, _)| *c == 43) else {
        return;
    };
    let w = dxf_f64(records, 43).unwrap_or(0.0);
    records.remove(i);
    for mut span in vertices(records).into_iter().rev() {
        set_group(records, &mut span, 41, w);
        set_group(records, &mut span, 40, w);
    }
}

fn out_symbol(val: &Value, what: &'static str) -> Result<Symbol, LispError> {
    match val {
        Value::Sym(s) => Ok(s.clone()),
        Value::Str(s) => Ok(Symbol::new(s)),
        other => Err(LispError::TypeError {
            expected: what,
            actual: other.to_string(),
        }),
    }
}

fn count(args: &[Value], n: usize, expected: &'static str) -> Result<(), LispError> {
    if args.len() == n {
        Ok(())
    } else {
        Err(LispError::WrongArgCount {
            expected,
            actual: args.len(),
        })
    }
}

pub(crate) fn has_method(method: &str) -> bool {
    METHODS.contains(&method)
}

pub(crate) fn has_property(prop: &str) -> bool {
    prop == "CONSTANTWIDTH"
}

/// `None`: not a method of its own.
pub(crate) fn invoke(
    br: &mut dyn CadBridge,
    records: &[(i16, DxfValue)],
    method: &str,
    args: &[Value],
    env_rc: &mut Rc<RefCell<Env>>,
) -> Option<Result<Value, LispError>> {
    if !has_method(method) {
        return None;
    }
    let mut records = records.to_vec();
    let mut run = || -> Result<Value, LispError> {
        match method {
            "GETBULGE" => {
                count(args, 1, "1 (index)")?;
                let span = vertex(&records, &args[0])?;
                Ok(Value::Real(group(&records, &span, 42)))
            }
            "GETWIDTH" => {
                let span = vertex(&records, args.first().unwrap_or(&Value::Nil))?;
                let (start, end) = (group(&records, &span, 40), group(&records, &span, 41));
                let (start, end) =
                    match constant_width(&records).filter(|_| dxf_f64(&records, 43).is_some()) {
                        Some(w) => (w, w),
                        None => (start, end),
                    };
                match args.len() {
                    1 => Ok(Value::from_slice(&[Value::Real(start), Value::Real(end)])),
                    3 => {
                        let start_sym =
                            out_symbol(&args[1], "output variable symbol for the start width")?;
                        let end_sym =
                            out_symbol(&args[2], "output variable symbol for the end width")?;
                        Env::setq(env_rc, start_sym, Value::Real(start));
                        Env::setq(env_rc, end_sym, Value::Real(end));
                        Ok(Value::Nil)
                    }
                    n => Err(LispError::WrongArgCount {
                        expected: "3 (index 'start-width 'end-width)",
                        actual: n,
                    }),
                }
            }
            "SETBULGE" => {
                count(args, 2, "2 (index bulge)")?;
                let mut span = vertex(&records, &args[0])?;
                let bulge = val_to_f64(&args[1])?;
                set_group(&mut records, &mut span, 42, bulge);
                br.ent_mod(&records)
                    .map(|_| Value::Nil)
                    .map_err(LispError::Cad)
            }
            _ => {
                count(args, 3, "3 (index start-width end-width)")?;
                vertex(&records, &args[0])?;
                let (start, end) = (val_to_f64(&args[1])?, val_to_f64(&args[2])?);
                if start < 0.0 || end < 0.0 {
                    return Err(LispError::Cad("Invalid input: a width below zero".into()));
                }
                spread_constant_width(&mut records);
                let mut span = vertex(&records, &args[0])?;
                set_group(&mut records, &mut span, 41, end);
                set_group(&mut records, &mut span, 40, start);
                br.ent_mod(&records)
                    .map(|_| Value::Nil)
                    .map_err(LispError::Cad)
            }
        }
    };
    Some(run())
}

/// `None`: not a property of its own.
pub(crate) fn get_property(
    records: &[(i16, DxfValue)],
    prop: &str,
) -> Option<Result<Value, LispError>> {
    has_property(prop).then(|| {
        constant_width(records).map(Value::Real).ok_or_else(|| {
            LispError::Cad("Invalid input: the segments have different widths".into())
        })
    })
}

/// `None`: not a property of its own.
pub(crate) fn put_property(
    br: &mut dyn CadBridge,
    records: &[(i16, DxfValue)],
    prop: &str,
    val: &Value,
) -> Option<Result<Value, LispError>> {
    if !has_property(prop) {
        return None;
    }
    let mut records = records.to_vec();
    let mut run = || -> Result<Value, LispError> {
        let w = val_to_f64(val)?;
        if w < 0.0 {
            return Err(LispError::Cad("Invalid input: a width below zero".into()));
        }
        for mut span in vertices(&records).into_iter().rev() {
            set_group(&mut records, &mut span, 41, w);
            set_group(&mut records, &mut span, 40, w);
        }
        match records.iter().position(|(c, _)| *c == 43) {
            Some(i) => records[i].1 = DxfValue::Real(w),
            None => {
                let at = records
                    .iter()
                    .position(|(c, _)| *c == 10)
                    .unwrap_or(records.len());
                records.insert(at, (43, DxfValue::Real(w)));
            }
        }
        br.ent_mod(&records)
            .map(|_| Value::Nil)
            .map_err(LispError::Cad)
    };
    Some(run())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pl(groups: &[(i16, f64)]) -> Records {
        let mut r: Records = vec![(0, DxfValue::Str(DXF_NAME.into()))];
        let mut x = 0.0;
        for (code, v) in groups {
            if *code == 10 {
                x += 1.0;
                r.push((10, DxfValue::Point([x, 0.0, 0.0])));
            } else {
                r.push((*code, DxfValue::Real(*v)));
            }
        }
        r.push((210, DxfValue::Point([0.0, 0.0, 1.0])));
        r
    }

    #[test]
    fn finds_the_groups_of_each_vertex() {
        let r = pl(&[
            (10, 0.0),
            (40, 0.2),
            (42, 1.0),
            (10, 0.0),
            (10, 0.0),
            (41, 0.5),
        ]);
        let v = vertices(&r);
        assert_eq!(v.len(), 3);
        assert_eq!(group(&r, &v[0], 42), 1.0);
        assert_eq!(group(&r, &v[1], 42), 0.0);
        assert_eq!(group(&r, &v[2], 41), 0.5);
        assert_eq!(
            v[2].end,
            r.len() - 1,
            "the normal is not part of the last vertex"
        );
    }

    #[test]
    fn constant_width_needs_one_width() {
        assert_eq!(
            constant_width(&pl(&[(43, 0.5), (10, 0.0), (10, 0.0)])),
            Some(0.5)
        );
        assert_eq!(constant_width(&pl(&[(10, 0.0), (10, 0.0)])), Some(0.0));
        assert_eq!(
            constant_width(&pl(&[
                (10, 0.0),
                (40, 0.3),
                (41, 0.3),
                (10, 0.0),
                (40, 0.3),
                (41, 0.3)
            ])),
            Some(0.3)
        );
        assert_eq!(
            constant_width(&pl(&[(10, 0.0), (40, 0.2), (41, 0.4), (10, 0.0)])),
            None
        );
    }

    #[test]
    fn spreading_keeps_the_width_on_every_vertex() {
        let mut r = pl(&[(43, 0.5), (10, 0.0), (10, 0.0)]);
        spread_constant_width(&mut r);
        assert!(dxf_f64(&r, 43).is_none());
        for span in vertices(&r) {
            assert_eq!((group(&r, &span, 40), group(&r, &span, 41)), (0.5, 0.5));
        }
    }

    #[test]
    fn set_group_updates_existing_40_after_inserting_41() {
        let mut r = pl(&[(10, 0.0), (40, 0.1)]);
        let mut span = vertices(&r)[0].clone();
        set_group(&mut r, &mut span, 41, 0.5);
        set_group(&mut r, &mut span, 40, 0.25);

        let v = &vertices(&r)[0];
        let count_40 = r[v.clone()].iter().filter(|(c, _)| *c == 40).count();
        let count_41 = r[v.clone()].iter().filter(|(c, _)| *c == 41).count();
        assert_eq!(count_40, 1);
        assert_eq!(count_41, 1);
        assert_eq!((group(&r, v, 40), group(&r, v, 41)), (0.25, 0.5));
    }

    #[test]
    fn put_constant_width_does_not_duplicate_existing_group_40() {
        let r = pl(&[(10, 0.0), (40, 0.1), (10, 0.0), (40, 0.2)]);
        let mut r_mod = r.clone();
        for mut span in vertices(&r_mod).into_iter().rev() {
            set_group(&mut r_mod, &mut span, 41, 0.75);
            set_group(&mut r_mod, &mut span, 40, 0.75);
        }
        for v in vertices(&r_mod) {
            assert_eq!(r_mod[v.clone()].iter().filter(|(c, _)| *c == 40).count(), 1);
            assert_eq!(r_mod[v.clone()].iter().filter(|(c, _)| *c == 41).count(), 1);
            assert_eq!((group(&r_mod, &v, 40), group(&r_mod, &v, 41)), (0.75, 0.75));
        }
    }
}
