use super::*;
use document::{entities::Insert, tables::BlockRecord, types::Vector3, EntityType};

fn attach(doc: &mut Document, name: &str, path: &Path) {
    let mut record = BlockRecord::new(name);
    record.handle = doc.allocate_handle();
    record.flags.is_xref = true;
    record.xref_path = path.to_string_lossy().into_owned();
    doc.block_records.add(record).unwrap();
    doc.add_entity(EntityType::Insert(Box::new(Insert::new(name, Vector3::ZERO))))
        .unwrap();
}

fn write_dwg(doc: &Document, path: &Path) {
    std::fs::write(
        path,
        crate::io::save_to_bytes(doc, "dwg", doc.version).unwrap(),
    )
    .unwrap();
}

#[test]
fn shared_child_follows_both_owners_through_three_levels() {
    let dir = tempfile::tempdir().unwrap();
    let leaf = dir.path().join("leaf.dwg");
    let middle = dir.path().join("middle.dwg");
    let outer = dir.path().join("outer.dwg");
    write_dwg(&Document::new(), &leaf);
    let mut mid = Document::new();
    attach(&mut mid, "LEAF", &leaf);
    write_dwg(&mid, &middle);
    let mut parent = Document::new();
    attach(&mut parent, "MID", &middle);
    write_dwg(&parent, &outer);
    let mut host = Document::new();
    attach(&mut host, "WEST", &outer);
    attach(&mut host, "EAST", &outer);
    let mut p = XrefManagerPanel::default();
    let refresh = |p: &mut XrefManagerPanel| {
        p.refresh(
            &host,
            dir.path(),
            &HashSet::new(),
            &HashMap::new(),
            "host",
            "",
        );
    };
    refresh(&mut p);
    assert_eq!(p.entries.len(), 6);
    p.tree = true;
    p.expanded.extend(p.entries.iter().map(|e| e.key));
    let rows = p.display_rows();
    let depths: Vec<_> = rows.iter().map(|row| row.depth).collect();
    assert_eq!(depths, [0, 1, 2, 3, 1, 2, 3]);
    for branch in rows[1..].as_chunks::<3>().0 {
        let root = &p.entries[branch[0].index];
        let mid = &p.entries[branch[1].index];
        let leaf = &p.entries[branch[2].index];
        assert_eq!(mid.parent_key, Some(root.key));
        assert_eq!(leaf.parent_key, Some(mid.key));
    }
    let first = p.entries[rows[1].index].key;
    p.toggle_expand(first);
    let next = p.display_rows();
    assert_eq!(next.len(), 5);
    assert_eq!(next[4].index, rows[6].index);
    let leaf = &p.entries[next[4].index];
    let id = XrefRowId::of(leaf.key, &leaf.saved_path);
    p.click_select(&id, SelectExtend::Single);
    refresh(&mut p);
    assert_eq!(p.anchor, p.row_index(&id));
    assert!(p.selection_has_nested());
    assert!(p.actionable_selection().is_empty());
}

fn image(key: u64, parent: u64) -> ReferenceEntry {
    let mut row = ReferenceEntry::new(key, "tile.tif", RefKind::Image);
    row.saved_path = "tile.tif".into();
    row.parent_key = Some(parent);
    row
}

#[test]
fn identical_images_remain_selectable_in_their_own_branch_after_reordering() {
    use crate::ui::messages::ArrowKey;
    let doc = Document::new();
    let mut panel = XrefManagerPanel::default();
    let west = ReferenceEntry::new(1, "West", RefKind::DwgXref);
    let east = ReferenceEntry::new(2, "East", RefKind::DwgXref);
    let rows = vec![west.clone(), east.clone(), image(3, 1), image(4, 2)];
    panel.refresh_entries(&doc, rows, "Site", "");
    panel.tree = true;
    panel.expanded.extend([1, 2]);
    for key in [1, 3, 2, 4] {
        assert!(panel.arrow(ArrowKey::Down).is_some());
        assert_eq!(panel.entries[panel.anchor.unwrap()].key, key);
    }
    let rows = vec![image(4, 2), image(3, 1), east, west];
    panel.refresh_entries(&doc, rows, "Site", "");
    assert_eq!(panel.anchor, Some(0));
    assert_eq!(panel.selected, HashSet::from([0]));
    assert_eq!(panel.children[&2], [0]);
    assert_eq!(panel.children[&1], [1]);
    panel.toggle_tree();
    panel.sort = Some((0, true));
    let order: Vec<_> = panel.display_rows().into_iter().map(|r| r.index).collect();
    assert_eq!(order, [HOST_ROW, 2, 0, 1, 3]);
    assert_eq!(panel.arrow(ArrowKey::Down), Some((3, 5)));
    assert_eq!(panel.anchor, Some(1));
}

#[test]
fn row_without_its_parent_is_visible_but_cannot_be_detached() {
    let mut panel = XrefManagerPanel::default();
    panel.refresh_entries(&Document::new(), vec![image(4, 2)], "Site", "");
    panel.tree = true;
    let rows = panel.display_rows();
    assert_eq!(rows.len(), 2);
    assert!(rows[1].is_nested);
    panel.toggle_select(0);
    assert!(panel.actionable_selection().is_empty());
}

#[test]
fn a_click_targets_the_visible_occurrence_in_tree_and_list() {
    let _guard = crate::ui::headless_ui_lock();
    let doc = Document::new();
    let mut panel = XrefManagerPanel::default();
    let west = ReferenceEntry::new(1, "West", RefKind::DwgXref);
    let east = ReferenceEntry::new(2, "East", RefKind::DwgXref);
    panel.refresh_entries(&doc, vec![west, east, image(3, 1), image(4, 2)], "Site", "");
    panel.expanded.insert(2);
    for tree in [true, false] {
        panel.tree = tree;
        let element = panel.view(1100., crate::ui::dock::Chrome::default(), 0, &doc);
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), (1200., 950.), element);
        let label = if tree {
            "tile.tif".to_string()
        } else {
            format!("tile.tif{}", crate::t!(" (nested)"))
        };
        ui.click(label.as_str()).expect("visible reference");
        let picked = ui.into_messages().into_iter().find_map(|msg| match msg {
            Message::Xref(XrefMsg::ManagerSelect(id)) => Some(id.key),
            _ => None,
        });
        assert_eq!(picked, Some(if tree { 4 } else { 3 }));
    }
}
