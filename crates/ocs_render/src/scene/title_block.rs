//! Title blocks on the layouts: the block of a design, its references, their
//! values and the scale they show. The caller opens the undo step.

use std::collections::BTreeMap;

use document::entities::Insert;
use document::objects::ObjectType;
use document::tables::normalize_name;
use document::types::Vector3;
use document::{EntityType, Handle};
use glam::DVec2;
use ocs_model::title_block::block::{self, Logo, LAYER};
use ocs_model::title_block::change::{carry, Change, Values};
use ocs_model::title_block::layout::{layout, Layout, Rect};
use ocs_model::title_block::{Design, Source};
use ocs_session::copy_entities::single_line_width;

use super::plan_sheets::SheetView;
use super::{ChangeKind, Scene};
use crate::entities::{field, text_start};
use crate::{t, tf};

/// The narrowest a text gets to fit its cell.
const NARROWEST: f64 = 0.7;
/// The scale of a sheet that shows no model.
const NO_SCALE: &str = "NTS";
/// The field that shows the annotation scale of its first object.
const SCALE_CODE: &str = r"\AcObjProp Object(%<\_ObjIdx 0>%).AnnotationScale";

/// A title block on a layout.
#[derive(Clone, Debug, PartialEq)]
pub struct TitleSheet {
    pub layout: String,
    pub insert: Handle,
    pub block: String,
    pub values: Values,
    /// The scale of the sheet's viewports; none without a cell for it.
    pub scale: Option<String>,
}

impl TitleSheet {
    /// The scale the sheet shows, when it is a wrong one.
    pub fn wrong_scale<'a>(&'a self, layout: &Layout) -> Option<&'a str> {
        // "As noted" can be there in another language.
        let words = |scale: &str| {
            !scale.trim().is_empty()
                && scale != NO_SCALE
                && !scale.contains(|c: char| c.is_numeric())
        };
        let right = self.scale.as_ref()?;
        scale_tags(layout)
            .filter_map(|tag| self.values.get(&tag))
            .find(|shown| *shown != right && !(words(shown) && words(right)))
            .map(String::as_str)
    }
}

/// Where a title block goes.
#[derive(Clone, Debug, PartialEq)]
pub struct TitlePlace<'a> {
    pub layout: &'a str,
    /// The layout is not in the drawing yet.
    pub new: bool,
    /// Gives a layout that is there the page of the design.
    pub page: bool,
    pub block: &'a str,
    pub values: &'a Values,
}

fn attribute_values(insert: &Insert) -> Values {
    let own = insert.attributes.iter();
    own.map(|own| (own.tag.to_uppercase(), own.get_value().to_string()))
        .collect()
}

fn scale_tags(layout: &Layout) -> impl Iterator<Item = String> + '_ {
    layout
        .values
        .iter()
        .filter(|value| value.source == Source::Scale)
        .map(|value| value.tag.to_uppercase())
}

/// `n` with no more than three decimals.
fn short(n: f64) -> String {
    let text = format!("{n:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The scale that shows a model unit `one` times smaller, as "1:20" or "2:1".
fn ratio(one: f64) -> String {
    if one >= 1.0 - 1e-9 {
        format!("1:{}", short(one))
    } else {
        format!("{}:1", short(1.0 / one))
    }
}

/// `n` or the next larger number with two digits, such as 130 for 123.
fn round_up(n: f64) -> f64 {
    let step = 10_f64.powf(n.log10().floor() - 1.0);
    // Below 10 the digits are after the point: go by whole numbers there.
    let step = if n >= 1.0 { step.max(1.0) } else { step };
    (n / step - 1e-9).ceil() * step
}

impl Scene {
    /// Why no title block can change now.
    pub fn title_block_barrier(&self) -> Option<String> {
        if self.block_edit.block_edit_block.is_some() {
            return Some(t!("Close the block editor first.").into_owned());
        }
        let layer = self.session.document.layers.get(LAYER);
        let locked = layer.is_some_and(|layer| layer.is_locked() || layer.is_frozen())
            || self
                .title_inserts()
                .iter()
                .chain(&self.title_inserts_of(true))
                .any(|(_, insert)| self.is_layer_locked(insert.common.handle));
        locked.then(|| {
            tf!(
                "Unlock and thaw layer \"{}\" first: the title blocks are on it.",
                LAYER
            )
            .into_owned()
        })
    }

    /// The references to the title blocks of the program, by layout. `loose`
    /// asks for the others: those in the model and in other blocks.
    fn title_inserts_of(&self, loose: bool) -> Vec<(String, Insert)> {
        let document = &self.session.document;
        let blocks: Vec<String> = block::designs(document)
            .into_iter()
            .map(|(name, _)| normalize_name(&name))
            .collect();
        if blocks.is_empty() {
            return Vec::new();
        }
        let owners: BTreeMap<Handle, &str> = document
            .objects
            .values()
            .filter_map(|object| match object {
                ObjectType::Layout(layout) if layout.name != "Model" => {
                    Some((layout.block_record, layout.name.as_str()))
                }
                _ => None,
            })
            .collect();
        let mut found: Vec<(String, Insert)> = document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::Insert(insert)
                    if blocks.contains(&normalize_name(&insert.block_name)) =>
                {
                    let owner = insert.common.owner_handle;
                    let place = match (owners.get(&owner), loose) {
                        (Some(layout), false) => layout.to_string(),
                        (None, true) => {
                            let mut blocks = document.block_records.iter();
                            let own = blocks.find(|own| own.handle == owner);
                            own.map(|own| own.name.as_str())
                                .filter(|name| !name.starts_with('*'))
                                .unwrap_or("Model")
                                .to_string()
                        }
                        _ => return None,
                    };
                    Some((place, insert.clone()))
                }
                _ => None,
            })
            .collect();
        let order = self.layout_names();
        found.sort_by_key(|(layout, insert)| {
            let tab = order.iter().position(|name| name == layout);
            (tab, insert.common.handle)
        });
        found
    }

    fn title_inserts(&self) -> Vec<(String, Insert)> {
        self.title_inserts_of(false)
    }

    /// The title blocks that are on no layout. A change of the design reaches
    /// them too. `layout` is the block they are in.
    pub fn loose_title_blocks(&self) -> Vec<TitleSheet> {
        self.title_inserts_of(true)
            .into_iter()
            .map(|(name, insert)| TitleSheet {
                layout: name,
                insert: insert.common.handle,
                values: attribute_values(&insert),
                block: insert.block_name,
                scale: None,
            })
            .collect()
    }

    /// The title blocks on the layouts, in the order of the tabs.
    pub fn title_sheets(&self) -> Vec<TitleSheet> {
        let layouts: BTreeMap<String, Layout> = block::designs(&self.session.document)
            .into_iter()
            .filter_map(|(name, design)| Some((normalize_name(&name), layout(&design.ok()?).ok()?)))
            .collect();
        let views = self.scaled_viewports();
        self.title_inserts()
            .into_iter()
            .map(|(name, insert)| {
                let own = layouts.get(&normalize_name(&insert.block_name));
                let scaled = own.is_some_and(|own| scale_tags(own).next().is_some());
                TitleSheet {
                    scale: scaled.then(|| self.scale_of(&views, insert.common.owner_handle).0),
                    layout: name,
                    insert: insert.common.handle,
                    values: attribute_values(&insert),
                    block: insert.block_name,
                }
            })
            .collect()
    }

    /// The scale of layout `name` as its title block should show it, with the
    /// viewport whose annotation scale says the same.
    pub fn sheet_scale(&self, name: &str) -> (String, Option<Handle>) {
        match self.paper_layout(name) {
            Some(layout) => self.scale_of(&self.scaled_viewports(), layout.block_record),
            None => (NO_SCALE.to_string(), None),
        }
    }

    /// The viewports that show the model, with their scales, by the block of
    /// their layout.
    fn scaled_viewports(&self) -> BTreeMap<Handle, Vec<(Handle, f64)>> {
        let document = &self.session.document;
        let mut found: BTreeMap<Handle, Vec<(Handle, f64)>> = BTreeMap::new();
        for entity in document.entities() {
            let EntityType::Viewport(vp) = entity else {
                continue;
            };
            if vp.status.is_off || Self::is_sheet_viewport(document, vp) {
                continue;
            }
            let handle = vp.common.handle;
            if let Some(scale) = self.viewport_effective_scale(handle) {
                if scale.is_finite() && scale > 0.0 {
                    let own = found.entry(vp.common.owner_handle).or_default();
                    own.push((handle, scale));
                }
            }
        }
        found
    }

    fn scale_of(
        &self,
        views: &BTreeMap<Handle, Vec<(Handle, f64)>>,
        owner: Handle,
    ) -> (String, Option<Handle>) {
        let scales = views.get(&owner).map_or(&[][..], Vec::as_slice);
        let Some((first, scale)) = scales.first().copied() else {
            return (NO_SCALE.to_string(), None);
        };
        let equal = |other: f64| (other / scale - 1.0).abs() < 1e-6;
        if !scales.iter().all(|(_, other)| equal(*other)) {
            return (t!("As noted").into_owned(), None);
        }
        let listed = self.scale_list();
        let own = self.viewport_annotation_scale_name(first).filter(|own| {
            listed
                .iter()
                .any(|(name, _, factor)| name == own && equal(*factor))
        });
        if let Some(own) = own {
            // A field reads one viewport, and another one can change alone.
            let field = (scales.len() == 1).then_some(first);
            return (own, field);
        }
        let known = self
            .mview_scales()
            .into_iter()
            .find(|(_, factor)| equal(*factor))
            .map(|(name, _)| name);
        let name = known.unwrap_or_else(|| ratio(self.default_scale_unit_factor() / scale));
        (name, None)
    }

    /// Makes block `name` of `design`, or makes it again. The references
    /// follow with ATTSYNC.
    pub fn write_title_block(
        &mut self,
        name: &str,
        design: &Design,
        logo: Option<&Logo>,
    ) -> Result<(), String> {
        let parts = layout(design).map_err(|error| error.message())?;
        let entities =
            block::entities(&self.session.document, design, &parts, logo).map_err(|_| {
                t!("The design has too many cells to be kept. Remove some.").into_owned()
            })?;
        self.ensure_sheet_layer(LAYER);
        block::remove_fields(&mut self.session.document, name);
        self.redefine_block_raw(name, Vector3::ZERO, entities)?;
        block::finish(&mut self.session.document, name, design, &parts);
        Ok(())
    }

    /// Gives the attributes of the references to `name` the tags of a changed
    /// design, so that ATTSYNC finds their values. One that is not shared any
    /// more keeps what it shows, without its field.
    pub fn follow_title_change(&mut self, name: &str, change: &Change, new: &Layout) {
        let typed: Vec<String> = new
            .values
            .iter()
            .filter(|value| value.source.code().is_none())
            .map(|value| value.tag.to_uppercase())
            .collect();
        let all = [self.title_inserts(), self.title_inserts_of(true)].concat();
        for (_, insert) in all {
            if !block::same_block(&insert.block_name, name) {
                continue;
            }
            let mut plain = Vec::new();
            if let Some(EntityType::Insert(own)) =
                self.session.document.get_entity_mut(insert.common.handle)
            {
                own.attributes.retain_mut(|attribute| {
                    let to = change.tags.get(&attribute.tag.to_uppercase());
                    if to.is_none_or(|to| typed.contains(to)) {
                        plain.push(attribute.common.handle);
                    }
                    if let Some(to) = to {
                        attribute.tag.clone_from(to);
                    }
                    to.is_some()
                });
            }
            for handle in plain {
                self.session.document.remove_text_field(handle);
            }
        }
    }

    /// Puts a title block on a layout and returns its reference. One that is
    /// there goes, and its values with the same names come along.
    pub fn place_title_block(
        &mut self,
        place: &TitlePlace,
        design: &Design,
    ) -> Result<Handle, String> {
        let parts = layout(design).map_err(|error| error.message())?;
        if place.new {
            self.add_layout(place.layout)
                .map_err(|error| format!("{}: {error}", place.layout))?;
        }
        let page = DVec2::from(design.sheet.size_mm());
        if place.new || self.layout_page_mm(place.layout).is_none() {
            self.set_sheet_page(place.layout, page, place.new);
        } else if place.page {
            self.resize_sheet_page(place.layout, page);
        }
        let mut values = Values::new();
        let mut old = Vec::new();
        for (name, insert) in self.title_inserts() {
            if name == place.layout {
                old.push(insert.common.handle);
                let entities = self.session.document.entities_in_block(&insert.block_name);
                let own = block::design_of(entities).and_then(Result::ok);
                if let Some(own) = own.and_then(|own| layout(&own).ok()) {
                    values.extend(carry(&own, &parts, &attribute_values(&insert)).0);
                }
            }
        }
        values.extend(place.values.clone());
        for handle in &old {
            self.drop_attribute_fields(*handle);
        }
        self.erase_entities(&old);

        let sheet = self.paper_layout(place.layout).ok_or_else(|| {
            tf!("Layout \"{}\" is not in the drawing.", place.layout).into_owned()
        })?;
        let (unit, origin) = Self::paper_frame(sheet);
        let mut insert = Insert::new(place.block, Vector3::new(origin.x, origin.y, 0.0));
        insert.common.layer = LAYER.to_string();
        insert.common.owner_handle = sheet.block_record;
        // The block is in the units of the design, and the page keeps its own.
        let scale = design.sheet.units.to_mm(1.0) * unit;
        insert.set_scale_unchecked(scale, scale, scale);
        let typed: Vec<String> = parts
            .values
            .iter()
            .filter(|value| value.source.is_typed())
            .map(|value| value.tag.to_uppercase())
            .collect();
        insert.attributes =
            Self::attributes_from_definitions(&self.session.document, &insert, |own| {
                let tag = own.tag.to_uppercase();
                typed.contains(&tag).then(|| values.get(&tag).cloned())?
            });
        self.ensure_sheet_layer(LAYER);
        let handle = self.add_entity(EntityType::Insert(insert));
        let hosts = field::attach_attribute_fields(&mut self.session.document, handle);
        field::update_fields(&mut self.session.document, 32, Some(&hosts));
        if place.new {
            self.title_viewport(place.layout, design, parts.free);
        }
        self.refresh_title_scales(&[(handle, &parts)]);
        self.fit_title_values(handle, &parts);
        Ok(handle)
    }

    fn drop_attribute_fields(&mut self, insert: Handle) {
        let Some(EntityType::Insert(own)) = self.session.document.get_entity(insert) else {
            return;
        };
        let attributes: Vec<Handle> = own.attributes.iter().map(|a| a.common.handle).collect();
        for attribute in attributes {
            self.session.document.remove_text_field(attribute);
        }
    }

    /// The first viewport of a new layout: all of the model in `free`, at the
    /// largest scale of the list that shows it all.
    fn title_viewport(&mut self, name: &str, design: &Design, free: Rect) {
        let Some((unit, _)) = self.paper_layout(name).map(Self::paper_frame) else {
            return;
        };
        let mm = design.sheet.units.to_mm(1.0);
        let gap = 5.0_f64.min(free.w.min(free.h) * mm * 0.1);
        let size = DVec2::new(free.w, free.h) * mm - DVec2::splat(2.0 * gap);
        let centre = DVec2::new(free.x + free.w / 2.0, free.y + free.h / 2.0) * mm;
        let extents = self.model_extents_for_save().map(|(min, max)| {
            let (min, max) = (min.truncate(), max.truncate());
            ((min + max) / 2.0, max - min)
        });
        let (target, scale, factor) = match extents {
            Some((target, model)) if model.is_finite() && model.max_element() > 1e-9 => {
                let most = (size * unit / model.max(DVec2::splat(1e-9))).min_element();
                let listed = self
                    .mview_scales()
                    .into_iter()
                    .filter(|(_, factor)| *factor <= most * (1.0 + 1e-9))
                    .max_by(|a, b| a.1.total_cmp(&b.1));
                let (scale, factor) = listed.unwrap_or_else(|| {
                    let one = self.default_scale_unit_factor();
                    let times = round_up(one / most);
                    (ratio(times), one / times)
                });
                (target, scale, factor)
            }
            // With nothing to show yet the view stays free to move.
            _ => (
                DVec2::ZERO,
                "1:1".to_string(),
                self.default_scale_unit_factor(),
            ),
        };
        let view = SheetView {
            centre,
            size,
            target,
            twist: 0.0,
            factor: factor / unit,
            scale: &scale,
        };
        let placed = self.place_sheet_viewport(name, None, &view);
        if let (None, Some(handle)) = (extents, placed) {
            if let Some(EntityType::Viewport(vp)) = self.session.document.get_entity_mut(handle) {
                vp.status.locked = false;
            }
        }
    }

    /// Writes `values` on the title block `insert`. They are plain text.
    pub fn set_title_values(&mut self, insert: Handle, values: &[(String, String)]) {
        let Some(EntityType::Insert(own)) = self.session.document.get_entity(insert) else {
            return;
        };
        let found: Vec<(usize, Handle, &String)> = own
            .attributes
            .iter()
            .enumerate()
            .filter_map(|(n, own)| {
                let (_, value) = values
                    .iter()
                    .find(|(tag, _)| tag.eq_ignore_ascii_case(&own.tag))?;
                Some((n, own.common.handle, value))
            })
            .collect();
        for (_, handle, _) in &found {
            self.session.document.remove_text_field(*handle);
        }
        if let Some(EntityType::Insert(own)) = self.session.document.get_entity_mut(insert) {
            for (n, _, value) in found {
                own.attributes[n].set_value(value.clone());
            }
        }
        self.bump_entities(&[(insert, ChangeKind::Modified)]);
    }

    /// Updates the fields on the title blocks `inserts`.
    pub fn refresh_title_fields(&mut self, inserts: &[Handle]) {
        let document = &self.session.document;
        let hosts: Vec<Handle> = inserts
            .iter()
            .filter_map(|insert| match document.get_entity(*insert) {
                Some(EntityType::Insert(own)) => Some(&own.attributes),
                _ => None,
            })
            .flatten()
            .map(|own| own.common.handle)
            .collect();
        if !hosts.is_empty() {
            self.update_fields(32, Some(&hosts));
        }
    }

    /// Updates the fields on all title blocks of the layouts.
    pub fn refresh_all_title_fields(&mut self) {
        let inserts: Vec<Handle> = self
            .title_inserts()
            .iter()
            .map(|(_, insert)| insert.common.handle)
            .collect();
        self.refresh_title_fields(&inserts);
    }

    /// Makes title blocks show the scale of the viewports of their sheets: a
    /// field with one viewport, else a text. `sheets` has them with their
    /// parts.
    pub fn refresh_title_scales(&mut self, sheets: &[(Handle, &Layout)]) {
        let views = self.scaled_viewports();
        let mut hosts = Vec::new();
        for (insert, parts) in sheets {
            let tags: Vec<String> = scale_tags(parts).collect();
            let owner = match self.session.document.get_entity(*insert) {
                Some(EntityType::Insert(own)) if !tags.is_empty() => own.common.owner_handle,
                _ => continue,
            };
            let (scale, viewport) = self.scale_of(&views, owner);
            let values: Vec<_> = tags
                .iter()
                .map(|tag| (tag.clone(), scale.clone()))
                .collect();
            self.set_title_values(*insert, &values);
            let Some(viewport) = viewport else {
                continue;
            };
            let own: Vec<Handle> = match self.session.document.get_entity(*insert) {
                Some(EntityType::Insert(own)) => own
                    .attributes
                    .iter()
                    .filter(|own| tags.contains(&own.tag.to_uppercase()))
                    .map(|own| own.common.handle)
                    .collect(),
                _ => Vec::new(),
            };
            for host in own {
                let field = (SCALE_CODE.to_string(), vec![viewport]);
                field::set_text_field(&mut self.session.document, host, Some(field), &scale);
                hosts.push(host);
            }
        }
        if !hosts.is_empty() {
            self.update_fields(32, Some(&hosts));
        }
    }

    /// Makes the values of `insert` narrower where their cell asks for it, and
    /// returns the tags of those that still do not fit.
    pub fn fit_title_values(&mut self, insert: Handle, parts: &Layout) -> Vec<String> {
        let document = &self.session.document;
        let Some(before) = document.get_entity(insert).cloned() else {
            return Vec::new();
        };
        let mut after = before.clone();
        let EntityType::Insert(own) = &mut after else {
            return Vec::new();
        };
        let scale = own.x_scale().abs();
        let mut long = Vec::new();
        for attribute in &mut own.attributes {
            let tag = attribute.tag.to_uppercase();
            let Some(value) = parts.values.iter().find(|v| v.tag.to_uppercase() == tag) else {
                continue;
            };
            let room = value.label.width * scale;
            let width = single_line_width(
                document,
                attribute.get_value(),
                &attribute.text_style,
                attribute.height,
                1.0,
            );
            let factor = if width > room { room / width } else { 1.0 };
            if factor < NARROWEST {
                long.push(value.tag.clone());
            }
            attribute.width_factor = factor.max(NARROWEST);
        }
        text_start::follow_edit(document, Some(&before), &mut after);
        if before != after {
            if let Some(entity) = self.session.document.get_entity_mut(insert) {
                *entity = after;
            }
            self.bump_entities(&[(insert, ChangeKind::Modified)]);
        }
        long
    }
}
