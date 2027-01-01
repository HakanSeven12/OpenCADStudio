use crate::command::SelectionGathering;
// HATCHEDIT — edit an existing hatch entity's pattern, scale, or angle.
//
// Workflow:
//   1. Pick or pre-select a Hatch entity.
//   2. Enter options:
//        P <name>     — change pattern (ANSI31, SOLID, etc.)
//        S <value>    — change scale
//        A <degrees>  — change angle
//      Press Enter to apply changes.

use crate::t;
use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdResult, HatchEditOperation};
use crate::command::result::{DocumentEdit, HostRequest};

enum HatcheditStep {
    PickHatch,
    EditOptions {
        handle: Handle,
        name: String,
        scale: f32,
        angle: f32,
    },
}

pub struct HatcheditCommand {
    step: HatcheditStep,
    origin: Option<(f64, f64)>,
    disassociate: bool,
    store_origin: bool,
    current_origin: [f64; 2],
    origin_plane: ocs_geom::space::Plane,
    origin_bounds: Option<([f64; 2], [f64; 2])>,
    origin_bounds_unavailable: bool,
    style: Option<document::entities::HatchStyleType>,
    annotative: Option<bool>,
    annotative_current: bool,
    style_current: document::entities::HatchStyleType,
    input: Option<&'static str>,
    source_appearance: Option<(
        document::types::Color,
        String,
        document::types::Transparency,
    )>,
    current_color: document::types::Color,
    current_transparency: document::types::Transparency,
    boundary_region: bool,
    association_sources: Option<(
        crate::command::WorkingPlane,
        rustc_hash::FxHashMap<Handle, crate::scene::BoundarySource>,
    )>,
    /// The loops found at the internal points picked.
    association_paths: Vec<document::entities::BoundaryPath>,
    /// The loops of the boundary objects selected; a selection holds all
    /// objects picked so far, so each one replaces these.
    selected_paths: Vec<document::entities::BoundaryPath>,
    /// remove boundaries: the picks, in WCS; each takes away the hatch's
    /// loop nearest it (#5071).
    remove_points: Vec<[f64; 3]>,
    /// The picked loops join the hatch's own instead of replacing them
    /// (Add boundaries, #5376). The panel stays open meanwhile (#6410).
    adding: bool,
    /// The Hatch panel's settings as it opened on the hatch, and as edited.
    panel: Option<(
        crate::modules::draw::draw::hatch::HatchSettings,
        crate::modules::draw::draw::hatch::HatchSettings,
    )>,
    /// The hatch that Match Properties took the settings from (#6522).
    inherited: Option<Box<document::entities::Hatch>>,
}

impl Default for HatcheditCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl HatcheditCommand {
    pub fn new() -> Self {
        Self {
            step: HatcheditStep::PickHatch,
            origin: None,
            disassociate: false,
            store_origin: false,
            origin_bounds: None,
            origin_bounds_unavailable: false,
            current_origin: [0.0, 0.0],
            origin_plane: ocs_geom::space::Plane::from_axes(
                [0.0; 3],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
            ),
            style: None,
            annotative: None,
            annotative_current: false,
            style_current: document::entities::HatchStyleType::Normal,
            input: None,
            source_appearance: None,
            current_color: document::types::Color::ByLayer,
            current_transparency: document::types::Transparency::ByLayer,
            boundary_region: false,
            association_sources: None,
            association_paths: Vec::new(),
            selected_paths: Vec::new(),
            remove_points: Vec::new(),
            adding: false,
            panel: None,
            inherited: None,
        }
    }

    pub fn with_handle(
        handle: Handle,
        name: String,
        scale: f32,
        angle: f32,
        annotative: bool,
    ) -> Self {
        Self {
            step: HatcheditStep::EditOptions {
                handle,
                name,
                scale,
                angle,
            },
            origin: None,
            disassociate: false,
            store_origin: false,
            origin_bounds: None,
            origin_bounds_unavailable: false,
            current_origin: [0.0, 0.0],
            origin_plane: ocs_geom::space::Plane::from_axes(
                [0.0; 3],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
            ),
            style: None,
            annotative: None,
            annotative_current: annotative,
            style_current: document::entities::HatchStyleType::Normal,
            input: None,
            source_appearance: None,
            current_color: document::types::Color::ByLayer,
            current_transparency: document::types::Transparency::ByLayer,
            boundary_region: false,
            association_sources: None,
            association_paths: Vec::new(),
            selected_paths: Vec::new(),
            remove_points: Vec::new(),
            adding: false,
            panel: None,
            inherited: None,
        }
    }

    fn apply_result(&self, operation: HatchEditOperation) -> Option<CmdResult> {
        let HatcheditStep::EditOptions {
            handle,
            name,
            scale,
            angle,
        } = &self.step
        else {
            return None;
        };
        Some(CmdResult::Edit(DocumentEdit::HatcheditApply {
            handle: *handle,
            name: name.clone(),
            scale: *scale,
            angle: *angle,
            operation,
        }))
    }

    pub fn for_association(
        handle: Handle,
        name: String,
        scale: f32,
        angle: f32,
        plane: crate::command::WorkingPlane,
        sources: rustc_hash::FxHashMap<Handle, crate::scene::BoundarySource>,
    ) -> Self {
        let mut command = Self::with_handle(handle, name, scale, angle, false);
        command.input = Some("associate-point");
        command.association_sources = Some((plane, sources));
        command
    }

    /// Whether the next pick is a hatch: the one to edit, or the one whose
    /// settings it takes.
    fn picks_hatch(&self) -> bool {
        matches!(self.step, HatcheditStep::PickHatch) || self.input == Some("inherit")
    }

    /// Whether the prompt asks for boundaries, by points or by objects.
    fn picks_boundaries(&self) -> bool {
        matches!(self.input, Some("associate-point" | "associate-select"))
    }

    /// The loops picked so far, by points and by objects.
    fn picked_paths(&self) -> Vec<document::entities::BoundaryPath> {
        let mut paths = self.association_paths.clone();
        for path in &self.selected_paths {
            if !paths.contains(path) {
                paths.push(path.clone());
            }
        }
        paths
    }

    /// The loops of `rings` with the objects that bound them; empty when one
    /// of them has none.
    fn association_rings(
        rings: Vec<Vec<[f64; 2]>>,
        sources: &rustc_hash::FxHashMap<Handle, crate::scene::BoundarySource>,
    ) -> Vec<document::entities::BoundaryPath> {
        let exterior = ocs_geom::geom2d::ring_nesting_depths(&rings)
            .into_iter()
            .map(|depth| depth == 0)
            .collect::<Vec<_>>();
        let paths = crate::scene::exact_hatch_paths(&rings, &exterior, sources, 1e-6);
        let whole = paths.len() == rings.len()
            && paths.iter().all(|path| !path.boundary_handles.is_empty());
        if whole { paths } else { Vec::new() }
    }
    pub fn with_appearance(
        mut self,
        entity: Option<&document::EntityType>,
        current_color: document::types::Color,
        current_transparency: document::types::Transparency,
    ) -> Self {
        if let Some(document::EntityType::Hatch(hatch)) = entity {
            let settings = crate::entities::hatch::panel_settings(hatch, self.annotative_current);
            self.panel = Some((settings.clone(), settings));
            self.style_current = hatch.style;
            self.origin_plane = crate::entities::curve::ocs_plane(hatch.normal, hatch.elevation);
            self.origin_bounds = hatch
                .paths
                .iter()
                .flat_map(|path| &path.edges)
                .map(crate::entities::hatch::edge_curve)
                .collect::<Option<Vec<_>>>()
                .and_then(|curves| {
                    // Full ellipses use the four axis endpoints as origin anchors,
                    // not their geometric extrema. Keep the general bounds contract
                    // unchanged and aggregate these command-specific anchor segments.
                    let mut anchors = Vec::new();
                    for curve in curves {
                        match curve {
                            ocs_geom::geom2d::Curve::Ellipse(arc) => {
                                if (arc.end_parameter - arc.start_parameter).abs()
                                    < std::f64::consts::TAU
                                {
                                    return None;
                                }
                                for angle in [0.0, std::f64::consts::FRAC_PI_2] {
                                    anchors.push(ocs_geom::geom2d::Curve::Line(
                                        ocs_geom::geom2d::Line {
                                            start: arc.ellipse.point_at(angle),
                                            end: arc.ellipse.point_at(angle + std::f64::consts::PI),
                                        },
                                    ));
                                }
                            }
                            ocs_geom::geom2d::Curve::Nurbs(_) => return None,
                            other => anchors.push(other),
                        }
                    }
                    ocs_geom::geom2d::analytic_curve_bounds(&anchors)
                });
        }
        self.source_appearance = entity.map(|e| {
            let c = e.common();
            (c.color, c.layer.clone(), c.transparency)
        });
        self.current_color = current_color;
        self.current_transparency = current_transparency;
        self
    }

    pub fn with_origin(mut self, origin: [f64; 2]) -> Self {
        self.current_origin = origin;
        self
    }

    fn update_operation(&self) -> HatchEditOperation {
        HatchEditOperation::Update {
            origin: self.origin,
            store_origin: self.store_origin,
            disassociate: self.disassociate,
            style: self.style,
            annotative: self.annotative,
        }
    }
}

impl HatcheditCommand {
    /// Text at a prompt that an option opened, `input` naming the prompt.
    fn input_text(&mut self, input: &str, text: &str, keyword: &str) -> Option<CmdResult> {
        use document::types::{Color, Transparency};
        let appearance = |color, layer, transparency| HatchEditOperation::Appearance {
            color,
            layer,
            transparency,
        };
        match input {
            "origin" | "origin-extents" | "origin-point" | "origin-store" => {
                return self.origin_text(input, text, keyword);
            }
            "style" => {
                self.style = match keyword {
                    "I" | "IGNORE" => Some(document::entities::HatchStyleType::Ignore),
                    "O" | "OUTER" => Some(document::entities::HatchStyleType::Outer),
                    "N" | "NORMAL" => Some(document::entities::HatchStyleType::Normal),
                    _ => return Some(CmdResult::NeedPoint),
                };
                return self.apply_result(self.update_operation());
            }
            "annotative" => {
                let value = match keyword {
                    "Y" | "YES" => true,
                    "N" | "NO" => false,
                    _ => return Some(CmdResult::NeedPoint),
                };
                self.annotative = Some(value);
                return self.apply_result(self.update_operation());
            }
            "add-type" => {
                return match keyword {
                    "S" | "SELECT" | "SELECT OBJECTS" => {
                        self.apply_result(HatchEditOperation::PickBoundary { select: true })
                    }
                    "I" | "INTERNAL" | "INTERNAL POINT" => {
                        self.apply_result(HatchEditOperation::PickBoundary { select: false })
                    }
                    _ => Some(CmdResult::NeedPoint),
                };
            }
            "associate-point" => {
                if matches!(keyword, "S" | "SELECT" | "SELECT OBJECTS") {
                    self.input = Some("associate-select");
                }
                return Some(CmdResult::NeedPoint);
            }
            "associate-select" => {
                if matches!(keyword, "I" | "INTERNAL" | "INTERNAL POINT") {
                    self.input = Some("associate-point");
                }
                return Some(CmdResult::NeedPoint);
            }
            "color" => return self.color_text(keyword),
            "truecolor" => {
                let rgb: Option<Vec<u8>> =
                    keyword.split(',').map(|s| s.trim().parse().ok()).collect();
                if let Some(rgb) = rgb.filter(|rgb| rgb.len() == 3) {
                    return self.apply_result(appearance(
                        Some(Color::from_rgb(rgb[0], rgb[1], rgb[2])),
                        None,
                        None,
                    ));
                }
            }
            "layer" => {
                if !text.trim().is_empty() {
                    return self.apply_result(appearance(
                        None,
                        Some(text.trim().to_owned()),
                        None,
                    ));
                }
            }
            "transparency" => {
                let value = match keyword {
                    "." => Some(self.current_transparency),
                    "BYLAYER" => Some(Transparency::BY_LAYER),
                    "BYBLOCK" => Some(Transparency::BY_BLOCK),
                    n => n
                        .parse::<u8>()
                        .ok()
                        .filter(|v| *v <= 90)
                        .map(|v| Transparency::from_percent(v as f64 / 100.0)),
                };
                if let Some(value) = value {
                    return self.apply_result(appearance(None, None, Some(value)));
                }
            }
            "draworder" => {
                return match keyword {
                    "F" | "FRONT" => self.apply_result(HatchEditOperation::DrawOrderFront),
                    "H" | "BEHIND" => self
                        .apply_result(HatchEditOperation::DrawOrderBoundary { above: false }),
                    "D" => {
                        self.apply_result(HatchEditOperation::DrawOrderBoundary { above: true })
                    }
                    "B" | "BACK" => self.apply_result(HatchEditOperation::DrawOrderBack),
                    "N" | "NOT" => Some(CmdResult::Cancel),
                    _ => Some(CmdResult::NeedPoint),
                }
            }
            "boundary-type" => match keyword {
                "P" | "POLYLINE" => {
                    self.boundary_region = false;
                    self.input = Some("boundary-associate");
                }
                "R" | "REGION" => {
                    self.boundary_region = true;
                    self.input = Some("boundary-associate");
                }
                _ => {}
            },
            "boundary-associate" => {
                return match keyword {
                    "Y" | "YES" => self.apply_result(HatchEditOperation::RecreateBoundary {
                        associate: true,
                        region: self.boundary_region,
                    }),
                    "N" | "NO" => self.apply_result(HatchEditOperation::RecreateBoundary {
                        associate: false,
                        region: self.boundary_region,
                    }),
                    _ => Some(CmdResult::NeedPoint),
                }
            }
            "pattern" => {
                if crate::scene::model::hatch_patterns::find(keyword).is_some() {
                    if let HatcheditStep::EditOptions { name, .. } = &mut self.step {
                        *name = keyword.to_owned();
                    }
                    if keyword == "SOLID" {
                        return self.apply_result(self.update_operation());
                    }
                    self.input = Some("scale");
                }
            }
            "scale" | "angle" => return self.pattern_number_text(input, keyword),
            _ => {}
        }
        Some(CmdResult::NeedPoint)
    }

    /// Text at the prompts of the Origin option.
    fn origin_text(&mut self, input: &str, text: &str, keyword: &str) -> Option<CmdResult> {
        match input {
            "origin" => match keyword {
                "U" | "USE" => {
                    self.origin = Some((self.current_origin[0], self.current_origin[1]));
                    return self.apply_result(self.update_operation());
                }
                "S" | "SET" => {
                    self.input = Some("origin-point");
                }
                "D" | "DEFAULT" => {
                    self.origin_bounds_unavailable = self.origin_bounds.is_none();
                    if !self.origin_bounds_unavailable {
                        self.input = Some("origin-extents");
                    }
                }
                _ => {}
            },
            "origin-extents" => {
                if let Some((min, max)) = self.origin_bounds {
                    let origin = match keyword {
                        "L" | "LEFT" => min,
                        "R" | "RIGHT" => [max[0], min[1]],
                        "I" | "TOP RIGHT" => max,
                        "E" | "TOP LEFT" => [min[0], max[1]],
                        "C" | "CENTER" => {
                            [min[0] * 0.5 + max[0] * 0.5, min[1] * 0.5 + max[1] * 0.5]
                        }
                        _ => return Some(CmdResult::NeedPoint),
                    };
                    self.origin = Some((origin[0], origin[1]));
                    self.input = Some("origin-store");
                }
            }
            "origin-point" => {
                let values: Option<Vec<f64>> =
                    text.split(',').map(|s| s.trim().parse().ok()).collect();
                if let Some(values) = values
                    .filter(|v| (2..=3).contains(&v.len()) && v.iter().all(|n| n.is_finite()))
                {
                    return Some(self.on_point(DVec3::new(
                        values[0],
                        values[1],
                        values.get(2).copied().unwrap_or(0.0),
                    )));
                }
            }
            "origin-store" => {
                self.store_origin = match keyword {
                    "Y" | "YES" => true,
                    "N" | "NO" => false,
                    _ => return Some(CmdResult::NeedPoint),
                };
                return self.apply_result(self.update_operation());
            }
            _ => {}
        }
        Some(CmdResult::NeedPoint)
    }

    /// A colour name or number, or the word that asks for a true colour.
    fn color_text(&mut self, keyword: &str) -> Option<CmdResult> {
        use document::types::Color;
        if matches!(keyword, "T" | "TRUECOLOR") {
            self.input = Some("truecolor");
            return Some(CmdResult::NeedPoint);
        }
        let color = match keyword {
            "." => Some(self.current_color),
            "BYLAYER" => Some(Color::ByLayer),
            "BYBLOCK" => Some(Color::ByBlock),
            "RED" => Some(Color::Index(1)),
            "YELLOW" => Some(Color::Index(2)),
            "GREEN" => Some(Color::Index(3)),
            "CYAN" => Some(Color::Index(4)),
            "BLUE" => Some(Color::Index(5)),
            "MAGENTA" => Some(Color::Index(6)),
            "WHITE" => Some(Color::Index(7)),
            n => n
                .parse::<i16>()
                .ok()
                .filter(|v| (0..=256).contains(v))
                .map(Color::from_index),
        };
        Some(
            color
                .and_then(|v| {
                    self.apply_result(HatchEditOperation::Appearance {
                        color: Some(v),
                        layer: None,
                        transparency: None,
                    })
                })
                .unwrap_or(CmdResult::NeedPoint),
        )
    }

    /// The pattern's scale, and then its angle.
    fn pattern_number_text(&mut self, input: &str, keyword: &str) -> Option<CmdResult> {
        let typed = if input == "angle" {
            typed_angle_degrees(keyword)
        } else {
            typed_scale(keyword)
        };
        if let Some(value) = typed {
            if input == "angle" || value > 0.0 {
                if let HatcheditStep::EditOptions { scale, angle, .. } = &mut self.step
                {
                    if input == "scale" {
                        *scale = value;
                    } else {
                        *angle = value;
                    }
                }
                if input == "scale" {
                    self.input = Some("angle");
                } else {
                    return self.apply_result(self.update_operation());
                }
            }
        }
        Some(CmdResult::NeedPoint)
    }

    /// The one-line form: an option letter with its value behind it.
    fn shorthand_text(&mut self, text: &str) -> Option<CmdResult> {
        let (_handle, name, scale, angle) = match &mut self.step {
            HatcheditStep::EditOptions {
                handle,
                name,
                scale,
                angle,
            } => (*handle, name, scale, angle),
            _ => return None,
        };

        let text = text.trim().to_uppercase();

        if text.is_empty() {
            return self.apply_result(self.update_operation());
        }

        if text == "ANNOTATIVE" {
            self.annotative = Some(!self.annotative.unwrap_or(self.annotative_current));
            return Some(CmdResult::NeedPoint);
        }
        if text == "SEPARATE" {
            return self.apply_result(HatchEditOperation::Separate);
        }

        // Parse option: P/S/A followed by value
        if let Some(rest) = text.strip_prefix('P') {
            let n = rest.trim().to_string();
            if !n.is_empty() {
                *name = n;
            }
            return Some(CmdResult::NeedPoint);
        }
        if let Some(rest) = text.strip_prefix('S') {
            if let Some(v) = typed_scale(rest) {
                if v > 0.0 {
                    *scale = v;
                }
            }
            return Some(CmdResult::NeedPoint);
        }
        if let Some(rest) = text.strip_prefix('A') {
            if let Some(v) = typed_angle_degrees(rest) {
                *angle = v;
            }
            return Some(CmdResult::NeedPoint);
        }

        if let Some(rest) = text.strip_prefix('O') {
            let values: Vec<_> = rest
                .trim()
                .split([',', ';', ' '])
                .filter(|part| !part.is_empty())
                .filter_map(crate::entities::common::parse_length)
                .collect();
            if values.len() >= 2 {
                self.origin = Some((values[0], values[1]));
            }
            return Some(CmdResult::NeedPoint);
        }
        if text == "D" || text == "DISASSOCIATE" {
            self.disassociate = true;
            return Some(CmdResult::NeedPoint);
        }
        if let Some(rest) = text.strip_prefix('Y') {
            self.style = match rest.trim() {
                "NORMAL" | "N" => Some(document::entities::HatchStyleType::Normal),
                "OUTER" | "O" => Some(document::entities::HatchStyleType::Outer),
                "IGNORE" | "I" => Some(document::entities::HatchStyleType::Ignore),
                _ => self.style,
            };
            return Some(CmdResult::NeedPoint);
        }
        if text == "N" || text == "ANNOTATIVE" {
            self.annotative = Some(!self.annotative.unwrap_or(self.annotative_current));
            return Some(CmdResult::NeedPoint);
        }
        if text == "R" || text == "RECREATE" {
            self.input = Some("boundary-type");
            return Some(CmdResult::NeedPoint);
        }
        if text == "E" || text == "SEPARATE" {
            return self.apply_result(HatchEditOperation::Separate);
        }
        if text == "F" || text == "FRONT" {
            return self.apply_result(HatchEditOperation::DrawOrderFront);
        }
        if text == "B" || text == "BACK" {
            return self.apply_result(HatchEditOperation::DrawOrderBack);
        }
        let parse_handles = |source: &str| {
            source
                .split([',', ';', ' '])
                .filter(|part| !part.is_empty())
                .filter_map(|part| {
                    u64::from_str_radix(part.trim_start_matches("0X"), 16)
                        .ok()
                        .map(Handle::new)
                })
                .collect::<Vec<_>>()
        };
        if let Some(rest) = text.strip_prefix('+') {
            return self.apply_result(HatchEditOperation::AddBoundaries(parse_handles(rest)));
        }
        if let Some(rest) = text.strip_prefix('-') {
            return self.apply_result(HatchEditOperation::RemoveBoundaries(parse_handles(rest)));
        }

        // Unrecognized — stay and re-prompt
        Some(CmdResult::NeedPoint)
    }
}

impl CadCommand for HatcheditCommand {
    fn name(&self) -> &'static str {
        "HATCHEDIT"
    }

    fn prompt(&self) -> String {
        if let Some(input) = self.input {
            if input == "style" {
                let current = match self.style_current {
                    document::entities::HatchStyleType::Normal => "Normal",
                    document::entities::HatchStyleType::Outer => "Outer",
                    document::entities::HatchStyleType::Ignore => "Ignore",
                };
                return crate::tf!("Enter hatching style [Ignore/Outer/Normal] <{current}>:").into_owned();
            }
            if let Some((color, layer, transparency)) = &self.source_appearance {
                match input {
                    "color" => {
                        return format!("New color [Truecolor/. (for use current)] <{color:?}>:")
                    }
                    "layer" => return crate::tf!("Specify layer or [. (for use current)] <{layer}>:").into_owned(),
                    "transparency" => {
                        return crate::tf!(
                            "Specify transparency (0-90) or ByLayer/ByBlock <{}>:",
                            match transparency {
                                document::types::Transparency::ByLayer => "ByLayer".into(),
                                document::types::Transparency::ByBlock => "ByBlock".into(),
                                value => format!("{:.0}", value.as_percent() * 100.0),
                            }
                        ).into_owned()
                    }
                    _ => {}
                }
            }
            if let HatcheditStep::EditOptions {
                name, scale, angle, ..
            } = &self.step
            {
                match input {
                    "pattern" => return crate::tf!("Enter a pattern name or [Solid] <{name}>:").into_owned(),
                    "scale" => {
                        return crate::tf!(
                            "Specify a scale for the pattern <{}>:",
                            crate::entities::prompt_values::decimal(f64::from(*scale))
                        ).into_owned()
                    }
                    "angle" => {
                        return crate::tf!(
                            "Specify an angle for the pattern <{}>:",
                            crate::entities::prompt_values::angle(f64::from(*angle).to_radians())
                        ).into_owned()
                    }
                    _ => {}
                }
            }
            return match input {
                "annotative"=>if self.annotative_current {"Make hatch annotative [Yes/No] <Y>:"} else {"Make hatch annotative [Yes/No] <N>:"},
                "origin" if self.origin_bounds_unavailable=>"Boundary extents unavailable for this geometry. [Use current origin/Set new origin/Default to boundary extents] <Use current origin>:",
                "origin"=>"[Use current origin/Set new origin/Default to boundary extents] <Use current origin>:",
                "origin-extents"=>"[bottom Left/bottom Right/top rIght/top lEft/Center] <bottom Left>:",
                "origin-point"=>"Select point:",
                "origin-store"=>"Store as default origin? [Yes/No] <N>:",
                "pattern"=>"Enter a pattern name or [Solid]:",
                "scale"=>"Specify a scale for the pattern:",
                "angle"=>"Specify an angle for the pattern:",
                "color"=>"New color [Truecolor] <ByLayer>:",
                "truecolor"=>"Specify RGB color (red,green,blue):",
                "layer"=>"Specify layer or [. (for use current)]:",
                "transparency"=>"Specify transparency value (0-90) or ByLayer/ByBlock:",
                "draworder"=>"Enter draw order [do Not change/send to Back/bring to Front/send beHind boundary/bring in front of bounDary] <do Not change>:",
                "boundary-type"=>"Enter type of boundary object [Region/Polyline] <Polyline>:",
                "boundary-associate"=>"Reassociate hatch with new boundary? [Yes/No] <No>:",
                "associate-select"=>"Select boundary objects:",
                "associate-point"=>"Specify internal point or [Select objects]:",
                "add-type"=>"Enter type of boundary [Select objects/Internal point] <Internal point>:",
                "inherit"=>return t!("Select hatch object:").into_owned(),
                "remove-point"=>"Pick a boundary to remove <Enter to finish>:",
                _=>"Specify value:",
            }.into();
        }
        match &self.step {
            HatcheditStep::PickHatch => t!("HATCHEDIT  Select hatch:").into_owned(),
            HatcheditStep::EditOptions {
                name, scale, angle, ..
            } => {
                let scale = crate::entities::prompt_values::decimal(f64::from(*scale));
                let angle = crate::entities::prompt_values::angle(f64::from(*angle).to_radians());
                t!(
                    "HATCHEDIT  Pattern:%{name}  Scale:%{scale}  Angle:%{angle}  [Style/Origin/Properties/COlor/LAyer/Transparency/DRaw order/ASsociate/DIsassociate/ANnotative/recreate Boundary/separate Hatches] <Properties>:",
                    name = name,
                    scale = scale,
                    angle = angle
                )
                .into_owned()
            }
        }
    }

    fn needs_entity_pick(&self) -> bool {
        self.picks_hatch()
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        if self.input == Some("inherit") {
            self.input = None;
            return CmdResult::Request(HostRequest::HatchInherit(handle));
        }
        // Actual hatch model retrieval happens in commands.rs dispatch.
        // Store handle; name/scale/angle filled in by dispatch.
        self.step = HatcheditStep::EditOptions {
            handle,
            name: String::new(),
            scale: 1.0,
            angle: 0.0,
        };
        CmdResult::NeedPoint
    }

    fn wants_text_input(&self) -> bool {
        matches!(self.step, HatcheditStep::EditOptions { .. }) && !self.is_selection_gathering()
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        if self.input == Some("associate-point") {
            return vec![crate::command::CmdOption::new("Select objects", "S")];
        }
        if self.input == Some("associate-select") {
            return vec![crate::command::CmdOption::new("Internal point", "I")];
        }
        if self.input == Some("add-type") {
            return vec![
                crate::command::CmdOption::new("Select objects", "S"),
                crate::command::CmdOption::new("Internal point", "I"),
            ];
        }
        if let Some(input) = self.input {
            use crate::command::CmdOption;
            return match input {
                "origin" => vec![
                    CmdOption::new("Use current origin", "U"),
                    CmdOption::new("Set new origin", "S"),
                    CmdOption::new("Default to boundary extents", "D"),
                ],
                "origin-extents" => vec![
                    CmdOption::new("Bottom left", "L"),
                    CmdOption::new("Bottom right", "R"),
                    CmdOption::new("Top right", "I"),
                    CmdOption::new("Top left", "E"),
                    CmdOption::new("Center", "C"),
                ],
                "origin-store" => vec![CmdOption::new("Yes", "Y"), CmdOption::new("No", "N")],
                "style" => vec![
                    CmdOption::new("Ignore", "I"),
                    CmdOption::new("Outer", "O"),
                    CmdOption::new("Normal", "N"),
                ],
                "draworder" => vec![
                    CmdOption::new("Do not change", "N"),
                    CmdOption::new("Send to back", "B"),
                    CmdOption::new("Bring to front", "F"),
                    CmdOption::new("Behind boundary", "H"),
                    CmdOption::new("In front of boundary", "D"),
                ],
                "annotative" | "boundary-associate" => {
                    vec![CmdOption::new("Yes", "Y"), CmdOption::new("No", "N")]
                }
                "boundary-type" => vec![
                    CmdOption::new("Region", "R"),
                    CmdOption::new("Polyline", "P"),
                ],
                "color" => vec![CmdOption::new("Truecolor", "T")],
                "pattern" => vec![CmdOption::new("Solid", "SOLID")],
                _ => Vec::new(),
            };
        }
        if !matches!(self.step, HatcheditStep::EditOptions { .. }) {
            return Vec::new();
        }
        vec![
            crate::command::CmdOption::new("Style", "S"),
            crate::command::CmdOption::new("Origin", "O"),
            crate::command::CmdOption::new("Properties", "P"),
            crate::command::CmdOption::new("Color", "CO"),
            crate::command::CmdOption::new("Layer", "LA"),
            crate::command::CmdOption::new("Transparency", "T"),
            crate::command::CmdOption::new("Draw order", "DR"),
            crate::command::CmdOption::new("Associate", "AS"),
            crate::command::CmdOption::new("Disassociate", "DI"),
            crate::command::CmdOption::new("Annotative", "AN"),
            crate::command::CmdOption::new("Recreate boundary", "B"),
            crate::command::CmdOption::new("ADd boundaries", "AD"),
            crate::command::CmdOption::new("REmove boundaries", "RE"),
            crate::command::CmdOption::new("Separate hatches", "H"),
            crate::command::CmdOption::enter("Properties"),
        ]
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        // The options belong to a hatch: none is taken before one is picked.
        if matches!(self.step, HatcheditStep::PickHatch) {
            return None;
        }
        let keyword = text.trim().to_ascii_uppercase();
        if let Some(input) = self.input {
            return self.input_text(input, text, &keyword);
        }
        let next = match keyword.as_str() {
            "O" | "ORIGIN" => Some("origin"),
            "S" | "STYLE" => Some("style"),
            "P" | "PROPERTIES" => Some("pattern"),
            "CO" | "COLOR" => Some("color"),
            "LA" | "LAYER" => Some("layer"),
            "AN" | "ANNOTATIVE" => Some("annotative"),
            "T" | "TRANSPARENCY" => Some("transparency"),
            "DR" | "DRAW" | "DRAW ORDER" => Some("draworder"),
            "B" | "BOUNDARY" | "R" | "RECREATE" => Some("boundary-type"),
            _ => None,
        };
        if let Some(input) = next {
            self.input = Some(input);
            return Some(CmdResult::NeedPoint);
        }
        if matches!(keyword.as_str(), "AD" | "ADD")
            && matches!(self.step, HatcheditStep::EditOptions { .. })
        {
            self.input = Some("add-type");
            return Some(CmdResult::NeedPoint);
        }
        if matches!(keyword.as_str(), "RE" | "REMOVE")
            && matches!(self.step, HatcheditStep::EditOptions { .. })
        {
            self.input = Some("remove-point");
            return Some(CmdResult::NeedPoint);
        }
        if matches!(keyword.as_str(), "H" | "HATCHES" | "SEPARATE") {
            return self.apply_result(HatchEditOperation::Separate);
        }
        if matches!(keyword.as_str(), "AS" | "ASSOCIATE") {
            return self.apply_result(HatchEditOperation::BeginAssociate);
        }
        if matches!(keyword.as_str(), "DI" | "DISASSOCIATE") {
            self.disassociate = true;
            return self.apply_result(self.update_operation());
        }
        self.shorthand_text(text)
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.input == Some("origin-point") {
            if let Some(point) = self.origin_plane.project(pt.to_array()) {
                if point.iter().all(|value| value.is_finite()) {
                    self.origin = Some((point[0], point[1]));
                    self.input = Some("origin-store");
                }
            }
            return CmdResult::NeedPoint;
        }
        if self.input == Some("remove-point") {
            self.remove_points.push(pt.to_array());
            return CmdResult::NeedPoint;
        }
        if self.input == Some("associate-point") {
            if let Some((plane, sources)) = &self.association_sources {
                let point = plane.to_local(pt);
                let paths = crate::scene::model::presspull_model::selected_rings(
                    sources,
                    [point.x, point.y],
                )
                .map(|rings| Self::association_rings(rings, sources))
                .unwrap_or_default();
                if paths.is_empty() {
                    return CmdResult::Request(HostRequest::HatchBoundaryMissed(String::new()));
                }
                for path in paths {
                    if !self.association_paths.contains(&path) {
                        self.association_paths.push(path);
                    }
                }
            }
        }
        CmdResult::NeedPoint
    }
    fn on_enter(&mut self) -> CmdResult {
        match self.input {
            None if matches!(self.step, HatcheditStep::EditOptions { .. }) => {
                self.input = Some("pattern");
                CmdResult::NeedPoint
            }
            Some("origin") => {
                self.origin = Some((self.current_origin[0], self.current_origin[1]));
                self.apply_result(self.update_operation())
                    .unwrap_or(CmdResult::Cancel)
            }
            Some("origin-extents") => {
                if let Some((min, _)) = self.origin_bounds {
                    self.origin = Some((min[0], min[1]));
                    self.input = Some("origin-store");
                }
                CmdResult::NeedPoint
            }
            Some("origin-point") => CmdResult::NeedPoint,
            Some("inherit") => {
                self.input = None;
                CmdResult::NeedPoint
            }
            Some("origin-store") => self
                .apply_result(self.update_operation())
                .unwrap_or(CmdResult::Cancel),
            Some("style") => {
                self.style = Some(self.style_current);
                self.apply_result(self.update_operation())
                    .unwrap_or(CmdResult::Cancel)
            }
            Some("annotative") => {
                self.annotative = Some(self.annotative_current);
                self.apply_result(self.update_operation())
                    .unwrap_or(CmdResult::Cancel)
            }
            Some("pattern") => {
                if matches!(&self.step,HatcheditStep::EditOptions{name,..} if name.eq_ignore_ascii_case("SOLID"))
                {
                    self.apply_result(self.update_operation())
                        .unwrap_or(CmdResult::Cancel)
                } else {
                    self.input = Some("scale");
                    CmdResult::NeedPoint
                }
            }
            Some("scale") => {
                self.input = Some("angle");
                CmdResult::NeedPoint
            }
            Some("angle") => self
                .apply_result(self.update_operation())
                .unwrap_or(CmdResult::Cancel),
            Some("boundary-type") => {
                self.boundary_region = false;
                self.input = Some("boundary-associate");
                CmdResult::NeedPoint
            }
            Some("boundary-associate") => self
                .apply_result(HatchEditOperation::RecreateBoundary {
                    associate: false,
                    region: self.boundary_region,
                })
                .unwrap_or(CmdResult::Cancel),
            Some("add-type") => self
                .apply_result(HatchEditOperation::PickBoundary { select: false })
                .unwrap_or(CmdResult::Cancel),
            // Added and removed loops go onto the hatch with the panel's edit,
            // before Enter gets here (`HatchPanel::hatch_edit_changes`).
            Some("associate-point" | "associate-select") if !self.adding => {
                let paths = self.picked_paths();
                if paths.is_empty() {
                    CmdResult::Cancel
                } else {
                    self.apply_result(HatchEditOperation::AssociatePaths(paths))
                        .unwrap_or(CmdResult::Cancel)
                }
            }
            _ => CmdResult::Cancel,
        }
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn hatch_panel(&self) -> Option<&dyn crate::command::HatchPanel> {
        Some(self)
    }

    fn hatch_panel_mut(&mut self) -> Option<&mut dyn crate::command::HatchPanel> {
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

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::SelectionOptions for HatcheditCommand {
    fn selection_forces_add(&self) -> bool {
        self.is_selection_gathering()
    }
}

impl crate::command::PointStepDetails for HatcheditCommand {
    fn wants_raw_point(&self) -> bool {
        matches!(self.input, Some("associate-point" | "remove-point"))
    }
}

impl crate::command::SelectionGathering for HatcheditCommand {
    fn is_selection_gathering(&self) -> bool {
        self.input == Some("associate-select")
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        if let Some((_, sources)) = &self.association_sources {
            let sources = sources
                .iter()
                .filter(|(handle, _)| handles.contains(handle))
                .map(|(handle, source)| (*handle, source.clone()))
                .collect();
            let rings = crate::scene::boundary_faces(&sources, 1e-6);
            self.selected_paths = Self::association_rings(rings, &sources);
            if self.selected_paths.is_empty() && !handles.is_empty() {
                return CmdResult::Request(HostRequest::HatchBoundaryMissed(String::new()));
            }
        }
        CmdResult::NeedPoint
    }
}

impl crate::command::PreviewExtras for HatcheditCommand {
    /// The hatch as the edit leaves it draws in place of the hatch, so the
    /// original hides.
    fn preview_hidden_handles(&self) -> &[Handle] {
        use crate::command::HatchPanel;
        match &self.step {
            HatcheditStep::EditOptions { handle, .. } if self.hatch_edit_changes() => {
                std::slice::from_ref(handle)
            }
            _ => &[],
        }
    }
}

impl crate::command::EntityPickOptions for HatcheditCommand {
    fn entity_pick_accepts_last(&self) -> bool {
        self.picks_hatch()
    }
    /// A hatch has no boundary wire, so picking one must hit-test fills.
    fn entity_pick_includes_fills(&self) -> bool {
        self.picks_hatch()
    }
}

impl crate::command::HatchPanel for HatcheditCommand {
    /// The Hatch panel shows on the picked hatch while its boundaries are
    /// picked (#6410), and else while no option is being answered at the
    /// prompt.
    fn hatch_settings(&self) -> Option<crate::modules::draw::draw::hatch::HatchSettings> {
        let shown = match self.input {
            None | Some("remove-point" | "inherit") => true,
            Some(_) => self.picks_hatch_boundaries(),
        };
        if !shown || !matches!(self.step, HatcheditStep::EditOptions { .. }) {
            return None;
        }
        let mut settings = self.panel.as_ref()?.1.clone();
        if self.picks_hatch_boundaries() {
            settings.method = u8::from(self.input == Some("associate-select"));
        }
        Some(settings)
    }
    fn set_hatch_settings(&mut self, settings: crate::modules::draw::draw::hatch::HatchSettings) {
        if let Some((before, now)) = self.panel.as_mut() {
            // How boundaries are picked is no change of the hatch.
            let method = before.method;
            *now = crate::modules::draw::draw::hatch::HatchSettings { method, ..settings };
        }
    }
    fn picks_hatch_boundaries(&self) -> bool {
        self.adding && self.picks_boundaries()
    }
    fn pick_hatch_boundaries(
        &mut self,
        plane: crate::command::WorkingPlane,
        sources: rustc_hash::FxHashMap<Handle, crate::scene::BoundarySource>,
        select: bool,
    ) {
        // Objects selected before the prompt changed are not selected any
        // more: what they gave stays.
        self.association_paths = self.picked_paths();
        self.selected_paths.clear();
        self.association_sources = Some((plane, sources));
        self.adding = true;
        self.input = Some(if select { "associate-select" } else { "associate-point" });
    }
    fn begin_hatch_removal(&mut self) -> bool {
        self.association_paths = self.picked_paths();
        self.selected_paths.clear();
        self.input = Some("remove-point");
        true
    }
    fn begin_hatch_inherit(&mut self) -> bool {
        self.association_paths = self.picked_paths();
        self.selected_paths.clear();
        self.input = Some("inherit");
        true
    }
    fn set_hatch_inherited(&mut self, source: document::entities::Hatch) {
        self.inherited = Some(Box::new(source));
    }
    fn hatch_inherited(&self) -> Option<&document::entities::Hatch> {
        self.inherited.as_deref()
    }
    fn hatch_added_paths(&self) -> Vec<document::entities::BoundaryPath> {
        if self.adding { self.picked_paths() } else { Vec::new() }
    }
    fn hatch_removed_at(&self) -> &[[f64; 3]] {
        &self.remove_points
    }
    fn keep_hatch_removals(&mut self, count: usize) {
        self.remove_points.truncate(count);
    }
    fn hatch_panel_edit(
        &self,
    ) -> Option<(
        Handle,
        crate::modules::draw::draw::hatch::HatchSettings,
        crate::modules::draw::draw::hatch::HatchSettings,
    )> {
        let HatcheditStep::EditOptions { handle, .. } = &self.step else {
            return None;
        };
        let (before, after) = self.panel.as_ref()?;
        Some((*handle, before.clone(), after.clone()))
    }
}

/// A typed hatch scale: a plain factor (`2`, `=4/3`); a length is refused.
fn typed_scale(text: &str) -> Option<f32> {
    use crate::entities::entry::{parse_entry, EntryKind};
    parse_entry(text, EntryKind::Scalar).ok().map(|v| v as f32)
}

/// A typed hatch angle, in the degrees the hatch keeps: the drawing's angle
/// unit unless the text names one (`50g`, `0.5rad`).
fn typed_angle_degrees(text: &str) -> Option<f32> {
    crate::entities::common::parse_typed_angle(text).map(|r| r.to_degrees() as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::hatch::{BoundaryEdge, BoundaryPath, EllipticArcEdge, LineEdge};
    use document::entities::{Hatch, HatchStyleType};
    use document::types::{Color, Transparency, Vector2};
    use document::EntityType;

    fn hatch_command() -> HatcheditCommand {
        let mut hatch = Hatch::new();
        hatch.common.handle = Handle::new(7);
        hatch.common.layer = "Boundary".into();
        hatch.common.color = Color::Index(3);
        hatch.common.transparency = Transparency::T_20;
        hatch.style = HatchStyleType::Outer;
        let mut path = BoundaryPath::new();
        for (start, end) in [
            ([1.0, 2.0], [5.0, 2.0]),
            ([5.0, 2.0], [5.0, 6.0]),
            ([5.0, 6.0], [1.0, 6.0]),
            ([1.0, 6.0], [1.0, 2.0]),
        ] {
            path.edges.push(BoundaryEdge::Line(LineEdge {
                start: Vector2::new(start[0], start[1]),
                end: Vector2::new(end[0], end[1]),
            }));
        }
        hatch.paths.push(path);
        let entity = EntityType::Hatch(Box::new(hatch));
        HatcheditCommand::with_handle(Handle::new(7), "ANSI31".into(), 1.0, 0.0, false)
            .with_appearance(Some(&entity), Color::Index(6), Transparency::T_40)
            .with_origin([9.0, 8.0])
    }

    #[test]
    fn properties_stages_validate_and_apply_pattern_values() {
        let mut command = hatch_command();
        assert!(matches!(command.on_enter(), CmdResult::NeedPoint));
        assert!(command.prompt().contains("ANSI31"));
        assert!(matches!(
            command.on_text_input("missing"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            command.on_text_input("ANSI31"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            command.on_text_input("0"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            command.on_text_input("2.5"),
            Some(CmdResult::NeedPoint)
        ));
        let Some(CmdResult::Edit(DocumentEdit::HatcheditApply {
            name,
            scale,
            angle,
            operation: HatchEditOperation::Update { .. },
            ..
        })) = command.on_text_input("30")
        else {
            panic!("expected a validated hatch update");
        };
        assert_eq!(name, "ANSI31");
        assert_eq!(scale, 2.5);
        assert_eq!(angle, 30.0);
    }

    #[test]
    fn appearance_stages_keep_exact_color_layer_and_transparency_choices() {
        let mut color = hatch_command();
        assert!(matches!(
            color.on_text_input("CO"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            color.on_text_input("red"),
            Some(CmdResult::Edit(DocumentEdit::HatcheditApply {
                operation: HatchEditOperation::Appearance {
                    color: Some(Color::Index(1)),
                    ..
                },
                ..
            }))
        ));

        let mut layer = hatch_command();
        assert!(matches!(
            layer.on_text_input("LA"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            layer.on_text_input("CaseSensitiveLayer"),
            Some(CmdResult::Edit(DocumentEdit::HatcheditApply {
                operation: HatchEditOperation::Appearance {
                    layer: Some(value),
                    ..
                },
                ..
            })) if value == "CaseSensitiveLayer"
        ));

        let mut transparency = hatch_command();
        assert!(matches!(
            transparency.on_text_input("T"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            transparency.on_text_input("91"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            transparency.on_text_input("25"),
            Some(CmdResult::Edit(DocumentEdit::HatcheditApply {
                operation: HatchEditOperation::Appearance {
                    transparency: Some(Transparency::Explicit(64)),
                    ..
                },
                ..
            }))
        ));
    }

    #[test]
    fn origin_choices_use_drawing_default_or_analytic_boundary_extents() {
        let mut drawing_default = hatch_command();
        assert!(matches!(
            drawing_default.on_text_input("O"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            drawing_default.on_text_input("U"),
            Some(CmdResult::Edit(DocumentEdit::HatcheditApply {
                operation: HatchEditOperation::Update {
                    origin: Some((9.0, 8.0)),
                    store_origin: false,
                    ..
                },
                ..
            }))
        ));

        let mut extents = hatch_command();
        assert!(matches!(
            extents.on_text_input("O"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            extents.on_text_input("D"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(extents.on_enter(), CmdResult::NeedPoint));
        assert!(matches!(
            extents.on_text_input("Y"),
            Some(CmdResult::Edit(DocumentEdit::HatcheditApply {
                operation: HatchEditOperation::Update {
                    origin: Some((1.0, 2.0)),
                    store_origin: true,
                    ..
                },
                ..
            }))
        ));
    }

    #[test]
    fn style_enter_keeps_the_selected_hatch_default() {
        let mut command = hatch_command();
        assert!(matches!(
            command.on_text_input("S"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            command.on_enter(),
            CmdResult::Edit(DocumentEdit::HatcheditApply {
                operation: HatchEditOperation::Update {
                    style: Some(HatchStyleType::Outer),
                    ..
                },
                ..
            })
        ));
    }

    #[test]
    fn full_ellipse_origin_uses_axis_anchor_bounds() {
        let mut hatch = Hatch::new();
        let mut path = BoundaryPath::new();
        path.edges.push(BoundaryEdge::EllipticArc(EllipticArcEdge {
            center: Vector2::new(10.0, 20.0),
            major_axis_endpoint: Vector2::new(3.0, 4.0),
            minor_axis_ratio: 0.4,
            start_angle: 0.0,
            end_angle: std::f64::consts::TAU,
            counter_clockwise: true,
        }));
        hatch.paths.push(path);
        let entity = EntityType::Hatch(Box::new(hatch));
        let mut command =
            HatcheditCommand::with_handle(Handle::new(7), "ANSI31".into(), 1.0, 0.0, false)
                .with_appearance(Some(&entity), Color::ByLayer, Transparency::ByLayer);

        assert!(matches!(
            command.on_text_input("O"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            command.on_text_input("D"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(command.on_enter(), CmdResult::NeedPoint));
        assert!(matches!(
            command.on_enter(),
            CmdResult::Edit(DocumentEdit::HatcheditApply {
                operation: HatchEditOperation::Update {
                    origin: Some((7.0, 16.0)),
                    ..
                },
                ..
            })
        ));
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["HATCHEDIT"]
}); // HatcheditCommand

#[cfg(test)]
mod typed_unit_tests {
    use super::*;
    use crate::modules::draw::draw::typed_units_tests::in_units;

    /// HATCHEDIT reads its scale as a factor and its angle in degrees.
    #[test]
    fn hatchedit_reads_its_scale_and_angle() {
        in_units(4, || {
            assert_eq!(typed_scale("=3/2"), Some(1.5));
            assert_eq!(typed_scale("2m"), None);
            assert_eq!(typed_angle_degrees("100g"), Some(90.0));
            assert_eq!(typed_angle_degrees("2m"), None);
        });
    }
}

#[cfg(test)]
#[path = "hatchedit_prompt_units_tests.rs"]
mod hatchedit_prompt_units_tests;

/// Remove the loops of `hatch` nearest `points` (WCS), keeping at least one;
/// the number removed. HATCHEDIT's Remove boundaries (#5071) and its preview.
pub fn remove_hatch_paths_near(hatch: &mut document::entities::Hatch, points: &[[f64; 3]]) -> usize {
    let plane = crate::entities::curve::ocs_plane(hatch.normal, hatch.elevation);
    let local = |p: &[f64; 3]| {
        let d = DVec3::from_array(*p) - DVec3::from_array(plane.origin);
        [
            d.dot(DVec3::from_array(plane.x_axis)),
            d.dot(DVec3::from_array(plane.y_axis)),
        ]
    };
    let mut removed = 0;
    for point in points {
        if hatch.paths.len() < 2 {
            break;
        }
        let at = local(point);
        let nearest = hatch
            .paths
            .iter()
            .enumerate()
            .map(|(index, path)| {
                let distance = path
                    .edges
                    .iter()
                    .filter_map(crate::entities::hatch::edge_curve)
                    .map(|curve| ocs_geom::geom2d::distance_to(&curve, at))
                    .fold(f64::INFINITY, f64::min);
                (index, distance)
            })
            .filter(|(_, distance)| distance.is_finite())
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((index, _)) = nearest {
            hatch.paths.remove(index);
            removed += 1;
        }
    }
    hatch.is_associative = hatch
        .paths
        .iter()
        .any(|path| !path.boundary_handles.is_empty());
    removed
}
