//! Encoding the draws of one view.

use super::*;

impl Pipeline {
    fn has_text(&self) -> bool {
        let mut chunks = self.text_gpu.iter().chain(&self.overlay_text_gpu);
        self.text_atlas_gpu.is_some()
            && (chunks.any(|chunk| !chunk.buffers.is_empty())
                || !self.block_text_gpu.is_empty()
                || !self.overlay_block_text_gpu.is_empty())
    }

    fn draw_text<'pass>(
        &'pass self,
        pass: &mut wgpu::RenderPass<'pass>,
        plain: &wgpu::RenderPipeline,
        in_blocks: &wgpu::RenderPipeline,
    ) {
        let Some(atlas) = self.text_atlas_gpu.as_ref().filter(|_| self.has_text()) else {
            return;
        };
        pass.set_pipeline(plain);
        pass.set_bind_group(1, &atlas.bind_group, &[]);
        for chunk in self.text_gpu.iter().chain(&self.overlay_text_gpu) {
            for text in &chunk.buffers {
                text.draw(pass);
            }
        }
        pass.set_pipeline(in_blocks);
        for text in self.block_text_gpu.iter().chain(&self.overlay_block_text_gpu) {
            text.draw(pass);
        }
    }

    fn draw_face3d_edges(&self, pass: &mut wgpu::RenderPass<'_>) {
        for edges in &self.gpu_face3d_edges {
            if edges.instance_count > 0 {
                draw_wire(pass, edges);
            }
        }
    }

    /// The lines, points, circles and ellipses of the drawing. `see_through`
    /// draws only what `line_pass` in draw_order.wgsl left for after the text.
    fn draw_lines(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        see_through: bool,
        show_3d_edges: bool,
        black_mesh_edges: bool,
    ) {
        let (wires, block_wires, circles, ellipses) = if see_through {
            (
                &self.wire_pipelines.wire_see_through_pipeline,
                &self.block_wire_pipelines.block_wire_see_through_pipeline,
                &self.circle_pipelines.see_through,
                &self.ellipse_pipelines.see_through,
            )
        } else {
            (
                &self.wire_pipelines.wire_pipeline,
                &self.block_wire_pipelines.block_wire_pipeline,
                &self.circle_pipelines.solid,
                &self.ellipse_pipelines.solid,
            )
        };
        // PolyfaceMesh / PolygonMesh outline edges live in `gpu_wires` (their
        // `WireModel` has both `points` and `fill_tris`). In FlatShaded /
        // GouraudShaded the user wants a clean shaded surface, so these
        // instances are skipped; the *WithEdges and pure wireframe modes draw
        // them. The black ones are all drawn in the first pass.
        let skipped = |mesh_edge: bool| {
            mesh_edge && (!show_3d_edges || (see_through && black_mesh_edges))
        };
        // `wire_black_pipeline` shares the wire layout, so the switch needs no
        // bind-group rebind.
        pass.set_pipeline(wires);
        let mut black_active = false;
        let (regular, late, blocks) = match &self.plan_preview {
            Some((_, plan)) if self.drawing_plan => (&plan.wires, &plan.late, &plan.block_wires),
            _ => (&self.gpu_overlay_wires, &self.gpu_overlay_late, &self.gpu_overlay_block_wires),
        };
        let overlay = if see_through { late } else { regular };
        for wire in self.gpu_wires.iter().chain(overlay) {
            if wire.instance_count == 0 || skipped(wire.is_3d_mesh_edge) {
                continue;
            }
            let use_black = black_mesh_edges && wire.is_3d_mesh_edge;
            if use_black != black_active {
                pass.set_pipeline(if use_black { &self.wire_pipelines.wire_black_pipeline } else { wires });
                black_active = use_black;
            }
            draw_wire(pass, wire);
        }
        if !see_through {
            self.points.draw(pass, &self.point_pipelines.point_pipeline);
        }
        pass.set_pipeline(block_wires);
        let mut block_black_active = false;
        let mut bound_arena = None;
        let mut in_run = false;
        let mut rest: [&[BlockWireGpu]; 2] = [&self.gpu_block_wires, blocks];
        loop {
            let list = usize::from(rest[0].is_empty());
            let Some(wire) = rest[list].first() else {
                break;
            };
            // Small batches side by side go in one command.
            if let (Some(runs), Some(pipelines)) = (&wire.arena.runs, &self.block_wire_pipelines.block_run_pipelines) {
                if let Some(run) = runs.starting_at(rest[list]) {
                    rest[list] = &rest[list][runs.len(run)..];
                    let level = self.block_lod.level_of_arena(wire);
                    let level = level.and_then(|level| level.runs.as_ref());
                    if !see_through || runs.see_through(run) {
                        if !in_run {
                            pass.set_pipeline(&pipelines[usize::from(see_through)]);
                            in_run = true;
                        }
                        runs.draw(pass, run, level, self.block_view);
                    }
                    continue;
                }
            }
            rest[list] = &rest[list][1..];
            // A block draw shares one constant, even when it combines definitions.
            if wire.instance_count == 0
                || skipped(wire.is_3d_mesh_edge)
                || (see_through && wire.geometry.constant.color[3] == 1.0)
            {
                continue;
            }
            let use_black = black_mesh_edges && wire.is_3d_mesh_edge;
            if std::mem::take(&mut in_run) || use_black != block_black_active {
                pass.set_pipeline(if use_black {
                    &self.block_wire_pipelines.block_wire_black_pipeline
                } else {
                    block_wires
                });
                block_black_active = use_black;
            }
            // A drawing can hold thousands of batches in a few arenas.
            let arena = std::sync::Arc::as_ptr(&wire.arena);
            if bound_arena != Some(arena) {
                bind_block_arena(pass, wire);
                bound_arena = Some(arena);
            }
            if let Some((level, range)) = self.block_lod.level_of(wire) {
                draw_block_wire_level(pass, wire, level, range);
            } else if let (Some(index), Some(view)) = (&wire.arena.draw_bounds, self.block_view) {
                let mut bound = false;
                let vertices = wire.first_vertex..wire.first_vertex + wire.vertex_count;
                index.visible(wire.lod_batch as usize, vertices, view, |run| {
                    if !bound {
                        pass.set_bind_group(1, wire.arena.bind_group.as_ref(), &[wire.const_offset]);
                        bound = true;
                    }
                    pass.draw(run, wire.first_instance..wire.first_instance + wire.instance_count);
                });
            } else {
                draw_block_wire(pass, wire);
            }
        }
        // Analytical GPU circles and ellipses (instanced screen-space quads)
        pass.set_pipeline(circles);
        for cg in self.gpu_circles.iter().chain(&self.gpu_overlay_circles) {
            if cg.instance_count > 0 {
                pass.set_vertex_buffer(0, cg.instance_buffer.slice(..));
                pass.draw(0..6, 0..cg.instance_count);
            }
        }
        pass.set_pipeline(ellipses);
        for eg in self.gpu_ellipses.iter().chain(&self.gpu_overlay_ellipses) {
            if eg.instance_count > 0 {
                pass.set_vertex_buffer(0, eg.instance_buffer.slice(..));
                pass.draw(0..6, 0..eg.instance_count);
            }
        }
    }

    /// How many draws a frame of this view takes, by kind, for the performance
    /// log: the time to encode a frame grows with them.
    pub fn draw_counts(&self) -> String {
        let blocks = [&self.gpu_block_wires[..], &self.gpu_overlay_block_wires];
        let block_draws: usize = blocks
            .into_iter()
            .map(|list| match self.block_wire_pipelines.block_run_pipelines {
                Some(_) => block_runs::BlockRuns::draw_count(list),
                None => list.iter().filter(|wire| wire.instance_count > 0).count(),
            })
            .sum();
        let text: usize =
            self.text_gpu.iter().chain(&self.overlay_text_gpu).map(|chunk| chunk.buffers.len()).sum();
        format!(
            "wires={} blocks={} circles={} ellipses={} text={} hatches={} images={} meshes={} edges={}",
            self.gpu_wires.len() + self.gpu_overlay_wires.len(),
            block_draws,
            self.gpu_circles.len() + self.gpu_overlay_circles.len(),
            self.gpu_ellipses.len() + self.gpu_overlay_ellipses.len(),
            text + self.block_text_gpu.len() + self.overlay_block_text_gpu.len(),
            if self.skip_hatch_frame { 0 } else { self.hatch_gpu.draw_count() },
            self.gpu_images.len(),
            self.shown_mesh_chunks_indexed().count(),
            self.gpu_face3d_edges.len(),
        )
    }

    /// The points of the clouds, over what `color` keeps of the view.
    fn draw_point_clouds(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        area: PassArea,
        color: wgpu::LoadOp<wgpu::Color>,
    ) {
        let mut pass = self.content_pass(encoder, "point_cloud.render_pass", area, color);
        pass.set_pipeline(&self.point_cloud_pipeline);
        self.gpu_point_clouds.draw(&mut pass);
    }

    /// Render geometry at its fractional pixel rectangle and blit the resolve
    /// to `surface_dest` on the swap-chain. The UV crop is read from the
    /// blit uniform buffer (written by `upload_blit_uv` during `prepare`)
    /// so a viewport that hangs off the canvas still composites the correct
    /// sub-rectangle to the visible portion of the surface.
    /// Pass 0: the depth of the filled meshes and 3-D faces, into
    /// `mesh_depth_view`, before any 2D is drawn. Draw order moves 2D towards
    /// the camera to sort it among itself, by far more than a model's height;
    /// the 2D shaders check their real depth against this one, so the meshes in
    /// front still hide them. Faces drawn as wires or see-through hide nothing:
    /// the target is only cleared. A hidden-line view hides with every face,
    /// the way its own depth pass does; a shaded one with the opaque faces it
    /// fills.
    fn draw_mesh_depth(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        raster: Rectangle,
        mesh_wireframe: bool,
        hidden_line: bool,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mesh_depth.render_pass"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.mesh_depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if mesh_wireframe || !self.meshes_hide_2d {
            return;
        }
        pass.set_viewport(raster.x, raster.y, raster.width, raster.height, 0.0, 1.0);
        pass.set_bind_group(0, &self.mesh_depth_bind_group, &[]);
        for (index, c) in self.shown_mesh_chunks_indexed() {
            pass.set_pipeline(if c.compact_vertices {
                &self.mesh_pipelines.mesh_plain_occluder_pipeline
            } else {
                &self.mesh_pipelines.mesh_occluder_pipeline
            });
            pass.set_bind_group(
                1,
                c.material_bind_group
                    .as_ref()
                    .unwrap_or(&self.mesh_default_material_bind_group),
                &[],
            );
            pass.set_vertex_buffer(0, c.vertex_buffer.slice(..));
            pass.set_vertex_buffer(1, c.instance_buffer.slice(..));
            if hidden_line && c.transp_index_count != 0 {
                pass.set_index_buffer(c.transp_index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..c.transp_index_count, 0, 0..c.instance_count);
            }
            if c.index_count == 0 {
                continue;
            }
            // The same levels of detail the fill pass draws, so a line on a
            // face meets the face it is drawn on.
            match self.mesh_lod_draws.get(&index).filter(|_| !hidden_line) {
                None => {
                    pass.set_index_buffer(c.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..c.index_count, 0, 0..c.instance_count);
                }
                Some(draws) => {
                    let mut bound = None;
                    for &(level, start, count) in draws {
                        if bound != Some(level) {
                            let buffer = match level {
                                0 => &c.index_buffer,
                                level => &c.lod_index_buffers[level as usize - 1],
                            };
                            pass.set_index_buffer(buffer.slice(..), wgpu::IndexFormat::Uint32);
                            bound = Some(level);
                        }
                        pass.draw_indexed(start..start + count, 0, 0..c.instance_count);
                    }
                }
            }
        }
        let pipelines = [
            &self.face_pipelines.face3d_occluder_pipeline,
            &self.face_pipelines.block_face3d_occluder_pipeline,
        ];
        self.draw_faces(&mut pass, pipelines, |see_through| {
            hidden_line || !see_through
        });
    }

    /// The 3-D faces that `take` picks, by whether they show what is behind them,
    /// with a pipeline for the loose ones and another for those of blocks.
    fn draw_faces(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        [loose, in_blocks]: [&wgpu::RenderPipeline; 2],
        take: impl Fn(bool) -> bool,
    ) {
        let Some(fill) = &self.gpu_face3d_fill else {
            return;
        };
        let take = |see_through: bool| take(see_through && self.transparency_shown);
        pass.set_pipeline(loose);
        for chunk in fill.chunks_3d.iter().filter(|chunk| take(chunk.see_through)) {
            pass.set_vertex_buffer(0, chunk.vertex_buffer.slice(..));
            pass.draw(0..chunk.vertex_count, 0..1);
        }
        pass.set_pipeline(in_blocks);
        let chunks = fill.block_chunks_3d.iter();
        draw_block_face3d_chunks(pass, chunks.filter(|chunk| take(chunk.see_through)));
    }

    pub fn render(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        place: RenderPlace,
        bg_color: [f32; 4],
        style: SolidStyle,
    ) {
        let RenderPlace { raster, surface_dest, surface_clip } = place;
        let SolidStyle { mesh_wireframe, hidden_line, .. } = style;
        // Non-rectangular viewport clip: the boundary is stamped into the
        // just-cleared (0x00) stencil with `Invert`, so an odd (interior)
        // coverage becomes 0xFF. Every content pass then draws with reference
        // 0xFF so only the interior survives. Rectangular / unclipped viewports
        // leave the stencil at 0 and draw with reference 0 (the viewport's own
        // render rectangle does the clipping).
        let stencil_ref: u32 = if self.clip_boundary.is_some() {
            0xFF
        } else {
            0
        };
        let area = PassArea { raster, stencil_ref };

        if !mesh_wireframe {
            self.draw_shadows(encoder);
        }

        // Scene-render cache: when `prepare` found this frame pixel-identical
        // to the last (unchanged view / geometry / selection / preview), the
        // resolve texture already holds the image. Skip every geometry pass +
        // the MSAA resolve and fall straight through to the blit below. This
        // is what makes a pure cursor move cost one fullscreen blit instead of
        // re-rasterizing the whole drawing every frame.
        if !self.skip_geometry {
            self.draw_content(encoder, area, bg_color, style);
        }

        // A halo keeps clear of what its own mask covers. A line in front of
        // a solid lies inside the solid's, so the solids have a mask apart.
        let split = self.wire_highlight_solids.is_some();
        let overlays = [
            (self.wire_highlight_solids.as_ref(), (true, false)),
            (self.wire_highlight_target.as_ref(), (!split, true)),
        ]
        .into_iter()
        .filter_map(|(targets, drawn)| Some((targets?, drawn)))
        .filter(|_| self.has_wire_highlights());
        // After the base resolve, the MSAA color target is available as scratch.
        // Keep the existing depth/stencil and resolve the highlight separately.
        for (targets, drawn) in overlays.clone().filter(|_| self.wire_highlight_dirty) {
            self.render_wire_highlights(
                encoder,
                raster,
                stencil_ref,
                hidden_line || !mesh_wireframe,
                Some(&targets.mask),
                drawn,
            );
            if targets.glow {
                self.bake_halo(encoder, targets);
            }
        }

        if surface_dest.width > 0 && surface_dest.height > 0 {
            let halos = overlays.map(|(targets, _)| targets);
            self.blit_to_surface(encoder, target, surface_dest, surface_clip, halos);
            if self.preview_overlay_direct {
                self.draw_previews_on_surface(encoder, target, surface_dest, surface_clip);
            }
        }
    }

    /// Every geometry pass of the view, and the resolve of what they drew.
    fn draw_content(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        area: PassArea,
        bg_color: [f32; 4],
        style: SolidStyle,
    ) {
        let SolidStyle { mesh_wireframe, hidden_line, show_3d_edges } = style;
        self.draw_mesh_depth(encoder, area.raster, mesh_wireframe, hidden_line);
        // ── Pass 1: hatch fills ────────────────────────────────────────────
        self.draw_backdrop(encoder, area, bg_color);

        // ── Pass 2: raster images ─────────────────────────────────────────
        if !self.gpu_images.is_empty() {
            self.draw_images(encoder, area);
        }

        // ── Pass 3: point clouds ──────────────────────────────────────────
        if !self.gpu_point_clouds.is_empty() {
            self.draw_point_clouds(encoder, area, wgpu::LoadOp::Load);
        }

        // ── Pass 4: solid meshes (batched) and the 3-D faces ──────────────
        // The faces hide the edges of the solids, and the see-through ones of
        // both blend over what is opaque of both.
        let faces = self.gpu_face3d_fill.as_ref();
        if !self.gpu_mesh_batch.is_empty()
            || !self.gpu_mesh_dynamic.is_empty()
            || faces.is_some_and(face3d_gpu::Face3DGpu::has_faces)
        {
            self.draw_solids(encoder, area, style);
        }

        // ── Pass 5a: 2D fills ─────────────────────────────────────────────
        // Text greek, MultiLeader backgrounds: always drawn with colour.
        if let Some(ref fill) = self.gpu_face3d_fill {
            if !fill.chunks_2d.is_empty() || !fill.block_chunks_2d.is_empty() {
                self.draw_2d_fills(encoder, area, fill);
            }
        }

        // ── Pass 5b: 3DFACE edges (batched, possibly multiple chunks) ────
        // FlatShaded / GouraudShaded hide the 3DFACE outline (the user
        // chose a clean shaded look); every other mode keeps it.
        if show_3d_edges && !self.gpu_face3d_edges.is_empty() {
            let mut pass =
                self.content_pass(encoder, "face3d_edges.render_pass", area, wgpu::LoadOp::Load);
            pass.set_pipeline(&self.wire_pipelines.wire_pipeline);
            self.draw_face3d_edges(&mut pass);
        }

        // ── Pass 5: wires ─────────────────────────────────────────────────
        {
            let mut pass = self.content_pass(encoder, "wire.render_pass", area, wgpu::LoadOp::Load);
            self.draw_lines(&mut pass, false, show_3d_edges, style.black_edges());
        }

        // ── Pass 5c: text, see-through lines and hatches ──────────────────
        self.draw_text_and_see_through(encoder, area, style);

        // ── Pass 6: wipeout fills (drawn after wires to mask them) ────────
        if !self.gpu_wipeouts.is_empty() {
            self.draw_wipeouts(encoder, area);
        }

        // ── Pass 6b: live command/grip preview overlay ────────────────────
        // Wipeouts intentionally mask resident drawing geometry, but they must
        // never mask temporary construction geometry belonging to an active
        // command or grip edit. Draw those previews after the wipeout pass.
        //
        // The xray variants keep previews independent of resident depth while
        // the shared content stencil still respects viewport/XCLIP clipping.
        if self.has_previews() && !self.preview_overlay_direct {
            let mut pass =
                self.content_pass(encoder, "preview_overlay.render_pass", area, wgpu::LoadOp::Load);
            self.draw_previews(
                &mut pass,
                PreviewPipelines {
                    wires: &self.wire_pipelines.wire_xray_pipeline,
                    block_wires: &self.block_wire_pipelines.block_wire_xray_pipeline,
                    circles: &self.circle_pipelines.xray,
                    ellipses: &self.ellipse_pipelines.xray,
                    // Same glyph shader as ordinary text, but depth-independent:
                    // previews are temporary UI geometry, not resident drawing.
                    text: &self.text_pipelines.highlight,
                },
            );
        }

        if self.wire_highlight_target.is_none() && self.has_wire_highlights() {
            self.render_wire_highlights(
                encoder,
                area.raster,
                area.stencil_ref,
                hidden_line || !mesh_wireframe,
                None,
                (true, true),
            );
        }

        // ── Pass 7: the points alone ──────────────────────────────────────
        // All that was drawn leaves its depth and none of its colour, so
        // only the points in sight are left.
        if self.points_alone {
            let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
            self.draw_point_clouds(encoder, area, clear);
        }

        // ── Resolve MSAA → resolve texture ────────────────────────────────
        // Both are the same (rounded `alloc_size`) offscreen texture, so the
        // resolve never touches the surface. Only the drawn [0, render_size]
        // corner holds content; the rounded border stays the cleared bg color
        // and is never sampled (the blit UV is scaled to render/alloc).
        if msaa_samples() > 1 {
            let _resolve = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("msaa.resolve_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.msaa_view,
                    depth_slice: None,
                    resolve_target: Some(&self.resolve_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            // No draw calls — the pass itself triggers the MSAA resolve.
        }
    }

    /// A pass over the view's content so far, set up to draw in `area`. `color`
    /// says what it keeps of the colours; depth and stencil are kept.
    fn content_pass<'e>(
        &self,
        encoder: &'e mut wgpu::CommandEncoder,
        label: &str,
        area: PassArea,
        color: wgpu::LoadOp<wgpu::Color>,
    ) -> wgpu::RenderPass<'e> {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.msaa_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: color,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        area.set_viewport(&mut pass);
        pass.set_bind_group(0, &self.uniform_bind_group, &[]);
        pass.set_stencil_reference(area.stencil_ref);
        pass
    }

    /// Render shadows, only when a full target was allocated.
    fn draw_shadows(&self, encoder: &mut wgpu::CommandEncoder) {
        let Some(shadow_target) = self
            .shadow_full
            .as_ref()
            .map(|(_, view)| view)
            .filter(|_| self.shadow_enabled && !self.skip_geometry)
        else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shadow.render_pass"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: shadow_target,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.shadow_uniform_bind_group, &[]);
        for (_, chunk) in self.active_mesh_chunks_indexed() {
            pass.set_pipeline(if chunk.compact_vertices {
                &self.shadow_pipelines.shadow_plain_pipeline
            } else {
                &self.shadow_pipelines.shadow_pipeline
            });
            pass.set_bind_group(
                1,
                chunk
                    .material_bind_group
                    .as_ref()
                    .unwrap_or(&self.mesh_default_material_bind_group),
                &[],
            );
            pass.set_vertex_buffer(0, chunk.vertex_buffer.slice(..));
            pass.set_vertex_buffer(1, chunk.instance_buffer.slice(..));
            if chunk.index_count != 0 {
                pass.set_index_buffer(chunk.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..chunk.index_count, 0, 0..chunk.instance_count);
            }
            if chunk.transp_index_count != 0 {
                pass.set_index_buffer(
                    chunk.transp_index_buffer.slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..chunk.transp_index_count, 0, 0..chunk.instance_count);
            }
        }
    }

    /// The first pass: clears the targets, stamps the clip boundary, and draws
    /// the background, the live map and the hatch fills.
    fn draw_backdrop(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        area: PassArea,
        [r, g, b, a]: [f32; 4],
    ) {
        let clear_color = if self.clip_boundary.is_some() || self.skip_background {
            wgpu::Color::TRANSPARENT
        } else {
            wgpu::Color {
                r: r as f64,
                g: g as f64,
                b: b as f64,
                a: a as f64,
            }
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("hatch.render_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.msaa_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    // Clear MSAA to background color on the first pass.
                    load: wgpu::LoadOp::Clear(clear_color),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                // Clip stencil starts at 0 (= "unclipped", passes content
                // bound to reference 0); clip masks stamp 1 into interiors.
                stencil_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0),
                    store: wgpu::StoreOp::Store,
                }),
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        area.set_viewport(&mut pass);
        // Stamp the viewport clip boundary into the just-cleared stencil
        // (interior → 1) before any content draws, so every pass below can
        // clip to the shape with reference 1.
        if let Some((vbuf, vcount)) = &self.clip_boundary {
            pass.set_pipeline(&self.clip_mask_pipeline);
            pass.set_vertex_buffer(0, vbuf.slice(..));
            pass.draw(0..*vcount, 0..1);
        }
        // The background shader returns an opaque colour whatever alpha it
        // is handed, so a see-through viewport cannot be asked for as a
        // transparent background — the pass has to not run.
        if !self.skip_background {
            pass.set_pipeline(&self.background_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            pass.set_stencil_reference(area.stencil_ref);
            pass.draw(0..3, 0..1);
        }
        self.gpu_live_map.draw(&mut pass, &self.live_map_pipeline, area.stencil_ref);
        // The capability-selected façade dispatches storage or texture
        // draws before wires so outlines remain on top in either backend.
        // Skipped while navigating because per-pixel hatch work dominates
        // hatch-heavy drawings.
        if !self.skip_hatch_frame {
            self.hatch_gpu
                .draw(&mut pass, &self.uniform_bind_group, area.stencil_ref);
        }
    }

    fn draw_images(&self, encoder: &mut wgpu::CommandEncoder, area: PassArea) {
        let mut pass = self.content_pass(encoder, "image.render_pass", area, wgpu::LoadOp::Load);
        pass.set_pipeline(&self.image_pipeline);
        for img in self.gpu_images.iter() {
            pass.set_bind_group(1, &img.bind_group, &[]);
            pass.set_vertex_buffer(0, img.vertex_buffer.slice(..));
            pass.set_vertex_buffer(1, img.instance_buffer.slice(..));
            pass.draw(0..img.vertex_count, 0..img.instance_count);
        }
    }

    /// The solids and the 3-D faces. Four draw paths share this pass:
    ///  - Solid:           `mesh_pipeline` + triangle index buf.
    ///  - Wireframe:       `mesh_wireframe_pipeline` + the
    ///    pre-built expanded wire vertex buffer.
    ///  - HiddenLine:      depth prepass (`mesh_depth_pipeline` and
    ///    `face3d_depth_pipeline`, write Z, no colour) → wire overlay.
    ///  - Solid+Edges:     `mesh_pipeline` shaded fill → wire
    ///    overlay; LessEqual depth test on the wire pass keeps the edges
    ///    crisp on top of the shaded surface.
    ///
    /// Each path binds a chunk's buffers and draws the whole chunk in
    /// one call — a handful of draws total instead of one per solid.
    fn draw_solids(&self, encoder: &mut wgpu::CommandEncoder, area: PassArea, style: SolidStyle) {
        let mut pass = self.content_pass(encoder, "mesh.render_pass", area, wgpu::LoadOp::Load);
        let pass = &mut pass;
        if style.hidden_line {
            self.draw_solid_depths(pass);
            pass.set_bind_group(1, &self.mesh_default_material_bind_group, &[]);
            self.draw_solid_edges(
                pass,
                &self.mesh_pipelines.mesh_wireframe_pipeline,
                mesh_gpu::MeshBatchChunk::painted_edge_count,
            );
            // Silhouettes take the edge colour, like the edges above;
            // black vanished on a dark background.
            self.draw_silhouettes(pass, &self.mesh_pipelines.silhouette_pipeline);
            // Occluded edges: the same edges again, dashed, where
            // a face or a visible edge is nearer.
            if self.occluded_edges {
                self.draw_solid_edges(
                    pass,
                    &self.mesh_pipelines.mesh_occluded_pipeline,
                    mesh_gpu::MeshBatchChunk::painted_edge_count,
                );
            }
        } else if style.mesh_wireframe {
            pass.set_bind_group(1, &self.mesh_default_material_bind_group, &[]);
            self.draw_solid_edges(pass, &self.mesh_pipelines.mesh_wireframe_pipeline, |c| c.edge_vertex_count);
            self.draw_silhouettes(pass, &self.mesh_pipelines.silhouette_pipeline);
        } else {
            self.draw_solid_faces(pass);
            // *WithEdges variants: overlay edge segments on top of the shaded
            // fill in black (mesh_edge_black_pipeline). The LessEqual depth
            // test keeps the edges visible over the fragments the fill wrote.
            if style.show_3d_edges {
                self.draw_solid_edges(
                    pass,
                    &self.mesh_pipelines.mesh_edge_black_pipeline,
                    mesh_gpu::MeshBatchChunk::painted_edge_count,
                );
                self.draw_silhouettes(pass, &self.mesh_pipelines.silhouette_black_pipeline);
            }
        }
    }

    /// The depths of the solids and 3-D faces, for the hidden-line style.
    fn draw_solid_depths(&self, pass: &mut wgpu::RenderPass<'_>) {
        // Depth-only prepass: every solid surface occludes hidden edges,
        // so both the opaque and the transparent tris write depth here.
        for (_, c) in self.shown_mesh_chunks_indexed() {
            pass.set_pipeline(if c.compact_vertices {
                &self.mesh_pipelines.mesh_plain_depth_pipeline
            } else {
                &self.mesh_pipelines.mesh_depth_pipeline
            });
            pass.set_bind_group(
                1,
                c.material_bind_group
                    .as_ref()
                    .unwrap_or(&self.mesh_default_material_bind_group),
                &[],
            );
            pass.set_vertex_buffer(0, c.vertex_buffer.slice(..));
            pass.set_vertex_buffer(1, c.instance_buffer.slice(..));
            if c.index_count != 0 {
                pass.set_index_buffer(
                    c.index_buffer.slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..c.index_count, 0, 0..c.instance_count);
            }
            if c.transp_index_count != 0 {
                pass.set_index_buffer(
                    c.transp_index_buffer.slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..c.transp_index_count, 0, 0..c.instance_count);
            }
        }
        // The 3-D faces hide the edges behind them as well.
        let pipelines =
            [&self.face_pipelines.face3d_depth_pipeline, &self.face_pipelines.block_face3d_depth_pipeline];
        self.draw_faces(pass, pipelines, |_| true);
    }

    /// The shaded faces of the solids and the 3-D faces.
    fn draw_solid_faces(&self, pass: &mut wgpu::RenderPass<'_>) {
        // Opaque fills first (they write depth), each LOD
        // chunk at the levels `select_mesh_lods` chose.
        for (index, c) in self.shown_mesh_chunks_indexed() {
            pass.set_pipeline(if c.compact_vertices {
                &self.mesh_pipelines.mesh_plain_pipeline
            } else {
                &self.mesh_pipelines.mesh_pipeline
            });
            pass.set_bind_group(
                1,
                c.material_bind_group
                    .as_ref()
                    .unwrap_or(&self.mesh_default_material_bind_group),
                &[],
            );
            if c.index_count == 0 {
                continue;
            }
            pass.set_vertex_buffer(0, c.vertex_buffer.slice(..));
            pass.set_vertex_buffer(1, c.instance_buffer.slice(..));
            let Some(draws) = self.mesh_lod_draws.get(&index) else {
                pass.set_index_buffer(
                    c.index_buffer.slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..c.index_count, 0, 0..c.instance_count);
                continue;
            };
            let mut bound = None;
            for &(level, start, count) in draws {
                if bound != Some(level) {
                    let buffer = match level {
                        0 => &c.index_buffer,
                        level => &c.lod_index_buffers[level as usize - 1],
                    };
                    pass.set_index_buffer(
                        buffer.slice(..),
                        wgpu::IndexFormat::Uint32,
                    );
                    bound = Some(level);
                }
                pass.draw_indexed(
                    start..start + count,
                    0,
                    0..c.instance_count,
                );
            }
        }
        let pipelines = [&self.face_pipelines.face3d_pipeline, &self.face_pipelines.block_face3d_pipeline];
        self.draw_faces(pass, pipelines, |see_through| !see_through);
        // Transparent fills last, with depth writes disabled, so they
        // blend over the opaque geometry behind them instead of
        // culling it via the depth buffer.
        for (_, c) in self.shown_mesh_chunks_indexed() {
            pass.set_pipeline(if c.compact_vertices {
                &self.mesh_pipelines.mesh_plain_transparent_pipeline
            } else {
                &self.mesh_pipelines.mesh_transparent_pipeline
            });
            pass.set_bind_group(
                1,
                c.material_bind_group
                    .as_ref()
                    .unwrap_or(&self.mesh_default_material_bind_group),
                &[],
            );
            if c.transp_index_count == 0 {
                continue;
            }
            pass.set_vertex_buffer(0, c.vertex_buffer.slice(..));
            pass.set_vertex_buffer(1, c.instance_buffer.slice(..));
            pass.set_index_buffer(
                c.transp_index_buffer.slice(..),
                wgpu::IndexFormat::Uint32,
            );
            pass.draw_indexed(0..c.transp_index_count, 0, 0..c.instance_count);
        }
        let pipelines = [
            &self.face_pipelines.face3d_see_through_pipeline,
            &self.face_pipelines.block_face3d_see_through_pipeline,
        ];
        self.draw_faces(pass, pipelines, |see_through| see_through);
    }

    /// The edges of the solids: the triangulation edges of plain meshes, and
    /// the first `feature_edges` vertices of the feature edges of ACIS solids
    /// (LineList, non-indexed).
    fn draw_solid_edges(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
        feature_edges: impl Fn(&mesh_gpu::MeshBatchChunk) -> u32,
    ) {
        pass.set_pipeline(pipeline);
        for (_, c) in self.shown_mesh_chunks_indexed() {
            pass.set_bind_group(
                1,
                c.material_bind_group
                    .as_ref()
                    .unwrap_or(&self.mesh_default_material_bind_group),
                &[],
            );
            pass.set_vertex_buffer(1, c.instance_buffer.slice(..));
            if c.wire_vertex_count != 0 {
                pass.set_vertex_buffer(0, c.wire_vertex_buffer.slice(..));
                pass.draw(0..c.wire_vertex_count, 0..c.instance_count);
            }
            let edges = feature_edges(c);
            if edges != 0 {
                pass.set_vertex_buffer(0, c.edge_vertex_buffer.slice(..));
                pass.draw(0..edges, 0..c.instance_count);
            }
        }
    }

    fn draw_silhouettes(&self, pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline) {
        pass.set_pipeline(pipeline);
        for chunk in &self.silhouette_chunks {
            pass.set_vertex_buffer(0, chunk.vertex_buffer.slice(..));
            pass.set_vertex_buffer(1, chunk.instance_buffer.slice(..));
            pass.draw(chunk.vertices.clone(), 0..chunk.instance_count);
        }
    }

    fn draw_2d_fills(&self, encoder: &mut wgpu::CommandEncoder, area: PassArea, fill: &Face3DGpu) {
        let mut pass = self.content_pass(encoder, "face3d.render_pass", area, wgpu::LoadOp::Load);
        if !fill.chunks_2d.is_empty() {
            pass.set_pipeline(&self.face_pipelines.face3d_pipeline);
            for c in &fill.chunks_2d {
                pass.set_vertex_buffer(0, c.vertex_buffer.slice(..));
                pass.draw(0..c.vertex_count, 0..1);
            }
        }
        if !fill.block_chunks_2d.is_empty() {
            pass.set_pipeline(&self.face_pipelines.block_face3d_pipeline);
            draw_block_face3d_chunks(&mut pass, fill.block_chunks_2d.iter());
        }
    }

    /// What blends is drawn after what lies under it: first the text
    /// below the highest see-through line or fill, then those, then the
    /// text above them. Text comes over the solid lines. What lies in
    /// front of something still wins the depth test.
    /// Selection / rollover text is drawn later with the selected-wire xray
    /// overlay, after wipeouts, so normal text cannot hide its own tint.
    fn draw_text_and_see_through(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        area: PassArea,
        style: SolidStyle,
    ) {
        let see_through_lines = self.see_through.top_line() > NOTHING_SEE_THROUGH;
        let see_through_hatches =
            !self.skip_hatch_frame && self.hatch_translucent_gpu.draws_anything();
        if !see_through_lines && !see_through_hatches && !self.has_text() {
            return;
        }
        let mut pass = self.content_pass(encoder, "text.render_pass", area, wgpu::LoadOp::Load);
        // The text below a fill comes before it, also while the fills
        // are left out of a moving view: the other pass leaves it out.
        if self.see_through.top_line().max(self.see_through.hatches) > NOTHING_SEE_THROUGH {
            self.draw_text(
                &mut pass,
                &self.text_pipelines.under,
                &self.text_pipelines.block_under,
            );
        }
        if see_through_lines {
            if style.show_3d_edges {
                pass.set_pipeline(&self.wire_pipelines.wire_see_through_pipeline);
                self.draw_face3d_edges(&mut pass);
            }
            self.draw_lines(&mut pass, true, style.show_3d_edges, style.black_edges());
        }
        if see_through_hatches {
            self.hatch_translucent_gpu.draw(
                &mut pass,
                &self.uniform_bind_group,
                area.stencil_ref,
            );
        }
        self.draw_text(&mut pass, &self.text_pipelines.over, &self.text_pipelines.block_over);
    }

    fn draw_wipeouts(&self, encoder: &mut wgpu::CommandEncoder, area: PassArea) {
        let mut pass = self.content_pass(encoder, "wipeout.render_pass", area, wgpu::LoadOp::Load);
        pass.set_pipeline(&self.wipeout_pipeline);
        for (i, wipeout) in self.gpu_wipeouts.iter().enumerate() {
            if self.wipeout_skip_flags.get(i).copied().unwrap_or(false) {
                continue;
            }
            pass.set_bind_group(1, &wipeout.bind_group, &wipeout.dynamic_offsets);
            pass.set_vertex_buffer(0, wipeout.vertex_buffer.slice(..));
            pass.set_vertex_buffer(1, wipeout.instance_buffer.slice(..));
            pass.draw(0..6, 0..wipeout.instance_count);
        }
    }

    /// Whether a running command or grip edit shows anything.
    fn has_previews(&self) -> bool {
        self.gpu_preview_wires.iter().any(|wire| wire.instance_count > 0)
            || self.gpu_preview_block_wires.iter().any(|wire| wire.instance_count > 0)
            || self.gpu_preview_circles.iter().any(|circle| circle.instance_count > 0)
            || self.gpu_preview_ellipses.iter().any(|ellipse| ellipse.instance_count > 0)
            || !self.text_preview_gpu.is_empty()
    }

    fn draw_previews<'pass>(
        &'pass self,
        pass: &mut wgpu::RenderPass<'pass>,
        pipelines: PreviewPipelines<'_>,
    ) {
        pass.set_pipeline(pipelines.wires);
        for wire in &self.gpu_preview_wires {
            if wire.instance_count > 0 {
                draw_wire(pass, wire);
            }
        }
        pass.set_pipeline(pipelines.block_wires);
        for wire in &self.gpu_preview_block_wires {
            if wire.instance_count > 0 {
                bind_and_draw_block_wire(pass, wire);
            }
        }
        pass.set_pipeline(pipelines.circles);
        for circle in &self.gpu_preview_circles {
            if circle.instance_count > 0 {
                pass.set_vertex_buffer(0, circle.instance_buffer.slice(..));
                pass.draw(0..6, 0..circle.instance_count);
            }
        }
        pass.set_pipeline(pipelines.ellipses);
        for ellipse in &self.gpu_preview_ellipses {
            if ellipse.instance_count > 0 {
                pass.set_vertex_buffer(0, ellipse.instance_buffer.slice(..));
                pass.draw(0..6, 0..ellipse.instance_count);
            }
        }
        if let Some(atlas) = &self.text_atlas_gpu {
            if !self.text_preview_gpu.is_empty() {
                pass.set_pipeline(pipelines.text);
                pass.set_bind_group(1, &atlas.bind_group, &[]);
                for text in &self.text_preview_gpu {
                    text.draw(pass);
                }
            }
        }
    }

    /// The halo around what is in the highlight mask of `targets`.
    fn bake_halo(&self, encoder: &mut wgpu::CommandEncoder, targets: &HaloTargets) {
        let passes = [
            ("halo_tiles.render_pass", &targets.tiles, &self.blit_pipelines.halo_tiles_pipeline, &targets.mask_input),
            ("halo_rows.render_pass", &targets.rows, &self.blit_pipelines.halo_rows_pipeline, &targets.tile_input),
            ("halo_bake.render_pass", &targets.halo, &self.blit_pipelines.halo_bake_pipeline, &targets.rows_input),
        ];
        for (label, view, pipeline, input) in passes {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, input, &[]);
            pass.draw(0..6, 0..1);
        }
    }

    /// Blit resolve texture → surface target at surface_dest position, with
    /// the halos over it.
    /// The viewport maps the NDC quad to exactly `surface_dest` in the
    /// swap-chain; `uv_offset` + `uv_scale` (passed through the blit
    /// uniform) crop the resolve so we sample only the visible portion
    /// of the full viewport's MSAA texture.
    fn blit_to_surface<'a>(
        &'a self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        surface_dest: Rectangle<u32>,
        surface_clip: Rectangle<u32>,
        halos: impl Iterator<Item = &'a HaloTargets>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("blit.render_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_viewport(
            surface_dest.x as f32,
            surface_dest.y as f32,
            surface_dest.width as f32,
            surface_dest.height as f32,
            0.0,
            1.0,
        );
        pass.set_pipeline(&self.blit_pipelines.blit_pipeline);
        pass.set_scissor_rect(
            surface_clip.x,
            surface_clip.y,
            surface_clip.width,
            surface_clip.height,
        );
        pass.set_bind_group(0, &self.blit_bind_group, &[]);
        pass.draw(0..6, 0..1);
        for targets in halos {
            pass.set_pipeline(&self.blit_pipelines.glow_pipeline);
            pass.set_bind_group(0, &targets.glow_input, &[]);
            pass.draw(0..6, 0..1);
        }
    }

    /// Simple line-command previews live above the cached base scene. The
    /// resolve texture therefore stays clean, and moving an endpoint only
    /// redraws these few instances plus the viewport blit.
    fn draw_previews_on_surface(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        surface_dest: Rectangle<u32>,
        surface_clip: Rectangle<u32>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("preview_wire_overlay.render_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_viewport(
            surface_dest.x as f32,
            surface_dest.y as f32,
            surface_dest.width as f32,
            surface_dest.height as f32,
            0.0,
            1.0,
        );
        pass.set_scissor_rect(
            surface_clip.x,
            surface_clip.y,
            surface_clip.width,
            surface_clip.height,
        );
        pass.set_bind_group(0, &self.uniform_bind_group, &[]);
        self.draw_previews(
            &mut pass,
            PreviewPipelines {
                wires: &self.wire_pipelines.wire_preview_overlay_pipeline,
                block_wires: &self.block_wire_pipelines.block_wire_preview_overlay_pipeline,
                circles: &self.circle_preview_overlay_pipeline,
                ellipses: &self.ellipse_preview_overlay_pipeline,
                text: &self.text_preview_overlay_pipeline,
            },
        );
    }
}

/// Where the content passes of a view draw, and the stencil they pass.
#[derive(Clone, Copy)]
struct PassArea {
    raster: Rectangle,
    stencil_ref: u32,
}

impl PassArea {
    fn set_viewport(self, pass: &mut wgpu::RenderPass<'_>) {
        let raster = self.raster;
        pass.set_viewport(raster.x, raster.y, raster.width, raster.height, 0.0, 1.0);
    }
}

/// How the visual style shows solids.
#[derive(Clone, Copy, Default)]
pub struct SolidStyle {
    pub mesh_wireframe: bool,
    pub hidden_line: bool,
    pub show_3d_edges: bool,
}

/// Where a view is drawn: its raster, and the place that takes on the window.
#[derive(Clone, Copy)]
pub struct RenderPlace {
    pub raster: Rectangle,
    pub surface_dest: Rectangle<u32>,
    pub surface_clip: Rectangle<u32>,
}

impl SolidStyle {
    /// In a filled-with-edges mode the mesh outline edges frame the shaded
    /// fill and should read black; wireframe / hidden-line keep the entity
    /// colour.
    fn black_edges(self) -> bool {
        !self.hidden_line && !self.mesh_wireframe && self.show_3d_edges
    }
}

/// What the previews of a running command are drawn with.
struct PreviewPipelines<'a> {
    wires: &'a wgpu::RenderPipeline,
    block_wires: &'a wgpu::RenderPipeline,
    circles: &'a wgpu::RenderPipeline,
    ellipses: &'a wgpu::RenderPipeline,
    text: &'a wgpu::RenderPipeline,
}

/// `wire` drawn with the thinned segments of `level` (storage mode): the
/// arena's constants and placements, the level's vertex `range`. The arena is
/// bound (`bind_block_arena`).
fn draw_block_wire_level(
    pass: &mut wgpu::RenderPass<'_>,
    wire: &wire_gpu::BlockWireGpu,
    level: &wire_lod::BlockLevel,
    (first, count): (u32, u32),
) {
    pass.set_bind_group(1, level.bind_group.as_ref(), &[wire.const_offset]);
    pass.draw(
        first..first + count,
        wire.first_instance..wire.first_instance + wire.instance_count,
    );
}

pub(super) fn draw_wire(pass: &mut wgpu::RenderPass<'_>, wire: &WireGpu) {
    if let Some(constants) = &wire.const_bind_group {
        pass.set_bind_group(1, constants.as_ref(), &[]);
    }
    pass.set_vertex_buffer(0, wire.instance_buffer.slice(..));
    pass.draw(0..6, wire.first_instance..wire.first_instance + wire.instance_count);
}

/// Bind one block-wire batch and draw it. All draw loops go through
/// `bind_block_arena` and `draw_block_wire`, so they cannot drift apart.
pub(super) fn bind_and_draw_block_wire(pass: &mut wgpu::RenderPass<'_>, wire: &wire_gpu::BlockWireGpu) {
    bind_block_arena(pass, wire);
    draw_block_wire(pass, wire);
}

/// Bind the vertex buffers of the arena a block-wire batch is in.
///
/// The two pipeline modes lay the vertex slots out differently — packed puts
/// the six-per-segment geometry in slot 0 and the placements in slot 1, while
/// storage has no geometry vertex buffer at all and the placements become slot
/// 0.
fn bind_block_arena(pass: &mut wgpu::RenderPass<'_>, wire: &wire_gpu::BlockWireGpu) {
    let arena = wire.arena.as_ref();
    match &arena.vertex_buffer {
        Some(vertices) => {
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_vertex_buffer(1, arena.instance_buffer.slice(..));
        }
        None => pass.set_vertex_buffer(0, arena.instance_buffer.slice(..)),
    }
}

/// Draw one block-wire batch, its arena bound.
///
/// Many definitions share one arena, so the batch addresses its own slice of
/// it: a dynamic offset for its constants, `first_vertex` for its segments and
/// `first_instance` for its placements. A batch drawn at a level of detail
/// goes through `draw_block_wire_level` instead.
fn draw_block_wire(pass: &mut wgpu::RenderPass<'_>, wire: &wire_gpu::BlockWireGpu) {
    pass.set_bind_group(1, wire.arena.bind_group.as_ref(), &[wire.const_offset]);
    pass.draw(
        wire.first_vertex..wire.first_vertex + wire.vertex_count,
        wire.first_instance..wire.first_instance + wire.instance_count,
    );
}

/// Draw block fills that share their buffers, binding a vertex buffer only
/// when it changes.
fn draw_block_face3d_chunks<'a>(
    pass: &mut wgpu::RenderPass<'_>,
    chunks: impl Iterator<Item = &'a face3d_gpu::BlockFace3DChunk>,
) {
    let mut bound: Option<&wgpu::Buffer> = None;
    for c in chunks {
        if bound != Some(&c.vertex_buffer) {
            pass.set_vertex_buffer(0, c.vertex_buffer.slice(..));
            bound = Some(&c.vertex_buffer);
        }
        pass.set_vertex_buffer(1, c.instance_slice());
        pass.draw(c.vertices(), 0..c.instance_count);
    }
}
