//! Consolidated user configuration. Native builds use one grouped JSON file
//! (`<config>/OpenCADStudio/settings.json`); web builds keep the same JSON in
//! `localStorage`. It holds every app preference except the command aliases,
//! which use native `ocad.pgp` or a separate web storage key. Serialized via
//! serde so the data is structured and grouped, replacing the former scattered
//! flat stores (`settings.txt` / `recent.txt` / `recent_limit.txt` /
//! `statusbar.txt` / `ribbon.txt` / `plot.txt`).

use serde::{Deserialize, Serialize};

#[cfg(not(target_arch = "wasm32"))]
use crate::background_save::BackgroundSave;
use crate::settings::UserSettings;

/// How many recent drawings a fresh profile lists.
pub const RECENT_DEFAULT: usize = 20;
use crate::ui::ribbon::RibbonLayout;
use crate::ui::statusbar::statusbar_config::StatusBarConfig;
use crate::ui::window::plot::PlotDialogState;
pub use crate::ui::prefs::{DockSide, ModelSpaceMode, ModelSpaceThemeConfig, UiThemeConfig, UiThemePalette, all_themes, rgb_to_hex};
pub use crate::ui::prefs::{builtin_theme, parse_hex, resolve_system_theme};

/// The whole persisted config, grouped into top-level sections.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Input modes, backup, plugin lists, viewport background colours, …
    pub settings: UserSettings,
    /// Iced theme selection and the six base colours used by a custom theme.
    pub theme: UiThemeConfig,
    /// Recent-files list + retained count.
    pub recent: RecentConfig,
    /// Last selected section on the tabbed Start page.
    pub start: StartConfig,
    /// Which status-bar pills the user has hidden.
    pub statusbar: StatusBarConfig,
    /// The pallets' own settings (width, auto-hide, windows of their own).
    /// Where they are docked or float is kept in the workspace: read from
    /// older settings once, no longer written.
    #[serde(serialize_with = "dock_settings_only")]
    pub dock: crate::ui::dock::DockState,
    /// Whether the optional Graphic Attributes palette is visible.
    /// Kept in the workspace now (whether it shows): read from older
    /// settings once, no longer written.
    #[serde(skip_serializing)]
    pub show_graphic_attributes: bool,
    /// Whether the Tool Palettes panel is visible.
    /// Kept in the workspace now (whether it shows): read from older
    /// settings once, no longer written.
    #[serde(skip_serializing)]
    pub show_tool_palettes: bool,
    /// Whether the Command History pallet is open.
    /// Kept in the workspace now (whether it shows): read from older
    /// settings once, no longer written.
    #[serde(skip_serializing)]
    pub show_command_history: bool,
    /// The Geometry Cleanup settings, in the form of a `.gcs` file. `None`
    /// until the user saves them: each drawing then uses its proposed
    /// tolerance.
    /// Settings that cannot be read are dropped, not the whole profile.
    #[serde(deserialize_with = "lenient")]
    pub geometry_cleanup:
        Option<crate::modules::manage::geometry_cleanup_settings::CleanupSettings>,
    /// The `.gcs` file that the Geometry Cleanup settings were last imported
    /// from, shown in their Settings dialog.
    pub geometry_cleanup_file: Option<String>,
    /// The Geometry Cleanup errors kept as designed, by the FINGERPRINTGUID
    /// of their drawing. A list that cannot be read is dropped, not the
    /// whole profile.
    #[serde(deserialize_with = "lenient_or_default")]
    pub geometry_cleanup_kept:
        std::collections::BTreeMap<String, Vec<crate::ui::window::geometry_cleanup::KeptError>>,
    /// Whether the Layer Manager pallet is open.
    /// Kept in the workspace now (whether it shows): read from older
    /// settings once, no longer written.
    #[serde(skip_serializing)]
    pub show_layers: bool,
    /// Whether the Blocks palette is open.
    /// Kept in the workspace now (whether it shows): read from older
    /// settings once, no longer written.
    #[serde(skip_serializing)]
    pub show_block_palette: bool,
    /// Whether the Files palette is open.
    /// Kept in the workspace now (whether it shows): read from older
    /// settings once, no longer written.
    #[serde(skip_serializing)]
    pub show_files_palette: bool,
    /// Whether the External References pallet is open.
    /// Kept in the workspace now (whether it shows): read from older
    /// settings once, no longer written.
    #[serde(skip_serializing)]
    pub show_external_references: bool,
    /// Whether the document file tabs are shown (FILETAB).
    pub show_file_tabs: bool,
    /// The drawing tabs run across the window above the palettes, instead
    /// of between them over the drawing (the default).
    pub file_tabs_above_docks: bool,
    /// The drawing tabs run across the window above the ribbon, so a
    /// minimized ribbon that opens never covers them.
    pub file_tabs_above_ribbon: bool,
    /// Whether the layout tabs are shown (LAYOUTTAB).
    pub show_layout_tabs: bool,
    /// The layout tabs stay on one row, which scrolls, instead of wrapping.
    pub layout_tabs_one_row: bool,
    /// Whether the floating Table Cell panel comes up with picked cells.
    pub show_table_cell_panel: bool,
    /// Graphic Attributes creates fills on the current layer instead of the
    /// layer of the filled object.
    pub graphic_fills_on_current_layer: bool,
    /// Add a newly selected annotation scale to existing annotative objects.
    pub annotation_auto_scale: i8,
    /// Ribbon layout.
    pub ribbon: RibbonConfig,
    /// Print dialog preferences (only the persisted fields; runtime state is
    /// skipped by `PlotDialogState`'s serde attributes).
    pub plot: PlotDialogState,
    /// Complete editable keyboard shortcut table.
    pub shortcuts: ShortcutConfig,
    /// Model space background, grid, and selection appearance.
    pub model_space: ModelSpaceThemeConfig,
    /// The user's changes to the right-click menu. Kept in the
    /// customization file now: read from older settings once, to move them
    /// there, and no longer written.
    #[serde(skip_serializing)]
    pub context_menu: crate::ui::popup::context_menu::MenuCustomization,
    /// MCP control is on at start (the MCP button's last state).
    pub mcp_enabled: bool,
    /// How the main window was left, while the settings say to remember it.
    /// One that cannot be read is dropped, not the whole profile.
    #[serde(deserialize_with = "lenient")]
    pub main_window: Option<MainWindow>,
}

/// The main window as it was left.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MainWindow {
    pub maximized: bool,
    /// Its size and place while it was not maximized.
    pub free: Option<crate::ui::dock::WindowPlacement>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            settings: UserSettings::default(),
            theme: UiThemeConfig::default(),
            recent: RecentConfig::default(),
            start: StartConfig::default(),
            statusbar: StatusBarConfig::default(),
            dock: crate::ui::dock::DockState::default(),
            show_graphic_attributes: false,
            show_tool_palettes: false,
            show_command_history: false,
            geometry_cleanup: None,
            geometry_cleanup_file: None,
            geometry_cleanup_kept: Default::default(),
            show_layers: false,
            show_block_palette: false,
            show_files_palette: false,
            show_external_references: false,
            show_file_tabs: true,
            file_tabs_above_docks: false,
            file_tabs_above_ribbon: false,
            show_layout_tabs: true,
            layout_tabs_one_row: false,
            show_table_cell_panel: false,
            graphic_fills_on_current_layer: false,
            annotation_auto_scale: -4,
            ribbon: RibbonConfig::default(),
            plot: PlotDialogState::default(),
            shortcuts: ShortcutConfig::default(),
            model_space: ModelSpaceThemeConfig::default(),
            context_menu: Default::default(),
            mcp_enabled: true,
            main_window: None,
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortcutConfig {
    pub bindings: std::collections::BTreeMap<String, String>,
    /// The shipped default keys this table has already been offered. A
    /// default added in a later release is backfilled once; one the user
    /// removed stays removed. A table saved before this field existed has
    /// been offered none, so the field reads as empty there, not as the
    /// struct's default (every current key).
    #[serde(default)]
    pub known_defaults: std::collections::BTreeSet<String>,
    /// The keys of the customization file's commands moved from here into
    /// the user's customization file. A table saved before has not.
    #[serde(default)]
    pub keys_in_cui: bool,
}

impl Default for ShortcutConfig {
    fn default() -> Self {
        Self {
            bindings: crate::shortcuts::default_bindings(),
            known_defaults: crate::shortcuts::default_bindings().into_keys().collect(),
            keys_in_cui: true,
        }
    }
}

/// Parse a flexible theme name string into an `iced::Theme` variant.
/// Normalizes by stripping spaces, underscores, and dashes, case-insensitive.
pub fn parse_theme_name(s: &str) -> Option<iced::Theme> {
    let clean: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '_' && *c != '-')
        .flat_map(|c| c.to_uppercase())
        .collect();
    match clean.as_str() {
        "DARK" => Some(iced::Theme::Dark),
        "LIGHT" => Some(iced::Theme::Light),
        "DRACULA" => Some(iced::Theme::Dracula),
        "NORD" => Some(iced::Theme::Nord),
        "SOLARIZEDLIGHT" => Some(iced::Theme::SolarizedLight),
        "SOLARIZEDDARK" => Some(iced::Theme::SolarizedDark),
        "GRUVBOXLIGHT" => Some(iced::Theme::GruvboxLight),
        "GRUVBOXDARK" => Some(iced::Theme::GruvboxDark),
        "TOKYONIGHT" => Some(iced::Theme::TokyoNight),
        "TOKYONIGHTSTORM" => Some(iced::Theme::TokyoNightStorm),
        "TOKYONIGHTLIGHT" => Some(iced::Theme::TokyoNightLight),
        "KANAGAWAWAVE" => Some(iced::Theme::KanagawaWave),
        "KANAGAWADRAGON" => Some(iced::Theme::KanagawaDragon),
        "KANAGAWALOTUS" => Some(iced::Theme::KanagawaLotus),
        "MOONFLY" => Some(iced::Theme::Moonfly),
        "NIGHTFLY" => Some(iced::Theme::Nightfly),
        "OXOCARBON" => Some(iced::Theme::Oxocarbon),
        "FERRA" => Some(iced::Theme::Ferra),
        "FUSIONBLACK" => Some(crate::ui::style::fusion_theme::fusion_black()),
        "FUSIONWHITE" => Some(crate::ui::style::fusion_theme::fusion_white()),
        "STUDIODARK" => Some(crate::ui::style::studio_theme::studio_dark()),
        _ => None,
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecentConfig {
    /// Recently opened file paths, newest first.
    pub files: Vec<String>,
    /// How many of `files`, from the top, are pinned. Pinned files stay at
    /// the top and are never dropped by the limit.
    pub pinned: usize,
    /// How many unpinned recent files to keep.
    pub limit: usize,
    /// List, icons or large previews.
    pub view: crate::ui::messages::RecentView,
}

impl Default for RecentConfig {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            pinned: 0,
            limit: RECENT_DEFAULT,
            view: crate::ui::messages::RecentView::default(),
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StartConfig {
    pub section: crate::ui::messages::StartSection,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RibbonConfig {
    /// Hidden tabs and panels, panel order, panel titles, minimize state and
    /// pinned slide-outs, stored as fields of this section.
    #[serde(flatten)]
    pub layout: RibbonLayout,
}

// How many times this thread asked for the config to be written. A test
// build writes nothing (see `save`), so a test reads this to see that a step
// would write the settings file.
#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    pub static SAVES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl AppConfig {
    /// Read the saved config, or all-defaults when there is none.
    ///
    /// Unknown or missing fields fall back to their section defaults via
    /// `#[serde(default)]`. A file that is there but cannot be read at all is
    /// not overwritten: it is kept under another name first, and the second
    /// value is a message for the person saying their settings were reset
    /// and where the old file went.
    pub fn load() -> (Self, Option<String>) {
        #[cfg(not(target_arch = "wasm32"))]
        let (config, notice) = match config_path() {
            Some(path) => match load_file(&path) {
                FileLoad::Loaded(config) => {
                    if !config.settings.layout_in_cui {
                        keep_before_cui(&path);
                    }
                    (*config, None)
                }
                FileLoad::Missing => (Self::default(), None),
                FileLoad::Unreadable { error, backup } => (
                    Self::default(),
                    Some(unreadable_notice(&path, &error, backup.as_deref())),
                ),
            },
            None => (Self::default(), None),
        };

        #[cfg(target_arch = "wasm32")]
        let (config, notice) = load_web();

        let mut config = config;
        config.migrate();
        (config, notice)
    }

    /// What the customization file keeps, taken from `own`: the workspace in
    /// use with its ribbon, toolbars and Quick Access Toolbar. It is no
    /// preference.
    pub fn keep_workspace(&mut self, own: &Self) {
        let (old, new) = (&own.ribbon.layout, &mut self.ribbon.layout);
        new.hidden_tabs = old.hidden_tabs.clone();
        new.hidden_panels = old.hidden_panels.clone();
        new.panel_order = old.panel_order.clone();
        new.qat = old.qat.clone();
        new.qat_position = old.qat_position;
        new.qat_hidden = old.qat_hidden;
        new.custom_panels = old.custom_panels.clone();
        new.user_commands = old.user_commands.clone();
        let (old, new) = (&own.settings, &mut self.settings);
        new.workspace = old.workspace.clone();
        new.workspace_switched = old.workspace_switched.clone();
        new.saved_workspaces = old.saved_workspaces.clone();
        new.layout_in_cui = old.layout_in_cui;
        new.show_menu_bar = old.show_menu_bar;
        new.ribbon_closed = old.ribbon_closed;
        new.toolbar_layouts = old.toolbar_layouts.clone();
        new.toolbar_button_sizes = old.toolbar_button_sizes.clone();
    }

    /// These settings with what belongs to a person or a computer taken from
    /// `own`: recent files, the workspace, window places, folders, plugins,
    /// and everything that says whom to trust. Used both ways, so that an exported file does
    /// not hold them and an imported one cannot change them.
    pub fn portable(mut self, own: &Self) -> Self {
        macro_rules! keep {
            ($($field:ident),+ $(,)?) => {
                $(self.settings.$field = own.settings.$field.clone();)+
            };
        }
        keep!(
            trusted_servers, allow_all_servers, plugin_repos, disabled_plugins, script_commands,
            font_source_url, fonts_folder, plot_styles_folder, support_folders, backup_folder,
            save_file_path, log_file_path, log_file_mode, linework_table, linework_output,
            qnew_template, block_libraries, block_library_folder, files_palette_folder,
            block_favorites, block_recent, block_mru, block_freq, review_note_name,
            file_assoc_enabled, default_assoc_prompted, donation_prompt_version,
            gpu_warning_silenced,
        );
        self.recent = own.recent.clone();
        self.dock = own.dock.clone();
        self.keep_workspace(own);
        self.geometry_cleanup_file = own.geometry_cleanup_file.clone();
        self.geometry_cleanup_kept = own.geometry_cleanup_kept.clone();
        self.mcp_enabled = own.mcp_enabled;
        self.main_window = own.main_window;
        self
    }

    /// Read a file written from [`Self::portable`] settings, for a user whose
    /// settings are `own`.
    pub fn from_export(text: &str, own: &Self) -> Result<Self, String> {
        let value: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|error| error.to_string())?;
        // Every field has a default, so any other JSON would read as well.
        if !value.get("settings").is_some_and(serde_json::Value::is_object) {
            return Err(ocs_base::tr!("options", "settings-file-not"));
        }
        let mut config: Self = serde_json::from_value(value).map_err(|error| error.to_string())?;
        config.migrate();
        Ok(config.portable(own))
    }

    /// Bring settings read from an older file up to date, so they look the
    /// same after an update. A toolbar kept below the ribbon showed the
    /// pull-down menus in the title bar: they stay there.
    pub fn migrate(&mut self) {
        self.statusbar.migrate();
        if self.ribbon.layout.migrate_legacy() && self.settings.show_menu_bar {
            self.settings.menu_bar_position = crate::settings::MenuBarPosition::TitleBar;
        }
    }

    /// Persist the config as JSON. Best-effort: a failed write is logged and
    /// otherwise ignored. On native builds the file is replaced in one step
    /// (see [`write_atomic`]), so a crash or power cut mid-save leaves the
    /// previous settings intact rather than a truncated file. That write runs
    /// on a thread of its own: call [`finish_saving`] before the process ends.
    ///
    /// Does nothing under `cfg(test)`. The path is the developer's own
    /// settings file, and the suite builds whole applications and changes
    /// preferences on them — without this, running `cargo test` rewrites the
    /// settings of whoever ran it.
    pub fn save(&self) {
        #[cfg(any(test, feature = "test-hooks"))]
        SAVES.with(|count| count.set(count.get() + 1));
        if cfg!(any(test, feature = "test-hooks")) {
            return;
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(path) = config_path() else { return };
            if let Ok(json) = serde_json::to_string_pretty(self) {
                SAVER.save(path, json);
            }
        }

        #[cfg(target_arch = "wasm32")]
        if let (Some(storage), Ok(json)) = (
            web_sys::window().and_then(|window| window.local_storage().ok().flatten()),
            serde_json::to_string(self),
        ) {
            let _ = storage.set_item(WEB_CONFIG_KEY, &json);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
static SAVER: BackgroundSave = BackgroundSave::new(write_settings);

/// Wait until the settings saved last are on disk. Every way out of the
/// program comes past here, or a change made just before it would be lost.
#[cfg(not(target_arch = "wasm32"))]
pub fn finish_saving() {
    SAVER.finish();
}

/// The interface layout is about to move out of the settings at `path` into
/// the customization file, and the settings no longer hold it then: a copy
/// from before stays beside them, for going back to an earlier version.
#[cfg(not(target_arch = "wasm32"))]
fn keep_before_cui(path: &std::path::Path) {
    let copy = path.with_extension("before-cui.json");
    if !copy.exists() {
        if let Err(error) = std::fs::copy(path, &copy) {
            eprintln!("Unable to keep a copy of the settings: {error}");
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write_settings(path: &std::path::Path, json: &str) {
    if let Err(error) = write_atomic(path, json.as_bytes()) {
        eprintln!("Unable to save settings to {}: {error}", path.display());
    }
}

/// The pallets' own settings, without where they are (the workspace keeps
/// that). A plugin's pallets, which a workspace does not name, keep their
/// places here.
fn dock_settings_only<S: serde::Serializer>(
    dock: &crate::ui::dock::DockState,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let mut value = serde_json::to_value(dock).map_err(serde::ser::Error::custom)?;
    if let Some(fields) = value.as_object_mut() {
        for field in crate::ui::dock::LAYOUT_FIELDS {
            fields.remove(field);
        }
        if let Some(places) = dock.with_plugin_places_only() {
            let mut places = serde_json::to_value(places).map_err(serde::ser::Error::custom)?;
            for field in ["left", "right", "floating"] {
                fields.insert(field.to_string(), places[field].take());
            }
        }
    }
    value.serialize(serializer)
}

/// A field that is `None` when its value cannot be read, so that one bad
/// value does not reset the whole profile.
fn lenient<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let value = <serde_json::Value as serde::Deserialize>::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

/// As `lenient`, for a value that has a default.
fn lenient_or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    Ok(lenient(deserializer)?.unwrap_or_default())
}

#[cfg(target_arch = "wasm32")]
const WEB_CONFIG_KEY: &str = "opencadstudio.settings";

#[cfg(not(target_arch = "wasm32"))]
fn config_path() -> Option<std::path::PathBuf> {
    Some(ocs_base::config::config_dir()?.join("settings.json"))
}

/// What reading the settings file found.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) enum FileLoad {
    Loaded(Box<AppConfig>),
    /// No settings file yet: a first run.
    Missing,
    /// The file is there but could not be read or parsed. It was moved aside
    /// to `backup` (or copied there, when it could not be moved), so the next
    /// save does not destroy it; `None` when neither worked.
    Unreadable {
        error: String,
        backup: Option<std::path::PathBuf>,
    },
}

/// Read the settings file at `path`, keeping a copy of it when it cannot be
/// read.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_file(path: &std::path::Path) -> FileLoad {
    let error = match std::fs::read_to_string(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return FileLoad::Missing,
        Err(error) => error.to_string(),
        Ok(body) => match serde_json::from_str(&body) {
            Ok(config) => return FileLoad::Loaded(Box::new(config)),
            Err(error) => error.to_string(),
        },
    };
    FileLoad::Unreadable {
        error,
        backup: keep_unreadable(path),
    }
}

/// Move an unreadable settings file out of the way, to
/// `settings.unreadable-<unix seconds>.json` beside it, so that a later
/// unreadable file does not replace an earlier copy. Falls back to copying
/// when the move fails.
#[cfg(not(target_arch = "wasm32"))]
fn keep_unreadable(path: &std::path::Path) -> Option<std::path::PathBuf> {
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default();
    let mut backup = path.with_file_name(format!("{stem}.unreadable-{stamp}.json"));
    let mut suffix = 1;
    while backup.exists() {
        backup = path.with_file_name(format!("{stem}.unreadable-{stamp}-{suffix}.json"));
        suffix += 1;
    }
    if std::fs::rename(path, &backup).is_ok() || std::fs::copy(path, &backup).is_ok() {
        Some(backup)
    } else {
        None
    }
}

/// The message shown when the settings file could not be read.
#[cfg(not(target_arch = "wasm32"))]
fn unreadable_notice(
    path: &std::path::Path,
    error: &str,
    backup: Option<&std::path::Path>,
) -> String {
    let path = path.display().to_string();
    match backup {
        Some(backup) => ocs_base::tf!(
            "Your settings could not be read ({error}), so the defaults are in use. The old file was kept as {backup}.",
            backup = backup.display()
        )
        .into_owned(),
        None => ocs_base::tf!(
            "Your settings could not be read ({error}), so the defaults are in use. A copy of {path} could not be kept, and it will be replaced when settings are next saved."
        )
        .into_owned(),
    }
}

/// Replace the file at `path` with `contents` in one step: write a temporary
/// file in the same folder, flush it to disk, then rename it over `path`. A
/// crash, power cut or full disk part-way through leaves either the old file
/// or the new one, never a truncated mix. The temporary file is removed when
/// any step fails.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write_atomic(path: &std::path::Path, contents: &[u8]) -> std::io::Result<()> {
    use std::io::Write;

    let dir = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "no file name"))?
        .to_string_lossy();
    // The process id keeps two running copies of the app from writing the
    // same temporary file.
    let temp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        // Replaces an existing file on every platform std supports
        // (MoveFileExW with MOVEFILE_REPLACE_EXISTING on Windows).
        std::fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

/// The web counterpart of [`load_file`]: a value that cannot be parsed is
/// kept under a second key before the defaults are used.
#[cfg(target_arch = "wasm32")]
fn load_web() -> (AppConfig, Option<String>) {
    let Some(storage) = web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    else {
        return (AppConfig::default(), None);
    };
    let Some(body) = storage.get_item(WEB_CONFIG_KEY).ok().flatten() else {
        return (AppConfig::default(), None);
    };
    match serde_json::from_str(&body) {
        Ok(config) => (config, None),
        Err(error) => {
            let error = error.to_string();
            let backup_key = format!("{WEB_CONFIG_KEY}.unreadable");
            let notice = if storage.set_item(&backup_key, &body).is_ok() {
                ocs_base::tf!(
                    "Your settings could not be read ({error}), so the defaults are in use. The old settings were kept in browser storage as {backup_key}."
                )
            } else {
                ocs_base::tf!(
                    "Your settings could not be read ({error}), so the defaults are in use."
                )
            };
            (AppConfig::default(), Some(notice.into_owned()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[test]
    fn system_scheme_resolves_to_a_concrete_theme_and_keeps_its_name() {
        // Fresh configs keep the existing default; SYSTEM is opt-in.
        assert_ne!(UiThemeConfig::default().name, "System");
        let mut cfg = UiThemeConfig { name: "System".to_string(), ..Default::default() };
        let resolved = cfg.to_iced();
        // Case-insensitive like the other stored names.
        cfg.name = "system".to_string();
        assert_eq!(cfg.to_iced(), resolved);
        assert!(
            matches!(resolved, iced::Theme::Light | iced::Theme::Dark),
            "SYSTEM must resolve through the platform preference"
        );
        // The stored name survives resolution; re-runs re-resolve.
        assert_eq!(cfg.name, "system");
        assert_eq!(resolve_system_theme(), resolved);
    }

    #[test]
    fn resolve_model_bg_match_theme() {
        let cfg = ModelSpaceThemeConfig {
            mode: ModelSpaceMode::MatchTheme,
            ..Default::default()
        };
        // Light theme should produce pure white background [1.0, 1.0, 1.0, 1.0]
        let light_bg = cfg.resolve_model_bg(&iced::Theme::Light);
        assert_eq!(light_bg, [1.0, 1.0, 1.0, 1.0]);

        // Oxocarbon theme should produce dark background
        let oxo_bg = cfg.resolve_model_bg(&iced::Theme::Oxocarbon);
        assert!((oxo_bg[0] - 22.0 / 255.0).abs() < 1e-4);
        assert!((oxo_bg[1] - 22.0 / 255.0).abs() < 1e-4);
        assert!((oxo_bg[2] - 22.0 / 255.0).abs() < 1e-4);
        assert_eq!(oxo_bg[3], 1.0);
    }

    #[test]
    fn resolve_model_bg_classic_dark() {
        let cfg = ModelSpaceThemeConfig {
            mode: ModelSpaceMode::ClassicDark,
            ..Default::default()
        };
        // Even with Light theme active, ClassicDark must stay locked to [33, 40, 48]
        let bg = cfg.resolve_model_bg(&iced::Theme::Light);
        assert!((bg[0] - 33.0 / 255.0).abs() < 1e-4);
        assert!((bg[1] - 40.0 / 255.0).abs() < 1e-4);
        assert!((bg[2] - 48.0 / 255.0).abs() < 1e-4);
        assert_eq!(bg[3], 1.0);
    }

    #[test]
    fn resolve_model_bg_custom() {
        let cfg = ModelSpaceThemeConfig {
            mode: ModelSpaceMode::Custom,
            custom_bg: Some([10, 20, 30]),
            ..Default::default()
        };
        let bg = cfg.resolve_model_bg(&iced::Theme::Light);
        assert!((bg[0] - 10.0 / 255.0).abs() < 1e-4);
        assert!((bg[1] - 20.0 / 255.0).abs() < 1e-4);
        assert!((bg[2] - 30.0 / 255.0).abs() < 1e-4);
    }

    #[test]
    fn graphic_attributes_visibility_defaults_off_and_is_read_once() {
        let missing: AppConfig = serde_json::from_str("{}").expect("deserialize old config");
        assert!(!missing.show_graphic_attributes);
        // An older file's value is read; the workspace keeps it from then on.
        let old: AppConfig = serde_json::from_str(r#"{"show_graphic_attributes":true}"#)
            .expect("deserialize old config");
        assert!(old.show_graphic_attributes);
    }

    // All four plot flags are serde-defaulted to false and round-trip through
    // the same config; one parameterized test covers them without repeating the
    // serialize/deserialize setup four times.
    #[test]
    fn plot_flag_configs_default_off_and_round_trip() {
        let old: AppConfig = serde_json::from_str(r#"{"plot":{}}"#).expect("old config");
        assert!(!old.plot.text_as_outlines);
        assert!(!old.plot.non_scaling_stroke);
        assert!(!old.plot.layer_attributes);
        assert!(!old.plot.geopdf);
        // PDF layers stay on for configs saved before the setting existed.
        assert!(old.plot.pdf_layers);

        fn round_trip(set: impl FnOnce(&mut AppConfig), get: impl FnOnce(&AppConfig) -> bool) {
            let mut original = AppConfig::default();
            set(&mut original);
            let serialized = serde_json::to_string(&original).expect("serialize config");
            let restored: AppConfig =
                serde_json::from_str(&serialized).expect("deserialize config");
            assert!(get(&restored));
        }
        round_trip(|c| c.plot.text_as_outlines = true, |c| c.plot.text_as_outlines);
        round_trip(|c| c.plot.non_scaling_stroke = true, |c| c.plot.non_scaling_stroke);
        round_trip(|c| c.plot.layer_attributes = true, |c| c.plot.layer_attributes);
        round_trip(|c| c.plot.geopdf = true, |c| c.plot.geopdf);
    }

    #[test]
    fn ribbon_layout_defaults_and_round_trips() {
        use crate::ui::ribbon::{MinimizePref, RibbonMinimize};

        // A config from before the layout settings keeps loading, with the
        // default layout; the panel density it may still hold is ignored.
        let old: AppConfig =
            serde_json::from_str(r#"{"ribbon":{"collapse":"Compact"}}"#).expect("old config");
        assert!(old.ribbon.layout == RibbonLayout::default());
        assert!(old.ribbon.layout.show_panel_titles);
        assert!(old.ribbon.layout.search_expanded);

        let mut original = AppConfig::default();
        let layout = &mut original.ribbon.layout;
        layout.hidden_tabs.insert("manage".into());
        layout.hidden_panels.insert("draw/Groups".into());
        layout.panel_order.insert(
            "draw".into(),
            vec!["draw/Modify".into(), "draw/Draw".into()],
        );
        layout.show_panel_titles = false;
        layout.minimize = RibbonMinimize::PanelTitles;
        layout.minimize_pref = MinimizePref::Tabs;
        layout.pinned_slideouts.insert("draw/Draw".into());
        layout.search_expanded = false;

        let serialized = serde_json::to_string(&original).expect("serialize config");
        // The fields sit directly in the ribbon section.
        let value: serde_json::Value = serde_json::from_str(&serialized).expect("json");
        assert_eq!(value["ribbon"]["minimize"], "PanelTitles");
        assert_eq!(value["ribbon"]["search_expanded"], false);
        // Hidden tabs and panels and the panel order live in the
        // customization file now: read from an older file, not written.
        for field in ["hidden_tabs", "hidden_panels", "panel_order"] {
            assert!(value["ribbon"].get(field).is_none(), "{field}");
        }
        let mut restored: AppConfig =
            serde_json::from_str(&serialized).expect("deserialize config");
        restored.ribbon.layout.hidden_tabs = original.ribbon.layout.hidden_tabs.clone();
        restored.ribbon.layout.hidden_panels = original.ribbon.layout.hidden_panels.clone();
        restored.ribbon.layout.panel_order = original.ribbon.layout.panel_order.clone();
        assert!(restored.ribbon == original.ribbon);
        let old: AppConfig =
            serde_json::from_str(r#"{"ribbon":{"hidden_tabs":["manage"]}}"#).expect("old");
        assert!(old.ribbon.layout.hidden_tabs.contains("manage"));
    }

    /// Where the pallets are is the workspace's: the settings keep only
    /// the pallets' own settings, and still read an older layout.
    #[test]
    fn the_dock_layout_is_not_written() {
        let config = AppConfig::default();
        let value = serde_json::to_value(&config).expect("serialize config");
        for field in crate::ui::dock::LAYOUT_FIELDS {
            assert!(value["dock"].get(field).is_none(), "{field}");
        }
        assert!(value["dock"].get("panels").is_some());
        for field in [
            "show_layers",
            "show_tool_palettes",
            "show_graphic_attributes",
        ] {
            assert!(value.get(field).is_none(), "{field}");
        }
        let old: AppConfig =
            serde_json::from_str(
                r#"{"dock":{"folded":[true,false],"auto_hide":[false,true]},"show_layers":true}"#,
            )
                .expect("old");
        assert!(old.dock.folded.0 && old.dock.auto_hide.1 && old.show_layers);
    }

    #[test]
    fn quick_access_toolbar_defaults_and_round_trips() {
        use crate::ui::ribbon::{QatBuiltin, QatItem};

        // A config saved before the toolbar was customizable shows today's
        // toolbar.
        let old: AppConfig =
            serde_json::from_str(r#"{"ribbon":{"search_expanded":false}}"#).expect("old config");
        assert_eq!(old.ribbon.layout.qat, crate::ui::ribbon::default_qat());
        assert_eq!(
            old.ribbon.layout.qat_position,
            crate::ui::ribbon::QatPosition::TitleBar
        );
        assert!(old.ribbon.layout.qat_faces.is_empty());

        let mut original = AppConfig::default();
        let layout = &mut original.ribbon.layout;
        layout.qat = vec![
            QatItem::Command("QSAVE".into()),
            QatItem::Separator,
            QatItem::Builtin(QatBuiltin::LayerCombo),
            QatItem::Command("ZOOM E".into()),
            QatItem::Builtin(QatBuiltin::DimStyle),
        ];
        layout.qat_position = crate::ui::ribbon::QatPosition::BeforeTabs;
        layout.qat_hidden = true;
        layout
            .qat_faces
            .insert("MEASURE_MENU".into(), "AREA".into());
        let serialized = serde_json::to_string(&original).expect("serialize config");
        let value: serde_json::Value = serde_json::from_str(&serialized).expect("json");
        // The items live in the customization file now: not written here.
        assert!(value["ribbon"].get("qat").is_none());
        // So does its place (the workspace keeps it).
        assert!(value["ribbon"].get("qat_position").is_none());
        assert!(value["ribbon"].get("qat_hidden").is_none());
        // The variant last chosen of a split item is the session's.
        assert!(value["ribbon"].get("qat_faces").is_none());
        // The setting it replaced is no longer written.
        assert!(value["ribbon"].get("qat_below").is_none());
        let mut restored: AppConfig =
            serde_json::from_str(&serialized).expect("deserialize config");
        assert_eq!(restored.ribbon.layout.qat, crate::ui::ribbon::default_qat());
        restored.ribbon.layout.qat = original.ribbon.layout.qat.clone();
        restored.ribbon.layout.qat_position = original.ribbon.layout.qat_position;
        restored.ribbon.layout.qat_hidden = true;
        restored.ribbon.layout.qat_faces = original.ribbon.layout.qat_faces.clone();
        assert!(restored.ribbon == original.ribbon);
        // An older file that has them is still read, to move them.
        let old: AppConfig =
            serde_json::from_str(r#"{"ribbon":{"qat":[{"Command":"QSAVE"},"Separator"]}}"#)
                .expect("old config");
        assert_eq!(old.ribbon.layout.qat.len(), 2);
    }

    #[test]
    fn an_old_toolbar_below_the_ribbon_keeps_its_look_after_the_update() {
        use crate::settings::MenuBarPosition;
        use crate::ui::ribbon::QatPosition;

        // Toolbar below the ribbon and the menu bar on: the menus showed in
        // the title bar, and still do.
        let mut old: AppConfig = serde_json::from_str(
            r#"{"settings":{"show_menu_bar":true},"ribbon":{"qat_below":true}}"#,
        )
        .expect("old config");
        old.migrate();
        assert_eq!(old.ribbon.layout.qat_position, QatPosition::BelowRibbon);
        assert_eq!(old.settings.menu_bar_position, MenuBarPosition::TitleBar);
        assert!(!old.ribbon.layout.qat_below);
        // Migrating twice changes nothing more.
        let once = old.clone();
        old.migrate();
        assert!(old.ribbon == once.ribbon);

        // Below the ribbon without the menu bar: the menus keep their row.
        let mut old: AppConfig =
            serde_json::from_str(r#"{"ribbon":{"qat_below":true}}"#).expect("old config");
        old.migrate();
        assert_eq!(old.ribbon.layout.qat_position, QatPosition::BelowRibbon);
        assert_eq!(old.settings.menu_bar_position, MenuBarPosition::OwnRow);

        // A file without the field takes the defaults.
        let mut old: AppConfig =
            serde_json::from_str(r#"{"settings":{"show_menu_bar":true},"ribbon":{}}"#)
                .expect("old config");
        old.migrate();
        assert_eq!(old.ribbon.layout.qat_position, QatPosition::TitleBar);
        assert!(!old.ribbon.layout.qat_hidden);
        assert_eq!(old.settings.menu_bar_position, MenuBarPosition::OwnRow);
        assert!(!old.settings.status_bar_hidden);
        assert!(!old.ribbon.layout.toolbar_layout_seeded);

        // The ribbon panels the Toolbar layout floated as its toolbars go,
        // once; a panel the user floated stays.
        let panels = r#"[{"key":"draw/Draw"},{"key":"draw/Layers"},{"key":"draw/Block"}]"#;
        let json = format!(
            r#"{{"settings":{{"ribbon_closed":true}},"ribbon":{{"toolbar_layout_seeded":true,"floating":{panels}}}}}"#
        );
        let mut old: AppConfig = serde_json::from_str(&json).expect("old config");
        old.migrate();
        let keys: Vec<&str> = old
            .ribbon
            .layout
            .floating
            .iter()
            .map(|p| p.key.as_str())
            .collect();
        assert_eq!(keys, ["draw/Block"]);
        let saved = serde_json::to_value(&old).expect("json");
        assert!(saved["ribbon"].get("toolbar_layout_seeded").is_none());
    }

    #[test]
    fn ribbon_centering_and_wheel_default_and_round_trip() {
        // A config saved before these options keeps the ribbon at its left
        // edge and lets the wheel step through the tabs.
        let old: AppConfig =
            serde_json::from_str(r#"{"ribbon":{"qat_below":true}}"#).expect("old config");
        assert!(!old.ribbon.layout.centered);
        assert!(old.ribbon.layout.wheel_switches_tabs);

        let mut original = AppConfig::default();
        original.ribbon.layout.centered = true;
        original.ribbon.layout.wheel_switches_tabs = false;
        let serialized = serde_json::to_string(&original).expect("serialize config");
        let value: serde_json::Value = serde_json::from_str(&serialized).expect("json");
        assert_eq!(value["ribbon"]["centered"], true);
        assert_eq!(value["ribbon"]["wheel_switches_tabs"], false);
        let restored: AppConfig = serde_json::from_str(&serialized).expect("deserialize config");
        assert!(restored.ribbon == original.ribbon);
    }

    #[test]
    fn floating_panels_default_and_round_trip() {
        use crate::ui::ribbon::FloatingPanel;

        // A config from before floating panels has none, and a saved panel
        // missing newer fields loads with their defaults.
        let old: AppConfig =
            serde_json::from_str(r#"{"ribbon":{"minimize":"Off"}}"#).expect("old config");
        assert!(old.ribbon.layout.floating.is_empty());
        let partial: AppConfig = serde_json::from_str(
            r#"{"ribbon":{"floating":[{"key":"draw/Draw","module_id":"draw","x":10,"y":20}]}}"#,
        )
        .expect("partial panel");
        let panel = &partial.ribbon.layout.floating[0];
        assert_eq!((panel.x, panel.y, panel.z), (10.0, 20.0, 0));
        assert!(!panel.extras_right && !panel.pinned);

        let mut original = AppConfig::default();
        original.ribbon.layout.floating = vec![
            FloatingPanel {
                key: "draw/Draw".into(),
                module_id: "draw".into(),
                x: 120.5,
                y: 300.0,
                extras_right: true,
                pinned: true,
                z: 2,
            },
            FloatingPanel {
                key: "draw/Modify".into(),
                module_id: "draw".into(),
                x: 400.0,
                y: 300.0,
                z: 1,
                ..FloatingPanel::default()
            },
        ];
        let serialized = serde_json::to_string(&original).expect("serialize config");
        let value: serde_json::Value = serde_json::from_str(&serialized).expect("json");
        assert_eq!(value["ribbon"]["floating"][0]["key"], "draw/Draw");
        assert_eq!(value["ribbon"]["floating"][0]["extras_right"], true);
        let restored: AppConfig = serde_json::from_str(&serialized).expect("deserialize config");
        assert!(restored.ribbon == original.ribbon);
    }

    #[test]
    fn test_parse_theme_name() {
        assert_eq!(parse_theme_name("light"), Some(iced::Theme::Light));
        assert_eq!(parse_theme_name("DARK"), Some(iced::Theme::Dark));
        assert_eq!(
            parse_theme_name("solarized light"),
            Some(iced::Theme::SolarizedLight)
        );
        assert_eq!(
            parse_theme_name("tokyo-night-storm"),
            Some(iced::Theme::TokyoNightStorm)
        );
        assert_eq!(
            parse_theme_name("Kanagawa_Lotus"),
            Some(iced::Theme::KanagawaLotus)
        );
        assert_eq!(
            parse_theme_name("studio dark"),
            Some(crate::ui::style::studio_theme::studio_dark())
        );
        assert_eq!(parse_theme_name("1"), None);
        assert_eq!(parse_theme_name("0"), None);
        assert_eq!(parse_theme_name("nonexistent_theme"), None);
    }

    /// The old guard checked the BYTE length (`value.len() != 6`) but sliced
    /// at fixed byte offsets — a 6-byte multibyte string like `aébé` passed
    /// the guard and then split a character:
    /// `byte index 2 is not a char boundary; it is inside 'é'`. Pasting it
    /// into any Options colour field killed the process on the keystroke.
    #[rstest]
    #[case("aébé", None)]
    #[case("#aébé", None)]
    #[case("éééééé", None)]
    #[case("#ébé#", None)]
    #[case("gggggg", None)]
    #[case("a1b2c", None)]
    #[case("a1b2c34", None)]
    #[case("#GGHHII", None)]
    #[case("a1b2c3", Some([0xa1, 0xb2, 0xc3]))]
    #[case("#A1B2C3", Some([0xa1, 0xb2, 0xc3]))]
    #[case("  000000  ", Some([0, 0, 0]))]
    fn parse_hex_handles_text_and_whitespace(#[case] value: &str, #[case] expected: Option<[u8; 3]>) {
        assert_eq!(parse_hex(value), expected, "{value}");
    }

    /// A config with one value changed from the default, to tell files apart.
    #[cfg(not(target_arch = "wasm32"))]
    fn marked_config(limit: usize) -> AppConfig {
        let mut config = AppConfig::default();
        config.recent.limit = limit;
        config
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn entries(dir: &std::path::Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn atomic_write_replaces_the_file_and_leaves_no_temporary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("settings.json");
        for limit in [3, 7] {
            let json = serde_json::to_string_pretty(&marked_config(limit)).unwrap();
            write_atomic(&path, json.as_bytes()).unwrap();
            match load_file(&path) {
                FileLoad::Loaded(config) => assert_eq!(config.recent.limit, limit),
                _ => panic!("the file just written must load"),
            }
        }
        assert_eq!(entries(path.parent().unwrap()), ["settings.json"]);
    }

    /// A save cut off before its rename leaves only a temporary file behind:
    /// the settings that were there still load, untouched.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn an_interrupted_save_keeps_the_previous_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let json = serde_json::to_string_pretty(&marked_config(5)).unwrap();
        write_atomic(&path, json.as_bytes()).unwrap();
        // What a crash part-way through writing the next save leaves.
        let partial = serde_json::to_string_pretty(&marked_config(9)).unwrap();
        std::fs::write(
            dir.path()
                .join(format!(".settings.json.{}.tmp", std::process::id())),
            &partial[..partial.len() / 2],
        )
        .unwrap();
        match load_file(&path) {
            FileLoad::Loaded(config) => assert_eq!(config.recent.limit, 5),
            _ => panic!("the previous settings must still load"),
        }
        // The next save goes through, over the stale temporary.
        write_atomic(&path, partial.as_bytes()).unwrap();
        assert_eq!(entries(dir.path()), ["settings.json"]);
    }

    /// When the rename cannot happen, the save fails and cleans up after
    /// itself instead of leaving a temporary file behind.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_failed_save_removes_its_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        // A non-empty folder where the file should go: the rename fails on
        // every platform.
        let path = dir.path().join("settings.json");
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("keep"), "x").unwrap();
        assert!(write_atomic(&path, b"{}").is_err());
        assert_eq!(entries(dir.path()), ["settings.json"]);
    }

    /// A save that fails before its rename leaves the old settings as they
    /// were: the new contents never go into `settings.json` directly.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_failed_save_keeps_the_old_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let old = serde_json::to_string_pretty(&marked_config(5)).unwrap();
        write_atomic(&path, old.as_bytes()).unwrap();
        // A folder where the temporary file goes: creating it fails on
        // every platform, before anything is written.
        std::fs::create_dir(
            dir.path()
                .join(format!(".settings.json.{}.tmp", std::process::id())),
        )
        .unwrap();
        let new = serde_json::to_string_pretty(&marked_config(9)).unwrap();
        assert!(write_atomic(&path, new.as_bytes()).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_missing_file_is_a_first_run_not_a_problem() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(
            load_file(&dir.path().join("settings.json")),
            FileLoad::Missing
        ));
    }

    /// A corrupt file is kept under another name before the defaults are
    /// used, so the next save cannot destroy it, and the message names the
    /// copy.
    #[cfg(not(target_arch = "wasm32"))]
    #[rstest]
    #[case::truncated_json(b"{\"recent\": {\"limit\": 4".to_vec())]
    #[case::not_utf8(vec![0xff, 0xfe, 0x00, 0x7b])]
    fn a_corrupt_file_is_kept_and_reported(#[case] body: Vec<u8>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, &body).unwrap();
        let FileLoad::Unreadable { error, backup } = load_file(&path) else {
            panic!("a corrupt file must be reported");
        };
        let backup = backup.expect("the corrupt file must be kept");
        assert!(
            !path.exists(),
            "the corrupt file must be moved out of the way"
        );
        assert_eq!(std::fs::read(&backup).unwrap(), body);
        let name = backup.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name.starts_with("settings.unreadable-") && name.ends_with(".json"),
            "{name}"
        );
        let notice = unreadable_notice(&path, &error, Some(&backup));
        assert!(notice.contains(&backup.display().to_string()), "{notice}");

        // A second corrupt file does not replace the first copy.
        std::fs::write(&path, b"not json").unwrap();
        let FileLoad::Unreadable { backup: second, .. } = load_file(&path) else {
            panic!("a corrupt file must be reported");
        };
        assert_ne!(second.unwrap(), backup);
        assert_eq!(std::fs::read(&backup).unwrap(), body);
    }
}
