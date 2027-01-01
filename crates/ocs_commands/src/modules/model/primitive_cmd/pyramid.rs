// The pyramid of the primitive commands: its base, its axis and its preview.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PyramidType {
    Circumscribed,
    Inscribed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PyramidStep {
    BaseCenter,
    Sides,
    EdgeFirst,
    EdgeSecond,
    BaseRadius,
    Height,
    HeightAfterTopRadius,
    HeightFirstPoint,
    HeightSecondPoint,
    AxisEndpoint,
    TopRadius,
}

#[derive(Clone, Copy)]
pub(super) struct PyramidDefaults {
    pub(super) displayed_base_radius: f64,
    pub(super) displayed_top_radius: f64,
    pub(super) height: f64,
    pub(super) sides: usize,
    pub(super) kind: PyramidType,
}

impl Default for PyramidDefaults {
    fn default() -> Self {
        Self {
            displayed_base_radius: 1.0,
            displayed_top_radius: 0.0,
            height: 1.0,
            sides: 4,
            kind: PyramidType::Circumscribed,
        }
    }
}

pub(super) fn pyramid_defaults() -> &'static Mutex<PyramidDefaults> {
    static DEFAULTS: OnceLock<Mutex<PyramidDefaults>> = OnceLock::new();
    DEFAULTS.get_or_init(|| Mutex::new(PyramidDefaults::default()))
}

fn pyramid_apothem_factor(sides: usize) -> f64 {
    (std::f64::consts::PI / sides.max(3) as f64).cos()
}

pub(super) fn pyramid_display_to_circumradius(value: f64, kind: PyramidType, sides: usize) -> f64 {
    match kind {
        PyramidType::Circumscribed => value / pyramid_apothem_factor(sides),
        PyramidType::Inscribed => value,
    }
}

fn pyramid_circumradius_to_display(value: f64, kind: PyramidType, sides: usize) -> f64 {
    match kind {
        PyramidType::Circumscribed => value * pyramid_apothem_factor(sides),
        PyramidType::Inscribed => value,
    }
}

impl PrimitiveCommand {
    fn pyramid_frame_at(&self, center: DVec3) -> WorkingPlane {
        WorkingPlane {
            origin: center,
            x: self.plane.x,
            y: self.plane.y,
            z: self.plane.z,
        }
    }

    fn set_pyramid_type(&mut self, kind: PyramidType) {
        let displayed_top = pyramid_circumradius_to_display(
            self.pyramid_top_radius,
            self.pyramid_type,
            self.pyramid_sides,
        );
        self.pyramid_type = kind;
        self.pyramid_top_radius =
            pyramid_display_to_circumradius(displayed_top, kind, self.pyramid_sides);
    }

    pub(super) fn pyramid_set_base_from_point(&mut self, point: DVec3) -> bool {
        let Some(frame) = self.pyramid_frame else {
            return false;
        };
        let delta = point - frame.origin;
        let planar = delta - frame.z * delta.dot(frame.z);
        let displayed_radius = planar.length();
        let Some(direction) = planar.try_normalize() else {
            return false;
        };
        if !displayed_radius.is_finite() || displayed_radius < 1e-6 {
            return false;
        }
        let x = match self.pyramid_type {
            PyramidType::Inscribed => direction,
            PyramidType::Circumscribed => {
                let half = std::f64::consts::PI / self.pyramid_sides as f64;
                direction * half.cos() - frame.z.cross(direction) * half.sin()
            }
        };
        let Some(x) = x.try_normalize() else {
            return false;
        };
        let Some(y) = frame.z.cross(x).try_normalize() else {
            return false;
        };
        self.pyramid_frame = Some(WorkingPlane::new(frame.origin, x, y));
        self.pyramid_base_radius = pyramid_display_to_circumradius(
            displayed_radius,
            self.pyramid_type,
            self.pyramid_sides,
        );
        self.pyramid_step = PyramidStep::Height;
        true
    }

    fn pyramid_set_base_from_edge(&mut self, first: DVec3, second: DVec3) -> bool {
        let delta = second - first;
        let planar = delta - self.plane.z * delta.dot(self.plane.z);
        let length = planar.length();
        let Some(edge) = planar.try_normalize() else {
            return false;
        };
        if !length.is_finite() || length < 1e-6 {
            return false;
        }
        let radius = length / (2.0 * (std::f64::consts::PI / self.pyramid_sides as f64).sin());
        let apothem = radius * pyramid_apothem_factor(self.pyramid_sides);
        let center = (first + second) * 0.5 + self.plane.z.cross(edge) * apothem;
        let Some(x) = (first - center).try_normalize() else {
            return false;
        };
        let Some(y) = self.plane.z.cross(x).try_normalize() else {
            return false;
        };
        self.pyramid_frame = Some(WorkingPlane::new(center, x, y));
        self.pyramid_base_radius = radius;
        self.pyramid_step = PyramidStep::Height;
        true
    }

    fn pyramid_axis_frame(&self, axis: DVec3) -> Option<(WorkingPlane, f64)> {
        let current = self.pyramid_frame?;
        let height = axis.length();
        if !height.is_finite() || height < 1e-6 {
            return None;
        }
        let z = axis / height;
        let mut x = current.x - z * current.x.dot(z);
        if x.length_squared() < 1e-12 {
            x = current.y - z * current.y.dot(z);
        }
        let x = x.try_normalize()?;
        let y = z.cross(x).try_normalize()?;
        Some((WorkingPlane::new(current.origin, x, y), height))
    }

    fn build_pyramid(&self, axis: DVec3) -> Option<(ocs_solid::model::Brep, SolidHistoryOperation, f64)> {
        let (frame, height) = self.pyramid_axis_frame(axis)?;
        let local = solid_model::pyramid_frustum_solid(
            [0.0; 3],
            self.pyramid_base_radius,
            self.pyramid_top_radius,
            height,
            self.pyramid_sides,
        )?;
        let placed = solid_model::placed(
            &local,
            frame.x.to_array(),
            frame.y.to_array(),
            frame.z.to_array(),
            frame.origin.to_array(),
        )?;
        Some((
            placed,
            crate::scene::model::solid_history::pyramid_op(
                history_transform(frame),
                self.pyramid_base_radius,
                self.pyramid_top_radius,
                height,
                self.pyramid_sides,
                self.pyramid_type == PyramidType::Inscribed,
            ),
            height,
        ))
    }

    fn commit_pyramid_axis(&self, axis: DVec3) -> CmdResult {
        let Some((solid, history, height)) = self.build_pyramid(axis) else {
            return CmdResult::NeedPoint;
        };
        if let Ok(mut defaults) = pyramid_defaults().lock() {
            *defaults = PyramidDefaults {
                displayed_base_radius: pyramid_circumradius_to_display(
                    self.pyramid_base_radius,
                    self.pyramid_type,
                    self.pyramid_sides,
                ),
                displayed_top_radius: pyramid_circumradius_to_display(
                    self.pyramid_top_radius,
                    self.pyramid_type,
                    self.pyramid_sides,
                ),
                height,
                sides: self.pyramid_sides,
                kind: self.pyramid_type,
            };
        }
        let Some(document) = crate::scene::convert::acis_export::solid_to_sat(&solid) else {
            return CmdResult::Cancel;
        };
        let mut entity = Solid3D::new();
        entity.set_sat_document(&document);
        entity.wires = solid_model::edge_wires(&solid);
        self.finish(CmdResult::Edit(DocumentEdit::CommitSolid {
            entity: EntityType::Solid3D(Box::new(entity)),
            solid: Box::new(solid),
            history,
            erase_source: None,
        }))
    }

    pub(super) fn commit_pyramid_height(&self, height: f64) -> CmdResult {
        let Some(frame) = self.pyramid_frame else {
            return CmdResult::NeedPoint;
        };
        if !height.is_finite() || height.abs() < 1e-6 {
            return CmdResult::NeedPoint;
        }
        self.commit_pyramid_axis(frame.z * height)
    }

    pub(super) fn pyramid_height_at(&self, point: DVec3) -> Option<f64> {
        let frame = self.pyramid_frame?;
        Some((point - frame.origin).dot(frame.z))
    }

    fn pyramid_polygon(frame: WorkingPlane, radius: f64, sides: usize, z: f64) -> Vec<DVec3> {
        (0..sides)
            .map(|index| {
                let angle = std::f64::consts::TAU * index as f64 / sides as f64;
                frame.origin
                    + frame.x * (radius * angle.cos())
                    + frame.y * (radius * angle.sin())
                    + frame.z * z
            })
            .collect()
    }

    fn pyramid_preview(&self, axis: DVec3) -> Option<WireModel> {
        let (frame, height) = self.pyramid_axis_frame(axis)?;
        let base = Self::pyramid_polygon(frame, self.pyramid_base_radius, self.pyramid_sides, 0.0);
        let top = Self::pyramid_polygon(frame, self.pyramid_top_radius, self.pyramid_sides, height);
        let apex = frame.origin + frame.z * height;
        let mut points = Vec::new();
        push_path_loop(&mut points, &base);
        if self.pyramid_top_radius > 1e-9 {
            push_path_loop(&mut points, &top);
        }
        for index in 0..self.pyramid_sides {
            push_segment(
                &mut points,
                base[index],
                if self.pyramid_top_radius > 1e-9 {
                    top[index]
                } else {
                    apex
                },
            );
        }
        Some(wire("primitive_height_preview", points))
    }

    fn pyramid_base_preview(
        &self,
        frame: WorkingPlane,
        displayed_radius: f64,
    ) -> Option<WireModel> {
        if !displayed_radius.is_finite() || displayed_radius < 1e-9 {
            return None;
        }
        let radius = pyramid_display_to_circumradius(
            displayed_radius,
            self.pyramid_type,
            self.pyramid_sides,
        );
        let points = Self::pyramid_polygon(frame, radius, self.pyramid_sides, 0.0);
        let mut wire_points = Vec::new();
        push_path_loop(&mut wire_points, &points);
        Some(wire("primitive_preview", wire_points))
    }

    pub(super) fn pyramid_prompt(&self) -> String {
        let base_default = self.pyramid_defaults.displayed_base_radius;
        let top_default = self.pyramid_defaults.displayed_top_radius;
        match self.pyramid_step {
            PyramidStep::BaseCenter => {
                crate::tf!("PYRAMID  Specify center point of base or [Edge/Sides]:").into_owned()
            }
            PyramidStep::Sides => {
                crate::tf!("PYRAMID  Enter number of sides <{}>:", self.pyramid_sides).into_owned()
            }
            PyramidStep::EdgeFirst => t!("PYRAMID  Specify first endpoint of edge:").into_owned(),
            PyramidStep::EdgeSecond => t!("PYRAMID  Specify second endpoint of edge:").into_owned(),
            PyramidStep::BaseRadius => match self.pyramid_type {
                PyramidType::Circumscribed => crate::tf!(
                    "PYRAMID  Specify base radius or [Inscribed] <{}>:",
                    crate::entities::prompt_values::length(base_default)
                )
                .into_owned(),
                PyramidType::Inscribed => crate::tf!(
                    "PYRAMID  Specify base radius or [Circumscribed] <{}>:",
                    crate::entities::prompt_values::length(base_default)
                )
                .into_owned(),
            },
            PyramidStep::Height => crate::tf!(
                "PYRAMID  Specify height or [2Point/Axis endpoint/Top radius] <{}>:",
                crate::entities::prompt_values::length(self.pyramid_defaults.height)
            )
            .into_owned(),
            PyramidStep::HeightAfterTopRadius => crate::tf!(
                "PYRAMID  Specify height or [2Point/Axis endpoint] <{}>:",
                crate::entities::prompt_values::length(self.pyramid_defaults.height)
            )
            .into_owned(),
            PyramidStep::HeightFirstPoint => {
                t!("PYRAMID  Specify first point for height:").into_owned()
            }
            PyramidStep::HeightSecondPoint => {
                t!("PYRAMID  Specify second point for height:").into_owned()
            }
            PyramidStep::AxisEndpoint => t!("PYRAMID  Specify axis endpoint:").into_owned(),
            PyramidStep::TopRadius => crate::tf!(
                "PYRAMID  Specify top radius <{}>:",
                crate::entities::prompt_values::length(top_default)
            )
            .into_owned(),
        }
    }

    pub(super) fn pyramid_options(&self) -> Vec<CmdOption> {
        match self.pyramid_step {
            PyramidStep::BaseCenter => vec![
                CmdOption::new(t!("Edge").as_ref(), "E"),
                CmdOption::new(t!("Sides").as_ref(), "S"),
            ],
            PyramidStep::BaseRadius => vec![match self.pyramid_type {
                PyramidType::Circumscribed => CmdOption::new(t!("Inscribed").as_ref(), "I"),
                PyramidType::Inscribed => CmdOption::new(t!("Circumscribed").as_ref(), "C"),
            }],
            PyramidStep::Height => vec![
                CmdOption::new("2Point", "2P"),
                CmdOption::new(t!("Axis endpoint").as_ref(), "A"),
                CmdOption::new(t!("Top radius").as_ref(), "T"),
            ],
            PyramidStep::HeightAfterTopRadius => vec![
                CmdOption::new("2Point", "2P"),
                CmdOption::new(t!("Axis endpoint").as_ref(), "A"),
            ],
            _ => Vec::new(),
        }
    }

    pub(super) fn on_pyramid_point(&mut self, point: DVec3) -> CmdResult {
        match self.pyramid_step {
            PyramidStep::BaseCenter => {
                self.pyramid_frame = Some(self.pyramid_frame_at(point));
                self.pyramid_step = PyramidStep::BaseRadius;
                CmdResult::NeedPoint
            }
            PyramidStep::EdgeFirst => {
                self.pyramid_edge_first = Some(point);
                self.pyramid_step = PyramidStep::EdgeSecond;
                CmdResult::NeedPoint
            }
            PyramidStep::EdgeSecond => {
                if let Some(first) = self.pyramid_edge_first {
                    self.pyramid_set_base_from_edge(first, point);
                }
                CmdResult::NeedPoint
            }
            PyramidStep::BaseRadius => {
                self.pyramid_set_base_from_point(point);
                CmdResult::NeedPoint
            }
            PyramidStep::Height | PyramidStep::HeightAfterTopRadius => self
                .pyramid_height_at(point)
                .map(|height| self.commit_pyramid_height(height))
                .unwrap_or(CmdResult::NeedPoint),
            PyramidStep::HeightFirstPoint => {
                self.pyramid_height_first = Some(point);
                self.pyramid_step = PyramidStep::HeightSecondPoint;
                CmdResult::NeedPoint
            }
            PyramidStep::HeightSecondPoint => self
                .pyramid_height_first
                .map(|first| self.commit_pyramid_height(first.distance(point)))
                .unwrap_or(CmdResult::NeedPoint),
            PyramidStep::AxisEndpoint => {
                let Some(frame) = self.pyramid_frame else {
                    return CmdResult::NeedPoint;
                };
                self.commit_pyramid_axis(point - frame.origin)
            }
            PyramidStep::TopRadius => {
                let Some(frame) = self.pyramid_frame else {
                    return CmdResult::NeedPoint;
                };
                let delta = point - frame.origin;
                let displayed = (delta - frame.z * delta.dot(frame.z)).length();
                if displayed.is_finite() {
                    self.pyramid_top_radius = pyramid_display_to_circumradius(
                        displayed,
                        self.pyramid_type,
                        self.pyramid_sides,
                    );
                    self.pyramid_step = PyramidStep::HeightAfterTopRadius;
                }
                CmdResult::NeedPoint
            }
            PyramidStep::Sides => CmdResult::NeedPoint,
        }
    }

    pub(super) fn on_pyramid_text(&mut self, raw: &str) -> Option<CmdResult> {
        let token = raw.trim();
        let upper = token.to_uppercase();
        match self.pyramid_step {
            PyramidStep::BaseCenter => {
                self.pyramid_step = match upper.as_str() {
                    "E" | "EDGE" => PyramidStep::EdgeFirst,
                    "S" | "SIDES" => PyramidStep::Sides,
                    _ => return None,
                };
                return Some(CmdResult::NeedPoint);
            }
            PyramidStep::BaseRadius if matches!(upper.as_str(), "I" | "INSCRIBED") => {
                self.set_pyramid_type(PyramidType::Inscribed);
                return Some(CmdResult::NeedPoint);
            }
            PyramidStep::BaseRadius if matches!(upper.as_str(), "C" | "CIRCUMSCRIBED") => {
                self.set_pyramid_type(PyramidType::Circumscribed);
                return Some(CmdResult::NeedPoint);
            }
            PyramidStep::Height => {
                self.pyramid_step = match upper.as_str() {
                    "2P" | "2POINT" => PyramidStep::HeightFirstPoint,
                    "A" | "AXIS" | "AXIS ENDPOINT" => PyramidStep::AxisEndpoint,
                    "T" | "TOP" | "TOP RADIUS" => PyramidStep::TopRadius,
                    _ => {
                        let height = crate::entities::common::parse_typed_length(token)?;
                        return Some(self.commit_pyramid_height(height));
                    }
                };
                return Some(CmdResult::NeedPoint);
            }
            PyramidStep::HeightAfterTopRadius => {
                self.pyramid_step = match upper.as_str() {
                    "2P" | "2POINT" => PyramidStep::HeightFirstPoint,
                    "A" | "AXIS" | "AXIS ENDPOINT" => PyramidStep::AxisEndpoint,
                    _ => {
                        let height = crate::entities::common::parse_typed_length(token)?;
                        return Some(self.commit_pyramid_height(height));
                    }
                };
                return Some(CmdResult::NeedPoint);
            }
            PyramidStep::Sides => {
                let sides = crate::entities::entry::parse_entry(
                    token,
                    crate::entities::entry::EntryKind::Count,
                )
                .ok()
                .map(|sides| sides.max(0.0) as usize)?;
                if !(3..=32).contains(&sides) {
                    return crate::command::refuse_count(3, 32);
                }
                let displayed_top = pyramid_circumradius_to_display(
                    self.pyramid_top_radius,
                    self.pyramid_type,
                    self.pyramid_sides,
                );
                self.pyramid_sides = sides;
                self.pyramid_top_radius = pyramid_display_to_circumradius(
                    displayed_top,
                    self.pyramid_type,
                    self.pyramid_sides,
                );
                self.pyramid_defaults.sides = sides;
                self.pyramid_step = PyramidStep::BaseCenter;
                return Some(CmdResult::NeedPoint);
            }
            _ => {}
        }
        let number = crate::entities::common::parse_typed_length(token)?;
        match self.pyramid_step {
            PyramidStep::BaseRadius if number > 0.0 => {
                let frame = self.pyramid_frame?;
                self.pyramid_set_base_from_point(frame.origin + frame.x * number)
                    .then_some(CmdResult::NeedPoint)
            }
            PyramidStep::TopRadius if number >= 0.0 => {
                self.pyramid_top_radius =
                    pyramid_display_to_circumradius(number, self.pyramid_type, self.pyramid_sides);
                self.pyramid_step = PyramidStep::HeightAfterTopRadius;
                Some(CmdResult::NeedPoint)
            }
            _ => None,
        }
    }

    pub(super) fn pyramid_mouse_move(&self, point: DVec3) -> Option<WireModel> {
        match self.pyramid_step {
            PyramidStep::EdgeSecond => {
                let first = self.pyramid_edge_first?;
                let mut preview = PrimitiveCommand::new("PYRAMID");
                preview.plane = self.plane;
                preview.pyramid_sides = self.pyramid_sides;
                preview.pyramid_type = self.pyramid_type;
                preview.pyramid_set_base_from_edge(first, point);
                let frame = preview.pyramid_frame?;
                preview.pyramid_base_preview(
                    frame,
                    pyramid_circumradius_to_display(
                        preview.pyramid_base_radius,
                        preview.pyramid_type,
                        preview.pyramid_sides,
                    ),
                )
            }
            PyramidStep::BaseRadius => {
                let frame = self.pyramid_frame?;
                let delta = point - frame.origin;
                let planar = delta - frame.z * delta.dot(frame.z);
                let displayed = planar.length();
                let direction = planar.try_normalize()?;
                let x = match self.pyramid_type {
                    PyramidType::Inscribed => direction,
                    PyramidType::Circumscribed => {
                        let half = std::f64::consts::PI / self.pyramid_sides as f64;
                        direction * half.cos() - frame.z.cross(direction) * half.sin()
                    }
                }
                .try_normalize()?;
                let y = frame.z.cross(x).try_normalize()?;
                self.pyramid_base_preview(WorkingPlane::new(frame.origin, x, y), displayed)
            }
            PyramidStep::Height | PyramidStep::HeightAfterTopRadius => {
                let frame = self.pyramid_frame?;
                self.pyramid_preview(frame.z * self.pyramid_height_at(point)?)
            }
            PyramidStep::HeightSecondPoint => {
                let frame = self.pyramid_frame?;
                self.pyramid_preview(frame.z * self.pyramid_height_first?.distance(point))
            }
            PyramidStep::AxisEndpoint => {
                let frame = self.pyramid_frame?;
                self.pyramid_preview(point - frame.origin)
            }
            _ => None,
        }
    }
}
