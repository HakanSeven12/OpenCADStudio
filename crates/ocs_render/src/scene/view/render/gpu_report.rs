//! Cold uploads in parts, and the reports of what the device holds.

/// Report what the renderer is holding on the device, when it changes.
///
/// Only on change: `prepare` runs thousands of times a session and these
/// numbers move a handful of times. RSS is deliberately not used — the
/// allocator and the driver both retain high-water memory that RSS cannot tell
/// apart from live resources.
#[cfg(all(test, feature = "performance-audit"))]
pub fn performance_audit_report_gpu_live(pipeline: &crate::scene::pipeline::MultiPipeline) {
    report_gpu_live(pipeline);
}

/// Separate the three biggest cold-copy batches on DX12 and Vulkan. Keep the
/// normal one-submit path for small views and other backends.
pub(super) fn split_cold_upload_enabled(device: &iced::wgpu::Device) -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("OCS_DX12_SPLIT_UPLOAD").as_deref() != Some("0".as_ref()))
        && splits_cold_uploads(device.adapter_info().backend)
}

/// The backends whose cold uploads go in several submissions.
///
/// Each submission lets wgpu take back the staging of the copies before it.
/// In one, the staging of every viewport a sheet uploads is alive at once.
/// Vulkan allocates staging where the CPU can write, and with a resizable
/// BAR that is video memory: a sheet of 23 viewports held 2.4 GB more of it
/// and ran an 8 GB card out of memory; every frame after that failed.
pub(super) fn splits_cold_uploads(backend: iced::wgpu::Backend) -> bool {
    matches!(backend, iced::wgpu::Backend::Dx12 | iced::wgpu::Backend::Vulkan)
}

pub(super) fn frame_memory_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    crate::perf::enabled() && *ENABLED.get_or_init(|| {
        !cfg!(target_arch = "wasm32") && std::env::var_os("PERF_FRAME_MEMORY").is_some()
    })
}

pub(super) fn report_frame_memory(
    frame: u64,
    viewport: Option<usize>,
    stage: &str,
    device: Option<&iced::wgpu::Device>,
) {
    let (rss, commit) = ocs_base::sysinfo::process_memory_bytes();
    // The allocator report excludes resources not managed by wgpu's backend
    // allocator. Collect it outside the submission callback.
    let allocator = device.and_then(iced::wgpu::Device::generate_allocator_report);
    let gpu = allocator.as_ref().map(|report| serde_json::json!({
        "allocated_bytes": report.total_allocated_bytes,
        "reserved_bytes": report.total_reserved_bytes,
        "allocations": report.allocations.len(),
        "blocks": report.blocks.len(),
        "labeled_staging_bytes": report.allocations.iter()
            .filter(|allocation| allocation.name == "(wgpu internal) Staging")
            .map(|allocation| allocation.size).sum::<u64>(),
    }));
    crate::perf_record!("[perf] frame-memory-json {}", serde_json::json!({
        "frame": frame,
        "viewport": viewport,
        "stage": stage,
        "process_rss_bytes": rss,
        "process_private_commit_bytes": commit,
        "wgpu_allocator": gpu,
    }));
}

pub(super) fn report_gpu_live(pipeline: &crate::scene::pipeline::MultiPipeline) {
    use std::cell::Cell;
    if !crate::perf::enabled() {
        return;
    }
    thread_local! {
        static LAST: Cell<Option<crate::scene::pipeline::GpuLiveBytes>> = const { Cell::new(None) };
    }
    let now = pipeline.gpu_live_bytes();
    LAST.with(|last| {
        if last.get() == Some(now) {
            return;
        }
        last.set(Some(now));
        const MIB: f64 = 1024.0 * 1024.0;
        let mib = |bytes: u64| bytes as f64 / MIB;
        crate::perf_record!(
            "[perf] gpu-live slots={} total={:.1}MiB shadow={:.1} targets={:.1} \
text_atlas={:.1} wire_arena={:.1} block_geometry={:.1} wire_lod={:.1}",
            now.slots,
            mib(now.total()),
            mib(now.shadow),
            mib(now.render_targets),
            mib(now.text_atlas),
            mib(now.wire_arena),
            mib(now.block_geometry),
            mib(now.wire_lod),
        );
        // Exact byte counts for automated comparisons. The human-readable
        // diagnostic above remains compatible with existing traces.
        crate::perf_record!(
            "[perf] gpu-live-json {}",
            serde_json::json!({
                "schema": 1,
                "scope": "logical live resources; excludes driver heaps/alignment, staging, iced and ViewCube; Depth24Plus estimated",
                "total_bytes": now.total(),
                "categories": now,
            })
        );
    });
}
