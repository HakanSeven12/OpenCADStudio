use document::entities::{Text, TextHorizontalAlignment as HA, TextVerticalAlignment as VA};
use document::tables::TextStyle;
use document::types::Vector3;
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult, WorkingPlane};
use crate::scene::creation_style::TextCreationDefaults;
use crate::scene::model::wire_model::WireModel;
use crate::t;
use crate::command::result::HostRequest;

/// What the next TEXT starts from: the rotation last typed and, for each
/// drawing, the last line it wrote — which Enter at the start point continues
/// below.
pub struct Session {
    rotation: f64,
    /// One line per drawing, kept with the drawing that wrote it, so a
    /// remembered position cannot be read as another drawing's and each
    /// drawing keeps its own.
    last: Vec<(u64, Text)>,
}

ocs_base::per_thread! {

    static SESSION: std::sync::Mutex<Session> = std::sync::Mutex::new(Session {
    rotation: 0.0,
    last: Vec::new(),
});

}

pub fn session() -> std::sync::MutexGuard<'static, Session> {
    SESSION.with(|value| *value).lock().unwrap_or_else(|e| e.into_inner())
}

impl Session {
    /// The line this drawing wrote last, if it has written one.
    pub fn last_in(&self, document: u64) -> Option<&Text> {
        self.last
            .iter()
            .find(|(written_in, _)| *written_in == document)
            .map(|(_, line)| line)
    }

    /// The line this drawing continues below, replacing its old one.
    pub fn set_place(&mut self, document: u64, line: &Text) {
        self.forget_place_of(document);
        self.last.push((document, line.clone()));
    }

    /// Drop the line remembered for this drawing.
    fn forget_place_of(&mut self, document: u64) {
        self.last.retain(|(written_in, _)| *written_in != document);
    }
}

/// A whole document replaced this drawing's content, so the line it would
/// continue below belongs to the document before it.
pub fn forget_place_of(document: u64) {
    session().forget_place_of(document);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Start,
    Justification,
    Style,
    /// Style's `?`: which styles to list.
    StyleList,
    Height,
    Rotation,
    SecondPoint,
}

pub struct TextCommand {
    step: Step,
    plane: WorkingPlane,
    first_point: Option<DVec3>,
    second_point: Option<DVec3>,
    horizontal: HA,
    vertical: VA,
    style_name: String,
    styles: Vec<TextStyle>,
    height: f64,
    rotation: f64,
    width_factor: f64,
    oblique_angle: f64,
    fixed_height: bool,
    annotative: bool,
    annotation_multiplier: f64,
    last_display_height: Option<f64>,
    last_entity: Option<Text>,
    /// A justification was chosen: the point prompt names its point.
    justified: bool,
    /// Which drawing this command runs in: the line Enter continues below is
    /// that drawing's, not the last one written anywhere.
    document: u64,
}

impl TextCommand {
    pub fn with_defaults(
        defaults: TextCreationDefaults,
        styles: Vec<TextStyle>,
        annotation_multiplier: f64,
        document: u64,
    ) -> Self {
        let current_height = defaults.height;
        let mut command = Self {
            step: Step::Start,
            plane: WorkingPlane::default(),
            first_point: None,
            second_point: None,
            horizontal: HA::Left,
            vertical: VA::Baseline,
            style_name: defaults.style_name,
            styles,
            height: defaults.height,
            rotation: session().rotation,
            width_factor: defaults.width_factor,
            oblique_angle: defaults.oblique_angle,
            fixed_height: false,
            annotative: false,
            annotation_multiplier: annotation_multiplier.max(1.0e-9),
            last_display_height: None,
            last_entity: None,
            justified: false,
            document,
        };
        let style = command.style_name.clone();
        command.select_style(&style);
        if !command.fixed_height {
            command.height = current_height;
        }
        command
    }

    fn select_style(&mut self, name: &str) -> bool {
        let Some(style) = self
            .styles
            .iter()
            .find(|style| style.name.eq_ignore_ascii_case(name))
            .cloned()
        else {
            return false;
        };
        self.style_name = style.name;
        self.fixed_height = style.height > 1.0e-9;
        if self.fixed_height {
            self.height = style.height;
        } else if style.last_height > 1.0e-9 {
            self.height = style.last_height;
        }
        self.width_factor = style.width_factor.max(0.01);
        self.oblique_angle = style
            .oblique_angle
            .clamp(-85.0_f64.to_radians(), 85.0_f64.to_radians());
        self.annotative = style.annotative;
        true
    }

    /// TEXT's `?` at the style name: every style with its font and settings.
    fn style_listing(&self, pattern: &str) -> String {
        let mut out = vec![crate::tr!("text-cmd", "styles-title")];
        let listed: Vec<&TextStyle> = self
            .styles
            .iter()
            .filter(|style| {
                pattern
                    .split(',')
                    .any(|part| crate::io::xref_model::wildcard_match(&style.name, part.trim()))
            })
            .collect();
        let width = listed
            .iter()
            .map(|s| s.name.chars().count() + 2)
            .max()
            .unwrap_or(0);
        for style in listed {
            let name = format!("\"{}\"", style.name);
            let font = if style.true_type_font.trim().is_empty() {
                let file = style.font_file.trim();
                let stem = file
                    .strip_suffix(".shx")
                    .or_else(|| file.strip_suffix(".SHX"))
                    .unwrap_or(file);
                format!("Font files: {stem}")
            } else {
                format!("Font typeface: {}", style.true_type_font.trim())
            };
            out.push(format!("Style name: {name:<width$}  {font}"));
            out.push(format!(
                "   Height: {}  Width factor: {}  Obliquing angle: {}",
                crate::entities::prompt_values::length(style.height),
                crate::entities::prompt_values::decimal(style.width_factor),
                crate::entities::prompt_values::angle(style.oblique_angle)
            ));
            out.push("   Generation: Normal".to_string());
        }
        out.push(format!("Current text style: \"{}\"", self.style_name));
        out.join("\n")
    }

    fn set_justification(&mut self, value: &str) -> bool {
        let normalized = value.trim().to_ascii_uppercase().replace([' ', '-'], "");
        let alignment = match normalized.as_str() {
            "L" | "LEFT" => (HA::Left, VA::Baseline),
            "C" | "CENTER" => (HA::Center, VA::Baseline),
            "R" | "RIGHT" => (HA::Right, VA::Baseline),
            "A" | "ALIGNED" | "ALIGN" => (HA::Aligned, VA::Baseline),
            "M" | "MIDDLE" => (HA::Middle, VA::Baseline),
            "F" | "FIT" => (HA::Fit, VA::Baseline),
            "TL" | "TOPLEFT" => (HA::Left, VA::Top),
            "TC" | "TOPCENTER" => (HA::Center, VA::Top),
            "TR" | "TOPRIGHT" => (HA::Right, VA::Top),
            "ML" | "MIDDLELEFT" => (HA::Left, VA::Middle),
            "MC" | "MIDDLECENTER" => (HA::Center, VA::Middle),
            "MR" | "MIDDLERIGHT" => (HA::Right, VA::Middle),
            "BL" | "BOTTOMLEFT" => (HA::Left, VA::Bottom),
            "BC" | "BOTTOMCENTER" => (HA::Center, VA::Bottom),
            "BR" | "BOTTOMRIGHT" => (HA::Right, VA::Bottom),
            _ => return false,
        };
        self.horizontal = alignment.0;
        self.vertical = alignment.1;
        true
    }

    fn justify_label(&self) -> &'static str {
        match (self.horizontal, self.vertical) {
            (HA::Aligned, _) => "Align",
            (HA::Fit, _) => "Fit",
            (HA::Middle, _) => "Middle",
            (HA::Left, VA::Baseline) => "Left",
            (HA::Center, VA::Baseline) => "Center",
            (HA::Right, VA::Baseline) => "Right",
            (HA::Left, VA::Top) => "TL",
            (HA::Center, VA::Top) => "TC",
            (HA::Right, VA::Top) => "TR",
            (HA::Left, VA::Middle) => "ML",
            (HA::Center, VA::Middle) => "MC",
            (HA::Right, VA::Middle) => "MR",
            (HA::Left, VA::Bottom) => "BL",
            (HA::Center, VA::Bottom) => "BC",
            (HA::Right, VA::Bottom) => "BR",
        }
    }

    /// The point a chosen justification asks for.
    fn point_prompt(&self) -> String {
        match (self.horizontal, self.vertical) {
            (HA::Aligned | HA::Fit, _) => crate::tr!("text-cmd", "first-endpoint"),
            (HA::Middle, _) | (HA::Center, VA::Middle) => crate::tr!("text-cmd", "middle-point"),
            (HA::Left, VA::Baseline) => crate::tr!("text-cmd", "start-point"),
            (HA::Center, VA::Baseline) => crate::tr!("text-cmd", "center-point"),
            (HA::Right, VA::Baseline) => crate::tr!("text-cmd", "right-endpoint"),
            (HA::Left, VA::Top) => crate::tr!("text-cmd", "top-left"),
            (HA::Center, VA::Top) => crate::tr!("text-cmd", "top-center"),
            (HA::Right, VA::Top) => crate::tr!("text-cmd", "top-right"),
            (HA::Left, VA::Middle) => crate::tr!("text-cmd", "middle-left"),
            (HA::Right, VA::Middle) => crate::tr!("text-cmd", "middle-right"),
            (HA::Left, VA::Bottom) => crate::tr!("text-cmd", "bottom-left"),
            (HA::Center, VA::Bottom) => crate::tr!("text-cmd", "bottom-center"),
            (HA::Right, VA::Bottom) => crate::tr!("text-cmd", "bottom-right"),
        }
    }

    fn is_two_point(&self) -> bool {
        matches!(self.horizontal, HA::Aligned | HA::Fit)
    }

    fn after_first_point(&mut self) -> CmdResult {
        if self.is_two_point() {
            self.step = Step::SecondPoint;
        } else if self.fixed_height {
            self.step = Step::Rotation;
        } else {
            self.step = Step::Height;
        }
        CmdResult::NeedPoint
    }

    fn after_second_point(&mut self) -> CmdResult {
        if matches!(self.horizontal, HA::Fit) && !self.fixed_height {
            self.step = Step::Height;
            CmdResult::NeedPoint
        } else {
            self.open_editor()
        }
    }

    fn make_entity(&self) -> Option<Text> {
        let first = self.plane.to_local(self.first_point?);
        let mut text = Text::with_value("", Vector3::new(first.x, first.y, first.z))
            .with_height(self.height.max(1.0e-9));
        text.style = self.style_name.clone();
        text.width_factor = self.width_factor.max(0.01);
        text.oblique_angle = self.oblique_angle;
        text.rotation = self.rotation;
        text.horizontal_alignment = self.horizontal;
        text.vertical_alignment = self.vertical;
        text.alignment_point = if self.is_two_point() {
            let second = self.plane.to_local(self.second_point?);
            // It runs from the first point to the second, whatever the
            // rotation of the text before it.
            text.rotation = (second.y - first.y).atan2(second.x - first.x);
            Some(Vector3::new(second.x, second.y, second.z))
        } else if matches!((self.horizontal, self.vertical), (HA::Left, VA::Baseline)) {
            None
        } else {
            Some(Vector3::new(first.x, first.y, first.z))
        };
        Some(text)
    }

    fn open_editor(&mut self) -> CmdResult {
        let Some(entity) = self.make_entity() else {
            return CmdResult::NeedPoint;
        };
        let pos = self.first_point.unwrap_or(DVec3::ZERO);
        self.last_display_height = None;
        self.last_entity = Some(entity.clone());
        CmdResult::Request(HostRequest::SuspendForTextInput { pos, entity })
    }

    fn open_next_line(&mut self) -> CmdResult {
        let Some(mut entity) = self.last_entity.take() else {
            return CmdResult::Cancel;
        };
        let angle = if matches!(entity.horizontal_alignment, HA::Aligned | HA::Fit) {
            entity.alignment_point.map_or(entity.rotation, |point| {
                (point.y - entity.insertion_point.y).atan2(point.x - entity.insertion_point.x)
            })
        } else {
            entity.rotation
        };
        let fallback_height = entity.height.max(1.0e-9)
            * if self.annotative {
                self.annotation_multiplier
            } else {
                1.0
            };
        let spacing = self
            .last_display_height
            .take()
            .unwrap_or(fallback_height)
            .max(1.0e-9)
            * 1.666_666_666_7;
        let delta = Vector3::new(angle.sin() * spacing, -angle.cos() * spacing, 0.0);
        entity.insertion_point = entity.insertion_point + delta;
        if let Some(point) = entity.alignment_point.as_mut() {
            *point = *point + delta;
        }
        entity.value.clear();
        let local = DVec3::new(
            entity.insertion_point.x,
            entity.insertion_point.y,
            entity.insertion_point.z,
        );
        let pos = self.plane.to_world(local);
        self.last_entity = Some(entity.clone());
        CmdResult::Request(HostRequest::SuspendForTextInput { pos, entity })
    }
}

impl CadCommand for TextCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "TEXT"
    }

    fn prompt(&self) -> String {
        let text = match self.step {
            Step::Start if self.justified => self.point_prompt(),
            Step::Start => {
                let header = crate::tr!(
                    "text-cmd",
                    "header",
                    style = self.style_name.clone(),
                    height = crate::entities::prompt_values::length(self.height),
                    annotative = if self.annotative { t!("Yes") } else { t!("No") }.into_owned(),
                    justify = self.justify_label()
                );
                format!("TEXT  {header}\nTEXT  {}", crate::tr!("text-cmd", "start"))
            }
            Step::Justification => crate::tr!("text-cmd", "justify"),
            Step::Style => crate::tr!("text-cmd", "style", default = self.style_name.clone()),
            Step::StyleList => crate::tr!("text-cmd", "style-list"),
            Step::Height if self.annotative => crate::tf!(
                "Specify paper text height <{}>:",
                crate::entities::prompt_values::length(self.height)
            )
            .into_owned(),
            Step::Height => crate::tr!(
                "text-cmd",
                "height",
                default = crate::entities::prompt_values::length(self.height)
            ),
            Step::Rotation => crate::tr!(
                "text-cmd",
                "rotation",
                default = crate::entities::prompt_values::direction(self.rotation)
            ),
            Step::SecondPoint => crate::tr!("text-cmd", "second-endpoint"),
        };
        if text.starts_with("TEXT  ") {
            text
        } else {
            format!("TEXT  {text}")
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::Start if self.justified => Vec::new(),
            Step::Start => vec![
                CmdOption::new(t!("Justify").as_ref(), "J"),
                CmdOption::new(t!("Style").as_ref(), "S"),
            ],
            Step::Justification => [
                ("Left", "L"),
                ("Center", "C"),
                ("Right", "R"),
                ("Align", "A"),
                ("Middle", "M"),
                ("Fit", "F"),
                ("TL", "TL"),
                ("TC", "TC"),
                ("TR", "TR"),
                ("ML", "ML"),
                ("MC", "MC"),
                ("MR", "MR"),
                ("BL", "BL"),
                ("BC", "BC"),
                ("BR", "BR"),
            ]
            .into_iter()
            .map(|(label, keyword)| CmdOption::new(label, keyword))
            .collect(),
            Step::Style => self
                .styles
                .iter()
                .map(|style| CmdOption::new(&style.name, &style.name))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn wants_text_input(&self) -> bool {
        matches!(
            self.step,
            Step::Justification | Step::Style | Step::StyleList | Step::Height | Step::Rotation
        )
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, Step::Start)
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let token = text.trim();
        let upper = token.to_ascii_uppercase();
        let upper = upper.trim_start_matches(['_', '.']).to_string();
        match self.step {
            Step::Start if self.justified => return None,
            Step::Start => match upper.as_str() {
                "J" | "JUSTIFY" | "JUSTIFICATION" => self.step = Step::Justification,
                "S" | "ST" | "STYLE" => self.step = Step::Style,
                _ => return None,
            },
            Step::Justification => {
                if !self.set_justification(&upper) {
                    return Some(CmdResult::ReportError(crate::tr!(
                        "text-cmd",
                        "invalid-keyword"
                    )));
                }
                self.justified = true;
                self.step = Step::Start;
            }
            Step::Style => {
                if upper == "?" {
                    self.step = Step::StyleList;
                    return Some(CmdResult::NeedPoint);
                }
                if !self.select_style(token) {
                    return Some(CmdResult::ReportError(crate::tr!(
                        "text-cmd",
                        "no-style",
                        name = token.to_string()
                    )));
                }
                self.step = Step::Start;
            }
            // The listing ends the Style option.
            Step::StyleList => {
                let pattern = if token.is_empty() { "*" } else { token };
                self.step = Step::Start;
                return Some(CmdResult::ReportMeasurement(self.style_listing(pattern)));
            }
            Step::Height => {
                let Some(value) = crate::entities::common::parse_typed_length(token) else {
                    return Some(CmdResult::ReportError(
                        crate::t!("Requires numeric distance or second point.").into_owned(),
                    ));
                };
                if value <= 1.0e-9 {
                    return Some(CmdResult::ReportError(crate::tr!("text-cmd", "positive")));
                }
                self.height = value;
                if self.is_two_point() {
                    return Some(self.open_editor());
                }
                self.step = Step::Rotation;
            }
            Step::Rotation => {
                // A direction: in the drawing's angle unit, from ANGBASE in the
                // ANGDIR sense, as MTEXT's rotation reads.
                self.rotation = crate::entities::common::parse_typed_direction(token)?;
                session().rotation = self.rotation;
                return Some(self.open_editor());
            }
            Step::SecondPoint => return None,
        }
        Some(CmdResult::NeedPoint)
    }

    fn on_point(&mut self, point: DVec3) -> CmdResult {
        match self.step {
            Step::Start => {
                self.first_point = Some(point);
                self.second_point = None;
                self.after_first_point()
            }
            Step::Height => {
                let Some(first) = self.first_point else {
                    return CmdResult::NeedPoint;
                };
                let value = self
                    .plane
                    .vector_to_local(point - first)
                    .truncate()
                    .length();
                if value <= 1.0e-9 {
                    return CmdResult::NeedPoint;
                }
                self.height = value;
                if self.is_two_point() {
                    self.open_editor()
                } else {
                    self.step = Step::Rotation;
                    CmdResult::NeedPoint
                }
            }
            Step::Rotation => {
                let Some(first) = self.first_point else {
                    return CmdResult::NeedPoint;
                };
                let Some(angle) = self.plane.angle(first, point) else {
                    return CmdResult::NeedPoint;
                };
                // Only a typed angle is the next text's: one slanted text drawn
                // with the mouse left every later one slanted (#6266).
                self.rotation = angle;
                self.open_editor()
            }
            Step::SecondPoint => {
                let Some(first) = self.first_point else {
                    return CmdResult::NeedPoint;
                };
                if self
                    .plane
                    .vector_to_local(point - first)
                    .truncate()
                    .length()
                    <= 1.0e-9
                {
                    return CmdResult::NeedPoint;
                }
                self.second_point = Some(point);
                self.after_second_point()
            }
            Step::Justification | Step::Style | Step::StyleList => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            // Enter continues one line below the last line this drawing wrote.
            Step::Start if !self.justified => match session().last_in(self.document).cloned() {
                Some(last) => {
                    self.last_entity = Some(last);
                    self.open_next_line()
                }
                None => CmdResult::Cancel,
            },
            Step::Start => CmdResult::NeedPoint,
            Step::StyleList => {
                self.step = Step::Start;
                CmdResult::ReportMeasurement(self.style_listing("*"))
            }
            Step::Justification | Step::Style => {
                self.step = Step::Start;
                CmdResult::NeedPoint
            }
            Step::Height => {
                if self.is_two_point() {
                    self.open_editor()
                } else {
                    self.step = Step::Rotation;
                    CmdResult::NeedPoint
                }
            }
            Step::Rotation => self.open_editor(),
            Step::SecondPoint => CmdResult::NeedPoint,
        }
    }

    fn on_editor_closed(&mut self, committed: bool) -> CmdResult {
        if committed {
            match self.last_entity.clone() {
                Some(line) => session().set_place(self.document, &line),
                None => session().forget_place_of(self.document),
            }
            self.open_next_line()
        } else {
            CmdResult::Cancel
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_mouse_move(&mut self, _point: DVec3) -> Option<WireModel> {
        None
    }

    /// A frame of a few letters while the height and the rotation are asked,
    /// so a click there shows beforehand how the text will stand (#6255).
    fn on_preview_wires(&mut self, point: DVec3) -> Vec<WireModel> {
        let Some(first) = self.first_point.filter(|_| !self.is_two_point()) else {
            return Vec::new();
        };
        let (height, angle) = match self.step {
            Step::Height => (self.plane.vector_to_local(point - first).truncate().length(), self.rotation),
            Step::Rotation => (self.height, self.plane.angle(first, point).unwrap_or(self.rotation)),
            _ => return Vec::new(),
        };
        let height = height * if self.annotative { self.annotation_multiplier } else { 1.0 };
        if height <= 1.0e-9 {
            return Vec::new();
        }
        let width = height * 4.0 * self.width_factor;
        let left = match self.horizontal {
            HA::Right => -width,
            HA::Center | HA::Middle => -width * 0.5,
            _ => 0.0,
        };
        let bottom = match self.vertical {
            VA::Top => -height,
            VA::Middle => -height * 0.5,
            _ if self.horizontal == HA::Middle => -height * 0.5,
            _ => 0.0,
        };
        let origin = self.plane.to_local(first);
        let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)].map(|(x, y)| {
            let at = glam::DVec2::from_angle(angle).rotate(glam::DVec2::new(left + width * x, bottom + height * y));
            self.plane.to_world(origin + at.extend(0.0)).to_array()
        });
        vec![WireModel::solid_f64("text_frame".into(), corners.to_vec(), WireModel::CYAN, false)]
    }

    fn text_editing(&self) -> Option<&dyn crate::command::TextEditing> {
        Some(self)
    }

    fn text_editing_mut(&mut self) -> Option<&mut dyn crate::command::TextEditing> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for TextCommand {
    fn point_rejection(&self) -> Option<String> {
        match self.step {
            Step::Height => Some(t!("Requires numeric distance or second point.").into_owned()),
            Step::Rotation => Some(t!("Requires valid numeric angle or second point.").into_owned()),
            _ => None,
        }
    }
}

impl crate::command::TextEditing for TextCommand {
    fn on_editor_display_height(&mut self, height: f64) {
        if height.is_finite() && height > 1.0e-9 {
            self.last_display_height = Some(height);
        }
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["TEXT"] });

#[cfg(test)]
mod tests {
    use super::*;

    fn line(value: &str) -> Text {
        Text {
            value: value.to_string(),
            ..Default::default()
        }
    }

    /// While the rotation is asked, the frame lies along the cursor.
    #[test]
    fn the_frame_shows_the_angle_a_click_would_set() {
        let defaults = TextCreationDefaults { style_name: "Standard".into(), height: 1.0, width_factor: 1.0, oblique_angle: 0.0 };
        let mut command = TextCommand::with_defaults(defaults, Vec::new(), 1.0, u64::MAX - 7);
        assert!(command.on_preview_wires(DVec3::X).is_empty());
        command.on_point(DVec3::new(1.0, 1.0, 0.0));
        command.on_text_input("2");
        let frame = command.on_preview_wires(DVec3::new(1.0, 9.0, 0.0));
        let points = &frame[0].points;
        assert!((points[1][0] - 1.0).abs() < 1e-5 && points[1][1] > 8.0, "{:?}", points[1]);
        assert!((points[3][0] + 1.0).abs() < 1e-5 && (points[3][1] - 1.0).abs() < 1e-5, "{:?}", points[3]);
    }

    fn empty() -> Session {
        Session {
            rotation: 0.0,
            last: Vec::new(),
        }
    }

    /// Enter at the start point continues below the line this drawing wrote,
    /// and never below a line another drawing wrote.
    #[test]
    fn a_line_is_continued_only_within_the_drawing_that_wrote_it() {
        let first = u64::MAX - 9;
        let second = u64::MAX - 8;
        let mut s = empty();
        assert!(
            s.last_in(first).is_none(),
            "a fresh drawing has nothing to continue below"
        );
        s.set_place(first, &line("MINE"));
        assert_eq!(
            s.last_in(first).map(|t| t.value.as_str()),
            Some("MINE"),
            "the drawing that wrote one continues below it"
        );
        assert!(
            s.last_in(second).is_none(),
            "a second drawing does not inherit it"
        );
        assert!(s.last_in(0).is_none(), "nor does an id no drawing ever had");
        s.set_place(second, &line("OTHER"));
        s.set_place(first, &line("NEW"));
        assert_eq!(s.last.len(), 2, "one line per drawing, not one per writing");
        assert_eq!(
            s.last_in(first).map(|t| t.value.as_str()),
            Some("NEW"),
            "the newest line is the one its drawing continues below"
        );
        assert_eq!(
            s.last_in(second).map(|t| t.value.as_str()),
            Some("OTHER"),
            "another drawing's line is left alone"
        );
    }

    /// A drawing that gets a whole new document must not keep continuing
    /// below a line from the document it replaced.
    #[test]
    fn replacing_the_document_clears_the_line_remembered_for_it() {
        let first = u64::MAX - 9;
        let second = u64::MAX - 8;
        let mut s = empty();
        s.set_place(first, &line("MINE"));
        s.set_place(second, &line("OTHER"));
        s.forget_place_of(second);
        assert_eq!(
            s.last_in(first).map(|t| t.value.as_str()),
            Some("MINE"),
            "another drawing's new document keeps this one's line"
        );
        s.forget_place_of(first);
        assert!(
            s.last_in(first).is_none(),
            "this drawing's new document drops the line it no longer owns"
        );
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;
    use crate::modules::draw::draw::typed_units_tests::in_units;

    /// TEXT reads its height as a length and its rotation as a direction.
    #[test]
    fn text_reads_its_height_and_rotation_with_units() {
        let saved_rotation = session().rotation;
        in_units(6, || {
            let defaults = TextCreationDefaults {
                style_name: "Standard".into(),
                height: 2.5,
                width_factor: 1.0,
                oblique_angle: 0.0,
            };
            let mut command = TextCommand::with_defaults(defaults, Vec::new(), 1.0, 0);
            command.step = Step::Height;
            let _ = command.on_text_input("5mm");
            assert!((command.height - 0.005).abs() < 1e-12, "{}", command.height);
            assert!(command.step == Step::Rotation);
            let _ = command.on_text_input("100g");
            assert!((command.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        });
        // A direction counts from ANGBASE: 0 with ANGBASE at 90 degrees is
        // straight up.
        let saved = crate::entities::common::unit_context();
        crate::entities::common::set_unit_context(crate::entities::common::UnitContext {
            angbase: std::f64::consts::FRAC_PI_2,
            ..saved
        });
        let defaults = TextCreationDefaults {
            style_name: "Standard".into(),
            height: 2.5,
            width_factor: 1.0,
            oblique_angle: 0.0,
        };
        let mut command = TextCommand::with_defaults(defaults, Vec::new(), 1.0, 0);
        command.step = Step::Rotation;
        let _ = command.on_text_input("0");
        crate::entities::common::set_unit_context(saved);
        assert!((command.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        session().rotation = saved_rotation;
    }

    /// A text between two points is stored with their direction, not with the
    /// rotation of the text written before it.
    #[test]
    fn a_fitted_text_is_stored_with_its_own_direction() {
        let defaults = TextCreationDefaults {
            style_name: "Standard".into(),
            height: 2.5,
            width_factor: 1.0,
            oblique_angle: 0.0,
        };
        for horizontal in [HA::Fit, HA::Aligned] {
            let mut command = TextCommand::with_defaults(defaults.clone(), Vec::new(), 1.0, 0);
            command.horizontal = horizontal;
            command.rotation = 0.7;
            command.first_point = Some(DVec3::new(2.0, 3.0, 0.0));
            command.second_point = Some(DVec3::new(2.0, 9.0, 0.0));
            let text = command.make_entity().unwrap();
            assert!((text.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        }
    }
}

#[cfg(test)]
#[path = "text_prompt_units_tests.rs"]
mod text_prompt_units_tests;
