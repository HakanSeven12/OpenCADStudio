use crate::t;
use document::entities::{RasterImage, Wipeout};

use crate::entities::common::{
    center_grip, edit_angle_prop as edit_angle, edit_prop as edit, parse_angle_deg, parse_prop,
    ro_prop as ro, square_grip, PropKind,
};
use crate::entities::traits::{Grippable, PropertyEditable, RenderConvertible, Transformable};
use crate::entities::transform::EntityTransform;
use crate::display::render_entity::{RenderEntity, RenderObject};
use crate::entities::object::{GripApply, GripDef, PropSection, PropValue, Property};
use crate::display::wire_model::SnapHint;

// ── Shared geometry helpers ───────────────────────────────────────────────────

/// The four world-space corners of an image/wipeout (the codec's
/// `corners()`) as plain arrays, counter-clockwise from the origin:
/// origin, +U·W, +U·W+V·H, +V·H.
pub fn world_corners(corners: [document::types::Vector3; 4]) -> [[f64; 3]; 4] {
    corners.map(|c| [c.x, c.y, c.z])
}

/// Rectangle border + X diagonals — used as a placeholder for images.
pub fn image_wire(corners: [[f64; 3]; 4], with_x: bool) -> Vec<[f64; 3]> {
    let [p0, p1, p2, p3] = corners;
    let mut pts = vec![p0, p1, p2, p3, p0];
    if with_x {
        pts.push([f64::NAN; 3]);
        pts.push(p0);
        pts.push(p2);
        pts.push([f64::NAN; 3]);
        pts.push(p1);
        pts.push(p3);
    }
    pts
}

/// The clip boundary of a raster image in drawing pixel units (x along the
/// u-vector, y along the v-vector, 0 at the insertion corner), or `None`
/// when the image shows unclipped. The stored boundary is in raster space:
/// pixel centres at whole numbers, row 0 at the top — the frame edge is at
/// -0.5, so a stored `(x, y)` sits at `(x + 0.5, h - y - 0.5)`. Clipping
/// shows only while both the clip state and the display flag are on (the
/// OFF option clears the flag and keeps the state).
pub fn image_clip_polygon(img: &RasterImage) -> Option<Vec<[f64; 2]>> {
    use document::entities::{ClipType, ImageDisplayFlags};
    if !img.clipping_enabled || !img.flags.contains(ImageDisplayFlags::USE_CLIPPING_BOUNDARY) {
        return None;
    }
    let h = img.size.y;
    let at = |x: f64, y: f64| [x + 0.5, h - y - 0.5];
    let cb = &img.clip_boundary;
    match cb.clip_type {
        ClipType::Rectangular if cb.vertices.len() >= 2 => {
            let (a, b) = (cb.vertices[0], cb.vertices[1]);
            Some(vec![at(a.x, a.y), at(b.x, a.y), at(b.x, b.y), at(a.x, b.y)])
        }
        ClipType::Polygonal if cb.vertices.len() >= 3 => {
            let mut poly: Vec<[f64; 2]> = cb.vertices.iter().map(|v| at(v.x, v.y)).collect();
            // The stored polygon repeats its first vertex at the end.
            if poly.len() > 3 && poly.first() == poly.last() {
                poly.pop();
            }
            Some(poly)
        }
        _ => None,
    }
}

/// World point → raster clip space (the inverse of `image_clip_polygon`'s
/// mapping), for the clip commands.
pub fn image_world_to_clip(img: &RasterImage, p: [f64; 3]) -> document::types::Vector2 {
    let (u, v) = (&img.u_vector, &img.v_vector);
    let d = [p[0] - img.insertion_point.x, p[1] - img.insertion_point.y];
    // Solve d = a·u + b·v in the image plane (x/y components).
    let det = u.x * v.y - u.y * v.x;
    let (a, b) = if det.abs() > 1e-300 {
        (
            (d[0] * v.y - d[1] * v.x) / det,
            (u.x * d[1] - u.y * d[0]) / det,
        )
    } else {
        (0.0, 0.0)
    };
    document::types::Vector2::new(a - 0.5, img.size.y - b - 0.5)
}

pub fn reflect_vec3(vx: &mut f64, vy: &mut f64, ax: f64, ay: f64, len2: f64) {
    let dot = *vx * ax + *vy * ay;
    *vx = 2.0 * dot * ax / len2 - *vx;
    *vy = 2.0 * dot * ay / len2 - *vy;
}

// ── RasterImage ───────────────────────────────────────────────────────────────

impl Grippable for RasterImage {
    fn grips(&self) -> Vec<GripDef> {
        let corners = world_corners(self.corners());
        vec![
            square_grip(0, glam::DVec3::from(corners[0])),
            center_grip(1, glam::DVec3::from(corners[1])),
            center_grip(2, glam::DVec3::from(corners[2])),
            center_grip(3, glam::DVec3::from(corners[3])),
        ]
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        if grip_id == 0 {
            match apply {
                GripApply::Translate(d) => {
                    self.insertion_point.x += d.x;
                    self.insertion_point.y += d.y;
                    self.insertion_point.z += d.z;
                }
                GripApply::Absolute(p) => {
                    self.insertion_point.x = p.x;
                    self.insertion_point.y = p.y;
                    self.insertion_point.z = p.z;
                }
            }
            return;
        }
        // Corner grips 1-3 scale the image about the opposite corner and keep
        // its aspect ratio: the scale is the dragged point's projection on the
        // diagonal (#4976).
        let corners = world_corners(self.corners()).map(glam::DVec3::from);
        let Some(&current) = corners.get(grip_id) else {
            return;
        };
        let target = match apply {
            GripApply::Translate(delta) => current + delta,
            GripApply::Absolute(point) => point,
        };
        let anchor = corners[(grip_id + 2) % 4];
        let diagonal = current - anchor;
        let length2 = diagonal.length_squared();
        if length2 <= f64::EPSILON {
            return;
        }
        let scale = (target - anchor).dot(diagonal) / length2;
        if !scale.is_finite() || scale <= 1e-9 {
            return;
        }
        let insertion = glam::DVec3::new(
            self.insertion_point.x,
            self.insertion_point.y,
            self.insertion_point.z,
        );
        let moved = anchor + (insertion - anchor) * scale;
        self.insertion_point.x = moved.x;
        self.insertion_point.y = moved.y;
        self.insertion_point.z = moved.z;
        for v in [&mut self.u_vector, &mut self.v_vector] {
            v.x *= scale;
            v.y *= scale;
            v.z *= scale;
        }
    }
}

impl PropertyEditable for RasterImage {
    fn geometry_properties(&self, _text_style_names: &[String]) -> Vec<PropSection> {
        let rotation_deg = self.u_vector.y.atan2(self.u_vector.x).to_degrees();
        let scale = self.u_vector.length();
        let show_image = self
            .flags
            .contains(document::entities::ImageDisplayFlags::SHOW_IMAGE);
        let show_clipped = self
            .flags
            .contains(document::entities::ImageDisplayFlags::USE_CLIPPING_BOUNDARY);
        let clip_inverted = self.clip_boundary.clip_mode == document::entities::ClipMode::Inside;
        let transparent = self
            .flags
            .contains(document::entities::ImageDisplayFlags::TRANSPARENCY_ON);
        let whole = |label: &str, field: &'static str, value: u8| Property {
            label: t!(label).into_owned(),
            field,
            value: PropValue::EditText(value.to_string()),
        };
        vec![
            PropSection {
                title: t!("Image Adjust").into_owned(),
                props: vec![
                    whole("Brightness", "ri_bright", self.brightness),
                    whole("Contrast", "ri_contrast", self.contrast),
                    whole("Fade", "ri_fade", self.fade),
                ],
            },
            PropSection {
                title: t!("Geometry").into_owned(),
                props: vec![
                    edit(t!("Position X").as_ref(), "ri_ox", self.insertion_point.x),
                    edit(t!("Position Y").as_ref(), "ri_oy", self.insertion_point.y),
                    edit(t!("Position Z").as_ref(), "ri_oz", self.insertion_point.z),
                    ro(
                        t!("Rotation").as_ref(),
                        "ri_rotation",
                        crate::entities::common::format_angle(rotation_deg.to_radians()),
                    ),
                    ro(
                        t!("Width").as_ref(),
                        "ri_width",
                        crate::entities::common::format_length(self.width()),
                    ),
                    ro(
                        t!("Height").as_ref(),
                        "ri_height",
                        crate::entities::common::format_length(self.height()),
                    ),
                    ro(t!("Scale").as_ref(), "ri_scale", format!("{:.4}", scale)),
                ],
            },
            PropSection {
                title: t!("Misc").into_owned(),
                props: vec![
                    ro(t!("Name").as_ref(), "ri_name", self.file_name().to_string()),
                    // The picture's own transparent pixels (TRANSPARENCY);
                    // the entity transparency is in General.
                    Property {
                        label: t!("Transparency").into_owned(),
                        field: "ri_transparent",
                        value: PropValue::BoolToggle {
                            field: "ri_transparent",
                            value: transparent,
                        },
                    },
                    Property {
                        label: t!("Show image").into_owned(),
                        field: "ri_show_image",
                        value: PropValue::BoolToggle {
                            field: "ri_show_image",
                            value: show_image,
                        },
                    },
                    Property {
                        label: t!("Show clipped").into_owned(),
                        field: "ri_show_clipped",
                        value: PropValue::BoolToggle {
                            field: "ri_show_clipped",
                            value: show_clipped,
                        },
                    },
                    Property {
                        label: t!("Clip inverted").into_owned(),
                        field: "ri_clip_inverted",
                        value: PropValue::BoolToggle {
                            field: "ri_clip_inverted",
                            value: clip_inverted,
                        },
                    },
                ],
            },
        ]
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        match field {
            "ri_show_image" => {
                let on = if value == "toggle" {
                    !self
                        .flags
                        .contains(document::entities::ImageDisplayFlags::SHOW_IMAGE)
                } else {
                    value == "true"
                };
                self.set_visible(on);
                return;
            }
            "ri_transparent" => {
                let on = if value == "toggle" {
                    !self
                        .flags
                        .contains(document::entities::ImageDisplayFlags::TRANSPARENCY_ON)
                } else {
                    value == "true"
                };
                self.flags
                    .set(document::entities::ImageDisplayFlags::TRANSPARENCY_ON, on);
                return;
            }
            "ri_show_clipped" => {
                let on = if value == "toggle" {
                    !self
                        .flags
                        .contains(document::entities::ImageDisplayFlags::USE_CLIPPING_BOUNDARY)
                } else {
                    value == "true"
                };
                if on {
                    self.flags |= document::entities::ImageDisplayFlags::USE_CLIPPING_BOUNDARY;
                } else {
                    self.flags &= !document::entities::ImageDisplayFlags::USE_CLIPPING_BOUNDARY;
                }
                return;
            }
            "ri_clip_inverted" => {
                let on = if value == "toggle" {
                    self.clip_boundary.clip_mode != document::entities::ClipMode::Inside
                } else {
                    value == "true"
                };
                self.clip_boundary.clip_mode = if on {
                    document::entities::ClipMode::Inside
                } else {
                    document::entities::ClipMode::Outside
                };
                return;
            }
            _ => {}
        }
        let kind = match field {
            "ri_bright" | "ri_contrast" | "ri_fade" => crate::entities::common::PropKind::Factor,
            _ => crate::entities::common::PropKind::Length,
        };
        let Some(v) = crate::entities::common::parse_prop(value, kind) else {
            return;
        };
        match field {
            "ri_ox" => self.insertion_point.x = v,
            "ri_oy" => self.insertion_point.y = v,
            "ri_oz" => self.insertion_point.z = v,
            // Out-of-range values are refused before they get here.
            "ri_bright" if (0.0..=100.0).contains(&v) => self.brightness = v as u8,
            "ri_contrast" if (0.0..=100.0).contains(&v) => self.contrast = v as u8,
            "ri_fade" if (0.0..=100.0).contains(&v) => self.fade = v as u8,
            _ => {}
        }
    }
}

impl Transformable for RasterImage {
    fn apply_transform(&mut self, t: &EntityTransform) {
        crate::entities::transform::apply_standard_entity_transform(
            self,
            t,
            |entity, p1, p2| {
                crate::entities::transform::reflect_xy_point(
                    &mut entity.insertion_point.x,
                    &mut entity.insertion_point.y,
                    p1,
                    p2,
                );
                let ax = p2.x - p1.x;
                let ay = p2.y - p1.y;
                let len2 = ax * ax + ay * ay;
                if len2 > 1e-12 {
                    reflect_vec3(&mut entity.u_vector.x, &mut entity.u_vector.y, ax, ay, len2);
                    reflect_vec3(&mut entity.v_vector.x, &mut entity.v_vector.y, ax, ay, len2);
                }
            },
        );
    }
}

// ── Wipeout ───────────────────────────────────────────────────────────────────

/// Whether the wipeout hides what lies behind it: Show image and Show
/// clipped on, Background transparency off.
pub fn wipeout_masks(wipeout: &Wipeout) -> bool {
    use document::entities::WipeoutDisplayFlags as Flags;
    wipeout.flags.contains(Flags::SHOW_IMAGE)
        && wipeout.flags.contains(Flags::USE_CLIPPING_BOUNDARY)
        && wipeout.clipping_enabled
        && !wipeout.flags.contains(Flags::TRANSPARENCY_ON)
}

pub fn wipeout_is_polygonal(wipeout: &Wipeout) -> bool {
    wipeout.clipping_enabled
        && wipeout.clip_boundary_vertices.len() >= 3
        && matches!(
            wipeout.clip_type,
            document::entities::WipeoutClipType::Polygonal
        )
}

pub fn wipeout_plane(wipeout: &Wipeout) -> ocs_geom::space::Plane {
    ocs_geom::space::Plane::from_axes(
        [
            wipeout.insertion_point.x,
            wipeout.insertion_point.y,
            wipeout.insertion_point.z,
        ],
        [wipeout.u_vector.x, wipeout.u_vector.y, wipeout.u_vector.z],
        [wipeout.v_vector.x, wipeout.v_vector.y, wipeout.v_vector.z],
    )
}

pub fn wipeout_boundary(wipeout: &Wipeout) -> Vec<[f64; 3]> {
    if wipeout_is_polygonal(wipeout) {
        wipeout
            .world_boundary_vertices()
            .into_iter()
            .map(|point| [point.x, point.y, point.z])
            .collect()
    } else {
        world_corners(wipeout.corners()).to_vec()
    }
}

pub fn wipeout_world_to_clip(wipeout: &Wipeout, world: [f64; 3]) -> Option<document::types::Vector2> {
    let [x, y] = wipeout_plane(wipeout).project(world)?;
    Some(document::types::Vector2::new(
        x - wipeout.size.x * 0.5,
        wipeout.size.y * 0.5 - y,
    ))
}

/// STRETCH for a wipeout: its frame corners for which `in_window` holds move
/// by `delta`, the rest stay. A wipeout with every corner inside moves whole;
/// a rectangular frame becomes the same four corner polygon first, so one
/// corner can move on its own. Returns whether anything moved.
pub fn stretch_wipeout(
    wipeout: &mut Wipeout,
    in_window: &dyn Fn(f64, f64) -> bool,
    delta: glam::DVec3,
) -> bool {
    let boundary = wipeout_boundary(wipeout);
    let inside: Vec<bool> = boundary.iter().map(|p| in_window(p[0], p[1])).collect();
    if !inside.contains(&true) {
        return false;
    }
    if !inside.contains(&false) {
        wipeout.insertion_point.x += delta.x;
        wipeout.insertion_point.y += delta.y;
        wipeout.insertion_point.z += delta.z;
        return true;
    }
    let mut clip = Vec::with_capacity(boundary.len() + 1);
    for (point, moves) in boundary.iter().zip(&inside) {
        let target = if *moves {
            [point[0] + delta.x, point[1] + delta.y, point[2] + delta.z]
        } else {
            *point
        };
        let Some(vertex) = wipeout_world_to_clip(wipeout, target) else {
            return false;
        };
        clip.push(vertex);
    }
    if !wipeout_is_polygonal(wipeout) {
        // Closed like a polygon drawn here: the first corner repeats.
        clip.push(clip[0]);
        wipeout.clip_type = document::entities::WipeoutClipType::Polygonal;
        wipeout.clipping_enabled = true;
    }
    wipeout.clip_boundary_vertices = clip;
    true
}

impl RenderConvertible for Wipeout {
    fn to_render(&self, _document: &document::Document) -> Option<RenderEntity> {
        let boundary = wipeout_boundary(self);
        let mut pts = boundary.clone();
        if let Some(&first) = pts.first() {
            pts.push(first);
        }

        Some(RenderEntity {
            // Picked on its frame only; the masked area selects nothing.
            pick_tris: vec![],
            object: RenderObject::Lines(pts),
            snap_pts: boundary
                .iter()
                .map(|point| (glam::DVec3::from(*point), SnapHint::Endpoint))
                .collect(),
            tangent_geoms: vec![],
            key_vertices: boundary,
            fill_tris: vec![],
        })
    }
}

impl Grippable for Wipeout {
    fn grips(&self) -> Vec<GripDef> {
        if wipeout_is_polygonal(self) {
            // One grip per corner: the repeated closing point has none.
            let mut boundary = wipeout_boundary(self);
            if boundary.len() > 3 && boundary.first() == boundary.last() {
                boundary.pop();
            }
            boundary
                .into_iter()
                .enumerate()
                .map(|(i, point)| square_grip(i, glam::DVec3::from(point)))
                .collect()
        } else {
            let corners = world_corners(self.corners());
            vec![
                square_grip(0, glam::DVec3::from(corners[0])),
                center_grip(1, glam::DVec3::from(corners[1])),
                center_grip(2, glam::DVec3::from(corners[2])),
                center_grip(3, glam::DVec3::from(corners[3])),
            ]
        }
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        if wipeout_is_polygonal(self) {
            if let Some(current) = self.world_boundary_vertices().get(grip_id) {
                let current_world = [current.x, current.y, current.z];
                let new_w = match apply {
                    GripApply::Translate(d) => [
                        current_world[0] + d.x,
                        current_world[1] + d.y,
                        current_world[2] + d.z,
                    ],
                    GripApply::Absolute(p) => [p.x, p.y, p.z],
                };
                if let Some(clip) = wipeout_world_to_clip(self, new_w) {
                    let closes = self.clip_boundary_vertices.len() > 3
                        && self.clip_boundary_vertices.first()
                            == self.clip_boundary_vertices.last();
                    self.clip_boundary_vertices[grip_id] = clip;
                    // The first corner is repeated to close the boundary.
                    if grip_id == 0 && closes {
                        if let Some(last) = self.clip_boundary_vertices.last_mut() {
                            *last = clip;
                        }
                    }
                }
            }
            return;
        }

        let corners = wipeout_boundary(self);
        let Some(current) = corners.get(grip_id).copied() else {
            return;
        };
        let target = match apply {
            GripApply::Translate(delta) => glam::DVec3::from(current) + delta,
            GripApply::Absolute(point) => point,
        };
        let u_hat =
            glam::DVec3::new(self.u_vector.x, self.u_vector.y, self.u_vector.z).normalize_or_zero();
        let v_hat =
            glam::DVec3::new(self.v_vector.x, self.v_vector.y, self.v_vector.z).normalize_or_zero();
        if u_hat == glam::DVec3::ZERO || v_hat == glam::DVec3::ZERO {
            return;
        }
        let resize_plane =
            ocs_geom::space::Plane::from_axes([0.0; 3], u_hat.to_array(), v_hat.to_array());
        let (width, height, insertion) = match grip_id {
            0 => {
                let fixed = glam::DVec3::from(corners[2]);
                let Some([width, height]) =
                    resize_plane.project_vector((fixed - target).to_array())
                else {
                    return;
                };
                (width, height, target)
            }
            1 => {
                let fixed = glam::DVec3::from(corners[3]);
                let Some([width, neg_height]) =
                    resize_plane.project_vector((target - fixed).to_array())
                else {
                    return;
                };
                let height = -neg_height;
                (width, height, fixed - v_hat * height)
            }
            2 => {
                let fixed = glam::DVec3::from(corners[0]);
                let Some([width, height]) =
                    resize_plane.project_vector((target - fixed).to_array())
                else {
                    return;
                };
                (width, height, fixed)
            }
            3 => {
                let fixed = glam::DVec3::from(corners[1]);
                let Some([neg_width, height]) =
                    resize_plane.project_vector((target - fixed).to_array())
                else {
                    return;
                };
                let width = -neg_width;
                (width, height, fixed - u_hat * width)
            }
            _ => return,
        };
        if width.abs() > 1e-9 && height.abs() > 1e-9 {
            self.insertion_point =
                document::types::Vector3::new(insertion.x, insertion.y, insertion.z);
            let sx = self.size.x.abs().max(1e-9);
            let sy = self.size.y.abs().max(1e-9);
            self.u_vector = document::types::Vector3::new(
                u_hat.x * width / sx,
                u_hat.y * width / sx,
                u_hat.z * width / sx,
            );
            self.v_vector = document::types::Vector3::new(
                v_hat.x * height / sy,
                v_hat.y * height / sy,
                v_hat.z * height / sy,
            );
        }
    }
}

impl PropertyEditable for Wipeout {
    fn geometry_properties(&self, _text_style_names: &[String]) -> Vec<PropSection> {
        let show_image = self
            .flags
            .contains(document::entities::WipeoutDisplayFlags::SHOW_IMAGE);
        let show_clipped = self
            .flags
            .contains(document::entities::WipeoutDisplayFlags::USE_CLIPPING_BOUNDARY);
        let bg_transparency = self
            .flags
            .contains(document::entities::WipeoutDisplayFlags::TRANSPARENCY_ON);
        let width = self.width();
        let height = self.height();
        let rotation = self.u_vector.y.atan2(self.u_vector.x).to_degrees();
        // The reference shows a wipeout's image adjustment but does not
        // let it be edited (the palette's fields are read-only).
        let whole = |label: &str, field: &'static str, value: u8| Property {
            label: t!(label).into_owned(),
            field,
            value: PropValue::ReadOnly(value.to_string()),
        };
        let toggle = |label: &str, field: &'static str, value: bool| Property {
            label: t!(label).into_owned(),
            field,
            value: PropValue::BoolToggle { field, value },
        };
        vec![
            PropSection {
                title: t!("Image Adjust").into_owned(),
                props: vec![
                    whole("Brightness", "wo_brightness", self.brightness),
                    whole("Contrast", "wo_contrast", self.contrast),
                    whole("Fade", "wo_fade", self.fade),
                ],
            },
            PropSection {
                title: t!("Geometry").into_owned(),
                props: vec![
                    edit(t!("Position X").as_ref(), "wo_ox", self.insertion_point.x),
                    edit(t!("Position Y").as_ref(), "wo_oy", self.insertion_point.y),
                    edit(t!("Position Z").as_ref(), "wo_oz", self.insertion_point.z),
                    edit_angle(t!("Rotation").as_ref(), "wo_rotation", rotation),
                    edit(t!("Width").as_ref(), "wo_width", width),
                    edit(t!("Height").as_ref(), "wo_height", height),
                    edit(t!("Scale").as_ref(), "wo_scale", 1.0),
                ],
            },
            PropSection {
                title: t!("Misc").into_owned(),
                props: vec![
                    toggle("Show image", "wo_show_image", show_image),
                    toggle("Show clipped", "wo_show_clipped", show_clipped),
                    toggle(
                        "Background transparency",
                        "wo_bg_transparency",
                        bg_transparency,
                    ),
                ],
            },
            // The transparent colour of a bitonal image; a wipeout has none.
            PropSection {
                title: t!("Misc").into_owned(),
                props: vec![ro(
                    t!("Transparency Color").as_ref(),
                    "wo_transparency_color",
                    "",
                )],
            },
        ]
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        use document::entities::WipeoutDisplayFlags as Flags;
        let flag = match field {
            "wo_show_image" => Some(Flags::SHOW_IMAGE),
            "wo_show_clipped" => Some(Flags::USE_CLIPPING_BOUNDARY),
            "wo_bg_transparency" => Some(Flags::TRANSPARENCY_ON),
            _ => None,
        };
        if let Some(flag) = flag {
            let on = if value == "toggle" {
                !self.flags.contains(flag)
            } else {
                value == "true"
            };
            self.flags.set(flag, on);
            if flag == Flags::USE_CLIPPING_BOUNDARY {
                self.clipping_enabled = on;
            }
            return;
        }
        if field == "wo_scale" {
            // Scale about the insertion point; the row reads 1 again after.
            if let Some(factor) = parse_prop(value, PropKind::Factor)
                .filter(|factor| factor.is_finite() && *factor > 0.0)
            {
                for vector in [&mut self.u_vector, &mut self.v_vector] {
                    vector.x *= factor;
                    vector.y *= factor;
                    vector.z *= factor;
                }
            }
            return;
        }
        if field == "wo_rotation" {
            let Some(target_degrees) = parse_angle_deg(value).filter(|value| value.is_finite())
            else {
                return;
            };
            let u = glam::DVec3::new(self.u_vector.x, self.u_vector.y, self.u_vector.z);
            let v = glam::DVec3::new(self.v_vector.x, self.v_vector.y, self.v_vector.z);
            let normal = u.cross(v).normalize_or_zero();
            if normal.length_squared() <= 1e-18 || normal.z.abs() <= 1e-12 {
                return;
            }
            let target_radians = target_degrees.to_radians();
            let horizontal = glam::DVec3::new(target_radians.cos(), target_radians.sin(), 0.0);
            let target = (normal.z * horizontal - normal.dot(horizontal) * glam::DVec3::Z)
                * normal.z.signum();
            let direction = u.normalize_or_zero();
            let target = target.normalize_or_zero();
            if direction == glam::DVec3::ZERO || target == glam::DVec3::ZERO {
                return;
            }
            let angle = normal
                .dot(direction.cross(target))
                .atan2(direction.dot(target));
            let rotation = glam::DQuat::from_axis_angle(normal, angle);
            let u = rotation * u;
            let v = rotation * v;
            self.u_vector = document::types::Vector3::new(u.x, u.y, u.z);
            self.v_vector = document::types::Vector3::new(v.x, v.y, v.z);
            return;
        }

        let Some(v) = parse_prop(value, PropKind::Length).filter(|value| value.is_finite()) else {
            return;
        };
        match field {
            "wo_ox" => self.insertion_point.x = v,
            "wo_oy" => self.insertion_point.y = v,
            "wo_oz" => self.insertion_point.z = v,
            "wo_width" if v > 0.0 => {
                let current = self.width();
                if current > 1e-9 {
                    let scale = v / current;
                    self.u_vector.x *= scale;
                    self.u_vector.y *= scale;
                    self.u_vector.z *= scale;
                }
            }
            "wo_height" if v > 0.0 => {
                let current = self.height();
                if current > 1e-9 {
                    let scale = v / current;
                    self.v_vector.x *= scale;
                    self.v_vector.y *= scale;
                    self.v_vector.z *= scale;
                }
            }
            _ => {}
        }
    }
}

impl Transformable for Wipeout {
    fn apply_transform(&mut self, t: &EntityTransform) {
        crate::entities::transform::apply_standard_entity_transform(
            self,
            t,
            |entity, p1, p2| {
                crate::entities::transform::reflect_xy_point(
                    &mut entity.insertion_point.x,
                    &mut entity.insertion_point.y,
                    p1,
                    p2,
                );
                let ax = p2.x - p1.x;
                let ay = p2.y - p1.y;
                let len2 = ax * ax + ay * ay;
                if len2 > 1e-12 {
                    reflect_vec3(&mut entity.u_vector.x, &mut entity.u_vector.y, ax, ay, len2);
                    reflect_vec3(&mut entity.v_vector.x, &mut entity.v_vector.y, ax, ay, len2);
                }
            },
        );
    }
}

#[cfg(test)]
mod wipeout_property_tests {
    use super::*;

    #[test]
    fn rotation_reaches_the_requested_angle_for_mirrored_and_tilted_frames() {
        for (u, v, target) in [
            ([1.0, 0.0, 0.0], [0.0, -1.0, 0.0], 90.0),
            ([1.0, 0.0, 1.0], [0.0, 1.0, 0.0], 45.0),
        ] {
            let mut wipeout = Wipeout::new();
            wipeout.u_vector = document::types::Vector3::new(u[0], u[1], u[2]);
            wipeout.v_vector = document::types::Vector3::new(v[0], v[1], v[2]);
            let lengths = (wipeout.u_vector.length(), wipeout.v_vector.length());

            wipeout.apply_geom_prop("wo_rotation", &target.to_string());

            let angle = wipeout
                .u_vector
                .y
                .atan2(wipeout.u_vector.x)
                .to_degrees()
                .rem_euclid(360.0);
            assert!(
                (angle - target).abs() < 1e-9,
                "target={target} actual={angle}"
            );
            assert!((wipeout.u_vector.length() - lengths.0).abs() < 1e-12);
            assert!((wipeout.v_vector.length() - lengths.1).abs() < 1e-12);
        }
    }
}
