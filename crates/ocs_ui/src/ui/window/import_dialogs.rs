//! Import File (IMPORT: the format first, then the file, routed to the
//! format's importer), DGN Import (DGNIMPORT: model, target drawing,
//! conversion units and the mapping setup's effect on the file) and 3D Studio
//! Import (the objects of a .3ds file to bring in, their layers and what a
//! mesh with several materials becomes).

use iced::widget::{
    Space, button, column, container, image, pick_list, row, scrollable, text, text_input,
};
use iced::{Background, Border, Element, Fill, Length, Theme};

use crate::ui::message::Message;
use crate::t;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button, dialog_button_styled_opt, field_style};
use crate::ui::window::pdf_dialogs::{PageThumb, card, well_style};

/// Which read of an import window (3D Studio Import, DGN Import, Import
/// PDF) a result belongs to: its number, and whether its window was open
/// when it started (Change… or Browse). The window takes only the result of
/// its newest read, and a read started from the window only while the
/// window is still open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadTicket {
    pub id: u64,
    pub from_window: bool,
}

/// One edit in the Import File or DGN Import window.
#[derive(Debug, Clone)]
pub enum ImportDialogMsg {
    IfcPlan(super::ifc_plan::IfcPlanMsg),
    // Import File
    Path(String),
    Browse,
    /// A recent file chosen from its chip.
    Recent(usize),
    Format(usize),
    Search(String),
    OnlySupported(bool),
    /// Whether the STEP or IGES file has Y pointing up, not Z.
    YUp(bool),
    Picked(Option<String>),
    ImportOk,
    // DGN Import
    DgnChange,
    DgnPicked(Option<String>),
    DgnModel(usize),
    DgnCurrent(bool),
    DgnPrefix(bool),
    DgnSub(bool),
    DgnExplode(bool),
    /// V7 text decode page chosen by label from the code-page picker.
    DgnCodePage(String),
    DgnReferences(crate::modules::insert::dgn_import::ReferenceMode),
    DgnExisting(crate::modules::insert::dgn_import::ExistingReference),
    DgnMappingTab(usize),
    DgnOk,
    // 3D Studio Import
    TdsChange,
    TdsPicked(Option<String>),
    TdsCheck(usize, bool),
    TdsAll,
    TdsClear,
    TdsFilter(usize),
    TdsSearch(String),
    TdsLayers(usize),
    TdsMulti(usize),
    TdsOk,
    // A mesh with several materials, asked during a 3D Studio import
    /// 0 split by material, 1 first material, 2 the material chosen below.
    TdsMatChoice(usize),
    TdsMatList(bool),
    /// 0 no material, k the mesh's k-th material.
    TdsMatPick(usize),
    TdsMatRemember(bool),
    TdsMatApply,
    /// A 3D Studio file read off the UI thread for the 3D Studio Import
    /// window: the read's ticket, the file, and its model (none when it is
    /// no 3D Studio file).
    TdsRead(
        ReadTicket,
        String,
        Option<std::sync::Arc<crate::io::tds_import::TdsScene>>,
    ),
    /// A 3D Studio import converted off the UI thread: the tab it was
    /// started for, that document's generation, the import's choices, the
    /// file's model, and the conversion.
    TdsConverted(
        u64,
        u64,
        Box<crate::modules::insert::tds_import::TdsImportRequest>,
        std::sync::Arc<crate::io::tds_import::TdsScene>,
        Box<crate::io::tds_import::TdsImport>,
    ),
    /// A file read off the UI thread for the DGN Import window: the read's
    /// ticket, the file, what was read (none when it is no DGN model), and
    /// where the read started (which says where an error goes).
    DgnRead(
        ReadTicket,
        String,
        Option<std::sync::Arc<DgnWindowRead>>,
        DgnReadFrom,
    ),
    /// IMPORT with FILEDIA off: whether the file is a DGN model, checked off
    /// the UI thread; the error to show when it is not.
    DgnChecked(String, bool, String),
    /// The file named at the -DGNIMPORT prompt, read off the UI thread: the
    /// tab of the command, the file, and its models or the error.
    DgnPromptRead(u64, String, Result<Vec<String>, String>),
    /// A model read off the UI thread again after the window chose a model
    /// or a code page: the file, the model, the code page and the model
    /// (none when it cannot be read).
    DgnDecoded(
        String,
        String,
        Option<u16>,
        Option<std::sync::Arc<crate::scene::model::underlay_vector::DgnImport>>,
    ),
    /// The automation `dgn_import` operation's read off the UI thread: the
    /// tab it was started for, that document's generation, and the request
    /// with its prepared import, or why it failed.
    DgnOpPrepared(
        u64,
        u64,
        Box<
            Result<
                (
                    crate::modules::insert::dgn_import::DgnImportRequest,
                    crate::modules::insert::dgn_import::PreparedImport,
                ),
                crate::modules::insert::dgn_import::DgnImportError,
            >,
        >,
    ),
    /// A DGN import read and converted off the UI thread: the tab it was
    /// started for, that document's generation, the import's choices, and
    /// what was read.
    DgnPrepared(
        u64,
        u64,
        Box<crate::modules::insert::dgn_import::DgnImportRequest>,
        Box<
            Result<
                crate::modules::insert::dgn_import::PreparedImport,
                crate::modules::insert::dgn_import::DgnImportError,
            >,
        >,
    ),
    /// A DGN import into a new drawing, built off the UI thread once its
    /// read ended: the new drawing's tab, that document's generation and
    /// its undo history's length when the build started, the import's
    /// choices, the built drawing, and whether the automation `dgn_import`
    /// operation started it (its result is set when it is in).
    DgnBuilt(
        u64,
        u64,
        usize,
        Box<crate::modules::insert::dgn_import::DgnImportRequest>,
        Box<crate::modules::insert::dgn_import::BuiltImport>,
        bool,
    ),
    Help(&'static str),
}

/// Where a read for the DGN Import window started, and thus where its
/// error goes when the file is no DGN model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DgnReadFrom {
    /// DGNIMPORT or "Change…": the command line says the file is invalid.
    DgnImport,
    /// IMPORT on the command line or from a script: this error on the
    /// command line.
    Import(String),
    /// OK in the Import File window: this error in that window.
    ImportFileWindow(String),
}

/// What the DGN Import window shows of a file, read off the UI thread:
/// the design models, the first model, and a thumbnail of each model.
pub struct DgnWindowRead {
    pub models: Vec<String>,
    pub import: crate::scene::model::underlay_vector::DgnImport,
    pub thumbs: Vec<PageThumb>,
}

impl std::fmt::Debug for DgnWindowRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DgnWindowRead")
            .field("models", &self.models)
            .finish_non_exhaustive()
    }
}

/// The colour of a format that is read in part or only written.
const AMBER: iced::Color = iced::Color::from_rgb8(0xd9, 0xa4, 0x00);

fn msg(m: ImportDialogMsg) -> Message {
    Message::ImportDialog(m)
}

/// Whether OCS imports a format, and why not when it does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    Yes,
    /// Any file: the importer follows the file's extension.
    ByExtension,
    No,
}

pub struct ImportFormat {
    pub name: &'static str,
    pub patterns: &'static str,
    pub extensions: &'static [&'static str],
    /// 0 2D / underlay, 1 3D model, 2 other.
    pub group: u8,
    pub support: Support,
}

const fn format(
    name: &'static str,
    patterns: &'static str,
    extensions: &'static [&'static str],
    group: u8,
    support: Support,
) -> ImportFormat {
    ImportFormat {
        name,
        patterns,
        extensions,
        group,
        support,
    }
}

/// The reference's Import File types, in its order of groups.
pub const FORMATS: [ImportFormat; 23] = [
    format("PDF Files", "*.pdf", &["pdf"], 0, Support::Yes),
    format("MicroStation DGN", "*.dgn", &["dgn"], 0, Support::Yes),
    format("All DGN Files", "*.*", &["*"], 0, Support::Yes),
    format("Metafile", "*.wmf", &["wmf"], 0, Support::Yes),
    format("SVG", "*.svg; *.svgz", &["svg", "svgz"], 0, Support::Yes),
    format("3D Studio", "*.3ds", &["3ds"], 1, Support::Yes),
    format("ACIS", "*.sat", &["sat"], 1, Support::Yes),
    format(
        "CATIA V4",
        "*.model; *.session; *.exp; *.dlv3",
        &["model", "session", "exp", "dlv3"],
        1,
        Support::No,
    ),
    format(
        "CATIA V5",
        "*.CATPart; *.CATProduct",
        &["CATPart", "CATProduct"],
        1,
        Support::No,
    ),
    format("IGES", "*.igs; *.iges", &["igs", "iges"], 1, Support::Yes),
    format("Inventor", "*.ipt; *.iam", &["ipt", "iam"], 1, Support::No),
    format("JT", "*.jt", &["jt"], 1, Support::No),
    format("NX", "*.prt", &["prt"], 1, Support::No),
    format("Parasolid Binary", "*.x_b", &["x_b"], 1, Support::No),
    format("Parasolid Text", "*.x_t", &["x_t"], 1, Support::No),
    format(
        "Pro/ENGINEER",
        "*.prt*; *.asm*",
        &["prt", "asm"],
        1,
        Support::No,
    ),
    format("Pro/ENGINEER Granite", "*.g", &["g"], 1, Support::No),
    format("Pro/ENGINEER Neutral", "*.neu*", &["neu"], 1, Support::No),
    format("Rhino", "*.3dm", &["3dm"], 1, Support::No),
    format(
        "SolidWorks",
        "*.prt; *.sldprt; *.asm; *.sldasm",
        &["prt", "sldprt", "asm", "sldasm"],
        1,
        Support::No,
    ),
    format(
        "STEP",
        "*.ste; *.stp; *.step",
        &["ste", "stp", "step"],
        1,
        Support::Yes,
    ),
    format("IFC (*.ifc)", "*.ifc", &["ifc"], 1, Support::Yes),
    format("All Files", "*.*", &["*"], 2, Support::ByExtension),
];

pub struct ImportFileState {
    pub path: String,
    pub format: usize,
    pub search: String,
    pub only_supported: bool,
    /// The file has Y pointing up, not Z: asked for STEP and IGES
    /// ([`Self::asks_up_axis`]).
    pub y_up: bool,
    pub error: Option<String>,
}

impl ImportFileState {
    /// Whether the file is of a format that names no up axis: STEP or IGES,
    /// chosen or by the file's extension.
    pub fn asks_up_axis(&self) -> bool {
        let names_none = |f: &ImportFormat| matches!(f.name, "STEP" | "IGES");
        let chosen = &FORMATS[self.format];
        if chosen.support != Support::ByExtension {
            return names_none(chosen);
        }
        let path = self.path.trim().trim_matches('"');
        path.rsplit_once('.').is_some_and(|(_, extension)| {
            FORMATS.iter().any(|f| {
                names_none(f) && f.extensions.iter().any(|e| e.eq_ignore_ascii_case(extension))
            })
        })
    }
}

pub struct DgnImportState {
    pub path: String,
    pub version: &'static str,
    pub models: Vec<PageThumb>,
    pub model: usize,
    pub current_drawing: bool,
    pub prefix_duplicates: bool,
    pub sub_units: bool,
    pub explode_text_nodes: bool,
    /// V7 files only: the Windows code page the file's single-byte text
    /// decodes from (e.g. 1250 for Czech/Slovak MicroStation). `None` is the
    /// default Windows-1252.
    pub code_page: Option<u16>,
    pub references: crate::modules::insert::dgn_import::ReferenceMode,
    pub existing_reference: crate::modules::insert::dgn_import::ExistingReference,
    /// Master and sub unit names.
    pub units: (String, String),
    pub mapping_tab: usize,
    /// The chosen model's mapping rows per tab (layer, linetype,
    /// lineweight, colour).
    pub mapping: [Vec<(String, String)>; 4],
}

/// The objects of a 3D Studio file and the import's choices.
pub struct TdsImportState {
    pub path: String,
    /// "Global Settings" first, then the file's objects by name: each name,
    /// its kind (Mesh, Light, Camera or Global) and the materials it uses.
    pub objects: Vec<(String, &'static str, usize)>,
    pub materials: usize,
    pub checked: Vec<bool>,
    /// 0 all, 1 meshes, 2 lights, 3 cameras, 4 global.
    pub filter: usize,
    pub search: String,
    /// 0 by object, 1 by material, 2 by object colour, 3 single layer.
    pub layers: usize,
    /// 0 always ask, 1 split by material, 2 first material, 3 no material.
    pub multi: usize,
    /// The file's model, read once when the window opened.
    pub scene: std::sync::Arc<crate::io::tds_import::TdsScene>,
}

/// A mesh's material and its diffuse colour.
pub type MeshMaterial = (String, Option<[u8; 3]>);

/// A 3D Studio import set to ask: the meshes with several materials still to
/// ask about, in the order the import processes them, and the answer being
/// given for the first one.
pub struct TdsMaterialState {
    /// The tab the import was started in.
    pub tab: usize,
    pub request: crate::modules::insert::tds_import::TdsImportRequest,
    /// Each mesh and its materials (with their diffuse colour), last
    /// assigned first.
    pub queue: Vec<(String, Vec<MeshMaterial>)>,
    /// 0 split by material, 1 first material, 2 a chosen one; the choice
    /// made for one mesh is offered for the next.
    pub choice: usize,
    /// 0 no material, k the k-th of the mesh's materials.
    pub material: usize,
    pub list_open: bool,
    /// The choice answers the remaining meshes too.
    pub remember: bool,
    /// The file's model, read once when the 3D Studio Import window opened.
    pub scene: std::sync::Arc<crate::io::tds_import::TdsScene>,
}

#[cfg(not(target_arch = "wasm32"))]
pub struct DocxDropState {
    pub tab_id: u64,
    pub generation: u64,
    pub path: std::path::PathBuf,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug)]
pub struct SpreadsheetDropTable {
    pub rows: Vec<Vec<String>>,
    pub merges: Vec<document::entities::table::CellRange>,
}

#[cfg(not(target_arch = "wasm32"))]
pub struct SpreadsheetDropState {
    pub tab_id: u64,
    pub generation: u64,
    pub path: std::path::PathBuf,
}

/// The windows' working copies and the files imported this session.
#[derive(Default)]
pub struct ImportDialogs {
    pub ifc_plan: Option<super::ifc_plan::IfcPlanDialog>,
    pub previous_ifc_plan: Option<super::ifc_plan::PreviousIfcPlan>,
    pub file: Option<ImportFileState>,
    #[cfg(not(target_arch = "wasm32"))]
    pub docx_drop: Option<DocxDropState>,
    #[cfg(not(target_arch = "wasm32"))]
    pub docx_drop_queue: std::collections::VecDeque<DocxDropState>,
    #[cfg(not(target_arch = "wasm32"))]
    pub docx_drop_read: Option<u64>,
    #[cfg(not(target_arch = "wasm32"))]
    pub spreadsheet_drop: Option<SpreadsheetDropState>,
    #[cfg(not(target_arch = "wasm32"))]
    pub spreadsheet_drop_queue: std::collections::VecDeque<SpreadsheetDropState>,
    #[cfg(not(target_arch = "wasm32"))]
    pub spreadsheet_drop_read: Option<u64>,
    pub dgn: Option<DgnImportState>,
    pub tds: Option<TdsImportState>,
    pub tds_material: Option<TdsMaterialState>,
    /// The texture maps the last 3D Studio import did not find, as (map
    /// file, material); the window shows the first, one at a time.
    pub tds_maps: Vec<(String, String)>,
    pub recent: Vec<String>,
}

pub fn file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

/// A long path as its drive, an ellipsis and the last three parts.
fn short_path(path: &str) -> String {
    let parts: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    if parts.len() <= 4 {
        return path.to_string();
    }
    format!("{}\\…\\{}", parts[0], parts[parts.len() - 3..].join("\\"))
}

fn badge<'a>(support: Support) -> Element<'a, Message> {
    let (label, tone) = match support {
        Support::Yes => (t!("Supported"), 0),
        Support::ByExtension => (t!("By extension"), 2),
        Support::No => (t!("None"), 2),
    };
    let color = move |theme: &Theme| match tone {
        0 => theme.palette().success.base.color,
        _ => crate::ui::style::readable::muted_text(theme),
    };
    container(
        text(label)
            .size(10)
            .style(move |theme: &Theme| text::Style {
                color: Some(color(theme)),
            }),
    )
    .padding([1, 7])
    .style(move |theme: &Theme| container::Style {
        border: Border {
            width: 1.0,
            radius: 9.0.into(),
            color: color(theme),
        },
        ..Default::default()
    })
    .into()
}

/// The reason a format cannot be imported.
pub fn unsupported_reason(support: Support) -> Option<std::borrow::Cow<'static, str>> {
    match support {
        Support::Yes | Support::ByExtension => None,
        Support::No => Some(t!("OpenCAD Studio has no importer for this format.")),
    }
}

fn tile_style(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme: &Theme, status| {
        let palette = theme.palette();
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if selected || hovered {
                palette.background.base.color
            } else {
                palette.background.weak.color
            })),
            text_color: palette.background.base.text,
            border: Border {
                width: if selected { 1.5 } else { 0.0 },
                radius: 6.0.into(),
                color: palette.primary.base.color,
            },
            ..Default::default()
        }
    }
}

/// Help, Cancel and the named action (inactive while `ok` is `None`).
fn footer<'a>(
    help: &'static str,
    action: std::borrow::Cow<'static, str>,
    ok: Option<Message>,
) -> Element<'a, Message> {
    row![
        button(text("?").size(12))
            .on_press(msg(ImportDialogMsg::Help(help)))
            .style(button_style(false))
            .padding([5, 11]),
        Space::new().width(Fill),
        dialog_button(t!("Cancel"), Message::CloseModal, false),
        dialog_button_styled_opt(
            action,
            crate::ui::style::form::on_enter_maybe(ok),
            button::primary
        ),
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}

fn chip<'a>(label: String, on: bool, message: Message) -> Element<'a, Message> {
    button(text(label).size(11))
        .on_press(message)
        .style(button_style(on))
        .padding([4, 10])
        .into()
}

/// One choice out of a few, as joined buttons; inactive ones are greyed.
fn segmented<'a>(options: Vec<(String, bool, Option<Message>)>) -> Element<'a, Message> {
    let buttons = options.into_iter().map(|(label, on, message)| {
        button(text(label).size(11).width(Fill).align_x(iced::Center))
            .on_press_maybe(message)
            .style(button_style(on))
            .padding([5, 6])
            .width(Fill)
            .into()
    });
    container(iced::widget::Row::with_children(buttons.collect::<Vec<_>>()).spacing(2))
        .padding(2)
        .width(Fill)
        .style(well_style)
        .into()
}

pub fn view_import_file<'a>(
    state: &'a ImportFileState,
    recent: &'a [String],
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let mut chips = row![text(t!("Recent:")).size(11).style(muted_style)]
        .spacing(6)
        .align_y(iced::Center);
    for (n, path) in recent.iter().enumerate() {
        chips = chips.push(chip(
            file_name(path),
            state.path == *path,
            msg(ImportDialogMsg::Recent(n)),
        ));
    }
    let mut file = column![
        row![
            text_input("", &state.path)
                .on_input(|s| msg(ImportDialogMsg::Path(s)))
                .on_submit(msg(ImportDialogMsg::ImportOk))
                .size(12)
                .padding([6, 8])
                .width(Fill)
                .style(field_style),
            button(text(t!("Browse...")).size(11))
                .on_press(msg(ImportDialogMsg::Browse))
                .style(button_style(false))
                .padding([6, 14]),
        ]
        .spacing(8)
        .align_y(iced::Center)
    ]
    .spacing(8);
    if !recent.is_empty() {
        file = file.push(chips);
    }
    if state.asks_up_axis() {
        file = file.push(
            row![
                text(t!("Vertical axis in the file:")).size(11).style(muted_style),
                chip(t!("Z up").into_owned(), !state.y_up, msg(ImportDialogMsg::YUp(false))),
                chip(t!("Y up").into_owned(), state.y_up, msg(ImportDialogMsg::YUp(true))),
                text(t!("Choose Y if the model comes in lying down."))
                    .size(11)
                    .style(muted_style),
            ]
            .spacing(6)
            .align_y(iced::Center),
        );
    }
    if let Some(error) = &state.error {
        file = file.push(
            text(error.clone())
                .size(11)
                .style(|theme: &Theme| text::Style {
                    color: Some(theme.palette().danger.base.color),
                }),
        );
    }

    let search = state.search.trim().to_lowercase();
    let shown: Vec<usize> = (0..FORMATS.len())
        .filter(|&k| {
            let f = &FORMATS[k];
            (!state.only_supported || matches!(f.support, Support::Yes | Support::ByExtension))
                && (search.is_empty()
                    || f.name.to_lowercase().contains(&search)
                    || f.patterns.to_lowercase().contains(&search))
        })
        .collect();
    // One format under the other: 2D and the rest on the left, 3D on the right.
    let list = |group: u8, title: std::borrow::Cow<'static, str>| {
        let mut members = shown.iter().copied().filter(|&k| FORMATS[k].group == group).peekable();
        members.peek()?;
        let mut list = column![text(title.to_uppercase()).size(10).style(muted_style)].spacing(6);
        for k in members {
            let f = &FORMATS[k];
            list = list.push(
                button(
                    row![
                        column![
                            text(f.name).size(12),
                            text(f.patterns).size(10).style(muted_style),
                        ]
                        .spacing(1)
                        .width(Fill),
                        badge(f.support),
                    ]
                    .spacing(6)
                    .align_y(iced::Center),
                )
                .on_press(msg(ImportDialogMsg::Format(k)))
                .style(tile_style(state.format == k))
                .padding([5, 8])
                .width(Fill),
            );
        }
        Some(list)
    };
    let flat = list(0, t!("2D / Underlay"));
    let other = list(2, t!("Other"));
    // The padding keeps the scroll bar off the marks of the formats.
    let side = |list: iced::widget::Column<'a, Message>| {
        scrollable(list.padding(iced::Padding::ZERO.right(14))).width(Fill).height(Fill)
    };
    let left = (flat.is_some() || other.is_some())
        .then(|| side(column![].push(flat).push(other).spacing(14)));
    let solid = list(1, t!("3D Model")).map(side);
    let rule = (left.is_some() && solid.is_some()).then(|| iced::widget::rule::vertical(1));
    let groups = row![].push(left).push(rule).push(solid).spacing(12);
    let selected = &FORMATS[state.format];
    let reason = unsupported_reason(selected.support);
    let formats = format_card(state, sizing, groups, reason.as_deref());
    let ok = reason.is_none().then(|| msg(ImportDialogMsg::ImportOk));
    column![
        card(t!("File").into_owned(), file),
        formats,
        footer("import", t!("Import"), ok),
    ]
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

/// The formats, the search field, and what the picked one supports.
fn format_card<'a>(
    state: &'a ImportFileState,
    sizing: crate::ui::modal::ModalSizing,
    groups: iced::widget::Row<'a, Message>,
    reason: Option<&str>,
) -> Element<'a, Message> {
    let selected = &FORMATS[state.format];
    card(
        format!("{} · {}", t!("Format"), FORMATS.len()),
        column![
            row![
                text_input(&t!("Search formats..."), &state.search)
                    .on_input(|s| msg(ImportDialogMsg::Search(s)))
                    .size(11)
                    .padding([5, 8])
                    .width(Length::Fixed(220.0))
                    .style(field_style),
                Space::new().width(Fill),
                chip(
                    t!("All").into_owned(),
                    !state.only_supported,
                    msg(ImportDialogMsg::OnlySupported(false))
                ),
                chip(
                    t!("Only what OCS can open").into_owned(),
                    state.only_supported,
                    msg(ImportDialogMsg::OnlySupported(true))
                ),
            ]
            .spacing(6)
            .align_y(iced::Center),
            // The rows that come and go above take their room from the lists,
            // not from the buttons at the bottom.
            container(groups).height(if sizing.height == Fill { Fill } else { Length::Fixed(360.0) }),
            text(match reason {
                Some(r) => format!("{}: {r}", selected.name),
                None => String::new(),
            })
            .size(11)
            .style(|_: &Theme| text::Style { color: Some(AMBER) }),
        ]
        .spacing(8),
    )
}

/// One choice out of a few, as buttons stacked one above the other.
fn stacked<'a>(options: Vec<(String, bool, Message)>) -> Element<'a, Message> {
    let buttons = options.into_iter().map(|(label, on, message)| {
        button(text(label).size(11).width(Fill))
            .on_press(message)
            .style(button_style(on))
            .padding([5, 10])
            .width(Fill)
            .into()
    });
    container(iced::widget::Column::with_children(buttons.collect::<Vec<_>>()).spacing(2))
        .padding(2)
        .width(Fill)
        .style(well_style)
        .into()
}

/// The kind of a 3D Studio object in the window's words.
fn tds_kind(kind: &str) -> String {
    match kind {
        "Mesh" => crate::tr!("import-3ds", "mesh"),
        "Light" => crate::tr!("import-3ds", "light"),
        "Camera" => crate::tr!("import-3ds", "camera"),
        _ => crate::tr!("import-3ds", "general"),
    }
}

pub fn view_tds_import<'a>(
    state: &'a TdsImportState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let top = tds_header(state);

    let kinds = ["", "Mesh", "Light", "Camera", "Global"];
    let mut filters = row![].spacing(4).align_y(iced::Center);
    for (k, label) in [
        crate::tr!("import-3ds", "all"),
        crate::tr!("import-3ds", "mesh"),
        crate::tr!("import-3ds", "light"),
        crate::tr!("import-3ds", "camera"),
        crate::tr!("import-3ds", "general"),
    ]
    .into_iter()
    .enumerate()
    {
        filters = filters.push(chip(
            label,
            state.filter == k,
            msg(ImportDialogMsg::TdsFilter(k)),
        ));
    }
    let rows = tds_object_rows(state, kinds);
    let objects = card(
        crate::tr!("import-3ds", "objects"),
        column![
            row![
                filters,
                Space::new().width(Fill),
                text_input(crate::tr!("import-3ds", "search").as_ref(), &state.search)
                    .on_input(|s| msg(ImportDialogMsg::TdsSearch(s)))
                    .size(11)
                    .padding([4, 8])
                    .width(Length::Fixed(170.0))
                    .style(field_style),
            ]
            .spacing(8)
            .align_y(iced::Center),
            container(scrollable(rows).height(Length::Fixed(300.0)))
                .padding(6)
                .width(Fill)
                .style(well_style),
            row![
                button(text(crate::tr!("import-3ds", "select-all")).size(11))
                    .on_press(msg(ImportDialogMsg::TdsAll))
                    .style(button_style(false))
                    .padding([4, 10]),
                button(text(crate::tr!("import-3ds", "clear")).size(11))
                    .on_press(msg(ImportDialogMsg::TdsClear))
                    .style(button_style(false))
                    .padding([4, 10]),
            ]
            .spacing(6),
        ]
        .spacing(8),
    );
    let layer_notes = [
        crate::tr!("import-3ds", "note-object"),
        crate::tr!("import-3ds", "note-material"),
        crate::tr!("import-3ds", "note-color"),
        crate::tr!("import-3ds", "note-single"),
    ];
    let layers = card(
        crate::tr!("import-3ds", "layers"),
        column![
            stacked(
                [
                    crate::tr!("import-3ds", "by-object"),
                    crate::tr!("import-3ds", "by-material"),
                    crate::tr!("import-3ds", "by-color"),
                    crate::tr!("import-3ds", "single")
                ]
                .into_iter()
                .enumerate()
                .map(|(k, label)| (label, state.layers == k, msg(ImportDialogMsg::TdsLayers(k))))
                .collect()
            ),
            text(layer_notes[state.layers.min(3)].clone())
                .size(11)
                .style(muted_style),
        ]
        .spacing(8),
    );
    let multi = card(
        crate::tr!("import-3ds", "multi"),
        stacked(
            [
                crate::tr!("import-3ds", "ask"),
                crate::tr!("import-3ds", "split"),
                crate::tr!("import-3ds", "first"),
                crate::tr!("import-3ds", "none"),
            ]
            .into_iter()
            .enumerate()
            .map(|(k, label)| (label, state.multi == k, msg(ImportDialogMsg::TdsMulti(k))))
            .collect(),
        ),
    );
    let any = state.checked.iter().any(|c| *c);
    let mut actions = row![
        button(text("?").size(12))
            .on_press(msg(ImportDialogMsg::Help("3ds")))
            .style(button_style(false))
            .padding([5, 11]),
        Space::new().width(Fill),
    ]
    .spacing(6)
    .align_y(iced::Center);
    if !any {
        actions = actions.push(
            text(crate::tr!("import-3ds", "reason"))
                .size(11)
                .style(muted_style),
        );
    }
    actions = actions
        .push(dialog_button(
            crate::tr!("import-3ds", "cancel"),
            Message::CloseModal,
            false,
        ))
        .push(dialog_button_styled_opt(
            crate::tr!("import-3ds", "import"),
            crate::ui::style::form::on_enter_maybe(any.then(|| msg(ImportDialogMsg::TdsOk))),
            button::primary,
        ));
    column![
        top,
        row![
            container(objects).width(Length::FillPortion(3)),
            column![layers, multi]
                .spacing(10)
                .width(Length::FillPortion(2)),
        ]
        .spacing(10),
        actions,
    ]
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .into()
}

fn tds_header(state: &TdsImportState) -> Element<'_, Message> {
    container(
        row![
            container(text(file_name(&state.path)).size(12))
                .padding([4, 10])
                .style(|theme: &Theme| container::Style {
                    border: Border {
                        width: 1.0,
                        radius: 12.0.into(),
                        color: theme.palette().primary.base.color,
                    },
                    ..Default::default()
                }),
            text(crate::tr!(
                "import-3ds",
                "summary",
                objects = (state.objects.len().saturating_sub(1) as i64),
                materials = (state.materials as i64)
            ))
            .size(11)
            .style(muted_style)
            .width(Fill),
            button(text(crate::tr!("import-3ds", "change")).size(11))
                .on_press(msg(ImportDialogMsg::TdsChange))
                .style(button::text)
                .padding([4, 6]),
        ]
        .spacing(10)
        .align_y(iced::Center),
    )
    .padding([8, 12])
    .width(Fill)
    .style(crate::ui::window::pdf_dialogs::card_style)
        .into()
}

/// The objects the filter and the search let through.
fn tds_object_rows<'a>(
    state: &'a TdsImportState,
    kinds: [&str; 5],
) -> iced::widget::Column<'a, Message> {
    let search = state.search.trim().to_lowercase();
    let mut rows = column![row![
        Space::new().width(Length::Fixed(22.0)),
        text(crate::tr!("import-3ds", "name"))
            .size(11)
            .style(muted_style)
            .width(Fill),
        text(crate::tr!("import-3ds", "type"))
            .size(11)
            .style(muted_style)
            .width(Length::Fixed(150.0)),
    ]]
    .spacing(2);
    for (k, (name, kind, materials)) in state.objects.iter().enumerate() {
        let global = *kind == "Global";
        if state.filter != 0 && kinds[state.filter] != *kind {
            continue;
        }
        if !search.is_empty() && !name.to_lowercase().contains(&search) {
            continue;
        }
        let shown_name = if global {
            crate::tr!("import-3ds", "global")
        } else {
            name.clone()
        };
        let shown_kind = if global {
            String::new()
        } else if *kind == "Mesh" {
            format!(
                "{} · {}",
                tds_kind(kind),
                crate::tr!("import-3ds", "materials", n = (*materials as i64))
            )
        } else {
            tds_kind(kind)
        };
        let on = state.checked.get(k).copied().unwrap_or(false);
        rows = rows.push(
            row![
                iced::widget::checkbox(on)
                    .on_toggle(move |v| msg(ImportDialogMsg::TdsCheck(k, v)))
                    .size(14),
                text(shown_name).size(12).width(Fill),
                text(shown_kind)
                    .size(11)
                    .style(muted_style)
                    .width(Length::Fixed(150.0)),
            ]
            .spacing(8)
            .align_y(iced::Center),
        );
    }
    rows
}

fn material_swatch<'a>(color: Option<[u8; 3]>) -> Element<'a, Message> {
    let [r, g, b] = color.unwrap_or([0x80; 3]);
    container(Space::new().width(10).height(10))
        .style(move |_: &Theme| container::Style {
            background: Some(Background::Color(iced::Color::from_rgb8(r, g, b))),
            border: Border {
                radius: 2.0.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

/// The mesh with several materials and what it becomes.
pub fn view_tds_material<'a>(
    state: &'a TdsMaterialState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let Some((name, materials)) = state.queue.first() else {
        return Space::new().into();
    };
    let badge = container(crate::ui::icons::themed_primary(
        crate::ui::icons::MESH,
        18.0,
    ))
    .width(34)
    .height(34)
    .center_x(34)
    .center_y(34)
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(
            theme.palette().primary.base.color.scale_alpha(0.13),
        )),
        border: Border {
            radius: 17.0.into(),
            ..Default::default()
        },
        ..Default::default()
    });
    let mut chips = row![
        text(crate::tr!(
            "import-3ds",
            "materials",
            n = (materials.len() as i64)
        ))
        .size(11)
        .style(muted_style)
    ]
    .spacing(6)
    .align_y(iced::Center);
    for (material, color) in materials {
        chips = chips.push(
            container(
                row![material_swatch(*color), text(material.as_str()).size(11)]
                    .spacing(4)
                    .align_y(iced::Center),
            )
            .padding([1, 7])
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(theme.palette().background.base.color)),
                border: Border {
                    width: 1.0,
                    radius: 9.0.into(),
                    color: theme.palette().background.strong.color,
                },
                ..Default::default()
            }),
        );
    }
    let object = container(
        row![
            badge,
            column![
                text(name.as_str()).size(13).font(iced::Font {
                    weight: iced::font::Weight::Bold,
                    ..iced::Font::DEFAULT
                }),
                chips
            ]
            .spacing(3)
        ]
        .spacing(10)
        .align_y(iced::Center),
    )
    .padding([10, 12])
    .width(Fill)
    .style(crate::ui::window::pdf_dialogs::card_style);

    let field = tds_material_field(state, materials);
    let note = match state.choice {
        0 => crate::tr!("import-3ds-alert", "note-split"),
        1 => crate::tr!("import-3ds-alert", "note-first"),
        _ => crate::tr!("import-3ds-alert", "note-select"),
    };
    let assignment = card(
        crate::tr!("import-3ds-alert", "assignment"),
        column![
            segmented(
                [
                    crate::tr!("import-3ds-alert", "split"),
                    crate::tr!("import-3ds-alert", "first"),
                    crate::tr!("import-3ds-alert", "select"),
                ]
                .into_iter()
                .enumerate()
                .map(|(k, label)| (
                    label,
                    state.choice == k,
                    Some(msg(ImportDialogMsg::TdsMatChoice(k)))
                ))
                .collect()
            ),
            row![
                text(crate::tr!("import-3ds-alert", "material"))
                    .size(11)
                    .style(muted_style)
                    .width(Length::Fixed(70.0)),
                field,
            ]
            .spacing(6)
            .align_y(iced::Center),
            text(note).size(11).style(muted_style),
        ]
        .spacing(8),
    );
    let remember = button(
        row![
            crate::ui::icons::themed_check_cell(state.remember),
            text(crate::tr!("import-3ds-alert", "remember")).size(11),
        ]
        .spacing(4)
        .align_y(iced::Center),
    )
    .on_press(msg(ImportDialogMsg::TdsMatRemember(!state.remember)))
    .style(button_style(state.remember))
    .padding([4, 10]);
    let mut remaining = column![row![remember]].spacing(8);
    if !state.remember {
        remaining = remaining.push(
            text(crate::tr!("import-3ds-alert", "remember-note"))
                .size(11)
                .style(muted_style),
        );
    }
    column![
        object,
        assignment,
        card(crate::tr!("import-3ds-alert", "remaining"), remaining),
        footer(
            "3ds-material",
            std::borrow::Cow::Owned(crate::tr!("import-3ds-alert", "apply")),
            Some(msg(ImportDialogMsg::TdsMatApply)),
        ),
    ]
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .into()
}

/// The picked material; its list opens under it.
fn tds_material_field<'a>(
    state: &'a TdsMaterialState,
    materials: &'a [(String, Option<[u8; 3]>)],
) -> Element<'a, Message> {
    let choosing = state.choice == 2;
    let chosen = state.material.checked_sub(1).and_then(|k| materials.get(k));
    let head_label = |entry: Option<&(String, Option<[u8; 3]>)>| -> Element<'a, Message> {
        match entry {
            Some((material, color)) => {
                row![material_swatch(*color), text(material.clone()).size(12)]
                    .spacing(6)
                    .align_y(iced::Center)
                    .into()
            }
            None if choosing => text(crate::tr!("import-3ds-alert", "none")).size(12).into(),
            None => text(crate::tr!("import-3ds-alert", "none"))
                .size(12)
                .style(muted_style)
                .into(),
        }
    };
    let head = button(
        row![
            head_label(if choosing { chosen } else { None }),
            Space::new().width(Fill),
            crate::ui::icons::themed_arrow_toggle(state.list_open, 9.0),
        ]
        .align_y(iced::Center),
    )
    .on_press_maybe(choosing.then(|| msg(ImportDialogMsg::TdsMatList(!state.list_open))))
    .style(button_style(false))
    .padding([4, 8])
    .width(Fill);
    if choosing && state.list_open {
        let mut list = column![].spacing(1);
        for k in 0..=materials.len() {
            list = list.push(
                button(head_label(k.checked_sub(1).and_then(|j| materials.get(j))))
                    .on_press(msg(ImportDialogMsg::TdsMatPick(k)))
                    .style(crate::ui::kit::dropdown_row_style)
                    .padding([4, 8])
                    .width(Fill),
            );
        }
        iced_aw::DropDown::new(
            head,
            container(list)
                .style(crate::ui::kit::menu::frame_style)
                .padding(2),
            true,
        )
        .alignment(iced_aw::drop_down::Alignment::Bottom)
        .offset(2.0)
        .on_dismiss(msg(ImportDialogMsg::TdsMatList(false)))
        .into()
    } else {
        head.into()
    }
}

/// The round amber warning mark the warning windows lead with.
pub fn warning_badge<'a>() -> Element<'a, Message> {
    container(crate::ui::icons::tinted(
        crate::ui::icons::WARNING,
        18.0,
        |_: &Theme| AMBER,
    ))
    .width(34)
    .height(34)
    .center_x(34)
    .center_y(34)
    .style(|_: &Theme| container::Style {
        background: Some(Background::Color(AMBER.scale_alpha(0.15))),
        border: Border {
            radius: 17.0.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .into()
}

/// A texture map a 3D Studio import did not find: the file and the material
/// that comes in without it.
pub fn view_tds_map<'a>(
    map: &'a (String, String),
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let (file, material) = map;
    let badge = warning_badge();
    let chip = container(
        row![
            crate::ui::icons::themed_secondary(crate::ui::icons::IMAGE, 12.0),
            text(file.as_str()).size(11)
        ]
        .spacing(5)
        .align_y(iced::Center),
    )
    .padding([2, 8])
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(theme.palette().background.base.color)),
        border: Border {
            width: 1.0,
            radius: 10.0.into(),
            color: theme.palette().background.strong.color,
        },
        ..Default::default()
    });
    column![
        row![
            badge,
            column![
                text(crate::tr!("import-3ds-map", "heading"))
                    .size(13)
                    .font(iced::Font {
                        weight: iced::font::Weight::Bold,
                        ..iced::Font::DEFAULT
                    }),
                chip,
                text(crate::tr!(
                    "import-3ds-map",
                    "note",
                    material = material.as_str()
                ))
                .size(11)
                .style(muted_style),
            ]
            .spacing(8),
        ]
        .spacing(12),
        iced::widget::rule::horizontal(1),
        row![
            Space::new().width(Fill),
            dialog_button_styled_opt(
                std::borrow::Cow::Owned(crate::tr!("import-3ds-map", "ok")),
                Some(crate::ui::style::form::on_enter(Message::CloseModal)),
                button::primary
            ),
        ],
    ]
    .spacing(12)
    .padding([12, 14])
    .width(sizing.width)
    .into()
}

pub fn view_dgn_import<'a>(
    state: &'a DgnImportState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let top = dgn_header(state);

    let tiles = state.models.iter().enumerate().map(|(k, m)| {
        let chosen = k == state.model;
        let picture: Element<'a, Message> = match &m.image {
            Some(handle) => image(handle.clone()).width(Fill).height(Fill).into(),
            None => Space::new().width(Fill).height(Fill).into(),
        };
        button(
            column![
                container(picture)
                    .width(Length::Fixed(132.0))
                    .height(Length::Fixed(80.0))
                    .padding(4)
                    .style(well_style),
                text(m.label.clone())
                    .size(11)
                    .width(Length::Fixed(132.0))
                    .align_x(iced::Center),
            ]
            .spacing(4),
        )
        .on_press(msg(ImportDialogMsg::DgnModel(k)))
        .style(tile_style(chosen))
        .padding(5)
        .into()
    });
    let model = card(
        t!("Model").into_owned(),
        scrollable(
            iced::widget::Row::with_children(tiles.collect::<Vec<_>>())
                .spacing(6)
                .wrap()
                .vertical_spacing(6),
        )
        .height(Length::Fixed(118.0)),
    );
    let target = dgn_target_card(state);
    let unit = |name: &str| {
        let word = crate::modules::insert::dgn_import::unit_display(name);
        if word.is_empty() {
            String::new()
        } else {
            format!(" · {}", t!(word.as_str()))
        }
    };
    let code_page_card: Element<'_, Message> = if state.version == "V7" {
        card(
            t!("V7 text code page").into_owned(),
            row![
                pick_list(
                    Some(crate::modules::insert::dgn_import::code_page_label(
                        state.code_page
                    )),
                    crate::modules::insert::dgn_import::code_page_choices(),
                    |label: &String| label.clone(),
                )
                .on_select(|label| msg(ImportDialogMsg::DgnCodePage(label)))
                .text_size(11)
                .padding([4, 8])
                .width(Fill),
            ]
            .spacing(8),
        )
    } else {
        Space::new().height(0).into()
    };
    let units = card(
        t!("Units").into_owned(),
        column![
            segmented(vec![
                (
                    format!("{}{}", t!("Master unit"), unit(&state.units.0)),
                    !state.sub_units,
                    Some(msg(ImportDialogMsg::DgnSub(false)))
                ),
                (
                    format!("{}{}", t!("Sub unit"), unit(&state.units.1)),
                    state.sub_units,
                    Some(msg(ImportDialogMsg::DgnSub(true)))
                ),
            ]),
            row![
                iced::widget::toggler(state.explode_text_nodes)
                    .on_toggle(|on| msg(ImportDialogMsg::DgnExplode(on)))
                    .size(16),
                text(t!("Explode text nodes to text elements")).size(11),
            ]
            .spacing(8)
            .align_y(iced::Center),
        ]
        .spacing(8),
    );
    let references = dgn_references_card(state);
    let mapping = dgn_mapping_card(state);
    let intrinsic = sizing.width == crate::ui::modal::ModalSizing::INTRINSIC.width;
    let body = row![
        scrollable(column![model, target, units, code_page_card, references].spacing(10))
            .width(Length::FillPortion(3)),
        container(mapping).width(Length::FillPortion(2)),
    ]
    .spacing(10)
    // The measurement pass takes the dialog's natural height; the laid-out
    // pass then pins the footer and lets the cards scroll through whatever
    // height the window leaves, so the Ok/Cancel labels are never clipped.
    .height(if intrinsic {
        Length::Fixed(540.0)
    } else {
        Length::Fill
    });
    column![
        top,
        body,
        footer("dgn", t!("Import"), Some(msg(ImportDialogMsg::DgnOk))),
    ]
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .into()
}

fn dgn_header(state: &DgnImportState) -> Element<'_, Message> {
    container(
        row![
            container(text(file_name(&state.path)).size(12))
                .padding([4, 10])
                .style(|theme: &Theme| container::Style {
                    border: Border {
                        width: 1.0,
                        radius: 12.0.into(),
                        color: theme.palette().primary.base.color,
                    },
                    ..Default::default()
                }),
            text(format!(
                "{} · {} · {}",
                short_path(&state.path),
                state.version,
                crate::tf!("{n} model(s)", n = state.models.len())
            ))
            .size(11)
            .style(muted_style)
            .width(Fill)
            .wrapping(iced::advanced::text::Wrapping::None),
            button(text(t!("Change file...")).size(11))
                .on_press(msg(ImportDialogMsg::DgnChange))
                .style(button::text)
                .padding([4, 6]),
        ]
        .spacing(10)
        .align_y(iced::Center),
    )
    .padding([8, 12])
    .width(Fill)
    .style(crate::ui::window::pdf_dialogs::card_style)
        .into()
}

fn dgn_target_card(state: &DgnImportState) -> Element<'_, Message> {
    let current = state.current_drawing;
    card(
        t!("Target").into_owned(),
        column![
            segmented(vec![
                (
                    t!("New Drawing").into_owned(),
                    !current,
                    Some(msg(ImportDialogMsg::DgnCurrent(false)))
                ),
                (
                    t!("Current Drawing").into_owned(),
                    current,
                    Some(msg(ImportDialogMsg::DgnCurrent(true)))
                ),
            ]),
            text(t!("On name conflict")).size(10).style(muted_style),
            segmented(vec![
                (
                    t!("Add prefix to dependent definitions").into_owned(),
                    current && state.prefix_duplicates,
                    current.then(|| msg(ImportDialogMsg::DgnPrefix(true)))
                ),
                (
                    t!("Ignore duplicate names").into_owned(),
                    current && !state.prefix_duplicates,
                    current.then(|| msg(ImportDialogMsg::DgnPrefix(false)))
                ),
            ]),
        ]
        .spacing(6),
    )
}

fn dgn_references_card(state: &DgnImportState) -> Element<'_, Message> {
    use crate::modules::insert::dgn_import::{ExistingReference as E, ReferenceMode as R};
    let translate = state.references == R::Translate;
    card(
        t!("External DGN references").into_owned(),
        column![
            segmented(vec![
                (
                    t!("Bind as block / xref").into_owned(),
                    translate,
                    Some(msg(ImportDialogMsg::DgnReferences(R::Translate)))
                ),
                (
                    t!("Ignore").into_owned(),
                    state.references == R::Ignore,
                    Some(msg(ImportDialogMsg::DgnReferences(R::Ignore)))
                ),
                (
                    t!("Attach as DGN underlay").into_owned(),
                    state.references == R::Underlay,
                    Some(msg(ImportDialogMsg::DgnReferences(R::Underlay)))
                ),
            ]),
            text(t!("When the translated drawing exists"))
                .size(10)
                .style(muted_style),
            segmented(
                [
                    (t!("Prompt to overwrite"), E::Prompt),
                    (t!("Overwrite without prompting"), E::Overwrite),
                    (t!("Do not overwrite"), E::Keep),
                ]
                .into_iter()
                .map(|(label, value)| {
                    (
                        label.into_owned(),
                        translate && state.existing_reference == value,
                        translate.then(|| msg(ImportDialogMsg::DgnExisting(value))),
                    )
                })
                .collect()
            ),
        ]
        .spacing(6),
    )
}

fn dgn_mapping_card(state: &DgnImportState) -> Element<'_, Message> {
    let tabs = [t!("Layer"), t!("Linetype"), t!("Lineweight"), t!("Color")];
    let mut table = column![row![
        text("DGN").size(11).style(muted_style).width(Fill),
        text("DWG").size(11).style(muted_style).width(Fill),
    ]]
    .spacing(4);
    for (dgn, dwg) in &state.mapping[state.mapping_tab.min(3)] {
        table = table.push(row![
            text(dgn.clone()).size(11).width(Fill),
            text("\u{2192}")
                .size(11)
                .style(muted_style)
                .width(Length::Fixed(24.0)),
            text(dwg.clone()).size(11).width(Fill),
        ]);
    }
    card(
        t!("Property mapping").into_owned(),
        column![
            row![chip(
                "Standard".to_string(),
                true,
                msg(ImportDialogMsg::DgnMappingTab(state.mapping_tab))
            )],
            text(t!("Standard mapping setup."))
                .size(11)
                .style(muted_style),
            segmented(
                tabs.iter()
                    .enumerate()
                    .map(|(k, label)| {
                        (
                            label.to_string(),
                            state.mapping_tab == k,
                            Some(msg(ImportDialogMsg::DgnMappingTab(k))),
                        )
                    })
                    .collect()
            ),
            scrollable(table).height(Length::Fixed(250.0)),
            text(t!(
                "The preview shows the selected setup's effect on this file."
            ))
            .size(11)
            .style(muted_style),
        ]
        .spacing(8),
    )
}

#[cfg(test)]
mod dgn_dialog_view_tests {
    use super::*;
    use iced::advanced::widget;

    /// A generated DGN Import dialog must keep its Ok/Cancel bar visible at
    /// the dialog's capped height and at clamped window heights: the body
    /// scrolls instead of cliping the footer, whatever the window leaves.
    #[test]
    fn ok_and_cancel_stay_visible_at_the_dialog_height_cap() {
        let state = DgnImportState {
            path: "/tmp/no-such-ocs-drawing.dgn".into(),
            version: "V7",
            models: vec![crate::ui::window::pdf_dialogs::PageThumb {
                label: "Default".into(),
                image: None,
            }],
            model: 0,
            current_drawing: false,
            prefix_duplicates: false,
            sub_units: false,
            explode_text_nodes: false,
            code_page: Some(1250),
            references: crate::modules::insert::dgn_import::ReferenceMode::Translate,
            existing_reference: crate::modules::insert::dgn_import::ExistingReference::Prompt,
            units: ("m".into(), "mm".into()),
            mapping_tab: 0,
            mapping: Default::default(),
        };
        let _lock = crate::ui::headless_ui_lock();
        let mut renderer = iced::futures::executor::block_on(
            <iced::Renderer as iced_test::core::renderer::Headless>::new(
                iced_test::core::renderer::Settings::default(),
                std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
            ),
        )
        .expect("headless renderer");
        // 680 is the dialog's cap; smaller heights are the window clamping
        // the modal below it (the reported blank footer buttons).
        for window_height in [680.0, 620.0, 580.0] {
            let mut ui = iced_test::runtime::user_interface::UserInterface::build(
                view_dgn_import(&state, crate::ui::modal::ModalSizing::FILL),
                iced::Size::new(900.0, window_height),
                iced_test::runtime::user_interface::Cache::default(),
                &mut renderer,
            );
            for label in ["Import", "Cancel"] {
                let mut find = iced_test::Selector::find(label);
                ui.operate(&renderer, &mut widget::operation::black_box(&mut find));
                let bounds = match widget::Operation::finish(&find) {
                    widget::operation::Outcome::Some(Some(target)) => target.visible_bounds(),
                    _ => panic!("{label} button is not in the rendered dialog"),
                };
                assert!(
                    matches!(bounds, Some(iced::Rectangle { y, height, .. })
                        if height >= 14.0 && y >= 0.0 && y + height <= window_height + 1.0),
                    "at window height {window_height}: {label} button renders {bounds:?}"
                );
            }
        }
    }
}
