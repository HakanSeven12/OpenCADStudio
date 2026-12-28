//! VIEWDETAIL of the model or of what a layout viewport shows: a circle round a
//! part of it becomes a round viewport at a larger scale. It shows the model
//! itself, so a later edit of the model is in the detail too. The title and the
//! circle on the parent follow the viewports (`scene::view_marks`).
//!
//! The detail of a drawing view made by VIEWBASE is in `drawing_views`.

use document::entities::{Circle, Viewport};
use document::types::Vector3;
use document::{EntityType, Handle};
use glam::{DVec2, DVec3};
use iced::Task;

use super::commands::view_marks;
use super::drawing_views::circle_wire;
use super::{Message, OpenCADStudio};
use crate::command::result::HostRequest;
use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::entities::view_mark;
use crate::modules::layout::mview::read_scale;
use crate::scene::{ChangeKind, Scene};
use crate::ui::messages::SpaceMsg;

const NAME: &str = "VIEWDETAIL";
const RUN: &str = "_OCSVIEWPORTDETAILRUN";

/// A viewport a detail can be taken from.
#[derive(Clone, Copy, Debug)]
struct Parent {
    viewport: Handle,
    /// Paper units per drawing unit.
    scale: f64,
}

/// The circled part, and where it was circled.
#[derive(Clone, Copy, Debug)]
enum Source {
    /// On the sheet, over a viewport: in paper units.
    Sheet {
        parent: Parent,
        centre: DVec2,
        radius: f64,
    },
    /// In the model, seen in a plan view turned by `twist`.
    Model {
        centre: DVec3,
        radius: f64,
        twist: f64,
        /// The layout was opened for the first time, without the viewport it
        /// gets then.
        first_open: bool,
    },
}

impl Source {
    /// The radius in drawing units.
    fn model_radius(&self) -> f64 {
        match self {
            Source::Sheet { parent, radius, .. } => radius / parent.scale,
            Source::Model { radius, .. } => *radius,
        }
    }
}

/// A scale of the detail.
#[derive(Clone, Debug)]
struct DetailScale {
    label: String,
    /// Paper units per drawing unit.
    factor: f64,
    listed: bool,
}

#[derive(Clone, Debug)]
enum Request {
    /// Take the detail of this viewport.
    Of(Handle),
    /// Open the layout that a detail circled in the model goes on.
    Layout { layout: String, source: Source },
    Place {
        source: Source,
        scale: DetailScale,
        at: DVec2,
    },
}

thread_local! {
    /// The request handed from the command to the application, on the one UI
    /// thread; tests running side by side keep their own.
    static PENDING: std::cell::RefCell<Option<Request>> = const { std::cell::RefCell::new(None) };
}

fn hand_over(request: Request) -> CmdResult {
    PENDING.with(|pending| *pending.borrow_mut() = Some(request));
    CmdResult::Dispatch(RUN.to_string())
}

/// Goes on with the detail of `viewport`, which was picked as the parent.
pub(super) fn detail_of(viewport: Handle) -> CmdResult {
    hand_over(Request::Of(viewport))
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Centre,
    Radius(DVec3, Option<Parent>),
    /// In the model: the layout the detail goes on.
    Layout(Source),
    Place(Source),
    Scale(Source),
}

struct ViewportDetailCommand {
    step: Step,
    /// The viewports a centre can be picked in, the topmost first, each with its
    /// outline on the sheet. Empty in the model.
    parents: Vec<(Parent, Vec<DVec2>)>,
    /// In the model: the layouts, and the turn of its plan view.
    layouts: Vec<String>,
    twist: f64,
    scales: Vec<(String, f64)>,
    /// Paper units in one drawing unit, for a typed `1:75`.
    sheet_unit: f64,
    /// The size of the printable area.
    room: DVec2,
    /// The scale once typed or chosen.
    scale: Option<DetailScale>,
}

fn contains(outline: &[DVec2], p: DVec2) -> bool {
    let mut inside = false;
    for (k, a) in outline.iter().enumerate() {
        let b = outline[(k + 1) % outline.len()];
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
    }
    inside
}

impl ViewportDetailCommand {
    fn new(scene: &Scene) -> Self {
        let ((x0, y0), (x1, y1)) = scene.mview_paper_bounds();
        Self {
            step: Step::Centre,
            parents: Vec::new(),
            layouts: Vec::new(),
            twist: 0.0,
            scales: scene.mview_scales(),
            sheet_unit: scene.default_scale_unit_factor(),
            room: DVec2::new((x1 - x0).abs(), (y1 - y0).abs()),
            scale: None,
        }
    }

    /// The scale of the detail of `source`: the one that was given; else the
    /// smallest of the list that is twice the parent's or more; else, from the
    /// model, the largest of the list whose circle takes a third of the sheet.
    fn scale(&self, source: &Source) -> DetailScale {
        if let Some(scale) = &self.scale {
            return scale.clone();
        }
        let listed = |found: Option<&(String, f64)>| {
            found.map(|(label, factor)| DetailScale {
                label: label.clone(),
                factor: *factor,
                listed: true,
            })
        };
        let (found, factor) = match source {
            Source::Sheet { parent, .. } => {
                let twice = parent.scale * 2.0;
                let found = self
                    .scales
                    .iter()
                    .filter(|(_, factor)| *factor >= twice * (1.0 - 1e-9))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                (listed(found), twice)
            }
            Source::Model { radius, .. } => {
                let fits = self.room.min_element() / 6.0 / radius;
                let found = self
                    .scales
                    .iter()
                    .filter(|(_, factor)| *factor <= fits * (1.0 + 1e-9))
                    .max_by(|a, b| a.1.total_cmp(&b.1));
                (listed(found), fits)
            }
        };
        found.unwrap_or_else(|| DetailScale {
            label: super::drawing_views::scale_text(factor / self.sheet_unit),
            factor,
            listed: false,
        })
    }

    fn read(&self, text: &str) -> Option<DetailScale> {
        let (label, factor, listed) = read_scale(text, &self.scales, self.sheet_unit)?;
        Some(DetailScale {
            label,
            factor,
            listed,
        })
    }

    fn circled(&mut self, centre: DVec3, parent: Option<Parent>, radius: f64) -> CmdResult {
        if !(radius.is_finite() && radius > 1e-9) {
            return CmdResult::ReportError(crate::t!("The radius must not be zero.").into_owned());
        }
        if let Some(parent) = parent {
            self.step = Step::Place(Source::Sheet {
                parent,
                centre: centre.truncate(),
                radius,
            });
            return CmdResult::NeedPoint;
        }
        let source = Source::Model {
            centre,
            radius,
            twist: self.twist,
            first_open: false,
        };
        if let [only] = self.layouts.as_slice() {
            let layout = only.clone();
            return hand_over(Request::Layout { layout, source });
        }
        self.step = Step::Layout(source);
        CmdResult::NeedPoint
    }

    /// Ends the command: back to the model when it started there.
    fn stop(&self) -> CmdResult {
        match self.step {
            Step::Place(Source::Model { first_open, .. })
            | Step::Scale(Source::Model { first_open, .. }) => {
                CmdResult::Request(HostRequest::MviewBackToModel { first_open })
            }
            _ => CmdResult::Cancel,
        }
    }
}

impl CadCommand for ViewportDetailCommand {
    fn name(&self) -> &'static str {
        NAME
    }

    fn prompt(&self) -> String {
        match &self.step {
            Step::Centre => {
                crate::t!("VIEWDETAIL  Specify center point of the detail:").into_owned()
            }
            Step::Radius(..) => {
                crate::t!("VIEWDETAIL  Specify radius of the detail circle:").into_owned()
            }
            Step::Layout(_) => crate::tf!(
                "VIEWDETAIL  Enter the layout for the detail <{}>:",
                self.layouts.first().map_or("", String::as_str)
            )
            .into_owned(),
            Step::Place(source) => crate::tf!(
                "VIEWDETAIL  Specify location of detail view or [Scale] <{}>:",
                self.scale(source).label
            )
            .into_owned(),
            Step::Scale(source) => crate::tf!(
                "VIEWDETAIL  Enter scale (1:10, 2:1 or a factor) <{}>:",
                self.scale(source).label
            )
            .into_owned(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        let named = |name: &String| CmdOption::new(name, name);
        match self.step {
            Step::Layout(_) => self.layouts.iter().map(named).collect(),
            Step::Place(_) => vec![CmdOption::new("Scale", "S")],
            Step::Scale(_) => self.scales.iter().map(|(name, _)| named(name)).collect(),
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            // The name of a layout can have spaces.
            Step::Layout(_) => InputKind::FreeText,
            Step::Place(_) | Step::Scale(_) => InputKind::SingleToken,
            _ => InputKind::Point,
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, Step::Radius(..) | Step::Place(_))
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            Step::Centre => {
                let parent = if self.layouts.is_empty() {
                    let at = pt.truncate();
                    match self.parents.iter().find(|(_, shape)| contains(shape, at)) {
                        Some((parent, _)) => Some(*parent),
                        None => {
                            return CmdResult::ReportError(
                                crate::t!("Pick the center inside a viewport.").into_owned(),
                            )
                        }
                    }
                } else {
                    None
                };
                self.step = Step::Radius(pt, parent);
                CmdResult::NeedPoint
            }
            Step::Radius(centre, parent) => {
                let radius = centre.truncate().distance(pt.truncate());
                self.circled(centre, parent, radius)
            }
            Step::Place(source) => hand_over(Request::Place {
                source,
                scale: self.scale(&source),
                at: pt.truncate(),
            }),
            Step::Layout(_) | Step::Scale(_) => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Scale(source) => {
                self.step = Step::Place(source);
                CmdResult::NeedPoint
            }
            Step::Layout(source) => match self.layouts.first().cloned() {
                Some(layout) => hand_over(Request::Layout { layout, source }),
                None => CmdResult::Cancel,
            },
            _ => self.stop(),
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        self.stop()
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let text = text.trim();
        if text.is_empty() {
            return Some(self.on_enter());
        }
        Some(match self.step {
            Step::Centre => {
                CmdResult::ReportError(crate::t!("Point or option keyword required.").into_owned())
            }
            Step::Radius(centre, parent) => match text.parse::<f64>() {
                Ok(radius) if radius > 0.0 && radius.is_finite() => {
                    self.circled(centre, parent, radius)
                }
                _ => CmdResult::ReportError(
                    crate::t!("Enter a radius greater than zero, or pick a point on the circle.")
                        .into_owned(),
                ),
            },
            Step::Layout(source) => {
                match self.layouts.iter().find(|l| l.eq_ignore_ascii_case(text)) {
                    Some(layout) => hand_over(Request::Layout {
                        layout: layout.clone(),
                        source,
                    }),
                    None => CmdResult::ReportError(
                        crate::tf!("Layout '{}' does not exist", text).into_owned(),
                    ),
                }
            }
            Step::Place(source)
                if text.eq_ignore_ascii_case("S") || text.eq_ignore_ascii_case("SCALE") =>
            {
                self.step = Step::Scale(source);
                CmdResult::NeedPoint
            }
            // At the location a scale can be typed at once.
            Step::Place(source) | Step::Scale(source) => match self.read(text) {
                Some(scale) => {
                    self.scale = Some(scale);
                    self.step = Step::Place(source);
                    CmdResult::NeedPoint
                }
                None => CmdResult::ReportError(
                    crate::t!("Enter a scale such as 1:10, 2:1 or 0.1.").into_owned(),
                ),
            },
        })
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<crate::scene::WireModel> {
        let p = pt.truncate();
        match self.step {
            Step::Radius(centre, _) => {
                let centre = centre.truncate();
                vec![circle_wire(centre, centre.distance(p))]
            }
            Step::Place(source) => {
                let mut wires = vec![circle_wire(
                    p,
                    source.model_radius() * self.scale(&source).factor,
                )];
                if let Source::Sheet { centre, radius, .. } = source {
                    wires.push(circle_wire(centre, radius));
                }
                wires
            }
            _ => Vec::new(),
        }
    }
}

/// The outline of `viewport` on the sheet, its clip boundary included.
fn outline(scene: &Scene, viewport: &Viewport) -> Vec<DVec2> {
    if crate::entities::viewport::is_clipped(viewport) {
        let ring = scene.clip_boundary_polygon(viewport.clip_boundary_handle, 0.0);
        if ring.len() >= 3 {
            return ring
                .iter()
                .map(|p| DVec2::new(f64::from(p[0]), f64::from(p[1])))
                .collect();
        }
    }
    let centre = DVec2::new(viewport.center.x, viewport.center.y);
    let half = DVec2::new(viewport.width.abs(), viewport.height.abs()) / 2.0;
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .map(|(x, y)| centre + half * DVec2::new(x, y))
        .to_vec()
}

/// Starts VIEWDETAIL in the model or on a layout; `only` is the parent when it
/// was picked already.
pub(super) fn start(app: &mut OpenCADStudio, i: usize, only: Option<Handle>) -> Task<Message> {
    let mut task = Task::none();
    if app.tabs[i].scene.session.active_viewport.is_some() {
        // The circle and the detail are picked on the sheet; the snaps look
        // through the viewport from there.
        task = app.update(Message::Space(SpaceMsg::PspaceCommand));
    }
    let scene = &app.tabs[i].scene;
    let mut command = ViewportDetailCommand::new(scene);
    if scene.session.current_layout == "Model" {
        command.layouts = scene.layout_names();
        command.layouts.retain(|name| name != "Model");
        command.twist = super::commands::view::plan_twist(scene);
        if command.layouts.is_empty() {
            app.command_line
                .push_error(&crate::tf!("{}: the drawing has no layout.", NAME));
            return task;
        }
    } else {
        let mut viewports = scene.layout_viewport_handles();
        viewports.reverse();
        viewports.retain(|one| only.is_none_or(|only| *one == only));
        command.parents = viewports
            .into_iter()
            .filter_map(|viewport| {
                let entity = scene.session.document.get_entity(viewport)?;
                let EntityType::Viewport(vp) = entity else {
                    return None;
                };
                // None in perspective, where a circle has no one scale.
                let scale = scene.viewport_frame(viewport).filter(|_| vp.is_on())?.scale;
                Some((Parent { viewport, scale }, outline(scene, vp)))
            })
            .collect();
        if command.parents.is_empty() {
            app.command_line.push_error(&crate::t!(
                "VIEWDETAIL: the layout has no viewport to take a detail from; make one with MVIEW."
            ));
            return task;
        }
    }
    let tags = [
        (
            view_mark::TITLE_BLOCK,
            &[view_mark::TITLE_TAG, view_mark::SCALE_TAG][..],
        ),
        (view_mark::DETAIL_BLOCK, &[view_mark::DETAIL_TAG][..]),
    ];
    for (block, tags) in tags {
        if !view_marks::usable_block(scene, block, tags) {
            let (command, tags) = (NAME, tags.join(", "));
            app.command_line.push_error(&crate::tf!(
                "{command}: the block {block} has no attributes {tags}. Add them, or rename the block."
            ));
            return task;
        }
    }
    app.tabs[i].scene.session.deselect_all();
    Task::batch([task, app.start_count_command(i, Box::new(command))])
}

fn run(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    let Some(request) = PENDING.with(|pending| pending.borrow_mut().take()) else {
        return Some(Task::none());
    };
    Some(match request {
        Request::Of(viewport) => start(app, i, Some(viewport)),
        Request::Layout { layout, source } => open_layout(app, i, layout, source),
        Request::Place { source, scale, at } => {
            place(app, i, source, &scale, at);
            Task::none()
        }
    })
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(&[RUN], run));

/// Opens `layout` and asks where the detail of the model goes on it.
fn open_layout(
    app: &mut OpenCADStudio,
    i: usize,
    layout: String,
    mut source: Source,
) -> Task<Message> {
    if let Source::Model { first_open, .. } = &mut source {
        *first_open = app.tabs[i].scene.layout_awaits_first_open(&layout);
    }
    // The viewport a layout gets on first opening would lie under this one.
    let setup = &mut app.tabs[i].scene.layout_setup;
    let create_viewport = std::mem::replace(&mut setup.create_viewport, false);
    let task = app.on_layout_switch_preserving_command(layout);
    let scene = &mut app.tabs[i].scene;
    scene.layout_setup.create_viewport = create_viewport;
    let mut command = ViewportDetailCommand::new(scene);
    command.step = Step::Place(source);
    Task::batch([task, app.start_count_command(i, Box::new(command))])
}

/// The topmost of `viewports` that shows the whole circle in plan.
fn showing(scene: &Scene, viewports: &[Handle], centre: DVec3, radius: f64) -> Option<Handle> {
    viewports.iter().rev().copied().find(|viewport| {
        let on = matches!(
            scene.session.document.get_entity(*viewport),
            Some(EntityType::Viewport(vp)) if vp.is_on()
        );
        let Some(frame) = scene
            .viewport_frame(*viewport)
            .filter(|f| on && f.is_plan())
        else {
            return false;
        };
        (0..16).all(|k| {
            let turn = DVec2::from_angle(std::f64::consts::TAU * f64::from(k) / 16.0) * radius;
            let at = frame.model_to_paper(centre + turn.extend(0.0));
            scene.viewport_displays_paper_point(*viewport, at.truncate())
        })
    })
}

/// Places the detail of `source` with its centre at `at`, its title and the
/// circle on the parent, in one undo step.
fn place(app: &mut OpenCADStudio, i: usize, source: Source, scale: &DetailScale, at: DVec2) {
    let scene = &app.tabs[i].scene;
    let others = scene.layout_viewport_handles();
    let model_radius = source.model_radius();
    let paper_radius = model_radius * scale.factor;
    let (mut viewport, parent) = match source {
        Source::Sheet { parent, centre, .. } => {
            let entity = scene.session.document.get_entity(parent.viewport);
            let Some(EntityType::Viewport(vp)) = entity else {
                app.command_line
                    .push_error(&crate::t!("VIEWDETAIL: the parent view is gone."));
                return;
            };
            // It looks as its parent does: direction, turn, frozen layers and
            // visual style. The view centre is in the axes of the sheet.
            let mut viewport = (**vp).clone();
            viewport.view_center.x += (centre.x - vp.center.x) / parent.scale;
            viewport.view_center.y += (centre.y - vp.center.y) / parent.scale;
            viewport.common = Viewport::new().common;
            (viewport, Some(parent.viewport))
        }
        Source::Model { centre, twist, .. } => {
            let mut viewport = Viewport::new();
            viewport.view_target = Vector3::new(centre.x, centre.y, centre.z);
            viewport.view_direction = Vector3::new(0.0, 0.0, 1.0);
            viewport.twist_angle = twist;
            ocs_model::entities::layout_sheet::show_ucs_icon_at_origin(&mut viewport);
            let parent = showing(scene, &others, centre, model_radius);
            (viewport, parent)
        }
    };
    let letter = app.next_detail_label(i);
    viewport.id = app.tabs[i].scene.next_viewport_id();
    viewport.center = Vector3::new(at.x, at.y, 0.0);
    viewport.width = paper_radius * 2.0;
    viewport.height = paper_radius * 2.0;
    viewport.view_height = model_radius * 2.0;
    viewport.custom_scale = scale.factor;
    // Unlocked until its scale is set.
    viewport.status.locked = false;

    app.push_undo_snapshot(i, NAME);
    let mut circle = Circle::new();
    circle.center = Vector3::new(at.x, at.y, 0.0);
    circle.radius = paper_radius;
    let Some(boundary) = app.commit_entity_handle(EntityType::Circle(circle)) else {
        return;
    };
    viewport.clip_boundary_handle = boundary;
    viewport.status.non_rectangular_clipping = true;
    let wanted = viewport.clone();
    let Some(handle) = app.commit_entity_handle(EntityType::Viewport(Box::new(viewport))) else {
        app.tabs[i].scene.erase_entities(&[boundary]);
        return;
    };
    let scene = &mut app.tabs[i].scene;
    let document = &mut scene.session.document;
    if let Some(EntityType::Viewport(vp)) = document.get_entity_mut(handle) {
        // A new viewport is fitted to the model; this one has its view.
        let common = vp.common.clone();
        let id = vp.id;
        **vp = wanted;
        vp.common = common;
        vp.id = id;
    }
    if let Some(circle) = document.get_entity_mut(boundary) {
        circle.common_mut().reactors.push(handle);
    }
    if scale.listed {
        scene.set_viewport_scale_named_for(handle, &scale.label);
    }
    let document = &mut scene.session.document;
    if let Some(EntityType::Viewport(vp)) = document.get_entity_mut(handle) {
        vp.status.locked = true;
    }
    scene.epochs.camera_generation += 1;
    scene.bump_entities(&[
        (boundary, ChangeKind::Modified),
        (handle, ChangeKind::Modified),
    ]);
    let name = crate::tf!("DETAIL {}", letter).into_owned();
    view_marks::mark_detail(app, i, handle, parent, &letter, &name);
    app.tabs[i].dirty = true;
    app.tabs[i].scene.clear_preview_wire();
    let words = app.tabs[i].scene.viewport_scale_words(handle);
    app.command_line.push_output(&crate::tf!(
        "VIEWDETAIL: detail {} placed (scale {}).",
        letter,
        words
    ));
}

#[cfg(test)]
#[path = "viewport_details_tests.rs"]
mod tests;
