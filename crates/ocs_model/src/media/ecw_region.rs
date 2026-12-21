//! Local ECW images use the same overview, view and plot paths as tiled TIFFs.
use super::image_source::MAX_DISPLAY_PIXELS;
use super::region_decoder::{RasterGeoref, RasterInfo, RegionDecoder};
use ecw2tiff::codec::{EcwImage, Window};
use std::path::Path;

pub(super) struct EcwRegionDecoder;

impl RegionDecoder for EcwRegionDecoder {
    fn name(&self) -> &str {
        "ECW"
    }

    fn info(&self, path: &str) -> Option<RasterInfo> {
        let path = Path::new(path);
        if !path.extension()?.eq_ignore_ascii_case("ecw") {
            return None;
        }
        let file = EcwImage::open(path).ok()?;
        let i = file.info();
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
        let file = EcwImage::open(Path::new(path)).map_err(|e| e.to_string())?;
        let info = file.info();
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
            .rows_with_channels(window, 0, h, channels)
            .map_err(|e| e.to_string())?;
        let n = usize::try_from(u64::from(w) * u64::from(h) * 4).map_err(|e| e.to_string())?;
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::region_decoder::region_decoder;

    #[test]
    fn embedded_grid_reads_exact_subregions_and_rejects_bad_windows() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/ecw/alt16.ecw"
        );
        let (decoder, info) = region_decoder(path).unwrap();
        assert_eq!((info.width, info.height), (16, 16));
        let sub = decoder.decode_region(path, [3, 5, 6, 3], (6, 3)).unwrap();
        assert_eq!(sub.len(), 6 * 3 * 4);
        for (k, pixel) in sub.chunks_exact(4).enumerate() {
            let v = if (k % 6 + k / 6) % 2 == 0 { 20 } else { 235 };
            assert_eq!(pixel, [v, v, v, 255]);
        }
        assert_eq!(
            decoder
                .decode_region(path, [0, 0, 16, 16], (4, 4))
                .unwrap()
                .len(),
            64
        );
        for rect in [[16, 0, 1, 1], [1, 2, 0, 3], [u32::MAX, 1, 2, 3]] {
            assert!(decoder.decode_region(path, rect, (1, 1)).is_err());
        }
    }
}
