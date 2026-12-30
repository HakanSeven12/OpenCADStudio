// PEDIT edits polylines and polygon meshes.

use document::entities::LwVertex;
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};
use glam::DVec3;
use rustc_hash::FxHashMap as HashMap;

use crate::command::{CadCommand, CmdResult};
use crate::scene::model::wire_model::WireModel;
use crate::t;

const TAU: f64 = std::f64::consts::TAU;
pub use ocs_geom::space::endpoint_join::JoinType;
pub use crate::entities::polyline::{defining_vertices, fit_entity, spline_entity};
use crate::entities::polyline::{
    decurve_polyline3d, edit_polyline3d_controls, polyline3d_control_vertex_count,
    polyline3d_controls, spline_polyline3d,
};
pub use crate::command::requests::PeditOp;
use crate::command::result::DocumentEdit;
ocs_base::per_thread! {
    static JOIN_TYPE: std::sync::Mutex<JoinType> = std::sync::Mutex::new(JoinType::Extend);
}
ocs_base::per_thread! {
    static JOIN_FUZZ: std::sync::Mutex<f64> = std::sync::Mutex::new(0.0);
}

/// What PEDIT knows about a pickable entity, captured at dispatch.
#[derive(Clone, Copy)]
pub struct PeditTarget {
    /// LwPolyline / Polyline2D — a valid edit target.
    pub is_poly: bool,
    /// Line / Arc — offered for conversion on pick.
    pub convertible: bool,
    /// M/N size for a legacy polygon mesh; absent for ordinary polylines.
    pub mesh_size: Option<(usize, usize)>,
    /// Current M/N closure state for a polygon mesh. The option list exposes
    /// only the operation applicable to each direction.
    pub mesh_closed: Option<(bool, bool)>,
}

enum Mode {
    PickTarget,
    MultipleGather,
    MultipleConvert,
    MultipleJoin,
    JoinType,
    Options,
    /// Picked a Line/Arc: asking "Turn it into one? [Yes/No]".
    ConvertPrompt(Handle),
    AwaitWidth,
    AwaitLinetype,
    PolyVertex(usize),
    PolyTangent(usize),
    PolyRange {
        start: usize,
        end: usize,
        split: bool,
    },
    PolyMove(usize),
    PolyInsert(usize),
    PolyWidthStart(usize, f64),
    PolyWidthEnd(usize, f64),
    /// Join: gathering additional segments; Enter merges.
    JoinGather(Vec<Handle>),
    /// Polygon-mesh vertex navigation uses the mesh's row-major control net.
    MeshVertex(usize),
    /// Waiting for the replacement location of the selected mesh vertex.
    MeshVertexMove(usize),
}

pub struct PeditCommand {
    target: Option<Handle>,
    entities: HashMap<u64, EntityType>,
    multiple: Vec<Handle>,
    multiple_history: Vec<Vec<Handle>>,
    pending_multiple: Option<Vec<Handle>>,
    join_fuzz: f64,
    join_type: JoinType,
    info: HashMap<u64, PeditTarget>,
    mode: Mode,
    undo_count: usize,
    vertex_tangents: HashMap<usize, f64>,
    pending_tangents: Option<HashMap<usize, f64>>,
    tangent_history: Vec<HashMap<usize, f64>>,
    mesh_smooth_type: document::entities::polygon_mesh::SurfaceSmoothType,
    mesh_smooth_density: (i16, i16),
    mesh_vertex_default: isize,
    pending_mesh_closed: Option<(bool, bool)>,
    mesh_closed_history: Vec<Option<(bool, bool)>>,
}

impl PeditCommand {
    pub fn new(
        info: HashMap<u64, PeditTarget>,
        surface_type: i16,
        surface_u_density: i16,
        surface_v_density: i16,
    ) -> Self {
        use document::entities::polygon_mesh::SurfaceSmoothType;

        let mesh_smooth_type = match surface_type {
            5 => SurfaceSmoothType::Quadratic,
            8 => SurfaceSmoothType::Bezier,
            _ => SurfaceSmoothType::Cubic,
        };
        Self {
            target: None,
            entities: HashMap::default(),
            multiple: Vec::new(),
            multiple_history: Vec::new(),
            pending_multiple: None,
            join_fuzz: *JOIN_FUZZ.with(|value| *value).lock().unwrap_or_else(|error| error.into_inner()),
            join_type: *JOIN_TYPE.with(|value| *value).lock().unwrap_or_else(|error| error.into_inner()),
            info,
            mode: Mode::PickTarget,
            undo_count: 0,
            vertex_tangents: HashMap::default(),
            pending_tangents: None,
            tangent_history: Vec::new(),
            mesh_smooth_type,
            mesh_smooth_density: (
                surface_u_density.clamp(2, 200),
                surface_v_density.clamp(2, 200),
            ),
            mesh_vertex_default: 1,
            pending_mesh_closed: None,
            mesh_closed_history: Vec::new(),
        }
    }

    /// Adopt a pre-selected entity (pickfirst): a selected polyline skips the
    /// pick step, a selected line/arc goes straight to the convert prompt.
    pub fn with_preselection(mut self, handles: &[Handle]) -> Self {
        let multiple: Vec<_> = handles
            .iter()
            .copied()
            .filter(|handle| {
                self.info
                    .get(&handle.value())
                    .is_some_and(|info| info.mesh_size.is_none())
            })
            .collect();
        if multiple.len() > 1 {
            self.target = multiple.first().copied();
            self.mode = if multiple.iter().any(|handle| {
                self.info
                    .get(&handle.value())
                    .is_some_and(|info| info.convertible)
            }) {
                Mode::MultipleConvert
            } else {
                Mode::Options
            };
            self.multiple = multiple;
            return self;
        }
        for &h in handles {
            let Some(info) = self.info.get(&h.value()).copied() else {
                continue;
            };
            if info.is_poly {
                self.target = Some(h);
                self.mode = Mode::Options;
                break;
            }
            if info.convertible {
                self.mode = Mode::ConvertPrompt(h);
                break;
            }
        }
        self
    }

    pub fn with_entities(mut self, entities: impl IntoIterator<Item = EntityType>) -> Self {
        self.entities = entities
            .into_iter()
            .map(|entity| (entity.common().handle.value(), entity))
            .collect();
        self
    }

    fn multiple_result(&self, result: Option<CmdResult>) -> Option<CmdResult> {
        match result {
            Some(CmdResult::Edit(DocumentEdit::PeditOp { handle, op })) if !self.multiple.is_empty() => {
                Some(CmdResult::Edit(DocumentEdit::PeditOp {
                    handle,
                    op: PeditOp::Multiple(self.multiple.clone(), Box::new(op)),
                }))
            }
            other => other,
        }
    }

    fn mapped_tangents(&self, op: &PeditOp) -> Option<HashMap<usize, f64>> {
        let count = self.vertex_count();
        match op {
            PeditOp::Reverse => Some(
                self.vertex_tangents
                    .iter()
                    .filter_map(|(&index, &angle)| {
                        (index < count).then_some((
                            count.saturating_sub(index + 1),
                            (angle + std::f64::consts::PI).rem_euclid(TAU),
                        ))
                    })
                    .collect(),
            ),
            PeditOp::EditVertex {
                index,
                insert: true,
                ..
            } => Some(
                self.vertex_tangents
                    .iter()
                    .map(|(&old, &angle)| (if old > *index { old + 1 } else { old }, angle))
                    .collect(),
            ),
            PeditOp::VertexRange { first, last, split } => Some(
                self.vertex_tangents
                    .iter()
                    .filter_map(|(&index, &angle)| {
                        if *split {
                            if *first > 0 {
                                (index <= *first).then_some((index, angle))
                            } else {
                                (index >= *last).then_some((index.saturating_sub(*last), angle))
                            }
                        } else if index > *first && index < *last {
                            None
                        } else {
                            Some((
                                if index >= *last {
                                    index.saturating_sub(last.saturating_sub(*first + 1))
                                } else {
                                    index
                                },
                                angle,
                            ))
                        }
                    })
                    .collect(),
            ),
            PeditOp::Fit | PeditOp::FitWithTangents(_) | PeditOp::Decurve | PeditOp::Spline => {
                Some(HashMap::default())
            }
            _ => None,
        }
    }

    fn vertex_width(&self, index: usize) -> f64 {
        let entity = self
            .target
            .and_then(|handle| self.entities.get(&handle.value()));
        match entity {
            Some(EntityType::LwPolyline(p)) => {
                if p.constant_width != 0.0 {
                    p.constant_width
                } else {
                    p.vertices.get(index).map_or(0.0, |v| v.start_width)
                }
            }
            Some(EntityType::Polyline2D(p)) => p.vertices.get(index).map_or(p.start_width, |v| {
                if v.start_width == 0.0 {
                    p.start_width
                } else {
                    v.start_width
                }
            }),
            _ => 0.0,
        }
    }

    /// WCS location of a vertex of the polyline being edited.
    fn vertex_world(&self, index: usize) -> Option<DVec3> {
        let entity = self
            .target
            .and_then(|handle| self.entities.get(&handle.value()))?;
        let (ocs, n) = match entity {
            EntityType::LwPolyline(p) => {
                let v = p.vertices.get(index)?;
                ((v.location.x, v.location.y, p.elevation), &p.normal)
            }
            EntityType::Polyline2D(p) => {
                let v = p.vertices.get(index)?;
                ((v.location.x, v.location.y, p.elevation), &p.normal)
            }
            EntityType::Polyline3D(p) => {
                let v = polyline3d_controls(p).into_iter().nth(index)?;
                return Some(DVec3::new(v.position.x, v.position.y, v.position.z));
            }
            _ => return None,
        };
        let (x, y, z) = crate::scene::view::transform::ocs_point_to_wcs(ocs, (n.x, n.y, n.z));
        Some(DVec3::new(x, y, z))
    }

    fn vertex_count(&self) -> usize {
        self.target
            .and_then(|handle| self.entities.get(&handle.value()))
            .map_or(0, |entity| match entity {
                EntityType::LwPolyline(polyline) => polyline.vertices.len(),
                EntityType::Polyline2D(polyline) => polyline.vertices.len(),
                EntityType::Polyline3D(polyline) => polyline3d_control_vertex_count(polyline),
                _ => 0,
            })
    }

    /// A single 3D polyline is being edited: it has no widths, tangents or
    /// linetype generation, and no arcs to fit.
    fn in_space(&self) -> bool {
        self.multiple.is_empty()
            && self
                .target
                .and_then(|handle| self.entities.get(&handle.value()))
                .is_some_and(|entity| matches!(entity, EntityType::Polyline3D(_)))
    }

    /// Whether the polyline being edited is closed; `None` for several.
    fn closed(&self) -> Option<bool> {
        if !self.multiple.is_empty() {
            return None;
        }
        match self.entities.get(&self.target?.value())? {
            EntityType::LwPolyline(polyline) => Some(polyline.is_closed),
            EntityType::Polyline2D(polyline) => Some(polyline.flags.is_closed()),
            EntityType::Polyline3D(polyline) => Some(polyline.is_closed()),
            _ => None,
        }
    }

    fn mesh_size(&self) -> Option<(usize, usize)> {
        let handle = self.target?;
        self.info.get(&handle.value())?.mesh_size
    }

    fn mesh_closed(&self) -> Option<(bool, bool)> {
        let handle = self.target?;
        self.info.get(&handle.value())?.mesh_closed
    }

    fn set_mesh_closed(&mut self, m_direction: bool, closed: bool) {
        let Some(handle) = self.target else {
            return;
        };
        let Some(target) = self.info.get_mut(&handle.value()) else {
            return;
        };
        let Some((closed_m, closed_n)) = target.mesh_closed.as_mut() else {
            return;
        };
        if m_direction {
            *closed_m = closed;
        } else {
            *closed_n = closed;
        }
    }

    fn replace_mesh_closed(&mut self, closed: (bool, bool)) {
        let Some(handle) = self.target else {
            return;
        };
        if let Some(target) = self.info.get_mut(&handle.value()) {
            target.mesh_closed = Some(closed);
        }
    }
}

impl CadCommand for PeditCommand {
    fn name(&self) -> &'static str {
        "PEDIT"
    }

    /// Edit-vertex steps mark the current vertex with a screen-sized X (#1628).
    fn on_mouse_move(&mut self, _pt: DVec3) -> Option<WireModel> {
        let index = match self.mode {
            Mode::PolyVertex(i)
            | Mode::PolyTangent(i)
            | Mode::PolyMove(i)
            | Mode::PolyInsert(i)
            | Mode::PolyWidthStart(i, _)
            | Mode::PolyWidthEnd(i, _) => i,
            Mode::PolyRange { end, .. } => end,
            _ => return None,
        };
        let origin = self.vertex_world(index)?;
        let at = |dx: f64, dy: f64| {
            let p = origin + DVec3::new(dx, dy, 0.0);
            [p.x, p.y, p.z]
        };
        let h = 0.5;
        let mut wire = WireModel::solid_f64(
            "pedit_vertex_marker".into(),
            vec![at(-h, -h), at(h, h), [f64::NAN; 3], at(-h, h), at(h, -h)],
            WireModel::CYAN,
            false,
        );
        wire.point_marker = Some(Box::new(crate::scene::model::wire_model::PointMarker {
            origin,
            normal: DVec3::Z,
            axis_x: DVec3::X,
            axis_y: DVec3::Y,
            viewport_percent: 3.0,
        }));
        Some(wire)
    }

    fn prompt(&self) -> String {
        match &self.mode {
            Mode::PickTarget => {
                t!("PEDIT  Select polyline or [Multiple]:").into_owned()
            }
            Mode::MultipleGather => t!("PEDIT  Select objects:").into_owned(),
            Mode::MultipleJoin => format!("PEDIT  Join type: {:?}. Enter fuzz distance or [Jointype] <{}>:", self.join_type, crate::entities::prompt_values::length(self.join_fuzz)),
            Mode::JoinType => crate::tf!("PEDIT  Enter join type [Extend/Add/Both] <{:?}>:", self.join_type).into_owned(),
            Mode::MultipleConvert => t!("PEDIT  Convert lines and arcs to polylines [Yes/No] <Yes>:").into_owned(),
            Mode::ConvertPrompt(_) => t!(
                "PEDIT  Object is not a polyline. Turn it into one?  [Yes/No] <Y>:"
            )
            .into_owned(),
            Mode::AwaitWidth => t!("PEDIT  Specify new width:").into_owned(),
            Mode::AwaitLinetype => t!("PEDIT  Enter polyline linetype generation option [ON/OFF]:").into_owned(),
            Mode::JoinGather(_) => t!("PEDIT  Select objects:").into_owned(),
            Mode::MeshVertex(index) => t!(
                "PEDIT  Edit mesh vertex %{vertex}  Enter option:",
                vertex = index + 1
            )
            .into_owned(),
            Mode::MeshVertexMove(index) => t!(
                "PEDIT  Specify new location for mesh vertex %{vertex}:",
                vertex = index + 1
            )
            .into_owned(),
            Mode::PolyVertex(index) if self.in_space() => format!("PEDIT  Vertex {} [Next/Previous/Break/Insert/Move/Straighten/eXit] <Next>:", index + 1),
            Mode::PolyVertex(index) => format!("PEDIT  Vertex {} [Next/Previous/Break/Insert/Move/Straighten/Tangent/Width/eXit] <Next>:", index + 1),
            Mode::PolyRange { end, .. } => format!("PEDIT  Vertex {} [Next/Previous/Go/eXit] <Next>:", end + 1),
            Mode::PolyTangent(_) => "PEDIT  Specify direction of vertex tangent:".to_string(),
            Mode::PolyMove(index) => crate::tf!("PEDIT  Specify new location for vertex {}:", index + 1).into_owned(),
            Mode::PolyWidthStart(_, width) => crate::tf!("PEDIT  Specify starting width for next segment <{}>:", crate::entities::prompt_values::length(*width)).into_owned(),
            Mode::PolyWidthEnd(_, width) => crate::tf!("PEDIT  Specify ending width for next segment <{}>:", crate::entities::prompt_values::length(*width)).into_owned(),
            Mode::PolyInsert(index) => crate::tf!("PEDIT  Specify location after vertex {}:", index + 1).into_owned(),
            Mode::Options => t!("PEDIT  Enter option:").into_owned(),
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        use crate::command::CmdOption;
        match &self.mode {
            Mode::PickTarget => vec![CmdOption::new("Multiple", "M")],
            Mode::MultipleConvert => vec![CmdOption::new("Yes", "Y"), CmdOption::new("No", "N")],
            Mode::Options if self.mesh_size().is_some() => {
                let (closed_m, closed_n) = self.mesh_closed().unwrap_or((false, false));
                vec![
                    CmdOption::new(t!("Edit vertex").as_ref(), "E"),
                    CmdOption::new(t!("Smooth surface").as_ref(), "S"),
                    CmdOption::new(t!("Desmooth").as_ref(), "D"),
                    if closed_m {
                        CmdOption::new(t!("M open").as_ref(), "MO")
                    } else {
                        CmdOption::new(t!("M close").as_ref(), "MC")
                    },
                    if closed_n {
                        CmdOption::new(t!("N open").as_ref(), "NO")
                    } else {
                        CmdOption::new(t!("N close").as_ref(), "NC")
                    },
                    CmdOption::new(t!("Undo").as_ref(), "U"),
                    CmdOption::new(t!("eXit").as_ref(), "X"),
                ]
            }
            Mode::Options => vec![
                CmdOption::new(t!("Close").as_ref(), "C"),
                CmdOption::new(t!("Open").as_ref(), "O"),
                CmdOption::new(t!("Join").as_ref(), "J"),
                CmdOption::new(t!("Width").as_ref(), "W"),
                CmdOption::new(t!("Fit").as_ref(), "F"),
                CmdOption::new(t!("Spline").as_ref(), "S"),
                CmdOption::new(t!("Decurve").as_ref(), "D"),
                CmdOption::new(t!("Edit vertex").as_ref(), "E"),
                CmdOption::new(t!("Ltype gen").as_ref(), "L"),
                CmdOption::new(t!("Reverse").as_ref(), "R"),
                CmdOption::new(t!("Undo").as_ref(), "U"),
                CmdOption::new(t!("eXit").as_ref(), "X"),
            ]
            .into_iter()
            .filter(|option| self.multiple.is_empty() || option.keyword != "E")
            .filter(|option| !self.in_space() || !matches!(option.keyword.as_str(), "W" | "F" | "L"))
            // Close for an open polyline, Open for a closed one.
            .filter(|option| match option.keyword.as_str() {
                "C" => self.closed() != Some(true),
                "O" => self.closed() != Some(false),
                _ => true,
            })
            .collect(),
            Mode::MeshVertex(_) => vec![
                CmdOption::new(t!("Next").as_ref(), "N"),
                CmdOption::new(t!("Previous").as_ref(), "P"),
                CmdOption::new(t!("Left").as_ref(), "L"),
                CmdOption::new(t!("Right").as_ref(), "R"),
                CmdOption::new(t!("Up").as_ref(), "U"),
                CmdOption::new(t!("Down").as_ref(), "D"),
                CmdOption::new(t!("Move").as_ref(), "M"),
                CmdOption::new(t!("Regen").as_ref(), "G"),
                CmdOption::new(t!("eXit").as_ref(), "X"),
            ],
            Mode::ConvertPrompt(_) => {
                vec![
                    CmdOption::new(t!("Yes").as_ref(), "Y"),
                    CmdOption::new(t!("No").as_ref(), "N"),
                ]
            }
            Mode::JoinGather(_) => vec![CmdOption::enter(t!("Join").as_ref())],
            Mode::MultipleJoin => vec![CmdOption::new("Jointype", "J")],
            Mode::JoinType => vec![
                CmdOption::new("Extend", "E"),
                CmdOption::new("Add", "A"),
                CmdOption::new("Both", "B"),
            ],
            Mode::PolyVertex(_) => vec![
                CmdOption::new("Next", "N"),
                CmdOption::new("Previous", "P"),
                CmdOption::new("Break", "B"),
                CmdOption::new("Straighten", "S"),
                CmdOption::new("Tangent", "T"),
                CmdOption::new("Insert", "I"),
                CmdOption::new("Move", "M"),
                CmdOption::new("Width", "W"),
                CmdOption::new("Exit", "X"),
            ]
            .into_iter()
            .filter(|option| !self.in_space() || !matches!(option.keyword.as_str(), "T" | "W"))
            .collect(),
            Mode::PolyRange { .. } => vec![
                CmdOption::new("Next", "N"),
                CmdOption::new("Previous", "P"),
                CmdOption::new("Go", "G"),
                CmdOption::new("Exit", "X"),
            ],
            Mode::AwaitLinetype => vec![CmdOption::new("On", "ON"), CmdOption::new("Off", "OFF")],
            Mode::MeshVertexMove(_) => vec![],
            _ => vec![],
        }
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.mode, Mode::PickTarget)
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        match &mut self.mode {
            Mode::PickTarget => {
                let Some(info) = self.info.get(&handle.value()).copied() else {
                    return CmdResult::ReportError(
                        t!("Select a polyline, a line or an arc.").into_owned(),
                    );
                };
                if info.is_poly {
                    self.target = Some(handle);
                    self.mode = Mode::Options;
                } else if info.convertible {
                    self.mode = Mode::ConvertPrompt(handle);
                }
                CmdResult::NeedPoint
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn wants_text_input(&self) -> bool {
        !matches!(
            self.mode,
            Mode::PickTarget | Mode::MeshVertexMove(_) | Mode::PolyMove(_) | Mode::PolyInsert(_)
        )
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        self.pending_mesh_closed = None;
        self.pending_tangents = None;
        let up = text.trim().to_uppercase();
        let mesh_size = self.mesh_size();
        let vertex_count = self.vertex_count();
        let in_space = self.in_space();
        let current_width = if let Mode::PolyVertex(index) = self.mode {
            self.vertex_width(index)
        } else {
            0.0
        };
        let result = match &mut self.mode {
            Mode::PickTarget => {
                if matches!(up.as_str(), "M" | "MULTIPLE") {
                    self.mode = Mode::MultipleGather;
                    Some(CmdResult::NeedPoint)
                } else {
                    None
                }
            }
            Mode::MultipleGather => None,
            Mode::JoinType => {
                self.join_type = match up.as_str() {
                    "E" | "EXTEND" => JoinType::Extend,
                    "A" | "ADD" => JoinType::Add,
                    "B" | "BOTH" => JoinType::Both,
                    _ => return None,
                };
                *JOIN_TYPE.with(|value| *value).lock().unwrap_or_else(|error| error.into_inner()) = self.join_type;
                self.mode = Mode::MultipleJoin;
                Some(CmdResult::NeedPoint)
            }
            Mode::MultipleJoin => {
                if matches!(up.as_str(), "J" | "JOINTYPE") {
                    self.mode = Mode::JoinType;
                    return Some(CmdResult::NeedPoint);
                }
                let fuzz = crate::entities::common::parse_typed_length(text)?;
                if fuzz < 0.0 {
                    return Some(CmdResult::ReportError(
                        "PEDIT: fuzz distance must be nonnegative and finite.".to_string(),
                    ));
                }
                self.join_fuzz = fuzz;
                *JOIN_FUZZ.with(|value| *value).lock().unwrap_or_else(|error| error.into_inner()) = fuzz;
                self.pending_multiple = Some(self.multiple.clone());
                self.mode = Mode::Options;
                return Some(CmdResult::Edit(DocumentEdit::PeditOp {
                    handle: self.target?,
                    op: PeditOp::JoinSelection(self.multiple.clone(), fuzz, self.join_type),
                }));
            }
            Mode::MultipleConvert => match up.as_str() {
                "Y" | "YES" | "" => {
                    self.pending_multiple = Some(self.multiple.clone());
                    self.mode = Mode::Options;
                    Some(CmdResult::Edit(DocumentEdit::PeditOp {
                        handle: *self.multiple.first()?,
                        op: PeditOp::ConvertToPolyline,
                    }))
                }
                "N" | "NO" => {
                    self.multiple.retain(|handle| {
                        self.info
                            .get(&handle.value())
                            .is_some_and(|info| info.is_poly)
                    });
                    self.target = self.multiple.first().copied();
                    self.mode = if self.target.is_some() {
                        Mode::Options
                    } else {
                        Mode::PickTarget
                    };
                    Some(CmdResult::NeedPoint)
                }
                _ => Some(CmdResult::NeedPoint),
            },
            Mode::ConvertPrompt(handle) => {
                let handle = *handle;
                match up.as_str() {
                    "Y" | "YES" | "" => Some(CmdResult::Edit(DocumentEdit::PeditOp {
                        handle,
                        op: PeditOp::ConvertToPolyline,
                    })),
                    "N" | "NO" => {
                        self.mode = Mode::PickTarget;
                        Some(CmdResult::NeedPoint)
                    }
                    _ => Some(CmdResult::NeedPoint),
                }
            }
            Mode::AwaitWidth => {
                let handle = self.target?;
                let w = crate::entities::common::parse_typed_length(&up)?;
                if w < 0.0 {
                    return crate::command::refuse_value("Value must be positive.");
                }
                self.mode = Mode::Options;
                Some(CmdResult::Edit(DocumentEdit::PeditOp {
                    handle,
                    op: PeditOp::SetWidth(w),
                }))
            }
            Mode::AwaitLinetype => {
                let enabled = match up.as_str() {
                    "ON" => true,
                    "OFF" => false,
                    _ => return Some(CmdResult::NeedPoint),
                };
                self.mode = Mode::Options;
                Some(CmdResult::Edit(DocumentEdit::PeditOp {
                    handle: self.target?,
                    op: PeditOp::SetLinetypeGeneration(enabled),
                }))
            }
            Mode::PolyWidthStart(index, _) => {
                let width = crate::entities::common::parse_typed_length(text)?;
                if width < 0.0 {
                    return crate::command::refuse_value("Value must be positive.");
                }
                self.mode = Mode::PolyWidthEnd(*index, width);
                Some(CmdResult::NeedPoint)
            }
            Mode::PolyWidthEnd(index, start) => {
                let end = crate::entities::common::parse_typed_length(text)?;
                if end < 0.0 {
                    return crate::command::refuse_value("Value must be positive.");
                }
                let (index, start) = (*index, *start);
                self.mode = Mode::PolyVertex(index);
                Some(CmdResult::Edit(DocumentEdit::PeditOp {
                    handle: self.target?,
                    op: PeditOp::SetVertexWidth { index, start, end },
                }))
            }
            Mode::JoinGather(_) => None,
            Mode::PolyMove(_) | Mode::PolyInsert(_) => None,
            Mode::PolyTangent(index) => {
                // A tangent direction: from ANGBASE in the ANGDIR sense, as
                // every typed direction reads. No decimal comma: `5,5` is a
                // point, which `on_point` turns into the tangent's direction.
                let angle = crate::entities::common::parse_direction(text)?;
                self.vertex_tangents.insert(*index, angle.rem_euclid(TAU));
                self.mode = Mode::PolyVertex(*index);
                Some(CmdResult::NeedPoint)
            }
            Mode::PolyRange { start, end, split } => {
                match up.as_str() {
                    "N" | "NEXT" => {
                        if *end + 1 < vertex_count {
                            *end += 1;
                        }
                    }
                    "P" | "PREVIOUS" => {
                        *end = end.saturating_sub(1);
                    }
                    "X" | "EXIT" => self.mode = Mode::PolyVertex(*start),
                    "G" | "GO" => {
                        let (first, last, split) = ((*start).min(*end), (*start).max(*end), *split);
                        self.mode = Mode::PolyVertex(first);
                        let op = PeditOp::VertexRange { first, last, split };
                        self.pending_tangents = self.mapped_tangents(&op);
                        return Some(CmdResult::Edit(DocumentEdit::PeditOp {
                            handle: self.target?,
                            op,
                        }));
                    }
                    _ => {}
                }
                Some(CmdResult::NeedPoint)
            }
            Mode::PolyVertex(index) => {
                match up.as_str() {
                    "N" | "NEXT" => {
                        if *index + 1 < vertex_count {
                            *index += 1;
                        }
                    }
                    "P" | "PREVIOUS" => {
                        *index = index.saturating_sub(1);
                    }
                    "T" | "TANGENT" | "W" | "WIDTH" if in_space => {}
                    "T" | "TANGENT" => self.mode = Mode::PolyTangent(*index),
                    "B" | "BREAK" => {
                        self.mode = Mode::PolyRange {
                            start: *index,
                            end: *index,
                            split: true,
                        }
                    }
                    "S" | "STRAIGHTEN" => {
                        self.mode = Mode::PolyRange {
                            start: *index,
                            end: *index,
                            split: false,
                        }
                    }
                    "I" | "INSERT" => self.mode = Mode::PolyInsert(*index),
                    "M" | "MOVE" => self.mode = Mode::PolyMove(*index),
                    "W" | "WIDTH" => self.mode = Mode::PolyWidthStart(*index, current_width),
                    "X" | "EXIT" => self.mode = Mode::Options,
                    _ => {}
                }
                Some(CmdResult::NeedPoint)
            }
            Mode::MeshVertexMove(_) => None,
            Mode::MeshVertex(index) => {
                let (m, n) = mesh_size?;
                let count = m.saturating_mul(n);
                if count == 0 {
                    self.mode = Mode::Options;
                    return Some(CmdResult::NeedPoint);
                }
                let row = *index / n;
                let column = *index % n;
                match up.as_str() {
                    "N" | "NEXT" => {
                        self.mesh_vertex_default = 1;
                        if *index + 1 < count {
                            *index += 1;
                        }
                    }
                    "P" | "PREVIOUS" => {
                        self.mesh_vertex_default = -1;
                        *index = index.saturating_sub(1);
                    }
                    "L" | "LEFT" if column > 0 => *index -= 1,
                    "R" | "RIGHT" if column + 1 < n => *index += 1,
                    "U" | "UP" if row + 1 < m => *index += n,
                    "D" | "DOWN" if row > 0 => *index -= n,
                    "L" | "LEFT" | "R" | "RIGHT" | "U" | "UP" | "D" | "DOWN" => {}
                    "M" | "MOVE" => self.mode = Mode::MeshVertexMove(*index),
                    "G" | "REGEN" => {
                        // Mesh display is regenerated after every edit; keep the
                        // command active without creating a false undo record.
                        return Some(CmdResult::NeedPoint);
                    }
                    "X" | "EXIT" => self.mode = Mode::Options,
                    _ => return None,
                }
                Some(CmdResult::NeedPoint)
            }
            Mode::Options => {
                let handle = self.target?;
                if mesh_size.is_some() {
                    return match up.as_str() {
                        "E" | "EDIT" | "EDIT VERTEX" => {
                            self.mode = Mode::MeshVertex(0);
                            Some(CmdResult::NeedPoint)
                        }
                        "S" | "SMOOTH" | "SMOOTH SURFACE" => Some(CmdResult::Edit(DocumentEdit::PeditOp {
                            handle,
                            op: PeditOp::SetMeshSmooth {
                                smooth: self.mesh_smooth_type,
                                m_density: self.mesh_smooth_density.0,
                                n_density: self.mesh_smooth_density.1,
                            },
                        })),
                        "D" | "DESMOOTH" => Some(CmdResult::Edit(DocumentEdit::PeditOp {
                            handle,
                            op: PeditOp::SetMeshSmooth {
                                smooth:
                                    document::entities::polygon_mesh::SurfaceSmoothType::NoSmooth,
                                m_density: self.mesh_smooth_density.0,
                                n_density: self.mesh_smooth_density.1,
                            },
                        })),
                        "MC" | "MCLOSE" | "M CLOSE" => {
                            self.pending_mesh_closed = Some((true, true));
                            Some(CmdResult::Edit(DocumentEdit::PeditOp {
                                handle,
                                op: PeditOp::SetMeshClosedM(true),
                            }))
                        }
                        "MO" | "MOPEN" | "M OPEN" => {
                            self.pending_mesh_closed = Some((true, false));
                            Some(CmdResult::Edit(DocumentEdit::PeditOp {
                                handle,
                                op: PeditOp::SetMeshClosedM(false),
                            }))
                        }
                        "NC" | "NCLOSE" | "N CLOSE" => {
                            self.pending_mesh_closed = Some((false, true));
                            Some(CmdResult::Edit(DocumentEdit::PeditOp {
                                handle,
                                op: PeditOp::SetMeshClosedN(true),
                            }))
                        }
                        "NO" | "NOPEN" | "N OPEN" => {
                            self.pending_mesh_closed = Some((false, false));
                            Some(CmdResult::Edit(DocumentEdit::PeditOp {
                                handle,
                                op: PeditOp::SetMeshClosedN(false),
                            }))
                        }
                        "U" | "UNDO" if self.undo_count > 0 => {
                            self.undo_count -= 1;
                            if let Some(Some(closed)) = self.mesh_closed_history.pop() {
                                self.replace_mesh_closed(closed);
                            }
                            Some(CmdResult::UndoDocument)
                        }
                        "U" | "UNDO" => Some(CmdResult::NeedPoint),
                        "X" | "EXIT" => Some(CmdResult::Cancel),
                        _ => None,
                    };
                }
                match up.as_str() {
                    "W" | "WIDTH" | "F" | "FIT" | "L" | "LTYPE" | "LTYPEGEN" if in_space => None,
                    "E" | "EDIT" if self.multiple.is_empty() => {
                        self.mode = Mode::PolyVertex(0);
                        Some(CmdResult::NeedPoint)
                    }
                    "R" | "REVERSE" => Some(CmdResult::Edit(DocumentEdit::PeditOp {
                        handle,
                        op: PeditOp::Reverse,
                    })),
                    "L" | "LTYPE" | "LTYPEGEN" => {
                        self.mode = Mode::AwaitLinetype;
                        Some(CmdResult::NeedPoint)
                    }
                    "U" | "UNDO" if self.undo_count > 0 => {
                        self.undo_count -= 1;
                        self.mesh_closed_history.pop();
                        if let Some(tangents) = self.tangent_history.pop() {
                            self.vertex_tangents = tangents;
                        }
                        if let Some(previous) = self.multiple_history.pop() {
                            self.multiple = previous;
                            if !self.multiple.is_empty() {
                                self.target = self.multiple.first().copied();
                            }
                        }
                        Some(CmdResult::UndoDocument)
                    }
                    "U" | "UNDO" => Some(CmdResult::NeedPoint),
                    "X" | "EXIT" => Some(CmdResult::Cancel),
                    "C" | "CLOSE" => Some(CmdResult::Edit(DocumentEdit::PeditOp {
                        handle,
                        op: PeditOp::SetClosed(true),
                    })),
                    "O" | "OPEN" => Some(CmdResult::Edit(DocumentEdit::PeditOp {
                        handle,
                        op: PeditOp::SetClosed(false),
                    })),
                    "W" | "WIDTH" => {
                        self.mode = Mode::AwaitWidth;
                        Some(CmdResult::NeedPoint)
                    }
                    "J" | "JOIN" => {
                        self.mode = if self.multiple.is_empty() {
                            Mode::JoinGather(vec![handle])
                        } else {
                            Mode::MultipleJoin
                        };
                        Some(CmdResult::NeedPoint)
                    }
                    "F" | "FIT" => Some(CmdResult::Edit(DocumentEdit::PeditOp {
                        handle,
                        op: PeditOp::FitWithTangents(
                            self.vertex_tangents
                                .iter()
                                .map(|(index, angle)| (*index, *angle))
                                .collect(),
                        ),
                    })),
                    "S" | "SPLINE" => Some(CmdResult::Edit(DocumentEdit::PeditOp {
                        handle,
                        op: PeditOp::Spline,
                    })),
                    "D" | "DECURVE" => Some(CmdResult::Edit(DocumentEdit::PeditOp {
                        handle,
                        op: PeditOp::Decurve,
                    })),
                    _ => {
                        // Inline shorthand `W <value>`.
                        if let Some(rest) = up.strip_prefix("W ").filter(|_| !in_space) {
                            let w = crate::entities::common::parse_typed_length(rest)?;
                            if w >= 0.0 {
                                return self.multiple_result(Some(CmdResult::Edit(DocumentEdit::PeditOp {
                                    handle,
                                    op: PeditOp::SetWidth(w),
                                })));
                            }
                        }
                        None
                    }
                }
            }
        };
        if let Some(CmdResult::Edit(DocumentEdit::PeditOp { op, .. })) = &result {
            self.pending_tangents = self.mapped_tangents(op);
        }
        self.multiple_result(result)
    }

    fn on_point(&mut self, point: DVec3) -> CmdResult {
        self.pending_tangents = None;
        if let Mode::PolyTangent(index) = self.mode {
            let Some(entity) = self
                .target
                .and_then(|handle| self.entities.get(&handle.value()))
            else {
                return CmdResult::NeedPoint;
            };
            let (normal, elevation, location) = match entity {
                EntityType::LwPolyline(p) => {
                    let Some(v) = p.vertices.get(index) else {
                        return CmdResult::NeedPoint;
                    };
                    (p.normal, p.elevation, [v.location.x, v.location.y])
                }
                EntityType::Polyline2D(p) => {
                    let Some(v) = p.vertices.get(index) else {
                        return CmdResult::NeedPoint;
                    };
                    (p.normal, p.elevation, [v.location.x, v.location.y])
                }
                _ => return CmdResult::NeedPoint,
            };
            let Some(local) = crate::entities::curve::ocs_plane(normal, elevation)
                .project([point.x, point.y, point.z])
            else {
                return CmdResult::NeedPoint;
            };
            let delta = ocs_geom::geom2d::Vec2::new(local[0] - location[0], local[1] - location[1]);
            if !delta.length_squared().is_finite() || delta.length_squared() <= 1e-24 {
                return CmdResult::NeedPoint;
            }
            self.vertex_tangents
                .insert(index, delta.angle().rem_euclid(TAU));
            self.mode = Mode::PolyVertex(index);
            return CmdResult::NeedPoint;
        }
        if let Mode::PolyMove(index) | Mode::PolyInsert(index) = self.mode {
            if !point.is_finite() {
                return CmdResult::NeedPoint;
            }
            let Some(handle) = self.target else {
                return CmdResult::Cancel;
            };
            let insert = matches!(self.mode, Mode::PolyInsert(_));
            self.mode = Mode::PolyVertex(index);
            let op = PeditOp::EditVertex {
                index,
                point,
                insert,
            };
            self.pending_tangents = self.mapped_tangents(&op);
            return CmdResult::Edit(DocumentEdit::PeditOp { handle, op });
        }
        if let Mode::MeshVertexMove(index) = self.mode {
            let Some(handle) = self.target else {
                return CmdResult::Cancel;
            };
            self.mode = Mode::MeshVertex(index);
            return CmdResult::Edit(DocumentEdit::PeditOp {
                handle,
                op: PeditOp::MoveMeshVertex { index, point },
            });
        }
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        let mesh_size = self.mesh_size();
        let vertex_default = self.mesh_vertex_default;
        match &mut self.mode {
            Mode::MultipleGather => {
                self.target = self.multiple.first().copied();
                if self.target.is_none() {
                    return CmdResult::Cancel;
                }
                self.mode = if self.multiple.iter().any(|handle| {
                    self.info
                        .get(&handle.value())
                        .is_some_and(|info| info.convertible)
                }) {
                    Mode::MultipleConvert
                } else {
                    Mode::Options
                };
                CmdResult::NeedPoint
            }
            Mode::MultipleConvert => self.on_text_input("Y").unwrap_or(CmdResult::NeedPoint),
            Mode::MultipleJoin => self
                .on_text_input(&self.join_fuzz.to_string())
                .unwrap_or(CmdResult::NeedPoint),
            Mode::JoinType => {
                self.mode = Mode::MultipleJoin;
                CmdResult::NeedPoint
            }
            Mode::PolyWidthStart(_, width) | Mode::PolyWidthEnd(_, width) => {
                let value = width.to_string();
                self.on_text_input(&value).unwrap_or(CmdResult::NeedPoint)
            }
            Mode::PolyVertex(_) | Mode::PolyRange { .. } => {
                self.on_text_input("N").unwrap_or(CmdResult::NeedPoint)
            }
            Mode::PolyMove(_) | Mode::PolyInsert(_) => {
                self.mode = Mode::Options;
                CmdResult::NeedPoint
            }
            Mode::AwaitLinetype => {
                self.mode = Mode::Options;
                CmdResult::NeedPoint
            }
            Mode::JoinGather(list) if list.len() >= 2 => {
                let handle = list[0];
                let others = list.split_off(1);
                self.mode = Mode::Options;
                // The joined polyline has other vertex numbers.
                self.pending_tangents = Some(HashMap::default());
                CmdResult::Edit(DocumentEdit::PeditOp {
                    handle,
                    op: PeditOp::Join(others),
                })
            }
            Mode::JoinGather(_) => {
                self.mode = Mode::Options;
                CmdResult::NeedPoint
            }
            Mode::ConvertPrompt(h) => CmdResult::Edit(DocumentEdit::PeditOp {
                handle: *h,
                op: PeditOp::ConvertToPolyline,
            }),
            Mode::MeshVertex(index) => {
                let Some((m, n)) = mesh_size else {
                    return CmdResult::NeedPoint;
                };
                let count = m.saturating_mul(n);
                if vertex_default >= 0 {
                    if *index + 1 < count {
                        *index += 1;
                    }
                } else {
                    *index = index.saturating_sub(1);
                }
                CmdResult::NeedPoint
            }
            _ => CmdResult::Cancel,
        }
    }

    fn document_feedback_mut(&mut self) -> Option<&mut dyn crate::command::DocumentFeedback> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::EntityPickOptions for PeditCommand {
    fn entity_pick_accepts_last(&self) -> bool {
        matches!(self.mode, Mode::PickTarget)
    }
}

impl crate::command::SelectionGathering for PeditCommand {
    fn is_selection_gathering(&self) -> bool {
        // Join uses the normal selection system, so single picks AND
        // window/crossing boxes both gather objects.
        matches!(self.mode, Mode::JoinGather(_) | Mode::MultipleGather)
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        if matches!(self.mode, Mode::MultipleGather) {
            self.multiple = handles
                .into_iter()
                .filter(|handle| {
                    self.info
                        .get(&handle.value())
                        .is_some_and(|info| info.mesh_size.is_none())
                })
                .collect();
            return CmdResult::NeedPoint;
        }
        if let (Some(target), Mode::JoinGather(list)) = (self.target, &mut self.mode) {
            list.clear();
            list.push(target);
            for h in handles {
                if h != target && self.info.contains_key(&h.value()) && !list.contains(&h) {
                    list.push(h);
                }
            }
        }
        CmdResult::NeedPoint
    }
}

impl crate::command::PickInjection for PeditCommand {
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.entities.insert(entity.common().handle.value(), entity);
        let count = self.vertex_count();
        if let Mode::PolyVertex(index) = &mut self.mode {
            *index = (*index).min(count.saturating_sub(1));
        }
    }
}

impl crate::command::DocumentFeedback for PeditCommand {
    fn on_entity_replaced(&mut self, old: Handle, new_handles: &[Handle]) {
        // A Yes-conversion (or Break) replaced the entity — adopt the first
        // piece as the live target and carry its bookkeeping over.
        if let Some(&nh) = new_handles.first() {
            if self.multiple.is_empty() {
                self.info.remove(&old.value());
            }
            for handle in &mut self.multiple {
                if *handle == old {
                    *handle = nh;
                }
            }
            self.info.insert(
                nh.value(),
                PeditTarget {
                    is_poly: true,
                    convertible: false,
                    mesh_size: None,
                    mesh_closed: None,
                },
            );
            let mut seen = std::collections::HashSet::new();
            self.multiple.retain(|handle| seen.insert(*handle));
            self.target = Some(nh);
            self.mode = Mode::Options;
        }
    }
    fn on_pedit_applied(&mut self) {
        self.tangent_history.push(self.vertex_tangents.clone());
        if let Some(mapped) = self.pending_tangents.take() {
            self.vertex_tangents = mapped;
        }
        self.undo_count = self.undo_count.saturating_add(1);
        self.multiple_history.push(
            self.pending_multiple
                .take()
                .unwrap_or_else(|| self.multiple.clone()),
        );
        if let Some((m_direction, closed)) = self.pending_mesh_closed.take() {
            let previous = self.mesh_closed();
            self.mesh_closed_history.push(previous);
            self.set_mesh_closed(m_direction, closed);
        } else {
            self.mesh_closed_history.push(None);
        }
    }
}

// ── Op enum (used in CmdResult) ────────────────────────────────────────────

// ── Apply logic (pure entity edits; driver handles convert/break/marker) ──

/// Edit complete vertex records; no curve interpolation or geometric splitting
/// is needed because both range boundaries are existing vertices.
pub fn edit_vertex_range(
    entity: &EntityType,
    first: usize,
    last: usize,
    split: bool,
) -> Option<Vec<EntityType>> {
    macro_rules! edit {
        ($polyline:expr, $closed:expr, $variant:ident, $set_open:expr) => {{
            let polyline = $polyline;
            if first > last || last >= polyline.vertices.len() {
                return None;
            }
            if split && first == last && (first == 0 || last + 1 == polyline.vertices.len()) {
                return None;
            }
            if !split {
                if first == last {
                    return None;
                }
                let mut result = polyline.clone();
                result.vertices.drain(first + 1..last);
                result.vertices[first].bulge = 0.0;
                Some(vec![EntityType::$variant(result)])
            } else {
                let mut vertices = polyline.vertices.clone();
                if $closed {
                    vertices.push(vertices.first()?.clone());
                }
                let mut results = Vec::new();
                for part in [&vertices[..=first], &vertices[last..]] {
                    if part.len() < 2 {
                        continue;
                    }
                    let mut result = polyline.clone();
                    result.vertices = part.to_vec();
                    ($set_open)(&mut result);
                    results.push(EntityType::$variant(result));
                }
                (!results.is_empty()).then_some(results)
            }
        }};
    }
    match entity {
        EntityType::Polyline3D(polyline) => edit_vertex_range_3d(polyline, first, last, split),
        EntityType::LwPolyline(polyline) => edit!(
            polyline,
            polyline.is_closed,
            LwPolyline,
            |value: &mut document::entities::LwPolyline| {
                value.is_closed = false;
            }
        ),
        EntityType::Polyline2D(polyline) => edit!(
            polyline,
            polyline.flags.is_closed(),
            Polyline2D,
            |value: &mut document::entities::Polyline2D| {
                value.flags.set_closed(false);
            }
        ),
        _ => None,
    }
}

fn edit_vertex_range_3d(
    polyline: &document::entities::Polyline3D,
    first: usize,
    last: usize,
    split: bool,
) -> Option<Vec<EntityType>> {
    let mut controls = polyline3d_controls(polyline);
    let count = controls.len();
    if first > last || last >= count {
        return None;
    }
    // A piece too short for the spline fit gets straight segments.
    let piece = |vertices: Vec<_>, closed: bool| {
        let mut piece = decurve_polyline3d(polyline);
        piece.vertices = vertices;
        piece.flags.closed = closed;
        if polyline.smooth_type != document::entities::polyline3d::SmoothSurfaceType::None {
            let mut fitted = piece.clone();
            fitted.smooth_type = polyline.smooth_type;
            if edit_polyline3d_controls(&mut fitted, |_| true) {
                piece = fitted;
            }
        }
        EntityType::Polyline3D(Box::new(piece))
    };
    if !split {
        if first == last {
            return None;
        }
        controls.drain(first + 1..last);
        return Some(vec![piece(controls, polyline.is_closed())]);
    }
    if first == last && (first == 0 || last + 1 == count) {
        return None;
    }
    if polyline.is_closed() {
        let mut start = controls.first()?.clone();
        start.handle = Handle::NULL;
        controls.push(start);
    }
    let pieces: Vec<_> = [&controls[..=first], &controls[last..]]
        .into_iter()
        .filter(|part| part.len() >= 2)
        .map(|part| piece(part.to_vec(), false))
        .collect();
    (!pieces.is_empty()).then_some(pieces)
}

pub fn apply_pedit(entity: &mut EntityType, op: &PeditOp) -> bool {
    if let EntityType::Polyline3D(polyline) = entity {
        return apply_pedit_3d(polyline, op);
    }
    match op {
        PeditOp::Multiple(_, _)
        | PeditOp::JoinSelection(_, _, _)
        | PeditOp::Join(_)
        | PeditOp::VertexRange { .. } => false,
        PeditOp::SetVertexWidth { index, start, end } => {
            if !start.is_finite() || !end.is_finite() || *start < 0.0 || *end < 0.0 {
                return false;
            }
            match entity {
                EntityType::LwPolyline(p) => {
                    if *index >= p.vertices.len() {
                        return false;
                    }
                    if p.constant_width != 0.0 {
                        for v in &mut p.vertices {
                            v.start_width = p.constant_width;
                            v.end_width = p.constant_width;
                        }
                        p.constant_width = 0.0;
                    }
                    p.vertices[*index].start_width = *start;
                    p.vertices[*index].end_width = *end;
                    true
                }
                EntityType::Polyline2D(p) => {
                    if *index >= p.vertices.len() {
                        return false;
                    }
                    for v in &mut p.vertices {
                        if v.start_width == 0.0 {
                            v.start_width = p.start_width;
                        }
                        if v.end_width == 0.0 {
                            v.end_width = p.end_width;
                        }
                    }
                    p.start_width = 0.0;
                    p.end_width = 0.0;
                    p.vertices[*index].start_width = *start;
                    p.vertices[*index].end_width = *end;
                    true
                }
                _ => false,
            }
        }
        PeditOp::EditVertex {
            index,
            point,
            insert,
        } => {
            if !point.is_finite() {
                return false;
            }
            match entity {
                EntityType::LwPolyline(polyline) => {
                    let plane =
                        crate::entities::curve::ocs_plane(polyline.normal, polyline.elevation);
                    let Some(local) = plane.project([point.x, point.y, point.z]) else {
                        return false;
                    };
                    if *index >= polyline.vertices.len() {
                        return false;
                    }
                    if *insert {
                        polyline
                            .vertices
                            .insert(index + 1, LwVertex::new(Vector2::new(local[0], local[1])));
                    } else {
                        polyline.vertices[*index].location = Vector2::new(local[0], local[1]);
                    }
                    true
                }
                EntityType::Polyline2D(polyline) => {
                    let plane =
                        crate::entities::curve::ocs_plane(polyline.normal, polyline.elevation);
                    let Some(local) = plane.project([point.x, point.y, point.z]) else {
                        return false;
                    };
                    if *index >= polyline.vertices.len() {
                        return false;
                    }
                    let location = Vector3::new(local[0], local[1], polyline.elevation);
                    if *insert {
                        polyline.vertices.insert(
                            index + 1,
                            document::entities::polyline::Vertex2D::new(location),
                        );
                    } else {
                        polyline.vertices[*index].location = location;
                    }
                    true
                }
                _ => false,
            }
        }
        PeditOp::Reverse => {
            let Some(reversed) = super::reverse::ReverseCommand::reversed(entity) else {
                return false;
            };
            *entity = reversed;
            true
        }
        PeditOp::SetLinetypeGeneration(enabled) => match entity {
            EntityType::LwPolyline(polyline) => {
                if polyline.plinegen == *enabled {
                    return false;
                }
                polyline.plinegen = *enabled;
                true
            }
            EntityType::Polyline2D(polyline) => {
                let flag = document::entities::polyline::PolylineFlags::LINETYPE_CONTINUOUS;
                let bits = polyline.flags.bits();
                if (bits & flag.bits() != 0) == *enabled {
                    return false;
                }
                polyline.flags =
                    document::entities::polyline::PolylineFlags::from_bits(if *enabled {
                        bits | flag.bits()
                    } else {
                        bits & !flag.bits()
                    });
                true
            }
            _ => false,
        },
        PeditOp::SetClosed(closed) => match entity {
            EntityType::LwPolyline(p) => {
                p.is_closed = *closed;
                true
            }
            EntityType::Polyline2D(p) => {
                if *closed {
                    p.close();
                } else {
                    p.flags.set_closed(false);
                }
                crate::entities::polyline::refit_spline_polyline2d(p);
                true
            }
            _ => false,
        },
        PeditOp::SetWidth(w) if w.is_finite() && *w >= 0.0 => match entity {
            EntityType::LwPolyline(p) => {
                p.constant_width = *w;
                for v in &mut p.vertices {
                    v.start_width = *w;
                    v.end_width = *w;
                }
                true
            }
            EntityType::Polyline2D(p) => {
                p.start_width = *w;
                p.end_width = *w;
                for vertex in &mut p.vertices {
                    vertex.start_width = *w;
                    vertex.end_width = *w;
                }
                true
            }
            _ => false,
        },
        PeditOp::SetWidth(_) => false,
        PeditOp::Fit | PeditOp::FitWithTangents(_) => {
            let overrides = match op {
                PeditOp::FitWithTangents(values) => values.as_slice(),
                _ => &[],
            };
            let Some(fitted) = fit_entity(entity, overrides) else {
                return false;
            };
            *entity = fitted;
            true
        }
        PeditOp::Spline => {
            let Some(splined) = spline_entity(entity) else {
                return false;
            };
            *entity = splined;
            true
        }
        PeditOp::Decurve => {
            let Some(straight) = decurve_entity(entity) else {
                return false;
            };
            *entity = straight;
            true
        }
        PeditOp::SetMeshClosedM(closed) => match entity {
            EntityType::PolygonMesh(mesh) => {
                if mesh.is_closed_m() == *closed {
                    return false;
                }
                mesh.flags.set(
                    document::entities::polygon_mesh::PolygonMeshFlags::CLOSED_M,
                    *closed,
                );
                true
            }
            _ => false,
        },
        PeditOp::SetMeshClosedN(closed) => match entity {
            EntityType::PolygonMesh(mesh) => {
                if mesh.is_closed_n() == *closed {
                    return false;
                }
                mesh.flags.set(
                    document::entities::polygon_mesh::PolygonMeshFlags::CLOSED_N,
                    *closed,
                );
                true
            }
            _ => false,
        },
        PeditOp::SetMeshSmooth {
            smooth,
            m_density,
            n_density,
        } => match entity {
            EntityType::PolygonMesh(mesh) => {
                let mut changed = mesh.smooth_type != *smooth;
                mesh.smooth_type = *smooth;
                if mesh.smooth_type != document::entities::polygon_mesh::SurfaceSmoothType::NoSmooth
                {
                    let m_density = (*m_density).clamp(2, 200);
                    let n_density = (*n_density).clamp(2, 200);
                    if mesh.m_smooth_density != m_density {
                        mesh.m_smooth_density = m_density;
                        changed = true;
                    }
                    if mesh.n_smooth_density != n_density {
                        mesh.n_smooth_density = n_density;
                        changed = true;
                    }
                }
                changed
            }
            _ => false,
        },
        PeditOp::MoveMeshVertex { index, point } => match entity {
            EntityType::PolygonMesh(mesh) => {
                if !point.is_finite() {
                    return false;
                }
                let Some(vertex) = mesh.vertices.get_mut(*index) else {
                    return false;
                };
                if vertex.location.x == point.x
                    && vertex.location.y == point.y
                    && vertex.location.z == point.z
                {
                    return false;
                }
                vertex.location = document::types::Vector3::new(point.x, point.y, point.z);
                true
            }
            _ => false,
        },
        // Handled by the driver (it replaces the entity, not edits in place).
        PeditOp::ConvertToPolyline => false,
    }
}

/// PEDIT on a 3D polyline, which has vertices in space and no more. Edits work
/// on the vertices the user placed, and a spline fit follows them.
fn apply_pedit_3d(polyline: &mut document::entities::Polyline3D, op: &PeditOp) -> bool {
    use document::entities::Vertex3DPolyline;
    match op {
        PeditOp::EditVertex {
            index,
            point,
            insert,
        } => {
            if !point.is_finite() {
                return false;
            }
            let position = Vector3::new(point.x, point.y, point.z);
            edit_polyline3d_controls(polyline, |vertices| {
                let Some(vertex) = vertices.get_mut(*index) else {
                    return false;
                };
                if *insert {
                    let mut added = Vertex3DPolyline::new(position);
                    added.layer = vertex.layer.clone();
                    vertices.insert(index + 1, added);
                } else {
                    vertex.position = position;
                }
                true
            })
        }
        PeditOp::Reverse => edit_polyline3d_controls(polyline, |vertices| {
            vertices.reverse();
            true
        }),
        PeditOp::SetClosed(closed) => {
            if *closed && polyline3d_control_vertex_count(polyline) < 3 {
                return false;
            }
            let mut result = polyline.clone();
            result.flags.closed = *closed;
            let changed = edit_polyline3d_controls(&mut result, |_| true);
            if changed {
                *polyline = result;
            }
            changed
        }
        PeditOp::Spline => match spline_polyline3d(polyline) {
            Some(fitted) => {
                *polyline = fitted;
                true
            }
            None => false,
        },
        PeditOp::Decurve => {
            *polyline = decurve_polyline3d(polyline);
            true
        }
        _ => false,
    }
}

/// A Line or Arc as an equivalent 2-vertex LwPolyline (common carried over,
/// handle NULL for the replace flow). `None` for anything else.
pub fn convert_to_polyline(entity: &EntityType) -> Option<EntityType> {
    let mut pl = document::LwPolyline::new();
    match entity {
        EntityType::Line(l) => {
            let normal = DVec3::new(l.normal.x, l.normal.y, l.normal.z).try_normalize()?;
            let normal = Vector3::new(normal.x, normal.y, normal.z);
            let start = [l.start.x, l.start.y, l.start.z];
            let end = [l.end.x, l.end.y, l.end.z];
            let elevation = DVec3::from_array(start).dot(DVec3::new(normal.x, normal.y, normal.z));
            let plane = crate::entities::curve::ocs_plane(normal, elevation);
            let tolerance = ocs_geom::space::coplanarity_tolerance(&[start, end]);
            if !plane.contains(end, tolerance) {
                return None;
            }
            let start = plane.project(start)?;
            let end = plane.project(end)?;
            pl.common = l.common.clone();
            pl.thickness = l.thickness;
            pl.elevation = elevation;
            pl.normal = normal;
            pl.vertices = vec![
                LwVertex::new(Vector2::new(start[0], start[1])),
                LwVertex::new(Vector2::new(end[0], end[1])),
            ];
        }
        EntityType::Arc(a) => {
            let normal = DVec3::new(a.normal.x, a.normal.y, a.normal.z).try_normalize()?;
            pl.common = a.common.clone();
            pl.thickness = a.thickness;
            pl.elevation = a.center.z;
            pl.normal = Vector3::new(normal.x, normal.y, normal.z);
            let (sa, ea) = (a.start_angle, a.end_angle);
            let sweep = {
                let s = (ea - sa).rem_euclid(TAU);
                if s.abs() < 1e-12 {
                    TAU
                } else {
                    s
                }
            };
            let p0 = (
                a.center.x + a.radius * sa.cos(),
                a.center.y + a.radius * sa.sin(),
            );
            let p1 = (
                a.center.x + a.radius * ea.cos(),
                a.center.y + a.radius * ea.sin(),
            );
            let mut v0 = LwVertex::new(Vector2::new(p0.0, p0.1));
            v0.bulge = (sweep / 4.0).tan();
            pl.vertices = vec![v0, LwVertex::new(Vector2::new(p1.0, p1.1))];
        }
        _ => return None,
    }
    pl.common.handle = Handle::NULL;
    Some(EntityType::LwPolyline(pl))
}

#[cfg(test)]
mod convert_tests {
    use super::*;

    // PEDIT convert rebuilds the entity as a polyline; thickness must move
    // onto the new entity instead of resetting to 0 (#916).
    #[test]
    fn convert_keeps_line_thickness() {
        let mut l = document::entities::Line::new();
        l.start = document::types::Vector3::new(2.0, 3.0, 4.0);
        l.end = document::types::Vector3::new(2.0, 5.0, 6.0);
        l.normal = document::types::Vector3::new(1.0, 0.0, 0.0);
        l.thickness = 3.5;
        let Some(EntityType::LwPolyline(pl)) = convert_to_polyline(&EntityType::Line(l)) else {
            panic!("line must convert");
        };
        assert!(
            (pl.thickness - 3.5).abs() < 1e-12,
            "converted polyline must keep source thickness, got {}",
            pl.thickness
        );
        assert_eq!(pl.normal, document::types::Vector3::new(1.0, 0.0, 0.0));
        assert!((pl.elevation - 2.0).abs() < 1e-12);
    }

    #[test]
    fn convert_keeps_arc_thickness() {
        let mut a = document::entities::Arc::new();
        a.center = document::types::Vector3::new(0.0, 0.0, 4.0);
        a.normal = document::types::Vector3::new(0.0, 1.0, 0.0);
        a.radius = 5.0;
        a.start_angle = 0.0;
        a.end_angle = std::f64::consts::FRAC_PI_2;
        a.thickness = -2.0;
        let Some(EntityType::LwPolyline(pl)) = convert_to_polyline(&EntityType::Arc(a)) else {
            panic!("arc must convert");
        };
        assert!(
            (pl.thickness - (-2.0)).abs() < 1e-12,
            "converted polyline must keep negative thickness, got {}",
            pl.thickness
        );
        assert_eq!(pl.normal, document::types::Vector3::new(0.0, 1.0, 0.0));
        assert!((pl.elevation - 4.0).abs() < 1e-12);
    }
}

// ── Curve fitting ─────────────────────────────────────────────────────────

fn decurve_entity(entity: &EntityType) -> Option<EntityType> {
    let mut result = match entity {
        EntityType::LwPolyline(p) => p.clone(),
        EntityType::Polyline2D(p) => {
            let mut result = document::LwPolyline::new();
            result.common = p.common.clone();
            result.normal = p.normal;
            result.elevation = p.elevation;
            result.thickness = p.thickness;
            result.is_closed = p.flags.is_closed();
            result.plinegen = p.flags.bits() & 128 != 0;
            result.vertices = defining_vertices(p)
                .iter()
                .map(|v| {
                    let mut vertex = LwVertex::new(Vector2::new(v.location.x, v.location.y));
                    vertex.vertex_id = v.id;
                    vertex.start_width = if v.start_width == 0.0 {
                        p.start_width
                    } else {
                        v.start_width
                    };
                    vertex.end_width = if v.end_width == 0.0 {
                        p.end_width
                    } else {
                        v.end_width
                    };
                    vertex
                })
                .collect();
            result
        }
        _ => return None,
    };
    for vertex in &mut result.vertices {
        vertex.bulge = 0.0;
    }
    if let Some(width) = result.vertices.first().map(|v| v.start_width) {
        if result
            .vertices
            .iter()
            .all(|v| v.start_width == width && v.end_width == width)
        {
            result.constant_width = width;
        }
    }
    Some(EntityType::LwPolyline(result))
}

#[cfg(test)]
mod editing_tests {
    use super::*;
    use document::entities::{Polyline2D, Vertex2D};

    fn lightweight(handle: u64, points: &[[f64; 2]]) -> EntityType {
        let mut polyline = document::LwPolyline::new();
        polyline.common.handle = Handle::new(handle);
        polyline.vertices = points
            .iter()
            .map(|point| LwVertex::new(Vector2::new(point[0], point[1])))
            .collect();
        EntityType::LwPolyline(polyline)
    }

    fn command(entities: Vec<EntityType>, preselected: &[Handle]) -> PeditCommand {
        let info = entities
            .iter()
            .map(|entity| {
                (
                    entity.common().handle.value(),
                    PeditTarget {
                        is_poly: matches!(
                            entity,
                            EntityType::LwPolyline(_)
                                | EntityType::Polyline2D(_)
                                | EntityType::Polyline3D(_)
                        ),
                        convertible: matches!(entity, EntityType::Line(_) | EntityType::Arc(_)),
                        mesh_size: None,
                        mesh_closed: None,
                    },
                )
            })
            .collect();
        PeditCommand::new(info, 0, 6, 6)
            .with_preselection(preselected)
            .with_entities(entities)
    }

    #[test]
    fn tangent_accepts_a_typed_angle_and_forwards_it_to_fit() {
        let handle = Handle::new(1);
        let mut command = command(
            vec![lightweight(1, &[[0.0, 0.0], [1.0, 1.0], [2.0, 0.0]])],
            &[handle],
        );
        assert!(matches!(
            command.on_text_input("E"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            command.on_text_input("T"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(command.input_kind().wants_text());
        assert!(matches!(
            command.on_text_input("90"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            command.on_text_input("X"),
            Some(CmdResult::NeedPoint)
        ));

        let Some(CmdResult::Edit(DocumentEdit::PeditOp {
            op: PeditOp::FitWithTangents(values),
            ..
        })) = command.on_text_input("F")
        else {
            panic!("expected the tangent constraint to be forwarded to Fit");
        };
        assert_eq!(values.len(), 1);
        assert_eq!(values[0].0, 0);
        assert!((values[0].1 - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    }

    #[test]
    fn global_width_applies_to_both_polyline_representations() {
        let mut heavy = Polyline2D::new();
        heavy.start_width = 1.0;
        heavy.end_width = 2.0;
        heavy.vertices = vec![
            Vertex2D::new(Vector3::new(0.0, 0.0, 0.0)),
            Vertex2D::new(Vector3::new(1.0, 0.0, 0.0)),
        ];
        let mut entity = EntityType::Polyline2D(Box::new(heavy));
        assert!(apply_pedit(&mut entity, &PeditOp::SetWidth(3.5)));
        let EntityType::Polyline2D(polyline) = &entity else {
            unreachable!()
        };
        assert_eq!((polyline.start_width, polyline.end_width), (3.5, 3.5));
        assert!(polyline
            .vertices
            .iter()
            .all(|vertex| vertex.start_width == 3.5 && vertex.end_width == 3.5));
        assert!(!apply_pedit(&mut entity, &PeditOp::SetWidth(f64::NAN)));
    }

    #[test]
    fn vertex_ranges_preserve_complete_endpoint_records() {
        let mut entity = lightweight(
            7,
            &[[0.0, 0.0], [1.0, 0.0], [2.0, 1.0], [3.0, 1.0], [4.0, 0.0]],
        );
        let EntityType::LwPolyline(polyline) = &mut entity else {
            unreachable!()
        };
        for (index, vertex) in polyline.vertices.iter_mut().enumerate() {
            vertex.bulge = index as f64 / 10.0;
            vertex.start_width = index as f64 + 0.25;
            vertex.end_width = index as f64 + 0.75;
        }

        let split = edit_vertex_range(&entity, 1, 3, true).unwrap();
        assert_eq!(split.len(), 2);
        let EntityType::LwPolyline(first) = &split[0] else {
            unreachable!()
        };
        let EntityType::LwPolyline(second) = &split[1] else {
            unreachable!()
        };
        assert_eq!(first.vertices.len(), 2);
        assert_eq!(second.vertices.len(), 2);
        assert_eq!(first.vertices[1].end_width, 1.75);
        assert_eq!(second.vertices[0].bulge, 0.3);
        assert_eq!(second.vertices[0].start_width, 3.25);

        let straightened = edit_vertex_range(&entity, 1, 3, false).unwrap();
        let EntityType::LwPolyline(straightened) = &straightened[0] else {
            unreachable!()
        };
        assert_eq!(straightened.vertices.len(), 4);
        assert_eq!(straightened.vertices[1].bulge, 0.0);
        assert_eq!(straightened.vertices[1].start_width, 1.25);
        assert_eq!(straightened.vertices[1].end_width, 1.75);
        assert!(edit_vertex_range(&entity, 0, 0, true).is_none());
    }

    #[test]
    fn fit_and_decurve_preserve_plane_identity_and_uniform_width() {
        let mut entity = lightweight(9, &[[0.0, 0.0], [1.0, 1.0], [2.0, 0.0]]);
        let EntityType::LwPolyline(polyline) = &mut entity else {
            unreachable!()
        };
        polyline.constant_width = 2.0;
        polyline.elevation = 4.0;
        polyline.thickness = -1.5;
        polyline.normal = Vector3::new(0.0, 0.0, 1.0);

        assert!(apply_pedit(
            &mut entity,
            &PeditOp::FitWithTangents(vec![(0, 0.0)])
        ));
        let EntityType::Polyline2D(fitted) = &entity else {
            panic!("Fit must use the legacy fitted representation")
        };
        assert_eq!(fitted.common.handle, Handle::new(9));
        assert_eq!(fitted.elevation, 4.0);
        assert_eq!(fitted.thickness, -1.5);
        assert!(fitted.vertices.len() > 3);
        assert!(fitted.vertices[0].flags.bits() & 2 != 0);

        assert!(apply_pedit(&mut entity, &PeditOp::Decurve));
        let EntityType::LwPolyline(straight) = &entity else {
            panic!("Decurve must restore a lightweight polyline")
        };
        assert_eq!(straight.common.handle, Handle::new(9));
        assert_eq!(straight.constant_width, 2.0);
        assert_eq!(straight.vertices.len(), 3);
        assert!(straight.vertices.iter().all(|vertex| vertex.bulge == 0.0));
    }

    #[test]
    fn multiple_decline_and_fuzz_join_keep_the_command_active() {
        *JOIN_TYPE.with(|value| *value).lock().unwrap_or_else(|error| error.into_inner()) = JoinType::Extend;
        let mut line = document::entities::Line::new();
        line.common.handle = Handle::new(11);
        let mut arc = document::entities::Arc::new();
        arc.common.handle = Handle::new(12);
        let mut declined = command(
            vec![EntityType::Line(line), EntityType::Arc(arc)],
            &[Handle::new(11), Handle::new(12)],
        );
        assert!(matches!(
            declined.on_text_input("N"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(declined.needs_entity_pick());

        let handles = [Handle::new(21), Handle::new(22)];
        let mut joined = command(
            vec![
                lightweight(21, &[[0.0, 0.0], [1.0, 0.0]]),
                lightweight(22, &[[1.0, 0.0], [2.0, 0.0]]),
            ],
            &handles,
        );
        assert!(matches!(
            joined.on_text_input("J"),
            Some(CmdResult::NeedPoint)
        ));
        let Some(CmdResult::Edit(DocumentEdit::PeditOp {
            op: PeditOp::JoinSelection(selected, fuzz, kind),
            ..
        })) = joined.on_text_input("0.25")
        else {
            panic!("expected a source-directed multiple join");
        };
        assert_eq!(selected, handles);
        assert_eq!(fuzz, 0.25);
        assert_eq!(kind, JoinType::Extend);

        let mut remembered = command(
            vec![
                lightweight(21, &[[0.0, 0.0], [1.0, 0.0]]),
                lightweight(22, &[[1.0, 0.0], [2.0, 0.0]]),
            ],
            &handles,
        );
        assert!(matches!(
            remembered.on_text_input("J"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(remembered.prompt().contains("<0.2500>"));
        *JOIN_FUZZ.with(|value| *value).lock().unwrap_or_else(|error| error.into_inner()) = 0.0;
    }

    #[test]
    fn join_fuzz_extends_only_supported_straight_terminals_within_the_limit() {
        let source = lightweight(31, &[[0.0, 0.0], [1.0, 0.0]]);
        let candidate = lightweight(32, &[[2.0, 2.0], [2.0, 1.0]]);
        let candidates = [(Handle::new(32), &candidate)];

        assert!(
            join_selection_extend(&source, &candidates, 0.99, JoinType::Extend, None).is_none()
        );
        let (joined, consumed) =
            join_selection_extend(&source, &candidates, 1.0, JoinType::Extend, None).unwrap();
        assert_eq!(consumed, vec![Handle::new(32)]);
        let EntityType::LwPolyline(joined) = joined else {
            panic!("expected a lightweight polyline");
        };
        assert_eq!(joined.common.handle, Handle::new(31));
        let points: Vec<_> = joined
            .vertices
            .iter()
            .map(|vertex| [vertex.location.x, vertex.location.y])
            .collect();
        assert_eq!(points, vec![[0.0, 0.0], [2.0, 0.0], [2.0, 2.0]]);

        let mut curved = source.clone();
        let EntityType::LwPolyline(polyline) = &mut curved else {
            unreachable!()
        };
        polyline.vertices[0].bulge = 0.25;
        assert!(join_selection_extend(&curved, &candidates, 2.0, JoinType::Extend, None).is_none());

        let parallel = lightweight(33, &[[2.0, 1.0], [1.0, 1.0]]);
        assert!(join_selection_extend(
            &source,
            &[(Handle::new(33), &parallel)],
            2.0,
            JoinType::Extend,
            None,
        )
        .is_none());
    }

    #[test]
    fn add_join_inserts_a_connector_without_moving_endpoints() {
        let source = lightweight(41, &[[0.0, 0.0], [1.0, 0.0]]);
        let candidate = lightweight(42, &[[3.0, 0.0], [4.0, 0.0]]);
        let (joined, consumed) = join_selection_extend(
            &source,
            &[(Handle::new(42), &candidate)],
            0.1,
            JoinType::Add,
            Some(2.0),
        )
        .unwrap();
        assert_eq!(consumed, vec![Handle::new(42)]);
        let EntityType::LwPolyline(joined) = joined else {
            panic!("expected polyline")
        };
        let points: Vec<_> = joined
            .vertices
            .iter()
            .map(|vertex| [vertex.location.x, vertex.location.y])
            .collect();
        assert_eq!(points, vec![[0.0, 0.0], [1.0, 0.0], [3.0, 0.0], [4.0, 0.0]]);
    }

    #[test]
    fn connector_distance_accepts_a_shared_non_xy_plane() {
        let mut first = lightweight(51, &[[0.0, 0.0], [1.0, 0.0]]);
        let mut second = lightweight(52, &[[3.0, 0.0], [4.0, 0.0]]);
        for entity in [&mut first, &mut second] {
            let EntityType::LwPolyline(polyline) = entity else {
                unreachable!()
            };
            polyline.normal = Vector3::new(0.0, 1.0, 0.0);
            polyline.elevation = 5.0;
        }
        let distance = selection_connector_distance(
            &[(Handle::new(51), first), (Handle::new(52), second)],
            0.1,
        )
        .unwrap();
        assert!((distance - 0.4).abs() < 1e-12, "{distance}");
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration { names: &["PEDIT"] }); // PeditCommand

/// Extend straight terminal spans before reusing the ordinary source join.
/// Curved terminal spans and unsupported representations remain unchanged.
pub fn join_selection_extend(
    source: &EntityType,
    candidates: &[(Handle, &EntityType)],
    fuzz: f64,
    kind: JoinType,
    connector_distance: Option<f64>,
) -> Option<(EntityType, Vec<Handle>)> {
    fn endpoint(entity: &EntityType, start: bool) -> Option<[[f64; 3]; 2]> {
        let (points, normal, elevation) = match entity {
            EntityType::LwPolyline(p) if !p.is_closed && p.vertices.len() >= 2 => {
                let n = p.vertices.len();
                let segment = if start { 0 } else { n - 2 };
                if p.vertices[segment].bulge != 0.0 {
                    return None;
                }
                let indices = if start { [1, 0] } else { [n - 2, n - 1] };
                (
                    indices.map(|i| [p.vertices[i].location.x, p.vertices[i].location.y]),
                    p.normal,
                    p.elevation,
                )
            }
            EntityType::Polyline2D(p) if !p.is_closed() && p.vertices.len() >= 2 => {
                let n = p.vertices.len();
                let segment = if start { 0 } else { n - 2 };
                if p.vertices[segment].bulge != 0.0 {
                    return None;
                }
                let indices = if start { [1, 0] } else { [n - 2, n - 1] };
                (
                    indices.map(|i| [p.vertices[i].location.x, p.vertices[i].location.y]),
                    p.normal,
                    p.elevation,
                )
            }
            _ => return None,
        };
        let plane = crate::entities::curve::ocs_plane(normal, elevation);
        Some(points.map(|point| plane.point_at(point)))
    }
    fn move_endpoint(entity: &mut EntityType, start: bool, point: [f64; 3]) -> Option<()> {
        match entity {
            EntityType::LwPolyline(p) => {
                let local =
                    crate::entities::curve::ocs_plane(p.normal, p.elevation).project(point)?;
                let index = if start {
                    0
                } else {
                    p.vertices.len().checked_sub(1)?
                };
                p.vertices[index].location = Vector2::new(local[0], local[1]);
            }
            EntityType::Polyline2D(p) => {
                let local =
                    crate::entities::curve::ocs_plane(p.normal, p.elevation).project(point)?;
                let index = if start {
                    0
                } else {
                    p.vertices.len().checked_sub(1)?
                };
                p.vertices[index].location.x = local[0];
                p.vertices[index].location.y = local[1];
            }
            _ => return None,
        }
        Some(())
    }
    let mut result = source.clone();
    let mut consumed = Vec::new();
    loop {
        let mut progress = false;
        for (handle, candidate) in candidates {
            if consumed.contains(handle) {
                continue;
            }
            let mut joined = super::join::join_to_source(&result, &[(*handle, *candidate)])
                .map(|(entity, _)| entity);
            if joined.is_none()
                && fuzz > 0.0
                && fuzz.is_finite()
                && (kind == JoinType::Extend || connector_distance.is_some())
            {
                let a_ends = [false, true]
                    .into_iter()
                    .filter_map(|start| endpoint(&result, start).map(|points| (start, points)))
                    .collect::<Vec<_>>();
                let b_ends = [true, false]
                    .into_iter()
                    .filter_map(|start| endpoint(candidate, start).map(|points| (start, points)))
                    .collect::<Vec<_>>();
                let a_points = a_ends.iter().map(|(_, points)| *points).collect::<Vec<_>>();
                let b_points = b_ends.iter().map(|(_, points)| *points).collect::<Vec<_>>();
                if let Some((a_index, b_index, joint)) =
                    ocs_geom::space::endpoint_join::closest_line_end_join(
                        &a_points,
                        &b_points,
                        fuzz,
                        connector_distance.unwrap_or(0.0),
                        kind,
                    )
                {
                    let (a_start, a_points) = a_ends[a_index];
                    let (b_start, b_points) = b_ends[b_index];
                    let mut a = result.clone();
                    let mut b = (*candidate).clone();
                    let joined_pair = if let Some(point) = joint {
                        if move_endpoint(&mut a, a_start, point).is_none()
                            || move_endpoint(&mut b, b_start, point).is_none()
                        {
                            continue;
                        }
                        super::join::join_to_source(&a, &[(*handle, &b)])
                    } else {
                        let mut line = document::entities::Line::new();
                        line.start = Vector3::new(a_points[1][0], a_points[1][1], a_points[1][2]);
                        line.end = Vector3::new(b_points[1][0], b_points[1][1], b_points[1][2]);
                        match &a {
                            EntityType::LwPolyline(p) => {
                                line.normal = p.normal;
                                line.thickness = p.thickness;
                            }
                            EntityType::Polyline2D(p) => {
                                line.normal = p.normal;
                                line.thickness = p.thickness;
                            }
                            _ => continue,
                        }
                        let connector = EntityType::Line(line);
                        super::join::join_to_source(
                            &a,
                            &[(Handle::NULL, &connector), (*handle, &b)],
                        )
                        .filter(|(_, used)| used.contains(handle))
                    };
                    if let Some((entity, _)) = joined_pair {
                        joined = Some(entity);
                    }
                }
            }
            if let Some(mut entity) = joined {
                *entity.common_mut() = source.common().clone();
                result = entity;
                consumed.push(*handle);
                progress = true;
            }
        }
        if !progress {
            break;
        }
    }
    (!consumed.is_empty()).then_some((result, consumed))
}

/// Compute the connector search distance once from the complete selected set.
/// Unsupported, curved or noncoplanar paths disable nonzero Add/Both joining.
pub fn selection_connector_distance(entities: &[(Handle, EntityType)], fuzz: f64) -> Option<f64> {
    let mut curves = Vec::new();
    for (_, entity) in entities {
        let (vertices, normal, z) = match entity {
            EntityType::LwPolyline(p)
                if !p.is_closed
                    && p.vertices.len() >= 2
                    && p.vertices.iter().all(|v| v.bulge == 0.0) =>
            {
                (
                    p.vertices
                        .iter()
                        .map(|v| [v.location.x, v.location.y])
                        .collect::<Vec<_>>(),
                    &p.normal,
                    p.elevation,
                )
            }
            EntityType::Polyline2D(p)
                if !p.is_closed()
                    && p.vertices.len() >= 2
                    && p.vertices.iter().all(|v| v.bulge == 0.0) =>
            {
                (
                    p.vertices
                        .iter()
                        .map(|v| [v.location.x, v.location.y])
                        .collect::<Vec<_>>(),
                    &p.normal,
                    p.elevation,
                )
            }
            _ => return None,
        };
        if !z.is_finite() {
            return None;
        }
        let plane = crate::entities::curve::ocs_plane(*normal, z);
        let normal = ocs_geom::space::Vec3::from(plane.normal()?);
        let points = vertices
            .into_iter()
            .map(|point| plane.point_at(point))
            .collect::<Vec<_>>();
        curves.push((normal, points));
    }
    let (normal, _) = curves.first()?;
    if curves
        .iter()
        .any(|(candidate, _)| normal.cross(*candidate).length() > 1e-9)
    {
        return None;
    }
    let world = curves
        .iter()
        .flat_map(|(_, points)| points.iter().copied())
        .collect::<Vec<_>>();
    let tolerance = ocs_geom::space::coplanarity_tolerance(&world);
    let shared = crate::entities::curve::ocs_plane(
        Vector3::new(normal.x, normal.y, normal.z),
        ocs_geom::space::Vec3::from(world[0]).dot(*normal),
    );
    if world
        .iter()
        .any(|point| !shared.contains(*point, tolerance))
    {
        return None;
    }
    let points = world
        .into_iter()
        .map(|point| shared.project(point))
        .collect::<Option<Vec<_>>>()?;
    ocs_geom::space::endpoint_join::planar_connector_distance(&points, fuzz)
}

#[cfg(test)]
mod spline_fit_closing_tests {
    use super::*;
    use crate::entities::polyline::spline_fit_polyline2d;
    use crate::entities::traits::PropertyEditable;
    use document::entities::{Polyline2D, Vertex2D};

    fn fitted(closed: bool) -> Polyline2D {
        let mut polyline = Polyline2D::new();
        polyline.vertices = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]
            .iter()
            .map(|c| Vertex2D::new(Vector3::new(c[0], c[1], 0.0)))
            .collect();
        polyline.flags.set_closed(closed);
        assert!(spline_fit_polyline2d(&mut polyline, 3, 8));
        polyline
    }

    fn assert_same(got: &Polyline2D, wanted: &Polyline2D) {
        assert_eq!(got.is_closed(), wanted.is_closed());
        assert_eq!(got.vertices.len(), wanted.vertices.len());
        for (a, b) in got.vertices.iter().zip(&wanted.vertices) {
            assert!((a.location - b.location).length() < 1e-9, "{:?} {:?}", a, b);
        }
    }

    /// Closing or opening a spline-fit polyline closes or opens its curve, not
    /// the chain of points the curve had before.
    #[test]
    fn closing_and_opening_fit_the_spline_again() {
        for closed in [true, false] {
            let wanted = fitted(closed);
            let mut entity = EntityType::Polyline2D(Box::new(fitted(!closed)));
            assert!(apply_pedit(&mut entity, &PeditOp::SetClosed(closed)));
            let EntityType::Polyline2D(got) = &entity else {
                panic!("expected a 2D polyline");
            };
            assert_same(got, &wanted);

            let mut edited = fitted(!closed);
            edited.apply_geom_prop("pl2_closed", if closed { "true" } else { "false" });
            assert_same(&edited, &wanted);
        }
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;
    use crate::modules::draw::draw::typed_units_tests::in_units;

    fn pedit() -> PeditCommand {
        PeditCommand::new(HashMap::default(), 0, 6, 6)
    }

    /// PEDIT reads its widths and fuzz distance as lengths and a vertex tangent
    /// as a direction.
    #[test]
    fn pedit_reads_widths_fuzz_and_tangent() {
        in_units(4, || {
            let mut command = pedit();
            command.target = Some(Handle::new(7));
            command.mode = Mode::AwaitWidth;
            match command.on_text_input("1cm") {
                Some(CmdResult::Edit(DocumentEdit::PeditOp {
                    op: PeditOp::SetWidth(w),
                    ..
                })) => assert_eq!(w, 10.0),
                _ => panic!("expected a width"),
            }

            let mut command = pedit();
            command.mode = Mode::PolyWidthStart(0, 0.0);
            let _ = command.on_text_input("1cm");
            assert!(matches!(command.mode, Mode::PolyWidthEnd(0, w) if w == 10.0));

            let mut command = pedit();
            command.mode = Mode::MultipleJoin;
            let _ = command.on_text_input("1cm");
            assert_eq!(command.join_fuzz, 10.0);
        });
        // A tangent counts from ANGBASE: 0 with ANGBASE at 90 degrees is up.
        let saved = crate::entities::common::unit_context();
        crate::entities::common::set_unit_context(crate::entities::common::UnitContext {
            angbase: std::f64::consts::FRAC_PI_2,
            ..saved
        });
        let mut command = pedit();
        command.mode = Mode::PolyTangent(0);
        assert!(
            command.on_text_input("5,5").is_none(),
            "a typed point is left to on_point"
        );
        let _ = command.on_text_input("0");
        crate::entities::common::set_unit_context(saved);
        let tangent = command.vertex_tangents.get(&0).copied().unwrap_or(f64::NAN);
        assert!(
            (tangent - std::f64::consts::FRAC_PI_2).abs() < 1e-12,
            "{tangent}"
        );
    }
}

#[cfg(test)]
#[path = "pedit_prompt_units_tests.rs"]
mod pedit_prompt_units_tests;

#[cfg(test)]
mod space_polyline_tests {
    use super::*;
    use crate::entities::polyline::polyline3d_controls;
    use document::entities::Polyline3D;

    const CORNERS: [[f64; 3]; 4] =
        [[0.0, 0.0, 0.0], [10.0, 0.0, 5.0], [20.0, 10.0, 5.0], [30.0, 0.0, 9.0]];

    fn space_polyline() -> EntityType {
        let mut polyline =
            Polyline3D::from_points(CORNERS.iter().map(|p| Vector3::new(p[0], p[1], p[2])).collect());
        polyline.common.handle = Handle::new(1);
        EntityType::Polyline3D(Box::new(polyline))
    }

    fn polyline(entity: &EntityType) -> &Polyline3D {
        let EntityType::Polyline3D(polyline) = entity else {
            panic!("expected a 3D polyline")
        };
        polyline
    }

    fn corners(entity: &EntityType) -> Vec<[f64; 3]> {
        polyline3d_controls(polyline(entity))
            .iter()
            .map(|v| [v.position.x, v.position.y, v.position.z])
            .collect()
    }

    #[test]
    fn a_3d_polyline_is_closed_reversed_and_gets_vertices() {
        let mut entity = space_polyline();
        assert!(apply_pedit(&mut entity, &PeditOp::SetClosed(true)));
        assert!(polyline(&entity).is_closed());
        assert!(apply_pedit(&mut entity, &PeditOp::SetClosed(false)));
        assert!(!polyline(&entity).is_closed());

        let insert = PeditOp::EditVertex {
            index: 0,
            point: DVec3::new(5.0, 1.0, 7.0),
            insert: true,
        };
        assert!(apply_pedit(&mut entity, &insert));
        assert_eq!(corners(&entity)[1], [5.0, 1.0, 7.0]);
        assert_eq!(corners(&entity).len(), 5);

        assert!(apply_pedit(&mut entity, &PeditOp::Reverse));
        assert_eq!(corners(&entity)[0], CORNERS[3]);
        assert_eq!(corners(&entity)[4], CORNERS[0]);
        // It has no widths and no arcs.
        assert!(!apply_pedit(&mut entity, &PeditOp::SetWidth(2.0)));
        assert!(!apply_pedit(&mut entity, &PeditOp::Fit));
    }

    #[test]
    fn a_splined_3d_polyline_follows_its_vertices_and_goes_back() {
        let mut entity = space_polyline();
        assert!(apply_pedit(&mut entity, &PeditOp::Spline));
        assert!(polyline(&entity).flags.spline_fit);
        assert!(polyline(&entity).vertices.len() > 8);
        assert_eq!(corners(&entity), CORNERS);

        let to = PeditOp::EditVertex {
            index: 3,
            point: DVec3::new(30.0, 0.0, 20.0),
            insert: false,
        };
        assert!(apply_pedit(&mut entity, &to));
        let end = polyline(&entity).vertices.last().unwrap().position;
        assert!((end - Vector3::new(30.0, 0.0, 20.0)).length() < 1.0e-9, "{end:?}");

        assert!(apply_pedit(&mut entity, &PeditOp::Decurve));
        assert!(!polyline(&entity).flags.spline_fit);
        assert_eq!(polyline(&entity).vertices.len(), 4);
    }

    #[test]
    fn a_3d_polyline_is_straightened_and_broken_at_its_vertices() {
        let entity = space_polyline();
        let straight = edit_vertex_range(&entity, 0, 2, false).expect("straightened");
        assert_eq!(corners(&straight[0]), [CORNERS[0], CORNERS[2], CORNERS[3]]);
        let pieces = edit_vertex_range(&entity, 1, 2, true).expect("broken");
        assert_eq!(corners(&pieces[0]), CORNERS[..2]);
        assert_eq!(corners(&pieces[1]), CORNERS[2..]);
    }

    /// PEDIT accepts one, and offers it only what it can have.
    #[test]
    fn pedit_offers_a_3d_polyline_what_it_can_have() {
        let target = PeditTarget {
            is_poly: true,
            convertible: false,
            mesh_size: None,
            mesh_closed: None,
        };
        let mut command = PeditCommand::new([(1, target)].into_iter().collect(), 0, 6, 6)
            .with_preselection(&[Handle::new(1)])
            .with_entities(vec![space_polyline()]);
        let keywords = |command: &PeditCommand| {
            command.options().iter().map(|o| o.keyword.clone()).collect::<Vec<_>>()
        };
        let offered = keywords(&command);
        for keyword in ["W", "F", "L"] {
            assert!(!offered.iter().any(|o| o == keyword), "{offered:?}");
        }
        for keyword in ["C", "J", "S", "D", "R"] {
            assert!(offered.iter().any(|o| o == keyword), "{offered:?}");
        }
        assert_eq!(command.vertex_count(), 4);
        let _ = command.on_text_input("E");
        let offered = keywords(&command);
        assert!(!offered.iter().any(|o| o == "T" || o == "W"), "{offered:?}");
        assert!(offered.iter().any(|o| o == "M"), "{offered:?}");
    }
}
