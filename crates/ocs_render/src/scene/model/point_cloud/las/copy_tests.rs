//! The new file read back point for point: every format, what is around the
//! points, classes of the user's own, and what is left when it goes wrong.
//! Every file is made up, at the coordinates of a survey.

use std::io::Cursor;

use super::super::test_support::{compressed, Cut};
use super::super::{read, TestFile, TestPoint};
use super::*;

const ON: Go<'static> = &|_| true;

/// A folder of its own for a test, gone with it.
struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("ocs-las-copy-{}-{test}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a folder");
        Folder(path)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).expect("write the file");
        path
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.0).expect("the folder").map(|f| f.expect("a file").file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A file at E 500000, N 6900000 whose points have something in every byte.
fn made(version: u8, format: u8, extra: usize) -> Vec<u8> {
    let points = (0..500i32).map(|i| TestPoint { at: [123_457 + i * 7, 456_789 - i * 3, 52_100 + i], rgb: [i as u16 * 100, 7, 65535], intensity: i as u16 * 3, class: (i % 20) as u8, withheld: false }).collect();
    let mut file = TestFile::new(version, format, points);
    file.scale = [0.0001; 3];
    file.offset = [500_000.0, 6_900_000.0, 0.0];
    file.extra = extra;
    file.records = vec![("LASF_Projection", 34735, vec![1, 0, 1, 0, 0, 0, 1, 0, 0, 12, 0, 0, 1, 0, 0x60, 0x6d]), ("LASF_Spec", 4, vec![9; 192])];
    let mut bytes = file.bytes();
    let size = usize::from(u16::from_le_bytes([bytes[105], bytes[106]]));
    let start = u32::from_le_bytes([bytes[96], bytes[97], bytes[98], bytes[99]]) as usize;
    for (i, p) in bytes[start..].chunks_exact_mut(size).enumerate() {
        // two returns, of which this is the first or the second
        p[14] = (i % 2 + 1) as u8 | if format < 6 { 2 << 3 | 0x40 } else { 2 << 4 };
        if format < 6 {
            p[15] |= 0x40;
            p[16] = (-7i8) as u8;
        } else {
            p[15] |= 0x42;
            p[18..20].copy_from_slice(&(-1167i16).to_le_bytes());
        }
        p[17] = i as u8;
        let source = if format < 6 { 18 } else { 20 };
        p[source..source + 2].copy_from_slice(&777u16.to_le_bytes());
        let time = match format { 1 | 3 | 4 | 5 => Some(20), 6.. => Some(22), _ => None };
        if let Some(at) = time {
            p[at..at + 8].copy_from_slice(&(1.5e8 + i as f64).to_le_bytes());
        }
        for (k, b) in p[size - extra..].iter_mut().enumerate() {
            *b = (i + k) as u8;
        }
    }
    bytes
}

fn records(bytes: &[u8]) -> (usize, Vec<&[u8]>) {
    let size = usize::from(u16::from_le_bytes([bytes[105], bytes[106]]));
    let start = u32::from_le_bytes([bytes[96], bytes[97], bytes[98], bytes[99]]) as usize;
    let count = read(&mut Cursor::new(bytes.to_vec()), usize::MAX).expect("a LAS file").total as usize;
    (start, bytes[start..start + size * count].chunks_exact(size).collect())
}

fn copied(bytes: &[u8], test: &str, kept: &[u32], class: Option<&dyn Fn(u32) -> u8>) -> (Vec<u8>, Written) {
    let folder = Folder::new(test);
    let from = folder.file("from.las", bytes);
    let to = folder.0.join("to.las");
    let written = Source::open(&from).expect("opens").save(kept, class, &to, false, ON).expect("saves");
    assert_eq!(std::fs::read(&from).expect("still there"), bytes, "the old file is as it was");
    assert_eq!(folder.names(), ["from.las", "to.las"]);
    (std::fs::read(&to).expect("the new file"), written)
}

const KEPT: [u32; 6] = [0, 3, 4, 250, 498, 499];

#[test]
fn every_format_is_copied_to_the_last_bit() {
    let formats = [(0, 0), (2, 1), (2, 2), (2, 3), (3, 4), (3, 5), (4, 3), (4, 6), (4, 7), (4, 8), (4, 9), (4, 10)];
    for (version, format) in formats {
        for extra in [0, 5] {
            let which = format!("1.{version} format {format} and {extra}");
            let bytes = made(version, format, extra);
            let (new, written) = copied(&bytes, &format!("bits-{version}-{format}-{extra}"), &KEPT, None);
            assert_eq!(written, Written { points: 6, newer: false });
            let ((start, old), (new_start, stay)) = (records(&bytes), records(&new));
            let wanted: Vec<&[u8]> = KEPT.iter().map(|i| old[*i as usize]).collect();
            assert!(stay == wanted, "{which}");
            assert_eq!(start, new_start);
            // the version, the scale, the offset and the records before the points
            for part in [0..96, 100..107, 131..179, header_size(&bytes)..start] {
                assert_eq!(bytes[part.clone()], new[part.clone()], "{which}: {part:?}");
            }
            // four first returns and two second ones
            let long = version == 4;
            let returns = |at: usize| if long { super::long(&new, at) } else { 0 };
            let old_returns = |k: usize| u32::from_le_bytes(std::array::from_fn(|b| new[111 + k * 4 + b]));
            assert_eq!([returns(255), returns(263), returns(271)], if long { [4, 2, 0] } else { [0; 3] }, "{which}");
            assert_eq!([old_returns(0), old_returns(1), old_returns(2)], if format < 6 { [4, 2, 0] } else { [0; 3] }, "{which}");
            // the box is that of the points that stay
            let cloud = read(&mut Cursor::new(new.clone()), usize::MAX).expect("reads");
            let f64_at = |at: usize| f64::from_le_bytes(std::array::from_fn(|b| new[at + b]));
            for k in 0..3 {
                assert_eq!([f64_at(187 + k * 16), f64_at(179 + k * 16)], [cloud.bounds[0][k], cloud.bounds[1][k]], "{which}");
            }
            assert!((cloud.bounds[0][0] - 500_012.345_7).abs() < 1e-9 && (cloud.bounds[1][1] - 6_900_045.678_9).abs() < 1e-9);
        }
    }
}

#[test]
fn a_class_is_written_new_and_nothing_else() {
    for (version, format) in [(2, 3), (4, 7)] {
        let bytes = made(version, format, 2);
        let (new, written) = copied(&bytes, &format!("class-{format}"), &KEPT, Some(&|i| (i % 31) as u8));
        assert!(!written.newer);
        let ((_, old), (_, stay)) = (records(&bytes), records(&new));
        let (byte, bits) = if format < 6 { (15, 31) } else { (16, 255) };
        for (i, p) in KEPT.iter().zip(stay) {
            let mut wanted = old[*i as usize].to_vec();
            wanted[byte] = wanted[byte] & !bits | (i % 31) as u8;
            assert_eq!(p, wanted);
        }
    }
}

/// Class 64 has no room in an old format: the same fields go into the new one.
#[test]
fn a_high_class_takes_the_newer_format_and_loses_nothing() {
    for (version, format) in [(0, 0), (2, 1), (2, 2), (2, 3), (3, 4), (3, 5), (4, 3)] {
        let which = format!("1.{version} format {format}");
        let bytes = made(version, format, 5);
        let (new, written) = copied(&bytes, &format!("high-{version}-{format}"), &KEPT, Some(&|i| if i == 3 { 64 } else { 255 - (i % 4) as u8 }));
        assert_eq!(written, Written { points: 6, newer: true }, "{which}");
        assert_eq!((new[25], new[104], header_size(&new)), (4, newer_format(format), 375), "{which}");
        let ((start, old), (new_start, stay)) = (records(&bytes), records(&new));
        assert_eq!(bytes[header_size(&bytes)..start], new[375..new_start], "{which}: the records before the points");
        for (i, p) in KEPT.iter().zip(stay) {
            let was = old[*i as usize];
            assert_eq!(p[..14], was[..14]);
            assert_eq!((p[14] & 15, p[14] >> 4), ((i % 2 + 1) as u8, 2));
            // a key point, and the mirror went the positive way
            assert_eq!(p[15], 0x42, "{which}");
            assert_eq!(p[16], if *i == 3 { 64 } else { 255 - (i % 4) as u8 });
            assert_eq!(p[17], was[17]);
            assert_eq!(i16::from_le_bytes([p[18], p[19]]), -1167, "7 degrees");
            assert_eq!(p[20..22], was[18..20]);
            let time = f64::from_le_bytes(std::array::from_fn(|k| p[22 + k]));
            assert_eq!(time, if matches!(format, 0 | 2) { 0.0 } else { 1.5e8 + f64::from(*i) }, "{which}");
            assert_eq!(p[p.len() - 5..], was[was.len() - 5..], "{which}");
        }
        let kept = |bytes: &[u8]| {
            let cloud = read_with(&mut Cursor::new(bytes.to_vec()), usize::MAX, true).expect("reads");
            let mut all: Vec<_> = (0..cloud.order.len()).map(|k| (cloud.order[k], cloud.positions[k].map(f64::to_bits), cloud.colors.get(k).copied())).collect();
            all.sort();
            all
        };
        let wanted: Vec<_> = kept(&bytes).into_iter().filter(|p| KEPT.contains(&p.0)).map(|p| (p.1, p.2)).collect();
        assert_eq!(kept(&new).into_iter().map(|p| (p.1, p.2)).collect::<Vec<_>>(), wanted, "{which}");
    }
}

/// A file of version 1.4 with its coordinate system after the points.
fn with_its_system_after(mut bytes: Vec<u8>) -> Vec<u8> {
    let start = bytes.len() as u64;
    bytes[235..243].copy_from_slice(&start.to_le_bytes());
    bytes[243..247].copy_from_slice(&1u32.to_le_bytes());
    let mut record = [0u8; 60];
    record[2..17].copy_from_slice(b"LASF_Projection");
    record[18..20].copy_from_slice(&2112u16.to_le_bytes());
    let text = b"LOCAL_CS[\"yard\",UNIT[\"metre\",1]]\0";
    record[20..28].copy_from_slice(&(text.len() as u64).to_le_bytes());
    bytes.extend(record);
    bytes.extend(text);
    bytes
}

/// The coordinate system can come after the points, in 1.4.
#[test]
fn what_comes_after_the_points_is_found_again() {
    for format in [3, 7] {
        let start = made(4, format, 0).len();
        let bytes = with_its_system_after(made(4, format, 0));
        for class in [None, Some(&(|_| 200u8) as &dyn Fn(u32) -> u8)] {
            let (new, written) = copied(&bytes, &format!("after-{format}-{}", class.is_some()), &KEPT, class);
            assert_eq!(written.newer, format == 3 && class.is_some());
            let at = super::long(&new, 235) as usize;
            assert_eq!(new[at..], bytes[start..]);
            let crs = read(&mut Cursor::new(new), usize::MAX).and_then(|c| c.crs).expect("a system");
            assert!(crs.name.starts_with("yard") && crs.unit == Some(6), "{}", crs.name);
        }
    }
}

/// The new file of a compressed one is that of its LAS file, to the last bit:
/// it is not compressed, and says nothing of it.
#[test]
fn a_compressed_file_is_copied_like_its_las_file() {
    let of_its_own: &dyn Fn(u32) -> u8 = &|i| (i % 3 * 90) as u8;
    for (version, format) in [(0, 0), (2, 3), (3, 5), (4, 3), (4, 7)] {
        let mut las = made(version, format, 5);
        match version {
            3 => {
                // the wave forms come after the points
                let start = las.len() as u64;
                las[227..235].copy_from_slice(&start.to_le_bytes());
                las.extend([7; 90]);
            }
            4 => las = with_its_system_after(las),
            _ => {}
        }
        for cut in [Cut::Every(120), Cut::Into(&[1, 299, 200])] {
            let laz = compressed(&las, cut);
            let folder = Folder::new(&format!("packed-{version}-{format}"));
            let [plain, unpacked] = [&las, &laz].map(|bytes| {
                let mut source = Source::open(&folder.file("from", bytes)).expect("opens");
                let points = source.points(ON).expect("reads");
                (points.at, points.classes, points.withheld, source.order().expect("reads"))
            });
            assert!(plain == unpacked, "1.{version} format {format}: the points");
            for class in [None, Some(of_its_own)] {
                let test = format!("packed-{version}-{format}-{}", class.is_some());
                let wanted = copied(&las, &format!("{test}-las"), &KEPT, class);
                assert!(copied(&laz, &test, &KEPT, class) == wanted, "{test}, {cut:?}");
            }
        }
    }
}

#[test]
fn the_order_of_the_cloud_shown_names_the_points_of_the_file() {
    let folder = Folder::new("order");
    let from = folder.file("from.las", &made(2, 3, 0));
    let mut source = Source::open(&from).expect("opens");
    let points = source.points(ON).expect("reads");
    let (order, step) = source.order().expect("reads");
    let shown = read(&mut File::open(&from).expect("opens"), MOST_POINTS).expect("reads");
    assert_eq!((order.len(), step), (500, 1));
    for (i, p) in order.iter().zip(&shown.positions) {
        let at = points.at[*i as usize];
        assert_eq!(f64::from(at[0]) * 0.0001 + 500_000.0, p[0]);
    }
    assert!(points.withheld.is_empty());
}

#[test]
fn when_it_goes_wrong_nothing_is_left_behind() {
    let folder = Folder::new("wrong");
    let bytes = made(2, 3, 0);
    let from = folder.file("from.las", &bytes);
    let to = folder.0.join("to.las");
    let all: Vec<u32> = (0..500).collect();
    let mut source = Source::open(&from).expect("opens");
    // stopped while it writes, and at the last moment
    for last in [0.0, 1.0] {
        let stopped = source.save(&all, None, &to, false, &|share| share < last);
        assert!(matches!(stopped, Err(Failed::Stopped)));
        assert_eq!(folder.names(), ["from.las"]);
    }
    assert!(matches!(source.save(&all, None, &from, true, ON), Err(Failed::Itself)));
    // a file of that name
    folder.file("to.las", b"somebody's");
    assert!(matches!(source.save(&all, None, &to, false, ON), Err(Failed::Exists)));
    assert!(matches!(source.save(&all, None, &to, true, &|share| share < 1.0), Err(Failed::Stopped)));
    assert_eq!(std::fs::read(&to).expect("there"), b"somebody's");
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let held = File::options().read(true).share_mode(0).open(&to).expect("held");
        assert!(matches!(source.save(&all, None, &to, true, ON), Err(Failed::Io(_))));
        drop(held);
        assert_eq!(std::fs::read(&to).expect("there"), b"somebody's");
    }
    assert_eq!(folder.names(), ["from.las", "to.las"]);
    assert_eq!(source.save(&all, None, &to, true, ON).expect("written over").points, 500);
    // a folder that is not there
    assert!(matches!(source.save(&all, None, &folder.0.join("no/to.las"), false, ON), Err(Failed::Io(_))));
    assert_eq!(std::fs::read(&from).expect("there"), bytes);
}

/// A disk with room for so many bytes.
struct Small(Cursor<Vec<u8>>, usize);

impl Write for Small {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.0.position() as usize + bytes.len() > self.1 {
            return Err(io::ErrorKind::StorageFull.into());
        }
        self.0.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Small {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.seek(to)
    }
}

#[test]
fn a_full_disk_is_said() {
    let folder = Folder::new("full");
    let mut source = Source::open(&folder.file("from.las", &made(2, 3, 0))).expect("opens");
    let all: Vec<u32> = (0..500).collect();
    for room in [100, 3000] {
        let full = source.copy(&all, None, &mut Small(Cursor::new(Vec::new()), room), ON);
        assert!(matches!(full, Err(Failed::Io(why)) if why.kind() == io::ErrorKind::StorageFull), "{room}");
    }
}

#[test]
fn a_file_cut_short_is_refused() {
    let folder = Folder::new("short");
    let bytes = made(2, 3, 0);
    let path = folder.file("from.las", &bytes[..bytes.len() - 1]);
    assert!(matches!(Source::open(&path), Err(Failed::Unread)));
    assert!(matches!(Source::open(&folder.0.join("none.las")), Err(Failed::Io(_))));
}
