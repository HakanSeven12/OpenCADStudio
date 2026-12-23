// SURFSYM — place a surface texture symbol (ISO 1302): the basic, material
// removal required or prohibited sign, with the roughness value, the
// production method, the lay direction and the all-around circle.

use glam::{DVec2, DVec3};

use super::symbol_sketch::Sketch;
use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdOption, CmdResult, InputKind, WorkingPlane};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::{t, tf};

pub const ICON: IconKind = IconKind::Svg(include_bytes!("../../../../../assets/icons/surface_symbol.svg"));

pub fn tool() -> ToolDef {
    ToolDef {
        id: "SURFSYM",
        label: "Surface Texture",
        icon: ICON,
        event: ModuleEvent::Command("SURFSYM".to_string()),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Basic,
    Removal,
    Prohibited,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lay {
    None,
    Parallel,
    Perpendicular,
    Crossed,
    Multi,
    Circular,
    Radial,
    Particulate,
}

enum Step {
    Point,
    Angle,
    Kind,
    Value,
    Method,
    Lay,
    AllAround,
}

pub struct SurfaceSymbolCommand {
    step: Step,
    h: f64,
    text_style: String,
    plane: WorkingPlane,
    origin: DVec2,
    rotation: f64,
    kind: Kind,
    value: String,
    method: String,
    lay: Lay,
}

impl SurfaceSymbolCommand {
    /// `h` is the text height the symbol is drawn to, in `text_style`.
    pub fn new(h: f64, text_style: String) -> Self {
        Self {
            step: Step::Point,
            h,
            text_style,
            plane: WorkingPlane::default(),
            origin: DVec2::ZERO,
            rotation: 0.0,
            kind: Kind::Removal,
            value: "Ra 3.2".to_string(),
            method: String::new(),
            lay: Lay::None,
        }
    }

    fn next(&mut self, step: Step) -> CmdResult {
        self.step = step;
        CmdResult::NeedPoint
    }

    fn finish(&self, all_around: bool) -> CmdResult {
        CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(self.draw(all_around)))
    }

    fn draw(&self, all_around: bool) -> Vec<document::EntityType> {
        let mut s = Sketch::new(self.origin, self.rotation, self.h, &self.text_style, self.plane);
        let h = self.h;
        let t30 = 30f64.to_radians().tan();
        let (h1, h2) = (1.4 * h, 3.0 * h);
        let short = [-h1 * t30, h1];
        let long = [h2 * t30, h2];
        s.polyline(&[short, [0.0, 0.0], long]);
        match self.kind {
            Kind::Basic => {}
            Kind::Removal => s.line(short, [h1 * t30, h1]),
            Kind::Prohibited => s.circle([0.0, 2.0 * h1 / 3.0], h1 / 3.0),
        }
        // The roughness under the extension line, the method above it.
        let text_x = long[0] + 0.3 * h;
        let reach = s.width(&self.value).max(s.width(&self.method));
        if reach > 0.0 || all_around {
            s.line(long, [text_x + reach.max(h) + 0.3 * h, h2]);
        }
        if !self.value.is_empty() {
            // Clear of the long leg at the text's top.
            s.text(&self.value, [(h2 - 0.4 * h) * t30 + 0.3 * h, h2 - 1.4 * h]);
        }
        if !self.method.is_empty() {
            s.text(&self.method, [text_x, h2 + 0.4 * h]);
        }
        if all_around {
            s.circle(long, 0.35 * h);
        }
        // The lay, to the right of the sign at its foot.
        let (x, y) = (h1 * t30 + 0.6 * h, 0.1 * h);
        let letter = match self.lay {
            Lay::None => None,
            Lay::Parallel => {
                s.line([x, y + 0.3 * h], [x + 0.8 * h, y + 0.3 * h]);
                s.line([x, y + 0.7 * h], [x + 0.8 * h, y + 0.7 * h]);
                None
            }
            Lay::Perpendicular => {
                s.line([x, y], [x + 0.8 * h, y]);
                s.line([x + 0.4 * h, y], [x + 0.4 * h, y + h]);
                None
            }
            Lay::Crossed => Some("X"),
            Lay::Multi => Some("M"),
            Lay::Circular => Some("C"),
            Lay::Radial => Some("R"),
            Lay::Particulate => Some("P"),
        };
        if let Some(letter) = letter {
            s.text(letter, [x, y]);
        }
        s.entities
    }
}

impl CadCommand for SurfaceSymbolCommand {
    fn name(&self) -> &'static str {
        "SURFSYM"
    }

    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn prompt(&self) -> String {
        match self.step {
            Step::Point => t!("SURFSYM  Specify the point on the surface:").into_owned(),
            Step::Angle => t!("SURFSYM  Specify rotation angle <0>:").into_owned(),
            Step::Kind => t!("SURFSYM  Symbol [Basic/Removal required/removal Prohibited] <Removal required>:").into_owned(),
            Step::Value => tf!("SURFSYM  Enter roughness <{}>:", self.value).into_owned(),
            Step::Method => t!("SURFSYM  Enter production method <none>:").into_owned(),
            Step::Lay => t!(
                "SURFSYM  Lay [Parallel/perpenDicular/Crossed/Multi/ciRcular/rAdial/parTiculate/None] <None>:"
            )
            .into_owned(),
            Step::AllAround => t!("SURFSYM  All surfaces around [Yes/No] <No>:").into_owned(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::Kind => vec![
                CmdOption::new("Basic", "BASIC"),
                CmdOption::new("Removal required", "REMOVAL"),
                CmdOption::new("Removal prohibited", "PROHIBITED"),
            ],
            Step::Lay => vec![
                CmdOption::new("Parallel", "PARALLEL"),
                CmdOption::new("Perpendicular", "PERPENDICULAR"),
                CmdOption::new("Crossed", "CROSSED"),
                CmdOption::new("Multi", "MULTI"),
                CmdOption::new("Circular", "CIRCULAR"),
                CmdOption::new("Radial", "RADIAL"),
                CmdOption::new("Particulate", "PARTICULATE"),
                CmdOption::new("None", "NONE"),
            ],
            Step::AllAround => vec![CmdOption::new("Yes", "YES"), CmdOption::new("No", "NO")],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::Point => InputKind::Point,
            Step::Value | Step::Method => InputKind::FreeText,
            Step::Angle | Step::Kind | Step::Lay | Step::AllAround => InputKind::SingleToken,
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let local = self.plane.to_local(pt).truncate();
        match self.step {
            Step::Point => {
                self.origin = local;
                self.next(Step::Angle)
            }
            Step::Angle if local.distance(self.origin) > 1e-9 => {
                let d = local - self.origin;
                self.rotation = d.y.atan2(d.x);
                self.next(Step::Kind)
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let value = text.trim();
        let key = value.to_ascii_uppercase();
        match self.step {
            Step::Point => None,
            Step::Angle => crate::entities::common::parse_typed_direction(value).map(|angle| {
                self.rotation = angle;
                self.next(Step::Kind)
            }),
            Step::Kind => {
                self.kind = match key.as_str() {
                    "B" | "BASIC" => Kind::Basic,
                    "R" | "REMOVAL" => Kind::Removal,
                    "P" | "PROHIBITED" => Kind::Prohibited,
                    _ => return None,
                };
                Some(self.next(Step::Value))
            }
            Step::Value => {
                if !value.is_empty() {
                    self.value = if value == "." { String::new() } else { value.to_string() };
                }
                Some(self.next(Step::Method))
            }
            Step::Method => {
                self.method = value.to_string();
                Some(self.next(Step::Lay))
            }
            Step::Lay => {
                self.lay = match key.as_str() {
                    "PA" | "PARALLEL" | "=" => Lay::Parallel,
                    "D" | "PERPENDICULAR" => Lay::Perpendicular,
                    "C" | "CROSSED" | "X" => Lay::Crossed,
                    "M" | "MULTI" => Lay::Multi,
                    "R" | "CIRCULAR" => Lay::Circular,
                    "A" | "RADIAL" => Lay::Radial,
                    "T" | "PARTICULATE" => Lay::Particulate,
                    "N" | "NONE" => Lay::None,
                    _ => return None,
                };
                Some(self.next(Step::AllAround))
            }
            Step::AllAround => match key.as_str() {
                "Y" | "YES" => Some(self.finish(true)),
                "N" | "NO" => Some(self.finish(false)),
                _ => None,
            },
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Point => CmdResult::Cancel,
            Step::Angle => self.next(Step::Kind),
            Step::Kind => self.next(Step::Value),
            Step::Value => self.next(Step::Method),
            Step::Method => self.next(Step::Lay),
            Step::Lay => self.next(Step::AllAround),
            Step::AllAround => self.finish(false),
        }
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["SURFSYM"]
});
