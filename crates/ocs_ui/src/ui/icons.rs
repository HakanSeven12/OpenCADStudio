//! Shared SVG rendering for monochrome UI chrome and multi-colour tool icons.
//!
//! Dropdown carets and the undo/redo controls used to be drawn as Unicode
//! glyphs (`▾`, `▲`, `↶`, `↷`). Those depend on the active text font carrying
//! the glyph: on desktop the system fallback fonts supply them, but the web
//! build bundles only Fira Sans, which lacks them, so they rendered as empty
//! boxes. Drawing them from SVG instead makes the chrome font-independent.

use std::cell::RefCell;

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::svg::{self as core_svg, Renderer as _};
use iced::advanced::widget::{Tree, Widget};
use iced::widget::{container, svg, Space};
use iced::{Color, ContentFit, Element, Length, Point, Radians, Rectangle, Renderer, Size, Theme};
use rustc_hash::FxHashMap;

use crate::ui::style::common::{accessible_accent, wcag_contrast};
use crate::ui::style::ribbon_metrics as metrics;

pub use crate::icon_assets::*;

// ── 16 px / 32 px artwork ──────────────────────────────────────────────────

// `ICON_PAIRS`: every `(assets/icons/<p>, assets/icons/32/<p>)`, written by
// build.rs.
include!(concat!(env!("OUT_DIR"), "/icon_pairs.rs"));

// `ICON_NAMES`: every 16 px icon as `(name, bytes)`, the name being its
// path below `assets/icons` without `.svg`, sorted; written by build.rs.
include!(concat!(env!("OUT_DIR"), "/icon_names.rs"));

/// The 16 px drawing of the built-in icon `name` (`draw/line`), for a
/// customization file's pictures. Also found: by its file name alone when
/// no other icon has it (`gc_horizontal`, `constrain/gc_horizontal` from
/// another folder), and by the ID another CAD program's file uses for it
/// (see `other_ids`).
pub fn builtin_icon(name: &str) -> Option<&'static [u8]> {
    find_icon(name, icon_named)
}

/// What `find` has for the icon `name` stands for: by its path, a path it
/// had before it was renamed, another program's ID for it, else its file
/// name alone, in whatever folder it now is.
fn find_icon<T>(name: &str, find: impl Fn(&str) -> Option<T>) -> Option<T> {
    let name = name.trim().trim_end_matches(".svg");
    let leaf = name.rsplit('/').next().unwrap_or(name);
    find(name)
        .or_else(|| lookup(RENAMED, name).and_then(&find))
        .or_else(|| lookup(other_ids::OTHER_IDS, name).and_then(&find))
        .or_else(|| lookup(ICON_LEAVES, leaf).and_then(&find))
}

/// The path below `assets/icons` of the built-in icon `name` stands for
/// (`ui/folder_open` for `folder_open`), as [`builtin_icon`] finds it.
pub fn icon_path(name: &str) -> Option<&'static str> {
    find_icon(name, |name| {
        ICON_NAMES
            .binary_search_by(|(known, _)| (*known).cmp(name))
            .ok()
            .map(|index| ICON_NAMES[index].0)
    })
}

/// The shortest name that finds the built-in icon at path `name`: its
/// file name alone when that finds it (`folder_open` for
/// `ui/folder_open`), else the path.
pub fn short_icon_name(name: &str) -> &str {
    let leaf = name.rsplit('/').next().unwrap_or(name);
    if leaf != name && icon_path(leaf) == Some(name) {
        leaf
    } else {
        name
    }
}

/// The icon at path `name` below `assets/icons`, exactly, or one drawn in
/// code by its name here.
fn icon_named(name: &str) -> Option<&'static [u8]> {
    lookup(ICON_NAMES, name).or_else(|| {
        IN_CODE
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, draw)| draw())
    })
}

/// Icons renamed so that every icon's file name is its own, by the path
/// they had: a customization file written before still finds them.
/// Sorted by the old path (the lookup searches it).
static RENAMED: &[(&str, &str)] = &[
    ("blocks/save", "blocks/block_save"),
    ("civil/intersection", "civil/civil_intersection"),
    ("civil/parcel/collapse", "civil/parcel/parcel_collapse"),
    ("civil/parcel/create", "civil/parcel/parcel_create"),
    ("civil/parcel/redo", "civil/parcel/parcel_redo"),
    ("civil/parcel/undo", "civil/parcel/parcel_undo"),
    ("civil/parcel/union", "civil/parcel/parcel_union"),
    ("civil/points/angle", "civil/points/point_angle"),
    ("civil/points/auto", "civil/points/point_auto"),
    ("civil/points/divide", "civil/points/point_divide"),
    ("civil/points/grid", "civil/points/point_grid"),
    ("civil/points/group", "civil/points/point_group"),
    ("civil/points/measure", "civil/points/point_measure"),
    ("civil/surfaces/corridor", "civil/surfaces/terrain_corridor"),
    ("civil/surfaces/create", "civil/surfaces/terrain_create"),
    ("mesh/box", "mesh/mesh_box"),
    ("mesh/cone", "mesh/mesh_cone"),
    ("mesh/cylinder", "mesh/mesh_cylinder"),
    ("mesh/extrude", "mesh/mesh_extrude"),
    ("mesh/pyramid", "mesh/mesh_pyramid"),
    ("mesh/sphere", "mesh/mesh_sphere"),
    ("mesh/torus", "mesh/mesh_torus"),
    ("mesh/wedge", "mesh/mesh_wedge"),
    ("model/chamfer", "model/solid_chamfer"),
    ("model/check", "model/solid_check"),
    ("model/fillet", "model/solid_fillet"),
    ("osnap/grid", "osnap/snap_grid"),
    ("quickcalc/copy", "quickcalc/calc_copy"),
    ("status/ortho", "status/status_ortho"),
    ("status/transparency", "status/status_transparency"),
    ("surface/blend", "surface/surface_blend"),
    ("surface/extend", "surface/surface_extend"),
    ("surface/fillet", "surface/surface_fillet"),
    ("surface/offset", "surface/surface_offset"),
    ("surface/trim", "surface/surface_trim"),
    ("ui/copy", "ui/clipboard_copy"),
    ("ui/move", "ui/drag_move"),
];

/// Draws an icon and gives its bytes.
type DrawnIcon = fn() -> &'static [u8];

/// The icons drawn in code rather than kept as files, by the name a
/// customization file gives them.
const IN_CODE: [(&str, DrawnIcon); 1] = [("osnap_from", crate::icon_assets::from_icon)];

/// The value for `key` in a table sorted by key.
fn lookup<T: Copy>(table: &[(&str, T)], key: &str) -> Option<T> {
    table
        .binary_search_by(|(known, _)| (*known).cmp(key))
        .ok()
        .and_then(|index| table.get(index))
        .map(|(_, value)| *value)
}

/// The name of the built-in icon drawn by `bytes`, if it is one.
pub fn builtin_icon_name(bytes: &[u8]) -> Option<&'static str> {
    ICON_NAMES
        .iter()
        .find(|(_, known)| *known == bytes)
        .map(|(name, _)| *name)
        .or_else(|| {
            IN_CODE
                .iter()
                .find(|(_, draw)| draw() == bytes)
                .map(|(name, _)| *name)
        })
}

/// The 32 px drawing of the icon whose 16 px drawing is `bytes`, if it has
/// one.
///
/// The pairs are keyed by content, not by address: the same file included
/// from two places need not have one address. A per-thread cache on
/// `(address, length)` sits in front so a frame never hashes file contents.
fn large_art(bytes: &'static [u8]) -> Option<&'static [u8]> {
    /// `(address, length)` of the 16 px bytes → their 32 px partner.
    type ByAddress = FxHashMap<(usize, usize), Option<&'static [u8]>>;
    static BY_CONTENT: std::sync::OnceLock<FxHashMap<&'static [u8], &'static [u8]>> =
        std::sync::OnceLock::new();
    thread_local! {
        static BY_ADDRESS: RefCell<ByAddress> = RefCell::new(FxHashMap::default());
    }
    let key = (bytes.as_ptr() as usize, bytes.len());
    if let Some(hit) = BY_ADDRESS.with(|cache| cache.borrow().get(&key).copied()) {
        return hit;
    }
    let found = BY_CONTENT
        .get_or_init(|| {
            let mut map = FxHashMap::default();
            // Identical 16 px files keep the first partner in path order.
            for &(small, large) in ICON_PAIRS {
                map.entry(small).or_insert(large);
            }
            map
        })
        .get(bytes)
        .copied();
    BY_ADDRESS.with(|cache| cache.borrow_mut().insert(key, found));
    found
}

/// The artwork to draw an icon from at `size` logical px: the 32 px drawing
/// from [`metrics::LARGE_ART_MIN`] up when there is one, otherwise `bytes`.
/// The line weight does not depend on the choice: fitting caps every icon's
/// lines at the ribbon's weight (see [`ribbon_weight`]).
pub fn art_for(bytes: &'static [u8], size: f32) -> &'static [u8] {
    if size >= metrics::LARGE_ART_MIN {
        large_art(bytes).unwrap_or(bytes)
    } else {
        bytes
    }
}

// ── Sharp rendering of pixel-grid art ─────────────────────────────────────

mod grid;
mod other_ids;

/// How many physical px wide an icon `size` logical px wide is drawn.
fn physical_pixels(size: f32) -> u32 {
    (size * pixel_scale()).round().max(1.0) as u32
}

/// The line weight of the ribbon's icons at the screen's scale, in physical
/// px. No icon is fitted with thicker lines, so a slot between the drawn
/// sizes (the dock rail's 20 px, a panel button's 22 px) never looks
/// heavier than the ribbon next to it.
fn ribbon_weight() -> u32 {
    grid::line_weight(f64::from(pixel_scale()))
}

/// The handle of `bytes` drawn `fit.0` physical px wide with lines of at
/// most `fit.1` px (`None`: at the art's own size), fitted and sharpened
/// when it is pixel-grid art.
fn grid_handle(bytes: &'static [u8], fit: Option<(u32, u32)>) -> svg::Handle {
    match grid_svg(bytes, fit) {
        Some(sharp) => svg::Handle::from_memory(sharp),
        None => svg::Handle::from_memory(bytes),
    }
}

/// Pixel-grid art fitted to `fit.0` physical px with lines of at most
/// `fit.1` px (see [`grid::fit`]) when that is not its own size, then
/// sharpened (see [`sharpen_text`]). `None` for any other SVG.
fn grid_svg(source: &[u8], fit: Option<(u32, u32)>) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(source).ok()?;
    let art = grid::art_size(text)?;
    let fitted = match fit {
        Some((pixels, cap)) if pixels != art => grid::fit(text, art, pixels, cap).or_else(|| {
            static WARNED: std::sync::atomic::AtomicBool =
                std::sync::atomic::AtomicBool::new(false);
            if !WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                log::warn!("icon art could not be fitted to {pixels} px; drawing it scaled");
            }
            None
        }),
        _ => None,
    };
    Some(sharpen_text(fitted.as_deref().unwrap_or(text)).into_bytes())
}

/// [`sharpen_text`] on any SVG: `None` unless it is pixel-grid art.
#[cfg(test)]
fn sharpen_grid_svg(source: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(source).ok()?;
    grid::art_size(text)?;
    Some(sharpen_text(text).into_bytes())
}

/// Pixel-grid icon art rewritten so it reads sharp at small sizes, without
/// touching its geometry:
///
/// - Stroked lines that only run horizontally and vertically are drawn
///   without anti-aliasing (`shape-rendering="crispEdges"`). They already
///   sit on the pixel grid, so this changes nothing for solid lines, but it
///   keeps a dotted line dotted: dashes that start half a pixel off the grid
///   would otherwise smear into a solid grey line.
/// - Everything else — diagonals, curves and filled shapes — stays
///   anti-aliased but is drawn twice, which turns a pixel's coverage `a`
///   into `1 - (1 - a)²`: edge pixels come out nearly as bright as the
///   line itself instead of fading into faint grey dots, while diagonals
///   and curves stay smooth. (Without anti-aliasing, diagonals turn into
///   visible staircases, curves get gaps and tiny arrowheads disappear.)
///
/// Masks and clip paths are left as they are, and so is any path with its
/// own opacity.
fn sharpen_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3 / 2);
    // Inside a <mask> or <clipPath>.
    let mut hidden = 0usize;
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let after = &rest[open..];
        let Some(close) = after.find('>').map(|i| i + 1) else {
            out.push_str(after);
            rest = "";
            break;
        };
        let tag = &after[..close];
        let self_closing = tag.ends_with("/>");
        if tag.starts_with("<mask") || tag.starts_with("<clipPath") {
            hidden += usize::from(!self_closing);
            out.push_str(tag);
        } else if tag.starts_with("</mask") || tag.starts_with("</clipPath") {
            hidden = hidden.saturating_sub(1);
            out.push_str(tag);
        } else if hidden == 0 && self_closing && tag.starts_with("<path") {
            sharpen_path(tag, &mut out);
        } else {
            out.push_str(tag);
        }
        rest = &after[close..];
    }
    out.push_str(rest);
    out
}

/// One self-closing `<path …/>` of [`sharpen_text`].
fn sharpen_path(tag: &str, out: &mut String) {
    let attr = |name: &str| {
        let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
        Some(&tag[start..start + tag[start..].find('"')?])
    };
    if attr("opacity").is_some()
        || attr("fill-opacity").is_some()
        || attr("stroke-opacity").is_some()
        || attr("shape-rendering").is_some()
    {
        out.push_str(tag);
        return;
    }
    let stroked =
        attr("stroke").is_some_and(|stroke| stroke != "none") && attr("fill") == Some("none");
    if stroked && attr("d").is_some_and(only_horizontal_and_vertical) {
        out.push_str(r#"<path shape-rendering="crispEdges""#);
        out.push_str(&tag["<path".len()..]);
    } else {
        out.push_str(tag);
        out.push_str(tag);
    }
}

/// Whether path data `d` holds only horizontal and vertical lines. Anything
/// it cannot read counts as no.
fn only_horizontal_and_vertical(d: &str) -> bool {
    use svgtypes::SimplePathSegment as Seg;
    let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
    let straight = |a: (f64, f64), b: (f64, f64)| a.0 == b.0 || a.1 == b.1;
    for segment in svgtypes::SimplifyingPathParser::from(d) {
        match segment {
            Ok(Seg::MoveTo { x, y }) => {
                at = (x, y);
                start = at;
            }
            Ok(Seg::LineTo { x, y }) => {
                if !straight(at, (x, y)) {
                    return false;
                }
                at = (x, y);
            }
            Ok(Seg::ClosePath) => {
                if !straight(at, start) {
                    return false;
                }
                at = start;
            }
            _ => return false,
        }
    }
    true
}

// Tool SVGs share a small source palette. These colours are semantic rather
// than literal: cyan is the accent, pale grey is foreground, yellow is warning,
// and so on. `SemanticIcon` resolves those roles from Iced's active extended
// palette at draw time, retaining the artwork's multiple colours across themes.
const SEMANTIC_CACHE_LIMIT: usize = 2048;

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct SemanticCacheKey {
    address: usize,
    length: usize,
    palette: [[u8; 4]; 6],
    /// Physical px the art is fitted to.
    pixels: u32,
    /// The most px a line may be (see [`ribbon_weight`]).
    cap: u32,
    /// Accents as the theme has them ([`crate::ui::style::readable::exact_icon_accents`]).
    exact: bool,
}

thread_local! {
    static SEMANTIC_CACHE: RefCell<FxHashMap<SemanticCacheKey, svg::Handle>> =
        RefCell::new(FxHashMap::default());
}

// Per-thread cache of `svg::Handle`s keyed by the bytes'
// `(address, length)`. See the doc comment on [`themed_handle`]
// below for the cache key rationale, the sub-slice guard, the
// mirror of `SemanticCacheKey`, and the threading choice.
#[derive(Default)]
struct ThemedCache {
    mru: [Option<((usize, usize), svg::Handle)>; 2],
    map: FxHashMap<(usize, usize), svg::Handle>,
}

thread_local! {
    static THEMED_CACHE: RefCell<ThemedCache> =
        RefCell::new(ThemedCache::default());
}

/// Look up (or build and cache) the `svg::Handle` for a `&'static [u8]`
/// passed to a `themed*` function. This is the single source of
/// truth for the per-`bytes` handle in the `themed` icon family —
/// the 9 `themed*` functions all go through here, so the 22
/// `themed*` call sites (and the 113 total `icons::themed`
/// references) share one entry per artwork.
///
/// **Cache key: `(address, length)`.** Every `include_bytes!`
/// produces a unique `&'static` slice, and the address is stable
/// for the program's lifetime. Including the length guards against
/// any future call site that passes a sub-slice of a static
/// (e.g. `&BYTES[1..]`), which would otherwise alias the wrong
/// handle. Mirrors the proven `SemanticCacheKey` belt-and-braces
/// pattern above.
///
/// **`themed` vs `semantic` — why the simpler key is correct.**
/// The `semantic` family bakes the palette into the SVG
/// (recolours the artwork per theme role), so its cache key
/// includes the palette. The `themed` family reads its colour
/// from an Iced style closure at draw time, so the handle
/// depends only on the bytes — a single entry per artwork is
/// correct and shared across all themes.
///
/// **Threading.** The cache is `thread_local!` because `svg::Handle`
/// is not `Sync`. The set of `&'static [u8]` art is fixed at
/// compile time (~25-30 `include_bytes!` entries), so the cache
/// is bounded by construction and needs no eviction. Per-frame
/// cost: 9 ns/iter warm, 26 ns/iter cold (release profile, see
/// `themed_cache_speedup_over_uncached_handle_creation`).
///
/// **No borrow held during handle construction.** The cache is
/// read (immutable `borrow`), the `Ref` is dropped, and only then
/// is `svg::Handle::from_memory` invoked. The result is then
/// inserted under a fresh `borrow_mut`. This is defensive: a
/// re-entrant call into `themed*` during SVG parsing cannot
/// trigger a `RefCell` panic on the second `borrow_mut`, because
/// no `borrow_mut` is held while parsing runs. (The same
/// `thread_local!` + `RefCell` shape is used by `SEMANTIC_CACHE`.)
#[inline]
#[doc(hidden)]
pub fn themed_handle(bytes: &'static [u8]) -> svg::Handle {
    let key = (bytes.as_ptr() as usize, bytes.len());
    let hit = THEMED_CACHE.with(|cache| {
        let mut c = cache.borrow_mut();
        if let Some((k, ref handle)) = c.mru[0] {
            if k == key {
                return Some(handle.clone());
            }
        }
        if let Some(second) = c.mru[1].take_if(|(k, _)| *k == key) {
            let handle = second.1.clone();
            c.mru[1] = c.mru[0].replace(second);
            return Some(handle);
        }
        if let Some(handle) = c.map.get(&key) {
            let handle = handle.clone();
            c.mru[1] = c.mru[0].take();
            c.mru[0] = Some((key, handle.clone()));
            return Some(handle);
        }
        None
    });
    if let Some(handle) = hit {
        return handle;
    }

    // Miss: build the handle with no cache borrow held, then insert.
    let handle = grid_handle(bytes, None);
    THEMED_CACHE.with(|cache| {
        let mut c = cache.borrow_mut();
        c.mru[1] = c.mru[0].take();
        c.mru[0] = Some((key, handle.clone()));
        c.map.insert(key, handle.clone());
    });
    handle
}

#[derive(Clone, Copy)]
struct SemanticColors {
    background: [u8; 7],
    text: [u8; 7],
    primary_weak: [u8; 7],
    primary: [u8; 7],
    primary_strong: [u8; 7],
    secondary_weak: [u8; 7],
    secondary: [u8; 7],
    secondary_strong: [u8; 7],
    success_weak: [u8; 7],
    success: [u8; 7],
    warning: [u8; 7],
    /// A burning lamp: yellow in every theme, also where the theme's own
    /// warning colour is another one (#5908).
    lamp: [u8; 7],
    warning_strong: [u8; 7],
    danger_weak: [u8; 7],
    danger: [u8; 7],
}

impl SemanticColors {
    fn from_theme(theme: &Theme) -> Self {
        let palette = theme.palette();
        // The accents an icon is drawn in keep the theme's hue but are
        // pushed towards the text until they read on the ribbon.
        let accent =
            |color: Color| color_hex(crate::ui::style::readable::icon_accent(color, theme));
        Self {
            background: color_hex(palette.background.strong.color),
            text: color_hex(palette.background.base.text),
            primary_weak: color_hex(palette.primary.weak.color),
            primary: accent(palette.primary.base.color),
            primary_strong: color_hex(palette.primary.strong.color),
            secondary_weak: color_hex(palette.secondary.weak.color),
            secondary: color_hex(palette.secondary.base.color),
            secondary_strong: color_hex(palette.secondary.strong.color),
            success_weak: color_hex(palette.success.weak.color),
            success: accent(palette.success.base.color),
            warning: accent(palette.warning.base.color),
            lamp: accent(iced::color!(0xffd54a)),
            warning_strong: color_hex(palette.warning.strong.color),
            danger_weak: color_hex(palette.danger.weak.color),
            danger: accent(palette.danger.base.color),
        }
    }
}

/// Picks one colour from the theme for a whole icon.
type Tint<'a> = Box<dyn Fn(&Theme) -> Color + 'a>;

struct SemanticIcon<'a> {
    bytes: &'static [u8],
    size: f32,
    opacity: f32,
    /// One colour for the whole icon instead of its semantic colours.
    tint: Option<Tint<'a>>,
}

impl<M> Widget<M, Theme, Renderer> for SemanticIcon<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.size), Length::Fixed(self.size))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Length::Fixed(self.size), Length::Fixed(self.size))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: iced::advanced::mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let pixels = physical_pixels(self.size);
        let handle = match self.tint {
            Some(_) => tinted_handle(self.bytes, pixels),
            None => semantic_handle(self.bytes, theme, pixels),
        };
        let measured = renderer.measure_svg(&handle);
        if measured.width == 0 || measured.height == 0 {
            return;
        }

        // The icon keeps its own square, centred, when a stretched button
        // lays it out wider. The square is a whole number of physical pixels
        // and its corner sits on a physical pixel, so pixel-grid art is
        // drawn 1:1 at 100 % and exactly 2x at 200 %.
        let laid = layout.bounds();
        let bounds = physical_square(laid.center_x(), laid.center_y(), self.size);
        let svg = core_svg::Svg {
            handle,
            color: self.tint.as_ref().map(|tint| tint(theme)),
            rotation: Radians(0.0),
            opacity: self.opacity * crate::ui::style::chrome::opacity(theme),
        };
        let drawn = if measured.width == measured.height {
            // `ContentFit::Contain` could shrink a square by a fraction of
            // a pixel; a square image fills the square exactly.
            bounds
        } else {
            let image_size = Size::new(measured.width as f32, measured.height as f32);
            let fitted = ContentFit::Contain.fit(image_size, bounds.size());
            Rectangle::new(
                Point::new(
                    on_physical_pixel(bounds.center_x() - fitted.width / 2.0),
                    on_physical_pixel(bounds.center_y() - fitted.height / 2.0),
                ),
                fitted,
            )
        };

        renderer.draw_svg(svg, drawn, bounds);
    }
}

// ── Application logo ──────────────────────────────────────────────────────

/// The logo's letters alone: its four letter shapes, without the
/// background, the crosshair and the corner stripes.
fn logo_letters() -> &'static [u8] {
    static LETTERS: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    LETTERS.get_or_init(|| {
        let source = String::from_utf8_lossy(LOGO);
        let paths: String = source
            .split("<path")
            .skip(1)
            .map(|rest| format!("<path{}/>", &rest[..rest.find("/>").unwrap_or(rest.len())]))
            .collect();
        format!(
            r#"<svg width="724" height="292" viewBox="110 192 724 292" fill="none" xmlns="http://www.w3.org/2000/svg">{paths}</svg>"#
        )
        .into_bytes()
    })
}

/// The logo in the theme's colours: blue to the accent, white to the text
/// colour, the background to the chrome's `page` tone and its shadow
/// stripe to a deeper one.
fn recolor_logo(source: &[u8], theme: &Theme) -> Vec<u8> {
    let hex = |color: Color| {
        let [r, g, b, _] = color.into_rgba8();
        format!("#{r:02x}{g:02x}{b:02x}")
    };
    let background = theme.palette().background.base;
    let accent = hex(theme.palette().primary.base.color);
    let text = hex(background.text);
    let page = hex(crate::ui::style::chrome::page(theme));
    let shadow = hex(crate::ui::style::chrome::mix(
        background.color,
        background.text,
        -0.2,
    ));
    let map: [(&str, &str); 6] = [
        ("#327DE8", &accent),
        ("#337CE5", &accent),
        ("#F7F7F8", &text),
        ("\"white\"", &format!("\"{text}\"")),
        ("#1C2430", &page),
        ("#141D26", &shadow),
    ];
    let mut svg = String::from_utf8_lossy(source).into_owned();
    for (from, to) in map {
        svg = svg.replace(from, to);
    }
    svg.into_bytes()
}

/// The recoloured logo per (letters only, theme colours).
type LogoCache = FxHashMap<(bool, [[u8; 4]; 6]), svg::Handle>;

thread_local! {
    static LOGO_CACHE: RefCell<LogoCache> = RefCell::new(FxHashMap::default());
}

fn logo_handle(letters: bool, theme: &Theme) -> svg::Handle {
    let key = (letters, palette_key(theme));
    LOGO_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(handle) = cache.get(&key) {
            return handle.clone();
        }
        let source = if letters { logo_letters() } else { LOGO };
        let handle = svg::Handle::from_memory(recolor_logo(source, theme));
        if cache.len() >= 8 {
            cache.clear();
        }
        cache.insert(key, handle.clone());
        handle
    })
}

struct Logo {
    letters: bool,
    width: f32,
    height: f32,
}

impl<M> Widget<M, Theme, Renderer> for Logo {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.width), Length::Fixed(self.height))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(
            limits,
            Length::Fixed(self.width),
            Length::Fixed(self.height),
        )
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: iced::advanced::mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let handle = logo_handle(self.letters, theme);
        let measured = renderer.measure_svg(&handle);
        if measured.width == 0 || measured.height == 0 {
            return;
        }
        let bounds = layout.bounds();
        let fitted = ContentFit::Contain.fit(
            Size::new(measured.width as f32, measured.height as f32),
            bounds.size(),
        );
        let position = Point::new(
            bounds.center_x() - fitted.width / 2.0,
            bounds.center_y() - fitted.height / 2.0,
        );
        renderer.draw_svg(
            core_svg::Svg {
                handle,
                color: None,
                rotation: Radians(0.0),
                opacity: 1.0,
            },
            Rectangle::new(position, fitted),
            bounds,
        );
    }
}

/// The application logo in the theme's colours, `width` × `height`; with
/// `letters` only its letters.
pub fn logo<'a, M: 'a>(letters: bool, width: f32, height: f32) -> Element<'a, M> {
    Element::new(Logo {
        letters,
        width,
        height,
    })
}

/// Render a multi-colour tool icon using semantic colours from the active theme.
pub fn semantic<'a, M: 'a>(bytes: &'static [u8], size: f32) -> Element<'a, M> {
    if let Some(own) = super::user_commands::element(bytes, size, 1.0) {
        return own;
    }
    Element::new(SemanticIcon {
        bytes: art_for(bytes, size),
        size,
        opacity: 1.0,
        tint: None,
    })
}

/// [`semantic`] for a canvas frame: the icon in its semantic colours,
/// drawn `size` × `size`.
pub fn semantic_svg(bytes: &'static [u8], theme: &Theme, size: f32) -> core_svg::Svg {
    core_svg::Svg {
        handle: semantic_handle(art_for(bytes, size), theme, physical_pixels(size)),
        color: None,
        rotation: Radians(0.0),
        opacity: 1.0,
    }
}

/// [`semantic`] faded like disabled menu text.
pub fn semantic_disabled<'a, M: 'a>(bytes: &'static [u8], size: f32) -> Element<'a, M> {
    if let Some(own) = super::user_commands::element(bytes, size, 0.42) {
        return own;
    }
    Element::new(SemanticIcon {
        bytes: art_for(bytes, size),
        size,
        opacity: 0.42,
        tint: None,
    })
}

/// A tool icon in its semantic colours, `size` × `size`, drawn as its file
/// is: the whole canvas fits the box and the lines keep their own width.
pub fn tool<'a, M: 'a>(bytes: &'static [u8], size: f32) -> Element<'a, M> {
    semantic(bytes, size)
}

/// [`tool`] faded like disabled menu text.
pub fn tool_disabled<'a, M: 'a>(bytes: &'static [u8], size: f32) -> Element<'a, M> {
    semantic_disabled(bytes, size)
}

/// A chrome icon in the theme's text colour, drawn like [`tool`].
pub fn chrome<'a, M: 'a>(bytes: &'static [u8], size: f32) -> Element<'a, M> {
    Element::new(SemanticIcon {
        bytes: art_for(bytes, size),
        size,
        opacity: 1.0,
        tint: Some(Box::new(|theme: &Theme| {
            theme.palette().background.base.text
        })),
    })
}

/// [`chrome`] faded like disabled menu text.
pub fn chrome_disabled<'a, M: 'a>(bytes: &'static [u8], size: f32) -> Element<'a, M> {
    Element::new(SemanticIcon {
        bytes: art_for(bytes, size),
        size,
        opacity: 0.42,
        tint: Some(Box::new(|theme: &Theme| {
            theme.palette().background.base.text
        })),
    })
}

/// A one-colour icon `size` × `size` in the colour `color` picks from the
/// theme, drawn like [`chrome`]: its art chosen and fitted for the physical
/// size, on whole physical pixels.
pub fn tinted<'a, M: 'a>(
    bytes: &'static [u8],
    size: f32,
    color: impl Fn(&Theme) -> Color + 'a,
) -> Element<'a, M> {
    tinted_faded(bytes, size, 1.0, color)
}

/// [`tinted`] at `opacity`. The fade goes through the opacity: a tint only
/// replaces RGB, so alpha on the colour would be ignored.
pub fn tinted_faded<'a, M: 'a>(
    bytes: &'static [u8],
    size: f32,
    opacity: f32,
    color: impl Fn(&Theme) -> Color + 'a,
) -> Element<'a, M> {
    Element::new(SemanticIcon {
        bytes: art_for(bytes, size),
        size,
        opacity,
        tint: Some(Box::new(color)),
    })
}

/// Tenths of a pixel, as the arrow cache keys a size.
fn size_key(size: f32) -> u16 {
    (size * 10.0).round() as u16
}

thread_local! {
    static TINTED_CACHE: RefCell<FxHashMap<(usize, usize, u32, u32), svg::Handle>> =
        RefCell::new(FxHashMap::default());
}

/// The handle of a one-colour icon drawn `pixels` physical px wide.
fn tinted_handle(bytes: &'static [u8], pixels: u32) -> svg::Handle {
    let cap = ribbon_weight();
    let key = (bytes.as_ptr() as usize, bytes.len(), pixels, cap);
    if let Some(handle) = TINTED_CACHE.with(|cache| cache.borrow().get(&key).cloned()) {
        return handle;
    }
    let handle = grid_handle(bytes, Some((pixels, cap)));
    TINTED_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        // Every UI scale or monitor DPI adds one handle per icon; start over
        // rather than keep the sizes no longer drawn.
        if cache.len() >= SEMANTIC_CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(key, handle.clone());
    });
    handle
}

fn semantic_handle(bytes: &'static [u8], theme: &Theme, pixels: u32) -> svg::Handle {
    let key = SemanticCacheKey {
        address: bytes.as_ptr() as usize,
        length: bytes.len(),
        palette: palette_key(theme),
        pixels,
        cap: ribbon_weight(),
        exact: crate::ui::style::readable::exact_icon_accents(),
    };

    SEMANTIC_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(handle) = cache.get(&key) {
            return handle.clone();
        }

        let themed = recolor_semantic_svg(bytes, theme);
        let handle =
            svg::Handle::from_memory(grid_svg(&themed, Some((pixels, key.cap))).unwrap_or(themed));
        if cache.len() >= SEMANTIC_CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(key, handle.clone());
        handle
    })
}

fn palette_key(theme: &Theme) -> [[u8; 4]; 6] {
    let palette = theme.palette();
    [
        palette.background.base.color.into_rgba8(),
        palette.background.base.text.into_rgba8(),
        palette.primary.base.color.into_rgba8(),
        palette.success.base.color.into_rgba8(),
        palette.warning.base.color.into_rgba8(),
        palette.danger.base.color.into_rgba8(),
    ]
}

fn recolor_semantic_svg(source: &[u8], theme: &Theme) -> Vec<u8> {
    let colors = SemanticColors::from_theme(theme);
    let mut output = Vec::with_capacity(source.len());
    let mut index = 0;

    while index < source.len() {
        if source[index] == b'#' {
            let mut end = index + 1;
            while end < source.len() && source[end].is_ascii_hexdigit() {
                end += 1;
            }
            let digit_count = end - index - 1;
            if matches!(digit_count, 3 | 4 | 6 | 8) {
                if let Some(replacement) = semantic_color(&source[index..end], &colors) {
                    output.extend_from_slice(replacement);
                    index = end;
                    continue;
                }
            }
        } else if starts_with_word_ignore_ascii_case(source, index, b"white") {
            output.extend_from_slice(&colors.text);
            index += 5;
            continue;
        }

        output.push(source[index]);
        index += 1;
    }

    output
}

fn semantic_color<'a>(token: &[u8], colors: &'a SemanticColors) -> Option<&'a [u8; 7]> {
    if is_one_of(
        token,
        &["#b4b6b9", "#e0e0e0", "#eeeeee", "#ffffff", "#e1e1e1"],
    ) {
        Some(&colors.text)
    } else if is_one_of(token, &["#cccccc", "#bdbdbd", "#aaaaaa"]) {
        Some(&colors.secondary_strong)
    } else if is_one_of(
        token,
        &[
            "#888888", "#888", "#9e9e9e", "#90a4ae", "#78909c", "#7a7a7a", "#777777",
        ],
    ) {
        Some(&colors.secondary)
    } else if is_one_of(
        token,
        &[
            "#505050", "#555", "#606060", "#666", "#616161", "#546e7a", "#455a64", "#37474f",
        ],
    ) {
        Some(&colors.secondary_weak)
    } else if is_one_of(token, &["#1a1a1a"]) {
        Some(&colors.background)
    } else if is_one_of(
        token,
        &["#6db7ed", "#4cc9f0", "#4bc8f0", "#4a9eff", "#0099e5"],
    ) {
        Some(&colors.primary)
    } else if is_one_of(token, &["#1565c0"]) {
        Some(&colors.primary_strong)
    } else if is_one_of(token, &["#0d47a1"]) {
        Some(&colors.primary_weak)
    } else if is_one_of(token, &["#4ccf6f"]) {
        Some(&colors.success)
    } else if is_one_of(token, &["#00695c", "#004d40"]) {
        Some(&colors.success_weak)
    } else if is_one_of(token, &["#f0c040", "#ffd740", "#fdd835"]) {
        Some(&colors.warning)
    } else if is_one_of(token, &["#ffd54a"]) {
        Some(&colors.lamp)
    } else if is_one_of(token, &["#f9a825"]) {
        Some(&colors.warning_strong)
    } else if is_one_of(
        token,
        &[
            "#e05050", "#ef5350", "#e06c6c", "#e53935", "#ff0000", "#e10000",
        ],
    ) {
        Some(&colors.danger)
    } else if is_one_of(token, &["#b71c1c"]) {
        Some(&colors.danger_weak)
    } else {
        None
    }
}

fn is_one_of(token: &[u8], candidates: &[&str]) -> bool {
    candidates
        .iter()
        .any(|candidate| token.eq_ignore_ascii_case(candidate.as_bytes()))
}

fn starts_with_word_ignore_ascii_case(source: &[u8], index: usize, word: &[u8]) -> bool {
    let Some(end) = index.checked_add(word.len()) else {
        return false;
    };
    if end > source.len()
        || !source[index..end].eq_ignore_ascii_case(word)
        || index > 0 && source[index - 1].is_ascii_alphabetic()
        || end < source.len() && source[end].is_ascii_alphabetic()
    {
        return false;
    }
    true
}

fn color_hex(color: Color) -> [u8; 7] {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let [red, green, blue, _] = color.into_rgba8();
    [
        b'#',
        HEX[(red >> 4) as usize],
        HEX[(red & 0x0f) as usize],
        HEX[(green >> 4) as usize],
        HEX[(green & 0x0f) as usize],
        HEX[(blue >> 4) as usize],
        HEX[(blue & 0x0f) as usize],
    ]
}

/// Render a chrome icon with the active Iced theme's normal text color.
pub fn themed<'a, M: 'a>(bytes: &'static [u8], size: f32) -> Element<'a, M> {
    tinted(bytes, size, |theme: &Theme| {
        theme.palette().background.base.text
    })
}

/// Render secondary chrome with the active Iced theme's text color.
pub fn themed_secondary<'a, M: 'a>(bytes: &'static [u8], size: f32) -> Element<'a, M> {
    tinted(bytes, size, |theme: &Theme| {
        theme.palette().background.base.text.scale_alpha(0.72)
    })
}

/// Render disabled chrome with the active Iced theme's text color, faded
/// like disabled text. The fade goes through the widget's opacity: an SVG
/// tint only replaces RGB, so alpha on the style colour would be ignored.
pub fn themed_disabled<'a, M: 'a>(bytes: &'static [u8], size: f32) -> Element<'a, M> {
    tinted_faded(bytes, size, 0.42, |theme: &Theme| {
        theme.palette().background.base.text
    })
}

/// Render an emphasized chrome icon with the active Iced theme's primary color.
pub fn themed_primary<'a, M: 'a>(bytes: &'static [u8], size: f32) -> Element<'a, M> {
    tinted(bytes, size, |theme: &Theme| {
        theme.palette().primary.base.color
    })
}

/// Render an icon with the foreground chosen for a weak primary surface.
pub fn themed_primary_weak_text<'a, M: 'a>(bytes: &'static [u8], size: f32) -> Element<'a, M> {
    tinted(bytes, size, |theme: &Theme| {
        theme.palette().primary.weak.text
    })
}

/// Render a positive-state chrome icon with the active Iced theme's success color.
pub fn themed_success<'a, M: 'a>(bytes: &'static [u8], size: f32) -> Element<'a, M> {
    tinted(bytes, size, |theme: &Theme| {
        theme.palette().success.base.color
    })
}

/// Render a warning-state chrome icon from the active Iced theme.
pub fn themed_warning<'a, M: 'a>(bytes: &'static [u8], size: f32) -> Element<'a, M> {
    tinted(bytes, size, |theme: &Theme| {
        theme.palette().warning.base.color
    })
}

/// Render a destructive-state chrome icon from the active Iced theme.
pub fn themed_danger<'a, M: 'a>(bytes: &'static [u8], size: f32) -> Element<'a, M> {
    tinted(bytes, size, |theme: &Theme| {
        theme.palette().danger.base.color
    })
}

/// Render an icon with the foreground chosen for a danger-coloured surface.
pub fn themed_danger_text<'a, M: 'a>(bytes: &'static [u8], size: f32) -> Element<'a, M> {
    tinted(bytes, size, |theme: &Theme| {
        theme.palette().danger.base.text
    })
}

/// Fixed-width check column colored from the active Iced theme.
pub fn themed_check_cell<'a, M: 'a>(active: bool) -> Element<'a, M> {
    let inner: Element<'a, M> = if active {
        svg(themed_handle(CHECK))
            .width(11.0)
            .height(11.0)
            .style(|theme: &Theme, _| {
                let p = theme.palette();
                let pri = p.primary.base.color;
                let bg_weak = p.background.weak.color;
                let bg_strong = p.background.strong.color;
                let fallback = p.background.weak.text;
                let candidate = accessible_accent(pri, bg_weak, fallback);
                let color = if wcag_contrast(candidate, bg_strong) >= 3.0 {
                    candidate
                } else {
                    fallback
                };
                svg::Style { color: Some(color) }
            })
            .into()
    } else {
        Space::new().width(0).into()
    };
    container(inner)
        .width(Length::Fixed(14.0))
        .align_x(iced::alignment::Horizontal::Center)
        .into()
}

/// SVG bytes for an OSNAP mode's marker symbol, for the snap menu. (#138)
pub fn osnap(snap: crate::snap::SnapType) -> &'static [u8] {
    use crate::snap::SnapType as S;
    match snap {
        S::Endpoint => OSNAP_ENDPOINT,
        S::Midpoint => OSNAP_MIDPOINT,
        S::Center => OSNAP_CENTER,
        S::GeometricCenter => OSNAP_GEOMETRIC_CENTER,
        S::Node => OSNAP_NODE,
        S::Quadrant => OSNAP_QUADRANT,
        S::Intersection => OSNAP_INTERSECTION,
        S::Extension => OSNAP_EXTENSION,
        S::Insertion => OSNAP_INSERTION,
        S::Perpendicular => OSNAP_PERPENDICULAR,
        S::Tangent => OSNAP_TANGENT,
        S::Nearest => OSNAP_NEAREST,
        S::ApparentIntersection => OSNAP_APPARENT,
        S::Parallel => OSNAP_PARALLEL,
        S::Grid => OSNAP_GRID,
        // Not shown in the snap menu; fall back to a neutral marker.
        S::ObjectPick => OSNAP_NEAREST,
        // 3D modes have no dedicated menu glyphs yet; reuse the closest 2D
        // shapes (hollow diamond ≈ vertex, hollow triangle ≈ edge midpoint).
        S::Vertex => OSNAP_NODE,
        S::EdgeMidpoint => OSNAP_MIDPOINT,
        S::FaceCenter => OSNAP_CENTER,
        S::Knot => OSNAP_NODE,
        S::FacePerpendicular => OSNAP_PERPENDICULAR,
        S::NearestFace => OSNAP_NEAREST,
        S::CloudNode => OSNAP_NODE,
    }
}

/// Context-menu glyphs for the transparent navigation rows.
pub fn pan_icon() -> &'static [u8] {
    NAV_PAN
}

pub fn zoom_icon() -> &'static [u8] {
    NAV_ZOOM
}

/// Layer visibility icon bytes (on / off).
pub fn layer_visible(visible: bool) -> &'static [u8] {
    if visible {
        LAY_ON
    } else {
        LAY_OFF
    }
}

/// Layer freeze icon bytes (frozen / thawed).
pub fn layer_freeze(frozen: bool) -> &'static [u8] {
    if frozen {
        LAY_FRZ
    } else {
        LAY_THW
    }
}

/// Freeze-in-current-viewport icon bytes (frozen / thawed).
pub fn layer_vp_freeze(frozen: bool) -> &'static [u8] {
    if frozen {
        LAY_VP_FRZ
    } else {
        LAY_VP_THW
    }
}

/// Layer lock icon bytes (locked / unlocked).
pub fn layer_lock(locked: bool) -> &'static [u8] {
    if locked {
        LAY_LCK
    } else {
        LAY_ULK
    }
}

pub fn themed_arrow_down<'a, M: 'a>(size: f32) -> Element<'a, M> {
    themed(TRI_DOWN, size)
}

pub fn themed_arrow_up<'a, M: 'a>(size: f32) -> Element<'a, M> {
    themed(TRI_UP, size)
}

pub fn themed_arrow_right<'a, M: 'a>(size: f32) -> Element<'a, M> {
    themed(TRI_RIGHT, size)
}

pub fn themed_arrow_left<'a, M: 'a>(size: f32) -> Element<'a, M> {
    themed(TRI_LEFT, size)
}

pub fn themed_primary_weak_arrow_down<'a, M: 'a>(size: f32) -> Element<'a, M> {
    themed_primary_weak_text(TRI_DOWN, size)
}

pub fn themed_secondary_arrow_down<'a, M: 'a>(size: f32) -> Element<'a, M> {
    themed_secondary(TRI_DOWN, size)
}

pub fn themed_disabled_arrow_down<'a, M: 'a>(size: f32) -> Element<'a, M> {
    themed_disabled(TRI_DOWN, size)
}

pub fn themed_disabled_arrow_right<'a, M: 'a>(size: f32) -> Element<'a, M> {
    themed_disabled(TRI_RIGHT, size)
}

pub fn themed_home<'a, M: 'a>(size: f32) -> Element<'a, M> {
    themed(HOME, size)
}

/// Caret that flips up/down with `open`.
pub fn themed_arrow_toggle<'a, M: 'a>(open: bool, size: f32) -> Element<'a, M> {
    if open {
        themed_arrow_up(size)
    } else {
        themed_arrow_down(size)
    }
}

/// The dropdown arrow of split buttons, combos and menus: a solid triangle
/// `DROPDOWN_ARROW_W` x `DROPDOWN_ARROW_H`, in the text colour of the button
/// it is in.
pub fn dropdown_arrow<'a, M: 'a>() -> Element<'a, M> {
    arrow(metrics::DROPDOWN_ARROW_W, metrics::DROPDOWN_ARROW_H, false)
}

/// [`dropdown_arrow`] pointing up, for a list or slide-out that is open.
pub fn dropup_arrow<'a, M: 'a>() -> Element<'a, M> {
    arrow(metrics::DROPDOWN_ARROW_W, metrics::DROPDOWN_ARROW_H, true)
}

/// A stroked line icon from `path` on a 24-unit grid, drawn like the icon
/// files: the whole grid fits the `size` px box and the lines keep the
/// icons' usual 1.625-unit width, with round caps and joins, in the text
/// colour of the widget it is in.
pub fn line_icon<'a, M: 'a>(path: &'static str, size: f32) -> Element<'a, M> {
    thread_local! {
        static LINE_CACHE: RefCell<FxHashMap<usize, svg::Handle>> =
            RefCell::new(FxHashMap::default());
    }
    let handle = LINE_CACHE.with(|cache| {
        cache
            .borrow_mut()
            .entry(path.as_ptr() as usize)
            .or_insert_with(|| {
                let source = format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="black" stroke-width="1.625" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
                );
                svg::Handle::from_memory(source.into_bytes())
            })
            .clone()
    });
    Element::new(VectorShape {
        width: size,
        height: size,
        handle,
    })
}

fn arrow<'a, M: 'a>(width: f32, height: f32, up: bool) -> Element<'a, M> {
    Element::new(VectorShape {
        width,
        height,
        handle: arrow_handle(width, height, up),
    })
}

/// The minimize button's icon on a 16 px grid: the ribbon as a 15 x 10
/// outline with a solid triangle in it, pointing up to minimize the ribbon
/// and down, once `minimized`, to show it in full. Drawn like the arrows, in
/// the text colour.
pub fn ribbon_toggle<'a, M: 'a>(minimized: bool) -> Element<'a, M> {
    thread_local! {
        static HANDLES: [svg::Handle; 2] = [false, true].map(|minimized| {
            // The triangle is 6 wide and 3 high between x 5 and 11; its flat
            // edge is at y 10 pointing up, at y 7 pointing down.
            let triangle = if minimized {
                "M5 7 H11 L8 10 Z"
            } else {
                "M5 10 H11 L8 7 Z"
            };
            let source = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><rect x="0.5" y="3.5" width="15" height="10" fill="none" stroke="black" stroke-width="1"/><path d="{triangle}" fill="black"/></svg>"#
            );
            svg::Handle::from_memory(source.into_bytes())
        });
    }
    let size = metrics::SMALL_ICON;
    Element::new(VectorShape {
        width: size,
        height: size,
        handle: HANDLES.with(|handles| handles[usize::from(minimized)].clone()),
    })
}

/// The window's scale factor, in thousandths: where a whole physical pixel
/// lies, so an arrow's flat edge can sit on one.
static SCALE_FACTOR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1000);

/// Note the window's scale factor (when it opens and whenever it changes).
pub fn set_scale_factor(scale: f32) {
    SCALE_FACTOR.store(
        (scale * 1000.0).round() as u32,
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// The window's own scale factor, as the system sets it (without the
/// application's UI scale).
pub fn scale_factor() -> f32 {
    SCALE_FACTOR.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0
}

/// The application's UI scale (Options), in thousandths.
static UI_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1000);

/// Note the application's UI scale, as handed to iced's `scale_factor`.
pub fn set_ui_scale(scale: f32) {
    UI_SCALE.store(
        (scale * 1000.0).round() as u32,
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// The application's UI scale (1.0 = 100 %).
fn ui_scale() -> f32 {
    UI_SCALE.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0
}

/// Physical pixels per logical pixel, as iced draws: the window's scale
/// times the application's UI scale.
pub fn pixel_scale() -> f32 {
    screen_scale() * ui_scale()
}

thread_local! {
    /// The scale of the screen of the window being built, laid out or drawn
    /// now, when that is a window of its own (see
    /// [`crate::ui::screen_scale`]); `None` for the main window.
    static WINDOW_SCALE: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}

/// Run `f` as for a window on a screen of `scale` (`None`: the main
/// window's): one physical pixel ([`hairline`], [`pixel_scale`]) is one of
/// that screen's. Nests: the scale before is put back afterwards.
pub fn with_window_scale<R>(scale: Option<f32>, f: impl FnOnce() -> R) -> R {
    let before = WINDOW_SCALE.with(|cell| cell.replace(scale));
    let result = f();
    WINDOW_SCALE.with(|cell| cell.set(before));
    result
}

/// The scale of the screen the window being drawn is on.
fn screen_scale() -> f32 {
    WINDOW_SCALE
        .with(std::cell::Cell::get)
        .filter(|scale| usable_scale(*scale))
        .unwrap_or_else(scale_factor)
}

/// Whether `scale` is a screen scale to draw with (a window not on any
/// screen yet may report none).
fn usable_scale(scale: f32) -> bool {
    scale.is_finite() && scale > 0.0
}

/// The width of a line one physical pixel wide, in logical pixels: a 1 px
/// line at a fractional scale (125 %, 150 %) would cover one or two
/// pixels depending on where it falls.
pub fn hairline() -> f32 {
    1.0 / pixel_scale()
}

/// [`hairline`] in a window on a screen of `scale` (a window of its own on
/// another monitor than the main window's): one physical pixel there.
pub fn hairline_at(scale: f32) -> f32 {
    let scale = if usable_scale(scale) {
        scale
    } else {
        scale_factor()
    };
    1.0 / (scale * ui_scale())
}

/// `value` moved onto the nearest whole physical pixel.
fn on_physical_pixel(value: f32) -> f32 {
    let scale = pixel_scale();
    (value * scale).round() / scale
}

/// A square of about `size` logical px centred on `(center_x, center_y)`:
/// `round(size × scale)` physical px wide, with its corner on a whole
/// physical pixel.
fn physical_square(center_x: f32, center_y: f32, size: f32) -> Rectangle {
    let scale = pixel_scale();
    let side = (size * scale).round().max(1.0) / scale;
    Rectangle::new(
        Point::new(
            on_physical_pixel(center_x - side / 2.0),
            on_physical_pixel(center_y - side / 2.0),
        ),
        Size::new(side, side),
    )
}

thread_local! {
    static ARROW_CACHE: RefCell<FxHashMap<(u16, u16, bool), svg::Handle>> =
        RefCell::new(FxHashMap::default());
}

/// A solid triangle `width` x `height` as a vector, flat edge on top
/// (pointing down) or at the bottom (pointing up). The renderer draws it at
/// the window's scale with smooth sides.
fn arrow_handle(width: f32, height: f32, up: bool) -> svg::Handle {
    let key = (size_key(width), size_key(height), up);
    if let Some(handle) = ARROW_CACHE.with(|cache| cache.borrow().get(&key).cloned()) {
        return handle;
    }
    let tip = width / 2.0;
    let path = if up {
        format!("M0 {height} H{width} L{tip} 0 Z")
    } else {
        format!("M0 0 H{width} L{tip} {height} Z")
    };
    let source = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}"><path d="{path}" fill="black"/></svg>"#
    );
    let handle = svg::Handle::from_memory(source.into_bytes());
    ARROW_CACHE.with(|cache| cache.borrow_mut().insert(key, handle.clone()));
    handle
}

/// A vector shape `width` x `height` drawn in the text colour.
struct VectorShape {
    width: f32,
    height: f32,
    handle: svg::Handle,
}

impl<M> Widget<M, Theme, Renderer> for VectorShape {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.width), Length::Fixed(self.height))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(
            limits,
            Length::Fixed(self.width),
            Length::Fixed(self.height),
        )
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: iced::advanced::mouse::Cursor,
        viewport: &Rectangle,
    ) {
        // The shape is drawn as it is; only its corner sits on a whole
        // physical pixel, which keeps the flat edge sharp at every scale.
        let bounds = layout.bounds();
        let at = Point::new(on_physical_pixel(bounds.x), on_physical_pixel(bounds.y));
        let drawn = Rectangle::new(at, Size::new(self.width, self.height));
        renderer.draw_svg(
            core_svg::Svg {
                handle: self.handle.clone(),
                color: Some(style.text_color),
                rotation: Radians(0.0),
                opacity: 1.0,
            },
            drawn,
            drawn
                .expand(1.0)
                .intersection(&viewport.expand(1.0))
                .unwrap_or(drawn),
        );
    }
}

/// The undo arrow drawn like [`chrome`].
pub fn chrome_undo<'a, M: 'a>(size: f32, enabled: bool) -> Element<'a, M> {
    if enabled {
        chrome(UNDO, size)
    } else {
        chrome_disabled(UNDO, size)
    }
}

/// The redo arrow drawn like [`chrome`].
pub fn chrome_redo<'a, M: 'a>(size: f32, enabled: bool) -> Element<'a, M> {
    if enabled {
        chrome(REDO, size)
    } else {
        chrome_disabled(REDO, size)
    }
}

pub fn themed_undo<'a, M: 'a>(size: f32, enabled: bool) -> Element<'a, M> {
    if enabled {
        themed(UNDO, size)
    } else {
        themed_disabled(UNDO, size)
    }
}

pub fn themed_redo<'a, M: 'a>(size: f32, enabled: bool) -> Element<'a, M> {
    if enabled {
        themed(REDO, size)
    } else {
        themed_disabled(REDO, size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every icon's file name is its own, so a customization file can name
    /// any icon without its folder; an old path finds the renamed icon.
    #[test]
    fn every_icon_has_a_name_of_its_own() {
        assert_eq!(ICON_LEAVES.len(), ICON_NAMES.len());
        assert!(RENAMED.windows(2).all(|w| w[0].0 < w[1].0));
        for (old, new) in RENAMED {
            assert!(icon_named(new).is_some(), "{new}");
            assert_eq!(icon_path(old), Some(*new));
        }
        assert_eq!(builtin_icon("mesh/box"), icon_named("mesh/mesh_box"));
        assert_eq!(short_icon_name("model/union"), "union");
    }

    #[test]
    fn semantic_svg_uses_multiple_theme_roles() {
        let source = br##"<svg>
            <path stroke="#e0e0e0"/>
            <path fill="#4cc9f0"/>
            <path fill="#f0c040"/>
            <path fill="#e05050"/>
            <path fill="#4ccf6f"/>
            <path fill="#123456"/>
        </svg>"##;
        let theme = Theme::Dark;
        let colors = SemanticColors::from_theme(&theme);
        let themed = recolor_semantic_svg(source, &theme);

        assert!(contains(&themed, &colors.text));
        assert!(contains(&themed, &colors.primary));
        assert!(contains(&themed, &colors.warning));
        assert!(contains(&themed, &colors.danger));
        assert!(contains(&themed, &colors.success));
        assert!(contains(&themed, b"#123456"));
    }

    #[test]
    fn the_logo_follows_the_theme() {
        let theme = Theme::Dark;
        let svg = String::from_utf8(super::recolor_logo(super::LOGO, &theme)).unwrap();
        for original in [
            "#327DE8",
            "#337CE5",
            "#F7F7F8",
            "#1C2430",
            "#141D26",
            "\"white\"",
        ] {
            assert!(!svg.contains(original), "{original} is left");
        }
        let letters = std::str::from_utf8(super::logo_letters()).unwrap();
        assert_eq!(letters.matches("<path").count(), 4);
        assert!(!letters.contains("<rect"));
    }

    #[test]
    fn semantic_svg_maps_named_white() {
        let theme = Theme::Dark;
        let colors = SemanticColors::from_theme(&theme);
        let themed = recolor_semantic_svg(br##"<path stroke="white"/>"##, &theme);

        assert!(contains(&themed, &colors.text));
    }

    fn icon_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                icon_files(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "svg") {
                out.push(path);
            }
        }
    }

    fn icons_dir() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons")
    }

    /// `name="<value>"` in the root `<svg>` tag.
    fn root_attr<'a>(source: &'a str, name: &str) -> Option<&'a str> {
        let root = &source[..source.find('>')?];
        let start = root.find(&format!(" {name}=\""))? + name.len() + 3;
        Some(&root[start..start + root[start..].find('"')?])
    }

    #[test]
    fn icon_files_are_square_pixel_grid_svgs() {
        let mut files = Vec::new();
        icon_files(&icons_dir(), &mut files);
        assert!(files.len() > 800, "only {} icon files", files.len());
        for path in files {
            // A brand logo, kept as its owner draws it.
            if path.ends_with("reddit.svg") {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            let source = std::str::from_utf8(&bytes).unwrap();
            let name = path.display();
            for banned in ["currentColor", "var(", "<style", "class="] {
                assert!(!source.contains(banned), "{name} contains {banned}");
            }
            let width = root_attr(source, "width").unwrap_or_else(|| panic!("{name}: width"));
            let height = root_attr(source, "height").unwrap_or_else(|| panic!("{name}: height"));
            let view_box =
                root_attr(source, "viewBox").unwrap_or_else(|| panic!("{name}: viewBox"));
            assert_eq!(width, height, "{name}");
            assert_eq!(view_box, format!("0 0 {width} {width}"), "{name}");
            let tree = resvg::usvg::Tree::from_data(&bytes, &resvg::usvg::Options::default())
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            let side: f32 = width.parse().unwrap();
            assert_eq!(tree.size().width(), side, "{name}");
            assert_eq!(tree.size().height(), side, "{name}");
        }
    }

    /// Every 32 px drawing is found from its own 16 px file. The pairs are
    /// looked up by content, so two byte-identical 16 px files with
    /// different 32 px drawings would both get the first one: such a pair
    /// needs 16 px drawings that differ.
    #[test]
    fn every_large_icon_has_a_small_partner() {
        let large_root = icons_dir().join("32");
        let mut files = Vec::new();
        icon_files(&large_root, &mut files);
        assert_eq!(files.len(), ICON_PAIRS.len());
        for large_path in files {
            let relative = large_path.strip_prefix(&large_root).unwrap();
            let rel = relative.to_string_lossy().replace('\\', "/");
            let small_path = icons_dir().join(relative);
            assert!(small_path.is_file(), "32/{rel} has no 16 px partner");
            let small: &'static [u8] = std::fs::read(&small_path).unwrap().leak();
            let large = std::fs::read(&large_path).unwrap();
            let found = large_art(small).unwrap_or_else(|| panic!("no large art for {rel}"));
            assert!(
                found == large.as_slice(),
                "{rel} finds another icon's 32 px art: its 16 px file is identical to another's"
            );
        }
    }

    #[test]
    fn art_for_picks_the_drawing_by_size() {
        let cases: [(&'static [u8], &[u8]); 3] = [
            (
                include_bytes!("../../../../assets/icons/line.svg"),
                include_bytes!("../../../../assets/icons/32/line.svg"),
            ),
            (
                include_bytes!("../../../../assets/icons/arc/arc_sca.svg"),
                include_bytes!("../../../../assets/icons/32/arc/arc_sca.svg"),
            ),
            (
                UNDO,
                include_bytes!("../../../../assets/icons/32/ui/undo.svg"),
            ),
        ];
        for (small, large) in cases {
            assert_eq!(art_for(small, metrics::SMALL_ICON), small);
            assert_eq!(art_for(small, metrics::LARGE_ICON), large);
            assert_eq!(art_for(small, metrics::LARGE_ART_MIN), large);
        }
        // Bytes without a 32 px drawing are drawn as they are.
        let plain: &'static [u8] = b"<svg/>";
        assert_eq!(art_for(plain, metrics::LARGE_ICON), plain);
    }

    /// Writes icons as they are drawn at 100–200 % (scaled, and fitted to
    /// the grid) to `$OCS_ICON_DUMP`, with a `manifest.txt` of one row per
    /// icon and size: `pixels:path` cells. For looking at the result.
    /// `$OCS_ICON_DUMP_NAMES` (comma-separated asset paths) picks the icons.
    #[test]
    #[ignore = "writes files; set OCS_ICON_DUMP and run with --ignored"]
    fn dump_fitted_icons() {
        let Some(dir) = std::env::var_os("OCS_ICON_DUMP").map(std::path::PathBuf::from) else {
            return;
        };
        let named = std::env::var("OCS_ICON_DUMP_NAMES").unwrap_or_default();
        let named: Vec<&str> = named.split(',').filter(|name| !name.is_empty()).collect();
        let default = [
            "line.svg",
            "polyline.svg",
            "circle/circle_cr.svg",
            "arc/arc_3p.svg",
            "rotate.svg",
            "mirror.svg",
            "fillet.svg",
            "dim_linear.svg",
            "area.svg",
            "explode.svg",
            "array_rect.svg",
            "paste.svg",
            "match_prop.svg",
            "ui/undo.svg",
            "text.svg",
            "helix.svg",
        ];
        let icons: &[&str] = if named.is_empty() { &default } else { &named };
        let mut manifest = String::new();
        for (art, sub) in [(16u32, ""), (32, "32/")] {
            for &name in icons {
                let Ok(source) = std::fs::read(icons_dir().join(format!("{sub}{name}"))) else {
                    continue;
                };
                for percent in [100u32, 125, 150, 175, 200] {
                    let n = art * percent / 100;
                    let flat = name.replace('/', "_");
                    for (kind, svg) in [
                        ("scaled", sharpen_grid_svg(&source).unwrap()),
                        ("fitted", grid_svg(&source, Some((n, u32::MAX))).unwrap()),
                    ] {
                        let path = dir.join(format!("{kind}_{art}_{percent}_{flat}"));
                        std::fs::write(&path, svg).unwrap();
                        manifest.push_str(&format!("{n}:{} ", path.display()));
                    }
                }
                manifest.push('\n');
            }
        }
        std::fs::write(dir.join("manifest.txt"), manifest).unwrap();
    }

    /// The pair lookup on a warm cache, next to a `themed_handle` hit.
    /// Release-profile wall-clock numbers; run with `--ignored`.
    #[test]
    #[ignore = "wall-clock benchmark; run with --ignored"]
    fn art_for_costs_less_than_a_handle_lookup() {
        const N: u32 = 200_000;
        let _ = art_for(UNDO, metrics::LARGE_ICON);
        let _ = themed_handle(UNDO);
        let start = std::time::Instant::now();
        for _ in 0..N {
            std::hint::black_box(art_for(
                std::hint::black_box(UNDO),
                std::hint::black_box(metrics::LARGE_ICON),
            ));
        }
        let art_ns = start.elapsed().as_nanos() as f64 / f64::from(N);
        let start = std::time::Instant::now();
        for _ in 0..N {
            std::hint::black_box(themed_handle(std::hint::black_box(UNDO)));
        }
        let handle_ns = start.elapsed().as_nanos() as f64 / f64::from(N);
        println!("art_for warm: {art_ns:.1} ns, themed_handle warm: {handle_ns:.1} ns");
        assert!(art_ns < 100.0, "art_for takes {art_ns:.1} ns");
    }

    #[test]
    fn sharpening_keeps_grid_lines_crisp_and_doubles_the_rest() {
        let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><defs><mask id="m1"><path d="M0 0H16V16H0Z" fill="#fff"/></mask></defs><g mask="url(#m1)"><path d="M3.5 12.5L6.5 6.5" fill="none" stroke="#ffffff"/></g><path d="M2 8A6 6 0 0 1 14 8" fill="none" stroke="#ffffff"/><path d="M2 12H4V14H2Z" fill="#4a9eff"/><path d="M1 1L5 5" fill="none" stroke="#ffffff" stroke-opacity="0.5"/><path d="M2.5 2.5H8.5V8.5" fill="none" stroke="#ffffff" stroke-dasharray="1 1"/></svg>"##;
        let sharp = String::from_utf8(sharpen_grid_svg(source).unwrap()).unwrap();
        // Horizontal and vertical lines are crisp, which keeps dashes apart.
        assert!(sharp.contains(
            r##"<path shape-rendering="crispEdges" d="M2.5 2.5H8.5V8.5" fill="none" stroke="#ffffff" stroke-dasharray="1 1"/>"##
        ));
        // A diagonal, like a curve, stays smooth and is drawn twice.
        let diagonal = r##"<path d="M3.5 12.5L6.5 6.5" fill="none" stroke="#ffffff"/>"##;
        assert_eq!(sharp.matches(diagonal).count(), 2);
        let arc = r##"<path d="M2 8A6 6 0 0 1 14 8" fill="none" stroke="#ffffff"/>"##;
        assert_eq!(sharp.matches(arc).count(), 2);
        assert_eq!(sharp.matches(r##"<path d="M2 12H4V14H2Z""##).count(), 2);
        // Masks and paths with their own opacity are left alone.
        assert_eq!(
            sharp
                .matches(r##"<path d="M0 0H16V16H0Z" fill="#fff"/>"##)
                .count(),
            1
        );
        assert_eq!(sharp.matches("M1 1L5 5").count(), 1);
        assert!(!sharp.contains(r#"crispEdges" d="M1 1"#));
        // Anything not drawn on a 16 or 32 px grid is not touched.
        assert!(
            sharpen_grid_svg(br#"<svg viewBox="0 0 24 24"><path d="M1 1L2 2"/></svg>"#).is_none()
        );
    }

    #[test]
    fn every_icon_still_parses_once_sharpened() {
        let mut files = Vec::new();
        icon_files(&icons_dir(), &mut files);
        let mut sharpened = 0;
        for path in files {
            let bytes = std::fs::read(&path).unwrap();
            let Some(sharp) = sharpen_grid_svg(&bytes) else {
                continue;
            };
            sharpened += 1;
            resvg::usvg::Tree::from_data(&sharp, &resvg::usvg::Options::default())
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        }
        assert!(sharpened > 800, "only {sharpened} icons sharpened");
    }

    #[test]
    fn recolouring_keeps_masks_intact() {
        let source = include_bytes!("../../../../assets/icons/32/add_scale.svg");
        assert!(contains(source, b"url(#m1)"));
        for theme in [Theme::Dark, Theme::Light] {
            let themed = recolor_semantic_svg(source, &theme);
            for kept in [
                &b"fill=\"#fff\""[..],
                b"fill=\"#000\"",
                b"url(#m1)",
                b"id=\"m1\"",
            ] {
                assert!(contains(&themed, kept), "{}", String::from_utf8_lossy(kept));
            }
            let colors = SemanticColors::from_theme(&theme);
            assert!(contains(&themed, &colors.text));
            assert!(contains(&themed, &colors.primary));
        }
    }

    fn contains(source: &[u8], needle: &[u8]) -> bool {
        source.windows(needle.len()).any(|window| window == needle)
    }

    /// Every slot the ribbon, the dock rail and the panel buttons draw at
    /// gets the ribbon's line weight at every scale: never thicker (the
    /// 20 and 22 px slots at 125 % and 200 %), and never thinner where the
    /// slot is at least the 16 px art's size.
    #[test]
    fn slots_draw_the_ribbons_line_weight() {
        for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.5] {
            let ribbon = grid::line_weight(f64::from(scale));
            for size in [16.0_f32, 20.0, 22.0, 32.0] {
                let art = if size >= metrics::LARGE_ART_MIN {
                    32
                } else {
                    16
                };
                let pixels = (size * scale).round() as u32;
                assert_eq!(
                    grid::fitted_weight(art, pixels, ribbon),
                    ribbon,
                    "{size} px at {scale}"
                );
            }
        }
        // A small chrome glyph keeps its own, thinner weight.
        assert_eq!(grid::fitted_weight(16, 14, 2), 1);
    }

    /// #5908: the lamp of a layer that is on is yellow, whatever colours the
    /// theme has, and never the colour of one that is off.
    #[test]
    fn the_lamp_of_a_layer_that_is_on_is_yellow_in_every_theme() {
        let color = |bytes: &[u8]| {
            let svg = String::from_utf8(bytes.to_vec()).unwrap();
            let at = svg.find("fill=\"#").expect("a filled lamp") + 7;
            u32::from_str_radix(&svg[at..at + 6], 16).unwrap()
        };
        // The small drawing and the one for large sizes and sharp screens.
        for (theme, size) in Theme::ALL.iter().flat_map(|theme| [(theme, 16.0), (theme, 32.0)]) {
            let lamp = |on| color(&recolor_semantic_svg(art_for(layer_visible(on), size), theme));
            let (on, off) = (lamp(true), lamp(false));
            let [_, red, green, blue] = on.to_be_bytes();
            assert!(red > green && green > blue && red - blue > 60, "{theme} {size}: {on:06x}");
            assert_ne!(on, off, "{theme} {size}");
        }
    }

    /// The layer state cells draw only the state glyph; the layer stack with
    /// the badge stays on the ribbon tools that switch every layer.
    #[test]
    fn layer_states_are_not_the_ribbon_tool_icons() {
        for (state, command) in [
            (layer_visible(true), "LAYON"),
            (layer_visible(false), "LAYOFF"),
            (layer_freeze(true), "LAYFRZ"),
            (layer_freeze(false), "LAYTHW"),
            (layer_lock(true), "LAYLCK"),
            (layer_lock(false), "LAYULK"),
        ] {
            let tool = crate::ui::command_table::command_icon(command)
                .unwrap_or_else(|| panic!("{command} has a ribbon icon"));
            assert_ne!(state, tool, "{command}");
        }
    }
}

#[cfg(test)]
mod themed_cache_tests {
    use super::*;

    /// Number of `svg::Handle` entries currently in the `THEMED_CACHE`.
    /// Test-only inspection helper; the cache is private production state.
    fn themed_cache_size_for_test() -> usize {
        THEMED_CACHE.with(|c| c.borrow().map.len())
    }

    /// True when `(ptr, len)` (the address and length of a
    /// `&'static [u8]`) has an entry in the `THEMED_CACHE`.
    /// Test-only inspection helper.
    fn themed_cache_contains_for_test(ptr: *const u8, len: usize) -> bool {
        THEMED_CACHE.with(|c| c.borrow().map.contains_key(&(ptr as usize, len)))
    }

    /// Returns a clone of the cached `svg::Handle` for `(ptr, len)`,
    /// or `None` if no entry is cached. Test-only inspection helper.
    fn themed_cache_get_handle_for_test(ptr: *const u8, len: usize) -> Option<svg::Handle> {
        THEMED_CACHE.with(|c| c.borrow().map.get(&(ptr as usize, len)).cloned())
    }

    /// Removes the cache entry for `(ptr, len)`. Test-only helper so
    /// individual tests can start from a known-empty cache regardless
    /// of test execution order (tests share the `thread_local!` when
    /// run on the same thread).
    fn themed_cache_remove_for_test(ptr: *const u8, len: usize) {
        THEMED_CACHE.with(|c| {
            let mut c = c.borrow_mut();
            let key = (ptr as usize, len);
            c.map.remove(&key);
            for slot in &mut c.mru {
                if let Some((k, _)) = slot {
                    if *k == key {
                        *slot = None;
                    }
                }
            }
        })
    }

    /// Two calls to `themed_handle` with the same
    /// `&'static [u8]` must share a single cache entry: the second
    /// call is a cache hit, not a fresh `Handle::from_memory`.
    #[test]
    fn themed_cache_returns_same_handle_for_same_bytes() {
        themed_cache_remove_for_test(TRI_DOWN.as_ptr(), TRI_DOWN.len());
        assert!(
            !themed_cache_contains_for_test(TRI_DOWN.as_ptr(), TRI_DOWN.len()),
            "precondition: TRI_DOWN must not be cached before the test"
        );
        let size_before = themed_cache_size_for_test();
        let _ = themed_handle(TRI_DOWN);
        let _ = themed_handle(TRI_DOWN);
        assert_eq!(
            themed_cache_size_for_test(),
            size_before + 1,
            "two calls with the same bytes must share a single cache entry (delta +1)"
        );
        assert!(
            themed_cache_contains_for_test(TRI_DOWN.as_ptr(), TRI_DOWN.len()),
            "cache must hold an entry for the requested bytes"
        );
    }

    /// Distinct `&'static [u8]` slices must produce distinct cache
    /// entries (no false aliasing across different artwork).
    #[test]
    fn themed_cache_caches_distinct_bytes_separately() {
        themed_cache_remove_for_test(TRI_DOWN.as_ptr(), TRI_DOWN.len());
        themed_cache_remove_for_test(TRI_UP.as_ptr(), TRI_UP.len());
        assert!(!themed_cache_contains_for_test(
            TRI_DOWN.as_ptr(),
            TRI_DOWN.len()
        ));
        assert!(!themed_cache_contains_for_test(
            TRI_UP.as_ptr(),
            TRI_UP.len()
        ));
        let size_before = themed_cache_size_for_test();
        let _ = themed_handle(TRI_DOWN);
        let _ = themed_handle(TRI_UP);
        assert_eq!(
            themed_cache_size_for_test(),
            size_before + 2,
            "distinct bytes must produce distinct cache entries (delta +2)"
        );
        assert!(themed_cache_contains_for_test(
            TRI_DOWN.as_ptr(),
            TRI_DOWN.len()
        ));
        assert!(themed_cache_contains_for_test(
            TRI_UP.as_ptr(),
            TRI_UP.len()
        ));
    }

    /// The cached `svg::Handle` is a single source of truth: two
    /// calls with the same bytes must return a handle derived from
    /// the same cache entry, not a freshly-built handle.
    ///
    /// **`svg::Handle` is opaque and has no `PartialEq` impl**, so
    /// we cannot compare handles directly for pointer-identity. The
    /// best verifiable proxy is: (a) the second call does not grow
    /// the cache (a buggy `entry().or_insert_with` that always
    /// inserted would still show size 1 for a single key, so this
    /// rules out a double-insert on a single key), and (b) the
    /// getter returns the cached handle across the two calls (the
    /// cache survived and still resolves the key). Together these
    /// confirm the cache is a single source — the test's identity
    /// guarantee is the weaker "the cache is populated and reused"
    /// rather than the stronger "the handle is pointer-identical",
    /// which `svg::Handle` does not expose.
    #[test]
    fn themed_cache_second_call_is_a_cache_hit() {
        themed_cache_remove_for_test(TRI_DOWN.as_ptr(), TRI_DOWN.len());
        assert!(
            !themed_cache_contains_for_test(TRI_DOWN.as_ptr(), TRI_DOWN.len()),
            "precondition: TRI_DOWN must not be cached"
        );
        let size_before = themed_cache_size_for_test();
        // Warm the cache with the first call (miss → build → insert).
        let _ = themed_handle(TRI_DOWN);
        let cached_after_first =
            themed_cache_get_handle_for_test(TRI_DOWN.as_ptr(), TRI_DOWN.len())
                .expect("cache must hold the handle after the first call");
        let size_after_first = themed_cache_size_for_test();
        assert_eq!(
            size_after_first,
            size_before + 1,
            "first call must insert exactly one entry"
        );
        // Second call: must be a cache hit, not a fresh build.
        let _ = themed_handle(TRI_DOWN);
        let cached_after_second =
            themed_cache_get_handle_for_test(TRI_DOWN.as_ptr(), TRI_DOWN.len())
                .expect("cache must still hold the handle after the second call");
        assert_eq!(
            themed_cache_size_for_test(),
            size_after_first,
            "second call must not grow the cache (hit, not rebuild)"
        );
        let _ = (cached_after_first, cached_after_second);
    }

    /// The `themed*` functions draw through `SemanticIcon`'s one-colour
    /// mode: its handle is built once per art and physical size and then
    /// shared, and a different physical size gets its own fitted art.
    #[test]
    fn tinted_handles_are_cached_per_physical_size() {
        let first = super::tinted_handle(TRI_DOWN, 16);
        let again = super::tinted_handle(TRI_DOWN, 16);
        let larger = super::tinted_handle(TRI_DOWN, 20);
        assert_eq!(first.id(), again.id());
        assert_ne!(first.id(), larger.id());
    }

    /// Cache key includes length: a sub-slice of a static must not
    /// alias the full static's entry. This guards the
    /// `(address, length)` belt-and-braces key `src/ui/icons.rs:164`
    /// — a pointer-only key would incorrectly hit on `&BYTES[1..]`.
    #[test]
    fn themed_cache_key_includes_length() {
        // Ensure clean state for both keys.
        themed_cache_remove_for_test(TRI_DOWN.as_ptr(), TRI_DOWN.len());
        // Sub-slice of TRI_DOWN: same address region but different length.
        // SAFETY: TRI_DOWN is at least 2 bytes (real SVG), so [1..] is valid.
        let sub = &TRI_DOWN[1..];
        themed_cache_remove_for_test(sub.as_ptr(), sub.len());
        assert!(!themed_cache_contains_for_test(
            TRI_DOWN.as_ptr(),
            TRI_DOWN.len()
        ));
        assert!(!themed_cache_contains_for_test(sub.as_ptr(), sub.len()));
        let size_before = themed_cache_size_for_test();
        // Populate full static.
        let _ = themed_handle(TRI_DOWN);
        assert!(themed_cache_contains_for_test(
            TRI_DOWN.as_ptr(),
            TRI_DOWN.len()
        ));
        assert!(
            !themed_cache_contains_for_test(sub.as_ptr(), sub.len()),
            "sub-slice must not hit the full static's entry"
        );
        assert_eq!(themed_cache_size_for_test(), size_before + 1);
        // Populate sub-slice directly via the internal helper (bypasses
        // the `themed` wrappers which only use the full statics).
        let _ = super::themed_handle(sub);
        assert!(themed_cache_contains_for_test(sub.as_ptr(), sub.len()));
        assert_eq!(
            themed_cache_size_for_test(),
            size_before + 2,
            "sub-slice must produce a distinct entry (length part of key)"
        );
    }

    /// Before/after benchmark: the cached `themed_handle` path
    /// (hashmap get + a `svg::Handle` clone) vs. the original
    /// un-cached path (`svg::Handle::from_memory` per call, which
    /// parses the SVG and allocates).
    ///
    /// Integrated as a `#[test]` so it runs in the existing
    /// `cargo test --lib` flow with no extra infrastructure — no
    /// `criterion`, no `benches/` directory, no nightly
    /// `#![feature(test)]`. The "before" is faithfully simulated by
    /// calling `svg::Handle::from_memory` directly on the same
    /// `&'static [u8]`, which is exactly what the pre-cache code did
    /// per call. The "after" warms the cache first so the loop
    /// measures pure cache hits. A cold cache miss is also measured
    /// on a different static.
    ///
    /// Run with `--nocapture` to see the numbers:
    /// `cargo test --lib themed_cache_speedup_over_uncached_handle_creation -- --ignored --nocapture`.
    ///
    /// Ignored by default: it compares wall-clock times, and under the
    /// parallel suite's load the uncached loop can finish first. The cache's
    /// behaviour is pinned by the entry-count tests above.
    #[test]
    #[ignore = "wall-clock benchmark; run with --ignored"]
    fn themed_cache_speedup_over_uncached_handle_creation() {
        use std::time::Instant;

        const ITER: u64 = 20_000;
        let bytes = TRI_DOWN; // &'static [u8]

        // Warm the cache so the "after" loop measures pure cache hits.
        let _ = super::themed_handle(bytes);

        // After: cached path — one hashmap get + a `Handle` clone per call.
        let t_after = Instant::now();
        for _ in 0..ITER {
            let _h = super::themed_handle(bytes);
        }
        let after = t_after.elapsed();

        // Before: original (un-cached) path — SVG parse + allocation per call.
        let t_before = Instant::now();
        for _ in 0..ITER {
            let _h = svg::Handle::from_memory(bytes);
        }
        let before = t_before.elapsed();

        // Cold first call (cache miss): one parse + one insert. Measured
        // on a different static so the entry is guaranteed to be fresh.
        let cold_bytes = TRI_UP;
        let t_cold = Instant::now();
        let _h = super::themed_handle(cold_bytes);
        let cold = t_cold.elapsed();

        let after_ns = after.as_nanos() as u64;
        let before_ns = before.as_nanos() as u64;
        let cold_ns = cold.as_nanos() as u64;
        let per_after = after_ns / ITER;
        let per_before = before_ns / ITER;
        let speedup = if after_ns > 0 {
            before_ns as f64 / after_ns as f64
        } else {
            f64::INFINITY
        };

        println!(
            "themed_handle: before={}ns/iter, after={}ns/iter, speedup={:.1}x, cold_miss={}ns (ITER={})",
            per_before, per_after, speedup, cold_ns, ITER,
        );

        assert!(
            after_ns < before_ns,
            "cached path must be faster than from_memory: after={}ns before={}ns",
            after_ns,
            before_ns,
        );
    }
}

#[cfg(test)]
mod check_cell_tests {
    use crate::ui::style::common::{accessible_accent, wcag_contrast};

    #[test]
    fn themed_check_cell_contrast_across_all_themes() {
        for theme in iced::Theme::ALL {
            let p = theme.palette();
            let bg_weak = p.background.weak.color;
            let bg_strong = p.background.strong.color;
            let pri = p.primary.base.color;
            let fallback = p.background.weak.text;
            let candidate = accessible_accent(pri, bg_weak, fallback);
            let tick_color = if wcag_contrast(candidate, bg_strong) >= 3.0 {
                candidate
            } else {
                fallback
            };
            let contrast_weak = wcag_contrast(tick_color, bg_weak);
            let contrast_strong = wcag_contrast(tick_color, bg_strong);
            assert!(
                contrast_weak >= 3.0,
                "Theme {:?} checkmark contrast {:.2}:1 against weak background is below 3.0:1",
                theme,
                contrast_weak
            );
            assert!(
                contrast_strong >= 3.0,
                "Theme {:?} checkmark contrast {:.2}:1 against strong background is below 3.0:1",
                theme,
                contrast_strong
            );
        }
    }
}
