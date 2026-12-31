//! What a drawing says about how the parts of a body look: a display
//! configuration names a set of representations, a style or an object may hold
//! properties of its own for each of them, and a part may take its colour
//! from its material.

use super::hatch::Hatch;
use super::{arch_object, object_record};
use crate::entities::proxy_graphics::{ProxyColor, ProxyStyle, LT_BYBLOCK, LT_BYLAYER};
use document::classes::aec::{AecRecord, AecValue};
use document::types::{Color, Handle};
use document::{Document, EntityType};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;

/// The colour of a part of a body; `None` where it is that of the object.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paint {
    pub color: Option<Color>,
    pub layer: Option<String>,
}

/// The representations a drawing shows its models by.
#[derive(Default)]
pub struct Look {
    representations: Vec<Handle>,
    /// The records read so far: the parts of many objects share theirs.
    records: RefCell<FxHashMap<Handle, Option<Rc<AecRecord>>>>,
}

/// Among the parts of a material, its body seen in space.
const MATERIAL_BODY: usize = 2;

impl Look {
    /// The representations a view of `viewport` shows where it does not look
    /// along one of the directions that have a set of their own.
    // ponytail: the model view does not say which configuration it shows
    // here, so it takes that of a layout's viewport, or the most common set.
    pub fn new(document: &Document, viewport: Option<Handle>) -> Self {
        Self::of(document, viewport, default_set)
    }

    /// The representations the drawing shows seen from above.
    pub(super) fn plan(document: &Document) -> Self {
        Self::of(document, None, plan_set)
    }

    fn of(document: &Document, viewport: Option<Handle>, set_of: fn(&Document, Handle) -> Option<Handle>) -> Self {
        let configuration = |entity: &EntityType| {
            let EntityType::Viewport(viewport) = entity else { return None };
            viewport
                .common
                .extended_data
                .records()
                .iter()
                .filter(|record| record.application_name == "AECBASE")
                .flat_map(|record| &record.values)
                .find_map(|value| match value {
                    document::xdata::XDataValue::Handle(handle) => set_of(document, *handle),
                    _ => None,
                })
        };
        let set = viewport
            .and_then(|handle| configuration(document.get_entity(handle)?))
            .or_else(|| document.entities().find_map(configuration))
            .or_else(|| {
                let mut sets: Vec<Handle> = document.objects.keys().filter_map(|h| set_of(document, *h)).collect();
                sets.sort_unstable();
                sets.chunk_by(|a, b| a == b).max_by_key(|same| same.len()).map(|same| same[0])
            });
        let representations = set
            .and_then(|set| object_record(document, set))
            .and_then(|record| {
                let all = record.body()?.all("representation");
                Some(all.filter_map(|value| if let AecValue::Reference(h, _) = value { Some(*h) } else { None }).collect())
            })
            .unwrap_or_default();
        Self { representations, ..Self::default() }
    }

    /// How the part `index` looks that the representation of the class
    /// `class` shows of an object: by the properties of the first of `owners`
    /// that has some, or by those of the representation. `None` for a part
    /// that is not shown.
    pub(super) fn part(
        &self,
        document: &Document,
        owners: &[&AecRecord],
        class: &str,
        index: usize,
        material: Option<Handle>,
    ) -> Option<Paint> {
        let Some(part) = self.component(document, owners, class, index) else {
            return Some(Paint::default());
        };
        if part.integer("visible") == Some(0) {
            return None;
        }
        if by_material(&part) {
            let material = material.and_then(|handle| self.record(document, handle));
            let body = material
                .and_then(|material| self.component(document, &[&material], "AEC_DISP_REP_MATERIAL", MATERIAL_BODY));
            if let Some(body) = body {
                return Some(paint(document, &body));
            }
        }
        Some(paint(document, &part))
    }

    fn record(&self, document: &Document, handle: Handle) -> Option<Rc<AecRecord>> {
        let read = || object_record(document, handle).map(Rc::new);
        self.records.borrow_mut().entry(handle).or_insert_with(read).clone()
    }

    fn component(&self, document: &Document, owners: &[&AecRecord], class: &str, index: usize) -> Option<AecRecord> {
        let record = self.properties(document, owners, class)?;
        find(&record, &|record| record.items("components").nth(index).cloned())
    }

    fn properties(&self, document: &Document, owners: &[&AecRecord], class: &str) -> Option<Rc<AecRecord>> {
        let representation = *self
            .representations
            .iter()
            .find(|handle| arch_object(document, **handle).is_some_and(|object| object.dxf_name == class))?;
        let own = owners.iter().find_map(|owner| own_properties(owner, representation));
        let properties = match own {
            Some(properties) => properties,
            None => find(&*self.record(document, representation)?, &|record| record.reference("properties"))?,
        };
        self.record(document, properties)
    }

    /// How the part `index` of the properties the representation of the class
    /// `class` shows in plan is drawn. `None` for a part that is not shown.
    fn plan_style(
        &self,
        document: &Document,
        owners: &[&AecRecord],
        class: &str,
        place: Place,
        material: Option<Handle>,
    ) -> Option<ProxyStyle> {
        /// Among the parts of a material, its lines in plan.
        const MATERIAL_PLAN: Place = Place::Outline(0);
        let find_part = |owners: &[&AecRecord], class: &str, place: Place| {
            find(&*self.properties(document, owners, class)?, &|record| match place {
                Place::Outline(index) => record.items("components").nth(index).cloned(),
                Place::List(list, index) => parts(record, list)?.nth(index).cloned(),
                Place::Alone => owned(record, "AecDispCompEnt").next().cloned(),
            })
        };
        let Some(mut part) = find_part(owners, class, place) else {
            return Some(ProxyStyle::default());
        };
        if part.integer("visible") == Some(0) {
            return None;
        }
        if by_material(&part) {
            let material = material.and_then(|handle| self.record(document, handle));
            let own = material.and_then(|material| find_part(&[&material], "AEC_DISP_REP_MATERIAL", MATERIAL_PLAN));
            if let Some(own) = own {
                if own.integer("visible") == Some(0) {
                    return None;
                }
                part = own;
            }
        }
        Some(proxy_style(document, &part))
    }

    /// How the lines of the parts of a door or window look in plan, by
    /// [`PlanPart`]; `None` for those not shown.
    pub(super) fn opening_styles(&self, document: &Document, owners: &[&AecRecord], class: &str) -> PlanStyles {
        // The leaf, the frame, the way it swings and the glass of a door; the
        // sash, the frame and the glass of a window.
        let (representation, parts) = match class {
            "AEC_DOOR" => ("AEC_DISP_REP_DOOR_PLAN", [0, 1, 3, 4]),
            _ => ("AEC_DISP_REP_WINDOW_PLAN", [1, 0, 3, 2]),
        };
        let [leaf, frame, swing, glass] =
            parts.map(|index| self.plan_style(document, owners, representation, Place::Outline(index), None));
        // The lines of the wall that run on across a window are its sill.
        let face = self.plan_style(document, owners, "AEC_DISP_REP_WINDOW_SILL_PLAN", Place::Alone, None);
        PlanStyles([leaf, frame, swing, glass, face])
    }

    /// How the outline of each layer of a wall of this `height` looks in
    /// plan; `None` for a layer that is not shown.
    pub(super) fn wall_styles(
        &self,
        document: &Document,
        owners: &[&AecRecord],
        layers: impl Iterator<Item = (usize, Option<Handle>)>,
        height: f64,
    ) -> Vec<Option<ProxyStyle>> {
        // A wall below the cut has a look of its own, in the third list.
        let below = self.cut_plane(document, owners).is_some_and(|cut| height <= cut);
        layers
            .map(|(index, material)| {
                let place = if below { Place::List(2, 0) } else { Place::Outline(index) };
                self.plan_style(document, owners, WALL_PLAN, place, material)
            })
            .collect()
    }

    /// The height a wall is cut at in plan.
    fn cut_plane(&self, document: &Document, owners: &[&AecRecord]) -> Option<f64> {
        find(&*self.properties(document, owners, WALL_PLAN)?, &|record| {
            let _parts = parts(record, 1)?;
            record.fields.iter().find_map(|field| if let AecValue::Real(cut) = field.value { Some(cut) } else { None })
        })
    }

    /// The hatch of a part of a wall in plan, by the wall or its style
    /// (`owners`) or by the drawing: of the layer `layer`, or with `None` the
    /// one over the whole wall. `None` where there is none, and for a wall of
    /// this `height` that ends below the height a plan is cut at.
    pub(super) fn wall_hatch(
        &self,
        document: &Document,
        owners: &[&AecRecord],
        layer: Option<(usize, Option<Handle>)>,
        height: f64,
    ) -> Option<Hatch> {
        /// The layers that can have a hatch; the one of the whole wall is next.
        const LAYERS: usize = 20;
        /// Among the hatches of a material, the one seen in plan; those of a
        /// section and of a surface come before it.
        const MATERIAL_PLAN: usize = 2;
        let (index, material) = layer.unwrap_or((LAYERS, None));
        let properties = self.properties(document, owners, WALL_PLAN)?;
        if height <= self.cut_plane(document, owners)? {
            return None;
        }
        let part = find(&properties, &|record| parts(record, 1)?.nth(index).cloned())?;
        if part.integer("visible") == Some(0) {
            return None;
        }
        if by_material(&part) {
            if let Some(material) = material.and_then(|handle| self.record(document, handle)) {
                let own = self.properties(document, &[&material], "AEC_DISP_REP_MATERIAL")?;
                let part = find(&own, &|record| parts(record, 1)?.nth(MATERIAL_PLAN).cloned())?;
                return (part.integer("visible") != Some(0)).then(|| Hatch::read(document, &part))?;
            }
        }
        Hatch::read(document, &part)
    }
}

/// Whether a part looks as the material of its object says.
fn by_material(part: &AecRecord) -> bool {
    const BY_MATERIAL: i32 = 2;
    part.integer("by_material").is_some_and(|by| by & BY_MATERIAL != 0)
}

/// The representation of a wall in plan.
const WALL_PLAN: &str = "AEC_DISP_REP_WALL_PLAN";

/// The parts of a door or window that draw lines in plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PlanPart {
    Leaf,
    Frame,
    Swing,
    Glass,
    Face,
}

/// The looks of the parts, in the order of [`PlanPart`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PlanStyles([Option<ProxyStyle>; 5]);

impl PlanStyles {
    pub(super) fn of(&self, part: PlanPart) -> Option<ProxyStyle> {
        self.0[part as usize]
    }
}

impl Default for PlanStyles {
    fn default() -> Self {
        Self([Some(ProxyStyle::default()); 5])
    }
}

/// Where a set of properties holds a part.
#[derive(Clone, Copy)]
enum Place {
    /// Among the outlines.
    Outline(usize),
    /// In which of its lists, and where in it: for walls and materials the
    /// hatches come after the outlines.
    List(usize, usize),
    /// In none: the first by itself.
    Alone,
}

/// The parts in the list `list` of a set of properties.
fn parts(record: &AecRecord, list: usize) -> Option<impl Iterator<Item = &AecRecord>> {
    Some(owned(record, "AecImpArray").nth(list)?.all("item").filter_map(inner))
}

/// The records of the class `class` that `record` holds.
fn owned<'a>(record: &'a AecRecord, class: &'a str) -> impl Iterator<Item = &'a AecRecord> {
    record.fields.iter().filter_map(|field| inner(&field.value)).filter(move |inner| inner.class_name == class)
}

fn inner(value: &AecValue) -> Option<&AecRecord> {
    match value {
        AecValue::Object(inner) | AecValue::Optional(Some(inner)) => Some(inner),
        _ => None,
    }
}

/// The first that `read` finds in `record` or the records in it.
fn find<T>(record: &AecRecord, read: &dyn Fn(&AecRecord) -> Option<T>) -> Option<T> {
    read(record).or_else(|| {
        record.fields.iter().find_map(|field| match &field.value {
            AecValue::Object(inner) | AecValue::Optional(Some(inner)) => find(inner, read),
            _ => None,
        })
    })
}

/// The properties an object or style holds for a representation.
fn own_properties(owner: &AecRecord, representation: Handle) -> Option<Handle> {
    find(owner, &|record| {
        (record.class_name == "AecOverrideDispProps" && record.reference("representation") == Some(representation))
            .then(|| record.reference("properties"))?
    })
}

/// The set a configuration shows from above.
fn plan_set(document: &Document, configuration: Handle) -> Option<Handle> {
    let object = arch_object(document, configuration).filter(|object| object.dxf_name == "AEC_DISP_REP_CONFIG")?;
    let record = object.native_record().ok()?;
    let body = record.body()?;
    // The sets that have a direction come after the default one, then the
    // directions in the same order.
    let mut fields = body.fields.iter().map(|field| &field.value);
    fields.find(|value| matches!(value, AecValue::Reference(..)))?;
    let Some(AecValue::Long(count)) = fields.next() else { return None };
    let sets: Vec<&AecValue> = fields.by_ref().take(usize::try_from(*count).ok()?).collect();
    let above = fields
        .filter_map(|value| if let AecValue::Point(way) = value { Some(way) } else { None })
        .take(sets.len())
        .position(|way| way.z > 0.999);
    match above.map(|k| sets[k]) {
        Some(AecValue::Reference(set, _)) => Some(*set),
        _ => body.reference("default_set"),
    }
}

/// The set a configuration shows from anywhere its other sets do not.
fn default_set(document: &Document, configuration: Handle) -> Option<Handle> {
    let object = arch_object(document, configuration).filter(|object| object.dxf_name == "AEC_DISP_REP_CONFIG")?;
    object.native_record().ok()?.body()?.reference("default_set")
}

/// The colour of a part. On layer 0 a part is on the layer of its object.
/// Everything a part says about the lines it draws.
pub(super) fn proxy_style(document: &Document, part: &AecRecord) -> ProxyStyle {
    let paint = paint(document, part);
    let layer = paint.layer.and_then(|name| document.layers.iter().position(|layer| layer.name == name));
    let is = |name: &str, other: &str| name.eq_ignore_ascii_case(other);
    let own = part
        .reference("linetype")
        .and_then(|handle| document.line_types.iter().find(|linetype| linetype.handle == handle))
        .map_or("ByLayer", |linetype| linetype.name.as_str());
    let linetype = if is(own, "ByBlock") {
        LT_BYBLOCK
    } else {
        let named = document.line_types.iter().filter(|lt| !is(&lt.name, "ByLayer") && !is(&lt.name, "ByBlock"));
        let index = named.map(|lt| lt.name.as_str()).position(|name| is(name, own));
        index.and_then(|index| u32::try_from(index).ok()).unwrap_or(LT_BYLAYER)
    };
    ProxyStyle {
        color: match paint.color {
            None | Some(Color::ByBlock | Color::None) => ProxyColor::ByBlock,
            Some(Color::ByLayer) => ProxyColor::ByLayer,
            Some(Color::Index(index)) => ProxyColor::Aci(index),
            Some(Color::Rgb { r, g, b }) => ProxyColor::Rgb(r, g, b),
        },
        layer: layer.and_then(|index| u32::try_from(index).ok()),
        lineweight: part.integer("line_weight").and_then(|w| i16::try_from(w).ok()).unwrap_or(-1),
        linetype,
    }
}

fn paint(document: &Document, part: &AecRecord) -> Paint {
    let color = part.fields.iter().find(|field| field.name.starts_with("color")).and_then(|field| match &field.value {
        // The first byte says what kind of colour the others give.
        AecValue::Color(index, value, ..) => Some(match value.to_be_bytes() {
            [0xC0, ..] => Color::ByLayer,
            [0xC1, ..] => Color::ByBlock,
            [0xC2, r, g, b] => Color::Rgb { r, g, b },
            [0xC3, .., index] => Color::from_index(i16::from(index)),
            _ => Color::from_index(*index),
        }),
        AecValue::Short(index) => Some(Color::from_index(*index)),
        _ => None,
    });
    let layer = part
        .reference("layer")
        .and_then(|handle| document.layers.iter().find(|layer| layer.handle == handle))
        .map(|layer| layer.name.clone())
        .filter(|name| name != "0");
    match color {
        // As its object, whatever the layer.
        None | Some(Color::ByBlock) => Paint::default(),
        color => Paint { color, layer },
    }
}
