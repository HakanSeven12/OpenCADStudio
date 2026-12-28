//! The plane of a paragraph. Its place, the direction it reads in and the normal
//! of its plane are stored as those of the drawing. In the object coordinates of
//! that normal it lies level, and there it is laid out, edited, mirrored and
//! exploded as any other (measured).

use document::entities::MText;
use document::types::Vector3;
use glam::DVec3;

use crate::entities::multileader_plane::{dvec, vector};
use crate::entities::transform::WorkingPlane;

/// The direction a paragraph reads in. The angle counts where it is no longer the
/// one of the stored direction, seen from above.
pub fn reading_direction(t: &MText) -> Vector3 {
    let (sin, cos) = t.rotation.sin_cos();
    t.dwg_x_direction
        .filter(|along| {
            let length = along.x.hypot(along.y);
            // One that runs up or down has no angle from above.
            length <= 1e-12
                || (along.x * cos + along.y * sin > 0.0
                    && (along.x * sin - along.y * cos).abs() <= 1e-9 * length)
        })
        .unwrap_or(Vector3::new(cos, sin, 0.0))
}

/// The object coordinates of a paragraph that does not lie level.
pub fn own_plane(t: &MText) -> Option<WorkingPlane> {
    Some(WorkingPlane::of_normal(dvec(t.normal))).filter(|plane| !plane.is_identity())
}

/// The angle a paragraph reads at, in its object coordinates.
pub fn reading_angle(t: &MText) -> f64 {
    own_plane(t).map_or(t.rotation, |plane| {
        let along = plane.vector_to_local(dvec(reading_direction(t)));
        along.y.atan2(along.x)
    })
}

/// The directions in the drawing along the lines of a paragraph and up from them.
pub fn reading_axes(t: &MText) -> [DVec3; 2] {
    let plane = own_plane(t).unwrap_or_default();
    let (sin, cos) = reading_angle(t).sin_cos();
    [plane.x * cos + plane.y * sin, plane.y * cos - plane.x * sin]
}

/// A paragraph that does not lie level in its object coordinates, where it does,
/// and those coordinates.
pub fn leveled(t: &MText) -> Option<(MText, WorkingPlane)> {
    let plane = own_plane(t)?;
    let mut level = t.clone();
    level.insertion_point = vector(plane.to_local(dvec(t.insertion_point)));
    level.rotation = reading_angle(t);
    level.dwg_x_direction = None;
    level.normal = Vector3::UNIT_Z;
    Some((level, plane))
}

/// Take a paragraph laid out level in `plane` to the drawing.
pub fn stand_up(t: &mut MText, plane: WorkingPlane) {
    let (sin, cos) = t.rotation.sin_cos();
    let along = plane.vector_to_world(DVec3::new(cos, sin, 0.0));
    t.insertion_point = vector(plane.to_world(dvec(t.insertion_point)));
    t.normal = vector(plane.z);
    read_along(t, along);
}

/// Store the direction a paragraph reads in. A file keeps it only while the angle is
/// exactly the one it has from above, and one that runs up or down has none: what
/// rounding leaves of it across the drawing would be read as an angle.
pub fn read_along(t: &mut MText, along: DVec3) {
    let along = match along.x.hypot(along.y) > 1e-12 {
        true => along,
        false => DVec3::new(0.0, 0.0, along.z.signum()),
    };
    t.rotation = along.y.atan2(along.x);
    t.dwg_x_direction = Some(vector(along));
}

/// Change a paragraph in its object coordinates, where it lies level, and leave it
/// in its plane.
pub fn on_the_level<R>(t: &mut MText, change: impl FnOnce(&mut MText) -> R) -> R {
    let Some((mut level, plane)) = leveled(t) else {
        return change(t);
    };
    let (at, angle) = (level.insertion_point, level.rotation);
    let result = change(&mut level);
    let (stays, reads_on) = (level.insertion_point == at, level.rotation == angle);
    stand_up(&mut level, plane);
    if stays {
        level.insertion_point = t.insertion_point;
    }
    if reads_on {
        (level.rotation, level.dwg_x_direction) = (t.rotation, t.dwg_x_direction);
    }
    level.normal = t.normal;
    *t = level;
    result
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::entities::dispatch;
    use crate::entities::object::{GripApply, GripMenuAction, PropValue};
    use crate::entities::traits::{Grippable, PropertyEditable};
    use crate::entities::transform::{
        capture_text_orient, mirror_true_text_flags, restore_text_orient, EntityTransform,
    };
    use document::entities::AttachmentPoint as AP;
    use document::{Document, EntityType};

    /// The faces of a cube seen isometrically, the plane that faces that view, one
    /// turned upright, one tilted, a level one read from below and one turned on the
    /// level.
    const PLANES: [([f64; 3], [f64; 3]); 7] = [
        ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
        ([1.0, -1.0, 0.0], [1.0, 1.0, 2.0]),
        ([0.0, 0.0, 1.0], [-1.0, 0.0, 0.0]),
        ([1.0, 0.0, 0.0], [0.0, 0.8, 0.6]),
        ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.6, 0.8, 0.0], [-0.8, 0.6, 0.0]),
    ];

    fn planes() -> impl Iterator<Item = WorkingPlane> {
        let from = DVec3::new(100.0, 50.0, 25.0);
        PLANES.into_iter().map(move |(x, y)| WorkingPlane::new(from, x.into(), y.into()))
    }

    /// A paragraph in a box 20 wide and 10 high, two units along and three up.
    fn paragraph() -> MText {
        let mut text = MText::with_value("A paragraph\\Pof two lines", Vector3::new(2.0, 3.0, 0.0));
        text.height = 2.0;
        text.rectangle_width = 20.0;
        text.rectangle_height = Some(10.0);
        text.rotation = 0.3;
        text
    }

    /// `text` as MTEXT leaves it when the working plane is `plane`.
    fn placed(text: &MText, plane: WorkingPlane) -> MText {
        match plane.place_entity(EntityType::MText(Box::new(text.clone()))) {
            EntityType::MText(text) => *text,
            _ => panic!("still a paragraph"),
        }
    }

    #[track_caller]
    fn assert_same(got: &MText, want: &MText, what: &str) {
        let near = |a: Vector3, b: Vector3| dvec(a).distance(dvec(b)) < 1e-6;
        assert!(near(got.insertion_point, want.insertion_point), "{what}: {got:?}");
        assert!(near(got.normal, want.normal), "{what}: {got:?}");
        assert!(near(reading_direction(got), reading_direction(want)), "{what}: {got:?}");
        assert_eq!(got.attachment_point, want.attachment_point, "{what}");
        let sizes = |t: &MText| {
            let columns = &t.column_data;
            [t.height, t.rectangle_width, t.rectangle_height.unwrap_or(0.0), columns.width, columns.gutter]
        };
        for (got, want) in sizes(got).into_iter().zip(sizes(want)) {
            assert!((got - want).abs() < 1e-6, "{what}: {got} is not {want}");
        }
    }

    /// An edit does in a plane what it does on the level: what it leaves there is
    /// what it leaves here, taken to the plane.
    #[rstest]
    fn an_edit_keeps_a_paragraph_in_its_plane(
        #[values("place", "width", "height", "column", "gutter", "angle", "turn", "own angle")]
        edit: &str,
    ) {
        for plane in planes() {
            // An angle goes by the object coordinates, which the working plane can
            // stand turned in.
            let turned = !WorkingPlane::of_normal(plane.z).x.abs_diff_eq(plane.x, 1e-9);
            if turned && matches!(edit, "angle" | "turn") {
                continue;
            }
            let edited = |mut text: MText, plane: WorkingPlane| {
                let at = |x, y| GripApply::Absolute(plane.to_world(DVec3::new(x, y, 0.0)));
                match edit {
                    "place" => text.apply_grip(0, at(7.0, -4.0)),
                    "width" => text.apply_grip(1, at(30.0, 12.0)),
                    "height" => text.apply_grip(2, at(5.0, -12.0)),
                    "column" => text.apply_grip(3, at(12.0, 6.0)),
                    "gutter" => text.apply_grip(4, at(16.0, 7.0)),
                    "angle" => text.apply_geom_prop("rotation", "30"),
                    "turn" => text.apply_grip_menu_value(0, GripMenuAction::RotateText, 200.0),
                    _ => on_the_level(&mut text, |level| level.rotation += 0.5),
                }
                text
            };
            let mut level = paragraph();
            if matches!(edit, "column" | "gutter") {
                level.column_data.column_type = 1;
                level.column_data.column_count = 2;
                level.column_data.width = 8.0;
                level.column_data.gutter = 2.0;
            }
            let want = placed(&edited(level.clone(), WorkingPlane::default()), plane);
            let got = edited(placed(&level, plane), plane);
            assert_same(&got, &want, &format!("{edit} in {}", plane.z));
        }
    }

    /// Its grips stand on its box there, and the palette shows its angle in it.
    #[test]
    fn a_paragraph_in_a_plane_has_the_grips_and_the_angle_of_a_level_one() {
        let level = paragraph();
        let angle = |text: &MText| {
            let rows = text.geometry_properties(&[]).into_iter().flat_map(|section| section.props);
            let rotation = rows.filter(|row| row.field == "rotation").map(|row| row.value).next();
            match rotation {
                Some(PropValue::EditNumber(value, _)) => value,
                other => panic!("{:?}", other.is_some()),
            }
        };
        for plane in planes() {
            let stood = placed(&level, plane);
            if WorkingPlane::of_normal(plane.z).x.abs_diff_eq(plane.x, 1e-9) {
                assert_eq!(angle(&stood), angle(&level), "{}", plane.z);
            }
            let (want, got) = (level.grips(), stood.grips());
            assert_eq!((want.len(), got.len()), (3, 3));
            for (want, got) in want.iter().zip(&got) {
                assert!(got.world.distance(plane.to_world(want.world)) < 1e-6, "{}", plane.z);
                let way = want.dir.map(|along| plane.vector_to_world(along));
                assert_eq!(got.dir.is_some(), way.is_some());
                assert!(got.dir.zip(way).is_none_or(|(a, b)| a.distance(b) < 1e-6));
            }
        }
    }

    const X: [f64; 3] = [1.0, 0.0, 0.0];
    const Y: [f64; 3] = [0.0, 1.0, 0.0];
    const Z: [f64; 3] = [0.0, 0.0, 1.0];
    const BACK: [f64; 3] = [-1.0, 0.0, 0.0];
    const TOWARDS: [f64; 3] = [0.0, -1.0, 0.0];
    const DOWN: [f64; 3] = [0.0, 0.0, -1.0];

    /// What a mirror leaves of a paragraph hung from its top left: with MIRRTEXT
    /// off one to read, in the box its image takes, and with it on that image, as
    /// its normal turns round (measured). It is mirrored about a line through the
    /// drawing's origin, in the working plane of the normal given.
    #[rstest]
    #[case::level_left_and_right((X, Y), (Y, Z), (Z, X, AP::TopRight), (DOWN, BACK))]
    #[case::level_up_and_down((X, Y), (X, Z), (Z, X, AP::BottomLeft), (DOWN, X))]
    #[case::level_from_below((X, Y), (X, Y), (DOWN, BACK, AP::TopRight), (Z, X))]
    #[case::front_left_and_right((X, Z), (Y, Z), (TOWARDS, X, AP::TopRight), (Y, BACK))]
    #[case::front_to_the_back((X, Z), (X, Z), (Y, BACK, AP::TopRight), (TOWARDS, X))]
    #[case::front_up_and_down((X, Z), (X, Y), (TOWARDS, X, AP::BottomLeft), (Y, X))]
    #[case::front_in_its_own_plane((X, Z), (Z, TOWARDS), (TOWARDS, X, AP::TopRight), (Y, BACK))]
    #[case::left_to_the_right((TOWARDS, Z), (Y, Z), (X, Y, AP::TopRight), (BACK, TOWARDS))]
    #[case::left_front_and_back((TOWARDS, Z), (X, Z), (BACK, TOWARDS, AP::TopRight), (X, Y))]
    #[case::left_up_and_down((TOWARDS, Z), (X, Y), (BACK, TOWARDS, AP::BottomLeft), (X, TOWARDS))]
    #[case::seen_from_below((BACK, Y), (Y, Z), (DOWN, BACK, AP::TopRight), (Z, X))]
    fn a_mirrored_paragraph_is_read_in_its_plane(
        #[case] (x, y): ([f64; 3], [f64; 3]),
        #[case] (line, working_normal): ([f64; 3], [f64; 3]),
        #[case] read: ([f64; 3], [f64; 3], AP),
        #[case] mirrored: ([f64; 3], [f64; 3]),
    ) {
        let plane = WorkingPlane::new(DVec3::ZERO, x.into(), y.into());
        let mut level = paragraph();
        level.rotation = 0.0;
        let text = EntityType::MText(Box::new(placed(&level, plane)));
        let (line, working_normal) = (DVec3::from(line), DVec3::from(working_normal));
        let mirror = EntityTransform::Mirror { p1: DVec3::ZERO, p2: line, working_normal };
        let across = line.cross(working_normal);
        let from = plane.to_world(DVec3::new(2.0, 3.0, 0.0));
        let at = from - across * (2.0 * from.dot(across));
        let orient = capture_text_orient(&text, &Document::new()).expect("a paragraph");
        for mirrtext in [false, true] {
            let mut copy = text.clone();
            dispatch::apply_transform(&mut copy, &mirror);
            let (normal, along, corner) = match mirrtext {
                true => {
                    mirror_true_text_flags(&mut copy);
                    (mirrored.0, mirrored.1, AP::TopLeft)
                }
                false => {
                    restore_text_orient(&mut copy, &orient, &mirror);
                    read
                }
            };
            let EntityType::MText(copy) = copy else {
                panic!("still a paragraph")
            };
            for (got, want) in [
                (dvec(copy.insertion_point), at),
                (dvec(copy.normal), normal.into()),
                (dvec(reading_direction(&copy)), along.into()),
            ] {
                assert!(got.distance(want) < 1e-9, "MIRRTEXT {mirrtext}: {got} is not {want}");
            }
            assert_eq!(copy.attachment_point, corner, "MIRRTEXT {mirrtext}");
            // A file keeps the direction it finds, or drops it where the angle differs.
            let angle = copy.dwg_x_direction.map_or(copy.rotation, |along| along.y.atan2(along.x));
            assert_eq!(angle, copy.rotation, "MIRRTEXT {mirrtext}");
        }
    }

    /// A file keeps the direction of a paragraph where its angle is exactly the one that
    /// has from above. One that runs up has none, whatever rounding leaves.
    #[test]
    fn a_paragraph_that_runs_up_a_wall_is_stored_without_an_angle() {
        let kept = |text: &MText| {
            let along = text.dwg_x_direction.expect("a direction");
            assert_eq!([along.x, along.y, text.rotation], [0.0; 3], "{along:?}");
            assert!((along.z.abs() - 1.0).abs() < 1e-12, "{along:?}");
        };
        for plane in planes().filter(|plane| plane.z.z.abs() < 1e-9) {
            for degrees in ["90", "270"] {
                let mut text = placed(&paragraph(), plane);
                text.apply_geom_prop("rotation", degrees);
                kept(&text);
            }
        }
        let mut text = placed(&paragraph(), WorkingPlane::default());
        text.apply_geom_prop("rotation", "0");
        let up = EntityTransform::Rotate {
            center: DVec3::ZERO,
            axis: DVec3::Y,
            angle_rad: -std::f64::consts::FRAC_PI_2,
        };
        let mut text = EntityType::MText(Box::new(text));
        dispatch::apply_transform(&mut text, &up);
        let EntityType::MText(text) = text else {
            panic!("still a paragraph")
        };
        kept(&text);
    }

    /// The angle counts once it is no longer that of the stored direction; one that
    /// runs up has no angle from above.
    #[test]
    fn a_paragraph_reads_along_its_direction_or_at_its_angle() {
        let along = |rotation: f64, direction: Option<[f64; 3]>| {
            let mut text = paragraph();
            text.rotation = rotation;
            text.dwg_x_direction = direction.map(|[x, y, z]| Vector3::new(x, y, z));
            dvec(reading_direction(&text))
        };
        let quarter = std::f64::consts::FRAC_PI_2;
        assert!(along(quarter, None).distance(DVec3::Y) < 1e-9);
        assert!(along(0.0, Some([0.6, 0.0, 0.8])).distance(DVec3::new(0.6, 0.0, 0.8)) < 1e-9);
        assert!(along(quarter, Some([0.6, 0.0, 0.8])).distance(DVec3::Y) < 1e-9);
        assert!(along(0.0, Some([0.0, 0.0, 1.0])).distance(DVec3::Z) < 1e-9);
        assert!(along(0.0, Some([-1.0, 0.0, 0.0])).distance(DVec3::X) < 1e-9);
    }
}
