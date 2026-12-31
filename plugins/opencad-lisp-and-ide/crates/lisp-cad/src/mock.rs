use std::collections::HashMap;

use crate::bridge::{CadBridge, DxfValue};

#[derive(Default)]
pub struct MockCadBridge {
    pub entities: HashMap<u64, Vec<(i16, DxfValue)>>,
    pub entity_order: Vec<u64>,
    pub next_handle: u64,
    pub selection_sets: HashMap<u64, Vec<u64>>,
    pub next_ss_handle: u64,
    pub previous_selection: Vec<u64>,
    pub executed_commands: Vec<String>,
    pub registered_commands: HashMap<String, String>,
    pub system_variables: HashMap<String, DxfValue>,
    pub alerts: Vec<String>,
    pub ldata: HashMap<(String, String), String>,
    pub mock_dialog_response: Option<String>,
    pub mock_dialog_actions: Vec<String>,
    /// What the callback answered to each of `mock_dialog_actions`.
    pub dialog_answers: std::sync::Arc<std::sync::Mutex<Vec<Result<String, String>>>>,
    pub shown_dialogs: Vec<String>,
    pub registered_panels: Vec<String>,
    pub updated_panels: Vec<(String, String)>,
    pub toggled_panels: Vec<(String, Option<bool>)>,
    pub msg_boxes: Vec<(String, Option<String>, i32)>,
    pub mock_msgbox_response: Option<i32>,
    pub panel_values: HashMap<(String, String), String>,
    pub registered_apps: std::collections::HashSet<String>,
    pub tables: HashMap<String, Vec<Vec<(i16, DxfValue)>>>,
    pub table_cursors: HashMap<String, usize>,
    pub undo_marks: usize,
    pub init_dia_flag: bool,
    pub pickfirst_selection: Vec<u64>,
    pub gr_vectors: Vec<([f64; 3], [f64; 3], i32, i32)>,
    pub redraw_count: usize,
    pub mock_getfiled: Option<String>,
    pub registry: crate::registry::RegistryStore,
    pub table_obj_handles: HashMap<(String, String), u64>,
    pub table_obj_lookup: HashMap<u64, (String, String)>,
    pub next_table_obj_seq: u64,
    pub dict_objects: HashMap<u64, Vec<(i16, DxfValue)>>,
    pub dictionaries: HashMap<u64, Vec<(String, u64)>>,
    pub dict_cursors: HashMap<u64, usize>,
    pub next_dict_obj_seq: u64,
}

impl MockCadBridge {
    pub fn new() -> Self {
        let mut bridge = Self {
            next_handle: 1,
            next_ss_handle: 1,
            next_table_obj_seq: 1,
            next_dict_obj_seq: 1,
            ..Default::default()
        };
        bridge.dictionaries.insert(crate::activex::DICT_ROOT_HANDLE, Vec::new());
        // Standard default system variables
        bridge.system_variables.insert("CLAYER".into(), DxfValue::Str("0".into()));
        bridge.system_variables.insert("CIRCLERAD".into(), DxfValue::Real(10.0));

        // Standard symbol tables
        bridge.tables.insert(
            "LAYER".into(),
            vec![
                vec![
                    (0, DxfValue::Str("LAYER".into())),
                    (2, DxfValue::Str("0".into())),
                    (70, DxfValue::Int(0)),
                    (62, DxfValue::Int(7)),
                    (6, DxfValue::Str("CONTINUOUS".into())),
                ],
                vec![
                    (0, DxfValue::Str("LAYER".into())),
                    (2, DxfValue::Str("DEFPOINTS".into())),
                    (70, DxfValue::Int(0)),
                    (62, DxfValue::Int(7)),
                    (6, DxfValue::Str("CONTINUOUS".into())),
                ],
            ],
        );
        bridge.tables.insert(
            "LTYPE".into(),
            vec![
                vec![
                    (0, DxfValue::Str("LTYPE".into())),
                    (2, DxfValue::Str("CONTINUOUS".into())),
                    (70, DxfValue::Int(0)),
                    (3, DxfValue::Str("Solid line".into())),
                    (72, DxfValue::Int(65)),
                    (73, DxfValue::Int(0)),
                    (40, DxfValue::Real(0.0)),
                ],
                vec![
                    (0, DxfValue::Str("LTYPE".into())),
                    (2, DxfValue::Str("BYLAYER".into())),
                    (70, DxfValue::Int(0)),
                    (3, DxfValue::Str("".into())),
                    (72, DxfValue::Int(65)),
                    (73, DxfValue::Int(0)),
                    (40, DxfValue::Real(0.0)),
                ],
                vec![
                    (0, DxfValue::Str("LTYPE".into())),
                    (2, DxfValue::Str("BYBLOCK".into())),
                    (70, DxfValue::Int(0)),
                    (3, DxfValue::Str("".into())),
                    (72, DxfValue::Int(65)),
                    (73, DxfValue::Int(0)),
                    (40, DxfValue::Real(0.0)),
                ],
            ],
        );
        bridge.tables.insert(
            "STYLE".into(),
            vec![
                vec![
                    (0, DxfValue::Str("STYLE".into())),
                    (2, DxfValue::Str("STANDARD".into())),
                    (70, DxfValue::Int(0)),
                    (40, DxfValue::Real(0.0)),
                    (41, DxfValue::Real(1.0)),
                    (50, DxfValue::Real(0.0)),
                    (71, DxfValue::Int(0)),
                    (42, DxfValue::Real(0.2)),
                    (3, DxfValue::Str("txt".into())),
                    (4, DxfValue::Str("".into())),
                ],
            ],
        );
        bridge.tables.insert(
            "BLOCK".into(),
            vec![
                vec![
                    (0, DxfValue::Str("BLOCK".into())),
                    (2, DxfValue::Str("*MODEL_SPACE".into())),
                    (70, DxfValue::Int(0)),
                    (10, DxfValue::Point([0.0, 0.0, 0.0])),
                    (1, DxfValue::Str("".into())),
                ],
                vec![
                    (0, DxfValue::Str("BLOCK".into())),
                    (2, DxfValue::Str("*PAPER_SPACE".into())),
                    (70, DxfValue::Int(0)),
                    (10, DxfValue::Point([0.0, 0.0, 0.0])),
                    (1, DxfValue::Str("".into())),
                ],
            ],
        );
        bridge.tables.insert(
            "DIMSTYLE".into(),
            vec![
                vec![
                    (0, DxfValue::Str("DIMSTYLE".into())),
                    (2, DxfValue::Str("STANDARD".into())),
                    (70, DxfValue::Int(0)),
                    (40, DxfValue::Real(1.0)),
                    (41, DxfValue::Real(0.18)),
                ],
            ],
        );
        bridge.tables.insert(
            "APPID".into(),
            vec![
                vec![
                    (0, DxfValue::Str("APPID".into())),
                    (2, DxfValue::Str("ACAD".into())),
                    (70, DxfValue::Int(0)),
                ],
            ],
        );
        bridge.tables.insert(
            "VIEW".into(),
            vec![
                vec![
                    (0, DxfValue::Str("VIEW".into())),
                    (2, DxfValue::Str("TOP".into())),
                    (70, DxfValue::Int(0)),
                    (40, DxfValue::Real(100.0)),
                    (10, DxfValue::Point([0.0, 0.0, 0.0])),
                    (41, DxfValue::Real(150.0)),
                ],
            ],
        );
        bridge.tables.insert(
            "VPORT".into(),
            vec![
                vec![
                    (0, DxfValue::Str("VPORT".into())),
                    (2, DxfValue::Str("*ACTIVE".into())),
                    (70, DxfValue::Int(0)),
                    (10, DxfValue::Point([0.0, 0.0, 0.0])),
                    (11, DxfValue::Point([1.0, 1.0, 0.0])),
                ],
            ],
        );
        bridge.tables.insert(
            "UCS".into(),
            vec![
                vec![
                    (0, DxfValue::Str("UCS".into())),
                    (2, DxfValue::Str("WORLD".into())),
                    (70, DxfValue::Int(0)),
                    (10, DxfValue::Point([0.0, 0.0, 0.0])),
                    (11, DxfValue::Point([1.0, 0.0, 0.0])),
                    (12, DxfValue::Point([0.0, 1.0, 0.0])),
                ],
            ],
        );

        bridge
    }
}

impl CadBridge for MockCadBridge {
    fn init_dia(&mut self, use_dialog: bool) {
        self.init_dia_flag = use_dialog;
    }

    fn execute_command(&mut self, cmd: &str) -> Result<(), String> {
        self.executed_commands.push(cmd.to_string());
        Ok(())
    }

    fn register_command(&mut self, name: &str, description: &str) -> Result<(), String> {
        self.registered_commands.insert(name.to_ascii_uppercase(), description.to_string());
        Ok(())
    }

    fn unregister_command(&mut self, name: &str) -> Result<(), String> {
        self.registered_commands.remove(&name.to_ascii_uppercase());
        Ok(())
    }

    fn reg_app(&mut self, name: &str) -> Result<bool, String> {
        let added = self.registered_apps.insert(name.to_ascii_uppercase());
        if added && self.tbl_search("APPID", name).is_none() {
            self.tables.entry("APPID".into()).or_default().push(vec![
                (0, DxfValue::Str("APPID".into())),
                (2, DxfValue::Str(name.into())),
                (70, DxfValue::Int(0)),
            ]);
        }
        Ok(added)
    }

    fn ent_get(&self, handle: u64, app_list: Option<&[String]>) -> Result<Vec<(i16, DxfValue)>, String> {
        if handle == crate::activex::DICT_ROOT_HANDLE || self.dictionaries.contains_key(&handle) {
            let mut out = vec![
                (-1, DxfValue::Handle(handle)),
                (0, DxfValue::Str("DICTIONARY".into())),
                (5, DxfValue::Handle(handle)),
            ];
            if let Some(meta) = self.dict_objects.get(&handle) {
                if let Some((_, owner)) = meta.iter().find(|(c, _)| *c == 330) {
                    out.push((330, owner.clone()));
                }
            }
            out.push((100, DxfValue::Str("AcDbDictionary".into())));
            if let Some(entries) = self.dictionaries.get(&handle) {
                for (k, v) in entries {
                    out.push((3, DxfValue::Str(k.clone())));
                    out.push((350, DxfValue::Handle(*v)));
                }
            }
            return Ok(out);
        }

        if let Some((tbl, sym)) = self.table_obj_lookup.get(&handle) {
            let mut rec = self
                .tbl_search(tbl, sym)
                .ok_or_else(|| format!("Table object handle {:X} not found", handle))?;
            if !rec.iter().any(|(c, _)| *c == -1) {
                rec.insert(0, (-1, DxfValue::Handle(handle)));
            }
            if !rec.iter().any(|(c, _)| *c == 5) {
                rec.push((5, DxfValue::Handle(handle)));
            }
            return Ok(rec);
        }

        if let Some(obj) = self.dict_objects.get(&handle) {
            return Ok(obj.clone());
        }

        let elist = self
            .entities
            .get(&handle)
            .cloned()
            .ok_or_else(|| format!("Entity handle {:X} not found", handle))?;

        match app_list {
            None => Ok(elist.into_iter().filter(|(code, _)| *code != -3).collect()),
            Some(apps) => {
                let filtered = elist
                    .into_iter()
                    .filter_map(|(code, val)| {
                        if code == -3 {
                            if let DxfValue::XData(xapps) = val {
                                let kept: Vec<_> = xapps
                                    .into_iter()
                                    .filter(|(name, recs)| {
                                        !recs.is_empty()
                                            && apps
                                                .iter()
                                                .any(|p| crate::dxf::dxf_wildcard_match(name, p))
                                    })
                                    .collect();
                                if !kept.is_empty() {
                                    Some((-3, DxfValue::XData(kept)))
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        } else {
                            Some((code, val))
                        }
                    })
                    .collect();
                Ok(filtered)
            }
        }
    }

    fn ent_mod(&mut self, elist: &[(i16, DxfValue)]) -> Result<(), String> {
        // Find handle in elist (group -1 or 5)
        let handle = elist
            .iter()
            .find(|(code, _)| *code == 5 || *code == -1)
            .and_then(|(_, val)| match val {
                DxfValue::Handle(h) => Some(*h),
                DxfValue::Str(s) => u64::from_str_radix(s, 16).ok(),
                _ => None,
            })
            .ok_or_else(|| "No entity handle specified in entmod list".to_string())?;

        if self.dict_objects.contains_key(&handle) {
            let mut updated = elist.to_vec();
            if !updated.iter().any(|(c, _)| *c == -1) {
                updated.insert(0, (-1, DxfValue::Handle(handle)));
            }
            if !updated.iter().any(|(c, _)| *c == 5) {
                updated.push((5, DxfValue::Handle(handle)));
            }
            self.dict_objects.insert(handle, updated);
            return Ok(());
        }

        if let Some(was) = self.entities.get(&handle) {
            // Extended data is changed for the applications the list names.
            let apps = |list: &[(i16, DxfValue)]| {
                list.iter().find_map(|(c, v)| match v {
                    DxfValue::XData(apps) if *c == -3 => Some(apps.clone()),
                    _ => None,
                })
            };
            let mut kept = apps(was).unwrap_or_default();
            for (name, data) in apps(elist).unwrap_or_default() {
                kept.retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
                if !data.is_empty() {
                    kept.push((name, data));
                }
            }
            let mut updated = elist.to_vec();
            updated.retain(|(c, _)| *c != -3);
            if !kept.is_empty() {
                updated.push((-3, DxfValue::XData(kept)));
            }
            self.entities.insert(handle, updated);
            Ok(())
        } else {
            Err(format!("Entity {:X} not found", handle))
        }
    }

    fn ent_make(&mut self, elist: &[(i16, DxfValue)]) -> Result<u64, String> {
        let obj_type = elist
            .iter()
            .find(|(c, _)| *c == 0)
            .and_then(|(_, v)| match v {
                DxfValue::Str(s) => Some(s.to_ascii_uppercase()),
                _ => None,
            });
        if matches!(obj_type.as_deref(), Some("DICTIONARY") | Some("XRECORD") | Some("DICTIONARYVAR")) {
            let handle = crate::activex::DICT_OBJ_PREFIX | self.next_dict_obj_seq;
            self.next_dict_obj_seq += 1;
            let mut record = Vec::with_capacity(elist.len() + 2);
            record.push((-1, DxfValue::Handle(handle)));
            for (c, v) in elist {
                if *c != -1 && *c != 5 {
                    record.push((*c, v.clone()));
                }
            }
            record.push((5, DxfValue::Handle(handle)));
            self.dict_objects.insert(handle, record);
            if obj_type.as_deref() == Some("DICTIONARY") {
                self.dictionaries.entry(handle).or_default();
            }
            return Ok(handle);
        }

        let handle = self.next_handle;
        self.next_handle += 1;

        let mut record = elist.to_vec();
        record.push((5, DxfValue::Handle(handle)));

        self.entities.insert(handle, record);
        self.entity_order.push(handle);
        Ok(handle)
    }

    fn ent_del(&mut self, handle: u64) -> Result<(), String> {
        if self.dict_objects.remove(&handle).is_some() {
            self.dictionaries.remove(&handle);
            for entries in self.dictionaries.values_mut() {
                entries.retain(|(_, h)| *h != handle);
            }
            return Ok(());
        }
        self.entities.remove(&handle);
        self.entity_order.retain(|&h| h != handle);
        Ok(())
    }

    fn ent_next(&self, handle: Option<u64>) -> Option<u64> {
        match handle {
            None => self.entity_order.first().copied(),
            Some(h) => {
                let idx = self.entity_order.iter().position(|&x| x == h)?;
                self.entity_order.get(idx + 1).copied()
            }
        }
    }

    fn ent_last(&self) -> Option<u64> {
        self.entity_order.last().copied()
    }

    fn ss_get(
        &mut self,
        mode: &str,
        points: Option<&[[f64; 3]]>,
        filter: Option<&[(i16, DxfValue)]>,
    ) -> Result<Option<u64>, String> {
        let mode_upper = mode.to_uppercase();
        let single_select = mode_upper.contains(":S");
        let allow_duplicates = mode_upper.contains(":D");

        let candidate_handles: Vec<u64> = if mode_upper.contains('P') && !mode_upper.contains("WP") && !mode_upper.contains("CP") {
            self.previous_selection.clone()
        } else if mode_upper.contains('L') && !mode_upper.contains(":L") {
            self.ent_last().into_iter().collect()
        } else {
            self.entity_order.clone()
        };

        let mut matches = Vec::new();
        for handle in candidate_handles {
            if let Some(elist) = self.entities.get(&handle) {
                // 1. Spatial check
                if !crate::dxf::check_spatial_entity(&mode_upper, points, elist) {
                    continue;
                }

                // 2. DXF Filter check
                if let Some(filt) = filter {
                    if !crate::dxf::eval_dxf_filter(elist, filt) {
                        continue;
                    }
                }

                if allow_duplicates || !matches.contains(&handle) {
                    matches.push(handle);
                }

                if single_select {
                    break;
                }
            }
        }

        if matches.is_empty() {
            return Ok(None);
        }

        self.previous_selection = matches.clone();
        let ss_handle = self.next_ss_handle;
        self.next_ss_handle += 1;
        self.selection_sets.insert(ss_handle, matches);
        Ok(Some(ss_handle))
    }

    fn ss_length(&self, ss_handle: u64) -> usize {
        self.selection_sets
            .get(&ss_handle)
            .map(|s| s.len())
            .unwrap_or(0)
    }

    fn ss_name(&self, ss_handle: u64, index: usize) -> Option<u64> {
        self.selection_sets
            .get(&ss_handle)
            .and_then(|s| s.get(index).copied())
    }

    fn ss_add(&mut self, ename: u64, ss_handle: Option<u64>) -> Result<u64, String> {
        match ss_handle {
            Some(h) => {
                let set = self.selection_sets.entry(h).or_default();
                if ename != 0 && !set.contains(&ename) {
                    set.push(ename);
                }
                Ok(h)
            }
            None => {
                let new_h = self.next_ss_handle;
                self.next_ss_handle += 1;
                let initial = if ename == 0 { Vec::new() } else { vec![ename] };
                self.selection_sets.insert(new_h, initial);
                Ok(new_h)
            }
        }
    }

    fn ss_del(&mut self, ename: u64, ss_handle: u64) -> Result<(), String> {
        if let Some(set) = self.selection_sets.get_mut(&ss_handle) {
            set.retain(|&h| h != ename);
        }
        Ok(())
    }

    fn ss_memb(&self, ename: u64, ss_handle: u64) -> bool {
        self.selection_sets
            .get(&ss_handle)
            .map(|set| set.contains(&ename))
            .unwrap_or(false)
    }

    fn get_point(&mut self, _base_pt: Option<[f64; 3]>, _prompt: &str) -> Result<Option<[f64; 3]>, String> {
        Ok(Some([10.0, 20.0, 0.0]))
    }

    fn get_dist(&mut self, _base_pt: Option<[f64; 3]>, _prompt: &str) -> Result<Option<f64>, String> {
        Ok(Some(50.0))
    }

    fn get_string(&mut self, _has_spaces: bool, _prompt: &str) -> Result<Option<String>, String> {
        Ok(Some("TEST_STRING".to_string()))
    }

    fn get_int(&mut self, _prompt: &str) -> Result<Option<i64>, String> {
        Ok(Some(42))
    }

    fn get_real(&mut self, _prompt: &str) -> Result<Option<f64>, String> {
        Ok(Some(3.14159))
    }

    fn get_kword(&mut self, _prompt: &str) -> Result<Option<String>, String> {
        Ok(Some("YES".to_string()))
    }

    fn init_get(&mut self, _bits: i32, _keywords: &str) {}

    fn get_var(&self, name: &str) -> Result<DxfValue, String> {
        self.system_variables
            .get(&name.to_ascii_uppercase())
            .cloned()
            .ok_or_else(|| format!("System variable {} not found", name))
    }

    fn set_var(&mut self, name: &str, val: DxfValue) -> Result<(), String> {
        self.system_variables.insert(name.to_ascii_uppercase(), val);
        Ok(())
    }

    fn alert(&mut self, message: &str) {
        self.alerts.push(message.to_string());
    }

    fn msg_box(
        &mut self,
        prompt: &str,
        title: Option<&str>,
        buttons: i32,
    ) -> Result<i32, String> {
        self.alerts.push(prompt.to_string());
        self.msg_boxes.push((prompt.to_string(), title.map(|s| s.to_string()), buttons));
        Ok(self.mock_msgbox_response.unwrap_or(1))
    }

    fn show_dialog(&mut self, dialog_json: &str) -> Result<String, String> {
        self.shown_dialogs.push(dialog_json.to_string());
        Ok(self.mock_dialog_response.clone().unwrap_or_else(|| "\"Cancelled\"".to_string()))
    }

    fn show_dialog_interactive(
        &mut self,
        dialog_json: &str,
        callback: &mut dyn FnMut(&str) -> Result<String, String>,
    ) -> Result<String, String> {
        self.shown_dialogs.push(dialog_json.to_string());
        for act in &self.mock_dialog_actions {
            let _ = callback(act);
        }
        Ok(self.mock_dialog_response.clone().unwrap_or_else(|| "\"Cancelled\"".to_string()))
    }

    fn begin_dialog(&mut self, dialog_json: &str) -> Result<Option<crate::bridge::DialogLoop>, String> {
        self.shown_dialogs.push(dialog_json.to_string());
        // A dialog opened by an action has its own events: none, unless the test sets them.
        let actions = std::mem::take(&mut self.mock_dialog_actions);
        let response = self.mock_dialog_response.clone().unwrap_or_else(|| "\"Cancelled\"".to_string());
        let answers = self.dialog_answers.clone();
        Ok(Some(Box::new(move |callback| {
            for act in &actions {
                let answer = callback(act);
                let ended = match answer.as_deref() {
                    Ok("\"Submit\"") => Some("{\"Submitted\":{}}"),
                    Ok("\"Close\"") => Some("\"Cancelled\""),
                    _ => None,
                };
                answers.lock().unwrap().push(answer);
                if let Some(ended) = ended {
                    return Ok(ended.to_string());
                }
            }
            Ok(response)
        })))
    }

    fn dialog_count(&self) -> u64 {
        self.shown_dialogs.len() as u64
    }

    fn register_panel(&mut self, panel_json: &str) -> Result<bool, String> {
        self.registered_panels.push(panel_json.to_string());
        if let Ok(def) = serde_json::from_str::<crate::ui_types::PanelDef>(panel_json) {
            seed_mock_panel_defaults(&def.id, &def.controls, &mut self.panel_values);
        }
        Ok(true)
    }

    fn update_panel(&mut self, panel_id: &str, values_json: &str) -> Result<bool, String> {
        self.updated_panels.push((panel_id.to_string(), values_json.to_string()));
        if let Ok(values) = serde_json::from_str::<HashMap<String, crate::ui_types::DialogValue>>(values_json) {
            for (k, v) in values {
                if let Ok(v_json) = serde_json::to_string(&v) {
                    self.panel_values.insert((panel_id.to_lowercase(), k.to_lowercase()), v_json);
                }
            }
        }
        Ok(true)
    }

    fn toggle_panel(&mut self, panel_id: &str, show: Option<bool>) -> Result<bool, String> {
        self.toggled_panels.push((panel_id.to_string(), show));
        Ok(true)
    }

    fn get_panel_value(&self, panel_id: &str, control_id: &str) -> Option<String> {
        self.panel_values.get(&(panel_id.to_lowercase(), control_id.to_lowercase())).cloned()
    }

    fn ldata_put(&mut self, dict: &str, key: &str, val: &str) -> Result<(), String> {
        self.ldata.insert((dict.to_string(), key.to_string()), val.to_string());
        Ok(())
    }

    fn ldata_get(&self, dict: &str, key: &str) -> Option<String> {
        self.ldata.get(&(dict.to_string(), key.to_string())).cloned()
    }

    fn ldata_list(&self, dict: &str) -> Vec<(String, String)> {
        self.ldata
            .iter()
            .filter(|((d, _), _)| d == dict)
            .map(|((_, k), v)| (k.clone(), v.clone()))
            .collect()
    }

    fn ldata_delete(&mut self, dict: &str, key: &str) -> Result<(), String> {
        self.ldata.remove(&(dict.to_string(), key.to_string()));
        Ok(())
    }

    fn ent_sel(&mut self, _prompt: Option<&str>) -> Result<Option<(u64, [f64; 3])>, String> {
        if let Some(h) = self.ent_last() {
            Ok(Some((h, [10.0, 20.0, 0.0])))
        } else {
            Ok(None)
        }
    }

    fn tbl_search(&self, table: &str, symbol: &str) -> Option<Vec<(i16, DxfValue)>> {
        let tbl_key = table.to_ascii_uppercase();
        let sym_key = symbol.to_ascii_uppercase();
        if let Some(records) = self.tables.get(&tbl_key) {
            for rec in records {
                if let Some((_, DxfValue::Str(name))) = rec.iter().find(|(c, _)| *c == 2) {
                    if name.to_ascii_uppercase() == sym_key {
                        return Some(rec.clone());
                    }
                }
            }
        }
        None
    }

    fn tbl_search_setnext(&mut self, table: &str, symbol: &str, set_next: bool) -> Option<Vec<(i16, DxfValue)>> {
        let tbl_key = table.to_ascii_uppercase();
        let sym_key = symbol.to_ascii_uppercase();
        let mut found_idx = None;
        let mut found_rec = None;
        if let Some(records) = self.tables.get(&tbl_key) {
            for (idx, rec) in records.iter().enumerate() {
                if let Some((_, DxfValue::Str(name))) = rec.iter().find(|(c, _)| *c == 2) {
                    if name.to_ascii_uppercase() == sym_key {
                        found_idx = Some(idx);
                        found_rec = Some(rec.clone());
                        break;
                    }
                }
            }
        }
        if set_next {
            if let Some(idx) = found_idx {
                self.table_cursors.insert(tbl_key, idx + 1);
            }
        }
        found_rec
    }

    fn tbl_next(&mut self, table: &str, rewind: bool) -> Option<Vec<(i16, DxfValue)>> {
        let tbl_key = table.to_ascii_uppercase();
        let cursor = self.table_cursors.entry(tbl_key.clone()).or_insert(0);
        if rewind {
            *cursor = 0;
        }
        if let Some(records) = self.tables.get(&tbl_key) {
            if *cursor < records.len() {
                let item = records[*cursor].clone();
                *cursor += 1;
                return Some(item);
            }
        }
        None
    }

    fn start_undo_mark(&mut self) -> Result<(), String> {
        self.undo_marks += 1;
        Ok(())
    }

    fn end_undo_mark(&mut self) -> Result<(), String> {
        self.undo_marks = self.undo_marks.saturating_sub(1);
        Ok(())
    }

    fn ss_set_first(&mut self, handles: &[u64]) -> Result<(), String> {
        self.pickfirst_selection = handles.to_vec();
        Ok(())
    }

    fn ss_get_first(&mut self) -> Result<Option<u64>, String> {
        if self.pickfirst_selection.is_empty() {
            return Ok(None);
        }
        let id = self.next_ss_handle;
        self.next_ss_handle += 1;
        self.selection_sets.insert(id, self.pickfirst_selection.clone());
        Ok(Some(id))
    }

    fn add_layer_entry(&mut self, name: &str) -> Result<(), String> {
        let layers = self.tables.entry("LAYER".into()).or_default();
        let exists = layers.iter().any(|rec| {
            rec.iter().any(|(c, v)| {
                *c == 2 && matches!(v, DxfValue::Str(s) if s.eq_ignore_ascii_case(name))
            })
        });
        if !exists {
            layers.push(vec![
                (0, DxfValue::Str("LAYER".into())),
                (2, DxfValue::Str(name.to_string())),
                (70, DxfValue::Int(0)),
                (62, DxfValue::Int(7)),
                (6, DxfValue::Str("CONTINUOUS".into())),
            ]);
        }
        Ok(())
    }

    fn modify_layer_entry(
        &mut self,
        name: &str,
        color: Option<i16>,
        frozen: Option<bool>,
        locked: Option<bool>,
        off: Option<bool>,
    ) -> Result<(), String> {
        let layers = self.tables.entry("LAYER".into()).or_default();
        if let Some(rec) = layers.iter_mut().find(|r| {
            r.iter().any(|(c, v)| {
                *c == 2 && matches!(v, DxfValue::Str(s) if s.eq_ignore_ascii_case(name))
            })
        }) {
            if let Some(col) = color {
                if let Some(slot) = rec.iter_mut().find(|(c, _)| *c == 62) {
                    let sign = match slot.1 {
                        DxfValue::Int(n) if n < 0 => -1,
                        _ => 1,
                    };
                    slot.1 = DxfValue::Int(sign * (col.abs() as i64));
                }
            }
            if let Some(is_off) = off {
                if let Some(slot) = rec.iter_mut().find(|(c, _)| *c == 62) {
                    let mag = match slot.1 {
                        DxfValue::Int(n) => n.abs(),
                        _ => 7,
                    };
                    slot.1 = DxfValue::Int(if is_off { -mag } else { mag });
                }
            }
            if frozen.is_some() || locked.is_some() {
                if let Some(slot) = rec.iter_mut().find(|(c, _)| *c == 70) {
                    let mut flags = match slot.1 {
                        DxfValue::Int(n) => n,
                        _ => 0,
                    };
                    if let Some(f) = frozen {
                        if f { flags |= 1; } else { flags &= !1; }
                    }
                    if let Some(l) = locked {
                        if l { flags |= 4; } else { flags &= !4; }
                    }
                    slot.1 = DxfValue::Int(flags);
                }
            }
        }
        Ok(())
    }

    fn redraw(&mut self, ename: Option<u64>, _mode: Option<i32>) -> Result<(), String> {
        self.redraw_count += 1;
        if ename.is_none() {
            self.gr_vectors.clear();
        }
        Ok(())
    }

    fn gr_draw(&mut self, from: [f64; 3], to: [f64; 3], color: i32, highlight: i32) -> Result<(), String> {
        self.gr_vectors.push((from, to, color, highlight));
        Ok(())
    }

    fn get_filed(
        &mut self,
        _title: &str,
        _default: &str,
        _ext: &str,
        _flags: i32,
    ) -> Result<Option<String>, String> {
        Ok(self.mock_getfiled.clone())
    }

    fn registry_read(&self, key: &str, val_name: Option<&str>) -> Option<DxfValue> {
        self.registry.read(key, val_name)
    }

    fn registry_write(
        &mut self,
        key: &str,
        val_name: Option<&str>,
        val_data: Option<DxfValue>,
    ) -> Result<(), String> {
        self.registry.write(key, val_name, val_data)
    }

    fn registry_delete(&mut self, key: &str, val_name: Option<&str>) -> bool {
        self.registry.delete(key, val_name)
    }

    fn registry_descendents(&self, key: &str, list_values: bool) -> Option<Vec<String>> {
        self.registry.descendents(key, list_values)
    }

    fn tbl_obj_name(&mut self, table: &str, symbol: &str) -> Option<u64> {
        self.tbl_search(table, symbol)?;
        let key = (table.to_ascii_uppercase(), symbol.to_ascii_uppercase());
        if let Some(&h) = self.table_obj_handles.get(&key) {
            return Some(h);
        }
        let h = crate::activex::TABLE_OBJ_PREFIX | self.next_table_obj_seq;
        self.next_table_obj_seq += 1;
        self.table_obj_handles.insert(key.clone(), h);
        self.table_obj_lookup.insert(h, key);
        Some(h)
    }

    fn dict_search(
        &mut self,
        dict_handle: u64,
        key: &str,
        set_next: bool,
    ) -> Option<Vec<(i16, DxfValue)>> {
        let found = self.dictionaries.get(&dict_handle).and_then(|entries| {
            entries
                .iter()
                .enumerate()
                .find(|(_, (k, _))| k.eq_ignore_ascii_case(key))
                .map(|(idx, (_, obj_h))| (idx, *obj_h))
        });
        let (idx, obj_h) = found?;
        if set_next {
            self.dict_cursors.insert(dict_handle, idx + 1);
        }
        self.ent_get(obj_h, None).ok()
    }

    fn dict_add(
        &mut self,
        dict_handle: u64,
        key: &str,
        new_obj: u64,
    ) -> Result<Option<u64>, String> {
        if dict_handle != crate::activex::DICT_ROOT_HANDLE
            && !self.dictionaries.contains_key(&dict_handle)
        {
            return Err(format!("Handle {:X} is not a dictionary", dict_handle));
        }
        if !self.dict_objects.contains_key(&new_obj) && !self.dictionaries.contains_key(&new_obj) {
            return Err(format!("Object handle {:X} not found", new_obj));
        }
        let entries = self.dictionaries.entry(dict_handle).or_default();
        if entries.iter().any(|(k, _)| k.eq_ignore_ascii_case(key)) {
            return Ok(None);
        }
        entries.push((key.to_string(), new_obj));
        if let Some(obj_recs) = self.dict_objects.get_mut(&new_obj) {
            if let Some(slot) = obj_recs.iter_mut().find(|(c, _)| *c == 330) {
                slot.1 = DxfValue::Handle(dict_handle);
            } else {
                obj_recs.push((330, DxfValue::Handle(dict_handle)));
            }
        }
        Ok(Some(new_obj))
    }

    fn dict_next(
        &mut self,
        dict_handle: u64,
        rewind: bool,
    ) -> Option<Vec<(i16, DxfValue)>> {
        let cursor = self.dict_cursors.entry(dict_handle).or_insert(0);
        if rewind {
            *cursor = 0;
        }
        let next_obj = self
            .dictionaries
            .get(&dict_handle)
            .and_then(|entries| entries.get(*cursor).map(|(_, h)| *h));
        if let Some(obj_h) = next_obj {
            *cursor += 1;
            self.ent_get(obj_h, None).ok()
        } else {
            None
        }
    }

    fn dict_remove(&mut self, dict_handle: u64, key: &str) -> Option<u64> {
        let entries = self.dictionaries.get_mut(&dict_handle)?;
        let idx = entries
            .iter()
            .position(|(k, _)| k.eq_ignore_ascii_case(key))?;
        let (_, removed_h) = entries.remove(idx);
        if let Some(recs) = self.dict_objects.get_mut(&removed_h) {
            recs.retain(|(c, _)| *c != 330);
        }
        Some(removed_h)
    }

    fn dict_rename(
        &mut self,
        dict_handle: u64,
        old_key: &str,
        new_key: &str,
    ) -> Option<String> {
        let entries = self.dictionaries.get_mut(&dict_handle)?;
        let idx = entries
            .iter()
            .position(|(k, _)| k.eq_ignore_ascii_case(old_key))?;
        // Refuse collision with a different existing key.
        if entries
            .iter()
            .enumerate()
            .any(|(i, (k, _))| i != idx && k.eq_ignore_ascii_case(new_key))
        {
            return None;
        }
        entries[idx].0 = new_key.to_string();
        Some(new_key.to_string())
    }
}

fn seed_mock_panel_defaults(
    panel_id: &str,
    controls: &[crate::ui_types::DialogControl],
    map: &mut HashMap<(String, String), String>,
) {
    use crate::ui_types::{DialogControl, DialogValue};
    let pid = panel_id.to_lowercase();
    for ctrl in controls {
        match ctrl {
            DialogControl::Label { id, text, .. } => {
                if let Ok(s) = serde_json::to_string(&DialogValue::Text(text.clone())) {
                    map.insert((pid.clone(), id.to_lowercase()), s);
                }
            }
            DialogControl::Checkbox { id, default, .. } => {
                if let Ok(s) = serde_json::to_string(&DialogValue::Bool(*default)) {
                    map.insert((pid.clone(), id.to_lowercase()), s);
                }
            }
            DialogControl::Choice { id, options, default_index, .. } => {
                let text = options.get(*default_index).cloned().unwrap_or_default();
                if let Ok(s) = serde_json::to_string(&DialogValue::Choice { index: *default_index, text }) {
                    map.insert((pid.clone(), id.to_lowercase()), s);
                }
            }
            DialogControl::Text { id, default, .. } => {
                if let Ok(s) = serde_json::to_string(&DialogValue::Text(default.clone())) {
                    map.insert((pid.clone(), id.to_lowercase()), s);
                }
            }
            DialogControl::Number { id, default, .. } => {
                if let Ok(s) = serde_json::to_string(&DialogValue::Number(*default)) {
                    map.insert((pid.clone(), id.to_lowercase()), s);
                }
            }
            DialogControl::Color { id, default, .. } => {
                if let Ok(s) = serde_json::to_string(&DialogValue::Color(*default)) {
                    map.insert((pid.clone(), id.to_lowercase()), s);
                }
            }
            DialogControl::Row { controls: sub, .. }
            | DialogControl::Column { controls: sub, .. }
            | DialogControl::Fields { controls: sub, .. } => {
                seed_mock_panel_defaults(panel_id, sub, map);
            }
            _ => {}
        }
    }
}
