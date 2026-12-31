//! Associative dimensions brought back in step with the objects they measure.

use super::*;

/// Where the features a dimension measures are now, in the dimension's space.
struct MovedSources {
    points: [Option<Vector3>; 4],
    /// The circle or arc of a radial dimension, with the angle it is measured at.
    radial: Option<(RadialSourceGeometry, f64)>,
    /// The arc of an arc length dimension.
    arc: Option<RadialSourceGeometry>,
}

impl Scene {
    /// Where the polyline corner of a reference is now. The edge number is
    /// right when it named the measured point before the open edit; the inner
    /// `None` is an edge number that did not. `None` when that cannot be told.
    fn followed_corner(
        &self,
        association: &AssocDimensionAssociation,
        index: usize,
    ) -> Option<Option<Vector3>> {
        let reference = association.references[index].first()?;
        let recording = self.session.undo_recording.as_ref()?;
        let document = &self.session.document;
        let earlier = |handle: Handle| match recording.before.get(&handle) {
            Some(before) => before.as_deref(),
            None => document.get_entity(handle),
        };
        let walked = chain::walk_chain(document, &reference.xrefs).ok()?;
        let (now, edges) = chain::later_edge_end(document.get_entity(walked.entity)?, reference)?;
        let before = chain::walk_chain_in(document, &reference.xrefs, earlier).ok()?;
        let (was, edges_before) = chain::later_edge_end(earlier(walked.entity)?, reference)?;
        if edges != edges_before {
            return None;
        }
        let was = before.transform.apply(was);
        let measured = match earlier(association.dimension)? {
            EntityType::Dimension(dimension) if walked.viewport.is_none() => {
                dimension_reference_points(dimension).get(index).copied()
            }
            _ => None,
        };
        let near = |point: Vector3| point_distance_squared(point, was) < 1e-10;
        if near(reference.osnap_point) || measured.is_some_and(near) {
            return Some(Some(walked.transform.apply(now)));
        }
        measured.map(|_| None)
    }

    /// Store where the polyline corners of a dimension are now, so that its
    /// references still name them after a save or a later edit.
    fn store_followed_corners(&mut self, association: Handle, points: [Option<Vector3>; 4]) {
        let outdated = matches!(
            self.session.document.objects.get(&association),
            Some(ObjectType::Associative(object)) if matches!(
                &object.data,
                AssociativeData::DimensionAssociation(data)
                    if data.references.iter().zip(points).any(|(slot, point)| {
                        slot.first().zip(point).is_some_and(|(reference, point)| reference.osnap_point != point)
                    })
            )
        );
        if !outdated {
            return;
        }
        if self.session.is_recording_undo() {
            let before = self.session.document.objects.get(&association).cloned();
            self.session.record_undo_object_before(association, before);
        }
        if let Some(ObjectType::Associative(object)) = self.session.document.objects.get_mut(&association) {
            if let AssociativeData::DimensionAssociation(data) = &mut object.data {
                for (slot, point) in data.references.iter_mut().zip(points) {
                    if let (Some(reference), Some(point)) = (slot.first_mut(), point) {
                        reference.osnap_point = point;
                    }
                }
            }
        }
    }

    /// The dimension associations that read any of the `changed` objects.
    fn associations_reading(
        &self,
        changed: &rustc_hash::FxHashSet<Handle>,
    ) -> Vec<(Handle, AssocDimensionAssociation)> {
        self.session
            .document
            .objects
            .iter()
            .filter_map(|(handle, object)| {
                let ObjectType::Associative(object) = object else {
                    return None;
                };
                let AssociativeData::DimensionAssociation(association) = &object.data else {
                    return None;
                };
                // Any link in a chain counts: the source entity, an INSERT on
                // the block path, or the viewport the reference looks through
                // (that last one is how a pan / zoom / twist of a layout
                // viewport reaches the dimensions drawn through it).
                association
                    .references
                    .iter()
                    .flatten()
                    .any(|reference| {
                        reference
                            .xrefs
                            .iter()
                            .chain(reference.intersection_objects.iter())
                            .any(|handle| changed.contains(handle))
                    })
                    .then(|| (*handle, association.clone()))
            })
            .collect()
    }

    /// Every reference of an association resolved to its feature point; `None`
    /// when one of them cannot be.
    fn resolved_references(
        &self,
        association: &AssocDimensionAssociation,
    ) -> Option<[Option<ResolvedReference>; 4]> {
        // Dependent snaps need a resolved independent definition point.
        // Two such features require a coupled solve; old points are not
        // evidence of a solution after the geometry changes.
        if association
            .references
            .iter()
            .flatten()
            .filter(|r| chain::needs_from_point(r.osnap_type))
            .count()
            > 1
        {
            return None;
        }
        // Resolve independent references first, then perpendicular/tangent.
        let mut resolved: [Option<ResolvedReference>; 4] = std::array::from_fn(|index| {
            let reference = association.references[index].first()?;
            if chain::needs_from_point(reference.osnap_type) {
                return None;
            }
            resolve_reference_chain(self, reference, None).ok()
        });
        let previous = self
            .session
            .document
            .get_entity(association.dimension)
            .and_then(|entity| match entity {
                EntityType::Dimension(dimension) => Some(dimension_reference_points(dimension)),
                _ => None,
            })
            .unwrap_or_default();
        for index in 0..resolved.len() {
            let Some(reference) = association.references[index].first() else {
                continue;
            };
            if !chain::needs_from_point(reference.osnap_type) {
                continue;
            }
            // The other point: freshly resolved where possible, else the
            // one the dimension is currently drawn with.
            let from = (0..resolved.len())
                .filter(|other| *other != index)
                .find_map(|other| {
                    resolved[other]
                        .map(|value| value.space)
                        .or_else(|| previous.get(other).copied())
                });
            resolved[index] = resolve_reference_chain(self, reference, from).ok();
        }
        if association
            .references
            .iter()
            .enumerate()
            .any(|(index, slot)| !slot.is_empty() && resolved[index].is_none())
        {
            return None;
        }
        Some(resolved)
    }

    /// The circle or arc a radial dimension measures, and at which angle.
    fn radial_source(
        &self,
        association: &AssocDimensionAssociation,
    ) -> Option<(RadialSourceGeometry, f64)> {
        let reference = association.references[0].first()?;
        let walked = chain::walk_chain(&self.session.document, &reference.xrefs).ok()?;
        let entity = self.session.document.get_entity(walked.entity)?;
        let radial = radial_source_for_marker(entity, reference.main_gs_marker)?;
        // Mapped once, here: everything the dimension builds out of it then
        // lands in the dimension's own space.
        Some((
            chain_map(self, &walked).map_radial(radial)?,
            reference.osnap_distance,
        ))
    }

    /// The arc an arc length dimension measures.
    fn arc_source(&self, association: &AssocDimensionAssociation) -> Option<RadialSourceGeometry> {
        let reference = association.references[0].first()?;
        let walked = chain::walk_chain(&self.session.document, &reference.xrefs).ok()?;
        let entity = self.session.document.get_entity(walked.entity)?;
        let segment = match reference.main_gs_marker {
            -3 => 0,
            POLYLINE_ARC_CENTER_MARKER => reference.osnap_distance.round().max(0.0) as i32,
            _ => return None,
        };
        let radial = radial_source_for_marker(entity, segment)?;
        chain_map(self, &walked).map_radial(radial)
    }

    /// `doc(hidden)` public only so `benches/dimension_association_refresh.rs`
    /// can time the real per-edit production entry point.
    #[doc(hidden)]
    pub fn refresh_associative_dimensions(
        &mut self,
        changes: &[(Handle, ChangeKind)],
    ) -> Vec<(Handle, ChangeKind)> {
        if changes.is_empty() || !self.dimension_associations_possible() {
            return Vec::new();
        }
        let changed: rustc_hash::FxHashSet<_> = changes.iter().map(|(handle, _)| *handle).collect();
        let associations = self.associations_reading(&changed);

        let mut refreshed = Vec::new();
        for (object, mut association) in associations {
            for index in 0..association.references.len() {
                match self.followed_corner(&association, index) {
                    Some(Some(point)) => association.references[index][0].osnap_point = point,
                    Some(None) => association.references[index].clear(),
                    None => {}
                }
            }
            let Ok(frame) = self.association_measurement_frame(&association) else {
                continue;
            };
            let Some(resolved) = self.resolved_references(&association) else {
                continue;
            };
            // Every point is already in paper space: direct sheet references
            // stay there, and model references are projected individually.
            // Only the measurement factor is shared by the whole dimension.
            let map = frame
                .map(|frame| ChainMap {
                    transform: Transform::identity(),
                    frame: Some(frame),
                })
                .unwrap_or_else(ChainMap::identity);
            let model_points: [Option<Vector3>; 4] = std::array::from_fn(|index| {
                resolved[index]
                    .filter(|value| value.viewport.is_some())
                    .map(|value| value.model)
            });
            let corners: [Option<Vector3>; 4] = std::array::from_fn(|index| {
                let reference = association.references[index].first()?;
                let walked = chain::walk_chain(&self.session.document, &reference.xrefs).ok()?;
                chain::later_edge_end(self.session.document.get_entity(walked.entity)?, reference)?;
                resolved[index].map(|value| value.model)
            });
            let resolved: [Option<Vector3>; 4] =
                std::array::from_fn(|index| resolved[index].map(|value| value.space));

            let radial_source = self.radial_source(&association);
            let arc_source = self.arc_source(&association);
            if radial_source.is_none() && resolved.iter().all(Option::is_none) {
                continue;
            }
            let Some(before) = self
                .session
                .document
                .get_entity(association.dimension)
                .cloned()
            else {
                continue;
            };
            let angular = matches!(
                crate::entities::dimension::as_dimension(&before),
                Some(Dimension::Angular2Ln(_) | Dimension::Angular3Pt(_))
            );
            let measurement_scale = if let Some(frame) = map.frame.filter(|_| !angular) {
                let Some(mut scale) = persisted_measurement_scale(&self.session.document, &before)
                else {
                    continue;
                };
                scale.viewport_compensation = frame.paper_to_model_length_factor();
                Some(scale)
            } else {
                None
            };
            if self.session.is_recording_undo() {
                let before = self.session.document.get_entity_arc(association.dimension);
                self.record_undo_before(association.dimension, before);
            }
            if measurement_scale.is_some() {
                self.session.ensure_app_id(MeasurementScale::APP_ID);
            }
            let Some(EntityType::Dimension(dimension)) =
                self.session.document.get_entity_mut(association.dimension)
            else {
                continue;
            };
            let moved = MovedSources {
                points: resolved,
                radial: radial_source,
                arc: arc_source,
            };
            if !move_dimension(dimension, &moved) {
                continue;
            }
            let measurement = match &**dimension {
                Dimension::Linear(linear) => linear_measurement(linear),
                _ => dimension.stored_measurement(),
            };
            // Store the raw sheet measurement; the formatter applies DIMLFAC once.
            debug_assert!(
                map.frame.is_none()
                    || model_points
                        .iter()
                        .zip(resolved.iter())
                        .all(|(model, space)| match (model, space, map.frame.as_ref()) {
                            (Some(model), Some(space), Some(frame)) => {
                                let projected = frame
                                    .model_to_paper(glam::DVec3::new(model.x, model.y, model.z));
                                (projected.x - space.x).abs() < 1e-6
                                    && (projected.y - space.y).abs() < 1e-6
                            }
                            _ => true,
                        }),
                "resolved paper points must be the model points through the frame",
            );
            dimension.base_mut().actual_measurement = measurement;
            if map.frame.is_some() {
                if let EntityType::Dimension(old) = &before {
                    if old.base().text_user_positioned {
                        dimension.base_mut().text_middle_point = old.base().text_middle_point;
                        dimension.base_mut().insertion_point = old.base().insertion_point;
                    }
                }
            }
            let Some(entity) = self.session.document.get_entity_mut(association.dimension) else {
                continue;
            };
            if let Some(scale) = measurement_scale {
                scale.write_to_entity(entity);
            }
            if *entity == before {
                continue;
            }
            // Saved anonymous blocks bypass generated dimension rendering.
            // Invalidate only after a completely resolved, committed update;
            // the undo snapshot above retains the previous picture and data.
            if let EntityType::Dimension(dimension) = entity {
                // A saved automatic text point describes the old geometry.
                // Re-layout it only after an actual, fully resolved update;
                // manually placed text retains the carry/frame policy above.
                crate::entities::dimension::reset_automatic_text_position(dimension.base_mut());
                dimension.base_mut().block_name.clear();
            }
            self.store_followed_corners(object, corners);
            refreshed.push((association.dimension, ChangeKind::Modified));
        }
        refreshed
    }

    pub fn sync_diameter_association_angle(&mut self, dimension: Handle) {
        let chord = match self
            .session
            .document
            .get_entity(dimension)
            .and_then(crate::entities::dimension::as_dimension)
        {
            Some(Dimension::Diameter(diameter)) => diameter.angle_vertex,
            _ => return,
        };

        let association_handle =
            self.session
                .document
                .objects
                .iter()
                .find_map(|(handle, object)| {
                    let ObjectType::Associative(object) = object else {
                        return None;
                    };

                    let AssociativeData::DimensionAssociation(association) = &object.data else {
                        return None;
                    };

                    (association.dimension == dimension).then_some(*handle)
                });

        let Some(association_handle) = association_handle else {
            return;
        };

        // Resolve the radial source while the association is borrowed immutably.
        let angle = {
            let Some(ObjectType::Associative(object)) =
                self.session.document.objects.get(&association_handle)
            else {
                return;
            };

            let AssociativeData::DimensionAssociation(association) = &object.data else {
                return;
            };

            let Some(reference) = association.references[0].first() else {
                return;
            };

            let Ok(walked) = chain::walk_chain(&self.session.document, &reference.xrefs) else {
                return;
            };

            let Some(entity) = self.session.document.get_entity(walked.entity) else {
                return;
            };

            let Some(radial) = radial_source_for_marker(entity, reference.main_gs_marker) else {
                return;
            };

            let Some(radial) = chain_map(self, &walked).map_radial(radial) else {
                return;
            };

            radial.angle_at(dpoint(chord))
        };

        if self.session.is_recording_undo() {
            let before = self
                .session
                .document
                .objects
                .get(&association_handle)
                .cloned();
            self.session
                .record_undo_object_before(association_handle, before);
        }

        let Some(ObjectType::Associative(object)) =
            self.session.document.objects.get_mut(&association_handle)
        else {
            return;
        };

        let AssociativeData::DimensionAssociation(association) = &mut object.data else {
            return;
        };

        let Some(reference) = association.references[0].first_mut() else {
            return;
        };

        reference.osnap_distance = angle;
        reference.osnap_point = chord;
    }
}

/// Carry a dimension to where the features it measures are now. `false` leaves
/// it as it was: a feature it needs is not there.
fn move_dimension(dimension: &mut Dimension, moved: &MovedSources) -> bool {
    let resolved = &moved.points;
    match dimension {
        Dimension::Linear(linear) => {
            // The sheet annotation the user placed — the dimension
            // line's standoff and, when they dragged it, the text — is
            // held relative to the measured points. Carry it by the
            // centroid shift so an edit to the source keeps the
            // drafting the user did instead of collapsing it.
            let carry = centroid_shift(
                [Some(linear.first_point), Some(linear.second_point)],
                [resolved[0], resolved[1]],
            );
            if let Some(point) = resolved[0] {
                linear.first_point = point;
            }
            if let Some(point) = resolved[1] {
                linear.second_point = point;
            }
            linear.definition_point = linear.definition_point + carry;
            linear.base.definition_point = linear.definition_point;
            if linear.base.text_user_positioned {
                linear.base.text_middle_point = linear.base.text_middle_point + carry;
                linear.base.insertion_point = linear.base.insertion_point + carry;
            }
        }
        Dimension::Aligned(aligned) => {
            let carry = centroid_shift(
                [Some(aligned.first_point), Some(aligned.second_point)],
                [resolved[0], resolved[1]],
            );
            if let Some(point) = resolved[0] {
                aligned.first_point = point;
            }
            if let Some(point) = resolved[1] {
                aligned.second_point = point;
            }
            aligned.definition_point = aligned.definition_point + carry;
            aligned.base.definition_point = aligned.definition_point;
            if aligned.base.text_user_positioned {
                aligned.base.text_middle_point = aligned.base.text_middle_point + carry;
                aligned.base.insertion_point = aligned.base.insertion_point + carry;
            }
        }
        Dimension::Angular3Pt(angular) => {
            // An angle is measured in the dimension's plane: a source
            // out of it (a 3D line) is projected, as DIMANGULAR picks it.
            let flat =
                |point| onto_plane(point, angular.definition_point, angular.base.normal);
            if let Some(point) = resolved[0] {
                angular.angle_vertex = flat(point);
            }
            if let Some(point) = resolved[1] {
                angular.first_point = flat(point);
            }
            if let Some(point) = resolved[2] {
                angular.second_point = flat(point);
            }
            angular.base.definition_point = angular.definition_point;
            angular.base.actual_measurement = angular.measurement_radians();
        }
        Dimension::Angular2Ln(angular) => {
            let flat =
                |point| onto_plane(point, angular.dimension_arc, angular.base.normal);
            if let Some(point) = resolved[0] {
                angular.first_point = flat(point);
            }
            if let Some(point) = resolved[1] {
                angular.second_point = flat(point);
            }
            if let Some(point) = resolved[2] {
                angular.angle_vertex = flat(point);
            }
            if let Some(point) = resolved[3] {
                angular.definition_point = flat(point);
            }
            angular.base.definition_point = angular.dimension_arc;
            angular.base.actual_measurement = angular.measurement_radians();
        }
        Dimension::Radius(radius) => {
            let Some((radial, angle)) = moved.radial else {
                return false;
            };
            move_radius(radius, radial, angle);
        }
        Dimension::Diameter(diameter) => {
            let Some((radial, angle)) = moved.radial else {
                return false;
            };
            move_diameter(diameter, radial, angle);
        }
        Dimension::LargeRadial(radial) => {
            let Some((source, angle)) = moved.radial else {
                return false;
            };
            move_large_radial(radial, source, angle);
        }
        Dimension::Ordinate(ordinate) => {
            if let Some(feature) = resolved[0] {
                ordinate.feature_location = feature;
            }
            ordinate.refresh_measurement();
        }
        Dimension::Arc(arc) => return move_arc(arc, moved),
    }
    true
}

fn move_radius(
    radius: &mut document::entities::DimensionRadius,
    radial: RadialSourceGeometry,
    angle: f64,
) {
    let old_chord = radius.definition_point;
    let new_center = radial.center_world();
    let new_chord = radial.point_at_angle(angle);
    let delta = Vector3::new(
        new_chord.x - old_chord.x,
        new_chord.y - old_chord.y,
        new_chord.z - old_chord.z,
    );
    radius.angle_vertex = new_center;
    radius.definition_point = new_chord;
    radius.base.definition_point = new_chord;
    if radius.base.text_user_positioned {
        radius.base.text_middle_point = radius.base.text_middle_point + delta;
        radius.base.insertion_point = radius.base.insertion_point + delta;
    }
    radius.base.actual_measurement = radius.measurement();
}

fn move_diameter(
    diameter: &mut document::entities::DimensionDiameter,
    radial: RadialSourceGeometry,
    angle: f64,
) {
    let old_chord = diameter.angle_vertex;
    let new_chord = radial.point_at_angle(angle);
    let new_far_chord = radial.point_at_angle(angle + std::f64::consts::PI);
    let delta = Vector3::new(
        new_chord.x - old_chord.x,
        new_chord.y - old_chord.y,
        new_chord.z - old_chord.z,
    );
    diameter.angle_vertex = new_chord;
    diameter.definition_point = new_far_chord;
    diameter.base.definition_point = new_far_chord;
    if diameter.base.text_user_positioned {
        diameter.base.text_middle_point = diameter.base.text_middle_point + delta;
        diameter.base.insertion_point = diameter.base.insertion_point + delta;
    }
    diameter.base.actual_measurement = diameter.measurement();
}

fn move_large_radial(
    radial: &mut document::entities::DimensionLargeRadial,
    source: RadialSourceGeometry,
    angle: f64,
) {
    let old_center = radial.definition_point;
    let new_center = source.center_world();
    let new_chord = source.point_at_angle(angle);
    let center_delta = Vector3::new(
        new_center.x - old_center.x,
        new_center.y - old_center.y,
        new_center.z - old_center.z,
    );
    radial.definition_point = new_center;
    radial.base.definition_point = new_center;
    radial.chord_point = new_chord;
    if point_distance_squared(center_delta, Vector3::default()) > 1e-18 {
        radial.override_center = radial.override_center + center_delta;
        radial.jog_point = radial.jog_point + center_delta;
        if radial.base.text_user_positioned {
            radial.base.text_middle_point =
                radial.base.text_middle_point + center_delta;
            radial.base.insertion_point =
                radial.base.insertion_point + center_delta;
        }
    }
    radial.base.actual_measurement = radial.measurement();
}

/// `false` when the arc or an end of it is not there to measure.
fn move_arc(arc: &mut document::entities::DimensionArc, moved: &MovedSources) -> bool {
    let resolved = &moved.points;
    let Some(radial) = moved.arc else {
        return false;
    };
    let center = resolved[0].unwrap_or_else(|| radial.center_world());
    let Some(first) = resolved[1] else {
        return false;
    };
    let Some(second) = resolved[2] else {
        return false;
    };

    // A dimension read from the other side of the arc's plane
    // runs from the arc's end to its start.
    let radial = radial.running_from(dpoint(first), dpoint(second));

    let old_center = arc.center_point;
    let old_definition = arc.definition_point;
    let old_plane = plane_from_normal(old_center, arc.base.normal);
    let old_source_radius = old_center.distance(&arc.first_extension_point);
    let old_dim_radius = old_center.distance(&old_definition);
    let radial_offset = old_dim_radius - old_source_radius;
    let old_mid = arc.arc_start_parameter
        + positive_sweep(arc.arc_start_parameter, arc.arc_end_parameter) * 0.5;
    let old_definition_angle =
        angle_about_plane(old_plane, old_center, old_definition);
    let definition_angle_offset =
        signed_angle_delta(old_definition_angle - old_mid);

    let start = radial.angle_at(dpoint(first));
    let end_at = radial.angle_at(dpoint(second));
    let sweep = positive_sweep(start, end_at);
    let end = start + sweep;
    let new_radius = center.distance(&first);
    if !new_radius.is_finite() || new_radius <= 1.0e-12 {
        return false;
    }
    let dim_radius = (new_radius + radial_offset).max(1.0e-9);
    let middle = start + sweep * 0.5;
    let definition = point_on_radial_circle(
        radial,
        dim_radius,
        middle + definition_angle_offset,
    );
    let text_middle = remap_plane_offset(
        old_plane,
        radial.plane,
        old_definition,
        arc.base.text_middle_point,
        definition,
    );
    let insertion = remap_plane_offset(
        old_plane,
        radial.plane,
        old_definition,
        arc.base.insertion_point,
        definition,
    );
    let second_leader = remap_plane_offset(
        old_plane,
        radial.plane,
        old_definition,
        arc.second_leader_point,
        definition,
    );

    arc.center_point = center;
    arc.first_extension_point = first;
    arc.second_extension_point = second;
    arc.arc_start_parameter = start;
    arc.arc_end_parameter = end;
    arc.definition_point = definition;
    arc.base.definition_point = definition;
    if let Some(normal) = radial.plane.normal() {
        arc.base.normal = vector3(normal);
    }
    if arc.base.text_user_positioned {
        arc.base.text_middle_point = text_middle;
        arc.base.insertion_point = insertion;
    } else {
        arc.base.text_middle_point = definition;
        arc.base.insertion_point = definition;
    }
    if arc.has_leader {
        arc.first_leader_point = point_on_radial_circle(radial, dim_radius, middle);
        arc.second_leader_point = second_leader;
    }
    arc.base.actual_measurement = arc.measurement();
    true
}
