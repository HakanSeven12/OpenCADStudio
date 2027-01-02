#[cfg(not(target_arch = "wasm32"))]
pub mod graphics;
mod display;
mod drafting;
mod files;
mod general;
mod modeling;
mod rollover;
mod saving;
mod selection;
pub use rollover::RolloverPrefs;
pub mod servers;
pub mod spacemouse;
mod user;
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
/// Gathered rather than passed one by one: several of these are adjacent
/// `bool`s that would swap silently at the call site.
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

/// The colours of the crosshair, the snap marker and the command line text,
/// each with the text of its field. No colour is the automatic one.
pub struct MarkerColors<'a> {
    pub crosshair_color: Option<[u8; 3]>,
    pub crosshair_color_input: &'a str,
    pub snap_marker_color: Option<[u8; 3]>,
    pub snap_marker_color_input: &'a str,
    pub command_text_color: Option<[u8; 3]>,
    pub command_text_color_input: &'a str,
}

/// A page of the dialog: its tab, icon, name, hint and cards.
type Page<'a> = (OptionsTab, &'static [u8], String, String, Vec<Section<'a>>);

/// What the dialog shows: the values in use and the texts being typed.
pub struct OptionsValues<'a> {
    pub default_save_format: &'static str,
    /// The plugin that writes that format, if one does.
    pub save_format_plugin: Option<&'a str>,
    pub file_assoc_enabled: bool,
    pub show_constraint_values: bool,
    pub ui_theme: &'a UiThemeConfig,
    pub theme_color_inputs: &'a [String; 6],
    pub language: crate::i18n::Language,
    pub active_tab: OptionsTab,
    pub search: &'a str,
    pub cursor_size: i32,
    pub selection: SelectionPrefs,
    pub prefs: AppPrefs,
    pub snap_angle_input: &'a str,
    pub zoom_factor_input: &'a str,
    pub drawing_prefs: DrawingPrefs,
    pub folders: Folders,
    pub qnew_template: &'a str,
    pub review_note_name: &'a str,
    pub cursor_type: CursorType,
    pub marker_colors: MarkerColors<'a>,
    pub lineweight_display_scale: i32,
    pub lineweight_display: bool,
    pub line_smoothing: bool,
    pub lineweights_always: bool,
    pub model_space: &'a crate::ui::prefs::ModelSpaceThemeConfig,
    pub model_bg_input: &'a str,
    pub paper_bg_input: &'a str,
    pub desk_bg_input: &'a str,
    /// Some value is changed and not applied yet.
    pub dirty: bool,
    /// The Restore Defaults question is open.
    pub restore_confirm: bool,
}

impl<'a> OptionsValues<'a> {
    /// Every page in the order of the rail. A page that `want` leaves out has
    /// no cards.
    fn pages(
        &self,
        spacemouse: Vec<Section<'a>>,
        graphics: Vec<Section<'a>>,
        want: impl Fn(OptionsTab) -> bool,
    ) -> Vec<Page<'a>> {
        #[allow(unused_mut)]
        let mut pages: Vec<Page<'a>> = vec![
            (
                OptionsTab::General,
                page_icon::GENERAL,
                crate::t!("General").into_owned(),
                crate::t!("Language, applications and plotting.").into_owned(),
                if want(OptionsTab::General) {
                    self.general_page()
                } else {
                    Vec::new()
                },
            ),
            (
                OptionsTab::Files,
                page_icon::FILES,
                crate::t!("Files").into_owned(),
                crate::t!("Where the application keeps its own files.").into_owned(),
                if want(OptionsTab::Files) {
                    self.files_page()
                } else {
                    Vec::new()
                },
            ),
            (
                OptionsTab::OpenAndSave,
                page_icon::SAVE,
                crate::t!("Open and Save").into_owned(),
                crate::t!("Save format, file types, automatic save and backups.").into_owned(),
                if want(OptionsTab::OpenAndSave) {
                    self.saving_page()
                } else {
                    Vec::new()
                },
            ),
            (
                OptionsTab::Display,
                page_icon::DISPLAY,
                crate::t!("Display").into_owned(),
                crate::t!("Theme, canvas colours, crosshair, lineweights and the command line.")
                    .into_owned(),
                if want(OptionsTab::Display) {
                    self.display_page()
                } else {
                    Vec::new()
                },
            ),
            (
                OptionsTab::Drafting,
                page_icon::DRAFTING,
                crate::t!("Drafting").into_owned(),
                crate::t!("Drafting rotation, polar tracking and snap markers.").into_owned(),
                if want(OptionsTab::Drafting) {
                    self.drafting_page()
                } else {
                    Vec::new()
                },
            ),
            (
                OptionsTab::Modeling,
                page_icon::MODELING,
                crate::t!("Modeling").into_owned(),
                crate::t!("3D display tools and solids.").into_owned(),
                if want(OptionsTab::Modeling) {
                    self.modeling_page()
                } else {
                    Vec::new()
                },
            ),
            (
                OptionsTab::Selection,
                page_icon::SELECTION,
                crate::t!("Selection").into_owned(),
                crate::t!("Pick box, selection modes, highlight and grips.").into_owned(),
                if want(OptionsTab::Selection) {
                    self.selection_page()
                } else {
                    Vec::new()
                },
            ),
            (
                OptionsTab::UserPreferences,
                page_icon::USER,
                crate::t!("User Preferences").into_owned(),
                crate::t!("Mouse, zoom, right-click, quad menu and editing habits.").into_owned(),
                if want(OptionsTab::UserPreferences) {
                    self.user_page(spacemouse)
                } else {
                    Vec::new()
                },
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
        pages
    }

    /// The cards of the General page.
    fn general_page(&self) -> Vec<Section<'a>> {
        vec![
            general::language(self.language),
            general::applications(&self.prefs),
            general::plotting(&self.prefs),
            #[cfg(not(target_arch = "wasm32"))]
            general::settings_file(),
        ]
    }

    /// The cards of the Open and Save page.
    ///
    /// Saving preferences, gathered onto one page. The format and the file
    /// association were on General, which had become a page of three unrelated
    /// controls; the autosave interval and the backup toggle have existed since
    /// #205 with no control at all.
    fn saving_page(&self) -> Vec<Section<'a>> {
        vec![
            saving::open_files(
                self.default_save_format,
                self.save_format_plugin,
                self.file_assoc_enabled,
                self.show_constraint_values,
                &self.prefs,
            ),
            saving::file_safety(&self.prefs),
            servers::section(&self.prefs),
        ]
    }

    /// The cards of the Display page.
    fn display_page(&self) -> Vec<Section<'a>> {
        vec![
            display::theme(self.ui_theme, self.theme_color_inputs, &self.prefs),
            display::model_space(self.model_space, self.model_bg_input, self.paper_bg_input, self.desk_bg_input),
            display::crosshair(self.cursor_size, self.cursor_type, &self.marker_colors),
            display::fade(&self.prefs),
            display::lineweight(
                &self.prefs,
                self.lineweight_display_scale,
                self.lineweight_display,
                self.line_smoothing,
                self.lineweights_always,
            ),
            display::window_elements(&self.prefs),
            display::command_line(&self.prefs),
        ]
    }

    /// The cards of the Selection page.
    fn selection_page(&self) -> Vec<Section<'a>> {
        vec![
            selection::selection(self.selection),
            selection::selection_modes(self.selection),
            selection::visual_effects(self.model_space),
            selection::preview(self.model_space),
            rollover::section(self.selection.rollover),
            selection::grips(self.selection, self.model_space),
        ]
    }

    /// The cards of the User Preferences page, after those of the 3D mouse.
    fn user_page(&self, spacemouse: Vec<Section<'a>>) -> Vec<Section<'a>> {
        let mut sections = spacemouse;
        sections.extend([
            user::navigation(&self.prefs),
            user::zoom(&self.prefs, self.zoom_factor_input),
            user::typed_numbers(&self.prefs),
            user::text_and_dimensions(&self.prefs),
            user::annotation(&self.prefs),
            user::right_click(&self.prefs),
            user::quad(&self.prefs),
            user::review_notes(self.review_note_name),
            user::drawing_units(),
            user::insertion_scale(&self.prefs),
            user::hatch(&self.prefs),
        ]);
        sections
    }

    /// The cards of the Drafting page.
    ///
    /// Snap modes, grid and object snap stay in the Drafting Settings dialog.
    /// These two have no home: Drafting Settings shows the rotation angle but
    /// offers only Reset, and the polar increment lives solely in a status-bar
    /// pop-up.
    fn drafting_page(&self) -> Vec<Section<'a>> {
        vec![
            drafting::drafting(&self.prefs, self.snap_angle_input, self.model_space),
            drafting::snap_and_grid(),
        ]
    }

    /// The cards of the Modeling page.
    fn modeling_page(&self) -> Vec<Section<'a>> {
        let mut sections = vec![modeling::display_tools(&self.prefs)];
        if self.drawing_prefs.available {
            sections.push(modeling::display_resolution(self.drawing_prefs));
            sections.push(modeling::solid_history(self.drawing_prefs));
        }
        sections
    }

    /// The cards of the Files page.
    ///
    /// The page shows where things live and opens the folder — which is the
    /// question people are really asking when they go looking for a Files
    /// page. Fonts and plot styles can move elsewhere, such as a share on the
    /// office network that a whole team uses.
    fn files_page(&self) -> Vec<Section<'a>> {
        vec![files::folders(&self.folders), files::templates(&self.folders, self.qnew_template)]
    }
}

pub fn view_window<'a>(
    values: OptionsValues<'a>,
    spacemouse: Vec<Section<'a>>,
    graphics: Vec<Section<'a>>,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let OptionsValues {
        active_tab,
        search,
        dirty,
        restore_confirm,
        ..
    } = values;
    // While searching every page is built, so the search can look at all of
    // them; otherwise only the page that shows.
    let searching = !search.trim().is_empty();
    let pages = values.pages(spacemouse, graphics, |tab| searching || tab == active_tab);
    // A narrow window (a phone) has no room for the rail beside the page:
    // the pages are a list above it instead.
    let narrow = crate::ui::narrow();
    let rail = if narrow {
        page_choice(&pages, search, active_tab)
    } else {
        page_rail(&pages, search, active_tab, sizing.height)
    };
    let (title, hint, cards) = shown_cards(pages, search, active_tab);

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

    let footer = footer(dirty, narrow);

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

/// The search box over the list of pages. While searching, each page shows
/// how many settings match and those with none are left out.
fn page_rail<'a>(
    pages: &[Page<'a>],
    search: &'a str,
    active_tab: OptionsTab,
    height: iced::Length,
) -> Element<'a, Message> {
    let searching = !search.trim().is_empty();
    let hits: Vec<usize> = pages
        .iter()
        .map(|page| {
            page.4
                .iter()
                .map(|section| ss::section_hits(search, section))
                .sum()
        })
        .collect();
    // A vertical rail rather than a horizontal strip: the page names are
    // translated into 21 languages, and a row of them stops fitting long
    // before the list of pages is complete.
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
    container(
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
    .height(height)
    .padding([18, 12])
    .style(ss::rail_style)
    .into()
}

/// The search box over the pages as a drop-down list, for a narrow window.
fn page_choice<'a>(
    pages: &[Page<'a>],
    search: &'a str,
    active_tab: OptionsTab,
) -> Element<'a, Message> {
    let choices: Vec<(OptionsTab, String)> = pages
        .iter()
        .map(|(tab, _, name, _, _)| (*tab, name.clone()))
        .collect();
    let current = choices.iter().find(|(tab, _)| *tab == active_tab).cloned();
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
}

/// The title, the hint and the cards that show: those of the open page or,
/// while searching, of every page with a match.
fn shown_cards<'a>(
    mut pages: Vec<Page<'a>>,
    search: &str,
    active_tab: OptionsTab,
) -> (String, String, Vec<Element<'a, Message>>) {
    if !search.trim().is_empty() {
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
    }
}

/// Restore Defaults, Cancel, Apply and OK, in two lines in a narrow window.
fn footer<'a>(dirty: bool, narrow: bool) -> iced::widget::Container<'a, Message> {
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
    container(footer).padding(if narrow { [10, 16] } else { [12, 28] })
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

/// A checkbox for each kind of match the suggestion list can show, and an
/// example of the list with them.
fn suggestion_kinds<'a>(hidden: u16) -> Element<'a, Message> {
    use crate::ui::command_line::{SuggestionGroup, COMMANDS_BIT, EXAMPLE_HEIGHT};
    let commands = (COMMANDS_BIT, crate::tr!("cui", "manage-commands"));
    let groups = SuggestionGroup::ALL.map(|group| (group.bit(), group.label().into_owned()));
    let kinds = iced::widget::Column::with_children(std::iter::once(commands).chain(groups).map(|(bit, label)| {
        let kind = iced::widget::checkbox(hidden & bit == 0)
            .label(label)
            .size(15)
            .text_size(12)
            .style(crate::ui::style::panel_look::checkbox_style)
            .on_toggle(move |_| Message::Options(OptionsMsg::SuggestionKindToggled(bit)));
        iced::widget::container(kind).center_y(iced::Fill).into()
    }))
    .height(EXAMPLE_HEIGHT);
    row![kinds, crate::ui::command_line::example_list(hidden)]
        .spacing(40)
        .into()
}
