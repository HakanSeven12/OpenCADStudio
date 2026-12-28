// -POINTCLOUDATTACH — attach a point cloud: a scan (.rcs), a project of scans
// (.rcp) or a LAS file (.las, or .laz when it is compressed).
//
//   Path to point cloud file to attach:
//   Specify insertion point <0,0>:      Current insertion point: X = 5.5, Y = 2, Z = 3
//   Specify scale factor <1>:           Current scale factor: 2.500000
//   Specify rotation angle <0>:         Current rotate angle: 30
//   1 point cloud attached
//
// The insertion prompt takes the option Georeferencing: whether the cloud is
// on the survey's coordinates and at the scale of the grid, and if it is only
// the first, the combined factor for its plan. Without it both are yes.
//
// The definition (one per file, in ACAD_POINTCLOUD_EX_DICT) is created with
// the cloud when it is placed, so a cancelled attach leaves nothing and undo
// removes both.

use std::path::PathBuf;

use glam::DVec3;

use crate::command::requests::CloudGeoreference;
use crate::command::{CadCommand, CmdResult, InputKind, WorkingPlane};
use crate::modules::IconKind;
use crate::scene::model::point_cloud::PendingRead;
pub use crate::command::requests::{AttachOptions, PointCloudPlacement};
use crate::command::result::HostRequest;
use crate::command::result::DocumentEdit;

pub const ICON: IconKind = IconKind::Svg(include_bytes!("../../../../../assets/icons/pc_attach.svg"));

impl Default for AttachOptions {
    fn default() -> Self {
        // The command line attaches with a relative path, as the dialog
        // does by default.
        Self {
            stored: None,
            relative: true,
            locked: None,
            zoom: false,
            scale: None,
            rotation: None,
            georeference: CloudGeoreference::default(),
            read: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Path,
    Insertion,
    /// The option Georeferencing, back to the insertion point after it.
    Georeferenced,
    Scaled,
    Factor,
    Fixed,
    Scale,
    Rotation,
}

pub struct PointCloudAttachCommand {
    step: Step,
    path: PathBuf,
    insertion: DVec3,
    scale: f64,
    plane: WorkingPlane,
    options: AttachOptions,
    /// The drawing has a coordinate system to work a factor out from.
    coordinate_system: bool,
}

/// A number as the reference echoes a coordinate or an angle: no trailing
/// zeros.
fn plain(value: f64) -> String {
    crate::entities::underlay::plain_number(value)
}

impl PointCloudAttachCommand {
    pub fn new() -> Self {
        Self {
            step: Step::Path,
            path: PathBuf::new(),
            insertion: DVec3::ZERO,
            scale: 1.0,
            plane: WorkingPlane::default(),
            options: AttachOptions::default(),
            coordinate_system: false,
        }
    }

    /// Says that the drawing has a coordinate system, so that the combined
    /// factor can be worked out.
    pub fn with_coordinate_system(mut self, there: bool) -> Self {
        self.coordinate_system = there;
        self
    }

    /// From the Attach Point Cloud dialog: the file chosen, what it set.
    pub fn from_dialog(path: PathBuf, options: AttachOptions) -> Self {
        let mut command = Self::with_file(path);
        command.options = options;
        command
    }

    /// Starts at the insertion point, the file already chosen.
    pub fn with_file(path: PathBuf) -> Self {
        let mut command = Self::new();
        command.path = path;
        command.step = Step::Insertion;
        command
    }

    fn accept_path(&mut self, text: &str) -> CmdResult {
        let text = text.trim().trim_matches('"');
        if text.is_empty() {
            return CmdResult::ReportError("Filename cannot be blank".to_string());
        }
        let path = PathBuf::from(text);
        // A file that is not there is asked for again.
        if !path.is_file() {
            return CmdResult::ReportError(format!(
                "{} not found.",
                crate::entities::underlay::display_path(text)
            ));
        }
        // The host reads the file off the UI thread; if no scan can be read,
        // it says so and the command ends.
        self.path = path.clone();
        self.step = Step::Insertion;
        let (sender, read) = PendingRead::new();
        self.options.read = Some(read);
        CmdResult::Request(HostRequest::ReadPointCloud(path, sender))
    }

    /// Yes or No to one of the two questions; Enter is Yes.
    fn accept_answer(&mut self, text: &str) -> CmdResult {
        let yes = match text.trim().to_ascii_uppercase().as_str() {
            "" | "Y" | "YES" => true,
            "N" | "NO" => false,
            _ => return CmdResult::ReportError(crate::t!("Yes or No?").into_owned()),
        };
        let said = &mut self.options.georeference;
        if self.step == Step::Georeferenced {
            *said = CloudGeoreference { georeferenced: yes, ..CloudGeoreference::default() };
            self.step = Step::Scaled;
        } else {
            said.scaled = yes;
            self.step = if said.scales() { Step::Factor } else { Step::Insertion };
        }
        CmdResult::NeedPoint
    }

    fn accept_factor(&mut self, text: &str) -> CmdResult {
        if text.trim().is_empty() {
            if !self.coordinate_system {
                return CmdResult::ReportError(crate::t!("Value must be positive and nonzero.").into_owned());
            }
            self.options.georeference.factor = None;
        } else {
            match super::typed_attach_scale(text).filter(|factor| *factor > 0.0) {
                Some(factor) => self.options.georeference.factor = Some(factor),
                None => return CmdResult::ReportError(crate::t!("Value must be positive and nonzero.").into_owned()),
            }
        }
        self.step = Step::Fixed;
        CmdResult::NeedPoint
    }

    fn accept_fixed(&mut self, point: Option<DVec3>) -> CmdResult {
        self.options.georeference.fixed = point.map(|point| point.truncate());
        self.step = Step::Insertion;
        CmdResult::NeedPoint
    }

    fn accept_insertion(&mut self, point: DVec3) -> CmdResult {
        self.insertion = point;
        self.step = Step::Scale;
        let local = self.plane.to_local(point);
        let message = format!(
            "Current insertion point: X = {}, Y = {}, Z = {}",
            plain(local.x),
            plain(local.y),
            plain(local.z)
        );
        // Scale and rotation the dialog set are not asked for.
        let Some(scale) = self.options.scale else {
            return CmdResult::ReportMeasurement(message);
        };
        self.scale = scale;
        self.step = Step::Rotation;
        match self.options.rotation {
            Some(degrees) => self.placed(degrees, message),
            None => CmdResult::ReportMeasurement(message),
        }
    }

    fn accept_scale(&mut self, text: &str) -> CmdResult {
        let scale = if text.trim().is_empty() {
            1.0
        } else {
            match super::typed_attach_scale(text) {
                Some(scale) => scale,
                None => {
                    return CmdResult::ReportError(
                        "Requires numeric distance or second point.".to_string(),
                    )
                }
            }
        };
        if scale <= 0.0 {
            return CmdResult::ReportError("Value must be positive and nonzero.".to_string());
        }
        self.scale = scale;
        self.step = Step::Rotation;
        let message = format!("Current scale factor: {scale:.6}");
        match self.options.rotation {
            Some(degrees) => self.placed(degrees, message),
            None => CmdResult::ReportMeasurement(message),
        }
    }

    fn accept_rotation(&mut self, degrees: f64) -> CmdResult {
        self.placed(degrees, format!("Current rotate angle: {}", plain(degrees)))
    }

    fn placed(&mut self, degrees: f64, message: String) -> CmdResult {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let x = (self.plane.x * cos + self.plane.y * sin) * self.scale;
        let y = (self.plane.y * cos - self.plane.x * sin) * self.scale;
        CmdResult::Edit(DocumentEdit::AttachPointCloud {
            placement: PointCloudPlacement {
                path: self.path.clone(),
                insertion: self.insertion,
                axes: [x, y, self.plane.z * self.scale],
                options: self.options.clone(),
            },
            message,
        })
    }
}

impl CadCommand for PointCloudAttachCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "POINTCLOUDATTACH"
    }

    fn prompt(&self) -> String {
        match self.step {
            Step::Path => "Path to point cloud file to attach:",
            Step::Insertion => "Specify insertion point or [Georeferencing] <0,0>:",
            Step::Georeferenced => return crate::t!("Is the point cloud georeferenced? [Yes/No] <Yes>:").into_owned(),
            Step::Scaled => return crate::t!("Is it scaled to grid? [Yes/No] <Yes>:").into_owned(),
            Step::Factor if self.coordinate_system => {
                return crate::t!("Specify combined scale factor (grid and height) <from its position>:").into_owned()
            }
            Step::Factor => {
                return crate::t!("The drawing has no coordinate system (GEOGRAPHICLOCATION). Specify combined scale factor (grid and height):").into_owned()
            }
            Step::Fixed => return crate::t!("Specify the point that stays in place, such as the scanner <middle of the cloud>:").into_owned(),
            Step::Scale => "Specify scale factor <1>:",
            Step::Rotation => "Specify rotation angle <0>:",
        }
        .to_string()
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::Path => InputKind::FreeText,
            Step::Insertion | Step::Fixed => InputKind::Point,
            _ => InputKind::SingleToken,
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            Step::Insertion => self.accept_insertion(pt),
            Step::Fixed => self.accept_fixed(Some(pt)),
            // A second point gives the angle from the insertion point.
            Step::Rotation => {
                let d = self.plane.vector_to_local(pt - self.insertion);
                self.accept_rotation(d.y.atan2(d.x).to_degrees())
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        Some(match self.step {
            Step::Path => self.accept_path(text),
            Step::Insertion if matches!(text.trim().to_ascii_uppercase().as_str(), "G" | "GEOREFERENCING") => {
                self.step = Step::Georeferenced;
                CmdResult::NeedPoint
            }
            Step::Insertion | Step::Fixed => CmdResult::ReportError("Invalid point.".to_string()),
            Step::Georeferenced | Step::Scaled => self.accept_answer(text),
            Step::Factor => self.accept_factor(text),
            Step::Scale => self.accept_scale(text),
            Step::Rotation => match super::typed_attach_rotation(text) {
                Some(degrees) => self.accept_rotation(degrees),
                None => CmdResult::ReportError(
                    "Requires valid numeric angle or second point.".to_string(),
                ),
            },
        })
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Path => self.accept_path(""),
            Step::Insertion => self.accept_insertion(self.plane.origin),
            Step::Georeferenced | Step::Scaled => self.accept_answer(""),
            Step::Factor => self.accept_factor(""),
            Step::Fixed => self.accept_fixed(None),
            Step::Scale => self.accept_scale(""),
            Step::Rotation => self.accept_rotation(0.0),
        }
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["POINTCLOUDATTACH", "-POINTCLOUDATTACH"]
});

#[cfg(test)]
mod typed_unit_tests {
    use super::*;

    /// The scale prompt reads a factor: arithmetic works, a length does not.
    #[test]
    fn the_scale_prompt_reads_a_factor() {
        let scale = |text: &str| {
            let mut command = PointCloudAttachCommand::new();
            command.step = Step::Scale;
            let _ = command.on_text_input(text);
            (command.step == Step::Rotation).then_some(command.scale)
        };
        assert_eq!(scale("=3/2"), Some(1.5));
        assert_eq!(scale("2m"), None);
    }
}
