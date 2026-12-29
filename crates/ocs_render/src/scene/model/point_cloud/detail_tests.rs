//! Views on a thinned cloud. Its file is made up: 128 m by 128 m flown in
//! strips of 8 m, with 16 points to the square metre, each at a height of its
//! own that says which one of the file it is.

use super::super::{release_unreferenced, *};
use super::*;
use document::objects::{ClassObject, PointCloudDefinition};

const POINTS: i32 = 16 * STRIP;
const STRIP: i32 = 8 * 128 * 16;

fn point(i: i32) -> las::TestPoint {
    let (strip, along, across) = (i / STRIP, i % STRIP / 128, i % 128);
    las::TestPoint {
        at: [strip * 8000 + across * 62, along * 1000 + across, i],
        rgb: [i % 251, i / 251 % 251, 7].map(|v| v as u16 * 256),
        class: (i % 7) as u8 + 2,
        ..Default::default()
    }
}

/// The colour that the file has for a point.
fn colour(i: i32) -> [u8; 4] {
    [(i % 251) as u8, (i / 251 % 251) as u8, 7, 255]
}

/// From above, on `half` metres to each side of a place.
fn above(center: [f64; 2], half: [f64; 2]) -> ViewFocus {
    ViewFocus {
        view: 1,
        center: [center[0], center[1], 0.0],
        right: [1.0, 0.0, 0.0],
        up: [0.0, 1.0, 0.0],
        half,
    }
}

/// Names the file in a drawing.
fn define(document: &mut Document, path: &Path) -> Handle {
    let definition = PointCloudDefinition {
        source_filename: path.to_string_lossy().into_owned(),
        is_loaded: true,
        ..Default::default()
    };
    let mut object = ClassObject::new(ClassObjectData::PointCloudDefinitionEx(definition));
    object.handle = document.allocate_handle();
    let handle = object.handle;
    document
        .objects
        .insert(handle, ObjectType::ClassObject(object));
    handle
}

/// A drawing with the yard, read with room for some of its points.
struct Site {
    path: PathBuf,
    document: Document,
    data: PointCloudExData,
    /// The clouds that are held are one set for all the tests.
    _held: std::sync::MutexGuard<'static, ()>,
}

impl Site {
    fn new(name: &str, most: usize) -> Self {
        let held = test_held_lock();
        let file = las::TestFile::new(2, 3, (0..POINTS).map(point).collect());
        let name = format!("detail-{name}");
        let path = match name.ends_with("laz") {
            true => file.write_compressed(&name),
            false => file.write(&name),
        };
        let mut document = Document::new();
        let definition = define(&mut document, &path);
        let data = PointCloudExData {
            class_version: 1,
            extents_min: Vector3::ZERO,
            extents_max: Vector3::ZERO,
            ucs_origin: Vector3::ZERO,
            ucs_x_direction: Vector3::new(1.0, 0.0, 0.0),
            ucs_y_direction: Vector3::new(0.0, 1.0, 0.0),
            ucs_z_direction: Vector3::new(0.0, 0.0, 1.0),
            locked: false,
            definition_handle: definition,
            reactor_handle: Handle::NULL,
            name: "yard".into(),
            show_intensity: false,
            show_cropping: true,
            hidden_scans: Vec::new(),
            hidden_regions: Vec::new(),
            stylization_type: 1,
            intensity_color_scheme: String::new(),
            current_color_scheme: String::new(),
            classification_color_scheme: String::new(),
            elevation_min: 0.0,
            elevation_max: 0.0,
            intensity_min: 0,
            intensity_max: 100,
            intensity_out_of_range_behavior: 1,
            elevation_out_of_range_behavior: 1,
            elevation_apply_to_fixed_range: false,
            intensity_as_gradient: true,
            elevation_as_gradient: false,
            croppings: Vec::new(),
        };
        test_hold_thinned(&path, most).expect("a cloud");
        Self {
            path,
            document,
            data,
            _held: held,
        }
    }

    fn set(&mut self, name: &str, value: i64) {
        crate::entities::drawing_vars::set_drawing_variable(
            &mut self.document,
            name,
            &value.to_string(),
        );
        assert_eq!(
            setting_value(&self.document, setting(name).expect(name)),
            value
        );
    }

    fn placed(&self, view: &ViewFocus) -> Arc<PlacedCloud> {
        placed(
            &self.document,
            &self.data,
            [255; 3],
            None,
            &hidden(&self.data),
            Some(view),
        )
        .expect("placed")
    }

    /// The points that a view has now, by their number in the file.
    fn has(&self, view: &ViewFocus) -> Vec<(i32, [u8; 4])> {
        self.numbered(&self.placed(view))
    }

    fn numbered(&self, placed: &PlacedCloud) -> Vec<(i32, [u8; 4])> {
        let number = |p: &PointInstance| {
            let at = [0, 1, 2].map(|k| f64::from(p.pos[k]) + f64::from(p.pos_low[k]));
            let up = Vector3::new(at[0], at[1], at[2]) - self.data.ucs_origin;
            let z = up.dot(&self.data.ucs_z_direction) / self.data.ucs_z_direction.length().powi(2);
            ((z * 1000.0).round() as i32, p.color)
        };
        let mut points: Vec<_> = placed.instances.iter().map(number).collect();
        points.sort_unstable();
        points
    }

    /// The same, once what the view asks for has come.
    fn shows(&self, view: &ViewFocus) -> Vec<(i32, [u8; 4])> {
        let _ = self.placed(view);
        settle();
        self.has(view)
    }

    /// The points of the file that lie in a view of the yard as it is, with
    /// their colours.
    fn there(view: &ViewFocus) -> Vec<(i32, [u8; 4])> {
        let inside = |i: &i32| {
            let at = point(*i).at.map(|v| f64::from(v) / 1000.0);
            (0..2).all(|k| (at[k] - view.center[k]).abs() <= view.half[k])
        };
        (0..POINTS).filter(inside).map(|i| (i, colour(i))).collect()
    }

    /// How many places are held for it.
    fn held(&self) -> usize {
        files()
            .by_path
            .get(&self.path)
            .map_or(0, |file| file.held.len())
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        release(&self.path);
        let _ = std::fs::remove_file(&self.path);
    }
}

fn within(points: &[(i32, [u8; 4])], view: &ViewFocus) -> Vec<(i32, [u8; 4])> {
    let there = Site::there(view);
    points
        .iter()
        .filter(|point| there.binary_search(point).is_ok())
        .copied()
        .collect()
}

/// A view close to the cloud shows every point that the file has there, in the
/// colours of the file, wherever the cloud is placed.
#[test]
fn a_close_view_shows_every_point_of_the_file() {
    for name in ["close.las", "close.laz"] {
        let mut site = Site::new(name, 131_072);
        let mut view = above([30.0, 40.0], [12.0, 9.0]);
        let there = Site::there(&view);
        let before = within(&site.has(&view), &view);
        assert!(
            before.iter().all(|(i, _)| i % 2 == 0),
            "{name}: the cloud has one of every two"
        );
        assert_eq!(within(&site.shows(&view), &view), there, "{name}");
        assert_eq!(
            before.len(),
            there.iter().filter(|(i, _)| i % 2 == 0).count()
        );
        // Nothing else comes, and the points are not placed again.
        let (one, other) = (site.placed(&view), site.placed(&view));
        assert!(Arc::ptr_eq(&one, &other), "{name}");
        assert_eq!(site.held(), 1, "{name}: the place of the view alone");

        // Turned, twice as large and at the coordinates of a survey.
        let (sin, cos) = 0.6f64.sin_cos();
        site.data.ucs_origin = Vector3::new(500_000.0, 6_900_000.0, 0.0);
        site.data.ucs_x_direction = Vector3::new(cos, sin, 0.0) * 2.0;
        site.data.ucs_y_direction = Vector3::new(-sin, cos, 0.0) * 2.0;
        site.data.ucs_z_direction = Vector3::new(0.0, 0.0, 2.0);
        let at = |x: f64, y: f64| {
            [
                500_000.0 + 2.0 * (cos * x - sin * y),
                6_900_000.0 + 2.0 * (sin * x + cos * y),
            ]
        };
        let far = above([100.0, 90.0], [3.0, 3.0]);
        let [x, y] = at(100.0, 90.0);
        view = above([x, y], [9.0, 9.0]);
        assert_eq!(
            within(&site.shows(&view), &far),
            Site::there(&far),
            "{name}: turned"
        );
        assert_eq!(site.held(), 2, "{name}: another place");
    }
}

/// The points of a view stay within the limit of the drawing, and a view with
/// no room for more than the cloud has asks for nothing.
#[test]
fn a_view_shows_no_more_points_than_it_has_room_for() {
    let mut site = Site::new("limit.las", 131_072);
    site.set("POINTCLOUDPOINTMAX", 1_000_000);
    let view = above([30.0, 40.0], [12.0, 9.0]);
    for (density, more) in [(1, false), (7, false), (10, true), (100, true)] {
        site.set("POINTCLOUDDENSITY", density);
        let limit = 10_000 * density as usize;
        let before = site.has(&view).len();
        settle();
        assert_eq!(site.held() > 0, more, "{density} %");
        let after = site.has(&view).len();
        assert!(
            before <= limit && after <= limit,
            "{density} %: {before}, {after}"
        );
        assert_eq!(
            after > before,
            density == 10,
            "{density} %: {before}, {after}"
        );
    }
    // The whole yard has room for all its points too.
    let all = site.shows(&above([64.0, 64.0], [70.0, 70.0]));
    assert!(
        all.iter().map(|(i, _)| *i).eq(0..POINTS),
        "{} points",
        all.len()
    );
}

/// With room for some more points a view has them evenly, and when it comes
/// closer it finds the others read.
#[test]
fn a_view_gets_as_many_more_as_it_has_room_for() {
    let mut site = Site::new("levels.las", 65_536);
    site.set("POINTCLOUDPOINTMAX", 1_000_000);
    site.set("POINTCLOUDDENSITY", 10);
    let view = above([30.0, 40.0], [12.0, 9.0]);
    let some = within(&site.shows(&view), &view);
    let there = Site::there(&view);
    let of_four = |points: &[(i32, [u8; 4])]| {
        let turns: std::collections::BTreeSet<_> = points.iter().map(|(i, _)| i % 4).collect();
        let quarters = points.len() as f64 * 4.0 / there.len() as f64;
        (quarters.round() as usize, turns.len())
    };
    assert_eq!(of_four(&some), (2, 2), "one more for each of the cloud");
    let kept = |site: &Site| {
        let files = files();
        files.by_path[&site.path]
            .held
            .values()
            .map(|held| Arc::as_ptr(&held.points) as usize)
            .collect::<Vec<_>>()
    };
    let read = kept(&site);
    site.set("POINTCLOUDDENSITY", 20);
    assert_eq!(within(&site.has(&view), &view), there);
    settle();
    assert_eq!(kept(&site), read, "nothing is read again");
}

/// The crops leave out the points read as they do those of the cloud, and only
/// the places they reach are read, however far the view is.
#[test]
fn crops_hold_for_the_points_read() {
    let mut site = Site::new("crop.las", 131_072);
    let corner = |x: f64, y: f64| Vector3::new(x, y, 0.0);
    let mut crop = PointCloudExCrop {
        crop_type: 1,
        inside: true,
        inverted: false,
        plane: Vector3::ZERO,
        x_direction: Vector3::new(1.0, 0.0, 0.0),
        y_direction: Vector3::new(0.0, 1.0, 0.0),
        points: vec![
            corner(20.03, 29.99),
            corner(23.97, 29.99),
            corner(23.97, 32.99),
            corner(20.03, 32.99),
        ],
    };
    let far = above([64.0, 64.0], [70.0, 70.0]);
    let inside = Site::there(&above([22.0, 31.49], [1.97, 1.5]));
    site.data.croppings = vec![crop.clone()];
    assert_eq!(site.shows(&far), inside);
    assert_eq!(site.held(), 1, "the place of the crop");
    // A circle has its centre and a point of it.
    let mut circle = crop.clone();
    (circle.crop_type, circle.points) = (3, vec![corner(100.0, 100.0), corner(103.0, 100.0)]);
    site.data.croppings = vec![circle];
    let round = |(i, _): &(i32, [u8; 4])| {
        let at = point(*i).at.map(|v| f64::from(v) / 1000.0);
        (at[0] - 100.0).hypot(at[1] - 100.0) <= 3.0
    };
    let circle: Vec<_> = Site::there(&far).into_iter().filter(round).collect();
    assert_eq!(site.shows(&far), circle);
    assert_eq!(site.held(), 2);
    // What is around the crop is in every place.
    crop.inverted = true;
    site.data.croppings = vec![crop];
    let around = site.shows(&far);
    assert_eq!(around.len(), POINTS as usize - inside.len());
    assert!(around
        .iter()
        .all(|point| inside.binary_search(point).is_err()));
}

/// The points read have the class that their file has. What was found for the
/// points of the cloud, by class or by distance, is not known of the others:
/// the view keeps to those of the cloud.
#[test]
fn what_was_found_for_the_cloud_keeps_to_its_points() {
    let mut site = Site::new("classes.las", 131_072);
    let view = above([30.0, 40.0], [12.0, 9.0]);
    let there = Site::there(&view);
    site.data.stylization_type = 6;
    let of_class = |class: u8| {
        let [r, g, b] = classes::color(class);
        [r, g, b, 255]
    };
    let in_view = |points: Vec<(i32, [u8; 4])>| -> Vec<(i32, [u8; 4])> {
        points
            .into_iter()
            .filter(|(i, _)| there.binary_search(&(*i, colour(*i))).is_ok())
            .collect()
    };
    let by_class: Vec<_> = there
        .iter()
        .map(|(i, _)| (*i, of_class((i % 7) as u8 + 2)))
        .collect();
    assert_eq!(in_view(site.shows(&view)), by_class);

    let count = cached(&site.path).expect("held").positions.len();
    let halves = |points: Vec<(i32, [u8; 4])>| in_view(points).iter().all(|(i, _)| i % 2 == 0);
    assert!(classes::set(&site.path, vec![6; count]));
    assert!(halves(site.shows(&view)), "found by class");
    // In its own colours the cloud shows them all again.
    site.data.stylization_type = 1;
    assert_eq!(in_view(site.shows(&view)), there);
    classes::clear(&site.path);
    let axes = [
        site.data.ucs_x_direction,
        site.data.ucs_y_direction,
        site.data.ucs_z_direction,
    ];
    let lie = measured::Lie::of(&site.data.ucs_origin, &axes);
    assert!(measured::set_colours(
        &site.path,
        lie,
        vec![0; count],
        vec![[9; 3]],
        1
    ));
    assert!(halves(site.shows(&view)), "coloured by distance");
    measured::clear_colours(&site.path);
}

/// A slice through a thinned cloud has every point that the file has there,
/// unless their colours are not known.
#[test]
fn a_slice_has_every_point_of_the_file() {
    for name in ["slice.las", "slice.laz"] {
        let mut site = Site::new(name, 65_536);
        let cloud = cached(&site.path).expect("held");
        let go = AtomicBool::new(false);
        let near = |low: [f64; 2], high: [f64; 2]| low[0] <= 70.5 && high[0] >= 69.5;
        let pick =
            |w: [f64; 3]| ((w[0] - 70.0).abs() <= 0.5).then(|| (w[2] * 1000.0).round() as i32);
        let slice = |site: &Site| {
            let view = CloudView::of(
                &site.document,
                &site.data,
                [255; 3],
                None,
                &hidden(&site.data),
            );
            let view = view.expect("the view");
            let mut all = view.points(&cloud, near, pick, &go).expect("points");
            let others = view
                .others(&cloud, near, pick, &go)
                .expect("nobody stopped it");
            let whole = others.is_some();
            all.extend(others.into_iter().flatten());
            all.sort_unstable();
            (
                whole,
                all.into_iter()
                    .map(|(i, [r, g, b])| (i, [r, g, b, 255]))
                    .collect::<Vec<_>>(),
            )
        };
        let there = Site::there(&above([70.0, 64.0], [0.5, 70.0]));
        assert_eq!(slice(&site), (true, there.clone()), "{name}");
        // Cropped as the cloud is.
        site.data.croppings = vec![PointCloudExCrop {
            crop_type: 1,
            inside: true,
            inverted: false,
            plane: Vector3::ZERO,
            x_direction: Vector3::new(1.0, 0.0, 0.0),
            y_direction: Vector3::new(0.0, 1.0, 0.0),
            points: [[60.0, 19.99], [80.0, 19.99], [80.0, 29.99], [60.0, 29.99]]
                .map(|[x, y]| Vector3::new(x, y, 0.0))
                .to_vec(),
        }];
        assert_eq!(
            slice(&site),
            (true, Site::there(&above([70.0, 24.99], [0.5, 5.0]))),
            "{name}"
        );
        site.data.croppings.clear();
        // By class, those of the file are known and those found here are not.
        site.data.stylization_type = 6;
        let numbers = |(whole, points): (bool, Vec<(i32, [u8; 4])>)| (whole, points.len());
        assert_eq!(numbers(slice(&site)), (true, there.len()));
        assert!(classes::set(&site.path, vec![6; cloud.positions.len()]));
        let of_cloud = there.iter().filter(|(i, _)| i % 4 == 0).count();
        assert_eq!(numbers(slice(&site)), (false, of_cloud), "{name}");
        classes::clear(&site.path);
        site.data.stylization_type = 1;
        site.data.hidden_regions = vec![0];
        assert_eq!(numbers(slice(&site)), (true, 0), "{name}: turned off");
        let view =
            CloudView::of(&site.document, &site.data, [255; 3], None, &[]).expect("the view");
        assert!(
            view.others(&cloud, near, pick, &AtomicBool::new(true))
                .is_none(),
            "{name}: stopped"
        );
    }
}

/// A view takes the points that it shows from a cloud as going over them one by
/// one does, and in that order: every n-th of those in view and of the others,
/// each counted apart.
#[test]
fn a_view_takes_every_nth_point_of_each_side() {
    let mut site = Site::new("nth.las", las::MOST_POINTS);
    site.set("POINTCLOUDPOINTMAX", 1_000_000);
    let cloud = cached(&site.path).expect("held");
    let view = above([30.0, 40.0], [12.0, 9.0]);
    let corners = [[10.0, 20.0], [100.0, 25.0], [90.0, 90.0], [15.0, 70.0]];
    let crop = |inverted| PointCloudExCrop {
        crop_type: 1,
        inside: true,
        inverted,
        plane: Vector3::ZERO,
        x_direction: Vector3::new(1.0, 0.0, 0.0),
        y_direction: Vector3::new(0.0, 1.0, 0.0),
        points: corners.map(|[x, y]| Vector3::new(x, y, 0.0)).to_vec(),
    };
    for (density, crops) in [
        (1, vec![]),
        (3, vec![]),
        (10, vec![]),
        (1, vec![crop(false)]),
        (4, vec![crop(true)]),
        (100, vec![crop(true)]),
    ] {
        site.set("POINTCLOUDDENSITY", density);
        site.data.croppings = crops;
        let side = |shown: bool| -> Vec<usize> {
            let chunks = cloud.chunks.iter().filter(|chunk| {
                let [low, high] = chunk.bounds;
                let meets = |k: usize| {
                    low[k] <= view.center[k] + view.half[k]
                        && high[k] >= view.center[k] - view.half[k]
                };
                (0..2).all(meets) == shown
            });
            let kept = |i: &usize| {
                site.data
                    .croppings
                    .iter()
                    .all(|crop| keeps(crop, &cloud.positions[*i]))
            };
            chunks
                .flat_map(|chunk| chunk.range.clone())
                .filter(kept)
                .collect()
        };
        let (inside, outside) = (side(true), side(false));
        let (in_step, out_step) =
            view_steps(inside.len(), outside.len(), 10_000 * density as usize);
        let mut taken: Vec<_> = inside
            .into_iter()
            .step_by(in_step)
            .chain(outside.into_iter().step_by(out_step))
            .collect();
        taken.sort_unstable();
        let level = |z: f64| (z * 1000.0).round() as i32;
        let taken: Vec<_> = spread(taken)
            .into_iter()
            .map(|i| level(cloud.positions[i][2]))
            .collect();
        let shown = site.placed(&view);
        let shown: Vec<_> = shown
            .instances
            .iter()
            .map(|p| level(f64::from(p.pos[2]) + f64::from(p.pos_low[2])))
            .collect();
        assert!(
            shown == taken,
            "{density} %, {} crops: {} and {}",
            site.data.croppings.len(),
            shown.len(),
            taken.len()
        );
    }
}

/// The scan of a cloud turned off shows nothing, and nothing is read for it.
#[test]
fn a_hidden_scan_is_not_read() {
    let mut site = Site::new("hidden.las", 131_072);
    site.data.hidden_regions = vec![0];
    assert!(site.shows(&above([30.0, 40.0], [12.0, 9.0])).is_empty());
    assert_eq!(site.held(), 0);
}

/// Each view has what it asked for, also when several ask at once.
#[test]
fn every_view_gets_its_places() {
    let site = Site::new("views.las", 131_072);
    let views: Vec<_> = [[30.0, 30.0], [100.0, 30.0], [30.0, 100.0], [100.0, 100.0]]
        .into_iter()
        .zip(1..)
        .map(|(center, view)| ViewFocus {
            view,
            ..above(center, [5.0, 5.0])
        })
        .collect();
    let shown: Vec<_> = views.iter().map(|view| site.placed(view)).collect();
    settle();
    assert_eq!(site.held(), 4);
    drop(shown);
    for view in &views {
        assert_eq!(within(&site.has(view), view), Site::there(view));
    }
}

fn wish(view: u64, places: &[u32], needs: u32, levels: u32) -> Wish {
    Wish {
        view,
        places: places.to_vec(),
        needs,
        levels,
        room: 0,
    }
}

/// A view that moves on leaves what it asked for, and the reading of it stops;
/// those of the other views go on.
#[test]
fn a_view_that_moves_on_leaves_what_it_asked_for() {
    let mut file = File::new(7);
    let this = file.serial;
    assert!(file.ask(wish(1, &[1, 2], 1, 3)), "a reading starts");
    let (first, stop) = file.next(this).expect("a wish");
    assert_eq!(first.places, [1, 2]);
    // A part of what is being read is on its way.
    assert!(!file.ask(wish(1, &[2], 3, 3)));
    assert!(!file.ask(wish(2, &[1], 2, 2)));
    assert!(!stop.load(Ordering::Relaxed) && file.waiting.is_empty());
    // Another view waits for its turn.
    assert!(!file.ask(wish(2, &[5], 1, 1)));
    assert!(!stop.load(Ordering::Relaxed));
    // The first one goes elsewhere, twice.
    assert!(!file.ask(wish(1, &[8], 1, 1)));
    assert!(stop.load(Ordering::Relaxed));
    assert!(!file.ask(wish(1, &[9], 1, 1)));
    let (next, stop) = file.next(this).expect("the last wish of the first view");
    assert_eq!((next.view, &next.places[..]), (1, &[9][..]));
    assert!(!stop.load(Ordering::Relaxed));
    let (next, _) = file.next(this).expect("the other view");
    assert_eq!((next.view, &next.places[..]), (2, &[5][..]));
    assert!(file.next(this).is_none());
    assert!(file.ask(wish(1, &[1], 1, 1)), "another reading starts");
    assert!(file.next(this + 1).is_none(), "the file is another now");
}

/// A file that cannot be read any more is tried once, and the view keeps the
/// points of its cloud.
#[test]
fn a_file_that_fails_is_not_asked_again() {
    let site = Site::new("fails.las", 131_072);
    let view = above([30.0, 40.0], [12.0, 9.0]);
    let modified = std::fs::metadata(&site.path)
        .and_then(|m| m.modified())
        .expect("the file");
    let file = std::fs::File::options()
        .write(true)
        .open(&site.path)
        .expect("the file");
    file.set_len(1000)
        .and_then(|()| file.set_modified(modified))
        .expect("cut short");
    drop(file);
    let before = site.has(&view);
    assert!(!before.is_empty());
    settle();
    assert_eq!(site.held(), 1, "that there is nothing is held");
    assert_eq!(site.has(&view), before);
    assert!(!files().by_path[&site.path].working);
}

/// The points that no view shows any more stay as far as the memory for them
/// goes, and those of a file go with its cloud.
#[test]
fn what_no_view_shows_goes_past_the_memory_for_it() {
    let mut site = Site::new("memory.las", 131_072);
    let views =
        [[30.0, 30.0], [100.0, 30.0], [30.0, 100.0]].map(|center| above(center, [5.0, 5.0]));
    // One place takes about 0.9 MB.
    site.set("POINTCLOUDCACHESIZE", 1);
    for view in &views {
        site.shows(view);
        assert_eq!(site.held(), 1);
    }
    let shown = site.placed(&views[2]);
    site.shows(&views[0]);
    assert_eq!(site.held(), 2, "one is still shown");
    drop(shown);
    site.set("POINTCLOUDCACHESIZE", 512);
    site.shows(&views[1]);
    site.shows(&views[2]);
    assert_eq!(site.held(), 3);
    release_unreferenced(|path| path != site.path);
    assert_eq!(site.held(), 0);
    test_hold_thinned(&site.path, 131_072).expect("a cloud");
    site.set("POINTCLOUDCACHESIZE", 0);
    let few = site.shows(&views[0]);
    assert_eq!(
        (site.held(), few.iter().all(|(i, _)| i % 2 == 0)),
        (0, true),
        "no memory for them"
    );
}

/// A picture that is drawn once, like that of a plot, has the points of a close
/// view from the start, and draws them all while the view on the screen moves.
#[test]
fn a_picture_drawn_once_waits_for_the_points() {
    use document::entities::{
        EntityCommon, ExtendedEntity, ExtendedEntityData, ViewportRenderMode,
    };
    let site = Site::new("picture.las", 131_072);
    let mut scene = crate::scene::Scene::new();
    let data = PointCloudExData {
        definition_handle: define(&mut scene.session.document, &site.path),
        ..site.data.clone()
    };
    scene.add_entity(document::EntityType::Extended(Box::new(ExtendedEntity {
        common: EntityCommon::new(),
        data: ExtendedEntityData::PointCloudEx(data),
    })));
    let view = above([30.0, 40.0], [12.0, 9.0]);
    {
        let mut camera = scene.view_state.camera.borrow_mut();
        camera.target = glam::DVec3::new(30.0, 40.0, 0.0);
        camera.rotation =
            crate::scene::view::camera::yaw_pitch_to_quat(0.0, std::f32::consts::FRAC_PI_2, 0.0);
        camera.distance = 9.0 / (camera.fov_y * 0.5).tan();
    }
    scene.epochs.camera_generation += 1;
    assert!(scene.navigating_lod());
    let later = iced::time::Instant::now() + std::time::Duration::from_secs(600);
    scene.view_state.nav_changed_at.set(Some(later));
    let size = iced::Size::new(800.0, 600.0);
    let mode = ViewportRenderMode::Wireframe3D;
    let picture =
        scene.build_offscreen_primitive(iced::Rectangle::with_size(size), mode, None, false);
    let [cloud] = &picture.viewports[0].point_clouds.clouds[..] else {
        panic!("one cloud")
    };
    assert_eq!(within(&site.numbered(cloud), &view), Site::there(&view));
    assert_eq!(
        picture.viewports[0].point_cloud_light[2], 1.0,
        "the share of them drawn"
    );
    assert!(scene.navigating_lod(), "the view on the screen still moves");
}
