//! Contextual "Table Cell" ribbon tab, shown only while table cells are
//! picked: rows, columns, merging, cell styles and formats, inserts and
//! linked data. The same tools sit on the floating Table Cell panel, which
//! the arrow in the title bar of the tab's Cell Styles panel shows or hides.

use crate::modules::{IconKind, ModuleEvent, ToolDef};

/// The nine cell alignments, top row first, left to right.
pub fn table_cell_alignments() -> Vec<ToolDef> {
    macro_rules! align {
        ($code:literal, $label:literal, $icon:literal) => {
            cell_tool(
                concat!("_TCELLALIGN ", $code),
                $label,
                include_bytes!(concat!("../../../../../assets/icons/table_align_", $icon, ".svg")),
            )
        };
    }
    vec![
        align!("TL", "Top\nLeft", "tl"),
        align!("TC", "Top\nCenter", "tc"),
        align!("TR", "Top\nRight", "tr"),
        align!("ML", "Middle\nLeft", "ml"),
        align!("MC", "Middle\nCenter", "mc"),
        align!("MR", "Middle\nRight", "mr"),
        align!("BL", "Bottom\nLeft", "bl"),
        align!("BC", "Bottom\nCenter", "bc"),
        align!("BR", "Bottom\nRight", "br"),
    ]
}

fn cell_tool(id: &'static str, label: &'static str, icon: &'static [u8]) -> ToolDef {
    ToolDef {
        id,
        label,
        icon: IconKind::Svg(icon),
        event: ModuleEvent::Command(id.to_string()),
    }
}
