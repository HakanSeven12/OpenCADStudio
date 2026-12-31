//! The cached layers of the selection overlay and what decides a redraw.

use super::*;

/// Cache hit decision for one selection-overlay layer: `true` iff `cached`
/// is `Some` and structurally equal to `new`. Reference-based so the stored
/// key never has to be moved out of its `RefCell`.
#[doc(hidden)]
pub fn should_reuse_layer<K: PartialEq>(cached: Option<&K>, new: &K) -> bool {
    match cached {
        Some(old) => old == new,
        None => false,
    }
}

/// One cached static layer of the selection overlay: the key of the geometry
/// currently in the cache plus the `canvas::Cache` holding it. Mirrors
/// `GridCanvasState` — one instance per layer, so a change to one layer's
/// inputs (say, a glyph selection) never rebuilds the others.
///
/// Every layer's key contains the frame bounds, so a key match implies the
/// iced-level bounds match too and `draw_with_bounds`'s early return
/// applies. `clear()` on a key miss forces the closure to run even when the
/// bounds happen to be unchanged (e.g. a document edit at the same canvas
/// size).
#[doc(hidden)]
pub struct CachedOverlayLayer<K> {
    pub key: RefCell<Option<K>>,
    pub cache: canvas::Cache<iced::Renderer>,
}

impl<K> Default for CachedOverlayLayer<K> {
    fn default() -> Self {
        Self {
            key: RefCell::new(None),
            cache: canvas::Cache::new(),
        }
    }
}

impl<K: Clone + PartialEq> CachedOverlayLayer<K> {
    /// Draw one layer, replaying the cached geometry when `key` matches the
    /// layer's stored key. `bounds` is the frame bounds every layer is built
    /// with (`Rectangle::with_size(bounds.size())`), which reproduces the
    /// clip bounds the overlay's single frame had before it was split.
    pub fn draw(
        &self,
        renderer: &iced::Renderer,
        bounds: iced::Rectangle,
        key: &K,
        build: impl FnOnce(&mut canvas::Frame),
    ) -> canvas::Geometry {
        // Scoped borrow: `self.key` is written again after `build` has run,
        // so the decision borrow must end first.
        let hit = {
            let cached = self.key.borrow();
            should_reuse_layer(cached.as_ref(), key)
        };
        let geometry = if hit {
            // No-op closure: the fork short-circuits on bounds match and
            // returns the cached geometry without invoking the closure.
            self.cache.draw_with_bounds(renderer, bounds, |_frame| {})
        } else {
            // Key or bounds changed. Clear so the closure runs even when the
            // bounds happen to match the previously cached frame.
            self.cache.clear();
            self.cache.draw_with_bounds(renderer, bounds, build)
        };
        *self.key.borrow_mut() = Some(key.clone());
        geometry
    }
}

/// Build a one-frame geometry for a dynamic layer (cursor, marquees, hover
/// feedback) that is rebuilt every frame. The frame keeps the clip bounds
/// the pre-split single frame had, so staged clip regions resolve
/// identically.
#[doc(hidden)]
pub fn transient_layer(
    renderer: &iced::Renderer,
    bounds: iced::Rectangle,
    build: impl FnOnce(&mut canvas::Frame),
) -> canvas::Geometry {
    let mut frame = canvas::Frame::new(renderer, bounds.size());
    build(&mut frame);
    frame.into_geometry()
}

/// Key for the static pane-divider layer.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
pub struct DividerLayerKey {
    pub bounds: iced::Rectangle,
    pub palette: iced::theme::Palette,
    pub dividers: Vec<iced::Rectangle>,
}

/// Flat, comparable copy of `authoring::AuthoringVisualOptions` (the source
/// type lives outside this module and carries no `PartialEq`).
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoringStyleKey {
    pub action: Color,
    pub parameter: Color,
    pub grip: Color,
    pub grip_size: f32,
    pub text_size: f32,
    pub font: String,
    pub horizontal: bool,
}

impl From<&authoring::AuthoringVisualOptions> for AuthoringStyleKey {
    fn from(value: &authoring::AuthoringVisualOptions) -> Self {
        Self {
            action: value.action,
            parameter: value.parameter,
            grip: value.grip,
            grip_size: value.grip_size,
            text_size: value.text_size,
            font: value.font.clone(),
            horizontal: value.horizontal,
        }
    }
}

/// Key for the static grips / control-polygon / authoring-feedback layer.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
pub struct GripLayerKey {
    pub bounds: iced::Rectangle,
    pub palette: iced::theme::Palette,
    pub grips: Vec<GripMarker>,
    pub control_polygons: Vec<(Vec<Point>, bool, bool)>,
    pub grip_rubber: Option<(Point, Point)>,
    pub group_boxes: Vec<(Vec<Point>, Color)>,
    pub grip_clip: Option<iced::Rectangle>,
    pub selection_visual: SelectionVisualOptions,
    pub authoring_style: AuthoringStyleKey,
    pub feedback_clip: iced::Rectangle,
    pub feedback_dependencies: Vec<[Point; 2]>,
    pub feedback_markers: Vec<Point>,
}

/// Key for the static authoring visibility / point / dimension layer.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoringLayerKey {
    pub bounds: iced::Rectangle,
    pub crosshair_bg: [f32; 4],
    pub visibility: Option<(Point, String, iced::Rectangle, bool)>,
    pub points: Vec<(Point, Point, String, iced::Rectangle, bool)>,
    pub dimensions: Vec<AuthoringDimension>,
    pub authoring_style: AuthoringStyleKey,
}

/// Key for the static constraint-glyph pill layer.
///
/// The memoised `GlyphEntry` slice has no `PartialEq`, so `eq` compares the
/// entries field by field (via `same_glyph_entries`) instead of deriving it.
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct GlyphLayerKey {
    pub bounds: iced::Rectangle,
    pub glyphs: Arc<[GlyphEntry]>,
    pub selected: Arc<[bool]>,
    pub palette: iced::theme::Palette,
}

impl GlyphLayerKey {
    /// Build a key from the memoised entry Arcs. The Arcs are cloned (not
    /// the entries), so key construction is cheap; the upstream cache owns
    /// the entries, and pinning them here keeps a hit valid even if a later
    /// rebuild replaces the shared slice.
    #[doc(hidden)]
    pub fn new(
        bounds: iced::Rectangle,
        glyphs: &Arc<[GlyphEntry]>,
        selected: &Arc<[bool]>,
        palette: iced::theme::Palette,
    ) -> Self {
        Self {
            bounds,
            glyphs: Arc::clone(glyphs),
            selected: Arc::clone(selected),
            palette,
        }
    }
}

impl PartialEq for GlyphLayerKey {
    fn eq(&self, other: &Self) -> bool {
        self.bounds == other.bounds
            && self.palette == other.palette
            && *self.selected == *other.selected
            && same_glyph_entries(&self.glyphs, &other.glyphs)
    }
}

/// Structural equality for two memoised glyph-entry slices. `Arc::ptr_eq`
/// fast path first — the view hands back the same allocation on a memoised
/// hit — then a field-by-field compare. All `f32` fields compare by bit
/// pattern so a NaN anchor cannot pin the layer to a permanent cache miss.
fn same_glyph_entries(a: &Arc<[GlyphEntry]>, b: &Arc<[GlyphEntry]>) -> bool {
    if Arc::ptr_eq(a, b) {
        return true;
    }
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(x, y)| {
            x.id == y.id
                && x.anchor.x.to_bits() == y.anchor.x.to_bits()
                && x.anchor.y.to_bits() == y.anchor.y.to_bits()
                && x.outward[0].to_bits() == y.outward[0].to_bits()
                && x.outward[1].to_bits() == y.outward[1].to_bits()
                && (Arc::ptr_eq(&x.label, &y.label) || x.label == y.label)
                && x.conflicting == y.conflicting
                && (Arc::ptr_eq(&x.hover, &y.hover)
                    || (x.hover.len() == y.hover.len()
                        && x.hover.iter().zip(y.hover.iter()).all(|(a, b)| {
                            a.x.to_bits() == b.x.to_bits() && a.y.to_bits() == b.y.to_bits()
                        })))
                && x.size.width.to_bits() == y.size.width.to_bits()
                && x.size.height.to_bits() == y.size.height.to_bits()
                && x.tangent_dx.to_bits() == y.tangent_dx.to_bits()
                && x.top_left.x.to_bits() == y.top_left.x.to_bits()
                && x.top_left.y.to_bits() == y.top_left.y.to_bits()
        })
}

/// Key for the static object-snap-tracking crosses layer.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
pub struct TrackingMarksLayerKey {
    pub bounds: iced::Rectangle,
    pub palette: iced::theme::Palette,
    pub ost_points: Vec<OstTrackPoint>,
}

/// `Program::State` for `SelectionCanvas`: one `CachedOverlayLayer` per
/// static layer of the overlay. The dynamic layers (cursor, marquees,
/// hover feedback) are rebuilt each frame and keep no state.
#[doc(hidden)]
#[derive(Default)]
pub struct SelectionCanvasState {
    pub dividers: CachedOverlayLayer<DividerLayerKey>,
    pub grips: CachedOverlayLayer<GripLayerKey>,
    pub authoring: CachedOverlayLayer<AuthoringLayerKey>,
    pub glyphs: CachedOverlayLayer<GlyphLayerKey>,
    pub tracking_marks: CachedOverlayLayer<TrackingMarksLayerKey>,
}

/// Draw the static constraint-glyph pills (badge, selection ring, symbol)
/// for one frame. Split out of `SelectionCanvas::draw` so the cached layer
/// and the benchmark share exactly one implementation of this path.
/// Returns the number of pill badges emitted — one per entry with a finite
/// anchor; callers ignore it outside the benchmark.
#[doc(hidden)]
pub fn draw_constraint_glyph_layer(
    frame: &mut canvas::Frame,
    glyphs: &[GlyphEntry],
    selected: &[bool],
    palette: &iced::theme::Palette,
) -> usize {
    let mut pills = 0usize;
    let normal_bg = Color::from_rgb8(103, 109, 118);
    let normal_fg = Color::WHITE;
    // A redundant or conflicting constraint gets the danger palette instead
    // of the ordinary primary one — same information a resolver panel would
    // show, surfaced right on the geometry.
    let conflict_bg = palette.danger.base.color;
    let conflict_fg = palette.danger.base.text;
    let selected_ring = palette.primary.strong.color;
    let coincident_bg = Color::from_rgb8(35, 145, 230);
    for (entry, is_selected) in glyphs.iter().zip(selected.iter()) {
        let label: &str = &entry.label;
        if !entry.anchor.x.is_finite() || !entry.anchor.y.is_finite() {
            continue;
        }
        pills += 1;
        let compact_coincident = glyph_is_compact(label);
        let (bg, fg) = if entry.conflicting {
            (conflict_bg, conflict_fg)
        } else if compact_coincident {
            (coincident_bg, normal_fg)
        } else {
            (normal_bg, normal_fg)
        };
        let (top_left, size) = (entry.top_left, entry.size);
        let pill = canvas::Path::rounded_rectangle(
            top_left,
            size,
            (if compact_coincident {
                1.0
            } else {
                size.height * 0.5
            })
            .into(),
        );
        // A dynamic dimension's lock sits bare on the drawing.
        if !is_dynamic_dimension_glyph(label) {
            frame.fill(&pill, bg);
        }
        if *is_selected {
            frame.stroke(
                &pill,
                canvas::Stroke::default()
                    .with_color(selected_ring)
                    .with_width(2.0),
            );
        }
        if !compact_coincident {
            let glyph_center = Point::new(
                top_left.x + size.width * 0.5,
                top_left.y + size.height * 0.5,
            );
            if label == "T" {
                draw_tangent_constraint_glyph(frame, glyph_center, fg);
            } else if label == "G²" {
                draw_smooth_constraint_glyph(frame, glyph_center, fg);
            } else if label == "◎" {
                draw_concentric_constraint_glyph(frame, glyph_center, fg);
            } else if is_dynamic_dimension_glyph(label) {
                draw_fixed_constraint_glyph(frame, glyph_center, fg, bg, false);
            } else if glyph_is_fixed(label) {
                let point = label == crate::scene::parametric_constraints::FIXED_POINT_GLYPH;
                // The object-mode lock reads red, the point-mode one white.
                let lock = if point {
                    fg
                } else {
                    Color::from_rgb8(214, 76, 76)
                };
                draw_fixed_constraint_glyph(frame, glyph_center, lock, bg, point);
            } else if glyph_is_vertical(label) {
                draw_vertical_constraint_glyph(
                    frame,
                    glyph_center,
                    fg,
                    label == crate::scene::parametric_constraints::VERTICAL_POINTS_GLYPH,
                );
            } else {
                // The Equal symbol reads green on its badge, as asked.
                let color = if label == "=" {
                    Color::from_rgb8(72, 199, 116)
                } else {
                    fg
                };
                frame.fill_text(canvas::Text {
                    content: label.to_string(),
                    position: snap_point(glyph_center),
                    color,
                    size: iced::Pixels(GLYPH_SIZE),
                    align_x: iced::alignment::Horizontal::Center.into(),
                    align_y: iced::alignment::Vertical::Center,
                    shaping: iced::advanced::text::Shaping::Advanced,
                    ..Default::default()
                });
            }
        }
    }
    pills
}

/// Count the pill badges [`draw_constraint_glyph_layer`] emits for these
/// entries — one per entry with a finite anchor. Used as the benchmark's
/// renderer-free sink so both timing arms produce the same value.
#[doc(hidden)]
pub fn count_constraint_glyph_pills(glyphs: &[GlyphEntry]) -> usize {
    glyphs
        .iter()
        .filter(|entry| entry.anchor.x.is_finite() && entry.anchor.y.is_finite())
        .count()
}
