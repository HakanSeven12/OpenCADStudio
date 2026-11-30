#[test]
fn every_application_menu_command_is_known() {
    let known = crate::command::all_registered_command_names();
    for command in [
        "NEW",
        "OPEN",
        "QSAVE",
        "SAVEAS",
        "EXPORTPDF",
        "PLOT",
        "OPTIONS",
    ] {
        assert!(known.contains(&command), "{command} is not registered");
    }
}
