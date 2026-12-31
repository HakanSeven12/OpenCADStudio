use super::*;
use crate::io::xref_model::RefKind;

#[test]
fn nested_row_label_does_not_claim_geometry_is_hidden() {
    let _guard = crate::ui::headless_ui_lock();
    let entry = entry(1, "Detail", "detail.ifccad");
    let element = xref_row(
        DisplayRow {
            index: 0,
            depth: 0,
            is_nested: true,
        },
        &entry,
        false,
        1200.,
        &[400., 180., 100., 120., 100., 300.],
        RowFlyout::None,
        false,
    );
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), (1400., 900.), element);
    let expected = format!("Detail{}", crate::t!(" (nested)"));
    assert!(
        ui.find(expected.as_str()).is_ok(),
        "nested geometry must not be labelled not rendered"
    );
}

#[test]
fn size_formats_without_deps() {
    assert_eq!(format_size(None), "—");
    assert_eq!(format_size(Some(0)), "0 B");
    assert_eq!(format_size(Some(900)), "900 B");
    assert_eq!(format_size(Some(2048)), "2.0 KB");
    assert_eq!(format_size(Some(5 * 1_048_576)), "5.0 MB");
}

#[test]
fn date_formats_known_days() {
    assert_eq!(format_date(None), "—");
    let day = |days: u64| {
        format_date(Some(
            UNIX_EPOCH + std::time::Duration::from_secs(days * 86_400),
        ))
    };
    assert_eq!(day(0), "1970-01-01");
    assert_eq!(day(10957), "2000-01-01");
    assert_eq!(day(19723), "2024-01-01");
}

fn entry(key: u64, name: &str, saved: &str) -> ReferenceEntry {
    let mut e = ReferenceEntry::new(key, name, RefKind::DwgXref);
    e.saved_path = saved.to_string();
    e
}

/// The type column names the kind of file of a point cloud.
#[test]
fn a_point_cloud_says_its_kind_of_file() {
    for (saved, kind) in [("a.rcs", "RCS"), ("a.rcp", "RCP"), (r".\sites\a.LAS", "LAS"), ("a.laz", "LAZ")] {
        let mut cloud = entry(1, "A", saved);
        cloud.kind = RefKind::PointCloud;
        assert_eq!(type_text(&cloud), kind);
    }
}

#[test]
fn select_toggles_anchor_and_set() {
    let mut panel = XrefManagerPanel {
        entries: vec![entry(1, "A", "a.dwg"), entry(2, "B", "b.dwg")],
        ..Default::default()
    };
    panel.toggle_select(0);
    panel.toggle_select(1);
    assert!(panel.selected.contains(&0) && panel.selected.contains(&1));
    assert_eq!(panel.anchor, Some(1));
    panel.toggle_select(1);
    assert!(!panel.selected.contains(&1));
    assert_eq!(panel.anchor, Some(0));
    panel.toggle_select(9); // out of range: no-op
    assert_eq!(panel.selected.len(), 1);
}

#[test]
fn tree_skips_repeat_paths() {
    let mut panel = XrefManagerPanel {
        entries: vec![
            entry(1, "A", "a.dwg"),
            entry(2, "B", "b.dwg"),
            entry(3, "B2", "b.dwg"),
        ],
        ..Default::default()
    };
    panel.tree = true;
    // Host row leads; same file under two names renders twice; only
    // exact (path, name) repeats collapse.
    let rows = panel.display_rows();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].index, HOST_ROW);
    assert!(rows[1..].iter().all(|r| r.depth >= 1));
    panel.entries.push(entry(4, "B", "b.dwg"));
    assert_eq!(panel.display_rows().len(), 4);
    // Mark B2 nested under A: A claims (a.dwg, A), B2-as-child claims
    // (b.dwg, B2); the B root still renders as (b.dwg, B).
    panel.nested.insert(2);
    panel.children.insert(1, vec![2]);
    panel.expanded.insert(1);
    let rows = panel.display_rows();
    assert_eq!(rows.len(), 4); // host, A, B2-as-child-of-A, B
    assert!(rows.iter().any(|r| r.index == 2 && r.is_nested));
    // A second parent claiming the same child shows nothing twice.
    panel.entries.push(entry(5, "C", "c.dwg"));
    panel.children.insert(5, vec![2]);
    panel.expanded.insert(5);
    let count = panel.display_rows().iter().filter(|r| r.index == 2).count();
    assert_eq!(count, 1);
}

#[test]
fn host_row_leads_and_ignores_selection() {
    let mut panel = XrefManagerPanel {
        entries: vec![entry(1, "A", "a.dwg")],
        ..Default::default()
    };
    panel.host_name = "host".to_string();
    for tree in [false, true] {
        panel.tree = tree;
        let rows = panel.display_rows();
        assert_eq!(rows[0].index, HOST_ROW);
        assert_eq!(rows[0].depth, 0);
    }
    panel.toggle_select(HOST_ROW); // no-op, never selected
    assert!(panel.selected.is_empty());
    assert_eq!(panel.anchor, None);
}

#[test]
fn tree_selects_single_reference() {
    let mut panel = XrefManagerPanel {
        entries: vec![entry(1, "A", "a.dwg"), entry(2, "B", "b.dwg")],
        ..Default::default()
    };
    panel.tree = true;
    panel.toggle_select(0);
    panel.toggle_select(1);
    assert_eq!(panel.selected, HashSet::from([1]));
    assert_eq!(panel.anchor, Some(1));
    panel.tree = false;
    panel.toggle_select(0);
    assert_eq!(panel.selected, HashSet::from([0, 1]));
}

#[test]
fn actionable_selection_skips_nested() {
    let mut panel = XrefManagerPanel {
        entries: vec![entry(1, "A", "a.dwg"), entry(2, "B", "b.dwg")],
        ..Default::default()
    };
    panel.nested.insert(1);
    panel.toggle_select(0);
    panel.toggle_select(1);
    assert!(panel.selection_has_nested());
    // Only the direct row is actionable; the nested row stays read-only.
    assert_eq!(panel.actionable_selection(), vec![0]);
    panel.toggle_select(1);
    assert!(!panel.selection_has_nested());
}

#[test]
fn column_drag_clamps_and_ignores_unknown() {
    let mut panel = XrefManagerPanel::default();
    assert_eq!(panel.col_widths, super::DEFAULT_COL_WIDTHS);
    panel.drag_col_by(0, 40.0);
    assert_eq!(panel.col_widths[0], super::DEFAULT_COL_WIDTHS[0] + 40.0);
    panel.drag_col_by(1, -1000.0);
    assert_eq!(panel.col_widths[1], super::COL_MIN_W);
    panel.drag_col_by(2, 10000.0);
    assert_eq!(panel.col_widths[2], super::COL_MAX_W);
    panel.drag_col_by(99, 10.0); // no-op, no panic
    assert_eq!(
        panel.table_content_width(),
        panel.col_widths.iter().sum::<f32>() + super::COL_GUTTER * 5.0
    );
}

#[test]
fn status_icons_are_unique_per_status() {
    use super::{status_icon_key, RefStatus};
    let all = [
        RefStatus::Loaded,
        RefStatus::Unloaded,
        RefStatus::NotFound,
        RefStatus::Failed,
        RefStatus::Stale,
        RefStatus::Orphaned,
        RefStatus::Unreferenced,
    ];
    let mut seen = std::collections::HashSet::new();
    for status in all {
        let (bytes, tone) = status_icon_key(status);
        assert!(
            seen.insert((bytes.as_ptr(), tone)),
            "status {status:?} shares its icon with another state"
        );
    }
    assert_eq!(seen.len(), all.len());
}

#[test]
fn image_format_reads_extension() {
    assert_eq!(image_format("C:/exa/plan.BMP"), "BMP");
    assert_eq!(image_format("a/b/c.png"), "PNG");
    assert_eq!(image_format("noext"), "Image");
    assert_eq!(image_format("toolong.abcdef"), "Image");
    assert_eq!(image_format(""), "Image");
}

#[test]
fn click_select_single_then_range() {
    use super::SelectExtend;
    use super::XrefRowId;
    let id = |key: u64, saved: &str| XrefRowId::of(key, saved);
    let mut panel = XrefManagerPanel {
        entries: vec![
            entry(1, "A", "a.dwg"),
            entry(2, "B", "b.dwg"),
            entry(3, "C", "c.dwg"),
        ],
        ..Default::default()
    };
    // Plain click selects exactly one row.
    panel.click_select(&id(1, "a.dwg"), SelectExtend::Single);
    panel.click_select(&id(3, "c.dwg"), SelectExtend::Single);
    assert_eq!(panel.selected, HashSet::from([2]));
    assert_eq!(panel.anchor, Some(2));
    // Shift-click extends a contiguous range from the anchor.
    panel.click_select(&id(3, "c.dwg"), SelectExtend::Single);
    panel.click_select(&id(1, "a.dwg"), SelectExtend::Range);
    assert_eq!(panel.selected, HashSet::from([0, 1, 2]));
    // Repeated extends keep the original anchor — rows are never lost.
    panel.entries.push(entry(4, "D", "d.dwg"));
    panel.entries.push(entry(5, "E", "e.dwg"));
    panel.click_select(&id(5, "e.dwg"), SelectExtend::Range);
    assert_eq!(panel.selected, HashSet::from([2, 3, 4]));
    assert_eq!(panel.anchor, Some(2));
    // Ctrl-click toggles one row.
    panel.click_select(&id(4, "d.dwg"), SelectExtend::Toggle);
    assert_eq!(panel.selected, HashSet::from([2, 4]));
    // Range with no anchor starts at the clicked row.
    let mut fresh = XrefManagerPanel {
        entries: vec![entry(1, "A", "a.dwg"), entry(2, "B", "b.dwg")],
        ..Default::default()
    };
    fresh.click_select(&id(2, "b.dwg"), SelectExtend::Range);
    assert_eq!(fresh.selected, HashSet::from([1]));
}

#[test]
fn expand_collapses_by_default() {
    let mut panel = XrefManagerPanel {
        entries: vec![entry(1, "A", "a.dwg"), entry(2, "B", "b.dwg")],
        ..Default::default()
    };
    panel.nested.insert(1);
    panel.children.insert(1, vec![1]);
    panel.tree = true;
    assert!(!panel.display_rows().iter().any(|r| r.is_nested));
    panel.toggle_expand(1);
    assert!(panel.display_rows().iter().any(|r| r.is_nested));
    panel.toggle_expand(1);
    assert!(!panel.display_rows().iter().any(|r| r.is_nested));
}

fn preview_doc2(dir: &std::path::Path) -> document::Document {
    // Two referenced images → genuine multi-select.
    use document::objects::{ImageDefinition, ObjectType};
    let mut doc = document::Document::new();
    for (i, name) in ["a.png", "b.png"].iter().enumerate() {
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([9, 9, 9, 255]));
        img.save(dir.join(name)).unwrap();
        let path = dir.join(name).to_string_lossy().into_owned();
        let h = doc.allocate_handle();
        let mut def = ImageDefinition::with_dimensions(path.clone(), 8, 8);
        def.handle = h;
        doc.objects.insert(h, ObjectType::ImageDefinition(def));
        let mut ent = document::entities::RasterImage::new(
            &path,
            document::types::Vector3::ZERO,
            8.0 + i as f64,
            8.0,
        );
        ent.definition_handle = Some(h);
        doc.add_entity(document::EntityType::RasterImage(Box::new(ent)))
            .unwrap();
    }
    doc
}

fn preview_doc(dir: &std::path::Path, name: &str) -> document::Document {
    // Referenced 8x8 PNG under `dir`; the entry resolves Loaded.
    use document::objects::{ImageDefinition, ObjectType};
    let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([9, 9, 9, 255]));
    img.save(dir.join(name)).unwrap();
    let img_path = dir.join(name).to_string_lossy().into_owned();
    let mut doc = document::Document::new();
    let h = doc.allocate_handle();
    let mut def = ImageDefinition::with_dimensions(img_path.clone(), 8, 8);
    def.handle = h;
    doc.objects.insert(h, ObjectType::ImageDefinition(def));
    let mut ent = document::entities::RasterImage::new(
        &img_path,
        document::types::Vector3::ZERO,
        8.0,
        8.0,
    );
    ent.definition_handle = Some(h);
    doc.add_entity(document::EntityType::RasterImage(Box::new(ent)))
        .unwrap();
    doc
}

#[test]
fn preview_decodes_for_single_selection() {
    let dir = std::env::temp_dir().join(format!(
        "ocs_xref_preview_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let doc = preview_doc(&dir, "img.png");
    let mut panel = XrefManagerPanel::default();
    let empty = std::collections::HashSet::new();
    let no_prev = std::collections::HashMap::new();
    panel.refresh(&doc, &dir, &empty, &no_prev, "host", "");
    panel.read_preview_now();
    assert!(panel.previews.is_empty(), "nothing selected → no decode");
    panel.toggle_select(0);
    panel.refresh(&doc, &dir, &empty, &no_prev, "host", "");
    panel.read_preview_now();
    assert_eq!(panel.previews.len(), 1, "single anchor decodes once");
    let (handle, _) = panel.previews.iter().next().unwrap();
    assert!(panel.entries.iter().any(|e| e.key == handle.0));
    std::fs::remove_dir_all(&dir).ok();
}

/// A selection asks for its preview once and decodes nothing itself; a
/// decode that ends after a refresh is dropped.
#[test]
fn a_selection_asks_for_its_preview_and_a_stale_one_is_dropped() {
    let dir = std::env::temp_dir().join(format!("ocs_xref_preview_ask_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let doc = preview_doc(&dir, "img.png");
    let mut panel = XrefManagerPanel::default();
    let empty = std::collections::HashSet::new();
    let no_prev = std::collections::HashMap::new();
    panel.refresh(&doc, &dir, &empty, &no_prev, "host", "");
    panel.toggle_select(0);
    assert!(panel.previews.is_empty(), "no decode during the selection");
    let request = panel.take_preview_request().expect("a request");
    let id = XrefRowId::of(panel.entries[0].key, &panel.entries[0].saved_path);
    panel.click_select(&id, SelectExtend::Single);
    assert!(
        panel.take_preview_request().is_none(),
        "asked once while it decodes"
    );
    let preview = read_preview(&request.entry);
    assert!(preview.is_some());
    panel.refresh(&doc, &dir, &empty, &no_prev, "host", "");
    panel.preview_read(request.generation, request.key, preview);
    assert!(
        panel.previews.is_empty(),
        "a decode from before the refresh"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn preview_skipped_for_multi_selection() {
    // Spec: the preview pane shows an image for a single selected
    // reference only — multi-select decodes nothing (grey field).
    let dir = std::env::temp_dir().join(format!(
        "ocs_xref_preview_multi_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let doc = preview_doc2(&dir);
    let mut panel = XrefManagerPanel::default();
    let empty = std::collections::HashSet::new();
    let no_prev = std::collections::HashMap::new();
    panel.refresh(&doc, &dir, &empty, &no_prev, "host", "");
    // One image row exists; duplicate it as a second row to multi-select.
    panel.entries.push(panel.entries[0].clone());
    panel.toggle_select(0);
    panel.toggle_select(1);
    assert_eq!(panel.selected.len(), 2);
    panel.refresh(&doc, &dir, &empty, &no_prev, "host", "");
    panel.read_preview_now();
    assert!(
        panel.previews.is_empty(),
        "multi-select → grey field, no decode"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn preview_missing_without_embedded_data() {
    // A DWG reference whose file has no embedded preview resolves to no
    // preview (placeholder path), never an error.
    let dir = std::env::temp_dir().join(format!(
        "ocs_xref_preview_dwg_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("plan.dwg"), b"not-a-real-dwg").unwrap();
    let mut doc = document::Document::new();
    let mut br = document::tables::BlockRecord::new("PLAN");
    br.flags.is_xref = true;
    br.xref_path = dir.join("plan.dwg").to_string_lossy().into_owned();
    br.handle = doc.allocate_handle();
    doc.block_records.add(br).unwrap();
    let mut panel = XrefManagerPanel::default();
    let empty = std::collections::HashSet::new();
    let no_prev = std::collections::HashMap::new();
    panel.refresh(&doc, &dir, &empty, &no_prev, "host", "");
    panel.toggle_select(0);
    panel.refresh(&doc, &dir, &empty, &no_prev, "host", "");
    panel.read_preview_now();
    assert!(
        panel.previews.is_empty(),
        "undecodable file → placeholder, no cache entry"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn preview_decodes_unloaded_entry_with_file() {
    // Previews key off file resolvability, not load state: an Unloaded
    // image whose file exists still decodes.
    use crate::io::xref_model::UnloadKey;
    let dir = std::env::temp_dir().join(format!(
        "ocs_xref_preview_unloaded_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let doc = preview_doc(&dir, "img.png");
    let key = doc
        .objects
        .iter()
        .find_map(|(h, o)| match o {
            document::objects::ObjectType::ImageDefinition(_) => Some(h.value()),
            _ => None,
        })
        .unwrap();
    let mut unloaded = std::collections::HashSet::new();
    unloaded.insert(UnloadKey::Direct(key));
    let no_prev = std::collections::HashMap::new();
    let mut panel = XrefManagerPanel::default();
    panel.refresh(&doc, &dir, &unloaded, &no_prev, "host", "");
    panel.toggle_select(0);
    panel.refresh(&doc, &dir, &unloaded, &no_prev, "host", "");
    panel.read_preview_now();
    assert_eq!(panel.previews.len(), 1);
    std::fs::remove_dir_all(&dir).ok();
}

// ── Headless click-delivery tests for the row context menu ──────────
//
// These drive the REAL iced runtime through the `iced_test` headless
// simulator — including the `iced_aw::ContextMenu` overlay — and prove
// that clicks on menu rows publish their messages.

type MenuSimulator = iced_test::simulator::Simulator<'static, Message>;

/// Builds the shipped row menu inside a real `ContextMenu` overlay and
/// opens it with a synthetic right-click on the underlay, mirroring a
/// user right-clicking a reference row.
fn open_row_menu(flyout: RowFlyout) -> MenuSimulator {
    let row_id = XrefRowId::of(0, "");
    let mut ui = iced_test::simulator(iced_aw::ContextMenu::new(text("anchor"), move || {
        row_menu_for(
            row_id.clone(),
            flyout,
            false,
            Pathtype::Relative,
            None,
            RefKind::Image,
        )
    }));
    let anchor = ui.find("anchor").expect("anchor underlay present");
    let center = anchor.visible_bounds().expect("anchor visible").center();
    ui.point_at(center);
    ui.simulate([iced_core::Event::Mouse(iced::mouse::Event::ButtonPressed(
        iced::mouse::Button::Right,
    ))]);
    ui
}

fn published_ops(ui: MenuSimulator) -> Vec<(XrefRowId, XrefPaletteOp)> {
    let mut ops = Vec::new();
    for message in ui.into_messages() {
        if let Message::Xref(XrefMsg::RowOp(id, op)) = message {
            ops.push((id, op));
        }
    }
    ops
}

#[test]
fn search_shows_parents_and_restores_folds_without_hidden_selection() {
    let mut panel = XrefManagerPanel::default();
    let mut mid = entry(3, "Middle", "mid.dwg");
    mid.parent_key = Some(1);
    let mut leaf = entry(4, "Mapa Łodzi", "leaf.dwg");
    leaf.parent_key = Some(3);
    panel.entries = vec![entry(1, "Site", "a.dwg"), entry(2, "Other", "b.dwg"), mid, leaf];
    panel.children = HashMap::from([(1, vec![2]), (3, vec![3])]);
    panel.nested = HashSet::from([2, 3]);
    panel.tree = true;
    panel.toggle_expand(1);
    panel.toggle_select(2);
    panel.toggle_host();
    assert_eq!(panel.display_rows().len(), 1);
    assert!(panel.selected.is_empty());
    panel.set_filter(" ŁODZI ".into());
    let visible = |p: &XrefManagerPanel| {
        p.display_rows().iter().map(|r| (r.index, r.depth)).collect::<Vec<_>>()
    };
    assert_eq!(visible(&panel), [(HOST_ROW, 0), (0, 1), (2, 2), (3, 3)]);
    panel.toggle_select(3);
    panel.toggle_expand(3);
    assert_eq!(panel.anchor, None);
    assert_eq!(visible(&panel), [(HOST_ROW, 0), (0, 1), (2, 2)]);
    panel.set_filter("absent".into());
    assert!(panel.display_rows().is_empty());
    panel.set_filter(String::new());
    assert_eq!(panel.display_rows().len(), 1);
    panel.toggle_host();
    assert_eq!(visible(&panel), [(HOST_ROW, 0), (0, 1), (2, 2), (1, 1)]);
}

#[test]
fn filtered_ranges_follow_the_sorted_names_and_tab_changes_clear_them() {
    let mut panel = XrefManagerPanel::default();
    panel.set_source_tab(1);
    let first = entry(1, "Plan C", "a.dwg");
    panel.entries = vec![
        first,
        entry(2, "Other", "b.dwg"),
        entry(3, "Plan A", "c.dwg"),
        entry(4, "Plan B", "d.dwg"),
    ];
    panel.sort = Some((0, true));
    panel.set_filter("plan".into());
    let id = XrefRowId::of(1, "a.dwg");
    panel.click_select(&id, SelectExtend::Single);
    panel.click_select(&XrefRowId::of(3, "c.dwg"), SelectExtend::Range);
    assert_eq!(panel.actionable_selection(), [0, 2, 3]);
    panel.set_filter("plan c".into());
    assert_eq!(panel.actionable_selection(), [0]);
    panel.rename = Some((id, "Draft".into()));
    panel.set_source_tab(2);
    assert!(panel.rename.is_none());
    assert!(panel.selected.is_empty());
    assert_eq!(panel.display_rows().len(), 5);
}

#[test]
fn xref_context_menu_and_double_click_start_the_same_name_editor() {
    let _guard = crate::ui::headless_ui_lock();
    let mut menu = open_row_menu(RowFlyout::None);
    menu.click(crate::tr!("xref-palette", "rename").as_str())
        .unwrap();
    assert!(menu
        .into_messages()
        .any(|msg| matches!(msg, Message::Xref(XrefMsg::RenameStart(_)))));

    let entry = entry(9, "Direct reference", "direct.dwg");
    let mut details = iced_test::simulator(reference_name_detail(&entry, None));
    details.click("Direct reference").unwrap();
    details.click("Direct reference").unwrap();
    let mut panel = XrefManagerPanel::default();
    let clicks: Vec<_> = details
        .into_messages()
        .filter_map(|msg| match msg {
            Message::Xref(XrefMsg::NameReleased(id)) if id.key == 9 => {
                Some(panel.name_double_click(&id, iced::Point::ORIGIN))
            }
            _ => None,
        })
        .collect();
    assert_eq!(clicks, [false, true]);
    assert!(!can_rename(RefKind::Image, true));
    assert!(!can_rename(RefKind::DwgXref, true));
    assert!(!can_rename(RefKind::Underlay, false));
    assert!(!can_rename(RefKind::PointCloud, false));
}

#[test]
fn xref_host_caret_accepts_a_pointer_click() {
    let _guard = crate::ui::headless_ui_lock();
    let mut ui = iced_test::simulator(tree_host_row(
        DisplayRow { index: HOST_ROW, depth: 0, is_nested: false },
        "Host",
        true,
    ));
    let y = ui
        .find("Host*")
        .unwrap()
        .visible_bounds()
        .unwrap()
        .center()
        .y;
    ui.point_at(iced::Point::new(km::CELL_PAD_X + km::INDENT * 0.5, y));
    ui.simulate([
        iced_core::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
        iced_core::Event::Mouse(iced::mouse::Event::ButtonReleased(
            iced::mouse::Button::Left,
        )),
    ]);
    assert!(ui
        .into_messages()
        .any(|msg| matches!(msg, Message::Xref(XrefMsg::ToggleHost))));
}

#[test]
fn details_context_menu_copies_value_and_opens_file_location() {
    let _guard = crate::ui::headless_ui_lock();
    let path = "references/plan.dwg";
    let resolved = "/drawings/references/plan.dwg";
    let mut ui = iced_test::simulator(detail_path_row("Saved Path", path, Some(resolved)));
    let target = ui.find(path).expect("path input present");
    let center = target.visible_bounds().expect("path input visible").center();
    ui.point_at(center);
    ui.simulate([iced_core::Event::Mouse(iced::mouse::Event::ButtonPressed(
        iced::mouse::Button::Right,
    ))]);
    ui.click(crate::t!("Copy to Clipboard").as_ref())
        .expect("Copy to Clipboard item clickable");
    assert!(ui.into_messages().any(|msg| matches!(
        msg,
        Message::Xref(XrefMsg::DetailCopy(val)) if val == path
    )));

    let mut ui = iced_test::simulator(detail_path_row("Saved Path", path, Some(resolved)));
    let target = ui.find(path).expect("path input present");
    let center = target.visible_bounds().expect("path input visible").center();
    ui.point_at(center);
    ui.simulate([iced_core::Event::Mouse(iced::mouse::Event::ButtonPressed(
        iced::mouse::Button::Right,
    ))]);
    ui.click(crate::t!("Open File Location").as_ref())
        .expect("Open File Location item clickable");
    assert!(ui.into_messages().any(|msg| matches!(
        msg,
        Message::Xref(XrefMsg::DetailOpenLocation(val)) if val == resolved
    )));
}

#[test]
fn xref_menu_draw_order_uses_the_clicked_identity() {
    let _guard = crate::ui::headless_ui_lock();
    for (label, front) in [
        (crate::t!("Bring to Front"), true),
        (crate::t!("Send to Back"), false),
    ] {
        let mut ui = open_row_menu(RowFlyout::None);
        ui.click(label.as_ref()).expect("draw order action");
        assert!(ui.into_messages().any(|message| matches!(
            message, Message::Xref(XrefMsg::RowDrawOrder(id, value))
                if id == XrefRowId::of(0, "") && front == value
        )));
    }
}

#[test]
fn context_menu_row_click_delivers_op() {
    let unload = crate::t!("Unload").into_owned();
    let mut ui = open_row_menu(RowFlyout::None);
    ui.click(unload.as_str())
        .expect("Unload row is clickable inside the overlay");
    assert!(
        published_ops(ui).contains(&(XrefRowId::of(0, ""), XrefPaletteOp::Unload)),
        "clicking Unload must publish XrefRowOp(row, Unload)"
    );
}

#[test]
fn hover_change_path_row_requests_flyout() {
    // The "Change Path Type >" row reveals the second menu on hover.
    let label = crate::t!("Change Path Type").into_owned();
    let mut ui = open_row_menu(RowFlyout::None);
    let target = ui
        .find(label.as_str())
        .expect("Change Path Type row present in overlay");
    let center = target.visible_bounds().expect("row visible").center();
    ui.point_at(center);
    ui.simulate([iced_core::Event::Mouse(iced::mouse::Event::CursorMoved {
        position: center,
    })]);
    let mut saw_enter = false;
    for message in ui.into_messages() {
        if matches!(
            message,
            Message::Xref(XrefMsg::RowFlyoutEnter(RowFlyout::ChangePath))
        ) {
            saw_enter = true;
        }
    }
    assert!(
        saw_enter,
        "hovering Change Path Type must publish XrefRowChangePathEnter (opens the second menu)"
    );
}

/// An attached drawing's menu turns it into an overlay and binds it as
/// an insert (#5417).
#[test]
fn dwg_row_menu_sets_reference_type_and_binds() {
    use crate::io::xref_model::RefType;
    let open = |flyout: RowFlyout| {
        let mut ui = iced_test::simulator(iced_aw::ContextMenu::new(text("anchor"), move || {
            row_menu_for(
                XrefRowId::of(0, ""),
                flyout,
                false,
                Pathtype::Relative,
                Some(RefType::Attach),
                RefKind::DwgXref,
            )
        }));
        let anchor = ui.find("anchor").expect("anchor underlay present");
        let center = anchor.visible_bounds().expect("anchor visible").center();
        ui.point_at(center);
        ui.simulate([iced_core::Event::Mouse(iced::mouse::Event::ButtonPressed(
            iced::mouse::Button::Right,
        ))]);
        ui
    };
    let mut ui = open(RowFlyout::RefType);
    ui.click(crate::t!("Overlay").as_ref())
        .expect("Overlay row is clickable");
    assert!(published_ops(ui).contains(&(
        XrefRowId::of(0, ""),
        XrefPaletteOp::SetRefType(RefType::Overlay)
    )));
    let mut ui = open(RowFlyout::Bind);
    ui.click(crate::t!("Insert").as_ref())
        .expect("Insert row is clickable");
    assert!(published_ops(ui).contains(&(XrefRowId::of(0, ""), XrefPaletteOp::BindAs(true))));
}

#[test]
fn context_menu_flyout_click_delivers_pathtype_op() {
    let make_absolute = crate::t!("Make Absolute").into_owned();
    let mut ui = open_row_menu(RowFlyout::ChangePath);
    ui.click(make_absolute.as_str())
        .expect("flyout row is clickable inside the overlay");
    assert!(
        published_ops(ui).contains(&(
            XrefRowId::of(0, ""),
            XrefPaletteOp::Pathtype(Pathtype::Full)
        )),
        "clicking Make Absolute must publish the Full-pathtype op"
    );
}

#[test]
fn context_menu_overlay_subtree_state_is_reset_every_view() {
    // Root-cause pin. `iced_aw::ContextMenu` keeps its overlay `Element`
    // in the WIDGET STRUCT (`overlay_instance`), which is rebuilt on every
    // `view()` — not in persistent widget `Tree` state. So `diff` takes
    // the `None` arm below on every app update cycle and wipes the whole
    // overlay subtree state:
    //
    //   match self.overlay_instance.as_mut() {
    //       Some(overlay) => tree.children[1].diff(overlay),
    //       None => tree.children[1] = Tree::empty(),   // <-- always hit
    //   }
    //
    // Consequence: a `button` inside the menu sets `is_pressed` on press
    // and only publishes on RELEASE — but any message in between (ticks,
    // hover, clock) rebuilds the view, wipes `is_pressed`, and the
    // release publishes nothing ("buttons do nothing"). Menu rows must
    // therefore publish on PRESS via a single `mouse_area` (see
    // `menu_row`), which needs no transient state. If this test ever
    // fails, iced_aw learned to persist overlay state and rows may use
    // buttons again.
    use iced_core::Widget;

    let mut menu = iced_aw::ContextMenu::new(text("anchor"), || {
        row_menu_for(
            XrefRowId::of(0, ""),
            RowFlyout::None,
            false,
            Pathtype::Relative,
            None,
            RefKind::Image,
        )
    });
    let mut tree = iced_core::widget::Tree::new(
        &menu as &dyn Widget<Message, iced::Theme, iced::Renderer>,
    );
    menu.diff(&mut tree);
    assert_eq!(tree.children.len(), 2);
    assert!(
        tree.children[1].children.is_empty(),
        "fresh ContextMenu widget must start with an empty overlay subtree"
    );
}
