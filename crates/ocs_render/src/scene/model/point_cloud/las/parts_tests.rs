//! What a cloud leaves out of its file comes back for the places asked for.
//! Every file is made up, and read with room for few of its points.

use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::sync::atomic::AtomicBool;

use super::super::test_support::{compressed, Cut};
use super::super::{read, Cloud, TestFile, TestPoint, MOST_POINTS};
use super::{Parts, Rest};

static GO: AtomicBool = AtomicBool::new(false);

/// A field of 100 m by 100 m, flown in strips of 5 m with 5 points to the
/// square metre. The height of a point says which one of the file it is.
fn field(version: u8, format: u8) -> TestFile {
    let point = |i: i32| {
        let (strip, along, across) = (i / 2500, i % 2500 / 25, i % 25 / 5);
        TestPoint {
            at: [strip * 5000 + across * 1000, along * 1000, i],
            rgb: [i as u16, (i >> 4) as u16, 65535],
            intensity: (i % 5000) as u16,
            class: (i % 29) as u8 + 2,
            withheld: i % 97 == 5,
        }
    };
    let mut file = TestFile::new(version, format, (0..50_000).map(point).collect());
    file.offset = [500_000.0, 6_900_000.0, 0.0];
    file
}

/// 128 m by 128 m in strips of 8 m, with 16 points to the square metre: enough
/// for a cloud in four places with half of them.
fn yard(version: u8, format: u8) -> TestFile {
    const STRIP: i32 = 8 * 128 * 16;
    let point = |i: i32| {
        let (strip, along, across) = (i / STRIP, i % STRIP / 128, i % 128);
        TestPoint {
            at: [strip * 8000 + across * 62, along * 1000 + across, i],
            ..Default::default()
        }
    };
    TestFile::new(version, format, (0..16 * STRIP).map(point).collect())
}

fn cloud(bytes: &[u8], most: usize) -> Cloud {
    read(&mut Cursor::new(bytes), most).expect("a cloud")
}

fn everywhere(parts: &Parts) -> Vec<u32> {
    parts.places(|_| true)
}

fn bounds(parts: &Parts, place: u32) -> [[f64; 3]; 2] {
    parts.index.places[place as usize].bounds
}

fn rest(parts: &Parts, bytes: &[u8], places: &[u32], levels: u32) -> Vec<Rest> {
    let read = parts.read(&mut Cursor::new(bytes), places, levels, &GO);
    read.expect("reads").expect("nobody stopped it")
}

/// Which point of the file each one is, by its height in millimetres.
fn numbers(positions: &[[f64; 3]]) -> Vec<i32> {
    let mut numbers: Vec<_> = positions
        .iter()
        .map(|p| (p[2] * 1000.0).round() as i32)
        .collect();
    numbers.sort_unstable();
    numbers
}

/// A point with all it carries but its intensity.
type Point = (i32, [u64; 3], Option<[u8; 3]>, u8);

fn points(positions: &[[f64; 3]], colors: &[[u8; 3]], classes: &[u8]) -> Vec<Point> {
    let point = |(i, p): (usize, &[f64; 3])| {
        let number = (p[2] * 1000.0).round() as i32;
        (
            number,
            p.map(f64::to_bits),
            colors.get(i).copied(),
            classes[i],
        )
    };
    positions.iter().enumerate().map(point).collect()
}

/// The cloud and its rest are the whole file, each point once, as if there had
/// been room for all of them.
#[test]
fn the_rest_of_a_cloud_is_what_it_left_out() {
    for (version, format) in [(2, 1), (2, 3), (4, 6), (4, 7)] {
        let las = field(version, format).bytes();
        let whole = cloud(&las, MOST_POINTS);
        assert!(whole.parts.is_none(), "nothing was left out");
        let mut all = points(&whole.positions, &whole.colors, &whole.classes);
        all.sort_unstable();
        // As it is, and in chunks of one size and of their own.
        let own = [20_000, 1, 7_999, 22_000];
        let kinds = [
            las.clone(),
            compressed(&las, Cut::Every(3000)),
            compressed(&las, Cut::Into(&own)),
        ];
        for (kind, bytes) in kinds.iter().enumerate() {
            for most in [25_000, 7000, 300] {
                let which = format!("format {format}, kind {kind}, {most} at most");
                let some = cloud(bytes, most);
                let parts = some.parts.as_ref().expect(&which);
                assert_eq!(u64::from(parts.levels()) + 1, some.step, "{which}");
                let mut both = points(&some.positions, &some.colors, &some.classes);
                for rest in rest(parts, bytes, &everywhere(parts), parts.levels()) {
                    both.extend(points(&rest.positions, &rest.colors, &rest.classes));
                }
                both.sort_unstable();
                assert!(both == all, "{which}: {} of {}", both.len(), all.len());
            }
        }
    }
}

/// A place has the points of its box, all the places have all of them, and
/// little more of the file is read for one than what it has there.
#[test]
fn a_place_is_read_apart() {
    /// A file that counts the bytes read from it.
    struct Counted<'a>(Cursor<&'a [u8]>, usize);
    impl Read for Counted<'_> {
        fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
            let read = self.0.read(to)?;
            self.1 += read;
            Ok(read)
        }
    }
    impl Seek for Counted<'_> {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.0.seek(to)
        }
    }
    let mut wide = yard(2, 1);
    // Points of 128 bytes, so that the file has several blocks.
    wide.extra = 100;
    let packed = compressed(&yard(4, 6).bytes(), Cut::Every(8192));
    for (kind, bytes) in [wide.bytes(), packed].iter().enumerate() {
        let some = cloud(bytes, 131_072);
        let parts = some.parts.as_ref().expect("parts");
        let places = everywhere(parts);
        assert_eq!((some.step, places.len()), (2, 4), "kind {kind}");
        let mut all = numbers(&some.positions);
        for place in places {
            let mut file = Counted(Cursor::new(bytes), 0);
            let read = parts
                .read(&mut file, &[place], 1, &GO)
                .expect("reads")
                .expect("a place");
            let share = file.1 as f64 / bytes.len() as f64;
            assert!(
                share < 0.4,
                "kind {kind}: a quarter of the plan read {share:.2} of the file"
            );
            let [rest] = &read[..] else {
                panic!("{} places", read.len())
            };
            let [low, high] = bounds(parts, place);
            let inside = |p: &[f64; 3]| (0..3).all(|k| low[k] <= p[k] && p[k] <= high[k]);
            assert!(
                rest.positions.iter().all(inside),
                "kind {kind}: a point out of its place"
            );
            assert_eq!(
                parts.places(|bounds| bounds == [low, high]),
                [place],
                "kind {kind}"
            );
            all.extend(numbers(&rest.positions));
        }
        all.sort_unstable();
        assert!(
            (0..16 * 8 * 128 * 16).eq(all),
            "kind {kind}: each point once"
        );
    }
}

/// A level has as many points as the cloud, taken as evenly from the file, and
/// a reading of some levels starts with those of a reading of fewer.
#[test]
fn a_level_is_as_even_as_the_cloud() {
    let bytes = field(2, 0).bytes();
    let some = cloud(&bytes, 7200);
    assert_eq!(some.step, 7);
    let parts = some.parts.as_ref().expect("parts");
    let [all] = &rest(parts, &bytes, &everywhere(parts), 6)[..] else {
        panic!("one place")
    };
    let mut taken = vec![0];
    for level in 1..=6 {
        let points = &all.positions[all.levels.up_to(level - 1)..all.levels.up_to(level)];
        let near = points.len().abs_diff(some.positions.len());
        assert!(near < 100, "level {level}: {} points", points.len());
        let mut turns: Vec<_> = numbers(points).iter().map(|i| i % 7).collect();
        turns.dedup();
        assert_eq!(
            turns.len(),
            1,
            "level {level}: one of every seven: {turns:?}"
        );
        taken.extend(turns);
        // Those taken so far are all around the seven.
        let mut around = taken.clone();
        around.sort_unstable();
        around.push(7);
        let gap = around.windows(2).map(|two| two[1] - two[0]).max();
        assert!(
            gap <= Some(14 / (level as i32 + 1) + 1),
            "level {level}: {around:?}"
        );
        let [some] = &rest(parts, &bytes, &everywhere(parts), level)[..] else {
            panic!("one place")
        };
        assert_eq!(
            some.positions,
            all.positions[..all.levels.up_to(level)],
            "level {level}"
        );
    }
    assert_eq!(
        (
            all.levels.up_to(0),
            all.levels.up_to(6),
            all.levels.up_to(9)
        ),
        (0, all.positions.len(), all.positions.len())
    );
}

/// Points left out are shown on the scale of the cloud: its strongest return is
/// white, and its colours have 8 bits or 16.
#[test]
fn the_rest_is_shown_as_the_cloud_is() {
    let file = |colour: u16, class: u8| {
        let point = |i: i32| TestPoint {
            at: [i, i, i],
            rgb: [colour, 0, colour / 2],
            intensity: [2000, 1000, 5000][i as usize % 3],
            class,
            ..Default::default()
        };
        TestFile::new(2, 3, (0..300).map(point).collect()).bytes()
    };
    let of = |bytes: &[u8]| {
        let some = cloud(bytes, 100);
        let parts = some.parts.as_ref().expect("parts");
        let mut rest = rest(parts, bytes, &everywhere(parts), 2);
        assert_eq!((some.step, rest.len()), (3, 1));
        (some, rest.remove(0))
    };
    for colour in [200, 51_200] {
        let (some, rest) = of(&file(colour, 5));
        assert_eq!((some.intensity[0], some.colors[0]), (255, [200, 0, 100]));
        let ends = [rest.levels.up_to(1), rest.levels.up_to(2)];
        assert_eq!(ends, [100, 200]);
        let shades = [&rest.intensity[..100], &rest.intensity[100..]].map(|level| {
            assert!(level.iter().all(|shade| *shade == level[0]));
            level[0]
        });
        assert_eq!(shades, [127, 255], "half of the strongest, and past it");
        assert!(rest.colors.iter().all(|c| *c == [200, 0, 100]) && rest.colors.len() == 200);
        assert_eq!(rest.classes, [5; 200]);
    }
    // What the cloud does not have, its rest does not either.
    let (some, rest) = of(&file(0, 1));
    assert!(some.colors.is_empty() && some.classes.is_empty());
    assert!(rest.colors.is_empty() && rest.classes.is_empty() && rest.positions.len() == 200);
}

/// The points may be out of the box that the header says.
#[test]
fn a_wrong_box_loses_no_point() {
    let good = yard(2, 1).bytes();
    for wrong in [[0.0; 6], [40.0, 10.0, 90.0, 80.0, 0.0, 0.0]] {
        let mut bytes = good.clone();
        for (k, v) in wrong.iter().enumerate() {
            bytes[179 + k * 8..187 + k * 8].copy_from_slice(&f64::to_le_bytes(*v));
        }
        let some = cloud(&bytes, 100_000);
        let parts = some.parts.as_ref().expect("parts");
        let mut all = numbers(&some.positions);
        let places = everywhere(parts);
        for rest in rest(parts, &bytes, &places, parts.levels()) {
            all.extend(numbers(&rest.positions));
        }
        all.sort_unstable();
        assert!((0..16 * 8 * 128 * 16).eq(all), "{wrong:?}: each point once");
        let [low, high] = some.bounds;
        let within = places
            .iter()
            .map(|place| bounds(parts, *place))
            .all(|[a, b]| (0..3).all(|k| low[k] - 1.0 <= a[k] && b[k] <= high[k] + 1.0));
        assert!(within, "{wrong:?}: a place is where its points are");
    }
}

/// So many levels of some places as there is room for.
#[test]
fn levels_are_as_many_as_fit() {
    let bytes = yard(2, 1).bytes();
    let some = cloud(&bytes, 70_000);
    let parts = some.parts.as_ref().expect("parts");
    let places = everywhere(parts);
    assert_eq!((some.step, places.len()), (4, 2));
    let level = 16 * 8 * 128 * 16 / 4;
    for (room, levels) in [
        (0, 0),
        (level - 1, 0),
        (level, 1),
        (level * 3 - 1, 2),
        (level * 9, 3),
    ] {
        assert_eq!(
            parts.levels_within(&places, room),
            levels,
            "room for {room}"
        );
    }
    let one = parts.levels_within(&places[..1], level);
    assert!(one >= 1, "half of the places have more room: {one}");
    assert_eq!(parts.levels_within(&[], 0), 3, "nothing takes no room");
}

#[test]
fn a_reading_stops_when_told() {
    let bytes = field(2, 1).bytes();
    let some = cloud(&bytes, 7000);
    let parts = some.parts.as_ref().expect("parts");
    let read = parts.read(
        &mut Cursor::new(&bytes),
        &everywhere(parts),
        1,
        &AtomicBool::new(true),
    );
    assert!(read.expect("no fault").is_none());
}

/// A file cut or changed after its cloud was read is an error, not a panic.
#[test]
fn a_file_that_no_longer_holds_its_points_is_an_error() {
    let las = field(4, 7).bytes();
    for good in [las.clone(), compressed(&las, Cut::Every(3000))] {
        let some = cloud(&good, 7000);
        let parts = some.parts.as_ref().expect("parts");
        let read = |bytes: &[u8]| parts.read(&mut Cursor::new(bytes), &everywhere(parts), 1, &GO);
        assert!(read(&good[..good.len() / 2]).is_err());
        let mut bad = good.clone();
        let from = bad.len() / 3;
        bad[from..from + 5000].fill(0xA5);
        // Points that are somewhere else now, or none.
        let _ = read(&bad);
    }
}

/// The oldest compressed files are one chunk, to be unpacked from its start:
/// they are read whole or thinned, as they were.
#[test]
fn a_file_in_one_chunk_has_no_parts() {
    let bytes = compressed(&field(2, 1).bytes(), Cut::Whole);
    let some = cloud(&bytes, 7000);
    assert_eq!((some.step, some.parts.is_none()), (8, true));
}
