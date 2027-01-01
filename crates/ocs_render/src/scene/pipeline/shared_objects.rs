//! Shader modules, layouts and pipelines shared by every view of a device.

use super::*;

/// GPU objects built once per device: every viewport slot builds the same
/// ~40 shaders and their pipelines, which took ~85 ms for each new viewport
/// on its first frame. They are immutable, so slots share them. The key is
/// the whole descriptor as `Debug` prints it, GPU objects in it by their id;
/// only the current device's objects are kept, another device replaces them.
#[derive(Default)]
pub(super) struct SharedGpuObjects {
    pub(super) shaders: rustc_hash::FxHashMap<u64, wgpu::ShaderModule>,
    pub(super) bind_group_layouts: rustc_hash::FxHashMap<u64, wgpu::BindGroupLayout>,
    pub(super) pipeline_layouts: rustc_hash::FxHashMap<u64, wgpu::PipelineLayout>,
    pub(super) render_pipelines: rustc_hash::FxHashMap<u64, wgpu::RenderPipeline>,
}

impl SharedGpuObjects {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn add(&mut self, other: Self) {
        self.shaders.extend(other.shaders);
        self.bind_group_layouts.extend(other.bind_group_layouts);
        self.pipeline_layouts.extend(other.pipeline_layouts);
        self.render_pipelines.extend(other.render_pipelines);
    }
}

// Per thread: GPU objects are made on the render thread, and on the web a
// device cannot cross threads at all. What `warm` builds ahead on a worker is
// moved here.
thread_local! {
    pub(super) static SHARED_GPU_OBJECTS: std::cell::RefCell<Option<(wgpu::Device, SharedGpuObjects)>> =
        const { std::cell::RefCell::new(None) };
}

fn with_shared_gpu_objects<T>(
    device: &wgpu::Device,
    key: &dyn std::fmt::Debug,
    pick: impl Fn(&mut SharedGpuObjects) -> &mut rustc_hash::FxHashMap<u64, T>,
    create: impl FnOnce() -> T,
) -> T
where
    T: Clone,
{
    use std::hash::Hasher;
    // Kill-switch: `OCS_NO_SHARED_GPU` builds every object afresh, to tell a
    // fault of the sharing from one of the objects.
    static DISABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *DISABLED.get_or_init(|| std::env::var_os("OCS_NO_SHARED_GPU").is_some()) {
        return create();
    }
    let mut hasher = rustc_hash::FxHasher::default();
    {
        use std::fmt::Write;
        struct Feed<'a>(&'a mut rustc_hash::FxHasher);
        impl Write for Feed<'_> {
            fn write_str(&mut self, text: &str) -> std::fmt::Result {
                self.0.write(text.as_bytes());
                Ok(())
            }
        }
        let _ = write!(Feed(&mut hasher), "{key:?}");
    }
    let hash = hasher.finish();
    let cached = SHARED_GPU_OBJECTS.with_borrow_mut(|objects| {
        if objects.as_ref().is_none_or(|(owner, _)| owner != device) {
            *objects = Some((device.clone(), SharedGpuObjects::default()));
        }
        objects.as_mut().and_then(|(_, shared)| pick(shared).get(&hash).cloned())
    });
    if let Some(object) = cached {
        return object;
    }
    // Created outside the borrow: creating an object may build another.
    let object = create();
    SHARED_GPU_OBJECTS.with_borrow_mut(|objects| {
        if let Some((_, shared)) = objects.as_mut() {
            pick(shared).insert(hash, object.clone());
        }
    });
    object
}

pub(crate) fn shared_shader_module(
    device: &wgpu::Device,
    mut descriptor: wgpu::ShaderModuleDescriptor<'_>,
) -> wgpu::ShaderModule {
    // On OpenGL naga writes an invariant position that a fragment stage reads
    // as `invariant gl_FragCoord;`, which older drivers (AMD's legacy one)
    // refuse to compile. `@invariant` is there for Metal's fast math only.
    if let wgpu::ShaderSource::Wgsl(source) = &descriptor.source {
        if source.contains("@invariant") && device.adapter_info().backend == wgpu::Backend::Gl {
            descriptor.source = wgpu::ShaderSource::Wgsl(source.replace("@invariant ", "").into());
        }
    }
    let key = match &descriptor.source {
        wgpu::ShaderSource::Wgsl(source) => (descriptor.label, source.clone()),
        _ => return device.create_shader_module(descriptor),
    };
    with_shared_gpu_objects(device, &key, |shared| &mut shared.shaders, || {
        device.create_shader_module(descriptor)
    })
}

pub(crate) fn shared_bind_group_layout(
    device: &wgpu::Device,
    descriptor: &wgpu::BindGroupLayoutDescriptor<'_>,
) -> wgpu::BindGroupLayout {
    with_shared_gpu_objects(device, descriptor, |shared| &mut shared.bind_group_layouts, || {
        device.create_bind_group_layout(descriptor)
    })
}

pub(crate) fn shared_pipeline_layout(
    device: &wgpu::Device,
    descriptor: &wgpu::PipelineLayoutDescriptor<'_>,
) -> wgpu::PipelineLayout {
    with_shared_gpu_objects(device, descriptor, |shared| &mut shared.pipeline_layouts, || {
        device.create_pipeline_layout(descriptor)
    })
}

pub(crate) fn shared_render_pipeline(
    device: &wgpu::Device,
    descriptor: &wgpu::RenderPipelineDescriptor<'_>,
) -> wgpu::RenderPipeline {
    with_shared_gpu_objects(device, descriptor, |shared| &mut shared.render_pipelines, || {
        device.create_render_pipeline(descriptor)
    })
}
