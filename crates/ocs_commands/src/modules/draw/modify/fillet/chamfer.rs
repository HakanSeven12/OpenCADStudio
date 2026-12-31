// CHAMFER command.

use super::*;

// ══════════════════════════════════════════════════════════════════════════
// ChamferCommand
// ══════════════════════════════════════════════════════════════════════════

/// Chamfer a corner of a single LwPolyline: the two picks select two adjacent
/// segments; the shared corner vertex is cut back by dist1/dist2 and replaced
/// with a straight chamfer edge (bulge 0). Returns the rebuilt polyline.
pub(super) fn chamfer_lwpoly_corner(
    poly: &LwPolyline,
    click1: [f64; 2],
    click2: [f64; 2],
    cut: ChamferCut,
) -> Option<EntityType> {
    let n = poly.vertices.len();
    if n < 3 {
        return None;
    }
    let s1 = chamfer_segment(poly, click1)?;
    let s2 = chamfer_segment(poly, click2)?;
    if s1 == s2 {
        return None;
    }
    let (low, high) = if s1 < s2 { (s1, s2) } else { (s2, s1) };
    // The wrap-around corner of a closed polyline joins the last segment
    // (n-1) and the first (0); their shared vertex is v0.
    let wrap = poly.is_closed && low == 0 && high == n.saturating_sub(1);
    if !(high == low + 1 || wrap) {
        return None;
    }
    // `before_seg` ends at the shared corner vertex, `after_seg` starts there.
    let (before_seg, after_seg, corner_idx) = if wrap {
        (high, low, 0)
    } else {
        (low, high, high)
    };
    let l1 = lwpoly_seg_as_line(poly, before_seg);
    let l2 = lwpoly_seg_as_line(poly, after_seg);
    // The cut belongs to the pick order, the corner to the vertex order.
    let picked_in_order = s1 == before_seg;
    let (trimmed_before, trimmed_after) = if picked_in_order {
        let (first, second, _) = compute_plan_chamfer(&l1, click1, &l2, click2, cut)?;
        (first, second)
    } else {
        let (first, second, _) = compute_plan_chamfer(&l2, click1, &l1, click2, cut)?;
        (second, first)
    };
    match (trimmed_before, trimmed_after) {
        (EntityType::Line(tl1), EntityType::Line(tl2)) => {
            let t1 = [tl1.end.x, tl1.end.y];
            let t2 = [tl2.start.x, tl2.start.y];
            let new_poly = lwpoly_replace_corner(poly, corner_idx, t1, t2, 0.0);
            Some(EntityType::LwPolyline(new_poly))
        }
        _ => None,
    }
}

/// What a chamfer of two objects, at least one of them a polyline, makes of
/// them.
struct PolyChamfer {
    parts: PickedResult,
    /// The one polyline the parts join into, and whether it takes the first
    /// pick's place.
    joined: Option<(LwPolyline, bool)>,
}

/// Chamfer a segment of a polyline with a line or with a segment of another
/// polyline. The objects join into one polyline, as a fillet joins them.
fn chamfer_with_polyline(
    e1: &FilletEntity,
    click1: [f64; 2],
    e2: &FilletEntity,
    click2: [f64; 2],
    cut: ChamferCut,
) -> Option<PolyChamfer> {
    let as_line = |e: &FilletEntity| match e {
        FilletEntity::Line(l) => Some(l.clone()),
        FilletEntity::LwPoly { poly, seg_idx, .. } => Some(lwpoly_seg_as_line(poly, *seg_idx)),
        FilletEntity::Arc(_) | FilletEntity::Curve(_) => None,
    };
    let rebuilt = |e: &FilletEntity, orig: &LineEnt, trimmed: EntityType| match (e, &trimmed) {
        (FilletEntity::LwPoly { poly, seg_idx, .. }, EntityType::Line(l)) => {
            EntityType::LwPolyline(rebuild_poly_from_trimmed_line(poly, *seg_idx, orig, l))
        }
        _ => trimmed,
    };
    let (l1, l2) = (as_line(e1)?, as_line(e2)?);
    let (first, second, connector) = compute_plan_chamfer(&l1, click1, &l2, click2, cut)?;
    let first = rebuilt(e1, &l1, first);
    let second = rebuilt(e2, &l2, second);
    let joined = joined_poly_fillet(e1, e2, &first, &second, connector.as_ref(), false);
    Some(PolyChamfer {
        parts: PickedResult {
            first,
            second,
            connector,
        },
        joined,
    })
}

pub(super) enum ChamferStep {
    First,
    /// Polyline option: the next pick chamfers every corner of a polyline.
    Polyline,
    WaitingForDist1,
    WaitingForDist2,
    WaitingForLength,
    WaitingForAngle,
    Second {
        h1: Handle,
        l1: LineEnt,
        /// In world space: lines out of the XY plane are cut in the plane
        /// they share.
        click1: DVec3,
    },
    /// First pick was an LwPolyline segment; waiting for another segment of
    /// that polyline, whose shared corner is cut, or for another object.
    SecondPoly {
        h1: Handle,
        poly: LwPolyline,
        /// In world space, as for a line.
        click1: DVec3,
    },
}

/// The refusal a no-trim CHAMFER prints for anything but two independent Lines.
const NO_TRIM_CHAMFER_LINES_ONLY: &str = "No-trim chamfer supports two independent lines only.";

/// The refusal a no-trim CHAMFER prints when both distances are zero: the
/// cut would be a zero-length line.
pub(super) const NO_TRIM_CHAMFER_ZERO: &str = "Zero chamfer distances with No trim leave nothing to add.";

pub struct ChamferCommand {
    pub(super) dist1: f64,
    pub(super) dist2: f64,
    /// Angle option: the length along the first line and the angle (radians)
    /// from it, used while `by_angle` is set.
    length: f64,
    angle: f64,
    pub(super) by_angle: bool,
    /// Whether the picked source entities are shortened to the chamfer points
    /// (the TRIMMODE FILLET shares). No-trim is defined for two independent
    /// Lines only.
    pub(super) trim: bool,
    pub(super) step: ChamferStep,
    pub(super) all_entities: Vec<EntityType>,
    pub(super) entity_index: ModifyEntityIndex,
    /// First-object pick (line or polyline segment) to restore after a
    /// distance entry made mid-selection, so the command resumes at the
    /// second pick instead of restarting selection.
    resume_pick: Option<ChamferStep>,
    /// Multiple option: keep chamfering until Enter / Esc.
    multiple: bool,
    /// Chamfers applied by this command that Undo can still take back.
    made: usize,
}

impl ChamferCommand {
    pub fn new(dist: f64, all_entities: Vec<EntityType>) -> Self {
        let all_entities: Vec<EntityType> = all_entities
            .iter()
            .map(crate::entities::curve::entity_with_lwpolyline_world_xy)
            .collect();
        let entity_index = ModifyEntityIndex::build(&all_entities);
        Self {
            dist1: dist,
            dist2: defaults::get_chamfer_dist2(),
            length: defaults::get_chamfer_length(),
            angle: defaults::get_chamfer_angle(),
            by_angle: defaults::get_chamfer_by_angle(),
            trim: defaults::get_fillet_trim(),
            step: ChamferStep::First,
            all_entities,
            entity_index,
            resume_pick: None,
            multiple: false,
            made: 0,
        }
    }

    /// The picked objects laid flat when a polyline among them lies on a side
    /// plane, with a CHAMFER at its first pick to work on them; see
    /// [`FilletCommand::on_side_plane`].
    fn on_side_plane(&self, handles: &[Handle]) -> Option<Option<(ProjectionFrame, Self)>> {
        let (frame, entities) = side_plane_of(&self.all_entities, &self.entity_index, handles)?;
        Some(entities.map(|entities| {
            let entity_index = ModifyEntityIndex::build(&entities);
            let flat = Self {
                dist1: self.dist1,
                dist2: self.dist2,
                length: self.length,
                angle: self.angle,
                by_angle: self.by_angle,
                trim: self.trim,
                step: ChamferStep::First,
                all_entities: entities,
                entity_index,
                resume_pick: None,
                multiple: false,
                made: 0,
            };
            (frame, flat)
        }))
    }

    fn first_pick(&self) -> Option<(Handle, DVec3)> {
        match &self.step {
            ChamferStep::Second { h1, click1, .. }
            | ChamferStep::SecondPoly { h1, click1, .. } => Some((*h1, *click1)),
            _ => None,
        }
    }

    /// [`Self::on_side_plane`] with the first pick made, for the second one on
    /// `handle`.
    fn second_on_side_plane(&self, handle: Handle) -> Option<Option<(ProjectionFrame, Self)>> {
        let (h1, click1) = self.first_pick()?;
        Some(self.on_side_plane(&[h1, handle])?.map(|(frame, mut flat)| {
            flat.on_entity_pick(h1, frame.point(click1));
            (frame, flat)
        }))
    }

    /// A pick with a polyline on a side plane, worked out in that plane;
    /// `None` for the picks the plan code takes.
    fn pick_on_side_plane(&mut self, handle: Handle, pt: DVec3) -> Option<CmdResult> {
        if matches!(self.step, ChamferStep::First) {
            let (frame, mut flat) = self.on_side_plane(&[handle])??;
            let result = flat.on_entity_pick(handle, frame.point(pt));
            if let ChamferStep::SecondPoly { h1, poly, .. } = flat.step {
                self.step = ChamferStep::SecondPoly { h1, poly, click1: pt };
            }
            return Some(result);
        }
        let Some((frame, mut flat)) = self.second_on_side_plane(handle)? else {
            return Some(CmdResult::ReportError(
                t!("Select a line or a 2D polyline.").into_owned(),
            ));
        };
        let result = flat.on_entity_pick(handle, frame.point(pt));
        if matches!(flat.step, ChamferStep::First) {
            self.step = ChamferStep::First;
            self.resume_pick = None;
        }
        Some(match result {
            CmdResult::Edit(DocumentEdit::ReplaceMany(mut replacements, _)) => {
                for (_, entities) in &mut replacements {
                    frame.entities_out(entities);
                }
                self.commit(replacements)
            }
            other => other,
        })
    }

    fn cut(&self) -> ChamferCut {
        if self.by_angle {
            ChamferCut::Angle(self.length, self.angle)
        } else {
            ChamferCut::Distances(self.dist1, self.dist2)
        }
    }

    /// A second pick that is a line or a polyline with a straight segment
    /// under the cursor.
    fn second_object(&self, handle: Handle, click: [f64; 2]) -> Option<FilletEntity> {
        match self.entity_index.get(&self.all_entities, handle)? {
            EntityType::LwPolyline(p) => {
                chamfer_segment(p, click).map(|_| FilletEntity::from_lwpoly(p, handle, click))
            }
            e => line_or_infinite(e).map(FilletEntity::Line),
        }
    }

    /// The chamfer of a polyline with another object; an XLINE or RAY is not
    /// taken into the polyline.
    fn polyline_chamfer(
        &self,
        (h1, e1, click1): (Handle, &FilletEntity, [f64; 2]),
        (h2, e2, click2): (Handle, &FilletEntity, [f64; 2]),
    ) -> Option<PolyChamfer> {
        let mut made = chamfer_with_polyline(e1, click1, e2, click2, self.cut())?;
        let infinite = |h| is_infinite(self.entity_index.get(&self.all_entities, h));
        if infinite(h1) || infinite(h2) {
            made.joined = None;
        }
        Some(made)
    }

    fn commit_polyline_chamfer(
        &mut self,
        first: (Handle, &FilletEntity, [f64; 2]),
        second: (Handle, &FilletEntity, [f64; 2]),
    ) -> CmdResult {
        let (h1, h2) = (first.0, second.0);
        let Some(PolyChamfer { parts, joined }) = self.polyline_chamfer(first, second) else {
            let parallel = match (first.1, second.1) {
                (FilletEntity::LwPoly { poly, seg_idx, .. }, FilletEntity::Line(l))
                | (FilletEntity::Line(l), FilletEntity::LwPoly { poly, seg_idx, .. }) => {
                    lines_parallel(&lwpoly_seg_as_line(poly, *seg_idx), l)
                }
                (
                    FilletEntity::LwPoly { poly: p1, seg_idx: s1, .. },
                    FilletEntity::LwPoly { poly: p2, seg_idx: s2, .. },
                ) => lines_parallel(&lwpoly_seg_as_line(p1, *s1), &lwpoly_seg_as_line(p2, *s2)),
                _ => false,
            };
            return if parallel {
                CmdResult::NeedPoint
            } else {
                CmdResult::ReportError(t!("Distance is too large.").into_owned())
            };
        };
        if let Some((poly, into_first)) = joined {
            let (keep, gone) = if into_first { (h1, h2) } else { (h2, h1) };
            return self.commit(vec![
                (keep, vec![EntityType::LwPolyline(poly)]),
                (gone, Vec::new()),
            ]);
        }
        let original = |h| self.entity_index.get(&self.all_entities, h);
        let mut new_first = vec![restore_infinite(original(h1), parts.first)];
        let new_second = restore_infinite(original(h2), parts.second);
        new_first.extend(parts.connector);
        self.commit(vec![(h1, new_first), (h2, vec![new_second])])
    }

    /// The preview of [`Self::commit_polyline_chamfer`].
    fn preview_polyline_chamfer(
        &self,
        first: (Handle, &FilletEntity, [f64; 2]),
        second: (Handle, &FilletEntity, [f64; 2]),
        result: &mut Option<PickedResult>,
    ) -> Vec<WireModel> {
        let Some(PolyChamfer { parts, joined }) = self.polyline_chamfer(first, second) else {
            return vec![];
        };
        *result = Some(PickedResult {
            first: parts.first.clone(),
            second: parts.second.clone(),
            connector: parts.connector.clone(),
        });
        if let Some((poly, _)) = joined {
            return vec![result_wire("chamfer_joined", EntityType::LwPolyline(poly))];
        }
        let original = |h| self.entity_index.get(&self.all_entities, h);
        let mut wires = vec![
            result_wire("chamfer_l1", restore_infinite(original(first.0), parts.first)),
            result_wire("chamfer_l2", restore_infinite(original(second.0), parts.second)),
        ];
        wires.extend(parts.connector.map(|line| result_wire("chamfer_line", line)));
        wires
    }

    fn set_by_angle(&mut self, by_angle: bool) {
        self.by_angle = by_angle;
        defaults::set_chamfer_by_angle(by_angle);
    }

    pub(super) fn set_distances(&mut self, dist1: f64, dist2: f64) {
        self.dist1 = dist1.max(0.0);
        self.dist2 = dist2.max(0.0);
        defaults::set_chamfer_dist1(self.dist1);
        defaults::set_chamfer_dist2(self.dist2);
        self.set_by_angle(false);
    }

    fn set_length_and_angle(&mut self, length: f64, angle: f64) {
        self.length = length.max(0.0);
        self.angle = angle;
        defaults::set_chamfer_length(self.length);
        defaults::set_chamfer_angle(self.angle);
        self.set_by_angle(true);
    }

    fn reads_value(&self) -> bool {
        matches!(
            self.step,
            ChamferStep::WaitingForDist1
                | ChamferStep::WaitingForDist2
                | ChamferStep::WaitingForLength
                | ChamferStep::WaitingForAngle
        )
    }

    /// Switch to a value sub-step, remembering the first pick (if any).
    fn enter_value_step(&mut self, step: ChamferStep) {
        self.resume_pick = match &self.step {
            ChamferStep::Second { h1, l1, click1 } => Some(ChamferStep::Second {
                h1: *h1,
                l1: l1.clone(),
                click1: *click1,
            }),
            ChamferStep::SecondPoly { h1, poly, click1 } => Some(ChamferStep::SecondPoly {
                h1: *h1,
                poly: poly.clone(),
                click1: *click1,
            }),
            _ => None,
        };
        self.step = step;
    }

    /// Leave the value sub-step, resuming the second pick when a first
    /// object was already chosen, otherwise restarting at the first pick.
    fn resume_after_dist(&mut self) {
        self.step = self.resume_pick.take().unwrap_or(ChamferStep::First);
    }

    /// Publish a chamfer. Single mode replaces and ends; Multiple mode
    /// replaces, refreshes the cached entities and returns to the first pick.
    fn commit(&mut self, replacements: Vec<(Handle, Vec<EntityType>)>) -> CmdResult {
        if !self.multiple {
            return CmdResult::Edit(DocumentEdit::ReplaceMany(replacements, vec![]));
        }
        self.all_entities.retain(|entity| {
            !replacements
                .iter()
                .any(|(handle, _)| entity.common().handle == *handle)
        });
        // The stored copies get fresh handles; until `on_entity_replaced`
        // hands them over the cached copies carry none, so a later pick of a
        // replaced line finds it.
        self.all_entities.extend(
            replacements
                .iter()
                .flat_map(|(_, entities)| entities.iter().cloned())
                .map(|mut entity| {
                    entity.common_mut().handle = Handle::NULL;
                    entity
                }),
        );
        self.entity_index = ModifyEntityIndex::build(&self.all_entities);
        self.step = ChamferStep::First;
        self.resume_pick = None;
        self.made += 1;
        CmdResult::Edit(DocumentEdit::ReplaceManyContinue(replacements))
    }

    /// No-trim mode keeps both source lines and commits only the chamfer line.
    fn continue_after_addition(&mut self, addition: EntityType) -> CmdResult {
        self.all_entities.push(addition.clone());
        self.entity_index = ModifyEntityIndex::build(&self.all_entities);
        self.step = ChamferStep::First;
        self.resume_pick = None;
        self.made += 1;
        if self.multiple {
            CmdResult::Edit(DocumentEdit::CommitEntities(vec![addition]))
        } else {
            CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(vec![addition]))
        }
    }

    fn undo_last(&mut self) -> Option<CmdResult> {
        if self.made == 0 {
            return None;
        }
        self.made -= 1;
        Some(CmdResult::UndoDocument)
    }
}

impl ChamferCommand {
    /// The pick of the second object, after a line as the first.
    fn pick_second_line(
        &mut self,
        (h1, l1, click1): (Handle, LineEnt, DVec3),
        handle: Handle,
        pt: DVec3,
    ) -> CmdResult {
        let click = [pt.x, pt.y];
        if handle == h1 {
            return CmdResult::NeedPoint;
        }

        let l2 = self
            .entity_index
            .get(&self.all_entities, handle)
            .and_then(line_or_infinite);

        if let Some(l2) = l2 {
            match compute_chamfer(&l1, click1, &l2, pt, self.cut()) {
                Some((new_l1, new_l2, chamfer_line)) => {
                    // No-trim keeps both source lines and adds only the
                    // derived chamfer line.
                    if !self.trim {
                        return match chamfer_line {
                            Some(line) => self.continue_after_addition(line),
                            None => {
                                self.step = ChamferStep::First;
                                CmdResult::ReportError(NO_TRIM_CHAMFER_ZERO.into())
                            }
                        };
                    }
                    let new_l1 = restore_infinite(
                        self.entity_index.get(&self.all_entities, h1),
                        new_l1,
                    );
                    let new_l2 = restore_infinite(
                        self.entity_index.get(&self.all_entities, handle),
                        new_l2,
                    );
                    // Single mode adds the chamfer line as a new entity;
                    // Multiple folds it into the first line's replacement
                    // so the command can carry on.
                    let mut first = vec![new_l1];
                    if self.multiple {
                        first.extend(chamfer_line);
                        self.commit(vec![(h1, first), (handle, vec![new_l2])])
                    } else {
                        CmdResult::Edit(DocumentEdit::ReplaceMany(
                            vec![(h1, first), (handle, vec![new_l2])],
                            chamfer_line.into_iter().collect(),
                        ))
                    }
                }
                None if !lines_parallel(&l1, &l2) => {
                    CmdResult::ReportError(t!("Distance is too large.").into_owned())
                }
                None => CmdResult::NeedPoint,
            }
        } else if !self.trim {
            self.step = ChamferStep::First;
            self.resume_pick = None;
            CmdResult::ReportError(NO_TRIM_CHAMFER_LINES_ONLY.to_string())
        } else if let Some(e2) = self.second_object(handle, click) {
            let e1 = FilletEntity::Line(l1);
            let click1 = [click1.x, click1.y];
            self.commit_polyline_chamfer((h1, &e1, click1), (handle, &e2, click))
        } else {
            CmdResult::ReportError(t!("Select a line or a 2D polyline.").into_owned())
        }
    }
}

impl CadCommand for ChamferCommand {
    fn name(&self) -> &'static str {
        "CHAMFER"
    }

    fn prompt(&self) -> String {
        use crate::entities::prompt_values;
        let d1 = prompt_values::length(self.dist1);
        let d2 = prompt_values::length(self.dist2);
        let length = prompt_values::length(self.length);
        let angle = prompt_values::angle(self.angle);
        match &self.step {
            ChamferStep::First if self.by_angle => t!(
                "CHAMFER  Select first line  [Length=%{length} Angle=%{angle}]:",
                length = length,
                angle = angle
            ),
            ChamferStep::First => {
                t!("CHAMFER  Select first line  [D1=%{d1} D2=%{d2}]:", d1 = d1, d2 = d2)
            }
            ChamferStep::WaitingForDist1 => {
                t!("CHAMFER  Enter first chamfer distance <%{d1}>:", d1 = d1)
            }
            ChamferStep::WaitingForDist2 => {
                t!("CHAMFER  Enter second chamfer distance <%{d2}>:", d2 = d2)
            }
            ChamferStep::WaitingForLength => {
                t!("CHAMFER  Enter chamfer length on the first line <%{length}>:", length = length)
            }
            ChamferStep::WaitingForAngle => {
                t!("CHAMFER  Enter chamfer angle from the first line <%{angle}>:", angle = angle)
            }
            ChamferStep::Second { .. } if self.by_angle => t!(
                "CHAMFER  Select second line  [Length=%{length} Angle=%{angle}]:",
                length = length,
                angle = angle
            ),
            ChamferStep::Second { .. } => {
                t!("CHAMFER  Select second line  [D1=%{d1} D2=%{d2}]:", d1 = d1, d2 = d2)
            }
            ChamferStep::SecondPoly { .. } if self.by_angle => t!(
                "CHAMFER  Select the adjacent polyline segment  [Length=%{length} Angle=%{angle}]:",
                length = length,
                angle = angle
            ),
            ChamferStep::SecondPoly { .. } => t!(
                "CHAMFER  Select the adjacent polyline segment  [D1=%{d1} D2=%{d2}]:",
                d1 = d1,
                d2 = d2
            ),
            ChamferStep::Polyline if self.by_angle => t!(
                "CHAMFER  Select 2D polyline  [Length=%{length} Angle=%{angle}]:",
                length = length,
                angle = angle
            ),
            ChamferStep::Polyline => {
                t!("CHAMFER  Select 2D polyline  [D1=%{d1} D2=%{d2}]:", d1 = d1, d2 = d2)
            }
        }
        .into_owned()
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        use crate::command::CmdOption;

        match self.step {
            ChamferStep::First => {
                let mut opts = Vec::new();
                if self.made > 0 {
                    opts.push(CmdOption::new("Undo", "U"));
                }
                opts.push(CmdOption::new("Polyline", "P"));
                opts.push(CmdOption::new("Distance", "D"));
                opts.push(CmdOption::new("Angle", "A"));
                if !self.multiple {
                    opts.push(CmdOption::new("Multiple", "M"));
                }
                opts.push(if self.trim {
                    CmdOption::new("No trim", "N")
                } else {
                    CmdOption::new("Trim", "T")
                });
                opts
            }
            ChamferStep::Second { .. }
            | ChamferStep::SecondPoly { .. }
            | ChamferStep::Polyline => {
                vec![
                    CmdOption::new("Distance", "D"),
                    CmdOption::new("Angle", "A"),
                    if self.trim {
                        CmdOption::new("No trim", "N")
                    } else {
                        CmdOption::new("Trim", "T")
                    },
                ]
            }
            ChamferStep::WaitingForDist1
            | ChamferStep::WaitingForDist2
            | ChamferStep::WaitingForLength
            | ChamferStep::WaitingForAngle => vec![],
        }
    }

    fn wants_text_input(&self) -> bool {
        self.reads_value()
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        match self.step {
            ChamferStep::WaitingForDist1 | ChamferStep::WaitingForLength => {
                let by_length = matches!(self.step, ChamferStep::WaitingForLength);
                let t = text.trim();
                if !t.is_empty() {
                    let Some(v) = crate::entities::common::parse_typed_length(t) else {
                        return Some(CmdResult::ReportError(t!("Not a numeric value").into_owned()));
                    };
                    if v < 0.0 {
                        return Some(CmdResult::ReportError(
                            t!("Value must be positive.").into_owned(),
                        ));
                    }
                    if by_length {
                        self.length = v;
                    } else {
                        self.dist1 = v;
                        // The second distance offers the first as its default.
                        self.dist2 = self.dist1;
                    }
                }
                self.step = if by_length {
                    ChamferStep::WaitingForAngle
                } else {
                    ChamferStep::WaitingForDist2
                };
                Some(CmdResult::NeedPoint)
            }
            // Enter takes the value shown, which the last command may not
            // have kept: both go in together.
            ChamferStep::WaitingForDist2 => {
                let t = text.trim();
                let dist2 = if t.is_empty() {
                    self.dist2
                } else if let Some(v) = crate::entities::common::parse_typed_length(t) {
                    if v < 0.0 {
                        return Some(CmdResult::ReportError(
                            t!("Value must be positive.").into_owned(),
                        ));
                    }
                    v
                } else {
                    return Some(CmdResult::ReportError(t!("Not a numeric value").into_owned()));
                };
                self.set_distances(self.dist1, dist2);
                self.resume_after_dist();
                Some(CmdResult::NeedPoint)
            }
            ChamferStep::WaitingForAngle => {
                let t = text.trim();
                let angle = if t.is_empty() {
                    self.angle
                } else {
                    match crate::entities::common::parse_typed_angle(t) {
                        Some(v) if (0.0..std::f64::consts::PI).contains(&v) => v,
                        Some(_) => {
                            return Some(CmdResult::ReportError(
                                t!("The angle must be between 0 and 180 degrees.").into_owned(),
                            ))
                        }
                        None => {
                            return Some(CmdResult::ReportError(t!("Not a numeric value").into_owned()))
                        }
                    }
                };
                self.set_length_and_angle(self.length, angle);
                self.resume_after_dist();
                Some(CmdResult::NeedPoint)
            }
            ChamferStep::First
            | ChamferStep::Second { .. }
            | ChamferStep::SecondPoly { .. }
            | ChamferStep::Polyline => {
                let t = text.trim();
                let upper = t.to_uppercase();
                if matches!(upper.as_str(), "N" | "NOTRIM" | "NO TRIM" | "TRIM=FALSE") {
                    self.trim = false;
                    defaults::set_fillet_trim(false);
                    return Some(CmdResult::NeedPoint);
                }
                if matches!(upper.as_str(), "T" | "TRIM" | "TRIM=TRUE") {
                    self.trim = true;
                    defaults::set_fillet_trim(true);
                    return Some(CmdResult::NeedPoint);
                }
                if matches!(self.step, ChamferStep::First) {
                    match upper.as_str() {
                        "P" | "POLYLINE" => {
                            self.step = ChamferStep::Polyline;
                            return Some(CmdResult::NeedPoint);
                        }
                        "M" | "MULTIPLE" => {
                            self.multiple = true;
                            return Some(CmdResult::NeedPoint);
                        }
                        "U" | "UNDO" => return self.undo_last(),
                        _ => {}
                    }
                }
                if matches!(upper.as_str(), "A" | "ANGLE") {
                    self.enter_value_step(ChamferStep::WaitingForLength);
                    return Some(CmdResult::NeedPoint);
                }
                // "D" alone → enter sub-step to collect distances
                if matches!(upper.as_str(), "D" | "DISTANCE") {
                    self.enter_value_step(ChamferStep::WaitingForDist1);
                    return Some(CmdResult::NeedPoint);
                }
                // "D 5.0" or "D 5.0 3.0" inline shorthand
                if t.starts_with(['d', 'D']) {
                    let body = t[1..].trim();
                    let parts: Vec<f64> = body
                        .split_whitespace()
                        .filter_map(crate::entities::common::parse_typed_length)
                        .collect();
                    if !parts.is_empty() {
                        self.set_distances(parts[0], parts.get(1).copied().unwrap_or(parts[0]));
                        return Some(CmdResult::NeedPoint);
                    }
                    // "D" + invalid body → enter sub-step
                    self.enter_value_step(ChamferStep::WaitingForDist1);
                    return Some(CmdResult::NeedPoint);
                }
                None
            }
        }
    }

    fn on_undo_step(&mut self) -> Option<CmdResult> {
        self.undo_last()
    }

    fn needs_entity_pick(&self) -> bool {
        !self.reads_value()
    }

    fn on_entity_pick(&mut self, handle: Handle, pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        if let Some(result) = self.pick_on_side_plane(handle, pt) {
            return result;
        }
        let click = [pt.x, pt.y];

        match &self.step {
            ChamferStep::WaitingForDist1
            | ChamferStep::WaitingForDist2
            | ChamferStep::WaitingForLength
            | ChamferStep::WaitingForAngle => CmdResult::NeedPoint,
            ChamferStep::Polyline => {
                let picked_polyline = matches!(
                    self.entity_index.get(&self.all_entities, handle),
                    Some(EntityType::LwPolyline(_))
                );
                let result = match self.entity_index.get(&self.all_entities, handle) {
                    Some(EntityType::LwPolyline(poly)) => {
                        chamfer_entire_lwpolyline(poly, self.cut())
                    }
                    _ => None,
                };
                match result {
                    Some(poly) => self.commit(vec![(handle, vec![EntityType::LwPolyline(poly)])]),
                    None if picked_polyline && !self.cut().is_zero() => {
                        CmdResult::ReportError(t!("Distance is too large.").into_owned())
                    }
                    None if !picked_polyline => {
                        CmdResult::ReportError(t!("Select a 2D polyline.").into_owned())
                    }
                    None => CmdResult::NeedPoint,
                }
            }
            ChamferStep::First => {
                match self.entity_index.get(&self.all_entities, handle) {
                    Some(e @ (EntityType::Line(_) | EntityType::XLine(_) | EntityType::Ray(_))) => {
                        if let Some(l) = line_or_infinite(e) {
                            self.step = ChamferStep::Second {
                                h1: handle,
                                l1: l,
                                click1: pt,
                            };
                        }
                    }
                    Some(EntityType::LwPolyline(p)) => {
                        if !self.trim {
                            return CmdResult::ReportError(NO_TRIM_CHAMFER_LINES_ONLY.to_string());
                        }
                        if chamfer_segment(p, click).is_none() {
                            return CmdResult::NeedPoint;
                        }
                        self.step = ChamferStep::SecondPoly {
                            h1: handle,
                            poly: p.clone(),
                            click1: pt,
                        };
                    }
                    _ => {
                        return CmdResult::ReportError(
                            t!("Select a line or a 2D polyline.").into_owned(),
                        );
                    }
                }
                CmdResult::NeedPoint
            }
            ChamferStep::SecondPoly { h1, poly, click1 } => {
                // A no-trim chamfer cannot preserve a polyline corner as two
                // source entities; refuse rather than trimming implicitly.
                if !self.trim {
                    self.step = ChamferStep::First;
                    self.resume_pick = None;
                    return CmdResult::ReportError(NO_TRIM_CHAMFER_LINES_ONLY.to_string());
                }
                let h1 = *h1;
                let poly = poly.clone();
                let click1 = [click1.x, click1.y];
                if handle != h1 {
                    let Some(e2) = self.second_object(handle, click) else {
                        return CmdResult::ReportError(
                            t!("Select a line or a 2D polyline.").into_owned(),
                        );
                    };
                    let e1 = FilletEntity::from_lwpoly(&poly, h1, click1);
                    return self.commit_polyline_chamfer((h1, &e1, click1), (handle, &e2, click));
                }
                match chamfer_lwpoly_corner(&poly, click1, click, self.cut()) {
                    Some(new_poly) => self.commit(vec![(h1, vec![new_poly])]),
                    None => CmdResult::NeedPoint,
                }
            }
            ChamferStep::Second { h1, l1, click1 } => {
                let first = (*h1, l1.clone(), *click1);
                self.pick_second_line(first, handle, pt)
            }
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }
    fn on_enter(&mut self) -> CmdResult {
        // Enter at the distance prompts accepts its default.
        if self.input_kind().wants_text() {
            return self.on_text_input("").unwrap_or(CmdResult::NeedPoint);
        }
        CmdResult::Cancel
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn preview_extras(&self) -> Option<&dyn crate::command::PreviewExtras> {
        Some(self)
    }

    fn hover_entity(&self) -> Option<&dyn crate::command::HoverEntity> {
        Some(self)
    }

    fn hover_entity_mut(&mut self) -> Option<&mut dyn crate::command::HoverEntity> {
        Some(self)
    }

    fn commit_preferences(&self) -> Option<&dyn crate::command::CommitPreferences> {
        Some(self)
    }

    fn document_feedback_mut(&mut self) -> Option<&mut dyn crate::command::DocumentFeedback> {
        Some(self)
    }
}

impl crate::command::DocumentFeedback for ChamferCommand {
    fn on_document_undone(&mut self, document: &document::Document) {
        self.all_entities = document
            .entities()
            .map(crate::entities::curve::entity_with_lwpolyline_world_xy)
            .collect();
        self.entity_index = ModifyEntityIndex::build(&self.all_entities);
        self.step = ChamferStep::First;
        self.resume_pick = None;
    }
    fn on_entity_replaced(&mut self, _old: Handle, new_handles: &[Handle]) {
        take_handles(&mut self.all_entities, new_handles.iter().copied());
        self.entity_index = ModifyEntityIndex::build(&self.all_entities);
    }
    fn on_entities_committed(&mut self, entities: &[EntityType]) {
        take_handles(&mut self.all_entities, entities.iter().map(|e| e.common().handle));
        self.entity_index = ModifyEntityIndex::build(&self.all_entities);
    }
}

impl crate::command::CommitPreferences for ChamferCommand {
    fn preserve_commit_layer(&self) -> bool {
        // A no-trim chamfer is derived from the picked lines; keep it on their
        // layer instead of moving it to the current creation layer.
        true
    }

    fn preserve_commit_appearance(&self) -> bool {
        true
    }
}

impl crate::command::HoverEntity for ChamferCommand {
    fn on_hover_entity(&mut self, handle: Handle, pt: DVec3) -> Vec<WireModel> {
        let side = match &self.step {
            ChamferStep::First => self.on_side_plane(&[handle]),
            _ => self.second_on_side_plane(handle),
        };
        if let Some((frame, mut flat)) = side.flatten() {
            return frame.wires(flat.on_hover_entity(handle, frame.point(pt)));
        }
        let mut result = None;
        let mut wires = self.hover_preview(handle, pt, &mut result);
        // The first pick keeps a selection halo until the second one; the
        // candidate under the cursor gets the hover halo.
        let (h1, click1) = match &self.step {
            ChamferStep::Second { h1, click1, .. } => (*h1, [click1.x, click1.y]),
            ChamferStep::SecondPoly { h1, click1, .. } => (*h1, [click1.x, click1.y]),
            _ => return wires,
        };
        let candidate = match &self.step {
            ChamferStep::Second { h1, .. } if handle != *h1 => self
                .entity_index
                .get(&self.all_entities, handle)
                .filter(|e| !matches!(e, EntityType::LwPolyline(_))),
            ChamferStep::SecondPoly { h1, .. } if handle == *h1 => {
                self.entity_index.get(&self.all_entities, handle)
            }
            _ => None,
        };
        wires.extend(second_step_halos(
            "chamfer",
            CornerTool::Chamfer,
            (self.entity_index.get(&self.all_entities, h1), click1),
            (candidate, [pt.x, pt.y]),
            result.as_ref(),
        ));
        wires
    }
}

impl crate::command::PreviewExtras for ChamferCommand {
    /// The first pick's selection halo, kept until the second pick.
    fn persistent_preview_wires(&self) -> Vec<WireModel> {
        if let Some((h1, click1)) = self.first_pick() {
            if let Some((frame, mut flat)) = self.on_side_plane(&[h1]).flatten() {
                flat.on_entity_pick(h1, frame.point(click1));
                return frame.wires(flat.persistent_preview_wires());
            }
        }
        let (handle, click) = match &self.step {
            ChamferStep::Second { h1, click1, .. } => (*h1, [click1.x, click1.y]),
            ChamferStep::SecondPoly { h1, click1, .. } => (*h1, [click1.x, click1.y]),
            _ => return vec![],
        };
        pick_halo(
            self.entity_index.get(&self.all_entities, handle),
            click,
            CornerTool::Chamfer,
            "chamfer_first",
            WireModel::SELECTED,
        )
        .into_iter()
        .collect()
    }
}

impl ChamferCommand {
    /// The preview wires under the cursor; `result` receives what the second
    /// pick would leave when it trims or extends the objects.
    fn hover_preview(
        &mut self,
        handle: Handle,
        pt: DVec3,
        result: &mut Option<PickedResult>,
    ) -> Vec<WireModel> {
        if handle.is_null() {
            return vec![];
        }
        let click = [pt.x, pt.y];

        match &self.step {
            ChamferStep::WaitingForDist1
            | ChamferStep::WaitingForDist2
            | ChamferStep::WaitingForLength
            | ChamferStep::WaitingForAngle => vec![],
            ChamferStep::Polyline => match self.entity_index.get(&self.all_entities, handle) {
                Some(EntityType::LwPolyline(poly)) => {
                    chamfer_entire_lwpolyline(poly, self.cut())
                        .map(|poly| {
                            vec![result_wire("chamfer_polyline_preview", EntityType::LwPolyline(poly))]
                        })
                        .unwrap_or_default()
                }
                _ => vec![],
            },
            ChamferStep::First => pick_halo(
                self.entity_index.get(&self.all_entities, handle),
                click,
                CornerTool::Chamfer,
                "chamfer_hover",
                WireModel::hover(),
            )
            .into_iter()
            .collect(),
            ChamferStep::Second { h1, l1, click1 } => {
                if handle == *h1 {
                    return vec![];
                }
                let l1 = l1.clone();
                let click1 = *click1;
                let l2 = self
                    .entity_index
                    .get(&self.all_entities, handle)
                    .and_then(line_or_infinite);
                if let Some(l2) = l2 {
                    if let Some((new_l1, new_l2, cline)) =
                        compute_chamfer(&l1, click1, &l2, pt, self.cut())
                    {
                        if self.trim {
                            *result = Some(PickedResult {
                                first: new_l1.clone(),
                                second: new_l2.clone(),
                                connector: cline.clone(),
                            });
                        }
                        let cut = cline.map(|line| result_wire("chamfer_line", line));
                        if !self.trim {
                            return cut.into_iter().collect();
                        }
                        let first = self.entity_index.get(&self.all_entities, *h1);
                        let second = self.entity_index.get(&self.all_entities, handle);
                        let mut wires = vec![
                            result_wire("chamfer_l1", restore_infinite(first, new_l1)),
                            result_wire("chamfer_l2", restore_infinite(second, new_l2)),
                        ];
                        wires.extend(cut);
                        return wires;
                    }
                } else if let Some(e2) = self.second_object(handle, click).filter(|_| self.trim) {
                    let e1 = FilletEntity::Line(l1);
                    let click1 = [click1.x, click1.y];
                    return self.preview_polyline_chamfer(
                        (*h1, &e1, click1),
                        (handle, &e2, click),
                        result,
                    );
                }
                vec![]
            }
            ChamferStep::SecondPoly { h1, poly, click1 } => {
                if !self.trim {
                    return vec![];
                }
                let click1 = [click1.x, click1.y];
                if handle != *h1 {
                    let Some(e2) = self.second_object(handle, click) else {
                        return vec![];
                    };
                    let e1 = FilletEntity::from_lwpoly(poly, *h1, click1);
                    return self.preview_polyline_chamfer(
                        (*h1, &e1, click1),
                        (handle, &e2, click),
                        result,
                    );
                }
                if let Some(new_poly) =
                    chamfer_lwpoly_corner(poly, click1, click, self.cut())
                {
                    return vec![result_wire("chamfer_poly", new_poly)];
                }
                vec![]
            }
        }
    }
}

impl crate::command::DynamicInput for ChamferCommand {
    fn dyn_field(&self) -> crate::command::DynField {
        if self.reads_value() {
            crate::command::DynField::Scalar
        } else {
            crate::command::DynField::Point
        }
    }
}
