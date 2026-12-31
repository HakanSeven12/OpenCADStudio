//! The nodes that make objects.

use super::*;

impl AppHost<'_> {
    /// The nodes that make objects.
    pub(super) fn create_op(&mut self, spec: &Spec, a: &[Value]) -> Vec<Value> {
        match spec.name {
            // The planar area a closed object bounds, as REGION makes it.
            "Region" => {
                let body = self.entity(&a[0]).and_then(|entity| {
                    let (plane, loops, true) =
                        crate::scene::model::presspull_model::profile_geometry(entity)?
                    else {
                        return None;
                    };
                    Some((plane.origin, ocs_solid::model::planar_region(plane, &loops)?))
                });
                one(match body {
                    Some((origin, body)) => {
                        let mut region = document::entities::Region::new();
                        region.point_of_reference =
                            document::types::Vector3::new(origin[0], origin[1], origin[2]);
                        let handle = self.app.add_region_model(region, body);
                        self.created(handle)
                    }
                    None => Value::Null,
                })
            }
            // A closed object makes a solid, an open one a surface, along
            // its plane's normal (Z for a line).
            "Extrude" => {
                let height = num(&a[1]).unwrap_or(0.0);
                let Some(entity) = self.entity(&a[0]).cloned().filter(|_| height != 0.0) else {
                    return one(Value::Null);
                };
                use crate::scene::model::sweep_model;
                if let Some(body) = sweep_model::extruded(&entity, height) {
                    let op = solid_history::brep_op(&body);
                    return one(self.solid(body, op));
                }
                let direction = DVec3::new(0.0, 0.0, height);
                one(
                    match sweep_model::extruded_surface(&entity, direction.to_array(), 0.0) {
                        Some(body) => {
                            let surface =
                                crate::modules::insert::solid3d_cmds::empty_extruded_surface(
                                    direction, 0.0,
                                );
                            let handle = self.app.add_surface_model(surface, body);
                            self.created(handle)
                        }
                        None => Value::Null,
                    },
                )
            }
            // A viewport in the layout on screen; model space has none.
            "Viewport" => one(match (vec3(&a[0]), vec3(&a[1])) {
                (Some(first), Some(second)) if self.scene().session.current_layout != "Model" => {
                    match crate::modules::layout::mview::MviewCommand::viewport_from_corners(
                        first, second,
                    ) {
                        Some(viewport) => self.create(EntityType::Viewport(Box::new(viewport))),
                        None => Value::Null,
                    }
                }
                _ => Value::Null,
            }),
            "Block Reference" => one(match point(&a[1]) {
                Some(p) => self.build(json!({
                    "type": "INSERT",
                    "block": text(&a[0]),
                    "position": p,
                    "scale": num(&a[2]).unwrap_or(1.0),
                    "rotation_deg": num(&a[3]).unwrap_or(0.0),
                })),
                None => Value::Null,
            }),
            name if name.ends_with(" Dimension") => self.dimension_op(spec, a),
            "Raster Image" | "Embedded Image" | "PDF Underlay" => self.attachment_op(spec, a),
            "Box" | "Wedge" | "Cylinder" | "Cone" | "Sphere" | "Torus" | "Pyramid" => {
                self.primitive_op(spec, a)
            }
            _ => self.outline_op(spec, a),
        }
    }

    /// The nodes that draw a polyline, a spline or a closed shape.
    fn outline_op(&mut self, spec: &Spec, a: &[Value]) -> Vec<Value> {
        match spec.name {
            "Polyline By Points" => {
                let vertices: Vec<Value> = list(&a[0])
                    .iter()
                    .filter_map(point)
                    .map(|p| json!([p[0], p[1]]))
                    .collect();
                one(self.build(json!({
                    "type": "LWPOLYLINE",
                    "vertices": vertices,
                    "closed": graph::value::boolean(&a[1]).unwrap_or(false),
                })))
            }
            "Spline By Points" => {
                let points: Vec<[f64; 3]> = list(&a[0]).iter().filter_map(point).collect();
                one(self.build(json!({ "type": "SPLINE", "fit_points": points })))
            }
            "3D Polyline By Points" => {
                let points: Vec<document::types::Vector3> = list(&a[0])
                    .iter()
                    .filter_map(point)
                    .map(|p| document::types::Vector3::new(p[0], p[1], p[2]))
                    .collect();
                if points.len() < 2 {
                    return one(Value::Null);
                }
                one(self.create(EntityType::Polyline3D(
                    Box::new(document::entities::Polyline3D::from_points(points)),
                )))
            }
            "Rectangle" => one(match vec3(&a[0]) {
                Some(corner) => {
                    let (w, h) = (num(&a[1]).unwrap_or(0.0), num(&a[2]).unwrap_or(0.0));
                    let (sin, cos) = num(&a[3]).unwrap_or(0.0).to_radians().sin_cos();
                    let at = |x: f64, y: f64| {
                        [corner.x + x * cos - y * sin, corner.y + x * sin + y * cos]
                    };
                    if w * h == 0.0 || !(w * h).is_finite() {
                        Value::Null
                    } else {
                        self.create(closed_polyline(
                            &[at(0.0, 0.0), at(w, 0.0), at(w, h), at(0.0, h)],
                            corner.z,
                        ))
                    }
                }
                None => Value::Null,
            }),
            // The bottom edge lies level at rotation 0, as POLYGON draws a
            // typed radius; circumscribed puts the radius at the edge middles.
            "Polygon" => {
                let sides = num(&a[2]).unwrap_or(0.0).round();
                let radius = num(&a[1]).unwrap_or(0.0);
                one(match vec3(&a[0]) {
                    Some(c) if (3.0..=1024.0).contains(&sides) && radius > 0.0 => {
                        let step = std::f64::consts::TAU / sides;
                        let r = if graph::value::boolean(&a[3]).unwrap_or(false) {
                            radius / (step / 2.0).cos()
                        } else {
                            radius
                        };
                        let start = num(&a[4]).unwrap_or(0.0).to_radians()
                            - std::f64::consts::FRAC_PI_2
                            + step / 2.0;
                        let vertices: Vec<[f64; 2]> = (0..sides as usize)
                            .map(|i| {
                                let angle = start + step * i as f64;
                                [c.x + r * angle.cos(), c.y + r * angle.sin()]
                            })
                            .collect();
                        self.create(closed_polyline(&vertices, c.z))
                    }
                    _ => Value::Null,
                })
            }
            "Donut" => {
                let (inside, outside) = (num(&a[1]).unwrap_or(0.0), num(&a[2]).unwrap_or(0.0));
                let (inner, outer) = (inside.min(outside) / 2.0, inside.max(outside) / 2.0);
                one(match vec3(&a[0]) {
                    Some(c) if inner >= 0.0 && outer > 0.0 && outer.is_finite() => self.create(
                        crate::modules::draw::draw::donut::make_donut(c.x, c.y, c.z, inner, outer),
                    ),
                    _ => Value::Null,
                })
            }
            "Revision Cloud" => {
                let points: Vec<[f64; 3]> = list(&a[0]).iter().filter_map(point).collect();
                let closed = graph::value::boolean(&a[2]).unwrap_or(true);
                let curve = ocs_geom::geom2d::Curve::Polyline(ocs_geom::geom2d::Polyline {
                    vertices: points
                        .iter()
                        .map(|p| ocs_geom::geom2d::PolylineVertex::straight([p[0], p[1]]))
                        .collect(),
                    closed,
                });
                let cloud = (points.len() >= 2)
                    .then(|| {
                        crate::entities::revcloud::cloud_along(
                            &curve,
                            num(&a[1]).unwrap_or(0.0),
                            false,
                            false,
                            false,
                        )
                    })
                    .flatten();
                one(match cloud {
                    Some(mut cloud) => {
                        cloud.elevation = points[0][2];
                        self.create(EntityType::LwPolyline(cloud))
                    }
                    None => Value::Null,
                })
            }
            _ => Vec::new(),
        }
    }

    /// The dimension nodes.
    fn dimension_op(&mut self, spec: &Spec, a: &[Value]) -> Vec<Value> {
        match spec.name {
            "Aligned Dimension" => one(match (vec3(&a[0]), vec3(&a[1]), vec3(&a[2])) {
                (Some(first), Some(second), Some(location)) if first != second => self.create(
                    crate::modules::annotate::aligned_dim::aligned_dimension_entity(
                        first, second, location, None,
                    ),
                ),
                _ => Value::Null,
            }),
            "Linear Dimension" => one(match (vec3(&a[0]), vec3(&a[1]), vec3(&a[2])) {
                (Some(first), Some(second), Some(location)) if first != second => {
                    let (sin, cos) = num(&a[3]).unwrap_or(0.0).to_radians().sin_cos();
                    self.create(
                        crate::modules::annotate::linear_dim::linear_dimension_entity(
                            first,
                            second,
                            location,
                            DVec3::new(cos, sin, 0.0),
                            None,
                        ),
                    )
                }
                _ => Value::Null,
            }),
            "Angular Dimension" => {
                let entity = match (vec3(&a[0]), vec3(&a[1]), vec3(&a[2]), vec3(&a[3])) {
                    (Some(vertex), Some(first), Some(second), Some(location)) => {
                        crate::modules::annotate::angular_dim::angular_three_point_entity(
                            vertex, first, second, location, None,
                        )
                    }
                    _ => None,
                };
                one(entity.map_or(Value::Null, |entity| self.create(entity)))
            }
            // The circle or arc of `object` nearest `location`, which also
            // places the text, as DIMRADIUS and DIMDIAMETER take a pick.
            "Radius Dimension" | "Diameter Dimension" => {
                let entity = match (self.entity(&a[0]), vec3(&a[1])) {
                    (Some(entity), Some(location)) => {
                        crate::scene::dimension_assoc::radial_source_at(
                            entity,
                            document::types::Vector3::new(location.x, location.y, location.z),
                        )
                        .map(|source| {
                            let source = source.facing(DVec3::Z.to_array());
                            if spec.name == "Radius Dimension" {
                                crate::modules::annotate::radius_dim::radial_dimension_entity(
                                    source, location, None, None,
                                )
                            } else {
                                crate::modules::annotate::diameter_dim::diameter_dimension_entity(
                                    source, location, None, None,
                                )
                            }
                        })
                    }
                    _ => None,
                };
                one(entity.map_or(Value::Null, |entity| self.create(entity)))
            }
            "Ordinate Dimension" => one(match (vec3(&a[0]), vec3(&a[1])) {
                (Some(feature), Some(leader)) => self.drive(
                    Box::new(crate::modules::annotate::ordinate_dim::OrdinateDimCommand::new()),
                    None,
                    &[feature, leader],
                ),
                _ => Value::Null,
            }),
            "Arc Length Dimension" => one(match vec3(&a[1]) {
                Some(location) => self.drive(
                    Box::new(
                        crate::modules::annotate::arc_length_dim::ArcLengthDimensionCommand::new(),
                    ),
                    Some((&a[0], location)),
                    &[location],
                ),
                None => Value::Null,
            }),
            "Jogged Radius Dimension" => one(match (vec3(&a[1]), vec3(&a[2]), vec3(&a[3])) {
                (Some(center), Some(location), Some(jog)) => {
                    let defaults = crate::scene::creation_style::current_dimension_defaults(
                        &self.scene().session.document,
                    );
                    self.drive(
                        Box::new(
                            crate::modules::annotate::jogged_radius_dim::JoggedRadiusDimensionCommand::new(
                                defaults,
                            ),
                        ),
                        Some((&a[0], location)),
                        &[center, location, jog],
                    )
                }
                _ => Value::Null,
            }),
            _ => Vec::new(),
        }
    }

    /// The nodes that make a solid of a basic shape.
    fn primitive_op(&mut self, spec: &Spec, a: &[Value]) -> Vec<Value> {
        match spec.name {
            "Box" | "Wedge" => {
                let size = [num(&a[1]), num(&a[2]), num(&a[3])].map(|v| v.unwrap_or(0.0));
                one(match vec3(&a[0]) {
                    // The corner is the low one; the history places by centre.
                    Some(corner) if size.iter().all(|v| v.is_finite() && *v > 0.0) => {
                        let center = corner + DVec3::from_array(size) * 0.5;
                        let place = placed(center);
                        self.primitive(if spec.name == "Box" {
                            solid_history::box_op(place, size[0], size[1], size[2])
                        } else {
                            solid_history::wedge_op(place, size[0], size[1], size[2])
                        })
                    }
                    _ => Value::Null,
                })
            }
            "Cylinder" => one(match (vec3(&a[0]), num(&a[1]), num(&a[2])) {
                (Some(c), Some(r), Some(h)) if r > 0.0 && h != 0.0 => {
                    self.primitive(solid_history::cylinder_op(placed(c), r, h))
                }
                _ => Value::Null,
            }),
            "Cone" => one(match (vec3(&a[0]), num(&a[1]), num(&a[2]), num(&a[3])) {
                (Some(c), Some(r), Some(top), Some(h)) if r > 0.0 && top >= 0.0 && h != 0.0 => {
                    self.primitive(solid_history::cone_op(placed(c), r, r, top, h))
                }
                _ => Value::Null,
            }),
            "Sphere" => one(match (vec3(&a[0]), num(&a[1])) {
                (Some(c), Some(r)) if r > 0.0 => {
                    self.primitive(solid_history::sphere_op(placed(c), r))
                }
                _ => Value::Null,
            }),
            "Torus" => one(match (vec3(&a[0]), num(&a[1]), num(&a[2])) {
                (Some(c), Some(r), Some(tube)) if tube > 0.0 && tube < r => {
                    self.primitive(solid_history::torus_op(placed(c), r, tube))
                }
                _ => Value::Null,
            }),
            "Pyramid" => {
                let sides = num(&a[4]).unwrap_or(0.0).round();
                one(match (vec3(&a[0]), num(&a[1]), num(&a[2]), num(&a[3])) {
                    (Some(c), Some(r), Some(top), Some(h))
                        if r > 0.0 && top >= 0.0 && h != 0.0 && (3.0..=32.0).contains(&sides) =>
                    {
                        self.primitive(solid_history::pyramid_op(
                            placed(c),
                            r,
                            top,
                            h,
                            sides as usize,
                            false,
                        ))
                    }
                    _ => Value::Null,
                })
            }
            _ => Vec::new(),
        }
    }

    /// The nodes that place an image or a PDF page.
    fn attachment_op(&mut self, spec: &Spec, a: &[Value]) -> Vec<Value> {
        match spec.name {
            "Raster Image" | "Embedded Image" => {
                use crate::modules::draw::draw::raster_image::ImageCommand;
                let (path, width) = (text(&a[0]), num(&a[2]).unwrap_or(0.0));
                let Some(point) = vec3(&a[1]).filter(|_| width > 0.0 && !path.is_empty()) else {
                    return one(Value::Null);
                };
                let kind = if spec.name == "Raster Image" {
                    FileKind::ImageSize
                } else {
                    FileKind::Image
                };
                let read = self.app.graph_file(
                    self.i,
                    kind,
                    std::path::PathBuf::from(&path),
                    &mut self.tasks,
                );
                let command = match read {
                    Some(FileContent::ImageSize(Some((w, h)))) => ImageCommand::new(path, w, h),
                    Some(FileContent::Image(Some(image))) => {
                        ImageCommand::new_embedded((*image).clone())
                    }
                    _ => return one(Value::Null),
                };
                one(self.drive(Box::new(command), None, &[point, point + DVec3::X * width]))
            }
            "PDF Underlay" => {
                let (path, page, scale) = (text(&a[0]), text(&a[1]), num(&a[3]).unwrap_or(1.0));
                let Some(point) = vec3(&a[2]).filter(|_| scale > 0.0 && !path.is_empty()) else {
                    return one(Value::Null);
                };
                if !self
                    .app
                    .graph_path_allowed(self.i, std::path::Path::new(&path))
                {
                    return one(Value::Null);
                }
                let kind = document::entities::UnderlayType::Pdf;
                let pages = crate::modules::insert::pdf_attach::underlays_for_pages(
                    kind,
                    &[page],
                    point,
                    scale,
                    0.0,
                );
                let before: std::collections::HashSet<Handle> = self
                    .scene()
                    .session.document
                    .entities()
                    .map(|e| e.common().handle)
                    .collect();
                let i = self.i;
                // Without automatic placement the pages are placed at once.
                let _ = self
                    .app
                    .attach_pdf_pages(i, "PDFATTACH".into(), kind, &path, pages, false);
                let added: Vec<Handle> = self
                    .scene()
                    .session.document
                    .entities()
                    .map(|e| e.common().handle)
                    .filter(|h| !before.contains(h))
                    .collect();
                one(added.into_iter().fold(Value::Null, |_, h| self.created(h)))
            }
            _ => Vec::new(),
        }
    }
}
