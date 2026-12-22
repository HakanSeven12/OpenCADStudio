//! ECW orthophotos read in parts: the region decoder over the `ocs_ecw` crate.
//!
//! The `image` crate does not read ECW, so every ECW is claimed here, small
//! ones too: whole pictures, views and plots all go through this decoder. An
//! ECW holds its own reduced copies, and only the blocks a region touches at
//! the resolution it needs are read.

use std::sync::{Arc, Mutex, OnceLock};

use ocs_ecw::{BytesSource, ColorSpace, Ecw, Image, Limits, Units};

use super::image_source::{self, MAX_DECODE_BYTES, MAX_DISPLAY_PIXELS};
use super::region_decoder::{RasterGeoref, RasterInfo, RegionDecoder};

/// Files kept open (header and block index read) for region reads.
const OPEN_FILES: usize = 8;
/// Decoded blocks kept per open file, for a pan or the next zoom step.
const BLOCK_CACHE_BYTES: u64 = 48 << 20;

/// The open files, most recently used last. A clone of an [`Ecw`] shares its
/// index and block cache, so the lock is not held while one decodes.
fn opened_files() -> &'static Mutex<Vec<(String, Ecw)>> {
    static OPEN: OnceLock<Mutex<Vec<(String, Ecw)>>> = OnceLock::new();
    OPEN.get_or_init(Default::default)
}

/// Forget the open files of references naming the same file as `path`
/// (`None`: all of them).
pub fn forget(path: Option<&str>) {
    opened_files()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .retain(|(cached, _)| path.is_some_and(|path| !image_source::same_file_name(cached, path)));
}

fn limits() -> Limits {
    Limits::default()
        // The level a region is rebuilt from has up to twice the output's
        // pixels along each axis.
        .with_max_pixels(4 * MAX_DISPLAY_PIXELS)
        .with_max_alloc_bytes(MAX_DECODE_BYTES)
        .with_cache_bytes(BLOCK_CACHE_BYTES)
}

/// Registered bytes as a decoder source, without copying them.
struct SharedBytes(Arc<Vec<u8>>);

impl AsRef<[u8]> for SharedBytes {
    fn as_ref(&self) -> &[u8] {
        self.0.as_slice()
    }
}

fn open(path: &str) -> ocs_ecw::Result<Ecw> {
    let bytes = |bytes| Ecw::from_source_with_limits(BytesSource(SharedBytes(bytes)), limits());
    if let Some(registered) = image_source::registered_bytes(path) {
        return bytes(registered);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if std::path::Path::new(path).is_file() {
        return Ecw::open_with_limits(std::fs::File::open(path)?, limits());
    }
    image_source::registered_bytes_by_name(path).map_or(Err(ocs_ecw::Error::NotEcw), bytes)
}

/// `path` opened once and kept. `None` when it is not an ECW this reads.
fn opened(path: &str) -> Option<Ecw> {
    let lock = || {
        opened_files()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    };
    let mut files = lock();
    if let Some(i) = files.iter().position(|(p, _)| p == path) {
        let entry = files.remove(i);
        let file = entry.1.clone();
        files.push(entry);
        return Some(file);
    }
    drop(files);
    let file = match open(path) {
        Ok(file) => file,
        // Every image is asked about here; only a broken ECW is worth a note.
        Err(ocs_ecw::Error::NotEcw | ocs_ecw::Error::Io(_)) => return None,
        Err(error) => {
            log::warn!("ecw: {path}: {error}");
            return None;
        }
    };
    let mut files = lock();
    if files.len() >= OPEN_FILES {
        files.remove(0);
    }
    files.push((path.to_string(), file.clone()));
    Some(file)
}

/// The decoder's interleaved bands as RGBA; opaque without an opacity band.
fn rgba(image: &Image, colors: ColorSpace, alpha: Option<u16>) -> Vec<u8> {
    let bands = usize::from(image.channels);
    let rgb = colors == ColorSpace::Rgb && bands >= 3;
    let alpha = alpha.map(usize::from).filter(|&band| band < bands);
    let mut out = Vec::with_capacity(image.width as usize * image.height as usize * 4);
    for px in image.data.chunks_exact(bands) {
        let [r, g, b] = if rgb {
            [px[0], px[1], px[2]]
        } else {
            [px[0]; 3]
        };
        out.extend_from_slice(&[r, g, b, alpha.map_or(255, |band| px[band])]);
    }
    out
}

/// Reads ECW rasters, whole and in parts.
pub struct EcwRegionDecoder;

impl RegionDecoder for EcwRegionDecoder {
    fn name(&self) -> &str {
        "ecw"
    }

    fn info(&self, path: &str) -> Option<RasterInfo> {
        let file = opened(path)?;
        let info = file.info();
        Some(RasterInfo {
            width: info.width,
            height: info.height,
            georef: info.geotransform.map(|transform| RasterGeoref {
                transform,
                metres: info.units == Some(Units::Meters),
            }),
        })
    }

    fn decode_region(
        &self,
        path: &str,
        [x, y, w, h]: [u32; 4],
        (out_w, out_h): (u32, u32),
    ) -> Result<Vec<u8>, String> {
        let file = opened(path).ok_or("the file cannot be opened")?;
        let image = file
            .decode_region(x, y, w, h, out_w, out_h)
            .map_err(|error| error.to_string())?;
        let info = file.info();
        Ok(rgba(&image, info.color_space, info.alpha_band))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::image_source::DecodeAttempt;
    use crate::media::region_decoder;
    use ocs_ecw::sample::Sample;

    /// `bytes` under a name of its own, so no other test's cache is hit.
    fn registered(name: &str, bytes: Vec<u8>) -> String {
        let path = format!("ecw-region-tests/{name}");
        image_source::register_source(&path, Arc::new(bytes));
        path
    }

    #[test]
    fn a_file_is_read_by_region_and_whole_from_disk() {
        let sample = Sample {
            georef: Some([1000.0, 0.5, 2000.0, -0.5]),
            ..Sample::default()
        };
        let dir = std::env::temp_dir().join(format!("ocs-ecw-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // The content decides, not the name.
        for name in ["ortho.ECW", "ortho.dat"] {
            let file = dir.join(name);
            std::fs::write(&file, sample.quarters(&[[10, 90, 170, 250]])).unwrap();
            let path = file.to_str().unwrap();
            let (decoder, info) = region_decoder::region_decoder(path).expect("claimed");
            assert_eq!(decoder.name(), "ecw");
            assert_eq!((info.width, info.height), (256, 192));
            assert_eq!(
                info.georef,
                Some(RasterGeoref {
                    transform: [1000.0, 0.5, 0.0, 2000.0, 0.0, -0.5],
                    metres: true
                })
            );
            let part =
                region_decoder::decode_region(path, [140, 110, 100, 70], (50, 35)).expect("a part");
            assert!(part
                .pixels
                .chunks_exact(4)
                .all(|p| p == [250, 250, 250, 255]));
            let Some(DecodeAttempt::Decoded(whole)) = region_decoder::decode_whole(path) else {
                panic!("a whole picture");
            };
            assert_eq!((whole.width, whole.height), (256, 192));
            assert_eq!(whole.pixels[..4], [10, 10, 10, 255]);
        }
        forget(None);
        region_decoder::forget_all();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn colour_and_opacity_reach_the_picture() {
        let sample = Sample {
            version: 3,
            bands: 4,
            rgb: true,
            alpha: Some(3),
            ..Sample::default()
        };
        let path = registered(
            "rgba.ecw",
            sample.quarters(&[[100; 4], [20; 4], [-30; 4], [128, 0, 255, 255]]),
        );
        let picture = image_source::decode_reference(&path).expect("decoded");
        assert_eq!(picture.pixels[..4], [58, 115, 135, 128]);
        let last = (255 * 4) as usize;
        assert_eq!(picture.pixels[last..last + 4], [58, 115, 135, 0]);
    }

    #[test]
    fn new_bytes_for_a_name_replace_the_open_file() {
        let first = |path: &str| {
            image_source::decode_reference(path)
                .expect("decoded")
                .pixels[0]
        };
        let path = registered("again.ecw", Sample::default().quarters(&[[40; 4]]));
        assert_eq!(first(&path), 40);
        registered("again.ecw", Sample::default().quarters(&[[200; 4]]));
        assert_eq!(first(&path), 200);
    }

    #[test]
    fn a_truncated_file_is_an_error_and_other_images_are_not_claimed() {
        let mut bytes = Sample::default().textured(1);
        bytes.truncate(bytes.len() / 2);
        let path = registered("cut.ecw", bytes);
        assert!(region_decoder::decode_region(&path, [0, 0, 256, 192], (256, 192)).is_none());
        assert!(image_source::decode_reference(&path).is_none());
        let png = registered("not.ecw", b"\x89PNG\r\n\x1a\n and more".to_vec());
        assert!(!region_decoder::has_region_decoder(&png));
    }
}
