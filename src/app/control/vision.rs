use crate::app::OpenCADStudio;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// 5x7 bitmapped font glyphs for digits '0' through '9'
const DIGITS_5X7: [[u8; 7]; 10] = [
    [
        0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
    ], // 0
    [
        0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
    ], // 1
    [
        0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
    ], // 2
    [
        0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
    ], // 3
    [
        0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
    ], // 4
    [
        0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
    ], // 5
    [
        0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
    ], // 6
    [
        0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
    ], // 7
    [
        0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
    ], // 8
    [
        0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
    ], // 9
];

/// Draw a Set-of-Marks badge at `(center_x, center_y)` onto `image`.
pub(crate) fn draw_som_badge(
    image: &mut image::RgbaImage,
    center_x: i32,
    center_y: i32,
    tag: usize,
    selected: bool,
) {
    let tag_str = tag.to_string();
    let num_digits = tag_str.len();
    if num_digits == 0 {
        return;
    }
    let text_w = num_digits * 5 + (num_digits - 1);
    let badge_w = (text_w + 8) as i32;
    let badge_h = 13i32;

    let img_w = image.width() as i32;
    let img_h = image.height() as i32;

    // Anchor badge slightly above the center anchor point if possible
    let x0 = (center_x - badge_w / 2).clamp(1, (img_w - badge_w - 1).max(1));
    let y0 = (center_y - badge_h - 2).clamp(1, (img_h - badge_h - 1).max(1));

    let (bg, border, text_col) = if selected {
        (
            image::Rgba([0, 230, 255, 245]), // Electric cyan
            image::Rgba([0, 60, 80, 255]),
            image::Rgba([0, 0, 0, 255]),
        )
    } else {
        (
            image::Rgba([255, 220, 0, 245]), // Vibrant yellow
            image::Rgba([40, 30, 0, 255]),
            image::Rgba([0, 0, 0, 255]),
        )
    };

    // Fill badge background and border
    for y in y0..(y0 + badge_h) {
        for x in x0..(x0 + badge_w) {
            if x < 0 || x >= img_w || y < 0 || y >= img_h {
                continue;
            }
            let is_border = x == x0 || x == x0 + badge_w - 1 || y == y0 || y == y0 + badge_h - 1;
            let col = if is_border { border } else { bg };
            image.put_pixel(x as u32, y as u32, col);
        }
    }

    // Draw digits
    let mut cur_x = x0 + 4;
    let cur_y = y0 + 3;
    for ch in tag_str.chars() {
        if let Some(digit) = ch.to_digit(10) {
            let d = digit as usize;
            if d < 10 {
                for r in 0..7 {
                    let row_bits = DIGITS_5X7[d][r];
                    for c in 0..5 {
                        if (row_bits & (1 << (4 - c))) != 0 {
                            let px = cur_x + c;
                            let py = cur_y + r as i32;
                            if px >= 0 && px < img_w && py >= 0 && py < img_h {
                                image.put_pixel(px as u32, py as u32, text_col);
                            }
                        }
                    }
                }
            }
        }
        cur_x += 6;
    }

    // Small 3x3 indicator dot at the center anchor
    let dot_col = if selected {
        image::Rgba([0, 230, 255, 255])
    } else {
        image::Rgba([255, 60, 0, 255])
    };
    for dy in -1..=1 {
        for dx in -1..=1 {
            let px = center_x + dx;
            let py = center_y + dy;
            if px >= 0 && px < img_w && py >= 0 && py < img_h {
                image.put_pixel(px as u32, py as u32, dot_col);
            }
        }
    }
}

pub(crate) struct VisionGrounding {
    pub viewport_world_bounds: Value,
    pub camera: Value,
    pub target_plane: Value,
    pub pixel_to_world_matrix: [f64; 6],
    pub world_to_pixel_matrix: [f64; 6],
    pub visible_entities: Vec<Value>,
}

struct GroundingCandidate {
    handle: document::Handle,
    entity_type: &'static str,
    layer: String,
    owner: document::Handle,
    space: Option<String>,
    viewport: Option<document::Handle>,
    screen_pixel: [i32; 2],
    screen_bounds: [i32; 4],
    world_center: [f64; 3],
    selected: bool,
    area: f32,
}

fn build_space_names(scene: &crate::scene::Scene) -> rustc_hash::FxHashMap<document::Handle, String> {
    scene
        .session.document
        .block_records
        .iter()
        .map(|record| (record.handle, record.name.clone()))
        .collect()
}

fn candidate_area(s_min_x: i32, s_min_y: i32, s_max_x: i32, s_max_y: i32) -> f32 {
    // An unbounded entity (XLINE, RAY) projects to saturated i32
    // corners, whose difference overflows i32.
    let width = (f64::from(s_max_x) - f64::from(s_min_x)).abs();
    let height = (f64::from(s_max_y) - f64::from(s_min_y)).abs();
    (width * height) as f32
}

fn make_candidate(
    entity: &document::EntityType,
    space_names: &rustc_hash::FxHashMap<document::Handle, String>,
    viewport: Option<document::Handle>,
    screen_pixel: [i32; 2],
    screen_bounds: [i32; 4],
    world_center: [f64; 3],
    selected: bool,
) -> GroundingCandidate {
    let common = entity.common();
    let owner = common.owner_handle;
    GroundingCandidate {
        handle: common.handle,
        entity_type: crate::entities::names::ui_name(entity),
        layer: common.layer.clone(),
        owner,
        space: space_names.get(&owner).cloned(),
        viewport,
        screen_pixel,
        screen_bounds,
        world_center,
        selected,
        area: candidate_area(
            screen_bounds[0],
            screen_bounds[1],
            screen_bounds[2],
            screen_bounds[3],
        ),
    }
}

fn finalize_candidates(
    scene: &crate::scene::Scene,
    mut candidates: Vec<GroundingCandidate>,
) -> Vec<Value> {
    // Selected entities first, direct layout-space entities ahead of viewport-
    // projected ones, then larger visual area first.
    candidates.sort_by(|a, b| {
        b.selected
            .cmp(&a.selected)
            .then_with(|| b.viewport.is_none().cmp(&a.viewport.is_none()))
            .then_with(|| b.area.total_cmp(&a.area))
    });

    candidates.truncate(64);

    candidates
        .into_iter()
        .enumerate()
        .map(|(idx, cand)| {
            let mut obj = json!({
                "tag": idx + 1,
                "handle": format!("{:X}", cand.handle.value()),
                "type": cand.entity_type,
                "layer": cand.layer,
                "owner": format!("{:X}", cand.owner.value()),
                "space": cand.space,
                "constraints": crate::app::automation::constraint_records_json(
                    scene, cand.handle,
                ),
                "screen_pixel": cand.screen_pixel,
                "screen_bounds": cand.screen_bounds,
                "world_center": cand.world_center,
                "selected": cand.selected
            });
            if let Some(vp) = cand.viewport {
                obj["viewport"] = json!(format!("{:X}", vp.value()));
            }
            obj
        })
        .collect()
}

struct CameraFrameInfo {
    viewport_world_bounds: Value,
    camera: Value,
    target_plane: Value,
    pixel_to_world_matrix: [f64; 6],
    world_to_pixel_matrix: [f64; 6],
}

fn camera_frame_info(
    c: &crate::scene::view::camera::Camera,
    vp_rect: iced::Rectangle,
    image_width: u32,
    image_height: u32,
) -> CameraFrameInfo {
    let p_tl = c.pick_on_target_plane(iced::Point::new(0.0, 0.0), vp_rect);
    let p_tr = c.pick_on_target_plane(iced::Point::new(vp_rect.width, 0.0), vp_rect);
    let p_bl = c.pick_on_target_plane(iced::Point::new(0.0, vp_rect.height), vp_rect);
    let p_br = c.pick_on_target_plane(iced::Point::new(vp_rect.width, vp_rect.height), vp_rect);

    let min_x = p_tl.x.min(p_tr.x).min(p_bl.x).min(p_br.x);
    let max_x = p_tl.x.max(p_tr.x).max(p_bl.x).max(p_br.x);
    let min_y = p_tl.y.min(p_tr.y).min(p_bl.y).min(p_br.y);
    let max_y = p_tl.y.max(p_tr.y).max(p_bl.y).max(p_br.y);

    let viewport_world_bounds = json!({
        "min": [min_x, min_y],
        "max": [max_x, max_y]
    });

    let eye = c.eye();
    let target = c.target;
    let normal = (c.rotation * glam::Vec3::NEG_Z).normalize_or(glam::Vec3::Z);
    let target_plane = json!({
        "normal": [normal.x, normal.y, normal.z],
        "origin": [target.x, target.y, target.z],
    });

    let proj_name = match c.projection {
        crate::scene::view::camera::Projection::Orthographic => "Orthographic",
        crate::scene::view::camera::Projection::Perspective => "Perspective",
    };
    let camera = json!({
        "eye": [eye.x, eye.y, eye.z],
        "target": [target.x, target.y, target.z],
        "distance": c.distance,
        "ortho_size": c.ortho_size(),
        "projection": proj_name,
        "fov_y": c.fov_y,
    });

    let d_x = (p_tr - p_tl) / (image_width as f64).max(1.0);
    let d_y = (p_bl - p_tl) / (image_height as f64).max(1.0);

    let m00 = d_x.x;
    let m01 = d_y.x;
    let tx = p_tl.x;
    let m10 = d_x.y;
    let m11 = d_y.y;
    let ty = p_tl.y;

    let det = m00 * m11 - m01 * m10;
    let (inv_m00, inv_m01, inv_m10, inv_m11, inv_tx, inv_ty) = if det.abs() > 1e-12 {
        let inv_m00 = m11 / det;
        let inv_m01 = -m01 / det;
        let inv_m10 = -m10 / det;
        let inv_m11 = m00 / det;
        let inv_tx = -(inv_m00 * tx + inv_m01 * ty);
        let inv_ty = -(inv_m10 * tx + inv_m11 * ty);
        (inv_m00, inv_m01, inv_m10, inv_m11, inv_tx, inv_ty)
    } else {
        (0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
    };

    CameraFrameInfo {
        viewport_world_bounds,
        camera,
        target_plane,
        pixel_to_world_matrix: [m00, m01, m10, m11, tx, ty],
        world_to_pixel_matrix: [inv_m00, inv_m01, inv_m10, inv_m11, inv_tx, inv_ty],
    }
}

fn clamp_screen_i32(v: f64) -> i32 {
    v.round().clamp(i32::MIN as f64, i32::MAX as f64) as i32
}

fn point_in_ring(x: f64, y: f64, ring: &[[f64; 2]]) -> bool {
    let mut inside = false;
    let mut j = ring.len().saturating_sub(1);
    for (i, &[xi, yi]) in ring.iter().enumerate() {
        let [xj, yj] = ring[j];
        let crosses = (yi > y) != (yj > y);
        if crosses {
            let denom = yj - yi;
            if denom.abs() > 1e-12 && x < (xj - xi) * (y - yi) / denom + xi {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Compute pixel dimensions `(width, height)` fitting a `world_w × world_h` box
/// within `max_dimension` (clamped to `256..=4096`), preserving aspect ratio
/// while clamping the minor axis to at least `16` pixels.
pub(crate) fn compute_aspect_fit_dimensions(
    world_w: f64,
    world_h: f64,
    max_dimension: u32,
) -> (u32, u32) {
    let max_dim = max_dimension.clamp(256, 4096);
    let w = world_w.abs().max(1e-9);
    let h = world_h.abs().max(1e-9);
    if w >= h {
        (
            max_dim,
            ((max_dim as f64 * (h / w)).round() as u32).clamp(16, max_dim),
        )
    } else {
        (
            ((max_dim as f64 * (w / h)).round() as u32).clamp(16, max_dim),
            max_dim,
        )
    }
}

pub(crate) fn compute_grounding(
    app: &OpenCADStudio,
    vp_logical_width: f32,
    vp_logical_height: f32,
    image_width: u32,
    image_height: u32,
) -> VisionGrounding {
    let tab = &app.tabs[app.active_tab];
    let c = tab.scene.view_state.camera.borrow();
    let vp_rect = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width: vp_logical_width.max(1.0),
        height: vp_logical_height.max(1.0),
    };
    let frame = camera_frame_info(&c, vp_rect, image_width, image_height);

    let img_w = image_width as f32;
    let img_h = image_height as f32;

    let selected_set: std::collections::HashSet<document::Handle> =
        tab.scene.selected_handles_in_order().into_iter().collect();
    let space_names = build_space_names(&tab.scene);

    let mut candidates = Vec::new();

    for entity in tab.scene.session.document.entities() {
        let handle = entity.common().handle;
        let (b_min, b_max) =
            crate::scene::convert::tess::entity_bounds_in(&tab.scene.session.document, entity);
        let min_dvec = glam::DVec3::from(b_min);
        let max_dvec = glam::DVec3::from(b_max);
        if !min_dvec.is_finite() || !max_dvec.is_finite() {
            continue;
        }
        let center = (min_dvec + max_dvec) * 0.5;
        if let Some(screen_pt) = c.project(center, vp_rect) {
            if screen_pt.x >= 0.0
                && screen_pt.x <= vp_rect.width
                && screen_pt.y >= 0.0
                && screen_pt.y <= vp_rect.height
            {
                let px = (screen_pt.x / vp_rect.width * img_w).round() as i32;
                let py = (screen_pt.y / vp_rect.height * img_h).round() as i32;

                let mut s_min_x = px;
                let mut s_max_x = px;
                let mut s_min_y = py;
                let mut s_max_y = py;

                if let (Some(p0), Some(p1)) =
                    (c.project(min_dvec, vp_rect), c.project(max_dvec, vp_rect))
                {
                    let x0 = (p0.x / vp_rect.width * img_w).round() as i32;
                    let y0 = (p0.y / vp_rect.height * img_h).round() as i32;
                    let x1 = (p1.x / vp_rect.width * img_w).round() as i32;
                    let y1 = (p1.y / vp_rect.height * img_h).round() as i32;
                    s_min_x = x0.min(x1);
                    s_max_x = x0.max(x1);
                    s_min_y = y0.min(y1);
                    s_max_y = y0.max(y1);
                }

                candidates.push(make_candidate(
                    entity,
                    &space_names,
                    None,
                    [px, py],
                    [s_min_x, s_min_y, s_max_x, s_max_y],
                    [center.x, center.y, center.z],
                    selected_set.contains(&handle),
                ));
            }
        }
    }

    let visible_entities = finalize_candidates(&tab.scene, candidates);

    VisionGrounding {
        viewport_world_bounds: frame.viewport_world_bounds,
        camera: frame.camera,
        target_plane: frame.target_plane,
        pixel_to_world_matrix: frame.pixel_to_world_matrix,
        world_to_pixel_matrix: frame.world_to_pixel_matrix,
        visible_entities,
    }
}

/// Compute [`VisionGrounding`] for an offscreen render covering `vis_bounds`
/// (or an arbitrary 3D/twisted `camera_override`) on `layout_block`, gating
/// entities on visibility/plottability and projecting Model Space entities
/// visible through active Paper Space content viewports.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_offscreen_grounding(
    scene: &crate::scene::Scene,
    layout_block: document::Handle,
    vis_bounds: [f64; 4],
    image_width: u32,
    image_height: u32,
    highlight_handles: Option<&rustc_hash::FxHashSet<document::Handle>>,
    require_plottable: bool,
    camera_override: Option<&crate::scene::view::camera::Camera>,
) -> VisionGrounding {
    let img_w = (image_width as f64).max(1.0);
    let img_h = (image_height as f64).max(1.0);

    let frame = if let Some(cam) = camera_override {
        let vp_rect = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: img_w as f32,
            height: img_h as f32,
        };
        camera_frame_info(cam, vp_rect, image_width, image_height)
    } else {
        let [vis_min_x, vis_min_y, vis_max_x, vis_max_y] = vis_bounds;
        let m00 = (vis_max_x - vis_min_x) / img_w;
        let m11 = -(vis_max_y - vis_min_y) / img_h;
        let pixel_to_world_matrix = [m00, 0.0, 0.0, m11, vis_min_x, vis_max_y];

        let inv_m00 = if m00.abs() > 1e-18 { 1.0 / m00 } else { 0.0 };
        let inv_m11 = if m11.abs() > 1e-18 { 1.0 / m11 } else { 0.0 };
        let inv_tx = -vis_min_x * inv_m00;
        let inv_ty = -vis_max_y * inv_m11;
        let world_to_pixel_matrix = [inv_m00, 0.0, 0.0, inv_m11, inv_tx, inv_ty];

        let cx = (vis_min_x + vis_max_x) * 0.5;
        let cy = (vis_min_y + vis_max_y) * 0.5;
        let ortho_size = (vis_max_y - vis_min_y).abs();
        let distance = ortho_size.max(1.0);
        CameraFrameInfo {
            viewport_world_bounds: json!({
                "min": [vis_min_x, vis_min_y],
                "max": [vis_max_x, vis_max_y]
            }),
            camera: json!({
                "eye": [cx, cy, distance],
                "target": [cx, cy, 0.0],
                "distance": distance,
                "ortho_size": ortho_size,
                "projection": "Orthographic",
                "fov_y": 0.0
            }),
            target_plane: json!({
                "normal": [0.0, 0.0, 1.0],
                "origin": [cx, cy, 0.0]
            }),
            pixel_to_world_matrix,
            world_to_pixel_matrix,
        }
    };

    let fallback_selected: rustc_hash::FxHashSet<document::Handle>;
    let selected_set: &rustc_hash::FxHashSet<document::Handle> = match highlight_handles {
        Some(set) if !set.is_empty() => set,
        _ => {
            fallback_selected = scene.selected_handles_in_order().into_iter().collect();
            &fallback_selected
        }
    };
    let space_names = build_space_names(scene);
    let model_block = scene.model_space_block_handle();
    let is_model = layout_block == model_block;
    let direct_scale = if is_model {
        scene.displayed_annotation_scale_handle()
    } else {
        None
    };
    let layer_walk = scene.render_space_layer_walk(layout_block, None);

    let [w00, _, _, w11, wtx, wty] = frame.world_to_pixel_matrix;
    let project_ortho_px = |wx: f64, wy: f64| -> (f64, f64) { (w00 * wx + wtx, w11 * wy + wty) };

    let mut candidates = Vec::new();
    for entity in scene.session.document.entities() {
        let handle = entity.common().handle;
        if !scene.entity_belongs_to_block(handle, entity.common().owner_handle, layout_block) {
            continue;
        }
        if matches!(
            entity,
            document::EntityType::Viewport(vp)
                if crate::scene::Scene::is_sheet_viewport(&scene.session.document, vp)
        ) {
            continue;
        }
        if !scene.entity_visible_for_offscreen(
            entity,
            require_plottable,
            direct_scale,
            layer_walk,
            None,
        ) {
            continue;
        }

        let (b_min, b_max) = crate::scene::convert::tess::entity_bounds_in(&scene.session.document, entity);
        let min_dvec = glam::DVec3::from(b_min);
        let max_dvec = glam::DVec3::from(b_max);
        if !min_dvec.is_finite() || !max_dvec.is_finite() {
            continue;
        }

        let center = (min_dvec + max_dvec) * 0.5;
        if let Some(cam) = camera_override {
            let vp_rect = iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: img_w as f32,
                height: img_h as f32,
            };
            let Some(screen_pt) = cam.project(center, vp_rect) else {
                continue;
            };
            if !(0.0..=img_w as f32).contains(&screen_pt.x)
                || !(0.0..=img_h as f32).contains(&screen_pt.y)
            {
                continue;
            }
            let px = screen_pt.x.round() as i32;
            let py = screen_pt.y.round() as i32;
            let (mut s_min_x, mut s_max_x, mut s_min_y, mut s_max_y) = (px, px, py, py);
            if let (Some(p0), Some(p1)) = (cam.project(min_dvec, vp_rect), cam.project(max_dvec, vp_rect)) {
                let x0 = p0.x.round() as i32;
                let y0 = p0.y.round() as i32;
                let x1 = p1.x.round() as i32;
                let y1 = p1.y.round() as i32;
                s_min_x = x0.min(x1);
                s_max_x = x0.max(x1);
                s_min_y = y0.min(y1);
                s_max_y = y0.max(y1);
            }
            candidates.push(make_candidate(
                entity,
                &space_names,
                None,
                [px, py],
                [s_min_x, s_min_y, s_max_x, s_max_y],
                [center.x, center.y, center.z],
                selected_set.contains(&handle),
            ));
        } else {
            let (px_f, py_f) = project_ortho_px(center.x, center.y);
            if !px_f.is_finite()
                || !py_f.is_finite()
                || !(0.0..=img_w).contains(&px_f)
                || !(0.0..=img_h).contains(&py_f)
            {
                continue;
            }
            let px = clamp_screen_i32(px_f);
            let py = clamp_screen_i32(py_f);

            let (x0_f, y0_f) = project_ortho_px(min_dvec.x, min_dvec.y);
            let (x1_f, y1_f) = project_ortho_px(max_dvec.x, max_dvec.y);
            let (s_min_x, s_max_x, s_min_y, s_max_y) =
                if x0_f.is_finite() && y0_f.is_finite() && x1_f.is_finite() && y1_f.is_finite() {
                    let x0 = clamp_screen_i32(x0_f);
                    let y0 = clamp_screen_i32(y0_f);
                    let x1 = clamp_screen_i32(x1_f);
                    let y1 = clamp_screen_i32(y1_f);
                    (x0.min(x1), x0.max(x1), y0.min(y1), y0.max(y1))
                } else {
                    (px, px, py, py)
                };

            candidates.push(make_candidate(
                entity,
                &space_names,
                None,
                [px, py],
                [s_min_x, s_min_y, s_max_x, s_max_y],
                [center.x, center.y, center.z],
                selected_set.contains(&handle),
            ));
        }
    }

    // In Paper Space, also project visible Model Space entities through each
    // active content viewport into paper-space pixel coordinates.
    if !is_model && camera_override.is_none() {
        let (_, _, vp_handles) = scene.paper_viewport_handles();
        for &vp_handle in vp_handles.iter() {
            let Some(document::EntityType::Viewport(vp)) = scene.session.document.get_entity(vp_handle)
            else {
                continue;
            };
            if vp.common.owner_handle != layout_block || !vp.is_on() {
                continue;
            }
            let Some(cam_frame) = scene.camera_for_viewport(vp_handle) else {
                continue;
            };
            let view_height_eff = (cam_frame.ortho_size() * 2.0) as f64;
            let vp_scale_factor = if view_height_eff > 1e-9 {
                vp.height / view_height_eff
            } else {
                1.0
            };
            let view_right = (cam_frame.rotation * glam::Vec3::X).as_dvec3();
            let view_up = (cam_frame.rotation * glam::Vec3::Y).as_dvec3();
            let view_fwd = (cam_frame.rotation * glam::Vec3::Z).as_dvec3();
            let use_persp = vp.status.perspective && vp.lens_length > 1.0;
            let cam_dist = (vp.view_height * vp.lens_length / 24.0).max(0.001);

            let (vp_x0, vp_x1) = (vp.center.x - vp.width * 0.5, vp.center.x + vp.width * 0.5);
            let (vp_y0, vp_y1) = (vp.center.y - vp.height * 0.5, vp.center.y + vp.height * 0.5);
            let (sx0, sy0) = project_ortho_px(vp_x0, vp_y1);
            let (sx1, sy1) = project_ortho_px(vp_x1, vp_y0);
            let vp_smin_x = clamp_screen_i32(sx0.min(sx1));
            let vp_smax_x = clamp_screen_i32(sx0.max(sx1));
            let vp_smin_y = clamp_screen_i32(sy0.min(sy1));
            let vp_smax_y = clamp_screen_i32(sy0.max(sy1));

            let clip_ring: Option<Vec<[f64; 2]>> = crate::entities::viewport::is_clipped(vp)
                .then(|| {
                    scene
                        .clip_boundary_polygon(vp.clip_boundary_handle, vp.center.z as f32)
                        .into_iter()
                        .map(|[x, y, _]| [f64::from(x), f64::from(y)])
                        .collect::<Vec<_>>()
                })
                .filter(|ring| ring.len() >= 3);
            let front = vp.status.front_clipping && vp.status.front_clip_not_at_eye;
            let depth_range = (front || vp.status.back_clipping).then_some({
                (
                    if vp.status.back_clipping {
                        vp.back_clip_z
                    } else {
                        f64::NEG_INFINITY
                    },
                    if front { vp.front_clip_z } else { f64::INFINITY },
                )
            });

            let vp_hidden = scene.viewport_hidden_handles(vp_handle);
            let vp_scale = scene.viewport_scale_handle(vp_handle);

            let project_wcs_to_paper = |p: glam::DVec3| -> Option<(f64, f64)> {
                let d = p - cam_frame.target;
                if let Some((back, front_z)) = depth_range {
                    let z = d.dot(view_fwd);
                    if z < back || z > front_z {
                        return None;
                    }
                }
                let u = d.dot(view_right);
                let v = d.dot(view_up);
                let factor = if use_persp {
                    let fwd = cam_dist - d.dot(view_fwd);
                    if fwd <= 0.001 {
                        return None;
                    }
                    cam_dist / fwd
                } else {
                    1.0
                };
                Some((
                    vp.center.x + u * factor * vp_scale_factor,
                    vp.center.y + v * factor * vp_scale_factor,
                ))
            };

            for entity in scene.session.document.entities() {
                let handle = entity.common().handle;
                if !scene.entity_belongs_to_block(handle, entity.common().owner_handle, model_block)
                {
                    continue;
                }
                if !scene.entity_visible_for_offscreen(
                    entity,
                    require_plottable,
                    vp_scale,
                    None,
                    Some(&vp_hidden),
                ) {
                    continue;
                }
                let (b_min, b_max) =
                    crate::scene::convert::tess::entity_bounds_in(&scene.session.document, entity);
                let min_dvec = glam::DVec3::from(b_min);
                let max_dvec = glam::DVec3::from(b_max);
                if !min_dvec.is_finite() || !max_dvec.is_finite() {
                    continue;
                }
                let center = (min_dvec + max_dvec) * 0.5;
                let Some((paper_x, paper_y)) = project_wcs_to_paper(center) else {
                    continue;
                };
                if !paper_x.is_finite()
                    || !paper_y.is_finite()
                    || paper_x < vp_x0
                    || paper_x > vp_x1
                    || paper_y < vp_y0
                    || paper_y > vp_y1
                {
                    continue;
                }
                if let Some(ring) = &clip_ring {
                    if !point_in_ring(paper_x, paper_y, ring) {
                        continue;
                    }
                }
                let (px_f, py_f) = project_ortho_px(paper_x, paper_y);
                if !px_f.is_finite()
                    || !py_f.is_finite()
                    || !(0.0..=img_w).contains(&px_f)
                    || !(0.0..=img_h).contains(&py_f)
                {
                    continue;
                }
                let px = clamp_screen_i32(px_f);
                let py = clamp_screen_i32(py_f);

                let (mut s_min_x, mut s_max_x, mut s_min_y, mut s_max_y) =
                    (i32::MAX, i32::MIN, i32::MAX, i32::MIN);
                let mut any_corner = false;
                for &cx in &[min_dvec.x, max_dvec.x] {
                    for &cy in &[min_dvec.y, max_dvec.y] {
                        for &cz in &[min_dvec.z, max_dvec.z] {
                            if let Some((qx, qy)) = project_wcs_to_paper(glam::DVec3::new(cx, cy, cz)) {
                                let (sx, sy) = project_ortho_px(qx, qy);
                                if sx.is_finite() && sy.is_finite() {
                                    let ix = clamp_screen_i32(sx);
                                    let iy = clamp_screen_i32(sy);
                                    s_min_x = s_min_x.min(ix);
                                    s_max_x = s_max_x.max(ix);
                                    s_min_y = s_min_y.min(iy);
                                    s_max_y = s_max_y.max(iy);
                                    any_corner = true;
                                }
                            }
                        }
                    }
                }
                if !any_corner {
                    (s_min_x, s_max_x, s_min_y, s_max_y) = (px, px, py, py);
                } else {
                    s_min_x = s_min_x.max(vp_smin_x).min(vp_smax_x);
                    s_max_x = s_max_x.max(vp_smin_x).min(vp_smax_x);
                    s_min_y = s_min_y.max(vp_smin_y).min(vp_smax_y);
                    s_max_y = s_max_y.max(vp_smin_y).min(vp_smax_y);
                }

                candidates.push(make_candidate(
                    entity,
                    &space_names,
                    Some(vp_handle),
                    [px, py],
                    [s_min_x, s_min_y, s_max_x, s_max_y],
                    [center.x, center.y, center.z],
                    selected_set.contains(&handle),
                ));
            }
        }
    }

    let visible_entities = finalize_candidates(scene, candidates);

    VisionGrounding {
        viewport_world_bounds: frame.viewport_world_bounds,
        camera: frame.camera,
        target_plane: frame.target_plane,
        pixel_to_world_matrix: frame.pixel_to_world_matrix,
        world_to_pixel_matrix: frame.world_to_pixel_matrix,
        visible_entities,
    }
}

pub(crate) fn encode_image_png(img: &image::RgbaImage) -> Result<Vec<u8>, String> {
    use std::io::Cursor;
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png)
        .map_err(|e| format!("Failed to encode PNG: {e}"))?;
    Ok(buf.into_inner())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PyramidLevelInfo {
    pub level: u32,
    pub grid: [u32; 2],
    pub tile_world_span: [f64; 2],
    pub tiles_count: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PyramidManifest {
    pub crs: String,
    pub unit: String,
    pub world_bounds: [f64; 4],
    pub max_level: u32,
    pub tile_size: u32,
    pub tile_uri_template: String,
    pub levels: Vec<PyramidLevelInfo>,
}

pub fn compute_pyramid_manifest(
    session_id: &str,
    unit: &str,
    world_bounds: [f64; 4],
    max_level: u32,
    tile_size: u32,
) -> PyramidManifest {
    let min_x = world_bounds[0];
    let min_y = world_bounds[1];
    let max_x = world_bounds[2];
    let max_y = world_bounds[3];

    let w = (max_x - min_x).abs().max(1e-4);
    let h = (max_y - min_y).abs().max(1e-4);

    let max_lvl = max_level.clamp(1, 6);
    let mut levels = Vec::new();

    for level in 0..=max_lvl {
        let cols = 1u32 << level;
        let rows = 1u32 << level;
        let tile_w = w / cols as f64;
        let tile_h = h / rows as f64;
        levels.push(PyramidLevelInfo {
            level,
            grid: [cols, rows],
            tile_world_span: [tile_w, tile_h],
            tiles_count: cols * rows,
        });
    }

    PyramidManifest {
        crs: "CAD_WCS".to_string(),
        unit: unit.to_string(),
        world_bounds: [min_x, min_y, max_x, max_y],
        max_level: max_lvl,
        tile_size,
        tile_uri_template: format!("cad://session/{session_id}/tile/{{level}}/{{x}}/{{y}}.png"),
        levels,
    }
}

pub fn compute_tile_bounds(
    manifest_world_bounds: [f64; 4],
    level: u32,
    x: u32,
    y: u32,
) -> Result<[f64; 4], String> {
    let cols = 1u32 << level;
    let rows = 1u32 << level;

    if x >= cols || y >= rows {
        return Err(format!(
            "Tile coordinates ({x}, {y}) out of range for level {level} (grid is {cols}x{rows})"
        ));
    }

    let min_x = manifest_world_bounds[0];
    let min_y = manifest_world_bounds[1];
    let max_x = manifest_world_bounds[2];
    let max_y = manifest_world_bounds[3];

    let w = (max_x - min_x).abs().max(1e-4);
    let h = (max_y - min_y).abs().max(1e-4);

    let tile_w = w / cols as f64;
    let tile_h = h / rows as f64;

    let t_min_x = min_x + (x as f64) * tile_w;
    let t_max_x = t_min_x + tile_w;
    let t_max_y = max_y - (y as f64) * tile_h;
    let t_min_y = t_max_y - tile_h;

    Ok([t_min_x, t_min_y, t_max_x, t_max_y])
}

#[allow(dead_code)]
pub fn point_to_tile(
    manifest_world_bounds: [f64; 4],
    level: u32,
    point_x: f64,
    point_y: f64,
) -> (u32, u32) {
    let cols = 1u32 << level;
    let rows = 1u32 << level;

    let min_x = manifest_world_bounds[0];
    let min_y = manifest_world_bounds[1];
    let max_x = manifest_world_bounds[2];
    let max_y = manifest_world_bounds[3];

    let w = (max_x - min_x).abs().max(1e-4);
    let h = (max_y - min_y).abs().max(1e-4);

    let tile_w = w / cols as f64;
    let tile_h = h / rows as f64;

    let tx = (((point_x - min_x) / tile_w).floor() as i64).clamp(0, (cols - 1) as i64) as u32;
    let ty = (((max_y - point_y) / tile_h).floor() as i64).clamp(0, (rows - 1) as i64) as u32;

    (tx, ty)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draw_som_badge_renders_without_panics() {
        let mut img = image::RgbaImage::from_pixel(120, 100, image::Rgba([40, 40, 40, 255]));

        // Render normal badge
        draw_som_badge(&mut img, 50, 50, 1, false);

        // Center dot should be drawn
        let dot = img.get_pixel(50, 50);
        assert_eq!(*dot, image::Rgba([255, 60, 0, 255]));

        // Render selected badge with multi-digit tag near edge (clamped)
        draw_som_badge(&mut img, 2, 2, 42, true);
        let selected_dot = img.get_pixel(2, 2);
        assert_eq!(*selected_dot, image::Rgba([0, 230, 255, 255]));

        // Right edge clamp
        draw_som_badge(&mut img, 118, 98, 99, false);
    }

    #[test]
    fn compute_grounding_identifies_visible_entities() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"CIRCLE 0,0 5"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE -10,-10 10,10"}"#);

        // Set test canvas viewport size
        app.tabs[0].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        app.tabs[0].scene.fit_all();

        let grounding = compute_grounding(&app, 800.0, 600.0, 800, 600);

        // Viewport world bounds should be valid
        assert!(grounding.viewport_world_bounds["min"].is_array());
        assert!(grounding.viewport_world_bounds["max"].is_array());

        // Camera info should be populated with projection
        assert!(grounding.camera["eye"].is_array());
        assert!(grounding.camera["target"].is_array());
        assert_eq!(grounding.camera["projection"], "Orthographic");

        // Target plane normal and origin
        assert!(grounding.target_plane["normal"].is_array());
        assert!(grounding.target_plane["origin"].is_array());

        // Affine matrices: test forward and inverse round-trip
        let p2w = grounding.pixel_to_world_matrix;
        let w2p = grounding.world_to_pixel_matrix;

        // Center pixel (400, 300) should project to camera target (within 1e-4)
        let cx = 400.0;
        let cy = 300.0;
        let wx = p2w[0] * cx + p2w[1] * cy + p2w[4];
        let wy = p2w[2] * cx + p2w[3] * cy + p2w[5];
        let target_x = grounding.camera["target"][0].as_f64().unwrap();
        let target_y = grounding.camera["target"][1].as_f64().unwrap();
        assert!((wx - target_x).abs() < 1e-3, "wx={wx}, target_x={target_x}");
        assert!((wy - target_y).abs() < 1e-3, "wy={wy}, target_y={target_y}");

        // Inverse mapping of (wx, wy) should return (400, 300)
        let inv_px = w2p[0] * wx + w2p[1] * wy + w2p[4];
        let inv_py = w2p[2] * wx + w2p[3] * wy + w2p[5];
        assert!((inv_px - cx).abs() < 1e-3, "inv_px={inv_px}, cx={cx}");
        assert!((inv_py - cy).abs() < 1e-3, "inv_py={inv_py}, cy={cy}");

        // Both entities should be visible and tagged
        assert_eq!(grounding.visible_entities.len(), 2);

        let first = &grounding.visible_entities[0];
        assert_eq!(first["tag"], 1);
        assert!(first["handle"].is_string());
        assert!(first["type"].is_string());
        assert!(first["screen_pixel"].is_array());
        assert!(first["screen_bounds"].is_array());
        assert!(first["world_center"].is_array());

        let second = &grounding.visible_entities[1];
        assert_eq!(second["tag"], 2);
    }

    #[test]
    fn grounding_names_the_space_each_visible_entity_is_drawn_in() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 20,0 30,0"}"#);
        let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
        let handles: Vec<String> = q["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| entity["handle"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(handles.len(), 2, "{q}");
        let doc = app.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"]
            .as_u64()
            .unwrap();
        let defined = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"block_define","request_id":"g1","document_id":{doc},"name":"SPACE_SRC","base":[0,0,0],"handles":["{}"]}}"#,
            handles[1]
        ));
        assert_eq!(defined["ok"], true, "{defined}");

        app.tabs[0].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        app.tabs[0].scene.fit_all();
        let grounding = compute_grounding(&app, 800.0, 600.0, 800, 600);
        let visible = |space: &str| {
            grounding
                .visible_entities
                .iter()
                .find(|entity| entity["space"] == space)
                .unwrap_or_else(|| {
                    panic!("{space} is not grounded: {:?}", grounding.visible_entities)
                })
                .clone()
        };
        let model = visible("*Model_Space");
        assert_eq!(model["handle"], handles[0].as_str(), "{model}");
        let child = visible("SPACE_SRC");
        assert_ne!(child["owner"], model["owner"], "{model} {child}");
        assert_ne!(child["handle"], model["handle"], "{model} {child}");
    }

    #[test]
    fn grounding_names_the_constraints_on_each_visible_entity() {
        use crate::scene::parametric_constraints::{
            ConstraintKind, ParametricRef, ParametricScope,
        };

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        let line = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
            ["entities"][0]["handle"]
            .as_str()
            .unwrap()
            .to_owned();
        let doc = app.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"]
            .as_u64()
            .unwrap();
        let defined = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"block_define","request_id":"gc1","document_id":{doc},"name":"CONST_DEF","base":[0,0,0],"handles":["{line}"]}}"#
        ));
        assert_eq!(defined["ok"], true, "{defined}");

        let i = app.active_tab;
        let definition = app.tabs[i]
            .scene
            .session.document
            .block_records
            .iter()
            .find(|record| record.name == "CONST_DEF")
            .expect("definition exists")
            .handle;
        let child = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find(|entity| entity.common().owner_handle == definition)
            .expect("the definition holds the line")
            .common()
            .handle;
        app.tabs[i]
            .scene
            .parametric_constraint_set_mut(ParametricScope::Block(definition))
            .add(
                ConstraintKind::Vertical,
                vec![ParametricRef::whole(child)],
                None,
            );
        let child_hex = format!("{:X}", child.value());

        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        app.tabs[i].scene.fit_all();
        let grounding = compute_grounding(&app, 800.0, 600.0, 800, 600);
        let visible = grounding
            .visible_entities
            .iter()
            .find(|entity| entity["space"] == "CONST_DEF")
            .unwrap_or_else(|| {
                panic!(
                    "CONST_DEF is not grounded: {:?}",
                    grounding.visible_entities
                )
            });
        assert_eq!(
            visible["constraints"],
            json!([{
                "kind": "Vertical",
                "participants": [child_hex],
                "enabled": true,
                "conflict": null,
                "form": null
            }]),
            "{visible}"
        );
    }

    #[test]
    fn pyramid_tiling_manifest_and_bounds() {
        let wb = [0.0, 0.0, 200.0, 100.0];
        let manifest = compute_pyramid_manifest("sess_test", "Millimeters", wb, 3, 512);

        assert_eq!(manifest.crs, "CAD_WCS");
        assert_eq!(manifest.unit, "Millimeters");
        assert_eq!(manifest.world_bounds, wb);
        assert_eq!(manifest.max_level, 3);
        assert_eq!(manifest.tile_size, 512);
        assert_eq!(manifest.levels.len(), 4); // 0, 1, 2, 3

        // Level 0: 1x1 tile covering full world bounds
        assert_eq!(manifest.levels[0].grid, [1, 1]);
        assert_eq!(manifest.levels[0].tiles_count, 1);
        assert_eq!(manifest.levels[0].tile_world_span, [200.0, 100.0]);
        let t00 = compute_tile_bounds(wb, 0, 0, 0).unwrap();
        assert_eq!(t00, [0.0, 0.0, 200.0, 100.0]);

        // Level 1: 2x2 grid (4 tiles, 100x50 span each)
        assert_eq!(manifest.levels[1].grid, [2, 2]);
        assert_eq!(manifest.levels[1].tiles_count, 4);
        assert_eq!(manifest.levels[1].tile_world_span, [100.0, 50.0]);

        // (0, 0): top-left
        let t1_00 = compute_tile_bounds(wb, 1, 0, 0).unwrap();
        assert_eq!(t1_00, [0.0, 50.0, 100.0, 100.0]);

        // (1, 0): top-right
        let t1_10 = compute_tile_bounds(wb, 1, 1, 0).unwrap();
        assert_eq!(t1_10, [100.0, 50.0, 200.0, 100.0]);

        // (0, 1): bottom-left
        let t1_01 = compute_tile_bounds(wb, 1, 0, 1).unwrap();
        assert_eq!(t1_01, [0.0, 0.0, 100.0, 50.0]);

        // (1, 1): bottom-right
        let t1_11 = compute_tile_bounds(wb, 1, 1, 1).unwrap();
        assert_eq!(t1_11, [100.0, 0.0, 200.0, 50.0]);

        // Out-of-range checks
        assert!(compute_tile_bounds(wb, 1, 2, 0).is_err());
        assert!(compute_tile_bounds(wb, 1, 0, 2).is_err());

        // Point-to-tile mapping
        assert_eq!(point_to_tile(wb, 1, 25.0, 75.0), (0, 0));
        assert_eq!(point_to_tile(wb, 1, 175.0, 75.0), (1, 0));
        assert_eq!(point_to_tile(wb, 1, 25.0, 25.0), (0, 1));
        assert_eq!(point_to_tile(wb, 1, 175.0, 25.0), (1, 1));
    }

    /// A capture annotated a block reference as a single pixel at its
    /// insertion point, so a block drawn forty units away from that point was
    /// described as sitting where nothing of it paints.
    #[test]
    fn the_capture_annotation_covers_where_a_reference_draws() {
        use document::entities::{EntityType, Insert, Line};
        use document::types::Vector3;

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "GROUND_REF",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::new(10.0, 5.0, 0.0),
                Vector3::new(20.0, 10.0, 0.0),
            ))],
        );
        app.tabs[i].scene.add_entity(EntityType::Insert(Insert::new(
            "GROUND_REF".to_string(),
            Vector3::new(-40.0, 0.0, 0.0),
        )));

        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        app.tabs[i].scene.fit_all();
        let grounding = compute_grounding(&app, 800.0, 600.0, 800, 600);
        let annotated = grounding
            .visible_entities
            .iter()
            .find(|entity| entity["type"] == "Block Reference")
            .expect("the reference is annotated");

        let center = annotated["world_center"]
            .as_array()
            .expect("the annotated centre");
        let [x, y]: [f64; 2] = [center[0].as_f64().unwrap(), center[1].as_f64().unwrap()];
        assert!(
            (x + 25.0).abs() < 1e-6 && (y - 7.5).abs() < 1e-6,
            "the reference is described where it draws, not at its \
             insertion point (-40, 0): {annotated}"
        );

        let bounds = annotated["screen_bounds"]
            .as_array()
            .expect("the annotated screen box");
        let corners: Vec<i64> = bounds.iter().map(|v| v.as_i64().unwrap()).collect();
        assert!(
            corners[2] - corners[0] > 1 && corners[3] - corners[1] > 1,
            "a reference with painted extent is annotated as a box, \
             not a pixel: {annotated}"
        );
    }

    #[test]
    fn compute_aspect_fit_dimensions_clamps_and_preserves_aspect() {
        // Square
        assert_eq!(compute_aspect_fit_dimensions(100.0, 100.0, 1024), (1024, 1024));
        // Wide 10:1
        assert_eq!(compute_aspect_fit_dimensions(100.0, 10.0, 1000), (1000, 100));
        // Tall 1:10
        assert_eq!(compute_aspect_fit_dimensions(10.0, 100.0, 1000), (100, 1000));
        // Extreme aspect ratio clamps minor axis to 16
        assert_eq!(compute_aspect_fit_dimensions(1000.0, 1.0, 1000), (1000, 16));
        assert_eq!(compute_aspect_fit_dimensions(1.0, 1000.0, 1000), (16, 1000));
        // max_dimension clamped to 256..=4096
        assert_eq!(compute_aspect_fit_dimensions(100.0, 100.0, 64), (256, 256));
        assert_eq!(compute_aspect_fit_dimensions(100.0, 100.0, 8192), (4096, 4096));
    }

    #[test]
    fn compute_offscreen_grounding_roundtrip_and_layout_block_filtering() {
        use document::entities::{EntityType, Line};
        use document::types::Vector3;

        let mut scene = crate::scene::Scene::new();
        let model_block = scene.model_space_block_handle();
        let model_line = scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(10.0, 10.0, 0.0),
            Vector3::new(50.0, 30.0, 0.0),
        )));

        scene.session.document.add_layout("Sheet").expect("unique layout");
        scene.set_current_layout("Sheet".to_string());
        let sheet_block = scene.current_layout_block_handle_pub();
        let sheet_vp = scene.current_layout_sheet_viewport_handle();
        let sheet_line = scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(20.0, 20.0, 0.0),
            Vector3::new(80.0, 60.0, 0.0),
        )));
        scene.set_current_layout("Model".to_string());

        let vis_bounds = [0.0, 0.0, 300.0, 220.0];
        let (img_w, img_h) = (600_u32, 440_u32);
        let mut highlight = rustc_hash::FxHashSet::default();
        highlight.insert(sheet_line);

        let sheet_grounding = compute_offscreen_grounding(
            &scene,
            sheet_block,
            vis_bounds,
            img_w,
            img_h,
            Some(&highlight),
            true,
            None,
        );

        // Exact affine inverse roundtrip at corners and interior sample
        let p2w = sheet_grounding.pixel_to_world_matrix;
        let w2p = sheet_grounding.world_to_pixel_matrix;
        for (px, py) in [(0.0, 0.0), (600.0, 440.0), (137.5, 291.25)] {
            let wx = p2w[0] * px + p2w[1] * py + p2w[4];
            let wy = p2w[2] * px + p2w[3] * py + p2w[5];
            let rx = w2p[0] * wx + w2p[1] * wy + w2p[4];
            let ry = w2p[2] * wx + w2p[3] * wy + w2p[5];
            assert!((rx - px).abs() < 1e-9, "rx={rx}, px={px}");
            assert!((ry - py).abs() < 1e-9, "ry={ry}, py={py}");
        }
        assert!((p2w[4] - vis_bounds[0]).abs() < 1e-9);
        assert!((p2w[5] - vis_bounds[3]).abs() < 1e-9);

        // Sheet grounding includes only the sheet line (not model_line or sheet viewport)
        let sheet_handles: Vec<String> = sheet_grounding
            .visible_entities
            .iter()
            .map(|e| e["handle"].as_str().unwrap().to_string())
            .collect();
        let sheet_line_hex = format!("{:X}", sheet_line.value());
        let model_line_hex = format!("{:X}", model_line.value());
        let sheet_vp_hex = format!("{:X}", sheet_vp.value());
        assert_eq!(sheet_handles, vec![sheet_line_hex.clone()]);
        assert!(!sheet_handles.contains(&model_line_hex));
        assert!(!sheet_handles.contains(&sheet_vp_hex));
        assert_eq!(sheet_grounding.visible_entities[0]["selected"], true);

        // Model grounding includes visible Model entities only (excludes off,
        // frozen, invisible, and non-plotting Defpoints entities when plotting).
        let mut hidden_line = Line::from_points(
            Vector3::new(15.0, 15.0, 0.0),
            Vector3::new(40.0, 25.0, 0.0),
        );
        hidden_line.common.invisible = true;
        let hidden_h = scene.add_entity(EntityType::Line(hidden_line));

        let mut frozen_layer = document::tables::Layer::new("FROZEN_L");
        frozen_layer.flags.frozen = true;
        let _ = scene.session.document.layers.add(frozen_layer);
        let mut frozen_line = Line::from_points(
            Vector3::new(15.0, 15.0, 0.0),
            Vector3::new(40.0, 25.0, 0.0),
        );
        frozen_line.common.layer = "FROZEN_L".to_string();
        let frozen_h = scene.add_entity(EntityType::Line(frozen_line));

        let mut defpoints_layer = document::tables::Layer::new("Defpoints");
        defpoints_layer.is_plottable = false;
        let _ = scene.session.document.layers.add(defpoints_layer);
        let mut defpoints_line = Line::from_points(
            Vector3::new(15.0, 15.0, 0.0),
            Vector3::new(40.0, 25.0, 0.0),
        );
        defpoints_line.common.layer = "Defpoints".to_string();
        let defpoints_h = scene.add_entity(EntityType::Line(defpoints_line));

        let model_cpu = compute_offscreen_grounding(
            &scene,
            model_block,
            vis_bounds,
            img_w,
            img_h,
            None,
            true,
            None,
        );
        let cpu_handles: Vec<String> = model_cpu
            .visible_entities
            .iter()
            .map(|e| e["handle"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(cpu_handles, vec![model_line_hex.clone()]);
        assert!(!cpu_handles.contains(&sheet_line_hex));
        assert!(!cpu_handles.contains(&format!("{:X}", hidden_h.value())));
        assert!(!cpu_handles.contains(&format!("{:X}", frozen_h.value())));
        assert!(!cpu_handles.contains(&format!("{:X}", defpoints_h.value())));
        assert_eq!(model_cpu.visible_entities[0]["selected"], false);

        // With require_plottable=false (GPU WYSIWYG mode), Defpoints IS grounded
        // while invisible/frozen entities stay excluded.
        let model_gpu = compute_offscreen_grounding(
            &scene,
            model_block,
            vis_bounds,
            img_w,
            img_h,
            None,
            false,
            None,
        );
        let gpu_handles: Vec<String> = model_gpu
            .visible_entities
            .iter()
            .map(|e| e["handle"].as_str().unwrap().to_string())
            .collect();
        assert!(gpu_handles.contains(&model_line_hex));
        assert!(gpu_handles.contains(&format!("{:X}", defpoints_h.value())));
        assert!(!gpu_handles.contains(&format!("{:X}", hidden_h.value())));
        assert!(!gpu_handles.contains(&format!("{:X}", frozen_h.value())));

        // Transient layout helper visits Sheet and restores Model state afterwards
        let resolved_block = scene.with_transient_layout("Sheet", |s| {
            assert_eq!(s.session.current_layout, "Sheet");
            s.current_layout_block_handle_pub()
        });
        assert_eq!(resolved_block, sheet_block);
        assert_eq!(scene.session.current_layout, "Model");
    }
}
