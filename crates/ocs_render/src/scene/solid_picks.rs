//! Solids and paths under a click, a box or a lasso, and the faces picked on them.

use super::*;

impl Scene {
    /// Top-level solid handles caught by a rectangular selection box,
    /// past those in `decided` (already caught some other way).
    pub fn mesh_box_hit(
        &self,
        a: iced::Point,
        b: iced::Point,
        crossing: bool,
        view: PickView,
        decided: Option<&HashSet<Handle>>,
    ) -> Vec<Handle> {
        let PickView { view_rot, eye, bounds } = view;
        let meshes = self.interaction_meshes_arc();
        let lookup = self.mesh_pick_lookup(&meshes);
        let boxes = self.mesh_pick_boxes(&meshes);
        let handles: Vec<Handle> = lookup.keys().copied().collect();
        let mut out = Vec::new();
        for handle in handles {
            if decided.is_some_and(|decided| decided.contains(&handle)) {
                continue;
            }
            if matches!(
                self.session.document.get_entity(handle),
                Some(EntityType::Insert(_))
            ) {
                continue;
            }
            let Some(indices) = lookup.get(&handle) else {
                continue;
            };
            let test = |set: &MeshLodSet| {
                set.geometry_lods().first().is_some_and(|mesh| {
                    // A solid clear inside or clear outside the box is told
                    // from the box around its vertices.
                    let told = boxes
                        .get(&(std::ptr::from_ref(mesh) as usize))
                        .and_then(|local| {
                            pick::hit_test::box_hit_from_bounds(
                                a,
                                b,
                                local,
                                set.instance_transform,
                                view_rot,
                                eye,
                                bounds,
                            )
                        });
                    told.unwrap_or_else(|| {
                        !pick::hit_test::mesh_box_hit(
                            a,
                            b,
                            crossing,
                            std::iter::once((handle, mesh, set.instance_transform)),
                            view_rot,
                            eye,
                            bounds,
                        )
                        .is_empty()
                    })
                })
            };
            let mut sets = indices
                .iter()
                .filter_map(|&index| meshes.get(index as usize).map(Arc::as_ref));
            let hit = if crossing {
                sets.any(test)
            } else {
                let mut count = 0;
                sets.all(|set| {
                    count += 1;
                    test(set)
                }) && count > 0
            };
            if hit {
                out.push(handle);
            }
        }
        out
    }

    /// Top-level solid handles caught by a lasso polygon.
    /// Everything a picked path takes, gathered from every kind of geometry the
    /// selection can reach: wires, hatches, hatches inside blocks, meshes and
    /// block meshes, narrowed first to what the path's own bounds can touch.
    ///
    /// `open_fence` distinguishes the two gestures that arrive here. A fence is
    /// a line drawn through the drawing and takes only what it actually cuts; a
    /// polygon closes back on itself and can also take what it encloses, or
    /// merely touches when `crossing`. The lasso and the Fence / WPolygon /
    /// CPolygon keywords both come through this, so they cannot drift apart on
    /// which geometry they remember to look at. (#596)
    #[allow(clippy::too_many_arguments)]
    pub fn path_hit_handles(
        &self,
        poly_pts: &[iced::Point],
        crossing: bool,
        open_fence: bool,
        all_wires: WireSet,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        to_world: impl Fn(iced::Point) -> glam::DVec3,
    ) -> Vec<Handle> {
        let world_aabb = poly_pts.iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |mut aabb, &point| {
                let world = to_world(point);
                aabb[0] = aabb[0].min(world.x);
                aabb[1] = aabb[1].min(world.y);
                aabb[2] = aabb[2].max(world.x);
                aabb[3] = aabb[3].max(world.y);
                aabb
            },
        );
        let screen_rect = poly_pts.iter().fold(
            [
                f32::INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
            ],
            |mut rect, point| {
                rect[0] = rect[0].min(point.x);
                rect[1] = rect[1].min(point.y);
                rect[2] = rect[2].max(point.x);
                rect[3] = rect[3].max(point.y);
                rect
            },
        );
        let WireSet { wires, points } = all_wires;
        let area_candidates = self.interaction_box_candidates(
            wires,
            world_aabb,
            screen_rect,
            view_rot,
            eye,
            bounds,
        );
        let candidate_handles = self.interaction_candidate_handles(&area_candidates);
        let wire_hits = if open_fence {
            crate::scene::pick::hit_test::poly_fence_hit(
                poly_pts,
                &area_candidates,
                view_rot,
                eye,
                bounds,
            )
        } else {
            crate::scene::pick::hit_test::poly_hit(
                poly_pts,
                crossing,
                &area_candidates,
                view_rot,
                eye,
                bounds,
            )
        };
        let mut handles: Vec<Handle> = wire_hits
            .into_iter()
            .filter_map(Self::handle_from_wire_name)
            .collect();
        let area = PointArea { aabb: world_aabb, rect: screen_rect, view_rot, eye, bounds };
        handles.extend(points.handles_hit(&area, false, None, |wires| {
            use crate::scene::pick::hit_test::{poly_fence_hit, poly_hit};
            let hits = if open_fence {
                poly_fence_hit(poly_pts, wires, view_rot, eye, bounds)
            } else {
                poly_hit(poly_pts, crossing, wires, view_rot, eye, bounds)
            };
            hits.into_iter().filter_map(Self::handle_from_wire_name).collect()
        }));
        // An open fence has no interior, so the area-based geometry can only be
        // reached by the polygon gestures.
        if !open_fence {
            handles.extend(crate::scene::pick::hit_test::poly_hit_hatch(
                poly_pts,
                crossing,
                &self.visible_hatches_for_click(candidate_handles.as_ref()),
                view_rot,
                eye,
                bounds,
                candidate_handles.as_ref(),
            ));
            handles.extend(crate::scene::pick::hit_test::poly_hit_insert_hatch(
                poly_pts,
                crossing,
                self.insert_hatches_for_click().as_ref(),
                view_rot,
                eye,
                bounds,
                candidate_handles.as_ref(),
            ));
            handles.extend(self.mesh_poly_hit(
                poly_pts,
                crossing,
                view_rot,
                eye,
                bounds,
                candidate_handles.as_ref(),
            ));
            handles.extend(self.block_mesh_poly_hit(
                poly_pts,
                crossing,
                view_rot,
                eye,
                bounds,
                candidate_handles.as_ref(),
            ));
        }
        handles.retain(|&h| self.passes_selection_filter(h) && !self.session.is_reference_only(h));
        handles
    }

    pub fn mesh_poly_hit(
        &self,
        poly: &[iced::Point],
        crossing: bool,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        _candidate_handles: Option<&HashSet<Handle>>,
    ) -> Vec<Handle> {
        let meshes = self.interaction_meshes_arc();
        let lookup = self.mesh_pick_lookup(&meshes);
        let boxes = self.mesh_pick_boxes(&meshes);
        let handles: Vec<Handle> = lookup.keys().copied().collect();
        let mut out = Vec::new();
        for handle in handles {
            if matches!(
                self.session.document.get_entity(handle),
                Some(EntityType::Insert(_))
            ) {
                continue;
            }
            let Some(indices) = lookup.get(&handle) else {
                continue;
            };
            let test = |set: &MeshLodSet| {
                set.geometry_lods().first().is_some_and(|mesh| {
                    // A solid clear of the rectangle around the lasso is told
                    // from the box around its vertices.
                    let missed =
                        boxes
                            .get(&(std::ptr::from_ref(mesh) as usize))
                            .is_some_and(|local| {
                                pick::hit_test::poly_misses_bounds(
                                    poly,
                                    local,
                                    set.instance_transform,
                                    view_rot,
                                    eye,
                                    bounds,
                                )
                            });
                    !missed
                        && !pick::hit_test::mesh_poly_hit(
                            poly,
                            crossing,
                            std::iter::once((handle, mesh, set.instance_transform)),
                            view_rot,
                            eye,
                            bounds,
                        )
                        .is_empty()
                })
            };
            let mut sets = indices
                .iter()
                .filter_map(|&index| meshes.get(index as usize).map(Arc::as_ref));
            let hit = if crossing {
                sets.any(test)
            } else {
                let mut count = 0;
                sets.all(|set| {
                    count += 1;
                    test(set)
                }) && count > 0
            };
            if hit {
                out.push(handle);
            }
        }
        out
    }

    /// Front-most solid under the cursor across BOTH top-level solid meshes
    /// (keyed by their own handle) and block-internal solid instances (keyed
    /// by the parent INSERT). Combining them in one depth-sorted test means a
    /// block in front of a stray solid wins, instead of the solid always
    /// taking priority by virtue of being tried first.
    pub fn solid_click_hit(
        &self,
        cursor: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        candidate_handles: Option<&HashSet<Handle>>,
    ) -> Option<Handle> {
        self.solid_hit(cursor, view_rot, eye, bounds, candidate_handles, false)
    }

    /// Normal object selection for shaded 3D bodies is edge based. This keeps
    /// the broad face interior available to modelling commands without making
    /// it part of ordinary object picking.
    pub fn solid_edge_click_hit(
        &self,
        cursor: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        candidate_handles: Option<&HashSet<Handle>>,
        tolerance_px: f32,
    ) -> Option<Handle> {
        let meshes = self.interaction_meshes_arc();
        pick::hit_test::mesh_edge_click_hit(
            cursor,
            meshes.iter().filter_map(|set| {
                let handle = set.entity_handle()?;
                if candidate_handles.is_some_and(|handles| !handles.contains(&handle)) {
                    return None;
                }
                let (edges, edges_low) = set.outline_edges();
                if edges.is_empty() {
                    return None;
                }
                // An assembly's insert is one candidate with a mesh per part:
                // only the parts under the cursor are searched edge by edge.
                let ([x0, y0, x1, y1], [z0, z1]) = (set.world_aabb, set.z_aabb);
                let part = set
                    .instance_aabb
                    .unwrap_or([x0, y0, z0, x1, y1, z1].map(f64::from));
                let (low, high) = ([part[0], part[1], part[2]], [part[3], part[4], part[5]]);
                if pick::hit_test::box_misses_cursor(
                    low, high, cursor, view_rot, eye, bounds, tolerance_px,
                ) {
                    return None;
                }
                Some((handle, edges, edges_low, set.instance_transform))
            }),
            view_rot,
            eye,
            bounds,
            tolerance_px,
        )
    }

    /// The objects drawn by mesh edges that pass within `reach` of a plan
    /// point, each with its distance: what a click there would find in plan.
    pub fn mesh_edges_near_xy(&self, point: glam::DVec2, reach: f64) -> Vec<(f64, Handle)> {
        self.interaction_meshes_arc()
            .iter()
            .filter_map(|set| {
                let handle = set.entity_handle()?;
                let (edges, edges_low) = set.outline_edges();
                let distance =
                    pick::hit_test::mesh_edge_plan_distance((handle, edges, edges_low, set.instance_transform), point)?;
                (distance <= reach).then_some((distance, handle))
            })
            .collect()
    }

    pub fn solid_edge_hover_hit(
        &self,
        cursor: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        candidate_handles: Option<&HashSet<Handle>>,
        tolerance_px: f32,
    ) -> Option<Handle> {
        self.solid_edge_click_hit(
            cursor,
            view_rot,
            eye,
            bounds,
            candidate_handles,
            tolerance_px,
        )
    }

    /// Every solid under the cursor for selection cycling, in the order normal
    /// selection tries them: those with an edge in the aperture, nearest
    /// first, then with `faces` those whose shaded body is under the cursor,
    /// front-most first. A solid can repeat.
    pub fn solid_hits_all(
        &self,
        cursor: iced::Point,
        view: PickView,
        candidate_handles: Option<&HashSet<Handle>>,
        tolerance_px: f32,
        faces: bool,
    ) -> Vec<Handle> {
        let PickView { view_rot, eye, bounds } = view;
        let meshes = self.interaction_meshes_arc();
        let mut hits = pick::hit_test::mesh_edge_hits_all(
            cursor,
            meshes.iter().filter_map(|set| {
                let handle = set.entity_handle()?;
                if candidate_handles.is_some_and(|handles| !handles.contains(&handle)) {
                    return None;
                }
                let (edges, edges_low) = set.outline_edges();
                (!edges.is_empty()).then_some((handle, edges, edges_low, set.instance_transform))
            }),
            view_rot,
            eye,
            bounds,
            tolerance_px,
        );
        if faces {
            hits.extend(pick::hit_test::mesh_hits_all(
                cursor,
                meshes
                    .iter()
                    .filter_map(|set| Some((set.entity_handle()?, set.as_ref(), 0))),
                view_rot,
                eye,
                bounds,
            ));
        }
        hits
    }

    pub fn solid_click_point_for(
        &self,
        cursor: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        target: Handle,
    ) -> Option<glam::DVec3> {
        let meshes = self.interaction_meshes_arc();
        pick::hit_test::mesh_click_point(
            cursor,
            meshes
                .iter()
                .filter(|set| set.entity_handle() == Some(target))
                .map(|set| (target, set.as_ref(), 0)),
            view_rot,
            eye,
            bounds,
        )
    }

    /// The solid under the cursor and where the pick ray meets it.
    pub fn solid_click_hit_point(
        &self,
        cursor: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) -> Option<(Handle, glam::DVec3)> {
        let meshes = self.interaction_meshes_arc();
        pick::hit_test::mesh_click_handle_point(
            cursor,
            meshes
                .iter()
                .filter_map(|set| Some((set.entity_handle()?, set.as_ref(), 0))),
            view_rot,
            eye,
            bounds,
        )
    }

    pub fn solid_planar_face_normal_at(
        &mut self,
        handle: Handle,
        pick: glam::DVec3,
    ) -> Option<glam::DVec3> {
        self.restore_solid_models(&[handle]);
        let body = self.models.solid_models.get(&handle)?;
        let face = model::solid_model::nearest_planar_face(body, pick.to_array())?;
        model::solid_model::planar_face_normal(body, face).map(glam::DVec3::from_array)
    }

    pub fn view_center_surface_pivot(&self, bounds: iced::Rectangle) -> Option<glam::DVec3> {
        self.surface_pivot_at(
            bounds,
            iced::Point::new(bounds.width * 0.5, bounds.height * 0.5),
        )
    }

    /// The point at the view centre a turn revolves about: on the surface
    /// there, or as deep as the middle one of the objects in view. A drawing
    /// at a real elevation, seen from above, has its target at zero; turning
    /// about that would swing the drawing out of the view.
    pub fn view_center_pivot(&self, bounds: iced::Rectangle) -> Option<glam::DVec3> {
        self.view_center_surface_pivot(bounds)
            .or_else(|| self.view_center_at_object_depth(bounds))
    }

    fn view_center_at_object_depth(&self, bounds: iced::Rectangle) -> Option<glam::DVec3> {
        let camera = self.view_state.camera.borrow().clone();
        let view_proj = camera.view_proj_rte(bounds);
        let eye = camera.eye();
        let gaze = (camera.rotation * glam::Vec3::NEG_Z).as_dvec3();
        let drawn = self.hit_test_wires();
        let concealed = self.hidden_clouds();
        let shown = |wire: &&WireModel| !hidden_clouds::hides(&concealed, wire);
        let on_wires = drawn.wires.iter().filter(shown).filter_map(|wire| {
            let index = wire.points.iter().position(|p| p[0].is_finite())?;
            let [x, y, z] = wire.points[index].map(f64::from);
            let [lx, ly, lz] = wire.points_low.get(index).unwrap_or([0.0; 3]).map(f64::from);
            Some(glam::DVec3::new(x + lx, y + ly, z + lz))
        });
        let points = drawn.points.rows().map(|row| glam::DVec3::from_array(row.location));
        let mut depths: Vec<f64> = on_wires
            .chain(points)
            .filter_map(|place| {
                let from_eye = place - eye;
                let clip = view_proj * from_eye.as_vec3().extend(1.0);
                let in_view = clip.w > 0.0 && clip.x.abs() <= clip.w && clip.y.abs() <= clip.w;
                in_view.then(|| from_eye.dot(gaze))
            })
            .collect();
        if depths.is_empty() {
            return None;
        }
        let middle = depths.len() / 2;
        let (_, depth, _) = depths.select_nth_unstable_by(middle, f64::total_cmp);
        Some(eye + gaze * *depth)
    }

    /// The UCS of the planar solid face under `local` (relative to `bounds`),
    /// Z along the face normal, and the picked point on the face.
    pub fn planar_face_ucs_at(
        &mut self,
        bounds: iced::Rectangle,
        local: iced::Point,
    ) -> Option<(document::tables::Ucs, glam::DVec3)> {
        let camera = self.view_state.camera.borrow();
        let view_rot = camera.view_proj_rte(bounds);
        let eye = camera.eye();
        drop(camera);
        let (handle, pick) = self.solid_click_hit_point(local, view_rot, eye, bounds)?;
        self.restore_solid_models(&[handle]);
        let body = self.models.solid_models.get(&handle)?;
        let face = crate::scene::model::solid_model::nearest_planar_face(body, pick.to_array())?;
        crate::scene::model::solid_model::planar_face_ucs(body, face, pick.to_array())
            .map(|ucs| (ucs, pick))
    }

    /// Outline the planar solid face under `local` (relative to `bounds`), the
    /// face a Dynamic UCS would align to; `None` clears the outline.
    /// The key of the faces [`Self::set_picked_faces`] last outlined.
    pub fn picked_faces_key(&self) -> u64 {
        self.highlights.picked_face_key
    }

    /// Ring the faces a solid edit has picked so far with the selection halo,
    /// until the picks change (`key`) or the command ends (`None`).
    pub fn set_picked_faces(&mut self, key: u64, faces: Option<(Handle, &[u32])>) {
        self.set_picked_parts(key, faces, false);
    }

    /// [`Self::set_picked_faces`] for picks of faces, or of edges (`edges`).
    /// The selection halos of the parts a command picked (object, pick
    /// point, part), under `key`.
    pub fn set_picked_part_points(
        &mut self,
        key: u64,
        parts: &[(Handle, glam::DVec3, crate::scene::sub_select::PartPick)],
    ) {
        self.highlights.picked_face_key = key;
        self.highlights.picked_face_wires = parts
            .iter()
            .flat_map(|&(handle, point, part)| self.part_halo(handle, point, part, WireModel::SELECTED))
            .collect();
        self.bump_hover();
    }

    pub fn set_picked_parts(&mut self, key: u64, parts: Option<(Handle, &[u32])>, edges: bool) {
        self.highlights.picked_face_key = key;
        self.highlights.picked_face_wires = parts
            .and_then(|(handle, parts)| {
                self.restore_solid_models(&[handle]);
                let body = self.models.solid_models.get(&handle)?;
                let name = format!("picked-face:{}", handle.value());
                Some(
                    parts
                        .iter()
                        .flat_map(|&part| {
                            if edges {
                                ocs_solid::model::edge_points(body, part, 48).into_iter().collect()
                            } else {
                                crate::scene::model::solid_model::face_outline(body, part)
                            }
                        })
                        .map(|points| WireModel::halo(&name, points, WireModel::SELECTED))
                        .collect(),
                )
            })
            .unwrap_or_default();
        self.bump_hover();
    }

    /// The halo of the solid part a Ctrl+click would pick (see
    /// [`Self::set_part_hover`]).
    pub fn part_hover_wires(&self) -> &[WireModel] {
        &self.highlights.part_hover_wires
    }

    /// The part [`Self::set_part_hover`] ringed.
    pub fn part_hover(&self) -> Option<(Handle, u32)> {
        self.highlights.part_hover
    }

    /// Ring the part (object, [`Self::sub_part_at`]) a Ctrl+click would pick;
    /// `None` clears it.
    pub fn set_part_hover(&mut self, at: Option<(Handle, u32)>) {
        let epoch = self.epochs.geometry_epoch;
        if at == self.highlights.part_hover && (at.is_none() || epoch == self.highlights.part_hover_epoch) {
            return;
        }
        self.highlights.part_hover_epoch = epoch;
        let wires = at.map_or(Vec::new(), |(handle, key)| self.sub_halo(handle, key));
        self.highlights.part_hover = at;
        self.highlights.part_hover_wires = wires;
        self.bump_hover();
    }

    /// Ring a closed area (its outline) a Ctrl+click would pick.
    pub fn set_boundary_hover(&mut self, outline: &[Vec<[f64; 3]>]) {
        if self.highlights.part_hover.is_some() {
            return;
        }
        let old = &self.highlights.part_hover_wires;
        if outline.is_empty() && old.is_empty() {
            return;
        }
        self.highlights.part_hover_wires = outline
            .iter()
            .filter(|points| points.len() >= 2)
            .map(|points| WireModel::halo("boundary", points.clone(), WireModel::hover()))
            .collect();
        self.bump_hover();
    }

    pub fn set_ducs_face_at(&mut self, at: Option<(iced::Rectangle, iced::Point)>) {
        let face = at.and_then(|(bounds, local)| {
            let camera = self.view_state.camera.borrow();
            let view_rot = camera.view_proj_rte(bounds);
            let eye = camera.eye();
            drop(camera);
            let (handle, pick) = self.solid_click_hit_point(local, view_rot, eye, bounds)?;
            self.restore_solid_models(&[handle]);
            let body = self.models.solid_models.get(&handle)?;
            let face =
                crate::scene::model::solid_model::nearest_planar_face(body, pick.to_array())?;
            Some((handle, face))
        });
        if face == self.highlights.ducs_face {
            return;
        }
        self.highlights.ducs_face = face;
        self.highlights.ducs_face_wires = face
            .and_then(|(handle, face)| {
                let body = self.models.solid_models.get(&handle)?;
                Some(
                    crate::scene::model::solid_model::face_outline(body, face)
                        .into_iter()
                        .map(|points| {
                            let mut wire = WireModel::solid_f64(
                                format!("{}ducs-face:{}", WireModel::HALO_PREFIX, handle.value()),
                                points,
                                WireModel::hover(),
                                false,
                            );
                            wire.set_fixed_screen_width(2.0);
                            wire
                        })
                        .collect(),
                )
            })
            .unwrap_or_default();
        self.bump_hover();
    }

    /// The nearest drawn surface under `local` (relative to `bounds`): a solid
    /// or mesh face, or a wire's shaded triangles (3DFACE, filled SOLID,
    /// thickness walls) — drawings made only of faces must lock too.
    pub fn surface_pivot_at(
        &self,
        bounds: iced::Rectangle,
        local: iced::Point,
    ) -> Option<glam::DVec3> {
        let camera = self.view_state.camera.borrow();
        let view_rot = camera.view_proj_rte(bounds);
        let eye = camera.eye();
        drop(camera);
        let (near, _) = pick::hit_test::pick_ray(local, view_rot, eye, bounds)?;
        let wires = self.interaction_pick_candidates_near(
            self.hit_test_wires(),
            near,
            view_rot,
            eye,
            bounds,
            1.0,
        );
        let meshes = self.interaction_meshes_arc();
        pick::hit_test::surface_click_point(
            local,
            meshes
                .iter()
                .filter_map(|set| Some((set.entity_handle()?, set.as_ref(), 0))),
            &wires,
            view_rot,
            eye,
            bounds,
        )
    }

    /// Hover may use the coarsest cached solid LOD. Click selection keeps the
    /// full-resolution mesh, while rollover only needs a stable parent handle
    /// and must stay within an interactive frame budget.
    pub fn solid_hover_hit(
        &self,
        cursor: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        candidate_handles: Option<&HashSet<Handle>>,
    ) -> Option<Handle> {
        self.solid_hit(cursor, view_rot, eye, bounds, candidate_handles, true)
    }

    fn solid_hit(
        &self,
        cursor: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        _candidate_handles: Option<&HashSet<Handle>>,
        coarse_lod: bool,
    ) -> Option<Handle> {
        // Reuse the renderer's cached top-level and block-instance mesh set.
        let meshes = self.interaction_meshes_arc();
        pick::hit_test::mesh_click_hit(
            cursor,
            meshes.iter().filter_map(|set| {
                let lod = if coarse_lod {
                    set.geometry_lods().len().checked_sub(1)?
                } else {
                    0
                };
                Some((set.entity_handle()?, set.as_ref(), lod))
            }),
            view_rot,
            eye,
            bounds,
        )
    }

    /// Parent INSERT handles whose block-internal solid meshes fall in a
    /// rectangular selection box. A block whose visible body is a solid has
    /// no wires to catch, so box/lasso selection must test its instanced
    /// meshes too. Handles in `decided` are already caught and skipped.
    pub fn block_mesh_box_hit(
        &self,
        a: iced::Point,
        b: iced::Point,
        crossing: bool,
        view: PickView,
        decided: Option<&HashSet<Handle>>,
    ) -> Vec<Handle> {
        let PickView { view_rot, eye, bounds } = view;
        if self.models.block_meshes.is_empty() {
            return Vec::new();
        }
        let meshes = self.interaction_meshes_arc();
        let lookup = self.mesh_pick_lookup(&meshes);
        let boxes = self.mesh_pick_boxes(&meshes);
        // The document is read here, in order; the solids are tested in
        // parallel below. A box across a drawing of 60 000 references
        // leaves thousands of solids on its edge, each tested triangle by
        // triangle (#1872).
        let work: Vec<(Handle, &Vec<u32>)> = lookup
            .iter()
            .filter(|(handle, _)| !decided.is_some_and(|decided| decided.contains(handle)))
            .filter(|(handle, _)| {
                matches!(
                    self.session.document.get_entity(**handle),
                    Some(EntityType::Insert(_))
                )
            })
            .map(|(&handle, indices)| (handle, indices))
            .collect();
        let hit = |&(handle, indices): &(Handle, &Vec<u32>)| {
            let test = |set: &MeshLodSet| {
                set.geometry_lods().first().is_some_and(|mesh| {
                    // A solid clear inside or clear outside the box is told
                    // from the box around its vertices.
                    let told = boxes
                        .get(&(std::ptr::from_ref(mesh) as usize))
                        .and_then(|local| {
                            pick::hit_test::box_hit_from_bounds(
                                a,
                                b,
                                local,
                                set.instance_transform,
                                view_rot,
                                eye,
                                bounds,
                            )
                        });
                    told.unwrap_or_else(|| {
                        !pick::hit_test::mesh_box_hit(
                            a,
                            b,
                            crossing,
                            std::iter::once((handle, mesh, set.instance_transform)),
                            view_rot,
                            eye,
                            bounds,
                        )
                        .is_empty()
                    })
                })
            };
            let mut sets = indices
                .iter()
                .filter_map(|&index| meshes.get(index as usize).map(Arc::as_ref));
            let hit = if crossing {
                sets.any(test)
            } else {
                let mut count = 0;
                sets.all(|set| {
                    count += 1;
                    test(set)
                }) && count > 0
            };
            hit.then_some(handle)
        };
        // The test hooks that count the vertices a selection projects are
        // per thread, so with them the solids are tested on this one.
        #[cfg(any(test, feature = "test-hooks"))]
        let found: Vec<Handle> = work.iter().filter_map(hit).collect();
        #[cfg(not(any(test, feature = "test-hooks")))]
        let found: Vec<Handle> = {
            use crate::par::prelude::*;
            work.par_iter().filter_map(hit).collect()
        };
        found
    }

    /// Parent INSERT handles whose block-internal solid meshes fall in a lasso.
    pub fn block_mesh_poly_hit(
        &self,
        poly: &[iced::Point],
        crossing: bool,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        _candidate_handles: Option<&HashSet<Handle>>,
    ) -> Vec<Handle> {
        if self.models.block_meshes.is_empty() {
            return Vec::new();
        }
        let meshes = self.interaction_meshes_arc();
        let lookup = self.mesh_pick_lookup(&meshes);
        let boxes = self.mesh_pick_boxes(&meshes);
        let handles: Vec<Handle> = lookup.keys().copied().collect();
        let mut out = Vec::new();
        for handle in handles {
            if !matches!(
                self.session.document.get_entity(handle),
                Some(EntityType::Insert(_))
            ) {
                continue;
            }
            let Some(indices) = lookup.get(&handle) else {
                continue;
            };
            let test = |set: &MeshLodSet| {
                set.geometry_lods().first().is_some_and(|mesh| {
                    // A solid clear of the rectangle around the lasso is told
                    // from the box around its vertices.
                    let missed =
                        boxes
                            .get(&(std::ptr::from_ref(mesh) as usize))
                            .is_some_and(|local| {
                                pick::hit_test::poly_misses_bounds(
                                    poly,
                                    local,
                                    set.instance_transform,
                                    view_rot,
                                    eye,
                                    bounds,
                                )
                            });
                    !missed
                        && !pick::hit_test::mesh_poly_hit(
                            poly,
                            crossing,
                            std::iter::once((handle, mesh, set.instance_transform)),
                            view_rot,
                            eye,
                            bounds,
                        )
                        .is_empty()
                })
            };
            let mut sets = indices
                .iter()
                .filter_map(|&index| meshes.get(index as usize).map(Arc::as_ref));
            let hit = if crossing {
                sets.any(test)
            } else {
                let mut count = 0;
                sets.all(|set| {
                    count += 1;
                    test(set)
                }) && count > 0
            };
            if hit {
                out.push(handle);
            }
        }
        out
    }
}
