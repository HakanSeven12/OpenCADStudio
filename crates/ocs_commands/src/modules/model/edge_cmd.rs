
use document::Handle;
use glam::DVec3;
use ocs_solid::model::Brep;

use crate::command::{
    CadCommand, CmdOption, CmdResult, DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec,
};
use crate::scene::model::wire_model::WireModel;
use crate::command::result::DocumentEdit;

thread_local! {

    static FILLET_RADIUS_BITS: std::cell::Cell<u64> = const { std::cell::Cell::new(1.0f64.to_bits()) };

}

fn fillet_radius() -> f64 {
    f64::from_bits(FILLET_RADIUS_BITS.get())
}

fn set_fillet_radius(value: f64) {
    FILLET_RADIUS_BITS.set(value.to_bits());
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EdgeOperation {
    Fillet,
    Chamfer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EdgeSelectionMode {
    Edge,
    Chain,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EdgeStep {
    Selecting,
    PickingLoop,
    LoopConfirm,
    PreviewConfirm,
    Radius,
    Expression,
    ChamferDistance1,
    ChamferDistance2,
}

pub struct SolidEdgeCommand {
    operation: EdgeOperation,
    target: Option<Handle>,
    bodies: Vec<(Handle, Brep)>,
    handle: Option<Handle>,
    selected_edges: Vec<u32>,
    base_face: Option<u32>,
    selection_batches: Vec<(Vec<u32>, DVec3)>,
    selection_mode: EdgeSelectionMode,
    step: EdgeStep,
    value_return: EdgeStep,
    expression_return: EdgeStep,
    loop_candidates: Vec<(u32, Vec<u32>)>,
    loop_index: usize,
    last_pick: Option<DVec3>,
    default_value: f64,
    other_value: f64,
    preview_color: [f32; 4],
    preview_wires: Vec<WireModel>,
    preview_hidden: Vec<Handle>,
}

impl SolidEdgeCommand {
    pub fn new(
        operation: EdgeOperation,
        target: Option<Handle>,
        bodies: Vec<(Handle, Brep)>,
        preview_color: [f32; 4],
    ) -> Self {
        Self {
            operation,
            target,
            bodies,
            handle: None,
            selected_edges: Vec::new(),
            base_face: None,
            selection_batches: Vec::new(),
            selection_mode: EdgeSelectionMode::Edge,
            step: EdgeStep::Selecting,
            value_return: EdgeStep::Selecting,
            expression_return: EdgeStep::Radius,
            loop_candidates: Vec::new(),
            loop_index: 0,
            last_pick: None,
            default_value: if operation == EdgeOperation::Fillet {
                fillet_radius()
            } else {
                1.0
            },
            other_value: 1.0,
            preview_color,
            preview_wires: Vec::new(),
            preview_hidden: Vec::new(),
        }
    }

    pub fn new_chamfer(
        target: Option<Handle>,
        bodies: Vec<(Handle, Brep)>,
        preview_color: [f32; 4],
        distances: (f64, f64),
    ) -> Self {
        let mut command = Self::new(EdgeOperation::Chamfer, target, bodies, preview_color);
        command.default_value = positive_default(distances.0);
        command.other_value = positive_default(distances.1);
        command
    }

    pub fn chamfer_distances(&self) -> (f64, f64) {
        (self.default_value, self.other_value)
    }

    fn body(&self, handle: Handle) -> Option<&Brep> {
        self.bodies
            .iter()
            .find_map(|(candidate, body)| (*candidate == handle).then_some(body))
    }

    fn active_body(&self) -> Option<(Handle, &Brep)> {
        let handle = self.handle?;
        self.body(handle).map(|body| (handle, body))
    }

    fn pick_allowed(&self, handle: Handle) -> bool {
        !handle.is_null()
            && self.target.is_none_or(|target| target == handle)
            && self.handle.is_none_or(|selected| selected == handle)
            && self.body(handle).is_some()
    }

    fn add_batch(&mut self, edges: Vec<u32>, anchor: DVec3) -> bool {
        let batch = edges
            .into_iter()
            .filter(|edge| !self.selected_edges.contains(edge))
            .collect::<Vec<_>>();
        if batch.is_empty() {
            return false;
        }
        self.selected_edges.extend(batch.iter().copied());
        self.selection_batches.push((batch, anchor));
        true
    }

    fn current_loop(&self) -> Option<&[u32]> {
        self.loop_candidates
            .get(self.loop_index)
            .map(|(_, edges)| edges.as_slice())
    }

    fn current_loop_face(&self) -> Option<u32> {
        self.loop_candidates
            .get(self.loop_index)
            .map(|(face, _)| *face)
    }

    fn preview_edges(&self) -> Vec<u32> {
        let mut edges = self.selected_edges.clone();
        if self.step == EdgeStep::LoopConfirm {
            if let Some(loop_edges) = self.current_loop() {
                for edge in loop_edges {
                    if !edges.contains(edge) {
                        edges.push(*edge);
                    }
                }
            }
        }
        edges
    }

    fn preview_active(&self) -> bool {
        matches!(
            self.step,
            EdgeStep::Selecting
                | EdgeStep::PickingLoop
                | EdgeStep::LoopConfirm
                | EdgeStep::PreviewConfirm
                | EdgeStep::Radius
                | EdgeStep::Expression
                | EdgeStep::ChamferDistance1
                | EdgeStep::ChamferDistance2
        )
    }

    /// The edges picked so far (and a loop being confirmed), in the
    /// selection halo.
    fn picked_edge_halos(&self) -> Vec<WireModel> {
        let Some((_, body)) = self.active_body() else {
            return Vec::new();
        };
        self.preview_edges()
            .into_iter()
            .filter_map(|edge| ocs_solid::model::edge_points(body, edge, 48))
            .map(|points| WireModel::halo("edge-picked", points, WireModel::SELECTED))
            .collect()
    }

    fn preview_for_values(&self, value: f64, other_value: f64) -> Option<(Handle, Vec<WireModel>)> {
        if !self.preview_active() {
            return None;
        }
        let edges = self.preview_edges();
        if edges.is_empty() {
            return None;
        }
        let (handle, body) = self.active_body()?;
        let result = match self.operation {
            EdgeOperation::Fillet => ocs_solid::model::fillet(body, &edges, value).ok()?,
            EdgeOperation::Chamfer => ocs_solid::model::chamfer(
                body,
                &edges,
                self.base_face.or_else(|| self.current_loop_face())?,
                value,
                other_value,
            )
            .ok()?,
        };
        let mut wires =
            crate::scene::model::solid_model::grip_preview_wires(&result, handle, [0; 2], false);
        for wire in &mut wires {
            wire.color = self.preview_color;
            wire.name = format!("{}-{}-PREVIEW", handle.value(), self.name()).into();
        }
        (!wires.is_empty()).then_some((handle, wires))
    }

    /// The chamfer's base surface, outlined like a hovered face, so the face
    /// Distance1 is measured on shows while edges and distances are given.
    fn base_face_wires(&self) -> Vec<WireModel> {
        if self.operation != EdgeOperation::Chamfer {
            return Vec::new();
        }
        let (Some(face), Some((handle, body))) = (
            self.base_face.or_else(|| self.current_loop_face()),
            self.active_body(),
        ) else {
            return Vec::new();
        };
        crate::scene::model::solid_model::face_outline(body, face)
            .into_iter()
            .map(|points| {
                WireModel::halo(&format!("{}-CHAMFER-BASE", handle.value()), points, WireModel::hover())
            })
            .collect()
    }

    fn rebuild_preview(&mut self) {
        self.preview_wires.clear();
        self.preview_hidden.clear();
        if let Some((handle, wires)) = self.preview_for_values(self.default_value, self.other_value)
        {
            self.preview_wires = wires;
            // While edges are still being picked the source stays drawn: a
            // hidden solid leaves the pick meshes, so the next edge could not
            // be selected (#1625). The preview overlays it until confirmed.
            if !matches!(
                self.step,
                EdgeStep::Selecting | EdgeStep::PickingLoop | EdgeStep::LoopConfirm
            ) {
                self.preview_hidden.push(handle);
            }
        }
    }

    fn begin_radius(&mut self, return_to: EdgeStep) -> CmdResult {
        self.value_return = return_to;
        self.step = EdgeStep::Radius;
        self.rebuild_preview();
        CmdResult::NeedPoint
    }

    fn accept_radius(&mut self, value: f64) -> Option<CmdResult> {
        if value <= 0.0 || !value.is_finite() {
            return None;
        }
        self.default_value = value;
        if self.operation == EdgeOperation::Fillet {
            set_fillet_radius(value);
        }
        self.step = self.value_return;
        self.rebuild_preview();
        Some(CmdResult::NeedPoint)
    }

    fn begin_distances(&mut self, return_to: EdgeStep) -> CmdResult {
        self.value_return = return_to;
        self.step = EdgeStep::ChamferDistance1;
        self.rebuild_preview();
        CmdResult::NeedPoint
    }

    fn accept_distance(&mut self, value: f64) -> Option<CmdResult> {
        if value <= 0.0 || !value.is_finite() {
            return None;
        }
        match self.step {
            EdgeStep::ChamferDistance1 => {
                self.default_value = value;
                self.step = EdgeStep::ChamferDistance2;
            }
            EdgeStep::ChamferDistance2 => {
                self.other_value = value;
                self.step = self.value_return;
            }
            _ => return None,
        }
        self.rebuild_preview();
        Some(CmdResult::NeedPoint)
    }

    fn accept_loop(&mut self) -> CmdResult {
        if let (Some(edges), Some(anchor)) = (
            self.current_loop().map(|edges| edges.to_vec()),
            self.last_pick,
        ) {
            if self.operation == EdgeOperation::Chamfer && self.base_face.is_none() {
                self.base_face = self.current_loop_face();
            }
            self.add_batch(edges, anchor);
        }
        self.loop_candidates.clear();
        self.loop_index = 0;
        self.step = EdgeStep::Selecting;
        self.rebuild_preview();
        CmdResult::NeedPoint
    }

    fn finish(&self) -> CmdResult {
        let Some(handle) = self.handle else {
            return CmdResult::Cancel;
        };
        if self.selected_edges.is_empty() {
            return CmdResult::Cancel;
        }
        CmdResult::Edit(DocumentEdit::SolidEdgeBlend {
            handle,
            edges: self.selected_edges.clone(),
            base_face: self.base_face,
            value: self.default_value,
            other_value: self.other_value,
            fillet: self.operation == EdgeOperation::Fillet,
        })
    }
}

impl CadCommand for SolidEdgeCommand {
    fn name(&self) -> &'static str {
        match self.operation {
            EdgeOperation::Fillet => "FILLETEDGE",
            EdgeOperation::Chamfer => "CHAMFEREDGE",
        }
    }

    fn prompt(&self) -> String {
        match (self.operation, self.step, self.selection_mode) {
            (EdgeOperation::Chamfer, EdgeStep::Selecting, _) => {
                crate::t!("Select an edge or [Loop/Distance]:").into_owned()
            }
            (EdgeOperation::Chamfer, EdgeStep::PickingLoop, _) => {
                crate::t!("Select edge of loop or [Edge/Distance]:").into_owned()
            }
            (EdgeOperation::Chamfer, EdgeStep::PreviewConfirm, _) => {
                crate::t!("Press Enter to accept the chamfer or [Distance]:").into_owned()
            }
            (EdgeOperation::Chamfer, EdgeStep::ChamferDistance1, _) => crate::tf!(
                "Specify Distance1 or [Expression] <{}>:",
                crate::entities::prompt_values::length(self.default_value)
            )
            .into_owned(),
            (EdgeOperation::Chamfer, EdgeStep::ChamferDistance2, _) => crate::tf!(
                "Specify Distance2 or [Expression] <{}>:",
                crate::entities::prompt_values::length(self.other_value)
            )
            .into_owned(),
            (_, EdgeStep::Selecting, EdgeSelectionMode::Edge) => {
                crate::t!("Select an edge or [Chain/Loop/Radius]:").into_owned()
            }
            (_, EdgeStep::Selecting, EdgeSelectionMode::Chain) => {
                crate::t!("Select an edge chain or [Edge/Radius]:").into_owned()
            }
            (_, EdgeStep::PickingLoop, _) => {
                crate::t!("Select edge of loop or [Edge/Chain/Radius]:").into_owned()
            }
            (_, EdgeStep::LoopConfirm, _) => {
                crate::t!("Enter an option [Accept/Next] <Accept>:").into_owned()
            }
            (_, EdgeStep::PreviewConfirm, _) => {
                crate::t!("Press Enter to accept the fillet or [Radius]:").into_owned()
            }
            (_, EdgeStep::Radius, _) if self.value_return == EdgeStep::PreviewConfirm => {
                crate::tf!(
                    "Specify Radius or [Expression] <{}>:",
                    crate::entities::prompt_values::length(self.default_value)
                )
                .into_owned()
            }
            (_, EdgeStep::Radius, _) => crate::tf!(
                "Enter fillet radius or [Expression] <{}>:",
                crate::entities::prompt_values::length(self.default_value)
            )
            .into_owned(),
            (_, EdgeStep::Expression, _) => crate::t!("Enter expression:").into_owned(),
            _ => String::new(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match (self.operation, self.step, self.selection_mode) {
            (EdgeOperation::Chamfer, EdgeStep::Selecting, _) => {
                vec![CmdOption::new("Loop", "L"), CmdOption::new("Distance", "D")]
            }
            (EdgeOperation::Chamfer, EdgeStep::PickingLoop, _) => {
                vec![CmdOption::new("Edge", "E"), CmdOption::new("Distance", "D")]
            }
            (EdgeOperation::Chamfer, EdgeStep::LoopConfirm, _) => {
                vec![CmdOption::new("Accept", "A"), CmdOption::new("Next", "N")]
            }
            (EdgeOperation::Chamfer, EdgeStep::PreviewConfirm, _) => {
                vec![CmdOption::new("Distance", "D")]
            }
            (
                EdgeOperation::Chamfer,
                EdgeStep::ChamferDistance1 | EdgeStep::ChamferDistance2,
                _,
            ) => vec![CmdOption::new("Expression", "E")],
            (EdgeOperation::Fillet, EdgeStep::Selecting, EdgeSelectionMode::Edge) => vec![
                CmdOption::new("Chain", "C"),
                CmdOption::new("Loop", "L"),
                CmdOption::new("Radius", "R"),
            ],
            (EdgeOperation::Fillet, EdgeStep::Selecting, EdgeSelectionMode::Chain) => {
                vec![CmdOption::new("Edge", "E"), CmdOption::new("Radius", "R")]
            }
            (EdgeOperation::Fillet, EdgeStep::PickingLoop, _) => vec![
                CmdOption::new("Edge", "E"),
                CmdOption::new("Chain", "C"),
                CmdOption::new("Radius", "R"),
            ],
            (EdgeOperation::Fillet, EdgeStep::LoopConfirm, _) => {
                vec![CmdOption::new("Accept", "A"), CmdOption::new("Next", "N")]
            }
            (EdgeOperation::Fillet, EdgeStep::PreviewConfirm, _) => {
                vec![CmdOption::new("Radius", "R")]
            }
            (EdgeOperation::Fillet, EdgeStep::Radius, _) => {
                vec![CmdOption::new("Expression", "E")]
            }
            _ => Vec::new(),
        }
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, EdgeStep::Selecting | EdgeStep::PickingLoop)
    }

    fn on_entity_pick(&mut self, handle: Handle, point: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        if !self.pick_allowed(handle) {
            let reason = match self.handle.or(self.target).filter(|_| self.body(handle).is_some()) {
                Some(_) => crate::t!("Select an edge of the same solid."),
                None => crate::t!("Select a 3D solid or surface edge."),
            };
            return CmdResult::ReportError(reason.into_owned());
        }
        let Some(seed) = self.body(handle).and_then(|body| {
            ocs_solid::model::nearest_real_edge(body, point.to_array()).map(|(edge, _)| edge)
        }) else {
            return CmdResult::NeedPoint;
        };
        self.handle = Some(handle);
        self.last_pick = Some(point);

        if self.step == EdgeStep::PickingLoop {
            self.loop_candidates = edge_loops(self.body(handle).expect("pick body exists"), seed);
            if self.operation == EdgeOperation::Chamfer {
                if let Some(base_face) = self.base_face {
                    self.loop_candidates.retain(|(face, _)| *face == base_face);
                }
            }
            self.loop_index = 0;
            self.step = if self.loop_candidates.is_empty() {
                EdgeStep::Selecting
            } else {
                EdgeStep::LoopConfirm
            };
            self.rebuild_preview();
            return CmdResult::NeedPoint;
        }

        if self.operation == EdgeOperation::Chamfer {
            if self.base_face.is_none() {
                self.base_face = self
                    .body(handle)
                    .and_then(|body| nearest_edge_face(body, seed, point.to_array()));
            }
            let Some(base_face) = self.base_face else {
                return CmdResult::NeedPoint;
            };
            let body = self.body(handle).expect("pick body exists");
            if !edge_belongs_to_face(body, seed, base_face) {
                // The first edge has two faces, and a pick on the edge does
                // not say which: take the one all the picked edges share.
                let Some(shared) = shared_face(body, &self.selected_edges, seed) else {
                    return CmdResult::ReportError(
                        crate::t!("The edge is not on the same face as the edges already selected.").into_owned(),
                    );
                };
                self.base_face = Some(shared);
            }
            self.add_batch(vec![seed], point);
            self.rebuild_preview();
            return CmdResult::NeedPoint;
        }

        let edges = match self.selection_mode {
            EdgeSelectionMode::Edge => vec![seed],
            EdgeSelectionMode::Chain => {
                edge_chain(self.body(handle).expect("pick body exists"), seed)
            }
        };
        self.add_batch(edges, point);
        self.rebuild_preview();
        CmdResult::NeedPoint
    }

    fn on_point(&mut self, point: DVec3) -> CmdResult {
        if !matches!(
            self.step,
            EdgeStep::Radius | EdgeStep::ChamferDistance1 | EdgeStep::ChamferDistance2
        ) {
            return CmdResult::NeedPoint;
        }
        let Some(anchor) = self.last_pick else {
            return CmdResult::NeedPoint;
        };
        let value = point.distance(anchor);
        if value <= 0.0 || !value.is_finite() {
            return CmdResult::NeedPoint;
        }
        match self.step {
            EdgeStep::Radius => self.accept_radius(value).unwrap_or(CmdResult::NeedPoint),
            EdgeStep::ChamferDistance1 | EdgeStep::ChamferDistance2 => {
                self.accept_distance(value).unwrap_or(CmdResult::NeedPoint)
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let keyword = text.trim().to_ascii_uppercase();
        if self.operation == EdgeOperation::Chamfer {
            return match self.step {
                EdgeStep::Selecting => match keyword.as_str() {
                    "L" | "LOOP" => {
                        self.step = EdgeStep::PickingLoop;
                        Some(CmdResult::NeedPoint)
                    }
                    "D" | "DISTANCE" => Some(self.begin_distances(EdgeStep::Selecting)),
                    _ => None,
                },
                EdgeStep::PickingLoop => match keyword.as_str() {
                    "E" | "EDGE" => {
                        self.step = EdgeStep::Selecting;
                        Some(CmdResult::NeedPoint)
                    }
                    "D" | "DISTANCE" => Some(self.begin_distances(EdgeStep::PickingLoop)),
                    _ => None,
                },
                EdgeStep::LoopConfirm => match keyword.as_str() {
                    "A" | "ACCEPT" => Some(self.accept_loop()),
                    "N" | "NEXT" if !self.loop_candidates.is_empty() => {
                        self.loop_index = (self.loop_index + 1) % self.loop_candidates.len();
                        self.rebuild_preview();
                        Some(CmdResult::NeedPoint)
                    }
                    _ => None,
                },
                EdgeStep::PreviewConfirm => match keyword.as_str() {
                    "D" | "DISTANCE" => Some(self.begin_distances(EdgeStep::PreviewConfirm)),
                    _ => None,
                },
                EdgeStep::ChamferDistance1 | EdgeStep::ChamferDistance2 => {
                    if matches!(keyword.as_str(), "E" | "EXPRESSION") {
                        self.expression_return = self.step;
                        self.step = EdgeStep::Expression;
                        Some(CmdResult::NeedPoint)
                    } else {
                        let value = crate::entities::common::parse_typed_length(&keyword)?;
                        self.accept_distance(value)
                    }
                }
                EdgeStep::Expression => {
                    let value = crate::entities::common::parse_typed_length(text)?;
                    self.step = self.expression_return;
                    self.accept_distance(value)
                }
                EdgeStep::Radius => None,
            };
        }

        match self.step {
            EdgeStep::Selecting => match keyword.as_str() {
                "R" | "RADIUS" => Some(self.begin_radius(EdgeStep::Selecting)),
                "C" | "CHAIN" => {
                    self.selection_mode = EdgeSelectionMode::Chain;
                    Some(CmdResult::NeedPoint)
                }
                "E" | "EDGE" if self.selection_mode == EdgeSelectionMode::Chain => {
                    self.selection_mode = EdgeSelectionMode::Edge;
                    Some(CmdResult::NeedPoint)
                }
                "L" | "LOOP" => {
                    self.step = EdgeStep::PickingLoop;
                    Some(CmdResult::NeedPoint)
                }
                _ => None,
            },
            EdgeStep::PickingLoop => match keyword.as_str() {
                "E" | "EDGE" => {
                    self.selection_mode = EdgeSelectionMode::Edge;
                    self.step = EdgeStep::Selecting;
                    Some(CmdResult::NeedPoint)
                }
                "C" | "CHAIN" => {
                    self.selection_mode = EdgeSelectionMode::Chain;
                    self.step = EdgeStep::Selecting;
                    Some(CmdResult::NeedPoint)
                }
                "R" | "RADIUS" => Some(self.begin_radius(EdgeStep::PickingLoop)),
                _ => None,
            },
            EdgeStep::LoopConfirm => match keyword.as_str() {
                "A" | "ACCEPT" => Some(self.accept_loop()),
                "N" | "NEXT" if !self.loop_candidates.is_empty() => {
                    self.loop_index = (self.loop_index + 1) % self.loop_candidates.len();
                    self.rebuild_preview();
                    Some(CmdResult::NeedPoint)
                }
                _ => None,
            },
            EdgeStep::PreviewConfirm => match keyword.as_str() {
                "R" | "RADIUS" => Some(self.begin_radius(EdgeStep::PreviewConfirm)),
                _ => None,
            },
            EdgeStep::Radius => {
                if matches!(keyword.as_str(), "E" | "EXPRESSION") {
                    self.step = EdgeStep::Expression;
                    return Some(CmdResult::NeedPoint);
                }
                let value = crate::entities::common::parse_typed_length(&keyword)?;
                self.accept_radius(value)
            }
            EdgeStep::Expression => {
                let value = crate::entities::common::parse_typed_length(text)?;
                self.accept_radius(value)
            }
            EdgeStep::ChamferDistance1 | EdgeStep::ChamferDistance2 => None,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match (self.operation, self.step) {
            (EdgeOperation::Chamfer, EdgeStep::Selecting) if !self.selected_edges.is_empty() => {
                self.step = EdgeStep::PreviewConfirm;
                self.rebuild_preview();
                CmdResult::NeedPoint
            }
            (EdgeOperation::Chamfer, EdgeStep::LoopConfirm) => self.accept_loop(),
            (EdgeOperation::Chamfer, EdgeStep::PreviewConfirm) => self.finish(),
            (EdgeOperation::Chamfer, EdgeStep::ChamferDistance1) => self
                .accept_distance(self.default_value)
                .unwrap_or(CmdResult::NeedPoint),
            (EdgeOperation::Chamfer, EdgeStep::ChamferDistance2) => self
                .accept_distance(self.other_value)
                .unwrap_or(CmdResult::NeedPoint),
            (EdgeOperation::Chamfer, EdgeStep::Expression) => CmdResult::NeedPoint,
            (EdgeOperation::Chamfer, _) => CmdResult::Cancel,
            (_, EdgeStep::Selecting) if !self.selected_edges.is_empty() => {
                self.step = EdgeStep::PreviewConfirm;
                self.rebuild_preview();
                CmdResult::NeedPoint
            }
            (_, EdgeStep::LoopConfirm) => self.accept_loop(),
            (_, EdgeStep::PreviewConfirm) => self.finish(),
            (_, EdgeStep::Radius) => self
                .accept_radius(self.default_value)
                .unwrap_or(CmdResult::NeedPoint),
            (_, EdgeStep::Expression) => CmdResult::NeedPoint,
            _ => CmdResult::Cancel,
        }
    }

    fn on_undo_step(&mut self) -> Option<CmdResult> {
        if self.step == EdgeStep::LoopConfirm {
            self.loop_candidates.clear();
            self.loop_index = 0;
            self.step = EdgeStep::Selecting;
            self.rebuild_preview();
            return Some(CmdResult::NeedPoint);
        }
        let (batch, _) = self.selection_batches.pop()?;
        for edge in batch {
            if let Some(index) = self
                .selected_edges
                .iter()
                .position(|candidate| *candidate == edge)
            {
                self.selected_edges.remove(index);
            }
        }
        if self.selected_edges.is_empty() {
            self.handle = None;
            self.base_face = None;
        }
        self.last_pick = self.selection_batches.last().map(|(_, anchor)| *anchor);
        self.step = EdgeStep::Selecting;
        self.rebuild_preview();
        Some(CmdResult::NeedPoint)
    }

    fn wants_text_input(&self) -> bool {
        matches!(
            self.step,
            EdgeStep::Radius
                | EdgeStep::Expression
                | EdgeStep::ChamferDistance1
                | EdgeStep::ChamferDistance2
        )
    }

    fn on_preview_wires(&mut self, cursor: DVec3) -> Vec<WireModel> {
        if matches!(
            self.step,
            EdgeStep::Radius | EdgeStep::ChamferDistance1 | EdgeStep::ChamferDistance2
        ) {
            if let Some(value) = self.last_pick.map(|pick| cursor.distance(pick)) {
                if value > 0.0 && value.is_finite() {
                    let values = match self.step {
                        EdgeStep::ChamferDistance2 => (self.default_value, value),
                        _ => (value, self.other_value),
                    };
                    if let Some((handle, wires)) = self.preview_for_values(values.0, values.1) {
                        self.preview_wires = wires;
                        self.preview_hidden.clear();
                        self.preview_hidden.push(handle);
                    } else {
                        self.preview_wires.clear();
                        self.preview_hidden.clear();
                    }
                }
            }
        }
        let mut wires = self.preview_wires.clone();
        wires.extend(self.base_face_wires());
        wires.extend(self.picked_edge_halos());
        wires
    }

    fn hover_entity(&self) -> Option<&dyn crate::command::HoverEntity> {
        Some(self)
    }

    fn hover_entity_mut(&mut self) -> Option<&mut dyn crate::command::HoverEntity> {
        Some(self)
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn preview_extras(&self) -> Option<&dyn crate::command::PreviewExtras> {
        Some(self)
    }

    fn preview_extras_mut(&mut self) -> Option<&mut dyn crate::command::PreviewExtras> {
        Some(self)
    }
}

impl crate::command::PreviewExtras for SolidEdgeCommand {
    fn preview_hidden_handles(&self) -> &[Handle] {
        &self.preview_hidden
    }
}

impl crate::command::EntityPickOptions for SolidEdgeCommand {
    fn entity_pick_includes_fills(&self) -> bool {
        true
    }
    fn entity_pick_uses_surface_point(&self) -> bool {
        true
    }
    /// While edges are picked the edge under the cursor shows
    /// (`on_hover_entity`), not the whole solid.
    fn entity_pick_highlights_hover(&self) -> bool {
        !matches!(self.step, EdgeStep::Selecting | EdgeStep::PickingLoop)
    }
}

impl crate::command::HoverEntity for SolidEdgeCommand {
    fn on_hover_entity(&mut self, handle: Handle, point: DVec3) -> Vec<WireModel> {
        let mut wires = self.picked_edge_halos();
        wires.extend(self.base_face_wires());
        if !matches!(self.step, EdgeStep::Selecting | EdgeStep::PickingLoop) || !self.pick_allowed(handle) {
            return wires;
        }
        if let Some(body) = self.body(handle) {
            if let Some(points) = ocs_solid::model::nearest_real_edge(body, point.to_array())
                .and_then(|(edge, _)| ocs_solid::model::edge_points(body, edge, 48))
            {
                wires.push(WireModel::halo("edge-hover", points, WireModel::hover()));
            }
        }
        wires
    }
}

impl crate::command::DynamicInput for SolidEdgeCommand {
    fn dyn_commit_as_text(&self) -> bool {
        matches!(
            self.step,
            EdgeStep::Radius | EdgeStep::ChamferDistance1 | EdgeStep::ChamferDistance2
        )
    }
    fn dyn_spec(&self) -> Option<DynSpec> {
        let pick = self.last_pick?;
        matches!(
            self.step,
            EdgeStep::Radius | EdgeStep::ChamferDistance1 | EdgeStep::ChamferDistance2
        )
        .then(|| DynSpec {
            anchor: DynAnchor::Point(pick),
            fields: vec![DynFieldSpec::new(match self.operation {
                EdgeOperation::Fillet => DynRole::Radius,
                EdgeOperation::Chamfer => DynRole::Distance,
            })],
            guide: DynGuide::Radius,
            ref_point: None,
        })
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        matches!(
            self.step,
            EdgeStep::Radius | EdgeStep::ChamferDistance1 | EdgeStep::ChamferDistance2
        )
        .then(|| self.last_pick.map(|pick| cursor.distance(pick)))
        .flatten()
    }
}

fn edge_loops(body: &Brep, seed: u32) -> Vec<(u32, Vec<u32>)> {
    let Some(edge) = body.edges.get(seed as usize) else {
        return Vec::new();
    };
    let mut candidates = Vec::new();
    for edge_use in &edge.uses {
        let Some(face) = body.faces.get(edge_use.face as usize) else {
            continue;
        };
        let Some(ocs_solid::model::r::Loop::Edges { edges }) = face.loops.get(edge_use.r#loop as usize)
        else {
            continue;
        };
        let candidate = (edge_use.face, edges.iter().map(|oriented| oriented.edge).collect::<Vec<_>>());
        if !candidate.1.is_empty() && !candidates.contains(&candidate) {
            candidates.push(candidate);
        }
    }
    candidates
}

fn edge_belongs_to_face(body: &Brep, edge: u32, face: u32) -> bool {
    body.edges
        .get(edge as usize)
        .is_some_and(|edge| edge.uses.iter().any(|edge_use| edge_use.face == face))
}

/// The face that `edge` and all the `selected` edges lie on.
fn shared_face(body: &Brep, selected: &[u32], edge: u32) -> Option<u32> {
    let uses = &body.edges.get(edge as usize)?.uses;
    uses.iter()
        .map(|edge_use| edge_use.face)
        .find(|face| selected.iter().all(|picked| edge_belongs_to_face(body, *picked, *face)))
}

fn nearest_edge_face(body: &Brep, edge: u32, point: [f64; 3]) -> Option<u32> {
    let faces = body.edges.get(edge as usize)?.uses.iter().map(|edge_use| edge_use.face).collect::<Vec<_>>();
    ocs_solid::model::nearest_face(body, &faces, point).map(|(face, _)| face)
}

fn positive_default(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        1.0
    }
}

fn edge_chain(body: &Brep, seed: u32) -> Vec<u32> {
    let mut chain = vec![seed];
    let mut next = 0;
    while next < chain.len() {
        let current_key = chain[next];
        next += 1;
        let Some(current) = body.edges.get(current_key as usize) else {
            continue;
        };
        for vertex in current.vertices {
            let Some(current_tangent) = edge_tangent_from_vertex(body, current_key, vertex) else {
                continue;
            };
            for (candidate_key, candidate) in body.edges.iter().enumerate() {
                let candidate_key = candidate_key as u32;
                if chain.contains(&candidate_key) || !candidate.vertices.contains(&vertex) {
                    continue;
                }
                let Some(candidate_tangent) = edge_tangent_from_vertex(body, candidate_key, vertex)
                else {
                    continue;
                };
                if current_tangent.dot(candidate_tangent) < -0.999 {
                    chain.push(candidate_key);
                }
            }
        }
    }
    chain
}

fn edge_tangent_from_vertex(body: &Brep, edge_key: u32, vertex: u32) -> Option<DVec3> {
    let edge = body.edges.get(edge_key as usize)?;
    let [low, high] = edge.interval;
    let span = high - low;
    if !span.is_finite() || span.abs() <= f64::EPSILON {
        return None;
    }
    let step = span * 1.0e-6;
    let (at, inside) = if edge.vertices[0] == vertex {
        (low, low + step)
    } else if edge.vertices[1] == vertex {
        (high, high - step)
    } else {
        return None;
    };
    let point = |t| ocs_solid::geometry::point_on(edge.parameters(), t).map(DVec3::from);
    let tangent = point(inside)? - point(at)?;
    (tangent.length_squared() > 0.0 && tangent.is_finite()).then(|| tangent.normalize())
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["FILLETEDGE", "SOLIDFILLET", "CHAMFEREDGE", "SOLIDCHAMFER"]
});

#[cfg(test)]
#[path = "edge_prompt_units_tests.rs"]
mod edge_prompt_units_tests;
