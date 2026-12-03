#[cfg(not(target_arch = "wasm32"))]
pub mod graphics;
pub mod spacemouse;
use crate::ui::message::Message;
use crate::ui::prefs::UiThemeConfig;
use crate::ui::prefs::CursorType;
use crate::ui::prefs::RightClickMode;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt};
use iced::widget::{Space, button, column, container, row, scrollable, slider, text, text_input};
use iced::{Background, Border, Element, Fill, Theme};
use std::fmt;
use crate::ui::window::alias_editor::AliasMsg;
use crate::ui::window::plot::PlotMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::SelectionMsg;
use crate::ui::messages::SaveMsg;
use crate::ui::messages::GripMsg;
use crate::ui::messages::PluginMsg;
use crate::ui::messages::SnapMsg;
use crate::ui::messages::StatusBarMsg;
use crate::ui::messages::PanelsMsg;
use crate::ui::messages::FileOpenMsg;
use crate::ui::window::drawing_units::DrawingUnitsMsg;
use crate::ui::messages::ColorWindowMsg;
use crate::ui::messages::ShortcutsPanelMsg;

/// Width of the vertical tab rail. Wide enough for the longest translated
/// page name; German and Russian are the ones that set it.
const TAB_RAIL_WIDTH: f32 = 178.0;
/// The dialog's own size when the modal is laid out intrinsically.
const DIALOG_WIDTH: f32 = 880.0;
const DIALOG_HEIGHT: f32 = 620.0;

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
    /// ETRANSMIT/ARCHIVE: preserve, structured-by-type, or flat layout.
    pub transmittal_layout: crate::io::transmit::TransmittalLayout,
    /// TEXTFILL: fill TrueType glyphs rather than drawing them hollow.
    pub textfill: bool,
    /// CLIPROMPTLINES: prompt lines shown above the command window.
    pub cliprompt_lines: i32,
    /// COMMANDLINEFADETIME: how long overlay history lines stay visible, in ms.
    pub commandline_fade_ms: i32,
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
    /// HPASSOC: new hatches follow their boundary objects.
    pub hatch_associative: bool,
    /// ZOOMWHEEL: reverse the mouse-wheel zoom direction.
    pub zoom_wheel_reversed: bool,
    /// Which mouse gestures pan and orbit the model view.
    pub navigation_style: crate::ui::prefs::NavigationStyle,
    /// Scroll pans and Ctrl+scroll zooms (touchpads).
    pub touchpad_pan: bool,
    /// The numeric keypad's decimal key always types a decimal point.
    pub keypad_decimal_point: bool,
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
    /// UCSICON: show the UCS icon.
    pub show_ucs_icon: bool,
    /// UCSICON ORigin: draw it at the origin rather than the corner.
    pub ucs_icon_at_origin: bool,
    /// SHORTCUTMENU: what a right-click in the drawing area does.
    pub right_click_mode: RightClickMode,
    /// SHORTCUTMENUDURATION: time-sensitive hold threshold, ms.
    pub right_click_hold_ms: i32,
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
    /// The user's support files folder, when one is chosen.
    pub support: Option<String>,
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

/// A colour swatch that opens the Select Color panel when clicked.
///
/// The swatch sits beside the hex field rather than replacing it: typing
/// `#1E1E1E` stays the fastest way to reproduce an exact colour, while the
/// panel is for choosing one by eye.
fn color_swatch<'a>(target: crate::ui::messages::UiColor, [r, g, b]: [u8; 3]) -> Element<'a, Message> {
    let swatch = container(Space::new())
        .width(28)
        .height(22)
        .style(move |theme: &Theme| container::Style {
            background: Some(Background::Color(iced::Color::from_rgb8(r, g, b))),
            border: Border {
                color: theme.palette().background.strong.color,
                width: 1.0,
                radius: 3.0.into(),
            },
            ..Default::default()
        });
    button(swatch)
        .on_press(Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
            crate::ui::messages::ColorPickTarget::Interface(target),
            document::types::Color::Rgb { r, g, b },
        )))
        .padding(0)
        .style(button::text)
        .into()
}

#[allow(clippy::too_many_arguments)]
pub fn view_window<'a>(
    default_save_format: &'a str,
    file_assoc_enabled: bool,
    show_constraint_values: bool,
    ui_theme: &'a UiThemeConfig,
    theme_color_inputs: &'a [String; 6],
    language: crate::i18n::Language,
    active_tab: OptionsTab,
    cursor_size: i32,
    selection: SelectionPrefs,
    prefs: AppPrefs,
    spacemouse: Element<'a, Message>,
    graphics: Element<'a, Message>,
    snap_angle_input: &'a str,
    zoom_factor_input: &'a str,
    drawing_prefs: DrawingPrefs,
    folders: Folders,
    qnew_template: &'a str,
    double_click_block_refedit: bool,
    double_click_block_attedit: bool,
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
    model_space: &'a crate::ui::prefs::ModelSpaceThemeConfig,
    model_bg_input: &'a str,
    paper_bg_input: &'a str,
    desk_bg_input: &'a str,
    dirty: bool,
    close_confirm: bool,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let selected_format = crate::io::SAVE_FORMAT_OPTIONS
        .iter()
        .copied()
        .find(|candidate| *candidate == default_save_format);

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

    let mut color_controls = column![].spacing(8);
    for (index, (label, color)) in colors.into_iter().enumerate() {
        let [r, g, bl, _] = color.into_rgba8();
        let swatch = color_swatch(crate::ui::messages::UiColor::Theme(index), [r, g, bl]);
        color_controls = color_controls.push(
            row![
                text(label).size(12).width(110),
                swatch,
                text_input("#RRGGBB", theme_color_inputs[index].as_str())
                    .on_input(move |value| Message::Options(OptionsMsg::ThemeColorChanged(index, value)))
                    .width(130),
            ]
            .spacing(10)
            .align_y(iced::Center),
        );
    }

    // Changes show at once but are committed by OK / Apply; Close puts them
    // back (asking first when there is something to lose).
    let ok = dialog_button(crate::t!("OK"), Message::Options(OptionsMsg::Ok), true);
    let apply = dialog_button_styled_opt(
        crate::t!("Apply"),
        dirty.then_some(Message::Options(OptionsMsg::Apply)),
        if dirty {
            button::secondary
        } else {
            button::text
        },
    );
    let close = dialog_button(crate::tr!("action", "close"), Message::Options(OptionsMsg::Close), false);
    let restore = dialog_button(
        crate::t!("Restore Defaults"),
        Message::Options(OptionsMsg::RestoreDefaults),
        false,
    );

    let general = column![
        text(crate::tr!("options", "language-section")).size(15),
        Space::new().height(10),
        row![
            text(crate::tr!("options", "language-label"))
                .size(12)
                .width(150),
            crate::ui::dropdown_list::pick_list(selected_language, language_options, |choice| {
                choice.label.clone()
            },)
            .on_select(|choice| Message::Options(OptionsMsg::LanguageChanged(choice.value)))
            .width(sizing.width),
        ]
        .spacing(12)
        .align_y(iced::Center),
        Space::new().height(24),
        text(crate::t!("Applications")).size(15),
        Space::new().height(10),
        row![
            text(crate::t!("Installed plugins and their sources"))
                .size(12)
                .width(Fill),
            button(text(crate::t!("Plugins…")).size(11))
                .on_press(Message::Plugin(PluginMsg::ManagerOpen))
                .padding([4, 10])
                .style(button::secondary),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            text(crate::t!("Keyboard shortcuts")).size(12).width(Fill),
            button(text(crate::t!("Keyboard Shortcuts…")).size(11))
                .on_press(Message::ShortcutsPanel(ShortcutsPanelMsg::Open))
                .padding([4, 10])
                .style(button::secondary),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            text(crate::t!("Command aliases")).size(12).width(Fill),
            button(text(crate::t!("Command Aliases…")).size(11))
                .on_press(Message::Alias(AliasMsg::EditorOpen))
                .padding([4, 10])
                .style(button::secondary),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(22),
        text(crate::t!("Plotting")).size(15),
        Space::new().height(10),
        row![
            text(crate::t!("Plot device, paper, scale and plot styles"))
                .size(12)
                .width(Fill),
            button(text(crate::t!("Plot and Page Setup…")).size(11))
                .on_press(Message::Plot(PlotMsg::DialogOpen))
                .padding([4, 10])
                .style(button::secondary),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            iced::widget::checkbox(prefs.page_setup_on_new_layout)
                .on_toggle(|v0| Message::Options(OptionsMsg::PageSetupOnNewLayoutChanged(v0)))
                .size(15),
            text(crate::t!("Show the page setup for new layouts")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
    ]
    .spacing(0)
    .width(sizing.width);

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

    // Saving preferences, gathered onto one page. The format and the file
    // association were on General, which had become a page of three unrelated
    // controls; the autosave interval and the backup toggle have existed since
    // #205 with no control at all.
    let open_and_save = column![
        text(crate::t!("Open and Save")).size(15),
        Space::new().height(10),
        Space::new().height(10),
        row![
            text(crate::tr!("options", "default-save-format-label"))
                .size(12)
                .width(150),
            crate::ui::dropdown_list::pick_list(
                selected_format,
                // Drawings, not the template entry (the list's last).
                &crate::io::SAVE_FORMAT_OPTIONS[..crate::io::SAVE_FORMAT_OPTIONS.len() - 1],
                |value| value.to_string(),
            )
            .on_select(|format: &str| Message::Options(OptionsMsg::DefaultSaveFormatChanged(format.to_string())))
            .width(sizing.width),
        ]
        .spacing(12)
        .align_y(iced::Center),
        Space::new().height(8),
        text(crate::tr!("options", "default-save-format-help"))
            .size(11)
            .width(sizing.width),
        Space::new().height(14),
        row![
            iced::widget::checkbox(file_assoc_enabled)
                .on_toggle(|v0| Message::Options(OptionsMsg::FileAssocChanged(v0)))
                .size(15),
            text(crate::t!("Open .dwg and .dxf files with Open CAD Studio")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(6),
        text(crate::t!(
            "Also installs the application and file-type icons the desktop shows."
        ))
        .size(11)
        .width(sizing.width),
        Space::new().height(14),
        row![
            iced::widget::checkbox(show_constraint_values)
                .on_toggle(|v0| Message::Options(OptionsMsg::ShowConstraintValuesChanged(v0)))
                .size(15),
            text(crate::t!(
                "Show values and parameter names on constraint markers"
            ))
            .size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(6),
        text(crate::t!(
            "On by default. Turn off to show just the constraint glyph in the viewport — \
             enough to see that a constraint is present — without the driven value or named \
             parameter text covering nearby geometry."
        ))
        .size(11)
        .width(sizing.width),
        Space::new().height(22),
        text(crate::t!("File Safety")).size(15),
        Space::new().height(10),
        row![
            text(crate::t!("Automatic save")).size(12).width(150),
            slider(
                0..=120,
                prefs.savetime_min.clamp(0, 120),
                |v0| Message::Save(SaveMsg::TimeChanged(v0))
            )
            .step(1)
            .width(Fill),
            text(if prefs.savetime_min <= 0 {
                crate::t!("Off").into_owned()
            } else {
                format!("{} min", prefs.savetime_min)
            })
            .size(11)
            .width(52),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(6),
        text(crate::t!(
            "Minutes between recovery saves to a .sv$ file; 0 turns it off (SAVETIME)."
        ))
        .size(11)
        .width(sizing.width),
        Space::new().height(14),
        row![
            iced::widget::checkbox(prefs.backup_on_save)
                .on_toggle(|v0| Message::Options(OptionsMsg::BackupOnSaveChanged(v0)))
                .size(15),
            text(crate::t!(
                "Keep a .bak copy when overwriting a drawing (ISAVEBAK)"
            ))
            .size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(8),
        row![
            iced::widget::checkbox(prefs.check_missing_fonts)
                .on_toggle(|v0| Message::Options(OptionsMsg::CheckMissingFontsChanged(v0)))
                .size(15),
            text(crate::t!("Missing fonts")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(14),
        row![
            text(crate::tr!("options", "transmittal-layout-label"))
                .size(12)
                .width(150),
            crate::ui::dropdown_list::pick_list(
                selected_transmittal_layout,
                transmittal_layout_options,
                |choice: &Labelled<crate::io::transmit::TransmittalLayout>| choice.label.clone(),
            )
            .on_select(|choice: Labelled<crate::io::transmit::TransmittalLayout>| {
                Message::Options(OptionsMsg::TransmittalLayoutChanged(choice.value))
            })
            .width(Fill),
        ]
        .spacing(12)
        .align_y(iced::Center),
        Space::new().height(6),
        text(crate::tr!("options", "transmittal-layout-help"))
            .size(11)
            .width(sizing.width),
    ]
    .spacing(0)
    .width(sizing.width);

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

    let selected_window_color = color_choice_options
        .iter()
        .find(|c| c.value == model_space.selection_window_color)
        .cloned()
        .unwrap_or_else(|| Labelled {
            value: model_space.selection_window_color,
            label: format!("ACI {}", model_space.selection_window_color),
        });

    let selected_crossing_color = color_choice_options
        .iter()
        .find(|c| c.value == model_space.selection_crossing_color)
        .cloned()
        .unwrap_or_else(|| Labelled {
            value: model_space.selection_crossing_color,
            label: format!("ACI {}", model_space.selection_crossing_color),
        });

    let selected_highlight_color = color_choice_options
        .iter()
        .find(|c| c.value == model_space.selection_highlight_color)
        .cloned()
        .unwrap_or_else(|| Labelled {
            value: model_space.selection_highlight_color,
            label: format!("ACI {}", model_space.selection_highlight_color),
        });

    let selected_grip_color = color_choice_options
        .iter()
        .find(|c| c.value == model_space.grip_color)
        .cloned()
        .unwrap_or_else(|| Labelled {
            value: model_space.grip_color,
            label: format!("ACI {}", model_space.grip_color),
        });

    let selected_grip_hot = color_choice_options
        .iter()
        .find(|c| c.value == model_space.grip_hot)
        .cloned()
        .unwrap_or_else(|| Labelled {
            value: model_space.grip_hot,
            label: format!("ACI {}", model_space.grip_hot),
        });

    let selected_grip_hover = color_choice_options
        .iter()
        .find(|c| c.value == model_space.grip_hover)
        .cloned()
        .unwrap_or_else(|| Labelled {
            value: model_space.grip_hover,
            label: format!("ACI {}", model_space.grip_hover),
        });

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

    let mut display = column![
        text(crate::tr!("options", "theme-section")).size(15),
        Space::new().height(10),
        row![
            text(crate::tr!("options", "theme-label"))
                .size(12)
                .width(150),
            crate::ui::dropdown_list::pick_list(selected_theme, theme_options, |choice| choice
                .label
                .clone(),)
            .on_select(|choice| Message::Options(OptionsMsg::ThemeChanged(choice.value)))
            .width(sizing.width),
        ]
        .spacing(12)
        .align_y(iced::Center),
        Space::new().height(8),
        text(crate::tr!("options", "theme-help"))
            .size(11)
            .width(sizing.width),
        Space::new().height(12),
        color_controls,
        Space::new().height(8),
        row![
            iced::widget::checkbox(ui_theme.exact_icon_colors)
                .on_toggle(|on| Message::Options(OptionsMsg::ExactIconColorsChanged(on)))
                .size(15),
            text(crate::tr!("options", "exact-icon-colors")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(16),
        // A list, not a slider: the dialog rescales under the cursor as the
        // value changes, which would drag a slider along with it.
        row![
            text(crate::t!("Interface scale")).size(12).width(150),
            crate::ui::dropdown_list::pick_list(
                Some(format!("{}%", prefs.ui_scale_percent)),
                (75u16..=200)
                    .step_by(5)
                    .map(|p| format!("{p}%"))
                    .collect::<Vec<_>>(),
                |label: &String| label.clone(),
            )
            .on_select(|label: String| {
                Message::Options(OptionsMsg::UiScaleChanged(label.trim_end_matches('%').parse().unwrap_or(100)))
            })
            .width(sizing.width),
        ]
        .spacing(12)
        .align_y(iced::Center),
        Space::new().height(24),
        row![
            text(crate::t!("Model Space Appearance")).size(15),
            Space::new().width(Fill),
            button(text(crate::t!("Restore Defaults")).size(11))
                .on_press(Message::Options(OptionsMsg::RestoreModelSpaceDisplayDefaults))
                .padding([4, 10])
                .style(button::secondary),
        ]
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            text(crate::t!("Canvas mode")).size(12).width(140),
            crate::ui::dropdown_list::pick_list(selected_mode, mode_options, |choice| choice
                .label
                .clone(),)
            .on_select(|choice| Message::Options(OptionsMsg::ModelSpaceModeChanged(choice.value)))
            .width(Fill),
        ]
        .spacing(10)
        .align_y(iced::Center),
    ];

    if model_space.mode == crate::ui::prefs::ModelSpaceMode::Custom {
        display = display.push(Space::new().height(10)).push(
            row![
                text(crate::t!("Model background")).size(12).width(140),
                color_swatch(crate::ui::messages::UiColor::ModelBackground, model_bg_rgb),
                text_input("#RRGGBB", model_bg_input)
                    .on_input(|v0| Message::Options(OptionsMsg::ModelSpaceBgChanged(v0)))
                    .width(150),
            ]
            .spacing(10)
            .align_y(iced::Center),
        );
    }

    display = display.push(Space::new().height(10)).push(
        row![
            text(crate::t!("Paper background")).size(12).width(140),
            color_swatch(crate::ui::messages::UiColor::PaperBackground, paper_bg_rgb),
            text_input("#RRGGBB", paper_bg_input)
                .on_input(|v0| Message::Options(OptionsMsg::PaperSpaceBgChanged(v0)))
                .width(150),
        ]
        .spacing(10)
        .align_y(iced::Center),
    );

    display = display.push(Space::new().height(10)).push(
        row![
            text(crate::t!("Desk surround")).size(12).width(140),
            color_swatch(crate::ui::messages::UiColor::DeskBackground, desk_bg_rgb),
            text_input("#RRGGBB", desk_bg_input)
                .on_input(|v0| Message::Options(OptionsMsg::DeskSpaceBgChanged(v0)))
                .width(150),
        ]
        .spacing(10)
        .align_y(iced::Center),
    );

    display = display
        .push(Space::new().height(10))
        .push(
            row![
                text(crate::t!("Grid opacity")).size(12).width(140),
                slider(5..=100, model_space.grid_opacity.clamp(5, 100), |v0| Message::Options(OptionsMsg::GridOpacityChanged(v0)))
                    .step(1)
                    .width(Fill),
                text(format!("{}%", model_space.grid_opacity.clamp(5, 100)))
                    .size(11)
                    .width(44),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .push(Space::new().height(6))
        .push(
            text(match model_space.mode {
                crate::ui::prefs::ModelSpaceMode::MatchTheme => {
                    crate::t!("Canvas background, grid, and default line colors automatically adapt to the active theme.")
                }
                crate::ui::prefs::ModelSpaceMode::ClassicDark => {
                    crate::t!("Model space canvas remains locked to classic CAD dark charcoal (#212830).")
                }
                crate::ui::prefs::ModelSpaceMode::Custom => {
                    crate::t!("Custom background colors set above are applied to Model and Paper space.")
                }
            })
            .size(11)
            .width(sizing.width),
        )
        .push(Space::new().height(24))
        .push(text(crate::t!("Crosshair")).size(15))
        .push(Space::new().height(10))
        .push(
            row![
                text(crate::t!("Crosshair size")).size(12).width(140),
                slider(1..=100, cursor_size.clamp(1, 100), |v0| Message::Options(OptionsMsg::CursorSizeChanged(v0)))
                    .step(1)
                    .width(Fill),
                text(format!("{}%", cursor_size.clamp(1, 100)))
                    .size(11)
                    .width(44),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .push(Space::new().height(10))
        .push(
            row![
                text(crate::t!("Cursor type")).size(12).width(140),
                crate::ui::dropdown_list::pick_list(
                    selected_cursor,
                    cursor_options,
                    |choice| choice.label.clone(),
                )
                .on_select(|choice| Message::Options(OptionsMsg::CursorTypeChanged(choice.value)))
                .width(Fill),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .push(Space::new().height(10))
        .push(
            row![
                text(crate::t!("Crosshair color")).size(12).width(140),
                crosshair_swatch,
                text_input(crate::t!("#RRGGBB or blank").as_ref(), crosshair_color_input)
                    .on_input(|v0| Message::Options(OptionsMsg::CrosshairColorChanged(v0)))
                    .width(150),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .push(Space::new().height(10))
        .push(
            row![
                text(crate::t!("Snap marker color")).size(12).width(140),
                snap_swatch,
                text_input(crate::t!("#RRGGBB or blank").as_ref(), snap_marker_color_input)
                    .on_input(|v0| Message::Snap(SnapMsg::MarkerColorChanged(v0)))
                    .width(150),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .push(Space::new().height(10))
        .push(
            row![
                text(crate::t!("Command line text color")).size(12).width(140),
                command_swatch,
                text_input(crate::t!("#RRGGBB or blank").as_ref(), command_text_color_input)
                    .on_input(|v0| Message::Options(OptionsMsg::CommandTextColorChanged(v0)))
                    .width(150),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .push(Space::new().height(6))
        .push(
            text(crate::t!("Leave the color blank to keep automatic viewport contrast."))
                .size(11)
                .width(sizing.width),
        )
        .push(Space::new().height(24))
        .push(text(crate::t!("Lineweight")).size(15))
        .push(Space::new().height(10))
        .push(
            row![
                iced::widget::checkbox(lineweight_display)
                    .on_toggle(|_| Message::StatusBar(StatusBarMsg::ToggleLineweightDisplay))
                    .size(15),
                text(crate::t!("Show Lineweight")).size(12),
            ]
            .spacing(8)
            .align_y(iced::Center),
        )
        .push(Space::new().height(10))
        .push(
            row![
                iced::widget::checkbox(line_smoothing)
                    .on_toggle(|on| Message::Options(OptionsMsg::LineSmoothingChanged(on)))
                    .size(15),
                text(crate::t!("Smooth lines")).size(12),
            ]
            .spacing(8)
            .align_y(iced::Center),
        )
        .push(Space::new().height(10))
        .push(
            row![
                text(crate::t!("Model display scale")).size(12).width(140),
                slider(
                    25..=200,
                    lineweight_display_scale.clamp(25, 200),
                    |v0| Message::Options(OptionsMsg::LineweightDisplayScaleChanged(v0)),
                )
                .step(1)
                .width(Fill),
                text(format!("{}%", lineweight_display_scale.clamp(25, 200)))
                    .size(11)
                    .width(44),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .push(Space::new().height(6))
        .push(
            text(crate::t!("Changes the on-screen width in Model without affecting plotted output."))
                .size(11)
                .width(sizing.width),
        )
        .push(Space::new().height(14))
        .push(
            row![
                iced::widget::checkbox(prefs.textfill)
                    .on_toggle(|v0| Message::Options(OptionsMsg::TextFillChanged(v0)))
                    .size(15),
                text(crate::t!("Fill TrueType glyphs (TEXTFILL)")).size(12),
            ]
            .spacing(8)
            .align_y(iced::Center),
        )
        .push(Space::new().height(24))
        .push(text(crate::t!("Window Elements")).size(15))
        .push(Space::new().height(10))
        .push(
            row![
                iced::widget::checkbox(prefs.show_menu_bar)
                    .on_toggle(|v0| Message::Options(OptionsMsg::MenuBarChanged(v0)))
                    .size(15),
                text(crate::t!("Show the menu bar (MENUBAR)")).size(12),
            ]
            .spacing(8)
            .align_y(iced::Center),
        )
        .push(Space::new().height(8))
        .push(
            row![
                text(crate::tr!("interface-settings", "menu-bar-position-label"))
                    .size(12)
                    .width(150),
                crate::ui::dropdown_list::pick_list(
                    selected_menu_bar_position,
                    menu_bar_positions,
                    |choice| choice.label.clone(),
                )
                .on_select(|choice| Message::Options(OptionsMsg::MenuBarPositionChanged(choice.value)))
                .width(sizing.width),
            ]
            .spacing(12)
            .align_y(iced::Center),
        )
        .push(Space::new().height(8))
        .push(
            row![
                iced::widget::checkbox(prefs.show_ribbon)
                    .on_toggle(|v0| Message::Ribbon(RibbonMsg::VisibleChanged(v0)))
                    .size(15),
                text(crate::t!("Show the ribbon (RIBBON / RIBBONCLOSE)")).size(12),
            ]
            .spacing(8)
            .align_y(iced::Center),
        )
        .push(Space::new().height(8))
        .push(
            row![
                text(crate::tr!("interface-settings", "qat-position-label"))
                    .size(12)
                    .width(150),
                crate::ui::dropdown_list::pick_list(
                    selected_qat_position,
                    qat_positions,
                    |choice| choice.label.clone(),
                )
                .on_select(|choice| Message::Options(OptionsMsg::QatPositionChanged(choice.value)))
                .width(sizing.width),
            ]
            .spacing(12)
            .align_y(iced::Center),
        )
        .push(Space::new().height(8))
        .push(
            row![
                iced::widget::checkbox(prefs.show_status_bar)
                    .on_toggle(|v0| Message::Options(OptionsMsg::StatusBarChanged(v0)))
                    .size(15),
                text(crate::tr!("interface-settings", "show-status-bar")).size(12),
            ]
            .spacing(8)
            .align_y(iced::Center),
        )
        .push(Space::new().height(8))
        .push(
            row![
                iced::widget::checkbox(prefs.ribbon_centered)
                    .on_toggle(|v0| Message::Ribbon(RibbonMsg::CenteredChanged(v0)))
                    .size(15),
                text(crate::tr!("ribbon-menu", "center-ribbon")).size(12),
            ]
            .spacing(8)
            .align_y(iced::Center),
        )
        .push(Space::new().height(8))
        .push(
            row![
                iced::widget::checkbox(prefs.ribbon_wheel_tabs)
                    .on_toggle(|v0| Message::Ribbon(RibbonMsg::WheelTabsChanged(v0)))
                    .size(15),
                text(crate::tr!("ribbon-menu", "wheel-switches-tabs")).size(12),
            ]
            .spacing(8)
            .align_y(iced::Center),
        )
        .push(Space::new().height(24))
        .push(text(crate::t!("Command Line")).size(15))
        .push(Space::new().height(10))
        .push(
            row![
                text(crate::t!("Prompt lines")).size(12).width(140),
                slider(
                    0..=50,
                    prefs.cliprompt_lines.clamp(0, 50),
                    |v0| Message::Options(OptionsMsg::ClipromptLinesChanged(v0)),
                )
                .step(1)
                .width(Fill),
                text(prefs.cliprompt_lines.clamp(0, 50).to_string())
                    .size(11)
                    .width(44),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .push(Space::new().height(6))
        .push(
            text(crate::t!(
                "Temporary prompt lines shown above the command window (CLIPROMPTLINES)."
            ))
            .size(11)
            .width(sizing.width),
        )
        .push(Space::new().height(12))
        .push(
            row![
                text(crate::t!("History fade time")).size(12).width(140),
                slider(
                    0..=60000,
                    prefs.commandline_fade_ms.clamp(0, 60000),
                    |v0| Message::CommandLine(CommandLineMsg::FadeChanged(v0)),
                )
                .step(250)
                .width(Fill),
                text(if prefs.commandline_fade_ms <= 0 {
                    crate::t!("Never").into_owned()
                } else {
                    format!("{:.1} s", prefs.commandline_fade_ms as f32 / 1000.0)
                })
                .size(11)
                .width(44),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .push(Space::new().height(6))
        .push(
            text(crate::t!(
                "How long overlay history lines stay visible; 0 means never fade (COMMANDLINEFADETIME)."
            ))
            .size(11)
            .width(sizing.width),
        )
        .push(Space::new().height(12))
        .push(
            row![
                text(crate::t!("Command line opacity")).size(12).width(140),
                slider(
                    20..=100,
                    prefs.command_line_opacity.clamp(20, 100),
                    |v0| Message::CommandLine(CommandLineMsg::OpacityChanged(v0)),
                )
                .step(5u8)
                .width(Fill),
                text(format!("{}%", prefs.command_line_opacity)).size(11).width(44),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .push(Space::new().height(12))
        .push({
            // The interface font first (stored as ""), then the installed
            // families.
            let default_label = crate::t!("Interface font").into_owned();
            let mut families = vec![default_label.clone()];
            families.extend(crate::scene::text::sysfont::picker_families());
            let selected = if prefs.command_line_font.is_empty() {
                default_label.clone()
            } else {
                prefs.command_line_font.clone()
            };
            row![
                text(crate::t!("Command line font")).size(12).width(140),
                crate::ui::dropdown_list::pick_list(Some(selected), families, |family| family.clone())
                    .on_select(move |family| {
                        Message::CommandLine(CommandLineMsg::FontChanged(if family == default_label {
                            String::new()
                        } else {
                            family
                        }))
                    })
                    .width(Fill),
                crate::ui::dropdown_list::pick_list(
                    Some(prefs.command_line_font_size),
                    (8..=24u16).collect::<Vec<_>>(),
                    |size| size.to_string(),
                )
                .on_select(|v0| Message::CommandLine(CommandLineMsg::FontSizeChanged(v0)))
                .width(60),
            ]
            .spacing(10)
            .align_y(iced::Center)
        });

    let display_element = display.spacing(0).width(sizing.width);

    let selection = column![
        text(crate::t!("Selection")).size(15),
        Space::new().height(10),
        row![
            text(crate::t!("Pick box size")).size(12).width(140),
            slider(0..=50, selection.pick_box.clamp(0, 50), |v0| Message::Options(OptionsMsg::PickBoxChanged(v0)))
                .step(1)
                .width(Fill),
            text(selection.pick_box.clamp(0, 50).to_string())
                .size(11)
                .width(44),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(8),
        text(crate::t!(
            "Controls both the visible selection box and the click aperture."
        ))
        .size(11)
        .width(sizing.width),
        Space::new().height(10),
        row![
            text(crate::t!("Aperture size")).size(12).width(140),
            slider(
                crate::snap::MIN_OSNAP_RADIUS_PX as i32..=crate::snap::MAX_OSNAP_RADIUS_PX as i32,
                selection.aperture,
                |v0| Message::Options(OptionsMsg::ApertureChanged(v0)),
            )
            .step(1)
            .width(Fill),
            text(selection.aperture.to_string()).size(11).width(44),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(8),
        text(crate::t!("How close, in pixels, the cursor must come to catch an object snap."))
            .size(11)
            .width(sizing.width),
        Space::new().height(24),
        text(crate::t!("Selection Modes")).size(15),
        Space::new().height(10),
        row![
            // Checked is the inverse of PICKADD: plain clicks replace and Shift adds.
            iced::widget::checkbox(!selection.pick_add)
                .on_toggle(|v0| Message::Options(OptionsMsg::ShiftToAddToggled(v0)))
                .size(15),
            text(crate::t!("Use Shift to add to selection (PICKADD)")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            iced::widget::checkbox(selection.pick_first)
                .on_toggle(|v0| Message::Options(OptionsMsg::PickFirstToggled(v0)))
                .size(15),
            text(crate::t!("Noun/Verb Selection (PICKFIRST)")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            iced::widget::checkbox(selection.pick_auto & 1 != 0)
                .on_toggle(|checked| Message::Options(OptionsMsg::PickAutoBitToggled(1, checked)))
                .size(15),
            text(crate::t!("Implied Windowing (PICKAUTO)")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            iced::widget::checkbox(selection.pick_auto & 2 != 0)
                .on_toggle(|checked| Message::Options(OptionsMsg::PickAutoBitToggled(2, checked)))
                .size(15),
            text(crate::t!("Allow Press and Drag on Object")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            iced::widget::checkbox(selection.pick_auto & 4 != 0)
                .on_toggle(|checked| Message::Options(OptionsMsg::PickAutoBitToggled(4, checked)))
                .size(15),
            text(crate::t!("Allow Press and Drag for Lasso")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            text(crate::t!("Window Selection Method (PICKDRAG)")).size(12),
            crate::ui::dropdown_list::pick_list(
                Some(selection.pick_drag_mode),
                vec![0_u8, 1, 2],
                |mode| match mode {
                    0 => crate::t!("Two clicks").into_owned(),
                    1 => crate::t!("Press and drag").into_owned(),
                    _ => crate::t!("Two clicks or drag").into_owned(),
                },
            )
            .on_select(|v0| Message::Options(OptionsMsg::PickDragModeChanged(v0)))
            .width(Fill),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            text(crate::t!("Picked SCALE Factor (SCALEPICKMODE)")).size(12),
            crate::ui::dropdown_list::pick_list(
                Some(selection.scale_pick_mode),
                vec![0_u8, 1],
                |mode| match mode {
                    0 => crate::t!("Distance from base point").into_owned(),
                    _ => crate::t!("Relative to selection size").into_owned(),
                },
            )
            .on_select(|v0| Message::Options(OptionsMsg::ScalePickModeChanged(v0)))
            .width(Fill),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            iced::widget::checkbox(selection.selection_cycling)
                .on_toggle(|v0| Message::Selection(SelectionMsg::CyclingChanged(v0)))
                .size(15),
            text(crate::t!("Selection Cycling")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(24),
        row![
            text(crate::t!("Visual Effect Settings")).size(15),
            Space::new().width(Fill),
            button(text(crate::t!("Restore Defaults")).size(11))
                .on_press(Message::Options(OptionsMsg::RestoreSelectionVisualDefaults))
                .padding([4, 10])
                .style(button::secondary),
        ]
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            iced::widget::checkbox(model_space.selection_area)
                .on_toggle(|v0| Message::Selection(SelectionMsg::AreaToggled(v0)))
                .size(15),
            text(crate::t!("Indicate selection area with transparent fill (SELECTIONAREA)"))
                .size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            text(crate::t!("Selection area opacity")).size(12).width(140),
            slider(
                0..=100,
                model_space.selection_opacity.clamp(0, 100),
                |v0| Message::Selection(SelectionMsg::OpacityChanged(v0)),
            )
            .step(1)
            .width(Fill),
            text(format!("{}%", model_space.selection_opacity.clamp(0, 100)))
                .size(11)
                .width(44),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(6),
        text(crate::t!(
            "Transparency of the window and crossing selection areas (SELECTIONAREAOPACITY)."
        ))
        .size(11)
        .width(sizing.width),
        Space::new().height(10),
        row![
            text(crate::t!("Window selection color")).size(12).width(140),
            crate::ui::dropdown_list::pick_list(
                Some(selected_window_color),
                color_choice_options.clone(),
                |choice| choice.label.clone(),
            )
            .on_select(|choice| Message::Selection(SelectionMsg::WindowColorChanged(choice.value)))
            .width(Fill),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            text(crate::t!("Crossing selection color")).size(12).width(140),
            crate::ui::dropdown_list::pick_list(
                Some(selected_crossing_color),
                color_choice_options.clone(),
                |choice| choice.label.clone(),
            )
            .on_select(|choice| Message::Selection(SelectionMsg::CrossingColorChanged(choice.value)))
            .width(Fill),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            iced::widget::checkbox(model_space.selection_effect)
                .on_toggle(|v0| Message::Selection(SelectionMsg::EffectToggled(v0)))
                .size(15),
            text(crate::t!("Show selection effect (SELECTIONEFFECT)")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            text(crate::t!("Selection highlight color")).size(12).width(140),
            crate::ui::dropdown_list::pick_list(
                Some(selected_highlight_color),
                color_choice_options.clone(),
                |choice| choice.label.clone(),
            )
            .on_select(|choice| Message::Selection(SelectionMsg::HighlightColorChanged(choice.value)))
            .width(Fill),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            text(crate::t!("Selection highlight opacity")).size(12).width(140),
            slider(
                10..=100,
                model_space.selection_highlight_opacity.clamp(10, 100),
                |v0| Message::Selection(SelectionMsg::HighlightOpacityChanged(v0)),
            )
            .step(5)
            .width(Fill),
            text(format!("{}%", model_space.selection_highlight_opacity.clamp(10, 100)))
                .size(11)
                .width(44),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            text(crate::t!("Selection highlight extra width")).size(12).width(140),
            slider(
                0..=6,
                model_space.selection_highlight_widen.min(6),
                |v0| Message::Selection(SelectionMsg::HighlightWidenChanged(v0)),
            )
            .step(1)
            .width(Fill),
            text(format!("{} px", model_space.selection_highlight_widen.min(6)))
                .size(11)
                .width(44),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(24),
        text(crate::t!("Preview")).size(15),
        Space::new().height(10),
        row![
            // SELECTIONPREVIEW is a bitmask; bit 1 is the idle rollover and
            // bit 2 the one that runs while a command is gathering objects.
            iced::widget::checkbox(model_space.selection_preview & 1 != 0)
                .on_toggle(|v0| Message::Selection(SelectionMsg::PreviewIdleToggled(v0)))
                .size(15),
            text(crate::t!("Preview selection when no command is active")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            iced::widget::checkbox(model_space.selection_preview & 2 != 0)
                .on_toggle(|v0| Message::Selection(SelectionMsg::PreviewCommandToggled(v0)))
                .size(15),
            text(crate::t!("Preview selection during a command")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(6),
        text(crate::t!(
            "Highlights the object under the cursor before it is picked (SELECTIONPREVIEW)."
        ))
        .size(11)
        .width(sizing.width),
        Space::new().height(24),
        text(crate::t!("Grip Settings")).size(15),
        Space::new().height(10),
        row![
            text(crate::t!("Grip size")).size(12).width(140),
            slider(
                1..=25,
                model_space.grip_size.clamp(1, 25),
                |v0| Message::Grip(GripMsg::SizeChanged(v0)),
            )
            .step(1)
            .width(Fill),
            text(format!("{} px", model_space.grip_size.clamp(1, 25)))
                .size(11)
                .width(44),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            text(crate::t!("Object limit for grips")).size(12).width(140),
            // Values above the slider range remain available through SETVAR.
            slider(
                0..=1000,
                selection.grip_object_limit.clamp(0, 1000),
                |v0| Message::Grip(GripMsg::ObjectLimitChanged(v0)),
            )
            .step(1)
            .width(Fill),
            text(if selection.grip_object_limit == 0 {
                crate::t!("Unlimited").into_owned()
            } else {
                selection.grip_object_limit.to_string()
            })
            .size(11)
            .width(44),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(6),
        text(crate::t!(
            "Past this many selected objects no grips are drawn; 0 removes the limit (GRIPOBJLIMIT)."
        ))
        .size(11)
        .width(sizing.width),
        Space::new().height(10),
        row![
            text(crate::t!("Unselected grip color")).size(12).width(140),
            crate::ui::dropdown_list::pick_list(
                Some(selected_grip_color),
                color_choice_options.clone(),
                |choice| choice.label.clone(),
            )
            .on_select(|choice| Message::Grip(GripMsg::ColorChanged(choice.value)))
            .width(Fill),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            text(crate::t!("Selected/hot grip color")).size(12).width(140),
            crate::ui::dropdown_list::pick_list(
                Some(selected_grip_hot),
                color_choice_options.clone(),
                |choice| choice.label.clone(),
            )
            .on_select(|choice| Message::Grip(GripMsg::HotChanged(choice.value)))
            .width(Fill),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            text(crate::t!("Hover grip color")).size(12).width(140),
            crate::ui::dropdown_list::pick_list(
                Some(selected_grip_hover),
                color_choice_options,
                |choice| choice.label.clone(),
            )
            .on_select(|choice| Message::Grip(GripMsg::HoverChanged(choice.value)))
            .width(Fill),
        ]
        .spacing(10)
        .align_y(iced::Center),
    ]
    .spacing(0)
    .width(sizing.width);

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

    let user_prefs = column![
        text(crate::t!("User Preferences")).size(15),
        Space::new().height(10),
        spacemouse,
        Space::new().height(12),
        text(crate::t!("Navigation style")).size(15),
        Space::new().height(10),
        crate::ui::dropdown_list::pick_list(
            Some(prefs.navigation_style),
            crate::ui::prefs::NavigationStyle::ALL,
            |style| style.to_string(),
        )
        .on_select(|v0| Message::Options(OptionsMsg::NavigationStyleChanged(v0)))
        .text_size(12),
        Space::new().height(12),
        text(crate::t!("Zoom")).size(15),
        Space::new().height(10),
        row![
            iced::widget::checkbox(prefs.zoom_wheel_reversed)
                .on_toggle(|v0| Message::Options(OptionsMsg::ZoomWheelReversedChanged(v0)))
                .size(15),
            text(crate::t!("Reverse mouse wheel zoom (ZOOMWHEEL)")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(8),
        row![
            iced::widget::checkbox(prefs.touchpad_pan)
                .on_toggle(|v0| Message::Options(OptionsMsg::TouchpadPanChanged(v0)))
                .size(15),
            text(crate::t!("Touchpad: scroll pans, Ctrl+scroll or pinch zooms")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(8),
        row![
            iced::widget::checkbox(prefs.keypad_decimal_point)
                .on_toggle(|v0| Message::Options(OptionsMsg::KeypadDecimalPointChanged(v0)))
                .size(15),
            text(crate::t!(
                "Numeric keypad: the decimal key always types a point (off: the layout's character, so a comma separates coordinates)"
            ))
            .size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(12),
        row![
            text(crate::t!("Zoom factor")).size(12).width(150),
            slider(
                crate::ui::prefs::ZOOM_FACTOR_MIN..=crate::ui::prefs::ZOOM_FACTOR_SYSVAR_MAX,
                prefs
                    .zoom_factor
                    .clamp(crate::ui::prefs::ZOOM_FACTOR_MIN, crate::ui::prefs::ZOOM_FACTOR_SYSVAR_MAX),
                |v0| Message::Options(OptionsMsg::ZoomFactorChanged(v0)),
            )
            .step(1)
            .width(Fill),
            text_input("60", zoom_factor_input)
                .on_input(|v0| Message::Options(OptionsMsg::ZoomFactorInputChanged(v0)))
                .width(52),
            text(crate::tf!(
                "{:.1}% a notch",
                crate::ui::prefs::zoom_notch_percent(prefs.zoom_factor)
            ))
            .size(11)
            .width(76),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(6),
        text(crate::t!("How far one wheel notch zooms (ZOOMFACTOR)."))
            .size(11)
            .width(sizing.width),
        Space::new().height(4),
        text(crate::tf!(
            "The slider covers the system variable's {} to {}; the field takes up to {} for a faster wheel.",
            crate::ui::prefs::ZOOM_FACTOR_MIN,
            crate::ui::prefs::ZOOM_FACTOR_SYSVAR_MAX,
            crate::ui::prefs::ZOOM_FACTOR_MAX
        ))
        .size(11)
        .width(sizing.width),
        Space::new().height(24),
        text(crate::t!("Text and Dimensions")).size(15),
        Space::new().height(10),
        row![
            iced::widget::checkbox(prefs.texteditmode)
                .on_toggle(|v0| Message::Options(OptionsMsg::TextEditModeChanged(v0)))
                .size(15),
            text(crate::t!("TEXTEDIT edits one object and ends (TEXTEDITMODE)")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(12),
        row![
            iced::widget::checkbox(prefs.dimension_continue_mode == 1)
                .on_toggle(|v0| Message::Options(OptionsMsg::DimContinueModeChanged(v0)))
                .size(15),
            text(crate::t!(
                "Continued dimensions inherit the base dimension's layer and style (DIMCONTINUEMODE)"
            ))
            .size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(12),
        row![
            text(crate::t!("QDIM origin priority")).size(12).width(150),
            crate::ui::dropdown_list::pick_list(selected_qdim, qdim_options, |choice| choice.label.clone())
                .on_select(|choice| Message::Options(OptionsMsg::QdimSnapPriorityChanged(choice.value)))
                .width(Fill),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(6),
        text(crate::t!(
            "Which points QDIM measures from. Also settable inside the command."
        ))
        .size(11)
        .width(sizing.width),
        Space::new().height(24),
        text(crate::t!("Annotation")).size(15),
        Space::new().height(10),
        row![
            text(crate::t!("Add scales automatically")).size(12).width(150),
            crate::ui::dropdown_list::pick_list(selected_auto_scale, auto_scale_options, |choice| {
                choice.label.clone()
            })
            .on_select(|choice| Message::Options(OptionsMsg::AnnoAutoScaleChanged(choice.value)))
            .width(Fill),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(6),
        text(crate::t!(
            "Which annotative objects pick up a newly set annotation scale (ANNOAUTOSCALE)."
        ))
        .size(11)
        .width(sizing.width),
        Space::new().height(24),
        text(crate::t!("Right-click Customization")).size(15),
        Space::new().height(10),
        row![
            text(crate::t!("Right-click in drawing area")).size(12).width(150),
            crate::ui::dropdown_list::pick_list(
                selected_right_click,
                right_click_options,
                |choice| choice.label.clone(),
            )
            .on_select(|choice| Message::Options(OptionsMsg::RightClickModeChanged(choice.value)))
            .width(Fill),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(12),
        row![
            text(crate::t!("Hold duration")).size(12).width(150),
            slider(
                100..=1000,
                prefs.right_click_hold_ms.clamp(100, 1000),
                |v0| Message::Options(OptionsMsg::RightClickHoldMsChanged(v0))
            )
            .step(50)
            .width(Fill),
            text(format!("{} ms", prefs.right_click_hold_ms.clamp(100, 1000)))
                .size(11)
                .width(52),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(6),
        text(crate::t!(
            "Shortcut menu: right-click always opens the menu. Time-sensitive: a quick click is Enter, holding longer opens the menu (SHORTCUTMENUDURATION)."
        ))
        .size(11)
        .width(sizing.width),

        Space::new().height(24),
        // ── Quad cursor menu ─────────────────────────────────────────────
        // docs/quad-menu.md §3.7: the master switch, the four QUADDISPLAY
        // bits, QUADWIDTH, the hover delay and QUADCOMMANDLAUNCH — each row
        // reported as a `QuadOption` message like its neighbours.
        text(crate::t!("Quad Cursor Menu")).size(15),
        Space::new().height(10),
        row![
            iced::widget::checkbox(prefs.quad_on)
                .on_toggle(|on| Message::QuadOption(crate::ui::messages::QuadOptionMsg::Quad(on)))
                .size(15),
            text(crate::t!("Show the Quad cursor menu (Shift+F12, QUAD)")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(8),
        row![
            iced::widget::checkbox(prefs.quad_on_hover)
                .on_toggle(|on| Message::QuadOption(crate::ui::messages::QuadOptionMsg::OnHover(on)))
                .size(15),
            text(crate::t!("Hover an object: offer its commands")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(8),
        row![
            iced::widget::checkbox(prefs.quad_on_select)
                .on_toggle(|on| Message::QuadOption(crate::ui::messages::QuadOptionMsg::OnSelect(on)))
                .size(15),
            text(crate::t!("A selection offers its shared commands")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(8),
        row![
            iced::widget::checkbox(prefs.quad_on_right_click)
                .on_toggle(|on| Message::QuadOption(crate::ui::messages::QuadOptionMsg::OnRightClick(on)))
                .size(15),
            text(crate::t!("Right-click in the void: creation commands")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(8),
        row![
            iced::widget::checkbox(prefs.quad_suppress_hover_when_selection)
                .on_toggle(|on| {
                    Message::QuadOption(crate::ui::messages::QuadOptionMsg::SuppressHoverWhenSelection(on))
                })
                .size(15),
            text(crate::t!("Suppress the hover quad while a selection exists")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(12),
        row![
            text(crate::t!("Hover delay")).size(12).width(150),
            slider(
                0..=crate::ui::prefs::QUAD_HOVER_DELAY_MAX as i32,
                prefs.quad_hover_delay_ms.clamp(
                    0,
                    crate::ui::prefs::QUAD_HOVER_DELAY_MAX,
                ) as i32,
                |ms| Message::QuadOption(crate::ui::messages::QuadOptionMsg::HoverDelay(ms as u64)),
            )
            .step(50)
            .width(Fill),
            text(format!(
                "{} ms",
                prefs.quad_hover_delay_ms.clamp(
                    0,
                    crate::ui::prefs::QUAD_HOVER_DELAY_MAX,
                )
            ))
            .size(11)
            .width(52),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(12),
        row![
            text(crate::t!("Quad width")).size(12).width(150),
            slider(
                crate::ui::prefs::QUAD_WIDTH_MIN as i32
                    ..=crate::ui::prefs::QUAD_WIDTH_MAX as i32,
                i32::from(prefs.quad_width.clamp(
                    crate::ui::prefs::QUAD_WIDTH_MIN,
                    crate::ui::prefs::QUAD_WIDTH_MAX,
                )),
                |cols| Message::QuadOption(crate::ui::messages::QuadOptionMsg::Width(
                    cols
                        .clamp(
                            crate::ui::prefs::QUAD_WIDTH_MIN as i32,
                            crate::ui::prefs::QUAD_WIDTH_MAX as i32,
                        )
                        as u8
                )),
            )
            .step(1)
            .width(Fill),
            text(format!(
                "{} columns",
                prefs.quad_width.clamp(
                    crate::ui::prefs::QUAD_WIDTH_MIN,
                    crate::ui::prefs::QUAD_WIDTH_MAX,
                )
            ))
            .size(11)
            .width(52),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(12),
        row![
            iced::widget::checkbox(prefs.quad_command_launch)
                .on_toggle(|on| Message::QuadOption(crate::ui::messages::QuadOptionMsg::CommandLaunch(on)))
                .size(15),
            text(crate::t!(
                "Right-click over an object launches its default command directly (QUADCOMMANDLAUNCH)"
            ))
            .size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(6),
        text(crate::t!(
            "The Quad cursor menu appears at the cursor: default commands for what it points at, recent and creation commands otherwise (QUAD, QUADWIDTH)."
        ))
        .size(11)
        .width(sizing.width),
        Space::new().height(24),
        text(crate::t!("Block Edit")).size(15),
        Space::new().height(10),
        row![
            iced::widget::checkbox(double_click_block_refedit)
                .on_toggle(|v0| Message::Options(OptionsMsg::DoubleClickBlockRefeditChanged(v0)))
                .size(15),
            text(crate::t!("Double-click to edit block in-place (REFEDIT)")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(18),
        row![
            iced::widget::checkbox(double_click_block_attedit)
                .on_toggle(|v0| Message::Options(OptionsMsg::DoubleClickBlockAtteditChanged(v0)))
                .size(15),
            text(crate::t!("Double-click attributed blocks to edit attributes (ATTEDIT)")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(24),
        text(crate::t!("Drawing Units")).size(15),
        Space::new().height(10),
        row![
            text(crate::t!("Length, angle and insertion units"))
                .size(12)
                .width(Fill),
            button(text(crate::t!("Drawing Units…")).size(11))
                .on_press(Message::DrawingUnits(DrawingUnitsMsg::OpenDrawingUnits))
                .padding([4, 10])
                .style(button::secondary),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(24),
        text(crate::t!("Hatch")).size(15),
        Space::new().height(10),
        row![
            iced::widget::checkbox(prefs.hatch_associative)
                .on_toggle(|v0| Message::Options(OptionsMsg::HatchAssociativeChanged(v0)))
                .size(15),
            text(crate::t!("New hatches follow their boundaries (HPASSOC)")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
    ]
    .spacing(0)
    .width(sizing.width);

    // Snap modes, grid and object snap stay in the Drafting Settings dialog.
    // These two have no home: Drafting Settings shows the rotation angle but
    // offers only Reset, and the polar increment lives solely in a status-bar
    // pop-up.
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

    let drafting = column![
        text(crate::t!("Drafting")).size(15),
        Space::new().height(10),
        row![
            text(crate::t!("Drafting rotation")).size(12).width(150),
            text_input("0", snap_angle_input)
                .on_input(|v0| Message::Snap(SnapMsg::AngleInputChanged(v0)))
                .width(110),
            text(crate::t!("degrees")).size(11),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(6),
        text(crate::t!(
            "Rotates the crosshair and the snap grid in the active UCS (SNAPANG)."
        ))
        .size(11)
        .width(sizing.width),
        Space::new().height(14),
        row![
            text(crate::t!("Polar tracking increment"))
                .size(12)
                .width(150),
            crate::ui::dropdown_list::pick_list(Some(selected_polar), polar_options, |choice| {
                choice.label.clone()
            })
            .on_select(|choice| Message::Options(OptionsMsg::PolarIncrementChanged(choice.value)))
            .width(Fill),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(14),
        row![
            text(crate::t!("Snap marker size")).size(12).width(150),
            slider(
                1..=20,
                model_space.snap_marker_size.clamp(1, 20),
                |v0| Message::Snap(SnapMsg::MarkerSizeChanged(v0)),
            )
            .step(1)
            .width(Fill),
            text(format!("{} px", model_space.snap_marker_size.clamp(1, 20)))
                .size(11)
                .width(44),
        ]
        .spacing(10)
        .align_y(iced::Center),
        Space::new().height(14),
        row![
            iced::widget::checkbox(prefs.autosnap_magnet)
                .on_toggle(|v0| Message::Options(OptionsMsg::AutoSnapMagnetChanged(v0)))
                .size(15),
            text(crate::t!("Magnet")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(6),
        text(crate::t!(
            "The crosshairs lock onto the object snap point while its marker shows (AUTOSNAP)."
        ))
        .size(11)
        .width(sizing.width),
        Space::new().height(24),
        text(crate::t!("Snap and Grid")).size(15),
        Space::new().height(10),
        row![
            text(crate::t!("Snap modes, grid spacing and object snap"))
                .size(12)
                .width(Fill),
            button(text(crate::t!("Drafting Settings…")).size(11))
                .on_press(Message::StatusBar(StatusBarMsg::ToggleSnapPopup))
                .padding([4, 10])
                .style(button::secondary),
        ]
        .spacing(10)
        .align_y(iced::Center),
    ]
    .spacing(0)
    .width(sizing.width);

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

    let mut modeling = column![
        text(crate::t!("3D Modeling")).size(15),
        Space::new().height(10),
        text(crate::t!("Display Tools")).size(15),
        Space::new().height(10),
        row![
            iced::widget::checkbox(prefs.show_viewcube)
                .on_toggle(|v0| Message::Panels(PanelsMsg::ShowViewCubeChanged(v0)))
                .size(15),
            text(crate::t!("Show the navigation cube (NAVVCUBE)")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            iced::widget::checkbox(prefs.show_ucs_icon)
                .on_toggle(|v0| Message::Panels(PanelsMsg::ShowUcsIconChanged(v0)))
                .size(15),
            text(crate::t!("Show the UCS icon (UCSICON)")).size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
        Space::new().height(10),
        row![
            iced::widget::checkbox(prefs.ucs_icon_at_origin)
                .on_toggle(|v0| Message::Options(OptionsMsg::UcsIconAtOriginChanged(v0)))
                .size(15),
            text(crate::t!(
                "Place the UCS icon at the origin (UCSICON ORigin)"
            ))
            .size(12),
        ]
        .spacing(8)
        .align_y(iced::Center),
    ];

    if drawing_prefs.available {
        modeling = modeling
            .push(Space::new().height(24))
            .push(
                row![
                    text(crate::t!("Display Resolution")).size(15),
                    Space::new().width(10),
                    text(crate::t!("applies to the current drawing")).size(11),
                ]
                .align_y(iced::Center),
            )
            .push(Space::new().height(10))
            .push(
                row![
                    text(crate::t!("Isolines per surface")).size(12).width(150),
                    // Retessellate once when dragging ends.
                    slider(
                        0..=64,
                        drawing_prefs.isolines.clamp(0, 64),
                        |v0| Message::Options(OptionsMsg::IsolinesChanged(v0)),
                    )
                    .step(1i16)
                    .on_release(Message::Options(OptionsMsg::IsolinesReleased))
                    .width(Fill),
                    text(drawing_prefs.isolines.clamp(0, 64).to_string())
                        .size(11)
                        .width(44),
                ]
                .spacing(10)
                .align_y(iced::Center),
            )
            .push(Space::new().height(10))
            .push(
                row![
                    iced::widget::checkbox(drawing_prefs.display_silhouette)
                        .on_toggle(|v0| Message::Options(OptionsMsg::DispSilhChanged(v0)))
                        .size(15),
                    text(crate::t!("Show silhouette edges on solids (DISPSILH)")).size(12),
                ]
                .spacing(8)
                .align_y(iced::Center),
            )
            .push(Space::new().height(10))
            .push(
                row![
                    text(crate::t!("Surface density U")).size(12).width(150),
                    slider(
                        0..=200,
                        drawing_prefs.surface_u.clamp(0, 200),
                        |v0| Message::Options(OptionsMsg::SurfaceUChanged(v0)),
                    )
                    .step(1i16)
                    .width(Fill),
                    text(drawing_prefs.surface_u.clamp(0, 200).to_string())
                        .size(11)
                        .width(44),
                ]
                .spacing(10)
                .align_y(iced::Center),
            )
            .push(Space::new().height(10))
            .push(
                row![
                    text(crate::t!("Surface density V")).size(12).width(150),
                    slider(
                        0..=200,
                        drawing_prefs.surface_v.clamp(0, 200),
                        |v0| Message::Options(OptionsMsg::SurfaceVChanged(v0)),
                    )
                    .step(1i16)
                    .width(Fill),
                    text(drawing_prefs.surface_v.clamp(0, 200).to_string())
                        .size(11)
                        .width(44),
                ]
                .spacing(10)
                .align_y(iced::Center),
            )
            .push(Space::new().height(10))
            .push(
                row![
                    text(crate::t!("Surface type")).size(12).width(150),
                    crate::ui::dropdown_list::pick_list(
                        selected_surface_type,
                        surface_type_options,
                        |choice| choice.label.clone(),
                    )
                    .on_select(|choice| Message::Options(OptionsMsg::SurfaceTypeChanged(choice.value)))
                    .width(Fill),
                ]
                .spacing(10)
                .align_y(iced::Center),
            )
            .push(Space::new().height(24))
            .push(
                row![
                    text(crate::t!("Solid History")).size(15),
                    Space::new().width(10),
                    text(crate::t!("applies to the current drawing")).size(11),
                ]
                .align_y(iced::Center),
            )
            .push(Space::new().height(10))
            .push(
                row![
                    iced::widget::checkbox(drawing_prefs.record_solid_history)
                        .on_toggle(|v0| Message::Options(OptionsMsg::SolidHistChanged(v0)))
                        .size(15),
                    text(crate::t!(
                        "Record the history of composite solids (SOLIDHIST)"
                    ))
                    .size(12),
                ]
                .spacing(8)
                .align_y(iced::Center),
            )
            .push(Space::new().height(10))
            .push(
                row![
                    text(crate::t!("Show solid history")).size(12).width(150),
                    crate::ui::dropdown_list::pick_list(
                        selected_show_history,
                        show_history_options,
                        |choice| choice.label.clone(),
                    )
                    .on_select(|choice| Message::Panels(PanelsMsg::ShowHistChanged(choice.value)))
                    .width(Fill),
                ]
                .spacing(10)
                .align_y(iced::Center),
            );
    }

    let modeling = modeling.spacing(0).width(sizing.width);

    // The page shows where things live and opens the folder — which is the
    // question people are really asking when they go looking for a Files
    // page. Fonts and plot styles can move elsewhere, such as a share on the
    // office network that a whole team uses.
    let folder_row = |label: std::borrow::Cow<'a, str>,
                      path: Option<String>,
                      movable: Option<(MovableFolder, bool)>| {
        let shown = path
            .clone()
            .unwrap_or_else(|| crate::t!("Not available").into_owned());
        let mut open = button(text(crate::t!("Open folder")).size(11))
            .padding([4, 10])
            .style(button::secondary);
        if let Some(path) = path {
            open = open.on_press(Message::FileOpen(FileOpenMsg::OpenFolder(path)));
        }
        let mut buttons = row![open].spacing(6);
        if let Some((folder, moved)) = movable {
            buttons = buttons.push(
                button(text(crate::t!("Change...")).size(11))
                    .padding([4, 10])
                    .style(button::secondary)
                    .on_press(Message::Options(OptionsMsg::ChooseFolder(folder))),
            );
            if moved {
                buttons = buttons.push(
                    button(text(crate::t!("Default")).size(11))
                        .padding([4, 10])
                        .style(button::secondary)
                        .on_press(Message::Options(OptionsMsg::FolderChosen(folder, None))),
                );
            }
        }
        row![
            column![text(label).size(12), text(shown).size(11),]
                .spacing(2)
                .width(Fill),
            buttons,
        ]
        .spacing(10)
        .align_y(iced::Center)
    };
    // Browsers have no folder picker.
    let movable = |folder: MovableFolder, moved: bool| {
        (!cfg!(target_arch = "wasm32")).then_some((folder, moved))
    };

    let files = column![
        text(crate::t!("Files")).size(15),
        Space::new().height(6),
        text(crate::t!("Where the application keeps its own files."))
            .size(11)
            .width(sizing.width),
        Space::new().height(16),
        folder_row(crate::t!("Configuration"), folders.config.clone(), None),
        Space::new().height(12),
        folder_row(
            crate::t!("Plot styles"),
            folders.plot_styles.clone(),
            movable(MovableFolder::PlotStyles, folders.plot_styles_moved),
        ),
        Space::new().height(12),
        folder_row(crate::t!("Plugins"), folders.plugins.clone(), None),
        Space::new().height(12),
        folder_row(crate::t!("Autosave files"), folders.autosave.clone(), None),
        Space::new().height(12),
        folder_row(
            crate::t!("Fonts"),
            folders.fonts.clone(),
            movable(MovableFolder::Fonts, folders.fonts_moved),
        ),
        Space::new().height(12),
        folder_row(
            crate::tr!("support-folder", "label").into(),
            folders.support.clone(),
            movable(MovableFolder::Support, folders.support.is_some()),
        ),
        text(crate::tr!("support-folder", "hint")).size(11),
        Space::new().height(12),
        folder_row(
            crate::t!("Color book locations"),
            folders.color_books.clone(),
            None,
        ),
        Space::new().height(12),
        folder_row(
            crate::t!("Drawing templates"),
            folders.templates.clone(),
            None,
        ),
        Space::new().height(16),
        text(crate::t!("Default template for new drawings")).size(12),
        Space::new().height(4),
        row![
            text_input(crate::t!("Blank drawing").as_ref(), qnew_template)
                .on_input(|v0| Message::Options(OptionsMsg::QnewTemplateChanged(v0)))
                .size(11)
                .width(Fill),
            button(text(crate::t!("Browse...")).size(11))
                .padding([4, 10])
                .style(button::secondary)
                .on_press(Message::Options(OptionsMsg::QnewTemplateBrowse)),
        ]
        .spacing(10)
        .align_y(iced::Center),
    ]
    .spacing(0)
    .width(sizing.width);

    let content: Element<'a, Message> = match active_tab {
        OptionsTab::General => general.into(),
        OptionsTab::Display => display_element.into(),
        OptionsTab::Selection => selection.into(),
        OptionsTab::Files => files.into(),
        OptionsTab::OpenAndSave => open_and_save.into(),
        OptionsTab::Drafting => drafting.into(),
        OptionsTab::Modeling => modeling.into(),
        OptionsTab::UserPreferences => user_prefs.into(),
        OptionsTab::Graphics => graphics,
    };

    // A vertical rail rather than a horizontal strip: the tab names are
    // translated into 21 languages, and a row of them stops fitting long
    // before the list of pages is complete.
    let tab_button = |label, tab| {
        let selected = active_tab == tab;
        button(text(label).size(crate::ui::style::text::UI_LARGE))
            .on_press(Message::Options(OptionsMsg::TabChanged(tab)))
            .padding([7, 12])
            .width(Fill)
            .style(if selected {
                button::primary
            } else {
                button::text
            })
    };
    let tabs = column![
        tab_button(crate::t!("General"), OptionsTab::General),
        tab_button(crate::t!("Files"), OptionsTab::Files),
        tab_button(crate::t!("Open and Save"), OptionsTab::OpenAndSave),
        tab_button(crate::t!("Display"), OptionsTab::Display),
        tab_button(crate::t!("Drafting"), OptionsTab::Drafting),
        tab_button(crate::t!("3D Modeling"), OptionsTab::Modeling),
        tab_button(crate::t!("Selection"), OptionsTab::Selection),
        tab_button(crate::t!("User Preferences"), OptionsTab::UserPreferences),
    ];
    // The web build has no backend to choose, so it has no Graphics page.
    #[cfg(not(target_arch = "wasm32"))]
    let tabs = tabs.push(tab_button(crate::t!("Graphics"), OptionsTab::Graphics));
    let tabs = tabs.spacing(2).width(iced::Length::Fixed(TAB_RAIL_WIDTH));

    let pane = column![
        // Keep the scrollbar in its own lane instead of floating over the
        // controls at the trailing edge of the Options content.
        scrollable(content).spacing(8).height(Fill),
        Space::new().height(12),
        row![restore, Space::new().width(Fill), ok, apply, close].spacing(8),
    ]
    .width(Fill)
    .height(sizing.height);

    let body = row![tabs, Space::new().width(18), pane]
        .width(sizing.width)
        .height(sizing.height);

    let intrinsic = sizing.width == crate::ui::modal::ModalSizing::INTRINSIC.width;
    let main = container(body)
        .style(container::rounded_box)
        .padding([16, 18])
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
    if !close_confirm {
        return main.into();
    }
    crate::ui::modal::discard_guard(
        main,
        Message::Options(OptionsMsg::CloseDiscard),
        Message::Options(OptionsMsg::CloseKeep),
    )
}

/// The Options dialog: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum OptionsMsg {
    /// Open the application-wide Options dialog.
    Open,
    /// Switch the visible page in Options.
    TabChanged(OptionsTab),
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
    /// Options window: commit and close.
    Ok,
    /// Options window: close, asking first when changes would be lost.
    Close,
    CloseDiscard,
    CloseKeep,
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
    /// Choose whether double-clicking a block starts BEDIT or REFEDIT.
    DoubleClickBlockRefeditChanged(bool),
    /// Choose whether double-clicking a block with attributes starts ATTEDIT.
    DoubleClickBlockAtteditChanged(bool),
    /// Set CURSORTYPE from Options.
    CursorTypeChanged(crate::ui::prefs::CursorType),
    /// Set the model-space lineweight preview scale from Options.
    LineweightDisplayScaleChanged(i32),
    /// Set LINESMOOTHING from Options.
    LineSmoothingChanged(bool),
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
    /// Turn the AutoSnap Magnet on or off (the crosshairs lock onto a snap point).
    AutoSnapMagnetChanged(bool),
    /// Toggle "use Shift to add to selection"; this is the inverse of PICKADD.
    ShiftToAddToggled(bool),
    PickDragModeChanged(u8),
    ScalePickModeChanged(u8),
    PickAutoBitToggled(u8, bool),
    PickFirstToggled(bool),
    /// Toggle keeping a `.bak` copy when overwriting a drawing (ISAVEBAK).
    BackupOnSaveChanged(bool),
    CheckMissingFontsChanged(bool),
    /// Options: open the Plot / Page Setup dialog for every new layout.
    PageSetupOnNewLayoutChanged(bool),
    /// Toggle filled TrueType glyphs (TEXTFILL).
    TextFillChanged(bool),
    /// Change how many prompt lines sit above the command window (CLIPROMPTLINES).
    ClipromptLinesChanged(i32),
    /// Toggle reversing the mouse-wheel zoom direction (ZOOMWHEEL).
    ZoomWheelReversedChanged(bool),
    NavigationStyleChanged(crate::ui::prefs::NavigationStyle),
    TouchpadPanChanged(bool),
    /// Options: the keypad decimal key always types a point.
    KeypadDecimalPointChanged(bool),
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
    /// Use this folder, or the default one for `None`.
    FolderChosen(
        MovableFolder,
        Option<std::path::PathBuf>,
    ),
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
    /// Restore Model Space display/canvas appearance to defaults.
    RestoreModelSpaceDisplayDefaults,
    /// Restore Selection visual effect settings to defaults.
    RestoreSelectionVisualDefaults,
    /// Register or unregister as the .dwg/.dxf handler, from Options. Same
    /// setting the FILEASSOC command carries.
    FileAssocChanged(bool),
    /// Toggle showing driven values/named-parameter names on constraint
    /// pills, from Options. See `show_constraint_values`'s doc comment.
    ShowConstraintValuesChanged(bool),
    /// Switch the interface language and redraw localized views.
    LanguageChanged(crate::i18n::Language),
}
