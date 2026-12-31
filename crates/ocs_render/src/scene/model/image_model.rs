// ImageModel — CPU-side data for a raster image quad.
//
// Holds decoded RGBA pixel data and the world-space quad geometry derived
// from the RasterImage entity's insertion point, u/v vectors, and pixel size.

use std::sync::Arc;


/// One textured triangle vertex of an image's visible region: an RTE-split
/// world position (`pos` high half / `pos_low` low half) plus its texture UV.
#[derive(Clone, Copy, Debug)]
pub struct ImageQuadVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub pos_low: [f32; 3],
}

/// Build the two-triangle quad (6 verts) for an unclipped image from its
/// corners. Texel (0,0) maps to the top-left corner.
fn quad_verts(corners: &[[f32; 3]; 4], corners_low: &[[f32; 3]; 4]) -> Vec<ImageQuadVertex> {
    let [p0, p1, p2, p3] = *corners;
    let [l0, l1, l2, l3] = *corners_low;
    vec![
        ImageQuadVertex {
            pos: p0,
            uv: [0.0, 1.0],
            pos_low: l0,
        },
        ImageQuadVertex {
            pos: p1,
            uv: [1.0, 1.0],
            pos_low: l1,
        },
        ImageQuadVertex {
            pos: p2,
            uv: [1.0, 0.0],
            pos_low: l2,
        },
        ImageQuadVertex {
            pos: p0,
            uv: [0.0, 1.0],
            pos_low: l0,
        },
        ImageQuadVertex {
            pos: p2,
            uv: [1.0, 0.0],
            pos_low: l2,
        },
        ImageQuadVertex {
            pos: p3,
            uv: [0.0, 0.0],
            pos_low: l3,
        },
    ]
}

/// Visible-region triangles in image PIXEL space (flat, groups of 3): the whole
/// image rectangle when unclipped, else the clip rectangle or the triangulated
/// clip polygon, or the image with the polygon cut out when the boundary
/// hides its inside.
fn clip_triangles_px(img: &document::entities::RasterImage) -> Vec<[f64; 2]> {
    use document::entities::ClipMode;
    let w = img.size.x;
    let h = img.size.y;
    let quad = || vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, 0.0], [w, h], [0.0, h]];
    let Some(poly) = crate::entities::raster_image::image_clip_polygon(img) else {
        return quad();
    };
    // Inside mode shows the image with the boundary cut out. Even-odd rings
    // fill a boundary that crosses itself (a traced clip doubling back on a
    // spike) the way the commercial application does; the simple-polygon
    // triangulation gives up on it, and the whole picture showed instead.
    let (points, triangles) = if img.clip_boundary.clip_mode == ClipMode::Inside {
        ocs_geom::geom2d::triangulate_rings(&[vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]], poly])
    } else {
        ocs_geom::geom2d::triangulate_rings(&[poly])
    };
    let tris: Vec<[f64; 2]> = triangles
        .into_iter()
        .flat_map(|t| t.map(|i| points[i]))
        .collect();
    if tris.is_empty() {
        quad()
    } else {
        tris
    }
}

#[derive(Clone, Debug)]
pub struct ImageModel {
    pub render_instance: Option<super::instance_model::RenderInstance>,
    /// The drawing entity this model serves, stamped by the gather that walks
    /// with real handles (a seed can run before the handle is assigned). A
    /// gathered cached list matches its entries to a reseeded raster by this,
    /// so the fresh pixels are spliced in place instead of re-walking the
    /// drawing for a rebuild.
    pub entity: Option<document::Handle>,
    /// Original file path (used for reload / display in properties).
    pub file_path: String,
    /// RGBA8 pixel data in row-major order. Arc-wrapped so cloning ImageModel
    /// is O(1) — the pixel bytes are shared, not copied.
    pub pixels: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    /// Opacity: 1.0 = opaque, 0.0 = transparent.
    pub opacity: f32,
    /// World-space quad corners (CCW), same order as image_corners() helper:
    ///   [0] origin (bottom-left)
    ///   [1] origin + U*W (bottom-right)
    ///   [2] origin + U*W + V*H (top-right)
    ///   [3] origin + V*H (top-left)
    pub corners: [[f32; 3]; 4],
    /// Low residual paired with `corners` (double-single) so the GPU keeps
    /// sub-unit precision at UTM-scale insertion points.
    pub corners_low: [[f32; 3]; 4],
    /// Normalized draw-order depth in (0,1); higher draws on top. Fed to the
    /// image pipeline as a small clip-z bias so the raster orders correctly
    /// against other entity types.
    pub draw_depth: f32,
    /// The image is ground the drawing lies on (`scene::backdrop`).
    pub backdrop: bool,
    /// Textured triangles of the image's VISIBLE region — the full quad, or
    /// (when the entity carries a clip boundary) the triangulated clip polygon
    /// — so the raster is drawn only inside its clip boundary.
    pub verts: Vec<ImageQuadVertex>,
    /// The outlines, on the ground plane, of the clipped blocks a picture on the
    /// screen is in. `verts` are the picture without them, however often it is
    /// read again; what is drawn is cut by each (`shown_triangles`). A plot has
    /// them in [`PlotImage::clips`](crate::scene::project::PlotImage).
    pub cuts: Vec<Vec<[f64; 2]>>,
    /// The boundaries of the others: of blocks that stand upright or on a slope, or that
    /// are clipped in depth.
    pub turned_cuts: Vec<crate::scene::pick::xclip::Clip>,
    /// Magnified pixels stay square (raster images); otherwise they blend
    /// (PDF pages, OLE pictures).
    pub pixelated: bool,
    /// Pixel alpha applies. A raster image whose transparency is off draws
    /// every pixel opaque in its stored colour.
    pub use_alpha: bool,
    /// Where the texture of a zoomed-in raster image holds the whole picture
    /// and the sharp region; `None` when the texture is the picture alone.
    pub atlas: Option<AtlasLayout>,
}

/// The parts of a texture [`atlas_with_region`] makes: the whole picture on
/// top, two padded edge rows, and the region below them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtlasLayout {
    /// The region in picture UV (min u, min v, max u, max v, y up).
    r: [f64; 4],
    whole: (usize, usize),
    region: (usize, usize),
}

/// The colour adjustments an underlay's content is drawn with over
/// the background: contrast, monochrome, the background adjustment and (DGN)
/// the fade.
pub fn underlay_adjust(
    u: &document::entities::Underlay,
    def: &document::entities::UnderlayDefinition,
    background: [f32; 4],
) -> super::pdf_raster::PageAdjust {
    use super::pdf_raster::PageAdjust;
    use document::entities::{UnderlayDisplayFlags, UnderlayType};
    let page = crate::entities::underlay::page_of(def);
    // Dark means an HSL lightness under one half: pure blue counts as
    // light, (0, 128, 0) as dark.
    let bg_max = background[0].max(background[1]).max(background[2]);
    let bg_min = background[0].min(background[1]).min(background[2]);
    let bg_lum = (bg_max + bg_min) / 2.0;
    let dgn = def.underlay_type == UnderlayType::Dgn;
    // A DGN model is faded into the background before its contrast is
    // applied (the reference's order), so it is drawn opaque.
    let bg_rgb = [0, 1, 2].map(|i| (background[i].clamp(0.0, 1.0) * 255.0).round() as u8);
    let fade_before_contrast = (dgn && u.fade > 0).then_some((bg_rgb, u.fade.min(100)));
    PageAdjust {
        contrast: u.contrast.min(100),
        // Measured: PDF 0.5; DWF 0.243, or 0.73 once its colours are
        // turned over for a dark background; a DGN model's from its
        // own colours, over any background.
        contrast_pivot: match def.underlay_type {
            UnderlayType::Pdf => 500,
            UnderlayType::Dwf
                if u.flags
                    .contains(UnderlayDisplayFlags::ADJUST_FOR_BACKGROUND)
                    && bg_lum < 0.5 =>
            {
                730
            }
            UnderlayType::Dwf => 243,
            UnderlayType::Dgn => super::underlay_vector::dgn_contrast_pivot(
                &def.file_path,
                page,
                &super::pdf_layers::hidden_layers(u),
                super::underlay_vector::Backdrop::of([background[0], background[1], background[2]]),
                fade_before_contrast,
            )
            .unwrap_or(404),
        },
        monochrome: u.flags.contains(UnderlayDisplayFlags::MONOCHROME),
        // A DGN model's colours follow the background through its
        // colour table, whatever this setting.
        adjust_for_background: u
            .flags
            .contains(UnderlayDisplayFlags::ADJUST_FOR_BACKGROUND)
            && !dgn,
        dark_background: bg_lum < 0.5,
        fade_before_contrast,
    }
}

impl ImageModel {
    /// An opaque RGBA8 raster (`width` × `height`, rows from the top) laid
    /// over the axis-aligned rectangle `[min_x, min_y, max_x, max_y]`, as a
    /// plot places a shaded viewport it rendered. `None` when the pixel count
    /// does not match the size.
    pub fn from_rgba_rect(pixels: Vec<u8>, width: u32, height: u32, rect: [f64; 4]) -> Option<Self> {
        let [x0, y0, x1, y1] = rect;
        Self::from_rgba_quad(pixels, width, height, [[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
    }

    /// The same over a rectangle turned any way: its corners from the lower
    /// left one of the raster, around it.
    pub fn from_rgba_quad(
        pixels: Vec<u8>,
        width: u32,
        height: u32,
        corners: [[f64; 2]; 4],
    ) -> Option<Self> {
        if width == 0 || height == 0 || pixels.len() != width as usize * height as usize * 4 {
            return None;
        }
        let split = |v: f64| {
            let high = v as f32;
            (high, (v - f64::from(high)) as f32)
        };
        let points = corners.map(|[x, y]| {
            let (xh, xl) = split(x);
            let (yh, yl) = split(y);
            ([xh, yh, 0.0], [xl, yl, 0.0])
        });
        let corners = points.map(|(high, _)| high);
        let corners_low = points.map(|(_, low)| low);
        Some(Self {
            render_instance: None,
            entity: None,
            file_path: String::new(),
            pixels: Arc::new(pixels),
            width,
            height,
            opacity: 1.0,
            corners,
            corners_low,
            draw_depth: 0.0,
            backdrop: false,
            verts: quad_verts(&corners, &corners_low),
            cuts: Vec::new(),
            turned_cuts: Vec::new(),
            pixelated: false,
            use_alpha: false,
            atlas: None,
        })
    }

    /// Build an ImageModel from a DXF RasterImage entity.
    /// Returns `None` if Show Image is off or the file cannot be opened or decoded.
    pub fn from_raster_image(img: &document::entities::RasterImage) -> Option<Self> {
        // Show Image off: only the frame is drawn, as for a missing file.
        if !img.is_visible() {
            return None;
        }
        let w = img.size.x;
        let h = img.size.y;
        // A degenerate or non-finite size/vectors (hostile entity data)
        // produce NaN placement math that aborts whole PDF exports; treat
        // it as an unresolvable reference instead.
        if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
            return None;
        }
        let vector_ok = |v: &document::Vector3| {
            let (x, y, z) = (v.x, v.y, v.z);
            x.is_finite() && y.is_finite() && z.is_finite() && (x != 0.0 || y != 0.0 || z != 0.0)
        };
        if !vector_ok(&img.u_vector) || !vector_ok(&img.v_vector) {
            return None;
        }
        // Model-space geometry is drawn in (WCS - world_offset) so large UTM-
        // scale coordinates stay within f32 precision; offset the image too.
        // Corners come from a large insertion point plus small u/v spans.
        // Split each into double-single (high, low) f32 so the GPU keeps
        // sub-unit precision at UTM scale and after a cross-drawing paste.
        let point = |px: f64, py: f64| {
            let o = &img.insertion_point;
            let (u, v) = (&img.u_vector, &img.v_vector);
            super::super::split_f64([
                o.x + u.x * px + v.x * py,
                o.y + u.y * px + v.y * py,
                o.z + u.z * px + v.z * py,
            ])
        };
        let points = [point(0.0, 0.0), point(w, 0.0), point(w, h), point(0.0, h)];
        let corners = points.map(|(high, _)| high);
        let corners_low = points.map(|(_, low)| low);
        let opacity = 1.0 - img.fade as f32 / 100.0;

        let decoded = resolve_image(&img.file_path)?;
        Some(Self {
            render_instance: None,
            entity: None,
            file_path: img.file_path.clone(),
            pixels: adjusted_image_pixels(
                &img.file_path,
                &decoded.pixels,
                img.brightness,
                img.contrast,
            ),
            width: decoded.width,
            height: decoded.height,
            opacity,
            corners,
            corners_low,
            draw_depth: 0.0,
            backdrop: false,
            verts: Vec::new(),
            cuts: Vec::new(),
            turned_cuts: Vec::new(),
            pixelated: true,
            use_alpha: img
                .flags
                .contains(document::entities::ImageDisplayFlags::TRANSPARENCY_ON),
            atlas: None,
        }
        .reclipped(img))
    }

    /// This picture of `img` cut to the clip boundary `img` has now: the
    /// visible region as textured triangles, the full quad when unclipped.
    /// The pixels stay the shared ones, so a boundary being dragged reads no
    /// file and uploads no texture. Only the clip may have changed since the
    /// picture was drawn.
    pub fn reclipped(&self, img: &document::entities::RasterImage) -> Self {
        let (w, h) = (img.size.x, img.size.y);
        let tris_uv: Vec<[f64; 2]> = clip_triangles_px(img)
            .into_iter()
            .map(|[px, py]| [px / w, py / h])
            .collect();
        let [o, c1, _, c3] =
            std::array::from_fn(|i| super::super::split_sum(self.corners[i], self.corners_low[i]));
        let (u, v) = (
            [0, 1, 2].map(|i| c1[i] - o[i]),
            [0, 1, 2].map(|i| c3[i] - o[i]),
        );
        let vertex = |[fu, fv]: [f64; 2], tex: [f32; 2]| {
            let (pos, pos_low) =
                super::super::split_f64([0, 1, 2].map(|i| o[i] + u[i] * fu + v[i] * fv));
            ImageQuadVertex {
                pos,
                uv: tex,
                pos_low,
            }
        };
        let verts = match &self.atlas {
            Some(layout) => layout.triangles(&tris_uv, &vertex),
            None => tris_uv
                .iter()
                .map(|&p| vertex(p, [p[0] as f32, (1.0 - p[1]) as f32]))
                .collect(),
        };
        Self {
            verts,
            ..self.clone()
        }
    }
}

/// Most pixels of the sharp region of a zoomed-in raster image (the view
/// with its margin, `RasterScale`); past it the region takes a coarser level.
pub(in crate::scene) const IMAGE_REGION_SIDE: u32 = 4096;
const IMAGE_REGION_PIXELS: u64 = IMAGE_REGION_SIDE as u64 * IMAGE_REGION_SIDE as u64;
/// Longest side of the whole picture kept under a sharp region: it shows
/// while a pan reaches past the region, until the next one is drawn.
const IMAGE_BACKDROP_SIDE: usize = 2048;

/// Pixels (RGBA) with their width and height.
type Texture = (Arc<Vec<u8>>, u32, u32);

/// A part of an image read again for a view: the source pixels
/// (`[x, y, w, h]`), the output size, and the part as picture UV.
type ViewRegion = ([u32; 4], (u32, u32), [f64; 4]);

/// The part of a region-decoded image to draw sharp for a view: the source pixels
/// (top-left origin, `[x, y, w, h]`), the output size, and the same part as
/// picture UV (min u, min v, max u, max v, y up). `None` when the reference
/// has no region decoder, the view does not reach the visible part of the image, or
/// `shown` (the pixels the image is drawn from now) is already as fine as
/// the view needs.
fn image_view_region(
    img: &document::entities::RasterImage,
    shown: (u32, u32),
    world_per_pixel: f64,
    view: [f64; 4],
) -> Option<ViewRegion> {
    let (ew, eh) = crate::media::region_decoder::region_decoder(&img.file_path)
        .map(|(_, info)| (info.width, info.height))?;
    let (w, h) = (img.size.x, img.size.y);
    let (ux, uy, vx, vy) = (
        img.u_vector.x,
        img.u_vector.y,
        img.v_vector.x,
        img.v_vector.y,
    );
    let det = ux * vy - uy * vx;
    if !(world_per_pixel > 0.0 && det.abs() > 0.0 && det.is_finite()) {
        return None;
    }
    // The view's corners in image pixels (y up), boxed.
    let o = &img.insertion_point;
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for (x, y) in [
        (view[0], view[1]),
        (view[2], view[1]),
        (view[2], view[3]),
        (view[0], view[3]),
    ] {
        let (dx, dy) = (x - o.x, y - o.y);
        let p = [(dx * vy - dy * vx) / det, (ux * dy - uy * dx) / det];
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    }
    // Only what is drawn: the image, inside its clip.
    let (mut clip_lo, mut clip_hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in clip_triangles_px(img) {
        clip_lo = [clip_lo[0].min(p[0]), clip_lo[1].min(p[1])];
        clip_hi = [clip_hi[0].max(p[0]), clip_hi[1].max(p[1])];
    }
    let uv = [
        lo[0].max(clip_lo[0]).max(0.0) / w,
        lo[1].max(clip_lo[1]).max(0.0) / h,
        hi[0].min(clip_hi[0]).min(w) / w,
        hi[1].min(clip_hi[1]).min(h) / h,
    ];
    if !(uv.iter().all(|v| v.is_finite()) && uv[2] > uv[0] && uv[3] > uv[1]) {
        return None;
    }
    // In the file's pixels, top-left origin, whole pixels.
    let (ewf, ehf) = (f64::from(ew), f64::from(eh));
    let x0 = (uv[0] * ewf).floor().clamp(0.0, ewf) as u32;
    let x1 = (uv[2] * ewf).ceil().clamp(0.0, ewf) as u32;
    let top = ((1.0 - uv[3]) * ehf).floor().clamp(0.0, ehf) as u32;
    let bottom = ((1.0 - uv[1]) * ehf).ceil().clamp(0.0, ehf) as u32;
    let (rw, rh) = (x1.checked_sub(x0)?, bottom.checked_sub(top)?);
    if rw == 0 || rh == 0 {
        return None;
    }
    // File pixels per screen pixel; the region takes the finest power-of-two
    // reduction still at least as fine as the screen, within the cap.
    let file_pixel = (ux.hypot(uy) * w / ewf).max(vx.hypot(vy) * h / ehf);
    let ratio = world_per_pixel / file_pixel;
    let mut level = if ratio > 1.0 {
        ratio.log2().floor() as u32
    } else {
        0
    }
    .min(31);
    let out = |level: u32| {
        (
            rw.div_ceil(1 << level).max(1),
            rh.div_ceil(1 << level).max(1),
        )
    };
    while level < 31 && {
        let (ow, oh) = out(level);
        u64::from(ow) * u64::from(oh) > IMAGE_REGION_PIXELS
    } {
        level += 1;
    }
    // Already drawn at least this fine: nothing to gain.
    let target_scale = 0.99 / f64::from(1u32 << level);
    if f64::from(shown.0) / ewf >= target_scale && f64::from(shown.1) / ehf >= target_scale {
        return None;
    }
    let r = [
        f64::from(x0) / ewf,
        1.0 - f64::from(bottom) / ehf,
        f64::from(x1) / ewf,
        1.0 - f64::from(top) / ehf,
    ];
    Some(([x0, top, rw, rh], out(level), r))
}

/// `pixels` (`width × height` RGBA) reduced by a whole step so its longer
/// side is at most `side`, nearest pixel.
fn reduced_pixels(
    pixels: &[u8],
    width: usize,
    height: usize,
    side: usize,
) -> (Vec<u8>, usize, usize) {
    let step = width.max(height).div_ceil(side.max(1)).max(1);
    let (rw, rh) = (width.div_ceil(step), height.div_ceil(step));
    let mut out = Vec::with_capacity(rw * rh * 4);
    for y in 0..rh {
        let row = &pixels[(y * step).min(height - 1) * width * 4..];
        for x in 0..rw {
            let i = (x * step).min(width - 1) * 4;
            out.extend_from_slice(&row[i..i + 4]);
        }
    }
    (out, rw, rh)
}

impl ImageModel {
    /// [`Self::from_raster_image`] for a view: an image with a region decoder that the view shows
    /// finer than the pixels it is drawn from (an orthophoto decoded whole
    /// at a reduced level) also draws the part in view, read from the file
    /// at the resolution the view needs, up to the file's own pixels. The
    /// texture then holds the whole picture reduced and that part sharp
    /// below it, as for an underlay. The flag tells whether it drew such a
    /// region. Other images, or no view, give the image as it is.
    pub fn from_raster_image_in_view(
        img: &document::entities::RasterImage,
        world_per_pixel: Option<f64>,
        view: Option<[f64; 4]>,
    ) -> Option<(Self, bool)> {
        let base = Self::from_raster_image(img)?;
        let region = match (world_per_pixel, view) {
            (Some(wpp), Some(view)) => image_view_region(img, (base.width, base.height), wpp, view),
            _ => None,
        };
        match region {
            Some(region) => match Self::sharpened(&base, img, region) {
                Some(model) => Some((model, true)),
                None => Some((base, false)),
            },
            None => Some((base, false)),
        }
    }

    /// Sample a gathered occurrence, whose quad already includes every
    /// parent INSERT and XREF transform. The definition's own origin and
    /// pixel vectors need not describe any of its visible occurrences.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::scene) fn sample_placement(
        &self,
        img: &mut document::entities::RasterImage,
        world_per_pixel: f64,
        view: [f64; 4],
    ) -> Option<Self> {
        let (w, h) = (img.size.x, img.size.y);
        if !(w.is_finite() && w > 0.0 && h.is_finite() && h > 0.0) {
            return None;
        }
        let point = |i: usize| super::super::split_sum(self.corners[i], self.corners_low[i]);
        let [x, y, z] = point(0);
        let edge = |[a, b, c]: [f64; 3], n: f64| {
            document::Vector3::new((a - x) / n, (b - y) / n, (c - z) / n)
        };
        img.insertion_point = document::Vector3::new(x, y, z);
        img.u_vector = edge(point(1), w);
        img.v_vector = edge(point(3), h);

        // A model-space zoom can leave an atlas in the shared list. Never
        // use its packed dimensions or pixels as the whole image.
        let whole = if self.atlas.is_some() {
            let raw = Self::from_raster_image(img)?;
            Some(
                Self {
                    pixels: raw.pixels,
                    width: raw.width,
                    height: raw.height,
                    atlas: None,
                    ..self.clone()
                }
                .reclipped(img),
            )
        } else {
            None
        };
        let base = whole.as_ref().unwrap_or(self);
        let region = image_view_region(img, (base.width, base.height), world_per_pixel, view);
        if let Some(mut sharp) = region.and_then(|r| Self::sharpened(base, img, r)) {
            // The GPU batches translated instances by source id. Their
            // sharp regions can now have different pixels and UVs.
            sharp.render_instance = None;
            return Some(sharp);
        }
        whole
    }

    /// `base` (the image as `from_raster_image` draws it) with the part
    /// `region` (from `image_view_region`) read again from the file: one
    /// texture with the whole picture reduced on top and the part below it,
    /// and the visible triangles cut so the two never overlap.
    fn sharpened(
        base: &Self,
        img: &document::entities::RasterImage,
        (rect, out, r): ([u32; 4], (u32, u32), [f64; 4]),
    ) -> Option<Self> {
        let sharp = crate::media::region_decoder::decode_region(&img.file_path, rect, out)?;
        let mut sharp_pixels =
            Arc::try_unwrap(sharp.pixels).unwrap_or_else(|shared| (*shared).clone());
        if img.brightness != 50 || img.contrast != 50 {
            let lut =
                crate::media::image_source::brightness_contrast_lut(img.brightness, img.contrast);
            for px in sharp_pixels.as_chunks_mut::<4>().0 {
                for c in &mut px[..3] {
                    *c = lut[*c as usize];
                }
            }
        }
        let (backdrop, bw, bh) = reduced_pixels(
            &base.pixels,
            base.width as usize,
            base.height as usize,
            IMAGE_BACKDROP_SIDE,
        );
        let layout = AtlasLayout {
            r,
            whole: (bw, bh),
            region: (sharp.width as usize, sharp.height as usize),
        };
        let (pixels, width, height) = layout.texture(&backdrop, &sharp_pixels);
        Some(
            Self {
                pixels,
                width,
                height,
                atlas: Some(layout),
                ..base.clone()
            }
            .reclipped(img),
        )
    }
}

impl ImageModel {
    /// Build an ImageModel from a PDF UNDERLAY + its definition object.
    ///
    /// The page rasterises through `pdf_raster` with no page background, so
    /// only the drawn content covers the drawing; contrast, monochrome and
    /// the background adjustment recolour that raster and fade lowers its
    /// opacity. The world quad is the page size in inches (1 drawing unit per
    /// page inch) times the entity scale, placed at the insertion with the
    /// entity rotation. A clip boundary (on, 2+ vertices, in underlay units)
    /// limits the drawn area to its inside, or to the page outside it when
    /// inverted. `None` when the underlay is off or the page can't be
    /// rendered (caller keeps the outline placeholder).
    ///
    /// A DWF sheet is drawn as vector wires; its raster is the images of the
    /// sheet, one picture over the box they lie in ([`Self::sheet_images`]),
    /// with their own pixels, and `None` for a sheet without images, as for
    /// a DGN model.
    /// `world_per_pixel` is the view's scale: the page is rasterised near
    /// the size it shows on screen (full size when `None` or when larger),
    /// so thin lines stay one crisp pixel wide when zoomed out.
    pub fn from_underlay(
        u: &document::entities::Underlay,
        def: &document::entities::UnderlayDefinition,
        background: [f32; 4],
        world_per_pixel: Option<f64>,
    ) -> Option<Self> {
        Self::underlay(u, def, background, world_per_pixel, None, false).map(|(m, _)| m)
    }

    /// [`Self::from_underlay`] for a plan view showing the world rectangle
    /// `view` (min x, min y, max x, max y): zoomed in past the whole-page
    /// raster, the part of the page inside `view` is drawn again at screen
    /// resolution (#2934). The flag tells whether it was.
    pub fn from_underlay_in_view(
        u: &document::entities::Underlay,
        def: &document::entities::UnderlayDefinition,
        background: [f32; 4],
        world_per_pixel: Option<f64>,
        view: Option<[f64; 4]>,
    ) -> Option<(Self, bool)> {
        Self::underlay(u, def, background, world_per_pixel, view, false)
    }

    /// [`Self::from_underlay`] for a plot: a PDF page at print resolution, not
    /// the screen's (#2822), where it is not too large to draw at it.
    pub fn from_underlay_for_print(
        u: &document::entities::Underlay,
        def: &document::entities::UnderlayDefinition,
        background: [f32; 4],
    ) -> Option<Self> {
        Self::underlay(u, def, background, None, None, true).map(|(m, _)| m)
    }

    fn underlay(
        u: &document::entities::Underlay,
        def: &document::entities::UnderlayDefinition,
        background: [f32; 4],
        world_per_pixel: Option<f64>,
        view: Option<[f64; 4]>,
        print: bool,
    ) -> Option<(Self, bool)> {
        use super::pdf_raster;
        use document::entities::{UnderlayDisplayFlags, UnderlayType};
        if !u.flags.contains(UnderlayDisplayFlags::ON) {
            return None;
        }
        if def.unloaded {
            return None;
        }
        if def.underlay_type == UnderlayType::Dwf {
            return Self::sheet_images(u, def, world_per_pixel, view, print);
        }
        let page = crate::entities::underlay::page_of(def);
        let rect = crate::entities::underlay::definition_rect(def)?;
        // The page's longest side on screen, pixels (the view scale is taken
        // a step coarser, so the raster is never reduced on screen and its
        // one-pixel lines stay unbroken).
        let screen_side = world_per_pixel.filter(|wpp| *wpp > 0.0).map(|wpp| {
            let w = (rect[2] - rect[0]) * u.x_scale.abs();
            let h = (rect[3] - rect[1]) * u.y_scale.abs();
            w.max(h) / wpp
        });
        let inches = (rect[2] - rect[0]).max(rect[3] - rect[1]);
        let (source, raster) = match def.underlay_type {
            UnderlayType::Pdf => {
                // Hidden PDF layers come from the underlay's layer overrides.
                let source = super::pdf_layers::underlay_source(u, &def.file_path);
                let print_raster = print
                    .then(|| pdf_raster::rasterize_page_print(&source, page))
                    .flatten();
                let raster = match screen_side {
                    _ if print_raster.is_some() => print_raster?,
                    Some(side)
                        if inches > 0.0 && side / inches < pdf_raster::DISPLAY_DPI as f64 =>
                    {
                        pdf_raster::rasterize_page_display_at(
                            &source,
                            page,
                            (side / inches).max(8.0) as f32,
                        )?
                    }
                    _ => pdf_raster::rasterize_page_display(&source, page)?,
                };
                (source, raster)
            }
            // A DGN model is drawn as vector wires
            // (`underlay_vector::display_wires`), and so is a DWF sheet, whose
            // images were taken above.
            _ => return None,
        };
        let adjust = underlay_adjust(u, def, background);
        let pixels = pdf_raster::adjusted_pixels(&source, page, &raster, adjust);
        // Zoomed in past the whole-page raster: the visible part of the page
        // again at screen resolution, as page UV and its raster.
        let region = match (view, screen_side) {
            (Some(view), Some(side)) if !print && inches > 0.0 => {
                let dpi = side / inches;
                underlay_view_uv(u, rect, view)
                    .filter(|_| dpi > f64::from(raster.dpi) * 1.2)
                    .and_then(|uv| {
                        let (pw, ph) = (rect[2] - rect[0], rect[3] - rect[1]);
                        let (w_in, h_in) = ((uv[2] - uv[0]) * pw, (uv[3] - uv[1]) * ph);
                        let dpi = dpi.min(pdf_raster::REGION_SIDE / w_in.max(h_in));
                        if dpi <= f64::from(raster.dpi) * 1.2 {
                            return None;
                        }
                        let inches = [uv[0] * pw, uv[1] * ph, uv[2] * pw, uv[3] * ph];
                        pdf_raster::rasterize_page_region(&source, page, inches, dpi as f32)
                            .map(|r| (uv, r))
                    })
            }
            _ => None,
        };

        let region = region.map(|(uv, sharp)| {
            let sharp_pixels = pdf_raster::adjusted_pixels_uncached(&sharp, adjust);
            (uv, (sharp_pixels, sharp.width, sharp.height))
        });
        Self::placed_underlay(
            u,
            def,
            rect,
            &underlay_visible_uv(u, rect),
            (pixels, raster.width, raster.height),
            region,
            1.0 - u.fade.min(100) as f32 / 100.0,
        )
    }

    /// The raster images of a DWF underlay's sheet as one picture over the
    /// box they lie in, clear between them; the sheet's lines and fills are
    /// wires (`underlay_vector::display_wires`), ranked under and over it.
    ///
    /// The images keep their own pixels: the underlay's fade, contrast,
    /// monochrome and background settings are for the sheet's lines, fills
    /// and text.
    ///
    /// The picture has each image's own pixels where that is at most
    /// `underlay_vector::RASTER_SIDE` along its longer side, and fewer
    /// otherwise; then a view zoomed in past it has its part drawn again
    /// from the images' pixels, as a PDF page's is. A plot takes the picture
    /// whole, at the images' own pixels up to
    /// `underlay_vector::PRINTED_IMAGE_PIXELS`.
    fn sheet_images(
        u: &document::entities::Underlay,
        def: &document::entities::UnderlayDefinition,
        world_per_pixel: Option<f64>,
        view: Option<[f64; 4]>,
        print: bool,
    ) -> Option<(Self, bool)> {
        use super::{pdf_raster, underlay_vector};
        let page = crate::entities::underlay::page_of(def);
        let sheet = underlay_vector::sheet(def.underlay_type, &def.file_path, page)?;
        let rect = underlay_vector::images_box(&sheet)?;
        let (wide, tall) = (rect[2] - rect[0], rect[3] - rect[1]);
        // The pixels of the finest image to the sheet unit, along x and y.
        let fine = underlay_vector::images_density(&sheet);
        if !(wide > 0.0 && tall > 0.0 && fine[0] > 0.0 && fine[1] > 0.0) {
            return None;
        }
        // What shows of the sheet, as far as it lies on the box.
        let tris_uv = if crate::entities::underlay::is_clipped(u) {
            triangles_on_box(&underlay_visible_uv(u, sheet.rect), sheet.rect, rect)
        } else {
            underlay_visible_uv(u, rect)
        };
        if tris_uv.is_empty() {
            return None;
        }

        // The share of the images' own pixels the whole picture is drawn
        // with, along each axis.
        let (full_w, full_h) = (wide * fine[0], tall * fine[1]);
        let share = if print {
            (underlay_vector::PRINTED_IMAGE_PIXELS / (full_w * full_h)).sqrt()
        } else {
            underlay_vector::RASTER_SIDE / full_w.max(full_h)
        }
        .min(1.0);
        let pixels_of = |pixels: f64| pixels.round().clamp(1.0, 65_535.0) as u32;
        let (width, height) = (pixels_of(full_w * share), pixels_of(full_h * share));
        let whole = underlay_vector::images_raster(&def.file_path, page, width, height)?;

        // Zoomed in past a reduced picture: the part in view again, as fine
        // as the screen shows it and no finer than the images are.
        let region = match (view, world_per_pixel.filter(|wpp| *wpp > 0.0)) {
            (Some(view), Some(wpp)) if !print && share < 1.0 => {
                let side = (wide * u.x_scale.abs()).max(tall * u.y_scale.abs()) / wpp;
                let screen = side / wide.max(tall);
                underlay_view_uv(u, rect, view).and_then(|uv| {
                    let part = [(uv[2] - uv[0]) * wide, (uv[3] - uv[1]) * tall];
                    let wanted = [fine[0].min(screen), fine[1].min(screen)];
                    let fits = (pdf_raster::REGION_SIDE
                        / (part[0] * wanted[0]).max(part[1] * wanted[1]))
                    .min(1.0);
                    let density = [wanted[0] * fits, wanted[1] * fits];
                    let finer = (0..2).any(|axis| density[axis] > fine[axis] * share * 1.2);
                    finer.then(|| {
                        let (width, height) = (
                            pixels_of(part[0] * density[0]),
                            pixels_of(part[1] * density[1]),
                        );
                        let region = [
                            rect[0] + uv[0] * wide,
                            rect[1] + uv[1] * tall,
                            rect[0] + uv[2] * wide,
                            rect[1] + uv[3] * tall,
                        ];
                        let sharp = underlay_vector::draw_images(&sheet, region, width, height);
                        (uv, (sharp, width, height))
                    })
                })
            }
            _ => None,
        };
        Self::placed_underlay(
            u,
            def,
            rect,
            &tris_uv,
            (whole.pixels.clone(), width, height),
            region,
            1.0,
        )
    }

    /// A raster of an underlay where the underlay lies: `whole`, its pixels
    /// and their size, over the rectangle `rect` of the underlay's units,
    /// shown inside the triangles `tris_uv` (UV of `rect`, y up) with the
    /// opacity `opacity`. `region` is a part of it drawn again finer: its
    /// UV in `rect`, its pixels and their size. The flag tells whether
    /// there is one.
    fn placed_underlay(
        u: &document::entities::Underlay,
        def: &document::entities::UnderlayDefinition,
        rect: [f64; 4],
        tris_uv: &[[f64; 2]],
        whole: Texture,
        region: Option<([f64; 4], Texture)>,
        opacity: f32,
    ) -> Option<(Self, bool)> {
        let (pixels, whole_width, whole_height) = whole;
        // The rectangle in drawing units (1 unit per PDF inch, or per
        // DWF/DGN sheet unit), entity scale applied, from its lower-left
        // corner.
        let (page_w, page_h) = (rect[2] - rect[0], rect[3] - rect[1]);
        let w_du = page_w * u.x_scale;
        let h_du = page_h * u.y_scale;
        if w_du.abs() <= 0.0 || h_du.abs() <= 0.0 {
            return None;
        }
        let (c, s) = (u.rotation.cos(), u.rotation.sin());
        let (uxv, uyv) = (c * w_du, s * w_du);
        let (vxv, vyv) = (-s * h_du, c * h_du);

        let [oxv, oyv, ozv] = crate::entities::underlay::local_to_world(u, [rect[0], rect[1]]);
        let ox = oxv as f32;
        let oy = oyv as f32;
        let oz = ozv as f32;
        let oxl = (oxv - ox as f64) as f32;
        let oyl = (oyv - oy as f64) as f32;
        let ozl = (ozv - oz as f64) as f32;
        let (ux, uy) = (uxv as f32, uyv as f32);
        let (vx, vy) = (vxv as f32, vyv as f32);
        let corners = [
            [ox, oy, oz],
            [ox + ux, oy + uy, oz],
            [ox + ux + vx, oy + uy + vy, oz],
            [ox + vx, oy + vy, oz],
        ];
        let corners_low = [[oxl, oyl, ozl]; 4];

        let vertex = |[fu, fv]: [f64; 2], tex: [f32; 2]| {
            let (fu, fv) = (fu as f32, fv as f32);
            ImageQuadVertex {
                pos: [ox + ux * fu + vx * fv, oy + uy * fu + vy * fv, oz],
                uv: tex,
                pos_low: [oxl, oyl, ozl],
            }
        };
        let (pixels, width, height, verts) = match region {
            None => {
                let verts = tris_uv
                    .iter()
                    .map(|&p| vertex(p, [p[0] as f32, 1.0 - p[1] as f32]))
                    .collect();
                (pixels, whole_width, whole_height, verts)
            }
            Some((r, (sharp_pixels, sharp_width, sharp_height))) => atlas_with_region(
                (&pixels[..], whole_width as usize, whole_height as usize),
                (
                    &sharp_pixels[..],
                    sharp_width as usize,
                    sharp_height as usize,
                ),
                r,
                tris_uv,
                &vertex,
            ),
        };
        let sharpened = width != whole_width || height != whole_height;

        Some((Self {
            render_instance: None,
            entity: None,
            file_path: def.file_path.clone(),
            pixels,
            width,
            height,
            opacity,
            corners,
            corners_low,
            draw_depth: 0.0,
            backdrop: false,
            verts,
            cuts: Vec::new(),
            turned_cuts: Vec::new(),
            pixelated: false,
            use_alpha: true,
            atlas: None,
        }, sharpened))
    }
}

/// The parts of the triangles `tris` (flat, groups of three, in the UV of
/// the rectangle `outer`) that lie on the rectangle `inner`, as triangles in
/// the UV of `inner`.
fn triangles_on_box(tris: &[[f64; 2]], outer: [f64; 4], inner: [f64; 4]) -> Vec<[f64; 2]> {
    let size = |r: [f64; 4]| [r[2] - r[0], r[3] - r[1]];
    let (outer_size, inner_size) = (size(outer), size(inner));
    let to_inner = |p: [f64; 2]| {
        [0, 1]
            .map(|axis| (outer[axis] + p[axis] * outer_size[axis] - inner[axis]) / inner_size[axis])
    };
    let mut out = Vec::new();
    for triangle in tris.as_chunks::<3>().0 {
        let mut ring: Vec<[f64; 2]> = triangle.iter().map(|&p| to_inner(p)).collect();
        // Cut by each side of the unit square in turn.
        for (axis, bound, below) in [
            (0, 0.0, false),
            (0, 1.0, true),
            (1, 0.0, false),
            (1, 1.0, true),
        ] {
            let kept = |p: &[f64; 2]| {
                if below {
                    p[axis] <= bound
                } else {
                    p[axis] >= bound
                }
            };
            let mut cut = Vec::with_capacity(ring.len() + 1);
            for (i, a) in ring.iter().enumerate() {
                let b = &ring[(i + 1) % ring.len()];
                if kept(a) {
                    cut.push(*a);
                }
                if kept(a) != kept(b) {
                    let t = (bound - a[axis]) / (b[axis] - a[axis]);
                    let mut p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                    p[axis] = bound;
                    cut.push(p);
                }
            }
            ring = cut;
            if ring.len() < 3 {
                break;
            }
        }
        // A fan over what is left, without the slivers of no area.
        for k in 1..ring.len().saturating_sub(1) {
            let (a, b, c) = (ring[0], ring[k], ring[k + 1]);
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
            if area.abs() > 1e-12 {
                out.extend([a, b, c]);
            }
        }
    }
    out
}

/// The part of an underlay's page inside the world rectangle `view`, as page
/// UV (min u, min v, max u, max v); `None` when they do not overlap.
fn underlay_view_uv(
    u: &document::entities::Underlay,
    rect: [f64; 4],
    view: [f64; 4],
) -> Option<[f64; 4]> {
    let (c, s) = (u.rotation.cos(), u.rotation.sin());
    let o = &u.insertion_point;
    if u.x_scale == 0.0 || u.y_scale == 0.0 {
        return None;
    }
    let (pw, ph) = (rect[2] - rect[0], rect[3] - rect[1]);
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for (x, y) in [
        (view[0], view[1]),
        (view[2], view[1]),
        (view[2], view[3]),
        (view[0], view[3]),
    ] {
        let (dx, dy) = (x - o.x, y - o.y);
        let lx = (dx * c + dy * s) / u.x_scale;
        let ly = (-dx * s + dy * c) / u.y_scale;
        let p = [(lx - rect[0]) / pw, (ly - rect[1]) / ph];
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    }
    let uv = [lo[0].max(0.0), lo[1].max(0.0), hi[0].min(1.0), hi[1].min(1.0)];
    (uv[2] > uv[0] && uv[3] > uv[1] && uv.iter().all(|v| v.is_finite())).then_some(uv)
}

/// One texture for a picture drawn whole and, sharper, in part: the whole
/// raster on top, two padded edge rows, and the region's raster below them.
/// `r` is the region in picture UV (min u, min v, max u, max v, y up) and
/// `tris_uv` the picture's visible triangles in the same UV; the region is
/// cut out of the whole picture's triangles so the two never draw over each
/// other. `vertex` places a picture UV point with its texture coordinate.
fn atlas_with_region(
    whole_raster: (&[u8], usize, usize),
    region_raster: (&[u8], usize, usize),
    r: [f64; 4],
    tris_uv: &[[f64; 2]],
    vertex: &dyn Fn([f64; 2], [f32; 2]) -> ImageQuadVertex,
) -> (Arc<Vec<u8>>, u32, u32, Vec<ImageQuadVertex>) {
    let (pixels, fw, fh) = whole_raster;
    let (sharp_pixels, rw, rh) = region_raster;
    let layout = AtlasLayout {
        r,
        whole: (fw, fh),
        region: (rw, rh),
    };
    let (atlas, w, h) = layout.texture(pixels, sharp_pixels);
    (atlas, w, h, layout.triangles(tris_uv, vertex))
}

impl AtlasLayout {
    fn size(&self) -> (usize, usize) {
        let ((fw, fh), (rw, rh)) = (self.whole, self.region);
        (fw.max(rw), fh + 2 + rh)
    }

    /// The texture and its size, from the pixels of the two parts.
    fn texture(&self, pixels: &[u8], sharp_pixels: &[u8]) -> Texture {
        let ((fw, fh), (rw, rh)) = (self.whole, self.region);
        let (w, h) = self.size();
        let mut atlas = vec![0u8; w * h * 4];
        let mut write_row = |row: usize, data: &[u8]| {
            let padded = &mut atlas[row * w * 4..][..w * 4];
            padded[..data.len()].copy_from_slice(data);
            if data.len() < padded.len() {
                padded[data.len()..][..4].copy_from_slice(&data[data.len() - 4..]);
            }
        };
        for y in 0..=fh {
            let src = y.min(fh - 1) * fw * 4;
            write_row(y, &pixels[src..][..fw * 4]);
        }
        for y in 0..=rh {
            let src = y.saturating_sub(1) * rw * 4;
            write_row(fh + 1 + y, &sharp_pixels[src..][..rw * 4]);
        }
        (Arc::new(atlas), w as u32, h as u32)
    }

    /// The triangles `tris_uv` cut so that each part draws only its own.
    fn triangles(
        &self,
        tris_uv: &[[f64; 2]],
        vertex: &dyn Fn([f64; 2], [f32; 2]) -> ImageQuadVertex,
    ) -> Vec<ImageQuadVertex> {
        let ((fw, fh), (rw, rh), r) = (self.whole, self.region, self.r);
        let (w, h) = self.size();
        let (wf, hf) = (w as f64, h as f64);
        let whole = |p: [f64; 2]| {
            [
                (p[0] * fw as f64 / wf) as f32,
                ((1.0 - p[1]) * fh as f64 / hf) as f32,
            ]
        };
        let inside = |p: [f64; 2]| {
            let x = (p[0] - r[0]) / (r[2] - r[0]);
            let y = (p[1] - r[1]) / (r[3] - r[1]);
            [
                (x * rw as f64 / wf) as f32,
                ((fh + 2) as f64 + (1.0 - y) * rh as f64) as f32 / hf as f32,
            ]
        };
        let rect_ccw = |x0: f64, y0: f64, x1: f64, y1: f64| [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        let outside = [
            rect_ccw(-1.0, -1.0, r[0], 2.0),
            rect_ccw(r[2], -1.0, 2.0, 2.0),
            rect_ccw(r[0], -1.0, r[2], r[1]),
            rect_ccw(r[0], r[3], r[2], 2.0),
        ];
        let region_rect = rect_ccw(r[0], r[1], r[2], r[3]);
        let mut verts = Vec::new();
        for tri in tris_uv.as_chunks::<3>().0 {
            let mut fan = |clip: &[[f64; 2]], tex: &dyn Fn([f64; 2]) -> [f32; 2]| {
                let poly = super::pdf_vector::clip_to_convex(tri, clip);
                for k in 1..poly.len().saturating_sub(1) {
                    for p in [poly[0], poly[k], poly[k + 1]] {
                        verts.push(vertex(p, tex(p)));
                    }
                }
            };
            for strip in &outside {
                fan(strip, &whole);
            }
            fan(&region_rect, &inside);
        }
        verts
    }
}

/// Visible region of an underlay page as triangles in page UV (0..1, y up):
/// the whole page, the clip polygon, or — for an inverted clip — the page
/// with the polygon cut out.
fn underlay_visible_uv(u: &document::entities::Underlay, rect: [f64; 4]) -> Vec<[f64; 2]> {
    let (page_w, page_h) = (rect[2] - rect[0], rect[3] - rect[1]);
    use document::entities::UnderlayDisplayFlags;
    let page = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let whole = || {
        vec![
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 1.0],
            [0.0, 0.0],
            [1.0, 1.0],
            [0.0, 1.0],
        ]
    };
    let clip = crate::entities::underlay::clip_polygon_local(u);
    if !u.flags.contains(UnderlayDisplayFlags::CLIPPING) || clip.len() < 3 {
        return whole();
    }
    let ring: Vec<[f64; 2]> = clip
        .iter()
        .map(|p| [(p[0] - rect[0]) / page_w, (p[1] - rect[1]) / page_h])
        .collect();
    // Even-odd rings, as for an image clip: a self-crossing boundary still
    // clips.
    let (points, triangles) = if u.clip_inverted {
        ocs_geom::geom2d::triangulate_rings(&[page, ring])
    } else {
        ocs_geom::geom2d::triangulate_rings(&[ring])
    };
    triangles
        .into_iter()
        .flat_map(|t| t.map(|i| points[i]))
        .collect()
}

impl ImageModel {
    /// Build an ImageModel from an OLE2FRAME's embedded presentation.
    /// The blob's compound file is parsed for the native raster or the cached
    /// metafile picture (rasterized by the `gdi` player); returns `None` when
    /// the frame is degenerate or nothing in the blob decodes, so the caller
    /// falls back to the frame placeholder.
    pub fn from_ole2frame(ole: &document::entities::Ole2Frame) -> Option<Self> {
        Self::from_ole2frame_in_view(ole, None, None).map(|(model, _)| model)
    }

    /// [`Self::from_ole2frame`] for a plot: a metafile picture drawn as fine
    /// as paper shows it, not as the screen does. `None` for stored pixels,
    /// which plot as they are.
    pub fn from_ole2frame_for_print(ole: &document::entities::Ole2Frame) -> Option<Self> {
        let picture = super::ole_pres::picture_cached(&ole.encoded_payload())?;
        let print = picture.render_print()?;
        Some(Self {
            pixels: print.pixels,
            width: print.width,
            height: print.height,
            ..Self::from_ole2frame(ole)?
        })
    }

    /// [`Self::from_ole2frame`] for a plan view at `world_per_pixel` showing
    /// the world rectangle `view` (min x, min y, max x, max y). A metafile
    /// picture is drawn near the size it shows on screen, so its one-pixel
    /// lines stay whole pixels when zoomed out; zoomed in past the whole
    /// picture's raster, the part inside `view` is drawn again at screen
    /// resolution. The flag tells whether it was. Stored pixels show as they
    /// are.
    pub fn from_ole2frame_in_view(
        ole: &document::entities::Ole2Frame,
        world_per_pixel: Option<f64>,
        view: Option<[f64; 4]>,
    ) -> Option<(Self, bool)> {
        let picture = super::ole_pres::picture_cached(&ole.encoded_payload())?;
        // Frame rectangle in WCS. `upper_left`/`lower_right` name the diagonal;
        // normalise to left/right/top/bottom so the bitmap sits upright.
        let rect = [
            ole.upper_left_corner.x.min(ole.lower_right_corner.x),
            ole.upper_left_corner.y.min(ole.lower_right_corner.y),
            ole.upper_left_corner.x.max(ole.lower_right_corner.x),
            ole.upper_left_corner.y.max(ole.lower_right_corner.y),
        ];
        Self::from_ole_picture(
            &picture,
            rect,
            ole.upper_left_corner.z,
            world_per_pixel,
            view,
        )
        .map(|(model, sharp)| (Self { entity: Some(ole.common.handle), ..model }, sharp))
    }

    /// An OLE picture filling the world rectangle `rect` (min x, min y, max x,
    /// max y) at height `z`; see [`Self::from_ole2frame_in_view`].
    fn from_ole_picture(
        picture: &super::ole_pres::Picture,
        rect: [f64; 4],
        z: f64,
        world_per_pixel: Option<f64>,
        view: Option<[f64; 4]>,
    ) -> Option<(Self, bool)> {
        use super::gdi::{Target, REGION_SIDE, TARGET_DIM};
        let [left, bottom, right, top] = rect;
        let (w, h) = (right - left, top - bottom);
        if w.abs() < 1e-9 || h.abs() < 1e-9 {
            return None;
        }
        // The picture's longest side on screen, pixels (the view scale is
        // taken a step coarser, so the whole raster is never larger than the
        // screen shows it).
        let screen_side = world_per_pixel
            .filter(|wpp| *wpp > 0.0 && picture.is_metafile())
            .map(|wpp| w.max(h) / wpp)
            .filter(|side| side.is_finite());
        let whole_side = screen_side.map_or(TARGET_DIM, |side| {
            (side.floor() as usize).clamp(8, TARGET_DIM)
        });
        let whole = picture.render_whole(whole_side)?;
        // Zoomed in past the whole picture's raster: the part inside the
        // view again at screen resolution, as picture UV (y up) and its
        // raster.
        let region = match (view, screen_side) {
            (Some(view), Some(side)) if side > whole_side as f64 * 1.05 => {
                let uv = [
                    ((view[0] - left) / w).max(0.0),
                    ((view[1] - bottom) / h).max(0.0),
                    ((view[2] - left) / w).min(1.0),
                    ((view[3] - bottom) / h).min(1.0),
                ];
                let part = ((uv[2] - uv[0]) * w).max((uv[3] - uv[1]) * h) / w.max(h);
                let side = side.min(REGION_SIDE as f64 / part);
                (uv[2] > uv[0] && uv[3] > uv[1] && side > whole_side as f64 * 1.05)
                    .then(|| {
                        picture.render(Target {
                            long_side: side as usize,
                            region: Some([uv[0], 1.0 - uv[3], uv[2], 1.0 - uv[1]]),
                        })
                    })
                    .flatten()
            }
            _ => None,
        };

        // Double-single split per corner so the quad stays precise at UTM scale.
        let split = |x: f64, y: f64| -> ([f32; 3], [f32; 3]) {
            let (hx, hy, hz) = (x as f32, y as f32, z as f32);
            (
                [hx, hy, hz],
                [
                    (x - hx as f64) as f32,
                    (y - hy as f64) as f32,
                    (z - hz as f64) as f32,
                ],
            )
        };
        // corners: [BL, BR, TR, TL] — the image pipeline maps texel (0,0) to TL.
        let (c0, l0) = split(left, bottom);
        let (c1, l1) = split(right, bottom);
        let (c2, l2) = split(right, top);
        let (c3, l3) = split(left, top);
        let corners = [c0, c1, c2, c3];
        let corners_low = [l0, l1, l2, l3];

        let sharpened = region.is_some();
        let (pixels, width, height, verts) = match region {
            None => (
                whole.pixels,
                whole.width,
                whole.height,
                quad_verts(&corners, &corners_low),
            ),
            Some(sharp) => {
                let r = sharp.region;
                let r = [r[0], 1.0 - r[3], r[2], 1.0 - r[1]];
                let tris_uv = [
                    [0.0, 0.0],
                    [1.0, 0.0],
                    [1.0, 1.0],
                    [0.0, 0.0],
                    [1.0, 1.0],
                    [0.0, 1.0],
                ];
                let vertex = |p: [f64; 2], uv: [f32; 2]| {
                    let (x, y) = (left + p[0] * w, bottom + p[1] * h);
                    let (pos, pos_low) = split(x, y);
                    ImageQuadVertex { pos, uv, pos_low }
                };
                atlas_with_region(
                    (&whole.pixels[..], whole.width as usize, whole.height as usize),
                    (&sharp.pixels, sharp.width as usize, sharp.height as usize),
                    r,
                    &tris_uv,
                    &vertex,
                )
            }
        };
        Some((
            Self {
                render_instance: None,
                // The entity is stamped by [`Self::from_ole2frame_in_view`],
                // the one caller that knows which frame this picture serves.
                entity: None,
                file_path: "OLE2FRAME".to_string(),
                pixels,
                width,
                height,
                opacity: 1.0,
                corners,
                corners_low,
                draw_depth: 0.0,
                backdrop: false,
                verts,
                cuts: Vec::new(),
                turned_cuts: Vec::new(),
                pixelated: false,
                use_alpha: true,
                atlas: None,
            },
            sharpened,
        ))
    }
}

pub use crate::media::image_source::*;


#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A polygonal clip whose outline crosses itself in a small loop (as
    /// clips traced along a corridor of orthophotos come out) still clips to
    /// the polygon, as the commercial application draws it. Falling back to
    /// the whole picture showed the image's no-data margin over its
    /// neighbours.
    #[test]
    fn a_self_crossing_clip_polygon_still_clips_the_image() {
        use document::entities::{ClipType, ImageDisplayFlags, RasterImage};
        use document::types::Vector2;

        let mut img = RasterImage {
            size: Vector2::new(100.0, 100.0),
            clipping_enabled: true,
            ..Default::default()
        };
        img.flags |= ImageDisplayFlags::USE_CLIPPING_BOUNDARY;
        img.clip_boundary.clip_type = ClipType::Polygonal;
        // A 60 x 60 square whose bottom edge runs out to a spike and comes
        // back across itself, with a repeated vertex, the way such clips are
        // traced.
        img.clip_boundary.vertices = [
            (20.0, 20.0),
            (60.0, 25.0),
            (60.0, 25.0),
            (65.0, 5.0),
            (55.0, 30.0),
            (80.0, 40.0),
            (80.0, 80.0),
            (20.0, 80.0),
        ]
        .into_iter()
        .map(|(x, y)| Vector2::new(x, y))
        .collect();

        let tris = clip_triangles_px(&img);
        let area: f64 = tris
            .chunks(3)
            .map(|t| {
                ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1])
                    - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1]))
                    .abs()
                    / 2.0
            })
            .sum();
        assert!(
            (3100.0..3250.0).contains(&area),
            "the clip covers {area:.0} px², the polygon about 3184 (the whole picture is 10000)"
        );
    }

    /// A region-decoded image (`PatternDecoder`) one drawing unit per file
    /// pixel, at the origin.
    fn region_image(name: &str) -> (document::entities::RasterImage, u32, u32) {
        crate::media::region_decoder::PatternDecoder::install();
        let (w, h) = (300, 200);
        let img = document::entities::RasterImage::new(
            name,
            document::types::Vector3::ZERO,
            f64::from(w),
            f64::from(h),
        );
        (img, w, h)
    }

    /// Zoomed in on an image drawn from fewer pixels than the file has,
    /// the part in view is read again at the resolution the view needs, up
    /// to the file's own pixels; zoomed out, or out of view, it is not.
    #[test]
    fn zoomed_in_a_region_image_reads_the_view_again_at_its_resolution() {
        let (img, w, h) = region_image("zoomed-in-300x200.pattern");
        let shown = (w / 4, h / 4);
        let view = [0.0, 0.0, f64::from(w) / 2.0, f64::from(h) / 2.0];
        let (rect, out, r) = image_view_region(&img, shown, 1.0, view).expect("a region");
        let top = (f64::from(h) / 2.0).floor() as u32;
        assert_eq!(
            rect,
            [0, top, w.div_ceil(2), h - top],
            "the lower-left quarter"
        );
        assert_eq!(
            out,
            (rect[2], rect[3]),
            "one screen pixel per file pixel: native"
        );
        assert_eq!(r[0], 0.0);
        assert_eq!(r[1], 0.0);
        // Finer than the file: still its own pixels.
        assert_eq!(
            image_view_region(&img, shown, 0.25, view)
                .expect("a region")
                .1,
            out
        );
        // Two file pixels per screen pixel: half.
        let half = image_view_region(&img, shown, 2.0, view)
            .expect("a region")
            .1;
        assert_eq!(half, (rect[2].div_ceil(2), rect[3].div_ceil(2)));
        // Four: what it is drawn from is enough.
        assert!(image_view_region(&img, shown, 4.0, view).is_none());
        // Out of view.
        assert!(image_view_region(&img, shown, 1.0, [-90.0, -90.0, -50.0, -50.0]).is_none());
        // Drawn from all of its pixels already: nothing to read again.
        let (model, sharp) =
            ImageModel::from_raster_image_in_view(&img, Some(1.0), Some(view)).expect("decoded");
        assert!(!sharp);
        assert_eq!((model.width, model.height), (w, h));
    }

    /// The sharpened image is one texture: the whole picture reduced, then
    /// the part in view. Its triangles cover the image once, those in the
    /// part sample the part's pixels (the same as the file's), the others
    /// the reduced picture.
    #[test]
    fn a_sharpened_image_covers_the_image_once_with_the_part_from_the_file() {
        let (img, w, h) = region_image("sharpened-300x200.pattern");
        let mut base = ImageModel::from_raster_image(&img).expect("decoded");
        let full = Arc::clone(&base.pixels);
        let (pixels, bw, bh) = reduced_pixels(&full, w as usize, h as usize, (w / 4) as usize);
        (base.pixels, base.width, base.height) = (Arc::new(pixels), bw as u32, bh as u32);
        let view = [0.0, 0.0, f64::from(w) / 2.0, f64::from(h) / 2.0];
        let region =
            image_view_region(&img, (base.width, base.height), 1.0, view).expect("a region");
        let model = ImageModel::sharpened(&base, &img, region).expect("sharpened");
        let (rw, rh) = (region.0[2] as usize, region.0[3] as usize);
        assert_eq!(model.width as usize, bw.max(rw));
        assert_eq!(model.height as usize, bh + 2 + rh);
        let area: f64 = model
            .verts
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                let (a, b, c) = (t[0].pos, t[1].pos, t[2].pos);
                f64::from((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
            })
            .sum();
        let whole = f64::from(w) * f64::from(h);
        assert!((area - whole).abs() < whole * 1e-4, "{area} vs {whole}");
        // A point in the part samples the file's pixel there.
        let (tw, th) = (model.width as f32, model.height as f32);
        let part = model
            .verts
            .as_chunks::<3>()
            .0
            .iter()
            .find(|t| t.iter().all(|v| v.uv[1] * th >= (bh + 2) as f32))
            .expect("a triangle in the part");
        let mid = |f: &dyn Fn(&ImageQuadVertex) -> f32| part.iter().map(f).sum::<f32>() / 3.0;
        let (tx, ty) = (
            (mid(&|v| v.uv[0]) * tw) as usize,
            (mid(&|v| v.uv[1]) * th) as usize,
        );
        let (fx, fy) = (
            mid(&|v| v.pos[0]) as usize,
            h as usize - 1 - mid(&|v| v.pos[1]) as usize,
        );
        let texel = &model.pixels[(ty * model.width as usize + tx) * 4..][..4];
        let file = &full[(fy * w as usize + fx) * 4..][..4];
        let near = texel.iter().zip(file).all(|(a, b)| a.abs_diff(*b) <= 40);
        assert!(near, "texel {texel:?} vs file {file:?}");
    }

    /// The decode peak per layout: into_rgba8 is a MOVE for Rgba8 only —
    /// every other layout pays native + RGBA coexisting. GIF additionally
    /// carries the screen-sized output beside a (clamped) frame buffer.
    /// #2822: a plot draws a PDF underlay's page at print resolution, the
    /// screen keeps its display raster.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_pdf_underlay_plots_at_print_resolution() {
        use printpdf::{Mm, PdfDocument, PdfPage, PdfSaveOptions};
        let mut pdf = PdfDocument::new("print underlay");
        pdf.pages.push(PdfPage::new(Mm(25.4), Mm(25.4), Vec::new()));
        let bytes = pdf.save(&PdfSaveOptions::default(), &mut Vec::new());
        let path = "memory://print-underlay-test.pdf";
        super::super::pdf_raster::register_source(path, std::sync::Arc::new(bytes));
        let def = document::objects::UnderlayDefinition::pdf(path, "1");
        let underlay = document::entities::Underlay::pdf();
        let shown = ImageModel::from_underlay(&underlay, &def, [1.0; 4], None).expect("shown");
        let printed =
            ImageModel::from_underlay_for_print(&underlay, &def, [1.0; 4]).expect("printed");
        assert_eq!(shown.width, 150);
        assert_eq!(printed.width, 300);
        assert_eq!(printed.corners, shown.corners, "the same place on the sheet");
    }

    #[test]
    fn native_footprint_peaks_match_the_coexistence_math() {
        use image::ColorType;
        let png = image::ImageFormat::Png;
        let gif = image::ImageFormat::Gif;
        let cases = [
            (ColorType::L8, 5u64),
            (ColorType::La8, 6),
            (ColorType::Rgb8, 7),
            (ColorType::Rgba8, 4),
            (ColorType::L16, 6),
            // 4 B/px but NOT a move — the La16 hole this test pins.
            (ColorType::La16, 8),
            (ColorType::Rgb16, 10),
            (ColorType::Rgba16, 12),
            (ColorType::Rgb32F, 16),
            (ColorType::Rgba32F, 20),
        ];
        for (color, expected) in cases {
            assert_eq!(
                native_footprint(Some(png), Some(color)).peak_bpp,
                expected,
                "{color:?}"
            );
        }
        assert_eq!(
            native_footprint(Some(gif), Some(ColorType::Rgba8)).peak_bpp,
            8
        );
        assert_eq!(native_footprint(None, None).peak_bpp, 8);
    }

    /// Encode a small deterministic PNG entirely in memory — the same codec
    /// `decode_from_memory` reads, so no fixture file is needed.
    fn png_bytes(w: u32, h: u32, tint: u8) -> Vec<u8> {
        let img =
            image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([x as u8, y as u8, tint, 0xff]));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .expect("encode test png");
        out
    }

    /// Registered bytes decode without any filesystem path — the web attach
    /// flow, where the reference is the picked file's name and nothing else.
    #[test]
    fn registered_bytes_decode_without_a_filesystem_path() {
        let path = "memory://image-registry-exact.png";
        register_source(path, Arc::new(png_bytes(7, 5, 0x42)));
        let decoded = resolve_image(path).expect("registered bytes should decode");

        assert_eq!((decoded.width, decoded.height), (7, 5));
        assert_eq!(decoded.pixels.len(), 7 * 5 * 4);
        // First texel is (x=0, y=0) — row 0 counted from the top in the PNG.
        assert_eq!(&decoded.pixels[0..3], &[0, 0, 0x42]);
    }

    /// A re-registration replaces the bytes AND the memoised decode: picking
    /// the same name again must show the new pixels, not the cached old ones.
    #[test]
    fn reregistering_replaces_the_memoised_decode() {
        let path = "memory://image-registry-repick.png";
        register_source(path, Arc::new(png_bytes(3, 3, 0x11)));
        assert_eq!(resolve_image(path).expect("first decode").width, 3);

        register_source(path, Arc::new(png_bytes(9, 4, 0x22)));
        let decoded = resolve_image(path).expect("second decode");
        assert_eq!((decoded.width, decoded.height), (9, 4));
        assert_eq!(&decoded.pixels[0..3], &[0, 0, 0x22]);
    }

    /// The opened-drawing flow: the entity stores the author's absolute path,
    /// which exists on no machine but this one's — a registered file that
    /// merely shares the (case-insensitive) name resolves it.
    #[test]
    fn a_name_only_match_resolves_a_foreign_path() {
        register_source("Registry-Name.png", Arc::new(png_bytes(4, 2, 0x33)));
        let foreign = if cfg!(windows) {
            "C:\\far away\\registry-name.PNG"
        } else {
            "/mnt/far away/registry-name.PNG"
        };

        let decoded = resolve_image(foreign).expect("name match should decode");
        assert_eq!((decoded.width, decoded.height), (4, 2));
        assert_eq!(decoded.pixels.len(), 4 * 2 * 4);
    }

    /// A cached failure must not outlive the registration that fixes it: the
    /// drop flow registers bytes after the open already memoised `None`.
    #[test]
    fn registering_after_a_failed_resolve_retries_the_decode() {
        let path = "memory://image-registry-late.png";
        let foreign = format!("/definitely/not/here/{path}");
        assert!(resolve_image(&foreign).is_none(), "nothing registered yet");

        register_source(path, Arc::new(png_bytes(2, 2, 0x44)));
        let decoded = resolve_image(&foreign).expect("late registration should resolve");
        assert_eq!((decoded.width, decoded.height), (2, 2));
    }

    /// A reference nothing can satisfy stays `None` (and stays memoised as
    /// such) — the placeholder keeps its broken-reference treatment.
    #[test]
    fn an_unmatchable_reference_stays_none() {
        assert!(resolve_image("memory://image-registry-missing.png").is_none());
        assert!(resolve_image("").is_none());
        assert!(resolve_image("   ").is_none());
    }

    /// The name comparison keys on the trailing component only, ignoring
    /// case and separators, and rejects empty names.
    #[test]
    fn file_name_comparison_rules() {
        assert!(same_file_name("C:\\A\\B\\site.png", "site.png"));
        assert!(same_file_name("/a/b/SITE.PNG", "site.PNG"));
        assert!(!same_file_name("site.png", "site.jpg"));
        assert!(!same_file_name("", ""));
        assert!(!same_file_name("C:\\dir\\", "dir"));
    }

    // ── Decoded-image cache byte budgets ─────────────────────────────────

    /// Serialises the tests that shrink the process-wide image budget: the
    /// env override is shared by every test thread in this process.
    static IMAGE_BUDGET_LOCK: Mutex<()> = Mutex::new(());

    struct ImageBudgetEnvGuard {
        previous: Option<std::ffi::OsString>,
    }

    impl ImageBudgetEnvGuard {
        fn set(mib: &str) -> Self {
            let previous = std::env::var_os("OCS_IMAGE_CACHE_MB");
            std::env::set_var("OCS_IMAGE_CACHE_MB", mib);
            Self { previous }
        }
    }

    impl Drop for ImageBudgetEnvGuard {
        fn drop(&mut self) {
            match self.previous.take() {
                Some(value) => std::env::set_var("OCS_IMAGE_CACHE_MB", value),
                None => std::env::remove_var("OCS_IMAGE_CACHE_MB"),
            }
        }
    }

    /// A registered 256×256 image decodes to 256 KiB of RGBA, so a handful of
    /// distinct references passes a 1 MiB budget.
    fn budget_image(tag: &str) -> String {
        let path = format!("memory://image-budget-{tag}.png");
        register_source(&path, Arc::new(png_bytes(256, 256, 0x7f)));
        path
    }

    #[test]
    fn decode_sweep_past_budget_evicts_the_oldest_image() {
        let _lock = IMAGE_BUDGET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _budget = ImageBudgetEnvGuard::set("1");
        let oldest = budget_image("evict-oldest");
        let first = Arc::downgrade(&resolve_image(&oldest).expect("first decode").pixels);
        for i in 0..8 {
            let path = budget_image(&format!("evict-sweep-{i}"));
            drop(resolve_image(&path).expect("sweep decode"));
        }
        assert!(
            first.upgrade().is_none(),
            "the oldest decoded image must be evicted once the sweep passes the budget"
        );
    }

    #[test]
    fn adjusted_sweep_past_budget_evicts_the_oldest_copy() {
        let _lock = IMAGE_BUDGET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _budget = ImageBudgetEnvGuard::set("1");
        // Distinct source buffers: the adjusted key embeds the buffer address,
        // and each entry pins its source, so equal contents still differ.
        let sources: Vec<Arc<Vec<u8>>> = (0..6)
            .map(|_| Arc::new(vec![0x40u8; 256 * 256 * 4]))
            .collect();
        let first = adjusted_image_pixels("memory://adj-oldest.png", &sources[0], 60, 40);
        for (i, src) in sources.iter().enumerate().skip(1) {
            drop(adjusted_image_pixels(
                &format!("memory://adj-sweep-{i}.png"),
                src,
                60,
                40,
            ));
        }
        let again = adjusted_image_pixels("memory://adj-oldest.png", &sources[0], 60, 40);
        assert!(
            !Arc::ptr_eq(&first, &again),
            "the oldest adjusted copy must be evicted once the sweep passes the budget"
        );
    }

    /// A cache hit must promote the entry: a re-touched older image survives a
    /// sweep that evicts an untouched newer one. Two 256 KiB decodes fit the
    /// 1 MiB budget before the sweep pushes past it.
    #[test]
    fn re_touching_an_older_image_keeps_it_cached_past_the_budget() {
        let _lock = IMAGE_BUDGET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _budget = ImageBudgetEnvGuard::set("1");
        let a = budget_image("recency-a");
        let b = budget_image("recency-b");
        let oldest = resolve_image(&a).expect("decode A");
        let middle = resolve_image(&b).expect("decode B");
        let touched = resolve_image(&a).expect("re-touch A");
        assert!(
            Arc::ptr_eq(&oldest.pixels, &touched.pixels),
            "re-touch reads the cached decode"
        );
        drop(touched);
        for i in 0..2 {
            let path = budget_image(&format!("recency-push-{i}"));
            drop(resolve_image(&path).expect("push decode"));
        }
        let b_again = resolve_image(&b).expect("re-decode B");
        let b_cached = Arc::ptr_eq(&middle.pixels, &b_again.pixels);
        let a_again = resolve_image(&a).expect("re-decode A");
        let a_cached = Arc::ptr_eq(&oldest.pixels, &a_again.pixels);
        // Recency under a shared budget: A must outlive B, not absolutely survive.
        assert!(
            a_cached || !b_cached,
            "the re-touched image outlives the untouched one under eviction"
        );
    }

    /// Regression guard (passes with and without eviction): a sweep that stays
    /// inside the budget keeps its most recent image cached.
    #[test]
    fn recent_image_survives_a_sweep_within_budget() {
        let _lock = IMAGE_BUDGET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _budget = ImageBudgetEnvGuard::set("128");
        let mut recent = None;
        let mut last_path = String::new();
        for i in 0..8 {
            last_path = budget_image(&format!("within-{i}"));
            recent = Some(resolve_image(&last_path).expect("decode"));
        }
        let recent = recent.expect("last decode");
        let again = resolve_image(&last_path).expect("re-decode");
        assert!(
            Arc::ptr_eq(&recent.pixels, &again.pixels),
            "the most recent image stays cached while the sweep fits the budget"
        );
    }

    /// A decode still held elsewhere comes back as the same buffer after the
    /// cache dropped it, instead of a second decoded copy (#3225).
    #[test]
    fn an_evicted_image_still_held_is_not_decoded_again() {
        let _lock = IMAGE_BUDGET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _budget = ImageBudgetEnvGuard::set("1");
        let path = "memory://image-budget-held.png".to_string();
        register_source(&path, Arc::new(png_bytes(1024, 1024, 0x7f)));
        let first = resolve_image(&path).expect("first decode");
        let again = resolve_image(&path).expect("second resolve");
        assert!(Arc::ptr_eq(&first.pixels, &again.pixels));
    }

    /// An image whose decode exceeds the whole budget must not linger in the
    /// cache at zero accounted cost: it is returned once, then re-decoded.
    #[test]
    fn an_image_larger_than_the_budget_is_not_retained() {
        let _lock = IMAGE_BUDGET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _budget = ImageBudgetEnvGuard::set("1");
        let path = "memory://image-budget-oversized.png".to_string();
        register_source(&path, Arc::new(png_bytes(1024, 1024, 0x7f)));
        let first = Arc::downgrade(&resolve_image(&path).expect("first decode").pixels);
        assert!(
            first.upgrade().is_none(),
            "an image bigger than the budget must not linger in the cache"
        );
    }

    // ── Display-LOD budgets ──────────────────────────────────────────────

    /// The tier decision is exact at the budget boundaries and monotone in
    /// size, and u32 extremes must not overflow into a wrong tier.
    #[test]
    fn decode_tiers_split_at_the_budget_boundaries() {
        // Well within both budgets.
        assert_eq!(tier_for(64, 64, 1_000_000, 10_000), DecodeTier::Full);
        // Pixels over the display cap while RGBA stays within the decode
        // budget: decode, then downsample before storing.
        assert_eq!(
            tier_for(400, 400, 2_000_000, 10_000),
            DecodeTier::Downsample
        );
        // …unless the resize transient (decoded + output) is what
        // overflows the budget.
        assert_eq!(tier_for(400, 400, 650_000, 10_000), DecodeTier::OverBudget);
        // A raster well over the display cap but whose decode and output
        // fit downsamples (#2726: 13046×10168 needs ~800 MB of 2 GB).
        assert_eq!(
            tier_for(13_046, 10_168, 2 * 1024 * 1024 * 1024, 8192 * 8192),
            DecodeTier::Downsample
        );
        // RGBA over the decode budget.
        assert_eq!(
            tier_for(2_000, 2_000, 1_000_000, 10_000),
            DecodeTier::OverBudget
        );
        // Exact boundary counts stay in the lower tier (limits are ">").
        assert_eq!(tier_for(50, 200, 1_000_000, 10_000), DecodeTier::Full);
        assert_eq!(tier_for(500, 500, 1_000_000, 1_000_000), DecodeTier::Full);
        // Extreme dimensions: the u64 math saturates rather than wrapping.
        assert_eq!(
            tier_for(u32::MAX, u32::MAX, u64::MAX, u64::MAX),
            DecodeTier::Full
        );
        assert_eq!(
            tier_for(u32::MAX, u32::MAX, MAX_DECODE_BYTES, MAX_DISPLAY_PIXELS),
            DecodeTier::OverBudget
        );
    }

    /// An RGB image over the display cap is reduced before it becomes RGBA,
    /// so it is billed 3 B/px, not 3 + 4: the 381 Mpx drone orthophoto of
    /// #4999 fits the desktop budget.
    #[test]
    fn over_cap_rgb_is_billed_without_a_full_rgba_copy() {
        let footprint =
            native_footprint(Some(image::ImageFormat::Jpeg), Some(image::ColorType::Rgb8));
        assert_eq!((footprint.peak_bpp, footprint.decode_bpp), (7, 3));
        assert_eq!(
            tier_for_native(
                14_666,
                25_986,
                footprint.peak_bpp,
                footprint.decode_bpp,
                footprint.codec_factor,
                2 * 1024 * 1024 * 1024,
                8192 * 8192,
            ),
            DecodeTier::Downsample
        );
    }

    /// The per-target constants keep their invariant: the decode budget can
    /// always hold a display-capped image's RGBA, so an OverBudget image
    /// that nevertheless decodes (native headroom) always downsamples too.
    #[test]
    fn budget_constants_are_consistent() {
        const { assert!(MAX_DECODE_BYTES >= MAX_DISPLAY_PIXELS * 4) };
        const { assert!(MAX_DISPLAY_PIXELS > 0) };
    }

    /// Downsample targets keep the aspect ratio, stay within the cap, and
    /// never collapse a dimension below 1 px.
    #[test]
    fn downsample_targets_preserve_aspect_and_cap() {
        // Within the cap (or degenerate): untouched.
        assert_eq!(downsample_to_cap(100, 50, 10_000), (100, 50));
        assert_eq!(downsample_to_cap(0, 50, 10_000), (0, 50));
        // Over the cap: the product fits while both sides exceed 1 px, and
        // the aspect survives to within rounding (unless a side is too
        // small to express it — a 3 px side clamps to 1 px by design).
        for (width, height) in [
            (4097u32, 4096u32),
            (20000, 15000),
            (12345, 6700),
            (3, 20000000),
        ] {
            let cap = 4096u64 * 4096;
            let (w, h) = downsample_to_cap(width, height, cap);
            assert!(
                (w as u64) * h as u64 <= cap,
                "{width}×{height} -> {w}×{h} over cap"
            );
            assert!(w >= 1 && h >= 1);
            if w >= 8 && h >= 8 {
                let aspect = width as f64 / height as f64;
                assert!(
                    (w as f64 / h as f64 - aspect).abs() / aspect < 0.05,
                    "{width}×{height} -> {w}×{h} lost the aspect"
                );
            }
        }
        // A degenerate strip: the 1 px side cannot shrink further, so the
        // other side alone absorbs the reduction.
        let (w, h) = downsample_to_cap(100_000_000, 1, 4096 * 4096);
        assert_eq!(h, 1);
        assert!(w < 100_000_000);
        // Extreme reduction bottoms out at 1×1, never 0.
        assert_eq!(downsample_to_cap(50_000, 50_000, 1), (1, 1));
    }

    /// JPEG 2000 resolves through the `image` hook, from memory and by path,
    /// and is billed at its decoder's real peak.
    #[test]
    fn jpeg2000_decodes_and_is_budgeted() {
        // 8x6 lossless RGB JP2, every pixel (200, 40, 10).
        #[rustfmt::skip]
        const JP2: &[u8] = &[
            0x00, 0x00, 0x00, 0x0c, 0x6a, 0x50, 0x20, 0x20, 0x0d, 0x0a, 0x87, 0x0a,
            0x00, 0x00, 0x00, 0x14, 0x66, 0x74, 0x79, 0x70, 0x6a, 0x70, 0x32, 0x20,
            0x00, 0x00, 0x00, 0x00, 0x6a, 0x70, 0x32, 0x20, 0x00, 0x00, 0x00, 0x2d,
            0x6a, 0x70, 0x32, 0x68, 0x00, 0x00, 0x00, 0x16, 0x69, 0x68, 0x64, 0x72,
            0x00, 0x00, 0x00, 0x06, 0x00, 0x00, 0x00, 0x08, 0x00, 0x03, 0x07, 0x07,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x0f, 0x63, 0x6f, 0x6c, 0x72, 0x01, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0xc2, 0x6a, 0x70, 0x32,
            0x63, 0xff, 0x4f, 0xff, 0x51, 0x00, 0x2f, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x08, 0x00, 0x00, 0x00, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x06, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0x07, 0x01, 0x01, 0x07, 0x01,
            0x01, 0x07, 0x01, 0x01, 0xff, 0x52, 0x00, 0x0c, 0x00, 0x00, 0x00, 0x01,
            0x00, 0x00, 0x04, 0x04, 0x00, 0x01, 0xff, 0x5c, 0x00, 0x04, 0x40, 0x40,
            0xff, 0x64, 0x00, 0x25, 0x00, 0x01, 0x43, 0x72, 0x65, 0x61, 0x74, 0x65,
            0x64, 0x20, 0x62, 0x79, 0x20, 0x4f, 0x70, 0x65, 0x6e, 0x4a, 0x50, 0x45,
            0x47, 0x20, 0x76, 0x65, 0x72, 0x73, 0x69, 0x6f, 0x6e, 0x20, 0x32, 0x2e,
            0x35, 0x2e, 0x34, 0xff, 0x90, 0x00, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x4a, 0x00, 0x01, 0xff, 0x93, 0xcf, 0xb4, 0x44, 0x14, 0x00, 0x5c, 0x88,
            0x86, 0xab, 0x00, 0x00, 0x06, 0x12, 0x0c, 0x09, 0xce, 0x12, 0x12, 0xff,
            0x7f, 0xcf, 0xb4, 0x34, 0x11, 0x50, 0x54, 0x87, 0x3b, 0xb1, 0x20, 0x00,
            0x06, 0x12, 0x12, 0xff, 0x7f, 0xcf, 0xb4, 0x54, 0x11, 0x50, 0x54, 0xad,
            0x8e, 0x33, 0x20, 0x00, 0x06, 0x12, 0x0c, 0x09, 0xce, 0x12, 0x12, 0xd6,
            0x7d, 0x80, 0x06, 0x12, 0x0f, 0xff, 0xd9,
        ];
        let open = || Ok(image::ImageReader::new(std::io::Cursor::new(JP2)));
        match decode_with_budgets(open, 1_000_000, 1_000_000) {
            DecodeAttempt::Decoded(image) => {
                assert_eq!((image.source_width, image.source_height), (8, 6));
                assert_eq!(&image.pixels[..4], &[200, 40, 10, 255]);
            }
            _ => panic!("a small jp2 must decode"),
        }
        // 48 px x 28 B/px is over a 1000-byte budget.
        assert!(matches!(
            decode_with_budgets(open, 1_000, 1_000_000),
            DecodeAttempt::Refused { width: 8, height: 6, .. }
        ));
        let path = std::env::temp_dir().join(format!("ocs-{}.jp2", std::process::id()));
        std::fs::write(&path, JP2).unwrap();
        assert_eq!(image::image_dimensions(&path).unwrap(), (8, 6));
        assert!(resolve_image(&path.to_string_lossy()).is_some());
        let _ = std::fs::remove_file(path);
    }

    /// The decoder is chosen by the file signature, not the name: the real
    /// LINZ sample decodes the same whatever it is called, from a path or
    /// from bytes.
    #[test]
    fn jpeg2000_is_detected_by_signature() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/raster/");
        let bytes = std::fs::read(format!("{dir}northland-03m-aerial.jp2")).unwrap();
        let tmp = std::env::temp_dir();
        let at = |image: &DecodedImage, x: usize, y: usize| {
            let i = (y * 8 + x) * 4;
            image.pixels[i..i + 4].to_vec()
        };
        for name in ["sig.jp2", "sig.dat", "sig.png", "sig"] {
            let path = tmp.join(format!("ocs-{}-{name}", std::process::id()));
            std::fs::write(&path, &bytes).unwrap();
            let attempt = decode_from_file(&path.to_string_lossy());
            let _ = std::fs::remove_file(&path);
            match attempt {
                DecodeAttempt::Decoded(image) => {
                    assert_eq!((image.source_width, image.source_height), (8, 8), "{name}");
                    assert_eq!(at(&image, 0, 0), [226, 237, 224, 255], "{name}");
                    assert_eq!(at(&image, 4, 4), [165, 183, 188, 255], "{name}");
                    assert_eq!(at(&image, 7, 7), [249, 249, 247, 255], "{name}");
                }
                _ => panic!("{name} must decode by signature"),
            }
        }
        assert!(matches!(decode_from_memory(&bytes), DecodeAttempt::Decoded(_)));
    }

    /// A real decode keeps the metadata-vs-buffer split: the stored buffer
    /// obeys the display cap while `source_*` keep the file's true pixel
    /// dimensions, and a decode over the decode budget is refused with its
    /// probed dimensions instead of allocating.
    #[test]
    fn decode_budgets_split_metadata_from_pixels() {
        let bytes = png_bytes(120, 80, 0x5a);
        let open = || Ok(image::ImageReader::new(std::io::Cursor::new(&bytes)));
        // Full tier: buffer and metadata agree.
        match decode_with_budgets(open, 1_000_000, 1_000_000) {
            DecodeAttempt::Decoded(image) => {
                assert_eq!((image.width, image.height), (120, 80));
                assert_eq!((image.source_width, image.source_height), (120, 80));
                assert_eq!(image.pixels.len(), 120 * 80 * 4);
            }
            _ => panic!("a small png must decode"),
        }
        // Display cap only: the buffer shrinks (aspect kept, ≤ cap), the
        // metadata does not — the sizing truth survives the reduction.
        match decode_with_budgets(open, 1_000_000, 3_000) {
            DecodeAttempt::Decoded(image) => {
                assert_eq!((image.source_width, image.source_height), (120, 80));
                assert!((image.width as u64) * image.height as u64 <= 3_000);
                assert!(image.width >= 1 && image.height >= 1);
                assert_eq!(
                    image.pixels.len(),
                    image.width as usize * image.height as usize * 4
                );
                assert!((image.width as f64 / image.height as f64 - 1.5).abs() < 0.1);
            }
            _ => panic!("a display-capped png must still decode"),
        }
        // Decode budget below the full RGBA size: refused, carrying the
        // probed dimensions — no allocation was needed to discover them.
        match decode_with_budgets(open, 1_000, 1_000_000) {
            DecodeAttempt::Refused { width, height, .. } => assert_eq!((width, height), (120, 80)),
            _ => panic!("an over-budget png must be refused"),
        }
    }

    /// Refusals flow through `decode_or_note` into the note queue once per
    /// distinct message, carrying the dimensions and the file name.
    #[test]
    fn refusals_are_noted_once_per_message() {
        let _ = take_decode_refusals();
        let refuse = || DecodeAttempt::Refused {
            width: 30000,
            height: 30000,
            need: 30000 * 30000 * 4,
        };
        assert!(decode_or_note(refuse(), "C:/gis/aerial.tif").is_none());
        assert!(decode_or_note(refuse(), "C:/gis/aerial.tif").is_none());
        let notes = take_decode_refusals();
        assert_eq!(notes.len(), 1, "duplicate messages collapse: {notes:?}");
        assert!(
            notes[0].contains("30000×30000"),
            "dimensions in: {}",
            notes[0]
        );
        assert!(
            notes[0].contains("aerial.tif"),
            "file name in: {}",
            notes[0]
        );
        assert!(
            take_decode_refusals().is_empty(),
            "the drain cleared the queue"
        );
    }

    fn ole_metafile() -> crate::scene::model::ole_pres::Picture {
        crate::scene::model::ole_pres::Picture::Emf(crate::scene::model::gdi::test_hairline_emf(
            None,
        ))
    }

    /// A metafile picture shown 250 pixels wide is drawn 250 pixels wide, not
    /// at the size used when the view is unknown and then reduced on screen.
    #[test]
    fn an_ole_metafile_is_drawn_at_the_size_it_shows() {
        let rect = [0.0, 0.0, 100.0, 100.0];
        let (shown, sharp) =
            ImageModel::from_ole_picture(&ole_metafile(), rect, 0.0, Some(0.4), None).unwrap();
        assert_eq!((shown.width, shown.height), (250, 250));
        assert!(!sharp);
        let (unknown, _) =
            ImageModel::from_ole_picture(&ole_metafile(), rect, 0.0, None, None).unwrap();
        assert_eq!((unknown.width, unknown.height), (1600, 1600));
    }

    /// Zoomed in past the whole picture's raster, the part in view is drawn
    /// again at screen resolution below it in the same texture, and the
    /// picture's triangles are split between the two.
    #[test]
    fn zoomed_in_an_ole_metafile_draws_the_view_again_at_screen_resolution() {
        let rect = [0.0, 0.0, 100.0, 100.0];
        let view = [40.0, 40.0, 50.0, 50.0];
        let (model, sharp) =
            ImageModel::from_ole_picture(&ole_metafile(), rect, 0.0, Some(0.01), Some(view))
                .unwrap();
        assert!(sharp, "the region in view is drawn sharper");
        // The whole picture at 1600, then 2 gap rows, then 10 units at
        // 100 pixels per unit.
        assert_eq!((model.width, model.height), (1600, 1600 + 2 + 1000));
        assert!(model.verts.len() > 6, "the quad is split around the region");
        let below_whole = model
            .verts
            .iter()
            .filter(|v| v.uv[1] > 1601.0 / 2602.0)
            .count();
        assert!(
            below_whole >= 3,
            "the region's triangles use the sharp raster"
        );
    }

    /// Stored pixels have no more to show: they are used as they are, at
    /// any zoom.
    #[test]
    fn an_ole_picture_of_stored_pixels_shows_as_it_is() {
        let picture = crate::scene::model::ole_pres::Picture::Pixels(vec![0; 4 * 30 * 20], 30, 20);
        let (model, sharp) = ImageModel::from_ole_picture(
            &picture,
            [0.0, 0.0, 30.0, 20.0],
            0.0,
            Some(0.001),
            Some([0.0, 0.0, 1.0, 1.0]),
        )
        .unwrap();
        assert_eq!((model.width, model.height), (30, 20));
        assert!(!sharp);
    }

    /// Two by two pixels of a W2D image, four bytes each in the order blue,
    /// green, red, alpha, rows from the top.
    const SHEET_PIXELS: [u8; 16] = [
        10, 20, 30, 255, 40, 50, 60, 255, //
        70, 80, 90, 255, 100, 110, 120, 255,
    ];

    /// A DWF underlay of a sheet 300 by 200 whose stream draws `parts`,
    /// placed at 1000,500 at twice its size.
    fn dwf_underlay(
        name: &str,
        parts: &[&[u8]],
    ) -> (
        document::entities::Underlay,
        document::objects::UnderlayDefinition,
    ) {
        let path = format!("memory://sheet-images-{name}.dwf");
        let package = super::super::underlay_vector::dwf_samples::package(parts);
        super::super::pdf_raster::register_source(&path, std::sync::Arc::new(package));
        let def = document::objects::UnderlayDefinition::dwf(&path, "Sheet");
        let mut underlay = document::entities::Underlay::new(document::entities::UnderlayType::Dwf);
        underlay.insertion_point = document::types::Vector3::new(1000.0, 500.0, 0.0);
        underlay.x_scale = 2.0;
        underlay.y_scale = 2.0;
        (underlay, def)
    }

    /// The image block of `SHEET_PIXELS` over the box 100,50 to 200,150 of
    /// the sheet.
    fn sheet_picture() -> Vec<u8> {
        super::super::underlay_vector::dwf_samples::image(
            0x0007,
            [2, 2],
            [100, 50],
            [100, 100],
            &SHEET_PIXELS,
        )
    }

    #[test]
    fn a_dwf_underlay_shows_the_images_of_its_sheet() {
        let (underlay, def) = dwf_underlay("shown", &[&sheet_picture()]);

        let model =
            ImageModel::from_underlay(&underlay, &def, [1.0; 4], None).expect("the sheet's image");

        assert_eq!((model.width, model.height), (2, 2));
        assert_eq!(
            model.pixels.as_slice(),
            [
                30, 20, 10, 255, 60, 50, 40, 255, //
                90, 80, 70, 255, 120, 110, 100, 255,
            ]
        );
        assert_eq!(model.corners[0], [1200.0, 600.0, 0.0]);
        assert_eq!(model.corners[2], [1400.0, 800.0, 0.0]);
        assert_eq!(model.verts.len(), 6, "the whole picture");
        assert_eq!(model.opacity, 1.0);
    }

    #[test]
    fn a_dwf_underlay_without_images_has_no_raster() {
        let line = super::super::underlay_vector::dwf_samples::line([10, 10], [50, 0]);
        let (underlay, def) = dwf_underlay("none", &[&line]);

        assert!(ImageModel::from_underlay(&underlay, &def, [1.0; 4], None).is_none());
    }

    #[test]
    fn a_sheets_images_keep_their_pixels_whatever_the_underlays_settings() {
        // Fade, contrast, monochrome and the background adjustment are for
        // the sheet's lines, fills and text.
        let (mut underlay, def) = dwf_underlay("settings", &[&sheet_picture()]);
        let plain = ImageModel::from_underlay(&underlay, &def, [0.0, 0.0, 0.0, 1.0], None)
            .expect("the sheet's image");
        underlay.fade = 40;
        underlay.contrast = 30;
        underlay.flags |= document::entities::UnderlayDisplayFlags::MONOCHROME
            | document::entities::UnderlayDisplayFlags::ADJUST_FOR_BACKGROUND;

        let model = ImageModel::from_underlay(&underlay, &def, [0.0, 0.0, 0.0, 1.0], None)
            .expect("the sheet's image");

        assert_eq!(model.pixels, plain.pixels);
        assert_eq!(model.opacity, 1.0);
    }

    #[test]
    fn a_sheets_images_stay_inside_the_underlays_clip() {
        // The clip ends halfway across the image, at 150 of the sheet.
        let (mut underlay, def) = dwf_underlay("clip", &[&sheet_picture()]);
        underlay.flags |= document::entities::UnderlayDisplayFlags::CLIPPING;
        underlay.clip_boundary_vertices = vec![
            document::types::Vector2::new(0.0, 0.0),
            document::types::Vector2::new(150.0, 200.0),
        ];

        let model =
            ImageModel::from_underlay(&underlay, &def, [1.0; 4], None).expect("the sheet's image");

        assert!(!model.verts.is_empty());
        for vertex in &model.verts {
            assert!(
                (1200.0..=1300.0).contains(&vertex.pos[0])
                    && (600.0..=800.0).contains(&vertex.pos[1]),
                "{:?}",
                vertex.pos
            );
            assert!((0.0..=0.5).contains(&vertex.uv[0]), "{:?}", vertex.uv);
        }
        let right = model.verts.iter().map(|v| v.pos[0]).fold(0.0, f32::max);
        assert_eq!(right, 1300.0, "the picture reaches the clip");
    }

    #[test]
    fn a_clip_away_from_the_images_leaves_no_raster() {
        let (mut underlay, def) = dwf_underlay("clip-away", &[&sheet_picture()]);
        underlay.flags |= document::entities::UnderlayDisplayFlags::CLIPPING;
        underlay.clip_boundary_vertices = vec![
            document::types::Vector2::new(0.0, 0.0),
            document::types::Vector2::new(50.0, 40.0),
        ];

        assert!(ImageModel::from_underlay(&underlay, &def, [1.0; 4], None).is_none());
    }

    #[test]
    fn images_apart_are_one_raster_over_the_box_that_holds_them() {
        // Two pictures of ten units to the pixel, 60 units apart.
        let image = super::super::underlay_vector::dwf_samples::image;
        let (underlay, def) = dwf_underlay(
            "apart",
            &[
                &image(0x0007, [2, 2], [20, 20], [20, 20], &SHEET_PIXELS),
                &image(0x0007, [2, 2], [60, -20], [20, 20], &SHEET_PIXELS),
            ],
        );

        let model =
            ImageModel::from_underlay(&underlay, &def, [1.0; 4], None).expect("the sheet's images");

        assert_eq!((model.width, model.height), (10, 2));
        assert_eq!(model.corners[0], [1040.0, 540.0, 0.0]);
        assert_eq!(model.corners[2], [1240.0, 580.0, 0.0]);
        let top: Vec<u8> = model.pixels[..40].as_chunks::<4>().0.iter().map(|p| p[3]).collect();
        assert_eq!(
            top,
            [255, 255, 0, 0, 0, 0, 0, 0, 255, 255],
            "clear between the two"
        );
        assert_eq!(model.pixels[..4], [30, 20, 10, 255]);
        assert_eq!(model.pixels[32..36], [30, 20, 10, 255]);
    }

    /// A picture 4000 pixels by 2 over the box 0,100 to 300,101: more pixels
    /// along its side than a raster is shown with.
    fn long_picture() -> Vec<u8> {
        super::super::underlay_vector::dwf_samples::image(
            0x0006,
            [4000, 2],
            [0, 100],
            [300, 1],
            &[90; 4000 * 2 * 3],
        )
    }

    #[test]
    fn an_image_with_more_pixels_than_are_shown_is_reduced() {
        let (underlay, def) = dwf_underlay("reduced", &[&long_picture()]);

        let model =
            ImageModel::from_underlay(&underlay, &def, [1.0; 4], None).expect("the sheet's image");

        assert_eq!(
            model.width as f64,
            crate::scene::model::underlay_vector::RASTER_SIDE
        );
    }

    #[test]
    fn zoomed_in_on_a_reduced_image_the_view_is_drawn_again_from_its_pixels() {
        let (underlay, def) = dwf_underlay("zoomed", &[&long_picture()]);
        // A view of a sixth of the picture, 2000 pixels across.
        let view = [1000.0, 690.0, 1100.0, 710.0];

        let (model, sharp) =
            ImageModel::from_underlay_in_view(&underlay, &def, [1.0; 4], Some(0.05), Some(view))
                .expect("the sheet's image");

        assert!(sharp, "the part in view is drawn again");
        let whole = ImageModel::from_underlay(&underlay, &def, [1.0; 4], None).unwrap();
        assert!(model.height > whole.height, "the two share one texture");
        assert_eq!(model.corners, whole.corners, "at the same place");
    }

    #[test]
    fn a_plot_takes_an_image_whole_at_its_own_size() {
        let (underlay, def) = dwf_underlay("printed", &[&long_picture()]);

        let model = ImageModel::from_underlay_for_print(&underlay, &def, [1.0; 4])
            .expect("the sheet's image");

        assert_eq!((model.width, model.height), (4000, 2));
        assert_eq!(model.verts.len(), 6, "one picture, whole");
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod viewport_raster_tests;
