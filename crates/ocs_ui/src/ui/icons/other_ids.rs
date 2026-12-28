//! The picture IDs other CAD programs' customization files use for their
//! built-in icons, and the OCS icon that shows for each, so a file brought
//! over from one shows OCS's icons on its buttons. Only names: no pictures
//! are taken. An ID that is already an OCS icon's name (`gc_horizontal`,
//! `dim_linear` as a file name) needs no line here.
//!
//! Sorted by ID (the lookup searches it); a new icon whose ID differs from
//! its OCS name adds a line.

pub(super) static OTHER_IDS: &[(&str, &str)] = &[
    ("3dalign", "model/align3d"),
    ("3darray", "model/array3d"),
    ("3dface", "face_3d"),
    ("3dmesh", "mesh_3d"),
    ("3dmirror", "model/mirror3d"),
    ("3dmove", "model/move3d"),
    ("3dpoly", "polyline_3d"),
    ("3drotate", "model/rotate3d"),
    ("acis_body_imprint", "model/imprint"),
    ("acis_box", "model/box"),
    ("acis_cone", "model/cone"),
    ("acis_cylinder", "model/cylinder"),
    ("acis_extrude", "model/extrude"),
    ("acis_face_extrude", "model/color_edges"),
    ("acis_intersect", "model/intersect"),
    ("acis_pyramid", "model/pyramid"),
    ("acis_revolve", "model/revolve"),
    ("acis_slice", "model/slice"),
    ("acis_sphere", "model/sphere"),
    ("acis_subtract", "model/subtract"),
    ("acis_torus", "model/torus"),
    ("acis_union", "model/union"),
    ("acis_wedge", "model/wedge"),
    ("aimleaderedit_add", "mleader_add"),
    ("aimleaderedit_remove", "mleader_remove"),
    ("annoreset", "sync_scales"),
    ("appload", "app_load"),
    ("arraypath", "array_path"),
    ("arraypolar", "array_polar"),
    ("arrayrect", "array_rect"),
    ("arrayrect_base", "array_edit"),
    ("bactionset", "blocks/select_objects"),
    ("base", "base_point"),
    ("bconstruction", "ui/eye"),
    ("bedit", "blocks/block_edit"),
    ("bedit_save", "mt_ok"),
    ("bminsert", "blocks/insert"),
    ("break", "modify_break"),
    ("bsaveas", "ui/save"),
    ("btest_block", "blocks/test_block"),
    ("bv_state", "blocks/visibility_state"),
    ("centerdisassoc", "center_disassociate"),
    ("centerreassoc", "center_reassociate"),
    ("centerreset", "center_reset"),
    ("circle_r", "circle/circle_cr"),
    ("copybase", "copy_base"),
    ("copyclip", "copy_clip"),
    ("cutclip", "cut"),
    ("db_alignment", "constrain/parameters"),
    ("db_lookup", "blocks/lookup_table"),
    ("dc_hide", "constrain/dc_hide_all"),
    ("dc_show", "constrain/dc_show_all"),
    ("ddvpoint", "named_views"),
    ("dim", "dim_linear"),
    ("dim_jogline", "dim_jog_line"),
    ("dimaligned", "dim_aligned"),
    ("dimangular", "dim_angular"),
    ("dimarc", "dim_arc"),
    ("dimbaseline", "dim_baseline"),
    ("dimbreak", "dim_break"),
    ("dimcenter", "dim_center"),
    ("dimcontinue", "dim_continue"),
    ("dimdiameter", "dim_diameter"),
    ("dimdisassociate", "dim_disassociate"),
    ("dimedit_oblique", "dim_edit"),
    ("dimjogged", "dim_jogged"),
    ("dimlinear", "dim_linear"),
    ("dimordinate", "dim_ordinate"),
    ("dimoverride", "dim_override"),
    ("dimradius", "dim_radius"),
    ("dimreassociate", "dim_reassociate"),
    ("dimspace", "dim_space"),
    ("dimstyle_apply", "dim_update"),
    ("dimtedit", "dim_tedit"),
    ("dwgcompare", "compare"),
    ("eattedit", "attribute_edit_enhanced"),
    ("ellipse_", "ellipse/ellipse_axis"),
    ("et_copytolayer", "layers/copytolayer"),
    ("et_laymch", "layers/laymatch"),
    ("et_torient", "text_orient"),
    ("et_txt2mtxt", "text_to_mtext"),
    ("gc_hide", "constrain/gc_hide_all"),
    ("gc_show", "constrain/gc_show_all"),
    ("gradient", "hatch/hatch_gradient"),
    ("hatch", "hatch/hatch_lines"),
    ("hatchedit", "modify_hatchedit"),
    ("id", "ui/pick_point"),
    ("img_clip", "image_clip"),
    ("imgadjust", "image_adjust"),
    ("join", "modify_join"),
    ("lengthen", "modify_lengthen"),
    ("matchprop", "match_prop"),
    ("measuregeom_quick", "measure_geometry"),
    ("mleaderalign", "mleader_align"),
    ("mleadercollect", "mleader_collect"),
    ("mleaderedit", "mleader_edit"),
    ("mview", "viewport"),
    ("objectscale", "edit_scales"),
    ("objectscale_add", "add_scale"),
    ("objectscale_delete", "delete_scale"),
    ("osnap_m2p", "osnap/mtp"),
    ("pasteblock", "paste_block"),
    ("pasteclip", "paste"),
    ("pasteorig", "paste_orig"),
    ("pastespec", "paste_special"),
    ("pb_autoconstrain", "constrain/auto"),
    ("pb_visibility", "visibility_states"),
    ("pc_colormap", "pointcloud_colormap"),
    ("pc_crop_rectangular", "pointcloud_crop"),
    ("pdfadjust", "pdf_adjust"),
    ("pdfattach", "pdf_attach"),
    ("pdfclip", "pdf_clip"),
    ("pdfimport", "pdf_import"),
    ("pdfshxtext", "pdf_shx_text"),
    ("pedit", "modify_pedit"),
    ("pline", "polyline"),
    ("polygon", "shapes/poly_i"),
    ("rectang", "shapes/rect"),
    ("refclose_save", "ref_close"),
    ("refedit", "ref_edit"),
    ("resetblock", "blocks/reset_block"),
    ("reverse", "modify_reverse"),
    ("ucs", "ucs_icon"),
    ("ucs_3p", "ucs_3point"),
    ("ucs_entity", "ucs_object"),
    ("updatefield", "field_update"),
    ("url", "ui/arrow_long_right"),
    ("view_iso0", "view_bottom"),
    ("view_iso1", "view_nwiso"),
    ("view_iso2", "view_back"),
    ("view_iso3", "view_neiso"),
    ("view_iso4", "view_left"),
    ("view_iso5", "view_top"),
    ("view_iso6", "view_right"),
    ("view_iso7", "view_swiso"),
    ("view_iso8", "view_front"),
    ("view_iso9", "view_seiso"),
    ("vports_layer", "layers/layvpfrz"),
    ("xedges", "model/extract_edges"),
    ("xref_clip", "xclip"),
    ("zoom", "zoom_window"),
    ("zoom_extents", "zoom_ext"),
];

#[cfg(test)]
mod tests {
    use super::super::{ICON_LEAVES, ICON_NAMES};
    use super::OTHER_IDS;

    /// The table is sorted and has each ID once, so the lookup finds them;
    /// every icon it names exists, and no ID is an icon's own name (that
    /// line would never be read).
    #[test]
    fn every_other_id_names_an_icon_that_exists() {
        assert!(
            OTHER_IDS.windows(2).all(|w| w[0].0 < w[1].0),
            "sorted, once each"
        );
        for (id, icon) in OTHER_IDS {
            assert!(
                ICON_NAMES.iter().any(|(name, _)| name == icon),
                "{id} -> {icon}"
            );
            assert!(
                !ICON_NAMES.iter().any(|(name, _)| name == id),
                "{id} is an icon"
            );
            assert!(
                !ICON_LEAVES.iter().any(|(leaf, _)| leaf == id),
                "{id} is a file name"
            );
        }
    }
}
