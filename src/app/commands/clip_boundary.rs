//! CLIPBOUNDARY (#4373): clip the selected objects, or every object of the
//! space, to a rectangle or a closed object in plan. The prompts are a
//! [`ScriptPromptCommand`], so a script line and the `clip` control op run
//! the same way: `CLIPBOUNDARY Inside Rectangle x1,y1 x2,y2` or
//! `CLIPBOUNDARY Outside Object <handle>`.

use super::*;
use crate::command::{PromptAnswers, PromptStep, ScriptPromptCommand};
use crate::scene::clip_boundary::{ClipBoundary, ClipKeep, ClipOutcome};
use serde_json::{json, Value};
use document::EntityType;
use rustc_hash::FxHashMap;

const KEEP: [(&str, &str); 3] = [("Inside", "I"), ("Outside", "O"), ("Both", "B")];
const KINDS: [(&str, &str); 2] = [("Rectangle", "R"), ("Object", "O")];

fn parse_xy(text: &str) -> Option<[f64; 2]> {
    let mut parts = text.split(',');
    let x = parts.next()?.trim().parse().ok()?;
    let y = parts.next()?.trim().parse().ok()?;
    Some([x, y])
}

fn parse_handle(text: &str) -> Option<document::Handle> {
    u64::from_str_radix(text.trim().trim_start_matches("0x"), 16)
        .ok()
        .filter(|&v| v != 0)
        .map(document::Handle::new)
}

fn keep_of(word: &str) -> Option<ClipKeep> {
    KEEP.iter()
        .find(|(label, keyword)| crate::command::keyword_matches(label, keyword, word))
        .map(|(_, keyword)| match *keyword {
            "O" => ClipKeep::Outside,
            "B" => ClipKeep::Both,
            _ => ClipKeep::Inside,
        })
}

fn flow(answers: &[String]) -> PromptStep {
    let mut q = PromptAnswers::new(answers);
    let step = (|| -> Result<PromptStep, PromptStep> {
        let keep = q.keyword(
            crate::t!("CLIPBOUNDARY  Keep which part [Inside/Outside/Both] <Inside>:").into_owned(),
            Some("I"),
            &KEEP,
        )?;
        let kind = q.keyword(
            crate::t!("CLIPBOUNDARY  Specify the boundary [Rectangle/Object] <Rectangle>:").into_owned(),
            Some("R"),
            &KINDS,
        )?;
        let mut args = vec![keep.to_string(), kind.to_string()];
        if kind == "R" {
            for prompt in [
                crate::t!("CLIPBOUNDARY  Specify first corner:"),
                crate::t!("CLIPBOUNDARY  Specify opposite corner:"),
            ] {
                let corner = q.text(prompt.into_owned(), None)?;
                if parse_xy(&corner).is_none() {
                    return Err(PromptStep::Retry("Invalid point."));
                }
                args.push(corner);
            }
        } else {
            let handle = q.text(
                crate::t!("CLIPBOUNDARY  Enter the handle of a closed object:").into_owned(),
                None,
            )?;
            if parse_handle(&handle).is_none() {
                return Err(PromptStep::Retry("Invalid input."));
            }
            args.push(handle);
        }
        Ok(PromptStep::Run(format!("CLIPBOUNDARY {}", json!(args))))
    })();
    step.unwrap_or_else(|step| step)
}

impl OpenCADStudio {
    fn dispatch_clip_boundary(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let (verb, rest) = cmd.split_once(' ').unwrap_or((cmd, ""));
        if !verb.eq_ignore_ascii_case("CLIPBOUNDARY") {
            return None;
        }
        if rest.trim().is_empty() {
            let command = ScriptPromptCommand::new("CLIPBOUNDARY", Box::new(flow)).corner_at(3);
            self.command_line.push_info(&command.prompt());
            self.command_line.set_step_options(command.options());
            self.tabs[i].active_cmd = Some(Box::new(command));
            return Some(Task::none());
        }
        let args: Vec<String> = serde_json::from_str(rest)
            .unwrap_or_else(|_| rest.split_whitespace().map(str::to_string).collect());
        let keep = args.first().and_then(|word| keep_of(word)).unwrap_or(ClipKeep::Inside);
        let boundary = match args.get(1).map(|word| word.to_ascii_uppercase()) {
            Some(kind) if kind.starts_with('O') => match args.get(2).and_then(|h| parse_handle(h)) {
                Some(handle) => self.object_clip_boundary(i, handle).map(|b| (b, Some(handle))),
                None => Err("CLIPBOUNDARY: enter the handle of a closed object.".to_string()),
            },
            _ => match (args.get(2).and_then(|t| parse_xy(t)), args.get(3).and_then(|t| parse_xy(t))) {
                (Some(a), Some(b)) => ClipBoundary::rectangle(a, b)
                    .map(|b| (b, None))
                    .ok_or_else(|| "CLIPBOUNDARY: the rectangle has no area.".to_string()),
                _ => Err("CLIPBOUNDARY: specify two corners.".to_string()),
            },
        };
        match boundary {
            Ok((boundary, skip)) => {
                let selected = self.tabs[i].scene.selected_handles_in_order();
                let handles = (!selected.is_empty()).then_some(selected);
                self.clip_boundary_apply(i, &boundary, keep, handles, skip, false, false, false);
            }
            Err(error) => self.command_line.push_error(&error),
        }
        Some(Task::none())
    }

    /// The boundary a closed object draws in plan.
    pub(crate) fn object_clip_boundary(&self, i: usize, handle: document::Handle) -> Result<ClipBoundary, String> {
        let entity = self.tabs[i]
            .scene
            .session
            .document
            .get_entity(handle)
            .ok_or_else(|| format!("CLIPBOUNDARY: no object {:X}.", handle.value()))?;
        let curve = crate::entities::curve::entity_curve(entity)
            .filter(|curve| curve.is_closed())
            .ok_or_else(|| format!("CLIPBOUNDARY: object {:X} is not a closed curve.", handle.value()))?;
        let corners = curve.tessellate(16.0).into_iter().map(|p| [p[0], p[1]]).collect();
        ClipBoundary::new(corners)
            .ok_or_else(|| format!("CLIPBOUNDARY: object {:X} encloses no area in plan.", handle.value()))
    }

    /// Clip and report, as one undo step. With `strict`, nothing changes
    /// when any object fails.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn clip_boundary_apply(
        &mut self,
        i: usize,
        boundary: &ClipBoundary,
        keep: ClipKeep,
        handles: Option<Vec<document::Handle>>,
        skip: Option<document::Handle>,
        keep_type: bool,
        include_invisible: bool,
        strict: bool,
    ) -> Value {
        let hex = |h: document::Handle| format!("{:X}", h.value());
        let mut results = self.tabs[i].scene.clip_to_boundary(
            boundary,
            keep,
            handles.as_deref(),
            skip,
            keep_type,
            include_invisible,
        );
        // Splines are cut here, with the editing commands' exact cut; bodies
        // are written back as objects of their own kind before anything
        // changes, so one that cannot be is reported, not half applied.
        let mut bodies: FxHashMap<document::Handle, Vec<(EntityType, ocs_solid::model::Brep)>> =
            FxHashMap::default();
        for result in &mut results {
            let source = self.tabs[i].scene.session.document.get_entity(result.handle);
            if let (ClipOutcome::Failed(_), Some(EntityType::Spline(spline))) = (&result.outcome, source) {
                if let Some(outcome) = clip_spline(boundary, keep, spline) {
                    result.outcome = outcome;
                }
            }
            if let ClipOutcome::CutBodies(pieces) = &result.outcome {
                let made = source.and_then(|source| {
                    pieces
                        .iter()
                        .map(|body| {
                            let entity = crate::app::model_ops::entity_with_boolean_body(source.clone(), body)?;
                            Some((entity, body.clone()))
                        })
                        .collect::<Option<Vec<_>>>()
                });
                match made {
                    Some(made) => {
                        bodies.insert(result.handle, made);
                    }
                    None => result.outcome = ClipOutcome::Failed("the cut body could not be written back".into()),
                }
            }
        }
        let failed: Vec<Value> = results
            .iter()
            .filter_map(|r| match &r.outcome {
                ClipOutcome::Failed(reason) => {
                    Some(json!({"handle": hex(r.handle), "type": r.kind, "reason": reason}))
                }
                _ => None,
            })
            .collect();
        let changes = results
            .iter()
            .any(|r| matches!(r.outcome, ClipOutcome::Erase | ClipOutcome::Cut(_) | ClipOutcome::CutBodies(_)));
        let applied = changes && !(strict && !failed.is_empty());
        if applied {
            self.push_undo_snapshot(i, "CLIPBOUNDARY");
        }
        let mut cut = Vec::new();
        let mut erased = Vec::new();
        let mut unchanged = Vec::new();
        let scene = &mut self.tabs[i].scene;
        for result in results {
            match result.outcome {
                ClipOutcome::Unchanged | ClipOutcome::Failed(_) => unchanged.push(hex(result.handle)),
                ClipOutcome::Erase => erased.push(result.handle),
                ClipOutcome::Cut(pieces) => {
                    let mut made = Vec::with_capacity(pieces.len());
                    if applied {
                        for (index, mut piece) in pieces.into_iter().enumerate() {
                            if index == 0 {
                                piece.common_mut().handle = result.handle;
                                scene.update_entity(piece);
                                made.push(hex(result.handle));
                            } else {
                                made.push(hex(scene.add_entity_clone(piece)));
                            }
                        }
                    }
                    cut.push(json!({"handle": hex(result.handle), "type": result.kind, "pieces": made}));
                }
                ClipOutcome::CutBodies(_) => {
                    let mut made = Vec::new();
                    if applied {
                        for (index, (mut entity, body)) in
                            bodies.remove(&result.handle).unwrap_or_default().into_iter().enumerate()
                        {
                            let handle = if index == 0 {
                                scene.delete_solid_history(result.handle);
                                entity.common_mut().handle = result.handle;
                                scene.update_entity(entity);
                                result.handle
                            } else {
                                scene.add_entity_clone(entity)
                            };
                            if let Some(display) =
                                scene.prepare_solid_model_display(handle, &body).filter(|display| display.0.complete)
                            {
                                scene.register_prepared_solid_model(handle, body, display);
                            }
                            made.push(hex(handle));
                        }
                    }
                    cut.push(json!({"handle": hex(result.handle), "type": result.kind, "pieces": made}));
                }
            }
        }
        if applied {
            scene.erase_entities(&erased);
            scene.session.deselect_all();
            self.tabs[i].dirty = true;
            self.refresh_properties();
        }
        self.command_line.push_output(&format!(
            "CLIPBOUNDARY: cut {}, erased {}, failed {}{}.",
            cut.len(),
            erased.len(),
            failed.len(),
            if applied || !changes { "" } else { "; nothing was changed" },
        ));
        json!({
            "applied": applied,
            "cut": cut,
            "erased": erased.into_iter().map(hex).collect::<Vec<_>>(),
            "unchanged": unchanged,
            "failed": failed,
        })
    }

    /// The `clip` control op: `boundary` is `{"rectangle":[x1,y1,x2,y2]}`,
    /// `{"polygon":[[x,y],…]}` or `{"handle":"2F"}`; `keep` is inside,
    /// outside or both; `handles` null clips the selection, or the whole
    /// space without one.
    pub(crate) fn control_clip(&mut self, req: &Value) -> Result<Value, String> {
        let i = self.active_tab;
        let spec = &req["boundary"];
        let (boundary, skip) = if let Some(r) = spec["rectangle"].as_array() {
            let v: Vec<f64> = r.iter().filter_map(Value::as_f64).collect();
            let [x1, y1, x2, y2] = v[..] else {
                return Err("boundary.rectangle must be [x1, y1, x2, y2]".into());
            };
            (ClipBoundary::rectangle([x1, y1], [x2, y2]).ok_or("the rectangle has no area")?, None)
        } else if let Some(p) = spec["polygon"].as_array() {
            let corners = p
                .iter()
                .map(|c| Some([c[0].as_f64()?, c[1].as_f64()?]))
                .collect::<Option<Vec<_>>>()
                .ok_or("boundary.polygon must be [[x, y], …]")?;
            (ClipBoundary::new(corners).ok_or("the polygon encloses no area")?, None)
        } else if let Some(handle) = spec["handle"].as_str().and_then(parse_handle) {
            (self.object_clip_boundary(i, handle)?, Some(handle))
        } else {
            return Err("boundary needs rectangle, polygon or handle".into());
        };
        let keep = req["keep"].as_str().and_then(keep_of).unwrap_or(ClipKeep::Inside);
        let handles = match req["handles"].as_array() {
            Some(list) => Some(
                list.iter()
                    .map(|h| h.as_str().and_then(parse_handle).ok_or("handles must be hex strings"))
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            None => {
                let selected = self.tabs[i].scene.selected_handles_in_order();
                (!selected.is_empty()).then_some(selected)
            }
        };
        Ok(self.clip_boundary_apply(
            i,
            &boundary,
            keep,
            handles,
            skip,
            req["keep_type"].as_bool().unwrap_or(true),
            req["include_invisible"].as_bool().unwrap_or(false),
            req["strict"].as_bool().unwrap_or(false),
        ))
    }
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CLIPBOUNDARY"],
    |app, cmd, i| app.dispatch_clip_boundary(cmd, i)
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CLIPBOUNDARY ",
    start: |app, cmd, i| app.dispatch_clip_boundary(cmd, i),
});

/// A spline the boundary crosses, cut where it crosses with the exact
/// knot-insertion cut the editing commands use, so the pieces stay splines.
fn clip_spline(boundary: &ClipBoundary, keep: ClipKeep, spline: &document::entities::Spline) -> Option<ClipOutcome> {
    use crate::modules::draw::modify::spline_ops::spline_cut;
    let curve = crate::entities::spline::spline_to_nurbs(spline)?;
    let (start, end) = curve.domain();
    let inside = |t: f64| {
        let [x, y] = curve.point_at_knot(t);
        boundary.contains([x, y])
    };
    // ponytail: 512 samples find the crossings; two within one sample's
    // span are missed. Intersect the boundary edges with the curve if that
    // ever matters.
    const SAMPLES: usize = 512;
    let mut cuts = Vec::new();
    let (mut before, mut was) = (start, inside(start));
    for k in 1..=SAMPLES {
        let t = start + (end - start) * k as f64 / SAMPLES as f64;
        let now = inside(t);
        if now != was {
            let (mut lo, mut hi) = (before, t);
            for _ in 0..60 {
                let mid = (lo + hi) / 2.0;
                if inside(mid) == was { lo = mid } else { hi = mid }
            }
            cuts.push((lo + hi) / 2.0);
        }
        (before, was) = (t, now);
    }
    // A cut at an end is a spline that only touches the boundary there.
    let margin = 1e-9 * (end - start).abs();
    cuts.retain(|t| *t - start > margin && end - *t > margin);
    if cuts.is_empty() {
        let middle = inside((start + end) / 2.0);
        return Some(match keep {
            ClipKeep::Inside if !middle => ClipOutcome::Erase,
            ClipKeep::Outside if middle => ClipOutcome::Erase,
            _ => ClipOutcome::Unchanged,
        });
    }
    // Cut from the far end, so the part left keeps the spline's knots.
    let mut pieces = Vec::with_capacity(cuts.len() + 1);
    let mut rest = spline.clone();
    for &t in cuts.iter().rev() {
        let (left, right) = spline_cut(&rest, t)?;
        pieces.push(right);
        rest = left;
    }
    pieces.push(rest);
    pieces.reverse();
    let ends: Vec<f64> = std::iter::once(start).chain(cuts.iter().copied()).chain([end]).collect();
    let kept: Vec<EntityType> = pieces
        .into_iter()
        .enumerate()
        .filter(|(index, _)| {
            let piece_inside = inside((ends[*index] + ends[index + 1]) / 2.0);
            match keep {
                ClipKeep::Inside => piece_inside,
                ClipKeep::Outside => !piece_inside,
                ClipKeep::Both => true,
            }
        })
        .map(|(_, piece)| EntityType::Spline(Box::new(piece)))
        .collect();
    Some(if kept.is_empty() { ClipOutcome::Erase } else { ClipOutcome::Cut(kept) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::types::Vector3;

    /// A degree-1 spline through `points`, uniform knots.
    fn polyline_spline(points: &[[f64; 2]]) -> document::entities::Spline {
        let mut spline = document::entities::Spline::new();
        spline.degree = 1;
        spline.control_points = points.iter().map(|p| Vector3::new(p[0], p[1], 0.0)).collect();
        let n = points.len();
        spline.knots = std::iter::once(0.0)
            .chain((0..n).map(|i| i as f64))
            .chain(std::iter::once((n - 1) as f64))
            .collect();
        spline
    }

    #[test]
    fn a_spline_leaving_and_coming_back_keeps_two_spline_pieces_inside() {
        let boundary = ClipBoundary::rectangle([0.0, 0.0], [10.0, 10.0]).unwrap();
        let spline = polyline_spline(&[[1.0, 5.0], [20.0, 5.0], [20.0, 8.0], [1.0, 8.0]]);
        let Some(ClipOutcome::Cut(pieces)) = clip_spline(&boundary, ClipKeep::Inside, &spline) else {
            panic!("the spline crosses twice");
        };
        assert_eq!(pieces.len(), 2);
        for piece in &pieces {
            let EntityType::Spline(piece) = piece else { panic!("a piece stays a spline") };
            assert!(piece.control_points.iter().all(|p| p.x <= 10.0 + 1e-6), "{:?}", piece.control_points);
        }
        // A piece that only touches the boundary at its end stays whole.
        let touching = polyline_spline(&[[1.0, 5.0], [10.0, 5.0]]);
        assert!(matches!(clip_spline(&boundary, ClipKeep::Inside, &touching), Some(ClipOutcome::Unchanged)));
    }
}
