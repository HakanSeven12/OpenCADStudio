//! The lights, the background and the fog of a view.

use super::*;

fn normalized_direction(value: [f64; 3], fallback: [f32; 3]) -> [f32; 3] {
    let length = (value[0] * value[0] + value[1] * value[1] + value[2] * value[2]).sqrt();
    if length <= 1e-12 {
        fallback
    } else {
        [
            (value[0] / length) as f32,
            (value[1] / length) as f32,
            (value[2] / length) as f32,
        ]
    }
}

fn solar_direction(
    sun: &document::objects::Sun,
    geo: &document::objects::GeoData,
) -> Option<[f32; 3]> {
    if sun.julian_day < 1_000_000 {
        return None;
    }
    let daylight_ms = if sun.is_daylight_savings_on {
        3_600_000.0
    } else {
        0.0
    };
    let jd = sun.julian_day as f64 + (sun.milliseconds as f64 - daylight_ms) / 86_400_000.0;
    let days = jd - 2_451_545.0;
    let mean_longitude = (280.460 + 0.985_647_4 * days).to_radians();
    let mean_anomaly = (357.528 + 0.985_600_3 * days).to_radians();
    let ecliptic_longitude = mean_longitude
        + (1.915 * mean_anomaly.sin() + 0.020 * (2.0 * mean_anomaly).sin()).to_radians();
    let obliquity = (23.439 - 0.000_000_4 * days).to_radians();
    let right_ascension =
        (obliquity.cos() * ecliptic_longitude.sin()).atan2(ecliptic_longitude.cos());
    let declination = (obliquity.sin() * ecliptic_longitude.sin()).asin();
    let local_sidereal =
        (280.460_618_37 + 360.985_647_366_29 * days + geo.reference_point.x).to_radians();
    let hour_angle = (local_sidereal - right_ascension + std::f64::consts::PI)
        .rem_euclid(std::f64::consts::TAU)
        - std::f64::consts::PI;
    let latitude = geo.reference_point.y.to_radians();
    let east_component = -declination.cos() * hour_angle.sin();
    let north_component =
        declination.sin() * latitude.cos() - declination.cos() * hour_angle.cos() * latitude.sin();
    let up_component =
        declination.sin() * latitude.sin() + declination.cos() * hour_angle.cos() * latitude.cos();
    if up_component <= 0.0 {
        return None;
    }
    let north = normalized_direction(
        [geo.north_direction.x, geo.north_direction.y, 0.0],
        [0.0, 1.0, 0.0],
    );
    let east = [north[1], -north[0], 0.0];
    let up = normalized_direction(
        [geo.up_direction.x, geo.up_direction.y, geo.up_direction.z],
        [0.0, 0.0, 1.0],
    );
    Some(normalized_direction(
        [
            -(east[0] as f64 * east_component
                + north[0] as f64 * north_component
                + up[0] as f64 * up_component),
            -(east[1] as f64 * east_component
                + north[1] as f64 * north_component
                + up[1] as f64 * up_component),
            -(east[2] as f64 * east_component
                + north[2] as f64 * north_component
                + up[2] as f64 * up_component),
        ],
        [0.0, 0.0, -1.0],
    ))
}

impl Scene {
    /// The model-space viewport record of the active tile.
    pub fn active_tile_vport_handle(&self) -> Option<Handle> {
        self.model_tile_vport(self.view_state.active_model_tile.get())
            .map(|value| value.handle)
    }

    fn model_tile_vport(&self, index: usize) -> Option<&document::tables::VPort> {
        let rect = self.view_state.model_tiles.borrow().get(index)?.rect;
        let lower_left = [rect.x as f64, (1.0 - rect.y - rect.height) as f64];
        let upper_right = [(rect.x + rect.width) as f64, (1.0 - rect.y) as f64];
        const EPSILON: f64 = 1e-5;
        let exact = self
            .session.document
            .vports
            .iter()
            .filter(|value| value.name.eq_ignore_ascii_case("*Active"))
            .find(|value| {
                (value.lower_left.x - lower_left[0]).abs() <= EPSILON
                    && (value.lower_left.y - lower_left[1]).abs() <= EPSILON
                    && (value.upper_right.x - upper_right[0]).abs() <= EPSILON
                    && (value.upper_right.y - upper_right[1]).abs() <= EPSILON
            });
        exact.or_else(|| {
            let center_x = (lower_left[0] + upper_right[0]) * 0.5;
            let center_y = (lower_left[1] + upper_right[1]) * 0.5;
            self.session.document
                .vports
                .iter()
                .filter(|value| {
                    value.name.eq_ignore_ascii_case("*Active")
                        && center_x >= value.lower_left.x - EPSILON
                        && center_x <= value.upper_right.x + EPSILON
                        && center_y >= value.lower_left.y - EPSILON
                        && center_y <= value.upper_right.y + EPSILON
                })
                .min_by(|left, right| {
                    let left_area = (left.upper_right.x - left.lower_left.x)
                        * (left.upper_right.y - left.lower_left.y);
                    let right_area = (right.upper_right.x - right.lower_left.x)
                        * (right.upper_right.y - right.lower_left.y);
                    left_area.total_cmp(&right_area)
                })
                .or_else(|| {
                    self.session.document
                        .vports
                        .iter()
                        .find(|value| value.name.eq_ignore_ascii_case("*Active"))
                })
        })
    }

    fn geolocation(&self) -> Option<&document::objects::GeoData> {
        use document::objects::ObjectType;

        (crate::entities::object_data::geo_objects(&self.caches.object_data_cache)
            .iter()
            .find_map(|handle| match self.session.document.objects.get(handle) {
                Some(ObjectType::GeoData(value))
                    if value.coordinate_type == 3
                        && value.reference_point.x.is_finite()
                        && value.reference_point.y.is_finite()
                        && value.reference_point.x.abs() <= 180.0
                        && value.reference_point.y.abs() <= 90.0 =>
                {
                    Some(value)
                }
                _ => None,
            })).map(|b| &**b)
    }

    fn build_lighting_cache(
        &self,
        target_block: Handle,
        frozen: &rustc_hash::FxHashSet<Handle>,
    ) -> Vec<SceneLight> {
        use document::objects::{ClassObjectData, ObjectType};

        let mut lights = Vec::new();
        for &handle in crate::entities::object_data::light_entities(&self.caches.object_data_cache) {
            if let Some(EntityType::Light(light)) = self.session.document.get_entity(handle) {
                let common = &light.common;
                if self.layer_frozen_in(&common.layer, Some(frozen))
                    || !self.belongs_to_visible_block(handle, common.owner_handle, target_block)
                {
                    continue;
                }
                if let Some(light) = self.scene_light(light) {
                    lights.push(light);
                }
            }
        }

        let geo = self.geolocation();
        for handle in crate::entities::object_data::sun_objects(&self.caches.object_data_cache) {
            let Some(ObjectType::ClassObject(value)) = self.session.document.objects.get(handle) else {
                continue;
            };
            let ClassObjectData::Sun(sun) = &value.data else {
                continue;
            };
            if !sun.is_on {
                continue;
            }
            let Some(geo) = geo else {
                continue;
            };
            let Some(direction) = solar_direction(sun, geo) else {
                continue;
            };
            let rgba = tess_util::aci_to_rgba(&sun.color);
            lights.push(SceneLight {
                handle: value.handle,
                color_layer: None,
                light_type: 1.0,
                position: [0.0; 3],
                direction,
                color: [rgba[0], rgba[1], rgba[2]],
                intensity: sun.intensity.max(0.0) as f32,
                hotspot_cos: 1.0,
                falloff_cos: -1.0,
                attenuation_type: 0.0,
                attenuation_start: 0.0,
                attenuation_end: 0.0,
                cast_shadows: sun.has_shadow,
                shadow_softness: sun.shadow_softness as f32 / 255.0,
                shadow_map_size: u32::try_from(sun.shadow_map_size.max(0)).unwrap_or(0),
                web_profile: [1.0; 8],
                web_rotation: [0.0; 3],
                web_enabled: false,
            });
        }
        lights
    }

    /// A light of the drawing as the shaders read it, `None` when it is off.
    fn scene_light(&self, light: &document::entities::Light) -> Option<SceneLight> {
        if !light.status {
            return None;
        }
        let mut direction = normalized_direction(
            [
                light.target.x - light.position.x,
                light.target.y - light.position.y,
                light.target.z - light.position.z,
            ],
            [0.0, 0.0, -1.0],
        );
        let color_layer = if light.light_color.rgb().is_some() {
            None
        } else {
            Some(light.common.layer.clone())
        };
        let rgba = if color_layer.is_none() {
            tess_util::aci_to_rgba(&light.light_color)
        } else {
            self.layer_color(&light.common.layer)
        };
        let mut color = [rgba[0], rgba[1], rgba[2]];
        let mut intensity = light.intensity.max(0.0) as f32;
        let mut attenuation_type = light.attenuation_type as f32;
        let mut attenuation_start = if light.use_attenuation_limits {
            light.attenuation_start_limit as f32
        } else {
            0.0
        };
        let mut attenuation_end = if light.use_attenuation_limits {
            light.attenuation_end_limit as f32
        } else {
            0.0
        };
        let mut area_softness = 0.0_f32;
        let mut web_profile = [1.0_f32; 8];
        let mut web_rotation = [0.0_f32; 3];
        let mut web_enabled = false;
        if light.photometric_mode {
            if let Some(photo) = light.photometric_data.as_ref() {
                let solid_angle = if light.is_spot() && light.falloff_angle > 0.0 {
                    2.0 * std::f64::consts::PI * (1.0 - (light.falloff_angle * 0.5).cos())
                } else {
                    4.0 * std::f64::consts::PI
                };
                let physical = if photo.physical_intensity > 0.0 {
                    photo.physical_intensity
                } else {
                    photo.web_flux.max(0.0)
                };
                let candela = match photo.physical_intensity_method {
                    1 => physical / solid_angle.max(1e-6),
                    2 => physical * photo.illuminance_distance.max(1e-6).powi(2),
                    _ => physical,
                };
                if candela > 0.0 && candela.is_finite() {
                    intensity *= (candela / 1500.0) as f32;
                }
                if photo.lamp_color_temperature >= 1000.0 {
                    let lamp = lamp_color(photo.lamp_color_temperature);
                    for index in 0..3 {
                        color[index] *= lamp[index];
                    }
                }
                attenuation_type = 2.0;
                attenuation_start = 0.0;
                attenuation_end = 0.0;
                area_softness = match photo.extended_light_shape {
                    1 => photo.extended_light_length,
                    2 => photo.extended_light_length.max(photo.extended_light_width),
                    3 => photo.extended_light_radius * 2.0,
                    _ => 0.0,
                }
                .max(0.0) as f32;
                if photo.has_web_file {
                    if let Some(profile) = self.photometric_web_profile(&photo.web_file) {
                        web_profile = profile;
                        web_rotation = [
                            photo.web_rotation.x as f32,
                            photo.web_rotation.y as f32,
                            photo.web_rotation.z as f32,
                        ];
                        let rotation = glam::Quat::from_euler(
                            glam::EulerRot::XYZ,
                            web_rotation[0],
                            web_rotation[1],
                            web_rotation[2],
                        );
                        direction = (rotation * glam::Vec3::from_array(direction))
                            .normalize_or(glam::Vec3::NEG_Z)
                            .to_array();
                        web_enabled = true;
                    }
                }
            }
        }
        Some(SceneLight {
            handle: light.common.handle,
            color_layer,
            light_type: light.light_type as f32,
            position: [light.position.x, light.position.y, light.position.z],
            direction,
            color,
            intensity,
            hotspot_cos: if light.hotspot_angle > 0.0 {
                (light.hotspot_angle * 0.5).cos() as f32
            } else {
                1.0
            },
            falloff_cos: if light.falloff_angle > 0.0 {
                (light.falloff_angle * 0.5).cos() as f32
            } else {
                -1.0
            },
            attenuation_type,
            attenuation_start,
            attenuation_end,
            cast_shadows: light.cast_shadows,
            shadow_softness: light.shadow_map_softness as f32 / 255.0 + area_softness,
            shadow_map_size: u32::try_from(light.shadow_map_size.max(0)).unwrap_or(0),
            web_profile,
            web_rotation,
            web_enabled,
        })
    }

    pub(super) fn apply_document_lighting(
        &self,
        uniforms: &mut Uniforms,
        target_block: Handle,
        frozen: &rustc_hash::FxHashSet<Handle>,
        viewport: &ViewportInstance,
    ) {
        let key = (target_block, Self::frozen_layers_sig(frozen));
        if !self.caches.lighting_cache.borrow().contains_key(&key) {
            let lights = self.build_lighting_cache(target_block, frozen);
            self.caches.lighting_cache.borrow_mut().insert(key, lights);
        }
        let cache = self.caches.lighting_cache.borrow();
        let lights = cache.get(&key).map(Vec::as_slice).unwrap_or_default();
        let settings = self.viewport_lighting_settings(viewport);
        let visible_lights: Vec<&SceneLight> =
            lights
                .iter()
                .filter(|light| {
                    match self.session.document.get_entity(light.handle) {
                Some(EntityType::Light(entity)) => {
                    let common = &entity.common;
                    !common.invisible
                        && !self.entity_temporarily_hidden(light.handle)
                        && !self.layer_hidden(&common.layer)
                        && !self.layer_frozen_in(&common.layer, Some(frozen))
                        && self.belongs_to_visible_block(
                            light.handle,
                            common.owner_handle,
                            target_block,
                        )
                }
                Some(_) => false,
                None => self.session.document.objects.get(&light.handle).is_some_and(|object| {
                    matches!(
                        object,
                        document::objects::ObjectType::ClassObject(value)
                            if matches!(&value.data, document::objects::ClassObjectData::Sun(_))
                    ) && (!settings.sun_handle.is_valid()
                        || settings.sun_handle == light.handle)
                }),
            }
                })
                .take(4)
                .collect();
        uniforms.lighting[1..4].copy_from_slice(&settings.ambient);
        if settings.force_default || visible_lights.is_empty() {
            Self::apply_default_lighting(uniforms, &viewport.camera, settings.default_type);
            return;
        }
        let eye = [
            uniforms.eye_high[0] as f64 + uniforms.eye_low[0] as f64,
            uniforms.eye_high[1] as f64 + uniforms.eye_low[1] as f64,
            uniforms.eye_high[2] as f64 + uniforms.eye_low[2] as f64,
        ];
        uniforms.lighting[0] = visible_lights.len() as f32;
        for (index, light) in visible_lights.iter().copied().enumerate() {
            let color = light
                .color_layer
                .as_deref()
                .map(|layer| self.layer_color(layer))
                .map(|rgba| [rgba[0], rgba[1], rgba[2]])
                .unwrap_or(light.color);
            uniforms.light_position_type[index] = [
                (light.position[0] - eye[0]) as f32,
                (light.position[1] - eye[1]) as f32,
                (light.position[2] - eye[2]) as f32,
                light.light_type,
            ];
            uniforms.light_direction_intensity[index] = [
                light.direction[0],
                light.direction[1],
                light.direction[2],
                light.intensity,
            ];
            uniforms.light_color_hotspot[index] = [color[0], color[1], color[2], light.hotspot_cos];
            uniforms.light_attenuation[index] = [
                light.attenuation_type,
                light.attenuation_start,
                light.attenuation_end,
                light.falloff_cos,
            ];
            uniforms.light_web_profile_a[index].copy_from_slice(&light.web_profile[..4]);
            uniforms.light_web_profile_b[index].copy_from_slice(&light.web_profile[4..]);
            uniforms.light_web_rotation[index] = [
                light.web_rotation[0],
                light.web_rotation[1],
                light.web_rotation[2],
                light.web_enabled as u8 as f32,
            ];
        }
        if let Some((index, light)) = visible_lights
            .iter()
            .enumerate()
            .find(|(_, light)| light.cast_shadows)
        {
            cast_shadow(uniforms, viewport, index, light);
        }
    }

    fn viewport_lighting_settings(&self, viewport: &ViewportInstance) -> ViewportLightingSettings {
        let ambient = |color: &AcadColor| {
            color.rgb().map_or([0.18; 3], |(r, g, b)| {
                [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
            })
        };
        let from_entity = |value: &document::entities::Viewport| ViewportLightingSettings {
            force_default: value.default_lighting,
            default_type: value.default_lighting_type,
            ambient: ambient(&value.ambient_color),
            sun_handle: value.sun_handle,
        };
        let from_table = |value: &document::tables::VPort| ViewportLightingSettings {
            force_default: value.use_default_lights,
            default_type: value.default_lighting_type,
            ambient: ambient(&value.ambient_color),
            sun_handle: value.sun_handle,
        };

        if viewport.paper_sheet {
            let handle = self.current_layout_sheet_viewport_handle();
            if let Some(EntityType::Viewport(value)) = self.session.document.get_entity(handle) {
                return from_entity(value);
            }
        } else if viewport.handle.is_valid() {
            if let Some(EntityType::Viewport(value)) = self.session.document.get_entity(viewport.handle) {
                return from_entity(value);
            }
        } else if self.session.current_layout == "Model" {
            let index = viewport.tile_idx.unwrap_or(0);
            if let Some(value) = self.model_tile_vport(index) {
                return from_table(value);
            }
        }
        ViewportLightingSettings::default()
    }

    pub(super) fn viewport_display_settings(&self, viewport: &ViewportInstance) -> ViewportDisplaySettings {
        // What lies behind a viewport depends on what the viewport is. The
        // full-canvas paper sheet shows the desk, and the page is drawn on top
        // of it by `paper_sheet_fill` — give the desk the page's own colour and
        // the edge disappears into a same-coloured surround that no amount of
        // zooming out reveals. A floating viewport sits ON that sheet, so it
        // paints no canvas at all; anything else would erase the page beneath
        // it. Only model space clears to the editor background.
        let canvas_background = if viewport.paper_sheet {
            self.view_state.desk_bg_color
        } else if self.session.current_layout != "Model" {
            // This viewport paints no canvas of its own (`skip_background`),
            // but shading and fog still blend toward whatever is behind it —
            // and behind a floating viewport is the page.
            self.view_state.paper_bg_color
        } else {
            self.view_state.bg_color
        };
        let build = |visual_style_handle: Handle,
                     brightness: f64,
                     contrast: f64,
                     background_handle: Handle| {
            let visual_style = resolve_visual_style_handle(&self.session.document, visual_style_handle);
            let mut background = self.viewport_background(background_handle, canvas_background, 0);
            self.apply_document_render_environment(&mut background);
            ViewportDisplaySettings {
                visual_style,
                brightness: (brightness as f32 / 10.0).clamp(-1.0, 1.0),
                contrast: (contrast as f32 / 10.0).clamp(-1.0, 1.0),
                background,
            }
        };

        if viewport.paper_sheet {
            let handle = self.current_layout_sheet_viewport_handle();
            if let Some(EntityType::Viewport(value)) = self.session.document.get_entity(handle) {
                // The sheet keeps its page and desk: a paper-space view's
                // background is kept with the layout but not drawn.
                return build(
                    value.visual_style_handle,
                    value.brightness,
                    value.contrast,
                    Handle::NULL,
                );
            }
        } else if viewport.handle.is_valid() {
            if let Some(EntityType::Viewport(value)) = self.session.document.get_entity(viewport.handle) {
                let flat = value.render_mode == document::entities::ViewportRenderMode::Wireframe2D;
                return build(
                    value.visual_style_handle,
                    value.brightness,
                    value.contrast,
                    if flat {
                        Handle::NULL
                    } else {
                        value.background_handle
                    },
                );
            }
        } else if self.session.current_layout == "Model" {
            let index = viewport.tile_idx.unwrap_or(0);
            if let Some(value) = self.model_tile_vport(index) {
                // A 2D wireframe view shows no background, as in the reference.
                let flat = self.view_state.model_tiles.borrow().get(index).is_some_and(|tile| {
                    tile.render_mode == document::entities::ViewportRenderMode::Wireframe2D
                });
                return build(
                    value.visual_style_handle,
                    value.brightness,
                    value.contrast,
                    if flat {
                        Handle::NULL
                    } else {
                        value.background_handle
                    },
                );
            }
        }

        let mut background = ViewportBackgroundSettings::canvas(canvas_background);
        self.apply_document_render_environment(&mut background);
        ViewportDisplaySettings {
            background,
            ..ViewportDisplaySettings::default()
        }
    }

    fn packed_background_color(color: u32) -> [f32; 4] {
        [
            ((color >> 16) & 0xff) as f32 / 255.0,
            ((color >> 8) & 0xff) as f32 / 255.0,
            (color & 0xff) as f32 / 255.0,
            1.0,
        ]
    }

    pub(super) fn background_image(
        &self,
        reference: &str,
    ) -> Option<crate::scene::model::image_model::DecodedImage> {
        let reference = reference.trim();
        if reference.is_empty() {
            return None;
        }
        if let Some(cached) = self.memos.background_image_cache.borrow().get(reference) {
            return cached.clone();
        }
        let image = self.resolve_background_image_uncached(reference);
        self.memos.background_image_cache
            .borrow_mut()
            .insert(reference.to_string(), image.clone());
        image
    }

    pub(super) fn resolve_background_image_uncached(
        &self,
        reference: &str,
    ) -> Option<crate::scene::model::image_model::DecodedImage> {
        if reference.starts_with("http://") || reference.starts_with("https://") {
            return crate::scene::model::image_model::resolve_image(reference);
        }
        let normalized = reference.replace('\\', "/");
        let source = std::path::PathBuf::from(&normalized);
        let mut candidates = Vec::new();
        let allowed = crate::servers::allowed(reference);
        if source.is_absolute() && allowed {
            candidates.push(source.clone());
        }
        if let Some(base) = self.models.material_base_dir.as_deref() {
            if allowed {
                candidates.push(base.join(&source));
            }
            if let Some(name) = source.file_name() {
                candidates.push(base.join(name));
                for folder in [
                    "Textures",
                    "textures",
                    "Materials",
                    "materials",
                    "Environments",
                    "environments",
                    "Render",
                    "render",
                ] {
                    candidates.push(base.join(folder).join(name));
                }
            }
        }
        candidates
            .into_iter()
            .find(|path| path.is_file())
            .and_then(|path| {
                crate::scene::model::image_model::resolve_image(&path.to_string_lossy())
            })
    }

    pub(super) fn photometric_web_profile(&self, reference: &str) -> Option<[f32; 8]> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (self, reference);
            None
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let reference = reference.trim();
            if reference.is_empty() {
                return None;
            }
            let source = std::path::PathBuf::from(reference.replace('\\', "/"));
            let mut candidates = Vec::new();
            let allowed = crate::servers::allowed(reference);
            if source.is_absolute() && allowed {
                candidates.push(source.clone());
            }
            if let Some(base) = self.models.material_base_dir.as_deref() {
                if allowed {
                    candidates.push(base.join(&source));
                }
                if let Some(name) = source.file_name() {
                    candidates.push(base.join(name));
                    for folder in [
                        "Photometric",
                        "photometric",
                        "Web",
                        "web",
                        "Lights",
                        "lights",
                    ] {
                        candidates.push(base.join(folder).join(name));
                    }
                }
            }
            let path = candidates.into_iter().find(|path| path.is_file())?;
            let contents = std::fs::read_to_string(path).ok()?;
            let tilt_start = contents
                .lines()
                .position(|line| line.trim_start().to_ascii_uppercase().starts_with("TILT="))?;
            let lines: Vec<&str> = contents.lines().collect();
            let tilt = lines[tilt_start]
                .trim()
                .split_once('=')
                .map(|(_, value)| value.trim().to_ascii_uppercase())?;
            if tilt != "NONE" && tilt != "INCLUDE" {
                return None;
            }
            let values: Vec<f64> = lines[tilt_start + 1..]
                .iter()
                .flat_map(|line| {
                    line.split(|character: char| character.is_whitespace() || character == ',')
                })
                .filter(|token| !token.is_empty())
                .filter_map(|token| token.parse::<f64>().ok())
                .collect();
            let mut cursor = 0usize;
            if tilt == "INCLUDE" {
                let angle_count = values.get(cursor + 1).copied()?.round() as usize;
                cursor = cursor.checked_add(2 + angle_count.checked_mul(2)?)?;
            }
            let header = values.get(cursor..cursor + 13)?;
            let candela_multiplier = header[2].max(0.0);
            let vertical_count = header[3].round() as usize;
            let horizontal_count = header[4].round() as usize;
            if vertical_count < 2
                || horizontal_count == 0
                || vertical_count > 4096
                || horizontal_count > 4096
            {
                return None;
            }
            cursor += 13;
            let vertical = values.get(cursor..cursor + vertical_count)?;
            cursor += vertical_count;
            cursor += horizontal_count;
            let candela_count = vertical_count.checked_mul(horizontal_count)?;
            let candela = values.get(cursor..cursor + candela_count)?;
            let sample_row = |row: &[f64], angle: f64| {
                if angle <= vertical[0] {
                    return row[0];
                }
                if angle >= vertical[vertical_count - 1] {
                    return row[vertical_count - 1];
                }
                let upper = vertical.partition_point(|candidate| *candidate < angle);
                let lower = upper.saturating_sub(1);
                let span = (vertical[upper] - vertical[lower]).max(1e-9);
                let amount = (angle - vertical[lower]) / span;
                row[lower] + (row[upper] - row[lower]) * amount
            };
            let mut profile = [0.0_f32; 8];
            for (sample, value) in profile.iter_mut().enumerate() {
                let angle = sample as f64 * 180.0 / 7.0;
                let sum = candela
                    .chunks_exact(vertical_count)
                    .map(|row| sample_row(row, angle))
                    .sum::<f64>();
                *value = (sum * candela_multiplier / horizontal_count as f64).max(0.0) as f32;
            }
            let peak = profile.iter().copied().fold(0.0_f32, f32::max);
            if !peak.is_finite() || peak <= 1e-9 {
                return None;
            }
            for value in &mut profile {
                *value = (*value / peak).clamp(0.0, 1.0);
            }
            Some(profile)
        }
    }

    /// The render environment and the render settings of the drawing: of
    /// several, the one with the lowest handle.
    fn render_environment_objects(
        &self,
    ) -> (Option<&document::objects::RenderEnvironment>, Option<&document::objects::RenderSettings>) {
        use document::objects::{ClassObjectData, ObjectType};

        if crate::entities::object_data::cache_is_prepared(&self.caches.object_data_cache) {
            let env =
                crate::entities::object_data::render_environments(&self.caches.object_data_cache)
                    .iter()
                    .find_map(|handle| match self.session.document.objects.get(handle) {
                        Some(ObjectType::ClassObject(value)) => match &value.data {
                            ClassObjectData::RenderEnvironment(environment) => {
                                Some((*handle, environment))
                            }
                            _ => None,
                        },
                        _ => None,
                    })
                    .map(|(_, environment)| environment);

            let pre = crate::entities::object_data::render_settings(&self.caches.object_data_cache)
                .iter()
                .filter_map(|handle| match self.session.document.objects.get(handle) {
                    Some(ObjectType::ClassObject(value)) => {
                        let settings = match &value.data {
                            ClassObjectData::RenderSettings(settings) => settings,
                            ClassObjectData::MentalRayRenderSettings(settings) => {
                                &settings.base
                            }
                            ClassObjectData::RapidRtRenderSettings(settings) => &settings.base,
                            _ => return None,
                        };
                        (settings.environment_image_enabled
                            && !settings.environment_image_filename.is_empty())
                        .then_some((*handle, settings))
                    }
                    _ => None,
                })
                .min_by_key(|(handle, settings)| (!settings.has_predefined, handle.value()))
                .map(|(_, settings)| settings);

            (env, pre)
        } else {
            let mut best_env: Option<(
                document::Handle,
                &document::objects::RenderEnvironment,
            )> = None;
            let mut best_preset: Option<(
                document::Handle,
                &document::objects::RenderSettings,
            )> = None;

            for (handle, object) in &self.session.document.objects {
                if let ObjectType::ClassObject(value) = object {
                    match &value.data {
                        ClassObjectData::RenderEnvironment(env) => {
                            if best_env
                                .as_ref()
                                .is_none_or(|(best_h, _)| handle.value() < best_h.value())
                            {
                                best_env = Some((*handle, env));
                            }
                        }
                        ClassObjectData::RenderSettings(settings) => {
                            if settings.environment_image_enabled
                                && !settings.environment_image_filename.is_empty()
                            {
                                let key = (!settings.has_predefined, handle.value());
                                if best_preset.as_ref().is_none_or(|(best_h, best_s)| {
                                    key < (!best_s.has_predefined, best_h.value())
                                }) {
                                    best_preset = Some((*handle, settings));
                                }
                            }
                        }
                        ClassObjectData::MentalRayRenderSettings(settings) => {
                            let base = &settings.base;
                            if base.environment_image_enabled
                                && !base.environment_image_filename.is_empty()
                            {
                                let key = (!base.has_predefined, handle.value());
                                if best_preset.as_ref().is_none_or(|(best_h, best_s)| {
                                    key < (!best_s.has_predefined, best_h.value())
                                }) {
                                    best_preset = Some((*handle, base));
                                }
                            }
                        }
                        ClassObjectData::RapidRtRenderSettings(settings) => {
                            let base = &settings.base;
                            if base.environment_image_enabled
                                && !base.environment_image_filename.is_empty()
                            {
                                let key = (!base.has_predefined, handle.value());
                                if best_preset.as_ref().is_none_or(|(best_h, best_s)| {
                                    key < (!best_s.has_predefined, best_h.value())
                                }) {
                                    best_preset = Some((*handle, base));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            (
                best_env.map(|(_, env)| env),
                best_preset.map(|(_, pre)| pre),
            )
        }
    }

    fn resolve_document_render_environment(&self) -> CachedDocumentRenderEnvironment {
        let mut result = CachedDocumentRenderEnvironment::default();
        let (environment, preset) = self.render_environment_objects();

        if let Some(environment) = environment {
            if environment.fog_enabled {
                let fog_color = [
                    environment.fog_color[0] as f32 / 255.0,
                    environment.fog_color[1] as f32 / 255.0,
                    environment.fog_color[2] as f32 / 255.0,
                    1.0,
                ];
                let normalized_density = |density: f64| {
                    let density = density.max(0.0) as f32;
                    if density > 1.0 {
                        (density / 100.0).clamp(0.0, 1.0)
                    } else {
                        density.clamp(0.0, 1.0)
                    }
                };
                let fog_params = [
                    1.0,
                    environment.fog_background_enabled as u8 as f32,
                    normalized_density(environment.fog_density_near),
                    normalized_density(environment.fog_density_far),
                ];
                let near = environment.fog_distance_near.max(0.0) as f32;
                let far = environment.fog_distance_far.max(near as f64 + 1e-6) as f32;
                let fog_distances = [near, far, 0.0, 0.0];
                result.fog = Some((fog_color, fog_params, fog_distances));
            }
            if environment.environment_image_enabled {
                if let Some(image) = self.background_image(&environment.environment_image_filename)
                {
                    result.environment = Some(([1.0, 0.0, 0.25, 0.35], image));
                }
            }
        }

        if let Some(settings) = preset {
            if let Some(image) = self.background_image(&settings.environment_image_filename) {
                result.preset_environment = Some(([1.0, 0.0, 0.25, 0.35], image));
            }
        }

        result
    }

    pub(super) fn apply_document_render_environment(&self, background: &mut ViewportBackgroundSettings) {
        let key = (self.epochs.geometry_epoch, self.session.document.objects.len());
        let mut cache = self.caches.document_render_env_cache.borrow_mut();
        let current = cache.take().filter(|(epoch, len, _)| *epoch == key.0 && *len == key.1);
        let current = match current {
            Some(current) => current,
            None => (key.0, key.1, self.resolve_document_render_environment()),
        };
        let (_, _, env) = cache.insert(current);

        if let Some((color, params, distances)) = env.fog {
            background.fog_color = color;
            background.fog_params = params;
            background.fog_distances = distances;
        }

        if background.environment.is_none() {
            if let Some((params, image)) = &env.environment {
                background.environment_params = *params;
                background.environment = Some(image.clone());
            } else if let Some((params, image)) = &env.preset_environment {
                background.environment_params = *params;
                background.environment = Some(image.clone());
            }
        }
    }

    pub(super) fn viewport_background(
        &self,
        handle: Handle,
        canvas: [f32; 4],
        depth: usize,
    ) -> ViewportBackgroundSettings {
        use document::objects::{ClassObjectData, ObjectType};

        if depth > 4 || !handle.is_valid() {
            return ViewportBackgroundSettings::canvas(canvas);
        }
        let Some(ObjectType::ClassObject(value)) = self.session.document.objects.get(&handle) else {
            return ViewportBackgroundSettings::canvas(canvas);
        };
        match &value.data {
            ClassObjectData::SolidBackground(background) => {
                let mut result = ViewportBackgroundSettings::canvas(Self::packed_background_color(
                    background.color,
                ));
                result.params[0] = 1.0;
                result
            }
            ClassObjectData::GradientBackground(background) => {
                let mut result = ViewportBackgroundSettings::canvas(canvas);
                result.colors[0] = Self::packed_background_color(background.color_top);
                result.colors[1] = Self::packed_background_color(background.color_middle);
                result.colors[2] = Self::packed_background_color(background.color_bottom);
                result.base = result.colors[1];
                result.params = [
                    2.0,
                    background.horizon as f32,
                    background.height as f32,
                    // Stored in degrees.
                    (background.rotation as f32).to_radians(),
                ];
                result
            }
            ClassObjectData::GroundPlaneBackground(background) => {
                let mut result = ViewportBackgroundSettings::canvas(canvas);
                result.colors[0] = Self::packed_background_color(background.color_sky_zenith);
                result.colors[1] = Self::packed_background_color(background.color_sky_horizon);
                result.colors[2] =
                    Self::packed_background_color(background.color_underground_horizon);
                result.colors[3] =
                    Self::packed_background_color(background.color_underground_azimuth);
                result.colors[4] = Self::packed_background_color(background.color_near);
                result.base = Self::packed_background_color(background.color_far);
                result.params[0] = 3.0;
                result
            }
            ClassObjectData::ImageBackground(background) => {
                let mut result = ViewportBackgroundSettings::canvas(canvas);
                if let Some(image) = self.background_image(&background.filename) {
                    result.image_params = [
                        background.fit_to_screen as u8 as f32,
                        background.maintain_aspect_ratio as u8 as f32,
                        background.use_tiling as u8 as f32,
                        image.width as f32 / image.height.max(1) as f32,
                    ];
                    // Offset, then the image's size in pixels at its scale:
                    // an image not fitted to the screen keeps its pixel size.
                    result.image_transform = [
                        background.offset.x as f32,
                        background.offset.y as f32,
                        background.scale.x as f32 * image.width as f32,
                        background.scale.y as f32 * image.height as f32,
                    ];
                    result.params[0] = 4.0;
                    result.image = Some(image);
                }
                result
            }
            ClassObjectData::IblBackground(background) => {
                let mut result =
                    self.viewport_background(background.secondary_background, canvas, depth + 1);
                if background.enabled {
                    if let Some(environment) = self.background_image(&background.name) {
                        result.environment_params = [1.0, background.rotation as f32, 0.25, 0.35];
                        if background.display_image {
                            result.params = [5.0, 0.0, 0.0, background.rotation as f32];
                            result.image_params[3] =
                                environment.width as f32 / environment.height.max(1) as f32;
                            result.image = Some(environment.clone());
                        }
                        result.environment = Some(environment);
                    }
                }
                result
            }
            ClassObjectData::SkyLightBackground(background) => {
                let mut result = ViewportBackgroundSettings::canvas(canvas);
                result.colors[0] = [0.18, 0.42, 0.78, 1.0];
                result.colors[1] = [1.0, 0.92, 0.72, 0.0];
                result.colors[2] = [0.78, 0.86, 0.95, 1.0];
                result.base = result.colors[2];
                result.params[0] = 6.0;
                if let Some(ObjectType::ClassObject(value)) =
                    self.session.document.objects.get(&background.sun)
                {
                    if let ClassObjectData::Sun(sun) = &value.data {
                        if sun.is_on {
                            if let Some(direction) =
                                self.geolocation().and_then(|geo| solar_direction(sun, geo))
                            {
                                result.params[1..4].copy_from_slice(&[
                                    -direction[0],
                                    -direction[1],
                                    -direction[2],
                                ]);
                                let color = tess_util::aci_to_rgba(&sun.color);
                                result.colors[1] =
                                    [color[0], color[1], color[2], sun.intensity.max(0.0) as f32];
                            }
                        }
                    }
                }
                result
            }
            _ => ViewportBackgroundSettings::canvas(canvas),
        }
    }

    fn apply_default_lighting(uniforms: &mut Uniforms, camera: &Camera, default_type: i16) {
        let count = if default_type == 0 { 1 } else { 2 };
        uniforms.lighting[0] = count as f32;
        for ambient in &mut uniforms.lighting[1..4] {
            *ambient = ambient.max(DEFAULT_AMBIENT);
        }
        for (index, (view_direction, two_light_intensity)) in
            DEFAULT_LIGHTS.into_iter().take(count).enumerate()
        {
            let toward_source = (camera.rotation * view_direction).normalize_or_zero();
            let intensity = if count == 1 {
                0.85
            } else {
                two_light_intensity
            };
            uniforms.light_position_type[index][3] = 1.0;
            uniforms.light_direction_intensity[index] = [
                -toward_source.x,
                -toward_source.y,
                -toward_source.z,
                intensity,
            ];
            uniforms.light_color_hotspot[index] = [1.0, 1.0, 1.0, 1.0];
            uniforms.light_attenuation[index][3] = -1.0;
        }
    }
}


/// The colour a lamp of this temperature gives, in kelvin.
fn lamp_color(temperature: f64) -> [f32; 3] {
    let kelvin = temperature.clamp(1000.0, 40000.0) / 100.0;
    let red = if kelvin <= 66.0 {
        255.0
    } else {
        329.698_727_446 * (kelvin - 60.0).powf(-0.133_204_759_2)
    };
    let green = if kelvin <= 66.0 {
        99.470_802_586_1 * kelvin.ln() - 161.119_568_166_1
    } else {
        288.122_169_528_3 * (kelvin - 60.0).powf(-0.075_514_849_2)
    };
    let blue = if kelvin >= 66.0 {
        255.0
    } else if kelvin <= 19.0 {
        0.0
    } else {
        138.517_731_223_1 * (kelvin - 10.0).ln() - 305.044_792_730_7
    };
    [red, green, blue].map(|channel| (channel.clamp(0.0, 255.0) / 255.0) as f32)
}

/// Aim the shadow map at what the view shows, from the light that casts.
fn cast_shadow(uniforms: &mut Uniforms, viewport: &ViewportInstance, index: usize, light: &SceneLight) {
    let target = (viewport.camera.target - viewport.camera.eye()).as_vec3();
    let up_for = |direction: glam::Vec3| {
        if direction.z.abs() > 0.95 {
            glam::Vec3::Y
        } else {
            glam::Vec3::Z
        }
    };
    let radius = viewport
        .camera
        .ortho_size()
        .max(viewport.camera.distance * 0.25)
        .max(1.0);
    let shadow_view_proj = if light.light_type < 1.5 {
        let direction =
            glam::Vec3::from_array(light.direction).normalize_or(glam::Vec3::NEG_Z);
        let light_eye = target - direction * radius * 2.0;
        let view =
            glam::camera::rh::view::look_at_mat4(light_eye, target, up_for(direction));
        let aspect =
            (uniforms.viewport_size[0] / uniforms.viewport_size[1].max(1.0)).max(1.0);
        let projection = glam::camera::rh::proj::directx::orthographic(
            -radius * aspect,
            radius * aspect,
            -radius,
            radius,
            0.01,
            radius * 5.0,
        );
        projection * view
    } else {
        let position = glam::Vec3::new(
            uniforms.light_position_type[index][0],
            uniforms.light_position_type[index][1],
            uniforms.light_position_type[index][2],
        );
        let direction = if light.light_type < 2.5 {
            (target - position).normalize_or(glam::Vec3::NEG_Z)
        } else {
            glam::Vec3::from_array(light.direction).normalize_or(glam::Vec3::NEG_Z)
        };
        let view = glam::camera::rh::view::look_at_mat4(
            position,
            position + direction,
            up_for(direction),
        );
        let fov = if light.light_type < 2.5 {
            170.0_f32.to_radians()
        } else {
            (2.0 * light.falloff_cos.clamp(-0.99, 0.99).acos())
                .clamp(5.0_f32.to_radians(), 170.0_f32.to_radians())
        };
        let far = if light.attenuation_end > 0.01 {
            light.attenuation_end
        } else {
            radius * 5.0
        };
        glam::camera::rh::proj::directx::perspective(fov, 1.0, 0.01, far.max(0.02)) * view
    };
    uniforms.shadow_view_proj = shadow_view_proj;
    let requested_size = light.shadow_map_size.max(256) as f32;
    uniforms.shadow_params = [
        1.0,
        (2.0 / requested_size).clamp(0.0002, 0.004),
        light.shadow_softness.clamp(0.0, 2.0),
        index as f32,
    ];
}
