#[cfg(not(target_arch = "wasm32"))]
pub mod graphics;
mod rollover;
pub use rollover::RolloverPrefs;
pub mod servers;
pub mod spacemouse;
use crate::entities::entry::{EntryConventions, InchMarks, TrigUnit, UnitlessReading};
use crate::ui::message::Message;
use crate::ui::prefs::UiThemeConfig;
use crate::ui::prefs::CursorType;
use crate::ui::prefs::RightClickMode;
use crate::ui::style::panel_look as pl;
use crate::ui::style::settings::{
    self as ss, page_icon, row_button, slider_value, switch, Section, Setting, CONTROL_WIDTH,
};
use iced::widget::{Space, button, column, container, row, scrollable, slider, text, text_input};
use iced::{Element, Fill};
use std::fmt;
use crate::ui::window::plot::PlotMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::SelectionMsg;
use crate::ui::messages::SaveMsg;
use crate::ui::messages::GripMsg;
use crate::ui::messages::PluginMsg;
use crate::ui::messages::SnapMsg;
use crate::ui::window::xref_manager::XrefMsg;
use crate::ui::messages::StatusBarMsg;
use crate::ui::messages::PanelsMsg;
use crate::ui::messages::FileOpenMsg;
use crate::ui::window::drawing_units::DrawingUnitsMsg;
use crate::ui::messages::ColorWindowMsg;

/// The dialog's own size when the modal is laid out intrinsically.
const DIALOG_WIDTH: f32 = 1100.0;
const DIALOG_HEIGHT: f32 = 760.0;

/// Which page of the Options dialog is showing.
///
/// Persisted: with nine pages, reopening on General every time means hunting
/// for the one you were last in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OptionsTab {
    #[default]
    General,
    Files,
    OpenAndSave,
    Display,
    Drafting,
    Modeling,
    Selection,
    UserPreferences,
    Graphics,
}

/// The cards of the Options window that have a **Restore Defaults** of their
/// own. A card that holds only values of the drawing, or only buttons, has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionsSection {
    Language,
    Applications,
    Plotting,
    OpenFiles,
    FileSafety,
    Theme,
    ModelSpace,
    Crosshair,
    Fade,
    Lineweight,
    WindowElements,
    CommandLine,
    Selection,
    SelectionModes,
    VisualEffects,
    Preview,
    RolloverTips,
    Grips,
    SpaceMouse,
    Navigation,
    Zoom,
    TypedNumbers,
    TextAndDimensions,
    Annotation,
    RightClick,
    Quad,
    ReviewNotes,
    InsertionScale,
    Hatch,
    Drafting,
    DisplayTools,
    Folders,
    Templates,
    Servers,
    #[cfg(not(target_arch = "wasm32"))]
    Graphics,
}

/// Application preferences the dialog reads that are plain scalars on the app.
///
/// Gathered rather than passed one by one: `view_window` already carries a
/// long positional list, and several of these are adjacent `bool`s that would
/// swap silently at the call site.
#[derive(Clone)]
pub struct AppPrefs {
    /// SAVETIME, minutes between recovery saves; 0 disables.
    pub savetime_min: i32,
    /// ISAVEBAK: keep a `.bak` when overwriting.
    pub backup_on_save: bool,
    /// Offer to download missing `.shx` fonts when a drawing opens.
    pub check_missing_fonts: bool,
    pub check_updates_at_startup: bool,
    /// The main window opens as it was left.
    pub remember_window: bool,
    pub install_updates_automatically: bool,
    /// The application menu lists the recent drawings.
    pub app_menu_recent: bool,
    /// The Start page shows the Recent Documents panel.
    pub start_recent: bool,
    /// The Start page puts Recent Documents in the middle.
    pub start_recent_centre: bool,
    /// The Start page shows the Tutorials panel.
    pub start_tutorials: bool,
    /// The Start page shows the Discussions panel.
    pub start_discussions: bool,
    /// ETRANSMIT/ARCHIVE: preserve, structured-by-type, or flat layout.
    pub transmittal_layout: crate::io::transmit::TransmittalLayout,
    /// TEXTFILL: fill TrueType glyphs rather than drawing them hollow.
    pub textfill: bool,
    /// CLIPROMPTLINES: prompt lines shown above the command window.
    pub cliprompt_lines: i32,
    /// COMMANDLINEFADETIME: how long overlay history lines stay visible, in ms.
    pub commandline_fade_ms: i32,
    /// XDWGFADECTL: how much references fade (-90..=90; negative is off).
    pub xref_fade: i32,
    /// AUTOCOMPLETEMODE: typing lists the matching command names.
    pub autocomplete: bool,
    /// CMDDESCRIPTIONS: the list shows each command's description.
    pub command_descriptions: bool,
    pub suggestions_at_command_line: bool,
    /// The kinds the suggestion list leaves out, by their bits.
    pub suggestion_kinds_hidden: u16,
    /// Show the command line only on the active tab (move it into active detached drawing windows).
    pub command_line_follow_active_tab: bool,
    /// COMMANDLINEOPACITY: command-line panel opacity in percent.
    pub command_line_opacity: u8,
    /// Command line font family ("" = interface font) and size in pixels.
    pub command_line_font: String,
    pub command_line_font_size: u16,
    /// MENUBAR: the pull-down menus show above the ribbon.
    pub show_menu_bar: bool,
    /// Where the pull-down menus show while MENUBAR is 1.
    pub menu_bar_position: crate::ui::menu_bar::MenuBarPosition,
    /// The ribbon shows (RIBBON / RIBBONCLOSE).
    pub show_ribbon: bool,
    /// Where the Quick Access Toolbar shows while the ribbon is open.
    pub qat_position: crate::ui::ribbon::QatPosition,
    /// STATUSBAR: the status bar shows.
    pub show_status_bar: bool,
    /// The ribbon's tabs and panels sit in its middle.
    pub ribbon_centered: bool,
    /// The mouse wheel over the ribbon steps through its tabs.
    pub ribbon_wheel_tabs: bool,
    pub animated_tips: bool,
    /// HPASSOC: new hatches follow their boundary objects.
    pub hatch_associative: bool,
    /// INSUNITSDEFSOURCE: the units of inserted content with INSUNITS 0.
    pub insunits_def_source: i16,
    /// INSUNITSDEFTARGET: the units of a drawing with INSUNITS 0.
    pub insunits_def_target: i16,
    /// ZOOMWHEEL: reverse the mouse-wheel zoom direction.
    pub zoom_wheel_reversed: bool,
    /// Drawings open with the 2D lock (PLANLOCK) on.
    pub plan_lock: bool,
    /// Drawings may use every server without a question.
    pub allow_all_servers: bool,
    /// The servers that drawings may use without a question.
    pub trusted_servers: Vec<String>,
    /// The server that is being typed to add.
    pub server_input: String,
    /// Which mouse gestures pan and orbit the model view.
    pub navigation_style: crate::ui::prefs::NavigationStyle,
    /// Scroll pans and Ctrl+scroll zooms (touchpads).
    pub touchpad_pan: bool,
    /// The numeric keypad's decimal key always types a decimal point.
    pub keypad_decimal_point: bool,
    /// How a typed length or angle is read (the "Typed numbers" section).
    pub typed_numbers: crate::entities::entry::EntryConventions,
    /// Interface scale in percent.
    pub ui_scale_percent: u16,
    /// ZOOMFACTOR. The slider sets the range the system variable has; the
    /// field beside it reaches `crate::ui::prefs::ZOOM_FACTOR_MAX`.
    pub zoom_factor: i32,
    /// TEXTEDITMODE: TEXTEDIT keeps prompting for the next object.
    pub texteditmode: bool,
    /// DIMCONTINUEMODE: continued dimensions inherit the base dimension's style.
    pub dimension_continue_mode: i16,
    /// QDIM extension-origin priority: 0 endpoints, 1 intersections.
    pub qdim_snap_priority: u8,
    /// ANNOAUTOSCALE, -4..=4. The sign is on/off; the magnitude selects which
    /// objects a newly added scale reaches.
    pub annotation_auto_scale: i8,
    /// Polar tracking increment in degrees.
    pub polar_increment_deg: f32,
    /// The AutoSnap Magnet: the crosshairs lock onto an object snap point.
    pub autosnap_magnet: bool,
    /// NAVVCUBE: show the navigation cube.
    pub show_viewcube: bool,
    pub viewcube_follows_ucs: bool,
    /// UCSICON: show the UCS icon.
    pub show_ucs_icon: bool,
    /// UCSICON ORigin: draw it at the origin rather than the corner.
    pub ucs_icon_at_origin: bool,
    /// SHORTCUTMENU: what a right-click in the drawing area does.
    pub right_click_mode: RightClickMode,
    /// SHORTCUTMENUDURATION: time-sensitive hold threshold, ms.
    pub right_click_hold_ms: i32,
    /// The right-click menu's submenus open beside it, not inside it.
    pub context_submenus_beside: bool,
    // ── Quad cursor menu ───────────────────────────────────────────────────
    // The quad's own display options (docs/quad-menu.md §3.7), wired to
    // `Message::QuadOption` like every other row of this page.
    /// QUAD: the quad cursor menu exists at all.
    pub quad_on: bool,
    /// QUADDISPLAY: hovering an entity offers the quad.
    pub quad_on_hover: bool,
    /// QUADDISPLAY: a selection set offers the quad.
    pub quad_on_select: bool,
    /// QUADDISPLAY: a targetless right-click opens the No Selection quad.
    pub quad_on_right_click: bool,
    /// QUADDISPLAY: hovering is suppressed while something is selected.
    pub quad_suppress_hover_when_selection: bool,
    /// QUADWIDTH: columns of the expanded quad.
    pub quad_width: u8,
    /// QUADCOMMANDLAUNCH: right-click over an entity launches its default
    /// command directly.
    pub quad_command_launch: bool,
    /// Hover dwell before the quad appears, ms.
    pub quad_hover_delay_ms: u64,
    /// Open the Plot / Page Setup dialog for every new layout.
    pub page_setup_on_new_layout: bool,
}

/// A Files-page location the user may move elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovableFolder {
    Fonts,
    PlotStyles,
    Support,
}

/// The locations the Files page lists.
///
/// `None` where the platform could not give one — the row then says so and
/// its button is disabled rather than opening nothing.
#[derive(Clone, Default)]
pub struct Folders {
    pub config: Option<String>,
    pub plot_styles: Option<String>,
    pub plugins: Option<String>,
    pub autosave: Option<String>,
    /// Where `.shx` / `.ttf` fonts dropped in by the user (or downloaded for
    /// a drawing) are found.
    pub fonts: Option<String>,
    /// Where `.acb` colour books are kept and loaded ones copied to.
    pub color_books: Option<String>,
    /// The fonts / plot styles folder was chosen in Options.
    pub fonts_moved: bool,
    pub plot_styles_moved: bool,
    /// The user's support files folders, in search order.
    pub support: Vec<String>,
    /// Where NEW looks for drawing templates.
    pub templates: Option<String>,
}

/// Values read from the current drawing's header rather than from preferences.
///
/// These are saved in the DWG, so they follow the drawing rather than the
/// application — the page labels them as such. `available` is false when no
/// drawing is open and the controls are not drawn at all.
#[derive(Clone, Copy)]
pub struct DrawingPrefs {
    pub available: bool,
    /// ISOLINES.
    pub isolines: i16,
    /// DISPSILH.
    pub display_silhouette: bool,
    /// SURFU / SURFV.
    pub surface_u: i16,
    pub surface_v: i16,
    /// SURFTYPE: 5, 6 or 8.
    pub surface_type: i16,
    /// SOLIDHIST.
    pub record_solid_history: bool,
    /// SHOWHIST, 0..=2.
    pub show_solid_history: i16,
}

/// The Selection-card settings that live on `UserSettings` rather than on the
/// model-space theme.
///
#[derive(Clone, Copy)]
pub struct SelectionPrefs {
    /// PICKBOX, 0..=50.
    pub pick_box: i32,
    /// APERTURE: object-snap capture radius in pixels.
    pub aperture: i32,
    /// PICKADD: true = a click adds to the selection.
    pub pick_add: bool,
    pub pick_drag_mode: u8,
    /// SCALEPICKMODE.
    pub scale_pick_mode: u8,
    pub pick_auto: u8,
    pub pick_first: bool,
    /// GRIPOBJLIMIT, 0..=32767; 0 = no limit.
    pub grip_object_limit: i32,
    /// Selection cycling: a click where objects overlap opens a picker.
    pub selection_cycling: bool,
    pub rollover: RolloverPrefs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Labelled<T> {
    value: T,
    label: String,
}

impl<T> fmt::Display for Labelled<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

/// The choices of a list, each with its translated label.
fn labelled<T>(choices: Vec<(T, &str)>) -> Vec<Labelled<T>> {
    choices
        .into_iter()
        .map(|(value, label)| Labelled {
            value,
            label: crate::t!(label).into_owned(),
        })
        .collect()
}

/// A list of the insertion units (INSUNITS codes) for INSUNITSDEFSOURCE and
/// INSUNITSDEFTARGET: the units of the Drawing Units dialog, and the current
/// code when SETVAR gave one that the list does not offer.
fn insertion_unit_list<'a>(current: i16, message: fn(i16) -> OptionsMsg) -> Element<'a, Message> {
    let mut codes: Vec<i16> = crate::modules::draw::units::all()
        .map(|(code, _)| code)
        .collect();
    if !codes.contains(&current) {
        codes.push(current);
    }
    let choices = codes
        .into_iter()
        .map(|code| Labelled {
            value: code,
            label: crate::i18n::translate(crate::modules::draw::units::label(code)).into_owned(),
        })
        .collect::<Vec<_>>();
    let selected = choices
        .iter()
        .find(|choice| choice.value == current)
        .cloned();
    crate::ui::dropdown_list::pick_list(selected, choices, |choice| choice.label.clone())
        .style(crate::ui::style::panel_look::choice_style)
        .menu_style(crate::ui::style::panel_look::choice_menu)
        .text_size(crate::ui::style::panel_look::CHOICE_TEXT)
        .padding(crate::ui::style::panel_look::CHOICE_PADDING)
        .on_select(move |choice| Message::Options(message(choice.value)))
        .width(CONTROL_WIDTH)
        .into()
}

/// A colour swatch that opens the Select Color panel when clicked.
///
/// The swatch sits beside the hex field rather than replacing it: typing
/// `#1E1E1E` stays the fastest way to reproduce an exact colour, while the
/// panel is for choosing one by eye.
fn color_swatch<'a>(target: crate::ui::messages::UiColor, [r, g, b]: [u8; 3]) -> Element<'a, Message> {
    button(pl::swatch_chip(iced::Color::from_rgb8(r, g, b)))
        .on_press(Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
            crate::ui::messages::ColorPickTarget::Interface(target),
            document::types::Color::Rgb { r, g, b },
        )))
        .padding([6, 8])
        .style(pl::field_button)
        .into()
}

/// A `#RRGGBB` field beside its swatch, on the right of a settings row.
fn color_control<'a>(
    swatch: Element<'a, Message>,
    field: text_input::TextInput<'a, Message>,
) -> Element<'a, Message> {
    row![swatch, field.font(iced::Font::MONOSPACE).width(140)]
        .spacing(8)
        .align_y(iced::Center)
        .into()
}

#[allow(clippy::too_many_arguments)]
pub fn view_window<'a>(
    (default_save_format, save_format_plugin): (&'static str, Option<&'a str>),
    file_assoc_enabled: bool,
    show_constraint_values: bool,
    ui_theme: &'a UiThemeConfig,
    theme_color_inputs: &'a [String; 6],
    language: crate::i18n::Language,
    active_tab: OptionsTab,
    search: &'a str,
    cursor_size: i32,
    selection: SelectionPrefs,
    prefs: AppPrefs,
    spacemouse: Vec<Section<'a>>,
    graphics: Vec<Section<'a>>,
    snap_angle_input: &'a str,
    zoom_factor_input: &'a str,
    drawing_prefs: DrawingPrefs,
    folders: Folders,
    qnew_template: &'a str,
    review_note_name: &'a str,
    cursor_type: CursorType,
    crosshair_color: Option<[u8; 3]>,
    crosshair_color_input: &'a str,
    snap_marker_color: Option<[u8; 3]>,
    snap_marker_color_input: &'a str,
    command_text_color: Option<[u8; 3]>,
    command_text_color_input: &'a str,
    lineweight_display_scale: i32,
    lineweight_display: bool,
    line_smoothing: bool,
    lineweights_always: bool,
    model_space: &'a crate::ui::prefs::ModelSpaceThemeConfig,
    model_bg_input: &'a str,
    paper_bg_input: &'a str,
    desk_bg_input: &'a str,
    dirty: bool,
    restore_confirm: bool,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    // While searching every page is built, so the search can look at all of
    // them; otherwise only the page that shows.
    let searching = !search.trim().is_empty();
    let want = |tab: OptionsTab| searching || tab == active_tab;

    let theme_options = crate::ui::prefs::all_themes()
        .iter()
        .map(ToString::to_string)
        .chain(std::iter::once("Custom".to_string()))
        .map(|value| Labelled {
            label: match value.as_str() {
                "Light" => crate::t!("Light").into_owned(),
                "Dark" => crate::t!("Dark").into_owned(),
                "Custom" => crate::t!("Custom").into_owned(),
                _ => value.clone(),
            },
            value,
        })
        .collect::<Vec<_>>();
    let selected_theme = theme_options
        .iter()
        .find(|choice| choice.value == ui_theme.name)
        .cloned();

    let language_options = crate::i18n::Language::ALL
        .into_iter()
        .map(|value| Labelled {
            label: value.label(),
            value,
        })
        .collect::<Vec<_>>();
    let selected_language = language_options
        .iter()
        .find(|choice| choice.value == language)
        .cloned();

    let cursor_options = CursorType::ALL
        .into_iter()
        .map(|value: CursorType| Labelled {
            label: crate::t!(value.label()).into_owned(),
            value,
        })
        .collect::<Vec<_>>();
    let selected_cursor = cursor_options
        .iter()
        .find(|choice| choice.value == cursor_type)
        .cloned();

    let right_click_options = RightClickMode::ALL
        .into_iter()
        .map(|value: RightClickMode| Labelled {
            label: crate::t!(value.label()).into_owned(),
            value,
        })
        .collect::<Vec<_>>();
    let selected_right_click = right_click_options
        .iter()
        .find(|choice| choice.value == prefs.right_click_mode)
        .cloned();

    // Changes show at once but are committed by OK / Apply; Cancel and the
    // window's × put them back without asking.
    let ok = pl::primary_button(
        crate::t!("OK"),
        Some(crate::ui::style::form::on_enter(Message::Options(
            OptionsMsg::Ok,
        ))),
    );
    let apply = pl::secondary_button(
        crate::t!("Apply"),
        dirty.then_some(Message::Options(OptionsMsg::Apply)),
    );
    let cancel = pl::secondary_button(
        crate::t!("Cancel"),
        Some(Message::Options(OptionsMsg::Close)),
    );
    let restore = pl::secondary_button(
        crate::t!("Restore Defaults"),
        Some(Message::Options(OptionsMsg::RestoreAsk)),
    );

    let general = if want(OptionsTab::General) {
        vec![
            Section::new(
                crate::tr!("options", "language-section"),
                vec![Setting::new(
                    crate::tr!("options", "language-label"),
                    crate::ui::dropdown_list::pick_list(
                        selected_language,
                        language_options,
                        |choice| choice.label.clone(),
                    ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                    .on_select(|choice| Message::Options(OptionsMsg::LanguageChanged(choice.value)))
                    .width(CONTROL_WIDTH),
                )],
            )
            .restores(OptionsSection::Language),
            Section::new(
                crate::t!("Applications"),
                vec![
                    Setting::new(
                        crate::t!("Plugins"),
                        row_button(
                            crate::t!("Plugins…"),
                            Some(Message::Plugin(PluginMsg::ManagerOpen)),
                        ),
                    )
                    .desc(crate::t!("Installed plugins and their sources")),
                    Setting::new(
                        crate::t!("Check for updates at startup"),
                        switch(prefs.check_updates_at_startup).on_toggle(|v0| {
                            Message::Options(OptionsMsg::CheckUpdatesAtStartupChanged(v0))
                        }),
                    ),
                    Setting::new(
                        crate::t!("Install updates automatically"),
                        switch(prefs.install_updates_automatically).on_toggle(|v0| {
                            Message::Options(OptionsMsg::InstallUpdatesAutomaticallyChanged(v0))
                        }),
                    )
                    .desc(crate::t!(
                        "A newer release is put in place and opens at the next start"
                    )),
                    Setting::new(
                        crate::t!("Customize User Interface"),
                        row_button(
                            crate::t!("Customize User Interface…"),
                            Some(Message::Ribbon(RibbonMsg::CustomizeOpen)),
                        ),
                    )
                    .desc(crate::t!(
                        "Ribbon panels, your commands, keyboard shortcuts and command aliases"
                    )),
                ],
            )
            .restores(OptionsSection::Applications),
            Section::new(
                crate::t!("Plotting"),
                vec![
                    Setting::new(
                        crate::t!("Plot and page setup"),
                        row_button(
                            crate::t!("Plot and Page Setup…"),
                            Some(Message::Plot(PlotMsg::DialogOpen)),
                        ),
                    )
                    .desc(crate::t!("Plot device, paper, scale and plot styles")),
                    Setting::new(
                        crate::t!("Show the page setup for new layouts"),
                        switch(prefs.page_setup_on_new_layout).on_toggle(|v0| {
                            Message::Options(OptionsMsg::PageSetupOnNewLayoutChanged(v0))
                        }),
                    ),
                ],
            )
            .restores(OptionsSection::Plotting),
            #[cfg(not(target_arch = "wasm32"))]
            Section::new(
                crate::tr!("options", "settings-file"),
                vec![Setting::new(
                    crate::tr!("options", "settings-file-label"),
                    row![
                        row_button(
                            crate::tr!("options", "settings-export"),
                            Some(Message::Options(OptionsMsg::ExportSettings)),
                        ),
                        row_button(
                            crate::t!("Import…"),
                            Some(Message::Options(OptionsMsg::ImportSettings)),
                        ),
                    ]
                    .spacing(6),
                )
                .desc(crate::tr!("options", "settings-file-help"))],
            ),
        ]
    } else {
        Vec::new()
    };

    // Saving preferences, gathered onto one page. The format and the file
    // association were on General, which had become a page of three unrelated
    // controls; the autosave interval and the backup toggle have existed since
    // #205 with no control at all.
    let open_and_save = if want(OptionsTab::OpenAndSave) {
        let transmittal_layout_options = vec![
            Labelled {
                value: crate::io::transmit::TransmittalLayout::Preserve,
                label: crate::tr!("options", "transmittal-layout-preserve"),
            },
            Labelled {
                value: crate::io::transmit::TransmittalLayout::Structured,
                label: crate::tr!("options", "transmittal-layout-structured"),
            },
            Labelled {
                value: crate::io::transmit::TransmittalLayout::Flat,
                label: crate::tr!("options", "transmittal-layout-flat"),
            },
        ];
        let selected_transmittal_layout = transmittal_layout_options
            .iter()
            .find(|choice| choice.value == prefs.transmittal_layout)
            .cloned();
        vec![
            Section::new(
                crate::t!("Files"),
                vec![
                    Setting::new(
                        crate::tr!("options", "default-save-format-label"),
                        crate::ui::dropdown_list::pick_list(
                            Some(default_save_format),
                            crate::io::drawing_save_formats(),
                            |value| value.to_string(),
                        ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                        .on_select(|format: &str| {
                            Message::Options(OptionsMsg::DefaultSaveFormatChanged(format.to_string()))
                        })
                        .width(CONTROL_WIDTH),
                    )
                    .desc(match save_format_plugin {
                        Some(plugin) => crate::tr!("options", "default-save-format-plugin", plugin = plugin),
                        None => crate::tr!("options", "default-save-format-help"),
                    }),
                    Setting::new(
                        crate::t!("Open .dwg and .dxf files with Open CAD Studio"),
                        switch(file_assoc_enabled).on_toggle(|v0| Message::Options(OptionsMsg::FileAssocChanged(v0))),
                    )
                    .desc(crate::t!(
                        "Also installs the application and file-type icons the desktop shows."
                    )),
                    Setting::new(
                        crate::t!(
                            "Show values and parameter names on constraint markers"
                        ),
                        switch(show_constraint_values)
                            .on_toggle(|v0| Message::Options(OptionsMsg::ShowConstraintValuesChanged(v0))),
                    )
                    .desc(crate::t!(
                        "On by default. Turn off to show just the constraint glyph in the viewport — \
                         enough to see that a constraint is present — without the driven value or named \
                         parameter text covering nearby geometry."
                    )),
                    Setting::new(
                        crate::tr!("options", "app-menu-recent"),
                        switch(prefs.app_menu_recent)
                            .on_toggle(|v0| Message::Options(OptionsMsg::AppMenuRecentChanged(v0))),
                    ),
                    Setting::new(
                        crate::tr!("options", "start-recent"),
                        switch(prefs.start_recent)
                            .on_toggle(|v0| Message::Options(OptionsMsg::StartRecentChanged(v0))),
                    ),
                    Setting::new(
                        crate::tr!("options", "start-recent-centre"),
                        switch(prefs.start_recent_centre).on_toggle(|v0| {
                            Message::Options(OptionsMsg::StartRecentCentreChanged(v0))
                        }),
                    ),
                    Setting::new(
                        crate::tr!("options", "start-tutorials"),
                        switch(prefs.start_tutorials)
                            .on_toggle(|v0| Message::Options(OptionsMsg::StartTutorialsChanged(v0))),
                    ),
                    Setting::new(
                        crate::tr!("options", "start-discussions"),
                        switch(prefs.start_discussions).on_toggle(|v0| {
                            Message::Options(OptionsMsg::StartDiscussionsChanged(v0))
                        }),
                    ),
                ],
            )
            .restores(OptionsSection::OpenFiles),
            Section::new(
                crate::t!("File Safety"),
                vec![
                    Setting::new(
                        crate::t!("Automatic save"),
                        slider_value(
                            slider(
                                0..=120,
                                prefs.savetime_min.clamp(0, 120),
                                |v0| Message::Save(SaveMsg::TimeChanged(v0))
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(1),
                            if prefs.savetime_min <= 0 {
                                crate::t!("Off").into_owned()
                            } else {
                                format!("{} min", prefs.savetime_min)
                            },
                        ),
                    )
                    .var("SAVETIME")
                    .desc(crate::t!(
                        "Minutes between recovery saves to a .sv$ file; 0 turns it off (SAVETIME)."
                    )),
                    Setting::new(
                        crate::t!(
                            "Keep a .bak copy when overwriting a drawing (ISAVEBAK)"
                        ),
                        switch(prefs.backup_on_save)
                            .on_toggle(|v0| Message::Options(OptionsMsg::BackupOnSaveChanged(v0))),
                    )
                    .var("ISAVEBAK"),
                    Setting::new(
                        crate::t!("Missing fonts"),
                        switch(prefs.check_missing_fonts)
                            .on_toggle(|v0| Message::Options(OptionsMsg::CheckMissingFontsChanged(v0))),
                    ),
                    Setting::new(
                        crate::tr!("options", "transmittal-layout-label"),
                        crate::ui::dropdown_list::pick_list(
                            selected_transmittal_layout,
                            transmittal_layout_options,
                            |choice: &Labelled<crate::io::transmit::TransmittalLayout>| choice.label.clone(),
                        ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                        .on_select(|choice: Labelled<crate::io::transmit::TransmittalLayout>| {
                            Message::Options(OptionsMsg::TransmittalLayoutChanged(choice.value))
                        })
                        .width(CONTROL_WIDTH),
                    )
                    .desc(crate::tr!("options", "transmittal-layout-help")),
                ],
            )
            .restores(OptionsSection::FileSafety),
            servers::section(&prefs),
        ]
    } else {
        Vec::new()
    };

    let color_choice_options = [
        (0u8, "0: Theme Default"),
        (1, "1: Red"),
        (2, "2: Yellow"),
        (3, "3: Green"),
        (4, "4: Cyan"),
        (5, "5: Blue"),
        (6, "6: Magenta"),
        (7, "7: White/Black"),
    ]
    .into_iter()
    .map(|(value, label)| Labelled {
        value,
        label: crate::t!(label).into_owned(),
    })
    .collect::<Vec<_>>();
    // The listed choice for an ACI value, or the bare number.
    let color_choice = |value: u8| {
        color_choice_options
            .iter()
            .find(|c| c.value == value)
            .cloned()
            .unwrap_or_else(|| Labelled {
                value,
                label: format!("ACI {value}"),
            })
    };

    let display = if want(OptionsTab::Display) {
        let palette = ui_theme.palette.to_iced();
        let colors = [
            (
                crate::tr!("options", "color-background"),
                palette.background,
            ),
            (crate::tr!("options", "color-text"), palette.text),
            (crate::tr!("options", "color-primary"), palette.primary),
            (crate::tr!("options", "color-success"), palette.success),
            (crate::tr!("options", "color-warning"), palette.warning),
            (crate::tr!("options", "color-danger"), palette.danger),
        ];

        let mut theme_rows = vec![Setting::new(
            crate::tr!("options", "theme-label"),
            crate::ui::dropdown_list::pick_list(selected_theme, theme_options, |choice| {
                choice.label.clone()
            }).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
            .on_select(|choice| Message::Options(OptionsMsg::ThemeChanged(choice.value)))
            .width(CONTROL_WIDTH),
        )
        .desc(crate::tr!("options", "theme-help"))];
        for (index, (label, color)) in colors.into_iter().enumerate() {
            let [r, g, bl, _] = color.into_rgba8();
            let swatch = color_swatch(crate::ui::messages::UiColor::Theme(index), [r, g, bl]);
            theme_rows.push(Setting::new(
                label,
                color_control(
                    swatch,
                    text_input("#RRGGBB", theme_color_inputs[index].as_str()).style(crate::ui::style::panel_look::input_style).size(13).padding([6, 10]).on_input(
                        move |value| Message::Options(OptionsMsg::ThemeColorChanged(index, value)),
                    ),
                ),
            ));
        }
        theme_rows.push(Setting::new(
            crate::tr!("options", "exact-icon-colors"),
            switch(ui_theme.exact_icon_colors)
                .on_toggle(|on| Message::Options(OptionsMsg::ExactIconColorsChanged(on))),
        ));
        // A list, not a slider: the dialog rescales under the cursor as the
        // value changes, which would drag a slider along with it.
        theme_rows.push(Setting::new(
            crate::t!("Interface scale"),
            crate::ui::dropdown_list::pick_list(
                Some(format!("{}%", prefs.ui_scale_percent)),
                (75u16..=200)
                    .step_by(5)
                    .map(|p| format!("{p}%"))
                    .collect::<Vec<_>>(),
                |label: &String| label.clone(),
            ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
            .on_select(|label: String| {
                Message::Options(OptionsMsg::UiScaleChanged(
                    label.trim_end_matches('%').parse().unwrap_or(100),
                ))
            })
            .width(CONTROL_WIDTH),
        ));

        let model_bg_rgb = model_space
            .custom_bg
            .unwrap_or(crate::ui::prefs::CLASSIC_CAD_DARK_BG);
        let paper_bg_rgb = model_space
            .custom_paper_bg
            .unwrap_or(crate::ui::prefs::DEFAULT_PAPER_BG);
        let desk_bg_rgb = model_space
            .custom_desk_bg
            .unwrap_or(crate::ui::prefs::DEFAULT_DESK_BG);
        let mode_options = crate::ui::prefs::ModelSpaceMode::ALL
            .into_iter()
            .map(|value| Labelled {
                label: crate::t!(value.label()).into_owned(),
                value,
            })
            .collect::<Vec<_>>();
        let selected_mode = mode_options
            .iter()
            .find(|choice| choice.value == model_space.mode)
            .cloned();

        let mut model_rows = vec![Setting::new(
            crate::t!("Canvas mode"),
            crate::ui::dropdown_list::pick_list(selected_mode, mode_options, |choice| choice
                .label
                .clone(),).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
            .on_select(|choice| Message::Options(OptionsMsg::ModelSpaceModeChanged(choice.value)))
            .width(CONTROL_WIDTH),
        )
        .desc(match model_space.mode {
            crate::ui::prefs::ModelSpaceMode::MatchTheme => {
                crate::t!("Canvas background, grid, and default line colors automatically adapt to the active theme.")
            }
            crate::ui::prefs::ModelSpaceMode::ClassicDark => {
                crate::t!("Model space canvas remains locked to classic CAD dark charcoal (#212830).")
            }
            crate::ui::prefs::ModelSpaceMode::Custom => {
                crate::t!("Custom background colors set above are applied to Model and Paper space.")
            }
        })];
        if model_space.mode == crate::ui::prefs::ModelSpaceMode::Custom {
            model_rows.push(Setting::new(
                crate::t!("Model background"),
                color_control(
                    color_swatch(crate::ui::messages::UiColor::ModelBackground, model_bg_rgb),
                    text_input("#RRGGBB", model_bg_input).style(crate::ui::style::panel_look::input_style).size(13).padding([6, 10])
                        .on_input(|v0| Message::Options(OptionsMsg::ModelSpaceBgChanged(v0))),
                ),
            ));
        }
        model_rows.push(Setting::new(
            crate::t!("Paper background"),
            color_control(
                color_swatch(crate::ui::messages::UiColor::PaperBackground, paper_bg_rgb),
                text_input("#RRGGBB", paper_bg_input).style(crate::ui::style::panel_look::input_style).size(13).padding([6, 10])
                    .on_input(|v0| Message::Options(OptionsMsg::PaperSpaceBgChanged(v0))),
            ),
        ));
        model_rows.push(Setting::new(
            crate::t!("Desk surround"),
            color_control(
                color_swatch(crate::ui::messages::UiColor::DeskBackground, desk_bg_rgb),
                text_input("#RRGGBB", desk_bg_input).style(crate::ui::style::panel_look::input_style).size(13).padding([6, 10])
                    .on_input(|v0| Message::Options(OptionsMsg::DeskSpaceBgChanged(v0))),
            ),
        ));
        model_rows.push(Setting::new(
            crate::t!("Grid opacity"),
            slider_value(
                slider(5..=100, model_space.grid_opacity.clamp(5, 100), |v0| {
                    Message::Options(OptionsMsg::GridOpacityChanged(v0))
                }).style(crate::ui::style::panel_look::slider_style)
                .step(1),
                format!("{}%", model_space.grid_opacity.clamp(5, 100)),
            ),
        ));
        let major_opacity = model_space.resolve_grid_major_opacity();
        model_rows.push(Setting::new(
            crate::t!("Major grid line opacity"),
            slider_value(
                slider(5..=100, major_opacity, |v0| {
                    Message::Options(OptionsMsg::GridMajorOpacityChanged(v0))
                }).style(crate::ui::style::panel_look::slider_style)
                .step(1),
                format!("{major_opacity}%"),
            ),
        ));
        let axis_opacity = model_space.grid_axis_opacity.clamp(5, 100);
        model_rows.push(Setting::new(
            crate::t!("Grid axis line opacity"),
            slider_value(
                slider(5..=100, axis_opacity, |v0| {
                    Message::Options(OptionsMsg::GridAxisOpacityChanged(v0))
                }).style(crate::ui::style::panel_look::slider_style)
                .step(1),
                format!("{axis_opacity}%"),
            ),
        ));

        let crosshair_swatch = color_swatch(
            crate::ui::messages::UiColor::Crosshair,
            crosshair_color.unwrap_or([255, 255, 255]),
        );
        let command_swatch = color_swatch(
            crate::ui::messages::UiColor::CommandText,
            command_text_color.unwrap_or([220, 220, 220]),
        );
        let snap_swatch = color_swatch(
            crate::ui::messages::UiColor::SnapMarker,
            snap_marker_color.unwrap_or([255, 230, 26]),
        );

        // Window Elements: the same choices as Interface Settings.
        use crate::ui::menu_bar::MenuBarPosition;
        use crate::ui::ribbon::QatPosition;
        let menu_bar_positions: Vec<Labelled<MenuBarPosition>> =
            [MenuBarPosition::TitleBar, MenuBarPosition::OwnRow]
                .into_iter()
                .map(|value| Labelled {
                    value,
                    label: crate::ui::interface_settings::menu_bar_position_label(value),
                })
                .collect();
        let selected_menu_bar_position = menu_bar_positions
            .iter()
            .find(|choice| choice.value == prefs.menu_bar_position)
            .cloned();
        let qat_positions: Vec<Labelled<QatPosition>> = [
            QatPosition::TitleBar,
            QatPosition::BeforeTabs,
            QatPosition::BelowRibbon,
        ]
        .into_iter()
        .map(|value| Labelled {
            value,
            label: crate::ui::interface_settings::qat_position_label(value),
        })
        .collect();
        let selected_qat_position = qat_positions
            .iter()
            .find(|choice| choice.value == prefs.qat_position)
            .cloned();

        // The interface font first (stored as ""), then the installed
        // families.
        let default_label = crate::t!("Interface font").into_owned();
        let mut families = vec![default_label.clone()];
        families.extend(crate::scene::text::sysfont::picker_families());
        let selected_family = if prefs.command_line_font.is_empty() {
            default_label.clone()
        } else {
            prefs.command_line_font.clone()
        };

        vec![
            Section::new(crate::tr!("options", "theme-section"), theme_rows).restores(OptionsSection::Theme),
            Section::new(crate::t!("Model Space Appearance"), model_rows).restores(OptionsSection::ModelSpace),
            Section::new(
                crate::t!("Crosshair"),
                vec![
                    Setting::new(
                        crate::t!("Crosshair size"),
                        slider_value(
                            slider(1..=100, cursor_size.clamp(1, 100), |v0| {
                                Message::Options(OptionsMsg::CursorSizeChanged(v0))
                            }).style(crate::ui::style::panel_look::slider_style)
                            .step(1),
                            format!("{}%", cursor_size.clamp(1, 100)),
                        ),
                    )
                    .var("CURSORSIZE"),
                    Setting::new(
                        crate::t!("Cursor type"),
                        crate::ui::dropdown_list::pick_list(
                            selected_cursor,
                            cursor_options,
                            |choice| choice.label.clone(),
                        ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                        .on_select(|choice| Message::Options(OptionsMsg::CursorTypeChanged(choice.value)))
                        .width(CONTROL_WIDTH),
                    ),
                    Setting::new(
                        crate::t!("Crosshair color"),
                        color_control(
                            crosshair_swatch,
                            text_input(crate::t!("#RRGGBB or blank").as_ref(), crosshair_color_input).style(crate::ui::style::panel_look::input_style).size(13).padding([6, 10])
                                .on_input(|v0| Message::Options(OptionsMsg::CrosshairColorChanged(v0))),
                        ),
                    ),
                    Setting::new(
                        crate::t!("Snap marker color"),
                        color_control(
                            snap_swatch,
                            text_input(crate::t!("#RRGGBB or blank").as_ref(), snap_marker_color_input).style(crate::ui::style::panel_look::input_style).size(13).padding([6, 10])
                                .on_input(|v0| Message::Snap(SnapMsg::MarkerColorChanged(v0))),
                        ),
                    ),
                    Setting::new(
                        crate::t!("Command line text color"),
                        color_control(
                            command_swatch,
                            text_input(crate::t!("#RRGGBB or blank").as_ref(), command_text_color_input).style(crate::ui::style::panel_look::input_style).size(13).padding([6, 10])
                                .on_input(|v0| Message::Options(OptionsMsg::CommandTextColorChanged(v0))),
                        ),
                    ),
                    Setting::note(crate::t!("Leave the color blank to keep automatic viewport contrast.")),
                ],
            )
            .restores(OptionsSection::Crosshair),
            Section::new(
                crate::t!("Fade"),
                vec![Setting::new(
                    crate::t!("Xref fading"),
                    row![
                        switch(prefs.xref_fade > 0)
                            .on_toggle(|_| Message::Xref(XrefMsg::FadeToggle)),
                        slider_value(
                            slider(
                                0..=90u8,
                                prefs.xref_fade.unsigned_abs().min(90) as u8,
                                |v0| Message::Xref(XrefMsg::FadeSlide(v0)),
                            )
                            .on_release(Message::Xref(XrefMsg::FadeCommit))
                            .style(crate::ui::style::panel_look::slider_style)
                            .step(1u8),
                            format!("{}%", prefs.xref_fade.unsigned_abs().min(90)),
                        ),
                    ]
                    .spacing(8)
                    .align_y(iced::Center),
                )
                .var("XDWGFADECTL")],
            )
            .restores(OptionsSection::Fade),
            Section::new(
                crate::t!("Lineweight"),
                vec![
                    Setting::new(
                        crate::t!("Show Lineweight"),
                        switch(lineweight_display)
                            .on_toggle(|_| Message::StatusBar(StatusBarMsg::ToggleLineweightDisplay)),
                    )
                    .var("LWDISPLAY"),
                    Setting::new(
                        crate::t!("Show lineweights in every drawing"),
                        switch(lineweights_always)
                            .on_toggle(|on| Message::Options(OptionsMsg::LineweightsAlwaysChanged(on))),
                    ),
                    Setting::new(
                        crate::t!("Smooth lines"),
                        switch(line_smoothing).on_toggle(|on| Message::Options(OptionsMsg::LineSmoothingChanged(on))),
                    )
                    .var("LINESMOOTHING"),
                    Setting::new(
                        crate::t!("Model display scale"),
                        slider_value(
                            slider(
                                25..=200,
                                lineweight_display_scale.clamp(25, 200),
                                |v0| Message::Options(OptionsMsg::LineweightDisplayScaleChanged(v0)),
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(1),
                            format!("{}%", lineweight_display_scale.clamp(25, 200)),
                        ),
                    )
                    .desc(crate::t!("Changes the on-screen width in Model without affecting plotted output.")),
                    Setting::new(
                        crate::t!("Fill TrueType glyphs (TEXTFILL)"),
                        switch(prefs.textfill).on_toggle(|v0| Message::Options(OptionsMsg::TextFillChanged(v0))),
                    )
                    .var("TEXTFILL"),
                ],
            )
            .restores(OptionsSection::Lineweight),
            Section::new(
                crate::t!("Window Elements"),
                [
                    Setting::new(
                        crate::t!("Show the menu bar (MENUBAR)"),
                        switch(prefs.show_menu_bar).on_toggle(|v0| Message::Options(OptionsMsg::MenuBarChanged(v0))),
                    )
                    .var("MENUBAR"),
                    Setting::new(
                        crate::tr!("interface-settings", "menu-bar-position-label"),
                        crate::ui::dropdown_list::pick_list(
                            selected_menu_bar_position,
                            menu_bar_positions,
                            |choice| choice.label.clone(),
                        ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                        .on_select(|choice| Message::Options(OptionsMsg::MenuBarPositionChanged(choice.value)))
                        .width(CONTROL_WIDTH),
                    ),
                    Setting::new(
                        crate::t!("Show the ribbon (RIBBON / RIBBONCLOSE)"),
                        switch(prefs.show_ribbon).on_toggle(|v0| Message::Ribbon(RibbonMsg::VisibleChanged(v0))),
                    )
                    .var("RIBBON / RIBBONCLOSE"),
                    Setting::new(
                        crate::tr!("interface-settings", "qat-position-label"),
                        crate::ui::dropdown_list::pick_list(
                            selected_qat_position,
                            qat_positions,
                            |choice| choice.label.clone(),
                        ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                        .on_select(|choice| Message::Options(OptionsMsg::QatPositionChanged(choice.value)))
                        .width(CONTROL_WIDTH),
                    ),
                    Setting::new(
                        crate::tr!("interface-settings", "show-status-bar"),
                        switch(prefs.show_status_bar)
                            .on_toggle(|v0| Message::Options(OptionsMsg::StatusBarChanged(v0))),
                    )
                    .var("STATUSBAR"),
                    Setting::new(
                        crate::tr!("ribbon-menu", "center-ribbon"),
                        switch(prefs.ribbon_centered).on_toggle(|v0| Message::Ribbon(RibbonMsg::CenteredChanged(v0))),
                    ),
                    Setting::new(
                        crate::tr!("ribbon-menu", "wheel-switches-tabs"),
                        switch(prefs.ribbon_wheel_tabs)
                            .on_toggle(|v0| Message::Ribbon(RibbonMsg::WheelTabsChanged(v0))),
                    ),
                    Setting::new(
                        crate::tr!("ribbon-menu", "animated-tips"),
                        switch(prefs.animated_tips)
                            .on_toggle(|v0| Message::Ribbon(RibbonMsg::AnimatedTipsChanged(v0))),
                    ),
                    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
                    Setting::new(
                        crate::t!("Remember the size of the main window"),
                        switch(prefs.remember_window)
                            .on_toggle(|v0| Message::Options(OptionsMsg::RememberWindowChanged(v0))),
                    )
                    .desc(crate::t!("Off, the program always opens maximized")),
                ]
                .into_iter()
                .collect(),
            )
            .restores(OptionsSection::WindowElements),
            Section::new(
                crate::t!("Command Line"),
                vec![
                    Setting::new(
                        crate::t!("Prompt lines"),
                        slider_value(
                            slider(
                                0..=50,
                                prefs.cliprompt_lines.clamp(0, 50),
                                |v0| Message::Options(OptionsMsg::ClipromptLinesChanged(v0)),
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(1),
                            prefs.cliprompt_lines.clamp(0, 50).to_string(),
                        ),
                    )
                    .var("CLIPROMPTLINES")
                    .desc(crate::t!(
                        "Temporary prompt lines shown above the command window (CLIPROMPTLINES)."
                    )),
                    Setting::new(
                        crate::t!("Suggest commands while typing"),
                        switch(prefs.autocomplete)
                            .on_toggle(|v0| Message::Options(OptionsMsg::AutocompleteChanged(v0))),
                    )
                    .var("AUTOCOMPLETEMODE")
                    .desc(crate::t!(
                        "List the matching commands and drawing names under the command line as you type. Off, a typed command name or alias runs as typed (AUTOCOMPLETEMODE)."
                    )),
                    Setting::new(
                        crate::t!("Kinds of matches in the list"),
                        suggestion_kinds(prefs.suggestion_kinds_hidden),
                    )
                    .changed(prefs.suggestion_kinds_hidden != 0)
                    .desc(crate::t!(
                        "The kinds the list under the command line shows. Without the commands, Enter runs what you typed."
                    )),
                    Setting::new(
                        crate::t!("Show command descriptions"),
                        switch(prefs.command_descriptions).on_toggle(|v0| {
                            Message::Options(OptionsMsg::CommandDescriptionsChanged(v0))
                        }),
                    )
                    .var("CMDDESCRIPTIONS")
                    .desc(crate::t!(
                        "Show a one-line description beside each command in the list under the command line. Off, the list shows the names only (CMDDESCRIPTIONS)."
                    )),
                    Setting::new(
                        crate::t!("List commands above the command line"),
                        switch(prefs.suggestions_at_command_line).on_toggle(|v0| {
                            Message::Options(OptionsMsg::SuggestionsAtCommandLineChanged(v0))
                        }),
                    )
                    .desc(crate::t!(
                        "With dynamic prompts on, list the matching commands above the command line while it is shown, also for what is typed in the drawing. Hide the command line (Ctrl+9) to list them at the cursor. Off, they are always listed at the cursor."
                    )),
                    #[cfg(not(target_arch = "wasm32"))]
                    Setting::new(
                        crate::t!("Show command line only on active tab"),
                        switch(prefs.command_line_follow_active_tab).on_toggle(|v0| {
                            Message::Options(OptionsMsg::CommandLineFollowActiveTabChanged(v0))
                        }),
                    )
                    .desc(crate::t!(
                        "Move the command line into the active detached drawing window and hide it from the main window while a detached tab is active. Off, the command line stays in the main window."
                    )),
                    Setting::new(
                        crate::t!("History fade time"),
                        slider_value(
                            slider(
                                0..=60000,
                                prefs.commandline_fade_ms.clamp(0, 60000),
                                |v0| Message::CommandLine(CommandLineMsg::FadeChanged(v0)),
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(250),
                            if prefs.commandline_fade_ms <= 0 {
                                crate::t!("Never").into_owned()
                            } else {
                                format!("{:.1} s", prefs.commandline_fade_ms as f32 / 1000.0)
                            },
                        ),
                    )
                    .var("COMMANDLINEFADETIME")
                    .desc(crate::t!(
                        "How long overlay history lines stay visible; 0 means never fade (COMMANDLINEFADETIME)."
                    )),
                    Setting::new(
                        crate::t!("Command line opacity"),
                        slider_value(
                            slider(
                                20..=100,
                                prefs.command_line_opacity.clamp(20, 100),
                                |v0| Message::CommandLine(CommandLineMsg::OpacityChanged(v0)),
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(5u8),
                            format!("{}%", prefs.command_line_opacity),
                        ),
                    ),
                    Setting::new(
                        crate::t!("Command line font"),
                        row![
                            crate::ui::dropdown_list::pick_list(Some(selected_family), families, |family| family.clone()).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                                .on_select(move |family| {
                                    Message::CommandLine(CommandLineMsg::FontChanged(if family == default_label {
                                        String::new()
                                    } else {
                                        family
                                    }))
                                })
                                .width(CONTROL_WIDTH - 70.0),
                            crate::ui::dropdown_list::pick_list(
                                Some(prefs.command_line_font_size),
                                (8..=24u16).collect::<Vec<_>>(),
                                |size| size.to_string(),
                            ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                            .on_select(|v0| Message::CommandLine(CommandLineMsg::FontSizeChanged(v0)))
                            .width(60),
                        ]
                        .spacing(10)
                        .align_y(iced::Center),
                    ),
                ],
            )
            .restores(OptionsSection::CommandLine),
        ]
    } else {
        Vec::new()
    };

    let selection_page = if want(OptionsTab::Selection) {
        let color_pick = |value: u8, on: fn(u8) -> Message| {
            crate::ui::dropdown_list::pick_list(
                Some(color_choice(value)),
                color_choice_options.clone(),
                |choice| choice.label.clone(),
            ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
            .on_select(move |choice| on(choice.value))
            .width(CONTROL_WIDTH)
        };
        // A colour that may also be any true colour: the quick list of index
        // colours, and beside it a swatch that opens the Select Color panel.
        // `fallback` is what the swatch shows for index 0 (the theme's own).
        let custom_pick = |value: u8,
                           rgb: Option<[u8; 3]>,
                           fallback: [u8; 3],
                           target: crate::ui::messages::UiColor,
                           on: fn(u8) -> Message|
         -> Element<'a, Message> {
            let shown = crate::ui::prefs::display_rgb(rgb, value).unwrap_or(fallback);
            let current = match rgb {
                Some([r, g, b]) => Labelled {
                    value,
                    label: format!("#{r:02X}{g:02X}{b:02X}"),
                },
                None => color_choice(value),
            };
            let list = crate::ui::dropdown_list::pick_list(
                Some(current),
                color_choice_options.clone(),
                |choice| choice.label.clone(),
            ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
            .on_select(move |choice| on(choice.value))
            .width(CONTROL_WIDTH - 50.0);
            let current_color = match (rgb, value) {
                (Some([r, g, b]), _) => document::types::Color::Rgb { r, g, b },
                (None, 0) => {
                    let [r, g, b] = shown;
                    document::types::Color::Rgb { r, g, b }
                }
                (None, index) => document::types::Color::Index(index),
            };
            let swatch = button(pl::swatch_chip(iced::Color::from_rgb8(shown[0], shown[1], shown[2])))
                .on_press(Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
                    crate::ui::messages::ColorPickTarget::Interface(target),
                    current_color,
                )))
                .padding([6, 8])
                .style(pl::field_button);
            row![list, swatch].spacing(8).align_y(iced::Center).into()
        };
        let rgb8 = |c: [f32; 4]| {
            [c[0], c[1], c[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
        };
        let selected_default = rgb8(crate::scene::model::wire_model::WireModel::SELECTED);
        let hover_default = rgb8(crate::scene::model::wire_model::WireModel::HOVER);
        let trim_default = rgb8(crate::scene::model::wire_model::WireModel::REMOVE);
        let grip_default = [128, 128, 128];
        vec![
            Section::new(
                crate::t!("Selection"),
                vec![
                    Setting::new(
                        crate::t!("Pick box size"),
                        slider_value(
                            slider(0..=50, selection.pick_box.clamp(0, 50), |v0| {
                                Message::Options(OptionsMsg::PickBoxChanged(v0))
                            }).style(crate::ui::style::panel_look::slider_style)
                            .step(1),
                            selection.pick_box.clamp(0, 50).to_string(),
                        ),
                    )
                    .var("PICKBOX")
                    .desc(crate::t!(
                        "Controls both the visible selection box and the click aperture."
                    )),
                    Setting::new(
                        crate::t!("Aperture size"),
                        slider_value(
                            slider(
                                crate::snap::MIN_OSNAP_RADIUS_PX as i32..=crate::snap::MAX_OSNAP_RADIUS_PX as i32,
                                selection.aperture,
                                |v0| Message::Options(OptionsMsg::ApertureChanged(v0)),
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(1),
                            selection.aperture.to_string(),
                        ),
                    )
                    .var("APERTURE")
                    .desc(crate::t!("How close, in pixels, the cursor must come to catch an object snap.")),
                ],
            )
            .restores(OptionsSection::Selection),
            Section::new(
                crate::t!("Selection Modes"),
                vec![
                    // On is the inverse of PICKADD: plain clicks replace and Shift adds.
                    Setting::new(
                        crate::t!("Use Shift to add to selection (PICKADD)"),
                        switch(!selection.pick_add)
                            .on_toggle(|v0| Message::Options(OptionsMsg::ShiftToAddToggled(v0))),
                    )
                    .var("PICKADD"),
                    Setting::new(
                        crate::t!("Noun/Verb Selection (PICKFIRST)"),
                        switch(selection.pick_first)
                            .on_toggle(|v0| Message::Options(OptionsMsg::PickFirstToggled(v0))),
                    )
                    .var("PICKFIRST"),
                    Setting::new(
                        crate::t!("Implied Windowing (PICKAUTO)"),
                        switch(selection.pick_auto & 1 != 0)
                            .on_toggle(|checked| Message::Options(OptionsMsg::PickAutoBitToggled(1, checked))),
                    )
                    .var("PICKAUTO"),
                    Setting::new(
                        crate::t!("Allow Press and Drag on Object"),
                        switch(selection.pick_auto & 2 != 0)
                            .on_toggle(|checked| Message::Options(OptionsMsg::PickAutoBitToggled(2, checked))),
                    ),
                    Setting::new(
                        crate::t!("Allow Press and Drag for Lasso"),
                        switch(selection.pick_auto & 4 != 0)
                            .on_toggle(|checked| Message::Options(OptionsMsg::PickAutoBitToggled(4, checked))),
                    ),
                    Setting::new(
                        crate::t!("Window Selection Method (PICKDRAG)"),
                        crate::ui::dropdown_list::pick_list(
                            Some(selection.pick_drag_mode),
                            vec![0_u8, 1, 2],
                            |mode| match mode {
                                0 => crate::t!("Two clicks").into_owned(),
                                1 => crate::t!("Press and drag").into_owned(),
                                _ => crate::t!("Two clicks or drag").into_owned(),
                            },
                        ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                        .on_select(|v0| Message::Options(OptionsMsg::PickDragModeChanged(v0)))
                        .width(CONTROL_WIDTH),
                    )
                    .var("PICKDRAG"),
                    Setting::new(
                        crate::t!("Picked SCALE Factor (SCALEPICKMODE)"),
                        crate::ui::dropdown_list::pick_list(
                            Some(selection.scale_pick_mode),
                            vec![0_u8, 1],
                            |mode| match mode {
                                0 => crate::t!("Distance from base point").into_owned(),
                                _ => crate::t!("Relative to selection size").into_owned(),
                            },
                        ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                        .on_select(|v0| Message::Options(OptionsMsg::ScalePickModeChanged(v0)))
                        .width(CONTROL_WIDTH),
                    )
                    .var("SCALEPICKMODE"),
                    Setting::new(
                        crate::t!("Selection Cycling"),
                        switch(selection.selection_cycling)
                            .on_toggle(|v0| Message::Selection(SelectionMsg::CyclingChanged(v0))),
                    ),
                ],
            )
            .restores(OptionsSection::SelectionModes),
            Section::new(
                crate::t!("Visual Effect Settings"),
                vec![
                    Setting::new(
                        crate::t!("Indicate selection area with transparent fill (SELECTIONAREA)"),
                        switch(model_space.selection_area)
                            .on_toggle(|v0| Message::Selection(SelectionMsg::AreaToggled(v0))),
                    )
                    .var("SELECTIONAREA"),
                    Setting::new(
                        crate::t!("Selection area opacity"),
                        slider_value(
                            slider(
                                0..=100,
                                model_space.selection_opacity.clamp(0, 100),
                                |v0| Message::Selection(SelectionMsg::OpacityChanged(v0)),
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(1),
                            format!("{}%", model_space.selection_opacity.clamp(0, 100)),
                        ),
                    )
                    .var("SELECTIONAREAOPACITY")
                    .desc(crate::t!(
                        "Transparency of the window and crossing selection areas (SELECTIONAREAOPACITY)."
                    )),
                    Setting::new(
                        crate::t!("Window selection color"),
                        color_pick(model_space.selection_window_color, |v| {
                            Message::Selection(SelectionMsg::WindowColorChanged(v))
                        }),
                    ),
                    Setting::new(
                        crate::t!("Crossing selection color"),
                        color_pick(model_space.selection_crossing_color, |v| {
                            Message::Selection(SelectionMsg::CrossingColorChanged(v))
                        }),
                    ),
                    Setting::new(
                        crate::t!("Show selection effect (SELECTIONEFFECT)"),
                        switch(model_space.selection_effect)
                            .on_toggle(|v0| Message::Selection(SelectionMsg::EffectToggled(v0))),
                    )
                    .var("SELECTIONEFFECT"),
                    Setting::new(
                        crate::t!("Selection highlight color"),
                        custom_pick(
                            model_space.selection_highlight_color,
                            model_space.selection_highlight_rgb,
                            selected_default,
                            crate::ui::messages::UiColor::SelectionHighlight,
                            |v| Message::Selection(SelectionMsg::HighlightColorChanged(v)),
                        ),
                    ),
                    Setting::new(
                        crate::t!("Hover highlight color"),
                        custom_pick(
                            model_space.hover_highlight_color,
                            model_space.hover_highlight_rgb,
                            hover_default,
                            crate::ui::messages::UiColor::HoverHighlight,
                            |v| Message::Selection(SelectionMsg::HoverColorChanged(v)),
                        ),
                    ),
                    Setting::new(
                        crate::t!("Trim highlight color"),
                        custom_pick(
                            model_space.trim_highlight_color,
                            model_space.trim_highlight_rgb,
                            trim_default,
                            crate::ui::messages::UiColor::TrimHighlight,
                            |v| Message::Selection(SelectionMsg::TrimColorChanged(v)),
                        ),
                    ),
                    Setting::new(
                        crate::t!("Selection highlight opacity"),
                        slider_value(
                            slider(
                                10..=100,
                                model_space.selection_highlight_opacity.clamp(10, 100),
                                |v0| Message::Selection(SelectionMsg::HighlightOpacityChanged(v0)),
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(5),
                            format!("{}%", model_space.selection_highlight_opacity.clamp(10, 100)),
                        ),
                    ),
                    Setting::new(
                        crate::t!("Selection highlight extra width"),
                        slider_value(
                            slider(
                                0..=6,
                                model_space.selection_highlight_widen.min(6),
                                |v0| Message::Selection(SelectionMsg::HighlightWidenChanged(v0)),
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(1),
                            format!("{} px", model_space.selection_highlight_widen.min(6)),
                        ),
                    ),
                    Setting::new(
                        crate::t!("Selection halo width"),
                        slider_value(
                            slider(
                                0..=14,
                                model_space.selection_halo_width.min(14),
                                |v0| Message::Selection(SelectionMsg::HaloWidthChanged(v0)),
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(1),
                            format!("{} px", model_space.selection_halo_width.min(14)),
                        ),
                    ),
                ],
            )
            .restores(OptionsSection::VisualEffects),
            // SELECTIONPREVIEW is a bitmask; bit 1 is the idle rollover and
            // bit 2 the one that runs while a command is gathering objects.
            Section::new(
                crate::t!("Preview"),
                vec![
                    Setting::new(
                        crate::t!("Preview selection when no command is active"),
                        switch(model_space.selection_preview & 1 != 0)
                            .on_toggle(|v0| Message::Selection(SelectionMsg::PreviewIdleToggled(v0))),
                    )
                    .var("SELECTIONPREVIEW"),
                    Setting::new(
                        crate::t!("Preview selection during a command"),
                        switch(model_space.selection_preview & 2 != 0)
                            .on_toggle(|v0| Message::Selection(SelectionMsg::PreviewCommandToggled(v0))),
                    )
                    .var("SELECTIONPREVIEW"),
                    Setting::note(crate::t!(
                        "Highlights the object under the cursor before it is picked (SELECTIONPREVIEW)."
                    )),
                ],
            )
            .restores(OptionsSection::Preview),
            rollover::section(selection.rollover),
            Section::new(
                crate::t!("Grip Settings"),
                vec![
                    Setting::new(
                        crate::t!("Grip size"),
                        slider_value(
                            slider(
                                1..=25,
                                model_space.grip_size.clamp(1, 25),
                                |v0| Message::Grip(GripMsg::SizeChanged(v0)),
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(1),
                            format!("{} px", model_space.grip_size.clamp(1, 25)),
                        ),
                    )
                    .var("GRIPSIZE"),
                    // Values above the slider range remain available through SETVAR.
                    Setting::new(
                        crate::t!("Object limit for grips"),
                        slider_value(
                            slider(
                                0..=1000,
                                selection.grip_object_limit.clamp(0, 1000),
                                |v0| Message::Grip(GripMsg::ObjectLimitChanged(v0)),
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(1),
                            if selection.grip_object_limit == 0 {
                                crate::t!("Unlimited").into_owned()
                            } else {
                                selection.grip_object_limit.to_string()
                            },
                        ),
                    )
                    .var("GRIPOBJLIMIT")
                    .desc(crate::t!(
                        "Past this many selected objects no grips are drawn; 0 removes the limit (GRIPOBJLIMIT)."
                    )),
                    Setting::new(
                        crate::t!("Unselected grip color"),
                        custom_pick(
                            model_space.grip_color,
                            model_space.grip_rgb,
                            grip_default,
                            crate::ui::messages::UiColor::Grip,
                            |v| Message::Grip(GripMsg::ColorChanged(v)),
                        ),
                    ),
                    Setting::new(
                        crate::t!("Selected/hot grip color"),
                        custom_pick(
                            model_space.grip_hot,
                            model_space.grip_hot_rgb,
                            grip_default,
                            crate::ui::messages::UiColor::GripHot,
                            |v| Message::Grip(GripMsg::HotChanged(v)),
                        ),
                    ),
                    Setting::new(
                        crate::t!("Hover grip color"),
                        custom_pick(
                            model_space.grip_hover,
                            model_space.grip_hover_rgb,
                            grip_default,
                            crate::ui::messages::UiColor::GripHover,
                            |v| Message::Grip(GripMsg::HoverChanged(v)),
                        ),
                    ),
                ],
            )
            .restores(OptionsSection::Grips),
        ]
    } else {
        Vec::new()
    };

    let user_prefs = if want(OptionsTab::UserPreferences) {
        // ANNOAUTOSCALE's magnitude decides which objects a newly added scale
        // reaches — 1 skips layers that are off, frozen, locked or frozen in the
        // viewport, 2 keeps locked ones, 3 skips only locked, 4 takes everything.
        // The sign is the on/off the status-bar pill flips, so the mode survives
        // being switched off and back on.
        let auto_scale_options = [
            (0i8, "Off"),
            (1, "Skip objects on layers that are off, frozen or locked"),
            (2, "Skip objects on layers that are off or frozen"),
            (3, "Skip objects on locked layers"),
            (4, "All annotative objects"),
        ]
        .into_iter()
        .map(|(value, label)| Labelled {
            value,
            label: crate::t!(label).into_owned(),
        })
        .collect::<Vec<_>>();
        let selected_auto_scale = auto_scale_options
            .iter()
            .find(|choice| choice.value == prefs.annotation_auto_scale.max(0))
            .cloned();

        let qdim_options = [(0u8, "Endpoints"), (1, "Intersections")]
            .into_iter()
            .map(|(value, label)| Labelled {
                value,
                label: crate::t!(label).into_owned(),
            })
            .collect::<Vec<_>>();
        let selected_qdim = qdim_options
            .iter()
            .find(|choice| choice.value == prefs.qdim_snap_priority)
            .cloned();

        let quad_delay = prefs
            .quad_hover_delay_ms
            .clamp(0, crate::ui::prefs::QUAD_HOVER_DELAY_MAX);
        let quad_width = prefs.quad_width.clamp(
            crate::ui::prefs::QUAD_WIDTH_MIN,
            crate::ui::prefs::QUAD_WIDTH_MAX,
        );

        // Typed numbers: every control hands back the whole set of conventions
        // with its own choice changed, so one message carries them all.
        let typed = prefs.typed_numbers;
        let unitless_options = labelled(vec![
            (
                UnitlessReading::FollowMeasurement,
                "The measurement system (MEASUREMENT)",
            ),
            (UnitlessReading::Inches, "Inches"),
            (UnitlessReading::Millimetres, "Millimetres"),
            (UnitlessReading::Refuse, "Refuse unit names"),
        ]);
        let selected_unitless = unitless_options
            .iter()
            .find(|choice| choice.value == typed.unitless)
            .cloned();
        let inch_mark_options = labelled(vec![
            (InchMarks::Convert, "Convert to the drawing's unit"),
            (InchMarks::OneUnitIsOneInch, "One unit is one inch"),
        ]);
        let selected_inch_marks = inch_mark_options
            .iter()
            .find(|choice| choice.value == typed.inch_marks)
            .cloned();
        let trig_options = labelled(vec![
            (TrigUnit::DrawingAngleUnit, "The drawing's angle unit"),
            (TrigUnit::Radians, "Radians"),
        ]);
        let selected_trig = trig_options
            .iter()
            .find(|choice| choice.value == typed.trig_unit)
            .cloned();
        let typed_msg = |conventions: EntryConventions| {
            Message::Options(OptionsMsg::TypedNumbersChanged(conventions))
        };

        let mut sections = spacemouse;
        sections.extend([
            Section::new(
                crate::t!("Navigation style"),
                vec![Setting::new(
                    crate::t!("Navigation style"),
                    crate::ui::dropdown_list::pick_list(
                        Some(prefs.navigation_style),
                        crate::ui::prefs::NavigationStyle::ALL,
                        |style| style.to_string(),
                    ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                    .on_select(|v0| Message::Options(OptionsMsg::NavigationStyleChanged(v0)))
                    .width(CONTROL_WIDTH),
                ),
                Setting::new(
                    crate::t!("Open drawings with the 2D lock on"),
                    switch(prefs.plan_lock)
                        .on_toggle(|v0| Message::Options(OptionsMsg::PlanLockChanged(v0))),
                )
                .desc(crate::t!("The lock keeps the model view on the drafting plane. Each drawing has its own lock, on the ViewCube.").into_owned())],
            )
            .restores(OptionsSection::Navigation),
            Section::new(
                crate::t!("Zoom"),
                vec![
                    Setting::new(
                        crate::t!("Reverse mouse wheel zoom (ZOOMWHEEL)"),
                        switch(prefs.zoom_wheel_reversed)
                            .on_toggle(|v0| Message::Options(OptionsMsg::ZoomWheelReversedChanged(v0))),
                    )
                    .var("ZOOMWHEEL"),
                    Setting::new(
                        crate::t!("Touchpad: scroll pans, Ctrl+scroll or pinch zooms"),
                        switch(prefs.touchpad_pan).on_toggle(|v0| Message::Options(OptionsMsg::TouchpadPanChanged(v0))),
                    ),
                    Setting::new(
                        crate::t!(
                            "Numeric keypad: the decimal key always types a point (off: the layout's character, so a comma separates coordinates)"
                        ),
                        switch(prefs.keypad_decimal_point)
                            .on_toggle(|v0| Message::Options(OptionsMsg::KeypadDecimalPointChanged(v0))),
                    ),
                    Setting::new(
                        crate::t!("Zoom factor"),
                        row![
                            slider(
                                crate::ui::prefs::ZOOM_FACTOR_MIN..=crate::ui::prefs::ZOOM_FACTOR_SYSVAR_MAX,
                                prefs
                                    .zoom_factor
                                    .clamp(crate::ui::prefs::ZOOM_FACTOR_MIN, crate::ui::prefs::ZOOM_FACTOR_SYSVAR_MAX),
                                |v0| Message::Options(OptionsMsg::ZoomFactorChanged(v0)),
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(1)
                            .width(120),
                            crate::ui::style::panel_look::number_checked(
                                text_input("60", zoom_factor_input).size(13).padding([6, 10])
                                    .on_input(|v0| Message::Options(OptionsMsg::ZoomFactorInputChanged(v0)))
                                    .width(52),
                                zoom_factor_input,
                                crate::entities::entry::EntryKind::Count,
                                crate::ui::style::panel_look::input_style,
                            ),
                            ss::value_text(crate::tf!(
                                "{:.1}% a notch",
                                crate::ui::prefs::zoom_notch_percent(prefs.zoom_factor)
                            )),
                        ]
                        .spacing(10)
                        .align_y(iced::Center),
                    )
                    .var("ZOOMFACTOR")
                    .desc(format!(
                        "{} {}",
                        crate::t!("How far one wheel notch zooms (ZOOMFACTOR)."),
                        crate::tf!(
                            "The slider covers the system variable's {} to {}; the field takes up to {} for a faster wheel.",
                            crate::ui::prefs::ZOOM_FACTOR_MIN,
                            crate::ui::prefs::ZOOM_FACTOR_SYSVAR_MAX,
                            crate::ui::prefs::ZOOM_FACTOR_MAX
                        )
                    )),
                ],
            )
            .restores(OptionsSection::Zoom),
            Section::new(
                crate::t!("Typed numbers"),
                vec![
                    Setting::new(
                        crate::t!("Drawings with no unit read unit names as"),
                        crate::ui::dropdown_list::pick_list(selected_unitless, unitless_options, |choice| choice.label.clone()).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                            .on_select(move |choice| typed_msg(EntryConventions { unitless: choice.value, ..typed }))
                            .width(CONTROL_WIDTH),
                    )
                    .desc(crate::t!(
                        "In a drawing with no insertion unit (INSUNITS 0), how 55mm or 3in converts."
                    )),
                    Setting::new(
                        crate::t!("Feet and inch marks"),
                        crate::ui::dropdown_list::pick_list(selected_inch_marks, inch_mark_options, |choice| choice.label.clone()).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                            .on_select(move |choice| typed_msg(EntryConventions { inch_marks: choice.value, ..typed }))
                            .width(CONTROL_WIDTH),
                    )
                    .desc(crate::t!(
                        "Convert: 5' is 1524 in a drawing in millimetres. One unit is one inch: 5' is 60 in every drawing. Drawings that show feet and inches always read one unit as one inch."
                    )),
                    Setting::new(
                        crate::t!("A dash joins a whole number and a fraction (9-1/2 is 9.5)"),
                        switch(typed.dash_joins_fraction)
                            .on_toggle(move |on| typed_msg(EntryConventions { dash_joins_fraction: on, ..typed })),
                    )
                    .desc(crate::t!(
                        "Off: 9-1/2 is 8.5. Drawings in architectural or fractional units always join."
                    )),
                    Setting::new(
                        crate::t!("A comma at a single-value prompt is a decimal point"),
                        switch(typed.decimal_comma)
                            .on_toggle(move |on| typed_msg(EntryConventions { decimal_comma: on, ..typed })),
                    )
                    .desc(crate::t!("Off: 2,5 at such a prompt is an error.")),
                    Setting::new(
                        crate::t!("Arithmetic needs a leading ="),
                        switch(typed.arithmetic_needs_equals)
                            .on_toggle(move |on| typed_msg(EntryConventions { arithmetic_needs_equals: on, ..typed })),
                    )
                    .desc(crate::t!(
                        "On: type =2m+45cm. A fraction in front of a unit (1/2\") and a mixed number (9 1/2) stay numbers."
                    )),
                    Setting::new(
                        crate::t!("Check units in arithmetic"),
                        switch(typed.check_units)
                            .on_toggle(move |on| typed_msg(EntryConventions { check_units: on, ..typed })),
                    )
                    .desc(crate::t!(
                        "On: 2m * 3m is an area, so a length prompt refuses it. Off: it gives a number."
                    )),
                    Setting::new(
                        crate::t!("Trigonometry reads plain angles in"),
                        crate::ui::dropdown_list::pick_list(selected_trig, trig_options, |choice| choice.label.clone()).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                            .on_select(move |choice| typed_msg(EntryConventions { trig_unit: choice.value, ..typed }))
                            .width(CONTROL_WIDTH),
                    )
                    .desc(crate::t!(
                        "The unit of a number with no angle unit in sin, cos and tan. An angle with a unit (30deg) is always correct."
                    )),
                    Setting::new(
                        crate::t!("A space at a point, distance or angle prompt types a space"),
                        switch(typed.space_types_a_space)
                            .on_toggle(move |on| typed_msg(EntryConventions { space_types_a_space: on, ..typed })),
                    )
                    .desc(crate::t!(
                        "Off: a space ends the entry, as Enter does. On: type 2 m, 9 1/2\" or 2m + 45cm, then press Enter. A space on an empty entry still ends it, and a pasted line still splits at its spaces."
                    )),
                ],
            )
            .restores(OptionsSection::TypedNumbers),
            Section::new(
                crate::t!("Text and Dimensions"),
                vec![
                    Setting::new(
                        crate::t!("TEXTEDIT edits one object and ends (TEXTEDITMODE)"),
                        switch(prefs.texteditmode).on_toggle(|v0| Message::Options(OptionsMsg::TextEditModeChanged(v0))),
                    )
                    .var("TEXTEDITMODE"),
                    Setting::new(
                        crate::t!(
                            "Continued dimensions inherit the base dimension's layer and style (DIMCONTINUEMODE)"
                        ),
                        switch(prefs.dimension_continue_mode == 1)
                            .on_toggle(|v0| Message::Options(OptionsMsg::DimContinueModeChanged(v0))),
                    )
                    .var("DIMCONTINUEMODE"),
                    Setting::new(
                        crate::t!("QDIM origin priority"),
                        crate::ui::dropdown_list::pick_list(selected_qdim, qdim_options, |choice| choice.label.clone()).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                            .on_select(|choice| Message::Options(OptionsMsg::QdimSnapPriorityChanged(choice.value)))
                            .width(CONTROL_WIDTH),
                    )
                    .desc(crate::t!(
                        "Which points QDIM measures from. Also settable inside the command."
                    )),
                ],
            )
            .restores(OptionsSection::TextAndDimensions),
            Section::new(
                crate::t!("Annotation"),
                vec![Setting::new(
                    crate::t!("Add scales automatically"),
                    crate::ui::dropdown_list::pick_list(selected_auto_scale, auto_scale_options, |choice| {
                        choice.label.clone()
                    }).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                    .on_select(|choice| Message::Options(OptionsMsg::AnnoAutoScaleChanged(choice.value)))
                    .width(CONTROL_WIDTH),
                )
                .var("ANNOAUTOSCALE")
                .desc(crate::t!(
                    "Which annotative objects pick up a newly set annotation scale (ANNOAUTOSCALE)."
                ))],
            )
            .restores(OptionsSection::Annotation),
            Section::new(
                crate::t!("Right-click Customization"),
                vec![
                    Setting::new(
                        crate::t!("Right-click in drawing area"),
                        crate::ui::dropdown_list::pick_list(
                            selected_right_click,
                            right_click_options,
                            |choice| choice.label.clone(),
                        ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                        .on_select(|choice| Message::Options(OptionsMsg::RightClickModeChanged(choice.value)))
                        .width(CONTROL_WIDTH),
                    ),
                    Setting::new(
                        crate::t!("Hold duration"),
                        slider_value(
                            slider(
                                100..=1000,
                                prefs.right_click_hold_ms.clamp(100, 1000),
                                |v0| Message::Options(OptionsMsg::RightClickHoldMsChanged(v0))
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(50),
                            format!("{} ms", prefs.right_click_hold_ms.clamp(100, 1000)),
                        ),
                    )
                    .var("SHORTCUTMENUDURATION")
                    .desc(crate::t!(
                        "Shortcut menu: right-click always opens the menu. Time-sensitive: a quick click is Enter, holding longer opens the menu (SHORTCUTMENUDURATION)."
                    )),
                    Setting::new(
                        crate::t!("Open submenus to the side"),
                        switch(prefs.context_submenus_beside).on_toggle(|on| {
                            Message::Options(OptionsMsg::ContextSubmenusBesideChanged(on))
                        }),
                    )
                    .desc(crate::t!(
                        "On: a submenu of the right-click menu opens beside it, as in other menus. Off: it opens inside the menu, under its row."
                    )),
                ],
            )
            .restores(OptionsSection::RightClick),
            // ── Quad cursor menu ─────────────────────────────────────────────
            // docs/quad-menu.md §3.7: the master switch, the four QUADDISPLAY
            // bits, QUADWIDTH, the hover delay and QUADCOMMANDLAUNCH — each row
            // reported as a `QuadOption` message like its neighbours.
            Section::new(
                crate::t!("Quad Cursor Menu"),
                vec![
                    Setting::new(
                        crate::t!("Show the Quad cursor menu (Shift+F12, QUAD)"),
                        switch(prefs.quad_on)
                            .on_toggle(|on| Message::QuadOption(crate::ui::messages::QuadOptionMsg::Quad(on))),
                    ),
                    Setting::new(
                        crate::t!("Hover an object: offer its commands"),
                        switch(prefs.quad_on_hover)
                            .on_toggle(|on| Message::QuadOption(crate::ui::messages::QuadOptionMsg::OnHover(on))),
                    ),
                    Setting::new(
                        crate::t!("A selection offers its shared commands"),
                        switch(prefs.quad_on_select)
                            .on_toggle(|on| Message::QuadOption(crate::ui::messages::QuadOptionMsg::OnSelect(on))),
                    ),
                    Setting::new(
                        crate::t!("Right-click in the void: creation commands"),
                        switch(prefs.quad_on_right_click).on_toggle(|on| {
                            Message::QuadOption(crate::ui::messages::QuadOptionMsg::OnRightClick(on))
                        }),
                    ),
                    Setting::new(
                        crate::t!("Suppress the hover quad while a selection exists"),
                        switch(prefs.quad_suppress_hover_when_selection).on_toggle(|on| {
                            Message::QuadOption(crate::ui::messages::QuadOptionMsg::SuppressHoverWhenSelection(on))
                        }),
                    ),
                    Setting::new(
                        crate::t!("Hover delay"),
                        slider_value(
                            slider(
                                0..=crate::ui::prefs::QUAD_HOVER_DELAY_MAX as i32,
                                quad_delay as i32,
                                |ms| Message::QuadOption(crate::ui::messages::QuadOptionMsg::HoverDelay(ms as u64)),
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(50),
                            format!("{quad_delay} ms"),
                        ),
                    ),
                    Setting::new(
                        crate::t!("Quad width"),
                        slider_value(
                            slider(
                                crate::ui::prefs::QUAD_WIDTH_MIN as i32
                                    ..=crate::ui::prefs::QUAD_WIDTH_MAX as i32,
                                i32::from(quad_width),
                                |cols| Message::QuadOption(crate::ui::messages::QuadOptionMsg::Width(
                                    cols
                                        .clamp(
                                            crate::ui::prefs::QUAD_WIDTH_MIN as i32,
                                            crate::ui::prefs::QUAD_WIDTH_MAX as i32,
                                        )
                                        as u8
                                )),
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(1),
                            format!("{quad_width} columns"),
                        ),
                    )
                    .var("QUADWIDTH"),
                    Setting::new(
                        crate::t!(
                            "Right-click over an object launches its default command directly (QUADCOMMANDLAUNCH)"
                        ),
                        switch(prefs.quad_command_launch).on_toggle(|on| {
                            Message::QuadOption(crate::ui::messages::QuadOptionMsg::CommandLaunch(on))
                        }),
                    )
                    .var("QUADCOMMANDLAUNCH"),
                    Setting::note(crate::t!(
                        "The Quad cursor menu appears at the cursor: default commands for what it points at, recent and creation commands otherwise (QUAD, QUADWIDTH)."
                    )),
                ],
            )
            .restores(OptionsSection::Quad),
            Section::new(
                crate::tr!("review-note-dialog", "options-section"),
                vec![Setting::new(
                    crate::tr!("review-note-dialog", "options-name"),
                    text_input(crate::tr!("review-note-dialog", "options-name-hint").as_str(), review_note_name)
                        .style(crate::ui::style::panel_look::input_style)
                        .size(13)
                        .padding([6, 10])
                        .on_input(|v0| Message::Options(OptionsMsg::ReviewNoteNameChanged(v0)))
                        .width(CONTROL_WIDTH),
                )],
            )
            .restores(OptionsSection::ReviewNotes),
            Section::new(
                crate::t!("Drawing Units"),
                vec![Setting::new(
                    crate::t!("Length, angle and insertion units"),
                    row_button(
                        crate::t!("Drawing Units…"),
                        Some(Message::DrawingUnits(DrawingUnitsMsg::OpenDrawingUnits)),
                    ),
                )],
            ),
            Section::new(
                crate::t!("Insertion scale"),
                vec![
                    Setting::new(
                        crate::t!("Source content units"),
                        insertion_unit_list(prefs.insunits_def_source, OptionsMsg::InsunitsDefSourceChanged),
                    )
                    .var("INSUNITSDEFSOURCE")
                    .desc(crate::t!(
                        "The units of an inserted block or drawing that has no insertion unit (INSUNITS 0). Unitless: it is not scaled."
                    )),
                    Setting::new(
                        crate::t!("Target drawing units"),
                        insertion_unit_list(prefs.insunits_def_target, OptionsMsg::InsunitsDefTargetChanged),
                    )
                    .var("INSUNITSDEFTARGET")
                    .desc(crate::t!(
                        "The units of the current drawing when it has no insertion unit (INSUNITS 0), for the scale of inserted content."
                    )),
                ],
            )
            .restores(OptionsSection::InsertionScale),
            Section::new(
                crate::t!("Hatch"),
                vec![Setting::new(
                    crate::t!("New hatches follow their boundaries (HPASSOC)"),
                    switch(prefs.hatch_associative)
                        .on_toggle(|v0| Message::Options(OptionsMsg::HatchAssociativeChanged(v0))),
                )
                .var("HPASSOC")],
            )
            .restores(OptionsSection::Hatch),
        ]);
        sections
    } else {
        Vec::new()
    };

    // Snap modes, grid and object snap stay in the Drafting Settings dialog.
    // These two have no home: Drafting Settings shows the rotation angle but
    // offers only Reset, and the polar increment lives solely in a status-bar
    // pop-up.
    let drafting = if want(OptionsTab::Drafting) {
        let polar_options = [90.0f32, 45.0, 30.0, 22.5, 18.0, 15.0, 10.0, 5.0, 1.0]
            .into_iter()
            .map(|value| Labelled {
                label: format!("{}°", crate::ui::prefs::format_snap_angle(value)),
                value,
            })
            .collect::<Vec<_>>();
        let selected_polar = polar_options
            .iter()
            .find(|choice| (choice.value - prefs.polar_increment_deg).abs() < 1e-4)
            .cloned()
            .unwrap_or_else(|| Labelled {
                value: prefs.polar_increment_deg,
                label: format!(
                    "{}°",
                    crate::ui::prefs::format_snap_angle(prefs.polar_increment_deg)
                ),
            });
        vec![
            Section::new(
                crate::t!("Drafting"),
                vec![
                    Setting::new(
                        crate::t!("Drafting rotation"),
                        row![
                            crate::ui::style::panel_look::number_checked(
                                text_input("0", snap_angle_input).size(13).padding([6, 10])
                                    .on_input(|v0| Message::Snap(SnapMsg::AngleInputChanged(v0)))
                                    .width(110),
                                snap_angle_input,
                                crate::entities::entry::EntryKind::Angle,
                                crate::ui::style::panel_look::input_style,
                            ),
                            ss::value_text(crate::t!("degrees")),
                        ]
                        .spacing(8)
                        .align_y(iced::Center),
                    )
                    .var("SNAPANG")
                    .desc(crate::t!(
                        "Rotates the crosshair and the snap grid in the active UCS (SNAPANG)."
                    )),
                    Setting::new(
                        crate::t!("Polar tracking increment"),
                        crate::ui::dropdown_list::pick_list(Some(selected_polar), polar_options, |choice| {
                            choice.label.clone()
                        }).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                        .on_select(|choice| Message::Options(OptionsMsg::PolarIncrementChanged(choice.value)))
                        .width(CONTROL_WIDTH),
                    ),
                    Setting::new(
                        crate::t!("Snap marker size"),
                        slider_value(
                            slider(
                                1..=20,
                                model_space.snap_marker_size.clamp(1, 20),
                                |v0| Message::Snap(SnapMsg::MarkerSizeChanged(v0)),
                            ).style(crate::ui::style::panel_look::slider_style)
                            .step(1),
                            format!("{} px", model_space.snap_marker_size.clamp(1, 20)),
                        ),
                    ),
                    Setting::new(
                        crate::t!("Magnet"),
                        switch(prefs.autosnap_magnet)
                            .on_toggle(|v0| Message::Options(OptionsMsg::AutoSnapMagnetChanged(v0))),
                    )
                    .var("AUTOSNAP")
                    .desc(crate::t!(
                        "The crosshairs lock onto the object snap point while its marker shows (AUTOSNAP)."
                    )),
                ],
            )
            .restores(OptionsSection::Drafting),
            Section::new(
                crate::t!("Snap and Grid"),
                vec![Setting::new(
                    crate::t!("Snap modes, grid spacing and object snap"),
                    row_button(
                        crate::t!("Drafting Settings…"),
                        Some(Message::StatusBar(StatusBarMsg::ToggleSnapPopup)),
                    ),
                )],
            ),
        ]
    } else {
        Vec::new()
    };

    let modeling = if want(OptionsTab::Modeling) {
        let mut sections = vec![Section::new(
            crate::t!("Display Tools"),
            vec![
                Setting::new(
                    crate::t!("Show the navigation cube (NAVVCUBE)"),
                    switch(prefs.show_viewcube)
                        .on_toggle(|v0| Message::Panels(PanelsMsg::ShowViewCubeChanged(v0))),
                )
                .var("NAVVCUBE"),
                Setting::new(
                    crate::t!("Turn the navigation cube with the UCS (NAVVCUBEORIENT)"),
                    switch(prefs.viewcube_follows_ucs)
                        .on_toggle(|v0| Message::Panels(PanelsMsg::ViewCubeFollowsUcs(v0))),
                )
                .var("NAVVCUBEORIENT"),
                Setting::new(
                    crate::t!("Show the UCS icon (UCSICON)"),
                    switch(prefs.show_ucs_icon)
                        .on_toggle(|v0| Message::Panels(PanelsMsg::ShowUcsIconChanged(v0))),
                )
                .var("UCSICON"),
                Setting::new(
                    crate::t!("Place the UCS icon at the origin (UCSICON ORigin)"),
                    switch(prefs.ucs_icon_at_origin)
                        .on_toggle(|v0| Message::Options(OptionsMsg::UcsIconAtOriginChanged(v0))),
                ),
            ],
        )
        .restores(OptionsSection::DisplayTools)];
        if drawing_prefs.available {
            let surface_type_options = [
                (5i16, "Quadratic B-spline"),
                (6, "Cubic B-spline"),
                (8, "Bezier"),
            ]
            .into_iter()
            .map(|(value, label)| Labelled {
                value,
                label: format!("{} ({value})", crate::t!(label)),
            })
            .collect::<Vec<_>>();
            let selected_surface_type = surface_type_options
                .iter()
                .find(|choice| choice.value == drawing_prefs.surface_type)
                .cloned();

            let show_history_options = [(0i16, "Never"), (1, "As set per solid"), (2, "Always")]
                .into_iter()
                .map(|(value, label)| Labelled {
                    value,
                    label: crate::t!(label).into_owned(),
                })
                .collect::<Vec<_>>();
            let selected_show_history = show_history_options
                .iter()
                .find(|choice| choice.value == drawing_prefs.show_solid_history.clamp(0, 2))
                .cloned();

            sections.push(
                Section::new(
                    crate::t!("Display Resolution"),
                    vec![
                        Setting::new(
                            crate::t!("Isolines per surface"),
                            slider_value(
                                // Retessellate once when dragging ends.
                                slider(0..=64, drawing_prefs.isolines.clamp(0, 64), |v0| {
                                    Message::Options(OptionsMsg::IsolinesChanged(v0))
                                }).style(crate::ui::style::panel_look::slider_style)
                                .step(1i16)
                                .on_release(Message::Options(OptionsMsg::IsolinesReleased)),
                                drawing_prefs.isolines.clamp(0, 64).to_string(),
                            ),
                        )
                        .var("ISOLINES"),
                        Setting::new(
                            crate::t!("Show silhouette edges on solids (DISPSILH)"),
                            switch(drawing_prefs.display_silhouette)
                                .on_toggle(|v0| Message::Options(OptionsMsg::DispSilhChanged(v0))),
                        )
                        .var("DISPSILH"),
                        Setting::new(
                            crate::t!("Surface density U"),
                            slider_value(
                                slider(0..=200, drawing_prefs.surface_u.clamp(0, 200), |v0| {
                                    Message::Options(OptionsMsg::SurfaceUChanged(v0))
                                }).style(crate::ui::style::panel_look::slider_style)
                                .step(1i16),
                                drawing_prefs.surface_u.clamp(0, 200).to_string(),
                            ),
                        )
                        .var("SURFU"),
                        Setting::new(
                            crate::t!("Surface density V"),
                            slider_value(
                                slider(0..=200, drawing_prefs.surface_v.clamp(0, 200), |v0| {
                                    Message::Options(OptionsMsg::SurfaceVChanged(v0))
                                }).style(crate::ui::style::panel_look::slider_style)
                                .step(1i16),
                                drawing_prefs.surface_v.clamp(0, 200).to_string(),
                            ),
                        )
                        .var("SURFV"),
                        Setting::new(
                            crate::t!("Surface type"),
                            crate::ui::dropdown_list::pick_list(
                                selected_surface_type,
                                surface_type_options,
                                |choice| choice.label.clone(),
                            ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                            .on_select(|choice| {
                                Message::Options(OptionsMsg::SurfaceTypeChanged(choice.value))
                            })
                            .width(CONTROL_WIDTH),
                        )
                        .var("SURFTYPE"),
                    ],
                )
                .note(crate::t!("applies to the current drawing")),
            );
            sections.push(
                Section::new(
                    crate::t!("Solid History"),
                    vec![
                        Setting::new(
                            crate::t!("Record the history of composite solids (SOLIDHIST)"),
                            switch(drawing_prefs.record_solid_history)
                                .on_toggle(|v0| Message::Options(OptionsMsg::SolidHistChanged(v0))),
                        )
                        .var("SOLIDHIST"),
                        Setting::new(
                            crate::t!("Show solid history"),
                            crate::ui::dropdown_list::pick_list(
                                selected_show_history,
                                show_history_options,
                                |choice| choice.label.clone(),
                            ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                            .on_select(|choice| {
                                Message::Panels(PanelsMsg::ShowHistChanged(choice.value))
                            })
                            .width(CONTROL_WIDTH),
                        )
                        .var("SHOWHIST"),
                    ],
                )
                .note(crate::t!("applies to the current drawing")),
            );
        }
        sections
    } else {
        Vec::new()
    };

    // The page shows where things live and opens the folder — which is the
    // question people are really asking when they go looking for a Files
    // page. Fonts and plot styles can move elsewhere, such as a share on the
    // office network that a whole team uses.
    let files = if want(OptionsTab::Files) {
        let folder_row =
            |label: String, path: Option<String>, movable: Option<(MovableFolder, bool)>| {
                let shown = path
                    .clone()
                    .unwrap_or_else(|| crate::t!("Not available").into_owned());
                let mut buttons = row![row_button(
                    crate::t!("Open folder"),
                    path.map(|path| Message::FileOpen(FileOpenMsg::OpenFolder(path))),
                )]
                .spacing(6);
                if let Some((folder, moved)) = movable {
                    buttons = buttons.push(row_button(
                        crate::t!("Change..."),
                        Some(Message::Options(OptionsMsg::ChooseFolder(folder))),
                    ));
                    if moved {
                        buttons = buttons.push(row_button(
                            crate::t!("Default"),
                            Some(Message::Options(OptionsMsg::FolderChosen(folder, None))),
                        ));
                    }
                }
                Setting::new(label, buttons).desc(shown)
            };
        // Browsers have no folder picker.
        let movable = |folder: MovableFolder, moved: bool| {
            (!cfg!(target_arch = "wasm32")).then_some((folder, moved))
        };
        // Support files take a list of folders, searched top to bottom: the
        // first row adds to it and empties it, each folder after it opens or
        // leaves the list.
        let mut add = row![].spacing(6);
        if !cfg!(target_arch = "wasm32") {
            add = add.push(row_button(
                crate::t!("Add..."),
                Some(Message::Options(OptionsMsg::ChooseFolder(MovableFolder::Support))),
            ));
            if !folders.support.is_empty() {
                add = add.push(row_button(
                    crate::t!("Clear"),
                    Some(Message::Options(OptionsMsg::FolderChosen(MovableFolder::Support, None))),
                ));
            }
        }
        let mut support = vec![Setting::new(crate::tr!("support-folder", "label"), add)
            .desc(crate::tr!("support-folder", "hint"))];
        for (index, path) in folders.support.iter().enumerate() {
            let mut buttons = row![row_button(
                crate::t!("Open folder"),
                Some(Message::FileOpen(FileOpenMsg::OpenFolder(path.clone()))),
            )]
            .spacing(6);
            if !cfg!(target_arch = "wasm32") {
                buttons = buttons.push(row_button(
                    crate::t!("Remove"),
                    Some(Message::Options(OptionsMsg::RemoveSupportFolder(index))),
                ));
            }
            support.push(Setting::new(format!("{}.", index + 1), buttons).desc(path.clone()));
        }
        vec![
            Section::new(
                crate::t!("Files"),
                vec![
                    folder_row(
                        crate::t!("Configuration").into_owned(),
                        folders.config.clone(),
                        None,
                    ),
                    folder_row(
                        crate::t!("Plot styles").into_owned(),
                        folders.plot_styles.clone(),
                        movable(MovableFolder::PlotStyles, folders.plot_styles_moved),
                    ),
                    folder_row(
                        crate::t!("Plugins").into_owned(),
                        folders.plugins.clone(),
                        None,
                    ),
                    folder_row(
                        crate::t!("Autosave files").into_owned(),
                        folders.autosave.clone(),
                        None,
                    ),
                    folder_row(
                        crate::t!("Fonts").into_owned(),
                        folders.fonts.clone(),
                        movable(MovableFolder::Fonts, folders.fonts_moved),
                    ),
                ]
                .into_iter()
                .chain(support)
                .chain([folder_row(
                    crate::t!("Color book locations").into_owned(),
                    folders.color_books.clone(),
                    None,
                )])
                .collect(),
            )
            .restores(OptionsSection::Folders),
            Section::new(
                crate::t!("Drawing templates"),
                vec![
                    folder_row(
                        crate::t!("Drawing templates").into_owned(),
                        folders.templates.clone(),
                        None,
                    ),
                    Setting::new(
                        crate::t!("Default template for new drawings"),
                        row![
                            text_input(crate::t!("Blank drawing").as_ref(), qnew_template).style(crate::ui::style::panel_look::input_style).size(13).padding([6, 10])
                                .on_input(|v0| Message::Options(OptionsMsg::QnewTemplateChanged(
                                    v0
                                )))
                                .width(200),
                            row_button(
                                crate::t!("Browse..."),
                                Some(Message::Options(OptionsMsg::QnewTemplateBrowse)),
                            ),
                        ]
                        .spacing(6)
                        .align_y(iced::Center),
                    ),
                ],
            )
            .restores(OptionsSection::Templates),
        ]
    } else {
        Vec::new()
    };

    // A vertical rail rather than a horizontal strip: the page names are
    // translated into 21 languages, and a row of them stops fitting long
    // before the list of pages is complete.
    #[allow(unused_mut)]
    let mut pages: Vec<(OptionsTab, &'static [u8], String, String, Vec<Section<'a>>)> = vec![
        (
            OptionsTab::General,
            page_icon::GENERAL,
            crate::t!("General").into_owned(),
            crate::t!("Language, applications and plotting.").into_owned(),
            general,
        ),
        (
            OptionsTab::Files,
            page_icon::FILES,
            crate::t!("Files").into_owned(),
            crate::t!("Where the application keeps its own files.").into_owned(),
            files,
        ),
        (
            OptionsTab::OpenAndSave,
            page_icon::SAVE,
            crate::t!("Open and Save").into_owned(),
            crate::t!("Save format, file types, automatic save and backups.").into_owned(),
            open_and_save,
        ),
        (
            OptionsTab::Display,
            page_icon::DISPLAY,
            crate::t!("Display").into_owned(),
            crate::t!("Theme, canvas colours, crosshair, lineweights and the command line.")
                .into_owned(),
            display,
        ),
        (
            OptionsTab::Drafting,
            page_icon::DRAFTING,
            crate::t!("Drafting").into_owned(),
            crate::t!("Drafting rotation, polar tracking and snap markers.").into_owned(),
            drafting,
        ),
        (
            OptionsTab::Modeling,
            page_icon::MODELING,
            crate::t!("Modeling").into_owned(),
            crate::t!("3D display tools and solids.").into_owned(),
            modeling,
        ),
        (
            OptionsTab::Selection,
            page_icon::SELECTION,
            crate::t!("Selection").into_owned(),
            crate::t!("Pick box, selection modes, highlight and grips.").into_owned(),
            selection_page,
        ),
        (
            OptionsTab::UserPreferences,
            page_icon::USER,
            crate::t!("User Preferences").into_owned(),
            crate::t!("Mouse, zoom, right-click, quad menu and editing habits.").into_owned(),
            user_prefs,
        ),
    ];
    // The web build has no backend to choose, so it has no Graphics page.
    #[cfg(not(target_arch = "wasm32"))]
    pages.push((
        OptionsTab::Graphics,
        page_icon::GRAPHICS,
        crate::t!("Graphics").into_owned(),
        graphics::hint(),
        if want(OptionsTab::Graphics) {
            graphics
        } else {
            Vec::new()
        },
    ));
    #[cfg(target_arch = "wasm32")]
    drop(graphics);

    let hits: Vec<usize> = pages
        .iter()
        .map(|page| {
            page.4
                .iter()
                .map(|section| ss::section_hits(search, section))
                .sum()
        })
        .collect();
    // A narrow window (a phone) has no room for the rail beside the page:
    // the pages are a list above it instead.
    let narrow = crate::ui::narrow();
    let choices: Vec<(OptionsTab, String)> = pages
        .iter()
        .map(|(tab, _, name, _, _)| (*tab, name.clone()))
        .collect();
    let current = choices.iter().find(|(tab, _)| *tab == active_tab).cloned();
    let mut rail_items = column![].spacing(2);
    for (index, (tab, icon, name, _, _)) in pages.iter().enumerate() {
        if searching && hits[index] == 0 {
            continue;
        }
        rail_items = rail_items.push(ss::rail_item(
            icon,
            name.clone(),
            !searching && *tab == active_tab,
            searching.then_some(hits[index]),
            Message::Options(OptionsMsg::TabChanged(*tab)),
        ));
    }
    let rail = container(
        column![
            ss::search_box(&crate::t!("Search settings"), search, |query| {
                Message::Options(OptionsMsg::SearchChanged(query))
            }),
            container(
                text(crate::tr!("options", "caption"))
                    .size(11)
                    .color(pl::FAINT())
            )
            .padding([4, 10]),
            scrollable(rail_items)
                .direction(scrollable::Direction::Vertical(pl::thin_bar()))
                .style(pl::scroll_style)
                .height(Fill),
        ]
        .spacing(10),
    )
    .width(iced::Length::Fixed(ss::RAIL_WIDTH))
    .height(sizing.height)
    .padding([18, 12])
    .style(ss::rail_style);
    let rail: Element<'a, Message> = if narrow {
        let page = crate::ui::dropdown_list::pick_list(current, choices, |choice| {
            choice.1.clone()
        })
        .style(crate::ui::style::panel_look::choice_style)
        .menu_style(crate::ui::style::panel_look::choice_menu)
        .text_size(crate::ui::style::panel_look::CHOICE_TEXT)
        .padding(crate::ui::style::panel_look::CHOICE_PADDING)
        .on_select(|choice| Message::Options(OptionsMsg::TabChanged(choice.0)))
        .width(Fill);
        container(
            column![
                ss::search_box(&crate::t!("Search settings"), search, |query| {
                    Message::Options(OptionsMsg::SearchChanged(query))
                }),
                page,
            ]
            .spacing(8),
        )
        .width(Fill)
        .padding([12, 16])
        .style(ss::rail_style)
        .into()
    } else {
        rail.into()
    };

    let (title, hint, cards) = if searching {
        // Every matching setting, in cards named "Page › Section".
        let mut cards = Vec::new();
        for (_, _, name, _, sections) in pages {
            for section in sections {
                let Section {
                    title,
                    note,
                    action,
                    rows,
                } = section;
                let rows: Vec<Setting<'a>> = rows
                    .into_iter()
                    .filter(|s| ss::matches(search, &title, &s.label, s.sysvar, s.desc.as_deref()))
                    .collect();
                if !rows.is_empty() {
                    cards.push(ss::card(format!("{name}  ›  {title}"), note, action, rows));
                }
            }
        }
        let hint = if cards.is_empty() {
            crate::t!("Nothing matches. Try a system variable name, such as PICKBOX.")
        } else {
            crate::t!("Settings from every page that match.")
        };
        (
            crate::t!("Search results").into_owned(),
            hint.into_owned(),
            cards,
        )
    } else {
        let index = pages
            .iter()
            .position(|page| page.0 == active_tab)
            .unwrap_or(0);
        let (_, _, name, hint, sections) = pages.swap_remove(index);
        let cards = sections
            .into_iter()
            .map(|section| ss::card(section.title, section.note, section.action, section.rows))
            .collect();
        (name, hint, cards)
    };

    let content = column![
        ss::page_header(title, hint),
        // Keep the scrollbar in its own lane instead of floating over the
        // controls at the trailing edge of the Options content.
        scrollable(
            container(
                iced::widget::Column::with_children(cards)
                    .spacing(22)
                    .width(Fill)
            )
            .padding(iced::Padding {
                right: 16.0,
                bottom: 16.0,
                ..Default::default()
            })
        )
        .direction(scrollable::Direction::Vertical(pl::thin_bar()))
        .style(pl::scroll_style)
        .height(Fill),
    ]
    .spacing(18)
    .padding(iced::Padding {
        top: 18.0,
        bottom: 8.0,
        left: 28.0,
        right: 12.0,
    })
    .height(Fill);

    let status: Element<'a, Message> = if dirty {
        text(crate::tr!("options", "unapplied"))
            .size(12)
            .color(pl::ACCENT())
            .into()
    } else {
        Space::new().into()
    };
    let footer: Element<'a, Message> = if narrow {
        column![
            row![restore, Space::new().width(Fill), status]
                .spacing(10)
                .align_y(iced::Center),
            row![Space::new().width(Fill), cancel, apply, ok].spacing(10),
        ]
        .spacing(8)
        .into()
    } else {
        row![restore, Space::new().width(Fill), status, cancel, apply, ok]
            .spacing(10)
            .align_y(iced::Center)
            .into()
    };
    let footer = container(footer).padding(if narrow { [10, 16] } else { [12, 28] });

    let pane = column![content, footer].width(Fill).height(sizing.height);

    let body: Element<'a, Message> = if narrow {
        column![rail, pane].width(sizing.width).height(sizing.height).into()
    } else {
        row![rail, pane].width(sizing.width).height(sizing.height).into()
    };

    let intrinsic = sizing.width == crate::ui::modal::ModalSizing::INTRINSIC.width;
    let main = container(body)
        .style(ss::window_style)
        .width(if intrinsic {
            iced::Length::Fixed(DIALOG_WIDTH)
        } else {
            sizing.width
        })
        .height(if intrinsic {
            iced::Length::Fixed(DIALOG_HEIGHT)
        } else {
            sizing.height
        });
    if !restore_confirm {
        return main.into();
    }
    iced::widget::stack![
        main,
        pl::confirm(
            pl::art::ROTATE,
            crate::t!("Restore Defaults").into_owned(),
            crate::tr!("options", "restore-ask"),
            crate::t!("Cancel").into_owned(),
            (
                crate::t!("Cancel").into_owned(),
                Message::Options(OptionsMsg::RestoreDeny)
            ),
            (
                crate::tr!("options", "restore-go"),
                Message::Options(OptionsMsg::RestoreDefaults)
            ),
        ),
    ]
    .into()
}

/// The Options dialog: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum OptionsMsg {
    /// Open the application-wide Options dialog.
    Open,
    /// Switch the visible page in Options.
    TabChanged(OptionsTab),
    /// Type in the search box above the pages.
    SearchChanged(String),
    /// Select one of Iced's built-in themes or the editable Custom theme.
    ThemeChanged(String),
    /// Edit one of Custom theme's six base colours as #RRGGBB.
    ThemeColorChanged(usize, String),
    /// Draw icons in the theme's colours as they are, not adjusted for contrast.
    ExactIconColorsChanged(bool),
    /// Options window: commit the changes made so far.
    Apply,
    /// Options window: every preference back to its default, uncommitted.
    RestoreDefaults,
    /// One card back to its defaults, uncommitted.
    RestoreSection(OptionsSection),
    /// Save the settings to a file the user picks.
    ExportSettings,
    SettingsExported(Option<Result<String, String>>),
    /// Read the settings from a file the user picks, uncommitted.
    ImportSettings,
    /// The path and the text of that file, or why it could not be read.
    SettingsPicked(Option<Result<(String, String), String>>),
    /// Options window: commit and close.
    Ok,
    /// Options window: put the changes back and close, without asking.
    Close,
    /// Restore Defaults pressed: ask first.
    RestoreAsk,
    /// The Restore Defaults question answered No.
    RestoreDeny,
    /// Options > Graphics: pin a backend (applies at next launch).
    #[cfg(not(target_arch = "wasm32"))]
    GraphicsBackendChanged(crate::gpu_backend::BackendChoice),
    /// Options > Graphics: force the packed compatibility renderer.
    #[cfg(not(target_arch = "wasm32"))]
    GraphicsCompatToggled(bool),
    /// Options > Graphics: prefer OpenGL on older GPUs.
    #[cfg(not(target_arch = "wasm32"))]
    GraphicsLegacyGlToggled(bool),
    /// Set CURSORSIZE from the Display-page slider.
    CursorSizeChanged(i32),
    /// Set PICKBOX from the Selection-page slider.
    PickBoxChanged(i32),
    /// Set APERTURE (object-snap capture radius) from the Selection-page slider.
    ApertureChanged(i32),
    ReviewNoteNameChanged(String),
    /// AUTOCOMPLETEMODE: whether typing lists the matching commands.
    AutocompleteChanged(bool),
    CommandDescriptionsChanged(bool),
    SuggestionsAtCommandLineChanged(bool),
    /// Show or leave out one kind of match in the suggestion list, by its bit.
    SuggestionKindToggled(u16),
    CommandLineFollowActiveTabChanged(bool),
    /// Set CURSORTYPE from Options.
    CursorTypeChanged(crate::ui::prefs::CursorType),
    /// Set the model-space lineweight preview scale from Options.
    LineweightDisplayScaleChanged(i32),
    /// Set LINESMOOTHING from Options.
    LineSmoothingChanged(bool),
    LineweightsAlwaysChanged(bool),
    /// Edit the optional crosshair RGB value; blank restores automatic contrast.
    CrosshairColorChanged(String),
    CommandTextColorChanged(String),
    /// Options → Files: the default template for new drawings.
    QnewTemplateChanged(String),
    QnewTemplateBrowse,
    /// Options → Open and Save: preserve, structured-by-type, or flat packages.
    TransmittalLayoutChanged(crate::io::transmit::TransmittalLayout),
    /// Set the default type/version used when first saving a new drawing.
    DefaultSaveFormatChanged(String),
    /// Change Model Space canvas mode (MatchTheme, ClassicDark, Custom).
    ModelSpaceModeChanged(crate::ui::prefs::ModelSpaceMode),
    /// Change Model Space custom background color as hex or empty for default.
    ModelSpaceBgChanged(String),
    /// Change Paper Space custom sheet background color as hex or empty for default.
    PaperSpaceBgChanged(String),
    /// Change Paper Space desk surround background (#RRGGBB).
    DeskSpaceBgChanged(String),
    /// Change Grid opacity percentage (5–100).
    GridOpacityChanged(u8),
    /// Change the opacity percentage of the major grid lines (5–100).
    GridMajorOpacityChanged(u8),
    /// Change the opacity percentage of the grid axis lines (5–100).
    GridAxisOpacityChanged(u8),
    /// Turn the AutoSnap Magnet on or off (the crosshairs lock onto a snap point).
    AutoSnapMagnetChanged(bool),
    /// Toggle "use Shift to add to selection"; this is the inverse of PICKADD.
    ShiftToAddToggled(bool),
    PickDragModeChanged(u8),
    ScalePickModeChanged(u8),
    /// INSUNITSDEFSOURCE, an INSUNITS code.
    InsunitsDefSourceChanged(i16),
    /// INSUNITSDEFTARGET, an INSUNITS code.
    InsunitsDefTargetChanged(i16),
    PickAutoBitToggled(u8, bool),
    PickFirstToggled(bool),
    RolloverChanged(RolloverPrefs),
    /// Toggle keeping a `.bak` copy when overwriting a drawing (ISAVEBAK).
    BackupOnSaveChanged(bool),
    CheckMissingFontsChanged(bool),
    /// Drawings may use every server without a question.
    AllowAllServersChanged(bool),
    /// The text of the server to add.
    ServerInputChanged(String),
    /// Adds the typed server to the allowed ones.
    AddServer,
    RemoveServer(String),
    /// Look for a newer release each time the program starts.
    CheckUpdatesAtStartupChanged(bool),
    /// Open the main window as it was left instead of maximized.
    RememberWindowChanged(bool),
    /// Put a newer release found at startup in place without asking.
    InstallUpdatesAutomaticallyChanged(bool),
    AppMenuRecentChanged(bool),
    StartRecentChanged(bool),
    StartRecentCentreChanged(bool),
    StartTutorialsChanged(bool),
    StartDiscussionsChanged(bool),
    /// Options: open the Plot / Page Setup dialog for every new layout.
    PageSetupOnNewLayoutChanged(bool),
    /// Toggle filled TrueType glyphs (TEXTFILL).
    TextFillChanged(bool),
    /// Change how many prompt lines sit above the command window (CLIPROMPTLINES).
    ClipromptLinesChanged(i32),
    /// Toggle reversing the mouse-wheel zoom direction (ZOOMWHEEL).
    ZoomWheelReversedChanged(bool),
    /// Whether drawings open with the 2D lock (PLANLOCK) on.
    PlanLockChanged(bool),
    NavigationStyleChanged(crate::ui::prefs::NavigationStyle),
    TouchpadPanChanged(bool),
    /// Options: the keypad decimal key always types a point.
    KeypadDecimalPointChanged(bool),
    TypedNumbersChanged(crate::entities::entry::EntryConventions),
    /// Options: show the pull-down menus (MENUBAR).
    MenuBarChanged(bool),
    /// Options: where the pull-down menus show.
    MenuBarPositionChanged(crate::ui::menu_bar::MenuBarPosition),
    /// Options: where the Quick Access Toolbar shows.
    QatPositionChanged(crate::ui::ribbon::QatPosition),
    /// Options: show the status bar (STATUSBAR).
    StatusBarChanged(bool),
    /// Options: new hatches are associative (HPASSOC).
    HatchAssociativeChanged(bool),
    /// Interface scale in percent (Options > Display).
    UiScaleChanged(u16),
    /// Change how far one wheel notch zooms, from the Options slider
    /// (ZOOMFACTOR).
    ZoomFactorChanged(i32),
    /// Edit the Options zoom-factor field; committed when it holds a number,
    /// which is how a value above the system variable's own range is set
    /// (ZOOMFACTOR).
    ZoomFactorInputChanged(String),
    /// Options → User Preferences: right-click behaviour (SHORTCUTMENU).
    RightClickModeChanged(crate::ui::prefs::RightClickMode),
    /// Options → User Preferences: time-sensitive hold threshold, ms.
    RightClickHoldMsChanged(i32),
    /// Options → User Preferences: the right-click menu's submenus open
    /// beside it (true) or inside it, under their row (false).
    ContextSubmenusBesideChanged(bool),
    /// Toggle TEXTEDIT ending after one object (TEXTEDITMODE).
    TextEditModeChanged(bool),
    /// Toggle continued dimensions inheriting the base style (DIMCONTINUEMODE).
    DimContinueModeChanged(bool),
    /// Change which points QDIM measures from (0 endpoints, 1 intersections).
    QdimSnapPriorityChanged(u8),
    /// Change which annotative objects pick up a new scale (ANNOAUTOSCALE).
    AnnoAutoScaleChanged(i8),
    /// Change the polar tracking increment in degrees.
    PolarIncrementChanged(f32),
    /// Toggle drawing the UCS icon at the origin (UCSICON ORigin).
    UcsIconAtOriginChanged(bool),
    /// Choose another folder for fonts or plot styles (`None` result:
    /// cancelled).
    ChooseFolder(MovableFolder),
    /// Use this folder, or the default one for `None`. A support folder
    /// joins the list; `None` empties it.
    FolderChosen(
        MovableFolder,
        Option<std::path::PathBuf>,
    ),
    /// Take the support folder at this place out of the list.
    RemoveSupportFolder(usize),
    /// Change isolines per surface in the current drawing (ISOLINES).
    IsolinesChanged(i16),
    /// The isolines slider was released; rebuild the meshes if it moved.
    IsolinesReleased,
    /// Toggle silhouette edges in the current drawing (DISPSILH).
    DispSilhChanged(bool),
    /// Change surface density U in the current drawing (SURFU).
    SurfaceUChanged(i16),
    /// Change surface density V in the current drawing (SURFV).
    SurfaceVChanged(i16),
    /// Change the surface type in the current drawing (SURFTYPE).
    SurfaceTypeChanged(i16),
    /// Toggle recording composite-solid history in the current drawing (SOLIDHIST).
    SolidHistChanged(bool),
    /// Register or unregister as the .dwg/.dxf handler, from Options. Same
    /// setting the FILEASSOC command carries.
    FileAssocChanged(bool),
    /// Toggle showing driven values/named-parameter names on constraint
    /// pills, from Options. See `show_constraint_values`'s doc comment.
    ShowConstraintValuesChanged(bool),
    /// Switch the interface language and redraw localized views.
    LanguageChanged(crate::i18n::Language),
}

/// A checkbox for each kind of match the suggestion list can show.
fn suggestion_kinds<'a>(hidden: u16) -> Element<'a, Message> {
    use crate::ui::command_line::{SuggestionGroup, COMMANDS_BIT};
    let commands = (COMMANDS_BIT, crate::tr!("cui", "manage-commands"));
    let groups = SuggestionGroup::ALL.map(|group| (group.bit(), group.label().into_owned()));
    iced::widget::Column::with_children(std::iter::once(commands).chain(groups).map(|(bit, label)| {
        iced::widget::checkbox(hidden & bit == 0)
            .label(label)
            .size(15)
            .text_size(12)
            .style(crate::ui::style::panel_look::checkbox_style)
            .on_toggle(move |_| Message::Options(OptionsMsg::SuggestionKindToggled(bit)))
            .into()
    }))
    .spacing(4)
    .into()
}
