//! Dynamic-block visibility-state UI.
//!
//! A dynamic block with a visibility parameter shows a small "lookup" grip;
//! clicking it opens a dropdown of named states. Picking one toggles which of
//! the inserted (anonymous) block's member entities are visible.
//!
//! This is kept separate from the static `GripMenuAction` grip-menu system:
//! the state list is data-driven (owned strings from the file) and the apply
//! step mutates *other* entities (the anonymous block's members), which the
//! per-entity `apply_grip_menu` path can't reach.

use std::collections::HashSet;
use std::hash::{Hash, Hasher};

use document::objects::BlockVisibilityParameter;
use document::{EntityType, Handle};

use crate::scene::model::object::{
    BlockParameterComponent, BlockParameterKey, GripDef, GripShape, PropValue, Property,
};

use super::OpenCADStudio;

/// Sentinel grip id for the visibility (lookup) grip, distinct from any
/// entity's own grip ids so the click handler routes it to the dropdown.
pub(super) const VIS_GRIP_ID: usize = usize::MAX;
pub(super) const TABLE_GRIP_ID: usize = usize::MAX - 1;
/// The Lookup parameter's grip on a reference: it opens the list of the
/// parameter's values.
pub(super) const LOOKUP_GRIP_ID: usize = usize::MAX - 2;
// A click on a grip with one of these ids opens a block's list. The centre
// grip of a group shared one, and a click on it did nothing (#5992).
const _: () = assert!(crate::scene::GROUP_GRIP_ID < LOOKUP_GRIP_ID);

/// The visibility and lookup grips open a list, so their triangle points down
/// as a list arrow does; it does not turn with the block.
pub(super) const LIST_GRIP_DIR: glam::DVec3 = glam::DVec3::NEG_Y;

/// Resolved visibility info for the active tab's selected dynamic-block INSERT.
#[derive(Clone, Debug)]
pub(super) struct VisibilityGrip {
    pub insert_handle: Handle,
    pub state_names: Vec<String>,
    pub current: Option<usize>,
}

/// The open visibility-state dropdown.
#[derive(Clone, Debug)]
pub struct VisibilityPopup {
    pub insert_handle: Handle,
    pub anchor: iced::Point,
    pub items: Vec<String>,
    pub current: Option<usize>,
}

#[derive(Clone, Debug)]
pub(super) struct TableGrip {
    pub insert_handle: Handle,
    /// Where the grip sits in world coordinates. The value list is placed from
    /// here every frame, so it follows its grip through the view.
    pub world: glam::DVec3,
    pub current: Option<usize>,
}
#[derive(Clone, Debug)]
pub struct TablePopup {
    pub insert_handle: Handle,
    pub header: String,
    pub rows: Vec<String>,
    pub current: Option<usize>,
    /// The list of a Lookup grip's values rather than of a Block Properties
    /// Table's rows.
    pub lookup: bool,
}

/// One floating list in the Test Block window: the control's label, the
/// entries it offers and the entry shown now.
#[derive(Clone, Debug)]
pub struct TestWidget {
    pub label: String,
    pub items: Vec<String>,
    pub current: Option<usize>,
}

/// The dynamic-block lists the Test Block window keeps on screen.
#[derive(Clone, Debug)]
pub struct TestBlockWidgets {
    pub visibility: Option<TestWidget>,
    pub lookup: Option<TestWidget>,
}

/// Block-local entity-handle lists for a dynamic definition and the anonymous
/// block actually inserted, plus the state's visible-by-index set.
struct StateMapping {
    /// Anonymous (inserted) block member handles, in definition order.
    anon_handles: Vec<Handle>,
    /// Indices (into `anon_handles`) that the state makes visible.
    visible_idx: HashSet<usize>,
    /// Indices the state rules on at all. What the set does not govern keeps
    /// the flag the definition gave it.
    governed_idx: HashSet<usize>,
}

impl StateMapping {
    fn changes(&self, doc: &document::Document) -> Option<Vec<(Handle, bool)>> {
        let mut changes = Vec::new();
        for (index, &handle) in self.anon_handles.iter().enumerate() {
            if !self.governed_idx.contains(&index) {
                continue;
            }
            let entity = doc.get_entity(handle)?;
            let hidden = !self.visible_idx.contains(&index)
                || crate::scene::block_construction::is_construction(entity.common());
            if entity.common().invisible != hidden {
                changes.push((handle, hidden));
            }
        }
        Some(changes)
    }
}

fn visibility_revision(parameter: &BlockVisibilityParameter) -> u64 {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    parameter.all_blocks.hash(&mut hash);
    parameter.states.len().hash(&mut hash);
    for state in &parameter.states {
        state.name.hash(&mut hash);
        state.visible_blocks.hash(&mut hash);
    }
    hash.finish()
}

/// Identifies a BricsCAD visibility parameter by its name and states, so a
/// list built for one block is not applied to a parameter that changed.
fn bricscad_revision(parameter: &crate::scene::bricscad_parameters::VisibilityParameter) -> u64 {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    parameter.name.hash(&mut hash);
    parameter.states.hash(&mut hash);
    hash.finish()
}

fn visibility_label(parameter: &BlockVisibilityParameter) -> String {
    if parameter.name.trim().is_empty() {
        "Visibility1".into()
    } else {
        parameter.name.clone()
    }
}

impl OpenCADStudio {
    pub(super) fn apply_table_row(&mut self, insert: Handle, row: usize) {
        let i = self.active_tab;
        if self.reject_locked_edit(i, insert) {
            return;
        }
        let result = {
            let doc = &self.tabs[i].scene.session.document;
            let Some(def) = doc.dynamic_definition_for_insert(insert) else {
                return;
            };
            let Ok(Some(view)) = crate::scene::block_properties_table::table(doc, def) else {
                return;
            };
            if let Some(test) = self.tabs[i]
                .block_test
                .as_ref()
                .filter(|test| test.insert == insert)
            {
                crate::scene::block_actions::instance::evaluate_test_table_row(
                    doc,
                    &test.baseline,
                    insert,
                    &view.columns,
                    row,
                )
            } else {
                crate::scene::block_actions::instance::evaluate_table_row(
                    doc,
                    insert,
                    &view.columns,
                    row,
                )
            }
        };
        match result {
            Ok(Some(staged)) => {
                self.push_undo_snapshot(i, "Block Properties Table row");
                self.apply_action_document_and_bump(i, staged);
                self.tabs[i].dirty = true;
                self.finish_pending_history(i);
                self.refresh_properties();
            }
            Ok(None) => {}
            Err(error) => self.command_line.push_error(crate::t!(error).as_ref()),
        }
    }
    pub(super) fn open_table_popup(&mut self) {
        if let Some(grip) = &self.tabs[self.active_tab].table_grip {
            let tab = &self.tabs[self.active_tab];
            let doc = &tab.scene.session.document;
            let Some(def) = doc.dynamic_definition_for_insert(grip.insert_handle) else {
                return;
            };
            let Ok(Some(view)) = crate::scene::block_properties_table::table(doc, def) else {
                return;
            };
            let header = Self::table_header(doc, def, &view);
            let rows = view.rows.iter().map(|r| Self::table_row_label(r)).collect();
            self.table_edit_ui.table_popup = Some(TablePopup {
                insert_handle: grip.insert_handle,
                header,
                rows,
                current: grip.current,
                lookup: false,
            });
        }
    }

    /// The reference's Lookup choice: the property's name, its values and the
    /// one it holds now. Read from the temporary reference in a block test.
    pub(super) fn lookup_choice(
        &self,
        tab: usize,
        insert: Handle,
    ) -> Option<(String, Vec<String>, Option<usize>)> {
        let tab = &self.tabs[tab];
        let baseline = tab
            .block_test
            .as_ref()
            .filter(|test| test.insert == insert)
            .map(|test| test.baseline.as_ref());
        let doc = &tab.scene.session.document;
        crate::scene::block_lookup::reference_properties(doc, baseline, 0, insert)
            .into_iter()
            .find_map(|property| match property.value {
                PropValue::BlockChoice { selected, options, .. } => {
                    Some((property.label, options, (selected < usize::MAX).then_some(selected)))
                }
                _ => None,
            })
    }

    pub(super) fn open_lookup_popup(&mut self) {
        let i = self.active_tab;
        let Some(insert) = self.tabs[i].lookup_grip.as_ref().map(|g| g.insert_handle) else {
            return;
        };
        if let Some((header, rows, current)) = self.lookup_choice(i, insert) {
            self.table_edit_ui.table_popup = Some(TablePopup {
                insert_handle: insert,
                header,
                rows,
                current,
                lookup: true,
            });
        }
    }

    pub(super) fn apply_lookup_choice(&mut self, insert: Handle, index: usize) {
        let i = self.active_tab;
        if self.reject_locked_edit(i, insert) {
            return;
        }
        let Some(value) = self
            .lookup_choice(i, insert)
            .and_then(|(_, options, _)| options.get(index).cloned())
        else {
            return;
        };
        let doc = &self.tabs[i].scene.session.document;
        let test = self.tabs[i].block_test.as_ref().filter(|test| test.insert == insert);
        let result = match test {
            Some(test) => {
                crate::scene::block_lookup::evaluate_test_choice(doc, &test.baseline, insert, &value)
            }
            None => crate::scene::block_lookup::evaluate_reference_choice(doc, insert, &value),
        };
        match result {
            Ok(Some(staged)) => {
                self.push_undo_snapshot(i, "Lookup value");
                self.apply_action_document_and_bump(i, staged);
                self.tabs[i].dirty = true;
                self.finish_pending_history(i);
                self.refresh_properties();
            }
            Ok(None) => {}
            Err(error) => self.command_line.push_error(crate::t!(error).as_ref()),
        }
    }

    /// Show the Lookup grip on the one selected reference whose block has a
    /// Lookup parameter with a grip and a value list to choose from.
    // ponytail: one Lookup grip per reference (the first grip, the first
    // choosable list); pair each grip with its own parameter if blocks with
    // several Lookup parameters need a list each.
    pub(super) fn refresh_lookup_grip(&mut self, wo: [f64; 3]) {
        let i = self.active_tab;
        self.tabs[i].lookup_grip = None;
        let Some(handle) = self.tabs[i].selected_handle else {
            return;
        };
        if self.tabs[i].active_block_edit_session().is_some()
            || self.tabs[i].scene.session.selection_set.selected.len() != 1
        {
            return;
        }
        let Some((_, _, current)) = self.lookup_choice(i, handle) else {
            return;
        };
        let doc = &self.tabs[i].scene.session.document;
        let Some(def) = doc.dynamic_definition_for_insert(handle) else {
            return;
        };
        let Some(EntityType::Insert(ins)) = doc.get_entity(handle) else {
            return;
        };
        let Some(graph) = crate::scene::block_properties_table::graph_handle(doc, def) else {
            return;
        };
        let Some(point) = doc.objects.values().find_map(|value| match value {
            document::objects::ObjectType::DynamicBlock(obj) if obj.owner == graph => {
                match &obj.data {
                    document::objects::DynamicBlockData::LookupGrip(g) => Some(g.location),
                    _ => None,
                }
            }
            _ => None,
        }) else {
            return;
        };
        let wp = crate::scene::render_graph::insert_transform(doc, ins).apply(point);
        self.tabs[i].selected_grips.push(GripDef {
            id: LOOKUP_GRIP_ID,
            world: glam::DVec3::new(wp.x - wo[0], wp.y - wo[1], wp.z - wo[2]),
            is_midpoint: false,
            shape: GripShape::Triangle,
            dir: Some(LIST_GRIP_DIR),
            axis: None,
        });
        self.tabs[i].selected_grip_handles.push(handle);
        self.tabs[i].lookup_grip = Some(TableGrip {
            insert_handle: handle,
            world: glam::DVec3::new(wp.x, wp.y, wp.z),
            current,
        });
        if self
            .table_edit_ui
            .table_popup
            .as_ref()
            .is_some_and(|popup| popup.lookup && popup.insert_handle == handle)
        {
            self.open_lookup_popup();
        }
    }

    /// The screen point the open value list hangs from: its grip's world point
    /// through the view that draws the grips. Inside a floating viewport that
    /// is the viewport's own camera and rectangle; anywhere else it is the
    /// drawing camera over the canvas, so the list tracks the grip through pan,
    /// zoom and any move that re-seats the grip.
    pub(super) fn table_popup_anchor(
        &self,
        tab: usize,
        bounds: iced::Rectangle,
    ) -> Option<iced::Point> {
        let lookup = self.table_edit_ui.table_popup.as_ref().is_some_and(|popup| popup.lookup);
        let grip = if lookup {
            self.tabs[tab].lookup_grip.as_ref()?
        } else {
            self.tabs[tab].table_grip.as_ref()?
        };
        let scene = &self.tabs[tab].scene;
        let edit_frame = if scene.session.current_layout == "Model" {
            None
        } else {
            scene.viewport_edit_frame((bounds.width, bounds.height))
        };
        let (camera, bounds) = match edit_frame {
            Some((camera, rect)) => (camera, rect),
            None => (scene.view_state.camera.borrow().clone(), bounds),
        };
        let point = camera.project(grip.world, bounds)?;
        let point = iced::Point::new(bounds.x + point.x, bounds.y + point.y);
        (point.x.is_finite() && point.y.is_finite()).then_some(point)
    }

    /// Column labels of a Block Properties Table, resolving each column's
    /// parameter display name.
    fn table_header(
        doc: &document::Document,
        def: Handle,
        view: &crate::scene::block_properties_table::TableView,
    ) -> String {
        let parameters = crate::scene::block_actions::all_parameters(doc, def);
        view.columns
            .iter()
            .map(|c| {
                let display = if c.connection_name.eq_ignore_ascii_case("UpdatedAngle") {
                    crate::scene::block_orientation_parameter::parameters(doc, def)
                        .into_iter()
                        .find(|p| p.handle == c.handle)
                        .map(|p| p.label)
                } else {
                    crate::scene::block_distance_parameter::parameters(doc, def)
                        .into_iter()
                        .find(|p| p.handle == c.handle)
                        .and_then(|p| p.labels.first().cloned())
                };
                display
                    .filter(|n| !n.trim().is_empty())
                    .or_else(|| {
                        parameters
                            .iter()
                            .find(|p| p.handle == c.handle)
                            .map(|p| p.name.clone())
                    })
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| c.connection_name.clone())
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn table_row_label(row: &[f64]) -> String {
        row.iter()
            .map(|v| format!("{v:.4}"))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Resolve the lists a Test Block window keeps on screen. The visibility
    /// state and lookup row are read from the temporary reference, so a pick
    /// through either list changes that copy alone.
    pub(super) fn test_block_widgets(&self, tab: usize) -> Option<TestBlockWidgets> {
        let test = self.tabs.get(tab)?.block_test.as_ref()?;
        let insert = test.insert;
        let doc = &self.tabs[tab].scene.session.document;
        let Some(EntityType::Insert(ins)) = doc.get_entity(insert) else {
            return None;
        };
        let visibility =
            doc.dynamic_visibility_for_insert(insert)
                .and_then(|(def_block, param)| {
                    (!param.states.is_empty()).then(|| TestWidget {
                        label: if param.name.trim().is_empty() {
                            "Visibility1".to_string()
                        } else {
                            param.name.clone()
                        },
                        items: param
                            .states
                            .iter()
                            .map(|state| state.name.clone())
                            .collect(),
                        current: Self::current_visibility_state(
                            doc,
                            def_block,
                            &ins.block_name,
                            param,
                        ),
                    })
                });
        let lookup = crate::scene::block_lookup::reference_properties(
            doc,
            Some(test.baseline.as_ref()),
            0,
            insert,
        )
        .into_iter()
        .find_map(|property| match property.value {
            crate::scene::model::object::PropValue::BlockChoice {
                selected, options, ..
            } => Some(TestWidget {
                label: property.label,
                items: options,
                current: (selected < usize::MAX).then_some(selected),
            }),
            _ => None,
        });
        Some(TestBlockWidgets { visibility, lookup })
    }

    pub(super) fn refresh_table_grip(&mut self, wo: [f64; 3]) {
        let i = self.active_tab;
        self.tabs[i].table_grip = None;
        // The list belongs to the grip on one selected reference, so it has
        // nothing to hang from the moment that reference is not the selection.
        let owner = self.tabs[i].selected_handle;
        let stale = self
            .table_edit_ui.table_popup
            .as_ref()
            .is_some_and(|popup| Some(popup.insert_handle) != owner);
        if stale {
            self.table_edit_ui.table_popup = None;
        }
        let Some(handle) = owner else {
            return;
        };
        if self.tabs[i].active_block_edit_session().is_some()
            || self.tabs[i].scene.session.selection_set.selected.len() != 1
        {
            return;
        }
        let doc = &self.tabs[i].scene.session.document;
        let Some(def) = doc.dynamic_definition_for_insert(handle) else {
            return;
        };
        let Ok(Some(view)) = crate::scene::block_properties_table::table(doc, def) else {
            return;
        };
        if view.table.parameter.property_count <= 0 {
            return;
        }
        let Some(EntityType::Insert(ins)) = doc.get_entity(handle) else {
            return;
        };
        let graph =
            crate::scene::block_properties_table::graph_handle(doc, def).unwrap_or(Handle::NULL);
        let point = doc
            .objects
            .values()
            .find_map(|value| match value {
                document::objects::ObjectType::DynamicBlock(obj) if obj.owner == graph => {
                    match &obj.data {
                        document::objects::DynamicBlockData::PropertiesTableGrip(g) => {
                            Some(g.location)
                        }
                        _ => None,
                    }
                }
                _ => None,
            })
            .unwrap_or(view.table.parameter.definition_point);
        let wp = crate::scene::render_graph::insert_transform(doc, ins).apply(point);
        let baseline = self.tabs[i]
            .block_test
            .as_ref()
            .filter(|test| test.insert == handle)
            .map(|test| test.baseline.as_ref());
        let current =
            crate::scene::block_parameter_properties::current_table_row(doc, baseline, handle);
        self.tabs[i].selected_grips.push(GripDef {
            id: TABLE_GRIP_ID,
            world: glam::DVec3::new(wp.x - wo[0], wp.y - wo[1], wp.z - wo[2]),
            is_midpoint: false,
            shape: GripShape::Triangle,
            dir: Some(LIST_GRIP_DIR),
            axis: None,
        });
        self.tabs[i].selected_grip_handles.push(handle);
        self.tabs[i].table_grip = Some(TableGrip {
            insert_handle: handle,
            world: glam::DVec3::new(wp.x, wp.y, wp.z),
            current,
        });
        // A list already open on this reference prints the grip's state, so the
        // refresh reprints it rather than leaving the rows chosen before.
        if self
            .table_edit_ui.table_popup
            .as_ref()
            .is_some_and(|popup| !popup.lookup && popup.insert_handle == handle)
        {
            self.open_table_popup();
        }
    }

    /// Compute the index sets needed to apply `state` of `param` (governing the
    /// dynamic definition `def_block`) to the anonymous block `anon_name`.
    ///
    /// The anonymous block is an evaluated clone of the definition with a
    /// parallel member order, so a member visible in the definition maps to the
    /// same position in the anonymous block.
    fn state_mapping(
        doc: &document::Document,
        def_block: Handle,
        anon_name: &str,
        state_idx: usize,
        param: &BlockVisibilityParameter,
    ) -> Option<StateMapping> {
        param.states.get(state_idx)?;
        let def_handles = crate::scene::block_authoring::members(doc, def_block);
        let anon_block = doc
            .block_records
            .iter()
            .find(|b| b.name == anon_name)?
            .handle;
        // Both sides through the same reader, or a member one of them drops
        // shifts every index the state is read by.
        let anon_handles = crate::scene::block_authoring::members(doc, anon_block);
        if def_handles.len() != anon_handles.len() {
            return None;
        }
        let shown = crate::scene::block_visibility::state_visibility(doc, param.handle, state_idx);
        if shown.len() != def_handles.len() {
            return None;
        }
        let governed_idx: HashSet<usize> = shown
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.is_some())
            .map(|(index, _)| index)
            .collect();
        let visible_idx: HashSet<usize> = shown
            .iter()
            .enumerate()
            .filter(|(_, rule)| **rule == Some(true))
            .map(|(index, _)| index)
            .collect();
        Some(StateMapping {
            anon_handles,
            visible_idx,
            governed_idx,
        })
    }

    /// Which state matches the anonymous block's current per-member
    /// invisibility flags, over the members its set governs. States that
    /// cannot be told apart there are the same state as far as the reference
    /// is concerned, and the lowest index wins.
    fn current_visibility_state(
        doc: &document::Document,
        def_block: Handle,
        anon_name: &str,
        param: &BlockVisibilityParameter,
    ) -> Option<usize> {
        (0..param.states.len()).find(|&si| {
            Self::state_mapping(doc, def_block, anon_name, si, param)
                .and_then(|mapping| mapping.changes(doc))
                .is_some_and(|changes| changes.is_empty())
        })
    }

    /// Indexed Visibility choices for the shared dynamic property editor.
    pub(super) fn indexed_visibility_property(
        doc: &document::Document,
        document: u64,
        insert: Handle,
    ) -> Option<Property> {
        let (definition, parameter) = doc.dynamic_visibility_for_insert(insert)?;
        if !parameter.show_properties {
            return None;
        }
        let EntityType::Insert(reference) = doc.get_entity(insert)? else {
            return None;
        };
        Self::state_mapping(doc, definition, &reference.block_name, 0, parameter)?;
        let selected =
            Self::current_visibility_state(doc, definition, &reference.block_name, parameter);
        Some(Property {
            label: visibility_label(parameter),
            field: "dyn_visibility",
            value: PropValue::BlockChoice {
                key: BlockParameterKey {
                    document,
                    definition,
                    insert,
                    batch_generation: None,
                    editor_session: None,
                    parameter: parameter.handle,
                    component: BlockParameterComponent::Visibility(visibility_revision(parameter)),
                },
                selected: selected.unwrap_or(usize::MAX),
                options: parameter
                    .states
                    .iter()
                    .map(|state| state.name.clone())
                    .collect(),
                description: parameter.description.clone(),
            },
        })
    }

    pub(super) fn stage_visibility_property(
        doc: &document::Document,
        key: BlockParameterKey,
        state: usize,
    ) -> Result<Option<document::Document>, &'static str> {
        const INVALID: &str = "Select supported targets belonging to this block.";
        let (definition, parameter) = doc
            .dynamic_visibility_for_insert(key.insert)
            .ok_or(INVALID)?;
        if definition != key.definition
            || parameter.handle != key.parameter
            || !parameter.show_properties
            || key.component != BlockParameterComponent::Visibility(visibility_revision(parameter))
        {
            return Err(INVALID);
        }
        let changes = |doc: &document::Document| {
            let EntityType::Insert(reference) = doc.get_entity(key.insert).ok_or(INVALID)? else {
                return Err(INVALID);
            };
            Self::state_mapping(doc, definition, &reference.block_name, state, parameter)
                .and_then(|mapping| mapping.changes(doc))
                .ok_or(INVALID)
        };
        if changes(doc)?.is_empty() {
            return Ok(None);
        }
        let mut scene = crate::scene::Scene::new();
        scene.session.document = doc.clone();
        scene.visibility_representation(key.insert);
        let doc = &mut scene.session.document;
        let EntityType::Insert(reference) = doc.get_entity(key.insert).ok_or(INVALID)? else {
            return Err(INVALID);
        };
        if doc
            .block_records
            .get(&reference.block_name)
            .is_none_or(|b| b.handle == definition)
            || doc.entities().any(|e| {
                matches!(e, EntityType::Insert(other)
                if other.common.handle != key.insert && other.block_name == reference.block_name)
            })
        {
            return Err(INVALID);
        }
        for (handle, hidden) in changes(doc)? {
            doc.get_entity_mut(handle)
                .ok_or(INVALID)?
                .common_mut()
                .invisible = hidden;
        }
        let name = &parameter.states.get(state).ok_or(INVALID)?.name;
        crate::scene::block_actions::instance::save_visibility_name(
            doc,
            key.insert,
            parameter.eval_node_id,
            parameter.def_point,
            name,
        );
        let texts = crate::scene::block_actions::instance::attribute_texts(doc, key.insert);
        crate::scene::block_actions::instance::update_attribute_visibility(doc, key.insert, state);
        crate::scene::block_actions::instance::replace_flipped_texts(doc, key.insert, &texts);
        Ok(Some(scene.session.document))
    }

    /// The visibility parameter of a dynamic-block reference as a Properties
    /// row: the parameter's name, its states, and the one shown now.
    pub(super) fn visibility_property(
        doc: &document::Document,
        handle: Handle,
    ) -> Option<crate::scene::model::object::Property> {
        let Some(EntityType::Insert(ins)) = doc.get_entity(handle) else {
            return None;
        };
        let (def_block, param) = doc.dynamic_visibility_for_insert(handle)?;
        if !param.show_properties {
            return None;
        }
        let options: Vec<String> = param.states.iter().map(|s| s.name.clone()).collect();
        let current = Self::current_visibility_state(doc, def_block, &ins.block_name, param);
        // An unnamed parameter takes the name a new one gets in the file.
        Some(crate::scene::model::object::Property {
            label: visibility_label(param),
            field: "dyn_visibility",
            value: crate::scene::model::object::PropValue::ChoiceWithTooltip {
                selected: current
                    .and_then(|c| options.get(c).cloned())
                    .unwrap_or_default(),
                options,
                tooltip: param.description.clone(),
            },
        })
    }

    /// The blocks a dynamic-block reference shows in its current visibility
    /// state, as a read-only Properties row (#1862). None when it shows no
    /// nested block.
    pub(super) fn visible_blocks_property(
        doc: &document::Document,
        handle: Handle,
    ) -> Option<crate::scene::model::object::Property> {
        let Some(EntityType::Insert(ins)) = doc.get_entity(handle) else {
            return None;
        };
        doc.dynamic_visibility_for_insert(handle)?;
        let record = doc.block_records.get(&ins.block_name)?;
        let mut names: Vec<String> = Vec::new();
        for member in &record.entity_handles {
            let Some(EntityType::Insert(nested)) = doc.get_entity(*member) else {
                continue;
            };
            if nested.common.invisible {
                continue;
            }
            let name = doc
                .dynamic_definition_for_insert(*member)
                .and_then(|definition| doc.block_records.iter().find(|b| b.handle == definition))
                .map_or_else(|| nested.block_name.clone(), |b| b.name.clone());
            if !names.contains(&name) {
                names.push(name);
            }
        }
        (!names.is_empty()).then(|| crate::scene::model::object::Property {
            label: crate::t!("Visible block").into_owned(),
            field: "dyn_visible_block",
            value: crate::scene::model::object::PropValue::ReadOnly(names.join(", ")),
        })
    }

    /// The visibility parameters of a reference to a BricsCAD parametric
    /// block, one row each with the state the reference shows. With
    /// `editable`, a reference that can be switched (see
    /// `bricscad_parameters::can_switch`) gets a list of the states; any
    /// other shows the state with the states as tooltip.
    pub(super) fn bricscad_visibility_properties(
        doc: &document::Document,
        document: u64,
        handle: Handle,
        editable: bool,
    ) -> Vec<Property> {
        use crate::scene::bricscad_parameters as bricscad;
        let parameters = bricscad::reference_parameters(doc, handle);
        if parameters.is_empty() {
            return Vec::new();
        }
        let master = bricscad::master_block(doc, handle)
            .filter(|_| editable && bricscad::can_switch(doc, handle));
        let master_parameters = master
            .map(|master| bricscad::visibility_parameters(doc, master))
            .unwrap_or_default();
        parameters
            .into_iter()
            .map(|parameter| {
                let feature = master_parameters
                    .iter()
                    .find(|shown| shown.name == parameter.name && shown.states == parameter.states)
                    .map(|shown| shown.feature);
                let value = match (master, feature) {
                    (Some(definition), Some(feature)) => PropValue::BlockChoice {
                        key: BlockParameterKey {
                            document,
                            definition,
                            insert: handle,
                            batch_generation: None,
                            editor_session: None,
                            parameter: feature,
                            component: BlockParameterComponent::Bricscad(bricscad_revision(
                                &parameter,
                            )),
                        },
                        selected: parameter.current.unwrap_or(usize::MAX),
                        options: parameter.states.clone(),
                        description: String::new(),
                    },
                    _ => PropValue::ReadOnlyWithTooltip {
                        value: parameter
                            .current
                            .and_then(|index| parameter.states.get(index).cloned())
                            .unwrap_or_default(),
                        tooltip: parameter.states.join(", "),
                    },
                };
                Property {
                    value,
                    label: parameter.name,
                    field: "bricscad_visibility",
                }
            })
            .collect()
    }

    /// Show state `state` of the BricsCAD visibility parameter `key` names on
    /// a copy of `doc`; `None` when the reference shows it already.
    pub(super) fn stage_bricscad_visibility(
        doc: &document::Document,
        key: BlockParameterKey,
        state: usize,
    ) -> Result<Option<document::Document>, &'static str> {
        use crate::scene::bricscad_parameters as bricscad;
        const INVALID: &str = "Select supported targets belonging to this block.";
        if bricscad::master_block(doc, key.insert) != Some(key.definition) {
            return Err(INVALID);
        }
        let parameter = bricscad::visibility_parameters(doc, key.definition)
            .into_iter()
            .find(|parameter| parameter.feature == key.parameter)
            .ok_or(INVALID)?;
        if key.component != BlockParameterComponent::Bricscad(bricscad_revision(&parameter)) {
            return Err(INVALID);
        }
        let state = parameter.states.get(state).ok_or(INVALID)?;
        let mut scene = crate::scene::Scene::new();
        scene.session.document = doc.clone();
        match scene.set_bricscad_visibility(key.insert, &parameter.name, state)? {
            true => Ok(Some(scene.session.document)),
            false => Ok(None),
        }
    }

    /// Recompute the visibility grip for the active tab's single selection and
    /// append it (as a Triangle grip) to `selected_grips`. Clears it when the
    /// selection is not a dynamic-block reference. `wo` is the world offset
    /// already subtracted from the other grips.
    pub(super) fn refresh_visibility_grip(&mut self, wo: [f64; 3]) {
        let i = self.active_tab;
        self.tabs[i].visibility_grip = None;

        let Some(handle) = self.tabs[i].selected_handle else {
            return;
        };
        let doc = &self.tabs[i].scene.session.document;
        let Some(EntityType::Insert(ins)) = doc.get_entity(handle) else {
            return;
        };
        let Some((def_block, param)) = doc.dynamic_visibility_for_insert(handle) else {
            return;
        };

        if param.property_info_count <= 0
            && crate::scene::block_grips::config::count(doc, def_block, param.handle) == Some(0)
        {
            return;
        }
        // Prefer the reference's evaluated visibility grip point from
        // AppDataCache when present (e.g. reflected by FlipAction), falling
        // back to the definition VisibilityGrip / def_point.
        let point = crate::scene::block_actions::instance::action_base(
            doc,
            handle,
            param.eval_node_id,
        )
        .ok()
        .flatten()
        .map(|p| document::types::Vector3::new(p.x, p.y, p.z))
        .or_else(|| {
            crate::scene::block_grips::config::locations(doc, def_block, param.handle)
                .ok()
                .and_then(|grips| grips.into_iter().next())
                .map(|grip| grip.point)
        })
        .unwrap_or(param.def_point);
        let wp = crate::scene::render_graph::insert_transform(doc, ins).apply(point);
        let state_names: Vec<String> = param.states.iter().map(|s| s.name.clone()).collect();
        let anon_name = ins.block_name.clone();
        let current = Self::current_visibility_state(doc, def_block, &anon_name, param);

        self.tabs[i].selected_grips.push(GripDef {
            id: VIS_GRIP_ID,
            world: glam::DVec3::new(wp.x - wo[0], wp.y - wo[1], wp.z - wo[2]),
            is_midpoint: false,
            shape: GripShape::Triangle,
            dir: Some(LIST_GRIP_DIR),
            axis: None,
        });
        self.tabs[i].selected_grip_handles.push(handle);
        self.tabs[i].visibility_grip = Some(VisibilityGrip {
            insert_handle: handle,
            state_names,
            current,
        });
    }

    /// Open the visibility dropdown at `anchor` for the active tab's grip.
    pub(super) fn open_visibility_popup(&mut self, anchor: iced::Point) {
        let i = self.active_tab;
        if let Some(vg) = &self.tabs[i].visibility_grip {
            self.block_dialogs.visibility_popup = Some(VisibilityPopup {
                insert_handle: vg.insert_handle,
                anchor,
                items: vg.state_names.clone(),
                current: vg.current,
            });
        }
    }

    /// Apply visibility `state_idx` to the dynamic-block reference: set the
    /// members its set governs visible or invisible, then rebuild.
    pub(super) fn apply_visibility_state(&mut self, insert_handle: Handle, state_idx: usize) {
        let i = self.active_tab;
        if self.reject_locked_edit(i, insert_handle) {
            self.block_dialogs.visibility_popup = None;
            return;
        }

        // A reference to the definition itself, or to a copy other
        // references share, gets its own evaluated copy first, so the state
        // picked for it leaves the definition and the others alone.
        self.push_undo_snapshot(i, "Visibility State");
        let applied = Self::set_visibility_state(&mut self.tabs[i].scene, insert_handle, state_idx);
        // Nothing applied must not leave the list the operator picked from
        // hanging over the drawing either.
        self.block_dialogs.visibility_popup = None;
        if applied {
            self.tabs[i].dirty = true;
            self.refresh_selected_grips();
        }
    }

    /// Give the reference its own evaluated copy and show the state in it.
    /// The caller has taken the undo snapshot. False: the state does not
    /// apply to the reference.
    pub(super) fn set_visibility_state(
        scene: &mut crate::scene::Scene,
        insert_handle: Handle,
        state_idx: usize,
    ) -> bool {
        scene.visibility_representation(insert_handle);

        // Resolve everything against an immutable borrow first.
        let resolved = {
            let doc = &scene.session.document;
            (|| {
                let Some(EntityType::Insert(ins)) = doc.get_entity(insert_handle) else {
                    return None;
                };
                let anon_name = ins.block_name.clone();
                let (def_block, param) = doc.dynamic_visibility_for_insert(insert_handle)?;
                let mapping = Self::state_mapping(doc, def_block, &anon_name, state_idx, param)?;
                let state = param.states.get(state_idx)?.name.clone();
                Some((
                    anon_name,
                    mapping,
                    param.eval_node_id,
                    param.def_point,
                    state,
                ))
            })()
        };
        let Some((anon_name, mapping, id, point, state)) = resolved else {
            return false;
        };

        // Apply the state's rule to the members it governs. The copy keeps the
        // flag the definition gave anything outside the set.
        let doc = &mut scene.session.document;
        crate::scene::block_actions::instance::save_visibility_name(
            doc,
            insert_handle,
            id,
            point,
            &state,
        );
        for (idx, h) in mapping.anon_handles.iter().enumerate() {
            if !mapping.governed_idx.contains(&idx) {
                continue;
            }
            let visible = mapping.visible_idx.contains(&idx);
            if let Some(e) = doc.get_entity_mut(*h) {
                e.common_mut().invisible =
                    !visible || crate::scene::block_construction::is_construction(e.common());
            }
        }
        let texts = crate::scene::block_actions::instance::attribute_texts(doc, insert_handle);
        crate::scene::block_actions::instance::update_attribute_visibility(doc, insert_handle, state_idx);
        crate::scene::block_actions::instance::replace_flipped_texts(doc, insert_handle, &texts);
        scene.bump_block_visibility(insert_handle, &anon_name);
        true
    }

    /// The index of the state called `name`, or `None` when the reference
    /// shows it already and its saved value says so.
    pub(super) fn visibility_state_index(
        doc: &document::Document,
        insert: Handle,
        name: &str,
    ) -> Result<Option<usize>, String> {
        let Some(EntityType::Insert(reference)) = doc.get_entity(insert) else {
            return Err(format!("entity {insert:?} is not a block reference"));
        };
        let (definition, parameter) = doc
            .dynamic_visibility_for_insert(insert)
            .ok_or_else(|| format!("block reference {insert:?} has no visibility states"))?;
        let index = parameter
            .states
            .iter()
            .position(|state| state.name == name)
            .ok_or_else(|| format!("no visibility state \"{name}\""))?;
        let shown = Self::state_mapping(doc, definition, &reference.block_name, index, parameter)
            .and_then(|mapping| mapping.changes(doc))
            .ok_or_else(|| format!("visibility state \"{name}\" does not fit {insert:?}"))?
            .is_empty();
        let saved = crate::scene::block_actions::instance::saved_visibility_name(
            doc,
            insert,
            parameter.eval_node_id,
        );
        let same = shown && saved.map_or(index == 0, |saved| saved == name);
        Ok((!same).then_some(index))
    }
}
