use super::*;
use glam::DVec3;

fn mirror(p2: DVec3) -> EntityTransform {
    EntityTransform::Mirror {
        p1: DVec3::ZERO,
        p2,
        working_normal: DVec3::Z,
    }
}

fn text(scene: &mut Scene, rotation_deg: f64) -> Handle {
    let mut t = document::entities::Text::new();
    t.value = "ABC".to_string();
    t.rotation = rotation_deg.to_radians();
    scene.session.document.add_entity(EntityType::Text(Box::new(t))).unwrap()
}

fn orient(scene: &Scene, handle: Handle) -> (f64, i16) {
    match scene.session.document.get_entity(handle) {
        Some(EntityType::Text(t)) => (t.rotation.to_degrees(), t.generation_flags),
        other => panic!("expected a text, got {other:?}"),
    }
}

/// MIRRTEXT on: rotation and group 71 as AutoCAD writes them, for a
/// vertical, horizontal and sloped axis through the origin.
#[test]
fn mirrtext_on_matches_autocad() {
    let cases = [
        (DVec3::Y, 0.0, 0.0),
        (DVec3::Y, 30.0, 330.0),
        (DVec3::X, 0.0, 180.0),
        (DVec3::X, 30.0, 150.0),
        (DVec3::new(1.0, 1.0, 0.0), 0.0, 270.0),
        (DVec3::new(2.0, 1.0, 0.0), 90.0, 143.130),
    ];
    for (axis, rotation, expected) in cases {
        let mut scene = Scene::new();
        scene.session.document.header.mirror_text = true;
        let moved = text(&mut scene, rotation);
        scene.transform_entities(&[moved], &mirror(axis));
        let source = text(&mut scene, rotation);
        let copy = scene.copy_entities(&[source], &mirror(axis))[0];
        for handle in [moved, copy] {
            let (got, flags) = orient(&scene, handle);
            assert!(
                (got - expected).abs() < 1e-3,
                "rot {rotation} about {axis:?}: got {got}, AutoCAD {expected}"
            );
            assert_eq!(
                flags, 2,
                "rot {rotation} about {axis:?}: only backward is set"
            );
        }
    }
}

/// What a level text draws: left, bottom, right and top.
fn ink_box(t: &document::entities::Text, scene: &Scene) -> [f64; 4] {
    let document = &scene.session.document;
    let line = crate::entities::text::text_run_placement_at_scale(t, document, 1.0);
    // A turned text goes back along its line and down from it.
    let turn = (line.rotation as f64).cos().signum();
    let along = turn * f64::from(line.width_factor.signum());
    let [left, bottom, right, top] = line.line.ink.map(f64::from);
    let [x, y] = line.origin;
    let (a, b) = (x + along * left, x + along * right);
    let (c, d) = (y + turn * bottom, y + turn * top);
    [a.min(b), c.min(d), a.max(b), c.max(d)]
}

/// The text `source` is mirrored into about `axis` with MIRRTEXT off.
fn mirrored(
    source: document::entities::Text,
    axis: DVec3,
) -> (Scene, document::entities::Text) {
    let mut scene = Scene::new();
    scene.session.document.header.mirror_text = false;
    let source = scene.session.document.add_entity(EntityType::Text(Box::new(source))).unwrap();
    let copy = scene.copy_entities(&[source], &mirror(axis))[0];
    let Some(EntityType::Text(copy)) = scene.session.document.get_entity(copy) else {
        panic!("expected a text");
    };
    let copy = copy.clone();
    (scene, *copy)
}

fn assert_near(got: [f64; 4], want: [f64; 4], case: &str) {
    let near = got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-4);
    assert!(near, "{case}: got {got:?}, want {want:?}");
}

/// MIRRTEXT off: a text reads as it did, its ink in the mirror image of its
/// box, whichever point it is justified by. A backward one runs the other
/// way from its start and an upside down one hangs from it. (Measured.)
#[test]
fn mirrtext_off_keeps_a_text_in_its_mirrored_box() {
    use document::entities::{TextHorizontalAlignment as HA, TextVerticalAlignment as VA};
    let justifications = [
        (HA::Left, VA::Baseline),
        (HA::Left, VA::Top),
        (HA::Center, VA::Baseline),
        (HA::Center, VA::Middle),
        (HA::Right, VA::Bottom),
        (HA::Middle, VA::Baseline),
    ];
    for (horizontal, vertical) in justifications {
        for (axis, flags) in [DVec3::Y, DVec3::X].into_iter().flat_map(|a| [0, 2, 4, 6].map(|f| (a, f))) {
            let mut t = document::entities::Text::new();
            t.value = "Ag C".to_string();
            t.insertion_point = document::types::Vector3::new(10.0, 5.0, 0.0);
            if (horizontal, vertical) != (HA::Left, VA::Baseline) {
                t.alignment_point = Some(t.insertion_point);
            }
            (t.horizontal_alignment, t.vertical_alignment) = (horizontal, vertical);
            t.generation_flags = flags;
            let (scene, copy) = mirrored(t.clone(), axis);
            let [left, bottom, right, top] = ink_box(&t, &scene);
            let want = match axis {
                DVec3::Y => [-right, bottom, -left, top],
                _ => [left, -top, right, -bottom],
            };
            let case = format!("{horizontal:?} {vertical:?}, flags {flags}, about {axis:?}");
            assert_near(ink_box(&copy, &scene), want, &case);
            assert!(copy.rotation.sin().abs() < 1e-9 && copy.rotation.cos() > 0.0, "{case}");
            assert_eq!(copy.generation_flags, flags, "{case}");
        }
    }
}

/// The two ends of a text that runs between two points, or ends at one,
/// change places when it turns back to be read (measured).
#[test]
fn mirrtext_off_swaps_the_ends_of_a_text() {
    use document::entities::TextHorizontalAlignment as HA;
    for horizontal in [HA::Right, HA::Aligned, HA::Fit] {
        let mut t = document::entities::Text::new();
        t.value = "ABC".to_string();
        t.insertion_point = document::types::Vector3::new(40.0, 20.0, 0.0);
        t.alignment_point = Some(document::types::Vector3::new(70.0, 20.0, 0.0));
        t.horizontal_alignment = horizontal;
        let start = {
            let scene = Scene::new();
            let line = crate::entities::text::text_run_placement_at_scale(&t, &scene.session.document, 1.0);
            line.origin
        };
        let (_, copy) = mirrored(t, DVec3::Y);
        let end = copy.alignment_point.expect("its second point");
        let ends = [copy.insertion_point.x, copy.insertion_point.y, end.x, end.y];
        assert_near(ends, [-70.0, 20.0, -start[0], 20.0], &format!("{horizontal:?}"));
    }
}

/// A text that is read upside down goes on so, and a paragraph and a leader
/// with a text do as a line of text does (measured).
#[test]
fn mirrtext_off_keeps_a_text_as_upright_as_it_was() {
    for (rotation, axis, want) in [
        (120.0, DVec3::Y, 240.0),
        (120.0, DVec3::X, 240.0),
        (91.0, DVec3::X, 269.0),
        (90.0, DVec3::X, 90.0),
        (180.0, DVec3::Y, 180.0),
        (30.0, DVec3::Y, 330.0),
    ] {
        let mut t = document::entities::Text::new();
        t.value = "ABC".to_string();
        t.rotation = f64::to_radians(rotation);
        let (_, copy) = mirrored(t, axis);
        let got = copy.rotation.to_degrees().rem_euclid(360.0);
        assert!((got - want).abs() < 1e-6, "{rotation} about {axis:?}: {got}");

        let mut scene = Scene::new();
        scene.session.document.header.mirror_text = false;
        let mut paragraph = document::entities::MText::with_value("ABC", Default::default());
        paragraph.rotation = f64::to_radians(rotation);
        let paragraph = scene
            .session
            .document
            .add_entity(EntityType::MText(Box::new(paragraph)))
            .unwrap();
        let mut leader = document::entities::Leader::default();
        let (sin, cos) = f64::to_radians(rotation).sin_cos();
        leader.horizontal_direction = document::types::Vector3::new(cos, sin, 0.0);
        leader.annotation_handle = paragraph;
        let leader = scene.session.document.add_entity(EntityType::Leader(Box::new(leader))).unwrap();
        scene.transform_entities(&[paragraph, leader], &mirror(axis));
        let got = match scene.session.document.get_entity(paragraph) {
            Some(EntityType::MText(m)) => m.rotation.to_degrees().rem_euclid(360.0),
            _ => panic!("expected a paragraph"),
        };
        assert!((got - want).abs() < 1e-6, "paragraph {rotation} about {axis:?}: {got}");
        let got = match scene.session.document.get_entity(leader) {
            Some(EntityType::Leader(l)) => {
                let along = l.horizontal_direction;
                along.y.atan2(along.x).to_degrees().rem_euclid(360.0)
            }
            _ => panic!("expected a leader"),
        };
        assert!((got - want).abs() < 1e-6, "leader {rotation} about {axis:?}: {got}");
    }
}

/// A paragraph in an attribute is what the attribute shows: it is kept
/// readable as one of its own.
#[test]
fn mirrtext_off_turns_the_paragraph_of_an_attribute() {
    use document::entities::attribute_definition::MTextFlag;
    use document::entities::AttachmentPoint;
    let mut a = document::entities::AttributeEntity::new("NOTE".into(), "A\\PB".into());
    a.is_multiline = true;
    a.mtext_flag = MTextFlag::MultiLine;
    let at = document::types::Vector3::new(10.0, 5.0, 0.0);
    a.insertion_point = at;
    a.embedded_mtext = Some(Box::new(document::entities::MText::with_value("A\\PB", at)));
    let mut scene = Scene::new();
    scene.session.document.header.mirror_text = false;
    let source = scene.session.document.add_entity(EntityType::AttributeEntity(Box::new(a))).unwrap();
    let copy = scene.copy_entities(&[source], &mirror(DVec3::Y))[0];
    let Some(EntityType::AttributeEntity(a)) = scene.session.document.get_entity(copy) else {
        panic!("expected an attribute");
    };
    let m = a.embedded_mtext.as_ref().expect("its paragraph");
    assert_eq!(m.attachment_point, AttachmentPoint::TopRight);
    assert!((m.insertion_point.x + 10.0).abs() < 1e-9);
    for rotation in [a.rotation, m.rotation] {
        assert!(rotation.sin().abs() < 1e-9 && rotation.cos() > 0.0, "{rotation}");
    }
}
