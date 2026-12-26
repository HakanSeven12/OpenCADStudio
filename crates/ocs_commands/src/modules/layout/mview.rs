// MVIEW — interactive paper-space viewport creation.
//
// Started in model space it takes an area of the model to a layout:
//   Specify first model-space corner:
//   Specify opposite model-space corner:
//   Enter layout name <first>:                       (with several layouts)
//   Specify placement point or enter a scale <1:50>:
//
// VPCLIP (and CLIP on a layout viewport) reuses the polygon and object
// steps to clip an existing viewport:
//   Select viewport to clip:
//   Select clipping object or [Polygonal] <Polygonal>:   (Delete also taken
//                                                         when clipped)
//   Specify start point:
//   Specify next point or [Arc/Length/Undo]:
//   Specify next point or [Arc/Close/Length/Undo]:
//   Enter an arc boundary option
//   [Angle/CEnter/CLose/Direction/Line/Radius/Second pt/Undo/Endpoint of arc] <Endpoint>:
//   Specify length of line:
// and the arc options' prompts (Angle, CEnter, Direction, Radius, Second pt)
// as the reference words them; CLose in arc mode closes with a tangent arc.

use crate::t;
use document::entities::{LwPolyline, LwVertex, Viewport};
use document::tables::View;
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::modules::draw::draw::polyline::{
    arc_sample_points, compute_bulge, seg_exit_tangent, update_tangent_after_arc, ArcStep, Sub,
};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::scene::model::wire_model::WireModel;
use glam::{DVec2, DVec3, Vec2};
use crate::command::result::HostRequest;
use crate::command::result::DocumentEdit;

// ── Ribbon definition ─────────────────────────────────────────────────────

pub fn tool() -> ToolDef {
    ToolDef {
        id: "MVIEW",
        label: "Viewport",
        icon: IconKind::Svg(include_bytes!("../../../../../assets/icons/viewport.svg")),
        event: ModuleEvent::Command("MVIEW".to_string()),
    }
}

// ── Command ───────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum Step {
    RectangleFirst,
    RectangleSecond,
    Polygon,
    Object,
    ChooseView,
    DefineNewFirst,
    DefineNewSecond,
    /// From model space: the layout the area goes on.
    ChooseLayout,
    PlaceView,
    /// VPCLIP: the viewport to clip.
    ClipSelect,
    /// VPCLIP: a clipping object, or Polygonal / Delete.
    ClipChoice,
    /// VPCLIP Length: a line of that length along the last direction.
    ClipLength,
    /// 2 / 3: how the viewports are arranged.
    TileArrangement(u8),
    /// The area the viewports fill: first corner or Fit.
    TileFirst,
    TileSecond,
}

#[derive(Clone, Copy, PartialEq)]
enum PolygonMode {
    Line,
    Arc,
}

/// The scale a view is placed at.
#[derive(Clone)]
struct ViewScale {
    label: String,
    /// Paper units per drawing unit.
    factor: f64,
    /// Whether `label` names a scale of the list.
    listed: bool,
}

/// The scale `text` asks for, as (name, paper per drawing unit, whether it is
/// one of `scales`): a name of the list, with or without its spaces (a space
/// ends the typed word), or a ratio such as `1:75`.
pub(super) fn read_scale(
    text: &str,
    scales: &[(String, f64)],
    sheet_unit: f64,
) -> Option<(String, f64, bool)> {
    let squeeze = |text: &str| text.split_whitespace().collect::<String>();
    let wanted = squeeze(text);
    if let Some((name, factor)) = scales
        .iter()
        .find(|(name, _)| squeeze(name).eq_ignore_ascii_case(&wanted))
    {
        return Some((name.clone(), *factor, true));
    }
    let (paper, drawing) = crate::scene::Scene::parse_scale_name_ratio(text)?;
    let factor = paper / drawing * sheet_unit;
    (factor.is_finite() && factor > 0.0).then(|| (text.trim().to_string(), factor, false))
}

/// What MVIEW started in model space carries.
struct FromModel {
    layouts: Vec<String>,
    /// The turn of the plan view the corners are picked in, in radians.
    twist: f64,
    /// The layout opened for the first time, without the viewport it gets then.
    first_open: bool,
}

pub struct MviewCommand {
    step: Step,
    first: Option<DVec3>,
    polygon: Vec<DVec3>,
    polygon_bulges: Vec<f64>,
    polygon_mode: PolygonMode,
    polygon_last_tangent: Option<Vec2>,
    view: Option<View>,
    views: Vec<View>,
    paper_bounds: ((f64, f64), (f64, f64)),
    original_layout: String,
    /// VPCLIP: the viewport being clipped (NULL until chosen) and whether it
    /// already has a boundary.
    clip: Option<(Handle, bool)>,
    picked: Option<EntityType>,
    /// VPCLIP arc mode: the arc option being answered.
    arc_sub: Sub,
    /// 2 / 3 / 4: the arrangement (a VPORTS code such as `3R`).
    tiles: &'static str,
    /// The scales a view can be placed at, as (name, paper per drawing unit).
    scales: Vec<(String, f64)>,
    /// Paper units in one drawing unit, for a typed `1:75`.
    sheet_unit: f64,
    /// `None`: the view fills half the printable area.
    scale: Option<ViewScale>,
    from_model: Option<FromModel>,
}

impl MviewCommand {
    pub fn new(
        original_layout: String,
        paper_bounds: ((f64, f64), (f64, f64)),
        views: Vec<View>,
    ) -> Self {
        Self {
            step: Step::RectangleFirst,
            first: None,
            polygon: Vec::new(),
            polygon_bulges: Vec::new(),
            polygon_mode: PolygonMode::Line,
            polygon_last_tangent: None,
            view: None,
            views,
            paper_bounds,
            original_layout,
            clip: None,
            picked: None,
            arc_sub: Sub::None,
            tiles: "",
            scales: Vec::new(),
            sheet_unit: 1.0,
            scale: None,
            from_model: None,
        }
    }

    /// Offer `scales` when a view is placed.
    pub fn with_scales(mut self, scales: Vec<(String, f64)>, sheet_unit: f64) -> Self {
        self.scales = scales;
        self.sheet_unit = sheet_unit;
        self
    }

    /// MVIEW started in model space, seen in plan and turned by `twist`.
    pub fn from_model(layouts: Vec<String>, twist: f64) -> Self {
        let mut command = Self::new("Model".to_string(), ((0.0, 0.0), (0.0, 0.0)), Vec::new());
        command.step = Step::DefineNewFirst;
        command.from_model = Some(FromModel {
            layouts,
            twist,
            first_open: false,
        });
        command
    }

    /// The rest of [`Self::from_model`] on the layout it opened: place `view`
    /// on the printable area `paper_bounds`, at the largest of `scales` that
    /// fits it there.
    pub fn place_from_model(
        view: View,
        paper_bounds: ((f64, f64), (f64, f64)),
        scales: Vec<(String, f64)>,
        sheet_unit: f64,
        first_open: bool,
    ) -> Self {
        let mut command = Self::from_model(Vec::new(), 0.0).with_scales(scales, sheet_unit);
        command.paper_bounds = paper_bounds;
        command.scale = command.fitting_scale(&view);
        command.view = Some(view);
        command.step = Step::PlaceView;
        if let Some(from_model) = &mut command.from_model {
            from_model.first_open = first_open;
        }
        command
    }

    /// The largest listed scale that shows all of `view` on the printable
    /// area, or the one that just fits it when every listed scale is too large.
    fn fitting_scale(&self, view: &View) -> Option<ViewScale> {
        let ((x0, y0), (x1, y1)) = self.paper_bounds;
        let just_fits = ((x1 - x0).abs() / view.width).min((y1 - y0).abs() / view.height);
        if !(just_fits.is_finite() && just_fits > 0.0) {
            return None;
        }
        let listed = self
            .scales
            .iter()
            .filter(|(_, factor)| *factor <= just_fits * (1.0 + 1e-9))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        Some(match listed {
            Some((name, factor)) => ViewScale {
                label: name.clone(),
                factor: *factor,
                listed: true,
            },
            None => ViewScale {
                label: format!("1:{:.0}", self.sheet_unit / just_fits),
                factor: just_fits,
                listed: false,
            },
        })
    }

    fn typed_scale(&self, text: &str) -> Option<ViewScale> {
        let (label, factor, listed) = read_scale(text, &self.scales, self.sheet_unit)?;
        Some(ViewScale {
            label,
            factor,
            listed,
        })
    }

    /// The model area between two corners of a box drawn square to the screen.
    fn picked_view(&self, first: DVec3, second: DVec3) -> Option<View> {
        let twist = self.from_model.as_ref().map_or(0.0, |from| from.twist);
        let span = DVec2::from_angle(twist).rotate(second.truncate() - first.truncate());
        if span.x.abs() < 1e-6 || span.y.abs() < 1e-6 {
            return None;
        }
        let mut view = View::new("");
        view.width = span.x.abs();
        view.height = span.y.abs();
        view.twist_angle = twist;
        let centre = (first + second) / 2.0;
        view.target = Vector3::new(centre.x, centre.y, centre.z);
        Some(view)
    }

    /// Open `layout` to place the picked area on it.
    fn place_on(&mut self, layout: String) -> CmdResult {
        match self.view.take() {
            Some(view) => CmdResult::Request(HostRequest::MviewPlaceOnLayout {
                layout,
                view: Box::new(view),
            }),
            None => CmdResult::Cancel,
        }
    }

    /// End a view placement: back to model space when MVIEW started there.
    fn stop_placing(&self) -> CmdResult {
        match &self.from_model {
            Some(from) => CmdResult::Request(HostRequest::MviewBackToModel {
                first_open: from.first_open,
            }),
            None => CmdResult::Cancel,
        }
    }

    /// MVIEW with the arrangement already chosen (VPORTS in a layout): asks
    /// for the area the viewports fill. `None` for an unknown code.
    pub fn with_tiles(
        original_layout: String,
        paper_bounds: ((f64, f64), (f64, f64)),
        code: &str,
    ) -> Option<Self> {
        let code = tile_code(code)?;
        let mut command = Self::new(original_layout, paper_bounds, Vec::new());
        command.tiles = code;
        command.step = Step::TileFirst;
        Some(command)
    }

    /// The viewports of the chosen arrangement filling the rectangle `a`–`b`,
    /// edge to edge.
    fn tiled_viewports(&self, a: DVec3, b: DVec3) -> Option<CmdResult> {
        let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
        let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
        let at = |u: f64, v: f64| DVec3::new(x0 + (x1 - x0) * u, y0 + (y1 - y0) * v, a.z);
        let viewports: Vec<EntityType> = tile_fractions(self.tiles)
            .iter()
            .filter_map(|&(u0, v0, u1, v1)| {
                Self::viewport_from_corners(at(u0, v0), at(u1, v1))
            })
            .map(|viewport| EntityType::Viewport(Box::new(viewport)))
            .collect();
        (!viewports.is_empty()).then_some(CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(viewports)))
    }

    fn fit_tiles(&self) -> Option<CmdResult> {
        let ((x0, y0), (x1, y1)) = self.paper_bounds;
        self.tiled_viewports(DVec3::new(x0, y0, 0.0), DVec3::new(x1, y1, 0.0))
    }

    /// VPCLIP asking for the viewport.
    pub fn vpclip_select() -> Self {
        let mut command = Self::new(String::new(), ((0.0, 0.0), (0.0, 0.0)), Vec::new());
        command.clip = Some((Handle::NULL, false));
        command.step = Step::ClipSelect;
        command
    }

    /// VPCLIP on a chosen viewport.
    pub fn vpclip(viewport: Handle, clipped: bool) -> Self {
        let mut command = Self::vpclip_select();
        command.clip = Some((viewport, clipped));
        command.step = Step::ClipChoice;
        command
    }

    fn clip_target(&self) -> Handle {
        self.clip.map_or(Handle::NULL, |(handle, _)| handle)
    }

    /// VPCLIP: an arc segment from the last vertex to `e`.
    fn push_arc(&mut self, e: DVec2, bulge: f64) -> CmdResult {
        let Some(last) = self.polygon.last().copied() else {
            return CmdResult::NeedPoint;
        };
        let end = DVec3::new(e.x, e.y, last.z);
        let index = self.polygon.len() - 1;
        self.polygon_bulges[index] = bulge;
        self.polygon_last_tangent = seg_exit_tangent(last, end, bulge);
        self.arc_sub = Sub::None;
        self.polygon.push(end);
        self.polygon_bulges.push(0.0);
        CmdResult::NeedPoint
    }

    fn last2(&self) -> Option<DVec2> {
        self.polygon.last().map(|p| DVec2::new(p.x, p.y))
    }

    /// What an arc option step made of an input.
    fn arc_step(&mut self, step: ArcStep) -> CmdResult {
        match step {
            ArcStep::Next(sub) => {
                self.arc_sub = sub;
                CmdResult::NeedPoint
            }
            ArcStep::Arc(e, bulge) => self.push_arc(e, bulge),
        }
    }

    /// VPCLIP arc option answered with a point.
    fn arc_point(&mut self, pt: DVec3) -> CmdResult {
        let Some(a) = self.last2() else {
            return CmdResult::NeedPoint;
        };
        match self
            .arc_sub
            .arc_point(DVec2::new(pt.x, pt.y), a, self.polygon_last_tangent)
        {
            Some(step) => self.arc_step(step),
            None => CmdResult::NeedPoint,
        }
    }

    /// VPCLIP CLose in arc mode: a tangent arc back to the start.
    fn close_with_arc(&mut self) -> CmdResult {
        let (Some(last), Some(first)) =
            (self.polygon.last().copied(), self.polygon.first().copied())
        else {
            return CmdResult::NeedPoint;
        };
        let tangent = self.polygon_last_tangent.map_or(DVec2::X, |t| t.as_dvec2());
        let index = self.polygon.len() - 1;
        self.polygon_bulges[index] = compute_bulge(
            DVec2::new(last.x, last.y),
            tangent,
            DVec2::new(first.x, first.y),
        );
        self.finish_polygon()
    }

    /// Direction of the last segment, degrees: the chord direction default.
    fn tangent_degrees(&self) -> f64 {
        let t = self.polygon_last_tangent.map_or(DVec2::X, |t| t.as_dvec2());
        t.y.atan2(t.x).to_degrees().rem_euclid(360.0)
    }

    /// VPCLIP chord direction (degrees) for the arc option being answered.
    fn arc_chord(&mut self, degrees: f64) -> Option<CmdResult> {
        let a = self.last2()?;
        let step = self
            .arc_sub
            .arc_chord(degrees, a, self.polygon_last_tangent)?;
        Some(self.arc_step(step))
    }

    fn chord_step(&self) -> bool {
        self.arc_sub.is_chord_step()
    }

    fn arc_prompt(&self) -> Option<String> {
        self.arc_sub.arc_prompt(self.polygon_last_tangent)
    }

    fn clip_text(&mut self, upper: &str) -> Option<CmdResult> {
        if self.step == Step::Polygon && self.arc_sub != Sub::None {
            let a = self.last2()?;
            let step = self.arc_sub.arc_text(upper, a, self.polygon_last_tangent)?;
            return Some(self.arc_step(step));
        }
        match self.step {
            Step::ClipChoice => match upper {
                "" | "P" | "POLYGONAL" => {
                    self.step = Step::Polygon;
                    Some(CmdResult::NeedPoint)
                }
                "D" | "DELETE" if self.clip.is_some_and(|(_, clipped)| clipped) => {
                    Some(CmdResult::Edit(DocumentEdit::MviewCreateClipped {
                        boundary: None,
                        boundary_handle: Handle::NULL,
                        target: self.clip_target(),
                    }))
                }
                _ => None,
            },
            Step::ClipLength => {
                let length = crate::entities::common::parse_typed_length(upper)?;
                let last = *self.polygon.last()?;
                let direction = self.polygon_last_tangent.map_or(DVec2::X, |t| t.as_dvec2());
                self.step = Step::Polygon;
                Some(self.on_point(last + DVec3::new(direction.x, direction.y, 0.0) * length))
            }
            Step::Polygon if self.polygon_mode == PolygonMode::Arc => match upper {
                "CL" | "CLOSE" if self.polygon.len() >= 2 => Some(self.close_with_arc()),
                _ if Sub::arc_option(upper).is_some() => {
                    self.arc_sub = Sub::arc_option(upper)?;
                    Some(CmdResult::NeedPoint)
                }
                "L" | "LINE" => {
                    self.polygon_mode = PolygonMode::Line;
                    Some(CmdResult::NeedPoint)
                }
                "U" | "UNDO" if !self.polygon.is_empty() => Some(self.undo_polygon()),
                _ => None,
            },
            Step::Polygon => match upper {
                "A" | "ARC" if !self.polygon.is_empty() => {
                    self.polygon_mode = PolygonMode::Arc;
                    Some(CmdResult::NeedPoint)
                }
                "C" | "CLOSE" if self.polygon.len() >= 3 => Some(self.finish_polygon()),
                "L" | "LENGTH" if !self.polygon.is_empty() => {
                    self.step = Step::ClipLength;
                    Some(CmdResult::NeedPoint)
                }
                "U" | "UNDO" if !self.polygon.is_empty() => Some(self.undo_polygon()),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn viewport_from_corners(a: DVec3, b: DVec3) -> Option<Viewport> {
        let width = (b.x - a.x).abs();
        let height = (b.y - a.y).abs();
        if width < 1e-6 || height < 1e-6 {
            return None;
        }
        let mut viewport = Viewport::new();
        viewport.center = Vector3::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0, a.z);
        viewport.width = width;
        viewport.height = height;
        viewport.id = 2;
        ocs_model::entities::layout_sheet::show_ucs_icon_at_origin(&mut viewport);
        Some(viewport)
    }

    /// Placing a view with scales to choose from.
    fn scale_step(&self) -> bool {
        self.step == Step::PlaceView && !self.scales.is_empty()
    }

    fn fit_viewport(&self) -> Option<Viewport> {
        let ((x0, y0), (x1, y1)) = self.paper_bounds;
        Self::viewport_from_corners(DVec3::new(x0, y0, 0.0), DVec3::new(x1, y1, 0.0))
    }

    fn placed_viewport(&self, center: DVec3) -> Option<Viewport> {
        let view = self.view.as_ref()?;
        let source_width = view.width.abs().max(1e-6);
        let source_height = view.height.abs().max(1e-6);
        let ((x0, y0), (x1, y1)) = self.paper_bounds;
        let max_width = ((x1 - x0).abs() * 0.5).max(1e-6);
        let max_height = ((y1 - y0).abs() * 0.5).max(1e-6);
        let aspect = source_width / source_height;
        let (width, height) = if let Some(scale) = &self.scale {
            (source_width * scale.factor, source_height * scale.factor)
        } else if max_width / max_height > aspect {
            (max_height * aspect, max_height)
        } else {
            (max_width, max_width / aspect)
        };

        let mut viewport = Viewport::new();
        viewport.center = Vector3::new(center.x, center.y, center.z);
        viewport.width = width;
        viewport.height = height;
        viewport.id = 2;
        viewport.view_target = view.target;
        viewport.view_direction = view.direction;
        viewport.view_height = source_height;
        viewport.custom_scale = height / source_height;
        viewport.lens_length = view.lens_length;
        viewport.twist_angle = view.twist_angle;
        viewport.status.perspective = view.perspective;
        ocs_model::entities::layout_sheet::show_ucs_icon_at_origin(&mut viewport);
        Some(viewport)
    }

    fn polygon_boundary(&self) -> Option<EntityType> {
        if self.polygon.len() < 3 {
            return None;
        }
        let mut polyline = LwPolyline::new();
        polyline.is_closed = true;
        polyline.elevation = self.polygon[0].z;
        polyline.vertices = self
            .polygon
            .iter()
            .zip(self.polygon_bulges.iter())
            .map(|(point, bulge)| {
                let mut vertex = LwVertex::new(Vector2::new(point.x, point.y));
                vertex.bulge = *bulge;
                vertex
            })
            .collect();
        Some(EntityType::LwPolyline(polyline))
    }

    fn finish_polygon(&self) -> CmdResult {
        match self.polygon_boundary() {
            Some(boundary) => CmdResult::Edit(DocumentEdit::MviewCreateClipped {
                boundary: Some(boundary),
                boundary_handle: Handle::NULL,
                target: self.clip_target(),
            }),
            None => CmdResult::Cancel,
        }
    }

    fn undo_polygon(&mut self) -> CmdResult {
        self.polygon.pop();
        self.polygon_bulges.pop();
        let count = self.polygon.len();
        self.polygon_last_tangent = if count >= 2 {
            seg_exit_tangent(
                self.polygon[count - 2],
                self.polygon[count - 1],
                self.polygon_bulges[count - 2],
            )
        } else {
            None
        };
        CmdResult::NeedPoint
    }

    fn polygon_preview(&self, cursor: DVec3) -> Option<WireModel> {
        let last = self.polygon.last()?.as_vec3();
        let mut points: Vec<[f32; 3]> = Vec::new();

        for index in 0..self.polygon.len().saturating_sub(1) {
            let start = self.polygon[index].as_vec3();
            let end = self.polygon[index + 1].as_vec3();
            let bulge = self.polygon_bulges[index];
            if bulge.abs() < 1e-10 {
                if points.is_empty() {
                    points.push([start.x, start.y, start.z]);
                }
                points.push([end.x, end.y, end.z]);
            } else {
                let sampled = arc_sample_points(start, bulge, end, 16);
                if points.is_empty() {
                    points.extend_from_slice(&sampled);
                } else {
                    points.extend_from_slice(&sampled[1..]);
                }
            }
        }

        let cursor = cursor.as_vec3();
        match self.polygon_mode {
            PolygonMode::Line => {
                if points.is_empty() {
                    points.push([last.x, last.y, last.z]);
                }
                points.push([cursor.x, cursor.y, cursor.z]);
            }
            PolygonMode::Arc => {
                let tangent = self
                    .polygon_last_tangent
                    .map(|value| value.as_dvec2())
                    .unwrap_or(DVec2::new(1.0, 0.0));
                let bulge = compute_bulge(
                    DVec2::new(last.x as f64, last.y as f64),
                    tangent,
                    DVec2::new(cursor.x as f64, cursor.y as f64),
                );
                let sampled = arc_sample_points(last, bulge, cursor, 16);
                if points.is_empty() {
                    points.extend_from_slice(&sampled);
                } else {
                    points.extend_from_slice(&sampled[1..]);
                }
            }
        }

        Some(WireModel::solid(
            "mview_preview".to_string(),
            points,
            WireModel::CYAN,
            false,
        ))
    }

    fn select_view(&mut self, name: &str) -> Option<CmdResult> {
        let view = self
            .views
            .iter()
            .find(|view| view.name.eq_ignore_ascii_case(name.trim()))?
            .clone();
        self.view = Some(view);
        self.step = Step::PlaceView;
        Some(CmdResult::NeedPoint)
    }

    fn preview(points: Vec<DVec3>) -> Option<WireModel> {
        if points.len() < 2 {
            return None;
        }
        Some(WireModel::solid_f64(
            "mview_preview".to_string(),
            points
                .iter()
                .map(|point| [point.x, point.y, point.z])
                .collect(),
            WireModel::CYAN,
            false,
        ))
    }
}

impl CadCommand for MviewCommand {
    fn name(&self) -> &'static str {
        if self.clip.is_some() {
            "VPCLIP"
        } else {
            "MVIEW"
        }
    }

    fn prompt(&self) -> String {
        if self.clip.is_some() && self.step == Step::Polygon {
            if let Some(prompt) = self.arc_prompt() {
                return prompt;
            }
        }
        if self.clip.is_some() {
            return t!(match self.step {
                Step::ClipSelect => "Select viewport to clip:",
                Step::ClipChoice => "Select clipping object or [Polygonal] <Polygonal>:",
                Step::ClipLength => "Specify length of line:",
                Step::Polygon if self.polygon.is_empty() => "Specify start point:",
                Step::Polygon if self.polygon_mode == PolygonMode::Arc => {
                    "Enter an arc boundary option\n[Angle/CEnter/CLose/Direction/Line/Radius/Second pt/Undo/Endpoint of arc] <Endpoint>:"
                }
                Step::Polygon if self.polygon.len() < 3 => "Specify next point or [Arc/Length/Undo]:",
                _ => "Specify next point or [Arc/Close/Length/Undo]:",
            })
            .into_owned();
        }
        match self.step {
            Step::RectangleFirst => {
                t!("MVIEW  Specify corner of viewport or [Polygonal/Object/Fit/Insert view/2/3/4]:")
                    .into_owned()
            }
            Step::RectangleSecond => t!("MVIEW  Specify opposite corner:").into_owned(),
            Step::Polygon if self.polygon.is_empty() => {
                t!("MVIEW Polygonal  Specify start point:").into_owned()
            }
            Step::Polygon => {
                let mode = match self.polygon_mode {
                    PolygonMode::Line => t!("Line"),
                    PolygonMode::Arc => t!("Arc"),
                };
                t!(
                    "MVIEW Polygonal [%{mode}]  Specify next point or [Arc/Line/Close/Undo] (%{count} points):",
                    mode = mode,
                    count = self.polygon.len()
                )
                .into_owned()
            }
            Step::Object => {
                t!("MVIEW Object  Select a circle, full ellipse, or closed polyline:").into_owned()
            }
            Step::ChooseView if self.views.is_empty() => {
                t!("MVIEW Insert view  No named views; choose [New]:").into_owned()
            }
            Step::ChooseView => t!("MVIEW Insert view  Choose a named view or [New]:").into_owned(),
            Step::DefineNewFirst => {
                t!("MVIEW New view  Specify first model-space corner:").into_owned()
            }
            Step::DefineNewSecond => {
                t!("MVIEW New view  Specify opposite model-space corner:").into_owned()
            }
            Step::ChooseLayout => {
                let layouts = self.from_model.as_ref().map(|from| from.layouts.as_slice());
                t!(
                    "MVIEW  Enter layout name <%{layout}>:",
                    layout = layouts.and_then(|names| names.first()).cloned().unwrap_or_default()
                )
                .into_owned()
            }
            Step::PlaceView => match &self.scale {
                Some(scale) => t!(
                    "MVIEW  Specify placement point or enter a scale <%{scale}>:",
                    scale = scale.label.clone()
                )
                .into_owned(),
                None => t!("MVIEW Insert view  Specify placement point:").into_owned(),
            },
            Step::TileArrangement(2) => {
                t!("MVIEW  Enter viewport arrangement [Horizontal/Vertical] <Vertical>:")
                    .into_owned()
            }
            Step::TileArrangement(_) => t!(
                "MVIEW  Enter viewport arrangement [Horizontal/Vertical/Above/Below/Left/Right] <Right>:"
            )
            .into_owned(),
            Step::TileFirst => t!("MVIEW  Specify first corner or [Fit] <Fit>:").into_owned(),
            Step::TileSecond => t!("MVIEW  Specify opposite corner:").into_owned(),
            Step::ClipSelect | Step::ClipChoice | Step::ClipLength => String::new(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.clip.is_some() {
            return match self.step {
                Step::ClipChoice => vec![CmdOption::new("Polygonal", "P")],
                Step::Polygon if self.arc_sub != Sub::None => self.arc_sub.arc_options(),
                Step::Polygon if self.polygon_mode == PolygonMode::Arc => vec![
                    CmdOption::new("Angle", "A"),
                    CmdOption::new("CEnter", "CE"),
                    CmdOption::new("CLose", "CL"),
                    CmdOption::new("Direction", "D"),
                    CmdOption::new("Line", "L"),
                    CmdOption::new("Radius", "R"),
                    CmdOption::new("Second pt", "S"),
                    CmdOption::new("Undo", "U"),
                ],
                Step::Polygon if !self.polygon.is_empty() => {
                    let mut options = vec![CmdOption::new("Arc", "A")];
                    if self.polygon.len() >= 3 {
                        options.push(CmdOption::new("Close", "C"));
                    }
                    options.push(CmdOption::new("Length", "L"));
                    options.push(CmdOption::new("Undo", "U"));
                    options
                }
                _ => Vec::new(),
            };
        }
        match self.step {
            Step::RectangleFirst => vec![
                CmdOption::new(t!("Polygonal").as_ref(), "POLYGONAL"),
                CmdOption::new(t!("Object").as_ref(), "OBJECT"),
                CmdOption::new(t!("Fit").as_ref(), "FIT"),
                CmdOption::new(t!("Insert view").as_ref(), "INSERT"),
                CmdOption::new("2", "2"),
                CmdOption::new("3", "3"),
                CmdOption::new("4", "4"),
            ],
            Step::TileArrangement(count) => {
                let mut options = vec![
                    CmdOption::new(t!("Horizontal").as_ref(), "HORIZONTAL"),
                    CmdOption::new(t!("Vertical").as_ref(), "VERTICAL"),
                ];
                if count == 3 {
                    options.extend([
                        CmdOption::new(t!("Above").as_ref(), "ABOVE"),
                        CmdOption::new(t!("Below").as_ref(), "BELOW"),
                        CmdOption::new(t!("Left").as_ref(), "LEFT"),
                        CmdOption::new(t!("Right").as_ref(), "RIGHT"),
                    ]);
                }
                options
            }
            Step::TileFirst => vec![CmdOption::new(t!("Fit").as_ref(), "FIT")],
            Step::Polygon if !self.polygon.is_empty() => vec![
                CmdOption::new(t!("Arc").as_ref(), "ARC"),
                CmdOption::new(t!("Line").as_ref(), "LINE"),
                CmdOption::new(t!("Close").as_ref(), "CLOSE"),
                CmdOption::new(t!("Undo").as_ref(), "UNDO"),
                CmdOption::enter(t!("Done").as_ref()),
            ],
            Step::ChooseView => {
                let mut options = vec![CmdOption::new(t!("New").as_ref(), "NEW")];
                options.extend(
                    self.views
                        .iter()
                        .map(|view| CmdOption::new(&view.name, &view.name)),
                );
                options
            }
            Step::ChooseLayout => self
                .from_model
                .iter()
                .flat_map(|from| &from.layouts)
                .map(|name| CmdOption::new(name, name))
                .collect(),
            Step::PlaceView => self
                .scales
                .iter()
                .map(|(name, _)| CmdOption::new(name, name))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            Step::RectangleFirst => {
                self.first = Some(pt);
                self.step = Step::RectangleSecond;
                CmdResult::NeedPoint
            }
            Step::RectangleSecond => match self
                .first
                .and_then(|first| Self::viewport_from_corners(first, pt))
            {
                Some(viewport) => CmdResult::Edit(DocumentEdit::MviewCreate {
                    viewport,
                    preserve_view: false,
                }),
                None => CmdResult::NeedPoint,
            },
            Step::Polygon if self.arc_sub != Sub::None => self.arc_point(pt),
            Step::Polygon => {
                if let Some(last) = self.polygon.last().copied() {
                    let last_index = self.polygon.len() - 1;
                    let bulge = match self.polygon_mode {
                        PolygonMode::Line => {
                            let direction = DVec2::new(pt.x - last.x, pt.y - last.y);
                            if direction.length_squared() > 1e-10 {
                                self.polygon_last_tangent = Some(direction.normalize().as_vec2());
                            }
                            0.0
                        }
                        PolygonMode::Arc => {
                            let tangent = self
                                .polygon_last_tangent
                                .map(|value| value.as_dvec2())
                                .unwrap_or(DVec2::new(1.0, 0.0));
                            let bulge = compute_bulge(
                                DVec2::new(last.x, last.y),
                                tangent,
                                DVec2::new(pt.x, pt.y),
                            );
                            update_tangent_after_arc(&mut self.polygon_last_tangent, bulge);
                            bulge
                        }
                    };
                    self.polygon_bulges[last_index] = bulge;
                }

                if let Some(first) = self.polygon.first() {
                    let distance_squared = (pt.x - first.x).powi(2) + (pt.y - first.y).powi(2);
                    if self.polygon.len() >= 3 && distance_squared < 1e-12 {
                        return self.finish_polygon();
                    }
                }

                self.polygon.push(pt);
                self.polygon_bulges.push(0.0);
                CmdResult::NeedPoint
            }
            Step::DefineNewFirst => {
                self.first = Some(pt);
                self.step = Step::DefineNewSecond;
                CmdResult::NeedPoint
            }
            Step::DefineNewSecond => {
                let Some(first) = self.first else {
                    return CmdResult::NeedPoint;
                };
                let Some(view) = self.picked_view(first, pt) else {
                    return CmdResult::NeedPoint;
                };
                self.view = Some(view);
                if let Some(from) = &self.from_model {
                    if let [only] = from.layouts.as_slice() {
                        let only = only.clone();
                        return self.place_on(only);
                    }
                    self.step = Step::ChooseLayout;
                    return CmdResult::NeedPoint;
                }
                self.step = Step::PlaceView;
                CmdResult::Request(HostRequest::MviewSwitchLayout(self.original_layout.clone()))
            }
            Step::PlaceView => match self.placed_viewport(pt) {
                Some(viewport) => match &self.scale {
                    Some(scale) => CmdResult::Edit(DocumentEdit::MviewPlace {
                        viewport,
                        scale: scale.listed.then(|| scale.label.clone()),
                        lock: self.from_model.is_some(),
                    }),
                    None => CmdResult::Edit(DocumentEdit::MviewCreate {
                        viewport,
                        preserve_view: true,
                    }),
                },
                None => CmdResult::Cancel,
            },
            Step::TileFirst => {
                self.first = Some(pt);
                self.step = Step::TileSecond;
                CmdResult::NeedPoint
            }
            Step::TileSecond => self
                .first
                .and_then(|first| self.tiled_viewports(first, pt))
                .unwrap_or(CmdResult::NeedPoint),
            Step::Object
            | Step::ChooseView
            | Step::ChooseLayout
            | Step::ClipSelect
            | Step::ClipChoice
            | Step::TileArrangement(_) => CmdResult::NeedPoint,
            Step::ClipLength => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            // The chord direction defaults to the last segment's direction.
            Step::Polygon if self.chord_step() => {
                let degrees = self.tangent_degrees();
                self.arc_chord(degrees).unwrap_or(CmdResult::NeedPoint)
            }
            Step::ClipChoice => {
                self.step = Step::Polygon;
                CmdResult::NeedPoint
            }
            Step::Polygon if self.polygon.len() >= 3 => self.finish_polygon(),
            Step::ChooseLayout => {
                let first = self
                    .from_model
                    .as_ref()
                    .and_then(|from| from.layouts.first());
                match first.cloned() {
                    Some(layout) => self.place_on(layout),
                    None => CmdResult::Cancel,
                }
            }
            Step::PlaceView => self.stop_placing(),
            Step::DefineNewFirst | Step::DefineNewSecond if self.from_model.is_some() => {
                CmdResult::Cancel
            }
            Step::DefineNewFirst | Step::DefineNewSecond => {
                CmdResult::Request(HostRequest::MviewCancelToLayout(self.original_layout.clone()))
            }
            Step::TileArrangement(count) => {
                self.tiles = if count == 2 { "2V" } else { "3R" };
                self.step = Step::TileFirst;
                CmdResult::NeedPoint
            }
            Step::TileFirst => self.fit_tiles().unwrap_or(CmdResult::Cancel),
            _ => CmdResult::Cancel,
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        match self.step {
            Step::PlaceView => self.stop_placing(),
            Step::DefineNewFirst | Step::DefineNewSecond if self.from_model.is_some() => {
                CmdResult::Cancel
            }
            Step::DefineNewFirst | Step::DefineNewSecond => {
                CmdResult::Request(HostRequest::MviewCancelToLayout(self.original_layout.clone()))
            }
            _ => CmdResult::Cancel,
        }
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(
            self.step,
            Step::Object | Step::ClipSelect | Step::ClipChoice
        )
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        if self.step == Step::ClipSelect {
            return match self.picked.take() {
                Some(EntityType::Viewport(vp)) if vp.id != 1 => {
                    self.clip = Some((handle, crate::entities::viewport::is_clipped(&vp)));
                    self.step = Step::ClipChoice;
                    CmdResult::NeedPoint
                }
                _ => {
                    CmdResult::ReportError(t!("Object selected was not a viewport.").into_owned())
                }
            };
        }
        CmdResult::Edit(DocumentEdit::MviewCreateClipped {
            boundary: None,
            boundary_handle: handle,
            target: self.clip_target(),
        })
    }

    fn input_kind(&self) -> InputKind {
        if self.step == Step::ClipLength
            || (self.step == Step::Polygon && (self.arc_sub.is_scalar() || self.chord_step()))
        {
            InputKind::FreeText
        } else if matches!(self.step, Step::ChooseView | Step::ChooseLayout) {
            InputKind::FreeText
        } else if matches!(self.step, Step::TileArrangement(_)) {
            InputKind::SingleToken
        } else if self.step == Step::RectangleFirst
            || self.step == Step::TileFirst
            || self.step == Step::ClipChoice
            || self.scale_step()
            || (self.step == Step::Polygon && !self.polygon.is_empty())
        {
            InputKind::SingleToken
        } else {
            InputKind::Point
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        self.step == Step::RectangleFirst
            || self.step == Step::TileFirst
            || self.step == Step::ClipChoice
            || self.scale_step()
            || (self.step == Step::Polygon && !self.polygon.is_empty())
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let keyword = text.trim();
        let upper = keyword.to_ascii_uppercase();
        if self.clip.is_some() {
            return self.clip_text(&upper);
        }
        match self.step {
            Step::RectangleFirst => match upper.as_str() {
                "P" | "POLYGONAL" => {
                    self.step = Step::Polygon;
                    Some(CmdResult::NeedPoint)
                }
                "O" | "OBJECT" => {
                    self.step = Step::Object;
                    Some(CmdResult::NeedPoint)
                }
                "F" | "FIT" => self.fit_viewport().map(|viewport| CmdResult::Edit(DocumentEdit::MviewCreate {
                    viewport,
                    preserve_view: false,
                })),
                "I" | "INSERT" | "INSERTVIEW" | "INSERT VIEW" => {
                    self.step = Step::ChooseView;
                    Some(CmdResult::NeedPoint)
                }
                "2" | "3" => {
                    self.step = Step::TileArrangement(if upper == "2" { 2 } else { 3 });
                    Some(CmdResult::NeedPoint)
                }
                "4" => {
                    self.tiles = "4";
                    self.step = Step::TileFirst;
                    Some(CmdResult::NeedPoint)
                }
                _ => None,
            },
            Step::TileArrangement(count) => {
                let side = match upper.as_str() {
                    "H" | "HORIZONTAL" => "H",
                    "V" | "VERTICAL" => "V",
                    "A" | "ABOVE" if count == 3 => "A",
                    "B" | "BELOW" if count == 3 => "B",
                    "L" | "LEFT" if count == 3 => "L",
                    "R" | "RIGHT" if count == 3 => "R",
                    _ => return None,
                };
                self.tiles = tile_code(&format!("{count}{side}"))?;
                self.step = Step::TileFirst;
                Some(CmdResult::NeedPoint)
            }
            Step::TileFirst => match upper.as_str() {
                "F" | "FIT" => self.fit_tiles(),
                _ => None,
            },
            Step::Polygon => match upper.as_str() {
                "A" | "ARC" if !self.polygon.is_empty() => {
                    self.polygon_mode = PolygonMode::Arc;
                    Some(CmdResult::NeedPoint)
                }
                "L" | "LINE" if !self.polygon.is_empty() => {
                    self.polygon_mode = PolygonMode::Line;
                    Some(CmdResult::NeedPoint)
                }
                "C" | "CLOSE" if self.polygon.len() >= 3 => Some(self.finish_polygon()),
                "U" | "UNDO" if !self.polygon.is_empty() => Some(self.undo_polygon()),
                _ => None,
            },
            Step::ChooseView => {
                if matches!(upper.as_str(), "N" | "NEW") {
                    self.first = None;
                    self.step = Step::DefineNewFirst;
                    Some(CmdResult::Request(HostRequest::MviewSwitchLayout("Model".to_string())))
                } else {
                    self.select_view(keyword)
                }
            }
            Step::ChooseLayout => {
                let layouts = self.from_model.as_ref().map(|from| from.layouts.as_slice());
                let chosen = layouts
                    .unwrap_or_default()
                    .iter()
                    .find(|name| name.eq_ignore_ascii_case(keyword))
                    .cloned();
                Some(match chosen {
                    Some(layout) => self.place_on(layout),
                    None => CmdResult::ReportError(
                        crate::tf!("Layout '{}' does not exist", keyword).into_owned(),
                    ),
                })
            }
            Step::PlaceView if self.scale_step() => {
                self.scale = Some(self.typed_scale(keyword)?);
                Some(CmdResult::NeedPoint)
            }
            _ => None,
        }
    }

    fn on_undo_step(&mut self) -> Option<CmdResult> {
        if self.clip.is_some() && self.step == Step::ClipLength {
            self.step = Step::Polygon;
            return Some(CmdResult::NeedPoint);
        }
        if self.arc_sub != Sub::None {
            self.arc_sub = Sub::None;
            return Some(CmdResult::NeedPoint);
        }
        if self.step == Step::Polygon && !self.polygon.is_empty() {
            Some(self.undo_polygon())
        } else {
            None
        }
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match self.step {
            Step::RectangleSecond => {
                let first = self.first?;
                Self::preview(vec![
                    first,
                    DVec3::new(pt.x, first.y, first.z),
                    DVec3::new(pt.x, pt.y, first.z),
                    DVec3::new(first.x, pt.y, first.z),
                    first,
                ])
            }
            Step::Polygon => self.polygon_preview(pt),
            Step::TileSecond => {
                let first = self.first?;
                let (x0, x1) = (first.x.min(pt.x), first.x.max(pt.x));
                let (y0, y1) = (first.y.min(pt.y), first.y.max(pt.y));
                let at = |u: f64, v: f64| {
                    DVec3::new(x0 + (x1 - x0) * u, y0 + (y1 - y0) * v, first.z)
                };
                // One closed loop per viewport, NaN between them.
                let mut points = Vec::new();
                for &(u0, v0, u1, v1) in tile_fractions(self.tiles) {
                    if !points.is_empty() {
                        points.push([f64::NAN; 3]);
                    }
                    for p in [at(u0, v0), at(u1, v0), at(u1, v1), at(u0, v1), at(u0, v0)] {
                        points.push([p.x, p.y, p.z]);
                    }
                }
                Some(WireModel::solid_f64(
                    "mview_preview".to_string(),
                    points,
                    WireModel::CYAN,
                    false,
                ))
            }
            Step::PlaceView => {
                let viewport = self.placed_viewport(pt)?;
                let half_width = viewport.width / 2.0;
                let half_height = viewport.height / 2.0;
                Self::preview(vec![
                    DVec3::new(pt.x - half_width, pt.y - half_height, pt.z),
                    DVec3::new(pt.x + half_width, pt.y - half_height, pt.z),
                    DVec3::new(pt.x + half_width, pt.y + half_height, pt.z),
                    DVec3::new(pt.x - half_width, pt.y + half_height, pt.z),
                    DVec3::new(pt.x - half_width, pt.y - half_height, pt.z),
                ])
            }
            _ => None,
        }
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn drag_selection(&self) -> Option<&dyn crate::command::DragSelection> {
        Some(self)
    }

    fn drag_selection_mut(&mut self) -> Option<&mut dyn crate::command::DragSelection> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::EntityPickOptions for MviewCommand {
    fn entity_pick_accepts_last(&self) -> bool {
        self.step == Step::Object
    }
}

impl crate::command::PickInjection for MviewCommand {
    fn inject_before_entity_pick(&self) -> bool {
        self.clip.is_some()
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(entity);
    }
}

impl crate::command::DragSelection for MviewCommand {
    fn window_corner_pick(&self) -> bool {
        matches!(
            self.step,
            Step::RectangleSecond | Step::DefineNewSecond | Step::TileSecond
        )
    }
    fn window_first_corner(&self) -> Option<DVec3> {
        self.window_corner_pick().then_some(self.first).flatten()
    }
}

/// The arrangement codes VPORTS and MVIEW 2/3/4 know, in their canonical
/// spelling.
fn tile_code(code: &str) -> Option<&'static str> {
    Some(match code.to_ascii_uppercase().as_str() {
        "SINGLE" | "SI" | "1" => "SINGLE",
        "2H" => "2H",
        "2V" | "2" => "2V",
        "3R" | "3" => "3R",
        "3L" => "3L",
        "3A" => "3A",
        "3B" => "3B",
        "3H" => "3H",
        "3V" => "3V",
        "4" => "4",
        _ => return None,
    })
}

/// The viewports of an arrangement as (u0, v0, u1, v1) fractions of the area,
/// v up. Horizontal stacks them, Vertical sets them side by side; a
/// three-viewport side names where the large one goes.
fn tile_fractions(code: &str) -> &'static [(f64, f64, f64, f64)] {
    const T: f64 = 1.0 / 3.0;
    const U: f64 = 2.0 / 3.0;
    match code {
        "2H" => &[(0.0, 0.5, 1.0, 1.0), (0.0, 0.0, 1.0, 0.5)],
        "2V" => &[(0.0, 0.0, 0.5, 1.0), (0.5, 0.0, 1.0, 1.0)],
        "3R" => &[(0.0, 0.5, 0.5, 1.0), (0.0, 0.0, 0.5, 0.5), (0.5, 0.0, 1.0, 1.0)],
        "3L" => &[(0.0, 0.0, 0.5, 1.0), (0.5, 0.5, 1.0, 1.0), (0.5, 0.0, 1.0, 0.5)],
        "3A" => &[(0.0, 0.5, 1.0, 1.0), (0.0, 0.0, 0.5, 0.5), (0.5, 0.0, 1.0, 0.5)],
        "3B" => &[(0.0, 0.5, 0.5, 1.0), (0.5, 0.5, 1.0, 1.0), (0.0, 0.0, 1.0, 0.5)],
        "3H" => &[(0.0, U, 1.0, 1.0), (0.0, T, 1.0, U), (0.0, 0.0, 1.0, T)],
        "3V" => &[(0.0, 0.0, T, 1.0), (T, 0.0, U, 1.0), (U, 0.0, 1.0, 1.0)],
        "4" => &[
            (0.0, 0.5, 0.5, 1.0),
            (0.5, 0.5, 1.0, 1.0),
            (0.0, 0.0, 0.5, 0.5),
            (0.5, 0.0, 1.0, 0.5),
        ],
        _ => &[(0.0, 0.0, 1.0, 1.0)],
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["MVIEW", "VPCLIP"]
}); // MviewCommand
