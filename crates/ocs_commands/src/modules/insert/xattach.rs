// XATTACH placement — attach an external DWG/DXF file as an XREF block and
// insert it.
//
// The reference options (type, path type, fixed or on-screen scale,
// insertion point and rotation) come from the Attach External Reference
// dialog or from -XREF Attach / Overlay. Values left "on-screen" are asked
// here with the reference prompts:
//   Specify insertion point or [Scale/X/Y/Z/Rotate/PScale/PX/PY/PZ/PRotate]:
//   Enter X scale factor, specify opposite corner, or [Corner/XYZ] <1>:
//   Enter Y scale factor <use X scale factor>:
//   Specify rotation angle <0>:
// The definition is created when the INSERT is committed (see the command
// driver), so one undo removes both.

use document::entities::Insert;
use document::tables::block_record::{BlockFlags, BlockRecord};
use document::types::Vector3;
use document::EntityType;
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind, WorkingPlane};
use crate::io::xref_model::{normalize_lexical, Pathtype};
use crate::scene::model::wire_model::WireModel;
use crate::scene::Scene;
pub use crate::command::requests::XrefAttachRequest;
use crate::command::result::DocumentEdit;

/// Placement values fixed before the command starts; `None` = on-screen.
#[derive(Debug, Clone, Copy, Default)]
pub struct XrefPlacement {
    pub insert: Option<DVec3>,
    pub scale: Option<[f64; 3]>,
    /// Degrees.
    pub rotation: Option<f64>,
}

impl XrefPlacement {
    /// Everything on-screen, as -XREF asks it.
    pub fn on_screen() -> Self {
        Self::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Preset {
    Scale,
    X,
    Y,
    Z,
    Rotate,
    PScale,
    PX,
    PY,
    PZ,
    PRotate,
}

impl Preset {
    fn from_keyword(text: &str) -> Option<Self> {
        Some(match text {
            "S" | "SCALE" => Preset::Scale,
            "X" => Preset::X,
            "Y" => Preset::Y,
            "Z" => Preset::Z,
            "R" | "ROTATE" => Preset::Rotate,
            "PS" | "PSCALE" => Preset::PScale,
            "PX" => Preset::PX,
            "PY" => Preset::PY,
            "PZ" => Preset::PZ,
            "PR" | "PROTATE" => Preset::PRotate,
            _ => return None,
        })
    }

    fn prompt(self) -> &'static str {
        match self {
            Preset::Scale => "Specify scale factor for XYZ axes:",
            Preset::X => "Specify X scale factor:",
            Preset::Y => "Specify Y scale factor:",
            Preset::Z => "Specify Z Scale factor:",
            Preset::Rotate => "Specify rotation angle:",
            Preset::PScale => "Specify preview scale factor for XYZ axes:",
            Preset::PX => "Specify preview X scale factor:",
            Preset::PY => "Specify preview Y scale factor:",
            Preset::PZ => "Specify preview Z scale factor:",
            Preset::PRotate => "Specify preview rotation angle:",
        }
    }

    fn is_angle(self) -> bool {
        matches!(self, Preset::Rotate | Preset::PRotate)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Insert,
    Preset(Preset),
    XScale,
    Corner,
    YScale,
    XyzX,
    XyzY,
    XyzZ,
    Rotation,
}

pub struct XAttachCommand {
    request: XrefAttachRequest,
    block_name: String,
    /// Command name shown before each prompt (ATTACH, XATTACH or -XREF).
    label: &'static str,
    plane: WorkingPlane,
    step: Step,
    point: Option<DVec3>,
    scale: [f64; 3],
    /// Scale fixed in the dialog or by the Scale/X/Y/Z options.
    scale_fixed: bool,
    /// Degrees.
    rotation: f64,
    rotation_fixed: bool,
    /// Ghost of the reference's model space in its own coordinates.
    preview: Vec<WireModel>,
    /// Drawing units per reference unit; the INSERT's scale carries it.
    unit: f64,
    /// PScale / PX / PY / PZ / PRotate: preview-only values.
    preview_scale: [f64; 3],
    preview_rotation: f64,
}

const NONZERO: &str = "Value must be nonzero.";

/// Raster image files ATTACH places as images.
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "bmp", "gif", "jpg", "jpeg", "png", "tif", "tiff", "webp", "jp2",
    #[cfg(not(target_arch = "wasm32"))]
    "ecw",
];

/// Point cloud files: a project of scans, a scan, a survey.
pub const POINT_CLOUD_EXTENSIONS: &[&str] = &["rcp", "rcs", "las", "laz"];

/// Whether `path`, the file of a reference, may go to the program that the
/// system has for it. A drawing can name any file as its image, also a program,
/// and the system would run it. So only the types that a reference can have
/// are opened, for the name and for the file that a link leads to: a program
/// needs no known extension, or none at all.
#[cfg(not(target_arch = "wasm32"))]
pub fn is_reference_document(path: &std::path::Path) -> bool {
    let known = |path: &std::path::Path| {
        path.extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                let ext = ext.to_ascii_lowercase();
                IMAGE_EXTENSIONS.contains(&ext.as_str())
                    || POINT_CLOUD_EXTENSIONS.contains(&ext.as_str())
                    || ["pdf", "dwf", "dwfx", "dgn", "ifc"].contains(&ext.as_str())
            })
    };
    known(path)
        && crate::servers::allowed(&path.to_string_lossy())
        && std::fs::canonicalize(path).is_ok_and(|target| known(&target))
}

impl XAttachCommand {
    pub fn new(request: XrefAttachRequest, placement: XrefPlacement, label: &'static str) -> Self {
        let block_name = path_to_block_name(&request.path);
        let mut command = Self {
            request,
            block_name,
            label,
            plane: WorkingPlane::default(),
            step: Step::Insert,
            point: placement.insert,
            scale: placement.scale.unwrap_or([1.0; 3]),
            scale_fixed: placement.scale.is_some(),
            rotation: placement.rotation.unwrap_or(0.0),
            rotation_fixed: placement.rotation.is_some(),
            preview: Vec::new(),
            unit: 1.0,
            preview_scale: [1.0; 3],
            preview_rotation: 0.0,
        };
        if command.point.is_some() {
            command.step = command.next_step().unwrap_or(Step::Rotation);
        }
        command
    }

    /// Attach with every value on-screen.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn with_path(path: String) -> Self {
        Self::new(
            XrefAttachRequest {
                path,
                overlay: false,
                path_type: Pathtype::Full,
                ignore_units: false,
            },
            XrefPlacement::on_screen(),
            "XATTACH",
        )
    }

    /// Show `wires` (the reference's model space) while placing it.
    pub fn with_preview(mut self, wires: Vec<WireModel>, unit: f64) -> Self {
        self.set_preview(wires, unit);
        self
    }

    fn set_preview(&mut self, wires: Vec<WireModel>, unit: f64) {
        self.preview = wires;
        self.unit = if unit.is_finite() && unit != 0.0 {
            unit
        } else {
            1.0
        };
    }

    /// Placement shown for the cursor at `cursor` (local): insertion point,
    /// scale and rotation (degrees) as far as they are known at this step.
    fn preview_placement(&self, cursor: DVec3) -> (DVec3, [f64; 3], f64) {
        let rotation = if self.rotation_fixed {
            self.rotation
        } else {
            self.preview_rotation
        };
        let base = self.point.unwrap_or(cursor);
        match self.step {
            Step::Insert | Step::Preset(_) => {
                let scale = if self.scale_fixed {
                    self.scale
                } else {
                    self.preview_scale
                };
                (cursor, scale, rotation)
            }
            Step::XScale | Step::Corner | Step::XyzX => {
                let (dx, dy) = (cursor.x - base.x, cursor.y - base.y);
                let scale = if dx.abs() > 1e-12 && dy.abs() > 1e-12 {
                    [dx, dy, dx.abs()]
                } else {
                    [1.0; 3]
                };
                (base, scale, rotation)
            }
            Step::Rotation => {
                let angle = (cursor.y - base.y).atan2(cursor.x - base.x).to_degrees();
                (base, self.scale, angle)
            }
            _ => (base, self.scale, rotation),
        }
    }

    /// The finished INSERT when nothing is left to ask (all values fixed in
    /// the dialog).
    pub fn immediate(&self) -> Option<EntityType> {
        (self.point.is_some() && self.next_step().is_none()).then(|| self.commit_insert())
    }

    /// The step after the insertion point, or `None` when it can commit.
    fn next_step(&self) -> Option<Step> {
        if !self.scale_fixed {
            Some(Step::XScale)
        } else if !self.rotation_fixed {
            Some(Step::Rotation)
        } else {
            None
        }
    }

    fn advance(&mut self) -> CmdResult {
        match self.next_step() {
            Some(step) => {
                self.step = step;
                CmdResult::NeedPoint
            }
            None => CmdResult::Edit(DocumentEdit::CommitAndExit(self.commit_insert())),
        }
    }

    /// Scale settled at this step: the rotation (if asked) comes next.
    fn scale_done(&mut self) -> CmdResult {
        self.scale_fixed = true;
        self.advance()
    }

    fn commit_insert(&self) -> EntityType {
        let point = self.point.unwrap_or(DVec3::ZERO);
        let mut ins = Insert::new(
            self.block_name.clone(),
            Vector3::new(point.x, point.y, point.z),
        );
        ins.set_x_scale(self.scale[0]);
        ins.set_y_scale(self.scale[1]);
        ins.set_z_scale(self.scale[2]);
        ins.rotation = self.rotation.to_radians();
        self.plane.place_entity(EntityType::Insert(Box::new(ins)))
    }

    /// Corner pick at the X scale prompt: X and Y from the rectangle,
    /// Z follows X.
    fn corner(&mut self, pt: DVec3) -> CmdResult {
        let base = self.point.unwrap_or(DVec3::ZERO);
        let corner = self.plane.to_local(pt);
        let (sx, sy) = (corner.x - base.x, corner.y - base.y);
        if sx.abs() < 1e-12 || sy.abs() < 1e-12 {
            return CmdResult::ReportError(NONZERO.to_string());
        }
        self.scale = [sx, sy, sx.abs()];
        self.scale_done()
    }
}

/// A typed scale: a factor (`=1/50`), no unit names.
fn parse_number(text: &str) -> Option<f64> {
    crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Scalar).ok()
}

impl CadCommand for XAttachCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "XATTACH"
    }

    fn prompt(&self) -> String {
        let text = match self.step {
            Step::Insert => {
                "Specify insertion point or [Scale/X/Y/Z/Rotate/PScale/PX/PY/PZ/PRotate]:"
            }
            Step::Preset(preset) => preset.prompt(),
            Step::XScale => "Enter X scale factor, specify opposite corner, or [Corner/XYZ] <1>:",
            Step::Corner => "Specify opposite corner:",
            Step::YScale => "Enter Y scale factor <use X scale factor>:",
            Step::XyzX => "Specify X scale factor or [Corner] <1>:",
            Step::XyzY => "Enter Y scale factor <use X scale factor>:",
            Step::XyzZ => "Specify Z scale factor or <use X scale factor>:",
            Step::Rotation => "Specify rotation angle <0>:",
        };
        format!("{}  {}", self.label, text)
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::Insert => vec![
                CmdOption::new("Scale", "S"),
                CmdOption::new("X", "X"),
                CmdOption::new("Y", "Y"),
                CmdOption::new("Z", "Z"),
                CmdOption::new("Rotate", "R"),
                CmdOption::new("PScale", "PS"),
                CmdOption::new("PX", "PX"),
                CmdOption::new("PY", "PY"),
                CmdOption::new("PZ", "PZ"),
                CmdOption::new("PRotate", "PR"),
            ],
            Step::XScale => vec![CmdOption::new("Corner", "C"), CmdOption::new("XYZ", "XYZ")],
            Step::XyzX => vec![CmdOption::new("Corner", "C")],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::Insert | Step::Corner => InputKind::Point,
            _ => InputKind::SingleToken,
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        self.step == Step::Insert
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            Step::Insert => {
                self.point = Some(self.plane.to_local(pt));
                self.advance()
            }
            Step::XScale | Step::Corner | Step::XyzX => self.corner(pt),
            Step::Rotation => {
                let base = self.plane.to_world(self.point.unwrap_or(DVec3::ZERO));
                self.rotation = self.plane.angle(base, pt).unwrap_or(0.0).to_degrees();
                CmdResult::Edit(DocumentEdit::CommitAndExit(self.commit_insert()))
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let token = text.trim().to_uppercase();
        match self.step {
            Step::Insert => {
                let preset = Preset::from_keyword(&token)?;
                self.step = Step::Preset(preset);
                Some(CmdResult::NeedPoint)
            }
            Step::Preset(preset) => {
                let value = if preset.is_angle() {
                    crate::entities::common::parse_typed_angle(text).map(f64::to_degrees)
                } else {
                    parse_number(text)
                };
                let Some(value) = value else {
                    return Some(CmdResult::NeedPoint);
                };
                if !preset.is_angle() && value == 0.0 {
                    return Some(CmdResult::ReportError(NONZERO.to_string()));
                }
                match preset {
                    Preset::Scale => {
                        self.scale = [value; 3];
                        self.scale_fixed = true;
                    }
                    Preset::X => {
                        self.scale[0] = value;
                        self.scale_fixed = true;
                    }
                    Preset::Y => {
                        self.scale[1] = value;
                        self.scale_fixed = true;
                    }
                    Preset::Z => {
                        self.scale[2] = value;
                        self.scale_fixed = true;
                    }
                    Preset::Rotate => {
                        self.rotation = value;
                        self.rotation_fixed = true;
                    }
                    // Preview-only values: the reference asks the real ones
                    // after the insertion point as usual.
                    Preset::PScale => self.preview_scale = [value; 3],
                    Preset::PX => self.preview_scale[0] = value,
                    Preset::PY => self.preview_scale[1] = value,
                    Preset::PZ => self.preview_scale[2] = value,
                    Preset::PRotate => self.preview_rotation = value,
                }
                self.step = Step::Insert;
                Some(CmdResult::NeedPoint)
            }
            Step::XScale | Step::XyzX if token == "C" || token == "CORNER" => {
                self.step = Step::Corner;
                Some(CmdResult::NeedPoint)
            }
            Step::XScale if token == "XYZ" => {
                self.step = Step::XyzX;
                Some(CmdResult::NeedPoint)
            }
            Step::XScale | Step::XyzX => {
                let value = parse_number(text)?;
                if value == 0.0 {
                    return Some(CmdResult::ReportError(NONZERO.to_string()));
                }
                self.scale = [value, value, value.abs()];
                self.step = if self.step == Step::XScale {
                    Step::YScale
                } else {
                    Step::XyzY
                };
                Some(CmdResult::NeedPoint)
            }
            Step::YScale | Step::XyzY => {
                let value = parse_number(text)?;
                if value == 0.0 {
                    return Some(CmdResult::ReportError(NONZERO.to_string()));
                }
                self.scale[1] = value;
                if self.step == Step::XyzY {
                    self.step = Step::XyzZ;
                    return Some(CmdResult::NeedPoint);
                }
                Some(self.scale_done())
            }
            Step::XyzZ => {
                let value = parse_number(text)?;
                if value == 0.0 {
                    return Some(CmdResult::ReportError(NONZERO.to_string()));
                }
                self.scale[2] = value;
                Some(self.scale_done())
            }
            Step::Rotation => {
                let rotation = crate::entities::common::parse_typed_angle(text)?;
                self.rotation = rotation.to_degrees();
                Some(CmdResult::Edit(DocumentEdit::CommitAndExit(self.commit_insert())))
            }
            Step::Corner => None,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Insert => CmdResult::ReportError("Point or option keyword required.".to_string()),
            Step::Preset(_) => {
                self.step = Step::Insert;
                CmdResult::NeedPoint
            }
            Step::XScale | Step::XyzX => {
                self.scale = [1.0; 3];
                self.step = if self.step == Step::XScale {
                    Step::YScale
                } else {
                    Step::XyzY
                };
                CmdResult::NeedPoint
            }
            Step::YScale => {
                self.scale[1] = self.scale[0];
                self.scale_done()
            }
            Step::XyzY => {
                self.scale[1] = self.scale[0];
                self.step = Step::XyzZ;
                CmdResult::NeedPoint
            }
            Step::XyzZ => {
                self.scale[2] = self.scale[0];
                self.scale_done()
            }
            Step::Corner => CmdResult::NeedPoint,
            Step::Rotation => {
                self.rotation = 0.0;
                CmdResult::Edit(DocumentEdit::CommitAndExit(self.commit_insert()))
            }
        }
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        if self.preview.is_empty() {
            return Vec::new();
        }
        let (origin, scale, degrees) = self.preview_placement(self.plane.to_local(pt));
        let (sin, cos) = degrees.to_radians().sin_cos();
        let unit = self.unit;
        let plane = self.plane;
        let place = |p: DVec3| {
            let (x, y, z) = (
                p.x * scale[0] * unit,
                p.y * scale[1] * unit,
                p.z * scale[2] * unit,
            );
            plane.to_world(origin + DVec3::new(x * cos - y * sin, x * sin + y * cos, z))
        };
        self.preview.iter().map(|wire| wire.mapped(place)).collect()
    }

    fn xref_attach(&self) -> Option<&dyn crate::command::XrefAttach> {
        Some(self)
    }

    fn xref_attach_mut(&mut self) -> Option<&mut dyn crate::command::XrefAttach> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for XAttachCommand {
    fn picks_rectangle_corner(&self) -> bool {
        matches!(self.step, Step::XScale | Step::Corner | Step::XyzX)
    }
}

impl crate::command::XrefAttach for XAttachCommand {
    fn xattach_request(&self) -> Option<XrefAttachRequest> {
        Some(self.request.clone())
    }
    fn on_xref_preview(&mut self, wires: Vec<WireModel>, unit: f64) {
        self.set_preview(wires, unit);
    }
}

/// Reference name for a file: its name without the extension, case kept.
pub fn path_to_block_name(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    std::path::Path::new(&normalized)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "XREF".to_string())
}

/// Collision-free block name: `stem` unless taken (case-insensitive), else
/// `stem_1`, `stem_2`, ... (`$0$` numbering belongs to Bind, not Attach.)
pub fn unique_block_name(stem: &str, taken: &[impl AsRef<str>]) -> String {
    let upper_taken: Vec<String> = taken.iter().map(|t| t.as_ref().to_uppercase()).collect();
    if !upper_taken.iter().any(|t| t == &stem.to_uppercase()) {
        return stem.to_string();
    }
    let mut n = 1u32;
    loop {
        let candidate = format!("{stem}_{n}");
        if !upper_taken.iter().any(|t| *t == candidate.to_uppercase()) {
            return candidate;
        }
        n += 1;
    }
}

fn is_absolute_xref_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    std::path::Path::new(path).is_absolute()
        || path.starts_with("\\\\")
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\'))
}

/// Full store path: a relative incoming path is joined onto the host
/// drawing's base dir; absolute paths and missing base dirs pass through.
/// Separators are normalized to `/` for stable DWG storage.
pub fn resolve_xref_store_path(path: &str, host_base_dir: Option<&std::path::Path>) -> String {
    let p = std::path::Path::new(path);
    if is_absolute_xref_path(path) {
        return path.replace('\\', "/");
    }
    match host_base_dir {
        Some(base) => base.join(p).to_string_lossy().replace('\\', "/"),
        None => path.to_string(),
    }
}

/// The file a typed `path` means. A name without its folder is looked for next
/// to the drawing first, then in the folder the program runs in; `None` when
/// neither holds it.
pub fn find_typed_file(path: &str, host_file: Option<&std::path::Path>) -> Option<String> {
    if is_absolute_xref_path(path) {
        return std::path::Path::new(path).is_file().then(|| path.to_string());
    }
    let beside = host_file.and_then(|host| host.parent()).map(|dir| dir.to_path_buf());
    [beside, std::env::current_dir().ok()]
        .into_iter()
        .flatten()
        .map(|dir| dir.join(path))
        .find(|file| file.is_file())
        .map(|file| file.to_string_lossy().into_owned())
}

/// True when attaching `ref_path` would attach the host drawing into itself.
/// Lexical comparison only (no filesystem touch — the target may be missing);
/// a relative ref is resolved against `host_base_dir` (falling back to the
/// host file's parent) before comparing.
pub fn is_self_attach(
    host_file: &std::path::Path,
    ref_path: &str,
    host_base_dir: Option<&std::path::Path>,
) -> bool {
    let joined = resolve_xref_store_path(ref_path, host_base_dir);
    let candidate = if is_absolute_xref_path(&joined) {
        joined
    } else if let Some(parent) = host_file.parent() {
        parent.join(&joined).to_string_lossy().replace('\\', "/")
    } else {
        joined
    };
    normalize_lexical(&candidate) == normalize_lexical(&host_file.to_string_lossy())
}

/// The drawing's existing reference for `name`, if any (case-insensitive).
pub fn existing_reference(scene: &Scene, name: &str) -> Option<String> {
    scene
        .session.document
        .block_records
        .iter()
        .find(|br| {
            (br.flags.is_xref || br.flags.is_xref_overlay) && br.name.eq_ignore_ascii_case(name)
        })
        .map(|br| br.name.clone())
}

/// Opening a drawing leaves out an unplaced reference that a nested one already
/// loaded (`XrefStatus::Deferred`). Before `name` is placed it needs its content.
pub fn load_empty_reference(scene: &mut Scene, name: &str, host_file: Option<&std::path::Path>) {
    let Some(base_dir) = host_file.and_then(std::path::Path::parent) else {
        return;
    };
    let doc = &mut scene.session.document;
    let Some(key) = doc
        .block_records
        .get(name)
        .filter(|br| br.entity_handles.is_empty() && !br.flags.is_xref_unloaded)
        .map(|br| br.handle)
    else {
        return;
    };
    let _ = crate::io::xref::resolve_xrefs_for_keys(doc, base_dir, &[key].into_iter().collect());
    scene.bump_geometry();
}

/// The path to store for `request`: full, relative to the saved host, or
/// the file name alone. A relative path needs a saved host; until then the
/// full path is kept, as the reference does.
pub fn stored_path(request: &XrefAttachRequest, host_file: Option<&std::path::Path>) -> String {
    let full = resolve_xref_store_path(&request.path, None);
    match request.path_type {
        Pathtype::Full => full,
        Pathtype::Relative => host_file
            .and_then(|host| {
                crate::io::xref_model::to_pathtype_result(&full, host, Pathtype::Relative).ok()
            })
            .unwrap_or(full),
        Pathtype::None => std::path::Path::new(&full.replace('\\', "/"))
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(full),
    }
}

/// Create (or reuse) the reference definition for `request` and load its
/// content. Returns the block name the INSERT must use.
///
/// A reference of the same name already in the drawing is reused ("Using
/// existing definition."). The self-attach guard runs before this, where the
/// host path is known.
#[cfg(any(test, feature = "test-hooks"))]
pub fn prepare_xref_definition(
    scene: &mut Scene,
    request: &XrefAttachRequest,
    host_file: Option<&std::path::Path>,
) -> String {
    prepare_named_xref_definition(
        scene,
        request,
        host_file,
        &path_to_block_name(&request.path),
    )
}

/// [`prepare_xref_definition`] under a chosen name instead of the file's.
#[cfg(any(test, feature = "test-hooks"))]
pub fn prepare_named_xref_definition(
    scene: &mut Scene,
    request: &XrefAttachRequest,
    host_file: Option<&std::path::Path>,
    stem: &str,
) -> String {
    prepare_named_xref_definition_with(scene, request, host_file, stem, None)
}

/// What a reference to `request` reads: the path stored in the drawing, and
/// the folder it resolves against (a stored relative path against the host
/// folder; a full path or bare file name against the chosen file's). No
/// folder: nothing is read.
pub fn xref_read_inputs(
    request: &XrefAttachRequest,
    host_file: Option<&std::path::Path>,
) -> (String, Option<std::path::PathBuf>) {
    let file_dir = std::path::Path::new(&resolve_xref_store_path(&request.path, None))
        .parent()
        .map(|p| p.to_path_buf());
    let base_dir = match request.path_type {
        Pathtype::Relative => host_file.and_then(|h| h.parent()).map(|p| p.to_path_buf()),
        _ => None,
    }
    .or(file_dir);
    (stored_path(request, host_file), base_dir)
}

/// `prepare_named_xref_definition` with the reference's file already read
/// (off the UI thread, [`crate::io::xref::read_xref_file`] with
/// [`xref_read_inputs`]): it merges `read` and reads no file. With `None` it
/// reads the file here.
pub fn prepare_named_xref_definition_with(
    scene: &mut Scene,
    request: &XrefAttachRequest,
    host_file: Option<&std::path::Path>,
    stem: &str,
    read: Option<crate::io::xref::XrefRead>,
) -> String {
    let stem = stem.to_string();
    if let Some(existing) = existing_reference(scene, &stem) {
        load_empty_reference(scene, &existing, host_file);
        return existing;
    }
    prepare_new_xref_definition(&mut scene.session.document, request, host_file, &stem, read)
}

/// Install a distinct definition, also usable on a private document without a live scene.
pub fn prepare_new_xref_definition(
    doc: &mut document::Document,
    request: &XrefAttachRequest,
    host_file: Option<&std::path::Path>,
    stem: &str,
    read: Option<crate::io::xref::XrefRead>,
) -> String {
    let taken: Vec<String> = doc
        .block_records
        .iter()
        .map(|b| b.name.clone())
        .collect();
    let block_name = unique_block_name(stem, &taken);
    let store_path = stored_path(request, host_file);

    let mut br = BlockRecord::new(&block_name);
    br.handle = doc.allocate_handle();
    br.flags = BlockFlags {
        is_xref: !request.overlay,
        is_xref_overlay: request.overlay,
        anonymous: false,
        has_attributes: false,
        is_external: false,
        // A freshly attached reference is loaded; UNLOAD flips this later.
        is_xref_unloaded: false,
    };
    br.xref_path = store_path.clone();
    let key = br.handle;
    let _ = doc.block_records.add(br);

    // BLOCK / ENDBLK markers linked through the record.
    crate::io::xref::ensure_block_entities(doc, &block_name);

    // Load this reference only.
    let (_, base_dir) = xref_read_inputs(request, host_file);
    match (read, base_dir) {
        (Some(read), Some(_)) => {
            let mut result = Vec::new();
            crate::io::xref::merge_xref_reads(
                doc,
                vec![(block_name.clone(), store_path, key, read)],
                &mut result,
                None,
            );
        }
        (None, Some(base_dir)) => {
            let keys: rustc_hash::FxHashSet<document::types::Handle> = [key].into_iter().collect();
            let _ = crate::io::xref::resolve_xrefs_for_keys(doc, &base_dir, &keys);
        }
        (_, None) => {}
    }

    block_name
}

/// Full-path attach of `path` (kept for callers that only have a path).
#[cfg(any(test, feature = "test-hooks"))]
pub fn prepare_xref_block(
    scene: &mut Scene,
    path: &str,
    host_base_dir: Option<&std::path::Path>,
) -> String {
    let request = XrefAttachRequest {
        path: resolve_xref_store_path(path, host_base_dir),
        overlay: false,
        path_type: Pathtype::Full,
        ignore_units: false,
    };
    prepare_xref_definition(scene, &request, None)
}

#[cfg(test)]
mod tests {
    use super::{
        is_self_attach, path_to_block_name, resolve_xref_store_path, unique_block_name,
        XAttachCommand,
    };
    use crate::command::{CadCommand, CmdResult};
    use document::EntityType;
    use glam::DVec3;

    #[test]
    fn block_name_collision_gets_suffix() {
        assert_eq!(unique_block_name("PLAN", &["PLAN"]), "PLAN_1");
        assert_eq!(unique_block_name("PLAN", &["PLAN", "PLAN_1"]), "PLAN_2");
    }

    #[test]
    fn unique_block_name_is_case_insensitive() {
        assert_eq!(unique_block_name("PLAN", &["plan"]), "PLAN_1");
        assert_eq!(unique_block_name("plan", &["PLAN", "plan_1"]), "plan_2");
        assert_eq!(unique_block_name("NEW", &["PLAN"]), "NEW");
    }

    #[test]
    fn block_name_keeps_the_file_name_case() {
        assert_eq!(path_to_block_name("C:/refs/plan.dwg"), "plan");
        assert_eq!(path_to_block_name("C:\\refs\\Site Plan.dwg"), "Site Plan");
    }

    #[test]
    fn relative_ref_resolves_against_host_base() {
        let base = std::path::Path::new("C:/Drawings");
        assert_eq!(
            resolve_xref_store_path("refs/plan.dwg", Some(base)),
            "C:/Drawings/refs/plan.dwg"
        );
        assert_eq!(
            resolve_xref_store_path("C:/Lib/plan.dwg", Some(base)),
            "C:/Lib/plan.dwg"
        );
        assert_eq!(
            resolve_xref_store_path("refs/plan.dwg", None),
            "refs/plan.dwg"
        );
    }

    #[test]
    fn self_attach_guard_matches_normalized_paths() {
        let host = std::path::Path::new("C:/Drawings/host.dwg");
        let base = std::path::Path::new("C:/Drawings");
        assert!(is_self_attach(host, "C:/Drawings/host.dwg", Some(base)));
        assert!(is_self_attach(host, "c:/Drawings/host.dwg", Some(base)));
        assert!(is_self_attach(host, "C:/Drawings/./host.dwg", Some(base)));
        assert!(is_self_attach(host, "host.dwg", Some(base)));
        assert!(is_self_attach(host, "C:/Drawings/host.dwg", None));
        assert!(!is_self_attach(host, "C:/Drawings/other.dwg", Some(base)));
        assert!(!is_self_attach(host, "other.dwg", Some(base)));
        assert!(!is_self_attach(host, "other.dwg", None));
    }

    #[test]
    fn enter_at_insertion_point_asks_again() {
        let mut cmd = XAttachCommand::with_path("C:/refs/plan.dwg".to_string());
        assert!(matches!(cmd.on_enter(), CmdResult::ReportError(_)));
        assert!(cmd.prompt().contains("Specify insertion point"));
    }

    fn committed(result: Option<CmdResult>) -> document::entities::Insert {
        match result {
            Some(CmdResult::Edit(crate::command::result::DocumentEdit::CommitAndExit(EntityType::Insert(ins)))) => *ins,
            _ => panic!("expected CommitAndExit(Insert)"),
        }
    }

    #[test]
    fn x_scale_then_default_y_and_rotation() {
        let mut cmd = XAttachCommand::with_path("C:/refs/plan.dwg".to_string());
        assert!(matches!(
            cmd.on_point(DVec3::new(10.0, 20.0, 0.0)),
            CmdResult::NeedPoint
        ));
        assert!(cmd.prompt().contains("Enter X scale factor"));
        assert!(matches!(
            cmd.on_text_input("-2"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(cmd.prompt().contains("Enter Y scale factor"));
        assert!(matches!(cmd.on_enter(), CmdResult::NeedPoint));
        assert!(cmd.prompt().contains("Specify rotation angle <0>"));
        let ins = committed(Some(cmd.on_enter()));
        assert_eq!(ins.block_name, "plan");
        assert!((ins.x_scale() + 2.0).abs() < 1e-9);
        assert!((ins.y_scale() + 2.0).abs() < 1e-9);
        // Z follows the size of X, not its sign.
        assert!((ins.z_scale() - 2.0).abs() < 1e-9);
        assert!((ins.insert_point.x - 10.0).abs() < 1e-9);
    }

    #[test]
    fn zero_scale_is_refused() {
        let mut cmd = XAttachCommand::with_path("C:/refs/plan.dwg".to_string());
        cmd.on_point(DVec3::ZERO);
        assert!(matches!(
            cmd.on_text_input("0"),
            Some(CmdResult::ReportError(_))
        ));
        assert!(cmd.prompt().contains("Enter X scale factor"));
    }

    #[test]
    fn xyz_option_takes_three_factors() {
        let mut cmd = XAttachCommand::with_path("C:/refs/plan.dwg".to_string());
        cmd.on_point(DVec3::ZERO);
        cmd.on_text_input("XYZ");
        cmd.on_text_input("2");
        cmd.on_text_input("3");
        cmd.on_text_input("4");
        let ins = committed(cmd.on_text_input("90"));
        assert!((ins.x_scale() - 2.0).abs() < 1e-9);
        assert!((ins.y_scale() - 3.0).abs() < 1e-9);
        assert!((ins.z_scale() - 4.0).abs() < 1e-9);
        assert!((ins.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-6);
    }

    #[test]
    fn corner_pick_sets_x_and_y() {
        let mut cmd = XAttachCommand::with_path("C:/refs/plan.dwg".to_string());
        cmd.on_point(DVec3::ZERO);
        assert!(matches!(
            cmd.on_point(DVec3::new(5.0, 7.0, 0.0)),
            CmdResult::NeedPoint
        ));
        let ins = committed(Some(cmd.on_enter()));
        assert!((ins.x_scale() - 5.0).abs() < 1e-9);
        assert!((ins.y_scale() - 7.0).abs() < 1e-9);
        assert!((ins.z_scale() - 5.0).abs() < 1e-9);
    }

    #[test]
    fn scale_preset_skips_the_scale_prompts() {
        let mut cmd = XAttachCommand::with_path("C:/refs/plan.dwg".to_string());
        cmd.on_text_input("S");
        assert!(cmd.prompt().contains("Specify scale factor for XYZ axes"));
        cmd.on_text_input("2");
        cmd.on_point(DVec3::ZERO);
        assert!(cmd.prompt().contains("Specify rotation angle <0>"));
        let ins = committed(Some(cmd.on_enter()));
        assert!((ins.z_scale() - 2.0).abs() < 1e-9);
    }
}

#[cfg(test)]
mod typed_unit_tests {
    /// A typed reference scale is a factor: arithmetic works, a length does not.
    #[test]
    fn an_xref_scale_is_a_factor() {
        assert_eq!(super::parse_number("=1/50"), Some(0.02));
        assert_eq!(super::parse_number("2m"), None);
    }
}
