//! The camera, the background and the look of a view, as the shaders read
//! them.

use super::*;

impl Scene {
    pub(super) fn view_uniforms(&self, view: &ViewFrame<'_>) -> Uniforms {
        let ViewFrame { inst, canvas, visible, ref display, flags, .. } = *view;
        let full = inst.screen_rect;
        // Build the camera at the *full* viewport's aspect so the ortho
        // frustum matches what the viewport entity stores, then post-
        // multiply by a clip-space "zoom into the visible sub-rect" that
        // maps the visible portion to NDC [-1, 1]. Geometry passes
        // rasterize into a visible-sized MSAA, so `viewport_size` (used
        // by the wire shader to extrude line thickness in screen pixels)
        // must be the visible size — but `world_per_pixel` is invariant
        // under cropping (full_h cancels with vs) so the value computed
        // from the full bounds is the one we want.
        let full_bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: full.width.max(1.0),
            height: full.height.max(1.0),
        };
        let mut uniforms = Uniforms::new(&inst.camera, full_bounds, self.lineweights_shown());
        if self.session.current_layout == "Model" {
            uniforms.lineweight_scale = -self.display_settings.model_lineweight_scale;
        } else {
            let paper_per_pixel = 2.0 * self.view_state.camera.borrow().ortho_size() / canvas.1.max(1.0);
            let paper_units_per_mm = self.paper_space_unit_factor() as f32;
            uniforms.lineweight_scale = paper_units_per_mm / paper_per_pixel / MM_TO_PX;
        }

        // Model space: scale linetypes by the current annotation scale's ratio
        // (1:100 draws them 100 times longer) so they match a paper-space
        // viewport at that scale. The ratio alone: a linetype is defined in
        // drawing units, so the paper-millimetre conversion that
        // `annotation_scale` carries shrank a metre drawing's dashes 1000
        // times, below a pixel, and they drew solid (#2036).
        if self.session.current_layout == "Model" {
            if let Some(ratio) = model_linetype_ratio(&self.session.document) {
                uniforms.linetype_scale = ratio;
            }
        } else if !inst.paper_sheet && inst.handle != Handle::NULL {
            if let Some(factor) = self.viewport_psltscale_factor(inst.handle) {
                uniforms.linetype_scale = factor;
            }
        }
        // Crop the rotation-only RTE view-projection to the visible sub-rect.
        let [uo, vo, us, vs] = visible.crop;
        uniforms.view_rot = crop_view_proj(uniforms.view_rot, uo, vo, us, vs);
        uniforms.viewport_size = [visible.width, visible.height];
        uniforms.flat_shade = if flags.flat_shade { 1.0 } else { 0.0 };
        uniforms.transparency_enable = if self.display_settings.transparency_display { 1.0 } else { 0.0 };
        uniforms.highlight_widen = self.display_settings.selection_widen;
        uniforms.edge_rgb = crate::scene::pipeline::uniforms::edge_rgb_bits(self.display_settings.edge_color);
        uniforms.viewport_background = display.background.base;
        let sharp_lines = if self.display_settings.line_smoothing { 0.0 } else { 1.0 };
        uniforms.view_tone = [
            display.brightness,
            display.contrast,
            crate::scene::pipeline::uniforms::pack_adapt_bg(self.current_bg()),
            sharp_lines,
        ];
        uniforms.background_top = display.background.colors[0];
        uniforms.background_middle = display.background.colors[1];
        uniforms.background_bottom = display.background.colors[2];
        uniforms.background_aux0 = display.background.colors[3];
        uniforms.background_aux1 = display.background.colors[4];
        uniforms.background_params = display.background.params;
        uniforms.background_image_params = display.background.image_params;
        uniforms.background_image_transform = display.background.image_transform;
        uniforms.environment_params = display.background.environment_params;
        let environment_scale = (inst.camera.fov_y * 0.5).tan().max(1e-4);
        uniforms.environment_view = glam::Mat4::from_quat(inst.camera.rotation)
            * glam::Mat4::from_scale(glam::Vec3::new(
                visible.width / visible.height.max(1.0) * environment_scale,
                environment_scale,
                1.0,
            ));
        uniforms.fog_color = display.background.fog_color;
        uniforms.fog_params = display.background.fog_params;
        uniforms.fog_distances = display.background.fog_distances;
        if let Some(style) = display.visual_style.as_ref() {
            let opacity = if style.face_modifier & 1 != 0 {
                style.face_opacity
            } else {
                1.0
            };
            let highlight = if style.face_modifier & 2 != 0 {
                (style.face_specular / 100.0).clamp(0.0, 1.0)
            } else {
                crate::scene::pipeline::uniforms::DEFAULT_HIGHLIGHT
            };
            uniforms.visual_style = [
                style.face_color_mode as f32,
                opacity,
                highlight,
                (style.brightness / 10.0).clamp(-1.0, 1.0),
            ];
            uniforms.visual_style_color = style.mono_color.unwrap_or([1.0, 1.0, 1.0, 1.0]);
        } else if flags.hidden_line {
            // Hidden Line with no style object of its own paints faces in the
            // background colour, as the Hidden style does. Its meshes only
            // write depth, so this leaves out the hatch fills alone.
            uniforms.visual_style[0] = crate::scene::pipeline::uniforms::BACKGROUND_FACE_COLOR_MODE;
        }
        uniforms
    }
}
