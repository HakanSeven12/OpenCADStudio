use crate::ui::message::Message;
use crate::ui::prefs::IsoPlane;
use crate::snap::{ALL_3D_SNAP_MODES, ALL_SNAP_MODES, SnapType};
use crate::ui::style::panel_look as pl;
use crate::ui::style::readable::muted_style;
use iced::widget::{Space, button, column, container, row, text};
use iced::{Element, Fill, Theme};
use std::borrow::Cow;

/// Active tab in the Drafting Settings dialog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DraftingSettingsTab {
    #[default]
    SnapAndGrid,
    PolarTracking,
    ObjectSnap,
    ObjectSnap3D,
    DynamicInput,
    QuickProperties,
    SelectionCycling,
}

/// Dynamic Input options: the pointer and dimension input switches
/// (DYNMODE bits 1 and 2), the pointer format for second points
/// (DYNPIFORMAT, DYNPICOORDS), when pointer tooltips show (DYNPIVIS) and the
/// dimensions of a hot grip (DYNDIGRIP, DYNDIVIS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DynInputPrefs {
    pub pointer: bool,
    pub dimension: bool,
    pub cartesian: bool,
    pub absolute: bool,
    pub on_type: bool,
    /// Command prompts and typed input at the crosshairs (DYNPROMPT).
    pub prompt: bool,
    /// DYNDIGRIP: one bit for each dimension a hot grip shows.
    pub grip_dimensions: u8,
    /// DYNDIVIS: 0 one at a time, 1 two, 2 all.
    pub grip_visible: u8,
}

/// How Quick Properties shows: for which objects, where and how much.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuickPropsPrefs {
    /// Only for the kinds of object in its list (QPMODE 2).
    pub listed: bool,
    /// The side of the cursor: 0 right above, 1 left above, 2 left below,
    /// 3 right below.
    pub quadrant: u8,
    /// How far from the cursor, in pixels.
    pub distance: u16,
    /// Show `rows` rows until the pointer is in the box.
    pub collapse: bool,
    pub rows: u8,
}

/// Working buffer of drafting settings edited in the dialog.
#[derive(Clone, Debug, PartialEq)]
pub struct DraftingSettingsState {
    pub active_tab: DraftingSettingsTab,
    // Snap and Grid
    pub snap_on: bool,
    pub grid_on: bool,
    pub snap_x_input: String,
    pub snap_y_input: String,
    pub snap_equal: bool,
    pub grid_x_input: String,
    pub grid_y_input: String,
    pub grid_major_input: String,
    pub grid_adaptive: bool,
    pub grid_beyond_limits: bool,
    pub grid_axes: bool,
    pub isometric: bool,
    pub iso_plane: IsoPlane,
    pub snap_angle_deg: f32,
    // Polar Tracking
    pub polar_on: bool,
    pub ortho_on: bool,
    pub polar_increment_deg: f32,
    /// Polar angles count from the last segment (POLARMODE 1).
    pub polar_relative: bool,
    // Object Snap
    pub osnap_on: bool,
    pub osnap_aperture_input: String,
    /// The classes of the cloud points to snap to, as typed.
    pub cloud_classes_input: String,
    pub otrack_on: bool,
    pub snap_modes: rustc_hash::FxHashSet<SnapType>,
    // 3D Object Snap
    pub osnap3d_on: bool,
    pub snap3d_modes: rustc_hash::FxHashSet<SnapType>,
    // Dynamic Input
    pub dyn_input_on: bool,
    pub dyn_prefs: DynInputPrefs,
    // Quick Properties
    pub quick_props_on: bool,
    /// Palette location: floating rather than by the cursor (QPLOCATION).
    pub quick_props_float: bool,
    pub quick_props: QuickPropsPrefs,
    // Selection Cycling
    pub selection_cycling_on: bool,
    /// Show the list box of the overlapping objects on a click (mode 2),
    /// rather than only the badge (mode 1).
    pub selection_cycling_list: bool,
}

impl DraftingSettingsState {
    /// Check whether settings were modified compared to the saved snapshot.
    /// Excludes `active_tab` so tab navigation does not mark the dialog dirty.
    pub fn is_dirty(&self, saved: &Self) -> bool {
        self.snap_on != saved.snap_on
            || self.grid_on != saved.grid_on
            || self.snap_x_input != saved.snap_x_input
            || self.snap_y_input != saved.snap_y_input
            || self.snap_equal != saved.snap_equal
            || self.grid_x_input != saved.grid_x_input
            || self.grid_y_input != saved.grid_y_input
            || self.grid_major_input != saved.grid_major_input
            || self.grid_adaptive != saved.grid_adaptive
            || self.grid_beyond_limits != saved.grid_beyond_limits
            || self.grid_axes != saved.grid_axes
            || self.isometric != saved.isometric
            || self.iso_plane != saved.iso_plane
            || (self.snap_angle_deg - saved.snap_angle_deg).abs() > 0.001
            || self.polar_on != saved.polar_on
            || self.ortho_on != saved.ortho_on
            || (self.polar_increment_deg - saved.polar_increment_deg).abs() > 0.001
            || self.polar_relative != saved.polar_relative
            || self.osnap_on != saved.osnap_on
            || self.osnap_aperture_input != saved.osnap_aperture_input
            || self.otrack_on != saved.otrack_on
            || self.snap_modes != saved.snap_modes
            || self.osnap3d_on != saved.osnap3d_on
            || self.snap3d_modes != saved.snap3d_modes
            || self.cloud_classes_input != saved.cloud_classes_input
            || self.dyn_input_on != saved.dyn_input_on
            || self.dyn_prefs != saved.dyn_prefs
            || self.quick_props_on != saved.quick_props_on
            || self.quick_props_float != saved.quick_props_float
            || self.quick_props != saved.quick_props
            || self.selection_cycling_on != saved.selection_cycling_on
            || self.selection_cycling_list != saved.selection_cycling_list
    }
}

impl DraftingSettingsState {
    /// Show `spacing` in the spacing boxes, in the units of the drawing.
    pub fn show_spacing(&mut self, spacing: &crate::scene::ViewSpacing) {
        let [snap_x, snap_y] = spacing.snap;
        self.snap_x_input = format_snap_spacing(snap_x);
        self.snap_y_input = format_snap_spacing(snap_y);
        // The dialog has no stored "equal" flag, so infer it: equal when
        // X and Y match. This keeps the checkbox checked for the common
        // case (including fresh defaults of 10/10).
        self.snap_equal = (snap_x - snap_y).abs() < 1e-6;
        self.grid_x_input = format_snap_spacing(spacing.grid[0]);
        self.grid_y_input = format_snap_spacing(spacing.grid[1]);
        self.grid_major_input = spacing.major_every.to_string();
    }
}

/// Format a snap or grid spacing for the dialog's text inputs, in the
/// drawing's units (LUNITS, LUPREC): `1'-6"` in an architectural drawing.
pub fn format_snap_spacing(v: f64) -> String {
    crate::entities::common::format_length(v)
}

/// Parse a snap or grid spacing input, as any length the command line reads
/// (`10`, `2.5`, `1/2"`, `1'-6"`, `2m+45cm`). Spacings must be positive and
/// finite.
pub fn parse_snap_spacing(s: &str) -> Option<f64> {
    let v = crate::entities::common::parse_typed_length(s)?;
    if v.is_finite() && v > 0.0 && v <= 1e9 {
        Some(v)
    } else {
        None
    }
}

/// The spacing that an input gives on OK or Apply: `current` while the input
/// still shows the text it opened with, so an untouched field does not round
/// the spacing to LUPREC.
pub fn applied_spacing(input: &str, current: f64) -> Option<f64> {
    if input == format_snap_spacing(current) {
        Some(current)
    } else {
        parse_snap_spacing(input)
    }
}

/// Parse a major-line interval: a whole number in 2..=100 (arithmetic
/// works).
pub fn parse_grid_major(s: &str) -> Option<u32> {
    let v = crate::entities::common::parse_typed_count(s)?;
    (2..=100).contains(&v).then_some(v as u32)
}

/// Parse the OSNAP capture radius: a number of pixels (arithmetic works).
pub fn parse_osnap_aperture(s: &str) -> Option<f32> {
    crate::entities::entry::parse_entry(s, crate::entities::entry::EntryKind::Scalar)
        .ok()
        .map(|v| v as f32)
}

/// The class numbers in a list such as `2, 6`; none for an empty one.
pub fn parse_classes(s: &str) -> Option<Vec<u8>> {
    s.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|word| !word.is_empty())
        .map(|word| word.parse().ok())
        .collect()
}

/// A group of controls: heading over a card (the Options look).
fn group<'a>(
    title: impl Into<String>,
    body: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    pl::group(title.into(), body)
}

/// The Quick Properties page.
fn quick_properties_page(state: &DraftingSettingsState) -> Element<'_, Message> {
    let prefs = state.quick_props;
    let set = |prefs| Message::Drafting(DraftingMsg::SettingsQuickProps(prefs));
    let choice = |on: bool, label: String, message: Message| {
        row![
            checkbox(on).size(14).on_toggle(move |_| message.clone()),
            text(label).size(11),
        ]
        .spacing(7)
        .align_y(iced::Center)
    };
    let amount = |label: String, bar: Element<'static, Message>, value: String| {
        row![
            text(label).size(11).width(150),
            container(bar).width(160),
            text(value).size(11),
        ]
        .spacing(8)
        .align_y(iced::Center)
    };
    let shown_for = group(
        crate::tr!("property-box", "palette-display"),
        column![
            choice(
                !prefs.listed,
                crate::tr!("property-box", "all-objects"),
                set(QuickPropsPrefs { listed: false, ..prefs }),
            ),
            choice(
                prefs.listed,
                crate::tr!("property-box", "listed-objects"),
                set(QuickPropsPrefs { listed: true, ..prefs }),
            ),
            button(text(crate::tr!("property-box", "choose")).size(11))
                .on_press(Message::Chrome(
                    crate::ui::messages::ChromeMsg::CustomizeProperties
                ))
                .style(pl::secondary_style)
                .padding([4, 10]),
            text(crate::tr!("property-box", "choose-quick-column"))
                .size(11)
                .style(muted_style),
        ]
        .spacing(6),
    );
    let float = |float| Message::Drafting(DraftingMsg::SettingsQuickPropsFloat(float));
    let mut place = column![choice(
        !state.quick_props_float,
        crate::t!("Cursor-dependent position").into_owned(),
        float(false),
    )]
    .spacing(6);
    if !state.quick_props_float {
        let sides = [
            (0, crate::tr!("property-box", "right-above")),
            (1, crate::tr!("property-box", "left-above")),
            (2, crate::tr!("property-box", "left-below")),
            (3, crate::tr!("property-box", "right-below")),
        ];
        let mut sides_row = row![].spacing(4);
        for (quadrant, label) in sides {
            sides_row = sides_row.push(
                button(text(label).size(11))
                    .on_press(set(QuickPropsPrefs { quadrant, ..prefs }))
                    .style(if prefs.quadrant == quadrant {
                        button::primary
                    } else {
                        button::secondary
                    })
                    .padding([4, 10]),
            );
        }
        place = place.push(sides_row).push(amount(
            crate::tr!("property-box", "distance"),
            iced::widget::slider(0..=400_u16, prefs.distance.min(400), move |distance| {
                set(QuickPropsPrefs { distance, ..prefs })
            })
            .style(pl::slider_style)
            .into(),
            format!("{} px", prefs.distance.min(400)),
        ));
    }
    let place = place.push(choice(
        state.quick_props_float,
        crate::t!("Static quadrant location").into_owned(),
        float(true),
    ));
    let mut size = column![choice(
        prefs.collapse,
        crate::tr!("property-box", "collapse"),
        set(QuickPropsPrefs { collapse: !prefs.collapse, ..prefs }),
    )]
    .spacing(6);
    if prefs.collapse {
        size = size.push(amount(
            crate::tr!("property-box", "rows"),
            iced::widget::slider(1..=30_u8, prefs.rows.clamp(1, 30), move |rows| {
                set(QuickPropsPrefs { rows, ..prefs })
            })
            .style(pl::slider_style)
            .into(),
            prefs.rows.clamp(1, 30).to_string(),
        ));
    }
    column![
        choice(
            state.quick_props_on,
            crate::t!("Display Quick Properties palette on selection").into_owned(),
            Message::Drafting(DraftingMsg::SettingsToggleQuickProps),
        ),
        Space::new().height(4),
        shown_for,
        group(crate::t!("Palette Location"), place),
        group(crate::tr!("property-box", "palette-behavior"), size),
        text(crate::tr!("property-box", "see-tooltip"))
            .size(11)
            .style(muted_style),
    ]
    .spacing(10)
    .width(Fill)
    .into()
}

/// A checkbox in the Options look.
fn checkbox<'a>(value: bool) -> iced::widget::Checkbox<'a, Message> {
    iced::widget::checkbox(value).style(pl::checkbox_style)
}

pub fn view_window<'a>(
    state: &'a DraftingSettingsState,
    dirty: bool,
    close_confirm: bool,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let toggle = |value: bool, label: Cow<'a, str>, message: Message| {
        row![
            checkbox(value).on_toggle(move |_| message.clone()).size(15),
            text(label).size(12),
        ]
        .spacing(7)
        .align_y(iced::Center)
    };

    // ── Pages ──────────────────────────────────────────────────────────────
    // One page per former tab, in a rail like Options.
    let rail = pl::rail(
        &crate::t!("Drafting Settings"),
        None,
        vec![
        pl::nav_item(pl::art::RULER, crate::t!("Snap and Grid"), state.active_tab == DraftingSettingsTab::SnapAndGrid, Message::Drafting(DraftingMsg::SettingsTabChanged(DraftingSettingsTab::SnapAndGrid))),
        pl::nav_item(pl::art::ROTATE, crate::t!("Polar Tracking"), state.active_tab == DraftingSettingsTab::PolarTracking, Message::Drafting(DraftingMsg::SettingsTabChanged(DraftingSettingsTab::PolarTracking))),
        pl::nav_item(pl::art::POINTER, crate::t!("Object Snap"), state.active_tab == DraftingSettingsTab::ObjectSnap, Message::Drafting(DraftingMsg::SettingsTabChanged(DraftingSettingsTab::ObjectSnap))),
        pl::nav_item(pl::art::BOX, crate::t!("3D Object Snap"), state.active_tab == DraftingSettingsTab::ObjectSnap3D, Message::Drafting(DraftingMsg::SettingsTabChanged(DraftingSettingsTab::ObjectSnap3D))),
        pl::nav_item(pl::art::TERMINAL, crate::t!("Dynamic Input"), state.active_tab == DraftingSettingsTab::DynamicInput, Message::Drafting(DraftingMsg::SettingsTabChanged(DraftingSettingsTab::DynamicInput))),
        pl::nav_item(pl::art::SLIDERS, crate::t!("Quick Properties"), state.active_tab == DraftingSettingsTab::QuickProperties, Message::Drafting(DraftingMsg::SettingsTabChanged(DraftingSettingsTab::QuickProperties))),
        pl::nav_item(pl::art::COPY, crate::t!("Selection Cycling"), state.active_tab == DraftingSettingsTab::SelectionCycling, Message::Drafting(DraftingMsg::SettingsTabChanged(DraftingSettingsTab::SelectionCycling))),
        ],
    );
    let (page_title, page_hint) = match state.active_tab {
        DraftingSettingsTab::SnapAndGrid => (crate::t!("Snap and Grid"), crate::t!("Snap steps, the grid and isometric drafting.")),
        DraftingSettingsTab::PolarTracking => (crate::t!("Polar Tracking"), crate::t!("Angles the cursor tracks along while drawing.")),
        DraftingSettingsTab::ObjectSnap => (crate::t!("Object Snap"), crate::t!("Points on objects the cursor snaps to.")),
        DraftingSettingsTab::ObjectSnap3D => (crate::t!("3D Object Snap"), crate::t!("Snap points on solids, surfaces and meshes.")),
        DraftingSettingsTab::DynamicInput => (crate::t!("Dynamic Input"), crate::t!("Values and prompts typed at the cursor.")),
        DraftingSettingsTab::QuickProperties => (crate::t!("Quick Properties"), crate::t!("The small property card shown on selection.")),
        DraftingSettingsTab::SelectionCycling => (crate::t!("Selection Cycling"), crate::t!("Picking between objects that overlap.")),
    };

    // ── Tab 1: Snap and Grid ─────────────────────────────────────────────
    let snap_and_grid_view = {
        // Left Column: Snap settings
        let snap_on_toggle = toggle(
            state.snap_on,
            crate::t!("Snap On (F9)"),
            Message::Drafting(DraftingMsg::SettingsToggleSnap),
        );

        let snap_spacing_group = group(
            crate::t!("Snap spacing"),
            column![
                row![
                    text(crate::t!("Snap X spacing:")).size(11).width(120),
                    pl::number_field(
                        "10",
                        &state.snap_x_input,
                        crate::entities::entry::LENGTH,
                        100,
                        |v0| Message::Drafting(DraftingMsg::SettingsSnapXChanged(v0)),
                    ),
                ]
                .spacing(8)
                .align_y(iced::Center),
                row![
                    text(crate::t!("Snap Y spacing:")).size(11).width(120),
                    pl::number_field(
                        "10",
                        &state.snap_y_input,
                        crate::entities::entry::LENGTH,
                        100,
                        |v0| Message::Drafting(DraftingMsg::SettingsSnapYChanged(v0)),
                    ),
                ]
                .spacing(8)
                .align_y(iced::Center),
                row![
                    checkbox(state.snap_equal)
                        .on_toggle(|_| Message::Drafting(DraftingMsg::SettingsToggleEqualSnap))
                        .size(14),
                    text(crate::t!("Equal X and Y spacing")).size(11),
                ]
                .spacing(6)
                .align_y(iced::Center),
            ]
            .spacing(6),
        );

        let mut iso_planes = row![].spacing(4);
        for plane in IsoPlane::ALL {
            iso_planes = iso_planes.push(
                button(text(crate::t!(plane.label())).size(11))
                    .on_press(Message::Drafting(DraftingMsg::SettingsSetIsoPlane(plane)))
                    .style(if state.isometric && state.iso_plane == plane {
                        button::primary
                    } else {
                        button::secondary
                    })
                    .padding([4, 10]),
            );
        }

        let snap_type_group = group(
            crate::t!("Snap type"),
            column![
                toggle(
                    state.isometric,
                    crate::t!("Enable isometric drafting"),
                    Message::Drafting(DraftingMsg::SettingsToggleIsometric),
                ),
                iso_planes,
                text(crate::t!("F5 cycles Left, Top, and Right."))
                    .size(crate::ui::style::text::UI_SMALL),
                Space::new().height(4),
                row![
                    text(crate::t!(
                        "Rotation: %{angle}°",
                        angle = state.snap_angle_deg
                    ))
                    .size(11),
                    button(text(crate::t!("Reset rotation")).size(10))
                        .on_press(Message::Drafting(DraftingMsg::SettingsResetRotation))
                        .style(pl::secondary_style)
                        .padding([3, 8]),
                ]
                .spacing(8)
                .align_y(iced::Center),
            ]
            .spacing(6),
        );

        let left_col = column![snap_on_toggle, snap_spacing_group, snap_type_group]
            .spacing(10)
            .width(Fill);

        // Right Column: Grid settings
        let grid_on_toggle = toggle(
            state.grid_on,
            crate::t!("Grid On (F7)"),
            Message::Drafting(DraftingMsg::SettingsToggleGrid),
        );

        let grid_spacing_group = group(
            crate::t!("Grid spacing"),
            column![
                row![
                    text(crate::t!("Grid X spacing:")).size(11).width(120),
                    pl::number_field(
                        "10",
                        &state.grid_x_input,
                        crate::entities::entry::LENGTH,
                        100,
                        |v0| Message::Drafting(DraftingMsg::SettingsGridXChanged(v0)),
                    ),
                ]
                .spacing(8)
                .align_y(iced::Center),
                row![
                    text(crate::t!("Grid Y spacing:")).size(11).width(120),
                    pl::number_field(
                        "10",
                        &state.grid_y_input,
                        crate::entities::entry::LENGTH,
                        100,
                        |v0| Message::Drafting(DraftingMsg::SettingsGridYChanged(v0)),
                    ),
                ]
                .spacing(8)
                .align_y(iced::Center),
                row![
                    text(crate::t!("Major line every:")).size(11).width(120),
                    pl::number_field(
                        "5",
                        &state.grid_major_input,
                        crate::entities::entry::EntryKind::Count,
                        100,
                        |v0| Message::Drafting(DraftingMsg::SettingsGridMajorChanged(v0)),
                    ),
                ]
                .spacing(8)
                .align_y(iced::Center),
            ]
            .spacing(6),
        );

        let grid_behavior_group = group(
            crate::t!("Grid behavior"),
            column![
                row![
                    checkbox(state.grid_adaptive)
                        .on_toggle(|_| Message::Drafting(DraftingMsg::SettingsToggleAdaptiveGrid))
                        .size(14),
                    text(crate::t!("Adaptive grid")).size(11),
                ]
                .spacing(6)
                .align_y(iced::Center),
                row![
                    checkbox(state.grid_beyond_limits)
                        .on_toggle(|_| Message::Drafting(DraftingMsg::SettingsToggleBeyondLimits))
                        .size(14),
                    text(crate::t!("Display grid beyond Limits")).size(11),
                ]
                .spacing(6)
                .align_y(iced::Center),
                row![
                    checkbox(state.grid_axes)
                        .on_toggle(|_| Message::Drafting(DraftingMsg::SettingsToggleGridAxes))
                        .size(14),
                    text(crate::t!("Display grid axis lines")).size(11),
                ]
                .spacing(6)
                .align_y(iced::Center),
            ]
            .spacing(6),
        );

        let right_col = column![grid_on_toggle, grid_spacing_group, grid_behavior_group]
            .spacing(10)
            .width(Fill);

        row![left_col, right_col].spacing(16).width(Fill)
    };

    // ── Tab 2: Polar Tracking ────────────────────────────────────────────
    let polar_tracking_view = {
        let polar_on_toggle = toggle(
            state.polar_on,
            crate::t!("Polar Tracking On (F10)"),
            Message::Drafting(DraftingMsg::SettingsTogglePolar),
        );

        let ortho_on_toggle = toggle(
            state.ortho_on,
            crate::t!("Ortho mode (F8)"),
            Message::Drafting(DraftingMsg::SettingsToggleOrtho),
        );

        let polar_angle_group = group(
            crate::t!("Polar Angle Settings"),
            column![
                row![
                    text(crate::t!("Increment angle:")).size(11).width(130),
                    text(format!("{:.1}°", state.polar_increment_deg)).size(11),
                ]
                .spacing(8)
                .align_y(iced::Center),
                text(crate::t!("Polar angle measurement:")).size(11),
                toggle(
                    !state.polar_relative,
                    crate::t!("Absolute"),
                    Message::Drafting(DraftingMsg::SettingsPolarRelative(false)),
                ),
                toggle(
                    state.polar_relative,
                    crate::t!("Relative to last segment"),
                    Message::Drafting(DraftingMsg::SettingsPolarRelative(true)),
                ),
                text(crate::t!(
                    "Polar Tracking guides cursor movement along specified angles. Ortho mode constrains movement to orthogonal axes."
                ))
                .size(crate::ui::style::text::UI_SMALL)
                .style(|theme: &Theme| text::Style {
                    color: Some(crate::ui::style::readable::muted_text(theme)),
                }),
            ]
            .spacing(6),
        );

        column![
            polar_on_toggle,
            ortho_on_toggle,
            Space::new().height(4),
            polar_angle_group,
        ]
        .spacing(10)
        .width(Fill)
    };

    // ── Tab 3: Object Snap ───────────────────────────────────────────────
    let object_snap_view = {
        let osnap_on_toggle = toggle(
            state.osnap_on,
            crate::t!("Object Snap On (F3)"),
            Message::Drafting(DraftingMsg::SettingsToggleOsnap),
        );

        let otrack_on_toggle = toggle(
            state.otrack_on,
            crate::t!("Object Snap Tracking On (F11)"),
            Message::Drafting(DraftingMsg::SettingsToggleOtrack),
        );

        let action_buttons = row![
            button(text(crate::t!("Select All")).size(crate::ui::style::text::UI_SMALL))
                .on_press(Message::Drafting(DraftingMsg::SettingsSnapSelectAll))
                .style(pl::secondary_style)
                .padding([4, 10]),
            button(text(crate::t!("Clear All")).size(crate::ui::style::text::UI_SMALL))
                .on_press(Message::Drafting(DraftingMsg::SettingsSnapClearAll))
                .style(pl::secondary_style)
                .padding([4, 10]),
        ]
        .spacing(8);

        // Each mode shows the marker drawn when it snaps.
        let snap_mode_row = |snap_type: SnapType, label: &'static str| {
            row![
                checkbox(state.snap_modes.contains(&snap_type))
                    .on_toggle(move |_| Message::Drafting(DraftingMsg::SettingsToggleSnapMode(snap_type)))
                    .size(14),
                container(crate::ui::icons::themed_success::<Message>(
                    crate::ui::icons::osnap(snap_type),
                    13.0,
                ))
                .width(16)
                .align_x(iced::Center),
                text(crate::t!(label)).size(11),
            ]
            .spacing(7)
            .align_y(iced::Center)
        };

        // Two columns of snap modes:
        let total = ALL_SNAP_MODES.len();
        let mid = total.div_ceil(2);
        let (first_half, second_half) = ALL_SNAP_MODES.split_at(mid);

        let mut col1 = column![].spacing(6).width(Fill);
        for &(snap_type, _, label) in first_half {
            col1 = col1.push(snap_mode_row(snap_type, label));
        }

        let mut col2 = column![].spacing(6).width(Fill);
        for &(snap_type, _, label) in second_half {
            col2 = col2.push(snap_mode_row(snap_type, label));
        }

        let snap_modes_group = group(
            crate::t!("Object Snap modes"),
            row![col1, col2].spacing(20).width(Fill),
        );

        column![
            row![osnap_on_toggle, Space::new().width(24), otrack_on_toggle].align_y(iced::Center),
            row![
                text(crate::t!("OSNAP capture radius (pixels)")).size(11),
                pl::number_field(
                    "25",
                    &state.osnap_aperture_input,
                    crate::entities::entry::EntryKind::Scalar,
                    70,
                    |v0| Message::Drafting(DraftingMsg::SettingsOsnapApertureChanged(v0)),
                ),
                // The accepted range, so a refused value is not a surprise (#2167).
                text(format!(
                    "{}–{}",
                    crate::snap::MIN_OSNAP_RADIUS_PX,
                    crate::snap::MAX_OSNAP_RADIUS_PX
                ))
                .size(11),
            ]
            .spacing(10)
            .align_y(iced::Center),
            action_buttons,
            Space::new().height(4),
            snap_modes_group,
        ]
        .spacing(10)
        .width(Fill)
    };

    // ── Tab 4: 3D Object Snap ────────────────────────────────────────────
    let object_snap_3d_view = {
        let osnap3d_toggle = toggle(
            state.osnap3d_on,
            crate::t!("3D Object Snap On (F4)"),
            Message::Drafting(DraftingMsg::SettingsToggle3dOsnap),
        );

        // Implemented 3D modes follow the same checkbox pattern as the
        // Object Snap tab, driven by ALL_3D_SNAP_MODES.
        let mut modes_col = column![].spacing(6);
        for &(snap_type, _, label) in ALL_3D_SNAP_MODES {
            let is_checked = state.snap3d_modes.contains(&snap_type);
            modes_col = modes_col.push(
                row![
                    checkbox(is_checked)
                        .on_toggle(move |_| Message::Drafting(DraftingMsg::SettingsToggleSnapMode3d(snap_type)))
                        .size(14),
                    text(crate::t!(label)).size(11),
                ]
                .spacing(7)
                .align_y(iced::Center),
            );
        }

        if state.snap3d_modes.contains(&SnapType::CloudNode) {
            let classes = &state.cloud_classes_input;
            modes_col = modes_col.push(
                row![
                    text(crate::t!("Only cloud points of these classes (all when empty)")).size(11),
                    iced::widget::text_input("2, 6", classes)
                        .on_input(|v| Message::Drafting(DraftingMsg::SettingsCloudClassesChanged(v)))
                        .size(11)
                        .width(90),
                ]
                .push(
                    parse_classes(classes)
                        .is_none()
                        .then(|| text(crate::t!("Class numbers from 0 to 255, such as 2, 6")).size(11)),
                )
                .spacing(7)
                .align_y(iced::Center),
            );
        }

        let modes_group = group(crate::t!("3D Object Snap modes"), modes_col);

        column![osnap3d_toggle, Space::new().height(4), modes_group]
            .spacing(10)
            .width(Fill)
    };

    // ── Tab 5: Dynamic Input ─────────────────────────────────────────────
    let dynamic_input_view = {
        let dyn_input_toggle = toggle(
            state.dyn_input_on,
            crate::t!("Dynamic Input (F12)"),
            Message::Drafting(DraftingMsg::SettingsToggleDynInput),
        );

        let prefs = state.dyn_prefs;
        let choice = |on: bool, label: &'static str, next: DynInputPrefs| {
            row![
                checkbox(on)
                    .size(14)
                    .on_toggle(move |_| Message::Drafting(DraftingMsg::SettingsDynPrefs(next))),
                text(crate::t!(label)).size(11),
            ]
            .spacing(7)
            .align_y(iced::Center)
        };
        let pointer_group = group(
            crate::t!("Pointer Input"),
            column![
                choice(
                    prefs.pointer,
                    "Enable Pointer Input",
                    DynInputPrefs {
                        pointer: !prefs.pointer,
                        ..prefs
                    },
                ),
                text(crate::t!("Format for second or next points")).size(11),
                choice(
                    !prefs.cartesian,
                    "Polar format",
                    DynInputPrefs {
                        cartesian: false,
                        ..prefs
                    },
                ),
                choice(
                    prefs.cartesian,
                    "Cartesian format",
                    DynInputPrefs {
                        cartesian: true,
                        ..prefs
                    },
                ),
                choice(
                    !prefs.absolute,
                    "Relative coordinates",
                    DynInputPrefs {
                        absolute: false,
                        ..prefs
                    },
                ),
                choice(
                    prefs.absolute,
                    "Absolute coordinates",
                    DynInputPrefs {
                        absolute: true,
                        ..prefs
                    },
                ),
                text(crate::t!("Show coordinate tooltips")).size(11),
                choice(
                    prefs.on_type,
                    "As soon as I type coordinate data",
                    DynInputPrefs {
                        on_type: true,
                        ..prefs
                    },
                ),
                choice(
                    !prefs.on_type,
                    "When a command asks for a point",
                    DynInputPrefs {
                        on_type: false,
                        ..prefs
                    },
                ),
            ]
            .spacing(6),
        );

        let grip_dimension = |bit: u8, label: &'static str| {
            choice(
                prefs.grip_dimensions & bit != 0,
                label,
                DynInputPrefs {
                    grip_dimensions: prefs.grip_dimensions ^ bit,
                    ..prefs
                },
            )
        };
        let grip_visible = |count: u8, label: &'static str| {
            choice(
                prefs.grip_visible == count,
                label,
                DynInputPrefs {
                    grip_visible: count,
                    ..prefs
                },
            )
        };
        let dimension_group = group(
            crate::t!("Dimension Input"),
            column![
                choice(
                    prefs.dimension,
                    "Enable Dimension Input where possible",
                    DynInputPrefs {
                        dimension: !prefs.dimension,
                        ..prefs
                    },
                ),
                text(crate::t!("When a grip is stretched, show")).size(11),
                grip_dimension(1, "Resulting Dimension"),
                grip_dimension(2, "Length Change"),
                grip_dimension(4, "Absolute Angle"),
                grip_dimension(8, "Angle Change"),
                grip_dimension(16, "Arc Radius"),
                text(crate::t!("Dimensions shown")).size(11),
                grip_visible(0, "One at a time"),
                grip_visible(1, "Two at a time"),
                grip_visible(2, "All at once"),
            ]
            .spacing(6),
        );

        let prompt_group = group(
            crate::t!("Dynamic Prompts"),
            column![choice(
                prefs.prompt,
                "Show command prompting and command input near crosshairs",
                DynInputPrefs {
                    prompt: !prefs.prompt,
                    ..prefs
                },
            )]
            .spacing(6),
        );

        column![
            dyn_input_toggle,
            Space::new().height(4),
            pointer_group,
            dimension_group,
            prompt_group,
        ]
        .spacing(10)
        .width(Fill)
    };

    // ── Tab 6: Quick Properties ──────────────────────────────────────────
    let quick_properties_view = quick_properties_page(state);

    // ── Tab 7: Selection Cycling ─────────────────────────────────────────
    let selection_cycling_view = {
        let sel_cycling_toggle = toggle(
            state.selection_cycling_on,
            crate::t!("Allow selection cycling"),
            Message::Drafting(DraftingMsg::SettingsToggleSelCycling),
        );

        let cycling_group = group(
            crate::t!("Display Selection Cycling List Box"),
            column![row![
                checkbox(state.selection_cycling_list)
                    .size(14)
                    .on_toggle_maybe(state.selection_cycling_on.then_some(|_| {
                        Message::Drafting(DraftingMsg::SettingsToggleSelCyclingList)
                    })),
                text(crate::t!("Display selection candidate list box on click")).size(11),
            ]
            .spacing(7)
            .align_y(iced::Center),]
            .spacing(6),
        );

        column![sel_cycling_toggle, Space::new().height(4), cycling_group,]
            .spacing(10)
            .width(Fill)
    };

    // ── Active Tab Content ───────────────────────────────────────────────
    let tab_content: Element<'a, Message> = match state.active_tab {
        DraftingSettingsTab::SnapAndGrid => snap_and_grid_view.into(),
        DraftingSettingsTab::PolarTracking => polar_tracking_view.into(),
        DraftingSettingsTab::ObjectSnap => object_snap_view.into(),
        DraftingSettingsTab::ObjectSnap3D => object_snap_3d_view.into(),
        DraftingSettingsTab::DynamicInput => dynamic_input_view.into(),
        DraftingSettingsTab::QuickProperties => quick_properties_view.into(),
        DraftingSettingsTab::SelectionCycling => selection_cycling_view.into(),
    };

    // ── Bottom Action Buttons ────────────────────────────────────────────
    let ok_button = pl::primary_button(
        crate::t!("OK"),
        Some(crate::ui::style::form::on_enter(Message::Drafting(
            DraftingMsg::SettingsOk,
        ))),
    );
    let apply_button = pl::secondary_button(
        crate::t!("Apply"),
        dirty.then_some(Message::Drafting(DraftingMsg::SettingsApply)),
    );
    let close_button =
        pl::secondary_button(crate::t!("Close"), Some(Message::Drafting(DraftingMsg::SettingsClose)));

    let action_row = row![
        Space::new().width(Fill),
        ok_button,
        apply_button,
        close_button,
    ]
    .spacing(8)
    .align_y(iced::Center);

    // ── Body Layout ──────────────────────────────────────────────────────
    let main_content = container(pl::paged_window(
        rail,
        page_title,
        page_hint,
        tab_content,
        action_row.into(),
    ))
    .width(sizing.width)
    .height(sizing.height);

    // ── Unsaved Changes Guard ────────────────────────────────────────────
    if !close_confirm {
        return main_content.into();
    }
    crate::ui::modal::discard_guard(
        main_content,
        Message::Drafting(DraftingMsg::SettingsCloseDiscard),
        Message::Drafting(DraftingMsg::SettingsCloseKeep),
    )
}

/// The Drafting Settings dialog: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum DraftingMsg {
    // ── Drafting Settings Dialog ──────────────────────────────────────────
    SettingsTabChanged(DraftingSettingsTab),
    SettingsToggleGrid,
    SettingsToggleSnap,
    SettingsSnapXChanged(String),
    SettingsSnapYChanged(String),
    SettingsGridXChanged(String),
    SettingsGridYChanged(String),
    SettingsGridMajorChanged(String),
    SettingsToggleAdaptiveGrid,
    SettingsToggleBeyondLimits,
    SettingsToggleGridAxes,
    SettingsToggleEqualSnap,
    SettingsToggleIsometric,
    SettingsSetIsoPlane(crate::ui::prefs::IsoPlane),
    SettingsResetRotation,
    SettingsTogglePolar,
    /// Polar angles count from the last segment (true) or the UCS X axis.
    SettingsPolarRelative(bool),
    SettingsToggleOrtho,
    SettingsToggleOsnap,
    SettingsOsnapApertureChanged(String),
    SettingsCloudClassesChanged(String),
    SettingsToggleOtrack,
    SettingsToggleSnapMode(crate::snap::SnapType),
    SettingsToggleSnapMode3d(crate::snap::SnapType),
    SettingsSnapSelectAll,
    SettingsSnapClearAll,
    SettingsToggle3dOsnap,
    SettingsToggleDynInput,
    SettingsDynPrefs(DynInputPrefs),
    SettingsToggleQuickProps,
    /// Quick Properties palette location: floating (true) or by the cursor.
    SettingsQuickPropsFloat(bool),
    SettingsQuickProps(QuickPropsPrefs),
    SettingsToggleSelCycling,
    SettingsToggleSelCyclingList,
    SettingsApply,
    SettingsOk,
    SettingsClose,
    SettingsCloseDiscard,
    SettingsCloseKeep,
    /// Reset SNAPANG and return the active drafting coordinate system to World.
    ResetDraftingRotation,
    /// Open Drafting Settings (or bring it up) on `tab`: a status pill's
    /// "… Settings..." entry.
    OpenDraftingSettings(DraftingSettingsTab),
}

impl DraftingSettingsState {
    /// Apply a message that edits the open dialog's form to `state`, the
    /// dialog's working copy when it is open. Returns the message back when
    /// it is not a form edit (apply, OK, close, the rotation reset, opening).
    pub fn edit(state: Option<&mut Self>, msg: DraftingMsg) -> Option<DraftingMsg> {
        if !Self::is_form_edit(&msg) {
            return Some(msg);
        }
        if let Some(state) = state {
            state.apply_edit(msg);
        }
        None
    }

    fn is_form_edit(msg: &DraftingMsg) -> bool {
        matches!(
            msg,
            DraftingMsg::SettingsTabChanged(..)
            | DraftingMsg::SettingsToggleGrid
            | DraftingMsg::SettingsToggleSnap
            | DraftingMsg::SettingsSnapXChanged(..)
            | DraftingMsg::SettingsSnapYChanged(..)
            | DraftingMsg::SettingsGridXChanged(..)
            | DraftingMsg::SettingsGridYChanged(..)
            | DraftingMsg::SettingsGridMajorChanged(..)
            | DraftingMsg::SettingsToggleAdaptiveGrid
            | DraftingMsg::SettingsToggleBeyondLimits
            | DraftingMsg::SettingsToggleGridAxes
            | DraftingMsg::SettingsToggleEqualSnap
            | DraftingMsg::SettingsToggleIsometric
            | DraftingMsg::SettingsSetIsoPlane(..)
            | DraftingMsg::SettingsResetRotation
            | DraftingMsg::SettingsTogglePolar
            | DraftingMsg::SettingsPolarRelative(..)
            | DraftingMsg::SettingsToggleOrtho
            | DraftingMsg::SettingsOsnapApertureChanged(..)
            | DraftingMsg::SettingsCloudClassesChanged(..)
            | DraftingMsg::SettingsToggleOsnap
            | DraftingMsg::SettingsToggleOtrack
            | DraftingMsg::SettingsToggleSnapMode(..)
            | DraftingMsg::SettingsToggleSnapMode3d(..)
            | DraftingMsg::SettingsSnapSelectAll
            | DraftingMsg::SettingsSnapClearAll
            | DraftingMsg::SettingsToggle3dOsnap
            | DraftingMsg::SettingsDynPrefs(..)
            | DraftingMsg::SettingsToggleDynInput
            | DraftingMsg::SettingsToggleQuickProps
            | DraftingMsg::SettingsQuickPropsFloat(..)
            | DraftingMsg::SettingsQuickProps(..)
            | DraftingMsg::SettingsToggleSelCycling
            | DraftingMsg::SettingsToggleSelCyclingList
        )
    }

    fn apply_edit(&mut self, msg: DraftingMsg) {
        match msg {
            DraftingMsg::SettingsTabChanged(tab) => {
            self.active_tab = tab;
            }
            DraftingMsg::SettingsToggleGrid => {
            self.grid_on = !self.grid_on;
            }
            DraftingMsg::SettingsToggleSnap => {
            self.snap_on = !self.snap_on;
            }
            DraftingMsg::SettingsSnapXChanged(value) => {
            self.snap_x_input = value.clone();
            if self.snap_equal {
                self.snap_y_input = value;
            }
            }
            DraftingMsg::SettingsSnapYChanged(value) => {
            self.snap_y_input = value.clone();
            if self.snap_equal {
                self.snap_x_input = value;
            }
            }
            DraftingMsg::SettingsGridXChanged(value) => {
            self.grid_x_input = value;
            }
            DraftingMsg::SettingsGridYChanged(value) => {
            self.grid_y_input = value;
            }
            DraftingMsg::SettingsGridMajorChanged(value) => {
            self.grid_major_input = value;
            }
            DraftingMsg::SettingsToggleAdaptiveGrid => {
            self.grid_adaptive = !self.grid_adaptive;
            }
            DraftingMsg::SettingsToggleBeyondLimits => {
            self.grid_beyond_limits = !self.grid_beyond_limits;
            }
            DraftingMsg::SettingsToggleGridAxes => {
            self.grid_axes = !self.grid_axes;
            }
            DraftingMsg::SettingsToggleEqualSnap => {
            self.snap_equal = !self.snap_equal;
            if self.snap_equal {
                self.snap_y_input = self.snap_x_input.clone();
            }
            }
            DraftingMsg::SettingsToggleIsometric => {
            self.isometric = !self.isometric;
            }
            DraftingMsg::SettingsSetIsoPlane(plane) => {
            self.isometric = true;
            self.iso_plane = plane;
            }
            DraftingMsg::SettingsResetRotation => {
            self.snap_angle_deg = 0.0;
            }
            DraftingMsg::SettingsTogglePolar => {
            self.polar_on = !self.polar_on;
            }
            DraftingMsg::SettingsPolarRelative(relative) => {
            self.polar_relative = relative;
            }
            DraftingMsg::SettingsToggleOrtho => {
            self.ortho_on = !self.ortho_on;
            }
            DraftingMsg::SettingsCloudClassesChanged(value) => {
            self.cloud_classes_input = value;
            }
            DraftingMsg::SettingsOsnapApertureChanged(value) => {
            self.osnap_aperture_input = value;
            }
            DraftingMsg::SettingsToggleOsnap => {
            self.osnap_on = !self.osnap_on;
            }
            DraftingMsg::SettingsToggleOtrack => {
            self.otrack_on = !self.otrack_on;
            }
            DraftingMsg::SettingsToggleSnapMode(snap_type) => {
            if !self.snap_modes.remove(&snap_type) {
                self.snap_modes.insert(snap_type);
            }
            }
            DraftingMsg::SettingsToggleSnapMode3d(snap_type) => {
            if !self.snap3d_modes.remove(&snap_type) {
                self.snap3d_modes.insert(snap_type);
            }
            }
            DraftingMsg::SettingsSnapSelectAll => {
            for &(snap_type, _, _) in crate::snap::ALL_SNAP_MODES {
                self.snap_modes.insert(snap_type);
            }
            }
            DraftingMsg::SettingsSnapClearAll => {
            self.snap_modes.clear();
            }
            DraftingMsg::SettingsToggle3dOsnap => {
            self.osnap3d_on = !self.osnap3d_on;
            }
            DraftingMsg::SettingsDynPrefs(prefs) => {
            self.dyn_prefs = prefs;
            }
            DraftingMsg::SettingsToggleDynInput => {
            self.dyn_input_on = !self.dyn_input_on;
            }
            DraftingMsg::SettingsToggleQuickProps => {
            self.quick_props_on = !self.quick_props_on;
            }
            DraftingMsg::SettingsQuickPropsFloat(float) => {
            self.quick_props_float = float;
            }
            DraftingMsg::SettingsQuickProps(prefs) => {
            self.quick_props = prefs;
            }
            DraftingMsg::SettingsToggleSelCycling => {
            self.selection_cycling_on = !self.selection_cycling_on;
            }
            DraftingMsg::SettingsToggleSelCyclingList => {
                self.selection_cycling_list = !self.selection_cycling_list;
            }
            _ => {}
        }
    }
}
