//! What the object under the cursor offers beyond the points in the aperture.

use super::*;

/// The straight pieces of a wire: a LINE, or the straight
/// spans of a polyline (never the chords of its arcs).
fn straight_pieces(wire: &WireModel) -> Vec<(DVec3, DVec3)> {
    if wire.tangent_geoms.is_empty() {
        if wire.points.len() == 2 {
            vec![(wp_f64(wire, 0), wp_f64(wire, 1))]
        } else {
            Vec::new()
        }
    } else {
        let mut cursor = 0usize;
        wire.tangent_geoms
            .iter()
            .filter_map(|geom| match geom {
                TangentGeom::Line { p1, p2 } => {
                    Some(tangent_line_endpoints(wire, *p1, *p2, &mut cursor))
                }
                _ => None,
            })
            .collect()
    }
}

impl SnapPick<'_> {
    /// Center via curve proximity.
    ///
    /// A circle/arc/ellipse's centre is offset from its curve — for an arc
    /// it usually sits in empty space well off the geometry — so gating the
    /// Center snap purely on the cursor's distance to the centre *point*
    /// (the pre-baked pass above) means hovering the curve, the natural
    /// gesture, never offers it. Mirror running-osnap behaviour: when the
    /// cursor is near such a curve, offer its centre, ranked by how close
    /// the cursor is to the curve. Runs here, after `try_pt`'s borrow ends,
    /// so it can update the candidate state directly. (#152)
    pub(super) fn hovered_centres<W: WireSource + ?Sized>(&mut self, near: &Nearby<'_, W>) {
        let view = self.view;
        let wires = near.wires;
        // A polyline drawn piece by piece keeps its arc centres on one of
        // its wires: the one with the same name that carries them.
        let carries = |w: &WireModel| {
            w.snap_pts
                .iter()
                .any(|(_, hint)| matches!(hint, SnapHint::ArcCenter))
        };
        // First carrier per name, gathered once: looking it up by scanning
        // every candidate for every segment was quadratic, and all wires
        // of one block copy share a name (#1891).
        let mut carriers: HashMap<&str, &WireModel> = HashMap::default();
        for wire in wires.iter() {
            if !wire.name.is_empty() && carries(wire) {
                carriers.entry(wire.name.as_str()).or_insert(wire);
            }
        }
        let arc_centre = |wire: &WireModel, on: (DVec3, DVec3)| -> Option<DVec3> {
            if carries(wire) {
                return arc_segment_center(wire, on);
            }
            arc_segment_center(carriers.get(wire.name.as_str())?, on)
        };
        let has_centre = |wire: &WireModel| {
            wire.snap_pts
                .iter()
                .any(|(_, hint)| matches!(hint, SnapHint::Center))
                || carries(wire)
                || carriers.contains_key(wire.name.as_str())
        };
        // `on`: the piece of the wire under the cursor, which picks out
        // the arc segment of a polyline whose centre is offered.
        let mut offer = |wire: &WireModel, curve_d2: f32, on: Option<(DVec3, DVec3)>| {
            let Some(center) = wire
                .snap_pts
                .iter()
                .find(|(_, hint)| matches!(hint, SnapHint::Center))
                .map(|&(c, _)| c)
                .or_else(|| arc_centre(wire, on?))
            else {
                return;
            };
            let screen = view.screen(center);
            // Rim-hover Center: the cursor is on the CURVE, not near the
            // centre, so its distance metric (curve_d2 ≈ 0 anywhere on the
            // rim) must not compete inside the discrete tier — it would
            // mask the circle's own Quadrants at every rim position
            // (#420). Tier 1 sits below every discrete point snap and
            // above the continuous ones; the pre-baked Center point (true
            // cursor-to-centre distance) stays in tier 0.
            let rank = (1u8, curve_d2, snap_priority(SnapType::Center));
            if self.wins(center, screen, SnapType::Center, rank) {
                self.take(
                    plain_hit(center, screen, SnapType::Center, wire_source(wire), None),
                    rank,
                );
            }
        };
        if let Some(segments) = &near.segments {
            let mut distances: HashMap<u32, (f32, (DVec3, DVec3))> = HashMap::default();
            for segment in segments {
                let Some(wire) = wires.source_wire(segment.wire) else {
                    continue;
                };
                if !has_centre(wire) {
                    continue;
                }
                let nearest = nearest_on_segment(view.cursor_world, segment.a, segment.b);
                let distance = dist2(
                    view.screen(nearest),
                    view.cursor_screen,
                );
                let piece = (segment.a, segment.b);
                distances
                    .entry(segment.wire)
                    .and_modify(|best| {
                        if distance < best.0 {
                            *best = (distance, piece);
                        }
                    })
                    .or_insert((distance, piece));
            }
            for (wire_idx, (distance, piece)) in distances {
                if let Some(wire) = wires.source_wire(wire_idx) {
                    offer(wire, distance, Some(piece));
                }
            }
        } else {
            for wire in near.in_range.iter() {
                let mut curve_d2 = f32::INFINITY;
                let mut piece = None;
                for index in 0..wire.points.len().saturating_sub(1) {
                    let (a, b) = (wp_f64(wire, index), wp_f64(wire, index + 1));
                    let nearest = nearest_on_segment(view.cursor_world, a, b);
                    let distance = dist2(
                        view.screen(nearest),
                        view.cursor_screen,
                    );
                    if distance < curve_d2 {
                        curve_d2 = distance;
                        piece = Some((a, b));
                    }
                }
                offer(wire, curve_d2, piece);
            }
        }
    }

    /// Perpendicular to a line whose foot from the base lies past its ends:
    /// hovering the line offers the foot on its extension, the way a hovered
    /// circle offers its centre, so a line can be drawn square to one it
    /// never reaches (#4878). Feet on the line itself come from the pass
    /// above; with Nearest on, the point under the cursor stands.
    pub(super) fn extended_feet<W: WireSource + ?Sized>(
        &mut self,
        near: &Nearby<'_, W>,
        base: DVec3,
    ) {
        let view = self.view;
        let wires = near.wires;
        let mut hovered: Vec<&WireModel> = match &near.segments {
            Some(segments) => {
                let mut seen: Vec<u32> = Vec::new();
                segments
                    .iter()
                    .filter(|segment| {
                        !seen.contains(&segment.wire) && {
                            seen.push(segment.wire);
                            true
                        }
                    })
                    .filter_map(|segment| wires.source_wire(segment.wire))
                    .collect()
            }
            None => near.in_range.iter().collect(),
        };
        hovered.retain(|wire| !wire.is_node_marker() && !wire.is_display_only());
        for wire in hovered {
            let Some((curve_d2, (a, b))) = straight_pieces(wire)
                .into_iter()
                .map(|(a, b)| {
                    let on = nearest_on_segment(view.cursor_world, a, b);
                    (dist2(view.screen(on), view.cursor_screen), (a, b))
                })
                .min_by(|x, y| x.0.total_cmp(&y.0))
            else {
                continue;
            };
            let d = b - a;
            let len2 = d.x * d.x + d.y * d.y;
            if curve_d2.partial_cmp(&self.radius2) != Some(std::cmp::Ordering::Less)
                || len2 < 1e-12
            {
                continue;
            }
            let t = ((base.x - a.x) * d.x + (base.y - a.y) * d.y) / len2;
            if (0.0..=1.0).contains(&t) {
                continue;
            }
            let foot = a + d * t;
            let screen = view.screen(foot);
            let rank = (1u8, curve_d2, snap_priority(SnapType::Perpendicular));
            if self.wins(foot, screen, SnapType::Perpendicular, rank) {
                self.take(
                    plain_hit(foot, screen, SnapType::Perpendicular, wire_source(wire), None),
                    rank,
                );
            }
        }
    }

    /// Nothing caught in the aperture: the object under the cursor offers
    /// its nearest enabled discrete point, so an endpoint or a midpoint
    /// need not be hunted for (#1914). With Nearest on, the point on the
    /// curve is always nearer and stands.
    pub(super) fn hovered_object<W: WireSource + ?Sized>(&mut self, near: &Nearby<'_, W>) {
        let Self { snapper, view, .. } = *self;
        let wires = near.wires;
        let reach = snapper.hover_reach_px();
        let near_cursor = |a: DVec3, b: DVec3| {
            let foot = nearest_on_segment(view.cursor_world, a, b);
            dist2(view.screen(foot), view.cursor_screen) < reach * reach
        };
        let mut hovered: Vec<&WireModel> = Vec::new();
        if let Some(segments) = &near.segments {
            for segment in segments {
                let Some(wire) = wires.source_wire(segment.wire) else {
                    continue;
                };
                if !hovered.iter().any(|known| std::ptr::eq(*known, wire))
                    && near_cursor(segment.a, segment.b)
                {
                    hovered.push(wire);
                }
            }
        } else {
            hovered.extend(near.in_range.iter().filter(|wire| {
                (0..wire.points.len().saturating_sub(1))
                    .any(|i| near_cursor(wp_f64(wire, i), wp_f64(wire, i + 1)))
            }));
        }
        let mut nearest: Option<(f32, SnapResult)> = None;
        // A polyline offers the points of the segment under the cursor,
        // not a vertex of another segment that happens to sit nearer
        // (#3834); a wire with no straight segment under the cursor (an
        // arc piece, a curve) offers all of its points. Once Shift+Tab
        // has stepped past those, the object's other points follow.
        for restrict in [true, false] {
            for &wire in &hovered {
                let pieces: Vec<(Point, Point)> = wire
                    .key_vertices
                    .windows(2)
                    .map(|pair| (DVec3::from_array(pair[0]), DVec3::from_array(pair[1])))
                    .filter(|&(a, b)| near_cursor(a, b))
                    .map(|(a, b)| {
                        (
                            view.screen(a),
                            view.screen(b),
                        )
                    })
                    .collect();
                snapper.for_each_discrete_feature(
                    std::slice::from_ref(wire),
                    || std::iter::once(wire),
                    |world, snap_type, source| {
                        let screen = view.screen(world);
                        let d2 = dist2(screen, view.cursor_screen);
                        let on_piece = !restrict
                            || pieces.is_empty()
                            || pieces
                                .iter()
                                .any(|&(a, b)| dist2_to_segment(screen, a, b) <= 1.0);
                        if on_piece
                            && self.in_bounds(screen)
                            && !snapper.skipped_in_cycle(world, snap_type)
                            && nearest.as_ref().is_none_or(|(n, _)| d2 < *n)
                        {
                            nearest =
                                Some((d2, plain_hit(world, screen, snap_type, source, None)));
                        }
                    },
                );
            }
            if nearest.is_some() {
                break;
            }
        }
        if let Some((_, found)) = nearest {
            self.best = Some(found);
        }
    }

    /// Deferred TAN/PER: only with no drawing base yet.
    /// The point under the cursor is provisional: LINE resolves the real
    /// contact point once the other end is known.
    pub(super) fn deferred<W: WireSource + ?Sized>(&mut self, near: &Nearby<'_, W>) {
        let Self { snapper, view, .. } = *self;
        let wires = near.wires;
        let deferred_wires: Box<dyn Iterator<Item = &WireModel>> = if near.unindexed {
            Box::new(near.in_range.iter())
        } else {
            Box::new(wires.iter().filter(|w| near.wire_in_range(w)))
        };
        for wire in deferred_wires {
            let implicit = wire.implicit_line_tangent();
            let mut vertex_cursor = 0;
            let mut curved_hint = None;
            for tg in wire.tangent_geoms.iter().chain(implicit.iter()) {
                if matches!(tg, TangentGeom::Line { .. })
                    && !(snapper.deferred_perpendicular && snapper.is_on(SnapType::Perpendicular))
                {
                    continue;
                }
                let Some((curve, at)) =
                    deferred_curve_at(tg, wire, &view, &mut vertex_cursor, &mut curved_hint)
                else {
                    continue;
                };
                for (mode, kind) in [
                    (DeferredMode::Tangent, SnapType::Tangent),
                    (DeferredMode::Perpendicular, SnapType::Perpendicular),
                ] {
                    let offered = match mode {
                        DeferredMode::Tangent => snapper.deferred_tangent,
                        DeferredMode::Perpendicular => snapper.deferred_perpendicular,
                    };
                    if !offered
                        || !snapper.is_on(kind)
                        || (mode == DeferredMode::Tangent
                            && matches!(curve, DeferredCurve::Line { .. }))
                    {
                        continue;
                    }
                    let screen = view.screen(at);
                    let d2 = dist2(screen, view.cursor_screen);
                    let (tier, sub) = (
                        snap_tier(SnapType::Nearest),
                        snap_priority(SnapType::Parallel),
                    );
                    let rank = (tier, d2, sub);
                    if self.wins(at, screen, kind, rank) {
                        let hit = plain_hit(at, screen, kind, wire_source(wire), None);
                        self.take(
                            SnapResult {
                                tangent_obj: if mode == DeferredMode::Tangent {
                                    deferred::tangent_object_from_curve(&curve, at)
                                } else {
                                    None
                                },
                                deferred: Some(DeferredPick { mode, curve, at }),
                                ..hit
                            },
                            rank,
                        );
                    }
                }
            }
        }
    }
}
