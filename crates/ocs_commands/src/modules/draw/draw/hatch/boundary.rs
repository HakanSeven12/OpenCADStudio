use super::*;

// ── BOUNDARY command ───────────────────────────────────────────────────────

pub struct BoundaryCommand {
    sources: rustc_hash::FxHashMap<Handle, crate::scene::BoundarySource>,
    active_sources: rustc_hash::FxHashMap<Handle, crate::scene::BoundarySource>,
    restrict_sources: bool,
    pub(super) point_regions: Vec<Vec<Vec<[f64; 2]>>>,
    selected_objects: Vec<Handle>,
    mode: BoundaryMode,
    island_style: BoundaryIslandStyle,
    gap_tolerance: f64,
    plane: WorkingPlane,
    missed: bool,
    pub(super) output_region: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BoundaryMode {
    PickInside,
    Advanced,
    ObjectType,
    SelectObjects,
    GapTolerance { return_to_selection: bool },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BoundaryIslandStyle {
    Normal,
    Outer,
    Ignore,
}

impl BoundaryCommand {
    pub fn new(
        sources: rustc_hash::FxHashMap<Handle, crate::scene::BoundarySource>,
        selected_objects: Vec<Handle>,
        plane: WorkingPlane,
        gap_tolerance: f64,
    ) -> Self {
        let mut command = Self {
            sources,
            active_sources: rustc_hash::FxHashMap::default(),
            restrict_sources: false,
            point_regions: Vec::new(),
            selected_objects: Vec::new(),
            mode: BoundaryMode::PickInside,
            island_style: BoundaryIslandStyle::Normal,
            gap_tolerance,
            plane,
            missed: false,
            output_region: false,
        };
        if !selected_objects.is_empty() {
            command.set_boundary_set(selected_objects);
        }
        command
    }

    fn set_boundary_set(&mut self, handles: Vec<Handle>) {
        let restrict_sources = !handles.is_empty();
        let selected_sources: rustc_hash::FxHashMap<_, _> = handles
            .iter()
            .filter_map(|handle| {
                self.sources
                    .get(handle)
                    .cloned()
                    .map(|source| (*handle, source))
            })
            .collect();
        self.active_sources = selected_sources;
        self.restrict_sources = restrict_sources;
        // Only a chosen boundary set is checked up front: it is small, while
        // the whole drawing is resolved around each pick instead (#1869).
        self.missed = restrict_sources
            && crate::scene::boundary_faces(&self.active_sources, self.gap_tolerance).is_empty();
        self.selected_objects = handles;
        self.point_regions.clear();
    }

    fn rebuild_faces(&mut self) {
        self.set_boundary_set(self.selected_objects.clone());
    }

    fn region_count(&self) -> usize {
        self.point_regions.len()
    }

    fn island_label(&self) -> &'static str {
        match self.island_style {
            BoundaryIslandStyle::Normal => "Normal",
            BoundaryIslandStyle::Outer => "Outer",
            BoundaryIslandStyle::Ignore => "Ignore",
        }
    }

    fn picked_region(&self, point: [f64; 2]) -> Option<Vec<Vec<[f64; 2]>>> {
        let sources = if self.restrict_sources {
            &self.active_sources
        } else {
            &self.sources
        };
        let outlines = crate::scene::boundary_faces_around(sources, point, self.gap_tolerance);
        let tolerance = Tolerance::new(1.0e-6);
        let curves = |outline: &Vec<[f64; 2]>| {
            outline
                .iter()
                .copied()
                .zip(outline.iter().copied().cycle().skip(1))
                .take(outline.len())
                .map(|(start, end)| Curve::Line(Line { start, end }))
                .collect::<Vec<_>>()
        };
        let mut containing: Vec<(usize, f64)> = outlines
            .iter()
            .enumerate()
            .filter(|(_, outline)| contains(&curves(outline), point, tolerance))
            .map(|(index, outline)| (index, signed_area(outline).abs()))
            .collect();
        containing.sort_by(|left, right| left.1.total_cmp(&right.1));
        let outer_index = containing.first()?.0;
        let outer = &outlines[outer_index];
        let outer_curves = curves(outer);
        let depths = ring_nesting_depths(&outlines);
        let outer_depth = depths.get(outer_index).copied().unwrap_or(0);
        let mut rings = vec![outer.clone()];
        if self.island_style == BoundaryIslandStyle::Ignore {
            return Some(rings);
        }
        for (index, candidate) in outlines.iter().enumerate() {
            let Some(seed) = candidate.first().copied() else {
                continue;
            };
            let candidate_curves = curves(candidate);
            let candidate_depth = depths.get(index).copied().unwrap_or(0);
            if index == outer_index
                || candidate_depth <= outer_depth
                || !contains(&outer_curves, seed, tolerance)
                || contains(&candidate_curves, point, tolerance)
            {
                continue;
            }
            if self.island_style == BoundaryIslandStyle::Outer && candidate_depth != outer_depth + 1
            {
                continue;
            }
            rings.push(candidate.clone());
        }
        Some(rings)
    }

    fn add_point_region(&mut self, region: Vec<Vec<[f64; 2]>>) {
        if !self
            .point_regions
            .iter()
            .any(|existing| existing == &region)
        {
            self.point_regions.push(region);
        }
    }

    pub(super) fn make_entities(&self) -> Vec<document::EntityType> {
        let sources = if self.restrict_sources {
            &self.active_sources
        } else {
            &self.sources
        };
        if self.output_region {
            return self
                .point_regions
                .iter()
                .filter_map(|rings| {
                    crate::scene::model::presspull_model::boundary_region(
                        sources, rings, self.plane,
                    )
                })
                .collect();
        }
        crate::scene::boundary_polyline_entities(&self.point_regions, self.plane, sources, 1.0e-6)
    }
}

impl CadCommand for BoundaryCommand {
    fn name(&self) -> &'static str {
        "BOUNDARY"
    }

    fn prompt(&self) -> String {
        let miss = if self.missed {
            t!("  ⚠ No closed boundary found.").into_owned()
        } else {
            String::new()
        };
        match self.mode {
            BoundaryMode::PickInside => {
                format!("BOUNDARY  Specify internal point or [Advanced options]:{miss}")
            }
            BoundaryMode::Advanced => "BOUNDARY  Enter an option [Object type]:".into(),
            BoundaryMode::ObjectType => crate::tf!(
                "BOUNDARY  Enter type of boundary object [Region/Polyline] <{}>:",
                if self.output_region {
                    "Region"
                } else {
                    "Polyline"
                }
            ).into_owned(),
            BoundaryMode::SelectObjects => {
                t!("%{cmd}  Select objects:", cmd = self.name()).into_owned()
            }
            BoundaryMode::GapTolerance { .. } => {
                format!(
                    "BOUNDARY  {} <{}>:",
                    t!("Gap tolerance"),
                    self.gap_tolerance
                )
            }
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        use crate::command::CmdOption;
        if self.mode == BoundaryMode::Advanced {
            return vec![CmdOption::new("Object type", "O")];
        }
        if self.mode == BoundaryMode::ObjectType {
            return vec![
                CmdOption::new("Region", "R"),
                CmdOption::new("Polyline", "P"),
            ];
        }
        if matches!(self.mode, BoundaryMode::GapTolerance { .. }) {
            return Vec::new();
        }
        if matches!(self.mode, BoundaryMode::SelectObjects) {
            return vec![CmdOption::enter(t!("Accept").as_ref())];
        }
        let island = format!(
            "{}: {}",
            t!("Island detection style"),
            t!(self.island_label())
        );
        let mut options = vec![
            CmdOption::new("Advanced options", "A"),
            CmdOption::new(t!("Boundary").as_ref(), "O"),
            CmdOption::new(&island, "S"),
            CmdOption::new(
                &format!("{}: {}", t!("Gap tolerance"), self.gap_tolerance),
                "G",
            ),
        ];
        if self.region_count() > 0 {
            options.push(CmdOption::enter("Accept"));
        }
        options
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if matches!(self.mode, BoundaryMode::PickInside) {
            let local = self.plane.to_local(pt);
            match self.picked_region([local.x, local.y]) {
                Some(region) => {
                    self.missed = false;
                    self.add_point_region(region);
                }
                None => self.missed = true,
            }
        }
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.mode == BoundaryMode::ObjectType {
            self.mode = BoundaryMode::Advanced;
            return CmdResult::NeedPoint;
        }
        if self.mode == BoundaryMode::Advanced {
            self.mode = BoundaryMode::PickInside;
            return CmdResult::NeedPoint;
        }
        if let BoundaryMode::GapTolerance {
            return_to_selection,
        } = self.mode
        {
            self.mode = if return_to_selection {
                BoundaryMode::SelectObjects
            } else {
                BoundaryMode::PickInside
            };
            return CmdResult::NeedPoint;
        }
        if matches!(self.mode, BoundaryMode::SelectObjects) {
            self.mode = BoundaryMode::PickInside;
            return CmdResult::NeedPoint;
        }
        let entities = self.make_entities();
        if entities.is_empty() {
            CmdResult::Cancel
        } else {
            CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(entities))
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.mode == BoundaryMode::Advanced {
            if matches!(
                text.trim().to_ascii_uppercase().as_str(),
                "O" | "OBJECT" | "OBJECT TYPE"
            ) {
                self.mode = BoundaryMode::ObjectType;
            }
            return Some(CmdResult::NeedPoint);
        }
        if self.mode == BoundaryMode::ObjectType {
            match text.trim().to_ascii_uppercase().as_str() {
                "R" | "REGION" => self.output_region = true,
                "P" | "POLYLINE" => self.output_region = false,
                _ => return Some(CmdResult::NeedPoint),
            }
            self.mode = BoundaryMode::Advanced;
            return Some(CmdResult::NeedPoint);
        }
        if let BoundaryMode::GapTolerance {
            return_to_selection,
        } = self.mode
        {
            if let Some(value) = parse_gap_tolerance(text) {
                self.gap_tolerance = value;
                self.rebuild_faces();
            }
            self.mode = if return_to_selection {
                BoundaryMode::SelectObjects
            } else {
                BoundaryMode::PickInside
            };
            return Some(CmdResult::NeedPoint);
        }
        match text.trim().to_ascii_uppercase().as_str() {
            "A" | "ADVANCED" => self.mode = BoundaryMode::Advanced,
            "O" | "OBJECT" | "OBJECTS" => {
                self.mode = BoundaryMode::SelectObjects;
                self.missed = false;
            }
            "I" | "INTERNAL" | "POINTS" => {
                self.mode = BoundaryMode::PickInside;
                self.missed = false;
            }
            "S" | "ISLAND" | "ISLANDS" => {
                let style = match self.island_style {
                    BoundaryIslandStyle::Normal => BoundaryIslandStyle::Outer,
                    BoundaryIslandStyle::Outer => BoundaryIslandStyle::Ignore,
                    BoundaryIslandStyle::Ignore => BoundaryIslandStyle::Normal,
                };
                self.island_style = style;
                self.point_regions.clear();
            }
            "NORMAL" => {
                self.island_style = BoundaryIslandStyle::Normal;
                self.point_regions.clear();
            }
            "OUTER" => {
                self.island_style = BoundaryIslandStyle::Outer;
                self.point_regions.clear();
            }
            "IGNORE" => {
                self.island_style = BoundaryIslandStyle::Ignore;
                self.point_regions.clear();
            }
            "G" | "GAP" | "TOLERANCE" => {
                self.mode = BoundaryMode::GapTolerance {
                    return_to_selection: matches!(self.mode, BoundaryMode::SelectObjects),
                };
            }
            _ => return None,
        }
        Some(CmdResult::NeedPoint)
    }

    fn on_undo_step(&mut self) -> Option<CmdResult> {
        if matches!(self.mode, BoundaryMode::PickInside) {
            self.point_regions.pop().map(|_| CmdResult::NeedPoint)
        } else {
            None
        }
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        if !matches!(self.mode, BoundaryMode::PickInside) {
            return None;
        }
        let local = self.plane.to_local(pt);
        let hovered = self.picked_region([local.x, local.y]);
        let mut rings: Vec<&Vec<[f64; 2]>> = Vec::new();
        for ring in self.point_regions.iter().flat_map(|region| region.iter()) {
            if !rings.contains(&ring) {
                rings.push(ring);
            }
        }
        if let Some(region) = &hovered {
            for ring in region {
                if !rings.contains(&ring) {
                    rings.push(ring);
                }
            }
        }
        if rings.is_empty() {
            return None;
        }
        let mut points = Vec::new();
        for ring in rings {
            if !points.is_empty() {
                points.push([f64::NAN; 3]);
            }
            for [x, y] in ring {
                points.push(self.plane.to_world(DVec3::new(*x, *y, 0.0)).to_array());
            }
            if let Some([x, y]) = ring.first() {
                points.push(self.plane.to_world(DVec3::new(*x, *y, 0.0)).to_array());
            }
        }
        Some(WireModel::solid_f64(
            "boundary_preview".into(),
            points,
            WireModel::CYAN,
            false,
        ))
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn hatch_panel(&self) -> Option<&dyn crate::command::HatchPanel> {
        Some(self)
    }

    fn hatch_panel_mut(&mut self) -> Option<&mut dyn crate::command::HatchPanel> {
        Some(self)
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for BoundaryCommand {
    fn wants_raw_point(&self) -> bool {
        self.mode == BoundaryMode::PickInside
    }
}

impl crate::command::SelectionGathering for BoundaryCommand {
    fn is_selection_gathering(&self) -> bool {
        matches!(self.mode, BoundaryMode::SelectObjects)
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        if matches!(self.mode, BoundaryMode::SelectObjects) {
            self.set_boundary_set(handles);
            CmdResult::NeedPoint
        } else {
            CmdResult::Cancel
        }
    }
}

impl crate::command::SelectionOptions for BoundaryCommand {
    fn selection_forces_add(&self) -> bool {
        matches!(self.mode, BoundaryMode::SelectObjects)
    }
}

impl crate::command::HatchPanel for BoundaryCommand {
    fn hatch_missed_plane(&self) -> Option<WorkingPlane> {
        (self.missed && self.point_regions.is_empty()).then_some(self.plane)
    }

    fn move_hatch_plane(
        &mut self,
        plane: WorkingPlane,
        sources: rustc_hash::FxHashMap<Handle, crate::scene::BoundarySource>,
        input: &crate::command::StepInput,
    ) -> bool {
        use crate::command::StepInput;
        // A chosen boundary set stays in its own plane.
        if matches!(input, StepInput::Point(_)) && self.restrict_sources {
            return false;
        }
        let before = (self.plane, std::mem::replace(&mut self.sources, sources));
        self.plane = plane;
        let found = match input {
            StepInput::Point(point) => {
                let local = plane.to_local(*point);
                self.picked_region([local.x, local.y]).is_some()
            }
            StepInput::SelectionComplete(_) => {
                !crate::scene::boundary_faces(&self.sources, self.gap_tolerance).is_empty()
            }
            _ => false,
        };
        if !found {
            (self.plane, self.sources) = before;
        }
        found
    }

    fn hatch_gap_tolerance(&self) -> Option<f64> {
        Some(self.gap_tolerance)
    }
}

impl crate::command::DynamicInput for BoundaryCommand {
    fn dyn_field(&self) -> crate::command::DynField {
        if matches!(self.mode, BoundaryMode::GapTolerance { .. }) {
            crate::command::DynField::Scalar
        } else {
            crate::command::DynField::Point
        }
    }
    fn dyn_commit_as_text(&self) -> bool {
        matches!(self.mode, BoundaryMode::GapTolerance { .. })
    }
}
