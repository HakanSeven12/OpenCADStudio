use super::helpers::entity_type_label;
use super::{OpenCADStudio, VARIES_LABEL};
use crate::io::linetypes;
use crate::scene::model::object::{GripDef, PropValue};
use crate::scene::view::dispatch;
use crate::t;
use crate::ui;
use document::types::{Transform, Vector3};
use document::{Entity, EntityType, Handle};

mod commit;
mod entity_sections;
mod grips;
mod panel;
#[cfg(test)]
mod tests;

/// Above this many selected objects the Properties panel skips per-entity
/// property aggregation (which is O(n) per row, plus an O(n²) group filter) and
/// shows a count-only summary instead. Bulk edits still go through the ribbon.
const MAX_PROP_AGGREGATE: usize = 2_000;

/// Below this many selected entities the rayon hop plus the per-worker
/// thread-state transplant cost more than the parallel build saves, so the
/// fold stays sequential (byte-for-byte the pre-parallel behavior).
const PARALLEL_AGGREGATE_MIN: usize = 32;

/// Entities built per parallel wave. Chunking keeps the "nothing in common
/// left to narrow" early-exit effective: once the intersection empties, at
/// most one wave of builds is ever wasted.
const PARALLEL_AGGREGATE_CHUNK: usize = 256;

/// Cap the total number of selection grips at
/// [`crate::app::settings::MAX_SELECTED_GRIPS`], keeping entity order with
/// non-midpoint (vertex/stretch) grips first. Below the cap both vecs are
/// returned untouched, so existing selections are identical. The parallel
/// `handles` vec is truncated in lockstep with `grips`.
///
/// `pub` (not private) so the `cargo bench` harness (external crate) measures
/// the real function as `ui_grip_budget`.
pub fn apply_grip_budget(
    mut grips: Vec<GripDef>,
    mut handles: Vec<Handle>,
) -> (Vec<GripDef>, Vec<Handle>) {
    debug_assert_eq!(
        grips.len(),
        handles.len(),
        "grips/handles are parallel vecs built in lockstep"
    );
    if grips.len() > crate::app::settings::MAX_SELECTED_GRIPS {
        // Vertex budget: one dense polyline can emit ~2 grips/vertex past the
        // object-count gate above. Keep entity order; non-midpoint (stretch)
        // grips first, midpoints fill the remainder.
        let cap = crate::app::settings::MAX_SELECTED_GRIPS;
        let mut idx: Vec<usize> = (0..grips.len()).collect();
        idx.sort_by_key(|&j| grips[j].is_midpoint); // false (vertex) first; stable
        idx.truncate(cap);
        idx.sort_unstable(); // restore entity order for determinism
        let keep: rustc_hash::FxHashSet<usize> = idx.into_iter().collect();
        let mut kept_grips = Vec::with_capacity(cap);
        let mut kept_handles = Vec::with_capacity(cap);
        for (j, (grip, handle)) in grips.into_iter().zip(handles).enumerate() {
            if keep.contains(&j) {
                kept_grips.push(grip);
                kept_handles.push(handle);
            }
        }
        grips = kept_grips;
        handles = kept_handles;
    }
    (grips, handles)
}

fn visual_style_properties_text(style: &document::objects::VisualStyle) -> String {
    style
        .properties
        .iter()
        .enumerate()
        .map(|(index, property)| {
            format!(
                "{}: {:?} (enabled {})",
                index, property.value, property.enabled
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Marks the rows of [`view_frame_rows`].
const VIEW_FRAME_FIELD: &str = "view_frame";

/// The centre and size of the current view, as the panel lists them while
/// nothing is selected: the active model tile's, or in a layout the entered
/// viewport's, else the sheet's. Lengths read the thread's unit context.
fn view_frame_rows(
    scene: &crate::scene::Scene,
    ucs: &super::helpers::UcsXform,
) -> Vec<crate::scene::model::object::Property> {
    use crate::entities::common::{format_length, ro_prop};
    let entered = scene.session.active_viewport.and_then(|handle| {
        match scene.session.document.get_entity(handle) {
            Some(EntityType::Viewport(vp)) => {
                Some((scene.camera_for_viewport(handle)?, vp.width, vp.height))
            }
            _ => None,
        }
    });
    let (camera, width, height) = entered.unwrap_or_else(|| {
        let (width, height) = scene.selection.borrow().view.vp_size;
        let tile = scene.active_model_tile_bounds(width, height);
        let camera = scene.view_state.camera.borrow().clone();
        (camera, f64::from(tile.width), f64::from(tile.height))
    });
    let aspect = if height > 0.0 { width / height } else { 1.0 };
    let view_height = f64::from(camera.ortho_size()) * 2.0;
    // The centre is where the line of sight meets the UCS plane; a view along
    // that plane keeps the point it looks at.
    let mut center = ucs.to_ucs(camera.target);
    let sight = ucs.vec_to_ucs((camera.rotation * glam::Vec3::Z).as_dvec3());
    if sight.z.abs() > 1e-6 {
        center -= sight * (center.z / sight.z);
        center.z = 0.0;
    }
    [
        (t!("Center X"), center.x),
        (t!("Center Y"), center.y),
        (t!("Center Z"), center.z),
        (t!("Height"), view_height),
        (t!("Width"), view_height * aspect),
    ]
    .into_iter()
    .map(|(label, value)| ro_prop(label.as_ref(), VIEW_FRAME_FIELD, format_length(value)))
    .collect()
}

#[cfg(not(target_arch = "wasm32"))]
use crate::ui::properties::PLUGIN_SELECTION_FIELD;

/// Joins plugin id, section id and row id into the key of an editable
/// plugin row (API v88); refused inside the ids.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const PLUGIN_EDIT_KEY_SEPARATOR: char = '\u{1f}';

/// The palette section of one editable section `plugin` gave (API v88): its
/// title says how many of the `selected` objects it stands for when that is
/// not all of them.
#[cfg(not(target_arch = "wasm32"))]
fn plugin_edit_section(
    plugin: &str,
    section: &ocs_plugin_api::host::EditablePropertySection,
    selected: usize,
) -> crate::scene::model::object::PropSection {
    use crate::scene::model::object::{PropValue, Property};
    use ocs_plugin_api::host::{PropertyEditor, PropertyValue};
    let title = if section.targets.len() < selected {
        format!("{} ({}/{})", section.title, section.targets.len(), selected)
    } else {
        section.title.clone()
    };
    let props = section
        .rows
        .iter()
        .map(|row| {
            let mixed = row.value == PropertyValue::Mixed;
            let value = match &row.value {
                _ if mixed => String::new(),
                _ if !row.display.is_empty() => row.display.clone(),
                PropertyValue::Text(text) => text.clone(),
                PropertyValue::Number(number) => number.to_string(),
                PropertyValue::Mixed => String::new(),
            };
            let options = match &row.editor {
                PropertyEditor::ReadOnly => {
                    let shown = if mixed { crate::entities::common::VARIES_LABEL.to_string() } else { value };
                    return crate::entities::common::ro_prop(&row.label, PLUGIN_SELECTION_FIELD, shown);
                }
                PropertyEditor::Choice(options) => options.clone(),
                PropertyEditor::Text | PropertyEditor::Number { .. } => Vec::new(),
            };
            let separator = PLUGIN_EDIT_KEY_SEPARATOR;
            Property {
                label: row.label.clone(),
                field: crate::ui::properties::PLUGIN_EDIT_FIELD,
                value: PropValue::PluginEdit {
                    key: format!("{plugin}{separator}{}{separator}{}", section.id, row.id),
                    value,
                    mixed,
                    options,
                },
            }
        })
        .collect();
    crate::scene::model::object::PropSection { title, props }
}

/// A read-only section of a plugin (API v86) as the panel lists it.
#[cfg(not(target_arch = "wasm32"))]
fn plugin_read_only_section(
    section: &ocs_plugin_api::host::PropertySection,
) -> crate::scene::model::object::PropSection {
    crate::scene::model::object::PropSection {
        title: section.title.clone(),
        props: section
            .rows
            .iter()
            .map(|row| crate::entities::common::ro_prop(&row.label, PLUGIN_SELECTION_FIELD, row.value.as_str()))
            .collect(),
    }
}

/// The attribute tags, in capitals, that `given` names for every one of
/// `handles`: a row of the panel stands for all of them.
#[cfg(not(target_arch = "wasm32"))]
fn covered_attributes<'a>(
    handles: &[Handle],
    given: impl Iterator<Item = &'a (Handle, Vec<String>)>,
) -> rustc_hash::FxHashSet<String> {
    let mut of: rustc_hash::FxHashMap<Handle, rustc_hash::FxHashSet<String>> = Default::default();
    for (handle, tags) in given {
        of.entry(*handle).or_default().extend(tags.iter().map(|tag| tag.to_uppercase()));
    }
    let Some((first, rest)) = handles.split_first() else {
        return Default::default();
    };
    let mut covered = of.get(first).cloned().unwrap_or_default();
    for handle in rest {
        if covered.is_empty() {
            break;
        }
        covered.retain(|tag| of.get(handle).is_some_and(|tags| tags.contains(tag)));
    }
    covered
}

impl super::DocumentTab {
    /// Tell the Properties panel which colour ByLayer stands for: read from
    /// the drawing at every draw, so it follows a layer's new colour.
    pub(super) fn seed_by_layer_color(&self) {
        self.seed_by_layer_color_of(&self.properties);
    }

    /// [`Self::seed_by_layer_color`] for `panel`, the tooltip's too.
    pub(super) fn seed_by_layer_color_of(&self, panel: &crate::ui::PropertiesPanel) {
        let layers = &self.scene.session.document.layers;
        let mut colors = panel
            .shown_layers
            .iter()
            .map(|name| layers.get(name).map(|layer| layer.color));
        let first = colors.next().flatten();
        let one = first.filter(|_| colors.all(|color| color == first));
        panel
            .by_layer_color
            .set(one.map(|color| crate::ui::properties::acad_color_display(color).0));
    }
}

impl OpenCADStudio {
    /// Put the sections plugins gave for the current selection of tab `i`
    /// (`HostApi::set_selection_properties`) at the end or the top of its
    /// Properties panel, in place of the ones shown there. The rest of the panel, and
    /// an edit going on in it, stays as it is.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn show_plugin_selection_properties(&mut self, i: usize) {
        let tab_id = self.tabs[i].id;
        let revision = self.selection_revision(tab_id);
        let fingerprint = self.tabs[i].scene.selection_fingerprint();
        let shown = self
            .plugin_ui
            .selection_properties
            .iter()
            .filter(|((tab, plugin), given)| {
                *tab == tab_id
                    && given.revision == revision
                    && given.fingerprint == fingerprint
                    && !self.plugin_ui.disabled_plugins.contains(plugin)
            })
            .collect::<Vec<_>>();
        let selected = self.tabs[i].scene.selected_handles_in_order().len();
        let panel = &self.tabs[i].properties;
        let handles = match panel.selected_handles() {
            group if group.is_empty() => panel.source_handles.clone(),
            group => group,
        };
        let covered = covered_attributes(
            &handles,
            shown
                .iter()
                .filter(|(_, given)| !(given.sections.is_empty() && given.editable.is_empty()))
                .flat_map(|(_, given)| &given.layout.covered_attributes),
        );
        let mut fold_keys = rustc_hash::FxHashMap::default();
        // At the top each plugin's sections stay together; at the end all
        // read-only ones come first, then the editable ones.
        let (mut top, mut end, mut end_editable) = (Vec::new(), Vec::new(), Vec::new());
        for ((_, plugin), given) in &shown {
            let read_only = given.sections.iter().map(plugin_read_only_section);
            let editable = given.editable.iter().map(|section| {
                let row = plugin_edit_section(plugin, section, selected);
                let key = format!("{plugin}{PLUGIN_EDIT_KEY_SEPARATOR}{}", section.id);
                fold_keys.insert(row.title.clone(), key);
                row
            });
            match given.layout.placement {
                ocs_plugin_api::host::SectionPlacement::Top => top.extend(read_only.chain(editable)),
                ocs_plugin_api::host::SectionPlacement::End => {
                    end.extend(read_only);
                    end_editable.extend(editable);
                }
            }
        }
        end.append(&mut end_editable);
        let panel = &mut self.tabs[i].properties;
        panel.covered_attributes = covered;
        panel.plugin_fold_keys = fold_keys;
        panel.sections.retain(|section| !crate::ui::properties::is_plugin_section(section));
        panel.sections.splice(0..0, top);
        panel.sections.extend(end);
        // A click into one of these rows has to find its field, or what is
        // typed there is not applied when the field is left (#6509).
        panel.field_key_by_id = crate::ui::properties::build_field_key_map(&panel.sections);
    }

    /// Rebuild the PropertiesPanel from the current entity selection.
    /// Preserves UI state (open pickers, edit buffer) across refreshes.
    /// The Properties sections loaded plugins declare for `xd`'s records
    /// (API v69 `xdata_properties`), each with the app it reads.
    fn plugin_xdata_property_sections(
        &self,
        xd: &document::xdata::ExtendedData,
    ) -> Vec<(String, crate::scene::model::object::PropSection)> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = xd;
            Vec::new()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let apps: Vec<&str> = xd.records().iter().map(|rec| rec.application_name.as_str()).collect();
            let disabled = self.disabled_plugin_ids();
            let declared: Vec<ocs_plugin_api::process::XdataProperties> = crate::plugin::external::with_manager(|manager| {
                manager
                    .xdata_owners(&apps, |id| disabled.contains(id))
                    .iter()
                    .flat_map(|process| process.xdata_properties())
                    .collect()
            });
            let mut out = Vec::new();
            for rec in xd.records() {
                let Some(declaration) = declared.iter().find(|d| d.app.eq_ignore_ascii_case(&rec.application_name)) else {
                    continue;
                };
                let strings: Vec<&str> = rec
                    .values
                    .iter()
                    .filter_map(|value| match value {
                        document::xdata::XDataValue::String(text) => Some(text.as_str()),
                        _ => None,
                    })
                    .collect();
                let props = declaration
                    .rows_of(&strings)
                    .into_iter()
                    .map(|(label, value)| crate::entities::common::ro_prop(&label, "plugin_xdata_value", value))
                    .collect();
                out.push((
                    rec.application_name.clone(),
                    crate::scene::model::object::PropSection { title: declaration.title.clone(), props },
                ));
            }
            out
        }
    }

    /// The "Plugin class parameters" section (API v14): binds to ONE
    /// selected entity whose XDATA carries a registered class key. The
    /// section exists only when the stamp resolves to the LIVE declaration
    /// (schema match — a stale stamp re-stages instead of rendering). A
    /// reference-only (host-staged) instance renders every row read-only;
    /// the source line points at the owning record row either way — the
    /// values live on the record layer, the host never invents semantics
    /// for a name or kind the declaration does not spell.
    #[cfg(not(target_arch = "wasm32"))]
    fn plugin_class_parameter_section(
        &self,
        i: usize,
        handle: document::Handle,
    ) -> Option<crate::scene::model::object::PropSection> {
        use crate::scene::model::object::{PropSection, PropValue, Property};
        let binding =
            crate::app::plugin_host::resolve_plugin_class_binding(self, i, handle).ok()?;
        let reference_only = self.tabs[i].scene.session.is_reference_only(handle);
        let mut rows = crate::app::plugin_host::rows_from_schema(&binding);
        if !binding.design_record.is_empty() {
            if let Ok((_, entries)) = crate::app::plugin_host::find_design_record_entries(
                self,
                i,
                handle,
                &binding.design_record,
            ) {
                if let Ok(read_rows) =
                    crate::app::plugin_host::rows_from_entries(&binding, &entries)
                {
                    rows = read_rows;
                }
            }
        }
        let mut props = Vec::new();
        let source = if binding.design_record.is_empty() {
            crate::t!("No record linkage on the identity stamp").into_owned()
        } else {
            crate::tf!("Values on record {}", binding.design_record).into_owned()
        };
        props.push(Property {
            label: crate::t!("Source").into_owned(),
            field: "plugin_class_source",
            value: PropValue::ReadOnly(source),
        });
        for row in rows {
            props.push(Property {
                label: row.name.clone(),
                field: "plugin_class_parameter",
                value: PropValue::PluginParam {
                    name: row.name,
                    value: row.value.unwrap_or_default(),
                    editable: row.editable && !reference_only,
                },
            });
        }
        Some(PropSection {
            title: crate::t!("Plugin class parameters").into_owned(),
            props,
        })
    }

    /// Selection-commit callers go through this: below the aggregate cap the
    /// panel rebuilds inline (cheap, and immediate for automation tests); over
    /// it — where the build can cost ~100 ms on a 186 k-entity selection — the
    /// rebuild is deferred to the next frame so the committing click or box
    /// release is not blocked behind it.
    pub(in crate::app) fn queue_properties_refresh(&mut self, i: usize) {
        if self.tabs[i].scene.session.selection_set.selected.len() > MAX_PROP_AGGREGATE {
            self.pointer_pulses.properties_refresh_pending = Some(i);
            return;
        }
        self.refresh_properties();
    }

    /// Runs the deferred Properties rebuild queued by
    /// [`Self::queue_properties_refresh`].
    pub(super) fn on_properties_refresh_tick(&mut self) -> iced::Task<super::Message> {
        if let Some(i) = self.pointer_pulses.properties_refresh_pending.take() {
            if i < self.tabs.len() {
                self.refresh_properties();
            }
        }
        iced::Task::none()
    }

    /// Brings the panel's view rows up to the view on screen. Panning,
    /// zooming, a UCS change and resizing the drawing area change them without
    /// a selection change, so no panel rebuild follows; only these rows are
    /// redone.
    pub(super) fn sync_view_frame_rows(&mut self) {
        use crate::entities::common::{with_unit_context, UnitContext};
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        let Some(at) = tab.properties.sections.iter().position(|section| {
            section.props.first().is_some_and(|row| row.field == VIEW_FRAME_FIELD)
        }) else {
            return;
        };
        let units = UnitContext::from_header(&tab.scene.session.document.header);
        let ucs = tab.ucs_xform();
        tab.properties.sections[at].props =
            with_unit_context(units, || view_frame_rows(&tab.scene, &ucs));
    }

    /// The number rows of `sections` that a named parameter can drive, each
    /// with the one that does.
    pub(super) fn property_links(
        &self,
        i: usize,
        handles: &[Handle],
        sections: &[crate::scene::model::object::PropSection],
    ) -> rustc_hash::FxHashMap<&'static str, Option<String>> {
        use crate::entities::property_link::{links, Target};
        use crate::scene::model::object::PropValue;
        let mut out = rustc_hash::FxHashMap::default();
        let parameters = self.tabs[i].scene.named_parameters();
        if parameters.is_empty() {
            return out;
        }
        let doc = &self.tabs[i].scene.session.document;
        let entities: Vec<_> = handles.iter().filter_map(|h| doc.get_entity(*h)).collect();
        let Some((first, rest)) = entities.split_first() else {
            return out;
        };
        for row in sections.iter().flat_map(|section| &section.props) {
            let Some(target) = Target::for_field(first, row.field) else {
                continue;
            };
            let linkable = entities.iter().all(|entity| {
                Target::for_field(entity, row.field) == Some(target)
                    && (target != Target::MTextHeight
                        || !crate::entities::annotative::is_annotative(doc, entity))
            });
            if matches!(
                row.value,
                PropValue::EditText(_) | PropValue::EditNumber(..)
            ) && linkable
            {
                out.insert(row.field, None);
            }
        }
        // A multiple selection shows a source only when every object shares it.
        for link in links(doc, first).filter(|link| parameters.contains(link.name)) {
            let shared = rest.iter().all(|entity| {
                links(doc, entity)
                    .any(|other| other.target == link.target && other.name == link.name)
            });
            if shared {
                out.insert(link.target.field(), Some(link.name.to_owned()));
            }
        }
        out
    }

    /// The cells picked in the one selected table, as the range and the
    /// number of the first.
    pub(super) fn picked_table_cells(
        &self,
        i: usize,
        selected: &[Handle],
    ) -> Option<((usize, usize, usize, usize), usize)> {
        let session = &self.tabs[i].scene.session;
        let cells = session.selection_set.table_cells?;
        let [handle] = selected else { return None };
        let EntityType::Table(table) = session.document.get_entity(*handle)? else {
            return None;
        };
        (cells.table == *handle).then(|| {
            let (row, column, _, _) = cells.range();
            (cells.range(), row * table.column_count() + column)
        })
    }

    /// The linetype new objects of tab `i` get (CELTYPE).
    fn current_linetype_name(&self, i: usize) -> String {
        let document = &self.tabs[i].scene.session.document;
        let header = &document.header;
        if !header.current_linetype_name.is_empty() {
            return header.current_linetype_name.clone();
        }
        // The name may be empty when only the handle was written.
        document
            .line_types
            .iter()
            .find(|lt| {
                !lt.handle.is_null() && lt.handle == header.current_linetype_handle
            })
            .map_or_else(|| "ByLayer".to_string(), |lt| lt.name.clone())
    }

    /// Give a new object the drawing's current colour, linetype, lineweight
    /// and linetype scale. They come from the drawing, not from the ribbon: with
    /// objects selected the ribbon shows the properties of the selection.
    pub(super) fn apply_current_appearance(&self, i: usize, entity: &mut document::EntityType) {
        let header = &self.tabs[i].scene.session.document.header;
        let color = header.current_entity_color;
        let color_name = self
            .ribbon
            .active_color_book
            .as_ref()
            .filter(|(picked, _)| *picked == color)
            .map(|(_, name)| name.clone());
        crate::scene::view::dispatch::apply_named_color(entity, color, color_name);
        crate::scene::view::dispatch::apply_common_prop(
            entity,
            "linetype",
            &self.current_linetype_name(i),
        );
        crate::scene::view::dispatch::apply_line_weight(
            entity,
            document::types::LineWeight::from_value(header.current_line_weight),
        );
        // The user can override CELTSCALE per object later in Properties.
        let scale = header.current_entity_linetype_scale;
        if (scale - 1.0).abs() > 1e-9 && scale.abs() > 1e-9 {
            entity.common_mut().linetype_scale = scale;
        }
    }

    /// The style pickers read the same editable targets as the Properties panel.
    pub(super) fn sync_ribbon_property_styles(&mut self) {
        use crate::modules::StyleKey;
        use document::EntityType;

        let i = self.active_tab;
        self.ribbon.property_style_selection = None;
        if self.tabs[i].is_start {
            return;
        }
        let handles = self.property_target_handles(i);
        let doc = &self.tabs[i].scene.session.document;
        let mut styles = handles.into_iter().map(|handle| {
            let entity = doc.get_entity(handle)?;
            let (key, name) = match entity {
                EntityType::Text(text) => (StyleKey::TextStyle, text.style.as_str()),
                EntityType::MText(text) => (StyleKey::TextStyle, text.style.as_str()),
                EntityType::Dimension(dim) => (StyleKey::DimStyle, dim.base().style_name.as_str()),
                EntityType::MultiLeader(leader) => (
                    StyleKey::MLeaderStyle,
                    leader
                        .style_handle
                        .and_then(|handle| match doc.objects.get(&handle) {
                            Some(document::objects::ObjectType::MultiLeaderStyle(style)) => {
                                Some(style.name.as_str())
                            }
                            _ => None,
                        })
                        .unwrap_or("Standard"),
                ),
                _ => return None,
            };
            let name = if name.trim().is_empty() { "Standard" } else { name };
            Some((key, name))
        });
        if let Some(Some((key, name))) = styles.next() {
            let mut mixed = false;
            let same_kind = styles.all(|style| {
                style.is_some_and(|(other_key, other_name)| {
                    mixed |= !other_name.eq_ignore_ascii_case(name);
                    other_key == key
                })
            });
            if same_kind {
                let label = if mixed { VARIES_LABEL } else { name };
                self.ribbon.property_style_selection = Some((key, label.to_owned()));
            }
        }
    }

    /// The lists under the Properties panel's title: the transparency and the
    /// plot style of the selected objects, or of new ones, and the plot styles
    /// to choose from.
    fn ribbon_more_properties(&self, i: usize) -> (String, (String, Vec<String>)) {
        use crate::scene::creation_style::current_transparency_label;
        /// The value all have, or *VARIES*.
        fn shared<T: PartialEq>(
            mut values: impl Iterator<Item = T>,
            name: impl Fn(T) -> String,
        ) -> String {
            match values.next() {
                Some(first) if values.all(|v| v == first) => name(first),
                Some(_) => VARIES_LABEL.to_string(),
                None => String::new(),
            }
        }
        let doc = &self.tabs[i].scene.session.document;
        let header = &doc.header;
        let selected = self.tabs[i].scene.selected_entities();
        let commons = || selected.iter().map(|(_, e)| e.common());
        let transparency = if selected.is_empty() {
            current_transparency_label(doc.current_entity_transparency())
        } else {
            shared(commons().map(|c| c.transparency), current_transparency_label)
        };
        if header.plotstyle_mode {
            return (transparency, ("ByColor".to_string(), Vec::new()));
        }
        if selected.is_empty() {
            // New objects take no named style (see the Properties palette).
            let current = match header.current_plotstyle_type {
                1 => "ByBlock",
                2 => "Normal",
                _ => "ByLayer",
            };
            let options = ["ByLayer", "ByBlock", "Normal"].map(String::from).into();
            return (transparency, (current.to_string(), options));
        }
        let style = shared(
            commons().map(|c| (c.plotstyle_flags, c.plotstyle_handle)),
            |(flags, handle)| plot_style_name(doc, flags, handle),
        );
        (transparency, (style, plot_style_options(doc)))
    }

    /// Drive the Home-ribbon Layer / Color / Linetype / Lineweight dropdowns
    /// from the current entity selection. With no selection the ribbon falls
    /// back to the active creation defaults (per-tab active_layer + ByLayer).
    /// A list whose value differs between the selected objects shows *VARIES*,
    /// as in Properties.
    pub(super) fn sync_ribbon_from_selection(&mut self) {
        self.sync_ribbon_property_styles();
        let i = self.active_tab;
        // The Start (welcome) tab has no document or current layer.
        if self.tabs[i].is_start {
            self.ribbon.active_layer = String::new();
            return;
        }
        let (transparency, plot_style) = self.ribbon_more_properties(i);
        self.ribbon.transparency = transparency;
        self.ribbon.plot_style = plot_style;
        let selected = self.tabs[i].scene.selected_entities();
        if selected.is_empty() {
            // Creation defaults: prefer the file's saved CECOLOR / CELTYPE /
            // CELWEIGHT (and current_layer_name); fall back to ByLayer when
            // those slots are still at their factory default.
            let header = &self.tabs[i].scene.session.document.header;
            let layer = if header.current_layer_name.is_empty() {
                self.tabs[i].active_layer.clone()
            } else {
                header.current_layer_name.clone()
            };
            self.ribbon.active_layer = layer;
            let color = header.current_entity_color;
            let lineweight = document::types::LineWeight::from_value(header.current_line_weight);
            self.ribbon.active_color = Some(color);
            self.ribbon.active_linetype = self.current_linetype_name(i);
            self.ribbon.active_lineweight = Some(lineweight);
            return;
        }

        let mut layer: Option<String> = None;
        let mut color: Option<document::types::Color> = None;
        let mut linetype: Option<String> = None;
        let mut lineweight: Option<document::types::LineWeight> = None;
        let mut layer_mixed = false;
        let mut color_mixed = false;
        let mut linetype_mixed = false;
        let mut lineweight_mixed = false;

        for (_h, e) in &selected {
            if layer_mixed && color_mixed && linetype_mixed && lineweight_mixed {
                break;
            }
            let c = e.common();
            // Borrowed, not cloned: this only ever gets compared, and cloning
            // it here was one heap allocation per selected entity.
            let lt = if c.linetype.is_empty() {
                "ByLayer"
            } else {
                c.linetype.as_str()
            };
            match &layer {
                None => layer = Some(c.layer.clone()),
                Some(prev) if prev != &c.layer => layer_mixed = true,
                _ => {}
            }
            match &color {
                None => color = Some(c.color),
                Some(prev) if prev != &c.color => color_mixed = true,
                _ => {}
            }
            match &linetype {
                None => linetype = Some(lt.to_string()),
                Some(prev) if prev.as_str() != lt => linetype_mixed = true,
                _ => {}
            }
            match &lineweight {
                None => lineweight = Some(c.line_weight),
                Some(prev) if prev != &c.line_weight => lineweight_mixed = true,
                _ => {}
            }
        }
        if layer_mixed {
            // *VARIES*, not the current layer's name. A layer or linetype name
            // cannot hold '*', so none matches.
            self.ribbon.active_layer = VARIES_LABEL.to_string();
        } else if let Some(l) = layer {
            self.ribbon.active_layer = l;
        }
        self.ribbon.active_color = color.filter(|_| !color_mixed);
        self.ribbon.active_linetype = linetype
            .filter(|_| !linetype_mixed)
            .unwrap_or_else(|| VARIES_LABEL.to_string());
        self.ribbon.active_lineweight = lineweight.filter(|_| !lineweight_mixed);
    }

    /// The parts picked with Ctrl+click on the selected objects: how many of
    /// each kind, and what they measure.
    fn picked_parts_section(
        &self,
        i: usize,
        selected: &[(Handle, &EntityType)],
    ) -> Option<crate::scene::model::object::PropSection> {
        use crate::entities::common::ro_prop;
        let handles: Vec<Handle> = selected.iter().map(|(handle, _)| *handle).collect();
        let found = self.tabs[i].scene.sub_measure(&handles);
        let mut props = Vec::new();
        for (label, count) in [
            (t!("Vertices"), found.vertices),
            (t!("Segments"), found.segments),
            (t!("Edges"), found.edges),
            (t!("Faces"), found.faces),
        ] {
            if count > 0 {
                props.push(ro_prop(label.as_ref(), "picked_parts", count.to_string()));
            }
        }
        if props.is_empty() {
            return None;
        }
        props.extend(self.part_rows(i, &found));
        Some(crate::scene::model::object::PropSection { title: t!("Selected parts").into_owned(), props })
    }

    /// What picked or pointed at parts measure.
    pub(super) fn part_rows(
        &self,
        i: usize,
        found: &crate::scene::sub_select::SubMeasure,
    ) -> Vec<crate::scene::model::object::Property> {
        use crate::entities::common::{format_length, ro_prop};
        let mut props = Vec::new();
        let plane = if self.tabs[i].editing_model_space() {
            self.tabs[i].ucs_xform().working_plane()
        } else {
            crate::command::WorkingPlane::default()
        };
        let shown = |at: glam::DVec3| {
            let at = plane.to_local(at);
            format!("{}, {}, {}", format_length(at.x), format_length(at.y), format_length(at.z))
        };
        if let Some(at) = found.vertex {
            props.push(ro_prop(t!("Position").as_ref(), "picked_position", shown(at)));
        }
        if found.segments + found.edges > 0 {
            props.push(ro_prop(t!("Length").as_ref(), "picked_length", format_length(found.length)));
        }
        if let Some((from, to)) = found.ends {
            let rise = plane.to_local(to).z - plane.to_local(from).z;
            let run = (plane.to_local(to) - plane.to_local(from)).truncate().length();
            props.push(ro_prop(t!("Start point").as_ref(), "picked_start", shown(from)));
            props.push(ro_prop(t!("End point").as_ref(), "picked_end", shown(to)));
            props.push(ro_prop(t!("Delta Z").as_ref(), "picked_rise", format_length(rise)));
            if run > 1e-9 {
                props.push(ro_prop(t!("Slope").as_ref(), "picked_slope", format!("{:.2} %", rise / run * 100.0)));
            }
        }
        if found.faces > 0 {
            props.push(ro_prop(
                t!("Area").as_ref(),
                "picked_area",
                crate::entities::common::format_area(found.area),
            ));
        }
        props
    }

    pub(super) fn property_target_handles(&self, i: usize) -> Vec<Handle> {
        // The node graph edits its own node's entity through the panel's
        // handlers, independent of the drawing selection.
        self.resolve_property_targets(i, true, |scene, handle| {
            !scene.is_layer_locked(handle) && !scene.native_edit_disabled(handle)
        })
    }

    /// The point clouds the Locked row applies to: locked ones too, unless
    /// their layer is locked.
    pub(super) fn point_cloud_lock_targets(&self, i: usize) -> Vec<Handle> {
        self.resolve_property_targets(i, false, |scene, handle| {
            scene.session.locked_layer_name(handle).is_none()
        })
    }

    fn resolve_property_targets(
        &self,
        i: usize,
        include_override: bool,
        mut include: impl FnMut(&crate::scene::Scene, Handle) -> bool,
    ) -> Vec<Handle> {
        if include_override {
            if let Some(handle) = self.property_target_override {
                let scene = &self.tabs[i].scene;
                return scene
                    .session.document
                    .get_entity(handle)
                    .filter(|_| include(scene, handle))
                    .map(|_| vec![handle])
                    .unwrap_or_default();
            }
        }
        let mut handles = self.tabs[i].properties.selected_handles();
        if handles.is_empty() {
            handles = self.tabs[i].properties.source_handles.clone();
        }
        if handles.is_empty() {
            handles.extend(self.tabs[i].selected_handle);
        }
        let scene = &self.tabs[i].scene;
        handles.retain(|handle| {
            scene.session.document.get_entity(*handle).is_some() && include(scene, *handle)
        });
        handles
    }

    pub(super) fn say_why_the_selection_kept_its_properties(&mut self, i: usize) {
        if let Some(handle) = self.resolve_property_targets(i, true, |_, _| true).first() {
            self.reject_locked_edit(i, *handle);
        }
    }

    pub(super) fn has_property_selection(&self, i: usize) -> bool {
        !self.tabs[i].properties.selected_handles().is_empty()
            || !self.tabs[i].properties.source_handles.is_empty()
            || self.tabs[i].selected_handle.is_some()
    }

    pub(super) fn invalidate_property_targets(&mut self, i: usize, handles: &[Handle]) {
        self.invalidate_property_targets_with_driven(i, handles, &[]);
    }

    /// Prepare per-handle derived caches before publishing an incremental
    /// property invalidation (dimension picture blocks, annotation context,
    /// fills, and solid/mesh colors).
    fn prepare_property_target_caches(&mut self, i: usize, handles: &[Handle]) {
        let mut context_object_changed = false;
        for &handle in handles {
            // A dimension is drawn from the block holding its picture, and that
            // picture was made under the settings just edited. Drop it so the
            // dimension is drawn afresh — otherwise the edit changes the stored
            // variables and nothing on screen.
            if matches!(
                self.tabs[i].scene.session.document.get_entity(handle),
                Some(document::EntityType::Dimension(_))
            ) {
                self.tabs[i].scene.invalidate_dim_block_recorded(handle);
            }
            context_object_changed |= self.tabs[i].scene.sync_displayed_annotation_context(handle);
            // Hatch / SOLID fills render from prebuilt cached models; rebuild
            // them or pattern edits (scale, background, …) stay invisible
            // (#415).
            self.tabs[i].scene.refresh_fill_model(handle);
        }
        if context_object_changed {
            self.tabs[i].scene.session.poison_undo_recording();
        }
        // Solid (ACIS) meshes bake their colour into the mesh, so a colour /
        // layer change needs an explicit recolour — re-tessellating wires
        // alone wouldn't update them.
        self.tabs[i].scene.recolor_meshes_for_handles(handles);
    }

    /// Invalidate property targets incrementally for both top-level spaces
    /// and block-definition members (scoping block invalidation to touched
    /// definitions and their dependent references).
    pub(super) fn invalidate_property_targets_or_blocks(&mut self, i: usize, handles: &[Handle]) {
        if handles.is_empty() {
            return;
        }
        let changes: Vec<_> = handles
            .iter()
            .copied()
            .map(|h| (h, crate::scene::ChangeKind::Modified))
            .collect();
        if self.tabs[i].scene.changes_touch_block_definition(&changes) {
            for &handle in handles {
                self.tabs[i].scene.reseed_derived_caches(handle);
            }
            self.prepare_property_target_caches(i, handles);
            self.tabs[i]
                .scene
                .bump_entities_with_block_deps(&changes, &[], &[], false);
        } else {
            self.invalidate_property_targets(i, handles);
        }
    }

    pub(super) fn invalidate_property_targets_with_driven(
        &mut self,
        i: usize,
        handles: &[Handle],
        driven_refs: &[crate::scene::parametric_constraints::ParametricRef],
    ) {
        let retain_size = self.prefs.constraint_solve_mode
            && !driven_refs.is_empty()
            && driven_refs
                .iter()
                .all(|reference| reference.marker.is_some());
        self.invalidate_property_targets_with_originals(i, handles, driven_refs, retain_size, &[]);
    }

    pub(super) fn invalidate_property_targets_with_originals(
        &mut self,
        i: usize,
        handles: &[Handle],
        driven_refs: &[crate::scene::parametric_constraints::ParametricRef],
        retain_size: bool,
        retained_originals: &[(Handle, document::EntityType)],
    ) {
        self.prepare_property_target_caches(i, handles);
        let changes: Vec<_> = handles
            .iter()
            .map(|&handle| (handle, crate::scene::ChangeKind::Modified))
            .collect();
        self.tabs[i].scene.bump_entities_with_parametric_originals(
            &changes,
            driven_refs,
            retain_size,
            retained_originals,
        );
    }

    /// Apply a single-property edit to every handle in `handles`, recording the
    /// undo snapshot and running the full property-op contract (invalidate the
    /// tessellation cache, mark the tab dirty, refresh the Properties panel).
    ///
    /// This is the single source of truth for the CHPROP-style recipe that was
    /// previously duplicated across 16 handlers. `apply` receives `&mut Self`
    /// and the handle so it can reach both the entity (`get_entity_mut`) and
    /// document-level helpers (e.g. dimension-override / annotative edits)
    /// that the simpler `&mut EntityType` closure could not express.
    pub(super) fn apply_property_op(
        &mut self,
        i: usize,
        label: impl Into<String>,
        handles: &[Handle],
        apply: impl FnMut(&mut Self, Handle),
    ) {
        self.apply_property_batch(i, label.into(), handles, false, false, apply);
    }

    pub(super) fn apply_appearance_property_op(
        &mut self,
        i: usize,
        handles: &[Handle],
        apply: impl FnMut(&mut Self, Handle),
    ) {
        let simple = self.property_targets_allow_entity_undo(i, handles);
        self.apply_property_batch(i, "CHPROP".into(), handles, simple, simple, apply);
    }

    pub(super) fn property_targets_allow_entity_undo(&self, i: usize, handles: &[Handle]) -> bool {
        let doc = &self.tabs[i].scene.session.document;
        handles.iter().all(|&handle| {
            doc.get_entity(handle).is_some_and(|entity| {
                matches!(
                    entity,
                    document::EntityType::Line(_)
                        | document::EntityType::Arc(_)
                        | document::EntityType::Circle(_)
                        | document::EntityType::Point(_)
                ) && entity.common().reactors.is_empty()
                    && document::entities::CenterLineAssociation::read(&entity.common().extended_data).is_none()
                    && document::entities::CenterMarkAssociation::read(&entity.common().extended_data).is_none()
                    && doc.extension_dictionary_handle(handle).is_none()
            })
        })
    }

    pub(super) fn apply_property_batch(
        &mut self,
        i: usize,
        label: String,
        handles: &[Handle],
        entity_undo: bool,
        appearance_only: bool,
        mut apply: impl FnMut(&mut Self, Handle),
    ) {
        if handles.is_empty() {
            return;
        }
        let pending = if entity_undo {
            self.begin_undo(i, label, handles.len(), true)
        } else {
            self.push_undo_snapshot(i, label);
            None
        };
        for &handle in handles {
            if entity_undo {
                let scene = &mut self.tabs[i].scene;
                if let Some(before) = scene.session.document.get_entity_arc(handle) {
                    scene.record_undo_before(handle, Some(before));
                }
            }
            apply(self, handle);
        }
        if appearance_only {
            let changes: Vec<_> = handles.iter().map(|&h| (h, crate::scene::ChangeKind::Modified)).collect();
            self.tabs[i].scene.bump_entities_restyled_with_block_deps(&changes, &[], &[]);
        } else {
            self.invalidate_property_targets(i, handles);
        }
        self.tabs[i].dirty = true;
        if let Some(pending) = pending {
            self.commit_undo_delta(i, pending);
        }
        self.queue_properties_refresh(i);
    }
}

pub(super) fn make_sections_read_only(
    sections: &mut [crate::scene::model::object::PropSection],
    keep: &[&str],
) {
    use crate::scene::model::object::PropValue;

    for property in sections
        .iter_mut()
        .flat_map(|section| section.props.iter_mut())
        .filter(|property| !keep.contains(&property.field))
    {
        let text = match &property.value {
            PropValue::ReadOnly(value)
            | PropValue::ReadOnlyWithTooltip { value, .. }
            | PropValue::EditText(value)
            | PropValue::EditNumber(value, _)
            | PropValue::PlainText(value)
            | PropValue::Hyperlink(value)
            | PropValue::LayerChoice(value)
            | PropValue::LinetypeChoice(value)
            | PropValue::HatchPatternChoice(value) => value.clone(),
            PropValue::BlockNumber { value, .. } => value.clone(),
            PropValue::BlockChoice {
                selected, options, ..
            } => options.get(*selected).cloned().unwrap_or_default(),
            PropValue::Choice { selected, .. } | PropValue::ChoiceWithTooltip { selected, .. } => {
                selected.clone()
            }
            PropValue::EditChoice { value, .. } => value.clone(),
            PropValue::ColorChoice(color) => match color {
                document::types::Color::None => "None".to_string(),
                document::types::Color::ByLayer => "ByLayer".to_string(),
                document::types::Color::ByBlock => "ByBlock".to_string(),
                document::types::Color::Index(index) => index.to_string(),
                document::types::Color::Rgb { r, g, b } => format!("{r},{g},{b}"),
            },
            PropValue::NamedColorChoice { name, .. } => name.clone(),
            PropValue::ColorVaries | PropValue::LwVaries | PropValue::FieldLwVaries { .. } => {
                VARIES_LABEL.to_string()
            }
            PropValue::LwChoice(lineweight)
            | PropValue::FieldLwChoice {
                value: lineweight, ..
            } => ui::properties::LwItem(*lineweight).to_string(),
            PropValue::BoolToggle { value, .. } => {
                if *value { t!("Yes") } else { t!("No") }.into_owned()
            }
            PropValue::Stepper { display, .. } => display.clone(),
            PropValue::AttrText { value, .. } => value.clone(),
            PropValue::PluginParam { value, .. } => value.clone(),
            PropValue::PluginEdit { value, mixed, .. } => {
                if *mixed {
                    crate::entities::common::VARIES_LABEL.to_string()
                } else {
                    value.clone()
                }
            }
            // The Constraints/Parameters sections aren't per-entity editable
            // fields to begin with (a constraint link is a navigation
            // action, not a value; a parameter belongs to the whole
            // document, not the locked entity) — locking the entity doesn't
            // change either, so just carry through readable text instead of
            // collapsing them to a value that was never editable anyway.
            PropValue::EntityLink { handles, .. } => format!("{} entity link(s)", handles.len()),
            PropValue::ParamRow { name, formula, .. } => format!("{name} = {formula}"),
            PropValue::ParamAddRow => String::new(),
            PropValue::ParamsVisibilityToggle(value) => {
                if *value { t!("On") } else { t!("Off") }.into_owned()
            }
        };
        property.value = if let PropValue::ChoiceWithTooltip { tooltip, .. } = &property.value {
            PropValue::ReadOnlyWithTooltip {
                value: text,
                tooltip: tooltip.clone(),
            }
        } else {
            PropValue::ReadOnly(text)
        };
    }
}

// ── Multi-selection property aggregation ───────────────────────────────────

pub(super) fn build_selection_groups(
    selected: &[(Handle, &EntityType)],
) -> Vec<ui::properties::SelectionGroup> {
    let group = |name: &str, handles: Vec<Handle>| ui::properties::SelectionGroup {
        label: format!("{name} ({})", handles.len()),
        handles,
    };
    let mut by_type: std::collections::BTreeMap<String, Vec<Handle>> =
        std::collections::BTreeMap::new();
    for (handle, entity) in selected {
        by_type
            .entry(entity_type_label(entity))
            .or_default()
            .push(*handle);
    }

    // The first group is the one shown: of one type, the type itself (#6550).
    let mut groups = Vec::with_capacity(by_type.len() + 1);
    if by_type.len() > 1 {
        groups.push(group(&t!("All"), selected.iter().map(|(handle, _)| *handle).collect()));
    }
    groups.extend(by_type.into_iter().map(|(name, handles)| group(&name, handles)));
    groups
}

/// `pub` (re-exported as `app::aggregate_selection`) so the external
/// `cargo bench` harness (`benches/properties_selection_aggregation.rs`, a
/// separate crate) can time the real selection-rebuild aggregation entry:
/// it calls the exact function the selection-rebuild block invokes, so the
/// bench measures production semantics unchanged.
#[doc(hidden)]
pub fn aggregate_selection(
    selected: &[(Handle, &EntityType)],
    text_style_names: &[String],
) -> Vec<crate::scene::model::object::PropSection> {
    aggregate_sections(selected, text_style_names)
}

/// Entity builders that read document-seeded per-thread state with no
/// transplantable getter: the text-style height/font caches
/// (`entities::common::FIXED_TEXT_HEIGHTS` / `STYLES`, written by
/// `set_fixed_text_heights(&document)` — setter-only from here) and, for
/// tables, the table-cell stepper (`entities::table`, getter private to that
/// module). Selections containing any of these aggregate on the calling
/// thread, exactly as before parallelization; every other builder reads only
/// the unit context and the focused-vertex cell, both captured below and
/// replayed on each worker so rows match the calling thread's output.
fn builds_on_calling_thread(entity: &EntityType) -> bool {
    matches!(
        entity,
        EntityType::Text(_)
            | EntityType::MText(_)
            | EntityType::AttributeDefinition(_)
            | EntityType::AttributeEntity(_)
            | EntityType::Table(_)
    )
}

/// Per-entity row build for one chunk of the selection, on rayon workers when
/// available (`crate::par::prelude` degrades to plain sequential iteration on
/// wasm32). Each build replays the calling thread's captured unit context and
/// focused vertex first, so a worker produces byte-for-byte the rows the
/// calling thread would — those two thread-locals are the only ones the
/// parallel-eligible builders read (see [`builds_on_calling_thread`]).
fn build_section_wave(
    wave: &[(Handle, &EntityType)],
    text_style_names: &[String],
    seeds: (crate::entities::common::UnitContext, usize),
) -> Vec<Vec<crate::scene::model::object::PropSection>> {
    use crate::par::prelude::*;

    wave.par_iter()
        .map(|&(handle, entity)| {
            crate::entities::common::set_unit_context(seeds.0);
            dispatch::set_prop_current_vertex(seeds.1);
            dispatch::properties_sectioned(handle, entity, text_style_names)
        })
        .collect()
}

/// The Material row of `sections`, when it has one, as a pick of the sources and
/// the materials of `doc`, with `selected` shown.
fn fill_material_row(sections: &mut [crate::scene::model::object::PropSection], doc: &document::Document, selected: String) {
    let Some(row) = sections.iter_mut().flat_map(|section| &mut section.props).find(|row| row.field == "material") else {
        return;
    };
    let mut options = crate::scene::creation_style::material_options(doc);
    if selected != VARIES_LABEL && !selected.is_empty() && !options.contains(&selected) {
        options.push(selected.clone());
    }
    row.value = crate::scene::model::object::PropValue::Choice { selected, options };
}

pub(super) fn aggregate_sections(
    selected: &[(Handle, &EntityType)],
    text_style_names: &[String],
) -> Vec<crate::scene::model::object::PropSection> {
    let Some((first_handle, first_entity)) = selected.first() else {
        return vec![];
    };
    let mut result = dispatch::properties_sectioned(*first_handle, first_entity, text_style_names);
    let rest = &selected[1..];

    // `refresh_properties` seeds the unit context and the focused vertex on
    // this thread before every rebuild; capture them once so worker rebuilds
    // format rows identically.
    let seeds = (
        crate::entities::common::unit_context(),
        dispatch::prop_current_vertex(),
    );
    let parallel = selected.len() >= PARALLEL_AGGREGATE_MIN
        && !selected
            .iter()
            .any(|(_, entity)| builds_on_calling_thread(entity));

    if parallel {
        for wave in rest.chunks(PARALLEL_AGGREGATE_CHUNK) {
            // Nothing in common left to narrow: every later entity can only
            // intersect against an empty set.
            if result.is_empty() {
                break;
            }
            for sections in build_section_wave(wave, text_style_names, seeds) {
                intersect_into(&mut result, &sections);
            }
        }
    } else {
        for (handle, entity) in rest {
            // Nothing in common left to narrow: every later entity can only
            // intersect against an empty set.
            if result.is_empty() {
                break;
            }
            let sections = dispatch::properties_sectioned(*handle, entity, text_style_names);
            intersect_into(&mut result, &sections);
        }
    }
    // Sum the filled area while individual Area rows may still vary.
    if selected.len() > 1
        && selected
            .iter()
            .all(|(_, entity)| matches!(entity, document::EntityType::Hatch(_)))
    {
        let total = selected
            .iter()
            .filter_map(|(_, entity)| match entity {
                document::EntityType::Hatch(hatch) => {
                    Some(crate::entities::hatch::boundary_area(hatch))
                }
                _ => None,
            })
            .sum::<f64>();
        set_row(&mut result, "cumulative_area", format!("{total:.4}"));
    }
    // Several lines: their summed length below the Length row.
    if selected.len() > 1
        && selected
            .iter()
            .all(|(_, entity)| matches!(entity, document::EntityType::Line(_)))
    {
        let total = selected
            .iter()
            .filter_map(|(_, entity)| match entity {
                document::EntityType::Line(line) => Some(line.length()),
                _ => None,
            })
            .sum::<f64>();
        insert_total(&mut result, "length", t!("Total length").into_owned(), "total_length", crate::entities::common::format_length(total));
    }
    // Several polylines: their summed area and length below each row
    // (#3528).
    if selected.len() > 1
        && selected
            .iter()
            .all(|(_, entity)| matches!(entity, document::EntityType::LwPolyline(_)))
    {
        use crate::entities::traits::MassPropsCalc;
        let (area, length) = selected
            .iter()
            .filter_map(|(_, entity)| match entity {
                document::EntityType::LwPolyline(pline) => Some(pline.mass_props()),
                _ => None,
            })
            .fold((0.0, 0.0), |(a, l), mp| (a + mp.area, l + mp.perimeter));
        insert_total(&mut result, "area", t!("Total area").into_owned(), "total_area", crate::entities::common::format_area(area));
        insert_total(&mut result, "length", t!("Total length").into_owned(), "total_length", crate::entities::common::format_length(length));
    }
    // The same for 2D polylines, spline-fit ones included (#5004).
    if selected.len() > 1
        && selected
            .iter()
            .all(|(_, entity)| matches!(entity, document::EntityType::Polyline2D(_)))
    {
        let (area, length) = selected
            .iter()
            .filter_map(|(_, entity)| match entity {
                document::EntityType::Polyline2D(pline) => Some(crate::entities::polyline::polyline2d_area_length(pline)),
                _ => None,
            })
            .fold((0.0, 0.0), |(a, l), (area, length)| (a + area, l + length));
        insert_total(&mut result, "pl2_area", t!("Total area").into_owned(), "total_area", crate::entities::common::format_area(area));
        insert_total(&mut result, "pl2_length", t!("Total length").into_owned(), "total_length", crate::entities::common::format_length(length));
    }
    result
}

/// Inserts a read-only total row below the first row of `field`.
fn insert_total(result: &mut [crate::scene::model::object::PropSection], field: &str, label: String, total_field: &'static str, value: String) {
    for section in result.iter_mut() {
        if let Some(at) = section.props.iter().position(|p| p.field == field) {
            section.props.insert(
                at + 1,
                crate::scene::model::object::Property {
                    label,
                    field: total_field,
                    value: crate::scene::model::object::PropValue::ReadOnly(value),
                },
            );
            return;
        }
    }
}

fn aggregate_solid_history_sections(
    document: &document::Document,
    handles: &[Handle],
) -> Vec<crate::scene::model::object::PropSection> {
    let mut sections = handles
        .iter()
        .map(|handle| crate::scene::model::solid_history::primitive_properties(document, *handle));
    let Some(mut merged) = sections.next() else {
        return Vec::new();
    };
    if merged.is_empty() {
        return Vec::new();
    }
    for next in sections {
        if next.is_empty() {
            return Vec::new();
        }
        intersect_into(&mut merged, &next);
    }
    merged
}

fn retain_compact_solid_sections(sections: &mut Vec<crate::scene::model::object::PropSection>) {
    sections.iter_mut().for_each(|section| {
        let internal_surface_section = section
            .props
            .iter()
            .any(|property| property.field == "srf_kind");
        section.props.retain(|property| {
            matches!(
                property.field,
                "color"
                    | "layer"
                    | "linetype"
                    | "linetype_scale"
                    | "plot_style"
                    | "lineweight"
                    | "transparency"
                    | "hyperlink"
                    | "material"
                    // A plugin's declared XDATA rows stay on a compact
                    // solid too (#4962); the raw Extended Data row does not.
                    | "plugin_xdata_value"
            ) || (!internal_surface_section
                && crate::scene::model::solid_history::is_specialized_property(property.field))
        });
    });
    sections.retain(|section| !section.props.is_empty());
}

/// Intersect `acc` with `right` in place — one fold step of the former
/// `merge_sections(left, right)` helper, with identical semantics:
///
/// * `acc` keeps its section order, section titles, row order, labels, and
///   `field` ids (rows are matched, never re-keyed);
/// * each `acc` section/row matches the FIRST `right` entry carrying the same
///   title / `field` (mirroring the old linear `.find`s);
/// * rows absent from either side drop, as do sections left with no rows;
/// * surviving values fold through [`merge_prop_value`]; a value equal to its
///   counterpart is kept as-is, so identical selections clone nothing.
fn intersect_into(
    acc: &mut Vec<crate::scene::model::object::PropSection>,
    right: &[crate::scene::model::object::PropSection],
) {
    // Borrowed key: (tag, nth) equality on &str matches the owned
    // (String, nth) form, without cloning the tag per comparison.
    fn attr_key(p: &crate::scene::model::object::Property) -> Option<(&str, usize)> {
        match &p.value {
            crate::scene::model::object::PropValue::AttrText { tag, nth, .. } => {
                Some((tag.as_str(), *nth))
            }
            _ => None,
        }
    }
    // Property sections are small. Avoid allocating hash maps for every one
    // of thousands of selected entities while retaining first-match behavior.
    acc.retain_mut(|section| {
        let Some(other_section) = right.iter().find(|other| other.title == section.title) else {
            return false;
        };
        section.props.retain_mut(|prop| {
            // Attribute rows all share `field == "attr"`; pair them by tag and
            // same-tag index instead.
            let key = attr_key(prop);
            let Some(other) = other_section
                .props
                .iter()
                .find(|other| other.field == prop.field && attr_key(other) == key)
            else {
                return false;
            };
            if prop.value != other.value {
                prop.value = merge_prop_value(&prop.value, &other.value);
            }
            true
        });
        !section.props.is_empty()
    });
}

fn merge_prop_value(
    left: &crate::scene::model::object::PropValue,
    right: &crate::scene::model::object::PropValue,
) -> crate::scene::model::object::PropValue {
    use crate::scene::model::object::PropValue;

    if left == right {
        return left.clone();
    }

    match (left, right) {
        (
            PropValue::ChoiceWithTooltip {
                options, tooltip, ..
            },
            PropValue::ChoiceWithTooltip {
                options: other_options,
                tooltip: other_tooltip,
                ..
            },
        ) => {
            let mut merged_options = options.clone();
            for option in other_options {
                if !merged_options.contains(option) {
                    merged_options.push(option.clone());
                }
            }
            PropValue::ChoiceWithTooltip {
                selected: VARIES_LABEL.into(),
                options: merged_options,
                tooltip: if tooltip == other_tooltip {
                    tooltip.clone()
                } else {
                    String::new()
                },
            }
        }
        (PropValue::LayerChoice(_), PropValue::LayerChoice(_)) => {
            PropValue::LayerChoice(VARIES_LABEL.into())
        }
        (PropValue::ColorChoice(_), PropValue::ColorChoice(_))
        | (PropValue::NamedColorChoice { .. }, PropValue::NamedColorChoice { .. })
        | (PropValue::ColorChoice(_), PropValue::NamedColorChoice { .. })
        | (PropValue::NamedColorChoice { .. }, PropValue::ColorChoice(_))
        | (PropValue::ColorVaries, _)
        | (_, PropValue::ColorVaries) => PropValue::ColorVaries,
        (PropValue::LwChoice(_), PropValue::LwChoice(_))
        | (PropValue::LwVaries, _)
        | (_, PropValue::LwVaries) => PropValue::LwVaries,
        (
            PropValue::FieldLwChoice { field, .. },
            PropValue::FieldLwChoice {
                field: other_field, ..
            },
        ) if field == other_field => PropValue::FieldLwVaries { field },
        (PropValue::FieldLwVaries { field }, _) | (_, PropValue::FieldLwVaries { field }) => {
            PropValue::FieldLwVaries { field }
        }
        (PropValue::LinetypeChoice(_), PropValue::LinetypeChoice(_)) => {
            PropValue::LinetypeChoice(VARIES_LABEL.into())
        }
        (
            PropValue::Choice { options, .. },
            PropValue::Choice {
                options: other_options,
                ..
            },
        ) => {
            let mut merged_options = options.clone();
            for opt in other_options {
                if !merged_options.contains(opt) {
                    merged_options.push(opt.clone());
                }
            }
            PropValue::Choice {
                selected: VARIES_LABEL.into(),
                options: merged_options,
            }
        }
        (
            PropValue::EditChoice { options, .. },
            PropValue::EditChoice {
                options: other_options,
                ..
            },
        ) => {
            let mut merged_options = options.clone();
            for opt in other_options {
                if !merged_options.contains(opt) {
                    merged_options.push(opt.clone());
                }
            }
            PropValue::EditChoice {
                value: VARIES_LABEL.into(),
                options: merged_options,
            }
        }
        (PropValue::AttrText { tag, nth, .. }, PropValue::AttrText { .. }) => {
            PropValue::AttrText {
                tag: tag.clone(),
                nth: *nth,
                value: VARIES_LABEL.into(),
            }
        }
        (PropValue::EditText(_), PropValue::EditText(_)) => {
            PropValue::EditText(VARIES_LABEL.into())
        }
        (PropValue::EditNumber(_, kind), PropValue::EditNumber(_, other)) if kind == other => {
            PropValue::EditNumber(VARIES_LABEL.into(), *kind)
        }
        // The same field built as a checked and an unchecked number row.
        (
            PropValue::EditText(_) | PropValue::EditNumber(..),
            PropValue::EditText(_) | PropValue::EditNumber(..),
        ) => PropValue::EditText(VARIES_LABEL.into()),
        (PropValue::PlainText(_), PropValue::PlainText(_)) => {
            PropValue::PlainText(VARIES_LABEL.into())
        }
        (PropValue::Hyperlink(_), PropValue::Hyperlink(_)) => {
            PropValue::Hyperlink(VARIES_LABEL.into())
        }
        (PropValue::ReadOnly(_), PropValue::ReadOnly(_)) => {
            PropValue::ReadOnly(VARIES_LABEL.into())
        }
        (PropValue::ReadOnlyWithTooltip { tooltip, .. }, PropValue::ReadOnlyWithTooltip { .. }) => {
            PropValue::ReadOnlyWithTooltip {
                value: VARIES_LABEL.into(),
                tooltip: tooltip.clone(),
            }
        }
        (PropValue::ReadOnly(_), PropValue::ReadOnlyWithTooltip { tooltip, .. })
        | (PropValue::ReadOnlyWithTooltip { tooltip, .. }, PropValue::ReadOnly(_)) => {
            PropValue::ReadOnlyWithTooltip {
                value: VARIES_LABEL.into(),
                tooltip: tooltip.clone(),
            }
        }
        (PropValue::HatchPatternChoice(_), PropValue::HatchPatternChoice(_)) => {
            PropValue::HatchPatternChoice(VARIES_LABEL.into())
        }
        (
            PropValue::BoolToggle { field, .. },
            PropValue::BoolToggle {
                field: other_field, ..
            },
        ) if field == other_field => PropValue::ReadOnly(VARIES_LABEL.into()),
        _ => left.clone(),
    }
}

/// What a following line follows (FOLLOWLINE), at which distance, and whether
/// its source is there.
fn follow_section(
    doc: &document::Document,
    handle: Handle,
) -> Option<crate::scene::model::object::PropSection> {
    use crate::entities::common::ro_prop;
    let follow = crate::entities::follow_line::of(doc, handle)?;
    let source = match doc.get_entity(follow.root) {
        Some(document::EntityType::Insert(insert)) => insert.block_name.clone(),
        Some(_) => t!("Line").into_owned(),
        None => String::new(),
    };
    let found = crate::scene::follow_line::source_ends(doc, &follow).is_some();
    Some(crate::scene::model::object::PropSection {
        title: crate::tr!("follow-line", "section"),
        props: vec![
            ro_prop(&crate::tr!("follow-line", "source-row"), "follow_source", source),
            ro_prop(
                &crate::tr!("follow-line", "distance-row"),
                "follow_distance",
                crate::entities::common::format_length(follow.offset.abs()),
            ),
            ro_prop(
                &crate::tr!("follow-line", "status-row"),
                "follow_status",
                if found { t!("Associated") } else { t!("Unresolved reference") }.into_owned(),
            ),
        ],
    })
}

/// Set the first property row matching `field` (across all sections) to a
/// read-only `value`. No-op when the field is absent. Used to fill the
/// doc-dependent placeholder rows the entity builders leave empty.
/// An external reference's rows as the reference application lists them:
/// Insertion point X/Y/Z, Scale X/Y/Z without the unit conversion the INSERT
/// carries (no uniform-scale or Annotative rows), Saved Path after the name
/// and Layer property overrides last.
fn xref_rows(
    sections: &mut [crate::scene::model::object::PropSection],
    ins: &document::entities::Insert,
    saved_path: &str,
    factor: f64,
    overrides: bool,
) {
    use crate::entities::common::{edit_prop, ro_prop};
    let factor = if factor.abs() > 0.0 { factor } else { 1.0 };
    for section in sections.iter_mut() {
        for prop in section.props.iter_mut() {
            let label = match prop.field {
                "ins_x" => "Insertion point X",
                "ins_y" => "Insertion point Y",
                "ins_z" => "Insertion point Z",
                _ => continue,
            };
            prop.label = t!(label).into_owned();
        }
        let scale_at = section.props.iter().position(|p| {
            matches!(
                p.field,
                "x_scale" | "y_scale" | "z_scale" | "u_scale" | "ins_uniform"
            )
        });
        section.props.retain(|p| {
            !matches!(
                p.field,
                "x_scale" | "y_scale" | "z_scale" | "u_scale" | "ins_uniform" | "annotative"
            )
        });
        if let Some(at) = scale_at {
            let at = at.min(section.props.len());
            section.props.splice(
                at..at,
                [
                    edit_prop(
                        t!("Scale X").as_ref(),
                        "xref_x_scale",
                        ins.x_scale() / factor,
                    ),
                    edit_prop(
                        t!("Scale Y").as_ref(),
                        "xref_y_scale",
                        ins.y_scale() / factor,
                    ),
                    edit_prop(
                        t!("Scale Z").as_ref(),
                        "xref_z_scale",
                        ins.z_scale() / factor,
                    ),
                ],
            );
        }
        if let Some(at) = section.props.iter().position(|p| p.field == "block") {
            section.props.insert(
                at + 1,
                ro_prop(
                    t!("Saved Path").as_ref(),
                    "xref_saved_path",
                    crate::modules::insert::xref_cmd::display_path(saved_path),
                ),
            );
        }
        if section.props.iter().any(|p| p.field == "unit_factor") {
            section.props.push(ro_prop(
                t!("Layer property overrides").as_ref(),
                "xref_layer_overrides",
                if overrides { t!("Yes") } else { t!("No") }.into_owned(),
            ));
        }
    }
}

fn set_row(sections: &mut [crate::scene::model::object::PropSection], field: &str, value: String) {
    for section in sections.iter_mut() {
        if let Some(row) = section.props.iter_mut().find(|p| p.field == field) {
            row.value = crate::scene::model::object::PropValue::ReadOnly(value);
            return;
        }
    }
}

/// Replace a row's value with an arbitrary control (editable field, dropdown,
/// colour picker …) rather than plain read-only text.
/// A dimensional constraint's Properties as the reference shows them: the
/// Constraint rows, then only the text rotation for a dynamic dimension
/// and the full dimension sections for an annotational one.
/// A Yes/No list row, as the reference shows on/off object properties.
fn yes_no_choice(flag: bool) -> crate::scene::model::object::PropValue {
    crate::scene::model::object::PropValue::Choice {
        selected: if flag { t!("Yes") } else { t!("No") }.into_owned(),
        options: vec![t!("Yes").into_owned(), t!("No").into_owned()],
    }
}

fn dynamic_dimension_sections(
    scene: &crate::scene::Scene,
    handle: Handle,
    set: &crate::scene::parametric_constraints::ParametricConstraintSet,
    constraint: &crate::scene::parametric_constraints::ParametricConstraint,
    sections: Vec<crate::scene::model::object::PropSection>,
) -> Vec<crate::scene::model::object::PropSection> {
    use crate::scene::model::object::{PropSection, PropValue, Property};
    use crate::scene::named_parameters::DrivingValue;
    let table = if set.local_parameters.is_empty() {
        scene.named_parameters()
    } else {
        &set.local_parameters
    };
    let reference = !constraint.enabled;
    let annotational = scene.dimension_is_annotational(handle);
    let (name, expression, value, description) = match &constraint.driving_param {
        Some(DrivingValue::Named(name)) => (
            name.clone(),
            table
                .iter()
                .find(|parameter| &parameter.name == name)
                .map(|parameter| parameter.source.clone())
                .unwrap_or_default(),
            table.resolve(name).ok(),
            table.description(name).to_string(),
        ),
        Some(DrivingValue::Literal(value)) => (
            String::new(),
            format!("{value}"),
            Some(*value),
            String::new(),
        ),
        None => (String::new(), String::new(), None, String::new()),
    };
    let row = |label: &str, field: &'static str, value: PropValue| Property {
        label: label.to_string(),
        field,
        value,
    };
    let text_rotation = sections
        .iter()
        .flat_map(|section| section.props.iter())
        .find(|property| property.field == "text_rotation")
        .cloned();
    let mut result = vec![PropSection {
        title: t!("Constraint").into_owned(),
        props: vec![
            row(
                t!("Constraint Form").as_ref(),
                "dyn_constraint_form",
                PropValue::Choice {
                    selected: if annotational {
                        "Annotational"
                    } else {
                        "Dynamic"
                    }
                    .to_string(),
                    options: vec!["Dynamic".to_string(), "Annotational".to_string()],
                },
            ),
            row(
                t!("Reference").as_ref(),
                "dyn_constraint_reference",
                yes_no_choice(reference),
            ),
            row(
                t!("Name").as_ref(),
                "dyn_constraint_name",
                PropValue::EditText(name),
            ),
            row(
                t!("Expression").as_ref(),
                "dyn_constraint_expression",
                // A reference constraint's expression is the measurement.
                if reference {
                    PropValue::ReadOnly(expression)
                } else {
                    PropValue::EditText(expression)
                },
            ),
            row(
                t!("Value").as_ref(),
                "dyn_constraint_value",
                // An angle's value reads at the angular precision, as on the
                // dimension and in -PARAMETERS.
                PropValue::ReadOnly(match (&constraint.driving_param, value) {
                    (Some(DrivingValue::Named(name)), Some(value))
                        if set.local_parameters.is_empty() =>
                    {
                        let kinds = scene.parameter_kinds();
                        scene.parameter_value_display(value, kinds.get(name).copied())
                    }
                    (Some(DrivingValue::Named(_)), None) if set.local_parameters.is_empty() => {
                        "**".to_string()
                    }
                    _ => value.map(|v| format!("{v:.4}")).unwrap_or_default(),
                }),
            ),
            row(
                t!("Description").as_ref(),
                "dyn_constraint_description",
                PropValue::EditText(description),
            ),
        ],
    }];
    if annotational {
        // The reference lists General first, then the constraint, then the
        // dimension's own groups; the constraint's dimension is not an
        // associative dimension to it, and its text is the constraint's.
        let mut sections = sections;
        sections.retain(|section| {
            section.title != t!("3D Visualization").as_ref() && section.title != "Associative Data"
        });
        for section in &mut sections {
            section
                .props
                .retain(|property| property.field != "association_status");
            for property in &mut section.props {
                match property.field {
                    "associative" => property.value = PropValue::ReadOnly("No".to_string()),
                    "text_override" => {
                        if let PropValue::PlainText(text)
                        | PropValue::EditText(text)
                        | PropValue::EditNumber(text, _) = &property.value
                        {
                            property.value = PropValue::ReadOnly(text.clone());
                        }
                    }
                    _ => {}
                }
            }
        }
        let constraint_section = result.remove(0);
        let general = (!sections.is_empty()).then(|| sections.remove(0));
        result = general
            .into_iter()
            .chain(std::iter::once(constraint_section))
            .chain(sections)
            .collect();
    } else if let Some(text_rotation) = text_rotation {
        result.push(PropSection {
            title: t!("Text").into_owned(),
            props: vec![text_rotation],
        });
    }
    result
}

fn color_dependent_plot_style() -> PropValue {
    PropValue::ReadOnlyWithTooltip {
        value: t!("ByColor").into_owned(),
        tooltip: t!("Plot style is locked to color in Color-Dependent (CTB) mode").into_owned(),
    }
}

fn set_row_value(
    sections: &mut [crate::scene::model::object::PropSection],
    field: &str,
    value: crate::scene::model::object::PropValue,
) {
    for section in sections.iter_mut() {
        if let Some(row) = section.props.iter_mut().find(|p| p.field == field) {
            row.value = value;
            return;
        }
    }
}

/// A choice row's selection, adding the value to its options when missing.
fn set_choice_with(
    sections: &mut [crate::scene::model::object::PropSection],
    field: &str,
    value: String,
) {
    use crate::scene::model::object::PropValue;
    for section in sections.iter_mut() {
        if let Some(row) = section.props.iter_mut().find(|p| p.field == field) {
            match &mut row.value {
                PropValue::Choice { selected, options } => {
                    if !options.contains(&value) {
                        options.push(value.clone());
                    }
                    *selected = value;
                }
                PropValue::ReadOnly(current) => *current = value,
                _ => {}
            }
            return;
        }
    }
}

fn update_row_text(
    sections: &mut [crate::scene::model::object::PropSection],
    field: &str,
    value: String,
) {
    use crate::scene::model::object::PropValue;
    for section in sections.iter_mut() {
        let Some(row) = section
            .props
            .iter_mut()
            .find(|property| property.field == field)
        else {
            continue;
        };
        match &mut row.value {
            PropValue::ReadOnly(current)
            | PropValue::EditText(current)
            | PropValue::EditNumber(current, _)
            | PropValue::PlainText(current)
            | PropValue::Hyperlink(current) => *current = value,
            PropValue::ReadOnlyWithTooltip { value: current, .. } => *current = value,
            PropValue::Choice { selected, .. } | PropValue::ChoiceWithTooltip { selected, .. } => {
                *selected = value
            }
            _ => {}
        }
        return;
    }
}

fn update_row_toggle(
    sections: &mut [crate::scene::model::object::PropSection],
    field: &str,
    value: bool,
) {
    use crate::scene::model::object::PropValue;
    for section in sections.iter_mut() {
        let Some(row) = section
            .props
            .iter_mut()
            .find(|property| property.field == field)
        else {
            continue;
        };
        match &mut row.value {
            PropValue::BoolToggle { value: current, .. } => *current = value,
            PropValue::ReadOnly(current) => {
                *current = if value { t!("Yes") } else { t!("No") }.into_owned()
            }
            PropValue::ReadOnlyWithTooltip { value: current, .. } => {
                *current = if value { t!("Yes") } else { t!("No") }.into_owned()
            }
            _ => {}
        }
        return;
    }
}

fn update_row_color(
    sections: &mut [crate::scene::model::object::PropSection],
    field: &str,
    color: document::types::Color,
) {
    use crate::scene::model::object::PropValue;
    let label = match color {
        document::types::Color::None => "None".to_string(),
        document::types::Color::ByLayer => "ByLayer".to_string(),
        document::types::Color::ByBlock => "ByBlock".to_string(),
        document::types::Color::Index(index) => index.to_string(),
        document::types::Color::Rgb { r, g, b } => format!("{r},{g},{b}"),
    };
    for section in sections.iter_mut() {
        let Some(row) = section
            .props
            .iter_mut()
            .find(|property| property.field == field)
        else {
            continue;
        };
        match &mut row.value {
            PropValue::ColorChoice(current) => *current = color,
            PropValue::NamedColorChoice { .. } => row.value = PropValue::ColorChoice(color),
            PropValue::ReadOnly(current) => *current = label,
            PropValue::ReadOnlyWithTooltip { value: current, .. } => *current = label,
            _ => {}
        }
        return;
    }
}

/// The plot styles an object of the drawing can have.
fn plot_style_options(doc: &document::Document) -> Vec<String> {
    let mut options: Vec<String> = ["ByLayer", "ByBlock", "Normal"].map(String::from).into();
    for (name, _) in plot_style_entries(doc).into_iter().flatten() {
        if !options.contains(name) {
            options.push(name.clone());
        }
    }
    options
}

/// The lineweight dropdown options (named defaults + the standard millimetre
/// steps), matching the labels `dim_lineweight_label` produces.
/// An object's named plot style as the drawing calls it: ByLayer, ByBlock,
/// Normal, or the name its handle has in the plot style dictionary.
pub(crate) fn plot_style_name(
    doc: &document::Document,
    flags: u8,
    handle: Option<document::Handle>,
) -> String {
    match flags {
        0 => "ByLayer".to_string(),
        1 => "ByBlock".to_string(),
        2 => "Normal".to_string(),
        _ => handle
            .and_then(|ph| {
                plot_style_entries(doc)?
                    .iter()
                    .find(|(_, h)| *h == ph)
                    .map(|(n, _)| n.clone())
            })
            .unwrap_or_else(|| "ByLayer".to_string()),
    }
}

/// Entries of the drawing's ACAD_PLOTSTYLENAME dictionary. Drawings keep it
/// as a dictionary with default (Normal). The root dictionary's entry wins:
/// a DXF read leaves the header pointer empty or on the new document's own
/// dictionary, not the file's.
pub(crate) fn plot_style_entries(
    doc: &document::Document,
) -> Option<&[(String, document::Handle)]> {
    use document::objects::ObjectType;
    let entries = |handle: document::Handle| match doc.objects.get(&handle)? {
        ObjectType::DictionaryWithDefault(d) => Some(&d.entries[..]),
        ObjectType::Dictionary(d) => Some(&d.entries[..]),
        _ => None,
    };
    crate::scene::annotative::as_dict(doc, doc.header.named_objects_dict_handle)
        .and_then(|root| {
            root.entries
                .iter()
                .find(|(name, _)| name == "ACAD_PLOTSTYLENAME")
        })
        .and_then(|(_, handle)| entries(*handle))
        .or_else(|| entries(doc.header.acad_plotstylename_dict_handle))
}

/// The placeholder of the named plot style `name` in the drawing's
/// ACAD_PLOTSTYLENAME dictionary (matched ignoring case), added to the
/// dictionary when it has none by that name. `None` when the drawing has no
/// such dictionary (a colour-dependent drawing).
pub(crate) fn ensure_plot_style_entry(
    doc: &mut document::Document,
    name: &str,
) -> Option<document::Handle> {
    use document::objects::{ObjectType, PlaceHolder};
    if let Some((_, handle)) = plot_style_entries(doc)?
        .iter()
        .find(|(entry, _)| entry.eq_ignore_ascii_case(name))
    {
        return Some(*handle);
    }
    let dictionary = crate::scene::annotative::as_dict(doc, doc.header.named_objects_dict_handle)
        .and_then(|root| {
            root.entries
                .iter()
                .find(|(entry, _)| entry == "ACAD_PLOTSTYLENAME")
                .map(|(_, handle)| *handle)
        })
        .unwrap_or(doc.header.acad_plotstylename_dict_handle);
    let handle = doc.allocate_handle();
    let mut placeholder = PlaceHolder::new();
    placeholder.handle = handle;
    placeholder.owner = dictionary;
    let entries = match doc.objects.get_mut(&dictionary)? {
        ObjectType::DictionaryWithDefault(d) => &mut d.entries,
        ObjectType::Dictionary(d) => &mut d.entries,
        _ => return None,
    };
    entries.push((name.to_string(), handle));
    doc.objects.insert(handle, ObjectType::PlaceHolder(placeholder));
    Some(handle)
}

pub(crate) fn lineweight_options() -> Vec<String> {
    crate::entities::common::lineweight_options()
}

/// Inverse of `dim_lineweight_label`: a lineweight label → DIMLWD enum value.
pub(crate) fn dim_lineweight_from_label(label: &str) -> i16 {
    match label.trim() {
        "ByLayer" => -1,
        "ByBlock" => -2,
        "Default" => -3,
        s => s
            .trim_end_matches("mm")
            .trim()
            .parse::<f64>()
            .map(|mm| (mm * 100.0).round() as i16)
            .unwrap_or(-3),
    }
}

/// The vertical-text-position dropdown options, matching `dimtad_label`.
pub(crate) fn tad_options() -> Vec<String> {
    ["Centered", "Above", "Outside", "JIS", "Below"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// Inverse of `dimtad_label`: a vertical-position label → DIMTAD value.
pub(crate) fn dimtad_from_label(label: &str) -> i16 {
    match label.trim() {
        "Above" => 1,
        "Outside" => 2,
        "JIS" => 3,
        "Below" => 4,
        _ => 0,
    }
}

/// Resolve a dimension style by name (case-insensitive), falling back to
/// "Standard" when the name is blank.
fn find_dim_style<'a>(
    doc: &'a document::Document,
    name: &str,
) -> Option<&'a document::tables::DimStyle> {
    doc.dim_styles.iter().find(|s| {
        s.name.eq_ignore_ascii_case(name)
            || (name.trim().is_empty() && s.name.eq_ignore_ascii_case("Standard"))
    })
}

/// Insert `row` immediately after the first property whose field matches.
fn insert_row_after(
    sections: &mut [crate::scene::model::object::PropSection],
    field: &str,
    row: crate::scene::model::object::Property,
) {
    for section in sections.iter_mut() {
        if let Some(idx) = section.props.iter().position(|p| p.field == field) {
            section.props.insert(idx + 1, row);
            return;
        }
    }
}

/// Vertical text placement (DIMTAD) label.
fn dimtad_label(dimtad: i16) -> &'static str {
    match dimtad {
        1 => "Above",
        2 => "Outside",
        3 => "JIS",
        4 => "Below",
        _ => "Centered",
    }
}

/// Friendly arrowhead name from an arrowhead block-record name (the `_CLOSED…`
/// style internal names map to their palette labels; a null/empty name is the
/// closed-filled default).
pub(crate) fn arrowhead_label(name: &str) -> String {
    let key = name.trim().trim_start_matches('_').to_ascii_uppercase();
    let label = match key.as_str() {
        "" | "CLOSEDFILLED" => "Closed filled",
        "CLOSED" => "Closed",
        "CLOSEDBLANK" => "Closed blank",
        "DOT" => "Dot",
        "DOTSMALL" => "Dot small",
        "DOTBLANK" => "Dot blank",
        "SMALLDOTBLANK" => "Dot small blank",
        "ORIGIN" => "Origin indicator",
        "ORIGIN2" => "Origin indicator 2",
        "OPEN" => "Open",
        "OPEN90" => "Right angle",
        "OPEN30" => "Open 30",
        "NONE" => "None",
        "OBLIQUE" => "Oblique",
        "ARCHTICK" => "Architectural tick",
        "BOXBLANK" => "Box",
        "BOXFILLED" => "Box filled",
        "DATUMBLANK" => "Datum triangle",
        "DATUMFILLED" => "Datum triangle filled",
        "INTEGRAL" => "Integral",
        _ => return name.to_string(),
    };
    label.to_string()
}

/// The leader's arrowhead label, resolved from the dim style's DIMLDRBLK block.
fn leader_arrow_label(
    doc: &document::Document,
    ds: &document::tables::DimStyle,
    arrow_enabled: bool,
) -> String {
    if !arrow_enabled {
        return "None".to_string();
    }
    if ds.dimldrblk.is_null() {
        return "Closed filled".to_string();
    }
    doc.block_records
        .iter()
        .find(|b| b.handle == ds.dimldrblk)
        .map(|b| arrowhead_label(&b.name))
        .unwrap_or_else(|| "Closed filled".to_string())
}

/// DIMLWD lineweight enum → label.
fn dim_lineweight_label(dimlwd: i16) -> String {
    crate::entities::common::lineweight_label(dimlwd)
}

pub(crate) use crate::entities::units::{insunits_name, insunits_to_mm};
pub(crate) use crate::modules::insert::insert_block::insert_unit_scale;

pub(in crate::app) fn format_unit_factor(factor: f64) -> String {
    let magnitude = factor.abs();
    if magnitude > 0.0 && !(1.0e-4..1.0e7).contains(&magnitude) {
        format!("{factor:.4e}")
    } else {
        format!("{factor:.4}")
    }
}

fn apply_insert_unit_scale(ins: &mut document::entities::Insert, ratio: f64) -> bool {
    const MIN_INSERT_SCALE: f64 = 1.0e-12;
    if [ins.x_scale(), ins.y_scale(), ins.z_scale()]
        .into_iter()
        .map(|scale| scale * ratio)
        .any(|scale| !scale.is_finite() || scale.abs() < MIN_INSERT_SCALE)
    {
        return false;
    }

    let origin = ins.get_transform().apply(Vector3::ZERO);
    ins.apply_transform(&Transform::from_translation(-origin));
    ins.apply_transform(&Transform::from_scale(ratio));
    ins.apply_transform(&Transform::from_translation(origin));
    true
}

/// The refusal when a fixed constraint holds an object an edit would move.
pub(crate) const HELD_BY_FIXED: &str = "The object is held by a fixed constraint.";

/// Whether a Properties row writes the object's geometry. Read-only rows
/// cannot move anything and keep their own refusal.
pub(crate) fn property_edits_geometry(p: &crate::scene::model::object::Property) -> bool {
    use crate::scene::model::object::PropValue;
    !matches!(
        p.value,
        PropValue::ReadOnly(_) | PropValue::ReadOnlyWithTooltip { .. }
    ) && field_moves_geometry(p.field)
}

/// Whether the row named `field` changes the shape or placement of a curve.
/// Covers every entity a Fixed constraint can hold — line, circle, arc,
/// ellipse, spline and polyline, 2D or 3D. The count and index rows, the
/// visible/hidden toggles and linetype generation are excluded: they say what
/// the panel shows or how the curve is drawn between its points. Also left
/// out: the stored fit tolerance, which nothing reads when the curve is drawn,
/// and closing a two-vertex polyline, which adds no drawn segment.
pub(crate) fn field_moves_geometry(field: &str) -> bool {
    const PREFIXES: [&str; 14] = [
        "start_",
        "end_",
        "center_",
        "loc_",
        "ins_",
        "align_",
        "vertex_",
        "normal_",
        "major_",
        "minor_",
        "ctrl_pt_",
        "fit_pt_",
        "pl2_",
        "pl3_vertex_",
    ];
    matches!(
        field,
        "radius"
            | "diameter"
            | "circumference"
            | "area"
            | "major_r"
            | "minor_r"
            | "ratio"
            | "start_angle"
            | "end_angle"
            | "arc_length"
            | "height"
            | "rotation"
            | "width_factor"
            | "oblique_angle"
            | "elevation"
            | "global_width"
            | "bulge"
            | "start_width"
            | "end_width"
            | "weight"
            | "knot_param"
            | "spline_method"
            | "pl_closed"
            | "pl3_closed"
            | "pl3_smooth"
    ) || (PREFIXES.iter().any(|prefix| field.starts_with(prefix))
        && !field.ends_with("_count")
        && !matches!(field, "pl2_ltype_gen" | "pl2_current_vertex"))
}

/// The layers a Layer row offers: the reference's hidden system layers
/// (`*ADSK_CONSTRAINTS`) stay out.
pub(crate) fn property_layer_names(doc: &document::Document) -> Vec<String> {
    property_layer_names_ordered(doc, std::iter::empty())
}

/// The drawing's layers in `order` (the Layer manager's rows), with any the
/// manager has not listed yet appended by name, as the manager sorts them by
/// default. Hidden system layers (`*…`) stay out.
pub(crate) fn property_layer_names_ordered<'a>(
    doc: &document::Document,
    order: impl IntoIterator<Item = &'a str>,
) -> Vec<String> {
    // On a drawing with many xrefs, looking up each manager row by
    // scanning the remaining names made every layout switch quadratic.
    // Use the live table so renamed or newly hidden layers cannot linger.
    let mut rest = std::collections::HashMap::with_capacity(doc.layers.len());
    for layer in doc.layers.iter().filter(|l| !l.name.starts_with('*')) {
        *rest.entry(layer.name.as_str()).or_insert(0usize) += 1;
    }
    let mut out = Vec::with_capacity(rest.len());
    for name in order {
        if let Some(left) = rest.get_mut(name) {
            if *left > 0 {
                out.push(name.to_owned());
                *left -= 1;
            }
        }
    }
    let mut tail: Vec<_> = rest
        .into_iter()
        .filter(|(_, count)| *count != 0)
        .map(|(name, count)| (name.to_lowercase(), name, count))
        .collect();
    tail.sort_unstable();
    for (_, name, count) in tail {
        out.extend((0..count).map(|_| name.to_owned()));
    }
    out
}

/// The linetypes a Linetype row offers: the drawing's, then the catalog's.
pub(crate) fn property_linetype_items(
    doc: &document::Document,
) -> Vec<ui::properties::LinetypeItem> {
    doc.line_types
        .iter()
        .map(|lt| {
            let name = if lt.name.is_empty() {
                "ByLayer".to_string()
            } else {
                lt.name.clone()
            };
            let art = linetypes::extract_pattern(&lt.description);
            ui::properties::LinetypeItem { name, art }
        })
        .chain(super::layers::catalog_linetype_items(doc))
        .collect()
}
