//! OpenCADStudio-style grip editing.

use document::Handle;
use glam::{DVec3, Mat4, Vec2};
use iced::{Point, Rectangle};

use crate::scene::model::object::{GripDef, GripMenuAction, GripShape};
pub use crate::entities::extended::gizmo_axis;

/// Pixel radius for grip hit-detection.
pub const GRIP_THRESHOLD_PX: f32 = 8.0;
/// Half-size of the rendered grip square / diamond in pixels.
pub const GRIP_HALF_PX: f32 = 5.0;
/// Screen offset for dropdown selectors anchored to a vertex.
pub const GRIP_DROPDOWN_OFFSET_X_PX: f32 = 24.0;
pub const GRIP_DROPDOWN_OFFSET_Y_PX: f32 = 27.0;
pub const GRIP_ADJACENT_DROPDOWN_OFFSET_X_PX: f32 = 12.0;

fn marker_screen_position(mut point: Point, shape: GripShape) -> Point {
    match shape {
        GripShape::Dropdown => {
            point.x += GRIP_DROPDOWN_OFFSET_X_PX;
            point.y += GRIP_DROPDOWN_OFFSET_Y_PX;
        }
        GripShape::DropdownAdjacent => {
            point.x += GRIP_ADJACENT_DROPDOWN_OFFSET_X_PX;
        }
        _ => {}
    }
    point
}

/// Screen length of a move-gizmo arrow.
pub const GIZMO_AXIS_PX: f32 = 72.0;

pub fn gizmo_plane_axes(k: u8) -> (u8, u8) {
    [(0, 1), (1, 2), (2, 0)][k as usize % 3]
}

/// Unit screen directions of the three gizmo axes from `center`; an axis
/// seen nearly end-on is left out.
pub fn gizmo_screen_axes(
    center: Vec2,
    world: DVec3,
    project: impl Fn(DVec3) -> Option<Vec2>,
) -> [Option<Vec2>; 3] {
    let spans = [0, 1, 2].map(|k| project(world + gizmo_axis(k)).map(|p| p - center));
    let longest = spans
        .iter()
        .flatten()
        .map(|v| v.length())
        .fold(0.0, f32::max);
    spans.map(|span| {
        span.filter(|v| longest > 0.0 && v.length() > 0.15 * longest)
            .map(|v| v.normalize())
    })
}

/// Marker position (and direction) of a grip whose centre projects to
/// `projected`: gizmo grips sit off their centre, others keep their offset.
fn placed_marker(
    g: &GripDef,
    projected: Option<Vec2>,
    project: impl Fn(DVec3) -> Option<Vec2>,
) -> Option<(Vec2, Option<[f32; 2]>)> {
    let p = projected?;
    match g.shape {
        GripShape::GizmoAxis(k) => {
            let d = gizmo_screen_axes(p, g.world, project)[k as usize % 3]?;
            Some((p + d * GIZMO_AXIS_PX, Some([d.x, -d.y])))
        }
        GripShape::GizmoPlane(k) => {
            let axes = gizmo_screen_axes(p, g.world, project);
            let (a, b) = gizmo_plane_axes(k);
            let (a, b) = (axes[a as usize]?, axes[b as usize]?);
            Some((p + (a + b) * 0.3 * GIZMO_AXIS_PX, None))
        }
        _ => {
            let dir = g
                .dir
                .and_then(|dir| Some(marker_direction(p, project(g.world + dir)?)));
            let s = marker_screen_position(Point::new(p.x, p.y), g.shape);
            Some((Vec2::new(s.x, s.y), dir))
        }
    }
}

/// Pixel distance from `cursor` to a marker; a gizmo arrow counts along its
/// whole shaft, not only at its tip.
fn marker_distance(shape: GripShape, screen: Vec2, dir: Option<[f32; 2]>, cursor: Point) -> f32 {
    let cursor = Vec2::new(cursor.x, cursor.y);
    match (shape, dir) {
        (GripShape::GizmoAxis(_), Some([dx, dy])) => {
            let d = Vec2::new(dx, -dy);
            let start = screen - d * (GIZMO_AXIS_PX - 14.0);
            let t = (cursor - start).dot(d).clamp(0.0, GIZMO_AXIS_PX - 14.0);
            cursor.distance(start + d * t)
        }
        _ => cursor.distance(screen),
    }
}

// ── Active drag state ─────────────────────────────────────────────────────

/// Stored on `OpenCADStudio` while a grip is being dragged.
#[derive(Clone, Debug)]
pub struct GripEdit {
    /// Handle of the entity being edited.
    pub handle: Handle,
    /// Index into the entity's grip list.
    pub grip_id: usize,
    /// World-space position of the grip when the drag started (ortho/polar base).
    pub origin_world: DVec3,
    /// Last world-space cursor position (needed for incremental delta on translate drags).
    pub last_world: DVec3,
    /// How cursor movement modifies the selected grip.
    pub mode: GripEditMode,
    /// Optional world-space drag axis.
    pub axis: Option<DVec3>,
    /// Every hot grip moved by this edit. A normal grip edit contains one target.
    pub targets: Vec<GripTarget>,
    /// Opposite corner and local width/height axes for rectangle corner resize.
    pub rectangle_frame: Option<(DVec3, DVec3, DVec3)>,
    /// Normal of the plane a move-gizmo square drags in.
    pub plane: Option<DVec3>,
    /// Move gizmo: offset from the gizmo centre to where its part was
    /// grabbed, taken on the first move so the drag does not jump.
    pub grab: Option<DVec3>,
    pub gizmo: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GripEditMode {
    Stretch,
    Lengthen,
    Radius,
    ArcLength,
    RectangleWidth,
    RectangleHeight,
    RectangleResize,
    MoveParallel,
    HatchAngle,
    HatchScale,
}

impl GripEditMode {
    /// The menu action whose value the cursor sets in this mode.
    pub fn menu_action(self) -> Option<GripMenuAction> {
        Some(match self {
            Self::Lengthen => GripMenuAction::Lengthen,
            Self::Radius => GripMenuAction::Radius,
            Self::ArcLength => GripMenuAction::ArcLength,
            Self::RectangleWidth => GripMenuAction::RectangleWidth,
            Self::RectangleHeight => GripMenuAction::RectangleHeight,
            Self::MoveParallel => GripMenuAction::MoveParallel,
            Self::HatchAngle => GripMenuAction::HatchAngle,
            Self::HatchScale => GripMenuAction::HatchScale,
            Self::Stretch | Self::RectangleResize => return None,
        })
    }

    /// The mode in which the cursor sets the value of `action`; `None` for an
    /// action whose value is only typed.
    pub fn of_action(action: GripMenuAction) -> Option<Self> {
        [
            Self::Lengthen,
            Self::Radius,
            Self::ArcLength,
            Self::RectangleWidth,
            Self::RectangleHeight,
            Self::MoveParallel,
            Self::HatchAngle,
            Self::HatchScale,
        ]
        .into_iter()
        .find(|mode| mode.menu_action() == Some(action))
    }

    /// Whether typed text belongs in the grip's single dynamic-input field.
    pub fn uses_scalar_dynamic_input(self) -> bool {
        self.menu_action().is_some()
    }
}

#[derive(Clone, Debug)]
pub struct GripTarget {
    pub handle: Handle,
    pub grip_id: usize,
    pub is_translate: bool,
    pub last_world: DVec3,
}

impl GripEdit {
    pub fn single(handle: Handle, grip_id: usize, is_translate: bool, world: DVec3) -> Self {
        Self {
            handle,
            grip_id,
            origin_world: world,
            last_world: world,
            mode: GripEditMode::Stretch,
            axis: None,
            targets: vec![GripTarget {
                handle,
                grip_id,
                is_translate,
                last_world: world,
            }],
            rectangle_frame: None,
            plane: None,
            grab: None,
            gizmo: false,
        }
    }

    /// A drag in which the cursor sets a menu action's value.
    pub fn valued(mode: GripEditMode, handle: Handle, grip_id: usize, world: DVec3) -> Self {
        let mut edit = Self::single(handle, grip_id, false, world);
        edit.mode = mode;
        edit
    }

    pub fn radius(handle: Handle, grip_id: usize, world: DVec3) -> Self {
        Self::valued(GripEditMode::Radius, handle, grip_id, world)
    }

    pub fn rectangle_resize(
        handle: Handle,
        grip_id: usize,
        world: DVec3,
        opposite: DVec3,
        width_axis: DVec3,
        height_axis: DVec3,
    ) -> Self {
        let mut edit = Self::single(handle, grip_id, false, world);
        edit.mode = GripEditMode::RectangleResize;
        edit.rectangle_frame = Some((opposite, width_axis, height_axis));
        edit
    }
}

// ── Screen-space helpers ───────────────────────────────────────────────────

fn marker_direction(from: Vec2, to: Vec2) -> [f32; 2] {
    [to.x - from.x, from.y - to.y]
}

/// A grip on the screen: its id, its place, whether it is a midpoint, its
/// shape and the direction the shape points in, when it has one.
pub type ScreenGrip = (usize, Point, bool, GripShape, Option<[f32; 2]>);

/// Project a slice of `GripDef`s to screen space.
pub fn grips_to_screen(
    grips: &[GripDef],
    camera: &crate::scene::view::camera::Camera,
    bounds: Rectangle,
) -> Vec<ScreenGrip> {
    // One view matrix for every grip (a selection can hold thousands).
    let project = camera.projector(bounds);
    grips
        .iter()
        .map(|g| {
            // Keep f64 eye-relative projection and its behind-eye guard.
            // An early as_vec3() conversion breaks UTM-scale precision.
            let (screen, dir) = match placed_marker(g, project(g.world), project) {
                Some((p, dir)) => (Point::new(bounds.x + p.x, bounds.y + p.y), dir),
                None => (Point::new(f32::NAN, f32::NAN), None),
            };
            (g.id, screen, g.is_midpoint, g.shape, dir)
        })
        .collect()
}

/// Paper-space variant: project grips using the 2-D linear `to_px` transform.
/// Parameters match the `to_px` closure in `paper_canvas.rs`.
pub fn grips_to_screen_paper(
    grips: &[GripDef],
    tx: f32,
    ty: f32,
    half_w: f32,
    half_h: f32,
    bounds: Rectangle,
) -> Vec<ScreenGrip> {
    let project = |world: DVec3| {
        Vec2::new(
            (world.x as f32 - tx + half_w) / (2.0 * half_w) * bounds.width,
            (ty + half_h - world.y as f32) / (2.0 * half_h) * bounds.height,
        )
    };
    grips
        .iter()
        .map(|g| {
            let projected = project(g.world);
            let screen = marker_screen_position(Point::new(projected.x, projected.y), g.shape);
            let dir = g.dir.map(|dir| {
                [
                    dir.x as f32 / (2.0 * half_w) * bounds.width,
                    dir.y as f32 / (2.0 * half_h) * bounds.height,
                ]
            });
            (g.id, screen, g.is_midpoint, g.shape, dir)
        })
        .collect()
}

/// Start of the ID range used by custom block parameter markers.
pub const CUSTOM_GRIP_ID_START: usize = usize::MAX / 2;

pub fn is_custom_block_marker(grip: &GripDef) -> bool {
    grip.id >= CUSTOM_GRIP_ID_START && matches!(grip.shape, GripShape::Triangle | GripShape::Arrow)
}

fn nearer_grip(
    distance: f32,
    best_distance: f32,
    grip: &GripDef,
    best: &Option<(usize, usize, bool, DVec3)>,
    grips: &[GripDef],
) -> bool {
    distance < best_distance
        || (distance == best_distance
            && is_custom_block_marker(grip)
            && best
                .as_ref()
                .is_some_and(|(index, _, _, _)| !is_custom_block_marker(&grips[*index])))
}

/// How close a segment's midpoint grip may come to another grip on screen
/// before it is hidden: about where the two markers start to overlap.
pub const GRIP_CROWD_PX: f32 = 2.0 * GRIP_HALF_PX + 2.0;

/// A segment's midpoint stretch grip (a section line's rectangles are not).
pub fn is_segment_mid(shape: GripShape, is_midpoint: bool) -> bool {
    shape == GripShape::Rectangle && is_midpoint
}

/// Which of the grips placed at `points` (`None` = off screen; true = a
/// segment's midpoint grip, see [`is_segment_mid`]) are midpoint grips
/// crowded by another grip: those are not drawn and not
/// picked, so a short segment's end grips stay visible and reachable when
/// the view is zoomed out.
pub fn crowded_segment_mids(points: &[(Option<Point>, bool)]) -> Vec<bool> {
    let cell = |p: Point| ((p.x / GRIP_CROWD_PX).floor() as i64, (p.y / GRIP_CROWD_PX).floor() as i64);
    let mut grid: rustc_hash::FxHashMap<(i64, i64), Vec<Point>> = Default::default();
    for (p, mid) in points {
        if let (Some(p), false) = (p, *mid) {
            grid.entry(cell(*p)).or_default().push(*p);
        }
    }
    points
        .iter()
        .map(|(p, mid)| {
            let Some(p) = p.filter(|_| *mid && !grid.is_empty()) else {
                return false;
            };
            let (cx, cy) = cell(p);
            (cx - 1..=cx + 1).any(|x| {
                (cy - 1..=cy + 1).any(|y| {
                    grid.get(&(x, y)).is_some_and(|near| {
                        near.iter().any(|q| (q.x - p.x).hypot(q.y - p.y) < GRIP_CROWD_PX)
                    })
                })
            })
        })
        .collect()
}

/// The nearest grip within `GRIP_THRESHOLD_PX` of `cursor`, given each grip's
/// screen place and distance from the cursor (`place`), crowded midpoint
/// grips left out.
fn nearest_grip(
    grips: &[GripDef],
    place: impl Fn(&GripDef) -> Option<(Point, f32)>,
) -> Option<(usize, usize, bool, DVec3)> {
    let placed: Vec<_> = grips.iter().map(place).collect();
    let crowded = crowded_segment_mids(
        &grips.iter().zip(&placed).map(|(g, p)| (p.map(|(p, _)| p), is_segment_mid(g.shape, g.is_midpoint))).collect::<Vec<_>>(),
    );
    let mut best_dist = GRIP_THRESHOLD_PX;
    let mut best: Option<(usize, usize, bool, DVec3)> = None;
    for (index, g) in grips.iter().enumerate() {
        let Some((_, d)) = placed[index].filter(|_| !crowded[index]) else {
            continue;
        };
        if nearer_grip(d, best_dist, g, &best, grips) {
            best_dist = d;
            best = Some((index, g.id, g.is_midpoint, g.world));
        }
    }
    best
}

/// Paper-space hit-test variant (mirrors `find_hit_grip` but uses 2-D projection).
pub fn find_hit_grip_paper(
    cursor: Point,
    grips: &[GripDef],
    tx: f32,
    ty: f32,
    half_w: f32,
    half_h: f32,
    bounds: Rectangle,
) -> Option<(usize, usize, bool, DVec3)> {
    nearest_grip(grips, |g| {
        let screen = marker_screen_position(
            Point::new(
                (g.world.x as f32 - tx + half_w) / (2.0 * half_w) * bounds.width,
                (ty + half_h - g.world.y as f32) / (2.0 * half_h) * bounds.height,
            ),
            g.shape,
        );
        Some((screen, screen.distance(cursor)))
    })
}

/// Find the closest grip within `GRIP_THRESHOLD_PX` pixels of `cursor`.
/// Returns `(grip_id, is_translate, world_pos)` if found, else `None`.
pub fn find_hit_grip(
    cursor: Point,
    grips: &[GripDef],
    camera: &crate::scene::view::camera::Camera,
    bounds: Rectangle,
) -> Option<(usize, usize, bool, DVec3)> {
    // One view matrix for every grip, not one per pointer move and grip.
    let project = camera.projector(bounds);
    nearest_grip(grips, |g| {
        let (screen, dir) = placed_marker(g, project(g.world), project)?;
        Some((Point::new(screen.x, screen.y), marker_distance(g.shape, screen, dir, cursor)))
    })
}

/// Project an f64 world point with an explicit relative-to-eye `(view_rot,
/// eye)` pair — the camera-less form of `Camera::project`. Used by the
/// in-viewport editing path, which supplies a *composed* model→screen view
/// (see `Scene::composed_viewport_view`) instead of a real camera. `pub`
/// so any other single-point world→screen projection (e.g. constraint-glyph
/// anchors) can reuse it instead of re-deriving the same NDC math.
pub fn project_rte(
    world: DVec3,
    view_rot: Mat4,
    eye: DVec3,
    bounds: Rectangle,
) -> Option<Vec2> {
    let rel = (world - eye).as_vec3();
    let clip = view_rot * rel.extend(1.0);
    if clip.w.abs() < 1e-9 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    Some(Vec2::new(
        (ndc.x * 0.5 + 0.5) * bounds.width,
        (0.5 - ndc.y * 0.5) * bounds.height,
    ))
}

/// Relative-to-eye variant of [`grips_to_screen`] taking a `(view_rot, eye)`
/// pair instead of a `Camera`, so the composed in-viewport view can project
/// model-space grips exactly like the GPU renders the viewport content.
pub fn grips_to_screen_rte(
    grips: &[GripDef],
    view_rot: Mat4,
    eye: DVec3,
    bounds: Rectangle,
) -> Vec<ScreenGrip> {
    grips
        .iter()
        .map(|g| {
            let project = |world: DVec3| project_rte(world, view_rot, eye, bounds);
            let (screen, dir) = match placed_marker(g, project(g.world), project) {
                Some((p, dir)) => (Point::new(bounds.x + p.x, bounds.y + p.y), dir),
                None => (Point::new(f32::NAN, f32::NAN), None),
            };
            (g.id, screen, g.is_midpoint, g.shape, dir)
        })
        .collect()
}

/// Relative-to-eye variant of [`find_hit_grip`] taking a `(view_rot, eye)`
/// pair instead of a `Camera`, for in-viewport (MSPACE) grip hit-testing.
pub fn find_hit_grip_rte(
    cursor: Point,
    grips: &[GripDef],
    view_rot: Mat4,
    eye: DVec3,
    bounds: Rectangle,
) -> Option<(usize, usize, bool, DVec3)> {
    let project = |world: DVec3| project_rte(world, view_rot, eye, bounds);
    nearest_grip(grips, |g| {
        let (screen, dir) = placed_marker(g, project(g.world), project)?;
        Some((Point::new(screen.x, screen.y), marker_distance(g.shape, screen, dir, cursor)))
    })
}

#[cfg(test)]
mod tests {

    #[test]
    fn custom_grips_win_coincident_hits_without_overriding_nearer_entity_grips() {
        use super::*;
        let scene = crate::scene::Scene::new();
        let bounds = Rectangle::with_size(iced::Size::new(1000., 800.));
        let mut camera = scene.view_state.camera.borrow_mut();
        camera.fit_to_bounds_f64(DVec3::new(-5., -4., 0.), DVec3::new(5., 4., 0.), 1.25);
        let standard = GripDef {
            id: 0,
            world: DVec3::ZERO,
            is_midpoint: false,
            shape: GripShape::Square,
            dir: None,
            axis: None,
        };
        let custom = GripDef {
            id: CUSTOM_GRIP_ID_START,
            world: DVec3::ZERO,
            is_midpoint: false,
            shape: GripShape::Triangle,
            dir: Some(DVec3::Y),
            axis: None,
        };
        let screen = camera.project(DVec3::ZERO, bounds).unwrap();
        let cursor = Point::new(screen.x, screen.y);
        for grips in [
            vec![standard.clone(), custom.clone()],
            vec![custom.clone(), standard.clone()],
        ] {
            assert_eq!(
                find_hit_grip(cursor, &grips, &camera, bounds).unwrap().1,
                CUSTOM_GRIP_ID_START
            );
            assert_eq!(
                find_hit_grip_rte(
                    cursor,
                    &grips,
                    camera.view_proj_rte(bounds),
                    camera.eye(),
                    bounds
                )
                .unwrap()
                .1,
                CUSTOM_GRIP_ID_START
            );
            assert_eq!(
                find_hit_grip_paper(Point::new(500., 400.), &grips, 0., 0., 5., 4., bounds)
                    .unwrap()
                    .1,
                CUSTOM_GRIP_ID_START
            );
        }
        let mut nearby = custom;
        nearby.world.x = 0.01;
        assert_eq!(
            find_hit_grip(cursor, &[standard, nearby], &camera, bounds)
                .unwrap()
                .1,
            0
        );
    }

    #[test]
    fn large_coordinate_grip_hit_matches_display_projection() {
        use super::*;
        let scene = crate::scene::Scene::new();
        let bounds = Rectangle::with_size(iced::Size::new(1200.0, 800.0));
        let mut camera = scene.view_state.camera.borrow_mut();
        let base = DVec3::new(1_000_000.0, 5_000_000.0, 0.0);
        camera.fit_to_bounds_f64(
            base - DVec3::new(15.0, 10.0, 0.0),
            base + DVec3::new(15.0, 10.0, 0.0),
            1.25,
        );
        let grip = GripDef {
            id: 42,
            world: base + DVec3::new(0.125, 0.25, 0.0),
            is_midpoint: false,
            shape: GripShape::Square,
            dir: None,
            axis: None,
        };
        let cursor = camera.project(grip.world, bounds).expect("visible grip");
        let cursor = Point::new(cursor.x, cursor.y);
        let hit = find_hit_grip(cursor, std::slice::from_ref(&grip), &camera, bounds)
            .expect("precise grip hit");
        assert_eq!(hit.1, 42);
        let on_screen = grips_to_screen(&[grip], &camera, bounds);
        assert!((on_screen[0].1.x - cursor.x).abs() < 0.001);
        assert!((on_screen[0].1.y - cursor.y).abs() < 0.001);
    }

}
