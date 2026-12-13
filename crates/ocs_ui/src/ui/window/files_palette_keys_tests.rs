//! Up and Down in the Files palette's list: the entries the filter shows,
//! stopping at the first and the last.

use super::*;

fn entry(name: &str, folder: bool) -> Entry {
    Entry {
        path: PathBuf::from(name),
        name: name.to_string(),
        folder,
    }
}

/// `Sub`, then `A.dwg`, `B.dwg` and `Plan.dwg`.
fn palette() -> FilesPalette {
    FilesPalette {
        entries: vec![
            entry("Sub", true),
            entry("A.dwg", false),
            entry("B.dwg", false),
            entry("Plan.dwg", false),
        ],
        ..FilesPalette::default()
    }
}

fn selected(palette: &FilesPalette) -> Option<&str> {
    palette.selected.as_deref().and_then(|p| p.to_str())
}

#[test]
fn down_and_up_step_one_entry_and_stop_at_the_ends() {
    let mut palette = palette();
    assert_eq!(
        palette.arrow(ArrowKey::Down),
        Some((PathBuf::from("Sub"), 0, 4)),
        "nothing selected: the first"
    );
    assert_eq!(
        palette.arrow(ArrowKey::Down),
        Some((PathBuf::from("A.dwg"), 1, 4))
    );
    palette.selected = Some(PathBuf::from("Plan.dwg"));
    assert_eq!(palette.arrow(ArrowKey::Down), None, "the last entry");
    assert_eq!(selected(&palette), Some("Plan.dwg"));
    assert_eq!(
        palette.arrow(ArrowKey::Up),
        Some((PathBuf::from("B.dwg"), 2, 4))
    );
    palette.selected = Some(PathBuf::from("Sub"));
    assert_eq!(palette.arrow(ArrowKey::Up), None, "the first entry");
    assert_eq!(selected(&palette), Some("Sub"));
}

#[test]
fn the_step_counts_only_the_entries_the_filter_shows() {
    let mut palette = palette();
    palette.filter = "a".into();
    palette.selected = Some(PathBuf::from("A.dwg"));
    assert_eq!(
        palette.arrow(ArrowKey::Down),
        Some((PathBuf::from("Plan.dwg"), 1, 2)),
        "B.dwg and Sub are hidden"
    );
}

#[test]
fn left_and_right_do_not_step() {
    let mut palette = palette();
    palette.selected = Some(PathBuf::from("A.dwg"));
    assert_eq!(palette.arrow(ArrowKey::Left), None);
    assert_eq!(palette.arrow(ArrowKey::Right), None);
    assert_eq!(selected(&palette), Some("A.dwg"));
}

#[test]
fn the_list_reports_its_scroll() {
    let mut palette = palette();
    let view = ListView {
        offset: 12.0,
        height: 40.0,
        content: 80.0,
    };
    assert!(palette.edit(FilesMsg::ListScrolled(view)).is_none());
    assert_eq!(palette.list_view, Some(view));
}
