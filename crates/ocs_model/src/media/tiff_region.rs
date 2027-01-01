//! Large TIFF and GeoTIFF rasters read in parts: the region decoder for the
//! orthophotos drones and photogrammetry deliver.
//!
//! Such a file is far over the decode budget whole (an 88 851 × 25 424 RGBA
//! orthophoto is 9 GB of pixels) but is stored in tiles (or short strips),
//! usually with reduced copies of itself (overviews) as further images in the
//! same file. [`TiffRegionDecoder`] reads a region from the coarsest level that
//! still has the pixels the output needs, and only the tiles that region
//! touches; decoded tiles are kept in a byte-budgeted cache so a pan or the
//! next zoom step reuses them.

use std::io::{Read, Seek};
use std::sync::{Arc, Mutex, OnceLock};

use tiff::decoder::{ChunkType, Decoder, DecodingResult, Limits};
use tiff::tags::Tag;
use tiff::ColorType;

use super::image_source::{self, MAX_DISPLAY_PIXELS};
use super::pdf_source::BudgetedRasterCache;
use super::region_decoder::{RasterInfo, RegionDecoder};

/// Most bytes one decoded tile (or strip) may take; a file whose chunks are
/// larger (a TIFF in one strip) is not read in parts.
const MAX_CHUNK_BYTES: u64 = 64 << 20;
/// Decoded tiles kept for the next region, across files.
const TILE_CACHE_BYTES: usize = 128 << 20;
/// Files kept open (directories read) for region reads.
const OPEN_FILES: usize = 8;
/// Most images (levels and masks) looked at in one file.
const MAX_IMAGES: usize = 32;

trait ReadSeek: Read + Seek + Send {}
impl<T: Read + Seek + Send> ReadSeek for T {}

/// One stored resolution of the picture: an image of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Level {
    /// Index of the image in the file.
    image: usize,
    width: u32,
    height: u32,
    /// Size of a chunk (a tile, or a strip as wide as the image).
    chunk_width: u32,
    chunk_height: u32,
}

/// An opened file: its levels, finest first, and the decoder.
struct Opened {
    levels: Vec<Level>,
    color: ColorType,
    decoder: Decoder<Box<dyn ReadSeek>>,
    /// The image the decoder is at, so a region on one level seeks once.
    current: usize,
}

type Shared = Arc<Mutex<Opened>>;

fn opened_files() -> &'static Mutex<Vec<(String, Shared)>> {
    static OPEN: OnceLock<Mutex<Vec<(String, Shared)>>> = OnceLock::new();
    OPEN.get_or_init(Default::default)
}

/// Decoded tiles as RGBA, keyed by file, image and chunk index.
type TileKey = (String, usize, u32);
type Tile = Arc<(Vec<u8>, u32, u32)>;

fn tile_cache() -> &'static Mutex<BudgetedRasterCache<TileKey, Tile>> {
    static CACHE: OnceLock<Mutex<BudgetedRasterCache<TileKey, Tile>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BudgetedRasterCache::new()))
}

/// Forget the open files and tiles of references naming the same file as
/// `path` (`None`: all of them).
pub fn forget(path: Option<&str>) {
    let same = |cached: &str| path.is_none_or(|path| image_source::same_file_name(cached, path));
    opened_files()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .retain(|(cached, _)| !same(cached));
    tile_cache()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .retain(|(cached, _, _)| !same(cached));
}

/// Bytes per sample and samples per pixel of the colour types read here.
fn layout(color: ColorType) -> Option<(usize, usize)> {
    match color {
        ColorType::Gray(8) => Some((1, 1)),
        ColorType::GrayA(8) => Some((1, 2)),
        ColorType::RGB(8) | ColorType::YCbCr(8) => Some((1, 3)),
        ColorType::RGBA(8) => Some((1, 4)),
        ColorType::Gray(16) => Some((2, 1)),
        ColorType::GrayA(16) => Some((2, 2)),
        ColorType::RGB(16) => Some((2, 3)),
        ColorType::RGBA(16) => Some((2, 4)),
        _ => None,
    }
}

/// A decoded chunk as RGBA. YCbCr (JPEG-compressed TIFFs keep it) is turned
/// into RGB with the JPEG (BT.601 full-range) matrix.
fn chunk_rgba(data: DecodingResult, color: ColorType, pixels: usize) -> Option<Vec<u8>> {
    let (_, samples) = layout(color)?;
    let bytes: Vec<u8> = match data {
        DecodingResult::U8(bytes) => bytes,
        // The high byte of each 16-bit sample.
        DecodingResult::U16(words) => words.into_iter().map(|w| (w >> 8) as u8).collect(),
        _ => return None,
    };
    if bytes.len() < pixels * samples {
        return None;
    }
    let mut out = Vec::with_capacity(pixels * 4);
    for px in bytes.chunks_exact(samples).take(pixels) {
        let rgba = match (color, samples) {
            (_, 1) => [px[0], px[0], px[0], 255],
            (_, 2) => [px[0], px[0], px[0], px[1]],
            (ColorType::YCbCr(_), 3) => {
                let (y, cb, cr) = (
                    f32::from(px[0]),
                    f32::from(px[1]) - 128.0,
                    f32::from(px[2]) - 128.0,
                );
                let c = |v: f32| v.round().clamp(0.0, 255.0) as u8;
                [
                    c(y + 1.402 * cr),
                    c(y - 0.344_136 * cb - 0.714_136 * cr),
                    c(y + 1.772 * cb),
                    255,
                ]
            }
            (_, 3) => [px[0], px[1], px[2], 255],
            _ => [px[0], px[1], px[2], px[3]],
        };
        out.extend_from_slice(&rgba);
    }
    Some(out)
}

/// Open `path` and list its levels: the first image, then the further images
/// of the same colour and chunked layout that are smaller (overviews), finest
/// first. Masks and thumbnails of another layout are left out. `None` when it
/// is not a TIFF this reads in parts.
fn open(path: &str) -> Option<Opened> {
    let reader: Box<dyn ReadSeek> = match image_source::registered_bytes(path) {
        Some(bytes) => Box::new(std::io::Cursor::new(SharedBytes(bytes))),
        None => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                if std::path::Path::new(path).is_file() {
                    Box::new(std::io::BufReader::new(std::fs::File::open(path).ok()?))
                } else {
                    Box::new(std::io::Cursor::new(SharedBytes(
                        image_source::registered_bytes_by_name(path)?,
                    )))
                }
            }
            #[cfg(target_arch = "wasm32")]
            Box::new(std::io::Cursor::new(SharedBytes(
                image_source::registered_bytes_by_name(path)?,
            )))
        }
    };
    // Tile offset tables of a large file exceed the default 1 MiB per tag.
    // `Limits` is non-exhaustive, so it is not built field by field.
    #[allow(clippy::field_reassign_with_default)]
    let limits = {
        let mut limits = Limits::default();
        limits.ifd_value_size = 256 << 20;
        limits.decoding_buffer_size = MAX_CHUNK_BYTES as usize;
        limits
    };
    let mut decoder = Decoder::new(reader).ok()?.with_limits(limits);
    let color = decoder.colortype().ok()?;
    let (bytes, samples) = layout(color)?;
    let mut levels: Vec<Level> = Vec::new();
    for image in 0..MAX_IMAGES {
        if image > 0 && decoder.seek_to_image(image).is_err() {
            break;
        }
        let planar = decoder
            .find_tag_unsigned::<u16>(Tag::PlanarConfiguration)
            .ok()
            .flatten()
            .unwrap_or(1);
        // Bit 2: a transparency mask, not a picture.
        let mask = decoder
            .find_tag_unsigned::<u32>(Tag::NewSubfileType)
            .ok()
            .flatten()
            .is_some_and(|kind| kind & 4 != 0);
        let (Ok((width, height)), Ok(image_color)) = (decoder.dimensions(), decoder.colortype())
        else {
            break;
        };
        if planar != 1 || mask || image_color != color || width == 0 || height == 0 {
            continue;
        }
        let (chunk_width, chunk_height) = match decoder.get_chunk_type() {
            ChunkType::Tile => decoder.chunk_dimensions(),
            ChunkType::Strip => (width, decoder.chunk_dimensions().1.min(height)),
        };
        let chunk_bytes =
            u64::from(chunk_width) * u64::from(chunk_height) * (bytes * samples) as u64;
        if chunk_width == 0 || chunk_height == 0 || chunk_bytes > MAX_CHUNK_BYTES {
            if image == 0 {
                return None;
            }
            continue;
        }
        if levels
            .last()
            .is_some_and(|finer| width >= finer.width || height >= finer.height)
        {
            continue;
        }
        levels.push(Level {
            image,
            width,
            height,
            chunk_width,
            chunk_height,
        });
    }
    if levels.first().is_none_or(|first| first.image != 0) {
        return None;
    }
    decoder.seek_to_image(0).ok()?;
    Some(Opened {
        levels,
        color,
        decoder,
        current: 0,
    })
}

/// Registered bytes as a reader source, without copying them.
struct SharedBytes(Arc<Vec<u8>>);

impl AsRef<[u8]> for SharedBytes {
    fn as_ref(&self) -> &[u8] {
        self.0.as_slice()
    }
}

/// `path` opened once and kept, most recently used last.
fn opened(path: &str) -> Option<Shared> {
    let mut files = opened_files()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if let Some(i) = files.iter().position(|(p, _)| p == path) {
        let entry = files.remove(i);
        let file = Arc::clone(&entry.1);
        files.push(entry);
        return Some(file);
    }
    drop(files);
    let file = Arc::new(Mutex::new(open(path)?));
    let mut files = opened_files()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if files.len() >= OPEN_FILES {
        files.remove(0);
    }
    files.push((path.to_string(), Arc::clone(&file)));
    Some(file)
}

/// Reads parts of large TIFF rasters from their tiles and overviews.
///
/// It claims TIFFs read in chunks of at most [`MAX_CHUNK_BYTES`] that are over
/// the display cap; a smaller one is drawn from all of its pixels already.
pub struct TiffRegionDecoder {
    max_display_pixels: u64,
}

impl Default for TiffRegionDecoder {
    fn default() -> Self {
        Self {
            max_display_pixels: MAX_DISPLAY_PIXELS,
        }
    }
}

impl TiffRegionDecoder {
    /// A decoder that claims TIFFs over `max_display_pixels` (tests use a
    /// small one).
    pub fn with_display_cap(max_display_pixels: u64) -> Self {
        Self { max_display_pixels }
    }
}

/// Is this the start of a TIFF or BigTIFF file?
fn is_tiff(head: &[u8]) -> bool {
    matches!(
        head.get(..4),
        Some(b"II*\0" | b"MM\0*" | b"II+\0" | b"MM\0+")
    )
}

fn starts_as_tiff(path: &str) -> bool {
    if let Some(bytes) = image_source::registered_bytes(path) {
        return is_tiff(&bytes);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(mut file) = std::fs::File::open(path) {
        let mut head = [0u8; 4];
        return file.read_exact(&mut head).is_ok() && is_tiff(&head);
    }
    image_source::registered_bytes_by_name(path).is_some_and(|bytes| is_tiff(&bytes))
}

impl RegionDecoder for TiffRegionDecoder {
    fn name(&self) -> &str {
        "tiff-tiles"
    }

    fn info(&self, path: &str) -> Option<RasterInfo> {
        if !starts_as_tiff(path) {
            return None;
        }
        let file = opened(path)?;
        let file = file.lock().unwrap_or_else(|error| error.into_inner());
        let first = file.levels[0];
        (u64::from(first.width) * u64::from(first.height) > self.max_display_pixels).then_some(
            RasterInfo {
                width: first.width,
                height: first.height,
                // The GeoTIFF tags are read where every image's are (`georef`).
                georef: None,
            },
        )
    }

    fn decode_region(
        &self,
        path: &str,
        [x, y, w, h]: [u32; 4],
        (out_w, out_h): (u32, u32),
    ) -> Result<Vec<u8>, String> {
        let file = opened(path).ok_or("the file cannot be opened")?;
        let mut file = file.lock().unwrap_or_else(|error| error.into_inner());
        let first = file.levels[0];
        // The coarsest level with at least the output's pixels over the region.
        let level = *file
            .levels
            .iter()
            .rev()
            .find(|level| {
                u64::from(level.width) * u64::from(w) >= u64::from(first.width) * u64::from(out_w)
                    && u64::from(level.height) * u64::from(h)
                        >= u64::from(first.height) * u64::from(out_h)
            })
            .unwrap_or(&first);
        // The region on that level, in whole pixels.
        let (sx, sy) = (
            f64::from(level.width) / f64::from(first.width),
            f64::from(level.height) / f64::from(first.height),
        );
        let lx0 = ((f64::from(x) * sx).floor() as u32).min(level.width - 1);
        let ly0 = ((f64::from(y) * sy).floor() as u32).min(level.height - 1);
        let lx1 = ((f64::from(x + w) * sx).ceil() as u32).clamp(lx0 + 1, level.width);
        let ly1 = ((f64::from(y + h) * sy).ceil() as u32).clamp(ly0 + 1, level.height);
        let (lw, lh) = (lx1 - lx0, ly1 - ly0);
        // Point-sampled straight into the output when the level is much
        // larger than it (a file without overviews); else gathered and
        // area-averaged.
        let gather = u64::from(lw) * u64::from(lh)
            <= (u64::from(out_w) * u64::from(out_h))
                .saturating_mul(16)
                .max(1 << 20);
        let (target_w, target_h) = if gather { (lw, lh) } else { (out_w, out_h) };
        let mut target = vec![0u8; target_w as usize * target_h as usize * 4];
        // Level pixel → target pixel along each axis (sampling: the target
        // pixel whose centre falls in it).
        let (cols_x, rows_y): (Vec<u32>, Vec<u32>) = if gather {
            (
                (0..target_w).map(|i| lx0 + i).collect(),
                (0..target_h).map(|i| ly0 + i).collect(),
            )
        } else {
            (
                (0..out_w)
                    .map(|i| {
                        lx0 + ((u64::from(i) * 2 + 1) * u64::from(lw) / (u64::from(out_w) * 2))
                            as u32
                    })
                    .collect(),
                (0..out_h)
                    .map(|i| {
                        ly0 + ((u64::from(i) * 2 + 1) * u64::from(lh) / (u64::from(out_h) * 2))
                            as u32
                    })
                    .collect(),
            )
        };
        let across = level.width.div_ceil(level.chunk_width);
        let (tx0, tx1) = (lx0 / level.chunk_width, (lx1 - 1) / level.chunk_width);
        let (ty0, ty1) = (ly0 / level.chunk_height, (ly1 - 1) / level.chunk_height);
        for ty in ty0..=ty1 {
            // Target rows inside this chunk row.
            let rows: Vec<(usize, u32)> = rows_y
                .iter()
                .enumerate()
                .filter(|(_, &ly)| ly / level.chunk_height == ty)
                .map(|(i, &ly)| (i, ly - ty * level.chunk_height))
                .collect();
            if rows.is_empty() {
                continue;
            }
            for tx in tx0..=tx1 {
                let cols: Vec<(usize, u32)> = cols_x
                    .iter()
                    .enumerate()
                    .filter(|(_, &lx)| lx / level.chunk_width == tx)
                    .map(|(i, &lx)| (i, lx - tx * level.chunk_width))
                    .collect();
                if cols.is_empty() {
                    continue;
                }
                let tile = read_chunk(path, &mut file, level, ty * across + tx)?;
                let (pixels, tile_w, tile_h) = (&tile.0, tile.1, tile.2);
                for &(ti, row) in &rows {
                    if row >= tile_h {
                        continue;
                    }
                    for &(tj, col) in &cols {
                        if col >= tile_w {
                            continue;
                        }
                        let from = (row as usize * tile_w as usize + col as usize) * 4;
                        let to = (ti * target_w as usize + tj) * 4;
                        target[to..to + 4].copy_from_slice(&pixels[from..from + 4]);
                    }
                }
            }
        }
        if !gather {
            return Ok(target);
        }
        let part = image::RgbaImage::from_raw(lw, lh, target).ok_or("region size")?;
        // The region's exact place on the level, inside the gathered pixels.
        let crop = |lo: f64, hi: f64, origin: u32, size: u32| {
            let a = ((lo - f64::from(origin)).round().max(0.0) as u32).min(size - 1);
            let b = ((hi - f64::from(origin)).round() as u32).clamp(a + 1, size);
            (a, b - a)
        };
        let (cx, cw) = crop(f64::from(x) * sx, f64::from(x + w) * sx, lx0, lw);
        let (cy, ch) = crop(f64::from(y) * sy, f64::from(y + h) * sy, ly0, lh);
        let part = if (cx, cy, cw, ch) == (0, 0, lw, lh) {
            part
        } else {
            image::imageops::crop_imm(&part, cx, cy, cw, ch).to_image()
        };
        let rgba = if (out_w, out_h) == (cw, ch) {
            part
        } else if out_w <= cw && out_h <= ch {
            image::imageops::thumbnail(&part, out_w, out_h)
        } else {
            image::imageops::resize(&part, out_w, out_h, image::imageops::FilterType::Triangle)
        };
        Ok(rgba.into_raw())
    }
}

/// Chunk `index` of `level`, decoded as RGBA, from the cache or the file.
fn read_chunk(path: &str, file: &mut Opened, level: Level, index: u32) -> Result<Tile, String> {
    let key = (path.to_string(), level.image, index);
    if let Some(tile) = tile_cache()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(&key)
    {
        return Ok(tile);
    }
    if file.current != level.image {
        file.decoder
            .seek_to_image(level.image)
            .map_err(|error| format!("image {}: {error}", level.image))?;
        file.current = level.image;
    }
    let (width, height) = file.decoder.chunk_data_dimensions(index);
    let data = file
        .decoder
        .read_chunk(index)
        .map_err(|error| format!("image {} chunk {index}: {error}", level.image))?;
    let rgba = chunk_rgba(data, file.color, width as usize * height as usize)
        .ok_or_else(|| format!("image {} chunk {index}: unexpected samples", level.image))?;
    let tile: Tile = Arc::new((rgba, width, height));
    tile_cache()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert_with_budget(key, Arc::clone(&tile), tile.0.len(), TILE_CACHE_BYTES);
    Ok(tile)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An RGB TIFF of `w × h` in strips of 8 rows whose pixel `(x, y)` is
    /// `(x, y, x ^ y)` (mod 256), with an overview at half size whose pixel
    /// `(x, y)` is `(200, x, y)` so a read tells which level it came from.
    fn tiled_tiff(w: u32, h: u32) -> Arc<Vec<u8>> {
        use tiff::encoder::{colortype, TiffEncoder};
        let mut bytes = std::io::Cursor::new(Vec::new());
        let mut encoder = TiffEncoder::new(&mut bytes).expect("encoder");
        let full: Vec<u8> = (0..h)
            .flat_map(|y| (0..w).flat_map(move |x| [x as u8, y as u8, (x ^ y) as u8]))
            .collect();
        let (hw, hh) = (w / 2, h / 2);
        let half: Vec<u8> = (0..hh)
            .flat_map(|y| (0..hw).flat_map(move |x| [200, x as u8, y as u8]))
            .collect();
        for (pixels, iw, ih) in [(full, w, h), (half, hw, hh)] {
            let mut image = encoder.new_image::<colortype::RGB8>(iw, ih).expect("image");
            image.rows_per_strip(8).expect("strips");
            image.write_data(&pixels).expect("pixels");
        }
        Arc::new(bytes.into_inner())
    }

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        static SERIAL: Mutex<()> = Mutex::new(());
        SERIAL.lock().unwrap_or_else(|error| error.into_inner())
    }

    #[test]
    fn a_chunked_tiff_is_read_in_parts_from_the_level_the_output_needs() {
        let _guard = serial();
        let path = "tiff-region-test.tif";
        image_source::register_source(path, tiled_tiff(100, 60));
        forget(None);
        let decoder = TiffRegionDecoder::with_display_cap(1000);
        assert_eq!(
            decoder.info(path),
            Some(RasterInfo {
                width: 100,
                height: 60,
                georef: None
            })
        );
        // Under the cap: not claimed.
        assert_eq!(
            TiffRegionDecoder::with_display_cap(100 * 60).info(path),
            None
        );

        // At full resolution, across strip boundaries: the file's pixels.
        let part = decoder
            .decode_region(path, [10, 12, 30, 20], (30, 20))
            .expect("full");
        for (i, px) in part.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (10 + i as u32 % 30, 12 + i as u32 / 30);
            assert_eq!(*px, [x as u8, y as u8, (x ^ y) as u8, 255], "pixel {x},{y}");
        }
        // Half the pixels: read from the overview.
        let half = decoder
            .decode_region(path, [20, 20, 40, 20], (20, 10))
            .expect("half");
        assert_eq!(half.len(), 20 * 10 * 4);
        assert_eq!(
            &half[..4],
            &[200, 10, 10, 255],
            "the overview's pixel at 10,10"
        );
        // A quarter: still the overview (the coarsest), averaged.
        let quarter = decoder
            .decode_region(path, [0, 0, 100, 60], (25, 15))
            .expect("quarter");
        assert_eq!(quarter.len(), 25 * 15 * 4);
        assert!(quarter.as_chunks::<4>().0.iter().all(|px| px[0] == 200));
    }

    #[test]
    fn not_a_tiff_or_missing_is_not_claimed() {
        let _guard = serial();
        let decoder = TiffRegionDecoder::with_display_cap(0);
        image_source::register_source(
            "tiff-region-not.tif",
            Arc::new(b"\x89PNG\r\n\x1a\n....".to_vec()),
        );
        assert_eq!(decoder.info("tiff-region-not.tif"), None);
        assert_eq!(decoder.info("tiff-region-missing.tif"), None);
    }

    #[test]
    fn ycbcr_samples_become_rgb() {
        let rgba = chunk_rgba(
            DecodingResult::U8(vec![128, 128, 128, 255, 128, 128]),
            ColorType::YCbCr(8),
            2,
        )
        .expect("pixels");
        assert_eq!(rgba, vec![128, 128, 128, 255, 255, 255, 255, 255]);
    }
}
