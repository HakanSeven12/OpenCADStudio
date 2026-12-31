use crate::command::{CadCommand, CmdOption, CmdResult, EntityTransform};
use crate::scene::convert::acad_to_render::RenderObject;
use document::nested_copy::{NestedCopyMode, NestedCopySymbolNames};
use document::{Document, EntityType, Handle};
use glam::DVec3;
use std::collections::{HashMap, HashSet};
use crate::command::result::DocumentEdit;

enum Step {
    Select,
    Settings,
    Base,
    Target(DVec3),
    ArrayCount(DVec3),
    ArrayTarget(DVec3, usize, bool),
}
pub struct NcopyCommand {
    nested: HashMap<Handle, Vec<EntityType>>,
    /// The block each of them is in.
    blocks: HashMap<Handle, Vec<String>>,
    hit_paths: HashMap<Handle, Vec<Vec<[f64; 3]>>>,
    /// The areas the texts and hatches of each reference cover.
    hit_areas: HashMap<Handle, Vec<Option<HitArea>>>,
    /// How far from a line a click still means that line.
    line_reach: f64,
    selected: Vec<(Handle, usize)>,
    step: Step,
    /// The Displacement option: the next point is the vector itself.
    displacement: bool,
    multiple: bool,
    placements: usize,
    mode: NestedCopyMode,
    insert_names: NestedCopySymbolNames,
    bind_names: NestedCopySymbolNames,
}

/// Screen pixels within which a line wins over the text or hatch behind it.
const LINE_REACH_PX: f64 = 5.0;

/// What a text or hatch covers: closed outlines in its own plane, a hole
/// being an outline inside another. A click inside picks the object.
struct HitArea {
    origin: DVec3,
    x_axis: DVec3,
    y_axis: DVec3,
    outlines: Vec<Vec<[f64; 2]>>,
}

impl HitArea {
    fn of(entity: &EntityType, document: &Document) -> Option<Self> {
        match entity {
            EntityType::Hatch(hatch) => {
                let outlines = crate::scene::hatch_boundary_rings(hatch);
                let axes = document::types::Matrix3::arbitrary_axis(hatch.normal);
                let world = |x, y, z| {
                    let at = axes * document::types::Vector3::new(x, y, z);
                    DVec3::new(at.x, at.y, at.z)
                };
                (!outlines.is_empty()).then(|| Self {
                    origin: world(0.0, 0.0, hatch.elevation),
                    x_axis: world(1.0, 0.0, 0.0),
                    y_axis: world(0.0, 1.0, 0.0),
                    outlines,
                })
            }
            EntityType::Text(_)
            | EntityType::MText(_)
            | EntityType::AttributeDefinition(_)
            | EntityType::AttributeEntity(_) => Self::of_text(entity, document),
            _ => None,
        }
    }

    /// The box round all the letters, turned with the text.
    fn of_text(entity: &EntityType, document: &Document) -> Option<Self> {
        let drawn = crate::scene::convert::media_render::convert(entity, document)?;
        let RenderObject::Text(strokes) = &drawn.object else {
            return None;
        };
        let height = drawn.snap_pts.first().map_or(0.0, |(at, _)| at.z);
        // Each group's own plane: its origin and axes.
        let plane = |stroke: &crate::scene::convert::acad_to_render::TextStroke| match &stroke.plane {
            Some(plane) => (
                DVec3::from(plane.origin),
                DVec3::from(plane.x_axis),
                DVec3::from(plane.y_axis),
            ),
            None => (
                DVec3::new(stroke.origin[0], stroke.origin[1], height),
                DVec3::X,
                DVec3::Y,
            ),
        };
        let lead = strokes.iter().find(|stroke| stroke.run().is_some()).or(strokes.first())?;
        let (origin, across, up) = plane(lead);
        let turn = lead.run().map_or(0.0, |run| f64::from(run.rotation));
        let x_axis = across * turn.cos() + up * turn.sin();
        let y_axis = up * turn.cos() - across * turn.sin();
        let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for stroke in strokes {
            let (from, across, up) = plane(stroke);
            let (lines, fills) = stroke.outlines();
            for &[x, y] in lines.iter().flatten().chain(&fills) {
                let at = from + across * f64::from(x) + up * f64::from(y) - origin;
                let at = [at.dot(x_axis), at.dot(y_axis)];
                if at.iter().all(|v| v.is_finite()) {
                    for axis in 0..2 {
                        low[axis] = low[axis].min(at[axis]);
                        high[axis] = high[axis].max(at[axis]);
                    }
                }
            }
        }
        (low[0] <= high[0]).then(|| Self {
            origin,
            x_axis,
            y_axis,
            outlines: vec![vec![low, [high[0], low[1]], high, [low[0], high[1]]]],
        })
    }

    fn contains(&self, point: DVec3) -> bool {
        let at = point - self.origin;
        let at = [at.dot(self.x_axis), at.dot(self.y_axis)];
        let round = self
            .outlines
            .iter()
            .filter(|outline| crate::modules::draw::draw::hatch::point_in_polygon(at, outline));
        round.count() % 2 == 1
    }

    /// The distance from `point` to the nearest outline.
    fn distance(&self, point: DVec3) -> Option<f64> {
        let world = |[x, y]: [f64; 2]| {
            ocs_geom::space::Vec3::from((self.origin + self.x_axis * x + self.y_axis * y).to_array())
        };
        let point = ocs_geom::space::Vec3::from(point.to_array());
        let sides = self.outlines.iter().flat_map(|outline| {
            outline.iter().zip(outline.iter().cycle().skip(1)).map(|(&a, &b)| (world(a), world(b)))
        });
        sides.map(|(a, b)| point.distance_to_segment(a, b)).min_by(f64::total_cmp)
    }
}

/// The objects of `insert`'s block, placed as the reference places them.
/// EXPLODE refuses an external reference and a block that may not be
/// exploded, but NCOPY copies out of both (#5091): those are read from the
/// block itself.
fn members(insert: &document::entities::Insert, document: &Document) -> Vec<EntityType> {
    let exploded = super::explode::explode_entity(&EntityType::Insert(Box::new(insert.clone())), document);
    if !exploded.is_empty() {
        return exploded;
    }
    let Some(record) = document.block_records.get(&insert.block_name) else {
        return Vec::new();
    };
    let base = document
        .get_entity(record.block_entity_handle)
        .and_then(|entity| match entity {
            EntityType::Block(block) => Some(block.base_point),
            _ => None,
        })
        .unwrap_or(record.base_point);
    let to_base = document::types::Transform::from_translation(base * -1.0);
    let entities: Vec<EntityType> = record
        .entity_handles
        .iter()
        .filter_map(|handle| document.get_entity(*handle))
        .map(|entity| {
            let mut entity = entity.clone();
            crate::entities::transform::place_entity(&mut entity, &to_base);
            entity
        })
        .collect();
    crate::entities::transform::explode_insert(document, insert, entities)
}

impl NcopyCommand {
    pub fn new(document: &Document, bind: bool) -> Self {
        Self::with_references(document, document.entities(), bind)
    }

    /// The part of the block reference `insert` at `point`, as the reference
    /// places it, and the name of the block it is in. A line within `reach`
    /// wins over the text or hatch behind it.
    pub fn part_at(
        document: &Document,
        insert: &EntityType,
        point: DVec3,
        reach: f64,
    ) -> Option<(EntityType, String)> {
        let handle = insert.common().handle;
        let mut parts = Self::with_references(document, std::iter::once(insert), false);
        parts.line_reach = reach;
        let index = parts.nearest(handle, point)?;
        let block = parts.blocks.get_mut(&handle)?.swap_remove(index);
        Some((parts.nested.get_mut(&handle)?.swap_remove(index), block))
    }

    fn with_references<'a>(
        document: &Document,
        references: impl Iterator<Item = &'a EntityType>,
        bind: bool,
    ) -> Self {
        fn leaves(
            entity: &EntityType,
            block: &str,
            document: &Document,
            path: &mut HashSet<String>,
            output: &mut (Vec<EntityType>, Vec<String>),
        ) {
            let EntityType::Insert(insert) = entity else {
                output.0.push(entity.clone());
                output.1.push(block.to_string());
                return;
            };
            let name = insert.block_name.to_ascii_uppercase();
            if !path.insert(name.clone()) {
                return;
            }
            for child in members(insert, document) {
                leaves(&child, &insert.block_name, document, path, output);
            }
            path.remove(&name);
        }
        let (nested, blocks): (HashMap<_, _>, HashMap<_, _>) = references
            .filter(|e| matches!(e, EntityType::Insert(_)))
            .map(|e| {
                let mut parts = (Vec::new(), Vec::new());
                leaves(e, "", document, &mut HashSet::new(), &mut parts);
                let handle = e.common().handle;
                ((handle, parts.0), (handle, parts.1))
            })
            .unzip();
        let hit_paths = nested
            .iter()
            .map(|(&handle, entities)| {
                let paths = entities
                    .iter()
                    .map(|entity| {
                        if crate::entities::curve::entity_curve(entity).is_some() {
                            return Vec::new();
                        }
                        match crate::scene::convert::media_render::convert(entity, document)
                            .map(|render| render.object)
                        {
                            Some(RenderObject::Dot(point)) => vec![point],
                            Some(
                                RenderObject::Lines(points)
                                | RenderObject::SegmentedLines(points)
                                | RenderObject::TaperedLines(points, _)
                                | RenderObject::BoundaryLines { points, .. },
                            ) => points,
                            _ => Vec::new(),
                        }
                    })
                    .collect();
                (handle, paths)
            })
            .collect();
        let hit_areas = nested
            .iter()
            .map(|(&handle, entities)| {
                (handle, entities.iter().map(|entity| HitArea::of(entity, document)).collect())
            })
            .collect();
        Self {
            nested,
            blocks,
            hit_paths,
            hit_areas,
            line_reach: 0.0,
            selected: Vec::new(),
            step: Step::Select,
            displacement: false,
            multiple: false,
            placements: 0,
            mode: if bind {
                NestedCopyMode::Bind
            } else {
                NestedCopyMode::Insert
            },
            insert_names: document.nested_copy_symbol_names(NestedCopyMode::Insert),
            bind_names: document.nested_copy_symbol_names(NestedCopyMode::Bind),
        }
    }
    /// The part of the reference `handle` that a click at `point` means.
    fn nearest(&self, handle: Handle, point: DVec3) -> Option<usize> {
        let entities = self.nested.get(&handle)?;
        let nearest = entities
            .iter()
            .enumerate()
            .filter_map(|(index, entity)| {
                let distance = if let Some(curve) = crate::entities::curve::entity_curve(entity)
                {
                    let projected = curve.plane.project([point.x, point.y, point.z])?;
                    ocs_geom::geom2d::closest_point(&curve.curve, projected)
                        .distance
                        .hypot(curve.plane.distance_to(point.to_array())?)
                } else {
                    let path = self.hit_paths.get(&handle)?.get(index)?;
                    let point = ocs_geom::space::Vec3::from(point.to_array());
                    if path.len() == 1 {
                        point.distance(ocs_geom::space::Vec3::from(path[0]))
                    } else {
                        path.windows(2)
                            .filter(|segment| segment.iter().flatten().all(|v| v.is_finite()))
                            .map(|segment| {
                                point.distance_to_segment(segment[0].into(), segment[1].into())
                            })
                            .min_by(f64::total_cmp)?
                    }
                };
                Some((index, distance))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        // A line under the click comes first, then the topmost text or
        // hatch round it, then whatever is nearest.
        let areas = || {
            let areas = self.hit_areas.get(&handle).into_iter().flatten().enumerate();
            areas.filter_map(|(index, area)| Some((index, area.as_ref()?)))
        };
        let slack = 1e-9 * point.abs().max_element().max(1.0);
        let nearest = match nearest {
            Some((_, distance)) if distance <= self.line_reach.max(slack) => nearest,
            _ => areas()
                .filter(|(_, area)| area.contains(point))
                .last()
                .map(|(index, _)| (index, 0.0))
                .or_else(|| {
                    nearest
                        .into_iter()
                        .chain(areas().filter_map(|(index, area)| Some((index, area.distance(point)?))))
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                }),
        };
        nearest.map(|(index, _)| index)
    }
    fn place(&self, delta: DVec3) -> CmdResult {
        if !delta.is_finite() {
            return CmdResult::NeedPoint;
        }
        let copies = self
            .selected
            .iter()
            .filter_map(|(h, index)| self.nested.get(h)?.get(*index))
            .cloned()
            .map(|mut entity| {
                crate::scene::view::dispatch::apply_transform(
                    &mut entity,
                    &EntityTransform::Translate(delta),
                );
                entity.common_mut().handle = Handle::NULL;
                entity
            })
            .collect();
        if self.multiple {
            CmdResult::Edit(DocumentEdit::CommitEntities(copies))
        } else {
            CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(copies))
        }
    }
}
impl CadCommand for NcopyCommand {
    fn name(&self) -> &'static str {
        "NCOPY"
    }
    fn prompt(&self) -> String {
        match self.step {
            Step::Select => format!(
                "Current setting: {}. Select nested objects or [Settings]:",
                if self.mode == NestedCopyMode::Bind {
                    "Bind"
                } else {
                    "Insert"
                }
            ),
            Step::Settings => crate::tf!(
                "Enter setting [Insert/Bind] <{}>:",
                if self.mode == NestedCopyMode::Bind {
                    "Bind"
                } else {
                    "Insert"
                }
            ).into_owned(),
            Step::Base => "Specify base point or [Displacement/Multiple] <Displacement>:".into(),
            Step::Target(_) => {
                "Specify second point or [Array] <use first point as displacement>:".into()
            }
            Step::ArrayCount(_) => "Enter number of items to array:".into(),
            Step::ArrayTarget(_, _, false) => "Specify second point or [Fit]:".into(),
            Step::ArrayTarget(_, _, true) => "Specify last point:".into(),
        }
    }
    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::Select => vec![CmdOption::new("Settings", "S")],
            Step::Settings => vec![CmdOption::new("Insert", "I"), CmdOption::new("Bind", "B")],
            Step::Base => vec![
                CmdOption::new("Displacement", "D"),
                CmdOption::new("Multiple", "M"),
            ],
            Step::Target(_) if self.multiple && self.placements > 0 => vec![
                CmdOption::new("Array", "A"),
                CmdOption::new("Exit", "E"),
                CmdOption::new("Undo", "U"),
            ],
            Step::Target(_) => vec![CmdOption::new("Array", "A")],
            Step::ArrayTarget(_, _, false) => vec![CmdOption::new("Fit", "F")],
            _ => Vec::new(),
        }
    }
    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, Step::Select)
    }
    fn on_entity_pick(&mut self, handle: Handle, point: DVec3) -> CmdResult {
        if let Some(index) = self.nearest(handle, point) {
            if !self.selected.contains(&(handle, index)) {
                self.selected.push((handle, index));
            }
        }
        CmdResult::NeedPoint
    }
    fn on_point(&mut self, point: DVec3) -> CmdResult {
        match self.step {
            Step::Select | Step::Settings => CmdResult::NeedPoint,
            Step::Base => {
                self.step = Step::Target(point);
                CmdResult::NeedPoint
            }
            Step::Target(base) => {
                if !point.is_finite() {
                    return CmdResult::NeedPoint;
                }
                self.placements += 1;
                self.place(point - base)
            }
            Step::ArrayCount(_) => CmdResult::NeedPoint,
            Step::ArrayTarget(base, count, fit) => {
                let delta = (point - base) / if fit { (count - 1) as f64 } else { 1.0 };
                if !delta.is_finite() {
                    return CmdResult::NeedPoint;
                }
                let mut copies = Vec::new();
                for index in 0..count {
                    if let CmdResult::Edit(DocumentEdit::CommitEntities(mut entities))
                    | CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(mut entities)) =
                        self.place(delta * index as f64)
                    {
                        copies.append(&mut entities);
                    }
                }
                CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(copies))
            }
        }
    }
    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Settings => {
                self.step = Step::Select;
                CmdResult::NeedPoint
            }
            Step::Select if !self.selected.is_empty() => {
                self.step = Step::Base;
                CmdResult::NeedPoint
            }
            Step::Base => {
                self.displacement = true;
                self.step = Step::Target(DVec3::ZERO);
                CmdResult::NeedPoint
            }
            Step::Target(base) if !self.multiple => self.place(base),
            _ => CmdResult::Cancel,
        }
    }
    fn point_step_accepts_keywords(&self) -> bool {
        matches!(
            self.step,
            Step::Select | Step::Settings | Step::Base | Step::Target(_) | Step::ArrayTarget(..)
        )
    }
    fn wants_text_input(&self) -> bool {
        true
    }
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if matches!(self.step, Step::Settings) {
            match text.trim().to_uppercase().as_str() {
                "I" | "INSERT" => self.mode = NestedCopyMode::Insert,
                "B" | "BIND" => self.mode = NestedCopyMode::Bind,
                _ => return Some(CmdResult::NeedPoint),
            }
            self.step = Step::Select;
            return Some(CmdResult::NeedPoint);
        }
        if let Step::ArrayCount(base) = self.step {
            return Some(match crate::entities::common::parse_typed_count(text) {
                Some(count) if (2..=32767).contains(&count) => {
                    self.step = Step::ArrayTarget(base, count as usize, false);
                    CmdResult::NeedPoint
                }
                _ => super::array::count_error(),
            });
        }
        match text.trim().to_uppercase().as_str() {
            "S" | "SETTINGS" if matches!(self.step, Step::Select) => {
                self.step = Step::Settings;
                Some(CmdResult::NeedPoint)
            }
            "A" | "ARRAY" => {
                if let Step::Target(base) = self.step {
                    self.step = Step::ArrayCount(base);
                }
                Some(CmdResult::NeedPoint)
            }
            "F" | "FIT" => {
                if let Step::ArrayTarget(base, count, _) = self.step {
                    self.step = Step::ArrayTarget(base, count, true);
                }
                Some(CmdResult::NeedPoint)
            }
            "U" | "UNDO" if self.multiple && self.placements > 0 => {
                self.placements -= 1;
                Some(CmdResult::UndoDocument)
            }
            "E" | "EXIT" if self.multiple => Some(CmdResult::Cancel),
            "M" | "MULTIPLE" if matches!(self.step, Step::Base) => {
                self.multiple = true;
                Some(CmdResult::NeedPoint)
            }
            "D" | "DISPLACEMENT" if matches!(self.step, Step::Base) => {
                self.displacement = true;
                self.step = Step::Target(DVec3::ZERO);
                Some(CmdResult::NeedPoint)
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

    fn pointer_path(&self) -> Option<&dyn crate::command::PointerPath> {
        Some(self)
    }

    fn pointer_path_mut(&mut self) -> Option<&mut dyn crate::command::PointerPath> {
        Some(self)
    }

    fn nested_copy(&self) -> Option<&dyn crate::command::NestedCopy> {
        Some(self)
    }

    fn commit_preferences(&self) -> Option<&dyn crate::command::CommitPreferences> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::EntityPickOptions for NcopyCommand {
    fn entity_pick_includes_fills(&self) -> bool {
        true
    }
}

impl crate::command::PointerPath for NcopyCommand {
    fn set_world_per_pixel(&mut self, world_per_pixel: f64) {
        self.line_reach = LINE_REACH_PX * world_per_pixel;
    }
}

impl crate::command::PointStepDetails for NcopyCommand {
    fn takes_displacement(&self) -> bool {
        self.displacement
    }
    fn first_point_as_displacement(&self) -> Option<DVec3> {
        match self.step {
            Step::Target(base) if !self.multiple && !self.displacement => Some(base),
            _ => None,
        }
    }
}

impl crate::command::CommitPreferences for NcopyCommand {
    fn preserve_commit_style(&self) -> bool {
        true
    }
    fn preserve_commit_layer(&self) -> bool {
        true
    }
}

impl crate::command::NestedCopy for NcopyCommand {
    fn nested_copy_bind_setting(&self) -> Option<bool> {
        Some(self.mode == NestedCopyMode::Bind)
    }
    fn nested_copy_symbol_names(&self) -> Option<&NestedCopySymbolNames> {
        Some(if self.mode == NestedCopyMode::Bind {
            &self.bind_names
        } else {
            &self.insert_names
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::Line;
    use document::types::Vector3;

    #[test]
    fn placement_moves_only_geometry_and_keeps_source_style() {
        let handle = Handle::new(7);
        let mut line = Line::from_points(Vector3::ZERO, Vector3::new(2.0, 0.0, 0.0));
        line.common.handle = handle;
        line.common.layer = "DETAIL".into();
        line.common.linetype = "DASHED".into();
        let mut nested = HashMap::new();
        nested.insert(handle, vec![EntityType::Line(line)]);
        let command = NcopyCommand {
            blocks: HashMap::new(),
            nested,
            hit_paths: HashMap::new(),
            hit_areas: HashMap::new(),
            line_reach: 0.0,
            selected: vec![(handle, 0)],
            step: Step::Base,
            displacement: false,
            multiple: false,
            placements: 0,
            mode: NestedCopyMode::Insert,
            insert_names: NestedCopySymbolNames::default(),
            bind_names: NestedCopySymbolNames::default(),
        };

        let CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(entities)) = command.place(DVec3::new(3.0, 4.0, 5.0))
        else {
            panic!("expected copied entity")
        };
        let EntityType::Line(line) = &entities[0] else {
            panic!("expected line")
        };
        assert!(line.common.handle.is_null());
        assert_eq!(
            (line.common.layer.as_str(), line.common.linetype.as_str()),
            ("DETAIL", "DASHED")
        );
        assert_eq!(line.start, Vector3::new(3.0, 4.0, 5.0));
        assert_eq!(line.end, Vector3::new(5.0, 4.0, 5.0));
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;

    /// NCOPY's array reads its count as a whole number.
    #[test]
    fn ncopy_reads_its_array_count() {
        let document = Document::new();
        let mut command = NcopyCommand::new(&document, false);
        command.step = Step::ArrayCount(DVec3::ZERO);
        let _ = command.on_text_input("=2*3");
        assert!(matches!(command.step, Step::ArrayTarget(_, 6, false)));
    }
}

#[cfg(test)]
mod area_pick_tests {
    use super::*;
    use document::entities::{
        BoundaryEdge, BoundaryPath, Circle, Hatch, Insert, MText, PolylineEdge, Text,
    };
    use document::tables::BlockRecord;
    use document::types::{Vector2, Vector3};

    fn ring(low: f64, high: f64) -> BoundaryPath {
        let corners = [[low, low], [high, low], [high, high], [low, high]];
        let corners = corners.map(|[x, y]| Vector2::new(x, y)).to_vec();
        let mut path = BoundaryPath::external();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(corners, true)));
        path
    }

    /// A block of a small circle at 0,0, a text at 20,0, a paragraph at 20,20
    /// and a hatch from 40,40 to 60,60 with a hole from 48 to 52.
    fn drawing(place: impl Fn(&mut Insert)) -> (Document, Handle) {
        let mut document = Document::new();
        let mut record = BlockRecord::new("PART");
        record.handle = document.allocate_handle();
        let owner = record.handle;
        document.block_records.add(record).unwrap();
        let mut hatch = Hatch::new();
        hatch.is_solid = true;
        hatch.paths = vec![ring(40.0, 60.0), ring(48.0, 52.0)];
        for mut entity in [
            EntityType::Circle(Circle::from_center_radius(Vector3::ZERO, 1.0)),
            EntityType::Text(Box::new(Text::with_value("HHHH", Vector3::new(20.0, 0.0, 0.0)).with_height(4.0))),
            EntityType::MText(Box::new(MText::with_value("HHHH", Vector3::new(20.0, 24.0, 0.0)).with_height(4.0))),
            EntityType::Hatch(Box::new(hatch)),
        ] {
            entity.common_mut().owner_handle = owner;
            document.add_entity(entity).unwrap();
        }
        let mut insert = Insert::new("PART", Vector3::new(100.0, 0.0, 0.0));
        place(&mut insert);
        let handle = document.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
        (document, handle)
    }

    fn picked(document: &Document, handle: Handle, reach: f64, at: DVec3) -> &'static str {
        let mut command = NcopyCommand::new(document, false);
        command.line_reach = reach;
        let _ = command.on_entity_pick(handle, at);
        match command.selected.first().map(|&(handle, index)| &command.nested[&handle][index]) {
            Some(EntityType::Circle(_)) => "circle",
            Some(EntityType::Text(_)) => "text",
            Some(EntityType::MText(_)) => "mtext",
            Some(EntityType::Hatch(_)) => "hatch",
            Some(_) => "other",
            None => "nothing",
        }
    }

    #[test]
    fn a_click_in_a_nested_text_or_hatch_picks_it() {
        let (document, insert) = drawing(|_| {});
        let at = |x, y| picked(&document, insert, 0.0, DVec3::new(100.0 + x, y, 0.0));
        assert_eq!(at(22.0, 2.0), "text");
        assert_eq!(at(22.0, 22.0), "mtext");
        assert_eq!(at(44.0, 44.0), "hatch");
        assert_eq!(at(0.0, 1.0), "circle");
        // Outside everything the nearest object is taken, as for lines.
        assert_eq!(at(3.0, 0.0), "circle");
        assert_eq!(at(62.0, 50.0), "hatch");
    }

    #[test]
    fn a_nested_text_is_picked_where_a_turned_or_mirrored_block_shows_it() {
        let turned = |insert: &mut Insert| insert.rotation = std::f64::consts::FRAC_PI_2;
        let (document, insert) = drawing(turned);
        assert_eq!(picked(&document, insert, 0.0, DVec3::new(98.0, 22.0, 0.0)), "text");
        assert_eq!(picked(&document, insert, 0.0, DVec3::new(56.0, 44.0, 0.0)), "hatch");
        let (document, insert) = drawing(|insert| insert.set_x_scale(-1.0));
        assert_eq!(picked(&document, insert, 0.0, DVec3::new(78.0, 2.0, 0.0)), "text");
        assert_eq!(picked(&document, insert, 0.0, DVec3::new(56.0, 44.0, 0.0)), "hatch");
    }

    #[test]
    fn a_line_within_reach_of_the_click_wins_over_the_area_behind_it() {
        let mut document = Document::new();
        let mut record = BlockRecord::new("PART");
        record.handle = document.allocate_handle();
        let owner = record.handle;
        document.block_records.add(record).unwrap();
        let mut hatch = Hatch::new();
        hatch.is_solid = true;
        hatch.paths = vec![ring(-10.0, 10.0)];
        for mut entity in [
            EntityType::Circle(Circle::from_center_radius(Vector3::ZERO, 5.0)),
            EntityType::Hatch(Box::new(hatch)),
        ] {
            entity.common_mut().owner_handle = owner;
            document.add_entity(entity).unwrap();
        }
        let insert = EntityType::Insert(Box::new(Insert::new("PART", Vector3::ZERO)));
        let insert = document.add_entity(insert).unwrap();
        assert_eq!(picked(&document, insert, 0.5, DVec3::new(5.2, 0.0, 0.0)), "circle");
        assert_eq!(picked(&document, insert, 0.1, DVec3::new(5.2, 0.0, 0.0)), "hatch");
    }
}
