// Dimension grips and text-position capture/restore.

use super::*;

#[test]
fn imported_automatic_text_follows_the_edited_span() {
    use document::types::Vector3;
    let mut line = DimensionLinear::new(Vector3::ZERO, Vector3::new(100., 0., 0.));
    line.definition_point = Vector3::new(100., 20., 0.);
    line.base.text_middle_point = Vector3::new(50., 20., 0.);
    line.base.text_user_positioned = false;
    let mut dim = Dimension::Linear(line);
    dim.apply_grip(1, GripApply::Translate(DVec3::X * 100.));
    let text = dim.grips().into_iter().find(|g| g.id == 3).unwrap();
    assert!((text.world.x - 100.).abs() < 1e-8);
}

#[derive(Clone, Copy)]
pub struct DimTextRelativePosition {
    pub along_fraction: f64,
    pub perpendicular_offset: f64,
    pub z_offset: f64,
}

pub fn capture_dim_text_relative_position(
    dim: &Dimension,
) -> Option<DimTextRelativePosition> {
    if let Some((local, _)) = dimension_in_ocs(dim) {
        return capture_dim_text_relative_position(&local);
    }
    let base = dim.base();

    // Auto-positioned text is recomputed by the renderer from DIMSTYLE.
    // Only an explicitly moved text point needs to follow a grip deformation.
    if !base.text_user_positioned {
        return None;
    }

    let text = base.text_middle_point;
    if text.x * text.x + text.y * text.y + text.z * text.z <= 1e-16 {
        return None;
    }

    let (first, second, defpt, ax, ay) = match dim {
        Dimension::Linear(d) => (
            d.first_point,
            d.second_point,
            d.definition_point,
            d.rotation.cos(),
            d.rotation.sin(),
        ),
        Dimension::Aligned(d) => {
            let dx = d.second_point.x - d.first_point.x;
            let dy = d.second_point.y - d.first_point.y;
            let len = (dx * dx + dy * dy).sqrt();
            if len <= 1e-12 {
                return None;
            }

            (
                d.first_point,
                d.second_point,
                d.definition_point,
                dx / len,
                dy / len,
            )
        }
        Dimension::Diameter(d) => {
            let dx = d.definition_point.x - d.angle_vertex.x;
            let dy = d.definition_point.y - d.angle_vertex.y;
            let len = (dx * dx + dy * dy).sqrt();

            if len <= 1e-12 {
                return None;
            }

            (
                d.angle_vertex,
                d.definition_point,
                d.angle_vertex,
                dx / len,
                dy / len,
            )
        }
        _ => return None,
    };

    let px = -ay;
    let py = ax;

    let t1 = (first.x - defpt.x) * ax + (first.y - defpt.y) * ay;
    let t2 = (second.x - defpt.x) * ax + (second.y - defpt.y) * ay;
    let text_t = (text.x - defpt.x) * ax + (text.y - defpt.y) * ay;

    let span = t2 - t1;
    let along_fraction = if span.abs() > 1e-12 {
        (text_t - t1) / span
    } else {
        0.5
    };

    let along = t1 + span * along_fraction;
    let line_x = defpt.x + ax * along;
    let line_y = defpt.y + ay * along;

    let perpendicular_offset = (text.x - line_x) * px + (text.y - line_y) * py;

    Some(DimTextRelativePosition {
        along_fraction,
        perpendicular_offset,
        z_offset: text.z - defpt.z,
    })
}

pub fn restore_dim_text_relative_position(
    dim: &mut Dimension,
    saved: DimTextRelativePosition,
) {
    if let Some((mut local, normal)) = dimension_in_ocs(dim) {
        restore_dim_text_relative_position(&mut local, saved);
        dim.base_mut().text_middle_point =
            point_from_dimension_ocs(local.base().text_middle_point, normal);
        return;
    }
    let (first, second, defpt, ax, ay) = match dim {
        Dimension::Linear(d) => (
            d.first_point,
            d.second_point,
            d.definition_point,
            d.rotation.cos(),
            d.rotation.sin(),
        ),
        Dimension::Aligned(d) => {
            let dx = d.second_point.x - d.first_point.x;
            let dy = d.second_point.y - d.first_point.y;
            let len = (dx * dx + dy * dy).sqrt();
            if len <= 1e-12 {
                return;
            }

            (
                d.first_point,
                d.second_point,
                d.definition_point,
                dx / len,
                dy / len,
            )
        }
        Dimension::Diameter(d) => {
            let dx = d.definition_point.x - d.angle_vertex.x;
            let dy = d.definition_point.y - d.angle_vertex.y;
            let len = (dx * dx + dy * dy).sqrt();

            if len <= 1e-12 {
                return;
            }

            (
                d.angle_vertex,
                d.definition_point,
                d.angle_vertex,
                dx / len,
                dy / len,
            )
        }
        _ => return,
    };

    let px = -ay;
    let py = ax;

    let t1 = (first.x - defpt.x) * ax + (first.y - defpt.y) * ay;
    let t2 = (second.x - defpt.x) * ax + (second.y - defpt.y) * ay;

    let along = t1 + (t2 - t1) * saved.along_fraction;

    let base = dim.base_mut();
    base.text_middle_point = Vector3::new(
        defpt.x + ax * along + px * saved.perpendicular_offset,
        defpt.y + ay * along + py * saved.perpendicular_offset,
        defpt.z + saved.z_offset,
    );
}

/// The grip on a dimension's text.
pub fn dimension_text_grip_id(dim: &Dimension) -> usize {
    match dim {
        Dimension::Linear(_) | Dimension::Aligned(_) => 3,
        Dimension::Radius(_) | Dimension::Diameter(_) => 2,
        Dimension::Angular2Ln(_) => 5,
        Dimension::Angular3Pt(_) => 4,
        Dimension::Ordinate(_) => 2,
        Dimension::Arc(d) => {
            if d.has_leader {
                6
            } else {
                4
            }
        }
        Dimension::LargeRadial(_) => 4,
    }
}

pub fn dimension_line_grip_position(dim: &Dimension) -> Option<DVec3> {
    match dim {
        Dimension::Angular2Ln(d) => return Some(dv3(&d.dimension_arc)),
        Dimension::Angular3Pt(d) => return Some(dv3(&d.definition_point)),
        Dimension::Arc(d) => return Some(dv3(&d.definition_point)),
        _ => {}
    }
    dimension_line_endpoints(dim).map(|(first, second)| (first + second) * 0.5)
}

pub fn dimension_line_endpoints(dim: &Dimension) -> Option<(DVec3, DVec3)> {
    if let Some((local, normal)) = dimension_in_ocs(dim) {
        let world = |point: DVec3| {
            dv3(&point_from_dimension_ocs(Vector3::new(point.x, point.y, point.z), normal))
        };
        return dimension_line_endpoints(&local).map(|(first, second)| (world(first), world(second)));
    }
    let (first, second, defpt, ax, ay) = match dim {
        Dimension::Linear(d) => (
            d.first_point,
            d.second_point,
            d.definition_point,
            d.rotation.cos(),
            d.rotation.sin(),
        ),
        Dimension::Aligned(d) => {
            let dx = d.second_point.x - d.first_point.x;
            let dy = d.second_point.y - d.first_point.y;
            let len = (dx * dx + dy * dy).sqrt();

            if len <= 1e-12 {
                return None;
            }

            (
                d.first_point,
                d.second_point,
                d.definition_point,
                dx / len,
                dy / len,
            )
        }
        _ => return None,
    };

    let px = -ay;
    let py = ax;

    // Project both extension origins onto the current dimension line.
    let off1 = (defpt.x - first.x) * px + (defpt.y - first.y) * py;
    let off2 = (defpt.x - second.x) * px + (defpt.y - second.y) * py;

    let p1 = DVec3::new(first.x + px * off1, first.y + py * off1, defpt.z);

    let p2 = DVec3::new(second.x + px * off2, second.y + py * off2, defpt.z);

    Some((p1, p2))
}

/// DIMTMOVE 0 ("keep dimension line with text"): when the text of a linear
/// or aligned dimension is dragged from `old_text` to `new_text`, the
/// dimension line moves across by the same amount so the text stays on it.
/// The text point itself is set by the text grip; this only moves the line.
pub fn keep_dimension_line_with_text(dim: &mut Dimension, old_text: DVec3, new_text: DVec3) {
    if let Some((mut local, normal)) = dimension_in_ocs(dim) {
        let in_plane = |point: DVec3| {
            let (x, y, z) = crate::entities::transform::wcs_point_to_ocs(
                (point.x, point.y, point.z),
                (normal.x, normal.y, normal.z),
            );
            DVec3::new(x, y, z)
        };
        keep_dimension_line_with_text(&mut local, in_plane(old_text), in_plane(new_text));
        let moved = point_from_dimension_ocs(local.base().definition_point, normal);
        match dim {
            Dimension::Linear(d) => d.definition_point = moved,
            Dimension::Aligned(d) => d.definition_point = moved,
            _ => return,
        }
        dim.base_mut().definition_point = moved;
        return;
    }
    let (ax, ay) = match dim {
        Dimension::Linear(d) => (d.rotation.cos(), d.rotation.sin()),
        Dimension::Aligned(d) => {
            let dx = d.second_point.x - d.first_point.x;
            let dy = d.second_point.y - d.first_point.y;
            let len = (dx * dx + dy * dy).sqrt();
            if len <= 1e-12 {
                return;
            }
            (dx / len, dy / len)
        }
        _ => return,
    };
    let (px, py) = (-ay, ax);
    let delta = new_text - old_text;
    let across = delta.x * px + delta.y * py;
    if across.abs() <= 1e-12 {
        return;
    }
    let defpt = match dim {
        Dimension::Linear(d) => &mut d.definition_point,
        Dimension::Aligned(d) => &mut d.definition_point,
        _ => return,
    };
    defpt.x += px * across;
    defpt.y += py * across;
    let moved = *defpt;
    dim.base_mut().definition_point = moved;
}

impl Grippable for Dimension {
    fn grips(&self) -> Vec<GripDef> {
        // Auto-placed dimensions carry a zero text_middle_point sentinel; put
        // the text grip at the style-default placement (default metrics) instead
        // of the world origin, so it stays on the visible text and grabbable.
        let text = {
            let p = self.base().text_middle_point;
            if p.x * p.x + p.y * p.y + p.z * p.z > 1e-16 {
                dv3(&p)
            } else {
                dv3(&dimension_text_pos_f64(self, None, 2.5, 1.0, None))
            }
        };
        let mut grips = match self {
            // One middle grip, on the text: the dimension line has its own
            // grips at both ends (4, 5), and dragging the text carries the
            // line with it (DIMTMOVE 0, see `keep_dimension_line_with_text`).
            Dimension::Linear(d) => vec![
                square_grip(0, dv3(&d.first_point)),
                center_grip(1, dv3(&d.second_point)),
                center_grip(3, text),
            ],
            // One middle grip, on the text: the dimension line has its own
            // grips at both ends (4, 5), and dragging the text carries the
            // line with it (DIMTMOVE 0, see `keep_dimension_line_with_text`).
            Dimension::Aligned(d) => vec![
                square_grip(0, dv3(&d.first_point)),
                center_grip(1, dv3(&d.second_point)),
                center_grip(3, text),
            ],
            Dimension::Radius(d) => vec![
                square_grip(0, dv3(&d.angle_vertex)),
                center_grip(1, dv3(&d.definition_point)),
                center_grip(2, text),
            ],
            Dimension::Diameter(d) => vec![
                square_grip(0, dv3(&d.angle_vertex)),
                center_grip(1, dv3(&d.definition_point)),
                center_grip(2, text),
            ],
            Dimension::Angular2Ln(d) => vec![
                square_grip(0, dv3(&d.first_point)),
                center_grip(1, dv3(&d.second_point)),
                center_grip(2, dv3(&d.angle_vertex)),
                center_grip(3, dv3(&d.definition_point)),
                center_grip(4, dv3(&d.dimension_arc)),
                center_grip(5, text),
            ],
            Dimension::Angular3Pt(d) => vec![
                square_grip(0, dv3(&d.angle_vertex)),
                center_grip(1, dv3(&d.first_point)),
                center_grip(2, dv3(&d.second_point)),
                center_grip(3, dv3(&d.definition_point)),
                center_grip(4, text),
            ],
            Dimension::Ordinate(d) => vec![
                square_grip(0, dv3(&d.feature_location)),
                center_grip(1, dv3(&d.leader_endpoint)),
                center_grip(2, text),
            ],
            Dimension::Arc(d) => {
                let mut grips = vec![
                    square_grip(0, dv3(&d.center_point)),
                    center_grip(1, dv3(&d.first_extension_point)),
                    center_grip(2, dv3(&d.second_extension_point)),
                    center_grip(3, dv3(&d.definition_point)),
                ];
                if d.has_leader {
                    grips.push(center_grip(4, dv3(&d.first_leader_point)));
                    grips.push(center_grip(5, dv3(&d.second_leader_point)));
                    grips.push(center_grip(6, text));
                } else {
                    grips.push(center_grip(4, text));
                }
                grips
            }
            Dimension::LargeRadial(d) => vec![
                square_grip(0, dv3(&d.definition_point)),
                center_grip(1, dv3(&d.chord_point)),
                center_grip(2, dv3(&d.override_center)),
                center_grip(3, dv3(&d.jog_point)),
                center_grip(4, text),
            ],
        };
        if let Some((first, second)) = dimension_line_endpoints(self) {
            grips.push(center_grip(4, first));
            grips.push(center_grip(5, second));
        }
        grips
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        if matches!(self, Dimension::Ordinate(_)) && grip_id == 2 {
            let old_text = dimension_text_pos_f64(self, None, 2.5, 1.0, None);
            let mut new_text = old_text;
            apply_to_v3(&mut new_text, &apply);
            let delta = new_text - old_text;
            if let Dimension::Ordinate(d) = self {
                d.leader_endpoint = d.leader_endpoint + delta;
                d.base.text_middle_point = new_text;
                d.base.text_user_positioned = true;
                d.refresh_measurement();
            }
            return;
        }
        // Text keeps its own grip ID even when arrow-tip grips follow it.
        let text_grip = dimension_text_grip_id(self);
        if grip_id == text_grip {
            // Automatic text stores no point (zero): a drag moves it from
            // where it shows, where its grip is, not from the origin.
            let p = self.base().text_middle_point;
            if matches!(apply, GripApply::Translate(_))
                && p.x * p.x + p.y * p.y + p.z * p.z <= 1e-16
            {
                let shown = dimension_text_pos_f64(self, None, 2.5, 1.0, None);
                self.base_mut().text_middle_point = shown;
            }
            apply_to_v3(&mut self.base_mut().text_middle_point, &apply);

            // A diametric dimension must remain collinear when its text/leader
            // grip is moved. Rotate both diameter endpoints around the fixed
            // center so the leader and diameter share the same radial axis.
            if let Dimension::Diameter(d) = self {
                let center = d.center();
                let radius = d.measurement() * 0.5;
                let offset = d.base.text_middle_point - center;

                if offset.length_squared() > 1e-24 && radius > 1e-12 {
                    let radial = offset.normalize() * radius;

                    // Keep the endpoint nearest the text on the text side.
                    d.angle_vertex = center + radial;
                    d.definition_point = center - radial;
                    d.base.definition_point = d.definition_point;
                    d.base.actual_measurement = d.measurement();
                }
            }

            // A radius turns about its centre the same way: the point on the
            // arc follows the text instead of the line kinking to reach it.
            if let Dimension::Radius(d) = self {
                let center = d.angle_vertex;
                let radius = d.measurement();
                let offset = d.base.text_middle_point - center;
                if offset.length_squared() > 1e-24 && radius > 1e-12 {
                    d.definition_point = center + offset.normalize() * radius;
                    d.base.definition_point = d.definition_point;
                    d.base.actual_measurement = d.measurement();
                }
            }

            // Dragging the text grip pins it to a user-defined location, so it
            // no longer follows the style (DIMTAD). See #94.
            self.base_mut().text_user_positioned = true;
            return;
        }

        // A manually positioned dimension text point is stored in the DWG as an
        // absolute coordinate. Capture its relation to the old dimension geometry
        // before moving a definition grip so that it can be reconstructed against
        // the new geometry afterwards.
        let relative_text = capture_dim_text_relative_position(self);

        match self {
            Dimension::Linear(d) => match grip_id {
                0 => apply_to_v3(&mut d.first_point, &apply),
                1 => apply_to_v3(&mut d.second_point, &apply),
                2 | 4 | 5 => apply_to_v3(&mut d.definition_point, &apply),
                _ => {}
            },
            Dimension::Aligned(d) => match grip_id {
                0 => apply_to_v3(&mut d.first_point, &apply),
                1 => apply_to_v3(&mut d.second_point, &apply),
                2 | 4 | 5 => apply_to_v3(&mut d.definition_point, &apply),
                _ => {}
            },
            Dimension::Radius(d) => match grip_id {
                0 => apply_to_v3(&mut d.angle_vertex, &apply),
                1 => apply_to_v3(&mut d.definition_point, &apply),
                _ => {}
            },
            Dimension::Diameter(d) => {
                let center = d.center();
                let radius = d.measurement() * 0.5;
                let mut target = match grip_id {
                    0 => d.angle_vertex,
                    1 => d.definition_point,
                    _ => center,
                };
                if grip_id <= 1 {
                    apply_to_v3(&mut target, &apply);
                    let offset = target - center;
                    if offset.length_squared() > 1e-24 && radius > 1e-12 {
                        let radial = offset.normalize() * radius;
                        if grip_id == 0 {
                            d.angle_vertex = center + radial;
                            d.definition_point = center - radial;
                        } else {
                            d.definition_point = center + radial;
                            d.angle_vertex = center - radial;
                        }
                    }
                }
            }
            Dimension::Angular2Ln(d) => match grip_id {
                0 => apply_to_v3(&mut d.first_point, &apply),
                1 => apply_to_v3(&mut d.second_point, &apply),
                2 => apply_to_v3(&mut d.angle_vertex, &apply),
                3 => apply_to_v3(&mut d.definition_point, &apply),
                4 => apply_to_v3(&mut d.dimension_arc, &apply),
                _ => {}
            },
            Dimension::Angular3Pt(d) => match grip_id {
                0 => apply_to_v3(&mut d.angle_vertex, &apply),
                1 => apply_to_v3(&mut d.first_point, &apply),
                2 => apply_to_v3(&mut d.second_point, &apply),
                3 => apply_to_v3(&mut d.definition_point, &apply),
                _ => {}
            },
            Dimension::Ordinate(d) => match grip_id {
                0 => apply_to_v3(&mut d.feature_location, &apply),
                1 => {
                    let old = d.leader_endpoint;
                    apply_to_v3(&mut d.leader_endpoint, &apply);
                    if d.base.text_user_positioned {
                        d.base.text_middle_point =
                            d.base.text_middle_point + (d.leader_endpoint - old);
                    }
                }
                _ => {}
            },
            Dimension::Arc(d) => match grip_id {
                0 => apply_to_v3(&mut d.center_point, &apply),
                1 => apply_to_v3(&mut d.first_extension_point, &apply),
                2 => apply_to_v3(&mut d.second_extension_point, &apply),
                3 => apply_to_v3(&mut d.definition_point, &apply),
                4 => apply_to_v3(&mut d.first_leader_point, &apply),
                5 => apply_to_v3(&mut d.second_leader_point, &apply),
                _ => {}
            },
            Dimension::LargeRadial(d) => match grip_id {
                0 => apply_to_v3(&mut d.definition_point, &apply),
                1 => apply_to_v3(&mut d.chord_point, &apply),
                2 => apply_to_v3(&mut d.override_center, &apply),
                3 => apply_to_v3(&mut d.jog_point, &apply),
                _ => {}
            },
        }

        if let Some(saved) = relative_text {
            restore_dim_text_relative_position(self, saved);
        } else if matches!(self, Dimension::Linear(_) | Dimension::Aligned(_)) {
            // Imported dimensions can store their last automatic layout in group 11.
            reset_automatic_text_position(self.base_mut());
        }

        let definition_point = dimension_definition_point(self);
        self.base_mut().definition_point = definition_point;
        self.base_mut().actual_measurement = self.stored_measurement();
    }

    fn grip_menu(&self, grip_id: usize) -> Vec<crate::entities::object::GripMenuItem> {
        use crate::entities::object::{GripMenuAction, GripMenuItem};
        let (dim_line_grip, text_grip) = match self {
            Dimension::Linear(_) | Dimension::Aligned(_) => (2, 3),
            Dimension::Radius(_) | Dimension::Diameter(_) => (1, 2),
            Dimension::Angular2Ln(_) => (4, 5),
            Dimension::Angular3Pt(_) => (3, 4),
            Dimension::Ordinate(_) => (1, 2),
            Dimension::Arc(d) => (3, if d.has_leader { 6 } else { 4 }),
            Dimension::LargeRadial(_) => (3, 4),
        };
        if grip_id == text_grip {
            vec![
                GripMenuItem {
                    label: "Stretch",
                    action: GripMenuAction::Stretch,
                },
                GripMenuItem {
                    label: "Move with Dim Line",
                    action: GripMenuAction::MoveWithDimLine,
                },
                GripMenuItem {
                    label: "Move with Leader",
                    action: GripMenuAction::MoveWithLeader,
                },
                GripMenuItem {
                    label: "Move Independent",
                    action: GripMenuAction::MoveIndependent,
                },
                GripMenuItem {
                    label: "Reset Text",
                    action: GripMenuAction::ResetText,
                },
                GripMenuItem {
                    label: "Rotate Text",
                    action: GripMenuAction::RotateText,
                },
                GripMenuItem {
                    label: "Above Dim Line",
                    action: GripMenuAction::AboveDimLine,
                },
                GripMenuItem {
                    label: "Center",
                    action: GripMenuAction::Center,
                },
            ]
        } else if matches!(self, Dimension::Ordinate(_)) {
            vec![GripMenuItem {
                label: "Stretch",
                action: GripMenuAction::Stretch,
            }]
        } else if arrow_end(self, grip_id).is_some() {
            // The grips at the two arrow ends flip their own arrow.
            vec![
                GripMenuItem {
                    label: "Stretch",
                    action: GripMenuAction::Stretch,
                },
                GripMenuItem {
                    label: "Flip Arrow",
                    action: GripMenuAction::FlipArrow,
                },
            ]
        } else if grip_id == dim_line_grip {
            vec![
                GripMenuItem {
                    label: "Stretch",
                    action: GripMenuAction::Stretch,
                },
                GripMenuItem {
                    label: "Reverse Arrows",
                    action: GripMenuAction::ReverseArrows,
                },
            ]
        } else {
            vec![GripMenuItem {
                label: "Stretch",
                action: GripMenuAction::Stretch,
            }]
        }
    }

    fn apply_grip_menu(
        &mut self,
        grip_id: usize,
        action: crate::entities::object::GripMenuAction,
    ) {
        use crate::entities::object::GripMenuAction as A;
        let (_dim_line_grip, text_grip) = match self {
            Dimension::Linear(_) | Dimension::Aligned(_) => (2, 3),
            Dimension::Radius(_) | Dimension::Diameter(_) => (1, 2),
            Dimension::Angular2Ln(_) => (4, 5),
            Dimension::Angular3Pt(_) => (3, 4),
            Dimension::Ordinate(_) => (1, 2),
            Dimension::Arc(d) => (3, if d.has_leader { 6 } else { 4 }),
            Dimension::LargeRadial(_) => (3, 4),
        };
        match action {
            A::ResetText if grip_id == text_grip => {
                // Drop any text-position override — leave it to the
                // renderer to recompute from the dim style.
                let b = self.base_mut();
                b.text_middle_point.x = 0.0;
                b.text_middle_point.y = 0.0;
                b.text_middle_point.z = 0.0;
                b.text_user_positioned = false;
            }
            A::Center if grip_id == text_grip => {
                if let Some(point) = dimension_line_grip_position(self) {
                    let base = self.base_mut();
                    base.text_middle_point = Vector3::new(point.x, point.y, point.z);
                    base.text_user_positioned = true;
                }
            }
            A::ReverseArrows => {
                let base = self.base_mut();
                base.flip_arrow1 = !base.flip_arrow1;
                base.flip_arrow2 = !base.flip_arrow2;
            }
            A::FlipArrow => match arrow_end(self, grip_id) {
                Some(1) => self.base_mut().flip_arrow1 ^= true,
                Some(_) => self.base_mut().flip_arrow2 ^= true,
                None => {}
            },
            // The caller sets DIMTAD = Above as an override; the text goes
            // back to automatic placement so DIMGAP and the text height set
            // how far above the line it sits, at any drawing scale. (#543)
            A::AboveDimLine if grip_id == text_grip => {
                let b = self.base_mut();
                b.text_middle_point = Vector3::new(0.0, 0.0, 0.0);
                b.text_user_positioned = false;
            }
            _ => {}
        }
    }

    fn grip_menu_value_prompt(
        &self,
        grip_id: usize,
        action: crate::entities::object::GripMenuAction,
    ) -> Option<&'static str> {
        use crate::entities::object::GripMenuAction as A;
        let text_grip = match self {
            Dimension::Linear(_) | Dimension::Aligned(_) => 3,
            Dimension::Radius(_) | Dimension::Diameter(_) => 2,
            Dimension::Angular2Ln(_) => 5,
            Dimension::Angular3Pt(_) => 4,
            Dimension::Ordinate(_) => 2,
            Dimension::Arc(d) => {
                if d.has_leader {
                    6
                } else {
                    4
                }
            }
            Dimension::LargeRadial(_) => 4,
        };
        (grip_id == text_grip && matches!(action, A::RotateText)).then_some("Specify text rotation")
    }

    fn apply_grip_menu_value(
        &mut self,
        grip_id: usize,
        action: crate::entities::object::GripMenuAction,
        value: f64,
    ) {
        use crate::entities::object::GripMenuAction as A;
        if self.grip_menu_value_prompt(grip_id, action).is_some() && matches!(action, A::RotateText)
        {
            self.base_mut().text_rotation = value.to_radians();
        }
    }
}

// ── Tessellation ─────────────────────────────────────────────────────────
//
// Per-entity tessellation entry for `Dimension`. The trait + impl live in
// this file so all dimension tess code stays alongside the entity
// definition. Shared dim machinery (`ArrowKind`, `DimGeom`, `append_arrow`,
// arrow blocks, colour resolution, `add_segment` / `add_polyline`,
// `normalized_or`, `entity_z`, `offset_snap_pts`) lives in
// `scene::convert::tessellate` and is reused by Leader / MultiLeader too.

#[cfg(test)]
mod text_grip_tests {
    use super::*;
    use document::entities::DimensionAngular3Pt;

    /// Automatic text (no stored point) dragged by its grip moves from where
    /// it shows, not from the origin.
    #[test]
    fn dragging_automatic_text_moves_it_from_where_it_shows() {
        let mut d = DimensionAngular3Pt {
            first_point: Vector3::new(103.23, 105.95, 0.0),
            second_point: Vector3::new(112.5, 100.52, 0.0),
            definition_point: Vector3::new(105.04, 103.15, 0.0),
            ..Default::default()
        };
        d.angle_vertex = Vector3::new(100.0, 100.0, 0.0);
        let mut dim = Dimension::Angular3Pt(d);
        let grip = dim.grips().into_iter().find(|g| g.id == 4).unwrap();
        let shown = grip.world;
        assert!(shown.length() > 50.0, "the grip shows on the text, by the arc");
        let delta = DVec3::new(2.0, 0.3, 0.0);
        dim.apply_grip(4, GripApply::Translate(delta));
        let p = dv3(&dim.base().text_middle_point);
        assert!((p - (shown + delta)).length() < 1e-9, "text at {p:?}, expected {:?}", shown + delta);
    }
}
