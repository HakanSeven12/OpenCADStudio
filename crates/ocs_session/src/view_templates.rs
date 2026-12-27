//! View templates: named sets of layer rules, kept in the drawing, that the
//! linked viewports follow.
//!
//! The templates are one XRECORD in the named-object dictionary. A link is an
//! XRECORD in the viewport's extension dictionary: the template, and for each
//! layer what the template last set there. A viewport that shows something
//! else was changed by the user, a command or another program, and keeps it
//! (an exception); a layer the link does not list is new, and the rules apply
//! to it. What the templates write is ordinary viewport data, so every program
//! shows it.
//!
//! These functions change layers, objects and entities together, so a caller
//! that wants one undo step takes a snapshot first.

use document::entities::EntityCommon;
use document::objects::{
    Dictionary, KnownXRecordKind, ObjectType, XRecord, XRecordEntry, XRecordValue,
};
use document::{Document, EntityType, Handle};
use ocs_model::wildcard::{fold_name, wildcard_match};
use rustc_hash::{FxHashMap, FxHashSet};

/// The entry of the templates in the named-object dictionary.
const TEMPLATES: &str = "OCS_VIEW_TEMPLATES";
/// The entry of the link in a viewport's extension dictionary.
const LINK: &str = "OCS_VIEW_TEMPLATE";

/// One thing a viewport can show of a layer in its own way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Property {
    Frozen,
    Color,
    Linetype,
    Lineweight,
    Transparency,
}

impl Property {
    pub const ALL: [Self; 5] = [
        Self::Frozen,
        Self::Color,
        Self::Linetype,
        Self::Lineweight,
        Self::Transparency,
    ];

    /// The layer override that holds the property, with the name of its
    /// record; `None` for the freeze, which is the viewport's own.
    fn layer_override(self) -> Option<(KnownXRecordKind, &'static str)> {
        use KnownXRecordKind as Kind;
        Some(match self {
            Self::Frozen => return None,
            Self::Color => (
                Kind::LayerViewportColorOverride,
                "ADSK_XREC_LAYER_COLOR_OVR",
            ),
            Self::Linetype => (
                Kind::LayerViewportLinetypeOverride,
                "ADSK_XREC_LAYER_LINETYPE_OVR",
            ),
            Self::Lineweight => (
                Kind::LayerViewportLineweightOverride,
                "ADSK_XREC_LAYER_LINEWT_OVR",
            ),
            Self::Transparency => (
                Kind::LayerViewportAlphaOverride,
                "ADSK_XREC_LAYER_ALPHA_OVR",
            ),
        })
    }

    /// The group code of the property in the templates and the links.
    fn code(self) -> i32 {
        match self {
            Self::Frozen => 290,
            Self::Color => 420,
            Self::Linetype => 340,
            Self::Lineweight => 91,
            Self::Transparency => 440,
        }
    }
}

/// How a layer shows in a viewport; `None` where nothing is said. Colour,
/// lineweight and transparency are packed as the layer overrides store them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Settings {
    pub frozen: Option<bool>,
    pub color: Option<i32>,
    pub linetype: Option<Handle>,
    pub lineweight: Option<i32>,
    pub transparency: Option<i32>,
}

impl Settings {
    pub fn get(&self, property: Property) -> Option<XRecordValue> {
        match property {
            Property::Frozen => self.frozen.map(XRecordValue::Bool),
            Property::Color => self.color.map(XRecordValue::Int32),
            Property::Linetype => self.linetype.map(XRecordValue::Handle),
            Property::Lineweight => self.lineweight.map(XRecordValue::Int32),
            Property::Transparency => self.transparency.map(XRecordValue::Int32),
        }
    }

    /// Sets `property`; a value of another type clears it.
    pub fn set(&mut self, property: Property, value: Option<XRecordValue>) {
        let number = value.as_ref().and_then(XRecordValue::as_i32);
        match property {
            Property::Frozen => self.frozen = value.and_then(|value| value.as_bool()),
            Property::Color => self.color = number,
            Property::Linetype => self.linetype = value.and_then(|value| value.as_handle()),
            Property::Lineweight => self.lineweight = number,
            Property::Transparency => self.transparency = number,
        }
    }

    /// A layer a rule shows and a layer no rule freezes look the same.
    fn as_shown(self) -> Self {
        Self {
            frozen: self.frozen.filter(|frozen| *frozen),
            ..self
        }
    }

    fn write(&self, entries: &mut Vec<XRecordEntry>) {
        for property in Property::ALL {
            entries.extend(
                self.get(property)
                    .map(|value| XRecordEntry::new(property.code(), value)),
            );
        }
    }

    fn read(&mut self, entry: &XRecordEntry) {
        if let Some(property) = Property::ALL.into_iter().find(|p| p.code() == entry.code) {
            self.set(property, Some(entry.value.clone()));
        }
    }
}

/// What the layers whose name matches `pattern` show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rule {
    pub pattern: String,
    /// `frozen: Some(false)` shows a layer that an upper rule freezes.
    pub settings: Settings,
}

impl Rule {
    /// Whether the rule is for the layer `name`: `*` and `?`, without regard
    /// to case. `E-*` is also for the layer `plan|E-LITE` of an xref; a
    /// pattern with a `|` names one xref's layers.
    pub fn matches(&self, name: &str) -> bool {
        let own = if self.pattern.contains('|') {
            name
        } else {
            own_name(name)
        };
        wildcard_match(own, &self.pattern)
    }
}

/// The name of a layer without the xref it comes from.
fn own_name(name: &str) -> &str {
    name.rsplit('|').next().unwrap_or(name)
}

/// What the lower rules leave of a rule on one layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    No,
    /// The rule at this index sets some of the same properties.
    Partly(usize),
    /// Lower rules set every property; the one at this index is among them.
    Fully(usize),
}

/// For each of `rules`, the layers it matches, as indexes in `names`, and
/// what the lower rules take over there.
pub fn matched_layers(rules: &[Rule], names: &[String]) -> Vec<Vec<(usize, Taken)>> {
    // A template made from a layer state has a rule for each layer, so a
    // pattern without a wildcard is looked up and not compared with each name.
    let mut full: FxHashMap<String, Vec<usize>> = FxHashMap::default();
    let mut own: FxHashMap<String, Vec<usize>> = FxHashMap::default();
    for (index, name) in names.iter().enumerate() {
        full.entry(fold_name(name)).or_default().push(index);
        own.entry(fold_name(own_name(name)))
            .or_default()
            .push(index);
    }
    // The lowest rule that sets each property of each layer.
    let mut winners = vec![[None; Property::ALL.len()]; names.len()];
    let mut matched: Vec<Vec<(usize, Taken)>> = Vec::with_capacity(rules.len());
    for (index, rule) in rules.iter().enumerate().rev() {
        let layers: Vec<usize> = if rule.pattern.contains(['*', '?']) {
            (0..names.len())
                .filter(|layer| rule.matches(&names[*layer]))
                .collect()
        } else {
            let by_name = if rule.pattern.contains('|') {
                &full
            } else {
                &own
            };
            by_name
                .get(&fold_name(&rule.pattern))
                .cloned()
                .unwrap_or_default()
        };
        matched.push(
            layers
                .into_iter()
                .map(|layer| (layer, take(rule, index, &mut winners[layer])))
                .collect(),
        );
    }
    matched.reverse();
    matched
}

/// Enters the rule at `index` in the `winners` of one layer, from the lowest
/// rule up, and says what was taken already.
fn take(rule: &Rule, index: usize, winners: &mut [Option<usize>; Property::ALL.len()]) -> Taken {
    let mut lower = None;
    let mut left = false;
    for (property, winner) in Property::ALL.into_iter().zip(winners) {
        if rule.settings.get(property).is_none() {
            continue;
        }
        match winner {
            Some(winner) => lower = lower.or(Some(*winner)),
            None => {
                *winner = Some(index);
                left = true;
            }
        }
    }
    match lower {
        Some(lower) if left => Taken::Partly(lower),
        Some(lower) => Taken::Fully(lower),
        None => Taken::No,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ViewTemplate {
    /// What the links name, so a renamed template keeps them ([`new_id`]).
    pub id: i64,
    pub name: String,
    /// The name of the scale of the viewports, when the template sets it.
    pub scale: Option<String>,
    /// From the top to the bottom of the list. The lower rule wins, for each
    /// property on its own.
    pub rules: Vec<Rule>,
}

impl ViewTemplate {
    /// What the rules say about the layer `name`.
    pub fn settings_for(&self, name: &str) -> Settings {
        let mut settings = Settings::default();
        for rule in self.rules.iter().filter(|rule| rule.matches(name)) {
            for property in Property::ALL {
                if let Some(value) = rule.settings.get(property) {
                    settings.set(property, Some(value));
                }
            }
        }
        settings
    }
}

/// A viewport's link to its template.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Link {
    pub template: i64,
    /// The scale the template last set, in paper units per model unit.
    pub scale: Option<f64>,
    /// Each layer the template has seen, by handle so that a renamed layer
    /// stays known, and what the template last set there. In handle order.
    pub layers: Vec<(Handle, Settings)>,
}

/// What a link or an update did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The viewports written to.
    pub changed: Vec<Handle>,
    /// The settings a viewport had of its own that a rule took over.
    pub replaced: usize,
    /// The layers whose overrides changed in some viewport, for the redraw.
    pub restyled: Vec<Handle>,
}

pub fn templates_record(doc: &Document) -> Option<Handle> {
    match doc.objects.get(&doc.header.named_objects_dict_handle)? {
        ObjectType::Dictionary(root) => root.get(TEMPLATES),
        _ => None,
    }
}

/// The drawing's templates, in the order they were stored.
pub fn templates(doc: &Document) -> Vec<ViewTemplate> {
    let Some(ObjectType::XRecord(record)) = templates_record(doc).and_then(|h| doc.objects.get(&h))
    else {
        return Vec::new();
    };
    let mut templates: Vec<ViewTemplate> = Vec::new();
    for entry in &record.entries {
        if let (300, XRecordValue::String(name)) = (entry.code, &entry.value) {
            templates.push(ViewTemplate {
                name: name.clone(),
                ..Default::default()
            });
            continue;
        }
        let Some(template) = templates.last_mut() else {
            continue;
        };
        match (entry.code, &entry.value) {
            (160, XRecordValue::Int64(id)) => template.id = *id,
            (301, XRecordValue::String(scale)) => template.scale = Some(scale.clone()),
            (302, XRecordValue::String(pattern)) => {
                template.rules.push(Rule {
                    pattern: pattern.clone(),
                    ..Default::default()
                });
            }
            _ => {
                if let Some(rule) = template.rules.last_mut() {
                    rule.settings.read(entry);
                }
            }
        }
    }
    templates
}

/// Writes the templates back, or removes the record when there are none. The
/// viewports follow at the next [`update`].
pub fn store(doc: &mut Document, templates: &[ViewTemplate]) {
    let root = doc.header.named_objects_dict_handle;
    let existing = templates_record(doc);
    if templates.is_empty() {
        if let Some(handle) = existing {
            doc.objects.remove(&handle);
            if let Some(ObjectType::Dictionary(root)) = doc.objects.get_mut(&root) {
                root.remove(TEMPLATES);
            }
        }
        return;
    }
    let mut entries = Vec::new();
    for template in templates {
        entries.push(XRecordEntry::string(300, &template.name));
        entries.push(XRecordEntry::new(160, XRecordValue::Int64(template.id)));
        entries.extend(
            template
                .scale
                .iter()
                .map(|scale| XRecordEntry::string(301, scale)),
        );
        for rule in &template.rules {
            entries.push(XRecordEntry::string(302, &rule.pattern));
            rule.settings.write(&mut entries);
        }
    }
    let handle = existing.unwrap_or_else(|| doc.allocate_handle());
    let mut record = XRecord::new();
    record.handle = handle;
    record.owner = root;
    record.reactors = vec![root];
    record.entries = entries;
    record.synchronize_object_references();
    doc.objects.insert(handle, ObjectType::XRecord(record));
    if let Some(ObjectType::Dictionary(root)) = doc.objects.get_mut(&root) {
        root.insert(TEMPLATES, handle);
    }
}

/// The templates to store after an editor changed `base` into `edited`, when
/// the drawing holds `stored` by now: a template that the editor did not touch
/// stays as another command left it.
pub fn merged(
    stored: Vec<ViewTemplate>,
    base: &[ViewTemplate],
    edited: &[ViewTemplate],
) -> Vec<ViewTemplate> {
    let find = |all: &[ViewTemplate], id| all.iter().position(|template| template.id == id);
    let mut merged = stored;
    merged.retain(|template| {
        find(base, template.id).is_none() || find(edited, template.id).is_some()
    });
    for template in edited {
        if find(base, template.id).is_some_and(|index| base[index] == *template) {
            continue;
        }
        match find(&merged, template.id) {
            Some(index) => merged[index] = template.clone(),
            None => merged.push(template.clone()),
        }
    }
    merged
}

/// An ID that no template of this or another drawing has. A viewport keeps its
/// link when another program copies it into another drawing, and must not
/// follow a template there that only happens to have the same number.
pub fn new_id() -> i64 {
    let digits: String = crate::block_authoring::new_guid()
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(15)
        .collect();
    i64::from_str_radix(&digits, 16).unwrap_or_default()
}

/// The link's record. Read from the viewport's own dictionary handle:
/// `Document::xrecord` walks every object for a viewport that has none.
fn link_record(doc: &Document, common: &EntityCommon) -> Option<Handle> {
    match doc.objects.get(&common.xdictionary_handle?)? {
        ObjectType::Dictionary(dictionary) => dictionary.get(LINK),
        _ => None,
    }
}

/// The link of `viewport`, when it follows a template.
pub fn link_of(doc: &Document, viewport: Handle) -> Option<Link> {
    let record = link_record(doc, doc.get_entity(viewport)?.common())?;
    let ObjectType::XRecord(record) = doc.objects.get(&record)? else {
        return None;
    };
    let mut link = Link::default();
    for entry in &record.entries {
        match (entry.code, &entry.value) {
            (160, XRecordValue::Int64(id)) => link.template = *id,
            (40, XRecordValue::Double(scale)) => link.scale = Some(*scale),
            (330, XRecordValue::Handle(layer)) => link.layers.push((*layer, Settings::default())),
            _ => {
                if let Some((_, settings)) = link.layers.last_mut() {
                    settings.read(entry);
                }
            }
        }
    }
    Some(link)
}

fn store_link(doc: &mut Document, viewport: Handle, link: &Link) {
    let mut entries = vec![XRecordEntry::new(160, XRecordValue::Int64(link.template))];
    entries.extend(link.scale.map(|scale| XRecordEntry::double(40, scale)));
    for (layer, settings) in &link.layers {
        entries.push(XRecordEntry::handle(330, *layer));
        settings.write(&mut entries);
    }
    doc.ensure_xrecord(viewport, LINK);
    if let Some(record) = doc.xrecord_mut(viewport, LINK) {
        record.entries = entries;
        record.entries_complete = true;
        record.synchronize_object_references();
    }
}

/// Removes the record `key` from the extension dictionary of `owner`.
fn remove_record(doc: &mut Document, owner: Handle, key: &str) {
    let Some(dictionary) = doc.extension_dictionary_handle(owner) else {
        return;
    };
    if let Some(ObjectType::Dictionary(dictionary)) = doc.objects.get_mut(&dictionary) {
        if let Some(record) = dictionary.remove(key) {
            doc.objects.remove(&record);
        }
    }
}

/// The viewports that follow the template `id`, in handle order.
pub fn linked_viewports(doc: &Document, id: i64) -> Vec<Handle> {
    let mut viewports: Vec<Handle> = doc
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Viewport(viewport) => Some(viewport.common.handle),
            _ => None,
        })
        .filter(|viewport| link_of(doc, *viewport).is_some_and(|link| link.template == id))
        .collect();
    viewports.sort_unstable();
    viewports
}

/// Makes `viewport` follow the template `id` and applies it. A rule wins over
/// what the viewport shows at its first link; settings no rule speaks of stay,
/// as exceptions. A viewport that followed another template keeps its
/// exceptions. `None` when there is no such viewport or template.
pub fn link(doc: &mut Document, viewport: Handle, id: i64) -> Option<Outcome> {
    let Some(EntityType::Viewport(_)) = doc.get_entity(viewport) else {
        return None;
    };
    let template = templates(doc)
        .into_iter()
        .find(|template| template.id == id)?;
    Some(apply(doc, &template, &[viewport], None).0)
}

/// Drops the link of `viewport`, which stays as it looks.
pub fn unlink(doc: &mut Document, viewport: Handle) -> bool {
    let linked = link_of(doc, viewport).is_some();
    if linked {
        remove_record(doc, viewport, LINK);
    }
    linked
}

/// Drops the links of viewports that came from another drawing: they name its
/// template and its layers.
pub fn unlink_all(doc: &mut Document, viewports: impl IntoIterator<Item = Handle>) {
    for viewport in viewports {
        unlink(doc, viewport);
    }
}

/// Notes the scale the template last gave `viewport`. Returns whether that is
/// new. The caller sets the scale itself, which needs the scale list.
pub fn set_link_scale(doc: &mut Document, viewport: Handle, scale: Option<f64>) -> bool {
    let Some(mut link) = link_of(doc, viewport).filter(|link| link.scale != scale) else {
        return false;
    };
    link.scale = scale;
    store_link(doc, viewport, &link);
    true
}

/// Removes the template `id`. Its viewports stay as they look.
pub fn delete(doc: &mut Document, id: i64) -> bool {
    let mut left = templates(doc);
    let before = left.len();
    left.retain(|template| template.id != id);
    if left.len() == before {
        return false;
    }
    store(doc, &left);
    for viewport in linked_viewports(doc, id) {
        remove_record(doc, viewport, LINK);
    }
    true
}

/// Applies the template `id` to every viewport that follows it.
pub fn update(doc: &mut Document, id: i64) -> Outcome {
    let Some(template) = templates(doc)
        .into_iter()
        .find(|template| template.id == id)
    else {
        return Outcome::default();
    };
    let viewports = linked_viewports(doc, id);
    apply(doc, &template, &viewports, None).0
}

/// Whether the drawing has templates. One lookup, for the callers that ask at
/// each edit.
pub fn has_templates(doc: &Document) -> bool {
    templates_record(doc).is_some()
}

/// Applies the templates to `layers`, which a command added or renamed. All
/// other layers stay as they are until the next [`update`]. `changed` has only
/// the viewports that show something else than before.
pub fn follow_layers(doc: &mut Document, layers: &FxHashSet<Handle>) -> Outcome {
    let mut all = Outcome::default();
    for template in templates(doc) {
        let viewports = linked_viewports(doc, template.id);
        if viewports.is_empty() {
            continue;
        }
        let (one, shown) = apply(doc, &template, &viewports, Some(layers));
        all.changed.extend(shown);
        all.replaced += one.replaced;
        all.restyled.extend(one.restyled);
    }
    all
}

/// How many layers a rule speaks of that a viewport of its template has not
/// seen yet: they came with an xref or from another program.
pub fn waiting_layers(doc: &Document) -> usize {
    let mut waiting: FxHashSet<Handle> = FxHashSet::default();
    for template in templates(doc) {
        let viewports = linked_viewports(doc, template.id);
        if viewports.is_empty() {
            continue;
        }
        let mut ruled = rules_by_layer(doc, &template, None);
        ruled.retain(|(_, rule)| rule.as_shown() != Settings::default());
        for link in viewports.iter().filter_map(|one| link_of(doc, *one)) {
            let seen: FxHashSet<Handle> = link.layers.iter().map(|(layer, _)| *layer).collect();
            let new = ruled.iter().map(|(layer, _)| *layer);
            waiting.extend(new.filter(|layer| !seen.contains(layer)));
        }
    }
    waiting.len()
}

/// Where `viewport` shows something else than its template last set.
pub fn exceptions(doc: &Document, viewport: Handle) -> Vec<(Handle, Property)> {
    differences(doc, viewport)
        .into_iter()
        .flat_map(|(layer, shown, set)| {
            Property::ALL
                .into_iter()
                .filter(move |property| shown.get(*property) != set.get(*property))
                .map(move |property| (layer, property))
        })
        .collect()
}

/// Takes `viewport` back to what its template last set, apart from the scale.
pub fn reset(doc: &mut Document, viewport: Handle) -> Outcome {
    let changes = [(viewport, differences(doc, viewport))];
    let changed = changes.iter().filter(|(_, changes)| !changes.is_empty());
    let outcome = Outcome {
        changed: changed.map(|(viewport, _)| *viewport).collect(),
        replaced: 0,
        restyled: restyled(&changes),
    };
    write(doc, &changes);
    outcome
}

/// A layer of a viewport, what the viewport shows, and what it should show.
type Change = (Handle, Settings, Settings);

/// The layers of the drawing that do not show in `viewport` as its link says.
fn differences(doc: &Document, viewport: Handle) -> Vec<Change> {
    let Some(link) = link_of(doc, viewport) else {
        return Vec::new();
    };
    let shown = Shown::of(doc, &[viewport]);
    let layers: FxHashSet<Handle> = doc.layers.iter().map(|layer| layer.handle).collect();
    link.layers
        .into_iter()
        .filter(|(layer, _)| layers.contains(layer))
        .map(|(layer, set)| (layer, shown.settings(viewport, layer), set))
        .filter(|(_, shown, set)| shown != set)
        .collect()
}

/// What some viewports show of the layers, read in one pass: each question to
/// a layer's override record goes through the overrides of every viewport.
struct Shown {
    overrides: FxHashMap<(Handle, Handle), Settings>,
    frozen: FxHashSet<(Handle, Handle)>,
}

impl Shown {
    fn of(doc: &Document, viewports: &[Handle]) -> Self {
        let mut frozen = FxHashSet::default();
        for viewport in viewports {
            if let Some(EntityType::Viewport(entity)) = doc.get_entity(*viewport) {
                frozen.extend(entity.frozen_layers.iter().map(|layer| (*viewport, *layer)));
            }
        }
        let wanted: FxHashSet<Handle> = viewports.iter().copied().collect();
        let mut overrides: FxHashMap<(Handle, Handle), Settings> = FxHashMap::default();
        for layer in doc.layers.iter() {
            for property in Property::ALL {
                let Some((kind, _)) = property.layer_override() else {
                    continue;
                };
                for (viewport, value) in doc.layer_viewport_overrides(layer.handle, kind) {
                    if wanted.contains(&viewport) {
                        overrides
                            .entry((viewport, layer.handle))
                            .or_default()
                            .set(property, Some(value));
                    }
                }
            }
        }
        Self { overrides, frozen }
    }

    fn settings(&self, viewport: Handle, layer: Handle) -> Settings {
        let mut settings = self
            .overrides
            .get(&(viewport, layer))
            .copied()
            .unwrap_or_default();
        settings.frozen = self.frozen.contains(&(viewport, layer)).then_some(true);
        settings
    }
}

/// What the rules of `template` give each layer, or each of `only`, in handle
/// order.
fn rules_by_layer(
    doc: &Document,
    template: &ViewTemplate,
    only: Option<&FxHashSet<Handle>>,
) -> Vec<(Handle, Settings)> {
    let linetypes: FxHashSet<Handle> = doc
        .line_types
        .iter()
        .map(|linetype| linetype.handle)
        .collect();
    let mut rules: Vec<(Handle, Settings)> = doc
        .layers
        .iter()
        .filter(|layer| !layer.handle.is_null())
        .filter(|layer| only.is_none_or(|only| only.contains(&layer.handle)))
        .map(|layer| {
            let mut settings = template.settings_for(&layer.name);
            // A linetype purged since the rule was made.
            settings.linetype = settings
                .linetype
                .filter(|linetype| linetypes.contains(linetype));
            (layer.handle, settings)
        })
        .collect();
    rules.sort_unstable_by_key(|(layer, _)| *layer);
    rules
}

/// Applies `template` to `viewports` and makes them follow it. With `only`, to
/// those layers alone: the links keep what they say of the others. Returns also
/// the viewports that show something else than before.
fn apply(
    doc: &mut Document,
    template: &ViewTemplate,
    viewports: &[Handle],
    only: Option<&FxHashSet<Handle>>,
) -> (Outcome, Vec<Handle>) {
    let rules = rules_by_layer(doc, template, only);
    let shown = Shown::of(doc, viewports);
    let mut outcome = Outcome::default();
    let mut all_changes = Vec::with_capacity(viewports.len());
    for &viewport in viewports {
        let old = link_of(doc, viewport);
        let seen: FxHashMap<Handle, Settings> = old
            .iter()
            .flat_map(|link| link.layers.iter().copied())
            .collect();
        let mut link = Link {
            template: template.id,
            scale: old.as_ref().and_then(|link| link.scale),
            layers: Vec::with_capacity(rules.len()),
        };
        let mut changes: Vec<Change> = Vec::new();
        for (layer, rule) in &rules {
            let set = rule.as_shown();
            let shows = shown.settings(viewport, *layer);
            let mut target = shows;
            for property in Property::ALL {
                let (now, new) = (shows.get(property), set.get(property));
                let follows = match seen.get(layer) {
                    Some(last) => now == last.get(property),
                    None => rule.get(property).is_some(),
                };
                if follows {
                    if !seen.contains_key(layer) && now.is_some() && now != new {
                        outcome.replaced += 1;
                    }
                    target.set(property, new);
                }
            }
            if target != shows {
                changes.push((*layer, shows, target));
            }
            link.layers.push((*layer, set));
        }
        if let (Some(only), Some(old)) = (only, &old) {
            let others = old.layers.iter().filter(|(layer, _)| !only.contains(layer));
            link.layers.extend(others.copied());
            link.layers.sort_unstable_by_key(|(layer, _)| *layer);
        }
        // Only a new layer or a new value of the template changes a viewport,
        // and both change the link.
        if old.as_ref() != Some(&link) {
            store_link(doc, viewport, &link);
            outcome.changed.push(viewport);
        }
        all_changes.push((viewport, changes));
    }
    write(doc, &all_changes);
    outcome.restyled = restyled(&all_changes);
    let shown = all_changes
        .iter()
        .filter(|(_, changes)| !changes.is_empty())
        .map(|(viewport, _)| *viewport)
        .collect();
    (outcome, shown)
}

/// The layers with a changed override, in handle order.
fn restyled(all_changes: &[(Handle, Vec<Change>)]) -> Vec<Handle> {
    let mut layers: Vec<Handle> = all_changes
        .iter()
        .flat_map(|(_, changes)| changes)
        .filter(|(_, shows, target)| {
            Settings {
                frozen: target.frozen,
                ..*shows
            } != *target
        })
        .map(|(layer, ..)| *layer)
        .collect();
    layers.sort_unstable();
    layers.dedup();
    layers
}

/// Makes each viewport show what its changes say.
fn write(doc: &mut Document, all_changes: &[(Handle, Vec<Change>)]) {
    let overridden: FxHashSet<Handle> = all_changes
        .iter()
        .flat_map(|(_, changes)| changes)
        .filter(|(_, _, target)| {
            Settings {
                frozen: None,
                ..*target
            } != Settings::default()
        })
        .map(|(layer, ..)| *layer)
        .collect();
    give_dictionaries(doc, overridden);

    for (viewport, changes) in all_changes {
        for (layer, shows, target) in changes {
            for property in Property::ALL {
                let Some((kind, key)) = property.layer_override() else {
                    continue;
                };
                let value = target.get(property);
                if value == shows.get(property) {
                    continue;
                }
                match value {
                    Some(value) => {
                        doc.set_layer_viewport_override(*layer, kind, *viewport, value);
                    }
                    None => remove_override(doc, *layer, key, *viewport),
                }
            }
        }
        let freeze: FxHashMap<Handle, Option<bool>> = changes
            .iter()
            .filter(|(_, shows, target)| shows.frozen != target.frozen)
            .map(|(layer, _, target)| (*layer, target.frozen))
            .collect();
        if freeze.is_empty() {
            continue;
        }
        if let Some(EntityType::Viewport(entity)) = doc.get_entity_mut(*viewport) {
            entity
                .frozen_layers
                .retain(|layer| !freeze.contains_key(layer));
            let frozen = changes.iter().map(|(layer, ..)| *layer);
            entity
                .frozen_layers
                .extend(frozen.filter(|layer| freeze.get(layer) == Some(&Some(true))));
        }
    }
}

/// Gives each of `layers` an extension dictionary. The document makes one at a
/// layer's first override too, but walks every object to look for it, for each
/// layer again: half a second for 2,000 layers among 100,000 objects.
fn give_dictionaries(doc: &mut Document, layers: FxHashSet<Handle>) {
    if layers.is_empty() {
        return;
    }
    let owned = doc.owned_dictionaries();
    let mut layers: Vec<Handle> = layers.into_iter().collect();
    // New handles in the same order each time.
    layers.sort_unstable();
    for layer in layers {
        let dictionary = doc
            .extension_dictionary_handle_in(layer, &owned)
            .unwrap_or_else(|| {
                let mut dictionary = Dictionary::new();
                dictionary.handle = doc.allocate_handle();
                dictionary.owner = layer;
                dictionary.hard_owner = true;
                let handle = dictionary.handle;
                doc.objects
                    .insert(handle, ObjectType::Dictionary(dictionary));
                handle
            });
        doc.set_extension_dictionary(layer, dictionary);
    }
}

/// Removes what `viewport` has in the override record `key` of `layer`, and
/// the record with its last override.
fn remove_override(doc: &mut Document, layer: Handle, key: &str, viewport: Handle) {
    let Some(record) = doc.xrecord_mut(layer, key) else {
        return;
    };
    remove_viewport(&mut record.entries, viewport);
    record.entries_complete = true;
    record.synchronize_object_references();
    if record.entries.is_empty() {
        remove_record(doc, layer, key);
    }
}

/// An override is a viewport (335) and its value, in a section between two 102
/// entries. A section may hold several viewports, and goes when it is empty.
fn remove_viewport(entries: &mut Vec<XRecordEntry>, viewport: Handle) {
    let brace = |entry: &XRecordEntry, brace: char| {
        entry.code == 102
            && entry
                .value
                .as_string()
                .is_some_and(|text| text.starts_with(brace))
    };
    let mut kept: Vec<XRecordEntry> = Vec::with_capacity(entries.len());
    let mut removing = false;
    for entry in entries.drain(..) {
        match entry.code {
            335 => removing = entry.value.as_handle() == Some(viewport),
            102 => removing = false,
            _ => {}
        }
        if removing {
            continue;
        }
        if brace(&entry, '}') && kept.last().is_some_and(|last| brace(last, '{')) {
            kept.pop();
        } else {
            kept.push(entry);
        }
    }
    *entries = kept;
}

#[cfg(test)]
mod tests;
