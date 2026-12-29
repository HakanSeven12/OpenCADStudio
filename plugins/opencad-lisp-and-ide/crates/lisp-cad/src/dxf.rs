use lisp_core::{LispError, Value};

use crate::bridge::DxfValue;

/// Converts internal DXF records into an OpenCAD LISP DXF association list:
/// `((0 . "LINE") (8 . "0") (10 0.0 0.0 0.0) ...)`
pub fn dxf_to_lisp(records: &[(i16, DxfValue)]) -> Value {
    let mut pairs = Vec::with_capacity(records.len());

    for (code, val) in records {
        let code_val = Value::Int(*code as i64);
        match val {
            DxfValue::Point(pt) => {
                // Points in OpenCAD LISP DXF are lists: (10 x y z)
                let item = Value::from_slice(&[
                    code_val,
                    Value::Real(pt[0]),
                    Value::Real(pt[1]),
                    Value::Real(pt[2]),
                ]);
                pairs.push(item);
            }
            DxfValue::Str(s) => {
                pairs.push(Value::cons(code_val, Value::Str(s.clone())));
            }
            DxfValue::Int(n) => {
                pairs.push(Value::cons(code_val, Value::Int(*n)));
            }
            DxfValue::Real(r) => {
                pairs.push(Value::cons(code_val, Value::Real(*r)));
            }
            DxfValue::Handle(h) => {
                if matches!(*code, -2 | -1 | 330..=369) {
                    pairs.push(Value::cons(code_val, Value::Ename(*h)));
                } else {
                    pairs.push(Value::cons(code_val, Value::Str(format!("{:X}", h))));
                }
            }
            DxfValue::XData(apps) => {
                let mut app_entries = Vec::with_capacity(apps.len() + 1);
                app_entries.push(code_val);
                for (app_name, records) in apps {
                    let mut app_items = Vec::with_capacity(records.len() + 1);
                    app_items.push(Value::Str(app_name.clone()));
                    for (sub_code, sub_val) in records {
                        let sub_code_val = Value::Int(*sub_code as i64);
                        match sub_val {
                            DxfValue::Point(pt) => {
                                app_items.push(Value::from_slice(&[
                                    sub_code_val,
                                    Value::Real(pt[0]),
                                    Value::Real(pt[1]),
                                    Value::Real(pt[2]),
                                ]));
                            }
                            DxfValue::Str(s) => {
                                app_items.push(Value::cons(sub_code_val, Value::Str(s.clone())));
                            }
                            DxfValue::Int(n) => {
                                app_items.push(Value::cons(sub_code_val, Value::Int(*n)));
                            }
                            DxfValue::Real(r) => {
                                app_items.push(Value::cons(sub_code_val, Value::Real(*r)));
                            }
                            DxfValue::Handle(h) => {
                                app_items.push(Value::cons(sub_code_val, Value::Str(format!("{:X}", h))));
                            }
                            _ => {}
                        }
                    }
                    app_entries.push(Value::from_slice(&app_items));
                }
                pairs.push(Value::from_slice(&app_entries));
            }
        }
    }

    Value::from_slice(&pairs)
}

/// Parses an OpenCAD LISP DXF association list back into internal DXF records.
pub fn lisp_to_dxf(val: &Value) -> Result<Vec<(i16, DxfValue)>, LispError> {
    let items = val.to_vec().ok_or_else(|| {
        LispError::TypeError {
            expected: "DXF association list",
            actual: val.to_string(),
        }
    })?;

    let mut records = Vec::with_capacity(items.len());

    for item in items {
        match item {
            // Point list format: (10 x y [z])
            Value::Cons(c) => {
                let car = &c.car;
                let cdr = &c.cdr;

                let code = match car {
                    Value::Int(n) => i16::try_from(*n).map_err(|_| {
                        LispError::Eval(format!("DXF group code out of 16-bit range: {n}"))
                    })?,
                    other => {
                        return Err(LispError::TypeError {
                            expected: "integer DXF group code",
                            actual: other.to_string(),
                        })
                    }
                };

                if code == -3 {
                    let mut apps = Vec::new();
                    if let Some(app_nodes) = cdr.to_vec() {
                        for app_node in app_nodes {
                            if let Some(app_elements) = app_node.to_vec() {
                                if app_elements.is_empty() {
                                    continue;
                                }
                                let app_name = match &app_elements[0] {
                                    Value::Str(s) => s.clone(),
                                    other => other.to_string(),
                                };
                                let mut app_records = Vec::new();
                                for elem in &app_elements[1..] {
                                    if let Value::Cons(elem_c) = elem {
                                        let elem_code = match elem_c.car {
                                            Value::Int(n) => i16::try_from(n).map_err(|_| {
                                                LispError::Eval(format!("XData group code out of 16-bit range: {n}"))
                                            })?,
                                            _ => continue,
                                        };
                                        let elem_cdr = &elem_c.cdr;
                                        if let Some(pt_coords) = elem_cdr.to_vec() {
                                            if (pt_coords.len() == 2 || pt_coords.len() == 3)
                                                && pt_coords.iter().all(|v| matches!(v, Value::Int(_) | Value::Real(_)))
                                            {
                                                let num = |v: &Value| match v {
                                                    Value::Real(r) => *r,
                                                    Value::Int(n) => *n as f64,
                                                    _ => 0.0,
                                                };
                                                let x = num(&pt_coords[0]);
                                                let y = num(&pt_coords[1]);
                                                let z = pt_coords.get(2).map(num).unwrap_or(0.0);
                                                app_records.push((elem_code, DxfValue::Point([x, y, z])));
                                                continue;
                                            }
                                        }
                                        let sub_val = match elem_cdr {
                                            Value::Str(s) => DxfValue::Str(s.clone()),
                                            Value::Int(n) => DxfValue::Int(*n),
                                            Value::Real(r) => DxfValue::Real(*r),
                                            other => DxfValue::Str(other.to_string()),
                                        };
                                        app_records.push((elem_code, sub_val));
                                    }
                                }
                                apps.push((app_name, app_records));
                            }
                        }
                    }
                    records.push((-3, DxfValue::XData(apps)));
                    continue;
                }

                // Check if cdr is a proper numeric list (2D/3D point) or a scalar (dotted pair)
                if let Value::Cons(p0) = cdr {
                    if let Value::Cons(p1) = &p0.cdr {
                        let as_f64 = |v: &Value| match v {
                            Value::Real(r) => Some(*r),
                            Value::Int(n) => Some(*n as f64),
                            _ => None,
                        };
                        if let (Some(x), Some(y)) = (as_f64(&p0.car), as_f64(&p1.car)) {
                            let z = match &p1.cdr {
                                Value::Nil => Some(0.0),
                                Value::Cons(p2) if p2.cdr.is_nil() => as_f64(&p2.car),
                                _ => None,
                            };
                            if let Some(z) = z {
                                records.push((code, DxfValue::Point([x, y, z])));
                                continue;
                            }
                        }
                    }
                }

                // Scalar dotted pair: (code . value)
                let dxf_val = match cdr {
                    Value::Str(s) => DxfValue::Str(s.clone()),
                    Value::Int(n) => DxfValue::Int(*n),
                    Value::Real(r) => DxfValue::Real(*r),
                    Value::Ename(h) => DxfValue::Handle(*h),
                    other => DxfValue::Str(other.to_string()),
                };

                records.push((code, dxf_val));
            }
            // Standard CAD LISP `entmake`/`entmod` ignores `nil` entries in DXF lists
            // (e.g. `(append ... (list (assoc 210 enx)))` when group 210 is absent).
            Value::Nil => continue,
            other => {
                return Err(LispError::TypeError {
                    expected: "DXF group pair or list",
                    actual: other.to_string(),
                })
            }
        }
    }

    Ok(records)
}

pub fn dxf_wildcard_match(actual: &str, pattern: &str) -> bool {
    let pattern = pattern.trim();
    if pattern == "*" {
        return true;
    }
    let mut has_positive = false;
    for sub_pat in lisp_core::builtins::string::split_wc_patterns(pattern) {
        let sub = sub_pat.trim();
        if sub.is_empty() {
            continue;
        }
        let (negated, pat_body) = if sub.starts_with('~') {
            (true, &sub[1..])
        } else {
            (false, sub)
        };
        let matched = glob_match(actual, pat_body);
        if negated {
            if matched {
                return false;
            }
        } else {
            has_positive = true;
            if matched {
                return true;
            }
        }
    }
    // A pattern made only of negations accepts everything it does not exclude.
    !has_positive
}

fn glob_match(actual: &str, pattern: &str) -> bool {
    // Filters read the full wildcard set (`#`, `@`, `.`, `[...]`, backquote),
    // ignoring case.
    lisp_core::builtins::string::wc_single(actual, pattern, true)
}

/// Like [`dxf_wildcard_match`], but with the case kept: the reference compares the
/// text of an entity (group 1) as written, and names without case.
fn dxf_wildcard_match_case(actual: &str, pattern: &str) -> bool {
    let pattern = pattern.trim();
    if pattern == "*" {
        return true;
    }
    let mut has_positive = false;
    for sub_pat in lisp_core::builtins::string::split_wc_patterns(pattern) {
        let sub = sub_pat.trim();
        if sub.is_empty() {
            continue;
        }
        let (negated, pat_body) = match sub.strip_prefix('~') {
            Some(rest) => (true, rest),
            None => (false, sub),
        };
        let matched = lisp_core::builtins::string::wc_single(actual, pat_body, false);
        if negated {
            if matched {
                return false;
            }
        } else {
            has_positive = true;
            if matched {
                return true;
            }
        }
    }
    !has_positive
}

/// The value the reference filters on when an entity does not list a group: it
/// leaves out a colour, linetype, lineweight, linetype scale, visibility or space
/// that has its default value.
fn default_group(code: i16) -> Option<DxfValue> {
    match code {
        62 => Some(DxfValue::Int(256)),
        6 => Some(DxfValue::Str("BYLAYER".into())),
        370 => Some(DxfValue::Int(-1)),
        48 => Some(DxfValue::Real(1.0)),
        60 | 67 => Some(DxfValue::Int(0)),
        _ => None,
    }
}

/// One filter group against an entity list.
fn group_matches(elist: &[(i16, DxfValue)], code: i16, op: &str, target: &DxfValue) -> bool {
    if let (-3, DxfValue::XData(wanted)) = (code, target) {
        // Each application named in the filter (wildcards allowed) must have xdata
        // on the entity; the values in the filter are not compared.
        let apps: Vec<&str> = elist
            .iter()
            .filter_map(|(c, v)| match (c, v) {
                (-3, DxfValue::XData(have)) => Some(have.iter().map(|(n, _)| n.as_str())),
                _ => None,
            })
            .flatten()
            .collect();
        return wanted.iter().all(|(pattern, _)| apps.iter().any(|a| dxf_wildcard_match(a, pattern)));
    }
    let compare = |v: &DxfValue| match (code, v, target) {
        (1, DxfValue::Str(a), DxfValue::Str(t)) if op == "=" || op.is_empty() => dxf_wildcard_match_case(a, t),
        (1, DxfValue::Str(a), DxfValue::Str(t)) if matches!(op, "!=" | "/=" | "<>") => !dxf_wildcard_match_case(a, t),
        _ => compare_dxf_values(v, op, target),
    };
    let mut listed = false;
    for (c, v) in elist {
        if *c == code {
            listed = true;
            if compare(v) {
                return true;
            }
        }
    }
    !listed && default_group(code).is_some_and(|d| compare(&d))
}

/// Whether the `-4` groupings of a filter are well formed, as the reference needs
/// them: each `<AND`/`<OR`/`<XOR`/`<NOT` closed by its own closer, NOT around one
/// test, XOR around two, AND and OR around at least one. A filter that is not
/// selects nothing.
pub fn filter_is_well_formed(filter: &[(i16, DxfValue)]) -> bool {
    let mut open: Vec<(String, usize)> = Vec::new();
    for (code, val) in filter {
        if *code == -4 {
            let s = match val {
                DxfValue::Str(s) => s.trim().to_ascii_uppercase(),
                _ => return false,
            };
            if let Some(kind) = s.strip_prefix('<').filter(|k| matches!(*k, "AND" | "OR" | "XOR" | "NOT")) {
                open.push((kind.to_string(), 0));
                continue;
            }
            if let Some(kind) = s.strip_suffix('>').filter(|k| matches!(*k, "AND" | "OR" | "XOR" | "NOT")) {
                let Some((was, n)) = open.pop() else { return false };
                let fits = match kind {
                    "NOT" => n == 1,
                    "XOR" => n == 2,
                    _ => n >= 1,
                };
                if was != kind || !fits {
                    return false;
                }
                if let Some((_, m)) = open.last_mut() {
                    *m += 1;
                }
                continue;
            }
            // A relational operator: it belongs to the group after it.
            continue;
        }
        if let Some((_, m)) = open.last_mut() {
            *m += 1;
        }
    }
    open.is_empty()
}

fn compare_point_coords(a: [f64; 3], op: &str, t: [f64; 3]) -> bool {
    if op.contains(',') {
        let parts: Vec<&str> = op.split(',').map(|s| s.trim()).collect();
        let ops = [
            parts.first().copied().unwrap_or("*"),
            parts.get(1).copied().unwrap_or("*"),
            parts.get(2).copied().unwrap_or("*"),
        ];
        for i in 0..3 {
            if ops[i] != "*" && !compare_nums(a[i], ops[i], t[i]) {
                return false;
            }
        }
        true
    } else {
        match op {
            "=" => (a[0] - t[0]).abs() < 1e-6 && (a[1] - t[1]).abs() < 1e-6 && (a[2] - t[2]).abs() < 1e-6,
            "!=" | "/=" | "<>" => (a[0] - t[0]).abs() >= 1e-6 || (a[1] - t[1]).abs() >= 1e-6 || (a[2] - t[2]).abs() >= 1e-6,
            "<" => a[0] < t[0] && a[1] < t[1] && a[2] < t[2],
            "<=" => a[0] <= t[0] + 1e-6 && a[1] <= t[1] + 1e-6 && a[2] <= t[2] + 1e-6,
            ">" => a[0] > t[0] && a[1] > t[1] && a[2] > t[2],
            ">=" => a[0] >= t[0] - 1e-6 && a[1] >= t[1] - 1e-6 && a[2] >= t[2] - 1e-6,
            _ => (a[0] - t[0]).abs() < 1e-6 && (a[1] - t[1]).abs() < 1e-6,
        }
    }
}

fn compare_dxf_values(actual: &DxfValue, op: &str, target: &DxfValue) -> bool {
    match (actual, target) {
        (DxfValue::Str(a), DxfValue::Str(t)) => match op {
            "=" => dxf_wildcard_match(a, t),
            "!=" | "/=" | "<>" => !dxf_wildcard_match(a, t),
            "<" => a < t,
            "<=" => a <= t,
            ">" => a > t,
            ">=" => a >= t,
            _ => dxf_wildcard_match(a, t),
        },
        (DxfValue::Int(a), DxfValue::Int(t)) => compare_nums(*a as f64, op, *t as f64),
        (DxfValue::Real(a), DxfValue::Real(t)) => compare_nums(*a, op, *t),
        (DxfValue::Int(a), DxfValue::Real(t)) => compare_nums(*a as f64, op, *t),
        (DxfValue::Real(a), DxfValue::Int(t)) => compare_nums(*a, op, *t as f64),
        (DxfValue::Point(a), DxfValue::Point(t)) => compare_point_coords(*a, op, *t),
        _ => actual == target,
    }
}

fn compare_nums(a: f64, op: &str, t: f64) -> bool {
    match op {
        "=" => (a - t).abs() < 1e-6,
        "!=" | "/=" | "<>" => (a - t).abs() >= 1e-6,
        "<" => a < t,
        "<=" => a <= t + 1e-6,
        ">" => a > t,
        ">=" => a >= t - 1e-6,
        "&" => ((a as i64) & (t as i64)) != 0,
        "&=" => ((a as i64) & (t as i64)) == (t as i64),
        "*" => true,
        _ => (a - t).abs() < 1e-6,
    }
}

pub fn eval_dxf_filter(elist: &[(i16, DxfValue)], filter: &[(i16, DxfValue)]) -> bool {
    if filter.is_empty() {
        return true;
    }
    if !filter_is_well_formed(filter) {
        return false;
    }
    eval_filter_slice(elist, filter, 0).0
}

/// Evaluate a pre-validated DXF filter against `elist` without re-validating
/// group structure on every entity.
pub fn eval_dxf_filter_unchecked(elist: &[(i16, DxfValue)], filter: &[(i16, DxfValue)]) -> bool {
    if filter.is_empty() {
        return true;
    }
    eval_filter_slice(elist, filter, 0).0
}

/// Returns `true` if `filter` has balanced `<AND`/`AND>`, `<OR`/`OR>`, `<NOT`/`NOT>`, `<XOR`/`XOR>`
/// clauses; call once before looping with [`eval_dxf_filter_unchecked`].
pub fn is_dxf_filter_valid(filter: &[(i16, DxfValue)]) -> bool {
    filter.is_empty() || filter_is_well_formed(filter)
}

fn eval_filter_slice(
    elist: &[(i16, DxfValue)],
    filter: &[(i16, DxfValue)],
    mut idx: usize,
) -> (bool, usize) {
    let mut results: Vec<bool> = Vec::new();
    let mut current_op = "=".to_string();

    while idx < filter.len() {
        let (code, val) = &filter[idx];
        if *code == -4 {
            let s = match val {
                DxfValue::Str(s) => s.trim().to_uppercase(),
                _ => String::new(),
            };
            let is_logical_open = matches!(s.as_str(), "<AND" | "<OR" | "<NOT" | "<XOR");
            let is_logical_close = matches!(s.as_str(), "AND>" | "OR>" | "NOT>" | "XOR>");
            if is_logical_open {
                let block_type = s.trim_start_matches('<').to_string();
                let (sub_res, next_idx) = eval_filter_block(elist, filter, idx + 1, &block_type);
                results.push(sub_res);
                idx = next_idx;
                continue;
            } else if is_logical_close {
                idx += 1;
                break;
            } else {
                current_op = s;
                idx += 1;
                continue;
            }
        }

        let op = current_op.clone();
        current_op = "=".to_string();

        // The reference ignores subclass markers in a filter: every entity passes them.
        if *code == 100 {
            idx += 1;
            continue;
        }

        results.push(group_matches(elist, *code, &op, val));
        idx += 1;
    }

    let combined = combine_results(&results, "AND");
    (combined, idx)
}

fn eval_filter_block(
    elist: &[(i16, DxfValue)],
    filter: &[(i16, DxfValue)],
    mut idx: usize,
    block_type: &str,
) -> (bool, usize) {
    let mut results: Vec<bool> = Vec::new();
    let mut current_op = "=".to_string();

    while idx < filter.len() {
        let (code, val) = &filter[idx];
        if *code == -4 {
            let s = match val {
                DxfValue::Str(s) => s.trim().to_uppercase(),
                _ => String::new(),
            };
            let is_logical_open = matches!(s.as_str(), "<AND" | "<OR" | "<NOT" | "<XOR");
            let is_logical_close = matches!(s.as_str(), "AND>" | "OR>" | "NOT>" | "XOR>");
            if is_logical_open {
                let inner_block = s.trim_start_matches('<').to_string();
                let (sub_res, next_idx) = eval_filter_block(elist, filter, idx + 1, &inner_block);
                results.push(sub_res);
                idx = next_idx;
                continue;
            } else if is_logical_close {
                idx += 1;
                break;
            } else {
                current_op = s;
                idx += 1;
                continue;
            }
        }

        let op = current_op.clone();
        current_op = "=".to_string();

        // The reference ignores subclass markers in a filter: every entity passes them.
        if *code == 100 {
            idx += 1;
            continue;
        }

        results.push(group_matches(elist, *code, &op, val));
        idx += 1;
    }

    let combined = combine_results(&results, block_type);
    (combined, idx)
}

/// Decides a filter from only some of an entity's groups, before the whole list is built.
/// `known` holds the groups of the entity that are available for the codes in `known_codes`
/// (what the full list would also hold for them); every other group code is unknown.
/// Returns `Some(false)` when the exact filter surely rejects the entity (also a filter that
/// is not well formed), `Some(true)` when it surely accepts it and `None` when the other
/// groups decide. The grouping rules are those of `eval_dxf_filter`, in three values.
pub fn eval_dxf_filter_known(
    known: &[(i16, DxfValue)],
    known_codes: &[i16],
    filter: &[(i16, DxfValue)],
) -> Option<bool> {
    if filter.is_empty() {
        return Some(true);
    }
    if !filter_is_well_formed(filter) {
        return Some(false);
    }
    eval_filter_known(known, known_codes, filter, 0, "AND").0
}

fn eval_filter_known(
    known: &[(i16, DxfValue)],
    known_codes: &[i16],
    filter: &[(i16, DxfValue)],
    mut idx: usize,
    block_type: &str,
) -> (Option<bool>, usize) {
    let mut results: Vec<Option<bool>> = Vec::new();
    let mut current_op = "=".to_string();
    while idx < filter.len() {
        let (code, val) = &filter[idx];
        if *code == -4 {
            let s = match val {
                DxfValue::Str(s) => s.trim().to_uppercase(),
                _ => String::new(),
            };
            if matches!(s.as_str(), "<AND" | "<OR" | "<NOT" | "<XOR") {
                let inner = s.trim_start_matches('<').to_string();
                let (sub, next) = eval_filter_known(known, known_codes, filter, idx + 1, &inner);
                results.push(sub);
                idx = next;
                continue;
            } else if matches!(s.as_str(), "AND>" | "OR>" | "NOT>" | "XOR>") {
                idx += 1;
                break;
            }
            current_op = s;
            idx += 1;
            continue;
        }
        let op = std::mem::replace(&mut current_op, "=".to_string());
        idx += 1;
        // Subclass markers pass every entity and are left out of the results.
        if *code == 100 {
            continue;
        }
        results.push(if known_codes.contains(code) {
            Some(group_matches(known, *code, &op, val))
        } else {
            None
        });
    }
    (combine_results_known(&results, block_type), idx)
}

fn combine_results_known(results: &[Option<bool>], mode: &str) -> Option<bool> {
    if results.is_empty() {
        return Some(true);
    }
    let all_known = results.iter().all(|r| r.is_some());
    let any = |want: bool| results.iter().any(|r| *r == Some(want));
    // All of them true / one of them false, as `combine_results` "AND".
    let and = if any(false) {
        Some(false)
    } else if all_known {
        Some(true)
    } else {
        None
    };
    match mode {
        "OR" => {
            if any(true) {
                Some(true)
            } else if all_known {
                Some(false)
            } else {
                None
            }
        }
        "NOT" => and.map(|a| !a),
        "XOR" => {
            if all_known {
                Some(results.iter().filter(|r| **r == Some(true)).count() == 1)
            } else {
                None
            }
        }
        _ => and,
    }
}

fn combine_results(results: &[bool], mode: &str) -> bool {
    if results.is_empty() {
        return true;
    }
    match mode {
        "OR" => results.iter().any(|&r| r),
        "NOT" => !results.iter().all(|&r| r),
        "XOR" => results.iter().filter(|&&r| r).count() == 1,
        _ => results.iter().all(|&r| r),
    }
}

pub(crate) fn ellipse_bbox_3d(elist: &[(i16, DxfValue)]) -> Option<([f64; 3], [f64; 3])> {
    let real = |code: i16| {
        elist.iter().find(|(c, _)| *c == code).and_then(|(_, v)| match v {
            DxfValue::Real(r) => Some(*r),
            DxfValue::Int(n) => Some(*n as f64),
            _ => None,
        })
    };
    let point = |code: i16| {
        elist.iter().find_map(|(c, v)| match v {
            DxfValue::Point(p) if *c == code => Some(*p),
            _ => None,
        })
    };

    let center = point(10)?;
    let major = point(11)?;
    let ratio = real(40).unwrap_or(1.0);
    let normal = point(210).unwrap_or([0.0, 0.0, 1.0]);
    let t0 = real(41).unwrap_or(0.0);
    let t1 = real(42).unwrap_or(std::f64::consts::TAU);
    if !center.iter().all(|v| v.is_finite())
        || !major.iter().all(|v| v.is_finite())
        || !normal.iter().all(|v| v.is_finite())
        || !ratio.is_finite()
        || !t0.is_finite()
        || !t1.is_finite()
    {
        return None;
    }

    let (t0, t1) = crate::param_curve::normalize_ellipse_params(t0, t1);
    let sweep = t1 - t0;
    let n_len = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
    let n = if n_len > 1e-12 {
        [normal[0] / n_len, normal[1] / n_len, normal[2] / n_len]
    } else {
        [0.0, 0.0, 1.0]
    };
    let minor = [
        (n[1] * major[2] - n[2] * major[1]) * ratio,
        (n[2] * major[0] - n[0] * major[2]) * ratio,
        (n[0] * major[1] - n[1] * major[0]) * ratio,
    ];

    let eval = |t: f64| -> [f64; 3] {
        let (s, c) = t.sin_cos();
        [
            center[0] + major[0] * c + minor[0] * s,
            center[1] + major[1] * c + minor[1] * s,
            center[2] + major[2] * c + minor[2] * s,
        ]
    };

    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut expand = |pt: [f64; 3]| {
        for k in 0..3 {
            min[k] = min[k].min(pt[k]);
            max[k] = max[k].max(pt[k]);
        }
    };
    expand(eval(t0));
    expand(eval(t1));
    for k in 0..3 {
        if major[k].hypot(minor[k]) > 1e-15 {
            let tc = minor[k].atan2(major[k]);
            for cand in [tc, tc + std::f64::consts::PI] {
                if (cand - t0).rem_euclid(std::f64::consts::TAU) <= sweep + 1e-9 {
                    expand(eval(cand));
                }
            }
        }
    }
    Some((min, max))
}

pub fn get_entity_bbox(elist: &[(i16, DxfValue)]) -> Option<[f64; 4]> {
    let elist = crate::activex_attdef::own_groups(elist);
    let mut etype = "";
    for (code, val) in elist {
        if *code == 0 {
            if let DxfValue::Str(s) = val {
                etype = s.as_str();
                break;
            }
        }
    }
    if etype.eq_ignore_ascii_case("HATCH") {
        return crate::activex_hatch::boundary_box(elist)
            .map(|(min, max)| [min[0], min[1], max[0], max[1]]);
    }
    if etype.eq_ignore_ascii_case("ELLIPSE") {
        if let Some((min, max)) = ellipse_bbox_3d(elist) {
            return Some([min[0], min[1], max[0], max[1]]);
        }
    }
    let is_text = etype.eq_ignore_ascii_case("TEXT")
        || etype.eq_ignore_ascii_case("ATTRIB")
        || etype.eq_ignore_ascii_case("ATTDEF");
    let is_dir11 = etype.eq_ignore_ascii_case("MTEXT")
        || etype.eq_ignore_ascii_case("RAY")
        || etype.eq_ignore_ascii_case("XLINE");
    let vertical = if etype.eq_ignore_ascii_case("TEXT") { 73 } else { 74 };

    let mut p10: Option<[f64; 3]> = None;
    let mut p11_deferred: Option<[f64; 3]> = None;
    let mut rad: Option<f64> = None;
    let mut justified = false;
    let mut pt_count = 0usize;
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    let mut push_pt = |p: [f64; 3]| {
        pt_count += 1;
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
    };

    for (code, val) in elist {
        match (*code, val) {
            (72, DxfValue::Int(n)) if *n != 0 => justified = true,
            (c, DxfValue::Int(n)) if c == vertical && *n != 0 => justified = true,
            (10, DxfValue::Point(p)) => {
                if p10.is_none() {
                    p10 = Some(*p);
                }
                push_pt(*p);
            }
            (11, DxfValue::Point(p)) => {
                if is_dir11 {
                    // Direction vector, not a spatial coordinate
                } else if is_text {
                    p11_deferred = Some(*p);
                } else {
                    push_pt(*p);
                }
            }
            (12..=16, DxfValue::Point(p)) => push_pt(*p),
            (40, DxfValue::Real(r)) => rad = Some(*r),
            (40, DxfValue::Int(n)) => rad = Some(*n as f64),
            _ => {}
        }
    }
    if is_text && justified {
        if let Some(p) = p11_deferred {
            push_pt(p);
        }
    }

    let is_radial = etype.eq_ignore_ascii_case("CIRCLE")
        || etype.eq_ignore_ascii_case("ARC")
        || (pt_count == 1
            && !is_text
            && !is_dir11
            && !etype.eq_ignore_ascii_case("DIMENSION")
            && !etype.eq_ignore_ascii_case("ARC_DIMENSION")
            && !etype.eq_ignore_ascii_case("LARGE_RADIAL_DIMENSION"));

    if is_radial {
        if let (Some(c), Some(r)) = (p10, rad) {
            return Some([c[0] - r, c[1] - r, c[0] + r, c[1] + r]);
        }
    }

    if pt_count == 0 {
        None
    } else {
        Some([min_x, min_y, max_x, max_y])
    }
}

/// The drawn outline of an entity as polylines in plan (a point is a one-point
/// polyline), for fence, window and polygon selection. Lines, circles, arcs,
/// light polylines and points use their own shape; other entities their box.
pub fn entity_outline(elist: &[(i16, DxfValue)]) -> Vec<Vec<[f64; 2]>> {
    let kind = elist.iter().find_map(|(c, v)| match (c, v) {
        (0, DxfValue::Str(s)) => Some(s.to_ascii_uppercase()),
        _ => None,
    });
    let point = |code: i16| {
        elist.iter().find_map(|(c, v)| match (c, v) {
            (c, DxfValue::Point(p)) if *c == code => Some([p[0], p[1]]),
            _ => None,
        })
    };
    let real = |code: i16| {
        elist.iter().find_map(|(c, v)| match (c, v) {
            (c, DxfValue::Real(r)) if *c == code => Some(*r),
            (c, DxfValue::Int(n)) if *c == code => Some(*n as f64),
            _ => None,
        })
    };
    let arc = |c: [f64; 2], r: f64, a0: f64, sweep: f64| -> Vec<[f64; 2]> {
        let n = ((sweep.abs() / std::f64::consts::TAU) * 96.0).ceil().max(8.0) as usize;
        (0..=n)
            .map(|k| {
                let a = a0 + sweep * k as f64 / n as f64;
                [c[0] + r * a.cos(), c[1] + r * a.sin()]
            })
            .collect()
    };
    match kind.as_deref() {
        Some("LINE") => {
            if let (Some(a), Some(b)) = (point(10), point(11)) {
                return vec![vec![a, b]];
            }
        }
        Some("POINT") => {
            if let Some(a) = point(10) {
                return vec![vec![a]];
            }
        }
        Some("CIRCLE") => {
            if let (Some(c), Some(r)) = (point(10), real(40)) {
                return vec![arc(c, r, 0.0, std::f64::consts::TAU)];
            }
        }
        Some("ARC") => {
            if let (Some(c), Some(r), Some(a0), Some(a1)) = (point(10), real(40), real(50), real(51)) {
                let sweep = (a1 - a0).rem_euclid(std::f64::consts::TAU);
                let sweep = if sweep == 0.0 { std::f64::consts::TAU } else { sweep };
                return vec![arc(c, r, a0, sweep)];
            }
        }
        Some("LWPOLYLINE") => {
            let mut verts: Vec<([f64; 2], f64)> = Vec::new();
            for (c, v) in elist {
                match (c, v) {
                    (10, DxfValue::Point(p)) => verts.push(([p[0], p[1]], 0.0)),
                    (42, DxfValue::Real(b)) => {
                        if let Some(last) = verts.last_mut() {
                            last.1 = *b;
                        }
                    }
                    _ => {}
                }
            }
            let closed = elist
                .iter()
                .any(|(c, v)| *c == 70 && matches!(v, DxfValue::Int(n) if n & 1 == 1));
            if !verts.is_empty() {
                let count = if closed { verts.len() } else { verts.len() - 1 };
                let mut out = vec![verts[0].0];
                for i in 0..count {
                    let (p1, bulge) = verts[i];
                    let p2 = verts[(i + 1) % verts.len()].0;
                    if bulge.abs() < 1e-12 {
                        out.push(p2);
                        continue;
                    }
                    // The arc of a bulge: its sweep is 4 atan(bulge), its centre on the
                    // chord's normal.
                    let theta = 4.0 * bulge.atan();
                    let (dx, dy) = (p2[0] - p1[0], p2[1] - p1[1]);
                    let half = (dx * dx + dy * dy).sqrt() / 2.0;
                    if half < 1e-12 {
                        continue;
                    }
                    let h = half / (theta / 2.0).tan();
                    let (nx, ny) = (-dy / (2.0 * half), dx / (2.0 * half));
                    let c = [(p1[0] + p2[0]) / 2.0 + nx * h, (p1[1] + p2[1]) / 2.0 + ny * h];
                    let r = ((p1[0] - c[0]).powi(2) + (p1[1] - c[1]).powi(2)).sqrt();
                    let a0 = (p1[1] - c[1]).atan2(p1[0] - c[0]);
                    out.extend(arc(c, r, a0, theta).into_iter().skip(1));
                }
                return vec![out];
            }
        }
        _ => {}
    }
    match get_entity_bbox(elist) {
        Some([x0, y0, x1, y1]) => vec![vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]],
        None => Vec::new(),
    }
}

fn segments_touch(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    const EPS: f64 = 1e-9;
    let cross = |o: [f64; 2], p: [f64; 2], q: [f64; 2]| (p[0] - o[0]) * (q[1] - o[1]) - (p[1] - o[1]) * (q[0] - o[0]);
    let on = |o: [f64; 2], p: [f64; 2], q: [f64; 2]| {
        q[0] >= o[0].min(p[0]) - EPS && q[0] <= o[0].max(p[0]) + EPS && q[1] >= o[1].min(p[1]) - EPS && q[1] <= o[1].max(p[1]) + EPS
    };
    let (d1, d2, d3, d4) = (cross(c, d, a), cross(c, d, b), cross(a, b, c), cross(a, b, d));
    if ((d1 > EPS && d2 < -EPS) || (d1 < -EPS && d2 > EPS)) && ((d3 > EPS && d4 < -EPS) || (d3 < -EPS && d4 > EPS)) {
        return true;
    }
    (d1.abs() <= EPS && on(c, d, a))
        || (d2.abs() <= EPS && on(c, d, b))
        || (d3.abs() <= EPS && on(a, b, c))
        || (d4.abs() <= EPS && on(a, b, d))
}

fn inside_polygon(p: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Each segment of the polylines (a one-point polyline gives a point segment).
fn outline_segments(outline: &[Vec<[f64; 2]>]) -> Vec<([f64; 2], [f64; 2])> {
    let mut segs = Vec::new();
    for line in outline {
        if line.len() == 1 {
            segs.push((line[0], line[0]));
        }
        for w in line.windows(2) {
            segs.push((w[0], w[1]));
        }
    }
    segs
}

/// Spatial test of `ssget` on the entity's own shape, as the reference does: a
/// window or window polygon wants the whole outline inside, a crossing box or
/// polygon any part of it inside or on the edge, a fence any part on the fence.
/// Two points without a mode are a window, whichever way they are given.
pub fn check_spatial_entity(mode_upper: &str, points: Option<&[[f64; 3]]>, elist: &[(i16, DxfValue)]) -> bool {
    let pts: Vec<[f64; 2]> = match points {
        Some(p) if !p.is_empty() => p.iter().map(|p| [p[0], p[1]]).collect(),
        _ => return true,
    };
    let rect = |pts: &[[f64; 2]]| {
        let (a, b) = (pts[0], pts[1]);
        vec![[a[0], a[1]], [b[0], a[1]], [b[0], b[1]], [a[0], b[1]]]
    };
    enum Test {
        Window(Vec<[f64; 2]>),
        Crossing(Vec<[f64; 2]>),
        Fence,
        SinglePoint([f64; 2]),
    }
    let test = if mode_upper.contains("WP") {
        Test::Window(pts.clone())
    } else if mode_upper.contains("CP") {
        Test::Crossing(pts.clone())
    } else if mode_upper.contains("BOX") && pts.len() >= 2 {
        if pts[0][0] <= pts[1][0] {
            Test::Window(rect(&pts))
        } else {
            Test::Crossing(rect(&pts))
        }
    } else if mode_upper.contains('W') && pts.len() >= 2 {
        Test::Window(rect(&pts))
    } else if mode_upper.contains('C') && pts.len() >= 2 {
        Test::Crossing(rect(&pts))
    } else if mode_upper.contains('F') {
        Test::Fence
    } else if pts.len() >= 2 {
        Test::Window(rect(&pts))
    } else {
        Test::SinglePoint(pts[0])
    };
    // Cheap AABB pre-rejection before expensive outline tessellation
    // (skip when a polyline has non-zero bulge 42, since vertex-only bbox omits arc sagitta).
    let has_bulge = elist.iter().any(|(c, v)| {
        *c == 42
            && match v {
                DxfValue::Real(b) => b.abs() > 1e-9,
                DxfValue::Int(b) => *b != 0,
                _ => false,
            }
    });
    if !has_bulge {
        if let Some(bbox) = get_entity_bbox(elist) {
            let pad = if matches!(test, Test::SinglePoint(_)) { 0.5 + 1e-4 } else { 1e-4 };
            let mut s_min_x = f64::INFINITY;
            let mut s_min_y = f64::INFINITY;
            let mut s_max_x = f64::NEG_INFINITY;
            let mut s_max_y = f64::NEG_INFINITY;
            for p in &pts {
                s_min_x = s_min_x.min(p[0]);
                s_min_y = s_min_y.min(p[1]);
                s_max_x = s_max_x.max(p[0]);
                s_max_y = s_max_y.max(p[1]);
            }
            if bbox[2] < s_min_x - pad
                || bbox[0] > s_max_x + pad
                || bbox[3] < s_min_y - pad
                || bbox[1] > s_max_y + pad
            {
                return false;
            }
        }
    }
    let outline = entity_outline(elist);
    if outline.is_empty() {
        return match get_entity_bbox(elist) {
            Some(bbox) => check_spatial(mode_upper, points, Some(bbox)),
            None => false,
        };
    }
    let segs = outline_segments(&outline);
    let edges = |poly: &[[f64; 2]]| -> Vec<([f64; 2], [f64; 2])> {
        (0..poly.len()).map(|i| (poly[i], poly[(i + 1) % poly.len()])).collect()
    };
    match test {
        Test::SinglePoint(p) => {
            const PICK_TOL: f64 = 0.5;
            let tol_sq = PICK_TOL * PICK_TOL;
            if segs.is_empty() {
                outline.iter().flatten().any(|v| {
                    let dx = p[0] - v[0];
                    let dy = p[1] - v[1];
                    dx * dx + dy * dy <= tol_sq
                })
            } else {
                segs.iter().any(|(a, b)| point_to_segment_dist_sq(p, *a, *b) <= tol_sq)
            }
        }
        Test::Fence => {
            let fence: Vec<_> = pts.windows(2).map(|w| (w[0], w[1])).collect();
            segs.iter().any(|(a, b)| fence.iter().any(|(c, d)| segments_touch(*a, *b, *c, *d)))
        }
        Test::Window(poly) if poly.len() >= 3 => {
            let edges = edges(&poly);
            outline.iter().flatten().all(|p| inside_polygon(*p, &poly))
                && !segs.iter().any(|(a, b)| edges.iter().any(|(c, d)| segments_touch(*a, *b, *c, *d)))
        }
        Test::Crossing(poly) if poly.len() >= 3 => {
            let edges = edges(&poly);
            outline.iter().flatten().any(|p| inside_polygon(*p, &poly))
                || segs.iter().any(|(a, b)| edges.iter().any(|(c, d)| segments_touch(*a, *b, *c, *d)))
        }
        _ => false,
    }
}

fn point_to_segment_dist_sq(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let vx = b[0] - a[0];
    let vy = b[1] - a[1];
    let len_sq = vx * vx + vy * vy;
    let t = if len_sq <= 1e-18 {
        0.0
    } else {
        (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / len_sq).clamp(0.0, 1.0)
    };
    let dx = p[0] - (a[0] + t * vx);
    let dy = p[1] - (a[1] + t * vy);
    dx * dx + dy * dy
}

pub fn check_spatial(
    mode_upper: &str,
    points: Option<&[[f64; 3]]>,
    bbox: Option<[f64; 4]>,
) -> bool {
    let pts = match points {
        Some(p) if !p.is_empty() => p,
        _ => return true,
    };

    let b = match bbox {
        Some(b) => b,
        None => return true,
    };

    if mode_upper.contains('W') && !mode_upper.contains("WP") {
        if pts.len() >= 2 {
            let (p1, p2) = (pts[0], pts[1]);
            let min_x = p1[0].min(p2[0]);
            let max_x = p1[0].max(p2[0]);
            let min_y = p1[1].min(p2[1]);
            let max_y = p1[1].max(p2[1]);
            return b[0] >= min_x - 1e-4 && b[2] <= max_x + 1e-4 && b[1] >= min_y - 1e-4 && b[3] <= max_y + 1e-4;
        }
    } else if mode_upper.contains('C') && !mode_upper.contains("CP") {
        if pts.len() >= 2 {
            let (p1, p2) = (pts[0], pts[1]);
            let min_x = p1[0].min(p2[0]);
            let max_x = p1[0].max(p2[0]);
            let min_y = p1[1].min(p2[1]);
            let max_y = p1[1].max(p2[1]);
            return b[2] >= min_x && b[0] <= max_x && b[3] >= min_y && b[1] <= max_y;
        }
    } else if mode_upper.contains("WP") {
        let min_x = pts.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let max_x = pts.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
        let min_y = pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        let max_y = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
        return b[0] >= min_x - 1e-4 && b[2] <= max_x + 1e-4 && b[1] >= min_y - 1e-4 && b[3] <= max_y + 1e-4;
    } else if mode_upper.contains("CP") {
        let min_x = pts.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let max_x = pts.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
        let min_y = pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        let max_y = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
        return b[2] >= min_x && b[0] <= max_x && b[3] >= min_y && b[1] <= max_y;
    } else if mode_upper.contains('F') {
        let min_x = pts.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let max_x = pts.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
        let min_y = pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        let max_y = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
        return b[2] >= min_x && b[0] <= max_x && b[3] >= min_y && b[1] <= max_y;
    } else if pts.len() >= 2 {
        let (p1, p2) = (pts[0], pts[1]);
        let min_x = p1[0].min(p2[0]);
        let max_x = p1[0].max(p2[0]);
        let min_y = p1[1].min(p2[1]);
        let max_y = p1[1].max(p2[1]);
        if p1[0] <= p2[0] {
            // Window selection (left-to-right box): entity entirely inside box
            return b[0] >= min_x - 1e-4 && b[2] <= max_x + 1e-4 && b[1] >= min_y - 1e-4 && b[3] <= max_y + 1e-4;
        } else {
            // Crossing selection (right-to-left box): entity inside or intersecting box
            return b[2] >= min_x && b[0] <= max_x && b[3] >= min_y && b[1] <= max_y;
        }
    } else if pts.len() == 1 {
        let p = pts[0];
        let tol = 2.0;
        return p[0] >= b[0] - tol && p[0] <= b[2] + tol && p[1] >= b[1] - tol && p[1] <= b[3] + tol;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_groupings_must_be_well_formed() {
        let g = |s: &str| (-4, DxfValue::Str(s.into()));
        let line = (0, DxfValue::Str("LINE".into()));
        let text = (0, DxfValue::Str("TEXT".into()));
        assert!(filter_is_well_formed(&[g("<NOT"), line.clone(), g("NOT>")]));
        assert!(filter_is_well_formed(&[g("<xor"), line.clone(), text.clone(), g("xor>")]));
        assert!(filter_is_well_formed(&[g("<OR"), g("<AND"), line.clone(), g("AND>"), text.clone(), g("OR>")]));
        assert!(filter_is_well_formed(&[g(">"), (40, DxfValue::Real(1.0))]));
        assert!(!filter_is_well_formed(&[g("<NOT"), line.clone(), text.clone(), g("NOT>")]));
        assert!(!filter_is_well_formed(&[g("<XOR"), line.clone(), g("XOR>")]));
        assert!(!filter_is_well_formed(&[g("<OR"), line.clone()]));
        assert!(!filter_is_well_formed(&[g("<AND"), line.clone(), g("OR>")]));
        assert!(!filter_is_well_formed(&[g("<AND"), g("AND>")]));
    }

    #[test]
    fn filter_reads_defaults_case_and_xdata_names() {
        let ent = vec![
            (0, DxfValue::Str("TEXT".into())),
            (1, DxfValue::Str("Abc".into())),
            (-3, DxfValue::XData(vec![("MYAPP".into(), vec![])])),
        ];
        let f = |code: i16, v: DxfValue| eval_dxf_filter(&ent, &[(code, v)]);
        assert!(f(62, DxfValue::Int(256)));
        assert!(f(6, DxfValue::Str("ByLayer".into())));
        assert!(!f(62, DxfValue::Int(1)));
        assert!(f(1, DxfValue::Str("Abc".into())));
        assert!(!f(1, DxfValue::Str("abc".into())));
        assert!(f(0, DxfValue::Str("text".into())));
        assert!(f(-3, DxfValue::XData(vec![("MY*".into(), vec![])])));
        assert!(!f(-3, DxfValue::XData(vec![("OTHER".into(), vec![])])));
    }

    #[test]
    fn test_negated_only_pattern_matches_everything_else() {
        assert!(dxf_wildcard_match("INSERT", "~VIEWPORT"));
        assert!(!dxf_wildcard_match("VIEWPORT", "~VIEWPORT"));
        assert!(dxf_wildcard_match("LINE", "~VIEWPORT,~TEXT"));
        assert!(!dxf_wildcard_match("TEXT", "~VIEWPORT,~TEXT"));
        assert!(dxf_wildcard_match("LINE", "LINE,~TEXT"));
        assert!(!dxf_wildcard_match("CIRCLE", "LINE,~TEXT"));
    }

    #[test]
    fn test_dxf_roundtrip() {
        let records = vec![
            (0, DxfValue::Str("LINE".into())),
            (8, DxfValue::Str("WALLS".into())),
            (10, DxfValue::Point([0.0, 0.0, 0.0])),
            (11, DxfValue::Point([100.0, 200.0, 0.0])),
            (40, DxfValue::Real(2.5)),
            (
                -3,
                DxfValue::XData(vec![(
                    "MYAPP".into(),
                    vec![
                        (1000, DxfValue::Str("DesignData".into())),
                        (1040, DxfValue::Real(12.5)),
                        (1070, DxfValue::Int(42)),
                        (1010, DxfValue::Point([1.0, 2.0, 3.0])),
                    ],
                )]),
            ),
        ];

        let lisp_val = dxf_to_lisp(&records);
        let parsed = lisp_to_dxf(&lisp_val).unwrap();

        assert_eq!(records, parsed);
    }

    #[test]
    fn spatial_selection_uses_the_shape_not_the_box() {
        let pt = |x: f64, y: f64| [x, y, 0.0];
        let ty = |t: &str| (0, DxfValue::Str(t.into()));
        let line = vec![ty("LINE"), (10, DxfValue::Point(pt(0.0, 0.0))), (11, DxfValue::Point(pt(10.0, 10.0)))];
        let circle = vec![ty("CIRCLE"), (10, DxfValue::Point(pt(30.0, 0.0))), (40, DxfValue::Real(5.0))];
        let arc = vec![
            ty("ARC"),
            (10, DxfValue::Point(pt(60.0, 0.0))),
            (40, DxfValue::Real(5.0)),
            (50, DxfValue::Real(0.0)),
            (51, DxfValue::Real(std::f64::consts::PI)),
        ];
        // A half circle above the chord (0,0)-(10,0) as one bulge.
        let bulged = vec![
            ty("LWPOLYLINE"),
            (70, DxfValue::Int(0)),
            (10, DxfValue::Point(pt(0.0, 0.0))),
            (42, DxfValue::Real(-1.0)),
            (10, DxfValue::Point(pt(10.0, 0.0))),
        ];
        let f = |mode: &str, pts: &[[f64; 3]], e: &[(i16, DxfValue)]| check_spatial_entity(mode, Some(pts), e);

        // Fence: the line itself, not its box; the circle's curve, not its box.
        assert!(f("F", &[pt(-1.0, 11.0), pt(11.0, -1.0)], &line));
        assert!(!f("F", &[pt(-1.0, -1.0), pt(11.0, 30.0)], &line));
        assert!(!f("F", &[pt(25.5, 4.5), pt(26.0, 5.0)], &circle));
        assert!(f("F", &[pt(24.0, 0.0), pt(36.0, 0.0)], &circle));
        assert!(!f("F", &[pt(60.0, -1.0), pt(60.0, -4.0)], &arc));
        assert!(f("F", &[pt(60.0, 1.0), pt(60.0, 6.0)], &arc));
        assert!(f("F", &[pt(5.0, 2.0), pt(5.0, 8.0)], &bulged));
        assert!(!f("F", &[pt(5.0, -2.0), pt(5.0, -8.0)], &bulged));

        // Crossing polygon inside a circle touches no part of it.
        assert!(!f("CP", &[pt(28.0, -2.0), pt(32.0, -2.0), pt(32.0, 2.0), pt(28.0, 2.0)], &circle));
        assert!(f("CP", &[pt(6.0, 4.0), pt(9.0, 4.0), pt(9.0, 6.0), pt(6.0, 6.0)], &line));
        assert!(!f("C", &[pt(55.0, -4.0), pt(65.0, -1.0)], &arc));

        // Window polygon: a notch that cuts the line leaves it out.
        let square = [pt(-1.0, -1.0), pt(11.0, -1.0), pt(11.0, 11.0), pt(-1.0, 11.0)];
        let notched = [pt(-1.0, -1.0), pt(11.0, -1.0), pt(0.5, 5.0), pt(11.0, 11.0), pt(-1.0, 11.0)];
        assert!(f("WP", &square, &line));
        assert!(!f("WP", &notched, &line));

        // Two points without a mode are a window, whichever way they are given.
        assert!(f("", &[pt(11.0, 11.0), pt(-1.0, -1.0)], &line));
        assert!(!f("", &[pt(36.0, 6.0), pt(26.0, -1.0)], &circle));
    }

    #[test]
    fn test_two_point_box_spatial_check() {
        let line_bbox = Some([10.0, 10.0, 20.0, 20.0]);

        // Left-to-right window: (0,0) to (30,30) contains the line
        assert!(check_spatial("", Some(&[[0.0, 0.0, 0.0], [30.0, 30.0, 0.0]]), line_bbox));
        // Left-to-right window: (0,0) to (15,15) only partially covers it -> should not match window
        assert!(!check_spatial("", Some(&[[0.0, 0.0, 0.0], [15.0, 15.0, 0.0]]), line_bbox));

        // Right-to-left crossing: (15,15) to (0,0) intersects the line -> should match crossing
        assert!(check_spatial("", Some(&[[15.0, 15.0, 0.0], [0.0, 0.0, 0.0]]), line_bbox));
        // Right-to-left crossing: (100,100) to (50,50) does not touch the line
        assert!(!check_spatial("", Some(&[[100.0, 100.0, 0.0], [50.0, 50.0, 0.0]]), line_bbox));
    }

    #[test]
    fn test_dxf_filter_relational_and_bitwise() {
        let elist = vec![
            (0, DxfValue::Str("LINE".into())),
            (8, DxfValue::Str("WALLS".into())),
            (70, DxfValue::Int(5)), // binary 101: bit 1 and bit 4 set
            (10, DxfValue::Point([10.0, 20.0, 0.0])),
            (40, DxfValue::Real(12.5)),
        ];

        // 1. Inequality <>
        let filt_neq = vec![(-4, DxfValue::Str("<>".into())), (0, DxfValue::Str("CIRCLE".into()))];
        assert!(eval_dxf_filter(&elist, &filt_neq));

        let filt_neq_fail = vec![(-4, DxfValue::Str("<>".into())), (0, DxfValue::Str("LINE".into()))];
        assert!(!eval_dxf_filter(&elist, &filt_neq_fail));

        // 2. Bitwise & (mask test: 5 & 1 != 0, 5 & 2 == 0)
        let filt_bit1 = vec![(-4, DxfValue::Str("&".into())), (70, DxfValue::Int(1))];
        assert!(eval_dxf_filter(&elist, &filt_bit1));

        let filt_bit2 = vec![(-4, DxfValue::Str("&".into())), (70, DxfValue::Int(2))];
        assert!(!eval_dxf_filter(&elist, &filt_bit2));

        // 3. Bitwise &= (exact mask: 5 & 5 == 5, 5 & 7 != 7)
        let filt_mask_exact = vec![(-4, DxfValue::Str("&=".into())), (70, DxfValue::Int(5))];
        assert!(eval_dxf_filter(&elist, &filt_mask_exact));

        let filt_mask_over = vec![(-4, DxfValue::Str("&=".into())), (70, DxfValue::Int(7))];
        assert!(!eval_dxf_filter(&elist, &filt_mask_over));

        // 4. Multi-component 3D coordinate operator ">,>,*"
        let filt_pt_gt = vec![(-4, DxfValue::Str(">,>,*".into())), (10, DxfValue::Point([5.0, 15.0, 100.0]))];
        assert!(eval_dxf_filter(&elist, &filt_pt_gt));

        let filt_pt_fail = vec![(-4, DxfValue::Str(">,>,*".into())), (10, DxfValue::Point([15.0, 15.0, 100.0]))];
        assert!(!eval_dxf_filter(&elist, &filt_pt_fail));
    }

    #[test]
    fn test_lisp_to_dxf_skips_nil_entries() {
        let val = lisp_core::parser::parse_one(r#"((0 . "LWPOLYLINE") (8 . "0") nil (70 . 1) nil)"#)
            .expect("parse");
        let records = lisp_to_dxf(&val).expect("nil entries in DXF lists should be skipped");
        assert_eq!(records.len(), 3);
        assert_eq!(records[0], (0, DxfValue::Str("LWPOLYLINE".into())));
        assert_eq!(records[1], (8, DxfValue::Str("0".into())));
        assert_eq!(records[2], (70, DxfValue::Int(1)));
    }
}
