use super::*;

#[derive(Clone)]
pub(in crate::scene) struct DynamicPreviewCache {
    insert: Handle,
    definition: Handle,
    pub(in crate::scene) geometry_epoch: u64,
    block_epoch: u64,
    next_handle: u64,
    objects_len: usize,
    scoped: Document,
    last_eval: Option<(
        Handle,
        crate::scene::block_actions::Value,
        Vec<WireModel>,
        Vec<HatchModel>,
    )>,
}

fn block_has_hatch(
    document: &Document,
    block_name: &str,
    visited: &mut rustc_hash::FxHashSet<String>,
) -> bool {
    if !visited.insert(block_name.to_string()) {
        return false;
    }
    let Some(record) = document.block_records.get(block_name) else {
        return false;
    };
    for &h in &record.entity_handles {
        match document.get_entity(h) {
            Some(EntityType::Hatch(_)) => return true,
            Some(EntityType::Insert(nested))
                if block_has_hatch(document, &nested.block_name, visited) =>
            {
                return true
            }
            _ => {}
        }
    }
    false
}

impl Scene {
    /// Evaluate `parameter` on `insert` using a cached scoped document and
    /// value memoization, then render its preview wires and hatches.
    pub fn dynamic_block_parameter_preview(
        &mut self,
        handle: Handle,
        definition: Handle,
        parameter: Handle,
        local: crate::scene::block_actions::Value,
    ) -> Option<(Vec<WireModel>, Vec<HatchModel>)> {
        let geometry_epoch = self.epochs.geometry_epoch;
        let block_epoch = self.epochs.block_epoch;
        let next_handle = self.session.document.next_handle();
        let objects_len = self.session.document.objects.len();
        let cache_valid = self.caches.dynamic_preview_cache.as_ref().is_some_and(|c| {
            c.insert == handle
                && c.definition == definition
                && c.geometry_epoch == geometry_epoch
                && c.block_epoch == block_epoch
                && c.next_handle == next_handle
                && c.objects_len == objects_len
        });
        if !cache_valid {
            let scoped = crate::scene::block_actions::instance::scoped_document_for_insert(
                &self.session.document,
                handle,
                definition,
            );
            self.caches.dynamic_preview_cache = Some(DynamicPreviewCache {
                insert: handle,
                definition,
                geometry_epoch,
                block_epoch,
                next_handle,
                objects_len,
                scoped,
                last_eval: None,
            });
        }
        if let Some(cache) = self.caches.dynamic_preview_cache.as_ref() {
            if let Some((cached_param, cached_val, wires, hatches)) = &cache.last_eval {
                if *cached_param == parameter && *cached_val == local {
                    return Some((wires.clone(), hatches.clone()));
                }
            }
        }
        let scoped = &self.caches.dynamic_preview_cache.as_ref()?.scoped;
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let staged = crate::scene::block_actions::instance::evaluate_value(
            scoped,
            handle,
            parameter,
            local,
        )
        .ok()?;
        let evaluate_ms = crate::perf::elapsed_ms(started);
        let preview_doc = staged.as_ref().unwrap_or(scoped);
        let (wires, hatches) = self.reference_document_preview(preview_doc, handle)?;
        if let Some(started) = started {
            crate::perf_record!(
                "[perf] block-grip-preview evaluate={evaluate_ms:.2}ms tessellate={:.2}ms",
                started.elapsed().as_secs_f64() * 1000.0 - evaluate_ms,
            );
        }
        if let Some(cache) = self.caches.dynamic_preview_cache.as_mut() {
            cache.last_eval = Some((parameter, local, wires.clone(), hatches.clone()));
        }
        Some((wires, hatches))
    }

    /// Render an evaluated reference without installing its transient document
    /// or representation in the resident scene/cache.
    pub fn reference_document_preview(
        &self,
        document: &Document,
        handle: Handle,
    ) -> Option<(Vec<WireModel>, Vec<HatchModel>)> {
        let entity @ EntityType::Insert(insert) = document.get_entity(handle)? else {
            return None;
        };
        let (bg, anno, annotation, paper) = self.tessellation_style();
        let depths = self.draw_depth_map();
        let cache = cache::block_cache::BlockCache::build_for_block(
            document,
            &insert.block_name,
            cache::block_cache::BlockBuild {
                anno_scale: anno,
                annotation_scale_handle: annotation,
                all_visible: self.annotation_all_visible(),
                bg_color: bg,
                viewport: self.session.active_viewport,
                depth_map: depths.as_ref(),
                display_options: self.display_settings.display_options,
            },
        );
        let wires = tessellate_entity(
            document,
            &self.session.selection_set.selected,
            self.session.active_viewport,
            bg,
            anno,
            annotation,
            entity,
            Some(&cache),
            None,
            None,
            paper.then_some(1.0),
            self.session.visibility.reference_only.handles(),
            self.display_settings.display_options,
        );
        let hatches = if block_has_hatch(
            document,
            &insert.block_name,
            &mut rustc_hash::FxHashSet::default(),
        ) {
            let frozen: rustc_hash::FxHashSet<Handle> = self
                .interaction_viewport_frozen_layers()
                .into_iter()
                .flatten()
                .copied()
                .collect();
            let targets = [handle].into_iter().collect();
            let block = self.interaction_block_handle();
            let viewport = self.session.active_viewport;
            self.instanced_hatch_models_for_document(
                document,
                &self.view_spec(block, None, annotation, Some(&frozen), viewport).with_bg(bg),
                crate::scene::entity::FillWalk {
                    tint_selected: true,
                    targets: Some(&targets),
                    include_preview_hidden: true,
                    plot_only: false,
                },
            )
        } else {
            Vec::new()
        };
        Some((wires, hatches))
    }

    #[doc(hidden)]
    pub fn bench_setup_dynamic_block_scene(
        background_lines: usize,
        background_hatches: usize,
        block_lines: usize,
    ) -> (Self, Handle, Handle, Handle) {
        use crate::scene::{
            block_actions as actions, block_distance_parameter as distance,
            block_orientation_parameter as orientation,
        };
        use document::entities::{BoundaryEdge, BoundaryPath, Hatch, Insert, Line, PolylineEdge};
        use document::types::Vector2;
        use document::Vector3;
        use glam::DVec3;

        let mut scene = Scene::new();
        for i in 0..background_lines {
            let y = (i as f64) * 2.0;
            let mut line = Line::new();
            line.start = Vector3::new(100.0, y, 0.0);
            line.end = Vector3::new(200.0, y, 0.0);
            scene.add_entity(EntityType::Line(line));
        }
        for i in 0..background_hatches {
            let mut hatch = Hatch::new();
            hatch.is_solid = true;
            let mut path = BoundaryPath::new();
            let base = 500.0 + (i as f64) * 5.0;
            path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
                vec![
                    Vector2::new(base, 0.0),
                    Vector2::new(base + 3.0, 0.0),
                    Vector2::new(base + 3.0, 3.0),
                    Vector2::new(base, 3.0),
                ],
                true,
            )));
            hatch.paths.push(path);
            scene.add_entity(EntityType::Hatch(Box::new(hatch)));
        }

        let mut block_entities = Vec::with_capacity(block_lines + 1);
        for i in 0..block_lines {
            let y = (i as f64) * 0.2;
            let mut line = Line::new();
            line.start = Vector3::new(0.0, y, 0.0);
            line.end = Vector3::new(10.0, y, 0.0);
            block_entities.push(EntityType::Line(line));
        }
        let mut hatch = Hatch::new();
        hatch.is_solid = true;
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            vec![
                Vector2::new(1.0, 0.0),
                Vector2::new(9.0, 0.0),
                Vector2::new(9.0, 2.0),
                Vector2::new(1.0, 2.0),
            ],
            true,
        )));
        hatch.paths.push(path);
        block_entities.push(EntityType::Hatch(Box::new(hatch)));
        scene.define_block_raw("DynBenchBlock", Vector3::ZERO, block_entities);
        let block = scene
            .session.document
            .block_records
            .get("DynBenchBlock")
            .expect("block record");
        let def = block.handle;
        let targets = block.entity_handles.clone();

        let stretch_param = distance::create_with(
            &mut scene.session.document,
            def,
            distance::Kind::Linear,
            distance::ParameterPoints {
                base: Vector3::ZERO,
                end: Vector3::new(10.0, 0.0, 0.0),
                label: Vector3::new(5.0, -2.0, 0.0),
            },
            None,
            None,
        )
        .expect("linear parameter");
        let frame = [DVec3::new(5.0, -2.0, 0.0), DVec3::new(12.0, 12.0, 0.0)];
        actions::create_with_frame_points(
            &mut scene.session.document,
            def,
            actions::Kind::Stretch,
            stretch_param,
            None,
            &targets[..block_lines],
            actions::ActionPlace {
                location: DVec3::new(10.0, 0.0, 0.0),
                frame: Some(&frame),
                array_offsets: None,
            },
        )
        .expect("stretch action");

        let flip_param = orientation::create_with_label(
            &mut scene.session.document,
            def,
            orientation::Kind::Flip,
            orientation::ParameterPoints {
                base: Vector3::new(5.0, 0.0, 0.0),
                end: Vector3::new(5.0, 5.0, 0.0),
                reference: Vector3::new(6.0, 2.5, 0.0),
            },
            None,
            None,
        )
        .expect("flip parameter");
        actions::create_with_frame_points(
            &mut scene.session.document,
            def,
            actions::Kind::Flip,
            flip_param,
            None,
            &targets[..block_lines],
            actions::ActionPlace {
                location: DVec3::new(5.0, 2.5, 0.0),
                frame: None,
                array_offsets: None,
            },
        )
        .expect("flip action");

        orientation::create_with_label(
            &mut scene.session.document,
            def,
            orientation::Kind::Alignment,
            orientation::ParameterPoints {
                base: Vector3::ZERO,
                end: Vector3::new(0.0, 1.0, 0.0),
                reference: Vector3::ZERO,
            },
            None,
            None,
        )
        .expect("alignment parameter");

        let insert = Insert::new("DynBenchBlock", Vector3::ZERO);
        let insert_handle = scene.add_entity(EntityType::Insert(Box::new(insert)));
        scene.dynamic_representation(insert_handle);

        (scene, insert_handle, stretch_param, flip_param)
    }

    #[doc(hidden)]
    pub fn bench_block_parameter_preview(
        &mut self,
        handle: Handle,
        parameter: Handle,
        local_point: glam::DVec3,
    ) -> Option<(Vec<WireModel>, Vec<HatchModel>)> {
        let def = crate::scene::block_actions::instance::definition(&self.session.document, handle)?;
        self.dynamic_block_parameter_preview(
            handle,
            def,
            parameter,
            crate::scene::block_actions::Value::Point(local_point),
        )
    }

    #[doc(hidden)]
    pub fn bench_block_flip_preview(
        &mut self,
        handle: Handle,
        parameter: Handle,
        flipped: bool,
    ) -> Option<(Vec<WireModel>, Vec<HatchModel>)> {
        let def = crate::scene::block_actions::instance::definition(&self.session.document, handle)?;
        self.dynamic_block_parameter_preview(
            handle,
            def,
            parameter,
            crate::scene::block_actions::Value::Flip(flipped),
        )
    }

    #[doc(hidden)]
    pub fn bench_setup_visibility_scene(
        background_lines: usize,
        other_blocks: usize,
        entities_per_block: usize,
    ) -> (Self, Handle, Handle, Handle) {
        use crate::scene::block_visibility;
        use document::entities::{Insert, Line};
        use document::Vector3;

        let mut scene = Scene::new();
        for i in 0..background_lines {
            let y = (i as f64) * 2.0;
            let mut line = Line::new();
            line.start = Vector3::new(100.0, y, 0.0);
            line.end = Vector3::new(200.0, y, 0.0);
            scene.add_entity(EntityType::Line(line));
        }
        for b in 0..other_blocks {
            let name = format!("OtherBlock_{b}");
            let mut ents = Vec::with_capacity(entities_per_block);
            for j in 0..entities_per_block {
                let mut line = Line::new();
                line.start = Vector3::new(0.0, (j as f64) * 0.5, 0.0);
                line.end = Vector3::new(5.0, (j as f64) * 0.5, 0.0);
                ents.push(EntityType::Line(line));
            }
            scene.define_block_raw(&name, Vector3::ZERO, ents);
            let mut ins = Insert::new(&name, Vector3::new((b as f64) * 10.0, -50.0, 0.0));
            ins.common.handle = Handle::NULL;
            scene.add_entity(EntityType::Insert(Box::new(ins)));
        }

        let mut vis_ents = Vec::with_capacity(entities_per_block);
        for j in 0..entities_per_block {
            let mut line = Line::new();
            line.start = Vector3::new(0.0, (j as f64) * 0.5, 0.0);
            line.end = Vector3::new(8.0, (j as f64) * 0.5, 0.0);
            vis_ents.push(EntityType::Line(line));
        }
        scene.define_block_raw("VisBenchBlock", Vector3::ZERO, vis_ents);
        let block = scene
            .session.document
            .block_records
            .get("VisBenchBlock")
            .expect("vis block");
        let def = block.handle;
        let members = block.entity_handles.clone();
        let param = block_visibility::create(&mut scene.session.document, def, Vector3::ZERO)
            .expect("visibility parameter");
        block_visibility::add_state(&mut scene.session.document, param, "Alt", 0)
            .expect("add visibility state");
        let half = members.len() / 2;
        block_visibility::set_visible(&mut scene.session.document, param, 0, &members[half..], false);
        block_visibility::set_visible(&mut scene.session.document, param, 1, &members[..half], false);
        block_visibility::finish_editing(&mut scene.session.document, def);

        let insert = Insert::new("VisBenchBlock", Vector3::ZERO);
        let insert_handle = scene.add_entity(EntityType::Insert(Box::new(insert)));
        // Warm up caches just like an open drawing in the viewport.
        let cam = scene.view_state.camera.borrow().clone();
        let _ = scene.model_tile_wires_arc(0, &cam, 1.0, 1.0);
        (scene, insert_handle, def, param)
    }

    #[doc(hidden)]
    pub fn bench_switch_visibility_state(
        &mut self,
        insert_handle: Handle,
        def_block: Handle,
        param_handle: Handle,
        state_idx: usize,
    ) -> usize {
        self.visibility_representation(insert_handle);
        let anon_name = match self.session.document.get_entity(insert_handle) {
            Some(EntityType::Insert(ins)) => ins.block_name.clone(),
            _ => return 0,
        };
        let def_handles = crate::scene::block_authoring::members(&self.session.document, def_block);
        let anon_block = self
            .session.document
            .block_records
            .iter()
            .find(|b| b.name == anon_name)
            .map(|b| b.handle)
            .expect("anon block");
        let anon_handles = crate::scene::block_authoring::members(&self.session.document, anon_block);
        let shown = crate::scene::block_visibility::state_visibility(
            &self.session.document,
            param_handle,
            state_idx,
        );
        for (idx, h) in anon_handles.iter().enumerate() {
            if let Some(Some(visible)) = shown.get(idx).copied() {
                if let Some(e) = self.session.document.get_entity_mut(*h) {
                    e.common_mut().invisible =
                        !visible || crate::scene::block_construction::is_construction(e.common());
                }
            }
        }
        let _ = def_handles.len();
        self.bump_block_visibility(insert_handle, &anon_name);
        let cam = self.view_state.camera.borrow().clone();
        self.model_tile_wires_arc(0, &cam, 1.0, 1.0).len()
    }
}
