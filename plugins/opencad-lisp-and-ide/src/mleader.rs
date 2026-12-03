//! MULTILEADER in `entget` / `entmod`: the content, not the leader lines.
//!
//! Group 172 is the content type (0 none, 1 block, 2 text, 3 tolerance), 304 the
//! text, 344 the block record of block content and 10 the content's base point.
//! Each attribute of the block content is a 330 (its attribute definition), then
//! 177 (index), 44 (width) and 302 (text), as in DXF.

use lisp_cad::bridge::DxfValue;
use ocs_plugin_api::host::codec::entities::{BlockAttribute, LeaderContentType, MultiLeader};
use ocs_plugin_api::host::Handle;

pub(super) fn push_groups(ml: &MultiLeader, list: &mut Vec<(i16, DxfValue)>) {
    let base = ml.context.content_base_point;
    list.push((10, DxfValue::Point([base.x, base.y, base.z])));
    list.push((172, DxfValue::Int(ml.content_type as i64)));
    if let Some(text) = ml.text() {
        list.push((304, DxfValue::Str(text.to_owned())));
    }
    if ml.content_type == LeaderContentType::Block {
        if let Some(block) = ml.block_content_handle.or(ml.context.block_content_handle) {
            list.push((344, DxfValue::Handle(block.value())));
        }
        for attribute in &ml.block_attributes {
            let definition = attribute
                .attribute_definition_handle
                .map_or(0, |h| h.value());
            list.push((330, DxfValue::Handle(definition)));
            list.push((177, DxfValue::Int(i64::from(attribute.index))));
            list.push((44, DxfValue::Real(attribute.width)));
            list.push((302, DxfValue::Str(attribute.text.clone())));
        }
    }
}

/// `entmod`: the text (304) and the attribute values. A list without 177 leaves
/// the attributes as they are.
pub(super) fn apply(ml: &mut MultiLeader, elist: &[(i16, DxfValue)]) {
    let mut attributes: Option<Vec<BlockAttribute>> = None;
    for (i, (code, value)) in elist.iter().enumerate() {
        match (*code, value) {
            (304, DxfValue::Str(text)) => ml.set_text(text),
            (177, value) => {
                let definition = match i.checked_sub(1).map(|p| &elist[p]) {
                    Some((330, DxfValue::Handle(h))) if *h != 0 => Some(Handle::new(*h)),
                    _ => None,
                };
                let mut attribute = BlockAttribute::new("");
                attribute.attribute_definition_handle = definition;
                attribute.index = match value {
                    DxfValue::Int(n) => *n as i16,
                    _ => 0,
                };
                attributes.get_or_insert_with(Vec::new).push(attribute);
            }
            (44, DxfValue::Real(width)) => {
                if let Some(last) = attributes.as_mut().and_then(|a| a.last_mut()) {
                    last.width = *width;
                }
            }
            (302, DxfValue::Str(text)) => {
                if let Some(last) = attributes.as_mut().and_then(|a| a.last_mut()) {
                    last.text = text.clone();
                }
            }
            _ => {}
        }
    }
    if let Some(attributes) = attributes {
        ml.block_attributes = attributes;
    }
}
