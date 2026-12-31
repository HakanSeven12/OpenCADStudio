//! The editor's own drawing of the MText: strokes, selection, ruler and caret.

use super::*;
use iced::widget::canvas::{Frame, Path, Stroke};

pub(in crate::app) const MTEXT_PREVIEW_PAD: f32 = 12.0;

pub(in crate::app) const MTEXT_PREVIEW_EM_PX: f32 = 15.0;

/// A polyline of the preview: its points, colour and pen width.
pub(super) type PreviewStroke = (Vec<(f32, f32)>, Color, f32);

/// Canvas program that renders the tessellated MText strokes inside the
/// editor's own preview area (never on the drawing). Strokes lie in the
/// world XY plane; the program fits + vertically flips them into the box.
pub(super) struct MTextPreview {
    /// Disconnected polylines as (x, y) world points + colour (NaN-split done).
    pub(super) segments: Vec<PreviewStroke>,
    /// Filled glyph triangles of TrueType text (three points each) and their
    /// colour; the outline strokes alone left the letters hollow.
    pub(super) fills: Vec<(Vec<(f32, f32)>, Color)>,
    /// Per-visible-character boxes (world frame) for click-to-select.
    pub(super) boxes: Vec<crate::entities::text_support::GlyphBox>,
    /// Current selection as a visible-char range.
    pub(super) sel: Option<(usize, usize)>,
    /// Caret position as a visible-char offset.
    pub(super) caret: usize,
    /// Whether the caret is in its visible blink phase.
    pub(super) caret_on: bool,
    /// World-space min corner (bbox) and pixels-per-world-unit scale.
    pub(super) minx: f32,
    pub(super) miny: f32,
    pub(super) scale: f32,
    pub(super) content_h: f32,
    /// The box-width ruler above the text; absent on a turned preview.
    pub(super) ruler: Option<BoxRuler>,
    /// The caret paragraph's tab stops on the ruler: kind (`L`, `C`, `R`,
    /// `D`) and distance from the box's left edge, in layout units.
    pub(super) tabs: Vec<(char, f32)>,
    /// The text's rotation (cos, sin). Strokes and glyph boxes are laid out
    /// upright; the preview turns them only when drawing, and turns pointer
    /// positions back, so caret and selection stay in the layout frame.
    pub(super) rotation: (f32, f32),
    pub(super) cell: Option<crate::app::table_cell_edit::CellCanvas>,
    pub(super) inplace: bool,
    pub(super) translucent: bool,
    /// The misspelled words, underlined (visible ranges).
    pub(super) marks: Vec<(usize, usize)>,
    /// The fields' text (visible ranges), shaded gray under FIELDDISPLAY.
    pub(super) fields: Vec<(usize, usize)>,
    /// The selection's fill (None: the theme's).
    pub(super) highlight: Option<Color>,
    /// The in-place box is filled (Show Background).
    pub(super) background: bool,
}

/// Height of the box-width ruler band at the top of the preview.
pub(in crate::app) const MTEXT_RULER_H: f32 = 18.0;

/// How near (px) to the handle a press grabs it.
const RULER_GRAB_PX: f32 = 7.0;

/// The text box along the ruler, in layout units, and its draggable edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BoxRuler {
    pub(super) left: f32,
    pub(super) right: f32,
    /// Width change per unit the handle moves: 1 left-attached (right edge),
    /// 2 centred (both edges), -1 right-attached (the left edge moves).
    pub(super) growth: f32,
}

impl BoxRuler {
    pub(super) fn handle(&self) -> f32 {
        if self.growth < 0.0 {
            self.left
        } else {
            self.right
        }
    }
}

/// The full height of the text line a glyph box sits on: the box spans the
/// cap height only, so descenders, accents and the line gap are added, and
/// a line never reaches into its neighbour's band.
pub(super) fn line_band(
    boxes: &[crate::entities::text_support::GlyphBox],
    b: &crate::entities::text_support::GlyphBox,
) -> (f32, f32) {
    let h = (b.ymax - b.ymin).max(f32::EPSILON);
    let mut low = b.ymin - 0.35 * h;
    let mut high = b.ymax + 0.2 * h;
    for other in boxes {
        if other.ymax <= b.ymin {
            low = low.max((other.ymax + b.ymin) * 0.5);
        } else if other.ymin >= b.ymax {
            high = high.min((other.ymin + b.ymax) * 0.5);
        }
    }
    (low, high)
}

/// Rotate a layout-frame point by the text's rotation.
pub(super) fn turn((cos, sin): (f32, f32), x: f32, y: f32) -> (f32, f32) {
    (x * cos - y * sin, x * sin + y * cos)
}

impl MTextPreview {
    /// Screen point of a layout-frame point: turned by the rotation, drawn
    /// at the real size, Y flipped (world up → screen down).
    fn to_screen(&self, x: f32, y: f32) -> iced::Point {
        let (x, y) = turn(self.rotation, x, y);
        if let Some(cell) = self.cell {
            return cell.project(x, y);
        }
        iced::Point::new(
            MTEXT_PREVIEW_PAD + (x - self.minx) * self.scale,
            self.content_h - (MTEXT_PREVIEW_PAD + (y - self.miny) * self.scale),
        )
    }

    /// Whether a point (bounds-local px) grabs the ruler handle.
    fn on_handle(&self, p: iced::Point) -> bool {
        if self.inplace {
            if let (Some(cell), Some(ruler)) = (self.cell, self.ruler) {
                let handle = if ruler.growth < 0.0 {
                    cell.corners[0]
                } else {
                    cell.corners[1]
                };
                let d = p - handle;
                return d.x.hypot(d.y) <= 10.0;
            }
        }
        p.y <= MTEXT_RULER_H
            && self
                .ruler
                .is_some_and(|r| (p.x - self.to_screen(r.handle(), 0.0).x).abs() <= RULER_GRAB_PX)
    }

    /// The width a drag reaches after moving `dx` px from where it started.
    fn dragged_width(&self, start_width: f32, dx: f32) -> Option<f64> {
        let ruler = self.ruler?;
        let width = start_width + ruler.growth * dx / self.scale;
        Some(f64::from(width.max(self.scale.recip())))
    }

    /// Visible-char offset (0..=N) nearest the cursor point (bounds-local px).
    fn offset_at(&self, p: iced::Point) -> usize {
        if self.boxes.is_empty() {
            return 0;
        }
        let (rx, ry) = if let Some(cell) = self.cell {
            cell.unproject(p)
        } else {
            (
                self.minx + (p.x - MTEXT_PREVIEW_PAD) / self.scale,
                self.miny + (self.content_h - p.y - MTEXT_PREVIEW_PAD) / self.scale,
            )
        };
        let (wx, wy) = turn((self.rotation.0, -self.rotation.1), rx, ry);
        let mut best = 0usize;
        let mut best_d = f32::MAX;
        for b in &self.boxes {
            let dx = if wx < b.xmin {
                b.xmin - wx
            } else if wx > b.xmax {
                wx - b.xmax
            } else {
                0.0
            };
            let dy = if wy < b.ymin {
                b.ymin - wy
            } else if wy > b.ymax {
                wy - b.ymax
            } else {
                0.0
            };
            let d = dy * 1000.0 + dx; // prefer the correct line first
            if d < best_d {
                best_d = d;
                if b.is_rtl {
                    if wx < (b.xmin + b.xmax) * 0.5 {
                        best = b.vis + 1;
                    } else {
                        best = b.vis;
                    }
                } else {
                    best = b.vis;
                    // After the glyph centre → caret sits after this char.
                    // A line's zero-width start slot is a caret place itself.
                    if b.xmax > b.xmin && wx > (b.xmin + b.xmax) * 0.5 {
                        best = b.vis + 1;
                    }
                }
            }
        }
        best
    }
}

#[derive(Default)]
pub(super) struct MTextPreviewState {
    /// The glyph strokes and fills, tessellated once per change of the text
    /// or its placement rather than on every frame (#5070).
    glyphs: iced::widget::canvas::Cache,
    glyphs_key: std::cell::Cell<u64>,
    dragging: bool,
    /// A ruler drag: where it started (px) and the box width then.
    width_drag: Option<(f32, f32)>,
    /// A drag of the box's height: the frame it started in, where, and the
    /// height then. The frame moves with the text while the box grows.
    height_drag: Option<(crate::app::table_cell_edit::CellCanvas, f32, f32)>,
}

impl iced::widget::canvas::Program<Message> for MTextPreview {
    type State = MTextPreviewState;

    fn update(
        &self,
        state: &mut MTextPreviewState,
        event: &iced::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<iced::widget::canvas::Action<Message>> {
        use iced::mouse::{Button, Event as Me};
        use iced::widget::canvas::Action;
        use iced::Event;
        match event {
            Event::Mouse(Me::ButtonPressed(Button::Left)) => {
                if let Some(p) = cursor.position_in(bounds) {
                    if self.inplace {
                        if let Some(cell) = self.cell {
                            let a = cell.corners[2];
                            let b = cell.corners[3];
                            let handle = iced::Point::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
                            let d = p - handle;
                            if d.x.hypot(d.y) <= 10.0 {
                                let (x, y) = cell.unproject(p);
                                let (_, y) = turn((self.rotation.0, -self.rotation.1), x, y);
                                let (x0, y0) = cell.unproject(cell.corners[0]);
                                let (x1, y1) = cell.unproject(cell.corners[3]);
                                let (_, y0) = turn((self.rotation.0, -self.rotation.1), x0, y0);
                                let (_, y1) = turn((self.rotation.0, -self.rotation.1), x1, y1);
                                state.height_drag = Some((cell, y, (y0 - y1).abs()));
                                return Some(Action::capture());
                            }
                        }
                    }
                    if self.inplace && self.on_handle(p) {
                        let cell = self.cell?;
                        let (x, y) = cell.unproject(p);
                        let (x, _) = turn((self.rotation.0, -self.rotation.1), x, y);
                        let ruler = self.ruler?;
                        state.width_drag = Some((x, ruler.right - ruler.left));
                        return Some(Action::capture());
                    }
                    if self.cell.is_some_and(|cell| !cell.contains(p)) {
                        return Some(
                            Action::publish(if self.inplace {
                                Message::MText(MTextMsg::Ok)
                            } else {
                                Message::Table(TableMsg::EditorClick(p))
                            })
                            .and_capture(),
                        );
                    }
                    if let Some(ruler) = self.ruler.filter(|_| self.on_handle(p)) {
                        state.width_drag = Some((p.x, ruler.right - ruler.left));
                        return Some(Action::capture());
                    }
                    if p.y <= MTEXT_RULER_H && self.ruler.is_some() {
                        // The ruler band is not text: no caret move.
                        return Some(Action::capture());
                    }
                    state.dragging = true;
                    let off = self.offset_at(p);
                    return Some(Action::publish(Message::MText(MTextMsg::SelStart(off))).and_capture());
                }
            }
            Event::Mouse(Me::ButtonPressed(Button::Right)) if self.inplace => {
                let p = cursor.position_in(bounds)?;
                if self.cell.is_some_and(|cell| cell.contains(p)) {
                    let off = self.offset_at(p);
                    return Some(Action::publish(Message::MText(MTextMsg::ContextOpen(p, off))).and_capture());
                }
            }
            Event::Mouse(Me::CursorMoved { .. }) => {
                if let Some((cell, start, height)) = state.height_drag {
                    let point = cursor.position_from(bounds.position())?;
                    let (x, y) = cell.unproject(point);
                    let (_, y) = turn((self.rotation.0, -self.rotation.1), x, y);
                    return Some(
                        Action::publish(Message::MText(MTextMsg::HeightDrag(Some(f64::from(
                            (height + start - y).max(0.001),
                        )))))
                        .and_capture(),
                    );
                }
                if let Some((start, width)) = state.width_drag {
                    let point = cursor.position_from(bounds.position())?;
                    let width = if self.inplace {
                        let (x, y) = self.cell?.unproject(point);
                        let (x, _) = turn((self.rotation.0, -self.rotation.1), x, y);
                        f64::from((width + self.ruler?.growth * (x - start)).max(0.001))
                    } else {
                        self.dragged_width(width, point.x - start)?
                    };
                    return Some(Action::publish(Message::MText(MTextMsg::BoxDrag(Some(width)))).and_capture());
                }
                if state.dragging {
                    if let Some(p) = cursor.position_in(bounds) {
                        let off = self.offset_at(p);
                        return Some(Action::publish(Message::MText(MTextMsg::SelTo(off))));
                    }
                }
            }
            Event::Mouse(Me::ButtonReleased(Button::Left)) => {
                if state.height_drag.take().is_some() {
                    return Some(Action::publish(Message::MText(MTextMsg::HeightDrag(None))).and_capture());
                }
                if state.width_drag.take().is_some() {
                    return Some(Action::publish(Message::MText(MTextMsg::BoxDrag(None))).and_capture());
                }
                if state.dragging {
                    state.dragging = false;
                    return Some(Action::publish(Message::MText(MTextMsg::SelEnd)).and_capture());
                }
            }
            _ => {}
        }
        None
    }

    fn mouse_interaction(
        &self,
        state: &MTextPreviewState,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> iced::mouse::Interaction {
        if state.height_drag.is_some() {
            return iced::mouse::Interaction::ResizingVertically;
        }
        let point = cursor.position_in(bounds);
        if self.inplace
            && point.is_some_and(|p| {
                self.cell.is_some_and(|cell| {
                    let a = cell.corners[2];
                    let b = cell.corners[3];
                    let handle = iced::Point::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
                    let d = p - handle;
                    d.x.hypot(d.y) <= 10.0
                })
            })
        {
            return iced::mouse::Interaction::ResizingVertically;
        }
        if state.width_drag.is_some() || point.is_some_and(|p| self.on_handle(p)) {
            return iced::mouse::Interaction::ResizingHorizontally;
        }
        // No pointer of its own over the text being edited, in place or in a
        // table cell: any would hide the drawing under it from the wheel, so
        // zoom would stop there. The fallback preview has its own scroll
        // container.
        iced::mouse::Interaction::default()
    }

    fn draw(
        &self,
        state: &MTextPreviewState,
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        if let Some(cell) = self.cell {
            self.draw_box(&mut frame, theme, &cell);
            if let Some(ruler) = self.ruler.filter(|_| self.inplace) {
                self.draw_edge_ruler(&mut frame, theme, &cell, ruler);
            }
        }
        self.draw_behind_text(&mut frame, theme);
        let shows_through = self.drawing_shows_through();
        // The glyphs are cached: rebuilding their paths every frame (each
        // caret blink and mouse move) made a text of a few lines crawl.
        let key = self.glyphs_key(theme, bounds, shows_through);
        if state.glyphs_key.replace(key) != key {
            state.glyphs.clear();
        }
        let glyphs = state.glyphs.draw(renderer, bounds.size(), |glyph_frame| {
            self.draw_glyphs(glyph_frame, theme, shows_through);
        });
        let mut layers = vec![
            std::mem::replace(&mut frame, Frame::new(renderer, bounds.size())).into_geometry(),
            glyphs,
        ];
        if let Some(ruler) = self.ruler.filter(|_| !self.inplace) {
            self.draw_box_ruler(&mut frame, theme, ruler);
        }
        self.draw_caret(&mut frame, theme);
        layers.push(frame.into_geometry());
        layers
    }
}

/// The parts of the preview's picture, back to front.
impl MTextPreview {
    /// The box the text is typed in: a cell of a table or the text's own.
    fn draw_box(
        &self,
        frame: &mut Frame,
        theme: &Theme,
        cell: &crate::app::table_cell_edit::CellCanvas,
    ) {
        let outline = Path::new(|p| {
            p.move_to(cell.corners[0]);
            for corner in &cell.corners[1..] {
                p.line_to(*corner);
            }
            p.close();
        });
        frame.fill(
            &outline,
            if let Some(fill) = cell.fill {
                fill
            } else if self.inplace && self.background {
                // Show Background: the box is filled, the drawing behind
                // it hidden.
                theme.palette().background.weak.color
            } else if self.translucent {
                // Without it the drawing shows through the editor.
                Color::TRANSPARENT
            } else if self.inplace {
                theme.palette().background.base.color
            } else {
                theme.palette().primary.base.color.scale_alpha(0.08)
            },
        );
        frame.stroke(
            &outline,
            Stroke {
                line_dash: iced::widget::canvas::LineDash {
                    segments: if cell.fill.is_some() { &[4.0, 3.0] } else { &[] },
                    offset: 0,
                },
                ..Stroke::default()
            }
                .with_color(theme.palette().primary.base.color)
                .with_width(if cell.fill.is_some() { 1.0 } else { 2.0 }),
        );
    }

    /// The ruler along the top edge of the box, with its two handles.
    fn draw_edge_ruler(
        &self,
        frame: &mut Frame,
        theme: &Theme,
        cell: &crate::app::table_cell_edit::CellCanvas,
        ruler: BoxRuler,
    ) {
        let a = cell.corners[0];
        let b = cell.corners[1];
        let edge = b - a;
        let length = edge.x.hypot(edge.y);
        if length > 1.0 {
            let along = edge / length;
            let mut normal = iced::Vector::new(along.y, -along.x);
            if normal.x * (cell.corners[3].x - a.x) + normal.y * (cell.corners[3].y - a.y)
                > 0.0
            {
                normal = -normal;
            }
            let ruler_line = Path::new(|p| {
                p.move_to(a + normal * 12.0);
                p.line_to(b + normal * 12.0);
                let count = (length / 12.0).floor().clamp(1.0, 120.0) as usize;
                for i in 0..=count {
                    let point = a + edge * (i as f32 / count as f32) + normal * 12.0;
                    p.move_to(point);
                    p.line_to(point + normal * if i % 5 == 0 { 7.0 } else { 3.5 });
                }
                let span = (ruler.right - ruler.left).max(f32::EPSILON);
                for &(kind, at) in self.tabs.iter().filter(|(_, at)| *at <= span) {
                    let base = a + edge * (at / span) + normal * 13.0;
                    tab_mark(p, kind, base, normal * 6.0, along * 4.0);
                }
            });
            frame.stroke(
                &ruler_line,
                Stroke::default()
                    .with_color(theme.palette().primary.base.color)
                    .with_width(1.0),
            );
            // Over the drawing (a white sheet, a dark model) the theme's
            // text colour can vanish; the ruler's own colour reads on
            // both.
            let see_through = self.drawing_shows_through();
            let label_color = if see_through {
                theme.palette().primary.base.color
            } else {
                theme.palette().background.base.text
            };
            let handle_color = if see_through {
                theme.palette().primary.base.color
            } else {
                Color::WHITE
            };
            let labels = (length / 70.0).floor().clamp(1.0, 12.0) as usize;
            for i in 0..=labels {
                let fraction = i as f32 / labels as f32;
                frame.fill_text(iced::widget::canvas::Text {
                    content: format!("{:.1}", (ruler.right - ruler.left) * fraction),
                    position: a + edge * fraction + normal * 24.0,
                    color: label_color,
                    size: iced::Pixels(9.0),
                    ..Default::default()
                });
            }
            let handle = if ruler.growth < 0.0 { a } else { b };
            frame.fill_rectangle(
                handle - iced::Vector::new(4.0, 4.0),
                iced::Size::new(8.0, 8.0),
                handle_color,
            );
            let a = cell.corners[2];
            let b = cell.corners[3];
            let bottom = iced::Point::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
            frame.fill_rectangle(
                bottom - iced::Vector::new(4.0, 4.0),
                iced::Size::new(8.0, 8.0),
                handle_color,
            );
        }
    }

    /// What lies under the letters: fields, the selection, spelling marks.
    fn draw_behind_text(&self, frame: &mut Frame, theme: &Theme) {
        // A field's gray background, as the canvas draws it.
        let [r, g, blue, _] = crate::entities::field::BACKGROUND;
        let gray = Color::from_rgb(r, g, blue);
        for &(a, b) in &self.fields {
            for bx in self.boxes.iter().filter(|bx| bx.vis >= a && bx.vis < b) {
                let (low, high) = line_band(&self.boxes, bx);
                let quad = Path::new(|p| {
                    p.move_to(self.to_screen(bx.xmin, low));
                    p.line_to(self.to_screen(bx.xmax, low));
                    p.line_to(self.to_screen(bx.xmax, high));
                    p.line_to(self.to_screen(bx.xmin, high));
                    p.close();
                });
                frame.fill(&quad, gray);
            }
        }
        // Selection highlight behind the glyphs, over the whole line height
        // (descenders and accents included), turned with the text.
        if let Some((a, b)) = self.sel {
            for bx in &self.boxes {
                if bx.vis >= a && bx.vis < b {
                    let (low, high) = line_band(&self.boxes, bx);
                    let quad = Path::new(|p| {
                        p.move_to(self.to_screen(bx.xmin, low));
                        p.line_to(self.to_screen(bx.xmax, low));
                        p.line_to(self.to_screen(bx.xmax, high));
                        p.line_to(self.to_screen(bx.xmin, high));
                        p.close();
                    });
                    frame.fill(
                        &quad,
                        self.highlight
                            .unwrap_or_else(|| theme.palette().primary.base.color.scale_alpha(0.45)),
                    );
                }
            }
        }
        // A misspelled word: a red dashed line under its letters.
        for &(a, b) in &self.marks {
            for bx in self.boxes.iter().filter(|bx| bx.vis >= a && bx.vis < b) {
                let (low, _) = line_band(&self.boxes, bx);
                let start = self.to_screen(bx.xmin, low);
                let end = self.to_screen(bx.xmax, low);
                let length = (end.x - start.x).hypot(end.y - start.y);
                if length < 0.5 {
                    continue;
                }
                let step = (end - start) * (1.0 / length);
                let mut at = 0.0;
                let dashes = Path::new(|p| {
                    while at < length {
                        let to = (at + 3.0).min(length);
                        p.move_to(start + step * at);
                        p.line_to(start + step * to);
                        at += 5.0;
                    }
                });
                frame.stroke(
                    &dashes,
                    Stroke::default()
                        .with_color(Color::from_rgb8(230, 30, 30))
                        .with_width(1.2),
                );
            }
        }
    }

    /// Changes whenever the glyph paths have to be built again.
    fn glyphs_key(&self, theme: &Theme, bounds: iced::Rectangle, shows_through: bool) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        for (tris, col) in &self.fills {
            for (x, y) in tris {
                (x.to_bits(), y.to_bits()).hash(&mut h);
            }
            [col.r, col.g, col.b].map(f32::to_bits).hash(&mut h);
        }
        for (seg, col, width) in &self.segments {
            for (x, y) in seg {
                (x.to_bits(), y.to_bits()).hash(&mut h);
            }
            [col.r, col.g, col.b, *width].map(f32::to_bits).hash(&mut h);
        }
        for corner in self.cell.iter().flat_map(|cell| cell.corners) {
            (corner.x.to_bits(), corner.y.to_bits()).hash(&mut h);
        }
        [
            self.minx,
            self.miny,
            self.scale,
            self.content_h,
            self.rotation.0,
            self.rotation.1,
            bounds.width,
            bounds.height,
        ]
        .map(f32::to_bits)
        .hash(&mut h);
        let base = theme.palette().background.base;
        [base.color.r, base.color.g, base.color.b, base.text.r, base.text.g, base.text.b]
            .map(f32::to_bits)
            .hash(&mut h);
        (shows_through, self.ruler.is_some()).hash(&mut h);
        h.finish()
    }

    fn draw_glyphs(&self, glyph_frame: &mut Frame, theme: &Theme, shows_through: bool) {
        for (tris, col) in &self.fills {
            let col = if shows_through {
                *col
            } else {
                readable_on(*col, theme.palette().background.base)
            };
            let path = Path::new(|p| {
                for t in tris.as_chunks::<3>().0 {
                    p.move_to(self.to_screen(t[0].0, t[0].1));
                    p.line_to(self.to_screen(t[1].0, t[1].1));
                    p.line_to(self.to_screen(t[2].0, t[2].1));
                    p.close();
                }
            });
            glyph_frame.fill(&path, col);
        }
        for (seg, col, width) in &self.segments {
            if seg.len() < 2 {
                continue;
            }
            let path = Path::new(|p| {
                p.move_to(self.to_screen(seg[0].0, seg[0].1));
                for &(x, y) in &seg[1..] {
                    p.line_to(self.to_screen(x, y));
                }
            });
            // Where the drawing shows through the editor the strokes already
            // carry colours for its background (the sheet in a layout); only
            // an editor with a surface of its own needs them made readable on
            // the theme.
            let col = if shows_through {
                *col
            } else {
                readable_on(*col, theme.palette().background.base)
            };
            glyph_frame.stroke(&path, Stroke::default().with_color(col).with_width(*width));
        }
    }

    fn draw_box_ruler(&self, frame: &mut Frame, theme: &Theme, ruler: BoxRuler) {
        // The box width: a rule between the box edges with end ticks and
        // a handle on the edge that moves.
        let color = theme.palette().primary.base.color;
        let mid = MTEXT_RULER_H * 0.5;
        let (l, r) = (self.to_screen(ruler.left, 0.0).x, self.to_screen(ruler.right, 0.0).x);
        let rule = Path::new(|p| {
            p.move_to(iced::Point::new(l, mid));
            p.line_to(iced::Point::new(r, mid));
            for x in [l, r] {
                p.move_to(iced::Point::new(x, 4.0));
                p.line_to(iced::Point::new(x, MTEXT_RULER_H - 4.0));
            }
            for &(kind, at) in &self.tabs {
                let x = self.to_screen(ruler.left + at, 0.0).x;
                let base = iced::Point::new(x, MTEXT_RULER_H - 2.0);
                tab_mark(
                    p,
                    kind,
                    base,
                    iced::Vector::new(0.0, -6.0),
                    iced::Vector::new(4.0, 0.0),
                );
            }
        });
        frame.stroke(&rule, Stroke::default().with_color(color).with_width(1.0));
        let x = self.to_screen(ruler.handle(), 0.0).x;
        frame.fill_rectangle(
            iced::Point::new(x - 3.0, 2.0),
            iced::Size::new(6.0, MTEXT_RULER_H - 4.0),
            color,
        );
    }

    /// The caret, while its blink shows it.
    fn draw_caret(&self, frame: &mut Frame, theme: &Theme) {
        // Caret — a vertical bar at the caret's glyph boundary, shown when the
        // selection is empty (a plain text cursor).
        // Caret is shown only when the selection is empty and the blink is in
        // its visible phase.
        let collapsed = self.caret_on && self.sel.map(|(a, b)| a == b).unwrap_or(true);
        if collapsed && self.boxes.is_empty() {
            // Empty text: show a caret at the top-left so the user can type.
            // Its height matches the preview's constant em (see EM_PX) so the
            // empty-editor caret isn't tiny.
            let top = MTEXT_PREVIEW_PAD + self.ruler.map_or(0.0, |_| MTEXT_RULER_H);
            let path = Path::new(|p| {
                if let Some(cell) = self.cell {
                    p.move_to(self.to_screen(0.0, 0.0));
                    p.line_to(self.to_screen(0.0, -cell.height));
                    return;
                }
                p.move_to(iced::Point::new(MTEXT_PREVIEW_PAD, top));
                p.line_to(iced::Point::new(
                    MTEXT_PREVIEW_PAD,
                    (top + 40.0).min(self.content_h),
                ));
            });
            frame.stroke(
                &path,
                Stroke::default()
                    .with_color(theme.palette().warning.base.color)
                    .with_width(1.5),
            );
        } else if collapsed {
            // The caret spans the line's band, the height the selection
            // highlight fills, not the glyph's own box (#5070).
            let band = |b| line_band(&self.boxes, b);
            let bar = if let Some(b) = self.boxes.iter().find(|b| b.vis == self.caret) {
                let cx = if b.is_rtl { b.xmax } else { b.xmin };
                let (low, high) = band(b);
                Some((cx, low, high))
            } else if self.caret > 0 {
                self.boxes
                    .iter()
                    .find(|b| b.vis == self.caret - 1)
                    .map(|b| {
                        let cx = if b.is_rtl { b.xmin } else { b.xmax };
                        let (low, high) = band(b);
                        (cx, low, high)
                    })
            } else {
                self.boxes.first().map(|b| {
                    let cx = if b.is_rtl { b.xmax } else { b.xmin };
                    let (low, high) = band(b);
                    (cx, low, high)
                })
            };
            if let Some((cx, y0, y1)) = bar {
                let p0 = self.to_screen(cx, y0);
                let p1 = self.to_screen(cx, y1);
                let path = Path::new(|p| {
                    p.move_to(p0);
                    p.line_to(p1);
                });
                frame.stroke(
                    &path,
                    Stroke::default()
                        .with_color(theme.palette().warning.base.color)
                        .with_width(1.5),
                );
            }
        }
    }
}

/// The misspelled words the editor underlines.
pub(super) fn ed_marks(ed: &crate::app::mtext_editor::MTextEditorState) -> Vec<(usize, usize)> {
    ed.spell_marks.clone()
}

/// The fields the editor shades, when FIELDDISPLAY is on.
pub(super) fn ed_fields(
    ed: &crate::app::mtext_editor::MTextEditorState,
    field_display: bool,
) -> Vec<(usize, usize)> {
    if field_display {
        ed.field_shading()
    } else {
        Vec::new()
    }
}

/// The caret paragraph's tab stops, for the ruler.
pub(super) fn ed_tabs(ed: &crate::app::mtext_editor::MTextEditorState) -> Vec<(char, f32)> {
    use document::entities::mtext_format::TabStop;
    let h = ed.height_value();
    ed.caret_paragraph_props()
        .tab_stops
        .iter()
        .map(|tab| {
            let kind = match tab {
                TabStop::Left(_) => 'L',
                TabStop::Center(_) => 'C',
                TabStop::Right(_) => 'R',
                TabStop::Decimal(_) | TabStop::DecimalWithCharacter { .. } => 'D',
            };
            (kind, (tab.position() * h) as f32)
        })
        .collect()
}

/// A tab-stop mark at `base`: a stem along `up` with a foot along `along`
/// on the side the text runs from it (both sides for centre and decimal,
/// which adds a dot).
fn tab_mark(
    p: &mut iced::widget::canvas::path::Builder,
    kind: char,
    base: iced::Point,
    up: iced::Vector,
    along: iced::Vector,
) {
    p.move_to(base);
    p.line_to(base + up);
    let (back, ahead) = match kind {
        'L' => (0.0, 1.0),
        'R' => (1.0, 0.0),
        _ => (1.0, 1.0),
    };
    p.move_to(base - along * back);
    p.line_to(base + along * ahead);
    if kind == 'D' {
        let dot = base + up * 0.5 + along * 0.6;
        p.move_to(dot);
        p.line_to(dot + along * 0.3);
    }
}

/// The selection fill set with Text Highlight Color.
pub(super) fn ed_highlight() -> Option<Color> {
    crate::app::mtext_prefs::prefs()
        .highlight
        .map(|[r, g, b]| Color::from_rgb8(r, g, b))
}

impl MTextPreview {
    /// The editor box is not filled opaquely, so the drawing is seen behind
    /// the text (matches the fill chosen in `draw_box`).
    fn drawing_shows_through(&self) -> bool {
        self.cell.is_some()
            && !(self.inplace && self.background)
            && (self.translucent || !self.inplace)
    }
}

/// A text colour too close to the editor background (a light grey layer on
/// the light theme's white) pulled toward the theme's text colour, keeping
/// some of its own hue.
fn readable_on(col: Color, background: iced::theme::palette::Pair) -> Color {
    let luminance = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    if (luminance(col) - luminance(background.color)).abs() >= 0.35 {
        return col;
    }
    let text = background.text;
    let mix = |a: f32, b: f32| a * 0.3 + b * 0.7;
    Color {
        r: mix(col.r, text.r),
        g: mix(col.g, text.g),
        b: mix(col.b, text.b),
        a: col.a,
    }
}

/// Split every preview WireModel into finite (x, y) polyline runs, each
/// carrying its wire's colour (so inline `\C` / the colour dropdown shows) and a
/// stroke width (bold runs carry a wider pen via `line_weight_px`).
pub(super) fn mtext_preview_segments(
    ed: &crate::app::mtext_editor::MTextEditorState,
) -> Vec<PreviewStroke> {
    let mut out: Vec<PreviewStroke> = Vec::new();
    for w in &ed.preview_wires {
        let col = Color {
            r: w.color[0],
            g: w.color[1],
            b: w.color[2],
            a: 1.0,
        };
        // Bold text wires bake a wider pen (line_weight_px ~2.4); draw them thick.
        let width = if w.line_weight_px > 1.5 { 2.6 } else { 1.4 };
        let mut run: Vec<(f32, f32)> = Vec::new();
        for p in &w.points {
            if p[0].is_finite() && p[1].is_finite() {
                run.push((p[0], p[1]));
            } else if !run.is_empty() {
                out.push((std::mem::take(&mut run), col, width));
            }
        }
        if !run.is_empty() {
            out.push((run, col, width));
        }
    }
    out
}

/// The fill triangles of the preview (TrueType glyphs), in the preview's
/// world frame like [`mtext_preview_segments`]. SHX text has none.
pub(super) fn mtext_preview_fills(
    ed: &crate::app::mtext_editor::MTextEditorState,
) -> Vec<(Vec<(f32, f32)>, Color)> {
    ed.preview_wires
        .iter()
        .filter(|w| w.fill_tris.len() >= 3)
        .map(|w| {
            let col = Color {
                r: w.color[0],
                g: w.color[1],
                b: w.color[2],
                a: 1.0,
            };
            let tris = w
                .fill_tris
                .as_chunks::<3>().0.iter()
                .filter(|t| t.iter().all(|p| p[0].is_finite() && p[1].is_finite()))
                .flat_map(|t| t.iter().map(|p| (p[0], p[1])))
                .collect();
            (tris, col)
        })
        .collect()
}
