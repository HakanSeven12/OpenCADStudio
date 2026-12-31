//! The textures a view is drawn into, and the bind groups that read them.

use super::*;

impl Pipeline {
    /// Whatever is bound at the frame group's shadow slot: the real depth
    /// target when this viewport casts shadows, the 1x1 placeholder otherwise.
    fn shadow_view(&self) -> &wgpu::TextureView {
        match &self.shadow_full {
            Some((_, view)) => view,
            None => &self.shadow_fallback_view,
        }
    }

    /// Rebuild the frame bind group from whatever this slot currently holds.
    ///
    /// Three things can change what belongs in it — a background image, an
    /// environment image, and whether the shadow target exists — and it used to
    /// be assembled inline at each. One builder means a shadow transition
    /// cannot forget the background the slot already had.
    pub(super) fn rebuild_frame_bind_group(&mut self, device: &wgpu::Device) {
        let background_view = self
            .background_texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let environment_view = self
            .environment_texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut views = FrameViews {
            background: &background_view,
            environment: &environment_view,
            background_sampler: &self.background_sampler,
            shadow: self.shadow_view(),
            shadow_sampler: &self.shadow_sampler,
            mesh_depth: &self.mesh_depth_view,
            draw_order: &self.draw_order_buffer,
        };
        let frame = frame_bind_group(device, &self.frame_bgl, &self.uniform_buffer, &views);
        let selection = frame_bind_group(
            device,
            &self.frame_bgl,
            &self.selection_uniform_buffer,
            &views,
        );
        views.mesh_depth = &self.shadow_fallback_view;
        let mesh_depth = frame_bind_group(device, &self.frame_bgl, &self.uniform_buffer, &views);
        self.uniform_bind_group = frame;
        self.selection_uniform_bind_group = selection;
        self.mesh_depth_bind_group = mesh_depth;
    }

    /// Allocate or drop the shadow target to match `shadow_enabled`.
    ///
    /// Only on a transition: the frame bind group has to be rebuilt with the
    /// new view, and a viewport that keeps its shadow setting should not pay
    /// for that every frame.
    pub(super) fn sync_shadow_target(&mut self, device: &wgpu::Device) {
        match (self.shadow_enabled, self.shadow_full.is_some()) {
            (true, false) => {
                let errors_before = gpu_errors_seen();
                let texture = create_shadow_texture(device, SHADOW_MAP_SIZE);
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                if gpu_errors_seen() == errors_before {
                    self.shadow_full = Some((texture, view));
                }
            }
            (false, true) => self.shadow_full = None,
            _ => return,
        }
        self.rebuild_frame_bind_group(device);
    }

    /// Give back only what drawing a frame needs, and keep every upload with
    /// the key that describes it: the slot of a viewport the zoom or a pan left
    /// off the canvas of the layout on screen, which comes back with the next
    /// zoom or pan (see [`MultiPipeline::release_idle_slots`]).
    pub fn release_render_targets(&mut self, device: &wgpu::Device) {
        // The new resolve texture is empty: back at the very same placement,
        // the viewport must draw again, not blit it (its signature matches).
        self.render_sig = u64::MAX;
        self.block_lod = Default::default();
        if self.wire_borrowed {
            self.forget_arena_ranges();
        }
        self.give_back_render_targets(device);
        self.targets_released = true;
    }

    /// The render, halo and shadow targets back to their smallest size.
    pub(super) fn give_back_render_targets(&mut self, device: &wgpu::Device) {
        // `ensure_depth_texture` drops the halo targets only when the rounded
        // size changes.
        self.wire_highlight_target = None;
        self.wire_highlight_solids = None;
        // `shadow_enabled` is left alone, so `sync_shadow_target` reallocates
        // on the next frame that still wants shadows.
        if self.shadow_full.take().is_some() {
            self.rebuild_frame_bind_group(device);
        }
        // Back to the smallest allocation the rounding allows (128x128, about
        // 0.6 MiB against the ~70 MiB a full-canvas slot holds). Going through
        // `ensure_depth_texture` rather than reaching for the textures directly
        // keeps the blit bind group consistent with the views it samples.
        self.ensure_depth_texture(device, Size::new(1, 1));
        // ...and make the next real size a mismatch, so it reallocates.
        self.alloc_size = Size::new(0, 0);
    }

    pub fn ensure_depth_texture(&mut self, device: &wgpu::Device, size: Size<u32>) {
        // Record the requested render size every frame (the blit UV scale reads
        // it); only reallocate the textures when the *rounded* size changes.
        let max_dim = device.limits().max_texture_dimension_2d.max(1);
        MAX_SURFACE_SIDE.store(max_dim, std::sync::atomic::Ordering::Relaxed);
        let clamped = Size::new(size.width.clamp(1, max_dim), size.height.clamp(1, max_dim));
        self.depth_texture_size = clamped;
        let alloc = Size::new(
            round_up_tex(clamped.width, max_dim),
            round_up_tex(clamped.height, max_dim),
        );
        if self.alloc_size != alloc {
            let size = alloc;
            self.wire_highlight_target = None;
            self.wire_highlight_solids = None;
            let depth_tex = create_depth_texture(device, size);
            self.depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.mesh_depth_texture = create_mesh_depth_texture(device, size, self.mesh_depth_copy);
            self.mesh_depth_view = self
                .mesh_depth_texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            self.rebuild_frame_bind_group(device);
            let resolve_tex = create_resolve_texture(device, size, self.surface_format);
            let resolve_view = resolve_tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.msaa_view = if msaa_samples() > 1 {
                create_msaa_texture(device, size, self.surface_format)
                    .create_view(&wgpu::TextureViewDescriptor::default())
            } else {
                resolve_tex.create_view(&wgpu::TextureViewDescriptor::default())
            };
            self.blit_bind_group = self.resolve_blit_bind_group(device, &resolve_view, &self.blit_sampler);
            self.resolve_view = resolve_view;
            self.alloc_size = alloc;
        }
    }

    /// The size [`Self::ensure_depth_texture`] allocates for a `size` request.
    pub(in crate::scene) fn target_alloc_size(device: &wgpu::Device, size: Size<u32>) -> Size<u32> {
        let max_dim = device.limits().max_texture_dimension_2d.max(1);
        Size::new(
            round_up_tex(size.width.clamp(1, max_dim), max_dim),
            round_up_tex(size.height.clamp(1, max_dim), max_dim),
        )
    }

    /// Take over `donor`'s render targets, which have the size this slot is
    /// about to allocate, and give `donor` back the smallest ones. The
    /// resolve texture holds the donor's last frame, so this slot draws
    /// again instead of blitting it; the donor does too, should it draw again.
    pub(super) fn adopt_render_targets(&mut self, donor: &mut Pipeline, device: &wgpu::Device) {
        std::mem::swap(&mut self.depth_view, &mut donor.depth_view);
        std::mem::swap(&mut self.mesh_depth_texture, &mut donor.mesh_depth_texture);
        std::mem::swap(&mut self.mesh_depth_view, &mut donor.mesh_depth_view);
        std::mem::swap(&mut self.msaa_view, &mut donor.msaa_view);
        std::mem::swap(&mut self.resolve_view, &mut donor.resolve_view);
        std::mem::swap(&mut self.alloc_size, &mut donor.alloc_size);
        self.wire_highlight_target = None;
        self.wire_highlight_solids = None;
        self.targets_released = false;
        self.render_sig = u64::MAX;
        self.rebuild_frame_bind_group(device);
        self.blit_bind_group = self.resolve_blit_bind_group(device, &self.resolve_view, &self.blit_sampler);
        // The donor's bind groups still name the views it handed over: point
        // them at what it holds now before it gives that back.
        donor.rebuild_frame_bind_group(device);
        donor.blit_bind_group = donor.resolve_blit_bind_group(device, &donor.resolve_view, &donor.blit_sampler);
        donor.release_render_targets(device);
    }

    pub(super) fn halo_targets(&self, device: &wgpu::Device, glow: bool) -> HaloTargets {
        let view = |size, format| {
            create_resolve_texture(device, size, format)
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let mask = view(self.alloc_size, self.surface_format);
        // Recolouring reads only the mask. Keep a valid binding for
        // the composite without allocating full-size halo textures.
        let size = if glow { self.alloc_size } else { Size::new(1, 1) };
        let tiles = view(Size::new(size.width.div_ceil(16), size.height.div_ceil(16)), HALO_FORMAT);
        let rows = view(size, HALO_FORMAT);
        let halo = view(size, HALO_FORMAT);
        HaloTargets {
            glow,
            mask_input: self.resolve_blit_bind_group(device, &mask, &self.halo_sampler),
            tile_input: self.glow_bind_group(device, &mask, &tiles),
            rows_input: self.glow_bind_group(device, &rows, &tiles),
            tiles,
            glow_input: self.glow_bind_group(device, &halo, &mask),
            mask,
            rows,
            halo,
        }
    }

    fn glow_bind_group(
        &self,
        device: &wgpu::Device,
        halo: &wgpu::TextureView,
        mask: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glow.bind_group"),
            layout: &self.glow_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(halo),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.halo_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.blit_uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(mask),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&self.resolve_view),
                },
            ],
        })
    }

    fn resolve_blit_bind_group(
        &self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blit.bind_group"),
            layout: &self.blit_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.blit_uniform_buffer.as_entire_binding(),
                },
            ],
        })
    }
}

/// Round a texture dimension up to a coarse grid so a live divider drag
/// doesn't recreate the depth / MSAA / resolve textures on every frame. See
/// `alloc_size` — this is the mitigation for the Windows-Firefox freeze (#191).
pub(super) fn round_up_tex(n: u32, max_dim: u32) -> u32 {
    const GRID: u32 = 128;
    n.max(1)
        .div_ceil(GRID)
        .saturating_mul(GRID)
        .min(max_dim.max(1))
}

/// A square `Depth32Float` render target for the shadow pass. `side` is 1 for
/// the placeholder that keeps the frame bind group satisfied while shadows are
/// off, and `SHADOW_MAP_SIZE` for the real thing.
pub(super) fn create_shadow_texture(device: &wgpu::Device, side: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shadow.texture"),
        size: wgpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

pub(super) const MESH_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

pub(in crate::scene) fn create_mesh_depth_texture(
    device: &wgpu::Device,
    size: Size<u32>,
    copyable: bool,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("viewer.mesh_depth_texture"),
        size: wgpu::Extent3d {
            width: size.width.max(1),
            height: size.height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: MESH_DEPTH_FORMAT,
        // COPY_SRC only where a plot reads it back, to hide the edges it
        // draws over a shaded viewport's raster
        // (`MultiPipeline::mesh_depth_source`).
        usage: if copyable {
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
        } else {
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING
        },
        view_formats: &[],
    })
}

pub(super) fn create_depth_texture(device: &wgpu::Device, size: Size<u32>) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("viewer.depth_texture"),
        size: wgpu::Extent3d {
            width: size.width.max(1),
            height: size.height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: msaa_samples(),
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth24PlusStencil8,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}

/// The row-distance buffer and finished halo.
pub(super) const HALO_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The highlight overlay (`mask`, the highlighted objects in their
/// highlight colour) and the full-size textures the halo is found in: the
/// nearest highlight per row (`rows`) and the halo itself (`halo`). Each
/// `_input` bind group lets the next pass read its texture; `glow_input` gives the composite the halo and the mask.
pub(super) struct HaloTargets {
    pub(super) glow: bool,
    pub(super) tiles: wgpu::TextureView,
    pub(super) tile_input: wgpu::BindGroup,
    pub(super) mask: wgpu::TextureView,
    pub(super) rows: wgpu::TextureView,
    pub(super) halo: wgpu::TextureView,
    pub(super) mask_input: wgpu::BindGroup,
    pub(super) rows_input: wgpu::BindGroup,
    pub(super) glow_input: wgpu::BindGroup,
}

pub(super) fn create_resolve_texture(
    device: &wgpu::Device,
    size: Size<u32>,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("viewer.resolve_texture"),
        size: wgpu::Extent3d {
            width: size.width.max(1),
            height: size.height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

pub(super) fn create_msaa_texture(
    device: &wgpu::Device,
    size: Size<u32>,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("viewer.msaa_texture"),
        size: wgpu::Extent3d {
            width: size.width.max(1),
            height: size.height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: msaa_samples(),
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}
