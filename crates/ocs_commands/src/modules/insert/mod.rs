// Insert module — references, point clouds, blocks, attributes, import, content.

pub mod attman;
pub mod base_point;
pub mod block_cmdline;
pub mod bscale;
#[cfg(test)]
mod bscale_tests;
pub mod create_block;
pub mod dgn_import;
pub mod hyperlink_cmd;
pub mod image_transparency;
pub mod insert_block;
#[cfg(test)]
mod insunits_default_tests;
pub mod minsert;
pub mod pc_attach;
pub mod pc_crop;
pub mod pc_extract;
pub mod pc_hide;
pub mod pc_stylize;
pub mod pdf_attach;
pub mod pdf_clip;
pub mod pdf_import;
pub mod pdf_shx_text;
pub mod picker;
pub mod solid3d_cmds;
#[cfg(test)]
mod solid3d_command_tests;
pub mod tds_import;
pub mod wblock;
pub mod xadjust;
pub mod xattach;
pub mod xclip;
pub mod xref_cmd;


/// A scale typed at an attach prompt: a factor, as XATTACH reads its scale
/// (arithmetic, no unit name).
pub(crate) fn typed_attach_scale(text: &str) -> Option<f64> {
    crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Scalar).ok()
}

/// A rotation typed at an attach prompt, in degrees: the drawing's angle unit
/// unless the text names one, as XATTACH reads its rotation.
pub(crate) fn typed_attach_rotation(text: &str) -> Option<f64> {
    crate::entities::common::parse_typed_angle(text).map(f64::to_degrees)
}

/// Insert > Block Definition: the Create Block / Write Block split button.
pub const CREATE_BLOCK_DROPDOWN: &str = "CREATE_BLOCK_DROPDOWN";

#[cfg(test)]
mod typed_unit_tests {
    use crate::entities::common::{set_unit_context, unit_context, UnitContext};

    /// An attach scale is a factor: arithmetic works, a length does not.
    #[test]
    fn an_attach_scale_is_a_factor() {
        assert_eq!(super::typed_attach_scale("=3/2"), Some(1.5));
        assert_eq!(super::typed_attach_scale("2m"), None);
    }

    /// An attach rotation is in the drawing's angle unit unless the text
    /// names one, and comes back in degrees.
    #[test]
    fn an_attach_rotation_reads_the_drawing_angle_unit() {
        let saved = unit_context();
        set_unit_context(UnitContext { aunits: 2, ..saved });
        let grads = super::typed_attach_rotation("100");
        let degrees = super::typed_attach_rotation("45d");
        set_unit_context(saved);
        assert!((grads.unwrap() - 90.0).abs() < 1e-9, "{grads:?}");
        assert!((degrees.unwrap() - 45.0).abs() < 1e-9, "{degrees:?}");
    }
}
