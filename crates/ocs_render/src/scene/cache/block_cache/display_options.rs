//! The fades and the default lineweight of the user profile.

/// Fade `color` toward `bg` by 50%, preserving alpha. Used to mark xref
/// geometry — the hue stays recognizable but the contrast against the
/// background drops, reading as "washed out".
pub fn fade_toward_bg(color: [f32; 4], bg: [f32; 4]) -> [f32; 4] {
    const T: f32 = 0.5;
    [
        color[0] * (1.0 - T) + bg[0] * T,
        color[1] * (1.0 - T) + bg[1] * T,
        color[2] * (1.0 - T) + bg[2] * T,
        color[3],
    ]
}

/// The fade ratios of the user profile, in percent of the way toward the
/// background: LAYLOCKFADECTL for objects on locked layers, XDWGFADECTL for
/// referenced drawings and XFADECTL for what is outside the REFEDIT working
/// set. Zero or negative fades nothing (a negative value keeps the amount for
/// when it is turned on again. With them FIELDDISPLAY, whether fields show on
/// a gray box. Each scene holds its copy (`display_settings.display_options`),
/// which the application sets; tessellation takes it down with the
/// background colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DisplayOptions {
    pub layer_lock: i32,
    pub xref: i32,
    pub refedit: i32,
    pub field_display: bool,
    pub hatch_osnap: bool,
    /// OLEHIDE: which OLE objects the views leave out (see
    /// `ole2frame::hidden`).
    pub ole_hide: i16,
    /// IMAGEFRAME of the user profile: the image frame a drawing without its
    /// own image variables shows (`frame::mode`).
    pub image_frame: i16,
    /// LINETYPE3DPLINE: 3D polylines draw their linetype; off, they stay
    /// continuous.
    pub linetype_3d_pline: u8,
    /// LWDEFAULT: the width of the Default lineweight, in hundredths of a
    /// millimetre.
    pub default_lineweight: i16,
    /// The view does not look straight down: objects with a plan and a
    /// model display draw the model's.
    pub off_plan: bool,
}

impl Default for DisplayOptions {
    fn default() -> Self {
        Self { layer_lock: 50, xref: 70, refedit: 70, field_display: true, hatch_osnap: false, ole_hide: 0, image_frame: crate::scene::frame::DEFAULT_PROFILE_IMAGE_FRAME, linetype_3d_pline: 0, default_lineweight: DEFAULT_LINEWEIGHT, off_plan: false }
    }
}

/// The Default lineweight, in hundredths of a millimetre, until LWDEFAULT sets
/// another one.
pub const DEFAULT_LINEWEIGHT: i16 = 25;

/// LWDEFAULT as [`set_profile_display_options`] last set it. Lineweights are
/// resolved far below the places that know the options, so it is read here.
static PROFILE_DEFAULT_LINEWEIGHT: std::sync::atomic::AtomicI16 =
    std::sync::atomic::AtomicI16::new(DEFAULT_LINEWEIGHT);

/// The width the Default lineweight stands for, in millimetres.
pub fn default_lineweight_mm() -> f32 {
    f32::from(PROFILE_DEFAULT_LINEWEIGHT.load(std::sync::atomic::Ordering::Relaxed)) / 100.0
}

/// The profile's options, for a scene made where the application cannot
/// hand it its copy: the loader prepares a drawing's first sets in one of its
/// own, and those must carry the same fades (#4793).
static PROFILE_DISPLAY_OPTIONS: std::sync::Mutex<Option<DisplayOptions>> = std::sync::Mutex::new(None);

/// The application sets the profile's options here whenever they change.
pub fn set_profile_display_options(options: DisplayOptions) {
    PROFILE_DEFAULT_LINEWEIGHT.store(
        options.default_lineweight,
        std::sync::atomic::Ordering::Relaxed,
    );
    if let Ok(mut profile) = PROFILE_DISPLAY_OPTIONS.lock() {
        *profile = Some(options);
    }
}

/// What a new scene starts with: the profile's options, once the application
/// has set them.
pub fn profile_display_options() -> DisplayOptions {
    PROFILE_DISPLAY_OPTIONS.lock().ok().and_then(|profile| *profile).unwrap_or_default()
}

pub(super) fn fade(color: [f32; 4], bg: [f32; 4], percent: i32) -> [f32; 4] {
    let t = percent.clamp(0, 90) as f32 / 100.0;
    [
        color[0] * (1.0 - t) + bg[0] * t,
        color[1] * (1.0 - t) + bg[1] * t,
        color[2] * (1.0 - t) + bg[2] * t,
        color[3],
    ]
}

/// A colour of an object on a locked layer, faded by LAYLOCKFADECTL.
pub fn layer_lock_fade(color: [f32; 4], bg: [f32; 4], display_options: DisplayOptions) -> [f32; 4] {
    fade(color, bg, display_options.layer_lock)
}

/// A colour outside the REFEDIT working set, faded by XFADECTL.
pub fn refedit_fade(color: [f32; 4], bg: [f32; 4], display_options: DisplayOptions) -> [f32; 4] {
    fade(color, bg, display_options.refedit)
}

/// A referenced drawing's colour faded by XDWGFADECTL.
pub fn xref_fade(color: [f32; 4], bg: [f32; 4], display_options: DisplayOptions) -> [f32; 4] {
    fade(color, bg, display_options.xref)
}
