//! The styles of architectural objects: what the Style Manager lists, copies,
//! renames, removes and edits, and the style an object has.

use super::edit::{each_value, edit_style, own_reference, restyle};
use super::{arch_entity, arch_object, entity_record, object_record, Written};
use crate::entities::common::{format_length, parse_prop, PropKind};
use document::classes::aec::arch::{standard_style, ArchObject, MassForm, MemberUse, OpeningFill};
use document::classes::aec::{set_native_records, AecRecord, AecValue};
use document::classes::record::{AecField, SchemaNumbers};
use document::objects::{Dictionary, ObjectType};
use document::types::{Handle, Vector2};
use document::Document;
use rustc_hash::FxHashMap;

/// A kind of style: the dictionary that lists its styles, its title, and the
/// command that opens the manager at it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kind {
    pub list: &'static str,
    pub title: &'static str,
    pub command: &'static str,
}

const fn kind(list: &'static str, title: &'static str, command: &'static str) -> Kind {
    Kind { list, title, command }
}

pub const KINDS: [Kind; 16] = [
    kind("AEC_WALL_STYLES", "Wall", "WALLSTYLE"),
    kind("AEC_DOOR_STYLES", "Door", "DOORSTYLE"),
    kind("AEC_WINDOW_STYLES", "Window", "WINDOWSTYLE"),
    kind("AEC_WINDOW_ASSEMBLY_STYLES", "Door/Window Assembly", "DOORWINASSEMBLYSTYLE"),
    kind("AEC_CURTAIN_WALL_LAYOUT_STYLES", "Curtain Wall", "CURTAINWALLSTYLE"),
    kind("AEC_CURTAIN_WALL_UNIT_STYLES", "Curtain Wall Unit", "CURTAINWALLUNITSTYLE"),
    kind("AEC_SLAB_STYLES", "Slab", "SLABSTYLE"),
    kind("AEC_ROOFSLAB_STYLES", "Roof Slab", "ROOFSLABSTYLE"),
    kind("AEC_STAIR_STYLES", "Stair", "STAIRSTYLE"),
    kind("AEC_RAILING_STYLES", "Railing", "RAILINGSTYLE"),
    kind("AEC_SPACE_STYLES", "Room", "SPACESTYLE"),
    kind("AEC_ZONE_STYLES", "Space Zone", "ZONESTYLE"),
    kind("AEC_STRUCTURALMEMBER_STYLES", "Structural Member", "MEMBERSTYLE"),
    kind("AEC_MASS_ELEM_STYLES", "Mass Element", "MASSELEMENTSTYLE"),
    kind("AEC_2D_SECTION_STYLES", "Section & Elevation", "2DSECTIONSTYLE"),
    kind(MATERIALS, "Material", "MATERIALDEFINE"),
];

const MATERIALS: &str = "AEC_MATERIAL_DEFS";
/// The name of the style new objects take.
const STANDARD: &str = "Standard";

fn dictionary(document: &Document, handle: Handle) -> Option<&Dictionary> {
    match document.objects.get(&handle)? {
        ObjectType::Dictionary(dictionary) => Some(dictionary),
        _ => None,
    }
}

/// The dictionary `list` of the drawing.
fn list_of(document: &Document, list: &str) -> Option<Handle> {
    let root = dictionary(document, document.header.named_objects_dict_handle)?;
    let (_, handle) = root.entries.iter().find(|(name, _)| name.eq_ignore_ascii_case(list))?;
    dictionary(document, *handle).map(|_| *handle)
}

fn entries(document: &Document, list: Handle) -> Vec<(Handle, String)> {
    let listed = dictionary(document, list).into_iter().flat_map(|list| &list.entries);
    let mut styles: Vec<_> = listed
        .filter(|(_, style)| arch_object(document, *style).is_some())
        .map(|(name, style)| (*style, name.clone()))
        .collect();
    styles.sort_by_cached_key(|(_, name)| name.to_lowercase());
    styles
}

/// The styles that `list` names, by name.
pub fn styles(document: &Document, list: &str) -> Vec<(Handle, String)> {
    list_of(document, list).map(|list| entries(document, list)).unwrap_or_default()
}

/// What a record names. A body without a known layout still has its references
/// in a part of their own; `None` for a record without a stored body.
fn named_by(record: Option<AecRecord>, has_body: bool, stored: impl FnOnce() -> Vec<(u64, u8)>) -> Option<Vec<Handle>> {
    let Some(mut record) = record else {
        return has_body.then(|| stored().into_iter().map(|(handle, _)| Handle::new(handle)).collect());
    };
    let mut named = Vec::new();
    each_value(&mut record, &mut |_, value| {
        if let AecValue::Reference(handle, _) = value {
            named.push(*handle);
        }
    });
    Some(named)
}

/// How many records name each object.
#[derive(Debug, Clone, Default)]
pub struct Uses {
    counts: FxHashMap<Handle, usize>,
    /// A record that could not be read may name any of them.
    unread: bool,
}

impl Uses {
    pub fn of(document: &Document) -> Self {
        let mut uses = Self::default();
        let numbers = SchemaNumbers::of(document);
        let mut note = |handle: Handle, named: Option<Vec<Handle>>| match named {
            None => uses.unread = true,
            Some(named) => named.into_iter().filter(|named| !named.is_null() && *named != handle).for_each(|named| {
                *uses.counts.entry(named).or_default() += 1;
            }),
        };
        for handle in document.entities().map(|entity| entity.common().handle) {
            if let Some(data) = arch_entity(document, handle) {
                let record = data.native_record_with(&numbers).ok();
                note(handle, named_by(record, data.raw_dwg_data.is_some(), || data.typed_handles()));
            }
        }
        for (handle, object) in &document.objects {
            if let Some((_, data)) = object.toolset_record() {
                let record = data.native_record_with(&numbers).ok();
                note(*handle, named_by(record, data.raw_dwg_data.is_some(), || data.typed_handles()));
            }
        }
        uses
    }

    pub fn count(&self, style: Handle) -> usize {
        self.counts.get(&style).copied().unwrap_or(0)
    }

    /// Whether nothing in the drawing can name `style`.
    pub fn is_free(&self, style: Handle) -> bool {
        !self.unread && self.count(style) == 0
    }
}

// ── What a style holds ──────────────────────────────────────────────────────

/// The lengths of a style the manager edits: the field and its label.
const LENGTHS: [(&str, &str); 11] = [
    ("frame_width", "Frame width"),
    ("frame_depth", "Frame depth"),
    ("stop_width", "Stop width"),
    ("stop_depth", "Stop depth"),
    ("leaf_thickness", "Leaf thickness"),
    ("sash_width", "Sash width"),
    ("sash_depth", "Sash depth"),
    ("glass_thickness", "Glass thickness"),
    ("tread_thickness", "Tread thickness"),
    ("riser_thickness", "Riser thickness"),
    ("landing_thickness", "Landing thickness"),
];

/// Stands for the wall's own width in the size of a layer.
const WALL_WIDTH: &str = "BW";

/// What the fields of the manager show of a style, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Form {
    pub description: String,
    /// The field, its label and its text.
    pub lengths: Vec<(&'static str, &'static str, String)>,
    /// Doors and windows: the frame is as deep as the wall.
    pub follows_wall: Option<bool>,
    /// The layers of a wall; `None` for the other kinds.
    pub parts: Option<Vec<Part>>,
}

/// A layer of a wall style.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Part {
    /// Its place in the stored style; `None` for a new one.
    pub stored: Option<usize>,
    pub name: String,
    pub priority: String,
    /// A length, or one worked out from the wall's width: `BW`, `BW*0.5`,
    /// `BW-0.1`, `0.05+BW*0.5`.
    pub width: String,
    pub offset: String,
    pub material: Option<Handle>,
}

/// A width or offset as the manager shows it; `None` for a kind of sum no
/// drawing with one could be checked for.
fn size_text(value: &AecRecord) -> Option<String> {
    let (base, operand) = (value.real("base")?, value.real("operand")?);
    if value.integer("of_wall_width")? == 0 {
        return Some(format_length(base));
    }
    let share = match value.integer("operator")? {
        0 if operand == 0.0 => WALL_WIDTH.to_string(),
        0 if operand < 0.0 => format!("{WALL_WIDTH}-{}", format_length(-operand)),
        0 => format!("{WALL_WIDTH}+{}", format_length(operand)),
        3 => format!("{WALL_WIDTH}*{operand}"),
        _ => return None,
    };
    Some(if base == 0.0 { share } else { format!("{}+{share}", format_length(base)) })
}

/// The base, operand, operator and use of the wall's width that `text` gives.
fn read_size(text: &str) -> Option<(f64, f64, i16, bool)> {
    let length = |text: &str| parse_prop(text.trim(), PropKind::Length).filter(|value| value.is_finite());
    let upper = text.trim().to_ascii_uppercase();
    let Some(at) = upper.find(WALL_WIDTH) else {
        return Some((length(text)?, 0.0, 0, false));
    };
    let base = match upper[..at].trim() {
        "" => 0.0,
        before => length(before.strip_suffix('+')?)?,
    };
    let after = upper[at + WALL_WIDTH.len()..].trim();
    let number = |text: &str| text.trim().parse::<f64>().ok().filter(|value| value.is_finite());
    let (operand, operator) = match after.chars().next() {
        None => (0.0, 0),
        Some('*') => (number(&after[1..])?, 3),
        Some('/') => (1.0 / number(&after[1..]).filter(|by| *by != 0.0)?, 3),
        Some('+') => (length(&after[1..])?, 0),
        Some('-') => (-length(&after[1..])?, 0),
        Some(_) => return None,
    };
    Some((base, operand, operator, true))
}

fn parts(body: &AecRecord) -> Option<Vec<Part>> {
    let read = |(index, item): (usize, &AecRecord)| {
        let position = item.object("position")?;
        let size = |name: &str| position.object(name).and_then(size_text).unwrap_or_else(|| "?".to_string());
        Some(Part {
            stored: Some(index),
            name: item.text("component")?.to_string(),
            priority: item.integer("priority")?.to_string(),
            width: size("width"),
            offset: size("offset"),
            material: item.reference("material"),
        })
    };
    body.items("components").enumerate().map(read).collect()
}

/// What the manager shows of `style`, `None` for a record that does not read.
pub fn form(document: &Document, style: Handle) -> Option<Form> {
    let class = arch_object(document, style)?.dxf_name.clone();
    let record = object_record(document, style)?;
    let body = record.body()?;
    let lengths = LENGTHS.iter().filter_map(|(field, label)| Some((*field, *label, format_length(body.real(field)?))));
    Some(Form {
        description: body.text("description").unwrap_or_default().to_string(),
        lengths: lengths.collect(),
        follows_wall: body.integer("follows_wall").map(|on| on != 0),
        parts: if class == "AEC_WALL_STYLE" { Some(parts(body)?) } else { None },
    })
}

/// Why a form is refused: the label of the field and what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    Value { label: &'static str, text: String },
    /// A wall keeps at least one layer.
    NoParts,
    /// The drawing did not take the style.
    Write,
}

fn bad(label: &'static str, text: &str) -> Refused {
    Refused::Value { label, text: text.to_string() }
}

/// Gives the width or offset `name` of a layer what is typed.
fn set_size(part: &mut AecRecord, name: &str, typed: &str, allowed: fn(f64) -> bool) -> Option<()> {
    let value = owned_mut(owned_mut(part, "position")?, name)?;
    let (base, operand, operator, of_wall) = read_size(typed)?;
    if !of_wall && !allowed(base) {
        return None;
    }
    value.set("base", AecValue::Real(base));
    value.set("operand", AecValue::Real(operand));
    value.set("operator", AecValue::Short(operator));
    value.set("of_wall_width", AecValue::Bit(of_wall)).then_some(())
}

fn owned_mut<'a>(record: &'a mut AecRecord, name: &str) -> Option<&'a mut AecRecord> {
    match &mut record.fields.iter_mut().find(|field| field.name == name)?.value {
        AecValue::Object(owned) | AecValue::Optional(Some(owned)) => Some(owned),
        _ => None,
    }
}

/// The array of layers `body` has, as `parts` says.
fn set_parts(body: &mut AecRecord, parts: &[Part]) -> Result<(), Refused> {
    let stored: Vec<AecRecord> = body.items("components").cloned().collect();
    let was = self::parts(body).ok_or(Refused::Write)?;
    let model = stored.last().ok_or(Refused::Write)?;
    if parts.is_empty() {
        return Err(Refused::NoParts);
    }
    let mut next = stored.iter().filter_map(|part| part.integer("component_id")).max().unwrap_or(99);
    let mut made = Vec::with_capacity(parts.len());
    for part in parts {
        let old = part.stored.and_then(|index| Some((stored.get(index)?, was.get(index)?)));
        let mut item = old.map_or(model, |(item, _)| item).clone();
        if old.is_none() {
            next += 1;
            let id = i16::try_from(next).map_err(|_| Refused::Write)?;
            item.set("component_id", AecValue::Short(id));
        }
        item.set("component", AecValue::Text(part.name.trim().to_string()));
        let priority = part.priority.trim().parse::<i16>().map_err(|_| bad("Priority", &part.priority))?;
        item.set("priority", AecValue::Short(priority));
        // What was not typed keeps every digit it has.
        if old.is_none_or(|(_, old)| old.width != part.width) {
            set_size(&mut item, "width", &part.width, |width| width != 0.0).ok_or_else(|| bad("Width", &part.width))?;
        }
        if old.is_none_or(|(_, old)| old.offset != part.offset) {
            set_size(&mut item, "offset", &part.offset, |_| true).ok_or_else(|| bad("Offset", &part.offset))?;
        }
        if old.is_none_or(|(_, old)| old.material != part.material) {
            own_reference(&mut item, "material", part.material.unwrap_or(Handle::NULL));
        }
        made.push(AecField { name: "item".into(), value: AecValue::Object(Box::new(item)) });
    }
    let array = owned_mut(body, "components").ok_or(Refused::Write)?;
    // The members stay owned the way they were.
    if matches!(array.get("item"), Some(AecValue::Optional(_))) {
        for field in &mut made {
            if let AecValue::Object(item) = std::mem::replace(&mut field.value, AecValue::Optional(None)) {
                field.value = AecValue::Optional(Some(item));
            }
        }
    }
    let count = i32::try_from(made.len()).map_err(|_| Refused::Write)?;
    let at = array.fields.iter().position(|field| field.name == "item").unwrap_or(array.fields.len());
    array.fields.retain(|field| field.name != "item");
    array.fields.splice(at..at, made);
    // The number of members stands right before them.
    match at.checked_sub(1).map(|before| &mut array.fields[before].value) {
        Some(AecValue::Long(members)) => *members = count,
        _ => return Err(Refused::Write),
    }
    Ok(())
}

/// Writes `form` into `style` and draws the objects that have it again.
pub fn set_form(document: &mut Document, style: Handle, form: &Form) -> Result<Written, Refused> {
    let old = self::form(document, style).ok_or(Refused::Write)?;
    let mut record = object_record(document, style).ok_or(Refused::Write)?;
    let body = record.body_mut().ok_or(Refused::Write)?;
    body.set("description", AecValue::Text(form.description.clone()));
    for ((field, label, text), (.., was)) in form.lengths.iter().zip(&old.lengths) {
        if text != was {
            let value = parse_prop(text, PropKind::Length).filter(|value| value.is_finite() && *value >= 0.0);
            body.set(field, AecValue::Real(value.ok_or_else(|| bad(*label, text))?));
        }
    }
    if let Some(on) = form.follows_wall {
        body.set("follows_wall", AecValue::Bit(on));
    }
    if let Some(parts) = form.parts.as_ref().filter(|parts| Some(*parts) != old.parts.as_ref()) {
        set_parts(body, parts)?;
    }
    edit_style(document, style, record).ok_or(Refused::Write)
}

// ── The list ────────────────────────────────────────────────────────────────

/// The dictionary that lists `style`.
fn home(document: &Document, style: Handle) -> Option<Handle> {
    let owner = arch_object(document, style)?.owner;
    dictionary(document, owner)?.entries.iter().any(|(_, entry)| *entry == style).then_some(owner)
}

/// The place of the kind of `style` among [`KINDS`].
pub fn kind_of(document: &Document, style: Handle) -> Option<usize> {
    let list = home(document, style)?;
    KINDS.iter().position(|kind| list_of(document, kind.list) == Some(list))
}

/// The style of the object `handle`.
pub fn style_of(document: &Document, handle: Handle) -> Option<Handle> {
    super::own(&entity_record(document, handle)?)?.reference("style")
}

/// Whether the list of `style` can name something `name`: `style` itself may
/// have the name already.
fn is_open(document: &Document, list: Handle, style: Option<Handle>, name: &str) -> bool {
    let taken = |(known, entry): &(String, Handle)| known.eq_ignore_ascii_case(name) && Some(*entry) != style;
    !name.is_empty() && dictionary(document, list).is_some_and(|list| !list.entries.iter().any(taken))
}

/// `base (2)`, or the first number after it that the list of `style` has free.
pub fn free_name(document: &Document, style: Handle, base: &str) -> String {
    let Some(list) = home(document, style) else { return base.to_string() };
    (2..).map(|n| format!("{base} ({n})")).find(|name| is_open(document, list, None, name)).unwrap_or_default()
}

/// Calls `style` `name`. False when another style of its kind has that name.
pub fn rename(document: &mut Document, style: Handle, name: &str) -> bool {
    let Some(list) = home(document, style).filter(|list| is_open(document, *list, Some(style), name)) else {
        return false;
    };
    let Some(ObjectType::Dictionary(list)) = document.objects.get_mut(&list) else { return false };
    let Some(entry) = list.entries.iter_mut().find(|(_, entry)| *entry == style) else { return false };
    if let Some(hard) = list.hard_owner_entries.iter_mut().find(|hard| **hard == entry.0) {
        *hard = name.to_string();
    }
    entry.0 = name.to_string();
    true
}

/// A copy of `style` named `name`, with the display overrides it owns.
pub fn duplicate(document: &mut Document, style: Handle, name: &str) -> Option<Handle> {
    let list = home(document, style).filter(|list| is_open(document, *list, None, name))?;
    let mut made = FxHashMap::default();
    let copy = copy_object(document, style, list, &mut made)?;
    let mut records = Vec::new();
    for (source, new) in &made {
        if arch_object(document, *source).is_none() {
            continue;
        }
        let mut record = object_record(document, *source)?;
        each_value(&mut record, &mut |_, value| {
            if let AecValue::Reference(handle, _) = value {
                *handle = made.get(handle).copied().unwrap_or(*handle);
            }
        });
        records.push((*new, record));
    }
    if set_native_records(document, &records).is_err() {
        made.values().for_each(|new| {
            document.objects.remove(new);
        });
        return None;
    }
    if let Some(ObjectType::Dictionary(list)) = document.objects.get_mut(&list) {
        list.add_entry(name.to_string(), copy);
    }
    Some(copy)
}

/// Copies the object `source` and what its extension dictionary owns, for
/// `owner`, and notes each copy in `made`.
fn copy_object(document: &mut Document, source: Handle, owner: Handle, made: &mut FxHashMap<Handle, Handle>) -> Option<Handle> {
    if let Some(known) = made.get(&source) {
        return Some(*known);
    }
    let mut copy = document.objects.get(&source)?.clone();
    if !matches!(copy, ObjectType::Dictionary(_)) && copy.toolset_record().is_none() {
        return None;
    }
    let handle = document.allocate_handle();
    made.insert(source, handle);
    if let ObjectType::Dictionary(dictionary) = &mut copy {
        (dictionary.handle, dictionary.owner, dictionary.xdictionary_handle) = (handle, owner, None);
        let listed = std::mem::take(&mut dictionary.entries);
        dictionary.reactors.clear();
        for (name, entry) in listed {
            if let Some(entry) = copy_object(document, entry, handle, made) {
                dictionary.entries.push((name, entry));
            }
        }
    } else if let Some((_, object)) = copy.toolset_record_mut() {
        let old = std::mem::replace(&mut object.owner, owner);
        object.handle = handle;
        object.reactors.retain(|reactor| *reactor == old);
        object.reactors.iter_mut().for_each(|reactor| *reactor = owner);
        object.xdictionary_handle =
            object.xdictionary_handle.and_then(|extension| copy_object(document, extension, handle, made));
    }
    document.objects.insert(handle, copy);
    Some(handle)
}

/// Takes `style` and what it owns out of the drawing. Only for one that
/// nothing names ([`Uses::is_free`]).
pub fn remove(document: &mut Document, style: Handle) -> bool {
    let Some(list) = home(document, style) else { return false };
    if let Some(ObjectType::Dictionary(list)) = document.objects.get_mut(&list) {
        list.entries.retain(|(_, entry)| *entry != style);
    }
    let mut owned = vec![style];
    while let Some(handle) = owned.pop() {
        match document.objects.remove(&handle) {
            Some(ObjectType::Dictionary(dictionary)) => owned.extend(dictionary.entries.iter().map(|(_, entry)| *entry)),
            Some(object) => owned.extend(object.toolset_record().and_then(|(_, object)| object.xdictionary_handle)),
            None => {}
        }
    }
    true
}

/// Removes the styles `list` names that nothing in the drawing uses, but for
/// Standard, which new objects take. Returns how many.
pub fn purge(document: &mut Document, list: &str) -> usize {
    let uses = Uses::of(document);
    let spare: Vec<Handle> = styles(document, list)
        .into_iter()
        .filter(|(style, name)| uses.is_free(*style) && !name.eq_ignore_ascii_case(STANDARD))
        .map(|(style, _)| style)
        .collect();
    spare.into_iter().filter(|style| remove(document, *style)).count()
}

/// The first style of `list`, made as the commands that build such objects
/// make it. `metre` is the number of drawing units to the metre.
pub fn first(document: &mut Document, list: &str, metre: f64) -> Option<Handle> {
    let outline = || vec![Vector2::new(0.0, 0.0), Vector2::new(1.0, 0.0), Vector2::new(1.0, 1.0)];
    let (width, height, thickness) = (1.0, 1.0, 1.0);
    let opening = |fill| ArchObject::Opening { fill, width, height, seat: None };
    let object = match list {
        "AEC_WALL_STYLES" | MATERIALS => ArchObject::Wall { length: 1.0, width, height },
        "AEC_DOOR_STYLES" => opening(OpeningFill::Door),
        "AEC_WINDOW_STYLES" => opening(OpeningFill::Window),
        "AEC_WINDOW_ASSEMBLY_STYLES" => opening(OpeningFill::Assembly),
        "AEC_CURTAIN_WALL_LAYOUT_STYLES" => ArchObject::CurtainWall { length: 1.0, height },
        "AEC_CURTAIN_WALL_UNIT_STYLES" => ArchObject::CurtainWallUnit { width, height },
        "AEC_SLAB_STYLES" => ArchObject::Slab { outline: outline(), thickness },
        "AEC_ROOFSLAB_STYLES" => ArchObject::RoofSlab { outline: outline(), thickness },
        "AEC_STAIR_STYLES" => ArchObject::Stair { width, height, tread: 1.0, risers: 2 },
        "AEC_RAILING_STYLES" => ArchObject::Railing { path: outline() },
        "AEC_SPACE_STYLES" => ArchObject::Space { outline: outline(), height, name: String::new() },
        "AEC_ZONE_STYLES" => ArchObject::Zone { name: String::new(), spaces: Vec::new() },
        "AEC_STRUCTURALMEMBER_STYLES" => ArchObject::Member { length: 1.0, role: MemberUse::Beam },
        "AEC_MASS_ELEM_STYLES" => ArchObject::Mass(MassForm::Sphere { radius: 1.0 }),
        "AEC_2D_SECTION_STYLES" => ArchObject::Section { line: Handle::NULL, elevation: false, segments: Vec::new() },
        _ => return None,
    };
    standard_style(document, metre, &object).ok()?;
    styles(document, list).first().map(|(style, _)| *style)
}

// ── The style of an object ──────────────────────────────────────────────────

/// The name of `style` and those it can be changed for, which are those of its
/// list; `None` for a style of a kind the manager does not have.
pub(super) fn choice(document: &Document, style: Handle) -> Option<(String, Vec<String>)> {
    kind_of(document, style)?;
    let list = entries(document, home(document, style)?);
    let name = list.iter().find(|(known, _)| *known == style)?.1.clone();
    Some((name, list.into_iter().map(|(_, name)| name).collect()))
}

/// Gives each of `handles` the style `name` of its kind, and returns those
/// that took it and what changed with them.
pub fn set_style(document: &mut Document, handles: &[Handle], name: &str) -> (Vec<Handle>, Written) {
    let named = |handle: Handle| {
        let style = style_of(document, handle)?;
        let list = entries(document, home(document, style)?);
        let (to, _) = list.into_iter().find(|(_, known)| known == name)?;
        (to != style).then_some((handle, to))
    };
    let styled: Vec<(Handle, Handle)> = handles.iter().filter_map(|handle| named(*handle)).collect();
    restyle(document, &styled).unwrap_or_default()
}
