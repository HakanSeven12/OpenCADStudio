//! Writes some of the points of a LAS file to a new one, which is not
//! compressed also when the old one is.
//!
//! The records of the points are copied as they are, so every point keeps its
//! place to the last bit, and its intensity, colour, time and extra bytes. So
//! are the records before and after the points: the coordinate system and what
//! the extra bytes mean. Only the class can be given anew. In the header the
//! counts and the box are those of the points copied.
//!
//! The older formats have five bits for a class. When one above 31 has to be
//! written to them, the points go into the format of version 1.4 that holds the
//! same fields.

use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use ::laz::DecompressionSelection;

use super::{fields, head, read_with, Head, BLOCK, MOST_POINTS};

/// The bytes of the header of version 1.4.
const HEADER_4: usize = 375;

/// The highest class the formats before 1.4 hold.
const MOST_OLD_CLASS: u8 = 31;

/// Why there is no new file.
#[derive(Debug)]
pub enum Failed {
    /// The user stopped it.
    Stopped,
    /// The file is no LAS file, or is cut short.
    Unread,
    /// It holds more points than can be numbered.
    TooMany,
    /// The new file would be the old one.
    Itself,
    /// There is a file of that name, and it was not said to write over it.
    Exists,
    /// What the system says: a full disk, a folder that cannot be written to.
    Io(io::Error),
}

impl From<io::Error> for Failed {
    fn from(why: io::Error) -> Self {
        Failed::Io(why)
    }
}

/// The points of a file in its order.
pub struct Points {
    /// Their integers: a place is `integer × scale + offset`.
    pub at: Vec<[i32; 3]>,
    pub classes: Vec<u8>,
    /// Those that are not to be used: the file says so.
    pub withheld: Vec<u32>,
}

/// A file to copy from.
pub struct Source {
    file: File,
    path: PathBuf,
    length: u64,
    head: Head,
}

/// What the new file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Written {
    pub points: u64,
    /// It is in a newer format than the old one, for its classes.
    pub newer: bool,
}

/// Says how far it has got, 0 to 1, and hears whether to go on.
pub type Go<'a> = &'a dyn Fn(f64) -> bool;

impl Source {
    pub fn open(path: &Path) -> Result<Source, Failed> {
        let mut file = File::open(path)?;
        let length = file.metadata()?.len();
        let head = head(&mut file).ok_or(Failed::Unread)?;
        if head.total > u32::MAX.into() {
            return Err(Failed::TooMany);
        }
        Ok(Source { file, path: path.to_path_buf(), length, head })
    }

    pub fn scale(&self) -> [f64; 3] {
        self.head.scale
    }

    /// Gives the points in blocks: the place of the first one, and their bytes.
    fn each_block(&mut self, go: Go<'_>, mut visit: impl FnMut(u64, &[u8]) -> io::Result<()>) -> Result<(), Failed> {
        let (size, total) = (self.head.size, self.head.total);
        if let Some(packed) = &self.head.packed {
            let all = DecompressionSelection::all();
            return packed.each_block(&mut self.file, &self.head, all, |next, bytes| {
                if !go(next as f64 / total as f64) {
                    return Err(Failed::Stopped);
                }
                Ok(visit(next, bytes)?)
            });
        }
        let mut block = vec![0u8; (BLOCK / size).max(1) * size];
        self.file.seek(SeekFrom::Start(self.head.start))?;
        let mut next = 0;
        while next < total {
            if !go(next as f64 / total as f64) {
                return Err(Failed::Stopped);
            }
            let here = ((block.len() / size) as u64).min(total - next);
            let bytes = &mut block[..here as usize * size];
            self.file.read_exact(bytes)?;
            visit(next, bytes)?;
            next += here;
        }
        Ok(())
    }

    pub fn points(&mut self, go: Go<'_>) -> Result<Points, Failed> {
        let (size, total) = (self.head.size, self.head.total as usize);
        let (class, withheld) = (self.head.fields.class, self.head.fields.withheld);
        // The number of compressed points is not held against the bytes of the file.
        let room = if self.head.packed.is_some() { 0 } else { total };
        let mut points = Points { at: Vec::with_capacity(room), classes: Vec::with_capacity(room), withheld: Vec::new() };
        self.each_block(go, |from, bytes| {
            for (i, p) in (from..).zip(bytes.chunks_exact(size)) {
                points.at.push([0, 4, 8].map(|k| i32::from_le_bytes([p[k], p[k + 1], p[k + 2], p[k + 3]])));
                points.classes.push(p[class.0] & class.1);
                if p[withheld.0] & withheld.1 != 0 {
                    points.withheld.push(i as u32);
                }
            }
            Ok(())
        })?;
        Ok(points)
    }

    /// Which point of the file each point of the cloud that OCS shows is, and
    /// one of every how many it shows: a very large file is read thinned out.
    pub fn order(&mut self) -> Result<(Vec<u32>, u64), Failed> {
        let cloud = read_with(&mut self.file, MOST_POINTS, true).ok_or(Failed::Unread)?;
        Ok((cloud.order, cloud.step))
    }

    /// Writes the points `kept`, by their place in the file and in its order, to
    /// the file `to`, with the classes that `class` gives, or their own. It is
    /// written beside `to` and takes its name when it is whole: whatever goes
    /// wrong, there is no half file, and one that was there stays as it was.
    pub fn save(&mut self, kept: &[u32], class: Option<&dyn Fn(u32) -> u8>, to: &Path, write_over: bool, go: Go<'_>) -> Result<Written, Failed> {
        let itself = |a: &Path, b: &Path| matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b);
        if itself(&self.path, to) {
            return Err(Failed::Itself);
        }
        if to.exists() && !write_over {
            return Err(Failed::Exists);
        }
        let (part, file) = Part::beside(to)?;
        let mut out = BufWriter::with_capacity(BLOCK, file);
        let written = self.copy(kept, class, &mut out, go)?;
        let file = out.into_inner().map_err(io::IntoInnerError::into_error)?;
        // a full disk may only show here
        file.sync_all()?;
        drop(file);
        if !go(1.0) {
            return Err(Failed::Stopped);
        }
        if to.exists() && !write_over {
            return Err(Failed::Exists);
        }
        std::fs::rename(&part.0, to)?;
        Ok(written)
    }

    /// [`Source::save`] into anything that can be written to.
    pub(super) fn copy(&mut self, kept: &[u32], class: Option<&dyn Fn(u32) -> u8>, out: &mut (impl Write + Seek), go: Go<'_>) -> Result<Written, Failed> {
        let mut before = vec![0u8; self.head.start as usize];
        self.file.seek(SeekFrom::Start(0))?;
        self.file.read_exact(&mut before)?;
        // Where the records after the points start.
        let end = if let Some(packed) = &self.head.packed {
            packed.take_out(&mut before);
            let places = pointers(&before).map(|at| long(&before, at));
            places.filter(|at| *at > self.head.start).min().unwrap_or(self.length).min(self.length)
        } else {
            self.head.start + self.head.total * self.head.size as u64
        };
        let old = before[104];
        let newer = old < 6 && class.is_some_and(|class| kept.iter().any(|i| class(*i) > MOST_OLD_CLASS));
        let format = if newer { newer_format(old) } else { old };
        let base = self.head.fields.size;
        let extra = self.head.size - base;
        let (new, size) = match fields(format) {
            Some(fields) if newer => (fields.size, fields.size + extra),
            _ => (base, self.head.size),
        };
        if newer {
            before = newer_header(before);
        }
        let start = before.len() as u64;
        out.write_all(&before)?;

        let mut sums = Sums::default();
        let class_at = if format < 6 { (15, MOST_OLD_CLASS) } else { (16, u8::MAX) };
        let old_size = self.head.size;
        let mut rest = kept;
        let mut record = vec![0u8; size];
        self.each_block(go, |from, bytes| {
            let here = rest.partition_point(|i| u64::from(*i) < from + (bytes.len() / old_size) as u64);
            let (now, later) = rest.split_at(here);
            rest = later;
            for i in now {
                let at = (u64::from(*i) - from) as usize * old_size;
                let p = &bytes[at..at + old_size];
                if newer {
                    newer_point(old, &p[..base], &mut record[..new]);
                    record[new..].copy_from_slice(&p[base..]);
                } else {
                    record.copy_from_slice(p);
                }
                if let Some(class) = class {
                    let (byte, bits) = class_at;
                    record[byte] = record[byte] & !bits | class(*i) & bits;
                }
                sums.add(&record, format);
                out.write_all(&record)?;
            }
            Ok(())
        })?;

        // The records after the points, as they are.
        let new_end = start + sums.points * size as u64;
        self.file.seek(SeekFrom::Start(end))?;
        let mut left = self.length - end;
        let mut block = vec![0u8; BLOCK];
        while left > 0 {
            if !go(1.0) {
                return Err(Failed::Stopped);
            }
            let here = left.min(BLOCK as u64) as usize;
            self.file.read_exact(&mut block[..here])?;
            out.write_all(&block[..here])?;
            left -= here as u64;
        }

        before[104] = format;
        before[105..107].copy_from_slice(&(size as u16).to_le_bytes());
        before[96..100].copy_from_slice(&(start as u32).to_le_bytes());
        sums.write(&mut before, format, &self.head);
        move_pointers(&mut before, end, new_end);
        out.seek(SeekFrom::Start(0))?;
        out.write_all(&before)?;
        out.flush()?;
        Ok(Written { points: sums.points, newer })
    }
}

/// A file that is not whole yet, gone when it is let go: once it has its own
/// name there is nothing left to delete.
struct Part(PathBuf);

impl Part {
    fn beside(to: &Path) -> io::Result<(Part, File)> {
        let name = to.file_name().ok_or(io::ErrorKind::InvalidInput)?.to_string_lossy().into_owned();
        let mut k = 0;
        loop {
            let path = to.with_file_name(format!("{name}.{}-{k}.part", std::process::id()));
            match File::options().write(true).create_new(true).open(&path) {
                Ok(file) => return Ok((Part(path), file)),
                Err(why) if why.kind() == io::ErrorKind::AlreadyExists && k < 1000 => k += 1,
                Err(why) => return Err(why),
            }
        }
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// What the header says of the points.
#[derive(Default)]
struct Sums {
    points: u64,
    /// By the number of the return, from the first.
    returns: [u64; 15],
    range: Option<([i32; 3], [i32; 3])>,
}

impl Sums {
    fn add(&mut self, p: &[u8], format: u8) {
        self.points += 1;
        let number = usize::from(p[14] & if format < 6 { 7 } else { 15 });
        if (1..=15).contains(&number) {
            self.returns[number - 1] += 1;
        }
        let at = [0, 4, 8].map(|k| i32::from_le_bytes([p[k], p[k + 1], p[k + 2], p[k + 3]]));
        let (low, high) = self.range.get_or_insert((at, at));
        for k in 0..3 {
            low[k] = low[k].min(at[k]);
            high[k] = high[k].max(at[k]);
        }
    }

    fn write(&self, header: &mut [u8], format: u8, head: &Head) {
        let (long, longer) = (header[25] >= 4 && header_size(header) >= 255, has_long_counts(header));
        let mut put = |at: usize, bytes: &[u8]| header[at..at + bytes.len()].copy_from_slice(bytes);
        let (low, high) = self.range.unwrap_or_default();
        for k in 0..3 {
            let place = |v: i32| f64::from(v) * head.scale[k] + head.offset[k];
            let ends = [place(low[k]), place(high[k])];
            put(179 + k * 16, &ends[0].max(ends[1]).to_le_bytes());
            put(187 + k * 16, &ends[0].min(ends[1]).to_le_bytes());
        }
        // The counts in 32 bits are 0 where they do not hold them.
        let old = |n: u64| if format < 6 { u32::try_from(self.points).map_or(0, |_| n as u32) } else { 0 };
        put(107, &old(self.points).to_le_bytes());
        (0..5).for_each(|k| put(111 + k * 4, &old(self.returns[k]).to_le_bytes()));
        let mut put = |at: usize, n: u64| header[at..at + 8].copy_from_slice(&n.to_le_bytes());
        if long {
            put(247, self.points);
        }
        if longer {
            (0..15).for_each(|k| put(255 + k * 8, self.returns[k]));
        }
    }
}

fn header_size(header: &[u8]) -> usize {
    usize::from(u16::from_le_bytes([header[94], header[95]]))
}

fn has_long_counts(header: &[u8]) -> bool {
    header[25] >= 4 && header_size(header) >= HEADER_4
}

fn long(header: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(std::array::from_fn(|k| header[at + k]))
}

/// The places in a header that say where the records after the points start,
/// those that its version has.
fn pointers(header: &[u8]) -> impl Iterator<Item = usize> {
    let has = header_size(header);
    let of_version = [(227, header[25] >= 3 && has >= 235), (235, header[25] >= 4 && has >= 243)];
    of_version.into_iter().filter(|(_, there)| *there).map(|(at, _)| at)
}

/// Says where the records after the points start now: they moved with the end
/// of the points.
pub(super) fn move_pointers(header: &mut [u8], end: u64, new_end: u64) {
    for at in pointers(header) {
        let was = long(header, at);
        if was >= end {
            header[at..at + 8].copy_from_slice(&(was - end + new_end).to_le_bytes());
        }
    }
}

/// The format of version 1.4 with the fields of an older one.
fn newer_format(old: u8) -> u8 {
    match old {
        0 | 1 => 6,
        2 | 3 => 7,
        4 => 9,
        _ => 10,
    }
}

/// The header and the records of an older version as those of version 1.4.
fn newer_header(before: Vec<u8>) -> Vec<u8> {
    let has = header_size(&before);
    let had_4 = has_long_counts(&before);
    let mut header = vec![0u8; HEADER_4];
    let same = if had_4 { HEADER_4 } else if before[25] >= 3 && has >= 235 { 235 } else { 227 };
    header[..same].copy_from_slice(&before[..same]);
    (header[24], header[25]) = (1, 4);
    let size = if had_4 { has } else { HEADER_4 };
    header[94..96].copy_from_slice(&(size as u16).to_le_bytes());
    if !had_4 && long(&header, 227) > 0 {
        // The wave forms of 1.3 are a record after the points, which 1.4 counts.
        header.copy_within(227..235, 235);
        header[243..247].copy_from_slice(&1u32.to_le_bytes());
    }
    // What a program put after its own header stays there.
    let records = if had_4 { &before[HEADER_4..] } else { &before[has..] };
    // The bit that says the coordinate system is text; without it, it is among
    // the keys, as before.
    if records.windows(20).any(|r| r.starts_with(b"LASF_Projection\0") && r[16..18] == 2112u16.to_le_bytes()) {
        header[6] |= 16;
    }
    header.extend_from_slice(records);
    header
}

/// A point of an older format in the one of [`newer_format`]. The class is the
/// old one.
fn newer_point(old: u8, p: &[u8], new: &mut [u8]) {
    new.fill(0);
    new[..14].copy_from_slice(&p[..14]);
    // the return and how many there are, three bits each; the way of the
    // mirror and the edge of a line
    new[14] = p[14] & 7 | (p[14] >> 3 & 7) << 4;
    new[15] = p[15] >> 5 | p[14] & 0xc0;
    new[16] = p[15] & MOST_OLD_CLASS;
    new[17] = p[17];
    // whole degrees become steps of 0.006 degrees
    let angle = (f64::from(p[16] as i8) / 0.006).round() as i16;
    new[18..20].copy_from_slice(&angle.to_le_bytes());
    new[20..22].copy_from_slice(&p[18..20]);
    if matches!(old, 1 | 3 | 4 | 5) {
        new[22..30].copy_from_slice(&p[20..28]);
    }
    match old {
        2 => new[30..36].copy_from_slice(&p[20..26]),
        3 | 5 => new[30..36].copy_from_slice(&p[28..34]),
        _ => {}
    }
    match old {
        4 => new[30..59].copy_from_slice(&p[28..57]),
        5 => new[38..67].copy_from_slice(&p[34..63]),
        _ => {}
    }
}

#[cfg(test)]
#[path = "copy_tests.rs"]
mod tests;
