//! The civil Create Points pallet, opened from the ribbon's Create Points
//! button. The drawing's point groups fold open above the point creation
//! groups, which fold open one at a time; under them sit the other point
//! tools. Each row runs its command through
//! [`Message::Ribbon(RibbonMsg::ToolClick)`], like a ribbon button.

use iced::widget::{button, column, container, mouse_area, text, Space};
use iced::{Background, Color, Element, Length, Padding, Theme};

use crate::modules::ModuleEvent;
use crate::ui::dock::{Chrome, PanelId};
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::dropdown_list::{DropdownList, DropdownRow};
use crate::ui::style::{chrome, kit_metrics as km, text as ui_text};
pub use crate::modules::civil::OPEN_COMMAND;
use crate::ui::ribbon::RibbonMsg;

macro_rules! icon {
    ($name:literal) => {
        include_bytes!(concat!("../../../../assets/icons/civil/points/", $name, ".svg"))
    };
}

/// One menu entry: its label, icon and the command it runs.
pub struct Entry {
    pub label: &'static str,
    pub icon: &'static [u8],
    pub command: &'static str,
}

/// A rule between entries of a group.
const RULE: Option<Entry> = None;

const fn e(label: &'static str, icon: &'static [u8], command: &'static str) -> Option<Entry> {
    Some(Entry { label, icon, command })
}

/// A foldable group of point creation commands.
pub struct Group {
    pub label: &'static str,
    pub icon: &'static [u8],
    pub entries: &'static [Option<Entry>],
}

pub const GROUPS: &[Group] = &[
    Group {
        label: "Miscellaneous",
        icon: icon!("misc"),
        entries: &[
            e("Manual", icon!("manual"), "CREATEPOINTMANUAL"),
            e("Northing/Easting", icon!("ne"), "CREATEPOINTNORTHINGEASTING"),
            e("Bearing", icon!("bearing"), "CREATEPOINTBEARING"),
            e("Azimuth", icon!("azimuth"), "CREATEPOINTAZIMUTH"),
            e("Angle", icon!("angle"), "CREATEPOINTANGLE"),
            e("Deflection", icon!("deflect"), "CREATEPOINTDEFLECTION"),
            e("Geodetic Direct", icon!("geodir"), "CREATEPTGEODETICDIR"),
            e("Resection", icon!("resect"), "CREATEPOINTRESECTION"),
            e("Station/Offset Object", icon!("staoff"), "CREATEPTSTATIONOFFSETOBJ"),
            RULE,
            e("Automatic", icon!("auto"), "CREATEPOINTAUTOMATIC"),
            e("Along Line/Curve", icon!("along"), "CREATEPTALONGLNCURVESPIR"),
            e("On Line/Curve", icon!("online"), "CREATEPTONLINECURVESPIRAL"),
            e("Divide Object", icon!("divide"), "CREATEPOINTDIVIDEOBJECT"),
            e("Measure Object", icon!("measure"), "CREATEPOINTMEASUREOBJECT"),
            RULE,
            e("Polyline Vertices - Manual", icon!("plvman"), "CREATEPTPLYLINECTRVERTMAN"),
            e("Polyline Vertices - Automatic", icon!("plvauto"), "CREATEPTPLYLNCTRVERTAUTO"),
        ],
    },
    Group {
        label: "Intersections",
        icon: icon!("inter"),
        entries: &[
            e("Direction/Direction", icon!("dirdir"), "CREATEPOINTDIRECTIONDIR"),
            e("Distance/Distance", icon!("distdist"), "CREATEPOINTDISTANCEDIST"),
            e("Direction/Distance", icon!("dirdist"), "CREATEPOINTDIRECTIONDIST"),
            e("Direction/Perpendicular", icon!("dirperp"), "CREATEPOINTDIRECTIONPERP"),
            e("Distance/Perpendicular", icon!("distperp"), "CREATEPOINTDISTANCEPERP"),
            RULE,
            e("Direction/Object", icon!("dirobj"), "CREATEPOINTDIRECTIONOBJ"),
            e("Distance/Object", icon!("distobj"), "CREATEPOINTDISTANCEOBJECT"),
            e("Object/Object", icon!("objobj"), "CREATEPOINTOBJECTOBJECT"),
            e("Perpendicular", icon!("perp"), "CREATEPTINTERSECTPERP"),
            RULE,
            e("Direction/Alignment", icon!("diralign"), "CREATEPOINTDIRECTIONALIGN"),
            e("Distance/Alignment", icon!("distalign"), "CREATEPOINTDISTANCEALIGN"),
            e("Object/Alignment", icon!("objalign"), "CREATEPOINTOBJECTALIGN"),
            e("Alignment/Alignment", icon!("alal"), "CREATEPOINTALIGNALIGN"),
        ],
    },
    Group {
        label: "Alignments",
        icon: icon!("align"),
        entries: &[
            e("Station/Offset", icon!("staoff2"), "CREATEPOINTSTATIONOFFSET"),
            e("Divide Alignment", icon!("divalign"), "CREATEPOINTDIVIDEALIGN"),
            e("Measure Alignment", icon!("measalign"), "CREATEPOINTMEASUREALIGN"),
            e("At Geometry Points", icon!("geompts"), "CREATEPOINTATGEOMETRYPOINTS"),
            e("Radial or Perpendicular", icon!("radial"), "CREATEPOINTRADIALORPERP"),
            e("Import from File", icon!("impfile"), "CREATEPOINTIMPORTFROMFILE"),
            e("Profile Geometry Points", icon!("profgeom"), "CREATEPROFILEGEOMPOINTS"),
        ],
    },
    Group {
        label: "Surface",
        icon: icon!("surf"),
        entries: &[
            e("Random Points", icon!("random"), "CREATEPOINTRANDOMPOINTS"),
            e("On Grid", icon!("grid"), "CREATEPOINTONGRID"),
            RULE,
            e("Along Polyline/Contour", icon!("alongpc"), "CREATEPTALONGPOLYCONTOUR"),
            e("Polyline/Contour Vertices", icon!("pcvert"), "CREATEPTPOLYCONTOURVERT"),
        ],
    },
    Group {
        label: "Slope",
        icon: icon!("slope"),
        entries: &[
            e("High/Low Point", icon!("highlow"), "CREATEPOINTHIGHLOWPOINT"),
            e("Slope/Grade - Distance", icon!("slopedist"), "CREATEPOINTSLOPEGRADEDIST"),
            e("Slope/Grade - Elevation", icon!("slopeelev"), "CREATEPOINTSLOPEGRADEELEV"),
        ],
    },
    Group {
        label: "Interpolate",
        icon: icon!("interp"),
        entries: &[
            e("Interpolate", icon!("interp1"), "CREATEPOINTINTERPOLATE"),
            RULE,
            e("By Relative Location", icon!("rel_loc"), "CREATEPOINTBYRELLOCATION"),
            e("By Relative Elevation", icon!("rel_elev"), "CREATEPOINTBYRELELEV"),
            e("Number by Distance", icon!("numdist"), "CREATEPOINTNUMBYDIST"),
            e("Perpendicular", icon!("iperp"), "CREATEPTINTERPPERPENDIC"),
            e("Incremental Distance", icon!("incdist"), "CREATEPTINCREMENTALDIST"),
            e("Incremental Elevation", icon!("incelev"), "CREATEPTINCRMNTLELEV"),
            e("Intersection", icon!("iinter"), "CREATEPTINTERPOLINTERSEC"),
        ],
    },
];

/// The point tools under the groups.
pub const TOOLS: &[Entry] = &[
    Entry { label: "Import Points", icon: include_bytes!("../../../../assets/icons/ui/import.svg"), command: "IMPORTPOINTS" },
    Entry { label: "Import JobXML", icon: include_bytes!("../../../../assets/icons/ui/import.svg"), command: "IMPORTJOBXML" },
    Entry { label: "Adjust Network", icon: include_bytes!("../../../../assets/icons/civil/traverse.svg"), command: "ADJUSTNETWORK" },
    Entry { label: "Process Linework", icon: include_bytes!("../../../../assets/icons/civil/featureline.svg"), command: "PROCESSLINEWORK" },
    Entry { label: "Import 12da", icon: include_bytes!("../../../../assets/icons/ui/import.svg"), command: "IMPORT12DA" },
    Entry { label: "Import Feature Library", icon: include_bytes!("../../../../assets/icons/ui/import.svg"), command: "IMPORTFXL" },
    Entry { label: "Create COGO Points from Corridor", icon: icon!("corr"), command: "CREATEPOINTSFROMCORRIDOR" },
    Entry { label: "Create Blocks from COGO Points", icon: icon!("blocks"), command: "CREATEBLOCKSFROMPOINTS" },
    Entry { label: "Convert CAD Points", icon: icon!("convert"), command: "CONVERTCADPOINTS" },
    Entry { label: "Replace Legacy Point Blocks", icon: icon!("replace"), command: "REPLACELEGACYPOINTBLOCKS" },
];

/// Whether `cmd` is a menu entry whose command is not written yet.
// ponytail: entries answer "not yet implemented" until their command lands;
// drop each from here as it does.
pub fn is_pending(cmd: &str) -> bool {
    crate::modules::civil::point_interp::Kind::of(cmd).is_none()
        && crate::modules::civil::point_intersect::Kind::of(cmd).is_none()
        && crate::modules::civil::point_alignment::Kind::of(cmd).is_none()
        && crate::modules::civil::point_surface::Kind::of(cmd).is_none()
        && crate::modules::civil::point_slope::Kind::of(cmd).is_none()
        && !matches!(
        cmd,
        "CREATEPOINTMANUAL"
            | "CREATEPOINTNORTHINGEASTING"
            | "CREATEPOINTBEARING"
            | "CREATEPOINTAZIMUTH"
            | "CREATEPOINTANGLE"
            | "CREATEPOINTDEFLECTION"
            | "CREATEPTSTATIONOFFSETOBJ"
            | "CREATEPOINTAUTOMATIC"
            | "CREATEPTALONGLNCURVESPIR"
            | "CREATEPTONLINECURVESPIRAL"
            | "CREATEPOINTDIVIDEOBJECT"
            | "CREATEPOINTMEASUREOBJECT"
            | "CREATEPTPLYLINECTRVERTMAN"
            | "CREATEPTPLYLNCTRVERTAUTO"
            | "CREATEPOINTRESECTION"
            | "CREATEPTGEODETICDIR"
    )
        && GROUPS.iter().flat_map(|g| g.entries.iter().flatten()).any(|e| e.command == cmd)
}

/// Whether the pallet is open, which of its bars are folded open and the
/// point group picked in the group list.
#[derive(Debug, Clone)]
pub struct PointsMenu {
    pub open: bool,
    /// The one command group folded open, if any.
    pub expanded: Option<usize>,
    /// Whether the point group list is dropped down.
    pub groups_open: bool,
    /// The point group picked in the list, by name.
    pub selected: Option<String>,
}

impl Default for PointsMenu {
    fn default() -> Self {
        Self { open: false, expanded: Some(0), groups_open: false, selected: None }
    }
}

#[derive(Debug, Clone)]
pub enum PointsMenuMsg {
    /// Fold group `i` open, or shut it when it already is.
    Expand(usize),
    /// Drop the point group list down, or close it.
    ToggleGroups,
    /// Close the point group list (a click outside it, Esc).
    CloseGroups,
    /// Pick the point group of this name and close the list.
    SelectGroup(String),
    /// The gear: the picked group's Point Group Properties (the app opens
    /// them).
    GroupProperties,
    /// The gear under the tools: Point Creation Settings (the app opens
    /// them).
    Settings,
}

impl PointsMenu {
    pub fn update(&mut self, msg: PointsMenuMsg) {
        match msg {
            PointsMenuMsg::Expand(i) => {
                self.expanded = (self.expanded != Some(i)).then_some(i);
            }
            PointsMenuMsg::ToggleGroups => self.groups_open = !self.groups_open,
            PointsMenuMsg::CloseGroups => self.groups_open = false,
            PointsMenuMsg::SelectGroup(name) => {
                self.selected = Some(name);
                self.groups_open = false;
            }
            PointsMenuMsg::GroupProperties | PointsMenuMsg::Settings => {}
        }
    }
}

fn run(cmd: &'static str) -> Message {
    Message::Ribbon(RibbonMsg::ToolClick { tool_id: cmd.to_string(), event: ModuleEvent::Command(cmd.to_string()) })
}

fn label(s: &'static str) -> String {
    crate::t!(s).to_string()
}

fn msg(m: PointsMenuMsg) -> Message {
    Message::PointsMenu(m)
}

/// A command row: its icon and label, lit on hover.
fn entry_row(entry: &'static Entry) -> Element<'static, Message> {
    kit::tree_row(label(entry.label))
        .depth(1)
        .icon(crate::ui::icons::semantic(entry.icon, km::ROW_ICON))
        .on_press(run(entry.command))
        .view()
}

/// The thin line between runs of a group's rows.
fn rule() -> Element<'static, Message> {
    container(
        container(Space::new()).width(Length::Fill).height(km::line()).style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::border(theme))),
            ..Default::default()
        }),
    )
    .padding(Padding::ZERO.top(km::TOOL_GAP).bottom(km::TOOL_GAP).left(km::INDENT))
    .into()
}

/// The point groups bar: its title (with the picked group's name) and the
/// caret, a click on it dropping the drawing's point groups down over the
/// pallet in the list the ribbon's dropdowns use; beside the bar, outside
/// it, the gear (the picked group's properties, in the accent colour while
/// a group is picked, off without one) and + (a new group). `groups` holds
/// each group's name and point count; `width` is the row's.
fn point_groups(state: &PointsMenu, groups: &[(String, usize)], width: f32) -> Element<'static, Message> {
    let selected = state.selected.as_ref().filter(|s| groups.iter().any(|g| &g.0 == *s));
    let title = match selected {
        Some(name) => format!("{} \u{b7} {name}", label("Point Groups")),
        None => label("Point Groups"),
    };
    let side = |art: &'static [u8], color: fn(&Theme) -> Color, tip: String, press: Option<Message>| -> Element<'static, Message> {
        kit::tooltip(
            button(container(crate::ui::icons::tinted(art, km::BAR_ICON, color)).center(Length::Fill))
                .on_press_maybe(press)
                .width(Length::Fixed(km::CATEGORY_H))
                .height(Length::Fixed(km::CATEGORY_H))
                .padding(0)
                .style(framed_style),
            tip,
            kit::TipPosition::Bottom,
        )
    };
    let gear_color: fn(&Theme) -> Color = if selected.is_some() { chrome::accent } else { chrome::muted };
    let gear = side(crate::ui::icons::GEAR, gear_color, label("Point group properties"), selected.map(|_| msg(PointsMenuMsg::GroupProperties)));
    let plus = side(crate::ui::icons::PLUS, chrome::text, label("Create Point Group"), Some(run("CREATEPOINTGROUP")));
    let caret = if state.groups_open { crate::ui::icons::TRI_DOWN } else { crate::ui::icons::TRI_RIGHT };
    let bar = kit::section_bar(title, vec![kit::bar_button(caret, label("Point Groups"), msg(PointsMenuMsg::ToggleGroups))]);
    let head = mouse_area(bar).on_press(msg(PointsMenuMsg::ToggleGroups)).interaction(iced::mouse::Interaction::Pointer).into();
    let width = (width - 2.0 * (km::CATEGORY_H + km::TOOL_GAP)).max(80.0);
    let rows: Vec<DropdownRow<'static, Message>> = if groups.is_empty() {
        vec![DropdownRow::header(
            container(text(label("No point groups in the drawing")).size(ui_text::UI).line_height(ui_text::line()).style(|theme: &Theme| {
                iced::widget::text::Style { color: Some(chrome::muted(theme)) }
            }))
            .padding([2.0, km::DROPDOWN_ITEM_PAD_X]),
        )]
    } else {
        groups
            .iter()
            .map(|(name, count)| {
                kit::dropdown_option(format!("{name} ({count})"), name.clone(), msg(PointsMenuMsg::SelectGroup(name.clone())), Some(name) == selected)
            })
            .collect()
    };
    let current = selected.and_then(|s| groups.iter().position(|g| &g.0 == s));
    let list = DropdownList::new(rows)
        .selected(current)
        .select_first_by_default(current.is_some())
        .on_escape(msg(PointsMenuMsg::CloseGroups));
    let bar = kit::dropdown(head, list, width, msg(PointsMenuMsg::CloseGroups), state.groups_open);
    iced::widget::row![bar, gear, plus].spacing(km::TOOL_GAP).align_y(iced::alignment::Vertical::Bottom).into()
}

/// The look of the buttons beside the point groups bar: a flat button with
/// a frame.
fn framed_style(theme: &Theme, status: button::Status) -> button::Style {
    let mut style = kit::flat_button_style(false)(theme, status);
    if style.border.width == 0.0 {
        style.border = iced::Border { color: chrome::border(theme), width: km::line(), radius: style.border.radius };
    }
    style
}

/// The foot of the pallet: Point Creation Settings and the point tools, each
/// its icon over its name.
fn tools_bar() -> Element<'static, Message> {
    const TOOL_H: f32 = 84.0;
    let tool = |icon: &'static [u8], name: &'static str, press: Message| {
        let b = button(
            column![
                crate::ui::icons::semantic(icon, km::ROW_ICON),
                text(label(name)).size(9.5).center().width(Length::Fill),
            ]
            .spacing(3)
            .align_x(iced::Center),
        )
        .on_press(press)
        .width(Length::FillPortion(1))
        .height(Length::Fixed(TOOL_H))
        .padding([4, 1])
        .style(kit::flat_button_style(false));
        kit::tooltip(b, label(name), kit::TipPosition::Top)
    };
    let mut bar = iced::widget::row![tool(crate::ui::icons::GEAR, "Point creation settings", msg(PointsMenuMsg::Settings))]
        .spacing(km::TOOL_GAP)
        .align_y(iced::Center);
    for entry in TOOLS {
        bar = bar.push(tool(entry.icon, entry.label, run(entry.command)));
    }
    container(bar)
        .width(Length::Fill)
        .padding(Padding::ZERO.top(km::TOOL_GAP).bottom(km::TOOL_GAP).left(km::GRID_INSET_L).right(km::GRID_INSET_R))
        .style(|theme: &Theme| container::Style {
            border: iced::Border { color: chrome::border(theme), width: 0.0, radius: 0.0.into() },
            background: Some(Background::Color(chrome::surface_raised(theme))),
            ..Default::default()
        })
        .into()
}

/// The pallet: the point groups bar, each command group under a fold-open
/// category bar, and the point tools at its foot. `groups` lists the drawing's point
/// groups (name, point count).
pub fn view(state: &PointsMenu, groups: &[(String, usize)], width: f32, chrome: Chrome) -> Element<'static, Message> {
    let title_bar = crate::ui::dock::title_bar(PanelId::CreatePoints, label("Create Points"), chrome);
    let mut list = column![point_groups(state, groups, (width - km::GRID_INSET_L - km::GRID_INSET_R).max(80.0))];
    for (i, group) in GROUPS.iter().enumerate() {
        let open = state.expanded == Some(i);
        list = list.push(kit::category_bar(label(group.label), !open, msg(PointsMenuMsg::Expand(i))));
        if open {
            for entry in group.entries {
                list = list.push(match entry {
                    Some(entry) => entry_row(entry),
                    None => rule(),
                });
            }
        }
    }
    kit::palette(title_bar, column![kit::scroll_area(list), tools_bar()], width)
}
