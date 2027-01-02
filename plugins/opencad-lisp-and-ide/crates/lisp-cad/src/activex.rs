use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

use lisp_core::{Env, LispError, Symbol, Value};

use crate::activex_block;
use crate::activex_color;
use crate::activex_http;
use crate::activex_dim;
use crate::activex_dynamic;
use crate::activex_geom;
use crate::activex_surface;
use crate::activex_utility;
use crate::activex_layouts;
use crate::activex_groups::{self, VLA_GROUPS};
use crate::activex_prefs;
use crate::activex_mtext;
use crate::activex_hatch;
use crate::activex_polyline;
use crate::activex_mleader;
use crate::activex_table;
use crate::bridge::{CadBridge, DxfValue};
use crate::curve;
use crate::handle_space;
use crate::activex_items::{self, vlax_bool, VLA_LINETYPES};

// Handle ranges live in one table: `crate::handle_space`.
pub const VLA_SYNTHETIC_PREFIX: u64 = handle_space::SINGLETON;
pub const VLA_TABLE_ITEM_PREFIX: u64 = handle_space::TABLE_ITEM;
pub const DICT_ROOT_HANDLE: u64 = handle_space::DICT_ROOT | 1;
pub const TABLE_OBJ_PREFIX: u64 = handle_space::TABLE_OBJ;
pub const DICT_OBJ_PREFIX: u64 = handle_space::DICT_OBJ;

thread_local! {
    static ACTIVEX_SCOPE: Cell<u64> = const { Cell::new(0) };
}

pub(crate) fn current_scope() -> u64 {
    ACTIVEX_SCOPE.with(|s| s.get())
}

/// Set the ActiveX scope identifier (e.g. tab ID) for the current thread.
pub fn set_scope(scope: u64) {
    ACTIVEX_SCOPE.with(|s| s.set(scope));
}

pub(crate) struct ScopeGuard(u64);

impl ScopeGuard {
    pub(crate) fn for_bridge(bridge: &Arc<Mutex<dyn CadBridge>>) -> Self {
        let scope = Arc::as_ptr(bridge) as *const () as usize as u64;
        let prev = ACTIVEX_SCOPE.with(|s| s.replace(scope));
        Self(prev)
    }
}

impl Drop for ScopeGuard {
    fn drop(&mut self) {
        ACTIVEX_SCOPE.with(|s| s.set(self.0));
    }
}

static RELEASED_VLA_HANDLES: OnceLock<Mutex<HashMap<u64, HashSet<u64>>>> = OnceLock::new();

fn released_vla_map() -> &'static Mutex<HashMap<u64, HashSet<u64>>> {
    RELEASED_VLA_HANDLES.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn mark_vla_alive(handle: u64) {
    let scope = current_scope();
    let mut map = released_vla_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(set) = map.get_mut(&scope) {
        set.remove(&handle);
    }
}

pub fn mark_vla_released(handle: u64) {
    if activex_color::is_color(handle) {
        activex_color::remove(handle);
        return;
    }
    if activex_http::is_request(handle) {
        activex_http::remove(handle);
        return;
    }
    let scope = current_scope();
    released_vla_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(scope)
        .or_default()
        .insert(handle);
}

pub fn is_vla_released(handle: u64) -> bool {
    if activex_color::is_color(handle) {
        return !activex_color::exists(handle);
    }
    if activex_http::is_request(handle) {
        return !activex_http::exists(handle);
    }
    let scope = current_scope();
    released_vla_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&scope)
        .is_some_and(|set| set.contains(&handle))
}

fn revive_vla_value(val: &Value) {
    if let Value::VlaObject(h) = val {
        mark_vla_alive(*h);
    }
}

pub fn is_vla_erased(br: &dyn CadBridge, handle: u64) -> bool {
    if is_synthetic_vla_handle(handle) {
        return false;
    }
    br.ent_get(handle, None).is_err()
}

pub fn is_vla_read_enabled(br: &dyn CadBridge, handle: u64) -> bool {
    if is_vla_released(handle) {
        return false;
    }
    if is_synthetic_vla_handle(handle) {
        return true;
    }
    br.ent_get(handle, None).is_ok()
}

pub fn is_vla_write_enabled(br: &dyn CadBridge, handle: u64) -> bool {
    if is_vla_released(handle) {
        return false;
    }
    if is_synthetic_vla_handle(handle) {
        return matches!(handle, VLA_DOC | VLA_MODELSPACE | VLA_PAPERSPACE | VLA_LAYERS)
            || lookup_table_item(handle)
                .is_some_and(|it| matches!(it.kind, TableItemKind::Layer | TableItemKind::Layout));
    }
    let Ok(recs) = br.ent_get(handle, None) else {
        return false;
    };
    let layer_name = dxf_str(&recs, 8).unwrap_or("0");
    if let Some(layer_rec) = br.tbl_search("LAYER", layer_name) {
        let flags = dxf_i64(&layer_rec, 70).unwrap_or(0);
        if (flags & 4) != 0 {
            return false;
        }
    }
    true
}

pub const VLA_APP: u64 = VLA_SYNTHETIC_PREFIX | 1;
pub const VLA_DOC: u64 = VLA_SYNTHETIC_PREFIX | 2;
pub const VLA_MODELSPACE: u64 = VLA_SYNTHETIC_PREFIX | 3;
pub const VLA_PAPERSPACE: u64 = VLA_SYNTHETIC_PREFIX | 4;
pub const VLA_LAYERS: u64 = VLA_SYNTHETIC_PREFIX | 5;
pub const VLA_BLOCKS: u64 = VLA_SYNTHETIC_PREFIX | 6;
pub const VLA_LAYOUTS: u64 = VLA_SYNTHETIC_PREFIX | 7;
pub const VLA_UTILITY: u64 = VLA_SYNTHETIC_PREFIX | 8;
pub const VLA_SUMMARY: u64 = VLA_SYNTHETIC_PREFIX | 9;
pub const VLA_TEXTSTYLES: u64 = VLA_SYNTHETIC_PREFIX | 14;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TableItemKind {
    Layer,
    Block,
    Layout,
    Linetype,
    Group,
    TextStyle,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TableItemRef {
    pub kind: TableItemKind,
    pub name: String,
}

#[derive(Default)]
struct TableItemRegistry {
    by_key: HashMap<(TableItemKind, String), u64>,
    by_id: HashMap<u64, TableItemRef>,
    next_seq: u64,
}

static TABLE_ITEMS: OnceLock<Mutex<HashMap<u64, TableItemRegistry>>> = OnceLock::new();

fn table_registry_map() -> &'static Mutex<HashMap<u64, TableItemRegistry>> {
    TABLE_ITEMS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Drop all per-tab / per-bridge ActiveX released handles, preferences,
/// dynamic-block property handles, and table-item proxies.
pub fn drop_scope(scope: u64) {
    released_vla_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&scope);
    table_registry_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&scope);
    crate::activex_prefs::drop_scope(scope);
    crate::activex_dynamic::drop_scope(scope);
    crate::activex_color::drop_scope(scope);
    crate::activex_http::drop_scope(scope);
}

pub fn intern_table_item(kind: TableItemKind, name: &str) -> u64 {
    let scope = current_scope();
    let mut map = table_registry_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let reg = map.entry(scope).or_default();
    let key = (kind.clone(), name.to_ascii_uppercase());
    if let Some(&id) = reg.by_key.get(&key) {
        return id;
    }
    reg.next_seq += 1;
    let id = VLA_TABLE_ITEM_PREFIX | reg.next_seq;
    reg.by_key.insert(key, id);
    reg.by_id.insert(
        id,
        TableItemRef {
            kind,
            name: name.to_string(),
        },
    );
    id
}

/// Keep the objects a script already holds valid when their layer or layout is renamed.
pub(crate) fn rename_table_item(kind: &TableItemKind, from: &str, to: &str) {
    let scope = current_scope();
    let mut map = table_registry_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let Some(reg) = map.get_mut(&scope) else {
        return;
    };
    if let Some(id) = reg.by_key.remove(&(kind.clone(), from.to_ascii_uppercase())) {
        reg.by_key.insert((kind.clone(), to.to_ascii_uppercase()), id);
        if let Some(item) = reg.by_id.get_mut(&id) {
            item.name = to.to_string();
        }
    }
}

pub fn lookup_table_item(id: u64) -> Option<TableItemRef> {
    if handle_space::is_kind(id, VLA_TABLE_ITEM_PREFIX) {
        let scope = current_scope();
        let map = table_registry_map()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        map.get(&scope).and_then(|reg| reg.by_id.get(&id).cloned())
    } else {
        None
    }
}

pub fn is_synthetic_vla_handle(handle: u64) -> bool {
    handle_space::is_synthetic(handle)
}

pub fn dxf_type_to_object_name(dxf_type: &str) -> String {
    match dxf_type.trim().to_ascii_uppercase().as_str() {
        "LINE" => "AcDbLine".to_string(),
        "CIRCLE" => "AcDbCircle".to_string(),
        "ARC" => "AcDbArc".to_string(),
        "LWPOLYLINE" => "AcDbPolyline".to_string(),
        "POLYLINE" => "AcDb2dPolyline".to_string(),
        "TEXT" => "AcDbText".to_string(),
        "MTEXT" => "AcDbMText".to_string(),
        "MULTILEADER" => "AcDbMLeader".to_string(),
        "INSERT" => "AcDbBlockReference".to_string(),
        "ATTRIB" => "AcDbAttribute".to_string(),
        "ATTDEF" => "AcDbAttributeDefinition".to_string(),
        "POINT" => "AcDbPoint".to_string(),
        "AECC_TIN_SURFACE" => "AeccDbSurfaceTin".to_string(),
        "SOLID" => "AcDbSolid".to_string(),
        "TRACE" => "AcDbTrace".to_string(),
        "DIMENSION" => "AcDbDimension".to_string(),
        "IMAGE" => "AcDbRasterImage".to_string(),
        "ARC_DIMENSION" => "AcDbArcDimension".to_string(),
        "LARGE_RADIAL_DIMENSION" => "AcDbRadialDimensionLarge".to_string(),
        "ELLIPSE" => "AcDbEllipse".to_string(),
        "SPLINE" => "AcDbSpline".to_string(),
        "HATCH" => "AcDbHatch".to_string(),
        "3DFACE" => "AcDbFace".to_string(),
        "LEADER" => "AcDbLeader".to_string(),
        "RAY" => "AcDbRay".to_string(),
        "XLINE" => "AcDbXline".to_string(),
        "TOLERANCE" => "AcDbFcf".to_string(),
        activex_table::DXF_NAME => "AcDbTable".to_string(),
        "" => "AcDbEntity".to_string(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => format!(
                    "AcDb{}{}",
                    first.to_ascii_uppercase(),
                    chars.as_str().to_ascii_lowercase()
                ),
                None => "AcDbEntity".to_string(),
            }
        }
    }
}

pub(crate) fn pt_to_lisp(pt: [f64; 3]) -> Value {
    Value::from_slice(&[Value::Real(pt[0]), Value::Real(pt[1]), Value::Real(pt[2])])
}

pub(crate) fn val_to_f64(val: &Value) -> Result<f64, LispError> {
    match val {
        Value::Real(r) => Ok(*r),
        Value::Int(n) => Ok(*n as f64),
        other => Err(LispError::TypeError {
            expected: "number",
            actual: other.to_string(),
        }),
    }
}

pub(crate) fn val_to_point(val: &Value) -> Result<[f64; 3], LispError> {
    let items = crate::variants::com_plain(val).to_vec();
    let items = items.ok_or_else(|| LispError::TypeError {
        expected: "3D point list",
        actual: val.to_string(),
    })?;
    if items.len() < 2 {
        return Err(LispError::TypeError {
            expected: "2D or 3D point list",
            actual: val.to_string(),
        });
    }
    let x = val_to_f64(&items[0])?;
    let y = val_to_f64(&items[1])?;
    let z = if items.len() >= 3 {
        val_to_f64(&items[2])?
    } else {
        0.0
    };
    Ok([x, y, z])
}

pub(crate) fn val_to_bool(val: &Value) -> bool {
    match val {
        Value::Nil => false,
        Value::Int(0) => false,
        Value::Sym(s) if s.as_str() == ":VLAX-FALSE" => false,
        _ => true,
    }
}

pub(crate) fn dxf_str<'a>(records: &'a [(i16, DxfValue)], code: i16) -> Option<&'a str> {
    records.iter().find(|(c, _)| *c == code).and_then(|(_, v)| {
        if let DxfValue::Str(s) = v {
            Some(s.as_str())
        } else {
            None
        }
    })
}

pub(crate) fn dxf_f64(records: &[(i16, DxfValue)], code: i16) -> Option<f64> {
    records.iter().find(|(c, _)| *c == code).and_then(|(_, v)| match v {
        DxfValue::Real(r) => Some(*r),
        DxfValue::Int(n) => Some(*n as f64),
        _ => None,
    })
}

pub(crate) fn dxf_i64(records: &[(i16, DxfValue)], code: i16) -> Option<i64> {
    records.iter().find(|(c, _)| *c == code).and_then(|(_, v)| match v {
        DxfValue::Int(n) => Some(*n),
        DxfValue::Real(r) => Some(*r as i64),
        _ => None,
    })
}

pub(crate) fn dxf_pt(records: &[(i16, DxfValue)], code: i16) -> Option<[f64; 3]> {
    records.iter().find(|(c, _)| *c == code).and_then(|(_, v)| {
        if let DxfValue::Point(pt) = v {
            Some(*pt)
        } else {
            None
        }
    })
}

/// The major radius of an ELLIPSE: the length of its major-axis vector (DXF 11
/// is the endpoint relative to the centre).
fn ellipse_major_len(records: &[(i16, DxfValue)]) -> f64 {
    let major = dxf_pt(records, 11).unwrap_or([1.0, 0.0, 0.0]);
    (major[0] * major[0] + major[1] * major[1] + major[2] * major[2]).sqrt()
}

/// Group code of the vertical justification, which TEXT and ATTRIB store differently.
fn vertical_code(etype: &str) -> i16 {
    if etype == "ATTRIB" { 74 } else { 73 }
}

/// The Alignment property (0 to 14) of a TEXT or ATTRIB: 0 to 5 are the horizontal
/// justifications on the baseline, then three each for top, middle and bottom.
fn text_alignment(records: &[(i16, DxfValue)], etype: &str) -> i64 {
    let h = dxf_i64(records, 72).unwrap_or(0);
    match dxf_i64(records, vertical_code(etype)).unwrap_or(0) {
        3 => 6 + h.clamp(0, 2),
        2 => 9 + h.clamp(0, 2),
        1 => 12 + h.clamp(0, 2),
        _ => h,
    }
}

/// A flat coordinate list (x y z ...) as points.
fn val_to_points(val: &Value) -> Result<Vec<[f64; 3]>, LispError> {
    let items = val.to_vec().unwrap_or_default();
    if items.len() % 3 != 0 {
        return Err(LispError::Cad(
            "Coordinates needs whole points (a multiple of 3 numbers)".into(),
        ));
    }
    let mut out = Vec::with_capacity(items.len() / 3);
    for chunk in items.chunks_exact(3) {
        let mut point = [0.0; 3];
        for (slot, item) in point.iter_mut().zip(chunk) {
            *slot = val_to_f64(item)?;
        }
        out.push(point);
    }
    Ok(out)
}

fn val_to_string(val: &Value) -> String {
    match val {
        Value::Str(s) => s.clone(),
        other => other.to_string(),
    }
}

/// The attributes of an INSERT or the vertices of a heavy POLYLINE, in order.
/// They follow it in the drawing up to its SEQEND.
pub(crate) fn sub_entities(br: &dyn CadBridge, owner: u64, etype: &str) -> Vec<u64> {
    let kind = match etype {
        "INSERT" => "ATTRIB",
        "POLYLINE" => "VERTEX",
        _ => return Vec::new(),
    };
    let mut out = Vec::new();
    let mut next = br.ent_next(Some(owner));
    while let Some(h) = next {
        match br.ent_get(h, None) {
            Ok(rec) if dxf_str(&rec, 0) == Some(kind) => out.push(h),
            _ => break,
        }
        next = br.ent_next(Some(h));
    }
    out
}

fn insert_attributes(br: &dyn CadBridge, insert: u64) -> Vec<Value> {
    sub_entities(br, insert, "INSERT").into_iter().map(Value::VlaObject).collect()
}

/// Makes a copy of an object, each of its lists changed by `map`. An INSERT with
/// attributes and a heavy POLYLINE are a sequence closed by a SEQEND: all of it
/// is made, so the copy is whole and the next object can be made.
pub(crate) fn copy_entity(
    br: &mut dyn CadBridge,
    handle: u64,
    etype: &str,
    map: &dyn Fn(&str, Vec<(i16, DxfValue)>) -> Vec<(i16, DxfValue)>,
) -> Result<Value, LispError> {
    let strip = |recs: Vec<(i16, DxfValue)>| -> Vec<(i16, DxfValue)> {
        recs.into_iter().filter(|(c, _)| *c != 5 && *c != -1).collect()
    };
    let children = sub_entities(br, handle, etype);
    let mut head = map(etype, strip(br.ent_get(handle, None).map_err(LispError::Cad)?));
    let copied = if children.is_empty() {
        if etype == "INSERT" {
            head.retain(|(c, _)| *c != 66);
        }
        br.ent_make(&head).map_err(LispError::Cad)?
    } else {
        set_dxf_code(&mut head, 66, DxfValue::Int(1));
        let mut lists = vec![head];
        for child in children {
            let recs = strip(br.ent_get(child, None).map_err(LispError::Cad)?);
            let kind = dxf_str(&recs, 0).unwrap_or("").to_ascii_uppercase();
            lists.push(map(&kind, recs));
        }
        make_sequence(br, &lists)?
    };
    mark_vla_alive(copied);
    Ok(Value::VlaObject(copied))
}

/// Makes an object and those that belong to it, and closes it with a SEQEND.
pub(crate) fn make_sequence(
    br: &mut dyn CadBridge,
    lists: &[Vec<(i16, DxfValue)>],
) -> Result<u64, LispError> {
    let mut made = Vec::with_capacity(lists.len());
    for list in lists {
        match br.ent_make(list) {
            Ok(h) => made.push(h),
            Err(e) => {
                br.cancel_ent_make();
                return Err(LispError::Cad(e));
            }
        }
    }
    let end = br.ent_make(&[(0, DxfValue::Str("SEQEND".into()))]).map_err(LispError::Cad)?;
    // The drawing answers the SEQEND with the finished object.
    let is_end = br.ent_get(end, None).is_ok_and(|r| dxf_str(&r, 0) == Some("SEQEND"));
    Ok(if is_end { made[0] } else { end })
}

/// Turns, moves or scales an object in place, with the objects that belong to it.
pub(crate) fn transform_entity(
    br: &mut dyn CadBridge,
    handle: u64,
    etype: &str,
    mat: &[[f64; 4]; 4],
) -> Result<(), LispError> {
    let children = sub_entities(br, handle, etype);
    for h in std::iter::once(handle).chain(children) {
        let recs = br.ent_get(h, None).map_err(LispError::Cad)?;
        let kind = dxf_str(&recs, 0).unwrap_or("").to_ascii_uppercase();
        br.ent_mod(&transform_records(&kind, recs, mat)).map_err(LispError::Cad)?;
    }
    Ok(())
}

pub(crate) fn set_dxf_code(records: &mut Vec<(i16, DxfValue)>, code: i16, val: DxfValue) {
    if let Some(pos) = records.iter().position(|(c, _)| *c == code) {
        records[pos] = (code, val);
    } else {
        records.push((code, val));
    }
}

fn collect_entity_handles(br: &dyn CadBridge) -> Vec<u64> {
    let mut handles = Vec::new();
    let mut curr = br.ent_next(None);
    while let Some(h) = curr {
        handles.push(h);
        curr = br.ent_next(Some(h));
    }
    handles
}

pub(crate) fn collect_table_names(br: &mut dyn CadBridge, table: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut first = true;
    while let Some(rec) = br.tbl_next(table, first) {
        first = false;
        if let Some(name) = dxf_str(&rec, 2) {
            names.push(name.to_string());
        }
    }
    if names.is_empty() && table.eq_ignore_ascii_case("LAYER") {
        names.push("0".to_string());
    }
    names
}

/// Every layout, `Model` first.
pub(crate) fn all_layout_names(br: &dyn CadBridge) -> Vec<String> {
    let mut names = vec!["Model".to_string()];
    names.extend(br.layout_names());
    names
}

pub fn vlax_collection_items(br: &mut dyn CadBridge, handle: u64) -> Result<Vec<Value>, LispError> {
    let items: Vec<Value> = match handle {
        VLA_MODELSPACE | VLA_PAPERSPACE => collect_entity_handles(br)
            .into_iter()
            .map(Value::VlaObject)
            .collect(),
        VLA_LAYERS => collect_table_names(br, "LAYER")
            .into_iter()
            .map(|n| Value::VlaObject(intern_table_item(TableItemKind::Layer, &n)))
            .collect(),
        VLA_LINETYPES => activex_items::linetype_names(br)
            .into_iter()
            .map(|n| Value::VlaObject(intern_table_item(TableItemKind::Linetype, &n)))
            .collect(),
        VLA_BLOCKS => collect_table_names(br, "BLOCK")
            .into_iter()
            .map(|n| Value::VlaObject(intern_table_item(TableItemKind::Block, &n)))
            .collect(),
        VLA_LAYOUTS => all_layout_names(br)
            .into_iter()
            .map(|n| Value::VlaObject(intern_table_item(TableItemKind::Layout, &n)))
            .collect(),
        VLA_TEXTSTYLES => collect_table_names(br, "STYLE")
            .into_iter()
            .map(|n| Value::VlaObject(intern_table_item(TableItemKind::TextStyle, &n)))
            .collect(),
        VLA_GROUPS => activex_groups::collection(br),
        _ => match lookup_table_item(handle) {
            Some(item) if matches!(item.kind, TableItemKind::Block) => activex_block::items(br, &item.name)?,
            Some(item) if matches!(item.kind, TableItemKind::Group) => activex_groups::items(br, &item.name)?,
            _ => {
                return Err(LispError::Cad(format!(
                    "ActiveX object {} is not an iterable collection",
                    object_label(br, handle)
                )));
            }
        },
    };
    for v in &items {
        revive_vla_value(v);
    }
    Ok(items)
}

fn object_label(br: &dyn CadBridge, handle: u64) -> String {
    match handle {
        VLA_APP => "IAcadApplication".to_string(),
        VLA_DOC => "IAcadDocument".to_string(),
        VLA_MODELSPACE => "IAcadModelSpace".to_string(),
        VLA_PAPERSPACE => "IAcadPaperSpace".to_string(),
        VLA_LAYERS => "IAcadLayers".to_string(),
        VLA_LINETYPES => "IAcadLineTypes".to_string(),
        VLA_BLOCKS => "IAcadBlocks".to_string(),
        VLA_LAYOUTS => "IAcadLayouts".to_string(),
        VLA_TEXTSTYLES => "IAcadTextStyles".to_string(),
        VLA_GROUPS => "IAcadGroups".to_string(),
        VLA_UTILITY => "IAcadUtility".to_string(),
        VLA_SUMMARY => "IAcadSummaryInfo".to_string(),
        _ if activex_dynamic::is_property(handle) => activex_dynamic::LABEL.to_string(),
        _ if activex_prefs::is_prefs(handle) => activex_prefs::label(handle).to_string(),
        _ if activex_color::is_color(handle) => activex_color::LABEL.to_string(),
        _ if activex_http::is_request(handle) => activex_http::LABEL.to_string(),
        _ => {
            if let Some(item) = lookup_table_item(handle) {
                match item.kind {
                    TableItemKind::Layer => "IAcadLayer".to_string(),
                    TableItemKind::Block => "IAcadBlock".to_string(),
                    TableItemKind::Layout => "IAcadLayout".to_string(),
                    TableItemKind::Linetype => "IAcadLineType".to_string(),
                    TableItemKind::Group => "IAcadGroup".to_string(),
                    TableItemKind::TextStyle => "IAcadTextStyle".to_string(),
                }
            } else if let Ok(recs) = br.ent_get(handle, None) {
                dxf_type_to_object_name(dxf_str(&recs, 0).unwrap_or(""))
            } else {
                format!("VlaObject({})", handle)
            }
        }
    }
}

pub fn vlax_get_property(
    br: &mut dyn CadBridge,
    handle: u64,
    prop_upper: &str,
) -> Result<Value, LispError> {
    let val = vlax_get_property_inner(br, handle, prop_upper)?;
    revive_vla_value(&val);
    Ok(val)
}

fn vlax_get_property_inner(
    br: &mut dyn CadBridge,
    handle: u64,
    prop_upper: &str,
) -> Result<Value, LispError> {
    match handle {
        VLA_APP => match prop_upper {
            "ACTIVEDOCUMENT" | "DOCUMENT" => Ok(Value::VlaObject(VLA_DOC)),
            "OBJECTNAME" => Ok(Value::Str("IAcadApplication".into())),
            "NAME" => Ok(Value::Str("OpenCAD Studio".into())),
            "VERSION" => Ok(Value::Str("1.0".into())),
            "PREFERENCES" => Ok(Value::VlaObject(activex_prefs::VLA_PREFERENCES)),
            _ => Err(LispError::Cad(format!(
                "ActiveX property '{}' is not supported on IAcadApplication",
                prop_upper
            ))),
        },
        VLA_DOC => match prop_upper {
            "MODELSPACE" => Ok(Value::VlaObject(VLA_MODELSPACE)),
            "PAPERSPACE" => Ok(Value::VlaObject(VLA_PAPERSPACE)),
            "LAYERS" => Ok(Value::VlaObject(VLA_LAYERS)),
            "LINETYPES" => Ok(Value::VlaObject(VLA_LINETYPES)),
            "BLOCKS" => Ok(Value::VlaObject(VLA_BLOCKS)),
            "LAYOUTS" => Ok(Value::VlaObject(VLA_LAYOUTS)),
            "TEXTSTYLES" => Ok(Value::VlaObject(VLA_TEXTSTYLES)),
            "GROUPS" => Ok(Value::VlaObject(VLA_GROUPS)),
            "UTILITY" => Ok(Value::VlaObject(VLA_UTILITY)),
            "SUMMARYINFO" => Ok(Value::VlaObject(VLA_SUMMARY)),
            "APPLICATION" => Ok(Value::VlaObject(VLA_APP)),
            "OBJECTNAME" => Ok(Value::Str("IAcadDocument".into())),
            "NAME" => Ok(Value::Str(br.document_name())),
            "FULLNAME" => Ok(Value::Str(br.document_full_name())),
            "ACTIVESPACE" => {
                // acPaperSpace = 0 when TILEMODE == 0; acModelSpace = 1 otherwise.
                let space = match br.get_var("TILEMODE") {
                    Ok(DxfValue::Int(0)) => 0,
                    _ => 1,
                };
                Ok(Value::Int(space))
            }
            "MSPACE" => {
                // Floating model space active when CVPORT != 1 (CVPORT == 1 is paper space).
                let in_mspace = !matches!(br.get_var("CVPORT"), Ok(DxfValue::Int(1)));
                Ok(vlax_bool(in_mspace))
            }
            "ACTIVELAYER" => {
                let clayer = match br.get_var("CLAYER") {
                    Ok(DxfValue::Str(s)) if !s.is_empty() => s,
                    _ => "0".to_string(),
                };
                Ok(Value::VlaObject(intern_table_item(TableItemKind::Layer, &clayer)))
            }
            "ACTIVELAYOUT" => {
                let ctab = match br.get_var("CTAB") {
                    Ok(DxfValue::Str(s)) if !s.is_empty() => s,
                    _ => "Model".to_string(),
                };
                Ok(Value::VlaObject(intern_table_item(TableItemKind::Layout, &ctab)))
            }
            _ => Err(LispError::Cad(format!(
                "ActiveX property '{}' is not supported on IAcadDocument",
                prop_upper
            ))),
        },
        VLA_MODELSPACE | VLA_PAPERSPACE => match prop_upper {
            "COUNT" => Ok(Value::Int(collect_entity_handles(br).len() as i64)),
            "NAME" => Ok(Value::Str(if handle == VLA_MODELSPACE {
                "*Model_Space".into()
            } else {
                "*Paper_Space".into()
            })),
            "OBJECTNAME" => Ok(Value::Str(if handle == VLA_MODELSPACE {
                "IAcadModelSpace".into()
            } else {
                "IAcadPaperSpace".into()
            })),
            "DOCUMENT" => Ok(Value::VlaObject(VLA_DOC)),
            _ => Err(LispError::Cad(format!(
                "ActiveX property '{}' is not supported on {}",
                prop_upper,
                object_label(br, handle)
            ))),
        },
        VLA_LAYERS => match prop_upper {
            "COUNT" => Ok(Value::Int(collect_table_names(br, "LAYER").len() as i64)),
            "OBJECTNAME" => Ok(Value::Str("IAcadLayers".into())),
            "DOCUMENT" => Ok(Value::VlaObject(VLA_DOC)),
            _ => Err(LispError::Cad(format!(
                "ActiveX property '{}' is not supported on IAcadLayers",
                prop_upper
            ))),
        },
        VLA_LINETYPES => match prop_upper {
            "COUNT" => Ok(Value::Int(activex_items::linetype_names(br).len() as i64)),
            "OBJECTNAME" => Ok(Value::Str("IAcadLineTypes".into())),
            "DOCUMENT" => Ok(Value::VlaObject(VLA_DOC)),
            _ => Err(LispError::Cad(format!(
                "ActiveX property '{}' is not supported on IAcadLineTypes",
                prop_upper
            ))),
        },
        VLA_BLOCKS => match prop_upper {
            "COUNT" => Ok(Value::Int(collect_table_names(br, "BLOCK").len() as i64)),
            "OBJECTNAME" => Ok(Value::Str("IAcadBlocks".into())),
            "DOCUMENT" => Ok(Value::VlaObject(VLA_DOC)),
            _ => Err(LispError::Cad(format!(
                "ActiveX property '{}' is not supported on IAcadBlocks",
                prop_upper
            ))),
        },
        VLA_LAYOUTS => match prop_upper {
            "COUNT" => Ok(Value::Int(all_layout_names(br).len() as i64)),
            "OBJECTNAME" => Ok(Value::Str("IAcadLayouts".into())),
            "DOCUMENT" => Ok(Value::VlaObject(VLA_DOC)),
            _ => Err(LispError::Cad(format!(
                "ActiveX property '{}' is not supported on IAcadLayouts",
                prop_upper
            ))),
        },
        VLA_TEXTSTYLES => match prop_upper {
            "COUNT" => Ok(Value::Int(collect_table_names(br, "STYLE").len() as i64)),
            "OBJECTNAME" => Ok(Value::Str("IAcadTextStyles".into())),
            "DOCUMENT" => Ok(Value::VlaObject(VLA_DOC)),
            _ => Err(LispError::Cad(format!(
                "ActiveX property '{}' is not supported on IAcadTextStyles",
                prop_upper
            ))),
        },
        VLA_GROUPS => activex_groups::collection_property(br, prop_upper),
        VLA_UTILITY => match prop_upper {
            "OBJECTNAME" => Ok(Value::Str("IAcadUtility".into())),
            "DOCUMENT" => Ok(Value::VlaObject(VLA_DOC)),
            _ => Err(LispError::Cad(format!(
                "ActiveX property '{}' is not supported on IAcadUtility",
                prop_upper
            ))),
        },
        VLA_SUMMARY => match prop_upper {
            "OBJECTNAME" => Ok(Value::Str("IAcadSummaryInfo".into())),
            _ => br.drawing_property(prop_upper).map(Value::Str).ok_or_else(|| {
                LispError::Cad(format!(
                    "ActiveX property '{}' is not supported on IAcadSummaryInfo",
                    prop_upper
                ))
            }),
        },
        _ => {
            if activex_dynamic::is_property(handle) {
                return activex_dynamic::get_property(br, handle, prop_upper);
            }
            if activex_prefs::is_prefs(handle) {
                return activex_prefs::get_property(handle, prop_upper);
            }
            if activex_color::is_color(handle) {
                return activex_color::get_property(handle, prop_upper);
            }
            if activex_http::is_request(handle) {
                return activex_http::get_property(handle, prop_upper);
            }
            if let Some(item) = lookup_table_item(handle) {
                return get_table_item_property(br, &item, prop_upper);
            }
            get_entity_property(br, handle, prop_upper)
        }
    }
}

fn get_table_item_property(
    br: &dyn CadBridge,
    item: &TableItemRef,
    prop_upper: &str,
) -> Result<Value, LispError> {
    if activex_items::has_property(&item.kind, prop_upper, false) {
        return activex_items::get_property(br, item, prop_upper);
    }
    if matches!(item.kind, TableItemKind::Block) {
        if let Some(value) = activex_block::get_property(br, &item.name, prop_upper) {
            return value;
        }
    }
    match item.kind {
        TableItemKind::Layer => {
            let rec = br.tbl_search("LAYER", &item.name).unwrap_or_default();
            match prop_upper {
                "NAME" => Ok(Value::Str(
                    dxf_str(&rec, 2).unwrap_or(&item.name).to_string(),
                )),
                "OBJECTNAME" => Ok(Value::Str("IAcadLayer".into())),
                "COLOR" => {
                    let c = dxf_i64(&rec, 62).unwrap_or(7).abs();
                    Ok(Value::Int(c))
                }
                "LAYERON" => {
                    let c = dxf_i64(&rec, 62).unwrap_or(7);
                    Ok(vlax_bool(c >= 0))
                }
                "FREEZE" => {
                    let flags = dxf_i64(&rec, 70).unwrap_or(0);
                    Ok(vlax_bool((flags & 1) != 0))
                }
                "LOCK" => {
                    let flags = dxf_i64(&rec, 70).unwrap_or(0);
                    Ok(vlax_bool((flags & 4) != 0))
                }
                "LINETYPE" => Ok(Value::Str(
                    dxf_str(&rec, 6).unwrap_or("Continuous").to_string(),
                )),
                "DOCUMENT" => Ok(Value::VlaObject(VLA_DOC)),
                _ => Err(LispError::Cad(format!(
                    "ActiveX property '{}' is not supported on IAcadLayer",
                    prop_upper
                ))),
            }
        }
        TableItemKind::Block => match prop_upper {
            "NAME" => Ok(Value::Str(item.name.clone())),
            "OBJECTNAME" => Ok(Value::Str("IAcadBlock".into())),
            "DOCUMENT" => Ok(Value::VlaObject(VLA_DOC)),
            _ => Err(LispError::Cad(format!(
                "ActiveX property '{}' is not supported on IAcadBlock",
                prop_upper
            ))),
        },
        TableItemKind::Layout => match prop_upper {
            "NAME" => Ok(Value::Str(item.name.clone())),
            "OBJECTNAME" => Ok(Value::Str("IAcadLayout".into())),
            "DOCUMENT" => Ok(Value::VlaObject(VLA_DOC)),
            "BLOCK" => activex_layouts::block(br, &item.name),
            _ => Err(LispError::Cad(format!(
                "ActiveX property '{}' is not supported on IAcadLayout",
                prop_upper
            ))),
        },
        TableItemKind::Linetype => Err(LispError::Cad(format!(
            "ActiveX property '{}' is not supported on IAcadLineType",
            prop_upper
        ))),
        TableItemKind::Group => activex_groups::property(br, &item.name, prop_upper),
        TableItemKind::TextStyle => {
            let rec = br.tbl_search("STYLE", &item.name).unwrap_or_default();
            match prop_upper {
                "NAME" => Ok(Value::Str(item.name.clone())),
                "OBJECTNAME" => Ok(Value::Str("IAcadTextStyle".into())),
                "DOCUMENT" => Ok(Value::VlaObject(VLA_DOC)),
                "HEIGHT" => Ok(Value::Real(dxf_f64(&rec, 40).unwrap_or(0.0))),
                "WIDTH" => Ok(Value::Real(dxf_f64(&rec, 41).unwrap_or(1.0))),
                "OBLIQUEANGLE" => Ok(Value::Real(dxf_f64(&rec, 50).unwrap_or(0.0))),
                "FONTFILE" => Ok(Value::Str(dxf_str(&rec, 3).unwrap_or("").to_string())),
                "BIGFONTFILE" => Ok(Value::Str(dxf_str(&rec, 4).unwrap_or("").to_string())),
                _ => Err(LispError::Cad(format!(
                    "ActiveX property '{}' is not supported on IAcadTextStyle",
                    prop_upper
                ))),
            }
        }
    }
}

fn get_entity_property(
    br: &dyn CadBridge,
    handle: u64,
    prop_upper: &str,
) -> Result<Value, LispError> {
    let records = br.ent_get(handle, None).map_err(LispError::Cad)?;
    let etype = dxf_str(&records, 0).unwrap_or("").to_ascii_uppercase();
    if let Some(value) = crate::activex_attdef::get_property(&records, &etype, prop_upper) {
        return Ok(value);
    }
    if let Some(value) = activex_dynamic::entity_property(br, handle, &etype, prop_upper) {
        return Ok(value);
    }
    if etype == activex_surface::DXF_NAME {
        if let Some(found) = activex_surface::get_property(br, handle, prop_upper) {
            return found;
        }
    }
    let obj_name = if etype == "POLYLINE" && (dxf_i64(&records, 70).unwrap_or(0) & 8 != 0) {
        "AcDb3dPolyline".to_string()
    } else if etype == "INSERT"
        && (dxf_i64(&records, 70).unwrap_or(0) > 1 || dxf_i64(&records, 71).unwrap_or(0) > 1)
    {
        "AcDbMInsertBlock".to_string()
    } else {
        dxf_type_to_object_name(&etype)
    };
    if etype == activex_mtext::DXF_NAME {
        if let Some(value) = activex_mtext::get_property(&records, prop_upper) {
            return Ok(value);
        }
    }
    if etype == activex_hatch::DXF_NAME {
        if let Some(done) = activex_hatch::get_property(br, handle, &records, prop_upper) {
            return done;
        }
    }
    if etype == activex_table::DXF_NAME {
        if let Some(done) = activex_table::get_property(br, handle, prop_upper) {
            return done;
        }
    }
    if etype == activex_mleader::DXF_NAME {
        if let Some(done) = activex_mleader::get_property(br, &records, prop_upper) {
            return done;
        }
    }
    if etype == activex_polyline::DXF_NAME {
        if let Some(done) = activex_polyline::get_property(&records, prop_upper) {
            return done;
        }
    }
    if let Some(value) = activex_geom::get_entity_property(&records, &etype, prop_upper) {
        return Ok(value);
    }
    if etype == activex_dim::DXF_NAME {
        if let Some(value) = activex_dim::get_property(br, handle, &records, prop_upper) {
            return Ok(value);
        }
    }

    match prop_upper {
        "OBJECTNAME" | "ENTITYNAME" => Ok(Value::Str(obj_name)),
        "HANDLE" => Ok(Value::Str(format!("{:X}", handle))),
        // The id the methods that take one (`SetBlockAttributeValue`) expect.
        "OBJECTID" | "OBJECTID32" => Ok(Value::Int(handle as i64)),
        "DOCUMENT" => Ok(Value::VlaObject(VLA_DOC)),
        "APPLICATION" => Ok(Value::VlaObject(VLA_APP)),
        "LAYER" => Ok(Value::Str(dxf_str(&records, 8).unwrap_or("0").to_string())),
        "COLOR" => Ok(Value::Int(dxf_i64(&records, 62).unwrap_or(256))),
        "TRUECOLOR" => Ok(Value::VlaObject(activex_color::from_dxf(
            br,
            dxf_i64(&records, 62),
            dxf_i64(&records, 420),
            dxf_str(&records, 430),
        ))),
        "LINETYPE" => Ok(Value::Str(
            dxf_str(&records, 6).unwrap_or("ByLayer").to_string(),
        )),
        "LINETYPESCALE" => Ok(Value::Real(dxf_f64(&records, 48).unwrap_or(1.0))),
        "LINEWEIGHT" => Ok(Value::Int(dxf_i64(&records, 370).unwrap_or(-1))),
        "THICKNESS" => Ok(Value::Real(dxf_f64(&records, 39).unwrap_or(0.0))),
        "VISIBLE" => Ok(vlax_bool(dxf_i64(&records, 60).unwrap_or(0) == 0)),
        "NORMAL" => Ok(pt_to_lisp(dxf_pt(&records, 210).unwrap_or([0.0, 0.0, 1.0]))),
        "TEXTSTRING" if matches!(etype.as_str(), "TEXT" | "MTEXT" | "ATTRIB" | "DIMENSION" | "ARC_DIMENSION" | "LARGE_RADIAL_DIMENSION") => {
            Ok(Value::Str(dxf_str(&records, 1).unwrap_or("").to_string()))
        }
        "HEIGHT" if matches!(etype.as_str(), "TEXT" | "MTEXT" | "ATTRIB") => {
            Ok(Value::Real(dxf_f64(&records, 40).unwrap_or(2.5)))
        }
        "ROTATION" if matches!(etype.as_str(), "TEXT" | "MTEXT" | "ATTRIB" | "INSERT") => {
            Ok(Value::Real(dxf_f64(&records, 50).unwrap_or(0.0)))
        }
        "INSERTIONPOINT" if matches!(etype.as_str(), "TEXT" | "MTEXT" | "ATTRIB" | "INSERT") => {
            Ok(pt_to_lisp(dxf_pt(&records, 10).unwrap_or([0.0, 0.0, 0.0])))
        }
        "TAGSTRING" if etype == "ATTRIB" => Ok(Value::Str(dxf_str(&records, 2).unwrap_or("").to_string())),
        "STYLENAME" if matches!(etype.as_str(), "TEXT" | "MTEXT" | "ATTRIB") => {
            Ok(Value::Str(dxf_str(&records, 7).unwrap_or("Standard").to_string()))
        }
        "SCALEFACTOR" if matches!(etype.as_str(), "TEXT" | "ATTRIB") => {
            Ok(Value::Real(dxf_f64(&records, 41).unwrap_or(1.0)))
        }
        "OBLIQUEANGLE" if matches!(etype.as_str(), "TEXT" | "ATTRIB") => {
            Ok(Value::Real(dxf_f64(&records, 51).unwrap_or(0.0)))
        }
        "ALIGNMENT" if matches!(etype.as_str(), "TEXT" | "ATTRIB") => {
            Ok(Value::Int(text_alignment(&records, &etype)))
        }
        "TEXTALIGNMENTPOINT" if matches!(etype.as_str(), "TEXT" | "ATTRIB") => {
            Ok(pt_to_lisp(dxf_pt(&records, 11).unwrap_or([0.0, 0.0, 0.0])))
        }
        "ATTACHMENTPOINT" if etype == "MTEXT" => Ok(Value::Int(dxf_i64(&records, 71).unwrap_or(1))),
        "WIDTH" if etype == "MTEXT" => Ok(Value::Real(dxf_f64(&records, 41).unwrap_or(0.0))),
        "STARTPOINT" if matches!(etype.as_str(), "LINE" | "ARC" | "LWPOLYLINE" | "POLYLINE") => {
            let info = curve::extract_curve_info(&records);
            Ok(pt_to_lisp(curve::curve_start_point(&info)))
        }
        "ENDPOINT" if matches!(etype.as_str(), "LINE" | "ARC" | "LWPOLYLINE" | "POLYLINE") => {
            let info = curve::extract_curve_info(&records);
            Ok(pt_to_lisp(curve::curve_end_point(&info)))
        }
        "CENTER" if matches!(etype.as_str(), "CIRCLE" | "ARC" | "ELLIPSE") => {
            Ok(pt_to_lisp(dxf_pt(&records, 10).unwrap_or([0.0, 0.0, 0.0])))
        }
        "MAJORRADIUS" if etype == "ELLIPSE" => Ok(Value::Real(ellipse_major_len(&records))),
        "MINORRADIUS" if etype == "ELLIPSE" => Ok(Value::Real(
            ellipse_major_len(&records) * dxf_f64(&records, 40).unwrap_or(1.0),
        )),
        "BASEPOINT" if matches!(etype.as_str(), "RAY" | "XLINE") => {
            Ok(pt_to_lisp(dxf_pt(&records, 10).unwrap_or([0.0, 0.0, 0.0])))
        }
        "ORIGIN" if etype == "IMAGE" => {
            Ok(pt_to_lisp(dxf_pt(&records, 10).unwrap_or([0.0, 0.0, 0.0])))
        }
        "INSERTIONPOINT" if matches!(etype.as_str(), "SHAPE" | "TOLERANCE") => {
            Ok(pt_to_lisp(dxf_pt(&records, 10).unwrap_or([0.0, 0.0, 0.0])))
        }
        "COLUMNSPACING" if etype == "INSERT" => Ok(Value::Real(dxf_f64(&records, 44).unwrap_or(0.0))),
        "ROWSPACING" if etype == "INSERT" => Ok(Value::Real(dxf_f64(&records, 45).unwrap_or(0.0))),
        "RADIUS" if matches!(etype.as_str(), "CIRCLE" | "ARC") => {
            Ok(Value::Real(dxf_f64(&records, 40).unwrap_or(0.0)))
        }
        "DIAMETER" if etype == "CIRCLE" => {
            Ok(Value::Real(dxf_f64(&records, 40).unwrap_or(0.0) * 2.0))
        }
        "CIRCUMFERENCE" if etype == "CIRCLE" => {
            Ok(Value::Real(dxf_f64(&records, 40).unwrap_or(0.0) * TAU))
        }
        "STARTANGLE" if etype == "ARC" => Ok(Value::Real(dxf_f64(&records, 50).unwrap_or(0.0))),
        "ENDANGLE" if etype == "ARC" => Ok(Value::Real(dxf_f64(&records, 51).unwrap_or(0.0))),
        "TOTALANGLE" if etype == "ARC" => {
            let sa = dxf_f64(&records, 50).unwrap_or(0.0);
            let ea = dxf_f64(&records, 51).unwrap_or(0.0);
            let mut sw = (ea - sa).rem_euclid(TAU);
            if sw <= 1e-12 && (ea - sa).abs() > 1e-12 {
                sw = TAU;
            }
            Ok(Value::Real(sw))
        }
        "ARCLENGTH" if etype == "ARC" => {
            let info = curve::extract_curve_info(&records);
            Ok(Value::Real(curve::curve_total_length(&info)))
        }
        "LENGTH" if matches!(etype.as_str(), "LINE" | "ARC" | "CIRCLE" | "LWPOLYLINE" | "POLYLINE") => {
            let info = curve::extract_curve_info(&records);
            Ok(Value::Real(curve::curve_total_length(&info)))
        }
        "AREA" if matches!(etype.as_str(), "CIRCLE" | "ARC" | "LWPOLYLINE" | "POLYLINE") => {
            let info = curve::extract_curve_info(&records);
            Ok(Value::Real(curve::curve_area(&info)))
        }
        "CLOSED" if matches!(etype.as_str(), "LWPOLYLINE" | "POLYLINE" | "CIRCLE") => {
            let info = curve::extract_curve_info(&records);
            Ok(vlax_bool(info.is_closed))
        }
        "ELEVATION" if etype == "LWPOLYLINE" => {
            Ok(Value::Real(dxf_f64(&records, 38).unwrap_or(0.0)))
        }
        "COORDINATES" if matches!(etype.as_str(), "LWPOLYLINE" | "POLYLINE" | "POINT" | "LINE") => {
            match etype.as_str() {
                "POINT" => Ok(pt_to_lisp(dxf_pt(&records, 10).unwrap_or([0.0, 0.0, 0.0]))),
                "LINE" => {
                    let p1 = dxf_pt(&records, 10).unwrap_or([0.0, 0.0, 0.0]);
                    let p2 = dxf_pt(&records, 11).unwrap_or([0.0, 0.0, 0.0]);
                    Ok(Value::from_slice(&[
                        Value::Real(p1[0]),
                        Value::Real(p1[1]),
                        Value::Real(p1[2]),
                        Value::Real(p2[0]),
                        Value::Real(p2[1]),
                        Value::Real(p2[2]),
                    ]))
                }
                _ => {
                    let mut flat = Vec::new();
                    for (c, v) in &records {
                        if *c == 10 {
                            if let DxfValue::Point(pt) = v {
                                flat.push(Value::Real(pt[0]));
                                flat.push(Value::Real(pt[1]));
                            }
                        }
                    }
                    Ok(Value::from_slice(&flat))
                }
            }
        }
        "COORDINATES" if matches!(etype.as_str(), "3DFACE" | "SOLID" | "TRACE") => {
            let mut flat = Vec::new();
            for code in [10, 11, 12, 13] {
                if let Some(pt) = dxf_pt(&records, code) {
                    flat.extend(pt.map(Value::Real));
                }
            }
            Ok(Value::from_slice(&flat))
        }
        "COORDINATES" if etype == "LEADER" => {
            let mut flat = Vec::new();
            for (c, v) in &records {
                if *c == 10 {
                    if let DxfValue::Point(pt) = v {
                        flat.extend(pt.map(Value::Real));
                    }
                }
            }
            Ok(Value::from_slice(&flat))
        }
        "NAME" if etype == "INSERT" => Ok(Value::Str(dxf_str(&records, 2).unwrap_or("").to_string())),
        "EFFECTIVENAME" if etype == "INSERT" => Ok(Value::Str(
            br.effective_block_name(handle)
                .unwrap_or_else(|| dxf_str(&records, 2).unwrap_or("").to_string()),
        )),
        "HASATTRIBUTES" if etype == "INSERT" => {
            let name = if insert_attributes(br, handle).is_empty() { ":VLAX-FALSE" } else { ":VLAX-TRUE" };
            Ok(Value::Sym(lisp_core::Symbol::new(name)))
        }
        "XSCALEFACTOR" if etype == "INSERT" => Ok(Value::Real(dxf_f64(&records, 41).unwrap_or(1.0))),
        "YSCALEFACTOR" if etype == "INSERT" => Ok(Value::Real(dxf_f64(&records, 42).unwrap_or(1.0))),
        "ZSCALEFACTOR" if etype == "INSERT" => Ok(Value::Real(dxf_f64(&records, 43).unwrap_or(1.0))),
        _ => Err(LispError::Cad(format!(
            "ActiveX property '{}' is not supported on {}",
            prop_upper, obj_name
        ))),
    }
}

pub fn vlax_put_property(
    br: &mut dyn CadBridge,
    handle: u64,
    prop_upper: &str,
    val: &Value,
) -> Result<Value, LispError> {
    let val = &crate::variants::com_plain(val);
    if handle == VLA_DOC {
        if prop_upper == "ACTIVELAYER" {
            let layer_name = match val {
                Value::Str(s) => s.clone(),
                Value::VlaObject(id) => lookup_table_item(*id)
                    .filter(|it| it.kind == TableItemKind::Layer)
                    .map(|it| it.name)
                    .ok_or_else(|| LispError::Cad("Expected layer object or layer name".into()))?,
                other => {
                    return Err(LispError::TypeError {
                        expected: "layer object or layer name string",
                        actual: other.to_string(),
                    })
                }
            };
            br.set_var("CLAYER", DxfValue::Str(layer_name))
                .map_err(LispError::Cad)?;
            return Ok(Value::Nil);
        }
        if prop_upper == "ACTIVELAYOUT" {
            let layout_name = match val {
                Value::Str(s) => s.clone(),
                Value::VlaObject(id) => lookup_table_item(*id)
                    .filter(|it| it.kind == TableItemKind::Layout)
                    .map(|it| it.name)
                    .ok_or_else(|| LispError::Cad("Expected layout object or layout name".into()))?,
                other => {
                    return Err(LispError::TypeError {
                        expected: "layout object or layout name string",
                        actual: other.to_string(),
                    })
                }
            };
            let names = all_layout_names(br);
            let canonical = names
                .iter()
                .find(|n| n.eq_ignore_ascii_case(&layout_name))
                .cloned()
                .ok_or_else(|| LispError::Cad(format!("Layout '{}' not found", layout_name)))?;
            br.set_var("CTAB", DxfValue::Str(canonical))
                .map_err(LispError::Cad)?;
            return Ok(Value::Nil);
        }
        if prop_upper == "ACTIVESPACE" {
            let space = match val {
                Value::Int(0) => 0,
                Value::Int(1) => 1,
                other => {
                    return Err(LispError::Cad(format!(
                        "ActiveSpace must be 0 (acPaperSpace) or 1 (acModelSpace), got {other}"
                    )))
                }
            };
            br.set_var("TILEMODE", DxfValue::Int(space))
                .map_err(LispError::Cad)?;
            return Ok(Value::Nil);
        }
        if prop_upper == "MSPACE" {
            let enable = match val {
                Value::Sym(s) if s.as_str().eq_ignore_ascii_case(":VLAX-TRUE") => true,
                Value::Sym(s) if s.as_str().eq_ignore_ascii_case(":VLAX-FALSE") => false,
                Value::T => true,
                Value::Nil => false,
                Value::Int(n) => *n != 0,
                other => {
                    return Err(LispError::TypeError {
                        expected: "boolean (:vlax-true or :vlax-false)",
                        actual: other.to_string(),
                    })
                }
            };
            let on_model_tab = !matches!(br.get_var("TILEMODE"), Ok(DxfValue::Int(0)));
            let in_mspace = !matches!(br.get_var("CVPORT"), Ok(DxfValue::Int(1)));
            if on_model_tab && !enable {
                return Err(LispError::Cad(
                    "MSpace can be turned off on a layout only".to_string(),
                ));
            }
            if !on_model_tab && enable != in_mspace {
                let port = if enable { first_layout_viewport(br).unwrap_or(2) } else { 1 };
                br.set_var("CVPORT", DxfValue::Int(port))
                    .map_err(LispError::Cad)?;
            }
            return Ok(Value::Nil);
        }
        return Err(LispError::Cad(format!(
            "ActiveX property '{}' is not writable on IAcadDocument",
            prop_upper
        )));
    }
    if handle == VLA_SUMMARY {
        if !summary_writable(br, prop_upper) {
            return Err(LispError::Cad(format!(
                "ActiveX property '{}' is not writable on IAcadSummaryInfo",
                prop_upper
            )));
        }
        let value = match val {
            Value::Str(s) => s.clone(),
            other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        };
        br.set_drawing_properties(&[(prop_upper.to_string(), value)], None)
            .map_err(LispError::Cad)?;
        return Ok(Value::Nil);
    }

    if activex_dynamic::is_property(handle) {
        return activex_dynamic::put_property(br, handle, prop_upper, val);
    }
    if activex_prefs::is_prefs(handle) {
        return activex_prefs::put_property(handle, prop_upper, val);
    }
    if activex_color::is_color(handle) {
        return activex_color::put_property(br, handle, prop_upper, val);
    }
    if activex_http::is_request(handle) {
        return Err(LispError::Cad(format!(
            "ActiveX property '{prop_upper}' cannot be set on {}",
            activex_http::LABEL
        )));
    }
    if let Some(item) = lookup_table_item(handle) {
        if activex_items::has_property(&item.kind, prop_upper, true) {
            return activex_items::put_property(br, &item, prop_upper, val);
        }
        if item.kind == TableItemKind::Layer {
            match prop_upper {
                "COLOR" => {
                    let c = val_to_f64(val)?;
                    if !c.is_finite() || c.fract() != 0.0 || !(1.0..=255.0).contains(&c) {
                        return Err(LispError::Cad(format!(
                            "Layer Color must be an integer from 1 to 255, got {val}"
                        )));
                    }
                    br.modify_layer_entry(&item.name, Some(c as i16), None, None, None)
                        .map_err(LispError::Cad)?;
                    return Ok(Value::Nil);
                }
                "FREEZE" => {
                    br.modify_layer_entry(&item.name, None, Some(val_to_bool(val)), None, None)
                        .map_err(LispError::Cad)?;
                    return Ok(Value::Nil);
                }
                "LOCK" => {
                    br.modify_layer_entry(&item.name, None, None, Some(val_to_bool(val)), None)
                        .map_err(LispError::Cad)?;
                    return Ok(Value::Nil);
                }
                "LAYERON" => {
                    br.modify_layer_entry(&item.name, None, None, None, Some(!val_to_bool(val)))
                        .map_err(LispError::Cad)?;
                    return Ok(Value::Nil);
                }
                _ => {
                    return Err(LispError::Cad(format!(
                        "ActiveX property '{}' is not writable on IAcadLayer",
                        prop_upper
                    )));
                }
            }
        }
        return Err(LispError::Cad(format!(
            "ActiveX property '{}' is not writable on {}",
            prop_upper,
            object_label(br, handle)
        )));
    }

    if is_synthetic_vla_handle(handle) {
        return Err(LispError::Cad(format!(
            "ActiveX property '{}' is not writable on {}",
            prop_upper,
            object_label(br, handle)
        )));
    }

    let mut records = br.ent_get(handle, None).map_err(LispError::Cad)?;
    let etype = dxf_str(&records, 0).unwrap_or("").to_ascii_uppercase();
    if let Some(done) = crate::activex_attdef::put_property(br, &mut records, &etype, prop_upper, val) {
        done?;
        br.ent_mod(&records).map_err(LispError::Cad)?;
        return Ok(Value::Nil);
    }
    let obj_name = if etype == "POLYLINE" && (dxf_i64(&records, 70).unwrap_or(0) & 8 != 0) {
        "AcDb3dPolyline".to_string()
    } else if etype == "INSERT"
        && (dxf_i64(&records, 70).unwrap_or(0) > 1 || dxf_i64(&records, 71).unwrap_or(0) > 1)
    {
        "AcDbMInsertBlock".to_string()
    } else {
        dxf_type_to_object_name(&etype)
    };
    if etype == activex_mtext::DXF_NAME {
        if let Some(groups) = activex_mtext::put_property(&records, prop_upper, val) {
            for (code, value) in groups? {
                set_dxf_code(&mut records, code, value);
            }
            return br.ent_mod(&records).map(|_| Value::Nil).map_err(LispError::Cad);
        }
    }
    if etype == activex_hatch::DXF_NAME {
        if let Some(done) = activex_hatch::put_property(br, handle, prop_upper, val) {
            return done;
        }
    }
    if etype == activex_table::DXF_NAME {
        if let Some(done) = activex_table::put_property(br, handle, prop_upper, val) {
            return done;
        }
    }
    if etype == activex_mleader::DXF_NAME {
        if let Some(done) = activex_mleader::put_property(br, &records, prop_upper, val) {
            return done;
        }
    }
    if etype == activex_polyline::DXF_NAME {
        if let Some(done) = activex_polyline::put_property(br, &records, prop_upper, val) {
            return done;
        }
    }
    if let Some(res) = activex_geom::put_entity_property(&mut records, &etype, prop_upper, val) {
        res?;
        return br.ent_mod(&records).map(|_| Value::Nil).map_err(LispError::Cad);
    }
    if etype == activex_dim::DXF_NAME {
        if let Some(changed) = activex_dim::put_property(br, handle, &records, prop_upper, val) {
            let (code, value) = changed?;
            set_dxf_code(&mut records, code, value);
            return br.ent_mod(&records).map(|_| Value::Nil).map_err(LispError::Cad);
        }
    }

    match prop_upper {
        "LAYER" => {
            let new_layer = match val {
                Value::Str(s) => s.clone(),
                other => other.to_string(),
            };
            set_dxf_code(&mut records, 8, DxfValue::Str(new_layer));
        }
        "COLOR" => {
            let c = val_to_f64(val)?;
            if !c.is_finite() || c.fract() != 0.0 || !(0.0..=256.0).contains(&c) {
                return Err(LispError::Cad(format!(
                    "Color must be an integer from 0 to 256, got {val}"
                )));
            }
            let new_color = c as i64;
            // A true color left in the list would win over the new index.
            records.retain(|(c, _)| *c != 420 && *c != 430);
            set_dxf_code(&mut records, 62, DxfValue::Int(new_color));
        }
        "TRUECOLOR" => {
            let color_handle = match val {
                Value::VlaObject(h) if activex_color::is_color(*h) => *h,
                other => {
                    return Err(LispError::TypeError {
                        expected: "IAcadAcCmColor object",
                        actual: other.to_string(),
                    })
                }
            };
            let state = activex_color::snapshot(color_handle)
                .ok_or_else(|| LispError::Cad("Color object no longer exists".into()))?;
            if state.color_method == activex_color::AC_COLOR_METHOD_BY_RGB {
                let packed = (i64::from(state.red) << 16)
                    | (i64::from(state.green) << 8)
                    | i64::from(state.blue);
                set_dxf_code(&mut records, 62, DxfValue::Int(state.color_index));
                set_dxf_code(&mut records, 420, DxfValue::Int(packed));
                if !state.book_name.is_empty() && !state.color_name.is_empty() {
                    set_dxf_code(
                        &mut records,
                        430,
                        DxfValue::Str(format!("{}${}", state.book_name, state.color_name)),
                    );
                } else {
                    records.retain(|(c, _)| *c != 430);
                }
            } else {
                records.retain(|(c, _)| *c != 420 && *c != 430);
                set_dxf_code(&mut records, 62, DxfValue::Int(state.color_index));
            }
        }
        "LINETYPE" => {
            let lt = match val {
                Value::Str(s) => s.clone(),
                other => other.to_string(),
            };
            set_dxf_code(&mut records, 6, DxfValue::Str(lt));
        }
        "LINETYPESCALE" => {
            let s = val_to_f64(val)?;
            if !s.is_finite() || s <= 0.0 {
                return Err(LispError::Cad("LinetypeScale must be positive".into()));
            }
            set_dxf_code(&mut records, 48, DxfValue::Real(s));
        }
        "LINEWEIGHT" => {
            set_dxf_code(&mut records, 370, DxfValue::Int(val_to_f64(val)? as i64));
        }
        "THICKNESS" => {
            set_dxf_code(&mut records, 39, DxfValue::Real(val_to_f64(val)?));
        }
        "VISIBLE" => {
            set_dxf_code(&mut records, 60, DxfValue::Int(if val_to_bool(val) { 0 } else { 1 }));
        }
        "NORMAL" => {
            set_dxf_code(&mut records, 210, DxfValue::Point(val_to_point(val)?));
        }
        "TEXTSTRING" if matches!(etype.as_str(), "TEXT" | "MTEXT" | "ATTRIB" | "DIMENSION") => {
            let text = match val {
                Value::Str(s) => s.clone(),
                other => other.to_string(),
            };
            set_dxf_code(&mut records, 1, DxfValue::Str(text));
        }
        "HEIGHT" if matches!(etype.as_str(), "TEXT" | "MTEXT" | "ATTRIB") => {
            let h = val_to_f64(val)?;
            if !h.is_finite() || h <= 0.0 {
                return Err(LispError::Cad("Height must be positive".into()));
            }
            set_dxf_code(&mut records, 40, DxfValue::Real(h));
        }
        "ROTATION" if matches!(etype.as_str(), "TEXT" | "MTEXT" | "ATTRIB" | "INSERT") => {
            set_dxf_code(&mut records, 50, DxfValue::Real(val_to_f64(val)?));
        }
        "INSERTIONPOINT" if matches!(etype.as_str(), "TEXT" | "MTEXT" | "ATTRIB" | "INSERT") => {
            set_dxf_code(&mut records, 10, DxfValue::Point(val_to_point(val)?));
        }
        "TAGSTRING" if etype == "ATTRIB" => {
            set_dxf_code(&mut records, 2, DxfValue::Str(val_to_string(val)));
        }
        "STYLENAME" if matches!(etype.as_str(), "TEXT" | "MTEXT" | "ATTRIB") => {
            let style = val_to_string(val);
            if br.tbl_search("STYLE", &style).is_none() {
                return Err(LispError::Cad(format!("Text style '{}' not found", style)));
            }
            set_dxf_code(&mut records, 7, DxfValue::Str(style));
        }
        "SCALEFACTOR" if matches!(etype.as_str(), "TEXT" | "ATTRIB") => {
            let s = val_to_f64(val)?;
            if !s.is_finite() || s <= 0.0 {
                return Err(LispError::Cad("ScaleFactor must be positive".into()));
            }
            set_dxf_code(&mut records, 41, DxfValue::Real(s));
        }
        "OBLIQUEANGLE" if matches!(etype.as_str(), "TEXT" | "ATTRIB") => {
            set_dxf_code(&mut records, 51, DxfValue::Real(val_to_f64(val)?));
        }
        "ALIGNMENT" if matches!(etype.as_str(), "TEXT" | "ATTRIB") => {
            let n = val_to_f64(val)? as i64;
            let (h, v) = match n {
                0..=5 => (n, 0),
                6..=8 => (n - 6, 3),
                9..=11 => (n - 9, 2),
                12..=14 => (n - 12, 1),
                _ => return Err(LispError::Cad(format!("Alignment must be 0 to 14, not {}", n))),
            };
            // Left text has no alignment point yet: it starts where the text is.
            if text_alignment(&records, &etype) == 0 {
                let at = dxf_pt(&records, 10).unwrap_or([0.0, 0.0, 0.0]);
                set_dxf_code(&mut records, 11, DxfValue::Point(at));
            }
            set_dxf_code(&mut records, 72, DxfValue::Int(h));
            set_dxf_code(&mut records, vertical_code(&etype), DxfValue::Int(v));
        }
        "TEXTALIGNMENTPOINT" if matches!(etype.as_str(), "TEXT" | "ATTRIB") => {
            if text_alignment(&records, &etype) == 0 {
                return Err(LispError::Cad(
                    "TextAlignmentPoint does not apply to left-aligned text; use InsertionPoint".into(),
                ));
            }
            set_dxf_code(&mut records, 11, DxfValue::Point(val_to_point(val)?));
        }
        "ATTACHMENTPOINT" if etype == "MTEXT" => {
            let n = val_to_f64(val)? as i64;
            if !(1..=9).contains(&n) {
                return Err(LispError::Cad(format!("AttachmentPoint must be 1 to 9, not {}", n)));
            }
            set_dxf_code(&mut records, 71, DxfValue::Int(n));
        }
        "WIDTH" if etype == "MTEXT" => {
            set_dxf_code(&mut records, 41, DxfValue::Real(val_to_f64(val)?));
        }
        "STARTPOINT" if etype == "LINE" => {
            set_dxf_code(&mut records, 10, DxfValue::Point(val_to_point(val)?));
        }
        "ENDPOINT" if etype == "LINE" => {
            set_dxf_code(&mut records, 11, DxfValue::Point(val_to_point(val)?));
        }
        "CENTER" if matches!(etype.as_str(), "CIRCLE" | "ARC" | "ELLIPSE") => {
            set_dxf_code(&mut records, 10, DxfValue::Point(val_to_point(val)?));
        }        "MAJORRADIUS" if etype == "ELLIPSE" => {
            let wanted = val_to_f64(val)?.max(1e-9);
            let major = dxf_pt(&records, 11).unwrap_or([1.0, 0.0, 0.0]);
            let had = ellipse_major_len(&records).max(1e-9);
            set_dxf_code(
                &mut records,
                11,
                DxfValue::Point([
                    major[0] * wanted / had,
                    major[1] * wanted / had,
                    major[2] * wanted / had,
                ]),
            );
        }
        "MINORRADIUS" if etype == "ELLIPSE" => {
            let minor = val_to_f64(val)?.max(0.0);
            let major = ellipse_major_len(&records);
            if major < 1e-9 {
                return Err(LispError::Cad(
                    "MinorRadius needs a non-zero MajorRadius".into(),
                ));
            }
            set_dxf_code(&mut records, 40, DxfValue::Real((minor / major).clamp(0.0, 1.0)));
        }
        "BASEPOINT" if matches!(etype.as_str(), "RAY" | "XLINE") => {
            set_dxf_code(&mut records, 10, DxfValue::Point(val_to_point(val)?));
        }
        "ORIGIN" if etype == "IMAGE" => {
            set_dxf_code(&mut records, 10, DxfValue::Point(val_to_point(val)?));
        }
        "INSERTIONPOINT" if matches!(etype.as_str(), "SHAPE" | "TOLERANCE") => {
            set_dxf_code(&mut records, 10, DxfValue::Point(val_to_point(val)?));
        }
        "COLUMNSPACING" if etype == "INSERT" => {
            set_dxf_code(&mut records, 44, DxfValue::Real(val_to_f64(val)?));
        }
        "ROWSPACING" if etype == "INSERT" => {
            set_dxf_code(&mut records, 45, DxfValue::Real(val_to_f64(val)?));
        }
        "RADIUS" if matches!(etype.as_str(), "CIRCLE" | "ARC") => {
            let r = val_to_f64(val)?;
            if !r.is_finite() || r <= 0.0 {
                return Err(LispError::Cad("Radius must be positive".into()));
            }
            set_dxf_code(&mut records, 40, DxfValue::Real(r));
        }
        "DIAMETER" if etype == "CIRCLE" => {
            let d = val_to_f64(val)?;
            if !d.is_finite() || d <= 0.0 {
                return Err(LispError::Cad("Diameter must be positive".into()));
            }
            set_dxf_code(&mut records, 40, DxfValue::Real(d * 0.5));
        }
        "STARTANGLE" if etype == "ARC" => {
            set_dxf_code(&mut records, 50, DxfValue::Real(val_to_f64(val)?));
        }
        "ENDANGLE" if etype == "ARC" => {
            set_dxf_code(&mut records, 51, DxfValue::Real(val_to_f64(val)?));
        }
        "CLOSED" if matches!(etype.as_str(), "LWPOLYLINE" | "POLYLINE") => {
            let flags = dxf_i64(&records, 70).unwrap_or(0);
            let new_flags = if val_to_bool(val) { flags | 1 } else { flags & !1 };
            set_dxf_code(&mut records, 70, DxfValue::Int(new_flags));
        }
        "ELEVATION" if etype == "LWPOLYLINE" => {
            set_dxf_code(&mut records, 38, DxfValue::Real(val_to_f64(val)?));
        }
        "XSCALEFACTOR" if etype == "INSERT" => {
            set_dxf_code(&mut records, 41, DxfValue::Real(val_to_f64(val)?));
        }
        "YSCALEFACTOR" if etype == "INSERT" => {
            set_dxf_code(&mut records, 42, DxfValue::Real(val_to_f64(val)?));
        }
        "ZSCALEFACTOR" if etype == "INSERT" => {
            set_dxf_code(&mut records, 43, DxfValue::Real(val_to_f64(val)?));
        }
        "COORDINATES" if matches!(etype.as_str(), "3DFACE" | "SOLID" | "TRACE") => {
            let points = val_to_points(val)?;
            if points.len() != 4 {
                return Err(LispError::Cad(format!(
                    "Coordinates of {} needs 4 points, not {}",
                    etype,
                    points.len()
                )));
            }
            for (index, code) in [10, 11, 12, 13].into_iter().enumerate() {
                set_dxf_code(&mut records, code, DxfValue::Point(points[index]));
            }
        }
        "COORDINATES" if etype == "LEADER" => {
            let points = val_to_points(val)?;
            records.retain(|(code, _)| *code != 10);
            for point in points {
                records.push((10, DxfValue::Point(point)));
            }
        }
        _ => {
            return Err(LispError::Cad(format!(
                "ActiveX property '{}' is not writable on {}",
                prop_upper, obj_name
            )));
        }
    }

    br.ent_mod(&records).map_err(LispError::Cad)?;
    Ok(Value::Nil)
}

/// Methods of the `SummaryInfo` object: the custom drawing properties. A key matches trimmed and
/// ignoring case, as the host compares names.
/// The standard drawing properties DWGPROPS edits (not `LASTSAVEDBY`).
fn summary_writable(br: &dyn CadBridge, prop_upper: &str) -> bool {
    prop_upper != "LASTSAVEDBY" && br.drawing_property(prop_upper).is_some()
}

fn invoke_summary_method(
    br: &mut dyn CadBridge,
    method_upper: &str,
    extra: &[Value],
    env_rc: &mut Rc<RefCell<Env>>,
) -> Result<Value, LispError> {
    let count = |n: usize, expected: &'static str| {
        if extra.len() == n {
            Ok(())
        } else {
            Err(LispError::WrongArgCount { expected, actual: extra.len() })
        }
    };
    let text = |v: &Value| match v {
        Value::Str(s) => Ok(s.clone()),
        other => Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
    };
    let symbol = |v: &Value| match v {
        Value::Sym(s) => Ok(s.clone()),
        other => Err(LispError::TypeError { expected: "output variable symbol", actual: other.to_string() }),
    };
    let props = br.custom_properties();
    let find = |key: &str| {
        let key = key.trim().to_lowercase();
        props.iter().position(|(n, _)| n.trim().to_lowercase() == key)
    };
    let at = |v: &Value| match v {
        Value::Int(i) => usize::try_from(*i)
            .ok()
            .filter(|i| *i < props.len())
            .ok_or_else(|| LispError::Cad(format!("Custom property index {} out of range", i))),
        other => Err(LispError::TypeError { expected: "integer index", actual: other.to_string() }),
    };
    let missing = |key: &str| LispError::Cad(format!("Custom property '{}' not found", key));
    match method_upper {
        "NUMCUSTOMINFO" => {
            count(0, "0")?;
            Ok(Value::Int(props.len() as i64))
        }
        "GETCUSTOMBYKEY" => {
            count(2, "2 (key 'value)")?;
            let key = text(&extra[0])?;
            let out = symbol(&extra[1])?;
            let i = find(&key).ok_or_else(|| missing(&key))?;
            Env::setq(env_rc, out, Value::Str(props[i].1.clone()));
            Ok(Value::Nil)
        }
        "GETCUSTOMBYINDEX" => {
            count(3, "3 (index 'key 'value)")?;
            let i = at(&extra[0])?;
            let (key, value) = (symbol(&extra[1])?, symbol(&extra[2])?);
            Env::setq(env_rc, key, Value::Str(props[i].0.clone()));
            Env::setq(env_rc, value, Value::Str(props[i].1.clone()));
            Ok(Value::Nil)
        }
        "SETCUSTOMBYKEY" => {
            count(2, "2 (key value)")?;
            let (key, value) = (text(&extra[0])?, text(&extra[1])?);
            let i = find(&key).ok_or_else(|| missing(&key))?;
            br.set_custom_property(&props[i].0, &value).map_err(LispError::Cad)?;
            Ok(Value::Nil)
        }
        "SETCUSTOMBYINDEX" => {
            count(3, "3 (index key value)")?;
            let i = at(&extra[0])?;
            let (key, value) = (text(&extra[1])?, text(&extra[2])?);
            if find(&key) == Some(i) {
                br.set_custom_property(&props[i].0, &value).map_err(LispError::Cad)?;
                return Ok(Value::Nil);
            }
            // A new name renames the property in its place.
            if key.trim().is_empty() || find(&key).is_some() {
                return Err(LispError::Cad(format!("Cannot rename custom property to '{}'", key)));
            }
            let mut list = props.clone();
            list[i] = (key, value);
            br.set_drawing_properties(&[], Some(list)).map_err(LispError::Cad)?;
            Ok(Value::Nil)
        }
        "REMOVECUSTOMBYKEY" | "REMOVECUSTOMBYINDEX" => {
            count(1, "1 (key or index)")?;
            let i = if method_upper == "REMOVECUSTOMBYKEY" {
                let key = text(&extra[0])?;
                find(&key).ok_or_else(|| missing(&key))?
            } else {
                at(&extra[0])?
            };
            let mut list = props.clone();
            list.remove(i);
            br.set_drawing_properties(&[], Some(list)).map_err(LispError::Cad)?;
            Ok(Value::Nil)
        }
        "ADDCUSTOMINFO" => {
            count(2, "2 (key value)")?;
            let (key, value) = (text(&extra[0])?, text(&extra[1])?);
            if key.trim().is_empty() {
                return Err(LispError::Cad("A custom property needs a name".into()));
            }
            if find(&key).is_some() {
                return Err(LispError::Cad(format!("Custom property '{}' already exists", key)));
            }
            br.set_custom_property(&key, &value).map_err(LispError::Cad)?;
            Ok(Value::Nil)
        }
        _ => Err(LispError::Cad(format!(
            "ActiveX method '{}' is not supported on IAcadSummaryInfo",
            method_upper
        ))),
    }
}

pub fn vlax_invoke_method(
    br: &mut dyn CadBridge,
    handle: u64,
    method_upper: &str,
    extra: &[Value],
    env_rc: &mut Rc<RefCell<Env>>,
) -> Result<Value, LispError> {
    let val = vlax_invoke_method_inner(br, handle, method_upper, extra, env_rc)?;
    revive_vla_value(&val);
    Ok(val)
}

fn vlax_invoke_method_inner(
    br: &mut dyn CadBridge,
    handle: u64,
    method_upper: &str,
    extra: &[Value],
    env_rc: &mut Rc<RefCell<Env>>,
) -> Result<Value, LispError> {
    let extra: Vec<Value> = extra.iter().map(crate::variants::com_plain).collect();
    let extra = &extra[..];
    match handle {
        VLA_APP => match method_upper {
            "GETINTERFACEOBJECT" => {
                if extra.len() != 1 {
                    return Err(LispError::WrongArgCount {
                        expected: "1 (prog-id)",
                        actual: extra.len(),
                    });
                }
                let progid = match &extra[0] {
                    Value::Str(s) => s.as_str(),
                    other => {
                        return Err(LispError::TypeError {
                            expected: "string",
                            actual: other.to_string(),
                        })
                    }
                };
                if let Some(request) = activex_http::create_from_progid(progid) {
                    return Ok(Value::VlaObject(request));
                }
                let h = activex_color::create_from_progid(progid)?;
                Ok(Value::VlaObject(h))
            }
            _ => Err(LispError::Cad(format!(
                "ActiveX method '{}' is not supported on IAcadApplication",
                method_upper
            ))),
        },
        VLA_DOC => match method_upper {
            "SAVEAS" => activex_groups::save_as(br, extra),
            "SAVE" => {
                if !extra.is_empty() {
                    return Err(LispError::WrongArgCount {
                        expected: "0",
                        actual: extra.len(),
                    });
                }
                let path = br.document_full_name();
                if path.trim().is_empty() {
                    return Err(LispError::Cad(
                        "Document has no file path; use SaveAs".to_string(),
                    ));
                }
                br.save_document_as(&path).map_err(LispError::Cad)?;
                Ok(Value::Nil)
            }
            "SENDCOMMAND" => {
                if extra.len() != 1 {
                    return Err(LispError::WrongArgCount {
                        expected: "1 (command-string)",
                        actual: extra.len(),
                    });
                }
                let cmd = match &extra[0] {
                    Value::Str(s) => s.as_str(),
                    other => {
                        return Err(LispError::TypeError {
                            expected: "string",
                            actual: other.to_string(),
                        })
                    }
                };
                // A space or a line end is an Enter: the last one runs what stands
                // before it, and one more after it is an empty answer.
                let keys = cmd.replace("\r\n", " ").replace(['\r', '\n'], " ");
                let keys = keys.strip_suffix(' ').unwrap_or(&keys);
                let tokens: Vec<String> = keys.split(' ').map(str::to_owned).collect();
                br.execute_command_args(&tokens).map_err(LispError::Cad)?;
                Ok(Value::Nil)
            }
            "PURGEALL" => {
                if !extra.is_empty() {
                    return Err(LispError::WrongArgCount {
                        expected: "0",
                        actual: extra.len(),
                    });
                }
                br.execute_command("-PURGE A * N").map_err(LispError::Cad)?;
                Ok(Value::Nil)
            }
            "STARTUNDOMARK" => {
                if !extra.is_empty() {
                    return Err(LispError::WrongArgCount {
                        expected: "0",
                        actual: extra.len(),
                    });
                }
                br.start_undo_mark().map_err(LispError::Cad)?;
                Ok(Value::Nil)
            }
            "ENDUNDOMARK" => {
                if !extra.is_empty() {
                    return Err(LispError::WrongArgCount {
                        expected: "0",
                        actual: extra.len(),
                    });
                }
                br.end_undo_mark().map_err(LispError::Cad)?;
                Ok(Value::Nil)
            }
            "REGEN" => {
                if extra.len() > 1 {
                    return Err(LispError::WrongArgCount {
                        expected: "0 or 1 (which-viewports)",
                        actual: extra.len(),
                    });
                }
                if let Some(arg) = extra.first() {
                    match arg {
                        Value::Int(0 | 1) => {}
                        Value::Int(other) => {
                            return Err(LispError::Cad(format!(
                                "Invalid Regen viewport mode: {} (expected 0 or 1)",
                                other
                            )))
                        }
                        other => {
                            return Err(LispError::TypeError {
                                expected: "integer (0 or 1)",
                                actual: other.to_string(),
                            })
                        }
                    }
                }
                br.redraw(None, None).map_err(LispError::Cad)?;
                Ok(Value::Nil)
            }
            "COPYOBJECTS" => activex_layouts::copy_objects(br, extra),
            // The object a handle string (HandleToObject) or an ObjectID (the
            // handle as a number here) names (#5223).
            "HANDLETOOBJECT" | "OBJECTIDTOOBJECT" | "OBJECTIDTOOBJECT32" => {
                if extra.len() != 1 {
                    return Err(LispError::WrongArgCount {
                        expected: "1",
                        actual: extra.len(),
                    });
                }
                let handle = match &extra[0] {
                    Value::Str(text) if method_upper == "HANDLETOOBJECT" => {
                        u64::from_str_radix(text.trim(), 16).ok()
                    }
                    Value::Int(id) if method_upper != "HANDLETOOBJECT" => u64::try_from(*id).ok(),
                    Value::Real(id) if method_upper != "HANDLETOOBJECT" && id.fract() == 0.0 && *id > 0.0 => {
                        Some(*id as u64)
                    }
                    other => {
                        return Err(LispError::TypeError {
                            expected: if method_upper == "HANDLETOOBJECT" { "handle string" } else { "object id" },
                            actual: other.to_string(),
                        })
                    }
                };
                match handle.filter(|h| *h != 0 && br.ent_get(*h, None).is_ok()) {
                    Some(h) => {
                        mark_vla_alive(h);
                        Ok(Value::VlaObject(h))
                    }
                    None => Err(LispError::Cad("Unknown handle".to_string())),
                }
            }
            _ => Err(LispError::Cad(format!(
                "ActiveX method '{}' is not supported on IAcadDocument",
                method_upper
            ))),
        },
        VLA_SUMMARY => invoke_summary_method(br, method_upper, extra, env_rc),
        VLA_UTILITY => activex_utility::invoke(br, method_upper, extra, env_rc),
        VLA_MODELSPACE | VLA_PAPERSPACE => invoke_space_method(br, handle, method_upper, extra),
        VLA_LAYERS => match method_upper {
            "ITEM" => {
                if extra.len() != 1 {
                    return Err(LispError::WrongArgCount {
                        expected: "1 (index or name)",
                        actual: extra.len(),
                    });
                }
                let names = collect_table_names(br, "LAYER");
                match &extra[0] {
                    Value::Int(i) => {
                        let name = usize::try_from(*i)
                            .ok()
                            .and_then(|idx| names.get(idx))
                            .ok_or_else(|| LispError::Cad(format!("Layer index {} out of range", i)))?;
                        Ok(Value::VlaObject(intern_table_item(TableItemKind::Layer, name)))
                    }
                    Value::Str(s) => {
                        let found = names
                            .iter()
                            .find(|n| n.eq_ignore_ascii_case(s))
                            .ok_or_else(|| LispError::Cad(format!("Layer '{}' not found", s)))?;
                        Ok(Value::VlaObject(intern_table_item(TableItemKind::Layer, found)))
                    }
                    other => Err(LispError::TypeError {
                        expected: "integer index or layer name string",
                        actual: other.to_string(),
                    }),
                }
            }
            "ADD" => {
                if extra.len() != 1 {
                    return Err(LispError::WrongArgCount {
                        expected: "1 (layer name)",
                        actual: extra.len(),
                    });
                }
                let name = match &extra[0] {
                    Value::Str(s) => s.clone(),
                    other => {
                        return Err(LispError::TypeError {
                            expected: "string",
                            actual: other.to_string(),
                        })
                    }
                };
                br.add_layer_entry(&name).map_err(LispError::Cad)?;
                Ok(Value::VlaObject(intern_table_item(TableItemKind::Layer, &name)))
            }
            _ => Err(LispError::Cad(format!(
                "ActiveX method '{}' is not supported on IAcadLayers",
                method_upper
            ))),
        },
        VLA_LINETYPES => match method_upper {
            "ITEM" => activex_items::linetype_item(br, extra),
            "LOAD" => match extra {
                [Value::Str(name), Value::Str(file)] => {
                    br.load_linetype(name, file).map_err(LispError::Cad)?;
                    Ok(Value::Nil)
                }
                [_, _] => Err(LispError::TypeError {
                    expected: "linetype name and file name strings",
                    actual: format!("{} {}", extra[0], extra[1]),
                }),
                _ => Err(LispError::WrongArgCount {
                    expected: "2 (linetype name, file name)",
                    actual: extra.len(),
                }),
            },
            _ => Err(LispError::Cad(format!(
                "ActiveX method '{}' is not supported on IAcadLineTypes",
                method_upper
            ))),
        },
        VLA_TEXTSTYLES => match method_upper {
            "ITEM" => {
                if extra.len() != 1 {
                    return Err(LispError::WrongArgCount {
                        expected: "1 (index or name)",
                        actual: extra.len(),
                    });
                }
                let names = collect_table_names(br, "STYLE");
                match &extra[0] {
                    Value::Int(i) => {
                        let name = usize::try_from(*i)
                            .ok()
                            .and_then(|idx| names.get(idx))
                            .ok_or_else(|| {
                                LispError::Cad(format!("TextStyle index {} out of range", i))
                            })?;
                        Ok(Value::VlaObject(intern_table_item(
                            TableItemKind::TextStyle,
                            name,
                        )))
                    }
                    Value::Str(s) => {
                        let found = names
                            .iter()
                            .find(|n| n.eq_ignore_ascii_case(s))
                            .ok_or_else(|| {
                                LispError::Cad(format!("TextStyle '{}' not found", s))
                            })?;
                        Ok(Value::VlaObject(intern_table_item(
                            TableItemKind::TextStyle,
                            found,
                        )))
                    }
                    other => Err(LispError::TypeError {
                        expected: "integer index or text style name string",
                        actual: other.to_string(),
                    }),
                }
            }
            _ => Err(LispError::Cad(format!(
                "ActiveX method '{}' is not supported on IAcadTextStyles",
                method_upper
            ))),
        },
        VLA_BLOCKS => match method_upper {
            "ITEM" => {
                if extra.len() != 1 {
                    return Err(LispError::WrongArgCount {
                        expected: "1 (index or name)",
                        actual: extra.len(),
                    });
                }
                let names = collect_table_names(br, "BLOCK");
                match &extra[0] {
                    Value::Int(i) => {
                        let name = usize::try_from(*i)
                            .ok()
                            .and_then(|idx| names.get(idx))
                            .ok_or_else(|| LispError::Cad(format!("Block index {} out of range", i)))?;
                        Ok(Value::VlaObject(intern_table_item(TableItemKind::Block, name)))
                    }
                    Value::Str(s) => {
                        let found = names
                            .iter()
                            .find(|n| n.eq_ignore_ascii_case(s))
                            .ok_or_else(|| LispError::Cad(format!("Block '{}' not found", s)))?;
                        Ok(Value::VlaObject(intern_table_item(TableItemKind::Block, found)))
                    }
                    other => Err(LispError::TypeError {
                        expected: "integer index or block name string",
                        actual: other.to_string(),
                    }),
                }
            }
            "ADD" => activex_block::add(br, extra),
            _ => Err(LispError::Cad(format!(
                "ActiveX method '{}' is not supported on IAcadBlocks",
                method_upper
            ))),
        },
        VLA_LAYOUTS => match method_upper {
            "ITEM" => {
                if extra.len() != 1 {
                    return Err(LispError::WrongArgCount {
                        expected: "1 (index or name)",
                        actual: extra.len(),
                    });
                }
                let names = all_layout_names(br);
                let found = match &extra[0] {
                    Value::Int(i) => usize::try_from(*i).ok().and_then(|i| names.get(i)),
                    Value::Str(s) => names.iter().find(|n| n.eq_ignore_ascii_case(s)),
                    other => {
                        return Err(LispError::TypeError {
                            expected: "integer index or layout name string",
                            actual: other.to_string(),
                        })
                    }
                };
                let name = found.ok_or_else(|| LispError::Cad(format!("Layout {} not found", extra[0])))?;
                Ok(Value::VlaObject(intern_table_item(TableItemKind::Layout, name)))
            }
            "ADD" => activex_layouts::add(br, extra),
            _ => Err(LispError::Cad(format!(
                "ActiveX method '{}' is not supported on IAcadLayouts",
                method_upper
            ))),
        },
        VLA_GROUPS => activex_groups::collection_method(br, method_upper, extra),
        _ => {
            if activex_color::is_color(handle) {
                return activex_color::invoke(br, handle, method_upper, extra);
            }
            if activex_http::is_request(handle) {
                return activex_http::invoke(handle, method_upper, extra);
            }
            if let Some(item) = lookup_table_item(handle) {
                if matches!(item.kind, TableItemKind::Block) {
                    return activex_block::invoke(br, handle, &item, method_upper, extra);
                }
                if item.kind == TableItemKind::Layout && method_upper == "COPYFROM" {
                    return activex_layouts::copy_from(br, &item.name, extra);
                }
                if item.kind == TableItemKind::Layout && activex_layouts::is_plot_method(method_upper) {
                    return activex_layouts::plot_method(br, &item.name, method_upper, extra, env_rc);
                }
                if matches!(item.kind, TableItemKind::Group) {
                    return activex_groups::invoke(br, &item.name, method_upper, extra);
                }
            }
            if is_synthetic_vla_handle(handle) {
                return Err(LispError::Cad(format!(
                    "ActiveX method '{}' is not supported on {}",
                    method_upper,
                    object_label(br, handle)
                )));
            }
            invoke_entity_method(br, handle, method_upper, extra, env_rc)
        }
    }
}

pub(crate) fn invoke_space_method(
    br: &mut dyn CadBridge,
    space_handle: u64,
    method_upper: &str,
    extra: &[Value],
) -> Result<Value, LispError> {
    if let Some(done) = activex_geom::invoke_space_method(br, method_upper, extra) {
        return done;
    }
    match method_upper {
        "ITEM" => {
            if extra.len() != 1 {
                return Err(LispError::WrongArgCount {
                    expected: "1 (index)",
                    actual: extra.len(),
                });
            }
            let idx = collection_index(&extra[0])?;
            let handles = collect_entity_handles(br);
            let h = handles
                .get(idx)
                .copied()
                .ok_or_else(|| LispError::Cad(format!("Collection index {} out of range", idx)))?;
            Ok(Value::VlaObject(h))
        }
        "ADDLINE" => {
            if extra.len() != 2 {
                return Err(LispError::WrongArgCount {
                    expected: "2 (start-pt end-pt)",
                    actual: extra.len(),
                });
            }
            let p1 = val_to_point(&extra[0])?;
            let p2 = val_to_point(&extra[1])?;
            let h = br
                .ent_make(&[
                    (0, DxfValue::Str("LINE".into())),
                    (10, DxfValue::Point(p1)),
                    (11, DxfValue::Point(p2)),
                ])
                .map_err(LispError::Cad)?;
            Ok(Value::VlaObject(h))
        }
        "ADDTABLE" => activex_table::add_table(br, extra),
        "ADDHATCH" => activex_hatch::add_hatch(br, extra),
        "ADDDIMALIGNED" => activex_dim::add_dimension(br, extra, false),
        "ADDDIMARC" => activex_dim::add_dim_arc(br, extra),
        "ADDDIMROTATED" => activex_dim::add_dimension(br, extra, true),
        "ADDCIRCLE" => {
            if extra.len() != 2 {
                return Err(LispError::WrongArgCount {
                    expected: "2 (center radius)",
                    actual: extra.len(),
                });
            }
            let c = val_to_point(&extra[0])?;
            let r = val_to_f64(&extra[1])?;
            if !r.is_finite() || r <= 0.0 {
                return Err(LispError::Cad(format!("Invalid radius: {}", r)));
            }
            let h = br
                .ent_make(&[
                    (0, DxfValue::Str("CIRCLE".into())),
                    (10, DxfValue::Point(c)),
                    (40, DxfValue::Real(r)),
                ])
                .map_err(LispError::Cad)?;
            Ok(Value::VlaObject(h))
        }
        "ADDARC" => {
            if extra.len() != 4 {
                return Err(LispError::WrongArgCount {
                    expected: "4 (center radius start-angle end-angle)",
                    actual: extra.len(),
                });
            }
            let c = val_to_point(&extra[0])?;
            let r = val_to_f64(&extra[1])?;
            if !r.is_finite() || r <= 0.0 {
                return Err(LispError::Cad(format!("Invalid radius: {}", r)));
            }
            let sa = val_to_f64(&extra[2])?;
            let ea = val_to_f64(&extra[3])?;
            let h = br
                .ent_make(&[
                    (0, DxfValue::Str("ARC".into())),
                    (10, DxfValue::Point(c)),
                    (40, DxfValue::Real(r)),
                    (50, DxfValue::Real(sa)),
                    (51, DxfValue::Real(ea)),
                ])
                .map_err(LispError::Cad)?;
            Ok(Value::VlaObject(h))
        }
        "ADDTEXT" => {
            if extra.len() != 3 {
                return Err(LispError::WrongArgCount {
                    expected: "3 (text-string insertion-point height)",
                    actual: extra.len(),
                });
            }
            let txt = match &extra[0] {
                Value::Str(s) => s.clone(),
                other => {
                    return Err(LispError::TypeError {
                        expected: "string",
                        actual: other.to_string(),
                    })
                }
            };
            let pt = val_to_point(&extra[1])?;
            let height = val_to_f64(&extra[2])?;
            if !height.is_finite() || height <= 0.0 {
                return Err(LispError::Cad(format!("Invalid text height: {}", height)));
            }
            let h = br
                .ent_make(&[
                    (0, DxfValue::Str("TEXT".into())),
                    (1, DxfValue::Str(txt)),
                    (10, DxfValue::Point(pt)),
                    (40, DxfValue::Real(height)),
                    (50, DxfValue::Real(0.0)),
                ])
                .map_err(LispError::Cad)?;
            Ok(Value::VlaObject(h))
        }
        "ADDMTEXT" => {
            if extra.len() != 3 {
                return Err(LispError::WrongArgCount {
                    expected: "3 (insertion-point width text-string)",
                    actual: extra.len(),
                });
            }
            let pt = val_to_point(&extra[0])?;
            let width = val_to_f64(&extra[1])?;
            if !width.is_finite() || width < 0.0 {
                return Err(LispError::Cad(format!("Invalid MText width: {}", width)));
            }
            let txt = match &extra[2] {
                Value::Str(s) => s.clone(),
                other => {
                    return Err(LispError::TypeError {
                        expected: "string",
                        actual: other.to_string(),
                    })
                }
            };
            let h = br
                .ent_make(&[
                    (0, DxfValue::Str("MTEXT".into())),
                    (1, DxfValue::Str(txt)),
                    (10, DxfValue::Point(pt)),
                    (40, DxfValue::Real(2.5)),
                    (41, DxfValue::Real(width)),
                    (50, DxfValue::Real(0.0)),
                ])
                .map_err(LispError::Cad)?;
            Ok(Value::VlaObject(h))
        }
        "ADDPOINT" => {
            if extra.len() != 1 {
                return Err(LispError::WrongArgCount {
                    expected: "1 (point)",
                    actual: extra.len(),
                });
            }
            let pt = val_to_point(&extra[0])?;
            let h = br
                .ent_make(&[
                    (0, DxfValue::Str("POINT".into())),
                    (10, DxfValue::Point(pt)),
                ])
                .map_err(LispError::Cad)?;
            Ok(Value::VlaObject(h))
        }
        "ADDLIGHTWEIGHTPOLYLINE" => {
            if extra.len() != 1 {
                return Err(LispError::WrongArgCount {
                    expected: "1 (2D-vertex-list)",
                    actual: extra.len(),
                });
            }
            let nums = extra[0].to_vec().ok_or_else(|| LispError::TypeError {
                expected: "coordinate list",
                actual: extra[0].to_string(),
            })?;
            if nums.len() < 4 || nums.len() % 2 != 0 {
                return Err(LispError::Cad(
                    "AddLightWeightPolyline requires an even list of at least 4 coordinates (x0 y0 x1 y1 ...)".into(),
                ));
            }
            let mut elist = vec![
                (0, DxfValue::Str("LWPOLYLINE".into())),
                (70, DxfValue::Int(0)),
                (38, DxfValue::Real(0.0)),
            ];
            for chunk in nums.chunks(2) {
                let x = val_to_f64(&chunk[0])?;
                let y = val_to_f64(&chunk[1])?;
                elist.push((10, DxfValue::Point([x, y, 0.0])));
            }
            let h = br.ent_make(&elist).map_err(LispError::Cad)?;
            Ok(Value::VlaObject(h))
        }
        "INSERTBLOCK" => {
            if extra.len() < 2 || extra.len() > 6 {
                return Err(LispError::WrongArgCount {
                    expected: "2 to 6 (pt name [sx sy sz rot])",
                    actual: extra.len(),
                });
            }
            let pt = val_to_point(&extra[0])?;
            let name = match &extra[1] {
                Value::Str(s) => s.clone(),
                other => {
                    return Err(LispError::TypeError {
                        expected: "string",
                        actual: other.to_string(),
                    })
                }
            };
            let sx = extra.get(2).map(val_to_f64).transpose()?.unwrap_or(1.0);
            let sy = extra.get(3).map(val_to_f64).transpose()?.unwrap_or(1.0);
            let sz = extra.get(4).map(val_to_f64).transpose()?.unwrap_or(1.0);
            for s in [sx, sy, sz] {
                if !s.is_finite() || s == 0.0 {
                    return Err(LispError::Cad(format!("Invalid scale factor: {}", s)));
                }
            }
            let rot = extra.get(5).map(val_to_f64).transpose()?.unwrap_or(0.0);
            let h = br
                .ent_make(&[
                    (0, DxfValue::Str("INSERT".into())),
                    (2, DxfValue::Str(name)),
                    (10, DxfValue::Point(pt)),
                    (41, DxfValue::Real(sx)),
                    (42, DxfValue::Real(sy)),
                    (43, DxfValue::Real(sz)),
                    (50, DxfValue::Real(rot)),
                ])
                .map_err(LispError::Cad)?;
            Ok(Value::VlaObject(h))
        }
        _ => Err(LispError::Cad(format!(
            "ActiveX method '{}' is not supported on {}",
            method_upper,
            object_label(br, space_handle)
        ))),
    }
}

fn invoke_entity_method(
    br: &mut dyn CadBridge,
    handle: u64,
    method_upper: &str,
    extra: &[Value],
    env_rc: &mut Rc<RefCell<Env>>,
) -> Result<Value, LispError> {
    let records = br.ent_get(handle, None).map_err(LispError::Cad)?;
    let etype = dxf_str(&records, 0).unwrap_or("").to_ascii_uppercase();
    let obj_name = if etype == "POLYLINE" && (dxf_i64(&records, 70).unwrap_or(0) & 8 != 0) {
        "AcDb3dPolyline".to_string()
    } else if etype == "INSERT"
        && (dxf_i64(&records, 70).unwrap_or(0) > 1 || dxf_i64(&records, 71).unwrap_or(0) > 1)
    {
        "AcDbMInsertBlock".to_string()
    } else {
        dxf_type_to_object_name(&etype)
    };
    if etype == activex_surface::DXF_NAME {
        if let Some(done) = activex_surface::invoke(br, handle, method_upper, extra) {
            return done;
        }
    }
    if etype == activex_hatch::DXF_NAME {
        if let Some(done) = activex_hatch::invoke(br, handle, method_upper, extra) {
            return done;
        }
    }
    if etype == activex_table::DXF_NAME {
        if let Some(done) = activex_table::invoke(br, handle, method_upper, extra, env_rc) {
            return done;
        }
    }
    if etype == activex_mleader::DXF_NAME {
        if let Some(done) = activex_mleader::invoke(br, &records, method_upper, extra) {
            return done;
        }
    }
    if etype == activex_polyline::DXF_NAME {
        if let Some(done) = activex_polyline::invoke(br, &records, method_upper, extra, env_rc) {
            return done;
        }
    }
    if let Some(done) =
        activex_geom::invoke_entity_method(br, handle, &records, &etype, method_upper, extra)
    {
        return done;
    }

    match method_upper {
        "DELETE" | "ERASE" => {
            if !extra.is_empty() {
                return Err(LispError::WrongArgCount {
                    expected: "0",
                    actual: extra.len(),
                });
            }
            br.ent_del(handle).map_err(LispError::Cad)?;
            Ok(Value::Nil)
        }
        "GETDYNAMICBLOCKPROPERTIES" if etype == "INSERT" => {
            if !extra.is_empty() {
                return Err(LispError::WrongArgCount {
                    expected: "0",
                    actual: extra.len(),
                });
            }
            activex_dynamic::properties(br, handle)
        }
        "GETEXTENSIONDICTIONARY" => {
            activex_dynamic::dictionary(br.extension_dictionary(handle), extra)
        }
        "GETATTRIBUTES" if etype == "INSERT" => {
            if !extra.is_empty() {
                return Err(LispError::WrongArgCount {
                    expected: "0",
                    actual: extra.len(),
                });
            }
            Ok(Value::from_slice(&insert_attributes(br, handle)))
        }
        "UPDATE" => {
            if !extra.is_empty() {
                return Err(LispError::WrongArgCount {
                    expected: "0",
                    actual: extra.len(),
                });
            }
            let _ = br.redraw(Some(handle), None);
            Ok(Value::Nil)
        }
        "HIGHLIGHT" => {
            if extra.len() != 1 {
                return Err(LispError::WrongArgCount {
                    expected: "1 (highlight-flag)",
                    actual: extra.len(),
                });
            }
            match &extra[0] {
                Value::Sym(s)
                    if s.as_str().eq_ignore_ascii_case(":VLAX-TRUE")
                        || s.as_str().eq_ignore_ascii_case(":VLAX-FALSE") => {}
                Value::T | Value::Nil | Value::Int(_) => {}
                other => {
                    return Err(LispError::TypeError {
                        expected: "boolean (:vlax-true or :vlax-false)",
                        actual: other.to_string(),
                    })
                }
            }
            let _ = br.redraw(Some(handle), None);
            Ok(Value::Nil)
        }
        "COPY" => {
            if !extra.is_empty() {
                return Err(LispError::WrongArgCount {
                    expected: "0",
                    actual: extra.len(),
                });
            }
            copy_entity(br, handle, &etype, &|_, records| records)
        }
        "MOVE" => {
            if extra.len() != 2 {
                return Err(LispError::WrongArgCount {
                    expected: "2 (from-pt to-pt)",
                    actual: extra.len(),
                });
            }
            let p1 = val_to_point(&extra[0])?;
            let p2 = val_to_point(&extra[1])?;
            let dx = p2[0] - p1[0];
            let dy = p2[1] - p1[1];
            let dz = p2[2] - p1[2];
            let mut moved = records;
            let mut has_elev = false;
            for (code, val) in &mut moved {
                if matches!(*code, 10 | 11 | 12 | 13 | 14 | 15) {
                    if let DxfValue::Point(pt) = val {
                        *pt = map_point_group(&etype, *code, *pt, |p| {
                            [p[0] + dx, p[1] + dy, p[2] + dz]
                        });
                    }
                } else if *code == 38 && etype == "LWPOLYLINE" {
                    match val {
                        DxfValue::Real(elev) => {
                            *elev += dz;
                            has_elev = true;
                        }
                        DxfValue::Int(elev) => {
                            *val = DxfValue::Real(*elev as f64 + dz);
                            has_elev = true;
                        }
                        _ => {}
                    }
                }
            }
            if etype == "LWPOLYLINE" && !has_elev && dz.abs() > 1e-12 {
                set_dxf_code(&mut moved, 38, DxfValue::Real(dz));
            }
            br.ent_mod(&moved).map_err(LispError::Cad)?;
            for child in sub_entities(br, handle, &etype) {
                invoke_entity_method(br, child, method_upper, extra, env_rc)?;
            }
            Ok(Value::Nil)
        }
        "ROTATE" => {
            if extra.len() != 2 {
                return Err(LispError::WrongArgCount {
                    expected: "2 (base-pt angle-rad)",
                    actual: extra.len(),
                });
            }
            let base = val_to_point(&extra[0])?;
            let ang = val_to_f64(&extra[1])?;
            let (s, c) = ang.sin_cos();
            let mut rotated = records;
            let mut has_rot50 = false;
            for (code, val) in &mut rotated {
                if matches!(*code, 10 | 11 | 12 | 13 | 14 | 15) {
                    if let DxfValue::Point(pt) = val {
                        *pt = map_point_group(&etype, *code, *pt, |p| {
                            let rx = p[0] - base[0];
                            let ry = p[1] - base[1];
                            [base[0] + rx * c - ry * s, base[1] + rx * s + ry * c, p[2]]
                        });
                    }
                } else if *code == 50 || (*code == 51 && etype == "ARC") {
                    if let DxfValue::Real(a) = val {
                        *a = (*a + ang).rem_euclid(TAU);
                        if *code == 50 {
                            has_rot50 = true;
                        }
                    }
                }
            }
            if !has_rot50 && matches!(etype.as_str(), "TEXT" | "MTEXT" | "INSERT" | "ATTDEF" | "ATTRIB") {
                let new_rot = ang.rem_euclid(TAU);
                if new_rot > 1e-12 {
                    set_dxf_code(&mut rotated, 50, DxfValue::Real(new_rot));
                }
            }
            br.ent_mod(&rotated).map_err(LispError::Cad)?;
            for child in sub_entities(br, handle, &etype) {
                invoke_entity_method(br, child, method_upper, extra, env_rc)?;
            }
            Ok(Value::Nil)
        }
        "SCALEENTITY" => {
            if extra.len() != 2 {
                return Err(LispError::WrongArgCount {
                    expected: "2 (base-pt scale-factor)",
                    actual: extra.len(),
                });
            }
            let base = val_to_point(&extra[0])?;
            let sf = val_to_f64(&extra[1])?;
            if !sf.is_finite() || sf <= 0.0 {
                return Err(LispError::Cad(format!("Invalid scale factor: {}", sf)));
            }
            let mut scaled = records;
            for (code, val) in &mut scaled {
                if matches!(*code, 10 | 11 | 12 | 13 | 14 | 15) {
                    if let DxfValue::Point(pt) = val {
                        *pt = map_point_group(&etype, *code, *pt, |p| {
                            std::array::from_fn(|i| base[i] + (p[i] - base[i]) * sf)
                        });
                    }
                } else if *code == 40
                    && matches!(etype.as_str(), "CIRCLE" | "ARC" | "TEXT" | "MTEXT" | "ATTDEF" | "ATTRIB")
                {
                    if let DxfValue::Real(r) = val {
                        *r *= sf.abs();
                    }
                } else if (matches!(*code, 41 | 42 | 43) && etype == "INSERT")
                    || (matches!(*code, 40 | 41) && matches!(etype.as_str(), "POLYLINE" | "VERTEX"))
                {
                    if let DxfValue::Real(r) = val {
                        *r *= sf;
                    }
                }
            }
            crate::activex_attdef::scale_width(&mut scaled, &etype, sf.abs());
            br.ent_mod(&scaled).map_err(LispError::Cad)?;
            for child in sub_entities(br, handle, &etype) {
                invoke_entity_method(br, child, method_upper, extra, env_rc)?;
            }
            Ok(Value::Nil)
        }
        "MIRROR" => {
            if extra.len() != 2 {
                return Err(LispError::WrongArgCount {
                    expected: "2 (pt1 pt2)",
                    actual: extra.len(),
                });
            }
            let p1 = val_to_point(&extra[0])?;
            let p2 = val_to_point(&extra[1])?;
            let dx = p2[0] - p1[0];
            let dy = p2[1] - p1[1];
            let len_sq = dx * dx + dy * dy;
            if len_sq <= 1e-18 {
                return Err(LispError::Cad("Mirror axis points must be distinct".into()));
            }
            let axis_ang = dy.atan2(dx);
            let reflect_pt = |pt: [f64; 3]| -> [f64; 3] {
                let vx = pt[0] - p1[0];
                let vy = pt[1] - p1[1];
                let t = (vx * dx + vy * dy) / len_sq;
                let px = p1[0] + t * dx;
                let py = p1[1] + t * dy;
                [2.0 * px - pt[0], 2.0 * py - pt[1], pt[2]]
            };

            let mirror = |etype: &str, mut mirrored: Vec<(i16, DxfValue)>| {
                let mut old_sa = None;
                let mut old_ea = None;
                let mut has_rot50 = false;
                for (code, val) in &mut mirrored {
                    if matches!(*code, 10 | 11 | 12 | 13 | 14 | 15) {
                        if let DxfValue::Point(pt) = val {
                            *pt = map_point_group(etype, *code, *pt, reflect_pt);
                        }
                    } else if *code == 42 && matches!(etype, "LWPOLYLINE" | "VERTEX") {
                        if let DxfValue::Real(b) = val {
                            *b = -*b;
                        }
                    } else if *code == 50 {
                        if let DxfValue::Real(a) = val {
                            if etype == "ARC" {
                                old_sa = Some(*a);
                            } else {
                                *a = (2.0 * axis_ang - *a).rem_euclid(TAU);
                                has_rot50 = true;
                            }
                        }
                    } else if *code == 51 && etype == "ARC" {
                        if let DxfValue::Real(a) = val {
                            old_ea = Some(*a);
                        }
                    }
                }
                if !has_rot50 && matches!(etype, "TEXT" | "MTEXT" | "INSERT" | "ATTDEF" | "ATTRIB") {
                    let new_rot = (2.0 * axis_ang).rem_euclid(TAU);
                    if new_rot > 1e-12 {
                        set_dxf_code(&mut mirrored, 50, DxfValue::Real(new_rot));
                    }
                }
                if etype == "ARC" {
                    if let (Some(sa), Some(ea)) = (old_sa, old_ea) {
                        let new_sa = (2.0 * axis_ang - ea).rem_euclid(TAU);
                        let new_ea = (2.0 * axis_ang - sa).rem_euclid(TAU);
                        set_dxf_code(&mut mirrored, 50, DxfValue::Real(new_sa));
                        set_dxf_code(&mut mirrored, 51, DxfValue::Real(new_ea));
                    }
                }
                mirrored
            };
            copy_entity(br, handle, &etype, &mirror)
        }
        "TRANSFORMBY" => {
            if extra.len() != 1 {
                return Err(LispError::WrongArgCount {
                    expected: "1 (4x4-tmatrix)",
                    actual: extra.len(),
                });
            }
            let mat = parse_tmatrix(&extra[0])?;
            transform_entity(br, handle, &etype, &mat)?;
            Ok(Value::Nil)
        }
        "EXPLODE" if etype == "INSERT" => {
            if !extra.is_empty() {
                return Err(LispError::WrongArgCount {
                    expected: "0",
                    actual: extra.len(),
                });
            }
            let handles = br.explode_insert(handle).map_err(LispError::Cad)?;
            let exploded: Vec<Value> = handles.into_iter().map(Value::VlaObject).collect();
            Ok(lisp_core::SafeArray::from_items(9, exploded))
        }
        "GETBOUNDINGBOX" => {
            let (min_pt, max_pt) = match br.entity_extents(handle) {
                Some(extents) => extents.map_err(LispError::Cad)?,
                None => compute_entity_bbox(&records),
            };
            let min_val = pt_to_lisp(min_pt);
            let max_val = pt_to_lisp(max_pt);
            match extra.len() {
                0 => Ok(Value::from_slice(&[min_val, max_val])),
                2 => {
                    let min_sym = match &extra[0] {
                        Value::Sym(s) => s.clone(),
                        Value::Str(s) => Symbol::new(s),
                        other => {
                            return Err(LispError::TypeError {
                                expected: "output variable symbol for minPoint",
                                actual: other.to_string(),
                            })
                        }
                    };
                    let max_sym = match &extra[1] {
                        Value::Sym(s) => s.clone(),
                        Value::Str(s) => Symbol::new(s),
                        other => {
                            return Err(LispError::TypeError {
                                expected: "output variable symbol for maxPoint",
                                actual: other.to_string(),
                            })
                        }
                    };
                    let array = |pt: [f64; 3]| {
                        lisp_core::SafeArray::from_items(5, pt.map(Value::Real).to_vec())
                    };
                    Env::setq(env_rc, min_sym, array(min_pt));
                    Env::setq(env_rc, max_sym, array(max_pt));
                    Ok(Value::Nil)
                }
                n => Err(LispError::WrongArgCount {
                    expected: "0 or 2 ('minpt 'maxpt)",
                    actual: n,
                }),
            }
        }
        "GETXDATA" => {
            if extra.len() != 3 {
                return Err(LispError::WrongArgCount {
                    expected: "3 (appName 'xDataTypeOut 'xDataValueOut)",
                    actual: extra.len(),
                });
            }
            let app = match crate::variants::com_plain(&extra[0]) {
                Value::Str(s) => s,
                Value::Nil => String::new(),
                other => {
                    return Err(LispError::TypeError {
                        expected: "string (application name)",
                        actual: other.to_string(),
                    })
                }
            };
            let out_sym = |v: &Value, name: &'static str| match v {
                Value::Sym(s) => Ok(s.clone()),
                Value::Str(s) => Ok(Symbol::new(s)),
                other => Err(LispError::TypeError {
                    expected: name,
                    actual: other.to_string(),
                }),
            };
            let type_sym = out_sym(&extra[1], "output variable symbol for xDataTypeOut")?;
            let val_sym = out_sym(&extra[2], "output variable symbol for xDataValueOut")?;

            let pattern = if app.is_empty() {
                "*".to_string()
            } else {
                app.clone()
            };
            let xrecords = br.ent_get(handle, Some(&[pattern])).map_err(LispError::Cad)?;
            let mut types = Vec::new();
            let mut vals = Vec::new();
            for (code, val) in xrecords {
                if code != -3 {
                    continue;
                }
                if let DxfValue::XData(apps) = val {
                    for (app_name, items) in apps {
                        if items.is_empty() {
                            continue;
                        }
                        if !app.is_empty() && !app_name.eq_ignore_ascii_case(&app) {
                            continue;
                        }
                        types.push(Value::Int(1001));
                        vals.push(Value::Variant(std::rc::Rc::new(lisp_core::Variant {
                            vt: 8, // vlax-vbString
                            value: Value::Str(app_name),
                        })));
                        for (gcode, gval) in items {
                            types.push(Value::Int(gcode as i64));
                            vals.push(xdata_dxf_to_variant(gcode, gval));
                        }
                    }
                }
            }
            if types.is_empty() {
                Env::setq(env_rc, type_sym, Value::Nil);
                Env::setq(env_rc, val_sym, Value::Nil);
            } else {
                Env::setq(env_rc, type_sym, lisp_core::SafeArray::from_items(2, types));
                Env::setq(env_rc, val_sym, lisp_core::SafeArray::from_items(12, vals));
            }
            Ok(Value::Nil)
        }
        "SETXDATA" => {
            if extra.len() != 2 {
                return Err(LispError::WrongArgCount {
                    expected: "2 (xDataType xDataValue)",
                    actual: extra.len(),
                });
            }
            let new_apps = parse_set_xdata_args(&extra[0], &extra[1])?;
            if new_apps.is_empty() {
                return Ok(Value::Nil);
            }
            for (app_name, _) in &new_apps {
                let _ = br.reg_app(app_name);
            }
            // Only the applications named here: entmod leaves the data of
            // the others as it is.
            let mut full = br.ent_get(handle, None).map_err(LispError::Cad)?;
            full.retain(|(code, _)| *code != -3);
            full.push((-3, DxfValue::XData(new_apps)));
            br.ent_mod(&full).map_err(LispError::Cad)?;
            Ok(Value::Nil)
        }
        _ => Err(LispError::Cad(format!(
            "ActiveX method '{}' is not supported on {}",
            method_upper, obj_name
        ))),
    }
}

/// The lowest number of a viewport that is on in the current layout (1 is
/// the sheet itself).
fn first_layout_viewport(br: &dyn CadBridge) -> Option<i64> {
    let tab = match br.get_var("CTAB") {
        Ok(DxfValue::Str(s)) => s,
        _ => return None,
    };
    let mut lowest: Option<i64> = None;
    let mut next = br.ent_next(None);
    while let Some(h) = next {
        if let Ok(recs) = br.ent_get(h, None) {
            if dxf_str(&recs, 0).is_some_and(|t| t.eq_ignore_ascii_case("VIEWPORT"))
                && dxf_str(&recs, 410).is_some_and(|t| t.eq_ignore_ascii_case(&tab))
                && dxf_i64(&recs, 68).unwrap_or(1) > 0
            {
                if let Some(id) = dxf_i64(&recs, 69).filter(|id| *id > 1) {
                    lowest = Some(lowest.map_or(id, |l| l.min(id)));
                }
            }
        }
        next = br.ent_next(Some(h));
    }
    lowest
}

fn xdata_dxf_to_variant(code: i16, val: DxfValue) -> Value {
    let variant = |vt: i64, value: Value| Value::Variant(std::rc::Rc::new(lisp_core::Variant { vt, value }));
    match val {
        DxfValue::Str(s) => variant(8, Value::Str(s)),
        DxfValue::Int(n) => variant(if code == 1070 { 2 } else { 3 }, Value::Int(n)),
        DxfValue::Real(r) => variant(5, Value::Real(r)),
        DxfValue::Point(p) => variant(
            8192 + 5,
            lisp_core::SafeArray::from_items(5, p.map(Value::Real).to_vec()),
        ),
        DxfValue::Handle(h) => variant(8, Value::Str(format!("{h:X}"))),
        DxfValue::XData(_) => variant(0, Value::Nil),
    }
}

fn parse_set_xdata_args(
    raw_types: &Value,
    raw_vals: &Value,
) -> Result<Vec<(String, Vec<(i16, DxfValue)>)>, LispError> {
    let to_vec = |v: &Value, what: &'static str| -> Result<Vec<Value>, LispError> {
        let plain = crate::variants::com_plain(v);
        match plain {
            Value::Nil => Ok(Vec::new()),
            Value::Cons(_) => plain.to_vec().ok_or_else(|| LispError::TypeError {
                expected: what,
                actual: plain.to_string(),
            }),
            other => Err(LispError::TypeError {
                expected: what,
                actual: other.to_string(),
            }),
        }
    };

    let type_items = to_vec(raw_types, "safearray or list of DXF group codes")?;
    let val_items = to_vec(raw_vals, "safearray or list of XData values")?;
    if type_items.len() != val_items.len() {
        return Err(LispError::Cad(format!(
            "SetXData: type array length ({}) does not match value array length ({})",
            type_items.len(),
            val_items.len()
        )));
    }
    if type_items.is_empty() {
        return Ok(Vec::new());
    }

    let mut apps: Vec<(String, Vec<(i16, DxfValue)>)> = Vec::new();
    for (tv, vv) in type_items.into_iter().zip(val_items) {
        let code_i64 = match tv {
            Value::Int(n) => n,
            Value::Real(r) if r.fract() == 0.0 => r as i64,
            other => {
                return Err(LispError::TypeError {
                    expected: "integer DXF group code",
                    actual: other.to_string(),
                })
            }
        };
        let code = i16::try_from(code_i64).map_err(|_| {
            LispError::Cad(format!("SetXData: group code {code_i64} out of range"))
        })?;
        if code == 1001 {
            let app_name = match vv {
                Value::Str(s) if !s.is_empty() => s,
                other => {
                    return Err(LispError::TypeError {
                        expected: "non-empty application name string for group 1001",
                        actual: other.to_string(),
                    })
                }
            };
            apps.push((app_name, Vec::new()));
            continue;
        }
        let Some((_, current)) = apps.last_mut() else {
            return Err(LispError::Cad(
                "SetXData: XData must begin with group code 1001 (application name)".into(),
            ));
        };
        let dxf_val = match code {
            1000 | 1002 | 1003 | 1004 | 1005 => match vv {
                Value::Str(s) => DxfValue::Str(s),
                other => {
                    return Err(LispError::TypeError {
                        expected: "string for XData string/handle group",
                        actual: other.to_string(),
                    })
                }
            },
            1010 | 1011 | 1012 | 1013 => DxfValue::Point(val_to_point(&vv)?),
            1040 | 1041 | 1042 => DxfValue::Real(val_to_f64(&vv)?),
            1070 | 1071 => match vv {
                Value::Int(n) => DxfValue::Int(n),
                Value::Real(r) if r.fract() == 0.0 => DxfValue::Int(r as i64),
                other => {
                    return Err(LispError::TypeError {
                        expected: "integer for XData integer group",
                        actual: other.to_string(),
                    })
                }
            },
            _ => match vv {
                Value::Str(s) => DxfValue::Str(s),
                Value::Int(n) => DxfValue::Int(n),
                Value::Real(r) => DxfValue::Real(r),
                Value::Cons(_) => DxfValue::Point(val_to_point(&vv)?),
                other => {
                    return Err(LispError::TypeError {
                        expected: "XData value",
                        actual: other.to_string(),
                    })
                }
            },
        };
        current.push((code, dxf_val));
    }
    Ok(apps)
}

pub(crate) fn expand_bbox(min: &mut [f64; 3], max: &mut [f64; 3], pt: [f64; 3]) {
    for k in 0..3 {
        if pt[k] < min[k] {
            min[k] = pt[k];
        }
        if pt[k] > max[k] {
            max[k] = pt[k];
        }
    }
}

pub(crate) fn expand_arc_bbox(
    min: &mut [f64; 3],
    max: &mut [f64; 3],
    center: [f64; 3],
    radius: f64,
    start_angle: f64,
    sweep: f64,
) {
    let end_angle = start_angle + sweep;
    expand_bbox(
        min,
        max,
        [
            center[0] + radius * start_angle.cos(),
            center[1] + radius * start_angle.sin(),
            center[2],
        ],
    );
    expand_bbox(
        min,
        max,
        [
            center[0] + radius * end_angle.cos(),
            center[1] + radius * end_angle.sin(),
            center[2],
        ],
    );
    for cardinal in [0.0, FRAC_PI_2, PI, 3.0 * FRAC_PI_2] {
        let on_arc = if sweep >= 0.0 {
            (cardinal - start_angle).rem_euclid(TAU) <= sweep + 1e-9
        } else {
            (start_angle - cardinal).rem_euclid(TAU) <= -sweep + 1e-9
        };
        if on_arc {
            expand_bbox(
                min,
                max,
                [
                    center[0] + radius * cardinal.cos(),
                    center[1] + radius * cardinal.sin(),
                    center[2],
                ],
            );
        }
    }
}

/// Maps one of the point groups 10 to 15 of an object. The end tangents of a
/// spline and the sides of a wipeout are directions: they turn and scale with
/// the object but do not move. The size and boundary of a wipeout are given in
/// its own coordinates and stay.
fn map_point_group(
    etype: &str,
    code: i16,
    pt: [f64; 3],
    map: impl Fn([f64; 3]) -> [f64; 3],
) -> [f64; 3] {
    match (etype, code) {
        ("WIPEOUT", 13 | 14) => pt,
        // A viewport's view (12) and its snap and grid (13-15) are of the model it shows.
        ("VIEWPORT", 12..=15) => pt,
        // The point of a heavy polyline only gives its elevation.
        ("POLYLINE", 10) => [0.0, 0.0, map(pt)[2]],
        ("WIPEOUT", 11 | 12) | ("SPLINE", 12 | 13) | ("ELLIPSE", 11) => {
            let (origin, end) = (map([0.0; 3]), map(pt));
            std::array::from_fn(|i| end[i] - origin[i])
        }
        ("MTEXT" | "RAY" | "XLINE", 11) => {
            let (origin, end) = (map([0.0; 3]), map(pt));
            let v = [end[0] - origin[0], end[1] - origin[1], end[2] - origin[2]];
            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if len > 1e-12 {
                [v[0] / len, v[1] / len, v[2] / len]
            } else {
                pt
            }
        }
        _ => map(pt),
    }
}

/// The corners of the area a wipeout covers.
fn wipeout_outline(records: &[(i16, DxfValue)]) -> Vec<[f64; 3]> {
    let corner = dxf_pt(records, 10).unwrap_or([0.0; 3]);
    let u = dxf_pt(records, 11).unwrap_or([0.0; 3]);
    let v = dxf_pt(records, 12).unwrap_or([0.0; 3]);
    let size = dxf_pt(records, 13).unwrap_or([1.0, 1.0, 0.0]);
    let clipped = dxf_f64(records, 280).unwrap_or(0.0) != 0.0
        && dxf_f64(records, 71).unwrap_or(0.0) == 2.0
        && dxf_f64(records, 290).unwrap_or(0.0) == 0.0;
    let mut ring: Vec<[f64; 2]> = Vec::new();
    if clipped {
        ring.extend(records.iter().filter_map(|(c, v)| match v {
            DxfValue::Point(p) if *c == 14 => Some([p[0] + size[0] * 0.5, size[1] * 0.5 - p[1]]),
            _ => None,
        }));
    }
    if ring.is_empty() {
        ring = vec![
            [0.0, 0.0],
            [size[0], 0.0],
            [size[0], size[1]],
            [0.0, size[1]],
        ];
    }
    ring.iter()
        .map(|[x, y]| std::array::from_fn(|i| corner[i] + u[i] * x + v[i] * y))
        .collect()
}

pub fn compute_entity_bbox(records: &[(i16, DxfValue)]) -> ([f64; 3], [f64; 3]) {
    let records = crate::activex_attdef::own_groups(records);
    let etype = dxf_str(records, 0).unwrap_or("").to_ascii_uppercase();
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];

    match etype.as_str() {
        "CIRCLE" => {
            let c = dxf_pt(records, 10).unwrap_or([0.0, 0.0, 0.0]);
            let r = dxf_f64(records, 40).unwrap_or(0.0).abs();
            expand_bbox(&mut min, &mut max, [c[0] - r, c[1] - r, c[2]]);
            expand_bbox(&mut min, &mut max, [c[0] + r, c[1] + r, c[2]]);
        }
        "ARC" => {
            let info = curve::extract_curve_info(records);
            if let curve::CurveGeometry::Arc {
                center,
                radius,
                start_angle,
                sweep,
            } = info.geometry
            {
                expand_arc_bbox(&mut min, &mut max, center, radius, start_angle, sweep);
            }
        }
        "LWPOLYLINE" | "POLYLINE" => {
            let info = curve::extract_curve_info(records);
            if let curve::CurveGeometry::Polyline {
                segments,
                fallback_point,
                ..
            } = info.geometry
            {
                if segments.is_empty() {
                    if let Some(p) = fallback_point {
                        expand_bbox(&mut min, &mut max, p);
                    }
                } else {
                    for seg in segments {
                        match seg {
                            curve::PolySegment::Line { p1, p2, .. } => {
                                expand_bbox(&mut min, &mut max, p1);
                                expand_bbox(&mut min, &mut max, p2);
                            }
                            curve::PolySegment::Arc {
                                center,
                                radius,
                                start_angle,
                                sweep,
                                ..
                            } => {
                                expand_arc_bbox(
                                    &mut min,
                                    &mut max,
                                    center,
                                    radius,
                                    start_angle,
                                    sweep,
                                );
                            }
                        }
                    }
                }
            }
        }
        activex_hatch::DXF_NAME => {
            if let Some(found) = activex_hatch::boundary_box(records) {
                return found;
            }
        }
        "WIPEOUT" => {
            for p in wipeout_outline(records) {
                expand_bbox(&mut min, &mut max, p);
            }
        }
        "ELLIPSE" => {
            if let Some(found) = crate::dxf::ellipse_bbox_3d(records) {
                return found;
            }
        }
        "MTEXT" | "RAY" | "XLINE" => {
            for (c, v) in records {
                if let (10, DxfValue::Point(pt)) = (*c, v) {
                    expand_bbox(&mut min, &mut max, *pt);
                }
            }
        }
        // The curve lies inside its control points; the tangents (12, 13) are no points.
        "SPLINE" => {
            for (c, v) in records {
                if let (10 | 11, DxfValue::Point(pt)) = (*c, v) {
                    expand_bbox(&mut min, &mut max, *pt);
                }
            }
        }
        _ => {
            for (c, v) in records {
                if matches!(*c, 10 | 11 | 12 | 13 | 14 | 15) {
                    if let DxfValue::Point(pt) = v {
                        expand_bbox(&mut min, &mut max, *pt);
                    }
                }
            }
        }
    }

    if !min[0].is_finite() {
        ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])
    } else {
        (min, max)
    }
}

pub fn vlax_property_available_p(
    br: &dyn CadBridge,
    handle: u64,
    prop_upper: &str,
    check_writable: bool,
) -> bool {
    match handle {
        VLA_APP => {
            !check_writable
                && matches!(prop_upper, "ACTIVEDOCUMENT" | "DOCUMENT" | "OBJECTNAME" | "NAME" | "VERSION" | "PREFERENCES")
        }
        VLA_DOC => {
            if check_writable {
                matches!(
                    prop_upper,
                    "ACTIVELAYER" | "ACTIVELAYOUT" | "ACTIVESPACE" | "MSPACE"
                )
            } else {
                matches!(
                    prop_upper,
                    "MODELSPACE"
                        | "PAPERSPACE"
                        | "LAYERS"
                        | "LINETYPES"
                        | "BLOCKS"
                        | "LAYOUTS"
                        | "TEXTSTYLES"
                        | "GROUPS"
                        | "UTILITY" | "SUMMARYINFO"
                        | "APPLICATION"
                        | "OBJECTNAME"
                        | "NAME"
                        | "FULLNAME"
                        | "ACTIVELAYER"
                        | "ACTIVELAYOUT"
                        | "ACTIVESPACE"
                        | "MSPACE"
                )
            }
        }
        VLA_MODELSPACE | VLA_PAPERSPACE => {
            !check_writable && matches!(prop_upper, "COUNT" | "NAME" | "OBJECTNAME" | "DOCUMENT")
        }
        VLA_LAYERS | VLA_LINETYPES | VLA_BLOCKS | VLA_LAYOUTS | VLA_TEXTSTYLES => {
            !check_writable && matches!(prop_upper, "COUNT" | "OBJECTNAME" | "DOCUMENT")
        }
        VLA_UTILITY => !check_writable && matches!(prop_upper, "OBJECTNAME" | "DOCUMENT"),
        VLA_GROUPS => activex_groups::collection_has_property(prop_upper, check_writable),
        VLA_SUMMARY => {
            if check_writable {
                summary_writable(br, prop_upper)
            } else {
                prop_upper == "OBJECTNAME" || br.drawing_property(prop_upper).is_some()
            }
        }
        _ => {
            if activex_dynamic::is_property(handle) {
                return activex_dynamic::has_property(prop_upper, check_writable);
            }
            if activex_prefs::is_prefs(handle) {
                return activex_prefs::has_property(handle, prop_upper, check_writable);
            }
            if activex_color::is_color(handle) {
                return activex_color::has_property(prop_upper, check_writable);
            }
            if activex_http::is_request(handle) {
                return activex_http::has_property(prop_upper, check_writable);
            }
            if let Some(item) = lookup_table_item(handle) {
                if activex_items::has_property(&item.kind, prop_upper, check_writable) {
                    return true;
                }
                return match item.kind {
                    TableItemKind::Linetype => false,
                    TableItemKind::TextStyle => {
                        !check_writable
                            && matches!(
                                prop_upper,
                                "NAME"
                                    | "OBJECTNAME"
                                    | "DOCUMENT"
                                    | "HEIGHT"
                                    | "WIDTH"
                                    | "OBLIQUEANGLE"
                                    | "FONTFILE"
                                    | "BIGFONTFILE"
                            )
                    }
                    TableItemKind::Group => activex_groups::has_property(prop_upper, check_writable),
                    TableItemKind::Layer => {
                        if check_writable {
                            matches!(prop_upper, "COLOR" | "FREEZE" | "LOCK" | "LAYERON")
                        } else {
                            matches!(
                                prop_upper,
                                "NAME" | "OBJECTNAME" | "COLOR" | "LAYERON" | "FREEZE" | "LOCK" | "LINETYPE" | "DOCUMENT"
                            )
                        }
                    }
                    TableItemKind::Block | TableItemKind::Layout => {
                        !check_writable
                            && (matches!(prop_upper, "NAME" | "OBJECTNAME" | "DOCUMENT")
                                || (item.kind == TableItemKind::Layout && prop_upper == "BLOCK")
                                || (matches!(item.kind, TableItemKind::Block)
                                    && activex_block::has_property(prop_upper)))
                    }
                };
            }
            let Ok(records) = br.ent_get(handle, None) else {
                return false;
            };
            let etype = dxf_str(&records, 0).unwrap_or("").to_ascii_uppercase();
            if crate::activex_attdef::has_property(&etype, prop_upper, check_writable) {
                return true;
            }
            if activex_geom::has_entity_property(&etype, prop_upper, check_writable) {
                return true;
            }
            if activex_dynamic::has_entity_property(&etype, prop_upper) {
                return !check_writable;
            }
            let common_ro = matches!(
                prop_upper,
                "OBJECTNAME" | "ENTITYNAME" | "HANDLE" | "DOCUMENT" | "APPLICATION" | "OBJECTID" | "OBJECTID32"
            );
            let common_rw = matches!(
                prop_upper,
                "LAYER" | "COLOR" | "TRUECOLOR" | "LINETYPE" | "LINETYPESCALE" | "LINEWEIGHT" | "THICKNESS" | "VISIBLE" | "NORMAL"
            );
            let type_rw = match etype.as_str() {
                "LINE" => matches!(prop_upper, "STARTPOINT" | "ENDPOINT"),
                "CIRCLE" => matches!(prop_upper, "CENTER" | "RADIUS" | "DIAMETER"),
                "ARC" => matches!(prop_upper, "CENTER" | "RADIUS" | "STARTANGLE" | "ENDANGLE"),
                "ELLIPSE" => matches!(prop_upper, "CENTER" | "MAJORRADIUS" | "MINORRADIUS"),
                "3DFACE" | "SOLID" | "TRACE" | "LEADER" => prop_upper == "COORDINATES",
                "RAY" | "XLINE" => prop_upper == "BASEPOINT",
                "SHAPE" | "TOLERANCE" => prop_upper == "INSERTIONPOINT",
                "IMAGE" => prop_upper == "ORIGIN",
                "LWPOLYLINE" => matches!(prop_upper, "CLOSED" | "ELEVATION") || activex_polyline::has_property(prop_upper),
                "POLYLINE" => prop_upper == "CLOSED",
                "MULTILEADER" => activex_mleader::has_property(prop_upper, check_writable),
                "MTEXT" => matches!(
                    prop_upper,
                    "TEXTSTRING" | "HEIGHT" | "ROTATION" | "INSERTIONPOINT" | "STYLENAME" | "ATTACHMENTPOINT" | "WIDTH"
                ) || activex_mtext::has_property(prop_upper),
                "TEXT" | "ATTRIB" => {
                    matches!(
                        prop_upper,
                        "TEXTSTRING"
                            | "HEIGHT"
                            | "ROTATION"
                            | "INSERTIONPOINT"
                            | "STYLENAME"
                            | "SCALEFACTOR"
                            | "OBLIQUEANGLE"
                            | "ALIGNMENT"
                            | "TEXTALIGNMENTPOINT"
                    ) || (etype == "ATTRIB" && prop_upper == "TAGSTRING")
                }
                "INSERT" => matches!(
                    prop_upper,
                    "INSERTIONPOINT"
                        | "ROTATION"
                        | "XSCALEFACTOR"
                        | "YSCALEFACTOR"
                        | "ZSCALEFACTOR"
                        | "COLUMNSPACING"
                        | "ROWSPACING"
                ),
                activex_dim::DXF_NAME => activex_dim::has_property(&records, prop_upper, true),
                activex_hatch::DXF_NAME => activex_hatch::has_property(prop_upper, true),
                activex_table::DXF_NAME => activex_table::has_property(prop_upper, true),
                _ => false,
            };
            let type_ro = match etype.as_str() {
                "LINE" => matches!(prop_upper, "LENGTH" | "COORDINATES"),
                "CIRCLE" => matches!(prop_upper, "CIRCUMFERENCE" | "LENGTH" | "AREA" | "CLOSED"),
                "ARC" => matches!(prop_upper, "STARTPOINT" | "ENDPOINT" | "TOTALANGLE" | "ARCLENGTH" | "LENGTH" | "AREA"),
                "LWPOLYLINE" | "POLYLINE" => matches!(
                    prop_upper,
                    "STARTPOINT" | "ENDPOINT" | "LENGTH" | "AREA" | "COORDINATES"
                ),
                "POINT" => prop_upper == "COORDINATES",
                "INSERT" => matches!(prop_upper, "NAME" | "EFFECTIVENAME" | "HASATTRIBUTES"),
                "ARC_DIMENSION" | "LARGE_RADIAL_DIMENSION" => prop_upper == "TEXTSTRING",
                activex_dim::DXF_NAME => activex_dim::has_property(&records, prop_upper, false),
                activex_hatch::DXF_NAME => activex_hatch::has_property(prop_upper, false),
                activex_surface::DXF_NAME => activex_surface::has_property(prop_upper),
                activex_table::DXF_NAME => activex_table::has_property(prop_upper, false),
                _ => false,
            };
            if check_writable {
                common_rw || type_rw
            } else {
                common_ro || common_rw || type_rw || type_ro
            }
        }
    }
}

pub fn vlax_method_applicable_p(br: &dyn CadBridge, handle: u64, method_upper: &str) -> bool {
    match handle {
        VLA_APP => method_upper == "GETINTERFACEOBJECT",
        VLA_UTILITY => activex_utility::has_method(method_upper),
        VLA_SUMMARY => matches!(
            method_upper,
            "NUMCUSTOMINFO"
                | "GETCUSTOMBYKEY"
                | "GETCUSTOMBYINDEX"
                | "SETCUSTOMBYKEY"
                | "SETCUSTOMBYINDEX"
                | "ADDCUSTOMINFO"
                | "REMOVECUSTOMBYKEY"
                | "REMOVECUSTOMBYINDEX"
        ),
        VLA_DOC => matches!(
            method_upper,
            "STARTUNDOMARK"
                | "ENDUNDOMARK"
                | "REGEN"
                | "COPYOBJECTS"
                | "SAVEAS"
                | "SAVE"
                | "SENDCOMMAND"
                | "PURGEALL"
                | "HANDLETOOBJECT"
                | "OBJECTIDTOOBJECT"
                | "OBJECTIDTOOBJECT32"
        ),
        VLA_MODELSPACE | VLA_PAPERSPACE => {
            activex_geom::is_space_method(method_upper)
                || matches!(
                    method_upper,
                    "ITEM"
                        | "ADDLINE"
                        | "ADDCIRCLE"
                        | "ADDARC"
                        | "ADDTEXT"
                        | "ADDMTEXT"
                        | "ADDPOINT"
                        | "ADDLIGHTWEIGHTPOLYLINE"
                        | "ADDTABLE"
                        | "ADDHATCH"
                        | "ADDDIMALIGNED"
                        | "ADDDIMARC"
                        | "ADDDIMROTATED"
                        | "INSERTBLOCK"
                )
        }
        VLA_LAYERS | VLA_BLOCKS | VLA_LAYOUTS => matches!(method_upper, "ITEM" | "ADD"),
        VLA_LINETYPES => matches!(method_upper, "ITEM" | "LOAD"),
        VLA_TEXTSTYLES => method_upper == "ITEM",
        VLA_GROUPS => activex_groups::collection_has_method(method_upper),
        _ => {
            if let Some(item) = lookup_table_item(handle) {
                return match item.kind {
                    TableItemKind::Block => activex_block::has_method(&item.name, method_upper),
                    TableItemKind::Layout => {
                        method_upper == "COPYFROM" || activex_layouts::is_plot_method(method_upper)
                    }
                    TableItemKind::Group => activex_groups::has_method(method_upper),
                    _ => false,
                };
            }
            if activex_color::is_color(handle) {
                return activex_color::has_method(method_upper);
            }
            if activex_http::is_request(handle) {
                return activex_http::has_method(method_upper);
            }
            if is_synthetic_vla_handle(handle) {
                return false;
            }
            let Ok(records) = br.ent_get(handle, None) else {
                return false;
            };
            if method_upper == "GETEXTENSIONDICTIONARY" {
                return true;
            }
            if matches!(method_upper, "GETATTRIBUTES" | "GETDYNAMICBLOCKPROPERTIES" | "EXPLODE") {
                return dxf_str(&records, 0) == Some("INSERT");
            }
            if dxf_str(&records, 0) == Some(activex_hatch::DXF_NAME) && activex_hatch::has_method(method_upper) {
                return true;
            }
            if dxf_str(&records, 0) == Some(activex_surface::DXF_NAME) && activex_surface::has_method(method_upper) {
                return true;
            }
            if dxf_str(&records, 0) == Some(activex_polyline::DXF_NAME) && activex_polyline::has_method(method_upper) {
                return true;
            }
            if dxf_str(&records, 0) == Some(activex_mleader::DXF_NAME) && activex_mleader::has_method(method_upper) {
                return true;
            }
            if dxf_str(&records, 0) == Some(activex_table::DXF_NAME) {
                if let Some(known) = activex_table::has_method(method_upper) {
                    return known;
                }
            }
            activex_geom::is_entity_method(method_upper)
                || matches!(
                    method_upper,
                    "DELETE"
                        | "ERASE"
                        | "COPY"
                        | "MOVE"
                        | "ROTATE"
                        | "SCALEENTITY"
                        | "MIRROR"
                        | "TRANSFORMBY"
                        | "GETBOUNDINGBOX"
                        | "GETXDATA"
                        | "SETXDATA"
                        | "UPDATE"
                        | "HIGHLIGHT"
                )
        }
    }
}

/// Formats a human-readable dump of all available properties (and optionally methods)
/// on a VLA object or entity handle, matching standard `vlax-dump-object` / `dumpallproperties`.
pub fn vlax_dump_object(
    br: &mut dyn CadBridge,
    handle: u64,
    include_methods: bool,
) -> Result<String, LispError> {
    if crate::reactors::is_reactor(handle) {
        return Err(LispError::TypeError {
            expected: "vla-object",
            actual: format!("#<VLR-REACTOR {:X}>", handle),
        });
    }
    if is_vla_released(handle) {
        return Err(LispError::Cad("ActiveX object has been released".to_string()));
    }
    if !is_synthetic_vla_handle(handle) && br.ent_get(handle, None).is_err() {
        return Err(LispError::Cad("ActiveX object has been erased".to_string()));
    }
    const KNOWN_PROPS: &[&str] = &[
        // Identity & container
        "ObjectName", "EntityName", "Handle", "ObjectID", "ObjectID32", "Name", "EffectiveName", "FullName",
        // Common entity properties
        "Layer", "Color", "TrueColor", "Linetype", "LinetypeScale", "Lineweight", "Thickness", "Visible", "Normal",
        // TrueColor (AcCmColor) properties
        "ColorMethod", "ColorIndex", "Red", "Green", "Blue", "EntityColor", "ColorName", "BookName",
        // Curve & geometry properties
        "Length", "Area", "Circumference", "Radius", "Diameter", "Center", "StartPoint", "EndPoint",
        "StartAngle", "EndAngle", "TotalAngle", "ArcLength", "MajorRadius", "MinorRadius",
        "MajorAxis", "RadiusRatio", "StartParameter", "EndParameter", "Angle", "Delta", "DirectionVector", "SecondPoint",
        "Degree", "ControlPoints", "FitPoints", "NumberOfControlPoints", "NumberOfFitPoints",
        "Closed", "Elevation", "ConstantWidth", "Coordinates", "BasePoint", "Origin",
        // Text, MText, Attribute & AttDef properties
        "TextString", "TagString", "PromptString", "Height", "Rotation", "InsertionPoint",
        "StyleName", "ScaleFactor", "ObliqueAngle", "Alignment", "TextAlignmentPoint",
        "AttachmentPoint", "Width", "BackgroundFill", "LockPosition", "Invisible", "Constant",
        "Verify", "Preset", "MTextAttribute", "MTextAttributeContent", "MTextBoundaryWidth",
        // Block & Insert properties
        "HasAttributes", "XScaleFactor", "YScaleFactor", "ZScaleFactor", "ColumnSpacing",
        "RowSpacing", "IsDynamicBlock", "IsLayout", "IsXRef", "HasExtensionDictionary",
        "Units", "Comments", "Explodable", "BlockScaling",
        // Dimension & Multileader properties
        "Measurement", "TextOverride", "TextRotation", "TextHeight", "ExtLine1Point",
        "ExtLine2Point", "ContentType", "ContentBlockName",
        // Hatch properties
        "PatternName", "PatternType", "PatternScale", "PatternAngle", "AssociativeHatch",
        "HatchStyle", "HatchObjectType", "NumberOfLoops",
        // Table properties
        "Rows", "Columns", "HorzCellMargin", "VertCellMargin", "RegenerateTableSuppressed",
        // Layer & Layout & Plot properties
        "LayerOn", "Freeze", "Lock", "Plottable", "Description", "TabOrder", "ModelType",
        "Block", "ConfigName", "CanonicalMediaName", "PlotRotation", "PlotType", "CenterPlot",
        "PlotOrigin", "StyleSheet", "PaperUnits",
        // Dynamic Block Property & Preferences
        "PropertyName", "Value", "ReadOnly", "Show", "AllowedValues", "UnitsType",
        "Drafting", "AlignmentPointAcquisition", "AutoSnapAperture", "AutoSnapApertureSize",
        "AutoSnapMagnet", "AutoSnapMarker", "AutoSnapMarkerColor", "AutoSnapMarkerSize",
        "AutoSnapTooltip", "AutoTrackTooltip", "FullScreenTrackingVector", "PolarTrackingVector",
        // SummaryInfo properties
        "Author", "HyperlinkBase", "Keywords", "LastSavedBy", "RevisionNumber", "Subject", "Title",
        // Civil TIN surface properties
        "Statistics", "MinElevation", "MaxElevation", "Area2D", "Area3D", "NumberOfTriangles",
        "CutVolume", "FillVolume", "NetVolume",
        // Application & Document collections
        "Count", "Version", "Preferences", "ActiveDocument", "ActiveLayer", "ActiveLayout",
        "ActiveSpace", "MSpace", "ModelSpace", "PaperSpace", "Layers", "Linetypes", "Blocks",
        "Layouts", "TextStyles", "FontFile", "BigFontFile", "Groups", "Utility",
        "SummaryInfo", "Document", "Application",
    ];
    const KNOWN_METHODS: &[&str] = &[
        // Common entity methods
        "ArrayPolar", "ArrayRectangular", "Copy", "Delete", "Erase", "Explode", "GetBoundingBox",
        "GetExtensionDictionary", "GetXData", "Highlight", "IntersectWith", "Mirror", "Mirror3D",
        "Move", "Offset", "Rotate", "Rotate3D", "ScaleEntity", "SetXData", "TransformBy", "Update",
        // Color & Surface methods
        "SetRGB", "SetNames", "SetColorBookColor", "FindElevationAtXY",
        // Insert, Polyline, Hatch, Multileader & Table methods
        "GetAttributes", "GetDynamicBlockProperties", "GetBulge", "SetBulge", "GetWidth", "SetWidth",
        "AppendOuterLoop", "AppendInnerLoop", "Evaluate", "SetPattern",
        "GetBlockAttributeValue", "GetBlockAttributeValue32", "SetBlockAttributeValue", "SetBlockAttributeValue32",
        "HitTest", "SetText", "GetText", "SetRowHeight", "GetRowHeight", "SetColumnWidth",
        "GetColumnWidth", "SetCellTextHeight", "SetCellTextStyle", "SetCellAlignment",
        "GetCellAlignment", "MergeCells", "UnmergeCells", "SetTextStyle", "GetTextStyle",
        "SetTextHeight", "GetTextHeight", "RecomputeTableBlock",
        // Collection, Document, Group, Layout, Utility & SummaryInfo methods
        "GetInterfaceObject", "Item", "Add", "Load", "AppendItems", "RemoveItems", "AddLine",
        "AddCircle", "AddArc", "AddEllipse", "AddRay", "AddXline", "AddSolid", "Add3DFace",
        "AddPolyline", "Add3DPoly", "AddSpline", "AddAttribute", "AddLeader", "AddText",
        "AddMText", "AddPoint", "AddLightWeightPolyline", "AddTable", "AddHatch", "AddDimAligned",
        "AddDimArc", "AddDimRotated", "InsertBlock", "StartUndoMark", "EndUndoMark", "Regen",
        "HandleToObject", "ObjectIdToObject", "ObjectIdToObject32", "CopyObjects", "Save",
        "SaveAs", "SendCommand", "PurgeAll", "CopyFrom", "GetPaperSize", "GetPaperMargins",
        "GetCanonicalMediaNames", "Prompt", "InitializeUserInput", "GetPoint", "GetCorner",
        "GetDistance", "GetAngle", "GetInteger", "GetReal", "GetString", "GetKeyword",
        "GetEntity", "PolarPoint", "AngleFromXAxis", "Distance", "NumCustomInfo",
        "GetCustomByKey", "GetCustomByIndex", "SetCustomByKey", "SetCustomByIndex",
        "AddCustomInfo", "RemoveCustomByKey", "RemoveCustomByIndex",
    ];

    let obj_name = vlax_get_property(br, handle, "OBJECTNAME")
        .ok()
        .and_then(|v| match v {
            Value::Str(s) => Some(s),
            _ => None,
        })
        .unwrap_or_else(|| format!("VLA-OBJECT #{handle:X}"));

    let mut out = format!("; {obj_name}:\n; Property values:\n");
    for &prop in KNOWN_PROPS {
        let upper = prop.to_ascii_uppercase();
        if vlax_property_available_p(br, handle, &upper, false) {
            let ro = if vlax_property_available_p(br, handle, &upper, true) {
                ""
            } else {
                " (RO)"
            };
            let val_str = match vlax_get_property(br, handle, &upper) {
                Ok(v) => v.to_string(),
                Err(_) => "<unavailable>".to_string(),
            };
            out.push_str(&format!(";   {prop}{ro} = {val_str}\n"));
        }
    }
    if include_methods {
        out.push_str("; Methods supported:\n");
        for &m in KNOWN_METHODS {
            let upper = m.to_ascii_uppercase();
            if vlax_method_applicable_p(br, handle, &upper) {
                out.push_str(&format!(";   {m}\n"));
            }
        }
    }
    Ok(out)
}

pub(crate) fn collection_index(val: &Value) -> Result<usize, LispError> {
    match val {
        Value::Int(i) => usize::try_from(*i)
            .map_err(|_| LispError::Cad(format!("Collection index {i} out of range"))),
        other => Err(LispError::TypeError {
            expected: "non-negative integer index",
            actual: other.to_string(),
        }),
    }
}

pub(crate) fn transform_records(
    etype: &str,
    mut transformed: Vec<(i16, DxfValue)>,
    mat: &[[f64; 4]; 4],
) -> Vec<(i16, DxfValue)> {
    let xform_pt = |pt: [f64; 3]| -> [f64; 3] {
        let x = mat[0][0] * pt[0] + mat[0][1] * pt[1] + mat[0][2] * pt[2] + mat[0][3];
        let y = mat[1][0] * pt[0] + mat[1][1] * pt[1] + mat[1][2] * pt[2] + mat[1][3];
        let z = mat[2][0] * pt[0] + mat[2][1] * pt[1] + mat[2][2] * pt[2] + mat[2][3];
        let w = mat[3][0] * pt[0] + mat[3][1] * pt[1] + mat[3][2] * pt[2] + mat[3][3];
        if w.abs() > 1e-12 && (w - 1.0).abs() > 1e-12 {
            [x / w, y / w, z / w]
        } else {
            [x, y, z]
        }
    };
    let scale_x = mat[0][0].hypot(mat[1][0]);
    let det2d = mat[0][0] * mat[1][1] - mat[0][1] * mat[1][0];
    let is_reflected = det2d < 0.0;
    let xform_ang = |ang: f64| -> Option<f64> {
        let vx = mat[0][0] * ang.cos() + mat[0][1] * ang.sin();
        let vy = mat[1][0] * ang.cos() + mat[1][1] * ang.sin();
        (vx.hypot(vy) > 1e-12).then(|| vy.atan2(vx).rem_euclid(TAU))
    };

    let mut old_sa = None;
    let mut old_ea = None;
    let mut has_rot50 = false;
    let mut has_elev = false;
    for (code, val) in &mut transformed {
        if matches!(*code, 10 | 11 | 12 | 13 | 14 | 15) {
            if let DxfValue::Point(pt) = val {
                *pt = map_point_group(etype, *code, *pt, xform_pt);
            }
        } else if *code == 38 && etype == "LWPOLYLINE" {
            match val {
                DxfValue::Real(elev) => {
                    *elev = mat[2][2] * *elev + mat[2][3];
                    has_elev = true;
                }
                DxfValue::Int(elev) => {
                    *val = DxfValue::Real(mat[2][2] * (*elev as f64) + mat[2][3]);
                    has_elev = true;
                }
                _ => {}
            }
        } else if *code == 40
            && matches!(etype, "CIRCLE" | "ARC" | "TEXT" | "MTEXT" | "ATTDEF" | "ATTRIB")
        {
            if let DxfValue::Real(r) = val {
                if scale_x > 1e-12 {
                    *r *= scale_x;
                }
            }
        } else if (matches!(*code, 41 | 42 | 43) && etype == "INSERT")
            || (matches!(*code, 40 | 41) && matches!(etype, "POLYLINE" | "VERTEX"))
        {
            if let DxfValue::Real(r) = val {
                if scale_x > 1e-12 {
                    *r *= scale_x;
                }
            }
        } else if *code == 42 && matches!(etype, "LWPOLYLINE" | "VERTEX") && is_reflected {
            if let DxfValue::Real(b) = val {
                *b = -*b;
            }
        } else if *code == 50 {
            if let DxfValue::Real(a) = val {
                if etype == "ARC" {
                    old_sa = Some(*a);
                } else {
                    if let Some(new_a) = xform_ang(*a) {
                        *a = new_a;
                    }
                    has_rot50 = true;
                }
            }
        } else if *code == 51 && etype == "ARC" {
            if let DxfValue::Real(a) = val {
                old_ea = Some(*a);
            }
        }
    }
    if etype == "LWPOLYLINE" && !has_elev && mat[2][3].abs() > 1e-12 {
        set_dxf_code(&mut transformed, 38, DxfValue::Real(mat[2][3]));
    }
    if !has_rot50 && matches!(etype, "TEXT" | "MTEXT" | "INSERT" | "ATTDEF" | "ATTRIB") {
        if let Some(new_a) = xform_ang(0.0) {
            if new_a > 1e-12 {
                set_dxf_code(&mut transformed, 50, DxfValue::Real(new_a));
            }
        }
    }
    if etype == "ARC" {
        if let (Some(sa), Some(ea)) = (old_sa, old_ea) {
            let new_sa = xform_ang(if is_reflected { ea } else { sa })
                .unwrap_or(if is_reflected { ea } else { sa });
            let new_ea = xform_ang(if is_reflected { sa } else { ea })
                .unwrap_or(if is_reflected { sa } else { ea });
            set_dxf_code(&mut transformed, 50, DxfValue::Real(new_sa));
            set_dxf_code(&mut transformed, 51, DxfValue::Real(new_ea));
        }
    }
    crate::activex_attdef::scale_width(&mut transformed, etype, scale_x);
    transformed
}

pub(crate) fn parse_tmatrix(val: &Value) -> Result<[[f64; 4]; 4], LispError> {
    let plain = crate::variants::com_plain(val);
    let rows = plain.to_vec().ok_or_else(|| LispError::TypeError {
        expected: "4x4 transformation matrix",
        actual: val.to_string(),
    })?;
    if rows.len() != 4 {
        return Err(LispError::TypeError {
            expected: "4x4 transformation matrix",
            actual: val.to_string(),
        });
    }
    let mut mat = [[0.0f64; 4]; 4];
    for (r, row_val) in rows.iter().enumerate() {
        let cols = row_val.to_vec().ok_or_else(|| LispError::TypeError {
            expected: "4-element matrix row",
            actual: row_val.to_string(),
        })?;
        if cols.len() != 4 {
            return Err(LispError::TypeError {
                expected: "4-element matrix row",
                actual: row_val.to_string(),
            });
        }
        for (c, cell) in cols.iter().enumerate() {
            mat[r][c] = val_to_f64(cell)?;
        }
    }
    Ok(mat)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dxf::get_entity_bbox;
    use crate::mock::MockCadBridge;
    use lisp_core::eval_str;
    use std::collections::HashSet;
    use std::sync::{Arc, Mutex};

    #[test]
    fn synthetic_handle_prefixes_are_distinct() {
        let prefixes = [
            VLA_SYNTHETIC_PREFIX & 0xFF00_0000_0000_0000,
            VLA_TABLE_ITEM_PREFIX & 0xFF00_0000_0000_0000,
            DICT_ROOT_HANDLE & 0xFF00_0000_0000_0000,
            TABLE_OBJ_PREFIX & 0xFF00_0000_0000_0000,
            DICT_OBJ_PREFIX & 0xFF00_0000_0000_0000,
            crate::reactors::REACTOR_PREFIX & 0xFF00_0000_0000_0000,
            handle_space::DYN_PROPERTY & 0xFF00_0000_0000_0000,
        ];
        let unique: HashSet<u64> = prefixes.into_iter().collect();
        assert_eq!(unique.len(), prefixes.len());
    }

    #[test]
    fn activex_transforms_preserve_vectors_and_update_attributes() {
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = crate::create_cad_env(mock.clone());

        // Move an ELLIPSE: group 10 shifts, relative major axis group 11 stays [10, 0, 0].
        // Move MTEXT, RAY, XLINE: group 10 shifts, direction vector 11 stays unchanged.
        // ScaleEntity on MTEXT keeps group 11 unit length.
        // Rotate on newly AddText / AddMText updates group 50.
        // Move Z on AddLightWeightPolyline updates group 38.
        // ScaleEntity on ATTRIB scales group 40.
        // TransformBy with Y-axis mirror reflects TEXT group 50 and updates LWPOLYLINE group 38.
        let code = r#"
            (entmake '((0 . "ELLIPSE") (10 10.0 20.0 0.0) (11 10.0 0.0 0.0) (40 . 0.5)))
            (setq el (vlax-ename->vla-object (entlast)))
            (vla-Move el '(0.0 0.0 0.0) '(100.0 50.0 0.0))

            (entmake '((0 . "RAY") (10 10.0 10.0 0.0) (11 1.0 0.0 0.0)))
            (setq ry (vlax-ename->vla-object (entlast)))
            (vla-Move ry '(0.0 0.0 0.0) '(5.0 5.0 0.0))
            (vla-ScaleEntity ry '(15.0 15.0 0.0) 5.0)

            (entmake '((0 . "ATTRIB") (10 0.0 0.0 0.0) (40 . 2.0) (50 . 0.0) (1 . "V") (2 . "TAG")))
            (setq at (vlax-ename->vla-object (entlast)))
            (vla-ScaleEntity at '(0.0 0.0 0.0) 3.0)

            (setq doc (vla-get-ActiveDocument (vlax-get-acad-object)))
            (setq ms (vla-get-ModelSpace doc))
            (setq tx (vla-AddText ms "hi" '(0.0 0.0 0.0) 2.5))
            (vla-Rotate tx '(0.0 0.0 0.0) 0.5)
            (setq pl (vla-AddLightWeightPolyline ms '(0.0 0.0 10.0 0.0)))
            (vla-Move pl '(0.0 0.0 0.0) '(0.0 0.0 7.0))

            (entmake '((0 . "TEXT") (1 . "ref") (10 1.0 1.0 0.0) (40 . 2.0) (50 . 0.7853981633974483)))
            (setq txr (vlax-ename->vla-object (entlast)))
            (vla-TransformBy txr '((-1.0 0.0 0.0 0.0)
                                   (0.0 1.0 0.0 0.0)
                                   (0.0 0.0 1.0 0.0)
                                   (0.0 0.0 0.0 1.0)))
            (vla-TransformBy pl '((1.0 0.0 0.0 0.0)
                                  (0.0 1.0 0.0 0.0)
                                  (0.0 0.0 1.0 3.0)
                                  (0.0 0.0 0.0 1.0)))
            T
        "#;
        eval_str(code, &mut env).unwrap();

        let br = mock.lock().unwrap();
        let handles: Vec<u64> = {
            let mut h = Vec::new();
            let mut cur = br.ent_next(None);
            while let Some(id) = cur {
                h.push(id);
                cur = br.ent_next(Some(id));
            }
            h
        };
        let recs: Vec<Vec<(i16, DxfValue)>> = handles
            .into_iter()
            .map(|h| br.ent_get(h, None).unwrap())
            .collect();

        // 0: ELLIPSE
        assert_eq!(dxf_pt(&recs[0], 10), Some([110.0, 70.0, 0.0]));
        assert_eq!(dxf_pt(&recs[0], 11), Some([10.0, 0.0, 0.0]));
        // 1: RAY
        assert_eq!(dxf_pt(&recs[1], 10), Some([15.0, 15.0, 0.0]));
        assert_eq!(dxf_pt(&recs[1], 11), Some([1.0, 0.0, 0.0]));
        // 2: ATTRIB
        assert!((dxf_f64(&recs[2], 40).unwrap() - 6.0).abs() < 1e-9);
        // 3: TEXT (vla-AddText + vla-Rotate 0.5)
        assert!((dxf_f64(&recs[3], 50).unwrap() - 0.5).abs() < 1e-9);
        // 4: LWPOLYLINE (Move Z +7, TransformBy Z +3)
        assert!((dxf_f64(&recs[4], 38).unwrap() - 10.0).abs() < 1e-9);
        // 5: TEXT reflected across Y-axis: pi/4 -> 3*pi/4
        let expected_rot = 3.0 * std::f64::consts::FRAC_PI_4;
        assert!((dxf_f64(&recs[5], 50).unwrap() - expected_rot).abs() < 1e-9);
    }

    #[test]
    fn bbox_ignores_direction_vectors_and_uses_ellipse_axes() {
        let ellipse = vec![
            (0, DxfValue::Str("ELLIPSE".into())),
            (10, DxfValue::Point([100.0, 100.0, 0.0])),
            (11, DxfValue::Point([10.0, 0.0, 0.0])),
            (40, DxfValue::Real(0.5)),
        ];
        let b2 = get_entity_bbox(&ellipse).unwrap();
        assert!((b2[0] - 90.0).abs() < 1e-9 && (b2[1] - 95.0).abs() < 1e-9);
        assert!((b2[2] - 110.0).abs() < 1e-9 && (b2[3] - 105.0).abs() < 1e-9);
        let (min3, max3) = compute_entity_bbox(&ellipse);
        assert!((min3[0] - 90.0).abs() < 1e-9 && (min3[1] - 95.0).abs() < 1e-9);
        assert!((max3[0] - 110.0).abs() < 1e-9 && (max3[1] - 105.0).abs() < 1e-9);

        for kind in ["MTEXT", "RAY", "XLINE"] {
            let rec = vec![
                (0, DxfValue::Str(kind.into())),
                (10, DxfValue::Point([100.0, 100.0, 0.0])),
                (11, DxfValue::Point([1.0, 0.0, 0.0])),
            ];
            assert_eq!(get_entity_bbox(&rec), Some([100.0, 100.0, 100.0, 100.0]), "{kind}");
            assert_eq!(
                compute_entity_bbox(&rec),
                ([100.0, 100.0, 0.0], [100.0, 100.0, 0.0]),
                "{kind}"
            );
        }
    }

    #[test]
    fn scoped_vla_release_does_not_leak_across_tabs() {
        set_scope(101);
        mark_vla_released(VLA_DOC);
        assert!(is_vla_released(VLA_DOC));

        set_scope(102);
        assert!(!is_vla_released(VLA_DOC), "tab 101 release leaked to tab 102");

        set_scope(101);
        revive_vla_value(&Value::VlaObject(VLA_DOC));
        assert!(!is_vla_released(VLA_DOC), "re-acquiring VLA_DOC should revive it");

        mark_vla_released(VLA_APP);
        drop_scope(101);
        assert!(!is_vla_released(VLA_APP), "drop_scope must clear released set");
        drop_scope(102);
        set_scope(0);
    }

    #[test]
    fn scoped_prefs_and_dynamic_props_are_isolated_across_tabs() {
        set_scope(201);
        crate::activex_prefs::put_property(
            crate::activex_prefs::VLA_PREF_DRAFTING,
            "AUTOSNAPMARKERSIZE",
            &Value::Int(12),
        )
        .unwrap();
        let dyn_id = crate::activex_dynamic::intern_for_test(10, 1, "Width");

        set_scope(202);
        let default_sz = crate::activex_prefs::get_property(
            crate::activex_prefs::VLA_PREF_DRAFTING,
            "AUTOSNAPMARKERSIZE",
        )
        .unwrap();
        assert_eq!(default_sz, Value::Int(5));
        assert!(!crate::activex_dynamic::has_id_in_current_scope_for_test(dyn_id));

        set_scope(201);
        assert!(crate::activex_dynamic::has_id_in_current_scope_for_test(dyn_id));
        drop_scope(201);
        assert!(!crate::activex_dynamic::has_id_in_current_scope_for_test(dyn_id));
        let reset_sz = crate::activex_prefs::get_property(
            crate::activex_prefs::VLA_PREF_DRAFTING,
            "AUTOSNAPMARKERSIZE",
        )
        .unwrap();
        assert_eq!(reset_sz, Value::Int(5));
        drop_scope(202);
        set_scope(0);
    }

    #[test]
    fn vla_getxdata_and_setxdata_roundtrip_all_apps_and_clear() {
        let mock = std::sync::Arc::new(std::sync::Mutex::new(crate::mock::MockCadBridge::new()));
        let mut env = crate::create_cad_env(mock);
        let mut eval = |src: &str| -> Value {
            let exprs = lisp_core::parser::parse(src).unwrap();
            let mut out = Value::Nil;
            for e in exprs {
                out = lisp_core::eval::eval(&e, &mut env).unwrap();
            }
            out
        };

        let res = eval(
            r#"
            (progn
              (setq ent (entmakex '((0 . "LINE") (8 . "0") (10 0.0 0.0 0.0) (11 5.0 0.0 0.0))))
              (setq obj (vlax-ename->vla-object ent))
              ;; Missing app sets both output vars to nil
              (setq typ 'sentinel val 'sentinel)
              (vla-GetXData obj "APP1" 'typ 'val)
              (setq miss (list typ val))

              ;; SetXData with Variant(SafeArray) inputs (string, real, int, 3D point)
              (setq xt (vlax-make-variant
                         (vlax-safearray-fill
                           (vlax-make-safearray vlax-vbInteger '(0 . 4))
                           '(1001 1000 1040 1070 1010))))
              (setq xv (vlax-make-variant
                         (vlax-safearray-fill
                           (vlax-make-safearray vlax-vbVariant '(0 . 4))
                           (list "APP1" "hello" 2.5 42 (vlax-3d-point '(1.0 2.0 3.0))))))
              (vla-SetXData obj xt xv)

              ;; Add a second app and verify GetXData for APP1, "" (all), and clearing APP1
              (vla-SetXData obj '(1001 1000) '("APP2" "second"))
              (vla-GetXData obj "APP1" 't1 'v1)
              (setq t1_list (vlax-safearray->list t1))
              (setq v1_str (vlax-variant-value (cadr (vlax-safearray->list v1))))
              (setq v1_real (vlax-variant-value (caddr (vlax-safearray->list v1))))
              (setq v1_int (vlax-variant-value (nth 3 (vlax-safearray->list v1))))
              (setq v1_pt (vlax-safearray->list (vlax-variant-value (nth 4 (vlax-safearray->list v1)))))

              ;; Empty app name returns all apps
              (vla-GetXData obj "" 'tall 'vall)
              (setq all_len (length (vlax-safearray->list tall)))

              ;; Clearing APP1 via (1001) only removes APP1 while keeping APP2
              (vla-SetXData obj '(1001) '("APP1"))
              (vla-GetXData obj "APP1" 't1_after 'v1_after)
              (vla-GetXData obj "APP2" 't2_after 'v2_after)
              (list miss t1_list v1_str v1_real v1_int v1_pt all_len t1_after v1_after
                    (vlax-variant-value (cadr (vlax-safearray->list v2_after)))))
            "#,
        );
        assert_eq!(
            res.to_string(),
            r#"((nil nil) (1001 1000 1040 1070 1010) "hello" 2.5 42 (1.0 2.0 3.0) 7 nil nil "second")"#
        );
    }

    #[test]
    fn document_activespace_mspace_and_textstyles_roundtrip() {
        let mock = std::sync::Arc::new(std::sync::Mutex::new(crate::mock::MockCadBridge::new()));
        let mut env = crate::create_cad_env(mock);
        let mut eval = |src: &str| -> Value {
            let exprs = lisp_core::parser::parse(src).unwrap();
            let mut out = Value::Nil;
            for e in exprs {
                out = lisp_core::eval::eval(&e, &mut env).unwrap();
            }
            out
        };

        let res = eval(
            r#"
            (progn
              (setq doc (vla-get-ActiveDocument (vlax-get-acad-object)))
              ;; Default: TILEMODE=1 -> ActiveSpace=1 (model space)
              (setq s1 (vla-get-ActiveSpace doc))
              (vla-put-ActiveSpace doc 0)
              (setq s0 (vla-get-ActiveSpace doc))
              (vla-put-MSpace doc :vlax-false)
              (setq m0 (vla-get-MSpace doc))
              (vla-put-MSpace doc :vlax-true)
              (setq m1 (vla-get-MSpace doc))
              ;; TextStyles collection: Standard style is present and has Height
              (setq styles (vla-get-TextStyles doc))
              (setq names nil)
              (vlax-for ts styles (setq names (cons (vla-get-Name ts) names)))
              (setq std (vla-item styles "Standard"))
              ;; First-class vla-get/put function values (evaluated outside call head)
              (setq txt (vlax-ename->vla-object
                          (entmakex '((0 . "TEXT") (8 . "0") (10 0.0 0.0 0.0) (40 . 2.5) (1 . "Hi") (72 . 1) (73 . 2) (11 1.0 2.0 0.0)))))
              ((if t vla-put-TextAlignmentPoint vla-put-InsertionPoint) txt (vlax-3d-point '(7.0 8.0 0.0)))
              (setq tap (vlax-safearray->list (vlax-variant-value ((if t vla-get-TextAlignmentPoint vla-get-InsertionPoint) txt))))
              (list s1 s0 m0 m1 (vla-get-Count styles) (vla-get-Name std) (vla-get-Height std) (member "STANDARD" names) tap))
            "#,
        );
        assert_eq!(
            res.to_string(),
            r#"(1 0 :vlax-false :vlax-true 1 "STANDARD" 0.0 ("STANDARD") (7.0 8.0 0.0))"#
        );
    }

    /// MSpace enters a viewport the layout has, whatever its number, and
    /// leaves the Model tab alone.
    #[test]
    fn mspace_enters_a_viewport_of_the_layout() {
        let mock = std::sync::Arc::new(std::sync::Mutex::new(crate::mock::MockCadBridge::new()));
        let mut env = crate::create_cad_env(mock);
        let src = r#"
            (setvar "TILEMODE" 0) (setvar "CTAB" "Layout1") (setvar "CVPORT" 1)
            (foreach v '((9 "Layout2" 1) (6 "Layout1" 1) (3 "Layout1" 0) (4 "Layout1" 1) (1 "Layout1" 1))
              (entmake (list '(0 . "VIEWPORT") (cons 410 (cadr v)) (cons 68 (caddr v)) (cons 69 (car v)))))
            (setq doc (vla-get-ActiveDocument (vlax-get-acad-object)))
            (vla-put-MSpace doc :vlax-true)
            (setq in (getvar "CVPORT"))
            (vla-put-MSpace doc :vlax-false)
            (setq out (getvar "CVPORT"))
            (setvar "TILEMODE" 1) (setvar "CVPORT" 3)
            (vla-put-MSpace doc :vlax-true)
            (list in out (getvar "CVPORT")
              (vl-catch-all-error-p (vl-catch-all-apply 'vla-put-MSpace (list doc :vlax-false))))
        "#;
        let mut out = Value::Nil;
        for e in lisp_core::parser::parse(src).unwrap() {
            out = lisp_core::eval::eval(&e, &mut env).unwrap();
        }
        assert_eq!(out.to_string(), "(4 1 3 T)");
    }
}
