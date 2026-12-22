//! Picking and snapping among the plain points of a resident set.
//!
//! The points are rows of a [`PointTable`] and in no wire index. A query
//! finds the rows it may concern by position, builds the wires of those and
//! hands them to the same hit tests and the same snapper as every other wire,
//! so a point answers as it did when it was a wire of the set.

use glam::{DVec3, Mat4};
use iced::Rectangle;

use crate::scene::model::wire_model::WireModel;
use crate::scene::pick::interaction_index::ScreenRectFrustum;
use crate::scene::point_table::{PointRow, PointTable};
use document::types::Handle;

/// The part of a view a query asks about.
#[derive(Clone, Copy, Debug)]
pub struct PointArea {
    /// Its world XY box, used in a flat view.
    pub aabb: [f64; 4],
    /// The same area on screen, used in a tilted or perspective view.
    pub rect: [f32; 4],
    pub view_rot: Mat4,
    pub eye: DVec3,
    pub bounds: Rectangle,
}

/// How far a glyph goes from its point: in the world, and on screen for a
/// relative size, which is a share of the view's height at any depth.
struct Reach {
    world: f64,
    px: f64,
}

impl PointArea {
    /// The area within `radius_px` of `cursor`, or `None` when the cursor is
    /// nowhere on screen.
    pub fn around(
        cursor: DVec3,
        radius_px: f32,
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> Option<Self> {
        let clip = view_rot * (cursor - eye).as_vec3().extend(1.0);
        if !clip.is_finite() || clip.w <= 1e-6 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        let (x, y) = (
            (ndc.x + 1.0) * 0.5 * bounds.width,
            (1.0 - ndc.y) * 0.5 * bounds.height,
        );
        let r = radius_px.max(0.0);
        let area = Self {
            aabb: [cursor.x, cursor.y, cursor.x, cursor.y],
            rect: [x - r, y - r, x + r, y + r],
            view_rot,
            eye,
            bounds,
        };
        let world = f64::from(r) / area.pixels_per_unit()?;
        Some(Self {
            aabb: [
                cursor.x - world,
                cursor.y - world,
                cursor.x + world,
                cursor.y + world,
            ],
            ..area
        })
    }

    fn is_flat(&self) -> bool {
        self.view_rot.z_axis.x.abs() < 1e-9
            && self.view_rot.z_axis.y.abs() < 1e-9
            && (self.view_rot.w_axis.w - 1.0).abs() < 1e-6
    }

    /// The scale of a flat view, the smaller one of its two axes.
    fn pixels_per_unit(&self) -> Option<f64> {
        let along = |axis: glam::Vec4| {
            (f64::from(axis.x * self.bounds.width) * 0.5)
                .hypot(f64::from(axis.y * self.bounds.height) * 0.5)
        };
        if !self.is_flat() {
            return Some(1.0);
        }
        let scale = along(self.view_rot.x_axis).min(along(self.view_rot.y_axis));
        (scale > 1e-6).then_some(scale)
    }

    fn reach(&self, points: &PointTable) -> Reach {
        let row = self.view_rot.row(3);
        let perspective = row.truncate().length_squared() > 0.0;
        Reach {
            world: points.reach(0.0),
            px: points.reach_px(self.bounds.height, perspective),
        }
    }

    /// The rows whose point lies in the area widened by `reach`.
    fn rows<'p>(&self, points: &'p PointTable, reach: &Reach) -> Vec<&'p PointRow> {
        use crate::par::prelude::*;
        if self.is_flat() {
            let Some(scale) = self.pixels_per_unit() else {
                return points.rows().collect();
            };
            let pad = reach.world + reach.px / scale;
            let [x0, y0, x1, y1] = self.aabb;
            let mut out = Vec::new();
            points.for_each_in(&[x0 - pad, y0 - pad, x1 + pad, y1 + pad], |row| {
                out.push(row)
            });
            return out;
        }
        let px = reach.px as f32;
        let [x0, y0, x1, y1] = self.rect;
        let frustum = ScreenRectFrustum::new(
            [x0 - px, y0 - px, x1 + px, y1 + px],
            self.view_rot,
            self.eye,
            self.bounds,
        );
        let pad = reach.world;
        // A point that draws nothing is tested by its box, on the XY plane.
        let ground = if points.draws_glyphs() {
            [f64::INFINITY, f64::NEG_INFINITY]
        } else {
            [0.0; 2]
        };
        points
            .chunks()
            .par_iter()
            .filter(|chunk| {
                let ([x0, y0, x1, y1], [z0, z1]) = (chunk.bounds(), chunk.z_range());
                let (z0, z1) = (z0.min(ground[0]), z1.max(ground[1]));
                x0 <= x1
                    && frustum.aabb_intersects(
                        [x0 - pad, y0 - pad, z0 - pad],
                        [x1 + pad, y1 + pad, z1 + pad],
                    )
            })
            .flat_map_iter(|chunk| {
                chunk.live().filter(|row| {
                    let [x, y, z] = row.location;
                    let (z0, z1) = (z.min(ground[0]), z.max(ground[1]));
                    frustum
                        .aabb_intersects([x - pad, y - pad, z0 - pad], [x + pad, y + pad, z1 + pad])
                })
            })
            .collect()
    }
}

impl PointTable {
    /// The wires of the points an aperture may touch: with their glyphs for a
    /// pick, by their positions alone for a snap.
    pub fn wires_near(&self, area: &PointArea, snap: bool) -> Vec<WireModel> {
        if self.is_empty() {
            return Vec::new();
        }
        // A pixel more than asked: the hit test and the snapper decide.
        let mut reach = if snap {
            Reach {
                world: 0.0,
                px: 0.0,
            }
        } else {
            area.reach(self)
        };
        reach.px += 1.0;
        area.rows(self, &reach)
            .into_iter()
            .map(|row| self.wire(row))
            .collect()
    }

    /// The points whose glyph may meet the area.
    pub fn handles_near(&self, area: &PointArea) -> Vec<Handle> {
        if self.is_empty() {
            return Vec::new();
        }
        let mut reach = area.reach(self);
        reach.px += 1.0;
        area.rows(self, &reach)
            .into_iter()
            .map(|row| row.handle)
            .collect()
    }

    /// The points of the area that `test`, an area hit test of wires, names;
    /// of `only` when that is given.
    ///
    /// The wires are built a run at a time and dropped again, so a window
    /// over a whole drawing never holds them all. With `box_test` the area is
    /// a box: a glyph wholly inside is caught without a wire.
    pub fn handles_hit(
        &self,
        area: &PointArea,
        box_test: bool,
        only: Option<&rustc_hash::FxHashSet<Handle>>,
        test: impl Fn(&Vec<WireModel>) -> Vec<Handle> + Sync,
    ) -> Vec<Handle> {
        use crate::par::prelude::*;
        const RUN: usize = 1024;
        if self.is_empty() {
            return Vec::new();
        }
        let mut reach = area.reach(self);
        reach.px += 1.0;
        let rows: Vec<&PointRow> = match only {
            // Few handles are looked up; many are looked for among the rows.
            Some(only) if only.len() < self.len() / 4 => {
                only.iter().filter_map(|handle| self.row(handle)).collect()
            }
            _ => area.rows(self, &reach),
        };
        // What is caught whole: inside the pane too, which can clip the box.
        let inside = (box_test && self.draws_glyphs()).then(|| {
            let [x0, y0, x1, y1] = area.rect;
            let px = reach.px as f32;
            let inner = [
                x0.max(0.0) + px,
                y0.max(0.0) + px,
                x1.min(area.bounds.width) - px,
                y1.min(area.bounds.height) - px,
            ];
            (inner[0] < inner[2] && inner[1] < inner[3])
                .then(|| ScreenRectFrustum::new(inner, area.view_rot, area.eye, area.bounds))
        });
        let inside = inside.flatten();
        rows.par_chunks(RUN)
            .flat_map_iter(|rows| {
                let mut caught = Vec::new();
                let mut wires = Vec::new();
                for &row in rows {
                    if only.is_some_and(|only| !only.contains(&row.handle)) {
                        continue;
                    }
                    let template = &self.styles()[row.style as usize].look.template;
                    if template.reference_only {
                        continue;
                    }
                    let at = row.location;
                    let whole = inside.as_ref().is_some_and(|inside| {
                        inside.aabb_contained(
                            at.map(|v| v - reach.world),
                            at.map(|v| v + reach.world),
                        )
                    });
                    if whole {
                        caught.push(row.handle);
                    } else {
                        wires.push(self.wire(row));
                    }
                }
                if !wires.is_empty() {
                    caught.extend(test(&wires));
                }
                caught
            })
            .collect()
    }
}
