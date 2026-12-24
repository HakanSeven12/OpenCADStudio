//! Command-line forms of the Block Definition tools: -BLOCK, -WBLOCK,
//! -BEDIT and ATTSYNC, with the reference's prompts and messages, and the
//! choices the Block Definition / Write Block dialogs remember.

use document::{Document, Handle};
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::scene::BlockObjectMode;
use crate::command::result::DocumentEdit;

// ── Remembered dialog choices ─────────────────────────────────────────────

/// What the Block Definition and Write Block dialogs remember between
/// uses (and the profile keeps): the on-screen switches, the object
/// conversion, Allow exploding and Open in block editor. -BLOCK and -WBLOCK
/// start from the same conversion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockDefaults {
    pub base_on_screen: bool,
    pub objects_on_screen: bool,
    pub mode: BlockObjectMode,
    pub allow_exploding: bool,
    pub open_in_editor: bool,
    pub wblock_mode: BlockObjectMode,
}

ocs_base::per_thread! {

    static DEFAULTS: std::sync::Mutex<BlockDefaults> = std::sync::Mutex::new(BlockDefaults {
    base_on_screen: false,
    objects_on_screen: false,
    mode: BlockObjectMode::Convert,
    allow_exploding: true,
    open_in_editor: false,
    wblock_mode: BlockObjectMode::Retain,
});

}

pub fn defaults() -> std::sync::MutexGuard<'static, BlockDefaults> {
    DEFAULTS.with(|value| *value).lock().unwrap_or_else(|e| e.into_inner())
}

/// The settings code of a conversion (0 Retain, 1 Convert, 2 Delete).
pub fn mode_code(mode: BlockObjectMode) -> u8 {
    match mode {
        BlockObjectMode::Retain => 0,
        BlockObjectMode::Convert => 1,
        BlockObjectMode::Delete => 2,
    }
}

pub fn mode_from_code(code: u8) -> BlockObjectMode {
    match code {
        0 => BlockObjectMode::Retain,
        2 => BlockObjectMode::Delete,
        _ => BlockObjectMode::Convert,
    }
}

fn mode_name(mode: BlockObjectMode) -> &'static str {
    match mode {
        BlockObjectMode::Retain => "Retain",
        BlockObjectMode::Convert => "Convert",
        BlockObjectMode::Delete => "Delete",
    }
}

/// The live mode as a prompt default reads it — lower case, "convert to block".
fn mode_default_name(mode: BlockObjectMode) -> &'static str {
    match mode {
        BlockObjectMode::Retain => "retain",
        BlockObjectMode::Convert => "convert to block",
        BlockObjectMode::Delete => "delete",
    }
}

/// The `Mode` keyword's prompt, shared by -BLOCK and -WBLOCK.
fn mode_prompt(mode: BlockObjectMode) -> String {
    format!(
        "Choose mode for selected object conversion [Convert to block Retain Delete] <{}>:",
        mode_default_name(mode)
    )
}

/// `Current settings: Object conversion=…`, printed as -BLOCK and -WBLOCK start.
pub fn current_settings_line(mode: BlockObjectMode) -> String {
    format!("Current settings: Object conversion={}", mode_name(mode))
}

// ── Block table listing (`?`) ─────────────────────────────────────────────

/// The block names of a drawing as the `?` listing sorts and counts them.
#[derive(Clone, Debug, Default)]
pub struct BlockTable {
    /// (name, kind) for every block but the model and paper spaces.
    pub entries: Vec<(String, BlockKind)>,
    /// Names of the blocks that hold attribute definitions.
    pub attributed: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    User,
    External,
    Dependent,
    Unnamed,
}

impl BlockTable {
    pub fn of(doc: &Document) -> Self {
        let mut entries = Vec::new();
        let mut attributed = Vec::new();
        for br in doc.block_records.iter() {
            let upper = br.name.to_ascii_uppercase();
            if upper == "*MODEL_SPACE" || upper.starts_with("*PAPER_SPACE") {
                continue;
            }
            let kind = if br.flags.is_xref || br.flags.is_xref_overlay {
                BlockKind::External
            } else if br.name.contains('|') {
                BlockKind::Dependent
            } else if br.name.starts_with('*') || br.flags.anonymous {
                BlockKind::Unnamed
            } else {
                BlockKind::User
            };
            if kind == BlockKind::User
                && br.entity_handles.iter().any(|h| {
                    matches!(
                        doc.get_entity(*h),
                        Some(document::EntityType::AttributeDefinition(_))
                    )
                })
            {
                attributed.push(br.name.clone());
            }
            entries.push((br.name.clone(), kind));
        }
        entries.sort_by(|a, b| sort_key(&a.0).cmp(&sort_key(&b.0)));
        attributed.sort_by_key(|a| sort_key(a));
        Self {
            entries,
            attributed,
        }
    }

    pub fn user_names(&self) -> impl Iterator<Item = &str> {
        self.entries
            .iter()
            .filter(|(_, kind)| *kind == BlockKind::User)
            .map(|(name, _)| name.as_str())
    }

    /// The user block named `name`, in its stored case.
    pub fn find_user(&self, name: &str) -> Option<String> {
        self.user_names()
            .find(|n| n.eq_ignore_ascii_case(name))
            .map(str::to_string)
    }

    /// `Defined blocks.`, the matching names, and the four counts of the
    /// blocks the pattern matched.
    pub fn listing(&self, pattern: &str) -> String {
        let pattern = if pattern.trim().is_empty() {
            "*"
        } else {
            pattern.trim()
        };
        let matches = |name: &str| {
            pattern
                .split(',')
                .any(|p| crate::io::xref_model::wildcard_match(name, p.trim()))
        };
        let mut out = String::from("Defined blocks.");
        let mut counts = [0usize; 4];
        for (name, kind) in &self.entries {
            if !matches(name) {
                continue;
            }
            match kind {
                BlockKind::User => {
                    out.push_str(&format!("\n  \"{name}\""));
                    counts[0] += 1;
                }
                BlockKind::External => counts[1] += 1,
                BlockKind::Dependent => counts[2] += 1,
                BlockKind::Unnamed => counts[3] += 1,
            }
        }
        out.push_str(&format!(
            "\nUser     External     Dependent   Unnamed\nBlocks   References   Blocks      Blocks\n{:>5}{:>10}{:>12}{:>12}",
            counts[0], counts[1], counts[2], counts[3]
        ));
        out
    }
}

/// Punctuation sorts before digits and letters; letters ignore case.
fn sort_key(name: &str) -> Vec<(u8, char)> {
    name.chars()
        .map(|c| {
            let lower = c.to_lowercase().next().unwrap_or(c);
            let rank = if c.is_alphanumeric() { 1 } else { 0 };
            (rank, lower)
        })
        .collect()
}

pub(super) fn yes_no(text: &str, default: bool) -> Option<bool> {
    match text.trim().to_ascii_uppercase().as_str() {
        "" => Some(default),
        "Y" | "YES" => Some(true),
        "N" | "NO" => Some(false),
        _ => None,
    }
}

/// A block name -BLOCK accepts.
fn valid_block_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('*')
        && invalid_block_name_char(name).is_none()
        && name.chars().count() <= 255
}

// ── -BLOCK ────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum BlockStep {
    Name,
    ListPattern,
    Redefine,
    Base,
    Annotative,
    Orient,
    Mode,
    Objects,
}

/// -BLOCK: `Enter block name or [?]:` → (redefine?) →
/// `Specify insertion base point or [Annotative/mOde]:` → `Select objects:`.
/// A preselection is taken as the objects; an empty selection defines an
/// empty block.
pub struct DashBlockCommand {
    step: BlockStep,
    table: BlockTable,
    ucs: crate::entities::ucs_xform::UcsXform,
    name: String,
    redefine: bool,
    mode: BlockObjectMode,
    annotative: bool,
    match_orientation: bool,
    base: DVec3,
    preselected: Vec<Handle>,
    handles: Vec<Handle>,
    /// The drawing's insertion units, given to the definition.
    units: i16,
}

impl DashBlockCommand {
    pub fn new(
        table: BlockTable,
        ucs: crate::entities::ucs_xform::UcsXform,
        preselected: Vec<Handle>,
        units: i16,
    ) -> Self {
        Self {
            units,
            step: BlockStep::Name,
            table,
            ucs,
            name: String::new(),
            redefine: false,
            mode: defaults().mode,
            annotative: false,
            match_orientation: false,
            base: DVec3::ZERO,
            preselected,
            handles: Vec::new(),
        }
    }

    pub fn settings_line(&self) -> String {
        current_settings_line(self.mode)
    }

    fn create(&self, handles: Vec<Handle>) -> CmdResult {
        CmdResult::Edit(DocumentEdit::CreateBlockWithOptions {
            options: Box::new(crate::scene::CreateBlockOptions {
                name: self.name.clone(),
                handles,
                base_point: self.base,
                world_to_block: self.ucs.to_ucs_transform_at(self.base),
                block_to_world: self.ucs.to_wcs_transform_at(self.base),
                mode: self.mode,
                annotative: self.annotative,
                match_orientation: self.match_orientation,
                scale_uniformly: self.annotative,
                allow_exploding: true,
                unit: self.units,
                description: String::new(),
                hyperlink_url: String::new(),
                hyperlink_desc: String::new(),
                redefine: self.redefine,
            }),
        })
    }

    fn after_base(&mut self) -> CmdResult {
        if self.preselected.is_empty() {
            self.step = BlockStep::Objects;
            CmdResult::NeedPoint
        } else {
            let handles = self.preselected.clone();
            self.create(handles)
        }
    }
}

impl CadCommand for DashBlockCommand {
    fn name(&self) -> &'static str {
        "-BLOCK"
    }

    fn prompt(&self) -> String {
        match self.step {
            BlockStep::Name => "Enter block name or [?]:".to_string(),
            BlockStep::ListPattern => "Enter block(s) to list <*>:".to_string(),
            BlockStep::Redefine => format!(
                "Block \"{}\" already exists. Redefine it? [Yes/No] <N>:",
                self.name
            ),
            BlockStep::Base => "Specify insertion base point or [Annotative/mOde]:".to_string(),
            BlockStep::Annotative => "Create annotative block [Yes/No] <Y>:".to_string(),
            BlockStep::Orient => {
                "Orient relative to sheet in paper space viewports [Yes/No] <N>:".to_string()
            }
            BlockStep::Mode => mode_prompt(self.mode),
            BlockStep::Objects => "Select objects:".to_string(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        let opts: &[(&str, &str)] = match self.step {
            BlockStep::Name => &[("?", "?")],
            BlockStep::Redefine | BlockStep::Annotative | BlockStep::Orient => {
                &[("Yes", "Y"), ("No", "N")]
            }
            BlockStep::Base => &[("Annotative", "A"), ("mOde", "O")],
            BlockStep::Mode => &[("Convert to block", "C"), ("Retain", "R"), ("Delete", "D")],
            _ => &[],
        };
        opts.iter().map(|(l, k)| CmdOption::new(l, k)).collect()
    }

    fn wants_text_input(&self) -> bool {
        !matches!(self.step, BlockStep::Objects)
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            BlockStep::Name | BlockStep::ListPattern => InputKind::FreeText,
            BlockStep::Base => InputKind::Point,
            BlockStep::Objects => InputKind::Point,
            _ => InputKind::SingleToken,
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, BlockStep::Base)
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let t = text.trim();
        let up = t.to_ascii_uppercase();
        Some(match self.step {
            BlockStep::Name => {
                if t == "?" {
                    self.step = BlockStep::ListPattern;
                    return Some(CmdResult::NeedPoint);
                }
                if !valid_block_name(t) {
                    return Some(CmdResult::ReportError("Invalid block name.".to_string()));
                }
                match self.table.find_user(t) {
                    Some(existing) => {
                        self.name = existing;
                        self.step = BlockStep::Redefine;
                    }
                    None => {
                        self.name = t.to_string();
                        self.step = BlockStep::Base;
                    }
                }
                CmdResult::NeedPoint
            }
            BlockStep::ListPattern => CmdResult::Measurement(self.table.listing(t)),
            BlockStep::Redefine => match yes_no(t, false) {
                Some(true) => {
                    self.redefine = true;
                    self.step = BlockStep::Base;
                    CmdResult::NeedPoint
                }
                Some(false) => CmdResult::Measurement(String::new()),
                None => CmdResult::ReportError("Invalid option keyword.".to_string()),
            },
            BlockStep::Base => match up.as_str() {
                "A" | "ANNOTATIVE" => {
                    self.step = BlockStep::Annotative;
                    CmdResult::NeedPoint
                }
                "O" | "MODE" => {
                    self.step = BlockStep::Mode;
                    CmdResult::NeedPoint
                }
                _ => CmdResult::ReportError("Point or option keyword required.".to_string()),
            },
            BlockStep::Annotative => match yes_no(t, true) {
                Some(true) => {
                    self.annotative = true;
                    self.step = BlockStep::Orient;
                    CmdResult::NeedPoint
                }
                Some(false) => {
                    self.annotative = false;
                    self.match_orientation = false;
                    self.step = BlockStep::Base;
                    CmdResult::NeedPoint
                }
                None => CmdResult::ReportError("Invalid option keyword.".to_string()),
            },
            BlockStep::Orient => match yes_no(t, false) {
                Some(orient) => {
                    self.match_orientation = orient;
                    self.step = BlockStep::Base;
                    CmdResult::NeedPoint
                }
                None => CmdResult::ReportError("Invalid option keyword.".to_string()),
            },
            BlockStep::Mode => {
                let mode = match up.as_str() {
                    "" => Some(self.mode),
                    "C" | "CONVERT" => Some(BlockObjectMode::Convert),
                    "R" | "RETAIN" => Some(BlockObjectMode::Retain),
                    "D" | "DELETE" => Some(BlockObjectMode::Delete),
                    _ => None,
                };
                match mode {
                    Some(mode) => {
                        self.mode = mode;
                        self.step = BlockStep::Base;
                        CmdResult::NeedPoint
                    }
                    None => CmdResult::ReportError("Invalid option keyword.".to_string()),
                }
            }
            BlockStep::Objects => return None,
        })
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            BlockStep::Base => {
                self.base = pt;
                self.after_base()
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            BlockStep::Name => CmdResult::ReportError("Invalid block name.".to_string()),
            BlockStep::ListPattern => CmdResult::Measurement(self.table.listing("*")),
            BlockStep::Redefine => CmdResult::Measurement(String::new()),
            // No base point given: 0,0,0.
            BlockStep::Base => self.after_base(),
            BlockStep::Annotative | BlockStep::Orient | BlockStep::Mode => {
                self.on_text_input("").unwrap_or(CmdResult::NeedPoint)
            }
            BlockStep::Objects => {
                let handles = std::mem::take(&mut self.handles);
                self.create(handles)
            }
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for DashBlockCommand {
    fn is_selection_gathering(&self) -> bool {
        matches!(self.step, BlockStep::Objects)
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        self.handles = handles;
        CmdResult::NeedPoint
    }
}

// ── -WBLOCK ───────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum WblockStep {
    File,
    Replace,
    Source,
    Base,
    Mode,
    Objects,
}

/// What -WBLOCK writes.
#[derive(Clone, Debug, PartialEq)]
pub enum WblockSource {
    /// An existing block definition.
    Block(String),
    /// The whole drawing.
    Drawing,
    /// Objects with a base point (the conversion applied after writing).
    Objects {
        handles: Vec<Handle>,
        base: DVec3,
        mode: BlockObjectMode,
    },
}

/// -WBLOCK: `Enter name of output file:` → (replace?) →
/// `Enter name of existing block or [= (block=output file)/* (whole drawing)]
/// <define new drawing>:`
/// → `Specify insertion base point or [mOde]:` → `Select objects:`.
pub struct DashWblockCommand {
    step: WblockStep,
    table: BlockTable,
    path: String,
    extension: &'static str,
    mode: BlockObjectMode,
    base: DVec3,
    preselected: Vec<Handle>,
    handles: Vec<Handle>,
}

impl DashWblockCommand {
    pub fn new(table: BlockTable, preselected: Vec<Handle>) -> Self {
        Self {
            step: WblockStep::File,
            table,
            path: String::new(),
            extension: "dwg",
            mode: defaults().wblock_mode,
            base: DVec3::ZERO,
            preselected,
            handles: Vec::new(),
        }
    }

    /// The type of an output file that is named without an extension.
    pub fn with_extension(self, extension: &'static str) -> Self {
        Self { extension, ..self }
    }

    pub fn settings_line(&self) -> String {
        current_settings_line(self.mode)
    }

    fn finish(&self, source: WblockSource) -> CmdResult {
        CmdResult::Dispatch(format!(
            "_WBLOCKWRITE {}",
            serde_json::json!({
                "path": self.path,
                "source": match &source {
                    WblockSource::Block(name) => serde_json::json!({"block": name}),
                    WblockSource::Drawing => serde_json::json!({"drawing": true}),
                    WblockSource::Objects { handles, base, mode } => serde_json::json!({
                        "handles": handles.iter().map(|h| h.value()).collect::<Vec<_>>(),
                        "base": [base.x, base.y, base.z],
                        "mode": mode_code(*mode),
                    }),
                }
            })
        ))
    }

    fn after_base(&mut self) -> CmdResult {
        if self.preselected.is_empty() {
            self.step = WblockStep::Objects;
            CmdResult::NeedPoint
        } else {
            self.finish(WblockSource::Objects {
                handles: self.preselected.clone(),
                base: self.base,
                mode: self.mode,
            })
        }
    }

    fn file_name_block(&self) -> String {
        std::path::Path::new(&self.path)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default()
    }
}

/// The output path -WBLOCK writes: `extension` is added when none is given.
fn wblock_output_path(text: &str, extension: &str) -> String {
    let path = text.trim().trim_matches('"').to_string();
    if ocs_save::is_drawing_path(std::path::Path::new(&path)) {
        path
    } else {
        format!("{path}.{extension}")
    }
}

impl CadCommand for DashWblockCommand {
    fn name(&self) -> &'static str {
        "-WBLOCK"
    }

    fn prompt(&self) -> String {
        match self.step {
            WblockStep::File => "Enter name of output file:".to_string(),
            WblockStep::Replace => format!(
                "{} already exists, do you want to replace it? [Yes/No] <N>:",
                self.path.replace('/', "\\")
            ),
            WblockStep::Source => "Enter name of existing block or\n[= (block=output file)/* (whole drawing)] <define new drawing>:".to_string(),
            WblockStep::Base => "Specify insertion base point or [mOde]:".to_string(),
            WblockStep::Mode => mode_prompt(self.mode),
            WblockStep::Objects => "Select objects:".to_string(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        let opts: &[(&str, &str)] = match self.step {
            WblockStep::Replace => &[("Yes", "Y"), ("No", "N")],
            WblockStep::Source => &[("=", "="), ("*", "*")],
            WblockStep::Base => &[("mOde", "O")],
            WblockStep::Mode => &[("Convert to block", "C"), ("Retain", "R"), ("Delete", "D")],
            _ => &[],
        };
        opts.iter().map(|(l, k)| CmdOption::new(l, k)).collect()
    }

    fn wants_text_input(&self) -> bool {
        !matches!(self.step, WblockStep::Objects)
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            WblockStep::File | WblockStep::Source => InputKind::FreeText,
            WblockStep::Base | WblockStep::Objects => InputKind::Point,
            _ => InputKind::SingleToken,
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, WblockStep::Base)
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let t = text.trim();
        let up = t.to_ascii_uppercase();
        Some(match self.step {
            WblockStep::File => {
                if t.is_empty() {
                    return Some(CmdResult::Cancel);
                }
                self.path = wblock_output_path(t, self.extension);
                self.step = if std::path::Path::new(&self.path).exists() {
                    WblockStep::Replace
                } else {
                    WblockStep::Source
                };
                CmdResult::NeedPoint
            }
            WblockStep::Replace => match yes_no(t, false) {
                Some(true) => {
                    self.step = WblockStep::Source;
                    CmdResult::NeedPoint
                }
                Some(false) => CmdResult::Measurement(String::new()),
                None => CmdResult::ReportError("Invalid option keyword.".to_string()),
            },
            WblockStep::Source => match t {
                "" => {
                    self.step = WblockStep::Base;
                    CmdResult::NeedPoint
                }
                "*" => self.finish(WblockSource::Drawing),
                "=" => {
                    let name = self.file_name_block();
                    match self.table.find_user(&name) {
                        Some(block) => self.finish(WblockSource::Block(block)),
                        None => CmdResult::ReportError(format!("Block \"{name}\" not found.")),
                    }
                }
                name => match self.table.find_user(name) {
                    Some(block) => self.finish(WblockSource::Block(block)),
                    None => CmdResult::ReportError(format!("Block \"{name}\" not found.")),
                },
            },
            WblockStep::Base => match up.as_str() {
                "O" | "MODE" => {
                    self.step = WblockStep::Mode;
                    CmdResult::NeedPoint
                }
                _ => CmdResult::ReportError("Point or option keyword required.".to_string()),
            },
            WblockStep::Mode => {
                let mode = match up.as_str() {
                    "" => Some(self.mode),
                    "C" | "CONVERT" => Some(BlockObjectMode::Convert),
                    "R" | "RETAIN" => Some(BlockObjectMode::Retain),
                    "D" | "DELETE" => Some(BlockObjectMode::Delete),
                    _ => None,
                };
                match mode {
                    Some(mode) => {
                        self.mode = mode;
                        self.step = WblockStep::Base;
                        CmdResult::NeedPoint
                    }
                    None => CmdResult::ReportError("Invalid option keyword.".to_string()),
                }
            }
            WblockStep::Objects => return None,
        })
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.step == WblockStep::Base {
            self.base = pt;
            return self.after_base();
        }
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            WblockStep::File => CmdResult::Cancel,
            WblockStep::Replace | WblockStep::Source | WblockStep::Mode => {
                self.on_text_input("").unwrap_or(CmdResult::NeedPoint)
            }
            WblockStep::Base => {
                CmdResult::ReportError("Point or option keyword required.".to_string())
            }
            WblockStep::Objects => {
                let handles = std::mem::take(&mut self.handles);
                if handles.is_empty() {
                    return CmdResult::Cancel;
                }
                self.finish(WblockSource::Objects {
                    handles,
                    base: self.base,
                    mode: self.mode,
                })
            }
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for DashWblockCommand {
    fn is_selection_gathering(&self) -> bool {
        matches!(self.step, WblockStep::Objects)
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        self.handles = handles;
        CmdResult::NeedPoint
    }
}

// ── -BEDIT ────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum BeditStep {
    Name,
    ListPattern,
}

/// -BEDIT: `Enter block name or [?]:` opens the block editor on that
/// definition, or on a new empty one for a new name.
pub struct DashBeditCommand {
    step: BeditStep,
    table: BlockTable,
}

impl DashBeditCommand {
    pub fn new(table: BlockTable) -> Self {
        Self {
            step: BeditStep::Name,
            table,
        }
    }
}

impl DashBeditCommand {
    /// The user blocks matching `pattern`, one per line, or
    /// `No blocks found.`
    fn names(&self, pattern: &str) -> String {
        let pattern = if pattern.trim().is_empty() {
            "*"
        } else {
            pattern.trim()
        };
        let lines: Vec<String> = self
            .table
            .user_names()
            .filter(|name| {
                pattern
                    .split(',')
                    .any(|p| crate::io::xref_model::wildcard_match(name, p.trim()))
            })
            .map(|name| format!(" {name}"))
            .collect();
        if lines.is_empty() {
            "No blocks found.".to_string()
        } else {
            lines.join(
                "
",
            )
        }
    }
}

impl CadCommand for DashBeditCommand {
    fn name(&self) -> &'static str {
        "-BEDIT"
    }

    fn prompt(&self) -> String {
        match self.step {
            BeditStep::Name => "Enter block name or [?]:".to_string(),
            BeditStep::ListPattern => "Enter block(s) to list <*>:".to_string(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            BeditStep::Name => vec![CmdOption::new("?", "?")],
            BeditStep::ListPattern => Vec::new(),
        }
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn input_kind(&self) -> InputKind {
        InputKind::FreeText
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let t = text.trim();
        Some(match self.step {
            BeditStep::Name => {
                if t == "?" {
                    self.step = BeditStep::ListPattern;
                    return Some(CmdResult::NeedPoint);
                }
                if !valid_block_name(t) {
                    return Some(CmdResult::ReportError("Invalid block name.".to_string()));
                }
                let name = self.table.find_user(t).unwrap_or_else(|| t.to_string());
                CmdResult::Dispatch(format!("BEDIT_NEW:{name}"))
            }
            BeditStep::ListPattern => {
                self.step = BeditStep::Name;
                CmdResult::ReportMeasurement(self.names(t))
            }
        })
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            BeditStep::Name => CmdResult::Cancel,
            BeditStep::ListPattern => {
                self.step = BeditStep::Name;
                CmdResult::ReportMeasurement(self.names("*"))
            }
        }
    }
}

// ── ATTSYNC ───────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum AttsyncStep {
    Option,
    Name,
    Pick,
    Confirm,
}

/// ATTSYNC: `Enter an option [?/Name/Select] <Select>:`; Name asks
/// `Enter name of block to sync or [?]:`, Select picks a reference and asks
/// `ATTSYNC block NAME? [Yes/No] <Yes>:`.
pub struct AttsyncCommand {
    step: AttsyncStep,
    table: BlockTable,
    /// Block name of each block reference, for picks: a dynamic block's
    /// reference carries its definition's name, not its anonymous `*U` copy.
    reference_blocks: rustc_hash::FxHashMap<Handle, String>,
    picked: String,
}

impl AttsyncCommand {
    pub fn new(table: BlockTable, reference_blocks: rustc_hash::FxHashMap<Handle, String>) -> Self {
        Self {
            step: AttsyncStep::Option,
            table,
            reference_blocks,
            picked: String::new(),
        }
    }

    fn attributed_line(&self) -> String {
        format!("Attributed blocks: {}", self.table.attributed.join(", "))
    }

    /// Sync the attributed blocks `name` names; `*`, `?` and commas match
    /// several, so `*` syncs every attributed block.
    fn sync(&self, name: &str) -> CmdResult {
        let blocks: Vec<&str> = self
            .table
            .attributed
            .iter()
            .filter(|n| {
                name.split(',')
                    .any(|p| crate::io::xref_model::wildcard_match(n, p.trim()))
            })
            .map(String::as_str)
            .collect();
        if blocks.is_empty() {
            return CmdResult::Measurement(format!(
                "Block table contains no attributed block named {name}."
            ));
        }
        CmdResult::Dispatch(format!("_ATTSYNCBLOCK {}", blocks.join("\t")))
    }
}

impl CadCommand for AttsyncCommand {
    fn name(&self) -> &'static str {
        "ATTSYNC"
    }

    fn prompt(&self) -> String {
        match self.step {
            AttsyncStep::Option => "Enter an option [?/Name/Select] <Select>:".to_string(),
            AttsyncStep::Name => "Enter name of block to sync or [?]:".to_string(),
            AttsyncStep::Pick => "Select a block:".to_string(),
            AttsyncStep::Confirm => format!("ATTSYNC block {}? [Yes/No] <Yes>:", self.picked),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        let opts: &[(&str, &str)] = match self.step {
            AttsyncStep::Option => &[("?", "?"), ("Name", "N"), ("Select", "S")],
            AttsyncStep::Name => &[("?", "?")],
            AttsyncStep::Confirm => &[("Yes", "Y"), ("No", "N")],
            AttsyncStep::Pick => &[],
        };
        opts.iter().map(|(l, k)| CmdOption::new(l, k)).collect()
    }

    fn wants_text_input(&self) -> bool {
        !matches!(self.step, AttsyncStep::Pick)
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            AttsyncStep::Name => InputKind::FreeText,
            AttsyncStep::Pick => InputKind::Point,
            _ => InputKind::SingleToken,
        }
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, AttsyncStep::Pick)
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        match self.reference_blocks.get(&handle) {
            Some(name) => {
                if self
                    .table
                    .attributed
                    .iter()
                    .any(|n| n.eq_ignore_ascii_case(name))
                {
                    self.picked = name.clone();
                    self.step = AttsyncStep::Confirm;
                    CmdResult::NeedPoint
                } else {
                    CmdResult::Measurement(format!(
                        "Block table contains no attributed block named {name}."
                    ))
                }
            }
            None => CmdResult::ReportError("Error selecting entity.".to_string()),
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let t = text.trim();
        let up = t.to_ascii_uppercase();
        Some(match self.step {
            AttsyncStep::Option => match up.as_str() {
                "?" => CmdResult::ReportMeasurement(self.attributed_line()),
                "N" | "NAME" => {
                    self.step = AttsyncStep::Name;
                    CmdResult::NeedPoint
                }
                "" | "S" | "SELECT" => {
                    self.step = AttsyncStep::Pick;
                    CmdResult::NeedPoint
                }
                _ => CmdResult::ReportError("Invalid option keyword.".to_string()),
            },
            AttsyncStep::Name => {
                if t == "?" {
                    return Some(CmdResult::ReportMeasurement(self.attributed_line()));
                }
                if t.is_empty() {
                    return Some(CmdResult::Cancel);
                }
                self.sync(t)
            }
            AttsyncStep::Confirm => match yes_no(t, true) {
                Some(true) => {
                    let name = self.picked.clone();
                    self.sync(&name)
                }
                Some(false) => CmdResult::Cancel,
                None => CmdResult::ReportError("Invalid option keyword.".to_string()),
            },
            AttsyncStep::Pick => return None,
        })
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        if self.step == AttsyncStep::Pick {
            return CmdResult::ReportError("Error selecting entity.".to_string());
        }
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            AttsyncStep::Pick => CmdResult::Cancel,
            _ => self.on_text_input("").unwrap_or(CmdResult::Cancel),
        }
    }
}

// ── BLOCKREPLACE ──────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
enum BlockReplaceStep {
    Old,
    /// The block to replace is taken from a reference picked in the drawing.
    OldPick,
    New(String),
    NewPick(String),
    Purge(String, String),
}

/// BLOCKREPLACE — ask for the old block, then the new one (typed, or taken
/// from a picked reference), then whether to purge the old definition, and
/// hand them to the app, which retargets every reference and rebuilds its
/// attributes. With block references preselected, only those are replaced
/// (they may show different blocks) and the old block is not asked for.
pub struct BlockReplaceCommand {
    step: BlockReplaceStep,
    table: BlockTable,
    /// The block each reference in the drawing shows.
    reference_blocks: rustc_hash::FxHashMap<Handle, String>,
    /// The preselected references to replace; empty = every reference of
    /// the named block.
    selected: Vec<Handle>,
}

impl BlockReplaceCommand {
    pub fn new(
        table: BlockTable,
        reference_blocks: rustc_hash::FxHashMap<Handle, String>,
        preselected: &[Handle],
    ) -> Self {
        let selected: Vec<Handle> = preselected
            .iter()
            .copied()
            .filter(|handle| reference_blocks.contains_key(handle))
            .collect();
        Self {
            step: if selected.is_empty() {
                BlockReplaceStep::Old
            } else {
                BlockReplaceStep::New(String::new())
            },
            table,
            reference_blocks,
            selected,
        }
    }

    fn names(&self) -> String {
        self.table
            .entries
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn resolve(&self, name: &str) -> Option<String> {
        self.table
            .entries
            .iter()
            .find(|(block, _)| block.eq_ignore_ascii_case(name))
            .map(|(block, _)| block.clone())
    }

    fn picking(&self) -> bool {
        matches!(self.step, BlockReplaceStep::OldPick | BlockReplaceStep::NewPick(_))
    }

    /// The step after `block` was named or picked.
    fn take(&mut self, block: String) -> CmdResult {
        self.step = match &self.step {
            BlockReplaceStep::Old | BlockReplaceStep::OldPick => BlockReplaceStep::New(block),
            BlockReplaceStep::New(old) | BlockReplaceStep::NewPick(old) => BlockReplaceStep::Purge(old.clone(), block),
            BlockReplaceStep::Purge(..) => return CmdResult::NeedPoint,
        };
        CmdResult::NeedPoint
    }
}

impl CadCommand for BlockReplaceCommand {
    fn name(&self) -> &'static str {
        "BLOCKREPLACE"
    }

    fn prompt(&self) -> String {
        match &self.step {
            BlockReplaceStep::Old => "Enter name of the block to replace or [?/Pick]:".to_string(),
            BlockReplaceStep::OldPick | BlockReplaceStep::NewPick(_) => "Select a block reference:".to_string(),
            BlockReplaceStep::New(_) if !self.selected.is_empty() => format!(
                "Enter name of the block to replace the {} selected reference(s) with or [?/Pick]:",
                self.selected.len()
            ),
            BlockReplaceStep::New(old) => {
                format!("Enter name of the block to replace {old} with or [?/Pick]:")
            }
            BlockReplaceStep::Purge(..) => "Purge unreferenced items when finished? [Yes/No] <Yes>:".to_string(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            BlockReplaceStep::Old | BlockReplaceStep::New(_) => vec![CmdOption::new("?", "?"), CmdOption::new("Pick", "P")],
            BlockReplaceStep::Purge(..) => vec![CmdOption::new("Yes", "Y"), CmdOption::new("No", "N")],
            BlockReplaceStep::OldPick | BlockReplaceStep::NewPick(_) => Vec::new(),
        }
    }

    fn wants_text_input(&self) -> bool {
        !self.picking()
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            BlockReplaceStep::OldPick | BlockReplaceStep::NewPick(_) => InputKind::Point,
            BlockReplaceStep::Purge(..) => InputKind::SingleToken,
            _ => InputKind::FreeText,
        }
    }

    fn needs_entity_pick(&self) -> bool {
        self.picking()
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        match self.reference_blocks.get(&handle).cloned() {
            Some(block) => self.take(block),
            None => CmdResult::ReportError("The object is not a block reference.".to_string()),
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let name = text.trim();
        if let BlockReplaceStep::Purge(old, new) = &self.step {
            let purge = match name.to_ascii_uppercase().as_str() {
                "" | "Y" | "YES" => "Y",
                "N" | "NO" => "N",
                _ => return Some(CmdResult::ReportError("Invalid option keyword.".to_string())),
            };
            let handles: Vec<String> = self.selected.iter().map(|h| format!("{:X}", h.value())).collect();
            return Some(CmdResult::Dispatch(format!(
                "_BLOCKREPLACE_APPLY {old}\t{new}\t{purge}\t{}",
                handles.join(" ")
            )));
        }
        if self.picking() {
            return None;
        }
        if name == "?" {
            return Some(CmdResult::ReportMeasurement(format!(
                "Blocks: {}",
                self.names()
            )));
        }
        if name.is_empty() {
            return Some(CmdResult::Cancel);
        }
        let Some(block) = self.resolve(name) else {
            if matches!(name.to_ascii_uppercase().as_str(), "P" | "PICK") {
                self.step = match &self.step {
                    BlockReplaceStep::New(old) => BlockReplaceStep::NewPick(old.clone()),
                    _ => BlockReplaceStep::OldPick,
                };
                return Some(CmdResult::NeedPoint);
            }
            return Some(CmdResult::ReportError(format!(
                "Block table contains no block named {name}."
            )));
        };
        Some(self.take(block))
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        if self.picking() {
            return CmdResult::ReportError("Error selecting entity.".to_string());
        }
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.picking() {
            return CmdResult::Cancel;
        }
        self.on_text_input("").unwrap_or(CmdResult::Cancel)
    }
}

/// The first character a block name may not hold: \ < > / ? " : ; * | , = `
pub fn invalid_block_name_char(name: &str) -> Option<char> {
    name.chars().find(|&c| {
        matches!(
            c,
            '\\' | '<' | '>' | '/' | '?' | '"' | ':' | ';' | '*' | '|' | ',' | '=' | '`'
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::ucs_xform::UcsXform;

    fn plan_table() -> BlockTable {
        let mut document = Document::new();
        let mut record = document::tables::BlockRecord::new("PLAN");
        record.handle = document.allocate_handle();
        document
            .block_records
            .add(record)
            .expect("the record is added");
        BlockTable::of(&document)
    }

    #[test]
    fn dash_block_echoes_the_conversion_and_walks_name_base_point_and_mode() {
        let mut command = DashBlockCommand::new(plan_table(), UcsXform::identity(), Vec::new(), 4);
        assert_eq!(
            command.settings_line(),
            "Current settings: Object conversion=Convert"
        );
        assert_eq!(command.prompt(), "Enter block name or [?]:");

        assert!(matches!(
            command.on_text_input("PART").unwrap(),
            CmdResult::NeedPoint
        ));
        assert_eq!(
            command.prompt(),
            "Specify insertion base point or [Annotative/mOde]:"
        );

        assert!(matches!(
            command.on_text_input("O").unwrap(),
            CmdResult::NeedPoint
        ));
        assert_eq!(
            command.prompt(),
            "Choose mode for selected object conversion [Convert to block Retain Delete] <convert to block>:"
        );

        assert!(matches!(
            command.on_text_input("R").unwrap(),
            CmdResult::NeedPoint
        ));
        assert!(matches!(
            command.on_point(DVec3::new(1.0, 2.0, 0.0)),
            CmdResult::NeedPoint
        ));
        assert_eq!(command.prompt(), "Select objects:");
        let CmdResult::Edit(DocumentEdit::CreateBlockWithOptions { options }) = command.on_enter() else {
            panic!("Enter finishes the definition");
        };
        assert_eq!(options.name, "PART");
        assert_eq!(options.mode, BlockObjectMode::Retain);
        assert_eq!(options.base_point, DVec3::new(1.0, 2.0, 0.0));
        assert!(options.handles.is_empty());
    }

    /// Enter at the base point prompt takes 0,0,0.
    #[test]
    fn dash_block_without_a_base_point_uses_the_origin() {
        let mut command = DashBlockCommand::new(plan_table(), UcsXform::identity(), Vec::new(), 4);
        assert!(matches!(command.on_text_input("PART").unwrap(), CmdResult::NeedPoint));
        assert!(matches!(command.on_enter(), CmdResult::NeedPoint), "Enter is not an error");
        assert_eq!(command.prompt(), "Select objects:");
        let CmdResult::Edit(DocumentEdit::CreateBlockWithOptions { options }) = command.on_enter() else {
            panic!("Enter finishes the definition");
        };
        assert_eq!(options.base_point, DVec3::ZERO);
    }

    #[test]
    fn dash_wblock_asks_for_the_file_then_the_whole_drawing() {
        let path = std::env::temp_dir().join(format!(
            "ocs_dash_wblock_{}_{}.dwg",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::remove_file(&path).ok();
        let mut command = DashWblockCommand::new(plan_table(), Vec::new());
        assert_eq!(
            command.settings_line(),
            "Current settings: Object conversion=Retain"
        );
        assert_eq!(command.prompt(), "Enter name of output file:");
        assert!(matches!(
            command.on_text_input(&path.to_string_lossy()).unwrap(),
            CmdResult::NeedPoint
        ));
        assert_eq!(
            command.prompt(),
            "Enter name of existing block or\n[= (block=output file)/* (whole drawing)] <define new drawing>:"
        );
        let CmdResult::Dispatch(dispatch) = command.on_text_input("*").unwrap() else {
            panic!("* writes the whole drawing");
        };
        let payload = dispatch
            .strip_prefix("_WBLOCKWRITE ")
            .expect("the write request");
        let request: serde_json::Value = serde_json::from_str(payload).expect("valid JSON");
        assert_eq!(request["path"], path.to_string_lossy().as_ref());
        assert_eq!(request["source"]["drawing"], true);
    }

    #[test]
    fn dash_wblock_reaches_the_conversion_mode_from_the_base_point() {
        let path = std::env::temp_dir().join(format!(
            "ocs_dash_wblock_mode_{}_{}.dwg",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut command = DashWblockCommand::new(plan_table(), Vec::new());
        assert!(matches!(
            command.on_text_input(&path.to_string_lossy()).unwrap(),
            CmdResult::NeedPoint
        ));
        assert!(matches!(
            command.on_text_input("").unwrap(),
            CmdResult::NeedPoint
        ));
        assert_eq!(command.prompt(), "Specify insertion base point or [mOde]:");
        assert!(matches!(
            command.on_text_input("O").unwrap(),
            CmdResult::NeedPoint
        ));
        assert_eq!(
            command.prompt(),
            "Choose mode for selected object conversion [Convert to block Retain Delete] <retain>:"
        );
        assert!(matches!(
            command.on_text_input("D").unwrap(),
            CmdResult::NeedPoint
        ));
        assert!(matches!(
            command.on_text_input("O").unwrap(),
            CmdResult::NeedPoint
        ));
        assert_eq!(
            command.prompt(),
            "Choose mode for selected object conversion [Convert to block Retain Delete] <delete>:"
        );
        assert!(matches!(
            command.on_text_input("C").unwrap(),
            CmdResult::NeedPoint
        ));
        assert!(matches!(
            command.on_text_input("O").unwrap(),
            CmdResult::NeedPoint
        ));
        assert_eq!(
            command.prompt(),
            "Choose mode for selected object conversion [Convert to block Retain Delete] <convert to block>:"
        );
    }

    #[test]
    fn dash_wblock_names_the_output_block_after_the_file() {
        let dir = std::env::temp_dir().join(format!(
            "ocs_dash_wblock_eq_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let named = dir.join("PLAN");
        let mut command = DashWblockCommand::new(plan_table(), Vec::new()).with_extension("ifcx");
        assert!(matches!(
            command.on_text_input(&named.to_string_lossy()).unwrap(),
            CmdResult::NeedPoint
        ));
        let CmdResult::Dispatch(dispatch) = command.on_text_input("=").unwrap() else {
            panic!("= extracts the block named after the file");
        };
        let payload = dispatch
            .strip_prefix("_WBLOCKWRITE ")
            .expect("the write request");
        let request: serde_json::Value = serde_json::from_str(payload).expect("valid JSON");
        assert_eq!(request["source"]["block"], "PLAN");
        assert_eq!(request["path"], dir.join("PLAN.ifcx").to_string_lossy().as_ref());
    }
}
