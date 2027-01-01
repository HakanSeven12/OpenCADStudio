//! Drawing the prepared viewports and laying them on the canvas.

use super::*;
use crate::scene::pipeline::{RenderPlace, SolidStyle};

impl Primitive {
    pub(super) fn render_inner(
        &self,
        pipeline: &MultiPipeline,
        encoder: &mut iced::wgpu::CommandEncoder,
        target: &iced::wgpu::TextureView,
        clip: &Rectangle<u32>,
        headless: bool,
    ) {
        if self.viewports.is_empty() {
            return;
        }
        let nav_render_started = iced::time::Instant::now();
        if !headless {
            pipeline
                .frame_rendered
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let clip_right = clip.x + clip.width;
        let clip_bottom = clip.y + clip.height;
        for vp in &self.viewports {
            let Some(slot) = pipeline.slot_by_instance.get(&vp.instance_id) else {
                continue;
            };
            let Some(inner) = pipeline.inners.get(*slot) else {
                continue;
            };
            let Some(placement) = inner.viewport else {
                continue;
            };
            let surface_dest = placement.surface;
            let left = surface_dest.x.max(clip.x);
            let top = surface_dest.y.max(clip.y);
            let surface_clip = Rectangle {
                x: left,
                y: top,
                width: (surface_dest.x + surface_dest.width)
                    .min(clip_right)
                    .saturating_sub(left),
                height: (surface_dest.y + surface_dest.height)
                    .min(clip_bottom)
                    .saturating_sub(top),
            };
            if surface_clip.width == 0 || surface_clip.height == 0 {
                continue;
            }
            // `mesh_fill` is false for Wireframe 2D / Wireframe 3D — flip
            // the draw path so meshes use the wireframe pipeline + the
            // pre-built triangle-edge index buffer.
            let mesh_wireframe = !vp.mesh_fill;
            inner.render(
                encoder,
                target,
                RenderPlace { raster: placement.raster, surface_dest, surface_clip },
                self.bg_color,
                SolidStyle {
                    mesh_wireframe,
                    hidden_line: vp.hidden_line,
                    show_3d_edges: vp.show_3d_edges,
                },
            );
            // The ViewCube renders directly to the surface in the top-right corner
            // of the viewport. Skip it only when the top-right corner is off-canvas
            // or the visible area cannot fit the cube.
            if vp.show_viewcube
                && inner
                    .viewcube
                    .should_render(surface_dest, surface_clip, clip)
            {
                inner.viewcube.render(encoder, target, surface_clip);
            }
        }
        if !headless {
            if frame_memory_enabled() {
                use std::sync::atomic::Ordering::Relaxed;
                let frame = self.content_key();
                if pipeline.pending_frame_memory.compare_exchange(frame, 0, Relaxed, Relaxed).is_ok() {
                    // Attach to the encoder so the callback includes this
                    // frame's uploads and draw, without an extra submit or wait.
                    encoder.on_submitted_work_done(move || {
                        report_frame_memory(frame, None, "frame-complete", None);
                    });
                }
            }
            if let Some(delivery) = &self.layer_pick {
                if let Some((send, wires)) = delivery.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    let _ = send.send(wires);
                }
            }
            let render_ms = nav_render_started.elapsed().as_secs_f64() * 1000.0;
            crate::perf::note_frame_render(render_ms);
            if crate::perf::enabled() && render_ms >= 5.0 {
                for vp in &self.viewports {
                    let slot = pipeline.slot_by_instance.get(&vp.instance_id);
                    if let Some(inner) = slot.and_then(|slot| pipeline.inners.get(*slot)) {
                        crate::perf::record_frame_draws(render_ms, format_args!("{}", inner.draw_counts()));
                    }
                }
            }
            if let Some(sample) = self.nav_perf {
                crate::perf::record(format_args!(
                    "[perf] nav-render op={} space={} mode={} encode={:.2}ms elapsed={:.2}ms viewports={}",
                    sample.op.label(),
                    sample.space,
                    sample.mode,
                    render_ms,
                    sample.started.elapsed().as_secs_f64() * 1000.0,
                    self.viewports.len(),
                ));
            } else if crate::perf::enabled() && render_ms >= 5.0 {
                crate::perf_record!(
                    "[perf] frame-encode  {:>7.1}ms viewports={}",
                    render_ms,
                    self.viewports.len(),
                );
            }
        }
    }
}
