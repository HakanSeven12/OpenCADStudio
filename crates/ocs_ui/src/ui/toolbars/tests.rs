use iced::{Point, Rectangle, Size};

use super::layout::*;
use crate::ui::cui::{main_cui, ToolbarPos, Workspace, WorkspaceToolbar};

fn len(alias: &str, _side: Side) -> f32 {
    match alias {
        "long" => 700.0,
        _ => 200.0,
    }
}

fn docked(side: Side, row: u16, offset: f32) -> Placement {
    Placement::Docked { side, row, offset }
}

fn starts(rows: &[Vec<Slot>]) -> Vec<Vec<(String, f32)>> {
    rows.iter()
        .map(|row| row.iter().map(|s| (s.alias.clone(), s.start)).collect())
        .collect()
}

#[test]
fn rows_pack_in_offset_order_without_overlap() {
    let mut layout = ToolbarLayout::default();
    layout.show("b", docked(Side::Top, 0, 1.0));
    layout.show("a", docked(Side::Top, 0, 0.0));
    layout.show("c", docked(Side::Top, 0, 600.0));
    let rows = layout.rows(Side::Top, 1000.0, &len);
    assert_eq!(
        starts(&rows),
        [[("a".into(), 0.0), ("b".into(), 202.0), ("c".into(), 600.0)]]
    );
}

#[test]
fn a_floating_toolbar_stays_on_screen() {
    let window = Rectangle::new(Point::ORIGIN, Size::new(800.0, 600.0));
    let size = Size::new(200.0, 30.0);
    assert_eq!(
        clamp_floating(Point::new(900.0, -50.0), size, window),
        Point::new(600.0, 0.0)
    );
    assert_eq!(
        clamp_floating(Point::new(50.0, 60.0), size, window),
        Point::new(50.0, 60.0)
    );
    // Wider than the window: some of it stays.
    let wide = Size::new(1000.0, 30.0);
    let at = clamp_floating(Point::new(700.0, 10.0), wide, window);
    assert!(at.x <= 800.0 - 800.0_f32.min(1000.0), "{at:?}");
}

#[test]
fn a_workspace_seeds_its_layout() {
    let workspace = Workspace {
        toolbars: vec![
            WorkspaceToolbar {
                alias: "TB_Draw".into(),
                pos: ToolbarPos::Left,
                row: 3,
                offset: 0.0,
                ..WorkspaceToolbar::default()
            },
            WorkspaceToolbar {
                alias: "TB_Zoom".into(),
                pos: ToolbarPos::Floating,
                x: 40.0,
                y: 50.0,
                cols: 3,
                ..WorkspaceToolbar::default()
            },
        ],
        ..Workspace::default()
    };
    let layout = ToolbarLayout::seed(&workspace);
    assert_eq!(
        layout.placement("TB_DRAW"),
        Some(docked(Side::Left, 0, 0.0))
    );
    assert_eq!(
        layout.placement("TB_Zoom"),
        Some(Placement::Floating {
            x: 40.0,
            y: 50.0,
            cols: 3
        })
    );
    assert_eq!(ToolbarLayout::seed(&Workspace { toolbars: layout.to_workspace(), ..Workspace::default() }), layout);
    let classic = ToolbarLayout::seed(main_cui().workspace("classic").expect("classic"));
    assert_eq!(classic.shown.len(), 8);
}

#[test]
fn a_layout_round_trips_through_json() {
    let mut layout = ToolbarLayout::default();
    layout.show("a", docked(Side::Bottom, 0, 12.0));
    layout.show(
        "b",
        Placement::Floating {
            x: 1.0,
            y: 2.0,
            cols: 4,
        },
    );
    let json = serde_json::to_string(&layout).unwrap();
    assert_eq!(
        serde_json::from_str::<ToolbarLayout>(&json).unwrap(),
        layout
    );
}

mod right_click_menu {
    use super::super::locked;
    use crate::ui::cui::CuiFile;

    #[test]
    fn lockui_bits_lock_docked_and_floating_toolbars() {
        assert!(locked(1, true, false));
        assert!(!locked(1, false, false));
        assert!(locked(4, false, false));
        assert!(locked(5, true, false) && locked(5, false, false));
        // Ctrl overrides, a negative value suspends.
        assert!(!locked(5, true, true));
        assert!(!locked(-5, true, false));
        assert!(!locked(2, true, false));
        let _ = CuiFile::default();
    }
}
