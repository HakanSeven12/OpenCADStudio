//! Render off the UI thread. The raster is for the window only; the CAD
//! handoff keeps the original unrounded lines and contributor evidence.
use crate::ifc_plan::preview::{PlanIndex, Stroke};
use iced::widget::image::Handle;

pub(super) type Extent = [[f64; 2]; 2];

struct Ink {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

impl Ink {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![0; width * height],
        }
    }
    fn line(&mut self, [a, b]: [[f64; 2]; 2], ink: u8) {
        let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
        let n = (dx.abs().max(dy.abs()).ceil() as usize).clamp(1, self.width + self.height);
        for i in 0..=n {
            let t = i as f64 / n as f64;
            let x = (a[0] + dx * t).round() as isize;
            let y = (a[1] + dy * t).round() as isize;
            if x < 0 || y < 0 || x >= self.width as isize || y >= self.height as isize {
                continue;
            }
            let j = y as usize * self.width + x as usize;
            self.data[j] = self.data[j].max(ink);
        }
    }
    fn finish(self, side: bool) -> Handle {
        let mut pixels = vec![0u8; self.width * self.height * 4];
        for (i, pixel) in pixels.chunks_exact_mut(4).enumerate() {
            let mut k = self.data[i];
            if !side && i > self.width && i % self.width != 0 {
                k = k.max(self.data[i - 1]).max(self.data[i - self.width]);
            }
            pixel.copy_from_slice(match k {
                2 => &[255, 181, 99, 255],
                3 => &[158, 191, 212, 255],
                1 if side => &[48, 74, 95, 255],
                1 => &[175, 212, 237, 255],
                _ => &[21, 32, 45, 255],
            });
        }
        Handle::from_rgba(self.width as u32, self.height as u32, pixels)
    }
}

/// A fixed frame across quick and exact results keeps the model stationary.
pub(super) fn plan(
    strokes: &[Stroke],
    frame: Option<Extent>,
    full: bool,
) -> (Handle, Option<Extent>) {
    let (w, h) = if full { (1600, 1440) } else { (800, 720) };
    let mut image = Ink::new(w, h);
    if strokes.is_empty() {
        return (image.finish(false), frame);
    }
    let [lo, hi] = {
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for p in strokes.iter().flat_map(|s| s.ends) {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        // Expand if a new level reveals geometry beyond the initial frame.
        // Never shrink between a sketch and its exact replacement.
        if let Some([a, b]) = frame {
            for i in 0..2 {
                lo[i] = lo[i].min(a[i]);
                hi[i] = hi[i].max(b[i]);
            }
        }
        [lo, hi]
    };
    let extent = [(hi[0] - lo[0]).max(0.01), (hi[1] - lo[1]).max(0.01)];
    let scale = 0.94 * (w as f64 / extent[0]).min(h as f64 / extent[1]);
    let map = |[x, y]: [f64; 2]| {
        [
            w as f64 * 0.5 + (x - lo[0] - extent[0] * 0.5) * scale,
            h as f64 * 0.5 - (y - lo[1] - extent[1] * 0.5) * scale,
        ]
    };
    for s in strokes {
        image.line(s.ends.map(map), if s.cut { 2 } else { 1 });
    }
    (image.finish(false), Some([lo, hi]))
}

pub(super) const SIDE_WIDTH: u32 = 480;
pub(super) const SIDE_HEIGHT: u32 = 1024;
pub(super) fn side(index: &PlanIndex, [bottom, top]: [f64; 2]) -> Handle {
    let [lo, hi] = index.bounds();
    let mut image = Ink::new(SIDE_WIDTH as usize, SIDE_HEIGHT as usize);
    let map = |[x, z]: [f64; 2]| {
        [
            f64::from(SIDE_WIDTH - 1) * (x - lo[0]) / (hi[0] - lo[0]).max(1e-6),
            f64::from(SIDE_HEIGHT - 1) * (top - (z + index.origin_z())) / (top - bottom),
        ]
    };
    // One static XZ reference, never reconstructed on a drag.
    for edge in index.side_edges() {
        image.line(edge.map(map), 1);
    }
    // The locator needs a quiet envelope, not every internal mesh edge.
    // Keep the outside of each occupied column, including detached piles.
    let w = image.width;
    let h = image.height;
    let columns: Vec<_> = (0..w)
        .map(|x| {
            let mut ys = (0..h).filter(|y| image.data[y * w + x] != 0);
            ys.next().map(|a| (a, ys.next_back().unwrap_or(a)))
        })
        .collect();
    for (x, span) in columns.iter().enumerate() {
        let Some((a, b)) = *span else { continue };
        for y in a..=b {
            let outer = y < a + 4
                || y + 4 > b
                || [x.wrapping_sub(1), x + 1]
                    .iter()
                    .any(|&i| !matches!(columns.get(i),Some(Some((u,v))) if *u<=y && *v>=y));
            image.data[y * w + x] = if outer { 3 } else { 1 };
        }
    }
    image.finish(true)
}
