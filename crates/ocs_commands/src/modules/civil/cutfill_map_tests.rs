use super::*;
use crate::modules::civil::cutfill::bands::{Colour, Side};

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
    assert_eq!((r.grid, r.road.is_none(), r.contour_every, r.tolerance_up + r.tolerance_down, r.shift), (None, true, None, 0.0, 0.0));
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
fn a_fade_fits_the_colour_ranges_of_a_surface_and_cut_is_red() {
    let mut r = parse("CUTFILLMAP FROM a TO b TOLERANCE 0.01").unwrap();
    let classes = bands(&r, (-0.4, 0.4), 1.0).unwrap();
    assert!(classes.classes().len() <= 63);
    let low = classes.classes()[classes.class_of(-0.39)].colour;
    assert!(low.red > 200 - 1 && low.blue < 80, "{low:?}");
    let high = classes.classes()[classes.class_of(0.39)].colour;
    assert!(high.blue > 190 && high.red < 80, "{high:?}");
    r.red_high = true;
    let swapped = bands(&r, (-0.4, 0.4), 1.0).unwrap();
    assert!(swapped.classes()[swapped.class_of(0.39)].colour.red > 190);
    // One side only.
    assert!(bands(&r, (0.0, 0.4), 1.0).is_ok() && bands(&r, (0.0, 0.0), 1.0).is_ok());
}

/// Due north along x = 10.
struct North;

impl crate::modules::civil::cutfill::alignment::Alignment for North {
    fn start(&self) -> f64 {
        0.0
    }
    fn end(&self) -> f64 {
        40.0
    }
    fn at(&self, chainage: f64) -> Option<crate::modules::civil::cutfill::alignment::RoadPoint> {
        (0.0..=40.0).contains(&chainage).then_some(crate::modules::civil::cutfill::alignment::RoadPoint { east: 500_010.0, north: 6_900_000.0 + chainage, direction: [0.0, 1.0] })
    }
}

/// Every pair of texts of a map: the point labels, the contour labels and the
/// legend.
#[test]
fn no_text_of_a_map_lies_on_another() {
    use crate::modules::civil::cutfill::alignment::Alignment;
    let (e, n) = (500_000.0, 6_900_000.0);
    // A plane tilted both ways over a flat one, 40 m square.
    let square = |z: &dyn Fn(f64, f64) -> f64| {
        let corners = [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)];
        ocs_tin::Tin {
            vertices: corners.iter().map(|&(x, y)| ocs_tin::Vector3::new(e + x, n + y, z(x, y))).collect(),
            triangles: vec![[0, 1, 2], [0, 2, 3]],
            drawn: vec![true, true],
        }
    };
    let slope = |x: f64, y: f64| 0.02 * (x - 20.0) + 0.004 * (y - 20.0);
    for line in [
        "CUTFILLMAP FROM a TO b GRID 10 HEIGHT 1 CONTOUREVERY 0.1 TOLERANCE 0.02",
        "CUTFILLMAP FROM a TO b ALIGNMENT r CHAINAGE 10 OFFSETS -5,0,5,15 HEIGHT 1 CONTOUREVERY 0.1 LEVELS YES",
        "CUTFILLMAP FROM a TO b HEIGHT 2 CONTOUREVERY 0.02 LIMITS 0.1,0.2",
        "CUTFILLMAP FROM a TO b GRID 10 HEIGHT 1 CONTOUREVERY 0.1 UNCOLOURED BOTH",
        "CUTFILLMAP FROM a TO b HEIGHT 1 CONTOUREVERY 0.1 TOLERANCE 0.02 LIMITS 0.1 UNCOLOURED FILL",
    ] {
        let r = parse(line).unwrap();
        let measured = Measured::new(square(&slope), square(&|_, _| 10.0), square(&|x, y| 10.0 + slope(x, y)), 1.0, 0.0).unwrap();
        let classes = bands(&r, measured.range, measured.difference.unit).unwrap();
        let road = r.road.is_some().then_some(&North as &dyn Alignment);
        let drawn = draw(&r, &measured, &classes, road, &|c| c, r.height.unwrap()).unwrap();
        let texts: Vec<_> = drawn.entities.iter().filter_map(|(_, e)| if let EntityType::Text(t) = e { Some(t) } else { None }).collect();
        assert!(drawn.entities.iter().any(|(l, e)| *l == LAYER_CONTOURS && matches!(e, EntityType::Text(_))), "{line}: no contour has its value");
        for (k, a) in texts.iter().enumerate() {
            for b in &texts[k + 1..] {
                assert!(!room_of(a).overlaps(&room_of(b)), "{line}: {} on {}", a.value, b.value);
            }
        }
        assert_eq!(drawn.overlapping, 0, "{line}");
    }
}

/// A map of a 40 m square in a drawing with `unit` metres to a unit.
fn drawn(line: &str, unit: f64) -> Drawn {
    let square = |z: &dyn Fn(f64) -> f64| {
        let corners = [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)];
        ocs_tin::Tin {
            vertices: corners.iter().map(|&(x, y)| ocs_tin::Vector3::new(x / unit, y / unit, z(x) / unit)).collect(),
            triangles: vec![[0, 1, 2], [0, 2, 3]],
            drawn: vec![true, true],
        }
    };
    let slope = |x: f64| 0.02 * (x - 20.0);
    let r = parse(line).unwrap();
    let measured = Measured::new(square(&slope), square(&|_| 10.0), square(&|x| 10.0 + slope(x)), unit, r.shift).unwrap();
    let classes = bands(&r, measured.range, measured.difference.unit).unwrap();
    draw(&r, &measured, &classes, None, &|c| c, r.height.unwrap()).unwrap()
}

fn written(drawn: &Drawn, layer: &str) -> Vec<String> {
    drawn.entities.iter().filter_map(|(l, e)| match e {
        EntityType::Text(t) if *l == layer => Some(t.value.clone()),
        _ => None,
    }).collect()
}

/// Every difference a map shows is in the display units; areas, volumes and
/// levels stay in metres, whatever the drawing's units are.
#[test]
fn the_display_units_reach_everything_that_shows_a_difference() {
    for unit in [1.0, 0.001] {
        // The command line is in drawing units.
        let u = |metres: f64| metres / unit;
        let line = |shown: &str| {
            format!(
                "CUTFILLMAP FROM a TO b SHIFT {} LIMITS {},{} CONTOURS {} GRID {} HEIGHT {} LEVELS YES CSV t.csv UNIT {shown}",
                u(0.05), u(0.1), u(0.2), u(0.15), u(10.0), u(1.0)
            )
        };
        let mm = drawn(&line("MM"), unit);
        let legend = written(&mm, LAYER_LEGEND);
        assert!(legend.contains(&"Difference in mm".to_string()), "{legend:?}");
        assert!(legend.contains(&"zero at +50".to_string()), "{legend:?}");
        assert!(legend.iter().any(|l| l == "+100 .. +200"), "{legend:?}");
        assert!(legend.iter().any(|l| l == "> +200"), "{legend:?}");
        assert_eq!(written(&mm, LAYER_CONTOURS), ["+150"]);
        let labels = written(&mm, LAYER_LABELS);
        assert!(labels.contains(&"-450".to_string()) && labels.contains(&"9.600".to_string()), "{labels:?}");
        let table = mm.table.as_ref().unwrap();
        assert!(table.contains("Difference (mm)") && table.contains("-450"), "{table}");

        let m = drawn(&line("M"), unit);
        let legend = written(&m, LAYER_LEGEND);
        assert!(legend.contains(&"Difference in m".to_string()) && legend.contains(&"zero at +0.050".to_string()), "{legend:?}");
        assert_eq!(written(&m, LAYER_CONTOURS), ["+0.150"]);
        assert!(written(&m, LAYER_LABELS).contains(&"-0.450".to_string()));
        // 40 m square, in square and cubic metres both times.
        for map in [&mm, &m] {
            let t = map.quantities.totals;
            assert!((t.area - 1600.0).abs() < 1e-6 && (t.cut_volume - 202.5).abs() < 1e-6 && (t.fill_volume - 122.5).abs() < 1e-6, "{t:?}");
            assert!(legend_rows(map).contains(&"Cut   900.0 m2   202.50 m3".to_string()), "{:?}", legend_rows(map));
        }
    }
}

#[test]
fn without_decimals_millimetres_have_none_and_metres_three() {
    for (line, shown) in [("UNIT MM", "-400"), ("UNIT M", "-0.400"), ("UNIT MM DECIMALS 1", "-400.0")] {
        let map = drawn(&format!("CUTFILLMAP FROM a TO b GRID 10 HEIGHT 1 {line}"), 1.0);
        assert!(written(&map, LAYER_LABELS).contains(&shown.to_string()), "{line}: {:?}", written(&map, LAYER_LABELS));
    }
}

fn edges(line: &str, range: (f64, f64), unit: f64) -> Result<(Vec<f64>, Vec<f64>), String> {
    let classes = bands(&parse(line).unwrap(), range, unit)?;
    let mut cut = Vec::new();
    let mut fill = Vec::new();
    for c in classes.classes() {
        if c.side == Side::Cut && c.lower.is_finite() {
            cut.push((-c.lower * 1e6).round() / 1e6);
        }
        if c.side == Side::Fill && c.upper.is_finite() {
            fill.push((c.upper * 1e6).round() / 1e6);
        }
    }
    cut.reverse();
    Ok((cut, fill))
}

#[test]
fn a_step_counts_from_zero_as_far_as_the_differences_go() {
    let step = "CUTFILLMAP FROM a TO b STEP 0.2";
    // 0.6 by 0.2 is three bands a side: two limits and the open band.
    assert_eq!(edges(step, (-0.6, 0.6), 1.0).unwrap(), (vec![0.2, 0.4], vec![0.2, 0.4]));
    assert_eq!(edges(step, (-0.3, 0.61), 1.0).unwrap(), (vec![0.2], vec![0.2, 0.4, 0.6]));
    // The tolerance stays in the middle and the limits stay round.
    assert_eq!(edges(&format!("{step} TOLERANCE 0.25"), (-0.7, 0.2), 1.0).unwrap(), (vec![0.4, 0.6], vec![]));
    // Typed limits win.
    assert_eq!(edges(&format!("{step} LIMITS 0.1"), (-0.6, 0.6), 1.0).unwrap(), (vec![0.1], vec![0.1]));
    // Ten bands a side and no more.
    assert!(edges("CUTFILLMAP FROM a TO b STEP 0.048", (-0.48, 0.48), 1.0).is_ok());
    let refused = edges("CUTFILLMAP FROM a TO b STEP 0.01 UNIT MM", (-0.1, 0.48), 1.0).unwrap_err();
    assert_eq!(refused, "A step of 10 mm gives 48 bands on the fill side; at most 10 a side can be told apart. Use a step of 48 mm or more.");
    // A drawing in millimetres, shown in metres.
    let refused = edges("CUTFILLMAP FROM a TO b STEP 10", (-480.0, 100.0), 0.001).unwrap_err();
    assert!(refused.contains("A step of 0.01 m") && refused.contains("cut side") && refused.contains("0.048 m or more"), "{refused}");
    assert!(parse("CUTFILLMAP FROM a TO b STEP 0").is_err());
}

#[test]
fn a_step_gives_flat_bands_with_a_row_each_and_straight_edges() {
    let map = drawn("CUTFILLMAP FROM a TO b STEP 0.1 HEIGHT 1 UNIT MM", 1.0);
    let rows: Vec<String> = legend_rows(&map).into_iter().filter(|l| l.contains(" m2 ") && !l.starts_with("Cut ") && !l.starts_with("Fill ")).collect();
    let limits: Vec<&str> = rows.iter().map(|r| r.split("   ").next().unwrap()).collect();
    // The differences run from -400 to +400; no empty "0 .. 0" row.
    assert_eq!(limits, ["> +300", "+200 .. +300", "+100 .. +200", "0 .. +100", "-100 .. 0", "-200 .. -100", "-300 .. -200", "< -300"]);
    assert!(rows.iter().all(|r| r.contains("200.0 m2")), "{rows:?}");
    // Each row's colour is its own.
    let colours: Vec<Color> = map.entities.iter().filter_map(|(_, e)| if let EntityType::Solid(s) = e { Some(s.common.color) } else { None }).collect();
    assert_eq!(colours.len(), 8);
    assert!(colours.iter().enumerate().all(|(k, c)| !colours[k + 1..].contains(c)), "{colours:?}");
    // The surface is coloured by the same ranges, edge to edge.
    let r = parse("CUTFILLMAP FROM a TO b STEP 0.1 SHIFT 0.05").unwrap();
    let flat = |z: f64| ocs_tin::Tin { vertices: [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)].iter().map(|&(x, y)| ocs_tin::Vector3::new(x, y, z)).collect(), triangles: vec![[0, 1, 2]], drawn: vec![true] };
    let mut measured = Measured::new(flat(0.0), flat(0.0), flat(0.0), 1.0, 0.05).unwrap();
    measured.range = (-0.25, 0.25);
    let ranges = colour_ranges(&r, &measured, &bands(&r, measured.range, 1.0).unwrap());
    // The shifted zero moves the bands with it.
    let lows: Vec<f64> = ranges.iter().filter(|g| g.2 - g.1 > 1e-3).map(|g| (g.1 * 1e3).round() / 1e3).collect();
    assert_eq!(lows, [-0.2, -0.15, -0.05, 0.05, 0.15, 0.25]);
}

#[test]
fn limits_take_any_order_and_the_sign_of_their_side() {
    let r = parse("CUTFILLMAP FROM a TO b TOLERANCE 0.02 CUTLIMITS -0.2,-0.02,-0.05 FILLLIMITS +0.5,0.1").unwrap();
    assert_eq!((r.cut_limits, r.fill_limits), (vec![0.05, 0.2], vec![0.1, 0.5]));
    assert_eq!(parse("CUTFILLMAP FROM a TO b LIMITS -0.1,+0.3").unwrap().fill_limits, [0.1, 0.3]);
    for (line, why) in [("CUTLIMITS +0.2", "Cut limits"), ("FILLLIMITS -0.2", "Fill limits"), ("UNCOLOURED SOME", "UNCOLOURED")] {
        let refused = parse(&format!("CUTFILLMAP FROM a TO b {line}")).unwrap_err();
        assert!(refused.contains(why), "{refused}");
    }
}

/// Only plus or minus 20 mm matters, then one band of cut to 200, then the rest.
#[test]
fn uneven_bands_meet_at_the_limits_and_the_tolerance_takes_its_own_edge() {
    let r = parse("CUTFILLMAP FROM a TO b TOLERANCE 0.02 CUTLIMITS 0.2").unwrap();
    let classes = bands(&r, (-0.4, 0.4), 1.0).unwrap();
    let spans: Vec<(f64, f64)> = classes.classes().iter().map(|c| (c.lower, c.upper)).collect();
    assert_eq!(spans, [(f64::NEG_INFINITY, -0.2), (-0.2, -0.02), (-0.02, 0.02), (0.02, f64::INFINITY)]);
    assert_eq!((classes.class_of(-0.02), classes.class_of(0.02), classes.class_of(-0.0201)), (2, 2, 1));
    // The band alone on the fill side is not the strongest colour.
    let fill = classes.classes()[3].colour;
    let cut = classes.classes()[0].colour;
    assert!(fill.red > 90 && cut.green < 60, "{fill:?} {cut:?}");
}

#[test]
fn a_side_left_uncolored_keeps_its_rows_labels_and_volumes() {
    for limits in ["CUTLIMITS 0.2 TOLERANCE 0.02", ""] {
        let full = drawn(&format!("CUTFILLMAP FROM a TO b GRID 10 HEIGHT 1 LABELCOLOUR MAP {limits}"), 1.0);
        let plain = drawn(&format!("CUTFILLMAP FROM a TO b GRID 10 HEIGHT 1 LABELCOLOUR MAP {limits} UNCOLOURED FILL"), 1.0);
        let solids = |d: &Drawn| d.entities.iter().filter(|(_, e)| matches!(e, EntityType::Solid(_))).count();
        assert!(solids(&plain) < solids(&full), "{limits}");
        assert!(written(&plain, LAYER_LEGEND).iter().any(|l| l.ends_with("not colored")), "{limits}");
        assert_eq!(written(&plain, LAYER_LABELS), written(&full, LAYER_LABELS));
        assert_eq!(plain.quantities.totals, full.quantities.totals);
        let layer_coloured = |d: &Drawn| d.entities.iter().filter(|(l, e)| *l == LAYER_LABELS && e.common().color == Color::ByLayer).count();
        assert!(layer_coloured(&plain) > layer_coloured(&full));
        let r = parse(&format!("CUTFILLMAP FROM a TO b {limits} UNCOLOURED FILL")).unwrap();
        let flat = ocs_tin::Tin { vertices: [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)].iter().map(|&(x, y)| ocs_tin::Vector3::new(x, y, 0.0)).collect(), triangles: vec![[0, 1, 2]], drawn: vec![true] };
        let mut measured = Measured::new(flat.clone(), flat.clone(), flat, 1.0, 0.0).unwrap();
        measured.range = (-0.4, 0.4);
        // No range of the surface reaches past the tolerance on the fill side.
        let ranges = colour_ranges(&r, &measured, &bands(&r, measured.range, 1.0).unwrap());
        assert!(!ranges.is_empty() && ranges.iter().all(|g| g.2 <= r.tolerance_up + 1e-5), "{ranges:?}");
    }
}

#[test]
fn the_tolerance_may_differ_up_and_down() {
    let of = |text: &str| parse(&format!("CUTFILLMAP FROM a TO b TOLERANCE {text}")).map(|r| (r.tolerance_up, r.tolerance_down));
    assert_eq!(of("0.02").unwrap(), (0.02, 0.02));
    assert_eq!(of("0.01,-0.02").unwrap(), (0.01, 0.02));
    assert_eq!(of("+0.01,0.02").unwrap(), (0.01, 0.02));
    assert!(of("-0.01,0.02").unwrap_err().contains("tolerance up"));
    assert!(of("1,2,3").is_err() && of("-1").is_err());
    // A value on either end belongs to the tolerance; a zero side has no band.
    let classes = bands(&parse("CUTFILLMAP FROM a TO b TOLERANCE 0.01,0.02 CUTLIMITS 0.2").unwrap(), (-0.4, 0.4), 1.0).unwrap();
    assert_eq!((classes.class_of(-0.02), classes.class_of(0.01), classes.class_of(-0.0201), classes.class_of(0.0101)), (2, 2, 1, 3));
    // Limits lie beyond their own side's value, and the refusal says which.
    let refused = |line: &str| bands(&parse(&format!("CUTFILLMAP FROM a TO b TOLERANCE 0.01,0.02 UNIT MM {line}")).unwrap(), (-0.4, 0.4), 1.0).unwrap_err();
    assert_eq!(refused("CUTLIMITS 0.015"), "Cut limits must be bigger than the tolerance down of 20 mm.");
    assert_eq!(refused("CUTLIMITS 0.2 FILLLIMITS 0.005"), "Fill limits must be bigger than the tolerance up of 10 mm.");
    // Steps count from zero and each side starts at its own tolerance.
    assert_eq!(edges("CUTFILLMAP FROM a TO b TOLERANCE 0.1,0.3 STEP 0.2", (-0.7, 0.7), 1.0).unwrap(), (vec![0.4, 0.6], vec![0.2, 0.4, 0.6]));
}

/// The slope is 0.02 m a metre from x = 20 on 40 m by 40 m, so a strip
/// between two differences is as wide as they are apart over 0.02, and its
/// volume is its area times their mean.
#[test]
fn an_uneven_tolerance_by_hand_in_every_row() {
    let rows = |line: &str, unit: f64| -> (Vec<String>, Drawn) {
        let u = |metres: f64| metres / unit;
        let map = drawn(&line.replace("{a}", &u(0.01).to_string()).replace("{b}", &u(0.02).to_string()).replace("{c}", &u(0.2).to_string()).replace("{h}", &u(1.0).to_string()), unit);
        let rows = legend_rows(&map).into_iter().filter(|l| l.contains(" m2 ") && !l.starts_with("Cut ") && !l.starts_with("Fill ")).collect();
        (rows, map)
    };
    for unit in [1.0, 0.001] {
        // +10 / -20: green from x = 19 to 20.5, mean -5 mm on 60 m2.
        let (mm, map) = rows("CUTFILLMAP FROM a TO b TOLERANCE {a},{b} CUTLIMITS {c} HEIGHT {h} UNIT MM", unit);
        assert_eq!(mm, ["> +10   780.0 m2   159.90 m3", "-20 .. +10   60.0 m2   -0.30 m3", "-200 .. -20   360.0 m2   39.60 m3", "< -200   400.0 m2   120.00 m3"]);
        let (m, _) = rows("CUTFILLMAP FROM a TO b TOLERANCE {a},{b} CUTLIMITS {c} HEIGHT {h} UNIT M", unit);
        assert_eq!(m[1], "-0.020 .. +0.010   60.0 m2   -0.30 m3");
        // The rows add up to the net: 159.9 - 0.3 - 39.6 - 120 = 0.
        let t = map.quantities.totals;
        let signed: f64 = map.quantities.classes.iter().map(|c| c.volume).sum();
        assert!((signed - t.net()).abs() < 1e-6 && (t.cut_volume - 160.0).abs() < 1e-6 && (t.fill_volume - 160.0).abs() < 1e-6, "{signed} {t:?}");
        // Up 0: no green above the zero; down 0: none below.
        let (up, _) = rows("CUTFILLMAP FROM a TO b TOLERANCE 0,{b} CUTLIMITS {c} HEIGHT {h} UNIT MM", unit);
        assert_eq!(up[..2], ["> 0   800.0 m2   160.00 m3", "-20 .. 0   40.0 m2   -0.40 m3"]);
        let (down, _) = rows("CUTFILLMAP FROM a TO b TOLERANCE {b},0 CUTLIMITS {c} HEIGHT {h} UNIT MM", unit);
        assert_eq!(down[..2], ["> +20   760.0 m2   159.60 m3", "0 .. +20   40.0 m2   +0.40 m3"]);
    }
    // A milling depth of 50 mm moves both ends with the zero: green is now
    // x = 21.5 to 23, the same 60 m2 and net.
    let (milled, _) = rows("CUTFILLMAP FROM a TO b SHIFT 0.05 TOLERANCE {a},{b} CUTLIMITS {c} HEIGHT {h} UNIT MM", 1.0);
    assert_eq!(milled[1], "-20 .. +10   60.0 m2   -0.30 m3");
}

/// The legend's texts, one string a line, its columns left to right.
fn legend_rows(map: &Drawn) -> Vec<String> {
    let mut texts: Vec<&Text> = map.entities.iter().filter_map(|(l, e)| match e {
        EntityType::Text(t) if *l == LAYER_LEGEND => Some(t.as_ref()),
        _ => None,
    }).collect();
    // The order they were written in, row by row.
    let mut rows: Vec<(f64, Vec<(f64, String)>)> = Vec::new();
    for t in texts.drain(..) {
        let (x, y) = (t.insertion_point.x, t.insertion_point.y);
        match rows.iter_mut().find(|row| (row.0 - y).abs() < 1e-9) {
            Some(row) => row.1.push((x, t.value.clone())),
            None => rows.push((y, vec![(x, t.value.clone())])),
        }
    }
    rows.into_iter().map(|(_, mut cells)| {
        cells.sort_by(|a, b| a.0.total_cmp(&b.0));
        cells.into_iter().map(|c| c.1).collect::<Vec<_>>().join("   ")
    }).collect()
}

#[test]
fn the_legend_columns_end_on_one_line_each() {
    let map = drawn("CUTFILLMAP FROM a TO b STEP 0.1 TOLERANCE 0.02 HEIGHT 1", 1.0);
    for unit in [" m2", " m3"] {
        let edges: Vec<f64> = map.entities.iter().filter_map(|(l, e)| match e {
            EntityType::Text(t) if *l == LAYER_LEGEND && t.value.ends_with(unit) => Some(t.alignment_point.unwrap().x),
            _ => None,
        }).collect();
        assert!(edges.len() > 5 && edges.iter().all(|x| *x == edges[0]), "{unit}: {edges:?}");
    }
}

#[test]
fn each_choice_of_colours_has_cut_one_side_and_fill_the_other() {
    let at = |line: &str, v: f64| {
        let classes = bands(&parse(line).unwrap(), (-0.4, 0.4), 1.0).unwrap();
        let c = classes.classes()[classes.class_of(v)].colour;
        [c.red, c.green, c.blue]
    };
    let plain = "CUTFILLMAP FROM a TO b";
    assert_eq!(parse(plain).unwrap().colors, Scheme::RedBlue);
    // Saying red and blue gives what saying nothing gives.
    for v in [-0.39, -0.01, 0.01, 0.39] {
        assert_eq!(at(plain, v), at(&format!("{plain} COLORS REDBLUE"), v));
    }
    let mountain = format!("{plain} COLORS mountaindepth TOLERANCE 0.01");
    assert_eq!(at(&mountain, -0.011), [187, 219, 243], "a pale blue near the zero");
    assert_eq!(at(&mountain, -0.41), [10, 30, 90], "dark blue at the deepest");
    assert_eq!(at(&mountain, 0.011), [46, 125, 50], "green");
    assert_eq!(at(&mountain, 0.41), [220, 100, 30], "orange");
    assert_eq!(at(&mountain, 0.0), [200, 200, 200], "a grey band, not green");
    // Red high has nothing to swap here.
    assert_eq!(at(&mountain, -0.4), at(&format!("{mountain} REDHIGH YES"), -0.4));
    let yellow = format!("{plain} COLORS BLUEYELLOW TOLERANCE 0.01");
    assert_eq!(at(&yellow, -0.41), [23, 34, 109]);
    assert_eq!(at(&yellow, 0.41), [252, 220, 103]);
    assert_eq!(at(&yellow, -0.011), [126, 129, 125]);
    assert_eq!(at(&yellow, 0.0), [200, 200, 200]);
    // Stepped too, and a band alone on its side takes the middle colour.
    let stepped = format!("{mountain} STEP 0.2");
    assert_eq!((at(&stepped, -0.1), at(&stepped, -0.3)), ([187, 219, 243], [10, 30, 90]));
    let Some(Color::Rgb { r, g, b }) = crate::modules::civil::color_schemes::side_color_at("MOUNTAINDEPTH", crate::modules::civil::color_schemes::Side::Above, 0.5) else { panic!() };
    assert_eq!(at(&format!("{mountain} STEP 1"), 0.3), [r, g, b]);
    assert!(parse(&format!("{plain} COLORS RAINBOW")).unwrap_err().contains("BLUEYELLOW"));
}

#[test]
fn the_legend_follows_the_colours() {
    let map = drawn("CUTFILLMAP FROM a TO b STEP 0.2 TOLERANCE 0.02 HEIGHT 1 COLORS MOUNTAINDEPTH", 1.0);
    let swatches: Vec<Color> = map.entities.iter().filter_map(|(_, e)| if let EntityType::Solid(s) = e { Some(s.common.color) } else { None }).collect();
    assert!(swatches.contains(&Color::Rgb { r: 187, g: 219, b: 243 }) && swatches.contains(&Color::Rgb { r: 200, g: 200, b: 200 }), "{swatches:?}");
}

#[test]
fn every_label_reads_on_the_band_under_it() {
    let rgb = |c: Color| match c {
        Color::Rgb { r, g, b } => Colour { red: r, green: g, blue: b },
        other => panic!("{other:?}"),
    };
    let (black, white) = (Colour { red: 0, green: 0, blue: 0 }, Colour { red: 255, green: 255, blue: 255 });
    for colors in ["REDBLUE", "MOUNTAINDEPTH", "BLUEYELLOW"] {
        for stepped in ["", "STEP 0.1"] {
            for own in ["LAYER", "MAP"] {
                let line = format!("CUTFILLMAP FROM a TO b GRID 5 HEIGHT 1 LEVELS YES CONTOUREVERY 0.1 TOLERANCE 0.02 LEGEND NO COLORS {colors} {stepped} LABELCOLOUR {own}");
                let r = parse(&line).unwrap();
                let classes = bands(&r, (-0.4, 0.4), 1.0).unwrap();
                let map = drawn(&line, 1.0);
                let mut seen = 0;
                for (layer, e) in map.entities.iter().filter(|(l, _)| *l == LAYER_LABELS || *l == LAYER_CONTOURS) {
                    let at = match e {
                        EntityType::Text(t) => room_of(t).centre(),
                        EntityType::Line(l) if *layer == LAYER_LABELS => [(l.start.x + l.end.x) / 2.0, (l.start.y + l.end.y) / 2.0],
                        _ => continue,
                    };
                    // Off the map: the layer's colour.
                    if !(0.0..=40.0).contains(&at[0]) || !(0.0..=40.0).contains(&at[1]) {
                        assert_eq!(e.common().color, Color::ByLayer, "{line} {at:?}");
                        continue;
                    }
                    let value = 0.02 * (at[0] - 20.0);
                    let written = rgb(e.common().color);
                    // A text or mark may sit on the edge of two bands.
                    let beside = [value - 1e-6, value + 1e-6].map(|v| classes.classes()[classes.class_of(v)].colour);
                    let least = if beside[0] == beside[1] { 4.5 } else { 2.8 };
                    for band in beside {
                        assert!(contrast(written, band) >= least, "{line}: {written:?} on {band:?}");
                    }
                    if own == "LAYER" || *layer == LAYER_CONTOURS {
                        assert!(written == black || written == white, "{written:?}");
                    }
                    seen += 1;
                }
                assert!(seen > 50, "{line}: {seen}");
            }
        }
    }
    // An uncoloured side keeps the layer's colour.
    let map = drawn("CUTFILLMAP FROM a TO b GRID 10 HEIGHT 1 LEGEND NO UNCOLOURED BOTH TOLERANCE 0.02", 1.0);
    assert!(map.entities.iter().any(|(l, e)| *l == LAYER_LABELS && e.common().color == Color::ByLayer));
}

