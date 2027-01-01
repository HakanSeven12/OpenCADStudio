use document::{EntityType, Handle};
use glam::DVec3;
use ocs_geom::space::polygon;

use crate::command::{
    AreaPreviewRegion, AreaPreviewSource, CadCommand, CmdOption, CmdResult, SelectionEntity,
    WorkingPlane,
};
use crate::entities::curve::entity_curve;
use crate::entities::traits::EntityTypeOps;
use crate::scene::model::wire_model::WireModel;

#[derive(Clone, Copy, PartialEq, Eq)]
enum AreaMode {
    Single,
    Add,
    Subtract,
}

#[derive(Clone, Copy)]
pub struct AreaMeasurement {
    pub area: f64,
    pub perimeter: Option<f64>,
}

pub struct AreaCommand {
    mode: AreaMode,
    points: Vec<DVec3>,
    objects_gathering: bool,
    selected_entities: Vec<SelectionEntity>,
    // Recompute exact curve measurements only when the selection changes,
    // not on every UI frame while showing the live readout.
    selection_preview: Option<AreaMeasurement>,
    preview_regions: Vec<AreaPreviewRegion>,
    total_area: f64,
    total_perimeter: f64,
    /// Picked points are measured in this plane (the current UCS XY).
    plane: WorkingPlane,
}

impl Default for AreaCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl AreaCommand {
    pub fn new() -> Self {
        Self {
            mode: AreaMode::Single,
            points: Vec::new(),
            objects_gathering: false,
            selected_entities: Vec::new(),
            selection_preview: None,
            preview_regions: Vec::new(),
            total_area: 0.0,
            total_perimeter: 0.0,
            plane: WorkingPlane::default(),
        }
    }

    /// Area and perimeter of picked points, measured in a plane parallel to
    /// `plane`. Snapped corners can sit at different elevations (survey
    /// linework carries heights); the measured area is the outline seen in
    /// the working plane, not a skew ring through space.
    pub fn plane_measurement(plane: WorkingPlane, points: &[DVec3]) -> AreaMeasurement {
        let flat: Vec<DVec3> = points
            .iter()
            .map(|point| plane.to_local(*point).truncate().extend(0.0))
            .collect();
        Self::point_measurement(&flat, true)
    }

    fn option(label: String, keyword: &str) -> CmdOption {
        CmdOption {
            source_label: None,
            label,
            keyword: keyword.to_string(),
        }
    }

    /// Area and perimeter of a ring of picked points.
    ///
    /// Measured in space rather than in projection — a picked sequence need
    /// not lie in a coordinate plane, and flattening it to XY first would
    /// report its shadow.
    pub fn point_measurement(points: &[DVec3], close_perimeter: bool) -> AreaMeasurement {
        if points.len() < 2 {
            return AreaMeasurement {
                area: 0.0,
                perimeter: Some(0.0),
            };
        }
        let ring: Vec<[f64; 3]> = points.iter().map(|p| [p.x, p.y, p.z]).collect();
        let perimeter = if close_perimeter {
            polygon::perimeter(&ring)
        } else {
            polygon::chain_length(&ring)
        };
        AreaMeasurement {
            area: polygon::area(&ring),
            perimeter: Some(perimeter),
        }
    }

    /// Area and perimeter of an entity whose geometry is a planar curve.
    ///
    /// Both exact: the kernel measures the curve rather than a polygon
    /// through some of its points, so a bulged polyline counts each arc's own
    /// bite and length, and a spline is integrated rather than sampled.
    fn curve_measurement(entity: &EntityType) -> Option<AreaMeasurement> {
        let curve = entity_curve(entity)?;
        let perimeter = curve.length();
        Some(AreaMeasurement {
            area: curve.curve.chord_closed_area()?.abs(),
            perimeter: perimeter.is_finite().then_some(perimeter),
        })
    }

    pub fn entity_measurement(entity: &EntityType) -> Option<AreaMeasurement> {
        // Anything the converter recognises is measured from its own curve.
        if let Some(measurement) = Self::curve_measurement(entity) {
            return Some(measurement);
        }
        match entity {
            // What is left is the genuinely spatial: a 3D polyline, and a
            // spline whose points wander off any plane. Both are measured as
            // rings of points in space.
            EntityType::Polyline(polyline) => {
                let points = polyline
                    .vertices
                    .iter()
                    .map(|vertex| {
                        DVec3::new(vertex.location.x, vertex.location.y, vertex.location.z)
                    })
                    .collect::<Vec<_>>();
                Some(Self::point_measurement(&points, polyline.is_closed()))
            }
            EntityType::Polyline3D(polyline) => {
                let points = crate::entities::polyline::drawn_vertices3d(polyline)
                    .into_iter()
                    .map(|vertex| {
                        DVec3::new(vertex.position.x, vertex.position.y, vertex.position.z)
                    })
                    .collect::<Vec<_>>();
                Some(Self::point_measurement(&points, polyline.is_closed()))
            }
            EntityType::Spline(spline) => {
                let points = crate::entities::spline::measurement_polyline(spline)
                    .into_iter()
                    .map(|point| DVec3::new(point[0], point[1], point[2]))
                    .collect::<Vec<_>>();
                Some(Self::point_measurement(
                    &points,
                    spline.flags.closed || spline.flags.periodic,
                ))
            }
            _ => entity.mass_props().map(|props| AreaMeasurement {
                area: props.area,
                perimeter: Some(props.perimeter),
            }),
        }
    }

    fn selection_entity_measurement(entity: &SelectionEntity) -> Option<AreaMeasurement> {
        Self::entity_measurement(&entity.entity).or_else(|| {
            entity.surface_area.map(|area| AreaMeasurement {
                area,
                perimeter: None,
            })
        })
    }

    fn selection_measurement(&self) -> Option<(AreaMeasurement, Vec<Handle>)> {
        let measured = self
            .selected_entities
            .iter()
            .filter_map(|entity| {
                Self::selection_entity_measurement(entity)
                    .map(|measurement| (entity.handle, measurement))
            })
            .collect::<Vec<_>>();
        if measured.is_empty() {
            return None;
        }

        let area = measured
            .iter()
            .map(|(_, measurement)| measurement.area)
            .sum();
        let perimeter = measured
            .iter()
            .map(|(_, measurement)| measurement.perimeter)
            .collect::<Option<Vec<_>>>()
            .map(|values| values.into_iter().sum());
        let handles = measured.into_iter().map(|(handle, _)| handle).collect();
        Some((AreaMeasurement { area, perimeter }, handles))
    }

    /// A command-line result: every LUPREC place and the zero inches,
    /// whatever DIMZIN says, as MEASUREGEOM writes its Area.
    fn result_message(measurement: AreaMeasurement) -> String {
        match measurement.perimeter {
            Some(perimeter) => crate::tr!(
                "area",
                "result",
                area = crate::entities::prompt_values::area(measurement.area),
                perimeter = crate::entities::prompt_values::length(perimeter),
            ),
            None => crate::tr!(
                "area",
                "result-area-only",
                area = crate::entities::prompt_values::area(measurement.area),
            ),
        }
    }

    fn running_result_message(&self, measurement: AreaMeasurement) -> String {
        match measurement.perimeter {
            Some(perimeter) => crate::tr!(
                "area",
                "running-result",
                area = crate::entities::prompt_values::area(measurement.area),
                perimeter = crate::entities::prompt_values::length(perimeter),
                total_area = crate::entities::prompt_values::area(self.total_area),
                total_perimeter = crate::entities::prompt_values::length(self.total_perimeter),
            ),
            None => crate::tr!(
                "area",
                "running-result-area-only",
                area = crate::entities::prompt_values::area(measurement.area),
                total_area = crate::entities::prompt_values::area(self.total_area),
            ),
        }
    }

    fn finish_measurement(&mut self, measurement: AreaMeasurement, deselect: bool) -> CmdResult {
        if self.mode == AreaMode::Single {
            return CmdResult::Measurement(Self::result_message(measurement));
        }

        let sign = if self.mode == AreaMode::Add {
            1.0
        } else {
            -1.0
        };
        self.total_area += sign * measurement.area;
        if let Some(perimeter) = measurement.perimeter {
            self.total_perimeter += sign * perimeter;
        }
        self.points.clear();
        self.objects_gathering = false;
        self.selected_entities.clear();
        self.selection_preview = None;
        let message = self.running_result_message(measurement);
        if deselect {
            CmdResult::ReportMeasurementAndDeselect(message)
        } else {
            CmdResult::ReportMeasurement(message)
        }
    }
}

impl CadCommand for AreaCommand {
    fn name(&self) -> &'static str {
        "AREA"
    }

    fn prompt(&self) -> String {
        if self.objects_gathering {
            return crate::tr!("area", "prompt-objects");
        }
        if !self.points.is_empty() {
            return crate::tr!("area", "prompt-next", count = self.points.len());
        }
        match self.mode {
            AreaMode::Single => crate::tr!("area", "prompt-first"),
            AreaMode::Add => crate::tr!("area", "prompt-add"),
            AreaMode::Subtract => crate::tr!("area", "prompt-subtract"),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.objects_gathering {
            return vec![Self::option(crate::tr!("area", "option-back"), "BACK")];
        }
        if !self.points.is_empty() {
            return Vec::new();
        }
        let objects = || Self::option(crate::tr!("area", "option-objects"), "OBJECTS");
        let add = || Self::option(crate::tr!("area", "option-add"), "ADD");
        let subtract = || Self::option(crate::tr!("area", "option-subtract"), "SUBTRACT");
        match self.mode {
            AreaMode::Single => vec![objects(), add(), subtract()],
            AreaMode::Add => vec![objects(), subtract()],
            AreaMode::Subtract => vec![objects(), add()],
        }
    }

    fn wants_text_input(&self) -> bool {
        !self.objects_gathering
    }

    fn point_step_accepts_keywords(&self) -> bool {
        !self.objects_gathering
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let input = text.trim().to_ascii_uppercase();
        if self.objects_gathering {
            if matches!(input.as_str(), "B" | "BACK") {
                if let Some((measurement, handles)) = self.selection_measurement() {
                    if self.mode != AreaMode::Single {
                        self.preview_regions.push(AreaPreviewRegion {
                            source: AreaPreviewSource::Handles(handles),
                            subtract: self.mode == AreaMode::Subtract,
                        });
                    }
                    return Some(self.finish_measurement(measurement, true));
                }
                self.objects_gathering = false;
                self.selected_entities.clear();
                self.selection_preview = None;
                return Some(CmdResult::DeselectAndContinue);
            }
            return Some(CmdResult::NeedPoint);
        }
        if !self.points.is_empty() {
            return Some(CmdResult::NeedPoint);
        }
        match input.as_str() {
            "O" | "OBJECT" | "OBJECTS" => self.objects_gathering = true,
            "A" | "ADD" => self.mode = AreaMode::Add,
            "S" | "SUBTRACT" => self.mode = AreaMode::Subtract,
            _ => return Some(CmdResult::NeedPoint),
        }
        Some(CmdResult::NeedPoint)
    }

    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn on_point(&mut self, point: DVec3) -> CmdResult {
        if self.objects_gathering {
            return CmdResult::NeedPoint;
        }
        self.points.push(point);
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.objects_gathering {
            let Some((measurement, handles)) = self.selection_measurement() else {
                self.selected_entities.clear();
                self.selection_preview = None;
                return CmdResult::ReportMeasurementAndDeselect(crate::tr!(
                    "area",
                    "objects-not-measurable"
                ));
            };
            if self.mode != AreaMode::Single {
                self.preview_regions.push(AreaPreviewRegion {
                    source: AreaPreviewSource::Handles(handles),
                    subtract: self.mode == AreaMode::Subtract,
                });
            }
            return self.finish_measurement(measurement, true);
        }
        if self.points.is_empty() {
            self.objects_gathering = true;
            return CmdResult::NeedPoint;
        }
        if self.points.len() < 3 {
            return CmdResult::Cancel;
        }
        let measurement = Self::plane_measurement(self.plane, &self.points);
        if self.mode != AreaMode::Single {
            self.preview_regions.push(AreaPreviewRegion {
                source: AreaPreviewSource::Boundary(
                    self.points.iter().map(|point| [point.x, point.y]).collect(),
                ),
                subtract: self.mode == AreaMode::Subtract,
            });
        }
        self.finish_measurement(measurement, false)
    }

    fn on_mouse_move(&mut self, point: DVec3) -> Option<WireModel> {
        if self.objects_gathering || self.points.is_empty() {
            return None;
        }
        let to_render = |p: DVec3| p.to_array();
        let mut points = self
            .points
            .iter()
            .map(|point| to_render(*point))
            .collect::<Vec<_>>();
        points.push(to_render(point));
        points.push(to_render(self.points[0]));
        // Preview geometry is f64; `solid_f64` keeps the residual so the
        // boundary stays on the picked points at UTM-scale coordinates.
        Some(WireModel::solid_f64(
            "area_preview".into(),
            points,
            WireModel::CYAN,
            false,
        ))
    }

    fn live_readout(&self) -> Option<&dyn crate::command::MeasurementReadout> {
        Some(self)
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn host_display(&self) -> Option<&dyn crate::command::HostDisplay> {
        Some(self)
    }

    fn selection_entities(&self) -> Option<&dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn selection_entities_mut(&mut self) -> Option<&mut dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for AreaCommand {
    fn is_selection_gathering(&self) -> bool {
        self.objects_gathering
    }
    fn on_selection_complete(&mut self, _handles: Vec<Handle>) -> CmdResult {
        CmdResult::NeedPoint
    }
}

impl crate::command::SelectionEntities for AreaCommand {
    fn needs_selection_entities(&self) -> bool {
        true
    }
    fn inject_selection_entities(&mut self, entities: Vec<SelectionEntity>) {
        self.selected_entities = entities;
        self.selection_preview = self.selection_measurement().map(|(value, _)| value);
    }
}

impl crate::command::HostDisplay for AreaCommand {
    fn area_preview_regions(&self) -> Option<Vec<AreaPreviewRegion>> {
        let mut regions = self.preview_regions.clone();
        if self.objects_gathering {
            let handles = self
                .selected_entities
                .iter()
                .map(|entity| entity.handle)
                .collect::<Vec<_>>();
            if !handles.is_empty() {
                regions.push(AreaPreviewRegion {
                    source: AreaPreviewSource::Handles(handles),
                    subtract: self.mode == AreaMode::Subtract,
                });
            }
        } else if self.points.len() >= 3 {
            regions.push(AreaPreviewRegion {
                source: AreaPreviewSource::Boundary(
                    self.points.iter().map(|point| [point.x, point.y]).collect(),
                ),
                subtract: self.mode == AreaMode::Subtract,
            });
        }
        Some(regions)
    }
}

impl crate::command::SelectionOptions for AreaCommand {
    fn selection_forces_add(&self) -> bool {
        self.objects_gathering
    }
}

impl crate::command::MeasurementReadout for AreaCommand {
    fn has_measurement_readout(&self) -> bool {
        true
    }
    fn measurement_readout(&self, cursor: DVec3) -> Option<String> {
        let measurement = if self.objects_gathering {
            self.selection_preview?
        } else {
            if self.points.len() < 2 || !cursor.is_finite() {
                return None;
            }
            let mut points = self.points.clone();
            points.push(cursor);
            Self::plane_measurement(self.plane, &points)
        };
        if self.mode == AreaMode::Single {
            Some(Self::result_message(measurement))
        } else {
            let sign = if self.mode == AreaMode::Add {
                1.0
            } else {
                -1.0
            };
            Some(crate::tr!(
                "measurement",
                "area-preview",
                current = Self::result_message(measurement),
                total =
                    crate::entities::common::format_area(self.total_area + sign * measurement.area)
            ))
        }
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["AREA"] });

#[cfg(test)]
mod measurement_tests {
    use super::*;
    #[test]
    fn live_area_matches_final_result_without_changing_points() {
        let mut command = AreaCommand::new();
        command.on_point(DVec3::ZERO);
        assert!(command.live_readout().and_then(|c| c.measurement_readout(DVec3::Y)).is_none());
        command.on_point(DVec3::X * 4.0);
        let cursor = DVec3::Y * 3.0;
        let preview = command.live_readout().and_then(|c| c.measurement_readout(cursor)).unwrap();
        assert_eq!(command.points.len(), 2);
        command.on_point(cursor);
        let CmdResult::Measurement(text) = command.on_enter() else {
            panic!("result");
        };
        assert_eq!(preview, text);
    }
    #[test]
    fn add_subtract_preview_does_not_change_total() {
        let mut command = AreaCommand::new();
        command.on_text_input("ADD");
        for p in [DVec3::ZERO, DVec3::X * 4.0, DVec3::Y * 3.0] {
            command.on_point(p);
        }
        assert!(matches!(
            command.on_enter(),
            CmdResult::ReportMeasurement(_)
        ));
        command.on_text_input("SUBTRACT");
        command.on_point(DVec3::ZERO);
        command.on_point(DVec3::X * 2.0);
        assert!(command
            .live_readout().and_then(|c| c.measurement_readout(DVec3::Y * 2.0))
            .unwrap()
            .contains(&crate::entities::common::format_area(4.0)));
        assert_eq!(command.total_area, 6.0);
    }
    #[test]
    fn object_readout_refreshes_with_selection_and_clears_when_empty() {
        let mut command = AreaCommand::new();
        command.on_text_input("OBJECTS");
        let circle = |radius| SelectionEntity {
            handle: Handle::new(1),
            entity: EntityType::Circle(document::Circle::from_coords(0.0, 0.0, 0.0, radius)),
            surface_area: None,
        };
        if let Some(c) = command.selection_entities_mut() {
            c.inject_selection_entities(vec![circle(2.0)]);
        }
        let first = command.live_readout().and_then(|c| c.measurement_readout(DVec3::ZERO)).unwrap();
        if let Some(c) = command.selection_entities_mut() {
            c.inject_selection_entities(vec![circle(3.0)]);
        }
        let preview = command.live_readout().and_then(|c| c.measurement_readout(DVec3::X)).unwrap();
        assert_ne!(first, preview);
        let CmdResult::Measurement(result) = command.on_enter() else {
            panic!("result")
        };
        assert_eq!(preview, result);
        command.on_text_input("OBJECTS");
        if let Some(c) = command.selection_entities_mut() {
            c.inject_selection_entities(Vec::new());
        }
        assert!(command.live_readout().and_then(|c| c.measurement_readout(DVec3::ZERO)).is_none());
    }
    /// AREA's result is a command-line result: DIMZIN 0 leaves the zero
    /// inches out of a dimension, not out of the perimeter, and DIMZIN 8
    /// leaves the trailing zeros in.
    #[test]
    fn result_keeps_the_zero_inches_and_places_whatever_dimzin_says() {
        use crate::entities::common::{set_unit_context, unit_context};
        let previous = unit_context();
        let measure = |lunits, dimzin| {
            set_unit_context(crate::entities::common::UnitContext {
                lunits,
                luprec: 4,
                dimzin,
                ..previous
            });
            // A 4" by 2" rectangle: perimeter 12", area 8 square inches.
            let mut command = AreaCommand::new();
            for p in [
                DVec3::ZERO,
                DVec3::X * 4.0,
                DVec3::new(4.0, 2.0, 0.0),
                DVec3::Y * 2.0,
            ] {
                command.on_point(p);
            }
            let CmdResult::Measurement(text) = command.on_enter() else {
                panic!("result");
            };
            text
        };

        let text = measure(4, 0);
        assert!(text.contains("1'-0\""), "{text}");

        let text = measure(2, 8);
        assert!(text.contains("8.0000"), "{text}");
        assert!(text.contains("12.0000"), "{text}");
        set_unit_context(previous);
    }
}

inventory::submit!(crate::command::CommandStart::new(&["AREA"], || Box::new(
    AreaCommand::new()
)));
