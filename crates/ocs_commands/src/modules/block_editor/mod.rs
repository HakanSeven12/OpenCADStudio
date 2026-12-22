//! Contextual "Block Editor" ribbon tab, shown only while a BEDIT session is
//! open: saving or discarding the block, attribute definitions, and the
//! constraint tools that drive parametric blocks.

use crate::modules::parametric::ParametricModule;
use crate::modules::{CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};

pub mod action;
pub mod action_bar;
pub mod action_set;
pub mod alignment;
pub mod associate;
pub mod construction;
pub mod distance_parameter;
pub mod grip_set;
pub mod lookup_action;
pub mod orientation_parameter;
pub mod parameter_set;
pub mod point_parameter;
pub mod reset;
pub mod single_parameter;
pub mod visibility_parameter;

pub struct BlockEditorModule;

impl CadModule for BlockEditorModule {
    fn id(&self) -> &'static str {
        "block_editor"
    }

    fn title(&self) -> &'static str {
        "Block Editor"
    }

    fn ribbon_groups(&self) -> &[RibbonGroup] {
        static GROUPS: std::sync::OnceLock<Vec<RibbonGroup>> = std::sync::OnceLock::new();
        GROUPS.get_or_init(|| {
            let command = |id: &'static str, label: &'static str, icon: &'static [u8]| {
                RibbonItem::LargeTool(ToolDef {
                    id,
                    label,
                    icon: IconKind::Svg(icon),
                    event: ModuleEvent::Command(id.to_string()),
                })
            };
            let mut groups = vec![RibbonGroup {
                title: "Open and Save",
                tools: vec![
                    command(
                        "BEDIT",
                        "Edit Block",
                        include_bytes!("../../../../../assets/icons/edit_block.svg"),
                    ),
                    RibbonItem::LargeDropdown {
                        id: "BLOCK_SAVE",
                        label: "Save Block",
                        icon: IconKind::Svg(include_bytes!("../../../../../assets/icons/mt_ok.svg")),
                        items: vec![
                            (
                                "BSAVE",
                                "Save Block",
                                IconKind::Svg(include_bytes!("../../../../../assets/icons/mt_ok.svg")),
                            ),
                            (
                                "BSAVEAS",
                                "Save Block As",
                                IconKind::Svg(include_bytes!("../../../../../assets/icons/ui/save.svg")),
                            ),
                            (
                                "BSAVEFILE",
                                "Save Block to File",
                                IconKind::Svg(include_bytes!("../../../../../assets/icons/blocks/insert.svg")),
                            ),
                        ],
                        default: "BSAVE",
                    },
                    command(
                        "BTESTBLOCK",
                        "Test Block",
                        include_bytes!("../../../../../assets/icons/edit_block.svg"),
                    ),
                ],
            }];
            // Parametric blocks are driven by the same constraints and
            // parameters as the Parametric tab.
            groups.extend(ParametricModule.ribbon_groups().iter().cloned());
            // Keep the editor's constraint tools compact without changing the
            // shared Parametric tab.
            for group in &mut groups {
                if group.title == "Geometric" {
                    let mut compact = Vec::new();
                    group.tools.retain(|item| {
                        if let RibbonItem::LargeTool(tool) = item {
                            if tool.id != "AUTOCONSTRAIN" {
                                compact.push(tool.clone());
                                return false;
                            }
                        }
                        true
                    });
                    let columns = compact.chunks(3).map(|column| column.to_vec()).collect();
                    group.tools.insert(1, RibbonItem::ToolGrid { columns });
                }
                if group.title == "Dimensional" {
                    for item in &mut group.tools {
                        *item = match item.clone() {
                            RibbonItem::LargeTool(tool) => RibbonItem::Tool(tool),
                            RibbonItem::LargeDropdown {
                                id,
                                label,
                                icon,
                                items,
                                default,
                            } => RibbonItem::LabeledDropdown {
                                id,
                                label,
                                icon,
                                items,
                                default,
                            },
                            other => other,
                        };
                    }
                }
            }
            groups.push(RibbonGroup {
                title: "Action Parameters",
                tools: vec![
                    command(
                        "PARAMETERS",
                        "Parameters Manager",
                        include_bytes!("../../../../../assets/icons/constrain/parameters.svg"),
                    ),
                    command(
                        "ATTDEF",
                        "Attribute Definition",
                        include_bytes!("../../../../../assets/icons/attdef.svg"),
                    ),
                ],
            });
            if let Some(manage) = groups.iter_mut().find(|group| group.title == "Manage") {
                manage.tools.retain(|item| {
                    !matches!(item,
                    RibbonItem::LargeTool(tool) if tool.id == "PARAMETERS")
                });
                manage.tools.push(command(
                    "BESETTINGS",
                    "Editor Settings",
                    include_bytes!("../../../../../assets/icons/tool_palettes.svg"),
                ));
                manage.tools.push(command(
                    "BGRIPSET",
                    "Parameter Grips",
                    include_bytes!("../../../../../assets/icons/ui/list.svg"),
                ));
                manage.tools.push(command(
                    "BCONSTATUSMODE TOGGLE",
                    "Constraint Status",
                    include_bytes!("../../../../../assets/icons/constrain/fixed.svg"),
                ));
                manage.tools.push(RibbonItem::LargeDropdown {
                    id: "BLOCK_CONSTRUCTION",
                    label: "Construction Geometry",
                    icon: IconKind::Svg(crate::icon_assets::EYE),
                    items: vec![
                        (
                            "BCONSTRUCTION CONVERT",
                            "Convert",
                            IconKind::Svg(crate::icon_assets::EYE),
                        ),
                        (
                            "BCONSTRUCTION REVERT",
                            "Revert",
                            IconKind::Svg(crate::icon_assets::EYE),
                        ),
                        (
                            "BCONSTRUCTION SHOW",
                            "Show All",
                            IconKind::Svg(crate::icon_assets::EYE_ALL),
                        ),
                        (
                            "BCONSTRUCTION HIDE",
                            "Hide All",
                            IconKind::Svg(crate::icon_assets::EYE_OFF),
                        ),
                    ],
                    default: "BCONSTRUCTION CONVERT",
                });
                manage.tools.push(command(
                    "BCYCLEORDER",
                    "Grip Cycle Order",
                    include_bytes!("../../../../../assets/icons/ui/list.svg"),
                ));
                manage.tools.push(command(
                    "BACTIONSET",
                    "Action Selection",
                    include_bytes!("../../../../../assets/icons/blocks/select_objects.svg"),
                ));
                manage.tools.push(command(
                    "BASSOCIATE",
                    "Associate Action",
                    include_bytes!("../../../../../assets/icons/blocks/select_objects.svg"),
                ));
                manage.tools.insert(
                    0,
                    command(
                        "BAUTHORPALETTE",
                        "Authoring Palettes",
                        crate::icon_assets::AUTHORING_PALETTES,
                    ),
                );
            }
            groups.push(RibbonGroup {
                title: "Visibility",
                tools: vec![
                    RibbonItem::LargeTool(ToolDef {
                        id: "BVSTATE_MANAGER",
                        label: "Visibility States",
                        icon: IconKind::Svg(include_bytes!("../../../../../assets/icons/ui/list.svg")),
                        event: ModuleEvent::Command("BVSTATE DIALOG".into()),
                    }),
                    RibbonItem::Tool(ToolDef {
                        id: "BVMODE_TOGGLE",
                        label: "Visibility Mode",
                        icon: IconKind::Svg(crate::icon_assets::EYE_ALL),
                        event: ModuleEvent::Command("BVMODE TOGGLE".into()),
                    }),
                    RibbonItem::Tool(ToolDef {
                        id: "BVSHOW",
                        label: "Make Visible",
                        icon: IconKind::Svg(crate::icon_assets::EYE),
                        event: ModuleEvent::Command("BVSHOW".into()),
                    }),
                    RibbonItem::Tool(ToolDef {
                        id: "BVHIDE",
                        label: "Make Invisible",
                        icon: IconKind::Svg(crate::icon_assets::EYE_OFF),
                        event: ModuleEvent::Command("BVHIDE".into()),
                    }),
                ],
            });
            groups.push(RibbonGroup {
                title: "Close",
                tools: vec![command(
                    "BCLOSE",
                    "Close Block Editor",
                    include_bytes!("../../../../../assets/icons/mt_ok.svg"),
                )],
            });
            groups
        })
    }
}

/// The alignment command for the first alignment grip of `insert`, as the
/// alignment benchmark drives it.
#[doc(hidden)]
pub fn bench_start_alignment_command(
    scene: &crate::scene::Scene,
    insert: document::Handle,
) -> Option<Box<dyn crate::command::CadCommand>> {
    let alignment = scene.alignment_grips(insert).into_iter().next()?;
    let targets =
        crate::scene::block_alignment::Targets::from_scene(scene, insert, alignment.plane);
    let cached_wires =
        scene.wires_for_entities(&[document::EntityType::Insert(alignment.reference.clone())]);
    Some(Box::new(alignment::AlignmentCommand::with_cached_wires(
        1,
        alignment,
        targets,
        cached_wires,
    )))
}
