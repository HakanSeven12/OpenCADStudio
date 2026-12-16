//! The Dimension Style Manager's fields that cannot be edited are no stop
//! for Tab; the fields that can be edited are.

use super::*;

fn edit() -> Edit {
    Edit {
        mode: Mode::Modify,
        name: "Standard".into(),
        draft: DimStyle::standard(),
        tab: 0,
        texts: Vec::new(),
        dimtaln: 0,
        dirty: false,
    }
}

/// Whether Tab passes over `element`: it has no field that can take the
/// keyboard focus.
fn skipped(element: Element<'_, Message>) -> bool {
    let mut ui = iced_test::simulator::Simulator::with_size(
        iced::Settings::default(),
        (300.0, 60.0),
        element,
    );
    ui.find(|candidate: iced_test::selector::Candidate<'_>| {
        matches!(candidate, iced_test::selector::Candidate::Focusable { .. }).then_some(())
    })
    .is_err()
}

#[test]
fn tab_passes_over_a_disabled_field_only() {
    let e = edit();
    assert!(skipped(input(&e, "DIMFXL", false)));
    assert!(!skipped(input(&e, "DIMFXL", true)));
}

#[test]
fn tab_passes_over_the_new_name_only_when_it_comes_from_the_start_style() {
    let mut draft = CreateDraft {
        name: "Copy of Standard".into(),
        start_with: "Standard".into(),
        annotative: false,
        use_for: 0,
    };
    assert!(
        !skipped(new_name_field(&draft)),
        "all dimensions: typed name"
    );
    draft.use_for = 1;
    assert!(
        skipped(new_name_field(&draft)),
        "linear only: start style's name"
    );
}

/// Whether typing into the New Style name field sends its name message.
fn takes_typing(draft: &CreateDraft) -> bool {
    let mut ui = iced_test::simulator::Simulator::with_size(
        iced::Settings::default(),
        (300.0, 60.0),
        new_name_field(draft),
    );
    let _ = ui.click(iced::widget::Id::new("ds-new-name"));
    let _ = ui.typewrite("x");
    ui.into_messages()
        .any(|message| matches!(message, Message::DimStyleDlg(DsMsg::CreateName(_))))
}

#[test]
fn the_new_name_takes_typing_only_when_it_is_not_the_start_styles() {
    let mut draft = CreateDraft {
        name: "Copy of Standard".into(),
        start_with: "Standard".into(),
        annotative: false,
        use_for: 0,
    };
    assert!(takes_typing(&draft));
    draft.use_for = 1;
    assert!(!takes_typing(&draft));
}
