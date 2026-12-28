//! Options > Graphics: which graphics backend the next launch uses.
//!
//! Everything here is read before the application boots (the backend is
//! chosen first), so changes are saved at once and apply on restart rather
//! than going through OK / Apply.

use crate::gpu_backend::{ActiveGpu, BackendChoice, GraphicsPrefs};
use crate::ui::message::Message;
use crate::ui::style::settings::{switch, value_text, Section, Setting, CONTROL_WIDTH};
use crate::ui::window::options::OptionsMsg;

fn unknown(s: &str) -> String {
    if s.is_empty() {
        crate::t!("Unknown").into_owned()
    } else {
        s.to_string()
    }
}

/// The line under the page title.
pub fn hint() -> String {
    crate::t!("Saved immediately. Changes take effect the next time Open CAD Studio starts.")
        .into_owned()
}

pub fn view(prefs: GraphicsPrefs, active: ActiveGpu) -> Vec<Section<'static>> {
    let backend = crate::ui::dropdown_list::pick_list(
        Some(prefs.backend),
        BackendChoice::available(),
        |choice: &BackendChoice| crate::t!(choice.label()).into_owned(),
    ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
    .on_select(|v0| Message::Options(OptionsMsg::GraphicsBackendChanged(v0)))
    .width(CONTROL_WIDTH);

    let backend_name = match active.backend.as_deref() {
        Some("dx12") => "DirectX 12".to_string(),
        Some("vulkan") => "Vulkan".to_string(),
        Some("gl") => "OpenGL".to_string(),
        Some("metal") => "Metal".to_string(),
        Some(other) => other.to_string(),
        None => {
            if cfg!(target_os = "macos") {
                "Metal".to_string()
            } else {
                unknown("")
            }
        }
    };
    let this_session = vec![
        Setting::new(
            crate::t!("GPU"),
            value_text(unknown(active.adapter.as_deref().unwrap_or(""))),
        ),
        Setting::new(crate::t!("Driver"), value_text(unknown(&active.driver))),
        Setting::new(crate::t!("Backend"), value_text(backend_name)),
        Setting::new(
            crate::t!("Selected by"),
            value_text(unknown(&active.origin)),
        ),
    ];

    let mut next_launch = vec![
        Setting::new(crate::t!("Graphics backend"), backend),
        Setting::new(
            crate::t!("Use the compatibility renderer (for GPUs without shader storage buffers)"),
            switch(prefs.compat_renderer)
                .on_toggle(|v0| Message::Options(OptionsMsg::GraphicsCompatToggled(v0))),
        ),
    ];
    if cfg!(target_os = "windows") {
        next_launch.push(Setting::new(
            crate::t!("Prefer OpenGL on older GPUs (automatic backend only)"),
            switch(prefs.legacy_gl)
                .on_toggle(|v0| Message::Options(OptionsMsg::GraphicsLegacyGlToggled(v0))),
        ));
    }
    next_launch.push(Setting::note(crate::t!(
        "If a pinned backend fails to start, the next launch falls back to automatic selection. \
         The --backend option and the WGPU_BACKEND variable override this page."
    )));

    vec![
        Section::new(crate::t!("This session"), this_session),
        Section::new(crate::t!("Next launch"), next_launch)
            .restores(super::OptionsSection::Graphics),
    ]
}
