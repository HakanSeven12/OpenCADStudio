//! Preference types, defaults and limits the views show and edit: cursor,
//! navigation and isometric plane settings, the block editor and palette
//! preferences, the themes and the model-space background. The application
//! keeps them in its settings file.


use serde::{Deserialize, Serialize};

/// Cursor shown over the drawing viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CursorType {
    #[default]
    Crosshair,
    Pointer,
}

/// What a right-click in the drawing area does (SHORTCUTMENU in commercial solutions /
/// "Right-click Customization").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RightClickMode {
    /// The default of commercial solutions: a right-click always opens the shortcut menu (Enter /
    /// Cancel / the command's options while a command runs; Repeat / edit
    /// tools when idle).
    #[default]
    ShortcutMenu,
    /// The "time-sensitive right-click" of commercial solutions: a quick click is Enter (or
    /// repeats the last command when idle); holding the button longer than
    /// `right_click_hold_ms` opens the shortcut menu.
    TimeSensitive,
    /// Original Open CAD Studio behaviour: while a command runs the first
    /// right-click is Enter and a second consecutive one opens the menu;
    /// when idle a right-click opens the menu.
    EnterFirst,
}

/// The width of the layer list in the Quick Access Toolbar, in pixels.
pub const QAT_LAYER_WIDTH_MIN: u16 = 210;

pub const QAT_LAYER_WIDTH_MAX: u16 = 600;

/// ZOOMFACTOR bounds.
///
/// `ZOOM_FACTOR_SYSVAR_MAX` is where the Options slider stops: the range the
/// variable has elsewhere. Both the Options field and `SETVAR ZOOMFACTOR`
/// reach `ZOOM_FACTOR_MAX` for anyone who wants a faster wheel; the value
/// lives only in this application's own configuration file, so it is nobody
/// else's to read.
pub const ZOOM_FACTOR_MIN: i32 = 3;

pub const ZOOM_FACTOR_SYSVAR_MAX: i32 = 100;

pub const ZOOM_FACTOR_MAX: i32 = 200;

/// QUADWIDTH bounds: below 2 columns the expanded quad cannot show the
/// most-recently-used set and its tabs meaningfully, above 12 the row of
/// icons is unreadable — the range the variable itself takes.
pub const QUAD_WIDTH_MIN: u8 = 2;

pub const QUAD_WIDTH_MAX: u8 = 12;

/// QUADHOVERDELAY-style dwell bounds: above 2000 ms the hover quad becomes
/// unreachable in practice; 0 opens it immediately. Shared with the Options
/// slider so its range and labels cannot drift from this clamp.
pub const QUAD_HOVER_DELAY_MAX: u64 = 2000;

/// Hold a ZOOMFACTOR inside the range the application can store, wherever it
/// arrives from — the slider, the Options field, or a configuration file
/// written by hand or by an older build.
pub fn clamp_zoom_factor(v: i32) -> i32 {
    v.clamp(ZOOM_FACTOR_MIN, ZOOM_FACTOR_MAX)
}

/// The `Camera::zoom` step one wheel notch means at `factor`. Every 24 is one
/// camera step, so the default 60 brings the view about a quarter nearer a
/// notch and the system variable's top, 100, about a third (#1397).
pub fn zoom_notch_steps(factor: i32) -> f32 {
    factor as f32 / 24.0
}

/// How much nearer one wheel notch brings the view at `factor`, as a
/// percentage — the number the Options window shows, so that what the slider
/// and the field are setting is readable instead of implied. Derived from the
/// camera's own law, never from a second copy of it.
pub fn zoom_notch_percent(factor: i32) -> f32 {
    let ratio = crate::scene::view::camera::Camera::ZOOM_STEP
        .powf(zoom_notch_steps(clamp_zoom_factor(factor)));
    (1.0 - ratio) * 100.0
}

/// Which mouse gestures pan and orbit the model view. Besides the own CAD
/// default, the styles follow the programs they are named after, as FreeCAD
/// offers them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NavigationStyle {
    /// Middle button pans; Shift + middle button orbits.
    #[default]
    Cad,
    /// Middle button orbits; Shift + middle button, or left + right, pans.
    Blender,
    /// Middle button pans; middle with the right (or left) button orbits
    /// about the screen centre; a right click during a middle drag zooms.
    Catia,
    /// Middle button pans; middle with the left or right button orbits.
    FreeCad,
    /// Left button orbits, right button pans, both together tilt.
    Gesture,
    /// Alt + left orbits, Alt + middle pans, Alt + right zooms.
    MayaGesture,
    /// Middle pans; middle + right or Ctrl + right orbits; Ctrl + left zooms.
    OpenCascade,
    /// Left button orbits, middle pans, middle + left zooms.
    OpenInventor,
    /// Left button orbits, right pans, middle (or Shift + right) zooms.
    OpenScad,
    /// Middle pans; Shift + middle or middle + right orbits; left + right pans.
    Revit,
    /// Middle orbits; Shift + middle or middle + right pans; middle + left zooms.
    SiemensNx,
    /// Middle orbits; Ctrl + middle pans; Shift + middle zooms.
    SolidWorks,
    /// Right button orbits, middle pans.
    TinkerCad,
    /// No button needed: Shift pans, Alt orbits, Ctrl + Shift zooms.
    Touchpad,
}

/// Active pair of axes while isometric drafting is enabled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum IsoPlane {
    #[default]
    Left,
    Top,
    Right,
}

/// Render a drafting angle without a trailing `.0`, so `22.5` but `30`.
///
/// The polar pop-up formats its presets the same way; both are showing the
/// same kind of number to the same person.
pub fn format_snap_angle(deg: f32) -> String {
    if (deg - deg.round()).abs() < 1e-4 {
        format!("{}", deg.round() as i32)
    } else {
        format!("{deg}")
    }
}

/// The "settings" section of the consolidated config (`app::config`).
/// Field defaults mirror the app's in-code defaults so a missing key restores
/// the value the app boots with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BlockEditorPreferences {
    pub locked: bool,
    pub action_color: String,
    pub parameter_color: String,
    pub grip_color: String,
    pub grip_size: u8,
    pub parameter_size: u8,
    pub parameter_font: String,
    pub text_horizontal: bool,
    pub dependency_highlight: bool,
    pub value_markers: bool,
    pub dynamic_grip_color: u8,
    pub grip_tips: bool,
    pub action_bars: bool,
    pub constraint_colors: [String; 4],
}

pub const BLOCK_DISPLAY_VARIABLES: &[(&str, &str)] = &[
    ("BACTIONCOLOR", "Action color"),
    ("BPARAMETERCOLOR", "Parameter color"),
    ("BGRIPOBJCOLOR", "Grip color"),
    ("BGRIPOBJSIZE", "Grip size (pixels)"),
    ("BPARAMETERSIZE", "Parameter text size (pixels)"),
    ("BPARAMETERFONT", "Parameter font"),
    ("BPTEXTHORIZONTAL", "Keep parameter text horizontal"),
    ("BDEPENDENCYHIGHLIGHT", "Highlight dependent geometry"),
    ("BTMARKDISPLAY", "Show value-set markers"),
    ("GRIPDYNCOLOR", "Dynamic grip color (index)"),
    ("GRIPTIPS", "Show grip tips"),
    ("BACTIONBARMODE", "Display actions in bars"),
];

/// A block the Blocks palette lists from outside the current drawing (a
/// recent or favorite entry): its name, the drawing it came from (empty for
/// an unsaved drawing), when it was last used (Unix seconds), and whether it
/// stands for a whole drawing inserted as a block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PaletteBlockRef {
    pub name: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub time: u64,
    #[serde(default)]
    pub drawing: bool,
}

impl CursorType {
    pub const ALL: [Self; 2] = [Self::Crosshair, Self::Pointer];

    pub fn label(self) -> &'static str {
        match self {
            Self::Crosshair => "Crosshair",
            Self::Pointer => "Desktop pointer",
        }
    }
}

impl RightClickMode {
    pub const ALL: [Self; 3] = [Self::ShortcutMenu, Self::TimeSensitive, Self::EnterFirst];

    pub fn label(self) -> &'static str {
        match self {
            Self::ShortcutMenu => "Shortcut menu",
            Self::TimeSensitive => "Time-sensitive (quick click = Enter)",
            Self::EnterFirst => "Enter first, second click = menu",
        }
    }
}

impl NavigationStyle {
    pub const ALL: [NavigationStyle; 14] = [
        Self::Cad,
        Self::Blender,
        Self::Catia,
        Self::FreeCad,
        Self::Gesture,
        Self::MayaGesture,
        Self::OpenCascade,
        Self::OpenInventor,
        Self::OpenScad,
        Self::Revit,
        Self::SiemensNx,
        Self::SolidWorks,
        Self::TinkerCad,
        Self::Touchpad,
    ];

    /// What dragging with `held` and the modifiers does, `None` when the
    /// buttons do not navigate (a left drag selects, a right click opens the
    /// menu). `dragging` is true while a navigation drag is under way, for
    /// the styles where a button keeps one going that would not start it.
    pub fn action(
        self,
        held: NavButtons,
        shift: bool,
        ctrl: bool,
        alt: bool,
        dragging: bool,
    ) -> Option<NavAction> {
        use NavAction::*;
        let NavButtons {
            left,
            middle,
            right,
        } = held;
        match (self, left, middle, right) {
            (Self::Cad, false, true, false) => Some(if shift { Orbit } else { Pan }),
            (Self::Blender, false, true, false) => Some(if shift { Pan } else { Orbit }),
            (Self::Blender, true, false, true) => Some(Pan),
            (Self::Catia, false, true, false) => Some(Pan),
            (Self::Catia, _, true, _) => Some(Orbit),
            (Self::FreeCad, false, true, false) => Some(Pan),
            (Self::FreeCad, _, true, _) => Some(Orbit),
            // The middle button may be let go once the right one is down.
            (Self::FreeCad, false, false, true) if dragging => Some(Orbit),
            (Self::Gesture, true, false, false) => Some(Orbit),
            (Self::Gesture, false, false, true) => Some(Pan),
            (Self::Gesture, true, false, true) => Some(Roll),
            (Self::MayaGesture, true, false, false) if alt => Some(Orbit),
            (Self::MayaGesture, false, true, false) if alt => Some(Pan),
            (Self::MayaGesture, false, false, true) if alt => Some(Zoom),
            (Self::MayaGesture, true, false, true) if alt => Some(Roll),
            (Self::OpenCascade, true, false, false) if ctrl => Some(Zoom),
            (Self::OpenCascade, false, false, true) if ctrl => Some(Orbit),
            (Self::OpenCascade, false, true, true) => Some(Orbit),
            (Self::OpenCascade, false, true, false) => Some(Pan),
            (Self::OpenInventor, true, false, false) if !shift && !ctrl => Some(Orbit),
            (Self::OpenInventor, false, true, false) => Some(Pan),
            (Self::OpenInventor, true, true, false) => Some(Zoom),
            (Self::OpenScad, true, false, false) => Some(Orbit),
            (Self::OpenScad, false, false, true) => Some(if shift { Zoom } else { Pan }),
            (Self::OpenScad, false, true, false) => Some(Zoom),
            (Self::OpenScad, false, true, true) => Some(Orbit),
            (Self::Revit, false, true, false) => Some(if shift { Orbit } else { Pan }),
            (Self::Revit, false, true, true) => Some(Orbit),
            (Self::Revit, true, false, true) => Some(Pan),
            (Self::SiemensNx, false, true, false) => Some(if shift { Pan } else { Orbit }),
            (Self::SiemensNx, false, true, true) => Some(Pan),
            (Self::SiemensNx, true, true, false) => Some(Zoom),
            (Self::SolidWorks, false, true, false) => Some(if ctrl {
                Pan
            } else if shift {
                Zoom
            } else {
                Orbit
            }),
            (Self::TinkerCad, false, false, true) => Some(Orbit),
            (Self::TinkerCad, false, true, false) => Some(Pan),
            (Self::Touchpad, false, false, false) if ctrl && shift => Some(Zoom),
            (Self::Touchpad, false, false, false) if shift => Some(Pan),
            (Self::Touchpad, false, false, false) if alt => Some(Orbit),
            (Self::Touchpad, true, false, false) if shift => Some(Orbit),
            _ => None,
        }
    }

    /// A middle click (no drag) brings the point under the pointer to the
    /// centre of the view.
    pub fn middle_click_recenters(self) -> bool {
        !matches!(self, Self::Cad | Self::OpenCascade | Self::Touchpad)
    }
}

impl std::fmt::Display for NavigationStyle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&match self {
            Self::Cad => crate::t!("CAD: Shift + middle button orbits"),
            Self::Blender => crate::t!("Blender: middle button orbits, Shift pans"),
            Self::Catia => crate::t!("CATIA: middle + left button orbits"),
            Self::FreeCad => crate::t!("FreeCAD CAD: middle + left button orbits"),
            Self::Gesture => crate::t!("Gesture: left button orbits, right button pans"),
            Self::MayaGesture => crate::t!("Maya-Gesture: Alt + mouse buttons"),
            Self::OpenCascade => crate::t!("OpenCascade: Ctrl + right button orbits"),
            Self::OpenInventor => crate::t!("OpenInventor: left button orbits"),
            Self::OpenScad => crate::t!("OpenSCAD: left button orbits, right button pans"),
            Self::Revit => crate::t!("Revit: Shift + middle button orbits"),
            Self::SiemensNx => crate::t!("Siemens NX: middle button orbits, Shift pans"),
            Self::SolidWorks => crate::t!("SolidWorks: middle button orbits, Ctrl pans"),
            Self::TinkerCad => crate::t!("TinkerCAD: right button orbits"),
            Self::Touchpad => crate::t!("Touchpad: Shift pans, Alt orbits"),
        })
    }
}

impl IsoPlane {
    pub const ALL: [Self; 3] = [Self::Left, Self::Top, Self::Right];

    pub fn next(self) -> Self {
        match self {
            Self::Left => Self::Top,
            Self::Top => Self::Right,
            Self::Right => Self::Left,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Top => "Top",
            Self::Right => "Right",
        }
    }

    /// The two drafting directions, in degrees in the active UCS plane.
    pub fn angles(self) -> [f64; 2] {
        match self {
            Self::Left => [90.0, 150.0],
            Self::Top => [30.0, 150.0],
            Self::Right => [30.0, 90.0],
        }
    }
}

impl Default for BlockEditorPreferences {
    fn default() -> Self {
        Self {
            locked: false,
            action_color: "7".into(),
            parameter_color: "170".into(),
            grip_color: "141".into(),
            grip_size: 8,
            parameter_size: 12,
            parameter_font: "Simplex.shx".into(),
            text_horizontal: true,
            dependency_highlight: true,
            value_markers: true,
            dynamic_grip_color: 140,
            grip_tips: true,
            action_bars: true,
            constraint_colors: ["8".into(), "2".into(), "3".into(), "1".into()],
        }
    }
}

impl BlockEditorPreferences {
    pub fn display_variable(&self, name: &str) -> Option<String> {
        Some(match name {
            "BACTIONCOLOR" => self.action_color.clone(),
            "BPARAMETERCOLOR" => self.parameter_color.clone(),
            "BGRIPOBJCOLOR" => self.grip_color.clone(),
            "BGRIPOBJSIZE" => self.grip_size.to_string(),
            "BPARAMETERSIZE" => self.parameter_size.to_string(),
            "BPARAMETERFONT" => self.parameter_font.clone(),
            "BPTEXTHORIZONTAL" => u8::from(self.text_horizontal).to_string(),
            "BDEPENDENCYHIGHLIGHT" => u8::from(self.dependency_highlight).to_string(),
            "BTMARKDISPLAY" => u8::from(self.value_markers).to_string(),
            "GRIPDYNCOLOR" => self.dynamic_grip_color.to_string(),
            "GRIPTIPS" => u8::from(self.grip_tips).to_string(),
            "BACTIONBARMODE" => u8::from(self.action_bars).to_string(),
            _ => return None,
        })
    }

    pub fn set_display_variable(
        &mut self,
        name: &str,
        value: &str,
    ) -> Result<(), &'static str> {
        match name {
            "BACTIONCOLOR" | "BPARAMETERCOLOR" | "BGRIPOBJCOLOR" => {
                let value = crate::ui::overlay::authoring::normalize_color(value)
                    .ok_or("Use BYLAYER, BYBLOCK, an index from 1 to 255, or RGB:r,g,b.")?;
                match name {
                    "BACTIONCOLOR" => self.action_color = value,
                    "BPARAMETERCOLOR" => self.parameter_color = value,
                    _ => self.grip_color = value,
                }
            }
            "BGRIPOBJSIZE" | "BPARAMETERSIZE" | "GRIPDYNCOLOR" => {
                let value = value
                    .parse::<u8>()
                    .ok()
                    .filter(|v| *v > 0)
                    .ok_or("Enter an integer from 1 to 255.")?;
                if name == "GRIPDYNCOLOR" {
                    self.dynamic_grip_color = value;
                } else if name == "BGRIPOBJSIZE" {
                    self.grip_size = value;
                } else {
                    self.parameter_size = value;
                }
            }
            "BPARAMETERFONT" => {
                let value = value.trim().trim_matches('"');
                if value.is_empty() || value.chars().any(char::is_control) {
                    return Err("Enter a font family, font file, or primary,bigfont pair.");
                }
                self.parameter_font = value.to_owned();
            }
            "BPTEXTHORIZONTAL"
            | "BDEPENDENCYHIGHLIGHT"
            | "BTMARKDISPLAY"
            | "GRIPTIPS"
            | "BACTIONBARMODE" => {
                let value = match value {
                    "0" => false,
                    "1" => true,
                    _ => return Err("Enter 0 or 1."),
                };
                match name {
                    "BPTEXTHORIZONTAL" => self.text_horizontal = value,
                    "BDEPENDENCYHIGHLIGHT" => self.dependency_highlight = value,
                    "BTMARKDISPLAY" => self.value_markers = value,
                    "GRIPTIPS" => self.grip_tips = value,
                    _ => self.action_bars = value,
                }
            }
            _ => return Err("Unknown display variable."),
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DockSide {
    Left,
    Right,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiThemeConfig {
    pub name: String,
    pub palette: UiThemePalette,
    /// Icons use the theme's accent colours as they are, without darkening
    /// or lightening them for contrast on the ribbon.
    pub exact_icon_colors: bool,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiThemePalette {
    pub background: [u8; 3],
    pub text: [u8; 3],
    pub primary: [u8; 3],
    pub success: [u8; 3],
    pub warning: [u8; 3],
    pub danger: [u8; 3],
}

/// Every theme the user may pick: iced's built-ins followed by the Fusion
/// pair. The Fusion themes are `Theme::Custom`, so they are not in
/// `iced::Theme::ALL`; anything enumerating themes for display or for test
/// coverage must use this instead, or they silently vanish from the list.
pub fn all_themes() -> Vec<iced::Theme> {
    iced::Theme::ALL
        .iter()
        .cloned()
        .chain(crate::ui::style::fusion_theme::fusion_themes())
        .chain(crate::ui::style::studio_theme::studio_themes())
        .collect()
}

pub fn rgb_to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

/// Canvas mode for Model space.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ModelSpaceMode {
    /// Canvas background dynamically follows the active UI theme.
    #[default]
    MatchTheme,
    /// Classic CAD dark charcoal canvas (#212830) regardless of UI theme.
    ClassicDark,
    /// Custom background colors specified by the user.
    Custom,
}

/// Standard classic CAD dark charcoal background [33, 40, 48].
pub const CLASSIC_CAD_DARK_BG: [u8; 3] = [33, 40, 48];

/// Standard paper space sheet background [255, 255, 255].
pub const DEFAULT_PAPER_BG: [u8; 3] = [255, 255, 255];

/// Standard paper space desk surround [138, 138, 138].
pub const DEFAULT_DESK_BG: [u8; 3] = [138, 138, 138];

/// Persistent configuration for Model Space appearance and selection visual effects.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelSpaceThemeConfig {
    /// How the canvas background is determined.
    pub mode: ModelSpaceMode,
    /// Custom model space canvas background [R, G, B] (0–255).
    pub custom_bg: Option<[u8; 3]>,
    /// Custom paper space sheet background [R, G, B] (0–255).
    pub custom_paper_bg: Option<[u8; 3]>,
    /// Custom paper space desk/surround background [R, G, B] (0–255).
    pub custom_desk_bg: Option<[u8; 3]>,
    /// Grid opacity percentage (5–100, default 18%).
    pub grid_opacity: u8,
    /// Opacity percentage of the major grid lines (5–100). `None` keeps them
    /// at one and a half times the opacity of the minor lines.
    pub grid_major_opacity: Option<u8>,
    /// Opacity percentage of the coloured axis lines through the grid origin
    /// (5–100).
    pub grid_axis_opacity: u8,
    /// SELECTIONAREA: whether selection marquees have a translucent shaded fill.
    pub selection_area: bool,
    /// SELECTIONAREAOPACITY: transparency percentage of selection areas (0–100, default 12%).
    pub selection_opacity: u8,
    /// WINDOWSAREACOLOR: ACI index (0 = Theme Primary, 1..=255 = ACI).
    pub selection_window_color: u8,
    /// CROSSINGAREACOLOR: ACI index (0 = Theme Success, 1..=255 = ACI).
    pub selection_crossing_color: u8,
    /// SELECTIONEFFECTCOLOR: ACI index for selected entities highlight (0 = Theme Primary, 1..=255 = ACI).
    pub selection_highlight_color: u8,
    /// ACI index of the rollover (hover) highlight (0 = the default orange,
    /// 1..=255 = ACI).
    pub hover_highlight_color: u8,
    /// ACI index of what TRIM, EXTEND and EXTRIM are about to remove (0 = the
    /// default red, 1..=255 = ACI).
    pub trim_highlight_color: u8,
    /// VSEDGECOLOR: the edge colour of the shaded-with-edges modes
    /// (`None`: black).
    pub edge_color: Option<[u8; 3]>,
    /// VSEDGESMOOTH: crease angle in degrees; mesh edges whose faces meet
    /// flatter are not drawn in the shaded-with-edges modes (default 1).
    pub edge_smooth: f32,
    /// VSOCCLUDEDEDGES: the Hidden style draws edges behind faces dashed.
    pub occluded_edges: bool,
    /// COMPARECOLORADDED / REMOVED / MODIFIED: COMPARE's overlay colours.
    pub compare_added: [u8; 3],
    pub compare_removed: [u8; 3],
    pub compare_modified: [u8; 3],
    /// COMPARETOLERANCE: points closer than this compare as the same.
    pub compare_tolerance: f64,
    /// HPDLGMODE: 0 hides the Hatch panel while HATCH runs, 1 and 2 show it.
    pub hatch_dialog_mode: u8,
    /// Selection highlight opacity in percent (10–100); below 100 the
    /// object's own colour shows through.
    pub selection_highlight_opacity: u8,
    /// Extra screen pixels the selection highlight is drawn wider (0–6).
    pub selection_highlight_widen: u8,
    /// Screen pixels the selection halo reaches beyond the object (1–14,
    /// default 8); the extra width adds to it.
    pub selection_halo_width: u8,
    /// SELECTIONEFFECT: whether selected objects glow with solid highlight (true) or dash (false).
    pub selection_effect: bool,
    /// SELECTIONPREVIEW bitmask: 1 = idle, 2 = during a command, 3 = both.
    pub selection_preview: u8,
    /// Maximum number of entities highlighted while a selection box is open.
    pub selection_preview_limit: u32,
    /// PREVIEWFILTER bitcode: kinds the rollover does not light (2
    /// references, 4 tables, 8 multiline text, 16 hatches, 32 group members;
    /// 1, locked layers, is PICKLOCKED's to decide).
    pub preview_filter: u8,
    /// GRIPSIZE: grip marker half-size in pixels (1–25, default 5).
    pub grip_size: u8,
    /// GRIPCOLOR: unselected grip ACI color (0 = Theme Primary outline, 1..=255 = ACI).
    pub grip_color: u8,
    /// GRIPHOT: selected/hot grip ACI color (0 = Theme Danger, 1..=255 = ACI).
    pub grip_hot: u8,
    /// GRIPHOVER: hovered/warm grip ACI color (0 = Theme Primary Strong, 1..=255 = ACI).
    pub grip_hover: u8,
    /// True colours chosen in Options for the highlights and grips. Each one,
    /// when set, wins over its ACI index above; setting the index (from the
    /// list or its system variable) clears it.
    pub selection_highlight_rgb: Option<[u8; 3]>,
    pub hover_highlight_rgb: Option<[u8; 3]>,
    pub trim_highlight_rgb: Option<[u8; 3]>,
    pub grip_rgb: Option<[u8; 3]>,
    pub grip_hot_rgb: Option<[u8; 3]>,
    pub grip_hover_rgb: Option<[u8; 3]>,
    /// SNAPMARKERSIZE: object-snap marker half-size in pixels (1–20, default 5).
    pub snap_marker_size: u8,
    /// VPHIGHLIGHT: outline the Model viewport under the cursor when the
    /// view is split into several.
    pub viewport_hover_highlight: bool,
    /// VPHIGHLIGHTOPACITY: strength of that outline in percent (0–100);
    /// the default keeps it barely visible.
    pub viewport_hover_opacity: u8,
}

impl Default for UiThemeConfig {
    fn default() -> Self {
        let theme = iced::Theme::Oxocarbon;
        Self {
            name: theme.to_string(),
            palette: UiThemePalette::from_iced(theme.seed()),
            exact_icon_colors: false,
        }
    }
}

impl UiThemeConfig {
    pub fn to_iced(&self) -> iced::Theme {
        if self.name == "Custom" {
            iced::Theme::custom("Custom", self.palette.to_iced())
        } else if self.name.eq_ignore_ascii_case("System") {
            resolve_system_theme()
        } else {
            builtin_theme(&self.name).unwrap_or(iced::Theme::Oxocarbon)
        }
    }
}

impl Default for UiThemePalette {
    fn default() -> Self {
        Self::from_iced(iced::Theme::Oxocarbon.seed())
    }
}

impl UiThemePalette {
    pub fn from_iced(palette: iced::theme::palette::Seed) -> Self {
        Self {
            background: color_to_rgb(palette.background),
            text: color_to_rgb(palette.text),
            primary: color_to_rgb(palette.primary),
            success: color_to_rgb(palette.success),
            warning: color_to_rgb(palette.warning),
            danger: color_to_rgb(palette.danger),
        }
    }

    pub fn to_iced(self) -> iced::theme::palette::Seed {
        iced::theme::palette::Seed {
            background: rgb_to_color(self.background),
            text: rgb_to_color(self.text),
            primary: rgb_to_color(self.primary),
            success: rgb_to_color(self.success),
            warning: rgb_to_color(self.warning),
            danger: rgb_to_color(self.danger),
        }
    }

    pub fn hex_values(self) -> [String; 6] {
        [
            rgb_to_hex(self.background),
            rgb_to_hex(self.text),
            rgb_to_hex(self.primary),
            rgb_to_hex(self.success),
            rgb_to_hex(self.warning),
            rgb_to_hex(self.danger),
        ]
    }

    pub fn set_hex(&mut self, index: usize, value: &str) -> bool {
        let Some(rgb) = parse_hex(value) else {
            return false;
        };
        match index {
            0 => self.background = rgb,
            1 => self.text = rgb,
            2 => self.primary = rgb,
            3 => self.success = rgb,
            4 => self.warning = rgb,
            5 => self.danger = rgb,
            _ => return false,
        }
        true
    }
}

impl ModelSpaceMode {
    pub const ALL: [Self; 3] = [Self::MatchTheme, Self::ClassicDark, Self::Custom];

    pub fn label(self) -> &'static str {
        match self {
            Self::MatchTheme => "Match Theme",
            Self::ClassicDark => "Classic CAD Dark",
            Self::Custom => "Custom",
        }
    }
}

impl Default for ModelSpaceThemeConfig {
    fn default() -> Self {
        Self {
            mode: ModelSpaceMode::MatchTheme,
            custom_bg: None,
            custom_paper_bg: None,
            custom_desk_bg: None,
            grid_opacity: 18,
            grid_major_opacity: None,
            grid_axis_opacity: 30,
            selection_area: true,
            selection_opacity: 12,
            selection_window_color: 0,
            selection_crossing_color: 0,
            selection_highlight_color: 0,
            hover_highlight_color: 0,
            trim_highlight_color: 0,
            edge_color: None,
            edge_smooth: 1.0,
            occluded_edges: false,
            compare_added: crate::scene::compare::CompareSettings::default().colors[0],
            compare_removed: crate::scene::compare::CompareSettings::default().colors[1],
            compare_modified: crate::scene::compare::CompareSettings::default().colors[2],
            compare_tolerance: crate::scene::compare::CompareSettings::default().tolerance,
            hatch_dialog_mode: 2,
            selection_highlight_opacity: 100,
            selection_highlight_widen: 0,
            selection_halo_width: 8,
            selection_effect: true,
            selection_preview: 3,
            selection_preview_limit: 20_000,
            preview_filter: 7,
            grip_size: 5,
            grip_color: 0,
            grip_hot: 0,
            grip_hover: 0,
            selection_highlight_rgb: None,
            hover_highlight_rgb: None,
            trim_highlight_rgb: None,
            grip_rgb: None,
            grip_hot_rgb: None,
            grip_hover_rgb: None,
            snap_marker_size: 5,
            viewport_hover_highlight: true,
            viewport_hover_opacity: DEFAULT_VIEWPORT_HOVER_OPACITY,
        }
    }
}

impl ModelSpaceThemeConfig {
    /// The opacity percentage the major grid lines are drawn with.
    pub fn resolve_grid_major_opacity(&self) -> u8 {
        self.grid_major_opacity
            .unwrap_or_else(|| {
                crate::ui::overlay::GridStyle::major_opacity_following(self.grid_opacity)
            })
            .clamp(5, 100)
    }

    /// Resolve active model space canvas background as [f32; 4] based on current theme.
    pub fn resolve_model_bg(&self, theme: &iced::Theme) -> [f32; 4] {
        let rgb = match self.mode {
            ModelSpaceMode::MatchTheme => theme_canvas_background(theme),
            ModelSpaceMode::ClassicDark => CLASSIC_CAD_DARK_BG,
            ModelSpaceMode::Custom => self.custom_bg.unwrap_or(CLASSIC_CAD_DARK_BG),
        };
        [
            rgb[0] as f32 / 255.0,
            rgb[1] as f32 / 255.0,
            rgb[2] as f32 / 255.0,
            1.0,
        ]
    }

    /// Resolve active paper space sheet background as [f32; 4].
    pub fn resolve_paper_bg(&self) -> [f32; 4] {
        let rgb = self.custom_paper_bg.unwrap_or(DEFAULT_PAPER_BG);
        [
            rgb[0] as f32 / 255.0,
            rgb[1] as f32 / 255.0,
            rgb[2] as f32 / 255.0,
            1.0,
        ]
    }

    /// Resolve active paper space desk surround background as [f32; 4].
    pub fn resolve_desk_bg(&self) -> [f32; 4] {
        let rgb = self.custom_desk_bg.unwrap_or(DEFAULT_DESK_BG);
        [
            rgb[0] as f32 / 255.0,
            rgb[1] as f32 / 255.0,
            rgb[2] as f32 / 255.0,
            1.0,
        ]
    }

    /// The rollover (hover) highlight colour: `None` for the default orange.
    pub fn resolve_hover_rgb(&self) -> Option<(u8, u8, u8)> {
        display_rgb(self.hover_highlight_rgb, self.hover_highlight_color).map(|[r, g, b]| (r, g, b))
    }

    /// The removal (TRIM) highlight colour: `None` for the default red.
    pub fn resolve_trim_rgb(&self) -> Option<(u8, u8, u8)> {
        display_rgb(self.trim_highlight_rgb, self.trim_highlight_color).map(|[r, g, b]| (r, g, b))
    }

    /// Resolve active selection highlight overlay color as [f32; 4].
    pub fn resolve_selection_color(&self) -> [f32; 4] {
        let mut color = display_rgb(self.selection_highlight_rgb, self.selection_highlight_color)
            .map_or(
                crate::scene::model::wire_model::WireModel::SELECTED,
                |[r, g, b]| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0],
            );
        color[3] = f32::from(self.selection_highlight_opacity.clamp(10, 100)) / 100.0;
        color
    }
}

/// What a navigation drag does to the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavAction {
    Pan,
    Orbit,
    Zoom,
    /// Turn about the view axis.
    Roll,
}

/// The mouse buttons held down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NavButtons {
    pub left: bool,
    pub middle: bool,
    pub right: bool,
}

/// A display colour set as a true colour `rgb` or an ACI index `aci`: the
/// true colour when there is one, else the index's colour; `None` for index 0
/// (the theme's own colour).
pub fn display_rgb(rgb: Option<[u8; 3]>, aci: u8) -> Option<[u8; 3]> {
    rgb.or_else(|| {
        document::types::aci_table::aci_to_rgb(aci)
            .filter(|_| aci != 0)
            .map(|(r, g, b)| [r, g, b])
    })
}

pub fn color_to_rgb(color: iced::Color) -> [u8; 3] {
    [
        (color.r * 255.0).round() as u8,
        (color.g * 255.0).round() as u8,
        (color.b * 255.0).round() as u8,
    ]
}

pub fn rgb_to_color(rgb: [u8; 3]) -> iced::Color {
    iced::Color::from_rgb8(rgb[0], rgb[1], rgb[2])
}

/// Default VPHIGHLIGHTOPACITY: a soft outline that does not compete with the drawing.
pub const DEFAULT_VIEWPORT_HOVER_OPACITY: u8 = 50;

/// Resolve the `System` color scheme (COLORSCHEME SYSTEM) to a concrete
/// theme: the browser `prefers-color-scheme` media query on the web, the
/// Windows `AppsUseLightTheme` personalization value natively, and the dark
/// default on the remaining native platforms (no cheap OS query there).
/// Read at boot (`apply_config`) and re-read whenever COLORSCHEME SYSTEM
/// runs again — there is no live preference listener by design.
pub fn resolve_system_theme() -> iced::Theme {
    #[cfg(target_arch = "wasm32")]
    {
        let light = web_sys::window().is_some_and(|window| {
            window
                .match_media("(prefers-color-scheme: light)")
                .ok()
                .flatten()
                .is_some_and(|query| query.matches())
        });
        if light {
            iced::Theme::Light
        } else {
            iced::Theme::Dark
        }
    }
    #[cfg(all(not(target_arch = "wasm32"), target_os = "windows"))]
    {
        use windows_sys::Win32::System::Registry::{
            RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD,
        };
        let sub_key: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let value: Vec<u16> = "AppsUseLightTheme"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut data: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        // ERROR_SUCCESS (0) with data 1 means the apps theme is Light; a
        // missing value (older Windows, wiped personalization) is Dark.
        // SAFETY: both names are null-terminated, and `size` is the byte length
        // of the writable `data`; all of them outlive the call.
        let light = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                sub_key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                &mut data as *mut u32 as *mut core::ffi::c_void,
                &mut size,
            ) == 0
                && data == 1
        };
        if light {
            iced::Theme::Light
        } else {
            iced::Theme::Dark
        }
    }
    #[cfg(not(any(target_arch = "wasm32", target_os = "windows")))]
    {
        iced::Theme::Dark
    }
}

pub fn builtin_theme(name: &str) -> Option<iced::Theme> {
    all_themes()
        .into_iter()
        .find(|theme| theme.to_string() == name)
}

pub fn parse_hex(value: &str) -> Option<[u8; 3]> {
    let value = value.trim().strip_prefix('#').unwrap_or(value.trim());
    // Walk pairs of hex digits as chars: the old byte-length guard let a
    // 6-byte multibyte string (`aébé`) through to fixed-offset slices that
    // split a character. Exactly two digits per channel, or it is not a colour.
    let mut bytes = [0u8; 3];
    let mut chars = value.chars();
    for slot in &mut bytes {
        let high = chars.next()?.to_digit(16)?;
        let low = chars.next()?.to_digit(16)?;
        *slot = ((high << 4) | low) as u8;
    }
    if chars.next().is_some() {
        return None;
    }
    Some(bytes)
}

/// Default canvas background for a given theme variant.
pub fn theme_canvas_background(theme: &iced::Theme) -> [u8; 3] {
    match theme {
        iced::Theme::Light => [255, 255, 255],
        iced::Theme::SolarizedLight => [253, 246, 227],
        iced::Theme::GruvboxLight => [251, 241, 199],
        iced::Theme::TokyoNightLight => [225, 226, 231],
        iced::Theme::KanagawaLotus => [242, 236, 222],
        iced::Theme::Dark => [32, 34, 37],
        iced::Theme::Dracula => [40, 42, 54],
        iced::Theme::Nord => [46, 52, 64],
        iced::Theme::SolarizedDark => [0, 43, 54],
        iced::Theme::GruvboxDark => [40, 40, 40],
        iced::Theme::TokyoNight => [26, 27, 38],
        iced::Theme::TokyoNightStorm => [36, 40, 59],
        iced::Theme::KanagawaWave => [31, 31, 40],
        iced::Theme::KanagawaDragon => [24, 26, 28],
        iced::Theme::Moonfly => [8, 18, 24],
        iced::Theme::Nightfly => [1, 22, 39],
        iced::Theme::Oxocarbon => [22, 22, 22],
        iced::Theme::Ferra => [43, 41, 46],
        // The Fusion pair deliberately breaks the "canvas follows chrome"
        // rule: black chrome is paired with a white canvas, so falling
        // through to the palette below would paint model space black and
        // undo the whole point of the theme.
        other => match crate::ui::style::fusion_theme::fusion_canvas(other)
            .or_else(|| crate::ui::style::studio_theme::studio_canvas(other))
        {
            Some(rgb) => rgb,
            None => color_to_rgb(other.palette().background.base.color),
        },
    }
}

/// How a stack is drawn (Stack Properties > Style).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StackStyle {
    /// `x/y` over a horizontal bar.
    #[default]
    Horizontal,
    /// `x#y`, slanted.
    Diagonal,
    /// `x^y`, one over the other with no bar.
    Tolerance,
    /// `x~.y`, lined up on the decimal point.
    Decimal,
}

/// Where a stack sits on its line (Stack Properties > Position): `\A0;`
/// bottom, `\A1;` centre, `\A2;` top.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StackPosition {
    Top,
    #[default]
    Center,
    Bottom,
}

#[cfg(test)]
mod grid_opacity_tests {
    use super::ModelSpaceThemeConfig;

    #[test]
    fn major_lines_follow_the_grid_opacity_until_they_get_their_own() {
        let mut config = ModelSpaceThemeConfig::default();
        assert_eq!(config.resolve_grid_major_opacity(), 27);
        config.grid_opacity = 40;
        assert_eq!(config.resolve_grid_major_opacity(), 60);
        config.grid_opacity = 90;
        assert_eq!(config.resolve_grid_major_opacity(), 100);
        config.grid_major_opacity = Some(12);
        assert_eq!(config.resolve_grid_major_opacity(), 12);
    }

    #[test]
    fn the_opacities_survive_a_save_and_old_settings_load_without_them() {
        let config = ModelSpaceThemeConfig {
            grid_major_opacity: Some(33),
            grid_axis_opacity: 44,
            ..ModelSpaceThemeConfig::default()
        };
        let json = serde_json::to_string(&config).unwrap();
        let back: ModelSpaceThemeConfig = serde_json::from_str(&json).unwrap();
        assert_eq!((back.grid_major_opacity, back.grid_axis_opacity), (Some(33), 44));
        let old: ModelSpaceThemeConfig = serde_json::from_str(r#"{"grid_opacity": 72}"#).unwrap();
        assert_eq!((old.grid_opacity, old.grid_major_opacity), (72, None));
        assert_eq!(old.grid_axis_opacity, ModelSpaceThemeConfig::default().grid_axis_opacity);
    }
}

#[cfg(test)]
mod hover_colour_tests {
    use super::ModelSpaceThemeConfig;

    #[test]
    fn hover_colour_zero_is_the_default_and_an_aci_index_is_its_rgb() {
        let mut config = ModelSpaceThemeConfig::default();
        assert_eq!(config.resolve_hover_rgb(), None);
        config.hover_highlight_color = 1;
        assert_eq!(config.resolve_hover_rgb(), Some((255, 0, 0)));
    }

    #[test]
    fn settings_saved_without_a_hover_colour_load_with_the_default() {
        let config: ModelSpaceThemeConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(config.hover_highlight_color, 0);
    }

    #[test]
    fn a_true_colour_wins_over_the_aci_index() {
        let mut config = ModelSpaceThemeConfig {
            hover_highlight_color: 1,
            hover_highlight_rgb: Some([12, 200, 99]),
            ..ModelSpaceThemeConfig::default()
        };
        assert_eq!(config.resolve_hover_rgb(), Some((12, 200, 99)));
        config.selection_highlight_rgb = Some([1, 2, 3]);
        let c = config.resolve_selection_color();
        assert_eq!(
            [c[0], c[1], c[2]].map(|v| (v * 255.0).round() as u8),
            [1, 2, 3]
        );
        assert_eq!(super::display_rgb(None, 0), None);
        assert_eq!(super::display_rgb(Some([4, 5, 6]), 0), Some([4, 5, 6]));
    }

    #[test]
    fn true_colours_survive_a_save_and_old_settings_load_without_them() {
        let config = ModelSpaceThemeConfig {
            grip_hot_rgb: Some([10, 20, 30]),
            ..ModelSpaceThemeConfig::default()
        };
        let json = serde_json::to_string(&config).unwrap();
        let back: ModelSpaceThemeConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.grip_hot_rgb, Some([10, 20, 30]));
        let old: ModelSpaceThemeConfig = serde_json::from_str(r#"{"grip_hot": 3}"#).unwrap();
        assert_eq!((old.grip_hot, old.grip_hot_rgb), (3, None));
    }
}
