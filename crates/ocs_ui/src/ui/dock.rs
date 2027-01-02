//! Docking for side panels (pallets).
//!
//! Pallets (Properties, the block palette, the Layer Manager, …) dock on the
//! left or right edge of the drawing view, or float over it. Each edge holds
//! an ordered list of groups and shows one group at a time; a group's pallets
//! stack top to bottom, each with an adjustable share of the height, and the
//! group has its own width. An icon strip along the edge lists every group.
//! This module owns the persisted layout and the pure geometry used to draw
//! and hit-test it; the app owns the transient drag / hover state.

use crate::ui::panel_focus::PanelFocus;
use crate::ui::prefs::DockSide;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Dock chrome interactions. These are panel-agnostic so any dockable panel
/// (Properties, the block palette, future palettes) shares one code path.
#[derive(Debug, Clone)]
pub enum DockMsg {
    /// Begin dragging `panel` to another side / position.
    DockGrab(PanelId),
    /// Begin resizing the width of docked `panel`'s group.
    ResizeGrab(PanelId),
    /// Reset the width of docked `panel`'s group to its default.
    WidthReset(PanelId),
    /// Toggle `panel`'s auto-collapse (pin) behavior.
    AutoCollapseToggle(PanelId),
    /// Close / hide `panel`.
    Close(PanelId),
    /// The pointer entered a pallet's strip icon or floating frame:
    /// highlights the icon and, where the pallet auto-hides, reveals it.
    Hover(PanelId),
    /// The pointer left that icon or frame. Carries the pallet so a late
    /// "left" never clears the hover of the element just entered.
    HoverEnd(PanelId),
    /// Pointer moved while a panel is dragging or resizing.
    DragMove(iced::Point),
    /// Pointer moved over a pallet in a window of its own while one of its
    /// column dividers is dragged; the point is in that window's space.
    DragMoveIn(iced::window::Id, iced::Point),
    /// Pointer released after a drag / resize.
    DragRelease,
    /// A press on `panel`'s strip icon: show its group, and start a possible
    /// drag of the pallet.
    IconPress(PanelId),
    /// Begin dragging the splitter between pallets `upper` and `lower` of a
    /// group (side, group, upper, lower).
    SplitGrab(DockSide, usize, usize, usize),
    /// Give every pallet of a group the same height again (side, group).
    SplitReset(DockSide, usize),
    /// Begin resizing floating `panel` from one of its sides or corners.
    FloatResizeGrab(PanelId, FloatEdge),
    /// The pointer entered a docked title bar (shows its pin and close).
    TitleHover(PanelId),
    /// The pointer left that title bar.
    TitleHoverEnd(PanelId),
    /// Open (`Some`) the pallet menu of an edge's icon strip (its + button),
    /// or close it (`None`).
    EdgeMenu(Option<DockSide>),
    /// Right-click on the icon strip: open its pallet menu at the pointer.
    EdgeMenuAtPointer(DockSide),
    /// The pointer moved over the icon strip, at this point in it.
    StripPointer(iced::Point),
    /// The icon strip of an edge scrolled to this offset (#4737).
    StripScroll(DockSide, f32),
    /// Pallet menu pick: hide `panel` when it shows, else open it docked on
    /// the edge (as a new group unless it already has a group there).
    EdgeMenuToggle(DockSide, PanelId),
    /// What the strips show per pallet: icons, icons and names, or names.
    StripNames(StripNames),
    /// Begin dragging a whole group by its edge band in the icon strip.
    GroupGrab(DockSide, usize),
    /// The pointer entered a group's edge band (side, group).
    GripHover(DockSide, usize),
    /// The pointer left that edge band.
    GripHoverEnd(DockSide, usize),
    /// The pointer has rested on that band for [`GRIP_LIT_DELAY`]; the
    /// number is the hover it was armed for, so a timer from an earlier
    /// visit cannot light it early.
    GripLit(DockSide, usize, u32),
    /// Double-click on a docked title bar: float the panel.
    FloatOut(PanelId),
    /// Double-click on a floating title bar (or its menu's Dock left /
    /// right): dock the panel on that side.
    DockTo(PanelId, DockSide),
    /// Open (`Some`) the right-click menu of a floating title bar, or close
    /// it (`None`).
    FloatMenu(Option<PanelId>),
    /// Floating menu's Allow docking check: flip it for the panel.
    FloatDockingToggle(PanelId),
    /// Floating menu's Open in its own window, offered only where a drag
    /// cannot take a pallet out of the main window (native Wayland).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Detach(PanelId),
    /// The pointer moved over a floating title bar, at this point in it
    /// (where its right-click menu opens).
    FloatBarPointer(iced::Point),
    /// Bring floating `panel` to the front.
    FloatRaise(PanelId),
    /// A press in the content of `panel`: Tab steps through its fields.
    PanelPressed(PanelId),
    /// Tab (`forward`) or Shift+Tab while `panel` has the Tab key, with
    /// where the keyboard focus is.
    PanelTab {
        panel: PanelId,
        forward: bool,
        focus: PanelFocus,
    },
    /// The pointer left the edge column; collapse any auto-collapsing panel.
    HoverExit,
    /// The pointer entered the edge column again: keep its group revealed.
    HoverStay,
    /// The hover delay of the reveal / hide armed as generation `n` ran out.
    HoverSettled(u64),
    // ── A pallet in a window of its own (desktop) ──────────────────────────
    /// A press on the title bar of pallet window `window`: start dragging
    /// it (back into the main window, or elsewhere on the screen).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    WindowBarPress(iced::window::Id),
    /// Double-click on that title bar: the pallet floats in the main window.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    WindowBarDoubleClick(iced::window::Id),
    /// Open (`Some`) the title-bar menu of a pallet window, or close it.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    WindowMenu(Option<iced::window::Id>),
    /// A press on one of a frameless pallet window's resize edges.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    WindowResize(iced::window::Id, iced::window::Direction),
    /// The pointer moved in a window whose drag is fed raw pointer events
    /// (see `tool_windows::set_pointer_feed`), at this point in it
    /// (logical, may lie outside the window while the button is held).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    WindowPointer(iced::window::Id, iced::Point),
    /// The left button came up in that window.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    WindowRelease(iced::window::Id),
    /// Where window `window`'s top-left corner is (logical), as asked when
    /// a drag begins; `None` where the system does not say (Wayland).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    WindowAt(iced::window::Id, Option<iced::Point>),
    /// Where the dock workspace's top-left corner is in the main window.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    WorkspaceOrigin(Option<iced::Point>),
    /// The pointer entered (`true`) or left pallet window `window`.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    WindowHover(iced::window::Id, bool),
    /// The hover delay of folding (`true`) or unfolding pallet window
    /// `window`, armed as generation `n`, ran out.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    WindowFoldSettled(iced::window::Id, bool, u64),
    /// Esc in the window that feeds a pallet drag: the drag is undone.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    DragCancel,
    /// Windows: the system's move loop took over pallet window `window`,
    /// just torn out of the main window, with the button still held.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    SystemMoveStarted(iced::window::Id),
}

/// An auto-hide change waiting out [`DOCK_HOVER_DELAY`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoverPending {
    /// Reveal this pallet (its group, or its floating frame).
    Reveal(PanelId),
    /// Hide whatever auto-hiding pallet is revealed.
    Hide,
}

/// How long the pointer must rest before an auto-hiding group reveals or
/// hides, so passing over the strip doesn't flash groups open.
pub const DOCK_HOVER_DELAY: std::time::Duration = std::time::Duration::from_millis(150);

/// The dockable panels the application knows about. New palettes add a variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelId {
    Properties,
    GraphicAttributes,
    BlockPalette,
    /// Block Editor authoring tools.
    AuthoringPalettes,
    /// Reusable block tools (TOOLPALETTES / TP).
    ToolPalettes,
    /// The Block Editor's Parameters Manager.
    ParametersManager,
    ExternalReferences,
    /// Outline of the drawing's origin planes, open sketch and solid bodies.
    Browser,
    /// Node library of the node graph overlay.
    NodeGraph,
    /// Regions and scans of the drawing's point clouds.
    PointCloudManager,
    /// Block counts (COUNTLIST).
    Count,
    /// Gaps, overshoots and undershoots (GEOMETRYCLEANUPOPEN).
    GeometryCleanup,
    /// A temporary section along a line (QUICKPROFILE).
    QuickProfile,
    /// Fits a point cloud onto placed ones (POINTCLOUDALIGN).
    CloudAlign,
    /// Adjusts all placed point clouds together (POINTCLOUDADJUST).
    CloudAdjust,
    /// Compares a point cloud with a surface (POINTCLOUDCOMPARE).
    CloudCompare,
    /// Writes a copy of a point cloud with a typed spacing (POINTCLOUDWEED).
    CloudWeed,
    /// Every surface, composites with their sources (SURFACEEXPLORER).
    SurfaceExplorer,
    /// The selection sets saved by name (NAMEDSELOPEN).
    NamedSelections,
    /// The keynote list (KEYNOTE).
    Keynotes,
    /// Visibility states of a BricsCAD parametric block (VISIBILITYSTATESPANELOPEN).
    BricscadVisibility,
    /// The open sheet sets: subsets and sheets.
    SheetSetManager,
    /// A folder's drawings, to open or insert (FILESPALETTE).
    Files,
    /// The Layer Manager (LAYERS).
    Layers,
    /// The LAYWALK pallet.
    Laywalk,
    /// The calculator (QUICKCALC).
    QuickCalc,
    /// The whole command history, kept open beside the drawing.
    CommandHistory,
    /// The Assistant: a chat with an external AI agent that drives the drawing (ASSISTANT).
    Assistant,
    /// The civil point creation commands and point groups (Create Points).
    CreatePoints,
    /// The civil Traverse Editor (TRAVERSEEDITOR).
    TraverseEditor,
    /// The layout tools: Create Parcels.
    ParcelLayoutTools,
    /// The layout tools' Sub-entity Editor (Parcel Layout Parameters).
    ParcelLayoutParameters,
    /// Create Gradings.
    GradingTools,
    /// The grading group's Grading Volume Tools.
    GradingVolumeTools,
    /// A grading's values (Grading Editor).
    GradingEditor,
    /// A feature line's elevations (Grading Elevation Editor).
    GradingElevationEditor,
    /// Another drawing's named content, to add to this one (ADCENTER).
    DesignCenter,
    /// Dynamic plugin dockable side panel / palette (identified by unique numeric ID).
    Plugin(u32),
}

impl PanelId {
    /// Every panel, in the order the pallet menu lists them.
    pub const ALL: [PanelId; 37] = [
        PanelId::Properties,
        PanelId::GraphicAttributes,
        PanelId::BlockPalette,
        PanelId::DesignCenter,
        PanelId::ToolPalettes,
        PanelId::AuthoringPalettes,
        PanelId::ParametersManager,
        PanelId::ExternalReferences,
        PanelId::Browser,
        PanelId::NodeGraph,
        PanelId::PointCloudManager,
        PanelId::Count,
        PanelId::GeometryCleanup,
        PanelId::QuickProfile,
        PanelId::CloudAlign,
        PanelId::CloudAdjust,
        PanelId::CloudCompare,
        PanelId::CloudWeed,
        PanelId::SurfaceExplorer,
        PanelId::NamedSelections,
        PanelId::Keynotes,
        PanelId::BricscadVisibility,
        PanelId::SheetSetManager,
        PanelId::Files,
        PanelId::Layers,
        PanelId::Laywalk,
        PanelId::QuickCalc,
        PanelId::CommandHistory,
        PanelId::Assistant,
        PanelId::CreatePoints,
        PanelId::TraverseEditor,
        PanelId::ParcelLayoutTools,
        PanelId::ParcelLayoutParameters,
        PanelId::GradingTools,
        PanelId::GradingVolumeTools,
        PanelId::GradingEditor,
        PanelId::GradingElevationEditor,
    ];

    /// The name a customization file's workspace knows the panel by: the
    /// common name where other programs have the same panel, else its own
    /// name in capitals. `None` for a plugin's panel.
    pub fn cui_id(self) -> Option<&'static str> {
        Some(match self {
            PanelId::Properties => "PROPERTIES",
            PanelId::GraphicAttributes => "GRAPHICATTRIBUTES",
            PanelId::BlockPalette => "LIBRARY",
            PanelId::AuthoringPalettes => "AUTHORINGPALETTES",
            PanelId::ToolPalettes => "TOOLPALETTES",
            PanelId::ParametersManager => "PARAMETERSMANAGER",
            PanelId::ExternalReferences => "ATTACHMENTS",
            PanelId::Browser => "STRUCTURE",
            PanelId::NodeGraph => "NODEGRAPH",
            PanelId::PointCloudManager => "POINTCLOUDMANAGER",
            PanelId::Count => "COUNT",
            PanelId::GeometryCleanup => "GEOMETRYCLEANUP",
            PanelId::NamedSelections => "NAMEDSELECTIONS",
            PanelId::Keynotes => "KEYNOTES",
            PanelId::BricscadVisibility => "VISIBILITYSTATES",
            PanelId::SheetSetManager => "SHEETSETS",
            PanelId::Files => "FILES",
            PanelId::Layers => "LAYERS",
            PanelId::Laywalk => "LAYWALK",
            PanelId::QuickCalc => "CALCULATOR",
            PanelId::CommandHistory => "COMMANDHISTORY",
            PanelId::Assistant => "ASSISTANT",
            PanelId::CreatePoints => "CREATEPOINTS",
            PanelId::TraverseEditor => "TRAVERSEEDITOR",
            PanelId::ParcelLayoutTools => "PARCELLAYOUTTOOLS",
            PanelId::ParcelLayoutParameters => "PARCELLAYOUTPARAMETERS",
            PanelId::QuickProfile => "QUICKPROFILE",
            PanelId::CloudAlign => "POINTCLOUDALIGN",
            PanelId::CloudAdjust => "POINTCLOUDADJUST",
            PanelId::CloudCompare => "POINTCLOUDCOMPARE",
            PanelId::CloudWeed => "POINTCLOUDWEED",
            PanelId::GradingTools => "GRADINGTOOLS",
            PanelId::GradingVolumeTools => "GRADINGVOLUMETOOLS",
            PanelId::GradingEditor => "GRADINGEDITOR",
            PanelId::GradingElevationEditor => "GRADINGELEVATIONEDITOR",
            PanelId::SurfaceExplorer => "SURFACEEXPLORER",
            PanelId::DesignCenter => "DESIGNCENTER",
            PanelId::Plugin(_) => return None,
        })
    }

    /// Whether the panel opens and closes with a command's session (a
    /// layer walk, a point or parcel tool), so a workspace places it but
    /// does not open or close it.
    pub fn opened_by_its_command(self) -> bool {
        matches!(
            self,
            PanelId::Laywalk
                | PanelId::CreatePoints
                | PanelId::TraverseEditor
                | PanelId::ParcelLayoutTools
                | PanelId::ParcelLayoutParameters
                | PanelId::QuickProfile
                | PanelId::CloudAlign
                | PanelId::CloudAdjust
                | PanelId::CloudCompare
                | PanelId::CloudWeed
                | PanelId::GradingTools
                | PanelId::GradingVolumeTools
                | PanelId::GradingEditor
                | PanelId::GradingElevationEditor
        )
    }

    /// The panel a workspace's `ClassName` names, if OCS has it.
    pub fn from_cui_id(id: &str) -> Option<PanelId> {
        Self::ALL.into_iter().find(|panel| {
            panel
                .cui_id()
                .is_some_and(|known| known.eq_ignore_ascii_case(id.trim()))
        })
    }

    /// Localized-friendly display name used by the collapsed/edge chrome.
    pub fn title(self) -> &'static str {
        match self {
            PanelId::Properties => "Properties",
            PanelId::GraphicAttributes => "Graphic Attributes",
            PanelId::BlockPalette => "Block Palette",
            PanelId::ToolPalettes => "Tool Palettes",
            PanelId::AuthoringPalettes => "Authoring Palettes",
            PanelId::ParametersManager => "Parameters Manager",
            PanelId::ExternalReferences => "External References",
            PanelId::Browser => "Browser",
            PanelId::NodeGraph => "Node Graph",
            PanelId::PointCloudManager => "Point Cloud Manager",
            PanelId::Count => "Count",
            PanelId::GeometryCleanup => "Geometry Cleanup",
            PanelId::QuickProfile => "Quick Profile",
            PanelId::CloudAlign => "Align Point Cloud",
            PanelId::CloudAdjust => "Adjust Point Clouds",
            PanelId::CloudCompare => "Compare Cloud with Surface",
            PanelId::CloudWeed => "Weed Point Cloud",
            PanelId::SurfaceExplorer => "Surface Explorer",
            PanelId::NamedSelections => "Selection Sets",
            PanelId::Keynotes => "Keynotes",
            PanelId::BricscadVisibility => "Visibility States",
            PanelId::SheetSetManager => "Sheet Set Manager",
            PanelId::Files => "Files",
            PanelId::Layers => "Layer Manager",
            PanelId::Laywalk => "Layer Walk",
            PanelId::QuickCalc => "QuickCalc",
            PanelId::CommandHistory => "Command History",
            PanelId::Assistant => "Assistant",
            PanelId::CreatePoints => "Create Points",
            PanelId::TraverseEditor => "Traverse Editor",
            PanelId::ParcelLayoutTools => "Create Parcels",
            PanelId::ParcelLayoutParameters => "Parcel Layout Parameters",
            PanelId::GradingTools => "Create Gradings",
            PanelId::GradingVolumeTools => "Grading Volume Tools",
            PanelId::GradingEditor => "Grading Editor",
            PanelId::GradingElevationEditor => "Grading Elevation Editor",
            PanelId::DesignCenter => "Design Center",
            PanelId::Plugin(_) => "Plugin",
        }
    }

    /// The panel's icon: the one on the ribbon tool that opens it.
    pub fn icon(self) -> &'static [u8] {
        match self {
            PanelId::Properties => include_bytes!("../../../../assets/icons/properties.svg"),
            PanelId::GraphicAttributes => {
                include_bytes!("../../../../assets/icons/graphic_attributes.svg")
            }
            PanelId::BlockPalette => include_bytes!("../../../../assets/icons/blocks/insert.svg"),
            PanelId::ToolPalettes => include_bytes!("../../../../assets/icons/tool_palettes.svg"),
            PanelId::AuthoringPalettes => crate::ui::icons::AUTHORING_PALETTES,
            PanelId::ParametersManager => include_bytes!("../../../../assets/icons/table.svg"),
            PanelId::ExternalReferences => crate::ui::icons::FOLDER_OPEN,
            PanelId::Browser => include_bytes!("../../../../assets/icons/content_browser.svg"),
            PanelId::NodeGraph => crate::ui::icons::NODE_GRAPH,
            PanelId::PointCloudManager => include_bytes!("../../../../assets/icons/pc_attach.svg"),
            PanelId::Count => include_bytes!("../../../../assets/icons/data_extract.svg"),
            PanelId::GeometryCleanup => crate::ui::window::geometry_cleanup::ICON,
            PanelId::QuickProfile => crate::ui::window::quick_profile::ICON,
            PanelId::CloudAlign => crate::ui::window::cloud_align::ICON,
            PanelId::CloudAdjust => crate::ui::window::cloud_adjust::ICON,
            PanelId::CloudCompare => crate::ui::window::cloud_compare::ICON,
            PanelId::CloudWeed => crate::ui::window::cloud_weed::ICON,
            PanelId::SurfaceExplorer => crate::ui::window::surface_explorer::ICON,
            PanelId::NamedSelections => {
                include_bytes!("../../../../assets/icons/blocks/select_objects.svg")
            }
            PanelId::Keynotes => include_bytes!("../../../../assets/icons/keynote.svg"),
            PanelId::BricscadVisibility => include_bytes!("../../../../assets/icons/ui/eye.svg"),
            PanelId::SheetSetManager => include_bytes!("../../../../assets/icons/sheetset.svg"),
            PanelId::Files => crate::ui::icons::FOLDER_TREE,
            PanelId::Layers => include_bytes!("../../../../assets/icons/layers/panel.svg"),
            PanelId::Laywalk => include_bytes!("../../../../assets/icons/layers/laywalk.svg"),
            PanelId::QuickCalc => crate::ui::window::quick_calc::ICON,
            PanelId::CommandHistory => include_bytes!("../../../../assets/icons/ui/list.svg"),
            PanelId::Assistant => crate::ui::window::assistant::ICON,
            PanelId::CreatePoints => include_bytes!("../../../../assets/icons/civil/points.svg"),
            PanelId::TraverseEditor => include_bytes!("../../../../assets/icons/civil/traverse/editor.svg"),
            PanelId::ParcelLayoutTools => include_bytes!("../../../../assets/icons/civil/parcel.svg"),
            PanelId::ParcelLayoutParameters => include_bytes!("../../../../assets/icons/civil/parcel/subeditor.svg"),
            PanelId::GradingTools => include_bytes!("../../../../assets/icons/civil/grading_create.svg"),
            PanelId::GradingVolumeTools => include_bytes!("../../../../assets/icons/civil/surfaces/boundedvolume.svg"),
            PanelId::GradingEditor => include_bytes!("../../../../assets/icons/civil/gradinggroup.svg"),
            PanelId::GradingElevationEditor => include_bytes!("../../../../assets/icons/civil/editfeatureline.svg"),
            PanelId::DesignCenter => include_bytes!("../../../../assets/icons/design_center.svg"),
            PanelId::Plugin(_) => crate::ui::icons::PLUGIN_PANEL,
        }
    }

    /// Default dock width for a freshly-created panel instance.
    pub fn default_width(self) -> f32 {
        match self {
            PanelId::Properties => 250.0,
            PanelId::GraphicAttributes => 250.0,
            PanelId::BlockPalette => 360.0,
            PanelId::ToolPalettes => 260.0,
            PanelId::AuthoringPalettes => 260.0,
            PanelId::ParametersManager => 420.0,
            PanelId::ExternalReferences => 460.0,
            PanelId::Browser => 230.0,
            PanelId::NodeGraph => 220.0,
            PanelId::PointCloudManager => 280.0,
            PanelId::Count => 280.0,
            PanelId::GeometryCleanup => 280.0,
            PanelId::QuickProfile => 420.0,
            PanelId::CloudAlign => 400.0,
            PanelId::CloudAdjust => 440.0,
            PanelId::CloudCompare => 440.0,
            PanelId::CloudWeed => 440.0,
            PanelId::SurfaceExplorer => 360.0,
            PanelId::NamedSelections => 280.0,
            PanelId::Keynotes => 320.0,
            PanelId::BricscadVisibility => 280.0,
            PanelId::SheetSetManager => 280.0,
            PanelId::Files => 260.0,
            PanelId::Layers => 560.0,
            PanelId::Laywalk => 420.0,
            PanelId::QuickCalc => 320.0,
            PanelId::CommandHistory => 420.0,
            PanelId::Assistant => 380.0,
            PanelId::CreatePoints => 280.0,
            PanelId::TraverseEditor => 1240.0,
            PanelId::ParcelLayoutTools => 280.0,
            PanelId::ParcelLayoutParameters => 300.0,
            PanelId::GradingTools => 280.0,
            PanelId::GradingVolumeTools => 520.0,
            PanelId::GradingEditor => 520.0,
            PanelId::GradingElevationEditor => 760.0,
            PanelId::DesignCenter => 300.0,
            PanelId::Plugin(_) => 280.0,
        }
    }

    /// Widest a panel may be dragged or sized to. The references table is
    /// column-rich, as a plugin's may be, so they allow double the shared
    /// maximum.
    fn max_width(self) -> f32 {
        match self {
            PanelId::ExternalReferences | PanelId::Layers | PanelId::Plugin(_) => DOCK_MAX_W * 2.0,
            PanelId::TraverseEditor | PanelId::GradingVolumeTools | PanelId::GradingEditor | PanelId::GradingElevationEditor => DOCK_MAX_W * 4.0,
            _ => DOCK_MAX_W,
        }
    }
}

/// The persistent, per-panel dock settings that survive a restart.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DockPanel {
    pub width: f32,
    pub auto_collapse: bool,
    /// Dragging the pallet may dock it on an edge; off, it only ever floats
    /// (in the main window or in a window of its own). Kept per pallet, so
    /// it survives the pallet moving into a window of its own and back.
    pub docking: bool,
}

impl Default for DockPanel {
    fn default() -> Self {
        Self {
            width: 250.0,
            auto_collapse: false,
            docking: true,
        }
    }
}

impl DockPanel {
    fn for_id(id: PanelId) -> Self {
        Self {
            width: id.default_width(),
            ..Self::default()
        }
    }
}

/// One group of an edge: pallets shown together, stacked top to bottom, each
/// with an adjustable share of the edge height. An edge shows one group at a
/// time; its icon strip lists every group so the user can switch.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DockGroup {
    /// Pallets top → bottom.
    pub panels: Vec<PanelId>,
    /// Relative height of each pallet, parallel to `panels`.
    pub weights: Vec<f32>,
    /// The group's docked width; 0 until first sized, meaning "the widest
    /// of its pallets' own widths" (see [`DockState::group_width`]).
    #[serde(default)]
    pub width: f32,
}

impl DockGroup {
    pub fn single(id: PanelId) -> Self {
        Self::stack(vec![id])
    }

    pub fn stack(panels: Vec<PanelId>) -> Self {
        let weights = vec![1.0; panels.len()];
        Self {
            panels,
            weights,
            width: 0.0,
        }
    }

    /// Keep one sane weight per pallet (configs edited by hand, or written
    /// by an older build).
    fn heal(&mut self) {
        self.weights.resize(self.panels.len(), 1.0);
        for w in &mut self.weights {
            *w = if w.is_finite() && *w > 0.0 {
                w.clamp(MIN_WEIGHT, MAX_WEIGHT)
            } else {
                1.0
            };
        }
    }

    fn insert(&mut self, index: usize, id: PanelId, weight: f32) {
        let index = index.min(self.panels.len());
        self.panels.insert(index, id);
        self.weights.insert(index, weight);
    }

    fn remove(&mut self, id: PanelId) -> Option<(usize, f32)> {
        let i = self.panels.iter().position(|p| *p == id)?;
        self.panels.remove(i);
        Some((i, self.weights.remove(i)))
    }

    fn mean_weight(&self) -> f32 {
        if self.weights.is_empty() {
            1.0
        } else {
            self.weights.iter().sum::<f32>() / self.weights.len() as f32
        }
    }
}

/// On-disk forms of one entry of an edge list. Configs from before groups
/// stored each stacked pallet as a bare id.
#[derive(Deserialize)]
#[serde(untagged)]
enum GroupRepr {
    Single(PanelId),
    Stack {
        panels: Vec<PanelId>,
        #[serde(default)]
        weights: Vec<f32>,
        #[serde(default)]
        width: f32,
    },
}

/// Read an edge list. Bare ids were pallets stacked on the edge, all shown
/// at once, so they become one group to keep the old layout.
fn edge_from_reprs<'de, D>(de: D) -> Result<Vec<DockGroup>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let reprs = Vec::<GroupRepr>::deserialize(de)?;
    let mut groups = Vec::new();
    let mut legacy: Vec<PanelId> = Vec::new();
    for repr in reprs {
        match repr {
            GroupRepr::Single(id) => legacy.push(id),
            GroupRepr::Stack {
                panels,
                weights,
                width,
            } => groups.push(DockGroup {
                panels,
                weights,
                width,
            }),
        }
    }
    if !legacy.is_empty() {
        groups.insert(0, DockGroup::stack(legacy));
    }
    for g in &mut groups {
        g.heal();
    }
    groups.retain(|g| !g.panels.is_empty());
    Ok(groups)
}

/// The id a floating panel reports its frame's bounds under.
pub fn float_bounds_id(id: PanelId) -> String {
    format!("dock-float:{id:?}")
}

/// A panel floating over the workspace, in workspace-local pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "FloatRepr")]
pub struct FloatPanel {
    pub id: PanelId,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Read from a config written before "Allow docking" moved to the
    /// pallet's own settings ([`DockPanel::docking`]): `true` when that
    /// config had it off. [`DockState::ensure_settings`] moves it over;
    /// never written.
    #[serde(skip)]
    pub legacy_no_docking: bool,
    /// The side its vertical title bar is on. It starts on the side the
    /// pallet was docked on and only changes when a drag brings the panel
    /// against an edge (see `dock_float_target`).
    pub bar: DockSide,
}

/// On-disk form of a floating panel. A short-lived build floated groups,
/// stored as `panels`: its first pallet keeps floating, so such a config
/// still loads (a config that fails to load falls back to all defaults).
#[derive(Deserialize)]
struct FloatRepr {
    id: Option<PanelId>,
    #[serde(default)]
    panels: Vec<PanelId>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    #[serde(default = "docking_default")]
    docking: bool,
    /// Missing in a config from before the bar kept its side.
    #[serde(default)]
    bar: Option<DockSide>,
}

fn docking_default() -> bool {
    true
}

impl TryFrom<FloatRepr> for FloatPanel {
    type Error = &'static str;

    fn try_from(r: FloatRepr) -> Result<Self, Self::Error> {
        let id =
            r.id.or(r.panels.first().copied())
                .ok_or("floating panel without id")?;
        Ok(Self {
            legacy_no_docking: !r.docking,
            bar: r.bar.unwrap_or(DockSide::Left),
            ..Self::new(id, r.x, r.y, r.w, r.h)
        })
    }
}

impl FloatPanel {
    /// Panel `id` floating at `x`, `y`, sized `w` × `h`, free to dock, with
    /// its title bar on the left.
    pub fn new(id: PanelId, x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            id,
            x,
            y,
            w,
            h,
            legacy_no_docking: false,
            bar: DockSide::Left,
        }
    }

    /// Keep a placement read from disk usable: finite, on the workspace's
    /// positive side, and at least the minimum size.
    fn heal(&mut self) {
        let finite_or = |v: f32, fallback: f32| if v.is_finite() { v } else { fallback };
        self.x = finite_or(self.x, 0.0).max(0.0);
        self.y = finite_or(self.y, 0.0).max(0.0);
        self.w = finite_or(self.w, self.id.default_width()).clamp(DOCK_MIN_W, self.id.max_width());
        self.h = finite_or(self.h, FLOAT_MIN_H).max(FLOAT_MIN_H);
    }
}

/// The side or corner of a floating panel being dragged to resize it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FloatEdge {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl FloatEdge {
    pub const N: Self = Self::new(false, false, true, false);
    pub const S: Self = Self::new(false, false, false, true);
    pub const W: Self = Self::new(true, false, false, false);
    pub const E: Self = Self::new(false, true, false, false);
    pub const NW: Self = Self::new(true, false, true, false);
    pub const NE: Self = Self::new(false, true, true, false);
    pub const SW: Self = Self::new(true, false, false, true);
    pub const SE: Self = Self::new(false, true, false, true);

    const fn new(left: bool, right: bool, top: bool, bottom: bool) -> Self {
        Self {
            left,
            right,
            top,
            bottom,
        }
    }

    /// The resize cursor for this side or corner.
    pub fn interaction(self) -> iced::mouse::Interaction {
        use iced::mouse::Interaction;
        let sideways = self.left || self.right;
        let upright = self.top || self.bottom;
        match (sideways, upright) {
            (true, true) if self.left == self.top => Interaction::ResizingDiagonallyDown,
            (true, true) => Interaction::ResizingDiagonallyUp,
            (true, false) => Interaction::ResizingHorizontally,
            _ => Interaction::ResizingVertically,
        }
    }
}

/// Smallest floating panel height.
pub const FLOAT_MIN_H: f32 = 160.0;
/// Smallest on-screen height of a stacked pallet while dragging a splitter.
pub const GROUP_MIN_H: f32 = 80.0;
const MIN_WEIGHT: f32 = 0.05;
const MAX_WEIGHT: f32 = 20.0;

/// The whole dock layout: per edge its groups and which one shows, the
/// floating panels, plus per-panel settings. Only the persisted layout lives
/// here; transient drag/hover state is app state (see `update::mod`) so it is
/// skipped by serialization.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DockState {
    /// Groups on the left edge, in icon-strip order.
    #[serde(deserialize_with = "edge_from_reprs")]
    pub left: Vec<DockGroup>,
    /// Groups on the right edge, in icon-strip order.
    #[serde(deserialize_with = "edge_from_reprs")]
    pub right: Vec<DockGroup>,
    /// The group each edge shows (left, right).
    pub shown: (usize, usize),
    /// Auto-hide per edge (left, right): the edge shows only its icon strip
    /// until an icon is hovered.
    pub auto_hide: (bool, bool),
    /// Folded per edge (left, right): a click on the icon of the group an
    /// edge shows puts its pallets away to the icon strip, and a click on
    /// any of its icons brings them back. An edge that auto-hides ignores
    /// it.
    pub folded: (bool, bool),
    /// Floating panels, back → front.
    pub floating: Vec<FloatPanel>,
    /// Per-panel settings, keyed by `PanelId`: the width a pallet floats at
    /// (and starts a new group with) and its floating auto-hide.
    #[serde(with = "panel_keyed")]
    pub panels: BTreeMap<PanelId, DockPanel>,
    /// Desktop: pallets shown in a window of their own, and where that window
    /// was. Out of the layout above while they are here.
    #[serde(with = "panel_keyed")]
    pub detached: BTreeMap<PanelId, crate::ui::dock::WindowPlacement>,
    /// Desktop: where each dialog's window of its own last was, by dialog
    /// name.
    pub tool_windows: BTreeMap<String, crate::ui::dock::WindowPlacement>,
    /// What the icon strips show per pallet: its icon, its icon and name,
    /// or its name. Older configs stored `strip_labels: bool` (`true` reads
    /// as icons and names).
    #[serde(alias = "strip_labels", deserialize_with = "strip_names_compat")]
    pub strip_names: StripNames,
    /// Pallets with no setting of their own that were open when the
    /// settings were saved; they open again on the next start (#4738).
    #[serde(with = "panel_keyed")]
    pub reopen: BTreeMap<PanelId, bool>,
    /// The number each plugin panel has in this layout, by panel id, so its
    /// place is found again whatever order the panels register in. Empty in
    /// settings from before it was stored: the numbers then go by order once
    /// more.
    pub plugin_panels: BTreeMap<String, u32>,
}

/// A map keyed by pallet, written with string keys: a plugin pallet's
/// `Plugin(n)` is not a string on its own, and JSON refuses any other key,
/// which made the whole settings file fail to save (#4196). It is written as
/// `"plugin:n"`; a key this build does not know is dropped on reading.
mod panel_keyed {
    use super::PanelId;
    use serde::de::IntoDeserializer;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::BTreeMap;

    fn key(id: PanelId) -> String {
        match id {
            PanelId::Plugin(n) => format!("plugin:{n}"),
            _ => serde_json::to_value(id).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default(),
        }
    }

    pub fn serialize<S: Serializer, V: Serialize>(map: &BTreeMap<PanelId, V>, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(map.iter().map(|(id, v)| (key(*id), v)))
    }

    pub fn deserialize<'de, D: Deserializer<'de>, V: Deserialize<'de>>(d: D) -> Result<BTreeMap<PanelId, V>, D::Error> {
        let raw = BTreeMap::<String, V>::deserialize(d)?;
        Ok(raw
            .into_iter()
            .filter_map(|(k, v)| {
                let id = match k.strip_prefix("plugin:") {
                    Some(n) => PanelId::Plugin(n.parse().ok()?),
                    None => {
                        let de: serde::de::value::StrDeserializer<serde::de::value::Error> = k.as_str().into_deserializer();
                        PanelId::deserialize(de).ok()?
                    }
                };
                Some((id, v))
            })
            .collect())
    }
}

/// What a palette strip shows for each pallet. Names read upward on both
/// edges.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StripNames {
    /// The icon alone.
    #[default]
    Icons,
    /// The icon, with the name above it.
    IconsAndNames,
    /// The name alone.
    NamesOnly,
}

impl StripNames {
    /// The strip shows the pallet's icon.
    pub fn icons(self) -> bool {
        !matches!(self, StripNames::NamesOnly)
    }

    /// The strip shows the pallet's name.
    pub fn names(self) -> bool {
        !matches!(self, StripNames::Icons)
    }
}

/// Read [`StripNames`], or the old `strip_labels: bool`.
fn strip_names_compat<'de, D>(de: D) -> Result<StripNames, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Repr {
        Old(bool),
        New(StripNames),
    }
    Ok(match Repr::deserialize(de)? {
        Repr::Old(true) => StripNames::IconsAndNames,
        Repr::Old(false) => StripNames::Icons,
        Repr::New(names) => names,
    })
}

impl Default for DockState {
    fn default() -> Self {
        Self {
            left: vec![DockGroup::single(PanelId::Properties)],
            right: vec![DockGroup::single(PanelId::BlockPalette)],
            shown: (0, 0),
            auto_hide: (false, false),
            folded: (false, false),
            floating: Vec::new(),
            panels: BTreeMap::new(),
            detached: BTreeMap::new(),
            tool_windows: BTreeMap::new(),
            strip_names: StripNames::Icons,
            reopen: BTreeMap::new(),
            plugin_panels: BTreeMap::new(),
        }
    }
}

/// The fields of [`DockState`] that say where the pallets are, which a
/// workspace keeps.
pub const LAYOUT_FIELDS: [&str; 6] = [
    "left",
    "right",
    "shown",
    "folded",
    "auto_hide",
    "floating",
];

impl DockState {
    /// The default layout with this one's plugin panels where they are:
    /// what the settings keep, since a workspace does not name them. `None`
    /// while no plugin panel has a place.
    pub fn with_plugin_places_only(&self) -> Option<DockState> {
        let is_plugin = |id: &PanelId| matches!(id, PanelId::Plugin(_));
        let mut out = DockState::default();
        let mut any = false;
        for side in [DockSide::Left, DockSide::Right] {
            for (index, group) in self.groups(side).iter().enumerate() {
                let (panels, weights): (Vec<PanelId>, Vec<f32>) = group
                    .panels
                    .iter()
                    .zip(&group.weights)
                    .filter(|(id, _)| is_plugin(id))
                    .map(|(id, weight)| (*id, *weight))
                    .unzip();
                if panels.is_empty() {
                    continue;
                }
                any = true;
                let groups = out.groups_mut(side);
                let index = index.min(groups.len());
                groups.insert(
                    index,
                    DockGroup {
                        panels,
                        weights,
                        width: group.width,
                    },
                );
            }
        }
        out.floating = self
            .floating
            .iter()
            .filter(|float| is_plugin(&float.id))
            .cloned()
            .collect();
        (any || !out.floating.is_empty()).then_some(out)
    }

    /// The groups on `side`, in icon-strip order.
    pub fn groups(&self, side: DockSide) -> &[DockGroup] {
        match side {
            DockSide::Left => &self.left,
            DockSide::Right => &self.right,
        }
    }

    fn groups_mut(&mut self, side: DockSide) -> &mut Vec<DockGroup> {
        match side {
            DockSide::Left => &mut self.left,
            DockSide::Right => &mut self.right,
        }
    }

    /// The group `side` shows (it may hold no open pallet; see the app's
    /// `dock_shown_group` for the one actually drawn).
    pub fn shown(&self, side: DockSide) -> usize {
        match side {
            DockSide::Left => self.shown.0,
            DockSide::Right => self.shown.1,
        }
    }

    /// Make group `gi` the one `side` shows. Returns whether it changed.
    pub fn show_group(&mut self, side: DockSide, gi: usize) -> bool {
        let slot = match side {
            DockSide::Left => &mut self.shown.0,
            DockSide::Right => &mut self.shown.1,
        };
        let changed = *slot != gi;
        *slot = gi;
        changed
    }

    /// Show the group holding `id`. Returns whether the shown group changed.
    pub fn show_group_of(&mut self, id: PanelId) -> bool {
        match self.location(id) {
            Some((side, gi)) => self.show_group(side, gi),
            None => false,
        }
    }

    /// Guarantee every known `PanelId` has a settings entry, so rendering and
    /// resize never hit a missing configuration. Also a cheap heal for configs
    /// written by an older version (or edited by hand): a panel placed twice
    /// keeps only its first placement, and one in a window of its own none.
    pub fn ensure_settings(&mut self) {
        for id in PanelId::ALL {
            self.panels
                .entry(id)
                .or_insert_with(|| DockPanel::for_id(id));
        }
        // A pallet in a window of its own has no place in the main window. The
        // settings file leaves the docked places to the workspace, so the
        // default ones stand here, with Properties docked.
        let mut seen: std::collections::BTreeSet<PanelId> = self.detached.keys().copied().collect();
        for side in [DockSide::Left, DockSide::Right] {
            let groups = self.groups_mut(side);
            for g in groups.iter_mut() {
                g.heal();
                (g.panels, g.weights) = g
                    .panels
                    .iter()
                    .zip(&g.weights)
                    .filter(|(id, _)| seen.insert(**id))
                    .map(|(id, w)| (*id, *w))
                    .unzip();
            }
            groups.retain(|g| !g.panels.is_empty());
            let len = groups.len();
            let shown = self.shown(side).min(len.saturating_sub(1));
            self.show_group(side, shown);
        }
        // These two were wide toolbars: a place kept from then is dropped, so
        // they open docked at the edge, as wide as the other pallets.
        for id in [PanelId::ParcelLayoutTools, PanelId::GradingTools] {
            let settings = self.panels.entry(id).or_insert_with(|| DockPanel::for_id(id));
            if settings.width > id.max_width() {
                settings.width = id.default_width();
            }
            self.floating.retain(|f| f.id != id || f.w <= id.max_width());
        }
        self.floating.retain(|f| seen.insert(f.id));
        self.floating.iter_mut().for_each(FloatPanel::heal);
        // "Allow docking" used to live on the floating placement.
        let legacy: Vec<PanelId> = self
            .floating
            .iter_mut()
            .filter_map(|f| std::mem::take(&mut f.legacy_no_docking).then_some(f.id))
            .collect();
        for id in legacy {
            self.set_docking(id, false);
        }
        self.forget_unnamed_plugin_panels();
    }

    /// The number plugin panel `panel_id` gets when it registers: the one it
    /// had, else the lowest that is neither `taken` nor another panel's.
    pub fn plugin_panel_number(&self, panel_id: &str, taken: impl Fn(u32) -> bool) -> u32 {
        if let Some(&number) = self.plugin_panels.get(panel_id) {
            if !taken(number) {
                return number;
            }
        }
        let mut number = 1;
        while taken(number) || self.plugin_panels.values().any(|used| *used == number) {
            number += 1;
        }
        number
    }

    /// Once the layout names its plugin panels, drop the places of the ones
    /// it does not name: a new panel would open in another panel's place.
    fn forget_unnamed_plugin_panels(&mut self) {
        if self.plugin_panels.is_empty() {
            return;
        }
        let named: std::collections::BTreeSet<u32> = self.plugin_panels.values().copied().collect();
        let keep = |id: &PanelId| !matches!(id, PanelId::Plugin(n) if !named.contains(n));
        let placed = self.left.iter().chain(&self.right).flat_map(|g| g.panels.iter().copied());
        let unnamed: Vec<PanelId> = placed
            .chain(self.floating.iter().map(|f| f.id))
            .filter(|id| !keep(id))
            .collect();
        for id in unnamed {
            self.detach(id);
        }
        self.panels.retain(|id, _| keep(id));
        self.detached.retain(|id, _| keep(id));
    }

    /// The edge `id` docks on when it has no place yet: a plugin panel on
    /// the one with Properties, everything else (and a plugin panel while
    /// Properties is not docked) on the right.
    pub fn default_side(&self, id: PanelId) -> DockSide {
        match id {
            PanelId::Plugin(_) => self
                .location(PanelId::Properties)
                .map_or(DockSide::Right, |(side, _)| side),
            _ => DockSide::Right,
        }
    }

    /// Stack `id` under Properties in its group (or dock it at the end of
    /// the left edge) unless it already has a place, which is then kept.
    pub fn dock_below_properties(&mut self, id: PanelId) {
        if self.is_placed(id) {
            return;
        }
        match self.location(PanelId::Properties) {
            Some((side, group)) => {
                let index = self.groups(side)[group].panels.len();
                self.join_group(id, side, group, index);
            }
            None => {
                self.dock(id, DockSide::Left, usize::MAX);
            }
        }
    }

    /// Where (if anywhere) a panel is docked: its side and group index.
    pub fn location(&self, id: PanelId) -> Option<(DockSide, usize)> {
        for side in [DockSide::Left, DockSide::Right] {
            if let Some(i) = self
                .groups(side)
                .iter()
                .position(|g| g.panels.contains(&id))
            {
                return Some((side, i));
            }
        }
        None
    }

    /// The floating placement of `id`, if it floats.
    pub fn float_rect(&self, id: PanelId) -> Option<FloatPanel> {
        self.floating.iter().find(|f| f.id == id).copied()
    }

    /// Whether `id` has a place in the layout (docked or floating). A panel
    /// without one is docked on its [`Self::default_side`] when it is opened.
    pub fn is_placed(&self, id: PanelId) -> bool {
        self.location(id).is_some() || self.float_rect(id).is_some()
    }

    pub fn settings(&self, id: PanelId) -> DockPanel {
        self.panels
            .get(&id)
            .copied()
            .unwrap_or_else(|| DockPanel::for_id(id))
    }

    /// Docked width for `id`, clamped to sane bounds.
    pub fn width(&self, id: PanelId, win_w: f32) -> f32 {
        on_screen_width(self.settings(id).width, id.max_width(), win_w)
    }

    /// The floating auto-hide flag of `id` (a docked pallet follows its
    /// edge instead; see [`Self::auto_hides`]).
    pub fn auto_collapse(&self, id: PanelId) -> bool {
        self.settings(id).auto_collapse
    }

    /// Whether `side` auto-hides; in a narrow window both do, as a pallet
    /// beside the drawing would leave it no room.
    pub fn edge_auto_hide(&self, side: DockSide) -> bool {
        crate::ui::narrow()
            || match side {
                DockSide::Left => self.auto_hide.0,
                DockSide::Right => self.auto_hide.1,
            }
    }

    /// Whether `side` is folded to its icon strip.
    pub fn folded(&self, side: DockSide) -> bool {
        match side {
            DockSide::Left => self.folded.0,
            DockSide::Right => self.folded.1,
        }
    }

    /// Fold `side` to its icon strip, or unfold it. Returns whether it
    /// changed.
    pub fn set_folded(&mut self, side: DockSide, on: bool) -> bool {
        let slot = match side {
            DockSide::Left => &mut self.folded.0,
            DockSide::Right => &mut self.folded.1,
        };
        let changed = *slot != on;
        *slot = on;
        changed
    }

    /// Whether `id` auto-hides where it is: by its edge's setting when
    /// docked, by its own when floating.
    pub fn auto_hides(&self, id: PanelId) -> bool {
        match self.location(id) {
            Some((side, _)) => self.edge_auto_hide(side),
            None => self.auto_collapse(id),
        }
    }

    /// Make `side` auto-hide, or not. Returns whether it changed.
    pub fn set_edge_auto_hide(&mut self, side: DockSide, on: bool) -> bool {
        let slot = match side {
            DockSide::Left => &mut self.auto_hide.0,
            DockSide::Right => &mut self.auto_hide.1,
        };
        let changed = *slot != on;
        *slot = on;
        changed
    }

    /// Flip auto-hide where `id` is: its whole edge when docked, the pallet
    /// itself when floating. Returns the new state.
    pub fn toggle_auto_hide(&mut self, id: PanelId) -> bool {
        let on = !self.auto_hides(id);
        match self.location(id) {
            Some((DockSide::Left, _)) => self.auto_hide.0 = on,
            Some((DockSide::Right, _)) => self.auto_hide.1 = on,
            None => self.set_auto_collapse(id, on),
        }
        // Either way the edge is no longer folded.
        if let Some((side, _)) = self.location(id) {
            self.set_folded(side, false);
        }
        on
    }

    pub fn set_auto_collapse(&mut self, id: PanelId, on: bool) {
        let entry = self
            .panels
            .entry(id)
            .or_insert_with(|| DockPanel::for_id(id));
        entry.auto_collapse = on;
    }

    /// Group `group`'s docked width: its own once sized, else the widest of
    /// its pallets' own widths. A group that no longer exists reads as the
    /// minimum width.
    pub fn group_width(&self, side: DockSide, group: usize) -> f32 {
        let Some(g) = self.groups(side).get(group) else {
            return DOCK_MIN_W;
        };
        if g.width > 0.0 {
            return g.width;
        }
        g.panels
            .iter()
            .map(|id| self.settings(*id).width)
            .fold(DOCK_MIN_W, f32::max)
    }

    /// The widest group `group` may be: the most any of its pallets allows.
    fn group_max_width(&self, side: DockSide, group: usize) -> f32 {
        self.groups(side)
            .get(group)
            .into_iter()
            .flat_map(|g| g.panels.iter())
            .map(|id| id.max_width())
            .fold(DOCK_MIN_W, f32::max)
    }

    /// Group `group`'s on-screen width in a `win_w` wide window, clamped like
    /// [`Self::width`].
    pub fn group_width_px(&self, side: DockSide, group: usize, win_w: f32) -> f32 {
        on_screen_width(
            self.group_width(side, group),
            self.group_max_width(side, group),
            win_w,
        )
    }

    /// Size group `group` on `side`, clamped.
    pub fn set_group_width(&mut self, side: DockSide, group: usize, width: f32) {
        let max = self.group_max_width(side, group);
        if let Some(g) = self.groups_mut(side).get_mut(group) {
            g.width = width.clamp(DOCK_MIN_W, max);
        }
    }

    /// Give group `group` the widest default width of its pallets.
    pub fn reset_group_width(&mut self, side: DockSide, group: usize) {
        let width = self
            .groups(side)
            .get(group)
            .into_iter()
            .flat_map(|g| g.panels.iter())
            .map(|id| id.default_width())
            .fold(DOCK_MIN_W, f32::max);
        self.set_group_width(side, group, width);
    }

    /// Take pallet `id` out of the layout into a window of its own at
    /// `placement`. It stays out until it comes back (`detached` cleared).
    pub fn separate(&mut self, id: PanelId, placement: crate::ui::dock::WindowPlacement) {
        self.detach(id);
        self.detached.insert(id, placement);
    }

    /// Whether pallet `id` is in a window of its own.
    pub fn is_separate(&self, id: PanelId) -> bool {
        self.detached.contains_key(&id)
    }

    /// Take `id` out of the layout. Returns the group it left, its position
    /// and weight there, and whether the group disappeared (it held nothing
    /// else).
    fn detach(&mut self, id: PanelId) -> Option<(DockSide, usize, usize, f32, bool)> {
        self.floating.retain(|f| f.id != id);
        let (side, gi) = self.location(id)?;
        let (pos, weight) = self.groups_mut(side)[gi].remove(id)?;
        if !self.groups(side)[gi].panels.is_empty() {
            return Some((side, gi, pos, weight, false));
        }
        self.groups_mut(side).remove(gi);
        self.after_group_removed(side, gi);
        Some((side, gi, pos, weight, true))
    }

    /// Group `gi` was taken off `side`: keep showing the same group, or its
    /// neighbour when the shown group itself went away.
    fn after_group_removed(&mut self, side: DockSide, gi: usize) {
        let shown = self.shown(side);
        if shown > gi || (shown == gi && shown > 0 && shown >= self.groups(side).len()) {
            self.show_group(side, shown - 1);
        }
    }

    /// Put `groups` first on `side`, in order: their pallets leave where
    /// they are (another group, the other side, floating); the side's
    /// other groups follow. A pallet in a window of its own stays there.
    /// The first group shows.
    pub fn place_groups(&mut self, side: DockSide, groups: Vec<DockGroup>) {
        let mut placed = Vec::new();
        for mut group in groups {
            let (panels, weights): (Vec<PanelId>, Vec<f32>) = group
                .panels
                .iter()
                .zip(&group.weights)
                .filter(|(id, _)| !self.is_separate(**id))
                .map(|(id, w)| (*id, *w))
                .unzip();
            for id in &panels {
                self.detach(*id);
            }
            if panels.is_empty() {
                continue;
            }
            group.panels = panels;
            group.weights = weights;
            placed.push(group);
        }
        self.groups_mut(side).splice(0..0, placed);
        self.show_group(side, 0);
    }

    /// Dock `id` as a new group of its own on `side` at insertion `index`
    /// (0 = first, `len` = last), counted before the move, and show it.
    /// Returns whether the layout changed.
    pub fn dock(&mut self, id: PanelId, side: DockSide, index: usize) -> bool {
        if self.is_separate(id) {
            return false;
        }
        let before = self.clone();
        let mut index = index;
        if let Some((old_side, old_gi, _, _, removed)) = self.detach(id) {
            if old_side == side && removed && old_gi < index {
                index -= 1;
            }
        }
        let groups = self.groups_mut(side);
        let index = index.min(groups.len());
        groups.insert(index, DockGroup::single(id));
        self.show_group(side, index);
        self.set_folded(side, false);
        *self != before
    }

    /// Stack `id` into group `group` on `side` at position `index` (0 = top,
    /// `len` = bottom), both counted before the move, and show the group. A
    /// pallet already in the group moves within it; the group keeps its
    /// width. Returns whether the layout changed.
    pub fn join_group(&mut self, id: PanelId, side: DockSide, group: usize, index: usize) -> bool {
        if self.is_separate(id) || group >= self.groups(side).len() {
            return false;
        }
        // A pallet alone in its group has nowhere to move within it (and
        // detaching it would remove the group being joined).
        if self.groups(side)[group].panels == [id] {
            return self.show_group(side, group) | self.set_folded(side, false);
        }
        let before = self.clone();
        let mut group = group;
        let mut index = index;
        let mut weight = self.groups(side)[group].mean_weight();
        if let Some((old_side, old_gi, pos, w, removed)) = self.detach(id) {
            if old_side == side && old_gi == group {
                // Moving within the group keeps the pallet's height.
                weight = w;
                if pos < index {
                    index -= 1;
                }
            } else if old_side == side && removed && old_gi < group {
                group -= 1;
            }
        }
        self.groups_mut(side)[group].insert(index, id, weight);
        self.show_group(side, group);
        self.set_folded(side, false);
        *self != before
    }

    /// Move group `group` on `side` to insertion `index` on `to` (counted
    /// before the move) and show it there. Returns whether the layout changed.
    pub fn move_group(&mut self, side: DockSide, group: usize, to: DockSide, index: usize) -> bool {
        if group >= self.groups(side).len() {
            return false;
        }
        let mut index = index;
        if side == to {
            if index == group || index == group + 1 {
                return false;
            }
            if group < index {
                index -= 1;
            }
        }
        let g = self.groups_mut(side).remove(group);
        // Moving within an edge shows the moved group below anyway.
        if side != to {
            self.after_group_removed(side, group);
        }
        let dest = self.groups_mut(to);
        let index = index.min(dest.len());
        dest.insert(index, g);
        self.show_group(to, index);
        self.set_folded(to, false);
        true
    }

    /// Float `id` at `rect`, on top of the other floating panels.
    pub fn float(&mut self, rect: FloatPanel) -> bool {
        if self.is_separate(rect.id) {
            return false;
        }
        let before = self.clone();
        self.detach(rect.id);
        self.floating.push(rect);
        *self != before
    }

    /// Whether dragging pallet `id` may dock it ("Allow docking").
    pub fn docking(&self, id: PanelId) -> bool {
        self.settings(id).docking
    }

    pub fn set_docking(&mut self, id: PanelId, on: bool) {
        self.panels
            .entry(id)
            .or_insert_with(|| DockPanel::for_id(id))
            .docking = on;
    }

    /// Flip whether dragging pallet `id` may dock it. Returns the new state.
    pub fn toggle_docking(&mut self, id: PanelId) -> bool {
        let on = !self.docking(id);
        self.set_docking(id, on);
        on
    }

    /// Bring a floating panel to the front.
    pub fn raise_float(&mut self, id: PanelId) {
        if let Some(i) = self.floating.iter().position(|f| f.id == id) {
            let f = self.floating.remove(i);
            self.floating.push(f);
        }
    }

    /// Resize floating panel `id` by dragging `edge` (`dx`, `dy`) from where
    /// it was at `start` (x, y, w, h), keeping it at least a usable size; a
    /// dragged left or top side moves the panel, never past the workspace's
    /// left or top, and the opposite side stays put.
    pub fn resize_float(
        &mut self,
        id: PanelId,
        edge: FloatEdge,
        start: (f32, f32, f32, f32),
        dx: f32,
        dy: f32,
    ) {
        let (x0, y0, w0, h0) = start;
        let Some(f) = self.floating.iter_mut().find(|f| f.id == id) else {
            return;
        };
        let max_w = id.max_width();
        if edge.left {
            f.w = (w0 - dx).min(x0 + w0).clamp(DOCK_MIN_W, max_w);
            f.x = (x0 + w0 - f.w).max(0.0);
        } else if edge.right {
            f.w = (w0 + dx).clamp(DOCK_MIN_W, max_w);
        }
        if edge.top {
            f.h = (h0 - dy).min(y0 + h0).max(FLOAT_MIN_H);
            f.y = (y0 + h0 - f.h).max(0.0);
        } else if edge.bottom {
            f.h = (h0 + dy).max(FLOAT_MIN_H);
        }
    }

    /// Move the boundary between pallets `upper` and `lower` of group
    /// `group` on `side` by `delta` weight units, keeping their combined
    /// share and each above `min_weight`.
    pub fn shift_split(
        &mut self,
        side: DockSide,
        group: usize,
        upper: usize,
        lower: usize,
        delta: f32,
        min_weight: f32,
    ) {
        let Some(g) = self.groups_mut(side).get_mut(group) else {
            return;
        };
        let w = &mut g.weights;
        if upper >= w.len() || lower >= w.len() || upper == lower {
            return;
        }
        let total = w[upper] + w[lower];
        let min = min_weight.clamp(MIN_WEIGHT, total * 0.5);
        let up = (w[upper] + delta).clamp(min, total - min);
        w[upper] = up;
        w[lower] = total - up;
    }

    /// Give every pallet of group `group` on `side` the same height again.
    pub fn reset_splits(&mut self, side: DockSide, group: usize) {
        if let Some(g) = self.groups_mut(side).get_mut(group) {
            g.weights.iter_mut().for_each(|w| *w = 1.0);
        }
    }
}

/// What the pointer is dragging in the dock, if anything.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DockDrag {
    /// Moving pallet `panel`, or with `group` that whole group (`panel` is
    /// then its first open pallet, used for the preview). Nothing moves
    /// until the pointer has travelled past the drag threshold from
    /// `origin`; from then on `target` is where it would land and `grab` the
    /// pointer's offset from the dragged frame's top-left corner.
    Move {
        panel: PanelId,
        group: Option<(DockSide, usize)>,
        origin: Option<iced::Point>,
        target: Option<DropTarget>,
        grab: iced::Vector,
        /// The side a floating landing puts the title bar on (set once the
        /// drag starts).
        bar: DockSide,
        /// Which window sees the pointer.
        source: DragSource,
    },
    /// Sizing the width of docked `panel`'s group.
    Width(PanelId),
    /// Moving the splitter between pallets `upper` and `lower` of a group.
    Split {
        side: DockSide,
        group: usize,
        upper: usize,
        lower: usize,
    },
    /// Sizing floating `panel` by `edge`, from its place `start` (x, y, w,
    /// h) when the pointer was first seen at `origin`.
    FloatSize {
        panel: PanelId,
        edge: FloatEdge,
        start: (f32, f32, f32, f32),
        origin: Option<iced::Point>,
    },
    /// Sizing a Layer Manager column: the Name column (`None`) or another.
    LayerColumn(Option<crate::ui::window::layers::LayerSortCol>),
    /// Sizing a Layer Walk column: 0 the name, 1 the object count.
    WalkColumn(usize),
    /// Moving the floating Quick Properties panel.
    QuickProperties,
    /// Moving the tooltip with an object's properties.
    Rollover,
}

/// The pallet being moved, the group if a whole group moves, and where it
/// would land.
pub type Movement = (PanelId, Option<(DockSide, usize)>, Option<DropTarget>);

impl DockDrag {
    /// Start moving `panel` (a whole group with `group`).
    pub fn moving(panel: PanelId, group: Option<(DockSide, usize)>) -> Self {
        DockDrag::Move {
            panel,
            group,
            origin: None,
            target: None,
            grab: iced::Vector::new(0.0, 0.0),
            bar: DockSide::Left,
            source: DragSource::Workspace,
        }
    }

    /// Start moving pallet `panel` by the title bar of its window of its own
    /// `window`, which stood at `start` (physical px). With `system` the
    /// window manager moves the window on the first motion and nothing docks
    /// (native Wayland, macOS: see `can_drag_dock`).
    pub fn moving_window(
        panel: PanelId,
        window: iced::window::Id,
        start: iced::Point,
        start_scale: f32,
        system: bool,
    ) -> Self {
        DockDrag::Move {
            panel,
            group: None,
            origin: None,
            target: None,
            grab: iced::Vector::new(0.0, 0.0),
            bar: DockSide::Left,
            source: DragSource::OwnWindow {
                window,
                start,
                start_scale,
                grab: None,
                system,
                torn_out: false,
                os_moved: false,
            },
        }
    }

    /// The window of its own a pallet is being dragged by, if any.
    pub fn own_window(&self) -> Option<iced::window::Id> {
        match *self {
            DockDrag::Move {
                source: DragSource::OwnWindow { window, .. },
                ..
            } => Some(window),
            _ => None,
        }
    }

    /// The pallet being moved, the group if a whole group moves, and where
    /// it would land (once past the drag threshold).
    pub fn movement(&self) -> Option<Movement> {
        match *self {
            DockDrag::Move {
                panel,
                group,
                target,
                ..
            } => Some((panel, group, target)),
            _ => None,
        }
    }
}

/// Which window sees the pointer of a pallet drag.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DragSource {
    /// The main window's workspace (points in workspace space).
    Workspace,
    /// A pallet's window of its own, which follows the pointer; points come
    /// in that window's logical space (see `dock_window_drag_move`).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    OwnWindow {
        window: iced::window::Id,
        /// Where the window stood when the drag began (physical px): Esc
        /// puts it back there.
        start: iced::Point,
        /// The scale of the window's screen then: on macOS, whose screens
        /// share one space in points, `start` means points × this scale.
        start_scale: f32,
        /// The pointer's offset in the window (logical px), from its first
        /// motion on.
        grab: Option<iced::Vector>,
        /// The window manager moves the window; nothing docks.
        system: bool,
        /// Torn out of the main window by a drag that began there: the main
        /// window still has the pointer, and feeds it.
        torn_out: bool,
        /// Windows: the system's move loop moves the window (with its
        /// snapping and Snap Layouts); its move events drive the drop
        /// target, and the release it posts lands it.
        os_moved: bool,
    },
}

/// Where a dragged panel lands on release.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DropTarget {
    /// A new group on `side` at insertion `index` (0 = first, len = last).
    Edge { side: DockSide, index: usize },
    /// Stacked into group `group` on `side` at position `index` (counted
    /// before the move; 0 = top).
    Join {
        side: DockSide,
        group: usize,
        index: usize,
    },
    /// Floating with its top-left corner at (`x`, `y`) and its title bar on
    /// `bar`.
    Float { x: f32, y: f32, bar: DockSide },
}

/// Split `avail` pixels of height between stacked pallets of `weights`,
/// returning each one's `(top, bottom)`.
pub fn slot_spans(weights: &[f32], avail: f32) -> Vec<(f32, f32)> {
    let total: f32 = weights.iter().sum();
    if total <= 0.0 {
        return Vec::new();
    }
    let mut y = 0.0;
    weights
        .iter()
        .map(|w| {
            let top = y;
            y += avail * w / total;
            (top, y)
        })
        .collect()
}

/// Integer share for iced's `FillPortion` from a pallet's weight.
pub fn portion(weight: f32) -> u16 {
    (weight * 1000.0).round().clamp(1.0, u16::MAX as f32) as u16
}

/// `width` clamped to what fits on screen: at least [`DOCK_MIN_W`], at most
/// `max` and 45 % of a `win_w` wide window.
fn on_screen_width(width: f32, max: f32, win_w: f32) -> f32 {
    width.clamp(DOCK_MIN_W, max.min(win_w * 0.75).max(DOCK_MIN_W))
}

/// Where a panel floats, and how high it is, when its workspace gives no
/// frame.
pub const FLOAT_AT: (f32, f32) = (300.0, 160.0);
pub const FLOAT_H: f32 = 420.0;

/// Smallest docked width a panel may be dragged or sized to.
pub const DOCK_MIN_W: f32 = 200.0;
/// Largest docked width a panel may be dragged or sized to.
pub const DOCK_MAX_W: f32 = 600.0;
/// Width of the band along an empty edge that docks a dragged panel there.
pub const DOCK_EDGE_ZONE: f32 = 48.0;
/// Width of the grab band that sizes a docked group: over the drawing's
/// edge beside the group (or, on an auto-hiding edge, beside the revealed
/// group), taking no room of its own.
pub const DOCK_DIVIDER_W: f32 = 5.0;
/// Width of a floating panel's vertical title bar: 22 px and the 1 px dark
/// line parting it from the panel.
pub const DOCK_FLOAT_BAR_W: f32 =
    crate::ui::style::kit_metrics::FLOAT_BAR_W + crate::ui::style::kit_metrics::LINE;
/// Width of an edge's vertical icon strip: its light part and the 1 px
/// edge line on the palette side.
pub const DOCK_STRIP_W: f32 = crate::ui::style::kit_metrics::STRIP_W;

/// The tint over the place a dragged palette or toolbar will dock.
pub fn drop_tint(theme: &iced::Theme) -> iced::Color {
    crate::ui::style::chrome::lit(theme).scale_alpha(0.35)
}
/// Height of one pallet icon in the strip.
pub const STRIP_CELL_H: f32 = crate::ui::style::kit_metrics::STRIP_CELL_H;
/// Size of a pallet icon in the strip.
pub const RAIL_ICON: f32 = crate::ui::style::kit_metrics::STRIP_ICON;
/// Text size of a strip tab's name (shown in capitals).
pub const STRIP_LABEL_SIZE: f32 = crate::ui::style::text::UI;
/// Height of the + button below a strip's groups.
pub const STRIP_PLUS_H: f32 = crate::ui::style::kit_metrics::STRIP_PLUS_H;
/// Room above a group's first icon and below its last, inside those cells.
pub const STRIP_PAD: f32 = crate::ui::style::kit_metrics::STRIP_GROUP_PAD;
/// Line between groups.
pub const STRIP_DIVIDER_H: f32 = crate::ui::style::kit_metrics::LINE;
/// Space between the last group and the + button.
pub const STRIP_PLUS_GAP: f32 = crate::ui::style::kit_metrics::STRIP_GROUP_PAD;
/// Width of the band along a group's window-side edge that drags the whole
/// group (the icons drag single pallets). Narrow, so a press meant for a
/// tab does not catch it.
pub const STRIP_GRIP_W: f32 = 4.0;
/// How long the pointer rests on a group grip before it lights: passing
/// over it on the way to a tab leaves it dark.
pub const GRIP_LIT_DELAY: std::time::Duration = std::time::Duration::from_millis(400);
/// How far the "new group" zone around a divider reaches into the icons on
/// either side.
const STRIP_NEW_GROUP_SLOP: f32 = 4.0;

/// Where one group sits in an edge's icon strip, top to bottom.
#[derive(Debug, Clone, PartialEq)]
pub struct StripGroup {
    /// Group index on the edge.
    pub group: usize,
    /// Top of the group's row (just below the divider above it).
    pub top: f32,
    /// Top of the group's first icon.
    pub icons_top: f32,
    /// Height of each open pallet's tab, top to bottom.
    pub cells: Vec<f32>,
}

impl StripGroup {
    /// Top of the tab at `index` (the bottom of the last one past the end).
    pub fn cell_top(&self, index: usize) -> f32 {
        self.icons_top + self.cells.iter().take(index).sum::<f32>()
    }

    /// Bottom of the group's last icon.
    pub fn icons_bottom(&self) -> f32 {
        self.cell_top(self.cells.len())
    }

    /// Bottom of the group's row (where its divider starts).
    pub fn bottom(&self) -> f32 {
        self.icons_bottom() + STRIP_PAD
    }
}

/// Lay out the icon strip for `groups` = (group index, tab height of each
/// open pallet), returning each group's place and the top of the + button
/// below them.
pub fn strip_layout(groups: &[(usize, Vec<f32>)]) -> (Vec<StripGroup>, f32) {
    let mut y = 0.0;
    let placed = groups
        .iter()
        .map(|(group, cells)| {
            let g = StripGroup {
                group: *group,
                top: y,
                icons_top: y + STRIP_PAD,
                cells: cells.clone(),
            };
            y = g.bottom() + STRIP_DIVIDER_H;
            g
        })
        .collect();
    (placed, y + STRIP_PLUS_GAP)
}

/// Where the + button goes for a natural top of `plus_top` on a strip
/// `strip_h` tall: below the tabs, or pinned to the strip's end when the tabs
/// overflow it. A strip not measured yet (`strip_h` 0) is left alone.
pub fn strip_plus_top(plus_top: f32, strip_h: f32) -> f32 {
    if strip_h <= 0.0 {
        return plus_top;
    }
    plus_top.min((strip_h - STRIP_PLUS_H - STRIP_PLUS_GAP).max(STRIP_PLUS_GAP))
}

/// Top of a menu `menu_h` tall wanted at `y`, kept on a strip `strip_h` tall.
pub fn strip_menu_top(y: f32, menu_h: f32, strip_h: f32) -> f32 {
    if strip_h <= 0.0 {
        return y;
    }
    y.min(strip_h - menu_h).max(0.0)
}

/// Length of a pallet's tab in the strip: the icon cell alone, or with
/// names, the name (in capitals, read upward) above the icon, or the name
/// alone, with equal room above and below.
pub fn strip_tab_h(title: &str, names: StripNames) -> f32 {
    use crate::ui::style::kit_metrics as km;
    if !names.names() {
        return STRIP_CELL_H;
    }
    let name =
        crate::ui::style::text_metrics::width(&title.to_uppercase(), STRIP_LABEL_SIZE, false)
            .ceil();
    let icon = if names.icons() {
        km::STRIP_ICON + km::STRIP_NAME_GAP
    } else {
        0.0
    };
    2.0 * km::STRIP_NAME_PAD + icon + name
}

/// What a dragged pallet released at height `y` over the icon strip joins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripHit {
    /// A new group before group `group`; `None` = after the last group.
    NewGroup(Option<usize>),
    /// Join group `group`, at position `index` among its open pallets.
    Join { group: usize, index: usize },
}

/// Classify a pointer at strip height `y`: on a divider (or the gap above
/// the first group) starts a new group there, over a group's icons joins it
/// between the nearest icons, below every group starts a new last group.
pub fn strip_hit(y: f32, layout: &[StripGroup]) -> StripHit {
    for g in layout {
        if y < g.icons_top + STRIP_NEW_GROUP_SLOP {
            return StripHit::NewGroup(Some(g.group));
        }
        if y < g.icons_bottom() - STRIP_NEW_GROUP_SLOP {
            // The tab boundary nearest the pointer.
            let index = (0..=g.cells.len())
                .min_by(|&a, &b| {
                    (g.cell_top(a) - y)
                        .abs()
                        .total_cmp(&(g.cell_top(b) - y).abs())
                })
                .unwrap_or(0);
            return StripHit::Join {
                group: g.group,
                index,
            };
        }
    }
    StripHit::NewGroup(None)
}

// ── Shared panel chrome ─────────────────────────────────────────────────

use crate::ui::message::Message;
use iced::widget::{button, container, mouse_area, row, text, tooltip, Space};
use iced::{Background, Element, Length, Theme};

/// How a panel is framed where it is shown, passed to its view so the shared
/// chrome can adapt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Chrome {
    /// The panel auto-collapses (its pin is on).
    pub auto_collapse: bool,
    /// The panel floats; its title lives in the vertical side bar drawn by
    /// the floating frame instead of the horizontal title bar.
    pub floating: bool,
    /// The pointer is over the title bar, which shows its pin and close.
    pub title_hovered: bool,
}

/// The row every docked panel starts with: its title, the auto-collapse pin
/// and close. Pressing the row starts re-docking the panel. A floating panel
/// gets nothing here: its frame draws a vertical title bar beside it.
pub fn title_bar<'a>(id: PanelId, title: String, chrome: Chrome) -> Element<'a, Message> {
    title_bar_with(id, title, chrome, None)
}

/// [`title_bar`] with a pallet's own control (its ☰ menu button) before the
/// close. Every palette uses this one bar: 23 px on the surface, the
/// title in 13 px capitals, the ☰ menu and close always shown, pin
/// (auto-hide) and detach only while the bar is hovered. The pin stands
/// upright while docked and lies turned 90° while the palette auto-hides. A
/// floating pallet has no title bar, so the control then sits alone at the
/// top right.
pub fn title_bar_with<'a>(
    id: PanelId,
    title: String,
    chrome: Chrome,
    extra: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    use crate::ui::style::{chrome as tokens, kit_metrics as km, text as ui_text};
    if chrome.floating {
        return match extra {
            Some(extra) => row![Space::new().width(Length::Fill), extra]
                .padding([km::TOOL_GAP, km::TOOL_GAP])
                .into(),
            None => Space::new().width(0).height(0).into(),
        };
    }
    // The title's line box is placed at a whole pixel so its capitals sit
    // centred on the bar, level with the buttons (centring the 16 px line
    // in the 23 px bar would land on a half pixel, above the middle).
    let title = container(
        text(title.to_uppercase())
            .size(ui_text::UI_TITLE)
            .line_height(ui_text::large_line())
            .wrapping(iced::widget::text::Wrapping::None)
            .style(|theme: &Theme| iced::widget::text::Style {
                color: Some(tokens::title_text(theme)),
            }),
    )
    .height(Length::Fixed(km::TITLE_H))
    .padding(iced::Padding::ZERO.top(km::TITLE_TEXT_TOP));
    let mut bar = row![title, Space::new().width(Length::Fill)]
        .height(Length::Fixed(km::TITLE_H))
        .padding(iced::Padding::ZERO.left(km::TITLE_PAD_X).right(TITLE_PAD_R))
        .align_y(iced::Center);
    if chrome.title_hovered {
        bar = bar.push(detach_button(id, tooltip::Position::Bottom));
        bar = bar.push(pin_button(
            id,
            chrome.auto_collapse,
            tooltip::Position::Bottom,
        ));
    }
    if let Some(extra) = extra {
        bar = bar.push(extra);
    }
    bar = bar.push(close_button(id, tooltip::Position::Bottom));
    mouse_area(
        container(bar)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(tokens::surface(theme))),
                ..Default::default()
            })
            .width(Length::Fill),
    )
    .on_press(Message::Dock(DockMsg::DockGrab(id)))
    .on_double_click(Message::Dock(DockMsg::FloatOut(id)))
    .on_enter(Message::Dock(DockMsg::TitleHover(id)))
    .on_exit(Message::Dock(DockMsg::TitleHoverEnd(id)))
    .interaction(iced::mouse::Interaction::Grab)
    .into()
}

/// Room after the last title-bar button.
const TITLE_PAD_R: f32 = 2.0;

/// The square button every title-bar control is: `icon` centred in a
/// `TITLE_BUTTON` square, lit by `chrome::hover` while hovered. Tab passes
/// over it: the first stop in a panel is in its content.
pub fn title_button<'a>(
    icon: Element<'a, Message>,
    message: Message,
) -> button::Button<'a, Message> {
    use crate::ui::style::{chrome as tokens, kit_metrics as km};
    button(container(icon).center(Length::Fill))
        .on_press(message)
        .focusable(false)
        .width(Length::Fixed(km::TITLE_BUTTON))
        .height(Length::Fixed(km::TITLE_BUTTON))
        .padding(0)
        .style(|theme: &Theme, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then(|| Background::Color(tokens::hover(theme))),
            text_color: tokens::text(theme),
            ..Default::default()
        })
}

/// A title-bar icon in the title-bar tint.
fn title_icon<'a>(art: &'static [u8]) -> Element<'a, Message> {
    title_icon_sized(art, crate::ui::style::kit_metrics::TITLE_ICON)
}

/// [`title_icon`] at `size`.
fn title_icon_sized<'a>(art: &'static [u8], size: f32) -> Element<'a, Message> {
    crate::ui::icons::tinted(art, size, crate::ui::style::chrome::title_text)
}

/// A tooltip on a title-bar button.
fn title_tip<'a>(
    content: impl Into<Element<'a, Message>>,
    tip: String,
    position: tooltip::Position,
) -> Element<'a, Message> {
    use crate::ui::style::{kit_metrics as km, text as ui_text};
    tooltip(
        content,
        text(tip)
            .size(ui_text::UI_SMALL)
            .line_height(ui_text::line()),
        position,
    )
    .gap(km::TOOL_GAP)
    .into()
}

/// The auto-hide pin: upright while docked, turned 90° while the palette
/// auto-hides.
pub fn pin_button<'a>(
    id: PanelId,
    auto_collapse: bool,
    tip: tooltip::Position,
) -> Element<'a, Message> {
    pin_button_sized(
        id,
        auto_collapse,
        tip,
        crate::ui::style::kit_metrics::TITLE_ICON,
    )
}

/// [`pin_button`] with an `icon`-sized pin (a floating palette's bar).
pub fn pin_button_sized<'a>(
    id: PanelId,
    auto_collapse: bool,
    tip: tooltip::Position,
    icon: f32,
) -> Element<'a, Message> {
    let art = if auto_collapse {
        crate::ui::icons::PIN_SIDE
    } else {
        crate::ui::icons::PIN
    };
    title_tip(
        title_button(
            title_icon_sized(art, icon),
            Message::Dock(DockMsg::AutoCollapseToggle(id)),
        ),
        crate::t!("Auto-hide").into_owned(),
        tip,
    )
}

/// Detach palette: a docked pallet floats over the drawing.
pub fn detach_button<'a>(id: PanelId, tip: tooltip::Position) -> Element<'a, Message> {
    // As a double-click on the bar: the pallet floats over the drawing,
    // from where a drag past the main window's edge takes it into a window
    // of its own.
    let detach = title_button(
        title_icon(crate::ui::icons::DETACH),
        Message::Dock(DockMsg::FloatOut(id)),
    );
    let detach = container(detach).id(iced::widget::Id::new(crate::ui::modal::DETACH_BUTTON_ID));
    title_tip(detach, crate::t!("Detach palette").into_owned(), tip)
}

/// The close button of a panel's title bar.
pub fn close_button<'a>(id: PanelId, tip: tooltip::Position) -> Element<'a, Message> {
    close_button_sized(id, tip, crate::ui::style::kit_metrics::TITLE_ICON)
}

/// [`close_button`] with an `icon`-sized cross (a floating palette's bar).
pub fn close_button_sized<'a>(
    id: PanelId,
    tip: tooltip::Position,
    icon: f32,
) -> Element<'a, Message> {
    title_tip(
        title_button(
            title_icon_sized(crate::ui::icons::CLOSE, icon),
            Message::Dock(DockMsg::Close(id)),
        ),
        crate::t!("Close").into_owned(),
        tip,
    )
}

/// A palette's ☰ menu button for its title bar (the `extra` of
/// [`title_bar_with`]).
pub fn menu_button<'a>(message: Message, tip: String) -> Element<'a, Message> {
    title_tip(
        title_button(title_icon(crate::ui::icons::MENU), message),
        tip,
        tooltip::Position::Bottom,
    )
}

/// The splitter between stacked palettes: a `SPLITTER_H` bar in
/// `surface_raised` with five grip dots centred, lit in the accent while
/// hovered or dragged (`active`). One widget for every palette.
pub struct SplitterGrip {
    /// The splitter is being dragged.
    pub active: bool,
}

impl iced::widget::canvas::Program<Message> for SplitterGrip {
    /// Whether the pointer was over the splitter at the last event.
    type State = bool;

    fn update(
        &self,
        hovered: &mut bool,
        _event: &iced::widget::canvas::Event,
        bounds: iced::Rectangle,
        cursor: iced::advanced::mouse::Cursor,
    ) -> Option<iced::widget::Action<Message>> {
        let over = cursor.is_over(bounds);
        (over != *hovered).then(|| {
            *hovered = over;
            iced::widget::Action::request_redraw()
        })
    }

    fn draw(
        &self,
        hovered: &bool,
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: iced::Rectangle,
        cursor: iced::advanced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use crate::ui::style::{chrome as tokens, kit_metrics as km, text::snap_px};
        let mut frame = iced::widget::canvas::Frame::new(renderer, bounds.size());
        frame.fill_rectangle(
            iced::Point::ORIGIN,
            bounds.size(),
            tokens::surface_raised(theme),
        );
        let lit = self.active || *hovered || cursor.is_over(bounds);
        let color = if lit {
            tokens::accent(theme)
        } else {
            tokens::muted(theme)
        };
        let n = km::SPLITTER_DOTS as f32;
        let span = n * km::SPLITTER_DOT + (n - 1.0) * km::SPLITTER_DOT_GAP;
        let x0 = snap_px((bounds.width - span) / 2.0);
        let y = snap_px((bounds.height - km::SPLITTER_DOT) / 2.0);
        for i in 0..km::SPLITTER_DOTS {
            let x = x0 + i as f32 * (km::SPLITTER_DOT + km::SPLITTER_DOT_GAP);
            frame.fill_rectangle(
                iced::Point::new(x, y),
                iced::Size::new(km::SPLITTER_DOT, km::SPLITTER_DOT),
                color,
            );
        }
        vec![frame.into_geometry()]
    }
}

/// Whether `text` fits along a bar `length` long at the strip's label size,
/// measured as the strip measures a name for its tab (half a pixel of slack
/// for the rounding there).
fn label_fits(text: &str, length: f32) -> bool {
    crate::ui::style::text_metrics::width(text, STRIP_LABEL_SIZE, false) <= length + 0.5
}

/// Rotated label shared by floating dock title bars and palette categories.
pub struct VerticalLabel {
    pub text: String,
    /// Centre the text along the bar instead of starting at its bottom.
    pub centered: bool,
}

impl iced::widget::canvas::Program<crate::ui::message::Message> for VerticalLabel {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: iced::Rectangle,
        _cursor: iced::advanced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        let mut frame = iced::widget::canvas::Frame::new(renderer, bounds.size());
        // A title longer than the bar is left out rather than cut (the
        // bar's icon names the pallet).
        if !label_fits(&self.text, bounds.height) {
            return vec![frame.into_geometry()];
        }
        frame.with_save(|frame| {
            frame.translate(iced::Vector::new(bounds.width / 2.0, bounds.height / 2.0));
            frame.rotate(iced::Radians(-std::f32::consts::FRAC_PI_2));
            // After the rotation the text runs along local +x (upward), so
            // the bar's bottom end sits at -height/2.
            let (start, align_x) = if self.centered {
                (0.0, iced::advanced::text::Alignment::Center)
            } else {
                (-bounds.height / 2.0, iced::advanced::text::Alignment::Left)
            };
            frame.fill_text(iced::widget::canvas::Text {
                content: self.text.clone(),
                position: crate::ui::style::text::snap_point(iced::Point::new(start, 0.0)),
                color: crate::ui::style::readable::muted_text(theme),
                size: iced::Pixels(STRIP_LABEL_SIZE),
                align_x,
                align_y: iced::alignment::Vertical::Center,
                shaping: iced::advanced::text::Shaping::Advanced,
                ..Default::default()
            });
        });
        vec![frame.into_geometry()]
    }
}

/// Where a window of its own last was: its position in physical screen
/// pixels, which mean the same on every screen whatever its scale, and its
/// size in logical pixels. A NaN position (not placed yet) is written as
/// `null` and read back as NaN.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WindowPlacement {
    #[serde(deserialize_with = "nan_when_null")]
    pub x: f32,
    #[serde(deserialize_with = "nan_when_null")]
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub fn nan_when_null<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    use serde::Deserialize;
    Ok(Option::<f32>::deserialize(d)?.unwrap_or(f32::NAN))
}

impl WindowPlacement {
    /// The smallest window of its own (see `open_window`): a minimized
    /// window reports exactly this size.
    pub const MIN_W: f32 = 240.0;
    pub const MIN_H: f32 = 160.0;

    /// Whether this is where a window really was. A minimized window is
    /// parked far off screen (-32000 on Windows) and shrunk to the smallest
    /// size; remembering that brought every later window back as a speck
    /// nobody could find.
    pub fn is_usable(&self) -> bool {
        let parked = |v: f32| v.is_finite() && v <= -10000.0;
        let shrunk = self.w <= Self::MIN_W + 0.5 && self.h <= Self::MIN_H + 0.5;
        self.w.is_finite() && self.h.is_finite() && !parked(self.x) && !parked(self.y) && !shrunk
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The dock tabs of the two palettes show the icon of the command that
    /// opens them (`modules::registry` tests those icons).
    #[test]
    fn palette_tabs_show_the_icon_of_their_command() {
        use crate::ui::command_table::command_icon;
        assert_eq!(
            Some(PanelId::AuthoringPalettes.icon()),
            command_icon("BAUTHORPALETTE")
        );
        assert_eq!(
            Some(PanelId::ToolPalettes.icon()),
            command_icon("TOOLPALETTES")
        );
    }

    #[test]
    fn external_references_allows_double_max_width() {
        let mut state = DockState::default();
        state.ensure_settings();
        // Wider default for the column-rich references table, double the maximum.
        // (The 45%-of-window rule still dominates on narrow windows.)
        assert_eq!(state.width(PanelId::ExternalReferences, 3000.0), 460.0);
        state.dock(PanelId::ExternalReferences, DockSide::Right, 1);
        state.set_group_width(DockSide::Right, 1, 5000.0);
        assert_eq!(
            state.group_width_px(DockSide::Right, 1, 3000.0),
            DOCK_MAX_W * 2.0
        );
        // Other panels keep the shared maximum.
        state.set_group_width(DockSide::Right, 0, 5000.0);
        assert_eq!(state.group_width_px(DockSide::Right, 0, 3000.0), DOCK_MAX_W);
    }

    #[test]
    fn a_name_fits_the_tab_the_strip_sizes_for_it() {
        use crate::ui::style::kit_metrics as km;
        for name in ["Properties", "Layers", "Tool Palettes"] {
            let tab = strip_tab_h(name, StripNames::NamesOnly);
            assert!(label_fits(
                &name.to_uppercase(),
                tab - 2.0 * km::STRIP_NAME_PAD
            ));
        }
        assert!(!label_fits("PROPERTIES", 10.0));
    }

    #[test]
    fn ensure_settings_seeds_missing_entries_with_defaults() {
        let mut state = DockState::default();
        state.ensure_settings();
        assert_eq!(state.width(PanelId::Properties, 1600.0), 250.0);
        assert_eq!(state.width(PanelId::GraphicAttributes, 1600.0), 250.0);
        assert_eq!(state.width(PanelId::BlockPalette, 1600.0), 360.0);
        assert!(!state.auto_collapse(PanelId::Properties));
    }

    #[test]
    fn dock_moves_between_sides() {
        let mut state = DockState::default();
        assert!(state.dock(PanelId::Properties, DockSide::Right, 0));
        assert_eq!(
            state.location(PanelId::Properties),
            Some((DockSide::Right, 0))
        );
        // It no longer occupies the left edge.
        assert!(state.left.is_empty());
        assert_eq!(state.right.len(), 2);
    }

    #[test]
    fn dock_clamps_index() {
        let mut state = DockState::default();
        assert!(state.dock(PanelId::Properties, DockSide::Right, 99));
        assert_eq!(
            state.location(PanelId::Properties),
            Some((DockSide::Right, 1))
        );
    }

    #[test]
    fn dock_noop_when_same_spot() {
        let mut state = DockState::default();
        assert!(!state.dock(PanelId::Properties, DockSide::Left, 0));
    }

    #[test]
    fn width_respects_maximum_window_fraction() {
        let mut state = DockState::default();
        state.set_group_width(DockSide::Right, 0, 500.0);
        // Window too narrow -> capped by the 0.75 fraction, not DOCK_MAX_W.
        assert_eq!(
            state.group_width_px(DockSide::Right, 0, 600.0),
            DOCK_MAX_W.min(450.0)
        );
    }

    #[test]
    fn width_does_not_panic_when_window_minimized() {
        let mut state = DockState::default();
        state.set_group_width(DockSide::Right, 0, 500.0);
        // A minimized or not-yet-laid-out window reports width 0; the clamp
        // must fall back to DOCK_MIN_W instead of panicking on min > max.
        assert_eq!(state.group_width_px(DockSide::Right, 0, 0.0), DOCK_MIN_W);
        // Deleted right below the minimum dock width behaves the same way.
        assert_eq!(state.group_width_px(DockSide::Right, 0, 100.0), DOCK_MIN_W);
    }

    #[test]
    fn legacy_bare_ids_load_as_one_stacked_group() {
        // Before groups, every id on an edge was shown stacked; keep that.
        let json = r#"{"left":["properties","block_palette"],"right":[]}"#;
        let state: DockState = serde_json::from_str(json).unwrap();
        assert_eq!(state.left.len(), 1);
        assert_eq!(
            state.left[0].panels,
            vec![PanelId::Properties, PanelId::BlockPalette]
        );
        assert_eq!(state.left[0].weights, vec![1.0, 1.0]);
        assert!(state.floating.is_empty());
    }

    #[test]
    fn layout_round_trips_through_serde() {
        let mut state = DockState::default();
        state.join_group(PanelId::Browser, DockSide::Left, 0, 1);
        state.dock(PanelId::Count, DockSide::Left, 1);
        state.float(FloatPanel::new(
            PanelId::SheetSetManager,
            10.0,
            20.0,
            300.0,
            400.0,
        ));
        let json = serde_json::to_string(&state).unwrap();
        let back: DockState = serde_json::from_str(&json).unwrap();
        assert_eq!(back, state);
    }

    /// A settings file names no docked places (the workspace keeps them), so
    /// it loads with the default ones: a pallet in a window of its own must
    /// not be docked as well.
    #[test]
    fn a_pallet_in_its_own_window_is_not_docked_too_after_a_restart() {
        let json = r#"{"detached":{"properties":{"x":null,"y":null,"w":273.0,"h":420.0}}}"#;
        let mut state: DockState = serde_json::from_str(json).unwrap();
        state.ensure_settings();
        assert!(state.is_separate(PanelId::Properties));
        assert_eq!(state.location(PanelId::Properties), None);
        assert!(state.location(PanelId::BlockPalette).is_some(), "the others stay");
    }

    #[test]
    fn join_group_stacks_and_shows_the_group() {
        let mut state = DockState::default();
        state.set_group_width(DockSide::Left, 0, 320.0);
        // Below Properties in the left group.
        assert!(state.join_group(PanelId::BlockPalette, DockSide::Left, 0, 1));
        assert!(state.right.is_empty(), "its old group disappears");
        assert_eq!(
            state.left[0].panels,
            vec![PanelId::Properties, PanelId::BlockPalette]
        );
        assert_eq!(state.left[0].weights.len(), 2);
        // The group keeps its width.
        assert_eq!(state.group_width(DockSide::Left, 0), 320.0);
        // Moving it above Properties keeps it in the group.
        assert!(state.join_group(PanelId::BlockPalette, DockSide::Left, 0, 0));
        assert_eq!(state.left[0].panels[0], PanelId::BlockPalette);
        // Dropping it where it already is changes nothing.
        assert!(!state.join_group(PanelId::BlockPalette, DockSide::Left, 0, 1));
        // Nor does dropping a pallet that is alone in its group onto it.
        state.dock(PanelId::Count, DockSide::Right, 0);
        for index in 0..=1 {
            assert!(!state.join_group(PanelId::Count, DockSide::Right, 0, index));
        }
        assert_eq!(state.right[0].panels, vec![PanelId::Count]);
    }

    #[test]
    fn join_group_index_counts_groups_before_the_move() {
        let mut state = DockState {
            left: vec![
                DockGroup::single(PanelId::BlockPalette),
                DockGroup::single(PanelId::Properties),
            ],
            ..DockState::default()
        };
        state.right.clear();
        // Group 1 (Properties) is group 0 once the palette's group is gone.
        assert!(state.join_group(PanelId::BlockPalette, DockSide::Left, 1, 1));
        assert_eq!(state.left.len(), 1);
        assert_eq!(
            state.left[0].panels,
            vec![PanelId::Properties, PanelId::BlockPalette]
        );
        assert_eq!(state.shown(DockSide::Left), 0);
    }

    #[test]
    fn dock_starts_a_new_group_and_shows_it() {
        let mut state = DockState::default();
        state.join_group(PanelId::BlockPalette, DockSide::Left, 0, 1);
        assert!(state.dock(PanelId::BlockPalette, DockSide::Left, 1));
        assert_eq!(state.left.len(), 2);
        assert_eq!(state.left[0].panels, vec![PanelId::Properties]);
        assert_eq!(state.left[1].panels, vec![PanelId::BlockPalette]);
        assert_eq!(state.shown(DockSide::Left), 1);
        assert!(state.show_group_of(PanelId::Properties));
        assert_eq!(state.shown(DockSide::Left), 0);
    }

    #[test]
    fn removing_the_shown_group_keeps_a_valid_shown_index() {
        let mut state = DockState::default();
        state.dock(PanelId::Browser, DockSide::Left, 1);
        assert_eq!(state.shown(DockSide::Left), 1);
        // Floating Browser removes the last group; the edge shows group 0.
        state.float(FloatPanel::new(PanelId::Browser, 0.0, 0.0, 250.0, 300.0));
        assert_eq!(state.left.len(), 1);
        assert_eq!(state.shown(DockSide::Left), 0);
    }

    #[test]
    fn move_group_reorders_and_crosses_edges() {
        let mut state = DockState::default();
        state.left.push(DockGroup::single(PanelId::Browser));
        state.left.push(DockGroup::single(PanelId::Count));
        // Same spot (before itself or after itself) changes nothing.
        assert!(!state.move_group(DockSide::Left, 1, DockSide::Left, 1));
        assert!(!state.move_group(DockSide::Left, 1, DockSide::Left, 2));
        assert!(state.move_group(DockSide::Left, 0, DockSide::Left, 3));
        assert_eq!(state.left[2].panels, vec![PanelId::Properties]);
        assert_eq!(state.shown(DockSide::Left), 2, "the moved group shows");
        assert!(state.move_group(DockSide::Left, 2, DockSide::Right, 0));
        assert_eq!(state.right[0].panels, vec![PanelId::Properties]);
        assert_eq!(state.left.len(), 2);
        assert!(state.shown(DockSide::Left) < 2);
    }

    #[test]
    fn shift_split_keeps_combined_share_and_minimum() {
        let mut state = DockState {
            left: vec![DockGroup::stack(vec![
                PanelId::BlockPalette,
                PanelId::Properties,
            ])],
            ..DockState::default()
        };
        state.shift_split(DockSide::Left, 0, 0, 1, 0.5, 0.1);
        assert_eq!(state.left[0].weights, vec![1.5, 0.5]);
        state.shift_split(DockSide::Left, 0, 0, 1, 10.0, 0.1);
        assert!((state.left[0].weights[1] - 0.1).abs() < 1e-6);
        assert!((state.left[0].weights.iter().sum::<f32>() - 2.0).abs() < 1e-6);
        state.reset_splits(DockSide::Left, 0);
        assert_eq!(state.left[0].weights, vec![1.0, 1.0]);
    }

    #[test]
    fn group_width_is_its_own_once_set() {
        let mut state = DockState::default();
        state.join_group(PanelId::Browser, DockSide::Left, 0, 1);
        // Unset: the widest pallet (Properties 250 > Browser 230).
        assert_eq!(state.group_width(DockSide::Left, 0), 250.0);
        state.set_group_width(DockSide::Left, 0, 333.0);
        assert_eq!(state.group_width(DockSide::Left, 0), 333.0);
        // Pallet widths are untouched; other groups keep theirs.
        assert_eq!(state.settings(PanelId::Properties).width, 250.0);
        assert_eq!(state.group_width(DockSide::Right, 0), 360.0);
        state.set_group_width(DockSide::Left, 0, 5000.0);
        assert_eq!(state.group_width(DockSide::Left, 0), DOCK_MAX_W);
        state.set_group_width(DockSide::Left, 0, 10.0);
        assert_eq!(state.group_width(DockSide::Left, 0), DOCK_MIN_W);
        state.reset_group_width(DockSide::Left, 0);
        assert_eq!(state.group_width(DockSide::Left, 0), 250.0);
    }

    #[test]
    fn auto_hide_is_per_edge_for_docked_and_per_pallet_when_floating() {
        let mut state = DockState::default();
        state.join_group(PanelId::Browser, DockSide::Left, 0, 1);
        assert!(state.toggle_auto_hide(PanelId::Properties));
        // The whole left edge auto-hides, the right edge does not.
        assert!(state.auto_hides(PanelId::Browser));
        assert!(!state.auto_hides(PanelId::BlockPalette));
        // A floating pallet keeps its own setting.
        state.float(FloatPanel::new(PanelId::Count, 0.0, 0.0, 250.0, 300.0));
        assert!(!state.auto_hides(PanelId::Count));
        assert!(state.toggle_auto_hide(PanelId::Count));
        assert!(state.auto_hides(PanelId::Count));
        assert!(!state.edge_auto_hide(DockSide::Right));
    }

    #[test]
    fn ensure_settings_drops_duplicates_and_clamps_the_shown_group() {
        let mut state = DockState::default();
        state.right.push(DockGroup::single(PanelId::Properties));
        state.shown = (5, 7);
        state.ensure_settings();
        assert_eq!(
            state.location(PanelId::Properties),
            Some((DockSide::Left, 0))
        );
        assert_eq!(state.right.len(), 1);
        assert_eq!(state.shown, (0, 0));
    }

    #[test]
    fn plus_button_and_menu_stay_on_a_short_strip() {
        // Tabs that fit: the + stays right below them.
        assert_eq!(strip_plus_top(300.0, 800.0), 300.0);
        // Tabs that overflow: the + is pinned inside the strip (#2718).
        let pinned = strip_plus_top(1800.0, 800.0);
        assert!(pinned + STRIP_PLUS_H <= 800.0, "{pinned}");
        assert_eq!(strip_plus_top(1800.0, 0.0), 1800.0, "not measured yet");
        assert_eq!(strip_menu_top(100.0, 300.0, 800.0), 100.0);
        assert_eq!(strip_menu_top(700.0, 300.0, 800.0), 500.0);
        assert_eq!(strip_menu_top(700.0, 900.0, 800.0), 0.0);
    }

    #[test]
    fn strip_hit_maps_dividers_icons_and_the_end() {
        // Two groups: three icons, then one.
        let (layout, plus_top) =
            strip_layout(&[(0, vec![STRIP_CELL_H; 3]), (2, vec![STRIP_CELL_H])]);
        let g0 = layout[0].clone();
        let g1 = layout[1].clone();
        assert_eq!(g0.icons_top, STRIP_PAD);
        assert_eq!(g1.top, g0.bottom() + STRIP_DIVIDER_H);
        assert_eq!(plus_top, g1.bottom() + STRIP_DIVIDER_H + STRIP_PLUS_GAP);
        // Above the first icon: a new group before group 0.
        assert_eq!(strip_hit(2.0, &layout), StripHit::NewGroup(Some(0)));
        // Top half of the first icon: into group 0 at the top.
        assert_eq!(
            strip_hit(g0.icons_top + 10.0, &layout),
            StripHit::Join { group: 0, index: 0 }
        );
        // Between the first and second icon of group 0.
        assert_eq!(
            strip_hit(g0.icons_top + STRIP_CELL_H + 4.0, &layout),
            StripHit::Join { group: 0, index: 1 }
        );
        // Lower half of the last icon: into group 0 at the end.
        assert_eq!(
            strip_hit(g0.icons_bottom() - 8.0, &layout),
            StripHit::Join { group: 0, index: 3 }
        );
        // On the divider between the groups: a new group before group 2.
        assert_eq!(strip_hit(g0.bottom(), &layout), StripHit::NewGroup(Some(2)));
        // Below everything: a new last group.
        assert_eq!(
            strip_hit(plus_top + 20.0, &layout),
            StripHit::NewGroup(None)
        );
    }

    #[test]
    fn float_detaches_and_dock_brings_it_back() {
        let mut state = DockState::default();
        let rect = FloatPanel::new(PanelId::Properties, 100.0, 50.0, 250.0, 300.0);
        assert!(state.float(rect));
        assert!(state.left.is_empty());
        assert_eq!(state.location(PanelId::Properties), None);
        assert_eq!(state.float_rect(PanelId::Properties), Some(rect));
        assert!(state.is_placed(PanelId::Properties));
        assert!(state.dock(PanelId::Properties, DockSide::Right, 0));
        assert!(state.floating.is_empty());
        assert_eq!(
            state.location(PanelId::Properties),
            Some((DockSide::Right, 0))
        );
    }

    #[test]
    fn float_resize_respects_minimums() {
        let mut state = DockState::default();
        state.float(FloatPanel::new(PanelId::Count, 100.0, 100.0, 300.0, 300.0));
        let start = (100.0, 100.0, 300.0, 300.0);
        state.resize_float(PanelId::Count, FloatEdge::SE, start, -290.0, -290.0);
        let f = state.float_rect(PanelId::Count).unwrap();
        assert_eq!(
            (f.x, f.y, f.w, f.h),
            (100.0, 100.0, DOCK_MIN_W, FLOAT_MIN_H)
        );
        // From the left or top side the opposite side stays where it was.
        state.resize_float(PanelId::Count, FloatEdge::NW, start, -50.0, 40.0);
        let f = state.float_rect(PanelId::Count).unwrap();
        assert_eq!((f.x, f.y, f.w, f.h), (50.0, 140.0, 350.0, 260.0));
        // Shrinking from the left stops at the minimum without moving the
        // right side.
        state.resize_float(PanelId::Count, FloatEdge::W, start, 250.0, 0.0);
        let f = state.float_rect(PanelId::Count).unwrap();
        assert_eq!((f.x, f.w), (400.0 - DOCK_MIN_W, DOCK_MIN_W));
        // Growing from the top stops at the workspace's top.
        state.resize_float(PanelId::Count, FloatEdge::N, start, 0.0, -500.0);
        let f = state.float_rect(PanelId::Count).unwrap();
        assert_eq!((f.y, f.h), (0.0, 400.0));
    }

    #[test]
    fn plugin_pallet_settings_save_and_load() {
        let mut state = DockState::default();
        state.panels.insert(PanelId::Plugin(7), DockPanel::default());
        state.panels.insert(PanelId::Count, DockPanel::default());
        let json = serde_json::to_string(&state).unwrap();
        assert!(json.contains("\"plugin:7\"") && json.contains("\"count\""));
        let back: DockState = serde_json::from_str(&json).unwrap();
        assert!(back.panels.contains_key(&PanelId::Plugin(7)) && back.panels.contains_key(&PanelId::Count));
    }

    #[test]
    fn a_plugin_panel_keeps_its_number_and_unnamed_places_go() {
        let mut state = DockState::default();
        state.dock(PanelId::Plugin(1), DockSide::Left, usize::MAX);
        state.dock(PanelId::Plugin(2), DockSide::Right, usize::MAX);

        // Settings without names: the order gives the numbers, and every
        // place stays until the panels are named.
        let mut old = serde_json::to_value(&state).unwrap();
        old.as_object_mut().unwrap().remove("plugin_panels");
        let mut old: DockState = serde_json::from_value(old).unwrap();
        old.ensure_settings();
        assert_eq!(old.plugin_panel_number("tree", |_| false), 1);
        assert_eq!(old.plugin_panel_number("table", |n| n == 1), 2);
        assert!(old.is_placed(PanelId::Plugin(1)) && old.is_placed(PanelId::Plugin(2)));

        state.plugin_panels.insert("tree".into(), 2);
        let mut back: DockState = serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
        back.ensure_settings();
        assert_eq!(back.location(PanelId::Plugin(2)), Some((DockSide::Right, 1)));
        assert_eq!(back.location(PanelId::Plugin(1)), None);
        assert_eq!(back.plugin_panel_number("tree", |_| false), 2);
        assert_eq!(back.plugin_panel_number("table", |_| false), 1);
        assert_eq!(back.plugin_panel_number("list", |n| n == 1), 3);
    }

    #[test]
    fn floating_title_bar_side_round_trips_and_defaults_left() {
        let mut state = DockState::default();
        state.float(FloatPanel {
            bar: DockSide::Right,
            ..FloatPanel::new(PanelId::Count, 1.0, 2.0, 300.0, 400.0)
        });
        let json = serde_json::to_string(&state).unwrap();
        let back: DockState = serde_json::from_str(&json).unwrap();
        assert_eq!(back.floating[0].bar, DockSide::Right);
        let old = r#"{"floating":[{"id":"count","x":1.0,"y":2.0,"w":300.0,"h":400.0}]}"#;
        let state: DockState = serde_json::from_str(old).unwrap();
        assert_eq!(state.floating[0].bar, DockSide::Left);
    }

    #[test]
    fn floating_groups_from_an_older_build_load_as_their_first_pallet() {
        let json = r#"{"floating":[{"panels":["count","browser"],"weights":[1.0,1.0],"width":0.0,"x":1.0,"y":2.0,"w":300.0,"h":400.0,"docking":false}]}"#;
        let mut state: DockState = serde_json::from_str(json).unwrap();
        state.ensure_settings();
        let expected = FloatPanel::new(PanelId::Count, 1.0, 2.0, 300.0, 400.0);
        assert_eq!(state.floating, vec![expected]);
    }

    /// "Allow docking" moved from the floating placement to the pallet's own
    /// settings: an older config keeps its choice, and a new one writes it
    /// only there, so it survives the pallet going into a window of its own.
    #[test]
    fn allow_docking_moves_from_the_floating_place_to_the_pallet() {
        let old = r#"{"floating":[{"id":"count","x":1.0,"y":2.0,"w":300.0,"h":400.0,"docking":false},{"id":"browser","x":1.0,"y":2.0,"w":300.0,"h":400.0}]}"#;
        let mut state: DockState = serde_json::from_str(old).unwrap();
        state.ensure_settings();
        assert!(!state.docking(PanelId::Count));
        assert!(state.docking(PanelId::Browser));
        let json = serde_json::to_string(&state).unwrap();
        assert!(!json.contains("legacy"));
        let mut back: DockState = serde_json::from_str(&json).unwrap();
        back.ensure_settings();
        assert!(!back.docking(PanelId::Count) && back.docking(PanelId::Browser));
        // Into a window of its own and back, the choice stays.
        back.separate(
            PanelId::Count,
            WindowPlacement {
                x: 0.0,
                y: 0.0,
                w: 300.0,
                h: 400.0,
            },
        );
        assert!(!back.docking(PanelId::Count));
        assert!(back.toggle_docking(PanelId::Count));
        assert!(back.docking(PanelId::Count));
    }

    #[test]
    fn every_panel_has_its_own_icon() {
        let ids = PanelId::ALL;
        for (i, a) in ids.iter().enumerate() {
            assert!(a.icon().starts_with(b"<svg"), "{a:?} icon is not an SVG");
            for b in &ids[i + 1..] {
                assert_ne!(a.icon(), b.icon(), "{a:?} and {b:?} share an icon");
            }
        }
    }
}
