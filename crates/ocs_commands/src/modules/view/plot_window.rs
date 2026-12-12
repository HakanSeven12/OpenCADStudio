// PLOTWINDOW command — pick two corners to define the plot window area.
//
// In both model and paper space the host stores the picked rectangle for the
// plot dialog; committing the dialog persists it to layout PlotSettings.

use crate::command::{CadCommand, CmdResult};
use crate::scene::model::wire_model::WireModel;
use crate::t;
use glam::DVec3;
use crate::command::result::DocumentEdit;

pub struct PlotWindowCommand {
    p1: Option<DVec3>,
    /// View twist (radians): the window's sides follow the screen.
    pub twist: f64,
}

impl Default for PlotWindowCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl PlotWindowCommand {
    pub fn new() -> Self {
        Self { p1: None, twist: 0.0 }
    }
}

impl CadCommand for PlotWindowCommand {
    fn name(&self) -> &'static str {
        "PLOTWINDOW"
    }

    fn prompt(&self) -> String {
        if self.p1.is_none() {
            t!("PLOTWINDOW  Specify first corner of plot window:").into_owned()
        } else {
            t!("PLOTWINDOW  Specify opposite corner:").into_owned()
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.p1 {
            None => {
                self.p1 = Some(pt);
                CmdResult::NeedPoint
            }
            Some(p1) => CmdResult::Edit(DocumentEdit::SetPlotWindow { p1, p2: pt }),
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        let p1 = self.p1?;
        // The other two corners lie along the view's axes from these two.
        let axis = glam::DVec3::new(self.twist.cos(), self.twist.sin(), 0.0);
        let along = (pt - p1).dot(axis);
        let c1 = (p1 + axis * along).as_vec3();
        let c2 = (pt - axis * along).as_vec3();
        let pt = pt.as_vec3();
        let p1 = p1.as_vec3();
        // Draw the selection rectangle.
        Some(WireModel {
            bg_adapt: None,
            point_marker: None,
            world_width: 0.0,
            depth_override: None,
            display_visible: true,
            snap_only: false,
            plot_visible: true,
            fill_is_3d: false,
            fill_is_2d_solid: false,
            solid_normal: None,
            render_instance: None,
            dash_from_start: false,
            name: "plotwindow_preview".into(),
            color: WireModel::CYAN,
            selected: false,
            pattern_length: 0.0,
            pattern: [0.0; 8],
            line_weight_px: 1.0,
            aci: 0,
            aabb: WireModel::UNBOUNDED_AABB,
            plinegen: true,
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                taper_widths: Vec::new(),
                pattern_stations: Vec::new(),
                text_verts: Vec::new(),
                points: vec![
                    [p1.x, p1.y, p1.z],
                    [c1.x, c1.y, p1.z],
                    [c1.x, c1.y, p1.z],
                    [pt.x, pt.y, pt.z],
                    [pt.x, pt.y, pt.z],
                    [c2.x, c2.y, pt.z],
                    [c2.x, c2.y, pt.z],
                    [p1.x, p1.y, p1.z],
                ].into(),
                points_low: Default::default(),
                snap_pts: vec![],
                tangent_geoms: vec![],
                key_vertices: vec![],
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        })
    }

    fn drag_selection(&self) -> Option<&dyn crate::command::DragSelection> {
        Some(self)
    }

    fn drag_selection_mut(&mut self) -> Option<&mut dyn crate::command::DragSelection> {
        Some(self)
    }
}

impl crate::command::DragSelection for PlotWindowCommand {
    fn window_corner_pick(&self) -> bool {
        // Free rectangle corners — exempt from Ortho/Polar (#363/#291 class).
        true
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["PLOTWINDOW"]
}); // PlotWindowCommand
