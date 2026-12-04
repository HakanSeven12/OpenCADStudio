// Evaluation-only regression for the IFC warning status area.
use super::*;
use crate::ui::modal::ModalSizing;
use iced_test::simulator::Simulator;
#[test]
fn ifc_warning_is_visible_and_create_remains_enabled() {
    let model = Arc::new(crate::ifc_plan::load_model(crate::ifc_plan::TWO_WALLS_FIXTURE).unwrap());
    let mut state = IfcPlanDialog::new("two-walls.ifc".into());
    let cancel = crate::t!("Cancel").into_owned();
    let height = {
        let mut loading = Simulator::with_size(
            iced::Settings::default(),
            (430., 285.),
            view(&state, ModalSizing::INTRINSIC),
        );
        let cancel_bounds = loading.find(cancel.as_str()).unwrap().bounds();
        cancel_bounds.y + cancel_bounds.height + 16.
    };
    state.set_model(model);
    state.pending = false;
    state.warning = Some(crate::tr!("ifc2plan", "geometry-warning"));
    let restored = IfcPlanDialog::from_previous(&state.previous().unwrap());
    assert_eq!(restored.warning, state.warning);
    let mut loaded = Simulator::with_size(
        iced::Settings::default(),
        (430., height),
        view(&restored, ModalSizing::FILL),
    );
    let warning = loaded.find(restored.warning.as_deref().unwrap()).unwrap();
    let visible = warning.visible_bounds().expect("warning must be visible");
    assert!(
        visible.height + 0.01 >= warning.bounds().height,
        "warning must fit loading status slot"
    );
    loaded
        .click(crate::tr!("ifc2plan", "create").as_str())
        .unwrap();
    assert!(loaded.into_messages().any(|m| matches!(
        m,
        Message::ImportDialog(ImportDialogMsg::IfcPlan(IfcPlanMsg::Import))
    )));
}
