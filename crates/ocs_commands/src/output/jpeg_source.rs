//! The JPEG file behind a raster image, for a plot that shows its pixels
//! unchanged: the PDF then holds the picture as its file has it, instead of
//! a decoded copy compressed a second time.

/// A JPEG stream ready for a PDF image dictionary.
pub(crate) struct JpegSource {
    pub bytes: Vec<u8>,
    /// One sample a pixel (gray) instead of three.
    pub gray: bool,
}

/// The JPEG file of the reference `path`, when it decodes to exactly the
/// colours of `rgba` (`width` × `height`). A picture with its brightness or
/// contrast changed, reduced, or of another format gives `None`. An address
/// on the web is not fetched again.
pub(crate) fn jpeg_source(path: &str, rgba: &[u8], width: u32, height: u32) -> Option<JpegSource> {
    let lower = path.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return None;
    }
    let bytes = read_reference(path)?;
    let (bytes, gray) = plain_jpeg(&bytes, width, height)?;
    let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
        .ok()?
        .into_rgb8();
    let same = decoded.as_raw().len() / 3 == rgba.len() / 4
        && decoded
            .as_raw()
            .as_chunks::<3>()
            .0
            .iter()
            .zip(rgba.as_chunks::<4>().0)
            .all(|(file, shown)| file == &shown[..3] && shown[3] == 255);
    same.then_some(JpegSource { bytes, gray })
}

/// The bytes of a reference, looked up as the decoder does. Only the start
/// of a file on disk is read when it is no JPEG.
fn read_reference(path: &str) -> Option<Vec<u8>> {
    use ocs_model::media::image_source::{registered_bytes, registered_bytes_by_name};
    if let Some(bytes) = registered_bytes(path) {
        return Some(bytes.to_vec());
    }
    #[cfg(not(target_arch = "wasm32"))]
    if ocs_model::servers::allowed(path) {
        use std::io::Read;
        if let Ok(mut file) = std::fs::File::open(path) {
            let mut bytes = vec![0; 2];
            file.read_exact(&mut bytes).ok()?;
            if bytes != [0xff, 0xd8] {
                return None;
            }
            file.read_to_end(&mut bytes).ok()?;
            return Some(bytes);
        }
    }
    registered_bytes_by_name(path).map(|bytes| bytes.to_vec())
}

/// `jpeg` without its metadata (EXIF with a position or a preview, colour
/// profiles, comments), and whether it is gray. `None` unless every PDF
/// viewer reads it alike: `width` × `height`, eight bits a sample, baseline or
/// progressive Huffman coding, gray or YCbCr.
fn plain_jpeg(jpeg: &[u8], width: u32, height: u32) -> Option<(Vec<u8>, bool)> {
    let mut out = jpeg.get(..2).filter(|soi| *soi == [0xff, 0xd8])?.to_vec();
    let mut at = 2;
    let mut gray = None;
    let mut transform = None;
    loop {
        if *jpeg.get(at)? != 0xff {
            return None;
        }
        let marker = *jpeg.get(at + 1)?;
        // Any number of fill bytes may stand before a marker.
        if marker == 0xff {
            at += 1;
            continue;
        }
        if marker == 0xd9 {
            out.extend_from_slice(&[0xff, 0xd9]);
            let gray: bool = gray?;
            // The colour transform an Adobe segment stated must be the one a
            // reader takes without it.
            return (gray || transform.is_none_or(|t| t == 1)).then_some((out, gray));
        }
        let length = usize::from(u16::from_be_bytes([
            *jpeg.get(at + 2)?,
            *jpeg.get(at + 3)?,
        ]));
        let segment = jpeg.get(at..at + 2 + length)?;
        let body = segment.get(4..)?;
        at += 2 + length;
        match marker {
            0xc0..=0xc2 => {
                let size = |i: usize| {
                    Some(u32::from(u16::from_be_bytes([
                        *body.get(i)?,
                        *body.get(i + 1)?,
                    ])))
                };
                if *body.first()? != 8 || size(1)? != height || size(3)? != width {
                    return None;
                }
                let ids: Vec<u8> = body.get(6..)?.as_chunks::<3>().0.iter().map(|c| c[0]).collect();
                gray = Some(match ids.as_slice() {
                    [_] => true,
                    [_, _, _] if ids != b"RGB" => false,
                    _ => return None,
                });
                out.extend_from_slice(segment);
            }
            // Lossless, hierarchical and arithmetic coding.
            0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => return None,
            0xee if body.starts_with(b"Adobe") => transform = body.get(11).copied(),
            0xe1..=0xef | 0xfe => {}
            // A scan, with its coded data up to the next marker.
            0xda => {
                let data = jpeg.get(at..)?;
                let end = data
                    .windows(2)
                    .position(|p| p[0] == 0xff && !matches!(p[1], 0 | 0xd0..=0xd7 | 0xff))?;
                out.extend_from_slice(segment);
                out.extend_from_slice(&data[..end]);
                at += end;
            }
            _ => out.extend_from_slice(segment),
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "jpeg_source_tests.rs"]
mod tests;
