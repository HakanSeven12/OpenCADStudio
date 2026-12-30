//! What a copy or a paste fixes up in the drawing after the objects land:
//! associations, reactors and clips pointing at the copies, and a
//! dimension's picture placement.

use crate::entities::dimension::dimension_picture_placement;
use document::objects::{KnownXRecordKind, XRecordValue};
use document::{EntityType, Handle};

/// A duplicated associative hatch must follow the duplicated boundary, not the
/// source one — otherwise editing the source regenerates the duplicate onto
/// the source's outline and it seems to vanish. A path whose boundary was not
/// duplicated along loses its association. `handle_map` maps source handles
/// to their duplicates (COPY and paste both build one). (#1370)
pub fn remap_hatch_associations(
    doc: &mut document::Document,
    handle_map: &rustc_hash::FxHashMap<Handle, Handle>,
) -> bool {
    let mut touched = false;
    for &copy in handle_map.values() {
        let Some(EntityType::Hatch(hatch)) = doc.get_entity_mut(copy) else {
            continue;
        };
        if !hatch.is_associative {
            continue;
        }
        for path in &mut hatch.paths {
            if path
                .boundary_handles
                .iter()
                .all(|source| handle_map.contains_key(source))
            {
                for source in &mut path.boundary_handles {
                    *source = handle_map[source];
                }
            } else {
                path.boundary_handles.clear();
                path.flags.set_external(false);
            }
        }
        hatch.is_associative = hatch
            .paths
            .iter()
            .any(|path| !path.boundary_handles.is_empty());
        touched = true;
    }
    touched
}

/// A duplicated leader points at the duplicate of its text, never at the source's:
/// erasing the one would take the other along. One whose text was not duplicated
/// with it stands alone.
pub fn remap_leader_annotations(
    document: &mut document::Document,
    handle_map: &rustc_hash::FxHashMap<Handle, Handle>,
) {
    for &copy in handle_map.values() {
        if let Some(EntityType::Leader(leader)) = document.get_entity_mut(copy) {
            leader.annotation_handle =
                handle_map.get(&leader.annotation_handle).copied().unwrap_or(Handle::NULL);
        }
    }
}

/// A copy reacts only to what was copied with it: each reactor of the source
/// that maps to a copy follows it there, and the rest (the source's dimension
/// association, group, associative hatch) are dropped. The association and
/// group copies add their own reactors afterwards.
pub fn remap_copied_reactors(
    document: &mut document::Document,
    handle_map: &rustc_hash::FxHashMap<Handle, Handle>,
) {
    for &copy in handle_map.values() {
        let Some(entity) = document.get_entity_mut(copy) else {
            continue;
        };
        if entity.common().reactors.is_empty() {
            continue;
        }
        let reactors = &mut entity.common_mut().reactors;
        *reactors = reactors
            .iter()
            .filter_map(|reactor| handle_map.get(reactor).copied())
            .collect();
    }
}

/// A copied clipped viewport is clipped by the copy of its boundary when that
/// was copied with it, never by the source's boundary (which sits on the
/// source viewport and would clip the copy somewhere else). With
/// `drop_unmapped` (a paste, whose source handles may name anything in this
/// drawing) a viewport whose boundary did not come along loses its clip.
pub fn remap_copied_viewport_clips(
    document: &mut document::Document,
    handle_map: &rustc_hash::FxHashMap<Handle, Handle>,
    drop_unmapped: bool,
) {
    for &copy in handle_map.values() {
        let Some(EntityType::Viewport(viewport)) = document.get_entity_mut(copy) else {
            continue;
        };
        if viewport.clip_boundary_handle.is_null() {
            continue;
        }
        if let Some(&boundary) = handle_map.get(&viewport.clip_boundary_handle) {
            viewport.clip_boundary_handle = boundary;
        } else if drop_unmapped {
            viewport.clip_boundary_handle = Handle::NULL;
            viewport.status.non_rectangular_clipping = false;
        }
    }
}

/// A dimension's picture placement as a world-space edit, or None when it is
/// the identity. Edits move the picture's sub-entities in world space, so a
/// placed picture has its placement folded into the subs and the dimension's
/// own placement cleared (`clear_dim_picture_placement`); a placement left on
/// the dimension would be applied again on top of the moved subs.
pub fn dim_picture_placement(
    entity: &EntityType,
) -> Option<crate::entities::transform::EntityTransform> {
    let EntityType::Dimension(d) = entity else {
        return None;
    };
    if d.base().block_name.trim().is_empty() {
        return None;
    }
    dimension_picture_placement(d.base()).map(crate::entities::transform::EntityTransform::Affine)
}

/// What a viewport can override on a layer, and the record of the layer that
/// holds it.
const VIEWPORT_OVERRIDES: [(KnownXRecordKind, &str); 4] = [
    (
        KnownXRecordKind::LayerViewportColorOverride,
        "ADSK_XREC_LAYER_COLOR_OVR",
    ),
    (
        KnownXRecordKind::LayerViewportLinetypeOverride,
        "ADSK_XREC_LAYER_LINETYPE_OVR",
    ),
    (
        KnownXRecordKind::LayerViewportLineweightOverride,
        "ADSK_XREC_LAYER_LINEWT_OVR",
    ),
    (
        KnownXRecordKind::LayerViewportAlphaOverride,
        "ADSK_XREC_LAYER_ALPHA_OVR",
    ),
];

/// A layer override of a copied viewport, by names that hold in any drawing.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ViewportOverride {
    /// The viewport in the source drawing.
    pub viewport: Handle,
    pub layer: String,
    pub kind: KnownXRecordKind,
    pub value: XRecordValue,
    /// The name of the linetype that `value` points to.
    pub linetype: Option<String>,
}

/// The layer overrides of the viewports among `entities`.
pub fn capture_viewport_overrides(
    document: &document::Document,
    entities: &[EntityType],
) -> Vec<ViewportOverride> {
    let viewports: rustc_hash::FxHashSet<Handle> = entities
        .iter()
        .filter(|entity| matches!(entity, EntityType::Viewport(_)))
        .map(|entity| entity.common().handle)
        .collect();
    let mut found = Vec::new();
    if viewports.is_empty() {
        return found;
    }
    for layer in document.layers.iter() {
        for (kind, _) in VIEWPORT_OVERRIDES {
            for (viewport, value) in document.layer_viewport_overrides(layer.handle, kind) {
                if !viewports.contains(&viewport) {
                    continue;
                }
                let linetype = value.as_handle().and_then(|handle| {
                    let mut linetypes = document.line_types.iter();
                    linetypes.find(|linetype| linetype.handle == handle)
                });
                found.push(ViewportOverride {
                    viewport,
                    layer: layer.name.clone(),
                    kind,
                    linetype: linetype.map(|linetype| linetype.name.clone()),
                    value,
                });
            }
        }
    }
    found
}

/// Gives the pasted viewports their overrides on the layers of the same names
/// here. `copies` maps a source handle to its copy. A layer or a linetype this
/// drawing lacks is left out.
pub fn paste_viewport_overrides(
    document: &mut document::Document,
    overrides: &[ViewportOverride],
    copies: &rustc_hash::FxHashMap<Handle, Handle>,
) {
    for one in overrides {
        let Some(&copy) = copies.get(&one.viewport) else {
            continue;
        };
        let Some(layer) = document.layers.get(&one.layer).map(|layer| layer.handle) else {
            continue;
        };
        let value = if one.kind == KnownXRecordKind::LayerViewportLinetypeOverride {
            let name = one.linetype.as_deref().unwrap_or_default();
            let Some(linetype) = document.line_types.get(name) else {
                continue;
            };
            XRecordValue::Handle(linetype.handle)
        } else {
            one.value.clone()
        };
        document.set_layer_viewport_override(layer, one.kind, copy, value);
    }
}

impl crate::Session {
    /// Give each copied viewport the layer overrides of its source: a layer
    /// keeps them under the viewport's handle, so a copy of the viewport alone
    /// shows the layers' own colours. `copies` pairs a source with its copy,
    /// both in this drawing.
    pub fn copy_viewport_layer_overrides(
        &mut self,
        copies: impl IntoIterator<Item = (Handle, Handle)>,
    ) {
        use document::objects::ObjectType;
        let copies: Vec<(Handle, Handle)> = copies
            .into_iter()
            .filter(|(_, copy)| {
                matches!(
                    self.document.get_entity(*copy),
                    Some(EntityType::Viewport(_))
                )
            })
            .collect();
        if copies.is_empty() {
            return;
        }
        let layers: Vec<Handle> = self
            .document
            .layers
            .iter()
            .map(|layer| layer.handle)
            .collect();
        for layer in layers {
            for (kind, key) in VIEWPORT_OVERRIDES {
                for (viewport, value) in self.document.layer_viewport_overrides(layer, kind) {
                    for (_, copy) in copies.iter().filter(|(source, _)| *source == viewport) {
                        // The record is the layer's, not the copy's: undo
                        // needs its image from before.
                        if self.is_recording_undo() {
                            if let Some(record) = self.document.xrecord(layer, key).cloned() {
                                let handle = record.handle;
                                self.record_undo_object_before(
                                    handle,
                                    Some(ObjectType::XRecord(record)),
                                );
                            }
                        }
                        self.document.set_layer_viewport_override(
                            layer,
                            kind,
                            *copy,
                            value.clone(),
                        );
                    }
                }
            }
        }
    }
}
