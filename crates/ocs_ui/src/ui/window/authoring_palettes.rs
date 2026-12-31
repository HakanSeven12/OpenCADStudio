//! The Block Editor's authoring catalogs, using the shared dock chrome.

use crate::ui::message::Message;
use crate::modules::{IconKind, ToolDef};
use crate::ui::dock::{self, Chrome, PanelId};
use crate::ui::icons;
use crate::ui::kit;
use crate::ui::style::kit_metrics as km;
use iced::widget::{Space, button, column, container, row, stack, text};
use iced::{Element, Fill};
use crate::ui::ribbon::RibbonMsg;
use crate::ui::messages::BlockWindowsMsg;

/// Size of a tool's icon in the catalog, and the height of its row.
const TOOL_ICON: f32 = 24.0;
const TOOL_ROW_H: f32 = 32.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Parameters,
    Actions,
    ParameterSets,
    Constraints,
}

impl Tab {
    pub const ALL: [Self; 4] = [
        Self::Parameters,
        Self::Actions,
        Self::ParameterSets,
        Self::Constraints,
    ];

    fn label(self) -> std::borrow::Cow<'static, str> {
        match self {
            Self::Parameters => crate::t!("Parameters"),
            Self::Actions => crate::t!("Actions"),
            Self::ParameterSets => crate::t!("Parameter Sets"),
            Self::Constraints => crate::t!("Constraints"),
        }
    }

    pub fn widget_id(self) -> &'static str {
        match self {
            Self::Parameters => "authoring-palette-parameters",
            Self::Actions => "authoring-palette-actions",
            Self::ParameterSets => "authoring-palette-parameter-sets",
            Self::Constraints => "authoring-palette-constraints",
        }
    }
}

const PARAMETERS: &[(&str, &[u8])] = &[
    ("Point", include_bytes!("../../../../../assets/icons/point.svg")),
    (
        "Linear",
        include_bytes!("../../../../../assets/icons/dim_linear.svg"),
    ),
    (
        "Polar",
        include_bytes!("../../../../../assets/icons/array_polar.svg"),
    ),
    ("XY", include_bytes!("../../../../../assets/icons/move.svg")),
    (
        "Rotation",
        include_bytes!("../../../../../assets/icons/rotate.svg"),
    ),
    (
        "Alignment",
        include_bytes!("../../../../../assets/icons/modify_align.svg"),
    ),
    ("Flip", include_bytes!("../../../../../assets/icons/mirror.svg")),
    ("Visibility", crate::ui::icons::EYE),
    (
        "Lookup",
        include_bytes!("../../../../../assets/icons/data_extract.svg"),
    ),
    (
        "Basepoint",
        include_bytes!("../../../../../assets/icons/base_point.svg"),
    ),
];

const ACTIONS: &[(&str, &[u8])] = &[
    ("Move", include_bytes!("../../../../../assets/icons/move.svg")),
    ("Scale", include_bytes!("../../../../../assets/icons/scale.svg")),
    (
        "Stretch",
        include_bytes!("../../../../../assets/icons/stretch.svg"),
    ),
    (
        "Polar Stretch",
        include_bytes!("../../../../../assets/icons/array_polar.svg"),
    ),
    ("Rotate", include_bytes!("../../../../../assets/icons/rotate.svg")),
    ("Flip", include_bytes!("../../../../../assets/icons/mirror.svg")),
    (
        "Array",
        include_bytes!("../../../../../assets/icons/array_rect.svg"),
    ),
    (
        "Lookup",
        include_bytes!("../../../../../assets/icons/data_extract.svg"),
    ),
    (
        "Block Properties Table",
        include_bytes!("../../../../../assets/icons/table.svg"),
    ),
];

const PARAMETER_SETS: &[(&str, &[u8])] = &[
    (
        "Point Move",
        include_bytes!("../../../../../assets/icons/point.svg"),
    ),
    (
        "Linear Move",
        include_bytes!("../../../../../assets/icons/dim_linear.svg"),
    ),
    (
        "Linear Stretch",
        include_bytes!("../../../../../assets/icons/dim_linear.svg"),
    ),
    (
        "Linear Array",
        include_bytes!("../../../../../assets/icons/dim_linear.svg"),
    ),
    (
        "Linear Move Pair",
        include_bytes!("../../../../../assets/icons/dim_linear.svg"),
    ),
    (
        "Linear Stretch Pair",
        include_bytes!("../../../../../assets/icons/dim_linear.svg"),
    ),
    (
        "Polar Move",
        include_bytes!("../../../../../assets/icons/array_polar.svg"),
    ),
    (
        "Polar Stretch",
        include_bytes!("../../../../../assets/icons/array_polar.svg"),
    ),
    (
        "Polar Array",
        include_bytes!("../../../../../assets/icons/array_polar.svg"),
    ),
    (
        "Polar Move Pair",
        include_bytes!("../../../../../assets/icons/array_polar.svg"),
    ),
    (
        "Polar Stretch Pair",
        include_bytes!("../../../../../assets/icons/array_polar.svg"),
    ),
    ("XY Move", include_bytes!("../../../../../assets/icons/move.svg")),
    (
        "XY Move Pair",
        include_bytes!("../../../../../assets/icons/move.svg"),
    ),
    (
        "XY Move Box Set",
        include_bytes!("../../../../../assets/icons/move.svg"),
    ),
    (
        "XY Stretch Box Set",
        include_bytes!("../../../../../assets/icons/move.svg"),
    ),
    (
        "XY Array Box Set",
        include_bytes!("../../../../../assets/icons/move.svg"),
    ),
    (
        "Rotation Set",
        include_bytes!("../../../../../assets/icons/rotate.svg"),
    ),
    (
        "Flip Set",
        include_bytes!("../../../../../assets/icons/mirror.svg"),
    ),
    ("Visibility Set", crate::ui::icons::EYE),
    (
        "Lookup Set",
        include_bytes!("../../../../../assets/icons/data_extract.svg"),
    ),
];

#[test]
fn every_parameter_set_has_an_authoring_workflow() {
    for (label, _) in PARAMETER_SETS {
        assert!(
            crate::modules::block_editor::parameter_set::get(label).is_some(),
            "{label}"
        );
    }
}

/// Catalog rows remain inert until their authoring commands exist.
#[allow(clippy::too_many_arguments)]
fn catalog(
    tab: Tab,
    visibility_error: Option<&'static str>,
    point_error: Option<&'static str>,
    flip_error: Option<&'static str>,
    lookup_error: Option<&'static str>,
    properties_table_error: Option<&'static str>,
    move_error: Option<&'static str>,
    scale_error: Option<&'static str>,
    rotate_error: Option<&'static str>,
    flip_action_error: Option<&'static str>,
    stretch_action_error: Option<&'static str>,
    polar_stretch_action_error: Option<&'static str>,
    array_action_error: Option<&'static str>,
    parameter_set_error: Option<&'static str>,
) -> Element<'static, Message> {
    let (entries, unavailable) = match tab {
        Tab::Parameters => (
            PARAMETERS,
            crate::t!("Parameter authoring is not available yet."),
        ),
        Tab::Actions => (ACTIONS, crate::t!("Action authoring is not available yet.")),
        Tab::ParameterSets => (
            PARAMETER_SETS,
            crate::t!("Parameter set authoring is not available yet."),
        ),
        Tab::Constraints => return constraints(),
    };
    column(entries.iter().map(|(label, icon)| {
        let visibility = tab == Tab::Parameters && *label == "Visibility";
        let point = tab == Tab::Parameters && *label == "Point";
        let distance = tab == Tab::Parameters && matches!(*label, "Linear" | "Polar" | "XY");
        let orientation = tab == Tab::Parameters && matches!(*label,"Rotation"|"Alignment"|"Flip");
        let orientation_error = if *label=="Flip" {flip_error} else {point_error};
        let single=tab==Tab::Parameters&&matches!(*label,"Lookup"|"Basepoint");
        let lookup_action=tab==Tab::Actions&&*label=="Lookup";
        let properties_table_action=tab==Tab::Actions&&*label=="Block Properties Table";
        let geometry_action=tab==Tab::Actions&&matches!(*label,"Move"|"Scale"|"Stretch"|"Polar Stretch"|"Rotate"|"Flip"|"Array");
        let action_error=match *label {"Scale"=>scale_error,"Stretch"=>stretch_action_error,"Polar Stretch"=>polar_stretch_action_error,"Rotate"=>rotate_error,"Flip"=>flip_action_error,"Array"=>array_action_error,_=>move_error};
        let parameter_set = (tab == Tab::ParameterSets)
            .then(|| crate::modules::block_editor::parameter_set::get(label))
            .flatten();
        let enabled = (geometry_action&&action_error.is_none())||(single&&point_error.is_none())||(lookup_action&&lookup_error.is_none())||(properties_table_action&&properties_table_error.is_none())||(orientation && orientation_error.is_none()) || (visibility && visibility_error.is_none()) || ((point || distance) && point_error.is_none()) || (parameter_set.is_some() && parameter_set_error.is_none());
        let base = if enabled {
            icons::semantic(icon, TOOL_ICON)
        } else {
            icons::semantic_disabled(icon, TOOL_ICON)
        };
        let icon = if tab != Tab::Parameters {
            stack![
                base,
                container(if enabled {
                    icons::semantic(include_bytes!("../../../../../assets/icons/ui/bolt.svg"), km::BAR_ICON)
                } else {
                    icons::semantic_disabled(include_bytes!("../../../../../assets/icons/ui/bolt.svg"), km::BAR_ICON)
                })
                .width(TOOL_ICON)
                .height(TOOL_ICON)
                .align_right(Fill)
                .align_top(Fill),
            ]
            .into()
        } else {
            base
        };
        let message = enabled.then(|| Message::Ribbon(RibbonMsg::ToolClick {
            tool_id: if parameter_set.is_some() { format!("BPARAMETERSET_{}", label.to_ascii_uppercase().replace(' ', "_")) } else if geometry_action || lookup_action {format!("BACTION_{}",label.to_ascii_uppercase())}else if properties_table_action {"BPROPERTIESTABLE".into()}else{format!("BPARAMETER_{}", label.to_ascii_uppercase())},
            event: crate::modules::ModuleEvent::Command(if parameter_set.is_some() { format!("BPARAMETERSET {label}") } else if geometry_action || lookup_action {format!("BACTION {}",label.to_ascii_uppercase())}else if properties_table_action {"BPROPERTIESTABLE".into()}else{format!("BPARAMETER {}", label.to_ascii_uppercase())}),
        }));
        let description = if visibility {
            crate::t!(visibility_error
                .unwrap_or("Place a visibility parameter, then use BVSTATE to manage its states."))
            .into_owned()
        } else if point {
            crate::t!(point_error.unwrap_or("Place a point parameter and its position label."))
                .into_owned()
        } else if distance {
            crate::t!(point_error.unwrap_or("Place the base point, endpoint, and dimension label. Creates one end grip; associate an action to change geometry.")).into_owned()
        } else if orientation {
            crate::t!(orientation_error.unwrap_or(match *label {
                "Rotation" => "Place the center, specify a radius, then the default rotation angle.",
                "Alignment" => "Place the alignment base point and tangent direction.",
                _ => "Place a reflection line and its flip-state label. Associate a Flip action to mirror geometry.",
            })).into_owned()
        } else if single {
            crate::t!(point_error.unwrap_or(if *label=="Basepoint" {"Place or relocate the dynamic block insertion anchor."}else{"Place a Lookup parameter, then use the Lookup action to edit its property table."})).into_owned()
        } else if geometry_action {
            crate::t!(action_error.unwrap_or(if *label=="Stretch" {"Select a parameter endpoint, then draw a frame around the end that stretches. The objects with a corner in the frame follow it."}else if *label=="Array" {"Select a parameter endpoint, select the objects to array, specify the column offset, then place the action marker."}else{"Select a parameter endpoint, select the objects it controls, then place the action marker. Use the reference parameter grip in the drawing or Test Block."})).into_owned()
        } else if lookup_action {
            crate::t!(lookup_error.unwrap_or("Choose a Lookup parameter, then create or edit its property table.")).into_owned()
        } else if properties_table_action {
            crate::t!(properties_table_error.unwrap_or("Create or edit this block's properties table; rows bind Linear and Polar parameters.")).into_owned()
        } else if parameter_set.is_some() {
            crate::t!(parameter_set_error.unwrap_or("Place a parameter, then continue into its matching action or editor.")).into_owned()
        } else {
            unavailable.to_string()
        };
        let entry = tool_row(label, icon, message, &description);
        if visibility {
            container(entry).id("authoring-tool-visibility").into()
        } else if point {
            container(entry).id("authoring-tool-point").into()
        } else if distance {
            container(entry).id(match *label { "Linear" => "authoring-tool-linear", "Polar" => "authoring-tool-polar", _ => "authoring-tool-xy" }).into()
        } else if orientation {
            container(entry).id(match *label {"Rotation"=>"authoring-tool-rotation","Alignment"=>"authoring-tool-alignment",_=>"authoring-tool-flip"}).into()
        } else if single {
            container(entry).id(if *label=="Lookup" {"authoring-tool-lookup"}else{"authoring-tool-basepoint"}).into()
        } else if geometry_action {
            container(entry).id(match *label {"Move"=>"authoring-tool-move-action","Scale"=>"authoring-tool-scale-action","Rotate"=>"authoring-tool-rotate-action","Stretch"=>"authoring-tool-stretch-action","Polar Stretch"=>"authoring-tool-polar-stretch-action","Array"=>"authoring-tool-array-action",_=>"authoring-tool-flip-action"}).into()
        } else if lookup_action {
            container(entry).id("authoring-tool-lookup-table").into()
        } else if properties_table_action {
            container(entry).id("authoring-tool-properties-table").into()
        } else {
            entry
        }
    }))
    .spacing(km::line())
    .into()
}

fn tool_row(
    label: &str,
    icon: Element<'static, Message>,
    message: Option<Message>,
    description: &str,
) -> Element<'static, Message> {
    let entry = button(
        row![icon, kit::value_text(crate::t!(label).into_owned(), false)]
            .spacing(km::TOOL_GAP * 2.0)
            .align_y(iced::Center),
    )
    .on_press_maybe(message)
    .padding([0.0, km::CELL_PAD_X])
    .height(TOOL_ROW_H)
    .width(Fill)
    .style(kit::flat_button_style(false));
    kit::tooltip(
        entry,
        format!("{}\n{}", crate::t!(label), description),
        kit::TipPosition::Right,
    )
}

fn constraint_row(tool: ToolDef) -> Element<'static, Message> {
    let icon = match tool.icon {
        IconKind::Svg(bytes) => icons::semantic(bytes, TOOL_ICON),
        IconKind::Glyph(glyph) => text(glyph).size(TOOL_ICON).into(),
    };
    let label = tool.label;
    let description = match &tool.event {
        crate::modules::ModuleEvent::Command(command) => crate::command::command_summary(command)
            .map_or_else(|| command.clone(), str::to_owned),
        _ => tool.id.to_owned(),
    };
    container(tool_row(
        label,
        icon,
        Some(Message::Ribbon(RibbonMsg::ToolClick {
            tool_id: tool.id.into(),
            event: tool.event,
        })),
        &description,
    ))
    .id(format!("authoring-tool-{}", tool.id))
    .into()
}

/// A constraint tool of the palette: its id, the command it runs and its
/// label. The picture comes from the command table, as on the ribbon.
fn constraint_tool((id, command, label): (&'static str, &'static str, &'static str)) -> ToolDef {
    let icon =
        crate::ui::command_table::command_icon(command).map_or(IconKind::Glyph("?"), IconKind::Svg);
    ToolDef {
        id,
        label,
        icon,
        event: crate::modules::ModuleEvent::Command(command.to_string()),
    }
}

/// The geometric constraints of the palette, in the order it lists them.
const GEOMETRIC: [(&str, &str, &str); 12] = [
    ("CCONSTRAINT", "CCONSTRAINT", "Coincident"),
    ("QCONSTRAINT", "GCPERPENDICULAR", "Perpendicular"),
    ("PCONSTRAINT", "PCONSTRAINT", "Parallel"),
    ("TCONSTRAINT", "TCONSTRAINT", "Tangent"),
    ("GCHORIZONTAL", "GCHORIZONTAL", "Horizontal"),
    ("VCONSTRAINT", "VCONSTRAINT", "Vertical"),
    ("LCONSTRAINT", "LCONSTRAINT", "Collinear"),
    ("GCCONCENTRIC", "GCCONCENTRIC", "Concentric"),
    ("GCSMOOTH", "GCSMOOTH", "Smooth"),
    ("SYCONSTRAINT", "SYCONSTRAINT", "Symmetric"),
    ("ECONSTRAINT", "ECONSTRAINT", "Equal"),
    ("FXCONSTRAINT", "FXCONSTRAINT", "Fix"),
];

/// The dimensional constraints of the palette.
const DIMENSIONAL: [(&str, &str, &str); 6] = [
    ("DCALIGNED", "DCALIGNED", "Aligned"),
    ("DCHORIZONTAL", "DCHORIZONTAL", "Horizontal"),
    ("DCVERTICAL", "DCVERTICAL", "Vertical"),
    ("DCANGULAR", "DCANGULAR", "Angular"),
    ("DCRADIUS", "DCRADIUS", "Radius"),
    ("DCDIAMETER", "DCDIAMETER", "Diameter"),
];

fn constraints() -> Element<'static, Message> {
    let geometric = GEOMETRIC.map(constraint_tool);
    let dimensional = DIMENSIONAL.map(constraint_tool);
    column![
        kit::section_bar(crate::t!("Geometric Constraints").into_owned(), Vec::new()),
        column(geometric.into_iter().map(constraint_row)).spacing(km::line()),
        kit::section_bar(crate::t!("Constraint Parameters").into_owned(), Vec::new()),
        column(dimensional.into_iter().map(constraint_row)).spacing(km::line()),
    ]
    .into()
}

#[allow(clippy::too_many_arguments)]
pub fn view(
    selected_tab: Tab,
    width: f32,
    chrome: Chrome,
    visibility_error: Option<&'static str>,
    point_error: Option<&'static str>,
    flip_error: Option<&'static str>,
    lookup_error: Option<&'static str>,
    properties_table_error: Option<&'static str>,
    move_error: Option<&'static str>,
    scale_error: Option<&'static str>,
    rotate_error: Option<&'static str>,
    flip_action_error: Option<&'static str>,
    stretch_action_error: Option<&'static str>,
    polar_stretch_action_error: Option<&'static str>,
    array_action_error: Option<&'static str>,
    parameter_set_error: Option<&'static str>,
) -> Element<'static, Message> {
    let tabs = column(Tab::ALL.into_iter().map(|category| {
        container(kit::side_tab(
            &category.label(),
            category == selected_tab,
            Message::BlockWindows(BlockWindowsMsg::AuthoringPaletteTabSelected(category)),
        ))
        .id(category.widget_id())
        .into()
    }))
    .spacing(km::line())
    .push(Space::new().height(Fill));
    kit::palette(
        dock::title_bar(
            PanelId::AuthoringPalettes,
            crate::t!("Authoring Palettes").into_owned(),
            chrome,
        ),
        row![
            kit::scroll_area(catalog(
                selected_tab,
                visibility_error,
                point_error,
                flip_error,
                lookup_error,
                properties_table_error,
                move_error,
                scale_error,
                rotate_error,
                flip_action_error,
                stretch_action_error,
                polar_stretch_action_error,
                array_action_error,
                parameter_set_error,
            )),
            tabs
        ]
        .height(Fill),
        width,
    )
}
