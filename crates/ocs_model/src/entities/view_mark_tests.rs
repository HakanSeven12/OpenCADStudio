use super::*;

fn labels(target: f64, ground: f64, units: Units) -> (f64, [String; 3]) {
    let bar = read_bar(target, ground, units).unwrap();
    (bar.length, bar.labels)
}

#[test]
fn a_bar_takes_the_round_distance_nearest_to_its_length() {
    // A millimetre of paper at 1:100 shows 0.1 m: 60 mm is 6 m.
    let (length, words) = labels(60.0, 0.1, Units::Metric);
    assert!((length - 60.0).abs() < 1e-9);
    assert_eq!(words, ["0", "3", "6 m"]);
    // At 1:50, 60 mm is 3 m, which is nearer to 4 than to 2 by ratio.
    let (length, words) = labels(60.0, 0.05, Units::Metric);
    assert!((length - 80.0).abs() < 1e-9);
    assert_eq!(words, ["0", "2", "4 m"]);
}

#[test]
fn a_bar_is_true_and_near_its_target_at_any_scale() {
    for units in [Units::Metric, Units::Imperial] {
        for step in 0..600 {
            let ground = 10f64.powf(-5.0 + step as f64 / 75.0);
            let (length, words) = labels(60.0, ground, units);
            assert!((0.6..=1.7).contains(&(length / 60.0)), "{ground}: {length}");
            let (value, unit) = words[2].split_once(' ').unwrap();
            let metres = match unit {
                "mm" => 0.001,
                "m" => 1.0,
                "km" => 1000.0,
                "in" => 0.0254,
                "ft" => 0.3048,
                other => panic!("{other}"),
            };
            let value: f64 = value.parse().unwrap();
            assert!(
                (value * metres / (length * ground) - 1.0).abs() < 1e-3,
                "{words:?}"
            );
            assert!((words[1].parse::<f64>().unwrap() * 2.0 - value).abs() < 1e-9);
        }
    }
}

#[test]
fn a_bar_names_the_unit_that_suits_its_distance() {
    let unit = |ground, units| {
        labels(60.0, ground, units).1[2]
            .split_once(' ')
            .unwrap()
            .1
            .to_string()
    };
    assert_eq!(unit(0.001, Units::Metric), "mm");
    assert_eq!(unit(1.0, Units::Metric), "m");
    assert_eq!(unit(100.0, Units::Metric), "km");
    assert_eq!(unit(0.002, Units::Imperial), "in");
    assert_eq!(unit(0.05, Units::Imperial), "ft");
}

#[test]
fn there_is_no_bar_without_a_scale() {
    for ground in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(read_bar(60.0, ground, Units::Metric), None);
    }
}

#[test]
fn stretching_a_turned_bar_moves_its_numbers_along_it_only() {
    let mut insert = Insert::new(BAR_BLOCK, Vector3::new(10.0, 20.0, 0.0))
        .with_scale(60.0, 1.0, 1.0)
        .with_rotation(std::f64::consts::FRAC_PI_2);
    let mut end = document::entities::AttributeEntity::new("END".into(), String::new());
    // At the end of the bar, 3 to its left.
    end.set_position(Vector3::new(7.0, 80.0, 0.0));
    insert.attributes.push(end);
    stretch_bar(&mut insert, 30.0);
    assert_eq!(insert.x_scale(), 30.0);
    let at = insert.attributes[0].alignment_point;
    assert!(
        (at.x - 7.0).abs() < 1e-9 && (at.y - 50.0).abs() < 1e-9,
        "{at:?}"
    );
    assert_eq!(insert.attributes[0].insertion_point, at);
}

#[test]
fn a_mark_reads_back_as_it_was_written() {
    let mut document = Document::new();
    let insert = document
        .add_entity(EntityType::Insert(Box::new(Insert::new(BAR_BLOCK, Vector3::ZERO))))
        .unwrap();
    let title = Mark {
        viewport: Handle::new(0x2A),
        kind: Kind::Title,
    };
    let kind = Kind::Bar {
        units: Units::Imperial,
        target: 60.0,
        length: 48.0,
    };
    for mark in [title, Mark { kind, ..title }] {
        mark.write(&mut document, insert);
        let Some(EntityType::Insert(insert)) = document.get_entity(insert) else {
            panic!();
        };
        assert_eq!(Mark::of(insert), Some(mark));
    }
}

#[test]
fn a_long_name_is_cut_between_letters() {
    let name = "\u{e9}".repeat(200);
    let kept = clean_name(&name);
    assert_eq!(kept.len(), 254);
    assert_eq!(clean_name("  Plan  "), "Plan");
}

/// A viewport and a title that follows it.
fn drawing() -> (Document, Handle, Handle) {
    let mut document = Document::new();
    let viewport = document::entities::Viewport::new();
    let viewport = document
        .add_entity(EntityType::Viewport(Box::new(viewport)))
        .unwrap();
    let title = Insert::new(TITLE_BLOCK, Vector3::ZERO);
    let title = document.add_entity(EntityType::Insert(Box::new(title))).unwrap();
    let kind = Kind::Title;
    Mark { viewport, kind }.write(&mut document, title);
    (document, viewport, title)
}

fn followed(document: &Document, insert: Handle) -> Option<Handle> {
    match document.get_entity(insert) {
        Some(EntityType::Insert(insert)) => Mark::of(insert).map(|mark| mark.viewport),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_viewport_keeps_its_name_until_it_is_cleared() {
    let (mut document, viewport, _) = drawing();
    assert_eq!(viewport_name(&document, viewport), "");
    set_viewport_name(&mut document, viewport, " Ground floor ");
    assert_eq!(viewport_name(&document, viewport), "Ground floor");
    set_viewport_name(&mut document, viewport, " ");
    assert_eq!(viewport_name(&document, viewport), "");
}

#[test]
fn a_copy_follows_the_copy_of_its_viewport() {
    let (mut document, viewport, title) = drawing();
    let copy = Handle::new(0xABC);
    let alone = [(title, title)].into_iter().collect();
    remap_copies(&mut document, &alone, false);
    assert_eq!(followed(&document, title), Some(viewport));
    let both = [(title, title), (viewport, copy)].into_iter().collect();
    remap_copies(&mut document, &both, true);
    assert_eq!(followed(&document, title), Some(copy));
    remap_copies(&mut document, &alone, true);
    assert_eq!(followed(&document, title), None);
}

/// The X scale of the reference is the length of the bar, so the block has to
/// be one unit long, with its numbers at the start, the middle and the end.
#[test]
fn the_block_of_the_bar_is_one_unit_long() {
    let entities = bar_block();
    let mut filled = Vec::new();
    let mut numbers = Vec::new();
    for entity in &entities {
        match entity {
            EntityType::LwPolyline(outline) => {
                let corners: Vec<_> = outline
                    .vertices
                    .iter()
                    .map(|v| (v.location.x, v.location.y))
                    .collect();
                assert_eq!(corners, [(0.0, 0.0), (1.0, 0.0), (1.0, 2.0), (0.0, 2.0)]);
                assert!(outline.is_closed);
            }
            EntityType::Solid(solid) => {
                filled.push((solid.first_corner.x, solid.second_corner.x));
                assert_eq!(solid.fourth_corner.x, solid.second_corner.x);
                assert_eq!((solid.third_corner.y, solid.fourth_corner.y), (2.0, 2.0));
            }
            EntityType::AttributeDefinition(number) => {
                numbers.push((number.tag.as_str(), number.insertion_point.x));
                assert_eq!(number.insertion_point.y, 3.0);
                assert_eq!(number.horizontal_alignment, HorizontalAlignment::Center);
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(filled, [(0.0, 0.25), (0.5, 0.75)]);
    assert_eq!(numbers, [("START", 0.0), ("MIDDLE", 0.5), ("END", 1.0)]);
}

#[test]
fn an_attribute_is_found_by_its_tag_in_any_case() {
    let mut insert = Insert::new(TITLE_BLOCK, Vector3::ZERO);
    for entity in title_block() {
        if let EntityType::AttributeDefinition(definition) = entity {
            let one = document::entities::AttributeEntity::from_definition(&definition, None);
            insert.attributes.push(one);
        }
    }
    set_attribute(&mut insert, "scale", "1:50");
    assert_eq!(attribute_value(&insert, SCALE_TAG), Some("1:50"));
    assert_eq!(attribute_value(&insert, "title"), Some(""));
    assert_eq!(attribute_value(&insert, "OTHER"), None);
}

#[test]
fn a_bar_just_under_a_decade_goes_up_to_it() {
    assert_eq!(labels(95.0, 0.1, Units::Metric).1, ["0", "5", "10 m"]);
    assert_eq!(labels(95.0, 1.0, Units::Metric).1, ["0", "50", "100 m"]);
}

#[test]
fn an_imperial_bar_goes_to_feet_from_about_one_foot() {
    assert_eq!(labels(10.0, 0.0310, Units::Imperial).1[2], "1 ft");
    assert_eq!(labels(10.0, 0.0154, Units::Imperial).1[2], "6 in");
}

#[test]
fn a_bar_at_an_angle_moves_its_numbers_from_its_own_start() {
    let mut insert =
        Insert::new(BAR_BLOCK, Vector3::new(10.0, 20.0, 0.0)).with_scale(5.0, 1.0, 1.0);
    let (sin, cos) = (0.6f64, 0.8f64);
    insert.rotation = sin.atan2(cos);
    let mut end = document::entities::AttributeEntity::new("END".into(), "6 m".into());
    // At the end of the bar, and one unit to its left side.
    end.insertion_point = Vector3::new(10.0 + 4.0 - 0.6, 20.0 + 3.0 + 0.8, 0.0);
    end.alignment_point = end.insertion_point;
    insert.attributes.push(end);
    stretch_bar(&mut insert, 10.0);
    let at = insert.attributes[0].insertion_point;
    assert!((at.x - (10.0 + 8.0 - 0.6)).abs() < 1e-9, "{at:?}");
    assert!((at.y - (20.0 + 6.0 + 0.8)).abs() < 1e-9, "{at:?}");
    assert_eq!(insert.x_scale(), 10.0);
}
