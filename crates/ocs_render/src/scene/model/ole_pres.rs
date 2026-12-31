// OLE2FRAME binary data → presentation RGBA image.
//
// Extraction (compound-file walk, OlePres header parse, WMFC → EMF
// reassembly) lives in document — `extract_presentation` returns the picture
// bytes tagged by kind. This module only decodes them: rasters through the
// `image` crate, metafiles through the `gdi` player.

use std::collections::VecDeque;
use std::hash::Hasher;
use std::sync::{Arc, Mutex, OnceLock};

use document::entities::{extract_presentation, OlePresentation};
use rustc_hash::FxHasher;

use super::gdi;

type Fingerprint = (usize, u64, u64);
type WholeKey = (bool, Fingerprint, usize);
type PictureCache = VecDeque<(Fingerprint, Arc<Picture>)>;
type WholeCache = VecDeque<(WholeKey, WholeRaster)>;

const MAX_PICTURE_ENTRIES: usize = 8;
const MAX_PICTURE_BYTES: usize = 32 * 1024 * 1024;
const MAX_WHOLE_ENTRIES: usize = 12;
const MAX_WHOLE_BYTES: usize = 64 * 1024 * 1024;
const MAX_PRINT_BYTES: usize = 128 * 1024 * 1024;

fn fingerprint(bytes: &[u8]) -> Fingerprint {
    let mut h1 = FxHasher::default();
    h1.write(bytes);
    let mut h2 = FxHasher::default();
    h2.write_u64(0x9e37_79b9_7f4a_7c15);
    h2.write_usize(bytes.len());
    h2.write(bytes);
    (bytes.len(), h1.finish(), h2.finish())
}

/// Cached whole-picture RGBA buffer shared across zoomed-in region rebuilds.
#[derive(Clone)]
pub struct WholeRaster {
    pub pixels: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
}

/// An OLE2FRAME's picture: pixels as stored, or a metafile the `gdi` player
/// can draw at any size.
pub enum Picture {
    Pixels(Vec<u8>, u32, u32),
    Emf(Vec<u8>),
    Wmf(Vec<u8>),
}

impl Picture {
    fn byte_len(&self) -> usize {
        match self {
            Picture::Pixels(b, ..) | Picture::Emf(b) | Picture::Wmf(b) => b.len(),
        }
    }
}

/// Memoised [`picture`] lookup so zoom/pan reseeds skip Compound File parsing
/// and `WMFC` chunk reassembly for an unchanged OLE payload.
pub fn picture_cached(data: &[u8]) -> Option<Arc<Picture>> {
    static CACHE: OnceLock<Mutex<PictureCache>> = OnceLock::new();
    let key = fingerprint(data);
    let cache = CACHE.get_or_init(|| Mutex::new(VecDeque::new()));
    {
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pos) = guard.iter().position(|(k, _)| *k == key) {
            let (_, hit) = guard.remove(pos).expect("index found");
            let out = Arc::clone(&hit);
            guard.push_back((key, hit));
            return Some(out);
        }
    }
    let decoded = Arc::new(picture(data)?);
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    guard.retain(|(k, _)| *k != key);
    guard.push_back((key, Arc::clone(&decoded)));
    while guard.len() > 1
        && (guard.len() > MAX_PICTURE_ENTRIES
            || guard.iter().map(|(_, p)| p.byte_len()).sum::<usize>() > MAX_PICTURE_BYTES)
    {
        guard.pop_front();
    }
    Some(decoded)
}

/// The picture of an OLE2FRAME data blob.
pub fn picture(data: &[u8]) -> Option<Picture> {
    match extract_presentation(data)? {
        OlePresentation::Raster(bytes) => {
            let img = image::load_from_memory(&bytes).ok()?;
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            if w == 0 || h == 0 {
                return None;
            }
            Some(Picture::Pixels(rgba.into_raw(), w, h))
        }
        OlePresentation::Dib(bytes) => {
            let (pixels, w, h) = gdi::dib::decode_packed(&bytes)?;
            Some(Picture::Pixels(pixels, w, h))
        }
        OlePresentation::Emf(bytes) => Some(Picture::Emf(bytes)),
        OlePresentation::Wmf(bytes) => Some(Picture::Wmf(bytes)),
    }
}

impl Picture {
    /// Whether the picture can be drawn at another size than one it stores.
    pub fn is_metafile(&self) -> bool {
        !matches!(self, Picture::Pixels(..))
    }

    /// The whole picture drawn at `long_side`, memoised across zoom/pan steps
    /// so zoomed-in region updates reuse the `TARGET_DIM` backdrop in O(1).
    pub fn render_whole(&self, long_side: usize) -> Option<WholeRaster> {
        static CACHE: OnceLock<Mutex<WholeCache>> = OnceLock::new();
        let (is_wmf, bytes) = match self {
            Picture::Pixels(pixels, width, height) => {
                return Some(WholeRaster {
                    pixels: Arc::new(pixels.clone()),
                    width: *width,
                    height: *height,
                });
            }
            Picture::Emf(bytes) => (false, bytes),
            Picture::Wmf(bytes) => (true, bytes),
        };
        let clamped = long_side.clamp(1, gdi::TARGET_DIM);
        let key = (is_wmf, fingerprint(bytes), clamped);
        let cache = CACHE.get_or_init(|| Mutex::new(VecDeque::new()));
        {
            let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(pos) = guard.iter().position(|(k, _)| *k == key) {
                let (_, hit) = guard.remove(pos).expect("index found");
                let out = hit.clone();
                guard.push_back((key, hit));
                return Some(out);
            }
        }
        let rendered = self.render(gdi::Target {
            long_side: clamped,
            region: None,
        })?;
        let whole = WholeRaster {
            pixels: Arc::new(rendered.pixels),
            width: rendered.width,
            height: rendered.height,
        };
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|(k, _)| *k != key);
        guard.push_back((key, whole.clone()));
        while guard.len() > 1
            && (guard.len() > MAX_WHOLE_ENTRIES
                || guard.iter().map(|(_, r)| r.pixels.len()).sum::<usize>() > MAX_WHOLE_BYTES)
        {
            guard.pop_front();
        }
        Some(whole)
    }

    /// A metafile picture drawn whole for a plot, `None` for stored pixels.
    /// Memoised, so a logo on every sheet of a set is drawn and written once.
    pub fn render_print(&self) -> Option<WholeRaster> {
        static CACHE: OnceLock<Mutex<WholeCache>> = OnceLock::new();
        let (is_wmf, bytes) = match self {
            Picture::Pixels(..) => return None,
            Picture::Emf(bytes) => (false, bytes),
            Picture::Wmf(bytes) => (true, bytes),
        };
        let key = (is_wmf, fingerprint(bytes), gdi::REGION_SIDE);
        let cache = CACHE.get_or_init(|| Mutex::new(VecDeque::new()));
        let hit = |cache: &WholeCache| {
            let (_, raster) = cache.iter().find(|(k, _)| *k == key)?;
            Some(raster.clone())
        };
        if let Some(raster) = hit(&cache.lock().unwrap_or_else(|e| e.into_inner())) {
            return Some(raster);
        }
        let rendered = gdi::render_for_print(bytes, is_wmf)?;
        let raster = WholeRaster {
            pixels: Arc::new(rendered.pixels),
            width: rendered.width,
            height: rendered.height,
        };
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        // Another plot may have drawn it meanwhile: both share that one.
        if let Some(raster) = hit(&guard) {
            return Some(raster);
        }
        guard.push_back((key, raster.clone()));
        while guard.len() > 1
            && guard.iter().map(|(_, r)| r.pixels.len()).sum::<usize>() > MAX_PRINT_BYTES
        {
            guard.pop_front();
        }
        Some(raster)
    }

    /// The picture drawn at `target`. Stored pixels come as they are, whole,
    /// whatever the target asks.
    pub fn render(&self, target: gdi::Target) -> Option<gdi::Rendered> {
        match self {
            Picture::Pixels(pixels, width, height) => Some(gdi::Rendered {
                pixels: pixels.clone(),
                width: *width,
                height: *height,
                region: [0.0, 0.0, 1.0, 1.0],
            }),
            Picture::Emf(bytes) => gdi::render_emf_at(bytes, target),
            Picture::Wmf(bytes) => gdi::render_wmf_at(bytes, target),
        }
    }
}

/// Decode the picture for an OLE2FRAME data blob. Returns RGBA + dimensions.
pub fn decode(data: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let rendered = picture(data)?.render(gdi::Target::DEFAULT)?;
    Some((rendered.pixels, rendered.width, rendered.height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_metafile_raster_is_reused_for_same_target_side() {
        let pic = Picture::Emf(gdi::test_hairline_emf(None));
        let first = pic.render_whole(800).expect("renders");
        let second = pic.render_whole(800).expect("cached");
        assert!(
            Arc::ptr_eq(&first.pixels, &second.pixels),
            "repeat whole render at the same side reuses cached pixels"
        );
        let other = pic.render_whole(400).expect("different side");
        assert_eq!((other.width, other.height), (400, 400));
        assert!(!Arc::ptr_eq(&first.pixels, &other.pixels));
    }

    /// Plots that draw the same metafile at once share its pixels, so that it is
    /// written to the file once.
    #[test]
    fn plots_at_once_share_a_metafile() {
        let picture = Picture::Emf(gdi::test_hairline_emf(None));
        let drawn: Vec<WholeRaster> = std::thread::scope(|scope| {
            let plots: Vec<_> = (0..4).map(|_| scope.spawn(|| picture.render_print())).collect();
            let drawn = plots.into_iter().map(|plot| plot.join().unwrap());
            drawn.map(|raster| raster.expect("renders")).collect()
        });
        for raster in &drawn {
            assert!(Arc::ptr_eq(&raster.pixels, &drawn[0].pixels));
        }
    }

    /// Another program can save an embedded picture without its raster; the
    /// metafile then shows it, the right way up and in its colours.
    #[test]
    fn the_metafile_of_an_embedded_picture_draws_the_picture() {
        use crate::io::ole_embed::{build_embedded_ole, EmbeddedImage};
        use document::compound_file::CompoundEntry;
        use document::types::Vector3;
        let source = image::RgbImage::from_fn(60, 40, |x, y| {
            image::Rgb([(x * 4) as u8, (y * 6) as u8, 120])
        });
        let mut png = std::io::Cursor::new(Vec::new());
        source.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let image = EmbeddedImage::from_bytes("a.png".into(), png.into_inner()).unwrap();
        let mut ole =
            build_embedded_ole(&image, Vector3::new(0.0, 40.0, 0.0), Vector3::new(60.0, 0.0, 0.0));
        let file = ole.storage.compound_file.as_mut().unwrap();
        file.root.entries.retain(|entry| match entry {
            CompoundEntry::Stream(stream) => stream.name != "\u{1}Ole10Native",
            _ => true,
        });
        let picture = picture(&ole.encoded_payload()).expect("a picture");
        assert!(picture.is_metafile());
        let drawn = picture.render_whole(60).expect("drawn");
        assert_eq!((drawn.width, drawn.height), (60, 40));
        let worst = drawn
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(source.pixels())
            .flat_map(|(a, b)| (0..3).map(move |k| a[k].abs_diff(b[k])))
            .max();
        // A pixel is 4 or 6 shades from the next.
        assert!(worst <= Some(6), "{worst:?}");
    }
}
