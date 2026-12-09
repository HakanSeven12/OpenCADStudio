//! Explicit model-space END/MID repair through an existing block/XREF path.
//! An unpicked block-definition member is never inferred as a source.
use super::*;

impl Scene {
    /// Replace only the explicitly picked linear/aligned dimension slot.
    /// Keep every other reference, including its unresolved XREF metadata.
    pub fn reassociate_block_dimension_point(
        &mut self,
        dimension: Handle,
        index: usize,
        snap: &AcceptedSnap,
    ) -> bool {
        let Some(EntityType::Dimension(d)) = self.session.document.get_entity(dimension) else {
            return false;
        };
        if index > 1 || !matches!(d.as_ref(), Dimension::Linear(_) | Dimension::Aligned(_)) {
            return false;
        }
        let owner = d.base().common.owner_handle;
        let Some(source) = snap.source.as_ref() else {
            return false;
        };
        if snap.viewport.is_some()
            || snap.frame.is_some()
            || source.block_path.is_empty()
            || !snap.paper_point.is_finite()
            || !snap.model_point.is_finite()
            || !matches!(
                source.snap_type,
                crate::snap::SnapType::Endpoint | crate::snap::SnapType::Midpoint
            )
            || source.intersection.is_some()
        {
            return false;
        }
        let mut handles = source.block_path.clone();
        handles.push(source.source.handle);
        if !self
            .session
            .document
            .get_entity(handles[0])
            .is_some_and(|e| e.common().owner_handle == owner)
        {
            return false;
        }
        let Ok(walked) = chain::walk_chain(&self.session.document, &handles) else {
            return false;
        };
        if walked.entity != source.source.handle || walked.viewport.is_some() {
            return false;
        }
        let Some(entity @ EntityType::Line(_)) =
            self.session.document.get_entity(source.source.handle)
        else {
            return false;
        };
        let Some(inverse) = chain::invert(&walked.transform) else {
            return false;
        };
        let local = inverse.apply(dvec3(snap.model_point));
        let Some((marker, parameter)) = source
            .source
            .marker
            .map(|m| (m, source.source.parameter))
            .or_else(|| feature_reference(entity, local, source.snap_type))
        else {
            return false;
        };
        let osnap_type = chain::osnap_type_for(source.snap_type);
        let (subent, marker, parameter) = if osnap_type == chain::osnap::END {
            stored_marker(entity, marker, parameter)
        } else {
            (1, marker, parameter)
        };
        let reference = AssocDimensionReference {
            class_name: "AcDbOsnapPointRef".into(),
            osnap_type,
            xrefs: handles,
            main_subent_type: subent,
            main_gs_marker: marker,
            osnap_distance: parameter,
            osnap_point: dvec3(snap.model_point),
            ..Default::default()
        };
        let Ok(resolved) = resolve_reference_chain(self, &reference, None) else {
            return false;
        };
        let at = dvec3(snap.paper_point);
        let tolerance = snap.paper_point.abs().max_element().max(1.) * 1e-9;
        if point_distance_squared(resolved.space, at) > tolerance * tolerance {
            return false;
        }
        let previous = self.session.dimension_association(dimension).cloned();
        if previous.as_ref().is_some_and(|a| a.trans_space) {
            return false;
        }
        // Ambiguous saved associations must not be silently collapsed.
        let associations = self.session.document.objects.values().filter(|o| matches!(o,
            ObjectType::Associative(a) if matches!(&a.data, AssociativeData::DimensionAssociation(a) if a.dimension == dimension))).count();
        if associations > 1 {
            return false;
        }
        let mut references = previous
            .as_ref()
            .map(|a| a.references.clone())
            .unwrap_or_default();
        references[index] = vec![reference];
        let associativity = previous.as_ref().map_or(0, |a| a.associativity) | (1 << index);
        let reactors = references
            .iter()
            .flatten()
            .flat_map(|r| r.xrefs.iter().chain(&r.intersection_objects))
            .copied()
            .collect();
        if self.session.is_recording_undo() {
            let before = self.session.document.get_entity_arc(dimension);
            self.record_undo_before(dimension, before);
        }
        let Some(EntityType::Dimension(d)) = self.session.document.get_entity_mut(dimension) else {
            return false;
        };
        match (d.as_mut(), index) {
            (Dimension::Linear(d), 0) => d.first_point = resolved.space,
            (Dimension::Linear(d), 1) => d.second_point = resolved.space,
            (Dimension::Aligned(d), 0) => d.first_point = resolved.space,
            (Dimension::Aligned(d), 1) => d.second_point = resolved.space,
            _ => unreachable!("dimension kind and slot validated before mutation"),
        }
        crate::entities::dimension::reset_automatic_text_position(d.base_mut());
        self.detach_dimension_association(dimension);
        self.store_dimension_association_full(
            dimension,
            references,
            associativity,
            false,
            reactors,
        );
        self.invalidate_dim_block_recorded(dimension);
        self.bump_entities(&[(dimension, ChangeKind::Modified)]);
        true
    }
}
