//! The materials of solids: textures, parameters and bind groups.

use super::*;

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct MaterialMapParams {
    /// diffuse, specular, reflection and opacity blend factors.
    blends0: [f32; 4],
    /// Presence bits for the same four maps.
    present0: [u32; 4],
    /// bump, refraction, normal and reserved blend factors.
    blends1: [f32; 4],
    /// Presence bits for the same four maps.
    present1: [u32; 4],
    /// Tiling modes for diffuse, specular, reflection and opacity.
    tiling0: [u32; 4],
    /// Tiling modes for bump, refraction, normal and reserved.
    tiling1: [u32; 4],
    /// Two-sided, normal-map method, global-illumination and final-gather modes.
    render_modes: [u32; 4],
    /// Advanced-data-present, anonymous and two reserved source-state bits.
    source_state: [u32; 4],
    /// Color-bleed scale and reserved render values.
    indirect: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct MeshSurfaceParams {
    face_color: [f32; 4],
    material: [f32; 4],
    specular: [f32; 4],
    ambient: [f32; 4],
    advanced: [f32; 4],
    flags: [u32; 4],
}

pub(super) fn valid_rgba_size(width: u32, height: u32, pixels: &[u8]) -> bool {
    width > 0
        && height > 0
        && (width as usize)
            .checked_mul(height as usize)
            .and_then(|size| size.checked_mul(4))
            == Some(pixels.len())
}

pub(super) fn downscale_rgba_to_limit(
    width: u32,
    height: u32,
    rgba: &[u8],
    limit: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    if limit == 0 || !valid_rgba_size(width, height, rgba) {
        return None;
    }
    let buffer = image::RgbaImage::from_raw(width, height, rgba.to_vec())?;
    let scale = (limit as f64 / width.max(height) as f64).min(1.0);
    let new_width = ((width as f64 * scale).round() as u32).clamp(1, limit);
    let new_height = ((height as f64 * scale).round() as u32).clamp(1, limit);
    let resized = image::imageops::resize(
        &buffer,
        new_width,
        new_height,
        image::imageops::FilterType::Triangle,
    );
    Some((new_width, new_height, resized.into_raw()))
}

fn upload_rgba_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &'static str,
    image: Option<&crate::scene::model::material_model::MaterialImage>,
    fallback: [u8; 4],
    srgb: bool,
) -> wgpu::TextureView {
    let limit = device.limits().max_texture_dimension_2d.max(1);
    let resized;
    let image = image.filter(|image| valid_rgba_size(image.width, image.height, &image.rgba));
    let (width, height, pixels): (u32, u32, &[u8]) = match image {
        Some(image) if image.width > limit || image.height > limit => {
            match downscale_rgba_to_limit(image.width, image.height, &image.rgba, limit) {
                Some((w, h, buf)) => {
                    resized = buf;
                    (w, h, resized.as_slice())
                }
                None => (1, 1, fallback.as_slice()),
            }
        }
        Some(image) => (image.width, image.height, image.rgba.as_slice()),
        None => (1, 1, fallback.as_slice()),
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: if srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        },
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

#[derive(Clone)]
pub(in crate::scene::pipeline) struct MaterialMemory {
    pub(super) resources: std::sync::Arc<MeshMaterialResources>,
    pub(super) surface: wgpu::Buffer,
}

impl MaterialMemory {
    pub(in crate::scene::pipeline) fn gpu_bytes<'a>(&'a self, counter: &mut super::super::gpu_memory::ResourceCounter<'a>) -> u64 {
        let resources = &self.resources;
        let mut bytes = counter.buffer(&resources.params_buffer) + counter.buffer(&self.surface);
        for view in [
            &resources.diffuse_view,
            &resources.specular_view,
            &resources.reflection_view,
            &resources.opacity_view,
            &resources.bump_view,
            &resources.refraction_view,
            &resources.normal_view,
        ] {
            bytes += counter.texture(view.texture());
        }
        bytes
    }
}

pub struct MeshMaterialResources {
    diffuse_view: wgpu::TextureView,
    specular_view: wgpu::TextureView,
    reflection_view: wgpu::TextureView,
    opacity_view: wgpu::TextureView,
    bump_view: wgpu::TextureView,
    refraction_view: wgpu::TextureView,
    normal_view: wgpu::TextureView,
    diffuse_sampler: wgpu::Sampler,
    specular_sampler: wgpu::Sampler,
    reflection_sampler: wgpu::Sampler,
    opacity_sampler: wgpu::Sampler,
    bump_sampler: wgpu::Sampler,
    refraction_sampler: wgpu::Sampler,
    normal_sampler: wgpu::Sampler,
    params_buffer: wgpu::Buffer,
}

/// The uniform a material's maps are sampled with; with no images, the only
/// thing its GPU resources depend on.
fn material_map_params(
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
) -> MaterialMapParams {
    let channel_flags = material.map_or(0x7f, |material| material.channel_flags as u32);
    let channel_present = |channel: usize, bit: u32| {
        material.is_some_and(|material| {
            let maps = [
                &material.diffuse_map,
                &material.specular_map,
                &material.reflection_map,
                &material.opacity_map,
                &material.bump_map,
                &material.refraction_map,
                &material.normal_map,
            ];
            channel_flags & bit != 0 && maps[channel].image.is_some()
        }) as u32
    };
    MaterialMapParams {
        blends0: material.map_or([0.0; 4], |material| {
            [
                material.diffuse_map.blend_factor,
                material.specular_map.blend_factor,
                material.reflection_map.blend_factor,
                material.opacity_map.blend_factor,
            ]
        }),
        present0: material.map_or([0; 4], |_material| {
            [
                channel_present(0, 0x01),
                channel_present(1, 0x02),
                channel_present(2, 0x04),
                channel_present(3, 0x08),
            ]
        }),
        blends1: material.map_or([0.0; 4], |material| {
            [
                material.bump_map.blend_factor,
                material.refraction_map.blend_factor,
                material.normal_map.blend_factor,
                0.0,
            ]
        }),
        present1: material.map_or([0; 4], |material| {
            [
                channel_present(4, 0x10),
                channel_present(5, 0x20),
                material.normal_map.image.is_some() as u32
                    * (material.normal_map_method == 0) as u32,
                0,
            ]
        }),
        tiling0: material.map_or([1; 4], |material| {
            [
                material.diffuse_map.tiling as u32,
                material.specular_map.tiling as u32,
                material.reflection_map.tiling as u32,
                material.opacity_map.tiling as u32,
            ]
        }),
        tiling1: material.map_or([1; 4], |material| {
            [
                material.bump_map.tiling as u32,
                material.refraction_map.tiling as u32,
                material.normal_map.tiling as u32,
                1,
            ]
        }),
        render_modes: material.map_or([1, 0, 0, 0], |material| {
            [
                material.two_sided as u32,
                material.normal_map_method as u32,
                material.global_illumination as u32,
                material.final_gather as u32,
            ]
        }),
        source_state: material.map_or([0; 4], |material| {
            [
                material.advanced_data_present as u32,
                material.is_anonymous as u32,
                material.handle.is_some() as u32,
                0,
            ]
        }),
        indirect: material.map_or([1.0, 0.0, 0.0, 0.0], |material| {
            [material.color_bleed_scale, 0.0, 0.0, 0.0]
        }),
    }
}

pub fn create_material_resources(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
) -> MeshMaterialResources {
    let diffuse = material.and_then(|material| material.diffuse_map.image.as_deref());
    let specular = material.and_then(|material| material.specular_map.image.as_deref());
    let reflection = material.and_then(|material| material.reflection_map.image.as_deref());
    let opacity = material.and_then(|material| material.opacity_map.image.as_deref());
    let bump = material.and_then(|material| material.bump_map.image.as_deref());
    let refraction = material.and_then(|material| material.refraction_map.image.as_deref());
    let normal = material.and_then(|material| material.normal_map.image.as_deref());
    let diffuse_view = upload_rgba_texture(
        device,
        queue,
        "mesh.material.diffuse",
        diffuse,
        [255; 4],
        true,
    );
    let specular_view = upload_rgba_texture(
        device,
        queue,
        "mesh.material.specular",
        specular,
        [255; 4],
        true,
    );
    let reflection_view = upload_rgba_texture(
        device,
        queue,
        "mesh.material.reflection",
        reflection,
        [0, 0, 0, 255],
        true,
    );
    let opacity_view = upload_rgba_texture(
        device,
        queue,
        "mesh.material.opacity",
        opacity,
        [255; 4],
        false,
    );
    let bump_view = upload_rgba_texture(
        device,
        queue,
        "mesh.material.bump",
        bump,
        [128, 128, 128, 255],
        false,
    );
    let refraction_view = upload_rgba_texture(
        device,
        queue,
        "mesh.material.refraction",
        refraction,
        [255; 4],
        true,
    );
    let normal_view = upload_rgba_texture(
        device,
        queue,
        "mesh.material.normal",
        normal,
        [128, 128, 255, 255],
        false,
    );
    let sampler = |label: &'static str, tiling: u8| {
        let address = match tiling {
            0 | 1 => wgpu::AddressMode::Repeat,
            4 => wgpu::AddressMode::MirrorRepeat,
            _ => wgpu::AddressMode::ClampToEdge,
        };
        device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some(label),
            address_mode_u: address,
            address_mode_v: address,
            address_mode_w: address,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        })
    };
    let tiling = |channel: usize| {
        material.map_or(1, |material| {
            [
                material.diffuse_map.tiling,
                material.specular_map.tiling,
                material.reflection_map.tiling,
                material.opacity_map.tiling,
                material.bump_map.tiling,
                material.refraction_map.tiling,
                material.normal_map.tiling,
            ][channel]
        })
    };
    let diffuse_sampler = sampler("mesh.material.diffuse_sampler", tiling(0));
    let specular_sampler = sampler("mesh.material.specular_sampler", tiling(1));
    let reflection_sampler = sampler("mesh.material.reflection_sampler", tiling(2));
    let opacity_sampler = sampler("mesh.material.opacity_sampler", tiling(3));
    let bump_sampler = sampler("mesh.material.bump_sampler", tiling(4));
    let refraction_sampler = sampler("mesh.material.refraction_sampler", tiling(5));
    let normal_sampler = sampler("mesh.material.normal_sampler", tiling(6));
    let params = material_map_params(material);
    let params_buffer = super::super::gpu_upload::upload_buffer(
        device,
        queue,
        "mesh.material.params",
        std::slice::from_ref(&params),
        wgpu::BufferUsages::UNIFORM,
    );
    MeshMaterialResources {
        diffuse_view,
        specular_view,
        reflection_view,
        opacity_view,
        bump_view,
        refraction_view,
        normal_view,
        diffuse_sampler,
        specular_sampler,
        reflection_sampler,
        opacity_sampler,
        bump_sampler,
        refraction_sampler,
        normal_sampler,
        params_buffer,
    }
}

fn surface_params(
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
    face_color: [f32; 4],
) -> MeshSurfaceParams {
    let (material_params, specular, ambient, advanced, flags) = material_vertex_params(material);
    MeshSurfaceParams {
        face_color,
        material: material_params,
        specular,
        ambient,
        advanced,
        flags,
    }
}

pub fn create_material_bind_group_from_resources(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    resources: &MeshMaterialResources,
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
    face_color: [f32; 4],
) -> (wgpu::BindGroup, wgpu::Buffer) {
    let surface = surface_params(material, face_color);
    let surface_buffer = super::super::gpu_upload::upload_buffer(
        device,
        queue,
        "mesh.material.surface",
        std::slice::from_ref(&surface),
        wgpu::BufferUsages::UNIFORM,
    );
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("mesh.material.bind_group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&resources.diffuse_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&resources.specular_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&resources.reflection_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&resources.opacity_view),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(&resources.bump_view),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(&resources.refraction_view),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: wgpu::BindingResource::TextureView(&resources.normal_view),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: wgpu::BindingResource::Sampler(&resources.diffuse_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 8,
                resource: wgpu::BindingResource::Sampler(&resources.specular_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 9,
                resource: wgpu::BindingResource::Sampler(&resources.reflection_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 10,
                resource: wgpu::BindingResource::Sampler(&resources.opacity_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 11,
                resource: wgpu::BindingResource::Sampler(&resources.bump_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 12,
                resource: wgpu::BindingResource::Sampler(&resources.refraction_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 13,
                resource: wgpu::BindingResource::Sampler(&resources.normal_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 14,
                resource: resources.params_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 16,
                resource: surface_buffer.as_entire_binding(),
            },
        ],
    });
    (bind_group, surface_buffer)
}

pub(in crate::scene::pipeline) fn create_material_bind_group(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
) -> (wgpu::BindGroup, MaterialMemory) {
    let resources = std::sync::Arc::new(create_material_resources(device, queue, material));
    let color = material.map_or([0.8, 0.8, 0.8, 1.0], |material| material.diffuse);
    let (group, surface) = create_material_bind_group_from_resources(
        device, queue, layout, &resources, material, color,
    );
    (group, MaterialMemory { resources, surface })
}

/// The handle of a material, or its values where it has none.
type MaterialKey = (Option<u64>, Vec<u32>);

/// Give every chunk its material bind group. Chunks are split by geometry
/// (instance source, buffer caps), so many of them carry the same material and
/// colour; those share one bind group. Each live bind group holds its views
/// and uniforms in a device-wide descriptor heap that is only 2048 entries on
/// D3D12, and one group per chunk exhausted it on large solid models (#1727).
pub fn upload_chunk_material_bind_groups(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    chunks: &mut [MeshBatchChunk],
) {
    // Resources by material handle; a material without one, and without
    // images, by its map parameters. Thousands of coloured meshes carry such
    // a material, and one set each ran D3D12 out of memory (#2343).
    let mut materials: rustc_hash::FxHashMap<
        MaterialKey,
        std::sync::Arc<MeshMaterialResources>,
    > = Default::default();
    let mut bind_groups: rustc_hash::FxHashMap<
        (MaterialKey, [u32; 24]),
        (wgpu::BindGroup, MaterialMemory),
    > = Default::default();
    for chunk in chunks {
        let material = chunk.material.as_ref();
        let key = match material {
            None => (None, Vec::new()),
            Some(material) => match material.handle {
                Some(handle) => (Some(handle.value()), Vec::new()),
                None if !material_has_images(material) => {
                    let params = material_map_params(Some(material));
                    (
                        None,
                        bytemuck::cast_slice(std::slice::from_ref(&params)).to_vec(),
                    )
                }
                None => {
                    let resources = std::sync::Arc::new(create_material_resources(
                        device,
                        queue,
                        Some(material),
                    ));
                    let (group, surface) = create_material_bind_group_from_resources(
                        device,
                        queue,
                        layout,
                        &resources,
                        Some(material),
                        chunk.face_color,
                    );
                    chunk.material_bind_group = Some(group);
                    chunk.material_memory = Some(MaterialMemory { resources, surface });
                    continue;
                }
            },
        };
        let surface = bytemuck::cast(surface_params(material, chunk.face_color));
        let (bind_group, memory) = bind_groups
            .entry((key.clone(), surface))
            .or_insert_with(|| {
                let resources = materials
                    .entry(key)
                    .or_insert_with(|| {
                        std::sync::Arc::new(create_material_resources(device, queue, material))
                    })
                    .clone();
                let (group, surface) = create_material_bind_group_from_resources(
                    device,
                    queue,
                    layout,
                    &resources,
                    material,
                    chunk.face_color,
                );
                (group, MaterialMemory { resources, surface })
            });
        chunk.material_bind_group = Some(bind_group.clone());
        chunk.material_memory = Some(memory.clone());
    }
}

fn material_has_images(material: &crate::scene::model::material_model::MeshMaterial) -> bool {
    [
        &material.diffuse_map,
        &material.specular_map,
        &material.reflection_map,
        &material.opacity_map,
        &material.bump_map,
        &material.refraction_map,
        &material.normal_map,
    ]
    .iter()
    .any(|map| map.image.is_some())
}

pub(super) fn material_is_transparent(
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
    color: [f32; 4],
) -> bool {
    color[3] < 0.999
        || material.is_some_and(|material| {
            material.translucence > 0.0
                || (material.channel_flags as u32 & 0x08 != 0
                    && material
                        .opacity_map
                        .image
                        .as_deref()
                        .is_some_and(|image| !opacity_image_is_binary_cutout(image)))
        })
}

pub(super) fn opacity_image_is_binary_cutout(
    image: &crate::scene::model::material_model::MaterialImage,
) -> bool {
    let (pixels, rest) = image.rgba.as_chunks::<4>();
    !image.rgba.is_empty()
        && pixels.iter().all(|pixel| matches!(pixel[0], 0 | 255))
        && rest.is_empty()
}

/// A place on a mesh, as a texture map sees it: in the object's own system or
/// in the drawing's.
#[derive(Clone, Copy)]
pub(super) struct MappedPoint {
    pub(super) position: [f32; 3],
    pub(super) position_low: [f32; 3],
    pub(super) normal: [f32; 3],
    /// The box of the whole mesh.
    pub(super) bounds: [f32; 6],
}

pub(super) fn material_map_uv(
    map: &crate::scene::model::material_model::MeshTextureMap,
    mapper: Option<&crate::scene::model::material_model::MeshMaterialMapper>,
    local: MappedPoint,
    model: MappedPoint,
) -> [f32; 2] {
    let MappedPoint { mut position, position_low, mut normal, mut bounds } =
        if map.auto_transform & 4 != 0 { model } else { local };
    if let Some(mapper) = mapper {
        position = mapper.map_position(position, position_low);
        normal = mapper.map_normal(normal);
        bounds = mapper.map_bounds(bounds);
    }
    if map.auto_transform & 2 != 0 {
        for axis in 0..3 {
            let extent = bounds[axis + 3] - bounds[axis];
            position[axis] = if extent.is_finite() && extent.abs() > f32::EPSILON {
                (position[axis] - bounds[axis]) / extent
            } else {
                0.0
            };
        }
    }
    let m = &map.transform;
    let p = [
        position[0] * m[0] + position[1] * m[1] + position[2] * m[2] + m[3],
        position[0] * m[4] + position[1] * m[5] + position[2] * m[6] + m[7],
        position[0] * m[8] + position[1] * m[9] + position[2] * m[10] + m[11],
    ];
    match map.projection {
        3 => [p[1].atan2(p[0]) / std::f32::consts::TAU + 0.5, p[2]],
        4 => {
            let radius = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            if radius <= f32::EPSILON {
                [0.0; 2]
            } else {
                [
                    p[1].atan2(p[0]) / std::f32::consts::TAU + 0.5,
                    (p[2] / radius).clamp(-1.0, 1.0).acos() / std::f32::consts::PI,
                ]
            }
        }
        2 => {
            let n = [normal[0].abs(), normal[1].abs(), normal[2].abs()];
            if n[0] >= n[1] && n[0] >= n[2] {
                [p[1], p[2]]
            } else if n[1] >= n[2] {
                [p[0], p[2]]
            } else {
                [p[0], p[1]]
            }
        }
        _ => [p[0], p[1]],
    }
}

pub(super) fn material_uvs(
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
    local: MappedPoint,
    model: MappedPoint,
) -> [[f32; 2]; 7] {
    let Some(material) = material else {
        return [[0.0; 2]; 7];
    };
    let uv = |map: &crate::scene::model::material_model::MeshTextureMap| {
        if map.image.is_none() {
            [0.0; 2]
        } else {
            material_map_uv(map, material.mapper.as_ref(), local, model)
        }
    };
    [
        uv(&material.diffuse_map),
        uv(&material.specular_map),
        uv(&material.reflection_map),
        uv(&material.opacity_map),
        uv(&material.bump_map),
        uv(&material.refraction_map),
        uv(&material.normal_map),
    ]
}

/// A material's values as the vertices carry them.
type MaterialVertexParams = ([f32; 4], [f32; 4], [f32; 4], [f32; 4], [u32; 4]);

fn material_vertex_params(
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
) -> MaterialVertexParams {
    let Some(material) = material else {
        return (
            [0.5, 0.0, 0.0, 0.0],
            [0.08, 0.08, 0.08, 1.0],
            [0.3, 0.3, 0.3, 0.0],
            [1.0; 4],
            [0, 127, 0, 0],
        );
    };
    (
        [
            material.gloss,
            material.reflectivity,
            material.self_illumination,
            material.luminance,
        ],
        [
            material.specular[0],
            material.specular[1],
            material.specular[2],
            material.refraction_index,
        ],
        [
            material.ambient[0],
            material.ambient[1],
            material.ambient[2],
            material.translucence,
        ],
        [
            material.normal_map_strength,
            material.indirect_bump_scale,
            material.reflectance_scale,
            material.transmittance_scale,
        ],
        [
            material.illumination_model as u32,
            material.channel_flags as u32,
            material.mode as u32,
            material.luminance_mode as u32,
        ],
    )
}
