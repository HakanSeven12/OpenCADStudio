//! Toolset objects taken to another drawing: the styles, definitions and
//! overrides their records name, and the names of the layers, linetypes,
//! styles and blocks in them, so that a copy names what its new drawing has.

use super::edit::{each_value, transform};
use crate::entities::transform::EntityTransform;
use document::classes::aec::{set_native_records, AecRecord, AecValue};
use document::classes::DxfClass;
use document::objects::{Dictionary, ObjectType};
use document::types::Handle;
use document::{Document, EntityType};
use rustc_hash::{FxHashMap, FxHashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Table {
    Layer,
    Linetype,
    TextStyle,
    DimStyle,
    Block,
}

/// What the toolset records among copied entities name in their drawing.
#[derive(Default, Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Carried {
    /// The objects, and the dictionaries they are filed in, by handle.
    objects: Vec<(Handle, ObjectType)>,
    names: Vec<(Handle, Table, String)>,
    classes: Vec<DxfClass>,
    root: Handle,
    code_page: String,
}

/// A copied record: the record as it was, and where the copy is now.
pub enum Copy<'a> {
    Entity(&'a EntityType, Handle),
    Object(&'a ObjectType, Handle),
}

fn entity_record(entity: &EntityType, code_page: &str) -> Option<AecRecord> {
    let EntityType::Extended(x) = entity else { return None };
    x.data.toolset_record()?.1.native_record_in(code_page).ok()
}

fn named_object(object: &ObjectType) -> Option<(Handle, Handle)> {
    match object {
        ObjectType::Material(o) => Some((o.handle, o.owner)),
        ObjectType::Scale(o) => Some((o.handle, o.owner_handle)),
        ObjectType::Dictionary(o) => Some((o.handle, o.owner)),
        other => other.toolset_record().map(|(_, o)| (o.handle, o.owner)),
    }
}

impl Carried {
    /// What `entities` and `objects` name in `document`, and what that names.
    pub fn capture<'a>(
        document: &Document,
        entities: impl Iterator<Item = &'a EntityType>,
        objects: impl Iterator<Item = &'a ObjectType>,
    ) -> Self {
        let code_page = document.header.code_page.clone();
        let mut found = Self { root: document.header.named_objects_dict_handle, code_page, ..Self::default() };
        let mut pending = Vec::new();
        let mut classes: FxHashSet<(String, String)> = FxHashSet::default();
        for entity in entities {
            found.note_entity(entity, &mut pending, &mut classes);
        }
        for object in objects {
            found.note_object(object, &mut pending, &mut classes);
        }
        if classes.is_empty() {
            return Self::default();
        }
        let mut tables: FxHashMap<Handle, (Table, &str)> = FxHashMap::default();
        tables.extend(document.layers.iter().map(|r| (r.handle, (Table::Layer, r.name.as_str()))));
        tables.extend(document.line_types.iter().map(|r| (r.handle, (Table::Linetype, r.name.as_str()))));
        tables.extend(document.text_styles.iter().map(|r| (r.handle, (Table::TextStyle, r.name.as_str()))));
        tables.extend(document.dim_styles.iter().map(|r| (r.handle, (Table::DimStyle, r.name.as_str()))));
        tables.extend(document.block_records.iter().map(|r| (r.handle, (Table::Block, r.name.as_str()))));
        let mut seen = FxHashSet::default();
        while let Some(handle) = pending.pop() {
            if handle.is_null() || handle == found.root || !seen.insert(handle) {
                continue;
            }
            if let Some(&(table, name)) = tables.get(&handle) {
                found.names.push((handle, table, name.to_string()));
                // A block brings what the objects in it name.
                let record = (table == Table::Block).then(|| document.block_records.get(name)).flatten();
                for member in record.into_iter().flat_map(|r| &r.entity_handles).filter_map(|h| document.get_entity(*h)) {
                    if let EntityType::Insert(insert) = member {
                        pending.extend(document.block_records.get(&insert.block_name).map(|r| r.handle));
                    }
                    found.note_entity(member, &mut pending, &mut classes);
                }
                continue;
            }
            let Some(object) = document.objects.get(&handle) else { continue };
            let Some((_, owner)) = named_object(object) else { continue };
            pending.push(owner);
            found.note_object(object, &mut pending, &mut classes);
            let mut object = object.clone();
            if let ObjectType::Dictionary(dictionary) = &mut object {
                // Only the names of what comes along are asked for.
                dictionary.reactors.clear();
            }
            found.objects.push((handle, object));
        }
        let held: FxHashSet<Handle> = found.objects.iter().map(|(handle, _)| *handle).collect();
        for (_, object) in &mut found.objects {
            if let ObjectType::Dictionary(dictionary) = object {
                dictionary.entries.retain(|(_, entry)| held.contains(entry));
            }
        }
        if let Some(ObjectType::Dictionary(root)) = document.objects.get(&found.root) {
            let mut root = root.clone();
            root.entries.retain(|(_, entry)| held.contains(entry));
            found.objects.push((found.root, ObjectType::Dictionary(root)));
        }
        found.classes = classes.iter().filter_map(|(dxf, cpp)| document.classes.get_exact(dxf, cpp).cloned()).collect();
        found
    }

    fn note(&self, record: Option<AecRecord>, pending: &mut Vec<Handle>) {
        let Some(mut record) = record else { return };
        each_value(&mut record, &mut |_, value| {
            if let AecValue::Reference(handle, _) = value {
                pending.push(*handle);
            }
        });
    }

    fn note_entity(&self, entity: &EntityType, pending: &mut Vec<Handle>, classes: &mut FxHashSet<(String, String)>) {
        let EntityType::Extended(x) = entity else { return };
        if let Some((_, data)) = x.data.toolset_record() {
            classes.insert((data.dxf_name.clone(), data.cpp_class_name.clone()));
            self.note(data.native_record_in(&self.code_page).ok(), pending);
        }
    }

    fn note_object(&self, object: &ObjectType, pending: &mut Vec<Handle>, classes: &mut FxHashSet<(String, String)>) {
        if let Some((_, data)) = object.toolset_record() {
            classes.insert((data.dxf_name.clone(), data.cpp_class_name.clone()));
            self.note(data.native_record_in(&self.code_page).ok(), pending);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.classes.is_empty()
    }

    pub fn names(&self, table: Table) -> impl Iterator<Item = &str> {
        self.names.iter().filter(move |(_, t, _)| *t == table).map(|(_, _, name)| name.as_str())
    }

    /// Follows blocks that take other names where they are pasted.
    pub fn rename_blocks(&mut self, to: impl Fn(&str) -> Option<String>) {
        for (_, table, name) in &mut self.names {
            if let Some(new) = (*table == Table::Block).then(|| to(name)).flatten() {
                *name = new;
            }
        }
    }
}

/// Makes the copies name what `document` has: a style, definition or table
/// record of the same name where there is one, else a copy of the source's.
/// Every opening gets an anchor of its own, and stands free when its wall was
/// not copied with it. `map` then moves the entities. Returns the source
/// objects and entities with what stands for them now.
pub fn settle_copies(
    document: &mut Document,
    carried: &Carried,
    copies: &[Copy],
    map: Option<&EntityTransform>,
    new_id: impl Fn() -> String,
) -> FxHashMap<Handle, Handle> {
    let mut made: FxHashMap<Handle, Handle> = FxHashMap::default();
    if carried.is_empty() {
        return made;
    }
    for copy in copies {
        match copy {
            Copy::Entity(entity, new) => made.insert(entity.common().handle, *new),
            Copy::Object(object, new) => named_object(object).and_then(|(old, _)| made.insert(old, *new)),
        };
    }
    for class in &carried.classes {
        if document.classes.get_exact(&class.dxf_name, &class.cpp_class_name).is_none() {
            document.classes.add_exact(class.clone());
        }
    }
    let objects = carried.objects.iter().map(|(handle, object)| (*handle, object)).collect();
    let names = carried.names.iter().map(|(handle, table, name)| (*handle, (*table, name.as_str()))).collect();
    let mut settle = Settle { document, carried, objects, names, made, records: Vec::new(), added: Vec::new() };
    let mut moved = Vec::new();
    for copy in copies {
        let (record, new) = match copy {
            Copy::Entity(entity, new) => (entity_record(entity, &carried.code_page), *new),
            Copy::Object(object, new) => {
                (object.toolset_record().and_then(|(_, data)| data.native_record_in(&carried.code_page).ok()), *new)
            }
        };
        let Some(mut record) = record else { continue };
        if let Copy::Entity(..) = copy {
            moved.push(new);
            settle.free_opening(&mut record);
            if let Some(body) = record.body_mut().filter(|b| b.text("identifier").is_some_and(|id| !id.is_empty())) {
                body.set("identifier", AecValue::Text(new_id()));
            }
        }
        settle.point_at(&mut record);
        settle.records.push((new, record));
    }
    let Settle { made, records, added, .. } = settle;
    // One by one: a record that cannot be stored leaves the others alone.
    for record in records {
        let _ = set_native_records(document, &[record]);
    }
    for (source, new) in added {
        let reactors = carried.objects.iter().find(|(handle, _)| *handle == source).and_then(|(_, object)| {
            Some(object.toolset_record()?.1.reactors.iter().filter_map(|h| made.get(h).copied()).collect::<Vec<_>>())
        });
        if let (Some(reactors), Some((_, object))) = (reactors, document.objects.get_mut(&new).and_then(ObjectType::toolset_record_mut)) {
            object.reactors = reactors.into_iter().filter(|h| !h.is_null()).collect();
        }
    }
    if let Some(map) = map {
        transform(document, &moved, map);
    }
    made
}

struct Settle<'a> {
    document: &'a mut Document,
    carried: &'a Carried,
    objects: FxHashMap<Handle, &'a ObjectType>,
    names: FxHashMap<Handle, (Table, &'a str)>,
    made: FxHashMap<Handle, Handle>,
    records: Vec<(Handle, AecRecord)>,
    added: Vec<(Handle, Handle)>,
}

impl Settle<'_> {
    /// Takes the anchor off an opening whose wall stayed behind.
    fn free_opening(&self, record: &mut AecRecord) {
        let Some(body) = record.body_mut() else { return };
        let target = body
            .reference("anchor")
            .and_then(|anchor| self.objects.get(&anchor)?.toolset_record()?.1.native_record_in(&self.carried.code_page).ok())
            .and_then(|anchor| anchor.body()?.reference("target"));
        if body.reference("anchor").is_some() && !target.is_some_and(|wall| self.made.contains_key(&wall)) {
            body.set("anchor", AecValue::Reference(Handle::NULL, 3));
        }
    }

    fn point_at(&mut self, record: &mut AecRecord) {
        each_value(record, &mut |_, value| {
            if let AecValue::Reference(handle, _) = value {
                *handle = self.target(*handle);
            }
        });
    }

    /// What stands for `source` in the drawing pasted into.
    fn target(&mut self, source: Handle) -> Handle {
        if source.is_null() {
            return source;
        }
        if source == self.carried.root {
            return self.document.header.named_objects_dict_handle;
        }
        if let Some(&made) = self.made.get(&source) {
            return made;
        }
        let found = match (self.names.get(&source).copied(), self.objects.get(&source).copied()) {
            (Some((table, name)), _) => self.table_record(table, name),
            (None, Some(object)) => return self.object(source, object),
            (None, None) => Handle::NULL,
        };
        self.made.insert(source, found);
        found
    }

    fn table_record(&self, table: Table, name: &str) -> Handle {
        let document = &*self.document;
        match table {
            Table::Layer => document.layers.get(name).map(|r| r.handle),
            Table::Linetype => document.line_types.get(name).map(|r| r.handle),
            Table::TextStyle => document.text_styles.get(name).map(|r| r.handle),
            Table::DimStyle => document.dim_styles.get(name).map(|r| r.handle),
            Table::Block => document.block_records.get(name).map(|r| r.handle),
        }
        .unwrap_or(Handle::NULL)
    }

    fn object(&mut self, source: Handle, object: &ObjectType) -> Handle {
        let owner = named_object(object).map_or(Handle::NULL, |(_, owner)| owner);
        let key = match self.objects.get(&owner) {
            Some(ObjectType::Dictionary(dictionary)) => {
                dictionary.entries.iter().find(|(_, entry)| *entry == source).map(|(key, _)| key.clone())
            }
            _ => None,
        };
        let home = self.target(owner);
        // Making the owner may have made this one too.
        if let Some(&made) = self.made.get(&source) {
            return made;
        }
        let held = match (self.document.objects.get(&home), &key) {
            (Some(ObjectType::Dictionary(dictionary)), Some(key)) => {
                dictionary.entries.iter().find(|(name, _)| name.eq_ignore_ascii_case(key)).map(|(_, entry)| *entry)
            }
            // The extension dictionary of an object that is there already.
            (Some(holder), None) if matches!(object, ObjectType::Dictionary(_)) => {
                holder.toolset_record().and_then(|(_, holder)| holder.xdictionary_handle)
            }
            _ => None,
        };
        if let Some(held) = held.filter(|h| self.document.objects.contains_key(h)) {
            self.made.insert(source, held);
            return held;
        }
        let record = object.toolset_record().map(|(_, data)| data.native_record_in(&self.carried.code_page));
        // What does not read cannot be told what to name here.
        if home.is_null() || matches!(record, Some(Err(_))) {
            self.made.insert(source, Handle::NULL);
            return Handle::NULL;
        }
        let handle = self.document.allocate_handle();
        self.made.insert(source, handle);
        let mut copy = object.clone();
        match &mut copy {
            ObjectType::Material(o) => {
                (o.handle, o.owner, o.xdictionary_handle, o.reactors) = (handle, home, None, vec![home]);
            }
            ObjectType::Scale(o) => (o.handle, o.owner_handle) = (handle, home),
            ObjectType::Dictionary(o) => {
                let flags = (o.hard_owner, o.duplicate_cloning);
                *o = Dictionary::new();
                (o.handle, o.owner, o.hard_owner, o.duplicate_cloning) = (handle, home, flags.0, flags.1);
            }
            other => {
                if let Some((_, o)) = other.toolset_record_mut() {
                    (o.handle, o.owner, o.xdictionary_handle) = (handle, home, None);
                }
            }
        }
        self.document.objects.insert(handle, copy);
        match (self.document.objects.get_mut(&home), key) {
            (Some(ObjectType::Dictionary(dictionary)), Some(key)) => dictionary.add_entry(key, handle),
            (Some(holder), None) if matches!(object, ObjectType::Dictionary(_)) => {
                if let Some((_, holder)) = holder.toolset_record_mut() {
                    holder.xdictionary_handle = Some(handle);
                }
            }
            _ => {}
        }
        self.added.push((source, handle));
        if let Some(Ok(mut record)) = record {
            self.point_at(&mut record);
            self.records.push((handle, record));
        }
        handle
    }
}
