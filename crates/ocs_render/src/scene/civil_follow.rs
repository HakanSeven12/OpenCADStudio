//! Corridors and profile views that follow what they are made from.
//!
//! An edited alignment, profile, assembly, target line or target surface
//! changes the corridors made from it. They are worked out again at once and
//! drawn from what the session keeps: nothing is added to the edit's undo step, and undoing
//! the edit finds the corridor as it was (see
//! [`crate::entities::corridor::shown`]).

use super::{ChangeKind, Scene};
use crate::entities::corridor::{self, Outcome, Rebuilds, Source};
use crate::entities::corridor_crossfall;
use document::classes::ToolsetEntity;
use document::classes::aec::civil::CivilKind;
use document::entities::{EntityType, ExtendedEntityData};
use document::{Document, Handle};
use rustc_hash::FxHashMap;
use std::sync::Arc;

/// A corridor an edit left behind.
#[derive(Debug, Clone, PartialEq)]
pub struct LeftBehind {
    pub name: String,
    /// Why it cannot be built; `None` when it keeps the sections the drawing
    /// holds because a rebuild here would lose some of them, or keeps its
    /// last shape because lines it follows are `gone`.
    pub reason: Option<String>,
    pub gone: Vec<ocs_model::entities::corridor_gone::Gone>,
}

/// A corridor, profile view or label group with what it is made from, all as
/// they were before the next edit.
struct Follower {
    handle: Handle,
    own: Arc<EntityType>,
    /// Each with its [`corridor::line_print`].
    from: FxHashMap<u64, (Arc<EntityType>, Option<u64>)>,
}

#[derive(Default)]
pub struct CivilFollow {
    followers: Option<Vec<Follower>>,
    /// What the app has yet to tell; it prints and clears them.
    pub notices: Vec<LeftBehind>,
    /// The lines corridors follow that went in this session, by what they
    /// were known by then: for a corridor that keeps no name of them.
    pub names: Vec<(u64, corridor_crossfall::Named)>,
}

impl CivilFollow {
    /// Another document, or a change that names no object.
    pub fn forget(&mut self) {
        self.followers = None;
    }
}

fn arch(entity: &EntityType) -> Option<&ToolsetEntity> {
    match entity {
        EntityType::Extended(x) => match &x.data {
            ExtendedEntityData::Civil(data) => Some(data),
            _ => None,
        },
        _ => None,
    }
}

fn follows(data: &ToolsetEntity) -> bool {
    matches!(data.dxf_name.as_str(), "AECC_CORRIDOR" | "AECC_PROFILE_VIEW" | "AECC_GRAPH_SECTION_VIEW") || data.dxf_name.contains("LABEL")
}

/// Keeps its points in the record of its site.
const FEATURE_LINE: &str = "AECC_FEATURE_LINE";

/// What a record that follows others can be made from. A corridor names
/// thousands of objects more, most of them its own.
fn is_followed(entity: &EntityType) -> bool {
    match arch(entity) {
        Some(data) => data.dxf_name == FEATURE_LINE || matches!(
            data.civil_kind(),
            Some(
                CivilKind::Alignment
                    | CivilKind::Profile
                    | CivilKind::Assembly
                    | CivilKind::Subassembly
                    | CivilKind::TinSurface
                    | CivilKind::GridSurface
            )
        ),
        None => !matches!(entity, EntityType::Extended(_)),
    }
}

fn follower(document: &Document, own: &EntityType) -> Option<Follower> {
    let data = arch(own).filter(|d| follows(d))?;
    let handle = own.common().handle;
    let mut from = FxHashMap::default();
    let mut named: Vec<u64> = data.typed_handles().iter().map(|r| r.0).collect();
    // The strings a strip carries on from are kept beside the record.
    named.extend(corridor_crossfall::of(own).into_iter().flat_map(|r| r.lines));
    named.sort_unstable();
    named.dedup();
    while let Some(h) = named.pop() {
        let Some(entity) = document.get_entity_arc(Handle::new(h)).filter(|e| is_followed(e)) else {
            continue;
        };
        // An assembly names its subassemblies; a corridor made here does not.
        if let Some(assembly) = arch(&entity).filter(|a| a.civil_kind() == Some(CivilKind::Assembly)) {
            let parts = assembly.assembly_layout().into_iter().flat_map(|l| l.attachments).map(|a| a.subassembly);
            named.extend(parts.filter(|h| !from.contains_key(h)));
        }
        let print = corridor::line_print(document, &entity);
        from.insert(h, (entity, print));
    }
    for h in crate::entities::civil::view_sources(data, document) {
        if let Some(entity) = document.get_entity_arc(Handle::new(h)) {
            from.entry(h).or_insert((entity, None));
        }
    }
    Some(Follower { handle, own: document.get_entity_arc(handle)?, from })
}

fn followers(document: &Document) -> Vec<Follower> {
    document.entities().filter_map(|e| follower(document, e)).collect()
}

impl Scene {
    /// Notes what the corridors, profile views and label groups are made
    /// from, so the next edit can tell what they were.
    pub fn watch_civil_followers(&mut self) {
        if self.civil_follow.followers.is_none() {
            self.civil_follow.followers = Some(followers(&self.session.document));
        }
    }

    /// Brings the corridors up to date that follow a feature line whose
    /// points changed, for an edit that names no object: the line's own
    /// record stays as it was.
    pub fn refresh_feature_line_followers(&mut self) {
        let document = &self.session.document;
        let mut moved = Vec::new();
        for f in self.civil_follow.followers.iter().flatten() {
            // Another document can use the same handles.
            if document.get_entity_arc(f.handle).is_none_or(|e| !Arc::ptr_eq(&e, &f.own)) {
                continue;
            }
            for (h, (was, print)) in &f.from {
                let handle = Handle::new(*h);
                let line = arch(was).is_some_and(|a| a.dxf_name == FEATURE_LINE);
                let now = document.get_entity(handle).filter(|_| line && !moved.contains(&(handle, ChangeKind::Modified)));
                if now.is_some_and(|e| corridor::line_print(document, e) != *print) {
                    moved.push((handle, ChangeKind::Modified));
                }
            }
        }
        self.refresh_civil_followers(&moved);
    }

    /// Brings what is made from `changes` up to date and returns it to be
    /// drawn again.
    pub fn refresh_civil_followers(&mut self, changes: &[(Handle, ChangeKind)]) -> Vec<(Handle, ChangeKind)> {
        if changes.is_empty() {
            return Vec::new();
        }
        let (document, rebuilds) = (&self.session.document, &self.session.rebuilds);
        // Not noted before this edit: what the corridors were made from is
        // not known.
        let before = self.civil_follow.followers.is_some();
        let mut known = self.civil_follow.followers.take().unwrap_or_else(|| followers(document));
        let changed: FxHashMap<Handle, ChangeKind> = changes.iter().map(|(h, k)| (*h, *k)).collect();
        let mut redraw = Vec::new();
        let mut notices = Vec::new();
        for f in &mut known {
            let itself = changed.contains_key(&f.handle);
            if !itself && !f.from.keys().any(|h| changed.contains_key(&Handle::new(*h))) {
                continue;
            }
            // One erased stays: undo brings it back.
            let Some(now) = document.get_entity(f.handle) else {
                continue;
            };
            if let Some(data) = arch(now) {
                let follow = match data.dxf_name.as_str() {
                    "AECC_CORRIDOR" => {
                        note_gone_names(document, f, &mut self.civil_follow.names);
                        follow_corridor(rebuilds, document, data, f, &changed, before, &self.civil_follow.names, &mut notices)
                    }
                    _ => true,
                };
                if follow {
                    redraw.push((f.handle, ChangeKind::Modified));
                }
            }
            if let Some(new) = follower(document, now) {
                *f = new;
            }
        }
        let added = changes.iter().filter(|(_, kind)| matches!(kind, ChangeKind::Added));
        for (h, _) in added {
            if known.iter().any(|f| f.handle == *h) {
                continue;
            }
            let Some(new) = document.get_entity(*h).and_then(|e| follower(document, e)) else {
                continue;
            };
            // A corridor nothing has built is drawn as it is made.
            let unbuilt = arch(&new.own).filter(|d| d.dxf_name == "AECC_CORRIDOR" && !corridor::is_built(d));
            if let Some(data) = unbuilt {
                rebuild(rebuilds, document, data, *h, &self.civil_follow.names, &mut notices);
                redraw.push((*h, ChangeKind::Modified));
            }
            known.push(new);
        }
        // The surfaces a corridor makes are drawn again with it.
        let corridors = redraw.iter().filter_map(|(h, _)| document.get_entity(*h).and_then(arch)).filter(|a| a.dxf_name == "AECC_CORRIDOR");
        let surfaces: Vec<Handle> = corridors.flat_map(corridor::surfaces).filter(|h| document.get_entity(*h).is_some()).collect();
        redraw.extend(surfaces.into_iter().map(|h| (h, ChangeKind::Modified)));
        self.civil_follow.followers = Some(known);
        self.civil_follow.notices.extend(notices);
        redraw
    }
}

/// Notes the names of the lines the corridor `was` followed that are gone
/// now, as they were known before.
fn note_gone_names(document: &Document, was: &Follower, names: &mut Vec<(u64, corridor_crossfall::Named)>) {
    for (h, (entity, _)) in &was.from {
        if document.get_entity(Handle::new(*h)).is_some() || names.iter().any(|n| n.0 == *h) {
            continue;
        }
        if let Some(name) = corridor_crossfall::name_of(entity) {
            names.push((*h, name));
        }
    }
}

fn rebuild(rebuilds: &Rebuilds, document: &Document, data: &ToolsetEntity, handle: Handle, known: &[(u64, corridor_crossfall::Named)], notices: &mut Vec<LeftBehind>) {
    let (reason, gone) = match corridor::rebuild_drawn(rebuilds, document, handle) {
        Ok(Outcome::Rebuilt { .. }) => return,
        Ok(Outcome::KeptBuilt { .. }) => (None, Vec::new()),
        Ok(Outcome::KeptLast { .. }) => (None, ocs_model::entities::corridor_gone::gone_known(document, handle, known)),
        Err(e) => (Some(e.to_string()), Vec::new()),
    };
    let name = corridor::name(data).unwrap_or_else(|| format!("{:X}", handle.value()));
    notices.push(LeftBehind { name, reason, gone });
}

/// Works the corridor `data` out again when an edit changed what it is made
/// from. Whether it is to be drawn again.
#[allow(clippy::too_many_arguments)]
fn follow_corridor(rebuilds: &Rebuilds, document: &Document, data: &ToolsetEntity, was: &Follower, changed: &FxHashMap<Handle, ChangeKind>, before: bool, known: &[(u64, corridor_crossfall::Named)], notices: &mut Vec<LeftBehind>) -> bool {
    let Some(old) = arch(&was.own) else {
        return false;
    };
    let then = |h: u64| was.from.get(&h).map(|(e, line)| Source { entity: e, line: *line }).or_else(|| corridor::source(document, h));
    let itself = changed.contains_key(&was.handle);
    let (rules_then, rules_now) = (corridor_crossfall::of(&was.own), corridor_crossfall::of_handle(document, was.handle.value()));
    let mut from = corridor::inputs(&then, old, &rules_then);
    from.extend(corridor::inputs(&|h| corridor::source(document, h), data, &rules_now));
    if !itself && !from.iter().any(|h| changed.contains_key(&Handle::new(*h))) {
        return false;
    }
    let built = corridor::is_built(old);
    if before && built {
        corridor::keep_stored(rebuilds, &then, old, was.handle.value(), &rules_then);
    }
    if corridor::is_settled(rebuilds, document, data) {
        return true;
    }
    let drawn = corridor::was_rebuilt(rebuilds, old);
    let inputs_changed = from.iter().any(|h| changed.contains_key(&Handle::new(*h))) || !corridor::same_definition(old, data) || rules_then != rules_now;
    // One nothing has built or drawn is left alone, and one restyled keeps
    // the sections the drawing holds.
    if !(built || drawn) || !inputs_changed && !drawn {
        return false;
    }
    rebuild(rebuilds, document, data, was.handle, known, notices);
    true
}
