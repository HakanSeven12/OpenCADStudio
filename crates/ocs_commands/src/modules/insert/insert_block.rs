//! Block insertion: `-INSERT` on the command line, a click on the Blocks
//! palette, and paste-as-block.
//!
//! `-INSERT` follows the reference's prompts:
//!   Enter block name or [?] <last>:
//!   Units: Feet   Conversion:    1.0000
//!   Specify insertion point or [Basepoint/Scale/X/Y/Z/Rotate/Explode/REpeat]:
//!   Enter X scale factor, specify opposite corner, or [Corner/XYZ] <1>:
//!   Enter Y scale factor <use X scale factor>:
//!   Specify rotation angle <0>:
//! A palette click asks only what its options leave open, with the shorter
//! option list `[Basepoint/Scale/X/Y/Z/Rotate]`.

use crate::t;
use document::entities::{AttributeDefinition, AttributeEntity, Entity, Insert};
use document::types::Vector3;
use document::EntityType;
use glam::DVec3;

use crate::command::{CadCommand, CmdResult, DynField, InputKind, WorkingPlane};
use crate::scene::model::wire_model::WireModel;
use crate::command::result::HostRequest;
use crate::command::result::DocumentEdit;

mod alignment;

/// The ribbon's Insert button: its face opens the Blocks palette, its arrow
/// the gallery of the drawing's blocks.
pub const GALLERY_ID: &str = "INSERT_GALLERY";

/// What the drawing knows about its blocks, for `-INSERT`'s name step.
#[derive(Clone, Default)]
pub struct BlockCatalog {
    /// Named (user) blocks, sorted.
    pub user: Vec<String>,
    /// How many anonymous (`*`) blocks the drawing holds.
    pub unnamed: usize,
    /// Each user block's `Units: …   Conversion: …` line.
    pub units: rustc_hash::FxHashMap<String, String>,
    /// The folder `-INSERT` reports as its search path.
    pub search_path: String,
    /// The drawing's own file, which `-INSERT` looks next to first.
    pub drawing: Option<std::path::PathBuf>,
    /// Native base and ordered, enabled insertion grips for each definition.
    pub insertion_points: rustc_hash::FxHashMap<String, (Vector3, Vec<Vector3>)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// `-INSERT`.
    Classic,
    /// A Blocks palette click.
    Palette,
    /// Paste-as-block: only the drop point.
    Paste,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Preset {
    Base,
    Scale,
    X,
    Y,
    Z,
    Rotate,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ask {
    Explode,
    Repeat,
    RepeatScale,
    RepeatRotate,
}

/// Which of the two attribute questions the placement is in: the values
/// themselves, then a second pass over the definitions marked Verify.
#[derive(Clone, Copy, PartialEq, Debug)]
enum AttrPhase {
    Enter,
    Verify,
}

enum Step {
    Name,
    ListPattern,
    Point,
    Preset(Preset),
    YesNo(Ask),
    ScaleX,
    Corner,
    XyzX,
    XyzY,
    XyzZ,
    ScaleY,
    Uniform,
    Rotation,
    FillAttr {
        attdefs: Vec<AttributeDefinition>,
        idx: usize,
        values: Vec<(usize, String)>,
        phase: AttrPhase,
        /// An attribute form answered every value at once, so asking for the
        /// verified ones again would repeat a question the operator just
        /// settled.
        skip_verify: bool,
    },
}

pub struct InsertBlockCommand {
    mode: Mode,
    picker: crate::modules::insert::picker::BlockPicker,
    catalog: BlockCatalog,
    default_name: String,
    step: Step,
    name: String,
    /// Block preview geometry, in block coordinates.
    preview: Vec<WireModel>,
    /// The point of the block that lands on the insertion point (Basepoint).
    base: DVec3,
    /// Scales / rotation fixed before the point (options, palette fields).
    preset_scale: [Option<f64>; 3],
    preset_rotation: Option<f64>,
    /// Palette: the scale is asked after the point, uniformly.
    ask_uniform: bool,
    explode: bool,
    repeat: bool,
    repeat_scale: bool,
    repeat_rotation: bool,
    placed: usize,
    point: Option<DVec3>,
    scale: [f64; 3],
    rotation: f64,
    pending_insert: Option<Insert>,
    /// The block's units against the drawing's INSUNITS. The reference this
    /// command hands over keeps the typed scale and is converted when it is
    /// added to the drawing; the preview and the base point's offset use the
    /// converted size, so the block lands where it is drawn (#3474).
    unit_factor: f64,
    /// For an annotative block, the model size per paper unit of the scale it
    /// is placed at. Like `unit_factor` it is applied when the reference is
    /// added to the drawing, and used here only for the preview and the base
    /// point's offset.
    annotation_factor: f64,
    plane: WorkingPlane,
    /// The referenced block's insertion base point. Attributes are placed
    /// through the same base-point convention the render path uses, so the
    /// host injects it when it resolves the block's ATTDEFs.
    block_base: Vector3,
    /// Where the preview wires' block origin sits: zero for wires taken from
    /// the definition, the clipboard base for paste-as-block, whose preview
    /// is the clipboard in world coordinates.
    preview_origin: DVec3,
    cycle_points: Vec<DVec3>,
    cycle_index: usize,
    alignment: Option<alignment::InsertionAlignment>,
    pick_context: Option<crate::command::PointPickContext>,
}

impl InsertBlockCommand {
    fn base_state(mode: Mode, picker: crate::modules::insert::picker::BlockPicker) -> Self {
        Self {
            mode,
            picker,
            catalog: BlockCatalog::default(),
            default_name: String::new(),
            step: Step::Name,
            name: String::new(),
            preview: Vec::new(),
            base: DVec3::ZERO,
            preset_scale: [None; 3],
            preset_rotation: None,
            ask_uniform: false,
            explode: false,
            repeat: false,
            repeat_scale: false,
            repeat_rotation: false,
            placed: 0,
            point: None,
            scale: [1.0; 3],
            rotation: 0.0,
            pending_insert: None,
            unit_factor: 1.0,
            annotation_factor: 1.0,
            plane: WorkingPlane::default(),
            block_base: Vector3::ZERO,
            preview_origin: DVec3::ZERO,
            cycle_points: vec![DVec3::ZERO],
            cycle_index: 0,
            alignment: None,
            pick_context: None,
        }
    }

    /// `-INSERT`: the name step first. `default_name` is INSNAME.
    pub fn classic(
        available: Vec<String>,
        usage_rank: rustc_hash::FxHashMap<String, (u32, usize)>,
        cliprompt_lines: u8,
        catalog: BlockCatalog,
        default_name: String,
    ) -> Self {
        let limit =
            (cliprompt_lines as usize).clamp(0, crate::modules::insert::picker::MAX_SUGGESTIONS);
        let picker = crate::modules::insert::picker::BlockPicker::new(available, usage_rank, limit);
        let mut command = Self::base_state(Mode::Classic, picker);
        command.catalog = catalog;
        command.default_name = default_name;
        command
    }

    /// `-INSERT` already given a block (a drawing just inserted as a block).
    pub fn classic_for_block(name: String, preview: Vec<WireModel>, units_line: String) -> Self {
        let mut command = Self::base_state(Mode::Classic, Self::single_picker(&name));
        command
            .catalog
            .units
            .insert(name.to_ascii_uppercase(), units_line);
        command.name = name;
        command.preview = preview;
        command.step = Step::Point;
        command
    }

    /// A Blocks palette click with the palette's options.
    pub fn palette(name: String, preview: Vec<WireModel>, options: &BlockInsertOptions) -> Self {
        let mut command = Self::base_state(Mode::Palette, Self::single_picker(&name));
        command.name = name;
        command.preview = preview;
        if !options.scale {
            let x = options.x;
            command.preset_scale = if options.uniform {
                [Some(x); 3]
            } else {
                [Some(options.x), Some(options.y), Some(options.z)]
            };
        } else {
            command.ask_uniform = options.uniform;
        }
        if !options.rotation {
            command.preset_rotation = Some(options.angle.to_radians());
        }
        command.explode = options.explode;
        command.repeat = options.repeat;
        command.repeat_scale = options.scale;
        command.repeat_rotation = options.rotation;
        command.step = Step::Point;
        if !options.insertion_point {
            command.point = Some(DVec3::ZERO);
        }
        command
    }

    /// Paste-as-block: the block is placed at the picked point. The block
    /// was defined around `base`, so its origin is the clipboard base.
    pub fn new_for_block(name: String, preview_wires: Vec<WireModel>, base: DVec3) -> Self {
        let mut command = Self::base_state(Mode::Paste, Self::single_picker(&name));
        command.name = name;
        command.preview = preview_wires;
        command.preview_origin = base;
        command.preset_scale = [Some(1.0); 3];
        command.preset_rotation = Some(0.0);
        command.step = Step::Point;
        command
    }

    fn single_picker(name: &str) -> crate::modules::insert::picker::BlockPicker {
        crate::modules::insert::picker::BlockPicker::new(
            vec![name.to_string()],
            rustc_hash::FxHashMap::default(),
            0,
        )
    }

    /// A block dropped from the palette: it goes in at `point` (world).
    pub fn set_point(&mut self, point: DVec3) {
        self.point = Some(point);
    }

    /// A palette click with the insertion point turned off and nothing to
    /// ask: the block goes in at once. The host applies this result before
    /// showing a prompt.
    pub fn initial(&mut self) -> Option<CmdResult> {
        if self.point.is_some() && matches!(self.step, Step::Point) {
            return Some(self.after_point());
        }
        None
    }

    fn options_text(&self) -> &'static str {
        match self.mode {
            Mode::Classic => "[Basepoint/Scale/X/Y/Z/Rotate/Explode/REpeat]",
            _ => "[Basepoint/Scale/X/Y/Z/Rotate]",
        }
    }

    /// After the insertion point: ask what is still open, else place.
    fn after_point(&mut self) -> CmdResult {
        if self.preset_scale[0].is_none() {
            self.step = if self.ask_uniform {
                Step::Uniform
            } else {
                Step::ScaleX
            };
            return CmdResult::NeedPoint;
        }
        self.scale = [
            self.preset_scale[0].unwrap_or(1.0),
            self.preset_scale[1].unwrap_or(1.0),
            self.preset_scale[2].unwrap_or(1.0),
        ];
        self.after_scale()
    }

    fn after_scale(&mut self) -> CmdResult {
        match self.preset_rotation {
            Some(r) => {
                self.rotation = r;
                self.place()
            }
            None => {
                self.step = Step::Rotation;
                CmdResult::NeedPoint
            }
        }
    }

    /// Build the reference at the chosen point and hand it over.
    fn place(&mut self) -> CmdResult {
        let Some(point) = self.point.take() else {
            return CmdResult::NeedPoint;
        };
        let (point, rotation) = self.aligned_pose(point, self.scale, self.rotation);
        self.rotation = rotation;
        let local = self.plane.to_local(point);
        let offset = self.local_offset(self.base);
        let mut ins = Insert::new(
            self.name.clone(),
            Vector3::new(local.x - offset.x, local.y - offset.y, local.z - offset.z),
        );
        ins.set_x_scale(self.scale[0]);
        ins.set_y_scale(self.scale[1]);
        ins.set_z_scale(self.scale[2]);
        ins.rotation = self.rotation;
        if !self.plane.is_identity() {
            ins.apply_transform(&self.plane.to_world_transform());
        }
        self.placed += 1;
        // Repeating: later blocks keep the first one's scale / rotation
        // unless each block is to be asked.
        if self.repeat {
            if !self.repeat_scale {
                self.preset_scale = self.scale.map(Some);
            }
            if !self.repeat_rotation {
                self.preset_rotation = Some(self.rotation);
            }
            self.step = Step::Point;
        }
        if self.explode {
            return CmdResult::Edit(DocumentEdit::CommitExplodedInsert {
                insert: EntityType::Insert(Box::new(ins)),
                keep_going: self.repeat,
            });
        }
        let block_name = self.name.clone();
        self.pending_insert = Some(ins);
        CmdResult::Request(HostRequest::AttreqNeeded { block_name })
    }

    /// How much larger than the typed scale the reference is once added to
    /// the drawing: its unit conversion and, for an annotative block, the
    /// annotation scale. An exploded insert is not made annotative, so it
    /// keeps the typed size.
    fn size_factor(&self) -> f64 {
        if self.explode {
            self.unit_factor
        } else {
            self.unit_factor * self.annotation_factor
        }
    }

    /// The scaled, rotated block-space offset of `p`, at the size the
    /// reference has once its units are converted.
    fn local_offset(&self, p: DVec3) -> DVec3 {
        let k = self.size_factor();
        let s = DVec3::new(
            p.x * self.scale[0] * k,
            p.y * self.scale[1] * k,
            p.z * self.scale[2] * k,
        );
        let (sin, cos) = self.rotation.sin_cos();
        DVec3::new(s.x * cos - s.y * sin, s.x * sin + s.y * cos, s.z)
    }

    /// A typed scale: a factor (`=1/50`), no unit names.
    fn number(text: &str) -> Option<f64> {
        crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Scalar).ok()
    }

    /// `-INSERT ?`: the reference's listing.
    fn listing(&self, pattern: &str) -> String {
        let pattern = if pattern.trim().is_empty() {
            "*"
        } else {
            pattern.trim()
        };
        let mut out = String::from("Defined blocks.");
        let mut shown = 0;
        for name in &self.catalog.user {
            if pattern
                .split(',')
                .any(|p| crate::io::xref_model::wildcard_match(name, p.trim()))
            {
                out.push_str(&format!("\n  \"{name}\""));
                shown += 1;
            }
        }
        let _ = shown;
        out.push_str(&format!(
            "\n\nUser     Unnamed\nBlocks   Blocks\n{:>5}{:>9}",
            self.catalog.user.len(),
            self.catalog.unnamed
        ));
        out
    }

    /// The block name chosen at the name step.
    fn choose(&mut self, name: String) -> CmdResult {
        if let Some((base, points)) = self
            .catalog
            .insertion_points
            .get(&name.to_ascii_uppercase())
            .cloned()
        {
            self.set_insertion_points(base, points);
        }
        let units = self
            .catalog
            .units
            .get(&name.to_ascii_uppercase())
            .cloned()
            .unwrap_or_default();
        self.name = name;
        self.step = Step::Point;
        if units.is_empty() {
            CmdResult::NeedPoint
        } else {
            CmdResult::ReportMeasurement(units)
        }
    }

    fn not_found(&self, name: &str) -> CmdResult {
        let lower = name.to_ascii_lowercase();
        let file = if [".dwg", ".dxf"].iter().any(|ext| lower.ends_with(ext)) {
            name.to_string()
        } else {
            format!("{name}.dwg")
        };
        let drawing = self.catalog.drawing.as_deref();
        if let Some(path) = super::xattach::find_typed_file(&file, drawing) {
            return CmdResult::Dispatch(format!("_-INSERTFILE {path}"));
        }
        let beside = drawing
            .and_then(|drawing| drawing.parent())
            .map(|dir| format!("\n  {} (current drawing directory)", dir.display()))
            .unwrap_or_default();
        CmdResult::CancelWithMessage(format!(
            "\"{file}\": Can't find file in search path:{beside}\n  {} (current directory)\n*Invalid*",
            self.catalog.search_path
        ))
    }
}

impl CadCommand for InsertBlockCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        match self.mode {
            Mode::Paste => "INSERT",
            _ => "-INSERT",
        }
    }

    fn prompt(&self) -> String {
        match &self.step {
            Step::Name => {
                if self.default_name.is_empty() {
                    "Enter block name or [?]:".to_string()
                } else {
                    crate::tf!("Enter block name or [?] <{}>:", self.default_name).into_owned()
                }
            }
            Step::ListPattern => "Enter block(s) to list <*>:".to_string(),
            Step::Point => {
                let prompt = match self.mode {
                    Mode::Paste => t!(
                        "INSERT  Specify insertion point for \"%{name}\"  [Scale/Rotate]:",
                        name = self.name
                    )
                    .into_owned(),
                    _ => crate::tf!("Specify insertion point or {}:", self.options_text()).into_owned(),
                };
                if self.cycle_points.len() > 1 {
                    format!(
                        "{prompt} {}",
                        crate::tf!(
                            "Ctrl cycles insertion points ({}/{}).",
                            self.cycle_index + 1,
                            self.cycle_points.len()
                        )
                    )
                } else {
                    prompt
                }
            }
            Step::Preset(Preset::Base) => "Specify base point:".to_string(),
            Step::Preset(Preset::Scale) => match self.mode {
                Mode::Paste => t!("INSERT  Specify scale factor <1>:").into_owned(),
                _ => "Specify scale factor for XYZ axes <1>:".to_string(),
            },
            Step::Preset(Preset::X) => "Specify X scale factor <1>:".to_string(),
            Step::Preset(Preset::Y) => "Specify Y scale factor <1>:".to_string(),
            Step::Preset(Preset::Z) => "Specify Z scale factor <1>:".to_string(),
            Step::Preset(Preset::Rotate) => match self.mode {
                Mode::Paste => t!("INSERT  Specify rotation angle <0>:").into_owned(),
                _ => "Specify rotation angle <0>:".to_string(),
            },
            Step::YesNo(Ask::Explode) => "Explode block [Yes/No] <Yes>:".to_string(),
            Step::YesNo(Ask::Repeat) => "Repeat insertion of block [Yes/No] <Yes>:".to_string(),
            Step::YesNo(Ask::RepeatScale) => {
                "Enter a scale factor for each block [Yes/No] <No>".to_string()
            }
            Step::YesNo(Ask::RepeatRotate) => {
                "Enter a rotation angle for each block [Yes/No] <No>".to_string()
            }
            Step::ScaleX => {
                "Enter X scale factor, specify opposite corner, or [Corner/XYZ] <1>:".to_string()
            }
            Step::Corner => "Specify opposite corner:".to_string(),
            Step::XyzX => "Specify X scale factor or [Corner] <1>:".to_string(),
            Step::XyzY | Step::ScaleY => "Enter Y scale factor <use X scale factor>:".to_string(),
            Step::XyzZ => "Specify Z scale factor or <use X scale factor>:".to_string(),
            Step::Uniform => "Specify scale factor for XYZ axes <1>:".to_string(),
            Step::Rotation => "Specify rotation angle <0>:".to_string(),
            Step::FillAttr {
                attdefs,
                idx,
                values,
                phase,
                ..
            } => {
                if let Some(ad) = attdefs.get(*idx) {
                    let asked = match phase {
                        AttrPhase::Enter => ad.default_value.clone(),
                        AttrPhase::Verify => values
                            .iter()
                            .find(|(index, _)| index == idx)
                            .map(|(_, value)| value.clone())
                            .unwrap_or_else(|| ad.default_value.clone()),
                    };
                    let default_hint = if asked.is_empty() {
                        String::new()
                    } else {
                        format!("  <{}>", asked)
                    };
                    let prompt_text = if ad.prompt.is_empty() {
                        ad.tag.as_str()
                    } else {
                        ad.prompt.as_str()
                    };
                    t!(
                        "INSERT  %{prompt}%{hint}:",
                        prompt = prompt_text,
                        hint = default_hint
                    )
                    .into_owned()
                } else {
                    t!("INSERT  Filling attributes...").into_owned()
                }
            }
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            Step::Point => {
                self.point = Some(pt);
                self.after_point()
            }
            Step::Preset(Preset::Base) => {
                self.base = self.plane.to_local(pt);
                self.cycle_points[0] = self.base;
                self.cycle_index = 0;
                self.step = Step::Point;
                CmdResult::NeedPoint
            }
            Step::ScaleX | Step::Corner | Step::XyzX => {
                let Some(point) = self.point else {
                    return CmdResult::NeedPoint;
                };
                let d = self.plane.to_local(pt) - self.plane.to_local(point);
                if d.x.abs() < 1e-12 || d.y.abs() < 1e-12 {
                    return CmdResult::ReportError("Value must be nonzero.".to_string());
                }
                self.scale = [d.x, d.y, d.x];
                self.after_scale()
            }
            Step::Rotation => {
                let Some(point) = self.point else {
                    return CmdResult::NeedPoint;
                };
                match self.plane.angle(point, pt) {
                    Some(angle) => {
                        self.rotation = angle;
                        self.place()
                    }
                    None => CmdResult::NeedPoint,
                }
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        match &self.step {
            Step::Name => self
                .picker
                .filtered()
                .iter()
                .map(|n| crate::command::CmdOption::new(n, n))
                .collect(),
            Step::Point => {
                let mut opts = vec![
                    crate::command::CmdOption::new("Basepoint", "B"),
                    crate::command::CmdOption::new("Scale", "S"),
                    crate::command::CmdOption::new("X", "X"),
                    crate::command::CmdOption::new("Y", "Y"),
                    crate::command::CmdOption::new("Z", "Z"),
                    crate::command::CmdOption::new("Rotate", "R"),
                ];
                if self.mode == Mode::Classic {
                    opts.push(crate::command::CmdOption::new("Explode", "E"));
                    opts.push(crate::command::CmdOption::new("Repeat", "RE"));
                }
                opts
            }
            Step::ScaleX | Step::XyzX => {
                let mut opts = vec![crate::command::CmdOption::new("Corner", "C")];
                if matches!(self.step, Step::ScaleX) {
                    opts.push(crate::command::CmdOption::new("XYZ", "XYZ"));
                }
                opts
            }
            Step::YesNo(_) => vec![
                crate::command::CmdOption::new("Yes", "Y"),
                crate::command::CmdOption::new("No", "N"),
            ],
            _ => Vec::new(),
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Name => {
                if self.default_name.is_empty() {
                    CmdResult::Cancel
                } else {
                    let name = self.default_name.clone();
                    match self.picker.contains_name(&name) {
                        Some(canonical) => self.choose(canonical),
                        None => self.not_found(&name),
                    }
                }
            }
            Step::ListPattern => {
                self.step = Step::Name;
                CmdResult::ReportMeasurement(self.listing("*"))
            }
            Step::Point => {
                if self.repeat && self.placed > 0 {
                    CmdResult::Cancel
                } else if self.mode == Mode::Paste {
                    CmdResult::Cancel
                } else {
                    CmdResult::ReportError("Point or option keyword required.".to_string())
                }
            }
            Step::Preset(_) => {
                self.step = Step::Point;
                CmdResult::NeedPoint
            }
            Step::YesNo(ask) => self.answer(ask, None),
            Step::ScaleX | Step::XyzX => {
                self.scale[0] = 1.0;
                self.step = if matches!(self.step, Step::XyzX) {
                    Step::XyzY
                } else {
                    Step::ScaleY
                };
                CmdResult::NeedPoint
            }
            Step::XyzY => {
                self.scale[1] = self.scale[0];
                self.step = Step::XyzZ;
                CmdResult::NeedPoint
            }
            Step::XyzZ => {
                self.scale[2] = self.scale[0];
                self.after_scale()
            }
            Step::ScaleY => {
                self.scale[1] = self.scale[0];
                self.scale[2] = self.scale[0];
                self.after_scale()
            }
            Step::Uniform => {
                self.scale = [1.0; 3];
                self.after_scale()
            }
            Step::Rotation => {
                self.rotation = 0.0;
                self.place()
            }
            Step::Corner => CmdResult::NeedPoint,
            Step::FillAttr { .. } => self.accept_attr_value(""),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::FillAttr { .. } => InputKind::FreeText,
            Step::Name | Step::ListPattern | Step::YesNo(_) => InputKind::SingleToken,
            Step::Point | Step::Preset(Preset::Base) | Step::Corner => InputKind::Point,
            _ => InputKind::SingleToken,
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, Step::Point)
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let t = text.trim();
        let up = t.to_ascii_uppercase();
        Some(match self.step {
            Step::Name => {
                if t == "?" {
                    self.step = Step::ListPattern;
                    return Some(CmdResult::NeedPoint);
                }
                if t.is_empty() {
                    self.picker.set_needle(String::new());
                    return Some(CmdResult::NeedPoint);
                }
                match self.picker.contains_name(t) {
                    Some(canonical) => self.choose(canonical),
                    None => self.not_found(t),
                }
            }
            Step::ListPattern => {
                self.step = Step::Name;
                CmdResult::ReportMeasurement(self.listing(t))
            }
            Step::Point => match up.as_str() {
                "B" | "BASEPOINT" => {
                    self.step = Step::Preset(Preset::Base);
                    CmdResult::NeedPoint
                }
                "S" | "SCALE" => {
                    self.step = Step::Preset(Preset::Scale);
                    CmdResult::NeedPoint
                }
                "X" => {
                    self.step = Step::Preset(Preset::X);
                    CmdResult::NeedPoint
                }
                "Y" => {
                    self.step = Step::Preset(Preset::Y);
                    CmdResult::NeedPoint
                }
                "Z" => {
                    self.step = Step::Preset(Preset::Z);
                    CmdResult::NeedPoint
                }
                "R" | "ROTATE" => {
                    self.step = Step::Preset(Preset::Rotate);
                    CmdResult::NeedPoint
                }
                "E" | "EXPLODE" if self.mode == Mode::Classic => {
                    self.step = Step::YesNo(Ask::Explode);
                    CmdResult::NeedPoint
                }
                "RE" | "REPEAT" if self.mode == Mode::Classic => {
                    self.step = Step::YesNo(Ask::Repeat);
                    CmdResult::NeedPoint
                }
                _ => CmdResult::ReportError("Invalid option keyword.".to_string()),
            },
            Step::Preset(kind) => {
                if kind == Preset::Rotate {
                    match crate::entities::common::parse_typed_angle(t) {
                        Some(angle) => self.preset_rotation = Some(angle),
                        None => {
                            return Some(CmdResult::ReportError(
                                "Requires valid numeric angle or second point.".to_string(),
                            ))
                        }
                    }
                } else {
                    match Self::number(t) {
                        Some(v) if v != 0.0 => match kind {
                            Preset::Scale => self.preset_scale = [Some(v); 3],
                            Preset::X => self.preset_scale[0] = Some(v),
                            Preset::Y => self.preset_scale[1] = Some(v),
                            Preset::Z => self.preset_scale[2] = Some(v),
                            _ => {}
                        },
                        Some(_) => {
                            return Some(CmdResult::ReportError(
                                "Value must be nonzero.".to_string(),
                            ))
                        }
                        None => {
                            return Some(CmdResult::ReportError(
                                "Requires numeric value.".to_string(),
                            ))
                        }
                    }
                    // A single axis given: the others stay at 1.
                    if self.preset_scale.iter().any(Option::is_some) {
                        for axis in &mut self.preset_scale {
                            axis.get_or_insert(1.0);
                        }
                    }
                }
                self.step = Step::Point;
                CmdResult::NeedPoint
            }
            Step::YesNo(ask) => self.answer(ask, Some(t)),
            Step::ScaleX | Step::XyzX => match up.as_str() {
                "C" | "CORNER" => {
                    self.step = Step::Corner;
                    CmdResult::NeedPoint
                }
                "XYZ" if matches!(self.step, Step::ScaleX) => {
                    self.step = Step::XyzX;
                    CmdResult::NeedPoint
                }
                _ => match Self::number(t) {
                    Some(v) if v != 0.0 => {
                        self.scale[0] = v;
                        self.step = if matches!(self.step, Step::XyzX) {
                            Step::XyzY
                        } else {
                            Step::ScaleY
                        };
                        CmdResult::NeedPoint
                    }
                    Some(_) => CmdResult::ReportError("Value must be nonzero.".to_string()),
                    None => CmdResult::ReportError("Requires numeric value.".to_string()),
                },
            },
            Step::ScaleY | Step::XyzY | Step::XyzZ | Step::Uniform => match Self::number(t) {
                Some(v) if v != 0.0 => match self.step {
                    Step::ScaleY => {
                        self.scale[1] = v;
                        self.scale[2] = self.scale[0];
                        self.after_scale()
                    }
                    Step::XyzY => {
                        self.scale[1] = v;
                        self.step = Step::XyzZ;
                        CmdResult::NeedPoint
                    }
                    Step::XyzZ => {
                        self.scale[2] = v;
                        self.after_scale()
                    }
                    _ => {
                        self.scale = [v; 3];
                        self.after_scale()
                    }
                },
                Some(_) => CmdResult::ReportError("Value must be nonzero.".to_string()),
                None => CmdResult::ReportError("Requires numeric value.".to_string()),
            },
            Step::Rotation => match crate::entities::common::parse_typed_angle(t) {
                Some(angle) => {
                    self.rotation = angle;
                    self.place()
                }
                None => CmdResult::ReportError(
                    "Requires valid numeric angle or second point.".to_string(),
                ),
            },
            Step::Corner => CmdResult::NeedPoint,
            Step::FillAttr { .. } => self.accept_attr_value(text),
        })
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        if self.preview.is_empty() {
            return Vec::new();
        }
        let (pt, scale, rotation) = match self.step {
            Step::Point => (
                pt,
                [
                    self.preset_scale[0].unwrap_or(1.0),
                    self.preset_scale[1].unwrap_or(1.0),
                    self.preset_scale[2].unwrap_or(1.0),
                ],
                self.preset_rotation.unwrap_or(0.0),
            ),
            // The block stays at its point and turns with the cursor.
            Step::Rotation => match self.point {
                Some(point) => (
                    point,
                    self.scale,
                    self.plane.angle(point, pt).unwrap_or(0.0),
                ),
                None => return Vec::new(),
            },
            _ => return Vec::new(),
        };
        let (pt, rotation) = self.aligned_pose(pt, scale, rotation);
        let scale = scale.map(|v| v * self.size_factor());
        let (sin, cos) = rotation.sin_cos();
        let base = self.preview_origin + self.base;
        let origin = self.plane.to_local(pt);
        let plane = self.plane;
        self.preview
            .iter()
            .map(|w| {
                w.mapped(|p| {
                    let d = p - base;
                    let s = DVec3::new(d.x * scale[0], d.y * scale[1], d.z * scale[2]);
                    let r = DVec3::new(s.x * cos - s.y * sin, s.x * sin + s.y * cos, s.z);
                    plane.to_world(origin + r)
                })
            })
            .collect()
    }

    fn prompt_heading(&self) -> Option<String> {
        let Step::FillAttr {
            attdefs, idx, phase, ..
        } = &self.step
        else {
            return None;
        };
        let (first, heading) = match phase {
            AttrPhase::Enter => (
                Self::ask_indices(attdefs, false).first().copied(),
                "Enter attribute values",
            ),
            AttrPhase::Verify => (
                Self::ask_indices(attdefs, true).first().copied(),
                "Verify attribute values",
            ),
        };
        (first == Some(*idx)).then(|| heading.to_string())
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn attribute_request(&self) -> Option<&dyn crate::command::AttributeRequest> {
        Some(self)
    }

    fn attribute_request_mut(&mut self) -> Option<&mut dyn crate::command::AttributeRequest> {
        Some(self)
    }

    fn insert_placement_mut(&mut self) -> Option<&mut dyn crate::command::InsertPlacement> {
        Some(self)
    }

    fn scene_placement(&self) -> Option<&dyn crate::command::ScenePlacement> {
        Some(self)
    }

    fn scene_placement_mut(&mut self) -> Option<&mut dyn crate::command::ScenePlacement> {
        Some(self)
    }

    fn command_line_assist(&self) -> Option<&dyn crate::command::CommandLineAssist> {
        Some(self)
    }

    fn command_line_assist_mut(&mut self) -> Option<&mut dyn crate::command::CommandLineAssist> {
        Some(self)
    }
}

impl crate::command::CommandLineAssist for InsertBlockCommand {
    fn on_live_input(&mut self, input: &str) -> bool {
        if !matches!(self.step, Step::Name) {
            return false;
        }
        let needle = input.trim();
        if needle == self.picker.needle() || needle == "?" {
            return false;
        }
        self.picker.set_needle(needle.to_string());
        true
    }
}

impl crate::command::ScenePlacement for InsertBlockCommand {
    fn wants_point_pick_context(&self) -> bool {
        self.mode != Mode::Paste && (matches!(self.step, Step::Point) || self.point.is_some())
    }
    fn set_point_pick_context(&mut self, context: Option<crate::command::PointPickContext>) {
        self.pick_context = context;
    }
}

impl crate::command::InsertPlacement for InsertBlockCommand {
    fn refresh_point_pick_scene(&mut self, scene: &crate::scene::Scene) {
        if self.mode == Mode::Classic {
            self.preview = scene.block_preview_wires(&self.name);
        }
        if self.mode != Mode::Paste {
            let document = &scene.session.document;
            let units = document
                .block_records
                .get(&self.name)
                .map_or(0, |record| record.units);
            self.unit_factor = insert_unit_scale(
                document.header.insertion_units,
                units,
            )
            .unwrap_or(1.0);
            self.annotation_factor =
                if crate::scene::annotative::block_is_annotative(document, &self.name) {
                    scene.creation_annotation_multiplier()
                } else {
                    1.0
                };
        }
        self.alignment = alignment::InsertionAlignment::from_scene(scene, &self.name, self.plane);
    }
    fn cycle_insertion_point(&mut self) -> bool {
        if !matches!(self.step, Step::Point)
            || self.mode == Mode::Paste
            || self.cycle_points.len() < 2
        {
            return false;
        }
        self.cycle_index = (self.cycle_index + 1) % self.cycle_points.len();
        self.base = self.cycle_points[self.cycle_index];
        true
    }
}

impl crate::command::AttributeRequest for InsertBlockCommand {
    fn attreq_continue(&self) -> bool {
        self.repeat
    }
    fn attreq_set_attdefs(
        &mut self,
        attdefs: Vec<AttributeDefinition>,
    ) -> Option<document::EntityType> {
        self.step = Step::FillAttr {
            attdefs,
            idx: 0,
            values: vec![],
            phase: AttrPhase::Enter,
            skip_verify: false,
        };
        self.advance_automatic_attributes()
    }
    fn attreq_from_dialog(&mut self) {
        if let Step::FillAttr { skip_verify, .. } = &mut self.step {
            *skip_verify = true;
        }
    }
    fn attreq_take_insert(&mut self) -> Option<document::EntityType> {
        self.pending_insert.take().map(|v| EntityType::Insert(Box::new(v)))
    }
    fn attreq_set_block_base(&mut self, base: Vector3) {
        self.set_block_base(base);
    }
}

impl crate::command::DynamicInput for InsertBlockCommand {
    fn dyn_field(&self) -> DynField {
        match self.step {
            Step::Rotation | Step::Preset(Preset::Rotate) => DynField::Angle,
            Step::ScaleX
            | Step::ScaleY
            | Step::XyzX
            | Step::XyzY
            | Step::XyzZ
            | Step::Uniform
            | Step::Preset(_) => DynField::Scalar,
            _ => DynField::Point,
        }
    }
}

impl InsertBlockCommand {
    pub fn set_insertion_points(&mut self, base: Vector3, points: Vec<Vector3>) {
        if self.mode == Mode::Paste {
            return;
        }
        self.block_base = base;
        self.preview_origin = DVec3::new(base.x, base.y, base.z);
        self.cycle_points = vec![DVec3::ZERO];
        for point in points {
            let offset = DVec3::new(point.x, point.y, point.z) - self.preview_origin;
            if offset.is_finite() && !self.cycle_points.iter().any(|p| p.distance(offset) < 1e-12) {
                self.cycle_points.push(offset);
            }
        }
        self.cycle_index = 0;
        self.base = DVec3::ZERO;
    }
    /// The referenced block's insertion base point, for attribute placement.
    pub fn set_block_base(&mut self, base: Vector3) {
        self.block_base = base;
    }

    fn answer(&mut self, ask: Ask, text: Option<&str>) -> CmdResult {
        let default = !matches!(ask, Ask::RepeatScale | Ask::RepeatRotate);
        let Some(yes) = super::block_cmdline::yes_no(text.unwrap_or(""), default) else {
            return CmdResult::ReportError("Invalid option keyword.".to_string());
        };
        self.step = match ask {
            Ask::Explode => {
                self.explode = yes;
                Step::Point
            }
            Ask::Repeat => {
                self.repeat = yes;
                if yes {
                    Step::YesNo(Ask::RepeatScale)
                } else {
                    Step::Point
                }
            }
            Ask::RepeatScale => {
                self.repeat_scale = yes;
                Step::YesNo(Ask::RepeatRotate)
            }
            Ask::RepeatRotate => {
                self.repeat_rotation = yes;
                Step::Point
            }
        };
        CmdResult::NeedPoint
    }

    /// Indices of the definitions a placement asks, in order: every definition
    /// the value pass prompts for, or — with `verify_only` — the ones marked
    /// Verify. Constant and preset definitions carry their own value, so they
    /// appear in neither list.
    fn ask_indices(attdefs: &[AttributeDefinition], verify_only: bool) -> Vec<usize> {
        attdefs
            .iter()
            .enumerate()
            .filter(|(_, ad)| {
                !ad.flags.constant && !ad.flags.preset && (!verify_only || ad.flags.verify)
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn skip_verify_requested(&self) -> bool {
        matches!(&self.step, Step::FillAttr { skip_verify: true, .. })
    }

    fn accept_attr_value(&mut self, text: &str) -> CmdResult {
        let (attdef_idx, default) = match &self.step {
            Step::FillAttr {
                attdefs,
                idx,
                values,
                phase,
                ..
            } => {
                let Some(ad) = attdefs.get(*idx) else {
                    return CmdResult::Cancel;
                };
                let default = match phase {
                    AttrPhase::Enter => ad.default_value.clone(),
                    // The verify pass offers the value the operator just gave.
                    AttrPhase::Verify => values
                        .iter()
                        .find(|(index, _)| index == idx)
                        .map(|(_, value)| value.clone())
                        .unwrap_or_else(|| ad.default_value.clone()),
                };
                (*idx, default)
            }
            _ => return CmdResult::Cancel,
        };
        let value = if text.trim().is_empty() {
            default
        } else {
            text.trim().to_string()
        };
        if let Step::FillAttr {
            ref mut values,
            ref mut idx,
            ..
        } = self.step
        {
            match values.iter_mut().find(|(index, _)| *index == attdef_idx) {
                // A verify answer replaces the value it was shown.
                Some(entry) => entry.1 = value,
                None => values.push((attdef_idx, value)),
            }
            *idx = attdef_idx + 1;
        }
        match self.advance_automatic_attributes() {
            Some(entity) if self.repeat => {
                self.step = Step::Point;
                CmdResult::Edit(DocumentEdit::CommitEntity(entity))
            }
            Some(entity) => CmdResult::Edit(DocumentEdit::CommitAndExit(entity)),
            None => CmdResult::NeedPoint,
        }
    }

    fn advance_automatic_attributes(&mut self) -> Option<EntityType> {
        loop {
            let (phase, idx) = match &self.step {
                Step::FillAttr { idx, phase, .. } => (*phase, *idx),
                _ => return None,
            };
            if phase == AttrPhase::Verify {
                let next = {
                    let Step::FillAttr { attdefs, .. } = &self.step else {
                        return None;
                    };
                    Self::ask_indices(attdefs, true)
                        .into_iter()
                        .find(|index| *index >= idx)
                };
                match next {
                    Some(index) => {
                        if let Step::FillAttr { idx, .. } = &mut self.step {
                            *idx = index;
                        }
                        return None;
                    }
                    None => return self.finish_insert(),
                }
            }
            let next = match &self.step {
                Step::FillAttr { attdefs, .. } => attdefs.get(idx).map(|ad| {
                    (
                        idx,
                        ad.flags.constant,
                        ad.flags.preset,
                        ad.default_value.clone(),
                    )
                }),
                _ => return None,
            };
            let Some((attdef_idx, constant, preset, default)) = next else {
                // The value pass is done: ask the verified definitions again,
                // unless the answers came from an attribute form.
                let verify_first = {
                    let Step::FillAttr { attdefs, .. } = &self.step else {
                        return None;
                    };
                    !self.skip_verify_requested()
                        && Self::ask_indices(attdefs, true).first().is_some()
                };
                if !verify_first {
                    return self.finish_insert();
                }
                if let Step::FillAttr { phase, idx, .. } = &mut self.step {
                    *phase = AttrPhase::Verify;
                    *idx = 0;
                }
                continue;
            };
            if !constant && !preset {
                return None;
            }
            // Constant and preset both carry their own value: skipping the
            // question is not the same as skipping the attribute.
            if let Step::FillAttr { idx, values, .. } = &mut self.step {
                values.push((attdef_idx, default));
                *idx = attdef_idx + 1;
            }
        }
    }

    fn finish_insert(&mut self) -> Option<EntityType> {
        let (attdefs, values) = match &self.step {
            Step::FillAttr {
                attdefs, values, ..
            } => (attdefs.clone(), values.clone()),
            _ => return None,
        };
        let mut insert = self.pending_insert.take()?;
        let transform =
            crate::scene::render_graph::insert_transform_with_base(&insert, self.block_base);
        for (attdef_idx, value) in values {
            let Some(attdef) = attdefs.get(attdef_idx) else {
                continue;
            };
            let mut attribute = AttributeEntity::from_definition(attdef, Some(value));
            attribute.apply_transform(&transform);
            insert.attributes.push(attribute);
        }
        if self.repeat {
            self.step = Step::Point;
        }
        Some(EntityType::Insert(Box::new(insert)))
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["INSERT", "-INSERT"]
});

/// The Blocks palette's insertion options.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BlockInsertOptions {
    pub insertion_point: bool,
    pub scale: bool,
    pub uniform: bool,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub rotation: bool,
    pub angle: f64,
    pub auto_placement: bool,
    pub repeat: bool,
    pub explode: bool,
}

impl Default for BlockInsertOptions {
    fn default() -> Self {
        Self {
            insertion_point: true,
            scale: false,
            uniform: false,
            x: 1.0,
            y: 1.0,
            z: 1.0,
            rotation: false,
            angle: 0.0,
            auto_placement: true,
            repeat: false,
            explode: false,
        }
    }
}

/// The units of the current drawing for content placed in it: its INSUNITS,
/// or INSUNITSDEFTARGET when INSUNITS is 0. 0 when both are 0.
pub fn target_units(insunits: i16) -> i16 {
    if insunits == 0 {
        crate::modules::draw::defaults::get_insunits_def_target()
    } else {
        insunits
    }
}

/// Unit-conversion scale for a new INSERT.
///
/// A side with INSUNITS 0 takes the user's default for it: INSUNITSDEFTARGET
/// for the current drawing, INSUNITSDEFSOURCE for the inserted content. When
/// that default is 0 too, nothing scales.
pub fn insert_unit_scale(host_units: i16, src_units: i16) -> Option<f64> {
    use crate::modules::draw::defaults;
    let host_units = target_units(host_units);
    let src_units = if src_units == 0 {
        defaults::get_insunits_def_source()
    } else {
        src_units
    };
    let host_mm = crate::entities::units::insunits_to_mm(host_units)?;
    let src_mm = crate::entities::units::insunits_to_mm(src_units)?;
    let ratio = src_mm / host_mm;
    if !ratio.is_finite() || (ratio - 1.0).abs() <= 1e-9 {
        return None;
    }
    Some(ratio)
}

#[cfg(test)]
mod annotative_preview_tests {
    use super::*;
    use crate::scene::Scene;
    use document::entities::Line;
    use document::objects::Scale;

    /// A block 10 units long whose base point is 5 units along it, inserted
    /// at scale 1 with 1:50 current; `annotative` marks its definition.
    fn command(annotative: bool, explode: bool) -> (Scene, InsertBlockCommand) {
        let mut scene = Scene::new();
        scene.define_block_raw(
            "MARK",
            Vector3::new(5., 0., 0.),
            vec![EntityType::Line(Line::from_coords(0., 0., 0., 10., 0., 0.))],
        );
        let definition = scene.session.document.block_records.get("MARK").unwrap().handle;
        crate::scene::block_metadata::set_annotation_flags(
            &mut scene.session.document,
            definition,
            annotative,
            false,
        );
        crate::scene::annotative::ensure_scale_object(
            &mut scene.session.document,
            &Scale::new("1:50", 1., 50.),
        );
        scene.session.current_layout = "Model".into();
        assert!(scene.set_annotation_scale_named("1:50").is_some());
        let wire = WireModel::solid_f64(
            "annotative_preview".into(),
            vec![[0., 0., 0.], [10., 0., 0.]],
            WireModel::CYAN,
            false,
        );
        let options = BlockInsertOptions {
            explode,
            ..Default::default()
        };
        let mut cmd = InsertBlockCommand::palette("MARK".into(), vec![wire], &options);
        cmd.set_insertion_points(Vector3::new(5., 0., 0.), vec![]);
        if let Some(placement) = cmd.insert_placement_mut() {
            placement.refresh_point_pick_scene(&scene);
        }
        (scene, cmd)
    }

    fn preview_ends(cmd: &mut InsertBlockCommand, at: DVec3) -> (DVec3, DVec3) {
        let preview = cmd.on_preview_wires(at);
        let p = |i: usize| DVec3::from_array(preview[0].points[i].map(f64::from));
        (p(0), p(1))
    }

    /// The reference is multiplied by the annotation scale, about its
    /// insertion point, when it is added to the drawing, so the preview shows
    /// it at that size with the base point on the cursor; the placed reference
    /// keeps the typed scale, with its insertion point (the base point) there.
    #[test]
    fn an_annotative_block_previews_at_the_annotation_scale() {
        let at = DVec3::new(1000., 200., 0.);
        let (scene, mut cmd) = command(true, false);
        let (start, end) = preview_ends(&mut cmd, at);
        assert!((end.x - start.x - 500.).abs() < 1e-3, "{start:?} {end:?}");
        assert!((start.x - (at.x - 250.)).abs() < 1e-3, "{start:?}");

        assert!(matches!(
            cmd.on_point(at),
            CmdResult::Request(HostRequest::AttreqNeeded { .. })
        ));
        let EntityType::Insert(insert) = cmd
            .attribute_request_mut()
            .and_then(|c| c.attreq_set_attdefs(vec![]))
            .unwrap()
        else {
            panic!("expected the reference")
        };
        assert!((insert.x_scale() - 1.).abs() < 1e-12);
        assert!((insert.insert_point.x - at.x).abs() < 1e-6, "{:?}", insert.insert_point);

        // What the commit does to it (properties.rs, `apply_insert_unit_scale`
        // at 1:50): the base point stays where it was picked.
        let mut insert = insert;
        let origin = insert.get_transform().apply(Vector3::ZERO);
        insert.apply_transform(&document::types::Transform::from_translation(-origin));
        insert.apply_transform(&document::types::Transform::from_scale(50.));
        insert.apply_transform(&document::types::Transform::from_translation(origin));
        let transform = crate::scene::render_graph::insert_transform(&scene.session.document, &insert);
        let base = transform.apply(Vector3::new(5., 0., 0.));
        let end = transform.apply(Vector3::new(10., 0., 0.));
        assert!((base.x - at.x).abs() < 1e-6 && (base.y - at.y).abs() < 1e-6, "{base:?}");
        assert!((end.x - (at.x + 250.)).abs() < 1e-6, "{end:?}");
    }

    #[test]
    fn a_plain_or_exploded_block_previews_at_the_typed_scale() {
        for (annotative, explode) in [(false, false), (true, true)] {
            let (_, mut cmd) = command(annotative, explode);
            let (start, end) = preview_ends(&mut cmd, DVec3::new(1000., 200., 0.));
            assert!((end.x - start.x - 10.).abs() < 1e-4, "{annotative} {explode}: {start:?} {end:?}");
        }
    }
}

#[cfg(test)]
mod cycling_tests {
    use super::*;

    /// #2583: the preview stays up while the rotation is asked, turned
    /// towards the cursor about the insertion point.
    #[test]
    fn the_preview_turns_with_the_cursor_at_the_rotation_step() {
        let wire = WireModel::solid_f64(
            "rotate_preview".into(),
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            WireModel::CYAN,
            false,
        );
        let options = BlockInsertOptions {
            rotation: true,
            ..Default::default()
        };
        let mut cmd = InsertBlockCommand::palette("TURN".into(), vec![wire], &options);
        let point = DVec3::new(10.0, 10.0, 0.0);
        let _ = cmd.on_point(point);
        assert!(matches!(cmd.step, Step::Rotation));
        let preview = cmd.on_preview_wires(DVec3::new(10.0, 20.0, 0.0));
        let at = |i: usize| {
            let p = preview[0].points[i];
            DVec3::new(p[0] as f64, p[1] as f64, 0.0)
        };
        assert!(at(0).distance(point) < 1e-5);
        assert!(
            at(1).distance(DVec3::new(10.0, 11.0, 0.0)) < 1e-5,
            "{:?}",
            at(1)
        );
    }

    #[test]
    fn block_grip_cycling_aligns_preview_and_placement_with_native_base_scale_and_rotation() {
        let native_base = Vector3::new(5.0, 7.0, 0.0);
        let anchor = Vector3::new(15.0, 17.0, 0.0);
        let wire = WireModel::solid_f64(
            "cycle_preview".into(),
            vec![[anchor.x, anchor.y, anchor.z], [16.0, 17.0, 0.0]],
            WireModel::CYAN,
            false,
        );
        let options = BlockInsertOptions {
            x: 2.0,
            y: 3.0,
            z: 1.0,
            angle: 90.0,
            ..Default::default()
        };
        let mut cmd = InsertBlockCommand::palette("CYCLE".into(), vec![wire], &options);
        cmd.set_insertion_points(native_base, vec![anchor, anchor]);
        let point = DVec3::new(100.0, 200.0, 0.0);
        let original = cmd.on_preview_wires(point);
        assert!(cmd.insert_placement_mut().is_some_and(|c| c.cycle_insertion_point()));
        assert_eq!(cmd.cycle_points.len(), 2);
        let preview = cmd.on_preview_wires(point);
        assert_ne!(preview[0].points, original[0].points);
        assert!((preview[0].points[0][0] as f64 - point.x).abs() < 1e-6);
        assert!((preview[0].points[0][1] as f64 - point.y).abs() < 1e-6);
        assert!(matches!(
            cmd.on_point(point),
            CmdResult::Request(HostRequest::AttreqNeeded { .. })
        ));
        let EntityType::Insert(insert) = cmd.attribute_request_mut().and_then(|c| c.attreq_set_attdefs(vec![])).unwrap() else {
            panic!()
        };
        let actual = crate::scene::render_graph::insert_transform_with_base(&insert, native_base)
            .apply(anchor);
        assert!((actual.x - point.x).abs() < 1e-10 && (actual.y - point.y).abs() < 1e-10);
        assert!(!cmd.insert_placement_mut().is_some_and(|c| c.cycle_insertion_point()));
    }

    #[test]
    fn block_grip_cycling_is_available_after_classic_name_selection_and_wraps_to_default() {
        let mut catalog = BlockCatalog::default();
        catalog.insertion_points.insert(
            "CYCLE".into(),
            (
                Vector3::new(5.0, 7.0, 0.0),
                vec![Vector3::new(15.0, 7.0, 0.0), Vector3::new(5.0, 17.0, 0.0)],
            ),
        );
        let mut cmd = InsertBlockCommand::classic(
            vec!["CYCLE".into()],
            Default::default(),
            8,
            catalog,
            String::new(),
        );
        assert!(!cmd.insert_placement_mut().is_some_and(|c| c.cycle_insertion_point()));
        cmd.on_text_input("CYCLE");
        assert!(cmd.insert_placement_mut().is_some_and(|c| c.cycle_insertion_point()));
        assert_eq!(cmd.base, DVec3::new(10.0, 0.0, 0.0));
        assert!(cmd.insert_placement_mut().is_some_and(|c| c.cycle_insertion_point()));
        assert_eq!(cmd.base, DVec3::new(0.0, 10.0, 0.0));
        assert!(cmd.insert_placement_mut().is_some_and(|c| c.cycle_insertion_point()));
        assert_eq!(cmd.base, DVec3::ZERO);
        let mut paste = InsertBlockCommand::new_for_block("PASTE".into(), vec![], DVec3::ZERO);
        paste.set_insertion_points(Vector3::ZERO, vec![Vector3::UNIT_X]);
        assert!(!paste.insert_placement_mut().is_some_and(|c| c.cycle_insertion_point()));
    }
}

#[cfg(test)]
mod attreq_verify_tests {
    use super::*;

    fn attdef(tag: &str, prompt: &str, default: &str, verify: bool) -> AttributeDefinition {
        let mut definition =
            AttributeDefinition::new(tag.to_string(), prompt.to_string(), default.to_string());
        definition.flags.verify = verify;
        definition
    }

    /// The placement is parked on its attribute step, the way the host leaves
    /// it once it has resolved the block's definitions.
    fn parked(attdefs: Vec<AttributeDefinition>) -> InsertBlockCommand {
        let mut cmd =
            InsertBlockCommand::classic_for_block("VERIFY_BLK".into(), Vec::new(), String::new());
        let _ = cmd.on_point(DVec3::ZERO);
        let _ = cmd.on_text_input("1");
        let _ = cmd.on_text_input("1");
        assert!(matches!(
            cmd.on_text_input("0"),
            Some(CmdResult::Request(HostRequest::AttreqNeeded { .. }))
        ));
        assert!(cmd.attribute_request_mut().and_then(|c| c.attreq_set_attdefs(attdefs)).is_none());
        cmd
    }

    fn committed(result: Option<CmdResult>) -> Vec<(String, String)> {
        match result {
            Some(CmdResult::Edit(DocumentEdit::CommitAndExit(EntityType::Insert(insert))))
            | Some(CmdResult::Edit(DocumentEdit::CommitEntity(EntityType::Insert(insert)))) => insert
                .attributes
                .iter()
                .map(|attribute| (attribute.tag.clone(), attribute.value.clone()))
                .collect(),
            _ => panic!("the attribute pass should have committed an INSERT"),
        }
    }

    #[test]
    fn a_verifiable_attribute_is_asked_again_under_the_verify_heading() {
        let mut cmd = parked(vec![attdef("TAG1", "Prompt one", "0", true)]);
        assert_eq!(
            cmd.prompt_heading().as_deref(),
            Some("Enter attribute values"),
            "the first value prompt opens the attribute section"
        );
        assert!(cmd.prompt().contains("Prompt one"));
        assert!(matches!(
            cmd.on_text_input("ABC"),
            Some(CmdResult::NeedPoint)
        ));
        assert_eq!(
            cmd.prompt_heading().as_deref(),
            Some("Verify attribute values"),
            "a verifiable attribute is asked a second time"
        );
        assert!(cmd.prompt().contains("Prompt one"));
        assert!(
            cmd.prompt().contains("<ABC>"),
            "the second ask offers what was just entered, got {}",
            cmd.prompt()
        );
        let values = committed(cmd.on_text_input("XYZ"));
        assert_eq!(
            values,
            vec![("TAG1".to_string(), "XYZ".to_string())],
            "a mismatched answer is kept without a complaint"
        );
    }

    #[test]
    fn an_attribute_without_verify_is_asked_once() {
        let mut cmd = parked(vec![attdef("TAG1", "Prompt one", "0", false)]);
        assert_eq!(
            cmd.prompt_heading().as_deref(),
            Some("Enter attribute values")
        );
        let values = committed(cmd.on_text_input("ABC"));
        assert_eq!(values, vec![("TAG1".to_string(), "ABC".to_string())]);
    }

    #[test]
    fn the_verify_pass_repeats_only_the_attributes_marked_verify() {
        let mut cmd = parked(vec![
            attdef("TAG1", "Prompt one", "0", false),
            attdef("TAG2", "Prompt two", "0", true),
        ]);
        assert!(cmd.prompt().contains("Prompt one"));
        assert!(matches!(cmd.on_text_input("A"), Some(CmdResult::NeedPoint)));
        assert!(cmd.prompt().contains("Prompt two"));
        assert_eq!(
            cmd.prompt_heading(),
            None,
            "the heading is printed once per section"
        );
        assert!(matches!(cmd.on_text_input("B"), Some(CmdResult::NeedPoint)));
        assert_eq!(
            cmd.prompt_heading().as_deref(),
            Some("Verify attribute values")
        );
        assert!(cmd.prompt().contains("Prompt two"));
        assert!(cmd.prompt().contains("<B>"));
        let values = committed(cmd.on_text_input("C"));
        assert_eq!(
            values,
            vec![
                ("TAG1".to_string(), "A".to_string()),
                ("TAG2".to_string(), "C".to_string())
            ]
        );
    }

    #[test]
    fn a_preset_attribute_is_neither_asked_nor_verified() {
        let mut cmd = parked(vec![
            attdef("TAG1", "Prompt one", "SEVEN", true),
            {
                let mut preset = attdef("TAG2", "Prompt two", "NINE", true);
                preset.flags.preset = true;
                preset
            },
        ]);
        assert!(cmd.prompt().contains("Prompt one"));
        assert!(matches!(
            cmd.on_text_input("A"),
            Some(CmdResult::NeedPoint)
        ));
        assert_eq!(
            cmd.prompt_heading().as_deref(),
            Some("Verify attribute values")
        );
        assert!(cmd.prompt().contains("Prompt one"));
        let values = committed(cmd.on_text_input("B"));
        assert_eq!(
            values,
            vec![
                ("TAG1".to_string(), "B".to_string()),
                ("TAG2".to_string(), "NINE".to_string())
            ]
        );
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;

    /// A typed block scale is a factor: arithmetic works, a length does not.
    #[test]
    fn a_block_scale_is_a_factor() {
        assert_eq!(InsertBlockCommand::number("=3/2"), Some(1.5));
        assert_eq!(InsertBlockCommand::number("2m"), None);
    }
}

#[cfg(test)]
mod file_name_tests {
    use super::*;

    /// A file named with its extension is that file, DWG or DXF; a bare name
    /// means the DWG.
    #[test]
    fn a_dxf_named_at_the_block_prompt_is_brought_in() {
        let dir = tempfile::tempdir().unwrap();
        for file in ["part.dxf", "plan.dwg"] {
            std::fs::write(dir.path().join(file), b"").unwrap();
        }
        let cmd = InsertBlockCommand::classic_for_block(String::new(), Vec::new(), String::new());
        let answer = |name: &str| {
            let path = dir.path().join(name);
            match cmd.not_found(path.to_str().unwrap()) {
                CmdResult::Dispatch(line) => Some(line.rsplit(['/', '\\']).next().unwrap().to_string()),
                _ => None,
            }
        };
        assert_eq!(answer("part.dxf").as_deref(), Some("part.dxf"));
        assert_eq!(answer("plan.dwg").as_deref(), Some("plan.dwg"));
        assert_eq!(answer("plan").as_deref(), Some("plan.dwg"));
        assert_eq!(answer("part"), None);
    }
}
