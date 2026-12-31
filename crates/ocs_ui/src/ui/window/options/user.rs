//! The User Preferences page: mouse, zoom, right-click, quad menu and editing
//! habits.

use super::*;

/// Which mouse gestures pan and orbit.
pub(super) fn navigation<'a>(prefs: &AppPrefs) -> Section<'a> {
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
    .restores(OptionsSection::Navigation)
}

/// The mouse wheel and the 2D lock.
pub(super) fn zoom<'a>(prefs: &AppPrefs, zoom_factor_input: &'a str) -> Section<'a> {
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
    .restores(OptionsSection::Zoom)
}

/// How a typed length or angle is read.
pub(super) fn typed_numbers<'a>(prefs: &AppPrefs) -> Section<'a> {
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
    .restores(OptionsSection::TypedNumbers)
}

/// Text editing and dimensions.
pub(super) fn text_and_dimensions<'a>(prefs: &AppPrefs) -> Section<'a> {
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
    .restores(OptionsSection::TextAndDimensions)
}

/// Which objects a new annotation scale reaches.
pub(super) fn annotation<'a>(prefs: &AppPrefs) -> Section<'a> {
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
    .restores(OptionsSection::Annotation)
}

/// What a right-click does.
pub(super) fn right_click<'a>(prefs: &AppPrefs) -> Section<'a> {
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
    .restores(OptionsSection::RightClick)
}

/// The quad cursor menu.
pub(super) fn quad<'a>(prefs: &AppPrefs) -> Section<'a> {
    // ── Quad cursor menu ─────────────────────────────────────────────
    // docs/quad-menu.md §3.7: the master switch, the four QUADDISPLAY
    // bits, QUADWIDTH, the hover delay and QUADCOMMANDLAUNCH — each row
    // reported as a `QuadOption` message like its neighbours.
    let quad_delay = prefs
        .quad_hover_delay_ms
        .clamp(0, crate::ui::prefs::QUAD_HOVER_DELAY_MAX);
    let quad_width = prefs.quad_width.clamp(
        crate::ui::prefs::QUAD_WIDTH_MIN,
        crate::ui::prefs::QUAD_WIDTH_MAX,
    );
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
    .restores(OptionsSection::Quad)
}

/// The name on review notes.
pub(super) fn review_notes(review_note_name: &str) -> Section<'_> {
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
    .restores(OptionsSection::ReviewNotes)
}

/// The button of the Drawing Units dialog.
pub(super) fn drawing_units<'a>() -> Section<'a> {
    Section::new(
        crate::t!("Drawing Units"),
        vec![Setting::new(
            crate::t!("Length, angle and insertion units"),
            row_button(
                crate::t!("Drawing Units…"),
                Some(Message::DrawingUnits(DrawingUnitsMsg::OpenDrawingUnits)),
            ),
        )],
    )
}

/// The units of content and drawings that have none.
pub(super) fn insertion_scale<'a>(prefs: &AppPrefs) -> Section<'a> {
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
    .restores(OptionsSection::InsertionScale)
}

/// New hatches.
pub(super) fn hatch<'a>(prefs: &AppPrefs) -> Section<'a> {
    Section::new(
        crate::t!("Hatch"),
        vec![Setting::new(
            crate::t!("New hatches follow their boundaries (HPASSOC)"),
            switch(prefs.hatch_associative)
                .on_toggle(|v0| Message::Options(OptionsMsg::HatchAssociativeChanged(v0))),
        )
        .var("HPASSOC")],
    )
    .restores(OptionsSection::Hatch)
}
