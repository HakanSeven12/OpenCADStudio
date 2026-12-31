//! Photographs on their way into a PDF: reduced to the resolution of the plot
//! and encoded as JPEG, once for all the sheets that show them.

use super::jpeg_source::JpegSource;
use ocs_base::par::prelude::*;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

/// How a plot shows the pixels of a picture.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Look {
    pub size: [u32; 2],
    pub use_alpha: bool,
    pub paper_fade: u8,
    /// The file's own JPEG data will do.
    pub as_filed: bool,
    pub jpeg_quality: u8,
}

struct Kept {
    pixels: Weak<Vec<u8>>,
    look: Look,
    jpeg: Arc<JpegSource>,
    used: Instant,
}

/// The pictures plotted last. Each goes once no plot has used it for `stay`,
/// or sooner when its pixels leave the program or `room` bytes are full.
struct Shelf {
    kept: Vec<Kept>,
    stay: Duration,
    room: usize,
    watched: bool,
}

/// Sheets plotted by a command each follow within a minute.
static SHELF: Mutex<Shelf> = Mutex::new(Shelf::new(Duration::from_secs(60), 128 << 20));

impl Shelf {
    const fn new(stay: Duration, room: usize) -> Self {
        Self { kept: Vec::new(), stay, room, watched: false }
    }

    fn find(&mut self, pixels: &Arc<Vec<u8>>, look: Look) -> Option<Arc<JpegSource>> {
        let shows = |kept: &Kept| std::ptr::eq(kept.pixels.as_ptr(), Arc::as_ptr(pixels));
        let kept = self.kept.iter_mut().find(|kept| kept.look == look && shows(kept))?;
        kept.used = Instant::now();
        Some(Arc::clone(&kept.jpeg))
    }

    fn put(&mut self, pixels: &Arc<Vec<u8>>, look: Look, jpeg: &Arc<JpegSource>) {
        self.drop_outdated();
        if jpeg.bytes.len() > self.room {
            return;
        }
        let bytes = |kept: &[Kept]| kept.iter().map(|kept| kept.jpeg.bytes.len()).sum::<usize>();
        while bytes(&self.kept) + jpeg.bytes.len() > self.room {
            self.kept.remove(0);
        }
        self.kept.push(Kept {
            pixels: Arc::downgrade(pixels),
            look,
            jpeg: Arc::clone(jpeg),
            used: Instant::now(),
        });
    }

    fn drop_outdated(&mut self) {
        let stay = self.stay;
        self.kept.retain(|kept| kept.pixels.strong_count() > 0 && kept.used.elapsed() < stay);
    }
}

fn open(shelf: &Mutex<Shelf>) -> MutexGuard<'_, Shelf> {
    shelf.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The JPEG of `pixels` as `look` shows them: the one the sheet before made,
/// or else what `make` gives.
pub(super) fn kept(
    pixels: &Arc<Vec<u8>>,
    look: Look,
    make: impl FnOnce() -> Option<JpegSource>,
) -> Option<Arc<JpegSource>> {
    kept_on(&SHELF, pixels, look, make)
}

fn kept_on(
    shelf: &'static Mutex<Shelf>,
    pixels: &Arc<Vec<u8>>,
    look: Look,
    make: impl FnOnce() -> Option<JpegSource>,
) -> Option<Arc<JpegSource>> {
    let found = open(shelf).find(pixels, look);
    if found.is_some() {
        return found;
    }
    let jpeg = Arc::new(make()?);
    let mut all = open(shelf);
    if all.watched || watch(shelf, all.stay / 4) {
        all.watched = true;
        all.put(pixels, look, &jpeg);
    }
    Some(jpeg)
}

/// Starts the thread that empties `shelf` in time; the browser has none.
fn watch(shelf: &'static Mutex<Shelf>, turn: Duration) -> bool {
    let empty = move || loop {
        std::thread::sleep(turn);
        let mut all = open(shelf);
        all.drop_outdated();
        if all.kept.is_empty() {
            all.watched = false;
            return;
        }
    };
    cfg!(not(target_arch = "wasm32"))
        && std::thread::Builder::new().name("plot-photos".into()).spawn(empty).is_ok()
}

#[cfg(test)]
pub(super) fn is_kept(pixels: &Arc<Vec<u8>>) -> bool {
    open(&SHELF).kept.iter().any(|kept| std::ptr::eq(kept.pixels.as_ptr(), Arc::as_ptr(pixels)))
}

/// Whether 8-bit RGB pixels look like a photograph: many distinct colours
/// in an even sample. Line art, scans of drawings and flat logos have few
/// and stay lossless; so do small images, where JPEG gains little.
pub(super) fn looks_photographic(rgb: &[u8]) -> bool {
    let count = rgb.len() / 3;
    if count < 128 * 128 {
        return false;
    }
    let samples = 16_384.min(count);
    let step = count / samples;
    let mut seen = std::collections::HashSet::with_capacity(samples);
    for i in 0..samples {
        let p = &rgb[i * step * 3..i * step * 3 + 3];
        seen.insert(u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]));
    }
    seen.len() * 8 >= samples
}

pub(super) fn encode(rgb: &[u8], width: u32, height: u32, quality: u8) -> Option<Vec<u8>> {
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality)
        .encode(rgb, width, height, image::ExtendedColorType::Rgb8)
        .ok()?;
    Some(jpeg)
}

/// The JPEG of a photograph that is plainly smaller than its lossless stream.
/// `None` for anything else, also when only the whole stream can tell.
pub(super) fn photo_jpeg(rgb: &[u8], width: u32, height: u32, quality: u8) -> Option<JpegSource> {
    if !looks_photographic(rgb) {
        return None;
    }
    let bytes = encode(rgb, width, height, quality)?;
    (lossless_size(rgb, width, height)? > 2 * bytes.len())
        .then_some(JpegSource { bytes, gray: false })
}

/// About what `rgb` takes as a Flate stream, from bands spread over it; `None`
/// for a picture with few rows, whose whole stream is soon made.
fn lossless_size(rgb: &[u8], width: u32, height: u32) -> Option<usize> {
    use std::io::Write;
    const BANDS: usize = 16;
    const ROWS: usize = 16;
    let (row, height) = (width as usize * 3, height as usize);
    if height < 4 * BANDS * ROWS {
        return None;
    }
    let mut flate = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    for band in 0..BANDS {
        let top = band * (height - ROWS) / (BANDS - 1);
        flate.write_all(&rgb[top * row..(top + ROWS) * row]).ok()?;
    }
    Some(flate.finish().ok()?.len() * height / (BANDS * ROWS))
}

/// RGBA `pixels` at the smaller `to` size: what [`image::imageops::resize`]
/// gives with its triangle filter, to the last bit, a row of the result at a
/// time on every core.
pub(super) fn reduced(pixels: &[u8], from: [u32; 2], to: [u32; 2]) -> Vec<u8> {
    let columns = shares(from[0], to[0]);
    let rows = shares(from[1], to[1]);
    let wide = from[0] as usize * 4;
    rows.par_iter()
        .flat_map_iter(|(top, weights)| {
            let mut sums = vec![0.0_f32; wide];
            for (row, weight) in pixels[top * wide..].chunks_exact(wide).zip(weights) {
                for (sum, channel) in sums.iter_mut().zip(row) {
                    *sum += f32::from(*channel) * weight;
                }
            }
            let mut line = Vec::with_capacity(columns.len() * 4);
            for (left, weights) in &columns {
                let mut pixel = [0.0_f32; 4];
                for (source, weight) in sums[left * 4..].as_chunks::<4>().0.iter().zip(weights) {
                    for (sum, channel) in pixel.iter_mut().zip(source) {
                        *sum += channel * weight;
                    }
                }
                line.extend(pixel.map(|sum| sum.clamp(0.0, 255.0).round() as u8));
            }
            line
        })
        .collect()
}

/// For each of `to` places: the first of `from` that counts, and the share of
/// that one and of each after it.
fn shares(from: u32, to: u32) -> Vec<(usize, Vec<f32>)> {
    let ratio = from as f32 / to as f32;
    let reach = ratio.max(1.0);
    (0..to)
        .map(|place| {
            let middle = (place as f32 + 0.5) * ratio;
            let first = ((middle - reach).floor() as i64).clamp(0, i64::from(from) - 1);
            let end = ((middle + reach).ceil() as i64).clamp(first + 1, i64::from(from));
            let middle = middle - 0.5;
            let mut weights: Vec<f32> = (first..end)
                .map(|i| (1.0 - ((i as f32 - middle) / reach).abs()).max(0.0))
                .collect();
            let sum = weights.iter().fold(0.0, |sum, weight| sum + weight);
            for weight in &mut weights {
                *weight /= sum;
            }
            (first as usize, weights)
        })
        .collect()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn noise(width: u32, height: u32) -> Vec<u8> {
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        (0..width * height * 4)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                seed as u8
            })
            .collect()
    }

    #[test]
    fn a_reduced_picture_is_the_librarys_to_the_last_bit() {
        for (from, to) in [([331, 257], [313, 243]), ([200, 90], [67, 30]), ([64, 512], [1, 7])] {
            let pixels = noise(from[0], from[1]);
            let whole = image::RgbaImage::from_raw(from[0], from[1], pixels.clone()).unwrap();
            let filter = image::imageops::FilterType::Triangle;
            let expected = image::imageops::resize(&whole, to[0], to[1], filter).into_raw();
            assert!(reduced(&pixels, from, to) == expected, "{from:?} to {to:?}");
        }
    }

    /// Colours that run evenly take less room lossless than as JPEG.
    #[test]
    fn a_smooth_drawn_gradient_is_no_photograph() {
        let (width, height) = (4001_u32, 1100_u32);
        let gradient: Vec<u8> = (0..height)
            .flat_map(|_| (0..width).flat_map(|x| [(x / 16) as u8, (x % 256) as u8, (x / 32) as u8]))
            .collect();
        assert!(looks_photographic(&gradient));
        assert!(photo_jpeg(&gradient, width, height, 85).is_none());
        let photo: Vec<u8> = noise(width, height)
            .as_chunks::<4>()
            .0
            .iter()
            .zip(gradient.as_chunks::<3>().0)
            .flat_map(|(n, g)| [g[0] / 2 + n[0] % 24, g[1] / 2 + n[0] % 24, g[2] / 2 + n[0] % 24])
            .collect();
        assert!(photo_jpeg(&photo, width, height, 85).is_some());
    }

    const LOOK: Look =
        Look { size: [1, 1], use_alpha: false, paper_fade: 0, as_filed: false, jpeg_quality: 85 };

    fn made(bytes: &[u8]) -> impl FnOnce() -> Option<JpegSource> + '_ {
        move || Some(JpegSource { bytes: bytes.to_vec(), gray: false })
    }

    #[test]
    fn a_picture_is_made_once_for_all_that_show_it_alike() {
        static SHELF: Mutex<Shelf> = Mutex::new(Shelf::new(Duration::from_secs(60), 5));
        let pixels = Arc::new(vec![1, 2, 3, 4]);
        let bytes = |pixels: &Arc<Vec<u8>>, look: Look, new: &[u8]| {
            kept_on(&SHELF, pixels, look, made(new)).unwrap().bytes.clone()
        };
        assert_eq!(bytes(&pixels, LOOK, &[1]), [1]);
        assert_eq!(bytes(&pixels, LOOK, &[2]), [1]);
        let faded = Look { paper_fade: 50, ..LOOK };
        assert_eq!(bytes(&pixels, faded, &[3]), [3]);
        assert_eq!(bytes(&Arc::new(vec![1, 2, 3, 4]), LOOK, &[4]), [4]);

        assert_eq!(bytes(&pixels, Look { size: [2, 2], ..LOOK }, &[5; 4]), [5; 4]);
        assert_eq!(bytes(&pixels, LOOK, &[6]), [6], "the oldest made room");
        assert_eq!(bytes(&pixels, Look { size: [3, 3], ..LOOK }, &[7; 6]), [7; 6]);
        assert_eq!(bytes(&pixels, LOOK, &[8]), [6], "one too large took no room");
    }

    #[test]
    fn a_picture_no_plot_uses_any_more_leaves_the_memory() {
        static SHELF: Mutex<Shelf> = Mutex::new(Shelf::new(Duration::from_millis(200), 5));
        for _ in 0..2 {
            let pixels = Arc::new(vec![1, 2, 3, 4]);
            let jpeg = Arc::downgrade(&kept_on(&SHELF, &pixels, LOOK, made(&[1])).unwrap());
            let start = std::time::Instant::now();
            while jpeg.strong_count() > 0 || open(&SHELF).watched {
                assert!(start.elapsed() < Duration::from_secs(20), "it stays");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}
