//! Region decoders: readers that hand back any part of a raster reference at
//! the resolution asked for, instead of the whole picture at once.
//!
//! An image reference is decoded whole for the screen (`image_source`), and a
//! raster over the display cap is reduced to it. A region decoder can read the
//! same file again for a part of it: the part a zoomed-in view shows, or the
//! part a plot window covers, at the pixels that view or that plot needs, up
//! to the file's own. The rest of the code asks [`region_decoder`] whether a
//! reference has one, never which format it is.
//!
//! Decoders are registered here ([`register_region_decoder`]). The built-in
//! one reads large TIFFs from their tiles and overviews
//! (`super::tiff_region`). A reference a decoder claims is also drawn whole
//! through it ([`decode_whole`]): the full extent at the display size, which
//! for a raster over the decode budget, or in a format the `image` crate does
//! not read, is the only way to draw it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use super::image_source::{
    self, DecodeAttempt, DecodedImage, MAX_DECODE_BYTES, MAX_DISPLAY_PIXELS,
};

/// A raster's own placement: the affine map from the upper-left corners of
/// its pixels to map coordinates (`x = t0 + t1·col + t2·row`,
/// `y = t3 + t4·col + t5·row`, the GDAL order), and whether those
/// coordinates are in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RasterGeoref {
    pub transform: [f64; 6],
    pub metres: bool,
}

/// What a region decoder knows about a reference before reading pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RasterInfo {
    /// Full-resolution size in pixels.
    pub width: u32,
    pub height: u32,
    /// The georeference the file carries in itself, when it has one.
    pub georef: Option<RasterGeoref>,
}

/// A reader of parts of raster references.
///
/// `info` must be cheap enough to ask once per reference (the registry keeps
/// the answer); `decode_region` may be slow and is called off the UI thread
/// by the view and on the plot thread by exports.
pub trait RegionDecoder: Send + Sync {
    /// Short name for logs.
    fn name(&self) -> &str;
    /// Size and georeference of `path`, or `None` when this decoder does not
    /// read it (another decoder, or the whole-image decode, is asked then).
    fn info(&self, path: &str) -> Option<RasterInfo>;
    /// The source pixels `rect` (`[x, y, w, h]`, top-left origin, full
    /// resolution, inside the image) resampled to `out` (`width, height`), as
    /// `out.0 × out.1` RGBA rows, top row first.
    fn decode_region(&self, path: &str, rect: [u32; 4], out: (u32, u32))
        -> Result<Vec<u8>, String>;
}

type Decoders = RwLock<Vec<Arc<dyn RegionDecoder>>>;

fn decoders() -> &'static Decoders {
    static DECODERS: OnceLock<Decoders> = OnceLock::new();
    DECODERS.get_or_init(|| {
        RwLock::new(vec![
            Arc::new(super::tiff_region::TiffRegionDecoder::default()),
            #[cfg(not(target_arch = "wasm32"))]
            Arc::new(super::ecw_region::EcwRegionDecoder),
        ])
    })
}

/// Add a decoder. The latest registered is asked first, so a dedicated reader
/// takes precedence over the built-in one for the files both read.
pub fn register_region_decoder(decoder: Arc<dyn RegionDecoder>) {
    decoders()
        .write()
        .unwrap_or_else(|error| error.into_inner())
        .insert(0, decoder);
    forget_all();
}

/// Remove the decoders named `name` (a plugin that stops).
pub fn unregister_region_decoder(name: &str) {
    decoders()
        .write()
        .unwrap_or_else(|error| error.into_inner())
        .retain(|decoder| decoder.name() != name);
    forget_all();
}

/// Keep only the decoders whose name `keep` accepts: the host replaces the
/// decoders plugins offer in one go when plugins load, reload or stop.
pub fn retain_region_decoders(keep: impl Fn(&str) -> bool) {
    decoders()
        .write()
        .unwrap_or_else(|error| error.into_inner())
        .retain(|decoder| keep(decoder.name()));
    forget_all();
}

type Found = Option<(Arc<dyn RegionDecoder>, RasterInfo)>;

/// The answer of [`region_decoder`] per reference, a `None` included, so a
/// drawing's ordinary images are probed once and not on every view.
fn found() -> &'static Mutex<HashMap<String, Found>> {
    static FOUND: OnceLock<Mutex<HashMap<String, Found>>> = OnceLock::new();
    FOUND.get_or_init(Default::default)
}

/// Forget what was found for references naming the same file as `path`, and
/// what the built-in decoder keeps of them (`image_source::register_source`
/// calls it when new bytes arrive for the name).
pub fn forget(path: &str) {
    found()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .retain(|cached, _| !image_source::same_file_name(cached, path));
    super::tiff_region::forget(Some(path));
    #[cfg(not(target_arch = "wasm32"))]
    super::ecw_region::forget(Some(path));
}

/// Forget every reference (a new drawing, or the decoders changed).
pub fn forget_all() {
    found()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    super::tiff_region::forget(None);
    #[cfg(not(target_arch = "wasm32"))]
    super::ecw_region::forget(None);
}

/// The decoder that reads parts of `path`, with what it knows of it. `None`
/// for a reference no decoder reads (the image is then only drawn whole), a
/// web address, an empty one, or one on a server that the user has not allowed.
pub fn region_decoder(path: &str) -> Found {
    let path = path.trim();
    if path.is_empty()
        || super::image_source::is_http_reference(path)
        || !crate::servers::allowed(path)
    {
        return None;
    }
    if let Some(found) = found()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(path)
    {
        return found.clone();
    }
    let list: Vec<_> = decoders()
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let answer = list.into_iter().find_map(|decoder| {
        let info = decoder.info(path)?;
        (info.width > 0 && info.height > 0).then_some((decoder, info))
    });
    found()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(path.to_string(), answer.clone());
    answer
}

/// Does `path` have a region decoder?
pub fn has_region_decoder(path: &str) -> bool {
    region_decoder(path).is_some()
}

/// Bytes the decode of an `out` region holds at once: the decoder's RGBA
/// result next to the copy the caller makes of it.
fn region_peak_bytes((out_w, out_h): (u32, u32)) -> u64 {
    u64::from(out_w)
        .saturating_mul(u64::from(out_h))
        .saturating_mul(8)
}

/// The source pixels `rect` (`[x, y, w, h]`, top-left origin, full
/// resolution) of `path` as `out` RGBA pixels, from its region decoder.
/// `source_width`/`source_height` of the result are the region's size.
/// `None` when the reference has no region decoder, the region is empty or
/// leaves the image, the output is over the display budgets, or the decode
/// fails (logged).
pub fn decode_region(path: &str, rect: [u32; 4], out: (u32, u32)) -> Option<DecodedImage> {
    let (decoder, info) = region_decoder(path)?;
    let [x, y, w, h] = rect;
    if w == 0
        || h == 0
        || out.0 == 0
        || out.1 == 0
        || u64::from(x) + u64::from(w) > u64::from(info.width)
        || u64::from(y) + u64::from(h) > u64::from(info.height)
        || u64::from(out.0) * u64::from(out.1) > MAX_DISPLAY_PIXELS
        || region_peak_bytes(out) > MAX_DECODE_BYTES
    {
        return None;
    }
    let pixels = match decoder.decode_region(path.trim(), rect, out) {
        Ok(pixels) => pixels,
        Err(error) => {
            log::warn!(
                "{}: {path}: region {x},{y} {w}x{h} at {}x{}: {error}",
                decoder.name(),
                out.0,
                out.1
            );
            return None;
        }
    };
    if pixels.len() as u64 != u64::from(out.0) * u64::from(out.1) * 4 {
        log::warn!(
            "{}: {path}: region at {}x{} returned {} bytes",
            decoder.name(),
            out.0,
            out.1,
            pixels.len()
        );
        return None;
    }
    Some(DecodedImage {
        pixels: Arc::new(pixels),
        width: out.0,
        height: out.1,
        source_width: w,
        source_height: h,
    })
}

/// Longest side of the whole picture of a region-decoded reference. The view
/// reads the part it shows again at its own resolution, so the whole picture
/// only has to carry a zoomed-out view, and stays quick to read (an
/// orthophoto's overview, not most of its pixels).
pub const WHOLE_PICTURE_SIDE: u32 = 4096;

/// The whole picture of `path` from its region decoder, at most
/// [`WHOLE_PICTURE_SIDE`] along its longer side. `None` when no decoder
/// reads it.
pub fn decode_whole(path: &str) -> Option<DecodeAttempt> {
    let (_, info) = region_decoder(path)?;
    let (width, height) = (info.width, info.height);
    let side = f64::from(WHOLE_PICTURE_SIDE) / f64::from(width.max(height));
    let mut out = if side < 1.0 {
        (
            ((f64::from(width) * side).round() as u32).max(1),
            ((f64::from(height) * side).round() as u32).max(1),
        )
    } else {
        (width, height)
    };
    out = image_source::downsample_to_cap(out.0, out.1, MAX_DISPLAY_PIXELS);
    while region_peak_bytes(out) > MAX_DECODE_BYTES && (out.0 > 1 || out.1 > 1) {
        out = ((out.0 / 2).max(1), (out.1 / 2).max(1));
    }
    if region_peak_bytes(out) > MAX_DECODE_BYTES {
        return Some(DecodeAttempt::Refused {
            width,
            height,
            need: region_peak_bytes(out),
        });
    }
    Some(match decode_region(path, [0, 0, width, height], out) {
        Some(image) => DecodeAttempt::Decoded(DecodedImage {
            source_width: width,
            source_height: height,
            ..image
        }),
        None => DecodeAttempt::Failed,
    })
}

/// A region decoder for tests of the code that uses one. It reads a
/// reference named `<anything>-<width>x<height>.pattern` as a picture of that
/// size whose pixel `(x, y)` is `(x, y, x ^ y, 255)` (mod 256), sampled at the
/// nearest source pixel. [`PatternDecoder::install`] registers it once.
#[cfg(any(test, feature = "test-hooks"))]
pub struct PatternDecoder;

#[cfg(any(test, feature = "test-hooks"))]
impl PatternDecoder {
    pub const NAME: &'static str = "test-pattern";

    /// Register the decoder, unless it already is.
    pub fn install() {
        let installed = decoders()
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .any(|decoder| decoder.name() == Self::NAME);
        if !installed {
            register_region_decoder(Arc::new(Self));
        }
    }

    /// The pixel the pattern has at `(x, y)`.
    pub fn pixel(x: u32, y: u32) -> [u8; 4] {
        [x as u8, y as u8, (x ^ y) as u8, 255]
    }

    fn size(path: &str) -> Option<(u32, u32)> {
        let stem = path.strip_suffix(".pattern")?;
        let (w, h) = stem.rsplit('-').next()?.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok()?))
    }
}

#[cfg(any(test, feature = "test-hooks"))]
impl RegionDecoder for PatternDecoder {
    fn name(&self) -> &str {
        Self::NAME
    }

    fn info(&self, path: &str) -> Option<RasterInfo> {
        let (width, height) = Self::size(path)?;
        Some(RasterInfo {
            width,
            height,
            georef: None,
        })
    }

    fn decode_region(
        &self,
        _: &str,
        [x, y, w, h]: [u32; 4],
        out: (u32, u32),
    ) -> Result<Vec<u8>, String> {
        let mut pixels = Vec::with_capacity(out.0 as usize * out.1 as usize * 4);
        for row in 0..out.1 {
            let sy = y + ((u64::from(row) * 2 + 1) * u64::from(h) / (u64::from(out.1) * 2)) as u32;
            for col in 0..out.0 {
                let sx =
                    x + ((u64::from(col) * 2 + 1) * u64::from(w) / (u64::from(out.0) * 2)) as u32;
                pixels.extend_from_slice(&Self::pixel(sx, sy));
            }
        }
        Ok(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// These tests change the process-wide registry and caches.
    fn serial() -> std::sync::MutexGuard<'static, ()> {
        static SERIAL: Mutex<()> = Mutex::new(());
        SERIAL.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// A region asked for: the source rectangle and the output size.
    type Request = ([u32; 4], (u32, u32));

    /// Decodes the whole image as regions in place, for the registry tests.
    struct Fake {
        name: &'static str,
        size: (u32, u32),
        calls: Mutex<Vec<Request>>,
    }

    impl RegionDecoder for Fake {
        fn name(&self) -> &str {
            self.name
        }
        fn info(&self, path: &str) -> Option<RasterInfo> {
            path.ends_with(".fake").then_some(RasterInfo {
                width: self.size.0,
                height: self.size.1,
                georef: Some(RasterGeoref {
                    transform: [500_000.0, 0.5, 0.0, 8_000_000.0, 0.0, -0.5],
                    metres: true,
                }),
            })
        }
        fn decode_region(
            &self,
            _: &str,
            rect: [u32; 4],
            out: (u32, u32),
        ) -> Result<Vec<u8>, String> {
            self.calls
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .push((rect, out));
            Ok(vec![7; out.0 as usize * out.1 as usize * 4])
        }
    }

    #[test]
    fn a_registered_decoder_serves_its_references_and_the_whole_picture() {
        let _guard = serial();
        let fake = Arc::new(Fake {
            name: "fake-registry-test",
            size: (40_000, 30_000),
            calls: Mutex::new(Vec::new()),
        });
        register_region_decoder(fake.clone());
        let (decoder, info) = region_decoder("D:/ortho/a.fake").expect("claimed");
        assert_eq!(decoder.name(), "fake-registry-test");
        assert_eq!((info.width, info.height), (40_000, 30_000));
        assert!(info.georef.is_some_and(|g| g.metres));
        assert!(
            !has_region_decoder("D:/ortho/a.png"),
            "a missing ordinary file has none"
        );
        assert!(
            !has_region_decoder("https://example.com/a.fake"),
            "no network references"
        );

        let part =
            decode_region("D:/ortho/a.fake", [100, 200, 1000, 500], (250, 125)).expect("a part");
        assert_eq!((part.width, part.height), (250, 125));
        assert_eq!((part.source_width, part.source_height), (1000, 500));
        // Outside the image, empty, or over the display budget: not asked.
        assert!(decode_region("D:/ortho/a.fake", [39_500, 0, 1000, 10], (10, 10)).is_none());
        assert!(decode_region("D:/ortho/a.fake", [0, 0, 0, 10], (10, 10)).is_none());
        assert!(
            decode_region("D:/ortho/a.fake", [0, 0, 40_000, 30_000], (40_000, 30_000)).is_none()
        );

        // The whole picture: the full extent, reduced to the display cap,
        // with the file's size as the sizing truth.
        let Some(DecodeAttempt::Decoded(whole)) = decode_whole("D:/ortho/a.fake") else {
            panic!("a whole picture");
        };
        assert_eq!((whole.source_width, whole.source_height), (40_000, 30_000));
        assert!(u64::from(whole.width) * u64::from(whole.height) <= MAX_DISPLAY_PIXELS);
        let calls = fake
            .calls
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        assert_eq!(calls.len(), 2, "only the valid requests reach the decoder");
        assert_eq!(calls[1].0, [0, 0, 40_000, 30_000]);

        unregister_region_decoder("fake-registry-test");
        assert!(!has_region_decoder("D:/ortho/a.fake"));
    }
}
