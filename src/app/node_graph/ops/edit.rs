//! The nodes that change objects.

use super::*;

impl AppHost<'_> {
    /// The nodes that change or copy objects.
    pub(super) fn modify_op(&mut self, spec: &Spec, a: &[Value]) -> Vec<Value> {
        use crate::command::StepInput::{Enter, Point};
        match spec.name {
            "Move" => one(match vec3(&a[1]) {
                Some(delta) => self.edit(&a[0], EntityTransform::Translate(delta)),
                None => a[0].clone(),
            }),
            "Rotate" => {
                let t = EntityTransform::Rotate {
                    center: vec3(&a[1]).unwrap_or(DVec3::ZERO),
                    axis: DVec3::Z,
                    angle_rad: num(&a[2]).unwrap_or(0.0).to_radians(),
                };
                one(self.edit(&a[0], t))
            }
            "Scale" => one(match num(&a[2]).filter(|f| f.is_finite() && *f != 0.0) {
                Some(factor) => self.edit(
                    &a[0],
                    EntityTransform::Scale {
                        center: vec3(&a[1]).unwrap_or(DVec3::ZERO),
                        factor,
                    },
                ),
                None => a[0].clone(),
            }),
            "Mirror" => one(match (vec3(&a[1]), vec3(&a[2])) {
                (Some(p1), Some(p2)) if p1 != p2 => self.edit(
                    &a[0],
                    EntityTransform::Mirror {
                        p1,
                        p2,
                        working_normal: DVec3::Z,
                    },
                ),
                _ => a[0].clone(),
            }),
            "Copy" => one(match (handle(&a[0]), vec3(&a[1])) {
                (Some(h), Some(delta)) => {
                    let tab = &mut self.app.tabs[self.i];
                    let copies = tab
                        .scene
                        .copy_entities(&[h], &EntityTransform::Translate(delta));
                    tab.dirty |= !copies.is_empty();
                    tab.graph.created.extend(&copies);
                    copies.first().copied().map_or(Value::Null, object)
                }
                _ => Value::Null,
            }),
            "Offset" => {
                let (Some(entity), Some(distance), Some(side)) =
                    (self.entity(&a[0]).cloned(), num(&a[1]), vec3(&a[2]))
                else {
                    return objects(Vec::new());
                };
                let results = crate::modules::draw::modify::offset::compute_offsets(
                    &entity,
                    distance.abs(),
                    side,
                    glam::DVec3::Z,
                );
                vec![Value::Array(
                    results
                        .into_iter()
                        .map(|entity| self.create(entity))
                        .collect(),
                )]
            }
            "Boundary" => one(self.run("BOUNDARY", vec3(&a[0]).map(|p| vec![Point(p), Enter]))),
            // The current hatch settings; pattern and scale are rows of the
            // hatch it makes.
            "Hatch At Point" => one(self.run("HATCH", vec3(&a[0]).map(|p| vec![Point(p), Enter]))),
            "Hatch Objects" => one(self.run(
                "HATCH",
                selection(&a[0]).map(|s| vec![typed("S"), s, Enter]),
            )),
            "Centerline" => {
                let steps = (|| Some(vec![pick(&a[0], &a[1])?, pick(&a[2], &a[3])?]))();
                one(self.run("CENTERLINE", steps))
            }
            "Center Mark" => {
                one(self.run("CENTERMARK", pick(&a[0], &a[1]).map(|p| vec![p, Enter])))
            }
            _ => self.edit_command_op(spec, a),
        }
    }

    /// The nodes that run an editing command with the given picks.
    fn edit_command_op(&mut self, spec: &Spec, a: &[Value]) -> Vec<Value> {
        use crate::command::StepInput::{Enter, Point};
        match spec.name {
            "Trim" | "Extend" => {
                let name = spec.name.to_uppercase();
                let steps = pick(&a[0], &a[1]).map(|p| vec![p, Enter]);
                one(self.run(&name, steps))
            }
            "Fillet" => {
                let steps = (|| {
                    Some(vec![
                        typed("R"),
                        typed(num(&a[4])?),
                        pick(&a[0], &a[1])?,
                        pick(&a[2], &a[3])?,
                    ])
                })();
                one(self.run("FILLET", steps))
            }
            "Chamfer" => {
                let steps = (|| {
                    Some(vec![
                        typed("D"),
                        typed(num(&a[4])?),
                        typed(num(&a[5])?),
                        pick(&a[0], &a[1])?,
                        pick(&a[2], &a[3])?,
                    ])
                })();
                one(self.run("CHAMFER", steps))
            }
            "Blend" => {
                let steps = (|| Some(vec![pick(&a[0], &a[1])?, pick(&a[2], &a[3])?]))();
                one(self.run("BLEND", steps))
            }
            "Break" => {
                let steps = (|| Some(vec![pick(&a[0], &a[1])?, Point(vec3(&a[2])?)]))();
                one(self.run("BREAK", steps))
            }
            "Break At Point" => {
                let steps = (|| Some(vec![pick(&a[0], &a[1])?, Point(vec3(&a[1])?)]))();
                one(self.run("BREAKATPOINT", steps))
            }
            "Lengthen" => {
                let steps = (|| {
                    Some(vec![
                        typed("DE"),
                        typed(num(&a[2])?),
                        pick(&a[0], &a[1])?,
                        Enter,
                    ])
                })();
                one(self.run("LENGTHEN", steps))
            }
            "Join" => one(self.run("JOIN", selection(&a[0]).map(|s| vec![s, Enter]))),
            "Explode" => one(self.run("EXPLODE", selection(&a[0]).map(|s| vec![s, Enter]))),
            "Reverse" => one(self.run("REVERSE", selection(&a[0]).map(|s| vec![s, Enter]))),
            "Convert To Polyline" => {
                let steps = pick(&a[0], &a[1]).map(|p| vec![p, typed("Y"), Enter]);
                one(self.run("PEDIT", steps))
            }
            "Stretch" => {
                let steps = (|| {
                    Some(vec![
                        typed("C"),
                        Point(vec3(&a[0])?),
                        Point(vec3(&a[1])?),
                        Enter,
                        Point(vec3(&a[2])?),
                        Point(vec3(&a[3])?),
                    ])
                })();
                one(self.run("STRETCH", steps))
            }
            "Align" => {
                let steps = (|| {
                    Some(vec![
                        selection(&a[0])?,
                        Point(vec3(&a[1])?),
                        Point(vec3(&a[2])?),
                        Point(vec3(&a[3])?),
                        Point(vec3(&a[4])?),
                        Enter,
                        typed(if graph::value::boolean(&a[5]).unwrap_or(false) {
                            "Y"
                        } else {
                            "N"
                        }),
                    ])
                })();
                one(self.run("ALIGN", steps))
            }
            "Rectangular Array" => {
                let steps = (|| {
                    Some(vec![
                        selection(&a[0])?,
                        typed(num(&a[1])?.round()),
                        typed(num(&a[2])?.round()),
                        typed(num(&a[3])?),
                        typed(num(&a[4])?),
                    ])
                })();
                one(self.run("ARRAYRECT", steps))
            }
            "Polar Array" => {
                let steps = (|| {
                    Some(vec![
                        selection(&a[0])?,
                        Point(vec3(&a[1])?),
                        typed(num(&a[2])?.round()),
                        typed(num(&a[3])?),
                    ])
                })();
                one(self.run("ARRAYPOLAR", steps))
            }
            "Path Array" => {
                let steps = (|| {
                    Some(vec![
                        selection(&a[0])?,
                        pick_on(&a[1])?,
                        typed("DIVIDE"),
                        typed(num(&a[2])?.round()),
                    ])
                })();
                one(self.run("ARRAYPATH", steps))
            }
            _ => Vec::new(),
        }
    }

    /// The nodes that run a solid modelling command, and the edits in space.
    pub(super) fn model_op(&mut self, spec: &Spec, a: &[Value]) -> Vec<Value> {
        use crate::command::StepInput::{Enter, EntityPick, Point};
        match spec.name {
            "Union" | "Intersection" => {
                let name = if spec.name == "Union" {
                    "UNION"
                } else {
                    "INTERSECT"
                };
                one(self.run(name, selection(&a[0]).map(|s| vec![s])))
            }
            "Subtract" => {
                let steps = (|| Some(vec![selection(&a[0])?, selection(&a[1])?]))();
                one(self.run("SUBTRACT", steps))
            }
            "Revolve" => {
                let steps = (|| {
                    Some(vec![
                        selection(&a[0])?,
                        Point(vec3(&a[1])?),
                        Point(vec3(&a[2])?),
                        typed(num(&a[3])?),
                    ])
                })();
                one(self.run("REVOLVE", steps))
            }
            "Sweep" => {
                let steps = (|| Some(vec![selection(&a[0])?, pick_on(&a[1])?]))();
                one(self.run("SWEEP", steps))
            }
            // Sections are picked one by one, then cross sections only.
            "Loft" => {
                let picks: Option<Vec<_>> = list(&a[0]).iter().map(pick_on).collect();
                one(self.run(
                    "LOFT",
                    picks.filter(|p| p.len() >= 2).map(|mut p| {
                        p.extend([Enter, Enter]);
                        p
                    }),
                ))
            }
            "Extrude Along Path" => {
                let steps = (|| Some(vec![selection(&a[0])?, typed("P"), pick_on(&a[1])?]))();
                one(self.run("EXTRUDE", steps))
            }
            "Extrude Tapered" => {
                let steps = (|| {
                    Some(vec![
                        selection(&a[0])?,
                        typed("T"),
                        typed(num(&a[2])?),
                        typed(num(&a[1])?),
                    ])
                })();
                one(self.run("EXTRUDE", steps))
            }
            "Fillet Edge" | "Chamfer Edge" => {
                let (name, option) = if spec.name == "Fillet Edge" {
                    ("FILLETEDGE", "R")
                } else {
                    ("CHAMFEREDGE", "D")
                };
                let steps = (|| {
                    let h = handle(&a[0])?;
                    let at = vec3(&a[1])?;
                    let size = num(&a[2])?;
                    let mut steps = vec![typed(option), typed(size)];
                    if name == "CHAMFEREDGE" {
                        steps.push(typed(size));
                    }
                    steps.extend([EntityPick(h, at), Enter, Enter]);
                    Some(steps)
                })();
                one(self.run(name, steps))
            }
            "Shell" => {
                let steps = (|| {
                    Some(vec![
                        pick(&a[0], &a[1])?,
                        pick(&a[0], &a[1])?,
                        Enter,
                        typed(num(&a[2])?),
                    ])
                })();
                one(self.run("SHELL", steps))
            }
            "Slice" => {
                let steps = (|| {
                    Some(vec![
                        selection(&a[0])?,
                        typed("3"),
                        Point(vec3(&a[1])?),
                        Point(vec3(&a[2])?),
                        Point(vec3(&a[3])?),
                        Point(vec3(&a[4])?),
                    ])
                })();
                one(self.run("SLICE", steps))
            }
            "Thicken" => {
                let steps = (|| Some(vec![selection(&a[0])?, typed(num(&a[1])?)]))();
                one(self.run("THICKEN", steps))
            }
            "Presspull" => {
                let steps = (|| Some(vec![pick(&a[0], &a[1])?, typed(num(&a[2])?)]))();
                one(self.run("PRESSPULL", steps))
            }
            "3D Rotate" => self.rotate_in_space(a),
            "3D Mirror" => self.mirror_in_space(a),
            _ => Vec::new(),
        }
    }

    /// Turns objects about the axis through the two points, in place.
    fn rotate_in_space(&mut self, a: &[Value]) -> Vec<Value> {
        let (Some(start), Some(end), Some(angle)) = (vec3(&a[1]), vec3(&a[2]), num(&a[3]))
        else {
            return objects(Vec::new());
        };
        let Some(axis) = (end - start).try_normalize() else {
            return objects(Vec::new());
        };
        let rotate = EntityTransform::Rotate {
            center: start,
            axis,
            angle_rad: angle.to_radians(),
        };
        vec![Value::Array(
            list(&a[0])
                .iter()
                .map(|value| self.edit(value, rotate.clone()))
                .collect(),
        )]
    }

    /// A mirrored copy across the plane through the three points.
    fn mirror_in_space(&mut self, a: &[Value]) -> Vec<Value> {
        let (Some(p1), Some(p2), Some(p3)) = (vec3(&a[1]), vec3(&a[2]), vec3(&a[3])) else {
            return objects(Vec::new());
        };
        let along = (p2 - p1).normalize_or_zero();
        let across = (p3 - p1) - along * (p3 - p1).dot(along);
        let handles: Vec<Handle> = list(&a[0]).iter().filter_map(handle).collect();
        if along == DVec3::ZERO || across.length() < 1e-12 || handles.is_empty() {
            return objects(Vec::new());
        }
        let mirror = EntityTransform::Mirror {
            p1,
            p2,
            working_normal: across.normalize(),
        };
        let tab = &mut self.app.tabs[self.i];
        let copies = tab.scene.copy_entities(&handles, &mirror);
        tab.dirty |= !copies.is_empty();
        tab.graph.created.extend(&copies);
        objects(copies)
    }
}
