// WELDSYM — place a welding symbol (ISO 2553, system A): the arrow line, the
// reference line with its dashed identification line, the weld's elementary
// symbol on the arrow side, the other side or both, its size and length, the
// all-around circle, the field weld flag and the tail with its note.

use glam::{DVec2, DVec3};

use super::symbol_sketch::Sketch;
use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdOption, CmdResult, InputKind, WorkingPlane};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::t;

pub const ICON: IconKind = IconKind::Svg(include_bytes!("../../../../../assets/icons/weld_symbol.svg"));

pub fn tool() -> ToolDef {
    ToolDef {
        id: "WELDSYM",
        label: "Welding Symbol",
        icon: ICON,
        event: ModuleEvent::Command("WELDSYM".to_string()),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Weld {
    None,
    Fillet,
    Square,
    V,
    Bevel,
    U,
    Plug,
    Spot,
    Seam,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Arrow,
    Other,
    Both,
}

enum Step {
    Arrow,
    Elbow,
    Weld,
    Side,
    Size,
    Length,
    AllAround,
    Field,
    Tail,
}

pub struct WeldSymbolCommand {
    step: Step,
    h: f64,
    text_style: String,
    plane: WorkingPlane,
    arrow: DVec2,
    elbow: DVec2,
    weld: Weld,
    side: Side,
    size: String,
    length: String,
    all_around: bool,
    field: bool,
}

impl WeldSymbolCommand {
    /// `h` is the text height the symbol is drawn to, in `text_style`.
    pub fn new(h: f64, text_style: String) -> Self {
        Self {
            step: Step::Arrow,
            h,
            text_style,
            plane: WorkingPlane::default(),
            arrow: DVec2::ZERO,
            elbow: DVec2::ZERO,
            weld: Weld::Fillet,
            side: Side::Arrow,
            size: String::new(),
            length: String::new(),
            all_around: false,
            field: false,
        }
    }

    fn next(&mut self, step: Step) -> CmdResult {
        self.step = step;
        CmdResult::NeedPoint
    }

    fn finish(&self, tail: &str) -> CmdResult {
        CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(self.draw(tail)))
    }

    /// The elementary symbol centred at `xc`, standing on `base` and drawn
    /// towards `s` (+1 above the line, -1 below).
    fn elementary(&self, k: &mut Sketch, xc: f64, base: f64, s: f64) {
        let h = self.h;
        let y = |f: f64| base + s * f * h;
        match self.weld {
            Weld::None => {}
            Weld::Fillet => k.polyline(&[[xc - 0.5 * h, base], [xc - 0.5 * h, y(1.0)], [xc + 0.5 * h, base]]),
            Weld::Square => {
                k.line([xc - 0.25 * h, base], [xc - 0.25 * h, y(1.0)]);
                k.line([xc + 0.25 * h, base], [xc + 0.25 * h, y(1.0)]);
            }
            Weld::V => k.polyline(&[[xc - 0.5 * h, y(1.0)], [xc, base], [xc + 0.5 * h, y(1.0)]]),
            Weld::Bevel => {
                k.line([xc - 0.3 * h, base], [xc - 0.3 * h, y(1.0)]);
                k.line([xc - 0.3 * h, base], [xc + 0.4 * h, y(1.0)]);
            }
            Weld::U => {
                let r = 0.4 * h;
                k.line([xc, base], [xc, y(0.3)]);
                let (start, end) = if s > 0.0 { (std::f64::consts::PI, 0.0) } else { (0.0, std::f64::consts::PI) };
                k.arc([xc, y(0.7)], r, start, end);
                k.line([xc - r, y(0.7)], [xc - r, y(1.0)]);
                k.line([xc + r, y(0.7)], [xc + r, y(1.0)]);
            }
            Weld::Plug => k.polyline(&[[xc - 0.5 * h, base], [xc - 0.5 * h, y(0.6)], [xc + 0.5 * h, y(0.6)], [xc + 0.5 * h, base]]),
            Weld::Spot => k.circle([xc, y(0.5)], 0.5 * h),
            Weld::Seam => {
                k.circle([xc, y(0.5)], 0.5 * h);
                k.line([xc - 0.8 * h, y(0.35)], [xc + 0.8 * h, y(0.35)]);
                k.line([xc - 0.8 * h, y(0.65)], [xc + 0.8 * h, y(0.65)]);
            }
        }
    }

    fn draw(&self, tail: &str) -> Vec<document::EntityType> {
        let h = self.h;
        // The reference line runs from the elbow away from the arrow.
        let d = if self.elbow.x - self.arrow.x < 0.0 { -1.0 } else { 1.0 };
        let mut k = Sketch::new(self.elbow, 0.0, h, &self.text_style, self.plane);
        let (ws, wl) = (k.width(&self.size), k.width(&self.length));
        // Read left to right: size, symbol, length.
        let (size_x, xc, length_x, far) = if d > 0.0 {
            let xc = h + ws + 0.8 * h;
            (h, xc, xc + 0.8 * h, xc + 0.8 * h + wl + h)
        } else {
            let xc = -h - wl - 0.8 * h;
            let size_x = xc - 0.8 * h - ws;
            (size_x, xc, -h - wl, size_x - h)
        };
        let end = d * far.abs().max(6.0 * h);
        k.line([0.0, 0.0], [end, 0.0]);
        // The arrow line and its head.
        let a = self.arrow - self.elbow;
        k.line([0.0, 0.0], a.into());
        if a.length() > 1e-9 {
            let u = -a.normalize();
            let side = u.perp() * h / 6.0;
            let foot = a + u * h;
            k.triangle(a.into(), (foot + side).into(), (foot - side).into());
        }
        let gap = 0.5 * h;
        let centred = matches!(self.weld, Weld::Spot | Weld::Seam);
        let mut text_rows = Vec::new();
        match self.side {
            Side::Arrow | Side::Other => {
                k.dashed([0.0, -gap], [end, -gap]);
                let (base, s) = if self.side == Side::Arrow { (0.0, 1.0) } else { (-gap, -1.0) };
                self.elementary(&mut k, xc, base, s);
                text_rows.push(if s > 0.0 { base + 0.25 * h } else { base - 1.25 * h });
            }
            Side::Both if centred => {
                self.elementary(&mut k, xc, -0.5 * h, 1.0);
                text_rows.push(0.75 * h);
            }
            Side::Both => {
                self.elementary(&mut k, xc, 0.0, 1.0);
                self.elementary(&mut k, xc, 0.0, -1.0);
                text_rows.push(0.25 * h);
                text_rows.push(-1.25 * h);
            }
        }
        for row in text_rows {
            if !self.size.is_empty() {
                k.text(&self.size, [size_x, row]);
            }
            if !self.length.is_empty() {
                k.text(&self.length, [length_x, row]);
            }
        }
        if self.all_around {
            k.circle([0.0, 0.0], 0.4 * h);
        }
        if self.field {
            k.line([0.0, 0.0], [0.0, 2.0 * h]);
            k.triangle([0.0, 2.0 * h], [0.0, 1.4 * h], [d * 0.8 * h, 1.7 * h]);
        }
        let tail = tail.trim();
        if !tail.is_empty() {
            k.line([end, 0.0], [end + d * 0.7 * h, 0.7 * h]);
            k.line([end, 0.0], [end + d * 0.7 * h, -0.7 * h]);
            let x = if d > 0.0 { end + h } else { end - h - k.width(tail) };
            k.text(tail, [x, -0.5 * h]);
        }
        k.entities
    }
}

impl CadCommand for WeldSymbolCommand {
    fn name(&self) -> &'static str {
        "WELDSYM"
    }

    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn prompt(&self) -> String {
        match self.step {
            Step::Arrow => t!("WELDSYM  Specify the arrow point on the joint:").into_owned(),
            Step::Elbow => t!("WELDSYM  Specify the start of the reference line:").into_owned(),
            Step::Weld => t!("WELDSYM  Weld [Fillet/Square/V/Bevel/U/Plug/sPot/sEam/None] <Fillet>:").into_owned(),
            Step::Side => t!("WELDSYM  Weld on [Arrow side/Other side/Both sides] <Arrow side>:").into_owned(),
            Step::Size => t!("WELDSYM  Enter weld size <none>:").into_owned(),
            Step::Length => t!("WELDSYM  Enter weld length <none>:").into_owned(),
            Step::AllAround => t!("WELDSYM  Weld all around [Yes/No] <No>:").into_owned(),
            Step::Field => t!("WELDSYM  Field weld [Yes/No] <No>:").into_owned(),
            Step::Tail => t!("WELDSYM  Enter tail note <none>:").into_owned(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::Weld => vec![
                CmdOption::new("Fillet", "FILLET"),
                CmdOption::new("Square", "SQUARE"),
                CmdOption::new("V", "V"),
                CmdOption::new("Bevel", "BEVEL"),
                CmdOption::new("U", "U"),
                CmdOption::new("Plug", "PLUG"),
                CmdOption::new("Spot", "SPOT"),
                CmdOption::new("Seam", "SEAM"),
                CmdOption::new("None", "NONE"),
            ],
            Step::Side => vec![
                CmdOption::new("Arrow side", "ARROW"),
                CmdOption::new("Other side", "OTHER"),
                CmdOption::new("Both sides", "BOTH"),
            ],
            Step::AllAround | Step::Field => vec![CmdOption::new("Yes", "YES"), CmdOption::new("No", "NO")],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::Arrow | Step::Elbow => InputKind::Point,
            Step::Size | Step::Length | Step::Tail => InputKind::FreeText,
            Step::Weld | Step::Side | Step::AllAround | Step::Field => InputKind::SingleToken,
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let local = self.plane.to_local(pt).truncate();
        match self.step {
            Step::Arrow => {
                self.arrow = local;
                self.next(Step::Elbow)
            }
            Step::Elbow => {
                self.elbow = local;
                self.next(Step::Weld)
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let value = text.trim();
        let key = value.to_ascii_uppercase();
        let yes_no = || match key.as_str() {
            "Y" | "YES" => Some(true),
            "N" | "NO" => Some(false),
            _ => None,
        };
        match self.step {
            Step::Arrow | Step::Elbow => None,
            Step::Weld => {
                self.weld = match key.as_str() {
                    "F" | "FILLET" => Weld::Fillet,
                    "S" | "SQUARE" | "I" => Weld::Square,
                    "V" => Weld::V,
                    "B" | "BEVEL" => Weld::Bevel,
                    "U" => Weld::U,
                    "PL" | "PLUG" => Weld::Plug,
                    "P" | "SPOT" => Weld::Spot,
                    "E" | "SEAM" => Weld::Seam,
                    "N" | "NONE" => Weld::None,
                    _ => return None,
                };
                Some(self.next(Step::Side))
            }
            Step::Side => {
                self.side = match key.as_str() {
                    "A" | "ARROW" => Side::Arrow,
                    "O" | "OTHER" => Side::Other,
                    "B" | "BOTH" => Side::Both,
                    _ => return None,
                };
                Some(self.next(Step::Size))
            }
            Step::Size => {
                self.size = value.to_string();
                Some(self.next(Step::Length))
            }
            Step::Length => {
                self.length = value.to_string();
                Some(self.next(Step::AllAround))
            }
            Step::AllAround => yes_no().map(|yes| {
                self.all_around = yes;
                self.next(Step::Field)
            }),
            Step::Field => yes_no().map(|yes| {
                self.field = yes;
                self.next(Step::Tail)
            }),
            Step::Tail => Some(self.finish(value)),
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Arrow | Step::Elbow => CmdResult::Cancel,
            Step::Weld => self.next(Step::Side),
            Step::Side => self.next(Step::Size),
            Step::Size => self.next(Step::Length),
            Step::Length => self.next(Step::AllAround),
            Step::AllAround => self.next(Step::Field),
            Step::Field => self.next(Step::Tail),
            Step::Tail => self.finish(""),
        }
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["WELDSYM"]
});
