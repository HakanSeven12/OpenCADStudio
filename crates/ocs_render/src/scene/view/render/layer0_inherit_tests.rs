//! Layer-0 block inheritance (#221). A block child on layer "0" with ByLayer
//! properties inherits the block reference's *layer*; every other layer is
//! "sticky" (keeps its own layer); ByBlock inherits the insert's own style;
//! explicit properties always win.

use super::*;
use document::entities::Line;
use document::tables::Layer;
use document::types::{Color, Transparency};

// ACI: 1 = red, 3 = green, 7 = white. Distinct, so the assertions below
// can tell "inherited the insert layer" from "kept layer 0".
fn doc() -> Document {
    let mut d = Document::new();
    let mut walls = Layer::new("Walls");
    walls.color = Color::Index(1); // red
    d.layers.add_or_replace(walls);
    let mut zero = Layer::new("0");
    zero.color = Color::Index(7); // white
    d.layers.add_or_replace(zero);
    let mut other = Layer::new("Other");
    other.color = Color::Index(3); // green
    d.layers.add_or_replace(other);
    d
}

fn child(layer: &str, color: Color) -> EntityType {
    let mut l = Line::new();
    l.common.layer = layer.to_string();
    l.common.color = color;
    EntityType::Line(l)
}

fn resolve(d: &Document, e: &EntityType, ins: [f32; 4]) -> [f32; 4] {
    // Insert sits on "Walls"; its layer style is the layer-0 target.
    let l0 = layer_render_style(d, "Walls");
    render_style_for_block_sub(d, e, ins, l0.pat_len, l0.pat, l0.lw_px, l0).0
}

#[test]
fn layer0_bylayer_inherits_insert_layer() {
    let d = doc();
    let walls = layer_render_style(&d, "Walls").color;
    let zero = layer_render_style(&d, "0").color;
    let c = resolve(&d, &child("0", Color::ByLayer), walls);
    assert_eq!(
        &c[..3],
        &walls[..3],
        "layer-0 child must show the insert's layer (Walls)"
    );
    assert_ne!(
        &c[..3],
        &zero[..3],
        "layer-0 child must NOT show layer 0's own color"
    );
}

#[test]
fn nonzero_layer_is_sticky() {
    let d = doc();
    let walls = layer_render_style(&d, "Walls").color;
    let other = layer_render_style(&d, "Other").color;
    let c = resolve(&d, &child("Other", Color::ByLayer), walls);
    assert_eq!(
        &c[..3],
        &other[..3],
        "a child on a normal layer keeps its own layer"
    );
}

#[test]
fn byblock_inherits_insert_color() {
    let d = doc();
    let ins = [0.2, 0.4, 0.6, 1.0];
    let c = resolve(&d, &child("0", Color::ByBlock), ins);
    assert_eq!(&c[..3], &ins[..3], "ByBlock child uses the insert's color");
}

// A *top-level* (non-block-child) entity on layer 0 with ByLayer colour
// resolves layer 0's own colour and follows it when the layer is recoloured.
// Regression guard for the issue 231 layer-0 repaint path.
#[test]
fn toplevel_layer0_bylayer_follows_layer_color() {
    let mut d = doc();
    let e = child("0", Color::ByLayer);
    let before = render_style_for(&d, &e).0;
    if let Some(l) = d.layers.get_mut("0") {
        l.color = Color::Index(3); // recolour layer 0 -> green
    }
    let after = render_style_for(&d, &e).0;
    let green = tess_util::aci_to_rgba(&Color::Index(3));
    assert_eq!(
        &after[..3],
        &green[..3],
        "top-level layer-0 ByLayer must follow layer 0's colour"
    );
    assert_ne!(
        &before[..3],
        &after[..3],
        "colour must change after recolour"
    );
}

#[test]
fn explicit_color_wins_even_on_layer0() {
    let d = doc();
    let walls = layer_render_style(&d, "Walls").color;
    let green = tess_util::aci_to_rgba(&Color::Index(3));
    let c = resolve(&d, &child("0", Color::Index(3)), walls);
    assert_eq!(
        &c[..3],
        &green[..3],
        "an explicit color must win even on layer 0"
    );
}

#[test]
fn layer0_preserves_child_transparency() {
    let d = doc();
    let walls = layer_render_style(&d, "Walls").color;
    let mut l = Line::new();
    l.common.layer = "0".to_string();
    l.common.color = Color::ByLayer;
    l.common.transparency = Transparency::from_percent(0.5); // 50% transparent
    let c = resolve(&d, &EntityType::Line(l), walls);
    assert_eq!(&c[..3], &walls[..3], "RGB inherited from the insert layer");
    assert!(
        (c[3] - 0.5).abs() < 0.02,
        "child's own 50% transparency is kept, got {}",
        c[3]
    );
}

#[test]
fn byblock_transparency_inherits_insert_alpha() {
    let d = doc();
    let mut entity = child("Other", Color::Index(3));
    entity.common_mut().transparency = Transparency::BY_BLOCK;
    let color = resolve(&d, &entity, [0.2, 0.4, 0.6, 0.25]);
    assert_eq!(color[3], 0.25);
}

#[test]
fn explicit_opaque_does_not_inherit_alpha() {
    let d = doc();
    let mut entity = child("0", Color::ByLayer);
    entity.common_mut().transparency = Transparency::OPAQUE;
    let color = resolve(&d, &entity, [0.2, 0.4, 0.6, 0.25]);
    assert_eq!(color[3], 1.0);
}

/// A layout that displays plot styles and plots lineweights still draws
/// hairlines while LWDISPLAY is off, as AutoCAD 2025 does on such a
/// drawing; turning LWDISPLAY on shows the lineweights.
#[test]
fn displayed_plot_styles_do_not_turn_lineweights_on() {
    let mut scene = Scene::new();
    scene.set_current_layout("Layout1".into());
    let mut settings = scene.session.effective_plot_settings().expect("layout settings");
    settings.current_style_sheet = crate::catalog::plot_style::MONOCHROME_PLOT_STYLE.into();
    settings.flags.show_plot_styles = true;
    settings.flags.print_lineweights = true;
    assert!(scene.set_layout_plot_settings("Layout1", &settings));

    scene.session.document.header.lineweight_display = false;
    assert!(!scene.session.lineweights_on_screen());
    scene.session.document.header.lineweight_display = true;
    assert!(scene.session.lineweights_on_screen());
}

#[test]
fn styled_hatches_survive_only_camera_edits_with_compatible_inputs() {
    use crate::catalog::plot_style::{PlotStyleTable, MONOCHROME_PLOT_STYLE};
    let mut scene = Scene::new();
    scene.set_current_layout("Layout1".into());
    let mut settings = scene.session.effective_plot_settings().unwrap();
    settings.current_style_sheet = MONOCHROME_PLOT_STYLE.into();
    settings.flags.show_plot_styles = true;
    assert!(scene.set_layout_plot_settings("Layout1", &settings));
    let set_fill = |scene: &Scene, fill| {
        let mut table = PlotStyleTable::builtin(MONOCHROME_PLOT_STYLE).unwrap();
        for entry in table.aci_entries.iter_mut() {
            entry.fill_style = fill;
        }
        scene.invalidate_display_plot_style();
        scene.memos.display_plot_style_cache.borrow_mut().insert(
            ("Layout1".into(), MONOCHROME_PLOT_STYLE.to_ascii_lowercase()),
            Some(Arc::new(table)),
        );
    };
    let mut vp = document::entities::Viewport::new();
    vp.width = 120.0;
    vp.height = 80.0;
    vp.view_height = 40.0;
    let handle = scene.add_entity(EntityType::Viewport(Box::new(vp)));
    scene.session.active_viewport = Some(handle);
    let mut hatch = scene.paper_sheet_fill().unwrap();
    hatch.aci = 1;
    let source = Arc::new(vec![hatch]);
    set_fill(&scene, 0);
    let draw = |scene: &Scene, scale| scene.display_styled_hatches(Arc::clone(&source), None, scale);
    let first = draw(&scene, 1.0);
    let epoch = scene.epochs.geometry_epoch;
    scene.pan_active_viewport(12.0, -4.0, Rectangle::with_size(Size::new(800.0, 600.0)));
    assert_ne!(scene.epochs.geometry_epoch, epoch);
    assert!(Arc::ptr_eq(&first, &draw(&scene, 1.0)));
    scene.zoom_active_viewport(1.0, None);
    assert!(Arc::ptr_eq(&first, &draw(&scene, 2.0)));
    let replaced = scene.display_styled_hatches(Arc::new(source.as_ref().clone()), None, 2.0);
    assert!(!Arc::ptr_eq(&first, &replaced));
    let extra = scene.display_styled_hatches(Arc::clone(&source), Some(&source), 2.0);
    assert_eq!(extra.len(), 2);
    scene.bump_geometry();
    assert!(!Arc::ptr_eq(&first, &draw(&scene, 2.0)));

    set_fill(&scene, 65);
    let patterned = draw(&scene, 1.0);
    let scaled = draw(&scene, 2.0);
    assert!(!Arc::ptr_eq(&patterned, &scaled));
    assert_eq!(patterned[0].scale, 1.0);
    assert_eq!(scaled[0].scale, 2.0);
}

/// Displayed plot styles recolour a repeated block's stubbed copies too,
/// not only its first copy. (#2030)
#[test]
fn display_plot_style_reaches_stubbed_block_copies() {
    use crate::scene::model::instance_model::{expand_stubs, stub_wire, RenderInstance};
    let mut scene = Scene::new();
    scene.set_current_layout("Layout1".into());
    let mut settings = scene.session.effective_plot_settings().expect("layout settings");
    settings.current_style_sheet = crate::catalog::plot_style::MONOCHROME_PLOT_STYLE.into();
    settings.flags.show_plot_styles = true;
    assert!(scene.set_layout_plot_settings("Layout1", &settings));
    let magenta = [1.0, 0.0, 1.0, 1.0];
    let points = vec![[0.0; 3], [1.0, 0.0, 0.0]];
    let mut copy = WireModel::solid("1".into(), points, magenta, false);
    copy.aci = 6;
    copy.render_instance = Some(Box::new(RenderInstance {
        source_id: 1,
        translation: [0.0; 3],
    }));
    let mut stub = stub_wire(
        Arc::new(vec![copy]),
        [0.0, 0.0, 1.0, 0.0],
        [5.0, 0.0, 0.0],
        0.0,
    );
    stub.name = "1".into();
    let (styled, _) = scene.display_styled_wires(Arc::new(vec![stub]), 1);
    let styled = expand_stubs(&styled);
    assert_eq!(styled.len(), 1);
    assert_eq!(styled[0].color[..3], [0.0; 3]);
}

/// Displayed plot styles recolour a block's prototype once: its copies
/// stay stubs that all point at one recoloured prototype, instead of
/// each copy being expanded into wires of its own.
#[test]
fn display_plot_style_keeps_block_copies_as_stubs_of_one_prototype() {
    use crate::scene::model::instance_model::{expand_stubs, stub_wire, RenderInstance};
    let mut scene = Scene::new();
    scene.set_current_layout("Layout1".into());
    let mut settings = scene.session.effective_plot_settings().expect("layout settings");
    settings.current_style_sheet = crate::catalog::plot_style::MONOCHROME_PLOT_STYLE.into();
    settings.flags.show_plot_styles = true;
    assert!(scene.set_layout_plot_settings("Layout1", &settings));
    let mut member = WireModel::solid("1".into(), vec![[0.0; 3], [1.0, 0.0, 0.0]], [1.0, 0.0, 1.0, 1.0], false);
    member.aci = 6;
    member.render_instance = Some(Box::new(RenderInstance { source_id: 1, translation: [0.0; 3] }));
    let prototype = Arc::new(vec![member]);
    let copies: Vec<WireModel> = (1..=3)
        .map(|index| {
            let mut copy = stub_wire(Arc::clone(&prototype), [0.0, 0.0, 1.0, 0.0], [5.0 * f64::from(index), 0.0, 0.0], 0.0);
            copy.name = "1".into();
            copy
        })
        .collect();
    let (styled, _) = scene.display_styled_wires(Arc::new(copies), 1);
    assert_eq!(styled.len(), 3, "the copies are not expanded");
    let prototypes: Vec<_> = styled
        .iter()
        .map(|wire| Arc::as_ptr(&wire.stub().expect("each copy stays a stub").prototype))
        .collect();
    assert!(prototypes.iter().all(|p| *p == prototypes[0]), "one recoloured prototype for every copy");
    assert_ne!(prototypes[0], Arc::as_ptr(&prototype), "the drawing's own prototype is left as it is");
    assert_eq!(prototype[0].color[..3], [1.0, 0.0, 1.0], "the source keeps its magenta");
    for wire in expand_stubs(&styled).iter() {
        assert_eq!(wire.color[..3], [0.0; 3], "every copy draws black");
    }
}

/// A displayed plot style's lineweights under a screen pixel stay apart:
/// the layout scales them by its pixels per millimetre, so 0.05 mm must
/// not leave here as wide as 0.25 mm. (#3470)
#[test]
fn display_plot_style_keeps_lineweights_under_a_pixel() {
    use crate::catalog::plot_style::{register_session_table, PlotStyleTable, LW_TABLE};
    let index = |mm: f32| {
        LW_TABLE
            .iter()
            .position(|weight| (weight - mm).abs() < 1e-6)
            .expect("standard lineweight") as u8
            + 1 // the style number of entry N is N + 1
    };
    let mut table = PlotStyleTable::builtin(crate::catalog::plot_style::MONOCHROME_PLOT_STYLE)
        .expect("built-in table");
    table.name = "issue-3470-lineweights.ctb".into();
    table.lineweights = LW_TABLE.to_vec();
    for (aci, mm) in [(1usize, 0.05), (2, 0.15), (3, 0.25)] {
        table.aci_entries[aci].lineweight = index(mm);
    }
    register_session_table(
        "issue-3470-lineweights.ctb",
        Arc::new(table.to_bytes().expect("encode the table")),
    );

    let mut scene = Scene::new();
    scene.set_current_layout("Layout1".into());
    let mut settings = scene.session.effective_plot_settings().expect("layout settings");
    settings.current_style_sheet = "issue-3470-lineweights.ctb".into();
    settings.flags.show_plot_styles = true;
    assert!(scene.set_layout_plot_settings("Layout1", &settings));
    let wires: Vec<WireModel> = (1..=3)
        .map(|aci| {
            let points = vec![[0.0, aci as f32, 0.0], [10.0, aci as f32, 0.0]];
            let mut wire = WireModel::solid(aci.to_string(), points, [1.0; 4], false);
            wire.aci = aci;
            wire
        })
        .collect();
    let (styled, _) = scene.display_styled_wires(Arc::new(wires), 1);
    let widths: Vec<f32> = styled.iter().map(|wire| wire.line_weight_px).collect();
    let expected: Vec<f32> = [0.05f32, 0.15, 0.25].iter().map(|mm| mm * MM_TO_PX).collect();
    for (width, want) in widths.iter().zip(&expected) {
        assert!(
            (width - want).abs() < 1e-4,
            "plot style lineweights 0.05 / 0.15 / 0.25 mm display as {widths:?} px, \
             expected {expected:?} px"
        );
    }
}

#[test]
fn render_environment_caching_and_face3d_fast_path() {
    let mut scene = Scene::new();
    assert!(!scene.has_face3d());

    scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        document::types::Vector3::new(0.0, 0.0, 0.0),
        document::types::Vector3::new(10.0, 10.0, 0.0),
    )));
    assert!(!scene.has_face3d());

    let mut bg = ViewportBackgroundSettings::canvas([0.1, 0.1, 0.1, 1.0]);
    scene.apply_document_render_environment(&mut bg);
    assert!(scene.caches.document_render_env_cache.borrow().is_some());

    let (epoch, len, _) = scene.caches.document_render_env_cache.borrow().clone().unwrap();
    assert_eq!(epoch, scene.epochs.geometry_epoch);
    assert_eq!(len, scene.session.document.objects.len());

    let mut bg2 = ViewportBackgroundSettings::canvas([0.2, 0.2, 0.2, 1.0]);
    scene.apply_document_render_environment(&mut bg2);
    assert_eq!(bg.fog_params, bg2.fog_params);

    // Test multiple Face3D additions and removals
    let face1 = document::entities::Face3D::new(
        document::types::Vector3::new(0.0, 0.0, 0.0),
        document::types::Vector3::new(10.0, 0.0, 0.0),
        document::types::Vector3::new(10.0, 10.0, 0.0),
        document::types::Vector3::new(0.0, 10.0, 0.0),
    );
    let face2 = document::entities::Face3D::new(
        document::types::Vector3::new(10.0, 0.0, 0.0),
        document::types::Vector3::new(20.0, 0.0, 0.0),
        document::types::Vector3::new(20.0, 10.0, 0.0),
        document::types::Vector3::new(10.0, 10.0, 0.0),
    );
    let fh1 = scene.add_entity(EntityType::Face3D(Box::new(face1)));
    assert!(scene.has_face3d());
    let fh2 = scene.add_entity(EntityType::Face3D(Box::new(face2)));
    assert!(scene.has_face3d());

    // Removing 1 of 2 faces must leave has_face3d() true!
    scene.session.document.remove_entity(fh1);
    scene.bump_entities(&[(fh1, crate::scene::ChangeKind::Removed)]);
    assert!(
        scene.has_face3d(),
        "has_face3d must remain true while fh2 still exists"
    );

    // Removing the 2nd face must update has_face3d() to false.
    scene.session.document.remove_entity(fh2);
    scene.bump_entities(&[(fh2, crate::scene::ChangeKind::Removed)]);
    assert!(
        !scene.has_face3d(),
        "has_face3d must become false when all Face3Ds are removed"
    );

    // bump_geometry_no_blocks must also invalidate has_face3d
    let fh3 = scene.add_entity(EntityType::Face3D(Box::new(document::entities::Face3D::new(
        document::types::Vector3::new(0.0, 0.0, 0.0),
        document::types::Vector3::new(1.0, 1.0, 1.0),
        document::types::Vector3::new(2.0, 2.0, 2.0),
        document::types::Vector3::new(3.0, 3.0, 3.0),
    ))));
    assert!(scene.has_face3d());
    scene.session.document.remove_entity(fh3);
    scene.bump_geometry_no_blocks();
    assert!(
        !scene.has_face3d(),
        "bump_geometry_no_blocks must invalidate has_face3d"
    );
}

#[test]
fn split_face3d_wires_correctness_and_parity() {
    let mut doc = document::Document::new();
    let face = document::entities::Face3D::new(
        document::types::Vector3::new(0.0, 0.0, 0.0),
        document::types::Vector3::new(10.0, 0.0, 0.0),
        document::types::Vector3::new(10.0, 10.0, 0.0),
        document::types::Vector3::new(0.0, 10.0, 0.0),
    );
    let face_h = doc.add_entity(EntityType::Face3D(Box::new(face))).unwrap();

    let line = document::entities::Line::from_points(
        document::types::Vector3::new(0.0, 0.0, 0.0),
        document::types::Vector3::new(5.0, 5.0, 0.0),
    );
    let line_h = doc.add_entity(EntityType::Line(line)).unwrap();

    let w_face = WireModel {
        name: face_h.value().to_string().into(),
        ..Default::default()
    };

    let w_line = WireModel {
        name: line_h.value().to_string().into(),
        ..Default::default()
    };

    let w_other = WireModel {
        name: "grid_wire".to_string().into(),
        ..Default::default()
    };

    let wires = vec![w_face.clone(), w_line.clone(), w_other.clone()];

    // Compare legacy split_face3d_wires with optimized split_face3d_wires_with_handles
    let (f1, o1) = split_face3d_wires(&wires, &doc);

    let face3d_handles: rustc_hash::FxHashSet<u64> = doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Face3D(f) => Some(f.common.handle.value()),
            _ => None,
        })
        .collect();
    let (f2, o2) = split_face3d_wires_with_handles(&wires, &face3d_handles);

    assert_eq!(f1.len(), 1);
    assert_eq!(f2.len(), 1);
    assert_eq!(f1[0].name, face_h.value().to_string());
    assert_eq!(f2[0].name, face_h.value().to_string());

    assert_eq!(o1.len(), 2);
    assert_eq!(o2.len(), 2);
    assert_eq!(o1[0].name, line_h.value().to_string());
    assert_eq!(o2[0].name, line_h.value().to_string());
    assert_eq!(o1[1].name, "grid_wire");
    assert_eq!(o2[1].name, "grid_wire");

    // When no Face3D handles exist, split_face3d_wires_with_handles returns empty face3d
    let empty_set = rustc_hash::FxHashSet::default();
    let (f_empty, o_empty) = split_face3d_wires_with_handles(&wires, &empty_set);
    assert!(f_empty.is_empty());
    assert_eq!(o_empty.len(), wires.len());
}

#[test]
fn face3d_split_patch_matches_full_partition_after_line_insert() {
    use crate::scene::{ChangeKind, WireGpuPatch, WireIndexEdit};
    let make_wire = |name: &str| WireModel { name: name.to_string().into(), ..Default::default() };
    let mut source = vec![make_wire("1"), make_wire("2"), make_wire("grid")];
    let face_handles = rustc_hash::FxHashSet::from_iter([2]);
    let (faces, others, slots) = split_face3d_wires_with_slots(&source, &face_handles);
    let previous = (Arc::new(faces), Some(Arc::new(others)), Arc::new(slots));
    let old_faces = Arc::clone(&previous.0);
    source.insert(1, make_wire("3"));
    let handle = Handle::new(3);
    let patch = WireGpuPatch {
        preserve_hidden: false,
        changes: Arc::new(vec![(handle, ChangeKind::Added)]),
        runs: Arc::new(Default::default()),
        index_edits: Arc::new(vec![WireIndexEdit {
            handle, start: 1, old_len: 0, new_len: 1, visible: true,
        }]),
        new_handles_are_suffix: true,
        face_pass_changed: false,
        text_pass_changed: false,
        rebuild_handle_index: false,
    };
    let (faces, others, slots) = patch_face3d_split(previous, &source, &patch).unwrap();
    let (full_faces, full_others, full_slots) = split_face3d_wires_with_slots(&source, &face_handles);
    let names = |wires: &[WireModel]| wires.iter().map(|w| w.name.to_string()).collect::<Vec<_>>();
    assert!(Arc::ptr_eq(&faces, &old_faces));
    assert_eq!(names(&faces), names(&full_faces));
    assert_eq!(names(&others.unwrap()), names(&full_others));
    assert_eq!(*slots, full_slots);
}

#[test]
fn backgrounds_and_light_files_on_a_server_wait_until_it_is_allowed() {
    let folder = tempfile::tempdir().unwrap();
    let picture = image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]));
    picture.save(folder.path().join("a.png")).unwrap();
    std::fs::write(
        folder.path().join("a.ies"),
        "IESNA:LM-63-1995\nTILT=NONE\n1 1000 1 3 1 1 1 0 0 0\n1 1 1\n0 45 90\n0\n900 500 10\n",
    )
    .unwrap();
    let Some(share) = crate::servers::for_tests::Share::of(folder.path()) else {
        return;
    };
    let (image, light) = (share.path("a.png"), share.path("a.ies"));
    let scene = Scene::new();
    assert!(scene.resolve_background_image_uncached(&image).is_none());
    assert!(scene.photometric_web_profile(&light).is_none());
    share.allow();
    assert!(scene.resolve_background_image_uncached(&image).is_some());
    assert!(scene.photometric_web_profile(&light).is_some());
}

#[test]
fn background_image_cache_correctness() {
    let scene = Scene::new();
    // Empty reference returns None immediately without caching
    assert!(scene.background_image("").is_none());
    assert!(scene.background_image("   ").is_none());
    assert!(scene.memos.background_image_cache.borrow().is_empty());

    // Non-existent file returns None and is cached to avoid repeated disk checks
    let missing = "non_existent_background_image_test_file.png";
    assert!(scene.background_image(missing).is_none());
    assert!(scene.memos.background_image_cache.borrow().contains_key(missing));
    assert!(scene
        .memos.background_image_cache
        .borrow()
        .get(missing)
        .unwrap()
        .is_none());

    // Second call hits cache
    assert!(scene.background_image(missing).is_none());

    // Invalidation clears background image cache
    scene.invalidate_render_environment_cache();
    assert!(scene.memos.background_image_cache.borrow().is_empty());
}

#[test]
fn render_environment_objects_cache_and_apply() {
    let mut scene = Scene::new();

    let renv = document::objects::RenderEnvironment {
        fog_enabled: true,
        fog_color: [100, 150, 200],
        fog_background_enabled: true,
        fog_density_near: 25.0,
        fog_density_far: 75.0,
        fog_distance_near: 10.0,
        fog_distance_far: 100.0,
        ..Default::default()
    };

    let handle = Handle::new(42);
    scene.session.document.objects.insert(
        handle,
        document::objects::ObjectType::ClassObject(document::objects::ClassObject::new(
            document::objects::ClassObjectData::RenderEnvironment(renv),
        )),
    );
    scene.caches.object_data_cache = crate::entities::object_data::build_cache(&scene.session.document);
    assert_eq!(
        crate::entities::object_data::render_environments(&scene.caches.object_data_cache),
        &[handle]
    );

    let mut bg = ViewportBackgroundSettings::canvas([0.0, 0.0, 0.0, 1.0]);
    scene.apply_document_render_environment(&mut bg);

    // Fog color correctly converted to 0..1
    assert!((bg.fog_color[0] - 100.0 / 255.0).abs() < 1e-5);
    assert!((bg.fog_color[1] - 150.0 / 255.0).abs() < 1e-5);
    assert!((bg.fog_color[2] - 200.0 / 255.0).abs() < 1e-5);
    assert_eq!(bg.fog_color[3], 1.0);

    // Fog params
    assert_eq!(bg.fog_params[0], 1.0); // fog enabled
    assert_eq!(bg.fog_params[1], 1.0); // fog background enabled
    assert!((bg.fog_params[2] - 0.25).abs() < 1e-5); // near density 25% -> 0.25
    assert!((bg.fog_params[3] - 0.75).abs() < 1e-5); // far density 75% -> 0.75

    // Fog distances
    assert_eq!(bg.fog_distances[0], 10.0);
    assert_eq!(bg.fog_distances[1], 100.0);

    // Cache must be populated
    assert!(scene.caches.document_render_env_cache.borrow().is_some());
}
