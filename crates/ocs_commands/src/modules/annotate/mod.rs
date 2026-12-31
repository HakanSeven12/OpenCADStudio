// Annotate module — dimension, text, leader, table, and markup tools.

pub mod aligned_dim;
pub mod angular_dim;
pub mod annotation_scale;
pub mod arc_length_dim;
pub mod count_cmd;
pub mod data_extract;
pub mod extraction_catalog;
pub mod data_link;
pub mod ddedit;
pub mod diameter_dim;
pub mod dim_baseline;
pub mod dim_cmd;
pub mod dim_continue;
pub mod dim_distribute;
pub mod dim_inspect;
mod dim_text;
pub mod dimbreak;
pub mod dimedit;
pub mod dimjogline;
pub mod dimoverride;
pub mod dimreassociate;
pub mod dimspace;
pub mod dimtedit;
pub mod field_cmd;
pub mod jogged_radius_dim;
pub mod leader_cmd;
pub mod linear_dim;
pub mod mleader_cmd;
pub mod mleader_edit;
pub mod keynote_cmd;
pub mod mtext;
pub mod ordinate_dim;
pub mod parts_cmd;
pub mod point_table_cmd;
pub mod powerdim;
pub mod qdim;
pub mod radius_dim;
pub mod review_note;
pub mod surface_symbol;
mod symbol_sketch;
pub mod table_cmd;
pub mod text;
pub mod text_edit;
pub mod textedit;
pub mod tolerance_cmd;
pub mod txt2mtxt;
pub mod view_mark_cmd;
pub mod weld_symbol;

#[cfg(test)]
mod count_cmd_tests;
#[cfg(test)]
mod dim_angle_prompt_tests;
#[cfg(test)]
mod dim_pick_height_tests;

/// TEXTSIZE the way the Text panel shows it: a length in the units of the
/// drawing of `header` (LUNITS, LUPREC). The drawing on show can be another
/// one than this thread's unit context came from, after a change of tab.
pub fn text_height_label(header: &document::document::HeaderVariables) -> String {
    use crate::entities::common::UnitContext;
    use crate::entities::length_text::{length_text, LengthStyle};
    let units = UnitContext::from_header(header);
    length_text(header.text_height, &LengthStyle::drawing(&units))
}

