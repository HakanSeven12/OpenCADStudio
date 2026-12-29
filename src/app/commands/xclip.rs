//! XCLIP's edits on block references, as one undo step.

use super::*;
use crate::modules::insert::xclip::{ClipPlane, XclipAction};
use crate::scene::pick::xclip as clip;

impl OpenCADStudio {
    /// A block reference's extents in the coordinates of `plane`: its block's
    /// objects through the insert transform — the base-point-aware one, because
    /// that is where the renderer puts the contents the user drew the boundary
    /// around.
    fn insert_extents(
        &self,
        i: usize,
        insert: document::Handle,
        plane: crate::command::WorkingPlane,
    ) -> ([f64; 2], [f64; 2]) {
        let scene = &self.tabs[i].scene;
        let document = &scene.session.document;
        let Some(document::EntityType::Insert(ins)) = document.get_entity(insert) else {
            return ([0.0; 2], [0.0; 2]);
        };
        let xform = crate::scene::render_graph::insert_transform(document, ins);
        let place = |x: f64, y: f64, z: f64| {
            let w = xform.apply(document::types::Vector3::new(x, y, z));
            plane.to_local(glam::DVec3::new(w.x, w.y, w.z)).truncate()
        };
        let (mut lo, mut hi) = (glam::DVec2::MAX, glam::DVec2::MIN);
        for e in document.entities_in_block(&ins.block_name) {
            let (a, b) = scene
                .block_solid_bounds(e.common().handle)
                .unwrap_or_else(|| crate::scene::convert::tess::entity_bounds_in(document, e));
            for corner in 0..8 {
                let [x, y, z] = [0, 1, 2].map(|axis| [a, b][corner >> axis & 1][axis]);
                let at = place(x, y, z);
                (lo, hi) = (lo.min(at), hi.max(at));
            }
        }
        if lo.x > hi.x {
            let at = place(0.0, 0.0, 0.0);
            return (at.to_array(), at.to_array());
        }
        (lo.to_array(), hi.to_array())
    }

    pub(in crate::app) fn apply_xclip(
        &mut self,
        i: usize,
        inserts: Vec<document::Handle>,
        action: XclipAction,
    ) {
        let mut rejected = matches!(action, XclipAction::Depth { rejected: true, .. });
        self.push_undo_snapshot(i, "XCLIP");
        let plane = match &action {
            XclipAction::New { plane, .. } => *plane,
            _ => Default::default(),
        };
        let extents: Vec<_> =
            inserts.iter().map(|h| self.insert_extents(i, *h, plane)).collect();
        let current_layer = self.tabs[i]
            .scene
            .session.document
            .header
            .current_layer_name
            .clone();
        let scene = &mut self.tabs[i].scene;
        let mut polylines = Vec::new();
        for (n, insert) in inserts.iter().enumerate() {
            let doc = &mut scene.session.document;
            match &action {
                XclipAction::Enable(on) => {
                    clip::set_insert_clip_enabled(doc, *insert, *on);
                }
                XclipAction::Delete => {
                    clip::remove_insert_clip(doc, *insert);
                }
                XclipAction::Depth { front, back, .. } => {
                    let from_boundary = |plane: ClipPlane| match plane {
                        ClipPlane::At(distance) => distance,
                        ClipPlane::Through(at) => {
                            clip::depth_at(doc, *insert, at).unwrap_or(at.z)
                        }
                    };
                    let [front, back] =
                        [front, back].map(|plane| plane.map(|plane| plane.map(from_boundary)));
                    // A front plane behind the back one is not applied; the back
                    // plane is cleared and the old front one kept.
                    let behind = matches!(
                        (front, back),
                        (Some(Some(front)), Some(Some(back))) if front < back
                    );
                    rejected |= behind;
                    let (front, back) = if behind { (None, Some(None)) } else { (front, back) };
                    clip::set_insert_clip_depth(doc, *insert, front, back);
                }
                XclipAction::New { boundary, inverted, .. } => {
                    clip::set_insert_clip_on(doc, *insert, plane, boundary, *inverted, extents[n]);
                }
                XclipAction::Polyline => {
                    let Some(spatial) = clip::filter_handle(doc, *insert) else {
                        continue;
                    };
                    let (
                        Some(document::objects::ObjectType::SpatialFilter(filter)),
                        Some(document::EntityType::Insert(ins)),
                    ) = (doc.objects.get(&spatial), doc.get_entity(*insert))
                    else {
                        continue;
                    };
                    // The same base-point-aware transform the spatial filter
                    // was stored with, so the generated polyline lands on the
                    // boundary the user drew (the two cancel exactly).
                    let outline = clip::clip_outline_world(
                        doc,
                        filter,
                        &crate::scene::render_graph::insert_transform(doc, ins),
                    );
                    let mut pl = outline.polyline();
                    if !current_layer.is_empty() {
                        pl.common.layer = current_layer.clone();
                    }
                    polylines.push(document::EntityType::LwPolyline(pl));
                }
            }
            scene.reseed_derived_caches(*insert);
        }
        for pl in polylines {
            scene.add_entity(pl);
        }
        if rejected {
            self.command_line
                .push_error(crate::modules::insert::xclip::DEPTH_REJECTED);
        }
        let changes: Vec<_> = inserts
            .iter()
            .map(|h| (*h, crate::scene::ChangeKind::Modified))
            .collect();
        scene.bump_entities(&changes);
        self.tabs[i].dirty = true;
        self.refresh_properties();
    }
}
