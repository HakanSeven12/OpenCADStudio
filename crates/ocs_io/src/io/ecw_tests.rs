//! Build a one-stage ECW v2 checkerboard directly from raw coefficients.
//! No external imagery or encoder is needed.
use super::find;
use crate::media::region_decoder::{forget, region_decoder};

fn checkerboard(detail: i16) -> Vec<u8> {
    let mut bytes = vec![0x65, 2, 0, 1, 1, 4]; // v2, grey, one stage, four subbands
    for side in [16_u32, 16] {
        bytes.extend(side.to_be_bytes());
    }
    for field in [1_u16, 2, 8, 8, 1] {
        // bands, divisor, tile size, target ratio
        bytes.extend(field.to_be_bytes());
    }
    bytes.push(1); // metres
    for field in [0.25_f64, -0.5, 1000., 2000.] {
        bytes.extend(field.to_le_bytes());
    }
    bytes.resize(89, 0); // empty datum and projection
    bytes.push(0);
    for field in [8_u32, 8, 1] {
        // stage width, height and quantization step
        bytes.extend(field.to_be_bytes());
    }
    // With a divisor of two the base is 127.5 and the diagonal detail
    // alternates its sign at every pixel. The other streams are empty.
    let mut tile = Vec::new();
    let raw_len = 1_u32 + 8 * 8 * 2;
    for offset in [raw_len, raw_len + 1, raw_len + 2] {
        tile.extend(offset.to_be_bytes());
    }
    tile.push(1);
    tile.extend(255_i16.to_le_bytes().repeat(64));
    tile.extend([5, 5, 1]);
    tile.extend(detail.to_le_bytes().repeat(64));
    bytes.extend(17_u32.to_be_bytes()); // raw directory and two offsets
    bytes.push(1);
    bytes.extend(0_u64.to_le_bytes());
    bytes.extend((tile.len() as u64).to_le_bytes());
    bytes.extend(tile);
    bytes
}

#[test]
fn ecw_attachment_preserves_upper_left_pixel_corner() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tile.ECW");
    std::fs::write(&path, checkerboard(-215)).unwrap();
    let path = path.to_str().unwrap();
    let (corner, _, _) = find(path).unwrap().placement(16);
    assert_eq!((corner.x, corner.y), (1000., 1992.));
    forget(path);
}

#[test]
fn embedded_grid_reads_exact_subregions_and_rejects_bad_windows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("check.ecw");
    std::fs::write(&path, checkerboard(-215)).unwrap();
    let path = path.to_str().unwrap();
    let (decoder, info) = region_decoder(path).unwrap();
    assert_eq!((info.width, info.height), (16, 16));
    let sub = decoder.decode_region(path, [3, 5, 6, 3], (6, 3)).unwrap();
    assert_eq!(sub.len(), 6 * 3 * 4);
    for (k, pixel) in sub.as_chunks::<4>().0.iter().enumerate() {
        let v = if (k % 6 + k / 6) % 2 == 0 { 20 } else { 235 };
        assert_eq!(*pixel, [v, v, v, 255]);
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
    // The same name can be attached again with different pixels.
    forget(path);
    std::fs::write(path, checkerboard(215)).unwrap();
    let fresh = decoder.decode_region(path, [3, 5, 6, 3], (6, 3)).unwrap();
    assert_eq!(fresh[..4], [235, 235, 235, 255]);
    forget(path);
}
