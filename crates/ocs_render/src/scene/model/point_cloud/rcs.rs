// Indexed scan (.rcs, "ADOCT" version 3) point reader.
//
// Layout (little-endian):
//   0x10  3 × f64  scan translation T
//   0x28  3 × f64  scan rotation
//   0x40  3 × f64  scan scale
//   0xE0  3 × u8   has RGB, has normals, has intensity
//   0x129 u32      section count, then 24-byte entries at 0x12D:
//                  u64 type, u64 offset, u64 size
// Section 2 is the node directory: u64 node count, then 368-byte records
// (cube min at +0, levels +96, point count +100, block size +104, per-level
// cell counts +108 and point counts +236). Section 1 holds the node blocks
// back to back: the node's octree index (u32 entries), then 16-byte point
// records — a u64 with three 18-bit millimetre offsets from the node cube's
// min corner, the intensity byte, then blue, green, red.
// The octree index is only needed for spatial queries: every record carries
// its own position.

#[cfg(not(target_arch = "wasm32"))]
use rayon::prelude::*;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// One scan, in its own (untransformed) frame, without its points:
/// [`Scan::read_points`] reads those.
pub struct Scan {
    pub has_rgb: bool,
    pub has_normals: bool,
    pub has_intensity: bool,
    pub translation: [f64; 3],
    pub rotation: [f64; 3],
    pub scale: [f64; 3],
    /// The scan's bounds as its header records them (local frame).
    pub bounds: [[f64; 3]; 2],
    /// The scan's identifier ("{…}"), as its project and a cloud's hidden
    /// scans name it.
    pub id: String,
    /// Its octree's nodes, in the order their points are read.
    pub nodes: Vec<Node>,
}

/// An octree node: its points (stored coarse level first), its cube's edge
/// (local frame), its level count and each level's occupied cell count.
#[derive(Debug, Clone)]
pub struct Node {
    pub points: usize,
    pub edge: f64,
    pub levels: u32,
    pub cells: [u32; 32],
    cube_min: [f64; 3],
    /// Where its point records start in the file.
    records: u64,
}

/// Where the points of a scan go, one place each. `normals` is empty when they
/// are not wanted.
pub struct Points<'a> {
    pub positions: &'a mut [[f64; 3]],
    pub colors: &'a mut [[u8; 3]],
    pub intensity: &'a mut [u8],
    pub normals: &'a mut [[f32; 3]],
}

impl<'a> Points<'a> {
    /// Splits off the places of the next `count` points.
    fn next(&mut self, count: usize) -> Option<Points<'a>> {
        Some(Points {
            positions: self.positions.split_off_mut(..count)?,
            colors: self.colors.split_off_mut(..count)?,
            intensity: self.intensity.split_off_mut(..count)?,
            normals: self.normals.split_off_mut(..count).unwrap_or_default(),
        })
    }

    fn fill(
        self,
        records: &[u8],
        cube_min: [f64; 3],
        place: impl Fn(&[f64; 3]) -> [f64; 3],
        turn: impl Fn([f32; 3]) -> [f32; 3],
    ) {
        let (records, _) = records.as_chunks::<RECORD>();
        for (i, rec) in records.iter().enumerate() {
            let [a, b, c, d, e, f, g, h, intensity, blue, green, red, low, high, ..] = *rec;
            let v = u64::from_le_bytes([a, b, c, d, e, f, g, h]);
            let q = |shift: u32| ((v >> shift) & 0x3FFFF) as f64 * 1e-3;
            self.positions[i] =
                place(&[cube_min[0] + q(0), cube_min[1] + q(18), cube_min[2] + q(36)]);
            self.colors[i] = [red, green, blue];
            self.intensity[i] = intensity;
            if let Some(n) = self.normals.get_mut(i) {
                *n = turn(normal(u16::from_le_bytes([low, high])));
            }
        }
    }
}

/// The sections a header lists at most, and the bytes up to their end.
const SECTIONS: usize = 64;
const HEADER: usize = 0x12D + SECTIONS * 24;
const NODE_RECORD: usize = 368;
/// Bytes of one point record.
const RECORD: usize = 16;
/// Points one core unpacks at a time, and how many of such runs are in memory
/// at once.
const RUN_POINTS: usize = 1 << 15;
const RUNS_AT_ONCE: usize = 64;

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        b.get(at..at.checked_add(8)?)?.try_into().ok()?,
    ))
}

fn f64_at(b: &[u8], at: usize) -> Option<f64> {
    u64_at(b, at).map(f64::from_bits).filter(|v| v.is_finite())
}

fn vec3_at(b: &[u8], at: usize) -> Option<[f64; 3]> {
    Some([f64_at(b, at)?, f64_at(b, at + 8)?, f64_at(b, at + 16)?])
}

/// A normal from its cube-map code: six faces of 52 × 52 equal-angle
/// cells. The face gives the main axis and its sign; the cell the other two
/// components, which flip with the face.
fn normal(code: u16) -> [f32; 3] {
    let code = usize::from(code);
    if code >= 6 * 52 * 52 {
        return [0.0, 0.0, 1.0];
    }
    let (face, cell) = (code / 2704, code % 2704);
    let tan = |i: usize| (((i as f64 + 0.5) / 26.0 - 1.0) * std::f64::consts::FRAC_PI_4).tan();
    let axis = face >> 1;
    let (b, c) = match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    let sign = if face % 2 == 0 { 1.0 } else { -1.0 };
    let mut n = [0.0f64; 3];
    n[axis] = sign;
    n[b] = sign * tan(cell % 52);
    n[c] = sign * tan(cell / 52);
    let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    n.map(|v| (v / length) as f32)
}

/// The identifier the header carries after its flags, NUL-terminated.
fn header_id(b: &[u8]) -> String {
    let tail = b.get(0xE3..b.len().min(0xE3 + 64)).unwrap_or_default();
    let text = &tail[..tail.iter().position(|c| *c == 0).unwrap_or(tail.len())];
    match std::str::from_utf8(text) {
        Ok(id) if id.starts_with('{') && id.ends_with('}') => id.to_string(),
        _ => String::new(),
    }
}

/// Up to `most` bytes of the file from `at`, fewer when it ends first.
fn part(file: &mut File, at: u64, most: usize) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(at)).ok()?;
    file.take(most as u64).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// The scan in `path`, without its points. None for a file that is not one or
/// that does not hold all the points it lists.
pub fn open(path: &Path) -> Option<Scan> {
    let mut file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let b = &part(&mut file, 0, HEADER)?[..];
    if b.get(0..5)? != b"ADOCT" {
        return None;
    }

    let sections = u32_at(b, 0x129)? as usize;
    let (mut directory, mut data) = (None, None);
    for k in 0..sections.min(SECTIONS) {
        let at = 0x12D + k * 24;
        let offset = u64_at(b, at + 8)?;
        match u64_at(b, at)? {
            1 => data = Some(offset),
            2 => directory = Some(offset),
            _ => {}
        }
    }
    let (directory, mut block) = (directory?, data?);
    let count = usize::try_from(u64_at(&part(&mut file, directory, 8)?, 0)?).ok()?;
    // Every node needs its directory record; a count past the file is corrupt.
    let table = count.checked_mul(NODE_RECORD)?;
    if table as u64 > length {
        return None;
    }
    let table = part(&mut file, directory.checked_add(8)?, table)?;

    let mut nodes = Vec::with_capacity(count);
    for node in 0..count {
        let record = node * NODE_RECORD;
        let cube_min = vec3_at(&table, record)?;
        let edge = f64_at(&table, record + 24)? - cube_min[0];
        let levels = u32_at(&table, record + 96)?;
        let points = u32_at(&table, record + 100)? as usize;
        let size = u64::from(u32_at(&table, record + 104)?);
        let mut cells = [0u32; 32];
        for (level, c) in cells.iter_mut().enumerate() {
            *c = u32_at(&table, record + 108 + level * 4)?;
        }
        let index = (points as u64 + cells.iter().map(|&c| u64::from(c)).sum::<u64>()) * 4;
        let end = block.checked_add(size)?;
        if index + points as u64 * RECORD as u64 != size || end > length {
            return None;
        }
        nodes.push(Node {
            points,
            edge,
            levels,
            cells,
            cube_min,
            records: block + index,
        });
        block = end;
    }
    Some(Scan {
        has_rgb: *b.get(0xE0)? != 0,
        has_normals: *b.get(0xE1)? != 0,
        has_intensity: *b.get(0xE2)? != 0,
        translation: vec3_at(b, 0x10)?,
        rotation: vec3_at(b, 0x28)?,
        scale: vec3_at(b, 0x40)?,
        bounds: [vec3_at(b, 0xA0)?, vec3_at(b, 0xB8)?],
        id: header_id(b),
        nodes,
    })
}

impl Scan {
    pub fn points(&self) -> usize {
        self.nodes.iter().map(|node| node.points).sum()
    }

    /// Reads the points of the scan from `path`, its file, and unpacks them on
    /// all cores: each position through `place`, each normal through `turn`.
    pub fn read_points(
        &self,
        path: &Path,
        mut to: Points,
        place: impl Fn(&[f64; 3]) -> [f64; 3] + Sync,
        turn: impl Fn([f32; 3]) -> [f32; 3] + Sync,
    ) -> Option<()> {
        let mut file = File::open(path).ok()?;
        let runs: Vec<_> = self
            .nodes
            .iter()
            .flat_map(|node| {
                (0..node.points)
                    .step_by(RUN_POINTS)
                    .map(move |at| (node, at, RUN_POINTS.min(node.points - at)))
            })
            .collect();
        let mut buffer = Vec::new();
        for batch in runs.chunks(RUNS_AT_ONCE) {
            buffer.resize(batch.iter().map(|run| run.2).sum::<usize>() * RECORD, 0);
            let mut free = &mut buffer[..];
            let mut read = Vec::with_capacity(batch.len());
            for &(node, at, points) in batch {
                let records = free.split_off_mut(..points * RECORD)?;
                let start = node.records + at as u64 * RECORD as u64;
                file.seek(SeekFrom::Start(start)).ok()?;
                file.read_exact(records).ok()?;
                read.push((&*records, node.cube_min, to.next(points)?));
            }
            let unpack = |(records, cube_min, points): (&[u8], _, Points)| {
                points.fill(records, cube_min, &place, &turn);
            };
            #[cfg(not(target_arch = "wasm32"))]
            read.into_par_iter().for_each(unpack);
            #[cfg(target_arch = "wasm32")]
            read.into_iter().for_each(unpack);
        }
        Some(())
    }
}
