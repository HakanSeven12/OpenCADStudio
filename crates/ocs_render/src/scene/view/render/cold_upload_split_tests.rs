use super::*;
use iced::wgpu::Backend;

#[test]
fn a_vulkan_cold_upload_goes_in_several_submissions() {
    // In one submission, every staging copy of a sheet's viewports was
    // alive at once. On Vulkan that staging can sit in video memory, and
    // a sheet of 23 viewports ran an 8 GB card out of it.
    assert!(splits_cold_uploads(Backend::Vulkan));
    assert!(splits_cold_uploads(Backend::Dx12));
}

#[test]
fn the_other_backends_keep_one_submission() {
    for backend in [Backend::Metal, Backend::Gl, Backend::BrowserWebGpu, Backend::Noop] {
        assert!(!splits_cold_uploads(backend), "{backend:?}");
    }
}
