//! Selection and hover highlights: what is uploaded for them and how it is drawn.

use super::*;

/// The highlighted objects of a view, and what their lines are made from.
#[derive(Clone, Copy)]
pub struct HighlightSource<'a> {
    pub wires: &'a [WireModel],
    pub selected: &'a rustc_hash::FxHashSet<document::Handle>,
    pub hovered: &'a rustc_hash::FxHashSet<document::Handle>,
    /// Objects that take no hover highlight: the selection.
    pub hover_exclude: &'a rustc_hash::FxHashSet<document::Handle>,
    pub annotation_context_wires: &'a [WireModel],
    pub depth_map: &'a crate::scene::slot_table::DrawDepthMap,
    pub selected_tint: Option<[f32; 4]>,
}

impl Pipeline {
    /// Build the selection xray overlay: full-brightness copies of the wires
    /// whose entity handle is in `highlight`, drawn on top so the selection is
    /// always visible. Selection is no longer baked into the wire tessellation,
    /// so this is driven by the live highlight set and rebuilt only when the
    /// selection (or the underlying wire content) changes — picking an entity
    /// refreshes just this overlay instead of re-tessellating the model. The
    /// xray pass applies neither scissor nor mesh-edge skip, so everything
    /// merges into one order-preserving run.
    /// Split highlighted wires into analytic instances and the wires that need
    /// real geometry, in one extraction pass per wire.
    #[allow(clippy::type_complexity)]
    pub(super) fn classify_highlight_wires<'a>(
        wires: &[&'a WireModel],
        color: Option<[f32; 4]>,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
    ) -> (
        Vec<CircleInstance>,
        Vec<EllipseInstance>,
        Vec<&'a WireModel>,
        Vec<wire_gpu::BlockRef<'a>>,
    ) {
        use crate::par::prelude::*;
        // Pure per-wire work, so it fans out; `collect` on an indexed
        // parallel iterator keeps the order, and the order is what decides
        // the instance layout.
        let per: Vec<(
            Option<Vec<CircleInstance>>,
            Option<Vec<EllipseInstance>>,
            bool,
        )> = wires
            .par_iter()
            .map(|&wire| {
                if wire.render_instance.is_some() || wire.stub().is_some() {
                    return (None, None, true);
                }
                let depth = wire_gpu::wire_draw_depth(wire, depth_map);
                let mut circles = circle_gpu::extract_circle_instances(wire, depth);
                let mut ellipses = if circles.is_none() {
                    ellipse_gpu::extract_ellipse_instances(wire, depth)
                } else {
                    None
                };
                if let Some(color) = color {
                    if let Some(instances) = circles.as_mut() {
                        for instance in instances {
                            instance.color = color;
                            instance.extra[0] = 0.0;
                        }
                    }
                    if let Some(instances) = ellipses.as_mut() {
                        for instance in instances {
                            instance.color = color;
                            instance.params[3] = 0.0;
                        }
                    }
                }
                (circles, ellipses, false)
            })
            .collect();

        // The per-wire classification is already materialized, so the output
        // sizes are known exactly: pre-size instead of growing (realloc
        // copies of 128-144 B instances dominated this on SELECT ALL).
        // `blocks` may still grow: one wire can emit several block refs.
        let (circle_total, ellipse_total, regular_total, block_total) =
            per.iter().fold((0usize, 0usize, 0usize, 0usize), |(c, e, r, b), (wc, we, is_block)| {
                (
                    c + wc.as_ref().map_or(0, Vec::len),
                    e + we.as_ref().map_or(0, Vec::len),
                    r + usize::from(!*is_block && wc.is_none() && we.is_none()),
                    b + usize::from(*is_block),
                )
            });
        let mut circles: Vec<CircleInstance> = Vec::with_capacity(circle_total);
        let mut ellipses: Vec<EllipseInstance> = Vec::with_capacity(ellipse_total);
        let mut regular: Vec<&'a WireModel> = Vec::with_capacity(regular_total);
        let mut blocks: Vec<wire_gpu::BlockRef<'a>> = Vec::with_capacity(block_total);
        for (&wire, (wire_circles, wire_ellipses, is_block)) in wires.iter().zip(per) {
            if is_block {
                wire_gpu::push_block_refs(wire, &mut blocks);
                let circle_start = circles.len();
                let ellipse_start = ellipses.len();
                wire_gpu::push_stub_analytical_instances(wire, depth_map, &mut circles, &mut ellipses);
                if let Some(color) = color {
                    for instance in &mut circles[circle_start..] {
                        instance.color = color;
                        instance.extra[0] = 0.0;
                    }
                    for instance in &mut ellipses[ellipse_start..] {
                        instance.color = color;
                        instance.params[3] = 0.0;
                    }
                }
                continue;
            }
            let shaped = wire_circles.is_some() || wire_ellipses.is_some();
            if let Some(instances) = wire_circles {
                circles.extend(instances);
            }
            if let Some(instances) = wire_ellipses {
                ellipses.extend(instances);
            }
            if !shaped {
                regular.push(wire);
            }
        }
        (circles, ellipses, regular, blocks)
    }

    pub fn prepare_highlight_wire_cache(&mut self, wire_id: u64, depth_generation: u64) {
        let key = (wire_id, depth_generation);
        if self.highlight_wire_cache_key != Some(key) {
            self.highlight_wire_cache.clear();
            self.highlight_wire_cache_bytes = 0;
            self.highlight_wire_chunks.clear();
            self.highlight_wire_chunk_bytes = 0;
            self.highlight_wire_cache_key = Some(key);
        }
    }

    /// Keep the unchanged portions of a large regular-wire highlight on the
    /// GPU while a selection marquee changes. Buckets are stable for a handle
    /// and cached only while wire geometry and draw depths are unchanged.
    pub(super) fn highlight_small_wire_chunks(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[&WireModel],
        color: [f32; 4],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        transient: &rustc_hash::FxHashSet<usize>,
    ) -> Vec<WireGpu> {
        const BUCKETS: usize = 32;
        const MIN_WIRES: usize = 512;
        const MAX_BYTES: usize = 32 * 1024 * 1024;
        if wires.len() < MIN_WIRES {
            return WireGpu::from_highlight_refs(
                device, queue, wires, color, depth_map, self.wire_const_bgl.as_ref(),
            );
        }
        let mut buckets: [Vec<&WireModel>; BUCKETS] = std::array::from_fn(|_| Vec::new());
        let mut uncached = Vec::new();
        for &wire in wires {
            let ptr = wire as *const WireModel as usize;
            if transient.contains(&ptr) {
                uncached.push(wire);
            } else if let Some(handle) = wire_gpu::fast_parse_u64(&wire.name) {
                buckets[((handle >> 8) as usize) % BUCKETS].push(wire);
            } else {
                uncached.push(wire);
            }
        }
        let mut output = WireGpu::from_highlight_refs(
            device, queue, &uncached, color, depth_map, self.wire_const_bgl.as_ref(),
        );
        let mut reused = 0;
        let mut rebuilt = 0;
        for (bucket, group) in buckets.iter().enumerate() {
            if group.is_empty() {
                continue;
            }
            let mut members: Vec<usize> = group
                .iter()
                .map(|wire| *wire as *const WireModel as usize)
                .collect();
            members.sort_unstable();
            let key = (bucket as u8, color.map(f32::to_bits));
            if let Some(cached) = self.highlight_wire_chunks.get(&key) {
                if cached.members == members {
                    output.extend(cached.gpu.iter().cloned());
                    reused += 1;
                    continue;
                }
            }
            if let Some(old) = self.highlight_wire_chunks.remove(&key) {
                self.highlight_wire_chunk_bytes = self.highlight_wire_chunk_bytes.saturating_sub(old.bytes);
            }
            let gpu = WireGpu::from_highlight_refs(
                device, queue, group, color, depth_map, self.wire_const_bgl.as_ref(),
            );
            let bytes = gpu
                .iter()
                .fold(0usize, |sum, wire| {
                    sum.saturating_add(
                        usize::try_from(wire.instance_buffer.size()).unwrap_or(usize::MAX),
                    )
                })
                .saturating_add(
                    group
                        .len()
                        .saturating_mul(std::mem::size_of::<wire_gpu::WireConst>()),
                );
            if bytes <= MAX_BYTES.saturating_sub(self.highlight_wire_chunk_bytes) {
                self.highlight_wire_chunk_bytes += bytes;
                self.highlight_wire_chunks.insert(
                    key,
                    HighlightWireChunk {
                        members,
                        gpu: gpu.clone(),
                        bytes,
                    },
                );
            }
            output.extend(gpu);
            rebuilt += 1;
        }
        if crate::perf::enabled() {
            crate::perf_record!("[perf] highlight-chunks reused={reused} rebuilt={rebuilt}");
        }
        output
    }

    fn highlight_regular_wires(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[&WireModel],
        color: [f32; 4],
        source: HighlightSource<'_>,
        lent: Option<LentArena<'_>>,
    ) -> Vec<WireGpu> {
        let HighlightSource { depth_map, annotation_context_wires, .. } = source;
        const MIN_POINTS: usize = 8192;
        if self.highlight_wire_cache_key.is_none() {
            return WireGpu::from_highlight_refs(
                device,
                queue,
                wires,
                color,
                depth_map,
                self.wire_const_bgl.as_ref(),
            );
        }

        let phase = crate::perf::enabled().then(iced::time::Instant::now);
        // Annotation outlines are transient and can share an entity handle
        // with resident wires. Never include them in a resident cache entry.
        let transient: rustc_hash::FxHashSet<usize> = annotation_context_wires
            .iter().map(|wire| wire as *const WireModel as usize).collect();
        // Each wire's handle (None: transient or unnamed) and whether it is a
        // plain run, parsed once and in parallel (SELECT ALL: 100k wires).
        let parsed: Vec<Option<(u64, bool)>> = {
            use crate::par::prelude::*;
            wires
                .par_iter()
                .map(|wire| {
                    if transient.contains(&(*wire as *const WireModel as usize)) {
                        return None;
                    }
                    wire_gpu::fast_parse_u64(&wire.name).map(|handle| {
                        (handle, wire_arena::classify_wire(wire) == wire_arena::WireKind::Regular)
                    })
                })
                .collect()
        };
        // One map keyed by the parsed handle: (total points, wire count,
        // ever-ineligible). `counts` and `wire_counts` previously duplicated
        // the key set with two entries + a set insert per wire.
        let mut counts = rustc_hash::FxHashMap::<u64, (usize, usize, bool)>::default();
        for (wire, parsed) in wires.iter().zip(&parsed) {
            if let Some((handle, regular)) = *parsed {
                let entry = counts.entry(handle).or_default();
                entry.0 += wire.points.len();
                entry.1 += 1;
                entry.2 |= !regular;
            }
        }
        // A large selection (SELECT ALL, a layer's worth) tints every regular
        // object from the resident arena: re-emitting their instances on the
        // CPU took 150 ms for 95k objects. Adjacent objects merge into a few
        // draw ranges. A small selection keeps the per-object threshold.
        const LARGE_SELECTION: usize = 2048;
        let dense_min_points = if counts.len() > LARGE_SELECTION { 0 } else { MIN_POINTS };
        let wire_counts: rustc_hash::FxHashMap<document::Handle, usize> = counts
            .iter()
            .filter(|(_, (points, _, ineligible))| !ineligible && *points >= dense_min_points)
            .map(|(&handle, (_, wire_count, _))| (document::Handle::new(handle), *wire_count))
            .collect();
        let t_count = phase.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        // A slot drawing another slot's arena tints through that arena.
        let source = match (&self.wire_arena, lent) {
            (Some(arena), _) => Some((arena, self.wire_arena_id, self.wire_arena_depth_generation)),
            (None, Some(lent)) => Some((lent.arena, lent.content_id, lent.depth_generation)),
            (None, None) => None,
        };
        let (mut output, reused) = match (source, &self.wire_const_bgl, self.highlight_wire_cache_key) {
            (Some((arena, arena_id, arena_depth)), Some(bgl), Some((wire_id, depth_generation)))
                if arena_id == wire_id && arena_depth == depth_generation =>
            {
                arena.highlight_dense(
                    device,
                    queue,
                    bgl,
                    &wire_counts,
                    color,
                    &mut self.dense_highlight_consts,
                )
            }
            _ => (Vec::new(), rustc_hash::FxHashSet::default()),
        };
        let t_dense = phase.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        let mut groups = rustc_hash::FxHashMap::<u64, Vec<&WireModel>>::default();
        let mut small = Vec::new();
        for (&wire, parsed) in wires.iter().zip(&parsed) {
            if transient.contains(&(wire as *const WireModel as usize)) {
                small.push(wire);
                continue;
            }
            match parsed.map(|(handle, _)| handle) {
                Some(handle) if reused.contains(&document::Handle::new(handle)) => {}
                Some(handle) if counts.get(&handle).map_or(0, |(points, _, _)| *points) >= MIN_POINTS => {
                    groups.entry(handle).or_default().push(wire);
                }
                _ => small.push(wire),
            }
        }
        let t_split = phase.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        output.extend(
            self.highlight_small_wire_chunks(device, queue, &small, color, depth_map, &transient),
        );
        if let Some(started) = phase.filter(|_| wires.len() > 4096) {
            crate::perf_record!(
                "[perf] highlight-regular-detail count={:.1} dense={:.1} split={:.1} small={:.1} wires={} dense_handles={} reused={} small_wires={}",
                t_count.unwrap_or(0.0),
                t_dense.unwrap_or(0.0) - t_count.unwrap_or(0.0),
                t_split.unwrap_or(0.0) - t_dense.unwrap_or(0.0),
                started.elapsed().as_secs_f64() * 1000.0 - t_split.unwrap_or(0.0),
                wires.len(),
                wire_counts.len(),
                reused.len(),
                small.len(),
            );
        }
        for (handle, group) in groups {
            let key = (handle, color.map(f32::to_bits));
            if let Some(cached) = self.highlight_wire_cache.get(&key) {
                output.extend(cached.iter().cloned());
                continue;
            }
            let gpu = self.emit_highlight_group(device, queue, &group, key, depth_map);
            output.extend(gpu);
        }
        output
    }

    /// Emit the wires of one object with many points in the highlight colour,
    /// kept for the next time while the cache has room.
    fn emit_highlight_group(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        group: &[&WireModel],
        key: (u64, [u32; 4]),
        depth_map: &crate::scene::slot_table::DrawDepthMap,
    ) -> Vec<WireGpu> {
        const MAX_CACHE_BYTES: usize = 128 * 1024 * 1024;
        let color = key.1.map(f32::from_bits);
        let gpu = WireGpu::from_highlight_refs(
            device, queue, group, color, depth_map, self.wire_const_bgl.as_ref(),
        );
        let bytes = gpu
            .iter()
            .fold(0usize, |total, wire| {
                total.saturating_add(
                    usize::try_from(wire.instance_buffer.size()).unwrap_or(usize::MAX),
                )
            })
            .saturating_add(
                group
                    .len()
                    .saturating_mul(std::mem::size_of::<wire_gpu::WireConst>()),
            );
        if bytes <= MAX_CACHE_BYTES.saturating_sub(self.highlight_wire_cache_bytes) {
            self.highlight_wire_cache_bytes += bytes;
            self.highlight_wire_cache.insert(key, gpu.clone());
        }
        gpu
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upload_split_highlights(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        selected: &rustc_hash::FxHashSet<document::Handle>,
        hovered: &rustc_hash::FxHashSet<document::Handle>,
        selected_annotation: &std::sync::Arc<Vec<WireModel>>,
        hover_annotation: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        selected_tint: Option<[f32; 4]>,
        wire_id: u64,
        depth_generation: u64,
        refresh_selected: bool,
        refresh_hover: bool,
        hover_key: (u64, u64),
        lent: Option<LentArena<'_>>,
    ) {
        let tint_key = selected_tint.map(|color| color.map(f32::to_bits));
        let selected_cache_ready = self.selected_highlight_gpu_cache.as_ref().is_some_and(|cache| {
            cache.wire_id == wire_id
                && cache.depth_generation == depth_generation
                && cache.tint == tint_key
                && cache.selected == *selected
                && (std::sync::Arc::ptr_eq(&cache.annotation, selected_annotation)
                    || (cache.annotation.is_empty() && selected_annotation.is_empty()))
        });
        let empty = rustc_hash::FxHashSet::default();
        // The committed-selection half only re-emits when the caller says the
        // selection (or the wires under it) changed. Hover-only bumps — every
        // rollover and marquee tick — skip the O(selected) gather, re-emit and
        // re-upload entirely, reusing the cached GPU buffers untouched.
        // The cache key holds every input of the half (content, depths, tint,
        // the set itself, its annotation wires): a generation bump with the
        // same set (a SELECT ending, a pickfirst commit) re-emitted a SELECT
        // ALL for nothing (~170 ms).
        let _ = refresh_selected;
        if !selected_cache_ready {
            self.upload_selected_wires(
                device,
                queue,
                HighlightSource {
                    wires,
                    selected,
                    hovered: &empty,
                    hover_exclude: selected,
                    annotation_context_wires: selected_annotation,
                    depth_map,
                    selected_tint,
                },
                lent,
            );
            self.upload_text_highlight(
                device,
                queue,
                HighlightSource {
                    wires,
                    selected,
                    hovered: &empty,
                    hover_exclude: selected,
                    annotation_context_wires: selected_annotation,
                    depth_map,
                    selected_tint,
                },
            );
            self.selected_highlight_gpu_cache = Some(SelectedHighlightGpuCache {
                wire_id,
                depth_generation,
                tint: tint_key,
                selected: selected.clone(),
                annotation: std::sync::Arc::clone(selected_annotation),
                wires: self.gpu_selected_wires.clone(),
                blocks: self.gpu_selected_block_wires.clone(),
                solid_edges: self.solid_edges.clone(),
                circles: self.gpu_selected_circles.clone(),
                ellipses: self.gpu_selected_ellipses.clone(),
                text: self.text_highlight_gpu.clone(),
                block_text: self.block_text_highlight_gpu.clone(),
            });
        }
        // The hover half re-emits only when it changed. The hover set is
        // `hovered − selected`, so a selection change also changes it. The
        // text uploads are additionally cached on the render-side hover key:
        // a marquee over text-heavy content re-emits the wire instances (the
        // small-chunk cache covers those) but must not re-copy every hovered
        // glyph vertex per tick.
        if refresh_hover {
            // No hover_only set: the inner uploads filter hovered by the
            // real selected set themselves (as the combined path does).
            self.upload_selected_wires(
                device,
                queue,
                HighlightSource {
                    wires,
                    selected: &empty,
                    hovered,
                    hover_exclude: selected,
                    annotation_context_wires: hover_annotation,
                    depth_map,
                    selected_tint,
                },
                lent,
            );
            let cached = self.hover_text_gpu_cache.as_ref();
            if let Some(cache) = cached.filter(|cache| cache.key == hover_key) {
                self.text_highlight_gpu = cache.text.clone();
                self.block_text_highlight_gpu = cache.block_text.clone();
            } else {
                self.upload_text_highlight(
                    device,
                    queue,
                    HighlightSource {
                        wires,
                        selected: &empty,
                        hovered,
                        hover_exclude: selected,
                        annotation_context_wires: hover_annotation,
                        depth_map,
                        selected_tint,
                    },
                );
                self.hover_text_gpu_cache = Some(HoverTextGpuCache {
                    key: hover_key,
                    text: self.text_highlight_gpu.clone(),
                    block_text: self.block_text_highlight_gpu.clone(),
                });
            }
            // Draw committed selection before the current hover, as in the
            // combined overlay.
            let cache = self.selected_highlight_gpu_cache.as_ref();
            fn prepend<T: Clone>(cached: &[T], live: &mut Vec<T>) {
                live.splice(0..0, cached.iter().cloned());
            }
            if let Some(cache) = cache {
                prepend(&cache.wires, &mut self.gpu_selected_wires);
                prepend(&cache.blocks, &mut self.gpu_selected_block_wires);
                prepend(&cache.solid_edges.wires, &mut self.solid_edges.wires);
                prepend(&cache.solid_edges.blocks, &mut self.solid_edges.blocks);
                prepend(&cache.solid_edges.circles, &mut self.solid_edges.circles);
                prepend(&cache.solid_edges.ellipses, &mut self.solid_edges.ellipses);
                prepend(&cache.circles, &mut self.gpu_selected_circles);
                prepend(&cache.ellipses, &mut self.gpu_selected_ellipses);
                prepend(&cache.text, &mut self.text_highlight_gpu);
                prepend(&cache.block_text, &mut self.block_text_highlight_gpu);
            }
        }
    }

    /// Emit the lines of the highlighted objects. The hover-only refresh
    /// passes the real selection as `source.hover_exclude` instead of
    /// materializing `hovered − selected` first.
    pub fn upload_selected_wires(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        source: HighlightSource<'_>,
        lent: Option<LentArena<'_>>,
    ) {
        let HighlightSource {
            wires,
            selected,
            hovered,
            hover_exclude,
            annotation_context_wires,
            ..
        } = source;
        let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
        if selected.is_empty() && hovered.is_empty() && annotation_context_wires.is_empty() {
            self.gpu_selected_wires = vec![];
            self.gpu_selected_block_wires = vec![];
            self.solid_edges = HighlightLines::default();
            self.gpu_selected_circles = vec![];
            self.gpu_selected_ellipses = vec![];
            return;
        }
        // Gather borrowed highlighted wires via the prebuilt index —
        // O(highlighted), no per-wire string parse or deep geometry clone.
        let mut selected_wires: Vec<&WireModel> = Vec::new();
        let mut hover_wires: Vec<&WireModel> = Vec::new();
        // The lines of an object whose faces go into the mask of the solids.
        let mut selected_solids: Vec<&WireModel> = Vec::new();
        let mut hover_solids: Vec<&WireModel> = Vec::new();
        for h in selected {
            let into = if self.mesh_highlight_handles.contains(h) {
                &mut selected_solids
            } else {
                &mut selected_wires
            };
            if let Some(idxs) = self.wire_handle_index.get(&h.value()) {
                debug_assert!(
                    idxs.windows(2).all(|pair| pair[0] <= pair[1]),
                    "wire_handle_index slots must stay ascending",
                );
                for &i in idxs {
                    if let Some(w) = wires.get(i as usize) {
                        if !shows_highlighted(w) {
                            continue;
                        }
                        into.push(w);
                    }
                }
            }
        }
        for h in hovered.iter().filter(|handle| !hover_exclude.contains(handle)) {
            let into = if self.mesh_highlight_handles.contains(h) {
                &mut hover_solids
            } else {
                &mut hover_wires
            };
            if let Some(idxs) = self.wire_handle_index.get(&h.value()) {
                for &i in idxs {
                    if let Some(w) = wires.get(i as usize) {
                        if !shows_highlighted(w) {
                            continue;
                        }
                        into.push(w);
                    }
                }
            }
        }
        for wire in annotation_context_wires {
            if !wire.display_visible {
                continue;
            }
            let solid = !self.mesh_highlight_handles.is_empty()
                && crate::scene::Scene::handle_from_wire_name(
                    wire.name.strip_prefix(MESH_EDGE_PREFIX).unwrap_or(&wire.name),
                )
                .is_some_and(|handle| self.mesh_highlight_handles.contains(&handle));
            match (solid, wire.selected) {
                (true, true) => selected_solids.push(wire),
                (true, false) => hover_solids.push(wire),
                (false, true) => selected_wires.push(wire),
                (false, false) => hover_wires.push(wire),
            }
        }
        let t_gather = perf_started.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        let mut upload = |selected: &[&WireModel], hovered: &[&WireModel]| {
            self.upload_highlight_lines(
                device,
                queue,
                selected,
                hovered,
                source,
                lent,
            )
        };
        let lines = upload(&selected_wires, &hover_wires);
        let solid_edges = upload(&selected_solids, &hover_solids);
        self.gpu_selected_wires = lines.wires;
        self.gpu_selected_block_wires = lines.blocks;
        self.gpu_selected_circles = lines.circles;
        self.gpu_selected_ellipses = lines.ellipses;
        self.solid_edges = solid_edges;
        if let Some(started) = perf_started {
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            if elapsed_ms >= 1.0 {
                let gather = t_gather.unwrap_or(0.0);
                crate::perf_record!(
                    "[perf] wire-highlight-detail gather={gather:.1} upload={:.1}",
                    elapsed_ms - gather,
                );
                crate::perf_record!(
                    "[perf] wire-highlight {:>7.1}ms handles={} wires={}",
                    elapsed_ms,
                    selected.len()
                        + hovered
                            .iter()
                            .filter(|handle| !selected.contains(handle))
                            .count(),
                    selected_wires.len()
                        + hover_wires.len()
                        + selected_solids.len()
                        + hover_solids.len(),
                );
            }
        }
    }

    /// One set of highlighted lines out of `source`, the selected ones in its
    /// tint (`None` with the selection effect off: they show no highlight
    /// then) and the hovered ones in the hover colour.
    fn upload_highlight_lines(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        selected: &[&WireModel],
        hovered: &[&WireModel],
        source: HighlightSource<'_>,
        lent: Option<LentArena<'_>>,
    ) -> HighlightLines {
        let HighlightSource { depth_map, selected_tint: tint, .. } = source;
        let mut out = HighlightLines::default();
        let (mut circles, mut ellipses) = (Vec::new(), Vec::new());
        for (wires, tint) in [(selected, tint), (hovered, Some(WireModel::hover()))] {
            let Some(color) = tint.filter(|_| !wires.is_empty()) else {
                continue;
            };
            let (round, oval, regular, blocks) =
                Self::classify_highlight_wires(wires, tint, depth_map);
            circles.extend(round);
            ellipses.extend(oval);
            out.wires.extend(self.highlight_regular_wires(
                device,
                queue,
                &regular,
                color,
                source,
                lent,
            ));
            out.blocks.extend(BlockWireGpu::from_wires(
                device,
                queue,
                &blocks,
                depth_map,
                tint,
                wire_gpu::BlockWireTarget {
                    const_bgl: &self.block_wire_const_bgl,
                    mode: self.block_wire_mode,
                },
                None,
            ));
        }
        if !circles.is_empty() {
            let label = "viewer.selected_circles";
            out.circles.push(CircleGpu::from_instances(device, queue, label, &circles));
        }
        if !ellipses.is_empty() {
            let label = "viewer.selected_ellipses";
            out.ellipses.push(EllipseGpu::from_instances(device, queue, label, &ellipses));
        }
        out
    }

    /// Build the text-highlight overlay: the glyph quads of just the selected /
    /// hovered text, recoloured (selection blue, hover orange) and drawn over
    /// the base text pass. Uses the same handle→wire index as the selected-wire
    /// overlay, so it is O(highlighted). Empty when nothing is highlighted.
    pub fn upload_text_highlight(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        source: HighlightSource<'_>,
    ) {
        let HighlightSource {
            wires,
            selected,
            hovered,
            hover_exclude,
            annotation_context_wires,
            depth_map,
            selected_tint,
        } = source;
        let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
        if selected.is_empty() && hovered.is_empty() && annotation_context_wires.is_empty() {
            self.text_highlight_gpu.clear();
            self.block_text_highlight_gpu.clear();
            return;
        }
        let mut out: Vec<text_gpu::TextVertex> = Vec::new();
        let mut selected_blocks: Vec<&WireModel> = Vec::new();
        let mut hover_blocks: Vec<&WireModel> = Vec::new();
        // The glyphs at the depth the text pass draws them at: it adds the
        // wire's draw order (`gather_text_verts`). Without it the highlight
        // lay behind its own text and the depth test hid it (#4973).
        fn push_text(
            w: &WireModel,
            tint: [f32; 4],
            depth_map: &crate::scene::slot_table::DrawDepthMap,
            out: &mut Vec<text_gpu::TextVertex>,
        ) {
            let d = wire_gpu::wire_draw_depth(w, depth_map);
            for v in &w.text_verts {
                out.push(text_gpu::TextVertex {
                    color: [tint[0], tint[1], tint[2], v.color[3]],
                    draw_depth: v.draw_depth + d,
                    ..*v
                });
            }
        }
        fn push<'a>(
            index: &rustc_hash::FxHashMap<u64, Vec<u32>>,
            handle_val: u64,
            tint: [f32; 4],
            wires: &'a [WireModel],
            depth_map: &crate::scene::slot_table::DrawDepthMap,
            out: &mut Vec<text_gpu::TextVertex>,
            blocks: &mut Vec<&'a WireModel>,
        ) {
            if let Some(idxs) = index.get(&handle_val) {
                for &i in idxs {
                    if let Some(w) = wires.get(i as usize) {
                        if w.render_instance.is_some() || w.stub().is_some() {
                            blocks.push(w);
                            continue;
                        }
                        push_text(w, tint, depth_map, out);
                    }
                }
            }
        }
        if let Some(tint) = selected_tint {
            // A large selection walks in parallel chunks: SELECT ALL copied
            // ~300k glyph vertices on one thread (60-80 ms).
            use crate::par::prelude::*;
            let handles: Vec<u64> = selected.iter().map(|handle| handle.value()).collect();
            let index = &self.wire_handle_index;
            let parts: Vec<(Vec<text_gpu::TextVertex>, Vec<&WireModel>)> = handles
                .par_chunks(4096)
                .map(|chunk| {
                    let (mut verts, mut blocks) = (Vec::new(), Vec::new());
                    for &handle in chunk {
                        push(index, handle, tint, wires, depth_map, &mut verts, &mut blocks);
                    }
                    (verts, blocks)
                })
                .collect();
            out.reserve(parts.iter().map(|(verts, _)| verts.len()).sum());
            for (verts, blocks) in parts {
                out.extend(verts);
                selected_blocks.extend(blocks);
            }
        }
        for h in hovered.iter().filter(|handle| !hover_exclude.contains(handle)) {
            push(
                &self.wire_handle_index,
                h.value(),
                WireModel::hover(),
                wires,
                depth_map,
                &mut out,
                &mut hover_blocks,
            );
        }
        for wire in annotation_context_wires {
            let tint = if wire.selected {
                selected_tint.unwrap_or(WireModel::SELECTED)
            } else {
                WireModel::hover()
            };
            if !wire.selected || selected_tint.is_some() {
                push_text(wire, tint, depth_map, &mut out);
            }
        }
        let t_gather = perf_started.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        self.text_highlight_gpu = text_gpu::upload_vertices(device, queue, &out);
        let t_upload = perf_started.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        let mut block_gpu = if let Some(tint) = selected_tint {
            text_gpu::upload_block_vertex_refs(
                device,
                queue,
                &selected_blocks,
                depth_map,
                Some(tint),
            )
        } else {
            Vec::new()
        };
        block_gpu.extend(text_gpu::upload_block_vertex_refs(
            device,
            queue,
            &hover_blocks,
            depth_map,
            Some(WireModel::hover()),
        ));
        self.block_text_highlight_gpu = block_gpu;
        if let Some(started) = perf_started {
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            if elapsed_ms >= 1.0 {
                crate::perf_record!(
                    "[perf] text-highlight {:>7.1}ms vertices={} gather={:.1} upload={:.1} blocks={} ",
                    elapsed_ms,
                    out.len(),
                    t_gather.unwrap_or(0.0),
                    t_upload.unwrap_or(0.0) - t_gather.unwrap_or(0.0),
                    selected_blocks.len() + hover_blocks.len(),
                );
            }
        }
    }

    /// The faces of the selected and hovered solids into the halo mask: the
    /// halo rings their outline on screen and leaves their edges and faces
    /// as the frame drew them.
    fn draw_mesh_highlights<'pass>(&'pass self, pass: &mut wgpu::RenderPass<'pass>) {
        // Drawn in the highlight colour, a solid's faces would cover it.
        if !self.halo_glow.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        // Selection / hover highlight reuses index ranges already
        // resident in the chunk buffers; hover never uploads geometry.
        for kind in [MeshHighlightKind::Selected, MeshHighlightKind::Hover] {
            if !self
                .mesh_highlight_draws
                .iter()
                .any(|draw| draw.kind == kind)
            {
                continue;
            }
            for draw in self
                .mesh_highlight_draws
                .iter()
                .filter(|draw| draw.kind == kind)
            {
                let chunk = if draw.range.dynamic {
                    self.gpu_mesh_dynamic.get(draw.range.chunk)
                } else {
                    self.gpu_mesh_batch.get(draw.range.chunk)
                };
                let Some(chunk) = chunk else {
                    continue;
                };
                if draw.range.index_count == 0 {
                    continue;
                }
                pass.set_pipeline(match (kind, chunk.compact_vertices) {
                    (MeshHighlightKind::Selected, false) => {
                        &self.mesh_pipelines.mesh_selected_pipeline
                    }
                    (MeshHighlightKind::Selected, true) => {
                        &self.mesh_pipelines.mesh_plain_selected_pipeline
                    }
                    (MeshHighlightKind::Hover, false) => &self.mesh_pipelines.mesh_hover_pipeline,
                    (MeshHighlightKind::Hover, true) => &self.mesh_pipelines.mesh_plain_hover_pipeline,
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
                if draw.range.transparent {
                    pass.set_index_buffer(
                        chunk.transp_index_buffer.slice(..),
                        wgpu::IndexFormat::Uint32,
                    );
                } else {
                    pass.set_index_buffer(
                        chunk.index_buffer.slice(..),
                        wgpu::IndexFormat::Uint32,
                    );
                }
                pass.draw_indexed(
                    draw.range.index_start
                        ..draw.range.index_start + draw.range.index_count,
                    0,
                    draw.range.instance_start
                        ..draw.range.instance_start + draw.range.instance_count,
                );
            }
        }
    }

    /// The solids' faces and edges in the halo mask.
    fn has_solid_highlights(&self) -> bool {
        !self.solid_edges.is_empty() || !self.mesh_highlight_draws.is_empty()
    }

    pub(super) fn has_wire_highlights(&self) -> bool {
        self.has_solid_highlights() || self.has_line_highlights()
    }

    /// Everything else in the halo mask.
    fn has_line_highlights(&self) -> bool {
        !self.gpu_selected_wires.is_empty()
            || !self.gpu_selected_block_wires.is_empty()
            || !self.gpu_selected_circles.is_empty()
            || !self.gpu_selected_ellipses.is_empty()
            || !self.text_highlight_gpu.is_empty()
            || !self.block_text_highlight_gpu.is_empty()
            || self.hatch_gpu.has_selection()
            || !self.gpu_halo_wires.is_empty()
            || !self.gpu_halo_circles.is_empty()
            || !self.gpu_halo_ellipses.is_empty()
            || self.points.has_highlights()
    }

    pub(super) fn render_wire_highlights(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        raster: Rectangle,
        stencil_ref: u32,
        occluded: bool,
        overlay: Option<&wgpu::TextureView>,
        (solids, lines): (bool, bool),
    ) {
        let multisampled = msaa_samples() > 1;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("selection_xray.render_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: if multisampled {
                    &self.msaa_view
                } else {
                    overlay.unwrap_or(&self.msaa_view)
                },
                depth_slice: None,
                resolve_target: overlay.filter(|_| multisampled),
                ops: wgpu::Operations {
                    load: if overlay.is_some() {
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: if multisampled && overlay.is_some() {
                        wgpu::StoreOp::Discard
                    } else {
                        wgpu::StoreOp::Store
                    },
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
        pass.set_viewport(raster.x, raster.y, raster.width, raster.height, 0.0, 1.0);
        // Selected fills first: the halo rings their outline, the lines on
        // top keep theirs.
        if lines && self.hatch_gpu.has_selection() {
            self.hatch_gpu.draw_selection(&mut pass, &self.selection_uniform_bind_group, stencil_ref);
        }
        pass.set_bind_group(0, &self.selection_uniform_bind_group, &[]);
        if solids {
            self.draw_mesh_highlights(&mut pass);
            pass.set_stencil_reference(stencil_ref);
            self.draw_solid_edge_highlights(&mut pass, occluded);
        }
        if !lines {
            return;
        }
        self.draw_halo_lines(&mut pass);
        pass.set_stencil_reference(stencil_ref);
        if !self.gpu_selected_wires.is_empty() {
            pass.set_pipeline(if occluded {
                &self.wire_pipelines.wire_selection_pipeline
            } else {
                &self.wire_pipelines.wire_xray_pipeline
            });
            for wire in &self.gpu_selected_wires {
                if wire.instance_count > 0 {
                    if let Some(bg) = &wire.const_bind_group {
                        pass.set_bind_group(1, bg.as_ref(), &[]);
                    }
                    pass.set_vertex_buffer(0, wire.instance_buffer.slice(..));
                    pass.draw(
                        0..6,
                        wire.first_instance..wire.first_instance + wire.instance_count,
                    );
                }
            }
        }
        self.points.draw_highlights(
            &mut pass,
            if occluded { &self.point_pipelines.point_selection_pipeline } else { &self.point_pipelines.point_xray_pipeline },
        );
        if !self.gpu_selected_block_wires.is_empty() {
            pass.set_pipeline(if occluded {
                &self.block_wire_pipelines.block_wire_selection_pipeline
            } else {
                &self.block_wire_pipelines.block_wire_xray_pipeline
            });
            for wire in &self.gpu_selected_block_wires {
                if wire.instance_count == 0 {
                    continue;
                }
                bind_and_draw_block_wire(&mut pass, wire);
            }
        }
        if !self.gpu_selected_circles.is_empty() {
            pass.set_pipeline(if occluded {
                &self.circle_pipelines.selection
            } else {
                &self.circle_pipelines.xray
            });
            pass.set_bind_group(0, &self.selection_uniform_bind_group, &[]);
            for cg in &self.gpu_selected_circles {
                if cg.instance_count > 0 {
                    pass.set_vertex_buffer(0, cg.instance_buffer.slice(..));
                    pass.draw(0..6, 0..cg.instance_count);
                }
            }
        }
        if !self.gpu_selected_ellipses.is_empty() {
            pass.set_pipeline(if occluded {
                &self.ellipse_pipelines.selection
            } else {
                &self.ellipse_pipelines.xray
            });
            pass.set_bind_group(0, &self.selection_uniform_bind_group, &[]);
            for eg in &self.gpu_selected_ellipses {
                if eg.instance_count > 0 {
                    pass.set_vertex_buffer(0, eg.instance_buffer.slice(..));
                    pass.draw(0..6, 0..eg.instance_count);
                }
            }
        }
        self.draw_text_highlights(&mut pass);
    }

    /// The edges of the selected and hovered solids.
    fn draw_solid_edge_highlights(&self, pass: &mut wgpu::RenderPass<'_>, occluded: bool) {
        pass.set_pipeline(if occluded {
            &self.wire_pipelines.wire_selection_pipeline
        } else {
            &self.wire_pipelines.wire_xray_pipeline
        });
        for wire in &self.solid_edges.wires {
            draw_wire(pass, wire);
        }
        pass.set_pipeline(if occluded {
            &self.block_wire_pipelines.block_wire_selection_pipeline
        } else {
            &self.block_wire_pipelines.block_wire_xray_pipeline
        });
        for wire in &self.solid_edges.blocks {
            if wire.instance_count > 0 {
                bind_and_draw_block_wire(pass, wire);
            }
        }
        pass.set_bind_group(0, &self.selection_uniform_bind_group, &[]);
        pass.set_pipeline(if occluded {
            &self.circle_pipelines.selection
        } else {
            &self.circle_pipelines.xray
        });
        for circles in &self.solid_edges.circles {
            pass.set_vertex_buffer(0, circles.instance_buffer.slice(..));
            pass.draw(0..6, 0..circles.instance_count);
        }
        pass.set_pipeline(if occluded {
            &self.ellipse_pipelines.selection
        } else {
            &self.ellipse_pipelines.xray
        });
        for ellipses in &self.solid_edges.ellipses {
            pass.set_vertex_buffer(0, ellipses.instance_buffer.slice(..));
            pass.draw(0..6, 0..ellipses.instance_count);
        }
    }

    /// What a command points at, in its own halo colour.
    fn draw_halo_lines(&self, pass: &mut wgpu::RenderPass<'_>) {
        if !self.gpu_halo_wires.is_empty() {
            pass.set_pipeline(&self.wire_pipelines.wire_xray_pipeline);
            for wire in &self.gpu_halo_wires {
                if wire.instance_count > 0 {
                    if let Some(bg) = &wire.const_bind_group {
                        pass.set_bind_group(1, bg.as_ref(), &[]);
                    }
                    pass.set_vertex_buffer(0, wire.instance_buffer.slice(..));
                    pass.draw(0..6, wire.first_instance..wire.first_instance + wire.instance_count);
                }
            }
        }
        if !self.gpu_halo_circles.is_empty() {
            pass.set_pipeline(&self.circle_pipelines.xray);
            pass.set_bind_group(0, &self.selection_uniform_bind_group, &[]);
            for circles in &self.gpu_halo_circles {
                pass.set_vertex_buffer(0, circles.instance_buffer.slice(..));
                pass.draw(0..6, 0..circles.instance_count);
            }
        }
        if !self.gpu_halo_ellipses.is_empty() {
            pass.set_pipeline(&self.ellipse_pipelines.xray);
            pass.set_bind_group(0, &self.selection_uniform_bind_group, &[]);
            for ellipses in &self.gpu_halo_ellipses {
                pass.set_vertex_buffer(0, ellipses.instance_buffer.slice(..));
                pass.draw(0..6, 0..ellipses.instance_count);
            }
        }
    }

    fn draw_text_highlights<'pass>(&'pass self, pass: &mut wgpu::RenderPass<'pass>) {
        if let Some(atlas) = &self.text_atlas_gpu {
            if !self.text_highlight_gpu.is_empty() {
                pass.set_pipeline(&self.text_pipelines.highlight);
                pass.set_bind_group(1, &atlas.bind_group, &[]);
                for text in &self.text_highlight_gpu {
                    text.draw(pass);
                }
            }
        }
        if let Some(atlas) = &self.text_atlas_gpu {
            if !self.block_text_highlight_gpu.is_empty() {
                pass.set_pipeline(&self.text_pipelines.block_highlight);
                pass.set_bind_group(1, &atlas.bind_group, &[]);
                for text in &self.block_text_highlight_gpu {
                    text.draw(pass);
                }
            }
        }
    }

    pub(in crate::scene) fn prepare_wire_highlight_overlay(
        &mut self,
        device: &wgpu::Device,
        separate: bool,
        dirty: bool,
    ) {
        let glow = self.halo_glow.load(std::sync::atomic::Ordering::Relaxed);
        // Switching effects changes both the mask (solid faces) and which
        // intermediate textures are needed, even with an unchanged selection.
        if self.wire_highlight_target.as_ref().is_some_and(|t| t.glow != glow) {
            self.wire_highlight_target = None;
            self.wire_highlight_solids = None;
        }
        self.wire_highlight_dirty = separate && dirty;
        if !separate {
            self.wire_highlight_target = None;
            self.wire_highlight_solids = None;
        } else {
            if self.wire_highlight_target.is_none() && self.has_wire_highlights() {
                self.wire_highlight_target = Some(self.halo_targets(device, glow));
                self.wire_highlight_dirty = true;
            }
            let split = glow && self.has_solid_highlights() && self.has_line_highlights();
            if split != self.wire_highlight_solids.is_some() {
                self.wire_highlight_solids = split.then(|| self.halo_targets(device, glow));
                self.wire_highlight_dirty = true;
            }
        }
    }
}
