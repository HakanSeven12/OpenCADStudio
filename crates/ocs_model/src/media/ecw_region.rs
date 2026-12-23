//! Local ECW images use the same overview, view and plot paths as tiled TIFFs.
use super::image_source::MAX_DISPLAY_PIXELS;
use super::region_decoder::{RasterGeoref, RasterInfo, RegionDecoder};
use ecw2tiff::codec::{EcwImage, Window};
use std::path::Path;

use super::image_source;
use super::pdf_source::BudgetedRasterCache;
use std::sync::{Arc, Mutex, OnceLock};

const OPEN_FILES: usize = 4;
const BLOCK_BYTES: usize = 8 << 20; // per file
const SIDE: u32 = 256;

type Block = ([u32; 4], (u32, u32));
type Pixels = Arc<Vec<u8>>;
type Blocks = Mutex<BudgetedRasterCache<Block, Pixels>>;

struct Opened {
    image: EcwImage,
    blocks: Blocks,
}

// A reader filling a tile after a reload may finish using its original
// file. Keeping blocks with that file prevents stale results crossing over.
type Slot = Arc<Mutex<Option<Arc<Opened>>>>;

fn files() -> &'static Mutex<Vec<(String, Slot)>> {
    static FILES: OnceLock<Mutex<Vec<(String, Slot)>>> = OnceLock::new();
    FILES.get_or_init(Default::default)
}

pub(super) fn forget(path: Option<&str>) {
    files()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(p, _)| path.is_some_and(|s| !image_source::same_file_name(p, s)));
}

fn opened(path: &str) -> Result<Arc<Opened>, String> {
    let slot = {
        let mut files = files().lock().unwrap_or_else(|e| e.into_inner());
        let entry = if let Some(i) = files.iter().position(|(p, _)| p == path) {
            files.remove(i)
        } else {
            if files.len() == OPEN_FILES {
                files.remove(0);
            }
            (path.to_owned(), Slot::default())
        };
        let slot = Arc::clone(&entry.1);
        files.push(entry);
        slot
    };
    // Only the first reader of this file opens the header and tile index.
    let mut entry = slot.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(file) = &*entry {
        return Ok(Arc::clone(file));
    }
    let file = Arc::new(Opened {
        image: EcwImage::open(Path::new(path)).map_err(|e| e.to_string())?,
        blocks: Mutex::new(BudgetedRasterCache::new()),
    });
    *entry = Some(Arc::clone(&file));
    Ok(file)
}

fn cached(
    blocks: &Blocks,
    key: Block,
    read: &mut impl FnMut(Block) -> Result<Vec<u8>, String>,
) -> Result<Pixels, String> {
    if let Some(pixels) = blocks.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return Ok(pixels);
    }
    // File access and reconstruction run outside the cache lock.
    let pixels = Arc::new(read(key)?);
    blocks
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert_with_budget(key, Arc::clone(&pixels), pixels.len(), BLOCK_BYTES);
    Ok(pixels)
}

fn read_window(
    blocks: &Blocks,
    (full_w, full_h): (u32, u32),
    rect @ [x, y, width, height]: [u32; 4],
    out @ (w, h): (u32, u32),
    mut read: impl FnMut(Block) -> Result<Vec<u8>, String>,
) -> Result<Vec<u8>, String> {
    let bytes = usize::try_from(u64::from(w) * u64::from(h) * 4).map_err(|e| e.to_string())?;
    // Only split a window on the decoder's exact sampling grid. Fractional
    // reductions and single-pixel axes depend on the original endpoints.
    let step = width / w;
    let aligned = step.is_power_of_two()
        && width % w == 0
        && h.checked_mul(step) == Some(height)
        && x % step == 0
        && y % step == 0;
    let (cols, rows) = (full_w / step, full_h / step);
    if !aligned || (step > 1 && (w == 1 || h == 1 || cols % SIDE == 1 || rows % SIDE == 1)) {
        if bytes > BLOCK_BYTES {
            return read((rect, out));
        }
        return cached(blocks, (rect, out), &mut read).map(Arc::unwrap_or_clone);
    }
    let (left, top) = (x / step, y / step);
    let (right, bottom) = (left + w, top + h);
    let mut result = Vec::new();
    result.try_reserve_exact(bytes).map_err(|e| e.to_string())?;
    result.resize(bytes, 0);
    for by in (top / SIDE * SIDE..bottom).step_by(SIDE as usize) {
        let bh = (rows - by).min(SIDE);
        for bx in (left / SIDE * SIDE..right).step_by(SIDE as usize) {
            let bw = (cols - bx).min(SIDE);
            let block = [bx * step, by * step, bw * step, bh * step];
            let pixels = cached(blocks, (block, (bw, bh)), &mut read)?;
            let start = left.max(bx);
            let len = (right.min(bx + bw) - start) as usize * 4;
            for row in top.max(by)..bottom.min(by + bh) {
                let src = ((row - by) * bw + (start - bx)) as usize * 4;
                let dst = ((row - top) * w + (start - left)) as usize * 4;
                result[dst..dst + len].copy_from_slice(&pixels[src..src + len]);
            }
        }
    }
    Ok(result)
}

pub(super) struct EcwRegionDecoder;

impl RegionDecoder for EcwRegionDecoder {
    fn name(&self) -> &str {
        "ECW"
    }

    fn info(&self, path: &str) -> Option<RasterInfo> {
        if !Path::new(path).extension()?.eq_ignore_ascii_case("ecw") {
            return None;
        }
        let file = opened(path).ok()?;
        let i = file.image.info();
        let (x, y, dx, dy) = (i.origin_x, i.origin_y, i.cell_size_x, i.cell_size_y);
        // Version 1 has no placement. A default pixel grid must leave room
        // for the world file, if one is present.
        let grid = x == 0. && y == 0. && dx == 1. && dy.abs() == 1. && i.epsg.is_none();
        let transform = [x, dx, 0., y, 0., dy];
        let has_map = i.format_version > 1
            && !grid
            && dx != 0.
            && dy != 0.
            && transform.iter().all(|v| v.is_finite());
        Some(RasterInfo {
            width: i.width,
            height: i.height,
            georef: has_map.then_some(RasterGeoref {
                transform,
                metres: i.cell_unit_code == 1,
            }),
        })
    }

    fn decode_region(
        &self,
        path: &str,
        [x, y, width, height]: [u32; 4],
        (w, h): (u32, u32),
    ) -> Result<Vec<u8>, String> {
        let file = opened(path)?;
        let info = file.image.info();
        if w == 0
            || h == 0
            || w > width
            || h > height
            || x.checked_add(width).is_none_or(|right| right > info.width)
            || y.checked_add(height)
                .is_none_or(|bottom| bottom > info.height)
            || u64::from(w) * u64::from(h) > MAX_DISPLAY_PIXELS
        {
            return Err("Invalid ECW read window".into());
        }
        read_window(
            &file.blocks,
            (info.width, info.height),
            [x, y, width, height],
            (w, h),
            |([x, y, width, height], (w, h))| {
                let window = Window {
                    x0: x,
                    y0: y,
                    x1: x + width - 1,
                    y1: y + height - 1,
                    out_width: w,
                    out_height: h,
                };
                let channels = if info.channels() >= 3 { 3 } else { 1 };
                let mut reader = file
                    .image
                    .rows_with_channels(window, 0, h, channels)
                    .map_err(|e| e.to_string())?;
                let n =
                    usize::try_from(u64::from(w) * u64::from(h) * 4).map_err(|e| e.to_string())?;
                let mut pixels = Vec::new();
                pixels.try_reserve_exact(n).map_err(|e| e.to_string())?;
                let mut row = vec![0; w as usize * channels];
                for _ in 0..h {
                    reader.read_row(&mut row).map_err(|e| e.to_string())?;
                    for src in row.chunks_exact(channels) {
                        if channels == 1 {
                            pixels.extend_from_slice(&[src[0], src[0], src[0], 255]);
                        } else {
                            pixels.extend_from_slice(&[src[0], src[1], src[2], 255]);
                        }
                    }
                }
                Ok(pixels)
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn panning_reuses_blocks_across_edges_and_separates_resolutions() {
        let blocks = Mutex::new(BudgetedRasterCache::new());
        let reads = Cell::new(0);
        let sample = |x: u32, y: u32| [x as u8, y as u8, (x / 256) as u8, 255];
        let fetch = |([x, y, width, height], (w, h)): Block| {
            reads.set(reads.get() + 1);
            let mut pixels = Vec::new();
            for row in 0..h {
                for col in 0..w {
                    pixels.extend(sample(x + col * (width / w), y + row * (height / h)));
                }
            }
            Ok(pixels)
        };
        let check = |x, y, w, h, step| {
            let rgba = read_window(
                &blocks,
                (1100, 900),
                [x, y, w * step, h * step],
                (w, h),
                fetch,
            )
            .unwrap();
            for (p, pixel) in rgba.chunks_exact(4).enumerate() {
                let p = p as u32;
                assert_eq!(pixel, sample(x + p % w * step, y + p / w * step));
            }
        };
        check(220, 220, 80, 80, 1);
        assert_eq!(reads.get(), 4);
        check(240, 240, 80, 80, 1);
        assert_eq!(reads.get(), 4);
        check(500, 300, 50, 20, 2);
        assert_eq!(reads.get(), 6);
        check(508, 304, 40, 20, 2);
        assert_eq!(reads.get(), 6);
        check(1050, 850, 50, 50, 1);
        assert_eq!(reads.get(), 7);
    }

    #[test]
    fn irregular_reductions_keep_the_original_window_and_evict_old_pixels() {
        let blocks = Mutex::new(BudgetedRasterCache::new());
        let out = (256, 256);
        let first = ([0, 0, 511, 501], out);
        let mut reads = 0;
        for x in (0..=32).chain([32, 0]) {
            let rect = [x, 0, 511, 501];
            let got = read_window(&blocks, (800, 600), rect, out, |key| {
                assert_eq!(key, (rect, out));
                reads += 1;
                Ok(vec![x as u8; 256 * 256 * 4])
            })
            .unwrap();
            assert_eq!(got[0], x as u8);
            let mut cache = blocks.lock().unwrap();
            assert!(cache.bytes <= BLOCK_BYTES);
            if x == 32 {
                assert!(cache.get(&first).is_none());
            }
        }
        assert_eq!(reads, 34);
    }
}
