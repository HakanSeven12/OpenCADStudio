//! IFC controls inside the existing External References Details pane.
use super::xref_manager::{XrefMsg, XrefRowId};
use crate::ui::{
    kit,
    message::Message,
    style::{chrome, kit_metrics as km, text as ui_text},
};
use iced::widget::{column, container, pick_list, row, text};
use iced::{Element, Length};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawingMethod {
    Legacy,
    Current,
}
impl std::fmt::Display for DrawingMethod {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let value = match self {
            Self::Legacy => crate::tr!("ifc-xref", "legacy-choice"),
            Self::Current => crate::tr!("ifc-xref", "current-choice"),
        };
        f.write_str(&value)
    }
}

#[derive(Clone, Debug)]
pub struct IfcDetailsState {
    pub accepted_diagnostics:
        Option<crate::io::xref::ifc_slice::continuity::wire::SavedDiagnostics>,
    pub row: XrefRowId,
    pub generation: u64,
    pub loading: bool,
    pub applying: bool,
    pub legacy: bool,
    pub selected: Option<DrawingMethod>,
    pub remembered: Option<DrawingMethod>,
    pub current_available: bool,
    pub partial_projection: bool,
    pub legacy_available: bool,
    pub geometry_warning: bool,
    pub known_affected_objects: Option<usize>,
    pub warnings: Vec<String>,
    pub error: Option<String>,
    pub affected_dimensions: usize,
    pub affected_points: usize,
    pub expected_dimensions: usize,
    pub expected_points: usize,
    pub details_open: bool,
}

fn msg(event: XrefMsg) -> Message {
    Message::Xref(event)
}
fn body(value: String) -> Element<'static, Message> {
    text(value)
        .size(ui_text::UI)
        .line_height(ui_text::line())
        .width(Length::Fill)
        .into()
}
fn warning(value: String) -> Element<'static, Message> {
    text(value)
        .size(ui_text::UI)
        .line_height(ui_text::line())
        .width(Length::Fill)
        .style(|theme| iced::widget::text::Style {
            color: Some(chrome::warning(theme)),
        })
        .into()
}

/// Show IFC-specific details only when they explain a choice, an ongoing
/// source check, a diagnostic or an attachment requiring attention.
pub fn has_content(state: &IfcDetailsState) -> bool {
    state.legacy
        || state.loading
        || state.geometry_warning
        || state.error.is_some()
        || !state.warnings.is_empty()
        || state.affected_dimensions > 0
        || state.affected_points > 0
        || state.expected_dimensions > 0
        || state.expected_points > 0
        || state
            .accepted_diagnostics
            .as_ref()
            .is_some_and(|d| d.geometry_warning || !d.messages.is_empty())
}

pub fn content(state: &IfcDetailsState) -> Element<'_, Message> {
    if !has_content(state) {
        return iced::widget::Space::new().height(0).into();
    }
    let mut rows =
        column![kit::section_bar(crate::tr!("ifc-xref", "section"), vec![])].spacing(km::TOOL_GAP);
    if state.legacy {
        rows = rows.push(kit::row_view(
            kit::name_text(crate::tr!("ifc-xref", "used-method")),
            kit::value_cell(crate::tr!("ifc-xref", "legacy-used"), false),
            false,
            None,
        ));
        rows = rows.push(body(crate::tr!("ifc-xref", "new-method")));
    }
    if let Some(d) = state.accepted_diagnostics.as_ref().filter(|d| {
        (d.geometry_warning || !d.messages.is_empty())
            && !state.geometry_warning
            && state.warnings.is_empty()
    }) {
        rows = rows.push(warning(crate::tr!("ifc-xref", "accepted-warning")));
        if d.geometry_warning && !state.geometry_warning {
            rows = rows.push(body(crate::tr!("ifc-xref", "check-boundaries")));
        }
    }
    if state.applying {
        rows = rows.push(body(crate::tr!("ifc-xref", "applying")));
    } else if state.loading {
        // The saved method and the person's draft choice are already known.
        // Only source diagnostics and applying the choice await inspection.
        rows = rows.push(body(crate::tr!("ifc-xref", "checking")));
    }
    if state.error.is_some() {
        rows = rows.push(warning(crate::tr!("ifc-xref", "inspection-failed")));
    }
    if state.partial_projection && state.selected != Some(DrawingMethod::Legacy) {
        rows = rows.push(warning(crate::tr!("ifc-xref", "partial-projection")));
    }
    if state.geometry_warning {
        let title = state.known_affected_objects.map_or_else(
            || crate::tr!("ifc-xref", "geometry-warning"),
            |count| crate::tr!("ifc-xref", "object-warning", count = count as i64),
        );
        rows = rows
            .push(warning(title))
            .push(body(crate::tr!("ifc-xref", "check-boundaries")));
    } else if !state.warnings.is_empty() {
        rows = rows.push(warning(crate::tr!("ifc-xref", "source-warnings")));
    }
    if state.legacy {
        rows = legacy_choice(state, rows);
    }
    if state.selected != Some(DrawingMethod::Legacy) && state.expected_dimensions > 0 {
        rows = rows.push(warning(crate::tr!(
            "ifc-xref",
            "will-need-repair",
            count = state.expected_dimensions as i64
        )));
        rows = rows.push(body(crate::tr!("ifc-xref", "last-values")));
    }
    if state.affected_dimensions > 0 {
        rows = rows.push(warning(crate::tr!(
            "ifc-xref",
            "need-repair",
            count = state.affected_dimensions as i64
        )));
        rows = rows.push(kit::text_button(
            crate::tr!("ifc-xref", "show-dimensions"),
            Some(msg(XrefMsg::IfcShowAffected(state.row.clone(), false))),
            false,
        ));
        rows = rows.push(kit::text_button(
            crate::tr!("ifc-xref", "reassociate"),
            Some(msg(XrefMsg::IfcShowAffected(state.row.clone(), true))),
            false,
        ));
    }
    if state
        .accepted_diagnostics
        .as_ref()
        .is_some_and(|d| d.geometry_warning || !d.messages.is_empty())
        || !state.warnings.is_empty()
        || state.error.is_some()
        || state.affected_points > 0
        || state.expected_points > 0
    {
        rows = rows.push(kit::category_bar(
            crate::tr!("ifc-xref", "technical-details"),
            !state.details_open,
            msg(XrefMsg::IfcDetailsToggle),
        ));
        if state.details_open {
            if let Some(d) = &state.accepted_diagnostics {
                rows = rows.push(body(crate::tr!("ifc-xref", "accepted-details")));
                for message in &d.messages {
                    rows = rows.push(body(message.clone()));
                }
                if !d.affected_step_ids.is_empty() {
                    rows = rows.push(body(format!(
                        "IFC STEP: {}",
                        d.affected_step_ids
                            .iter()
                            .map(|id| format!("#{id}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )));
                }
                if d.truncated {
                    rows = rows.push(body(crate::tr!("ifc-xref", "diagnostics-truncated")));
                }
            }
            if !state.warnings.is_empty() {
                rows = rows.push(body(crate::tr!("ifc-xref", "next-source-details")));
            }
            for value in state.warnings.iter().chain(state.error.iter()) {
                rows = rows.push(body(value.clone()));
            }
            rows = rows.push(body(crate::tr!(
                "ifc-xref",
                "point-counts",
                affected = state.affected_points as i64,
                expected = state.expected_points as i64
            )));
            rows = rows.push(body(crate::tr!("ifc-xref", "snap-advice")));
        }
    }
    rows.into()
}

/// The choice of drawing method for a reference saved by an older version.
fn legacy_choice<'a>(
    state: &'a IfcDetailsState,
    mut rows: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    let row = state.row.clone();
    rows = rows
        .push(body(crate::tr!("ifc-xref", "reload-with")))
        .push(
            container(
                pick_list(
                    state.selected,
                    [DrawingMethod::Legacy, DrawingMethod::Current],
                    ToString::to_string,
                )
                .on_select(move |method| msg(XrefMsg::IfcMethodChoice(row.clone(), method)))
                .placeholder(crate::tr!("ifc-xref", "choose-method"))
                .text_size(ui_text::UI)
                .padding(kit::BOX_PAD)
                .style(kit::pick_list_style)
                .menu_style(kit::pick_menu_style)
                .width(Length::Fill),
            )
            .id("ifc-drawing-method")
            .width(Length::Fill),
        )
        .push(body(crate::tr!("ifc-xref", "remember-choice")));
    if state.selected == Some(DrawingMethod::Current) {
        rows = rows.push(body(crate::tr!("ifc-xref", "drawing-can-change")));
    }
    rows
}

/// Keep the action outside the scrolling detail text, like other OCS palettes.
pub fn footer(state: &IfcDetailsState) -> Element<'_, Message> {
    let pending_choice =
        state.legacy && (state.remembered.is_none() || state.selected != state.remembered);
    let can_apply = pending_choice || (!state.legacy && state.partial_projection);
    if !can_apply && state.error.is_none() {
        return iced::widget::Space::new().height(0).into();
    }
    let enabled = !state.loading
        && match state.selected {
            Some(DrawingMethod::Legacy) => state.legacy_available,
            Some(DrawingMethod::Current) => true,
            None => false,
        };
    let mut actions = row![].spacing(km::TOOL_GAP);
    if state.error.is_some() {
        actions = actions.push(kit::text_button(
            crate::tr!("ifc-xref", "check-source"),
            (!state.loading).then(|| msg(XrefMsg::IfcInspect(state.row.clone()))),
            false,
        ));
    }
    if can_apply {
        actions = actions.push(
            container(kit::text_button(
                crate::tr!("ifc-xref", "apply-reload"),
                enabled.then(|| msg(XrefMsg::IfcApplyMethod(state.row.clone()))),
                true,
            ))
            .width(Length::Fill),
        );
    }
    kit::band(actions)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use iced_test::Simulator;

    fn state() -> IfcDetailsState {
        IfcDetailsState {
            accepted_diagnostics: None,
            row: XrefRowId::of(7, "building.ifc"),
            generation: 1,
            loading: false,
            applying: false,
            legacy: true,
            selected: Some(DrawingMethod::Current),
            remembered: None,
            current_available: true,
            partial_projection: false,
            legacy_available: true,
            geometry_warning: true,
            known_affected_objects: None,
            warnings: vec!["Detailed source diagnostic ".repeat(200)],
            error: None,
            affected_dimensions: 2,
            affected_points: 3,
            expected_dimensions: 1,
            expected_points: 2,
            details_open: true,
        }
    }
    #[test]
    fn ifc_xref_method_follows_file_properties_in_the_real_palette() {
        use super::super::xref_manager::XrefManagerPanel;
        use crate::io::xref_model::{RefKind, ReferenceEntry};
        let _guard = crate::ui::headless_ui_lock();
        for legacy in [true, false] {
            let mut state = state();
            state.legacy = legacy;
            state.selected = (!legacy).then_some(DrawingMethod::Current);
            state.details_open = false;
            state.warnings = vec!["A source geometry warning".into()];
            let mut entry = ReferenceEntry::new(7, "Building-Architecture", RefKind::DwgXref);
            entry.saved_path = "building.ifc".into();
            let mut panel = XrefManagerPanel::default();
            panel.entries = vec![entry];
            panel.anchor = Some(0);
            panel.selected.insert(0);
            panel.ifc_details = Some(state);
            panel.reveal_ifc_details();
            let doc = document::Document::default();
            let view = panel.view(
                800.,
                crate::ui::dock::Chrome {
                    floating: true,
                    ..Default::default()
                },
                0,
                &doc,
            );
            let mut ui = Simulator::with_size(iced::Settings::default(), (800., 760.), view);
            let properties_y = ui.find(crate::t!("Found At").as_ref()).unwrap().bounds().y;
            let method_label = crate::tr!("ifc-xref", "section");
            let method_y = ui.find(method_label.as_str()).unwrap().bounds().y;
            assert!(
                properties_y < method_y,
                "the ordinary file properties precede IFC drawing controls"
            );
            // Pick-list placeholders are not text selector targets in this
            // Iced version. Inspect the actual control bounds by stable ID.
            if legacy {
                let target = ui
                    .find(iced::widget::Id::new("ifc-drawing-method"))
                    .unwrap();
                let visible = target
                    .visible_bounds()
                    .expect("method choice must be visible");
                assert!(
                    visible.height + 0.01 >= target.bounds().height,
                    "clipped method choice"
                );
            }
            let target = ui.find(method_label.as_str()).unwrap();
            let visible = target
                .visible_bounds()
                .expect("IFC method fits below ordinary properties in a normal-height palette");
            assert!(
                visible.height + 0.01 >= target.bounds().height,
                "clipped IFC method control: {method_label}"
            );
        }
    }

    #[test]
    fn ifc_xref_current_method_hides_clean_section_but_keeps_warnings_and_repairs() {
        let _guard = crate::ui::headless_ui_lock();
        let mut state = state();
        state.legacy = false;
        state.selected = Some(DrawingMethod::Current);
        state.remembered = state.selected;
        state.geometry_warning = false;
        state.known_affected_objects = None;
        state.warnings.clear();
        state.affected_dimensions = 0;
        state.affected_points = 0;
        state.expected_dimensions = 0;
        state.expected_points = 0;
        state.details_open = false;
        let mut ui = Simulator::with_size(iced::Settings::default(), (500., 400.), content(&state));
        assert!(
            ui.find(crate::tr!("ifc-xref", "section").as_str()).is_err(),
            "a healthy current reference needs no extra IFC section"
        );
        drop(ui);
        state.geometry_warning = true;
        let mut ui = Simulator::with_size(iced::Settings::default(), (500., 400.), content(&state));
        assert!(ui.find(crate::tr!("ifc-xref", "section").as_str()).is_ok());
        assert!(ui
            .find(crate::tr!("ifc-xref", "geometry-warning").as_str())
            .is_ok());
        assert!(
            ui.find(crate::tr!("ifc-xref", "used-method").as_str())
                .is_err(),
            "warnings do not require a redundant current-method row"
        );
        drop(ui);
        state.geometry_warning = false;
        state.affected_dimensions = 1;
        state.affected_points = 1;
        let mut ui = Simulator::with_size(iced::Settings::default(), (500., 400.), content(&state));
        ui.click(crate::tr!("ifc-xref", "show-dimensions").as_str())
            .unwrap();
        assert!(ui
            .into_messages()
            .any(|m| matches!(m, Message::Xref(XrefMsg::IfcShowAffected(_, false)))));
    }

    #[test]
    fn ifc_xref_current_method_uses_normal_reload_instead_of_a_duplicate_apply_button() {
        let _guard = crate::ui::headless_ui_lock();
        let mut state = state();
        state.legacy = false;
        state.selected = Some(DrawingMethod::Current);
        let mut ui = Simulator::with_size(iced::Settings::default(), (360., 140.), footer(&state));
        assert!(
            ui.find(crate::tr!("ifc-xref", "apply-reload").as_str())
                .is_err(),
            "current references use the existing XREF reload controls"
        );
        assert!(
            ui.find(crate::tr!("ifc-xref", "check-source").as_str())
                .is_err(),
            "automatic successful inspection needs no permanent extra action"
        );
    }

    #[test]
    fn ifc_xref_remembered_legacy_uses_normal_reload_until_the_choice_changes() {
        let _guard = crate::ui::headless_ui_lock();
        let mut state = state();
        state.remembered = Some(DrawingMethod::Legacy);
        state.selected = Some(DrawingMethod::Legacy);
        let label = crate::tr!("ifc-xref", "apply-reload");
        let mut ui = Simulator::with_size(iced::Settings::default(), (360., 140.), footer(&state));
        assert!(ui.find(label.as_str()).is_err());
        drop(ui);
        state.selected = Some(DrawingMethod::Current);
        let mut ui = Simulator::with_size(iced::Settings::default(), (360., 140.), footer(&state));
        ui.click(label.as_str()).unwrap();
        assert!(ui
            .into_messages()
            .any(|m| matches!(m, Message::Xref(XrefMsg::IfcApplyMethod(_)))));
    }

    #[test]
    fn ifc_xref_usable_warning_does_not_disable_explicit_current_regeneration() {
        let _guard = crate::ui::headless_ui_lock();
        let state = state();
        let label = crate::tr!("ifc-xref", "apply-reload");
        let mut ui = Simulator::with_size(iced::Settings::default(), (360., 140.), footer(&state));
        ui.click(label.as_str()).unwrap();
        assert!(ui
            .into_messages()
            .any(|m| matches!(m,Message::Xref(XrefMsg::IfcApplyMethod(row)) if row.key==7)));
    }
    #[test]
    fn ifc_xref_explicit_current_action_can_attempt_even_after_inspection_failure() {
        let _guard = crate::ui::headless_ui_lock();
        let mut state = state();
        state.current_available = false;
        state.error = Some("The projection produced no linework".into());
        let label = crate::tr!("ifc-xref", "apply-reload");
        let mut ui = Simulator::with_size(iced::Settings::default(), (500., 140.), footer(&state));
        ui.click(label.as_str()).unwrap();
        assert!(ui
            .into_messages()
            .any(|m| matches!(m, Message::Xref(XrefMsg::IfcApplyMethod(_)))));
    }

    #[test]
    fn ifc_xref_unselected_legacy_does_not_apply_and_long_details_leave_footer_visible() {
        let _guard = crate::ui::headless_ui_lock();
        let mut state = state();
        state.selected = None;
        let label = crate::tr!("ifc-xref", "apply-reload");
        let panel = iced::widget::column![
            container(kit::scroll_area(content(&state))).height(Length::Fill),
            footer(&state)
        ]
        .height(Length::Fill);
        let mut ui = Simulator::with_size(iced::Settings::default(), (360., 460.), panel);
        let target = ui.find(label.as_str()).unwrap();
        let visible = target.visible_bounds().expect("footer must remain visible");
        assert!(visible.height + 0.01 >= target.bounds().height);
        ui.click(label.as_str()).unwrap();
        assert!(!ui
            .into_messages()
            .any(|m| matches!(m, Message::Xref(XrefMsg::IfcApplyMethod(_)))));
    }
    #[test]
    fn ifc_xref_loading_shows_method_and_accepts_a_draft_choice_before_source_diagnostics() {
        let _guard = crate::ui::headless_ui_lock();
        let mut state = state();
        state.loading = true;
        state.selected = None;
        state.geometry_warning = false;
        state.warnings.clear();
        state.expected_dimensions = 0;
        state.expected_points = 0;
        let mut ui = Simulator::with_size(iced::Settings::default(), (500., 600.), content(&state));
        assert!(ui
            .find(crate::tr!("ifc-xref", "used-method").as_str())
            .is_ok());
        assert!(ui.find(crate::tr!("ifc-xref", "checking").as_str()).is_ok());
        let picker = iced::widget::Id::new("ifc-drawing-method");
        assert!(
            ui.find(picker.clone()).is_ok(),
            "method choice comes from saved metadata, not IFC preparation"
        );
        // This Iced menu draws options without text-selector operations.
        // Its supported command-wheel gesture selects the last option and
        // exercises the actual pick-list callback while inspection is pending.
        let bounds = ui.find(picker).unwrap().bounds();
        ui.point_at(bounds.center());
        ui.simulate([
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(
                iced::keyboard::Modifiers::COMMAND,
            )),
            iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
                delta: iced::mouse::ScrollDelta::Lines { x: 0., y: 1. },
            }),
        ]);
        assert!(ui.into_messages().any(|m| matches!(
            m,
            Message::Xref(XrefMsg::IfcMethodChoice(_, DrawingMethod::Current))
        )));
        state.selected = Some(DrawingMethod::Current);
        let mut footer =
            Simulator::with_size(iced::Settings::default(), (500., 100.), footer(&state));
        footer
            .click(crate::tr!("ifc-xref", "apply-reload").as_str())
            .unwrap();
        assert!(
            !footer
                .into_messages()
                .any(|m| matches!(m, Message::Xref(XrefMsg::IfcApplyMethod(_)))),
            "only applying waits for checked source consequences"
        );
    }
}
