//! Contextual "Image" ribbon tab, shown while only raster images are
//! selected: brightness, contrast and fade, the clipping boundary, showing
//! the image and its transparent pixels, and the frame. Every tool runs
//! `_IMAGETAB <action>`, which the app applies to the selected images. The
//! Adjust panel draws its sliders from the selection (`ui::ribbon::image_tab`).

use crate::modules::{CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};

pub struct ImageTabModule;

/// The tab's module id.
pub const ID: &str = "image_tab";

/// What every tool of the tab starts with.
pub const VERB: &str = "_IMAGETAB";

const CLIP: &[u8] = include_bytes!("../../../../../assets/icons/xclip.svg");
const UNCLIP: &[u8] = include_bytes!("../../../../../assets/icons/xclip_remove.svg");
const FRAMES: &[u8] = include_bytes!("../../../../../assets/icons/underlay_frames.svg");

fn tool(id: &'static str, label: &'static str, icon: &'static [u8]) -> ToolDef {
    ToolDef {
        id,
        label,
        icon: IconKind::Svg(icon),
        event: ModuleEvent::Command(id.to_string()),
    }
}

impl CadModule for ImageTabModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> &'static str {
        "Image"
    }

    fn ribbon_groups(&self) -> &[RibbonGroup] {
        static GROUPS: std::sync::OnceLock<Vec<RibbonGroup>> = std::sync::OnceLock::new();
        GROUPS.get_or_init(|| {
            let small = |id, label, icon| RibbonItem::LabeledTool(tool(id, label, icon));
            let large = |id, label, icon| RibbonItem::LargeTool(tool(id, label, icon));
            vec![
                // Brightness, contrast and fade sliders follow the button.
                RibbonGroup {
                    title: "Adjust",
                    tools: vec![large(
                        "_IMAGETAB RESET",
                        "Reset",
                        include_bytes!("../../../../../assets/icons/xadjust.svg"),
                    )],
                },
                RibbonGroup {
                    title: "Clipping",
                    tools: vec![
                        large("_IMAGETAB CLIP", "Create Clipping\nBoundary", CLIP),
                        large("_IMAGETAB OUTLINE", "Clip to\nPhoto", CLIP),
                        large("_IMAGETAB UNCLIP", "Remove\nClipping", UNCLIP),
                        small("_IMAGETAB CLIPSHOW", "Show clipped", CLIP),
                        small(
                            "_IMAGETAB INVERT",
                            "Clip inverted",
                            include_bytes!("../../../../../assets/icons/select_invert.svg"),
                        ),
                    ],
                },
                RibbonGroup {
                    title: "Options",
                    tools: vec![
                        small(
                            "_IMAGETAB SHOW",
                            "Show image",
                            include_bytes!("../../../../../assets/icons/ui/eye.svg"),
                        ),
                        small(
                            "_IMAGETAB TRANSPARENCY",
                            "Transparency",
                            include_bytes!("../../../../../assets/icons/attributes/transparency.svg"),
                        ),
                        // IMAGEFRAME: the drawing-wide frame of every image.
                        RibbonItem::LabeledDropdown {
                            id: "IMAGEFRAME_DROPDOWN",
                            // An empty label shows the chosen item's.
                            label: "",
                            icon: IconKind::Svg(FRAMES),
                            items: vec![
                                ("_IMAGETAB FRAME 0", "Hide frames", IconKind::Svg(FRAMES)),
                                (
                                    "_IMAGETAB FRAME 1",
                                    "Display and plot frames",
                                    IconKind::Svg(FRAMES),
                                ),
                                (
                                    "_IMAGETAB FRAME 2",
                                    "Display but don't plot frames",
                                    IconKind::Svg(FRAMES),
                                ),
                            ],
                            default: "_IMAGETAB FRAME 1",
                        },
                        RibbonItem::LargeTool(ToolDef {
                            id: "EXTERNALREFERENCES",
                            label: "External\nReferences",
                            // The palette's own icon, as on its side panel button
                            // and the other contextual tabs; Attach keeps its own.
                            icon: IconKind::Svg(include_bytes!(
                                "../../../../../assets/icons/ui/folder_open.svg"
                            )),
                            event: ModuleEvent::Command("EXTERNALREFERENCES".to_string()),
                        }),
                    ],
                },
            ]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_of_the_tab_runs_its_own_action() {
        let groups = ImageTabModule.ribbon_groups();
        let titles: Vec<_> = groups.iter().map(|g| g.title).collect();
        assert_eq!(titles, ["Adjust", "Clipping", "Options"]);
        for group in groups {
            for item in &group.tools {
                let id = match item {
                    RibbonItem::LargeTool(t) | RibbonItem::LabeledTool(t) => t.id,
                    RibbonItem::LabeledDropdown { items, .. } => {
                        assert!(items.iter().all(|(cmd, _, _)| cmd.starts_with(VERB)));
                        continue;
                    }
                    _ => continue,
                };
                assert!(
                    id.starts_with(VERB) || id == "EXTERNALREFERENCES",
                    "{id}"
                );
            }
        }
    }
}
