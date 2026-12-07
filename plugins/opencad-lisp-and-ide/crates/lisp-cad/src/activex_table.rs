//! The TABLE object behind the `vla-` functions: argument checks here, the
//! table itself in the host ([`CadBridge::table_edit`], [`CadBridge::table_get`]).

use std::cell::RefCell;
use std::rc::Rc;

use lisp_core::{Env, LispError, Symbol, Value};

use crate::activex::{pt_to_lisp, val_to_f64, val_to_point};
use crate::bridge::{CadBridge, DxfValue, TableEdit, TableQuery};

pub(crate) const DXF_NAME: &str = "ACAD_TABLE";

/// Methods that need the table's geometry, which its `entget` list does not hold.
const UNSUPPORTED: [&str; 6] = ["COPY", "ROTATE", "SCALEENTITY", "MIRROR", "TRANSFORMBY", "GETBOUNDINGBOX"];

const METHODS: [&str; 18] = [
    "HITTEST",
    "SETTEXT",
    "GETTEXT",
    "SETROWHEIGHT",
    "GETROWHEIGHT",
    "SETCOLUMNWIDTH",
    "GETCOLUMNWIDTH",
    "SETCELLTEXTHEIGHT",
    "SETCELLTEXTSTYLE",
    "SETCELLALIGNMENT",
    "GETCELLALIGNMENT",
    "MERGECELLS",
    "UNMERGECELLS",
    "SETTEXTSTYLE",
    "GETTEXTSTYLE",
    "SETTEXTHEIGHT",
    "GETTEXTHEIGHT",
    "RECOMPUTETABLEBLOCK",
];

fn count(args: &[Value], n: usize, expected: &'static str) -> Result<(), LispError> {
    if args.len() == n {
        Ok(())
    } else {
        Err(LispError::WrongArgCount { expected, actual: args.len() })
    }
}

fn index(val: &Value) -> Result<usize, LispError> {
    match val {
        Value::Int(n) if *n >= 0 => Ok(*n as usize),
        other => Err(LispError::TypeError {
            expected: "row or column number from 0",
            actual: other.to_string(),
        }),
    }
}

fn positive(val: &Value) -> Result<f64, LispError> {
    let n = val_to_f64(val)?;
    if n.is_finite() && n > 0.0 {
        Ok(n)
    } else {
        Err(LispError::TypeError { expected: "positive number", actual: val.to_string() })
    }
}

fn margin(val: &Value) -> Result<f64, LispError> {
    let n = val_to_f64(val)?;
    if n.is_finite() && n >= 0.0 {
        Ok(n)
    } else {
        Err(LispError::TypeError { expected: "number from 0", actual: val.to_string() })
    }
}

fn string(val: &Value) -> Result<String, LispError> {
    match val {
        Value::Str(s) => Ok(s.clone()),
        other => Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
    }
}

fn row_kinds(val: &Value) -> Result<i64, LispError> {
    match val {
        Value::Int(n) if (1..=7).contains(n) => Ok(*n),
        other => Err(LispError::TypeError {
            expected: "row type (1 data, 2 title, 4 header, or a sum)",
            actual: other.to_string(),
        }),
    }
}

fn get(br: &dyn CadBridge, handle: u64, query: TableQuery) -> Result<Value, LispError> {
    Ok(match br.table_get(handle, query).map_err(LispError::Cad)? {
        DxfValue::Int(n) => Value::Int(n),
        DxfValue::Real(r) => Value::Real(r),
        DxfValue::Str(s) => Value::Str(s),
        DxfValue::Point(p) => pt_to_lisp(p),
        _ => Value::Nil,
    })
}

/// `(vla-AddTable space point rows columns row-height column-width)`
pub(crate) fn add_table(br: &mut dyn CadBridge, args: &[Value]) -> Result<Value, LispError> {
    count(args, 5, "5 (insertion-pt rows columns row-height column-width)")?;
    let point = val_to_point(&args[0])?;
    let (rows, cols) = (index(&args[1])?, index(&args[2])?);
    if rows == 0 || cols == 0 {
        return Err(LispError::Cad("a table needs at least one row and one column".into()));
    }
    let h = br
        .table_make(point, rows, cols, positive(&args[3])?, positive(&args[4])?)
        .map_err(LispError::Cad)?;
    Ok(Value::VlaObject(h))
}

/// `None`: a method every entity has.
pub(crate) fn invoke(
    br: &mut dyn CadBridge,
    handle: u64,
    method: &str,
    args: &[Value],
    env_rc: &mut Rc<RefCell<Env>>,
) -> Option<Result<Value, LispError>> {
    if UNSUPPORTED.contains(&method) {
        return Some(Err(LispError::Cad(format!(
            "ActiveX method '{method}' is not supported on AcDbTable"
        ))));
    }
    if method == "HITTEST" {
        return Some(hit_test(br, handle, args, env_rc));
    }
    METHODS.contains(&method).then(|| table_method(br, handle, method, args))
}

/// `(vla-HitTest table point view-direction 'row 'column)`: whether a cell lies under
/// `point`, and if so its row and column in the two variables. The point is seen along
/// the table's normal, so the view direction is checked but not used: a plan view of a
/// table in its own plane is the case the routines need.
fn hit_test(
    br: &dyn CadBridge,
    handle: u64,
    args: &[Value],
    env_rc: &mut Rc<RefCell<Env>>,
) -> Result<Value, LispError> {
    count(args, 4, "4 (point view-direction 'row 'column)")?;
    let point = val_to_point(&args[0])?;
    val_to_point(&args[1])?;
    let row_sym = out_symbol(&args[2], "output variable symbol for the row")?;
    let col_sym = out_symbol(&args[3], "output variable symbol for the column")?;
    let hit = br.table_hit_test(handle, point).map_err(LispError::Cad)?;
    if let Some((row, col)) = hit {
        Env::setq(env_rc, row_sym, Value::Int(row as i64));
        Env::setq(env_rc, col_sym, Value::Int(col as i64));
    }
    Ok(Value::Sym(Symbol::new(if hit.is_some() { ":VLAX-TRUE" } else { ":VLAX-FALSE" })))
}

fn out_symbol(val: &Value, what: &'static str) -> Result<Symbol, LispError> {
    match val {
        Value::Sym(s) => Ok(s.clone()),
        Value::Str(s) => Ok(Symbol::new(s)),
        other => Err(LispError::TypeError { expected: what, actual: other.to_string() }),
    }
}

fn table_method(br: &mut dyn CadBridge, handle: u64, method: &str, args: &[Value]) -> Result<Value, LispError> {
    let edit = match method {
        // The host draws a table from its cells: there is no block to bring up to date.
        "RECOMPUTETABLEBLOCK" => return Ok(Value::Nil),
        "GETTEXT" => {
            count(args, 2, "2 (row column)")?;
            let query = TableQuery::Text { row: index(&args[0])?, col: index(&args[1])? };
            return get(br, handle, query);
        }
        "GETCELLALIGNMENT" => {
            count(args, 2, "2 (row column)")?;
            let query = TableQuery::CellAlignment { row: index(&args[0])?, col: index(&args[1])? };
            return get(br, handle, query);
        }
        "GETROWHEIGHT" => {
            count(args, 1, "1 (row)")?;
            return get(br, handle, TableQuery::RowHeight(index(&args[0])?));
        }
        "GETCOLUMNWIDTH" => {
            count(args, 1, "1 (column)")?;
            return get(br, handle, TableQuery::ColumnWidth(index(&args[0])?));
        }
        "GETTEXTSTYLE" => {
            count(args, 1, "1 (row-type)")?;
            return get(br, handle, TableQuery::KindTextStyle(row_kinds(&args[0])?));
        }
        "GETTEXTHEIGHT" => {
            count(args, 1, "1 (row-type)")?;
            return get(br, handle, TableQuery::KindTextHeight(row_kinds(&args[0])?));
        }
        "SETTEXT" => {
            count(args, 3, "3 (row column text)")?;
            TableEdit::Text { row: index(&args[0])?, col: index(&args[1])?, text: string(&args[2])? }
        }
        "SETROWHEIGHT" => {
            count(args, 2, "2 (row height)")?;
            TableEdit::RowHeight { row: index(&args[0])?, height: positive(&args[1])? }
        }
        "SETCOLUMNWIDTH" => {
            count(args, 2, "2 (column width)")?;
            TableEdit::ColumnWidth { col: index(&args[0])?, width: positive(&args[1])? }
        }
        "SETCELLTEXTHEIGHT" => {
            count(args, 3, "3 (row column height)")?;
            TableEdit::CellTextHeight {
                row: index(&args[0])?,
                col: index(&args[1])?,
                height: positive(&args[2])?,
            }
        }
        "SETCELLTEXTSTYLE" => {
            count(args, 3, "3 (row column style)")?;
            TableEdit::CellTextStyle { row: index(&args[0])?, col: index(&args[1])?, name: string(&args[2])? }
        }
        "SETCELLALIGNMENT" => {
            count(args, 3, "3 (row column alignment)")?;
            let alignment = match &args[2] {
                Value::Int(n) if (1..=9).contains(n) => *n as i32,
                other => {
                    return Err(LispError::TypeError { expected: "alignment 1-9", actual: other.to_string() })
                }
            };
            TableEdit::CellAlignment { row: index(&args[0])?, col: index(&args[1])?, alignment }
        }
        "MERGECELLS" | "UNMERGECELLS" => {
            count(args, 4, "4 (min-row max-row min-column max-column)")?;
            let (min_row, max_row) = (index(&args[0])?, index(&args[1])?);
            let (min_col, max_col) = (index(&args[2])?, index(&args[3])?);
            if method == "MERGECELLS" {
                TableEdit::Merge { min_row, max_row, min_col, max_col }
            } else {
                TableEdit::Unmerge { min_row, max_row, min_col, max_col }
            }
        }
        "SETTEXTSTYLE" => {
            count(args, 2, "2 (row-types style)")?;
            TableEdit::KindTextStyle { rows: row_kinds(&args[0])?, name: string(&args[1])? }
        }
        _ => {
            count(args, 2, "2 (row-types height)")?;
            TableEdit::KindTextHeight { rows: row_kinds(&args[0])?, height: positive(&args[1])? }
        }
    };
    br.table_edit(handle, &edit).map_err(LispError::Cad)?;
    Ok(Value::Nil)
}

/// `None`: a property every entity has.
pub(crate) fn get_property(br: &dyn CadBridge, handle: u64, prop: &str) -> Option<Result<Value, LispError>> {
    let query = match prop {
        "ROWS" => TableQuery::Rows,
        "COLUMNS" => TableQuery::Columns,
        "WIDTH" => TableQuery::Width,
        "HEIGHT" => TableQuery::Height,
        "HORZCELLMARGIN" => TableQuery::HorzMargin,
        "VERTCELLMARGIN" => TableQuery::VertMargin,
        "STYLENAME" => TableQuery::Style,
        "INSERTIONPOINT" => TableQuery::InsertionPoint,
        // Every change is drawn at once, so this is never on.
        "REGENERATETABLESUPPRESSED" => return Some(Ok(Value::Sym(lisp_core::Symbol::new(":VLAX-FALSE")))),
        _ => return None,
    };
    Some(get(br, handle, query))
}

/// `None`: a property every entity has.
pub(crate) fn put_property(
    br: &mut dyn CadBridge,
    handle: u64,
    prop: &str,
    val: &Value,
) -> Option<Result<Value, LispError>> {
    let edit = match prop {
        "HORZCELLMARGIN" => margin(val).map(TableEdit::HorzMargin),
        "VERTCELLMARGIN" => margin(val).map(TableEdit::VertMargin),
        "STYLENAME" => string(val).map(TableEdit::Style),
        "INSERTIONPOINT" => val_to_point(val).map(TableEdit::InsertionPoint),
        "REGENERATETABLESUPPRESSED" => return Some(Ok(Value::Nil)),
        _ => return None,
    };
    Some(edit.and_then(|edit| {
        br.table_edit(handle, &edit).map_err(LispError::Cad)?;
        Ok(Value::Nil)
    }))
}

pub(crate) fn has_property(prop: &str, check_writable: bool) -> bool {
    matches!(
        prop,
        "HORZCELLMARGIN" | "VERTCELLMARGIN" | "STYLENAME" | "INSERTIONPOINT" | "REGENERATETABLESUPPRESSED"
    ) || (!check_writable && matches!(prop, "ROWS" | "COLUMNS" | "WIDTH" | "HEIGHT"))
}

/// `None`: ask the common entity methods.
pub(crate) fn has_method(method: &str) -> Option<bool> {
    if UNSUPPORTED.contains(&method) {
        return Some(false);
    }
    METHODS.contains(&method).then_some(true)
}
