//! CREATECOMPOSITESURFACE: one TIN surface made from several, kept live.
//!
//! Three methods:
//! - **Paste in order**: each source wins over the ones before it wherever
//!   it has triangles; the ones before it show elsewhere (in its holes
//!   too). Stored as a TIN surface with one paste definition per source and
//!   the automatic rebuild option, so the drawing's own format keeps it as a
//!   composite.
//! - **Lowest** / **Highest**: the lowest (highest) source at every point,
//!   whatever the order (`ocs_tin::extreme_surface`: the sources cut along
//!   the lines where they cross, so no source point is below the lowest or
//!   above the highest). That has no definition in the drawing's format: the
//!   result is a plain TIN surface of its own triangles, and the surface
//!   keeps its method and sources in XDATA [`COMPOSITE_SURFACE_APP`].
//!
//! When a source changes, every composite that uses it is worked out again
//! (and the composites that use those, each after its sources); a deleted
//! source is dropped from the list. The rebuilt surface keeps its handle,
//! name, description, style, layer and colour, so whatever uses it follows.
//! One that cannot be worked out again keeps its old shape; the session
//! remembers that ([`CompositeRebuilds`]), the drawing stores nothing of it.

use document::classes::civil as c3d;
use document::entities::ExtendedEntityData;
use document::types::Color;
use document::xdata::XDataValue;
use document::{Document, EntityType, Handle};
use ocs_model::entities::civil::{drawing_point, engine_source, metres_per_unit};
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::hash::{Hash, Hasher};

/// The application name under which a lowest or highest composite keeps
/// its method and sources.
pub const COMPOSITE_SURFACE_APP: &str = "OCS_COMPOSITESURFACE";

/// The XDATA record's first value: what the surface is.
const KIND: &str = "COMPOSITESURFACE";

/// In the XDATA record, before the handle of a source switched off.
const OFF: &str = "OFF";

/// How a composite is made from its sources.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Each source wins over the ones before it where it has triangles.
    PasteInOrder,
    /// The lowest source at every point.
    Lowest,
    /// The highest source at every point.
    Highest,
}

impl Method {
    pub const ALL: [Method; 3] = [Method::PasteInOrder, Method::Lowest, Method::Highest];

    /// The word the command line and the XDATA use.
    pub fn keyword(self) -> &'static str {
        match self {
            Method::PasteInOrder => "PASTE",
            Method::Lowest => "LOWEST",
            Method::Highest => "HIGHEST",
        }
    }

    pub fn from_keyword(word: &str) -> Option<Method> {
        Method::ALL
            .into_iter()
            .find(|m| m.keyword().eq_ignore_ascii_case(word.trim()))
    }

    fn extreme(self) -> Option<ocs_tin::Extreme> {
        match self {
            Method::PasteInOrder => None,
            Method::Lowest => Some(ocs_tin::Extreme::Lowest),
            Method::Highest => Some(ocs_tin::Extreme::Highest),
        }
    }
}

/// A composite: its method and its sources, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Composite {
    pub method: Method,
    pub sources: Vec<Handle>,
    /// The sources switched off: kept in the list, left out of the surface.
    pub off: Vec<Handle>,
}

impl Composite {
    /// The sources switched on, in order: the ones the surface is made of.
    pub fn active(&self) -> Vec<Handle> {
        self.sources.iter().copied().filter(|s| !self.off.contains(s)).collect()
    }
}

/// What a new composite shows besides its geometry.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompositeProperties {
    pub name: String,
    pub description: String,
    /// The layer, which must exist.
    pub layer: String,
    /// The colour; ByLayer when `None`.
    pub color: Option<Color>,
}

fn arch(entity: &EntityType) -> Option<&document::classes::arch::ArchEntityData> {
    let EntityType::Extended(x) = entity else {
        return None;
    };
    let ExtendedEntityData::Arch(a) = &x.data else {
        return None;
    };
    Some(a)
}

/// The TIN surface record at `handle`.
fn tin_record(
    document: &Document,
    handle: Handle,
) -> Option<&document::classes::arch::ArchEntityData> {
    document
        .get_entity(handle)
        .and_then(arch)
        .filter(|a| a.dxf_name == "AECC_TIN_SURFACE")
}

fn refused(e: document::error::DxfError) -> String {
    match e {
        document::error::DxfError::Parse(message) => message,
        e => e.to_string(),
    }
}

/// The composite a surface's XDATA describes: a lowest or highest one,
/// or the full list of a paste composite with a source switched off.
fn link_of(entity: &EntityType) -> Option<Composite> {
    let record = entity
        .common()
        .extended_data
        .records()
        .iter()
        .find(|r| r.application_name == COMPOSITE_SURFACE_APP)?;
    let mut values = record.values.iter();
    match values.next()? {
        XDataValue::String(kind) if kind == KIND => {}
        _ => return None,
    }
    let method = match values.next()? {
        XDataValue::String(word) => Method::from_keyword(word)?,
        _ => return None,
    };
    let (mut sources, mut off, mut next_off) = (Vec::new(), Vec::new(), false);
    for v in values {
        match v {
            XDataValue::String(word) if word == OFF => next_off = true,
            XDataValue::Handle(h) => {
                sources.push(*h);
                if std::mem::take(&mut next_off) {
                    off.push(*h);
                }
            }
            _ => {}
        }
    }
    Some(Composite { method, sources, off })
}

fn xdata_of(composite: &Composite) -> Vec<XDataValue> {
    let mut values = vec![
        XDataValue::String(KIND.into()),
        XDataValue::String(composite.method.keyword().into()),
    ];
    for h in &composite.sources {
        if composite.off.contains(h) {
            values.push(XDataValue::String(OFF.into()));
        }
        values.push(XDataValue::Handle(*h));
    }
    values
}

/// The composite surface `handle` is: a lowest or highest one, or a TIN
/// surface that only pastes surfaces and rebuilds itself (made here or in
/// another application). `None` for anything else.
pub fn composite_of(document: &Document, handle: Handle) -> Option<Composite> {
    let entity = document.get_entity(handle)?;
    let record = tin_record(document, handle)?;
    let link = link_of(entity);
    if let Some(link) = link.as_ref().filter(|l| l.method != Method::PasteInOrder) {
        return Some(link.clone());
    }
    let (definitions, auto) = record.tin_definitions()?;
    let pastes_only = !definitions.is_empty()
        && definitions
            .iter()
            .all(|d| d.operation == c3d::TinOperation::PasteSurface);
    if !(auto && pastes_only) {
        return None;
    }
    let pasted: Vec<Handle> = definitions
        .iter()
        .filter_map(|d| d.sources.first().map(|h| Handle::new(*h)))
        .collect();
    // The full list kept beside the definitions holds while its sources
    // switched on are the ones pasted: an edit elsewhere wins.
    Some(
        link.filter(|l| l.active() == pasted).unwrap_or(Composite {
            method: Method::PasteInOrder,
            sources: pasted,
            off: Vec::new(),
        }),
    )
}

/// Whether `target` is `from` or one of the surfaces it is made of,
/// directly or through other composites.
fn reaches(document: &Document, from: Handle, target: Handle, seen: &mut Vec<Handle>) -> bool {
    if from == target {
        return true;
    }
    if seen.contains(&from) {
        return false;
    }
    seen.push(from);
    composite_of(document, from).is_some_and(|c| {
        c.sources
            .iter()
            .any(|s| reaches(document, *s, target, seen))
    })
}

/// Refuses sources that cannot make a composite (of `target`, when it is
/// one already): none, every one switched off, one given twice, one
/// switched on that is no surface with triangles, or one made from the
/// composite itself.
fn check_sources(
    document: &Document,
    target: Option<Handle>,
    sources: &[Handle],
    off: &[Handle],
) -> Result<(), String> {
    if sources.is_empty() {
        return Err("a composite needs one or more source surfaces".into());
    }
    if sources.iter().all(|s| off.contains(s)) {
        return Err("every source surface is switched off: one has to stay on".into());
    }
    for (k, s) in sources.iter().enumerate() {
        if sources[..k].contains(s) {
            return Err("a source surface is in the list twice".into());
        }
        if let Some(t) = target {
            if reaches(document, *s, t, &mut Vec::new()) {
                return Err(
                    "the composite cannot be made from itself (a source is made from it)".into(),
                );
            }
        }
        if off.contains(s) {
            if document.get_entity(*s).is_none() {
                return Err("a source surface switched off is gone".into());
            }
            continue;
        }
        engine_source(document, *s)
            .map_err(|_| "a source is not a surface with triangles".to_string())?;
    }
    Ok(())
}

/// The paste definitions of the sources, in order.
fn paste_definitions(
    document: &Document,
    sources: &[Handle],
) -> Result<Vec<c3d::TinDefinition>, String> {
    sources
        .iter()
        .map(|h| {
            let name = document
                .get_entity(*h)
                .and_then(arch)
                .and_then(|a| a.surface_name())
                .ok_or("a source is not a surface")?;
            Ok(c3d::TinDefinition {
                operation: c3d::TinOperation::PasteSurface,
                id: [0; 16],
                texts: vec![name],
                sources: vec![h.value()],
            })
        })
        .collect()
}

/// The lowest or highest of the sources, by the surface engine.
pub fn work_out(
    document: &Document,
    extreme: ocs_tin::Extreme,
    sources: &[Handle],
) -> Result<ocs_tin::Tin, String> {
    let triangles = sources
        .iter()
        .map(|h| engine_source(document, *h))
        .collect::<Result<Vec<_>, _>>()?;
    ocs_tin::extreme_surface(&triangles, extreme, metres_per_unit(document)).map_err(|e| e.0)
}

/// Adds `tin` as a static TIN surface with `props` (and `style`, the
/// drawing's default when `None`): written first as a surface of its own
/// triangles, then, when it has a description or a style of its own, copied
/// with them.
fn add_static(
    document: &mut Document,
    props: &c3d::SurfaceProperties,
    tin: &ocs_tin::Tin,
) -> Result<Handle, String> {
    let vertices: Vec<_> = tin.vertices.iter().map(|p| drawing_point(*p)).collect();
    let hidden: Vec<bool> = tin.drawn.iter().map(|d| !d).collect();
    let first = c3d::add_tin_surface_from_triangles(
        document,
        &props.name,
        &vertices,
        &tin.triangles,
        &hidden,
        props.layer.as_deref(),
    )
    .map_err(refused)?;
    // Writing a large surface takes seconds: the copy only when there is
    // something to add to the first one.
    let style = properties_of(document, first).and_then(|p| p.style);
    if props.description.is_empty() && (props.style.is_none() || props.style == style) {
        return Ok(first);
    }
    let stored = tin_record(document, first).and_then(|a| a.tin_surface());
    document.remove_entity(first);
    let stored = stored.ok_or("the composite surface could not be written")?;
    c3d::add_tin_surface_copy(document, props, &stored).map_err(refused)
}

/// The name, description and style of the TIN surface `handle`.
fn properties_of(document: &Document, handle: Handle) -> Option<c3d::SurfaceProperties> {
    let entity = document.get_entity(handle)?;
    let record = tin_record(document, handle)?;
    let strings = record.decode().strings;
    let description = if strings.len() >= 3 {
        strings[strings.len() - 2].clone()
    } else {
        String::new()
    };
    let style = match record.typed_handles().last() {
        Some((h, 5)) if *h != 0 => Some(Handle::new(*h)),
        _ => None,
    };
    Some(c3d::SurfaceProperties {
        name: record.surface_name().unwrap_or_default(),
        description,
        style,
        layer: Some(entity.common().layer.clone()),
    })
}

/// Puts `tin` in place of the triangles of the static surface `handle`:
/// the same handle and entity properties (layer, colour, XDATA ...), name,
/// description and style.
fn replace_static(
    document: &mut Document,
    handle: Handle,
    tin: &ocs_tin::Tin,
) -> Result<(), String> {
    let props = properties_of(document, handle).ok_or("not a TIN surface")?;
    let fresh = add_static(document, &props, tin)?;
    let Some(EntityType::Extended(fresh)) = document.remove_entity(fresh) else {
        return Err("the composite surface could not be written".into());
    };
    match document.get_entity_mut(handle) {
        Some(EntityType::Extended(old)) => {
            old.data = fresh.data;
            Ok(())
        }
        _ => Err("the composite surface is gone".into()),
    }
}

/// A composite worked out and checked, not yet written: the paste
/// definitions, or the lowest or highest surface's triangles.
#[derive(Clone, Debug)]
pub struct Prepared {
    pub composite: Composite,
    definitions: Vec<c3d::TinDefinition>,
    tin: Option<ocs_tin::Tin>,
}

/// Checks `sources` and works the composite out by `method`, changing
/// nothing; `target` is the composite it will replace, if any. Refused when
/// `target` is no composite, no source is given, one is given twice, is no
/// surface with triangles, or is made from `target`.
pub fn prepare(
    document: &Document,
    target: Option<Handle>,
    method: Method,
    sources: &[Handle],
) -> Result<Prepared, String> {
    prepare_switched(document, target, method, sources, &[])
}

/// [`prepare`] with the sources `off` (among `sources`) switched off: they
/// keep their place in the list and are left out of the surface. Refused
/// also when every source is switched off.
pub fn prepare_switched(
    document: &Document,
    target: Option<Handle>,
    method: Method,
    sources: &[Handle],
    off: &[Handle],
) -> Result<Prepared, String> {
    if let Some(t) = target {
        composite_of(document, t).ok_or("not a composite surface")?;
    }
    check_sources(document, target, sources, off)?;
    let composite = Composite {
        method,
        sources: sources.to_vec(),
        off: off.iter().copied().filter(|h| sources.contains(h)).collect(),
    };
    let active = composite.active();
    let (definitions, tin) = match method.extreme() {
        None => (paste_definitions(document, &active)?, None),
        Some(extreme) => (Vec::new(), Some(work_out(document, extreme, &active)?)),
    };
    Ok(Prepared {
        composite,
        definitions,
        tin,
    })
}

/// The XDATA a composite keeps: a lowest or highest one always, a paste
/// composite only while a source is switched off.
fn link_data(composite: &Composite) -> Option<Vec<XDataValue>> {
    (composite.method != Method::PasteInOrder || !composite.off.is_empty())
        .then(|| xdata_of(composite))
}

/// Adds the prepared composite with `props`. Returns its handle.
pub fn apply_create(
    document: &mut Document,
    props: &CompositeProperties,
    prepared: &Prepared,
) -> Result<Handle, String> {
    let surface = c3d::SurfaceProperties {
        name: props.name.clone(),
        description: props.description.clone(),
        style: None,
        layer: Some(props.layer.clone()),
    };
    let handle = match &prepared.tin {
        None => {
            let handle = c3d::add_tin_surface_with_properties(
                document,
                &surface,
                &prepared.definitions,
                true,
            )
            .map_err(refused)?;
            if let Some(data) = link_data(&prepared.composite) {
                ocs_model::entities::dispatch::set_entity_xdata(
                    document,
                    handle,
                    COMPOSITE_SURFACE_APP,
                    Some(data),
                );
            }
            handle
        }
        Some(tin) => {
            let handle = add_static(document, &surface, tin)?;
            ocs_model::entities::dispatch::set_entity_xdata(
                document,
                handle,
                COMPOSITE_SURFACE_APP,
                Some(xdata_of(&prepared.composite)),
            );
            handle
        }
    };
    if let (Some(color), Some(entity)) = (props.color, document.get_entity_mut(handle)) {
        entity.common_mut().color = color;
    }
    Ok(handle)
}

/// Puts the prepared composite in place of the composite `handle`; its
/// name, description, style and elevation colors stay.
pub fn apply_update(
    document: &mut Document,
    handle: Handle,
    prepared: &Prepared,
) -> Result<(), String> {
    match &prepared.tin {
        None => {
            c3d::set_tin_surface_definitions(document, handle, &prepared.definitions, true)
                .map_err(refused)?;
            ocs_model::entities::civil::refresh_elevation_ranges(document, handle);
            ocs_model::entities::dispatch::set_entity_xdata(
                document,
                handle,
                COMPOSITE_SURFACE_APP,
                link_data(&prepared.composite),
            );
        }
        Some(tin) => {
            let ranges = ocs_model::entities::civil::elevation_ranges(document, handle);
            replace_static(document, handle, tin)?;
            if !ranges.is_empty() {
                ocs_model::entities::civil::set_elevation_ranges(document, handle, &ranges)
                    .map_err(refused)?;
            }
            ocs_model::entities::dispatch::set_entity_xdata(
                document,
                handle,
                COMPOSITE_SURFACE_APP,
                Some(xdata_of(&prepared.composite)),
            );
        }
    }
    Ok(())
}

/// Adds a composite of `sources` (in order) made by `method`, with
/// `props`. Returns its handle. Refused, nothing added, when a source is
/// not a surface with triangles or is given twice, or the layer does not
/// exist.
pub fn create(
    document: &mut Document,
    props: &CompositeProperties,
    method: Method,
    sources: &[Handle],
) -> Result<Handle, String> {
    let prepared = prepare(document, None, method, sources)?;
    apply_create(document, props, &prepared)
}

/// Makes the composite `handle` again from `sources` by `method` (either
/// may differ from what it was made with); its name, description and style
/// stay. Refused, the surface unchanged, when it is no composite, a source
/// cannot be used (see [`prepare`]) or one is made from the composite.
pub fn update(
    document: &mut Document,
    handle: Handle,
    method: Method,
    sources: &[Handle],
) -> Result<(), String> {
    let prepared = prepare(document, Some(handle), method, sources)?;
    apply_update(document, handle, &prepared)
}

/// [`update`] with the sources `off` switched off.
pub fn update_switched(
    document: &mut Document,
    handle: Handle,
    method: Method,
    sources: &[Handle],
    off: &[Handle],
) -> Result<(), String> {
    let prepared = prepare_switched(document, Some(handle), method, sources, off)?;
    apply_update(document, handle, &prepared)
}

/// Sets the layer (which must exist) and the colour of the composite
/// `handle`.
pub fn set_layer_and_color(
    document: &mut Document,
    handle: Handle,
    layer: &str,
    color: Option<Color>,
) -> Result<(), String> {
    let layer_handle = document
        .layers
        .get(layer)
        .map(|l| l.handle)
        .ok_or("the layer does not exist")?;
    let entity = document
        .get_entity_mut(handle)
        .ok_or("the composite surface is gone")?;
    let common = entity.common_mut();
    common.layer = layer.to_string();
    common.layer_handle = Some(layer_handle);
    common.color = color.unwrap_or(Color::ByLayer);
    Ok(())
}

/// The composites to rebuild after `changed` changed (and `removed` was
/// deleted), each after the ones among them it is made from, with the
/// sources each keeps: none for a composite that lost them all, which cannot
/// be rebuilt.
pub fn rebuild_order(
    document: &Document,
    changed: &[Handle],
    removed: &[Handle],
) -> Vec<(Handle, Composite)> {
    let composites: Vec<(Handle, Composite)> = document
        .entities()
        .filter_map(|e| {
            let h = e.common().handle;
            composite_of(document, h).map(|c| (h, c))
        })
        .collect();
    if composites.is_empty() {
        return Vec::new();
    }
    // The composites the changes reach, through composites made of them.
    let mut reached: Vec<Handle> = Vec::new();
    let mut todo: Vec<Handle> = changed.iter().chain(removed).copied().collect();
    while let Some(h) = todo.pop() {
        for (c, composite) in &composites {
            if composite.active().contains(&h) && !reached.contains(c) && !changed.contains(c) {
                reached.push(*c);
                todo.push(*c);
            }
        }
    }
    // Each after the reached composites it is made of; a loop (only in a
    // drawing written elsewhere) is left out.
    let mut order = Vec::new();
    let mut left = reached;
    while !left.is_empty() {
        let ready: Vec<Handle> = left
            .iter()
            .copied()
            .filter(|c| {
                composites
                    .iter()
                    .find(|(h, _)| h == c)
                    .is_some_and(|(_, k)| !k.active().iter().any(|s| left.contains(s)))
            })
            .collect();
        if ready.is_empty() {
            break;
        }
        left.retain(|c| !ready.contains(c));
        order.extend(ready);
    }
    order
        .into_iter()
        .filter_map(|c| {
            let (_, mut composite) = composites.iter().find(|(h, _)| *h == c)?.clone();
            let kept = |s: &Handle| !removed.contains(s) && document.get_entity(*s).is_some();
            composite.sources.retain(kept);
            composite.off.retain(kept);
            Some((c, composite))
        })
        .collect()
}

/// An automatic rebuild that failed, for the command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedRebuild {
    /// The composite's name.
    pub name: String,
    pub reason: String,
}

/// What this session knows of its composites' rebuilds. Kept by what the
/// composite and its sources held at the time, so it stays right through
/// undo and redo; never written to the drawing.
#[derive(Default)]
pub struct CompositeRebuilds {
    /// The states of a composite and its sources it was made in.
    made: HashSet<(Handle, u64)>,
    /// The states of its sources a composite could not be made from, and why.
    refused: HashMap<(Handle, u64), String>,
    /// The failure last told of each composite, until a rebuild works.
    told: HashMap<Handle, String>,
    /// Failures the app has yet to show; it prints and clears them.
    pub notices: Vec<FailedRebuild>,
}

impl CompositeRebuilds {
    fn failed(&mut self, document: &Document, handle: Handle, reason: String) {
        if let Some(state) = sources_state(document, handle) {
            self.refused.insert((handle, state), reason.clone());
        }
        if self.told.get(&handle) != Some(&reason) {
            self.told.insert(handle, reason.clone());
            self.notices.push(FailedRebuild {
                name: surface_name(document, handle),
                reason,
            });
        }
    }

    /// After undo or redo a failure is told of again.
    pub(in crate::scene) fn forget_told(&mut self) {
        self.told.clear();
    }
}

/// How a composite stands to its sources.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Made from its sources as they are.
    UpToDate,
    /// It could not be made again and keeps its old shape.
    Failed(String),
    /// A source was deleted and it has not been made again since.
    SourceDeleted,
    /// The composite of this name it is made from is out of date.
    SourceOutOfDate(String),
    /// Not made in this session, so nothing is known.
    NotChecked,
}

/// The name of the surface `handle`.
pub fn surface_name(document: &Document, handle: Handle) -> String {
    document
        .get_entity(handle)
        .and_then(arch)
        .and_then(|a| a.surface_name())
        .unwrap_or_default()
}

/// A digest of the composite's method and of its sources' contents.
fn sources_state(document: &Document, handle: Handle) -> Option<u64> {
    let composite = composite_of(document, handle)?;
    let mut h = rustc_hash::FxHasher::default();
    composite.method.keyword().hash(&mut h);
    composite.off.hash(&mut h);
    for s in &composite.active() {
        s.value().hash(&mut h);
        let record = document.get_entity(*s).and_then(arch);
        record
            .map(|a| (&a.raw_dwg_data, &a.raw_dxf_codes))
            .hash(&mut h);
    }
    Some(h.finish())
}

/// [`sources_state`] with the composite's own contents.
fn whole_state(document: &Document, handle: Handle) -> Option<u64> {
    let mut h = rustc_hash::FxHasher::default();
    sources_state(document, handle)?.hash(&mut h);
    let own = tin_record(document, handle)?;
    (&own.raw_dwg_data, &own.raw_dxf_codes).hash(&mut h);
    Some(h.finish())
}

impl crate::scene::Scene {
    /// Remembers that the composite `handle` was just made from its sources
    /// as they are.
    pub fn note_composite_made(&mut self, handle: Handle) {
        self.composite_rebuilds.told.remove(&handle);
        if let Some(state) = whole_state(&self.session.document, handle) {
            self.composite_rebuilds.made.insert((handle, state));
        }
    }

    /// How the composite `handle` stands to its sources, as far as this
    /// session knows; `None` when it is no composite.
    pub fn composite_standing(&self, handle: Handle) -> Option<Standing> {
        self.standing(handle, &mut Vec::new())
    }

    fn standing(&self, handle: Handle, seen: &mut Vec<Handle>) -> Option<Standing> {
        let document = &self.session.document;
        let composite = composite_of(document, handle)?;
        if seen.contains(&handle) {
            return Some(Standing::NotChecked);
        }
        seen.push(handle);
        let known = &self.composite_rebuilds;
        if !known.refused.is_empty() {
            let reason = sources_state(document, handle)
                .and_then(|state| known.refused.get(&(handle, state)));
            if let Some(reason) = reason {
                return Some(Standing::Failed(reason.clone()));
            }
        }
        let active = composite.active();
        if active.iter().any(|s| document.get_entity(*s).is_none()) {
            return Some(Standing::SourceDeleted);
        }
        for s in &active {
            if !matches!(
                self.standing(*s, seen),
                None | Some(Standing::UpToDate | Standing::NotChecked)
            ) {
                return Some(Standing::SourceOutOfDate(surface_name(document, *s)));
            }
        }
        let made = whole_state(document, handle)
            .is_some_and(|state| known.made.contains(&(handle, state)));
        Some(if made {
            Standing::UpToDate
        } else {
            Standing::NotChecked
        })
    }

    /// Works out again every composite surface made from a surface among
    /// `changes` (a deleted source is dropped from its list), and the
    /// composites made from those. Returns the composites rebuilt.
    pub fn refresh_composite_surfaces(
        &mut self,
        changes: &[(Handle, crate::scene::ChangeKind)],
    ) -> Vec<(Handle, crate::scene::ChangeKind)> {
        if changes.is_empty() {
            return Vec::new();
        }
        let document = &self.session.document;
        let is_surface = |h: &Handle| {
            document.get_entity(*h).and_then(arch).is_some_and(|a| {
                a.dxf_name.starts_with("AECC_") && a.dxf_name.ends_with("_SURFACE")
            })
        };
        let changed: Vec<Handle> = changes
            .iter()
            .filter(|(h, k)| !matches!(k, crate::scene::ChangeKind::Removed) && is_surface(h))
            .map(|(h, _)| *h)
            .collect();
        let removed: Vec<Handle> = changes
            .iter()
            .filter(|(_, k)| matches!(k, crate::scene::ChangeKind::Removed))
            .map(|(h, _)| *h)
            .collect();
        if changed.is_empty() && removed.is_empty() {
            return Vec::new();
        }
        let order = rebuild_order(document, &changed, &removed);
        if order.is_empty() {
            return Vec::new();
        }
        let mut rebuilt = Vec::new();
        for (handle, composite) in order {
            let made = if composite.active().is_empty() {
                Err("every source surface was deleted".to_string())
            } else {
                prepare_switched(
                    &self.session.document,
                    Some(handle),
                    composite.method,
                    &composite.sources,
                    &composite.off,
                )
                .and_then(|prepared| {
                    // The rebuild changes only the composite's own record:
                    // its image before goes into the open undo step (ERASE
                    // of a source), so one UNDO brings both back.
                    let before = self.session.document.get_entity(handle).cloned().map(std::sync::Arc::new);
                    self.session.record_undo_before(handle, before);
                    apply_update(&mut self.session.document, handle, &prepared)
                })
            };
            match made {
                Ok(()) => {
                    self.note_composite_made(handle);
                    rebuilt.push((handle, crate::scene::ChangeKind::Modified));
                }
                Err(reason) => {
                    self.composite_rebuilds
                        .failed(&self.session.document, handle, reason)
                }
            }
        }
        if !rebuilt.is_empty() {
            self.bump_geometry();
        }
        rebuilt
    }
}

#[cfg(test)]
#[path = "composite_surface_tests.rs"]
mod tests;
