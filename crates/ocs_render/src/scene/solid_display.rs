//! Solids and surfaces recoloured, prepared and faded for display.

use super::*;

impl Scene {
    /// Prepare display geometry without changing the entity or resident caches.
    pub fn prepare_solid_model_display(
        &self,
        handle: Handle,
        solid: &ocs_solid::model::Brep,
    ) -> Option<(MeshLodSet, Vec<document::entities::Wire>, [f64; 3])> {
        let color = self
            .session.document
            .get_entity(handle)
            .map(|e| self.render_style(e).0)
            .unwrap_or([0.8, 0.8, 0.85, 1.0]);
        let facet_resolution = self.session.document.header.facet_resolution;
        let chordal_deflection =
            crate::entities::solid3d::display_deflection(&self.session.document.header, facet_resolution);
        let (isolines, planar_isolines) = match self.session.document.get_entity(handle) {
            Some(EntityType::Surface(surface)) => (
                crate::entities::solid3d::surface_isoline_counts(surface),
                Some(crate::entities::solid3d::surface_property_state(surface).isolines),
            ),
            _ => (
                [crate::entities::solid3d::clamp_header_isolines(self.session.document.header.isolines); 2],
                None,
            ),
        };
        let (mut set, wires, center) = crate::scene::model::solid_model::display_from_solid(
            solid,
            color,
            facet_resolution,
            chordal_deflection,
            isolines,
            planar_isolines,
        )?;
        let name = handle.value().to_string();
        for mesh in &mut set.lods {
            mesh.name = name.clone();
        }
        if let Some(entity) = self.session.document.get_entity(handle) {
            crate::scene::model::material_model::resolve_material_with_base(
                &self.session.document,
                entity,
                color,
                None,
                self.models.material_base_dir.as_deref(),
            )
            .apply_to_with_face_overrides(
                &mut set,
                &self.session.document,
                self.models.material_base_dir.as_deref(),
            );
            crate::scene::model::visual_style_model::apply_mesh_visual_style(
                &mut set,
                &self.session.document,
                entity,
            );
        }
        Some((set, wires, center))
    }

    /// Commit a prepared display without tessellating the body a second time.
    pub fn register_prepared_solid_model(
        &mut self,
        handle: Handle,
        solid: ocs_solid::model::Brep,
        display: (MeshLodSet, Vec<document::entities::Wire>, [f64; 3]),
    ) -> bool {
        let (mut set, wires, center) = display;
        // New command results can be prepared before their handle exists.
        // Apply the committed entity's actual style without retessellating.
        if let Some(entity) = self.session.document.get_entity(handle) {
            let color = self.render_style(entity).0;
            for mesh in &mut set.lods {
                mesh.name = handle.value().to_string();
                mesh.color = color;
            }
            crate::scene::model::material_model::resolve_material_with_base(
                &self.session.document,
                entity,
                color,
                None,
                self.models.material_base_dir.as_deref(),
            )
            .apply_to_with_face_overrides(
                &mut set,
                &self.session.document,
                self.models.material_base_dir.as_deref(),
            );
            crate::scene::model::visual_style_model::apply_mesh_visual_style(
                &mut set,
                &self.session.document,
                entity,
            );
        }
        if let Some(entity) = self.session.document.get_entity_mut(handle) {
            let reference = document::types::Vector3::new(center[0], center[1], center[2]);
            match entity {
                EntityType::Solid3D(entity) => {
                    entity.point_of_reference = reference;
                    entity.wires = wires;
                    entity.silhouettes.clear();
                }
                EntityType::Surface(entity) => {
                    entity.point_of_reference = reference;
                    entity.wires = wires;
                    entity.silhouettes.clear();
                }
                _ => {}
            }
        }
        self.models.meshes.insert(handle, set);
        self.models.solid_models.insert(handle, solid);
        self.sync_solid_reference_point(handle);
        self.bump_entities(&[(handle, ChangeKind::Modified)]);
        true
    }

    /// Cache and display a Model-tab kernel solid. A failed preparation leaves
    /// the previous entity, body and mesh untouched.
    pub fn register_solid_model(&mut self, handle: Handle, solid: ocs_solid::model::Brep) -> bool {
        let Some(display) = self.prepare_solid_model_display(handle, &solid) else {
            return false;
        };
        if !display.0.complete
            && matches!(
                self.session.document.solid_history_operation(handle),
                Some(document::objects::SolidHistoryOperation::Loft(_))
            )
        {
            return false;
        }
        self.register_prepared_solid_model(handle, solid, display)
    }

    /// `BACKGROUND` change picks up the new `adapt_to_bg` result without
    /// re-tessellating ACIS geometry. Caller must bump `geometry_epoch`
    /// afterwards so the GPU re-uploads the now-updated colour data.
    pub fn recolor_meshes(&mut self) {
        // Cache colour lookups by handle to avoid borrowing the document
        // re-entrantly through `render_style` inside a `&mut self` loop.
        // Covers both top-level solid meshes and block-definition meshes
        // (instanced per INSERT), so a solid recolours wherever it lives.
        // During REFEDIT, solids outside the edited set render faded.
        let bg = self.view_state.bg_color;
        let materials: HashMap<Handle, crate::scene::model::material_model::MeshMaterial> = self
            .models.meshes
            .keys()
            .chain(self.models.block_meshes.keys())
            .filter_map(|&h| {
                self.session.document.get_entity(h).map(|e| {
                    let color = self.render_style(e).0;
                    let mut material =
                        crate::scene::model::material_model::resolve_material_with_base(
                            &self.session.document,
                            e,
                            color,
                            None,
                            self.models.material_base_dir.as_deref(),
                        );
                    if let Some(keep) = &self.session.visibility.refedit_keep {
                        if !keep.contains(&h) {
                            material.diffuse = crate::scene::cache::block_cache::refedit_fade(
                                material.diffuse,
                                bg,
                                self.display_settings.display_options,
                            );
                        }
                    }
                    if self.models.meshes.contains_key(&h) {
                        material.diffuse = self.count_color(h, material.diffuse, bg);
                    }
                    (h, material)
                })
            })
            .collect();
        for (h, set) in self.models.meshes.iter_mut().chain(self.models.block_meshes.iter_mut()) {
            if let Some(material) = materials.get(h) {
                material.apply_to_with_face_overrides(
                    set,
                    &self.session.document,
                    self.models.material_base_dir.as_deref(),
                );
            }
            if let Some(entity) = self.session.document.get_entity(*h) {
                crate::scene::model::visual_style_model::apply_mesh_visual_style(
                    set,
                    &self.session.document,
                    entity,
                );
            }
            crate::scene::analysis::apply(set);
        }
    }

    /// Re-tessellates the shaded models and recolours them: the surface analysis turned on or
    /// off, or its options changed.
    pub fn invalidate_solid_meshes(&mut self) {
        self.populate_meshes_from_document();
        self.recolor_meshes();
        self.bump_geometry();
    }

    /// Shows the control net of the NURBS surface `handle` (CVSHOW): its rows and columns of
    /// control vertices drawn over the model until hidden.
    pub fn show_control_net(&mut self, handle: Handle, net: &solidcore_ops::surface_cvs::Net) {
        let mut wires = Vec::new();
        let at = |i: usize, j: usize| net.points[i * net.cols + j];
        let line = |points: Vec<[f64; 3]>, k: usize| {
            let mut wire = WireModel::solid_f64(
                format!("cv-net:{}:{k}", handle.value()),
                points,
                WireModel::hover(),
                false,
            );
            wire.set_fixed_screen_width(1.5);
            wire
        };
        for i in 0..net.rows {
            wires.push(line((0..net.cols).map(|j| at(i, j)).collect(), wires.len()));
        }
        for j in 0..net.cols {
            wires.push(line((0..net.rows).map(|i| at(i, j)).collect(), wires.len()));
        }
        self.highlights.cv_net_wires.insert(handle, wires);
    }

    /// Hides every control net shown (CVHIDE).
    pub fn hide_control_nets(&mut self) {
        self.highlights.cv_net_wires.clear();
    }

    /// Whether the control net of `handle` is shown.
    pub fn control_net_shown(&self, handle: Handle) -> bool {
        self.highlights.cv_net_wires.contains_key(&handle)
    }

    /// Recolour only the named cached solids after a property edit.
    pub fn recolor_meshes_for_handles(&mut self, handles: &[Handle]) {
        let bg = self.view_state.bg_color;
        let materials: HashMap<Handle, crate::scene::model::material_model::MeshMaterial> = handles
            .iter()
            .filter(|handle| {
                self.models.meshes.contains_key(handle) || self.models.block_meshes.contains_key(handle)
            })
            .filter_map(|&handle| {
                self.session.document.get_entity(handle).map(|entity| {
                    let color = self.render_style(entity).0;
                    let mut material =
                        crate::scene::model::material_model::resolve_material_with_base(
                            &self.session.document,
                            entity,
                            color,
                            None,
                            self.models.material_base_dir.as_deref(),
                        );
                    if self
                        .session.visibility.refedit_keep
                        .as_ref()
                        .is_some_and(|keep| !keep.contains(&handle))
                    {
                        material.diffuse =
                            crate::scene::cache::block_cache::refedit_fade(material.diffuse, bg, self.display_settings.display_options);
                    }
                    if self.models.meshes.contains_key(&handle) {
                        material.diffuse = self.count_color(handle, material.diffuse, bg);
                    }
                    (handle, material)
                })
            })
            .collect();
        for handle in handles {
            let Some(material) = materials.get(handle) else {
                continue;
            };
            if let Some(set) = self.models.meshes.get_mut(handle) {
                material.apply_to_with_face_overrides(
                    set,
                    &self.session.document,
                    self.models.material_base_dir.as_deref(),
                );
                if let Some(entity) = self.session.document.get_entity(*handle) {
                    crate::scene::model::visual_style_model::apply_mesh_visual_style(
                        set,
                        &self.session.document,
                        entity,
                    );
                }
                crate::scene::analysis::apply(set);
            } else if let Some(set) = self.models.block_meshes.get_mut(handle) {
                material.apply_to_with_face_overrides(
                    set,
                    &self.session.document,
                    self.models.material_base_dir.as_deref(),
                );
                if let Some(entity) = self.session.document.get_entity(*handle) {
                    crate::scene::model::visual_style_model::apply_mesh_visual_style(
                        set,
                        &self.session.document,
                        entity,
                    );
                }
            }
        }
    }

    /// Enter / leave the REFEDIT fade. `keep` holds the edited entities (left
    /// bright); everything else renders faded. Re-tessellates wires and
    /// recolours solids so the change shows immediately. (#136)
    pub fn set_refedit_keep(&mut self, keep: Option<HashSet<Handle>>) {
        self.caches.refedit_base.get_mut().take();
        self.session.visibility.refedit_keep = keep;
        self.recolor_meshes();
        // Fading is applied after the raw per-entity tessellation memo is read;
        // keep those expensive wires and only rebuild the resident assembly.
        self.bump_geometry_no_blocks();
    }

    /// The named blocks imported for REFEDIT were created directly in the
    /// document. Include their members in the draw-order update alongside the
    /// working copies, before the fade requests a full redraw.
    pub fn begin_refedit_display(&mut self, keep: HashSet<Handle>, blocks: Vec<String>) {
        if !blocks.is_empty() {
            let mut members = Vec::new();
            for name in &blocks {
                if let Some(record) = self.session.document.block_records.get(name) {
                    // A full depth map uses Document::entities(), which
                    // excludes the BLOCK and ENDBLK markers.
                    members.extend(record.entity_handles.iter().map(|&h| (h, ChangeKind::Added)));
                }
            }
            self.mark_block_definitions_dirty(blocks);
            self.bump_entities_restyled(&members);
        }
        self.set_refedit_fade_preserving_depth(Some(keep));
    }

    /// Discard removes working copies and temporary definitions through the
    /// normal erase journal. The edited reference itself was never replaced.
    pub fn discard_refedit_display(&mut self) {
        self.set_refedit_fade_preserving_depth(None);
    }

    fn set_refedit_fade_preserving_depth(&mut self, keep: Option<HashSet<Handle>>) {
        // A recolour doesn't reorder anything. Settle a warm depth map while
        // additions and removals are replayable so unchanged block definitions
        // retain their cached depths. Leave a cold map lazy.
        if self.caches.draw_depth_cache.get_mut().is_some() {
            self.update_draw_depth_map(keep.is_some());
        }
        self.set_refedit_keep(keep);
        if let Some(cache) = self.caches.draw_depth_cache.get_mut() {
            cache.epoch = self.epochs.geometry_epoch;
        }
    }

    /// Enter / leave the COUNT colouring; a no-op when nothing changed.
    /// Entering or leaving fades or restores the whole drawing; a change
    /// inside count mode recolours only the objects whose colour changed.
    pub fn set_count_display(&mut self, display: Option<CountDisplay>) {
        if self.highlights.count_display == display {
            return;
        }
        let old = std::mem::replace(&mut self.highlights.count_display, display);
        let (Some(old), Some(new)) = (old, self.highlights.count_display.as_ref()) else {
            self.caches.hatch_cache.borrow_mut().clear();
            self.recolor_meshes();
            self.bump_geometry_no_blocks();
            return;
        };
        let recoloured = (old.color, old.error_color) != (new.color, new.error_color);
        let class = |d: &CountDisplay, h: &Handle| (d.errors.contains(h), d.counted.contains(h));
        let changed: Vec<Handle> = old
            .counted
            .iter()
            .chain(&old.errors)
            .chain(&new.counted)
            .chain(&new.errors)
            .copied()
            .collect::<HashSet<Handle>>()
            .into_iter()
            .filter(|h| recoloured || class(&old, h) != class(new, h))
            .collect();
        self.recolor_meshes_for_handles(&changed);
        let changes: Vec<(Handle, ChangeKind)> = changed
            .into_iter()
            .map(|h| (h, ChangeKind::Modified))
            .collect();
        self.bump_entities_restyled(&changes);
    }

    /// The colour count mode gives an object drawn as part of `handle` (a
    /// top-level entity): the count colours, else faded; unchanged outside
    /// count mode.
    pub fn count_color(&self, handle: Handle, color: [f32; 4], bg: [f32; 4]) -> [f32; 4] {
        let color = if self.visibility_revealed(handle) {
            crate::scene::cache::block_cache::fade_toward_bg(color, bg)
        } else {
            color
        };
        let Some(count) = &self.highlights.count_display else {
            return color;
        };
        let [r, g, b, _] = if count.errors.contains(&handle) {
            count.error_color
        } else if count.counted.contains(&handle) {
            count.color
        } else {
            return crate::scene::cache::block_cache::fade_toward_bg(color, bg);
        };
        [r, g, b, color[3]]
    }

    /// Fade the colours of wires that belong to entities outside the REFEDIT
    /// keep set (no-op when not editing). The geometry is untouched, so
    /// hit-testing still works on faded entities. In count mode the counted
    /// references and the duplicates take the count colours instead.
    pub(super) fn apply_refedit_fade(&self, wires: &mut Vec<WireModel>, bg: [f32; 4]) {
        // Block copies kept as stubs draw in their prototype's colour; while
        // copies are recoloured one by one they are expanded instead.
        if (self.highlights.count_display.is_some()
            || self.session.visibility.refedit_keep.is_some()
            || self.session.visibility.block_visibility_reveal)
            && wires.iter().any(|wire| wire.stub().is_some())
        {
            *wires = crate::scene::model::instance_model::expand_stubs(wires).into_owned();
        }
        // Only the copies that are resolved review notes are expanded to be
        // faded: the rest of the drawing keeps its instancing.
        let resolved = &self.session.visibility.resolved_notes;
        let resolved_stub = |wire: &WireModel| {
            wire.stub().is_some()
                && Self::handle_from_wire_name(&wire.name).is_some_and(|h| resolved.contains(&h))
        };
        if !resolved.is_empty() && wires.iter().any(resolved_stub) {
            let mut expanded = Vec::with_capacity(wires.len());
            for wire in wires.drain(..) {
                if resolved_stub(&wire) {
                    expanded.extend(
                        crate::scene::model::instance_model::expand_stubs(std::slice::from_ref(
                            &wire,
                        ))
                        .into_owned(),
                    );
                } else {
                    expanded.push(wire);
                }
            }
            *wires = expanded;
        }
        if let Some(count) = &self.highlights.count_display {
            for w in wires.iter_mut() {
                let (color, class) = match Self::handle_from_wire_name(&w.name) {
                    Some(h) if count.errors.contains(&h) => (count.error_color, 2u64),
                    Some(h) if count.counted.contains(&h) => (count.color, 1),
                    _ => (
                        crate::scene::cache::block_cache::fade_toward_bg(w.color, bg),
                        0,
                    ),
                };
                w.color = color;
                // Instances of one definition draw in one colour: counted and
                // duplicate references get instance groups of their own.
                // ponytail: tags the two top bits of the source id, which the
                // id counter never reaches.
                if let Some(instance) = w.render_instance.as_deref_mut() {
                    instance.source_id |= class << 62;
                }
            }
        }
        if self.session.visibility.block_visibility_reveal {
            for wire in wires.iter_mut() {
                if Self::handle_from_wire_name(&wire.name)
                    .is_some_and(|handle| self.visibility_revealed(handle))
                {
                    wire.color = crate::scene::cache::block_cache::fade_toward_bg(wire.color, bg);
                    if !wire.text_verts.is_empty() {
                        for vertex in &mut wire.text_verts {
                            vertex.color =
                                crate::scene::cache::block_cache::fade_toward_bg(vertex.color, bg);
                        }
                    }
                }
            }
        }
        // A resolved review note draws faded, like a revealed object.
        if !self.session.visibility.resolved_notes.is_empty() {
            for wire in wires.iter_mut() {
                if Self::handle_from_wire_name(&wire.name)
                    .is_some_and(|handle| self.session.visibility.resolved_notes.contains(&handle))
                {
                    wire.color = crate::scene::cache::block_cache::fade_toward_bg(wire.color, bg);
                    for vertex in &mut wire.text_verts {
                        vertex.color =
                            crate::scene::cache::block_cache::fade_toward_bg(vertex.color, bg);
                    }
                }
            }
        }
        if !self.session.visibility.revealed.is_empty() {
            for wire in wires.iter_mut() {
                if Self::handle_from_wire_name(&wire.name)
                    .is_some_and(|handle| self.reveal_only(handle))
                {
                    wire.color = crate::scene::cache::block_cache::fade_toward_bg(wire.color, bg);
                    if !wire.text_verts.is_empty() {
                        for vertex in &mut wire.text_verts {
                            vertex.color =
                                crate::scene::cache::block_cache::fade_toward_bg(vertex.color, bg);
                        }
                    }
                }
            }
        }
        let Some(keep) = &self.session.visibility.refedit_keep else {
            return;
        };
        for w in wires.iter_mut() {
            let handle = Self::handle_from_wire_name(&w.name);
            // A DWF underlay's page stays as it is outside the working set,
            // like an image or a PDF page; only its frame fades. A DGN
            // underlay's content fades with everything else.
            let dwf_page = w.is_display_only()
                && handle.is_some_and(|h| {
                    matches!(
                        self.session.document.get_entity(h),
                        Some(EntityType::Underlay(u))
                            if u.underlay_type == document::entities::UnderlayType::Dwf
                    )
                });
            let keep_bright = dwf_page || handle.is_some_and(|h| keep.contains(&h));
            if !keep_bright {
                w.color = crate::scene::cache::block_cache::refedit_fade(w.color, bg, self.display_settings.display_options);
            }
        }
    }
}
