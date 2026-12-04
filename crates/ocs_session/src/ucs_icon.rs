//! What `Session` answers and changes that moved from the scene's
//! `camera_ops.rs`: it reads and writes only the session.

use crate::*;


impl Session {
    /// The UCS icon bits (on, at origin) stored in the drawing's `*Active`
    /// VPORT record. UCSICON is kept there by other CAD programs, so it is the source of truth
    /// for the icon when a drawing opens.
    pub fn active_vport_ucs_icon(&self) -> Option<(bool, bool)> {
        self
            .document
            .vports
            .iter()
            .find(|v| v.name.trim_start_matches('*').eq_ignore_ascii_case("active"))
            .map(|v| (v.ucsicon_lower, v.ucsicon_origin))
    }

    /// Write the UCS icon bits (on, at origin) into every `*Active` VPORT
    /// record, creating one when the drawing has none, so a save keeps them.
    pub fn set_active_vport_ucs_icon(&mut self, on: bool, at_origin: bool) {
        let vports = &mut self.document.vports;
        if !vports
            .iter()
            .any(|v| v.name.trim_start_matches('*').eq_ignore_ascii_case("active"))
        {
            vports.add_or_replace(document::tables::VPort::new("*Active"));
        }
        for v in vports.iter_mut() {
            if v.name.trim_start_matches('*').eq_ignore_ascii_case("active") {
                v.ucsicon_lower = on;
                v.ucsicon_origin = at_origin;
            }
        }
    }

    /// Write the model-space UCS into every `*Active` VPORT record, as other CAD
    /// programs restore a tiled viewport's UCS from there when a drawing opens;
    /// the header alone is not enough to keep it.
    pub fn set_active_vport_ucs(&mut self, ucs: Option<&document::tables::Ucs>) {
        use document::types::Vector3;
        let (origin, x_axis, y_axis, named) = match ucs {
            Some(u) => (u.origin, u.x_axis, u.y_axis, u.handle),
            None => (Vector3::ZERO, Vector3::UNIT_X, Vector3::UNIT_Y, document::Handle::NULL),
        };
        let vports = &mut self.document.vports;
        if !vports
            .iter()
            .any(|v| v.name.trim_start_matches('*').eq_ignore_ascii_case("active"))
        {
            vports.add_or_replace(document::tables::VPort::new("*Active"));
        }
        for v in vports.iter_mut() {
            if v.name.trim_start_matches('*').eq_ignore_ascii_case("active") {
                v.ucs_origin = origin;
                v.ucs_x_axis = x_axis;
                v.ucs_y_axis = y_axis;
                v.named_ucs_handle = named;
            }
        }
    }
}
