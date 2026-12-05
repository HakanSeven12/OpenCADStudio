//! Layouts from LISP: the block that holds a layout's entities, a page setup copied from
//! another layout, and entities copied into a layout (`vla-CopyObjects`).

use ocs_plugin_api::host::document::objects::{Layout, ObjectType};
use ocs_plugin_api::host::{Document as CadDocument, EntityType, Handle, TableOperation};

fn layout<'a>(doc: &'a CadDocument, name: &str) -> Option<&'a Layout> {
    (doc.objects.values().find_map(|object| match object {
        ObjectType::Layout(l) if l.name.eq_ignore_ascii_case(name) => Some(l),
        _ => None,
    })).map(|b| &**b)
}

fn record_name(doc: &CadDocument, handle: Handle) -> Option<String> {
    doc.block_records
        .iter()
        .find(|r| r.handle == handle)
        .map(|r| r.name.clone())
}

/// Name of the block holding the entities of layout `name`.
pub(super) fn block_name(doc: &CadDocument, name: &str) -> Option<String> {
    let l = layout(doc, name)?;
    if !l.block_record.is_null() {
        if let Some(found) = record_name(doc, l.block_record) {
            return Some(found);
        }
    }
    name.eq_ignore_ascii_case("Model")
        .then(|| "*Model_Space".to_string())
}

/// The change that gives layout `to` the sheet size, rotation and plot scale of `from`.
pub(super) fn page_setup(
    doc: &CadDocument,
    from: &str,
    to: &str,
) -> Result<TableOperation, String> {
    let source = layout(doc, from).ok_or_else(|| format!("Layout '{from}' not found"))?;
    let target = layout(doc, to).ok_or_else(|| format!("Layout '{to}' not found"))?;
    let size = (source.paper_width > 0.0 && source.paper_height > 0.0)
        .then_some([source.paper_width, source.paper_height]);
    let rotation = u16::try_from(source.plot_rotation)
        .ok()
        .filter(|r| *r <= 3)
        .map(|r| r * 90);
    let scale = (source.plot_scale_numerator > 0.0 && source.plot_scale_denominator > 0.0)
        .then_some([source.plot_scale_numerator, source.plot_scale_denominator]);
    Ok(TableOperation::LayoutSetPage {
        name: target.name.clone(),
        paper_size: size,
        rotation,
        scale,
    })
}

fn sheet_viewport(doc: &CadDocument, block: Handle) -> Option<Handle> {
    doc.entities().find_map(|e| match e {
        EntityType::Viewport(vp) if vp.common.owner_handle == block && vp.id == 1 => {
            Some(vp.common.handle)
        }
        _ => None,
    })
}

/// What to do for one object of `vla-CopyObjects` into the layout whose block is `block`.
pub(super) enum Copy {
    /// Add this entity.
    Add(Box<EntityType>),
    /// The sheet's own viewport: every layout has one, the copy is the target's.
    Existing(u64),
}

pub(super) fn copy(doc: &CadDocument, handle: u64, block: &str) -> Result<Copy, String> {
    let record = doc
        .block_records
        .iter()
        .find(|r| r.name.eq_ignore_ascii_case(block))
        .ok_or_else(|| format!("Block '{block}' not found"))?
        .handle;
    let source = doc
        .get_entity(Handle::new(handle))
        .ok_or_else(|| format!("Object {handle:X} not found"))?;
    if let EntityType::Viewport(vp) = source {
        if vp.id == 1 {
            return sheet_viewport(doc, record)
                .map(|h| Copy::Existing(h.value()))
                .ok_or_else(|| format!("Layout block '{block}' has no sheet viewport"));
        }
    }
    let mut entity = source.clone();
    entity.common_mut().handle = Handle::NULL;
    entity.common_mut().owner_handle = record;
    if let EntityType::Viewport(vp) = &mut entity {
        // One past the largest number on the target layout, as a new viewport gets.
        let largest = doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Viewport(v) if v.common.owner_handle == record => Some(v.id),
                _ => None,
            })
            .max()
            .unwrap_or(1);
        vp.id = (largest + 1).max(2);
    }
    if let EntityType::Insert(insert) = &mut entity {
        for attribute in &mut insert.attributes {
            attribute.common.handle = Handle::NULL;
            attribute.common.owner_handle = Handle::NULL;
        }
        insert.seqend_handle = None;
    }
    Ok(Copy::Add(Box::new(entity)))
}
