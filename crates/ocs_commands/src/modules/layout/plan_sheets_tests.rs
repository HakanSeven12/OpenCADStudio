use super::*;

fn settings(size: (f64, f64), paper: (f64, f64), factor: f64) -> Settings {
    Settings {
        centre: DVec2::new(500_000.0, 6_900_000.0),
        size: size.into(),
        twist: 0.0,
        paper: paper.into(),
        margins: Margins::all(10.0),
        overlap: 20.0,
        scale: String::new(),
        factor,
        view_template: None,
        title_block: None,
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
    nan.margins.top = f64::NAN;
    assert_eq!(nan.grid(), Err(GridError::NoRoom));
    let many = settings((1e9, 1e9), (420.0, 297.0), 1000.0);
    assert!(matches!(many.grid(), Err(GridError::TooMany(count)) if count > 1e12));
}

const MM: PaperUnits = PaperUnits::Millimeters;
const INCH: PaperUnits = PaperUnits::Inches;
const ANSI_D: &str = "ANSI D (22.00 x 34.00 Inches)";

/// A drawing in inches or in millimetres, with one page in millimetres.
fn command(inches: bool) -> PlanSheetsCommand {
    PlanSheetsCommand::new(Drawing {
        pages: vec![("Layout1".into(), Paper::new(DVec2::new(420.0, 297.0), MM))],
        sheet_unit: 1.0,
        inches,
        ..Drawing::default()
    })
}

#[test]
fn a_paper_is_read_from_its_size_its_name_or_a_layout() {
    let mut metric = command(false);
    let read = |command: &PlanSheetsCommand, text: &str| {
        command
            .read_paper(text)
            .map(|paper| (paper.size, paper.units))
    };
    let mm = |w, h| Some((DVec2::new(w, h), MM));
    assert_eq!(read(&metric, "333,1500"), mm(333.0, 1500.0));
    assert_eq!(read(&metric, "594x420"), mm(594.0, 420.0));
    assert_eq!(read(&metric, "a1"), mm(841.0, 594.0));
    assert_eq!(read(&metric, "layout1"), mm(420.0, 297.0));
    for (text, w, h) in [
        ("24in,36in", 609.6, 914.4),
        ("36,24in", 36.0, 609.6),
        (ANSI_D, 863.6, 558.8),
    ] {
        let (size, units) = read(&metric, text).unwrap();
        assert!(size.abs_diff_eq(DVec2::new(w, h), 1e-9), "{text}: {size}");
        assert_eq!(units, INCH, "{text}");
    }
    assert_eq!(read(&metric, "0,100"), None);
    assert_eq!(read(&metric, "nothing"), None);
    metric.step = Step::Paper;
    let _ = metric.on_text_input("T");
    assert_eq!(metric.settings.paper, DVec2::new(297.0, 420.0));
    assert_eq!(read(&metric, "A1"), mm(594.0, 841.0), "turned too");
    // Plain numbers go on in the unit of the paper before.
    let _ = metric.on_text_input(ANSI_D);
    let (size, units) = read(&metric, "36,24").unwrap();
    assert!(size.abs_diff_eq(DVec2::new(914.4, 609.6), 1e-9));
    assert_eq!(units, INCH);
    assert_eq!(read(&metric, "300mm,200mm"), mm(300.0, 200.0));
}

/// The unit is that of the paper size: the drawing only says which paper a
/// set starts with when it has no page yet.
#[test]
fn the_paper_decides_the_unit_of_the_margins() {
    for inches in [false, true] {
        let mut command = command(inches);
        assert_eq!(command.units, MM, "a page of A3");
        assert_eq!(command.settings.margins, Margins::all(10.0));
        let answer = |command: &mut PlanSheetsCommand, text: &str| {
            assert!(
                matches!(command.on_text_input(text), Some(CmdResult::NeedPoint)),
                "{text}"
            );
        };
        command.step = Step::Paper;
        assert!(command.prompt().contains("<420,297 mm>"));
        answer(&mut command, ANSI_D);
        command.step = Step::Paper;
        assert!(command.prompt().contains("<34,22 in>"));
        command.step = Step::Scale;
        answer(&mut command, "1:1");
        assert!(
            command.prompt().contains("<0.5 in>"),
            "{}",
            command.prompt()
        );
        answer(&mut command, "1,0.5,0.25,2.5");
        let margins = [25.4, 12.7, 6.35, 63.5];
        assert_eq!(command.settings.margins.sides(), margins);
        assert!(
            command.prompt().contains("<0.5 in>"),
            "{}",
            command.prompt()
        );
        // Back on a paper in millimetres, what was typed is as long as before
        // and the usual half inch is 10 mm.
        command.step = Step::Paper;
        answer(&mut command, "A1");
        assert_eq!(command.settings.margins.sides(), [25.4, 10.0, 6.35, 63.5]);
        assert_eq!(command.settings.overlap, 10.0);
    }
    for (inches, paper, units) in [(false, (297.0, 210.0), MM), (true, (279.4, 215.9), INCH)] {
        let drawing = Drawing {
            inches,
            ..Drawing::default()
        };
        let settings = drawing.new_settings();
        assert!(settings.paper.abs_diff_eq(paper.into(), 1e-9), "{paper:?}");
        assert_eq!(drawing.units_of(&settings), units);
        assert_eq!(settings.margins, Margins::all(usual_gap(units)));
        assert_eq!(settings.overlap, usual_gap(units));
    }
}

/// A scale is about the unit of the drawing, whatever the paper: at 1:48 a
/// drawn inch is 1/48 inch on a sheet of A3 too.
#[test]
fn a_scale_is_read_in_the_unit_of_the_drawing() {
    for (inches, unit) in [(false, 1.0), (true, 25.4)] {
        let command = command(inches);
        assert_eq!(command.units, MM);
        let (name, factor) = command.drawing.read_scale("1:48").unwrap();
        assert_eq!(name, "1:48");
        assert!((factor - unit / 48.0).abs() < 1e-12, "{factor}");
        assert_eq!(command.drawing.read_scale("nothing"), None);
    }
}

/// A set keeps its margins on a new paper: they are its own, not the usual
/// ones of a new set.
#[test]
fn a_set_that_is_changed_keeps_its_margins_on_a_paper_in_inches() {
    let mut set = settings((700.0, 400.0), (420.0, 297.0), 1.0);
    set.overlap = 10.0;
    let mut command = PlanSheetsCommand::new(Drawing {
        sets: vec![("Plan".into(), set)],
        inches: true,
        ..Drawing::default()
    });
    assert_eq!(command.units, INCH);
    let _ = command.choose_set("Plan");
    assert_eq!(command.units, MM);
    let _ = command.on_text_input(ANSI_D);
    assert_eq!(command.units, INCH);
    assert_eq!(command.settings.margins, Margins::all(10.0));
    assert_eq!(command.settings.overlap, 10.0);
}

#[test]
fn a_page_of_no_catalogue_has_the_unit_of_its_page_setup() {
    let odd = DVec2::new(500.0, 300.0);
    let drawing = Drawing {
        pages: vec![
            ("A".into(), Paper::new(DVec2::new(420.0, 297.0), INCH)),
            ("B".into(), Paper::new(odd, INCH)),
        ],
        ..Drawing::default()
    };
    assert_eq!(
        drawing.pages[0].1.units, MM,
        "A3, whatever its page setup says"
    );
    let mut set = settings((700.0, 400.0), odd.into(), 1.0);
    assert_eq!(drawing.units_of(&set), INCH);
    set.paper = DVec2::new(501.0, 300.0);
    assert_eq!(drawing.units_of(&set), MM, "that of the drawing");
}

/// The size alone tells the unit: no paper in inches is as large as one in
/// millimetres.
#[test]
fn every_paper_of_the_list_is_found_in_its_own_unit() {
    for paper in paper_catalog::catalog() {
        let (w, h) = paper.portrait_mm();
        let other = if paper.units == MM { INCH } else { MM };
        let units = Paper::new(DVec2::new(h, w), other).units;
        assert_eq!(units, paper.units, "{}", paper.display());
    }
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
        (s.margins.right, s.overlap) = (margin, overlap);
        let line = s.match_lines(&s.grid().unwrap(), 0)[0];
        assert_eq!(line.label.x > line.ends[0].x, outside, "{margin} {overlap}");
        assert!(line.label.x + 3.0 <= 420.0, "{margin} {overlap}");
    }
}

/// Room for a title block along one edge: the viewport, the match lines, the
/// labels and the key plan are all in what the margins leave.
#[test]
fn each_side_has_its_own_margin() {
    let mut s = settings((700.0, 400.0), (420.0, 297.0), 1.0);
    s.margins = Margins {
        left: 20.0,
        right: 5.0,
        top: 7.0,
        bottom: 60.0,
    };
    let grid = s.grid().unwrap();
    assert_eq!(grid.view, DVec2::new(395.0, 230.0));
    assert_eq!((grid.columns, grid.rows), (2, 2));
    // Left 20 to 415, bottom 60 to 290.
    assert_eq!(s.margins.middle(s.paper), DVec2::new(217.5, 175.0));
    let first = s.match_lines(&grid, 0);
    let [right, down] = first[..] else {
        panic!("{first:?}")
    };
    assert_eq!(
        right.ends,
        [DVec2::new(405.0, 70.0), DVec2::new(405.0, 290.0)]
    );
    assert_eq!(right.label, DVec2::new(408.0, 180.0));
    assert_eq!(down.ends, [DVec2::new(20.0, 70.0), DVec2::new(405.0, 70.0)]);
    assert_eq!(down.label, DVec2::new(212.5, 67.0));
    let last = s.match_lines(&grid, 3);
    let [left, up] = last[..] else {
        panic!("{last:?}")
    };
    assert_eq!(left.ends[0], DVec2::new(30.0, 60.0));
    assert_eq!(up.ends[0], DVec2::new(30.0, 280.0));
    let key = s.key_plan(&grid, &names(4)).unwrap();
    assert_eq!(key.corner, DVec2::new(402.0, 277.0));
}

/// Only the side of the line decides where its label goes.
#[test]
fn a_label_is_inside_at_a_narrow_margin_only() {
    let mut s = settings((1000.0, 700.0), (420.0, 297.0), 1.0);
    s.overlap = 0.0;
    for narrow in 0..4 {
        let mut sides = [20.0; 4];
        sides[narrow] = 2.0;
        s.margins = Margins::from(sides);
        let grid = s.grid().unwrap();
        assert_eq!((grid.columns, grid.rows), (3, 3));
        let middle = s.margins.middle(s.paper);
        // The middle sheet has all four, as left, right, bottom and top.
        for (line, side) in s.match_lines(&grid, 4).iter().zip([0, 1, 3, 2]) {
            let from_middle = |p: DVec2| {
                if line.upright {
                    p.x - middle.x
                } else {
                    p.y - middle.y
                }
            };
            let outside = from_middle(line.label).abs() > from_middle(line.ends[0]).abs();
            assert_eq!(outside, side != narrow, "{narrow} {line:?}");
        }
    }
}

#[test]
fn a_margin_is_typed_for_all_sides_or_for_each() {
    let sides = |text: &str| read_margins(MM, text).map(Margins::sides);
    assert_eq!(sides("15"), Some([15.0; 4]));
    assert_eq!(sides("1in"), Some([25.4; 4]));
    assert_eq!(sides("20, 10,5,2.5in"), Some([20.0, 10.0, 5.0, 63.5]));
    // One comma is a decimal comma, as in every typed distance.
    assert_eq!(sides("10,5"), Some([10.5; 4]));
    for wrong in [
        "",
        "10,20,30",
        "10,20,30,40,50",
        "10,,10,10",
        "10,10,10,-1",
        "a",
    ] {
        assert_eq!(sides(wrong), None, "{wrong}");
    }
    for units in [MM, INCH] {
        assert!(!shown_margins(units, Margins::all(12.7)).contains(','));
        let margins = Margins::from([12.7, 25.4, 6.35, 63.5]);
        let shown = shown_margins(units, margins);
        // Without the unit at its end it can be typed back.
        let typed = shown.rsplit_once(' ').unwrap().0;
        assert_eq!(read_margins(units, typed), Some(margins), "{shown}");
    }
}

#[test]
fn the_prompt_offers_one_margin_or_the_four_of_the_set() {
    let mut command = command(false);
    command.step = Step::Margin;
    let prompt = command.prompt();
    assert!(prompt.contains("left,right,top,bottom <10 mm>"), "{prompt}");
    let _ = command.on_text_input("20,10,5,60");
    command.step = Step::Margin;
    let prompt = command.prompt();
    assert!(prompt.contains("<20,10,5,60 mm>"), "{prompt}");
}

#[test]
fn one_sheet_has_no_match_line() {
    let s = settings((100.0, 100.0), (420.0, 297.0), 1.0);
    assert!(s.match_lines(&s.grid().unwrap(), 0).is_empty());
}

fn names(count: usize) -> Vec<String> {
    (1..=count).map(|n| layout_name("Plan", n, count)).collect()
}

/// The cells are what the match lines leave of each sheet, at one scale: put
/// back on the plan, their corners are the ends of the match lines.
#[test]
fn the_key_plan_is_the_grid_at_a_small_scale() {
    for (paper, factor, twist, overlap) in [
        ((420.0, 297.0), 1.0, 0.0, 20.0),
        ((297.0, 420.0), 1000.0 / 73.5, 0.5, 7.0),
        ((914.4, 609.6), 25.4 / 48.0, -2.0, 0.0),
    ] {
        let mut s = settings((2200.0 / factor, 1500.0 / factor), paper, factor);
        (s.twist, s.overlap) = (twist, overlap);
        let grid = s.grid().unwrap();
        let key = s.key_plan(&grid, &names(grid.centres.len())).unwrap();
        assert_eq!(key.cells.len(), grid.centres.len());
        let low = key.cells[(grid.rows - 1) * grid.columns][0];
        assert!(key.cells[grid.columns - 1][1].length() < 1e-9);
        // Sheets of the key plan to the paper of a sheet.
        let across = (grid.columns - 1) as f64 * (grid.view.x - overlap) + grid.view.x;
        let size = -low.x / across;
        let on_plan = |p: DVec2| {
            let middle = low / 2.0;
            s.centre + DVec2::from_angle(-twist).rotate((p - middle) / size / factor)
        };
        for (index, [min, max]) in key.cells.iter().enumerate() {
            for line in s.match_lines(&grid, index) {
                for end in line.ends {
                    let end = grid.centres[index]
                        + DVec2::from_angle(-twist).rotate((end - s.paper / 2.0) / factor);
                    let corners = [
                        *min,
                        *max,
                        DVec2::new(min.x, max.y),
                        DVec2::new(max.x, min.y),
                    ];
                    assert!(
                        corners
                            .iter()
                            .any(|c| on_plan(*c).distance(end) < 1e-4 / factor),
                        "{index} {end}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_key_plan_is_in_the_corner_and_leaves_the_plan_its_room() {
    for (area, paper) in [
        ((700.0, 500.0), (420.0, 297.0)),
        ((700.0, 5000.0), (420.0, 297.0)),
        ((9000.0, 200.0), (420.0, 297.0)),
        ((9000.0, 5000.0), (841.0, 594.0)),
    ] {
        let s = settings(area, paper, 1.0);
        let grid = s.grid().unwrap();
        let key = s.key_plan(&grid, &names(grid.centres.len())).unwrap();
        // 10 mm of margin, half the overlap to the match line, and 3 mm.
        let corner = DVec2::new(paper.0, paper.1) - DVec2::splat(10.0 + 10.0 + 3.0);
        assert!(key.corner.abs_diff_eq(corner, 1e-9), "{}", key.corner);
        let low = key.cells.iter().fold(DVec2::ZERO, |low, c| low.min(c[0]));
        let share = -low / grid.view;
        assert!(share.max_element() <= 0.25 + 1e-9, "{area:?} {share}");
        // As large as that lets it be, or 12 mm for a sheet.
        let step = (grid.view - DVec2::splat(20.0)).max_element();
        let whole = (grid.columns - 1) as f64 * (grid.view.x - 20.0) + grid.view.x;
        let cell = step * -low.x / whole;
        assert!(
            (cell - 12.0).abs() < 1e-9 || (cell < 12.0 && share.max_element() > 0.25 - 1e-9),
            "{area:?} {cell}"
        );
    }
}

#[test]
fn no_key_plan_for_one_sheet_or_for_a_long_row() {
    let one = settings((100.0, 100.0), (420.0, 297.0), 1.0);
    assert_eq!(one.key_plan(&one.grid().unwrap(), &names(1)), None);
    let row = |count: f64| {
        let s = settings((20.0 + count * 380.0, 100.0), (420.0, 297.0), 1.0);
        let grid = s.grid().unwrap();
        assert_eq!(grid.centres.len(), count as usize);
        s.key_plan(&grid, &names(count as usize))
    };
    assert!(row(2.0).is_some(), "two sheets are a set");
    let long = row(60.0).unwrap();
    assert_eq!(long.text_height, None, "no room for a name");
    assert_eq!(row(70.0), None);
}

#[test]
fn a_name_is_broken_between_words_and_never_leaves_its_cell() {
    let room = DVec2::new(10.0, 6.0);
    assert!(name_fits("Plan", room, 2.5));
    assert!(!name_fits("Plans", room, 2.5), "one word too wide");
    // Two lines take 2.5 + 4.17 mm.
    assert!(!name_fits("Plan 01", room, 2.5));
    assert!(name_fits("Plan 01", DVec2::new(10.0, 6.7), 2.5));
    assert!(name_fits("A 01", DVec2::new(10.0, 2.5), 2.5), "one line");
    assert!(!name_fits("AB 01", DVec2::new(10.0, 2.5), 2.5));
    assert!(
        !name_fits("\u{5E73}\u{9762}\u{56FE}", room, 2.5),
        "wide letters"
    );
    // Each space counts: 5 x 2.5 mm is more than the 12 mm of a line.
    assert!(!name_fits("A B C", DVec2::new(12.0, 2.5), 2.5));
    assert!(name_fits("A B C", DVec2::new(12.5, 2.5), 2.5));
    let s = settings((700.0, 500.0), (420.0, 297.0), 1.0);
    let grid = s.grid().unwrap();
    let height = |names: &[String]| s.key_plan(&grid, names).unwrap().text_height;
    assert_eq!(height(&names(4)), Some(2.0));
    let mut long = names(4);
    // The cell is 12.3 mm wide with 1 mm free on each side.
    long[3] = "Plan1".into();
    assert_eq!(height(&long), Some(2.0));
    long[3] = "Mechanical-equipment".into();
    assert_eq!(height(&long), None);
}
