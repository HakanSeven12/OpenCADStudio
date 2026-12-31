//! BREAKLINE: a straight line with one small zigzag in it, where a wall, a
//! slab or a pipe goes on beyond the drawing. One polyline.

use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdOption, CmdResult, WorkingPlane};
use crate::scene::model::wire_model::WireModel;
use crate::t;
use document::entities::{LwPolyline, LwVertex};
use document::types::Vector2;
use document::EntityType;
use glam::{DVec2, DVec3};
use std::cell::Cell;

thread_local! {
    /// Size and extension typed last in this session.
    static LAST: Cell<[Option<f64>; 2]> = const { Cell::new([None; 2]) };
}

enum Step {
    First,
    /// A value being typed: the size, or the extension.
    Size,
    Extension,
    Second(DVec3),
    Symbol(DVec3, DVec3),
}

pub struct BreaklineCommand {
    step: Step,
    size: f64,
    extension: f64,
    plane: WorkingPlane,
}

/// The vertices of a break line from `a` to `b`: it runs `extension` past
/// both, with the zigzag, `size` long, at `at` along the way from `a`.
fn outline(a: DVec2, b: DVec2, at: f64, size: f64, extension: f64) -> Option<[DVec2; 6]> {
    let along = (b - a).try_normalize()?;
    let across = along.perp();
    let length = a.distance(b);
    // A symbol longer than the line takes the whole line.
    let half = size.min(length) / 2.0;
    let middle = a + along * at.clamp(half, length - half);
    Some([
        a - along * extension,
        middle - along * half,
        middle - along * (half / 2.0) + across * half,
        middle + along * (half / 2.0) - across * half,
        middle + along * half,
        b + along * extension,
    ])
}

impl BreaklineCommand {
    /// `size` and `extension` are what the drawing's dimensions suggest; a
    /// value typed earlier in the session wins.
    pub fn new(size: f64, extension: f64) -> Self {
        let [last_size, last_extension] = LAST.get();
        Self {
            step: Step::First,
            size: last_size.unwrap_or(size),
            extension: last_extension.unwrap_or(extension),
            plane: WorkingPlane::default(),
        }
    }

    /// The polyline with its symbol at the point of the line nearest to
    /// `near`, or in the middle.
    fn polyline(&self, first: DVec3, second: DVec3, near: Option<DVec3>) -> Option<LwPolyline> {
        let (a, b) = (self.plane.to_local(first), self.plane.to_local(second));
        let (start, end) = (a.truncate(), b.truncate());
        let along = (end - start).try_normalize()?;
        let at = near.map_or(start.distance(end) / 2.0, |point| {
            (self.plane.to_local(point).truncate() - start).dot(along)
        });
        let vertices = outline(start, end, at, self.size, self.extension)?
            .into_iter()
            .map(|p| LwVertex::new(Vector2::new(p.x, p.y)))
            .collect();
        Some(LwPolyline { vertices, elevation: a.z, ..Default::default() })
    }

    fn commit(&self, first: DVec3, second: DVec3, near: Option<DVec3>) -> CmdResult {
        match self.polyline(first, second, near) {
            Some(line) => CmdResult::Edit(DocumentEdit::CommitAndExit(
                self.plane.place_entity(EntityType::LwPolyline(line)),
            )),
            None => CmdResult::Cancel,
        }
    }

    fn keep_value(&mut self, text: &str) -> Option<CmdResult> {
        let value = crate::entities::common::parse_typed_length(text)?;
        let size = matches!(self.step, Step::Size);
        if value < 0.0 || (size && value == 0.0) {
            return crate::command::refuse_value("Value must be positive and nonzero.");
        }
        let [mut last_size, mut last_extension] = LAST.get();
        if size {
            self.size = value;
            last_size = Some(value);
        } else {
            self.extension = value;
            last_extension = Some(value);
        }
        LAST.set([last_size, last_extension]);
        self.step = Step::First;
        Some(CmdResult::NeedPoint)
    }
}

impl CadCommand for BreaklineCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "BREAKLINE"
    }

    fn prompt(&self) -> String {
        let length = crate::entities::prompt_values::length;
        match self.step {
            Step::First => t!("BREAKLINE  Specify first point for breakline or [Size/Extension]:").into_owned(),
            Step::Size => t!("BREAKLINE  Specify size of the break symbol <%{v}>:", v = length(self.size)).into_owned(),
            Step::Extension => {
                t!("BREAKLINE  Specify extension past the points <%{v}>:", v = length(self.extension)).into_owned()
            }
            Step::Second(_) => t!("BREAKLINE  Specify second point for breakline:").into_owned(),
            Step::Symbol(..) => t!("BREAKLINE  Specify location for break symbol <Midpoint>:").into_owned(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::First => vec![CmdOption::new("Size", "S"), CmdOption::new("Extension", "E")],
            _ => Vec::new(),
        }
    }

    fn wants_text_input(&self) -> bool {
        matches!(self.step, Step::First | Step::Size | Step::Extension)
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, Step::First)
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let text = text.trim();
        match self.step {
            Step::First => {
                self.step = match text.trim_start_matches('_').to_ascii_uppercase().as_str() {
                    "S" | "SIZE" => Step::Size,
                    "E" | "EXTENSION" => Step::Extension,
                    _ => return None,
                };
                Some(CmdResult::NeedPoint)
            }
            Step::Size | Step::Extension => self.keep_value(text),
            _ => None,
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            Step::First => self.step = Step::Second(pt),
            Step::Second(first) if self.polyline(first, pt, None).is_some() => {
                self.step = Step::Symbol(first, pt)
            }
            Step::Symbol(first, second) => return self.commit(first, second, Some(pt)),
            _ => {}
        }
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Size | Step::Extension => {
                self.step = Step::First;
                CmdResult::NeedPoint
            }
            Step::Symbol(first, second) => self.commit(first, second, None),
            _ => CmdResult::Cancel,
        }
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        let line = match self.step {
            Step::Second(first) => self.polyline(first, pt, None),
            Step::Symbol(first, second) => self.polyline(first, second, Some(pt)),
            _ => None,
        }?;
        let points = line
            .vertices
            .iter()
            .map(|v| self.plane.to_world(DVec3::new(v.location.x, v.location.y, line.elevation)).to_array())
            .collect();
        Some(WireModel::solid_f64("breakline".into(), points, WireModel::CYAN, false))
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["BREAKLINE"] });

#[cfg(test)]
mod tests {
    use super::*;

    fn vertices(result: CmdResult) -> Vec<[f64; 2]> {
        let CmdResult::Edit(DocumentEdit::CommitAndExit(EntityType::LwPolyline(line))) = result else {
            panic!("expected one polyline");
        };
        line.vertices.iter().map(|v| [v.location.x, v.location.y]).collect()
    }

    /// Enter puts the zigzag in the middle, and the line runs past both ends;
    /// a click moves it along the line, never past an end.
    #[test]
    fn the_symbol_sits_in_the_middle_or_where_it_is_clicked() {
        LAST.set([None; 2]);
        let start = || {
            let mut cmd = BreaklineCommand::new(4.0, 1.0);
            cmd.on_point(DVec3::ZERO);
            cmd.on_point(DVec3::new(20.0, 0.0, 0.0));
            cmd
        };
        let middle = vertices(start().on_enter());
        assert_eq!(
            middle,
            [[-1.0, 0.0], [8.0, 0.0], [9.0, 2.0], [11.0, -2.0], [12.0, 0.0], [21.0, 0.0]]
        );
        let near_the_end = vertices(start().on_point(DVec3::new(19.5, 7.0, 0.0)));
        assert_eq!(near_the_end[1], [16.0, 0.0]);
        assert_eq!(near_the_end[4], [20.0, 0.0]);

        // A typed size is kept for the next line.
        let mut cmd = BreaklineCommand::new(4.0, 1.0);
        cmd.on_text_input("S");
        cmd.on_text_input("2");
        assert_eq!(BreaklineCommand::new(4.0, 1.0).size, 2.0);
        LAST.set([None; 2]);
    }
}
