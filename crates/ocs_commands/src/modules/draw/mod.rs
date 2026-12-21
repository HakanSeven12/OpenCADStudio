// Draw module — Draw, Modify, Annotation and Layer tools.

pub mod changelog;
pub mod clipboard;
pub mod defaults;
pub mod donate;
pub mod draw;
pub mod fence;
pub mod groups;
pub mod inquiry;
pub mod layers;
pub mod modify;
pub mod properties;
pub mod report;
pub mod select;
pub mod units;

#[cfg(test)]
mod length_readout_tests;
#[cfg(test)]
mod prompt_units_tests;

use crate::modules::{CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};

pub struct DrawModule;

impl CadModule for DrawModule {
    fn id(&self) -> &'static str {
        "draw"
    }
    fn title(&self) -> &'static str {
        "Draw"
    }

    fn ribbon_groups(&self) -> &[RibbonGroup] {
        use crate::modules::annotate::{leader_cmd, linear_dim, mleader_cmd, mtext, text};
        use crate::modules::insert::{attedit, create_block, edit_block, insert_block};
        use clipboard::{copy_clip, cut, paste};
        use draw::{arc, circle, ellipse, hatch, line, polyline, shapes};
        use groups::{group, ungroup};
        use inquiry::{area, dist, measuregeom};
        use layers::{
            layfrz, layiso, laylck, layoff, laystate, layon, laythw, layulk, layuniso, laywalk,
            make_current, match_layer, panel,
        };
        use modify::{
            array, copy, delete, explode, fillet, mirror, offset, rotate, scale, stretch,
            translate, trim,
        };
        use properties::match_prop;

        static GROUPS: std::sync::OnceLock<Vec<RibbonGroup>> = std::sync::OnceLock::new();
        GROUPS.get_or_init(|| {
            vec![
                RibbonGroup {
                    title: "Draw",
                    tools: vec![
                        RibbonItem::LargeTool(line::tool()),
                        RibbonItem::LargeTool(polyline::tool()),
                        RibbonItem::LargeDropdown {
                            id: circle::DROPDOWN_ID,
                            label: "Circle",
                            icon: circle::ICON,
                            items: circle::DROPDOWN_ITEMS.to_vec(),
                            default: "CIRCLE",
                        },
                        RibbonItem::LargeDropdown {
                            id: arc::DROPDOWN_ID,
                            label: "Arc",
                            icon: arc::ICON,
                            items: arc::DROPDOWN_ITEMS.to_vec(),
                            default: "ARC_3P",
                        },
                        RibbonItem::Dropdown {
                            id: shapes::DROPDOWN_ID,
                            icon: shapes::ICON,
                            items: shapes::DROPDOWN_ITEMS.to_vec(),
                            default: "RECT",
                        },
                        RibbonItem::Dropdown {
                            id: ellipse::DROPDOWN_ID,
                            icon: ellipse::ICON,
                            items: ellipse::DROPDOWN_ITEMS.to_vec(),
                            default: "ELLIPSE_CENTER",
                        },
                        RibbonItem::Dropdown {
                            id: hatch::DROPDOWN_ID,
                            icon: hatch::ICON,
                            items: hatch::DROPDOWN_ITEMS.to_vec(),
                            default: "HATCH",
                        },
                    ],
                },
                RibbonGroup {
                    title: "Modify",
                    tools: vec![
                        translate::tool().into(),
                        copy::tool().into(),
                        stretch::tool().into(),
                        rotate::tool().into(),
                        mirror::tool().into(),
                        scale::tool().into(),
                        RibbonItem::Dropdown {
                            id: trim::DROPDOWN_ID,
                            icon: trim::ICON,
                            items: trim::DROPDOWN_ITEMS.to_vec(),
                            default: "TRIM",
                        },
                        RibbonItem::Dropdown {
                            id: fillet::DROPDOWN_ID,
                            icon: fillet::ICON,
                            items: fillet::DROPDOWN_ITEMS.to_vec(),
                            default: "FILLET",
                        },
                        RibbonItem::Dropdown {
                            id: array::DROPDOWN_ID,
                            icon: array::ICON,
                            items: array::DROPDOWN_ITEMS.to_vec(),
                            default: "ARRAYRECT",
                        },
                        delete::tool().into(),
                        explode::tool().into(),
                        offset::tool().into(),
                    ],
                },
                RibbonGroup {
                    title: "Annotation",
                    tools: vec![
                        RibbonItem::LargeDropdown {
                            id: "ANNOTATION_TEXT",
                            label: "Text",
                            icon: mtext::ICON,
                            items: vec![
                                (mtext::tool().id, mtext::tool().label, mtext::tool().icon),
                                (text::tool().id, text::tool().label, text::tool().icon),
                                // The style managers, at the foot of each
                                // list (#5216).
                                (
                                    "STYLE",
                                    "Text Style",
                                    IconKind::Svg(include_bytes!(
                                        "../../../../../assets/icons/text_style.svg"
                                    )),
                                ),
                            ],
                            default: "MTEXT",
                        },
                        RibbonItem::LargeDropdown {
                            id: "ANNOTATION_DIMENSIONS",
                            label: "Dimensions",
                            icon: linear_dim::ICON,
                            items: {
                                let mut items = crate::modules::annotate::dimension_menu_items();
                                items.push((
                                    "DIMSTYLE",
                                    "Dimension Style",
                                    IconKind::Svg(include_bytes!(
                                        "../../../../../assets/icons/dim_style.svg"
                                    )),
                                ));
                                items
                            },
                            default: "DIMLINEAR",
                        },
                        RibbonItem::LargeDropdown {
                            id: "ANNOTATION_LEADER",
                            label: "Leader",
                            icon: leader_cmd::ICON,
                            items: vec![
                                (
                                    leader_cmd::tool().id,
                                    leader_cmd::tool().label,
                                    leader_cmd::tool().icon,
                                ),
                                (
                                    mleader_cmd::tool().id,
                                    mleader_cmd::tool().label,
                                    mleader_cmd::tool().icon,
                                ),
                                (
                                    "MLEADERSTYLE",
                                    "Multileader Style",
                                    IconKind::Svg(include_bytes!(
                                        "../../../../../assets/icons/mleader.svg"
                                    )),
                                ),
                            ],
                            default: "LEADER",
                        },
                    ],
                },
                RibbonGroup {
                    title: "Layers",
                    tools: vec![
                        RibbonItem::LargeTool(panel::tool()),
                        RibbonItem::LayerComboGroup {
                            // Columns in groups the ribbon divides with a
                            // line: visibility | isolate | current | the rest.
                            row2: vec![
                                layoff::tool(),
                                layfrz::tool(),
                                laylck::tool(),
                                layiso::tool(),
                                make_current::tool(),
                                match_layer::tool(),
                                laywalk::tool(),
                            ],
                            row3: vec![
                                layon::tool(),
                                laythw::tool(),
                                layulk::tool(),
                                layuniso::tool(),
                                match_layer::laycur_tool(),
                                match_layer::copy_to_layer_tool(),
                                laystate::tool(),
                            ],
                        },
                    ],
                },
                RibbonGroup {
                    title: "Block",
                    // Slide-out: Define / Manage / Synchronize Attributes and
                    // Set Base Point.
                    tools: vec![
                        insert_block::gallery(),
                        RibbonItem::Tool(create_block::tool()),
                        RibbonItem::Tool(edit_block::tool()),
                        RibbonItem::Tool(attedit::tool()),
                    ],
                },
                RibbonGroup {
                    title: "Properties",
                    tools: vec![RibbonItem::PropertiesGroup {
                        match_prop: match_prop::tool(),
                    }],
                },
                RibbonGroup {
                    title: "Groups",
                    tools: vec![
                        RibbonItem::LargeTool(group::tool()),
                        RibbonItem::Tool(ungroup::tool()),
                        RibbonItem::Tool(groups::edit_tool()),
                        RibbonItem::Tool(groups::selection_tool()),
                        RibbonItem::Tool(groups::selection_sets_tool()),
                    ],
                },
                RibbonGroup {
                    title: "Clipboard",
                    tools: vec![
                        RibbonItem::LargeDropdown {
                            id: "PASTE_MENU",
                            label: "Paste",
                            icon: paste::ICON,
                            items: paste::MENU_ITEMS.to_vec(),
                            default: "PASTECLIP",
                        },
                        copy_clip::tool().into(),
                        cut::tool().into(),
                    ],
                },
                RibbonGroup {
                    title: "Measure",
                    tools: vec![RibbonItem::LargeDropdown {
                        id: "MEASURE_MENU",
                        label: "Measure",
                        icon: dist::ICON,
                        items: vec![
                            // Quick measure: live readouts as the cursor moves (#5360).
                            ("MEASUREGEOM;Q", "Quick", measuregeom::QUICK_ICON),
                            ("DIST", "Distance", dist::ICON),
                            ("MEASURERADIUS", "Radius", measuregeom::RADIUS_ICON),
                            ("MEASUREANGLE", "Angle", measuregeom::ANGLE_ICON),
                            ("AREA", "Area", area::ICON),
                            ("MEASUREGEOM;V", "Volume", measuregeom::VOLUME_ICON),
                        ],
                        default: "DIST",
                    }],
                },
                RibbonGroup {
                    title: "Close",
                    tools: vec![RibbonItem::LargeTool(ToolDef {
                        id: "BCLOSETESTBLOCK",
                        label: "Close Test Block",
                        icon: IconKind::Svg(include_bytes!("../../../../../assets/icons/mt_ok.svg")),
                        event: ModuleEvent::Command("BCLOSETESTBLOCK".into()),
                    })],
                },
                // Support group lives on the Start tab now (see view.rs:
                // start_page_view). Removed from the Draw ribbon to declutter.
            ]
        })
    }
}
