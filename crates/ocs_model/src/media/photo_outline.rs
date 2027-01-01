//! The outline of the photo inside a raster whose surroundings are painted
//! white or black, as an orthophoto of a flown strip is: the polygon a clip
//! boundary needs to hide the painted part.
//!
//! Only paint that reaches the border of the raster is background, so a white
//! roof or a black shadow inside the photo stays. The exception is a gap too
//! large to be either, as between strips flown around an area.

use std::collections::VecDeque;

/// How far from pure white or black a channel of the paint may be. Lossy
/// formats do not give the paint back exactly.
const TOLERANCE: u8 = 24;
/// The outline runs this many pixels inside the photo: its edge pixels are
/// blended with the paint.
const INSET: usize = 2;
/// How far, in pixels, the simplified outline may leave the traced one.
const SLACK: f64 = 1.5;
/// Most vertices of the outline: it stays editable by its grips.
const MAX_VERTICES: usize = 500;
/// Parts smaller than this share of the largest part are specks.
const PART_SHARE: f64 = 0.01;
/// A raster that falls into more parts than this holds no photo: it is a scan
/// of a drawing or a text, each symbol a part of its own.
const MAX_PARTS: usize = 100;
/// Paint enclosed by the photo is a gap from this share of the photo on.
const GAP_SHARE: f64 = 0.05;
/// Less paint than this share of the raster is not worth a boundary.
const PAINT_SHARE: f64 = 0.002;

/// The closed outline of the photo in `rgba` (`width × height`, top row
/// first), in pixels from the top-left corner, without repeating the first
/// vertex. Separate parts, and the gaps in them, are joined by a bridge that
/// encloses no area.
/// `None` when no paint surrounds the photo, nothing but paint is there, or
/// what is there is many small parts.
pub fn photo_outline(rgba: &[u8], width: usize, height: usize) -> Option<Vec<[f64; 2]>> {
    let area = width.checked_mul(height)?;
    if width < 8 || height < 8 || rgba.len() < area.checked_mul(4)? {
        return None;
    }
    let mut hidden = vec![false; area];
    for paint in [[255 - TOLERANCE, 255], [0, TOLERANCE]] {
        let mask: Vec<bool> = rgba[..area * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[3] == 0 || p[..3].iter().all(|c| (paint[0]..=paint[1]).contains(c)))
            .collect();
        let reach = (width.max(height) / 1500).max(1);
        // Paint is wide: thin runs of the same colour that lead from it into
        // the photo (a shadow, a road's edge) are left out.
        let mut enclosed = shrink(&mask, width, height, reach);
        let mut core = take_reaching_border(&mut enclosed, width, height);
        let photo = mask.iter().filter(|m| !**m).count();
        add_gaps(&mut core, enclosed, width, (photo as f64 * GAP_SHARE) as usize);
        if core.iter().filter(|c| **c).count() as f64 >= area as f64 * PAINT_SHARE {
            for (h, c) in hidden.iter_mut().zip(grow(&core, width, height, reach + INSET)) {
                *h |= c;
            }
        }
    }
    if !hidden.contains(&true) {
        return None;
    }
    let photo: Vec<bool> = hidden.iter().map(|h| !h).collect();
    let mut traced = part_outlines(&photo, width, height);
    if traced.is_empty() {
        return None;
    }
    // What is left of the hidden pixels without the border's are the gaps.
    take_reaching_border(&mut hidden, width, height);
    traced.extend(part_outlines(&hidden, width, height));
    if traced.len() > MAX_PARTS {
        return None;
    }
    let mut slack = SLACK;
    let rings = loop {
        let rings: Vec<_> = traced.iter().map(|ring| simplified(ring, slack)).collect();
        if rings.iter().map(Vec::len).sum::<usize>() <= MAX_VERTICES {
            break rings;
        }
        slack *= 1.5;
    };
    let rings = rings.into_iter().filter(|ring| ring.len() >= 3).collect();
    joined(rings)
}

/// `mask` where the whole square of `reach` around a pixel is set; outside
/// the raster counts as set.
fn shrink(mask: &[bool], width: usize, height: usize, reach: usize) -> Vec<bool> {
    let inverse: Vec<bool> = mask.iter().map(|m| !m).collect();
    grow(&inverse, width, height, reach)
        .into_iter()
        .map(|m| !m)
        .collect()
}

/// `mask` with every set pixel spread over the square of `reach` around it.
fn grow(mask: &[bool], width: usize, height: usize, reach: usize) -> Vec<bool> {
    // Rows, then columns: per line, how far the last set pixel is.
    let mut rows = vec![false; mask.len()];
    for (from, to) in mask.chunks_exact(width).zip(rows.chunks_exact_mut(width)) {
        let mut left = 0;
        for x in 0..width + reach {
            if x < width && from[x] {
                left = 2 * reach + 1;
            }
            if left > 0 {
                left -= 1;
                if x >= reach {
                    to[x - reach] = true;
                }
            }
        }
    }
    let mut out = vec![false; mask.len()];
    let mut left = vec![0usize; width];
    for y in 0..height + reach {
        for x in 0..width {
            if y < height && rows[y * width + x] {
                left[x] = 2 * reach + 1;
            }
            if left[x] > 0 {
                left[x] -= 1;
                if y >= reach {
                    out[(y - reach) * width + x] = true;
                }
            }
        }
    }
    out
}

/// Visit the pixels joined to `queue` by their sides through set pixels,
/// taking each out of `mask`.
fn flood(mask: &mut [bool], width: usize, queue: &mut VecDeque<usize>, mut visit: impl FnMut(usize)) {
    while let Some(at) = queue.pop_front() {
        visit(at);
        let x = at % width;
        for next in [
            (x > 0).then(|| at - 1),
            (x + 1 < width).then_some(at + 1),
            at.checked_sub(width),
            (at + width < mask.len()).then_some(at + width),
        ]
        .into_iter()
        .flatten()
        {
            if std::mem::take(&mut mask[next]) {
                queue.push_back(next);
            }
        }
    }
}

/// Take the parts of `mask` that touch the raster's border out of it.
fn take_reaching_border(mask: &mut [bool], width: usize, height: usize) -> Vec<bool> {
    let mut queue = VecDeque::new();
    let border = (0..width)
        .flat_map(|x| [x, (height - 1) * width + x])
        .chain((0..height).flat_map(|y| [y * width, y * width + width - 1]));
    for at in border {
        if std::mem::take(&mut mask[at]) {
            queue.push_back(at);
        }
    }
    let mut taken = vec![false; mask.len()];
    flood(mask, width, &mut queue, |at| taken[at] = true);
    taken
}

/// Add to `core` the parts of `enclosed` of at least `least` pixels.
fn add_gaps(core: &mut [bool], mut enclosed: Vec<bool>, width: usize, least: usize) {
    let mut queue = VecDeque::new();
    let mut part = Vec::new();
    for at in 0..enclosed.len() {
        if std::mem::take(&mut enclosed[at]) {
            queue.push_back(at);
            part.clear();
            flood(&mut enclosed, width, &mut queue, |p| part.push(p));
            if part.len() >= least.max(1) {
                part.iter().for_each(|&p| core[p] = true);
            }
        }
    }
}

/// The outer outline of each part of `photo` that is no speck, largest part
/// first, along the pixels' edges.
fn part_outlines(photo: &[bool], width: usize, height: usize) -> Vec<Vec<[f64; 2]>> {
    let mut left = photo.to_vec();
    let mut label = vec![0u32; photo.len()];
    let mut parts: Vec<(usize, usize)> = Vec::new();
    let mut queue = VecDeque::new();
    for at in 0..photo.len() {
        if std::mem::take(&mut left[at]) {
            queue.push_back(at);
            let mut size = 0;
            let id = parts.len() as u32 + 1;
            flood(&mut left, width, &mut queue, |p| {
                label[p] = id;
                size += 1;
            });
            parts.push((size, at));
        }
    }
    let largest = parts.iter().map(|p| p.0).max().unwrap_or(0);
    let least = (largest as f64 * PART_SHARE).max(16.0);
    let mut kept: Vec<_> = parts
        .iter()
        .enumerate()
        .filter(|(_, part)| part.0 as f64 >= least)
        .collect();
    kept.sort_by_key(|(_, part)| std::cmp::Reverse(part.0));
    kept.into_iter()
        .map(|(i, &(_, first))| trace(&label, i as u32 + 1, first, width, height))
        .collect()
}

/// Walk around part `id` with it on the right hand, from the top-left corner
/// of its `first` pixel (the leftmost of its top row). Only corners are kept.
fn trace(label: &[u32], id: u32, first: usize, width: usize, height: usize) -> Vec<[f64; 2]> {
    let inside = |x: i64, y: i64| {
        x >= 0
            && y >= 0
            && x < width as i64
            && y < height as i64
            && label[y as usize * width + x as usize] == id
    };
    let start = ((first % width) as i64, (first / width) as i64);
    let (mut x, mut y) = start;
    // Right, down, left, up.
    let steps = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    let mut dir = 0usize;
    let mut ring = vec![[x as f64, y as f64]];
    loop {
        x += steps[dir].0;
        y += steps[dir].1;
        if (x, y) == start {
            return ring;
        }
        // The two pixels ahead of the corner reached.
        let (ahead_right, ahead_left) = match dir {
            0 => (inside(x, y), inside(x, y - 1)),
            1 => (inside(x - 1, y), inside(x, y)),
            2 => (inside(x - 1, y - 1), inside(x - 1, y)),
            _ => (inside(x, y - 1), inside(x - 1, y - 1)),
        };
        // Pixels touching by a corner only are not joined.
        let turn = if !ahead_right {
            1
        } else if ahead_left {
            3
        } else {
            0
        };
        if turn != 0 {
            ring.push([x as f64, y as f64]);
            dir = (dir + turn) % 4;
        }
    }
}

/// `ring` with the vertices closer than `slack` to the simpler line dropped.
fn simplified(ring: &[[f64; 2]], slack: f64) -> Vec<[f64; 2]> {
    let apart = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let Some(half) = (0..ring.len())
        .max_by(|&a, &b| apart(ring[a], ring[0]).total_cmp(&apart(ring[b], ring[0])))
        .filter(|&i| i > 0)
    else {
        return ring.to_vec();
    };
    let at = |i: usize| ring[i % ring.len()];
    let mut keep = vec![false; ring.len()];
    keep[0] = true;
    keep[half] = true;
    let mut spans = vec![(0, half), (half, ring.len())];
    while let Some((from, to)) = spans.pop() {
        let (a, b) = (at(from), at(to));
        let (d, len) = ([b[0] - a[0], b[1] - a[1]], apart(a, b));
        let off = |p: [f64; 2]| {
            let v = [p[0] - a[0], p[1] - a[1]];
            let t = if len > 0.0 {
                ((v[0] * d[0] + v[1] * d[1]) / (len * len)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (v[0] - d[0] * t).hypot(v[1] - d[1] * t)
        };
        let far = (from + 1..to)
            .map(|i| (i, off(at(i))))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, distance)) = far {
            if distance > slack {
                keep[i] = true;
                spans.extend([(from, i), (i, to)]);
            }
        }
    }
    ring.iter()
        .zip(keep)
        .filter_map(|(p, keep)| keep.then_some(*p))
        .collect()
}

/// The rings as one: each is reached from the ones before it by the shortest
/// line between two vertices, walked there and back.
fn joined(mut rings: Vec<Vec<[f64; 2]>>) -> Option<Vec<[f64; 2]>> {
    if rings.is_empty() {
        return None;
    }
    let mut whole = rings.remove(0);
    while !rings.is_empty() {
        let mut best = (f64::INFINITY, 0, 0, 0);
        for (r, ring) in rings.iter().enumerate() {
            for (j, q) in ring.iter().enumerate() {
                for (i, p) in whole.iter().enumerate() {
                    let distance = (p[0] - q[0]).hypot(p[1] - q[1]);
                    if distance < best.0 {
                        best = (distance, r, i, j);
                    }
                }
            }
        }
        let (_, r, i, j) = best;
        let ring = rings.remove(r);
        let back = whole[i];
        let visit = ring[j..].iter().chain(&ring[..=j]).copied().chain([back]);
        whole.splice(i + 1..i + 1, visit);
    }
    Some(whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 200;
    const H: usize = 120;

    /// A raster painted `paint` with grey where `photo` says.
    fn raster(paint: u8, photo: impl Fn(usize, usize) -> bool) -> Vec<u8> {
        (0..W * H)
            .flat_map(|i| {
                let v = if photo(i % W, i / W) { 120 } else { paint };
                [v, v, v, 255]
            })
            .collect()
    }

    fn holds(ring: &[[f64; 2]], x: f64, y: f64) -> bool {
        let mut inside = false;
        for (i, a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
                inside = !inside;
            }
        }
        inside
    }

    #[test]
    fn a_painted_surround_is_left_out_white_or_black_even_off_pure() {
        for paint in [255, 246, 0, 9] {
            let rgba = raster(paint, |x, y| (40..160).contains(&x) && (30..90).contains(&y));
            let ring = photo_outline(&rgba, W, H).expect("an outline");
            assert_eq!(ring.len(), 4, "{ring:?}");
            let xs = ring.iter().map(|p| p[0]);
            assert_eq!(xs.clone().fold(f64::INFINITY, f64::min), 42.0);
            assert_eq!(xs.fold(0.0, f64::max), 158.0);
        }
    }

    #[test]
    fn a_white_roof_inside_the_photo_stays() {
        let rgba = raster(255, |x, y| {
            (40..160).contains(&x)
                && (30..90).contains(&y)
                && !((85..105).contains(&x) && (52..68).contains(&y))
        });
        let ring = photo_outline(&rgba, W, H).expect("an outline");
        assert_eq!(ring.len(), 4);
        assert!(holds(&ring, 95.0, 60.0));
    }

    #[test]
    fn a_gap_too_large_for_a_roof_is_left_out() {
        let rgba = raster(255, |x, y| {
            (20..180).contains(&x)
                && (10..110).contains(&y)
                && !((40..160).contains(&x) && (30..90).contains(&y))
        });
        let ring = photo_outline(&rgba, W, H).expect("an outline");
        assert!(!holds(&ring, 100.0, 60.3));
        assert!(holds(&ring, 30.0, 60.3) && holds(&ring, 170.0, 60.3));
        assert!(holds(&ring, 100.0, 20.3) && holds(&ring, 100.0, 100.3));
    }

    #[test]
    fn a_thin_line_of_the_paint_colour_does_not_open_the_photo() {
        // One pixel wide, from the surround to a wide white roof.
        let rgba = raster(255, |x, y| {
            (40..160).contains(&x)
                && (30..90).contains(&y)
                && !(x < 85 && y == 60)
                && !((85..105).contains(&x) && (52..68).contains(&y))
        });
        let ring = photo_outline(&rgba, W, H).expect("an outline");
        assert!(holds(&ring, 95.0, 60.0));
        assert!(!holds(&ring, 20.0, 60.0));
    }

    #[test]
    fn parts_apart_share_one_outline_and_the_gap_stays_out() {
        let rgba = raster(0, |x, y| {
            (20..100).contains(&y) && ((20..80).contains(&x) || (120..180).contains(&x))
        });
        let ring = photo_outline(&rgba, W, H).expect("an outline");
        assert!(holds(&ring, 50.0, 60.0) && holds(&ring, 150.0, 60.0));
        assert!(!holds(&ring, 100.0, 60.3) && !holds(&ring, 100.0, 21.7));
    }

    /// Every part keeps at least two vertices however much it is simplified,
    /// so the search for an outline of few vertices never ended here.
    #[test]
    fn a_scan_of_many_symbols_has_no_outline() {
        let (width, height) = (600, 600);
        let rgba: Vec<u8> = (0..width * height)
            .flat_map(|i| {
                let symbol = (i % width) % 30 >= 10 && (i / width) % 30 >= 10;
                let v = if symbol { 120 } else { 255 };
                [v, v, v, 255]
            })
            .collect();
        assert!(photo_outline(&rgba, width, height).is_none());
    }

    #[test]
    fn no_outline_without_a_surround_or_without_a_photo() {
        assert!(photo_outline(&raster(255, |_, _| true), W, H).is_none());
        assert!(photo_outline(&raster(255, |_, _| false), W, H).is_none());
        assert!(photo_outline(&[0; 16], 2, 2).is_none());
    }
}
