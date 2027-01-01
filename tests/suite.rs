//! Every integration test of the application in one program: each program
//! links the whole application, 750 MB in a debug build. A new file goes in
//! this list.

mod active_space_roundtrip;
mod annotative_context_roundtrip;
mod annotative_context_synthesis;
mod annotative_dim_picture;
mod block_hatch_export;
mod block_text_draw_depth;
mod default_lineweight;
mod dim_copy_check;
mod dim_leader_render_check;
mod dim_line_color_roundtrip;
mod entity_roundtrip;
mod explode_regression;
mod flatten_regression;
mod geodata_roundtrip;
mod hatch_shader_lod;
mod headless_session;
mod mesh_shader_limits;
mod page_setup_root_repair;
mod parametric_constraints_solve;
mod pdf_export_images_check;
mod pdf_export_text_check;
mod pdf_page_tree_cycle;
mod presspull_curved_boundary;
mod scale_list_nan;
mod section_plane_roundtrip;
mod text_font_rendering;
mod text_shader_minification;
mod ucs_face_plane;
mod viewport_dash_phase_plot;
mod viewport_wide_polyline_plot_width;
mod xclip_plot_test;
mod zoom_extents_coverage;
mod zoom_extents_xline;
