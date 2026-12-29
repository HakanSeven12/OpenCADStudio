//! The key plan of a set of sheets: a small plan of all its sheets, with the
//! sheet it is on marked. One block per set holds the cells and the names, and
//! one block per sheet holds that block with the mark, so a set of many sheets
//! does not draw every cell on every sheet.
//!
//! The blocks are in millimetres of paper from the upper right corner of the
//! key plan, and a layout in another unit scales its reference.

use document::entities::{AttachmentPoint, Insert, LwPolyline, MText, Wipeout};
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};
use glam::DVec2;

use super::Scene;
use crate::scene::block_service;

/// The layer of the key plans: turned off, they hide.
const LAYER: &str = "PLAN-SHEET-KEY";
/// The width of the frame around the current sheet, in millimetres.
const FRAME: f64 = 0.7;

#[derive(Clone, Debug, PartialEq)]
pub struct KeyPlan {
    /// Its upper right corner, in millimetres from the lower left corner of
    /// the paper.
    pub corner: DVec2,
    /// The lower left and upper right corner of each sheet, in millimetres
    /// from the upper right corner of the key plan.
    pub cells: Vec<[DVec2; 2]>,
    /// The height of the names, none when they do not fit.
    pub text_height: Option<f64>,
    /// The room a name leaves on each side of its cell.
    pub text_gap: f64,
}

fn rectangle([min, max]: [DVec2; 2]) -> LwPolyline {
    let mut frame = LwPolyline::from_points(
        [
            (min.x, min.y),
            (max.x, min.y),
            (max.x, max.y),
            (min.x, max.y),
        ]
        .map(|(x, y)| Vector2::new(x, y))
        .to_vec(),
    );
    frame.is_closed = true;
    frame
}

impl Scene {
    fn define_anonymous_block(&mut self, entities: Vec<EntityType>) -> String {
        let name = super::super::assoc_array::next_anonymous_name(&self.session.document);
        self.define_block_raw(&name, Vector3::ZERO, entities);
        name
    }

    /// The blocks that show `key`, one for each of the layouts `names`, which
    /// are in the order of its cells.
    pub fn define_key_plan(&mut self, key: &KeyPlan, names: &[String]) -> Vec<String> {
        self.ensure_sheet_layer(LAYER);
        let low = key
            .cells
            .iter()
            .fold(DVec2::ZERO, |low, [min, _]| low.min(*min));
        // The plan is under it.
        let mut entities = vec![EntityType::Wipeout(Box::new(Wipeout::from_corners(
            Vector3::new(low.x, low.y, 0.0),
            Vector3::ZERO,
        )))];
        entities.extend(
            key.cells
                .iter()
                .map(|cell| EntityType::LwPolyline(rectangle(*cell))),
        );
        if let Some(height) = key.text_height {
            entities.extend(key.cells.iter().map(|[min, max]| {
                let middle = (*min + *max) / 2.0;
                let mut text =
                    MText::with_value(String::new(), Vector3::new(middle.x, middle.y, 0.0))
                        .with_height(height)
                        .with_width(max.x - min.x - 2.0 * key.text_gap);
                text.attachment_point = AttachmentPoint::MiddleCenter;
                EntityType::MText(Box::new(text))
            }));
        }
        let all = self.define_anonymous_block(entities);
        // The names are fields, so a new name of a layout shows there too.
        let mut texts: Vec<Handle> = self
            .session
            .document
            .entities_in_block(&all)
            .filter(|entity| matches!(entity, EntityType::MText(_)))
            .map(|entity| entity.common().handle)
            .collect();
        texts.sort_unstable();
        for (text, name) in texts.into_iter().zip(names) {
            self.set_layout_name_field(text, r"%<\_FldIdx 0>%", name);
        }
        key.cells
            .iter()
            .map(|[min, max]| {
                let width = FRAME.min((*max - *min).min_element() / 4.0);
                // Inside its cell: the next sheet is not marked.
                let inset = DVec2::splat(width / 2.0);
                let mut frame = rectangle([*min + inset, *max - inset]);
                frame.constant_width = width;
                self.define_anonymous_block(vec![
                    EntityType::Insert(Box::new(Insert::new(&all, Vector3::ZERO))),
                    EntityType::LwPolyline(frame),
                ])
            })
            .collect()
    }

    /// Puts the key plan `block` on layout `name` with its upper right corner
    /// at `corner`. `present` is the key plan that is there; with `stay` it
    /// keeps its place, unless that is not on the paper any more. Returns
    /// whether it is at `corner` now.
    pub fn place_key_plan(
        &mut self,
        name: &str,
        block: &str,
        corner: DVec2,
        present: Option<Handle>,
        stay: bool,
    ) -> Option<(Handle, bool)> {
        let layout = self.paper_layout(name)?;
        let owner = layout.block_record;
        let (unit, origin) = Self::paper_frame(layout);
        let paper = super::page(layout);
        let place = origin + corner * unit;
        let handle = match present {
            Some(handle) => handle,
            None => {
                let mut insert = Insert::new(block, Vector3::ZERO);
                insert.common.layer = LAYER.to_string();
                insert.common.owner_handle = owner;
                self.add_entity(EntityType::Insert(Box::new(insert)))
            }
        };
        let EntityType::Insert(insert) = self.session.document.get_entity_mut(handle)? else {
            return None;
        };
        insert.block_name = block.to_string();
        let at = (DVec2::new(insert.insert_point.x, insert.insert_point.y) - origin) / unit;
        let on_paper = at.cmpge(DVec2::ZERO).all() && at.cmple(paper).all();
        let stays = stay && on_paper;
        if !stays {
            insert.insert_point = Vector3::new(place.x, place.y, 0.0);
            insert.set_scale_unchecked(unit, unit, unit);
            insert.rotation = 0.0;
        }
        Some((handle, !stays))
    }

    /// The blocks of the key plans `inserts`, and those inside them.
    pub fn key_plan_blocks(&self, inserts: &[Handle]) -> Vec<String> {
        let document = &self.session.document;
        let mut names = Vec::new();
        for handle in inserts {
            let Some(EntityType::Insert(insert)) = document.get_entity(*handle) else {
                continue;
            };
            names.push(insert.block_name.clone());
            names.extend(
                document
                    .entities_in_block(&insert.block_name)
                    .filter_map(|member| match member {
                        EntityType::Insert(all) => Some(all.block_name.clone()),
                        _ => None,
                    }),
            );
        }
        // A block with a name is the user's.
        names.retain(|name| name.starts_with("*U"));
        names.sort_unstable();
        names.dedup();
        names
    }

    /// Erases those of the key plan blocks `names` that nothing shows.
    pub fn drop_key_plan_blocks(&mut self, names: &[String]) {
        // The second pass takes the block that only the first ones held.
        for _ in 0..2 {
            let mut unused = block_service::purge_candidates(&self.session.document, &[]);
            unused.retain(|name| names.contains(name));
            let texts: Vec<Handle> = unused
                .iter()
                .flat_map(|name| self.session.document.entities_in_block(name))
                .filter(|entity| matches!(entity, EntityType::MText(_)))
                .map(|entity| entity.common().handle)
                .collect();
            for text in texts {
                self.session.document.remove_text_field(text);
            }
            block_service::erase_unreferenced(self, &unused);
        }
    }
}
