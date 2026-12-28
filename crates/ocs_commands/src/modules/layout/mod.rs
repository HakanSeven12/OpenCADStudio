// Layout module — paper space tools (layouts, viewports, spaces, drawing
// views, plot). Its ribbon tab, `rtLayout` in the customization file, is
// contextual: it shows while a layout is current, and leaves when the drawing
// goes back to Model.

pub mod alignspace;
pub mod mview;
pub mod mvsetup;
pub mod plan_sheets;
pub mod vplayer;

use crate::modules::{IconKind, ModuleEvent, ToolDef};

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
