//! The value boxes and the prompt beside the cursor.

use super::super::*;
use crate::command::DynRole;
use crate::entities::common::{format_angle, format_length};

/// The cursor's place and the values the boxes show until one is typed.
struct LiveValues {
    cursor: glam::DVec3,
    base: Option<glam::DVec3>,
    /// The value the command or grip measures itself.
    value: Option<f64>,
    /// The width and height of a rectangle being drawn.
    rectangle: Option<(f64, f64)>,
    /// The distance along the acquired tracking ray.
    tracking: Option<f64>,
}

impl OpenCADStudio {
    /// Dynamic input overlay — editable boxes near the cursor, one per
    /// quantity the active command is asking for (X/Y, or polar
    /// distance+angle, or a single distance/angle). TAB moves focus
    /// between boxes; typing locks a box to a fixed value while the
    /// rest keep tracking the cursor. The field set is maintained in
    /// `tab.dyn_fields` by `sync_dyn_fields`.
    pub(super) fn dynamic_input_layer<'a>(
        &'a self,
        i: usize,
        tab: &'a DocumentTab,
    ) -> Option<Element<'a, Message>> {
        if i == self.active_tab && self.dyn_boxes_shown() {
            // A ribbon launch can precede the first pointer move in this view.
            // There is no chord to dimension until the preview has an endpoint.
            if tab.dyn_guide == crate::command::DynGuide::ArcContinuation
                && tab.scene.previews.preview_wires.is_empty()
                && tab.dyn_fields.iter().all(|field| field.buffer.is_none())
            {
                return None;
            }
            Some(self.value_boxes(i, tab))
        } else if self.cursor_prompt_shown() {
            self.cursor_prompt(i, tab)
        } else {
            None
        }
    }

    /// The value boxes with the prompt under them.
    fn value_boxes<'a>(&'a self, i: usize, tab: &'a DocumentTab) -> Element<'a, Message> {
        // Use the same point as the preview, including ORTHO, tracking,
        // typed constraints and the solved point of a tangent snap.
        let w = if tab.dyn_guide == crate::command::DynGuide::ArcContinuation {
            match tab.active_cmd.as_ref().and_then(|cmd| cmd.tangent_input())
                .map(|cmd| cmd.preview_tangent_state())
            {
                Some(crate::command::PreviewTangentState::Contact(pt)) => pt,
                _ => tab.last_cursor_world,
            }
        } else {
            tab.last_cursor_world
        };
        let arc = tab.dyn_guide.is_arc_construction();
        let projected = |pt| if arc { world_on_canvas(tab, pt) } else { None };
        let label_screen = tab
            .active_cmd
            .as_ref()
            .and_then(|command| command.dynamic_input().and_then(|c| c.dyn_label_point(w)))
            .and_then(|world| world_on_canvas(tab, world));
        // The length of a stretched arc reads outside its middle.
        let arc_length_screen = self
            .grip_arc_middle(i)
            .and_then(|world| world_on_canvas(tab, world))
            .zip(tab.last_point_screen)
            .map(|(middle, centre)| {
                let out = middle - centre;
                let length = out.x.hypot(out.y).max(1.0);
                middle + out * (28.0 / length)
            });
        let rectangle_values = tab
            .dyn_rect_frame()
            .map(|(opposite, width_axis, height_axis)| {
                let delta = w - opposite;
                (delta.dot(width_axis).abs(), delta.dot(height_axis).abs())
            });
        let live = LiveValues {
            cursor: w,
            base: tab.dyn_anchor.or(self.point_input.last_point),
            value: self.dyn_live_value(tab, w),
            rectangle: rectangle_values,
            tracking: self.dyn_tracking_distance(i, tab, w),
        };
        let rectangle_label_screens = rectangle_label_screens(tab, w);
        let boxes: Vec<crate::ui::overlay::DynBox> = tab
            .dyn_fields
            .iter()
            .enumerate()
            .filter(|(idx, _)| self.dyn_box_visible(i, *idx))
            .map(|(idx, f)| {
                crate::ui::overlay::DynBox {
                    label: f.role.label().to_string(),
                    value: {
                        let mut text = self.dyn_box_value(i, tab, f, &live);
                        // Decimal angles elsewhere in the editor are bare numbers.
                        // Mark a live angular dimension, never the editable buffer.
                        if arc && f.role == DynRole::Angle && f.buffer.is_none()
                            && crate::entities::common::unit_context().aunits == 0
                        {
                            text.push('°');
                        }
                        text
                    },
                    active: idx == tab.dyn_active,
                    locked: f.locked(),
                    role: f.role,
                    center: rectangle_label_screens.and_then(|(width, height)| match f.role {
                        DynRole::Width => Some(width),
                        DynRole::Height => Some(height),
                        _ => None,
                    })
                    .or(arc_length_screen
                        .filter(|_| f.role == DynRole::Distance)),
                }
            })
            .collect();
        let mut prompt = self.value_boxes_prompt(tab);
        if tab.dyn_guide == crate::command::DynGuide::ArcContinuation
            && self.drafting_ortho(i) && !prompt.is_empty()
            && tab.snap_result.is_none() && self.otrack.otrack_active.is_none()
            && self.command_line.input.is_empty()
        {
            if let [distance, angle] = boxes.as_slice() {
                prompt = format!("{}  {} < {}", crate::tr!("ui", "ortho-mode"), distance.value, angle.value);
            }
        }
        crate::ui::overlay::dynamic_input_overlay(
            crate::ui::overlay::DynPoints {
                cursor: tab.last_cursor_screen,
                guide_end: projected(w),
                base: live.base.and_then(projected).or(tab.last_point_screen),
                reference: tab.dyn_ref.and_then(projected).or(tab.dyn_ref_screen),
                label: label_screen,
            },
            tab.dyn_guide,
            boxes,
            prompt,
            self.tracking_hint(),
        )
    }

    /// What one box shows: the typed text, or the value it would take now.
    fn dyn_box_value(
        &self,
        i: usize,
        tab: &DocumentTab,
        f: &crate::app::tab_document::DynFieldEntry,
        live: &LiveValues,
    ) -> String {
        if let Some(typed) = &f.buffer {
            return typed.clone();
        }
        if let Some(text) = self.grip_dimension_text(i, f.role, live.cursor) {
            return text;
        }
        if let Some((width, height)) = live.rectangle {
            return match f.role {
                DynRole::Width => format_length(width),
                DynRole::Height => format_length(height),
                _ => String::new(),
            };
        }
        match (live.value, live.tracking, f.component) {
            // An angle step with a command-supplied live value
            // (ARC span / direction) shows it in degrees.
            (Some(lv), _, DynComponent::Angle) => format_angle(lv.to_radians()),
            (Some(lv), _, DynComponent::Distance) => format_length(lv),
            (Some(lv), _, DynComponent::Scalar) => format!("{lv:.4}"),
            // The displayed live distance must use the same
            // acquired tracking origin as the guide and typed
            // distance placement, not the last picked point.
            (_, Some(distance), DynComponent::Distance) => {
                format_length(distance * f.role.value_scale() as f64)
            }
            _ => dyn_component_value(
                f,
                live.cursor,
                live.base,
                &tab.ucs_xform(),
                self.dyn_ui.dyn_user_reshaped,
                self.dyn_ui.dyn_coord_absolute,
            ),
        }
    }

    /// A single distance field on an acquired tracking ray is measured
    /// from the acquired OSNAP/OTRACK point, not from the command's
    /// previous point (or from WCS zero before the first pick).
    /// Keep typed fields and ordinary polar distance inputs unchanged.
    fn dyn_tracking_distance(&self, i: usize, tab: &DocumentTab, w: glam::DVec3) -> Option<f64> {
        if tab.dyn_fields.len() == 1
            && tab.dyn_fields[0].component == DynComponent::Distance
        {
            self.active_distance_ray(i)
                .and_then(|(origin, direction)| {
                    let axis = direction.try_normalize()?;
                    Some((w - origin).dot(axis).abs())
                })
        } else {
            None
        }
    }

    /// A command may drive a typed scalar by mouse (e.g. a
    /// perpendicular distance to a picked object); show that live
    /// value in the box until the user types over it.
    fn dyn_live_value(&self, tab: &DocumentTab, w: glam::DVec3) -> Option<f64> {
        tab
            .active_cmd
            .as_ref()
            .and_then(|c| c.dynamic_input().and_then(|c| c.dyn_live_value(w)))
            .or_else(|| {
                let grip = tab.active_grip.as_ref()?;
                let action = grip.mode.menu_action()?;
                let original = self
                    .grip_edit.grip_originals
                    .iter()
                    .find(|(handle, _)| *handle == grip.handle)
                    .map(|(_, entity)| entity)?;
                crate::scene::view::dispatch::grip_menu_point_value(
                    original,
                    grip.grip_id,
                    action,
                    w,
                )
                // A radius prompt that takes the diameter shows it too.
                .map(|value| match &self.grip_edit.grip_pending {
                    Some(pending) if pending.diameter => value * 2.0,
                    _ => value,
                })
            })
    }

    /// The prompt line under the value boxes, with what is typed.
    fn value_boxes_prompt(&self, tab: &DocumentTab) -> String {
        let mut prompt = tab
            .active_cmd
            .as_ref()
            .map(|c| match (&self.point_ui.point_name, c.point_field()) {
                (crate::app::civil::PointName::Asking, Some(_)) => crate::t!("Enter a point name:").into_owned(),
                _ => crate::t!(c.prompt()).into_owned(),
            })
            .unwrap_or_default();
        // Dynamic input shows only the current prompt, not preceding
        // informational lines that also belong in command-line history.
        prompt = prompt.lines().rev().find(|line| !line.trim().is_empty())
            .unwrap_or("").trim().to_owned();
        prompt = self.prompt_at_cursor(tab, prompt);
        // DYNPROMPT 0 keeps prompts on the command line, unless it is
        // hidden and the crosshairs are the only place left for them.
        let prompt_here = self.prefs.dyn_prompt || self.prefs.command_line_hidden;
        if !prompt_here {
            prompt.clear();
        }
        // What is typed shows here.
        if prompt_here && !self.command_line.input.is_empty() {
            prompt = format!("{prompt} {}", self.command_line.input)
                .trim_start()
                .to_owned();
        }
        prompt
    }

    /// The name of the tracking the cursor is locked to.
    fn tracking_hint(&self) -> Option<String> {
        match self.otrack.otrack_kind {
            Some(crate::snap::TrackingKind::Perpendicular) => {
                Some(crate::tr!("common", "perpendicular"))
            }
            Some(crate::snap::TrackingKind::Extension) => {
                Some(crate::tr!("common", "extension"))
            }
            Some(crate::snap::TrackingKind::PlusZ) => Some("+Z".to_string()),
            Some(crate::snap::TrackingKind::MinusZ) => Some("-Z".to_string()),
            _ => None,
        }
    }

    /// Dynamic prompts (DYNPROMPT), or the command line hidden
    /// (Ctrl+9): a step without value boxes (a keyword, a selection, a
    /// name) shows its prompt at the cursor, and what is typed, a
    /// command name included, shows there too with its first matches.
    /// A system variable waiting for its value (MENUBAR) asks with the
    /// line it printed last.
    /// A clicked box waiting for its opposite corner asks for it, as
    /// the command line does.
    fn cursor_prompt<'a>(&'a self, i: usize, tab: &'a DocumentTab) -> Option<Element<'a, Message>> {
        let box_step = self.box_corner_step();
        let prompt = match &tab.active_cmd {
            _ if box_step.is_some() => box_step.as_ref().map(|(text, _)| text.clone()).unwrap_or_default(),
            Some(command) => crate::t!(command.prompt()).into_owned(),
            None if self.pending.pending_setvar.is_some() => {
                self.command_line.history.last().map(|entry| entry.text.clone()).unwrap_or_default()
            }
            None => String::new(),
        };
        let prompt = prompt
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
            .trim()
            .to_owned();
        let prompt = match box_step {
            Some(_) => prompt,
            None => self.prompt_at_cursor(tab, prompt),
        };
        let prompt = format!("{prompt} {}", self.command_line.input).trim().to_owned();
        let inline_suffix = self
            .autocomplete_allowed()
            .then(|| self.command_line.inline_completion())
            .flatten();
        let (suggestions, highlighted) = self.cursor_list_rows();
        (!prompt.is_empty()).then(|| {
            crate::ui::overlay::dynamic_prompt_overlay(
                tab.last_cursor_screen,
                prompt,
                inline_suffix,
                suggestions,
                highlighted,
                command_line_inset_for_tab(self, i),
            )
        })
    }
}

/// Where a world point of the active view lies on the canvas.
fn world_on_canvas(tab: &DocumentTab, world: glam::DVec3) -> Option<iced::Point> {
    let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
    let (camera, bounds) =
        tab.scene.viewport_edit_frame((vw, vh)).unwrap_or_else(|| {
            (
                tab.scene.view_state.camera.borrow().clone(),
                tab.scene.active_model_tile_bounds(vw, vh),
            )
        });
    camera.project(world, bounds).and_then(|point| {
        (point.x.is_finite() && point.y.is_finite())
            .then(|| iced::Point::new(bounds.x + point.x, bounds.y + point.y))
    })
}

/// Where the width and height boxes of a rectangle being drawn sit: just
/// outside the middle of their sides.
fn rectangle_label_screens(
    tab: &DocumentTab,
    w: glam::DVec3,
) -> Option<(iced::Point, iced::Point)> {
    let (opposite, width_axis, height_axis) = tab.dyn_rect_frame()?;
    let delta = w - opposite;
    let width = delta.dot(width_axis);
    let height = delta.dot(height_axis);
    let width_center = opposite + width_axis * (width * 0.5);
    let height_center =
        opposite + width_axis * width + height_axis * (height * 0.5);
    let rectangle_center =
        opposite + width_axis * (width * 0.5) + height_axis * (height * 0.5);
    let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
    let (camera, bounds) =
        tab.scene.viewport_edit_frame((vw, vh)).unwrap_or_else(|| {
            (
                tab.scene.view_state.camera.borrow().clone(),
                tab.scene.active_model_tile_bounds(vw, vh),
            )
        });
    let project = |point| {
        camera.project(point, bounds).map(|screen| {
            iced::Point::new(bounds.x + screen.x, bounds.y + screen.y)
        })
    };
    let center = project(rectangle_center)?;
    let offset_from_center = |side: iced::Point, pixels: f32| {
        let dx = side.x - center.x;
        let dy = side.y - center.y;
        let length = dx.hypot(dy);
        if length > 1.0e-3 {
            iced::Point::new(
                side.x + dx / length * pixels,
                side.y + dy / length * pixels,
            )
        } else {
            side
        }
    };
    Some((
        offset_from_center(project(width_center)?, 14.0),
        offset_from_center(project(height_center)?, 18.0),
    ))
}
