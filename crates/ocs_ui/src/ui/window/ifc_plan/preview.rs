//! IFC plan preview. This state belongs to the dialog, not the
//! previous-import record or the drawing. No widget runs a projection.
use crate::ifc_plan::preview::raster;
mod locator;
mod section;
use crate::ifc_plan::preview::Vertical;

use super::{msg, IfcPlanDialog, IfcPlanMsg, PlanModel};
use crate::ifc_plan::preview::Full;
#[cfg(not(target_arch = "wasm32"))]
use crate::ifc_plan::preview::{self, PlanIndex};
use crate::ui::message::Message;
use iced::widget::{canvas, column, container, image, row, text};
use iced::{Element, Fill};
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Drag,
    Release,
    Typed,
}

#[derive(Clone, Debug)]
pub enum Event {
    Direction(Option<Vertical>),
    Rotate(f64),
    Angle(String),
    ApplyAngle,
    ToggleHeight,
    SliderPress,
    SlideHeight(f64),
    SlideDepth(f64),
    MoveCut(f64),
    MoveBottom(f64),
    Release,
    Refresh(Change),
    Settled(Ticket),
    Finished(Ticket, Outcome),
}

#[derive(Clone, Debug)]
pub struct Ticket {
    session: Arc<()>,
    revision: u64,
    gesture: u64,
    orientation: u64,
}

pub struct Guide {
    #[cfg(not(target_arch = "wasm32"))]
    index: PlanIndex,
    side: image::Handle,
    full_range: [f64; 2],
}

const SIDE_HEIGHT: f32 = 104.;

impl Guide {
    #[cfg(not(target_arch = "wasm32"))]
    fn sketch(
        &self,
        cut: f64,
        depth: f64,
        extent: Option<raster::Extent>,
        start: Instant,
    ) -> Option<Picture> {
        let lines = self.index.sketch(cut, depth).ok()?;
        let (image, frame) = raster::plan(&lines, extent, false);
        Some(Picture {
            frame,
            image: handle(image),
            count: lines.len(),
            elapsed_ms: start.elapsed().as_millis(),
        })
    }

    /// Leave space for the handles proportional to the displayed interval.
    /// Full height restores any model geometry below the current view.
    fn range(&self, d: &IfcPlanDialog) -> [f64; 2] {
        if let Some(range) = d.preview.drag_range {
            return range;
        }
        let Some((cut, depth)) = d.elevations() else {
            return self.full_range;
        };
        let [bottom, top] = self.full_range;
        let low = cut - depth;
        let margin = (top.max(cut) - low) / 8.;
        let lower = low - margin;
        let upper = top.max(cut + margin);
        if !lower.is_finite() || !upper.is_finite() || upper <= lower {
            return self.full_range;
        }
        [
            if d.preview.show_all {
                bottom.min(lower)
            } else {
                lower
            },
            upper,
        ]
    }

    /// The pre-rendered envelope may cover less than the requested depth.
    /// Crop and pad in the same coordinates as the interactive overlay.
    fn image_layout(&self, d: &IfcPlanDialog) -> Option<(iced::Rectangle<u32>, iced::Padding)> {
        let [from, to] = self.range(d);
        let [bottom, top] = self.full_range;
        let clipped = from.max(bottom);
        if clipped >= top {
            return None;
        }
        let fraction = (top - clipped) / (top - bottom);
        let crop = iced::Rectangle {
            x: 0,
            y: 0,
            width: raster::SIDE_WIDTH,
            height: ((f64::from(raster::SIDE_HEIGHT) * fraction).round() as u32)
                .clamp(1, raster::SIDE_HEIGHT),
        };
        let px = |span: f64| ((span / (to - from)) as f32 * SIDE_HEIGHT).clamp(0., SIDE_HEIGHT);
        let padding = iced::Padding {
            left: 21.,
            right: 21.,
            top: px(to - top),
            bottom: px(clipped - from),
        };
        Some((crop, padding))
    }
}

impl std::fmt::Debug for Guide {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("IFC height guide")
    }
}

#[derive(Clone, Debug)]
pub struct Picture {
    frame: Option<raster::Extent>,
    pub image: image::Handle,
    pub count: usize,
    pub elapsed_ms: u128,
}

#[derive(Clone, Debug)]
pub enum Outcome {
    Guide(Option<Arc<Guide>>, Option<Picture>),
    Sketch(Option<Picture>),
    Exact(Result<(Picture, Arc<Full>), String>),
}

#[derive(Clone, Default)]
pub struct Reference {
    plan: Option<Arc<Full>>,
    guide: Option<Arc<Guide>>,
    view: Option<(f64, f64)>,
    pub(super) image: Option<image::Handle>,
}

impl Reference {
    fn job(&mut self) -> Self {
        Self {
            plan: self.plan.take(),
            guide: self.guide.take(),
            view: self.view,
            image: self.image.clone(),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Reference {
    fn render(self, model: &PlanModel) -> image::Handle {
        if let Some(image) = self.image {
            return image;
        }
        if let Some(plan) = self.plan.filter(|p| !p.is_empty()) {
            return handle(raster::top(model, plan.strokes()));
        }
        // Switching before the floor plan has finished must also work.
        // Reuse its index, or build a temporary one before the upright index.
        let (cut, depth) = self.view.unwrap_or_else(|| {
            let z = model
                .storeys
                .iter()
                .map(|s| s.elevation)
                .min_by(|a, b| a.abs().total_cmp(&b.abs()))
                .unwrap_or(0.);
            (z + 1.2, 1.5)
        });
        let lines = match self.guide {
            Some(g) => g.index.sketch(cut, depth),
            None => preview::index(model).and_then(|i| i.sketch(cut, depth)),
        };
        handle(raster::top(model, lines.unwrap_or_default().into_iter()))
    }
}

pub enum Job {
    Prepare(
        Arc<PlanModel>,
        Option<Vertical>,
        Reference,
        Option<(f64, f64)>,
    ),
    Sketch(Arc<Guide>, f64, f64, Option<raster::Extent>),
    Exact(
        Arc<PlanModel>,
        f64,
        f64,
        Option<raster::Extent>,
        Option<Vertical>,
    ),
}

#[cfg(target_arch = "wasm32")]
impl Job {
    pub fn run_web(
        self,
        session: &ocs_io::io::web_worker::ifc::Session,
    ) -> impl std::future::Future<Output = Outcome> + 'static {
        use crate::ifc_plan::preview::web::{Frame, Reply, Request};
        let start = iced::time::Instant::now();
        let request = match &self {
            Self::Prepare(..) => Request::Guide,
            Self::Sketch(_, cut, depth, frame) => Request::Sketch(*cut, *depth, *frame),
            Self::Exact(_, cut, depth, frame, _) => Request::Exact(*cut, *depth, *frame),
        };
        let reply = session.request(request, &[]);
        async move {
            let picture = |p: Frame| Picture {
                frame: p.extent,
                image: handle(p.image),
                count: p.count,
                elapsed_ms: start.elapsed().as_millis(),
            };
            match (self, reply.await) {
                (Self::Prepare(..), Ok(Reply::Guide(guide))) => Outcome::Guide(
                    guide.map(|(pixels, full_range)| {
                        Arc::new(Guide {
                            side: handle(pixels),
                            full_range,
                        })
                    }),
                    None,
                ),
                (Self::Prepare(..), _) => Outcome::Guide(None, None),
                (Self::Sketch(..), Ok(Reply::Sketch(frame))) => Outcome::Sketch(frame.map(picture)),
                (Self::Sketch(..), _) => Outcome::Sketch(None),
                (Self::Exact(model, cut, depth, _, _), Ok(Reply::Exact(frame, result))) => {
                    Outcome::Exact(result.bind(&model, cut, depth).map(|p| (picture(frame), p)))
                }
                (Self::Exact(..), Err(e)) => Outcome::Exact(Err(e)),
                _ => Outcome::Exact(Err(crate::tr!("ifc2plan", "failed"))),
            }
        }
    }
}

fn handle(pixels: raster::Pixels) -> image::Handle {
    image::Handle::from_rgba(pixels.width, pixels.height, pixels.rgba)
}

#[cfg(not(target_arch = "wasm32"))]
impl Job {
    pub fn run(self) -> Outcome {
        let failed = match &self {
            Self::Prepare(..) => Outcome::Guide(None, None),
            Self::Sketch(..) => Outcome::Sketch(None),
            Self::Exact(..) => Outcome::Exact(Err(crate::tr!("ifc2plan", "failed"))),
        };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.calculate()))
            .unwrap_or(failed)
    }
    fn calculate(self) -> Outcome {
        let start = Instant::now();
        match self {
            Self::Prepare(model, vertical, reference, turn) => {
                let top = vertical.map(|_| reference.render(&model));
                let guide = vertical
                    .map_or_else(|| preview::index(&model), |v| v.index(&model))
                    .ok()
                    .map(|index| {
                        let full_range = raster::range(&index);
                        let side = top.unwrap_or_else(|| handle(raster::side(&index, full_range)));
                        Arc::new(Guide {
                            index,
                            side,
                            full_range,
                        })
                    });
                let picture =
                    turn.and_then(|(cut, depth)| guide.as_ref()?.sketch(cut, depth, None, start));
                Outcome::Guide(guide, picture)
            }
            Self::Sketch(guide, cut, depth, extent) => {
                Outcome::Sketch(guide.sketch(cut, depth, extent, start))
            }
            Self::Exact(model, cut, depth, extent, vertical) => Outcome::Exact(
                vertical
                    .map_or_else(
                        || Full::project(&model, cut, depth),
                        |v| v.project(&model, cut, depth),
                    )
                    .map(|result| {
                        let strokes = result.strokes().collect::<Vec<_>>();
                        let (image, frame) = raster::plan(&strokes, extent, true);
                        (
                            Picture {
                                frame,
                                image: handle(image),
                                count: result.len(),
                                elapsed_ms: start.elapsed().as_millis(),
                            },
                            Arc::new(result),
                        )
                    }),
            ),
        }
    }
}

#[derive(Default)]
pub struct State {
    pub(super) reference: Reference,
    orientation: u64,
    vertical: bool,
    // An Arc tag cannot collide with an earlier open dialog, even if a
    // previous import reuses the same model, path and drawing.
    session: Arc<()>,
    revision: u64,
    gesture: u64,
    view: Option<(f64, f64)>,
    started: bool,
    settled: bool,
    dragging: bool,
    slider_held: bool,
    show_all: bool,
    drag_range: Option<[f64; 2]>,
    level: Option<f64>,
    have_index: bool,
    guide: Option<Arc<Guide>>,
    sketch_busy: bool,
    exact_busy: bool,
    sketched: bool,
    picture_revision: Option<u64>,
    pub picture: Option<Picture>,
    pub full: Option<Arc<Full>>,
    pub failure: Option<String>,
}

impl State {
    pub(super) fn redirect(
        &mut self,
        old: Option<Vertical>,
        next: Option<Vertical>,
        view: Option<(f64, f64)>,
    ) {
        if next.is_none() {
            *self = Self::default();
        } else if old.is_none() {
            let reference = Reference {
                plan: self.full.take(),
                guide: self.guide.take(),
                view,
                image: None,
            };
            *self = Self {
                reference,
                ..Self::default()
            };
        } else {
            // Angles share one preparation slot. A fast pointer can invalidate
            // an index before it arrives, but never start a queue of indexes.
            self.orientation += 1;
            self.revision += 1;
            self.guide = None;
            self.have_index = false;
            self.sketched = false;
            self.full = None;
            self.failure = None;
            self.settled = false;
            if let Some(p) = &mut self.picture {
                p.frame = None;
            }
        }
        self.vertical = next.is_some();
    }
    fn ticket(&self) -> Ticket {
        Ticket {
            session: self.session.clone(),
            revision: self.revision,
            gesture: self.gesture,
            orientation: self.orientation,
        }
    }

    pub fn status(&self) -> &'static str {
        if self.failure.is_some() {
            "error"
        } else if self.view.is_none() {
            "idle"
        } else if self.full.is_some() {
            "full"
        } else if self.picture_revision == Some(self.revision) {
            "sketch"
        } else if self.picture.is_some() {
            "stale"
        } else {
            "preparing"
        }
    }

    pub fn can_insert(&self, model: &PlanModel, view: (f64, f64)) -> bool {
        !self.started
            || (self.settled
                && self
                    .full
                    .as_ref()
                    .is_some_and(|p| p.matches(model, view) && !p.is_empty()))
    }

    // One sketch and one exact worker at most. A new drag may supersede
    // a slow exact pass without queuing a backlog of obsolete positions.
    fn next(&mut self, model: &Arc<PlanModel>, vertical: Option<Vertical>) -> Option<Job> {
        if !self.have_index {
            if self.sketch_busy {
                return None;
            }
            self.sketch_busy = true;
            let turn = if self.dragging && vertical.is_some() {
                self.view
            } else {
                None
            };
            return Some(Job::Prepare(
                model.clone(),
                vertical,
                self.reference.job(),
                turn,
            ));
        }
        let (cut, depth) = self.view?;
        let extent = self.picture.as_ref().and_then(|p| p.frame);
        if self.full.is_some() || self.failure.is_some() {
            return None;
        }
        if !self.sketched {
            if self.sketch_busy {
                return None;
            }
            if let Some(guide) = &self.guide {
                self.sketch_busy = true;
                return Some(Job::Sketch(guide.clone(), cut, depth, extent));
            }
        }
        if self.settled && !self.exact_busy {
            self.exact_busy = true;
            return Some(Job::Exact(model.clone(), cut, depth, extent, vertical));
        }
        None
    }

    fn accept_sketch(&mut self, ticket: &Ticket, picture: Option<Picture>) {
        let current = ticket.revision == self.revision;
        // The pointer can outrun the renderer. While moving, show
        // successive frames of this gesture only, still marked as
        // updating. Never count them as the requested revision.
        let progressing = self.dragging
            && ticket.gesture == self.gesture
            && self.picture_revision.is_none_or(|r| ticket.revision > r);
        if (current || progressing) && self.full.is_none() {
            self.sketched = current;
            if let Some(frame) = picture {
                self.picture = Some(frame);
                self.picture_revision = Some(ticket.revision);
            }
        }
    }

    fn accept(&mut self, ticket: Ticket, outcome: Outcome) {
        if !Arc::ptr_eq(&self.session, &ticket.session) {
            return;
        }
        let current = ticket.revision == self.revision;
        match outcome {
            Outcome::Guide(guide, picture) => {
                if let Some(mut pic) = picture {
                    if !current {
                        pic.frame = None;
                    }
                    self.accept_sketch(&ticket, Some(pic));
                }
                if self.vertical {
                    self.reference.image = guide.as_ref().map(|g| g.side.clone());
                }
                self.sketch_busy = false;
                if ticket.orientation != self.orientation {
                    return;
                }
                self.guide = guide;
                self.have_index = true;
            }
            Outcome::Sketch(picture) => {
                self.sketch_busy = false;
                self.accept_sketch(&ticket, picture);
            }
            Outcome::Exact(result) => {
                self.exact_busy = false;
                if current {
                    match result {
                        Ok((picture, full)) => {
                            self.picture = Some(picture);
                            self.picture_revision = Some(self.revision);
                            self.full = Some(full);
                        }
                        Err(err) => self.failure = Some(err),
                    }
                }
            }
        }
    }
}

impl IfcPlanDialog {
    pub fn preview_step(&mut self, event: Event) -> (Option<(Ticket, Job)>, Option<Ticket>) {
        if self.pending || self.awaiting_point || self.picked.is_some() {
            return (None, None);
        }
        let event = match event {
            Event::Direction(v) => {
                if let Some(v) = v {
                    self.angle_text = v.angle.to_string();
                }
                self.direction(v);
                Event::Refresh(Change::Release)
            }
            Event::Rotate(angle) => {
                let Some(v) = self.vertical else {
                    return (None, None);
                };
                if angle == v.angle || !angle.is_finite() {
                    return (None, None);
                }
                self.angle_text = angle.to_string();
                self.direction(Some(Vertical { angle, ..v }));
                Event::Refresh(Change::Drag)
            }
            Event::Angle(s) => {
                self.angle_text = s;
                return (None, None);
            }
            Event::ApplyAngle => {
                let Some(v) = self.vertical else {
                    return (None, None);
                };
                let Ok(angle) = self.angle_text.trim().replace(',', ".").parse::<f64>() else {
                    return (None, None);
                };
                if !angle.is_finite() {
                    return (None, None);
                }
                self.direction(Some(Vertical {
                    angle: angle.rem_euclid(360.),
                    ..v
                }));
                Event::Refresh(Change::Release)
            }
            other => other,
        };
        let Some(model) = &self.model else {
            return (None, None);
        };
        // Freeze the pointer-to-height mapping only while a handle in the
        // diagram itself is held. The independent sliders always zoom live.
        if matches!(event, Event::MoveCut(_) | Event::MoveBottom(_))
            && self.preview.drag_range.is_none()
        {
            self.preview.drag_range = self.preview.guide.as_ref().map(|g| g.range(self));
        }
        let mut timer = None;
        let change = match event {
            Event::Finished(ticket, result) => {
                self.preview.accept(ticket, result);
                None
            }
            Event::Settled(t) => {
                if !self.preview.dragging
                    && Arc::ptr_eq(&t.session, &self.preview.session)
                    && t.revision == self.preview.revision
                {
                    self.preview.settled = true;
                }
                None
            }
            Event::ToggleHeight => {
                self.preview.show_all = !self.preview.show_all;
                return (None, None);
            }
            Event::SliderPress => {
                self.preview.slider_held = true;
                self.preview.drag_range = None;
                return (None, None);
            }
            Event::SlideHeight(h) => {
                self.height = format!("{h:.2}");
                Some(if self.preview.slider_held {
                    Change::Drag
                } else {
                    Change::Typed
                })
            }
            Event::SlideDepth(d) => {
                self.depth = format!("{d:.2}");
                Some(if self.preview.slider_held {
                    Change::Drag
                } else {
                    Change::Typed
                })
            }
            Event::MoveCut(z) => {
                if let Some(base) = self.reference_level() {
                    self.height = format!("{:.2}", z - base);
                }
                Some(Change::Drag)
            }
            Event::MoveBottom(z) => {
                if let Some((cut, _)) = self.elevations() {
                    self.depth = format!("{:.2}", (cut - z).max(0.01));
                }
                Some(Change::Drag)
            }
            Event::Release => {
                self.preview.slider_held = false;
                self.preview.drag_range = None;
                Some(Change::Release)
            }
            Event::Direction(_) | Event::Rotate(_) | Event::Angle(_) | Event::ApplyAngle => {
                unreachable!()
            }
            Event::Refresh(c) => Some(c),
        };
        if let Some(change) = change {
            let view = self.elevations();
            let level = self.reference_level();
            let p = &mut self.preview;
            if p.level != level {
                p.level = level;
                p.show_all = false;
                p.drag_range = None;
                p.gesture += 1;
            }
            if change == Change::Drag && !p.dragging {
                p.gesture += 1;
            }
            p.started = true;
            if p.view != view || p.failure.is_some() {
                self.error = None;
                p.revision += 1;
                p.view = view;
                p.sketched = false;
                p.failure = None;
                p.full = None;
            }
            p.dragging = change == Change::Drag;
            p.settled = change == Change::Release;
            if change == Change::Typed && view.is_some() {
                timer = Some(p.ticket());
            }
        }
        let p = &mut self.preview;
        let job = p.next(model, self.vertical).map(|j| (p.ticket(), j));
        (job, timer)
    }
}

fn send(event: Event) -> Message {
    msg(IfcPlanMsg::Preview(event))
}

pub(super) fn slider(dialog: &IfcPlanDialog, cut: bool) -> Element<'static, Message> {
    use iced::widget::slider;
    let value = if cut {
        dialog.cut_offset().unwrap_or(1.2)
    } else {
        super::length(&dialog.depth, 6).unwrap_or(1.5)
    };
    // Keep a useful travel for a typical storey. Explicit metre inputs
    // (including negative offsets and larger values) are never clamped.
    let range = if dialog.vertical.is_some() {
        let [lo, hi] = dialog.span;
        if cut {
            lo..=hi
        } else {
            0.01..=(hi - lo + 0.1)
        }
    } else if cut {
        -1.0..=4.0
    } else {
        0.01..=6.0
    };
    if dialog.pending || dialog.model.is_none() {
        return iced::widget::space().height(16).into();
    }
    let track = slider(range, value, move |v| {
        send(if cut {
            Event::SlideHeight(v)
        } else {
            Event::SlideDepth(v)
        })
    })
    .step(0.01)
    .height(16)
    .width(Fill)
    .on_release(send(Event::Release))
    .style(move |theme, status| {
        let mut s = slider::default(theme, status).with_circular_handle(6.);
        let c = if cut {
            iced::Color::from_rgb8(210, 119, 25)
        } else {
            iced::Color::from_rgb8(19, 129, 181)
        };
        s.rail.backgrounds.0 = c.into();
        s.handle.background = c.into();
        s
    });
    iced::widget::stack![
        track,
        canvas(section::SliderPointer).height(Fill).width(Fill)
    ]
    .height(16)
    .width(Fill)
    .into()
}

pub(super) fn side(dialog: &IfcPlanDialog) -> Element<'_, Message> {
    use iced::widget::button;
    let p = &dialog.preview;
    let mut layers = iced::widget::Stack::new().width(Fill).height(SIDE_HEIGHT);
    if let Some((guide, (crop, padding))) = p
        .guide
        .as_ref()
        .and_then(|g| g.image_layout(dialog).map(|layout| (g, layout)))
    {
        layers = layers.push(
            container(
                image(guide.side.clone())
                    .crop(crop)
                    .content_fit(iced::ContentFit::Fill)
                    .width(Fill)
                    .height(Fill),
            )
            .padding(padding),
        );
    }
    let diagram = container(layers.push(canvas(section::Section(dialog)).width(Fill).height(Fill)))
        .style(|_| container::Style {
            background: Some(iced::Background::Color(iced::Color::from_rgb8(21, 32, 45))),
            ..Default::default()
        });
    let mut title = row![text(crate::tr!("ifc2plan", "side").to_uppercase())
        .width(Fill)
        .size(10)
        .style(super::super::pdf_dialogs::accent_text)]
    .align_y(iced::Center);
    if p.guide.is_some() && dialog.elevations().is_some() {
        let label = if p.show_all {
            crate::tr!("ifc2plan", "levels")
        } else {
            crate::tr!("ifc2plan", "all-height")
        };
        title = title.push(
            button(text(label).size(11))
                .padding([1, 4])
                .style(button::text)
                .on_press_maybe((!dialog.pending).then(|| send(Event::ToggleHeight))),
        );
    }
    container(
        column![
            title,
            diagram,
            text(crate::tr!("ifc2plan", "drag-hint")).size(11)
        ]
        .spacing(4),
    )
    .width(Fill)
    .padding([8, 12])
    .style(super::super::pdf_dialogs::card_style)
    .into()
}

pub(super) fn plan(dialog: &IfcPlanDialog) -> Element<'_, Message> {
    let state = &dialog.preview;
    let title = dialog
        .vertical
        .map(label)
        .unwrap_or_else(|| crate::tr!("ifc2plan", "preview"));
    let status = match state.status() {
        "full" if state.full.as_ref().is_some_and(|p| p.is_empty()) => {
            crate::tr!("ifc2plan", "no-lines")
        }
        "full" => crate::tr!("ifc2plan", "exact"),
        "sketch" if state.settled => crate::tr!("ifc2plan", "refining"),
        "sketch" => crate::tr!("ifc2plan", "sketch"),
        "stale" => crate::tr!("ifc2plan", "updating"),
        "error" => crate::tr!("ifc2plan", "failed"),
        "idle" if dialog.model.is_none() => crate::tr!("ifc2plan", "reading"),
        "idle" if dialog.selected.is_none() => crate::tr!("ifc2plan", "choose-storey"),
        "idle" => crate::tr!("ifc2plan", "check-values"),
        _ => crate::tr!("ifc2plan", "updating"),
    };
    let body: Element<'_, Message> = match &state.picture {
        Some(picture) if state.view.is_some() => image::viewer(picture.image.clone())
            .width(Fill)
            .height(Fill)
            .content_fit(iced::ContentFit::Contain)
            .min_scale(1.)
            .max_scale(8.)
            .into(),
        _ => container(
            text(status.clone())
                .size(12)
                .color(iced::Color::from_rgb8(178, 208, 225)),
        )
        .center_x(Fill)
        .center_y(Fill)
        .into(),
    };
    let body = if !dialog.pending
        && (state.failure.is_some()
            || (state.full.is_none()
                && state.sketched
                && state.settled
                && !state.exact_busy
                && state.view.is_some()))
    {
        iced::widget::stack![
            body,
            container(
                iced::widget::button(text(crate::tr!("ifc2plan", "retry-preview")).size(12))
                    .on_press(send(Event::Refresh(Change::Release)))
            )
            .center_x(Fill)
            .padding(10)
        ]
        .into()
    } else {
        body
    };
    let pane = container(body)
        .width(Fill)
        .height(338)
        .style(|_| container::Style {
            background: Some(iced::Background::Color(iced::Color::from_rgb8(21, 32, 45))),
            ..Default::default()
        });
    let count = state
        .picture
        .as_ref()
        .filter(|_| state.view.is_some() && state.picture_revision == Some(state.revision))
        .map_or_else(String::new, |p| {
            format!("{} {}", p.count, crate::tr!("ifc2plan", "strokes"))
        });
    let swatch = |color: iced::Color| {
        container(iced::widget::Space::new())
            .width(12)
            .height(3)
            .style(move |_| container::Style {
                background: Some(color.into()),
                ..Default::default()
            })
    };
    let key = row![
        swatch(iced::Color::from_rgb8(223, 139, 49)),
        text(crate::tr!("ifc2plan", "cut-key")).size(11),
        swatch(iced::Color::from_rgb8(95, 164, 215)),
        text(crate::tr!("ifc2plan", "visible-key"))
            .size(11)
            .width(Fill),
        text(if let Some(v) = dialog.vertical {
            let [x, y] = v.right();
            format!("+Z ↑   ({x:+.2}, {y:+.2}) →")
        } else {
            "+Y ↑   +X →".to_string()
        })
        .size(11),
    ]
    .spacing(5)
    .align_y(iced::Center);
    super::card(
        title,
        column![
            row![text(status).size(12).width(Fill), text(count).size(11)].spacing(4),
            pane,
            key,
            text(crate::tr!("ifc2plan", "zoom-hint")).size(11),
        ]
        .spacing(8),
    )
}

pub(super) fn label(v: Vertical) -> String {
    if v.elevation {
        crate::tr!("ifc2plan", "elevation")
    } else {
        crate::tr!("ifc2plan", "section")
    }
}

pub(super) fn tabs(d: &IfcPlanDialog) -> Element<'static, Message> {
    use iced::widget::button;
    if cfg!(target_arch = "wasm32") {
        return iced::widget::space().width(0).into();
    }
    let mut group = row![].spacing(3);
    for mode in [None, Some(false), Some(true)] {
        let v = mode.map(|elevation| Vertical {
            elevation,
            ..d.vertical.unwrap_or_default()
        });
        let title = v
            .map(label)
            .unwrap_or_else(|| crate::tr!("ifc2plan", "plan-label"));
        group = group.push(
            button(text(title).size(12))
                .style(crate::ui::style::form::button_style(
                    d.vertical.map(|t| t.elevation) == mode,
                ))
                .padding([6, 12])
                .on_press_maybe(
                    (!d.pending && d.model.is_some() && d.vertical != v)
                        .then(|| send(Event::Direction(v))),
                ),
        );
    }
    group.into()
}

pub(super) fn orientation(d: &IfcPlanDialog, v: Vertical) -> Element<'_, Message> {
    use iced::widget::{button, text_input};
    let [x, y] = v.right();
    let angle = text_input("0", &d.angle_text)
        .size(12)
        .width(65)
        .on_input(|s| send(Event::Angle(s)))
        .on_submit(send(Event::ApplyAngle));
    let apply =
        button(text(crate::t!("Apply").into_owned()).size(12)).on_press(send(Event::ApplyAngle));
    let flip = button(text(crate::tr!("ifc2plan", "reverse")).size(12)).on_press(send(
        Event::Direction(Some(Vertical {
            reversed: !v.reversed,
            ..v
        })),
    ));
    let mut preset = row![].spacing(4);
    for a in [0., 45., 90., 135.] {
        preset = preset.push(
            button(text(format!("{a}°")).size(12))
                .width(Fill)
                .style(crate::ui::style::form::button_style(v.angle == a))
                .on_press(send(Event::Direction(Some(Vertical { angle: a, ..v })))),
        );
    }
    super::card(
        crate::tr!("ifc2plan", "orientation"),
        column![
            preset,
            row![angle, text("°").size(12), apply, flip]
                .spacing(4)
                .align_y(iced::Center),
            text(format!(
                "{}   X {:+.2}   Y {:+.2}",
                crate::tr!("ifc2plan", "looking"),
                if y == 0. { 0. } else { -y },
                x
            ))
            .size(11)
        ]
        .spacing(5),
    )
}

pub(super) fn locator(d: &IfcPlanDialog) -> Element<'_, Message> {
    let mut stack = iced::widget::Stack::new().width(Fill).height(160);
    if let Some(top) = &d.preview.reference.image {
        stack = stack.push(
            image(top.clone())
                .width(Fill)
                .height(Fill)
                .content_fit(iced::ContentFit::Contain),
        );
    }
    let body =
        container(stack.push(canvas(locator::Locator(d)).width(Fill).height(Fill))).style(|_| {
            container::Style {
                background: Some(iced::Color::from_rgb8(21, 32, 45).into()),
                ..Default::default()
            }
        });
    super::card(crate::tr!("ifc2plan", "top-view"), body)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::ifc_plan::{load_model, TWO_WALLS_FIXTURE};

    fn dialog() -> IfcPlanDialog {
        let mut d = IfcPlanDialog::new("two-walls.ifc".into());
        d.set_model(Arc::new(load_model(TWO_WALLS_FIXTURE).unwrap()));
        d.pending = false;
        d
    }
    fn finish(d: &mut IfcPlanDialog, job: (Ticket, Job)) -> Option<(Ticket, Job)> {
        d.preview_step(Event::Finished(job.0, job.1.run())).0
    }

    #[test]
    fn ifc_vertical_reopen_keeps_plan_settings_separate() {
        let mut d = dialog();
        d.height = "1.35".into();
        d.depth = "2.75".into();
        let original = d.elevations().unwrap();
        let v = Vertical {
            angle: 62.5,
            reversed: true,
            elevation: false,
        };
        d.direction(Some(v));
        d.height = "-0.25".into();
        d.depth = "4.20".into();
        let mut reopened = IfcPlanDialog::from_previous(&d.previous().unwrap());
        assert_eq!(reopened.elevations(), Some((-0.25, 4.2)));
        assert_eq!(reopened.vertical, Some(v));
        assert_eq!(reopened.angle_text, "62.5");
        reopened.direction(None);
        assert_eq!(reopened.elevations(), Some(original));
    }

    #[test]
    fn ifc_vertical_drag_arrows_and_reverse() {
        use super::super::ImportDialogMsg;
        use iced::{mouse, Event as Input, Point};
        use iced_test::simulator::Simulator;
        for reversed in [false, true] {
            for sign in [-1., 1.] {
                let mut d = dialog();
                d.direction(Some(Vertical {
                    reversed,
                    ..Vertical::default()
                }));
                let control: Element<'_, Message> =
                    canvas(locator::Locator(&d)).width(Fill).height(Fill).into();
                let mut sim =
                    Simulator::with_size(iced::Settings::default(), (240., 160.), control);
                let x = sign * 49.;
                let y = if reversed { 11. } else { -11. };
                sim.point_at(Point::new(120. + x, 80. + y));
                sim.simulate([Input::Mouse(mouse::Event::ButtonPressed(
                    mouse::Button::Left,
                ))]);
                let position = Point::new(120. + y, 80. - x);
                sim.point_at(position);
                sim.simulate([
                    Input::Mouse(mouse::Event::CursorMoved { position }),
                    Input::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                ]);
                let events = sim
                    .into_messages()
                    .filter_map(|m| match m {
                        Message::ImportDialog(ImportDialogMsg::IfcPlan(IfcPlanMsg::Preview(e))) => {
                            Some(e)
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert!(matches!(events.last(), Some(Event::Release)), "{events:?}");
                assert!(
                    events
                        .iter()
                        .any(|e| matches!(e,Event::Rotate(a) if *a==90.)),
                    "{events:?}"
                );
                assert!(!events
                    .iter()
                    .any(|e| matches!(e, Event::MoveCut(_) | Event::MoveBottom(_))));
            }
        }
    }

    #[test]
    fn ifc_vertical_rotation_coalesces_and_blocks_stale_import() {
        let mut d = dialog();
        let mut job = d
            .preview_step(Event::Direction(Some(Vertical::default())))
            .0;
        while let Some(t) = job {
            job = finish(&mut d, t);
        }
        let map = d.preview.reference.image.as_ref().unwrap().id();
        let first = d.preview_step(Event::Rotate(10.)).0.unwrap();
        for n in 11..=45 {
            assert!(d.preview_step(Event::Rotate(f64::from(n))).0.is_none());
            assert!(!d
                .preview
                .can_insert(d.model.as_ref().unwrap(), d.elevations().unwrap()));
        }
        let newest = finish(&mut d, first).unwrap();
        assert_eq!(d.preview.status(), "stale");
        assert!(d.preview.guide.is_none());
        assert!(finish(&mut d, newest).is_none());
        assert_eq!(d.preview.status(), "sketch");
        assert_eq!(d.preview.reference.image.as_ref().unwrap().id(), map);
        let exact = d.preview_step(Event::Release).0.unwrap();
        let rotated = d.preview_step(Event::Rotate(72.)).0.unwrap();
        assert!(finish(&mut d, exact).is_none());
        assert!(d.preview.full.is_none());
        assert!(d.preview_step(Event::Release).0.is_none());
        let mut pending = finish(&mut d, rotated);
        while let Some(t) = pending {
            pending = finish(&mut d, t);
        }
        assert_eq!(d.preview.status(), "full");
        assert_eq!(d.vertical.unwrap().angle, 72.);
        assert_eq!(d.angle_text, "72");
    }

    #[test]
    fn ifc_vertical_flip_preserves_plane_and_restores_plan() {
        let mut d = dialog();
        d.options.output = super::super::Output::Xref;
        let saved = (d.height.clone(), d.depth.clone());
        let v = Vertical::default();
        let old = d.preview_step(Event::Direction(Some(v))).0.unwrap();
        d.height = "0.35".into();
        let flipped = Vertical {
            reversed: true,
            ..v
        };
        let mut job = d.preview_step(Event::Direction(Some(flipped))).0;
        assert_eq!(d.cut_offset(), Some(-0.35));
        assert_ne!(d.options.output, super::super::Output::Xref);
        assert!(job.is_none());
        job = finish(&mut d, old);
        assert!(job.is_some());
        while let Some(task) = job {
            job = finish(&mut d, task);
        }
        assert_eq!(d.preview.status(), "full");
        d.direction(None);
        assert_eq!(d.options.output, super::super::Output::Xref);
        assert_eq!((d.height, d.depth), saved);
    }

    #[test]
    fn ifc_elevation_flip_preserves_custom_depth() {
        let mut d = dialog();
        let v = Vertical {
            elevation: true,
            ..Vertical::default()
        };
        d.direction(Some(v));
        d.depth = "1.25".into();
        d.direction(Some(Vertical {
            reversed: true,
            ..v
        }));
        assert_eq!(d.elevations().unwrap().1, 1.25);
        assert!(d.elevations().unwrap().0 > d.span[1]);
        d.direction(Some(Vertical { angle: 90., ..v }));
        assert_eq!(d.elevations().unwrap().1, 1.25);
    }

    #[test]
    fn ifc_preview_drag_both_sliders_and_locator() {
        use super::super::ImportDialogMsg;
        use iced::{mouse, Event as Input, Point};
        use iced_test::simulator::Simulator;
        for kind in 0..4 {
            let d = dialog();
            let control: Element<'_, Message> = match kind {
                0 | 1 => slider(&d, kind == 0),
                _ => canvas(section::Section(&d)).width(Fill).height(Fill).into(),
            };
            let mut sim = Simulator::with_size(iced::Settings::default(), (240., 100.), control);
            let start = match kind {
                2 => [10., 45.],
                3 => [230., 60.],
                _ => [40., 8.],
            };
            sim.point_at(Point::new(start[0], start[1]));
            sim.simulate([Input::Mouse(mouse::Event::ButtonPressed(
                mouse::Button::Left,
            ))]);
            let position = Point::new(142., if kind < 2 { 8. } else { 79. });
            sim.point_at(position);
            sim.simulate([
                Input::Mouse(mouse::Event::CursorMoved { position }),
                Input::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            ]);
            let events = sim
                .into_messages()
                .filter_map(|m| match m {
                    Message::ImportDialog(ImportDialogMsg::IfcPlan(IfcPlanMsg::Preview(e))) => {
                        Some(e)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert!(
                matches!(events.last(), Some(Event::Release)),
                "{kind}: {events:?}"
            );
            if kind < 2 {
                assert!(matches!(events.first(), Some(Event::SliderPress)));
            }
            assert!(
                events.iter().any(|e| matches!(
                    (kind, e),
                    (0, Event::SlideHeight(_))
                        | (1, Event::SlideDepth(_))
                        | (2, Event::MoveCut(_))
                        | (3, Event::MoveBottom(_))
                )),
                "{kind}: {events:?}"
            );
        }
    }

    #[test]
    fn ifc_preview_keeps_latest_drag_and_rejects_late_exact() {
        let mut d = dialog();
        let prep = d.preview_step(Event::Refresh(Change::Release)).0.unwrap();
        let light = finish(&mut d, prep).unwrap();
        let exact = finish(&mut d, light).unwrap();
        let base = d.reference_level().unwrap();
        let a = d.preview_step(Event::MoveCut(base + 0.9)).0.unwrap();
        assert!(d.preview_step(Event::MoveCut(base + 0.8)).0.is_none());
        let frame = a.0.revision;
        let b = finish(&mut d, a).unwrap();
        assert_eq!(d.preview.picture_revision, Some(frame));
        assert_ne!(d.preview.revision, frame);
        assert_eq!(d.preview.status(), "stale");
        assert!(finish(&mut d, b).is_none());
        assert_eq!(d.preview.status(), "sketch");
        assert!(!d
            .preview
            .can_insert(d.model.as_ref().unwrap(), d.elevations().unwrap()));
        assert!(finish(&mut d, exact).is_none());
        assert_eq!(d.preview.status(), "sketch");
        let done = d.preview_step(Event::Release).0.unwrap();
        assert_eq!(d.preview.status(), "sketch");
        assert!(finish(&mut d, done).is_none());
        assert_eq!(d.preview.status(), "full");
        assert_eq!(d.cut_offset(), Some(0.8));
        assert!(d
            .preview
            .can_insert(d.model.as_ref().unwrap(), d.elevations().unwrap()));
        let z = d.elevations().unwrap().0;
        let bottom = d.preview_step(Event::MoveBottom(z - 0.65)).0.unwrap();
        assert_eq!(d.elevations(), Some((z, 0.65)));
        assert!(finish(&mut d, bottom).is_none());
        assert_eq!(d.preview.status(), "sketch");
    }

    #[test]
    fn ifc_preview_freezes_on_release_until_latest_sketch_and_full() {
        let mut d = dialog();
        let prep = d.preview_step(Event::Refresh(Change::Release)).0.unwrap();
        let sketch = finish(&mut d, prep).unwrap();
        let full = finish(&mut d, sketch).unwrap();
        assert!(finish(&mut d, full).is_none());
        let shown = d.preview.picture_revision;
        d.preview_step(Event::SliderPress);
        let slow = d.preview_step(Event::SlideHeight(0.9)).0.unwrap();
        assert!(d.preview_step(Event::SlideHeight(0.7)).0.is_none());
        assert!(d.preview_step(Event::Release).0.is_none());
        let current = finish(&mut d, slow).unwrap();
        assert_eq!(d.preview.picture_revision, shown);
        let full = finish(&mut d, current).unwrap();
        assert_eq!(d.preview.status(), "sketch");
        assert!(finish(&mut d, full).is_none());
        assert_eq!(d.preview.status(), "full");
        let (key, timer) = d.preview_step(Event::SlideDepth(2.5));
        assert!(finish(&mut d, key.unwrap()).is_none());
        assert!(d.preview_step(Event::Settled(timer.unwrap())).0.is_some());
    }

    #[test]
    fn ifc_preview_depth_sets_the_locator_range_and_only_pointer_drag_locks_it() {
        let mut d = dialog();
        let prep = d.preview_step(Event::Refresh(Change::Release)).0.unwrap();
        let sketch = finish(&mut d, prep).unwrap();
        let exact = finish(&mut d, sketch).unwrap();
        assert!(finish(&mut d, exact).is_none());
        let guide = d.preview.guide.clone().unwrap();
        let cut = d.elevations().unwrap().0;
        let initial = guide.range(&d);
        d.preview_step(Event::SliderPress);
        let _ = d.preview_step(Event::SlideDepth(4.5));
        let deep = guide.range(&d);
        assert!(deep[0] < initial[0] && deep[0] < cut - 4.5);
        let _ = d.preview_step(Event::Release);
        let _ = d.preview_step(Event::MoveBottom(cut - 0.8));
        assert_eq!(guide.range(&d), deep);
        let _ = d.preview_step(Event::Release);
        let close = guide.range(&d);
        assert!(close[0] > initial[0] && close[0] < cut - 0.8);
        let _ = d.preview_step(Event::ToggleHeight);
        assert!(guide.range(&d)[0] <= guide.full_range[0]);
        assert_eq!(d.elevations(), Some((cut, 0.8)));
    }

    #[test]
    fn ifc_preview_rejects_closed_session_even_if_reopened_with_same_model() {
        let mut d = dialog();
        let prep = d.preview_step(Event::Refresh(Change::Release)).0.unwrap();
        let sketch = finish(&mut d, prep).unwrap();
        let exact = finish(&mut d, sketch).unwrap();
        d.set_model(d.model.clone().unwrap());
        let other = d.preview_step(Event::Refresh(Change::Release)).0.unwrap();
        assert!(finish(&mut d, exact).is_none());
        assert!(d.preview.full.is_none());
        assert!(finish(&mut d, other).is_some());
    }

    #[test]
    #[ignore = "interactive preview snapshots with a local model"]
    fn ifc_preview_desktop_snapshots() {
        use crate::ui::{modal::ModalSizing, window::ifc_plan::view};
        use iced_test::simulator::Simulator;
        let path = std::path::PathBuf::from(std::env::var_os("OCS_IFC_PREVIEW_MODEL").unwrap());
        let folder = std::path::PathBuf::from(std::env::var_os("OCS_IFC_PREVIEW_OUTPUT").unwrap());
        crate::i18n::set_language(crate::i18n::Language::NlNl).unwrap();
        let mut d = IfcPlanDialog::new(path.file_name().unwrap().to_string_lossy().into_owned());
        d.set_model(Arc::new(
            crate::ifc_plan::load_model_for_xref(&std::fs::read(&path).unwrap(), &d.filename)
                .unwrap(),
        ));
        d.selected = d
            .choices
            .iter()
            .find(|c| c.label.contains("01_eerste"))
            .or_else(|| d.choices.first())
            .cloned();
        d.drawing = "Plattegrond.dwg".into();
        d.options.host_units = 4;
        d.pending = false;
        let snapshot = |d: &IfcPlanDialog, label: &str| {
            let mut sim = Simulator::with_size(
                iced::Settings::default(),
                (1140., 630.),
                view(d, ModalSizing::FILL),
            );
            sim.snapshot(&iced::Theme::Light)
                .unwrap()
                .matches_image(folder.join(label))
                .unwrap();
            let p = d.preview.picture.as_ref().unwrap();
            println!(
                "{label} {} {} lines {} ms",
                d.preview.status(),
                p.count,
                p.elapsed_ms
            );
        };
        let build = d.preview_step(Event::Refresh(Change::Drag)).0.unwrap();
        let drag = finish(&mut d, build).unwrap();
        assert!(finish(&mut d, drag).is_none());
        snapshot(&d, "sketch");
        let exact = d.preview_step(Event::Release).0.unwrap();
        assert!(finish(&mut d, exact).is_none());
        snapshot(&d, "full");
        let zoom = d.preview.guide.as_ref().unwrap().range(&d);
        assert!(d.preview_step(Event::ToggleHeight).0.is_none());
        let g = d.preview.guide.as_ref().unwrap();
        assert!(g.range(&d)[0] <= g.full_range[0]);
        snapshot(&d, "overview");
        assert!(d.preview_step(Event::ToggleHeight).0.is_none());
        assert_eq!(d.preview.guide.as_ref().unwrap().range(&d), zoom);
        assert_eq!(d.preview.status(), "full");
        let top = d.elevations().unwrap().0;
        let drag = d.preview_step(Event::MoveBottom(top - 4.52)).0.unwrap();
        assert!(finish(&mut d, drag).is_none());
        assert_eq!(d.preview.guide.as_ref().unwrap().range(&d), zoom);
        snapshot(&d, "deep-sketch");
        let exact = d.preview_step(Event::Release).0.unwrap();
        assert!(finish(&mut d, exact).is_none());
        let deep = d.preview.guide.as_ref().unwrap().range(&d);
        assert!(deep[0] < top - 4.52 && deep[0] < zoom[0]);
        snapshot(&d, "deep-full");
        for (name, angle, reversed, elevation) in [
            ("section", 0., false, false),
            ("reverse", 0., true, false),
            ("angle", 35., false, false),
            ("elevation", 90., false, true),
        ] {
            let mut j = d
                .preview_step(Event::Direction(Some(Vertical {
                    angle,
                    reversed,
                    elevation,
                })))
                .0;
            while let Some(task) = j {
                j = finish(&mut d, task);
            }
            println!(
                "view {name} {:?}, span {:?}, frame {:?}, error {:?}",
                d.elevations(),
                d.span,
                d.preview.picture.as_ref().and_then(|p| p.frame),
                d.preview.failure
            );
            if let Some(full) = d.preview.full.as_ref() {
                println!("first segment {:?}", full.strokes().next().map(|s| s.ends));
            }
            assert_eq!(d.preview.status(), "full", "{name} {:?}", d.preview.failure);
            snapshot(&d, name);
        }
    }
}
