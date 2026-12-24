//! Contextual "Hatch" ribbon tab, shown while a hatch is made or edited: the
//! boundary method, the kind of fill, properties, options, the floating
//! Hatch panel's switch, OK and Cancel. Every tool runs `_HATCHTAB <action>`,
//! which the app hands to the running command. The Pattern, Colors,
//! Properties and Options panels draw their lists and number boxes from the command itself
//! (`ui::ribbon::hatch_tab`).

use crate::modules::{CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};

pub struct HatchEditorModule;

/// The tab's module id.
pub const ID: &str = "hatch_editor";

/// What every tool of the tab starts with.
pub const VERB: &str = "_HATCHTAB";

fn tool(id: &'static str, label: &'static str, icon: &'static [u8]) -> ToolDef {
    ToolDef {
        id,
        label,
        icon: IconKind::Svg(icon),
        event: ModuleEvent::Command(id.to_string()),
    }
}

impl CadModule for HatchEditorModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> &'static str {
        "Hatch"
    }

    fn ribbon_groups(&self) -> &[RibbonGroup] {
        static GROUPS: std::sync::OnceLock<Vec<RibbonGroup>> = std::sync::OnceLock::new();
        GROUPS.get_or_init(|| {
            let small = |id, label, icon| RibbonItem::LabeledTool(tool(id, label, icon));
            let large = |id, label, icon| RibbonItem::LargeTool(tool(id, label, icon));
            vec![
                RibbonGroup {
                    title: "Boundaries",
                    tools: vec![
                        large(
                            "_HATCHTAB METHOD 0",
                            "Pick\nPoints",
                            include_bytes!("../../../../../assets/icons/ui/pick_point.svg"),
                        ),
                        small(
                            "_HATCHTAB METHOD 1",
                            "Select",
                            include_bytes!("../../../../../assets/icons/group_select.svg"),
                        ),
                        small(
                            "_HATCHTAB METHOD 2",
                            "Draw",
                            include_bytes!("../../../../../assets/icons/boundary.svg"),
                        ),
                        small(
                            "_HATCHTAB REMOVE",
                            "Remove",
                            include_bytes!("../../../../../assets/icons/xclip_remove.svg"),
                        ),
                    ],
                },
                // The gallery of patterns or gradients, drawn by the ribbon.
                RibbonGroup {
                    title: "Pattern",
                    tools: vec![],
                },
                // The hatch's colour and its background, or a gradient's two
                // colours, drawn by the ribbon.
                RibbonGroup {
                    title: "Colors",
                    tools: vec![],
                },
                // The kind of fill, layer, transparency, angle, scale or
                // spacing and origin follow the buttons.
                RibbonGroup {
                    title: "Properties",
                    tools: vec![
                        small(
                            "_HATCHTAB ANNOTATIVE",
                            "Annotative",
                            include_bytes!("../../../../../assets/icons/ui/annotative.svg"),
                        ),
                        small(
                            "_HATCHTAB DOUBLE",
                            "Double",
                            include_bytes!("../../../../../assets/icons/hatch/hatch_double.svg"),
                        ),
                    ],
                },
                // The islands, the draw order and the gap follow the buttons.
                RibbonGroup {
                    title: "Options",
                    tools: vec![
                        small(
                            "_HATCHTAB ASSOCIATIVE",
                            "Associative",
                            include_bytes!("../../../../../assets/icons/surface/associativity.svg"),
                        ),
                        small(
                            "_HATCHTAB SEPARATE",
                            "Separate",
                            include_bytes!("../../../../../assets/icons/modify_hatchedit.svg"),
                        ),
                        small(
                            "_HATCHTAB KEEP",
                            "Keep Boundaries",
                            include_bytes!("../../../../../assets/icons/hatch/hatch_boundary.svg"),
                        ),
                    ],
                },
                RibbonGroup {
                    title: "View",
                    tools: vec![large(
                        "_HATCHTAB PANEL",
                        "Hatch\nPanel",
                        include_bytes!("../../../../../assets/icons/hatch_panel.svg"),
                    )],
                },
                RibbonGroup {
                    title: "Close",
                    tools: vec![
                        large(
                            "_HATCHTAB OK",
                            "OK",
                            include_bytes!("../../../../../assets/icons/mt_ok.svg"),
                        ),
                        large(
                            "_HATCHTAB CANCEL",
                            "Cancel",
                            include_bytes!("../../../../../assets/icons/mt_cancel.svg"),
                        ),
                    ],
                },
            ]
        })
    }
}
