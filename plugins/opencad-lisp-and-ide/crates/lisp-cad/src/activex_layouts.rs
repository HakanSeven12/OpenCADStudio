//! Making and copying layouts behind the `vla-` functions: `Add` on the layouts collection,
//! `Block` and `CopyFrom` of a layout, and `CopyObjects` of the document.

use lisp_core::{LispError, Value};

use crate::activex::{intern_table_item, lookup_table_item, TableItemKind};
use crate::bridge::CadBridge;

fn count(extra: &[Value], n: usize, expected: &'static str) -> Result<(), LispError> {
    if extra.len() == n {
        Ok(())
    } else {
        Err(LispError::WrongArgCount {
            expected,
            actual: extra.len(),
        })
    }
}

fn item_of(val: &Value, kind: TableItemKind, what: &str) -> Result<String, LispError> {
    match val {
        Value::VlaObject(h) => lookup_table_item(*h)
            .filter(|item| item.kind == kind)
            .map(|item| item.name)
            .ok_or_else(|| LispError::Cad(format!("{val} is not {what}"))),
        other => Err(LispError::TypeError {
            expected: "VLA-object",
            actual: other.to_string(),
        }),
    }
}

/// `(vla-Add layouts name)`: a new empty paper-space layout, the last tab.
pub(crate) fn add(br: &mut dyn CadBridge, extra: &[Value]) -> Result<Value, LispError> {
    count(extra, 1, "1 (name)")?;
    let name = match &extra[0] {
        Value::Str(s) => s.trim().to_string(),
        other => {
            return Err(LispError::TypeError {
                expected: "string",
                actual: other.to_string(),
            })
        }
    };
    if crate::activex::all_layout_names(br)
        .iter()
        .any(|n| n.eq_ignore_ascii_case(&name))
    {
        return Err(LispError::Cad(format!("Layout '{name}' already exists")));
    }
    br.add_layout(&name).map_err(LispError::Cad)?;
    Ok(Value::VlaObject(intern_table_item(
        TableItemKind::Layout,
        &name,
    )))
}

/// `(vla-get-Block layout)`: the block holding the layout's entities.
pub(crate) fn block(br: &dyn CadBridge, layout: &str) -> Result<Value, LispError> {
    let name = br
        .layout_block_name(layout)
        .ok_or_else(|| LispError::Cad(format!("Layout '{layout}' not found")))?;
    Ok(Value::VlaObject(intern_table_item(
        TableItemKind::Block,
        &name,
    )))
}

/// `(vla-CopyFrom layout other)`: the page setup of `other`.
pub(crate) fn copy_from(
    br: &mut dyn CadBridge,
    layout: &str,
    extra: &[Value],
) -> Result<Value, LispError> {
    count(extra, 1, "1 (layout)")?;
    let from = item_of(&extra[0], TableItemKind::Layout, "a layout")?;
    if layout.eq_ignore_ascii_case("Model") || from.eq_ignore_ascii_case("Model") {
        return Err(LispError::Cad(
            "CopyFrom copies between paper-space layouts".into(),
        ));
    }
    br.copy_page_setup(&from, layout).map_err(LispError::Cad)?;
    Ok(Value::Nil)
}

/// `(vla-CopyObjects doc objects owner [id-pairs])`: copies of the objects in the layout
/// whose block is `owner`, in a safearray.
pub(crate) fn copy_objects(br: &mut dyn CadBridge, extra: &[Value]) -> Result<Value, LispError> {
    if !(2..=3).contains(&extra.len()) {
        return Err(LispError::WrongArgCount {
            expected: "2 or 3 (objects owner [id-pairs])",
            actual: extra.len(),
        });
    }
    let objects = match &extra[0] {
        Value::SafeArray(a) => a.items.borrow().clone(),
        Value::VlaObject(_) => vec![extra[0].clone()],
        other => other.to_vec().ok_or_else(|| LispError::TypeError {
            expected: "array of objects",
            actual: other.to_string(),
        })?,
    };
    let owner = match &extra[1] {
        Value::VlaObject(crate::activex::VLA_MODELSPACE) => br
            .layout_block_name("Model")
            .ok_or_else(|| LispError::Cad("model space not found".into()))?,
        other => item_of(other, TableItemKind::Block, "a block")?,
    };
    let is_layout_block = crate::activex::all_layout_names(br).iter().any(|l| {
        br.layout_block_name(l)
            .is_some_and(|b| b.eq_ignore_ascii_case(&owner))
    });
    if !is_layout_block {
        return Err(LispError::Cad(format!(
            "CopyObjects copies into model space or a layout, not into block '{owner}'"
        )));
    }
    let mut copies = Vec::with_capacity(objects.len());
    for object in &objects {
        let Value::VlaObject(h) = object else {
            return Err(LispError::TypeError {
                expected: "VLA-object",
                actual: object.to_string(),
            });
        };
        let copy = br
            .copy_entity_to_layout_block(*h, &owner)
            .map_err(LispError::Cad)?;
        copies.push(Value::VlaObject(copy));
    }
    Ok(lisp_core::SafeArray::from_items(9, copies))
}
