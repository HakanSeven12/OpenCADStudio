//! MULTILEADER in `entget` / `entmake` / `entmod`.
//!
//! Group 172 is the content type (0 none, 1 block, 2 text, 3 tolerance), 304 the
//! text, 344 the block record of block content and 10 the content's base point
//! (or leader vertices in `entmake`: arrow point(s) followed by elbow/landing point).
//! Each attribute of the block content is a 330 (its attribute definition), then
//! 177 (index), 44 (width) and 302 (text), as in DXF.

use super::{dxf_to_f64, dxf_to_i64};
use lisp_cad::bridge::DxfValue;
use ocs_plugin_api::host::codec::entities::{BlockAttribute, LeaderContentType, MultiLeader};
use ocs_plugin_api::host::codec::types::Vector3;
use ocs_plugin_api::host::Handle;

/// Builds a text MULTILEADER from an `entmake` list.
///
/// Accepts leader vertices in repeated group 10 entries (`[arrow, ..., elbow]`, at least 2 points),
/// text in group 304 (or group 1), and optional `40` text height, `42` arrowhead size,
/// `44` dogleg length, `45` scale factor.
pub(super) fn from_elist(elist: &[(i16, DxfValue)]) -> Result<MultiLeader, String> {
    let pts: Vec<Vector3> = elist
        .iter()
        .filter_map(|(c, v)| match v {
            DxfValue::Point(p) if *c == 10 => Some(Vector3::new(p[0], p[1], p[2])),
            _ => None,
        })
        .collect();
    if pts.len() < 2 {
        return Err("MULTILEADER needs at least 2 points (group 10: arrow ... landing)".into());
    }
    for p in &pts {
        if !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite()) {
            return Err("MULTILEADER points must be finite".into());
        }
    }
    let text = elist
        .iter()
        .find_map(|(c, v)| match v {
            DxfValue::Str(s) if *c == 304 => Some(s.clone()),
            _ => None,
        })
        .or_else(|| {
            elist.iter().find_map(|(c, v)| match v {
                DxfValue::Str(s) if *c == 1 => Some(s.clone()),
                _ => None,
            })
        })
        .unwrap_or_default();
    let real = |code: i16| {
        elist
            .iter()
            .find(|(c, _)| *c == code)
            .and_then(|(_, v)| dxf_to_f64(v))
    };

    let arrow_pt = pts[0];
    let elbow_pt = *pts.last().expect("validated len >= 2");
    let leader_vertices = pts[..pts.len() - 1].to_vec();
    let mut ml = MultiLeader::with_text(&text, elbow_pt, leader_vertices);
    ml.text_height = real(40).unwrap_or(2.5);
    ml.arrowhead_size = real(42).unwrap_or(2.5);
    ml.dogleg_length = real(44).unwrap_or(2.5);
    let scale = real(45).unwrap_or(1.0);
    if !ml.text_height.is_finite() || ml.text_height <= 0.0 {
        return Err("MULTILEADER text height (group 40) must be positive".into());
    }
    if !ml.arrowhead_size.is_finite() || ml.arrowhead_size < 0.0 {
        return Err("MULTILEADER arrowhead size (group 42) must be non-negative".into());
    }
    if !ml.dogleg_length.is_finite() || ml.dogleg_length < 0.0 {
        return Err("MULTILEADER dogleg length (group 44) must be non-negative".into());
    }
    if !scale.is_finite() || scale <= 0.0 {
        return Err("MULTILEADER scale (group 45) must be positive".into());
    }
    ml.scale_factor = scale;
    ml.context.scale_factor = scale;
    ml.context.text_height = ml.text_height * scale;
    ml.context.arrowhead_size = ml.arrowhead_size * scale;
    let landing_distance = ml.dogleg_length * scale;
    let sign = if elbow_pt.x >= arrow_pt.x { 1.0 } else { -1.0 };
    if let Some(root) = ml.context.leader_roots.first_mut() {
        root.direction = Vector3::new(sign, 0.0, 0.0);
        root.connection_point = elbow_pt;
        root.landing_distance = landing_distance;
    }
    let base = Vector3::new(elbow_pt.x + sign * landing_distance, elbow_pt.y, elbow_pt.z);
    ml.context.content_base_point = base;
    ml.context.text_location = Vector3::new(
        base.x + sign * ml.context.landing_gap,
        base.y,
        base.z,
    );
    if let Some(ct) = elist.iter().find(|(c, _)| *c == 172).and_then(|(_, v)| dxf_to_i64(v)) {
        if ct == 0 {
            ml.content_type = LeaderContentType::None;
            ml.context.has_text_contents = false;
            ml.context.has_block_contents = false;
        }
    }
    Ok(ml)
}

pub(super) fn push_groups(ml: &MultiLeader, list: &mut Vec<(i16, DxfValue)>) {
    let base = ml.context.content_base_point;
    list.push((10, DxfValue::Point([base.x, base.y, base.z])));
    list.push((40, DxfValue::Real(ml.text_height)));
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
            (40, v) => {
                if let Some(h) = dxf_to_f64(v) {
                    if h.is_finite() && h > 0.0 {
                        ml.text_height = h;
                        ml.context.text_height = h * ml.scale_factor;
                    }
                }
            }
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
