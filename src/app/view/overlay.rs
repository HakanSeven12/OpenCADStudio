use super::super::Message;
use crate::scene::pick::selection_state::MenuPlacement;
mod mtext_menu;
#[cfg(test)]
mod mtext_tests;
mod mtext_toolbar;
use crate::app::measurement_labels::{
    place_angles, place_labels, right_angle_mark, ScreenAngle, ScreenLabel,
};
use crate::t;
use crate::ui::popup::context_menu::{
    ContextMenu, MenuIcon, MenuItem, MenuRow, MENU_PAD_TOP, MENU_ROW_H,
};
use crate::ui::popup::quad_menu::{QuadMsg, QuadPanel, QuadUi};
use crate::ui::style::{chrome, kit_metrics as km, text as ui_text};
use iced::advanced::layout;
use iced::advanced::mouse;
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::widget;
use iced::advanced::{Layout, Shell, Widget};
use iced::widget::{
    button, checkbox, column, container, mouse_area, row, scrollable, stack, text, text_input,
    Space,
};
use iced::{
    Background, Border, Color, Element, Event, Fill, Length, Rectangle, Size, Theme, Vector,
};
use crate::app::update::qselect::QSelectMsg;
use crate::ui::messages::MTextMsg;
use crate::ui::messages::SnapMsg;
use crate::ui::messages::TableMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::TextInlineMsg;
use crate::ui::messages::ColorWindowMsg;
use crate::ui::messages::ContextMenuMsg;

pub(super) fn position_canvas_overlay<'a>(
    anchor: iced::Point,
    panel: Element<'a, Message>,
) -> Element<'a, Message> {
    iced::widget::pin(iced::widget::opaque(panel))
        .position(iced::Point::new(anchor.x.max(0.0), anchor.y.max(0.0)))
        .into()
}

// ── In-place MText editor overlay ───────────────────────────────────────────

/// Widget id for the MText editor's text area (focused when Edit mode opens).
pub(in crate::app) const MTEXT_TEXT_ID: &str = "mtext_editor_text";

/// Widget id for the in-place TEXT editor's input (focused when it opens).
pub(in crate::app) const TEXT_INLINE_ID: &str = "text_inline_input";

/// In-place single-line TEXT editor: a plain text-entry box (no formatting
/// toolbar), anchored at the insertion-point click. Enter commits; Esc cancels.
pub(super) fn text_inline_overlay(
    ed: &super::super::text_inline::TextInlineState,
    canvas: (f32, f32),
) -> Element<'_, Message> {
    // The box grows with the text's on-screen size, up to the canvas width.
    let (cw, ch) = canvas;
    let field_w = (240.0 * ed.font_px / 13.0).min((cw - 20.0).max(240.0));
    let field = text_input(t!("Text").as_ref(), &ed.value)
        .id(iced::widget::Id::new(TEXT_INLINE_ID))
        .on_input(|v0| Message::TextInline(TextInlineMsg::Input(v0)))
        .on_submit(Message::TextInline(TextInlineMsg::Ok))
        .padding(6)
        .size(ed.font_px)
        .width(iced::Length::Fixed(field_w));

    let panel = container(field)
        .style(move |theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.background.weak.color)),
                border: Border {
                    color: palette.background.neutral.color,
                    width: 1.0,
                    radius: 5.0.into(),
                },
                ..Default::default()
            }
        })
        .padding(4);

    // Keep the box on-screen so its field stays clickable at the edges.
    let panel_w = field_w + 20.0;
    let panel_h = ed.font_px * 1.3 + 29.0;
    let anchor = iced::Point::new(
        (ed.screen_anchor.x - 6.0).clamp(0.0, (cw - panel_w).max(0.0)),
        (ed.screen_anchor.y - panel_h * 0.4).clamp(0.0, (ch - panel_h).max(0.0)),
    );
    position_canvas_overlay(anchor, panel.into())
}

/// (label, ACI). 256 = ByLayer.
/// Canvas program that renders the tessellated MText strokes inside the
/// editor's own preview area (never on the drawing). Strokes lie in the
/// world XY plane; the program fits + vertically flips them into the box.
pub(in crate::app) const MTEXT_PREVIEW_PAD: f32 = 12.0;
pub(in crate::app) const MTEXT_PREVIEW_EM_PX: f32 = 15.0;
/// MTEXTFIXED 2: a text whose height shows under this many pixels is edited
/// at [`MTEXT_READABLE_PX`] instead; larger text keeps its drawing size.
pub(in crate::app) const MTEXT_READABLE_BELOW_PX: f32 = 5.5;
pub(in crate::app) const MTEXT_READABLE_PX: f32 = 12.0;
// Used only until the shared modal sensor reports the first real layout width.
const MTEXT_EDITOR_FALLBACK_WIDTH: f32 = 660.0;
pub(in crate::app) const MTEXT_EDITOR_WRITING_WIDTH: f32 =
    MTEXT_EDITOR_FALLBACK_WIDTH - 2.0 * MTEXT_PREVIEW_PAD;
/// The editor never shrinks below its two toolbar rows and a few lines of
/// text; a smaller window still caps it.
const MTEXT_EDITOR_MIN_SIZE: Size = Size::new(900.0, 370.0);

struct MTextPreview {
    /// Disconnected polylines as (x, y) world points + colour (NaN-split done).
    segments: Vec<(Vec<(f32, f32)>, Color, f32)>,
    /// Filled glyph triangles of TrueType text (three points each) and their
    /// colour; the outline strokes alone left the letters hollow.
    fills: Vec<(Vec<(f32, f32)>, Color)>,
    /// Per-visible-character boxes (world frame) for click-to-select.
    boxes: Vec<crate::entities::text_support::GlyphBox>,
    /// Current selection as a visible-char range.
    sel: Option<(usize, usize)>,
    /// Caret position as a visible-char offset.
    caret: usize,
    /// Whether the caret is in its visible blink phase.
    caret_on: bool,
    /// World-space min corner (bbox) and pixels-per-world-unit scale.
    minx: f32,
    miny: f32,
    scale: f32,
    content_h: f32,
    /// The box-width ruler above the text; absent on a turned preview.
    ruler: Option<BoxRuler>,
    /// The caret paragraph's tab stops on the ruler: kind (`L`, `C`, `R`,
    /// `D`) and distance from the box's left edge, in layout units.
    tabs: Vec<(char, f32)>,
    /// The text's rotation (cos, sin). Strokes and glyph boxes are laid out
    /// upright; the preview turns them only when drawing, and turns pointer
    /// positions back, so caret and selection stay in the layout frame.
    rotation: (f32, f32),
    cell: Option<super::super::table_cell_edit::CellCanvas>,
    inplace: bool,
    translucent: bool,
    /// The misspelled words, underlined (visible ranges).
    marks: Vec<(usize, usize)>,
    /// The fields' text (visible ranges), shaded gray under FIELDDISPLAY.
    fields: Vec<(usize, usize)>,
    /// The selection's fill (None: the theme's).
    highlight: Option<Color>,
    /// The in-place box is filled (Show Background).
    background: bool,
}

/// Height of the box-width ruler band at the top of the preview.
pub(in crate::app) const MTEXT_RULER_H: f32 = 18.0;
/// How near (px) to the handle a press grabs it.
const RULER_GRAB_PX: f32 = 7.0;

/// The text box along the ruler, in layout units, and its draggable edge.
#[derive(Clone, Copy, Debug, PartialEq)]
struct BoxRuler {
    left: f32,
    right: f32,
    /// Width change per unit the handle moves: 1 left-attached (right edge),
    /// 2 centred (both edges), -1 right-attached (the left edge moves).
    growth: f32,
}

impl BoxRuler {
    fn handle(&self) -> f32 {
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
fn line_band(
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
fn turn((cos, sin): (f32, f32), x: f32, y: f32) -> (f32, f32) {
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
struct MTextPreviewState {
    /// The glyph strokes and fills, tessellated once per change of the text
    /// or its placement rather than on every frame (#5070).
    glyphs: iced::widget::canvas::Cache,
    glyphs_key: std::cell::Cell<u64>,
    dragging: bool,
    /// A ruler drag: where it started (px) and the box width then.
    width_drag: Option<(f32, f32)>,
    height_drag: Option<(f32, f32)>,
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
                                state.height_drag = Some((y, (y0 - y1).abs()));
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
                if let Some((start, height)) = state.height_drag {
                    let point = cursor.position_from(bounds.position())?;
                    let (x, y) = self.cell?.unproject(point);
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
        use iced::widget::canvas::{Frame, Path, Stroke};
        let mut frame = Frame::new(renderer, bounds.size());
        let map = |x: f32, y: f32| self.to_screen(x, y);
        if let Some(cell) = self.cell {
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
        if self.inplace {
            if let (Some(cell), Some(ruler)) = (self.cell, self.ruler) {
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
        }
        // A field's gray background, as the canvas draws it.
        let [r, g, blue, _] = crate::entities::field::BACKGROUND;
        let gray = Color::from_rgb(r, g, blue);
        for &(a, b) in &self.fields {
            for bx in self.boxes.iter().filter(|bx| bx.vis >= a && bx.vis < b) {
                let (low, high) = line_band(&self.boxes, bx);
                let quad = Path::new(|p| {
                    p.move_to(map(bx.xmin, low));
                    p.line_to(map(bx.xmax, low));
                    p.line_to(map(bx.xmax, high));
                    p.line_to(map(bx.xmin, high));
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
                        p.move_to(map(bx.xmin, low));
                        p.line_to(map(bx.xmax, low));
                        p.line_to(map(bx.xmax, high));
                        p.line_to(map(bx.xmin, high));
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
                let start = map(bx.xmin, low);
                let end = map(bx.xmax, low);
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
        let shows_through = self.drawing_shows_through();
        // The glyphs are cached: rebuilding their paths every frame (each
        // caret blink and mouse move) made a text of a few lines crawl.
        let key = {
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
        };
        if state.glyphs_key.replace(key) != key {
            state.glyphs.clear();
        }
        let glyphs = state.glyphs.draw(renderer, bounds.size(), |glyph_frame| {
            for (tris, col) in &self.fills {
                let col = if shows_through {
                    *col
                } else {
                    readable_on(*col, theme.palette().background.base)
                };
                let path = Path::new(|p| {
                    for t in tris.chunks_exact(3) {
                        p.move_to(map(t[0].0, t[0].1));
                        p.line_to(map(t[1].0, t[1].1));
                        p.line_to(map(t[2].0, t[2].1));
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
                    p.move_to(map(seg[0].0, seg[0].1));
                    for &(x, y) in &seg[1..] {
                        p.line_to(map(x, y));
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
        });
        let mut layers = vec![
            std::mem::replace(&mut frame, Frame::new(renderer, bounds.size())).into_geometry(),
            glyphs,
        ];
        if let Some(ruler) = self.ruler.filter(|_| !self.inplace) {
            // The box width: a rule between the box edges with end ticks and
            // a handle on the edge that moves.
            let color = theme.palette().primary.base.color;
            let mid = MTEXT_RULER_H * 0.5;
            let (l, r) = (map(ruler.left, 0.0).x, map(ruler.right, 0.0).x);
            let rule = Path::new(|p| {
                p.move_to(iced::Point::new(l, mid));
                p.line_to(iced::Point::new(r, mid));
                for x in [l, r] {
                    p.move_to(iced::Point::new(x, 4.0));
                    p.line_to(iced::Point::new(x, MTEXT_RULER_H - 4.0));
                }
                for &(kind, at) in &self.tabs {
                    let x = map(ruler.left + at, 0.0).x;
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
            let x = map(ruler.handle(), 0.0).x;
            frame.fill_rectangle(
                iced::Point::new(x - 3.0, 2.0),
                iced::Size::new(6.0, MTEXT_RULER_H - 4.0),
                color,
            );
        }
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
                    p.move_to(map(0.0, 0.0));
                    p.line_to(map(0.0, -cell.height));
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
                let p0 = map(cx, y0);
                let p1 = map(cx, y1);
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
        layers.push(frame.into_geometry());
        layers
    }
}

/// Split every preview WireModel into finite (x, y) polyline runs, each
/// carrying its wire's colour (so inline `\C` / the colour dropdown shows) and a
/// stroke width (bold runs carry a wider pen via `line_weight_px`).
/// A text colour too close to the editor background (a light grey layer on
/// the light theme's white) pulled toward the theme's text colour, keeping
/// some of its own hue.
/// The misspelled words the editor underlines.
fn ed_marks(ed: &super::super::mtext_editor::MTextEditorState) -> Vec<(usize, usize)> {
    ed.spell_marks.clone()
}

/// The fields the editor shades, when FIELDDISPLAY is on.
fn ed_fields(
    ed: &super::super::mtext_editor::MTextEditorState,
    field_display: bool,
) -> Vec<(usize, usize)> {
    if field_display {
        ed.field_shading()
    } else {
        Vec::new()
    }
}

/// The caret paragraph's tab stops, for the ruler.
fn ed_tabs(ed: &super::super::mtext_editor::MTextEditorState) -> Vec<(char, f32)> {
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
fn ed_highlight() -> Option<Color> {
    crate::app::mtext_prefs::prefs()
        .highlight
        .map(|[r, g, b]| Color::from_rgb8(r, g, b))
}

impl MTextPreview {
    /// The editor box is not filled opaquely, so the drawing is seen behind
    /// the text (matches the fill chosen in `draw`).
    fn drawing_shows_through(&self) -> bool {
        self.cell.is_some()
            && !(self.inplace && self.background)
            && (self.translucent || !self.inplace)
    }
}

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

fn mtext_preview_segments(
    ed: &super::super::mtext_editor::MTextEditorState,
) -> Vec<(Vec<(f32, f32)>, Color, f32)> {
    let mut out: Vec<(Vec<(f32, f32)>, Color, f32)> = Vec::new();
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
fn mtext_preview_fills(
    ed: &super::super::mtext_editor::MTextEditorState,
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
                .chunks_exact(3)
                .filter(|t| t.iter().all(|p| p[0].is_finite() && p[1].is_finite()))
                .flat_map(|t| t.iter().map(|p| (p[0], p[1])))
                .collect();
            (tris, col)
        })
        .collect()
}

/// The existing text surface projected into a table cell at drawing scale.
pub(super) fn table_cell_editor_overlay(
    ed: &super::super::mtext_editor::MTextEditorState,
    cell: super::super::table_cell_edit::CellCanvas,
    size: (f32, f32),
    field_display: bool,
) -> Element<'static, Message> {
    let angle = ed.rotation_input_value().unwrap_or(0.0) as f32;
    let prog = MTextPreview {
        segments: mtext_preview_segments(ed),
        fills: mtext_preview_fills(ed),
        boxes: ed.glyph_boxes.clone(),
        sel: ed.sel,
        caret: ed.caret,
        caret_on: ed.caret_blink_on,
        minx: 0.0,
        miny: 0.0,
        scale: 1.0,
        content_h: size.1,
        ruler: None,
        tabs: Vec::new(),
        rotation: (angle.cos(), angle.sin()),
        cell: Some(cell),
        inplace: false,
        translucent: false,
        marks: ed_marks(ed),
        fields: ed_fields(ed, field_display),
        highlight: ed_highlight(),
        background: false,
    };
    crate::ui::ime_zone::ime_zone(
        iced::widget::canvas(prog).width(size.0).height(size.1),
        |v0| Message::CommandLine(CommandLineMsg::AppendChar(v0)),
    )
}

/// The screen axes of one drawing unit along X and Y (`x`, `y`, pixels, y
/// down) made level on the screen, at the same size and handedness: the
/// frame the in-place editor lays a text out in when it is not WYSIWYG
/// (MTEXTFIXED 2). In a view turned about Z (DVIEW twist, a turned UCS
/// view) the drawing's X is not across the screen, and a level text was
/// shown turned with it.
pub(super) fn level_on_screen(x: Vector, y: Vector) -> (Vector, Vector) {
    let size = x.x.hypot(x.y);
    let mirrored = x.x * y.y - x.y * y.x > 0.0;
    (
        Vector::new(size, 0.0),
        Vector::new(0.0, if mirrored { size } else { -size }),
    )
}

/// The angle the in-place editor shows the text at: its own, or level when
/// the editor is not WYSIWYG (MTEXTFIXED 2).
pub(super) fn editor_angle(ed: &super::super::mtext_editor::MTextEditorState) -> f32 {
    if crate::app::mtext_prefs::prefs().wysiwyg {
        ed.rotation_input_value().unwrap_or(0.0) as f32
    } else {
        0.0
    }
}

/// The editing surface with the tag under text the editor just changed and
/// the right-click menu; a press outside an open menu closes it.
fn with_editor_menus<'a>(
    ed: &super::super::mtext_editor::MTextEditorState,
    cell: super::super::table_cell_edit::CellCanvas,
    angle: f32,
    bottom_inset: f32,
    toolbar_setting_on: bool,
    surface: Element<'a, Message>,
) -> Element<'a, Message> {
    let (sin, cos) = angle.sin_cos();
    let place = |u: f32, v: f32| cell.project(u * cos - v * sin, u * sin + v * cos);
    let tag = mtext_menu::context::smart_tag(ed, place);
    let menu = mtext_menu::context::context_menu(ed, toolbar_setting_on);
    if tag.is_none() && menu.is_none() {
        return surface;
    }
    let mut layers = stack![surface];
    if let Some((at, tag)) = tag {
        layers = layers.push(position_canvas_overlay(at, tag));
    }
    if let Some((at, panel)) = menu {
        layers = layers
            .push(
                mouse_area(iced::widget::Space::new().width(Fill).height(Fill))
                    .on_press(Message::MText(MTextMsg::ContextClose))
                    .on_right_press(Message::MText(MTextMsg::ContextClose)),
            )
            .push(position_canvas_overlay_clamped(at, bottom_inset, Vector::ZERO, panel));
    }
    layers.into()
}

/// A drawing-scale editing surface and a separate formatting toolbar.
pub(super) fn mtext_inplace_overlay<'a>(
    ed: &'a super::super::mtext_editor::MTextEditorState,
    styles: Vec<String>,
    cell: super::super::table_cell_edit::CellCanvas,
    size: (f32, f32),
    show_toolbar: bool,
    toolbar_setting_on: bool,
    field_display: bool,
    bottom_inset: f32,
) -> Element<'a, Message> {
    let angle = editor_angle(ed);
    let prog = MTextPreview {
        segments: mtext_preview_segments(ed),
        fills: mtext_preview_fills(ed),
        boxes: ed.glyph_boxes.clone(),
        sel: ed.sel,
        caret: ed.caret,
        caret_on: ed.caret_blink_on,
        minx: 0.0,
        miny: 0.0,
        scale: 1.0,
        content_h: size.1,
        ruler: ed.ruler.then(|| {
            let width = ed.frame_width() as f32;
            let growth = ed.box_growth();
            let left = if growth == 2.0 {
                -width * 0.5
            } else if growth < 0.0 {
                -width
            } else {
                0.0
            };
            BoxRuler {
                left,
                right: left + width,
                growth,
            }
        }),
        tabs: ed_tabs(ed),
        rotation: (angle.cos(), angle.sin()),
        cell: Some(cell),
        inplace: true,
        // A multileader owns additional graphics and cannot be hidden whole.
        translucent: ed.editing.is_none() || ed.hidden_source_tab.is_some(),
        marks: ed_marks(ed),
        fields: ed_fields(ed, field_display),
        highlight: ed_highlight(),
        background: crate::app::mtext_prefs::prefs().show_background,
    };
    let surface = crate::ui::ime_zone::ime_zone(
        iced::widget::canvas(prog).width(size.0).height(size.1),
        |v0| Message::CommandLine(CommandLineMsg::AppendChar(v0)),
    );
    let surface = with_editor_menus(ed, cell, angle, bottom_inset, toolbar_setting_on, surface);
    // Keep the commonly edited fields visible together on a normal viewport.
    // The first row still scrolls horizontally when the viewport is narrow.
    // The toolbar takes the width its controls need and scrolls sideways
    // only in a window narrower than that; this is the width it is kept
    // inside the window by.
    let toolbar_width = size.0.min(1200.0).max(1.0);
    // With the ribbon's Text Editor tab on show (MTEXTTOOLBAR 2), the text
    // has no toolbar of its own; a panel the tab opens shows by the text.
    if !show_toolbar {
        let x = cell.corners.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
        let bottom = cell
            .corners
            .iter()
            .map(|p| p.y)
            .fold(f32::NEG_INFINITY, f32::max);
        let mut layers = stack![surface];
        if let Some(menu) = ed.menu {
            let anchor = iced::Point::new(
                x.clamp(0.0, (size.0 - 320.0).max(0.0)),
                (bottom + 8.0).clamp(0.0, (size.1 - 200.0).max(0.0)),
            );
            layers = layers.push(position_canvas_overlay(anchor, mtext_menu::panel(ed, menu)));
        }
        return layers.into();
    }
    let drag_handle = mouse_area(
        container(text("⋮⋮").size(15))
            .height(58)
            .center_y(58)
            .padding([2, 3]),
    )
    .on_press(Message::MText(MTextMsg::ToolbarGrab))
    .interaction(iced::mouse::Interaction::Grab);
    let toolbar = container(
        row![
            drag_handle,
            mtext_editor_content(
                ed,
                &styles,
                crate::ui::modal::ModalSizing::FILL,
                0.0,
                true,
                field_display,
            )
        ]
        .spacing(2),
    )
    .style(container::bordered_box)
    .padding(3);
    let x = cell
        .corners
        .iter()
        .map(|p| p.x)
        .fold(f32::INFINITY, f32::min);
    let y = cell
        .corners
        .iter()
        .map(|p| p.y)
        .fold(f32::INFINITY, f32::min);
    let bottom = cell
        .corners
        .iter()
        .map(|p| p.y)
        .fold(f32::NEG_INFINITY, f32::max);
    let toolbar_y = if y >= 95.0 {
        y - 95.0
    } else {
        bottom.min((size.1 - 95.0).max(0.0))
    };
    let anchor = iced::Point::new(
        (x + ed.toolbar_offset.x).clamp(0.0, (size.0 - toolbar_width).max(0.0)),
        (toolbar_y + ed.toolbar_offset.y).clamp(0.0, (size.1 - 100.0).max(0.0)),
    );
    // Laid out at its own width and kept inside the canvas: a toolbar wider
    // than the room right of the text moves left.
    mouse_area(stack![
        surface,
        position_canvas_overlay_clamped(anchor, 0.0, Vector::ZERO, toolbar.into())
    ])
    .on_move(|v0| Message::MText(MTextMsg::ToolbarMove(v0)))
    .on_release(Message::MText(MTextMsg::ToolbarRelease))
    .into()
}

pub(super) fn mtext_editor_overlay<'a>(
    ed: &'a super::super::mtext_editor::MTextEditorState,
    styles: Vec<String>,
    modal_offset: iced::Vector,
    modal_resize: iced::Vector,
    modal_content_size: Option<iced::Size>,
    field_display: bool,
) -> Element<'a, Message> {
    let writing_area_px = modal_content_size
        .map(|size| size.width - 2.0 * MTEXT_PREVIEW_PAD)
        .unwrap_or(MTEXT_EDITOR_WRITING_WIDTH)
        .max(80.0);
    let measurement = mtext_editor_content(
        ed,
        &styles,
        crate::ui::modal::ModalSizing::INTRINSIC,
        (writing_area_px * 0.5).max(1.0),
        false,
        field_display,
    );
    let content = mtext_editor_content(
        ed,
        &styles,
        crate::ui::modal::ModalSizing::FILL,
        (writing_area_px * 0.5).max(1.0),
        false,
        field_display,
    );
    let content = crate::ui::modal::intrinsic_with_min(
        measurement,
        content,
        iced::Size::INFINITE,
        modal_resize,
        MTEXT_EDITOR_MIN_SIZE,
    );

    crate::ui::modal::modal(
        iced::widget::Space::new().width(Fill).height(Fill),
        t!("Text Editor"),
        content,
        Message::MText(MTextMsg::Ok),
        modal_offset,
        crate::ui::modal::ModalOptions::STANDARD,
    )
}

/// The right-click menu of a first-row field with a value of its own. One
/// `mouse_area` row: a button inside a `ContextMenu` overlay loses its press
/// state on every rebuild and never publishes (see `xref_manager::menu_row`).
fn reset_menu(field: &'static str, value: &str) -> Element<'static, Message> {
    let row = iced::widget::mouse_area(
        container(text(crate::tf!("Reset to style ({value})")).size(12)).padding([5, 12]),
    )
    .on_press(Message::MText(MTextMsg::ResetToStyle(field)))
    .interaction(iced::mouse::Interaction::Pointer);
    container(row)
        .style(container::bordered_box)
        .padding(2)
        .into()
}

fn mtext_editor_content<'a>(
    ed: &'a super::super::mtext_editor::MTextEditorState,
    styles: &[String],
    sizing: crate::ui::modal::ModalSizing,
    intrinsic_preview_height: f32,
    toolbar_only: bool,
    field_display: bool,
) -> Element<'a, Message> {
    let width = sizing.width;
    let height = sizing.height;
    let preview_height = if matches!(height, iced::Length::Fill) {
        iced::Length::Fill
    } else {
        iced::Length::Fixed(intrinsic_preview_height)
    };
    use iced::widget::canvas;

    // A number box whose text reads as `kind`, with the red edge and the
    // reason while it does not read.
    let small_input = |placeholder: &'static str,
                       val: &str,
                       kind: crate::entities::entry::EntryKind,
                       on: fn(String) -> Message,
                       w: f32|
     -> Element<'static, Message> {
        let input = text_input(placeholder, val)
            .on_input(on)
            .on_submit(Message::MText(MTextMsg::FieldSubmit))
            .width(iced::Length::Fixed(w))
            .padding(3)
            .size(12);
        crate::ui::style::panel_look::number_checked(input, val, kind, text_input::default)
    };

    // ── Row 1: the object's own values, each labelled ──────────────────────
    // A label above its control; font, height, width and oblique also say,
    // on a line of their own under the label, where their value comes from:
    // the style (green), the text's own (red), or the style with overrides
    // (orange).
    let labelled = |name: std::borrow::Cow<'static, str>,
                    origin: Option<super::super::mtext_editor::ValueOrigin>,
                    control: Element<'a, Message>|
     -> Element<'a, Message> {
        use super::super::mtext_editor::ValueOrigin;
        let mark: Element<'a, Message> = match origin {
            Some(origin) => {
                let (label, accent): (_, fn(&Theme) -> iced::Color) = match origin {
                    ValueOrigin::Style => (crate::tr!("mtext-object-origin", "style"), |theme| {
                        theme.palette().success.base.color
                    }),
                    ValueOrigin::Custom => (crate::tr!("mtext-object-origin", "custom"), |theme| {
                        theme.palette().danger.base.color
                    }),
                    ValueOrigin::Mixed => (crate::tr!("mtext-object-origin", "mixed"), |theme| {
                        theme.palette().warning.base.color
                    }),
                };
                text(label)
                    .size(10)
                    .font(iced::Font {
                        style: iced::font::Style::Italic,
                        ..iced::Font::DEFAULT
                    })
                    .style(move |theme: &Theme| {
                        // Readable on the editor's panel, lighter than the
                        // base in a dark theme and darker in a light one.
                        let background = theme.palette().background;
                        text::Style {
                            color: Some(crate::ui::style::common::readable_accent(
                                accent(theme),
                                background.weak.color,
                                background.base.text,
                            )),
                        }
                    })
                    .into()
            }
            None => iced::widget::Space::new().into(),
        };
        if toolbar_only {
            return row![
                column![text(name).size(10), container(mark).height(13)].spacing(0),
                control
            ]
            .spacing(3)
            .align_y(iced::Alignment::Center)
            .into();
        }
        // The mark keeps its line when there is none, and every control sits
        // in a band of one height: the labels, the marks and the controls
        // each share one line whatever the control's own height.
        let mark = container(mark).height(13);
        let control = container(control).height(30).center_y(30);
        iced::widget::column![text(name).size(11), mark, control]
            .spacing(0)
            .into()
    };
    let mut style_opts: Vec<String> = if styles.is_empty() {
        vec!["Standard".to_string()]
    } else {
        styles.to_vec()
    };
    if !style_opts.contains(&ed.style) {
        style_opts.push(ed.style.clone());
    }
    let style_pl =
        crate::ui::dropdown_list::pick_list(Some(ed.style.clone()), style_opts, |value| {
            value.to_string()
        })
        .on_select(|v0| Message::MText(MTextMsg::Style(v0)))
        .text_size(11)
        .width(iced::Length::Fixed(if toolbar_only { 82.0 } else { 96.0 }));
    let annotative = checkbox(ed.annotative)
        .on_toggle(|v0| Message::MText(MTextMsg::Annotative(v0)))
        .size(14);
    // Without a font of its own the text draws with the style's, which the
    // field shows (the mark under the label says "By style").
    let font = ed.font_field();
    let selected = match &ed.object_style.font {
        Some(style_font) if font.trim().is_empty() => style_font.clone(),
        _ => crate::ui::font_picker::FontChoice::of_name(&font),
    };
    let file = match &selected {
        crate::ui::font_picker::FontChoice::Stroke(file) => file.clone(),
        _ => font,
    };
    let font_pl = crate::ui::font_picker::view(crate::ui::font_picker::FontPicker {
        state: &ed.font_picker,
        selected,
        file,
        width: iced::Length::Fixed(if toolbar_only { 120.0 } else { 150.0 }),
        read_only: false,
        on_event: |v0| Message::MText(MTextMsg::FontPicker(v0)),
    });
    // Same colour picker as the Properties panel (named swatches + "More…" full
    // palette), applied to the selection or the whole text.
    let color_pl = iced::widget::container(crate::ui::color_select::color_selector(
        ed.color_field(),
        ed.color_list_open == Some(crate::ui::messages::MTextColorList::Toolbar),
        crate::ui::color_select::ColorExtras {
            by_layer: true,
            by_block: false,
            ..Default::default()
        },
        |v0| Message::MText(MTextMsg::ColorChanged(v0)),
        Message::MText(MTextMsg::ColorPickerToggle(crate::ui::messages::MTextColorList::Toolbar)),
        Message::ColorWindow(ColorWindowMsg::OpenColorWindow(crate::app::ColorPickTarget::MText, ed.color_field())),
    ))
    .width(iced::Length::Fixed(if toolbar_only {
        110.0
    } else {
        150.0
    }));

    // A value of the text's own takes "Reset to style" on a right click.
    let resettable = |field: &'static str,
                      origin: Option<super::super::mtext_editor::ValueOrigin>,
                      cell: Element<'a, Message>|
     -> Element<'a, Message> {
        if origin != Some(super::super::mtext_editor::ValueOrigin::Custom) {
            return cell;
        }
        let value = ed.style_value(field);
        iced_aw::ContextMenu::new(cell, move || reset_menu(field, &value)).into()
    };
    let font_origin = Some(ed.value_origin("font"));
    let height_origin = ed.height_origin();
    let height_text = ed.height_field();
    let width_origin = Some(ed.value_origin("width"));
    let oblique_origin = Some(ed.value_origin("oblique"));
    let row1 = row![
        labelled(
            t!("Style"),
            None,
            row![style_pl, mtext_menu::style_menu(ed)]
                .spacing(2)
                .align_y(iced::Alignment::Center)
                .into()
        ),
        resettable(
            "font",
            font_origin,
            labelled(t!("Font"), font_origin, font_pl)
        ),
        resettable(
            "height",
            height_origin,
            labelled(
                t!("Height"),
                height_origin,
                small_input(
                    "2.5",
                    ed.span_field("height", &height_text),
                    crate::entities::entry::LENGTH,
                    |v0| Message::MText(MTextMsg::Height(v0)),
                    64.0
                )
            )
        ),
        resettable(
            "width",
            width_origin,
            labelled(
                t!("Width factor"),
                width_origin,
                small_input(
                    "1",
                    ed.span_field("width", &ed.width),
                    crate::entities::entry::EntryKind::Scalar,
                    |v0| Message::MText(MTextMsg::Width(v0)),
                    64.0
                )
            )
        ),
        resettable(
            "oblique",
            oblique_origin,
            labelled(
                crate::tr!("mtext-object-origin", "oblique").into(),
                oblique_origin,
                row![
                    small_input(
                        "0",
                        ed.span_field("oblique", &ed.oblique),
                        crate::entities::entry::EntryKind::Angle,
                        |v0| Message::MText(MTextMsg::Oblique(v0)),
                        52.0
                    ),
                    text("°").size(12)
                ]
                .spacing(3)
                .align_y(iced::Alignment::Center)
                .into()
            )
        ),
        labelled(
            t!("Rotation"),
            None,
            row![
                small_input(
                    "0",
                    &ed.rotation,
                    crate::entities::entry::EntryKind::Angle,
                    |v0| Message::MText(MTextMsg::Rotation(v0)),
                    52.0
                ),
                text("°").size(12)
            ]
            .spacing(3)
            .align_y(iced::Alignment::Center)
            .into()
        ),
        labelled(t!("Color"), None, color_pl.into()),
        labelled(
            "".into(),
            None,
            row![annotative, text(t!("Annotative")).size(11)]
                .spacing(3)
                .align_y(iced::Alignment::Center)
                .into()
        ),
    ]
    .spacing(if toolbar_only { 4 } else { 10 })
    .align_y(iced::Alignment::Start)
    .width(if toolbar_only {
        iced::Length::Shrink
    } else {
        width
    });

    // ── Row 2: character formatting, undo, alignment and the menus ─────────
    // Below its full width the row scrolls sideways; the thin bar sits
    // under the controls, never over them.
    // The floating toolbar is as wide as its controls (#5070): its rows
    // scroll only when the window is narrower than that.
    let row_width = if toolbar_only {
        iced::Length::Shrink
    } else {
        width
    };
    let row2 = iced::widget::scrollable(mtext_toolbar::format_row(ed))
        .id("mtext-toolbar-2")
        .direction(iced::widget::scrollable::Direction::Horizontal(
            iced::widget::scrollable::Scrollbar::new()
                .width(4)
                .scroller_width(4)
                .spacing(2),
        ))
        .width(row_width);

    if toolbar_only {
        let fields = scrollable(row1)
            .direction(iced::widget::scrollable::Direction::Horizontal(
                iced::widget::scrollable::Scrollbar::new()
                    .width(3)
                    .scroller_width(3),
            ))
            .width(row_width);
        return column![
            fields,
            row![row2, mtext_toolbar::compact_status_bar(ed)]
                .spacing(3)
                .align_y(iced::Alignment::Center)
        ]
        .spacing(2)
        .into();
    }

    let preview_scale = ed.preview_scale();

    // ── Body: the rendered preview (the editor is preview-only). It fills the
    // space left by the toolbars, so the resizable modal's extra height flows
    // into the text area. ─────────────────────────────────────────────────
    let body: Element<'a, Message> = if !matches!(height, iced::Length::Fill) {
        // The preview is a flexible scroll viewport. Measuring its real canvas
        // would make long/wide MText dictate the dialog size, so the intrinsic
        // pass uses an empty viewport proxy. The toolbars alone determine its
        // width; the preview height follows that measured writing width.
        container(Space::new())
            .style(move |theme: &Theme| {
                let palette = theme.palette();
                container::Style {
                    background: Some(Background::Color(palette.background.base.color)),
                    border: Border {
                        color: palette.background.neutral.color,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                }
            })
            .padding(2)
            .width(width)
            .height(preview_height)
            .into()
    } else {
        let segments = mtext_preview_segments(ed);
        // The preview shows the text at the angle it will have in the drawing,
        // unless that is steeper than 45°: vertical or upside-down text is
        // laid out level, so it reads along the caret and the keyboard.
        let angle = ed.rotation_input_value().unwrap_or(0.0) as f32;
        let rotation = if angle == 0.0 || angle.cos() < std::f32::consts::FRAC_1_SQRT_2 {
            (1.0, 0.0)
        } else {
            (angle.cos(), angle.sin())
        };
        let (mut minx, mut miny, mut maxx, mut maxy) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let mut extend = |x: f32, y: f32| {
            let (x, y) = turn(rotation, x, y);
            minx = minx.min(x);
            miny = miny.min(y);
            maxx = maxx.max(x);
            maxy = maxy.max(y);
        };
        for (seg, _, _) in &segments {
            for &(x, y) in seg {
                extend(x, y);
            }
        }
        // Include glyph boxes so all-whitespace / box-only lines still anchor
        // the transform (hit-testing relies on minx/miny).
        for b in &ed.glyph_boxes {
            for (x, y) in [
                (b.xmin, b.ymin),
                (b.xmax, b.ymin),
                (b.xmax, b.ymax),
                (b.xmin, b.ymax),
            ] {
                extend(x, y);
            }
        }
        let scale = preview_scale;
        // The ruler reads along the layout's x axis, so a turned preview has
        // none (the status bar's field still sets the width). The box grows
        // from its attachment: rightwards, both ways or leftwards.
        let ruler = (rotation == (1.0, 0.0)).then(|| {
            let width = ed.frame_width() as f32;
            let growth = ed.box_growth();
            let (left, right) = if growth == 2.0 {
                (-width * 0.5, width * 0.5)
            } else if growth < 0.0 {
                (-width, 0.0)
            } else {
                (0.0, width)
            };
            BoxRuler {
                left,
                right,
                growth,
            }
        });
        if let Some(ruler) = ruler {
            if maxx < minx {
                (minx, maxx, miny, maxy) = (ruler.left, ruler.right, 0.0, 0.0);
            }
            minx = minx.min(ruler.left);
            maxx = maxx.max(ruler.right);
        }
        let band = ruler.map_or(0.0, |_| MTEXT_RULER_H);
        let content_h = band
            + if maxx >= minx {
                ((maxy - miny) * scale + 2.0 * MTEXT_PREVIEW_PAD).max(40.0)
            } else {
                40.0
            };
        // Multi-column MTEXT lays its columns out side by side, so the content
        // can be wider than the editor; size the canvas to the real content
        // width and let the scroll area pan horizontally to reach later columns.
        let content_w = if maxx >= minx {
            ((maxx - minx).max(ed.rect_width as f32) * scale + 2.0 * MTEXT_PREVIEW_PAD).max(40.0)
        } else {
            ed.rect_width as f32 * scale + 2.0 * MTEXT_PREVIEW_PAD
        };
        let prog = MTextPreview {
            segments,
            fills: mtext_preview_fills(ed),
            boxes: ed.glyph_boxes.clone(),
            sel: ed.sel,
            caret: ed.caret,
            caret_on: ed.caret_blink_on,
            minx,
            miny,
            scale,
            content_h,
            ruler,
            tabs: ed_tabs(ed),
            rotation,
            cell: None,
            inplace: false,
            translucent: false,
            marks: ed_marks(ed),
            fields: ed_fields(ed, field_display),
            highlight: ed_highlight(),
            background: false,
        };
        let cv = canvas(prog)
            .width(iced::Length::Fixed(content_w))
            .height(iced::Length::Fixed(content_h));
        // The preview fills the space the toolbars leave; it scrolls in BOTH
        // directions so a taller-than-view text scrolls vertically and a
        // wider-than-view multi-column text scrolls horizontally.
        use iced::widget::scrollable::{Direction, Scrollbar};
        // Typing into the preview goes through the platform input method, so
        // Chinese, Japanese and Korean text can be entered (#2231).
        let cv = crate::ui::ime_zone::ime_zone(cv, |v0| Message::CommandLine(CommandLineMsg::AppendChar(v0)));
        container(
            iced::widget::scrollable(cv)
                .direction(Direction::Both {
                    vertical: Scrollbar::default(),
                    horizontal: Scrollbar::default(),
                })
                .width(width)
                .height(preview_height),
        )
        .style(move |theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.background.base.color)),
                border: Border {
                    color: palette.background.neutral.color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            }
        })
        .padding(2)
        .id("mtext-editor-viewport")
        .width(width)
        .height(preview_height)
        .into()
    };

    container(
        column![row1, row2, body, mtext_toolbar::status_bar(ed, width)]
            .spacing(6)
            .width(width)
            .height(height),
    )
    .width(width)
    .height(height)
    .into()
}

/// Position a cursor-anchored panel inside the drawing's safe rectangle. The
/// panel is laid out first, so edge flipping uses its actual translated size
/// instead of estimates. `bottom_inset` reserves overlaid controls such as the
/// command line.
///
/// `offset` shifts the preferred placement from the anchor before the fit /
/// flip logic runs (e.g. to put a specific row of a menu under the pointer).
/// When the shifted panel does not fit it flips to the other side of the
/// *original* anchor, so the pointer never ends up over an unintended row.
pub(super) fn position_canvas_overlay_clamped<'a>(
    anchor: iced::Point,
    bottom_inset: f32,
    offset: Vector,
    panel: Element<'a, Message>,
) -> Element<'a, Message> {
    Element::new(ClampedPin {
        content: iced::widget::opaque(panel),
        anchor,
        bottom_inset: bottom_inset.max(0.0),
        gap: 0.0,
        offset,
        passive: false,
        placed: None,
        flyout_back: None,
    })
}

/// As [`position_canvas_overlay_clamped`], fitted once: the spot is kept in
/// `placed` and later layouts reuse it, moving the panel only as far as it
/// must to stay inside the safe area. When the panel grows (a submenu
/// opened) it keeps its top and becomes as tall as the room below it allows,
/// its rows scrolling inside it, so nothing under the pointer moves.
pub(super) fn position_canvas_overlay_placed<'a>(
    anchor: iced::Point,
    bottom_inset: f32,
    offset: Vector,
    placed: MenuPlacement,
    panel: Element<'a, Message>,
) -> Element<'a, Message> {
    Element::new(ClampedPin {
        content: iced::widget::opaque(panel),
        anchor,
        bottom_inset: bottom_inset.max(0.0),
        gap: 0.0,
        offset,
        passive: false,
        placed: Some(placed),
        flyout_back: None,
    })
}

/// A submenu's flyout: its top at `anchor` (the menu's right edge, at the
/// submenu's row), or left of the menu (`back` wide) when the right side
/// has no room; moved up only as far as it must to stay on screen.
fn position_menu_flyout<'a>(
    anchor: iced::Point,
    bottom_inset: f32,
    back: f32,
    panel: Element<'a, Message>,
) -> Element<'a, Message> {
    Element::new(ClampedPin {
        content: iced::widget::opaque(panel),
        anchor,
        bottom_inset: bottom_inset.max(0.0),
        gap: 0.0,
        offset: Vector::ZERO,
        passive: false,
        placed: None,
        flyout_back: Some(back),
    })
}

/// Keep a floating panel close to the cursor without letting it cover the
/// pointer or leave the drawing's safe rectangle.
pub(super) fn position_canvas_overlay_near_cursor<'a>(
    cursor: iced::Point,
    bottom_inset: f32,
    panel: Element<'a, Message>,
) -> Element<'a, Message> {
    Element::new(ClampedPin {
        content: iced::widget::opaque(panel),
        anchor: cursor,
        bottom_inset: bottom_inset.max(0.0),
        gap: 12.0,
        offset: Vector::ZERO,
        passive: false,
        placed: None,
        flyout_back: None,
    })
}

/// Native parameter help stays within the viewport and passes input through.
pub(super) fn grip_tip_overlay<'a>(
    anchor: iced::Point,
    bottom_inset: f32,
    value: String,
) -> Element<'a, Message> {
    let panel = container(
        text(value)
            .size(12)
            .shaping(iced::advanced::text::Shaping::Advanced),
    )
    .padding(6)
    .width(Length::Fit.max(420.0))
    .style(container::bordered_box);
    Element::new(ClampedPin {
        content: panel.into(),
        anchor,
        bottom_inset: bottom_inset.max(0.0),
        gap: 12.0,
        offset: Vector::ZERO,
        passive: true,
        placed: None,
        flyout_back: None,
    })
}

/// Measured, wrapping text in the existing clamped panel layout. Input goes
/// straight through, including clicks directly on the result text.
pub(super) fn measurement_overlay<'a>(
    anchor: iced::Point,
    bottom_inset: f32,
    value: String,
) -> Element<'a, Message> {
    // Inquiry commands return a compact, comma-separated summary for the
    // command line. Show its fields on separate lines in the transient HUD,
    // without altering the command-line history or the measured precision.
    let display_value = if value.contains("\n") {
        value.replace(",  ", "\n").replace(", ", "\n")
    } else {
        value
    };
    let panel = container(text(display_value).size(12))
        .padding([6, 8])
        .width(Length::Fit.max(300.0))
        .style(measurement_panel);
    Element::new(ClampedPin {
        content: panel.into(),
        anchor,
        bottom_inset: bottom_inset.max(0.0),
        gap: 18.0,
        offset: Vector::ZERO,
        passive: true,
        placed: None,
        flyout_back: None,
    })
}

/// The values of a live measurement, each beside its line or in its corner,
/// and a square in each right angle. Input goes straight through, as for
/// [`measurement_overlay`].
pub(super) fn measurement_labels_overlay<'a>(
    labels: Vec<ScreenLabel>,
    angles: Vec<ScreenAngle>,
    area: Rectangle,
) -> Element<'a, Message> {
    let squares = angles.iter().filter_map(right_angle_mark).collect();
    let angles: Vec<_> = angles
        .into_iter()
        .filter(|angle| angle.text.is_some())
        .collect();
    let panels = labels
        .iter()
        .map(|label| &label.text)
        .chain(angles.iter().filter_map(|angle| angle.text.as_ref()))
        .map(|value| {
            container(text(value.clone()).size(12))
                .padding([2, 5])
                .style(measurement_panel)
                .into()
        })
        .collect();
    let values = Element::new(MeasurementLabels {
        labels,
        angles,
        panels,
        area,
    });
    stack![
        iced::widget::canvas(RightAngles(squares))
            .width(Fill)
            .height(Fill),
        values
    ]
    .into()
}

/// The squares that mark right angles, each as [`right_angle_mark`] gives it.
struct RightAngles(Vec<[iced::Point; 3]>);

impl iced::widget::canvas::Program<Message> for RightAngles {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, Path, Stroke};
        let mut frame = Frame::new(renderer, bounds.size());
        // As the lines that Quick measures along.
        let [r, g, b, a] = crate::scene::WireModel::CYAN;
        let stroke = Stroke::default()
            .with_color(Color::from_rgba(r, g, b, a))
            .with_width(1.5);
        for &[from, inner, to] in &self.0 {
            let square = Path::new(|path| {
                path.move_to(from);
                path.line_to(inner);
                path.line_to(to);
            });
            frame.stroke(&square, stroke);
        }
        vec![frame.into_geometry()]
    }
}

/// The look of a measured value over the drawing.
fn measurement_panel(theme: &Theme) -> container::Style {
    let palette = theme.palette();
    container::Style {
        background: Some(Background::Color(palette.background.weak.color)),
        text_color: Some(palette.background.weak.text),
        border: Border {
            color: palette.background.neutral.color,
            width: 1.0,
            radius: 3.0.into(),
        },
        ..Default::default()
    }
}

struct MeasurementLabels<'a> {
    labels: Vec<ScreenLabel>,
    /// The angles that show a value.
    angles: Vec<ScreenAngle>,
    /// One for each label, then for each angle; a panel with no free place is laid out with no size.
    panels: Vec<Element<'a, Message>>,
    area: Rectangle,
}

// `update` and `mouse_interaction` keep their defaults, which ignore input.
impl Widget<Message, Theme, iced::Renderer> for MeasurementLabels<'_> {
    fn diff(&mut self, tree: &mut widget::Tree) {
        tree.diff_children(&mut self.panels);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let fit = layout::Limits::new(Size::ZERO, self.area.size());
        let nodes: Vec<layout::Node> = self
            .panels
            .iter_mut()
            .zip(&mut tree.children)
            .map(|(panel, tree)| panel.as_widget_mut().layout(tree, renderer, &fit))
            .collect();
        let sizes: Vec<Size> = nodes.iter().map(layout::Node::size).collect();
        let (beside, between) = sizes.split_at(self.labels.len());
        let mut spots = place_labels(&self.labels, beside, self.area);
        spots.extend(place_angles(&self.angles, between, self.area, &spots));
        let nodes = nodes
            .into_iter()
            .zip(spots)
            .map(|(node, spot)| match spot {
                Some(spot) => node.move_to(spot.position()),
                None => layout::Node::new(Size::ZERO),
            })
            .collect();
        layout::Node::with_children(
            limits.resolve(Length::Fill, Length::Fill, Size::ZERO),
            nodes,
        )
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        for ((panel, tree), layout) in self
            .panels
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            if layout.bounds().width > 0.0 {
                panel
                    .as_widget_mut()
                    .operate(tree, layout, renderer, operation);
            }
        }
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        for ((panel, tree), layout) in self
            .panels
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
        {
            if layout.bounds().width > 0.0 {
                panel
                    .as_widget()
                    .draw(tree, renderer, theme, style, layout, cursor, viewport);
            }
        }
    }
}

struct ClampedPin<'a> {
    content: Element<'a, Message>,
    anchor: iced::Point,
    bottom_inset: f32,
    gap: f32,
    /// Preferred placement shift from the anchor (applied before fitting).
    offset: Vector,
    /// Readouts prefer above the cursor and never participate in input.
    passive: bool,
    /// Where the popup was first fitted: once set, it stays there.
    placed: Option<MenuPlacement>,
    /// A submenu flyout: the width of the menu it opens from, to open on
    /// its left when the right side has no room.
    flyout_back: Option<f32>,
}

impl Widget<Message, Theme, iced::Renderer> for ClampedPin<'_> {
    fn tag(&self) -> widget::tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> widget::tree::State {
        self.content.as_widget().state()
    }

    fn diff(&mut self, tree: &mut widget::Tree) {
        self.content.as_widget_mut().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        const MARGIN: f32 = 4.0;

        let max = limits.max();
        let safe = Size::new(
            (max.width - MARGIN * 2.0).max(0.0),
            (max.height - self.bottom_inset - MARGIN * 2.0).max(0.0),
        );
        let mut node = self.content.as_widget_mut().layout(
            tree,
            renderer,
            &layout::Limits::new(Size::ZERO, safe),
        );
        let content = node.size();
        let bottom_inset = self.bottom_inset;

        let max_x = (max.width - MARGIN - content.width).max(MARGIN);
        let right = self.anchor.x + self.gap + self.offset.x;
        let left = self.anchor.x - self.gap - content.width;
        let x = if right <= max_x {
            right.max(MARGIN)
        } else if left >= MARGIN {
            left
        } else {
            max_x
        };

        let max_y = (max.height - bottom_inset - MARGIN - content.height).max(MARGIN);
        let below = self.anchor.y + self.gap + self.offset.y;
        let above = self.anchor.y - self.gap - content.height;
        let y = if self.passive && above >= MARGIN && above <= max_y {
            above
        } else if below <= max_y {
            below.max(MARGIN)
        } else if above >= MARGIN {
            above
        } else {
            max_y
        };

        // A cursor over the command-line inset can put even the "above"
        // candidate below the safe area. Keep this passive readout inside it.
        let y = if self.passive { y.min(max_y) } else { y };
        // A placed popup keeps its first spot (#194: it jumped when the
        // notifications above the command line faded). Grown taller than
        // the room below it (a submenu opened near the bottom), it keeps its
        // top and is cut to that room, its rows scrolling inside it: moving
        // it up put another row under the pointer, so the next click picked
        // the wrong one (#334). Only with less than a few rows of room left
        // does it move up.
        const MIN_ROOM: f32 = 96.0;
        let (x, y) = match self.placed.as_ref() {
            Some(placed) => match placed.get() {
                Some(at) => {
                    let x = at.x.min(max_x).max(MARGIN);
                    let room = max.height - bottom_inset - MARGIN - at.y;
                    if content.height <= room || room < MIN_ROOM {
                        (x, at.y.min(max_y).max(MARGIN))
                    } else {
                        node = self.content.as_widget_mut().layout(
                            tree,
                            renderer,
                            &layout::Limits::new(Size::ZERO, Size::new(safe.width, room)),
                        );
                        (x, at.y.max(MARGIN))
                    }
                }
                None => {
                    placed.set(Some(iced::Point::new(x, y)));
                    (x, y)
                }
            },
            None => (x, y),
        };
        // A flyout opens right of its menu, or left of it when there is no
        // room; it keeps its row's height and moves up only as far as it
        // must, so the menu it opens from never moves (#334).
        let (x, y) = match self.flyout_back {
            Some(back) => {
                let right = self.anchor.x;
                let left = self.anchor.x - back - content.width;
                let x = if right <= max_x {
                    right
                } else if left >= MARGIN {
                    left
                } else {
                    max_x
                };
                (x, self.anchor.y.min(max_y).max(MARGIN))
            }
            None => (x, y),
        };
        node = node.move_to(iced::Point::new(x, y));
        let size = limits.resolve(Length::Fill, Length::Fill, node.size());
        layout::Node::with_children(size, vec![node])
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.content.as_widget_mut().operate(
            tree,
            layout.children().next().unwrap(),
            renderer,
            operation,
        );
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if self.passive {
            return;
        }
        self.content.as_widget_mut().update(
            tree,
            event,
            layout.children().next().unwrap(),
            cursor,
            renderer,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if self.passive {
            return mouse::Interaction::None;
        }
        self.content.as_widget().mouse_interaction(
            tree,
            layout.children().next().unwrap(),
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if let Some(clipped_viewport) = bounds.intersection(viewport) {
            self.content.as_widget().draw(
                tree,
                renderer,
                theme,
                style,
                layout.children().next().unwrap(),
                cursor,
                &clipped_viewport,
            );
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut widget::Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            tree,
            layout.children().next().unwrap(),
            renderer,
            viewport,
            translation,
        )
    }
}

// ── Viewport right-click context menu ──────────────────────────────────────

/// Horizontal inset so the pointer rests inside the default row, not on the
/// panel's border, when the menu opens.
const MENU_CURSOR_INSET_X: f32 = 24.0;
/// Width of the icon gutter every row reserves so labels line up whether or
/// not the row carries a glyph (object snaps, command icons).
const MENU_GUTTER_W: f32 = 18.0;
const MENU_ICON_SIZE: f32 = km::ROW_ICON;
/// Trailing check mark of checked rows; sits in the submenu caret column.
const MENU_CHECK_SIZE: f32 = km::BAR_ICON;

/// The gutter cell: the row's glyph, faded with a disabled row, or empty
/// space of the same width.
fn context_menu_gutter(icon: Option<MenuIcon>, enabled: bool) -> Element<'static, Message> {
    use crate::ui::icons;
    let chrome = |bytes| {
        if enabled {
            icons::themed::<Message>(bytes, MENU_ICON_SIZE)
        } else {
            icons::themed_disabled::<Message>(bytes, MENU_ICON_SIZE)
        }
    };
    let cell: Element<'static, Message> = match icon {
        Some(MenuIcon::Snap(t)) => chrome(icons::osnap(t)),
        Some(MenuIcon::Mtp) => chrome(icons::mtp_icon()),
        Some(MenuIcon::Chrome(bytes)) => chrome(bytes),
        Some(MenuIcon::Tool(bytes)) if enabled => icons::semantic(bytes, MENU_ICON_SIZE),
        Some(MenuIcon::Tool(bytes)) => icons::semantic_disabled(bytes, MENU_ICON_SIZE),
        None => iced::widget::Space::new()
            .width(MENU_ICON_SIZE)
            .height(MENU_ICON_SIZE)
            .into(),
    };
    container(cell)
        .width(Length::Fixed(MENU_GUTTER_W))
        .align_x(iced::Center)
        .align_y(iced::Center)
        .into()
}

/// Render the right-click context menu (rows from
/// `ui::popup::context_menu::build_context_menu`). The panel is placed so the
/// default row sits under the pointer: right-click then left-click in place
/// completes the step without moving the mouse (commercial solutions anchor their shortcut
/// menu the same way). `highlighted` is the keyboard highlight, if any.
pub(super) fn viewport_context_menu_overlay(
    pos: iced::Point,
    bottom_inset: f32,
    menu: &ContextMenu,
    highlighted: Option<usize>,
    placed: MenuPlacement,
    beside: bool,
) -> Element<'static, Message> {
    // The kit menu's separator: a hairline centred in the separator
    // height the model counts (`MENU_SEP_H`).
    let sep = || crate::ui::kit::menu::entry(crate::ui::kit::menu::Item::Separator);

    // Index into `menu.selectable()` of the row being rendered, so the
    // keyboard highlight lands on the same row the model counts.
    let mut sel_idx = 0usize;
    let mut items: Vec<Element<'static, Message>> = Vec::new();
    // With `beside`, the open submenu's entries: drawn in a flyout next to
    // the menu instead of inside it under their row.
    let mut flyout: Vec<Element<'static, Message>> = Vec::new();

    for row in &menu.rows {
        match row {
            MenuRow::Item(item) => {
                let is_hl = highlighted == Some(sel_idx);
                items.push(context_menu_row(item, 0.0, is_hl));
                sel_idx += 1;
            }
            MenuRow::Separator => items.push(sep()),
            MenuRow::Submenu {
                id,
                label,
                icon,
                items: children,
                open,
            } => {
                let enabled = !children.is_empty();
                // Beside the menu, an open submenu's row stays lit while
                // its flyout shows.
                let is_hl = highlighted == Some(sel_idx) || (beside && *open && enabled);
                let caret = if !enabled {
                    crate::ui::icons::themed_disabled_arrow_right(km::CARET)
                } else if *open && !beside {
                    crate::ui::icons::themed_arrow_down(km::CARET)
                } else {
                    crate::ui::icons::themed_arrow_right(km::CARET)
                };
                let content = row![
                    context_menu_gutter(*icon, enabled),
                    text(label.clone())
                        .size(ui_text::UI)
                        .line_height(ui_text::line())
                        .wrapping(iced::widget::text::Wrapping::None),
                    iced::widget::Space::new().width(Fill),
                    caret,
                ]
                .spacing(km::TOOL_GAP)
                .align_y(iced::Center);
                let mut btn = button(content)
                    .padding(iced::Padding {
                        top: 0.0,
                        right: km::MENU_PAD_X,
                        bottom: 0.0,
                        left: km::TOOL_GAP,
                    })
                    .width(Fill)
                    .height(Length::Fixed(MENU_ROW_H))
                    .style(move |theme: &Theme, status| {
                        context_menu_row_style(theme, status, is_hl)
                    });
                if enabled {
                    btn = btn.on_press(Message::ContextMenu(ContextMenuMsg::SubmenuToggle(*id)));
                }
                items.push(btn.into());
                sel_idx += 1;
                if *open {
                    for child in children {
                        let is_hl = highlighted == Some(sel_idx);
                        if beside {
                            flyout.push(context_menu_row(child, 0.0, is_hl));
                        } else {
                            items.push(context_menu_row(child, km::INDENT, is_hl));
                        }
                        sel_idx += 1;
                    }
                }
            }
        }
    }

    let menu_col = column(items).spacing(0).width(Length::Fill);
    let menu_col = scrollable(menu_col)
        .height(Length::Shrink)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(km::SCROLL_THUMB_W)
                .scroller_width(km::SCROLL_THUMB_W),
        ))
        .style(crate::ui::kit::scroll_style);

    // The kit menu's frame.
    let panel = container(menu_col)
        .style(crate::ui::kit::menu::frame_style)
        .padding(crate::ui::kit::menu::inset(MENU_PAD_TOP))
        .width(Length::Fixed(menu.width));

    // Shift the panel so the default row's centre line is under the pointer.
    let offset = Vector::new(
        -MENU_CURSOR_INSET_X,
        -(menu.default_row_y() + MENU_ROW_H * 0.5),
    );
    let fitted = placed.get();
    let main = position_canvas_overlay_placed(
        pos,
        bottom_inset,
        offset,
        placed,
        crate::ui::kit::menu::keep_pointer(panel),
    );
    let Some(row_y) = menu.open_submenu_row_y().filter(|_| !flyout.is_empty()) else {
        return main;
    };
    // The flyout's first entry lines up with its submenu's row. It opens
    // from where the menu was fitted: a submenu opens after the menu is
    // shown, so that spot is known.
    let at = fitted.unwrap_or(pos + offset);
    let frame = crate::ui::kit::menu::inset(MENU_PAD_TOP);
    let flyout_panel = container(column(flyout).spacing(0).width(Length::Fill))
        .style(crate::ui::kit::menu::frame_style)
        .padding(frame)
        .width(Length::Fixed(menu.width));
    let overlap = km::line();
    let anchor = iced::Point::new(at.x + menu.width - overlap, at.y + row_y - frame.top);
    iced::widget::stack![
        main,
        position_menu_flyout(
            anchor,
            bottom_inset,
            menu.width - overlap,
            crate::ui::kit::menu::keep_pointer(flyout_panel),
        ),
    ]
    .into()
}

/// The right-click menu turned into its editor, where it was, drawn as
/// the menu is (#2619): every row with its icon and a check mark at the end
/// while it is shown, faded while hidden, a click on the row showing or
/// hiding it (submenu entries listed under their submenu, icons in one
/// column and labels in another, as in every row); the user's own
/// commands with up / down / remove; a field to add a command by name or
/// alias, `--` for a line or `>Name` for a group, with the ribbon commands
/// it matches listed under it to add with a click. As wide as its widest
/// row.
pub(super) fn context_menu_editor_overlay(
    pos: iced::Point,
    bottom_inset: f32,
    rows: &[MenuRow],
    custom: &crate::ui::popup::context_menu::MenuCustomization,
    draft: &str,
) -> Element<'static, Message> {
    use crate::app::ContextMenuEditMsg as E;
    use crate::ui::popup::context_menu::{
        command_suggestions, editor_width, row_key, user_entry_icon, MENU_GROUP, MENU_SEPARATOR,
    };
    let edit = |msg: E| Message::ContextMenuEdit(msg);
    let shown = |key: &str| !custom.hidden.iter().any(|hidden| hidden == key);
    let sep = || crate::ui::kit::menu::entry(crate::ui::kit::menu::Item::Separator);
    let label_text = |label: String, faded: bool| {
        text(label)
            .size(ui_text::UI)
            .line_height(ui_text::line())
            .wrapping(iced::widget::text::Wrapping::None)
            .style(move |theme: &Theme| iced::widget::text::Style {
                color: Some(if faded {
                    chrome::muted(theme)
                } else {
                    chrome::text(theme)
                }),
            })
    };
    // A row as the menu draws it, the check mark at its end while shown.
    let tick = |key: String, label: String, icon: Option<MenuIcon>| {
        let on = shown(&key);
        let mut content = row![
            context_menu_gutter(icon, on),
            label_text(label, !on),
            iced::widget::Space::new().width(Fill),
        ]
        .spacing(km::TOOL_GAP)
        .align_y(iced::Center);
        if on {
            content = content.push(crate::ui::icons::themed(
                crate::ui::icons::CHECK,
                MENU_CHECK_SIZE,
            ));
        }
        let row: Element<'static, Message> = button(content)
            .padding(iced::Padding {
                top: 0.0,
                right: km::MENU_PAD_X,
                bottom: 0.0,
                left: km::TOOL_GAP,
            })
            .width(Fill)
            .height(Length::Fixed(MENU_ROW_H))
            .style(|theme: &Theme, status| context_menu_row_style(theme, status, false))
            .on_press(Message::ContextMenuEdit(E::Toggle(key)))
            .into();
        row
    };
    // Headings line up with the rows' labels.
    let heading = |caption: String| -> Element<'static, Message> {
        container(crate::ui::kit::value_text(caption, true))
            .padding(iced::Padding {
                top: 0.0,
                right: km::MENU_PAD_X,
                bottom: 0.0,
                left: km::TOOL_GAP + MENU_GUTTER_W + km::TOOL_GAP,
            })
            .width(Fill)
            .height(Length::Fixed(MENU_ROW_H))
            .align_y(iced::Center)
            .into()
    };
    let mut items: Vec<Element<'static, Message>> =
        vec![heading(crate::tr!("context-menu", "editor-title"))];
    for row in rows {
        match row {
            // Repeat stays: it is the menu's default row.
            MenuRow::Item(item) if item.default => {}
            MenuRow::Item(item) => {
                if let Some(key) = row_key(row) {
                    items.push(tick(key, item.label.clone(), item.icon));
                }
            }
            MenuRow::Submenu {
                id,
                label,
                icon,
                items: children,
                ..
            } => {
                if let Some(key) = row_key(row) {
                    items.push(tick(key, label.clone(), *icon));
                }
                // Recent Input lists whatever ran last: only the whole of it hides.
                let fixed = *id != crate::ui::popup::context_menu::SubmenuId::RecentInput;
                for child in children.iter().filter(|_| fixed) {
                    let key = row_key(&MenuRow::Item(child.clone())).unwrap_or_default();
                    items.push(tick(key, child.label.clone(), child.icon));
                }
            }
            MenuRow::Separator => {}
        }
    }
    items.push(sep());
    items.push(heading(crate::tr!("context-menu", "my-commands")));
    let small = |glyph: &'static str, msg: Message| {
        button(container(text(glyph).size(ui_text::UI).line_height(ui_text::line())).center(Fill))
            .on_press(msg)
            .width(Length::Fixed(km::BAR_BUTTON))
            .height(Length::Fixed(km::BAR_BUTTON))
            .padding(0)
            .style(crate::ui::kit::flat_button_style(false))
    };
    for (index, (label, command)) in custom.custom.iter().enumerate() {
        let group = command == MENU_GROUP;
        let mut content = row![
            context_menu_gutter(user_entry_icon(command), true),
            label_text(if group { format!("{label} ▸") } else { label.clone() }, false),
            iced::widget::Space::new().width(Fill),
        ]
        .spacing(km::TOOL_GAP)
        .align_y(iced::Center);
        // The command the row runs, muted as a hint, unless it is a line
        // or a group.
        if command != MENU_SEPARATOR && !group {
            content = content.push(label_text(command.clone(), true));
        }
        content = content.push(row![
            small("↑", edit(E::Move(index, true))),
            small("↓", edit(E::Move(index, false))),
            small("×", edit(E::Remove(index))),
        ]);
        items.push(
            container(content)
                .padding(iced::Padding {
                    top: 0.0,
                    right: km::MENU_PAD_X,
                    bottom: 0.0,
                    left: km::TOOL_GAP,
                })
                .width(Fill)
                .height(Length::Fixed(MENU_ROW_H))
                .align_y(iced::Center)
                .into(),
        );
    }
    let pad = iced::Padding {
        top: km::TOOL_GAP,
        right: km::MENU_PAD_X,
        bottom: km::TOOL_GAP,
        left: km::TOOL_GAP,
    };
    items.push(
        container(
            row![
                iced::widget::text_input(&crate::tr!("context-menu", "command-placeholder"), draft)
                    .on_input(|typed| Message::ContextMenuEdit(E::Draft(typed)))
                    .on_submit(edit(E::Add))
                    .size(ui_text::UI)
                    .line_height(ui_text::line())
                    .padding(crate::ui::kit::BOX_PAD)
                    .style(crate::ui::kit::combo_style)
                    .width(Fill),
                crate::ui::kit::text_button(
                    crate::tr!("context-menu", "add"),
                    Some(edit(E::Add)),
                    false
                ),
            ]
            .spacing(km::TOOL_GAP)
            .align_y(iced::Center),
        )
        .padding(pad)
        .into(),
    );
    // What the field matches, as the ribbon's search shows it: a click adds it.
    for (command, label) in command_suggestions(draft, 8) {
        let content = row![
            context_menu_gutter(user_entry_icon(&command), true),
            label_text(label.clone(), false),
            iced::widget::Space::new().width(Fill),
            label_text(command.clone(), true),
        ]
        .spacing(km::TOOL_GAP)
        .align_y(iced::Center);
        items.push(
            button(content)
                .padding(iced::Padding {
                    top: 0.0,
                    right: km::MENU_PAD_X,
                    bottom: 0.0,
                    left: km::TOOL_GAP,
                })
                .width(Fill)
                .height(Length::Fixed(MENU_ROW_H))
                .style(|theme: &Theme, status| context_menu_row_style(theme, status, false))
                .on_press(edit(E::AddCommand(command, label)))
                .into(),
        );
    }
    items.push(sep());
    items.push(
        container(row![
            iced::widget::Space::new().width(Fill),
            crate::ui::kit::text_button(
                crate::tr!("context-menu", "done"),
                Some(edit(E::Done)),
                false
            ),
        ])
        .padding(pad)
        .into(),
    );
    let width = editor_width(rows, custom);
    let body = scrollable(column(items).spacing(0).width(Length::Fill))
        .height(Length::Shrink)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(km::SCROLL_THUMB_W)
                .scroller_width(km::SCROLL_THUMB_W),
        ))
        .style(crate::ui::kit::scroll_style);
    let panel = container(body)
        .style(crate::ui::kit::menu::frame_style)
        .padding(crate::ui::kit::menu::inset(MENU_PAD_TOP))
        .width(Length::Fixed(width));
    position_canvas_overlay_clamped(
        pos,
        bottom_inset,
        Vector::new(-MENU_CURSOR_INSET_X, 0.0),
        crate::ui::kit::menu::keep_pointer(panel),
    )
}

/// One menu row: label (bold for the default row), the keyword hint
/// right-aligned and dimmed, and a check mark in the trailing column (where
/// submenu headers draw their caret) when checked, so checked labels stay
/// aligned with the others. Disabled rows render without a press handler and
/// with faded text and icons.
fn context_menu_row(item: &MenuItem, indent: f32, highlighted: bool) -> Element<'static, Message> {
    // Rows have a fixed height: a long label must not wrap onto the next
    // row (#2170).
    let mut label_text = text(item.label.clone())
        .size(ui_text::UI)
        .line_height(ui_text::line())
        .wrapping(iced::widget::text::Wrapping::None);
    if item.default {
        label_text = label_text.font(iced::Font {
            weight: iced::font::Weight::Bold,
            ..iced::Font::DEFAULT
        });
    }
    let enabled = item.enabled;
    let mut content = row![context_menu_gutter(item.icon, enabled), label_text]
        .spacing(km::TOOL_GAP)
        .align_y(iced::Center);
    if let Some(hint) = item.hint.as_ref() {
        // Muted, as a kit menu item's shortcut.
        content = content.push(iced::widget::Space::new().width(Fill)).push(
            text(hint.clone())
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .style(move |theme: &Theme| iced::widget::text::Style {
                    color: Some(if enabled {
                        chrome::muted(theme)
                    } else {
                        chrome::muted(theme).scale_alpha(0.6)
                    }),
                }),
        );
    }
    if item.checked {
        if item.hint.is_none() {
            content = content.push(iced::widget::Space::new().width(Fill));
        }
        content = content.push(if enabled {
            crate::ui::icons::themed(crate::ui::icons::CHECK, MENU_CHECK_SIZE)
        } else {
            crate::ui::icons::themed_disabled(crate::ui::icons::CHECK, MENU_CHECK_SIZE)
        });
    }
    let mut btn = button(content)
        .padding(iced::Padding {
            top: 0.0,
            right: km::MENU_PAD_X,
            bottom: 0.0,
            left: km::TOOL_GAP + indent,
        })
        .width(Fill)
        .height(Length::Fixed(MENU_ROW_H))
        .style(move |theme: &Theme, status| context_menu_row_style(theme, status, highlighted));
    if enabled {
        btn = btn.on_press(Message::ContextMenu(ContextMenuMsg::Pick(item.action.clone())));
    }
    btn.into()
}

/// Row colours, the kit menu's: the keyboard highlight and the hovered
/// row lit with `hover`, disabled rows muted.
fn context_menu_row_style(
    theme: &Theme,
    status: button::Status,
    highlighted: bool,
) -> button::Style {
    let lit = highlighted || matches!(status, button::Status::Hovered | button::Status::Pressed);
    let (background, text_color) = match status {
        button::Status::Disabled => (None, chrome::muted(theme)),
        _ if lit => (
            Some(Background::Color(chrome::hover(theme))),
            chrome::text(theme),
        ),
        _ => (None, chrome::text(theme)),
    };
    button::Style {
        background,
        text_color,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

// ── Quad cursor menu ────────────────────────────────────────────────────────

/// Render the quad cursor menu (panels from
/// `ui::popup::quad_menu::quad_panels_for_target`) on its anchor and a
/// full-viewport click catcher: collapsed the single default-command tile,
/// expanded the panel card with its tab strip, the default icon always under
/// the pointer, so a follow-up click in place launches the command with the
/// same cursor discipline as the context menu. The catcher sits *below* the
/// card: an outside press closes the quad (docs/quad-menu.md §3.5).
pub(super) fn viewport_quad_overlay<'a>(
    quad: &QuadUi,
    panels: &[QuadPanel],
    quad_width: usize,
    bottom_inset: f32,
) -> Element<'a, Message> {
    use crate::ui::popup::quad_overlay;

    // Collapsed the quad is one tile; expanded the pinned panel card. An
    // empty primary panel (nothing applicable) has nothing to show.
    let quad_element = if quad.expanded {
        Some(quad_overlay::quad_expanded_card(quad, panels, quad_width))
    } else {
        panels.first().and_then(|panel| {
            panel
                .items
                .first()
                .map(|item| quad_overlay::quad_collapsed_tile(item, &panel.id))
        })
    };

    // The hover quad opens on its own beside the cursor: it catches no clicks
    // and sits up and right of the pointer, so the hovered object can still
    // be clicked, and it closes when the cursor leaves for elsewhere.
    if quad.mode == crate::ui::popup::quad_menu::QuadMode::Hover {
        let Some(content) = quad_element else {
            return iced::widget::Space::new().into();
        };
        let gap = quad_overlay::QUAD_HOVER_GAP;
        let offset = if quad.expanded {
            Vector::new(
                gap - quad_overlay::QUAD_PANEL_PAD,
                -(gap + quad_overlay::QUAD_TILE + quad_overlay::QUAD_PANEL_PAD),
            )
        } else {
            Vector::new(gap, -(gap + quad_overlay::QUAD_TILE))
        };
        return position_canvas_overlay_clamped(quad.anchor, bottom_inset, offset, content);
    }

    let catcher = mouse_area(
        container(iced::widget::Space::new().width(Fill).height(Fill))
            .width(Fill)
            .height(Fill),
    )
    .on_press(Message::Quad(QuadMsg::Close))
    .on_right_press(Message::Quad(QuadMsg::Close));

    let Some(content) = quad_element else {
        // No commands at all: the catcher alone lets the next click close it.
        return catcher.into();
    };

    // Keep the default icon's centre under the pointer: the grid pad plus
    // the half tile (collapsed just the half tile).
    let half_tile = quad_overlay::QUAD_TILE * 0.5;
    let offset = if quad.expanded {
        Vector::new(
            -(quad_overlay::QUAD_PANEL_PAD + half_tile),
            -(quad_overlay::QUAD_PANEL_PAD + half_tile),
        )
    } else {
        Vector::new(-half_tile, -half_tile)
    };
    stack![
        catcher,
        position_canvas_overlay_clamped(quad.anchor, bottom_inset, offset, content)
    ]
    .into()
}

/// One-shot snap override menu (Shift+RMB, #337): a cursor-anchored grid of
/// snap ICONS only — the names show as hover tooltips, with the letter that
/// picks each from the keyboard. Picking one applies that snap to just the
/// next point pick; MTP and FROM instead suspend the prompt to compute a point.
pub(super) fn snap_override_overlay(pos: iced::Point) -> Element<'static, Message> {
    const COLS: usize = 4;

    let cell_icon =
        |icon: &'static [u8], label: String, msg: Message| -> Element<'static, Message> {
            let icon = container(crate::ui::icons::themed::<Message>(icon, 16.0))
                .width(26)
                .height(26)
                .align_x(iced::Center)
                .align_y(iced::Center);
            let btn = button(icon)
                .on_press(msg)
                .style(|theme: &Theme, status| button::Style {
                    background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                        .then_some(Background::Color(theme.palette().primary.weak.color)),
                    border: Border::default(),
                    text_color: theme.palette().background.base.text,
                    ..Default::default()
                })
                .padding(2);
            iced::widget::tooltip(
                btn,
                container(text(label).size(11))
                    .style(|theme: &Theme| {
                        let palette = theme.palette();
                        container::Style {
                            background: Some(Background::Color(palette.background.strong.color)),
                            border: Border {
                                color: palette.background.neutral.color,
                                width: 1.0,
                                radius: 2.0.into(),
                            },
                            text_color: Some(palette.background.strong.text),
                            ..Default::default()
                        }
                    })
                    .padding([2, 6]),
                iced::widget::tooltip::Position::Bottom,
            )
            .into()
        };

    // Point modifiers follow the snaps, with the same icon-only cells.
    let mut cells: Vec<Element<'static, Message>> =
        Vec::with_capacity(crate::snap::ALL_SNAP_MODES.len() + 2);
    for &(snap_type, _glyph, label) in crate::snap::ALL_SNAP_MODES {
        // The tooltip teaches the letter that picks the cell from the keyboard.
        let label = match crate::snap::override_menu_key(snap_type) {
            Some(key) => format!("{} ({key})", t!(label)),
            None => t!(label).into_owned(),
        };
        cells.push(cell_icon(
            crate::ui::icons::osnap(snap_type),
            label,
            Message::Snap(SnapMsg::OverridePick(snap_type)),
        ));
    }
    cells.push(cell_icon(
        crate::ui::icons::mtp_icon(),
        t!("Mid Between 2 Points (M2P)").into_owned(),
        Message::Snap(SnapMsg::OverrideMtp),
    ));
    cells.push(cell_icon(
        crate::ui::icons::from_icon(),
        format!("{} (F)", t!("From")),
        Message::Snap(SnapMsg::OverrideFrom),
    ));
    cells.push(cell_icon(
        crate::ui::icons::ST_OTRACK,
        t!("Temporary track point (TT)").into_owned(),
        Message::Snap(SnapMsg::OverrideTemporaryTracking),
    ));
    cells.push(cell_icon(
        crate::ui::icons::tracking_icon(),
        t!("Tracking (TK)").into_owned(),
        Message::Snap(SnapMsg::OverrideTracking),
    ));
    let mut grid = column![].spacing(2);
    while !cells.is_empty() {
        let n = cells.len().min(COLS);
        let mut r = row![].spacing(2);
        for c in cells.drain(..n) {
            r = r.push(c);
        }
        grid = grid.push(r);
    }

    let panel = container(grid)
        .style(|theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.background.weak.color)),
                border: Border {
                    color: palette.background.neutral.color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        })
        .padding(4);

    // Full-screen click-catcher closes on an outside click.
    let catcher = mouse_area(
        container(iced::widget::Space::new().width(Fill).height(Fill))
            .width(Fill)
            .height(Fill),
    )
    .on_press(Message::Snap(SnapMsg::OverrideClose))
    .on_right_press(Message::Snap(SnapMsg::OverrideClose));

    stack![catcher, position_canvas_overlay(pos, panel.into())].into()
}

// ── Quick Select panel ─────────────────────────────────────────────────────

const QSELECT_ANY_TYPE: &str = "(Any type)";
const QSELECT_ANY_PROP: &str = "(Any property)";

/// Quick Select uses the application's shared movable modal frame. Its form
/// groups scope, filter, and result behavior while reusing the same compact
/// field and button styles as the other workspace dialogs.
/// Quick Select's content in its tool window.
pub(super) fn qselect_tool_content<'a>(
    state: &'a crate::app::QSelectState,
    transparent_for: Option<&'a str>,
    set_target: Option<crate::app::commands::SetTargetRow>,
    modal_resize: iced::Vector,
) -> Element<'a, Message> {
    let types = &state.available_types;
    let properties = &state.available_properties;
    let candidate_count = state.candidate_count;
    let measurement = qselect_content(
        state,
        transparent_for,
        set_target.clone(),
        types,
        properties,
        candidate_count,
        crate::ui::modal::ModalSizing::INTRINSIC,
    );
    let content = qselect_content(
        state,
        transparent_for,
        set_target,
        types,
        properties,
        candidate_count,
        crate::ui::modal::ModalSizing::FILL,
    );
    // Long imported values must not make the natural dialog span the viewport.
    crate::ui::modal::intrinsic(
        measurement,
        content,
        iced::Size::new(480.0, f32::INFINITY),
        modal_resize,
    )
}

/// Quick Select's window title: who it works for.
pub(super) fn qselect_tool_title(transparent_for: Option<&str>) -> String {
    match transparent_for {
        Some(command) => crate::tf!("Quick Select · for {}", command).to_string(),
        None => t!("Quick Select").into_owned(),
    }
}

/// Object type label for the selection filter; INSERT reads as a block reference.
fn qselect_type_label(name: &str) -> String {
    if name == "Insert" {
        t!("Block Reference").into_owned()
    } else {
        t!(name).into_owned()
    }
}

fn qselect_content<'a>(
    state: &'a crate::app::QSelectState,
    transparent_for: Option<&'a str>,
    set_target: Option<crate::app::commands::SetTargetRow>,
    types: &[(String, usize)],
    properties: &[crate::app::QSelectPropertyChoice],
    candidate_count: usize,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    use crate::app::{QSelectMode, QSelectOp, QSelectResult, QSelectScope, QSelectValueEditor};
    use crate::ui::style::form::{button_style, dialog_button, dialog_button_styled_opt};
    use iced::widget::{checkbox, rule};
    let fill = matches!(sizing.width, iced::Length::Fill);
    let field_width = if fill { Fill } else { iced::Length::Shrink };
    let flex_width = field_width;

    let muted = |s: std::borrow::Cow<'static, str>| {
        text(s)
            .size(11)
            .style(|theme: &Theme| iced::widget::text::Style {
                color: Some(crate::ui::style::readable::muted_text(theme)),
            })
    };
    let heading = |s: std::borrow::Cow<'static, str>| text(s).size(12);
    let label =
        |s: std::borrow::Cow<'static, str>| text(s).size(12).width(iced::Length::Fixed(96.0));
    // A row of buttons where one is chosen; the chosen one uses the theme's
    // accent, the rest stay neutral (#2611: no colours of its own).
    let segmented = |options: Vec<(Message, std::borrow::Cow<'static, str>, bool)>| {
        let buttons: Vec<Element<'a, Message>> = options
            .into_iter()
            .map(|(message, caption, chosen)| {
                button(
                    text(caption)
                        .size(12)
                        .align_x(iced::Center)
                        .width(field_width),
                )
                .on_press(message)
                .style(button_style(chosen))
                .padding([4, 10])
                .width(field_width)
                .into()
            })
            .collect();
        iced::widget::Row::with_children(buttons)
            .spacing(2)
            .width(sizing.width)
    };

    // ── Search in ──────────────────────────────────────────────────────
    let scopes = [QSelectScope::CurrentSpace, QSelectScope::CurrentSelection];
    let search_in = column![
        row![
            heading(t!("Search in")),
            Space::new().width(flex_width),
            muted(crate::tf!(
                "{} objects",
                crate::ui::live_result::fmt_count(candidate_count)
            )),
        ]
        .align_y(iced::Alignment::Center)
        .width(sizing.width),
        Space::new().height(5),
        segmented(
            scopes
                .iter()
                .map(|scope| {
                    (
                        Message::QSelect(QSelectMsg::SetScope(*scope)),
                        match scope {
                            QSelectScope::CurrentSelection => t!("Selection"),
                            _ => std::borrow::Cow::Owned(scope.to_string()),
                        },
                        state.scope == *scope,
                    )
                })
                // Window…: pick the objects to search in (#2611 mockup).
                .chain(std::iter::once((
                    Message::QSelect(QSelectMsg::Window),
                    t!("Window…"),
                    false,
                )))
                .collect()
        ),
        if state.scope == QSelectScope::CurrentSelection {
            crate::ui::live_result::selection_note(
                candidate_count,
                Message::QSelect(QSelectMsg::SetScope(QSelectScope::CurrentSpace)),
            )
        } else {
            Element::from(Space::new().height(0))
        },
    ];

    // ── Object type · Property · Value ─────────────────────────────────
    let mut type_options: Vec<String> = vec![QSELECT_ANY_TYPE.to_string()];
    type_options.extend(types.iter().map(|(name, _)| name.clone()));
    let counts: std::collections::HashMap<String, usize> = types.iter().cloned().collect();
    let type_sel = state
        .type_filter
        .clone()
        .unwrap_or_else(|| QSELECT_ANY_TYPE.to_string());
    let type_picker =
        crate::ui::dropdown_list::pick_list(Some(type_sel), type_options, move |name| match counts
            .get(name)
        {
            Some(count) => format!(
                "{}   {}",
                qselect_type_label(name),
                crate::ui::live_result::fmt_count(*count)
            ),
            None => t!(QSELECT_ANY_TYPE).into_owned(),
        })
        .on_select(|s: String| {
            if s == QSELECT_ANY_TYPE {
                Message::QSelect(QSelectMsg::SetType(None))
            } else {
                Message::QSelect(QSelectMsg::SetType(Some(s)))
            }
        })
        .text_size(12)
        .width(field_width);

    let any_property = crate::app::QSelectPropertyChoice {
        field: String::new(),
        label: t!(QSELECT_ANY_PROP).into_owned(),
        editor: QSelectValueEditor::Text,
    };
    let mut prop_options = vec![any_property.clone()];
    prop_options.extend(properties.iter().cloned());
    let prop_sel = state.property.clone().unwrap_or(any_property);
    let property_picker =
        crate::ui::dropdown_list::pick_list(Some(prop_sel), prop_options, |value| {
            value.to_string()
        })
        .on_select(|p: crate::app::QSelectPropertyChoice| {
            if p.field.is_empty() {
                Message::QSelect(QSelectMsg::SetProperty(None))
            } else {
                Message::QSelect(QSelectMsg::SetProperty(Some(p)))
            }
        })
        .text_size(12)
        .width(field_width);

    let number_property = state
        .property
        .as_ref()
        .is_some_and(|property| matches!(property.editor, QSelectValueEditor::Number));
    let mut op_options = vec![QSelectOp::Eq, QSelectOp::Neq];
    if number_property {
        op_options.extend([QSelectOp::Gt, QSelectOp::Ge, QSelectOp::Lt, QSelectOp::Le]);
    }
    op_options.push(QSelectOp::Any);
    let op_picker =
        crate::ui::dropdown_list::pick_list(Some(state.operator), op_options, |value| {
            value.to_string()
        })
        .on_select(|v0| Message::QSelect(QSelectMsg::SetOperator(v0)))
        .text_size(12)
        .width(iced::Length::Fixed(120.0));

    let value_enabled = state.property.is_some() && !matches!(state.operator, QSelectOp::Any);
    let value_editor: Element<'a, Message> = match state.property.as_ref() {
        Some(property) => match &property.editor {
            QSelectValueEditor::Choice(options) => {
                let selected = (!state.value.is_empty()).then(|| state.value.clone());
                let mut picker =
                    crate::ui::dropdown_list::pick_list(selected, options.clone(), |value| {
                        value.to_string()
                    })
                    .width(field_width);
                if property.field == "color" {
                    picker = picker.swatch(|value: &String| qselect_color_swatch(value));
                }
                if value_enabled {
                    picker.on_select(|v0| Message::QSelect(QSelectMsg::SetValue(v0))).into()
                } else {
                    picker.into()
                }
            }
            QSelectValueEditor::Text | QSelectValueEditor::Number => {
                // Room to type even in the dialog's natural size.
                let width = if fill {
                    Fill
                } else {
                    iced::Length::Fixed(150.0)
                };
                let mut input = text_input("", &state.value).size(12).width(width);
                if value_enabled {
                    input = input.on_input(|v0| Message::QSelect(QSelectMsg::InputValue(v0)));
                }
                input.into()
            }
        },
        None => text_input("", "")
            .size(12)
            .width(if fill {
                Fill
            } else {
                iced::Length::Fixed(150.0)
            })
            .into(),
    };
    // The most frequent values in the scope, one click each.
    let mut shortcuts = row![].spacing(4);
    if value_enabled {
        for (value, count) in state.value_counts.iter().take(3) {
            shortcuts = shortcuts.push(
                button(text(format!("{value}  ({count})")).size(11))
                    .on_press(Message::QSelect(QSelectMsg::SetValue(value.clone())))
                    .style(button_style(state.value == *value))
                    .padding([2, 8]),
            );
        }
    }

    // Conditions from a picked object (#2611 mockup: the pipette).
    let pipette = iced::widget::tooltip(
        button(crate::ui::icons::themed(crate::ui::icons::EYEDROPPER, 13.0))
            .on_press_maybe(
                (state.editing_condition.is_none() && state.sample.is_none())
                    .then_some(Message::QSelect(QSelectMsg::PickObject)),
            )
            .style(button::secondary)
            .padding([5, 7]),
        container(text(t!("Select object")).size(11)).padding([3, 7]),
        iced::widget::tooltip::Position::Bottom,
    );
    let draft_ready = state.type_filter.is_some() || state.property.is_some();
    let add_draft = button(
        text(if state.editing_condition.is_some() {
            t!("Update")
        } else {
            t!("Add")
        })
        .size(12),
    )
    .on_press_maybe(
        (draft_ready
            && state.sample.is_none()
            && crate::app::QSelectCondition::validation_error_for(
                state.type_filter.as_deref(),
                state.property.as_ref(),
                state.operator,
                &state.value,
            )
            .is_none())
        .then_some(Message::QSelect(QSelectMsg::AddCondition)),
    )
    .style(button::secondary)
    .padding([5, 10]);
    // A value typed that is not one (a word where a number goes): said under
    // the field, not at the bottom.
    let inline_error = (!state.value.is_empty())
        .then(|| {
            crate::app::QSelectCondition::validation_error_for(
                state.type_filter.as_deref(),
                state.property.as_ref(),
                state.operator,
                &state.value,
            )
        })
        .flatten();
    let fields = column![
        row![label(t!("Object type")), type_picker, pipette]
            .align_y(iced::Alignment::Center)
            .spacing(8)
            .width(sizing.width),
        Space::new().height(6),
        row![label(t!("Property")), property_picker]
            .align_y(iced::Alignment::Center)
            .spacing(8)
            .width(sizing.width),
        Space::new().height(6),
        row![
            label(t!("Value")),
            op_picker,
            value_editor,
            crate::ui::live_result::pattern_help(),
            add_draft
        ]
        .align_y(iced::Alignment::Center)
        .spacing(6)
        .width(sizing.width),
        // What is wrong with the value, right under it (mockup, States).
        match (&inline_error, value_enabled) {
            (Some(problem), true) => Element::from(row![
                Space::new().width(iced::Length::Fixed(104.0)),
                text(problem.clone()).size(11).style(|theme: &Theme| {
                    iced::widget::text::Style {
                        color: Some(theme.palette().danger.base.color),
                    }
                })
            ]),
            _ => Element::from(Space::new().height(0)),
        },
        Space::new().height(4),
        row![Space::new().width(iced::Length::Fixed(104.0)), shortcuts],
    ];

    // ── Conditions, or the picked object's properties to tick ─────────
    let conditions_block: Element<'a, Message> = if let Some(sample) = &state.sample {
        let mut rows = column![].spacing(4);
        for (index, (condition, ticked)) in sample.rows.iter().enumerate() {
            rows = rows.push(
                checkbox(*ticked)
                    .label(qselect_condition_summary(condition))
                    .text_size(12)
                    .size(14)
                    .on_toggle(move |_| Message::QSelect(QSelectMsg::SampleToggle(index))),
            );
        }
        column![
            heading(crate::tf!(
                "Properties of the picked {}",
                qselect_type_label(&sample.type_name)
            )),
            Space::new().height(5),
            iced::widget::scrollable(rows)
                .height(150)
                .width(sizing.width),
            Space::new().height(6),
            row![
                dialog_button(
                    t!("Add ticked conditions"),
                    crate::ui::style::form::on_enter_first(Message::QSelect(QSelectMsg::SampleAdd)),
                    true
                ),
                dialog_button(
                    t!("Cancel"),
                    crate::ui::style::form::on_escape_first(Message::QSelect(
                        QSelectMsg::SampleCancel
                    )),
                    false
                ),
            ]
            .spacing(6),
        ]
        .into()
    } else {
        let mut rows = column![].spacing(2);
        if state.conditions.is_empty() {
            rows = rows.push(muted(t!("No conditions added.")));
        }
        // One block per object type, its count from the live result (#2611
        // mockup: "Line · Layer = FAL* · 312").
        let mut types_in_order: Vec<Option<String>> = Vec::new();
        for condition in &state.conditions {
            if !types_in_order.contains(&condition.type_filter) {
                types_in_order.push(condition.type_filter.clone());
            }
        }
        for type_filter in types_in_order {
            let count = type_filter.as_ref().and_then(|t| {
                state
                    .live_by_type
                    .iter()
                    .find(|(name, _)| name == t)
                    .map(|(_, n)| *n)
            });
            rows = rows.push(
                row![
                    text(
                        type_filter
                            .as_deref()
                            .map(qselect_type_label)
                            .unwrap_or_else(|| t!(QSELECT_ANY_TYPE).into_owned())
                    )
                    .size(12)
                    .width(flex_width),
                    muted(std::borrow::Cow::Owned(
                        count
                            .map(crate::ui::live_result::fmt_count)
                            .unwrap_or_default()
                    )),
                ]
                .align_y(iced::Alignment::Center),
            );
            for (index, condition) in state
                .conditions
                .iter()
                .enumerate()
                .filter(|(_, c)| c.type_filter == type_filter)
            {
                if condition.property.is_none() {
                    continue;
                }
                let editing = state.editing_condition == Some(index);
                let mut summary = qselect_condition_summary(condition);
                if let Some((_, rest)) = summary.split_once(" · ") {
                    summary = rest.to_string();
                }
                rows = rows.push(
                    row![
                        Space::new().width(14),
                        text(summary)
                            .size(12)
                            .width(flex_width)
                            .style(move |theme: &Theme| iced::widget::text::Style {
                                color: editing.then_some(theme.palette().primary.base.color),
                            }),
                        button(text(t!("Edit")).size(11))
                            .on_press(Message::QSelect(QSelectMsg::EditCondition(index)))
                            .style(button::text)
                            .padding([2, 6]),
                        button(crate::ui::icons::themed(crate::ui::icons::TRASH, 12.0))
                            .on_press(Message::QSelect(QSelectMsg::RemoveCondition(index)))
                            .style(button::text)
                            .padding([2, 6]),
                    ]
                    .spacing(4)
                    .align_y(iced::Alignment::Center),
                );
            }
        }
        let mut heading_row =
            row![heading(t!("Conditions (all of an object's type must match)")).width(flex_width)]
                .align_y(iced::Alignment::Center);
        if state.editing_condition.is_some() {
            heading_row = heading_row.push(
                button(text(t!("Cancel edit")).size(11))
                    .on_press(Message::QSelect(QSelectMsg::CancelEdit))
                    .style(button::text)
                    .padding([2, 6]),
            );
        }
        if !state.conditions.is_empty() {
            heading_row = heading_row.push(
                button(text(t!("Clear")).size(11))
                    .on_press(Message::QSelect(QSelectMsg::ClearConditions))
                    .style(button::text)
                    .padding([2, 6]),
            );
        }
        column![
            heading_row,
            Space::new().height(5),
            iced::widget::scrollable(rows)
                .height(if fill { Fill } else { iced::Length::Shrink })
                .width(sizing.width),
        ]
        .into()
    };

    // ── Live result ────────────────────────────────────────────────────
    // The count large; with samples of several types, how many of each.
    let of_scope = match state.scope {
        QSelectScope::CurrentSelection => crate::tf!(
            "of {} in the selection",
            crate::ui::live_result::fmt_count(candidate_count)
        ),
        _ => crate::tf!(
            "of {} in current space",
            crate::ui::live_result::fmt_count(candidate_count)
        ),
    };
    let first = if state.live_by_type.len() > 1 {
        state
            .live_by_type
            .iter()
            .map(|(name, n)| {
                format!(
                    "{} {}",
                    crate::ui::live_result::fmt_count(*n),
                    qselect_type_label(name)
                )
            })
            .collect::<Vec<_>>()
            .join(" · ")
    } else if state.live_count == 0 {
        t!("No match").into_owned()
    } else {
        t!("objects match").into_owned()
    };
    let live = container(
        row![
            container(crate::ui::live_result::big_count_two_lines(
                state.live_count,
                first,
                of_scope,
            ))
            .width(flex_width),
            crate::ui::live_result::show_toggle(
                state.show,
                t!("Show").into_owned(),
                Message::QSelect(QSelectMsg::SetShow(!state.show)),
            ),
        ]
        .align_y(iced::Alignment::Center)
        .spacing(8)
        .width(sizing.width),
    )
    .padding([8, 10])
    .width(sizing.width)
    .style(|theme: &Theme| {
        let palette = theme.palette();
        container::Style {
            background: Some(Background::Color(palette.background.base.color)),
            border: Border {
                color: palette.background.neutral.color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    });

    // ── Result ─────────────────────────────────────────────────────────
    let results = [
        (QSelectResult::New, t!("New selection")),
        (QSelectResult::Add, t!("Add")),
        (QSelectResult::Remove, t!("Remove")),
    ];
    let result = column![
        heading(t!("Result")),
        Space::new().height(5),
        segmented(
            results
                .into_iter()
                .map(|(value, caption)| {
                    (
                        Message::QSelect(QSelectMsg::SetResult(value)),
                        caption,
                        state.result == value,
                    )
                })
                .collect()
        ),
        Space::new().height(6),
        checkbox(matches!(state.mode, QSelectMode::Exclude))
            .label(t!("Select the objects that do not match"))
            .text_size(12)
            .size(14)
            .on_toggle(|on| {
                Message::QSelect(QSelectMsg::SetMode(if on {
                    QSelectMode::Exclude
                } else {
                    QSelectMode::Include
                }))
            }),
    ];
    // ── What of the matches: them whole, or their parts of one kind ────
    use crate::app::QSelectParts;
    let result = if transparent_for.is_none() && state.target == crate::app::QSelectTarget::Selection {
        result
            .push(Space::new().height(10))
            .push(heading(t!("Select")))
            .push(Space::new().height(5))
            .push(segmented(
                [
                    (QSelectParts::Objects, t!("Objects")),
                    (QSelectParts::Vertices, t!("Vertices")),
                    (QSelectParts::Edges, t!("Edges")),
                    (QSelectParts::Faces, t!("Faces")),
                ]
                .into_iter()
                .map(|(value, caption)| {
                    (Message::QSelect(QSelectMsg::SetParts(value)), caption, state.parts == value)
                })
                .collect(),
            ))
    } else {
        result
    };
    // ── Target: the selection or a saved set ───────────────────────────
    let result = match &set_target {
        None => result,
        Some(row_info) => {
            use crate::app::QSelectTarget;
            let mut result = result
                .push(Space::new().height(10))
                .push(heading(t!("Target")));
            result = result.push(Space::new().height(5)).push(segmented(vec![
                (
                    Message::QSelect(QSelectMsg::SetTarget(QSelectTarget::Selection)),
                    t!("Selection"),
                    state.target == QSelectTarget::Selection,
                ),
                (
                    Message::QSelect(QSelectMsg::SetTarget(QSelectTarget::Set)),
                    t!("Selection set"),
                    state.target == QSelectTarget::Set,
                ),
            ]));
            if state.target == QSelectTarget::Set {
                result = result.push(Space::new().height(5)).push(
                    text_input(t!("Name of the set").as_ref(), &state.set_name)
                        .on_input(|name| Message::QSelect(QSelectMsg::SetSetName(name)))
                        .size(12)
                        .width(field_width),
                );
                if !row_info.suggestions.is_empty() {
                    let mut names = row![].spacing(4);
                    for name in &row_info.suggestions {
                        names = names.push(
                            button(text(name.clone()).size(11))
                                .on_press(Message::QSelect(QSelectMsg::SetSetName(name.clone())))
                                .style(button_style(false))
                                .padding([2, 8]),
                        );
                    }
                    result = result.push(Space::new().height(4)).push(names);
                }
            }
            result
        }
    };

    // ── Footer ─────────────────────────────────────────────────────────
    // A half-made draft beside finished conditions is no error: Add stays
    // off until it is complete (#2611 mockup, States).
    let error = state.error.clone().or(if candidate_count == 0 {
        Some(t!("No objects are available in this scope.").into_owned())
    } else {
        // A value's problem shows under the value; a missing value is said
        // by the Select button.
        None
    });
    // Numbers compare as numbers: say so where it matters (mockup Sample).
    let numeric = state.conditions.iter().any(|c| {
        c.property
            .as_ref()
            .is_some_and(|p| matches!(p.editor, QSelectValueEditor::Number))
    });
    let can_select = state.sample.is_none()
        && state.editing_condition.is_none()
        && state.live_count > 0
        && !(state.conditions.is_empty()
            && state.property.is_some()
            && state.value.is_empty()
            && !matches!(state.operator, QSelectOp::Any));
    // A property chosen and no value yet, nothing else to go on (mockup).
    let waiting_for_value = state.conditions.is_empty()
        && state.property.is_some()
        && state.value.is_empty()
        && !matches!(state.operator, QSelectOp::Any);
    // With the Set target the button names the set, or says why it cannot.
    let to_set = set_target
        .as_ref()
        .filter(|_| state.target == crate::app::QSelectTarget::Set);
    let set_blocked = to_set.is_some_and(|row_info| row_info.problem.is_some());
    let select = dialog_button_styled_opt(
        match (transparent_for, to_set) {
            _ if waiting_for_value => t!("Choose a value first"),
            (_, Some(row_info)) => {
                std::borrow::Cow::Owned(row_info.problem.clone().unwrap_or_else(|| {
                    crate::app::commands::set_target_caption(
                        state.result,
                        state.live_count,
                        &state.set_name,
                    )
                }))
            }
            (Some(command), None) => crate::tf!("Use {} in {}", state.live_count, command),
            (None, None) => crate::tf!("Select {}", state.live_count),
        },
        crate::ui::style::form::on_enter_maybe(
            (can_select && !set_blocked).then_some(Message::QSelect(QSelectMsg::Apply)),
        ),
        button::primary,
    );
    // The same conditions in FILTER, with groups and NOT (#2611).
    let advanced = button(
        row![
            crate::ui::icons::themed(crate::ui::icons::ST_FILTER, 13.0),
            text(t!("Advanced…")).size(12),
        ]
        .spacing(5)
        .align_y(iced::Alignment::Center),
    )
    .on_press_maybe(state.sample.is_none().then_some(Message::QSelect(QSelectMsg::Advanced)))
    .style(button::secondary)
    .padding([6, 12]);
    let footer = row![
        advanced,
        Space::new().width(flex_width),
        dialog_button(t!("Cancel"), Message::QSelect(QSelectMsg::Close), false),
        Space::new().width(8),
        select,
    ]
    .align_y(iced::Alignment::Center);

    let divider = || container(rule::horizontal(1)).width(flex_width);
    let panel_body = column![
        search_in,
        Space::new().height(10),
        divider(),
        Space::new().height(10),
        fields,
        Space::new().height(10),
        conditions_block,
        Space::new().height(10),
        live,
        if numeric {
            Element::from(
                muted(t!("Numbers compare as numbers: 3 also finds 3.0000.")).width(sizing.width),
            )
        } else {
            Element::from(Space::new().height(0))
        },
        Space::new().height(10),
        result,
        Space::new().height(8),
        match error {
            Some(message) =>
                text(message)
                    .size(11)
                    .style(|theme: &Theme| iced::widget::text::Style {
                        color: Some(theme.palette().danger.base.color),
                    }),
            None => text("").size(11),
        },
        Space::new().height(8),
        footer,
    ]
    .spacing(0)
    .width(sizing.width)
    .height(sizing.height);

    container(panel_body)
        .padding(16)
        .width(sizing.width)
        .height(sizing.height)
        .style(|theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.background.weak.color)),
                border: Border {
                    color: palette.background.neutral.color,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            }
        })
        .into()
}

fn qselect_color_swatch(value: &str) -> Option<Color> {
    use document::types::Color as AcadColor;

    let color = crate::entities::common::parse_color(value);
    let rgb = match color {
        Some(AcadColor::Index(index)) => document::types::aci_to_rgb(index),
        Some(AcadColor::Rgb { r, g, b }) => Some((r, g, b)),
        _ => {
            let mut parts = value.split(',').map(str::trim);
            match (parts.next(), parts.next(), parts.next(), parts.next()) {
                (Some(r), Some(g), Some(b), None) => {
                    Some((r.parse().ok()?, g.parse().ok()?, b.parse().ok()?))
                }
                _ => None,
            }
        }
    }?;
    Some(Color::from_rgb8(rgb.0, rgb.1, rgb.2))
}

/// One condition as a line: "Line · Layer = FAL*".
fn qselect_condition_summary(condition: &crate::app::QSelectCondition) -> String {
    let type_label = condition
        .type_filter
        .as_deref()
        .map(qselect_type_label)
        .unwrap_or_else(|| t!(QSELECT_ANY_TYPE).into_owned());
    match &condition.property {
        None => type_label,
        Some(_) if condition.operator == crate::app::QSelectOp::Any => type_label,
        Some(property) => {
            let op = match condition.operator {
                crate::app::QSelectOp::Eq => "=",
                crate::app::QSelectOp::Neq => "!=",
                crate::app::QSelectOp::Gt => ">",
                crate::app::QSelectOp::Ge => ">=",
                crate::app::QSelectOp::Lt => "<",
                crate::app::QSelectOp::Le => "<=",
                crate::app::QSelectOp::Any => "",
            };
            format!("{type_label} · {property} {op} {}", condition.value)
        }
    }
}

#[cfg(test)]
mod measurement_tests {
    use crate::ui::messages::ViewportMsg;
    use super::*;
    #[test]
    fn measurement_overlay_passes_all_clicks_on_text() {
        for make_overlay in [
            measurement_overlay as fn(iced::Point, f32, String) -> Element<'static, Message>,
            grip_tip_overlay,
        ] {
            let underlay = mouse_area(Space::new().width(Fill).height(Fill))
                .on_press(Message::Viewport(ViewportMsg::LeftPress))
                .on_right_press(Message::Viewport(ViewportMsg::RightPress))
                .on_middle_press(Message::Viewport(ViewportMsg::MiddlePress));
            let mut ui = iced_test::simulator(stack![
                underlay,
                make_overlay(
                    iced::Point::new(400.0, 300.0),
                    60.0,
                    "measurement-result".into()
                )
            ]);
            let center = ui
                .find("measurement-result")
                .unwrap()
                .visible_bounds()
                .unwrap()
                .center();
            ui.point_at(center);
            for button in [
                iced::mouse::Button::Left,
                iced::mouse::Button::Right,
                iced::mouse::Button::Middle,
            ] {
                ui.simulate([Event::Mouse(iced::mouse::Event::ButtonPressed(button))]);
                ui.simulate([Event::Mouse(iced::mouse::Event::ButtonReleased(button))]);
            }
            let messages: Vec<_> = ui.into_messages().collect();
            assert!(messages
                .iter()
                .any(|m| matches!(m, Message::Viewport(ViewportMsg::LeftPress))));
            assert!(messages
                .iter()
                .any(|m| matches!(m, Message::Viewport(ViewportMsg::RightPress))));
            assert!(messages
                .iter()
                .any(|m| matches!(m, Message::Viewport(ViewportMsg::MiddlePress))));
        }
    }
    #[test]
    fn measurement_overlay_stays_inside_canvas_above_command_line() {
        for make_overlay in [
            measurement_overlay as fn(iced::Point, f32, String) -> Element<'static, Message>,
            grip_tip_overlay,
        ] {
            for anchor in [iced::Point::new(5.0, 5.0), iced::Point::new(790.0, 595.0)] {
                let mut ui = iced_test::simulator::Simulator::with_size(
                    Default::default(),
                    iced::Size::new(800.0, 600.0),
                    make_overlay(anchor, 90.0, "measurement-result".into()),
                );
                let bounds = ui
                    .find("measurement-result")
                    .unwrap()
                    .visible_bounds()
                    .unwrap();
                assert!(bounds.x >= 4.0 && bounds.y >= 4.0);
                assert!(bounds.x + bounds.width <= 796.0 && bounds.y + bounds.height <= 506.0);
            }
        }
    }

    fn label(text: &str, a: (f32, f32), b: (f32, f32)) -> ScreenLabel {
        ScreenLabel {
            text: text.into(),
            line: [a.into(), b.into()],
            away_from: None,
        }
    }

    #[test]
    fn measurement_labels_pass_all_clicks_on_text() {
        let area = Rectangle::new(iced::Point::ORIGIN, Size::new(800.0, 600.0));
        let underlay = mouse_area(Space::new().width(Fill).height(Fill))
            .on_press(Message::Viewport(ViewportMsg::LeftPress))
            .on_right_press(Message::Viewport(ViewportMsg::RightPress));
        let labels = vec![label("12.5000", (100.0, 300.0), (500.0, 300.0))];
        let mut ui = iced_test::simulator(stack![
            underlay,
            measurement_labels_overlay(labels, vec![], area)
        ]);
        let center = ui
            .find("12.5000")
            .expect("the label is drawn")
            .visible_bounds()
            .unwrap()
            .center();
        ui.point_at(center);
        for button in [iced::mouse::Button::Left, iced::mouse::Button::Right] {
            ui.simulate([Event::Mouse(iced::mouse::Event::ButtonPressed(button))]);
            ui.simulate([Event::Mouse(iced::mouse::Event::ButtonReleased(button))]);
        }
        let messages: Vec<_> = ui.into_messages().collect();
        assert!(messages
            .iter()
            .any(|m| matches!(m, Message::Viewport(ViewportMsg::LeftPress))));
        assert!(messages
            .iter()
            .any(|m| matches!(m, Message::Viewport(ViewportMsg::RightPress))));
    }

    #[test]
    fn measurement_labels_sit_beside_their_lines_inside_the_area() {
        // The right half of a split view, above the command line.
        let area = Rectangle::new(iced::Point::new(400.0, 0.0), Size::new(400.0, 510.0));
        let labels = vec![
            label("middle", (450.0, 300.0), (750.0, 300.0)),
            label("top", (450.0, 1.0), (750.0, 1.0)),
            label("bottom", (450.0, 509.0), (750.0, 509.0)),
            label("left", (401.0, 100.0), (401.0, 200.0)),
            label("right", (799.0, 100.0), (799.0, 200.0)),
            // No free place: its line is outside the area.
            label("hidden", (100.0, 300.0), (200.0, 300.0)),
        ];
        let mut ui = iced_test::simulator::Simulator::with_size(
            Default::default(),
            Size::new(800.0, 600.0),
            measurement_labels_overlay(labels, vec![], area),
        );
        for text in ["middle", "top", "bottom", "left", "right"] {
            let bounds = ui.find(text).expect(text).visible_bounds().expect(text);
            assert!(bounds.is_within(&area), "{text}: {bounds:?}");
        }
        let middle = ui.find("middle").unwrap().visible_bounds().unwrap();
        assert!((middle.center().x - 600.0).abs() < 1.0, "{middle:?}");
        assert!(
            middle.y + middle.height < 300.0 && middle.y > 260.0,
            "{middle:?}"
        );
        assert!(ui.find("hidden").is_err());
    }

    #[test]
    fn a_measured_angle_shows_its_value_or_a_square() {
        let area = Rectangle::new(iced::Point::ORIGIN, Size::new(800.0, 600.0));
        let angle = |text: Option<&str>, x: f32, end: (f32, f32)| ScreenAngle {
            text: text.map(Into::into),
            corner: (x, 300.0).into(),
            ends: [(x + 200.0, 300.0).into(), end.into()],
        };
        let angles = vec![
            angle(None, 100.0, (100.0, 100.0)),
            angle(Some("45°"), 400.0, (600.0, 100.0)),
        ];
        let labels = vec![label("8.0000", (100.0, 500.0), (300.0, 500.0))];
        let mut ui = iced_test::simulator::Simulator::with_size(
            Default::default(),
            Size::new(800.0, 600.0),
            measurement_labels_overlay(labels, angles, area),
        );
        let at = |ui: &mut iced_test::Simulator<'_, Message>, text: &str| {
            ui.find(text).expect(text).visible_bounds().expect(text)
        };
        let value = at(&mut ui, "45°");
        assert!(value.x > 400.0 && value.x < 520.0, "{value:?}");
        assert!(value.y + value.height < 300.0, "{value:?}");
        assert!((at(&mut ui, "8.0000").center().x - 200.0).abs() < 1.0);
    }

    /// The value list is a panel with its own width, not a readout that
    /// stretches to fit: it lands wholly inside the canvas, on the side of the
    /// grip that has room for it.
    #[test]
    fn the_value_list_panel_sits_beside_the_grip_and_away_from_the_edges() {
        for (anchor, expected_x) in [
            (iced::Point::new(60.0, 300.0), 60.0 + 12.0),
            (iced::Point::new(780.0, 300.0), 780.0 - 12.0 - 240.0),
        ] {
            let mut ui = iced_test::simulator::Simulator::with_size(
                Default::default(),
                iced::Size::new(800.0, 600.0),
                position_canvas_overlay_near_cursor(
                    anchor,
                    90.0,
                    container(Space::new().width(240).height(120))
                        .id(iced::widget::Id::new("value-list"))
                        .into(),
                ),
            );
            let bounds = ui
                .find(iced::widget::Id::new("value-list"))
                .expect("the value list is drawn")
                .visible_bounds()
                .expect("the value list is visible");
            assert_eq!(
                bounds.x, expected_x,
                "the list takes the side of the grip with room for it ({anchor:?})"
            );
            assert_eq!(
                bounds.width, 240.0,
                "the list keeps its own width rather than stretching"
            );
            assert!(
                bounds.y >= 4.0 && bounds.y + bounds.height <= 506.0,
                "the list stays between the top edge and the command line: {bounds:?}"
            );
        }
    }
}

#[cfg(test)]
mod cell_editor_wheel_tests {
    use crate::ui::messages::ViewportMsg;
    use super::*;
    #[test]
    fn wheel_over_the_typed_in_cell_still_zooms_the_drawing() {
        wheel_zooms_over_editor(false);
    }

    #[test]
    fn wheel_over_the_inplace_text_editor_still_zooms_the_drawing() {
        wheel_zooms_over_editor(true);
    }

    fn wheel_zooms_over_editor(inplace: bool) {
        let p = |x, y| iced::Point::new(x, y);
        let cell = crate::app::table_cell_edit::CellCanvas {
            origin: p(100.0, 100.0),
            x: iced::Vector::new(1.0, 0.0),
            y: iced::Vector::new(0.0, 1.0),
            corners: [
                p(100.0, 100.0),
                p(300.0, 100.0),
                p(300.0, 160.0),
                p(100.0, 160.0),
            ],
            height: 60.0,
            fill: None,
        };
        let editor = MTextPreview {
            segments: Vec::new(),
            fills: Vec::new(),
            boxes: Vec::new(),
            sel: None,
            caret: 0,
            caret_on: true,
            minx: 0.0,
            miny: 0.0,
            scale: 1.0,
            content_h: 600.0,
            ruler: None,
            tabs: Vec::new(),
            rotation: (1.0, 0.0),
            cell: Some(cell),
            inplace,
            translucent: false,
            marks: Vec::new(),
            fields: Vec::new(),
            highlight: None,
            background: false,
        };
        let drawing =
            mouse_area(Space::new().width(Fill).height(Fill)).on_scroll(|v0| Message::Viewport(ViewportMsg::Scroll(v0)));
        let mut ui = iced_test::simulator::Simulator::with_size(
            Default::default(),
            iced::Size::new(800.0, 600.0),
            stack![
                drawing,
                iced::widget::canvas(editor).width(Fill).height(Fill)
            ],
        );
        ui.point_at(p(200.0, 130.0));
        ui.simulate([Event::Mouse(iced::mouse::Event::WheelScrolled {
            delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
        })]);
        assert!(ui
            .into_messages()
            .any(|m| matches!(m, Message::Viewport(ViewportMsg::Scroll(_)))));
    }
}

#[cfg(test)]
mod quad_view_tests {
    use crate::ui::messages::ViewportMsg;
    use super::*;
    use crate::ui::popup::quad_menu::{QuadIcon, QuadItem, QuadMode};

    fn quad_item(label: &str, command: &str) -> QuadItem {
        QuadItem {
            label: label.to_string(),
            command: command.to_string(),
            // Distinct two-letter glyph per item so the sim can find each
            // tile by its own text: the label itself only renders inside
            // the bottom tooltip.
            icon: QuadIcon::Glyph(label.chars().take(2).collect::<String>().to_uppercase()),
        }
    }

    fn quad_panels() -> Vec<QuadPanel> {
        vec![QuadPanel {
            id: "quad.primary".to_string(),
            label: String::new(),
            items: vec![quad_item("Move", "MOVE"), quad_item("Copy", "COPY")],
            applies_to: Vec::new(),
        }]
    }

    fn collapsed_quad() -> Element<'static, Message> {
        let quad = QuadUi::open(iced::Point::new(300.0, 225.0), QuadMode::Selection);
        viewport_quad_overlay(&quad, &quad_panels(), 6, 60.0)
    }

    fn expanded_quad() -> Element<'static, Message> {
        let mut quad = QuadUi::open(iced::Point::new(300.0, 225.0), QuadMode::Selection);
        quad.expanded = true;
        viewport_quad_overlay(&quad, &quad_panels(), 6, 60.0)
    }

    /// Press (down + up) at canvas point `at` over the given quad overlay on
    /// a viewport with a passive click surface underneath.
    fn press_at(overlay: Element<'static, Message>, at: iced::Point) -> Vec<Message> {
        let underlay =
            mouse_area(Space::new().width(Fill).height(Fill)).on_press(Message::Viewport(ViewportMsg::LeftPress));
        let mut ui = iced_test::simulator::Simulator::with_size(
            Default::default(),
            iced::Size::new(600.0, 450.0),
            stack![underlay, overlay],
        );
        ui.point_at(at);
        ui.simulate([Event::Mouse(iced::mouse::Event::ButtonPressed(
            iced::mouse::Button::Left,
        ))]);
        ui.simulate([Event::Mouse(iced::mouse::Event::ButtonReleased(
            iced::mouse::Button::Left,
        ))]);
        ui.into_messages().collect()
    }

    /// The glyph text of a quad tile, with its visible bounds, for
    /// geometry asserts.
    fn find_tile(
        ui: &mut iced_test::simulator::Simulator<'static, Message>,
        glyph: &str,
    ) -> iced::Rectangle {
        ui.find(glyph)
            .expect("tile glyph is in the tree")
            .visible_bounds()
            .expect("tile glyph is visible")
    }

    #[test]
    fn collapsed_quad_default_tile_picks_in_place_and_expands_on_hover() {
        // The collapsed tile is centred on the anchor: its glyph text sits
        // there, and clicking through (the sim's own click; the tile's
        // bottom tooltip never intercepts) launches the default command in
        // place, expanding the card. Nothing leaks into the viewport.
        let mut ui = iced_test::simulator::Simulator::with_size(
            Default::default(),
            iced::Size::new(600.0, 450.0),
            collapsed_quad(),
        );
        let bounds = find_tile(&mut ui, "MO");
        assert_eq!(
            (
                bounds.x + bounds.width / 2.0,
                bounds.y + bounds.height / 2.0
            ),
            (300.0, 225.0),
            "the collapsed tile's glyph is centred on the anchor"
        );
        // A real cursor move at the resting anchor enters the tile first
        // (the sim's cursor starts unavailable; point_at arms it), then the
        // click picks the default command in place.
        ui.point_at(iced::Point::new(300.0, 225.0));
        ui.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
            position: iced::Point::new(300.0, 225.0),
        })]);
        ui.click("MO").expect("MO button should be clickable");
        let messages: Vec<_> = ui.into_messages().collect();
        assert!(messages
            .iter()
            .any(|m| matches!(m, Message::Quad(QuadMsg::Expand(true)))));
        assert!(messages.iter().any(|m| matches!(
            m,
            Message::Quad(QuadMsg::Pick { panel_id, item_index: 0 }) if panel_id == "quad.primary"
        )));
        assert!(!messages
            .iter()
            .any(|m| matches!(m, Message::Viewport(ViewportMsg::LeftPress))));
    }

    #[test]
    fn expanded_quad_grid_tiles_pick_with_panel_id_and_index() {
        // Grid order left-to-right: the second tile sits a tile plus the
        // gap to the right of the anchor-centred first tile. The sim clicks
        // the second tile's own glyph text.
        let mut ui = iced_test::simulator::Simulator::with_size(
            Default::default(),
            iced::Size::new(600.0, 450.0),
            expanded_quad(),
        );
        let second = find_tile(&mut ui, "CO");
        assert_eq!(
            second.x + second.width / 2.0,
            300.0
                + crate::ui::popup::quad_overlay::QUAD_TILE
                + crate::ui::popup::quad_overlay::QUAD_TILE_GAP,
            "the second tile's glyph centres a tile plus a gap right of the anchor"
        );
        ui.click("CO").expect("CO button should be clickable");
        let messages: Vec<_> = ui.into_messages().collect();
        assert!(messages.iter().any(|m| matches!(
            m,
            Message::Quad(QuadMsg::Pick { panel_id, item_index: 1 }) if panel_id == "quad.primary"
        )));
    }

    #[test]
    fn hover_quad_sits_beside_the_cursor_and_catches_no_click() {
        // The hover quad opens unasked: its tile goes up and right of the
        // cursor, so a click on the hovered object reaches the drawing.
        use crate::ui::popup::quad_overlay::{QUAD_HOVER_GAP, QUAD_TILE};
        let hover = || {
            let quad = QuadUi::open(iced::Point::new(300.0, 225.0), QuadMode::Hover);
            viewport_quad_overlay(&quad, &quad_panels(), 6, 60.0)
        };
        let at_cursor = press_at(hover(), iced::Point::new(300.0, 225.0));
        assert!(
            !at_cursor.iter().any(|m| matches!(m, Message::Quad(_))),
            "{at_cursor:?}"
        );
        let middle = QUAD_HOVER_GAP + QUAD_TILE * 0.5;
        let on_tile = press_at(hover(), iced::Point::new(300.0 + middle, 225.0 - middle));
        assert!(
            on_tile
                .iter()
                .any(|m| matches!(m, Message::Quad(QuadMsg::Pick { .. }))),
            "{on_tile:?}"
        );
    }

    #[test]
    fn quad_outside_press_closes() {
        let messages = press_at(collapsed_quad(), iced::Point::new(40.0, 40.0));
        assert!(messages
            .iter()
            .any(|m| matches!(m, Message::Quad(QuadMsg::Close))));
        assert!(!messages
            .iter()
            .any(|m| matches!(m, Message::Quad(QuadMsg::Pick { .. }))));
    }

    #[test]
    fn expanded_quad_card_hugs_the_grid() {
        // The overlay is a full-viewport layer (click catcher + card); the
        // card itself must be sized to its content — the grid's columns
        // (tile + gap) plus the two panel pads — not stretch its panel
        // background across the whole screen.
        let items = quad_panels().first().expect("primary panel").items.len();
        let mut ui = iced_test::simulator::Simulator::with_size(
            Default::default(),
            iced::Size::new(600.0, 450.0),
            expanded_quad(),
        );
        let bounds = ui
            .find(iced::widget::Id::new("quad-expanded-card"))
            .expect("the expanded card is in the tree")
            .visible_bounds()
            .expect("the expanded card is visible");
        use crate::ui::popup::quad_overlay::{QUAD_PANEL_PAD, QUAD_TILE, QUAD_TILE_GAP};
        // One row of `min(cols, items)` tiles: widths (tile + gap) minus the
        // trailing gap, then the two pads around the grid.
        let expected = items.min(6) as f32 * (QUAD_TILE + QUAD_TILE_GAP) - QUAD_TILE_GAP
            + 2.0 * QUAD_PANEL_PAD;
        assert_eq!(
            bounds.width, expected,
            "the card hugs the icon grid plus padding (quad_width=6)"
        );
        assert!(
            bounds.width < 300.0,
            "the card must not stretch across the viewport"
        );
    }
}

#[cfg(test)]
mod placed_tests {
    use super::*;
    use crate::scene::pick::selection_state::SelectionMenu;

    /// Top edge of a 100-wide `height`-tall popup anchored at (200, 420) in an
    /// 800x600 drawing whose command line takes `inset` at the bottom.
    fn popup_top(placed: &MenuPlacement, inset: f32, height: f32) -> f32 {
        popup_bounds(placed, inset, height).y
    }

    /// The popup's bounds: a `height`-tall scrolling list of rows in a
    /// 100-wide panel, as the right-click menu is built.
    fn popup_bounds(placed: &MenuPlacement, inset: f32, height: f32) -> Rectangle {
        use iced::futures::executor::block_on;
        use iced_test::core::renderer::Headless;
        let _guard = crate::headless_ui_lock();
        let renderer = block_on(iced::Renderer::new(
            iced_test::core::renderer::Settings::default(),
            Some("tiny-skia"),
        ))
        .expect("headless renderer");
        let mut popup = position_canvas_overlay_placed(
            iced::Point::new(200.0, 420.0),
            inset,
            Vector::new(0.0, -20.0),
            placed.clone(),
            iced::widget::scrollable(Space::new().width(100.0).height(height))
                .height(Length::Shrink)
                .into(),
        );
        let mut tree = widget::Tree::new(&popup);
        popup.as_widget_mut().diff(&mut tree);
        let node = popup.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(800.0, 600.0)),
        );
        node.children()[0].bounds()
    }

    /// The right-click menu stays where it opened: when the notifications
    /// above the command line fade (the inset shrinks) it does not drop, and
    /// when a submenu opens (the menu grows) it does not flip above the
    /// pointer; it moves only as far as it must to stay on screen.
    #[test]
    fn an_open_menu_keeps_its_place_when_the_inset_or_its_height_changes() {
        let placed = MenuPlacement::default();
        let first = popup_top(&placed, 88.0, 150.0);
        assert_eq!(
            first, 270.0,
            "first fit: above the pointer, clear of the notifications"
        );
        assert_eq!(
            popup_top(&placed, 34.0, 150.0),
            first,
            "notifications faded"
        );
        assert_eq!(popup_top(&placed, 34.0, 250.0), first, "submenu opened");
        // Grown past the room below it: it keeps its top (the rows under
        // the pointer stay) and is cut to the room, scrolling.
        let grown = popup_bounds(&placed, 34.0, 400.0);
        assert_eq!(grown.y, first, "too tall: the menu did not move");
        assert_eq!(grown.height, 600.0 - 34.0 - 4.0 - first, "cut to the room below");

        let mut menu = SelectionMenu::default();
        menu.placed.set(Some(iced::Point::new(1.0, 2.0)));
        menu.open(iced::Point::new(5.0, 5.0));
        assert_eq!(menu.placed.get(), None, "a new menu is fitted afresh");
        menu.placed.set(Some(iced::Point::new(1.0, 2.0)));
        menu.close();
        assert_eq!(menu.placed.get(), None);
    }
}

#[cfg(test)]
mod submenu_beside_tests {
    use super::*;
    use crate::ui::popup::context_menu::{build_context_menu, MenuContext, SubmenuId};
    use iced_test::simulator::Simulator;

    /// Bounds of the "From" row (a Snap Overrides entry) and of the menu's
    /// first row, with Snap Overrides open, its entries inside the menu or
    /// beside it.
    fn rows(beside: bool) -> (Rectangle, Rectangle) {
        let _guard = crate::headless_ui_lock();
        let ctx = MenuContext::Command {
            options: Vec::new(),
            has_point_step: true,
            recent_inputs: Vec::new(),
        };
        let closed = build_context_menu(&ctx, None);
        let open = build_context_menu(&ctx, Some(SubmenuId::SnapOverrides));
        let first = match &closed.rows[0] {
            MenuRow::Item(item) => item.label.clone(),
            MenuRow::Submenu { label, .. } => label.clone(),
            MenuRow::Separator => unreachable!(),
        };
        let placed = MenuPlacement::default();
        placed.set(Some(iced::Point::new(200.0, 100.0)));
        let size = Size::new(1200.0, 900.0);
        let view = viewport_context_menu_overlay(
            iced::Point::new(200.0, 100.0),
            34.0,
            &open,
            None,
            placed,
            beside,
        );
        let mut ui = Simulator::with_size(Default::default(), size, view);
        let from = ui.find("From").expect("the From row").bounds();
        let first = ui.find(first).expect("the first row").bounds();
        (from, first)
    }

    /// Beside the menu, a submenu's entries open right of it and the menu
    /// keeps its place; inside it, they are under their row.
    #[test]
    fn submenus_open_beside_the_menu_or_inside_it() {
        let (from, first) = rows(true);
        assert!(from.x > first.x + 100.0, "beside: From at {from:?}, menu at {first:?}");
        let (from, first) = rows(false);
        assert!(
            (from.x - first.x).abs() < 40.0 && from.y > first.y,
            "inside: From at {from:?}, menu at {first:?}"
        );
    }
}
