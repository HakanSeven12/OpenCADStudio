//! The marks of the selected and hovered objects.

use super::*;
use crate::scene::pipeline::point_gpu::HighlightSource;
use crate::scene::pipeline::Pipeline;

impl Primitive {
    pub(super) fn prepare_wire_highlights(
        &self,
        turn: &ViewTurn<'_>,
        inner: &mut Pipeline,
        wires: &[WireModel],
        draw_depths: &crate::scene::slot_table::DrawDepthMap,
        lent: Option<crate::scene::pipeline::LentArena<'_>>,
    ) {
        let ViewTurn { device, queue, vp, arena_content, .. } = *turn;
        inner.points.prepare_highlights(
            device,
            queue,
            &vp.points,
            (draw_depths, vp.draw_depth_generation),
            HighlightSource {
                handles: &vp.selected_handles,
                except: None,
                generation: [vp.selection_generation, 0],
                color: self.selection_effect.then(|| opaque(self.selection_color)),
            },
            HighlightSource {
                handles: &vp.hover_handles,
                except: Some(&vp.selected_handles),
                generation: [vp.selection_generation, vp.hover_generation],
                color: Some(WireModel::hover()),
            },
        );
        // Selection xray overlay — split into two independently cached
        // halves. The committed-selection half re-emits only when the
        // selection (or the wires under it) changed: a pick bumps
        // selection_generation and refreshes the overlay without
        // re-tessellating or re-uploading the main wire buffers. The
        // hover half re-emits on rollover / marquee ticks (hover_generation)
        // and on selection changes, because the hover overlay is
        // `hovered − selected`.
        let sel_key = (vp.wire_content_id, vp.selection_generation);
        let highlighted_geometry_unchanged = vp.selected_handles.is_empty()
            && vp.hover_handles.is_empty()
            || vp.wire_patch.as_ref().is_some_and(|(previous, patch)| {
                *previous == inner.cached_selection.0
                    && patch.changes.iter().all(|(handle, _)| {
                        !vp.selected_handles.contains(handle)
                            && !vp.hover_handles.contains(handle)
                    })
            });
        let selection_changed = inner.cached_selection.1 != vp.selection_generation;
        let hover_changed = inner.cached_hover_generation != Some(vp.hover_generation);
        let highlighted_geometry_changed =
            inner.cached_selection.0 != vp.wire_content_id && !highlighted_geometry_unchanged;
        let (selected_annotation_changed, annotation_context_changed) =
            annotation_sources_changed(inner, vp);
        let refresh_selected =
            selection_changed || highlighted_geometry_changed || selected_annotation_changed;
        let refresh_hover = hover_changed
            || selection_changed
            || highlighted_geometry_changed
            || annotation_context_changed;
        if refresh_selected || refresh_hover {
            // Keyed on what the arena holds (the shared base over one), so a
            // large selection tints it in place instead of re-emitting every
            // wire on the CPU (SELECT ALL: 130-260 ms).
            inner.prepare_highlight_wire_cache(arena_content, vp.draw_depth_generation);
            // The mask is drawn opaque: the highlight opacity is applied once,
            // in the composite (`upload_halo`). Drawn at the opacity, a thin
            // line's anti-aliased edge fell under the mask floor at low
            // settings and the halo broke into rings and stray dots (#4519).
            let sel_color = if self.selection_effect {
                Some(opaque(self.selection_color))
            } else {
                None
            };
            // Identity of the hover half's inputs for the text-upload
            // cache: generations + wire content + depth generation mix,
            // plus the hover-annotation source pointer (the Arc content
            // is immutable, so pointer equality is content equality).
            let hover_key = (
                vp.hover_generation
                    ^ vp.selection_generation.rotate_left(32)
                    ^ vp.wire_content_id.rotate_left(16)
                    ^ vp.draw_depth_generation.rotate_left(48),
                std::sync::Arc::as_ptr(&vp.annotation_context_wires) as usize as u64,
            );
            // `wires` is what the arena draws, its handle index's order. Over
            // a shared base the view's own wires (`ArenaBase::overlay`) are
            // highlighted as extra wires, as the annotation contexts are.
            let (selected_extra, hover_extra) = overlay_highlights(inner, vp);
            // A view freezing layers draws none of the base's objects it hides.
            let unhidden = |set: &Arc<rustc_hash::FxHashSet<document::Handle>>| {
                match vp.arena_base.as_ref().and_then(|base| base.hidden.as_ref()) {
                    Some(hidden) if set.iter().any(|handle| hidden.contains(handle)) => {
                        Arc::new(set.iter().filter(|handle| !hidden.contains(handle)).copied().collect())
                    }
                    _ => Arc::clone(set),
                }
            };
            let (selected_handles, hover_handles) = (unhidden(&vp.selected_handles), unhidden(&vp.hover_handles));
            inner.upload_split_highlights(
                device,
                queue,
                wires,
                &selected_handles,
                &hover_handles,
                selected_extra.as_ref().unwrap_or(&vp.selected_annotation_context_wires),
                hover_extra.as_deref().unwrap_or(&vp.annotation_context_wires),
                draw_depths,
                sel_color,
                vp.wire_content_id,
                vp.draw_depth_generation,
                refresh_selected,
                refresh_hover,
                hover_key,
                lent,
            );
            inner.cached_annotation_highlight_source =
                Some(Arc::clone(&vp.annotation_context_wires));
            inner.cached_selected_annotation_source =
                Some(Arc::clone(&vp.selected_annotation_context_wires));
        }
        // Advance the content id even when an unrelated entity patch kept
        // the existing overlay valid, so future deltas compare to the
        // arena generation actually on screen.
        inner.cached_selection = sel_key;
        inner.cached_hover_generation = Some(vp.hover_generation);
    }
}

/// The wires of the view's own overlay to highlight beside the annotation
/// contexts: of the selected objects, and of the hovered ones. `None` when
/// the contexts are all there is.
fn overlay_highlights(inner: &mut Pipeline, vp: &ViewportData) -> (Option<Arc<Vec<WireModel>>>, Option<Vec<WireModel>>) {
    match vp.arena_base.as_ref().filter(|base| {
        !base.overlay.is_empty() && !Arc::ptr_eq(&base.overlay, &vp.annotation_context_wires)
    }) {
        Some(base) if !vp.selected_handles.is_empty() || !vp.hover_handles.is_empty() => {
            let of = |wire: &WireModel| crate::scene::Scene::handle_from_wire_name(&wire.name);
            let key = (
                Arc::as_ptr(&base.overlay) as usize,
                Arc::as_ptr(&vp.selected_annotation_context_wires) as usize,
            );
            let selected = match inner.cached_selected_extra.as_ref() {
                Some((cached, set, selected))
                    if *cached == key
                        && (Arc::ptr_eq(set, &vp.selected_handles) || **set == *vp.selected_handles) =>
                {
                    Arc::clone(selected)
                }
                _ => {
                    let mut selected: Vec<WireModel> = vp.selected_annotation_context_wires.as_ref().clone();
                    for wire in base.overlay.iter() {
                        // The extra lists sort wires by their own flag.
                        if of(wire).is_some_and(|handle| vp.selected_handles.contains(&handle)) {
                            let mut wire = wire.clone();
                            wire.selected = true;
                            selected.push(wire);
                        }
                    }
                    let selected = Arc::new(selected);
                    inner.cached_selected_extra =
                        Some((key, Arc::clone(&vp.selected_handles), Arc::clone(&selected)));
                    selected
                }
            };
            let mut hovered: Vec<WireModel> = vp.annotation_context_wires.as_ref().clone();
            for wire in base.overlay.iter() {
                match of(wire) {
                    Some(handle)
                        if !vp.selected_handles.contains(&handle) && vp.hover_handles.contains(&handle) =>
                    {
                        let mut wire = wire.clone();
                        wire.selected = false;
                        hovered.push(wire);
                    }
                    _ => {}
                }
            }
            (Some(selected), Some(hovered))
        }
        _ => (None, None),
    }
}
