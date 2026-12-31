//! Render off the UI thread. The raster is for the window only; the CAD
//! handoff keeps the original unrounded lines and contributor evidence.
use super::{PlanIndex, Stroke};

#[cfg_attr(target_arch = "wasm32", derive(serde::Serialize, serde::Deserialize))]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    #[cfg_attr(target_arch = "wasm32", serde(with = "serde_bytes"))]
    pub rgba: Vec<u8>,
}

pub fn range(index: &PlanIndex) -> [f64; 2] {
    let [lo, hi] = index.bounds();
    let top = hi[2] + index.origin_z();
    let bottom = lo[2] + index.origin_z();
    let margin = ((top - bottom) * 0.07).clamp(0.9, 1.8);
    [bottom - margin, top + margin]
}

pub type Extent = [[f64; 2]; 2];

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
            // The browser samples the image without mipmaps. At 1x DPI the
            // fitted viewer skips about four texels between adjacent samples.
            // Keep a dim outer stroke so a horizontal wall cannot disappear
            // between samples. The guide and vector output remain untouched.
            #[cfg(target_arch = "wasm32")]
            if self.width == 800 || self.width == 1600 {
                let radius: isize = if self.width == 1600 { 2 } else { 1 };
                for dy in -radius..=radius {
                    for dx in -radius..=radius {
                        let (u, v) = (x + dx, y + dy);
                        if u < 0 || v < 0 || u >= self.width as isize || v >= self.height as isize {
                            continue;
                        }
                        let i = v as usize * self.width + u as usize;
                        let outer = dx.abs().max(dy.abs()) == radius;
                        let color = if outer { ink } else { ink + 3 };
                        self.data[i] = self.data[i].max(color);
                    }
                }
                continue;
            }
            self.data[j] = self.data[j].max(ink);
        }
    }
    fn finish(self, side: bool) -> Pixels {
        let mut pixels = vec![0u8; self.width * self.height * 4];
        for (i, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let mut k = self.data[i];
            if !cfg!(target_arch = "wasm32") && !side && i > self.width && i % self.width != 0 {
                k = k.max(self.data[i - 1]).max(self.data[i - self.width]);
            }
            pixel.copy_from_slice(match k {
                2 if cfg!(target_arch = "wasm32") => &[196, 137, 76, 255],
                1 if !side && cfg!(target_arch = "wasm32") => &[108, 141, 166, 255],
                2 | 5 => &[255, 181, 99, 255],
                3 => &[158, 191, 212, 255],
                1 if side => &[48, 74, 95, 255],
                1 | 4 => &[175, 212, 237, 255],
                _ => &[21, 32, 45, 255],
            });
        }
        Pixels {
            width: self.width as u32,
            height: self.height as u32,
            rgba: pixels,
        }
    }
}

/// A fixed frame across quick and exact results keeps the model stationary.
pub fn plan(strokes: &[Stroke], frame: Option<Extent>, full: bool) -> (Pixels, Option<Extent>) {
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

pub const SIDE_WIDTH: u32 = 480;
pub const SIDE_HEIGHT: u32 = 1024;
pub fn side(index: &PlanIndex, [bottom, top]: [f64; 2]) -> Pixels {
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

/// Plan reference for positioning a vertical drawing. Map the original XY
/// strokes into the same local frame as the section and mute uncut lines.
/// This image is independent of the vertical direction and has no CAD use.
pub fn top(model: &super::PlanModel, strokes: impl Iterator<Item = Stroke>) -> Pixels {
    let [cx, cy] = super::vertical::center(model);
    let scale = 240. / super::Vertical::default().radius(model);
    let mut image = Ink::new(480, 480);
    let point = |[x, y]: [f64; 2]| [240. + (x - cx) * scale, 240. - (y - cy) * scale];
    for line in strokes {
        image.line(line.ends.map(point), if line.cut { 3 } else { 1 });
    }
    // A cut must survive downsampling to the small locator at 1x DPI.
    let mut out = Ink::new(image.width, image.height);
    for (i, &color) in image.data.iter().enumerate() {
        if color == 0 {
            continue;
        }
        let (x, y) = (i % image.width, i / image.width);
        let r = if color == 3 { 2 } else { 1 };
        for row in y.saturating_sub(r)..=(y + r).min(image.height - 1) {
            for col in x.saturating_sub(r)..=(x + r).min(image.width - 1) {
                let v = &mut out.data[row * image.width + col];
                *v = color.max(*v);
            }
        }
    }
    out.finish(true)
}
