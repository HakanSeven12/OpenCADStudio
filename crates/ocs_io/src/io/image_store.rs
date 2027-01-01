//! An attached (linked) image made into one stored inside the drawing.
//!
//! An OLE frame is an upright rectangle: it has no turn, no clip boundary and
//! no pixel adjustments or fade of its own. The attached image's appearance is
//! drawn into the stored picture, so it keeps its look and its place. An image
//! that needs no changes keeps the bytes of its file.

use std::sync::atomic::{AtomicU16, Ordering};

use document::entities::{ClipMode, ImageDisplayFlags, Ole2Frame, RasterImage};
use document::types::Vector3;
use image::{DynamicImage, ImageDecoder as _, ImageFormat, Rgba, RgbaImage};
use ocs_model::media::image_source::RasterAdjust;

use super::ole_embed::{embedded_ole, EmbeddedImage, METAFILE_LIMIT};

/// Most pixels a picture is drawn again with (a turned image needs the box
/// around it). Past it the picture gets coarser, which the caller reports.
const MAX_PIXELS: f64 = 256.0 * 1024.0 * 1024.0;

/// Why an attached image cannot be stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// It has no size, or does not lie in a horizontal plane.
    NotFlat,
    /// It is not displayed, or its clip boundary leaves nothing to see.
    Hidden,
    /// The file is not found.
    Missing,
    /// The file cannot be decoded.
    Unreadable(String),
}

/// What [`store_images`] gives back.
#[derive(Clone, Debug)]
pub enum Outcome {
    /// More than was allowed; nothing is made. The number of images that can
    /// be stored and about how many bytes they add to the drawing.
    TooLarge {
        count: usize,
        bytes: u64,
    },
    Stored(Vec<Stored>),
}

/// An attached image and the frame that can take its place.
#[derive(Clone, Debug)]
pub struct Stored {
    /// The image as it was when its file was read.
    pub attached: RasterImage,
    pub frame: Result<Frame, StoreError>,
}

#[derive(Clone, Debug)]
pub struct Frame {
    pub ole: Ole2Frame,
    /// What the frame adds to the drawing, before the file's own compression.
    pub bytes: u64,
    /// See [`StoredPicture`].
    pub reduced: bool,
    pub see_through: bool,
    /// Other programs draw it with fewer pixels than it has.
    pub coarser: bool,
}

/// Make the frames for `images`, reading each file once. With `allowed`, only
/// if they add no more bytes than that. `progress` runs from 0 to 100.
pub fn store_images(
    images: Vec<RasterImage>,
    longest_side: Option<u32>,
    allowed: Option<u64>,
    progress: &AtomicU16,
) -> Outcome {
    let read = |image: &RasterImage| {
        crate::media::image_source::reference_bytes(&image.file_path).ok_or(StoreError::Missing)
    };
    if let Some(allowed) = allowed {
        let sizes: Vec<u64> = images
            .iter()
            .filter_map(|image| {
                read(image)
                    .and_then(|bytes| measure(image, &bytes, longest_side))
                    .ok()
            })
            .collect();
        let bytes = sizes.iter().sum();
        if bytes > allowed {
            return Outcome::TooLarge {
                count: sizes.len(),
                bytes,
            };
        }
    }
    let count = images.len();
    let stored = images.into_iter().enumerate().map(|(k, attached)| {
        let name = attached
            .file_path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_string();
        let frame = read(&attached)
            .and_then(|bytes| store_image(&attached, name, bytes, longest_side))
            .map(|picture| {
                let (ole, coarser) =
                    embedded_ole(&picture.image, picture.upper_left, picture.lower_right);
                Frame {
                    bytes: ole.encoded_payload().len() as u64,
                    ole,
                    reduced: picture.reduced,
                    see_through: picture.see_through,
                    coarser,
                }
            });
        progress.store(((k + 1) * 100 / count) as u16, Ordering::Relaxed);
        Stored { attached, frame }
    });
    Outcome::Stored(stored.collect())
}

/// About how many bytes `attached` adds to the drawing: its file and the plain
/// picture for other programs. Reads only the head of the file.
fn measure(
    attached: &RasterImage,
    bytes: &[u8],
    longest_side: Option<u32>,
) -> Result<u64, StoreError> {
    crate::media::image_source::register_jpeg2000();
    let unreadable = |error: image::ImageError| StoreError::Unreadable(error.to_string());
    let decoder = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| StoreError::Unreadable(error.to_string()))?
        .into_decoder()
        .map_err(unreadable)?;
    let (width, height) = decoder.dimensions();
    let grid = Placement::of(attached, [width, height])?.grid(longest_side);
    // Between the pixels of a turned or shrunk drawing lie new shades.
    let soft = grid.part.is_none() || grid.reduced;
    let bits = match decoder.original_color_type().bits_per_pixel() {
        1 if !soft => 1,
        2..=4 if !soft => 4,
        0..=8 => 8,
        _ => 24,
    };
    let [columns, rows] = grid.size.map(u64::from);
    let bitmap = ((columns * bits).div_ceil(32) * 4 * rows).min(METAFILE_LIMIT as u64);
    let pixels = f64::from(width) * f64::from(height);
    let file = bytes.len() as f64 * ((columns * rows) as f64 / pixels);
    Ok(bitmap + file as u64)
}

/// The picture for the OLE frame that takes an attached image's place.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredPicture {
    pub image: EmbeddedImage,
    pub upper_left: Vector3,
    pub lower_right: Vector3,
    /// Drawn again with fewer pixels than the file has.
    pub reduced: bool,
    /// Parts are see-through here; a program that draws the plain picture of
    /// the frame shows them white.
    pub see_through: bool,
}

/// The picture that shows `attached` as it is displayed now, made from the
/// `bytes` of its file. `longest_side` limits its pixels.
pub fn store_image(
    attached: &RasterImage,
    name: String,
    bytes: Vec<u8>,
    longest_side: Option<u32>,
) -> Result<StoredPicture, StoreError> {
    let file = EmbeddedImage::from_bytes(name, bytes).map_err(StoreError::Unreadable)?;
    let place = Placement::of(attached, [file.pixel_width, file.pixel_height])?;
    let keep_alpha = attached.flags.contains(ImageDisplayFlags::TRANSPARENCY_ON);
    let mut adjust = RasterAdjust::of(attached);
    adjust.white_background &= keep_alpha;
    let adjusted = !adjust.is_identity() || attached.fade != 0;
    let grid = place.grid(longest_side);

    let decoded = image::load_from_memory(&file.bytes)
        .map_err(|error| StoreError::Unreadable(error.to_string()))?;
    let as_it_is = |image: EmbeddedImage, see_through: bool| StoredPicture {
        image,
        upper_left: grid.upper_left,
        lower_right: grid.lower_right,
        reduced: false,
        see_through,
    };
    let untouched = grid.same_as_file && !adjusted;
    let has_alpha = decoded.color().has_alpha();
    if untouched && !has_alpha {
        return Ok(as_it_is(file, false));
    }
    let mut source = decoded.into_rgba8();
    let see_through = has_alpha && source.pixels().any(|pixel| pixel[3] < 255);
    if untouched && (keep_alpha || !see_through) {
        return Ok(as_it_is(file, see_through));
    }

    if see_through && !keep_alpha {
        // Shown without its transparency: the colours under it appear.
        by_rows(&mut source, |_, row| {
            row.iter_mut().for_each(|pixel| pixel[3] = 255)
        });
    }
    if adjusted {
        adjust.apply(&mut source);
        fade_towards_white(&mut source, attached.fade);
    }
    let mut picture = grid.draw(&source, &place);
    drop(source);
    if let Some(clip) = &grid.clip {
        cut(&mut picture, clip, place.inverted);
    }
    let jpeg = matches!(image::guess_format(&file.bytes), Ok(ImageFormat::Jpeg));
    let (pixel_width, pixel_height) = picture.dimensions();
    let (bytes, see_through) = encode(picture, jpeg).map_err(StoreError::Unreadable)?;
    Ok(StoredPicture {
        image: EmbeddedImage {
            bytes,
            pixel_width,
            pixel_height,
            name: file.name,
            source: None,
        },
        upper_left: grid.upper_left,
        lower_right: grid.lower_right,
        reduced: grid.reduced,
        see_through,
    })
}

/// Where the pixels of the file lie in the drawing: `origin` is the lower left
/// corner of the picture, `u` and `v` lead one pixel right and one pixel up.
struct Placement {
    origin: [f64; 2],
    z: f64,
    u: [f64; 2],
    v: [f64; 2],
    size: [f64; 2],
    /// The clip boundary in pixels, x right and y up from `origin`.
    clip: Option<Vec<[f64; 2]>>,
    /// The boundary hides its inside.
    inverted: bool,
}

/// The pixels to make: their number, the rectangle they fill and how they are
/// taken from the file.
struct Grid {
    size: [u32; 2],
    upper_left: Vector3,
    lower_right: Vector3,
    /// The whole file, upright and at its own size.
    same_as_file: bool,
    reduced: bool,
    /// The first file column and row (from the top) and the number of each
    /// that the pixels cover exactly; `None` for an image at an angle.
    part: Option<[u32; 4]>,
    /// The boundary still to cut, in pixels of the grid (y down).
    clip: Option<Vec<[f64; 2]>>,
}

impl Placement {
    /// `pixels` are those of the file.
    fn of(image: &RasterImage, pixels: [u32; 2]) -> Result<Self, StoreError> {
        if !image.flags.contains(ImageDisplayFlags::SHOW_IMAGE) {
            return Err(StoreError::Hidden);
        }
        let [width, height] = pixels.map(f64::from);
        // The entity counts its own pixels; the file may have been replaced by
        // one with more or fewer, which fills the same frame.
        let (across, up) = (image.size.x / width, image.size.y / height);
        let (u, v) = (image.u_vector, image.v_vector);
        let o = image.insertion_point;
        let all = [across, up, u.x, u.y, u.z, v.x, v.y, v.z, o.x, o.y, o.z];
        if width < 1.0 || height < 1.0 || all.iter().any(|value| !value.is_finite()) {
            return Err(StoreError::NotFlat);
        }
        let (pu, pv) = ([u.x * across, u.y * across], [v.x * up, v.y * up]);
        let (long_u, long_v) = (pu[0].hypot(pu[1]), pv[0].hypot(pv[1]));
        let tilted = (u.z * image.size.x).abs() > 1e-6 * long_u * width
            || (v.z * image.size.y).abs() > 1e-6 * long_v * height;
        let area = pu[0] * pv[1] - pu[1] * pv[0];
        let spread = area.abs() > 1e-9 * long_u * long_v;
        if tilted || !spread {
            return Err(StoreError::NotFlat);
        }
        let clip = crate::entities::raster_image::image_clip_polygon(image).map(|polygon| {
            let scale = [width / image.size.x, height / image.size.y];
            polygon
                .iter()
                .map(|p| [p[0] * scale[0], p[1] * scale[1]])
                .collect::<Vec<_>>()
        });
        let place = Self {
            origin: [o.x, o.y],
            z: o.z,
            u: pu,
            v: pv,
            size: [width, height],
            inverted: clip.is_some() && image.clip_boundary.clip_mode == ClipMode::Inside,
            clip,
        };
        let [left, bottom, right, top] = place.visible();
        if right - left < 1e-9 || top - bottom < 1e-9 {
            return Err(StoreError::Hidden);
        }
        Ok(place)
    }

    /// The box around what shows, in file pixels: left, bottom, right, top.
    fn visible(&self) -> [f64; 4] {
        let whole = [0.0, 0.0, self.size[0], self.size[1]];
        match &self.clip {
            Some(polygon) if !self.inverted => {
                let of = bounds(polygon.iter().copied());
                [
                    of[0].max(0.0),
                    of[1].max(0.0),
                    of[2].min(whole[2]),
                    of[3].min(whole[3]),
                ]
            }
            _ => whole,
        }
    }

    fn world(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        [
            self.origin[0] + self.u[0] * x + self.v[0] * y,
            self.origin[1] + self.u[1] * x + self.v[1] * y,
        ]
    }

    /// Whether the image is upright or turned by quarters (mirrored or not),
    /// so that its pixels stay pixels; the largest slip allowed over the whole
    /// image is a quarter of one. `Some(true)` for a quarter turn.
    fn quarter(&self) -> Option<bool> {
        let [width, height] = self.size;
        let pixel = self.pixel() / 4.0;
        let slip = |a: f64, b: f64| (a * width).abs() < pixel && (b * height).abs() < pixel;
        if slip(self.u[1], self.v[0]) {
            Some(false)
        } else if slip(self.u[0], self.v[1]) {
            Some(true)
        } else {
            None
        }
    }

    /// The shorter side of one pixel in the drawing.
    fn pixel(&self) -> f64 {
        self.u[0].hypot(self.u[1]).min(self.v[0].hypot(self.v[1]))
    }

    fn grid(&self, longest_side: Option<u32>) -> Grid {
        let [left, bottom, right, top] = self.visible();
        let turn = self.quarter();
        let (rect, mut size, part) = match turn {
            Some(quarter) => {
                // Whole pixels: the edges move by half a pixel at most.
                let [width, height] = self.size;
                let edge = |low: f64, high: f64, end: f64| {
                    let low = low.round().min(end - 1.0);
                    (low, high.round().clamp(low + 1.0, end))
                };
                let (x0, x1) = edge(left, right, width);
                let (y0, y1) = edge(bottom, top, height);
                let rect = bounds([[x0, y0], [x1, y1]].map(|p| self.world(p)).into_iter());
                let part = [
                    x0 as u32,
                    (height - y1) as u32,
                    (x1 - x0) as u32,
                    (y1 - y0) as u32,
                ];
                let size = if quarter {
                    [part[3], part[2]]
                } else {
                    [part[2], part[3]]
                };
                (rect, size, Some(part))
            }
            None => {
                let shown = [[left, bottom], [right, bottom], [right, top], [left, top]];
                let mut rect = bounds(shown.map(|p| self.world(p)).into_iter());
                if let (Some(polygon), false) = (&self.clip, self.inverted) {
                    let of = bounds(polygon.iter().map(|p| self.world(*p)));
                    rect = [
                        rect[0].max(of[0]),
                        rect[1].max(of[1]),
                        rect[2].min(of[2]),
                        rect[3].min(of[3]),
                    ];
                }
                let count = |length: f64| (length / self.pixel()).ceil().clamp(1.0, 1e6) as u32;
                (
                    rect,
                    [count(rect[2] - rect[0]), count(rect[3] - rect[1])],
                    None,
                )
            }
        };
        let (long, pixels) = (
            size[0].max(size[1]),
            f64::from(size[0]) * f64::from(size[1]),
        );
        let shrink = longest_side
            .map_or(1.0, |limit| f64::from(limit.max(1)) / f64::from(long))
            .min((MAX_PIXELS / pixels).sqrt());
        let reduced = shrink < 1.0;
        if reduced {
            size = size.map(|side| ((f64::from(side) * shrink).round() as u32).max(1));
        }
        let inside_rectangle = turn.is_some()
            && !self.inverted
            && self
                .clip
                .as_ref()
                .is_some_and(|polygon| is_rectangle(polygon));
        let clip = self
            .clip
            .as_ref()
            .filter(|_| !inside_rectangle)
            .map(|polygon| {
                let (across, down) = (
                    f64::from(size[0]) / (rect[2] - rect[0]),
                    f64::from(size[1]) / (rect[3] - rect[1]),
                );
                polygon
                    .iter()
                    .map(|p| {
                        let [x, y] = self.world(*p);
                        [(x - rect[0]) * across, (rect[3] - y) * down]
                    })
                    .collect()
            });
        let whole = part == Some([0, 0, self.size[0] as u32, self.size[1] as u32]);
        Grid {
            size,
            upper_left: Vector3::new(rect[0], rect[3], self.z),
            lower_right: Vector3::new(rect[2], rect[1], self.z),
            same_as_file: whole
                && turn == Some(false)
                && self.u[0] > 0.0
                && self.v[1] > 0.0
                && !reduced
                && clip.is_none(),
            reduced,
            part,
            clip,
        }
    }
}

impl Grid {
    /// The pixels of `source` (the whole file) laid on the grid.
    fn draw(&self, source: &RgbaImage, place: &Placement) -> RgbaImage {
        let Some([left, top, columns, rows]) = self.part else {
            return self.sample(source, place);
        };
        // Quarter turns and mirrors: every pixel moves whole.
        let quarter = place.quarter() == Some(true);
        let (right, up) = if quarter {
            (place.v[0] > 0.0, place.u[1] > 0.0)
        } else {
            (place.u[0] > 0.0, place.v[1] > 0.0)
        };
        let (width, height) = if quarter {
            (rows, columns)
        } else {
            (columns, rows)
        };
        let mut out = RgbaImage::new(width, height);
        by_rows(&mut out, |y, row| {
            for (x, pixel) in row.iter_mut().enumerate() {
                let x = x as u32;
                let (column, line) = if quarter {
                    (
                        if up { columns - 1 - y } else { y },
                        if right { rows - 1 - x } else { x },
                    )
                } else {
                    (
                        if right { x } else { columns - 1 - x },
                        if up { y } else { rows - 1 - y },
                    )
                };
                *pixel = source.get_pixel(left + column, top + line).0;
            }
        });
        if [width, height] == self.size {
            return out;
        }
        image::imageops::thumbnail(&out, self.size[0], self.size[1])
    }

    /// An image at an angle: every pixel of the grid reads the four of the
    /// file around its centre; outside the image it stays empty.
    fn sample(&self, source: &RgbaImage, place: &Placement) -> RgbaImage {
        let (left, top) = (self.upper_left.x, self.upper_left.y);
        let step = [
            (self.lower_right.x - left) / f64::from(self.size[0]),
            (top - self.lower_right.y) / f64::from(self.size[1]),
        ];
        // Fewer pixels than the file: make the file as coarse first, or thin
        // lines fall between the samples.
        let coarse = self.reduced.then(|| {
            let factor = (place.pixel() / step[0].max(step[1])).min(1.0);
            let side = |length: f64| ((length * factor).round() as u32).max(1);
            image::imageops::thumbnail(source, side(place.size[0]), side(place.size[1]))
        });
        let source = coarse.as_ref().unwrap_or(source);
        let (width, height) = source.dimensions();
        let scale = [
            f64::from(width) / place.size[0],
            f64::from(height) / place.size[1],
        ];
        let (u, v) = (place.u, place.v);
        let area = u[0] * v[1] - u[1] * v[0];
        let at = |column: i64, row: i64| -> [f32; 4] {
            if column < 0 || row < 0 || column >= i64::from(width) || row >= i64::from(height) {
                return [0.0; 4];
            }
            let Rgba([r, g, b, a]) = *source.get_pixel(column as u32, row as u32);
            let a = f32::from(a) / 255.0;
            [f32::from(r) * a, f32::from(g) * a, f32::from(b) * a, a]
        };
        let mut out = RgbaImage::new(self.size[0], self.size[1]);
        by_rows(&mut out, |y, row| {
            let dy = top - (f64::from(y) + 0.5) * step[1] - place.origin[1];
            for (x, pixel) in row.iter_mut().enumerate() {
                let dx = left + (x as f64 + 0.5) * step[0] - place.origin[0];
                let column = (dx * v[1] - dy * v[0]) / area * scale[0] - 0.5;
                let line = (place.size[1] - (u[0] * dy - u[1] * dx) / area) * scale[1] - 0.5;
                let (c, l) = (column.floor(), line.floor());
                if c < -1.0 || l < -1.0 || c > f64::from(width) || l > f64::from(height) {
                    continue;
                }
                let (fx, fy) = ((column - c) as f32, (line - l) as f32);
                let (c, l) = (c as i64, l as i64);
                let mut sum = [0.0f32; 4];
                for (corner, weight) in [
                    (at(c, l), (1.0 - fx) * (1.0 - fy)),
                    (at(c + 1, l), fx * (1.0 - fy)),
                    (at(c, l + 1), (1.0 - fx) * fy),
                    (at(c + 1, l + 1), fx * fy),
                ] {
                    for (total, part) in sum.iter_mut().zip(corner) {
                        *total += part * weight;
                    }
                }
                if sum[3] > 0.0 {
                    for k in 0..3 {
                        pixel[k] = (sum[k] / sum[3]).round().clamp(0.0, 255.0) as u8;
                    }
                    pixel[3] = (sum[3] * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        });
        out
    }
}

/// Run `work` on every row of the picture (its number from the top and its
/// pixels), several at a time.
fn by_rows(picture: &mut RgbaImage, work: impl Fn(u32, &mut [[u8; 4]]) + Sync + Send) {
    use crate::par::prelude::*;
    let width = picture.width().max(1) as usize;
    let pixels = picture.as_chunks_mut().0;
    let rows: Vec<_> = pixels.chunks_mut(width).enumerate().collect();
    rows.into_par_iter()
        .for_each(|(y, row)| work(y as u32, row));
}

/// Cut `clip` out of the picture: what lies outside it goes, or what lies
/// inside when `inverted`. Edges are smooth, and a boundary that crosses
/// itself fills even-odd, as on screen.
fn cut(picture: &mut RgbaImage, clip: &[[f64; 2]], inverted: bool) {
    const LINES: u32 = 4;
    let width = f64::from(picture.width());
    by_rows(picture, |y, row| {
        let mut cover = vec![0.0f32; row.len() + 1];
        for line in 0..LINES {
            let y = f64::from(y) + (f64::from(line) + 0.5) / f64::from(LINES);
            let mut crossings: Vec<f64> = clip
                .iter()
                .zip(clip.iter().cycle().skip(1))
                .filter(|(a, b)| (a[1] <= y) != (b[1] <= y))
                .map(|(a, b)| a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
                .map(|x| x.clamp(0.0, width))
                .collect();
            crossings.sort_by(f64::total_cmp);
            for span in crossings.as_chunks::<2>().0 {
                let (first, last) = (span[0] as usize, span[1] as usize);
                if first == last {
                    cover[first] += (span[1] - span[0]) as f32;
                } else {
                    cover[first] += (first as f64 + 1.0 - span[0]) as f32;
                    cover[first + 1..last]
                        .iter_mut()
                        .for_each(|part| *part += 1.0);
                    cover[last] += (span[1] - last as f64) as f32;
                }
            }
        }
        for (pixel, part) in row.iter_mut().zip(&cover) {
            let part = (part / LINES as f32).clamp(0.0, 1.0);
            let part = if inverted { 1.0 - part } else { part };
            pixel[3] = (f32::from(pixel[3]) * part).round() as u8;
        }
    });
}

/// A faded picture goes towards the white of the paper, preserving alpha.
fn fade_towards_white(picture: &mut RgbaImage, fade: u8) {
    if fade == 0 {
        return;
    }
    let kept = f32::from(100 - fade.min(100)) / 100.0;
    by_rows(picture, |_, row| {
        for pixel in row {
            for channel in &mut pixel[..3] {
                *channel = (255.0 - f32::from(255 - *channel) * kept).round() as u8;
            }
        }
    });
}

/// See-through parts laid on white paper.
pub(super) fn on_white(picture: &mut RgbaImage) {
    by_rows(picture, |_, row| {
        for pixel in row {
            let alpha = u32::from(pixel[3]);
            if alpha < 255 {
                for channel in &mut pixel[..3] {
                    let mixed = u32::from(*channel) * alpha + 255 * (255 - alpha);
                    *channel = ((mixed + 127) / 255) as u8;
                }
                pixel[3] = 255;
            }
        }
    });
}

/// The picture as a file, and whether parts of it are see-through. A photo
/// stays a JPEG; everything else is stored without loss.
fn encode(picture: RgbaImage, jpeg: bool) -> Result<(Vec<u8>, bool), String> {
    let see_through = picture.pixels().any(|pixel| pixel[3] < 255);
    let grey = picture
        .pixels()
        .all(|pixel| pixel[0] == pixel[1] && pixel[1] == pixel[2]);
    let picture = DynamicImage::ImageRgba8(picture);
    let mut out = std::io::Cursor::new(Vec::new());
    let written = if see_through {
        picture.write_to(&mut out, ImageFormat::Png)
    } else if jpeg {
        let coder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92);
        DynamicImage::ImageRgb8(picture.into_rgb8()).write_with_encoder(coder)
    } else if grey {
        DynamicImage::ImageLuma8(picture.into_luma8()).write_to(&mut out, ImageFormat::Png)
    } else {
        DynamicImage::ImageRgb8(picture.into_rgb8()).write_to(&mut out, ImageFormat::Png)
    };
    written.map_err(|error| error.to_string())?;
    Ok((out.into_inner(), see_through))
}

fn bounds(points: impl Iterator<Item = [f64; 2]>) -> [f64; 4] {
    points.fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |of, p| {
            [
                of[0].min(p[0]),
                of[1].min(p[1]),
                of[2].max(p[0]),
                of[3].max(p[1]),
            ]
        },
    )
}

/// Four corners that are those of the box around them.
fn is_rectangle(polygon: &[[f64; 2]]) -> bool {
    let of = bounds(polygon.iter().copied());
    polygon.len() == 4
        && (0..4).all(|k| {
            let (a, b) = (polygon[k], polygon[(k + 1) % 4]);
            (a[0] == b[0]) != (a[1] == b[1])
                && (a[0] == of[0] || a[0] == of[2])
                && (a[1] == of[1] || a[1] == of[3])
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::ClipBoundary;
    use document::types::Vector2;

    const WIDTH: u32 = 48;
    const HEIGHT: u32 = 36;
    /// Side of the one-coloured blocks of [`picture`].
    const BLOCK: u32 = 12;

    /// Twelve blocks, each of its own colour.
    fn picture() -> RgbaImage {
        RgbaImage::from_fn(WIDTH, HEIGHT, |x, y| {
            let k = (y / BLOCK * 4 + x / BLOCK) as u8;
            Rgba([k * 20, 255 - k * 15, (k % 3) * 100, 255])
        })
    }

    fn png(picture: &RgbaImage) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn attached(u: [f64; 2], v: [f64; 2]) -> RasterImage {
        let origin = Vector3::new(5.0, 7.0, 2.0);
        let mut image = RasterImage::new("a.png", origin, WIDTH.into(), HEIGHT.into());
        image.u_vector = Vector3::new(u[0], u[1], 0.0);
        image.v_vector = Vector3::new(v[0], v[1], 0.0);
        image
    }

    fn clip(image: &mut RasterImage, boundary: ClipBoundary, inside: bool) {
        image.clip_boundary = boundary;
        image.clipping_enabled = true;
        if inside {
            image.clip_boundary.clip_mode = ClipMode::Inside;
        }
    }

    fn store(image: &RasterImage, picture: &RgbaImage) -> StoredPicture {
        store_image(image, "a.png".into(), png(picture), None).unwrap()
    }

    /// Compare the stored picture with the attached one, point by point in the
    /// drawing. Points close to an edge (of a block, the clip or the picture)
    /// are left out. Returns how many showed a colour and how many
    /// showed nothing.
    fn same_look(image: &RasterImage, picture: &RgbaImage, what: &str) -> (usize, usize) {
        let stored = store(image, picture);
        let pixels = image::load_from_memory(&stored.image.bytes)
            .unwrap()
            .into_rgba8();
        assert_eq!(
            pixels.dimensions(),
            (stored.image.pixel_width, stored.image.pixel_height)
        );
        let (a, b) = (stored.upper_left, stored.lower_right);
        assert_eq!((a.z, b.z), (2.0, 2.0), "{what}");
        let polygon = crate::entities::raster_image::image_clip_polygon(image);
        let inverted = image.clip_boundary.clip_mode == ClipMode::Inside;
        let (u, v, o) = (image.u_vector, image.v_vector, image.insertion_point);
        let area = u.x * v.y - u.y * v.x;
        let (mut seen, mut empty) = (0, 0);
        const STEPS: u32 = 97;
        for (i, j) in (0..STEPS).flat_map(|i| (0..STEPS).map(move |j| (i, j))) {
            let part = |k: u32| (f64::from(k) + 0.5) / f64::from(STEPS);
            let p = [a.x + (b.x - a.x) * part(i), a.y + (b.y - a.y) * part(j)];
            let (dx, dy) = (p[0] - o.x, p[1] - o.y);
            // Entity pixels, y up; the file may have more of them.
            let at = [(dx * v.y - dy * v.x) / area, (u.x * dy - u.y * dx) / area];
            let more = f64::from(picture.width()) / image.size.x;
            let block = f64::from(picture.width()) / 4.0 / more;
            let near = |value: f64| {
                let rest = value.rem_euclid(block);
                rest.min(block - rest) < 2.0
            };
            let inside = |p: &[f64; 2]| {
                p[0] > 0.0 && p[1] > 0.0 && p[0] < image.size.x && p[1] < image.size.y
            };
            let mut visible = inside(&at);
            if (visible && (near(at[0]) || near(at[1])))
                || visible
                    != [[-1.5, -1.5], [1.5, 1.5], [-1.5, 1.5], [1.5, -1.5]]
                        .iter()
                        .any(|d| inside(&[at[0] + d[0], at[1] + d[1]]))
            {
                continue;
            }
            if let Some(polygon) = &polygon {
                let (mut within, mut nearest) = (false, f64::INFINITY);
                for (a, b) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
                    let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [at[0] - a[0], at[1] - a[1]]);
                    if (a[1] <= at[1]) != (b[1] <= at[1]) && ap[1] / ab[1] * ab[0] > ap[0] {
                        within = !within;
                    }
                    let along = (ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]);
                    let along = along.clamp(0.0, 1.0);
                    nearest = nearest.min((ap[0] - along * ab[0]).hypot(ap[1] - along * ab[1]));
                }
                if nearest < 1.5 {
                    continue;
                }
                visible &= within != inverted;
            }
            let of = [part(i), part(j)];
            let got = pixels
                .get_pixel(
                    (of[0] * f64::from(pixels.width())) as u32,
                    (of[1] * f64::from(pixels.height())) as u32,
                )
                .0;
            if !visible {
                assert_eq!(got[3], 0, "{what}: {at:?}");
                empty += 1;
                continue;
            }
            let expected = picture
                .get_pixel(
                    (at[0] * more) as u32,
                    ((image.size.y - at[1]) * more) as u32,
                )
                .0;
            let far = got.iter().zip(expected).any(|(a, b)| a.abs_diff(b) > 1);
            assert!(!far, "{what}: {at:?} is {got:?}, not {expected:?}");
            seen += 1;
        }
        (seen, empty)
    }

    #[test]
    fn the_stored_picture_shows_what_the_attached_one_showed() {
        let (c, s) = (0.5 * 30f64.to_radians().cos(), 0.25);
        let turns: [(&str, [f64; 2], [f64; 2]); 13] = [
            ("upright", [0.5, 0.0], [0.0, 0.5]),
            ("90", [0.0, 0.5], [-0.5, 0.0]),
            ("180", [-0.5, 0.0], [0.0, -0.5]),
            ("270", [0.0, -0.5], [0.5, 0.0]),
            ("mirrored", [-0.5, 0.0], [0.0, 0.5]),
            ("upside down", [0.5, 0.0], [0.0, -0.5]),
            ("90 mirrored", [0.0, 0.5], [0.5, 0.0]),
            ("270 mirrored", [0.0, -0.5], [-0.5, 0.0]),
            ("30", [c, s], [-s, c]),
            ("30 mirrored", [c, s], [s, -c]),
            ("stretched", [0.5, 0.0], [0.0, 0.2]),
            ("90 stretched", [0.0, 0.5], [-0.2, 0.0]),
            ("slanted", [0.5, 0.0], [0.2, 0.4]),
        ];
        let rectangle =
            || ClipBoundary::rectangular(Vector2::new(5.5, 3.5), Vector2::new(33.5, 27.5));
        let five_points = || {
            ClipBoundary::polygonal(
                [
                    [4.0, 2.0],
                    [40.0, 6.0],
                    [30.0, 18.0],
                    [44.0, 33.0],
                    [8.0, 30.0],
                    [4.0, 2.0],
                ]
                .map(|p| Vector2::new(p[0], p[1]))
                .to_vec(),
            )
        };
        for (name, u, v) in turns {
            let (seen, _) = same_look(&attached(u, v), &picture(), name);
            assert!(seen > 2000, "{name}: {seen} points");
            for (kind, boundary, inside) in [
                ("rectangle", rectangle(), false),
                ("rectangle inside", rectangle(), true),
                ("polygon", five_points(), false),
                ("polygon inside", five_points(), true),
            ] {
                let mut image = attached(u, v);
                clip(&mut image, boundary, inside);
                let what = format!("{name}, {kind}");
                let (seen, empty) = same_look(&image, &picture(), &what);
                assert!(seen > 500, "{what}: {seen} points");
                // Only an upright rectangle needs nothing cut away.
                let turned = name.starts_with("30") || name == "slanted";
                let cut = turned || kind != "rectangle";
                assert_eq!(empty > 0, cut, "{what}: {empty} empty points");
            }
        }
    }

    #[test]
    fn an_upright_image_keeps_the_bytes_of_its_file() {
        let mut image = attached([0.5, 0.0], [0.0, 0.5]);
        let bytes = png(&picture());
        let stored = store_image(&image, "a.png".into(), bytes.clone(), None).unwrap();
        assert!(stored.image.bytes == bytes);
        assert_eq!(stored.upper_left, Vector3::new(5.0, 25.0, 2.0));
        assert_eq!(stored.lower_right, Vector3::new(29.0, 7.0, 2.0));
        assert!(!stored.reduced && !stored.see_through);
        // A boundary around the whole image changes nothing either.
        image.clipping_enabled = true;
        let clipped = store_image(&image, "a.png".into(), bytes.clone(), None).unwrap();
        assert!(clipped == stored);
        // A photo stays the photo it was.
        let mut jpeg = std::io::Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(picture())
            .into_rgb8()
            .write_to(&mut jpeg, ImageFormat::Jpeg)
            .unwrap();
        let jpeg = jpeg.into_inner();
        let photo = store_image(&image, "a.jpg".into(), jpeg.clone(), None).unwrap();
        assert!(photo.image.bytes == jpeg);
        // Turned, it is written again as one.
        let turned = attached([0.0, 0.5], [-0.5, 0.0]);
        let photo = store_image(&turned, "a.jpg".into(), jpeg, None).unwrap();
        assert!(matches!(
            image::guess_format(&photo.image.bytes),
            Ok(ImageFormat::Jpeg)
        ));
        assert_eq!(
            (photo.image.pixel_width, photo.image.pixel_height),
            (HEIGHT, WIDTH)
        );
    }

    #[test]
    fn a_rectangle_is_cropped_to_its_pixels() {
        let mut image = attached([0.5, 0.0], [0.0, 0.5]);
        let boundary = ClipBoundary::rectangular(Vector2::new(33.5, 27.5), Vector2::new(5.5, 3.5));
        clip(&mut image, boundary, false);
        let stored = store(&image, &picture());
        assert_eq!(
            (stored.image.pixel_width, stored.image.pixel_height),
            (28, 24)
        );
        // Columns 6 to 34 and rows 4 to 28 from the top.
        assert_eq!(stored.upper_left, Vector3::new(8.0, 23.0, 2.0));
        assert_eq!(stored.lower_right, Vector3::new(22.0, 11.0, 2.0));
        assert!(!stored.see_through);
    }

    #[test]
    fn a_file_with_other_pixels_fills_the_same_frame() {
        let finer = image::imageops::resize(
            &picture(),
            WIDTH * 3,
            HEIGHT * 3,
            image::imageops::FilterType::Nearest,
        );
        for (name, u, v) in [
            ("upright", [0.5, 0.0], [0.0, 0.5]),
            ("90", [0.0, 0.5], [-0.5, 0.0]),
            ("30", [0.433, 0.25], [-0.25, 0.433]),
        ] {
            let mut image = attached(u, v);
            assert!(same_look(&image, &finer, name).0 > 2000);
            let boundary =
                ClipBoundary::rectangular(Vector2::new(5.5, 3.5), Vector2::new(33.5, 27.5));
            clip(&mut image, boundary, false);
            assert!(same_look(&image, &finer, name).0 > 1000);
        }
    }

    #[test]
    fn brightness_contrast_and_fade_are_drawn_in() {
        let mut image = attached([0.5, 0.0], [0.0, 0.5]);
        (image.brightness, image.contrast, image.fade) = (70, 40, 25);
        let stored = store(&image, &picture());
        let pixels = image::load_from_memory(&stored.image.bytes)
            .unwrap()
            .into_rgba8();
        let levels = crate::media::image_source::brightness_contrast_lut(70, 40);
        for (got, of) in pixels.pixels().zip(picture().pixels()) {
            for (got, of) in got.0[..3].iter().zip(of.0) {
                let shown = f32::from(levels[usize::from(of)]);
                let paper = shown * 0.75 + 255.0 * 0.25;
                assert!(
                    (f32::from(*got) - paper).abs() <= 1.0,
                    "{got} for {of}: {paper}"
                );
            }
        }
        assert!(!stored.see_through);
    }

    #[test]
    fn stored_picture_keeps_the_white_key_only_while_transparency_is_on() {
        let image = attached([0.5, 0.0], [0.0, 0.5]);
        let mut drawing = document::Document::new();
        let handle = drawing
            .add_entity(document::EntityType::RasterImage(Box::new(image)))
            .unwrap();
        ocs_model::media::image_source::set_white_background(&mut drawing, handle, true);
        let Some(document::EntityType::RasterImage(image)) = drawing.get_entity_mut(handle) else {
            panic!("expected the attached image");
        };
        let mut photo = picture();
        let margin = Rgba([250, 253, 255, 255]);
        let detail = Rgba([20, 40, 60, 128]);
        photo.put_pixel(0, 0, margin);
        photo.put_pixel(1, 0, detail);

        let stored = store(image, &photo);
        let pixels = image::load_from_memory(&stored.image.bytes)
            .unwrap()
            .into_rgba8();
        assert!(stored.see_through);
        assert_eq!(pixels.get_pixel(0, 0)[3], 0);
        assert_eq!(*pixels.get_pixel(1, 0), detail);

        image.flags.remove(ImageDisplayFlags::TRANSPARENCY_ON);
        let stored = store(image, &photo);
        let pixels = image::load_from_memory(&stored.image.bytes)
            .unwrap()
            .into_rgba8();
        assert!(!stored.see_through);
        assert_eq!(*pixels.get_pixel(0, 0), margin);
        assert_eq!(*pixels.get_pixel(1, 0), Rgba([20, 40, 60, 255]));
    }

    #[test]
    fn transparency_is_kept_only_where_it_is_shown() {
        let mut see_through = picture();
        see_through
            .pixels_mut()
            .take(300)
            .for_each(|pixel| pixel[3] = 0);
        let bytes = png(&see_through);
        let mut image = attached([0.5, 0.0], [0.0, 0.5]);
        image.flags |= ImageDisplayFlags::TRANSPARENCY_ON;
        let shown = store_image(&image, "a.png".into(), bytes.clone(), None).unwrap();
        assert!(shown.see_through && shown.image.bytes == bytes);
        image.flags.remove(ImageDisplayFlags::TRANSPARENCY_ON);
        let hidden = store_image(&image, "a.png".into(), bytes, None).unwrap();
        assert!(!hidden.see_through);
        let pixels = image::load_from_memory(&hidden.image.bytes)
            .unwrap()
            .into_rgba8();
        assert!(pixels == picture());
    }

    #[test]
    fn a_limit_makes_the_picture_coarser_in_the_same_place() {
        for (u, v) in [([0.5, 0.0], [0.0, 0.5]), ([0.433, 0.25], [-0.25, 0.433])] {
            let image = attached(u, v);
            let full = store(&image, &picture());
            let small = store_image(&image, "a.png".into(), png(&picture()), Some(24)).unwrap();
            assert!(small.reduced && !full.reduced);
            assert_eq!(small.image.pixel_width.max(small.image.pixel_height), 24);
            assert_eq!(
                (small.upper_left, small.lower_right),
                (full.upper_left, full.lower_right)
            );
            // The middle of the lower left block.
            let pixels = image::load_from_memory(&small.image.bytes)
                .unwrap()
                .into_rgba8();
            let world = [5.0 + 6.0 * (u[0] + v[0]), 7.0 + 6.0 * (u[1] + v[1])];
            let (a, b) = (small.upper_left, small.lower_right);
            let x = (world[0] - a.x) / (b.x - a.x) * f64::from(pixels.width());
            let y = (world[1] - a.y) / (b.y - a.y) * f64::from(pixels.height());
            let got = pixels.get_pixel(x as u32, y as u32).0;
            let expected = picture().get_pixel(6, HEIGHT - 6).0;
            assert!(
                got.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 2),
                "{got:?} {expected:?}"
            );
        }
        // A limit above the size of the file leaves it alone.
        let image = attached([0.5, 0.0], [0.0, 0.5]);
        let bytes = png(&picture());
        let same = store_image(&image, "a.png".into(), bytes.clone(), Some(WIDTH)).unwrap();
        assert!(!same.reduced && same.image.bytes == bytes);
    }

    #[test]
    fn what_cannot_be_stored_says_why() {
        let bytes = png(&picture());
        let store = |image: &RasterImage, bytes: &[u8]| {
            store_image(image, "a.png".into(), bytes.to_vec(), None).map(|_| ())
        };
        let good = attached([0.5, 0.0], [0.0, 0.5]);
        assert_eq!(store(&good, &bytes), Ok(()));
        let mut tilted = good.clone();
        tilted.v_vector = Vector3::new(0.0, 0.4, 0.3);
        assert_eq!(store(&tilted, &bytes), Err(StoreError::NotFlat));
        let mut line = good.clone();
        line.v_vector = line.u_vector;
        assert_eq!(store(&line, &bytes), Err(StoreError::NotFlat));
        let mut empty = good.clone();
        empty.size = Vector2::new(0.0, 0.0);
        assert_eq!(store(&empty, &bytes), Err(StoreError::NotFlat));
        let mut away = good.clone();
        let boundary = ClipBoundary::rectangular(Vector2::new(60.0, 2.0), Vector2::new(80.0, 9.0));
        clip(&mut away, boundary, false);
        assert_eq!(store(&away, &bytes), Err(StoreError::Hidden));
        let mut off = good.clone();
        off.flags.remove(ImageDisplayFlags::SHOW_IMAGE);
        assert_eq!(store(&off, &bytes), Err(StoreError::Hidden));
        assert!(matches!(
            store(&good, b"not a picture"),
            Err(StoreError::Unreadable(_))
        ));
    }

    #[test]
    fn a_batch_reports_its_size_first_and_every_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.png");
        std::fs::write(&path, png(&picture())).unwrap();
        let mut found = attached([0.5, 0.0], [0.0, 0.5]);
        found.file_path = path.to_string_lossy().into_owned();
        let mut missing = found.clone();
        missing.file_path = folder.path().join("no.png").to_string_lossy().into_owned();
        let progress = AtomicU16::new(0);
        let images = vec![found.clone(), missing.clone(), found.clone()];

        let asked = store_images(images.clone(), None, Some(1000), &progress);
        let Outcome::TooLarge { count: 2, bytes } = asked else {
            panic!("{asked:?}");
        };
        let stored = store_images(images, None, Some(bytes), &progress);
        let Outcome::Stored(stored) = stored else {
            panic!("{stored:?}");
        };
        assert_eq!(progress.load(Ordering::Relaxed), 100);
        assert_eq!(stored[1].attached, missing);
        assert_eq!(stored[1].frame.as_ref().err(), Some(&StoreError::Missing));
        let frame = stored[0].frame.as_ref().unwrap();
        assert_eq!(frame.ole.upper_left_corner, Vector3::new(5.0, 25.0, 2.0));
        assert_eq!(frame.ole.lower_right_corner, Vector3::new(29.0, 7.0, 2.0));
        match document::entities::extract_presentation(&frame.ole.encoded_payload()) {
            Some(document::entities::OlePresentation::Raster(bytes)) => {
                assert!(bytes == png(&picture()));
            }
            other => panic!("the picture of the file, got {other:?}"),
        }
    }

    #[test]
    fn the_measured_size_is_close_to_the_stored_one() {
        let image = |u, v| {
            let mut image = attached(u, v);
            image.size = Vector2::new(400.0, 300.0);
            image
        };
        let colours = DynamicImage::ImageRgba8(RgbaImage::from_fn(400, 300, |x, y| {
            Rgba([(x % 256) as u8, (y % 256) as u8, (x * y % 256) as u8, 255])
        }));
        let grey = DynamicImage::ImageLuma8(colours.to_luma8());
        for (picture, u, v, side) in [
            (&colours, [0.5, 0.0], [0.0, 0.5], None),
            (&colours, [0.433, 0.25], [-0.25, 0.433], None),
            (&colours, [0.5, 0.0], [0.0, 0.5], Some(200)),
            (&grey, [0.5, 0.0], [0.0, 0.5], None),
            (&grey, [0.0, 0.5], [-0.5, 0.0], None),
        ] {
            let mut bytes = std::io::Cursor::new(Vec::new());
            picture.write_to(&mut bytes, ImageFormat::Png).unwrap();
            let bytes = bytes.into_inner();
            let attached = image(u, v);
            let measured = measure(&attached, &bytes, side).unwrap();
            let stored = store_image(&attached, "a.png".into(), bytes, side).unwrap();
            let (ole, _) = embedded_ole(&stored.image, stored.upper_left, stored.lower_right);
            let made = ole.encoded_payload().len() as u64;
            assert!(
                measured.abs_diff(made) * 4 < made,
                "{measured} measured, {made} made"
            );
        }
    }
}
