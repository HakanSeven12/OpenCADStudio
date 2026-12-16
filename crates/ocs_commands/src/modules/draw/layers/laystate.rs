use crate::modules::{IconKind, ModuleEvent, ToolDef};

pub fn tool() -> ToolDef {
    ToolDef {
        id: "LAYERSTATE",
        label: "Layer States",
        icon: IconKind::Svg(include_bytes!(
            "../../../../../../assets/icons/layers/laystate.svg"
        )),
        // Opens the Layer State Manager; the ribbon drops the highlight once
        // the command has run.
        event: ModuleEvent::Command("LAYERSTATE".to_string()),
    }
}
