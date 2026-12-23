//! A TIN surface's mesh where the codec cannot tell what comes before it.
//!
//! The mesh follows the text "MMS01" in the surface's record. The codec
//! gets there by reading the surface's definitions, and gives up on some
//! forms of the block between them and that text, though the mesh itself is
//! kept as in every surface: this finds the text instead. It takes a mesh
//! only when every index in it holds.

use document::classes::civil::{TinSurface, TinTriangle, TinVertex};
use document::types::Vector3;

const MARK: &[u8] = b"MMS01";
/// A bounding corner's flag, one of which each corner carries.
const CORNER: i32 = 0x40;
/// A deleted triangle, which keeps its place without vertices.
const DELETED: i32 = 0x4;

/// Values packed without regard for byte bounds.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn byte(&mut self) -> Option<u8> {
        let (i, shift) = (self.at / 8, self.at % 8);
        let high = u16::from(*self.data.get(i)?) << 8;
        let low = match shift {
            0 => 0,
            _ => u16::from(*self.data.get(i + 1)?),
        };
        self.at += 8;
        Some(((high | low) >> (8 - shift)) as u8)
    }

    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let mut out = [0; N];
        for b in &mut out {
            *b = self.byte()?;
        }
        Some(out)
    }

    fn long(&mut self) -> Option<i32> {
        self.bytes().map(i32::from_le_bytes)
    }

    fn real(&mut self) -> Option<f64> {
        self.bytes().map(f64::from_le_bytes).filter(|v| v.is_finite())
    }

    /// A count: whole, one byte or 0, as its two leading bits say.
    fn count(&mut self) -> Option<usize> {
        let mut bit = || {
            let b = *self.data.get(self.at / 8)? >> (7 - self.at % 8) & 1;
            self.at += 1;
            Some(b)
        };
        match (bit()?, bit()?) {
            (0, 0) => self.long().and_then(|v| usize::try_from(v).ok()),
            (0, 1) => self.byte().map(usize::from),
            (1, 0) => Some(0),
            _ => None,
        }
    }
}

/// The first mesh in a surface's record. `None` without one, and for the
/// four corners alone a surface that was never built keeps.
pub(super) fn mesh(record: &[u8]) -> Option<TinSurface> {
    (0..8)
        .filter_map(|shift| {
            let mut first = 0;
            loop {
                let at = first + find(&record[first..], shift)?;
                let start = (at + MARK.len()) * 8 + shift;
                if let Some(found) = read(record, start) {
                    return Some((start, found));
                }
                first = at + 1;
            }
        })
        .min_by_key(|(start, _)| *start)
        .map(|(_, found)| found)
}

/// The byte whose bit `shift` starts the mark.
fn find(data: &[u8], shift: usize) -> Option<usize> {
    let at = |i: usize| match shift {
        0 => data[i],
        _ => data[i] << shift | data[i + 1] >> (8 - shift),
    };
    (0..data.len().checked_sub(MARK.len())?).find(|i| MARK.iter().enumerate().all(|(k, c)| at(i + k) == *c))
}

fn read(data: &[u8], start: usize) -> Option<TinSurface> {
    let mut bits = Bits { data, at: start };
    let room = |bits: &Bits<'_>, n: usize, size: usize| n.checked_mul(size).is_some_and(|b| bits.at + b * 8 <= data.len() * 8);
    let count = bits.count()?;
    let mut corners = [0u32; 4];
    for c in &mut corners {
        *c = u32::try_from(bits.count()?).ok().filter(|c| (*c as usize) < count)?;
    }
    if count < 5 || !room(&bits, count, 32) {
        return None;
    }
    let mut vertices = Vec::with_capacity(count);
    for _ in 0..count {
        vertices.push(TinVertex {
            flags: bits.long()?,
            triangle: bits.long()?,
            position: Vector3::new(bits.real()?, bits.real()?, bits.real()?),
        });
    }
    if corners.iter().any(|c| vertices[*c as usize].flags & CORNER == 0) {
        return None;
    }
    let total = bits.count()?;
    if total == 0 || !room(&bits, total, 32) {
        return None;
    }
    let mut triangles = Vec::with_capacity(total);
    for _ in 0..total {
        let mut v = [0; 8];
        for x in &mut v {
            *x = bits.long()?;
        }
        let deleted = v[6] & DELETED != 0;
        let held = |x: i32| usize::try_from(x).is_ok_and(|x| x < count) || (deleted && x == -1);
        let beside = |x: i32| x == -1 || usize::try_from(x).is_ok_and(|x| x < total);
        if !v[..3].iter().all(|x| held(*x)) || !v[3..6].iter().all(|x| beside(*x)) {
            return None;
        }
        triangles.push(TinTriangle {
            vertices: [v[0] as u32, v[1] as u32, v[2] as u32],
            neighbors: [v[3], v[4], v[5]],
            flags: v[6],
        });
    }
    Some(TinSurface {
        vertices,
        triangles,
        corners,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record of `before` bits, the mark, and a square of two triangles
    /// among four corners.
    fn record(before: usize, change: impl Fn(&mut Vec<i32>)) -> Vec<u8> {
        let mut bits: Vec<u8> = (0..before).map(|i| (i % 3 == 0) as u8).collect();
        let byte = |bits: &mut Vec<u8>, b: u8| bits.extend((0..8).rev().map(|i| b >> i & 1));
        let count = |bits: &mut Vec<u8>, n: u8| {
            bits.extend([0, 1]);
            (0..8).rev().for_each(|i| bits.push(n >> i & 1));
        };
        MARK.iter().for_each(|b| byte(&mut bits, *b));
        count(&mut bits, 8);
        (0..4).for_each(|c| count(&mut bits, c));
        for v in 0..8 {
            let flags = if v < 4 { CORNER } else { 0x80 };
            for x in [flags, 0] {
                x.to_le_bytes().iter().for_each(|b| byte(&mut bits, *b));
            }
            for x in [f64::from(v % 2), f64::from(v / 2), 7.5] {
                x.to_le_bytes().iter().for_each(|b| byte(&mut bits, *b));
            }
        }
        count(&mut bits, 2);
        let mut longs = vec![4, 5, 6, 1, -1, -1, 0, 0, 5, 7, 6, -1, -1, 0, 0, 0];
        change(&mut longs);
        for x in longs {
            x.to_le_bytes().iter().for_each(|b| byte(&mut bits, *b));
        }
        bits.chunks(8).map(|c| c.iter().enumerate().fold(0, |a, (i, b)| a | b << (7 - i))).collect()
    }

    #[test]
    fn a_mesh_is_found_at_any_bit() {
        for before in 90..98 {
            let found = mesh(&record(before, |_| {})).expect("the mesh is there");
            assert_eq!(found.vertices.len(), 8);
            assert_eq!(found.corners, [0, 1, 2, 3]);
            assert_eq!(found.triangles[1].vertices, [5, 7, 6]);
            assert_eq!(found.vertices[7].position, Vector3::new(1.0, 3.0, 7.5));
        }
    }

    #[test]
    fn an_index_that_does_not_hold_is_no_mesh() {
        assert!(mesh(&record(90, |t| t[0] = 8)).is_none(), "no such vertex");
        assert!(mesh(&record(90, |t| t[3] = 2)).is_none(), "no such neighbor");
        assert!(mesh(&record(90, |t| t[0] = -1)).is_none(), "only a deleted triangle has no vertex");
        assert!(mesh(&record(90, |_| {})[..200]).is_none(), "cut short");
        assert!(mesh(b"").is_none());
    }
}
