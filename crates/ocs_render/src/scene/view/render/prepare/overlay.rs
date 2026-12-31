//! The blocks, circles and ellipses a view draws over a shared base, and the
//! wires only that view shows.

use super::*;
use crate::scene::pipeline::{HiddenPlacements, Pipeline};

impl ViewTurn<'_> {
    /// Over a shared base, the block, circle and ellipse uploads come
    /// from the base (shared with the slots drawing it), or for a view
    /// freezing layers from its own set, which leaves those out.
    /// Returns whether the overlay has to bring its own.
    pub(super) fn place_analytical(
        &self,
        inner: &mut Pipeline,
        arena_owner: Option<&Pipeline>,
        shared: &mut SharedUploads<'_>,
        set: &ViewSet,
    ) -> bool {
        let Self { device, queue, vp, arena_content, .. } = *self;
        let Some((base, _)) = self.base.as_ref() else {
            return false;
        };
        let own = base.hidden.is_some();
        let base_want = self.base_analytic_key();
        let want = if own {
            vp.wire_content_id ^ base.hidden_sig.rotate_left(29) ^ vp.draw_depth_generation.rotate_left(7) ^ 0x0E11
        } else {
            base_want
        };
        // A view freezing layers draws a copy of the base's
        // placements with its frozen objects hidden: the block
        // geometry stays the base's. The copy depends on the base and
        // the objects hidden alone, not on the view's scale: views
        // hiding the same objects draw the one the first of them made.
        let from_base = hidden_placements_key(arena_content, vp.draw_depth_generation, base.hidden_sig);
        let made = base
            .hidden
            .as_ref()
            .filter(|_| inner.analytic_key != from_base && crate::scene::pipeline::analytic_patch_enabled())
            .and_then(|_| shared.hidden_placements.get(&from_base))
            .and_then(HiddenPlacements::upgrade);
        if let Some(lists) = made {
            (
                inner.gpu_block_wires,
                inner.gpu_circles,
                inner.gpu_ellipses,
                inner.partition_contributors,
                inner.partition_depth_generation,
            ) = lists;
            // Only the slot that made the copy writes into it.
            inner.analytic_slots = None;
            inner.analytic_key = from_base;
            inner.analytic_own = true;
        }
        let base_unshared = *shared.analytic_base_unshared == Some(base_want);
        if let Some(hidden) = base.hidden.as_ref().filter(|_| {
            inner.analytic_key != from_base
                && !base_unshared
                && crate::scene::pipeline::analytic_patch_enabled()
        }) {
            self.copy_placements(inner, arena_owner, shared, set, from_base, hidden);
        }
        let overlay_analytical = !own || inner.analytic_key == from_base;
        if inner.analytic_key != want && inner.analytic_key != from_base {
            let source = if own { &set.wires } else { &set.arena_wires };
            let partitioned = crate::scene::pipeline::wire_arena::partition_wires(source, &set.draw_depths);
            let blocks = inner.upload_block_wires(
                device,
                queue,
                &partitioned.instanced,
                &set.draw_depths,
                shared.block_geometry,
            );
            inner.gpu_block_wires = Arc::new(blocks);
            let circles = inner.upload_circles_from_instances(device, queue, &partitioned.circle_instances);
            inner.gpu_circles = Arc::new(circles);
            let ellipses = inner.upload_ellipses_from_instances(device, queue, &partitioned.ellipse_instances);
            inner.gpu_ellipses = Arc::new(ellipses);
            inner.analytic_slots = None;
            inner.partition_contributors.clone_from(&partitioned.contributors);
            inner.partition_depth_generation = vp.draw_depth_generation;
            inner.analytic_key = want;
            inner.analytic_own = own;
        }
        overlay_analytical
    }

    /// Give the slot a copy of the base's placements without the `hidden`
    /// objects, kept under the key that goes with them.
    fn copy_placements(
        &self,
        inner: &mut Pipeline,
        arena_owner: Option<&Pipeline>,
        shared: &mut SharedUploads<'_>,
        set: &ViewSet,
        from_base: u64,
        hidden: &Arc<rustc_hash::FxHashSet<Handle>>,
    ) {
        let Self { device, queue, vp, .. } = *self;
        let base_want = self.base_analytic_key();
        // A borrowed slot has the buffers, but the owner holds the
        // placement map. Calling take_analytic on the borrower
        // marked even a shareable base as unusable, bypassing the
        // windowed overlay on all subsequent visits.
        let needs_base = shared
            .analytic_base
            .as_ref()
            .is_none_or(|(key, _)| *key != base_want);
        let borrowed = arena_owner
            .filter(|_| needs_base && inner.wire_borrowed)
            .and_then(|owner| {
                owner.copy_base_placements(
                    device,
                    queue,
                    base_want,
                    vp.draw_depth_generation,
                )
            });
        if borrowed.is_some() && crate::perf::enabled() {
            crate::perf_record!("[perf] analytic-from-owner hidden={}", hidden.len());
        }
        if needs_base && borrowed.is_none() {
            if inner.analytic_key != base_want || inner.analytic_own {
                self.upload_base_analytical(inner, shared, set);
            }
            // Built here or by this slot's arena build just now.
            let taken = inner.take_analytic();
            if taken.is_none() {
                // No placements were recorded (several arenas, or
                // split curve uploads), so there is nothing to copy:
                // the slot now holds the base's uploads under its old
                // key. Build this view's own set below instead, and
                // stop every view from building the base again each
                // frame, which also restarted the block levels of
                // detail and so asked for the next frame.
                *shared.analytic_base_unshared = Some(base_want);
                inner.analytic_key = u64::MAX;
                inner.analytic_own = false;
            }
            *shared.analytic_base = taken.map(|uploads| (base_want, uploads));
        }
        let copied = borrowed.or_else(|| {
            shared
                .analytic_base
                .as_ref()
                .and_then(|(_, uploads)| uploads.duplicate(device, queue))
        });
        if let Some(copy) = copied {
            inner.install_analytic_copy(copy);
            match inner.hide_analytic(queue, hidden) {
                Ok(_) => {
                    inner.analytic_key = from_base;
                    inner.analytic_own = true;
                    shared.hidden_placements.retain(|_, copy| copy.upgrade().is_some());
                    shared
                        .hidden_placements
                        .insert(from_base, HiddenPlacements::of(inner));
                }
                Err(reason) => {
                    inner.analytic_key = u64::MAX;
                    if crate::perf::enabled() {
                        crate::perf_record!("[perf] analytic-from-base rebuild reason={reason}");
                    }
                }
            }
        }
    }

    /// Upload the whole base's blocks, circles and ellipses with their
    /// placements recorded.
    fn upload_base_analytical(&self, inner: &mut Pipeline, shared: &mut SharedUploads<'_>, set: &ViewSet) {
        let Self { device, queue, vp, .. } = *self;
        let partitioned =
            crate::scene::pipeline::wire_arena::partition_wires(&set.arena_wires, &set.draw_depths);
        let (blocks, tracking) = inner.upload_block_wires_tracked(
            device,
            queue,
            &partitioned.instanced,
            &set.draw_depths,
            shared.block_geometry,
        );
        inner.gpu_block_wires = Arc::new(blocks);
        let (circles, circle_slots) = inner.upload_circles_tracked(
            device,
            queue,
            &partitioned.circle_instances,
            &partitioned.circle_owners,
        );
        inner.gpu_circles = Arc::new(circles);
        let (ellipses, ellipse_slots) = inner.upload_ellipses_tracked(
            device,
            queue,
            &partitioned.ellipse_instances,
            &partitioned.ellipse_owners,
        );
        inner.gpu_ellipses = Arc::new(ellipses);
        inner.record_analytic_slots(tracking, circle_slots, ellipse_slots, vp.draw_depth_generation);
        inner.partition_contributors.clone_from(&partitioned.contributors);
        inner.partition_depth_generation = vp.draw_depth_generation;
    }

    /// The wires only this view shows over the shared base: a few
    /// hundred, uploaded when they change and drawn unculled.
    pub(super) fn upload_overlay(
        &self,
        inner: &mut Pipeline,
        uploads: &mut SharedUploads<'_>,
        set: &ViewSet,
        overlay_analytical: bool,
    ) {
        let Self { device, queue, vp, .. } = *self;
        let draw_depths = &set.draw_depths;
        match &self.base {
            Some((base, _))
                if inner.overlay_id != base.overlay_id || inner.overlay_analytical != overlay_analytical =>
            {
                // The overlay carries its own blocks, circles and
                // ellipses unless the view's own set already does.
                let analytical = overlay_analytical;
                let own_start = base.overlay_parts.last().map_or(0, |part| part.range.end);
                let own = &base.overlay[own_start..];
                let source = base.window_source.filter(|_| analytical).map(|id| (vp.instance_id, id));
                inner.overlay_blocks.begin(source, uploads.previous_overlay);
                inner.overlay_blocks.use_lod =
                    source.is_some() && vp.content_viewport && base.hidden.is_some();
                inner.upload_overlay_wires(device, queue, own, draw_depths, analytical);
                inner.upload_overlay_text(device, queue, &base.overlay_text, own, draw_depths);
                // The parts another view of this frame (or an earlier one)
                // drew alike are on the GPU already: draw their buffers.
                // This view's last ones are held until then, or a lone
                // viewport would upload again what it was just drawing.
                let last = std::mem::take(&mut inner.overlay_shared);
                let mut added = false;
                for part in base.overlay_parts.iter() {
                    let key = part.key
                        ^ vp.draw_depth_generation.rotate_left(17)
                        ^ if analytical { 0xA4A1_0000_0000 } else { 0 };
                    let shared = match uploads.shared_overlays.get(&key).and_then(std::sync::Weak::upgrade) {
                        Some(shared) => shared,
                        None => {
                            let shared = Arc::new(inner.upload_shared_overlay(
                                device,
                                queue,
                                &base.overlay[part.range.clone()],
                                draw_depths,
                                analytical,
                            ));
                            uploads.shared_overlays.insert(key, Arc::downgrade(&shared));
                            added = true;
                            shared
                        }
                    };
                    inner.attach_shared_overlay(shared);
                }
                inner.overlay_blocks.finish(uploads.previous_overlay);
                inner.overlay_id = base.overlay_id;
                inner.overlay_analytical = analytical;
                drop(last);
                if added {
                    // Parts no slot draws any longer (`prune_shared_overlays`).
                    uploads.shared_overlays.retain(|_, part| part.strong_count() > 0);
                }
            }
            None if inner.overlay_id != 0 => {
                uploads.previous_overlay.forget(vp.instance_id);
                inner.overlay_blocks = Default::default();
                inner.upload_overlay_wires(device, queue, &[], draw_depths, false);
                inner.upload_overlay_text(device, queue, &TextSet::default(), &[], draw_depths);
                inner.overlay_shared.clear();
                inner.overlay_id = 0;
            }
            _ => {}
        }
    }

    /// The preview replaces only the overlay line draw calls. Leave
    /// the exact buffers, text, highlights and block reuse intact.
    pub(super) fn show_motion_preview(&self, inner: &mut Pipeline, set: &ViewSet) {
        let Self { device, queue, .. } = *self;
        let base_wires = &self.base;
        let motion = base_wires.as_ref().and_then(|(base, _)| base.motion_preview.as_ref());
        if crate::perf::enabled() && motion.is_some() != inner.drawing_plan {
            crate::perf_record!("[perf] plan-preview active={}", motion.is_some());
        }
        inner.drawing_plan = motion.is_some();
        let keep = base_wires.as_ref().and_then(|(base, _)| base.keep_motion);
        if inner.plan_preview.as_ref().is_some_and(|(id, _)| Some(*id) != keep) {
            inner.plan_preview = None;
        }
        if let Some(plan) = motion {
            if inner.plan_preview.as_ref().is_none_or(|(id, _)| *id != plan.id) {
                let preview = inner.upload_shared_overlay(device, queue, &plan.wires, &set.draw_depths, false);
                inner.plan_preview = Some((plan.id, preview));
            }
        }
    }
}
