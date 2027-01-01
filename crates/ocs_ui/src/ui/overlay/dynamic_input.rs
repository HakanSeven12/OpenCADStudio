//! The Dynamic Input boxes and prompts at the crosshairs.

use super::*;

use crate::command::{DynGuide, DynRole};
use crate::ui::command_line::CursorRow;

const DYN_OFFSET_X: f32 = 14.0;
const DYN_PAD: f32 = 4.0;
const DYN_GAP: f32 = 6.0;
const DYN_FONT: f32 = 11.0;
const DYN_CHAR_W: f32 = DYN_FONT * 0.62;
pub(super) const DYN_BOX_H: f32 = DYN_FONT + DYN_PAD * 2.0;
/// Shaping for Dynamic Input text. The web (WebGL) backend draws all-ASCII
/// text only with Advanced shaping (#117), while NVIDIA's desktop OpenGL
/// driver drew none of the Advanced-shaped box text but kept the Auto-shaped
/// UCS icon letters (#4274). Auto still shapes non-ASCII text (°, CJK
/// prompts) the Advanced way.
#[cfg(target_arch = "wasm32")]
pub(super) const DYN_SHAPING: iced::advanced::text::Shaping = iced::advanced::text::Shaping::Advanced;
#[cfg(not(target_arch = "wasm32"))]
pub(super) const DYN_SHAPING: iced::advanced::text::Shaping = iced::advanced::text::Shaping::Auto;

// On desktop GL even Auto-shaped Dynamic Input text can disappear (#4274).
// Draw the glyphs into the same mesh as the boxes, bypassing the separate
// canvas text pass. WebGL keeps its Advanced shaping workaround (#117).
fn outline_dynamic_text() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::gpu_backend::active_gpu().backend.as_deref() == Some("gl")
    }
    #[cfg(target_arch = "wasm32")]
    {
        false
    }
}

/// One value box in the dynamic-input overlay. Its `role` drives both the
/// label and where the box is placed relative to the step's guide geometry.
#[derive(Clone)]
pub struct DynBox {
    pub label: String,
    pub value: String,
    /// TAB-focused box — keystrokes edit this one.
    pub active: bool,
    /// User has typed a value (the box no longer tracks the cursor).
    pub locked: bool,
    pub role: DynRole,
    /// Optional exact viewport position, used by rotated rectangle dimensions.
    pub center: Option<Point>,
}

/// The points a dynamic input guide is drawn from, in viewport pixels.
#[derive(Clone, Copy)]
pub struct DynPoints {
    pub cursor: Point,
    /// Projected endpoint when a constraint separates it from the crosshair.
    pub guide_end: Option<Point>,
    /// The anchor of the step.
    pub base: Option<Point>,
    /// The far end of the reference line.
    pub reference: Option<Point>,
    /// Where the command wants its label.
    pub label: Option<Point>,
}

pub fn dynamic_input_overlay<'a>(
    points: DynPoints,
    guide: DynGuide,
    boxes: Vec<DynBox>,
    prompt: String,
    tracking_hint: Option<String>,
) -> Element<'a, Message> {
    canvas(DynInputCanvas {
        outline_text: outline_dynamic_text(),
        cursor_screen: points.cursor,
        guide_end: points.guide_end,
        base_screen: points.base,
        ref_screen: points.reference,
        label_screen: points.label,
        guide,
        boxes,
        prompt,
        tracking_hint,
        inline_completion: None,
        suggestions: Vec::new(),
        highlighted: 0,
        bottom_inset: 0.0,
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// A prompt at the cursor with what is typed, and under it the first
/// command matches, `highlighted` the one Enter takes (DYNPROMPT). A click
/// picks a match. The list keeps clear of the `bottom_inset` pixels the
/// command line covers.
pub fn dynamic_prompt_overlay<'a>(
    cursor_screen: Point,
    prompt: String,
    inline_completion: Option<String>,
    suggestions: Vec<CursorRow>,
    highlighted: usize,
    bottom_inset: f32,
) -> Element<'a, Message> {
    canvas(DynInputCanvas {
        outline_text: outline_dynamic_text(),
        cursor_screen,
        guide_end: None,
        base_screen: None,
        ref_screen: None,
        label_screen: None,
        guide: DynGuide::None,
        boxes: Vec::new(),
        prompt,
        tracking_hint: None,
        inline_completion,
        suggestions,
        highlighted,
        bottom_inset,
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

pub(super) struct DynInputCanvas {
    pub(super) outline_text: bool,
    pub(super) cursor_screen: Point,
    pub(super) guide_end: Option<Point>,
    /// Step anchor in viewport pixels (projected `dyn_anchor`). Guided layouts
    /// (polar / radius / axis-delta) need it; `None` falls back to a cursor row.
    pub(super) base_screen: Option<Point>,
    /// Far end of the reference line (projected `dyn_ref`) — for `Perp`.
    pub(super) ref_screen: Option<Point>,
    /// Command-supplied world-space label point projected by the active camera.
    pub(super) label_screen: Option<Point>,
    pub(super) guide: DynGuide,
    pub(super) boxes: Vec<DynBox>,
    /// The active command's current prompt, drawn just above the boxes.
    pub(super) prompt: String,
    /// Active tracking-reference label.
    pub(super) tracking_hint: Option<String>,
    /// Inline completion suffix shown right after `prompt` (#4695).
    pub(super) inline_completion: Option<String>,
    /// Command matches listed under the prompt, each with its icon, and the
    /// highlighted one.
    pub(super) suggestions: Vec<CursorRow>,
    pub(super) highlighted: usize,
    /// Height at the bottom that the command line covers.
    pub(super) bottom_inset: f32,
}

/// Where the pointer stands with the list at the cursor.
#[derive(Default)]
pub(super) struct CursorListState {
    /// The crosshair position the list opened at. It keeps that place until
    /// it closes, wherever the pointer goes. `None`: no move came since.
    pub(super) held: Option<Point>,
    /// The pointer as of the last event: iced gives every event of one batch
    /// the batch's final cursor, and a press must see the move before it.
    pub(super) pointer: Option<Point>,
    /// A left press that began on the list, and the row it was on.
    pub(super) pressed: Option<Option<usize>>,
    /// A button went down in the drawing: until it comes up, the drag owns
    /// the pointer, over the list too.
    drawing_drag: bool,
}

/// The lines and angles of a guide on screen (see `DynInputCanvas::guide_geometry`).
struct GuideGeometry {
    base: Point,
    /// The cursor, no farther from `base` than the viewport can show.
    cursor: Point,
    /// The elbow of the axis deltas.
    corner: Point,
    /// The drawn length and its direction.
    len: f32,
    dx: f32,
    dy: f32,
    /// Across the guide, toward the lower half.
    nx: f32,
    ny: f32,
    /// The arc's reference direction and its sweep to the cursor.
    a_ref: f32,
    sweep: f32,
    /// The perpendicular's end and the offset dimension segment.
    perp_info: Option<(Point, Point, Point)>,
    /// From the measured line to its dimension line (PolarDim).
    dim_offset: (f32, f32),
}

impl DynInputCanvas {
    fn draw_text(&self, frame: &mut canvas::Frame, content: String, pos: Point, color: Color) {
        let text = canvas::Text {
            content,
            position: snap_point(pos),
            color,
            size: iced::Pixels(DYN_FONT),
            shaping: DYN_SHAPING,
            ..Default::default()
        };
        if self.outline_text {
            text.draw_with(|path, color| frame.fill(&path, color));
        } else {
            frame.fill_text(text);
        }
    }

    /// The dotted legs a guide draws from the anchor along its axes to the
    /// cursor. A rectangle draws none: its rubber band is that same box, and
    /// dotted strokes laid over its edges make them read as dashed. Its
    /// width and height boxes stay where they were.
    pub(super) fn axis_legs(guide: DynGuide, base: Point, corner: Point, cursor: Point) -> Option<[Point; 3]> {
        (guide == DynGuide::AxisDelta).then_some([base, corner, cursor])
    }

    fn dotted(theme: &Theme) -> canvas::Stroke<'static> {
        canvas::Stroke {
            width: 1.0,
            style: canvas::Style::Solid(theme.palette().background.neutral.color.scale_alpha(0.9)),
            line_dash: canvas::LineDash {
                segments: &[2.0, 3.0],
                offset: 0,
            },
            ..Default::default()
        }
    }

    pub(super) fn box_content(b: &DynBox) -> String {
        // The label stays in front of a value being typed, and is no part of
        // it. An angle has none: its live value carries the unit marker.
        format!("{}{}", b.label, b.value)
    }

    /// Whether a box of this role shows.
    fn shows(&self, role: DynRole) -> bool {
        self.boxes.iter().any(|b| b.role == role)
    }

    fn box_width(b: &DynBox) -> f32 {
        (Self::box_content(b).len() as f32 * DYN_CHAR_W) + DYN_PAD * 2.0
    }

    /// Slide a box centred at `center` straight away from the crosshair until
    /// it neither covers the aim point nor a box already placed (#1546).
    fn clear_of(center: Point, w: f32, cursor: Point, placed: &[iced::Rectangle]) -> Point {
        const KEEP: f32 = 18.0;
        let hits = |c: Point| {
            let r = iced::Rectangle {
                x: c.x - w * 0.5,
                y: c.y - DYN_BOX_H * 0.5,
                width: w,
                height: DYN_BOX_H,
            };
            r.expand(KEEP).contains(cursor) || placed.iter().any(|p| p.intersects(&r))
        };
        let (mut dx, mut dy) = (center.x - cursor.x, center.y - cursor.y);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1.0 {
            (dx, dy) = (0.0, 1.0);
        } else {
            (dx, dy) = (dx / len, dy / len);
        }
        let mut c = center;
        for _ in 0..60 {
            if !hits(c) {
                break;
            }
            c.x += dx * 4.0;
            c.y += dy * 4.0;
        }
        c
    }

    /// Draw a value box centred at `center`, clamped inside `bounds`.
    fn draw_box(
        &self,
        frame: &mut canvas::Frame,
        b: &DynBox,
        center: Point,
        bounds: iced::Rectangle,
        theme: &Theme,
    ) {
        let content = Self::box_content(b);
        let w = Self::box_width(b);
        let x = (center.x - w * 0.5).clamp(0.0, (bounds.width - w).max(0.0));
        let y = (center.y - DYN_BOX_H * 0.5).clamp(0.0, (bounds.height - DYN_BOX_H).max(0.0));
        let rect = canvas::Path::rectangle(
            Point { x, y },
            Size {
                width: w,
                height: DYN_BOX_H,
            },
        );
        let (fill, border, text) = Self::box_colors(b, theme);
        frame.fill(&rect, fill);
        frame.stroke(
            &rect,
            canvas::Stroke::default()
                .with_color(border)
                .with_width(if b.active { 1.6 } else { 1.0 }),
        );
        self.draw_text(
            frame,
            content,
            Point {
                x: x + DYN_PAD,
                y: y + DYN_PAD,
            },
            text,
        );
    }

    fn box_colors(b: &DynBox, theme: &Theme) -> (Color, Color, Color) {
        let palette = theme.palette();
        if b.active {
            (
                palette.primary.weak.color,
                palette.primary.base.color,
                palette.primary.weak.text,
            )
        } else if b.locked {
            (
                palette.warning.weak.color,
                palette.warning.base.color,
                palette.warning.weak.text,
            )
        } else {
            (
                palette.background.weak.color,
                palette.background.neutral.color,
                palette.background.weak.text,
            )
        }
    }

    /// The prompt pill's width, measured with the font it is drawn in.
    fn prompt_width(&self) -> f32 {
        let font = iced::Font::default();
        let base_w = crate::ui::ribbon::text_width(&self.prompt, DYN_FONT, font);
        let inline_w = self
            .inline_completion
            .as_deref()
            .map_or(0.0, |s| crate::ui::ribbon::text_width(s, DYN_FONT, font));
        base_w + inline_w + DYN_PAD * 2.0
    }

    /// Prompt pill at `pos`.
    fn draw_prompt(&self, frame: &mut canvas::Frame, pos: Point, theme: &Theme) {
        if self.prompt.is_empty() && self.inline_completion.is_none() {
            return;
        }
        let palette = theme.palette();
        let font = iced::Font::default();
        let pw = self.prompt_width();
        let rect = canvas::Path::rectangle(
            pos,
            Size {
                width: pw,
                height: DYN_BOX_H,
            },
        );
        frame.fill(&rect, palette.background.strong.color);
        frame.stroke(
            &rect,
            canvas::Stroke::default()
                .with_color(palette.primary.base.color.scale_alpha(0.9))
                .with_width(1.0),
        );
        let base_w = crate::ui::ribbon::text_width(&self.prompt, DYN_FONT, font);
        self.draw_text(
            frame,
            self.prompt.clone(),
            Point {
                x: pos.x + DYN_PAD,
                y: pos.y + DYN_PAD,
            },
            palette.background.strong.text,
        );
        if let Some(suffix) = &self.inline_completion {
            let suffix_w = crate::ui::ribbon::text_width(suffix, DYN_FONT, font);
            frame.fill_rectangle(
                Point {
                    x: pos.x + DYN_PAD + base_w,
                    y: pos.y + 2.0,
                },
                Size {
                    width: suffix_w,
                    height: (DYN_BOX_H - 4.0).max(1.0),
                },
                palette.primary.base.color.scale_alpha(0.28),
            );
            self.draw_text(
                frame,
                suffix.clone(),
                Point {
                    x: pos.x + DYN_PAD + base_w,
                    y: pos.y + DYN_PAD,
                },
                palette.background.strong.text.scale_alpha(0.75),
            );
        }
    }

    /// The width of a suggestion's icon and the gap after it, as the command
    /// line's list draws them (#4897). None has an icon: no slot.
    fn icon_slot(&self) -> f32 {
        if self.suggestions.iter().any(|row| row.icon.is_some()) {
            DYN_BOX_H - 4.0 + DYN_PAD
        } else {
            0.0
        }
    }

    /// The prompt pill and the list under it, beside the crosshairs at
    /// `anchor`. Where they do not fit, they go to the other side.
    fn prompt_block(&self, anchor: Point, bounds: Size) -> iced::Rectangle {
        let font = iced::Font::default();
        let slot = self.icon_slot();
        let width = self
            .suggestions
            .iter()
            .map(|row| {
                slot + crate::ui::ribbon::text_width(&row.label, DYN_FONT, font) + DYN_PAD * 2.0
            })
            .fold(self.prompt_width(), f32::max);
        let height = DYN_BOX_H * (1 + self.suggestions.len()) as f32;
        // Every row of the list must be in reach of the pointer.
        let bottom = if self.suggestions.is_empty() {
            bounds.height
        } else {
            bounds.height - self.bottom_inset
        };
        let mut x = anchor.x + DYN_OFFSET_X;
        let mut y = anchor.y + DYN_OFFSET_X;
        if x + width > bounds.width {
            x = (anchor.x - width - 4.0).max(0.0);
        }
        if y + height > bottom {
            y = (anchor.y - height - 4.0).max(0.0);
        }
        iced::Rectangle {
            x,
            y,
            width,
            height,
        }
    }

    /// The prompt and the list where they stand now, when a list is open.
    pub(super) fn open_list(&self, state: &CursorListState, bounds: Size) -> Option<iced::Rectangle> {
        (self.boxes.is_empty() && !self.prompt.is_empty() && !self.suggestions.is_empty())
            .then(|| self.prompt_block(state.held.unwrap_or(self.cursor_screen), bounds))
    }

    /// The suggestion at `pos`; none on the prompt above them.
    fn row_at(&self, block: iced::Rectangle, pos: Point) -> Option<usize> {
        let row = ((pos.y - block.y) / DYN_BOX_H).floor() as usize;
        (block.contains(pos) && row > 0 && row <= self.suggestions.len()).then(|| row - 1)
    }

    /// The command matches, one row each, from `pos` down, `hovered` the one
    /// under the pointer.
    fn draw_suggestions(
        &self,
        frame: &mut canvas::Frame,
        pos: Point,
        width: f32,
        hovered: Option<usize>,
        theme: &Theme,
    ) {
        if self.suggestions.is_empty() {
            return;
        }
        let palette = theme.palette();
        let icon = DYN_BOX_H - 4.0;
        let slot = self.icon_slot();
        let list = canvas::Path::rectangle(
            pos,
            Size {
                width,
                height: DYN_BOX_H * self.suggestions.len() as f32,
            },
        );
        frame.fill(&list, palette.background.base.color);
        frame.stroke(
            &list,
            canvas::Stroke::default()
                .with_color(palette.background.strong.color)
                .with_width(1.0),
        );
        for (
            row,
            CursorRow {
                icon: bytes, label, ..
            },
        ) in self.suggestions.iter().enumerate()
        {
            let y = pos.y + DYN_BOX_H * row as f32;
            let lit = row == self.highlighted;
            let (fill, text) = if lit {
                (Some(palette.primary.weak.color), palette.primary.weak.text)
            } else if hovered == Some(row) {
                (
                    Some(crate::ui::style::chrome::hover(theme)),
                    crate::ui::style::chrome::strong(theme),
                )
            } else {
                (None, palette.background.base.text)
            };
            if let Some(fill) = fill {
                frame.fill_rectangle(
                    Point { x: pos.x, y },
                    Size {
                        width,
                        height: DYN_BOX_H,
                    },
                    fill,
                );
            }
            if let Some(bytes) = bytes {
                let square = iced::Rectangle::new(
                    snap_point(Point { x: pos.x + DYN_PAD, y: y + 2.0 }),
                    Size::new(icon, icon),
                );
                if !crate::ui::user_commands::draw(bytes, frame, square, theme) {
                    frame.draw_svg(square, crate::ui::icons::semantic_svg(bytes, theme, icon));
                }
            }
            self.draw_text(
                frame,
                label.clone(),
                Point {
                    x: pos.x + DYN_PAD + slot,
                    y: y + DYN_PAD,
                },
                text,
            );
        }
    }

    /// What row `row` of the list does, in a box beside the list at that
    /// row (left of it when the right has no room), wrapped to a few words a
    /// line.
    fn draw_summary(&self, frame: &mut canvas::Frame, block: iced::Rectangle, row: usize, bounds: Size, theme: &Theme) {
        const MAX_W: f32 = 280.0;
        let Some(summary) = self.suggestions.get(row).and_then(|r| r.summary.as_deref()) else {
            return;
        };
        let font = iced::Font::default();
        let width_of = |s: &str| crate::ui::ribbon::text_width(s, DYN_FONT, font);
        let mut lines: Vec<String> = Vec::new();
        for word in summary.split_whitespace() {
            match lines.last_mut() {
                Some(line) if width_of(&format!("{line} {word}")) <= MAX_W => {
                    line.push(' ');
                    line.push_str(word);
                }
                _ => lines.push(word.to_owned()),
            }
        }
        let width = lines.iter().map(|l| width_of(l)).fold(0.0, f32::max) + DYN_PAD * 2.0;
        let height = DYN_FONT * 1.3 * lines.len() as f32 + DYN_PAD * 2.0;
        let mut x = block.x + block.width + 4.0;
        if x + width > bounds.width {
            x = (block.x - width - 4.0).max(0.0);
        }
        let y = (block.y + DYN_BOX_H * (row + 1) as f32).min(bounds.height - height).max(0.0);
        let palette = theme.palette();
        let rect = canvas::Path::rectangle(Point { x, y }, Size { width, height });
        frame.fill(&rect, palette.background.base.color);
        frame.stroke(&rect, canvas::Stroke::default().with_color(palette.background.strong.color).with_width(1.0));
        for (k, line) in lines.into_iter().enumerate() {
            let at = Point { x: x + DYN_PAD, y: y + DYN_PAD + DYN_FONT * 1.3 * k as f32 };
            self.draw_text(frame, line, at, crate::ui::style::readable::muted_text(theme));
        }
    }

    fn draw_tracking_hint(&self, frame: &mut canvas::Frame, pos: Point, theme: &Theme) {
        let Some(text) = self.tracking_hint.as_deref() else {
            return;
        };

        let palette = theme.palette();
        let pw = (text.len() as f32 * DYN_CHAR_W) + DYN_PAD * 2.0;

        let rect = canvas::Path::rectangle(
            pos,
            Size {
                width: pw,
                height: DYN_BOX_H,
            },
        );

        frame.fill(&rect, palette.background.strong.color);

        frame.stroke(
            &rect,
            canvas::Stroke::default()
                .with_color(palette.primary.base.color.scale_alpha(0.9))
                .with_width(1.0),
        );

        self.draw_text(
            frame,
            text.to_string(),
            Point {
                x: pos.x + DYN_PAD,
                y: pos.y + DYN_PAD,
            },
            palette.background.strong.text,
        );
    }

    /// The lines and angles of the guide from `base` to the cursor.
    fn guide_geometry(&self, bounds: iced::Rectangle, base: Point) -> GuideGeometry {
        let cursor_raw = self.guide_end.unwrap_or(self.cursor_screen);
        let (vx, vy) = (cursor_raw.x - base.x, cursor_raw.y - base.y);
        let raw_len = (vx * vx + vy * vy).sqrt().max(1.0);
        let (dx, dy) = (vx / raw_len, vy / raw_len);
        // Clamp the drawn length to just past the viewport.
        //
        // These guides are dotted, and a dash pattern is measured in PIXELS: the
        // tessellator emits a quad every few pixels, so the cost scales with a
        // guide's screen length, not with what it represents. Typing a large
        // distance (5000000 into the value box) projects the cursor millions of
        // pixels away — millions of quads, gigabytes of them — and the process
        // dies building a frame whose content is off-screen anyway (#406).
        //
        // Everything past the viewport edge is invisible, so dropping it costs
        // nothing: `dx`/`dy` keep the true direction, the angle and every
        // read-out are computed from `raw_len` above, and only the tail nobody
        // can see is cut. Clamping `cursor` here bounds every guide below —
        // they all derive from it.
        let len = raw_len.min(bounds.width.hypot(bounds.height) * 1.5);
        let cursor = Point {
            x: base.x + dx * len,
            y: base.y + dy * len,
        };
        // Perpendicular pointing to the lower half so labels sit under the line.
        let (mut nx, mut ny) = (-dy, dx);
        if ny < 0.0 {
            nx = -nx;
            ny = -ny;
        }
        // Polar arc reference direction: a supplied reference point (e.g. the
        // ROTATE reference), else the +X axis. The arc sweeps the short way
        // from that reference to the cursor.
        let a_cur = dy.atan2(dx);
        let a_ref = self
            .ref_screen
            .map(|r| (r.y - base.y).atan2(r.x - base.x))
            .unwrap_or(0.0);
        let mut sweep = a_cur - a_ref;
        while sweep > std::f32::consts::PI {
            sweep -= std::f32::consts::TAU;
        }
        while sweep <= -std::f32::consts::PI {
            sweep += std::f32::consts::TAU;
        }
        let corner = Point {
            x: cursor.x,
            y: base.y,
        }; // axis-delta elbow

        // Perp / PerpDim: perpendicular direction to the reference line, the
        // measured endpoint along it (`end`), and an offset dimension segment
        // (`off_base`→`off_end`) drawn clear of the edge for PerpDim.
        let perp_info = self.ref_screen.map(|r| {
            let (ax, ay) = (r.x - base.x, r.y - base.y);
            let al = (ax * ax + ay * ay).sqrt().max(1.0);
            let (ux, uy) = (ax / al, ay / al); // axis unit (base → ref)
            let (px, py) = (-uy, ux); // perpendicular unit
            let signed = (cursor.x - base.x) * px + (cursor.y - base.y) * py;
            let end = Point {
                x: base.x + px * signed,
                y: base.y + py * signed,
            };
            const OFF: f32 = 16.0; // dimension offset, away from the reference
            let off_base = Point {
                x: base.x - ux * OFF,
                y: base.y - uy * OFF,
            };
            let off_end = Point {
                x: end.x - ux * OFF,
                y: end.y - uy * OFF,
            };
            (end, off_base, off_end)
        });

        // PolarDim: the length's dimension line, clear of the measured line on
        // the side away from the arc.
        const DIM_OFF: f32 = 48.0;
        let side = if sweep < 0.0 { -1.0 } else { 1.0 };
        let (ox, oy) = (-dy * side * DIM_OFF, dx * side * DIM_OFF);
        GuideGeometry {
            base,
            cursor,
            corner,
            len,
            dx,
            dy,
            nx,
            ny,
            a_ref,
            sweep,
            perp_info,
            dim_offset: (ox, oy),
        }
    }

    /// The dotted lines that show what the boxes measure.
    fn draw_guide(&self, frame: &mut canvas::Frame, theme: &Theme, g: &GuideGeometry) {
        let &GuideGeometry {
            base,
            cursor,
            corner,
            len,
            a_ref,
            sweep,
            perp_info,
            dim_offset: (ox, oy),
            ..
        } = g;
        let construction = self.guide.is_arc_construction();
        let dotted = || {
            if construction {
                canvas::Stroke {
                    width: 1.0,
                    style: canvas::Style::Solid(theme.palette().background.base.text.scale_alpha(0.74)),
                    line_dash: canvas::LineDash { segments: &[1.6, 2.4], offset: 0 },
                    ..Default::default()
                }
            } else {
                Self::dotted(theme)
            }
        };
        if construction {
            // A temporary screen-space vector, never a selectable drawing
            // entity. Long dashes distinguish it from the dimension lines.
            let ink = if theme.palette().background.base.color.r < 0.5 {
                Color::from_rgb8(255, 196, 60)
            } else {
                Color::from_rgb8(176, 102, 0)
            };
            let vector = canvas::Stroke {
                style: canvas::Style::Solid(ink),
                width: 1.2,
                line_dash: canvas::LineDash { segments: &[17.0, 6.0], offset: 0 },
                ..Default::default()
            };
            frame.stroke(&canvas::Path::line(base, cursor), vector);
        }
        match self.guide {
            DynGuide::ArcMeasure => {}
            DynGuide::Polar | DynGuide::PolarDim | DynGuide::ArcDim
            | DynGuide::ArcDirection | DynGuide::ArcSweep | DynGuide::ArcContinuation => {
                // A hot grip's guide draws what its boxes measure.
                let dimensioned = self.guide != DynGuide::Polar;
                if self.guide == DynGuide::ArcDim && self.shows(DynRole::Radius) {
                    let radius = canvas::Path::line(base, cursor);
                    frame.stroke(&radius, Self::dotted(theme));
                }
                if matches!(self.guide, DynGuide::PolarDim | DynGuide::ArcContinuation)
                    && (self.shows(DynRole::Distance) || self.shows(DynRole::LengthChange))
                {
                    let dim = canvas::Path::new(|p| {
                        p.move_to(base);
                        p.line_to(Point { x: base.x + ox, y: base.y + oy });
                        p.line_to(Point { x: cursor.x + ox, y: cursor.y + oy });
                        p.line_to(cursor);
                    });
                    frame.stroke(&dim, dotted());
                }
                if !dimensioned
                    || self.shows(DynRole::Angle)
                    || self.shows(DynRole::AngleChange)
                {
                    // Reference line along `a_ref` (the +X axis, or the supplied
                    // reference direction), then the arc from it to the cursor.
                    let href = canvas::Path::new(|p| {
                        p.move_to(base);
                        p.line_to(Point {
                            x: base.x + a_ref.cos() * len,
                            y: base.y + a_ref.sin() * len,
                        });
                    });
                    frame.stroke(&href, dotted());
                    let arc = canvas::Path::new(|p| {
                        let steps = if construction {
                            (sweep.abs() * len / 8.0).ceil().clamp(8.0, 512.0) as usize
                        } else {
                            48
                        };
                        for k in 0..=steps {
                            let a = a_ref + sweep * (k as f32 / steps as f32);
                            let pt = Point {
                                x: base.x + a.cos() * len,
                                y: base.y + a.sin() * len,
                            };
                            if k == 0 {
                                p.move_to(pt);
                            } else {
                                p.line_to(pt);
                            }
                        }
                    });
                    frame.stroke(&arc, dotted());
                }
            }
            DynGuide::Radius => {
                let line = canvas::Path::new(|p| {
                    p.move_to(base);
                    p.line_to(cursor);
                });
                frame.stroke(&line, Self::dotted(theme));
            }
            DynGuide::Perp => {
                if let Some((end, _, _)) = perp_info {
                    // The measured semi-axis: anchor → perpendicular endpoint.
                    let line = canvas::Path::new(|p| {
                        p.move_to(base);
                        p.line_to(end);
                    });
                    frame.stroke(&line, Self::dotted(theme));
                }
            }
            DynGuide::PerpDim => {
                if let Some((end, ob, oe)) = perp_info {
                    // Dimension segment offset off the edge, with extension
                    // lines back to the two measured corners.
                    let dim = canvas::Path::new(|p| {
                        p.move_to(ob);
                        p.line_to(oe);
                    });
                    frame.stroke(&dim, Self::dotted(theme));
                    let ext = canvas::Path::new(|p| {
                        p.move_to(base);
                        p.line_to(ob);
                        p.move_to(end);
                        p.line_to(oe);
                    });
                    frame.stroke(&ext, Self::dotted(theme));
                }
            }
            DynGuide::AxisDelta | DynGuide::RectSides => {
                if let Some([from, via, to]) = Self::axis_legs(self.guide, base, corner, cursor) {
                    let legs = canvas::Path::new(|p| {
                        p.move_to(from);
                        p.line_to(via);
                        p.line_to(to);
                    });
                    frame.stroke(&legs, Self::dotted(theme));
                }
            }
            DynGuide::None => {}
        }
    }

    /// Where the box `b` goes by its role; `on_arc` is the place of an angle's.
    fn box_center(&self, b: &DynBox, on_arc: Point, g: &GuideGeometry) -> Point {
        let &GuideGeometry {
            base,
            cursor,
            corner,
            len,
            dx,
            dy,
            nx,
            ny,
            perp_info,
            dim_offset: (ox, oy),
            ..
        } = g;
        match b.role {
            DynRole::Angle => on_arc,
            // Right of the crosshair, where the end is placed.
            DynRole::LengthChange => Point {
                x: cursor.x + 20.0 + Self::box_width(b) * 0.5,
                y: cursor.y,
            },
            // With the angle, under its box. Never beside the crosshair: a
            // plain number there reads as the length change.
            DynRole::AngleChange => Point {
                x: on_arc.x,
                y: if self.shows(DynRole::Angle) {
                    on_arc.y + DYN_BOX_H + DYN_GAP
                } else {
                    on_arc.y
                },
            },
            DynRole::Distance if matches!(self.guide, DynGuide::PolarDim | DynGuide::ArcContinuation) => Point {
                x: base.x + dx * len * 0.5 + ox,
                y: base.y + dy * len * 0.5 + oy,
            },
            DynRole::X | DynRole::Width => Point {
                x: (base.x + cursor.x) * 0.5,
                y: if self.guide == DynGuide::RectSides {
                    base.y - (cursor.y - base.y).signum() * 14.0
                } else {
                    base.y + 14.0
                },
            },
            DynRole::Y | DynRole::Height => Point {
                x: if self.guide == DynGuide::RectSides {
                    corner.x + (cursor.x - base.x).signum() * 18.0
                } else {
                    corner.x + 18.0
                },
                y: (base.y + cursor.y) * 0.5,
            },
            _ => match (self.guide, perp_info) {
                // Perpendicular measure: on the measured segment / dim line.
                (DynGuide::PerpDim, Some((_, ob, oe))) => Point {
                    x: (ob.x + oe.x) * 0.5 + 8.0,
                    y: (ob.y + oe.y) * 0.5,
                },
                (DynGuide::Perp, Some((end, _, _))) => Point {
                    x: (base.x + end.x) * 0.5 + 8.0,
                    y: (base.y + end.y) * 0.5,
                },
                // Distance / Radius / Diameter and anything else ride the line.
                _ => Point {
                    x: base.x + dx * len * 0.5 + nx * 16.0,
                    y: base.y + dy * len * 0.5 + ny * 16.0,
                },
            },
        }
    }

    /// Guided layout: draw the guide geometry anchored at `base`, then place
    /// each box according to its role.
    fn draw_guided(
        &self,
        frame: &mut canvas::Frame,
        bounds: iced::Rectangle,
        base: Point,
        theme: &Theme,
    ) {
        let g = self.guide_geometry(bounds, base);
        // ── Guide geometry ──
        self.draw_guide(frame, theme, &g);

        // ── Box placement by role ──
        // An angle's box: inside its arc, half way along.
        let on_arc = self.label_screen.unwrap_or_else(|| {
            let a_mid = g.a_ref + g.sweep * 0.5;
            if self.guide.is_arc_construction() {
                return Point::new(base.x + a_mid.cos() * g.len, base.y + a_mid.sin() * g.len);
            }
            let r = (g.len - DYN_BOX_H * 2.0).max(g.len * 0.5);
            Point {
                x: base.x + a_mid.cos() * r - g.nx * 18.0,
                y: base.y + a_mid.sin() * r - g.ny * 18.0,
            }
        });
        let mut placed: Vec<iced::Rectangle> = Vec::with_capacity(self.boxes.len());
        let construction = self.guide.is_arc_construction();
        for b in &self.boxes {
            let center = b.center.unwrap_or_else(|| self.box_center(b, on_arc, &g));
            let w = Self::box_width(b);
            let center = Self::clear_of(center, w, g.cursor, &placed);
            let center = if construction {
                Self::clear_of(center, w, self.cursor_screen, &placed)
            } else {
                center
            };
            placed.push(iced::Rectangle {
                x: center.x - w * 0.5,
                y: center.y - DYN_BOX_H * 0.5,
                width: w,
                height: DYN_BOX_H,
            });
            self.draw_box(frame, b, center, bounds, theme);
        }
        // The text follows the real cursor. The geometry above follows the
        // snapped point, which may be well away from it with ORTHO on.
        if construction && !self.prompt.is_empty() {
            let mut r = self.prompt_block(self.cursor_screen, bounds.size());
            // Prefer the side beyond the pick, clear of the measured ray.
            if self.cursor_screen.y < base.y && self.cursor_screen.y >= DYN_OFFSET_X + r.height {
                r.y = self.cursor_screen.y - DYN_OFFSET_X - r.height;
            }
            let dy = if r.y > self.cursor_screen.y { 1.0 } else { -1.0 };
            let row = DYN_BOX_H + DYN_GAP;
            let reserved = if self.tracking_hint.is_some() { row } else { 0.0 };
            for n in [0., 1., -2., 2., -3.] {
                let y = r.y + dy * n * row + dy * reserved;
                let candidate = iced::Rectangle { y, ..r };
                if y >= 0. && y + r.height <= bounds.height
                    && !placed.iter().any(|b| candidate.intersects(b))
                    && !candidate.expand(5.).contains(g.cursor)
                {
                    r = candidate;
                    break;
                }
            }
            self.draw_prompt(frame, Point::new(r.x, r.y), theme);
        }
        // Keep the tracking hint near the crosshair in guided layouts.
        if let Some(text) = self.tracking_hint.as_deref() {
            let hw = (text.len() as f32 * DYN_CHAR_W) + DYN_PAD * 2.0;

            let mut hx = self.cursor_screen.x + DYN_OFFSET_X;
            let mut hy = self.cursor_screen.y + DYN_OFFSET_X;

            if hx + hw > bounds.width {
                hx = (self.cursor_screen.x - hw - 4.0).max(0.0);
            }

            if hy + DYN_BOX_H > bounds.height {
                hy = (self.cursor_screen.y - DYN_BOX_H - 4.0).max(0.0);
            }

            self.draw_tracking_hint(frame, Point { x: hx, y: hy }, theme);
        }
    }

    /// Fallback row layout near the cursor (no anchor / `None` guide).
    fn draw_row(&self, frame: &mut canvas::Frame, bounds: iced::Rectangle, theme: &Theme) {
        let texts: Vec<String> = self
            .boxes
            .iter()
            .map(|b| {
                if b.label.is_empty() {
                    b.value.clone()
                } else {
                    format!("{}:{}", b.label, b.value)
                }
            })
            .collect();
        let widths: Vec<f32> = texts
            .iter()
            .map(|t| (t.len() as f32 * DYN_CHAR_W) + DYN_PAD * 2.0)
            .collect();
        let total_w: f32 = widths.iter().sum::<f32>() + DYN_GAP * (self.boxes.len() as f32 - 1.0);

        // Offset the block off the crosshair by the same gap horizontally and
        // vertically; the prompt sits a gap below the horizontal axis and the
        // value boxes a further gap below the prompt.
        let pad = DYN_OFFSET_X;
        let has_prompt = !self.prompt.is_empty();
        let prompt_w = self.prompt_width();
        let block_w = total_w.max(if has_prompt { prompt_w } else { 0.0 });
        let mut bx = self.cursor_screen.x + pad;
        let mut py = self.cursor_screen.y + pad;
        let mut by = if has_prompt { py + DYN_BOX_H + pad } else { py };
        if bx + block_w > bounds.width {
            bx = (self.cursor_screen.x - block_w - 4.0).max(0.0);
        }
        if by + DYN_BOX_H > bounds.height {
            // Flip the block above the cursor, keeping the same gaps.
            by = (self.cursor_screen.y - pad - DYN_BOX_H).max(0.0);
            py = (by - pad - DYN_BOX_H).max(0.0);
        }
        if has_prompt {
            self.draw_prompt(frame, Point { x: bx, y: py }, theme);
        }

        let mut x = bx;
        for (i, b) in self.boxes.iter().enumerate() {
            let w = widths[i];
            if b.role == DynRole::Angle {
                if let Some(center) = self.label_screen {
                    self.draw_box(frame, b, center, bounds, theme);
                    x += w + DYN_GAP;
                    continue;
                }
            }
            let rect = canvas::Path::rectangle(
                Point { x, y: by },
                Size {
                    width: w,
                    height: DYN_BOX_H,
                },
            );
            let (fill, border, text) = Self::box_colors(b, theme);
            frame.fill(&rect, fill);
            frame.stroke(
                &rect,
                canvas::Stroke::default()
                    .with_color(border)
                    .with_width(if b.active { 1.6 } else { 1.0 }),
            );
            self.draw_text(
                frame,
                texts[i].clone(),
                Point {
                    x: x + DYN_PAD,
                    y: by + DYN_PAD,
                },
                text,
            );
            x += w + DYN_GAP;
        }
        // Place the tracking hint below the value row.
        if self.tracking_hint.is_some() {
            let mut hy = by + DYN_BOX_H + 3.0;

            // Move above when bottom space is insufficient.
            if hy + DYN_BOX_H > bounds.height {
                hy = (py - DYN_BOX_H - 3.0).max(0.0);
            }

            self.draw_tracking_hint(frame, Point { x: bx, y: hy }, theme);
        }
    }
}

impl canvas::Program<Message> for DynInputCanvas {
    type State = CursorListState;

    /// The open list takes the pointer while it is on the list: the events it
    /// captures do not reach the drawing. All others pass through.
    fn update(
        &self,
        state: &mut CursorListState,
        event: &iced::Event,
        bounds: iced::Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        use iced::touch::Event as Touch;
        use mouse::{Button, Event as Mouse};
        match event {
            iced::Event::Mouse(Mouse::CursorMoved { position })
            | iced::Event::Touch(
                Touch::FingerPressed { position, .. }
                | Touch::FingerMoved { position, .. }
                | Touch::FingerLifted { position, .. },
            ) => state.pointer = Some(*position),
            iced::Event::Mouse(Mouse::CursorLeft) => state.pointer = None,
            _ => {}
        }
        // A menu or panel above the list owns the pointer while it is on it.
        let local = state
            .pointer
            .or_else(|| cursor.position())
            .filter(|at| bounds.contains(*at) && !cursor.is_levitating())
            .map(|at| Point::new(at.x - bounds.x, at.y - bounds.y));
        let block = self.open_list(state, bounds.size());
        let on_list = block.zip(local).filter(|(block, at)| block.contains(*at));
        match event {
            iced::Event::Mouse(Mouse::ButtonReleased(Button::Left))
            | iced::Event::Touch(Touch::FingerLifted { .. } | Touch::FingerLost { .. })
                if state.pressed.is_some() =>
            {
                let pressed = state.pressed.take().flatten();
                let picked = on_list
                    .and_then(|(block, at)| self.row_at(block, at))
                    .filter(|row| {
                        pressed == Some(*row)
                            && !matches!(event, iced::Event::Touch(Touch::FingerLost { .. }))
                    });
                Some(match picked {
                    Some(row) => canvas::Action::publish(Message::CommandLine(
                        self.suggestions[row].pick.clone(),
                    ))
                    .and_capture(),
                    None => canvas::Action::capture(),
                })
            }
            iced::Event::Mouse(Mouse::ButtonReleased(_)) => {
                state.drawing_drag = false;
                None
            }
            iced::Event::Mouse(Mouse::ButtonPressed(Button::Left))
            | iced::Event::Touch(Touch::FingerPressed { .. })
                if on_list.is_some() && !state.drawing_drag =>
            {
                state.pressed = on_list.map(|(block, at)| self.row_at(block, at));
                Some(canvas::Action::capture())
            }
            iced::Event::Mouse(Mouse::ButtonPressed(_)) => {
                state.drawing_drag = on_list.is_none();
                None
            }
            iced::Event::Mouse(Mouse::CursorMoved { .. })
            | iced::Event::Touch(Touch::FingerMoved { .. })
                if block.is_some() && !state.drawing_drag =>
            {
                state.held.get_or_insert(self.cursor_screen);
                on_list.map(|_| canvas::Action::request_redraw().and_capture())
            }
            _ => {
                if block.is_none() {
                    state.held = None;
                }
                None
            }
        }
    }

    fn mouse_interaction(
        &self,
        state: &CursorListState,
        bounds: iced::Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        // Any other answer than `None` takes the pointer from the layers
        // below, the crosshairs included.
        let Some((block, at)) = self
            .open_list(state, bounds.size())
            .zip(cursor.position_in(bounds))
            .filter(|(block, at)| block.contains(*at) && !state.drawing_drag)
        else {
            return mouse::Interaction::None;
        };
        match self.row_at(block, at) {
            Some(_) => mouse::Interaction::Pointer,
            None => mouse::Interaction::Idle,
        }
    }

    fn draw(
        &self,
        state: &CursorListState,
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: iced::Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());

        // No boxes — just the prompt pill near the cursor.
        if self.boxes.is_empty() {
            if !self.prompt.is_empty() {
                let block = self
                    .open_list(state, bounds.size())
                    .unwrap_or_else(|| self.prompt_block(self.cursor_screen, bounds.size()));
                let (px, py) = (block.x, block.y);
                self.draw_prompt(&mut frame, Point { x: px, y: py }, theme);

                if self.tracking_hint.is_some() {
                    let hint_y = py + DYN_BOX_H + 3.0;

                    self.draw_tracking_hint(&mut frame, Point { x: px, y: hint_y }, theme);
                }
                let hovered = cursor
                    .position_in(bounds)
                    .filter(|_| !state.drawing_drag)
                    .and_then(|at| self.row_at(block, at));
                self.draw_suggestions(
                    &mut frame,
                    Point {
                        x: px,
                        y: py + DYN_BOX_H,
                    },
                    block.width,
                    hovered,
                    theme,
                );
                self.draw_summary(&mut frame, block, hovered.unwrap_or(self.highlighted), bounds.size(), theme);
            }
            return vec![frame.into_geometry()];
        }

        // Guided layouts need the anchor; without it fall back to a cursor row.
        match (self.guide, self.base_screen) {
            (DynGuide::None, _) | (_, None) => self.draw_row(&mut frame, bounds, theme),
            (_, Some(base)) => self.draw_guided(&mut frame, bounds, base, theme),
        }
        vec![frame.into_geometry()]
    }
}
