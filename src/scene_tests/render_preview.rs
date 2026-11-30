use crate::scene::view::render::*;
use std::hash::Hasher;
use crate::catalog::plot_style::PlotStyleTableExt as _;
use document::types::{Color as AcadColor, LineWeight};
use document::{Document, EntityType, Handle};
use glam::Mat4;
use iced::mouse;
use iced::widget::shader::{self, Viewport};
use iced::{Rectangle, Size};
use std::sync::Arc;
use crate::scene::convert::tess_util;
use crate::scene::model::visual_style_model::{resolve_visual_style_handle, MeshVisualStyle};
use crate::scene::pipeline::viewcube::{hover_id, VIEWCUBE_PX};
use crate::scene::pipeline::MultiPipeline;
use crate::scene::{
    vp_effective_scale, Camera, HatchModel, ImageModel, MeshLodSet, NavPerfSample, Scene,
    SceneLight, Uniforms, ViewportInstance, WireModel,
};

#[test]
fn from_guide_uses_tracking_pixel_dashes_at_each_viewport_scale() {
    use crate::command::CadCommand;
    let mut command = crate::command::FromPointCommand::new(None);
    command.on_point(glam::DVec3::ZERO);
    for world_per_pixel in [1e-8_f32, 0.001, 1.0, 10000.0] {
        for linetype_scale in [0.25_f32, 1.0, 16.0] {
            let mut wires = command.on_preview_wires(glam::DVec3::new(100.0, 0.0, 0.0));
            scale_from_guide_dashes(&mut wires, world_per_pixel, linetype_scale);
            let guide = &wires[0];
            let station_scale = guide.pattern_stations.get(1).copied().unwrap_or(100.0) / 100.0;
            let pixels = |world: f32| world * linetype_scale / world_per_pixel / station_scale;
            assert!((pixels(guide.pattern_length) - 10.0).abs() < 1e-4);
            assert!((pixels(guide.pattern[0]) - 6.0).abs() < 1e-4);
            assert!((pixels(guide.pattern[1]) + 4.0).abs() < 1e-4);
            assert!(guide.pattern[1].abs() * linetype_scale >= world_per_pixel);
            assert!(guide.dash_from_start);
        }
    }
}
