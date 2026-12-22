//! What the decoder makes of files whose pixels are known.

use ocs_ecw::sample::Sample;
use ocs_ecw::{ColorSpace, Ecw, Units};

fn pixel(img: &ocs_ecw::Image, x: u32, y: u32) -> &[u8] {
    let n = usize::from(img.channels);
    let at = (y as usize * img.width as usize + x as usize) * n;
    &img.data[at..at + n]
}

/// The middle of each quarter, in the order of `Sample::quarters`.
fn middles(img: &ocs_ecw::Image) -> [&[u8]; 4] {
    let (w, h) = (img.width, img.height);
    [(1, 1), (3, 1), (1, 3), (3, 3)].map(|(x, y)| pixel(img, w * x / 4, h * y / 4))
}

#[test]
fn grey_quarters_whole_reduced_and_by_region() {
    for version in [2, 3] {
        let s = Sample {
            version,
            ..Sample::default()
        };
        let e = Ecw::from_bytes(s.quarters(&[[10, 90, 170, 250]])).expect("open");
        assert_eq!(e.info().version, version);
        assert_eq!(e.info().color_space, ColorSpace::Greyscale);
        let want: [&[u8]; 4] = [&[10], &[90], &[170], &[250]];
        assert_eq!(middles(&e.decode_full().expect("full")), want);
        for level in 1..=4 {
            assert_eq!(middles(&e.decode_level(level).expect("level")), want);
        }
        // The lower right quarter alone.
        let r = e.decode_region(140, 110, 100, 70, 50, 35).expect("region");
        assert_eq!((r.width, r.height), (50, 35));
        assert!(r.data.iter().all(|&v| v == 250));
    }
}

#[test]
fn colour_is_ycbcr_and_opacity_is_a_band() {
    let s = Sample {
        version: 3,
        bands: 4,
        rgb: true,
        alpha: Some(3),
        ..Sample::default()
    };
    let e = Ecw::from_bytes(s.quarters(&[
        [100, 100, 0, 300],
        [20, 0, 0, 0],
        [-30, 0, 0, 0],
        [255, 0, 128, 255],
    ]))
    .expect("open");
    assert_eq!(e.info().color_space, ColorSpace::Rgb);
    assert_eq!(e.info().alpha_band, Some(3));
    // Y 100, Cb 20, Cr -30: 57.94, 114.54, 135.44. Y 300 is clamped.
    assert_eq!(
        middles(&e.decode_full().expect("full")),
        [
            &[58, 115, 135, 255][..],
            &[100, 100, 100, 0],
            &[0, 0, 0, 128],
            &[255, 255, 255, 255]
        ]
    );
}

#[test]
fn a_region_has_the_pixels_of_the_whole() {
    for version in [2, 3] {
        let s = Sample {
            version,
            width: 157,
            height: 131,
            bands: 3,
            rgb: true,
            ..Sample::default()
        };
        let e = Ecw::from_bytes(s.textured(5)).expect("open");
        let full = e.decode_full().expect("full");
        for (x, y, w, h) in [(0, 0, 17, 9), (33, 41, 64, 70), (156, 130, 1, 1)] {
            let r = e.decode_region(x, y, w, h, w, h).expect("region");
            for j in 0..h {
                for i in 0..w {
                    assert_eq!(pixel(&r, i, j), pixel(&full, x + i, y + j));
                }
            }
        }
    }
}

#[test]
fn the_placement_is_north_up_whatever_the_sign_stored() {
    for version in [2, 3] {
        for dy in [-0.25, 0.25] {
            let s = Sample {
                version,
                georef: Some([500_000.0, 0.5, 8_000_000.0, dy]),
                ..Sample::default()
            };
            let e = Ecw::from_bytes(s.quarters(&[[0; 4]])).expect("open");
            assert_eq!(
                e.info().geotransform,
                Some([500_000.0, 0.5, 0.0, 8_000_000.0, 0.0, -0.25])
            );
            assert_eq!(e.info().units, (version == 2).then_some(Units::Meters));
        }
        let plain = Sample {
            version,
            ..Sample::default()
        };
        let e = Ecw::from_bytes(plain.quarters(&[[0; 4]])).expect("open");
        assert_eq!(e.info().geotransform, None);
    }
}

/// Pins the arithmetic of the synthesis, with every coefficient in use. The
/// decoder that gave these values was compared with a reference decoder on
/// real files (FORMAT.md, section 10).
#[test]
fn textured_pixels_do_not_change() {
    let hash = |data: &[u8]| {
        data.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        })
    };
    let grey = Sample {
        width: 157,
        height: 131,
        levels: 3,
        ..Sample::default()
    };
    let rgb = Sample {
        bands: 3,
        rgb: true,
        ..grey.clone()
    };
    for (sample, want) in [(grey, GREY), (rgb, RGB)] {
        let e = Ecw::from_bytes(sample.textured(1)).expect("open");
        let got = [0, 1, 2].map(|k| hash(&e.decode_level(k).expect("level").data));
        assert_eq!(got, want, "{got:#x?}");
    }
}

const GREY: [u64; 3] = [0x6a3f11caa2de7c31, 0x268a46c90f33aa20, 0x97127d6be2506b01];
const RGB: [u64; 3] = [0xd45a9d058c8ee4d2, 0x105d8bb23aec86cf, 0x178e3eee59725502];
