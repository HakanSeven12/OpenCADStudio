// The raster images of a PDF page: how they are packed, shared between pages
// and placed.

use super::*;
use std::sync::Arc;

/// JPEG quality for photographs at a plot quality.
pub(super) fn photo_jpeg_quality(quality: PlotQuality) -> u8 {
    match quality {
        PlotQuality::Low => 75,
        PlotQuality::Normal => 85,
        PlotQuality::High => 92,
    }
}

/// Re-encode the photographic RGB images of `lo` as JPEG at `quality`, when
/// that is smaller than their Flate stream: those that [`photo::photo_jpeg`]
/// left to the whole stream, and those with a soft mask. Such an image keeps
/// it: the mask is its own stream and stays lossless.
pub(super) fn photos_as_jpeg(lo: &mut lopdf::Document, quality: u8) {
    for object in lo.objects.values_mut() {
        let Ok(stream) = object.as_stream_mut() else {
            continue;
        };
        let dict = &stream.dict;
        let name_is = |key: &[u8], value: &[u8]| {
            dict.get(key)
                .and_then(lopdf::Object::as_name)
                .is_ok_and(|name| name == value)
        };
        let number = |key: &[u8]| dict.get(key).and_then(lopdf::Object::as_i64).ok();
        if !name_is(b"Subtype", b"Image")
            || !name_is(b"ColorSpace", b"DeviceRGB")
            || !name_is(b"Filter", b"FlateDecode")
            || number(b"BitsPerComponent") != Some(8)
        {
            continue;
        }
        let size = |key: &[u8]| number(key).and_then(|v| u32::try_from(v).ok());
        let (Some(width), Some(height)) = (size(b"Width"), size(b"Height")) else {
            continue;
        };
        let Ok(rgb) = stream.decompressed_content() else {
            continue;
        };
        if rgb.len() != width as usize * height as usize * 3 || !photo::looks_photographic(&rgb) {
            continue;
        }
        let Some(jpeg) = photo::encode(&rgb, width, height, quality) else {
            continue;
        };
        if jpeg.len() >= stream.content.len() {
            continue;
        }
        stream
            .dict
            .set("Filter", lopdf::Object::Name(b"DCTDecode".to_vec()));
        stream.dict.remove(b"DecodeParms");
        stream.set_content(jpeg);
    }
}

/// The image of a JPEG file as a PDF image that holds the file's own data.
fn jpeg_xobject(
    file: &crate::output::jpeg_source::JpegSource,
    width: u32,
    height: u32,
) -> printpdf::XObject {
    use printpdf::DictItem;
    let name = |name: &str| DictItem::Name(name.as_bytes().to_vec());
    let color_space = if file.gray { "DeviceGray" } else { "DeviceRGB" };
    printpdf::XObject::External(printpdf::ExternalXObject {
        stream: printpdf::ExternalStream {
            dict: [
                ("Type", name("XObject")),
                ("Subtype", name("Image")),
                ("Width", DictItem::Int(i64::from(width))),
                ("Height", DictItem::Int(i64::from(height))),
                ("ColorSpace", name(color_space)),
                ("BitsPerComponent", DictItem::Int(8)),
                ("Filter", name("DCTDecode")),
            ]
            .map(|(key, value)| (key.to_owned(), value))
            .into(),
            content: file.bytes.clone(),
            compress: false,
        },
        width: Some(printpdf::Px(width as usize)),
        height: Some(printpdf::Px(height as usize)),
        dpi: None,
    })
}

/// RGBA pixels as opaque RGB, blended `fade` percent toward paper white.
fn opaque_rgb(rgba: &[u8], fade: u8) -> Vec<u8> {
    let fade = u16::from(fade.min(100));
    let mut out = Vec::with_capacity(rgba.len() / 4 * 3);
    for pixel in rgba.as_chunks::<4>().0 {
        for &channel in &pixel[..3] {
            out.push(if fade == 0 {
                channel
            } else {
                ((u16::from(channel) * (100 - fade) + 255 * fade + 50) / 100) as u8
            });
        }
    }
    out
}

/// Pixel dimensions that keep the image at most `target_dpi` when drawn at
/// `effective_dpi`. Returns the input unchanged when already within target
/// (or when a dimension would collapse), so native quality never resamples.
fn downsample_target(width: u32, height: u32, effective_dpi: f64, target_dpi: u32) -> (u32, u32) {
    let factor = target_dpi as f64 / effective_dpi;
    if width == 0 || height == 0 || !factor.is_finite() || factor >= 1.0 {
        return (width, height);
    }
    let scaled = |dim: u32| ((dim as f64 * factor).round() as u64).clamp(1, dim as u64) as u32;
    (scaled(width), scaled(height))
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub(super) struct ImageResourceKey {
    source: usize,
    size: [u32; 2],
    paper_fade: u8,
    region: Option<[u32; 4]>,
}

/// The pictures already in the document, and the quality its photographs take.
pub(super) struct ImageResources {
    pub(super) ids: std::collections::HashMap<ImageResourceKey, printpdf::XObjectId>,
    pub(super) jpeg_quality: u8,
}

/// One tile of a region-decoded image read again for a plot: the file pixels
/// (`[x, y, w, h]`, top-left origin), the output size and the tile's quad in
/// paper millimetres.
struct RegionPrintTile {
    source_rect: [u32; 4],
    size: [u32; 2],
    corners: [[f64; 2]; 4],
}

/// Longest side of one region print tile, in output pixels.
const REGION_PRINT_TILE: u32 = 1024;
/// Most output pixels of the box of one region-decoded placement on one sheet; past it
/// the plot takes a lower resolution for that image.
const REGION_PRINT_MAX_PIXELS: f64 = 256.0 * 1024.0 * 1024.0;

/// Whether the axis-aligned box `[l, b, r, t]` and the triangle `tri` overlap
/// (separating axes: the box's two and the triangle's three edge normals).
fn box_meets_triangle([l, b, r, t]: [f64; 4], tri: [[f64; 2]; 3]) -> bool {
    let corners = [[l, b], [r, b], [r, t], [l, t]];
    let separated = |axis: [f64; 2]| {
        let project = |p: &[f64; 2]| p[0] * axis[0] + p[1] * axis[1];
        let (bmin, bmax) = corners
            .iter()
            .map(project)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
                (lo.min(x), hi.max(x))
            });
        let (tmin, tmax) = tri
            .iter()
            .map(project)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
                (lo.min(x), hi.max(x))
            });
        bmax < tmin || tmax < bmin
    };
    if separated([1.0, 0.0]) || separated([0.0, 1.0]) {
        return false;
    }
    (0..3).all(|i| {
        let (p, q) = (tri[i], tri[(i + 1) % 3]);
        !separated([q[1] - p[1], p[0] - q[0]])
    })
}

/// Whether the box `[l, b, r, t]` and the closed ring `ring` (any simple
/// polygon, convex or not) share a point.
fn box_meets_ring([l, b, r, t]: [f64; 4], ring: &[[f64; 2]]) -> bool {
    let inside_box = |p: &[f64; 2]| p[0] >= l && p[0] <= r && p[1] >= b && p[1] <= t;
    if ring.iter().any(inside_box) {
        return true;
    }
    // A box corner inside the ring (even-odd rule): the box lies in it.
    let (cx, cy) = (l, b);
    let mut inside = false;
    for i in 0..ring.len() {
        let (p, q) = (ring[i], ring[(i + 1) % ring.len()]);
        if (p[1] > cy) != (q[1] > cy) && cx < (q[0] - p[0]) * (cy - p[1]) / (q[1] - p[1]) + p[0] {
            inside = !inside;
        }
    }
    if inside {
        return true;
    }
    // An edge of the ring crossing the box (Liang–Barsky).
    (0..ring.len()).any(|i| {
        let (p, q) = (ring[i], ring[(i + 1) % ring.len()]);
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
        for (den, num) in [(-dx, p[0] - l), (dx, r - p[0]), (-dy, p[1] - b), (dy, t - p[1])] {
            if den == 0.0 {
                if num < 0.0 {
                    return false;
                }
            } else {
                let k = num / den;
                if den < 0.0 {
                    t0 = t0.max(k);
                } else {
                    t1 = t1.min(k);
                }
            }
        }
        t0 <= t1
    })
}

/// The tiles a region-decoded placement is read in for a plot at `target_dpi`: the part
/// of the image inside its clip, the plot's clips and the plot window, at the
/// plot resolution up to the file's own pixels, cut in tiles of at most
/// [`REGION_PRINT_TILE`] pixels; tiles wholly outside the image's clip, a plot
/// clip or the plot window are left out, so a clip along a diagonal route
/// reads only the strip. `None` when
/// the image has no region decoder or the plot needs no more pixels than it already has.
fn region_print_tiles(
    plot: &PlotImage,
    paper_scale: f64,
    target_dpi: u32,
    plot_window: Option<[[f64; 2]; 4]>,
) -> Option<Vec<RegionPrintTile>> {
    plot.region_adjustments?;
    let image = &plot.image;
    let (file_width, file_height) =
        ocs_model::media::region_decoder::region_decoder(&image.file_path)
            .map(|(_, info)| (info.width, info.height))?;
    let corner =
        |i: usize| {
            glam::DVec2::from_array([0, 1].map(|axis| {
                f64::from(image.corners[i][axis]) + f64::from(image.corners_low[i][axis])
            }))
        };
    let origin = corner(0);
    let (u, v) = (corner(1) - origin, corner(3) - origin);
    let det = u.perp_dot(v);
    let max_span = u.length().max(v.length());
    if !det.is_finite() || det == 0.0 || (corner(2) - origin - u - v).length() > max_span * 1e-5 {
        return None;
    }
    let uv = |point: [f64; 2]| {
        let p = glam::DVec2::from_array(point) - origin;
        [p.perp_dot(v) / det, u.perp_dot(p) / det]
    };
    let bounds = |points: &mut dyn Iterator<Item = [f64; 2]>| {
        points.fold([1.0_f64, 1.0, 0.0, 0.0], |[x0, y0, x1, y1], [x, y]| {
            [x0.min(x), y0.min(y), x1.max(x), y1.max(y)]
        })
    };
    let [mut x0, mut y0, mut x1, mut y1] = bounds(
        &mut image
            .verts
            .iter()
            .map(|v| [f64::from(v.uv[0]), 1.0 - f64::from(v.uv[1])]),
    );
    for clip in plot
        .clips
        .iter()
        .map(Vec::as_slice)
        .chain(plot_window.as_ref().map(|p| &p[..]))
    {
        let [l, b, r, t] = bounds(&mut clip.iter().copied().map(uv));
        (x0, y0, x1, y1) = (x0.max(l), y0.max(b), x1.min(r), y1.min(t));
    }
    (x0, y0, x1, y1) = (x0.max(0.0), y0.max(0.0), x1.min(1.0), y1.min(1.0));
    if !(x1 > x0 && y1 > y0) {
        return None;
    }
    let (fw, fh) = (f64::from(file_width), f64::from(file_height));
    let axis = |lo: f64, hi: f64, size: f64| {
        // Include a source pixel on either side for filtering at a clip edge.
        (
            (lo.mul_add(size, -1.0).floor().max(0.0)) as u32,
            (hi.mul_add(size, 1.0).ceil().min(size)) as u32,
        )
    };
    let (left, right) = axis(x0, x1, fw);
    let (top, bottom) = axis(1.0 - y1, 1.0 - y0, fh);
    let (width, height) = (right - left, bottom - top);
    let (fraction_x, fraction_y) = (f64::from(width) / fw, f64::from(height) / fh);
    let pixels_per_mm = f64::from(target_dpi) * paper_scale / 25.4;
    let out_width = (u.length() * fraction_x * pixels_per_mm)
        .ceil()
        .clamp(1.0, f64::from(width));
    let out_height = (v.length() * fraction_y * pixels_per_mm)
        .ceil()
        .clamp(1.0, f64::from(height));
    // A guard for a huge sheet at a high DPI, not a quality cap: tiles keep
    // each decode small, and tiles outside the clip are not read.
    let reduction = (REGION_PRINT_MAX_PIXELS / (out_width * out_height))
        .sqrt()
        .min(1.0);
    let (out_w, out_h) = (
        (out_width * reduction).floor().max(1.0) as u32,
        (out_height * reduction).floor().max(1.0) as u32,
    );
    if f64::from(out_w) <= f64::from(image.width) * fraction_x * 1.05
        && f64::from(out_h) <= f64::from(image.height) * fraction_y * 1.05
    {
        return None;
    }
    // The image's own clip, in picture UV (y up), to leave out empty tiles.
    let triangles: Vec<[[f64; 2]; 3]> = image
        .verts
        .as_chunks::<3>()
        .0
        .iter()
        .map(|tri| {
            std::array::from_fn(|i| [f64::from(tri[i].uv[0]), 1.0 - f64::from(tri[i].uv[1])])
        })
        .collect();
    // The plot's clips and window in the same UV: a tile only inside their
    // boxes but outside them (a diagonal strip in a sheet's viewport) is not
    // read.
    let rings: Vec<Vec<[f64; 2]>> = plot
        .clips
        .iter()
        .map(Vec::as_slice)
        .chain(plot_window.as_ref().map(|p| &p[..]))
        .map(|ring| ring.iter().copied().map(uv).collect())
        .collect();
    // File pixels per output pixel along each axis.
    let (step_x, step_y) = (
        f64::from(width) / f64::from(out_w),
        f64::from(height) / f64::from(out_h),
    );
    let edges = |out: u32, step: f64, start: u32, len: u32| -> Vec<(u32, u32, u32)> {
        // (first file pixel, file pixels, output pixels) of each tile; one
        // file pixel of overlap with the next tile hides seams between draws.
        (0..out.div_ceil(REGION_PRINT_TILE))
            .map(|i| {
                let o0 = i * REGION_PRINT_TILE;
                let o1 = (o0 + REGION_PRINT_TILE).min(out);
                let s0 = (f64::from(o0) * step).floor() as u32;
                let s1 = ((f64::from(o1) * step).ceil() as u32 + u32::from(o1 < out)).min(len);
                let n = (f64::from(s1 - s0) / step).round().max(1.0) as u32;
                (start + s0, s1 - s0, n)
            })
            .collect()
    };
    let columns = edges(out_w, step_x, left, width);
    let rows = edges(out_h, step_y, top, height);
    let mut tiles = Vec::new();
    for &(y, h, oh) in &rows {
        for &(x, w, ow) in &columns {
            let (l, r) = (f64::from(x) / fw, f64::from(x + w) / fw);
            let (b, t) = (1.0 - f64::from(y + h) / fh, 1.0 - f64::from(y) / fh);
            if !triangles
                .iter()
                .any(|tri| box_meets_triangle([l, b, r, t], *tri))
                || !rings.iter().all(|ring| box_meets_ring([l, b, r, t], ring))
            {
                continue;
            }
            tiles.push(RegionPrintTile {
                source_rect: [x, y, w, h],
                size: [ow, oh],
                corners: [[l, b], [r, b], [r, t], [l, t]]
                    .map(|[x, y]| (origin + u * x + v * y).to_array()),
            });
        }
    }
    Some(tiles)
}

fn tile_bitmap(
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    data_format: printpdf::RawImageFormat,
) -> printpdf::XObject {
    printpdf::XObject::Image(printpdf::RawImage {
        pixels: printpdf::RawImageData::U8(pixels),
        width: width as usize,
        height: height as usize,
        data_format,
        tag: Vec::new(),
    })
}

fn region_tile(
    width: u32,
    height: u32,
    mut rgba: Vec<u8>,
    use_alpha: bool,
    fade: u8,
    jpeg_quality: u8,
) -> printpdf::XObject {
    if use_alpha && rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 255) {
        fade_pixels(&mut rgba, fade);
        return tile_bitmap(width, height, rgba, printpdf::RawImageFormat::RGBA8);
    }
    let rgb = opaque_rgb(&rgba, fade);
    match photo::photo_jpeg(&rgb, width, height, jpeg_quality) {
        Some(jpeg) => jpeg_xobject(&jpeg, width, height),
        None => tile_bitmap(width, height, rgb, printpdf::RawImageFormat::RGB8),
    }
}

fn fade_pixels(rgba: &mut [u8], fade: u8) {
    if fade == 0 {
        return;
    }
    let fade = u16::from(fade.min(100));
    for pixel in rgba.as_chunks_mut::<4>().0 {
        for channel in &mut pixel[..3] {
            *channel = ((u16::from(*channel) * (100 - fade) + 255 * fade + 50) / 100) as u8;
        }
    }
}

/// A raster image and where it goes on the page.
struct PlacedImage<'a> {
    plot: &'a PlotImage,
    ox: f64,
    oy: f64,
    options: PdfPlotOptions,
    /// Its corners in page points.
    corners: [[f32; 2]; 4],
    /// With plot transparency on the image opacity supplies the fade.
    /// Otherwise only the fade toward paper white is blended in the pixels.
    paper_fade: u8,
}

impl<'a> PlacedImage<'a> {
    fn new(plot: &'a PlotImage, ox: f64, oy: f64, options: PdfPlotOptions) -> Self {
        let mut placed = Self {
            plot,
            ox,
            oy,
            options,
            corners: [[0.0; 2]; 4],
            paper_fade: if options.transparency {
                0
            } else {
                plot.raster_fade.min(100)
            },
        };
        let image = &plot.image;
        placed.corners =
            std::array::from_fn(|i| placed.to_page(image.corners[i], image.corners_low[i]));
        placed
    }

    fn to_page(&self, high: [f32; 3], low: [f32; 3]) -> [f32; 2] {
        [
            ((high[0] as f64 + low[0] as f64 + self.ox) * MM_TO_PT as f64) as f32,
            ((high[1] as f64 + low[1] as f64 + self.oy) * MM_TO_PT as f64) as f32,
        ]
    }

    /// Clip to the boundaries of the blocks and the viewport the picture is in.
    fn clip_rings(&self, ops: &mut Vec<Op>) {
        for clip in &self.plot.clips {
            let ring = clip
                .iter()
                .map(|p| {
                    [
                        ((p[0] + self.ox) * MM_TO_PT as f64) as f32,
                        ((p[1] + self.oy) * MM_TO_PT as f64) as f32,
                    ]
                })
                .collect();
            clip_path(ops, vec![ring]);
        }
    }

    /// The part of the picture its own clip shows.
    fn visible_triangles(&self) -> Vec<Vec<[f32; 2]>> {
        self.plot
            .image
            .verts
            .as_chunks::<3>()
            .0
            .iter()
            .map(|tri| {
                tri.iter()
                    .map(|vertex| self.to_page(vertex.pos, vertex.pos_low))
                    .collect()
            })
            .collect()
    }

    /// The low bit of the source (free: the pixel buffer is aligned) keeps the
    /// opaque copy of a picture apart from its transparent one. Keyed on the
    /// final (post-resample) size: the same pixels placed at different
    /// effective DPIs or paper fades embed separate images.
    fn key(&self, size: [u32; 2], region: Option<[u32; 4]>) -> ImageResourceKey {
        let image = &self.plot.image;
        ImageResourceKey {
            source: Arc::as_ptr(&image.pixels) as usize | usize::from(!image.use_alpha),
            size,
            paper_fade: self.paper_fade,
            region,
        }
    }

    /// Save the state, and set the image's opacity in it.
    fn open_state(&self, ops: &mut Vec<Op>, doc: &mut PdfDocument) {
        ops.push(Op::SaveGraphicsState);
        if self.options.transparency && self.plot.image.opacity < 1.0 {
            // printpdf 0.9.1 swaps the serialized CA/ca keys. Set both inside
            // this image's saved state so the nonstroking alpha is correct.
            let alpha = self.plot.image.opacity.clamp(0.0, 1.0);
            let gs = doc.add_graphics_state(
                ExtendedGraphicsState::default()
                    .with_current_fill_alpha(alpha)
                    .with_current_stroke_alpha(alpha),
            );
            ops.push(Op::LoadGraphicsState { gs });
        }
    }

    /// An image with a region decoder is read again from its file at the plot
    /// resolution, in tiles. Empty when it has none or a tile cannot be read:
    /// the image as shown is the fallback.
    fn region_tiles(
        &self,
        doc: &mut PdfDocument,
        resources: &mut ImageResources,
        scale: f32,
        target_dpi: Option<u32>,
        plot_window: Option<[[f64; 2]; 4]>,
    ) -> Vec<(printpdf::XObjectId, [[f32; 2]; 4])> {
        let Some(adjust) = self.plot.region_adjustments else {
            return Vec::new();
        };
        let dpi = target_dpi.unwrap_or(if self.options.quality == PlotQuality::High {
            600
        } else {
            300
        });
        let Some(tiles) = region_print_tiles(self.plot, f64::from(scale), dpi, plot_window) else {
            return Vec::new();
        };
        let mut placed = Vec::new();
        for tile in &tiles {
            let key = self.key(tile.size, Some(tile.source_rect));
            let id = match resources.ids.get(&key) {
                Some(id) => id.clone(),
                None => {
                    let Some(decoded) = ocs_model::media::region_decoder::decode_region(
                        &self.plot.image.file_path,
                        tile.source_rect,
                        (tile.size[0], tile.size[1]),
                    ) else {
                        return Vec::new();
                    };
                    let id = printpdf::XObjectId::new();
                    let (width, height) = (decoded.width, decoded.height);
                    let mut rgba = Arc::unwrap_or_clone(decoded.pixels);
                    adjust.apply(&mut rgba);
                    let xobject = region_tile(
                        width,
                        height,
                        rgba,
                        self.plot.image.use_alpha,
                        self.paper_fade,
                        resources.jpeg_quality,
                    );
                    doc.resources.xobjects.map.insert(id.clone(), xobject);
                    resources.ids.insert(key, id.clone());
                    id
                }
            };
            let corners = tile.corners.map(|[x, y]| {
                [
                    ((x + self.ox) * f64::from(MM_TO_PT)) as f32,
                    ((y + self.oy) * f64::from(MM_TO_PT)) as f32,
                ]
            });
            placed.push((id, corners));
        }
        placed
    }

    /// The image's own clip, then every tile mapped onto its quad.
    fn emit_tiles(
        &self,
        ops: &mut Vec<Op>,
        doc: &mut PdfDocument,
        tiles: Vec<(printpdf::XObjectId, [[f32; 2]; 4])>,
    ) {
        self.open_state(ops, doc);
        self.clip_rings(ops);
        clip_path(ops, self.visible_triangles());
        for (id, c) in tiles {
            let (u, v) = (
                [c[1][0] - c[0][0], c[1][1] - c[0][1]],
                [c[3][0] - c[0][0], c[3][1] - c[0][1]],
            );
            ops.push(Op::SaveGraphicsState);
            ops.push(Op::SetTransformationMatrix {
                matrix: printpdf::CurTransMat::Raw([u[0], u[1], v[0], v[1], c[0][0], c[0][1]]),
            });
            let (w, h) = match doc.resources.xobjects.map.get(&id) {
                Some(printpdf::XObject::Image(raw)) => (raw.width as f32, raw.height as f32),
                Some(printpdf::XObject::External(printpdf::ExternalXObject {
                    width: Some(width),
                    height: Some(height),
                    ..
                })) => (width.0 as f32, height.0 as f32),
                _ => (1.0, 1.0),
            };
            ops.push(Op::UseXobject {
                id,
                transform: printpdf::XObjectTransform {
                    dpi: Some(72.0),
                    scale_x: Some(1.0 / w),
                    scale_y: Some(1.0 / h),
                    ..Default::default()
                },
            });
            ops.push(Op::RestoreGraphicsState);
        }
        ops.push(Op::RestoreGraphicsState);
    }

    /// The page of a PDF underlay as the form `name` of its size, along the
    /// image's axes.
    fn emit_page_form(
        &self,
        ops: &mut Vec<Op>,
        doc: &mut PdfDocument,
        (name, [page_w, page_h]): crate::output::pdf_underlay::PlacedForm,
        white_clear: bool,
        opacity: f32,
        [u, v]: [[f32; 2]; 2],
    ) {
        ops.push(Op::SaveGraphicsState);
        let mut state = ExtendedGraphicsState::default();
        let mut blended = false;
        if opacity < 1.0 {
            state = state
                .with_current_fill_alpha(opacity)
                .with_current_stroke_alpha(opacity);
            blended = true;
        }
        if white_clear {
            // White times what lies under it leaves that as it was.
            state = state.with_blend_mode(BlendMode::multiply());
            blended = true;
        }
        if blended {
            let gs = doc.add_graphics_state(state);
            ops.push(Op::LoadGraphicsState { gs });
        }
        self.clip_rings(ops);
        clip_path(ops, self.visible_triangles());
        ops.push(Op::SetTransformationMatrix {
            matrix: printpdf::CurTransMat::Raw([
                u[0] / page_w,
                u[1] / page_w,
                v[0] / page_h,
                v[1] / page_h,
                self.corners[0][0],
                self.corners[0][1],
            ]),
        });
        ops.push(Op::Unknown {
            key: "Do".into(),
            value: vec![printpdf::DictItem::Name(name.into_bytes())],
        });
        ops.push(Op::RestoreGraphicsState);
    }

    /// The size the picture goes in with. Quality caps the raster resolution
    /// (`None` = native pixels). Effective DPI is pixels per inch on paper:
    /// the page-space corner edges are points, / MM_TO_PT and × the page CTM
    /// `scale` give on-paper mm.
    fn plotted_size(&self, target_dpi: Option<u32>, scale: f32) -> [u32; 2] {
        let (width, height) = (self.plot.image.width, self.plot.image.height);
        let Some(target) = target_dpi else {
            return [width, height];
        };
        let dist =
            |a: [f32; 2], b: [f32; 2]| ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let width_edge = dist(self.corners[0], self.corners[1]);
        let height_edge = dist(self.corners[0], self.corners[3]);
        // A degenerate (zero-area) placement keeps the native pixels.
        if width_edge > 0.0 && height_edge > 0.0 {
            let dpi_x = width as f64 * 25.4 / (width_edge / MM_TO_PT * scale) as f64;
            let dpi_y = height as f64 * 25.4 / (height_edge / MM_TO_PT * scale) as f64;
            // One shared factor from the denser axis preserves the pixel aspect ratio.
            let (w, h) = downsample_target(width, height, dpi_x.max(dpi_y), target);
            // Skip token reductions (< 5%): a resampling pass costs more than it saves.
            if (w != width || h != height) && (w as f64) / (width as f64) < 0.95 {
                return [w, h];
            }
        }
        [width, height]
    }

    /// The picture in the document at `[width, height]` pixels, put there
    /// when it is not yet.
    fn embed(
        &self,
        doc: &mut PdfDocument,
        resources: &mut ImageResources,
        [width, height]: [u32; 2],
    ) -> printpdf::XObjectId {
        let image = &self.plot.image;
        let jpeg_quality = resources.jpeg_quality;
        resources
            .ids
            .entry(self.key([width, height], None))
            .or_insert_with(|| {
                let id = printpdf::XObjectId::new();
                let native = (width, height) == (image.width, image.height);
                // A JPEG file shown as it is goes in as it is.
                let as_filed = self.options.quality != PlotQuality::Low && self.paper_fade == 0 && native;
                let look = photo::Look {
                    size: [width, height],
                    use_alpha: image.use_alpha,
                    paper_fade: self.paper_fade,
                    as_filed,
                    jpeg_quality,
                };
                let mut lossless = Vec::new();
                let file = photo::kept(&image.pixels, look, || {
                    if as_filed {
                        let path = &image.file_path;
                        let file = crate::output::jpeg_source::jpeg_source(path, &image.pixels, width, height);
                        if file.is_some() {
                            return file;
                        }
                    }
                    let mut rgba = if native {
                        image.pixels.as_ref().clone()
                    } else {
                        photo::reduced(&image.pixels, [image.width, image.height], [width, height])
                    };
                    fade_pixels(&mut rgba, self.paper_fade);
                    if !image.use_alpha {
                        rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel[3] = 255);
                    }
                    let opaque = rgba.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255);
                    let photo = opaque
                        .then(|| opaque_rgb(&rgba, 0))
                        .and_then(|rgb| photo::photo_jpeg(&rgb, width, height, jpeg_quality));
                    lossless = rgba;
                    photo
                });
                let xobject = match file {
                    Some(file) => jpeg_xobject(&file, width, height),
                    None => printpdf::XObject::Image(printpdf::RawImage {
                        pixels: printpdf::RawImageData::U8(lossless),
                        width: width as usize,
                        height: height as usize,
                        data_format: printpdf::RawImageFormat::RGBA8,
                        tag: Vec::new(),
                    }),
                };
                // add_image clones its argument; the public map accepts owned pixels.
                doc.resources.xobjects.map.insert(id.clone(), xobject);
                id
            })
            .clone()
    }
}

pub(super) fn emit_image(
    doc: &mut PdfDocument,
    resources: &mut ImageResources,
    underlays: &mut UnderlayForms,
    ops: &mut Vec<Op>,
    plot: &PlotImage,
    sheet: Sheet,
    plot_window: Option<[[f64; 2]; 4]>,
) -> Result<(), String> {
    let Sheet {
        ox,
        oy,
        scale,
        options,
        ..
    } = sheet;
    let image = &plot.image;
    let expected_byte_count = (image.width as usize)
        .checked_mul(image.height as usize)
        .and_then(|n| n.checked_mul(4));
    if image.width == 0 || image.height == 0 || expected_byte_count != Some(image.pixels.len()) {
        return Err("Cannot plot bitmap: dimensions do not match its RGBA pixels.".into());
    }
    if image.verts.len() < 3 || !image.verts.len().is_multiple_of(3) {
        return Err("Cannot plot bitmap: incomplete triangle geometry.".into());
    }
    if options.transparency && image.opacity <= 0.0 {
        return Ok(());
    }
    let placed = PlacedImage::new(plot, ox, oy, options);
    let corners = placed.corners;
    if !corners.iter().flatten().all(|v| v.is_finite())
        || !image.verts.iter().all(|v| {
            placed.to_page(v.pos, v.pos_low)
                .iter()
                .chain(&v.uv)
                .all(|c| c.is_finite())
        })
        || !plot
            .clips
            .iter()
            .all(|ring| ring.len() >= 3 && ring.iter().flatten().all(|v| v.is_finite()))
        || !image.opacity.is_finite()
    {
        return Err("Cannot plot bitmap: invalid coordinates, clip boundary, or opacity.".into());
    }
    let target_dpi = options.raster_dpi.or(options.quality.target_dpi());
    let tiles = placed.region_tiles(doc, resources, scale, target_dpi, plot_window);
    if !tiles.is_empty() {
        placed.emit_tiles(ops, doc, tiles);
        return Ok(());
    }
    let u = [corners[1][0] - corners[0][0], corners[1][1] - corners[0][1]];
    let v = [corners[3][0] - corners[0][0], corners[3][1] - corners[0][1]];
    let tolerance = 1e-5
        * u[0]
            .abs()
            .max(u[1].abs())
            .max(v[0].abs())
            .max(v[1].abs())
            .max(1.0);
    let affine = (0..2)
        .all(|axis| (corners[2][axis] - corners[0][axis] - u[axis] - v[axis]).abs() <= tolerance)
        && image.verts.iter().all(|vertex| {
            let point = placed.to_page(vertex.pos, vertex.pos_low);
            (0..2).all(|axis| {
                let mapped =
                    corners[0][axis] + u[axis] * vertex.uv[0] + v[axis] * (1.0 - vertex.uv[1]);
                (point[axis] - mapped).abs() <= tolerance
            })
        });
    // A PDF underlay's page goes in as it is in its file.
    let page_opacity = plot.plotted_opacity(options.transparency);
    let page_form = plot.underlay_page.as_ref().filter(|_| affine).and_then(|page| {
        let blended = page.white_clear || page_opacity < 1.0;
        underlays.add(&page.source, page.page, blended, options.pdf_layers)
    });
    if let (Some(form), Some(page)) = (page_form, &plot.underlay_page) {
        placed.emit_page_form(ops, doc, form, page.white_clear, page_opacity, [u, v]);
        return Ok(());
    }
    let [width, height] = placed.plotted_size(target_dpi, scale);
    let id = placed.embed(doc, resources, [width, height]);
    placed.open_state(ops, doc);
    placed.clip_rings(ops);
    let draw = |ops: &mut Vec<Op>, matrix: [f32; 6]| {
        ops.push(Op::SetTransformationMatrix {
            matrix: printpdf::CurTransMat::Raw(matrix),
        });
        ops.push(Op::UseXobject {
            id: id.clone(),
            // Cancel printpdf's pixel-size transform: matrix maps the PDF
            // image's unit square directly onto the CAD quad in page points.
            transform: printpdf::XObjectTransform {
                dpi: Some(72.0),
                // The embedded dims differ from the source after downsampling.
                scale_x: Some(1.0 / width as f32),
                scale_y: Some(1.0 / height as f32),
                ..Default::default()
            },
        });
    };
    if affine {
        // A single draw preserves intrinsic IMAGE clipping without overlapping image draws.
        clip_path(ops, placed.visible_triangles());
        draw(ops, [u[0], u[1], v[0], v[1], corners[0][0], corners[0][1]]);
    } else {
        // PDF transforms are affine; perspective sampling is approximate.
        for triangle in image.verts.as_chunks::<3>().0 {
            let page = std::array::from_fn(|i| placed.to_page(triangle[i].pos, triangle[i].pos_low));
            let uv = std::array::from_fn(|i| [triangle[i].uv[0], 1.0 - triangle[i].uv[1]]);
            let matrix = image_triangle_matrix(page, uv)
                .filter(|matrix| matrix.iter().all(|v| v.is_finite()))
                .ok_or("Cannot plot bitmap: degenerate texture mapping.")?;
            ops.push(Op::SaveGraphicsState);
            clip_path(ops, vec![page.to_vec()]);
            draw(ops, matrix);
            ops.push(Op::RestoreGraphicsState);
        }
    }
    ops.push(Op::RestoreGraphicsState);
    Ok(())
}

fn image_triangle_matrix(p: [[f32; 2]; 3], uv: [[f32; 2]; 3]) -> Option<[f32; 6]> {
    let u = [uv[1][0] - uv[0][0], uv[1][1] - uv[0][1]];
    let v = [uv[2][0] - uv[0][0], uv[2][1] - uv[0][1]];
    let determinant = u[0] * v[1] - v[0] * u[1];
    if determinant.abs() < 1e-12 {
        return None;
    }
    let axes: [[f32; 2]; 2] = std::array::from_fn(|i| {
        [
            ((p[1][i] - p[0][i]) * v[1] - (p[2][i] - p[0][i]) * u[1]) / determinant,
            (u[0] * (p[2][i] - p[0][i]) - v[0] * (p[1][i] - p[0][i])) / determinant,
        ]
    });
    Some([
        axes[0][0],
        axes[1][0],
        axes[0][1],
        axes[1][1],
        p[0][0] - axes[0][0] * uv[0][0] - axes[0][1] * uv[0][1],
        p[0][1] - axes[1][0] * uv[0][0] - axes[1][1] * uv[0][1],
    ])
}

#[cfg(test)]
mod raster_alpha_tests {
    use super::*;

    #[test]
    fn plotted_tiles_keep_source_and_white_key_alpha() {
        let adjust = ocs_model::media::image_source::RasterAdjust {
            brightness: 50,
            contrast: 50,
            white_background: true,
        };
        let mut rgba = vec![255, 255, 250, 255, 20, 35, 45, 80];
        adjust.apply(&mut rgba);
        let printpdf::XObject::Image(tile) = region_tile(2, 1, rgba.clone(), true, 25, 85) else {
            panic!("a tile with alpha must stay lossless");
        };
        assert!(matches!(tile.data_format, printpdf::RawImageFormat::RGBA8));
        let printpdf::RawImageData::U8(pixels) = tile.pixels else {
            panic!("expected RGBA bytes")
        };
        assert_eq!([pixels[3], pixels[7]], [0, 80]);
        let printpdf::XObject::Image(opaque) = region_tile(2, 1, rgba, false, 0, 85) else {
            panic!("a two-pixel tile should use the bitmap fallback");
        };
        assert!(matches!(opaque.data_format, printpdf::RawImageFormat::RGB8));
    }
}
