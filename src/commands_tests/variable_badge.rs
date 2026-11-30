//! The `VAR` badge for variables the application's tables register with
//! the command registry (`modules::registry::VariableNames`).

use crate::modules::registry::{command_icon, is_system_variable};

#[test]
fn table_variables_resolve_the_var_badge() {
    let badge = command_icon("SETVAR").expect("SETVAR has the VAR badge");
    for sysvar in ["PICKBOX", "TILEMODE", "QUAD", "QUADWIDTH", "QUADCOMMANDLAUNCH"] {
        assert!(is_system_variable(sysvar), "{sysvar} must be a registered system variable");
        let icon = command_icon(sysvar).expect("an icon");
        assert_eq!(
            (icon.as_ptr(), icon.len()),
            (badge.as_ptr(), badge.len()),
            "system variable {sysvar} should resolve to the VAR badge"
        );
    }
}
