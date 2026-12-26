use super::*;

fn settings(size: (f64, f64), paper: (f64, f64), factor: f64) -> Settings {
    Settings {
        centre: DVec2::new(500_000.0, 6_900_000.0),
        size: size.into(),
        twist: 0.0,
        paper: paper.into(),
        margin: 10.0,
        overlap: 20.0,
        scale: String::new(),
        factor,
    }
}

#[test]
fn an_area_that_just_fits_takes_one_sheet_and_a_little_more_takes_two() {
    // The view is 400 x 277 mm.
    let one = settings((400.0, 277.0), (420.0, 297.0), 1.0)
        .grid()
        .unwrap();
    assert_eq!((one.columns, one.rows), (1, 1));
    assert_eq!(one.centres, [DVec2::new(500_000.0, 6_900_000.0)]);
    let wider = settings((400.1, 277.0), (420.0, 297.0), 1.0)
        .grid()
        .unwrap();
    assert_eq!((wider.columns, wider.rows), (2, 1));
    // Two views less their overlap: 400 + 380.
    let two = settings((780.0, 277.0), (420.0, 297.0), 1.0)
        .grid()
        .unwrap();
    assert_eq!((two.columns, two.rows), (2, 1));
    let three = settings((780.1, 277.0), (420.0, 297.0), 1.0)
        .grid()
        .unwrap();
    assert_eq!((three.columns, three.rows), (3, 1));
}

/// Any paper, scale and turn: the sheets cover the area to its corners, and
/// neighbours share exactly the overlap.
#[test]
fn the_sheets_cover_the_area_at_any_paper_scale_and_turn() {
    for paper in [
        (420.0, 297.0),
        (297.0, 420.0),
        (914.4, 609.6),
        (333.0, 1500.0),
    ] {
        for factor in [1.0, 1000.0 / 75.0, 25.4 / 48.0, 0.0371] {
            for twist in [0.0, 0.5, -2.0] {
                let mut s = settings((3000.0 / factor, 1700.0 / factor), paper, factor);
                s.twist = twist;
                let grid = s.grid().unwrap();
                assert_eq!(grid.centres.len(), grid.columns * grid.rows);
                let screen = DVec2::from_angle(twist);
                let on_screen = |p: DVec2| screen.rotate(p - s.centre);
                let half = grid.view / factor / 2.0;
                let first = on_screen(grid.centres[0]);
                let last = on_screen(*grid.centres.last().unwrap());
                let near = 1e-5 / factor;
                assert!(first.x - half.x <= -s.size.x / 2.0 + near);
                assert!(first.y + half.y >= s.size.y / 2.0 - near);
                assert!(last.x + half.x >= s.size.x / 2.0 - near);
                assert!(last.y - half.y <= -s.size.y / 2.0 + near);
                if grid.columns > 1 {
                    let step = on_screen(grid.centres[1]) - first;
                    assert!((step.x * factor - (grid.view.x - 20.0)).abs() < 1e-4);
                    assert!(
                        (step.y * factor).abs() < 1e-4,
                        "the first row, from the left"
                    );
                }
            }
        }
    }
}

#[test]
fn a_paper_with_no_room_and_a_mistyped_scale_are_refused() {
    let small = settings((10.0, 10.0), (30.0, 297.0), 1.0);
    assert_eq!(small.grid(), Err(GridError::NoRoom));
    let mut nan = settings((10.0, 10.0), (420.0, 297.0), 1.0);
    nan.margin = f64::NAN;
    assert_eq!(nan.grid(), Err(GridError::NoRoom));
    let many = settings((1e9, 1e9), (420.0, 297.0), 1000.0);
    assert!(matches!(many.grid(), Err(GridError::TooMany(count)) if count > 1e12));
}

fn command(inches: bool) -> PlanSheetsCommand {
    PlanSheetsCommand::new(Drawing {
        pages: vec![("Layout1".into(), DVec2::new(420.0, 297.0))],
        sheet_unit: 1.0,
        inches,
        ..Drawing::default()
    })
}

#[test]
fn a_paper_is_read_from_its_size_its_name_or_a_layout() {
    let mut metric = command(false);
    assert_eq!(
        metric.read_paper("333,1500"),
        Some(DVec2::new(333.0, 1500.0))
    );
    let inches = metric.read_paper("24in,36in").unwrap();
    assert!(inches.abs_diff_eq(DVec2::new(609.6, 914.4), 1e-9));
    assert_eq!(metric.read_paper("594x420"), Some(DVec2::new(594.0, 420.0)));
    assert_eq!(metric.read_paper("a1"), Some(DVec2::new(841.0, 594.0)));
    assert_eq!(metric.read_paper("layout1"), Some(DVec2::new(420.0, 297.0)));
    assert_eq!(metric.read_paper("0,100"), None);
    assert_eq!(metric.read_paper("nothing"), None);
    metric.step = Step::Paper;
    let _ = metric.on_text_input("T");
    assert_eq!(metric.settings.paper, DVec2::new(297.0, 420.0));
    assert_eq!(
        metric.read_paper("A1"),
        Some(DVec2::new(594.0, 841.0)),
        "turned too"
    );
    let inches = command(true).read_paper("36,24").unwrap();
    assert!(inches.abs_diff_eq(DVec2::new(914.4, 609.6), 1e-9));
}

/// The box is drawn square to the screen, so in a turned view its sides are
/// not the differences of the two corners.
#[test]
fn the_area_is_measured_square_to_a_turned_view() {
    let mut turned = command(false);
    let twist = std::f64::consts::FRAC_PI_6;
    turned.settings.twist = twist;
    let corner = DVec3::new(1000.0, 2000.0, 0.0);
    // 300 across and 100 up on the screen.
    let span = DVec2::from_angle(-twist).rotate(DVec2::new(300.0, 100.0));
    let _ = turned.on_point(corner);
    let _ = turned.on_point(corner + span.extend(0.0));
    let s = &turned.settings;
    assert!(s.size.abs_diff_eq(DVec2::new(300.0, 100.0), 1e-9));
    assert!(s.centre.abs_diff_eq(corner.truncate() + span / 2.0, 1e-9));
    // Picked from the other corners it is the same area.
    turned.first = corner + span.extend(0.0);
    assert!(turned.take_area(corner));
    let s = &turned.settings;
    assert!(s.size.abs_diff_eq(DVec2::new(300.0, 100.0), 1e-9));
}

#[test]
fn the_most_sheets_are_made_and_one_row_more_is_refused() {
    // Views of 400 x 277 mm that step 380 and 257 mm: 25 across.
    let area = |rows: f64| (400.0 + 24.0 * 380.0, 277.0 + (rows - 1.0) * 257.0);
    let most = settings(area(20.0), (420.0, 297.0), 1.0).grid().unwrap();
    assert_eq!((most.columns, most.rows), (25, 20));
    assert_eq!(most.centres.len(), MOST_SHEETS);
    let more = settings(area(21.0), (420.0, 297.0), 1.0).grid();
    assert_eq!(more, Err(GridError::TooMany(525.0)));
}

#[test]
fn layout_names_sort_in_the_order_of_the_sheets() {
    assert_eq!(layout_name("Plan", 3, 9), "Plan 03");
    assert_eq!(layout_name("Plan", 3, 120), "Plan 003");
}

/// Both sheets of a pair mark the same line of the plan, at any paper, scale
/// and turn, and each names the other.
#[test]
fn two_neighbours_mark_the_same_line_of_the_plan() {
    for (paper, factor, twist, overlap) in [
        ((420.0, 297.0), 1.0, 0.0, 20.0),
        ((297.0, 420.0), 1000.0 / 73.5, 0.5, 7.0),
        ((914.4, 609.6), 25.4 / 48.0, -2.0, 0.0),
    ] {
        let mut s = settings((2200.0 / factor, 1500.0 / factor), paper, factor);
        (s.twist, s.overlap) = (twist, overlap);
        let grid = s.grid().unwrap();
        assert!(grid.columns >= 3 && grid.rows >= 3);
        let world = |sheet: usize, p: DVec2| {
            grid.centres[sheet] + DVec2::from_angle(-twist).rotate((p - s.paper / 2.0) / factor)
        };
        let mut pairs = 0;
        for sheet in 0..grid.centres.len() {
            for line in s.match_lines(&grid, sheet) {
                let other = s.match_lines(&grid, line.other);
                let back = other.iter().find(|back| back.other == sheet).unwrap();
                assert_eq!(line.upright, back.upright);
                for end in 0..2 {
                    let gap = world(sheet, line.ends[end]) - world(line.other, back.ends[end]);
                    assert!(gap.length() < 1e-5 / factor, "{sheet} {gap}");
                }
                pairs += 1;
            }
        }
        let (columns, rows) = (grid.columns, grid.rows);
        assert_eq!(pairs, 2 * ((columns - 1) * rows + columns * (rows - 1)));
    }
}

#[test]
fn match_lines_stop_at_each_other_and_at_the_edge_of_the_view() {
    // The view is 400 x 277 mm from 10,10, and the lines are 10 mm inside it.
    let s = settings((700.0, 500.0), (420.0, 297.0), 1.0);
    let grid = s.grid().unwrap();
    assert_eq!((grid.columns, grid.rows), (2, 2));
    let lines = s.match_lines(&grid, 0);
    assert_eq!(lines.len(), 2, "the first sheet goes on right and down");
    let (right, down) = (lines[0], lines[1]);
    assert_eq!((right.other, right.upright), (1, true));
    assert_eq!(
        right.ends,
        [DVec2::new(400.0, 20.0), DVec2::new(400.0, 287.0)]
    );
    assert_eq!(right.label, DVec2::new(403.0, 153.5), "outside the line");
    assert_eq!((down.other, down.upright), (2, false));
    assert_eq!(down.ends, [DVec2::new(10.0, 20.0), DVec2::new(400.0, 20.0)]);
    assert_eq!(down.label, DVec2::new(205.0, 17.0), "outside the line");
}

#[test]
fn a_label_goes_inside_the_line_when_the_paper_ends_too_soon() {
    // A label takes 6 mm. The line is half the overlap and the margin from
    // the edge of the paper.
    for (margin, overlap, outside) in [(6.0, 0.0, true), (5.0, 1.9, false), (0.0, 12.0, true)] {
        let mut s = settings((700.0, 100.0), (420.0, 297.0), 1.0);
        (s.margin, s.overlap) = (margin, overlap);
        let line = s.match_lines(&s.grid().unwrap(), 0)[0];
        assert_eq!(line.label.x > line.ends[0].x, outside, "{margin} {overlap}");
        assert!(line.label.x + 3.0 <= 420.0, "{margin} {overlap}");
    }
}

#[test]
fn one_sheet_has_no_match_line() {
    let s = settings((100.0, 100.0), (420.0, 297.0), 1.0);
    assert!(s.match_lines(&s.grid().unwrap(), 0).is_empty());
}
