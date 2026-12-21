use super::*;

#[test]
fn a_line_is_read() {
    let r = parse(r#"CUTFILLMAP FROM "Old top" TO "New top" NAME "A" BOUNDARY 3E39E SHIFT 0.05 TOLERANCE 0.02 LIMITS 0.05,0.1 FILLLIMITS 0.2 REDHIGH NO CONTOUREVERY 0.1 CONTOURS -0.3,0.3 ALIGNMENT "MC01" CHAINAGE 20 OFFSETEVERY 2 WIDTH 6 START 100 END 200 UNIT MM DECIMALS 0 PLUS NO LEVELS YES MARK DOT HEIGHT 0.5 LABELCOLOUR MAP LEGEND NO AT 500000,6900000 CSV "C:\a b\t.csv""#).unwrap();
    assert_eq!((r.from.as_str(), r.to.as_str(), r.map_name().as_str()), ("Old top", "New top", "A"));
    assert_eq!(r.boundary, Some(Handle::new(0x3E39E)));
    assert_eq!((r.cut_limits, r.fill_limits, r.contour_values), (vec![0.05, 0.1], vec![0.2], vec![-0.3, 0.3]));
    assert!(!r.red_high && r.millimetres && !r.plus && r.levels && r.map_colour && !r.legend);
    assert_eq!(r.road, Some(Road { alignment: "MC01".into(), spacing: 20.0, offsets: Offsets::Even { spacing: 2.0, width: 6.0 }, start: Some(100.0), end: Some(200.0) }));
    assert_eq!((r.mark, r.height, r.legend_at, r.csv.as_deref()), (Mark::Dot, Some(0.5), Some([500_000.0, 6_900_000.0]), Some(r"C:\a b\t.csv")));
}

/// Nothing has a distance of its own.
#[test]
fn what_is_not_typed_is_not_drawn() {
    let r = parse("CUTFILLMAP FROM a TO b").unwrap();
    assert_eq!(r.map_name(), "b - a");
    assert_eq!((r.grid, r.road.is_none(), r.contour_every, r.tolerance, r.shift), (None, true, None, 0.0, 0.0));
    assert!(r.cut_limits.is_empty() && r.contour_values.is_empty());
}

#[test]
fn bad_lines_are_refused() {
    for (line, why) in [
        ("CUTFILLMAP TO b", "FROM and TO"),
        ("CUTFILLMAP FROM a TO b GRID 0", "GRID"),
        ("CUTFILLMAP FROM a TO b OFFSETS 0", "ALIGNMENT"),
        ("CUTFILLMAP FROM a TO b ALIGNMENT r OFFSETS 0", "CHAINAGE"),
        ("CUTFILLMAP FROM a TO b ALIGNMENT r CHAINAGE 10", "OFFSETS"),
        ("CUTFILLMAP FROM a TO b ALIGNMENT r CHAINAGE 10 OFFSETS 0 WIDTH 2", "OFFSETS"),
        ("CUTFILLMAP FROM a TO b ALIGNMENT r CHAINAGE 10 OFFSETS 0 GRID 5", "not both"),
        ("CUTFILLMAP FROM a TO b TOLERANCE -1", "TOLERANCE"),
        ("CUTFILLMAP FROM a TO b DEPTH 1", "Unknown option"),
        ("CUTFILLMAP FROM a TO", "needs a value"),
    ] {
        assert!(parse(line).unwrap_err().contains(why), "{line}: {:?}", parse(line));
    }
}

#[test]
fn a_fade_fits_the_colour_ranges_of_a_surface_and_red_is_high() {
    let mut r = parse("CUTFILLMAP FROM a TO b TOLERANCE 0.01").unwrap();
    let classes = bands(&r, (-0.4, 0.4)).unwrap();
    assert!(classes.classes().len() <= 63);
    let top = classes.classes()[classes.class_of(0.39)].colour;
    assert!(top.red > 200 && top.blue < 80, "{top:?}");
    r.red_high = false;
    let low = bands(&r, (-0.4, 0.4)).unwrap();
    assert!(low.classes()[low.class_of(-0.39)].colour.red > 200);
    // One side only.
    assert!(bands(&r, (0.0, 0.4)).is_ok() && bands(&r, (0.0, 0.0)).is_ok());
}
