//! Where a line touches a curve near the cursor.

use super::*;

/// Where the tangent touches, how far the cursor is from the curve (px²), and
/// whether the point was computed from the rubber-band base.
struct Contact {
    at: DVec3,
    d2: f32,
    exact: bool,
}

impl SnapView {
    /// The screen distance² from the cursor to a wire's drawn segments.
    fn wire_distance2(&self, wire: &WireModel) -> f32 {
        let view = self;
        wire.points
            .windows(2)
            .enumerate()
            .filter_map(|(index, _)| {
                let a = wp_f64(wire, index);
                let b = wp_f64(wire, index + 1);
                (a.is_finite() && b.is_finite()).then(|| {
                    dist2_to_segment(
                        view.cursor_screen,
                        view.screen(a),
                        view.screen(b),
                    )
                })
            })
            .fold(f32::INFINITY, f32::min)
    }

    /// Of the points where a tangent from `from` touches, the one nearest the
    /// cursor: `None` when no straight line from there touches the curve.
    /// Without a base point it is `hovered`.
    fn touching<I: IntoIterator<Item = DVec3>>(
        &self,
        from: Option<DVec3>,
        tangent_points: impl FnOnce(DVec3) -> I,
        hovered: impl FnOnce() -> DVec3,
    ) -> Option<(DVec3, bool)> {
        match from {
            Some(from) => self.nearest(tangent_points(from)).map(|at| (at, true)),
            None => Some((hovered(), false)),
        }
    }

    /// The drawn point of a wire nearest the cursor.
    pub(in crate::snap) fn wire_point(&self, wire: &WireModel) -> Option<DVec3> {
        self.nearest(
            (0..wire.points.len())
                .map(|index| wp_f64(wire, index))
                .filter(|point| point.is_finite()),
        )
    }

    fn contact(&self, tg: &TangentGeom, wire: &WireModel, from: Option<DVec3>) -> Option<Contact> {
        let (at, exact) = match tg {
            // Touched anywhere along it: `line_contact`.
            TangentGeom::Line { .. } => return None,
            TangentGeom::Circle { center, radius } => {
                return self.circle_contact(Vec3::from(*center), *radius, from);
            }
            TangentGeom::Arc {
                center,
                axis_x,
                axis_y,
                radius,
                start_angle,
                end_angle,
            } => self.touching(
                from,
                |from| {
                    arc_tangent_points(
                        from,
                        *center,
                        *axis_x,
                        *axis_y,
                        *radius,
                        *start_angle,
                        *end_angle,
                    )
                },
                || self.wire_point(wire).unwrap_or_else(|| DVec3::from_array(*center)),
            )?,
            TangentGeom::PlanarCircle {
                center,
                axis_x,
                axis_y,
                radius,
            } => self.touching(
                from,
                |from| planar_circle_tangent_points(from, *center, *axis_x, *axis_y, *radius),
                || self.wire_point(wire).unwrap_or(DVec3::from_array(*center)),
            )?,
            TangentGeom::PlanarEllipse {
                center,
                major_axis,
                normal,
                minor_axis_ratio,
                start_param,
                end_param,
            } => {
                let c = DVec3::from_array(*center);
                let u_vec = DVec3::from_array(*major_axis);
                let a = u_vec.length();
                if a.is_nan() || a <= 1e-9 {
                    return Some(Contact { at: c, d2: f32::INFINITY, exact: false });
                }
                let n_hat = DVec3::from_array(*normal).normalize_or_zero();
                let (at, exact) = self.touching(
                    from,
                    |from| {
                        planar_ellipse_tangent_points(
                            from,
                            c,
                            u_vec,
                            n_hat,
                            *minor_axis_ratio,
                            *start_param,
                            *end_param,
                        )
                    },
                    || {
                        let span = (*start_param, *end_param);
                        self.ellipse_point(c, u_vec, n_hat, *minor_axis_ratio, span)
                    },
                )?;
                if wire.points.len() < 2 {
                    return Some(Contact {
                        at,
                        d2: dist2(self.screen(at), self.cursor_screen),
                        exact,
                    });
                }
                (at, exact)
            }
        };
        Some(Contact { at, d2: self.wire_distance2(wire), exact })
    }

    fn circle_contact(&self, cv: Vec3, r: f32, from: Option<DVec3>) -> Option<Contact> {
        let view = self;
        let sc = view.screen(cv.as_dvec3());
        let rim = view.screen(DVec3::new((cv.x + r) as f64, cv.y as f64, cv.z as f64));
        let sr = dist2(sc, rim).sqrt();
        let dc = dist2(view.cursor_screen, sc).sqrt();
        let edge_d = (dc - sr).abs();
        let w = if let Some(from) = from {
            // From-point lies inside or on the circle: no
            // straight-line tangent exists (do not snap like Nearest).
            let (t0, t1) = circle_tangent_points(from.as_vec3(), cv, r)?;
            let s0 = view.screen(t0.as_dvec3());
            let s1 = view.screen(t1.as_dvec3());
            if dist2(s0, view.cursor_screen) <= dist2(s1, view.cursor_screen) {
                t0
            } else {
                t1
            }
        } else {
            let dx = view.cursor_screen.x - sc.x;
            let dy = view.cursor_screen.y - sc.y;
            let dl = (dx * dx + dy * dy).sqrt();
            let (nx, ny) = if dl > 1e-6 {
                (dx / dl, -dy / dl)
            } else {
                (1.0, 0.0)
            };
            Vec3::new(cv.x + r * nx, cv.y + r * ny, cv.z)
        };
        Some(Contact { at: w.as_dvec3(), d2: edge_d * edge_d, exact: from.is_some() })
    }

    /// The point of an ellipse, or of the arc of it between `span`, nearest the
    /// cursor.
    fn ellipse_point(
        &self,
        c: DVec3,
        u_vec: DVec3,
        n_hat: DVec3,
        minor_axis_ratio: f64,
        span: (f64, f64),
    ) -> DVec3 {
        let view = self;
        let a = u_vec.length();
        let u_hat = u_vec / a;
        let v_hat = n_hat.cross(u_hat).normalize_or_zero();
        let b = (a * minor_axis_ratio).max(1e-9);
        let d_vec = view.cursor_world - c;
        let u_proj = d_vec.dot(u_hat);
        let v_proj = d_vec.dot(v_hat);
        let t_radial = (v_proj / b).atan2(u_proj / a);
        let mut t = t_radial;
        let a2_b2 = a * a - b * b;
        for _ in 0..4 {
            let (st, ct) = t.sin_cos();
            let g = 0.5 * a2_b2 * (2.0 * t).sin() - a * u_proj * st
                + b * v_proj * ct;
            let gp = a2_b2 * (2.0 * t).cos()
                - a * u_proj * ct
                - b * v_proj * st;
            if gp >= -1e-12 {
                break;
            }
            let step = g / gp;
            t -= step;
            if step.abs() < 1e-10 {
                break;
            }
        }
        let radial_pt =
            c + u_hat * (a * t_radial.cos()) + v_hat * (b * t_radial.sin());
        let refined_pt =
            c + u_hat * (a * t.cos()) + v_hat * (b * t.sin());
        let t_best = if (refined_pt - view.cursor_world).length_squared()
            <= (radial_pt - view.cursor_world).length_squared()
        {
            t
        } else {
            t_radial
        };

        let (start_param, end_param) = span;
        if is_ellipse_param_on_arc(t_best, start_param, end_param) {
            c + u_hat * (a * t_best.cos()) + v_hat * (b * t_best.sin())
        } else {
            let p_start = c
                + u_hat * (a * start_param.cos())
                + v_hat * (b * start_param.sin());
            let p_end = c
                + u_hat * (a * end_param.cos())
                + v_hat * (b * end_param.sin());
            let sa = view.screen(p_start);
            let sb = view.screen(p_end);
            if dist2(sa, view.cursor_screen) <= dist2(sb, view.cursor_screen) {
                p_start
            } else {
                p_end
            }
        }
    }

    fn line_contact(&self, (lp1, lp2): (DVec3, DVec3)) -> Contact {
        let view = self;
        let sp0 = view.screen(lp1);
        let sp1 = view.screen(lp2);
        let d2 = dist2_to_segment(view.cursor_screen, sp0, sp1);
        let t = t_on_segment(view.cursor_screen, sp0, sp1) as f64;
        let w = lp1 + t * (lp2 - lp1);
        Contact { at: w, d2, exact: false }
    }
}

/// The entity geometry a tangent snap reports.
fn tangent_object(tg: &TangentGeom, wire: &WireModel) -> TangentObject {
    match tg {
        TangentGeom::Line { p1, p2 } => {
            let mut cursor = 0usize;
            let (lp1, lp2) =
                tangent_line_endpoints(wire, *p1, *p2, &mut cursor);
            TangentObject::Line { p1: lp1, p2: lp2 }
        }
        TangentGeom::Circle { center, radius } => TangentObject::Circle {
            center: glam::DVec3::new(
                center[0] as f64,
                center[1] as f64,
                center[2] as f64,
            ),
            radius: *radius as f64,
        },
        TangentGeom::Arc {
            center,
            axis_x,
            axis_y,
            radius,
            start_angle,
            end_angle,
        } => TangentObject::Arc {
            center: glam::DVec3::from_array(*center),
            axis_x: glam::DVec3::from_array(*axis_x),
            axis_y: glam::DVec3::from_array(*axis_y),
            radius: *radius,
            start_angle: *start_angle,
            end_angle: *end_angle,
        },
        TangentGeom::PlanarCircle { center, radius, .. } => {
            TangentObject::Circle {
                center: glam::DVec3::from_array(*center),
                radius: *radius,
            }
        }
        TangentGeom::PlanarEllipse {
            center,
            major_axis,
            normal,
            minor_axis_ratio,
            start_param,
            end_param,
        } => {
            let span = (*end_param - *start_param).abs();
            if span < 1e-9 || span >= std::f64::consts::TAU - 1e-9 {
                TangentObject::Ellipse {
                    center: glam::DVec3::from_array(*center),
                    major_axis: glam::DVec3::from_array(*major_axis),
                    normal: glam::DVec3::from_array(*normal),
                    minor_axis_ratio: *minor_axis_ratio,
                }
            } else {
                TangentObject::EllipseArc {
                    center: glam::DVec3::from_array(*center),
                    major_axis: glam::DVec3::from_array(*major_axis),
                    normal: glam::DVec3::from_array(*normal),
                    minor_axis_ratio: *minor_axis_ratio,
                    start_param: *start_param,
                    end_param: *end_param,
                }
            }
        }
    }
}

impl SnapPick<'_> {
    /// Operates directly on tangent_geoms geometry — independent of the
    /// wire.points rendering structure so polyline segments work correctly.
    pub(super) fn tangents<W: WireSource + ?Sized>(&mut self, near: &Nearby<'_, W>) {
        // Commands that accept tangent-to-lines (`ARC`, `ARC_3P`,
        // `ARC_CONT`, `CIRCLE_2P`, `CIRCLE_3P`) solve curved tangency
        // from the picked object and cursor-side hint rather than drawing
        // a straight line from `from_point`. Jumping `world_pt` to the
        // straight-line tangent point from `from_point` places the snap
        // marker on the wrong side of circles/ellipses and makes hover
        // preview (`pulling_snap` -> cursor) disagree with click
        // (`snap_hit.world` -> straight-line tangent).
        let line_tan_from = if self.snapper.tangent_lines {
            None
        } else {
            self.snapper.from_point
        };
        if near.unindexed {
            for wire in near.in_range.iter() {
                self.tangents_of(wire, line_tan_from);
            }
        } else {
            for wire in near.wires.iter() {
                if near.wire_in_range(wire) {
                    self.tangents_of(wire, line_tan_from);
                }
            }
        }
    }

    fn tangents_of(&mut self, wire: &WireModel, from: Option<DVec3>) {
        let view = self.view;
        let mut line_cursor = 0usize;
        let implicit = wire.implicit_line_tangent();
        for tg in wire.tangent_geoms.iter().chain(implicit.iter()) {
            let contact = if let TangentGeom::Line { p1, p2 } = tg {
                let ends = tangent_line_endpoints(wire, *p1, *p2, &mut line_cursor);
                self.snapper.tangent_lines.then(|| view.line_contact(ends))
            } else {
                view.contact(tg, wire, from)
            };
            let Some(Contact { at: world_pt, mut d2, exact }) = contact else {
                continue;
            };
            let screen_pt = view.screen(world_pt);
            // Near the computed tangent point it is a point snap like
            // the others, so the rim-hover Center no longer masks it.
            let point_d2 = dist2(screen_pt, view.cursor_screen);
            let tier = if exact && point_d2 < self.radius2 {
                d2 = point_d2;
                0
            } else {
                snap_tier(SnapType::Tangent)
            };
            let rank = (tier, d2, snap_priority(SnapType::Tangent));
            if self.wins(world_pt, screen_pt, SnapType::Tangent, rank) {
                let hit =
                    plain_hit(world_pt, screen_pt, SnapType::Tangent, wire_source(wire), None);
                self.take(
                    SnapResult { tangent_obj: Some(tangent_object(tg, wire)), ..hit },
                    rank,
                );
            }
        }
    }
}
