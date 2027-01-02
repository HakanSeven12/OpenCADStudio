//! Building the Properties panel for what is selected.

use super::*;
use crate::scene::block_authoring::edit::Item;
use crate::scene::model::object::{PropSection, Property};

/// The names the drawing offers in the panel's lists.
struct PanelLists {
    layers: Vec<String>,
    linetypes: Vec<ui::properties::LinetypeItem>,
    text_styles: Vec<String>,
}

/// What a rebuild carries over from the panel it replaces.
struct KeptState {
    edit_buf: rustc_hash::FxHashMap<ui::properties::FieldKey, String>,
    active_field: Option<ui::properties::FieldKey>,
    expanded_groups: rustc_hash::FxHashSet<String>,
    collapsed_sections: rustc_hash::FxHashSet<String>,
    handles: Vec<Handle>,
    block_definition: Option<Handle>,
    group: Option<ui::properties::SelectionGroup>,
    prop_vertex: usize,
    prop_vertex_indicator_active: bool,
}

/// A row of the drawing's own state that cannot be edited.
fn read_only(label: &str, value: String) -> Property {
    Property {
        label: label.to_string(),
        field: "drawing_property",
        value: PropValue::ReadOnly(value),
    }
}

impl OpenCADStudio {
    pub(in crate::app) fn refresh_properties(&mut self) {
        // An edit in the tooltip has its panel in this one's place; both are
        // rebuilt when it is done.
        if self.rollover.puts_off_refresh() {
            return;
        }
        if self.pointer_pulses.properties_refresh_pending == Some(self.active_tab) {
            self.pointer_pulses.properties_refresh_pending = None;
        }
        // A 186 468-entity selection spends ~112 ms in here. Split it into the
        // three phases that can own that: resolving the selected handles,
        // building the panel, and syncing the ribbon.
        let t_all = crate::perf::enabled().then(iced::time::Instant::now);
        let i = self.active_tab;
        if self.quick_properties_for.is_some() && !self.quick_properties_shown(i) {
            self.quick_properties_for = None;
        }
        if !crate::entities::object_data::cache_is_prepared(&self.tabs[i].scene.caches.object_data_cache) {
            self.tabs[i].scene.caches.object_data_cache =
                crate::entities::object_data::build_cache(&self.tabs[i].scene.session.document);
        }
        // Note: the color-picker dropdown is intentionally NOT carried over — a
        // rebuild means the selection (or a property) changed, so the dropdown
        // closes, matching the deselect / reselect / click-away expectation.
        let edit_buf = std::mem::take(&mut self.tabs[i].properties.edit_buf);
        let active_field = std::mem::take(&mut self.tabs[i].properties.active_field);
        // Expanded coordinate groups persist across rebuilds AND selection
        // changes — it's a per-user view preference, not per-entity state.
        let expanded_groups = std::mem::take(&mut self.tabs[i].properties.expanded_groups);
        // Section state belongs to the app, not a drawing tab, so the user's
        // collapsed sections carry across every currently open drawing/project.
        // The empty app-level default keeps a first-run palette fully expanded.
        let collapsed_sections = self.collapsed_property_sections.clone();
        // Which entities the previous panel was built for — an uncommitted
        // edit buffer only survives a rebuild for the *same* selection.
        let prev_handles = std::mem::take(&mut self.tabs[i].properties.source_handles);
        let previous_definition = self.tabs[i].properties.block_definition;
        // The only group of a selection was not picked by anyone: it does not
        // narrow the next selection to its type.
        let panel = &self.tabs[i].properties;
        let selected_group =
            panel.selected_group.clone().filter(|_| panel.selection_groups.len() > 1);

        // Seed the per-thread unit context from the document header so the
        // entity property builders (which only see f64 values) can format
        // lengths/angles per LUNITS / LUPREC / AUNITS / AUPREC.
        {
            let h = &self.tabs[i].scene.session.document.header;
            crate::entities::common::set_unit_context(
                crate::entities::common::UnitContext::from_header(h),
            );
            crate::entities::polyline::set_spline_segments(h.spline_segments);
        }
        {
            // Which text styles fix their own height — the height rows read it
            // to decide whether they are editable.
            crate::entities::common::set_fixed_text_heights(&self.tabs[i].scene.session.document);
        }

        // Listed in the Layer manager's order (the ribbon's dropdown reads
        // the same list), so a sort chosen there carries over.
        let layers = property_layer_names_ordered(
            &self.tabs[i].scene.session.document,
            self.tabs[i].layers.layers.iter().map(|l| l.name.as_str()),
        );
        let linetypes = property_linetype_items(&self.tabs[i].scene.session.document);
        let text_styles: Vec<String> = self.tabs[i]
            .scene
            .session.document
            .text_styles
            .iter()
            .map(|style| style.name.trim().to_string())
            .filter(|name| !name.is_empty())
            .collect();
        let lists = PanelLists { layers, linetypes, text_styles };

        // Current-Vertex focus survives only while the same object stays
        // selected; a changed selection resets to the first vertex. Seed the
        // per-thread focus so the polyline property builder / editor targets it.
        // Everything before this is the prelude: the object-data cache, the
        // unit context, the layer and linetype lists.
        let m_prelude = t_all.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        let t_handles = crate::perf::enabled().then(iced::time::Instant::now);
        let cur_handles: Vec<document::Handle> = self.tabs[i]
            .scene
            .selected_handles_in_order()
            .into_iter()
            .filter(|h| self.tabs[i].scene.session.document.get_entity(*h).is_some())
            .collect();
        let handles_ms = t_handles.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
        let same_selection = cur_handles == prev_handles;
        let prop_vertex = self.focused_vertex(i, &cur_handles, same_selection);
        let mut prop_vertex_indicator_active = if same_selection {
            self.tabs[i].properties.prop_vertex_indicator_active
        } else {
            false
        };
        // Picked table cells: the panel shows the first picked cell.
        let mut prop_vertex = prop_vertex;
        let picked = self.picked_table_cells(i, &cur_handles);
        let picked_range = picked.map(|(range, _)| range);
        if let Some((_, first)) = picked {
            prop_vertex = first;
            prop_vertex_indicator_active = true;
        }
        crate::entities::table::set_prop_cell_range(picked_range);
        crate::scene::view::dispatch::set_prop_current_vertex(prop_vertex);
        crate::entities::table::set_prop_current_cell(prop_vertex);
        crate::entities::table::set_prop_current_cell_active(prop_vertex_indicator_active);

        let kept = KeptState {
            edit_buf,
            active_field,
            expanded_groups,
            collapsed_sections,
            handles: prev_handles,
            block_definition: previous_definition,
            group: selected_group,
            prop_vertex,
            prop_vertex_indicator_active,
        };
        let mut new_panel = self.build_panel(i, &cur_handles, lists, kept);
        keep_open_lists(&self.tabs[i].properties, &mut new_panel, same_selection);

        // Right under General: the user's own values come before what the
        // program reads from the object.
        let after_general = new_panel.sections.len().min(1);
        new_panel.sections.splice(after_general..after_general, self.property_set_sections(i, &cur_handles));
        new_panel.field_key_by_id = crate::ui::properties::build_field_key_map(&new_panel.sections);
        *self.tabs[i].properties = new_panel;
        #[cfg(not(target_arch = "wasm32"))]
        self.show_plugin_selection_properties(i);
        self.refresh_selected_grips();
        let m_panel = t_all.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        let t_ribbon = crate::perf::enabled().then(iced::time::Instant::now);
        self.sync_ribbon_from_selection();
        self.sync_underlay_tab();
        if let Some(t) = t_all {
            let ribbon_ms = t_ribbon.map_or(0.0, |r| r.elapsed().as_secs_f64() * 1000.0);
            let total_ms = t.elapsed().as_secs_f64() * 1000.0;
            if total_ms >= 5.0 {
                let prelude = m_prelude.unwrap_or(0.0);
                let panel = m_panel.unwrap_or(0.0);
                crate::perf_record!(
                    "[perf] properties-detail {total_ms:>7.1}ms prelude={prelude:.1} \
handles={handles_ms:.1} panel={:.1} ribbon={ribbon_ms:.1} tail={:.1} selected={}",
                    panel - prelude - handles_ms,
                    total_ms - panel - ribbon_ms,
                    cur_handles.len(),
                );
            }
        }
    }

    /// The vertex the panel edits: kept while the same object stays selected,
    /// and never past the vertices a lone object has.
    fn focused_vertex(&self, i: usize, cur_handles: &[Handle], same_selection: bool) -> usize {
        let prop_vertex = if same_selection {
            self.tabs[i].properties.prop_vertex
        } else {
            0
        };
        if cur_handles.len() == 1 {
            let vertex_count = self.tabs[i]
                .scene
                .session.document
                .get_entity(cur_handles[0])
                .and_then(|entity| match entity {
                    document::EntityType::LwPolyline(polyline) => Some(polyline.vertices.len()),
                    document::EntityType::Polyline2D(polyline) => {
                        Some(crate::entities::polyline::polyline2d_frame_indices(polyline).len())
                    }
                    document::EntityType::PolygonMesh(mesh) => Some(mesh.vertices.len()),
                    document::EntityType::Polyline3D(polyline) => Some(
                        crate::entities::polyline::polyline3d_control_vertex_count(polyline),
                    ),
                    document::EntityType::Leader(leader) => Some(leader.vertices.len()),
                    document::EntityType::Face3D(face) => {
                        Some(if face.is_triangle() { 3 } else { 4 })
                    }
                    document::EntityType::Spline(spline) => {
                        Some(if crate::entities::spline::shows_fit_points(spline) {
                            spline.fit_points.len()
                        } else {
                            crate::entities::spline::control_vertex_count(spline)
                        })
                    }
                    document::EntityType::Table(table) => {
                        Some(table.row_count().saturating_mul(table.column_count()))
                    }
                    _ => None,
                });
            vertex_count.map_or(prop_vertex, |count| {
                prop_vertex.min(count.saturating_sub(1))
            })
        } else {
            prop_vertex
        }
    }

    /// The panel for the selection `cur_handles`, live entities in order.
    fn build_panel(
        &self,
        i: usize,
        cur_handles: &[Handle],
        lists: PanelLists,
        kept: KeptState,
    ) -> ui::PropertiesPanel {
        // `cur_handles` is already ordered and filtered to live entities
        // above. Reusing it avoids rebuilding that entire selection again.
        let selected: Vec<_> = cur_handles
            .iter()
            .filter_map(|&handle| {
                self.tabs[i]
                    .scene
                    .session.document
                    .get_entity(handle)
                    .map(|entity| (handle, entity))
            })
            .collect();
        let mut panel = match selected.len() {
            0 => self.no_selection_panel(i),
            1 => {
                let (handle, source_entity) = selected[0];
                self.one_object_panel(i, handle, source_entity, &lists, kept.prop_vertex)
            }
            // Property aggregation is O(n) per row plus an O(n²) group filter
            // (`group.handles.contains` scans per entity), stalling the rebuild
            // for seconds at tens of thousands of objects. Above the cap show a
            // count-only panel; bulk edits still go through the ribbon.
            n if n > MAX_PROP_AGGREGATE => ui::PropertiesPanel {
                title: t!("%{count} objects selected", count = n).into_owned(),
                ..Default::default()
            },
            _ => self.several_objects_panel(i, &selected, kept.group, &lists, kept.prop_vertex),
        };
        panel.layer_combo = crate::ui::dropdown_list::combo_box::State::new(lists.layers);
        panel.linetype_combo =
            crate::ui::dropdown_list::combo_box::State::new(lists.linetypes.clone());
        panel.lineweight_combo =
            crate::ui::dropdown_list::combo_box::State::new(ui::properties::lw_options());
        panel.linetype_items = lists.linetypes;
        if let Some(section) = self.picked_parts_section(i, &selected) {
            panel.sections.insert(0, section);
        }
        if selected.is_empty() {
            if let Some(item) = self.tabs[i].selected_authoring.and_then(|handle| {
                let session = self.tabs[i].active_block_edit_session()?;
                crate::scene::block_authoring::edit::items(
                    &self.tabs[i].scene.session.document,
                    session.br_handle,
                )
                .into_iter()
                .find(|item| item.handle == handle)
            }) {
                self.authoring_item_page(i, item, &mut panel);
            }
        }
        let new_handles: Vec<document::Handle> = selected.iter().map(|(h, _)| *h).collect();
        let same_target =
            kept.handles == new_handles && kept.block_definition == panel.block_definition;
        let generation = self.tabs[i].properties.block_batch_generation;
        panel.block_batch_generation = if same_target {
            generation
        } else {
            generation.wrapping_add(1)
        };
        if panel.selected_handles() == new_handles {
            if let Some(section) =
                self.batch_block_property_section(i, &new_handles, panel.block_batch_generation)
            {
                panel.sections.push(section);
            }
        }
        // Precompute the focused-id → field-key map for O(1) lookups on
        // `PropSyncActive`; derived from `sections`, so rebuild it here.
        panel.field_key_by_id = crate::ui::properties::build_field_key_map(&panel.sections);
        // The plugin class parameter surface (API v14): one stamped
        // selection rides its class's declared rows. Only the native build
        // carries plugin classes (the wasm build has no plugin registry the
        // section could bind to).
        #[cfg(not(target_arch = "wasm32"))]
        if new_handles.len() == 1 {
            if let Some(section) = self.plugin_class_parameter_section(i, new_handles[0]) {
                panel.sections.push(section);
                panel.field_key_by_id =
                    crate::ui::properties::build_field_key_map(&panel.sections);
            }
        }
        // Carry the in-progress edits only when the selection is unchanged
        // (a commit-triggered rebuild); a genuine selection change starts
        // with a clean buffer so no stale value leaks onto the new entity.
        panel.edit_buf = if same_target {
            kept.edit_buf
        } else {
            Default::default()
        };
        // The active-row highlight only survives a rebuild for the same
        // selection (like the edit buffer); a selection change clears it so
        // an old row isn't marked active against new content.
        panel.active_field = if same_target { kept.active_field } else { None };
        panel.expanded_groups = kept.expanded_groups;
        panel.collapsed_sections = kept.collapsed_sections;
        panel.source_handles = new_handles;
        panel.prop_vertex = kept.prop_vertex;
        panel.prop_vertex_indicator_active = kept.prop_vertex_indicator_active;
        self.apply_links_and_locks(i, &mut panel);
        panel
    }

    /// The layers the Color row speaks of, the rows a parameter can drive, and
    /// what construction geometry and locked layers do to the rows.
    fn apply_links_and_locks(&self, i: usize, panel: &mut ui::PropertiesPanel) {
        let property_handles = panel.selected_handles();
        let property_handles = if property_handles.is_empty() {
            &panel.source_handles
        } else {
            &property_handles
        };
        // The layers ByLayer speaks of on the Color row: those of the
        // objects shown, or the current one.
        let mut shown_layers = rustc_hash::FxHashSet::default();
        {
            let session = &self.tabs[i].scene.session;
            for handle in property_handles.iter().take(MAX_PROP_AGGREGATE) {
                if let Some(entity) = session.document.get_entity(*handle) {
                    shown_layers.insert(entity.common().layer.clone());
                }
            }
            if property_handles.is_empty() {
                let current = &session.document.header.current_layer_name;
                shown_layers.insert(if current.is_empty() {
                    self.tabs[i].active_layer.clone()
                } else {
                    current.clone()
                });
            }
        }
        panel.shown_layers = shown_layers.into_iter().collect();
        panel.property_links = self.property_links(i, property_handles, &panel.sections);
        let locked_only = !property_handles.is_empty()
            && property_handles
                .iter()
                .all(|handle| self.tabs[i].scene.is_layer_locked(*handle));
        if property_handles.iter().any(|handle| {
            self.tabs[i]
                .scene
                .session.document
                .get_entity(*handle)
                .is_some_and(|entity| {
                    crate::scene::block_construction::is_construction(entity.common())
                })
        }) {
            set_row(
                &mut panel.sections,
                "color",
                crate::t!("Construction geometry").into_owned(),
            );
            set_row(
                &mut panel.sections,
                "layer",
                crate::t!("Construction geometry").into_owned(),
            );
            set_row(
                &mut panel.sections,
                "linetype",
                crate::t!("Dashed").into_owned(),
            );
            panel.field_key_by_id = crate::ui::properties::build_field_key_map(&panel.sections);
        }
        if locked_only {
            // A point cloud locked on its own (not by its layer) still
            // takes its Locked row, the way it is unlocked.
            let cloud_lock_only = property_handles
                .iter()
                .all(|handle| self.tabs[i].scene.session.locked_layer_name(*handle).is_none());
            make_sections_read_only(
                &mut panel.sections,
                if cloud_lock_only {
                    &["ext_pcx_locked"]
                } else {
                    &[]
                },
            );
            // Rows demoted to read-only no longer back an editable field;
            // drop them from the id→key map so focus can't map onto them.
            panel.field_key_by_id = crate::ui::properties::build_field_key_map(&panel.sections);
            panel.edit_buf.clear();
            panel.active_field = None;
            panel.color_picker_open = false;
            panel.bg_color_picker_open = false;
            panel.open_color_field = None;
            panel.hatch_pattern_picker_open = false;
            panel.edit_choice_open = None;
        }
    }

    /// What the panel shows with nothing selected: the drawing itself.
    fn no_selection_panel(&self, i: usize) -> ui::PropertiesPanel {
        let tab = &self.tabs[i];
        let scene = &tab.scene;
        let doc = &scene.session.document;
        let material = crate::scene::creation_style::current_material_label(doc);
        let mut sections = vec![
            self.drawing_general_section(i),
            PropSection {
                title: t!("3D Visualization").into_owned(),
                props: vec![Property {
                    label: t!("Material").into_owned(),
                    field: "material",
                    value: PropValue::Choice {
                        selected: material.clone(),
                        options: crate::scene::creation_style::material_options(doc),
                    },
                }],
            },
            self.drawing_plot_section(i),
            PropSection {
                title: t!("View").into_owned(),
                props: view_frame_rows(scene, &tab.ucs_xform()),
            },
            self.drawing_view_section(i),
            self.named_parameters_section(i),
        ];
        if let Some(section) = self.block_property_section(i) {
            sections.insert(5, section);
        }
        ui::PropertiesPanel {
            title: t!("No selection").into_owned(),
            block_definition: tab
                .active_block_edit_session()
                .map(|session| session.br_handle),
            sections,
            ..Default::default()
        }
    }

    /// Brings the General rows of the no-selection panel up to what new objects
    /// get now. The ribbon, the Layer manager, a command, a variable or undo
    /// can change the current layer, color or linetype without a selection
    /// change, so no panel rebuild follows; only these rows are redone.
    pub(in crate::app) fn sync_drawing_general_rows(&mut self) {
        use crate::entities::common::{with_unit_context, UnitContext};
        let i = self.active_tab;
        let Some(tab) = self.tabs.get(i).filter(|tab| !tab.is_start) else {
            return;
        };
        // The view rows are on the no-selection panel alone.
        let of_drawing = tab.properties.sections.iter().any(|section| {
            section.props.first().is_some_and(|row| row.field == super::VIEW_FRAME_FIELD)
        });
        if !of_drawing {
            return;
        }
        let units = UnitContext::from_header(&tab.scene.session.document.header);
        let general = with_unit_context(units, || self.drawing_general_section(i));
        let mut sections = self.tabs[i].properties.sections.iter_mut();
        if let Some(shown) = sections.find(|section| section.title == general.title) {
            *shown = general;
        }
    }

    /// The General section of the drawing: what new objects get.
    fn drawing_general_section(&self, i: usize) -> PropSection {
        let tab = &self.tabs[i];
        let scene = &tab.scene;
        let doc = &scene.session.document;
        let header = &doc.header;
        let format_length = crate::entities::common::format_length;
        let format_decimal = crate::entities::common::format_decimal;
        let current_layer = if header.current_layer_name.is_empty() {
            tab.active_layer.clone()
        } else {
            header.current_layer_name.clone()
        };
        let current_linetype = if !header.current_linetype_name.is_empty() {
            header.current_linetype_name.clone()
        } else if !header.current_linetype_handle.is_null() {
            doc.line_types
                .iter()
                .find(|line_type| line_type.handle == header.current_linetype_handle)
                .map(|line_type| line_type.name.clone())
                .unwrap_or_else(|| "ByLayer".to_string())
        } else {
            "ByLayer".to_string()
        };
        PropSection {
            title: t!("General").into_owned(),
            props: vec![
                read_only(t!("AC Version").as_ref(), {
                    use document::DxfVersion::*;
                    let version = doc.dwg_source_version.unwrap_or(doc.version);
                    let release = match version {
                        AC1009 => "R11/R12",
                        AC1012 => "R13",
                        AC1014 => "R14",
                        AC1015 => "2000-2002",
                        AC1018 => "2004-2006",
                        AC1021 => "2007-2009",
                        AC1024 => "2010-2012",
                        AC1027 => "2013-2017",
                        AC1032 => "2018+",
                        Unknown => "",
                    };
                    if release.is_empty() {
                        version.as_str().to_string()
                    } else {
                        format!("{} ({release})", version.as_str())
                    }
                }),
                Property {
                    label: t!("Color").into_owned(),
                    field: "color",
                    value: PropValue::ColorChoice(header.current_entity_color),
                },
                Property {
                    label: t!("Layer").into_owned(),
                    field: "layer",
                    value: PropValue::LayerChoice(current_layer),
                },
                Property {
                    label: t!("Linetype").into_owned(),
                    field: "linetype",
                    value: PropValue::LinetypeChoice(current_linetype),
                },
                read_only(
                    t!("Linetype scale").as_ref(),
                    format_decimal(header.current_entity_linetype_scale),
                ),
                Property {
                    label: t!("Lineweight").into_owned(),
                    field: "line_weight",
                    value: PropValue::LwChoice(
                        document::types::LineWeight::from_value(
                            header.current_line_weight,
                        ),
                    ),
                },
                Property {
                    label: t!("Transparency").into_owned(),
                    field: "transparency",
                    value: PropValue::EditChoice {
                        value:
                            crate::scene::creation_style::current_transparency_label(
                                self.tabs[i]
                                    .scene
                                    .session.document
                                    .current_entity_transparency(),
                            ),
                        options: crate::scene::creation_style::transparency_options(
                        ),
                    },
                },
                read_only(
                    t!("Thickness").as_ref(),
                    format_length(header.thickness),
                ),
            ],
        }
    }

    /// The Plot style section of the drawing and its layout.
    fn drawing_plot_section(&self, i: usize) -> PropSection {
        let tab = &self.tabs[i];
        let scene = &tab.scene;
        let doc = &scene.session.document;
        let header = &doc.header;
        let plot_style = if header.plotstyle_mode {
            "ByColor"
        } else {
            match header.current_plotstyle_type {
                1 => "ByBlock",
                2 => "Normal",
                3 => "ByObject",
                _ => "ByLayer",
            }
        };
        let layout_plot_table = doc.objects.values().find_map(|object| {
            let document::objects::ObjectType::Layout(layout) = object else {
                return None;
            };
            (layout.name == scene.session.current_layout
                && !layout.plot_style_sheet.trim().is_empty())
            .then(|| layout.plot_style_sheet.clone())
        });
        let plot_table = layout_plot_table
            .or_else(|| {
                (!header.stylesheet.trim().is_empty())
                    .then(|| header.stylesheet.clone())
            })
            .unwrap_or_else(|| "None".to_string());
        let mut plot_table_options = vec!["None".to_string()];
        plot_table_options.extend(crate::io::plot_style::available_table_names());
        PropSection {
            title: t!("Plot style").into_owned(),
            props: vec![
                Property {
                    label: t!("Plot style").into_owned(),
                    field: "plot_style",
                    value: if !header.plotstyle_mode {
                        PropValue::Choice {
                            selected: plot_style.to_string(),
                            options: vec![
                                "ByLayer".to_string(),
                                "ByBlock".to_string(),
                                "Normal".to_string(),
                            ],
                        }
                    } else {
                        color_dependent_plot_style()
                    },
                },
                Property {
                    label: t!("Plot style table").into_owned(),
                    field: "view_plot_style_table",
                    value: PropValue::Choice {
                        selected: plot_table.clone(),
                        options: plot_table_options,
                    },
                },
                read_only(
                    t!("Plot table attached to").as_ref(),
                    match scene.session.current_layout.as_str() {
                        "Model" => t!("Model").into_owned(),
                        layout => layout.to_owned(),
                    },
                ),
                read_only(
                    t!("Plot table type").as_ref(),
                    if plot_table == "None" {
                        t!("Not available").into_owned()
                    } else if header.plotstyle_mode {
                        t!("Color-dependent plot styles").into_owned()
                    } else {
                        t!("Named plot styles").into_owned()
                    },
                ),
            ],
        }
    }

    /// The Misc section of the drawing: scale, UCS icon and visual style.
    fn drawing_view_section(&self, i: usize) -> PropSection {
        let tab = &self.tabs[i];
        let scene = &tab.scene;
        let doc = &scene.session.document;
        let header = &doc.header;
        let active_model_vport = doc.vports.iter().find(|viewport| {
            viewport
                .name
                .trim_start_matches('*')
                .eq_ignore_ascii_case("active")
        });
        let active_entity_viewport = scene
            .session.active_viewport
            .and_then(|handle| doc.get_entity(handle))
            .and_then(|entity| match entity {
                document::EntityType::Viewport(viewport) => Some(viewport),
                _ => None,
            });
        let ucs_icon_on = active_entity_viewport
            .map(|viewport| viewport.ucs_icon_visible)
            .or_else(|| active_model_vport.map(|viewport| viewport.ucsicon_lower))
            .unwrap_or(self.prefs.show_ucs_icon);
        let ucs_icon_at_origin = active_entity_viewport
            .map(|viewport| viewport.status.ucs_icon_at_origin)
            .or_else(|| active_model_vport.map(|viewport| viewport.ucsicon_origin))
            .unwrap_or(self.prefs.ucs_icon_at_origin);
        let ucs_per_viewport = active_entity_viewport
            .map(|viewport| viewport.ucs_per_viewport)
            .or_else(|| active_model_vport.map(|viewport| viewport.ucs_per_viewport))
            .unwrap_or(true);
        let ucs_name = tab
            .active_ucs
            .as_ref()
            .map(|ucs| ucs.name.trim())
            .filter(|name| !name.is_empty())
            .unwrap_or("")
            .to_string();
        let annotation_scale = if header.current_annotation_scale.trim().is_empty() {
            "1:1".to_string()
        } else {
            header.current_annotation_scale.clone()
        };
        let annotation_scale_options = scene
            .scale_list()
            .into_iter()
            .map(|(name, _, _)| name)
            .collect();
        let visual_style = match tab.visual_style.as_str() {
            "Wireframe 2D" => "2D Wireframe".to_string(),
            "Wireframe 3D" => "3D Wireframe".to_string(),
            value => value.to_string(),
        };
        let visual_style_options = crate::modules::view::visual_style::VISUAL_STYLES
            .iter()
            .map(|style| match style.label {
                "Wireframe 2D" => "2D Wireframe".to_string(),
                "Wireframe 3D" => "3D Wireframe".to_string(),
                value => value.to_string(),
            })
            .collect();
        PropSection {
            title: t!("Misc").into_owned(),
            props: vec![
                Property {
                    label: t!("Annotation scale").into_owned(),
                    field: "view_annotation_scale",
                    value: PropValue::Choice {
                        selected: annotation_scale,
                        options: annotation_scale_options,
                    },
                },
                Property {
                    label: t!("UCS icon On").into_owned(),
                    field: "view_ucs_icon_on",
                    value: PropValue::Choice {
                        selected: if ucs_icon_on { "Yes" } else { "No" }
                            .to_string(),
                        options: vec!["Yes".to_string(), "No".to_string()],
                    },
                },
                Property {
                    label: t!("UCS icon at origin").into_owned(),
                    field: "view_ucs_icon_at_origin",
                    value: PropValue::Choice {
                        selected: if ucs_icon_at_origin { "Yes" } else { "No" }
                            .to_string(),
                        options: vec!["Yes".to_string(), "No".to_string()],
                    },
                },
                Property {
                    label: t!("UCS per viewport").into_owned(),
                    field: "view_ucs_per_viewport",
                    value: PropValue::Choice {
                        selected: if ucs_per_viewport { "Yes" } else { "No" }
                            .to_string(),
                        options: vec!["Yes".to_string(), "No".to_string()],
                    },
                },
                read_only(t!("UCS Name").as_ref(), ucs_name),
                Property {
                    label: t!("Visual Style").into_owned(),
                    field: "view_visual_style",
                    value: PropValue::Choice {
                        selected: visual_style,
                        options: visual_style_options,
                    },
                },
            ],
        }
    }

    /// The drawing's named parameters, one row each, and the row that adds one.
    fn named_parameters_section(&self, i: usize) -> PropSection {
        let scene = &self.tabs[i].scene;
        PropSection {
            title: t!("Parameters").into_owned(),
            props: {
                let mut props = vec![Property {
                    label: String::new(),
                    field: "show_constraint_values",
                    value: PropValue::ParamsVisibilityToggle(
                        self.prefs.show_constraint_values,
                    ),
                }];
                let kinds = scene.parameter_kinds();
                props.extend(scene.named_parameters().iter().enumerate().map(
                    |(index, parameter)| {
                        Property {
                            label: String::new(),
                            field: "named_parameter",
                            value: PropValue::ParamRow {
                                index,
                                name: parameter.name.clone(),
                                formula: parameter.source.clone(),
                                resolved: scene
                                    .named_parameters()
                                    .resolve(&parameter.name)
                                    .map(|value| {
                                        let kind = kinds.get(&parameter.name);
                                        scene.parameter_value_display(
                                            value,
                                            kind.copied(),
                                        )
                                    })
                                    .map_err(|error| error.to_string()),
                            },
                        }
                    },
                ));
                props.push(Property {
                    label: String::new(),
                    field: "named_parameter_add",
                    value: PropValue::ParamAddRow,
                });
                props
            },
        }
    }

    /// The panel for one selected object.
    fn one_object_panel(
        &self,
        i: usize,
        handle: Handle,
        source_entity: &EntityType,
        lists: &PanelLists,
        prop_vertex: usize,
    ) -> ui::PropertiesPanel {
        let (mut sections, title) = self.entity_property_sections(
            i,
            handle,
            source_entity,
            &lists.text_styles,
            self.tabs[i].scene.drawn_annotation_scale_handle(handle),
            prop_vertex,
        );
        if let Some(definition) = self.tabs[i]
            .active_block_edit_session()
            .map(|s| s.br_handle)
        {
            if source_entity.common().owner_handle == definition {
                let status = self.tabs[i]
                    .scene
                    .block_constraint_entity_status(definition, handle);
                sections.push(crate::scene::model::object::PropSection {
                    title: crate::t!("Constraints").into_owned(),
                    props: vec![crate::scene::model::object::Property {
                        label: crate::t!("Constraint status").into_owned(),
                        field: "block_constraint_status",
                        value: PropValue::ReadOnly(
                            crate::t!(status.label()).into_owned(),
                        ),
                    }],
                });
            }
        }
        ui::PropertiesPanel {
            sections,
            title,
            ..Default::default()
        }
    }

    /// The panel for several selected objects: the rows the picked group shares.
    fn several_objects_panel(
        &self,
        i: usize,
        selected: &[(Handle, &EntityType)],
        selected_group: Option<ui::properties::SelectionGroup>,
        lists: &PanelLists,
        prop_vertex: usize,
    ) -> ui::PropertiesPanel {
        let t_arm = crate::perf::enabled().then(iced::time::Instant::now);
        let groups = build_selection_groups(selected);
        let t_groups = t_arm.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        let active_group = selected_group
            .and_then(|group| groups.iter().find(|g| g.label == group.label).cloned())
            .or_else(|| groups.first().cloned());

        let filtered: Vec<(Handle, &EntityType)> = active_group
            .as_ref()
            .map(|group| {
                let wanted: rustc_hash::FxHashSet<Handle> =
                    group.handles.iter().copied().collect();
                selected
                    .iter()
                    .filter(|(handle, _)| wanted.contains(handle))
                    .copied()
                    .collect()
            })
            .unwrap_or_default();
        let t_filter = t_arm.map(|t| t.elapsed().as_secs_f64() * 1000.0);

        let plane = if self.tabs[i].editing_model_space() {
            self.tabs[i].ucs_xform().working_plane()
        } else {
            crate::command::WorkingPlane::default()
        };
        let local_entities: Vec<(Handle, std::borrow::Cow<'_, EntityType>)> = filtered
            .iter()
            .map(|(handle, entity)| {
                let local = if plane.is_identity() {
                    std::borrow::Cow::Borrowed(*entity)
                } else {
                    std::borrow::Cow::Owned(dispatch::entity_in_working_plane(
                        entity, plane,
                    ))
                };
                (*handle, local)
            })
            .collect();
        let local_refs: Vec<(Handle, &EntityType)> = local_entities
            .iter()
            .map(|(handle, entity)| (*handle, entity.as_ref()))
            .collect();
        let t_local = t_arm.map(|t| t.elapsed().as_secs_f64() * 1000.0);
        let mut sections = aggregate_sections(&local_refs, &lists.text_styles);
        // A dimension's style groups (arrows, text, fit, units…)
        // come from the document-aware builder; the document-free
        // rows above would drop them all, so dimensions of one
        // style shared only the General rows. (#1917)
        if filtered
            .iter()
            .all(|(_, entity)| matches!(entity, EntityType::Dimension(_)))
        {
            sections = filtered
                .iter()
                .map(|(handle, entity)| {
                    self.entity_property_sections(
                        i,
                        *handle,
                        entity,
                        &lists.text_styles,
                        self.tabs[i].scene.drawn_annotation_scale_handle(*handle),
                        prop_vertex,
                    )
                    .0
                })
                .reduce(|mut merged, next| {
                    intersect_into(&mut merged, &next);
                    merged
                })
                .unwrap_or_default();
        }
        self.shared_document_rows(i, &filtered, &mut sections);
        if let (Some(t), Some(groups_ms), Some(filter_ms), Some(local_ms)) =
            (t_arm, t_groups, t_filter, t_local)
        {
            let total = t.elapsed().as_secs_f64() * 1000.0;
            if total >= 5.0 {
                crate::perf_record!(
                    "[perf] properties-panel {total:>7.1}ms groups={groups_ms:.1} \
filter={:.1} local={:.1} aggregate={:.1} entities={}",
                    filter_ms - groups_ms,
                    local_ms - filter_ms,
                    total - local_ms,
                    local_refs.len(),
                );
            }
        }
        let compact_solids = local_refs.iter().all(|(handle, _)| {
            crate::scene::model::solid_history::has_compact_solid_properties(
                &self.tabs[i].scene.session.document,
                *handle,
            )
        });
        if compact_solids {
            retain_compact_solid_sections(&mut sections);
        }
        sections.extend(aggregate_solid_history_sections(
            &self.tabs[i].scene.session.document,
            &local_refs
                .iter()
                .map(|(handle, _)| *handle)
                .collect::<Vec<_>>(),
        ));
        if compact_solids {
            retain_compact_solid_sections(&mut sections);
        }
        ui::PropertiesPanel {
            sections,
            title: t!("%{count} objects selected", count = selected.len()).into_owned(),
            selection_group_combo: crate::ui::dropdown_list::combo_box::State::new(groups.clone()),
            selection_groups: groups,
            selected_group: active_group,
            ..Default::default()
        }
    }

    /// Rows of several objects that need the drawing: material, viewport names
    /// and a shared annotative scale.
    fn shared_document_rows(
        &self,
        i: usize,
        filtered: &[(Handle, &EntityType)],
        sections: &mut [PropSection],
    ) {
        let doc = &self.tabs[i].scene.session.document;
        // Aggregation has no document and cannot tell that CTB locks
        // every selected object's plot style to its color.
        if doc.header.plotstyle_mode {
            set_row_value(sections, "plot_style", color_dependent_plot_style());
        }
        // The document-free rows above know no material by name.
        let mut materials = filtered
            .iter()
            .map(|(_, entity)| crate::scene::creation_style::material_label(doc, entity.common()));
        if let Some(first) = materials.next() {
            let shown = if materials.all(|other| other == first) { first } else { VARIES_LABEL.to_string() };
            fill_material_row(sections, doc, shown);
        }
        if filtered
            .iter()
            .all(|(_, entity)| matches!(entity, EntityType::Viewport(_)))
        {
            let viewports: Vec<Handle> =
                filtered.iter().map(|(handle, _)| *handle).collect();
            self.add_viewport_name_row(i, &viewports, sections);
            self.add_view_template_rows(i, &viewports, sections);
        }
        // Mixed annotative objects lose the row the per-type
        // builders place in different sections; keep it so the
        // scale list can be edited on all of them at once.
        if filtered.len() > 1
            && !sections
                .iter()
                .any(|s| s.props.iter().any(|p| p.field == "annotative_scale"))
            && filtered.iter().all(|(_, entity)| {
                crate::scene::annotative::supports_annotation_context(entity)
                    && crate::scene::annotative::is_annotative(doc, entity)
            })
        {
            let shown = |handle: Handle| {
                let scale = crate::scene::annotative::active_object_context_for_scale(
                    doc, handle, None,
                )?
                .scale;
                crate::scene::annotative::object_scale_memberships(doc, handle)
                    .into_iter()
                    .find(|(_, h)| *h == scale)
                    .map(|(name, _)| name)
            };
            let first = shown(filtered[0].0);
            let value = if filtered.iter().all(|(handle, _)| shown(*handle) == first) {
                first.unwrap_or_else(|| doc.header.current_annotation_scale.clone())
            } else {
                VARIES_LABEL.to_string()
            };
            if let Some(section) = sections.first_mut() {
                section.props.push(crate::entities::common::ro_prop(
                    t!("Annotative scale").as_ref(),
                    "annotative_scale",
                    value,
                ));
            }
        }
    }

    /// The page of a parameter, action or grip picked in the block editor.
    fn authoring_item_page(&self, i: usize, item: Item, panel: &mut ui::PropertiesPanel) {
        panel.title = item.name.clone();
        let handle = item.handle;
        panel.sections = vec![self.authoring_geometry_section(i, item)];
        self.authoring_grip_sections(i, handle, &mut panel.sections);
        self.authoring_action_sections(i, handle, &mut panel.sections);
        self.authoring_value_sections(i, handle, &mut panel.sections);
    }

    /// The name, labels and points of the picked item.
    fn authoring_geometry_section(&self, i: usize, item: Item) -> PropSection {
        PropSection {
            title: crate::t!("Geometry").into_owned(),
            props: self.tabs[i]
                .active_block_edit_session()
                .and_then(|session| {
                    crate::scene::block_authoring::metadata::read(
                        &self.tabs[i].scene.session.document,
                        session.br_handle,
                        item.handle,
                    )
                    .ok()
                })
                .map(|metadata| {
                    let mut props: Vec<Property> = metadata
                        .text
                        .into_iter()
                        .map(|text| {
                            use crate::scene::block_authoring::metadata::Field;
                            let label = match text.field {
                                Field::BaseStateLabel => {
                                    crate::tr!("block-flip", "base-state-label")
                                }
                                Field::FlippedStateLabel => {
                                    crate::tr!("block-flip", "flipped-state-label")
                                }
                                _ => crate::t!(text.label).into_owned(),
                            };
                            Property {
                                label,
                                field: text.field.key(),
                                value: PropValue::PlainText(text.value.to_owned()),
                            }
                        })
                        .collect();
                    if let Some(visible) = metadata.visible {
                        props.push(Property {
                            label: crate::t!("Show in Properties").into_owned(),
                            field: "authoring_show_properties",
                            value: PropValue::BoolToggle {
                                field: "authoring_show_properties",
                                value: visible,
                            },
                        });
                    }
                    props
                })
                .unwrap_or_else(|| {
                    vec![Property {
                        label: crate::t!("Parameter name").into_owned(),
                        field: "authoring_name",
                        value: PropValue::ReadOnly(item.name.clone()),
                    }]
                })
                .into_iter()
                .chain(item.grips.into_iter().map(|(part, point)| {
                    Property {
                        label: crate::t!(match part {
                    crate::scene::block_authoring::edit::Part::Point => "Position",
                    crate::scene::block_authoring::edit::Part::Base => "Base point",
                    crate::scene::block_authoring::edit::Part::End => "End point",
                    crate::scene::block_authoring::edit::Part::Reference =>
                        "Reference point",
                    _ => "Label position",
                })
                        .into_owned(),
                        field: "authoring_grip_position",
                        value: PropValue::ReadOnly(format!(
                            "{:.4}, {:.4}, {:.4}",
                            point.x, point.y, point.z
                        )),
                    }
                }))
                .collect(),
        }
    }

    /// How the picked item aligns, how many grips it has and where they stand.
    fn authoring_grip_sections(&self, i: usize, handle: Handle, sections: &mut Vec<PropSection>) {
        if let Some(document::objects::ObjectType::DynamicBlock(object)) =
            self.tabs[i].scene.session.document.objects.get(&handle)
        {
            if let document::objects::DynamicBlockData::AlignmentParameter(parameter) =
                &object.data
            {
                sections.push(PropSection {
                    title: crate::t!("Alignment").into_owned(),
                    props: vec![Property {
                        label: crate::t!("Alignment type").into_owned(),
                        field: "authoring_alignment_type",
                        value: PropValue::Choice {
                            selected: crate::t!(if parameter.align_perpendicular {
                                "Perpendicular"
                            } else {
                                "Tangent"
                            })
                            .into_owned(),
                            options: vec![
                                crate::t!("Tangent").into_owned(),
                                crate::t!("Perpendicular").into_owned(),
                            ],
                        },
                    }],
                });
            }
        }
        if let Some(count) =
            self.tabs[i]
                .active_block_edit_session()
                .and_then(|session| {
                    crate::scene::block_grips::config::count(
                        &self.tabs[i].scene.session.document,
                        session.br_handle,
                        handle,
                    )
                })
        {
            sections.push(PropSection {
                title: crate::t!("Grips").into_owned(),
                props: vec![Property {
                    label: crate::t!("Number of grips").into_owned(),
                    field: "authoring_grip_count",
                    value: PropValue::EditText(count.to_string()),
                }],
            });
        }
        if let Some(grips) =
            self.tabs[i]
                .active_block_edit_session()
                .and_then(|session| {
                    crate::scene::block_grips::config::locations(
                        &self.tabs[i].scene.session.document,
                        session.br_handle,
                        handle,
                    )
                    .ok()
                })
        {
            let fields = crate::app::block_grip_set::native_grip_fields();
            for grip in grips {
                let (x, y) = fields[grip.role];
                sections.push(PropSection {
                    title: crate::t!(match grip.role {
                        0 => "Base grip location",
                        1 => "End grip location",
                        2 => "X grip location",
                        _ => "Y grip location",
                    })
                    .into_owned(),
                    props: vec![
                        Property {
                            label: "X".into(),
                            field: x,
                            value: PropValue::EditText(grip.point.x.to_string()),
                        },
                        Property {
                            label: "Y".into(),
                            field: y,
                            value: PropValue::EditText(grip.point.y.to_string()),
                        },
                    ],
                });
            }
        }
    }

    /// The base point, overrides and chain of a picked action.
    fn authoring_action_sections(&self, i: usize, handle: Handle, sections: &mut Vec<PropSection>) {
        if let Some(base) = crate::scene::block_actions::options::base(
            &self.tabs[i].scene.session.document,
            handle,
        ) {
            let mut props = vec![Property {
                label: crate::t!("Dependent base point").into_owned(),
                field: "authoring_action_base_dependent",
                value: PropValue::BoolToggle {
                    field: "authoring_action_base_dependent",
                    value: base.dependent,
                },
            }];
            if base.dependent {
                props.extend([
                    Property {
                        label: crate::t!("Base offset X").into_owned(),
                        field: "authoring_action_base_offset_x",
                        value: PropValue::EditText(base.base_point.x.to_string()),
                    },
                    Property {
                        label: crate::t!("Base offset Y").into_owned(),
                        field: "authoring_action_base_offset_y",
                        value: PropValue::EditText(base.base_point.y.to_string()),
                    },
                ]);
            } else {
                props.extend([
                    Property {
                        label: crate::t!("Base X").into_owned(),
                        field: "authoring_action_base_x",
                        value: PropValue::EditText(
                            (base.offset.x + base.base_point.x).to_string(),
                        ),
                    },
                    Property {
                        label: crate::t!("Base Y").into_owned(),
                        field: "authoring_action_base_y",
                        value: PropValue::EditText(
                            (base.offset.y + base.base_point.y).to_string(),
                        ),
                    },
                ]);
            }
            sections.push(PropSection {
                title: crate::t!("Action base point").into_owned(),
                props,
            });
        }
        if let Some(offsets) = crate::scene::block_actions::options::offsets(
            &self.tabs[i].scene.session.document,
            handle,
        ) {
            sections.push(PropSection {
                title: crate::t!("Action overrides").into_owned(),
                props: vec![
                    Property {
                        label: crate::t!("Distance multiplier").into_owned(),
                        field: "authoring_action_multiplier",
                        value: PropValue::EditText(
                            offsets.distance_multiplier.to_string(),
                        ),
                    },
                    Property {
                        label: crate::t!("Angle offset (degrees)").into_owned(),
                        field: "authoring_action_angle",
                        value: PropValue::EditText(
                            offsets.angle_offset.to_degrees().to_string(),
                        ),
                    },
                ],
            });
        }
        if let Some(definition) = self.tabs[i]
            .active_block_edit_session()
            .map(|session| session.br_handle)
        {
            if let Some(names) = crate::scene::block_actions::chain::labels(
                &self.tabs[i].scene.session.document,
                definition,
                handle,
            ) {
                let value = match names.as_slice() {
                    [] => String::new(),
                    [name] if name.trim() == name && !name.starts_with('[') => {
                        name.clone()
                    }
                    names => serde_json::Value::from(names).to_string(),
                };
                sections.push(PropSection {
                    title: crate::t!("Action chain").into_owned(),
                    props: vec![Property {
                        label: crate::t!("Chain to").into_owned(),
                        field: "authoring_action_chain",
                        value: PropValue::PlainText(value),
                    }],
                });
            }
        }
    }

    /// The behaviour and the value sets of a picked parameter.
    fn authoring_value_sections(&self, i: usize, handle: Handle, sections: &mut Vec<PropSection>) {
        if let Some((chaining, value_sets)) =
            self.authoring_parameter_properties(handle)
        {
            if let Some(chain_actions) = chaining {
                let mut props = vec![Property {
                    label: crate::t!("Chain actions").into_owned(),
                    field: "authoring_chain_actions",
                    value: PropValue::BoolToggle {
                        field: "authoring_chain_actions",
                        value: chain_actions,
                    },
                }];
                if let Some(document::objects::ObjectType::DynamicBlock(object)) =
                    self.tabs[i].scene.session.document.objects.get(&handle)
                {
                    if let document::objects::DynamicBlockData::LinearParameter(
                        parameter,
                    ) = &object.data
                    {
                        props.push(Property {
                            label: crate::t!("Base location").into_owned(),
                            field: "authoring_base_location",
                            value: PropValue::Choice {
                                selected: crate::t!(if parameter
                                    .parameter
                                    .parameter_base_location
                                    != 0
                                {
                                    "Midpoint"
                                } else {
                                    "Startpoint"
                                })
                                .into_owned(),
                                options: vec![
                                    crate::t!("Startpoint").into_owned(),
                                    crate::t!("Midpoint").into_owned(),
                                ],
                            },
                        });
                    }
                }
                sections.push(PropSection {
                    title: crate::t!("Behavior").into_owned(),
                    props,
                });
            }
            if !value_sets.is_empty() {
                let mut props = Vec::new();
                for (key, label, value_set) in value_sets {
                    let Some(fields) = value_set_fields(key) else {
                        continue;
                    };
                    let component = match key {
                        "xy_x" => crate::tr!("block-value-set", "x-distance"),
                        "xy_y" => crate::tr!("block-value-set", "y-distance"),
                        _ => crate::t!(label).into_owned(),
                    };
                    props.extend(value_set_rows(fields, &component, value_set));
                }
                sections.push(PropSection {
                    title: crate::tr!("block-value-set", "title"),
                    props,
                });
            }
        }
    }
}

/// The fields of the rows a parameter's value set takes: whether it has a
/// minimum, a maximum, an increment and a list, then those four values.
fn value_set_fields(key: &str) -> Option<[&'static str; 8]> {
    Some(match key {
        "linear_distance" => [
            "authoring_set_linear_distance_minimum_enabled",
            "authoring_set_linear_distance_maximum_enabled",
            "authoring_set_linear_distance_increment_enabled",
            "authoring_set_linear_distance_values_enabled",
            "authoring_set_linear_distance_minimum",
            "authoring_set_linear_distance_maximum",
            "authoring_set_linear_distance_increment",
            "authoring_set_linear_distance_values",
        ],
        "polar_distance" => [
            "authoring_set_polar_distance_minimum_enabled",
            "authoring_set_polar_distance_maximum_enabled",
            "authoring_set_polar_distance_increment_enabled",
            "authoring_set_polar_distance_values_enabled",
            "authoring_set_polar_distance_minimum",
            "authoring_set_polar_distance_maximum",
            "authoring_set_polar_distance_increment",
            "authoring_set_polar_distance_values",
        ],
        "polar_angle" => [
            "authoring_set_polar_angle_minimum_enabled",
            "authoring_set_polar_angle_maximum_enabled",
            "authoring_set_polar_angle_increment_enabled",
            "authoring_set_polar_angle_values_enabled",
            "authoring_set_polar_angle_minimum",
            "authoring_set_polar_angle_maximum",
            "authoring_set_polar_angle_increment",
            "authoring_set_polar_angle_values",
        ],
        "xy_x" => [
            "authoring_set_xy_x_minimum_enabled",
            "authoring_set_xy_x_maximum_enabled",
            "authoring_set_xy_x_increment_enabled",
            "authoring_set_xy_x_values_enabled",
            "authoring_set_xy_x_minimum",
            "authoring_set_xy_x_maximum",
            "authoring_set_xy_x_increment",
            "authoring_set_xy_x_values",
        ],
        "xy_y" => [
            "authoring_set_xy_y_minimum_enabled",
            "authoring_set_xy_y_maximum_enabled",
            "authoring_set_xy_y_increment_enabled",
            "authoring_set_xy_y_values_enabled",
            "authoring_set_xy_y_minimum",
            "authoring_set_xy_y_maximum",
            "authoring_set_xy_y_increment",
            "authoring_set_xy_y_values",
        ],
        "rotation_angle" => [
            "authoring_set_rotation_angle_minimum_enabled",
            "authoring_set_rotation_angle_maximum_enabled",
            "authoring_set_rotation_angle_increment_enabled",
            "authoring_set_rotation_angle_values_enabled",
            "authoring_set_rotation_angle_minimum",
            "authoring_set_rotation_angle_maximum",
            "authoring_set_rotation_angle_increment",
            "authoring_set_rotation_angle_values",
        ],
        _ => return None,
    })
}

/// The rows of one value set, labelled with the value it limits.
fn value_set_rows(
    fields: [&'static str; 8],
    component: &str,
    value_set: &document::objects::BlockParameterValueSet,
) -> [Property; 8] {
    let [minimum_enabled, maximum_enabled, increment_enabled, values_enabled, minimum, maximum, increment, values] =
        fields;
    [
        Property {
            label: crate::tr!(
                "block-value-set",
                "use-min",
                label = component
            ),
            field: minimum_enabled,
            value: PropValue::BoolToggle {
                field: minimum_enabled,
                value: value_set.flags & 1 != 0,
            },
        },
        Property {
            label: crate::tr!(
                "block-value-set",
                "use-max",
                label = component
            ),
            field: maximum_enabled,
            value: PropValue::BoolToggle {
                field: maximum_enabled,
                value: value_set.flags & 2 != 0,
            },
        },
        Property {
            label: crate::tr!(
                "block-value-set",
                "use-increment",
                label = component
            ),
            field: increment_enabled,
            value: PropValue::BoolToggle {
                field: increment_enabled,
                value: value_set.flags & 4 != 0,
            },
        },
        Property {
            label: crate::tr!(
                "block-value-set",
                "use-list",
                label = component
            ),
            field: values_enabled,
            value: PropValue::BoolToggle {
                field: values_enabled,
                value: value_set.flags & 8 != 0,
            },
        },
        Property {
            label: crate::tr!(
                "block-value-set",
                "min",
                label = component
            ),
            field: minimum,
            value: PropValue::EditText(value_set.minimum.to_string()),
        },
        Property {
            label: crate::tr!(
                "block-value-set",
                "max",
                label = component
            ),
            field: maximum,
            value: PropValue::EditText(value_set.maximum.to_string()),
        },
        Property {
            label: crate::tr!(
                "block-value-set",
                "increment",
                label = component
            ),
            field: increment,
            value: PropValue::EditText(value_set.increment.to_string()),
        },
        Property {
            label: crate::tr!(
                "block-value-set",
                "values",
                label = component
            ),
            field: values,
            value: PropValue::EditText(
                value_set
                    .values
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
        },
    ]
}

/// An open list belongs to the row it was opened from, so a rebuild keeps it
/// only while that row is still shown.
fn keep_open_lists(
    old_panel: &ui::PropertiesPanel,
    new_panel: &mut ui::PropertiesPanel,
    same_selection: bool,
) {
    let keeps_picker = old_panel.open_block_picker.is_some_and(|(open, _)| {
        same_selection
            && new_panel.sections.iter().any(|section| {
                !new_panel.is_folded(section)
                    && section.props.iter().any(|property| {
                        matches!(
                            &property.value,
                            crate::scene::model::object::PropValue::BlockChoice { key, .. }
                                if *key == open
                        )
                    })
            })
    });
    if keeps_picker {
        new_panel.open_block_picker = old_panel.open_block_picker;
    }
    // A generic choice list belongs to its row too: keep it open only while
    // the rebuild still shows that row.
    let keeps_choice = old_panel.open_choice.is_some_and(|(open, _)| {
        same_selection
            && new_panel.sections.iter().any(|section| {
                !new_panel.is_folded(section)
                    && section.props.iter().any(|property| {
                        property.field == open
                            && matches!(
                                &property.value,
                                crate::scene::model::object::PropValue::Choice { .. }
                                    | crate::scene::model::object::PropValue::ChoiceWithTooltip {
                                        ..
                                    }
                            )
                    })
            })
    });
    if keeps_choice {
        new_panel.open_choice = old_panel.open_choice;
    }
    if same_selection {
        new_panel.quick.closed = old_panel.quick.closed;
        new_panel.quick.unfolded = old_panel.quick.unfolded;
    }
}
