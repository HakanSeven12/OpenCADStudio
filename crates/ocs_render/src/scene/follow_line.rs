//! Lines that follow another line at a fixed distance: finding the source,
//! and moving the lines along when it changes. The relation itself is
//! [`crate::entities::follow_line`].
use document::types::{Handle, Transform, Vector3};
use document::{Document, EntityType};
use glam::DVec3;
use rustc_hash::FxHashSet;

use super::dimension_assoc_chain::walk_chain;
use super::{ChangeKind, Scene, WireModel};
use crate::entities::follow_line::{self as relation, Follow, Step};

/// A source line as the drawing shows it.
#[derive(Clone, Copy, Debug)]
struct Source {
    ends: (Vector3, Vector3),
    /// A reference that mirrors its content swaps the sides of the line.
    mirrored: bool,
}

fn plan_determinant(transform: &Transform) -> f64 {
    let m = &transform.matrix.m;
    m[0][0] * m[1][1] - m[0][1] * m[1][0]
}

fn source_of(doc: &Document, chain: &[Handle]) -> Option<Source> {
    let walked = walk_chain(doc, chain).ok()?;
    let EntityType::Line(line) = doc.get_entity(walked.entity)? else {
        return None;
    };
    Some(Source {
        ends: (walked.transform.apply(line.start), walked.transform.apply(line.end)),
        mirrored: plan_determinant(&walked.transform) < 0.0,
    })
}

impl Source {
    fn place(&self, offset: f64) -> Option<(Vector3, Vector3)> {
        relation::parallel(self.ends, if self.mirrored { -offset } else { offset })
    }

    /// The offset, in the relation's sense, at which `point` lies.
    fn offset_of(&self, point: Vector3) -> f64 {
        let left = relation::distance_left_of(self.ends, point);
        if self.mirrored {
            -left
        } else {
            left
        }
    }
}

/// Where the source of `follow` is now; `None` when it can't be found.
pub fn source_ends(doc: &Document, follow: &Follow) -> Option<(Vector3, Vector3)> {
    source_of(doc, &follow.chain()).map(|source| source.ends)
}

fn shown(doc: &Document, entity: &EntityType) -> bool {
    let common = entity.common();
    !common.invisible
        && doc
            .layers
            .get(&common.layer)
            .is_none_or(|layer| !layer.flags.off && !layer.flags.frozen)
}

/// The way to the line picked at `point`: `picked` itself, or the nearest
/// line inside the block reference `picked`.
pub fn line_at(doc: &Document, picked: Handle, point: DVec3) -> Option<Vec<Handle>> {
    fn walk(
        doc: &Document,
        chain: &mut Vec<Handle>,
        point: glam::DVec2,
        best: &mut Option<(f64, Vec<Handle>)>,
    ) {
        let Some(EntityType::Insert(insert)) = chain.last().and_then(|h| doc.get_entity(*h)) else {
            return;
        };
        let Some(record) = doc.block_records.get(&insert.block_name) else {
            return;
        };
        for &handle in &record.entity_handles {
            let Some(entity) = doc.get_entity(handle).filter(|e| shown(doc, e)) else {
                continue;
            };
            match entity {
                EntityType::Line(_) => {
                    chain.push(handle);
                    if let Some(Source { ends: (a, b), .. }) = source_of(doc, chain) {
                        let (a, b) = (glam::DVec2::new(a.x, a.y), glam::DVec2::new(b.x, b.y));
                        let along = b - a;
                        if along.length_squared() > 1e-24 {
                            let t = ((point - a).dot(along) / along.length_squared()).clamp(0.0, 1.0);
                            let distance = point.distance(a + along * t);
                            if best.as_ref().is_none_or(|(nearest, _)| distance < *nearest) {
                                *best = Some((distance, chain.clone()));
                            }
                        }
                    }
                    chain.pop();
                }
                EntityType::Insert(_) if chain.len() < 8 && !chain.contains(&handle) => {
                    chain.push(handle);
                    walk(doc, chain, point, best);
                    chain.pop();
                }
                _ => {}
            }
        }
    }
    match doc.get_entity(picked)? {
        EntityType::Line(_) => Some(vec![picked]),
        EntityType::Insert(_) => {
            let mut best = None;
            walk(doc, &mut vec![picked], point.truncate(), &mut best);
            best.map(|(_, chain)| chain)
        }
        _ => None,
    }
}

/// The relation of a line that is to follow the line at the end of `chain`,
/// `distance` away on the side of `side`. `in_reference` gives an object of a
/// block definition its handle in the external drawing it comes from: `None`
/// for a definition of this drawing, `Some(None)` when it has no lasting one.
pub fn relation_to(
    doc: &Document,
    chain: &[Handle],
    distance: f64,
    side: DVec3,
    in_reference: impl Fn(Handle) -> Option<Option<Handle>>,
) -> Option<Follow> {
    let source = source_of(doc, chain)?;
    let on = source.offset_of(Vector3::new(side.x, side.y, side.z));
    let offset = if on < 0.0 { -distance } else { distance };
    let (start, end) = source.place(offset)?;
    let path = chain[1..]
        .iter()
        .map(|&object| match in_reference(object) {
            None => Some(Step { object, in_reference: None }),
            Some(Some(source)) => Some(Step { object, in_reference: Some(source) }),
            Some(None) => None,
        })
        .collect::<Option<_>>()?;
    Some(Follow { offset, start, end, root: chain[0], path })
}

/// What an edit did to the following lines.
#[derive(Default)]
struct Moved {
    lines: Vec<(Handle, Vector3, Vector3)>,
    relations: Vec<(Handle, Option<Follow>)>,
}

/// Bring the lines `followers` in step with their sources, as far as one of
/// `changed` concerns them.
fn follow_changes(doc: &Document, followers: &[Handle], changed: &FxHashSet<Handle>) -> Moved {
    let mut moved = Moved::default();
    for &handle in followers {
        let Some(EntityType::Line(line)) = doc.get_entity(handle) else {
            continue;
        };
        let Some(mut follow) = Follow::read(&line.common.extended_data) else {
            continue;
        };
        let chain = follow.chain();
        let source_changed = chain.iter().any(|h| changed.contains(h));
        if !source_changed && !changed.contains(&handle) {
            continue;
        }
        let untouched = relation::is_at(line, (follow.start, follow.end));
        let source = source_of(doc, &chain);
        if let Some(mut target) = source.and_then(|source| source.place(follow.offset)) {
            // Moved, turned, mirrored or scaled together with its source, a
            // line goes on following it, at the distance it has now.
            if !untouched && source_changed && !relation::is_at(line, target) {
                let middle = (line.start + line.end) * 0.5;
                let offset = source.map_or(follow.offset, |source| source.offset_of(middle));
                if let Some(now) = source.and_then(|source| source.place(offset)) {
                    if relation::is_at(line, now) {
                        follow.offset = offset;
                        target = now;
                    }
                }
            }
            let there = relation::is_at(line, target);
            if there || untouched {
                if !there {
                    moved.lines.push((handle, target.0, target.1));
                }
                if !(there && untouched) {
                    (follow.start, follow.end) = target;
                    moved.relations.push((handle, Some(follow)));
                }
                continue;
            }
        }
        if !untouched {
            moved.relations.push((handle, None));
        }
    }
    moved
}

/// Bring every following line of a drawing just read up to date with the
/// references it was read with.
pub fn refresh_opened(doc: &mut Document) {
    let followers = relation::followers(doc);
    if followers.is_empty() {
        return;
    }
    let mut scene = Scene::new();
    scene.session.document = std::mem::take(doc);
    let changes: Vec<_> = followers
        .iter()
        .filter_map(|handle| relation::of(&scene.session.document, *handle))
        .map(|follow| (follow.root, ChangeKind::Modified))
        .collect();
    scene.refresh_following_lines(&changes);
    *doc = std::mem::take(&mut scene.session.document);
}

impl Scene {
    /// Move the lines that follow one of the changed objects, and end the
    /// relation of a line that was itself changed by hand.
    pub fn refresh_following_lines(
        &mut self,
        changes: &[(Handle, ChangeKind)],
    ) -> Vec<(Handle, ChangeKind)> {
        if changes.is_empty() || !self.session.document.app_ids.contains(relation::APP) {
            return Vec::new();
        }
        // The list may name lines that no longer follow, never miss one: an
        // object with a relation either came new or is named by its change.
        let mut followers = match self.memos.following_lines.borrow_mut().take() {
            Some(known) if changes.iter().all(|(_, kind)| matches!(kind, ChangeKind::Modified)) => known,
            _ => relation::followers(&self.session.document),
        };
        for (handle, _) in changes {
            if relation::of(&self.session.document, *handle).is_some() && !followers.contains(handle) {
                followers.push(*handle);
            }
        }
        let mut changed: FxHashSet<Handle> = changes.iter().map(|(handle, _)| *handle).collect();
        let mut result = Vec::new();
        let mut ended = 0usize;
        // A line may follow a line that follows a third one.
        for _ in 0..followers.len() {
            let moved = follow_changes(&self.session.document, &followers, &changed);
            if moved.lines.is_empty() && moved.relations.is_empty() {
                break;
            }
            changed = moved.lines.iter().map(|(handle, ..)| *handle).collect();
            for (handle, start, end) in moved.lines {
                self.record_following_line(handle);
                if let Some(EntityType::Line(line)) = self.session.document.get_entity_mut(handle) {
                    (line.start, line.end) = (start, end);
                }
                result.push((handle, ChangeKind::Modified));
            }
            for (handle, follow) in moved.relations {
                self.record_following_line(handle);
                ended += usize::from(follow.is_none());
                relation::set(&mut self.session.document, handle, follow.as_ref());
            }
        }
        *self.memos.following_lines.borrow_mut() = Some(followers);
        if ended > 0 {
            self.annotation_edits
                .center_notices
                .push(crate::tr!("follow-line", "ended", count = ended));
        }
        result
    }

    fn record_following_line(&mut self, handle: Handle) {
        if self.session.is_recording_undo() {
            let before = self.session.document.get_entity_arc(handle);
            self.record_undo_before(handle, before);
        }
    }

    /// Show where the sources of the selected following lines are.
    pub fn refresh_followed_sources(&mut self) {
        let mut ends = Vec::new();
        if self.session.document.app_ids.contains(relation::APP) {
            let selected = &self.session.selection_set.selected;
            // A big selection is no question about one relation.
            if selected.len() <= 32 {
                for handle in selected {
                    ends.extend(
                        relation::of(&self.session.document, *handle)
                            .and_then(|follow| source_ends(&self.session.document, &follow)),
                    );
                }
            }
        }
        if ends == self.highlights.followed_sources {
            return;
        }
        self.highlights.followed_source_wires = ends
            .iter()
            .enumerate()
            .map(|(index, (a, b))| {
                let mut wire = WireModel::solid_f64(
                    format!("{}followed-source:{index}", WireModel::HALO_PREFIX),
                    vec![[a.x, a.y, a.z], [b.x, b.y, b.z]],
                    WireModel::hover(),
                    false,
                );
                wire.set_fixed_screen_width(2.0);
                wire
            })
            .collect();
        self.highlights.followed_sources = ends;
        self.bump_hover();
    }
}
