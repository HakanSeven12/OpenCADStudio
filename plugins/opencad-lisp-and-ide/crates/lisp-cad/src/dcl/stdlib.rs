//! Built-in standard `base.dcl` prototype definitions so `.dcl` files translate
//! cleanly even without a local `base.dcl` file on disk.

use super::parser::{DclTile, DclValue};

fn attr_s(k: &str, v: &str) -> (String, DclValue) {
    (k.to_string(), DclValue::Str(v.to_string()))
}

fn attr_b(k: &str, v: bool) -> (String, DclValue) {
    (k.to_string(), DclValue::Bool(v))
}

fn leaf(base: &str, attrs: Vec<(String, DclValue)>) -> DclTile {
    DclTile {
        name: None,
        base: base.to_string(),
        attrs,
        children: Vec::new(),
        line: 0,
    }
}

fn def(
    name: &str,
    base: &str,
    attrs: Vec<(String, DclValue)>,
    children: Vec<DclTile>,
) -> DclTile {
    DclTile {
        name: Some(name.to_string()),
        base: base.to_string(),
        attrs,
        children,
        line: 0,
    }
}

/// Returns the standard built-in DCL prototype definitions.
pub fn builtin_prototypes() -> Vec<DclTile> {
    vec![
        def("default_button", "button", vec![attr_b("is_default", true)], vec![]),
        def("retirement_button", "button", vec![], vec![]),
        def(
            "ok_button",
            "retirement_button",
            vec![attr_s("key", "accept"), attr_s("label", "OK"), attr_b("is_default", true)],
            vec![],
        ),
        def(
            "cancel_button",
            "retirement_button",
            vec![attr_s("key", "cancel"), attr_s("label", "Cancel"), attr_b("is_cancel", true)],
            vec![],
        ),
        def(
            "help_button",
            "button",
            vec![attr_s("key", "help"), attr_s("label", "&Help")],
            vec![],
        ),
        def(
            "info_button",
            "button",
            vec![attr_s("key", "info"), attr_s("label", "&Info...")],
            vec![],
        ),
        def("errtile", "text", vec![attr_s("key", "error"), attr_s("value", "")], vec![]),
        def("spacer_0", "spacer", vec![], vec![]),
        def("spacer_1", "spacer", vec![], vec![]),
        def("text_part", "text", vec![], vec![]),
        def("paragraph", "column", vec![], vec![]),
        def("concatenation", "row", vec![], vec![]),
        def(
            "ok_only",
            "column",
            vec![],
            vec![leaf("ok_button", vec![])],
        ),
        def(
            "ok_cancel",
            "row",
            vec![attr_s("alignment", "centered")],
            vec![leaf("ok_button", vec![]), leaf("cancel_button", vec![])],
        ),
        def(
            "ok_cancel_help",
            "row",
            vec![attr_s("alignment", "centered")],
            vec![
                leaf("ok_button", vec![]),
                leaf("cancel_button", vec![]),
                leaf("help_button", vec![]),
            ],
        ),
        def(
            "ok_cancel_help_errtile",
            "column",
            vec![],
            vec![leaf("ok_cancel_help", vec![]), leaf("errtile", vec![])],
        ),
        def(
            "ok_cancel_help_info",
            "row",
            vec![attr_s("alignment", "centered")],
            vec![
                leaf("ok_button", vec![]),
                leaf("cancel_button", vec![]),
                leaf("help_button", vec![]),
                leaf("info_button", vec![]),
            ],
        ),
        def(
            "ok_cancel_err",
            "column",
            vec![],
            vec![leaf("ok_cancel", vec![]), leaf("errtile", vec![])],
        ),
    ]
}
