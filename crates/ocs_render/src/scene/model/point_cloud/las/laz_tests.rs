//! A compressed file gives what the LAS file with the same points gives, and
//! one that is cut short or damaged ends in an error. Every file is made up,
//! and compressed here.

use std::io::{self, Cursor};

use super::super::test_support::{compressed, Cut};
use super::super::{head, read, Cloud, TestFile, TestPoint, MOST_POINTS};
use super::*;

fn cloud(bytes: &[u8], most: usize) -> Option<Cloud> {
    read(&mut Cursor::new(bytes), most)
}

/// Points all over the place at the coordinates of a survey, with something
/// in every field, also in those that the reader passes over.
fn survey(version: u8, format: u8, extra: usize, count: i32) -> Vec<u8> {
    let point = |i: i32| TestPoint {
        at: [i * 7919 % 90_000, i * 104_729 % 90_000, 52_000 + i % 40],
        rgb: [(i * 100) as u16, 7, 65535 - i as u16],
        intensity: (i * 3) as u16,
        class: (i % 20) as u8,
        withheld: i % 50 == 7,
    };
    let mut file = TestFile::new(version, format, (0..count).map(point).collect());
    file.offset = [500_000.0, 6_900_000.0, 0.0];
    file.extra = extra;
    file.records = vec![("LASF_Spec", 4, vec![9; 192])];
    let mut bytes = file.bytes();
    let head = head(&mut Cursor::new(&bytes)).expect("a LAS file");
    let points = bytes[head.start as usize..].chunks_exact_mut(head.size);
    for (i, p) in points.enumerate() {
        let time = (1.5e8 + (i / 3) as f64 * 0.25).to_le_bytes();
        if format < 6 {
            p[14] = (i % 2 + 1) as u8 | 2 << 3 | 0x40;
            p[16] = i as u8;
            p[18] = (i / 100) as u8;
            if !matches!(format, 0 | 2) {
                p[20..28].copy_from_slice(&time);
            }
        } else {
            // of one of four scanners in turns
            p[14] = (i % 2 + 1) as u8 | 2 << 4;
            p[15] |= ((i % 4) as u8) << 4;
            p[18..20].copy_from_slice(&(i as u16 * 11).to_le_bytes());
            p[20] = (i / 100) as u8;
            p[22..30].copy_from_slice(&time);
        }
        p[17] = i as u8;
        for (k, b) in p[head.fields.size..].iter_mut().enumerate() {
            *b = (i / 7 + k) as u8;
        }
    }
    bytes
}

fn assert_same(unpacked: &Cloud, plain: &Cloud, which: &str) {
    assert!(unpacked.positions == plain.positions, "{which}: the places");
    assert!(unpacked.colors == plain.colors, "{which}: the colours");
    assert!(unpacked.intensity == plain.intensity, "{which}: intensity");
    assert!(unpacked.classes == plain.classes, "{which}: the classes");
    let rest = |cloud: &Cloud| {
        let bounds = cloud.bounds.map(|corner| corner.map(f64::to_bits));
        (
            bounds,
            cloud.total,
            cloud.step,
            format!("{:?}", cloud.nodes),
        )
    };
    assert_eq!(rest(unpacked), rest(plain), "{which}");
}

/// The formats, each in a version that has it.
const FORMATS: [(u8, u8); 12] = [
    (2, 0),
    (2, 1),
    (2, 2),
    (2, 3),
    (3, 4),
    (3, 5),
    (4, 3),
    (4, 6),
    (4, 7),
    (4, 8),
    (4, 9),
    (4, 10),
];

#[test]
fn every_format_gives_what_its_las_file_gives() {
    for (version, format) in FORMATS {
        for extra in [0, 5] {
            let which = format!("1.{version} format {format} and {extra}");
            let las = survey(version, format, extra, 500);
            let plain = cloud(&las, MOST_POINTS).expect(&which);
            assert_eq!(plain.positions.len(), 490, "{which}");
            // five chunks, the last one not full; and all in one
            for count in [120, 50_000] {
                let laz = compressed(&las, Cut::Every(count));
                assert_ne!(laz[104], las[104]);
                let unpacked = cloud(&laz, MOST_POINTS).expect(&which);
                assert_same(&unpacked, &plain, &which);
            }
        }
    }
}

/// Files made for viewing cut their points by place, so the table says how
/// many each chunk has. The oldest files have one chunk and no table.
#[test]
fn chunks_of_any_size_are_read() {
    let sizes: [&[usize]; 4] = [&[500], &[1, 199, 300], &[100; 5], &[499, 1]];
    for (version, format) in [(2, 3), (4, 7)] {
        let las = survey(version, format, 2, 500);
        let plain = cloud(&las, MOST_POINTS).expect("a LAS file");
        for cut in sizes.map(Cut::Into) {
            let which = format!("format {format}, {cut:?}");
            let unpacked = cloud(&compressed(&las, cut), MOST_POINTS).expect(&which);
            assert_same(&unpacked, &plain, &which);
        }
    }
    for format in 0..=3 {
        let las = survey(2, format, 2, 500);
        let plain = cloud(&las, MOST_POINTS).expect("a LAS file");
        let unpacked = cloud(&compressed(&las, Cut::Whole), MOST_POINTS).expect("one chunk");
        assert_same(&unpacked, &plain, &format!("format {format} in one chunk"));
    }
}

/// What the LASzip library writes, so that nothing here rests only on the files
/// that these tests compress.
#[test]
fn a_file_of_another_writer_is_read() {
    const FORMAT_3: &str = "\
         4c4153460000000000000000000000000000000000000000010200000000000000000000000000000000\
         000000000000000000000000000000004c41537a697020444c4c20332e34207233202831393131313129\
         00000000000000000000e3004d0100000100000083220002000000000000000000000000000000000000\
         0000000000fca9f1d24d62503ffca9f1d24d62503ffca9f1d24d62503f00000000c05c15410000000058\
         085841000000000000000014ae4761f15c154100000000c25c1541dd2406f96808584100000050580858\
         4179e9263108588040000000000046804000006c61737a697020656e636f6465640000bc5634004c4153\
         7a697020444c4c20332e3420723320283139313131312900000000000002000000030403000000000050\
         c30000ffffffffffffffffffffffffffffffff03000600140002000700080002000800060002008d0100\
         0000000000f4010000e20400002ef20700a00f090200000000000000000000f83f34127856bc9a629494\
         e9fe809e2fafc0828865fb55e143907b00000000000000010000003535000000";
    const FORMAT_7: &str = "\
         4c4153460000000000000000000000000000000000000000010400000000000000000000000000000000\
         000000000000000000000000000000004c41537a697020444c4c20332e34207233202831393131313129\
         000000000000000000007701db0100000100000087240000000000000000000000000000000000000000\
         0000000000fca9f1d24d62503ffca9f1d24d62503ffca9f1d24d62503f00000000c05c15410000000058\
         085841000000000000000014ae4761f15c154100000000c25c1541dd2406f96808584100000050580858\
         4179e9263108588040000000000046804000000000000000000000000000000000000000000200000000\
         000000000000000000000000000000000000000000000000000000000000000000000000000000000000\
         000000000000000000000000000000000000000000000000000000000000000000000000000000000000\
         00000000000000000000000000000000000000000000000000000000000000000000000000000000006c\
         61737a697020656e636f6465640000bc562e004c41537a697020444c4c20332e34207233202831393131\
         31312900000000000003000000030403000000000050c30000ffffffffffffffffffffffffffffffff02\
         000a001e0003000b00060003005802000000000000f4010000e20400002ef20700a00f11013e00000000\
         00000000000000f83f34127856bc9a020000000a00000006000000050000000000000006000000000000\
         000000000000000000000000000a00000000e4324be48c150000006159f10000004200000000b8b9d200\
         0000ff995c7934043480000000000000010000003d54000000";
    for (text, version, format, classes) in [(FORMAT_3, 2, 3, [2, 6]), (FORMAT_7, 4, 7, [62, 66])] {
        let digits: Vec<u32> = text.chars().filter_map(|c| c.to_digit(16)).collect();
        let bytes = digits.as_chunks::<2>().0.iter().map(|d| (d[0] * 16 + d[1]) as u8);
        let unpacked = cloud(&bytes.collect::<Vec<u8>>(), MOST_POINTS).expect("the file");
        let point = |at, intensity, class, rgb| TestPoint {
            at,
            rgb,
            intensity,
            class,
            withheld: false,
        };
        let points = vec![
            point(
                [500, 1250, 520_750],
                4000,
                classes[0],
                [0x1234, 0x5678, 0x9abc],
            ),
            point(
                [12_345, 67_891, 523_004],
                1000,
                classes[1],
                [0xff00, 0x0100, 0],
            ),
        ];
        let mut same = TestFile::new(version, format, points);
        same.offset = [350_000.0, 6_300_000.0, 0.0];
        let plain = cloud(&same.bytes(), MOST_POINTS).expect("a LAS file");
        assert_same(&unpacked, &plain, &format!("format {format}"));
    }
}

#[test]
fn chunks_give_their_points_in_runs() {
    let point = |i: i32| TestPoint {
        at: [i; 3],
        ..Default::default()
    };
    let las = TestFile::new(4, 7, (0..20_000).map(point).collect()).bytes();
    let size = head(&mut Cursor::new(&las)).expect("a LAS file").size;
    let runs = |cut, most| -> Option<Vec<u64>> {
        let bytes = compressed(&las, cut);
        let head = head(&mut Cursor::new(&bytes)).expect("a LAZ file");
        let runs = head.packed.as_ref().expect("packed").runs(&head, most)?;
        Some(runs.iter().map(|run| run.points).collect())
    };
    assert_eq!(runs(Cut::Every(10_000), UNPACKED), Some(vec![10_000; 2]));
    assert_eq!(
        runs(Cut::Every(5_000), UNPACKED),
        Some(vec![10_000; 2]),
        "small ones together"
    );
    assert_eq!(
        runs(Cut::Into(&[9_000, 1, 10_999]), UNPACKED),
        Some(vec![9_000, 11_000])
    );
    // Too much to unpack for a view that needs a few points of it.
    assert_eq!(
        runs(Cut::Every(10_000), 10_000 * size),
        Some(vec![10_000; 2])
    );
    assert_eq!(runs(Cut::Every(10_000), 10_000 * size - 1), None);
    assert_eq!(
        runs(Cut::Whole, UNPACKED),
        None,
        "without a table of its chunks"
    );
}

/// The points come as they are in a LAS file, to the last bit, whether a block
/// ends with a chunk or in the middle of one.
#[test]
fn blocks_leave_no_seam() {
    let cuts = [Cut::Every(120), Cut::Into(&[1, 199, 300]), Cut::Whole];
    for (version, format) in [(2, 3), (4, 7)] {
        let las = survey(version, format, 5, 500);
        for cut in cuts
            .iter()
            .filter(|cut| format < 6 || !matches!(cut, Cut::Whole))
        {
            let laz = compressed(&las, *cut);
            let mut file = Cursor::new(&laz);
            let head = head(&mut file).expect("a LAZ file");
            let packed = head.packed.as_ref().expect("compressed");
            for most in [1, 50, 130, 499, 1000] {
                let mut points: Vec<u8> = Vec::new();
                let give = |next: u64, bytes: &[u8]| {
                    assert_eq!(next as usize * head.size, points.len());
                    points.extend(bytes);
                    io::Result::Ok(())
                };
                let (most, all) = (most * head.size, DecompressionSelection::all());
                let read = packed.blocks_of(most, &mut file, &head, all, give);
                read.expect("unpacks");
                assert!(points == las[number(&las, 96)..], "{cut:?}, {most} bytes");
            }
        }
    }
}

/// One point of every so many, whatever the chunk it is in.
#[test]
fn a_cloud_past_the_limit_is_thinned_like_its_las_file() {
    let cuts = [Cut::Every(120), Cut::Into(&[1, 199, 300]), Cut::Whole];
    for (version, format) in [(2, 1), (4, 6)] {
        let las = survey(version, format, 0, 500);
        for most in [7, 100, 333, 499] {
            let plain = cloud(&las, most).expect("a LAS file");
            assert!(plain.step > 1);
            for cut in cuts
                .iter()
                .filter(|cut| format < 6 || !matches!(cut, Cut::Whole))
            {
                let which = format!("format {format}, {cut:?}, {most} at most");
                let unpacked = cloud(&compressed(&las, *cut), most).expect(&which);
                assert_same(&unpacked, &plain, &which);
            }
        }
    }
}

/// In its header, its records, its points or its table.
#[test]
fn a_file_cut_short_is_refused() {
    for (version, format) in [(2, 3), (4, 7)] {
        let las = survey(version, format, 0, 100);
        for cut in [Cut::Every(40), Cut::Into(&[30, 70])] {
            let laz = compressed(&las, cut);
            assert!(cloud(&laz, MOST_POINTS).is_some());
            for end in 0..laz.len() {
                let read = cloud(&laz[..end], MOST_POINTS);
                assert!(read.is_none(), "format {format}, {end} of {}", laz.len());
            }
        }
    }
    let laz = compressed(&survey(2, 3, 0, 100), Cut::Whole);
    assert!(cloud(&laz[..laz.len() / 2], MOST_POINTS).is_none());
}

fn number(bytes: &[u8], at: usize) -> usize {
    u32::from_le_bytes(std::array::from_fn(|k| bytes[at + k])) as usize
}

/// What it says of its points is held against what it holds.
#[test]
fn what_a_file_says_of_its_points_is_checked() {
    let las = survey(2, 3, 0, 100);
    let laz = compressed(&las, Cut::Every(40));
    let start = number(&laz, 96);
    let table = number(&laz, start);
    // the user of the record, whose data take 52 bytes
    let user = start - 52 - 54 + 2;
    let changed = |at: usize, with: &[u8]| {
        let mut bytes = laz.clone();
        bytes[at..at + with.len()].copy_from_slice(with);
        cloud(&bytes, MOST_POINTS)
    };
    assert_eq!(&laz[user..user + 14], b"laszip encoded");
    assert!(changed(0, b"LASF").is_some());
    let more = |points: u32| changed(107, &points.to_le_bytes());
    assert!(more(121).is_none(), "more points than three chunks of 40");
    assert!(more(u32::MAX).is_none());
    assert!(changed(user, b"L").is_none(), "no record");
    assert!(changed(104, &[3 | 128 | 64]).is_none(), "another packing");
    assert!(changed(105, &[35]).is_none(), "points of another size");
    let chunks = |count: u32| changed(table + 4, &count.to_le_bytes());
    assert!(chunks(2).is_none(), "a chunk short");
    assert!(
        chunks(u32::MAX).is_none(),
        "more chunks than there is room for"
    );
    for place in [0, start as i64, laz.len() as i64, i64::MAX, i64::MIN, -1] {
        assert!(
            changed(start, &place.to_le_bytes()).is_none(),
            "a table at {place}"
        );
    }
}

/// Whatever the damage there are points or none, and the program goes on.
#[test]
fn a_damaged_file_does_not_stop_the_program() {
    let unpack = |bytes: &[u8]| {
        let mut file = Cursor::new(bytes);
        let head = head(&mut file)?;
        let packed = head.packed.as_ref()?;
        let read = packed.each_block(&mut file, &head, SHOWN, |_, _| io::Result::Ok(()));
        read.ok()
    };
    let files = [
        compressed(&survey(2, 3, 3, 60), Cut::Every(25)),
        compressed(&survey(4, 7, 3, 60), Cut::Into(&[25, 35])),
    ];
    for laz in files {
        assert!(unpack(&laz).is_some());
        for at in 0..laz.len() {
            let mut bytes = laz.clone();
            bytes[at] ^= [1, 128, 255][at % 3];
            let _ = unpack(&bytes);
        }
    }
}
