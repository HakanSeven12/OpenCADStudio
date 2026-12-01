//! What `Session` answers and changes that moved from the scene's
//! `scale_list.rs`: it reads and writes only the session.

use crate::*;


impl Session {
    pub fn prefers_imperial_scales(&self) -> Option<bool> {
        match self.document.header.insertion_units {
            1..=3 | 8..=10 | 21..=24 => Some(true),
            4..=7 | 11..=20 => Some(false),
            0 if self.document.header.measurement == 1 => Some(false),
            _ => None,
        }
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
        use document::objects::ObjectType;
        self.document.objects.iter().find_map(|(h, o)| match o {
            ObjectType::Scale(s) if !s.is_temporary && s.name.eq_ignore_ascii_case(name) => {
                Some(*h)
            }
            _ => None,
        })
    }

    pub fn current_layout_object_handle(&self) -> Option<Handle> {
        self.document
            .objects
            .iter()
            .find_map(|(handle, object)| match object {
                ObjectType::Layout(layout)
                    if layout.name.eq_ignore_ascii_case(&self.current_layout) =>
                {
                    Some(*handle)
                }
                _ => None,
            })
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
    pub fn paper_annotation_scale_handle(&self) -> Option<Handle> {
        self.scale_object_handle("1:1").or_else(|| {
            self.document
                .objects
                .iter()
                .find_map(|(handle, object)| match object {
                    ObjectType::Scale(scale)
                        if !scale.is_temporary && (scale.factor() - 1.0).abs() <= 1.0e-9 =>
                    {
                        Some(*handle)
                    }
                    _ => None,
                })
        })
    }
}
