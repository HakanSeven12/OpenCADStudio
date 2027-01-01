/// What `CadBridge::set_var` answers for a value the variable does not take; setvar turns it
/// into the reference's message with the name and the value.
pub const SETVAR_REJECTED: &str = "variable setting rejected";
/// What `ent_mod` returns for a change it refused without an error:
/// `entmod` then gives nil, as in the reference.
pub const ENTMOD_REFUSED: &str = "entmod refused";

#[derive(Clone, Debug, PartialEq)]
pub enum GrReadEvent {
    Key(i64),
    PointClick([f64; 3]),
    CursorMove([f64; 3]),
    RightClick([f64; 3]),
}

#[derive(Clone, Debug, PartialEq)]
pub enum DxfValue {
    Str(String),
    Int(i64),
    Real(f64),
    Point([f64; 3]),
    Handle(u64),
    XData(Vec<(String, Vec<(i16, DxfValue)>)>),
}

/// A colour for [`CadBridge::vp_layer_color`]: an index 1-255 or RGB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VpColor {
    Index(u8),
    Rgb([u8; 3]),
}

/// A change to a TABLE for [`CadBridge::table_edit`]. Rows and columns count
/// from 0; `rows` is a sum of row kinds (1 data, 2 title, 4 header).
#[derive(Debug, Clone, PartialEq)]
pub enum TableEdit {
    Text { row: usize, col: usize, text: String },
    RowHeight { row: usize, height: f64 },
    ColumnWidth { col: usize, width: f64 },
    CellTextHeight { row: usize, col: usize, height: f64 },
    CellTextStyle { row: usize, col: usize, name: String },
    /// 1-9, top left to bottom right.
    CellAlignment { row: usize, col: usize, alignment: i32 },
    Merge { min_row: usize, max_row: usize, min_col: usize, max_col: usize },
    Unmerge { min_row: usize, max_row: usize, min_col: usize, max_col: usize },
    KindTextStyle { rows: i64, name: String },
    KindTextHeight { rows: i64, height: f64 },
    HorzMargin(f64),
    VertMargin(f64),
    Style(String),
    InsertionPoint([f64; 3]),
}

/// A change to a HATCH for [`CadBridge::hatch_edit`].
#[derive(Debug, Clone, PartialEq)]
pub enum HatchEdit {
    /// A closed boundary from these objects; `flags` as in group 92.
    Loop {
        flags: u32,
        objects: Vec<u64>,
    },
    Evaluate,
    Scale(f64),
    Angle(f64),
    /// `kind` as in group 76.
    Pattern {
        kind: i64,
        name: String,
    },
    Associative(bool),
    /// As in group 75.
    Style(i64),
    Transform([[f64; 4]; 4]),
}

/// Runs an open dialog: hands each event to the callback and returns the response.
pub type DialogLoop = Box<dyn FnOnce(&mut dyn FnMut(&str) -> Result<String, String>) -> Result<String, String>>;

/// A value of a TABLE for [`CadBridge::table_get`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TableQuery {
    Rows,
    Columns,
    Width,
    Height,
    HorzMargin,
    VertMargin,
    Style,
    InsertionPoint,
    Text { row: usize, col: usize },
    /// 1-9, top left to bottom right.
    CellAlignment { row: usize, col: usize },
    RowHeight(usize),
    ColumnWidth(usize),
    KindTextStyle(i64),
    KindTextHeight(i64),
}

/// One value a dynamic block lets the user choose on an insert.
#[derive(Clone, Debug, PartialEq)]
pub struct DynamicProperty {
    /// The parameter object it comes from; one parameter can give two properties.
    pub parameter: u64,
    pub name: String,
    pub description: String,
    /// 0 none, 1 angle in radians, 2 distance, 3 area.
    pub units: i16,
    pub show: bool,
    pub read_only: bool,
    pub value: DxfValue,
    /// The choices; empty when any value goes.
    pub allowed: Vec<DxfValue>,
}

/// Block definition settings; `None` = not stated, or leave as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockProps {
    /// Insertion units, an INSUNITS code.
    pub units: Option<i16>,
    pub description: Option<String>,
    pub explodable: Option<bool>,
    pub scale_uniformly: Option<bool>,
}

/// Layer settings beyond colour and state; `None` = not stated, or leave as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayerProps {
    pub plottable: Option<bool>,
    pub description: Option<String>,
    pub linetype: Option<String>,
    /// Hundredths of a millimetre, -3 = default.
    pub lineweight: Option<i16>,
}

/// Result of `nentsel` / `nentselp` nested entity selection.
#[derive(Debug, Clone, PartialEq)]
pub struct NentSelResult {
    pub handle: u64,
    pub pick_pt: [f64; 3],
    /// 4×4 block-to-WCS homogeneous matrix (only `Some` for geometry inside a block definition).
    pub matrix: Option<[[f64; 4]; 4]>,
    /// Enclosing `INSERT` handles, innermost first (empty for top-level entities and `ATTRIB`s).
    pub containers: Vec<u64>,
}

/// Result of an interactive `get*` prompt that can also return an `initget` keyword.
#[derive(Debug, Clone, PartialEq)]
pub enum GetInput<T> {
    Value(T),
    Keyword(String),
    None,
}

pub trait CadBridge: Send + Sync {
    fn execute_command(&mut self, cmd: &str) -> Result<(), String>;
    fn execute_command_args(&mut self, args: &[String]) -> Result<(), String> {
        self.execute_command(&args.join(" "))
    }
    fn register_command(&mut self, name: &str, description: &str) -> Result<(), String>;
    fn unregister_command(&mut self, _name: &str) -> Result<(), String> {
        Ok(())
    }
    fn reg_app(&mut self, _name: &str) -> Result<bool, String> {
        Ok(true)
    }
    /// Per-viewport layer colour (VPLAYER COLOR) for every layer matching the
    /// comma-separated patterns `layers`, in the floating viewports of
    /// `layout` (every paper-space layout when `None`) minus `except`, in one
    /// undo step.
    fn vp_layer_color(
        &mut self,
        _layers: &str,
        _color: VpColor,
        _layout: Option<&str>,
        _except: &[u64],
    ) -> Result<(), String> {
        Err("per-viewport layer colour is not available in this host".into())
    }

    /// A standard drawing property by its upper-case ActiveX name (`TITLE`, `AUTHOR`, ...).
    fn drawing_property(&self, _name: &str) -> Option<String> {
        None
    }

    /// The custom drawing properties as `(name, value)`, in order.
    fn custom_properties(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// Set the value of a custom drawing property, or append the property when it is new.
    fn set_custom_property(&mut self, _name: &str, _value: &str) -> Result<(), String> {
        Err("custom drawing properties are not available in this host".into())
    }

    /// Set standard drawing properties (`(upper-case ActiveX name, value)`) and,
    /// when given, replace the whole custom property list, in one step.
    fn set_drawing_properties(
        &mut self,
        _standard: &[(String, String)],
        _custom: Option<Vec<(String, String)>>,
    ) -> Result<(), String> {
        Err("drawing properties cannot be changed in this host".into())
    }

    fn hatch_edit(&mut self, _handle: u64, _edit: &HatchEdit) -> Result<(), String> {
        Err("hatches cannot be changed in this host".into())
    }

    /// Copy a hatch, mirrored about the line through two points when they are given.
    fn hatch_copy(
        &mut self,
        _handle: u64,
        _mirror: Option<([f64; 3], [f64; 3])>,
    ) -> Result<u64, String> {
        Err("hatches cannot be copied in this host".into())
    }

    fn hatch_area(&self, _handle: u64) -> Result<f64, String> {
        Err("the area of a hatch is not known in this host".into())
    }

    /// Settings of a block definition, every field filled; `None` when there is no such block.
    fn block_props(&self, _name: &str) -> Option<BlockProps> {
        None
    }

    /// Lower and upper corner of the box around an entity, an error when it has none; `None`
    /// when the host leaves it to the groups `ent_get` returns.
    #[allow(clippy::type_complexity)]
    fn entity_extents(&self, _handle: u64) -> Option<Result<([f64; 3], [f64; 3]), String>> {
        None
    }

    /// The entities of a block definition in order; `None` when there is no such block.
    fn block_members(&self, _name: &str) -> Option<Vec<u64>> {
        None
    }

    /// Handle of the table record of a block definition.
    fn block_record(&self, _name: &str) -> Option<u64> {
        None
    }

    /// Name of the block definition whose table record is `record`.
    fn block_record_name(&self, _record: u64) -> Option<String> {
        None
    }

    fn block_is_dynamic(&self, _name: &str) -> bool {
        false
    }

    /// The properties of an insert made from the dynamic block `definition`.
    fn dynamic_properties(
        &self,
        _definition: &str,
        _insert: u64,
    ) -> Result<Vec<DynamicProperty>, String> {
        Ok(Vec::new())
    }

    /// Give an insert one of the states of its visibility parameter.
    fn set_visibility_state(
        &mut self,
        _insert: u64,
        _parameter: u64,
        _state: &str,
    ) -> Result<(), String> {
        Err("Visibility states cannot be changed in this host".into())
    }

    /// Extension dictionary of an entity or of a block's table record.
    fn extension_dictionary(&self, _owner: u64) -> Option<u64> {
        None
    }

    /// Make a block definition without entities at `base_point`.
    fn block_make(&mut self, _name: &str, _base_point: [f64; 3]) -> Result<(), String> {
        Err("blocks cannot be made in this host".into())
    }

    /// Explode a block reference (`INSERT`) into newly created entities in the same space.
    fn explode_insert(&mut self, _handle: u64) -> Result<Vec<u64>, String> {
        Err("exploding block references is not available in this host".into())
    }

    fn block_delete(&mut self, _name: &str) -> Result<(), String> {
        Err("blocks cannot be deleted in this host".into())
    }

    /// Put the entities `ent_make` makes from now on into a block definition, `None`: into the
    /// drawing again.
    fn block_target(&mut self, _name: Option<&str>) {}

    /// Drop the BLOCK, INSERT or POLYLINE that `ent_make` has open.
    fn cancel_ent_make(&mut self) {}

    /// Change the stated settings of a block definition.
    fn set_block_props(&mut self, _name: &str, _props: BlockProps) -> Result<(), String> {
        Err("block settings cannot be changed in this host".into())
    }

    /// A new TABLE in the current table style, its title row merged.
    fn table_make(
        &mut self,
        _point: [f64; 3],
        _rows: usize,
        _cols: usize,
        _row_height: f64,
        _col_width: f64,
    ) -> Result<u64, String> {
        Err("tables are not available in this host".into())
    }
    fn table_edit(&mut self, _handle: u64, _edit: &TableEdit) -> Result<(), String> {
        Err("tables are not available in this host".into())
    }
    fn table_get(&self, _handle: u64, _query: TableQuery) -> Result<DxfValue, String> {
        Err("tables are not available in this host".into())
    }
    /// The cell of table `handle` under `point` seen along the table's normal, as
    /// (row, column); a merged cell answers with its top-left cell. `None`: no cell there.
    fn table_hit_test(&self, _handle: u64, _point: [f64; 3]) -> Result<Option<(usize, usize)>, String> {
        Err("tables are not available in this host".into())
    }

    /// The paper-space layouts in tab order, without `Model`.
    /// The LAYOUT object of a layout, as `entget` gives it.
    fn layout_object(&self, _layout: &str) -> Option<Vec<(i16, DxfValue)>> {
        None
    }
    /// Write a layout's page setup from its PLOTSETTINGS groups (`entmod` on a
    /// LAYOUT object, the IAcadLayout plot properties).
    fn set_layout_plot(&mut self, _layout: &str, _groups: &[(i16, DxfValue)]) -> Result<(), String> {
        Err("this host does not change page setups".into())
    }
    fn layout_names(&self) -> Vec<String> {
        Vec::new()
    }
    /// The paper sizes the plot device `device` offers, as canonical media
    /// names (`vla-GetCanonicalMediaNames`).
    fn plot_media_names(&self, _device: &str) -> Result<Vec<String>, String> {
        Err("this host does not list plot media".into())
    }

    /// Glyph-accurate local bounding box `((min_x, min_y, 0), (max_x, max_y, 0))`
    /// for `(textbox elist)`. Returns `None` when the host does not provide
    /// font-based text measurement (callers fall back to the width heuristic).
    fn text_box(&self, _records: &[(i16, DxfValue)]) -> Option<([f64; 3], [f64; 3])> {
        None
    }

    fn ent_get(&self, handle: u64, app_list: Option<&[String]>) -> Result<Vec<(i16, DxfValue)>, String>;
    fn ent_mod(&mut self, elist: &[(i16, DxfValue)]) -> Result<(), String>;
    fn ent_make(&mut self, elist: &[(i16, DxfValue)]) -> Result<u64, String>;
    /// Name of the block the last `ent_make` of an ENDBLK defined (`entmake` returns it, as in AutoLISP).
    fn take_made_block_name(&mut self) -> Option<String> {
        None
    }
    fn ent_del(&mut self, handle: u64) -> Result<(), String>;
    fn ent_next(&self, handle: Option<u64>) -> Option<u64>;
    fn ent_last(&self) -> Option<u64>;

    fn ss_get(
        &mut self,
        mode: &str,
        points: Option<&[[f64; 3]]>,
        filter: Option<&[(i16, DxfValue)]>,
    ) -> Result<Option<u64>, String>;
    fn ss_length(&self, ss_handle: u64) -> usize;
    fn ss_name(&self, ss_handle: u64, index: usize) -> Option<u64>;
    fn ss_add(&mut self, ename: u64, ss_handle: Option<u64>) -> Result<u64, String>;
    fn ss_del(&mut self, ename: u64, ss_handle: u64) -> Result<(), String>;
    fn ss_memb(&self, ename: u64, ss_handle: u64) -> bool;

    fn get_point(&mut self, base_pt: Option<[f64; 3]>, prompt: &str) -> Result<Option<[f64; 3]>, String>;
    fn get_dist(&mut self, base_pt: Option<[f64; 3]>, prompt: &str) -> Result<Option<f64>, String>;
    fn get_string(&mut self, has_spaces: bool, prompt: &str) -> Result<Option<String>, String>;
    fn get_int(&mut self, prompt: &str) -> Result<Option<i64>, String>;
    fn get_real(&mut self, prompt: &str) -> Result<Option<f64>, String>;
    fn get_kword(&mut self, prompt: &str) -> Result<Option<String>, String>;
    fn init_get(&mut self, bits: i32, keywords: &str);

    fn get_point_ex(
        &mut self,
        base_pt: Option<[f64; 3]>,
        prompt: &str,
    ) -> Result<GetInput<[f64; 3]>, String> {
        Ok(match self.get_point(base_pt, prompt)? {
            Some(pt) => GetInput::Value(pt),
            None => GetInput::None,
        })
    }

    fn get_corner_ex(
        &mut self,
        base_pt: [f64; 3],
        prompt: &str,
    ) -> Result<GetInput<[f64; 3]>, String> {
        self.get_point_ex(Some(base_pt), prompt)
    }

    fn get_dist_ex(
        &mut self,
        base_pt: Option<[f64; 3]>,
        prompt: &str,
    ) -> Result<GetInput<f64>, String> {
        Ok(match self.get_dist(base_pt, prompt)? {
            Some(d) => GetInput::Value(d),
            None => GetInput::None,
        })
    }

    fn get_int_ex(&mut self, prompt: &str) -> Result<GetInput<i64>, String> {
        Ok(match self.get_int(prompt)? {
            Some(n) => GetInput::Value(n),
            None => GetInput::None,
        })
    }

    fn get_real_ex(&mut self, prompt: &str) -> Result<GetInput<f64>, String> {
        Ok(match self.get_real(prompt)? {
            Some(r) => GetInput::Value(r),
            None => GetInput::None,
        })
    }

    fn get_angle_ex(
        &mut self,
        base_pt: Option<[f64; 3]>,
        prompt: &str,
        orient: bool,
    ) -> Result<GetInput<f64>, String> {
        let p1 = match base_pt {
            Some(pt) => pt,
            None => match self.get_point_ex(None, prompt)? {
                GetInput::Value(pt) => pt,
                GetInput::Keyword(kw) => return Ok(GetInput::Keyword(kw)),
                GetInput::None => return Ok(GetInput::None),
            },
        };
        let p2_prompt = if base_pt.is_some() { prompt } else { "Specify second point: " };
        let p2 = match self.get_point_ex(Some(p1), p2_prompt)? {
            GetInput::Value(pt) => pt,
            GetInput::Keyword(kw) => return Ok(GetInput::Keyword(kw)),
            GetInput::None => return Ok(GetInput::None),
        };
        let raw = (p2[1] - p1[1]).atan2(p2[0] - p1[0]);
        if orient {
            return Ok(GetInput::Value(raw.rem_euclid(std::f64::consts::TAU)));
        }
        let angbase = match self.get_var("ANGBASE") {
            Ok(DxfValue::Real(r)) if r.is_finite() => r,
            Ok(DxfValue::Int(n)) => n as f64,
            _ => 0.0,
        };
        let angdir = match self.get_var("ANGDIR") {
            Ok(DxfValue::Int(n)) => n,
            Ok(DxfValue::Real(r)) => r as i64,
            _ => 0,
        };
        let ang = if angdir != 0 {
            (angbase - raw).rem_euclid(std::f64::consts::TAU)
        } else {
            (raw - angbase).rem_euclid(std::f64::consts::TAU)
        };
        Ok(GetInput::Value(ang))
    }
    /// Control whether the next command invoked via `(command ...)` should display
    /// its GUI dialog (`true`) instead of its command-line `-` version (`false`).
    fn init_dia(&mut self, _use_dialog: bool) {}

    fn get_var(&self, name: &str) -> Result<DxfValue, String>;
    fn set_var(&mut self, name: &str, val: DxfValue) -> Result<(), String>;

    fn alert(&mut self, message: &str);

    // UI Dialogs, Message Boxes & Panels
    fn msg_box(
        &mut self,
        prompt: &str,
        title: Option<&str>,
        buttons: i32,
    ) -> Result<i32, String> {
        let _ = title;
        let _ = buttons;
        self.alert(prompt);
        Ok(1) // IDOK
    }

    fn show_dialog(&mut self, _dialog_json: &str) -> Result<String, String> {
        Err("Dialogs not supported by this CAD host".to_string())
    }

    /// The RGB of colour number `index` (1-255). `None`: the host has no colour table.
    fn aci_rgb(&self, _index: u8) -> Option<[u8; 3]> {
        None
    }

    /// The colour number (1-255) nearest to `rgb`. `None`: the host has no colour table.
    fn nearest_aci(&self, _rgb: [u8; 3]) -> Option<u8> {
        None
    }

    fn show_dialog_interactive(
        &mut self,
        dialog_json: &str,
        callback: &mut dyn FnMut(&str) -> Result<String, String>,
    ) -> Result<String, String> {
        let _ = callback;
        self.show_dialog(dialog_json)
    }

    /// A dialog whose callback may use the bridge: the caller runs the loop after
    /// it has let go of the bridge. `None` when the host has only
    /// `show_dialog_interactive`.
    fn begin_dialog(&mut self, _dialog_json: &str) -> Result<Option<DialogLoop>, String> {
        Ok(None)
    }

    /// How many dialogs the host has shown so far.
    fn dialog_count(&self) -> u64 {
        0
    }

    fn register_panel(&mut self, _panel_json: &str) -> Result<bool, String> {
        Err("Dockable panels not supported by this CAD host".to_string())
    }

    fn update_panel(&mut self, _panel_id: &str, _values_json: &str) -> Result<bool, String> {
        Err("Dockable panels not supported by this CAD host".to_string())
    }

    fn toggle_panel(&mut self, _panel_id: &str, _show: Option<bool>) -> Result<bool, String> {
        Err("Dockable panels not supported by this CAD host".to_string())
    }

    fn get_panel_value(&self, _panel_id: &str, _control_id: &str) -> Option<String> {
        None
    }

    /// A civil TIN surface of the drawing; `None` for another object.
    fn surface(&self, _handle: u64) -> Option<crate::activex_surface::Surface> {
        None
    }

    // LData dictionary storage
    fn ldata_put(&mut self, _dict: &str, _key: &str, _val: &str) -> Result<(), String> {
        Ok(())
    }
    fn ldata_get(&self, _dict: &str, _key: &str) -> Option<String> {
        None
    }
    fn ldata_list(&self, _dict: &str) -> Vec<(String, String)> {
        Vec::new()
    }
    fn ldata_delete(&mut self, _dict: &str, _key: &str) -> Result<(), String> {
        Ok(())
    }

    // Entity Selection & Inspection
    fn ent_sel(&mut self, _prompt: Option<&str>) -> Result<Option<(u64, [f64; 3])>, String> {
        if let Some(h) = self.ent_last() {
            Ok(Some((h, [0.0, 0.0, 0.0])))
        } else {
            Ok(None)
        }
    }

    fn ent_sel_ex(
        &mut self,
        prompt: Option<&str>,
    ) -> Result<GetInput<(u64, [f64; 3])>, String> {
        Ok(match self.ent_sel(prompt)? {
            Some(v) => GetInput::Value(v),
            None => GetInput::None,
        })
    }

    fn nent_sel(
        &mut self,
        prompt: Option<&str>,
        pt: Option<[f64; 3]>,
    ) -> Result<Option<NentSelResult>, String> {
        let _ = pt;
        Ok(self.ent_sel(prompt)?.map(|(handle, pick_pt)| NentSelResult {
            handle,
            pick_pt,
            matrix: None,
            containers: Vec::new(),
        }))
    }

    /// Optional fast-path `osnap` implemented directly against the host document
    /// in a single read pass. Returning `None` falls back to generic `ent_next`/`ent_get`.
    fn osnap_fast(
        &self,
        _query_pt: [f64; 3],
        _mode_str: &str,
    ) -> Option<Result<Option<[f64; 3]>, String>> {
        None
    }

    /// Optional read-only query of `*ACTIVE` model-space `VPORT` lower-left / upper-right
    /// corners without mutating any `tblnext` cursor. Returning `None` falls back to default.
    fn active_vports(&self) -> Option<Vec<([f64; 2], [f64; 2])>> {
        None
    }

    // Symbol Tables (tblsearch / tblnext)
    fn tbl_search(&self, table: &str, symbol: &str) -> Option<Vec<(i16, DxfValue)>> {
        let _ = table;
        let _ = symbol;
        None
    }

    /// Loads linetype `name` from the `.lin` file `file` (`vla-load`).
    fn load_linetype(&mut self, name: &str, file: &str) -> Result<(), String> {
        let _ = (name, file);
        Err("loading linetypes is not supported by this host".into())
    }

    fn tbl_search_setnext(&mut self, table: &str, symbol: &str, set_next: bool) -> Option<Vec<(i16, DxfValue)>> {
        let _ = set_next;
        self.tbl_search(table, symbol)
    }

    fn tbl_next(&mut self, table: &str, rewind: bool) -> Option<Vec<(i16, DxfValue)>> {
        let _ = table;
        let _ = rewind;
        None
    }

    // Transaction & Undo Marks
    fn start_undo_mark(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn end_undo_mark(&mut self) -> Result<(), String> {
        Ok(())
    }

    // Pickfirst selection synchronization (sssetfirst / ssgetfirst)
    fn ss_set_first(&mut self, _handles: &[u64]) -> Result<(), String> {
        Ok(())
    }

    fn ss_get_first(&mut self) -> Result<Option<u64>, String> {
        Ok(None)
    }

    // Document & symbol-table metadata/mutations for ActiveX
    fn document_name(&self) -> String {
        "Drawing1.dwg".to_string()
    }

    /// Name of the block definition an INSERT was made from. A dynamic block with changed
    /// values points to an anonymous copy; this is the name of the original.
    fn effective_block_name(&self, _insert: u64) -> Option<String> {
        None
    }

    fn document_full_name(&self) -> String {
        String::new()
    }

    fn add_layer_entry(&mut self, _name: &str) -> Result<(), String> {
        Ok(())
    }

    fn modify_layer_entry(
        &mut self,
        _name: &str,
        _color: Option<i16>,
        _frozen: Option<bool>,
        _locked: Option<bool>,
        _off: Option<bool>,
    ) -> Result<(), String> {
        Ok(())
    }

    fn layer_props(&self, _name: &str) -> Option<LayerProps> {
        None
    }

    fn set_layer_props(&mut self, _name: &str, _props: LayerProps) -> Result<(), String> {
        Err("these layer properties are not available in this host".into())
    }

    fn rename_layer(&mut self, _from: &str, _to: &str) -> Result<(), String> {
        Err("layers cannot be renamed in this host".into())
    }

    fn rename_layout(&mut self, _from: &str, _to: &str) -> Result<(), String> {
        Err("layouts cannot be renamed in this host".into())
    }

    /// Put the paper-space layouts in this order; `names` lists each of them once.
    fn set_layout_order(&mut self, _names: &[String]) -> Result<(), String> {
        Err("layout tabs cannot be reordered in this host".into())
    }

    /// Add an empty paper-space layout called `name`, as the last tab.
    fn add_layout(&mut self, _name: &str) -> Result<(), String> {
        Err("layouts cannot be added in this host".into())
    }

    /// Name of the block that holds the entities of a layout (`Model` too).
    fn layout_block_name(&self, _layout: &str) -> Option<String> {
        None
    }

    /// Give paper-space layout `to` the sheet size, rotation and plot scale of `from`.
    fn copy_page_setup(&mut self, _from: &str, _to: &str) -> Result<(), String> {
        Err("page setups cannot be copied in this host".into())
    }

    /// Copy an entity, with what it owns (attributes), into the layout whose block is called
    /// `block`; returns the copy.
    fn copy_entity_to_layout_block(&mut self, _handle: u64, _block: &str) -> Result<u64, String> {
        Err("entities cannot be copied to another layout in this host".into())
    }

    /// Copy an entity into a non-layout block definition; returns the copy's handle.
    fn copy_entity_to_block(&mut self, _handle: u64, _block: &str) -> Result<u64, String> {
        Err("entities cannot be copied into a block definition in this host".into())
    }

    /// The names of the drawing's named groups.
    fn group_names(&self) -> Vec<String> {
        Vec::new()
    }

    /// The entities of group `name`, in order; `None` when there is no such group.
    fn group_members(&self, _name: &str) -> Option<Vec<u64>> {
        None
    }

    /// Add an empty named group.
    fn add_group(&mut self, _name: &str) -> Result<(), String> {
        Err("groups cannot be added in this host".into())
    }

    /// Append these entities to group `name`; those already in it stay once.
    fn append_to_group(&mut self, _name: &str, _handles: &[u64]) -> Result<(), String> {
        Err("groups cannot be changed in this host".into())
    }

    /// Take these entities out of group `name`.
    fn remove_from_group(&mut self, _name: &str, _handles: &[u64]) -> Result<(), String> {
        Err("groups cannot be changed in this host".into())
    }

    /// Delete group `name`; its entities stay.
    fn delete_group(&mut self, _name: &str) -> Result<(), String> {
        Err("groups cannot be changed in this host".into())
    }

    /// Save the drawing to `path`, which then is its file.
    fn save_document_as(&mut self, _path: &str) -> Result<(), String> {
        Err("the drawing cannot be saved from LISP in this host".into())
    }

    // Transient graphics & low-level input (redraw / grdraw / grvecs / grread)
    fn redraw(&mut self, _ename: Option<u64>, _mode: Option<i32>) -> Result<(), String> {
        Ok(())
    }

    fn gr_draw(&mut self, _from: [f64; 3], _to: [f64; 3], _color: i32, _highlight: i32) -> Result<(), String> {
        Ok(())
    }

    fn gr_read(&mut self, _track: bool, _all_keys: i32, _cur_type: i32) -> Result<Option<GrReadEvent>, String> {
        Ok(None)
    }

    // File picker dialog (getfiled)
    fn get_filed(
        &mut self,
        _title: &str,
        _default: &str,
        _ext: &str,
        _flags: i32,
    ) -> Result<Option<String>, String> {
        Ok(None)
    }

    // Cross-platform emulated registry (vl-registry-read / write / delete / descendents)
    fn registry_read(&self, _key: &str, _val_name: Option<&str>) -> Option<DxfValue> {
        None
    }

    fn registry_write(
        &mut self,
        _key: &str,
        _val_name: Option<&str>,
        _val_data: Option<DxfValue>,
    ) -> Result<(), String> {
        Ok(())
    }

    fn registry_delete(&mut self, _key: &str, _val_name: Option<&str>) -> bool {
        false
    }

    fn registry_descendents(&self, _key: &str, _list_values: bool) -> Option<Vec<String>> {
        None
    }

    // Symbol-table objects & dictionaries (tblobjname / namedobjdict / dict*)
    fn tbl_obj_name(&mut self, _table: &str, _symbol: &str) -> Option<u64> {
        None
    }

    fn named_obj_dict(&self) -> u64 {
        crate::activex::DICT_ROOT_HANDLE
    }

    fn dict_search(
        &mut self,
        _dict_handle: u64,
        _key: &str,
        _set_next: bool,
    ) -> Option<Vec<(i16, DxfValue)>> {
        None
    }

    fn dict_add(
        &mut self,
        _dict_handle: u64,
        _key: &str,
        _new_obj: u64,
    ) -> Result<Option<u64>, String> {
        Err("Dictionaries not supported by this CAD host".to_string())
    }

    fn dict_next(
        &mut self,
        _dict_handle: u64,
        _rewind: bool,
    ) -> Option<Vec<(i16, DxfValue)>> {
        None
    }

    fn dict_remove(&mut self, _dict_handle: u64, _key: &str) -> Option<u64> {
        None
    }

    fn dict_rename(
        &mut self,
        _dict_handle: u64,
        _old_key: &str,
        _new_key: &str,
    ) -> Option<String> {
        None
    }
}
