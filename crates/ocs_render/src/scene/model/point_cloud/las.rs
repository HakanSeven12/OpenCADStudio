// LAS point reader: what drones and laser scanners deliver.
//
// Layout (little-endian), versions 1.0 to 1.4:
//   0    "LASF"
//   24   2 × u8   version
//   94   u16      bytes of the header (227; 235 in 1.3; 375 in 1.4)
//   96   u32      where the points start
//   100  u32      records between the header and the points: 54 bytes (user
//                 at +2, number at +18, length at +20), then their data
//   104  u8       point format, 0 to 10; the top bit marks compressed points,
//                 which is a LAZ file (see `laz.rs`)
//   105  u16      bytes of one point: its format's, or more
//   107  u32      points (0 in a 1.4 file that needs 64 bits for them)
//   131  3 × f64  scale, then 3 × f64 offset
//   179  6 × f64  the box of the points: x to, x from, y to, y from, z to, z from
//   235  u64      where the records after the points start (1.4)
//   243  u32      records after the points: 60 bytes, as the ones before but
//                 with their length in 64 bits, then their data
//   247  u64      points (1.4)
// A point starts with x, y and z as i32, each `integer × scale + offset`,
// and its intensity as u16.

use std::io::{Read, Seek, SeekFrom};

use crate::par::prelude::*;

use crate::catalog::crs::{horizontal_part, CrsDefinition};
use crate::entities::units::insunits_to_mm;

use super::{bounds_of, OctreeNode};

pub mod copy;
mod laz;
pub mod parts;
#[cfg(any(test, feature = "test-hooks"))]
pub mod test_support;

/// The most points that a cloud has: about 1.5 GB as they are kept. One of a
/// larger file is thinned evenly, and [`parts`] reads the others where they are
/// asked for.
pub const MOST_POINTS: usize = 50_000_000;

/// The points of a file, in its own coordinates.
pub struct Cloud {
    pub positions: Vec<[f64; 3]>,
    /// Empty without colours.
    pub colors: Vec<[u8; 3]>,
    /// Empty without intensity.
    pub intensity: Vec<u8>,
    /// The class of every point, empty when no point has one.
    pub classes: Vec<u8>,
    pub bounds: [[f64; 3]; 2],
    /// Places of the plan, each with its points coarse level first.
    pub nodes: Vec<OctreeNode>,
    /// The points the file holds, and one of every how many was read.
    pub total: u64,
    pub step: u64,
    pub crs: Option<Crs>,
    /// Which point of the file each one is, when that was asked for.
    pub order: Vec<u32>,
    /// What a thinned cloud left out, unless its file can only be read whole.
    pub parts: Option<parts::Parts>,
}

/// The coordinate system a file says it is in.
#[derive(Clone, Debug)]
pub struct Crs {
    /// Its name, with its EPSG code when it has one.
    pub name: String,
    /// Its linear unit as INSUNITS numbers it.
    pub unit: Option<i16>,
    /// The unit of the heights, when it is another one.
    pub heights: Option<i16>,
    /// What it is, unless the file only names it.
    pub definition: Option<CrsDefinition>,
}

/// Bytes read at a time.
const BLOCK: usize = 1 << 20;

/// The bytes of compressed points unpacked at a time: chunks for all the cores.
const UNPACKED: usize = 1 << 26;

/// Where a point of a format keeps what is read besides its place and its
/// intensity, and the bytes it takes.
struct Fields {
    size: usize,
    /// The byte of the class, and which of its bits are.
    class: (usize, u8),
    /// The byte and the bit that say the point is not to be used.
    withheld: (usize, u8),
    rgb: Option<usize>,
}

fn fields(format: u8) -> Option<Fields> {
    let (size, rgb) = match format {
        0 => (20, None),
        1 => (28, None),
        2 => (26, Some(20)),
        3 => (34, Some(28)),
        4 => (57, None),
        5 => (63, Some(28)),
        6 => (30, None),
        7 => (36, Some(30)),
        8 => (38, Some(30)),
        9 => (59, None),
        10 => (67, Some(30)),
        _ => return None,
    };
    let (class, withheld) = if format < 6 {
        ((15, 31), (15, 128))
    } else {
        ((16, 255), (15, 4))
    };
    Some(Fields {
        size,
        class,
        withheld,
        rgb,
    })
}

fn bytes<const N: usize>(b: &[u8], at: usize) -> Option<[u8; N]> {
    b.get(at..at.checked_add(N)?)?.try_into().ok()
}

/// Records of a file: the bytes they are in, how many, and whether they have
/// the longer head of those after the points.
struct Records {
    within: std::ops::Range<u64>,
    count: u32,
    extended: bool,
}

/// One of them: who it is from, its number and where its data are.
struct Record {
    user: [u8; 16],
    number: u16,
    data: std::ops::Range<u64>,
}

impl Record {
    fn user(&self) -> &[u8] {
        self.user.split(|b| *b == 0).next().unwrap_or_default()
    }
}

impl Records {
    /// Those that start in their bytes.
    fn read(&self, file: &mut (impl Read + Seek)) -> Option<Vec<Record>> {
        let mut at = self.within.start;
        let mut about = vec![0u8; if self.extended { 60 } else { 54 }];
        let mut found = Vec::new();
        for _ in 0..self.count {
            let data = at.saturating_add(about.len() as u64);
            if data > self.within.end {
                break;
            }
            file.seek(SeekFrom::Start(at)).ok()?;
            file.read_exact(&mut about).ok()?;
            let length = if self.extended {
                u64::from_le_bytes(bytes(&about, 20)?)
            } else {
                u16::from_le_bytes(bytes(&about, 20)?).into()
            };
            at = data.saturating_add(length);
            found.push(Record {
                user: bytes(&about, 2)?,
                number: u16::from_le_bytes(bytes(&about, 18)?),
                data: data..at,
            });
        }
        Some(found)
    }
}

/// The bit of the point format that marks compressed points.
const PACKED: u8 = 128;

/// What a header says of the points.
struct Head {
    /// The records before the points and those after them.
    records: [Records; 2],
    start: u64,
    total: u64,
    /// The bytes of one point.
    size: usize,
    /// How they are compressed, if they are.
    packed: Option<laz::Packed>,
    fields: Fields,
    scale: [f64; 3],
    offset: [f64; 3],
    /// The box of the points in plan.
    low: [f64; 2],
    high: [f64; 2],
}

impl Head {
    fn position(&self, p: &[u8]) -> [f64; 3] {
        [0, 1, 2].map(|k| {
            let integer = i32::from_le_bytes([p[k * 4], p[k * 4 + 1], p[k * 4 + 2], p[k * 4 + 3]]);
            f64::from(integer) * self.scale[k] + self.offset[k]
        })
    }

    fn rgb(&self, p: &[u8]) -> Option<[u16; 3]> {
        let at = self.fields.rgb?;
        Some([0, 2, 4].map(|k| u16::from_le_bytes([p[at + k], p[at + k + 1]])))
    }

    fn class(&self, p: &[u8]) -> u8 {
        p[self.fields.class.0] & self.fields.class.1
    }

    /// Unless the point is withheld.
    fn is_used(&self, p: &[u8]) -> bool {
        p[self.fields.withheld.0] & self.fields.withheld.1 == 0
    }
}

fn intensity(p: &[u8]) -> u16 {
    u16::from_le_bytes([p[12], p[13]])
}

/// A colour in 8 bits. Many programs write those in the fields of 16.
fn eight_bits(v: u16, wide: bool) -> u8 {
    if wide {
        (v >> 8) as u8
    } else {
        v.min(255) as u8
    }
}

/// The header of `file`, or `None` when it is no LAS file or is too short to
/// hold the points it says.
fn head(file: &mut (impl Read + Seek)) -> Option<Head> {
    let length = file.seek(SeekFrom::End(0)).ok()?;
    file.seek(SeekFrom::Start(0)).ok()?;
    let mut head = Vec::new();
    file.by_ref().take(375).read_to_end(&mut head).ok()?;
    if head.get(..4)? != b"LASF" {
        return None;
    }
    let u16_at = |at| bytes(&head, at).map(u16::from_le_bytes);
    let u32_at = |at| bytes(&head, at).map(u32::from_le_bytes);
    let u64_at = |at| bytes(&head, at).map(u64::from_le_bytes);
    let f64_at = |at| bytes(&head, at).map(f64::from_le_bytes);
    let vec3_at = |at: usize| {
        let v = [f64_at(at)?, f64_at(at + 8)?, f64_at(at + 16)?];
        v.iter().all(|v| v.is_finite()).then_some(v)
    };
    let header = u16_at(94)?;
    let start = u64::from(u32_at(96)?);
    let format = *head.get(104)?;
    let fields = fields(format & !PACKED)?;
    let size = usize::from(u16_at(105)?);
    let (scale, offset) = (vec3_at(131)?, vec3_at(155)?);
    // Or some point would be at no number.
    let farthest = |k: usize| f64::from(i32::MIN).abs() * scale[k].abs() + offset[k].abs();
    if !(0..3).all(|k| farthest(k).is_finite()) {
        return None;
    }
    if header < 227 || start < u64::from(header) || size < fields.size || scale.contains(&0.0) {
        return None;
    }
    // What only 1.4 has.
    let late = |value: Option<u64>| value.filter(|_| header >= 255 && head[25] >= 4);
    let total = late(u64_at(247)).filter(|total| *total > 0);
    let total = total.or(u32_at(107).map(u64::from))?;
    let end = total.checked_mul(size as u64)?.checked_add(start)?;
    let packed = format & PACKED != 0;
    if total == 0 || start > length || !packed && end > length {
        return None;
    }
    let mut head = Head {
        records: [
            Records {
                within: u64::from(header)..start,
                count: u32_at(100)?,
                extended: false,
            },
            Records {
                within: late(u64_at(235)).unwrap_or(length)..length,
                count: u32_at(243).unwrap_or(0),
                extended: true,
            },
        ],
        start,
        total,
        size,
        packed: None,
        fields,
        scale,
        offset,
        low: [f64_at(187)?, f64_at(203)?],
        high: [f64_at(179)?, f64_at(195)?],
    };
    if packed {
        head.packed = Some(laz::Packed::of(file, &head)?);
    }
    Some(head)
}

/// The plan of a cloud in tiles of about a chunk of points each.
struct Tiles {
    low: [f64; 2],
    size: [f64; 2],
    columns: usize,
    rows: usize,
}

impl Tiles {
    /// For so many points in the box that the header says. If they are not in
    /// it, more of them share a tile, and nothing worse.
    fn new(head: &Head, points: u64) -> Self {
        let size = [0, 1].map(|k| head.high[k] - head.low[k]);
        let is_a_box = size.iter().all(|size| *size > 0.0 && size.is_finite());
        let tiles = if is_a_box {
            (points as usize / super::CHUNK_POINTS).max(1)
        } else {
            1
        };
        let columns = ((size[0] / size[1] * tiles as f64).sqrt() as usize).clamp(1, tiles);
        Self {
            low: head.low,
            size,
            columns,
            rows: tiles.div_ceil(columns),
        }
    }

    /// The longer side of a tile, 0 without a box.
    fn side(&self) -> f64 {
        let sides = [
            self.size[0] / self.columns as f64,
            self.size[1] / self.rows as f64,
        ];
        let sides = sides.into_iter().filter(|side| side.is_finite());
        sides.fold(0.0, f64::max)
    }

    fn of(&self, x: f64, y: f64) -> usize {
        let along = |k: usize, at: f64, count: usize| {
            let part = (at - self.low[k]) / self.size[k];
            ((part * count as f64) as usize).min(count - 1)
        };
        along(1, y, self.rows) * self.columns + along(0, x, self.columns)
    }
}

/// How many times a cube is halved for its finest cells.
const HALVINGS: u32 = 21;

/// The cube of some points: its low corner and its edge. The one of points
/// that are all at the same place has the `side` of a tile.
fn cube(points: &[[f64; 3]], side: f64) -> ([f64; 3], f64) {
    let [low, high] = bounds_of(points).unwrap_or_default();
    let edge = (0..3).fold(0.0, |edge: f64, k| edge.max(high[k] - low[k]));
    let edge = [edge, side].into_iter().find(|edge| *edge > 0.0);
    (low, edge.unwrap_or(1.0))
}

/// The finest cell of each point in a cube, and which point it is, in order.
/// A cell is the bits of its column, row and height in turns, so the points of
/// a cell of any level come together.
fn by_cell(points: &[[f64; 3]], (low, edge): ([f64; 3], f64)) -> Vec<(u64, u32)> {
    let cell = |p: &[f64; 3]| {
        let along = [0, 1, 2].map(|k| {
            let along = (p[k] - low[k]) / edge * f64::from(1u32 << HALVINGS);
            (along as u64).min((1 << HALVINGS) - 1)
        });
        (0..HALVINGS * 3).fold(0u64, |cell, bit| {
            cell | (along[bit as usize % 3] >> (bit / 3) & 1) << bit
        })
    };
    let mut cells: Vec<_> = points.iter().map(cell).zip(0..).collect();
    cells.sort_unstable();
    cells
}

/// Some points as an octree node of a scan has them: the order that puts them
/// coarse level first, those of a level by place, and what each level holds.
/// They are the points of the cloud from `start` on.
fn node(points: &[[f64; 3]], side: f64, start: usize) -> (Vec<u32>, OctreeNode) {
    let (low, edge) = cube(points, side);
    let cells = by_cell(points, (low, edge));
    // The level where a point is the first of its cell, by the highest bit in
    // which it differs from the one before it; one past the finest when it
    // shares even that cell.
    let level = |i: usize| match i {
        0 => 0,
        _ => HALVINGS + 1 - (64 - (cells[i].0 ^ cells[i - 1].0).leading_zeros()).div_ceil(3),
    };
    let mut order: Vec<(u32, u32)> = (0..cells.len()).map(|i| (level(i), cells[i].1)).collect();
    order.sort_by_key(|(level, _)| *level);
    let mut cells = [0u32; 32];
    order
        .iter()
        .for_each(|(level, _)| cells[*level as usize] += 1);
    for level in 1..cells.len() {
        cells[level] += cells[level - 1];
    }
    // Its finest level is where nine of ten points have a cell of their own.
    let most = points.len() * 9;
    let finest = cells.iter().position(|cells| *cells as usize * 10 >= most);
    let node = OctreeNode {
        range: start..start + points.len(),
        edge,
        levels: finest.unwrap_or_default() as u32 + 1,
        cells,
    };
    (order.into_iter().map(|(_, i)| i).collect(), node)
}

/// The octree nodes of a tile, and the order that puts its points in them. A
/// tile with the points of several is cut by place.
fn nodes(points: &[[f64; 3]], side: f64, start: usize) -> (Vec<u32>, Vec<OctreeNode>) {
    let count = points.len().div_ceil(super::CHUNK_POINTS);
    if count < 2 {
        let (order, node) = node(points, side, start);
        return (order, vec![node]);
    }
    let cells = by_cell(points, cube(points, side));
    let (mut order, mut nodes) = (Vec::with_capacity(points.len()), Vec::new());
    for part in cells.chunks(points.len().div_ceil(count)) {
        let of_part: Vec<_> = part.iter().map(|(_, i)| points[*i as usize]).collect();
        let (places, node) = node(&of_part, side, start + order.len());
        order.extend(places.into_iter().map(|place| part[place as usize].1));
        nodes.push(node);
    }
    (order, nodes)
}

/// Puts `items` in an `order` of their places.
fn put<T: Copy>(items: &mut [T], order: &[u32]) {
    let before = items.to_vec();
    for (item, from) in items.iter_mut().zip(order) {
        *item = before[*from as usize];
    }
}

/// The points of `file`, or `None` when it is no LAS file, is cut short or
/// holds nothing to show. One with more than `most` is thinned evenly: every
/// second point of it is read, or every third, and so on. The points of a
/// place come together, whatever the order of the file, so that a view on part
/// of the cloud can give them its budget.
pub fn read(file: &mut (impl Read + Seek + Send + Sync), most: usize) -> Option<Cloud> {
    read_with(file, most, false)
}

/// [`read`], and with `order` which point of the file each one is: none for a
/// file with more points than 32 bits can number.
fn read_with(
    file: &mut (impl Read + Seek + Send + Sync),
    most: usize,
    order: bool,
) -> Option<Cloud> {
    let head = head(file)?;
    if order && head.total > u32::MAX.into() {
        return None;
    }
    let (size, total) = (head.size, head.total);
    let step = total.div_ceil(most.max(1) as u64);

    // The points to keep among some that follow each other, `first` on.
    let every = usize::try_from(step).ok()?;
    let keep = |first: u64, points: &[u8], visit: &mut dyn FnMut(u64, &[u8])| {
        let skip = first.next_multiple_of(step) - first;
        (first..)
            .zip(points.chunks_exact(size))
            .skip(skip as usize)
            .step_by(every)
            .filter(|(_, p)| head.is_used(p))
            .for_each(|(i, p)| visit(i, p));
    };
    let leaves_some_out = step > 1 && !order;
    // Some runs at a time when they are noted, for all the cores.
    let blocks = if leaves_some_out { 16 } else { 1 };
    let mut block = vec![0u8; (BLOCK / size).max(1) * size * blocks];
    let mut each_block = |visit: &mut dyn FnMut(u64, &[u8])| {
        if let Some(packed) = &head.packed {
            let give = |first, points: &[u8]| {
                visit(first, points);
                std::io::Result::Ok(())
            };
            return packed.each_block(file, &head, laz::SHOWN, give).ok();
        }
        file.seek(SeekFrom::Start(head.start)).ok()?;
        let mut next = 0u64;
        while next < total {
            let here = ((block.len() / size) as u64).min(total - next);
            let read = &mut block[..here as usize * size];
            file.read_exact(read).ok()?;
            visit(next, read);
            next += here;
        }
        Some(())
    };

    // Once over the points for how many each tile has, and once to put them
    // in their places.
    let tiles = Tiles::new(&head, total / step);
    let mut next = vec![0usize; tiles.columns * tiles.rows + 1];
    let mut wide = false;
    let mut index = leaves_some_out
        .then(|| parts::Index::new(&head, &tiles))
        .flatten();
    each_block(&mut |first, points| {
        if let Some(index) = &mut index {
            index.note(&head, &tiles, first, points);
        }
        keep(first, points, &mut |_, p| {
            let [x, y, _] = head.position(p);
            next[tiles.of(x, y)] += 1;
            wide |= head.rgb(p).is_some_and(|rgb| rgb.iter().any(|v| *v > 255));
        });
    })?;
    let mut kept = 0;
    for tile in &mut next {
        kept += std::mem::replace(tile, kept);
    }
    // Where each starts; the last is where all end.
    let starts = next.clone();
    let mut positions = vec![[0f64; 3]; kept];
    let mut returns = vec![0u16; kept];
    let mut classes = vec![0u8; kept];
    let mut colors = vec![[0u8; 3]; if head.fields.rgb.is_some() { kept } else { 0 }];
    let mut from = vec![0u32; if order { kept } else { 0 }];
    let mut put_in_place = |i: u64, p: &[u8]| {
        let at = head.position(p);
        let next = &mut next[tiles.of(at[0], at[1])];
        // Past the end only if the file changed between the two.
        let Some(place) = positions.get_mut(*next) else {
            return;
        };
        *place = at;
        returns[*next] = intensity(p);
        classes[*next] = head.class(p);
        if order {
            from[*next] = i as u32;
        }
        if let Some(rgb) = head.rgb(p) {
            colors[*next] = rgb.map(|v| eight_bits(v, wide));
        }
        *next += 1;
    };
    each_block(&mut |first, points| keep(first, points, &mut put_in_place))?;

    let ranges = starts.windows(2).map(|ends| ends[0]..ends[1]);
    let ranges: Vec<_> = ranges.filter(|range| !range.is_empty()).collect();
    let mut nodes = Vec::new();
    // Some tiles at a time, as their orders take room.
    for ranges in ranges.chunks(256) {
        let of = |range: &std::ops::Range<usize>| {
            self::nodes(&positions[range.clone()], tiles.side(), range.start)
        };
        let found: Vec<_> = ranges.par_iter().map(of).collect();
        for (range, (places, found)) in ranges.iter().zip(found) {
            put(&mut positions[range.clone()], &places);
            put(&mut returns[range.clone()], &places);
            put(&mut classes[range.clone()], &places);
            if head.fields.rgb.is_some() {
                put(&mut colors[range.clone()], &places);
            }
            if order {
                put(&mut from[range.clone()], &places);
            }
            nodes.extend(found);
        }
    }

    let bounds = bounds_of(&positions)?;
    if colors.iter().all(|c| *c == [0; 3]) {
        colors = Vec::new();
    }
    // 0 and 1 are for points that nobody classified.
    if classes.iter().all(|c| *c < 2) {
        classes = Vec::new();
    }
    let strongest = strongest(&returns);
    let look = parts::Look {
        wide: (!colors.is_empty()).then_some(wide),
        strongest,
        classes: !classes.is_empty(),
    };
    Some(Cloud {
        positions,
        colors,
        intensity: shades(&returns, strongest),
        classes,
        bounds,
        nodes,
        total,
        step,
        crs: coordinate_system(file, &head.records),
        order: from,
        parts: index.map(|index| parts::Parts::new(head, tiles, index, look, step)),
    })
}

/// The strongest of some returns, 0 when no point has one. Scanners use as much
/// of the 16 bits as they like, so that one is white; one in a thousand, a
/// glint, may be past it.
fn strongest(returns: &[u16]) -> usize {
    let mut count = vec![0usize; 1 << 16];
    for v in returns {
        count[usize::from(*v)] += 1;
    }
    let mut glints = returns.len() / 1000;
    let mut top = count.len() - 1;
    while top > 0 && count[top] <= glints {
        glints -= count[top];
        top -= 1;
    }
    top
}

/// Returns in 8 bits, by the strongest one: none when no point has one.
fn shades(returns: &[u16], strongest: usize) -> Vec<u8> {
    let returns = if strongest > 0 { returns } else { &[] };
    returns.iter().map(|v| shade(*v, strongest)).collect()
}

fn shade(v: u16, strongest: usize) -> u8 {
    (usize::from(v) * 255)
        .checked_div(strongest)
        .map_or(0, |shade| shade.min(255) as u8)
}

/// The coordinate system that the records of a file say: as text, as a code
/// among the GeoTIFF keys, or one of its own with a name and a unit.
fn coordinate_system(file: &mut (impl Read + Seek), records: &[Records]) -> Option<Crs> {
    let (mut keys, mut names, mut text) = (Vec::new(), Vec::new(), Vec::new());
    for records in records {
        for record in records.read(file)? {
            let into = match (record.user(), record.number) {
                (b"LASF_Projection", 34735) => &mut keys,
                (b"LASF_Projection", 34737) => &mut names,
                (b"LASF_Projection" | b"liblas", 2112) => &mut text,
                _ => continue,
            };
            into.clear();
            // As much as a record before the points can hold.
            let length = (record.data.end - record.data.start).min(u16::MAX.into());
            file.seek(SeekFrom::Start(record.data.start)).ok()?;
            file.by_ref().take(length).read_to_end(into).ok()?;
        }
    }
    let until_nul = |b: &[u8]| {
        let b = b.split(|b| *b == 0).next().unwrap_or_default();
        String::from_utf8_lossy(b).trim().to_string()
    };
    let (text, names) = (until_nul(&text), until_nul(&names));
    // After the first four numbers, a key each: its number, where its value is
    // (0 for here), how many, and the value.
    let key = |number: u16| {
        let keys = keys.as_chunks::<8>().0.iter().skip(1);
        let mut keys =
            keys.map(|k| std::array::from_fn(|i| u16::from_le_bytes([k[i * 2], k[i * 2 + 1]])));
        keys.find_map(|[key, place, _, value]: [u16; 4]| {
            (key == number && place == 0).then_some(value)
        })
    };
    let unit_key = |number: u16| match key(number)? {
        9001 => Some(6),
        9002 => Some(2),
        9003 => Some(21),
        _ => None,
    };
    // The code of a projected system, else of a geographic one if it is not
    // only the base of a projected one. 32767 is for a system without a code.
    let geographic = || key(2048).filter(|_| key(1024) != Some(1));
    let code = key(3072).or_else(geographic).filter(|code| *code != 32767);
    let plan = horizontal_part(&text);
    let definition = CrsDefinition::from_wkt(plan).ok();
    let definition = definition.or_else(|| CrsDefinition::from_epsg(code?).ok());

    let named = plan.split('"').nth(1).or(names.split('|').next());
    let name = match (&definition, code, named.unwrap_or_default().trim()) {
        (Some(crs), ..) => crs.label(),
        (None, Some(code), "") => format!("EPSG:{code}"),
        (None, Some(code), named) => format!("{named} (EPSG:{code})"),
        (None, None, named) => named.to_string(),
    };
    // The unit that the file says goes before the one of the code.
    let in_degrees = match &definition {
        Some(crs) => crs.is_geographic(),
        None => plan.starts_with("GEO"),
    };
    let unit = last_length(plan)
        .or(unit_key(3076))
        .or_else(|| insunits(definition.as_ref()?.to_meter()))
        .filter(|_| !in_degrees);
    // After the plan in a text, which may not have it.
    let heights = last_length(&text).or(unit_key(4099)).filter(|heights| {
        let size = |unit| insunits_to_mm(unit).unwrap_or(f64::NAN);
        // A foot is nearly the same as another.
        unit.is_some_and(|unit| (size(unit) / size(*heights) - 1.0).abs() > 1e-3)
    });
    (!name.is_empty() || unit.is_some()).then_some(Crs {
        name,
        unit,
        heights,
        definition,
    })
}

/// The unit of the axes in a definition, `UNIT["metre",1]`: its last length,
/// after those of its ellipsoid and its parameters.
fn last_length(wkt: &str) -> Option<i16> {
    let units = wkt.split("UNIT[").skip(1);
    let sizes = units.filter_map(|unit| unit.split([',', ']']).nth(1)?.trim().parse().ok());
    sizes.filter_map(insunits).last()
}

/// The number that INSUNITS has for a unit of so many metres, if it is one of
/// those of surveys.
fn insunits(metres: f64) -> Option<i16> {
    [6, 2, 21].into_iter().find(|unit| {
        let size = insunits_to_mm(*unit).unwrap_or(f64::NAN);
        (size - metres * 1000.0).abs() < 1e-4
    })
}

/// A point for [`TestFile`].
#[cfg(any(test, feature = "test-hooks"))]
#[derive(Clone, Copy, Debug, Default)]
pub struct TestPoint {
    pub at: [i32; 3],
    pub rgb: [u16; 3],
    pub intensity: u16,
    pub class: u8,
    pub withheld: bool,
}

/// A file made by a test.
#[cfg(any(test, feature = "test-hooks"))]
#[derive(Clone, Debug)]
pub struct TestFile {
    pub version: u8,
    pub format: u8,
    pub scale: [f64; 3],
    pub offset: [f64; 3],
    /// Bytes after those of the format, in every point.
    pub extra: usize,
    /// Records between the header and the points: user, number, data.
    pub records: Vec<(&'static str, u16, Vec<u8>)>,
    pub points: Vec<TestPoint>,
}

#[cfg(any(test, feature = "test-hooks"))]
impl TestFile {
    pub fn new(version: u8, format: u8, points: Vec<TestPoint>) -> Self {
        Self {
            version,
            format,
            scale: [0.001; 3],
            offset: [0.0; 3],
            extra: 0,
            records: Vec::new(),
            points,
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let header = match self.version {
            4 => 375usize,
            3 => 235,
            _ => 227,
        };
        let records: usize = self.records.iter().map(|(.., data)| 54 + data.len()).sum();
        let sizes = [20usize, 28, 26, 34, 57, 63, 30, 36, 38, 59, 67];
        let size = sizes[usize::from(self.format)] + self.extra;
        let start = header + records;
        let mut b = vec![0u8; header];
        b[..4].copy_from_slice(b"LASF");
        (b[24], b[25]) = (1, self.version);
        b[94..96].copy_from_slice(&(header as u16).to_le_bytes());
        b[96..100].copy_from_slice(&(start as u32).to_le_bytes());
        b[100..104].copy_from_slice(&(self.records.len() as u32).to_le_bytes());
        b[104] = self.format;
        b[105..107].copy_from_slice(&(size as u16).to_le_bytes());
        // Formats 6 and up are for 1.4, which counts them in 64 bits only.
        if self.format < 6 {
            b[107..111].copy_from_slice(&(self.points.len() as u32).to_le_bytes());
        }
        if self.version == 4 {
            b[247..255].copy_from_slice(&(self.points.len() as u64).to_le_bytes());
        }
        for axis in 0..3 {
            b[131 + axis * 8..139 + axis * 8].copy_from_slice(&self.scale[axis].to_le_bytes());
            b[155 + axis * 8..163 + axis * 8].copy_from_slice(&self.offset[axis].to_le_bytes());
        }
        for axis in 0..3 {
            let along = self.points.iter().map(|p| {
                let integer = f64::from(p.at[axis]);
                integer * self.scale[axis] + self.offset[axis]
            });
            let (from, to) = along.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
            b[179 + axis * 16..187 + axis * 16].copy_from_slice(&to.to_le_bytes());
            b[187 + axis * 16..195 + axis * 16].copy_from_slice(&from.to_le_bytes());
        }
        for (user, number, data) in &self.records {
            let mut record = [0u8; 54];
            record[2..2 + user.len()].copy_from_slice(user.as_bytes());
            record[18..20].copy_from_slice(&number.to_le_bytes());
            record[20..22].copy_from_slice(&(data.len() as u16).to_le_bytes());
            b.extend_from_slice(&record);
            b.extend_from_slice(data);
        }
        for point in &self.points {
            let mut p = vec![0u8; size];
            for axis in 0..3 {
                p[axis * 4..axis * 4 + 4].copy_from_slice(&point.at[axis].to_le_bytes());
            }
            p[12..14].copy_from_slice(&point.intensity.to_le_bytes());
            if self.format < 6 {
                p[15] = (point.class & 31) | if point.withheld { 128 } else { 0 };
            } else {
                p[15] = if point.withheld { 4 } else { 0 };
                p[16] = point.class;
            }
            let rgb = match self.format {
                2 => Some(20),
                3 | 5 => Some(28),
                7 | 8 | 10 => Some(30),
                _ => None,
            };
            if let Some(at) = rgb {
                for (k, value) in point.rgb.iter().enumerate() {
                    p[at + k * 2..at + k * 2 + 2].copy_from_slice(&value.to_le_bytes());
                }
            }
            b.extend_from_slice(&p);
        }
        b
    }

    /// The file in the temp folder, `name` after a number of this process.
    pub fn write(&self, name: &str) -> std::path::PathBuf {
        Self::write_bytes(name, &self.bytes())
    }

    /// [`TestFile::write`] with its points compressed, in chunks of a thousand.
    pub fn write_compressed(&self, name: &str) -> std::path::PathBuf {
        let cut = test_support::Cut::Every(1000);
        Self::write_bytes(name, &test_support::compressed(&self.bytes(), cut))
    }

    fn write_bytes(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("ocs-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).expect("write the file");
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn cloud(bytes: Vec<u8>) -> Option<Cloud> {
        read(&mut Cursor::new(bytes), MOST_POINTS)
    }

    /// Four points that differ in everything, colours and intensity in 16 bits.
    fn points() -> Vec<TestPoint> {
        (0..4i32)
            .map(|i| TestPoint {
                at: [1000 * i, -2000 * i, 300 + i],
                rgb: [65535, 256 * (100 + i as u16), 0],
                intensity: 1000 * (i as u16 + 1),
                class: [2, 5, 6, 9][i as usize],
                withheld: false,
            })
            .collect()
    }

    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9)
    }

    /// The places of the points of a cloud, from west to east.
    fn from_west(cloud: &Cloud) -> Vec<usize> {
        let mut places: Vec<usize> = (0..cloud.positions.len()).collect();
        let x = |i: &usize| cloud.positions[*i][0];
        places.sort_by(|a, b| x(a).total_cmp(&x(b)));
        places
    }

    fn picked<T: Copy>(items: &[T], places: &[usize]) -> Vec<T> {
        places.iter().map(|i| items[*i]).collect()
    }

    #[test]
    fn every_format_of_every_version_reads_back() {
        let versions = |format: u8| match format {
            0 | 1 => 0..=4,
            2 | 3 => 2..=4,
            4 | 5 => 3..=4,
            _ => 4..=4u8,
        };
        for format in 0..=10u8 {
            for version in versions(format) {
                let which = format!("1.{version} format {format}");
                let cloud = cloud(TestFile::new(version, format, points()).bytes()).expect(&which);
                assert_eq!((cloud.total, cloud.positions.len()), (4, 4), "{which}");
                let places = from_west(&cloud);
                for (i, p) in picked(&cloud.positions, &places).iter().enumerate() {
                    let i = i as f64;
                    assert!(near(*p, [i, -2.0 * i, 0.3 + i / 1000.0]), "{which}: {p:?}");
                }
                assert!(near(cloud.bounds[0], [0.0, -6.0, 0.3]), "{which}");
                assert!(near(cloud.bounds[1], [3.0, 0.0, 0.303]), "{which}");
                assert_eq!(picked(&cloud.classes, &places), [2, 5, 6, 9], "{which}");
                // The strongest return is white.
                let intensity = picked(&cloud.intensity, &places);
                assert_eq!(intensity, [63, 127, 191, 255], "{which}");
                let has_rgb = [2, 3, 5, 7, 8, 10].contains(&format);
                let rgb = [[255, 100, 0], [255, 101, 0], [255, 102, 0], [255, 103, 0]];
                if has_rgb {
                    assert_eq!(picked(&cloud.colors, &places), rgb, "{which}");
                } else {
                    assert!(cloud.colors.is_empty(), "{which}");
                }
            }
        }
    }

    /// At the coordinates of a survey a point keeps its millimetres.
    #[test]
    fn survey_coordinates_keep_the_millimetre() {
        let mut file = TestFile::new(2, 0, vec![TestPoint::default(); 1]);
        file.offset = [500_000.0, 6_900_000.0, 0.0];
        file.points[0].at = [123_457, 456_789, 521_003];
        let cloud = cloud(file.bytes()).unwrap();
        let [x, y, z] = cloud.positions[0];
        assert_eq!(
            format!("{x:.3} {y:.3} {z:.3}"),
            "500123.457 6900456.789 521.003"
        );
    }

    /// Formats 6 and up have a byte for the class, the older ones 5 bits of one.
    #[test]
    fn extended_classes_are_kept() {
        let of = |version, format, class| {
            let point = TestPoint {
                class,
                ..Default::default()
            };
            cloud(TestFile::new(version, format, vec![point]).bytes())
                .unwrap()
                .classes
        };
        assert_eq!(of(4, 6, 200), [200]);
        assert_eq!(of(2, 1, 31), [31]);
    }

    /// A class says something above 1: 0 and 1 are for points without one.
    #[test]
    fn points_nobody_classified_have_no_classes() {
        let of = |class| {
            let point = |class| TestPoint {
                class,
                ..Default::default()
            };
            cloud(TestFile::new(2, 0, vec![point(0), point(class)]).bytes())
                .unwrap()
                .classes
        };
        assert!(of(1).is_empty());
        assert_eq!(of(2), [0, 2]);
    }

    /// A 1.4 file counts its points twice, and either count can be 0.
    #[test]
    fn either_count_of_a_1_4_file_counts() {
        let both = TestFile::new(4, 1, points()).bytes();
        let mut old = both.clone();
        old[247..255].fill(0);
        let mut new = both;
        new[107..111].fill(0);
        assert_eq!(cloud(old).unwrap().positions.len(), 4);
        assert_eq!(cloud(new).unwrap().positions.len(), 4);
    }

    #[test]
    fn extra_bytes_after_a_point_are_passed_over() {
        let mut file = TestFile::new(2, 3, points());
        file.extra = 27;
        let cloud = cloud(file.bytes()).unwrap();
        let places = from_west(&cloud);
        assert!(near(cloud.positions[places[3]], [3.0, -6.0, 0.303]));
        assert_eq!(picked(&cloud.classes, &places), [2, 5, 6, 9]);
    }

    /// The format says that a withheld point is not to be used.
    #[test]
    fn withheld_points_are_left_out() {
        for (version, format) in [(2, 3), (4, 7)] {
            let mut file = TestFile::new(version, format, points());
            file.points[1].withheld = true;
            let read = cloud(file.bytes()).unwrap();
            let classes = picked(&read.classes, &from_west(&read));
            assert_eq!(classes, [2, 6, 9], "format {format}");
            assert_eq!(
                (read.colors.len(), read.intensity.len(), read.total),
                (3, 3, 4)
            );
            file.points.iter_mut().for_each(|p| p.withheld = true);
            assert!(cloud(file.bytes()).is_none(), "nothing to show");
        }
    }

    /// Many programs write colours of 8 bits in the fields of 16.
    #[test]
    fn colours_of_8_bits_stay_as_they_are() {
        let of = |rgb: &[[u16; 3]]| {
            let point = |rgb: &[u16; 3]| TestPoint {
                rgb: *rgb,
                ..Default::default()
            };
            cloud(TestFile::new(2, 2, rgb.iter().map(point).collect()).bytes())
                .unwrap()
                .colors
        };
        assert_eq!(
            of(&[[10, 200, 255], [0, 1, 2]]),
            [[10, 200, 255], [0, 1, 2]]
        );
        // One colour past 8 bits says that all are of 16.
        assert_eq!(
            of(&[[10, 200, 255], [25600, 0, 0]]),
            [[0, 0, 0], [100, 0, 0]]
        );
        assert!(of(&[[0; 3]; 2]).is_empty(), "black all over is no colour");
    }

    /// A few returns far stronger than the rest do not leave it black.
    #[test]
    fn a_glint_does_not_darken_the_intensity() {
        let point = |i: i32| TestPoint {
            at: [i, 0, 0],
            intensity: 2000,
            ..Default::default()
        };
        let mut points: Vec<_> = (0..2000).map(point).collect();
        points[7].intensity = 65535;
        points[9].intensity = 1000;
        let read = cloud(TestFile::new(2, 0, points).bytes()).unwrap();
        let intensity = picked(&read.intensity, &from_west(&read));
        assert_eq!((intensity[0], intensity[7], intensity[9]), (255, 255, 127));
        let none = cloud(TestFile::new(2, 0, vec![TestPoint::default(); 3]).bytes()).unwrap();
        assert!(none.intensity.is_empty());
    }

    #[test]
    fn a_cloud_past_the_limit_is_thinned_evenly() {
        let point = |i: i32| TestPoint {
            at: [i, 0, 0],
            ..Default::default()
        };
        let mut file = TestFile::new(2, 0, (0..1000).map(point).collect());
        file.scale = [1.0; 3];
        let cloud = read(&mut Cursor::new(file.bytes()), 300).unwrap();
        assert_eq!(
            (cloud.total, cloud.step, cloud.positions.len()),
            (1000, 4, 250)
        );
        let places = from_west(&cloud).into_iter().enumerate();
        let mut kept = places.map(|(i, place)| cloud.positions[place][0] == 4.0 * i as f64);
        assert!(kept.all(|kept| kept));
    }

    /// The points of a file longer than one of the blocks it is read in.
    #[test]
    fn blocks_leave_no_seam() {
        let point = |i: i32| TestPoint {
            at: [i, 0, 0],
            ..Default::default()
        };
        let mut file = TestFile::new(4, 10, (0..40_000).map(point).collect());
        file.scale = [1.0; 3];
        for most in [MOST_POINTS, 7000] {
            let cloud = read(&mut Cursor::new(file.bytes()), most).unwrap();
            let step = 40_000usize.div_ceil(most) as f64;
            let places = from_west(&cloud).into_iter().enumerate();
            let mut kept = places.map(|(i, place)| cloud.positions[place][0] == step * i as f64);
            assert!(kept.all(|kept| kept));
        }
    }

    /// A view gives its budget to the chunks it shows, so a chunk has to be a
    /// place, whatever the order of the file.
    #[test]
    fn the_points_of_a_place_come_together() {
        let (side, count) = (512, 512 * 512);
        let point = |i: i64| {
            let i = i * 100_003 % count;
            TestPoint {
                at: [(i % side) as i32, (i / side) as i32, 0],
                class: (i % 29) as u8 + 2,
                ..Default::default()
            }
        };
        let mut file = TestFile::new(2, 0, (0..count).map(point).collect());
        file.scale = [1.0; 3];
        let good = file.bytes();
        let mut boxes = vec![good.clone()];
        // Boxes that the points are not in.
        for box_of in [
            [0.0; 6],
            [f64::NAN; 6],
            [1e300, -1e300, 1e-300, 0.0, 0.0, 0.0],
        ] {
            let mut bytes = good.clone();
            for (k, v) in box_of.iter().enumerate() {
                bytes[179 + k * 8..187 + k * 8].copy_from_slice(&v.to_le_bytes());
            }
            boxes.push(bytes);
        }
        for (which, bytes) in boxes.into_iter().enumerate() {
            let cloud = cloud(bytes).unwrap();
            let mut seen = vec![false; count as usize];
            for (p, class) in cloud.positions.iter().zip(&cloud.classes) {
                let i = p[1] as i64 * side + p[0] as i64;
                assert_eq!(i64::from(*class), i % 29 + 2, "its own class");
                seen[i as usize] = true;
            }
            assert!(seen.iter().all(|seen| *seen), "box {which}: every point");
            let chunks = super::super::chunks_of(&cloud.positions, &cloud.nodes);
            assert_eq!(chunks.len(), 8);
            let together = chunks.iter().all(|chunk| {
                let [lo, hi] = chunk.bounds;
                (hi[0] - lo[0]) * (hi[1] - lo[1]) < (count / 8) as f64
            });
            assert!(together || which > 0, "chunks: {chunks:?}");
        }
    }

    /// Every quarter metre over 64 m by 64 m, and one point far above.
    fn yard() -> Vec<TestPoint> {
        let point = |i: i32| TestPoint {
            at: [i % 256 * 250, i / 256 * 250, 7000],
            ..Default::default()
        };
        let mut points: Vec<_> = (0..256 * 256).map(point).collect();
        points[77].at[2] = 90_000;
        points
    }

    /// The points that a distance between them leaves.
    fn thinned(cloud: &Cloud, distance: f64) -> Vec<[f64; 3]> {
        let of_node = |node: &OctreeNode| {
            let keeps = node.thinned(distance);
            let points = cloud.positions[node.range.clone()].iter().enumerate();
            let kept = points.filter(|(place, _)| keeps(*place));
            kept.map(|(_, p)| *p).collect::<Vec<_>>()
        };
        cloud.nodes.iter().flat_map(of_node).collect()
    }

    /// Thinning a cloud to a distance keeps the first points of each node, so
    /// those of a level have to be in cells of their own, and first.
    #[test]
    fn a_node_has_its_points_coarse_level_first() {
        let cloud = cloud(TestFile::new(2, 0, yard()).bytes()).unwrap();
        let ends = cloud.nodes.iter().map(|node| node.range.end);
        let starts = cloud.nodes.iter().map(|node| node.range.start);
        assert!(starts.eq(std::iter::once(0).chain(ends).take(cloud.nodes.len())));
        assert_eq!(cloud.nodes.last().unwrap().range.end, 256 * 256);
        for node in &cloud.nodes {
            let points = &cloud.positions[node.range.clone()];
            let [low, _] = bounds_of(points).unwrap();
            for level in 0..node.levels {
                let size = node.edge / f64::from(1u32 << level);
                let first = &points[..node.cells[level as usize] as usize];
                let cells = first
                    .iter()
                    .map(|p| [0, 1, 2].map(|k| ((p[k] - low[k]) / size) as u32));
                let apart: std::collections::HashSet<_> = cells.collect();
                assert_eq!(apart.len(), first.len(), "level {level} of {node:?}");
            }
        }
    }

    /// As many points as a grid with that distance has, about, all over the
    /// cloud, also with one point at 0,0,0 and in a box that is far too large.
    #[test]
    fn a_distance_between_points_thins_a_cloud_evenly() {
        let mut survey = TestFile::new(2, 0, yard());
        survey.offset = [350_000.0, 1_300_000.0, 0.0];
        let mut stray = survey.clone();
        stray.points[5].at = [-350_000_000, -1_300_000_000, 0];
        let mut large = survey.bytes();
        for (at, value) in [(179, 9e5), (187, -9e5), (195, 9e6), (203, -9e6)] {
            large[at..at + 8].copy_from_slice(&f64::to_le_bytes(value));
        }
        for (which, bytes) in [survey.bytes(), stray.bytes(), large]
            .into_iter()
            .enumerate()
        {
            let cloud = cloud(bytes).unwrap();
            assert_eq!(thinned(&cloud, 0.1).len(), 256 * 256);
            for distance in [0.7, 1.0, 1.4, 2.0] {
                let points = thinned(&cloud, distance);
                let grid = (64.0 / distance).powi(2);
                let share = points.len() as f64 / grid;
                assert!(
                    (0.6..1.7).contains(&share),
                    "{which}, {distance} m: {share}"
                );
                let mut parts = [0u32; 16];
                for [x, y, _] in points {
                    let along = |v: f64, from: f64| (((v - from) / 16.0) as usize).min(3);
                    parts[along(y, 1_300_000.0) * 4 + along(x, 350_000.0)] += 1;
                }
                let (least, most) = (parts.iter().min(), parts.iter().max());
                let even = *least.unwrap() * 2 > *most.unwrap();
                assert!(even, "{which}, {distance} m: {parts:?}");
            }
        }
    }

    /// What the LASzip library writes, so that nothing here rests only on the
    /// files this module makes.
    #[test]
    fn a_file_of_another_writer_is_read() {
        const FORMAT_3: &str = "\
             4c4153460000000000000000000000000000000000000000010200000000000000000000000000000000\
             000000000000000000000000000000004c41537a697020444c4c20332e34207233202831393131313129\
             00000000000000000000e300e30000000000000003220002000000000000000000000000000000000000\
             0000000000fca9f1d24d62503ffca9f1d24d62503ffca9f1d24d62503f00000000c05c15410000000058\
             085841000000000000000014ae4761f15c154100000000c25c1541dd2406f96808584100000050580858\
             4179e92631085880400000000000468040f4010000e20400002ef20700a00f0902000000000000000000\
             00f83f34127856bc9a3930000033090100fcfa0700e803090600000000000000000000f83f00ff000100\
             00";
        const FORMAT_7: &str = "\
             4c4153460000000000000000000000000000000000000000010400000000000000000000000000000000\
             000000000000000000000000000000004c41537a697020444c4c20332e34207233202831393131313129\
             000000000000000000007701770100000000000007240000000000000000000000000000000000000000\
             0000000000fca9f1d24d62503ffca9f1d24d62503ffca9f1d24d62503f00000000c05c15410000000058\
             085841000000000000000014ae4761f15c154100000000c25c1541dd2406f96808584100000050580858\
             4179e9263108588040000000000046804000000000000000000000000000000000000000000200000000\
             000000000000000000000000000000000000000000000000000000000000000000000000000000000000\
             000000000000000000000000000000000000000000000000000000000000000000000000000000000000\
             000000000000000000000000000000000000000000000000000000000000000000000000000000f40100\
             00e20400002ef20700a00f11013e0000000000000000000000f83f34127856bc9a3930000033090100fc\
             fa0700e8031101420000000000000000000000f83f00ff00010000";
        for (text, classes) in [(FORMAT_3, [2, 6]), (FORMAT_7, [62, 66])] {
            let digits: Vec<u32> = text.chars().filter_map(|c| c.to_digit(16)).collect();
            let bytes = digits.as_chunks::<2>().0.iter().map(|d| (d[0] * 16 + d[1]) as u8);
            let cloud = cloud(bytes.collect()).expect("the file");
            let places = from_west(&cloud);
            let positions = picked(&cloud.positions, &places);
            assert!(near(positions[0], [350_000.5, 6_300_001.25, 520.75]));
            assert!(near(positions[1], [350_012.345, 6_300_067.891, 523.004]));
            assert_eq!(picked(&cloud.classes, &places), classes);
            assert_eq!(picked(&cloud.intensity, &places), [255, 63]);
            let rgb = [[0x12, 0x56, 0x9a], [0xff, 0x01, 0]];
            assert_eq!(picked(&cloud.colors, &places), rgb);
        }
    }

    #[test]
    fn a_broken_file_is_refused() {
        let good = TestFile::new(4, 3, points()).bytes();
        assert!(cloud(good.clone()).is_some());
        let changed = |at: usize, with: &[u8]| {
            let mut b = good.clone();
            b[at..at + with.len()].copy_from_slice(with);
            cloud(b)
        };
        assert!(changed(0, b"LASX").is_none(), "another signature");
        assert!(changed(104, &[11]).is_none(), "an unknown format");
        assert!(changed(104, &[3 | 128]).is_none(), "compressed points");
        assert!(
            changed(105, &33u16.to_le_bytes()).is_none(),
            "points too short for the format"
        );
        assert!(
            changed(94, &100u16.to_le_bytes()).is_none(),
            "a header too short"
        );
        assert!(
            changed(96, &u32::MAX.to_le_bytes()).is_none(),
            "points past the end"
        );
        assert!(
            changed(247, &u64::MAX.to_le_bytes()).is_none(),
            "more points than the file holds"
        );
        assert!(changed(131, &0f64.to_le_bytes()).is_none(), "a scale of 0");
        assert!(
            changed(139, &1e300f64.to_le_bytes()).is_none(),
            "points at no number"
        );
        assert!(
            changed(155, &f64::NAN.to_le_bytes()).is_none(),
            "an offset that is no number"
        );
        assert!(
            changed(100, &u32::MAX.to_le_bytes()).is_some(),
            "records that are not there"
        );
        for cut in [0, 3, 100, 226, 300, good.len() - 1] {
            assert!(cloud(good[..cut].to_vec()).is_none(), "cut at {cut}");
        }
        assert!(
            cloud(TestFile::new(2, 0, Vec::new()).bytes()).is_none(),
            "no points"
        );
    }

    fn keys(keys: &[[u16; 4]]) -> Vec<u8> {
        let head = [1, 1, 0, keys.len() as u16];
        head.iter()
            .chain(keys.iter().flatten())
            .flat_map(|v| v.to_le_bytes())
            .collect()
    }

    /// A file says its coordinate system as GeoTIFF keys or as text, and one
    /// of its own only by name and unit.
    #[test]
    fn the_coordinate_system_is_read() {
        let of = |records: &[(&'static str, u16, Vec<u8>)]| {
            let mut file = TestFile::new(2, 0, points());
            file.records = records.to_vec();
            let crs = cloud(file.bytes()).unwrap().crs;
            crs.map(|crs| (crs.name, crs.unit))
        };
        let crs = |name: &str, unit| Some((name.to_string(), unit));
        assert_eq!(of(&[]), None);
        assert_eq!(
            of(&[(
                "LASF_Projection",
                34735,
                keys(&[[1024, 0, 1, 1], [3072, 0, 1, 32719]])
            )]),
            crs("WGS 84 / UTM zone 19S (EPSG:32719)", Some(6))
        );
        // In US survey feet.
        assert_eq!(
            of(&[("LASF_Projection", 34735, keys(&[[3072, 0, 1, 2272]]))])
                .unwrap()
                .1,
            Some(21)
        );
        let own = [
            (
                "LASF_Projection",
                34735,
                keys(&[[3072, 0, 1, 32767], [3076, 0, 1, 9002]]),
            ),
            (
                "LASF_Projection",
                34737,
                b"Site grid|GCS Name = Local||\0".to_vec(),
            ),
        ];
        assert_eq!(of(&own), crs("Site grid", Some(2)));
        let wkt = r#"COMPD_CS["Grid + height",PROJCS["WGS 84 / UTM zone 19S",GEOGCS["WGS 84",DATUM["WGS_1984",SPHEROID["WGS 84",6378137,298.257223563]],PRIMEM["Greenwich",0],UNIT["degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["latitude_of_origin",0],PARAMETER["central_meridian",-69],PARAMETER["scale_factor",0.9996],PARAMETER["false_easting",500000],PARAMETER["false_northing",10000000],UNIT["metre",1],AUTHORITY["EPSG","32719"]],VERT_CS["height",VERT_DATUM["d",2005],UNIT["metre",1]]]"#;
        let text = format!("{wkt}\0").into_bytes();
        for user in ["LASF_Projection", "liblas"] {
            assert_eq!(
                of(&[(user, 2112, text.clone())]),
                crs("WGS 84 / UTM zone 19S (EPSG:32719)", Some(6)),
                "{user}"
            );
        }
        let own = br#"LOCAL_CS["Site grid",UNIT["US survey foot",0.304800609601219]]"#;
        assert_eq!(
            of(&[("LASF_Projection", 2112, own.to_vec())]),
            crs("Site grid", Some(21))
        );
        // A text that is not understood: the unit of its axes is the last one.
        let own = br#"PROJCRS["Site",BASEGEOGCRS["B",DATUM["D",ELLIPSOID["E",6378137,298,LENGTHUNIT["metre",1]]]],CS[Cartesian,2],AXIS["east",east],LENGTHUNIT["foot",0.3048]]"#;
        assert_eq!(
            of(&[("LASF_Projection", 2112, own.to_vec())]),
            crs("Site", Some(2))
        );
        // The heights after the plan, and not in one definition with it.
        let own = br#"PROJCS["Site",UNIT["US survey foot",0.304800609601219]],VERTCS["Sea",UNIT["metre",1]]"#;
        assert_eq!(
            of(&[("LASF_Projection", 2112, own.to_vec())]),
            crs("Site", Some(21))
        );
        // The unit that the file says goes before the one of its code.
        let own = keys(&[[3072, 0, 1, 26986], [3076, 0, 1, 9003]]);
        assert_eq!(
            of(&[("LASF_Projection", 34735, own)]),
            crs("NAD83 / Massachusetts Mainland (EPSG:26986)", Some(21))
        );
        // A code that OCS does not have.
        let own = keys(&[[3072, 0, 1, 1025], [3076, 0, 1, 9001]]);
        assert_eq!(
            of(&[("LASF_Projection", 34735, own)]),
            crs("EPSG:1025", Some(6))
        );
        // Degrees are no length.
        let own = keys(&[[1024, 0, 1, 2], [2048, 0, 1, 4326]]);
        assert_eq!(
            of(&[("LASF_Projection", 34735, own)]),
            crs("WGS 84 (EPSG:4326)", None)
        );
        assert_eq!(
            of(&[("LASF_Projection", 34735, vec![1, 0])]),
            None,
            "keys cut short"
        );
        // Nothing said there keeps the points from being read.
        let (deep, quoted) = ("A[".repeat(30_000), r#"A["]","#.repeat(10_000));
        for text in [deep.into(), quoted.into(), b"A[\xff]".to_vec()] {
            let crs = of(&[("LASF_Projection", 2112, text)]);
            assert!(crs.is_none_or(|(_, unit)| unit.is_none()));
        }
    }

    /// 1.4 can have its records after the points, with a length in 64 bits.
    #[test]
    fn a_record_after_the_points_says_the_coordinate_system() {
        let mut bytes = TestFile::new(4, 6, points()).bytes();
        let start = bytes.len() as u64;
        bytes[235..243].copy_from_slice(&start.to_le_bytes());
        bytes[243..247].copy_from_slice(&1u32.to_le_bytes());
        let keys = keys(&[[3072, 0, 1, 32719]]);
        let mut record = [0u8; 60];
        record[2..17].copy_from_slice(b"LASF_Projection");
        record[18..20].copy_from_slice(&34735u16.to_le_bytes());
        record[20..28].copy_from_slice(&(keys.len() as u64).to_le_bytes());
        bytes.extend(record);
        bytes.extend(keys);
        let name = |bytes: &[u8]| cloud(bytes.to_vec()).unwrap().crs.map(|crs| crs.name);
        let said = Some("WGS 84 / UTM zone 19S (EPSG:32719)".to_string());
        assert_eq!(name(&bytes), said);
        // One that says to be longer than any file.
        let length = start as usize + 20;
        bytes[length..length + 8].fill(255);
        assert_eq!(name(&bytes), said);
        bytes[235..243].fill(255);
        assert_eq!(name(&bytes), None);
    }

    /// Heights can be in another unit than the plan, but one foot is as good
    /// as the other.
    #[test]
    fn the_unit_of_the_heights_is_said_when_it_is_another() {
        let of = |plan: u16, heights: u16| {
            let mut file = TestFile::new(2, 0, points());
            let keys = keys(&[[3072, 0, 1, plan], [4099, 0, 1, heights]]);
            file.records = vec![("LASF_Projection", 34735, keys)];
            cloud(file.bytes()).unwrap().crs.unwrap().heights
        };
        assert_eq!(of(32719, 9001), None);
        assert_eq!(of(32719, 9002), Some(2));
        assert_eq!(of(2272, 9002), None);
        assert_eq!(of(2272, 9001), Some(6));
    }
}
