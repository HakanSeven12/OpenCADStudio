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
            (780., 674.),
            view(&state, ModalSizing::INTRINSIC),
        );
        let cancel_bounds = loading.find(cancel.as_str()).unwrap().bounds();
        cancel_bounds.y + cancel_bounds.height + 16.
    };
    state.set_model(model);
    state.pending = false;
    state.warning = Some(crate::tr!("ifc2plan", "geometry-warning"));
    state.options.layers = LayerMode::Object;
    state.options.show_layers = true;
    state.options.location = Location::Coordinates;
    let restored = IfcPlanDialog::from_previous(&state.previous().unwrap());
    assert_eq!(restored.warning, state.warning);
    let mut loaded = Simulator::with_size(
        iced::Settings::default(),
        (780., height),
        view(&restored, ModalSizing::FILL),
    );
    for label in [
        crate::tr!("ifc2plan", "lines-info"),
        "IFC-WALL".to_string(),
    ] {
        let field = loaded.find(label.as_str()).unwrap();
        let bounds = field.bounds();
        let visible = field
            .visible_bounds()
            .expect("visible even alongside a warning");
        assert!(
            visible.height + 0.01 >= bounds.height,
            "{label}: {visible:?} vs {bounds:?}"
        );
    }
    assert!(loaded.find("IFC-FURNITURE").is_err());
    assert!(loaded.find("IFC-OTHER").is_err());
    let warning = loaded.find(restored.warning.as_deref().unwrap()).unwrap();
    let visible = warning.visible_bounds().expect("warning must be visible");
    assert!(
        visible.height + 0.01 >= warning.bounds().height,
        "warning must fit loading status slot"
    );
    loaded
        .click(crate::tr!("common", "import").as_str())
        .unwrap();
    assert!(loaded.into_messages().any(|m| matches!(
        m,
        Message::ImportDialog(ImportDialogMsg::IfcPlan(IfcPlanMsg::Import))
    )));
}
