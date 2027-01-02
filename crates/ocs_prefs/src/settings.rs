//! Persisted user preferences — DYN, POLAR (+ increment), OTRACK, and assorted
//! app-level flags (backup, autosave, plugin lists, viewport background). These
//! are UI choices, not drawing data, so they live in the consolidated per-user
//! config ([`crate::config`], the "settings" section) and survive across
//! sessions. Drawing-scoped state (Ortho `$ORTHOMODE`, running OSNAP `$OSMODE`,
//! lineweight display `$LWDISPLAY`, …) belongs to the file, not here.
//!
//! Also home to the `$OSMODE` bit conversions ([`osmode_from_snaps`] /
//! [`snaps_from_osmode`]) that bridge the running-snap set and the drawing header.

use crate::snap::SnapType;
use serde::{Deserialize, Serialize};

pub use crate::scene::auto_constrain::{AutoConstrainSettings, AutoConstraintKind};
pub use crate::modules::annotate::txt2mtxt::Txt2MtxtSettings;
pub use crate::modules::insert::insert_block::BlockInsertOptions;
pub use crate::ui::prefs::{BLOCK_DISPLAY_VARIABLES, BlockEditorPreferences, CursorType, IsoPlane, NavigationStyle, PaletteBlockRef, QUAD_HOVER_DELAY_MAX, QUAD_WIDTH_MAX, QUAD_WIDTH_MIN, RightClickMode, ZOOM_FACTOR_MAX, ZOOM_FACTOR_MIN, ZOOM_FACTOR_SYSVAR_MAX, clamp_zoom_factor, format_snap_angle, zoom_notch_percent, zoom_notch_steps};
pub use crate::ui::prefs::{NavAction, NavButtons};

/// Check Spelling preferences kept with the profile.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpellPrefs {
    /// BCP-47 tag of the main dictionary; empty: the system language.
    pub language: String,
    pub options: crate::ui::window::spell_dialog::SpellOptions,
    /// Words added to the user's dictionary.
    pub custom: Vec<String>,
    /// Custom dictionary files (one word per line).
    pub custom_files: Vec<String>,
    /// The custom dictionary file in use; None: the word list above.
    pub current_custom: Option<usize>,
}

/// The Inspection Dimension window's last values, offered the next time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DimInspectSettings {
    /// 0 round, 1 angular, 2 no frame.
    pub shape: u8,
    pub label_on: bool,
    pub label: String,
    pub rate_on: bool,
    pub rate: String,
}

impl Default for DimInspectSettings {
    fn default() -> Self {
        Self {
            shape: 0,
            label_on: false,
            label: String::new(),
            rate_on: true,
            rate: "100%".to_string(),
        }
    }
}

/// Where the classic pull-down menus show; it lives with the menu bar.
pub use crate::ui::menu_bar::MenuBarPosition;

/// SHORTCUTMENUDURATION bounds: below 100 ms every click reads as a hold,
/// above 1000 ms the menu becomes unreachable in practice.
pub fn clamp_right_click_hold_ms(v: i32) -> i32 {
    v.clamp(100, 1000)
}

/// Hold a QUADWIDTH inside the range the quad lays out, wherever it arrives
/// from — the Options field, `SETVAR QUADWIDTH`, or a configuration file
/// written by hand or by an older build.
pub fn clamp_quad_width(v: u8) -> u8 {
    v.clamp(QUAD_WIDTH_MIN, QUAD_WIDTH_MAX)
}

pub fn clamp_quad_hover_delay_ms(v: u64) -> u64 {
    v.min(QUAD_HOVER_DELAY_MAX)
}

/// In-code default when the `quad_width` key is absent (serde's bare
/// `default` would fall back to `u8::default()` = 0, off the domain).
fn default_quad_width() -> u8 {
    clamp_quad_width(6)
}

/// In-code default when the `quad_hover_delay_ms` key is absent.
fn default_quad_hover_delay_ms() -> u64 {
    300
}

/// Tolerant load for a hand-edited `quad_width` (`serde(deserialize_with)`):
/// any JSON number parses as `i64` and clamps into QUADWIDTH's domain
/// instead of failing the whole settings parse — which would reset every
/// other preference with it. A value that is not a number at all still
/// errors, exactly like the neighbouring strict fields.
fn deserialize_quad_width<'de, D>(deserializer: D) -> Result<u8, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = i64::deserialize(deserializer)?;
    let saturated = raw.clamp(0, i64::from(u8::MAX)) as u8;
    Ok(clamp_quad_width(saturated))
}

/// Tolerant load for a hand-edited `quad_hover_delay_ms`: any JSON number
/// parses as `i64` (a negative one latches to 0 = immediate) and clamps into
/// the dwell domain instead of failing the whole settings parse. A value
/// that is not a number at all still errors, like the neighbouring fields.
fn deserialize_quad_hover_delay_ms<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = i64::deserialize(deserializer)?;
    Ok(clamp_quad_hover_delay_ms(raw.max(0) as u64))
}

/// Interface scale in percent, kept to the range the Options list offers.
pub fn clamp_ui_scale(percent: u16) -> u16 {
    percent.clamp(75, 200)
}

/// Canonical order of the user-toggleable object-snap modes. Drives the
/// deterministic order when decoding the `$OSMODE` bitmask (see
/// [`snaps_from_osmode`]).
const SNAP_ORDER: &[SnapType] = &[
    SnapType::Endpoint,
    SnapType::Midpoint,
    SnapType::Center,
    SnapType::GeometricCenter,
    SnapType::Node,
    SnapType::Quadrant,
    SnapType::Intersection,
    SnapType::Extension,
    SnapType::Insertion,
    SnapType::Perpendicular,
    SnapType::Tangent,
    SnapType::Nearest,
    SnapType::ApparentIntersection,
    SnapType::Parallel,
    // Grid snap (SNAPMODE) is a per-drawing view setting stored on the VPort,
    // not a global OSNAP preference, so it is deliberately excluded from the
    // persisted set. (#121)
];

/// `$OSMODE` bit for each running object-snap mode.
/// `None` for OCS-only snaps (Grid, ObjectPick) and the 3D solid snaps
/// (Vertex, EdgeMidpoint, FaceCenter, Knot, FacePerpendicular, NearestFace,
/// CloudNode), which live in the separate 3D set and have no standard bit.
fn snap_bit(s: SnapType) -> Option<i32> {
    Some(match s {
        SnapType::Endpoint => 1,
        SnapType::Midpoint => 2,
        SnapType::Center => 4,
        SnapType::Node => 8,
        SnapType::GeometricCenter => 1024,
        SnapType::Quadrant => 16,
        SnapType::Intersection => 32,
        SnapType::Insertion => 64,
        SnapType::Perpendicular => 128,
        SnapType::Tangent => 256,
        SnapType::Nearest => 512,
        SnapType::ApparentIntersection => 2048,
        SnapType::Extension => 4096,
        SnapType::Parallel => 8192,
        SnapType::Grid
        | SnapType::ObjectPick
        | SnapType::Vertex
        | SnapType::EdgeMidpoint
        | SnapType::FaceCenter
        | SnapType::Knot
        | SnapType::FacePerpendicular
        | SnapType::NearestFace
        | SnapType::CloudNode => return None,
    })
}

/// Bit 14 of `$OSMODE` — object snap turned off (master suppress).
const OSMODE_SUPPRESS: i32 = 16384;

/// Encode the running-snap set + master toggle into an `$OSMODE` bitmask for the
/// drawing header. OCS-only snaps (Grid, ObjectPick) have no bit and are
/// dropped. A cleared master toggle sets the suppress bit.
pub fn osmode_from_snaps<'a>(
    enabled: impl IntoIterator<Item = &'a SnapType>,
    snap_enabled: bool,
) -> i32 {
    let mut bits = 0;
    for t in enabled {
        if let Some(b) = snap_bit(*t) {
            bits |= b;
        }
    }
    if !snap_enabled {
        bits |= OSMODE_SUPPRESS;
    }
    bits
}

/// Decode an `$OSMODE` bitmask into `(running-snap set, master enabled)`. Only
/// the standard mappable modes are produced; the suppress bit maps (inverted) to
/// the master toggle.
pub fn snaps_from_osmode(osmode: i32) -> (Vec<SnapType>, bool) {
    let modes = SNAP_ORDER
        .iter()
        .copied()
        .filter(|t| snap_bit(*t).is_some_and(|b| osmode & b != 0))
        .collect();
    (modes, osmode & OSMODE_SUPPRESS == 0)
}

/// The bit of each 3D object snap mode; bit 1 is the master toggle switched off.
const SNAP_BITS_3D: [(SnapType, i32); 7] = [
    (SnapType::Vertex, 2),
    (SnapType::EdgeMidpoint, 4),
    (SnapType::FaceCenter, 8),
    (SnapType::Knot, 16),
    (SnapType::FacePerpendicular, 32),
    (SnapType::NearestFace, 64),
    (SnapType::CloudNode, 128),
];

/// [`osmode_from_snaps`] for the 3D object snaps.
pub fn osmode3d_from_snaps(running: impl Fn(SnapType) -> bool, snap_enabled: bool) -> i32 {
    let modes = SNAP_BITS_3D.iter().filter(|(mode, _)| running(*mode));
    modes.fold(i32::from(!snap_enabled), |bits, (_, bit)| bits | bit)
}

/// [`snaps_from_osmode`] for the 3D object snaps.
pub fn snaps_from_osmode3d(osmode: i32) -> (Vec<SnapType>, bool) {
    let modes = SNAP_BITS_3D.iter().filter(|(_, bit)| osmode & bit != 0);
    (modes.map(|(mode, _)| *mode).collect(), osmode & 1 == 0)
}

fn deserialize_link_display<'de, D>(
    deserializer: D,
) -> Result<crate::ui::node_graph::LinkDisplay, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use crate::ui::node_graph::LinkDisplay;
    use serde::Deserialize;
    let name = String::deserialize(deserializer).unwrap_or_default();
    Ok(match name.as_str() {
        "labels" => LinkDisplay::Labels,
        "selection" => LinkDisplay::Selection,
        _ => LinkDisplay::Wires,
    })
}

/// A folder list, or the one folder (or `null`) older settings files hold.
fn deserialize_folders<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Folders {
        Many(Vec<String>),
        One(Option<String>),
    }
    Ok(match Folders::deserialize(deserializer)? {
        Folders::Many(folders) => folders,
        Folders::One(folder) => folder.into_iter().collect(),
    })
}

/// LINETYPE3DPLINE, or the on/off older settings files hold.
fn deserialize_linetype_3d_pline<'de, D>(deserializer: D) -> Result<u8, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Mode {
        Value(u8),
        On(bool),
    }
    Ok(match Mode::deserialize(deserializer)? {
        Mode::Value(value) => value.min(2),
        Mode::On(on) => u8::from(on),
    })
}

fn deserialize_options_tab<'de, D>(
    deserializer: D,
) -> Result<crate::ui::window::options::OptionsTab, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use crate::ui::window::options::OptionsTab;
    use serde::Deserialize;
    let name = String::deserialize(deserializer).unwrap_or_default();
    Ok(match name.as_str() {
        "files" => OptionsTab::Files,
        "open-and-save" => OptionsTab::OpenAndSave,
        "display" => OptionsTab::Display,
        "drafting" => OptionsTab::Drafting,
        "modeling" => OptionsTab::Modeling,
        "selection" => OptionsTab::Selection,
        "user-preferences" => OptionsTab::UserPreferences,
        "graphics" => OptionsTab::Graphics,
        _ => OptionsTab::General,
    })
}

/// GRIPOBJLIMIT default: past this many selected objects, no grips are drawn.
pub const DEFAULT_GRIP_OBJECT_LIMIT: i32 = 100;

/// GRIPVERTLIMIT default: cap on TOTAL selection grips across all selected
/// objects. `grip_object_limit` gates object count, but one dense polyline
/// can emit ~2 grips/vertex past it — this caps the vertex blowup. Mid-segment
/// grips are dropped first; vertex grips are kept.
///
/// `pub` so the `cargo bench` harness (external crate) measures the real
/// constant alongside the application's `apply_grip_budget` as `ui_grip_budget`.
pub const MAX_SELECTED_GRIPS: usize = 4096;

/// A workspace as WSSAVE kept it in the settings.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedWorkspace {
    pub name: String,
    /// The Toolbar layout (Classic): the ribbon was closed.
    pub toolbar: bool,
    /// The ribbon tabs hidden, by module.
    pub hidden_tabs: std::collections::BTreeSet<String>,
    /// The ribbon panels hidden, by panel key.
    pub hidden_panels: std::collections::BTreeSet<String>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UserSettings {
    pub block_editor: BlockEditorPreferences,
    pub spacemouse: crate::input::spacemouse::Preferences,
    pub dyn_input: bool,
    pub dyn_mode: i16,
    pub dyn_pointer_cartesian: bool,
    pub dyn_pointer_absolute: bool,
    pub dyn_pointer_on_type: bool,
    /// DYNDIGRIP: the dimensions a hot grip shows, one bit each (1 resulting
    /// length, 2 length change, 4 angle, 8 angle change, 16 arc radius).
    pub dyn_grip_dimensions: u8,
    /// DYNDIVIS: how many of them show at once (0 one, 1 two, 2 all).
    pub dyn_grip_visible: u8,
    /// DYNPROMPT: command prompts and typed input at the crosshairs.
    pub dyn_prompt: bool,
    pub polar: bool,
    pub polar_increment_deg: f32,
    /// Polar angles are measured from the last segment drawn, not from the
    /// UCS X axis (POLARMODE 1).
    pub polar_relative: bool,
    pub zoom_wheel_reversed: bool,
    /// Drawings open with the 2D lock (PLANLOCK) on: the model view stays on
    /// the drafting plane. Each drawing then has its own state.
    pub plan_lock: bool,
    /// MBUTTONPAN: the middle button pans (on) or a middle click opens the
    /// snap override menu at the cursor (off).
    pub mbutton_pan: bool,
    pub navigation_style: NavigationStyle,
    /// UCSDETECT: a command's first point on a planar solid face sets the
    /// UCS to that face until the command ends.
    pub dynamic_ucs: bool,
    /// Scrolling pans and Ctrl+scroll (a touchpad pinch) zooms, for a
    /// touchpad that reports two-finger drags as wheel scrolls.
    pub touchpad_pan: bool,
    /// The numeric keypad's decimal key always types a decimal point; off,
    /// it types the layout's character (a comma then separates coordinates).
    pub keypad_decimal_point: bool,
    /// Options > User Preferences > Typed numbers: how a typed length or
    /// angle is read (unit names in a drawing with no unit, the feet and inch
    /// marks, the dash, the decimal comma, a leading `=`, unit checks, the
    /// angle unit of trigonometry).
    pub typed_numbers: crate::entities::entry::EntryConventions,
    /// Interface scale in percent, on top of the display's own scale.
    pub ui_scale_percent: u16,
    pub zoom_factor: i32,
    /// CURSORSIZE: normalized crosshair reach; 5 retains the original 60 px arms.
    pub cursor_size: i32,
    /// PICKBOX: the pick box half-size in screen pixels. Stored under a
    /// new name: the old key held a scaled value (3 drew 8 pixels).
    #[serde(rename = "pickbox")]
    pub pick_box: i32,
    /// APERTURE: object-snap capture radius in screen pixels.
    pub aperture: f32,
    /// The Magnet of AUTOSNAP (bit 4): while an object snap marker shows,
    /// the crosshairs are drawn on the snap point, not at the pointer.
    pub autosnap_magnet: bool,
    /// HPASSOC: new hatches follow their boundary objects.
    pub hatch_associative: bool,
    /// XREFNOTIFY: 0 never says an attached reference changed on disk; 1
    /// and 2 say it on the command line once per change.
    pub xref_notify: u8,
    /// XNOTIFYTIME: minutes between the checks for changed references.
    pub xref_notify_minutes: u32,
    /// HPGAPTOL: largest boundary gap HATCH/BOUNDARY picks treat as closed.
    pub hatch_gap_tolerance: f64,
    /// HATCH starts with the boundary method used last (0 pick internal
    /// point, 1 select objects, 2 draw).
    pub hatch_start_method: u8,
    /// HATCH's draw mode is Path (else Area).
    pub hatch_draw_path: bool,
    /// HATCH's Path width.
    pub hatch_path_width: f64,
    /// HATCH's Path alignment (0 center, 1 inside, 2 outside).
    pub hatch_path_alignment: u8,
    /// "Do not show this message again" on the hatch boundary warning.
    pub hatch_boundary_warning_off: bool,
    /// MENUBAR: the classic pull-down menus show above the ribbon. Kept
    /// in the workspace now: read from older settings once, to move it
    /// there, and no longer written.
    #[serde(skip_serializing)]
    pub show_menu_bar: bool,
    /// Where the pull-down menus show while MENUBAR is 1.
    pub menu_bar_position: MenuBarPosition,
    /// STATUSBAR 0 hid the status bar along the bottom of the window.
    pub status_bar_hidden: bool,
    /// RIBBONCLOSE hid the ribbon; RIBBON brings it back. Kept in the
    /// workspace now: read from older settings once, no longer written.
    #[serde(skip_serializing)]
    pub ribbon_closed: bool,
    /// The toolbars each workspace shows and where, by workspace name, as
    /// they are this session. A workspace with no entry is seeded from the
    /// customization file, which keeps them (WSAUTOSAVE).
    #[serde(skip)]
    pub toolbar_layouts: std::collections::BTreeMap<String, crate::ui::toolbars::ToolbarLayout>,
    /// The workspace layout (menu bar, ribbon, toolbars, palettes) is kept
    /// in the customization file only. A settings file from before has
    /// none of this: its layout moves into the current workspace once.
    #[serde(default)]
    pub layout_in_cui: bool,
    /// WSCURRENT: the current workspace of the customization file. Empty:
    /// All Tools, or Classic while the ribbon is closed (older
    /// settings).
    pub workspace: String,
    /// The last switch between the Ribbon and the Toolbar layout: the
    /// workspace left and the one it went to, to come back to the first.
    pub workspace_switched: Option<(String, String)>,
    /// The workspaces WSSAVE kept here before they had a place in the
    /// customization file: read once, to move them there. Written only as
    /// long as they have not moved.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub saved_workspaces: Vec<SavedWorkspace>,
    /// The tool each flyout shows on its face (the last one picked), by
    /// flyout id.
    pub flyout_last: std::collections::BTreeMap<String, String>,
    /// TOOLBUTTONSIZE per workspace (0 small, 1 large, 2 extra large) this
    /// session; a workspace with no entry takes the customization file's
    /// size. Kept in the workspace.
    #[serde(skip)]
    pub toolbar_button_sizes: std::collections::BTreeMap<String, u8>,
    /// LOCKUI: bit 1 locks docked toolbars, bit 4 floating ones (2 and 8,
    /// the palettes, are kept as set); a negative value suspends the lock.
    pub lockui: i16,
    /// The page the Customize window showed last (`Node::key`): it opens
    /// there again.
    pub cui_page: String,
    /// WSAUTOSAVE: switching to another workspace first keeps how the
    /// panels, menu bar and ribbon are now in the one left.
    pub ws_autosave: bool,
    /// COMMANDLINEHIDE (Ctrl+9) hid the command line; COMMANDLINE shows it.
    pub command_line_hidden: bool,
    /// The Layer Manager's column order; a hidden column is led by `-`.
    pub layer_columns: Vec<String>,
    /// The ribbon's layer list shows the layers of the Layer manager's
    /// chosen tree node only (#2610 LM-25).
    pub ribbon_layers_follow_filter: bool,
    /// Of older settings, until it moved into the customization file: a
    /// double-click on a block started REFEDIT instead of BEDIT.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub double_click_block_refedit: Option<bool>,
    /// As `double_click_block_refedit`: one on a block with attributes
    /// opened the attribute editor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub double_click_block_attedit: Option<bool>,
    /// The author name on review note entries; empty means the computer's
    /// user name.
    pub review_note_name: String,
    /// Resolved review notes neither draw nor pick.
    pub hide_resolved_review_notes: bool,
    /// What a right-click in the drawing area does (SHORTCUTMENU).
    pub right_click_mode: RightClickMode,
    /// Hold duration that turns a time-sensitive right-click into the menu,
    /// in milliseconds (SHORTCUTMENUDURATION, 100..=1000).
    pub right_click_hold_ms: i32,
    /// The right-click menu's submenus open beside it, as in other
    /// programs' menus, instead of inside it under their row.
    pub context_submenus_beside: bool,
    /// How long after a key the command line waits before it lists the
    /// matching commands, in milliseconds (INPUTSEARCHDELAY, 100..=10000).
    pub input_search_delay_ms: u64,
    /// Whether typing at the command line lists the matching commands and
    /// drawing names (AUTOCOMPLETEMODE). Off, a typed name or alias runs as
    /// typed; a running command's own suggestions still show.
    pub autocomplete: bool,
    /// Whether the command line's suggestion list shows each command's
    /// one-line description beside its name (CMDDESCRIPTIONS). Off, the
    /// list shows the names only.
    pub command_descriptions: bool,
    /// The kinds of matches the suggestion list leaves out, a bit each (the
    /// commands 1, then the groups in the list's order). 0 shows them all.
    pub suggestion_kinds_hidden: u16,
    /// Whether the command line follows the active tab into detached drawing
    /// windows and hides from the main window while a detached tab is active.
    pub command_line_follow_active_tab: bool,
    /// With dynamic prompts on, the matches for a typed command are listed at
    /// the command line while it shows, not at the cursor.
    #[serde(default)]
    pub suggestions_at_command_line: bool,
    /// Whether the Quad cursor menu exists at all (F12, the status-bar QUAD
    /// field, `SETVAR QUAD`). Off by default: with a target present the quad
    /// takes over the right-click, so existing users keep their habit until
    /// they opt in.
    pub quad: bool,
    /// QUADDISPLAY bit: hovering an entity offers its default command quad.
    pub quad_on_hover: bool,
    /// QUADDISPLAY bit: a selection set offers its common commands on the
    /// quad.
    pub quad_on_select: bool,
    /// QUADDISPLAY bit: a right-click without a target opens the No Selection
    /// quad (recently used commands + creation groups) instead of the legacy
    /// shortcut menu.
    pub quad_on_right_click: bool,
    /// QUADDISPLAY bit: the selection takes precedence — hovering keeps
    /// offering the quad only when nothing is selected.
    pub quad_suppress_hover_when_selection: bool,
    /// QUADWIDTH: columns the expanded quad lays out (2..=12, default 6).
    /// The reader is the tolerant one above: a hand-written out-of-range
    /// number loads clamped instead of failing the whole config parse.
    #[serde(
        default = "default_quad_width",
        deserialize_with = "deserialize_quad_width"
    )]
    pub quad_width: u8,
    /// QUADCOMMANDLAUNCH: a right-click over an entity without entering the
    /// quad launches the entity's default command directly.
    pub quad_command_launch: bool,
    /// How long the cursor must rest on an entity before the hover quad
    /// appears, in milliseconds (0..=2000; 0 = immediately). The reader is
    /// the tolerant one above: a negative or oversized hand-written number
    /// loads clamped instead of failing the whole config parse.
    #[serde(
        default = "default_quad_hover_delay_ms",
        deserialize_with = "deserialize_quad_hover_delay_ms"
    )]
    pub quad_hover_delay_ms: u64,
    /// GRIPOBJLIMIT: past this many selected objects, no grips are drawn at
    /// all. 0 means no limit. The drawing header carries no slot for it.
    pub grip_object_limit: i32,
    /// IMAGEFRAME of the profile: used by new drawings and by drawings that
    /// carry no image variables of their own.
    pub image_frame: i16,
    /// The Attribute Definition dialog's "Specify on-screen" choice.
    pub attdef_on_screen: bool,
    /// Insert Table / -TABLE column and row settings and insertion behaviour.
    pub table_insert: crate::modules::annotate::table_cmd::TableDefaults,
    /// Block Definition dialog: base point "Specify On-screen".
    pub block_base_on_screen: bool,
    /// Block Definition dialog: objects "Specify On-screen".
    pub block_objects_on_screen: bool,
    /// Block Definition dialog / -BLOCK object conversion (0 Retain,
    /// 1 Convert, 2 Delete).
    pub block_object_mode: u8,
    /// Block Definition dialog: "Allow exploding".
    pub block_allow_exploding: bool,
    /// Block Definition dialog: open the new block in the block editor.
    pub block_open_in_editor: bool,
    /// Write Block dialog / -WBLOCK object conversion (0 Retain, 1 Convert,
    /// 2 Delete).
    pub wblock_object_mode: u8,
    /// FIELDDISPLAY: fields show on a gray background.
    pub field_display: bool,
    /// The annotation scale is asked for before a session's first annotative
    /// text ("Don't ask again" turns it off).
    pub annotation_scale_prompt: bool,
    /// Create Cropped Surface: the drawing the last surface went to (0 a
    /// new drawing, 1 an open drawing, 2 an existing drawing; measured:
    /// kept between sessions).
    pub crop_surface_target: u8,
    /// The Traverse Editor's and Traverse Adjustment's settings.
    pub traverse: crate::modules::civil::traverse::Prefs,
    /// HYPERLINKOPTIONS: the hyperlink cursor, tooltip and shortcut menu.
    pub hyperlink_options: bool,
    /// XDWGFADECTL: how much referenced drawings fade (-90..=90; negative is off).
    pub xref_fade: i32,
    /// LAYLOCKFADECTL: how much objects on locked layers fade (-90..=90;
    /// negative is off).
    pub layer_lock_fade: i32,
    /// BINDTYPE: how XREF Bind names the reference's symbols (0 Bind:
    /// `ref$0$name`, 1 Insert: `name`, the host's own taking precedence).
    pub bind_type: u8,
    /// FILEDIA: file dialogs of commands that have a command-line form.
    pub file_dia: bool,
    /// OLEHIDE: which OLE objects show (0 all, 1 paper space, 2 model space, 3 none).
    pub ole_hide: i16,
    /// LINETYPE3DPLINE: 3D polylines stay continuous (0, the default), draw
    /// their linetype (1), or draw it running on through every vertex (2).
    #[serde(deserialize_with = "deserialize_linetype_3d_pline")]
    pub linetype_3d_pline: u8,
    /// LWDEFAULT: the width of the Default lineweight, in hundredths of a
    /// millimetre.
    pub default_lineweight: i16,
    /// REBUILD2DCV: the number of control vertices CVREBUILD offers for a
    /// spline.
    pub rebuild_2d_cv: i16,
    /// REBUILD2DDEGREE: the degree CVREBUILD offers for a spline.
    pub rebuild_2d_degree: i16,
    /// REBUILD2DOPTION: CVREBUILD deletes the original spline (1) or keeps
    /// it (0).
    pub rebuild_2d_option: i16,
    /// OLEQUALITY: the plot quality of new OLE objects (3 automatic).
    pub ole_quality: i16,
    /// MTEXTTOOLBAR: the in-place text editor's floating toolbar (0 never,
    /// 1 always, 2 while the ribbon's Text Editor tab is not on show).
    pub mtext_toolbar: i16,
    /// The in-place text editor's own settings (lists, AutoStack, spell
    /// checking, display).
    pub mtext_editor: crate::mtext_editor::MTextEditorPrefs,
    /// GROUPDISPLAYMODE: a picked group shows member grips (0), a centre
    /// grip (1) or a centre grip and a box (2).
    pub group_display_mode: i16,
    /// SELECTIONANNODISPLAY: a selected annotative object shows its other
    /// scale representations dimmed (1) or not (0).
    pub selection_anno_display: i16,
    /// ANNOMONITOR: the annotation monitor (-2 to 2).
    pub anno_monitor: i16,
    /// VPAREAS: the Model tab outlines the area of each layout viewport.
    pub viewport_areas: bool,
    /// LOGFILEMODE: the command line is also written to a log file.
    pub log_file_mode: bool,
    /// LOGFILEPATH: the folder log files go to; empty for the default.
    pub log_file_path: String,
    /// SAVEFILEPATH: the folder recovery copies (`.sv$`) go to; empty for
    /// the default.
    pub save_file_path: String,
    /// OFFSETGAPTYPE: how a polyline offset outward closes its corners
    /// (0 extend, 1 fillet, 2 chamfer).
    pub offset_gap_type: u8,
    /// TRIMEXTENDMODE: TRIM and EXTEND start in Quick mode (else Standard).
    pub trim_extend_quick: bool,
    /// MATCHMODE: the properties MATCHPROP transfers, one bit each.
    pub match_mode: u32,
    /// MEASUREGEOM starts in quick measure (its Mode option).
    pub measuregeom_quick: bool,
    /// REVCLOUDCREATEMODE: the type REVCLOUD starts with (0 Freehand, 1 Rectangular, 2 Polygonal).
    pub revcloud_create_mode: u8,
    /// REVCLOUDARCVARIANCE: cloud chords of random length.
    pub revcloud_arc_variance: bool,
    /// REVCLOUDGRIPS: clouds show the grips of their path.
    pub revcloud_grips: bool,
    /// Fonts and plot styles kept in a chosen folder (`None`: the default).
    pub fonts_folder: Option<String>,
    pub plot_styles_folder: Option<String>,
    /// The user's support files folders (patterns, linetypes, fonts),
    /// searched in this order. Reads the single `support_folder` of older
    /// settings files too.
    #[serde(alias = "support_folder", deserialize_with = "deserialize_folders")]
    pub support_folders: Vec<String>,
    /// MOVEBAK: the folder `.bak` files are written to (`None`: beside the
    /// drawing).
    pub backup_folder: Option<String>,
    /// PROCESSLINEWORK: the code table file last used (`None`: the example
    /// table that ships with the application).
    pub linework_table: Option<String>,
    /// PROCESSLINEWORK: what the lines are written as, last chosen
    /// (`POLYLINES`, `FIGURES` or `FEATURELINES`; `None`: 3D polylines).
    pub linework_output: Option<String>,
    /// CONFORMSURFACE: the last depth below the design (drawing units)
    /// and tolerances above and below it (millimetres).
    pub conform_depth: f64,
    pub conform_above_mm: f64,
    pub conform_below_mm: f64,
    /// CONFORMSTRING: the last depth below the design string and gap
    /// between runs (drawing units), and tolerances in, out, above and
    /// below (millimetres).
    pub conform_string_depth: f64,
    pub conform_string_gap: f64,
    pub conform_in_mm: f64,
    pub conform_out_mm: f64,
    pub conform_string_above_mm: f64,
    pub conform_string_below_mm: f64,
    /// CONFORMDRAINAGE: the last tolerances in plan, above and below
    /// (millimetres) and grade (%), height of the shots above the invert
    /// and search distance (drawing units), and the pits' tolerances in
    /// plan and level (millimetres).
    pub conform_drainage_plan_mm: f64,
    pub conform_drainage_above_mm: f64,
    pub conform_drainage_below_mm: f64,
    pub conform_drainage_grade: f64,
    pub conform_drainage_height: f64,
    pub conform_drainage_search: f64,
    pub conform_pit_plan_mm: f64,
    pub conform_pit_level_mm: f64,
    /// MCEXPORT: the DXF "with string names", the name tag the names go
    /// under (as the field controllers expect it) and the surfaces'
    /// triangles in the DXF, as last chosen.
    pub mc_string_names: bool,
    pub mc_name_tag: String,
    pub mc_faces: bool,
    /// CONFORMPOINT: the last pairing (`NEAREST`, `DESC`, `DESCNEAREST`),
    /// search distance (drawing units, 0 for no limit), whether nearest is
    /// measured in 3D, plan check (`RADIAL`, `EN`,
    /// `CHOFF`), plan tolerance, whether the level is checked, and the level
    /// tolerances above and below (millimetres).
    pub conform_point_pair: String,
    pub conform_point_search: f64,
    pub conform_point_3d: bool,
    pub conform_point_check: String,
    pub conform_point_plan_mm: f64,
    pub conform_point_level: bool,
    pub conform_point_above_mm: f64,
    pub conform_point_below_mm: f64,
    /// The file type ATTACH's picker was last left on (1-based).
    pub attach_filter: u32,
    /// SURFACEASSOCIATIVITY: new surfaces stay associative to their sources.
    pub surface_associativity: bool,
    /// UCSORTHO: an orthographic view preset also sets its orthographic UCS.
    pub ucs_ortho: bool,
    /// UCSVIEW: a saved named view keeps the current UCS.
    pub ucs_view: bool,
    /// LAYOUTCREATEVIEWPORT: a layout opened for the first time gets a
    /// viewport.
    pub layout_create_viewport: bool,
    /// PICKLOCKED: objects on a locked layer can be selected.
    pub pick_locked: bool,
    /// PDFSHXTEXT's recognition settings (fonts, threshold, PDFSHXLAYER,
    /// PDFSHXBESTFONT, PDFSHXTEXTSETTINGS).
    pub pdf_shx_text: crate::modules::insert::pdf_shx_text::ShxTextSettings,
    /// DGNIMPORTMODE and the DGN Import window's last choices.
    pub dgn_import: crate::modules::insert::dgn_import::DgnImportSettings,
    /// Nested-copy symbol handling: false inserts, true binds.
    pub ncopy_bind: bool,
    /// LAYOFF closes each picked object's layer immediately when enabled.
    pub layoff_instant: bool,
    /// What a click on a part of a block or an external reference means for
    /// LAYFRZ, LAYLCK and LAYOFF: 0 the layer that shows the part, 1 that
    /// only in an external reference and else the block's, 2 the reference's.
    #[serde(default)]
    pub layer_pick_nesting: u8,
    /// LAYFRZ in a viewport of a layout freezes in the whole drawing, not in
    /// that viewport only.
    #[serde(default)]
    pub layfrz_all_viewports: bool,
    /// LAYOFF in a viewport of a layout hides the layer in that viewport only.
    #[serde(default)]
    pub layoff_current_viewport: bool,
    /// How the node graph shows links (wires, labels, or labels with the
    /// selected node's wires); unknown names fall back to wires.
    #[serde(default, deserialize_with = "deserialize_link_display")]
    pub node_graph_links: crate::ui::node_graph::LinkDisplay,
    /// Last Options page; unknown saved names fall back without rejecting the config.
    #[serde(default, deserialize_with = "deserialize_options_tab")]
    pub options_tab: crate::ui::window::options::OptionsTab,
    /// Show the navigation cube (NAVVCUBE).
    pub show_viewcube: bool,
    /// NAVVCUBEOPACITY: the cube's opacity in percent while inactive.
    pub navvcube_opacity: u8,
    /// NAVVCUBEORIENT: the cube turns with the current UCS; off, its faces keep
    /// to the world directions.
    pub viewcube_follows_ucs: bool,
    /// Show the UCS icon (UCSICON).
    pub show_ucs_icon: bool,
    /// Show the viewport controls in the drawing's corner (VPCONTROL).
    pub show_viewport_controls: bool,
    /// Draw the UCS icon at the origin rather than in the corner
    /// (UCSICON ORigin / NOorigin).
    pub ucs_icon_at_origin: bool,
    /// SELECTIONMODES: the parts of objects a Ctrl+click picks (a sum of 1
    /// edges, 2 faces, 4 closed areas, 8 vertices).
    pub selection_modes: u8,
    /// Selection cycling: a click where objects overlap opens a picker.
    pub selection_cycling: bool,
    pub selection_cycling_mode: Option<i16>,
    /// OSNAPZ: object snaps take the current elevation instead of the
    /// snapped object's Z.
    pub osnap_z: bool,
    /// OSNAPZ 2: the same, but only while the view looks straight down on
    /// the current UCS; a tilted view keeps the snapped object's Z.
    pub osnap_z_in_plan: bool,
    /// OSOPTIONS, a sum of bits: 1 keeps object snaps off the strokes of
    /// hatch patterns. 2 and 4 are kept only.
    pub os_options: i16,
    /// PROJMODE: the plane TRIM and EXTEND work in (0 and 1 the current
    /// UCS, 2 the view).
    pub proj_mode: i16,
    /// SELECTSIMILARMODE: the properties besides the type that Select
    /// Similar matches (1 colour, 2 layer, 4 linetype, 8 linetype scale,
    /// 16 lineweight, 32 plot style, 64 object style, 128 name).
    pub select_similar_mode: u16,
    /// CURSORTYPE: crosshair or the platform pointer over the drawing.
    pub cursor_type: CursorType,
    /// Explicit crosshair RGB. `None` keeps automatic background contrast.
    pub crosshair_color: Option<[u8; 3]>,
    /// Explicit object-snap marker RGB. `None` keeps the automatic colour.
    pub snap_marker_color: Option<[u8; 3]>,
    /// Explicit command-line text RGB. `None` keeps the theme's.
    pub command_text_color: Option<[u8; 3]>,
    /// Model-space lineweight preview scale as a percentage.
    pub lineweight_display_scale: i32,
    /// LINESMOOTHING: lines drawn with soft edges; off draws them with sharp
    /// pixels, a thin line exactly one pixel wide.
    pub line_smoothing: bool,
    /// Show lineweights in every drawing, whatever its own `$LWDISPLAY`
    /// says. Off leaves it to each drawing (#4932).
    #[serde(default)]
    pub lineweights_always: bool,
    /// Isometric drafting changes the grid and crosshair to the active axis
    /// pair. Session-only: a persisted On turned every drawing's crosshair
    /// into the isoplane pair (one vertical, one diagonal line) on every
    /// launch, with no visible control to switch it back off. Turn it on for
    /// a session with ISODRAFT; ISOPLANE keeps its persisted value.
    #[serde(skip)]
    pub isometric_drafting: bool,
    pub iso_plane: IsoPlane,
    /// SNAPANG in degrees, applied in the active UCS plane.
    pub snap_angle_deg: f32,
    pub otrack: bool,
    // Ortho ($ORTHOMODE) and the running OSNAP set ($OSMODE) are per-drawing —
    // stored in the document header, not here (they used to be persisted app-
    // globally, which duplicated the file's own state).
    /// Whether the one-time "make Open CAD Studio the default for .dwg/.dxf?"
    /// prompt has already been shown. Set once the user answers (either way),
    /// so we never nag again on subsequent launches.
    pub default_assoc_prompted: bool,
    /// Offer to download missing `.shx` fonts from the community repository
    /// when a drawing opens (see `crate::io::font_repo`).
    #[serde(default = "default_check_missing_fonts")]
    pub check_missing_fonts: bool,
    /// Servers that drawings may use without a question: `\\\\name` for a file
    /// server, the host name for a web server (see `crate::servers`).
    #[serde(default)]
    pub trusted_servers: Vec<String>,
    /// Drawings may use every server without a question.
    #[serde(default)]
    pub allow_all_servers: bool,
    /// Look for a newer release each time the program starts (#4739); off,
    /// Help › Check for Updates still asks on demand.
    #[serde(default = "default_true")]
    pub check_updates_at_startup: bool,
    /// The main window opens as it was left (size, place, maximized or not)
    /// instead of always maximized (#6469).
    #[serde(default)]
    pub remember_window: bool,
    /// A newer release found at startup is downloaded and put in place
    /// without the notice, where this install takes updates in place; it
    /// starts with the next launch (#5582).
    #[serde(default)]
    pub install_updates_automatically: bool,
    /// The application menu under the logo lists the recent drawings.
    #[serde(default = "default_true")]
    pub app_menu_recent: bool,
    /// The Start page shows the Recent Documents panel.
    #[serde(default = "default_true")]
    pub start_recent: bool,
    /// The Start page puts Recent Documents in the middle, as wide as the
    /// page allows, with New/Open as a narrow column to its left.
    #[serde(default)]
    pub start_recent_centre: bool,
    /// The Start page shows the Tutorials panel.
    #[serde(default = "default_true")]
    pub start_tutorials: bool,
    /// The Start page shows the Discussions panel.
    #[serde(default = "default_true")]
    pub start_discussions: bool,
    /// Custom font source base URL (empty = the OpenCADStudio community
    /// repository). Each missing font is fetched as `{base}/{file_name}`,
    /// so an intranet folder or a private GitHub raw folder both work.
    #[serde(default)]
    pub font_source_url: String,
    /// Drawing new tabs start from (QNEW template); empty = a blank drawing.
    #[serde(default)]
    pub qnew_template: String,
    /// Preserve source paths, group resources by type, or keep every file flat.
    #[serde(default)]
    pub transmittal_layout: crate::io::transmit::TransmittalLayout,
    /// App version whose donation prompt has been displayed.
    pub donation_prompt_version: String,
    /// The graphics verdict (`GpuStatus::identity()`) whose warning popup the
    /// user chose not to see again. Empty = always show. Keyed by verdict so
    /// silencing "software rendering on llvmpipe" does not silence a later,
    /// different failure.
    pub gpu_warning_silenced: String,
    /// Ids of plugins the user turned off in the Plugin Manager. Disabled
    /// plugins keep their manifest listed but drop their ribbon tab and command
    /// dispatch.
    pub disabled_plugins: Vec<String>,
    /// Linked plugin source repositories (`owner/repo`) the marketplace installs
    /// from.
    pub plugin_repos: Vec<String>,
    /// Height of the expanded command-history editor in logical pixels.
    pub command_history_height: f32,
    /// Width of the command line in logical pixels.
    pub command_line_width: f32,
    /// Enter, node graph and MCP buttons folded away on the command line.
    pub command_line_tools_hidden: bool,
    /// Running object-snap set + master toggle as an `$OSMODE`-style bitmask.
    /// App-level, not per-drawing: modern DWG (R2000+) has no file slot for
    /// OSMODE (it moved to the registry), so the set follows the user. A
    /// legacy R13/R14 or DXF file carrying a nonzero `$OSMODE` still overrides
    /// it on open (see `adopt_header_sysvars`).
    pub osmode: i32,
    /// The running 3D object snaps and their master toggle, as [`osmode3d_from_snaps`].
    pub osmode3d: i32,
    /// The classes of the cloud points to snap to; all when empty.
    pub cloud_snap_classes: Vec<u8>,
    /// Controls whether the TEXTEDIT command repeats automatically (0 = Multiple, 1 = Single).
    pub texteditmode: bool,
    /// QDIM extension-origin priority: 0 = endpoints, 1 = intersections.
    #[serde(default)]
    pub quick_dimension_snap_priority: u8,
    /// DIMCONTINUEMODE: 1 inherits the base dimension's layer/style; 0 uses
    /// the current creation layer/style. Registry-style, app-level preference.
    #[serde(default = "default_dimension_continue_mode")]
    pub dimension_continue_mode: i16,
    /// DELOBJ: source-geometry deletion policy (0–3). Registry-style,
    /// app-level preference; first-run default is 1.
    #[serde(default = "default_delete_objects")]
    pub delete_objects: i16,
    /// TEXTFILL: fill TrueType glyphs (true) or draw them hollow (false).
    pub textfill: bool,
    /// When true, saving over an existing file first copies it to a sibling
    /// `<name>.bak` so a faulty or accidental save can be recovered (#205).
    pub backup_on_save: bool,
    /// How wide the layer list of the Quick Access Toolbar is, in pixels.
    /// The customization file keeps it: read from older settings once, to
    /// move it there, and no longer written.
    #[serde(skip_serializing)]
    pub qat_layer_width: u16,
    /// When true (default), the app (re)registers itself as a .dwg/.dxf/.bak
    /// handler on every launch. Toggle with the FILEASSOC command.
    pub file_assoc_enabled: bool,
    /// When true (default), a sketch constraint's viewport pill shows its
    /// glyph plus a driven value or named-parameter name. When false, every
    /// pill shows just the bare glyph, so the value/name text doesn't cover
    /// canvas detail on a dense sketch.
    #[serde(default = "default_show_constraint_values")]
    pub show_constraint_values: bool,
    /// Inference types, priority, intersection rules, and tolerances used by
    /// the Auto Constrain command.
    #[serde(default)]
    pub auto_constrain: AutoConstrainSettings,
    /// TXT2MTXT settings (Text to MText Settings dialog).
    #[serde(default)]
    pub txt2mtxt: Txt2MtxtSettings,
    /// Check Spelling: main dictionary, options and the user's words.
    #[serde(default)]
    pub spell: SpellPrefs,
    /// Inspection Dimension window values.
    #[serde(default)]
    pub dim_inspect: DimInspectSettings,
    /// Keep existing geometry size while solving after a constraint edit.
    #[serde(default = "default_constraint_solve_mode")]
    pub constraint_solve_mode: bool,
    /// Apply eligible geometric constraints while creating geometry.
    #[serde(default)]
    pub constraint_infer: bool,
    /// Constraint bar display bit mask: 1 after applying, 2 on selection.
    #[serde(default = "default_constraint_bar_display")]
    pub constraint_bar_display: i16,
    /// Geometric constraint type bit mask (1..2048, combined; default all).
    #[serde(default = "default_constraint_bar_mode")]
    pub constraint_bar_mode: i16,
    /// Minutes between autosaves to a `.sv$` recovery file (SAVETIME command).
    /// 0 disables autosave.
    pub savetime_min: i32,
    /// SCRIPTCOMMANDS: whether a script (the Python plugin) may run OCS commands
    /// through the host. On by default; a user turns it off with the
    /// `SCRIPTCOMMANDS 0` command, and a script cannot change it.
    pub script_commands: bool,
    /// File type and version used when a new/unsaved drawing is first saved.
    /// Existing drawings keep their own type and version.
    pub default_save_format: String,
    /// Whether the user picked `default_save_format`. Until then a plugin may
    /// ask for another one (`default_save_format` in its `plugin.toml`).
    pub default_save_format_chosen: bool,
    /// PICKADD (#226): `true` (default) = a plain click ADDS to the selection
    /// (Shift removes); `false` = OS-style — a click REPLACES the selection
    /// and Shift+click toggles membership.
    pub pick_add: bool,
    pub pick_add_retains: bool,
    /// Legacy rectangle flag, read when an older profile has no PICKDRAG mode.
    pub pick_drag_rect: bool,
    pub pick_drag_mode: Option<u8>,
    pub pick_auto: u8,
    pub pick_first: bool,
    /// SCALEPICKMODE: how SCALE reads a picked factor point (see
    /// `modules::draw::defaults::get_scale_pick_mode`). Per user, never
    /// written into a drawing.
    pub scale_pick_mode: u8,
    /// INSUNITSDEFSOURCE: the units of inserted content whose INSUNITS is 0
    /// (see `insert_unit_scale`). Per user, never written into a drawing.
    pub insunits_def_source: i16,
    /// INSUNITSDEFTARGET: the units of the current drawing when its INSUNITS
    /// is 0, for the scale of inserted content. Per user.
    pub insunits_def_target: i16,
    /// Show the floating Quick Properties panel when objects are selected.
    pub quick_properties: bool,
    /// QPLOCATION 1: the Quick Properties panel floats where it was last
    /// dragged instead of following the cursor.
    pub quick_properties_float: bool,
    /// Where the floating Quick Properties panel sits (top-left).
    pub quick_properties_pos: [f32; 2],
    /// QPMODE 2: Quick Properties shows for the kinds of object in its list
    /// only.
    pub quick_properties_listed: bool,
    /// The side of the cursor Quick Properties opens at: 0 right above, 1
    /// left above, 2 left below, 3 right below.
    pub quick_properties_quadrant: u8,
    /// How far from the cursor it opens, in pixels.
    pub quick_properties_distance: u16,
    /// Show the first [`Self::quick_properties_rows`] rows until the pointer
    /// is in the box.
    pub quick_properties_collapse: bool,
    pub quick_properties_rows: u8,
    /// ROLLOVERTIPS: rest on an object to see its properties.
    pub rollover_tips: bool,
    /// ROLLOVEROPACITY: how solid that box is, in percent.
    pub rollover_opacity: u8,
    /// ROLLOVERSELECTIONSET: what it shows of a selection: 0 nothing, 1 what
    /// every object has, 2 what the objects share.
    pub rollover_selection_set: u8,
    /// ROLLOVERPARAMS: it shows the parameters of a block.
    pub rollover_params: bool,
    /// Interface language preference. `System` negotiates against the
    /// platform locale on every launch.
    pub language: crate::i18n::Language,
    /// CLIPROMPTLINES: how many temporary prompt lines for a single command
    /// are displayed above the command window (0–50, Registry, default 3).
    #[serde(
        default = "default_clipromptlines",
        deserialize_with = "deserialize_clipromptlines"
    )]
    pub cliprompt_lines: i32,
    /// COMMANDLINEFADETIME: how long command-line overlay history lines stay
    /// visible, in milliseconds (0–60000, default 3000). 0 skips transient lines.
    #[serde(
        default = "default_commandline_fade_ms",
        deserialize_with = "deserialize_commandline_fade_ms"
    )]
    pub commandline_fade_ms: i32,
    /// COMMANDLINEOPACITY: command-line panel opacity in percent (20–100).
    pub command_line_opacity: u8,
    /// Command line font family; empty uses the interface font.
    pub command_line_font: String,
    /// Command line text size in pixels (8–24).
    pub command_line_font_size: u16,
    /// Adaptive grid scaling (default on).
    #[serde(default = "default_true")]
    pub grid_adaptive: bool,
    /// Display grid beyond LIMITS (default on, matches dialog).
    #[serde(default = "default_true")]
    pub grid_beyond_limits: bool,
    /// Draw the coloured X/Y axis lines through the grid origin.
    #[serde(default = "default_true")]
    pub grid_axes: bool,
    /// Most-recently-inserted block names, most recent first, capped to 20.
    /// Used to rank INSERT suggestions without touching the drawing file.
    #[serde(default)]
    pub block_mru: Vec<String>,
    /// Insertion frequency per block name (uppercase key → count).
    #[serde(default)]
    pub block_freq: std::collections::HashMap<String, u32>,
    /// Blocks palette: the recent list (newest first, BLOCKMRULIST long).
    #[serde(default)]
    pub block_recent: Vec<PaletteBlockRef>,
    /// The folded sections of Properties (`PropertiesPanel::fold_key`).
    #[serde(default)]
    pub collapsed_property_sections: Vec<String>,
    /// Blocks palette: favorites, kept locally.
    #[serde(default)]
    pub block_favorites: Vec<PaletteBlockRef>,
    /// Blocks palette: library folders or drawings, last used first.
    #[serde(default)]
    pub block_libraries: Vec<String>,
    /// The Attach External Reference dialog's choices at its last Apply.
    #[serde(default)]
    pub xref_attach: Option<crate::ui::window::xref_attach::XrefAttachDefaults>,
    /// Blocks palette view: 0 extra large, 1 large, 2 medium, 3 small icons,
    /// 4 details, 5 list.
    #[serde(default = "default_block_view")]
    pub block_palette_view: u8,
    /// Blocks palette: the tab it was left on (0 Current Drawing, 1 Recent,
    /// 2 Favorites, 3 Libraries).
    #[serde(default)]
    pub block_palette_tab: u8,
    /// Blocks palette: the library folder the Libraries tab showed last; it
    /// opens there again unless BLOCKNAVIGATE names a folder.
    #[serde(default)]
    pub block_library_folder: String,
    /// Files palette: the folder it showed last.
    #[serde(default)]
    pub files_palette_folder: String,
    /// Blocks palette insertion options.
    #[serde(default)]
    pub block_insert: BlockInsertOptions,
    /// BLOCKMRULIST (0–100, default 50).
    #[serde(default = "default_block_mru_list")]
    pub block_mru_list: u8,
    /// BLOCKREDEFINEMODE (0–2, default 1).
    #[serde(default = "default_one_u8")]
    pub block_redefine_mode: u8,
    /// BLOCKNAVIGATE (default ".").
    #[serde(default = "default_block_navigate")]
    pub block_navigate: String,
    /// The Edit Reference dialog's settings.
    #[serde(default)]
    pub refedit: RefEditOptions,
    /// XFADECTL: how far objects outside the REFEDIT working set fade (0–90, default 70).
    #[serde(default = "default_xfadectl")]
    pub xfadectl: u8,
    /// COUNTCOLOR (default 3).
    #[serde(default = "default_count_color")]
    pub count_color: i16,
    /// COUNTERRORCOLOR (default 1).
    #[serde(default = "default_count_error_color")]
    pub count_error_color: i16,
    /// COUNTSERVICE (default on).
    #[serde(default = "default_true")]
    pub count_service: bool,
    /// GEOMETRYCLEANUPZOOMPAN (default on): a pick in the Geometry Cleanup
    /// palette zooms to the error.
    #[serde(default = "default_true")]
    pub geometry_cleanup_zoom_pan: bool,
    /// Count - Invalid Area: 0 ask, 1 undo, 2 count all of model space.
    #[serde(default)]
    pub count_invalid_area: u8,
    /// SSMAUTOOPEN, SSLOCATE, SSMPOLLTIME, SSMSHEETSTATUS.
    #[serde(default)]
    pub sheet_set: crate::ui::window::sheet_set::SheetSetSettings,
    /// QuickCalc: the global variables, the open sections and the angle mode.
    #[serde(default)]
    pub quick_calc: crate::ui::window::quick_calc::QuickCalcSettings,
    /// Tool Palettes: reusable block tools, tabs and placement options.
    #[serde(default)]
    pub tool_palettes: crate::ui::window::tool_palettes::ToolPalettesData,
}

/// The Edit Reference dialog's settings, remembered between sessions: give
/// an external reference's clashing named objects unique names, check out
/// attribute definitions, lock what is outside the working set, pick the
/// working set's objects in the drawing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RefEditOptions {
    pub unique_names: bool,
    pub attributes: bool,
    pub lock: bool,
    pub nested: bool,
}

impl Default for RefEditOptions {
    fn default() -> Self {
        Self {
            unique_names: true,
            attributes: false,
            lock: true,
            nested: false,
        }
    }
}

fn default_block_view() -> u8 {
    1
}

fn default_xfadectl() -> u8 {
    70
}

fn default_block_mru_list() -> u8 {
    50
}

fn default_one_u8() -> u8 {
    1
}

fn default_count_color() -> i16 {
    3
}

fn default_count_error_color() -> i16 {
    1
}

fn default_block_navigate() -> String {
    ".".to_string()
}

fn default_clipromptlines() -> i32 {
    3
}

fn default_delete_objects() -> i16 {
    1
}

fn default_commandline_fade_ms() -> i32 {
    3000
}

fn default_true() -> bool {
    true
}

fn deserialize_commandline_fade_ms<'de, D>(de: D) -> Result<i32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let v = i32::deserialize(de).unwrap_or(3000);
    Ok(v.clamp(0, 60000))
}

pub fn clamp_commandline_fade_ms(v: i32) -> i32 {
    v.clamp(0, 60000)
}

fn default_dimension_continue_mode() -> i16 {
    1
}

fn default_check_missing_fonts() -> bool {
    true
}

fn default_show_constraint_values() -> bool {
    true
}

fn default_constraint_solve_mode() -> bool {
    true
}

fn default_constraint_bar_display() -> i16 {
    3
}

fn default_constraint_bar_mode() -> i16 {
    4095
}

fn deserialize_clipromptlines<'de, D>(de: D) -> Result<i32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let v = i32::deserialize(de).unwrap_or(3);
    Ok(v.clamp(0, 50))
}

pub fn clamp_clipromptlines(v: i32) -> i32 {
    v.clamp(0, 50)
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            block_editor: BlockEditorPreferences::default(),
            spacemouse: crate::input::spacemouse::Preferences::default(),
            dyn_input: true,
            dyn_mode: 3,
            dyn_pointer_cartesian: false,
            dyn_pointer_absolute: false,
            dyn_pointer_on_type: false,
            dyn_grip_dimensions: 31,
            dyn_grip_visible: 1,
            dyn_prompt: true,
            polar: false,
            polar_increment_deg: 45.0,
            polar_relative: false,
            zoom_wheel_reversed: false,
            plan_lock: false,
            mbutton_pan: true,
            navigation_style: NavigationStyle::Cad,
            dynamic_ucs: true,
            // A Mac's built-in trackpad is the common case there.
            touchpad_pan: cfg!(target_os = "macos"),
            keypad_decimal_point: true,
            typed_numbers: crate::entities::entry::EntryConventions::DEFAULT,
            ui_scale_percent: 100,
            zoom_factor: 60,
            cursor_size: 5,
            pick_box: 5,
            aperture: crate::snap::DEFAULT_OSNAP_RADIUS_PX,
            // On, as in the initial AUTOSNAP value 63.
            autosnap_magnet: true,
            hatch_associative: true,
            xref_notify: 2,
            xref_notify_minutes: 5,
            hatch_gap_tolerance: 0.0,
            hatch_start_method: 0,
            hatch_draw_path: false,
            hatch_path_width: 0.25,
            hatch_path_alignment: 0,
            hatch_boundary_warning_off: false,
            show_menu_bar: false,
            menu_bar_position: MenuBarPosition::OwnRow,
            status_bar_hidden: false,
            ribbon_closed: false,
            toolbar_layouts: Default::default(),
            layout_in_cui: true,
            workspace_switched: None,
            workspace: String::new(),
            saved_workspaces: Vec::new(),
            flyout_last: Default::default(),
            toolbar_button_sizes: Default::default(),
            lockui: 0,
            cui_page: String::new(),
            ws_autosave: true,
            command_line_hidden: false,
            layer_columns: Vec::new(),
            ribbon_layers_follow_filter: false,
            node_graph_links: crate::ui::node_graph::LinkDisplay::Wires,
            options_tab: crate::ui::window::options::OptionsTab::General,
            show_viewcube: true,
            navvcube_opacity: 50,
            viewcube_follows_ucs: true,
            show_ucs_icon: true,
            show_viewport_controls: true,
            ucs_icon_at_origin: true,
            selection_modes: 11,
            selection_cycling: false,
            selection_cycling_mode: None,
            osnap_z: false,
            osnap_z_in_plan: false,
            os_options: 3,
            proj_mode: 1,
            select_similar_mode: crate::scene::SELECT_SIMILAR_DEFAULT,
            double_click_block_refedit: None,
            double_click_block_attedit: None,
            review_note_name: String::new(),
            hide_resolved_review_notes: false,
            right_click_mode: RightClickMode::ShortcutMenu,
            right_click_hold_ms: 250,
            context_submenus_beside: false,
            input_search_delay_ms: 300,
            autocomplete: true,
            command_descriptions: true,
            suggestion_kinds_hidden: 0,
            command_line_follow_active_tab: true,
            suggestions_at_command_line: false,
            // The quad is opt-in in v1 (see the run of `quad_*` fields); when
            // it is on, every trigger except command-launch ships enabled,
            // and the layout matches the commercial default of 6 columns.
            quad: false,
            quad_on_hover: true,
            quad_on_select: true,
            quad_on_right_click: true,
            quad_suppress_hover_when_selection: true,
            quad_width: 6,
            quad_command_launch: false,
            quad_hover_delay_ms: 300,
            grip_object_limit: DEFAULT_GRIP_OBJECT_LIMIT,
            image_frame: 1,
            attdef_on_screen: true,
            table_insert: Default::default(),
            block_base_on_screen: false,
            block_objects_on_screen: false,
            block_object_mode: 1,
            block_allow_exploding: true,
            block_open_in_editor: false,
            wblock_object_mode: 0,
            field_display: true,
            annotation_scale_prompt: true,
            crop_surface_target: 0,
            traverse: Default::default(),
            hyperlink_options: true,
            xref_fade: 70,
            bind_type: 0,
            layer_lock_fade: 50,
            file_dia: true,
            ole_hide: 0,
            linetype_3d_pline: 0,
            default_lineweight: 25,
            rebuild_2d_cv: 6,
            rebuild_2d_degree: 3,
            rebuild_2d_option: 1,
            ole_quality: 3,
            mtext_toolbar: 2,
            mtext_editor: Default::default(),
            group_display_mode: 2,
            selection_anno_display: 1,
            anno_monitor: -2,
            viewport_areas: false,
            log_file_mode: false,
            log_file_path: String::new(),
            save_file_path: String::new(),
            offset_gap_type: 0,
            trim_extend_quick: true,
            match_mode: crate::entities::match_props::MatchOpts::DEFAULT_MODE,
            measuregeom_quick: false,
            revcloud_create_mode: 1,
            revcloud_arc_variance: true,
            revcloud_grips: true,
            fonts_folder: None,
            plot_styles_folder: None,
            support_folders: Vec::new(),
            backup_folder: None,
            linework_table: None,
            linework_output: None,
            conform_depth: 0.0,
            conform_above_mm: 15.0,
            conform_below_mm: 15.0,
            conform_string_depth: 0.0,
            conform_string_gap: 15.0,
            conform_in_mm: 20.0,
            conform_out_mm: 20.0,
            conform_string_above_mm: 10.0,
            conform_string_below_mm: 10.0,
            conform_drainage_plan_mm: 50.0,
            conform_drainage_above_mm: 10.0,
            conform_drainage_below_mm: 10.0,
            conform_drainage_grade: 0.5,
            conform_drainage_height: 0.0,
            conform_drainage_search: 1.0,
            conform_pit_plan_mm: 50.0,
            conform_pit_level_mm: 10.0,
            mc_string_names: false,
            mc_name_tag: String::new(),
            mc_faces: true,
            conform_point_pair: "NEAREST".into(),
            conform_point_search: 0.5,
            conform_point_3d: false,
            conform_point_check: "RADIAL".into(),
            conform_point_plan_mm: 10.0,
            conform_point_level: true,
            conform_point_above_mm: 10.0,
            conform_point_below_mm: 10.0,
            attach_filter: 7,
            surface_associativity: true,
            ucs_ortho: true,
            ucs_view: true,
            layout_create_viewport: true,
            pick_locked: true,
            pdf_shx_text: Default::default(),
            dgn_import: Default::default(),
            ncopy_bind: false,
            layoff_instant: false,
            layer_pick_nesting: 0,
            layfrz_all_viewports: false,
            layoff_current_viewport: false,
            cursor_type: CursorType::Crosshair,
            crosshair_color: None,
            snap_marker_color: None,
            command_text_color: None,
            lineweight_display_scale: 100,
            line_smoothing: true,
            lineweights_always: false,
            isometric_drafting: false,
            iso_plane: IsoPlane::Left,
            snap_angle_deg: 0.0,
            otrack: false,
            default_assoc_prompted: false,
            check_missing_fonts: true,
            trusted_servers: Vec::new(),
            allow_all_servers: false,
            check_updates_at_startup: true,
            remember_window: false,
            install_updates_automatically: false,
            app_menu_recent: true,
            start_recent: true,
            start_recent_centre: false,
            start_tutorials: true,
            start_discussions: true,
            font_source_url: String::new(),
            qnew_template: String::new(),
            transmittal_layout: crate::io::transmit::TransmittalLayout::Structured,
            donation_prompt_version: String::new(),
            gpu_warning_silenced: String::new(),
            disabled_plugins: Vec::new(),
            plugin_repos: Vec::new(),
            command_history_height: crate::ui::command_line::HISTORY_HEIGHT_DEFAULT,
            command_line_width: crate::ui::command_line::WIDTH_DEFAULT,
            command_line_tools_hidden: false,
            // Snapper::default(): END|MID|CEN|NODE|QUAD|INT (63), master on.
            // Object snap is a drafting aid users expect to be live from the
            // first click; the suppress bit (16384) is left for the user to
            // set via the status-bar pill or OSNAP. Nearest is off: on, it is
            // nearer than any point the object under the cursor offers (#1914).
            osmode: 63,
            // Snapper::default(): all but the two that a cursor nearly always finds.
            osmode3d: 62,
            cloud_snap_classes: Vec::new(),
            texteditmode: false,
            quick_dimension_snap_priority: 0,
            dimension_continue_mode: 1,
            delete_objects: 1,
            textfill: true,
            backup_on_save: true,
            qat_layer_width: crate::ui::prefs::QAT_LAYER_WIDTH_MIN,
            file_assoc_enabled: true,
            show_constraint_values: true,
            auto_constrain: AutoConstrainSettings::default(),
            txt2mtxt: Txt2MtxtSettings::default(),
            spell: SpellPrefs::default(),
            dim_inspect: DimInspectSettings::default(),
            constraint_solve_mode: true,
            constraint_infer: false,
            constraint_bar_display: 3,
            constraint_bar_mode: 4095,
            savetime_min: 10,
            script_commands: true,
            default_save_format: crate::io::DEFAULT_SAVE_FORMAT.to_string(),
            default_save_format_chosen: false,
            pick_add: true,
            pick_add_retains: true,
            pick_drag_rect: false,
            pick_drag_mode: None,
            pick_auto: 5,
            pick_first: true,
            scale_pick_mode: 0,
            // 0: a unitless block keeps its size by default (#706).
            insunits_def_source: 0,
            insunits_def_target: 0,
            quick_properties: false,
            quick_properties_float: false,
            quick_properties_pos: [40.0, 40.0],
            quick_properties_listed: false,
            quick_properties_quadrant: 0,
            quick_properties_distance: 12,
            quick_properties_collapse: false,
            quick_properties_rows: 3,
            rollover_tips: true,
            rollover_opacity: 100,
            rollover_selection_set: 2,
            rollover_params: true,
            language: crate::i18n::Language::default(),
            cliprompt_lines: 3,
            commandline_fade_ms: 3000,
            command_line_opacity: 80,
            command_line_font: String::new(),
            command_line_font_size: 11,
            grid_adaptive: true,
            grid_beyond_limits: true,
            grid_axes: true,
            block_mru: Vec::new(),
            block_freq: std::collections::HashMap::new(),
            block_recent: Vec::new(),
            collapsed_property_sections: Vec::new(),
            block_favorites: Vec::new(),
            block_libraries: Vec::new(),
            xref_attach: None,
            block_palette_view: 1,
            block_palette_tab: 0,
            block_library_folder: String::new(),
            files_palette_folder: String::new(),
            block_insert: BlockInsertOptions::default(),
            block_mru_list: 50,
            block_redefine_mode: 1,
            block_navigate: ".".to_string(),
            refedit: RefEditOptions::default(),
            xfadectl: 70,
            count_color: 3,
            count_error_color: 1,
            count_service: true,
            geometry_cleanup_zoom_pan: true,
            count_invalid_area: 0,
            sheet_set: Default::default(),
            quick_calc: Default::default(),
            tool_palettes: Default::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The name on review notes starts empty, so it follows the computer's
    /// user name until the user types one in Options.
    #[test]
    fn review_note_name_starts_empty_and_options_sets_it() {
        let mut settings = UserSettings::default();
        assert_eq!(settings.review_note_name, "");
        let msg = ocs_ui::ui::window::options::OptionsMsg::ReviewNoteNameChanged("Pat".into());
        assert!(settings.apply_option(msg).is_none());
        assert_eq!(settings.review_note_name, "Pat");
    }

    /// The Options read-out has to say what a notch really does, or it is
    /// worse than no read-out. These are the percentages of the law in
    /// `Camera::zoom`, which is where the number comes from: the default
    /// close to a quarter of the distance, the top of the system variable's
    /// range about a third, and the top of the application's range a little
    /// over half.
    #[test]
    fn the_zoom_read_out_says_what_a_notch_does() {
        for (factor, percent) in [(3, 1.31_f32), (60, 23.2), (100, 35.5), (200, 58.4)] {
            let shown = zoom_notch_percent(factor);
            assert!(
                (shown - percent).abs() < 0.05,
                "ZOOMFACTOR {factor} reads {shown}%, not {percent}%"
            );
        }
        // A value from outside the range reads as the one that will be used.
        assert_eq!(zoom_notch_percent(900), zoom_notch_percent(ZOOM_FACTOR_MAX));
        assert_eq!(zoom_notch_percent(0), zoom_notch_percent(ZOOM_FACTOR_MIN));
    }

    /// Object snap ships live. The modes were always pre-selected; only the
    /// master switch was off, so a new user got a configured snap set that
    /// did nothing until they found the status-bar pill.
    ///
    /// This is asserted rather than checked by eye because the default is
    /// only observable in a fresh profile: the app persists settings on
    /// change, so an existing settings.json keeps whatever osmode it already
    /// holds and never reveals what a new install would do.
    #[test]
    fn snapping_is_enabled_in_a_fresh_profile() {
        let settings = UserSettings::default();
        assert_eq!(
            settings.osmode & OSMODE_SUPPRESS,
            0,
            "the suppress bit is set, so snapping ships off"
        );

        let (modes, master_on) = snaps_from_osmode(settings.osmode);
        assert!(master_on, "decoding the default must report snapping on");
        for expected in [
            SnapType::Endpoint,
            SnapType::Midpoint,
            SnapType::Center,
            SnapType::Intersection,
        ] {
            assert!(
                modes.contains(&expected),
                "{expected:?} is not in the default set"
            );
        }

        // The Snapper and the persisted default have to agree, or the running
        // state and the saved state disagree the moment anything is written.
        assert_eq!(crate::snap::Snapper::default().snap_enabled, master_on);
    }

    /// The 3D modes come back as they were kept, and a new profile has those
    /// the snapper starts with.
    #[test]
    fn the_3d_snap_modes_are_kept() {
        let start = crate::snap::Snapper::default();
        let bits = osmode3d_from_snaps(|mode| start.enabled3d.contains(&mode), start.snap3d_enabled);
        assert_eq!(UserSettings::default().osmode3d, bits);
        assert_eq!(crate::snap::ALL_3D_SNAP_MODES.len(), SNAP_BITS_3D.len());
        let (modes, on) = snaps_from_osmode3d(1 | 128);
        assert_eq!((modes.as_slice(), on), ([SnapType::CloudNode].as_slice(), false));
        assert_eq!(osmode3d_from_snaps(|mode| modes.contains(&mode), on), 129);
    }

    #[test]
    fn osmode_encodes_bits_and_suppress() {
        // Endpoint(1) + Midpoint(2) + Intersection(32) = 35, master on.
        let on = [
            SnapType::Endpoint,
            SnapType::Midpoint,
            SnapType::Intersection,
        ];
        assert_eq!(osmode_from_snaps(on.iter(), true), 35);
        // Master off sets the suppress bit (16384).
        assert_eq!(osmode_from_snaps(on.iter(), false), 35 | 16384);
        // OCS-only snaps carry no bit and are dropped.
        assert_eq!(
            osmode_from_snaps([SnapType::Grid, SnapType::ObjectPick].iter(), true),
            0
        );
    }

    #[test]
    fn osmode_decodes_bits_and_suppress() {
        let (modes, enabled) = snaps_from_osmode(35);
        let set: std::collections::HashSet<_> = modes.into_iter().collect();
        assert!(enabled);
        assert_eq!(set.len(), 3);
        assert!(set.contains(&SnapType::Endpoint));
        assert!(set.contains(&SnapType::Midpoint));
        assert!(set.contains(&SnapType::Intersection));
        // Suppress bit → master off; the mode bits still decode.
        let (_m, en) = snaps_from_osmode(35 | 16384);
        assert!(!en);
    }

    #[test]
    fn osmode_round_trips_every_mappable_mode() {
        // All 13 running snaps + master on encode and decode back to the same set.
        let all: Vec<SnapType> = SNAP_ORDER.to_vec();
        let bits = osmode_from_snaps(all.iter(), true);
        let (back, enabled) = snaps_from_osmode(bits);
        assert!(enabled);
        let a: std::collections::HashSet<_> = all.into_iter().collect();
        let b: std::collections::HashSet<_> = back.into_iter().collect();
        assert_eq!(a, b);
    }

    #[test]
    fn a_page_name_that_no_longer_exists_does_not_cost_the_other_settings() {
        let json = r#"{
            "settings": {
                "options_tab": "drawing",
                "pick_add": false,
                "savetime_min": 42
            }
        }"#;
        let cfg: crate::config::AppConfig =
            serde_json::from_str(json).expect("an unknown page name must not fail the parse");
        assert_eq!(
            cfg.settings.options_tab,
            crate::ui::window::options::OptionsTab::General,
        );
        assert!(!cfg.settings.pick_add, "the rest of the file must survive");
        assert_eq!(cfg.settings.savetime_min, 42);
    }

    #[test]
    fn typed_numbers_default_and_survive_a_round_trip() {
        use crate::entities::entry::{EntryConventions, InchMarks, TrigUnit, UnitlessReading};
        let old: crate::config::AppConfig =
            serde_json::from_str(r#"{"settings": {"pick_add": false}}"#).unwrap();
        assert_eq!(
            old.settings.typed_numbers,
            EntryConventions::DEFAULT,
            "a config from before the group reads with the defaults"
        );
        let one: crate::config::AppConfig = serde_json::from_str(
            r#"{"settings": {"typed_numbers": {"inch_marks": "one_unit_is_one_inch"}}}"#,
        )
        .unwrap();
        assert_eq!(
            one.settings.typed_numbers,
            EntryConventions {
                inch_marks: InchMarks::OneUnitIsOneInch,
                ..EntryConventions::DEFAULT
            },
            "a choice missing from the file takes its default"
        );
        let changed = EntryConventions {
            unitless: UnitlessReading::Refuse,
            inch_marks: InchMarks::OneUnitIsOneInch,
            dash_joins_fraction: true,
            decimal_comma: false,
            arithmetic_needs_equals: true,
            check_units: false,
            trig_unit: TrigUnit::Radians,
            space_types_a_space: true,
        };
        let mut cfg = old;
        cfg.settings.typed_numbers = changed;
        let text = serde_json::to_string(&cfg).unwrap();
        assert!(text.contains(r#""unitless":"refuse""#), "{text}");
        let back: crate::config::AppConfig = serde_json::from_str(&text).unwrap();
        assert_eq!(back.settings.typed_numbers, changed);
    }

    #[test]
    fn script_commands_default_on_and_survive_a_round_trip() {
        let missing: crate::config::AppConfig =
            serde_json::from_str(r#"{"settings": {"pick_add": false}}"#).unwrap();
        assert!(
            missing.settings.script_commands,
            "an old config keeps scripts allowed"
        );
        let off: crate::config::AppConfig =
            serde_json::from_str(r#"{"settings": {"script_commands": false}}"#).unwrap();
        assert!(!off.settings.script_commands);
        let text = serde_json::to_string(&off).unwrap();
        let back: crate::config::AppConfig = serde_json::from_str(&text).unwrap();
        assert!(!back.settings.script_commands);
    }

    /// The quad is opt-in in v1, so a fresh profile has it off while its
    /// display flags ship ready for when it is turned on. A settings.json
    /// written before the quad existed carries none of the keys at all, and
    /// must load with exactly the in-code defaults.
    #[test]
    fn quad_defaults_opt_in_and_old_configs_load_unchanged() {
        let defaults = UserSettings::default();
        assert!(!defaults.quad, "the quad is opt-in in v1");
        assert!(defaults.quad_on_hover);
        assert!(defaults.quad_on_select);
        assert!(defaults.quad_on_right_click);
        assert!(defaults.quad_suppress_hover_when_selection);
        assert_eq!(defaults.quad_width, 6);
        assert!(!defaults.quad_command_launch);
        assert_eq!(defaults.quad_hover_delay_ms, 300);

        // A minimal old config: the quad keys are missing, not merely false.
        let old: crate::config::AppConfig =
            serde_json::from_str(r#"{"settings": {"pick_add": false}}"#).unwrap();
        let s = &old.settings;
        assert!(!s.quad, "an old config must not turn the quad on");
        assert!(s.quad_on_hover && s.quad_on_select && s.quad_on_right_click);
        assert!(s.quad_suppress_hover_when_selection);
        assert_eq!(s.quad_width, 6);
        assert!(!s.quad_command_launch);
        assert_eq!(s.quad_hover_delay_ms, 300);
    }

    /// What a user configured on the quad comes back from a save/load. An
    /// in-domain value is kept as written (the range is applied by whoever
    /// consumes it, apply_settings / `SETVAR QUADWIDTH`); the tolerant
    /// readers below exist for the out-of-domain, hand-written ones.
    #[test]
    fn quad_settings_round_trip_and_clamp_their_width() {
        let set = UserSettings {
            quad: true,
            quad_on_hover: false,
            quad_on_select: false,
            quad_on_right_click: false,
            quad_suppress_hover_when_selection: false,
            quad_width: 9,
            quad_command_launch: true,
            quad_hover_delay_ms: 450,
            ..Default::default()
        };
        let text = serde_json::to_string(&set).unwrap();
        let back: UserSettings = serde_json::from_str(&text).unwrap();
        assert_eq!(back, set);

        for (raw, clamped) in [(0, 2), (1, 2), (6, 6), (13, 12), (255, 12)] {
            assert_eq!(clamp_quad_width(raw), clamped);
        }
    }

    /// A hand-written config with out-of-domain numbers must load clamped
    /// instead of failing the whole parse — a strict `u8`/`u64` reader once
    /// reset every other preference with it. Keys absent entirely still
    /// load the defaults, and a non-numeric value still errors the way the
    /// neighbouring strict fields do.
    #[test]
    fn quad_numeric_settings_tolerate_out_of_domain_numbers() {
        let loose: UserSettings = serde_json::from_str(
            r#"{"pick_add": true, "quad_width": 300, "quad_hover_delay_ms": -50}"#,
        )
        .expect("a tolerant numeric parse must not fail the settings");
        assert_eq!(loose.quad_width, 12, "an oversized width loads clamped");
        assert_eq!(
            loose.quad_hover_delay_ms, 0,
            "a negative dwell loads clamped"
        );
        assert!(loose.pick_add, "the rest of the file survived the parse");

        // Not a number at all: still an error, like the strict fields.
        assert!(
            serde_json::from_str::<UserSettings>(r#"{"quad_width": "wide"}"#).is_err(),
            "a non-numeric quad_width must still fail the parse"
        );

        // Absent keys keep the in-code defaults (struct-level serde
        // default untouched).
        let minimal: UserSettings = serde_json::from_str(r#"{"pick_add": true}"#).unwrap();
        assert_eq!(minimal.quad_width, 6);
        assert_eq!(minimal.quad_hover_delay_ms, 300);
    }

    /// The spacings were app settings before each drawing kept its own.
    #[test]
    fn a_settings_file_with_the_old_grid_spacing_loads() {
        let old = r#"{"snap_spacing_x": 2.5, "grid_spacing_y": 5.0, "grid_major_every": 4, "grid_axes": false}"#;
        let settings: UserSettings = serde_json::from_str(old).unwrap();
        assert!(!settings.grid_axes, "the other values are read");
        let saved = serde_json::to_string(&settings).unwrap();
        assert!(!saved.contains("grid_spacing"), "{saved}");
    }

    #[test]
    fn node_graph_links_default_to_wires_and_round_trip() {
        use crate::ui::node_graph::LinkDisplay;

        let old: UserSettings = serde_json::from_str(r#"{"pick_add": true}"#).unwrap();
        assert_eq!(old.node_graph_links, LinkDisplay::Wires);
        let unknown: UserSettings =
            serde_json::from_str(r#"{"node_graph_links": "ribbons"}"#).unwrap();
        assert_eq!(unknown.node_graph_links, LinkDisplay::Wires);
        for links in LinkDisplay::ALL {
            let settings = UserSettings {
                node_graph_links: links,
                ..UserSettings::default()
            };
            let json = serde_json::to_string(&settings).unwrap();
            let back: UserSettings = serde_json::from_str(&json).unwrap();
            assert_eq!(back.node_graph_links, links);
        }
    }

    #[test]
    fn the_autosnap_magnet_defaults_to_on_and_round_trips() {
        let old: UserSettings = serde_json::from_str(r#"{"pick_add": true}"#).unwrap();
        assert!(old.autosnap_magnet);
        let settings = UserSettings {
            autosnap_magnet: false,
            ..UserSettings::default()
        };
        let json = serde_json::to_string(&settings).unwrap();
        let back: UserSettings = serde_json::from_str(&json).unwrap();
        assert!(!back.autosnap_magnet);
    }

    #[test]
    fn transmittal_layout_defaults_and_round_trips() {
        use crate::io::transmit::TransmittalLayout;

        let old: UserSettings = serde_json::from_str(r#"{"pick_add": true}"#).unwrap();
        assert_eq!(old.transmittal_layout, TransmittalLayout::Structured);
        for (layout, encoded) in [
            (TransmittalLayout::Preserve, "\"preserve\""),
            (TransmittalLayout::Structured, "\"structured\""),
            (TransmittalLayout::Flat, "\"flat\""),
        ] {
            assert_eq!(serde_json::to_string(&layout).unwrap(), encoded);
            let settings = UserSettings {
                transmittal_layout: layout,
                ..UserSettings::default()
            };
            let json = serde_json::to_string(&settings).unwrap();
            let back: UserSettings = serde_json::from_str(&json).unwrap();
            assert_eq!(back.transmittal_layout, layout);
        }
    }

    #[test]
    fn isometric_drafting_never_persists_or_loads() {
        // A persisted On used to bring the isoplane crosshair (vertical +
        // diagonal arms) back on every launch for every drawing. The flag is
        // session-only now: it is dropped when saving and ignored when a
        // settings file still carries it.
        let settings = UserSettings { isometric_drafting: true, ..Default::default() };
        let json = serde_json::to_string(&settings).expect("serialize settings");
        assert!(
            !json.contains("isometric_drafting"),
            "the saved settings must not carry the session-only flag: {json}"
        );

        let with_flag = r#"{ "isometric_drafting": true, "iso_plane": "Left" }"#;
        let loaded: UserSettings =
            serde_json::from_str(with_flag).expect("an old settings file must still parse");
        assert!(
            !loaded.isometric_drafting,
            "a persisted On must not turn isometric drafting back on"
        );
    }
}

impl UserSettings {
    /// SELECTIONMODES as the picks take it.
    pub fn sub_modes(&self) -> crate::scene::SubModes {
        crate::scene::SubModes(self.selection_modes & crate::scene::SubModes::ALL)
    }

    /// Applies an Options change that only sets a preference. Hands back the
    /// messages that reach further, for the application to handle; after an
    /// applied one the caller saves the settings.
    pub fn apply_option(
        &mut self,
        msg: ocs_ui::ui::window::options::OptionsMsg,
    ) -> Option<ocs_ui::ui::window::options::OptionsMsg> {
        use ocs_ui::ui::window::options::OptionsMsg as M;
        match msg {
            M::CursorSizeChanged(value) => self.cursor_size = value.clamp(1, 100),
            M::PickBoxChanged(value) => self.pick_box = value.clamp(0, 50),
            M::ReviewNoteNameChanged(name) => self.review_note_name = name,
            M::CursorTypeChanged(value) => self.cursor_type = value,
            M::QnewTemplateChanged(path) => self.qnew_template = path,
            M::TransmittalLayoutChanged(layout) => self.transmittal_layout = layout,
            M::DefaultSaveFormatChanged(format) => {
                self.default_save_format = ocs_io::io::canonical_save_format(&format).to_string();
                self.default_save_format_chosen = true;
            }
            M::AutoSnapMagnetChanged(on) => self.autosnap_magnet = on,
            M::ShiftToAddToggled(shift_to_add) => {
                self.pick_add = !shift_to_add;
                self.pick_add_retains = !shift_to_add;
            }
            M::BackupOnSaveChanged(on) => self.backup_on_save = on,
            M::CheckMissingFontsChanged(on) => self.check_missing_fonts = on,
            M::CheckUpdatesAtStartupChanged(on) => self.check_updates_at_startup = on,
            M::RememberWindowChanged(on) => self.remember_window = on,
            M::InstallUpdatesAutomaticallyChanged(on) => self.install_updates_automatically = on,
            M::AppMenuRecentChanged(on) => self.app_menu_recent = on,
            M::StartRecentChanged(on) => self.start_recent = on,
            M::StartRecentCentreChanged(on) => self.start_recent_centre = on,
            M::StartTutorialsChanged(on) => self.start_tutorials = on,
            M::StartDiscussionsChanged(on) => self.start_discussions = on,
            M::ZoomWheelReversedChanged(reversed) => self.zoom_wheel_reversed = reversed,
            M::NavigationStyleChanged(style) => self.navigation_style = style,
            M::MenuBarChanged(shown) => self.show_menu_bar = shown,
            M::HatchAssociativeChanged(on) => self.hatch_associative = on,
            M::TouchpadPanChanged(on) => self.touchpad_pan = on,
            M::UiScaleChanged(percent) => self.ui_scale_percent = clamp_ui_scale(percent),
            M::RightClickModeChanged(mode) => self.right_click_mode = mode,
            M::RightClickHoldMsChanged(ms) => {
                self.right_click_hold_ms = clamp_right_click_hold_ms(ms)
            }
            M::ContextSubmenusBesideChanged(beside) => self.context_submenus_beside = beside,
            M::TextEditModeChanged(single) => self.texteditmode = single,
            M::DimContinueModeChanged(inherit) => {
                self.dimension_continue_mode = i16::from(inherit)
            }
            M::QdimSnapPriorityChanged(priority) => {
                self.quick_dimension_snap_priority = priority.min(1)
            }
            M::PolarIncrementChanged(deg) => {
                if deg.is_finite() && deg > 0.0 {
                    self.polar_increment_deg = deg;
                }
            }
            M::PickAutoBitToggled(bit, checked) => {
                self.pick_auto = (self.pick_auto & !bit) | if checked { bit } else { 0 }
            }
            other => return Some(other),
        }
        None
    }
}

#[cfg(test)]
mod command_line_follow_tests {
    use super::UserSettings;

    #[test]
    fn command_line_follow_active_tab_defaults_true_and_roundtrips() {
        let from_legacy: UserSettings = serde_json::from_str("{}").expect("empty prefs json");
        assert!(from_legacy.command_line_follow_active_tab);

        let mut prefs = UserSettings::default();
        assert!(prefs.command_line_follow_active_tab);
        prefs.command_line_follow_active_tab = false;
        let json = serde_json::to_string(&prefs).expect("serialize prefs");
        let parsed: UserSettings = serde_json::from_str(&json).expect("deserialize prefs");
        assert!(!parsed.command_line_follow_active_tab);
    }
}
