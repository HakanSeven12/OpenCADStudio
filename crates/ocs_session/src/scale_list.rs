//! What `Session` answers and changes that moved from the scene's
//! `scale_list.rs`: it reads and writes only the session.

use crate::*;

fn prefers_imperial_scales(doc: &Document) -> Option<bool> {
    match doc.header.insertion_units {
        1..=3 | 8..=10 | 21..=24 => Some(true),
        4..=7 | 11..=20 => Some(false),
        0 if doc.header.measurement == 1 => Some(false),
        _ => None,
    }
}

/// The paper units (inches or millimetres) in one unit of `doc`.
pub fn scale_unit_factor(doc: &Document) -> f64 {
    let paper_unit = if prefers_imperial_scales(doc) == Some(true) {
        1 // Inches
    } else {
        4 // Millimeters
    };
    ocs_model::entities::units::conversion_factor(doc.header.insertion_units, paper_unit)
        .filter(|factor| factor.is_finite() && *factor > 0.0)
        .unwrap_or(1.0)
}

impl Session {
    pub fn prefers_imperial_scales(&self) -> Option<bool> {
        prefers_imperial_scales(&self.document)
    }

    /// True when the drawing owns at least one annotation scale of its own
    /// (i.e. `scale_list` returns real objects rather than the fallback set).
    pub fn has_own_scales(&self) -> bool {
        self.document.objects.values().any(|o| {
            matches!(o, ObjectType::Scale(s)
                if !s.is_temporary
                    && !s.name.contains('|')
                    && !s.name.to_ascii_uppercase().ends_with("_XREF"))
        })
    }

    /// Handle of the real (non-temporary) `Scale` object with this display name.
    /// Scales are matched by their `name` field, not the dictionary key — some
    /// files key the entries by an internal identifier (`*A1`, `A0`, …) that
    /// bears no relation to the scale name.
    pub fn scale_object_handle(&self, name: &str) -> Option<Handle> {
        ocs_model::entities::annotative::scale_handle_by_name(&self.document, name)
    }

    pub fn current_layout_object_handle(&self) -> Option<Handle> {
        self.find_layout(|name| name.eq_ignore_ascii_case(&self.current_layout))
            .map(|(handle, _)| handle)
    }

    /// The (paper_units, drawing_units) of a named scale, for the editor.
    pub fn scale_paper_drawing(&self, name: &str) -> Option<(f64, f64)> {
        self.document.objects.values().find_map(|o| match o {
            ObjectType::Scale(s) if !s.is_temporary && s.name.eq_ignore_ascii_case(name) => {
                Some((s.paper_units, s.drawing_units))
            }
            _ => None,
        })
    }

    /// True when ISOLATEOBJECTS or HIDEOBJECTS has an active session filter.
    pub fn is_isolation_active(&self) -> bool {
        self.visibility.object_isolation.is_active()
    }
}

impl Session {
    /// The scale a sheet draws its annotative objects at, and gives the ones
    /// placed on it: the one the current layout's sheet stores, else the
    /// drawing's "1:1" (or its first other 1:1 scale).
    pub fn paper_annotation_scale_handle(&self) -> Option<Handle> {
        let stored = self
            .find_layout(|name| name.eq_ignore_ascii_case(&self.current_layout))
            .and_then(|(_, layout)| {
                crate::annotative::sheet_annotation_scale(&self.document, layout)
            });
        stored.or_else(|| crate::annotative::unit_annotation_scale(&self.document, None))
    }
}
