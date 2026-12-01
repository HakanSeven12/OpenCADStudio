use crate::command::{CadCommand, CmdOption, CmdResult, PointPickContext};
use crate::scene::block_alignment::{Alignment, Targets};
use crate::scene::WireModel;
use document::{Document, EntityType, Handle};
use glam::{DQuat, DVec3};
use crate::command::result::DocumentEdit;

pub struct AlignmentCommand {
    document: u64,
    alignment: Alignment,
    targets: Targets,
    context: Option<PointPickContext>,
    flipped: bool,
    hidden: [Handle; 1],
    cached_wires: Vec<WireModel>,
}

impl AlignmentCommand {
    #[allow(dead_code)]
    pub fn new(document: u64, alignment: Alignment, targets: Targets) -> Self {
        Self::with_cached_wires(document, alignment, targets, Vec::new())
    }

    pub fn with_cached_wires(
        document: u64,
        alignment: Alignment,
        targets: Targets,
        cached_wires: Vec<WireModel>,
    ) -> Self {
        let hidden = [alignment.reference.common.handle];
        Self {
            document,
            alignment,
            targets,
            context: None,
            flipped: false,
            hidden,
            cached_wires,
        }
    }
}

impl CadCommand for AlignmentCommand {
    fn name(&self) -> &'static str {
        "BLOCKALIGNMENTGRIP"
    }
    fn prompt(&self) -> String {
        crate::t!("Specify alignment grip position or [Flip] (Escape cancels):").into_owned()
    }
    fn options(&self) -> Vec<CmdOption> {
        vec![CmdOption::new(crate::t!("Flip").as_ref(), "Flip")]
    }
    fn on_point(&mut self, cursor: DVec3) -> CmdResult {
        if let Err(error) = self
            .targets
            .pose(&self.alignment, cursor, self.context, self.flipped)
        {
            return CmdResult::ReportError(crate::t!(error).into_owned());
        }
        CmdResult::Edit(DocumentEdit::AlignBlockReference {
            document: self.document,
            alignment: Box::new(self.alignment.clone()),
            cursor,
            context: self.context,
            flipped: self.flipped,
        })
    }
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if matches!(text.trim().to_ascii_uppercase().as_str(), "F" | "FLIP") {
            self.flipped = !self.flipped;
            Some(CmdResult::NeedPoint)
        } else {
            None
        }
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_preview_wires(&mut self, cursor: DVec3) -> Vec<WireModel> {
        if self.cached_wires.is_empty() {
            return Vec::new();
        }
        let Ok((destination, angle)) =
            self.targets
                .pose(&self.alignment, cursor, self.context, self.flipped)
        else {
            return Vec::new();
        };
        if !destination.is_finite()
            || !angle.is_finite()
            || self.alignment.plane.to_local(destination).z.abs() > 1e-7
        {
            return Vec::new();
        }
        let anchor = self.alignment.anchor;
        let axis = self.alignment.plane.z.normalize_or_zero();
        let rot = DQuat::from_axis_angle(axis, angle);
        self.cached_wires
            .iter()
            .map(|wire| {
                wire.mapped_preserving_style(|p| destination + rot * (p - anchor))
            })
            .collect()
    }

    fn scene_placement(&self) -> Option<&dyn crate::command::ScenePlacement> {
        Some(self)
    }

    fn scene_placement_mut(&mut self) -> Option<&mut dyn crate::command::ScenePlacement> {
        Some(self)
    }

    fn cursor_constraint(&self) -> Option<&dyn crate::command::CursorConstraint> {
        Some(self)
    }

    fn preview_extras(&self) -> Option<&dyn crate::command::PreviewExtras> {
        Some(self)
    }

    fn preview_extras_mut(&mut self) -> Option<&mut dyn crate::command::PreviewExtras> {
        Some(self)
    }
}

impl crate::command::PreviewExtras for AlignmentCommand {
    fn preview_wires_replace_entities(&self) -> bool {
        !self.cached_wires.is_empty()
    }
    fn preview_entities(&mut self, _doc: &Document, cursor: DVec3) -> Vec<EntityType> {
        self.targets
            .pose(&self.alignment, cursor, self.context, self.flipped)
            .ok()
            .and_then(|(point, angle)| self.alignment.transformed(point, angle).ok())
            .into_iter()
            .collect()
    }
    fn preview_hidden_handles(&self) -> &[Handle] {
        &self.hidden
    }
}

impl crate::command::CursorConstraint for AlignmentCommand {
    fn cursor_plane(&self) -> Option<(DVec3, DVec3)> {
        Some((self.alignment.plane.z, self.alignment.anchor))
    }
}

impl crate::command::ScenePlacement for AlignmentCommand {
    fn wants_point_pick_context(&self) -> bool {
        true
    }
    fn set_point_pick_context(&mut self, context: Option<PointPickContext>) {
        self.context = context;
    }
}
