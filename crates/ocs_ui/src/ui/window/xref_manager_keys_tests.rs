//! Up and Down in the reference tree: the rows in the order shown, an
//! expanded reference's children under it, the drawing's own row passed
//! over.

use super::*;
use crate::ui::messages::ArrowKey;

fn entry(key: u64, name: &str) -> ReferenceEntry {
    let mut e = ReferenceEntry::new(key, name, RefKind::DwgXref);
    e.saved_path = format!("{name}.dwg");
    e
}

/// `A` with the nested child `A1`, then `B`, in the tree.
fn tree(expanded: bool) -> XrefManagerPanel {
    XrefManagerPanel {
        entries: vec![entry(1, "A"), entry(2, "B"), entry(3, "A1")],
        nested: HashSet::from([2]),
        children: HashMap::from([(1, vec![2])]),
        expanded: if expanded {
            HashSet::from([1])
        } else {
            HashSet::new()
        },
        tree: true,
        ..XrefManagerPanel::default()
    }
}

fn anchor(panel: &XrefManagerPanel) -> Option<&str> {
    panel.anchor.map(|index| panel.entries[index].name.as_str())
}

#[test]
fn down_goes_into_an_expanded_reference_and_stops_at_the_last_row() {
    let mut panel = tree(true);
    assert_eq!(
        panel.arrow(ArrowKey::Down),
        Some((1, 4)),
        "nothing picked: the first"
    );
    assert_eq!(anchor(&panel), Some("A"));
    panel.arrow(ArrowKey::Down);
    assert_eq!(anchor(&panel), Some("A1"), "the child under its parent");
    panel.arrow(ArrowKey::Down);
    assert_eq!(anchor(&panel), Some("B"));
    assert_eq!(panel.arrow(ArrowKey::Down), None, "the last row");
    assert_eq!(anchor(&panel), Some("B"));
    assert_eq!(panel.selected.len(), 1);
}

#[test]
fn up_passes_over_a_collapsed_child_and_the_drawings_row() {
    let mut panel = tree(false);
    panel.click_select(&XrefRowId::of(2, "B.dwg"), SelectExtend::Single);
    panel.arrow(ArrowKey::Up);
    assert_eq!(
        anchor(&panel),
        Some("A"),
        "the collapsed child is not shown"
    );
    assert_eq!(
        panel.arrow(ArrowKey::Up),
        None,
        "the drawing's own row is not picked"
    );
    assert_eq!(anchor(&panel), Some("A"));
    assert_eq!(panel.arrow(ArrowKey::Left), None);
}
