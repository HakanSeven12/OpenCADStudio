//! The pieces of the status bar: its pills in groups, the layout list and the
//! layout tabs.

use super::*;

/// The button with the list of Model and every layout.
pub(super) fn layout_menu<'a>(
    layout: &StatusBarLayoutState<'a>,
    menu: &StatusMenuData<'a>,
    max_height: f32,
) -> Element<'a, Message> {
    let &StatusBarLayoutState {
        current_layout,
        is_start,
        show_layout_tabs,
        layout_tabs_one_row,
        ..
    } = layout;
    let &StatusMenuData {
        ref layout_names,
        tooltip_hidden,
        ..
    } = menu;

    // Leftmost hamburger: opens a dropdown listing Model + every layout, so
    // a layout can be picked directly even when the tab strip is scrolled.
    let menu_icon = if is_start {
        crate::ui::icons::themed_disabled(crate::ui::icons::MENU, 16.0)
    } else {
        crate::ui::icons::themed_secondary(crate::ui::icons::MENU, 16.0)
    };
    let menu_button = button(menu_icon).style(button::subtle).padding([4, 8]);
    let (layout_rows, layout_menu_w) =
        statusbar_menu::layout_entries(
            layout_names,
            current_layout,
            show_layout_tabs.then_some(layout_tabs_one_row),
            max_height,
        );
    if is_start {
        tip(
            menu_button.into(),
            t!("Open or create a drawing to manage layouts."),
        )
    } else {
        status_menu::menu_bar(
            menu_tip(
                menu_button
                    .on_press(Message::Chrome(ChromeMsg::StatusMenuTooltipHidden(true)))
                    .into(),
                t!("Model and layout list"),
                tooltip_hidden,
            ),
            layout_rows,
            layout_menu_w,
        )
    }
}

/// The scale pill, with the list of scales while a scale can be picked.
pub(super) fn scale_pill<'a>(
    layout: &StatusBarLayoutState<'a>,
    menu: &StatusMenuData<'a>,
) -> Element<'a, Message> {
    let &StatusBarLayoutState {
        viewport_scale,
        annotation_scale,
        scale_pill_enabled,
        ..
    } = layout;
    let &StatusMenuData {
        viewport_scale_input,
        scale_is_model,
        ref current_scale_name,
        ref scale_list,
        tooltip_hidden,
        ..
    } = menu;

    // Model space: always interactive, shows annotation scale.
    // Paper space: interactive only when a viewport is active/selected.
    // Keep its text identical to the active drawing-defined scale. Rebuilding
    // the label from the numeric factor turns an architectural
    // `1/2" = 1'-0"` scale into `1:24`, mixing formats in the same control.
    let scale_label = if current_scale_name.is_empty() {
        active_scale_label(
            scale_is_model,
            annotation_scale,
            viewport_scale,
            scale_list,
        )
        .unwrap_or_else(|| {
            if scale_is_model {
                format_scale(Some(1.0 / annotation_scale as f64))
            } else {
                format_scale(viewport_scale)
            }
        })
    } else {
        current_scale_name.clone()
    };
    if scale_pill_enabled {
        status_menu::menu_bar(
            menu_tip(
                popup_pill(&scale_label),
                t!("Annotation / Viewport Scale\nClick to change"),
                tooltip_hidden,
            ),
            crate::ui::popup::scale_popup::menu_entries(
                scale_is_model,
                current_scale_name,
                viewport_scale,
                scale_list,
                viewport_scale_input,
            ),
            if scale_is_model { 150.0 } else { 120.0 },
        )
    } else {
        status_pill(scale_label)
    }
}

/// What runs now: a plugin command, background jobs, and the texts of plugins.
pub(super) fn activity_pills<'a>(
    pills: &mut Vec<Element<'a, Message>>,
    layout: &StatusBarLayoutState<'a>,
) {
    let &StatusBarLayoutState {
        plugin_busy,
        ref jobs_busy,
        ref plugin_status,
        ..
    } = layout;

    // Not a `StatusPill` and not hideable: it is there only while a
    // plugin command runs, and leads so it is the first thing seen.
    if let Some(busy) = plugin_busy {
        let label = match busy.percent {
            Some(percent) => crate::tr!(
                "plugin-busy",
                "pill-progress",
                command = busy.command.to_string(),
                percent = percent.to_string()
            ),
            None => crate::tr!("plugin-busy", "pill", command = busy.command.to_string()),
        };
        pills.push(tip(
            busy_pill(crate::i18n::plain(label)),
            crate::tr!("plugin-busy", "pill-tip").into(),
        ));
        if let Some(line) = busy.line {
            pills.push(
                container(
                    text(crate::ui::text_util::elide(line, BUSY_LINE_CHARS))
                        .size(12)
                        .style(|theme: &Theme| iced::widget::text::Style {
                            color: Some(crate::ui::style::readable::muted_text(theme)),
                        }),
                )
                .padding([4, 2])
                .into(),
            );
        }
        match busy.cancel {
            Some(false) => pills.push(tip(
                button(text(crate::tr!("plugin-busy", "cancel")).size(12))
                    .on_press(Message::Plugin(PluginMsg::RunCancel))
                    .padding([3, 8])
                    .into(),
                crate::tr!("plugin-busy", "cancel-tip").into(),
            )),
            Some(true) => pills.push(busy_pill(crate::i18n::plain(crate::tr!(
                "plugin-busy",
                "cancel-asked"
            )))),
            None => {}
        }
    }
    // Work running off the UI thread: sits next to the plugin pill, has
    // no Cancel of its own.
    if let Some(jobs) = jobs_busy {
        let pill = match jobs.percent {
            Some(percent) => busy_progress_pill(jobs.pill_text(), percent),
            None => busy_pill(jobs.pill_text()),
        };
        pills.push(tip(pill, jobs.tip_text().into()));
    }
    for line in plugin_status {
        pills.push(status_pill(crate::ui::text_util::elide(line, BUSY_LINE_CHARS)));
    }
}

/// A warning while the scene is not drawn by the graphics card.
pub(super) fn gpu_pill<'a>(
    gpu_status: &crate::scene::pipeline::GpuStatus,
) -> Option<Element<'a, Message>> {
    // Not a `StatusPill` and not hideable: the scene is on a software
    // rasterizer or not drawn at all, and the popup that said so has been
    // dismissed. This stays for the session and reopens it. Many people
    // never read the command line, so this is the one place the fact
    // remains visible.
    let label = gpu_pill_label(gpu_status)?;
    let detail = match gpu_status {
        crate::scene::pipeline::GpuStatus::Software(adapter) => {
            format!("{}\n{}", adapter.name, crate::tr!("gpu", "pill-tip"))
        }
        _ => crate::tr!("gpu", "pill-tip"),
    };
    Some(tip(
        warning_pill(label, Message::About(AboutMsg::GpuWarningOpen)),
        detail.into(),
    ))
}

/// The state of the parametric constraints: free, shown, in conflict.
pub(super) fn parametric_pills<'a>(
    pills: &mut Vec<Element<'a, Message>>,
    parametric_dof: Option<usize>,
    constraint_status: Option<bool>,
    parametric_conflicts: usize,
) {
    // Not a `StatusPill` (so not user-hideable yet): invisible until the
    // current scope actually has a ParametricConstraintSet, so a drawing
    // that never uses parametric constraints sees no new clutter.
    if let Some(dof) = parametric_dof {
        let pill = if dof == 0 {
            success_pill(crate::tf!("DOF: {dof}").into_owned())
        } else {
            status_pill(crate::tf!("DOF: {dof}").into_owned())
        };
        pills.push(tip(
            pill,
            if dof == 0 {
                t!("Fully constrained — no remaining degrees of freedom")
            } else {
                t!("Remaining degrees of freedom in the current parametric constraint scope")
            },
        ));
    }
    if let Some(enabled) = constraint_status {
        pills.push(tip(
            toggle_pill(
                include_bytes!("../../../../../assets/icons/constrain/gc_fix.svg"),
                enabled,
                Message::BlockEditorSettings(BlockEditorSettingsMsg::ToggleBlockConstraintStatus),
            ),
            t!("Constraint status display (BCONSTATUSMODE)"),
        ));
    }
    // Each click removes one flagged constraint.
    if parametric_conflicts > 0 {
        pills.push(
            tip(
                action_pill(
                    crate::tf!("⚠ {parametric_conflicts} conflicting").into_owned(),
                    Message::ResolveOneParametricConflict,
                ),
                t!("One or more parametric constraints conflict or are redundant\nClick to remove one and re-solve"),
            ),
        );
    }
}

impl StatusBar {
    /// The drawing aids, from the grid to the quad menu.
    pub(super) fn drafting_pills<'a>(
        &self,
        pills: &mut Vec<Element<'a, Message>>,
        config: &StatusBarConfig,
        snapper: &'a Snapper,
        modes: &StatusBarModes,
        lineweight_display: bool,
        menu: &StatusMenuData<'a>,
    ) {
        let &StatusBarModes {
            grid,
            grid_snap,
            ortho_mode,
            polar_mode,
            polar_increment_deg,
            dyn_input,
            otrack,
            dynamic_ucs,
            isometric_drafting,
            iso_plane,
            ..
        } = modes;
        let &StatusMenuData {
            polar_custom_input,
            tooltip_hidden,
            ..
        } = menu;
        let osnap_active = snapper.is_active();
        let vis = |p: StatusPill| config.is_visible(p);

        if vis(StatusPill::Grid) {
            pills.push(with_settings(
                tip(
                    toggle_pill(crate::ui::icons::GRID, grid, Message::StatusBar(StatusBarMsg::ToggleGrid)),
                    t!("Toggle Grid"),
                ),
                t!("Grid Settings..."),
                DraftingSettingsTab::SnapAndGrid,
            ));
        }
        if vis(StatusPill::Snap) {
            pills.push(with_settings(
                tip(
                    toggle_pill(crate::ui::icons::SNAP, grid_snap, Message::StatusBar(StatusBarMsg::ToggleGridSnap)),
                    t!("Toggle Grid Snap"),
                ),
                t!("Snap Settings..."),
                DraftingSettingsTab::SnapAndGrid,
            ));
        }
        if vis(StatusPill::Ortho) {
            pills.push(tip(
                toggle_pill(crate::ui::icons::ST_ORTHO, ortho_mode, Message::StatusBar(StatusBarMsg::ToggleOrtho)),
                t!("Orthogonal Mode\nF8"),
            ));
        }
        if vis(StatusPill::Lwt) {
            pills.push(tip(
                toggle_pill(
                    crate::ui::icons::ST_LWT,
                    lineweight_display,
                    Message::StatusBar(StatusBarMsg::ToggleLineweightDisplay),
                ),
                t!("Show Lineweight\nLWDISPLAY"),
            ));
        }
        if vis(StatusPill::Polar) {
            pills.push(polar_pill(
                polar_mode,
                polar_increment_deg,
                tooltip_hidden,
                crate::ui::popup::polar_popup::menu_entries(
                    polar_increment_deg,
                    polar_custom_input,
                ),
            ));
        }
        if vis(StatusPill::Dyn) {
            pills.push(with_settings(
                tip(
                    toggle_pill(crate::ui::icons::ST_DYN, dyn_input, Message::StatusBar(StatusBarMsg::ToggleDynInput)),
                    t!("Dynamic Input\nF12"),
                ),
                t!("Dynamic Input Settings..."),
                DraftingSettingsTab::DynamicInput,
            ));
        }
        if vis(StatusPill::Otrack) {
            pills.push(with_settings(
                tip(
                    toggle_pill(crate::ui::icons::ST_OTRACK, otrack, Message::StatusBar(StatusBarMsg::ToggleOTrack)),
                    t!("Object Snap Tracking\nF11"),
                ),
                t!("Object Snap Tracking Settings..."),
                DraftingSettingsTab::ObjectSnap,
            ));
        }
        if vis(StatusPill::Ducs) {
            pills.push(tip(
                toggle_pill(
                    crate::ui::icons::ST_DUCS,
                    dynamic_ucs,
                    Message::StatusBar(StatusBarMsg::ToggleDynamicUcs),
                ),
                t!("Dynamic UCS\nF6"),
            ));
        }
        if vis(StatusPill::Osnap) {
            pills.push(osnap_btn(
                osnap_active,
                snapper.snap_enabled,
                tooltip_hidden,
                crate::ui::popup::snap_popup::menu_entries(snapper, isometric_drafting, iso_plane),
            ));
        }
        // ── QUAD field (docs/quad-menu.md §3.6) ──────────────────────────
        // One mastertoggle left of the pill's caret opens the display-option
        // popup, both wired through `Message::Quad` / `Message::QuadOption`.
        // The mirrored flags live on `StatusBar` (refreshed per message by
        // the app). Hidden until turned on from the customization menu.
        if vis(StatusPill::Quad) {
            pills.push(quad_pill(
                self.quad.on,
                tooltip_hidden,
                crate::ui::popup::quad_status::menu_entries(self.quad),
            ));
        }
    }
}

/// The space, scale, viewport and unit pills.
pub(super) fn annotation_pills<'a>(
    pills: &mut Vec<Element<'a, Message>>,
    config: &StatusBarConfig,
    layout: &StatusBarLayoutState<'a>,
    linear_format: i16,
    menu: &StatusMenuData<'a>,
) {
    let &StatusBarLayoutState {
        current_layout,
        in_mspace,
        annotation_all_visible,
        annotation_auto_add,
        viewport_scale_synced,
        viewport_locked,
        ref geo_system,
        ..
    } = layout;
    let &StatusMenuData {
        tooltip_hidden,
        ..
    } = menu;
    let vis = |p: StatusPill| config.is_visible(p);

    if vis(StatusPill::Space) {
        pills.push(
            tip(
                space_mode_btn(current_layout, in_mspace),
                t!("PAPER: double-click viewport to enter MSPACE\nMODEL: click to switch to Model Space"),
            ),
        );
    }
    if vis(StatusPill::Scale) {
        pills.push(scale_pill(layout, menu));
    }
    if vis(StatusPill::AnnoVisibility) {
        pills.push(tip(
            toggle_pill(
                ST_ANNO_VISIBILITY,
                annotation_all_visible,
                Message::StatusBar(StatusBarMsg::ToggleAnnotationVisibility),
            ),
            t!("Show Annotation Objects"),
        ));
    }
    if vis(StatusPill::AnnoAutoAdd) {
        pills.push(tip(
            toggle_pill(
                ST_ANNO_AUTO_ADD,
                annotation_auto_add,
                Message::StatusBar(StatusBarMsg::ToggleAnnotationAutoAdd),
            ),
            t!("Automatically Add Scales"),
        ));
    }
    if vis(StatusPill::VpScaleSync) {
        if let Some(synced) = viewport_scale_synced {
            pills.push(tip(
                toggle_pill(
                    ST_VP_SCALE_SYNC,
                    synced,
                    Message::Viewport(ViewportMsg::SyncViewportAnnotationScale),
                ),
                t!("Viewport / Annotation Scale Sync"),
            ));
        }
    }
    if vis(StatusPill::VpLock) {
        if let Some(locked) = viewport_locked {
            pills.push(tip(
                toggle_pill(crate::ui::icons::LOCK, locked, Message::StatusBar(StatusBarMsg::ToggleViewportLock)),
                t!("Lock/Unlock Viewport"),
            ));
        }
    }
    if vis(StatusPill::Units) {
        pills.push(status_menu::menu_bar(
            menu_tip(
                popup_pill(t!(crate::modules::draw::units::linear_format_short(
                    linear_format
                ))),
                t!("Units (LUNITS)\nHow lengths are written\nClick to change"),
                tooltip_hidden,
            ),
            crate::ui::popup::units_popup::menu_entries(linear_format),
            140.0,
        ));
    }
    if vis(StatusPill::Geo) {
        if let Some((name, details)) = geo_system {
            pills.push(tip(popup_pill(name), details.clone().into()));
        }
    }
}

/// How objects show and are selected.
pub(super) fn selection_pills<'a>(
    pills: &mut Vec<Element<'a, Message>>,
    config: &StatusBarConfig,
    modes: &StatusBarModes,
    menu: &StatusMenuData<'a>,
    viewport_count: usize,
) {
    let &StatusBarModes {
        isolation_active,
        transparency_display,
        quick_properties,
        rollover_tips,
        selection_filter_active,
        selection_cycling,
        toolbars_locked,
        lasso,
        ..
    } = modes;
    let &StatusMenuData {
        has_selection,
        ref selection_types,
        selection_filter,
        sub_object_picks,
        tooltip_hidden,
        ..
    } = menu;
    let vis = |p: StatusPill| config.is_visible(p);

    if vis(StatusPill::Transparency) {
        pills.push(tip(
            toggle_pill(
                crate::ui::icons::ST_TRANSPARENCY,
                transparency_display,
                Message::StatusBar(StatusBarMsg::ToggleTransparencyDisplay),
            ),
            t!("Show Transparency\nForce opaque when off"),
        ));
    }
    if vis(StatusPill::Isolate) {
        pills.push(status_menu::menu_bar(
            menu_tip(
                toggle_pill(
                    crate::ui::icons::ST_ISOLATE,
                    isolation_active,
                    Message::Chrome(ChromeMsg::StatusMenuTooltipHidden(true)),
                ),
                t!("Isolate Objects\nClick for Isolate / Hide / End"),
                tooltip_hidden,
            ),
            crate::ui::popup::isolate_popup::menu_entries(has_selection, isolation_active),
            160.0,
        ));
    }
    if vis(StatusPill::QuickProps) {
        pills.push(with_settings(
            tip(
                toggle_pill(
                    crate::ui::icons::ST_QUICKPROPS,
                    quick_properties,
                    Message::StatusBar(StatusBarMsg::ToggleQuickProperties),
                ),
                t!("Quick Properties\nFloating panel on selection"),
            ),
            t!("Quick Properties Settings..."),
            DraftingSettingsTab::QuickProperties,
        ));
    }
    if vis(StatusPill::RolloverTips) {
        pills.push(tip(
            toggle_pill(
                crate::ui::icons::ST_ROLLOVERTIPS,
                rollover_tips,
                Message::StatusBar(StatusBarMsg::ToggleRolloverTips),
            ),
            crate::tr!("property-box", "button-tip").into(),
        ));
    }
    if vis(StatusPill::SelFilter) {
        pills.push(status_menu::menu_bar(
            menu_tip(
                toggle_pill(
                    crate::ui::icons::ST_FILTER,
                    selection_filter_active,
                    Message::Chrome(ChromeMsg::StatusMenuTooltipHidden(true)),
                ),
                t!("Selection Filtering\nLimit which object types can be picked"),
                tooltip_hidden,
            ),
            crate::ui::popup::selection_filter_popup::menu_entries(
                selection_types,
                selection_filter,
                sub_object_picks,
            ),
            180.0,
        ));
    }
    if vis(StatusPill::SelCycle) {
        pills.push(with_settings(
            tip(
                toggle_pill(
                    crate::ui::icons::ST_SELCYCLE,
                    selection_cycling,
                    Message::StatusBar(StatusBarMsg::ToggleSelectionCycling),
                ),
                t!("Selection Cycling\nRepeat-click to step through overlapping objects"),
            ),
            t!("Selection Cycling Settings..."),
            DraftingSettingsTab::SelectionCycling,
        ));
    }
    if vis(StatusPill::Lasso) {
        pills.push(tip(
            toggle_pill(
                crate::ui::icons::ST_LASSO,
                lasso,
                Message::StatusBar(StatusBarMsg::ToggleLasso),
            ),
            format!("{}\nPICKAUTO", t!("Allow Press and Drag for Lasso")).into(),
        ));
    }
    if vis(StatusPill::Vp) && viewport_count > 0 {
        pills.push(tip(
            status_pill(t!("%{n} VP", n = viewport_count)),
            t!("Viewport count in active layout"),
        ));
    }
    if toolbars_locked {
        pills.push(tip(
            toggle_pill(
                crate::icon_assets::LOCK,
                true,
                Message::Toolbars(crate::ui::toolbars::Msg::Unlock),
            ),
            crate::tr!("toolbar", "statusbar-lockui").into(),
        ));
    }
}

/// The view, the visual style, the clean screen and the workspace.
pub(super) fn view_pills<'a>(
    pills: &mut Vec<Element<'a, Message>>,
    config: &StatusBarConfig,
    modes: &StatusBarModes,
    menu: &StatusMenuData<'a>,
) {
    let &StatusBarModes {
        clean_screen,
        render_mode,
        ref render_style_name,
        view_direction,
        ..
    } = modes;
    let &StatusMenuData {
        tooltip_hidden,
        workspaces,
        current_workspace,
        ..
    } = menu;
    let vis = |p: StatusPill| config.is_visible(p);

    if let (true, Some(current)) = (vis(StatusPill::ViewDirection), view_direction) {
        pills.push(status_menu::menu_bar(
            menu_tip(
                popup_pill(crate::ui::popup::view_direction_popup::view_name(current)),
                format!("{}\n{} -VIEW", t!("View Direction"), t!("Command:")).into(),
                tooltip_hidden,
            ),
            crate::ui::popup::view_direction_popup::menu_entries(current),
            160.0,
        ));
    }
    if vis(StatusPill::VisualStyle) {
        let label = render_style_name.clone().unwrap_or_else(|| {
            t!(crate::modules::view::visual_style::label_for(render_mode)).into_owned()
        });
        pills.push(status_menu::menu_bar(
            menu_tip(
                popup_pill(label),
                format!("{}\n{} VSCURRENT", t!("Visual Style"), t!("Command:")).into(),
                tooltip_hidden,
            ),
            crate::ui::popup::visual_style_popup::menu_entries(render_mode),
            180.0,
        ));
    }
    if vis(StatusPill::CleanScreen) {
        pills.push(tip(
            toggle_pill(
                crate::ui::icons::ST_CLEANSCREEN,
                clean_screen,
                Message::Panels(PanelsMsg::ToggleCleanScreen),
            ),
            t!("Clean Screen\nHide ribbon and panels"),
        ));
    }
    if vis(StatusPill::Workspace) {
        let title = workspaces
            .iter()
            .find(|ws| ws.name.eq_ignore_ascii_case(current_workspace))
            .map_or_else(|| current_workspace.to_string(), |ws| ws.title.clone());
        pills.push(status_menu::menu_bar(
            menu_tip(
                workspace_btn(config.workspace_label.then_some(title.clone())),
                format!(
                    "{}\n{title}",
                    crate::tr!("toolbar", "workspace-switch")
                )
                .into(),
                tooltip_hidden,
            ),
            statusbar_menu::workspace_entries(
                workspaces,
                current_workspace,
                config.workspace_label,
            ),
            220.0,
        ));
    }
}

/// Put the tabs of the layouts and the edited blocks, and the button for a new
/// layout, in `left`; those that scroll on the one row in `strip`.
pub(super) fn layout_tabs<'a>(
    left: &mut Vec<Element<'a, Message>>,
    strip: &mut Vec<Element<'a, Message>>,
    layout: &StatusBarLayoutState<'a>,
) {
    let &StatusBarLayoutState {
        ref layouts,
        ref block_tabs,
        current_layout,
        ref active_block,
        is_start,
        rename_state,
        layout_tabs_one_row,
        last_layout,
        ref selected_layouts,
        ..
    } = layout;

    let add_button = button(text("+").size(12))
        .style(button::subtle)
        .padding([4, 8]);
    let add_btn = if is_start {
        tip(
            add_button.into(),
            t!("Open or create a drawing to add a layout."),
        )
    } else {
        add_button.on_press(Message::Layout(LayoutMsg::Create)).into()
    };
    // Paper layouts only: `layouts[0]` is always "Model". Derived once
    // from the shared `Arc` and cloned (cheap refcount bump) per tab.
    let reorderable_layouts: Arc<[String]> = Arc::from(layouts.get(1..).unwrap_or(&[]));
    // Shared once per frame: block tabs carry no reorder set, so reuse
    // one empty Arc (refcount bump) instead of allocating per tab.
    let empty_reorderable: Arc<[String]> = Arc::from([] as [String; 0]);
    let mut place = |tab: Element<'a, Message>, id: String, fixed: bool| {
        if fixed || !layout_tabs_one_row {
            left.push(tab);
        } else {
            strip.push(container(tab).id(iced::widget::Id::from(id)).into());
        }
    };
    for (index, name) in layouts.iter().enumerate() {
        let is_active = active_block.is_none() && name.as_str() == current_layout;
        let renaming = rename_state
            .filter(|(orig, _)| orig.as_str() == name.as_str())
            .map(|(_, edit)| edit.as_str());
        let press_msg = Message::Layout(LayoutMsg::TabPress(name.to_owned()));
        let tab = space_tab(
            name.to_owned(),
            is_active,
            // The layout to go back to from Model.
            layout_tabs_one_row
                && current_layout == "Model"
                && last_layout == Some(name.as_str()),
            renaming,
            !is_start,
            reorderable_layouts.clone(),
            selected_layouts.clone(),
            layout_tabs_one_row,
            press_msg,
            LAYOUT_TAB_KEY,
        );
        place(tab, format!("{LAYOUT_TAB_KEY}:{name}"), index == 0);
    }
    for name in block_tabs.iter() {
        let is_active = active_block.as_deref() == Some(name.as_str());
        let switch_msg = Message::BlockEdit(BlockEditMsg::Switch(name.to_owned()));
        let tab = space_tab(
            name.to_owned(),
            is_active,
            false,
            None,
            !is_start,
            empty_reorderable.clone(),
            empty_reorderable.clone(),
            layout_tabs_one_row,
            switch_msg,
            BLOCK_TAB_KEY,
        );
        place(tab, format!("{BLOCK_TAB_KEY}:{name}"), false);
    }
    place(add_btn, String::new(), false);
}
