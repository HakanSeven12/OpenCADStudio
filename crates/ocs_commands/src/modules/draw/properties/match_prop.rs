// Match Properties tool — ribbon definition + CadCommand implementation.

use crate::modules::{IconKind, ModuleEvent, ToolDef};

pub fn tool() -> ToolDef {
    ToolDef {
        id: "MATCHPROP",
        label: "Match",
        icon: IconKind::Svg(include_bytes!("../../../../../../assets/icons/match_prop.svg")),
        event: ModuleEvent::Command("MATCHPROP".to_string()),
    }
}

// ── CadCommand implementation ─────────────────────────────────────────────

use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult, SelectionHoverPreview};
use crate::scene::model::wire_model::WireModel;
use crate::scene::Scene;
use crate::command::result::HostRequest;
use crate::command::result::DocumentEdit;

pub struct MatchPropCommand {
    /// Source handle; NULL until phase 1 is complete.
    src: Handle,
    /// The previous run's source, still in the drawing; Enter at the source
    /// prompt takes it.
    last: Handle,
}

impl MatchPropCommand {
    /// A single preselected object can supply the source; NULL asks for a pick.
    pub fn new(src: Handle) -> Self {
        Self {
            src,
            last: Handle::NULL,
        }
    }

    pub fn with_last(mut self, last: Handle) -> Self {
        self.last = last;
        self
    }

    fn phase1_done(&self) -> bool {
        !self.src.is_null()
    }

    /// The source is set: the active settings line comes before the
    /// destination prompt.
    fn source_taken() -> CmdResult {
        CmdResult::ReportMeasurement(crate::entities::match_props::active_settings_line(
            crate::entities::match_props::match_mode(),
        ))
    }
}

impl CadCommand for MatchPropCommand {
    fn name(&self) -> &'static str {
        "MATCHPROP"
    }

    fn prompt(&self) -> String {
        if !self.phase1_done() {
            crate::t!("MATCHPROP  Select source object:").into_owned()
        } else {
            crate::t!("MATCHPROP  Select destination object(s) or [Settings]:").into_owned()
        }
    }

    // ── Phase 1: single entity pick ───────────────────────────────────────

    fn needs_entity_pick(&self) -> bool {
        !self.phase1_done()
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint; // nothing hit, keep waiting
        }
        self.src = handle;
        Self::source_taken() // move to phase 2 (selection gathering)
    }

    // ── Phase 2: destination selection gathering ──────────────────────────

    fn options(&self) -> Vec<CmdOption> {
        if self.phase1_done() {
            vec![CmdOption::new(crate::t!("Settings").as_ref(), "S")]
        } else {
            Vec::new()
        }
    }

    fn wants_text_input(&self) -> bool {
        self.phase1_done()
    }

    /// S / Settings opens the Property Settings window over the command.
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let word = text.trim().trim_start_matches('_').to_ascii_uppercase();
        (self.phase1_done() && !word.is_empty() && "SETTINGS".starts_with(word.as_str()))
            .then_some(CmdResult::Request(HostRequest::OpenMatchPropSettings(self.src)))
    }

    fn on_enter(&mut self) -> CmdResult {
        if !self.phase1_done() && !self.last.is_null() {
            self.src = self.last;
            return Self::source_taken();
        }
        CmdResult::Cancel
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn hover_entity(&self) -> Option<&dyn crate::command::HoverEntity> {
        Some(self)
    }

    fn hover_entity_mut(&mut self) -> Option<&mut dyn crate::command::HoverEntity> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for MatchPropCommand {
    fn is_selection_gathering(&self) -> bool {
        self.phase1_done()
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        if handles.is_empty() {
            return CmdResult::NeedPoint;
        }
        CmdResult::Edit(DocumentEdit::MatchProperties {
            dest: handles,
            src: self.src,
        })
    }
}

impl crate::command::HoverEntity for MatchPropCommand {
    fn on_hover_entity(&mut self, _handle: Handle, _pt: DVec3) -> Vec<WireModel> {
        vec![]
    }
}

impl crate::command::EntityPickOptions for MatchPropCommand {
    /// A typed coordinate at the source prompt picks the object there.
    fn typed_point_picks_entity(&self) -> bool {
        !self.phase1_done()
    }
    fn entity_pick_includes_fills(&self) -> bool {
        !self.phase1_done()
    }
    fn entity_pick_highlights_hover(&self) -> bool {
        !self.phase1_done()
    }
    fn entity_pick_acquire_previews(&self, scene: &Scene, handle: Handle) -> Vec<WireModel> {
        if self.phase1_done() || handle.is_null() {
            return vec![];
        }
        scene.matchprop_source_highlight_wires(handle)
    }
}

impl crate::command::SelectionOptions for MatchPropCommand {
    fn selection_hover_preview_enabled(&self) -> bool {
        self.phase1_done()
    }
    fn selection_hover_preview(
        &self,
        scene: &Scene,
        hovered: Option<Handle>,
    ) -> Option<SelectionHoverPreview> {
        if !self.phase1_done() {
            return None;
        }

        let mut preview = SelectionHoverPreview::default();
        // The source is the property reference for the command's entire
        // lifetime, so keep its glow through every destination application.
        preview
            .wires
            .extend(scene.matchprop_source_highlight_wires(self.src));
        // A hatch source also glows over its fill; the source keeps its own
        // fill underneath, so nothing is hidden for it.
        preview
            .hatches
            .extend(scene.matchprop_source_highlight_hatches(self.src));
        if let Some(target) = hovered.filter(|target| *target != self.src) {
            if let Some((mut wires, hatches)) = scene.matchprop_target_preview(self.src, target) {
                preview
                    .wires
                    .extend(scene.matchprop_target_glow_wires(&wires));
                preview.wires.append(&mut wires);
                // The restyled fill replaces the target's own: hide the
                // original so its old pattern does not show through.
                if !hatches.is_empty() {
                    preview.hidden.push(target);
                }
                preview.hatches.extend(hatches);
            }
        }
        Some(preview)
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["MATCHPROP"]
}); // MatchPropCommand

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge};
    use document::types::Vector2;
    use crate::scene::model::hatch_model::{HatchModel, HatchPattern};
    use document::EntityType;

    fn square_hatch(x0: f64, name: &str, scale: f64) -> EntityType {
        let mut hatch = Hatch::new();
        hatch.is_solid = false;
        hatch.pattern.name = name.to_string();
        hatch.pattern_scale = scale;
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            [[x0, 0.0], [x0 + 10.0, 0.0], [x0 + 10.0, 10.0], [x0, 10.0]]
                .into_iter()
                .map(|p| Vector2::new(p[0], p[1]))
                .collect(),
            true,
        )));
        hatch.paths.push(path);
        EntityType::Hatch(Box::new(hatch))
    }

    fn two_hatches() -> (Scene, Handle, Handle) {
        let mut scene = Scene::new();
        let left = scene.add_entity(square_hatch(0.0, "AR-CONC", 2.0));
        let right = scene.add_entity(square_hatch(20.0, "ANSI31", 1.0));
        (scene, left, right)
    }

    #[test]
    fn source_phase_has_no_property_preview() {
        let (scene, left, right) = two_hatches();
        let cmd = MatchPropCommand::new(Handle::NULL);
        assert!(!cmd.selection_options().is_some_and(|c| c.selection_hover_preview_enabled()));
        assert!(cmd.selection_options().and_then(|c| c.selection_hover_preview(&scene, Some(right))).is_none());
        // Hover during the source pick only highlights the hovered object.
        assert!(cmd.entity_pick_options().map_or(vec![], |c| c.entity_pick_acquire_previews(&scene, right)).len() > 0);
        let _ = left;
    }

    #[test]
    fn destination_hover_previews_target_with_source_pattern_and_hides_original() {
        let (scene, left, right) = two_hatches();
        let cmd = MatchPropCommand::new(left);
        let preview = cmd
            .selection_options().and_then(|c| c.selection_hover_preview(&scene, Some(right)))
            .expect("destination phase previews");
        let dest: Vec<_> = preview
            .hatches
            .iter()
            .filter(|h| h.entity == Some(right))
            .collect();
        assert_eq!(dest.len(), 1, "the destination is overlaid once");
        assert_eq!(dest[0].name, "AR-CONC");
        assert_eq!(preview.hidden, vec![right], "original fill must not show through");
    }

    #[test]
    fn destination_phase_without_hover_or_over_source_overlays_only_the_source() {
        let (scene, left, _) = two_hatches();
        let cmd = MatchPropCommand::new(left);
        let none = cmd.selection_options().and_then(|c| c.selection_hover_preview(&scene, None)).unwrap();
        assert!(none.hatches.iter().all(|h| h.entity == Some(left)) && none.hidden.is_empty());
        let on_source = cmd.selection_options().and_then(|c| c.selection_hover_preview(&scene, Some(left))).unwrap();
        assert!(on_source.hatches.iter().all(|h| h.entity == Some(left)) && on_source.hidden.is_empty());
    }

    #[test]
    fn picked_hatch_source_highlights_its_fill_not_only_its_outline() {
        let (scene, left, _) = two_hatches();
        let cmd = MatchPropCommand::new(left);
        let preview = cmd
            .selection_options().and_then(|c| c.selection_hover_preview(&scene, None))
            .expect("destination phase previews");
        assert!(!preview.hatches.is_empty(), "source fill must be highlighted");
        assert!(preview.hatches.iter().all(|h| h.entity == Some(left)));
        assert!(preview.hidden.is_empty(), "the source keeps its own fill");
    }

    /// A pattern source glows along its pattern lines too (a faint halo under
    /// a thin stroke), and its outline is lighter than a plain object's glow.
    /// Geometry and strength are checked, not pixels.
    #[test]
    fn picked_hatch_source_pattern_lines_glow_and_the_outline_stays_light() {
        let (scene, _, right) = two_hatches();
        let cmd = MatchPropCommand::new(right);
        let preview = cmd
            .selection_options()
            .and_then(|c| c.selection_hover_preview(&scene, None))
            .expect("destination phase previews");
        let alpha = |h: &&HatchModel| h.color[3];
        let weight = |h: &&HatchModel| h.line_weight_px;
        let max_alpha = preview.hatches.iter().map(|h| alpha(&h)).fold(0.0, f32::max);
        assert!(
            preview.hatches.iter().all(|h| matches!(h.pattern, HatchPattern::Pattern(_))),
            "pattern lines glow, not a solid wash"
        );
        assert!(max_alpha <= 0.5, "pattern lines are lighter than a solid highlight: {max_alpha}");
        let wide = preview.hatches.iter().map(|h| weight(&h)).fold(0.0, f32::max);
        let thin = preview.hatches.iter().map(|h| weight(&h)).fold(f32::MAX, f32::min);
        assert!(wide > thin, "a halo wider than the stroke: {wide} vs {thin}");
        let boundary = preview.wires.iter().map(|w| w.color[3]).fold(0.0, f32::max);
        assert!(boundary < 0.3, "outline glow is lighter than other sources' 0.48: {boundary}");
    }
}
