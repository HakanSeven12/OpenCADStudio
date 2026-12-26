// Layout module — paper space tools (layouts, viewports, spaces, drawing
// views, plot). Its ribbon tab is contextual: it shows while a layout is
// current, and leaves when the drawing goes back to Model.

pub mod alignspace;
pub mod mview;
pub mod mvsetup;
pub mod plan_sheets;
pub mod vplayer;

use crate::modules::{CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};

/// The tab's module id.
pub const ID: &str = "layout";

/// What the tab's own tools start with; the others run a plain command.
pub const VERB: &str = "_LAYOUTTAB";

/// Paper-space context tools, as a flat list for the right-edge side toolbar
/// (at hand with the Layout tab closed or behind another one).
pub fn paper_space_tools() -> Vec<ToolDef> {
    vec![
        mview::tool(),
        ToolDef {
            id: "PAGESETUP",
            label: "Page Setup",
            icon: IconKind::Svg(include_bytes!("../../../../../assets/icons/pagesetup.svg")),
            event: ModuleEvent::Command("PAGESETUP".to_string()),
        },
        ToolDef {
            id: "PRINTALL",
            label: "Print All",
            icon: IconKind::Svg(include_bytes!("../../../../../assets/icons/plot.svg")),
            event: ModuleEvent::Command("PRINTALL".to_string()),
        },
    ]
}

pub struct LayoutModule;

macro_rules! icon {
    ($name:literal) => {
        IconKind::Svg(include_bytes!(concat!(
            "../../../../../assets/icons/",
            $name,
            ".svg"
        )))
    };
}

fn tool(id: &'static str, label: &'static str, icon: IconKind) -> ToolDef {
    ToolDef {
        id,
        label,
        icon,
        event: ModuleEvent::Command(id.to_string()),
    }
}

impl CadModule for LayoutModule {
    fn id(&self) -> &'static str {
        ID
    }
    fn title(&self) -> &'static str {
        "Layout"
    }

    fn ribbon_groups(&self) -> &[RibbonGroup] {
        static GROUPS: std::sync::OnceLock<Vec<RibbonGroup>> = std::sync::OnceLock::new();
        GROUPS.get_or_init(|| {
            let small = |id, label, icon| RibbonItem::LabeledTool(tool(id, label, icon));
            let large = |id, label, icon| RibbonItem::LargeTool(tool(id, label, icon));
            vec![
                RibbonGroup {
                    title: "Layout",
                    tools: vec![
                        RibbonItem::LargeDropdown {
                            id: "LAYOUT_NEW_DROPDOWN",
                            label: "New Layout",
                            icon: icon!("layout_tabs"),
                            items: vec![
                                ("LAYOUT N", "New Layout", icon!("layout_tabs")),
                                (
                                    "LAYOUT T",
                                    "Layout from Template...",
                                    icon!("ui/folder_open"),
                                ),
                            ],
                            default: "LAYOUT N",
                        },
                        large("PAGESETUP", "Page Setup", icon!("pagesetup")),
                        large("LAYOUTMANAGER", "Layout Manager", icon!("ui/list")),
                    ],
                },
                RibbonGroup {
                    title: "Viewport",
                    tools: vec![
                        RibbonItem::LargeDropdown {
                            id: "LAYOUT_VIEWPORT_DROPDOWN",
                            label: "Viewport",
                            icon: icon!("viewport"),
                            items: vec![
                                ("MVIEW", "Rectangular", icon!("viewport")),
                                (
                                    "_LAYOUTTAB VIEWPORT POLYGONAL",
                                    "Polygonal",
                                    icon!("polyline"),
                                ),
                                (
                                    "_LAYOUTTAB VIEWPORT OBJECT",
                                    "Object",
                                    icon!("ui/pick_point"),
                                ),
                                ("_LAYOUTTAB VIEWPORT FIT", "Fit", icon!("zoom_ext")),
                                (
                                    "_LAYOUTTAB VIEWPORT INSERT",
                                    "Insert view",
                                    icon!("vports_named"),
                                ),
                            ],
                            default: "MVIEW",
                        },
                        small("VPCLIP", "Clip", icon!("xclip")),
                        small("_LAYOUTTAB LOCK", "Lock", icon!("ui/lock")),
                        small("_LAYOUTTAB MAXIMIZE", "Maximize", icon!("ui/resize")),
                        small("ALIGNSPACE", "Align", icon!("modify_align")),
                        small("VPSYNC", "Synchronize", icon!("sync")),
                        small("VIEWTEMPLATE", "View Templates", icon!("view_templates")),
                    ],
                },
                RibbonGroup {
                    title: "Space",
                    tools: vec![
                        small("MSPACE", "Model Space", icon!("box3d")),
                        small("PSPACE", "Paper Space", icon!("ui/doc")),
                        small("CHSPACE", "Change Space", icon!("ui/swap")),
                    ],
                },
                RibbonGroup {
                    title: "Drawing Views",
                    tools: vec![
                        large("VIEWBASE", "Base View", icon!("model/viewbase")),
                        small("VIEWPROJ", "Projected", icon!("model/viewproj")),
                        small("VIEWSECTION", "Section View", icon!("model/viewsection")),
                        small("VIEWDETAIL", "Detail View", icon!("model/viewdetail")),
                    ],
                },
                RibbonGroup {
                    title: "Plot",
                    tools: vec![
                        large("PLOT", "Plot", icon!("plot")),
                        large("PRINTALL", "Print All", icon!("plot")),
                    ],
                },
            ]
        })
    }
}
