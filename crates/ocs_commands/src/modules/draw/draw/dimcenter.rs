// Legacy centre cross and associative centre mark commands.

use crate::t;
use document::entities::{CenterMarkAssociation, CenterMarkSource};
use document::types::Vector3;
use document::{EntityType, Handle, Line};
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult, WorkingPlane};
use crate::modules::draw::draw::centerline::CenterLayerOption;
use crate::scene::centerline::{
    center_measure_is_relative, resolve_center_measure, CenterLineSettings,
};
use crate::command::result::DocumentEdit;

// ── Ribbon definition ─────────────────────────────────────────────────────

// ── Command implementation ────────────────────────────────────────────────

pub struct DimCenterCommand {
    /// The picked entity, injected by the host before `on_entity_pick` runs.
    /// `None` until the host injects it.
    picked: Option<EntityType>,
    plane: WorkingPlane,
}

/// The axes of a centre mark: those of the UCS on a circle that lies in its
/// plane, else the circle's own.
fn mark_axes(ucs: WorkingPlane, x: DVec3, y: DVec3) -> (DVec3, DVec3) {
    let normal = x.cross(y);
    if normal.cross(ucs.z).length() > 1.0e-9 {
        return (x, y);
    }
    (ucs.x, normal.cross(ucs.x))
}

impl Default for DimCenterCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl DimCenterCommand {
    pub fn new() -> Self {
        Self {
            picked: None,
            plane: WorkingPlane::default(),
        }
    }

    /// Extract (center, radius) from a Circle or Arc; `None` for anything else.
    fn center_radius(entity: &EntityType) -> Option<(DVec3, f64, DVec3, DVec3)> {
        match entity {
            EntityType::Circle(circle) => {
                let normal = (circle.normal.x, circle.normal.y, circle.normal.z);
                let center = crate::scene::view::transform::ocs_point_to_wcs(
                    (circle.center.x, circle.center.y, circle.center.z),
                    normal,
                );
                let (x, y) = crate::scene::view::transform::ocs_axes(normal);
                Some((
                    DVec3::new(center.0, center.1, center.2),
                    circle.radius,
                    DVec3::new(x.0, x.1, x.2),
                    DVec3::new(y.0, y.1, y.2),
                ))
            }
            EntityType::Arc(arc) => {
                let normal = (arc.normal.x, arc.normal.y, arc.normal.z);
                let center = crate::scene::view::transform::ocs_point_to_wcs(
                    (arc.center.x, arc.center.y, arc.center.z),
                    normal,
                );
                let (x, y) = crate::scene::view::transform::ocs_axes(normal);
                Some((
                    DVec3::new(center.0, center.1, center.2),
                    arc.radius,
                    DVec3::new(x.0, x.1, x.2),
                    DVec3::new(y.0, y.1, y.2),
                ))
            }
            _ => None,
        }
    }

    /// Build the two cross lines from a center and radius.
    fn build_cross(center: DVec3, radius: f64, x: DVec3, y: DVec3) -> Vec<EntityType> {
        let m = radius * 0.2;
        let to_vector = |point: DVec3| Vector3::new(point.x, point.y, point.z);
        let horizontal = Line::from_points(to_vector(center - x * m), to_vector(center + x * m));
        let vertical = Line::from_points(to_vector(center - y * m), to_vector(center + y * m));
        vec![EntityType::Line(horizontal), EntityType::Line(vertical)]
    }
}

impl CadCommand for DimCenterCommand {
    fn name(&self) -> &'static str {
        "DIMCENTER"
    }

    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn prompt(&self) -> String {
        t!("DIMCENTER  Select arc or circle:").into_owned()
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        match self.picked.as_ref().and_then(Self::center_radius) {
            Some((center, radius, x, y)) => {
                let (x, y) = mark_axes(self.plane, x, y);
                let lines = Self::build_cross(center, radius, x, y);
                CmdResult::Edit(DocumentEdit::ReplaceMany(vec![], lines))
            }
            // Picked something that is not a circle or arc: say so, ask again.
            None => CmdResult::ReportError(t!("Select an arc or a circle.").into_owned()),
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::PickInjection for DimCenterCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(entity);
    }
}

/// Associative centre-mark command. Each accepted pick commits one smart mark
/// and keeps the command active so further circular objects can be selected.
pub struct CenterMarkCommand {
    picked: Option<EntityType>,
    settings: CenterLineSettings,
    layer: CenterLayerOption,
    plane: WorkingPlane,
}

impl CenterMarkCommand {
    pub fn new(settings: CenterLineSettings, layer_names: Vec<String>) -> Self {
        let layer = CenterLayerOption::new("CENTERMARK", settings.layer.clone(), layer_names);
        Self {
            picked: None,
            settings,
            layer,
            plane: WorkingPlane::default(),
        }
    }

    fn build_mark(
        &self,
        source: CenterMarkSource,
        center: DVec3,
        radius: f64,
        x: DVec3,
        y: DVec3,
    ) -> EntityType {
        let diameter = radius * 2.0;
        let association = CenterMarkAssociation {
            source,
            plane_origin: Vector3::new(center.x, center.y, center.z),
            plane_x: Vector3::new(x.x, x.y, x.z),
            plane_y: Vector3::new(y.x, y.y, y.z),
            center: Vector3::new(center.x, center.y, center.z),
            radius,
            cross_size: resolve_center_measure(&self.settings.cross_size, diameter, 0.1),
            cross_gap: resolve_center_measure(&self.settings.cross_gap, diameter, 0.05),
            cross_size_relative: center_measure_is_relative(&self.settings.cross_size),
            cross_gap_relative: center_measure_is_relative(&self.settings.cross_gap),
            extension_length: self.settings.extension,
            length_adjustments: [0.0; 4],
            overshoots: [0.0; 4],
            show_extensions: self.settings.mark_extensions,
            associated: true,
        };
        let mut line = Line::from_points(
            Vector3::new(center.x, center.y, center.z),
            Vector3::new(center.x, center.y, center.z),
        );
        crate::scene::centermark::update_carrier(&mut line, &association);
        EntityType::Line(line)
    }
}

impl CadCommand for CenterMarkCommand {
    fn name(&self) -> &'static str {
        "CENTERMARK"
    }

    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn prompt(&self) -> String {
        if self.layer.active {
            self.layer.prompt()
        } else {
            crate::tr!("center-cmd", "mark-select")
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.layer.active {
            self.layer.options()
        } else {
            vec![CmdOption::new("Layer", "L")]
        }
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn drawing_variable_update(&self) -> Option<(&'static str, String)> {
        self.layer.update()
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.layer.active {
            return self.layer.on_text(text);
        }
        if matches!(
            text.trim()
                .trim_start_matches('_')
                .to_ascii_uppercase()
                .as_str(),
            "L" | "LAYER"
        ) {
            self.layer.active = true;
            return Some(CmdResult::NeedPoint);
        }
        None
    }

    fn on_entity_pick(&mut self, handle: Handle, point: DVec3) -> CmdResult {
        if self.layer.active {
            return self.layer.on_pick(handle);
        }
        let picked = self.picked.take();
        let Some((source, center, radius, x, y)) = picked
            .as_ref()
            .filter(|_| !handle.is_null())
            .and_then(|entity| crate::scene::centermark::picked_mark_source(entity, handle, point))
        else {
            return CmdResult::ReportError(crate::tr!("center-cmd", "mark-invalid"));
        };
        let (x, y) = mark_axes(self.plane, x, y);
        CmdResult::Edit(DocumentEdit::CommitEntity(self.build_mark(source, center, radius, x, y)))
    }

    fn on_point(&mut self, _point: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }
    fn on_enter(&mut self) -> CmdResult {
        if self.layer.active {
            self.layer.active = false;
            return CmdResult::NeedPoint;
        }
        CmdResult::Done
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::PickInjection for CenterMarkCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        if self.layer.active {
            self.layer.inject(entity);
        } else {
            self.picked = Some(entity);
        }
    }
}

impl crate::command::EntityPickOptions for CenterMarkCommand {
    fn typed_point_picks_entity(&self) -> bool {
        true
    }
}

/// CENTERREASSOCIATE: pick one centre mark or centre line, then the circle or
/// arc, or the two lines, it is to follow.
pub struct CenterReassociateCommand {
    target: Option<(Handle, bool)>,
    first: Option<(Handle, DVec3)>,
    picked: Option<EntityType>,
}

impl Default for CenterReassociateCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl CenterReassociateCommand {
    pub fn new() -> Self {
        Self {
            target: None,
            first: None,
            picked: None,
        }
    }
}

impl CadCommand for CenterReassociateCommand {
    fn name(&self) -> &'static str {
        "CENTERREASSOCIATE"
    }
    fn prompt(&self) -> String {
        match (self.target, self.first) {
            (None, _) => crate::tr!("center-cmd", "reassociate-select"),
            (Some((_, true)), _) => crate::tr!("center-cmd", "reassociate-circle"),
            (Some((_, false)), None) => crate::tr!("center-cmd", "reassociate-first"),
            (Some((_, false)), Some(_)) => crate::tr!("center-cmd", "reassociate-second"),
        }
    }
    fn needs_entity_pick(&self) -> bool {
        true
    }
    fn on_entity_pick(&mut self, handle: Handle, point: DVec3) -> CmdResult {
        let picked = self.picked.take().filter(|_| !handle.is_null());
        let Some((target, mark)) = self.target else {
            let kind = picked.as_ref().and_then(|entity| match entity {
                EntityType::Line(line)
                    if CenterMarkAssociation::read(&line.common.extended_data).is_some() =>
                {
                    Some(true)
                }
                EntityType::Line(line)
                    if document::entities::CenterLineAssociation::read(
                        &line.common.extended_data,
                    )
                    .is_some() =>
                {
                    Some(false)
                }
                _ => None,
            });
            if let Some(mark) = kind {
                self.target = Some((handle, mark));
            }
            return CmdResult::NeedPoint;
        };
        if mark {
            let valid = picked
                .as_ref()
                .and_then(|entity| {
                    crate::scene::centermark::picked_mark_source(entity, handle, point)
                })
                .is_some();
            if !valid {
                return CmdResult::ReportError(crate::tr!("center-cmd", "mark-invalid"));
            }
            return CmdResult::Edit(DocumentEdit::ReassociateCenterMark {
                target,
                source: handle,
                point,
            });
        }
        let valid = picked
            .as_ref()
            .and_then(|entity| crate::scene::centerline::picked_source(entity, handle, point))
            .is_some();
        if !valid {
            return CmdResult::ReportError(crate::tr!("center-cmd", "line-invalid"));
        }
        let Some(first) = self.first else {
            self.first = Some((handle, point));
            return CmdResult::NeedPoint;
        };
        if first.0 == handle {
            return CmdResult::ReportError(crate::tr!("center-cmd", "line-same"));
        }
        CmdResult::Edit(DocumentEdit::ReassociateCenterLine {
            target,
            first,
            second: (handle, point),
        })
    }
    fn on_point(&mut self, _point: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Done
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::PickInjection for CenterReassociateCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(entity);
    }
}

impl crate::command::EntityPickOptions for CenterReassociateCommand {
    fn typed_point_picks_entity(&self) -> bool {
        true
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["DIMCENTER", "DCE", "CENTERMARK"]
}); // DimCenterCommand

inventory::submit!(crate::command::CommandStart::new(
    &["CENTERREASSOCIATE"],
    || Box::new(CenterReassociateCommand::new())
));

inventory::submit!(crate::command::CommandStart::new(&["DIMCENTER"], || {
    Box::new(DimCenterCommand::new())
}));
